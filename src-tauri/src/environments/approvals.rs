//! An independent native-to-sidecar pipe per current receipt. No guest
//! messages, workspace routing or retry grants participate in approval.
use super::{
    check::{self, Job, Kind, Outcome, Slot, Until},
    driver::{lifecycle::fingerprint, sidecar},
    store::{Entry, Store},
    EnvironmentId,
};
use crate::{corelink::transport::Relay, coreproc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
#[cfg(windows)]
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, LazyLock, Mutex,
};
use std::time::{Duration, Instant};
use tonarius_docker_proxy::host_bind::{Action, Probe, Resolved};
use tonarius_docker_proxy::net_join::{valid_id, Network, DNS_CONFLICT, LIMIT as NETWORK_LIMIT};
use tonarius_window::dialogs::held::{NetworkJoin, Question};
use tonarius_window::reading::{Clock, Left};

const INVALID: &str = "The held Docker request is no longer available.";
const LIMIT: usize = 16;
/// How long what a check found is kept for its question to come up.
const DEADLINE: Duration = Duration::from_secs(600);
/// How long the link waits between two looks at the proxy, a check running or not.
const TICK: Duration = Duration::from_millis(400);
/// A yes that reached nobody. Said only where none can follow.
const UNDELIVERED: &str = "Your yes did not reach the waiting Docker request in time: the request had ended, or its link to Tonarius was lost or too slow. Nothing was allowed. Run the command again if it is still needed.";
/// A yes on its way when its link broke or the time was up.
const UNSURE: &str = "Tonarius sent your yes and cannot tell whether all of it took effect. Look at what the command says, and in Environments at what is saved.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Answer {
    environment: EnvironmentId,
    id: String,
    allow: bool,
    #[serde(default)]
    remember: bool,
}

/// The person is reading that request.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reading {
    environment: EnvironmentId,
    id: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Decision {
    Deny,
    Once,
    Remember { folders: bool },
}

struct Pending {
    owner: u64,
    id: String,
    /// Over before the proxy's, by up to a second or two.
    clock: Clock,
    /// Its proxy knows the word that it is read. The time of another runs on.
    takes_reading: bool,
    /// The window that said so last and waits for the proxy to have heard it.
    read: Option<mpsc::SyncSender<Duration>>,
    response: Option<Decision>,
    /// The person was told that their yes reached nobody. Neither it nor a no
    /// they never gave is sent any more: the link ends instead.
    taken_back: bool,
    remember_folders: Vec<String>,
    networks: Vec<NetworkJoin>,
    told: Option<Teller>,
}

/// To the window that said yes: how it went. Dropped unused, it says that the
/// request was over first.
struct Teller {
    /// Set once the yes is on its way to the proxy. From then on nobody can
    /// say that it was not given.
    sent: Arc<AtomicBool>,
    result: mpsc::SyncSender<Result<(), String>>,
}

impl Teller {
    fn tell(self, result: Result<(), String>) {
        let _ = self.result.try_send(result);
    }
}

struct Told {
    sent: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<(), String>>,
}

type PendingMap = HashMap<EnvironmentId, Pending>;
static PENDING: LazyLock<Mutex<PendingMap>> = LazyLock::new(Default::default);

impl Pending {
    fn over(&self) -> bool {
        self.clock.over(Instant::now())
    }
}

/// `asked`: when the proxy was asked for `q`, before it looked at its age.
fn register(map: &mut PendingMap, env: EnvironmentId, owner: u64, q: &Question, asked: Instant, takes_reading: bool) -> Result<(), String> {
    if map.len() >= LIMIT || map.contains_key(&env) {
        return Err(INVALID.into());
    }
    map.insert(
        env,
        Pending {
            owner,
            id: q.id.clone(),
            clock: q.clock(asked),
            takes_reading,
            read: None,
            response: None,
            taken_back: false,
            remember_folders: q.remember_folders.clone(),
            networks: q.networks.clone(),
            told: None,
        },
    );
    Ok(())
}

/// The request `id` while it still waits for the answer of the window `owner`.
fn open<'a>(map: &'a mut PendingMap, owner: u64, env: &EnvironmentId, id: &str) -> Result<&'a mut Pending, String> {
    map.get_mut(env)
        .filter(|p| owner != 0 && p.owner == owner && p.id == id && !p.over() && p.response.is_none())
        .ok_or_else(|| INVALID.into())
}

/// The window's word that the person reads the request, and how long that has
/// now. None: its proxy is from before the word, and its time runs on.
pub(super) fn reading(owner: u64, r: Reading) -> Result<Option<Left>, String> {
    let told = read_on(&mut PENDING.lock().unwrap(), owner, &r)?;
    // The dialog says that the time stands still only once the proxy lets it.
    told.map(|told| told.recv_timeout(Duration::from_secs(8)).map(Left::of).map_err(|_| INVALID.into())).transpose()
}

fn read_on(map: &mut PendingMap, owner: u64, r: &Reading) -> Result<Option<mpsc::Receiver<Duration>>, String> {
    let p = open(map, owner, &r.environment, &r.id)?;
    if !p.takes_reading {
        return Ok(None);
    }
    let (tell, told) = mpsc::sync_channel(1);
    p.read = Some(tell);
    Ok(Some(told))
}

/// What a yes comes to is waited for. A no needs no word back: whatever
/// becomes of it, the request is refused.
fn decide(map: &mut PendingMap, owner: u64, a: Answer) -> Result<Option<Told>, String> {
    let p = open(map, owner, &a.environment, &a.id)?;
    if a.remember && (!a.allow || p.remember_folders.is_empty() || !cfg!(windows)) {
        return Err("These host-read folders cannot be remembered.".into());
    }
    if !a.allow {
        p.response = Some(Decision::Deny);
        return Ok(None);
    }
    let keeps = a.remember || !p.networks.is_empty();
    p.response = Some(if keeps { Decision::Remember { folders: a.remember } } else { Decision::Once });
    let (tell, result) = mpsc::sync_channel(1);
    let sent = Arc::new(AtomicBool::new(false));
    p.told = Some(Teller { sent: sent.clone(), result: tell });
    Ok(Some(Told { sent, result }))
}

pub(super) fn answer(owner: u64, a: Answer) -> Result<(), String> {
    let (env, id) = (a.environment.clone(), a.id.clone());
    let told = decide(&mut PENDING.lock().unwrap(), owner, a)?;
    told.map_or(Ok(()), |told| outcome(&env, &id, &told, Duration::from_secs(8)))
}

/// How the yes went. One not sent by then is taken back, so that what the
/// person is told stays true.
fn outcome(env: &EnvironmentId, id: &str, told: &Told, within: Duration) -> Result<(), String> {
    if let Ok(result) = told.result.recv_timeout(within) {
        return result;
    }
    // `Claim::begin` sets `sent` under this lock.
    let mut pending = PENDING.lock().unwrap();
    if let Ok(result) = told.result.try_recv() {
        return result;
    }
    if told.sent.load(Ordering::Acquire) {
        return Err(UNSURE.into());
    }
    if let Some(p) = pending.get_mut(env).filter(|p| p.id == id) {
        p.taken_back = true;
        p.told = None;
    }
    Err(UNDELIVERED.into())
}

struct Claim {
    env: EnvironmentId,
    id: String,
    window: u64,
}

impl Claim {
    fn take(entry: &Entry, q: &Question, asked: Instant) -> Result<Self, String> {
        let env = entry.record.id.clone();
        let window = coreproc::approval_window().ok_or(INVALID)?;
        register(&mut PENDING.lock().unwrap(), env.clone(), window, q, asked, sidecar::takes_reading(entry))?;
        let claim = Self { env, id: q.id.clone(), window };
        let mut q = q.clone();
        q.pass_on(asked.elapsed());
        if !coreproc::held_request(window, json!({"name":entry.record.name,"id":q.id,"question":q})) {
            return Err(INVALID.into());
        }
        Ok(claim)
    }

    fn result(&self) -> Result<Option<Decision>, String> {
        if coreproc::approval_window() != Some(self.window) {
            return Err(INVALID.into());
        }
        self.answered()
    }

    /// An error once no answer is to be sent. That its time is over is none: `open`
    /// takes no answer any more, one given before still goes out, and the request
    /// itself ends as the proxy, whose time is over last, lists it no more. To end
    /// the link here would tell the command of that, not of its time.
    fn answered(&self) -> Result<Option<Decision>, String> {
        let map = PENDING.lock().unwrap();
        let p = map.get(&self.env).filter(|p| self.id == p.id && !p.taken_back).ok_or(INVALID)?;
        Ok(p.response)
    }

    /// The person reads it: the time it is to have now, and who waits to hear
    /// that the proxy gives it.
    fn read(&self) -> Option<(Clock, mpsc::SyncSender<Duration>)> {
        let mut map = PENDING.lock().unwrap();
        let p = map.get_mut(&self.env).filter(|p| p.id == self.id)?;
        let tell = p.read.take().filter(|_| !p.over())?;
        let mut clock = p.clock;
        clock.act(Instant::now());
        Some((clock, tell))
    }

    fn goes_by(&self, clock: Clock) {
        if let Some(p) = PENDING.lock().unwrap().get_mut(&self.env).filter(|p| p.id == self.id) {
            p.clock = clock;
        }
    }

    /// The answer goes out now. Not if it was taken back since it was read.
    fn begin(&self, decision: Decision) -> bool {
        let map = PENDING.lock().unwrap();
        let Some(p) = map.get(&self.env).filter(|p| p.id == self.id && p.response == Some(decision) && !p.taken_back) else {
            return false;
        };
        if let Some(told) = &p.told {
            told.sent.store(true, Ordering::Release);
        }
        true
    }

    fn teller(&self) -> Option<Teller> {
        PENDING.lock().unwrap().get_mut(&self.env).filter(|p| p.id == self.id)?.told.take()
    }

    /// What the approval keeps: the networks, and the folders where the
    /// person said so.
    fn grants(&self) -> (Vec<String>, Vec<String>) {
        let pending = PENDING.lock().unwrap();
        let Some(p) = pending.get(&self.env).filter(|p| p.id == self.id) else { return Default::default() };
        let folders = matches!(p.response, Some(Decision::Remember { folders: true }));
        (p.networks.iter().map(|n| n.id.clone()).collect(), if folders { p.remember_folders.clone() } else { Vec::new() })
    }
}

/// What an approval is to be remembered as, kept with the environment it was
/// asked for as it stood then, and only while that is not being removed.
pub(super) fn keep(
    root: &std::path::Path,
    entry: &Entry,
    networks: Vec<super::store::NetworkGrant>,
    folders: Vec<String>,
) -> Result<(), String> {
    let receipt = fingerprint(entry);
    Store::give_grants(
        root,
        &entry.record.id,
        |current| fingerprint(current) == receipt,
        |grants| {
            super::net_join::add_networks(grants, networks)?;
            #[cfg(windows)]
            super::host_read::add_folders(grants, folders)?;
            #[cfg(not(windows))]
            let _ = folders;
            Ok(())
        },
    )
}

impl Drop for Claim {
    fn drop(&mut self) {
        PENDING.lock().unwrap().remove(&self.env);
        coreproc::held_request(self.window, json!({"id":self.id}));
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    version: u32,
    accepted: bool,
    held: Option<Question>,
    probe: Option<Probe>,
    #[cfg_attr(not(windows), allow(dead_code))]
    missing: Option<Vec<String>>,
}

fn read(reader: &mut impl BufRead, env: &EnvironmentId) -> Result<Reply, String> {
    let mut line = Vec::new();
    reader.take(16384).read_until(b'\n', &mut line).map_err(|_| INVALID)?;
    if !line.ends_with(b"\n") {
        return Err(INVALID.into());
    }
    let reply: Reply = serde_json::from_slice(&line).map_err(|_| INVALID)?;
    if reply.version != 1
        || !reply.accepted
        || reply.held.as_ref().is_some_and(|q| q.environment != *env || !q.valid())
        || reply.probe.as_ref().is_some_and(|probe| {
            probe.environment != env.as_str()
                || probe.id.len() != 32
                || !probe.id.bytes().all(|c| c.is_ascii_hexdigit())
                || match probe.action {
                    Action::NetworkCheck | Action::NetworkVerify => {
                        !probe.binds.is_empty()
                            || !(1..=NETWORK_LIMIT).contains(&probe.network_ids.len())
                            || probe.network_ids.iter().any(|id| !valid_id(id))
                            || !probe.network_join.as_ref().is_some_and(|join| join.valid(&probe.network_ids))
                    }
                    Action::Commit | Action::Release => {
                        !probe.binds.is_empty() || !probe.network_ids.is_empty() || probe.network_join.is_some()
                    }
                    _ => !(1..=32).contains(&probe.binds.len()) || !probe.network_ids.is_empty() || probe.network_join.is_some(),
                }
        })
    {
        return Err(INVALID.into());
    }
    Ok(reply)
}

pub(super) struct Watch {
    down: Arc<AtomicBool>,
    _lifetime: mpsc::Sender<()>,
    thread: std::thread::JoinHandle<()>,
}
impl Watch {
    pub fn offline(&self) -> bool {
        self.down.load(Ordering::Acquire)
    }
    pub fn finished(&self) -> bool {
        self.thread.is_finished()
    }
}

pub(super) fn watch(entry: &Entry) -> Option<Watch> {
    #[cfg(tonarius_test)]
    if std::env::var_os("TONARIUS_TEST_PROXY_ANSWERS").is_some() {
        return None;
    }
    if !entry.ready || entry.recovery || entry.removal.is_some() || entry.update.is_some() {
        return None;
    }
    let entry = entry.clone();
    let down = Arc::new(AtomicBool::new(false));
    let state = down.clone();
    let (tx, rx) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("tonarius-sidecar".into())
        .spawn(move || {
            let mut delay = 1;
            loop {
                let at = Instant::now();
                let _ = listen(&entry, &rx, &state);
                state.store(entry.sidecar.process.is_some(), Ordering::Release);
                if at.elapsed() > Duration::from_secs(30) {
                    delay = 1
                }
                if !matches!(rx.recv_timeout(Duration::from_secs(delay)), Err(mpsc::RecvTimeoutError::Timeout)) {
                    return;
                }
                delay = (delay * 2).min(30);
            }
        })
        .ok()?;
    Some(Watch { down, _lifetime: tx, thread })
}

/// What the link needs of the rest of the core.
trait Host: Send + Sync + 'static {
    fn environment(&self) -> &EnvironmentId;
    /// `asked`: when the proxy was asked for it.
    fn take(&self, question: &Question, asked: Instant) -> Result<Claim, String>;
    fn result(&self, claim: &Claim) -> Result<Option<Decision>, String>;
    /// Whether the environment is still what the link was opened for.
    fn current(&self) -> Result<bool, String>;
    /// The networks its guest may see.
    fn visible(&self) -> Vec<String>;
    /// This one and `save` run on a thread of their own.
    fn resolve(&self, probe: &Probe, until: &Until) -> ProbeResolution;
    fn save(&self, networks: &[String], folders: &[String], until: &Until) -> Result<(), String>;
    /// Whether the proxy on the link knows `late`.
    fn takes_late(&self) -> bool;
    #[cfg(windows)]
    fn unconfirmed(&self, missing: &mut Missing) -> Result<BTreeSet<String>, String>;
    #[cfg(windows)]
    fn reconcile(&self, absent: &BTreeSet<String>, until: &Until);
}

#[cfg(windows)]
type Missing<'a> = dyn FnMut(&[String]) -> Result<Vec<String>, String> + 'a;

struct Core(Entry);

impl Host for Core {
    fn environment(&self) -> &EnvironmentId {
        &self.0.record.id
    }

    fn take(&self, question: &Question, asked: Instant) -> Result<Claim, String> {
        Claim::take(&self.0, question, asked)
    }

    fn result(&self, claim: &Claim) -> Result<Option<Decision>, String> {
        claim.result()
    }

    fn current(&self) -> Result<bool, String> {
        // A registry change invalidates approval even before the
        // next fleet scan has retired this worker.
        let snapshot = Store::snapshot(&crate::paths::data_dir())?;
        Ok(snapshot.iter().any(|r| r.record.id == self.0.record.id && fingerprint(r) == fingerprint(&self.0)))
    }

    fn visible(&self) -> Vec<String> {
        if self.current().unwrap_or(false) {
            super::net_join::visible_ids(&self.0).unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    fn resolve(&self, probe: &Probe, until: &Until) -> ProbeResolution {
        if !self.current().unwrap_or(false) {
            return ProbeResolution { why: "the environment is not as it was when its link began".into(), ..Default::default() };
        }
        if let Some(join) = &probe.network_join {
            let verify = probe.action == Action::NetworkVerify;
            let checked = super::net_join::check(&self.0, &probe.network_ids, join, verify, until.at);
            let dns_conflict = matches!(&checked, Err(why) if why == DNS_CONFLICT);
            return ProbeResolution { networks: checked.ok(), dns_conflict, ..Default::default() };
        }
        #[cfg(windows)]
        {
            match super::host_read::probe(&self.0, probe, until) {
                Ok(resolved) => ProbeResolution { resolved: Some(resolved), ..Default::default() },
                Err(failure) => {
                    ProbeResolution { blocked_by: failure.blocked_by, full: failure.full, why: failure.why, ..Default::default() }
                }
            }
        }
        #[cfg(not(windows))]
        ProbeResolution::default()
    }

    fn save(&self, networks: &[String], _folders: &[String], until: &Until) -> Result<(), String> {
        let networks = super::net_join::verify_networks(&self.0, networks, until.at)?;
        #[cfg(windows)]
        let folders = if _folders.is_empty() { Vec::new() } else { super::host_read::verify_folders(_folders)? };
        #[cfg(not(windows))]
        let folders = Vec::new();
        if until.over() {
            return Err("Tonarius could not check in time what to save, and saved nothing.".into());
        }
        keep(&crate::paths::data_dir(), &self.0, networks, folders)
    }

    fn takes_late(&self) -> bool {
        sidecar::takes_late(&self.0)
    }

    #[cfg(windows)]
    fn unconfirmed(&self, missing: &mut Missing) -> Result<BTreeSet<String>, String> {
        super::host_read::unconfirmed(&self.0, missing)
    }

    #[cfg(windows)]
    fn reconcile(&self, absent: &BTreeSet<String>, until: &Until) {
        // Housekeeping may retry on a subsequent idle pass.
        let _ = super::host_read::reconcile(&self.0, absent, until, || self.current());
    }
}

/// The two clocks of a link.
#[derive(Clone, Copy)]
struct Clocks {
    /// How long an exchange may take before the link counts as dead. The relay
    /// in the container gives up after ten seconds without one.
    stall: Duration,
    /// How long a check or a save may take. The exchanges go on meanwhile.
    check: Duration,
}

const CLOCKS: Clocks = Clocks { stall: Duration::from_secs(7), check: check::LIMIT };

fn listen(e: &Entry, rx: &mpsc::Receiver<()>, down: &AtomicBool) -> Result<(), String> {
    let (relay, out, input) = Relay::spawn(sidecar::control(e)?).map_err(|_| INVALID)?;
    let stop = relay.stop();
    talk(&Arc::new(Core(e.clone())), CLOCKS, BufReader::new(out), input, move || stop.close(), rx, down)
}

fn talk(
    host: &Arc<impl Host>,
    clocks: Clocks,
    mut reader: impl BufRead,
    mut writer: impl Write,
    close: impl FnOnce() + Send,
    rx: &mpsc::Receiver<()>,
    down: &AtomicBool,
) -> Result<(), String> {
    std::thread::scope(|scope| {
        let (beat, timer) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .spawn_scoped(scope, move || loop {
                match timer.recv_timeout(clocks.stall) {
                    Ok(()) => (),
                    Err(mpsc::RecvTimeoutError::Timeout) => return close(),
                    Err(_) => return,
                }
            })
            .map_err(|_| INVALID)?;
        let exchange = |command: Value| {
            writeln!(writer, "{}", json!({"version":1,"command":command})).map_err(|_| INVALID)?;
            let q = read(&mut reader, host.environment())?;
            let _ = beat.try_send(());
            Ok::<_, String>(q)
        };
        serve(host, clocks.check, rx, down, exchange)
    })
}

type Offers<T = String> = HashMap<String, (Instant, Vec<T>)>;

#[derive(Default)]
struct ProbeResolution {
    resolved: Option<Vec<Resolved>>,
    blocked_by: Option<String>,
    networks: Option<Vec<Network>>,
    dns_conflict: bool,
    full: Option<tonarius_docker_proxy::host_bind::Full>,
    /// Why a bind was refused, for the log of this PC alone. The guest has less
    /// of it (`host_bind::refusal`).
    why: String,
}

impl ProbeResolution {
    /// Refused with nothing said of why.
    fn unexplained(&self) -> bool {
        self.resolved.is_none() && self.networks.is_none() && self.blocked_by.is_none() && self.full.is_none() && !self.dns_conflict
    }
}

fn cache_offer<T>(offers: &mut Offers<T>, id: String, values: Vec<T>) {
    if values.is_empty() {
        return;
    }
    if offers.len() >= 128 {
        if let Some(oldest) = offers.iter().min_by_key(|(_, (at, _))| *at).map(|(key, _)| key.clone()) {
            offers.remove(&oldest);
        }
    }
    offers.insert(id, (Instant::now(), values));
}

fn offer_remember(question: &mut Question, offers: &Offers) {
    question.remember_folders = offers.get(&question.id).map(|(_, folders)| folders.clone()).unwrap_or_default();
    if !question.valid() {
        question.remember_folders.clear();
    }
}

fn fit_network_preview(question: &mut Question) {
    if !question.networks.is_empty() && !question.valid() {
        // Keep the approval targets and risk details when the membership snapshot will not fit.
        for network in &mut question.networks {
            network.omitted += network.members.len();
            network.members.clear();
        }
    }
}

/// How many refused binds a link puts into the log in a span. A guest can have
/// them refused as fast as it likes, and the log has room for weeks.
const REFUSALS: u32 = 20;
const REFUSALS_SPAN: Duration = Duration::from_secs(3600);

/// The log's line for a refused bind, None past the limit.
fn refused_line(said: &mut (Instant, u32), environment: &EnvironmentId, action: Action, why: &str) -> Option<String> {
    let when = match action {
        Action::Check => "before anyone was asked",
        Action::Reserve => "as its container was to be created",
        Action::Verify => "as its container was to start",
        _ => return None,
    };
    if said.0.elapsed() >= REFUSALS_SPAN {
        *said = (Instant::now(), 0);
    }
    said.1 = said.1.saturating_add(1);
    let last = match said.1.cmp(&REFUSALS) {
        std::cmp::Ordering::Less => "",
        std::cmp::Ordering::Equal => " Further ones are left out of this log for up to an hour.",
        std::cmp::Ordering::Greater => return None,
    };
    Some(format!("a Windows bind of environment {} was refused {when}: {why}{last}", environment.as_str()))
}

/// The check the proxy waits for. It hands them out one at a time.
enum Stage {
    Idle,
    /// An earlier one still runs. This one's time counts all the same.
    Waiting(Arc<Probe>, Instant),
    /// Its result is None where the time ran out on it.
    Running(Arc<Probe>, Job<Option<ProbeResolution>>),
}

/// What a link has under way beside its exchanges, and what it keeps of the
/// checks until their question comes up.
struct Link<H> {
    host: Arc<H>,
    limit: Duration,
    offers: Offers,
    network_offers: Offers<NetworkJoin>,
    granted: Option<Instant>,
    stage: Stage,
    saving: Option<Job<()>>,
    /// Since when refused binds are counted for the log, and how many.
    refusals: (Instant, u32),
    /// Dropped with the link, which calls it off.
    #[cfg(windows)]
    _sweeping: Option<Job<()>>,
    #[cfg(windows)]
    swept: Instant,
}

impl<H: Host> Link<H> {
    fn new(host: Arc<H>, limit: Duration) -> Self {
        Self {
            host,
            limit,
            offers: Offers::new(),
            network_offers: Offers::new(),
            granted: None,
            stage: Stage::Idle,
            saving: None,
            refusals: (Instant::now(), 0),
            #[cfg(windows)]
            _sweeping: None,
            #[cfg(windows)]
            swept: Instant::now(),
        }
    }

    fn list(&mut self, exchange: &mut impl FnMut(Value) -> Result<Reply, String>) -> Result<Option<Question>, String> {
        if self.granted.is_none_or(|last| last.elapsed() >= Duration::from_secs(1)) {
            let started = Instant::now();
            let ids = self.host.visible();
            // A slow registry read should not extend the life of an old snapshot.
            let ids = if started.elapsed() < Duration::from_secs(1) { ids } else { Vec::new() };
            exchange(json!({"op":"set_network_grants","ids":ids}))?;
            self.granted = Some(Instant::now());
        }
        let mut held = exchange(json!({"op":"list"}))?.held;
        if let Some(q) = &mut held {
            // The sidecar supplies only the claim ID. Keep the
            // native result with a claimed question even after probes
            // have filled the unclaimed cache.
            if let Some(p) = PENDING.lock().unwrap().get(self.host.environment()).filter(|p| p.id == q.id) {
                q.remember_folders = p.remember_folders.clone();
                q.networks = p.networks.clone();
            } else {
                offer_remember(q, &self.offers);
                q.networks = self.network_offers.get(&q.id).map(|(_, networks)| networks.clone()).unwrap_or_default();
            }
            fit_network_preview(q);
            if !q.valid() {
                q.remember_folders.clear();
            }
            if q.joins_network == q.networks.is_empty() || !q.valid() {
                return Err(INVALID.into());
            }
        }
        Ok(held)
    }

    /// One step with what the proxy wants looked up, a `TICK` at most. True
    /// where it did something or waited, so that no idle wait is due.
    fn checks(&mut self, exchange: &mut impl FnMut(Value) -> Result<Reply, String>, idle: bool) -> Result<bool, String> {
        // The join that was approved is looked at only once its grant is kept.
        // A check from before the approval goes on and has its result sent.
        if let Some(job) = &self.saving {
            let next = matches!(self.stage, Stage::Idle);
            if !matches!(job.wait(if next { TICK } else { Duration::ZERO }), Outcome::Running) {
                self.saving = None;
            } else if next {
                return Ok(true);
            }
        }
        if matches!(self.stage, Stage::Idle) {
            let Some(probe) = exchange(json!({"op":"bind_probe"}))?.probe else {
                self.sweep(exchange, idle);
                return Ok(false);
            };
            self.stage = Stage::Waiting(Arc::new(probe), Instant::now() + self.limit);
        }
        if let Stage::Waiting(probe, until) = &self.stage {
            if let Some(slot) = Slot::take(self.host.environment(), Kind::Probe) {
                let (host, asked) = (self.host.clone(), probe.clone());
                let job = slot.run(*until, move |until| {
                    let found = host.resolve(&asked, until);
                    (!found.unexplained() || !until.over()).then_some(found)
                });
                self.stage = Stage::Running(probe.clone(), job);
            }
        }
        let (probe, found) = match &self.stage {
            Stage::Idle => return Ok(false),
            Stage::Waiting(_, until) if Instant::now() < *until => {
                std::thread::sleep(TICK);
                return Ok(true);
            }
            Stage::Waiting(probe, _) => (probe.clone(), None),
            Stage::Running(probe, job) => match job.wait(TICK) {
                Outcome::Running => return Ok(true),
                Outcome::Done(found) => (probe.clone(), found),
                Outcome::Lost => {
                    crate::log::warn("core", "the check of a Docker request did not end in time; the request is refused");
                    (probe.clone(), None)
                }
            },
        };
        self.stage = Stage::Idle;
        let reply = self.reply(&probe, found);
        exchange(reply)?;
        Ok(true)
    }

    fn reply(&mut self, probe: &Probe, found: Option<ProbeResolution>) -> Value {
        self.offers.retain(|_, (at, _)| at.elapsed() < DEADLINE);
        self.network_offers.retain(|_, (at, _)| at.elapsed() < DEADLINE);
        // A proxy without the mark would close the link over `late`, and the open
        // question with it. It gets a refusal with no reason.
        let found = found.or_else(|| (!self.host.takes_late()).then(ProbeResolution::default));
        let Some(ProbeResolution { resolved, blocked_by, networks, dns_conflict, full, why }) = found else {
            return json!({"op":"bind_result","id":probe.id,"late":true});
        };
        let mut reply = json!({"op":"bind_result","id":probe.id,"resolved":resolved,"blocked_by":blocked_by,"networks":networks,
            "dns_conflict":dns_conflict,"full":full});
        let emptied = reply.to_string().len() > 16000;
        let why = if emptied { "what was found is too long to send to the Docker proxy" } else { &why };
        if (emptied || resolved.is_none()) && !probe.binds.is_empty() && !why.is_empty() {
            if let Some(line) = refused_line(&mut self.refusals, self.host.environment(), probe.action, why) {
                crate::log::info("environments", &line);
            }
        }
        if emptied {
            reply["resolved"] = Value::Null;
            reply["networks"] = Value::Null;
        } else if probe.action == Action::NetworkCheck {
            if let Some(networks) = networks {
                let joins = networks
                    .into_iter()
                    .filter(|network| !network.granted)
                    .map(|network| NetworkJoin { id: network.id, name: network.name, members: network.members, omitted: network.omitted })
                    .collect();
                cache_offer(&mut self.network_offers, probe.id.clone(), joins);
            }
        } else if probe.action == Action::Check && probe.binds.iter().all(|bind| bind.read_only) {
            if let Some(result) = resolved {
                let mut folders = result.into_iter().filter_map(|bind| bind.remember_folder).collect::<Vec<_>>();
                folders.sort_unstable();
                folders.dedup();
                cache_offer(&mut self.offers, probe.id.clone(), folders);
            }
        }
        reply
    }

    /// Keeps what an approval that went out grants, and says how that went.
    fn save(&mut self, claim: &Claim) {
        let Some(told) = claim.teller() else { return };
        let (networks, folders) = claim.grants();
        let once = networks.is_empty();
        let said = move |why: String| if once { format!("Docker accepted the one-time approval. {why}") } else { why };
        let Some(slot) = Slot::take(self.host.environment(), Kind::Save) else {
            return told.tell(Err(said("Tonarius is still saving an earlier approval, and saved nothing of this one.".into())));
        };
        let host = self.host.clone();
        self.saving = Some(slot.run(Instant::now() + self.limit, move |until| {
            told.tell(host.save(&networks, &folders, until).map_err(said));
        }));
    }

    #[cfg(windows)]
    fn sweep(&mut self, exchange: &mut impl FnMut(Value) -> Result<Reply, String>, idle: bool) {
        if !idle || self.swept.elapsed() < Duration::from_secs(60) {
            return;
        }
        self.swept = Instant::now();
        let Some(slot) = Slot::take(self.host.environment(), Kind::Sweep) else { return };
        let absent = self
            .host
            .unconfirmed(&mut |ids| exchange(json!({"op":"bind_missing","ids":ids}))?.missing.ok_or_else(|| INVALID.into()))
            .unwrap_or_default();
        if !absent.is_empty() {
            let host = self.host.clone();
            self._sweeping = Some(slot.run(Instant::now() + Duration::from_secs(60), move |until| host.reconcile(&absent, until)));
        }
    }

    #[cfg(not(windows))]
    fn sweep(&mut self, _exchange: &mut impl FnMut(Value) -> Result<Reply, String>, _idle: bool) {}
}

fn serve(
    host: &Arc<impl Host>,
    limit: Duration,
    rx: &mpsc::Receiver<()>,
    down: &AtomicBool,
    mut exchange: impl FnMut(Value) -> Result<Reply, String>,
) -> Result<(), String> {
    let mut link = Link::new(host.clone(), limit);
    let mut pending: Option<Claim> = None;
    let mut waiting = false;
    loop {
        if !matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            return Ok(());
        }
        let asked = Instant::now();
        let current = link.list(&mut exchange)?;
        down.store(false, Ordering::Release);
        if pending.as_ref().map(|p| &p.id) != current.as_ref().map(|q| &q.id) {
            pending = None;
            if let Some(q) = current {
                pending = Some(host.take(&q, asked)?);
                waiting = q.waiting;
            }
        } else if let (Some(claim), Some(q)) = (&pending, current.as_ref().filter(|q| q.waiting != waiting)) {
            // Update only the existing dialog on the original attachment.
            if !coreproc::held_request(claim.window, json!({"id":q.id,"question":q})) {
                return Err(INVALID.into());
            }
            waiting = q.waiting;
        }
        if let Some(claim) = &pending {
            if let Some(decision) = host.result(claim)? {
                if !host.current()? || !matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                    return Err(INVALID.into());
                }
                if host.result(claim)? != Some(decision) || !claim.begin(decision) {
                    // Taken back meanwhile. The command hears that its link closed.
                    return Err(INVALID.into());
                }
                exchange(json!({"op":if decision == Decision::Deny {"deny"} else {"approve"},"id":claim.id}))?;
                if matches!(decision, Decision::Remember { .. }) {
                    link.save(claim);
                } else if let Some(told) = claim.teller() {
                    told.tell(Ok(()));
                }
                pending = None;
            } else if let Some((clock, tell)) = claim.read() {
                // The proxy's time first, and from when it hears of it, so that
                // it never ends before the one the person is shown.
                let left = clock.left(Instant::now());
                exchange(json!({"op":"reading","id":claim.id,"left_ms":left.as_millis() as u64}))?;
                claim.goes_by(clock);
                let _ = tell.try_send(left);
            }
        }
        if !matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            return Ok(());
        }
        // Drain queued probes without idle delays, yielding to held answers between probes.
        if link.checks(&mut exchange, pending.is_none())? {
            continue;
        }
        if !matches!(rx.recv_timeout(TICK), Err(mpsc::RecvTimeoutError::Timeout)) {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Resolve = dyn Fn(&Probe, &Until) -> ProbeResolution + Send + Sync;
    type Save = dyn Fn(&[String], &[String], &Until) -> Result<(), String> + Send + Sync;

    /// The core around a link, with window 42 on it.
    struct Desk {
        env: EnvironmentId,
        current: AtomicBool,
        window: AtomicBool,
        takes_late: bool,
        takes_reading: bool,
        resolve: Box<Resolve>,
        save: Box<Save>,
    }

    /// `resolve` and `save` run on a check's thread, which swallows a panic: a
    /// test looks at what came of them.
    impl Desk {
        fn new(env: &EnvironmentId, resolve: impl Fn(&Probe, &Until) -> ProbeResolution + Send + Sync + 'static) -> Self {
            Self {
                env: env.clone(),
                current: AtomicBool::new(true),
                window: AtomicBool::new(true),
                takes_late: true,
                takes_reading: true,
                resolve: Box::new(resolve),
                save: Box::new(|_, _, _| Err("one-time replies are never saved".into())),
            }
        }
    }

    impl Host for Desk {
        fn environment(&self) -> &EnvironmentId {
            &self.env
        }
        fn take(&self, q: &Question, asked: Instant) -> Result<Claim, String> {
            register(&mut PENDING.lock().unwrap(), self.env.clone(), 42, q, asked, self.takes_reading)?;
            Ok(Claim { window: 42, env: self.env.clone(), id: q.id.clone() })
        }
        fn result(&self, claim: &Claim) -> Result<Option<Decision>, String> {
            if !self.window.load(Ordering::Acquire) {
                return Err(INVALID.into());
            }
            claim.answered()
        }
        fn current(&self) -> Result<bool, String> {
            Ok(self.current.load(Ordering::Acquire))
        }
        fn visible(&self) -> Vec<String> {
            Vec::new()
        }
        fn resolve(&self, probe: &Probe, until: &Until) -> ProbeResolution {
            (self.resolve)(probe, until)
        }
        fn save(&self, networks: &[String], folders: &[String], until: &Until) -> Result<(), String> {
            (self.save)(networks, folders, until)
        }
        fn takes_late(&self) -> bool {
            self.takes_late
        }
        #[cfg(windows)]
        fn unconfirmed(&self, _missing: &mut Missing) -> Result<BTreeSet<String>, String> {
            Ok(BTreeSet::new())
        }
        #[cfg(windows)]
        fn reconcile(&self, _absent: &BTreeSet<String>, _until: &Until) {}
    }

    /// The sidecar's end of a link: what it holds, what it wants looked up and
    /// what it was told.
    #[derive(Default)]
    struct Proxy {
        held: Option<Value>,
        probes: std::collections::VecDeque<Value>,
        told: Vec<Value>,
        lists: usize,
    }

    impl Proxy {
        fn reply(&mut self, frame: &Value) -> Value {
            let command = &frame["command"];
            let mut reply = json!({"version":1,"accepted":true});
            match command["op"].as_str().unwrap() {
                "list" => {
                    self.lists += 1;
                    reply["held"] = json!(self.held);
                }
                // The first until it has its result, as the real one does.
                "bind_probe" => reply["probe"] = json!(self.probes.front()),
                "set_network_grants" => (),
                "reading" => {
                    assert_eq!(self.held.as_ref().unwrap()["id"], command["id"]);
                    self.told.push(command.clone());
                }
                op => {
                    if op == "bind_result" {
                        assert_eq!(self.probes.pop_front().unwrap()["id"], command["id"]);
                    } else {
                        assert_eq!(self.held.take().unwrap()["id"], command["id"]);
                    }
                    self.told.push(command.clone());
                }
            }
            reply
        }
    }

    fn asks(env: &EnvironmentId, id: &str, network: Option<&str>) -> Value {
        let bind = json!([{"source":r"E:\work","read_only":true}]);
        let Some(network) = network else { return json!({"id":id,"environment":env,"binds":bind,"action":"check"}) };
        let join = json!({"container":null,"name":"client","hostname":"client","aliases":{(network):[]}});
        json!({"id":id,"environment":env,"binds":[],"network_ids":[network],"network_join":join,"action":"network_verify"})
    }

    /// Runs `during` beside a link whose clocks are short, and says whether the
    /// link was closed as dead and how it ended.
    fn linked(desk: Desk, check: Duration, proxy: &Mutex<Proxy>, during: impl FnOnce()) -> (bool, Result<(), String>) {
        let (to_proxy, writer) = std::io::pipe().unwrap();
        let (reader, mut from_proxy) = std::io::pipe().unwrap();
        let (stop, rx) = mpsc::channel();
        let dead = AtomicBool::new(false);
        let clocks = Clocks { stall: Duration::from_millis(1500), check };
        let ended = std::thread::scope(|scope| {
            scope.spawn(move || {
                for line in BufReader::new(to_proxy).lines() {
                    let reply = proxy.lock().unwrap().reply(&serde_json::from_str(&line.unwrap()).unwrap());
                    if writeln!(from_proxy, "{reply}").is_err() {
                        return;
                    }
                }
            });
            let (host, dead) = (Arc::new(desk), &dead);
            let link = scope.spawn(move || {
                talk(&host, clocks, BufReader::new(reader), writer, || dead.store(true, Ordering::Release), &rx, &AtomicBool::new(true))
            });
            // Dropped here too where `during` fails, which ends the link.
            let stop = stop;
            during();
            let _ = stop.send(());
            link.join().unwrap()
        });
        (dead.load(Ordering::Acquire), ended)
    }

    /// A question to join the network, the check that comes before it and what
    /// that finds.
    fn joining(env: &EnvironmentId, id: &str, network: &str) -> (Value, Value, Network) {
        let mut q = question(env, id);
        q.joins_network = true;
        let mut first = asks(env, id, Some(network));
        first["action"] = json!("network_check");
        (json!(q), first, Network { id: network.into(), name: "dev".into(), granted: false, members: vec![], omitted: 0 })
    }

    fn eventually(what: &str, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn asked(env: &EnvironmentId) -> bool {
        PENDING.lock().unwrap().contains_key(env)
    }

    fn yes(env: &EnvironmentId, id: &str) -> Answer {
        Answer { environment: env.clone(), id: id.into(), allow: true, remember: false }
    }

    #[test]
    fn a_question_stays_up_and_its_yes_arrives_while_a_slow_check_runs() {
        let env = super::super::fresh_id();
        let id = "e".repeat(32);
        let (go, slow) = mpsc::channel::<()>();
        let slow = Mutex::new(slow);
        let desk = Desk::new(&env, move |_, _| {
            slow.lock().unwrap().recv().unwrap();
            ProbeResolution { resolved: Some(vec![]), ..Default::default() }
        });
        let proxy = Mutex::new(Proxy {
            held: Some(json!(question(&env, &id))),
            probes: [asks(&env, &"a".repeat(32), None)].into(),
            ..Default::default()
        });
        let (dead, ended) = linked(desk, Duration::from_secs(60), &proxy, || {
            eventually("the question", || asked(&env));
            // Longer than the link may be silent.
            std::thread::sleep(Duration::from_millis(2500));
            assert!(asked(&env), "the question went with the check still running");
            answer(42, yes(&env, &id)).unwrap();
            assert_eq!(proxy.lock().unwrap().told, [json!({"op":"approve","id":id})]);
            go.send(()).unwrap();
            eventually("the check's result", || proxy.lock().unwrap().told.len() == 2);
        });
        assert!(!dead, "a link at work was closed as dead");
        ended.unwrap();
        assert_eq!(proxy.lock().unwrap().told[1]["resolved"], json!([]));
    }

    #[test]
    fn a_check_that_never_ends_is_refused_and_so_is_the_next_with_the_question_still_up() {
        // A proxy without the mark, one kept running over an update, is not told why.
        for takes_late in [true, false] {
            let env = super::super::fresh_id();
            let id = "e".repeat(32);
            let (go, hung) = mpsc::channel::<()>();
            let hung = Mutex::new(hung);
            let begun = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let count = begun.clone();
            let mut desk = Desk::new(&env, move |_, _| {
                count.fetch_add(1, Ordering::AcqRel);
                let _ = hung.lock().unwrap().recv();
                ProbeResolution { resolved: Some(vec![]), ..Default::default() }
            });
            desk.takes_late = takes_late;
            let probes = ["a", "b"].map(|c| asks(&env, &c.repeat(32), None));
            let proxy = Mutex::new(Proxy { held: Some(json!(question(&env, &id))), probes: probes.into(), ..Default::default() });
            let (dead, ended) = linked(desk, Duration::from_millis(600), &proxy, || {
                eventually("both refusals", || proxy.lock().unwrap().told.len() == 2);
                let told = std::mem::take(&mut proxy.lock().unwrap().told);
                let refused = |c: &str| match takes_late {
                    true => json!({"op":"bind_result","id":c.repeat(32),"late":true}),
                    false => json!({"op":"bind_result","id":c.repeat(32),"resolved":null,"blocked_by":null,"networks":null,
                        "dns_conflict":false,"full":null}),
                };
                assert_eq!(told, ["a", "b"].map(refused));
                assert_eq!(begun.load(Ordering::Acquire), 1, "a second thread beside the hung one");
                answer(42, yes(&env, &id)).unwrap();
            });
            assert!(!dead);
            ended.unwrap();
            drop(go);
        }
    }

    #[test]
    fn why_a_bind_was_refused_goes_into_the_log_and_not_to_the_guest() {
        let env = super::super::fresh_id();
        let probe: Probe = serde_json::from_value(asks(&env, &"a".repeat(32), None)).unwrap();
        let mut link = Link::new(Arc::new(Desk::new(&env, |_, _| ProbeResolution::default())), Duration::from_secs(1));
        let mut sent = |why: &str| link.reply(&probe, Some(ProbeResolution { why: why.into(), ..Default::default() }));
        let real = sent(r"C:\Users\person: Tonarius protects the Windows user profile.");
        assert_eq!(real, sent(r"C:\Users\demo: Tonarius could not verify the Windows path."));
        assert_eq!(real, sent(""));
        assert_eq!(link.refusals.1, 2, "each with a reason is a line");
        // A path that passed, in an answer too long to send: refused as well.
        let found = |path: String| {
            let source = json!({"path":path,"read_only":true,"identity":"i","parents":[]});
            let resolved = serde_json::from_value(json!([{"source":source,"granted":true,"remember_folder":null}])).unwrap();
            Some(ProbeResolution { resolved: Some(resolved), ..Default::default() })
        };
        assert_eq!(real, link.reply(&probe, found("p".repeat(17000))));
        assert_eq!(link.refusals.1, 3);
        assert_ne!(real, link.reply(&probe, found("p".into())));
        assert_eq!(link.refusals.1, 3, "one that passed is no line");
    }

    #[test]
    fn a_guest_cannot_fill_the_log_with_refused_binds() {
        let env = super::super::fresh_id();
        let mut said = (Instant::now(), 0);
        let line = |said: &mut _| refused_line(said, &env, Action::Check, "why");
        let lines = (0..1000).filter_map(|_| line(&mut said)).collect::<Vec<_>>();
        assert_eq!(lines.len(), REFUSALS as usize);
        assert!(lines[0].ends_with("before anyone was asked: why") && lines[0].contains(env.as_str()), "{}", lines[0]);
        assert!(lines.last().unwrap().ends_with("Further ones are left out of this log for up to an hour."));
        // Housekeeping is no refusal of a bind.
        assert!(refused_line(&mut (Instant::now(), 0), &env, Action::Release, "why").is_none());
        if let Some(before) = Instant::now().checked_sub(REFUSALS_SPAN) {
            said.0 = before;
            assert!(line(&mut said).is_some(), "the next span has its own");
        }
    }

    #[test]
    fn a_yes_is_kept_before_the_join_is_looked_at_and_a_slow_save_holds_up_no_link() {
        let env = super::super::fresh_id();
        let (id, network) = ("e".repeat(32), "a".repeat(64));
        let (q, first, found) = joining(&env, &id, &network);
        let kept = Arc::new(Mutex::new(None));
        let (saved, seen) = (kept.clone(), kept.clone());
        let verify = asks(&env, &"b".repeat(32), Some(&network));
        let proxy = Arc::new(Mutex::new(Proxy { probes: [first].into(), ..Default::default() }));
        let theirs = proxy.clone();
        let mut desk = Desk::new(&env, move |probe, _| match probe.action {
            Action::NetworkCheck => ProbeResolution { networks: Some(vec![found.clone()]), ..Default::default() },
            // Granted once it is kept, as in the core.
            _ => ProbeResolution { networks: seen.lock().unwrap().is_some().then(Vec::new), ..Default::default() },
        });
        desk.save = Box::new(move |networks, folders, _| {
            // The command goes on at once and has its join looked at.
            theirs.lock().unwrap().probes.push_back(verify.clone());
            std::thread::sleep(Duration::from_millis(2500));
            *saved.lock().unwrap() = Some((networks.to_vec(), folders.to_vec()));
            Ok(())
        });
        let (dead, ended) = linked(desk, Duration::from_secs(60), &proxy, || {
            eventually("the first check", || proxy.lock().unwrap().told.len() == 1);
            proxy.lock().unwrap().held = Some(q);
            eventually("the question", || asked(&env));
            answer(42, yes(&env, &id)).unwrap();
            assert_eq!(*kept.lock().unwrap(), Some((vec![network], vec![])), "a yes that is kept says so once it is");
            eventually("the join's check", || proxy.lock().unwrap().told.len() == 3);
        });
        assert!(!dead, "a save closed the link");
        ended.unwrap();
        let told = &proxy.lock().unwrap().told;
        assert_eq!(told.iter().map(|c| c["op"].as_str().unwrap()).collect::<Vec<_>>(), ["bind_result", "approve", "bind_result"]);
        assert_eq!(told[2]["networks"], json!([]), "looked at before its grant was kept");
    }

    #[test]
    fn a_check_under_way_has_its_result_sent_while_an_approval_is_saved() {
        let env = super::super::fresh_id();
        let (id, network) = ("e".repeat(32), "a".repeat(64));
        let (q, first, found) = joining(&env, &id, &network);
        let (go, slow) = mpsc::channel::<()>();
        let (keep, saving) = mpsc::channel::<()>();
        let (slow, saving) = (Mutex::new(slow), Mutex::new(saving));
        let begun = Arc::new(AtomicBool::new(false));
        let begins = begun.clone();
        let mut desk = Desk::new(&env, move |probe, _| {
            if probe.action == Action::NetworkCheck {
                return ProbeResolution { networks: Some(vec![found.clone()]), ..Default::default() };
            }
            begins.store(true, Ordering::Release);
            let _ = slow.lock().unwrap().recv();
            ProbeResolution { resolved: Some(vec![]), ..Default::default() }
        });
        desk.save = Box::new(move |_, _, _| {
            let _ = saving.lock().unwrap().recv();
            Ok(())
        });
        let proxy = Mutex::new(Proxy { probes: [first].into(), ..Default::default() });
        let (dead, ended) = linked(desk, Duration::from_secs(60), &proxy, || {
            eventually("the first check", || proxy.lock().unwrap().told.len() == 1);
            {
                let mut proxy = proxy.lock().unwrap();
                proxy.held = Some(q);
                proxy.probes.push_back(asks(&env, &"b".repeat(32), None));
            }
            eventually("the question and the other check", || asked(&env) && begun.load(Ordering::Acquire));
            let told = decide(&mut PENDING.lock().unwrap(), 42, yes(&env, &id)).unwrap().unwrap();
            eventually("the approval", || proxy.lock().unwrap().told.len() == 2);
            go.send(()).unwrap();
            eventually("the other check's result", || proxy.lock().unwrap().told.len() == 3);
            assert_eq!(told.result.try_recv(), Err(mpsc::TryRecvError::Empty), "it is still being saved");
            keep.send(()).unwrap();
            assert_eq!(told.result.recv_timeout(Duration::from_secs(20)), Ok(Ok(())));
        });
        assert!(!dead);
        ended.unwrap();
        assert_eq!(proxy.lock().unwrap().told[2]["resolved"], json!([]));
    }

    /// The operator was told that nothing was allowed, and never said no: what
    /// the command hears is that its link closed, and no refusal of theirs
    /// makes it wait before the next.
    #[test]
    fn a_link_that_stalled_past_the_answers_wait_ends_with_neither_a_yes_nor_a_no_sent() {
        let env = super::super::fresh_id();
        let id = "e".repeat(32);
        let desk = Desk::new(&env, |_, _| ProbeResolution::default());
        let (_stop, rx) = mpsc::channel();
        let mut proxy = Proxy { held: Some(json!(question(&env, &id))), ..Default::default() };
        let mut stalls = 0;
        let ended = serve(&Arc::new(desk), Duration::from_secs(60), &rx, &AtomicBool::new(true), |command| {
            if command["op"] == "bind_probe" {
                // Its reply comes only once the wait for the yes is over.
                stalls += 1;
                let told = decide(&mut PENDING.lock().unwrap(), 42, yes(&env, &id)).unwrap().unwrap();
                assert_eq!(outcome(&env, &id, &told, Duration::from_millis(50)).unwrap_err(), UNDELIVERED);
            }
            let reply = proxy.reply(&json!({ "command": command }));
            read(&mut format!("{reply}\n").as_bytes(), &env)
        });
        assert_eq!((stalls, ended), (1, Err(INVALID.into())));
        assert_eq!(proxy.told, [] as [Value; 0]);
        assert!(!asked(&env));
    }

    #[test]
    fn a_yes_that_could_not_be_delivered_is_never_called_taken() {
        // Its link is gone before it was sent, and after.
        for sent in [false, true] {
            let env = super::super::fresh_id();
            let id = "e".repeat(32);
            let q = question(&env, &id);
            register(&mut PENDING.lock().unwrap(), env.clone(), 42, &q, Instant::now(), true).unwrap();
            let claim = Claim { window: 42, env: env.clone(), id: id.clone() };
            let told = decide(&mut PENDING.lock().unwrap(), 42, yes(&env, &id)).unwrap().unwrap();
            assert!(!claim.begin(Decision::Deny), "only what was decided goes out");
            assert!(!sent || claim.begin(Decision::Once));
            drop(claim);
            let why = outcome(&env, &id, &told, Duration::from_secs(20)).unwrap_err();
            assert_eq!(why, if sent { UNSURE } else { UNDELIVERED });
        }
        // Its link hangs. What the person was told holds: no yes follows, and no
        // no that they did not give.
        let env = super::super::fresh_id();
        let id = "e".repeat(32);
        register(&mut PENDING.lock().unwrap(), env.clone(), 42, &question(&env, &id), Instant::now(), true).unwrap();
        let claim = Claim { window: 42, env: env.clone(), id: id.clone() };
        let told = decide(&mut PENDING.lock().unwrap(), 42, yes(&env, &id)).unwrap().unwrap();
        assert_eq!(outcome(&env, &id, &told, Duration::ZERO).unwrap_err(), UNDELIVERED);
        assert!(claim.answered().is_err() && !claim.begin(Decision::Once) && !claim.begin(Decision::Deny));
        assert!(decide(&mut PENDING.lock().unwrap(), 42, yes(&env, &id)).is_err(), "answered twice");
    }

    #[test]
    fn host_bind_poll_drains_the_queue_and_remembers_only_host_verified_read_requests() {
        let env = super::super::fresh_id();
        let ids = (0..16).map(|i| format!("{i:032x}")).collect::<Vec<_>>();
        let mut proxy = Proxy::default();
        for (i, id) in ids.iter().enumerate() {
            let mut probe = asks(&env, id, None);
            probe["binds"][0]["read_only"] = json!(i != 15);
            proxy.probes.push_back(probe);
        }
        let desk = Desk::new(&env, |probe, _| ProbeResolution {
            resolved: Some(vec![Resolved {
                source: tonarius_docker_proxy::host_bind::Source {
                    path: r"E:\real".into(),
                    identity: "directory".into(),
                    parents: vec![],
                    read_only: probe.binds[0].read_only,
                },
                granted: false,
                remember_folder: Some(r"E:\real".into()),
            }]),
            ..Default::default()
        });
        let mut link = Link::new(Arc::new(desk), Duration::from_secs(60));
        let started = Instant::now();
        let mut exchange = |command: Value| {
            let reply = proxy.reply(&json!({ "command": command }));
            read(&mut format!("{reply}\n").as_bytes(), &env)
        };
        while link.checks(&mut exchange, false).unwrap() {}
        assert!(started.elapsed() < Duration::from_secs(4), "an idle wait between two checks");
        assert!(proxy.probes.is_empty());
        assert_eq!(proxy.told.iter().map(|c| c["id"].as_str().unwrap()).collect::<Vec<_>>(), ids);
        let offers = &mut link.offers;
        assert_eq!(offers.len(), 15);
        assert_eq!(offers[&ids[0]].1, [r"E:\real"]);
        assert!(!offers.contains_key(&ids[15]));

        let mut q: Question = serde_json::from_value(json!({
            "id":ids[0],"environment":env,"fields":["host-read"],"image":"img","command":[],
            "entrypoint":[],"target":"test","remember_folders":[r"E:\sidecar-spelling"]
        }))
        .unwrap();
        offer_remember(&mut q, offers);
        assert_eq!(q.remember_folders, [r"E:\real"]);
        offers.get_mut(&ids[0]).unwrap().1 = vec!["x".repeat(16500)];
        offer_remember(&mut q, offers);
        assert!(q.remember_folders.is_empty());
    }

    #[test]
    fn listening_drops_claim_on_disconnect_replacement_and_reply() {
        for mode in ["approve", "deny", "replaced", "disconnect"] {
            let env = super::super::fresh_id();
            let id = "e".repeat(32);
            let desk = Desk::new(&env, |_, _| ProbeResolution::default());
            desk.current.store(mode != "replaced", Ordering::Release);
            desk.window.store(mode != "disconnect", Ordering::Release);
            let (stop, rx) = mpsc::channel();
            let mut proxy = Proxy { held: Some(json!(question(&env, &id))), ..Default::default() };
            let down = AtomicBool::new(true);
            let mut yes_told = None;
            let result = serve(&Arc::new(desk), Duration::from_secs(60), &rx, &down, |command| {
                let op = command["op"].as_str().unwrap().to_owned();
                if op == "bind_probe" {
                    let answer = Answer { allow: mode != "deny", ..yes(&env, &id) };
                    yes_told = decide(&mut PENDING.lock().unwrap(), 42, answer).unwrap();
                }
                let reply = proxy.reply(&json!({ "command": command }));
                if matches!(op.as_str(), "approve" | "deny") {
                    stop.send(()).unwrap();
                }
                read(&mut format!("{reply}\n").as_bytes(), &env)
            });
            if matches!(mode, "approve" | "deny") {
                result.unwrap();
                assert_eq!(proxy.told, [json!({"op":mode,"id":id})]);
                let word = yes_told.map(|told| told.result.recv_timeout(Duration::from_secs(20)));
                assert_eq!(word, (mode == "approve").then_some(Ok(Ok(()))));
            } else {
                assert!(result.is_err());
                assert!(proxy.told.is_empty());
            }
            assert!(!down.load(Ordering::Acquire));
            assert!(!asked(&env));
        }
    }

    #[test]
    fn only_the_claiming_window_can_answer_once_before_expiry() {
        let mut map = PendingMap::new();
        let env = super::super::fresh_id();
        let id = "c".repeat(32);
        let a = || Answer { environment: env.clone(), id: id.clone(), allow: true, remember: false };
        let q = question(&env, &id);
        register(&mut map, env.clone(), 5, &q, Instant::now(), true).unwrap();
        assert!(register(&mut map, env.clone(), 6, &q, Instant::now(), true).is_err());
        for _ in 1..LIMIT {
            register(&mut map, super::super::fresh_id(), 5, &q, Instant::now(), true).unwrap();
        }
        assert!(register(&mut map, super::super::fresh_id(), 5, &q, Instant::now(), true).is_err());
        assert!(decide(&mut map, 6, a()).is_err());
        assert!(decide(&mut map, 5, Answer { id: "b".repeat(32), ..a() }).is_err());
        assert!(decide(&mut map, 5, Answer { environment: super::super::fresh_id(), ..a() }).is_err());
        assert!(decide(&mut map, 5, Answer { remember: true, ..a() }).is_err());
        assert!(decide(&mut map, 5, a()).unwrap().is_some());
        assert!(decide(&mut map, 5, a()).is_err());
        let p = map.get_mut(&env).unwrap();
        p.response = None;
        p.clock = Clock::new(Instant::now(), Duration::ZERO);
        assert!(decide(&mut map, 5, a()).is_err());
        assert!(read_on(&mut map, 5, &reads(&env, &id)).is_err(), "it is over");
    }

    fn reads(env: &EnvironmentId, id: &str) -> Reading {
        Reading { environment: env.clone(), id: id.into() }
    }

    fn left(env: &EnvironmentId) -> Duration {
        PENDING.lock().unwrap()[env].clock.left(Instant::now())
    }

    const UNREAD: Duration = Duration::from_secs(600);

    #[test]
    fn a_request_that_is_read_has_longer_here_and_at_the_proxy() {
        let env = super::super::fresh_id();
        let id = "e".repeat(32);
        // Nine minutes old as the window gets it.
        let mut q = json!(question(&env, &id));
        q["age"] = json!(540);
        let proxy = Mutex::new(Proxy { held: Some(q), ..Default::default() });
        let desk = Desk::new(&env, |_, _| ProbeResolution::default());
        let (_, ended) = linked(desk, Duration::from_secs(60), &proxy, || {
            eventually("the question", || asked(&env));
            assert!(left(&env) <= Duration::from_secs(60));
            for (owner, env, id) in [(41, &env, &id), (0, &env, &id), (42, &env, &"f".repeat(32)), (42, &super::super::fresh_id(), &id)] {
                assert!(reading(owner, reads(env, id)).is_err(), "{owner}");
            }
            assert!(proxy.lock().unwrap().told.is_empty() && left(&env) <= Duration::from_secs(60));

            let told = Left::read(&json!(reading(42, reads(&env, &id)).unwrap())).unwrap();
            let word = proxy.lock().unwrap().told.pop().unwrap();
            assert_eq!(word, json!({"op":"reading","id":id,"left_ms":told.as_millis() as u64}));
            assert!(told > Duration::from_secs(150) && told <= Duration::from_secs(180), "{told:?}");
            // The word is cut to whole milliseconds.
            assert!(left(&env) <= told + Duration::from_millis(1) && left(&env) > Duration::from_secs(120));
            answer(42, yes(&env, &id)).unwrap();
            assert!(reading(42, reads(&env, &id)).is_err(), "it is answered");
        });
        ended.unwrap();
        assert_eq!(proxy.lock().unwrap().told, [json!({"op":"approve","id":id})]);
    }

    /// The core's time is over first. The request stays till the proxy ends it, so
    /// that the command hears of its time and not of a link that closed.
    #[test]
    fn a_request_past_its_time_is_left_for_the_proxy_to_end_and_takes_no_answer() {
        let env = super::super::fresh_id();
        let id = "e".repeat(32);
        let proxy = Mutex::new(Proxy { held: Some(json!(question(&env, &id))), ..Default::default() });
        let desk = Desk::new(&env, |_, _| ProbeResolution::default());
        let (dead, ended) = linked(desk, Duration::from_secs(60), &proxy, || {
            eventually("the question", || asked(&env));
            PENDING.lock().unwrap().get_mut(&env).unwrap().clock = Clock::new(Instant::now(), Duration::ZERO);
            let lists = proxy.lock().unwrap().lists;
            eventually("two more looks at the proxy", || proxy.lock().unwrap().lists >= lists + 2);
            assert!(asked(&env), "the link goes on");
            assert_eq!(answer(42, yes(&env, &id)).unwrap_err(), INVALID);
            assert!(reading(42, reads(&env, &id)).is_err());
            proxy.lock().unwrap().held = None;
            eventually("its end", || !asked(&env));
            let lists = proxy.lock().unwrap().lists;
            eventually("a look after it", || proxy.lock().unwrap().lists > lists);
        });
        assert!(!dead);
        ended.unwrap();
        assert!(proxy.lock().unwrap().told.is_empty());
    }

    #[test]
    fn a_yes_given_in_time_goes_out_after_it() {
        let env = super::super::fresh_id();
        let id = "e".repeat(32);
        register(&mut PENDING.lock().unwrap(), env.clone(), 42, &question(&env, &id), Instant::now(), true).unwrap();
        let claim = Claim { window: 42, env: env.clone(), id: id.clone() };
        assert!(decide(&mut PENDING.lock().unwrap(), 42, yes(&env, &id)).unwrap().is_some());
        PENDING.lock().unwrap().get_mut(&env).unwrap().clock = Clock::new(Instant::now(), Duration::ZERO);
        assert!(claim.answered().unwrap() == Some(Decision::Once) && claim.begin(Decision::Once));
    }

    /// It would close the link over the word, and the request with it.
    #[test]
    fn an_unmarked_proxy_is_never_sent_that_its_request_is_read_and_keeps_ten_minutes() {
        let env = super::super::fresh_id();
        let id = "e".repeat(32);
        let proxy = Mutex::new(Proxy { held: Some(json!(question(&env, &id))), ..Default::default() });
        let mut desk = Desk::new(&env, |_, _| ProbeResolution::default());
        desk.takes_reading = false;
        let (_, ended) = linked(desk, Duration::from_secs(60), &proxy, || {
            eventually("the question", || asked(&env));
            let until = PENDING.lock().unwrap()[&env].clock.until();
            assert!(left(&env) <= UNREAD);
            assert!(reading(42, reads(&env, &id)).unwrap().is_none());
            let lists = proxy.lock().unwrap().lists;
            eventually("two more looks at the proxy", || proxy.lock().unwrap().lists >= lists + 2);
            assert!(proxy.lock().unwrap().told.is_empty());
            assert_eq!(PENDING.lock().unwrap()[&env].clock.until(), until);
            answer(42, yes(&env, &id)).unwrap();
        });
        ended.unwrap();
    }

    /// The window hears nothing it could take for more time.
    #[test]
    fn a_link_that_ends_before_the_proxy_heard_gives_no_time() {
        let mut map = PendingMap::new();
        let env = super::super::fresh_id();
        let id = "c".repeat(32);
        register(&mut map, env.clone(), 5, &question(&env, &id), Instant::now(), true).unwrap();
        let told = read_on(&mut map, 5, &reads(&env, &id)).unwrap().unwrap();
        assert!(map[&env].clock.left(Instant::now()) <= UNREAD);
        map.remove(&env);
        assert!(told.recv().is_err());
    }

    fn question(env: &EnvironmentId, id: &str) -> Question {
        serde_json::from_value(json!({"environment":env,"id":id,"fields":["request"],
            "image":"","target":"container","entrypoint":[],"command":[]}))
        .unwrap()
    }

    #[test]
    fn net_join_approval_always_saves_the_verified_network_without_implicitly_saving_folders() {
        let mut map = PendingMap::new();
        let env = super::super::fresh_id();
        let id = "d".repeat(32);
        let mut q = question(&env, &id);
        q.joins_network = true;
        q.networks = vec![NetworkJoin { id: "a".repeat(64), name: "dev".into(), members: vec![], omitted: 0 }];
        q.remember_folders = vec![r"E:\work".into()];
        register(&mut map, env.clone(), 5, &q, Instant::now(), true).unwrap();
        let answer = Answer { environment: env.clone(), id, allow: true, remember: false };
        assert!(decide(&mut map, 5, answer).unwrap().is_some());
        assert!(matches!(map[&env].response, Some(Decision::Remember { folders: false })));
    }

    #[test]
    fn net_join_preview_yields_to_the_required_question_details() {
        let env = super::super::fresh_id();
        let network = NetworkJoin { id: "a".repeat(64), name: "dev".into(), members: vec![], omitted: 2 };
        let mut sample = json!({"environment":env,"id":"c".repeat(32),"fields":["request"],"image":"","target":"container",
            "entrypoint":[],"command":[""],"joins_network":true,"networks":[network]});
        let base: Question = serde_json::from_value(sample.clone()).unwrap();
        sample["command"][0] = json!("x".repeat(16384 - serde_json::to_vec(&base).unwrap().len() - 20));
        let mut question: Question = serde_json::from_value(sample).unwrap();
        assert!(question.valid());
        question.networks[0].members.push(("pc-service".into(), "test/example-image".into()));
        assert!(!question.valid());
        fit_network_preview(&mut question);
        assert!(question.valid());
        assert_eq!(question.networks[0].id, network.id);
        assert_eq!(question.networks[0].omitted, 3);
    }

    #[test]
    fn control_refuses_wrong_environment_and_unbounded_or_unknown_frames() {
        let env = super::super::fresh_id();
        let mut q = json!({"version":1,"accepted":true,"held":{"id":"a".repeat(32),"environment":env,"fields":["privileged"],"image":"img","command":[],"entrypoint":[],"target":"test"}});
        let check = |v: &Value| read(&mut format!("{v}\n").as_bytes(), &env);
        assert!(check(&q).unwrap().held.is_some());
        q["held"]["environment"] = json!(super::super::fresh_id());
        assert!(check(&q).is_err());
        q["held"] = Value::Null;
        q["host"] = json!(1);
        assert!(check(&q).is_err());
        assert!(read(&mut vec![b' '; 16385].as_slice(), &env).is_err());
    }
}

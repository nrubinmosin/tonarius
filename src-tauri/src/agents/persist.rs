//! What outlives a core. A background helper's ties go with its record
//! (background/); what the person's chats are owed and held, the spawns under
//! way and the lines still to be told go into `chat-ties.json`, and the next
//! core takes both up.

use crate::agents::held::{undelivered_in, GoingIn, Held};
use crate::agents::late::{self, SavedLate};
use crate::agents::notifier::system::SystemNews;
use crate::agents::notifier::usage::{quota_from, quota_rows, QuotaRow};
use crate::agents::owed::{Owed, Requests, WakeState};
use crate::agents::question::{saved_questions, take_up_questions, Reports};
use crate::agents::read::{send_cursor, transcripts};
use crate::agents::registry::{account_name, is_dev, reg, register, Known, Registry, CODEX_PROJECT_HOOKS, CODEX_TRUST};
use crate::agents::spawn::SpawnTaken;
use crate::agents::submit::{self, Submission};
use crate::agents::teardown::Auto;
use crate::provider::Provider;
use crate::records::{Loaded, Split, Store};
use crate::throttle::now_ms;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, OnceLock};

/// How long into a core's life a chat the last core knew (`restore_chats`) is
/// given to start again before whoever is owed by it hears it has not: the
/// window starts the ones in panes within seconds, the rest when opened.
pub(super) const SESSION_RETURN_MS: u64 = 60_000;

/// What the agent layer holds of a background helper, saved with it
/// (background/persist.rs `save`) so a core started later takes it up where this one
/// left it: whose it is, what it is called, and what its callers are owed. The same
/// of a chat of the person's that is owed something, in `chat-ties.json`.
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Ties {
    pub parent: Option<String>,
    pub name: Option<String>,
    /// See `Registry::given`; a core from before it said nothing of it, and its
    /// names stay out of the log.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub name_given: bool,
    pub settings: Value,
    pub tools: bool,
    /// False for one an agent stopped (`stopped_at`): a core from before those
    /// went by themselves keeps them, as it did, and not for 30 minutes.
    pub auto_delete: bool,
    /// See `Auto::stopped_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) stopped_at: Option<u64>,
    /// `Auto::idle_since` of a stopped one, counted on by the next core.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) stopped_idle_since: Option<u64>,
    /// See `Known::orphan`.
    #[serde(default)]
    pub orphan: bool,
    /// (caller, baseline, cursor) of every answer owed by it (see `Owed`).
    pub owed: Vec<(String, u32, u64)>,
    /// Older cores must not interpret these readable answers as active debt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) silent_owed: Vec<(String, u32, u64)>,
    /// Numbering by caller, with prompt heads only while an answer is owed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) requests: BTreeMap<String, Requests>,
    /// The last prompt matched before a pending reply moved the read cursor.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) request_matches: BTreeMap<String, u32>,
    /// (caller, turns ended) each caller was last shown of it (see `seen`).
    pub seen: Vec<(String, u32)>,
    /// The callers among `owed` whose turn went with a core (`Owed::cut_short`):
    /// the count alone reads as an answer once that turn is counted as ended.
    #[serde(default)]
    pub cut_short: Vec<String>,
    /// The callers among `owed` told it is not done (`Owed::told_pending`): the
    /// count alone reads as nothing having happened, and what it had running goes
    /// with the core.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub told_pending: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) notices: BTreeMap<String, SavedNotice>,
    /// See `Registry::tasks`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct SavedNotice {
    wake: WakeState,
    no_reply: bool,
    resumed: bool,
    job_went: bool,
    held_to: Option<u64>,
}

impl SavedNotice {
    fn of(o: &Owed, job_running: Option<bool>) -> Option<Self> {
        let wake =
            WakeState { job_running: (o.active() || o.watches_later_turns()) && job_running.unwrap_or(o.wake.job_running), ..o.wake };
        let saved = Self { wake, no_reply: o.no_reply, resumed: o.resumed, job_went: o.job_went, held_to: o.held_to };
        (o.told_pending
            || saved.wake != WakeState::default()
            || saved.no_reply
            || saved.resumed
            || saved.job_went
            || saved.held_to.is_some())
        .then_some(saved)
    }

    fn restore(&self, o: &mut Owed) {
        o.wake = self.wake;
        o.no_reply = self.no_reply;
        o.resumed = self.resumed;
        o.held_to = self.held_to;
        o.job_went = self.job_went || self.wake.job_running;
    }
}

/// One helper's ties, as a save keeps them (`ties_of_each`).
#[cfg(test)]
pub(super) fn ties_of(id: &str) -> Option<Ties> {
    ties_in(&reg().lock().unwrap_or_else(|e| e.into_inner()), id)
}

/// Read all helper ties for a save in one registry hold.
pub fn ties_of_each(ids: &[&str]) -> Vec<Option<Ties>> {
    let r = reg().lock().unwrap_or_else(|e| e.into_inner());
    ids.iter().map(|id| ties_in(&r, id)).collect()
}

pub(super) fn ties_in(r: &Registry, id: &str) -> Option<Ties> {
    let k = r.known.get(id)?;
    let job_running = crate::activity::turn_state(id).map(|t| t.children_busy);
    let auto = r.auto.get(id);
    let stopped = auto.filter(|a| a.stopped_at.is_some());
    Some(Ties {
        parent: k.parent.clone(),
        name: r.names.get(id).cloned(),
        name_given: r.given.contains(id),
        settings: k.settings.clone(),
        tools: k.tools,
        auto_delete: auto.is_some() && stopped.is_none(),
        stopped_at: stopped.and_then(|a| a.stopped_at),
        stopped_idle_since: stopped.and_then(|a| a.idle_since),
        orphan: k.orphan,
        owed: r.owed.iter().filter(|((_, s), o)| s == id && o.active()).map(|((c, _), o)| (c.clone(), o.baseline, o.cursor)).collect(),
        silent_owed: r
            .owed
            .iter()
            .filter(|((_, s), o)| s == id && !o.active())
            .map(|((c, _), o)| (c.clone(), o.baseline, o.cursor))
            .collect(),
        requests: r
            .requests
            .iter()
            .filter(|((_, s), _)| s == id)
            .filter_map(|(key, requests)| {
                let owed = r.owed.contains_key(key);
                (owed || requests.made > 0)
                    .then(|| (key.0.clone(), Requests { made: requests.made, open: if owed { requests.open.clone() } else { Vec::new() } }))
            })
            .collect(),
        request_matches: r
            .owed
            .iter()
            .filter(|((_, s), _)| s == id)
            .filter_map(|((caller, _), o)| o.request_match.map(|n| (caller.clone(), n)))
            .collect(),
        seen: r.seen.iter().filter(|((_, s), _)| s == id).map(|((c, _), n)| (c.clone(), *n)).collect(),
        cut_short: r.owed.iter().filter(|((_, s), o)| s == id && o.cut_short).map(|((c, _), _)| c.clone()).collect(),
        told_pending: r.owed.iter().filter(|((_, s), o)| s == id && o.told_pending).map(|((c, _), _)| c.clone()).collect(),
        notices: r
            .owed
            .iter()
            .filter(|((_, s), _)| s == id)
            .filter_map(|((c, _), o)| SavedNotice::of(o, job_running).map(|state| (c.clone(), state)))
            .collect(),
        task: r.tasks.get(id).cloned(),
    })
}

/// An answer a caller had been told was not done yet, as a core that saved it
/// is followed by the next: that turn was over, and what it had left running
/// went with the core. The same for a background helper and a chat; None for
/// any other answer owed.
fn told_job_went(told_pending: &[String], caller: &str, baseline: u32, cursor: u64) -> Option<Owed> {
    told_pending.iter().any(|c| c == caller).then(|| Owed { job_went: true, ..Owed::pending(baseline, cursor) })
}

/// A helper a previous core saved is known again, as it was. Returns the
/// token for its MCP config, a fresh one: the old core's went with it.
pub fn tie_back(id: &str, provider: Provider, folder: &str, account_path: &str, mut ties: Ties) -> Option<String> {
    let mut alone = without_gone(&reg().lock().unwrap_or_else(|e| e.into_inner()).gone, &mut ties);
    let token = register(id, provider, folder, account_path, ties.parent.as_deref(), ties.tools, std::mem::take(&mut ties.settings));
    let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(name) = ties.name.take() {
        r.name(id, name, ties.name_given);
    }
    // Its parent may have gone since that look; from here on its going finds
    // this one (`pass_up`).
    let before = ties.parent.clone();
    alone |= without_gone(&r.gone, &mut ties);
    let change = r.parent_changes;
    let parent = r.known.get_mut(id).and_then(|k| {
        k.orphan = ties.orphan;
        if ties.parent != before {
            k.parent.clone_from(&ties.parent);
        }
        if let Some(settings) = k.settings.as_object_mut().filter(|_| alone) {
            settings.remove("resumeOnRestart");
        }
        k.parent.clone()
    });
    // Its idle time counts afresh: nobody has had the chance to look at it.
    if ties.auto_delete {
        r.auto.insert(id.to_string(), Auto::default());
    }
    if let Some(at) = ties.stopped_at {
        r.auto.insert(id.to_string(), Auto::stopped(at, ties.stopped_idle_since, now_ms()));
    }
    restore_answers(&mut r, id, &mut ties);
    if let Some(task) = ties.task {
        r.tasks.insert(id.to_string(), task);
    }
    drop(r);
    crate::background::set_parent(id, parent, change);
    token
}

/// Whether a file of the last core's is yet to be read.
fn anything_unread() -> bool {
    crate::background::unread() || CHATS.is_unread()
}

/// `id` is being deleted: what a file yet to be read says of it is not to bring
/// it back (`Registry::gone`).
pub(super) fn note_gone(r: &mut Registry, id: &str) {
    if !anything_unread() {
        return;
    }
    match r.known.get(id) {
        Some(k) => drop(r.gone.insert(id.to_string(), k.parent.clone())),
        None => drop(r.gone.entry(id.to_string()).or_insert(None)),
    }
}

/// Those deleted since a file yet to be read was written, as `take_gone` has
/// them in the next core.
pub fn gone_now() -> BTreeMap<String, Option<String>> {
    reg().lock().unwrap_or_else(|e| e.into_inner()).gone.clone()
}

/// What `gone_now` said under an earlier core. One started again since stands.
pub fn take_gone(gone: BTreeMap<String, Option<String>>) {
    let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
    for (id, up) in gone {
        if !r.known.contains_key(&id) {
            r.gone.entry(id).or_insert(up);
        }
    }
}

/// With every file read, no word of those deleted is still to come.
pub fn gone_is_past() {
    if !anything_unread() {
        reg().lock().unwrap_or_else(|e| e.into_inner()).gone.clear();
    }
}

pub fn is_gone(id: &str) -> bool {
    reg().lock().unwrap_or_else(|e| e.into_inner()).gone.contains_key(id)
}

/// Whether a record of `id` is no helper's any more: it was deleted since, or
/// is the person's own chat (handover.rs).
pub fn no_helper_now(id: &str) -> bool {
    let r = reg().lock().unwrap_or_else(|e| e.into_inner());
    r.gone.contains_key(id) || r.known.get(id).is_some_and(|k| k.settings["background"] != true)
}

/// Has `ties` as they would be had their session been known as those `gone`
/// were deleted (`forget`): under whom its parent passed it to, and owing them
/// nothing. True: that left it with no parent, nobody to go on by itself for.
fn without_gone(gone: &BTreeMap<String, Option<String>>, ties: &mut Ties) -> bool {
    let had = ties.parent.is_some();
    // Bounded, as a file may have two pass to each other.
    for _ in 0..gone.len() {
        let Some(up) = ties.parent.as_ref().and_then(|parent| gone.get(parent)) else { break };
        ties.parent.clone_from(up);
    }
    let alone = had && ties.parent.is_none();
    if alone {
        ties.orphan = true;
        ties.auto_delete = ties.stopped_at.is_none();
    }
    let here = |caller: &String| !gone.contains_key(caller);
    ties.owed.retain(|(caller, ..)| here(caller));
    ties.silent_owed.retain(|(caller, ..)| here(caller));
    ties.seen.retain(|(caller, _)| here(caller));
    ties.requests.retain(|caller, _| here(caller));
    ties.request_matches.retain(|caller, _| here(caller));
    ties.notices.retain(|caller, _| here(caller));
    alone
}

pub(super) fn restore_answers(r: &mut Registry, id: &str, ties: &mut Ties) {
    for (caller, baseline, cursor) in std::mem::take(&mut ties.owed).into_iter().chain(std::mem::take(&mut ties.silent_owed)) {
        let mut o = told_job_went(&ties.told_pending, &caller, baseline, cursor).unwrap_or_else(|| Owed::from(baseline, cursor));
        if let Some(notice) = ties.notices.get(&caller) {
            notice.restore(&mut o);
        }
        o.request_match = ties.request_matches.get(&caller).copied();
        if let Some(requests) = ties.requests.get(&caller) {
            o.upto = requests.made;
            o.queued = requests.open.iter().any(|q| !q.taken && q.queued);
        }
        r.owed.insert((caller, id.to_string()), o);
    }
    r.requests.extend(std::mem::take(&mut ties.requests).into_iter().map(|(caller, requests)| ((caller, id.to_string()), requests)));
    for (caller, n) in std::mem::take(&mut ties.seen) {
        r.seen.insert((caller, id.to_string()), n);
    }
}

/// A chat of the person's, as `<data>/chat-ties.json` keeps it for the core
/// started after this one: what its callers are owed by it. The window starts it
/// again, and `register` takes it from there.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedChat {
    pub(super) id: String,
    pub(super) provider: Provider,
    pub(super) folder: String,
    pub(super) account_path: String,
    /// See `activity::turns_counted`.
    pub(super) turns_ended: u32,
    pub(super) transcript: Option<std::path::PathBuf>,
    /// Its turn was running as this was written.
    #[serde(default)]
    pub(super) mid_turn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) codex_trust: Option<tonarius_window::dto::ProjectTrust>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) codex_project_hooks: Option<crate::codex::project_hooks::GrantSet>,
    pub(super) ties: Ties,
}

/// Text Tonarius told its sender it would type in (`Held`).
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedSend {
    pub(super) caller: String,
    pub(super) id: String,
    pub(super) text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) going_in: Option<GoingIn>,
    #[serde(default)]
    pub(super) key: Option<String>,
    #[serde(default = "super::said::reply_by_default")]
    pub(super) reply: bool,
}

/// Read back record by record (`split_chats`).
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct SavedChats {
    pub(super) chats: Vec<SavedChat>,
    pub(super) sends: Vec<SavedSend>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) spawns: Vec<SpawnTaken>,
    /// Lines still to be told, by caller (`Registry::news`): a helper the person
    /// took over is told of once, whatever comes between.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) news: Vec<(String, String)>,
    /// The requests with the person, which go with this core (late.rs): the
    /// sessions that made them are told.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) requests: Vec<SavedLate>,
    /// See `Registry::halted`, by helper.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) halted: Vec<(String, late::Halted)>,
    /// Account crossings and their notices are saved in one snapshot.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) quota_told: Vec<QuotaRow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) system_news: Vec<SystemNews>,
    /// What each chat's reports ask of its person (question.rs).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) questions: BTreeMap<String, Reports>,
    /// See `Registry::submissions`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) submissions: Vec<Submission>,
    /// See `Registry::gone`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) gone: BTreeMap<String, Option<String>>,
}

/// What of `chat-ties.json` this version reads. A record it does not know, or a
/// whole field, is left as it was found.
fn split_chats(bytes: &[u8]) -> Option<Split<SavedChats>> {
    /// The records of `value` go into `read`; returns the others.
    fn each<T: DeserializeOwned>(value: Value, read: &mut Vec<T>) -> (Value, usize) {
        let Value::Array(all) = value else { return (value, 1) };
        let mut left = Vec::new();
        for record in all {
            match T::deserialize(&record) {
                Ok(known) => read.push(known),
                Err(_) => left.push(record),
            }
        }
        let count = left.len();
        (Value::Array(left), count)
    }

    let Value::Object(fields) = serde_json::from_slice(bytes).ok()? else { return None };
    let (mut saved, mut left, mut unknown) = (SavedChats::default(), Map::new(), 0);
    for (field, value) in fields {
        let (rest, count) = match field.as_str() {
            "chats" => each(value, &mut saved.chats),
            "sends" => each(value, &mut saved.sends),
            "spawns" => each(value, &mut saved.spawns),
            "news" => each(value, &mut saved.news),
            "requests" => each(value, &mut saved.requests),
            "halted" => each(value, &mut saved.halted),
            "systemNews" => each(value, &mut saved.system_news),
            "quotaTold" => each(value, &mut saved.quota_told),
            "submissions" => each(value, &mut saved.submissions),
            "questions" => match value {
                Value::Object(all) => {
                    let mut left = Map::new();
                    for (id, asked) in all {
                        match Reports::deserialize(&asked) {
                            Ok(known) => drop(saved.questions.insert(id, known)),
                            Err(_) => drop(left.insert(id, asked)),
                        }
                    }
                    let count = left.len();
                    (Value::Object(left), count)
                }
                value => (value, 1),
            },
            "gone" => match serde_json::from_value(value.clone()) {
                Ok(gone) => {
                    saved.gone = gone;
                    continue;
                }
                Err(_) => (value, 1),
            },
            // A mark some files carry, which says nothing asked for here.
            "noHandoff" => continue,
            // A field of another version's.
            _ => (value, 1),
        };
        let nothing = match &rest {
            Value::Null => true,
            Value::Array(all) => all.is_empty(),
            Value::Object(all) => all.is_empty(),
            _ => false,
        };
        if !nothing {
            left.insert(field, rest);
            unknown += count;
        }
    }
    let left = serde_json::to_vec_pretty(&left).ok().filter(|_| unknown > 0).map(|bytes| (bytes, unknown));
    let lines = saved.news.len()
        + saved.requests.len()
        + saved.halted.len()
        + saved.system_news.len()
        + saved.quota_told.len()
        + saved.submissions.len()
        + saved.questions.len();
    Some(Split { count: saved.chats.len() + saved.sends.len() + saved.spawns.len() + lines, read: saved, left })
}

#[cfg(test)]
pub(super) fn read_chats(bytes: &[u8]) -> SavedChats {
    split_chats(bytes).unwrap().read
}

/// `chat-ties.json`, open to a save once `restore_chats` has taken up what the
/// last core left.
static CHATS: LazyLock<Store> = LazyLock::new(|| Store::new(crate::paths::data_dir(), "chat-ties"));

/// The files a core reads its last one's helpers and chats' ties from that
/// this one has yet to read, by name.
pub(crate) fn unread_files() -> Vec<String> {
    [crate::background::unread_files(), CHATS.unread()].concat()
}

/// Those that were no such file at all, as this core started, and are set aside
/// whole.
pub(crate) fn damaged_files() -> Vec<String> {
    [crate::background::damaged_files(), CHATS.damaged()].concat()
}

/// What the last write says stands, for the core after this one. Set as every
/// session is stopped (a core leaving, an update): a turn asked to quit is a turn
/// ended to its record, Codex writing an abort for it that counts as its end, and
/// written down that would have the next core take it for one that finished.
pub(super) static CHATS_FROZEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What `save_chats` last wrote, and the lock its saves take in turn
/// (`save_in_order`).
static CHATS_LAST: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Why every session is being stopped (`freeze_chats`). Each stop holds the
/// freeze until its caller knows the process goes on after all
/// (`thaw_chats`), or the process ends with it: a session started or still
/// running meanwhile (a pane asking for its chat again, a helper's turn) is
/// no sign of either, and a save then would write what the stopping did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The core leaving (`coreproc::leave`): never called off.
    Leaving,
    /// The PC shut down or restarted at Tonarius's word: called off where the OS
    /// is seen to take it back and the chats start over (power/machine.rs).
    PowerOff,
    /// An update about to be installed (`pty::stop_all_sessions`): called off
    /// where the install fails (`pty::update_called_off`), where the stop
    /// panics, or where a window of this core's own build comes while the one
    /// that asked for the stop is gone (`window_came`): the install never came,
    /// as it would have brought a window of another build. Nothing lifts it by
    /// the clock: an installer may wait on a UAC prompt for as long as nobody
    /// answers. Not called off while the sessions are still being stopped for
    /// it (`UpdateStopping`): a call-off then takes effect as the stop
    /// returns. Kept on disk while it stands (`UPDATE_STOP_FILE`), so a core
    /// of the same build started meanwhile starts with it
    /// (`restore_update_stop`).
    Update,
}

impl Stop {
    fn bit(self) -> u8 {
        match self {
            Stop::Leaving => 1,
            Stop::PowerOff => 2,
            Stop::Update => 4,
        }
    }
}

/// A window process, by pid and, where the OS says, when it was created, so
/// that a pid given out again is not taken for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub pid: u32,
    pub created_ms: Option<u64>,
}

impl Window {
    /// The process `pid` as the OS has it now.
    pub fn of(pid: u32) -> Window {
        Window { pid, created_ms: crate::procs::created_ms(pid) }
    }

    fn gone(&self) -> bool {
        !crate::procs::alive(self.pid) || self.created_ms.is_some_and(|at| crate::procs::created_ms(self.pid) != Some(at))
    }
}

/// The stops under way; `CHATS_FROZEN` is set and cleared under their lock,
/// so a stop called off never lifts another's freeze, and a stop said twice
/// is one.
struct Stops {
    /// A `Stop::bit` each.
    bits: u8,
    /// How many stops of every session for an update have not returned yet
    /// (`UpdateStopping`).
    updating: usize,
    /// The update called off while they had not (`call_off_update`): it is
    /// called off as the last of them returns.
    called_off: bool,
    /// The window whose stop froze the chats for the update
    /// (`freeze_for_update`).
    asker: Option<Window>,
    /// A `shutdown` admitted (`admit_shutdown`): the core is leaving, and no
    /// update's stop begins.
    leaving: bool,
    /// How many times an update was called off (`call_off_update`), whether
    /// a stop stood or not: a stop asked before one of them but freezing
    /// after it is refused (`freeze_for_update`).
    call_offs: u64,
}

static STOPS: Mutex<Stops> = Mutex::new(Stops::NONE);

fn stops() -> std::sync::MutexGuard<'static, Stops> {
    STOPS.lock().unwrap_or_else(|e| e.into_inner())
}

impl Stops {
    const NONE: Stops = Stops { bits: 0, updating: 0, called_off: false, asker: None, leaving: false, call_offs: 0 };

    fn thaw(&mut self, why: Stop) {
        let was = self.bits & why.bit() != 0;
        self.bits &= !why.bit();
        if why == Stop::Update {
            self.asker = None;
            crate::starts::set_update(false);
            if was {
                forget_update_stop();
            }
        }
        if self.bits == 0 {
            CHATS_FROZEN.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// The last of the update's stops returned: a call-off said meanwhile
    /// takes effect.
    fn update_returned(&mut self) {
        self.updating = self.updating.saturating_sub(1);
        if self.updating == 0 && std::mem::take(&mut self.called_off) {
            self.thaw(Stop::Update);
        }
    }

    /// Whether `window`, of this core's build if `ours`, coming says the
    /// update this core was stopped for is not coming: one stands, none of
    /// its stops is under way, and the window that asked for it is neither
    /// this one nor still there (`gone`). Not known, it is taken for gone.
    fn update_not_coming(&self, window: Window, ours: bool, gone: impl Fn(&Window) -> bool) -> bool {
        let standing = self.bits & Stop::Update.bit() != 0 && self.updating == 0;
        standing && ours && self.asker.is_none_or(|asker| asker != window && gone(&asker))
    }

    /// Whether a `shutdown` asked by the process `caller` is refused: while
    /// an update's stop stands, its stop under way or returned, only the
    /// window that froze it (`asker`) stops the core, or a caller whose hello
    /// says it is a newer version of another build (`newer`, `newer_build`).
    /// A caller not known, or a stop asked on no window's connection, is no
    /// asker.
    fn refuses_shutdown(&self, caller: Option<Window>, newer: bool) -> bool {
        let standing = self.bits & Stop::Update.bit() != 0;
        standing && !newer && (caller.is_none() || caller != self.asker)
    }
}

/// Said to a `shutdown` while an update's stop stands (`admit_shutdown`).
const HELD_FOR_UPDATE: &str = "the core is held for an update being installed: only the window that stopped its sessions \
    for it may stop it, until the update is installed or called off";

/// Said to an update's stop asked once a `shutdown` is admitted
/// (`freeze_for_update`).
const LEAVING: &str = "the core is stopping";
/// Why an update's stop asked before a call off of the update, and freezing
/// after it, stops nothing (`freeze_for_update`).
const CALLED_OFF: &str = "the update was called off before its sessions' stop began";

/// Whether a caller's hello (`Hello.fingerprint`, `Hello.version`) says it
/// is another build than this core's, of a newer version: as the window an
/// update installs does, replacing the core held for it (corelink.rs
/// `verdict`). A compatibility exception, not proof that an install came:
/// it is the caller's word, and a newer build run beside this one (a dev
/// build) says the same.
pub fn newer_build(fingerprint: Option<&str>, version: Option<&str>) -> bool {
    let other = fingerprint.is_some_and(|f| f != env!("TONARIUS_CORE_FP"));
    other && version.is_some_and(|v| crate::cli::version_cmp(v, env!("CARGO_PKG_VERSION")).is_gt())
}

/// A `shutdown` admitted (`admit_shutdown`): while it is held, the core is
/// leaving and no update's stop begins. Dropped where the shutdown does not
/// go after all (`ifLeftOnly` refused); the core's leaving never drops it,
/// as the process ends with it held.
#[must_use = "the core counts as leaving for as long as this lives"]
pub struct Leaving(());

impl Drop for Leaving {
    fn drop(&mut self) {
        stops().leaving = false;
    }
}

/// The protocol's `shutdown` asked by the process `caller`, its hello
/// `newer` (`newer_build`) or not (coreproc.rs `requests`), admitted or
/// refused under the stops' lock, so that it and an update's stop exclude
/// each other: one admitted first has the stop refused (`freeze_for_update`),
/// one asked once the stop has frozen the chats is refused unless the caller
/// is the window that froze them or newer (`Stops::refuses_shutdown`). Let
/// through, it would end the core under the installer, or with its stop
/// recorded for no install. The idle core takes the same exclusive claim.
pub fn admit_shutdown(caller: Option<Window>, newer: bool) -> Result<Leaving, &'static str> {
    let mut stops = stops();
    if stops.leaving {
        return Err(LEAVING);
    }
    if stops.refuses_shutdown(caller, newer) {
        return Err(HELD_FOR_UPDATE);
    }
    stops.leaving = true;
    Ok(Leaving(()))
}

/// Freezes the chats' ties for the core's leaving or the PC's shutdown, until
/// that stop is called off (`thaw_chats`) and no other is under way. An
/// update freezes them through `freeze_for_update`.
pub fn freeze_chats(why: Stop) {
    debug_assert_ne!(why, Stop::Update, "an update freezes through freeze_for_update");
    let mut stops = stops();
    stops.bits |= why.bit();
    freeze(&CHATS_LAST, &CHATS_FROZEN);
}

/// The stop `why` called off, its caller knowing the process goes on: what
/// the chats' ties say is news once more, unless another stop is under way.
pub fn thaw_chats(why: Stop) {
    stops().thaw(why);
}

/// Every session being stopped for an update (`freeze_for_update`), until it
/// is dropped once they are.
#[must_use = "the sessions are being stopped for as long as the guard lives"]
pub struct UpdateStopping(());

impl UpdateStopping {
    /// The stop goes no further (it would end a session nobody agreed to
    /// stop, pty `stopped_for_update`): the update is called off as it
    /// returns, as the window would once it hears, so the start gate opens
    /// again and the freeze lifts unless another stop is still under way.
    pub fn call_off(self) {
        stops().called_off = true;
    }
}

impl Drop for UpdateStopping {
    /// A stop that panicked calls the update off, as the window does once
    /// it hears the stop failed: the start gate is not left closed over an
    /// update that is not coming.
    fn drop(&mut self) {
        let mut stops = stops();
        if std::thread::panicking() {
            stops.called_off = true;
        }
        stops.update_returned();
    }
}

/// Freezes the chats' ties for an update (`Stop::Update`) as every session
/// is stopped for it, until the update is called off (`call_off_update`,
/// `window_came`, a panic in the stop): a save would write what the stopping
/// still does. The start gate (`crate::starts`) is closed with it, before the
/// stop lists anything, and opens as it lifts: nothing starts that the stop
/// would not see, nor before the installer, unless the update is off. Kept on
/// disk for a core of this build started before then.
///
/// `asker`: the window process the stop was asked on (coreproc.rs
/// `requests`). The stop that freezes the chats makes it the update's asker,
/// whom alone the core stops for meanwhile (`admit_shutdown`) and whose
/// going lets a window of this build call the update off (`window_came`);
/// a stop asked again while the freeze stands, by it or anyone, changes
/// nothing of that. Refused once a `shutdown` is admitted: the core is
/// leaving, and the window is not to install as if it stayed.
///
/// `call_offs`: the update's call offs counted as the stop's request was
/// read (`update_call_offs`, coreproc.rs `requests`). The stop and a call
/// off read after it each run on a thread of their own, and the stop writes
/// what helpers do before it freezes: a call off whose thread got there
/// first found no stop to call off, so the stop it was meant for is refused
/// here, with `CALLED_OFF`, rather than freeze over an update the window has
/// let go.
pub fn freeze_for_update(asker: Option<Window>, call_offs: u64) -> Result<UpdateStopping, &'static str> {
    let mut stops = stops();
    if stops.leaving {
        return Err(LEAVING);
    }
    if call_offs != stops.call_offs {
        return Err(CALLED_OFF);
    }
    if stops.bits & Stop::Update.bit() == 0 {
        stops.asker = asker;
    }
    stops.updating += 1;
    stops.bits |= Stop::Update.bit();
    crate::starts::set_update(true);
    keep_update_stop(&KeptStop { fingerprint: env!("TONARIUS_CORE_FP").into(), asker: stops.asker });
    freeze(&CHATS_LAST, &CHATS_FROZEN);
    Ok(UpdateStopping(()))
}

/// How many times an update was called off so far (`call_off_update`): what
/// a stop's request is stamped with as it is read (`freeze_for_update`).
pub fn update_call_offs() -> u64 {
    stops().call_offs
}

/// Whether the sessions are being or have been stopped for an update that is
/// not called off (`Stop::Update`), as a window asks a core of another
/// version in its hello (ipc.rs `Welcome::stopped_for_update`).
pub fn stopped_for_update() -> bool {
    stops().bits & Stop::Update.bit() != 0
}

/// The window's word that the update the sessions were stopped for is not
/// being installed (its install failed): the freeze lifts at once or, while
/// the sessions are still being stopped for it, as that stop returns.
pub fn call_off_update() {
    let mut stops = stops();
    stops.call_offs += 1;
    if stops.updating > 0 {
        stops.called_off = true;
    } else {
        stops.thaw(Stop::Update);
    }
}

/// A window said hello (coreproc.rs `serve`), of the build `fingerprint`
/// names. One of this core's own build, while the update stands and the
/// window that asked for it is gone, says no install came, which would have
/// brought a window of another build: the update is called off. The asker
/// connecting again, or a window of the build installed, leaves it standing.
/// So does the asker's going alone: on Windows the window ends itself as it
/// hands the installer over, before UAC asks.
pub fn window_came(window: Window, fingerprint: Option<&str>) {
    let mut stops = stops();
    if stops.update_not_coming(window, fingerprint == Some(env!("TONARIUS_CORE_FP")), Window::gone) {
        crate::log::warn(
            "update",
            &format!(
                "a window of this build came (pid {}) with the one that asked for the update's stop gone: no install came, so the update is called off",
                window.pid
            ),
        );
        stops.thaw(Stop::Update);
    }
}

/// An update's stop as kept on disk while it stands: the build of the core
/// that stopped for it, and the window that asked.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct KeptStop {
    fingerprint: String,
    asker: Option<Window>,
}

/// Beside the chats' ties: what a core of this build started during an
/// update reads first (`restore_update_stop`).
const UPDATE_STOP_FILE: &str = "update-stop.json";

fn update_stop_file() -> std::path::PathBuf {
    crate::paths::data_dir().join(UPDATE_STOP_FILE)
}

fn keep_update_stop(kept: &KeptStop) {
    let written = serde_json::to_vec(kept)
        .map_err(|e| e.to_string())
        .and_then(|bytes| crate::secret::write_private_synced(&update_stop_file(), &bytes).map_err(|e| e.to_string()));
    if let Err(e) = written {
        crate::log::warn(
            "update",
            &format!("could not keep the update's stop on disk: {e}; a core started before the install starts open"),
        );
    }
}

fn forget_update_stop() {
    let _ = std::fs::remove_file(update_stop_file());
}

/// At a core's start, before any helper or window: an update's stop the last
/// core of this build kept stands for this one too, the start gate closed and
/// the chats' ties frozen, until it is called off as it would have been
/// there (the core restarted or gone during an update). One kept by a core of
/// another build was installed over, and is let go.
pub fn restore_update_stop() {
    let kept = match std::fs::read(update_stop_file()) {
        Ok(bytes) => serde_json::from_slice::<KeptStop>(&bytes).ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            // Left there: the next core may read it.
            return crate::log::warn("update", &format!("cannot tell whether an update was under way: {UPDATE_STOP_FILE}: {e}"));
        }
    };
    if !take_up_update_stop(kept, env!("TONARIUS_CORE_FP")) {
        forget_update_stop();
    }
}

/// `restore_update_stop` on what was read, for a core of build `ours`:
/// whether it stands.
fn take_up_update_stop(kept: Option<KeptStop>, ours: &str) -> bool {
    let Some(kept) = kept.filter(|k| k.fingerprint == ours) else { return false };
    let mut stops = stops();
    stops.bits |= Stop::Update.bit();
    stops.asker = kept.asker;
    crate::starts::set_update(true);
    CHATS_FROZEN.store(true, std::sync::atomic::Ordering::SeqCst);
    crate::log::warn(
        "update",
        "the last core stopped every session for an update neither installed nor called off: nothing starts until it is",
    );
    true
}

/// One test at a time that stops every session or reads the freeze, as each that
/// acts on a yes does (late.rs `Ticket::act`), each starting with no stop under way
/// and nothing frozen. The first thing a test takes, so that none waits for another
/// with it.
#[cfg(test)]
pub(crate) fn stops_for_test() -> std::sync::MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let alone = ONE.lock().unwrap_or_else(|e| e.into_inner());
    *stops() = Stops::NONE;
    CHATS_FROZEN.store(false, std::sync::atomic::Ordering::SeqCst);
    crate::starts::set_update(false);
    alone
}

/// Whether the chats' ties are frozen.
pub(crate) fn chats_frozen() -> bool {
    CHATS_FROZEN.load(std::sync::atomic::Ordering::SeqCst)
}

/// Sets `frozen` under the saves' lock: a save already taking its snapshot
/// or writing it is through before the sessions are stopped, so nothing of
/// the stopping goes into a snapshot or onto disk after the freeze.
fn freeze(last: &Mutex<Vec<u8>>, frozen: &std::sync::atomic::AtomicBool) {
    let _saving = last.lock().unwrap_or_else(|e| e.into_inner());
    frozen.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// What there is to keep of the sessions the window runs, and the rest the next
/// core is to tell. A chat also keeps the person's Codex trust choice, and the
/// mode it lets its helpers run unrestricted by.
pub(super) fn chats_now() -> SavedChats {
    let (unrestricted, helpers_unread) = (crate::background::let_unrestricted(), crate::background::unread());
    let (mut chats, sends, mut spawns, news, requests, mut halted, system_news, quota_told, submissions, gone) = {
        let r = reg().lock().unwrap_or_else(|e| e.into_inner());
        let sends: Vec<SavedSend> = r
            .held
            .iter()
            .map(|h| SavedSend {
                caller: h.caller.clone(),
                id: h.id.clone(),
                text: h.text.clone(),
                going_in: h.going_in.clone(),
                key: h.key.clone(),
                reply: h.reply,
            })
            .collect();
        // Whose mode says whether their helpers go on as they were let to
        // (authority.rs).
        let lets: std::collections::HashSet<&String> = unrestricted.iter().filter_map(|id| r.known.get(id)?.parent.as_ref()).collect();
        let chats: Vec<SavedChat> = r
            .known
            .iter()
            .filter(|(id, k)| {
                k.settings["background"] != true
                    && !is_dev(id.as_str())
                    // With helpers still to be read, whose they are is not known.
                    && (helpers_unread
                        || lets.contains(id)
                        || k.codex_trust.is_some()
                        || k.codex_project_hooks.is_some()
                        || r.owed.keys().any(|(_, s)| s == *id)
                        || sends.iter().any(|h| h.id == **id))
            })
            .filter_map(|(id, k)| {
                Some(SavedChat {
                    id: id.clone(),
                    provider: k.provider,
                    folder: k.folder.clone(),
                    account_path: k.account_path.clone(),
                    turns_ended: 0,
                    transcript: None,
                    mid_turn: false,
                    codex_trust: k.codex_trust.clone(),
                    codex_project_hooks: k.codex_project_hooks.clone(),
                    ties: ties_in(&r, id)?,
                })
            })
            .collect();
        let system_news = r.system_news.iter().filter(|n| n.survives_restart()).cloned().collect();
        let spawns = r.spawns.values().cloned().collect::<Vec<SpawnTaken>>();
        let halted: Vec<_> = r.halted.iter().map(|(id, h)| (id.clone(), h.clone())).collect();
        let (quota_told, submissions) = (quota_rows(&r.quota_told), r.submissions.clone());
        (chats, sends, spawns, r.news.clone(), late::saved(&r), halted, system_news, quota_told, submissions, r.gone.clone())
    };
    for c in &mut chats {
        c.turns_ended = crate::activity::turns_counted(&c.id).unwrap_or(0);
        c.transcript = transcripts().lock().unwrap_or_else(|e| e.into_inner()).get(&c.id).cloned();
        c.mid_turn = crate::activity::turn_state(&c.id)
            .is_some_and(|t| matches!(t.turn, crate::activity::Turn::Busy | crate::activity::Turn::Waiting));
    }
    chats.sort_by(|a, b| a.id.cmp(&b.id));
    spawns.sort_by_key(|s| s.request);
    halted.sort_by(|a, b| a.0.cmp(&b.0));
    SavedChats { chats, sends, spawns, news, requests, halted, quota_told, system_news, questions: saved_questions(), submissions, gone }
}

/// Writes `chats_now` out if it changed since the last write (background/persist.rs
/// `save` keeps the beat).
pub fn save_chats() {
    chats_saved();
}

/// `save_chats`, and whether what the chats' ties say now is on disk: for what
/// may only be done once it is written that it is being done. Not while they are
/// frozen, nor before the last core's are read.
pub(super) fn chats_saved() -> bool {
    #[cfg(test)]
    if let Some(saved) = super::test_support::saves_here() {
        return saved;
    }
    if !CHATS.is_open() {
        return false;
    }
    let saved = save_in_order(
        &CHATS_LAST,
        || snapshot_unless(&CHATS_FROZEN, || serde_json::to_vec_pretty(&chats_now()).ok()),
        |bytes| write_chats(&CHATS, bytes),
    );
    CHATS.tidy();
    if let Some(ok) = saved {
        crate::troubles::saved("chat ties", ok);
    }
    saved == Some(true)
}

/// Whether ties of the last core may still be read (`watch_unread_chats`).
pub(super) fn chats_unread() -> bool {
    CHATS.is_unread()
}

fn write_chats(store: &Store, bytes: &[u8]) -> bool {
    if let Err(e) = store.write(bytes) {
        crate::log::warn("agents", &format!("could not save the chats' ties to {}: {e}", store.main().display()));
        return false;
    }
    true
}

/// `snapshot`, unless `frozen` is set: asked as the snapshot is taken, under
/// the save's lock (`save_in_order`), so a save that waited there behind
/// another while the sessions were stopped (`freeze_chats`) takes nothing of
/// what the stopping did and writes nothing over what was written before it.
fn snapshot_unless(frozen: &std::sync::atomic::AtomicBool, snapshot: impl FnOnce() -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    if frozen.load(std::sync::atomic::Ordering::SeqCst) {
        return None;
    }
    snapshot()
}

/// Takes a snapshot and writes it if it differs from the last one written,
/// all under `last`: a save that took its snapshot ahead of another's and
/// wrote behind it would leave the older one on disk (the notifier's and the
/// periodic save run at once), for a core killed before
/// the next save to restore. `write` says whether the bytes are on disk, and
/// so does what this returns; None: there was no snapshot to save.
fn save_in_order(last: &Mutex<Vec<u8>>, snapshot: impl FnOnce() -> Option<Vec<u8>>, write: impl FnOnce(&[u8]) -> bool) -> Option<bool> {
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    let bytes = snapshot()?;
    if *last == bytes {
        return Some(true);
    }
    let ok = write(&bytes);
    if ok {
        *last = bytes;
    }
    Some(ok)
}

/// Takes up what the last core saved of the sessions the window runs, before
/// anything can ask after them. They are known again as they were, though not
/// running until the window starts them (`Known::waiting`). With the file
/// unread it is taken up once it does read (`watch_unread_chats`).
pub fn restore_chats() {
    restore_chats_from(&CHATS);
}

fn restore_chats_from(store: &Store) {
    let loaded = store.load(split_chats);
    join_loaded(store, loaded);
    store.open();
}

/// Has the chats' ties whose file did not read at the start taken up once it
/// does.
pub fn watch_unread_chats() {
    let join = |loaded| join_loaded(&CHATS, loaded);
    CHATS.watch(split_chats, join, || {
        {
            let mut last = CHATS_LAST.lock().unwrap_or_else(|e| e.into_inner());
            CHATS.joined();
            // Where these bytes went is not where the next go.
            last.clear();
        }
        gone_is_past();
        take_up_spawns();
        crate::background::save();
    });
}

/// What the person let Codex run in a chat stands only as far as both files have
/// it: the one written since is not the newer one where another build, which
/// does not know it, ran in between, and a yes taken back there would stand
/// again.
fn only_where_both(loaded: &mut Loaded<SavedChats>) {
    let (Some(main), Some(since)) = (&loaded.main, &mut loaded.since) else { return };
    for chat in &mut since.chats {
        let Some(other) = main.chats.iter().find(|c| c.id == chat.id) else { continue };
        chat.codex_trust = chat.codex_trust.take().filter(|trust| other.codex_trust.as_ref() == Some(trust));
        chat.codex_project_hooks = chat.codex_project_hooks.take().filter(|hooks| other.codex_project_hooks.as_ref() == Some(hooks));
    }
}

/// Takes up every file read. On what both know the one written since the other
/// did not read goes first: nothing in either says which is the newer. What is
/// of a session deleted meanwhile is kept apart (`Store::keep_deleted`).
fn join_loaded(store: &Store, mut loaded: Loaded<SavedChats>) {
    only_where_both(&mut loaded);
    for saved in loaded.main.iter_mut().chain(&mut loaded.since).chain(&mut loaded.aside) {
        take_gone(std::mem::take(&mut saved.gone));
    }
    let Loaded { main, since, mut aside, .. } = loaded;
    let mut sends = Vec::new();
    for saved in &mut aside {
        // Of any age by now: told of, and nothing is done by it. The person may
        // have thought better of their yes too.
        for chat in &mut saved.chats {
            chat.codex_trust = None;
            chat.codex_project_hooks = None;
        }
        for spawn in &mut saved.spawns {
            spawn.resume_on_restart = false;
        }
        sends.append(&mut saved.sends);
        saved.submissions.iter_mut().for_each(Submission::too_late);
    }
    let (mut chats, mut dropped) = (0, SavedChats::default());
    for saved in since.into_iter().chain(main).chain(aside) {
        chats += saved.chats.len();
        join_chats(saved, &mut dropped);
    }
    if chats > 0 {
        crate::log::warn("agents", &format!("took up the ties of {chats} chat(s) the last core left"));
    }
    give_back(sends, &mut dropped);
    let count = dropped.chats.len() + dropped.sends.len() + dropped.spawns.len() + dropped.system_news.len() + dropped.questions.len();
    if let Some(bytes) = serde_json::to_vec_pretty(&dropped).ok().filter(|_| count > 0) {
        store.keep_deleted(bytes, count);
    }
}

/// Sends a core held that lay aside unread since: too old to type in, so each
/// goes back to its sender, unless it is held here as well.
fn give_back(sends: Vec<SavedSend>, dropped: &mut SavedChats) {
    for s in sends {
        if is_gone(&s.caller) {
            dropped.sends.push(s);
            continue;
        }
        {
            let r = reg().lock().unwrap_or_else(|e| e.into_inner());
            if r.held.iter().any(|h| (&h.caller, &h.id, &h.text) == (&s.caller, &s.id, &s.text)) {
                continue;
            }
        }
        let went = if s.going_in.is_some() { "may have gone in, and is not typed again" } else { "never went in, and will not" };
        let line = format!(
            "Your held send to {} {went}: Tonarius could not read it for a while. {}",
            crate::agents::registry::shown(&s.id),
            undelivered_in(&s.caller, &s.id, &s.text)
        );
        reg().lock().unwrap_or_else(|e| e.into_inner()).news.push((s.caller, line));
    }
}

fn join_quota(r: &mut Registry, rows: Vec<QuotaRow>) {
    for (window, told) in quota_from(rows, now_ms()) {
        r.quota_told.entry(window).or_insert(told);
    }
}

/// `take_up_chats` beside what is known already, from another file or because
/// this core has been at work: that stands, and what is missing from it is
/// added.
fn join_chats(mut saved: SavedChats, dropped: &mut SavedChats) {
    let here = {
        let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
        join_quota(&mut r, std::mem::take(&mut saved.quota_told));
        saved.sends.retain(|s| !r.held.iter().any(|h| (&h.caller, &h.id, &h.text, &h.key) == (&s.caller, &s.id, &s.text, &s.key)));
        // Numbered on from the time its core started: the same number is the
        // same spawn.
        saved.spawns.retain(|s| !r.spawns.contains_key(&s.request));
        let (gone, questions): (BTreeMap<_, _>, _) =
            std::mem::take(&mut saved.questions).into_iter().partition(|(id, _)| r.gone.contains_key(id));
        saved.questions = questions;
        dropped.questions.extend(gone);
        let (here, missing) = std::mem::take(&mut saved.chats).into_iter().partition::<Vec<_>, _>(|c| r.known.contains_key(&c.id));
        saved.chats = missing;
        here
    };
    take_up_with(saved, dropped);
    here.into_iter().for_each(join_chat);
}

/// Adds what the last core had `c` owe to a chat this one knows, by the count
/// and the transcript it has here: its turns are counted from this start of it.
/// What the person let Codex run in it is not brought back: they may have
/// answered otherwise since, and are asked again where they have not.
fn join_chat(mut c: SavedChat) {
    let now = send_cursor(&c.id);
    let count = crate::activity::turns_counted(&c.id).unwrap_or(0);
    let same = transcripts().lock().unwrap_or_else(|e| e.into_inner()).get(&c.id) == c.transcript.as_ref();
    let mut owes = Vec::new();
    {
        let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
        // Deleted since the look that found it here.
        if !r.known.contains_key(&c.id) {
            return;
        }
        without_gone(&r.gone, &mut c.ties);
        if let Some(name) = c.ties.name.take().filter(|_| !r.names.contains_key(&c.id)) {
            r.name(&c.id, name, c.ties.name_given);
        }
        if let Some(task) = c.ties.task.take() {
            r.tasks.entry(c.id.clone()).or_insert(task);
        }
        for (caller, baseline, cursor) in std::mem::take(&mut c.ties.owed).into_iter().chain(std::mem::take(&mut c.ties.silent_owed)) {
            let key = (caller, c.id.clone());
            match r.owed.get_mut(&key) {
                // Asked again since: the answer goes from the first question.
                Some(o) if same => o.cursor = o.cursor.min(cursor),
                Some(_) => {}
                None => owes.push((key, baseline, cursor)),
            }
        }
        if count == 0 && !owes.is_empty() {
            // The turn that is over needs a number below any other.
            for o in r.owed.iter_mut().filter(|((_, id), o)| *id == c.id && o.baseline == 0).map(|(_, o)| o) {
                o.baseline = 1;
                o.moved_from = Some(0);
            }
        }
        for (key, baseline, cursor) in &owes {
            let mut o = chat_owes(&c, &key.0, *baseline, *cursor);
            // Its other marks go by turns nobody counts any more. One settled
            // with no word to the caller stays so, by the last turn there is.
            o.wake = WakeState {
                silent: o.wake.silent.map(|_| count.max(1)),
                unread_since: o.wake.unread_since,
                delivery_expired: o.wake.delivery_expired,
                ..WakeState::default()
            };
            (o.held_to, o.request_match) = (None, None);
            o.baseline = count.saturating_sub(1);
            if !same {
                (o.cursor, o.transcript_rev) = (now.offset, now.generation);
            }
            r.owed.insert(key.clone(), o);
        }
        for (caller, requests) in std::mem::take(&mut c.ties.requests) {
            r.requests.entry((caller, c.id.clone())).or_insert(requests);
        }
    }
    if !owes.is_empty() {
        crate::activity::count_at_least(&c.id, 1);
    }
}

/// The answer chat `c` owed `caller` as its core went. One not in by then will
/// not come: the CLI it was being written by went with that core.
fn chat_owes(c: &SavedChat, caller: &str, baseline: u32, cursor: u64) -> Owed {
    let ties = &c.ties;
    // Its turn was over, told so: what it left went with the core. Not
    // one it was in the middle of again: that turn is cut short below.
    let mut o =
        told_job_went(&ties.told_pending, caller, baseline, cursor).filter(|_| !c.mid_turn).unwrap_or_else(|| Owed::from(baseline, cursor));
    o.request_match = ties.request_matches.get(caller).copied();
    if let Some(requests) = ties.requests.get(caller) {
        o.upto = requests.made;
        o.queued = requests.open.iter().any(|q| !q.taken && q.queued);
    }
    if let Some(notice) = ties.notices.get(caller) {
        notice.restore(&mut o);
    }
    o.cut_short = (o.active() || o.watches_later_turns())
        && !o.job_went
        && (c.mid_turn || (o.active() && c.turns_ended <= baseline && !o.told_pending) || ties.cut_short.iter().any(|cut| cut == caller));
    o
}

#[cfg(test)]
pub(super) fn take_up_chats(saved: SavedChats) {
    take_up_with(saved, &mut SavedChats::default());
}

/// What is of a session deleted since goes into `dropped`.
fn take_up_with(mut saved: SavedChats, dropped: &mut SavedChats) {
    take_up_questions(saved.questions);
    submit::take_up(saved.submissions);
    let mut counts: Vec<(String, u32, Option<std::path::PathBuf>)> = Vec::new();
    let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
    join_quota(&mut r, saved.quota_told);
    // Text held for one of them goes back to its sender (`deliver_held`).
    let gone = r.gone.clone();
    let of_gone = |s: &SpawnTaken| gone.contains_key(&s.caller) || s.helper.as_ref().is_some_and(|h| gone.contains_key(h));
    dropped.chats.extend(saved.chats.extract_if(.., |c| gone.contains_key(&c.id)));
    dropped.spawns.extend(saved.spawns.extract_if(.., |s| of_gone(s)));
    dropped.system_news.extend(saved.system_news.extract_if(.., |n| gone.keys().any(|id| n.about(id))));
    for mut c in saved.chats {
        without_gone(&gone, &mut c.ties);
        let owed: Vec<_> = std::mem::take(&mut c.ties.owed).into_iter().chain(std::mem::take(&mut c.ties.silent_owed)).collect();
        let owed: Vec<_> = owed.into_iter().map(|(caller, baseline, cursor)| (chat_owes(&c, &caller, baseline, cursor), caller)).collect();
        let ties = c.ties;
        // A chat the window runs is the person's own, and nobody's to stop,
        // delete or answer for. What it owes callers stands.
        let mut settings = ties.settings;
        if let Some(o) = settings.as_object_mut() {
            for key in HELPER_SETTINGS {
                o.remove(key);
            }
            o.remove(CODEX_TRUST);
            o.remove(CODEX_PROJECT_HOOKS);
            o.remove("trustedInTonarius");
        }
        r.known.entry(c.id.clone()).or_insert(Known {
            provider: c.provider,
            account: account_name(&c.account_path),
            folder: c.folder,
            account_path: c.account_path,
            parent: None,
            settings,
            codex_trust: c.codex_trust.filter(|_| c.provider == Provider::Codex),
            codex_project_hooks: c.codex_project_hooks.filter(|_| c.provider == Provider::Codex),
            tools: ties.tools,
            tools_seen_ms: None,
            properties_launch: None,
            waiting: true,
            orphan: false,
        });
        if let Some(name) = ties.name {
            r.name(&c.id, name, ties.name_given);
        }
        // A turn that went with the core counts as ended, as a helper's does.
        let mut count = c.turns_ended;
        for (o, caller) in owed {
            if o.cut_short {
                count = count.max(o.notice_baseline().saturating_add(1));
            }
            r.owed.insert((caller, c.id.clone()), o);
        }
        r.requests.extend(ties.requests.into_iter().map(|(caller, requests)| ((caller, c.id.clone()), requests)));
        for (caller, n) in ties.seen {
            r.seen.insert((caller, c.id.clone()), n);
        }
        if let Some(task) = ties.task {
            r.tasks.insert(c.id.clone(), task);
        }
        counts.push((c.id, count, c.transcript));
    }
    // Ahead of any this core has taken since: they go in as they came.
    let sends = saved.sends.into_iter().map(|h| Held {
        caller: h.caller,
        id: h.id,
        text: h.text,
        since: now_ms(),
        going_in: h.going_in,
        key: h.key,
        reply: h.reply,
    });
    r.held.splice(0..0, sends);
    for mut s in saved.spawns {
        s.left_by_core = true;
        r.next_request = r.next_request.max(s.request.saturating_add(1));
        r.spawns.insert(s.request, s);
    }
    r.halted.extend(saved.halted.into_iter().filter(|(id, _)| !gone.contains_key(id)));
    for request in saved.requests.into_iter().filter(|a| !gone.contains_key(&a.caller)) {
        let line = late::cut_off(&request);
        if !r.news.iter().any(|(to, there)| *to == request.caller && *there == line) {
            late::say(&mut r, &request.caller, line);
        }
    }
    for (caller, line) in saved.news {
        let line = (caller, late::after_restart(line));
        if !r.news.contains(&line) {
            r.news.push(line);
        }
    }
    for news in saved.system_news.into_iter().rev() {
        if news.survives_restart() && !r.system_news.iter().any(|n| n.survives_restart() && n.subject() == news.subject()) {
            r.system_news.push(news);
        }
    }
    drop(r);
    for (id, count, transcript) in counts {
        crate::activity::keep_count(&id, count);
        if let Some(path) = transcript {
            transcripts().lock().unwrap_or_else(|e| e.into_inner()).insert(id, path);
        }
    }
}

/// What only a helper's settings hold (`registry::CORE_SETTINGS`, `background`):
/// a chat of the person's has none of them.
pub(super) const HELPER_SETTINGS: [&str; 4] = ["background", "resumeOnRestart", "connectors", "constraints"];

/// How long the sessions of the last core have had to come back: since this
/// one is up, or since its settings read, as none starts before that, and what
/// the last core saved: whoever nobody knows may be in that.
pub(super) fn core_up_ms() -> u64 {
    static UP: OnceLock<u64> = OnceLock::new();
    if crate::settings::unread().is_some() || crate::background::unread() || CHATS.is_unread() {
        return 0;
    }
    now_ms().saturating_sub(*UP.get_or_init(now_ms))
}

/// Whether a session the last core knew may yet be started by the window.
pub(super) fn returning(k: &Known, up_ms: u64) -> bool {
    k.waiting && up_ms < SESSION_RETURN_MS
}

/// A spawn the last core left that had come to a helper it saved, and that had not
/// got as far as `owe_from`: that helper answers its caller as any other, so owes
/// it now, its turns since (if any) the answer. Once for each spawn (`owed_placed`):
/// under a later core the debt may have been told and settled, and the helper be
/// long done. Once both registries are read.
pub fn take_up_spawns() {
    use crate::agents::said::{request_head, Request};
    let due: Vec<(u64, String, String)> = {
        let r = reg().lock().unwrap_or_else(|e| e.into_inner());
        r.spawns
            .values()
            .filter(|s| !s.owed_placed)
            .filter_map(|s| s.helper.as_ref().filter(|h| r.known.contains_key(*h)).map(|h| (s.request, s.caller.clone(), h.clone())))
            .collect()
    };
    for (request, caller, id) in due {
        #[cfg(test)]
        if !crate::agents::sweep_includes(&caller) {
            continue;
        }
        let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
        let Some(spawn) = r.spawns.get_mut(&request) else { continue };
        spawn.owed_placed = true;
        let opening = Request::new(1, spawn.params.request_key.clone(), request_head(&spawn.params.prompt), true);
        let key = (caller, id);
        if r.owed.contains_key(&key) {
            continue;
        }
        r.owed.insert(key.clone(), Owed::from(0, 0));
        r.requests.entry(key.clone()).or_insert_with(|| Requests { made: 1, open: vec![opening] });
        r.seen.entry(key).or_insert(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::held::{deliver_held, is_held};
    use crate::agents::notifier::lines::notice_line;
    use crate::agents::notifier::{owed_stands, Settled, CALLER_RETURN_MS};
    use crate::agents::owed::{last_shown, owe_from};
    use crate::agents::registry::{gone_from_the_window, parent_of, reg, register};
    use crate::agents::said::{first_words, TASK_CHARS};
    use crate::agents::spawn::SpawnTaken;
    use crate::agents::teardown::forget;
    use crate::agents::test_support::{
        alone_with_the_gone, forget_the_gone, kept_of_the_deleted, owed_chat, spawn_taken, sweep_only, take_up,
    };
    use std::collections::HashMap;

    /// Of two saves at once, the one that took its snapshot later writes
    /// later: a snapshot taken while another save is writing waits for it.
    #[test]
    fn a_save_snapshotted_later_is_the_one_left_on_disk() {
        static LAST: Mutex<Vec<u8>> = Mutex::new(Vec::new());
        let disk = std::sync::Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let write = |disk: std::sync::Arc<Mutex<Vec<Vec<u8>>>>| {
            move |bytes: &[u8]| {
                disk.lock().unwrap().push(bytes.to_vec());
                true
            }
        };
        let (snapping, snapped) = std::sync::mpsc::channel();
        let (newer_done, newer_written) = std::sync::mpsc::channel::<()>();
        let older = {
            let write = write(disk.clone());
            std::thread::spawn(move || {
                let snapshot = || {
                    snapping.send(()).unwrap();
                    // Let in, the newer save writes in this time.
                    let _ = newer_written.recv_timeout(std::time::Duration::from_millis(300));
                    Some(b"older".to_vec())
                };
                save_in_order(&LAST, snapshot, write);
            })
        };
        snapped.recv().unwrap();
        let newer = {
            let write = write(disk.clone());
            std::thread::spawn(move || {
                save_in_order(&LAST, || Some(b"newer".to_vec()), write);
                let _ = newer_done.send(());
            })
        };
        older.join().unwrap();
        newer.join().unwrap();
        assert_eq!(disk.lock().unwrap().last().map(Vec::as_slice), Some(&b"newer"[..]));
        // Unchanged since the last write: nothing written.
        save_in_order(&LAST, || Some(b"newer".to_vec()), |_| panic!("written again"));
    }

    /// A save that waited behind another while the chats were frozen takes
    /// no snapshot and writes nothing over what was written before.
    #[test]
    fn a_save_queued_behind_the_freeze_writes_nothing() {
        static LAST: Mutex<Vec<u8>> = Mutex::new(Vec::new());
        static FROZEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let (writing, wrote) = std::sync::mpsc::channel();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let first = std::thread::spawn(move || {
            save_in_order(
                &LAST,
                || snapshot_unless(&FROZEN, || Some(b"before".to_vec())),
                |_| {
                    writing.send(()).unwrap();
                    wait.recv().unwrap();
                    true
                },
            )
        });
        wrote.recv().unwrap();
        let queued = std::thread::spawn(|| {
            save_in_order(
                &LAST,
                || snapshot_unless(&FROZEN, || panic!("a snapshot after the freeze")),
                |_| panic!("written after the freeze"),
            )
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        FROZEN.store(true, std::sync::atomic::Ordering::SeqCst);
        go.send(()).unwrap();
        first.join().unwrap();
        queued.join().unwrap();
        assert_eq!(*LAST.lock().unwrap(), b"before");
    }

    /// A freeze that comes while a save is taking its snapshot waits for that
    /// save to be written: nothing goes onto disk once the freeze has
    /// returned and the sessions are being stopped.
    #[test]
    fn a_freeze_waits_for_the_save_under_way() {
        static LAST: Mutex<Vec<u8>> = Mutex::new(Vec::new());
        static FROZEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let said = std::sync::Arc::new(Mutex::new(Vec::<&str>::new()));
        let (snapping, snapped) = std::sync::mpsc::channel();
        let save = {
            let said = said.clone();
            std::thread::spawn(move || {
                save_in_order(
                    &LAST,
                    || {
                        snapshot_unless(&FROZEN, || {
                            snapping.send(()).unwrap();
                            // Let in, the freeze returns in this time.
                            std::thread::sleep(std::time::Duration::from_millis(200));
                            Some(b"before".to_vec())
                        })
                    },
                    |_| {
                        said.lock().unwrap().push("written");
                        true
                    },
                )
            })
        };
        snapped.recv().unwrap();
        freeze(&LAST, &FROZEN);
        said.lock().unwrap().push("frozen");
        save.join().unwrap();
        assert_eq!(*said.lock().unwrap(), ["written", "frozen"]);
    }

    /// A session that starts while every session is being stopped (a pane
    /// asking for its chat again, a helper's turn), or after, leaves the
    /// chats' ties frozen: the process may yet end with the stop, and a save
    /// then would write what the stopping did. Only the stop called off lifts
    /// it, and only once no other stop is under way; the core's leaving is
    /// never called off.
    #[test]
    fn a_stop_keeps_the_chats_frozen_until_it_is_called_off() {
        let _alone = stops_for_test();
        let start = || register("fz-start", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", None, false, serde_json::json!({}));
        let stopping = freeze_for_update(None, update_call_offs()).unwrap();
        start();
        assert!(chats_frozen(), "a start while it stops");
        drop(stopping);
        start();
        thaw_chats(Stop::PowerOff);
        assert!(chats_frozen(), "another stop called off");
        call_off_update();
        assert!(!chats_frozen(), "the update called off");
        drop(freeze_for_update(None, update_call_offs()).unwrap());
        freeze_chats(Stop::Leaving);
        call_off_update();
        start();
        assert!(chats_frozen(), "the core leaves all the same");
        forget("fz-start");
        // As a test that does not stop every session expects to find them.
        *stops() = Stops::NONE;
        CHATS_FROZEN.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// The window's word that the update is off, said while the sessions
    /// are still being stopped for it, takes effect as the stop returns and
    /// not before: a save meanwhile would write what the stopping does. It is
    /// not kept for the next update; said once the stop has returned, it
    /// lifts the freeze at once.
    #[test]
    fn an_update_called_off_during_its_stop_is_called_off_as_it_returns() {
        let _alone = stops_for_test();
        crate::starts::under_update_for_test("fz-gate");
        let stopping = freeze_for_update(None, update_call_offs()).unwrap();
        call_off_update();
        assert!(chats_frozen(), "not while the sessions are stopped");
        assert!(!crate::starts::open("fz-gate"), "nothing starts while they are");
        assert!(stopped_for_update(), "a window's hello hears it is stopped for an update");
        drop(stopping);
        assert!(!chats_frozen(), "as the stop returns");
        assert!(!stopped_for_update(), "and hears it no more once that is called off");
        assert!(crate::starts::open("fz-gate"), "and the gate is open again");
        drop(freeze_for_update(None, update_call_offs()).unwrap());
        assert!(!crate::starts::open("fz-gate"), "closed through the install's handoff");
        assert!(chats_frozen(), "the next update's freeze is its own");
        assert!(stopped_for_update(), "past the stop, until the update is called off");
        call_off_update();
        assert!(!chats_frozen(), "called off at once once the stop has returned");
        assert!(!stopped_for_update());
        assert!(crate::starts::open("fz-gate"));
    }

    /// A call off read after a stop's request whose thread gets there before
    /// the stop freezes (the stop still writing what helpers do) finds no
    /// stop to call off; the stop, stamped with the call offs before it, is
    /// refused as it would freeze, and nothing is frozen or closed. One
    /// stamped after the call off freezes as before.
    #[test]
    fn a_call_off_that_beats_its_stop_to_the_freeze_refuses_that_stop() {
        let _alone = stops_for_test();
        crate::starts::under_update_for_test("fz-beaten");
        let asked = update_call_offs();
        call_off_update();
        assert_eq!(freeze_for_update(None, asked).err(), Some(CALLED_OFF));
        assert!(!chats_frozen() && !stopped_for_update());
        assert!(crate::starts::open("fz-beaten"), "the gate stays open");
        let stopping = freeze_for_update(None, update_call_offs()).expect("asked after it");
        assert!(stopped_for_update());
        call_off_update();
        drop(stopping);
        assert!(!stopped_for_update() && crate::starts::open("fz-beaten"));
    }

    /// Nothing lifts an update's stop by the clock: an installer waiting on
    /// UAC for as long as nobody answers, its window gone as it handed the
    /// install over, finds it standing, saves and windows of the build
    /// installed and the asker itself coming back notwithstanding. A window of
    /// this core's own build, with the asker gone, says no install came, and
    /// calls it off; with the asker still there it does not. The freeze of the
    /// core's leaving or a PC's shutdown stays through it.
    #[test]
    fn an_updates_stop_stands_until_a_window_of_this_build_comes_with_the_asker_gone() {
        let _alone = stops_for_test();
        crate::starts::under_update_for_test("fz-uac");
        let asker = Window { pid: 4242, created_ms: Some(7) };
        let other = Window { pid: 4343, created_ms: Some(8) };
        let stopping = freeze_for_update(Some(asker), update_call_offs()).unwrap();
        let gone = |_: &Window| true;
        assert!(!stops().update_not_coming(other, true, gone), "not while its stop is under way");
        drop(stopping);
        save_chats();
        assert!(stopped_for_update() && !crate::starts::open("fz-uac"), "no save lifts it");
        assert!(!stops().update_not_coming(other, false, gone), "a window of the build installed");
        assert!(!stops().update_not_coming(asker, true, gone), "the asker itself, connecting again");
        assert!(!stops().update_not_coming(other, true, |_| false), "the asker still there, as on UAC before it went");
        assert!(stops().update_not_coming(other, true, gone), "this build again, its asker gone: no install came");
        // As `window_came` does then.
        stops().thaw(Stop::Update);
        assert!(crate::starts::open("fz-uac") && !chats_frozen());
        // Asked for on no window's connection, any window of this build calls it off.
        drop(freeze_for_update(None, update_call_offs()).unwrap());
        assert!(stops().update_not_coming(asker, true, |_| false));
        stops().thaw(Stop::Update);
        for why in [Stop::PowerOff, Stop::Leaving] {
            freeze_chats(why);
            drop(freeze_for_update(None, update_call_offs()).unwrap());
            stops().thaw(Stop::Update);
            assert!(chats_frozen(), "{why:?} holds once the update is called off");
            if why == Stop::PowerOff {
                thaw_chats(why);
                assert!(!chats_frozen(), "called off as the OS takes the shutdown back");
            }
        }
        // As a test that does not stop every session expects to find them.
        *stops() = Stops::NONE;
        CHATS_FROZEN.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// While an update's stop stands, the protocol's `shutdown` stops the core
    /// only for the window that froze it, by its process (not another
    /// process of that pid), or for a caller whose hello names a newer
    /// version of another build: another window, `tonarius --stop-core` or a
    /// caller not known is refused, the stop under way or returned. Once it
    /// lifts, by its call-off, a window of this build with the asker gone, or
    /// a panic in the stop, anyone stops it.
    #[test]
    fn a_core_held_for_an_update_stops_only_for_the_window_that_froze_it() {
        let _alone = stops_for_test();
        let asker = Window { pid: 4242, created_ms: Some(7) };
        let other = Window { pid: 4343, created_ms: Some(8) };
        // Admitted, the core would leave: the guard is let go at once here.
        let refused = |caller: Option<Window>, newer: bool| admit_shutdown(caller, newer).map(drop).is_err();
        let lifted = |how: &str| {
            for caller in [Some(other), Some(asker), None] {
                assert!(!refused(caller, false), "{how}: anyone stops it");
            }
        };
        lifted("nothing frozen");

        let stopping = freeze_for_update(Some(asker), update_call_offs()).unwrap();
        assert_eq!(admit_shutdown(Some(other), false).err(), Some(HELD_FOR_UPDATE), "another window, while it stops");
        assert!(!refused(Some(asker), false), "the asker, while it stops");
        drop(stopping);
        assert!(refused(Some(other), false), "another window or `--stop-core`");
        assert!(refused(Some(Window { pid: 4242, created_ms: Some(9) }), false), "another process given the asker's pid");
        assert!(refused(None, false), "a caller not known");
        assert!(!refused(Some(asker), false), "the asker: its Quit, its restart, on any connection of its");
        assert!(!refused(Some(other), true), "a newer build, replacing it");
        call_off_update();
        lifted("called off");

        drop(freeze_for_update(None, update_call_offs()).unwrap());
        assert!(refused(Some(other), false));
        // As `window_came` does, a window of this build with the asker gone.
        stops().thaw(Stop::Update);
        lifted("no install came");

        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _stopping = freeze_for_update(None, update_call_offs()).unwrap();
            assert!(refused(Some(other), false));
            panic!("the stop failed");
        }));
        assert!(panicked.is_err());
        lifted("the stop panicked");

        // Asked for on no window's connection: no one is its asker.
        drop(freeze_for_update(None, update_call_offs()).unwrap());
        assert!(refused(Some(asker), false) && refused(None, false));
        call_off_update();
        // The core's own leaving or a PC's shutdown is no update's stop.
        freeze_chats(Stop::Leaving);
        lifted("the core leaving");
        *stops() = Stops::NONE;
        CHATS_FROZEN.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// The stop that freezes the chats for an update makes its window the
    /// asker; a stop asked again while the freeze stands, by another window
    /// or on no window's connection, changes nothing of it, in memory or on
    /// disk. Once the freeze lifts, the next stop's window is the asker.
    #[test]
    fn only_the_stop_that_freezes_names_the_asker() {
        let _alone = stops_for_test();
        let asker = Window { pid: 4242, created_ms: Some(7) };
        let other = Window { pid: 4343, created_ms: Some(8) };
        let kept = || {
            let read = std::fs::read(update_stop_file()).ok();
            read.and_then(|b| serde_json::from_slice::<KeptStop>(&b).ok()).and_then(|k| k.asker)
        };
        let stopping = freeze_for_update(Some(asker), update_call_offs()).unwrap();
        drop(freeze_for_update(Some(other), update_call_offs()).unwrap());
        drop(freeze_for_update(None, update_call_offs()).unwrap());
        drop(stopping);
        assert_eq!((stops().asker, kept()), (Some(asker), Some(asker)), "the first stop's window");
        assert!(admit_shutdown(Some(other), false).is_err() && admit_shutdown(None, false).is_err());
        assert!(admit_shutdown(Some(asker), false).is_ok(), "the asker's Quit still goes");
        call_off_update();
        drop(freeze_for_update(Some(other), update_call_offs()).unwrap());
        assert_eq!((stops().asker, kept()), (Some(other), Some(other)), "a new freeze, a new asker");
        call_off_update();
    }

    /// A `shutdown` and an update's stop exclude each other: one admitted
    /// first has the stop refused, nothing frozen and the gate left open, so
    /// the window does not install as if the core stayed; let go (an
    /// `ifLeftOnly` refused), the stop goes again. The other way round, see
    /// `a_core_held_for_an_update_stops_only_for_the_window_that_froze_it`.
    #[test]
    fn a_shutdown_admitted_first_refuses_the_updates_stop() {
        let _alone = stops_for_test();
        crate::starts::under_update_for_test("fz-leaving");
        let leaving = admit_shutdown(None, false).unwrap();
        assert_eq!(admit_shutdown(None, false).err(), Some(LEAVING));
        assert_eq!(freeze_for_update(None, update_call_offs()).err(), Some(LEAVING));
        assert!(!stopped_for_update() && !chats_frozen() && crate::starts::open("fz-leaving"), "nothing of the stop");
        drop(leaving);
        drop(freeze_for_update(None, update_call_offs()).unwrap());
        assert!(stopped_for_update());
        call_off_update();
    }

    /// Only a hello naming another build and a newer version passes for the
    /// window an update installs; an older or same-version build, or one
    /// that names no version or build, does not.
    #[test]
    fn a_newer_build_is_another_build_of_a_newer_version() {
        let (ours, other) = (Some(env!("TONARIUS_CORE_FP")), Some("0000000000000000"));
        assert!(newer_build(other, Some("999.0.0")));
        assert!(!newer_build(other, Some(env!("CARGO_PKG_VERSION"))), "a dev build of this version");
        assert!(!newer_build(other, Some("0.0.1")), "an older version");
        assert!(!newer_build(ours, Some("999.0.0")), "this build");
        assert!(!newer_build(other, None) && !newer_build(None, Some("999.0.0")));
    }

    /// An update's stop is kept on disk while it stands, with its build and
    /// asker, and let go as it is called off. A core of that build started
    /// meanwhile (restarted, or gone and started again during the update)
    /// starts with it, the gate closed and the ties frozen; one of another
    /// build, the build installed, starts free of it.
    #[test]
    fn a_core_of_the_same_build_started_during_an_update_starts_stopped() {
        let _alone = stops_for_test();
        crate::starts::under_update_for_test("fz-kept");
        let asker = Window { pid: 4242, created_ms: None };
        drop(freeze_for_update(Some(asker), update_call_offs()).unwrap());
        let read = || std::fs::read(update_stop_file()).ok().and_then(|b| serde_json::from_slice::<KeptStop>(&b).ok());
        let kept = read().expect("kept while it stands");
        assert_eq!(kept, KeptStop { fingerprint: env!("TONARIUS_CORE_FP").into(), asker: Some(asker) });
        call_off_update();
        assert!(read().is_none(), "let go as it is called off");
        // A new core of the same build, as it starts.
        *stops() = Stops::NONE;
        CHATS_FROZEN.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(take_up_update_stop(Some(KeptStop { fingerprint: "fp-a".into(), asker: Some(asker) }), "fp-a"));
        assert!(stopped_for_update() && chats_frozen() && !crate::starts::open("fz-kept"), "it starts stopped");
        assert!(stops().update_not_coming(Window { pid: 1, created_ms: None }, true, |w| *w == asker), "its asker kept");
        call_off_update();
        assert!(crate::starts::open("fz-kept"));
        assert!(!take_up_update_stop(Some(KeptStop { fingerprint: "fp-a".into(), asker: None }), "fp-b"), "installed over");
        assert!(!take_up_update_stop(None, "fp-a"));
        assert!(!stopped_for_update() && crate::starts::open("fz-kept"));
    }

    /// What a helper was spawned on is kept with it, not with `agents.jsonl`,
    /// which is cut with the helper still there.
    #[test]
    fn a_helpers_task_is_one_line_and_comes_back_with_it() {
        assert_eq!(first_words("\n# Fix the **build**\n\nThen the rest.", TASK_CHARS).as_deref(), Some("Fix the build"));
        let long = "word ".repeat(40);
        let cut = first_words(&long, TASK_CHARS).unwrap();
        assert!(cut.ends_with('…') && cut.chars().count() <= TASK_CHARS + 1, "{cut}");
        let none = serde_json::json!({});
        register("tk-h", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", Some("tk-c"), false, none);
        reg().lock().unwrap().tasks.insert("tk-h".into(), first_words("Review the diff\nin detail", TASK_CHARS).unwrap());
        let saved: Ties = serde_json::from_slice(&serde_json::to_vec(&ties_of("tk-h").unwrap()).unwrap()).unwrap();
        assert_eq!(saved.task.as_deref(), Some("Review the diff"));
        forget("tk-h");
        assert!(ties_of("tk-h").is_none() && !reg().lock().unwrap().tasks.contains_key("tk-h"), "it goes with the helper");
        tie_back("tk-h", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", saved);
        assert_eq!(reg().lock().unwrap().tasks["tk-h"], "Review the diff");
        forget("tk-h");
    }

    #[test]
    fn request_numbers_survive_a_core_with_and_without_an_open_answer() {
        use crate::agents::owed::{owe_asked, requests_of, Asked};
        let (caller, id) = ("persist-request-caller", "persist-request-helper");
        let folder = "C:/p";
        let account = "C:/acc/anthropic/one";
        let ask = |text, key| owe_asked(caller, id, 0, 0, &Asked { text, key, reply: true });
        let round_trip = || {
            let saved = serde_json::to_vec(&ties_of(id).unwrap()).unwrap();
            forget(id);
            tie_back(id, Provider::Claude, folder, account, serde_json::from_slice(&saved).unwrap());
        };
        register(id, Provider::Claude, folder, account, Some(caller), false, serde_json::json!({ "background": true }));
        ask("first", None);
        round_trip();
        ask("second", Some("follow-up"));
        let open = requests_of(caller, id);
        assert_eq!(open.iter().map(|q| q.n).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(open[0].head, "first");
        assert_eq!(open[1].key.as_deref(), Some("follow-up"));
        reg().lock().unwrap().owed.remove(&(caller.into(), id.into()));
        assert!(ties_of(id).unwrap().requests[caller].open.is_empty(), "settled prompt heads need no save");
        round_trip();
        ask("third", None);
        assert_eq!(requests_of(caller, id)[0].n, 3);
        forget(id);
    }

    #[test]
    fn a_pending_match_round_trips_and_drops_with_the_settled_requests() {
        use crate::agents::notifier::settle_told;
        use crate::agents::owed::{owe_asked, requests_of, told_before, Asked};
        let (caller, id) = ("saved-match-caller", "saved-match-helper");
        let key = (caller.into(), id.into());
        let folder = "C:/p";
        let account = "C:/acc/anthropic/one";
        register(id, Provider::Claude, folder, account, Some(caller), false, serde_json::json!({ "background": true }));
        let ask = |turn, cursor, text| owe_asked(caller, id, turn, cursor, &Asked { text, key: None, reply: true });
        let round_trip = || {
            let saved = serde_json::to_vec(&ties_of(id).unwrap()).unwrap();
            forget(id);
            tie_back(id, Provider::Claude, folder, account, serde_json::from_slice(&saved).unwrap());
        };
        ask(0, 0, "first");
        let first = reg().lock().unwrap().owed[&key];
        settle_told(&mut reg().lock().unwrap(), key.clone(), Settled::Pending(1, 50, Some(1), None, false), &first);
        round_trip();
        let pending = reg().lock().unwrap().owed[&key];
        assert!(pending.told_pending && pending.request_match == Some(1));
        ask(1, 50, "second");
        told_before(&mut reg().lock().unwrap(), &key, pending.rev);
        round_trip();
        assert!(reg().lock().unwrap().owed[&key].request_match.is_none());
        assert_eq!(requests_of(caller, id).iter().map(|q| q.n).collect::<Vec<_>>(), [2]);
        forget(id);
    }

    #[test]
    fn silent_answers_are_saved_outside_the_older_readers_debts() {
        use crate::agents::notifier::{settle_told, Settled};
        let (caller, id) = ("downgrade-answer-caller", "downgrade-answer-helper");
        let key = (caller.into(), id.into());
        let ties = owed_chat(id, caller, 0, 0).ties;
        tie_back(id, Provider::Claude, ".", "acc", ties);
        let debt = reg().lock().unwrap().owed[&key];
        settle_told(&mut reg().lock().unwrap(), key.clone(), Settled::Silent(1, true), &debt);
        let saved = serde_json::to_value(ties_of(id).unwrap()).unwrap();
        assert_eq!(saved["owed"], serde_json::json!([]));
        forget(id);
        tie_back(id, Provider::Claude, ".", "acc", serde_json::from_value(saved).unwrap());
        assert!(!reg().lock().unwrap().owed[&key].active());
        assert!(reg().lock().unwrap().owed[&key].wake.unread_since.is_some());
        forget(id);
    }

    #[test]
    fn a_restart_records_an_interruption_after_an_idle_plan() {
        let (id, caller) = ("plan-restart-chat", "plan-restart-caller");
        let key = (caller.into(), id.into());
        let mut chat = owed_chat(id, caller, 3, 0);
        chat.ties.silent_owed = std::mem::take(&mut chat.ties.owed);
        chat.ties.notices.insert(
            caller.into(),
            SavedNotice { wake: WakeState { plan_through: Some(3), silent: Some(3), ..WakeState::default() }, ..Default::default() },
        );
        chat.mid_turn = true;
        take_up(vec![chat], Vec::new(), Vec::new());
        let (known, debt) = {
            let r = reg().lock().unwrap();
            let mut known = r.known[id].clone();
            known.waiting = false;
            (known, r.owed[&key])
        };
        assert!(debt.cut_short && debt.watches_later_turns());
        assert_eq!(crate::activity::turns_counted(id), Some(4));
        let Some((Some(line), Settled::Exited)) = notice_line(crate::pty::manager(), caller, "Session", id, &known, debt) else {
            panic!("the caller hears that the restart cut off the turn");
        };
        assert!(line.contains("core restarted"), "{line}");
        forget(id);
        crate::activity::forget(id);
    }

    #[test]
    fn a_legacy_helper_debt_stays_unnumbered_when_another_request_joins_it() {
        use crate::agents::owed::{owe_asked, requests_of, Asked};
        let (caller, id) = ("legacy-request-caller", "legacy-request-helper");
        let folder = "C:/p";
        let account = "C:/acc/anthropic/one";
        let legacy = owed_chat(id, caller, 3, 120).ties;
        tie_back(id, Provider::Claude, folder, account, legacy);
        let ask = || owe_asked(caller, id, 4, 140, &Asked { text: "new request", key: None, reply: true });
        ask();
        assert!(requests_of(caller, id).is_empty(), "the old count is unknown");
        reg().lock().unwrap().owed.remove(&(caller.into(), id.into()));
        ask();
        assert_eq!(requests_of(caller, id)[0].n, 1, "a fresh debt can be numbered");
        forget(id);
    }

    #[test]
    fn an_answer_restored_ahead_of_its_caller_waits_for_it() {
        let none = serde_json::json!({});
        // The order a core goes in: the helper first, as `restore` ties it back...
        let ties = Ties {
            parent: Some("rb-caller".into()),
            owed: vec![("rb-caller".into(), 3, 120)],
            seen: vec![("rb-caller".into(), 3)],
            ..Default::default()
        };
        tie_back("rb-helper", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", ties);
        let stands = |up_ms| owed_stands(&reg().lock().unwrap().known, "rb-caller", "rb-helper", up_ms);
        assert!(stands(0), "a caller not back yet is not one that is gone");
        assert!(stands(CALLER_RETURN_MS - 1));
        assert!(!stands(CALLER_RETURN_MS), "one that never comes back must not hold the helper from `reap` for good");
        // ... and its caller seconds later, as the window starts its CLI again.
        register("rb-caller", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", None, true, none);
        assert!(stands(CALLER_RETURN_MS * 100), "known, it is owed for as long as it takes");
        let key = ("rb-caller".to_string(), "rb-helper".to_string());
        assert_eq!(reg().lock().unwrap().owed.get(&key).map(|o| (o.baseline, o.cursor)), Some((3, 120)));
        assert_eq!(last_shown("rb-caller", "rb-helper"), Some(3));
        // Deleted, it purges what it was owed as ever.
        forget("rb-caller");
        assert!(!reg().lock().unwrap().owed.contains_key(&key));
        assert!(!owed_stands(&reg().lock().unwrap().known, "rb-caller", "nobody", 0), "and an unknown session is owed nothing");
        forget("rb-helper");
    }

    #[test]
    fn trust_in_tonarius_survives_a_core_restart_for_that_chat_only() {
        const ID: &str = "persist-codex-trust";
        const ACCOUNT: &str = "/accounts/openai/test";
        let folder = crate::golden::project();
        let grant = crate::codex::trust::project_trust(&folder).unwrap();
        let key = super::super::registry::codex_chat_trust_key;
        let trusted = || key(ID, ACCOUNT, &folder);
        register(ID, Provider::Codex, &folder, ACCOUNT, None, false, serde_json::json!({ (CODEX_TRUST): grant }));
        assert_eq!(crate::agents::settings_of(ID).get(CODEX_TRUST), None, "the grant stays out of MCP settings");
        let mut saved = chats_now();
        saved.chats.retain(|chat| chat.id == ID);
        let mut json = serde_json::to_value(SavedChats { chats: saved.chats, ..Default::default() }).unwrap();
        assert_eq!(json["chats"][0][CODEX_TRUST], serde_json::json!(grant));
        assert_eq!(json["chats"][0]["ties"]["settings"].get(CODEX_TRUST), None);
        forget(ID);
        take_up_chats(read_chats(json.to_string().as_bytes()));
        assert_eq!(trusted(), Some(grant.key));
        assert_eq!(key("another-chat", ACCOUNT, &folder), None);
        assert_eq!(key(ID, "/accounts/openai/other", &folder), None);
        assert_eq!(key(ID, ACCOUNT, "/other"), None);
        forget(ID);
        assert_eq!(trusted(), None);
        assert!(chats_now().chats.iter().all(|chat| chat.id != ID), "deleting removes the saved grant");
        json["chats"][0].as_object_mut().unwrap().remove(CODEX_TRUST);
        json["chats"][0]["trustedInTonarius"] = serde_json::json!(true);
        take_up_chats(read_chats(json.to_string().as_bytes()));
        assert_eq!(trusted(), None, "an older boolean cannot name an approved project");
        forget(ID);
        crate::activity::forget(ID);
    }

    #[test]
    fn a_chats_project_hook_grants_survive_a_core_restart_privately() {
        const ID: &str = "persist-codex-project-hook-grants";
        const ACCOUNT: &str = "/accounts/openai/test";
        let folder = crate::golden::project();
        let initial = serde_json::json!({ "entries": { "source:stop:0:0": "sha256:example" } });
        let register_with = |grants| {
            register(ID, Provider::Codex, &folder, ACCOUNT, None, false, serde_json::json!({ (CODEX_PROJECT_HOOKS): grants }));
        };
        let mut old = initial.clone();
        old["cwd"] = serde_json::json!(folder);
        register_with(old);
        assert!(crate::agents::settings_of(ID).get(CODEX_PROJECT_HOOKS).is_none());
        let mut saved = chats_now();
        saved.chats.retain(|chat| chat.id == ID);
        let saved = serde_json::to_vec(&SavedChats { chats: saved.chats, ..Default::default() }).unwrap();
        forget(ID);
        take_up_chats(read_chats(&saved));
        register_with(serde_json::json!({ "entries": {} }));
        let pinned = crate::agents::codex_chat_project_hooks(ID).unwrap();
        assert_eq!(serde_json::to_value(pinned).unwrap(), initial);
        forget(ID);
        crate::activity::forget(ID);
    }

    #[test]
    fn what_the_last_core_knew_of_a_chat_comes_back_with_it() {
        let mut chat = owed_chat("tc-chat", "tc-peer", 5, 20);
        chat.provider = Provider::Codex;
        // In the platform's own separators: the account's name is its last part.
        chat.account_path = if cfg!(windows) { "C:\\acc\\openai\\two" } else { "/acc/openai/two" }.into();
        chat.ties.name = Some("the chat".into());
        // One whose answer was in, one whose turn went with the core.
        chat.ties.owed.insert(0, ("tc-other".into(), 4, 10));
        chat.ties.seen = vec![("tc-other".into(), 5)];
        take_up(
            vec![chat],
            vec![SavedSend {
                caller: "tc-other".into(),
                id: "tc-chat".into(),
                text: "held across".into(),
                going_in: None,
                key: Some("fyi".into()),
                reply: false,
            }],
            Vec::new(),
        );
        let key = |caller: &str| (caller.to_string(), "tc-chat".to_string());
        {
            let r = reg().lock().unwrap();
            let k = &r.known["tc-chat"];
            assert!(k.waiting && k.parent.is_none() && k.account == "two");
            assert_eq!(r.names.get("tc-chat").map(String::as_str), Some("the chat"));
            assert!(!r.owed[&key("tc-other")].cut_short, "its answer was in before the core went");
            assert!(r.owed[&key("tc-peer")].cut_short, "this one never will be");
            assert_eq!(r.seen.get(&key("tc-other")), Some(&5));
            assert!(r.held.iter().any(|h| h.id == "tc-chat" && h.text == "held across" && !h.reply && h.key.as_deref() == Some("fyi")));
        }
        assert_eq!(crate::activity::turns_counted("tc-chat"), Some(6), "the stopped turn counts as ended, as a helper's does");
        let k = reg().lock().unwrap().known["tc-chat"].clone();
        assert!(returning(&k, 0) && returning(&k, SESSION_RETURN_MS - 1));
        assert!(!returning(&k, SESSION_RETURN_MS), "it has had its chance");
        // Held off while it may come back; then the caller hears.
        let o = reg().lock().unwrap().owed[&key("tc-peer")];
        assert!(notice_line(crate::pty::manager(), "tc-peer", "Session", "tc-chat", &k, o).is_none(), "the window has yet to start it");
        let mut gone = k.clone();
        gone.waiting = false;
        let (said, how) = notice_line(crate::pty::manager(), "tc-peer", "Session", "tc-chat", &gone, o).unwrap();
        assert!(matches!(how, Settled::Exited));
        assert!(said.unwrap().contains("has not started again"));

        // Text going in before that word is out does not swallow it.
        owe_from("tc-peer", "tc-chat", 6, 30);
        let o = reg().lock().unwrap().owed[&key("tc-peer")];
        assert!(o.resumed && !o.cut_short && o.cursor == 20, "this turn answers; the last one's end is still to be told");

        // The window has no such row: what was kept goes.
        {
            let r = reg().lock().unwrap();
            let names: HashMap<String, String> = [("other".to_string(), "x".to_string())].into_iter().collect();
            assert!(gone_from_the_window(&r, &names).contains(&"tc-chat".to_string()));
            assert!(gone_from_the_window(&r, &HashMap::new()).is_empty(), "a window with no list yet says nothing");
            let names: HashMap<String, String> = [("tc-chat".to_string(), "x".to_string())].into_iter().collect();
            assert!(!gone_from_the_window(&r, &names).contains(&"tc-chat".to_string()));
        }

        // Started again, it is any chat, and what it keeps stays for the next core.
        register("tc-chat", Provider::Codex, "C:\\p", "C:\\acc\\openai\\two", None, false, serde_json::json!({}));
        assert!(!reg().lock().unwrap().known["tc-chat"].waiting);
        let now = chats_now();
        let c = now.chats.iter().find(|c| c.id == "tc-chat").expect("a chat with debts is saved");
        assert_eq!(c.turns_ended, 6);
        assert_eq!(c.ties.owed.len(), 2);
        assert!(now.sends.iter().any(|h| h.id == "tc-chat"));
        reg().lock().unwrap().held.retain(|h| h.id != "tc-chat");
        forget("tc-chat");
        crate::activity::forget("tc-chat");
    }

    /// A chat saved with a parent comes back as the person's own, with nobody
    /// to stop, delete or answer for it, and none of a helper's settings; what
    /// its callers were owed stands.
    #[test]
    fn a_chat_saved_with_a_parent_comes_back_as_the_persons_own() {
        let mut chat = owed_chat("vm-chat", "vm-parent", 3, 40);
        chat.ties.parent = Some("vm-parent".into());
        chat.ties.settings = serde_json::json!({ "model": "sonnet", "resumeOnRestart": true, "connectors": true });
        chat.ties.auto_delete = true;
        let mut orphan = owed_chat("vm-orphan", "vm-parent", 3, 40);
        orphan.ties.orphan = true;
        take_up(vec![chat, orphan], Vec::new(), Vec::new());
        assert_eq!(parent_of("vm-chat"), None);
        {
            let r = reg().lock().unwrap();
            let k = &r.known["vm-chat"];
            assert_eq!(k.settings, serde_json::json!({ "model": "sonnet" }), "a helper's settings go");
            assert!(!r.known["vm-orphan"].orphan);
            assert!(!r.auto.contains_key("vm-chat"), "nothing deletes it but the person");
            assert!(r.owed.contains_key(&("vm-parent".to_string(), "vm-chat".to_string())), "what it was asked is still owed");
        }
        // Started again by the window, which names no parent: still nobody's.
        register("vm-chat", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", None, false, serde_json::json!({}));
        assert_eq!(parent_of("vm-chat"), None);
        assert!(crate::agents::registry::authorize("vm-parent", "vm-chat").is_err(), "no claim on it left");
        for id in ["vm-chat", "vm-orphan"] {
            forget(id);
            crate::activity::forget(id);
        }
    }

    /// A chat the person started in Claude Code's auto mode is saved and taken
    /// up with it.
    #[test]
    fn a_chat_saved_in_auto_mode_comes_back_in_it() {
        let mut chat = owed_chat("am-chat", "am-peer", 2, 10);
        chat.ties.settings = serde_json::json!({ "model": "opus", "permissionMode": "auto" });
        take_up(vec![chat], Vec::new(), Vec::new());
        let settings = reg().lock().unwrap().known["am-chat"].settings.clone();
        assert_eq!(settings["permissionMode"], "auto");
        forget("am-chat");
        crate::activity::forget("am-chat");
    }

    #[test]
    fn a_chat_with_nothing_to_keep_or_a_helper_is_not_saved_as_one() {
        let none = serde_json::json!({});
        register("sv-plain", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", None, false, none.clone());
        let bg = serde_json::json!({ "background": true });
        register("sv-bg", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", Some("sv-plain"), false, bg);
        register("sv-owed", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", None, false, none);
        owe_from("sv-plain", "sv-owed", 0, 0);
        owe_from("sv-plain", "sv-bg", 0, 0);
        let ids: Vec<String> = chats_now().chats.into_iter().map(|c| c.id).filter(|id| id.starts_with("sv-")).collect();
        assert_eq!(ids, ["sv-owed"], "helpers.json has the background one");
        for id in ["sv-plain", "sv-bg", "sv-owed"] {
            forget(id);
        }
    }

    /// A line still to be told goes into the file and comes back with the next
    /// core, once, however often it is written and read.
    #[test]
    fn a_line_still_to_be_told_outlives_a_core() {
        let line = ("nl-caller".to_string(), "The person took over your helper nl-h".to_string());
        reg().lock().unwrap().news.push(line.clone());
        assert!(chats_now().news.contains(&line));
        // Only this line is taken up again: the rest of what `chats_now` saw is
        // other tests' sessions, which a take-up would write back over theirs.
        let saved = SavedChats { news: vec![line.clone()], ..Default::default() };
        reg().lock().unwrap().news.retain(|l| *l != line);
        let back = read_chats(&serde_json::to_vec(&saved).unwrap());
        let again = read_chats(&serde_json::to_vec(&saved).unwrap());
        take_up_chats(back);
        take_up_chats(again);
        assert_eq!(reg().lock().unwrap().news.iter().filter(|l| **l == line).count(), 1);
        reg().lock().unwrap().news.retain(|l| *l != line);
    }

    /// The core that starts has removed the copies of files of This PC's, so it tells of
    /// no path to one. A file in Downloads is there still.
    #[test]
    fn a_copy_that_went_with_the_last_core_is_told_as_gone() {
        let line = |of: &str, result: &str| {
            (
                "nl-copied".to_string(),
                format!("Your tonarius_file_copy of {of}: the user allowed it, and Tonarius has done it. Result: {result}"),
            )
        };
        let here = line("\"a.txt\" from This PC", r#"{"path":"/pasted/a.txt"}"#);
        let there = line("\"a.txt\" to This PC", r#"{"saved":"a.txt"}"#);
        take_up_chats(SavedChats { news: vec![here, there.clone()], ..Default::default() });
        let mut r = reg().lock().unwrap();
        let told: Vec<_> = r.news.extract_if(.., |(of, _)| of == "nl-copied").collect();
        drop(r);
        assert_eq!((told.len(), &told[1]), (2, &there));
        assert!(told[0].1.contains("No copy is there") && !told[0].1.contains("/pasted"), "{}", told[0].1);
    }

    /// What this version cannot read is left word for word, whatever it is of.
    #[test]
    fn one_record_nobody_knows_costs_the_chats_file_only_itself() {
        let chat = serde_json::to_value(owed_chat("sp-chat", "sp-caller", 3, 40)).unwrap();
        let mut newer = chat.clone();
        newer["provider"] = "another".into();
        let file = serde_json::json!({
            "chats": [newer, chat],
            "sends": [{ "caller": "sp-caller", "id": "sp-chat", "text": "one" }, { "caller": 7 }],
            "news": [["sp-caller", "a line"], "no pair"],
            "systemNews": [{ "kind": { "later": {} } }],
            "quotaTold": [["claude/sp", "week", 90, null], ["claude/sp", "week", "most", null]],
            "questions": { "sp-chat": 5 },
            "laterField": { "x": 1 },
            "laterEmpty": [],
            "noHandoff": true
        });
        let Split { read, count, left } = split_chats(file.to_string().as_bytes()).unwrap();
        assert_eq!((read.chats.len(), read.sends.len(), read.news.len(), read.quota_told.len(), count), (1, 1, 1, 1, 4));
        assert!(read.system_news.is_empty() && read.questions.is_empty());
        let (left, unknown) = left.unwrap();
        assert_eq!(unknown, 7);
        let left: Value = serde_json::from_slice(&left).unwrap();
        let expected = serde_json::json!({
            "chats": [newer], "sends": [{ "caller": 7 }], "news": ["no pair"], "systemNews": [{ "kind": { "later": {} } }],
            "quotaTold": [["claude/sp", "week", "most", null]], "questions": { "sp-chat": 5 }, "laterField": { "x": 1 }
        });
        assert_eq!(left, expected);
        // Read again by the version that wrote it, nothing of the rest is in it.
        assert_eq!(split_chats(left.to_string().as_bytes()).unwrap().count, 0);
        assert!(split_chats(b"[]").is_none() && split_chats(b"{\"chats\": [").is_none());
        assert!(split_chats(&serde_json::to_vec(&read).unwrap()).unwrap().left.is_none());
    }

    /// The file held as the core starts: what is saved meanwhile goes beside
    /// it, and what the last core left joins the chat at work.
    #[test]
    fn ties_read_late_join_what_this_core_knows() {
        let dir = tempfile::tempdir().unwrap();
        let (chat, back) = ("jl-chat", "jl-back");
        let old = |id: &str| {
            let mut c = owed_chat(id, "jl-cut", 3, 40);
            c.ties.owed.push(("jl-in".into(), 2, 30));
            c.ties.owed.push(("jl-again".into(), 3, 20));
            c.ties.silent_owed.push(("jl-silent".into(), 2, 25));
            let settled = SavedNotice { wake: WakeState { silent: Some(2), ..WakeState::default() }, ..Default::default() };
            c.ties.notices.insert("jl-silent".into(), settled);
            let asked = |caller: &str| (caller.to_string(), Requests { made: 7, ..Default::default() });
            c.ties.requests = ["jl-in", "jl-again", "jl-silent", "jl-settled"].map(asked).into();
            c.ties.name = Some("the old name".into());
            c.ties.task = Some("the old task".into());
            c
        };
        let send =
            |text: &str| SavedSend { caller: "jl-cut".into(), id: chat.into(), text: text.into(), going_in: None, key: None, reply: true };
        let file = SavedChats { chats: vec![old(chat), old(back)], sends: vec![send("first")], ..Default::default() };
        let store = Store::for_test(dir.path(), "chat-ties");
        std::fs::write(store.main(), serde_json::to_vec(&file).unwrap()).unwrap();
        let held = crate::records::Unreadable::hold(&store.main());
        restore_chats_from(&store);
        assert!(store.is_unread() && !reg().lock().unwrap().known.contains_key(chat));

        register(chat, Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", None, true, serde_json::json!({}));
        let again = ("jl-again".to_string(), chat.to_string());
        {
            let mut r = reg().lock().unwrap();
            r.name(chat, "the new name".into(), false);
            r.owed.insert(again.clone(), Owed::from(0, 90));
            let s = send("second");
            r.held.push(Held { caller: s.caller, id: s.id, text: s.text, since: 1, going_in: None, key: None, reply: true });
        }
        assert!(write_chats(&store, b"{}"));
        drop(held);
        assert!(store.catch_up(split_chats, |loaded| join_loaded(&store, loaded)));

        let r = reg().lock().unwrap();
        let owed = |caller: &str, id: &str| r.owed[&(caller.to_string(), id.to_string())];
        assert!(!r.known[chat].waiting && r.known[back].waiting);
        assert_eq!((r.names[chat].as_str(), r.tasks[chat].as_str()), ("the new name", "the old task"));
        let cut = owed("jl-cut", chat);
        assert!(cut.cut_short && cut.baseline == 0 && cut.cursor == 40, "the turn went with the last core");
        let answered = owed("jl-in", chat);
        assert!(!answered.cut_short && answered.baseline == 0 && answered.cursor == 30, "its answer is there to read");
        let asked = r.owed[&again];
        assert_eq!((asked.baseline, asked.moved_from, asked.cursor), (1, Some(0), 20), "still to come, from the first question on");
        let silent = owed("jl-silent", chat);
        assert_eq!((silent.wake.silent, silent.cursor), (Some(1), 25), "settled already: there to read, and nobody is told");
        for caller in ["jl-in", "jl-again", "jl-silent", "jl-settled"] {
            assert_eq!(r.requests[&(caller.to_string(), chat.to_string())].made, 7, "{caller}");
        }
        assert!(owed("jl-cut", back).cut_short && owed("jl-cut", back).baseline == 3, "as at a start");
        assert_eq!(r.held.iter().filter(|h| h.id == chat).map(|h| h.text.as_str()).collect::<Vec<_>>(), ["first", "second"]);
        drop(r);
        assert_eq!(crate::activity::turns_counted(chat), Some(1));
        reg().lock().unwrap().held.retain(|h| h.id != chat);
        for id in [chat, back] {
            forget(id);
            crate::activity::forget(id);
        }
    }

    /// A chat deleted while the file is unread, by this core or by one after
    /// it that cannot read it either.
    #[test]
    fn a_chat_deleted_while_ties_are_unread_stays_deleted() {
        let _alone = alone_with_the_gone();
        let (chat, kept) = ("gl-chat", "gl-kept");
        let of_chat = |id: &str| id == chat || id == kept;
        let dir = tempfile::tempdir().unwrap();
        let mut file = SavedChats {
            chats: vec![owed_chat(chat, kept, 3, 40), owed_chat(kept, chat, 3, 40)],
            spawns: vec![spawn_taken(9_000_720, chat, None, true)],
            ..Default::default()
        };
        file.chats[0].codex_trust = None;
        let store = Store::for_test(dir.path(), "chat-ties");
        std::fs::write(store.main(), serde_json::to_vec(&file).unwrap()).unwrap();
        let held = crate::records::Unreadable::hold(&store.main());
        restore_chats_from(&store);
        crate::background::unread_for_test(true);
        register(chat, Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", None, true, serde_json::json!({}));
        forget(chat);
        let mut saved = chats_now();
        // Other tests have chats of their own.
        saved.chats.retain(|c| of_chat(&c.id));
        let saved = SavedChats { chats: saved.chats, gone: saved.gone, ..Default::default() };
        assert!(write_chats(&store, &serde_json::to_vec(&saved).unwrap()));

        forget_the_gone();
        let next = Store::for_test(dir.path(), "chat-ties");
        restore_chats_from(&next);
        assert_eq!(gone_now(), BTreeMap::from([(chat.to_string(), None)]));
        drop(held);
        assert!(next.catch_up(split_chats, |loaded| join_loaded(&next, loaded)));
        next.joined();
        assert!(write_chats(&next, b"{}"));
        let apart = split_chats(&kept_of_the_deleted(dir.path())).unwrap().read;
        assert_eq!((apart.chats.len(), apart.chats[0].id.as_str(), apart.spawns.len()), (1, chat, 1), "for the person to find");
        assert!(Store::for_test(dir.path(), "chat-ties").load(split_chats).aside.is_empty(), "and for no core to take up");
        crate::background::unread_for_test(false);
        {
            let r = reg().lock().unwrap();
            assert!(!r.known.contains_key(chat) && r.known[kept].waiting);
            assert!(!r.owed.keys().any(|(caller, id)| caller == chat || id == chat), "it owes nobody, and is owed nothing");
            assert!(!r.spawns.contains_key(&9_000_720));
        }
        gone_is_past();
        assert!(gone_now().is_empty());
        forget(kept);
        crate::activity::forget(kept);
    }

    /// Of any age by now: told of, and nothing is done by it.
    #[test]
    fn what_lay_aside_does_nothing_by_itself() {
        let (caller, chat) = ("as-caller", "as-chat");
        let send = |text: &str, going_in| SavedSend {
            caller: caller.into(),
            id: chat.into(),
            text: text.into(),
            going_in,
            key: None,
            reply: true,
        };
        let aside = SavedChats {
            chats: vec![owed_chat(chat, caller, 3, 40)],
            sends: vec![send("an old question", None)],
            spawns: vec![spawn_taken(9_000_730, caller, None, true)],
            ..Default::default()
        };
        let dir = tempfile::tempdir().unwrap();
        join_loaded(&Store::for_test(dir.path(), "chat-ties"), Loaded { aside: vec![aside], ..Default::default() });
        let mut r = reg().lock().unwrap();
        assert!(r.known.contains_key(chat));
        assert!(!r.held.iter().any(|h| h.caller == caller), "never typed");
        assert!(!r.spawns[&9_000_730].resume_on_restart, "never started");
        let told: Vec<_> = r.news.iter().filter(|(to, _)| to == caller).map(|(_, line)| line.clone()).collect();
        assert_eq!(told.len(), 1);
        assert!(told[0].contains("never went in") && told[0].contains(crate::paths::id_file_name(chat).as_str()), "{}", told[0]);
        r.news.retain(|(to, _)| to != caller);
        r.spawns.remove(&9_000_730);
        drop(r);
        forget(chat);
        crate::activity::forget(chat);
    }

    /// A core that ran in between wrote the one and not the other.
    #[test]
    fn what_a_person_let_codex_run_stands_only_where_both_files_have_it() {
        use crate::codex::project_hooks::GrantSet;
        let with = |id: &str, hooks: bool| {
            let mut c = owed_chat(id, "bf-caller", 3, 40);
            c.codex_project_hooks = hooks.then(GrantSet::default);
            c
        };
        let of = |chats| SavedChats { chats, ..Default::default() };
        let main = of(vec![with("bf-taken-back", false), with("bf-still", true)]);
        let since = of(vec![with("bf-taken-back", true), with("bf-still", true)]);
        let mut loaded = Loaded { main: Some(main), since: Some(since), ..Default::default() };
        only_where_both(&mut loaded);
        let hooks: Vec<_> = loaded.since.unwrap().chats.iter().map(|c| c.codex_project_hooks.is_some()).collect();
        assert_eq!(hooks, [false, true]);
    }

    /// Whoever nobody knows may be among the helpers that are yet to be read.
    #[test]
    fn nothing_is_given_up_while_helpers_are_unread() {
        let (caller, chat) = ("hu-lead", "hu-chat");
        let _sweep = sweep_only(&[caller, chat]);
        let taken = |request: u64, helper: &str| spawn_taken(request, caller, Some(helper), false);
        core_up_ms();
        crate::background::unread_for_test(true);
        take_up(vec![owed_chat(chat, caller, 3, 40)], Vec::new(), vec![taken(9_000_710, "hu-made")]);
        assert_eq!(core_up_ms(), 0);
        crate::agents::notifier::tick_for_test(caller);
        {
            let r = reg().lock().unwrap();
            assert!(!r.spawns[&9_000_710].settled);
            assert!(r.owed[&(caller.to_string(), chat.to_string())].wake.delivery_expired.is_none());
        }
        assert!(chats_now().chats.iter().any(|c| c.id == chat));
        crate::background::unread_for_test(false);
        // Known now, and not yet owed: left for `take_up_spawns`.
        register("hu-made", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", Some(caller), false, serde_json::json!({}));
        crate::agents::spawn::settle::settle_spawns();
        assert!(reg().lock().unwrap().spawns.contains_key(&9_000_710));
        take_up_spawns();
        crate::agents::spawn::settle::settle_spawns();
        let r = reg().lock().unwrap();
        assert!(!r.spawns.contains_key(&9_000_710) && r.owed.contains_key(&(caller.to_string(), "hu-made".to_string())));
        drop(r);
        for id in ["hu-made", chat] {
            forget(id);
        }
    }

    #[test]
    fn quota_levels_and_queued_notices_survive_a_core_restart() {
        let dir = tempfile::tempdir().unwrap();
        let account = "claude/quota-restore";
        let line = ("quota-restore-top".to_string(), "Account claude/quota-restore crossed 95%".to_string());
        let row = |label: &str, resets_at| (account.to_string(), label.to_string(), 95, resets_at);
        let future = row("week", crate::background::iso(now_ms() + 3_600_000));
        let past = row("5 hours", crate::background::iso(now_ms() - 60_000));
        let saved = SavedChats { news: vec![line.clone()], quota_told: vec![future.clone(), past], ..SavedChats::default() };
        std::fs::write(dir.path().join("chat-ties.json"), serde_json::to_vec(&saved).unwrap()).unwrap();

        restore_chats_from(&Store::for_test(dir.path(), "chat-ties"));
        let state = chats_now();
        let rows: Vec<_> = state.quota_told.into_iter().filter(|row| row.0 == account).collect();
        assert_eq!(rows, [future], "a window that is over says nothing");
        assert!(state.news.contains(&line));
        let mut r = reg().lock().unwrap();
        r.quota_told.retain(|(name, _), _| name != account);
        r.news.retain(|queued| *queued != line);
    }

    #[test]
    fn text_held_across_a_core_waits_for_the_chat_to_come_back() {
        let _sweep = sweep_only(&["ho-chat"]);
        take_up(
            vec![owed_chat("ho-chat", "ho-parent", 3, 40)],
            vec![SavedSend {
                caller: "ho-parent".into(),
                id: "ho-chat".into(),
                text: "and this".into(),
                going_in: None,
                key: None,
                reply: true,
            }],
            Vec::new(),
        );
        assert!(is_held("ho-parent", "ho-chat"));
        // Not running here, and so the same in either case while it may yet return.
        deliver_held(crate::pty::manager());
        assert!(is_held("ho-parent", "ho-chat"));
        reg().lock().unwrap().held.retain(|h| h.id != "ho-chat");
        forget("ho-chat");
    }

    /// No session comes back while the settings were never read: nothing held
    /// or owed is given up meanwhile, and the time to come back counts from
    /// the read.
    #[test]
    fn what_is_held_and_owed_waits_for_settings_never_read() {
        use crate::settings::OwnSettings;
        let (chat, caller) = ("ur-chat", "ur-caller");
        let _sweep = sweep_only(&[chat, caller]);
        // The time counts already, for a core that knows its settings.
        core_up_ms();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(core_up_ms() > 0);
        let own = OwnSettings::new("work-held", Some(OwnSettings::CUT));
        let send = SavedSend { caller: caller.into(), id: chat.into(), text: "and this".into(), going_in: None, key: None, reply: true };
        take_up(vec![owed_chat(chat, caller, 3, 40)], vec![send], Vec::new());
        // One whose time to come back is long over, were it counted.
        reg().lock().unwrap().known.get_mut(chat).unwrap().waiting = false;
        let key = (caller.to_string(), chat.to_string());
        let standing = || {
            let r = reg().lock().unwrap();
            let news = r.news.iter().filter(|(to, _)| to == caller).count();
            (r.held.iter().any(|h| h.id == chat), r.owed[&key].wake.delivery_expired.is_none(), news)
        };
        assert_eq!(core_up_ms(), 0);
        deliver_held(crate::pty::manager());
        crate::agents::notifier::tick_late_for_test(caller);
        assert_eq!(standing(), (true, true, 0), "as the last core left it");

        own.write("{}");
        assert!(core_up_ms() > 0);
        crate::agents::notifier::tick_late_for_test(caller);
        deliver_held(crate::pty::manager());
        assert_eq!(standing(), (false, false, 1), "judged once they read");
        deliver_held(crate::pty::manager());
        assert_eq!(standing().2, 1, "once");
        let mut r = reg().lock().unwrap();
        r.news.retain(|(to, _)| to != caller);
        r.owed.remove(&key);
        drop(r);
        forget(chat);
    }

    #[test]
    fn a_helper_a_later_core_finds_done_is_not_owed_again() {
        let _sweep = sweep_only(&["fd-caller"]);
        register("fd-caller", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", None, true, serde_json::json!({}));
        let bg = serde_json::json!({ "background": true });
        // The same spawn as a third core finds it: under the second the helper went on,
        // finished, and its caller was told; the first left it no debt.
        register("fd-done", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", Some("fd-caller"), false, bg.clone());
        let placed = SpawnTaken { owed_placed: true, ..spawn_taken(9_000_600, "fd-caller", Some("fd-done"), true) };
        // Under the first core: owed as any helper is.
        register("fd-ans", Provider::Claude, "C:\\p", "C:\\acc\\anthropic\\one", Some("fd-caller"), false, bg);
        let first = spawn_taken(9_000_601, "fd-caller", Some("fd-ans"), true);
        take_up(Vec::new(), Vec::new(), vec![placed, first]);
        take_up_spawns();
        {
            let r = reg().lock().unwrap();
            assert!(!r.owed.contains_key(&("fd-caller".to_string(), "fd-done".to_string())), "told already");
            assert!(r.owed.contains_key(&("fd-caller".to_string(), "fd-ans".to_string())));
            assert_eq!(r.requests[&("fd-caller".into(), "fd-ans".into())].made, 1);
            assert!(r.spawns[&9_000_601].owed_placed, "and not again under the next");
        }
        reg().lock().unwrap().spawns.retain(|request, _| ![9_000_600, 9_000_601].contains(request));
        forget("fd-done");
        forget("fd-ans");
        forget("fd-caller");
    }
}

//! What of the environments waits for the person, told outside their panel
//! (waits.rs). The `Store` that lists them and looks for their updates lives
//! here, with the window and not with the panel, which shows the same one.
//!
//! All of it is said by This PC: its core's list of the environments, what
//! that core met on its own line to each, and this window's link to each. An
//! environment has a say through its own link alone, and only over the one row
//! that has its id (`Thing::One`): which of Tonarius's sentences stands in it, or
//! none. The row goes with the environment.
//!
//! Most troubles here pass by themselves, so each is told once it has stood
//! for a while (`Trouble::after`), and after the PC wakes not before Docker had
//! its minutes. What cannot be told just now, as while a link is made again,
//! changes nothing: of itself alone (`waits::put_some`).

use super::store::{Docker, Store, guest};
use super::{Control, Doing, Environment, EnvironmentSettled, control, undelivered};
use crate::dto::LinkState;
use crate::kit::Tone;
use crate::models::Models;
use crate::waits::{self, Key, Open, Source, Tier, Wait};
use crate::wake::Wake;
use gpui::{App, AppContext, Context, Entity, EntityId, Subscription, Task};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};

/// A link that dropped, or a list that did not read.
pub(crate) const LINK_AFTER: Duration = Duration::from_secs(30);
/// Settings, skills or hooks that did not get there: sent again meanwhile.
pub(crate) const SENT_AFTER: Duration = Duration::from_secs(60);
/// Docker, where it has not answered since Tonarius started or the PC woke: Docker
/// Desktop takes its minutes then, and so do the links over it.
pub(crate) const DOCKER_AFTER: Duration = Duration::from_secs(300);
/// How often updates are looked for, and how soon again where that failed.
pub(crate) const OFFERS_EVERY: Duration = Duration::from_secs(24 * 3600);
pub(crate) const OFFERS_AGAIN: Duration = Duration::from_secs(3600);
/// Environments a row names.
const NAMED: usize = 3;

/// What waits, the same for as long as it does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Thing {
    /// The list of them, which does not read.
    List,
    /// Docker, which does not answer: one thing, however many it keeps from
    /// being used.
    Docker,
    /// One that was not made.
    NotMade,
    /// An update is ready, for one or more.
    Updates,
    /// The one with that id, whatever is wrong with it.
    One(String),
}

impl Thing {
    /// The environment that has a say in it.
    pub(crate) fn environment(&self) -> Option<&str> {
        match self {
            Thing::One(id) => Some(id),
            _ => None,
        }
    }

    pub(crate) fn kept(&self) -> String {
        match self {
            Thing::List => "list".into(),
            Thing::Docker => "docker".into(),
            Thing::NotMade => "not-made".into(),
            Thing::Updates => "updates".into(),
            Thing::One(id) => format!("one:{id}"),
        }
    }
}

/// What is wrong with one, the worst first: only one is told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Trouble {
    /// Its core does not start: it could not take Tonarius's settings.
    Refused,
    /// This window has no link to it.
    Cut,
    /// Its core is of another version. `offered`: an update for it is there.
    Other { offered: bool },
    /// This PC's core has no line to it, or what it sent did not get there.
    Unsent,
    /// Its containers cannot be asked for.
    NoDocker,
    /// Its hook listener did not start.
    HooksOff,
}

impl Trouble {
    fn after(self) -> Duration {
        match self {
            Trouble::Unsent => SENT_AFTER,
            _ => LINK_AFTER,
        }
    }

    /// `Wait::rank`. It is kept from one Tonarius to the next.
    fn rank(self) -> u8 {
        match self {
            Trouble::Refused => 0,
            Trouble::Cut => 1,
            Trouble::Other { .. } => 2,
            Trouble::Unsent => 3,
            Trouble::NoDocker => 4,
            Trouble::HooksOff => 5,
        }
    }
}

enum Look {
    Fine,
    /// It cannot be told now: what was told stands.
    Unknown,
    Bad(Trouble),
}

#[derive(Default)]
struct One {
    /// A chat or helper worked there as its link last stood.
    at_work: bool,
    /// Each trouble met since it was last well, and when first.
    met: BTreeMap<Trouble, Instant>,
    told: Option<Trouble>,
}

pub(crate) struct Signal {
    models: Models,
    store: Entity<Store>,
    ones: BTreeMap<String, One>,
    /// Those with an update, as the last look that could tell found them.
    offered: BTreeSet<String>,
    /// Since when the list does not read, and Docker does not answer.
    unread: Option<Instant>,
    silent: Option<Instant>,
    /// Docker has answered since Tonarius started.
    answered: bool,
    docker_told: bool,
    wake: Wake,
    /// The PC woke a moment ago: until then Docker and the links have time.
    waking: Option<Instant>,
    /// The hooks are asked after once as an environment gets into trouble.
    hooks_asked: BTreeSet<String>,
    guests: HashMap<String, (EntityId, [Subscription; 2])>,
    timer: Option<Task<()>>,
    _offers: Task<()>,
    _subs: Vec<Subscription>,
}

struct Global(Entity<Signal>);

impl gpui::Global for Global {}

/// Begins to look, for as long as the window is there.
pub(crate) fn watch(models: &Models, cx: &mut App) {
    let native = models.host.binding().target == crate::identity::Target::ThisPc && !models.host.session_paths().is_guest();
    if !native || !models.host.offers_environments() {
        return;
    }
    let store = cx.new(|cx| {
        let mut store = Store::new(models.clone(), true, cx);
        store.lasting = true;
        store
    });
    let hooks = crate::library::signal::entity(cx);
    let signal = cx.new(|cx| Signal {
        models: models.clone(),
        ones: BTreeMap::new(),
        offered: BTreeSet::new(),
        unread: None,
        silent: None,
        answered: false,
        docker_told: false,
        wake: Wake::new(),
        waking: None,
        hooks_asked: BTreeSet::new(),
        guests: HashMap::new(),
        timer: None,
        _offers: cx.spawn(async move |this, cx| {
            let mut since = Duration::ZERO;
            loop {
                cx.background_executor().timer(OFFERS_AGAIN).await;
                since += OFFERS_AGAIN;
                let looked = this.update(cx, |s: &mut Signal, cx| {
                    let due = since >= OFFERS_EVERY || !s.store.read(cx).offers_known();
                    due && s.store.update(cx, |store, cx| store.look_for_updates(cx))
                });
                match looked {
                    Ok(true) => since = Duration::ZERO,
                    Ok(false) => {}
                    Err(_) => return,
                }
            }
        }),
        _subs: vec![
            cx.observe(&store, |s, _, cx| s.look(cx)),
            cx.observe(&models.core, |s, _, cx| s.look(cx)),
            cx.observe(&hooks, |s, _, cx| s.look(cx)),
            // That one is done, whether or not the next look is answered.
            cx.subscribe(&models.core, |s, _, settled: &EnvironmentSettled, _| {
                if settled.updated {
                    s.offered.remove(&settled.id);
                }
            }),
        ],
        store,
    });
    cx.set_global(Global(signal.clone()));
    signal.update(cx, |s, cx| s.look(cx));
}

/// The one store of the window, read again for a panel that opens; one of its
/// own where the window looks at no environments.
pub(super) fn store(models: &Models, cx: &mut App) -> Entity<Store> {
    let kept = cx.try_global::<Global>().map(|g| g.0.read(cx)).filter(|s| s.models.core == models.core).map(|s| s.store.clone());
    match kept {
        Some(store) => {
            store.update(cx, |store, cx| store.opened(cx));
            store
        }
        None => cx.new(|cx| Store::new(models.clone(), true, cx)),
    }
}

/// The ids listed on This PC. None: not read, or not known here.
pub(crate) fn registered(cx: &App) -> Option<BTreeSet<String>> {
    let store = cx.try_global::<Global>()?.0.read(cx).store.read(cx);
    store.is_read().then(|| store.rows().iter().map(|row| row.id.clone()).collect())
}

/// How one stands, from its row on This PC and the lines to it.
fn stands(
    row: &Environment,
    doing: Option<Doing>,
    hook_unsent: bool,
    summary: Option<&str>,
    why: Option<&str>,
    guest: Option<&Models>,
    cx: &App,
) -> Look {
    // Made by another version: it can only be removed, and harms nothing.
    if row.recreate {
        return Look::Fine;
    }
    let core = guest.map(|guest| guest.core.read(cx));
    let starting = guest.is_some_and(|guest| guest.workspace.read(cx).environment_start.pending());
    match doing {
        // The person asked for it, and its page and the sidebar say how it goes.
        Some(Doing::Folders | Doing::Networks | Doing::Connecting) => return Look::Unknown,
        Some(_) => return Look::Fine,
        None if starting || core.is_some_and(|core| core.expected_shutdown.is_some()) => return Look::Fine,
        None => {}
    }
    let Some(link) = core.map(|core| core.link()) else { return Look::Unknown };
    let why = control(why);
    let up = link.state == LinkState::Up;
    match link.state {
        LinkState::Stopped => return Look::Fine,
        _ if !up && row.status == "Stopped" => return Look::Fine,
        LinkState::Mismatch => return Look::Bad(Trouble::Other { offered: row.offered_digest.is_some() }),
        _ if !up && why == Control::Refused => return Look::Bad(Trouble::Refused),
        LinkState::Down | LinkState::Elevated => return Look::Bad(Trouble::Cut),
        LinkState::Starting => return Look::Unknown,
        LinkState::Up => {}
    }
    match why {
        Control::Docker => return Look::Unknown,
        Control::Proxy => return Look::Bad(Trouble::NoDocker),
        Control::Lost => return Look::Bad(Trouble::Unsent),
        // Another version there: the update that is ready for it says so.
        Control::Old => return Look::Fine,
        Control::Well | Control::Refused => {}
    }
    if hook_unsent || summary.is_some_and(undelivered) {
        return Look::Bad(Trouble::Unsent);
    }
    match link.core.as_ref().is_some_and(|core| core.hooks_off) {
        true => Look::Bad(Trouble::HooksOff),
        false => Look::Fine,
    }
}

impl Signal {
    fn look(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if self.wake.woke() {
            self.waking = Some(now + DOCKER_AFTER);
        }
        let waking = self.waking.unwrap_or(now);
        self.watch_guests(cx);
        if self.models.core.read(cx).link().state != LinkState::Up {
            // Without This PC's core nothing is known of them, and what was
            // counted before is not counted on.
            (self.unread, self.silent) = (None, None);
            self.ones.values_mut().filter(|one| one.told.is_none()).for_each(|one| one.met.clear());
            return;
        }
        let mut next: Option<Duration> = None;
        let mut due = |at: Instant| {
            let left = at.saturating_duration_since(now);
            if !left.is_zero() {
                next = Some(next.map_or(left, |n| n.min(left)));
            }
            left.is_zero()
        };
        let store = self.store.clone();
        let store = store.read(cx);
        if store.unread.is_some() {
            let since = *self.unread.get_or_insert(now);
            if due(since + LINK_AFTER) {
                let stands = waits::of(Source::Environments, cx).into_iter().filter(|w| w.key != Key::Environments(Thing::List)).collect();
                let list = Key::Environments(Thing::List).kept();
                waits::put_some(Source::Environments, vec![unreadable()], stands, move |name| Some(name) != list.as_deref(), cx);
            }
            return self.look_again(next, cx);
        }
        if !store.is_read() {
            return;
        }
        self.unread = None;
        let rows = store.rows();
        self.ones.retain(|id, _| rows.iter().any(|row| row.id == *id));
        self.hooks_asked.retain(|id| rows.iter().any(|row| row.id == *id));

        let docker = store.docker();
        match &docker {
            Docker::Up => (self.silent, self.answered, self.docker_told) = (None, true, false),
            Docker::Unknown => {}
            // Nobody waits for it, and it is not asked for (`Store::lasting`).
            _ if rows.is_empty() => (self.silent, self.docker_told) = (None, false),
            Docker::Waiting | Docker::Down(_) => {
                let since = *self.silent.get_or_insert(now);
                let after = if self.answered { LINK_AFTER } else { DOCKER_AFTER };
                self.docker_told |= due((since + after).max(waking)) && matches!(docker, Docker::Down(_));
            }
        }
        let silent = docker.silent();

        // What cannot be told now, by its kept name: each thing by itself.
        let (mut waiting, mut untold) = (Vec::new(), BTreeSet::new());
        let mut hold = |thing| untold.extend(Key::Environments(thing).kept());
        if !rows.is_empty() && !matches!(docker, Docker::Up) {
            hold(Thing::Docker);
        }
        let mut hooks = false;
        for row in rows {
            let one = self.ones.entry(row.id.clone()).or_default();
            let guest = guest(&row.id, cx);
            if let Some(guest) = &guest {
                match guest.core.read(cx).link().state {
                    LinkState::Up => {
                        let status = guest.status.read(cx);
                        one.at_work = status.counts().working + status.helpers().working > 0;
                    }
                    LinkState::Stopped => one.at_work = false,
                    _ => {}
                }
            }
            if silent {
                // It stands as it did once Docker is back.
                hold(Thing::One(row.id.clone()));
                one.met.clear();
            }
            let hook_unsent = crate::library::signal::unsent(&row.id, cx);
            let look = match silent {
                // The one row on Docker is for all of them.
                true if self.docker_told => Look::Fine,
                true => Look::Unknown,
                false => {
                    stands(row, store.pending(&row.id, cx), hook_unsent, store.delivered(&row.id), store.why(&row.id), guest.as_ref(), cx)
                }
            };
            match look {
                Look::Fine => {
                    one.met.clear();
                    one.told = None;
                    self.hooks_asked.remove(&row.id);
                }
                Look::Unknown => hold(Thing::One(row.id.clone())),
                Look::Bad(trouble) => {
                    let since = *one.met.entry(trouble).or_insert(now);
                    if due((since + trouble.after()).max(waking)) {
                        one.told = Some(trouble);
                    } else {
                        hold(Thing::One(row.id.clone()));
                    }
                    // Whether a hook is missing there makes it the worse.
                    hooks |= self.hooks_asked.insert(row.id.clone());
                }
            }
            if let Some(trouble) = one.told {
                waiting.push(trouble_of(row, trouble, one.at_work, hook_unsent));
            }
        }
        if store.offers_known() && !silent {
            let ready = |row: &&Environment| row.recovery.is_none() && row.intent(store.revision()).is_some();
            self.offered = rows.iter().filter(ready).map(|row| row.id.clone()).collect();
        }
        if self.docker_told {
            waiting.push(docker_silent(self.ones.values().any(|one| one.at_work)));
        }
        if let Some((name, ..)) = store.left_nothing(cx) {
            waiting.push(not_made(&name));
        }
        // One in trouble has its own row, which says what the update is for.
        let ready = |row: &&Environment| {
            self.offered.contains(&row.id) && self.ones[&row.id].told.is_none() && store.pending(&row.id, cx).is_none()
        };
        let ready: Vec<_> = rows.iter().filter(ready).map(|row| row.name.as_str()).collect();
        waiting.extend(updates(&ready));
        if !rows.is_empty() && (silent || !store.offers_known()) {
            hold(Thing::Updates);
        }
        if self.models.core.read(cx).coordinator_work.is_none() {
            hold(Thing::NotMade);
        }
        waits::put_some(Source::Environments, waiting, vec![], move |name| untold.contains(name), cx);
        if hooks {
            cx.defer(crate::library::signal::look_again);
        }
        self.look_again(next, cx);
    }

    fn look_again(&mut self, after: Option<Duration>, cx: &mut Context<Self>) {
        self.timer = after.map(|after| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                let _ = this.update(cx, |s, cx| s.look(cx));
            })
        });
    }

    /// Hears of each one's link and of what its chats do.
    fn watch_guests(&mut self, cx: &mut Context<Self>) {
        let rows = self.store.read(cx).rows();
        let guests: HashMap<_, _> = rows.iter().filter_map(|row| Some((row.id.clone(), guest(&row.id, cx)?))).collect();
        self.guests.retain(|id, (entity, _)| guests.get(id).is_some_and(|guest| guest.core.entity_id() == *entity));
        for (id, guest) in guests {
            self.guests.entry(id).or_insert_with(|| {
                let core = cx.observe(&guest.core, |s, _, cx| s.look(cx));
                (guest.core.entity_id(), [core, cx.observe(&guest.status, |s, _, cx| s.look(cx))])
            });
        }
    }
}

const PLACE: &str = "Environments";

fn wait(thing: Thing, loud: bool, tone: Tone, short: &str, name: String, says: String, open: Option<String>) -> Wait {
    Wait {
        key: Key::Environments(thing),
        tier: if loud { Tier::Notify } else { Tier::Mark },
        rank: 0,
        tone,
        short: short.into(),
        name,
        says,
        place: PLACE,
        open: Open::Environment(open),
        notice: None,
    }
}

fn unreadable() -> Wait {
    let says = "Until it can, none of them can be started, updated or made. What is in Docker is not touched.";
    wait(Thing::List, true, Tone::Trouble, "Environments not read", "The list of environments cannot be read".into(), says.into(), None)
}

fn docker_silent(at_work: bool) -> Wait {
    let says = match at_work {
        true => "Chats were at work in your environments, and cannot go on until it does. Start Docker Desktop if it is not running.",
        false => "Your environments cannot be used until it does. Start Docker Desktop if it is not running.",
    };
    wait(Thing::Docker, at_work, Tone::Trouble, "Docker does not answer", "Docker Desktop does not answer".into(), says.into(), None)
}

fn not_made(name: &str) -> Wait {
    let says = "Its page says why. Try it again there, or take it off the list.";
    let title = format!("{} was not made", waits::named(name));
    wait(Thing::NotMade, false, Tone::Attention, "Environment not made", title, says.into(), Some(name.into()))
}

fn updates(ready: &[&str]) -> Option<Wait> {
    let keeps = "keeps the Tonarius it has until you update it.";
    let (name, says, open) = match ready {
        [] => return None,
        [one] => (format!("An update for {} is ready", waits::named(one)), format!("It {keeps}"), Some((*one).to_owned())),
        several => {
            let mut names: Vec<_> = several.iter().take(NAMED).map(|name| waits::named(name)).collect();
            if several.len() > NAMED {
                names.push(format!("{} more", several.len() - NAMED));
            }
            (format!("{} environments have an update ready", several.len()), format!("{}. Each {keeps}", names.join(", ")), None)
        }
    };
    Some(wait(Thing::Updates, false, Tone::Attention, "Environment update", name, says, open))
}

/// `hook`: one that is to run there did not get there.
fn trouble_of(row: &Environment, trouble: Trouble, at_work: bool, hook: bool) -> Wait {
    let name = waits::named(&row.name);
    let work = if at_work { "Chats were at work there. " } else { "" };
    let (loud, bad, short, name, says) = match trouble {
        Trouble::Refused => {
            let says = "It could not take Tonarius's settings, so no chat starts there. Its page says more.";
            (true, true, "Environment not usable", format!("Nothing starts in {name}"), says.to_owned())
        }
        Trouble::Cut => {
            let says = format!("{work}Its chats cannot be used until it answers again. Its page says why.");
            (at_work || hook, true, "Environment not usable", format!("Tonarius cannot reach {name}"), says)
        }
        Trouble::Other { offered } => {
            let then = if offered { "you update it" } else { "an update for it is there" };
            let says = format!("{work}This window cannot use its chats until {then}.");
            (at_work, at_work, "Environment to update", format!("{name} runs another version of Tonarius"), says)
        }
        Trouble::Unsent => {
            let says = match hook {
                true => "A hook you ticked for it may not run there. Tonarius tries again by itself.",
                false => "It goes on with the settings, skills and hooks it has. Tonarius tries again by itself.",
            };
            (hook, hook, "Environment not up to date", format!("Changes do not reach {name}"), says.to_owned())
        }
        Trouble::NoDocker => {
            let says = "Its agents cannot use containers. Tonarius tries again by itself.";
            (false, true, "Environment without Docker", format!("Docker does not work in {name}"), says.to_owned())
        }
        Trouble::HooksOff => {
            let says = "Its agents have no Tonarius tools, and Tonarius may not see what its chats do. Stop it and start it again.";
            (false, true, "Environment without hooks", format!("Hooks are off in {name}"), says.to_owned())
        }
    };
    let tone = if bad { Tone::Trouble } else { Tone::Attention };
    let wait = wait(Thing::One(row.id.clone()), loud, tone, short, name, says, Some(row.name.clone()));
    Wait { rank: trouble.rank(), ..wait }
}

/// One of each, for a picture of the list.
#[cfg(any(test, feature = "shots"))]
pub(crate) fn examples() -> Vec<Wait> {
    let of = |id: &str, name: &str, trouble, at_work, hook| {
        let row = serde_json::json!({ "id": id, "name": name, "status": "Running", "containerId": null, "digest": "d",
            "volume": "v", "fingerprint": "f", "removable": true });
        trouble_of(&serde_json::from_value(row).expect("a row"), trouble, at_work, hook)
    };
    let mut all = vec![
        of("1", "dev-box", Trouble::Refused, false, false),
        of("2", "an-environment-with-a-long-name", Trouble::Cut, true, false),
        of("3", "staging", Trouble::Other { offered: true }, false, false),
        of("4", "research", Trouble::Unsent, false, true),
        of("5", "sandbox", Trouble::NoDocker, false, false),
        of("6", "nightly", Trouble::HooksOff, false, false),
        docker_silent(false),
        unreadable(),
        not_made("playground"),
    ];
    all.extend(updates(&["parser-lab", "docs", "site", "tools", "bench"]));
    all
}

//! What waits for the person: one list, which the status bar's chip, the list
//! over it and the desktop notification all read
//! (docs/architecture/native-window.md, "What waits for the person").
//!
//! A source tells what waits of its own with `put`, all of it each time, and
//! nothing while it cannot read it: what it told last stands. To add one: a
//! `Source`, a `Key`, an `Open` with its page, and the calls of `put`.
//!
//! A stretch is the time from when a thing begins to wait until its source no
//! longer tells of it; one that gets worse than it was told of begins anew
//! (`Wait::level`). One notification goes out in it, `NOTICE_AFTER` into
//! it or at once where a deadline runs, while Tonarius is in the background and
//! the person has not had the thing itself up since. A hook is looked at once
//! more right before its own. An environment sets off one in `AGAIN`, however
//! often a thing begins anew there. What they were told of is kept with the
//! window's state, so that Tonarius starting again says nothing twice.

use crate::kit::Tone;
use crate::kit::text::visible;
use crate::models::Models;
use crate::panels::Provider;
use gpui::{App, AppContext, Context, Entity, Task, Window};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub(crate) mod within;

/// How long a thing waits before the desktop is told.
pub(crate) const NOTICE_AFTER: Duration = Duration::from_secs(30);
/// Until the window's state is read, which holds what was told before.
const STATE_AFTER: Duration = Duration::from_secs(2);
/// How old what the Library's folder and the accounts said of a hook may be as
/// its notification goes out.
const FRESH: Duration = Duration::from_secs(2);
/// How long what is due waits for that answer.
const ANSWER_AFTER: Duration = Duration::from_secs(10);
/// Characters of a name out of a file or an environment.
const NAME: usize = 60;
/// And of the core's words for why.
const SENTENCE: usize = 200;
/// Things a notification names.
const NAMED: usize = 3;
/// Between two notifications of one environment: what it says of itself may
/// come and go, and each time would be a stretch of its own.
const AGAIN: Duration = Duration::from_secs(30 * 60);
/// The level of a mark (`Wait::level`), and what stands before its kept name.
const MARK: u8 = u8::MAX;
const QUIET: &str = "mark";

/// Whether a kept name (`Key::kept`) is of what a source cannot tell now.
type Untold = Box<dyn Fn(&str) -> bool>;

/// Who tells of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Source {
    /// The requests of helpers, the changes chats want of the settings and the
    /// files they offer or want (dialogs/requests.rs).
    Asks,
    /// The Docker requests, from there too.
    Held,
    Hooks,
    Review,
    /// The environments and Docker (environments/signal.rs).
    Environments,
    /// Tonarius's core and the CLIs (settings/signal.rs).
    Updates,
    /// The Library's folder and copies (library/fix.rs).
    Library,
    // Tonarius itself (within.rs).
    Accounts,
    Copies,
    Starts,
    Power,
    Saves,
    Unread,
    Core,
}

/// What it is, the same for as long as it waits.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    /// A core's request or a chat's for a file, by who asks: a name somebody else chose, which its row
    /// has in a box before Tonarius's words.
    Asks {
        asked: Asked,
        who: String,
    },
    /// A request the Docker proxy holds, by its id.
    Held(String),
    /// A hook of the Library, by its name: itself, and on This PC's accounts.
    Hook(String),
    /// The same on the accounts of an environment, by that one's id.
    HookIn {
        environment: String,
        name: String,
    },
    /// The rows in Library Review, all of them one thing.
    Review,
    Environments(crate::environments::Thing),
    Updates(crate::settings::Thing),
    /// The Library's folder does not read.
    LibraryFolder,
    /// Copies of the Library's that wait for a yes to be taken out or replaced.
    Removal,
    /// What else there is to fix in the Library, all of it one thing.
    Fix,
    /// An account its provider refuses, as `provider/name`.
    Refused(String),
    /// The shared settings of a CLI.
    Copies(Provider),
    /// A project whose hooks a chat runs without, by its folder.
    Project(String),
    /// The Library's hooks, not checked as a chat started.
    Unchecked,
    /// One of them that a chat runs without, by its name.
    Skipped(String),
    /// The request to keep the PC awake.
    Awake,
    /// Tonarius's files that cannot be saved, all of them one thing.
    Unsaved,
    /// What the core saved before and cannot read, all of it one thing.
    Unread,
    /// What it saved before and found damaged, likewise.
    Damaged,
    /// The core has no listener.
    HooksOff,
}

impl Key {
    fn source(&self) -> Source {
        match self {
            Key::Asks { .. } => Source::Asks,
            Key::Held(_) => Source::Held,
            Key::Hook(_) | Key::HookIn { .. } => Source::Hooks,
            Key::Review => Source::Review,
            Key::Environments(_) => Source::Environments,
            Key::Updates(_) => Source::Updates,
            Key::LibraryFolder | Key::Removal | Key::Fix => Source::Library,
            Key::Refused(_) => Source::Accounts,
            Key::Copies(_) => Source::Copies,
            Key::Project(_) | Key::Unchecked | Key::Skipped(_) => Source::Starts,
            Key::Awake => Source::Power,
            Key::Unsaved => Source::Saves,
            Key::Unread | Key::Damaged => Source::Unread,
            Key::HooksOff => Source::Core,
        }
    }

    /// The environment that has a say in whether it waits, by its id.
    fn environment(&self) -> Option<&str> {
        match self {
            Key::Environments(thing) => thing.environment(),
            Key::Updates(thing) => thing.environment(),
            Key::HookIn { environment, .. } => Some(environment),
            _ => None,
        }
    }

    /// As the window's state keeps it. None: it does not outlive the core
    /// that told of it.
    pub(crate) fn kept(&self) -> Option<String> {
        match self {
            Key::Asks { .. } | Key::Held(_) => None,
            Key::Hook(name) => Some(format!("hook:{name}")),
            Key::HookIn { environment, name } => Some(format!("hook-in:{environment}:{name}")),
            Key::Review => Some("review".into()),
            Key::Environments(thing) => Some(format!("environments:{}", thing.kept())),
            Key::Updates(thing) => Some(format!("updates:{}", thing.kept())),
            Key::LibraryFolder => Some("library".into()),
            Key::Removal => Some("removal".into()),
            Key::Fix => Some("fix".into()),
            Key::Refused(account) => Some(format!("account:{account}")),
            Key::Copies(provider) => Some(format!("copies:{}", provider.key())),
            Key::Project(folder) => Some(format!("project:{folder}")),
            Key::Unchecked => Some("unchecked".into()),
            Key::Skipped(name) => Some(format!("skipped:{name}")),
            Key::Awake => Some("awake".into()),
            Key::Unsaved => Some("unsaved".into()),
            Key::Unread => Some("unread".into()),
            Key::Damaged => Some("damaged".into()),
            Key::HooksOff => Some("hooks-off".into()),
        }
    }
}

/// The environment of a kept key of a hook in one.
pub(crate) fn hook_in(kept: &str) -> Option<&str> {
    kept.strip_prefix("hook-in:")?.split_once(':').map(|(environment, _)| environment)
}

/// The source of a kept key; None for one a newer Tonarius wrote.
fn kept_by(kept: &str) -> Option<Source> {
    match kept.split_once(':').map_or(kept, |(source, _)| source) {
        "hook" | "hook-in" => Some(Source::Hooks),
        "review" => Some(Source::Review),
        "environments" => Some(Source::Environments),
        "updates" => Some(Source::Updates),
        "library" | "removal" | "fix" => Some(Source::Library),
        "account" => Some(Source::Accounts),
        "copies" => Some(Source::Copies),
        "project" | "unchecked" | "skipped" => Some(Source::Starts),
        "awake" => Some(Source::Power),
        "unsaved" => Some(Source::Saves),
        "unread" | "damaged" => Some(Source::Unread),
        "hooks-off" => Some(Source::Core),
        _ => None,
    }
}

/// As the window's state keeps `name`, told at `level`: the worst as it is, any
/// other with its level before it.
fn at_level(name: &str, level: u8) -> String {
    match level {
        0 => name.to_owned(),
        MARK => format!("{QUIET}:{name}"),
        _ => format!("{level}:{name}"),
    }
}

/// And back. No kept name begins with a number of its own.
fn level_of(kept: &str) -> (&str, u8) {
    match kept.split_once(':') {
        Some((QUIET, name)) => (name, MARK),
        Some((level, name)) => level.parse().map_or((kept, 0), |level| (name, level)),
        None => (kept, 0),
    }
}

/// How far outward it is told, by what it costs unseen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Tier {
    /// A deadline runs: the chip, and the desktop at once.
    Deadline,
    /// Work has stopped, or a protection does not run as it was set: the
    /// chip, and the desktop.
    Notify,
    /// It waits while work goes on: the chip alone.
    Mark,
}

/// A request to the person, by whoever told Tonarius of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Asked {
    /// The Docker proxy's, by its id.
    Docker(String),
    /// A core's: This PC's, or that of an environment by its id. Two cores may
    /// give theirs the same id.
    Core { environment: Option<String>, id: String },
    /// A chat's in an environment, by that one's id, for one file
    /// (dialogs/file.rs).
    File { environment: String, id: String },
}

impl Asked {
    /// Of a core in an environment, which makes as many as it likes and says
    /// itself how long each has. They come after This PC's, whose core tells of
    /// Docker's too and counts their time.
    pub(crate) fn of_guest(&self) -> bool {
        matches!(self, Asked::Core { environment: Some(_), .. } | Asked::File { .. })
    }

    /// Whether "Later" at this one is for `other` too: of the same core's chats
    /// and helpers. A Docker request is alone, since it comes from an
    /// environment and stands among This PC's.
    pub(crate) fn goes_with(&self, other: &Asked) -> bool {
        match (self.place(), other.place()) {
            (Some(place), Some(of)) => place == of,
            _ => self == other,
        }
    }

    /// Whose chats and helpers ask: an environment's, by its id, or This PC's.
    /// None: Docker's.
    fn place(&self) -> Option<Option<&str>> {
        match self {
            Asked::Docker(_) => None,
            Asked::Core { environment, .. } => Some(environment.as_deref()),
            Asked::File { environment, .. } => Some(Some(environment)),
        }
    }
}

/// Where a click leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Open {
    Review,
    /// The page of a hook of the Library.
    Hook(String),
    /// The dialog of that request, and nothing once it is over.
    Asked(Asked),
    /// The page of the environment of that name; None: the list of them.
    Environment(Option<String>),
    /// Library, on its first page, whose banners say what is wrong.
    Library,
    /// Library, on the list of what to fix.
    Fix,
    /// The page of an account of This PC's.
    Account(Provider, String),
    /// The page of what the accounts of a CLI share.
    Shared(Provider),
    /// The Properties of a chat of This PC's.
    Properties(String),
    /// The panel over the power chip.
    Power,
    Settings(crate::settings::Page),
    /// The list of all that waits.
    List,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wait {
    pub key: Key,
    pub tier: Tier,
    /// Which it is of the troubles its row may tell of, the worst 0.
    pub rank: u8,
    /// Trouble: something does not run. Attention: it waits.
    pub tone: Tone,
    /// The chip's words while it alone waits.
    pub short: String,
    pub name: String,
    /// What it means while nobody acts.
    pub says: String,
    pub place: &'static str,
    pub open: Open,
    /// The notification's title and body where it is told alone; None: `name`
    /// and `says`.
    pub notice: Option<(String, String)>,
}

impl Wait {
    /// How bad it is, the lower the worse: what was told at one says nothing of
    /// a lower one.
    fn level(&self) -> u8 {
        if self.tier == Tier::Mark { MARK } else { self.rank }
    }
}

struct Stretch {
    since: Instant,
    /// When its source told of it last.
    said: Instant,
    level: u8,
    /// The desktop was told, or the person had it up: at which level.
    told: Option<u8>,
    /// Its source was asked ahead of the notification, and has not told of it
    /// since.
    asked: bool,
}

#[derive(Default)]
pub(crate) struct Waits {
    /// A source that has not told yet has no part.
    parts: BTreeMap<Source, Vec<Wait>>,
    /// Those that could not tell all, and which names may still wait.
    partial: BTreeMap<Source, Untold>,
    /// The page the person went to last, and when.
    opened: Option<(Open, Instant)>,
    stretches: BTreeMap<Key, Stretch>,
    /// When the desktop was last told of an environment, by its id.
    environments: BTreeMap<String, Instant>,
    /// The list over the chip is up.
    listed: bool,
    timer: Option<Task<()>>,
}

struct Global(Entity<Waits>);

impl gpui::Global for Global {}

/// The app's one list, made on first use.
pub(crate) fn entity(cx: &mut App) -> Entity<Waits> {
    if let Some(global) = cx.try_global::<Global>() {
        return global.0.clone();
    }
    let waits = cx.new(|_| Waits::default());
    cx.set_global(Global(waits.clone()));
    waits
}

/// As a Tonarius that has just started: the fit check and the pictures open one
/// after another in one app.
#[cfg(any(test, feature = "shots"))]
pub(crate) fn start_over(cx: &mut App) {
    let waits = cx.new(|_| Waits::default());
    cx.set_global(Global(waits));
}

/// A name out of a file or an environment, as a line here says it.
pub(crate) fn named(name: &str) -> String {
    let mut cut: String = name.chars().take(NAME).collect();
    if cut.len() < name.len() {
        cut.push('…');
    }
    visible(&cut)
}

/// Words the core gave for why, as a sentence of a row.
pub(crate) fn sentence(why: &str) -> String {
    let mut cut: String = why.trim().trim_end_matches('.').chars().take(SENTENCE).collect();
    cut.push(if cut.len() < why.trim().trim_end_matches('.').len() { '…' } else { '.' });
    visible(&cut)
}

/// All that waits of `source` now.
pub(crate) fn put(source: Source, waits: Vec<Wait>, cx: &mut App) {
    debug_assert!(waits.iter().all(|w| w.key.source() == source));
    entity(cx).update(cx, |all, cx| {
        all.partial.remove(&source);
        all.put(source, waits, vec![], cx);
    });
    look_soon(cx);
}

/// What `source` can tell now, where it cannot tell all: `stands` is of what
/// it told before. What neither names is settled, unless its kept name is
/// `untold`: never more than the very things that could not be read.
pub(crate) fn put_some(source: Source, waits: Vec<Wait>, stands: Vec<Wait>, untold: impl Fn(&str) -> bool + 'static, cx: &mut App) {
    entity(cx).update(cx, |all, cx| {
        all.partial.insert(source, Box::new(untold));
        all.put(source, waits, stands, cx);
    });
    look_soon(cx);
}

/// The person went to that page.
pub(crate) fn opened(open: Open, cx: &mut App) {
    let now = cx.background_executor().now();
    entity(cx).update(cx, |all, _| all.opened = Some((open, now)));
    look_soon(cx);
}

/// What waits of `source`, as it told last.
pub(crate) fn of(source: Source, cx: &App) -> Vec<Wait> {
    cx.try_global::<Global>().and_then(|g| g.0.read(cx).parts.get(&source).cloned()).unwrap_or_default()
}

/// Whether `source` has told yet.
fn told(source: Source, cx: &App) -> bool {
    cx.try_global::<Global>().is_some_and(|g| g.0.read(cx).parts.contains_key(&source))
}

/// This PC's own core, which alone is asked.
pub(crate) fn of_this_pc(models: &Models) -> bool {
    models.host.binding().target == crate::identity::Target::ThisPc && !models.host.session_paths().is_guest()
}

/// Looks again at what is up and what is to be told, once whatever changed it
/// is done: a page was opened, Tonarius came to the front or went from it.
pub(crate) fn look_soon(cx: &mut App) {
    cx.defer(look);
}

/// Goes to `open`. A panel in the way goes, unless something in it is
/// unfinished: then nothing is touched.
pub(crate) fn go(open: &Open, window: &mut Window, cx: &mut App) {
    match open {
        Open::Review => crate::panels::open_review(window, cx),
        Open::Hook(name) => crate::panels::open_hook(name, window, cx),
        Open::Asked(asked) => crate::dialogs::look_at(Some(asked), window, cx),
        Open::Environment(_)
        | Open::Library
        | Open::Fix
        | Open::Account(..)
        | Open::Shared(_)
        | Open::Properties(_)
        | Open::Power
        | Open::Settings(_) => crate::panels::ways::open(open, window, cx),
        Open::List => {
            // All may be settled since the notification.
            if crate::panels::make_way(cx) {
                entity(cx).update(cx, |all, cx| all.show_list(true, cx));
            }
        }
    }
}

/// Whether the page of the thing itself is in view in Tonarius's window.
fn is_up(open: &Open, cx: &App) -> bool {
    match open {
        _ if crate::dialogs::showing(cx) => false,
        Open::Review => crate::panels::review_open(cx),
        Open::Hook(name) => crate::panels::hook_open(name, cx),
        // By its own request (`look`).
        Open::Asked(_) | Open::List => false,
        _ => crate::panels::ways::is_up(open, cx),
    }
}

/// Asked of the windows themselves: the palette takes one that never was in
/// front, as when Tonarius starts to the tray, for one that is.
fn in_front(cx: &mut App) -> bool {
    cx.windows().iter().any(|w| w.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false))
}

/// Puts `name` among what they were told of, at the worst level it was.
fn keep(told: &mut BTreeMap<String, u8>, name: String, level: u8) {
    let was = told.entry(name).or_insert(level);
    *was = level.min(*was);
}

fn names(told: &BTreeMap<String, u8>) -> BTreeSet<String> {
    told.iter().map(|(name, level)| at_level(name, *level)).collect()
}

fn look(cx: &mut App) {
    let Some(all) = cx.try_global::<Global>().map(|g| g.0.clone()) else { return };
    let Some(native) = cx.global::<crate::Targets>().0.first().map(|(_, m)| m.clone()) else { return };
    if native.host.binding().target != crate::identity::Target::ThisPc {
        return;
    }
    let front = in_front(cx);
    let now = cx.background_executor().now();
    // None: the window's state is not read yet.
    let kept = {
        let ws = native.workspace.read(cx);
        ws.loaded_yet().then(|| ws.state.waits_told.clone())
    };
    let unread = kept.is_none() && !native.workspace.read(cx).read_failed();
    let mut told = BTreeMap::new();
    for (name, level) in kept.iter().flatten().map(|kept| level_of(kept)) {
        keep(&mut told, name.to_owned(), level);
    }
    let mut due = Vec::new();
    let mut stale = Vec::new();
    let mut next: Option<Duration> = None;
    let mut later = |after: Duration| next = Some(next.map_or(after, |n| n.min(after)));
    let waits: Vec<Wait> = all.read(cx).in_order().into_iter().cloned().collect();
    for wait in &waits {
        let all = all.read(cx);
        // Told on the desktop as it came (`Workspace::approval_notice`), and
        // not again.
        if wait.key.source() == Source::Asks {
            continue;
        }
        let Some(stretch) = all.stretches.get(&wait.key) else { continue };
        let (name, level, environment) = (wait.key.kept(), wait.level(), wait.key.environment());
        // Of an environment, one that got worse again is told again (`put`).
        if let Some(was) = name.as_ref().filter(|_| environment.is_some()).and_then(|name| told.get_mut(name)) {
            *was = level.max(*was);
        }
        if let Some(level) = stretch.told {
            // Kept once the window's state takes it.
            name.into_iter().for_each(|name| keep(&mut told, name, level));
            continue;
        }
        if name.as_ref().and_then(|name| told.get(name)).is_some_and(|was| *was <= level) {
            continue;
        }
        // Seen: in front, or on a page they went to since it waits. One left
        // open before says nothing of what came later.
        let went = || all.opened.as_ref().is_some_and(|(open, at)| *open == wait.open && *at >= stretch.since);
        let page = is_up(&wait.open, cx) && (front || went());
        if page || matches!(&wait.key, Key::Held(id) if front && crate::dialogs::held_seen(id, cx)) {
            due.push((wait, false));
            continue;
        }
        let after = match wait.tier {
            Tier::Mark => continue,
            Tier::Deadline => Duration::ZERO,
            Tier::Notify => NOTICE_AFTER,
        };
        let waited = now.saturating_duration_since(stretch.since);
        let last = environment.and_then(|id| all.environments.get(id));
        let rest = last.and_then(|at| AGAIN.checked_sub(now.saturating_duration_since(*at))).filter(|left| !left.is_zero());
        match after.checked_sub(waited).filter(|left| !left.is_zero()) {
            Some(left) => later(left),
            // Whether it was told before cannot be known yet.
            None if name.is_some() && unread => later(STATE_AFTER),
            // It goes out as Tonarius leaves the front.
            None if front => {}
            None if let Some(rest) = rest => later(rest),
            // A file half written, or a change undone since: asked first.
            None if wait.key.source() == Source::Hooks && now.saturating_duration_since(stretch.said) > FRESH => {
                // Once: with no answer, as while the folder does not read, it
                // waits for a look that gets one (`HOOKS_EVERY`).
                if !stretch.asked {
                    stale.push(wait.key.clone());
                }
            }
            None => due.push((wait, true)),
        }
    }
    if !stale.is_empty() {
        all.update(cx, |all, _| {
            for key in &stale {
                all.stretches.entry(key.clone()).and_modify(|s| s.asked = true);
            }
        });
        crate::library::signal::look_again(cx);
        // One notification for all that is due, once the answer is there, or
        // without what was asked for where none comes.
        due.retain(|(wait, tell)| !tell || wait.tier == Tier::Deadline);
        later(ANSWER_AFTER);
    }
    for (wait, _) in &due {
        wait.key.kept().into_iter().for_each(|name| keep(&mut told, name, wait.level()));
    }
    if let Some(before) = &kept {
        // What was settled begins a new stretch when it waits again.
        let all = all.read(cx);
        let waiting: BTreeSet<_> = waits.iter().filter_map(|w| w.key.kept()).collect();
        let settled = |name: &str, source| all.parts.contains_key(&source) && all.partial.get(&source).is_none_or(|untold| !untold(name));
        told.retain(|name, _| waiting.contains(name) || kept_by(name).is_none_or(|source| !settled(name, source)));
        // Installing an update: the list takes no change now.
        if names(&told) != *before && native.workspace.read(cx).frozen() {
            later(STATE_AFTER);
        }
    } else if !told.is_empty() {
        later(if unread { STATE_AFTER } else { NOTICE_AFTER });
    }
    all.update(cx, |all, cx| {
        for (wait, tell) in &due {
            if let Some(id) = wait.key.environment().filter(|_| *tell) {
                all.environments.insert(id.to_owned(), now);
            }
            if let Some(stretch) = all.stretches.get_mut(&wait.key) {
                stretch.told = Some(wait.level());
            }
        }
        all.timer = next.map(|after| {
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(after).await;
                cx.update(look_soon);
            })
        });
    });
    let told = names(&told);
    if kept.is_some_and(|before| told != before) {
        native.workspace.update(cx, |ws, cx| {
            if !ws.frozen() {
                ws.state.waits_told = told;
                ws.changed(cx);
            }
        });
    }
    let tell: Vec<_> = due.into_iter().filter(|(_, tell)| *tell).map(|(wait, _)| wait).collect();
    notify(&native, &tell, cx);
}

fn notify(native: &Models, tell: &[&Wait], cx: &App) {
    let (title, body, open) = match tell {
        [] => return,
        [one] => {
            let (title, body) = one.notice.clone().unwrap_or_else(|| (one.name.clone(), one.says.clone()));
            (title, body, one.open.clone())
        }
        several => {
            let mut names: Vec<_> = several.iter().take(NAMED).map(|w| w.name.clone()).collect();
            if several.len() > NAMED {
                names.push(format!("{} more", several.len() - NAMED));
            }
            (format!("{} things to settle", several.len()), format!("{}.", names.join(", ")), Open::List)
        }
    };
    let notice = crate::desktop::Notice {
        origin: native.host.binding(),
        title,
        body,
        chat_id: None,
        sound: native.workspace.read(cx).prefs().sound,
        open: Some(open),
    };
    if let Err(e) = native.host.notify(notice) {
        log::warn!("notify: {e}");
    }
}

impl Waits {
    fn put(&mut self, source: Source, mut waits: Vec<Wait>, stands: Vec<Wait>, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        for wait in &waits {
            let level = wait.level();
            let new = Stretch { since: now, said: now, level, told: None, asked: false };
            let stretch = self.stretches.entry(wait.key.clone()).or_insert(new);
            (stretch.said, stretch.asked) = (now, false);
            // What was not told yet has its time anew only where it was a mark.
            if stretch.told.map_or(stretch.level == MARK && level != MARK, |told| level < told) {
                (stretch.since, stretch.told) = (now, None);
            } else if wait.key.environment().is_some() {
                // It may be told of worse again, once in `AGAIN`.
                stretch.told = stretch.told.map(|told| level.max(told));
            }
            stretch.level = level;
        }
        waits.extend(stands);
        if self.parts.get(&source) == Some(&waits) {
            return;
        }
        self.stretches.retain(|key, _| key.source() != source || waits.iter().any(|w| w.key == *key));
        self.parts.insert(source, waits);
        self.listed &= !self.stretches.is_empty();
        cx.notify();
    }

    /// What waits: a deadline first, This PC's before an environment's, then
    /// what does not run, then the rest.
    pub fn in_order(&self) -> Vec<&Wait> {
        let mut all: Vec<_> = self.parts.values().flatten().collect();
        let guest = |w: &Wait| matches!(&w.key, Key::Asks { asked, .. } if asked.of_guest());
        all.sort_by_key(|w| (w.tier != Tier::Deadline, w.tone != Tone::Trouble, w.tier, guest(w)));
        all
    }

    pub fn listed(&self) -> bool {
        self.listed
    }

    /// The list up, while there is something to list. True: that changed it.
    pub fn show_list(&mut self, on: bool, cx: &mut Context<Self>) -> bool {
        let on = on && !self.stretches.is_empty();
        let changed = on != self.listed;
        if changed {
            self.listed = on;
            cx.notify();
        }
        changed
    }
}

/// What the chip says, the longest first: a bar too narrow for one takes the
/// next.
pub(crate) fn chip_words(waits: &[&Wait]) -> Vec<String> {
    let n = waits.len();
    let own = match waits {
        [] => return Vec::new(),
        [one] => Some(one.short.clone()),
        _ => None,
    };
    own.into_iter().chain([format!("{n} to settle"), n.to_string()]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(name: &str, tier: Tier, tone: Tone) -> Wait {
        Wait {
            key: Key::Hook(name.into()),
            tier,
            rank: 0,
            tone,
            short: "Hook changed".into(),
            name: format!("{name} changed in the folder"),
            says: "The version you approved keeps running.".into(),
            place: "Library, Hooks",
            open: Open::Hook(name.into()),
            notice: None,
        }
    }

    #[test]
    fn a_deadline_comes_first_and_then_what_does_not_run() {
        let mut all = Waits::default();
        let asked = Asked::Core { environment: None, id: "a".into() };
        let asks = Key::Asks { asked, who: "Parser rewrite".into() };
        assert_eq!(asks.kept(), None);
        all.parts.insert(Source::Asks, vec![Wait { key: asks.clone(), ..wait("asks", Tier::Deadline, Tone::Attention) }]);
        let held = Wait { key: Key::Held("a".into()), ..wait("held", Tier::Deadline, Tone::Attention) };
        all.parts.insert(Source::Review, vec![Wait { key: Key::Review, ..wait("review", Tier::Notify, Tone::Attention) }]);
        all.parts.insert(Source::Hooks, vec![wait("one", Tier::Mark, Tone::Attention), wait("two", Tier::Notify, Tone::Trouble)]);
        all.parts.insert(Source::Held, vec![held]);
        let keys: Vec<_> = all.in_order().into_iter().map(|w| w.key.clone()).collect();
        assert_eq!(keys, [asks, Key::Held("a".into()), Key::Hook("two".into()), Key::Review, Key::Hook("one".into())]);
    }

    #[test]
    fn the_chip_names_one_thing_and_counts_several() {
        let (one, two) = (wait("one", Tier::Notify, Tone::Attention), wait("two", Tier::Mark, Tone::Attention));
        assert!(chip_words(&[]).is_empty());
        assert_eq!(chip_words(&[&one]), ["Hook changed", "1 to settle", "1"]);
        assert_eq!(chip_words(&[&one, &two]), ["2 to settle", "2"]);
    }

    #[test]
    fn a_kept_key_names_its_source_and_a_name_shows_what_it_hides() {
        let environment = Key::Environments(crate::environments::Thing::One("e".into()));
        let cli = Key::Updates(crate::settings::Thing::Cli { environment: Some("e".into()), what: crate::settings::Fault::Back });
        let keys = [
            Key::Hook("a:b".into()),
            Key::HookIn { environment: "e".into(), name: "a:b".into() },
            Key::Review,
            Key::LibraryFolder,
            Key::Removal,
            Key::Fix,
            Key::Refused("claude/work".into()),
            Key::Copies(Provider::Codex),
            Key::Project("C:/work/site".into()),
            Key::Unchecked,
            Key::Skipped("a:b".into()),
            Key::Awake,
            Key::Unsaved,
            Key::Unread,
            Key::Damaged,
            Key::HooksOff,
            environment,
            cli,
        ];
        let kept: BTreeSet<_> = keys.iter().map(|key| key.kept().unwrap()).collect();
        assert_eq!(kept.len(), keys.len(), "each has one of its own");
        for key in keys {
            let kept = key.kept().unwrap();
            assert_eq!(kept_by(&kept), Some(key.source()), "{key:?}");
            for level in [0, 1, 3, MARK] {
                assert_eq!(level_of(&at_level(&kept, level)), (kept.as_str(), level), "{key:?}");
            }
        }
        assert_eq!(Key::Held("a".into()).kept(), None);
        assert_eq!((hook_in("hook-in:e:a:b"), hook_in("hook:e:a")), (Some("e"), None));
        assert_eq!(kept_by("unheard-of:codex/main"), None, "a newer Tonarius's");
        assert_eq!(named("a\u{202e}b"), "a\\u{202e}b");
        assert_eq!(named(&"n".repeat(NAME + 1)).chars().count(), NAME + 1);
        assert!(named(&"n".repeat(NAME + 1)).ends_with('…'));
    }
}

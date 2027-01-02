//! Only the native coordinator supplies the registry, names and receipts.
//! A guest workspace outlives its reader and any number of reconnects.

use super::{panels, state_file, NativeHost, Outputs, Writer};
use crate::corelink::{self, coordinate, GuestLink, LinkState};
use crate::environments::driver::lifecycle::{self, Action};
use crate::environments::{
    coordinator::{self, Operation},
    image, update as maintenance, EnvironmentId, EnvironmentName,
};
use futures::channel::oneshot;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, LazyLock, Mutex, OnceLock,
};
use std::time::{Duration, Instant};
use tonarius_window::{
    event,
    identity::{Binding, Target},
    Mailbox,
};

struct Workspace {
    serial: u64,
    outputs: Arc<Outputs>,
    link: Option<Arc<GuestLink>>,
    offline: LinkState,
    was_connected: bool,
    /// The environment's name, its container's and that one's id, as the
    /// registry last had them.
    container: Container,
}

#[derive(Default)]
struct Container {
    names: [String; 2],
    id: String,
}

impl Container {
    /// Docker writes an id as its first 12 digits or whole.
    const SHORT_ID: usize = 12;

    fn of(row: &Value) -> Self {
        let text = |field: &str| row[field].as_str().unwrap_or_default().to_owned();
        Self { names: [text("name"), text("containerName")], id: text("containerId") }
    }

    fn is(&self, name: &str) -> bool {
        !name.is_empty() && (self.names.iter().any(|own| own == name) || (name.len() >= Self::SHORT_ID && self.id.starts_with(name)))
    }
}

impl Workspace {
    fn state(&self) -> LinkState {
        self.link.as_ref().map_or_else(|| self.offline.clone(), |l| l.state())
    }

    fn disconnect(&mut self, state: &'static str, reason: &str) -> Option<Arc<GuestLink>> {
        self.offline = LinkState { state, error: Some(reason.into()), revision: self.state().revision + 1, ..Default::default() };
        self.link.take()
    }
}

/// What an operation does to the guest's link on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Effect {
    /// Nothing: a link that breaks meanwhile is told of.
    None,
    Shutdown,
    /// Update, Refresh, Recover: it breaks, and the guest comes back by itself.
    Replaced,
    /// The guest comes up by itself, and may fail to answer at first.
    Started,
    Attaching,
}

impl Effect {
    fn of(action: Action) -> Self {
        match action {
            Action::Stop | Action::Remove => Self::Shutdown,
            Action::Start => Self::Started,
            _ => Self::None,
        }
    }

    fn returns(self) -> bool {
        matches!(self, Self::Replaced | Self::Started)
    }
}

enum Maintenance {
    Running(Effect),
    // The coordinator may have deleted the registration before losing
    // the reply. Keep the writer and UI sealed until a fresh List.
    ConfirmingRemoval(Vec<oneshot::Sender<()>>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Work,
    Link,
    Docker,
}

#[derive(Default)]
struct Links {
    quit_names: Vec<String>,
    stopped: HashSet<EnvironmentId>,
    workspaces: HashMap<EnvironmentId, Workspace>,
    busy: HashMap<EnvironmentId, Maintenance>,
    checking: HashMap<EnvironmentId, Check>,
    /// Those of the last registry that read; None before the first.
    registered: Option<HashSet<EnvironmentId>>,
    /// Until when a replaced guest may still be coming back. Its failed
    /// attempts to connect are not shown before then.
    settling: HashMap<EnvironmentId, Instant>,
    /// Ignore an inspection overtaken by maintenance or a newer snapshot.
    changes: u64,
}

static LINKS: LazyLock<Mutex<Links>> = LazyLock::new(Default::default);
static INBOX: OnceLock<Mailbox> = OnceLock::new();
static NATIVE_OUTPUTS: OnceLock<Arc<Outputs>> = OnceLock::new();
static DISCOVER: OnceLock<std::sync::mpsc::SyncSender<()>> = OnceLock::new();
static NEXT: AtomicU64 = AtomicU64::new(1);
pub(super) static WRITES: Mutex<()> = Mutex::new(());

fn links() -> std::sync::MutexGuard<'static, Links> {
    let _activity = tonarius_window::diagnostics::doing(tonarius_window::diagnostics::Activity::LinkLock);
    let _time = crate::diagnostics::time("lock-wait", "environment-links");
    LINKS.lock().unwrap_or_else(|e| e.into_inner())
}

fn expected_shutdown(all: &Links, id: &EnvironmentId) -> bool {
    matches!(all.busy.get(id), Some(Maintenance::Running(Effect::Shutdown)))
}

/// A replacement or a Start hides every state but `up` while it runs. After it
/// succeeded only a failed connection is hidden, which is tried again: a core
/// found then that this window may not use (`met`) is news, whether of another
/// build or of this one, which is `down` with the core beside its reason
/// (corelink/guest.rs `unusable`).
fn replacement_quiet(all: &Links, id: &EnvironmentId, state: &str, met: bool) -> bool {
    state != "up"
        && match all.busy.get(id) {
            Some(Maintenance::Running(effect)) if effect.returns() || *effect == Effect::Attaching => true,
            _ if all.checking.contains_key(id) => true,
            _ => state == "down" && !met && all.settling.get(id).is_some_and(|end| Instant::now() < *end),
        }
}

fn publish_guest_state(all: &Links, target: &Target, payload: &Value) -> bool {
    let state = payload["state"].as_str().unwrap_or_default();
    state == "up"
        || !matches!(target, Target::Docker(id) if expected_shutdown(all, id) || replacement_quiet(all, id, state, !payload["core"].is_null()))
}

/// How long after a successful replacement a guest that is not up yet
/// shows as connecting before its real state is told.
const SETTLE: Duration = Duration::from_secs(60);

/// The operation succeeded: its old link is gone, or was before it began,
/// and the new one is not up yet. Say so without an error, and hold back
/// failed attempts until `end`.
fn settle(all: &mut Links, id: &EnvironmentId, effect: Effect, old: Option<&Arc<GuestLink>>, grace: Duration) -> Instant {
    let end = Instant::now() + grace;
    all.settling.insert(id.clone(), end);
    if let Some(w) = all.workspaces.get_mut(id) {
        let broken = match &w.link {
            Some(link) => old.is_some_and(|old| Arc::ptr_eq(link, old)),
            // A stopped environment stays stopped through an Update.
            None => w.offline.state == "down" || effect == Effect::Started && w.offline.state == "stopped",
        };
        if broken {
            // Counted on from the link itself: the window drops a state whose
            // revision is behind the one it shows.
            let revision = w.state().revision + 1;
            w.link = None;
            w.offline = LinkState { state: "starting", revision, ..Default::default() };
        }
    }
    end
}

/// The settling time is over. Returns the state to tell again, if the guest
/// is still not up and no newer replacement took over. With no status from
/// Docker there is no new link either, and connecting is no longer true.
fn expire_settling(all: &mut Links, id: &EnvironmentId, end: Instant) -> Option<LinkState> {
    if all.settling.get(id) != Some(&end) {
        return None;
    }
    all.settling.remove(id);
    let w = all.workspaces.get_mut(id)?;
    if w.link.is_none() && w.offline.state == "starting" {
        w.disconnect("down", "The environment has not come back yet. Tonarius keeps checking.");
    }
    Some(w.state()).filter(|state| state.state != "up")
}

fn settle_later(id: EnvironmentId, end: Instant) {
    std::thread::spawn(move || {
        std::thread::sleep(end.saturating_duration_since(Instant::now()));
        let mut all = links();
        if expire_settling(&mut all, &id, end).is_some() {
            if let (Some(inbox), Some(w)) = (INBOX.get(), all.workspaces.get(&id)) {
                inbox.local(Target::Docker(id.clone()), event::CORE_STATE, json!(shown_state(&all, &id, w.state())));
            }
        }
    });
}

/// What a window that asks may be told: a hidden state shows as connecting.
fn shown_state(all: &Links, id: &EnvironmentId, state: LinkState) -> LinkState {
    if replacement_quiet(all, id, state.state, state.core.is_some()) {
        LinkState { state: "starting", revision: state.revision, ..Default::default() }
    } else {
        state
    }
}

fn announce_check(inbox: &Mailbox, id: &EnvironmentId, w: &Workspace) {
    let state = LinkState { state: "starting", revision: w.state().revision, ..Default::default() };
    inbox.local(Target::Docker(id.clone()), event::CORE_STATE, json!(state));
}

#[test]
fn an_environments_container_goes_by_its_names_and_its_id() {
    let id = "0123456789abcdef".repeat(4);
    let container = Container::of(&json!({ "name": "shop", "containerName": "tonarius-env-1", "containerId": id }));
    for own in ["shop", "tonarius-env-1", &id[..12], &id[..20], &id] {
        assert!(container.is(own), "{own}");
    }
    for other in ["", "sho", "tonarius-shop", "parser", &id[..11], &id[1..13], &format!("{id}0"), "0123456789AB"] {
        assert!(!container.is(other), "{other}");
    }
    // Before the registry's first word, and with no container made yet.
    for none in [Container::default(), Container::of(&json!({ "name": "shop", "containerId": null }))] {
        assert!(!none.is("") && !none.is(&id));
    }
}

#[test]
fn expected_shutdown_mutes_only_its_target_until_the_outcome() {
    let id = EnvironmentId::try_from("a".repeat(32)).unwrap();
    let target = Target::Docker(id.clone());
    let other = Target::Docker(EnvironmentId::try_from("b".repeat(32)).unwrap());
    let down = json!({"state":"down","error":"Unable to verify guest control"});
    for (action, muted) in [(Action::Stop, true), (Action::Remove, true), (Action::Start, true), (Action::Forget, false)] {
        let mut all = Links::default();
        assert!(publish_guest_state(&all, &target, &down));
        all.busy.insert(id.clone(), Maintenance::Running(Effect::of(action)));
        assert_eq!(publish_guest_state(&all, &target, &down), !muted);
        assert!(publish_guest_state(&all, &other, &down));
        assert!(publish_guest_state(&all, &target, &json!({"state":"up"})));
        all.busy.remove(&id);
        assert!(publish_guest_state(&all, &target, &down));
    }
}

#[test]
fn a_replacement_hides_the_link_breaking_and_shows_trouble_once_the_grace_is_over() {
    let (inbox, _rx) = tonarius_window::mailbox();
    let id = EnvironmentId::try_from("e".repeat(32)).unwrap();
    let other_id = EnvironmentId::try_from("f".repeat(32)).unwrap();
    let (target, other) = (Target::Docker(id.clone()), Target::Docker(other_id.clone()));
    let state = |state: &str| json!({"state":state,"error":"Unable to verify guest control"});
    let mut all = Links::default();
    let old = GuestLink::new(id.clone());
    let mut w = workspace(&id, &inbox, "work".into(), 1);
    w.link = Some(old.clone());
    all.workspaces.insert(id.clone(), w);
    // While it runs, nothing but up is shown, for its environment only.
    all.busy.insert(id.clone(), Maintenance::Running(Effect::Replaced));
    for hidden in ["down", "mismatch", "starting"] {
        assert!(!publish_guest_state(&all, &target, &state(hidden)), "{hidden}");
        assert!(publish_guest_state(&all, &other, &state(hidden)), "{hidden}");
    }
    assert!(publish_guest_state(&all, &target, &state("up")));
    let asked = |all: &Links| shown_state(all, &id, all.workspaces[&id].state());
    all.workspaces.get_mut(&id).unwrap().link = None;
    all.workspaces.get_mut(&id).unwrap().offline =
        LinkState { state: "down", error: Some("lost".into()), revision: 7, ..Default::default() };
    assert_eq!((asked(&all).state, asked(&all).error, asked(&all).revision), ("starting", None, 7));
    all.workspaces.get_mut(&id).unwrap().link = Some(old.clone());
    // After a success it shows as connecting, without an error.
    all.busy.remove(&id);
    let end = settle(&mut all, &id, Effect::Replaced, Some(&old), Duration::from_secs(60));
    let connecting = all.workspaces[&id].state();
    assert_eq!((connecting.state, connecting.error), ("starting", None));
    assert!(all.workspaces[&id].link.is_none());
    assert!(!publish_guest_state(&all, &target, &state("down")));
    assert!(publish_guest_state(&all, &other, &state("down")));
    // Only failed attempts are hidden: a mismatch found now is news, and so
    // is a core of this build that refused, which is not tried again.
    assert!(publish_guest_state(&all, &target, &state("mismatch")));
    let core: crate::ipc::Welcome = serde_json::from_value(json!({
        "pid": 1, "version": env!("CARGO_PKG_VERSION"), "build": "b", "fingerprint": env!("TONARIUS_CORE_FP"),
        "started": 0, "sessions": 1, "refused": "no"
    }))
    .unwrap();
    let refused = corelink::unusable(core);
    assert_eq!(refused.state, "down");
    assert!(publish_guest_state(&all, &target, &json!(refused)));
    let shown = shown_state(&all, &id, refused.clone());
    assert_eq!((shown.state, shown.error), ("down", refused.error.clone()));
    all.busy.insert(id.clone(), Maintenance::Running(Effect::Replaced));
    assert!(!publish_guest_state(&all, &target, &json!(refused)), "not while the replacement runs");
    all.busy.remove(&id);
    assert!(publish_guest_state(&all, &target, &state("up")));
    // Once the time is over, the real state is told again, unless it is up.
    all.workspaces.get_mut(&id).unwrap().offline =
        LinkState { state: "down", error: Some("lost".into()), revision: 9, ..Default::default() };
    assert!(expire_settling(&mut all, &id, end + Duration::from_secs(1)).is_none(), "another replacement owns the entry");
    let told = expire_settling(&mut all, &id, end).unwrap();
    assert_eq!((told.state, told.error.as_deref()), ("down", Some("lost")));
    assert!(publish_guest_state(&all, &target, &state("down")));
    // Docker says nothing of the guest all that time, so no new link starts.
    let end = settle(&mut all, &id, Effect::Replaced, None, Duration::ZERO);
    assert_eq!((all.workspaces[&id].state().state, all.workspaces[&id].state().revision), ("starting", 10));
    let told = expire_settling(&mut all, &id, end).unwrap();
    assert_eq!((told.state, told.error.is_some(), told.revision), ("down", true, 11));
    let end = settle(&mut all, &id, Effect::Replaced, None, Duration::ZERO);
    all.workspaces.get_mut(&id).unwrap().offline = LinkState { state: "up", ..Default::default() };
    assert!(expire_settling(&mut all, &id, end).is_none());
}

#[test]
fn a_guest_coming_back_says_connecting_over_whatever_the_window_showed() {
    let native_link = corelink::test_link::TestLink::new();
    let (inbox, _rx) = tonarius_window::mailbox();
    // The link had reconnected before, so its revision is far ahead.
    let id = || EnvironmentId::try_from(crate::secret::random_hex(16)).unwrap();
    let linked = |id: &EnvironmentId| {
        let attachment = corelink::Attachment { generation: 0, incarnation: "a".repeat(32), container: String::new() };
        GuestLink::for_attachment(id.clone(), attachment, 9, false)
    };
    let needs_recovery =
        LinkState { state: "down", error: Some("It needs attention. See Environments.".into()), revision: 4, ..Default::default() };
    let stopped = || LinkState { state: "stopped", error: Some("Start the environment.".into()), revision: 4, ..Default::default() };
    for (effect, link, offline, expected) in [
        (Effect::Replaced, true, LinkState::default(), ("starting", 10)),
        (Effect::Replaced, false, needs_recovery, ("starting", 5)),
        (Effect::Replaced, false, stopped(), ("stopped", 4)),
        (Effect::of(Action::Start), false, stopped(), ("starting", 5)),
    ] {
        native_link.connect(None);
        let revision = native().revision.unwrap();
        let id = id();
        let mut w = workspace(&id, &inbox, "work".into(), 1);
        w.link = link.then(|| linked(&id));
        w.offline = offline;
        links().workspaces.insert(id.clone(), w);
        // The listing after it is refused at once by a core of another
        // release; the state is told before.
        let _ = maintain(revision, revision, id.clone(), false, effect, || Ok(Value::Null));
        let mut all = links();
        let now = all.workspaces.remove(&id).unwrap().state();
        assert_eq!((now.state, now.revision), expected);
        assert!(expected.0 == "stopped" || now.error.is_none());
        assert!(all.settling.remove(&id).is_some());
    }
}

#[test]
fn a_replacement_that_ends_before_its_grace_is_over_shows_the_real_state_again() {
    let id = EnvironmentId::try_from("a".repeat(32)).unwrap();
    let target = Target::Docker(id.clone());
    let down = json!({"state":"down","error":"Unable to verify guest control"});
    let mut all = Links::default();
    let end = settle(&mut all, &id, Effect::Replaced, None, Duration::from_secs(60));
    assert!(!publish_guest_state(&all, &target, &down));
    // A second replacement starts over; an operation that fails settles nothing.
    all.settling.remove(&id);
    assert!(publish_guest_state(&all, &target, &down));
    assert!(expire_settling(&mut all, &id, end).is_none());
    let link = corelink::test_link::TestLink::new();
    link.connect(None);
    let revision = native().revision.unwrap();
    let result = maintain(revision, revision, id.clone(), false, Effect::Replaced, || {
        assert!(!publish_guest_state(&links(), &target, &down));
        Err("refused".into())
    });
    assert_eq!(result.unwrap_err(), "refused");
    assert!(publish_guest_state(&links(), &target, &down));
    assert!(!links().settling.contains_key(&id));
}

fn wake() {
    if let Some(tx) = DISCOVER.get() {
        let _ = tx.try_send(());
    }
}

pub(super) fn set_mailbox(mailbox: Mailbox) {
    let _ = INBOX.set(mailbox.clone());
    if !enabled() {
        return;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let _ = DISCOVER.set(tx);
    std::thread::spawn(move || {
        while !super::QUITTING.load(Ordering::Acquire) {
            let authority = native();
            if authority.incarnation.is_some() {
                discover(&mailbox, &authority);
            }
            let _ = rx.recv_timeout(Duration::from_secs(10));
        }
    });
}

fn discover(inbox: &Mailbox, authority: &Binding) {
    let mut changes = links().changes;
    let request = |status, only| {
        corelink::for_native_attachment(Some(authority.revision), || {
            coordinate(Operation::List { status, updates: false, refresh: None, only })
        })
    };
    let Ok(mut snapshot) = request(false, None) else { return };
    let Some(rows) = snapshot["environments"].as_array_mut() else { return };
    let ids = rows
        .iter_mut()
        .filter_map(|row| {
            let id = serde_json::from_value::<EnvironmentId>(row["id"].clone()).ok()?;
            row["status"] = "Checking".into();
            Some(id)
        })
        .collect::<Vec<_>>();
    if !reconcile(inbox, authority, changes, &snapshot) || ids.is_empty() {
        return;
    }
    changes += 1;
    // Keep unchecked rows in the catalog while delivering each ready
    // receipt. A confirmation never relies on another target's Docker call.
    read_statuses(
        ids,
        |id| request(true, Some(id)),
        |id, reply| {
            if let Some(row) = snapshot["environments"].as_array_mut().and_then(|rows| rows.iter_mut().find(|row| row["id"] == id.as_str()))
            {
                apply_status_receipt(row, &reply);
            }
            if let (Some(pending), Some(current)) = (snapshot["pendingMaintenance"].as_array_mut(), reply["pendingMaintenance"].as_array())
            {
                pending.retain(|entry| entry != id.as_str());
                pending.extend(current.iter().filter(|entry| *entry == id.as_str()).cloned());
            }
            if reconcile(inbox, authority, changes, &snapshot) {
                changes += 1;
            }
            if let Some(row) = snapshot["environments"].as_array_mut().and_then(|rows| rows.iter_mut().find(|row| row["id"] == id.as_str()))
            {
                row["status"] = "Checking".into();
            }
        },
    );
}

fn apply_status_receipt(row: &mut Value, reply: &Value) {
    if !matches!(reply.get("registryError"), Some(Value::Null)) {
        row["status"] = "Status unavailable".into();
    } else if let Some(checked) = reply["environments"].as_array().and_then(|rows| rows.first()) {
        *row = checked.clone();
    }
}

fn read_statuses(
    ids: Vec<EnvironmentId>,
    read: impl Fn(EnvironmentId) -> Result<Value, String> + Sync,
    mut completed: impl FnMut(EnvironmentId, Value),
) {
    std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::channel();
        for id in ids {
            let (send, read) = (send.clone(), &read);
            scope.spawn(move || {
                let result = read(id.clone());
                let _ = send.send((id, result));
            });
        }
        drop(send);
        for (id, result) in receive {
            completed(id, result.unwrap_or_else(|why| json!({"registryError":why})));
        }
    });
}

#[test]
fn a_fast_status_is_delivered_while_another_target_waits() {
    let slow = EnvironmentId::try_from("a".repeat(32)).unwrap();
    let fast = EnvironmentId::try_from("b".repeat(32)).unwrap();
    let (release, wait) = std::sync::mpsc::channel();
    let wait = Mutex::new(wait);
    let mut order = Vec::new();
    read_statuses(
        vec![slow.clone(), fast.clone()],
        |id| {
            if id == slow {
                wait.lock().unwrap().recv_timeout(Duration::from_secs(3)).map_err(|why| why.to_string())?;
            }
            Ok(json!("Running"))
        },
        |id, reply| {
            assert_eq!(reply, "Running");
            if id == fast {
                release.send(()).unwrap();
            }
            order.push(id);
        },
    );
    assert_eq!(order, [fast, slow]);
}

fn native() -> Binding {
    corelink::native_binding()
}

pub(super) fn attached(binding: &Binding) -> bool {
    match &binding.target {
        Target::ThisPc => binding.generation == 0,
        Target::Docker(id) => links().workspaces.get(id).is_some_and(|w| w.serial == binding.generation),
    }
}

/// An environment as a question page tells of it.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Seen {
    /// Nothing where the registry has none.
    pub name: String,
    /// Its core answers.
    pub up: bool,
    /// It was removed, and not only not heard of yet.
    pub gone: bool,
}

pub(super) fn seen(id: &str) -> Seen {
    seen_in(&links(), id)
}

fn seen_in(all: &Links, id: &str) -> Seen {
    let Ok(id) = EnvironmentId::try_from(id.to_owned()) else { return Seen::default() };
    match all.workspaces.get(&id) {
        Some(workspace) => Seen {
            name: workspace.container.names[0].clone(),
            up: workspace.link.as_ref().is_some_and(|link| link.state().state == "up"),
            gone: false,
        },
        None => {
            let gone = !all.busy.contains_key(&id) && all.registered.as_ref().is_some_and(|ids| !ids.contains(&id));
            Seen { gone, ..Seen::default() }
        }
    }
}

#[test]
fn an_environment_is_gone_once_a_registry_without_it_has_read() {
    let id = EnvironmentId::try_from("a".repeat(32)).unwrap();
    let other = EnvironmentId::try_from("b".repeat(32)).unwrap();
    let mut all = Links::default();
    assert!(!seen_in(&all, id.as_str()).gone, "nothing was read yet");
    all.registered = Some([id.clone(), other.clone()].into());
    assert!(!seen_in(&all, id.as_str()).gone, "it has no workspace yet");
    all.registered = Some([other].into());
    all.busy.insert(id.clone(), Maintenance::ConfirmingRemoval(Vec::new()));
    assert!(!seen_in(&all, id.as_str()).gone, "its removal is not sure");
    all.busy.clear();
    assert!(seen_in(&all, id.as_str()).gone);
    assert_eq!(seen_in(&all, "no id"), Seen::default());
}

/// The link of the environment, with what stands for it now.
fn standing(id: &str) -> Option<(Arc<GuestLink>, Binding)> {
    let all = links();
    let (_, workspace) = all.workspaces.iter().find(|(known, _)| known.as_str() == id)?;
    let link = workspace.link.clone()?;
    let binding = link.binding(workspace.serial);
    Some((link, binding))
}

pub(super) fn binding(id: &str) -> Option<Binding> {
    standing(id).map(|(_, binding)| binding)
}

pub(super) fn question_link_current(id: &EnvironmentId, origin: &Binding, link: &Arc<GuestLink>) -> bool {
    standing(id.as_str()).is_some_and(|(active, binding)| Arc::ptr_eq(&active, link) && binding == *origin && binding.incarnation.is_some())
}

/// Asks the environment's core a command for the window's process itself.
pub(super) fn request(id: &str, cmd: String, args: Value, within: Duration) -> Result<Value, String> {
    let (link, binding) = standing(id).ok_or(tonarius_window::identity::GUEST_NOT_CONNECTED)?;
    link.request(&binding, cmd, args, Some(within))
}

/// Whether `name` is the environment's own container, by a name or its id.
pub(super) fn is_container(id: &str, serial: u64, name: &str) -> bool {
    let Ok(id) = EnvironmentId::try_from(id.to_owned()) else { return false };
    links().workspaces.get(&id).is_some_and(|w| w.serial == serial && w.container.is(name))
}

pub(super) fn notification_click(inbox: &Mailbox, click: tonarius_window::desktop::ToastClick) {
    // A click navigates to a catalog. Display still requires the live binding.
    click.open_chat(inbox, notification_registered);
}

fn notification_registered(origin: &Binding) -> bool {
    match &origin.target {
        Target::ThisPc => true,
        Target::Docker(id) => links().workspaces.contains_key(id),
    }
}

pub(super) fn notification_current(origin: &Binding) -> bool {
    match origin.target {
        Target::ThisPc => native() == *origin,
        Target::Docker(_) => reader(&origin.target, origin.generation).is_ok_and(|link| link.binding(origin.generation) == *origin),
    }
}

pub(super) fn enabled() -> bool {
    image::environments_enabled()
}

/// Leave room only for preceding targets with a workspace. Starting a
/// previously stopped target can insert it between two live ones.
fn position(rows: &[Value], links: &Links, id: &EnvironmentId) -> usize {
    1 + rows
        .iter()
        .take_while(|row| row["id"] != id.as_str())
        .filter_map(|row| serde_json::from_value::<EnvironmentId>(row["id"].clone()).ok())
        .filter(|key| links.workspaces.contains_key(key))
        .count()
}

fn workspace(id: &EnvironmentId, inbox: &Mailbox, name: String, position: usize) -> Workspace {
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let outputs = Arc::new(Outputs::new(inbox, Target::Docker(id.clone())));
    let target = Target::Docker(id.clone());
    let guest = super::target::Guest {
        id: Arc::from(id.as_str()),
        generation: serial,
        outputs: outputs.clone(),
        binding: Arc::new(move || {
            reader(&target, serial)
                .map_or_else(|_| Binding { target: target.clone(), generation: serial, ..Default::default() }, |link| link.binding(serial))
        }),
        request: Arc::new(move |origin, cmd, args, wait| reader(&origin.target, serial)?.request(origin, cmd, args, wait)),
        send: Arc::new(move |origin, cmd, args| reader(&origin.target, serial)?.send(origin, cmd, args)),
    };
    inbox.attachment(position, name, Arc::new(NativeHost { guest: Some(guest) }));
    Workspace {
        serial,
        outputs,
        link: None,
        offline: LinkState { state: "starting", ..Default::default() },
        was_connected: false,
        container: Container::default(),
    }
}

fn reader(target: &Target, serial: u64) -> Result<Arc<GuestLink>, String> {
    let Target::Docker(id) = target else { return Err("Expected a guest attachment.".into()) };
    links()
        .workspaces
        .get(id)
        .filter(|w| w.serial == serial)
        .and_then(|w| w.link.clone())
        .ok_or_else(|| "The environment is unavailable.".into())
}

fn announce(inbox: &Mailbox, id: &EnvironmentId, w: &Workspace) {
    inbox.local(Target::Docker(id.clone()), event::CORE_STATE, json!(w.state()));
}

fn connect(inbox: &Mailbox, id: &EnvironmentId, w: &mut Workspace, attachment: corelink::Attachment, prepare: bool) {
    let link = GuestLink::for_attachment(id.clone(), attachment, w.state().revision + 1, prepare);
    w.was_connected = false;
    w.link = Some(link.clone());
    announce(inbox, id, w);
    let outputs = w.outputs.clone();
    let serial = w.serial;
    let inbox = inbox.clone();
    let read = link.clone();
    link.start(
        serial,
        inbox.clone(),
        Arc::new(move |revision, name, payload, bytes| {
            let origin = read.binding(serial);
            if !read.is_current(revision) {
                return false;
            }
            if name == event::PTY_OUTPUT {
                outputs.feed_at(&payload, &origin);
                return true;
            }
            if name == tonarius_window::question_pages::wire::guest::EVENT {
                super::question_pages::guest_offer(read.clone(), origin, payload);
                return true;
            }
            if name == event::CORE_STATE {
                let mut all = links();
                let Target::Docker(id) = &origin.target else { return false };
                let idle = !all.busy.contains_key(id);
                let Some(w) =
                    all.workspaces.get_mut(id).filter(|w| w.serial == serial && w.link.as_ref().is_some_and(|l| Arc::ptr_eq(l, &read)))
                else {
                    return false;
                };
                match payload["state"].as_str() {
                    Some("up") => {
                        w.was_connected = true;
                        all.settling.remove(id);
                    }
                    Some("down") if std::mem::take(&mut w.was_connected) && idle => {
                        // A relay loss can be the first sign that Docker is
                        // shutting down. Ask Docker before reporting a failure.
                        all.checking.insert(id.clone(), Check::Link);
                        all.changes += 1;
                        if let Some(w) = all.workspaces.get(id) {
                            announce_check(&inbox, id, w);
                        }
                        wake();
                    }
                    _ => {}
                }
                if !publish_guest_state(&all, &origin.target, &payload) {
                    return true;
                }
                return inbox.local(origin.target, name, payload);
            }
            let link = read.clone();
            inbox.scoped_event(origin, name, payload, bytes, move || link.is_current(revision))
        }),
    );
}

pub(super) fn pending_removal(binding: &Binding) -> Option<oneshot::Receiver<()>> {
    let Target::Docker(id) = &binding.target else { return None };
    let mut all = links();
    let Maintenance::ConfirmingRemoval(waiters) = all.busy.get_mut(id)? else { return None };
    let (tx, rx) = oneshot::channel();
    waiters.push(tx);
    Some(rx)
}

fn reconcile(inbox: &Mailbox, authority: &Binding, changes: u64, snapshot: &Value) -> bool {
    if !matches!(snapshot.get("registryError"), Some(Value::Null)) {
        return false;
    }
    let Some(rows) = snapshot["environments"].as_array() else { return false };
    let Ok(pending) = serde_json::from_value::<HashSet<EnvironmentId>>(snapshot["pendingMaintenance"].clone()) else { return false };
    let Ok(ids) = rows.iter().map(|row| serde_json::from_value::<EnvironmentId>(row["id"].clone())).collect::<Result<Vec<_>, _>>() else {
        return false;
    };
    let Some(incarnation) = authority.incarnation.as_ref() else { return false };
    let mut closing = Vec::new();
    let mut all = links();
    if all.changes != changes || native() != *authority || super::QUITTING.load(Ordering::Acquire) {
        return false;
    }
    all.changes += 1;
    all.registered = Some(ids.iter().chain(&pending).cloned().collect());
    all.stopped.retain(|id| ids.contains(id));
    all.checking.retain(|id, _| ids.contains(id));
    for (row, id) in rows.iter().zip(&ids) {
        match row["status"].as_str() {
            Some("Stopped" | "Archived") => {
                all.stopped.insert(id.clone());
            }
            Some(
                "Checking"
                | "Inspection in progress"
                | "Restarting"
                | "Engine unavailable"
                | "Waiting for Docker Desktop"
                | "Guest starting"
                | "Status unavailable",
            ) => {}
            _ => {
                all.stopped.remove(id);
            }
        }
    }
    all.quit_names = rows
        .iter()
        .zip(&ids)
        .filter(|(_, id)| !all.stopped.contains(id))
        .filter_map(|(row, _)| row["name"].as_str().map(String::from))
        .collect();
    // A snapshot taken during maintenance cannot confirm either outcome.
    // Once settled, only a surviving registration can reuse its writer.
    all.busy.retain(|id, state| {
        if pending.contains(id)
            || rows.iter().any(|row| row["id"] == id.as_str() && matches!(row["status"].as_str(), Some("Checking" | "Status unavailable")))
        {
            return true;
        }
        if let Maintenance::ConfirmingRemoval(waiters) = state {
            if ids.contains(id) {
                for tx in waiters.drain(..) {
                    let _ = tx.send(());
                }
            }
            return false;
        }
        true
    });
    let missing: Vec<_> =
        all.workspaces.keys().filter(|id| !ids.contains(id) && !all.busy.contains_key(*id) && !pending.contains(*id)).cloned().collect();
    for id in &missing {
        if let Some(w) = all.workspaces.remove(id) {
            closing.extend(w.link);
            inbox.removed(Target::Docker(id.clone()));
        }
    }
    if all.busy.is_empty() && pending.is_empty() {
        inbox.registry(ids.clone());
    }
    let mut next = 1;
    for (row, id) in rows.iter().zip(ids) {
        if all.busy.contains_key(&id) {
            next += usize::from(all.workspaces.contains_key(&id));
            continue;
        }
        let status = row["status"].as_str().unwrap_or_default();
        if status == "Status unavailable" {
            // A failed registry or grants read says nothing about a live relay.
            next += usize::from(all.workspaces.contains_key(&id));
            continue;
        }
        let progress = if pending.contains(&id) {
            Some(Check::Work)
        } else if matches!(status, "Waiting for Docker Desktop" | "Guest starting") {
            Some(Check::Docker)
        } else {
            None
        };
        if let Some(progress) = progress {
            if all.checking.insert(id.clone(), progress) != Some(progress) {
                let w = all
                    .workspaces
                    .entry(id.clone())
                    .or_insert_with(|| workspace(&id, inbox, row["name"].as_str().unwrap_or_default().into(), next));
                if w.state().state != "up" || progress == Check::Work {
                    announce_check(inbox, &id, w);
                }
            }
            next += 1;
            continue;
        }
        if matches!(status, "Checking" | "Inspection in progress") {
            all.workspaces
                .entry(id.clone())
                .or_insert_with(|| workspace(&id, inbox, row["name"].as_str().unwrap_or_default().into(), next));
            next += 1;
            continue;
        }
        let usable = row["recovery"].is_null() && row["provisioning"].is_null() && row["removing"] != true && row["recreate"] != true;
        let running = status == "Running" && usable;
        let was_checking = all.checking.remove(&id);
        if running && was_checking == Some(Check::Docker) {
            let end = Instant::now() + SETTLE;
            all.settling.insert(id.clone(), end);
            settle_later(id.clone(), end);
        }
        if !running {
            all.settling.remove(&id);
        }
        // Even a stopped registration may have saved places. Its local
        // catalog can load without opening a guest connection.
        let w = all
            .workspaces
            .entry(id.clone())
            .or_insert_with(|| workspace(&id, inbox, row["name"].as_str().unwrap_or_default().into(), next));
        next += 1;
        w.container = Container::of(row);
        let receipt = row["containerId"].as_str().zip(row["generation"].as_u64());
        let Some((container, generation)) = receipt.filter(|_| running) else {
            let (state, reason) = match status {
                "Stopped" if usable => ("stopped", "Start the environment in the sidebar or Environments."),
                "Different Docker engine" => ("down", "It is in another Docker engine. See Environments."),
                "Needs recovery" => ("down", "It needs attention. See Environments."),
                "Engine unavailable" | "Restarting" => {
                    ("down", row["statusDetail"].as_str().unwrap_or("Docker status could not be verified. Check Docker Desktop and retry."))
                }
                _ if !usable => ("down", "Tonarius cannot connect to it as it is. See Environments."),
                _ if receipt.is_none() => ("down", "The environment has no current container receipt."),
                _ => ("down", "The environment is unavailable."),
            };
            if was_checking.is_some() || w.link.is_some() || w.offline.state != state || w.offline.error.as_deref() != Some(reason) {
                closing.extend(w.disconnect(state, reason));
                announce(inbox, &id, w);
            }
            continue;
        };
        if let Some(link) = w.link.as_ref().filter(|l| l.container() == container) {
            let old = link.binding(w.serial);
            let stamp = (incarnation.clone(), generation);
            let changed = old.coordinator.as_ref() != Some(&stamp);
            if changed {
                link.reconcile(stamp);
            }
            if changed || was_checking.is_some() {
                let state = w.state();
                let visible = shown_state(&all, &id, state);
                inbox.local(Target::Docker(id.clone()), event::CORE_STATE, json!(visible));
            }
            continue;
        }
        if running {
            // A restarted window uses the core's remaining grace. A first
            // attachment likewise starts neutral until its relay has a chance.
            let grace = row["settlingMs"].as_u64().map_or(SETTLE, Duration::from_millis);
            if !all.settling.contains_key(&id) {
                let end = Instant::now() + grace;
                all.settling.insert(id.clone(), end);
                settle_later(id.clone(), end);
            }
            let w = all.workspaces.get_mut(&id).expect("workspace was inserted");
            closing.extend(w.link.take());
            connect(
                inbox,
                &id,
                w,
                corelink::Attachment { generation, incarnation: incarnation.clone(), container: container.into() },
                false,
            );
        }
    }
    drop(all);
    // Writes take WRITES before LINKS. The serial is already invalid.
    for id in missing {
        retire_workspace(&id);
    }
    for link in closing {
        link.close();
    }
    true
}

type Command = fn(u64, Value) -> Result<Value, String>;
type NamedCommand = (&'static str, Command);

pub(super) const COMMANDS: &[NamedCommand] = &[
    ("library_inbox", |_, args| {
        if let Some(index) = args["page"].as_u64() {
            coordinate(Operation::LibraryPage {
                id: args["id"].as_str().ok_or("Missing Library item")?.into(),
                view: args["view"].as_str().ok_or("Missing Library view")?.into(),
                index: index.try_into().map_err(|_| "Invalid page")?,
            })
        } else {
            coordinate(Operation::LibraryInbox)
        }
    }),
    ("library_review", |_, args| {
        let invalid = "Invalid Library decision.";
        coordinate(Operation::LibraryReview {
            id: args["id"].as_str().ok_or(invalid)?.into(),
            view: args["view"].as_str().ok_or(invalid)?.into(),
            accept: args["accept"].as_bool().ok_or(invalid)?,
        })
    }),
    ("library_reading", |_, args| {
        let id = args["id"].as_str().ok_or("Missing Library item")?.into();
        coordinate(Operation::LibraryReading { id })
    }),
    ("library_pending", |_, _| coordinate(Operation::LibraryPending)),
    ("library_batch", |_, args| {
        let invalid = "Invalid Library batch.";
        if args.get("from").is_some() {
            return coordinate(Operation::LibraryBatchFiles {
                id: args["id"].as_str().ok_or(invalid)?.into(),
                view: args["view"].as_str().ok_or(invalid)?.into(),
                from: args["from"].as_u64().and_then(|n| n.try_into().ok()).ok_or(invalid)?,
            });
        }
        if args.get("token").is_none() {
            return coordinate(Operation::LibraryBatch);
        }
        let ids = args["ids"].as_array().ok_or(invalid)?;
        if ids.is_empty() || ids.len() > 4096 {
            return Err(invalid.into());
        }
        coordinate(Operation::LibraryAcceptAll {
            token: args["token"].as_str().ok_or(invalid)?.into(),
            ids: ids.iter().map(|id| id.as_str().map(str::to_owned).ok_or(invalid)).collect::<Result<_, _>>()?,
        })
    }),
    ("environment_held_answer", |_, args| {
        let answer = serde_json::from_value(args).map_err(|_| "Invalid held request answer.")?;
        coordinate(Operation::HeldAnswer { answer })
    }),
    ("environment_held_reading", |_, args| {
        let reading = serde_json::from_value(args).map_err(|_| "Invalid word on a held request.")?;
        coordinate(Operation::HeldReading { reading })
    }),
    ("environment_open_terminal", open_terminal),
    ("environment_work", |_, args| {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct WorkArgs {
            reported_serial: Option<u64>,
        }
        let args: WorkArgs = serde_json::from_value(args).map_err(|_| "Invalid environment work request.")?;
        coordinate(args.reported_serial.map_or(Operation::Work, |serial| Operation::ReportWork { serial }))
    }),
    ("environment_cancel_create", cancel_create_for),
];

/// Commands whose successful reply is Settings' versioned environment list.
pub(super) const ROW_COMMANDS: &[NamedCommand] = &[
    ("environment_list", |_, args| list(args)),
    ("environment_create", create_for),
    ("environment_host_read", |_, args| {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Edit {
            id: EnvironmentId,
            path: String,
            add: bool,
        }
        let Edit { id, path, add } = serde_json::from_value(args).map_err(|_| "Invalid host-read folder edit.")?;
        coordinate(Operation::HostRead { id, path, add })
    }),
    ("environment_revoke_network", |_, args| {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Revoke {
            id: EnvironmentId,
            network: String,
        }
        let Revoke { id, network } = serde_json::from_value(args).map_err(|_| "Invalid network grant.")?;
        coordinate(Operation::RevokeNetwork { id, network })
    }),
    ("environment_attach", attach_for),
    ("environment_start", |g, args| lifecycle_for(g, args, Action::Start)),
    ("environment_stop", |g, args| lifecycle_for(g, args, Action::Stop)),
    ("environment_remove", |g, args| lifecycle_for(g, args, Action::Remove)),
    ("environment_forget", |g, args| lifecycle_for(g, args, Action::Forget)),
    ("environment_update", update_for),
    ("environment_recover", recover_for),
];

pub(super) fn handles(name: &str) -> bool {
    COMMANDS.iter().chain(ROW_COMMANDS).any(|(command, _)| *command == name)
}

pub(super) fn dispatch(generation: u64, name: &str, args: Value) -> Option<Result<Value, String>> {
    dispatch_with(enabled, generation, name, args)
}

const DISABLED: &str = "Docker environments are unavailable in this build";
/// Library Review's commands: the window's, with or without Docker.
const LIBRARY: [&str; 5] = ["library_inbox", "library_review", "library_reading", "library_pending", "library_batch"];

fn dispatch_with(available: impl FnOnce() -> bool, generation: u64, name: &str, args: Value) -> Option<Result<Value, String>> {
    let lookup = |(command, _): &&NamedCommand| *command == name;
    let row_command = ROW_COMMANDS.iter().find(lookup);
    let &(name, command) = row_command.or_else(|| COMMANDS.iter().find(lookup))?;
    let _time = matches!(
        name,
        "environment_stop"
            | "environment_remove"
            | "environment_update"
            | "environment_open_terminal"
            | "library_inbox"
            | "library_review"
            | "library_batch"
    )
    .then(|| crate::diagnostics::time("background-command", name));
    if !LIBRARY.contains(&name) && !available() {
        return Some(Err(DISABLED.into()));
    }
    Some(command(generation, args).and_then(|mut answer| {
        if row_command.is_some() {
            answer.as_object_mut().ok_or("Invalid environment list.")?.insert("revision".into(), generation.into());
        }
        Ok(answer)
    }))
}

#[test]
fn a_work_acknowledgment_rejects_unexpected_arguments() {
    let response = dispatch_with(|| true, 0, "environment_work", json!({"reportedSerial":1,"id":"another environment"}));
    assert_eq!(response, Some(Err("Invalid environment work request.".into())));
    assert!(crate::corecmd::lane("environment_work").is_none());
}

#[test]
fn environment_grant_command_replies_decode_as_settings_rows() {
    let link = corelink::test_link::TestLink::new();
    link.connect_coordinator();
    let generation = native().revision.unwrap();
    let id = "a".repeat(32);
    let rows = coordinator::fixture_environment_rows();
    let dispatch = |name, args, reply| {
        std::thread::scope(|scope| {
            let call = scope.spawn(move || dispatch_with(|| true, generation, name, args).unwrap());
            link.answer_next(reply);
            call.join().unwrap()
        })
    };
    for (command, args) in [
        ("environment_list", json!({})),
        ("environment_host_read", json!({"id":id,"path":"E:/work","add":true})),
        ("environment_host_read", json!({"id":id,"path":"E:/work","add":false})),
        ("environment_revoke_network", json!({"id":id,"network":"b".repeat(64)})),
    ] {
        let reply = dispatch(command, args, Ok(rows.clone())).unwrap();
        let decoded: tonarius_window::dto::Environments = serde_json::from_value(reply).unwrap();
        assert_eq!(decoded.revision, generation, "{command}");
    }
    let failed = dispatch("environment_host_read", json!({"id":id,"path":"E:/work","add":true}), Err("Folder access was refused.".into()));
    assert_eq!(failed, Err("Folder access was refused.".into()));
    assert_eq!(
        dispatch("environment_held_answer", json!({"environment":id,"id":"b".repeat(32),"allow":false}), Ok(Value::Null),),
        Ok(Value::Null)
    );
    let read = json!({"environment":id,"id":"b".repeat(32)});
    assert_eq!(dispatch("environment_held_reading", read, Ok(json!({"leftMs":1}))), Ok(json!({"leftMs":1})));
}

#[test]
fn refused_removal_preserves_the_reader_and_acknowledged_chat_list() {
    let native_link = corelink::test_link::TestLink::new();
    native_link.connect(None);
    let revision = native().revision.unwrap();
    let (inbox, _rx) = tonarius_window::mailbox();
    let id = EnvironmentId::try_from("d".repeat(32)).unwrap();
    let mut w = workspace(&id, &inbox, "test".into(), 1);
    let reader = GuestLink::new(id.clone());
    w.link = Some(reader.clone());
    let serial = w.serial;
    links().workspaces.insert(id.clone(), w);
    workspace_writer(id.as_str()).seq.record(&super::Save { generation: serial, seq: 7, text: String::new() });
    let target = Target::Docker(id.clone());
    let down = json!({"state":"down","error":"Unable to verify guest control"});
    let result = maintain(revision, revision, id.clone(), true, Effect::Shutdown, || {
        assert!(!publish_guest_state(&links(), &target, &down));
        Err("busy".into())
    });
    assert_eq!(result.unwrap_err(), "busy");
    assert!(publish_guest_state(&links(), &target, &down));
    assert!(Arc::ptr_eq(links().workspaces[&id].link.as_ref().unwrap(), &reader));
    assert_eq!(workspace_call(id.as_str(), serial, "flush_window_state").unwrap().unwrap()["seq"], 7);
    links().workspaces.remove(&id);
    retire_workspace(&id);
    assert!(workspace_save(id.as_str(), serial, json!({"seq":8,"text":""})).is_err());
}

#[test]
fn refused_stop_releases_disconnect_muting() {
    let link = corelink::test_link::TestLink::new();
    link.connect(None);
    let revision = native().revision.unwrap();
    let id = EnvironmentId::try_from("c".repeat(32)).unwrap();
    let target = Target::Docker(id.clone());
    let down = json!({"state":"down"});
    assert!(publish_guest_state(&links(), &target, &down));
    let result = maintain(revision, revision, id, false, Effect::Shutdown, || {
        assert!(!publish_guest_state(&links(), &target, &down));
        Err("busy".into())
    });
    assert_eq!(result.unwrap_err(), "busy");
    assert!(publish_guest_state(&links(), &target, &down));
}

#[test]
fn lost_removal_reply_waits_for_a_fresh_registry_before_thawing_or_retiring() {
    let native_link = corelink::test_link::TestLink::new();
    let (inbox, _rx) = tonarius_window::mailbox();
    for present in [true, false] {
        native_link.connect_coordinator();
        let old = native();
        let revision = old.revision.unwrap();
        let id = EnvironmentId::try_from("9".repeat(32)).unwrap();
        let mut w = workspace(&id, &inbox, "test".into(), 1);
        w.link = Some(GuestLink::new(id.clone()));
        let serial = w.serial;
        let binding = Binding { target: Target::Docker(id.clone()), generation: serial, ..Default::default() };
        links().workspaces.insert(id.clone(), w);
        workspace_writer(id.as_str()).seq.record(&super::Save { generation: serial, seq: 7, text: String::new() });
        let stale = links().changes;
        let result = maintain(revision, revision, id.clone(), true, Effect::Shutdown, || {
            native_link.lose();
            Err("reply lost".into())
        });
        assert!(result.is_err());
        assert!(check_workspace(id.as_str(), serial).is_err());
        let mut confirmed = pending_removal(&binding).unwrap();

        native_link.connect_coordinator();
        let authority = native();
        let changes = links().changes;
        let empty = json!({"registryError":null, "pendingMaintenance":[], "environments":[]});
        let registered = json!({"registryError":null, "pendingMaintenance":[], "environments":[{"id":id,"status":"Stopped"}]});
        reconcile(&inbox, &old, changes, &empty);
        reconcile(&inbox, &authority, stale, &registered);
        reconcile(&inbox, &authority, changes, &json!({"registryError":"retry", "pendingMaintenance":[], "environments":[]}));
        reconcile(&inbox, &authority, changes, &json!({"registryError":null, "pendingMaintenance":[], "environments":[{}]}));
        let mut running = registered.clone();
        running["pendingMaintenance"] = json!([id]);
        reconcile(&inbox, &authority, changes, &running);
        assert!(confirmed.try_recv().unwrap().is_none());
        assert!(attached(&binding));
        assert!(check_workspace(id.as_str(), serial).is_err());

        let changes = links().changes;
        reconcile(&inbox, &authority, changes, if present { &registered } else { &empty });
        // A late answer from the same inspection cannot undo the decision.
        reconcile(&inbox, &authority, changes, if present { &empty } else { &registered });
        assert_eq!(attached(&binding), present);
        assert_eq!(WRITERS.lock().unwrap().as_ref().unwrap().contains_key(id.as_str()), present);
        if present {
            assert_eq!(confirmed.try_recv().unwrap(), Some(()));
            assert_eq!(workspace_call(id.as_str(), serial, "flush_window_state").unwrap().unwrap()["seq"], 7);
            links().workspaces.remove(&id);
            retire_workspace(&id);
        } else {
            assert!(confirmed.try_recv().is_err());
            assert!(workspace_save(id.as_str(), serial, json!({"seq":8,"text":""})).is_err());
        }
    }
}

#[test]
fn a_status_read_error_preserves_the_guest_relay_and_its_state() {
    let native_link = corelink::test_link::TestLink::new();
    native_link.connect_coordinator();
    let (inbox, _rx) = tonarius_window::mailbox();
    let authority = native();
    let id = EnvironmentId::try_from("d".repeat(32)).unwrap();
    let mut guest = workspace(&id, &inbox, "work".into(), 1);
    let relay = GuestLink::new(id.clone());
    guest.link = Some(relay.clone());
    let previous = guest.state();
    links().workspaces.insert(id.clone(), guest);
    for failed in [Ok(json!({"registryError":"registry read failed"})), Err("grants read failed".into())] {
        read_statuses(
            vec![id.clone()],
            |_| failed.clone(),
            |_, reply| {
                let mut row = json!({"id":id,"name":"work","status":"Checking","containerId":"receipt","generation":5});
                apply_status_receipt(&mut row, &reply);
                assert_eq!(row["status"], "Status unavailable");
                let changes = links().changes;
                assert!(reconcile(
                    &inbox,
                    &authority,
                    changes,
                    &json!({"registryError":null,"pendingMaintenance":[],"environments":[row]}),
                ));
            },
        );
        let all = links();
        let guest = &all.workspaces[&id];
        assert!(Arc::ptr_eq(guest.link.as_ref().unwrap(), &relay));
        assert_eq!(guest.state().state, previous.state);
        assert_eq!(guest.state().revision, previous.revision);
    }
    links().workspaces.remove(&id);
}

#[test]
fn docker_startup_stays_neutral_until_the_check_reports_a_result() {
    let native_link = corelink::test_link::TestLink::new();
    native_link.connect_coordinator();
    let (inbox, _rx) = tonarius_window::mailbox();
    let id = EnvironmentId::try_from("d".repeat(32)).unwrap();
    let authority = native();
    let click = Binding { target: Target::Docker(id.clone()), generation: 999, revision: Some(12), ..Default::default() };
    let mut previous = 0;
    for (status, active, state, reason) in [
        ("Checking", false, "starting", ""),
        ("Waiting for Docker Desktop", false, "starting", ""),
        ("Guest starting", false, "starting", ""),
        ("Restarting", false, "down", "completed Docker check"),
        ("Stopped", false, "stopped", "Start"),
        ("Needs recovery", true, "starting", ""),
        ("Needs recovery", false, "down", "needs attention"),
        ("Different Docker engine", false, "down", "another Docker engine"),
        ("Engine unavailable", false, "down", "completed Docker check"),
    ] {
        let changes = links().changes;
        reconcile(
            &inbox,
            &authority,
            changes,
            &json!({"registryError":null,"pendingMaintenance":active.then_some(&id).into_iter().collect::<Vec<_>>(),
            "environments":[{"id":id,"name":"work","containerId":"receipt","generation":5,"status":status,"statusDetail":"completed Docker check"}]}),
        );
        let all = links();
        let current = shown_state(&all, &id, all.workspaces[&id].state());
        assert_eq!(current.state, state);
        if reason.is_empty() {
            assert!(current.error.is_none());
        } else {
            assert!(current.error.unwrap().contains(reason));
        }
        assert!(current.revision >= previous);
        previous = current.revision;
        drop(all);
        assert!(notification_registered(&click));
        assert!(!notification_current(&click));
    }
    links().workspaces.remove(&id);
    links().checking.remove(&id);
    assert!(!notification_registered(&click));
}

#[test]
fn missing_receipts_clear_stale_links_and_show_stopped_or_unavailable() {
    let native_link = corelink::test_link::TestLink::new();
    native_link.connect_coordinator();
    let (inbox, _rx) = tonarius_window::mailbox();
    let id = EnvironmentId::try_from("d".repeat(32)).unwrap();
    let authority = native();
    let mut w = workspace(&id, &inbox, "test".into(), 1);
    w.link = Some(GuestLink::new(id.clone()));
    links().workspaces.insert(id.clone(), w);
    for (status, expected) in [("Stopped", "stopped"), ("Running", "down")] {
        let changes = links().changes;
        reconcile(
            &inbox,
            &authority,
            changes,
            &json!({"registryError":null, "pendingMaintenance":[], "environments":[{"id":id,"status":status}]}),
        );
        let all = links();
        assert!(all.workspaces[&id].link.is_none());
        assert_eq!(all.workspaces[&id].state().state, expected);
    }
    links().workspaces.remove(&id);
}

#[test]
fn refresh_failure_disables_only_the_affected_offer() {
    let mut row = json!({"id":"a","offeredDigest":"digest"});
    refresh_offer(&mut row, Err("check failed".into()));
    assert!(row["offeredDigest"].is_null());
    assert_eq!(row["refreshError"], "check failed");
    assert!(refresh_offer(&mut row, Ok(json!({"updateBusy":true}))));
    assert!(row["refreshError"].is_null());
}

#[test]
fn lifecycle_rejects_stale_requests_and_unexpected_arguments() {
    let id = EnvironmentId::try_from("a".repeat(32)).unwrap();
    let generation = 0;
    for name in ["environment_start", "environment_stop", "environment_remove", "environment_forget"] {
        let mut args = json!({"id":id,"expectedRevision":generation,"fingerprint":"0".repeat(64)});
        args["expectedRevision"] = json!(1);
        assert!(dispatch_with(|| true, 0, name, args.clone()).unwrap().unwrap_err().contains("changed"));
        args["containerId"] = json!("a".repeat(64));
        assert!(dispatch_with(|| true, 0, name, args).unwrap().unwrap_err().contains("Invalid"));
    }
}

#[test]
fn keyless_environment_dispatch_allows_only_library_review() {
    let link = corelink::test_link::TestLink::new();
    link.state(None);
    // Neither malformed arguments nor a stale generation can reach the
    // handlers. Listing would otherwise try the registry or platform probe.
    for (name, _) in COMMANDS.iter().chain(ROW_COMMANDS).filter(|(name, _)| !LIBRARY.contains(name)) {
        assert_eq!(dispatch_with(|| false, u64::MAX, name, Value::Null), Some(Err(DISABLED.into())), "{name}");
    }
    let id = "a".repeat(32);
    let digest = format!("sha256:{}", "b".repeat(64));
    let generation = 0;
    for (name, args) in [
        ("environment_list", json!({"checkUpdates":true})),
        ("environment_create", json!({"name":"work"})),
        ("environment_attach", json!({"id":id,"expectedRevision":generation})),
        ("environment_attach", json!({"id":null,"expectedRevision":generation})),
        (
            "environment_update",
            json!({
                "id":id,"expectedRevision":generation,"expectedContainerId":"c".repeat(64),"expectedDigest":digest,"offeredDigest":digest,
            }),
        ),
        ("environment_recover", json!({"id":id,"expectedRevision":generation,"nonce":"d".repeat(32),"candidateDigest":digest})),
        ("environment_work", json!({})),
        ("environment_cancel_create", json!({"serial":1,"expectedRevision":generation})),
    ] {
        assert_eq!(dispatch_with(|| false, generation, name, args), Some(Err(DISABLED.into())), "{name}");
    }
    for (name, args) in [
        ("library_inbox", json!({})),
        ("library_inbox", json!({"id":"row","view":"shown","page":0})),
        ("library_review", json!({"id":"row","view":"shown","accept":true})),
        ("library_reading", json!({"id":"row"})),
        ("library_pending", json!({})),
        ("library_batch", json!({})),
        ("library_batch", json!({"token":"shown","ids":["row"]})),
        ("library_batch", json!({"id":"row","view":"shown","from":100})),
    ] {
        assert_eq!(dispatch_with(|| false, generation, name, args), Some(Err("the core is not running".into())), "{name}");
    }
    for args in [
        json!({"token":"shown","ids":[]}),
        json!({"token":"shown","ids":[1]}),
        json!({"token":1,"ids":["row"]}),
        json!({"id":"row","from":1}),
    ] {
        assert_eq!(dispatch_with(|| false, generation, "library_batch", args), Some(Err("Invalid Library batch.".into())));
    }
}

/// `environment_list`. The one way the window has the image channel asked:
/// with `checkUpdates`, and where the setting lets nobody be asked unasked
/// (`no_look_unasked`) only with the person's click (`manual`). Its answer
/// says so then (`updatesOff`), and has no offers.
fn list(args: Value) -> Result<Value, String> {
    let mismatches =
        || links().workspaces.iter().filter(|(_, w)| w.state().state == "mismatch").map(|(id, _)| id.clone()).collect::<Vec<_>>();
    list_with(args, mismatches, coordinate)
}

fn list_with(
    args: Value,
    mismatches: impl Fn() -> Vec<EnvironmentId>,
    coordinate: impl Fn(Operation) -> Result<Value, String>,
) -> Result<Value, String> {
    let asked = args["checkUpdates"] == true;
    let off = asked.then(super::desktop::no_look_unasked).flatten();
    let updates = asked && (off.is_none() || args["manual"] == true);
    let only: Option<EnvironmentId> = serde_json::from_value(args["id"].clone()).map_err(|_| "Invalid environment status ID.")?;
    let mut rows = coordinate(Operation::List { status: args["checkStatus"] == true, updates, refresh: None, only })
        .unwrap_or_else(|why| json!({"available":false,"canCreate":false,"registryError":why,"environments":[]}));
    if asked {
        rows["updatesOff"] = json!(off);
    }
    if updates {
        for id in mismatches() {
            let Some(row) = rows["environments"].as_array_mut().and_then(|r| r.iter_mut().find(|row| row["id"] == id.as_str())) else {
                continue;
            };
            // A Refresh check concerns just this row. Never reuse an
            // offer after the registration changed or the check failed.
            let offer = coordinate(Operation::List { status: false, updates: true, refresh: Some(id), only: None });
            if refresh_offer(row, offer) {
                rows["updateBusy"] = true.into();
            }
        }
    }
    Ok(rows)
}

/// With Never, and with a setting that cannot be read, the core is asked for
/// no image: not at a start, a reconnect or for a mismatch, which ask alike,
/// until the person clicks.
#[test]
fn no_image_is_looked_for_unasked_where_the_setting_says_never() {
    use crate::settings::OwnSettings;
    let own = OwnSettings::new("image-updates", None);
    let id = EnvironmentId::try_from("a".repeat(32)).unwrap();
    // Whether each question of the core was for an image too, and the answer.
    let asked = |args: Value, mismatch: bool| {
        let looks = std::cell::RefCell::new(Vec::new());
        let answer = list_with(
            args,
            || mismatch.then(|| id.clone()).into_iter().collect(),
            |operation| {
                let Operation::List { updates, .. } = operation else { panic!("not a list") };
                looks.borrow_mut().push(updates);
                Ok(json!({"environments":[{"id":id.as_str(),"fingerprint":"f","offeredDigest":updates.then_some("new")}]}))
            },
        );
        (looks.into_inner(), answer.unwrap())
    };
    let unasked = json!({"checkUpdates":true,"manual":false});
    for (text, why) in [
        (r#"{"appUpdates":"never"}"#, "says Never"),
        (OwnSettings::CUT, "cannot be read"),
        (r#"{"appUpdates":"weekly"}"#, "cannot be read"),
    ] {
        own.write(text);
        for (args, mismatch) in [(unasked.clone(), false), (unasked.clone(), true), (json!({"checkUpdates":true}), true)] {
            let (looks, answer) = asked(args, mismatch);
            assert_eq!(looks, [false], "{text}");
            assert!(answer["updatesOff"].as_str().is_some_and(|off| off.contains(why)), "{text}: {answer}");
            assert!(answer["environments"][0]["offeredDigest"].is_null(), "{text}");
        }
        let (looks, answer) = asked(json!({"checkUpdates":true,"manual":true}), true);
        assert_eq!(looks, [true, true], "by hand, its own offer for the mismatch included");
        assert!(answer["updatesOff"].is_string() && answer["environments"][0]["offeredDigest"] == "new", "{answer}");
    }
    own.write("{}");
    let (looks, answer) = asked(unasked, true);
    assert_eq!(looks, [true, true]);
    assert!(answer["updatesOff"].is_null(), "{answer}");
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TerminalRequest {
    id: EnvironmentId,
    expected_revision: u64,
    container_id: String,
}

fn open_terminal(generation: u64, args: Value) -> Result<Value, String> {
    let request: TerminalRequest = serde_json::from_value(args).map_err(|why| format!("Invalid terminal request: {why}"))?;
    let admit = || -> Result<(), String> {
        let all = links();
        if generation != request.expected_revision || native().revision != Some(generation) {
            return Err("Tonarius's core changed meanwhile. Try again in Environments.".into());
        }
        if all.busy.contains_key(&request.id) {
            return Err("The environment is under maintenance.".into());
        }
        Ok(())
    };
    admit()?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        crate::environments::driver::Driver::new()?.open_terminal(&request.id, &request.container_id, admit)?;
        Ok(Value::Null)
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = request.container_id;
        Err("Opening an environment terminal requires Windows x64.".into())
    }
}

#[test]
fn terminal_request_refuses_program_overrides_and_stale_coordinators() {
    let id = "a".repeat(32);
    let container = "b".repeat(64);
    let args = json!({"id":id,"expectedRevision":3,"containerId":container});
    let mut override_args = args.clone();
    override_args["program"] = "cmd.exe".into();
    assert!(open_terminal(3, override_args).unwrap_err().contains("unknown field"));
    assert!(open_terminal(4, args).unwrap_err().contains("core changed"));
    assert!(crate::corecmd::lane("environment_open_terminal").is_none());
}

fn refresh_offer(row: &mut Value, offer: Result<Value, String>) -> bool {
    row["offeredDigest"] = Value::Null;
    row["refreshError"] = Value::Null;
    match offer {
        Ok(rows) => {
            if rows["updateBusy"] == true {
                return true;
            }
            if let Some(error) = rows["registryError"].as_str().or_else(|| rows["updateError"].as_str()) {
                row["refreshError"] = error.into();
            } else if let Some(updated) = rows["environments"]
                .as_array()
                .and_then(|r| r.iter().find(|other| other["id"] == row["id"] && other["fingerprint"] == row["fingerprint"]))
            {
                row["offeredDigest"] = updated["offeredDigest"].clone();
            }
        }
        Err(error) => row["refreshError"] = error.into(),
    }
    false
}

fn update_for(generation: u64, args: Value) -> Result<Value, String> {
    let request: maintenance::Request = serde_json::from_value(args).map_err(|e| format!("Invalid environment update: {e}"))?;
    maintain(generation, request.expected_revision, request.id.clone(), false, Effect::Replaced, || {
        coordinate(Operation::Update { request })
    })
}

fn recover_for(generation: u64, args: Value) -> Result<Value, String> {
    let request: maintenance::Recover = serde_json::from_value(args).map_err(|e| format!("Invalid environment recovery: {e}"))?;
    maintain(generation, request.expected_revision, request.id.clone(), false, Effect::Replaced, || {
        coordinate(Operation::Recover { request })
    })
}

fn lifecycle_for(generation: u64, mut args: Value, action: Action) -> Result<Value, String> {
    let effect = Effect::of(action);
    let workspace_error: Option<String> = if effect == Effect::Shutdown {
        serde_json::from_value(args.as_object_mut().and_then(|args| args.remove("workspaceError")).unwrap_or_default())
            .map_err(|_| "Invalid workspace save error.")?
    } else {
        None
    };
    let request: lifecycle::Request = serde_json::from_value(args).map_err(|why| format!("Invalid environment action: {why}"))?;
    let id = request.id.clone();
    coordinator::record_lifecycle(&crate::paths::data_dir(), &id, action, || {
        if let Some(why) = workspace_error {
            return Err(why.chars().take(500).collect());
        }
        maintain(generation, request.expected_revision, id.clone(), matches!(action, Action::Remove | Action::Forget), effect, || {
            coordinate(Operation::Lifecycle { action, request })
        })
    })
}

fn maintain(
    generation: u64,
    expected_revision: u64,
    id: EnvironmentId,
    removing: bool,
    effect: Effect,
    run: impl FnOnce() -> Result<Value, String>,
) -> Result<Value, String> {
    let inbox = INBOX.get();
    let expected_shutdown = effect == Effect::Shutdown;
    let before = {
        let mut all = links();
        if expected_revision != generation || native().revision != Some(generation) {
            return Err("Tonarius's core changed meanwhile. Try again in Environments.".into());
        }
        if all.busy.contains_key(&id) {
            return Err("The environment is under maintenance.".into());
        }
        all.busy.insert(id.clone(), Maintenance::Running(effect));
        all.settling.remove(&id);
        all.changes += 1;
        if effect.returns() || effect == Effect::Attaching {
            if let (Some(inbox), Some(w)) = (inbox, all.workspaces.get(&id)) {
                announce_check(inbox, &id, w);
            }
        }
        all.workspaces.get(&id).and_then(|w| w.link.clone())
    };
    // Freeze writes, but keep the reader and its writer's acknowledgment
    // intact until the coordinator actually accepts the operation.
    let result = if removing { flush_removal(&id).and_then(|()| run()) } else { run() };
    let succeeded = result.as_ref().is_ok_and(|outcome| outcome["work"]["result"]["Err"].is_null());
    let mut settle_end = None;
    if removing && succeeded {
        retire_workspace(&id);
    }
    {
        let mut all = links();
        // A transport failure ends the connection before it fails its
        // pending calls. Only an error on the same live link is a refusal.
        if removing && result.is_err() && native().revision != Some(generation) {
            all.busy.insert(id.clone(), Maintenance::ConfirmingRemoval(Vec::new()));
        } else {
            all.busy.remove(&id);
        }
        all.changes += 1;
        if removing && succeeded {
            all.workspaces.remove(&id);
            if let Some(inbox) = inbox {
                inbox.removed(Target::Docker(id.clone()));
            }
        } else if succeeded && effect.returns() {
            settle_end = Some(settle(&mut all, &id, effect, before.as_ref(), SETTLE));
            if let (Some(inbox), Some(w)) = (inbox, all.workspaces.get(&id)) {
                announce(inbox, &id, w);
            }
        } else if succeeded {
            if let Some(w) = all.workspaces.get_mut(&id) {
                // An explicit Attach already installed the new reader.
                if expected_shutdown || before.as_ref().is_some_and(|old| w.link.as_ref().is_some_and(|link| Arc::ptr_eq(link, old))) {
                    if expected_shutdown {
                        w.disconnect("stopped", "Start the environment in the sidebar or Environments.");
                    } else {
                        w.disconnect("down", "Checking the environment after maintenance.");
                    }
                    if let Some(inbox) = inbox {
                        announce(inbox, &id, w);
                    }
                }
            }
        } else if let (true, Some(inbox), Some(w)) = (effect != Effect::None, inbox, all.workspaces.get(&id)) {
            announce(inbox, &id, w);
        }
    }
    if succeeded {
        if let Some(old) = before {
            old.close();
        }
    }
    if let Some(end) = settle_end {
        settle_later(id.clone(), end);
    }
    wake();
    let outcome = result?;
    let mut rows = list(Value::Null)?;
    if let (true, Some(row)) = (
        expected_shutdown && !removing,
        rows["environments"].as_array_mut().and_then(|rows| rows.iter_mut().find(|r| r["id"] == id.as_str())),
    ) {
        row["status"] = "Stopped".into();
        row["controlError"] = Value::Null;
        row["settingsDelivery"] = Value::Null;
    }
    rows["cleanupNotice"] = outcome["cleanupNotice"].clone();
    rows["work"] = outcome["work"].clone();
    Ok(rows)
}

fn cancel_create_for(generation: u64, args: Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Args {
        serial: u64,
        expected_revision: u64,
    }
    let args: Args = serde_json::from_value(args).map_err(|_| "Invalid environment download cancellation.")?;
    if args.expected_revision != generation || native().revision != Some(generation) {
        return Err("Tonarius's core changed meanwhile. Try again in Environments.".into());
    }
    coordinate(Operation::CancelCreate { serial: args.serial })
}

#[test]
fn create_cancellation_refuses_stale_revisions_and_process_arguments() {
    let args = json!({"expectedRevision":1,"serial":1});
    assert!(cancel_create_for(2, args.clone()).unwrap_err().contains("core changed"));
    let mut invalid = args;
    invalid["pid"] = 42.into();
    assert!(cancel_create_for(1, invalid).unwrap_err().contains("Invalid"));
    assert!(crate::corecmd::lane("environment_cancel_create").is_none());
}

fn create_for(generation: u64, args: Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Args {
        name: EnvironmentName,
    }
    let Args { name } = serde_json::from_value(args).map_err(|e| format!("Invalid environment name: {e}"))?;
    if native().revision != Some(generation) {
        return Err("the core attachment changed".into());
    }
    let result = coordinate(Operation::Create { name });
    wake();
    let result = result?;
    let mut rows = list(Value::Null)?;
    rows["canceledDownload"] = json!(result["canceledDownload"] == true);
    rows["work"] = result["work"].clone();
    Ok(rows)
}

fn attach_for(generation: u64, args: Value) -> Result<Value, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Args {
        id: EnvironmentId,
        expected_revision: u64,
    }
    let Args { id, expected_revision } = serde_json::from_value(args).map_err(|e| format!("Invalid environment attachment: {e}"))?;
    let inbox = INBOX.get().ok_or("The window is closed.")?;
    maintain(generation, expected_revision, id.clone(), false, Effect::Attaching, || {
        let rows = list(Value::Null)?;
        let rows = rows["environments"].as_array().ok_or("Invalid environment registry.")?;
        let name = rows
            .iter()
            .find(|row| row["id"] == id.as_str())
            .and_then(|row| row["name"].as_str())
            .ok_or("This environment is no longer registered.")?;
        let attachment =
            serde_json::from_value(coordinate(Operation::Attach { id: id.clone() })?).map_err(|_| "Invalid environment attachment.")?;
        let mut all = links();
        let position = position(rows, &all, &id);
        let end = Instant::now() + SETTLE;
        all.settling.insert(id.clone(), end);
        settle_later(id.clone(), end);
        let w = all.workspaces.entry(id.clone()).or_insert_with(|| workspace(&id, inbox, name.into(), position));
        connect(inbox, &id, w, attachment, true);
        Ok(Value::Null)
    })
}

pub(super) fn guest_state(generation: u64) -> Result<Value, String> {
    let all = links();
    let (id, w) = all.workspaces.iter().find(|(_, w)| w.serial == generation).ok_or("the core attachment changed")?;
    Ok(json!(shown_state(&all, id, w.state())))
}

pub(super) fn native_outputs() -> Option<Arc<Outputs>> {
    let inbox = INBOX.get()?;
    Some(NATIVE_OUTPUTS.get_or_init(|| Arc::new(Outputs::new(inbox, Target::ThisPc))).clone())
}

pub(crate) fn native_state(revision: u64, payload: Value) {
    if corelink::core_state().revision != revision {
        return;
    }
    #[cfg(test)]
    crate::emit::record_for_test(event::CORE_STATE, payload.clone());
    if let Some(inbox) = INBOX.get() {
        if payload["state"] == "up" {
            wake();
        }
        inbox.native_event((0, revision), event::CORE_STATE, payload, move || corelink::core_state().revision == revision);
    }
}

pub(crate) fn native_reader(serial: u64) -> Option<(Mailbox, Binding)> {
    let origin = native();
    (attached(&origin) && origin.revision == Some(serial)).then_some((INBOX.get()?.clone(), origin))
}

pub(crate) fn native_event(reader: &(Mailbox, Binding), revision: u64, name: &str, payload: Value, bytes: usize) -> bool {
    let (inbox, origin) = reader;
    if native() != *origin || corelink::core_state().revision != revision {
        return true;
    }
    if name == tonarius_window::question_pages::wire::EVENT {
        // For the window's process, which keeps it, and not for its inbox.
        super::question_pages::came(payload);
        return true;
    }
    #[cfg(test)]
    crate::emit::record_for_test(name, payload.clone());
    if name == event::PTY_OUTPUT {
        if let Some(out) = NATIVE_OUTPUTS.get() {
            out.feed_at(&payload, origin);
        }
        return true;
    }
    !event::wants(name) || inbox.scoped_event(origin.clone(), name, payload, bytes, move || corelink::core_state().revision == revision)
}

pub(super) fn quit_names() -> Vec<String> {
    links().quit_names.clone()
}

pub(super) fn close_guests() -> Vec<EnvironmentId> {
    wake();
    let mut up = Vec::new();
    let readers = links()
        .workspaces
        .iter_mut()
        .filter_map(|(id, w)| {
            if w.state().state == "up" {
                up.push(id.clone());
            }
            w.link.take()
        })
        .collect::<Vec<_>>();
    for reader in readers {
        reader.close();
    }
    up
}

pub(super) fn flush_workspaces(within: Duration) -> Result<(), String> {
    let start = Instant::now();
    let mut result = super::state_writer().flush(within);
    let writers = WRITERS.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    for writer in writers.values() {
        result = result.and(writer.writer.flush(within.saturating_sub(start.elapsed())));
    }
    result
}

struct GuestSave {
    writer: Arc<Writer<super::Save>>,
    seq: Arc<super::Written>,
}

pub(super) fn workspace_data(id: &str) -> std::path::PathBuf {
    crate::paths::data_dir().join(state_file::DIR).join(format!("environment-{id}"))
}

static WRITERS: Mutex<Option<HashMap<String, Arc<GuestSave>>>> = Mutex::new(None);

/// Every save the window sent before now is in its writer's hands once this
/// has been had. It is let go before a flush: the window's thread takes WRITES
/// for each save (native.rs `send_on`), and would stand for as long as the
/// drive takes. A save it sends to an environment being removed is refused by
/// `check_workspace`, which goes by `busy`, set before.
fn sent_saves_are_put() {
    drop(WRITES.lock().unwrap_or_else(|e| e.into_inner()));
}

fn flush_removal(id: &EnvironmentId) -> Result<(), String> {
    sent_saves_are_put();
    panels::flush_drafts(panels::PREFS_DRAIN)?;
    let save = WRITERS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|map| map.get(id.as_str()).cloned());
    save.map_or(Ok(()), |save| save.writer.flush(super::QUIT_FLUSH))
}

fn retire_workspace(id: &EnvironmentId) {
    let _writes = WRITES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(save) = WRITERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|map| map.remove(id.as_str())) {
        save.writer.retire();
    }
    panels::retire_drafts(id.as_str());
}

fn check_workspace(id: &str, generation: u64) -> Result<(), String> {
    let all = links();
    if all.workspaces.iter().any(|(key, w)| key.as_str() == id && w.serial == generation)
        && !all.busy.keys().any(|active| active.as_str() == id)
    {
        Ok(())
    } else {
        Err("The environment workspace is unavailable.".into())
    }
}

fn workspace_writer(id: &str) -> Arc<GuestSave> {
    WRITERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .entry(id.to_owned())
        .or_insert_with(|| {
            let data = workspace_data(id);
            let seq = Arc::new(super::Written::new());
            let written = seq.clone();
            Arc::new(GuestSave {
                seq,
                writer: Writer::new_told(
                    "environment chat list",
                    move |save: &super::Save| {
                        if !data.is_dir() {
                            crate::secret::private_dir(&data).map_err(|e| e.to_string())?;
                        }
                        state_file::write(&data, &save.text).map_err(|e| e.to_string())?;
                        written.record(save);
                        Ok(())
                    },
                    Some(tell_saved),
                ),
            })
        })
        .clone()
}

pub(super) fn workspace_call(id: &str, generation: u64, cmd: &str) -> Option<Result<Value, String>> {
    Some(match cmd {
        "flush_window_state" => {
            sent_saves_are_put();
            if let Err(why) = check_workspace(id, generation) {
                return Some(Err(why));
            }
            let guest = workspace_writer(id);
            guest.writer.flush(super::QUIT_FLUSH).map(|()| json!({"seq":guest.seq.for_attachment(generation)}))
        }
        _ => return None,
    })
}

pub(super) fn workspace_save(id: &str, generation: u64, args: Value) -> Result<(), String> {
    let mut save: super::Save = serde_json::from_value(args).map_err(|e| format!("bad arguments: {e}"))?;
    save.generation = generation;
    check_workspace(id, generation)?;
    workspace_writer(id).writer.put(save);
    Ok(())
}

pub(super) fn tell_saved(save: &super::Save, wrote: &Result<(), String>) {
    let Some(inbox) = INBOX.get() else { return };
    let generation = save.generation;
    let target = if generation == 0 {
        Target::ThisPc
    } else {
        let all = links();
        let Some((id, _)) = all.workspaces.iter().find(|(_, w)| w.serial == generation) else { return };
        Target::Docker(id.clone())
    };
    inbox.local(target, event::STATE_SAVED, json!({"seq":save.seq,"error":wrote.as_ref().err()}));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is kept in memory for an environment goes with it: the writer of
    /// its chat list and its drafts.
    #[test]
    fn a_removed_environments_writer_and_drafts_are_let_go() {
        let id = EnvironmentId::try_from(crate::secret::random_hex(16)).unwrap();
        workspace_writer(id.as_str());
        panels::drafts_for(Some(id.as_str()));
        retire_workspace(&id);
        assert!(!WRITERS.lock().unwrap().as_ref().unwrap().contains_key(id.as_str()));
        assert!(!panels::drafts_held_for_test(id.as_str()));
    }

    /// The drive hangs over an environment's chat list as its removal has it
    /// flushed: what the window's thread takes for each save it sends is free
    /// meanwhile.
    #[test]
    fn a_flush_that_hangs_leaves_the_window_its_saves() {
        let id = EnvironmentId::try_from(crate::secret::random_hex(16)).unwrap();
        let file = state_file::file(&workspace_data(id.as_str()));
        let slow = crate::secret::flushes::hold(&file);
        workspace_writer(id.as_str()).writer.put(super::super::Save { generation: 1, seq: 1, text: "{}".into() });
        slow.wait();
        let flushing = {
            let id = id.clone();
            std::thread::spawn(move || flush_removal(&id))
        };
        // Until the flush waits for the drive, then all it takes while it does.
        let until = Instant::now() + Duration::from_millis(500);
        let mut longest = Duration::ZERO;
        while Instant::now() < until {
            let asked = Instant::now();
            drop(WRITES.lock().unwrap_or_else(|e| e.into_inner()));
            workspace_writer(id.as_str());
            longest = longest.max(asked.elapsed());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!flushing.is_finished(), "the flush was still under way");
        drop(slow);
        flushing.join().unwrap().unwrap();
        assert!(longest < Duration::from_millis(250), "the window waited {longest:?}");
        retire_workspace(&id);
        let _ = std::fs::remove_dir_all(workspace_data(id.as_str()));
    }
}

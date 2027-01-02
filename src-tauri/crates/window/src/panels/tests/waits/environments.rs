//! What of the environments waits: which row, how far outward it is told, and
//! that an environment has a say over its own row alone.

use super::*;
use crate::environments::signal::{DOCKER_AFTER, LINK_AFTER, OFFERS_AGAIN, OFFERS_EVERY, SENT_AFTER};
use crate::models::Models;
use crate::waits::{Open as To, Tier};

const FIRST: char = 'b';
const SECOND: char = 'c';

fn id(hex: char) -> String {
    hex.to_string().repeat(32)
}

fn row(name: &str, hex: char, more: Value) -> Value {
    let mut row = json!({ "id": id(hex), "name": name, "status": "Running", "containerId": "c", "digest": "old",
        "volume": format!("tonarius-{name}"), "fingerprint": "f", "removable": true, "settingsDelivery": "Settings applied · Library applied" });
    row.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    row
}

fn list(rows: Vec<Value>) -> Value {
    json!({ "revision": 1, "available": true, "canCreate": true, "environments": rows })
}

fn silent(rows: &[(&str, char)], why: &str) -> Value {
    let status = if why.starts_with("Waiting") { "Waiting for Docker Desktop" } else { "Engine unavailable" };
    let rows = rows.iter().map(|(name, hex)| row(name, *hex, json!({ "status": status, "statusRetry": true }))).collect();
    let mut all = list(rows);
    (all["available"], all["canCreate"], all["statusError"]) = (json!(false), json!(false), json!(why));
    all
}

const DOWN: &str = "Docker Desktop is unavailable. Start it and retry.";
const STARTING: &str = "Waiting for Docker Desktop…";

/// The window in the background, with `rows` for This PC's list and no hook
/// that waits.
fn listed(cx: &mut TestAppContext, rows: Value) -> Fixture<'_> {
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::ENVIRONMENT_LIST, rows);
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&crate::demo::chats_state(2, true)));
    });
    leave(&mut f);
    f
}

fn with_one(cx: &mut TestAppContext, more: Value) -> (Fixture<'_>, Models, Arc<FakeHost>) {
    let mut f = listed(cx, list(vec![row("dev-box", FIRST, more)]));
    let (models, guest) = accounts_targets::add(&mut f, "dev-box", FIRST, "up");
    (f, models, guest)
}

/// The list as This PC's core has it from now on, read again.
fn now(f: &mut Fixture<'_>, rows: Value) {
    f.host.answer(cmd::ENVIRONMENT_LIST, rows);
    f.cx.update(|_, cx| {
        let core = crate::target_models(&crate::identity::Target::ThisPc, cx).unwrap().core;
        core.update(cx, |_, cx| cx.emit(crate::environments::EnvironmentGrantsChanged));
    });
    f.cx.run_until_parked();
}

/// The window's link to that environment, from now on.
fn link(f: &mut Fixture<'_>, models: &Models, state: LinkState, core: Option<crate::dto::Core>) {
    f.cx.update(|_, cx| {
        models.core.update(cx, |link, cx| {
            let revision = link.link().revision + 1;
            link.take(CoreState { state, core, error: None, revision, ..Default::default() }, cx);
        })
    });
    f.cx.run_until_parked();
}

fn back(f: &mut Fixture<'_>, models: &Models, guest: &FakeHost) {
    let revision = f.cx.update(|_, cx| models.core.read(cx).link().revision + 1);
    guest.reconnect(revision);
    link(f, models, LinkState::Up, Some(crate::demo::core()));
}

/// Its first chat is at work, by its own core's word, or none is.
fn at_work(f: &mut Fixture<'_>, guest: &FakeHost, models: &Models, works: bool) {
    let chat = models.workspace.read_with(f.cx, |w, _| w.state.chats().next().unwrap().id.clone());
    let phase = if works { "unknown" } else { "ended" };
    let life = json!({ "phase": phase, "background": {} });
    let sessions = json!([{ "id": chat, "turn": "idle", "procs": [], "outputFresh": false, "busy": works, "life": life }]);
    let revision = f.cx.update(|_, cx| models.status.read(cx).power().revision + 1);
    let state = json!({ "revision": revision, "summary": { "sessions": sessions } });
    assert!(f.mailbox.scoped_event(guest.binding(), crate::status::event::POWER_STATE, state, 100, || true));
    f.cx.run_until_parked();
    assert_eq!(f.cx.update(|_, cx| models.status.read(cx).counts().working), usize::from(works), "the chat's own state");
}

/// What This PC's core says of its own line to it.
fn delivery(f: &mut Fixture<'_>, hex: char, summary: Option<&str>, error: Option<&str>) {
    assert!(f.mailbox.event(crate::event::ENVIRONMENT_DELIVERY, json!({ "id": id(hex), "summary": summary, "error": error })));
    f.cx.run_until_parked();
}

fn all(f: &mut Fixture<'_>) -> Vec<(String, Tier)> {
    f.cx.update(|_, cx| waits::entity(cx).read(cx).in_order().iter().map(|w| (w.name.clone(), w.tier)).collect())
}

fn says(f: &mut Fixture<'_>) -> Vec<String> {
    f.cx.update(|_, cx| waits::entity(cx).read(cx).in_order().iter().map(|w| w.says.clone()).collect())
}

fn one(name: &str, tier: Tier) -> Vec<(String, Tier)> {
    vec![(name.to_owned(), tier)]
}

const APPLIED: &str = "Settings applied · Library applied";
const CUT: &str = "Tonarius cannot reach dev-box";

fn page(f: &mut Fixture<'_>) -> Option<String> {
    match f.open() {
        Some(Open::Environments(v)) => v.read_with(f.cx, |v, _| v.in_view().map(str::to_owned)),
        _ => None,
    }
}

#[gpui::test]
fn a_link_that_drops_is_told_once_it_stays_away_and_goes_as_it_is_back(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    pass(&mut f, LINK_AFTER * 4);
    assert_eq!(names(&mut f), Vec::<String>::new());
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER / 2);
    back(&mut f, &models, &guest);
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER / 2);
    assert_eq!(names(&mut f), Vec::<String>::new(), "each time it was back soon");
    pass(&mut f, LINK_AFTER / 2);
    assert_eq!(all(&mut f), one(CUT, Tier::Mark), "no chat was at work");
    // A link being made again tells nothing either way.
    link(&mut f, &models, LinkState::Starting, None);
    pass(&mut f, LINK_AFTER);
    assert_eq!(names(&mut f), [CUT]);
    back(&mut f, &models, &guest);
    assert_eq!(names(&mut f), Vec::<String>::new());
    pass(&mut f, NOTICE_AFTER * 2);
    assert!(told(&f).is_empty(), "a mark alone");
}

#[gpui::test]
fn a_chat_at_work_makes_a_lost_link_worth_a_notification(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    at_work(&mut f, &guest, &models, true);
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER);
    assert_eq!(all(&mut f), one(CUT, Tier::Notify));
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].title.as_str()), (1, CUT));
    // The click, on its page, whatever other panel was up.
    f.settings();
    go(&mut f, notices[0].open.clone());
    assert_eq!(page(&mut f).as_deref(), Some("dev-box"));
    assert!(f.cx.update(|_, cx| super::super::super::ways::is_up(&To::Environment(Some("dev-box".into())), cx)));
}

/// Stopped, or being stopped by the person, is no fault.
#[gpui::test]
fn a_stopped_environment_is_silent(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    at_work(&mut f, &guest, &models, true);
    models.core.update(f.cx, |core, cx| {
        core.expected_shutdown = Some("Stopping…");
        cx.notify();
    });
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER * 2);
    assert_eq!(names(&mut f), Vec::<String>::new());
    models.core.update(f.cx, |core, _| core.expected_shutdown = None);
    now(&mut f, list(vec![row("dev-box", FIRST, json!({ "status": "Stopped" }))]));
    link(&mut f, &models, LinkState::Stopped, None);
    pass(&mut f, LINK_AFTER * 2);
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// One made by another version can only be removed: its page says so.
#[gpui::test]
fn one_of_another_version_is_silent(cx: &mut TestAppContext) {
    let old = json!({ "status": "Stopped", "recreate": true });
    let (mut f, models, _) = with_one(cx, old);
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER * 2);
    assert_eq!(names(&mut f), Vec::<String>::new());
}

#[gpui::test]
fn settings_it_cannot_take_are_told_at_any_focus(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    link(&mut f, &models, LinkState::Down, None);
    let why = "The guest could not write and verify Tonarius settings.";
    delivery(&mut f, FIRST, Some(&format!("Settings failed. {why} · Library pending")), Some(why));
    pass(&mut f, LINK_AFTER);
    assert_eq!(all(&mut f), one("Nothing starts in dev-box", Tier::Notify));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
    delivery(&mut f, FIRST, Some(APPLIED), None);
    back(&mut f, &models, &guest);
    assert_eq!(names(&mut f), Vec::<String>::new());
}

#[gpui::test]
fn another_version_there_says_what_its_update_is_for(cx: &mut TestAppContext) {
    let (mut f, models, _) = with_one(cx, json!({ "offeredDigest": "new" }));
    let ready = "An update for dev-box is ready";
    assert_eq!(all(&mut f), one(ready, Tier::Mark));
    let older = crate::dto::Core { version: "0.1.0".into(), ..crate::demo::core() };
    link(&mut f, &models, LinkState::Mismatch, Some(older));
    pass(&mut f, LINK_AFTER);
    // One row, not one for the version and one for the update.
    assert_eq!(all(&mut f), one("dev-box runs another version of Tonarius", Tier::Mark));
    assert!(says(&mut f)[0].ends_with("until you update it."), "{:?}", says(&mut f));
}

#[gpui::test]
fn what_does_not_get_there_waits_a_minute_and_a_hook_makes_it_loud(cx: &mut TestAppContext) {
    let (mut f, _, _) = with_one(cx, json!({}));
    let unsent = "Changes do not reach dev-box";
    let library = "Settings applied · Library failed · No answer from the environment, retrying";
    delivery(&mut f, FIRST, Some(library), None);
    pass(&mut f, SENT_AFTER - Duration::from_secs(5));
    assert_eq!(names(&mut f), Vec::<String>::new());
    pass(&mut f, Duration::from_secs(5));
    assert_eq!(all(&mut f), one(unsent, Tier::Mark));
    delivery(&mut f, FIRST, Some(APPLIED), None);
    assert_eq!(names(&mut f), Vec::<String>::new());
    // Its control line, with a hook ticked there that never arrived.
    f.host.answer(cmd::LIBRARY_HOOKS, hook_unsent());
    delivery(&mut f, FIRST, None, Some("Tonarius has no contact with this environment. It keeps trying."));
    pass(&mut f, SENT_AFTER);
    assert_eq!(all(&mut f), one(unsent, Tier::Notify), "one row for the environment and none for the hook");
    assert!(says(&mut f)[0].starts_with("A hook you ticked"));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
}

/// What only This PC, or only an update of the environment, can put right is
/// no fault of the line.
#[gpui::test]
fn an_older_environment_is_no_fault(cx: &mut TestAppContext) {
    let (mut f, _, _) = with_one(cx, json!({}));
    for (summary, error) in [
        (Some("Settings applied · Library failed · Needs an update"), None),
        (Some("Settings failed. This guest needs an update before it can receive Tonarius settings. · Library pending"), None),
        (Some("Settings failed. This PC could not read Tonarius settings. · Library applied"), None),
        (None, Some("Guest control needs an update.")),
        (Some("Settings pending · Library pending"), None),
    ] {
        delivery(&mut f, FIRST, summary, error);
        pass(&mut f, SENT_AFTER * 2);
        assert_eq!(names(&mut f), Vec::<String>::new(), "{summary:?} {error:?}");
    }
}

/// Its core of now says that its hooks are off, an older one says nothing.
#[gpui::test]
fn hooks_off_there_is_a_mark(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    link(&mut f, &models, LinkState::Up, Some(crate::dto::Core { hooks_off: true, ..crate::demo::core() }));
    pass(&mut f, LINK_AFTER);
    assert_eq!(all(&mut f), one("Hooks are off in dev-box", Tier::Mark));
    back(&mut f, &models, &guest);
    assert_eq!(names(&mut f), Vec::<String>::new());
    let older: crate::dto::Core =
        serde_json::from_value(json!({ "pid": 1, "version": "1.0.0", "build": "b", "fingerprint": "f", "started": 0 })).unwrap();
    link(&mut f, &models, LinkState::Up, Some(older));
    pass(&mut f, LINK_AFTER * 2);
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// This PC's core says it in its answer and as the window joins it: one row. An
/// environment's is its own.
#[gpui::test]
fn hooks_off_here_and_there_are_a_row_each(cx: &mut TestAppContext) {
    let (mut f, models, _) = with_one(cx, json!({}));
    let deaf = || Some(crate::dto::Core { hooks_off: true, ..crate::demo::core() });
    let pc = f.cx.update(|_, cx| crate::target_models(&crate::identity::Target::ThisPc, cx).unwrap());
    f.host.answer(cmd::CORE_TROUBLES, json!({ "refused": [], "copies": [], "hooksOff": true }));
    link(&mut f, &pc, LinkState::Up, deaf());
    assert!(f.mailbox.event(crate::event::CORE_TROUBLES, Value::Null));
    f.cx.run_until_parked();
    pass(&mut f, LINK_AFTER * 2);
    assert_eq!(all(&mut f), one("Sessions cannot reach Tonarius", Tier::Mark));
    link(&mut f, &models, LinkState::Up, deaf());
    pass(&mut f, LINK_AFTER);
    let mut both = names(&mut f);
    both.sort();
    assert_eq!(both, ["Hooks are off in dev-box", "Sessions cannot reach Tonarius"]);
}

#[gpui::test]
fn no_docker_in_it_is_a_mark(cx: &mut TestAppContext) {
    let (mut f, _, _) = with_one(cx, json!({}));
    delivery(&mut f, FIRST, Some(APPLIED), Some("Docker proxy unavailable. Tonarius will retry."));
    pass(&mut f, LINK_AFTER);
    assert_eq!(all(&mut f), one("Docker does not work in dev-box", Tier::Mark));
    delivery(&mut f, FIRST, Some(APPLIED), None);
    assert_eq!(names(&mut f), Vec::<String>::new());
}

#[gpui::test]
fn updates_are_looked_for_with_no_panel_open_at_start_and_each_day(cx: &mut TestAppContext) {
    let offers = |f: &Fixture<'_>| f.host.calls_of(cmd::ENVIRONMENT_LIST).iter().filter(|args| args["checkUpdates"] == true).count();
    let mut f = listed(cx, list(vec![row("dev-box", FIRST, json!({}))]));
    assert_eq!(offers(&f), 1);
    pass(&mut f, OFFERS_EVERY - OFFERS_AGAIN);
    assert_eq!(offers(&f), 1);
    let offered =
        |hexes: &[(&str, char)]| list(hexes.iter().map(|(name, hex)| row(name, *hex, json!({ "offeredDigest": "new" }))).collect());
    f.host.answer(cmd::ENVIRONMENT_LIST, offered(&[("dev-box", FIRST)]));
    pass(&mut f, OFFERS_AGAIN);
    assert_eq!(offers(&f), 2);
    assert_eq!(all(&mut f), one("An update for dev-box is ready", Tier::Mark));
    // The panel that opens shows the same store, and looks again.
    let panel = f.environments();
    assert!(panel.read_with(f.cx, |v, cx| v.store.read(cx).is_read()));
    f.escape();
    // One look that fails takes nothing back, and is made again soon.
    let mut failed = list(vec![row("dev-box", FIRST, json!({}))]);
    failed["updateError"] = json!("no network");
    f.host.answer(cmd::ENVIRONMENT_LIST, failed);
    pass(&mut f, OFFERS_EVERY);
    assert_eq!(names(&mut f), ["An update for dev-box is ready"]);
    let before = offers(&f);
    pass(&mut f, OFFERS_AGAIN);
    assert_eq!(offers(&f), before + 1);
    // Several are one row, which leads to the list.
    now(&mut f, offered(&[("dev-box", FIRST), ("staging", SECOND)]));
    assert_eq!(all(&mut f), one("2 environments have an update ready", Tier::Mark));
    go(&mut f, Some(To::Environment(None)));
    assert!(matches!(f.open(), Some(Open::Environments(_))));
    f.escape();
    now(&mut f, list(vec![row("dev-box", FIRST, json!({})), row("staging", SECOND, json!({}))]));
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// Where the setting lets nobody be asked by itself (`updatesOff`), no look
/// the window makes calls itself the person's, and the page says so. What a
/// click finds stays as the list is read again.
#[cfg(debug_assertions)]
#[gpui::test]
fn with_never_only_a_click_looks_for_an_update(cx: &mut TestAppContext) {
    let off = |more: Value| {
        let mut all = list(vec![row("dev-box", FIRST, more)]);
        all["updatesOff"] = json!("the setting says Never");
        all
    };
    let looks = |f: &Fixture<'_>| -> Vec<bool> {
        let calls = f.host.calls_of(cmd::ENVIRONMENT_LIST);
        calls.iter().filter(|args| args["checkUpdates"] == true).map(|args| args["manual"] == true).collect()
    };
    // At start, each day, as the link comes back, and at a mismatch.
    let mut f = listed(cx, off(json!({})));
    let (models, guest) = accounts_targets::add(&mut f, "dev-box", FIRST, "up");
    pass(&mut f, OFFERS_EVERY);
    link(&mut f, &models, LinkState::Down, None);
    back(&mut f, &models, &guest);
    now(&mut f, off(json!({})));
    let before = looks(&f).len();
    link(&mut f, &models, LinkState::Mismatch, None);
    assert_eq!(looks(&f).len(), before + 1, "the mismatch had the host asked");
    f.environments();
    f.cx.run_until_parked();
    assert!(!looks(&f).contains(&true), "{:?}", looks(&f));
    assert!(f.cx.debug_bounds("environment-updates-off").is_some(), "the page says that the look is off");
    assert!(f.cx.debug_bounds("environment-update").is_none());

    f.host.answer(cmd::ENVIRONMENT_LIST, off(json!({ "offeredDigest": "new" })));
    press(&mut f, "environment-look");
    assert_eq!(looks(&f).iter().filter(|by_hand| **by_hand).count(), 1);
    assert!(f.cx.debug_bounds("environment-update").is_some());
    now(&mut f, off(json!({})));
    assert!(f.cx.debug_bounds("environment-update").is_some(), "the offer stands");
    press(&mut f, "environment-update-check");
    assert_eq!(looks(&f).iter().filter(|by_hand| **by_hand).count(), 2);
    assert!(f.cx.debug_bounds("environment-update").is_none(), "the newest look decides");
}

#[gpui::test]
fn docker_that_does_not_answer_is_one_row_for_all(cx: &mut TestAppContext) {
    let both = [("dev-box", FIRST), ("staging", SECOND)];
    let rows = |more: Value| list(both.iter().map(|(name, hex)| row(name, *hex, more.clone())).collect());
    let mut f = listed(cx, rows(json!({})));
    let (first, guest) = accounts_targets::add(&mut f, "dev-box", FIRST, "up");
    let (second, _) = accounts_targets::add(&mut f, "staging", SECOND, "up");
    f.host.answer(cmd::ENVIRONMENT_LIST, silent(&both, DOWN));
    link(&mut f, &first, LinkState::Down, None);
    link(&mut f, &second, LinkState::Down, None);
    pass(&mut f, LINK_AFTER / 2);
    assert_eq!(names(&mut f), Vec::<String>::new());
    pass(&mut f, LINK_AFTER);
    assert_eq!(all(&mut f), one("Docker Desktop does not answer", Tier::Mark));
    // It answers again: gone, with nothing left of the links that fell with it.
    now(&mut f, rows(json!({})));
    let revision = first.core.read_with(f.cx, |c, _| c.link().revision);
    guest.reconnect(revision + 1);
    link(&mut f, &first, LinkState::Up, Some(crate::demo::core()));
    link(&mut f, &second, LinkState::Starting, None);
    assert_eq!(names(&mut f), Vec::<String>::new());
    // With a chat at work it stopped that.
    at_work(&mut f, &guest, &first, true);
    f.host.answer(cmd::ENVIRONMENT_LIST, silent(&both, DOWN));
    link(&mut f, &first, LinkState::Down, None);
    pass(&mut f, LINK_AFTER * 2);
    assert_eq!(all(&mut f), one("Docker Desktop does not answer", Tier::Notify));
}

/// After a sign-in Docker Desktop takes its time, and with no environment it
/// is nobody's business.
#[gpui::test]
fn docker_is_given_time_to_start(cx: &mut TestAppContext) {
    let mut f = listed(cx, silent(&[("dev-box", FIRST)], STARTING));
    pass(&mut f, LINK_AFTER);
    f.host.answer(cmd::ENVIRONMENT_LIST, silent(&[("dev-box", FIRST)], DOWN));
    pass(&mut f, DOCKER_AFTER - LINK_AFTER * 2);
    assert_eq!(names(&mut f), Vec::<String>::new());
    pass(&mut f, LINK_AFTER * 2);
    assert_eq!(names(&mut f), ["Docker Desktop does not answer"]);
    now(&mut f, silent(&[], DOWN));
    assert_eq!(names(&mut f), Vec::<String>::new());
}

#[gpui::test]
fn a_list_that_does_not_read_is_told_and_keeps_what_waited(cx: &mut TestAppContext) {
    let (mut f, models, _) = with_one(cx, json!({}));
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER);
    assert_eq!(names(&mut f), [CUT]);
    let mut unread = list(vec![]);
    unread["registryError"] = json!("access denied");
    now(&mut f, unread);
    assert_eq!(names(&mut f), [CUT], "not yet, and nothing is taken for settled");
    pass(&mut f, LINK_AFTER);
    let list_row = "The list of environments cannot be read";
    assert_eq!(all(&mut f), [(list_row.to_owned(), Tier::Notify), (CUT.to_owned(), Tier::Mark)]);
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].title.as_str()), (1, list_row));
    go(&mut f, notices[0].open.clone());
    assert!(matches!(f.open(), Some(Open::Environments(_))));
    now(&mut f, list(vec![row("dev-box", FIRST, json!({}))]));
    assert_eq!(names(&mut f), [CUT]);
}

/// Without This PC's core nothing is known of them.
#[gpui::test]
fn a_core_that_is_away_settles_nothing(cx: &mut TestAppContext) {
    let (mut f, models, _) = with_one(cx, json!({}));
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER);
    let pc = f.cx.update(|_, cx| crate::target_models(&crate::identity::Target::ThisPc, cx).unwrap());
    link(&mut f, &pc, LinkState::Down, None);
    pass(&mut f, LINK_AFTER * 4);
    assert_eq!(names(&mut f), [CUT]);
}

#[cfg(debug_assertions)]
#[gpui::test]
fn a_making_that_left_nothing_waits_until_it_is_dismissed(cx: &mut TestAppContext) {
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::ENVIRONMENT_LIST, list(vec![row("dev-box", FIRST, json!({}))]));
        let failed = json!([{ "serial": 7, "id": null, "name": "research", "phase": "pullingImage", "result": { "Err": "disk full" } }]);
        host.answer(cmd::ENVIRONMENT_WORK, failed);
    });
    assert_eq!(all(&mut f), one("research was not made", Tier::Mark));
    go(&mut f, Some(To::Environment(Some("research".into()))));
    assert_eq!(page(&mut f).as_deref(), Some("research"));
    let at = f.cx.debug_bounds("environment-drop").expect("Take off the list").center();
    f.cx.simulate_click(at, gpui::Modifiers::none());
    f.cx.run_until_parked();
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// What is unfinished in a panel stays, and the page is not taken for seen.
#[gpui::test]
fn a_click_touches_nothing_unfinished(cx: &mut TestAppContext) {
    let (mut f, _, _) = with_one(cx, json!({}));
    let settings = f.settings();
    settings.update_in(f.cx, |v, window, cx| v.type_waiting("Which one", window, cx));
    f.cx.run_until_parked();
    for open in [To::Environment(Some("dev-box".into())), To::Environment(None), To::Settings(Page::Updates)] {
        go(&mut f, Some(open));
        assert!(matches!(f.open(), Some(Open::Settings(_))));
        assert_ne!(settings.read_with(f.cx, |v, _| v.page()), Page::Updates);
    }
}

// What an environment can do to the list: only its own row.

/// It goes, and all it had said with it.
#[gpui::test]
fn a_removed_environment_takes_its_rows_along(cx: &mut TestAppContext) {
    let both = |more: Value| list(vec![row("dev-box", FIRST, more), row("staging", SECOND, json!({}))]);
    let mut f = listed(cx, both(json!({})));
    let (first, _) = accounts_targets::add(&mut f, "dev-box", FIRST, "up");
    let (second, _) = accounts_targets::add(&mut f, "staging", SECOND, "up");
    link(&mut f, &first, LinkState::Down, None);
    link(&mut f, &second, LinkState::Down, None);
    pass(&mut f, LINK_AFTER);
    assert_eq!(names(&mut f), [CUT, "Tonarius cannot reach staging"]);
    now(&mut f, list(vec![row("staging", SECOND, json!({}))]));
    f.mailbox.removed(first.host.binding().target);
    f.cx.run_until_parked();
    assert_eq!(names(&mut f), ["Tonarius cannot reach staging"], "and the other's stands");
}

/// Being well, or in any trouble, it changes nothing of This PC's rows nor of
/// another environment's.
#[gpui::test]
fn an_environment_neither_changes_nor_clears_another_row(cx: &mut TestAppContext) {
    let mut f = listed(cx, list(vec![row("dev-box", FIRST, json!({})), row("staging", SECOND, json!({}))]));
    hooks(&mut f, only("check-secrets"));
    let (first, guest) = accounts_targets::add(&mut f, "dev-box", FIRST, "up");
    let (second, _) = accounts_targets::add(&mut f, "staging", SECOND, "up");
    link(&mut f, &second, LinkState::Down, None);
    pass(&mut f, LINK_AFTER);
    let others = ["Tonarius cannot reach staging", "check-secrets changed in the folder"];
    let rest = |f: &mut Fixture<'_>| {
        let mine: Vec<_> = names(f).into_iter().filter(|name| !name.contains("dev-box")).collect();
        assert_eq!(mine, others);
    };
    let (up, mut off) = (crate::demo::core(), crate::demo::core());
    off.hooks_off = true;
    for (state, core) in [
        (LinkState::Down, None),
        (LinkState::Mismatch, Some(up.clone())),
        (LinkState::Elevated, None),
        (LinkState::Up, Some(off)),
        (LinkState::Up, Some(up)),
        (LinkState::Stopped, None),
    ] {
        link(&mut f, &first, state, core);
        pass(&mut f, LINK_AFTER);
        rest(&mut f);
    }
    // What only This PC's core may say, sent as its own: of itself, of the
    // other one, and of the list.
    let mine = names(&mut f);
    for (event, payload) in [
        (crate::event::ENVIRONMENT_DELIVERY, json!({ "id": id(SECOND), "summary": APPLIED, "error": null })),
        (
            crate::event::ENVIRONMENT_DELIVERY,
            json!({ "id": id(FIRST), "summary": null, "error": "The guest could not write and verify Tonarius settings." }),
        ),
        (crate::event::CORE_STATE, json!({ "state": "up", "core": crate::demo::core(), "revision": 900 })),
    ] {
        assert!(!crate::guest_wire::valid_event(event, &payload, 16384), "{event}");
        f.mailbox.scoped_event(guest.binding(), event, payload, 256, || true);
        f.cx.run_until_parked();
        pass(&mut f, SENT_AFTER);
        rest(&mut f);
        assert_eq!(names(&mut f), mine);
    }
    assert!(guest.calls_of(cmd::ENVIRONMENT_LIST).is_empty(), "nor is it asked");
}

/// It may fall over as often as it likes: one row, one notification in half an
/// hour, in words that are Tonarius's.
#[gpui::test]
fn an_environment_cannot_flood_the_list_or_the_desktop(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    let mut notices = 0;
    for _ in 0..12 {
        at_work(&mut f, &guest, &models, true);
        link(&mut f, &models, LinkState::Down, Some(crate::dto::Core { version: "x".repeat(4000), ..crate::demo::core() }));
        pass(&mut f, LINK_AFTER + NOTICE_AFTER);
        assert_eq!(all(&mut f), one(CUT, Tier::Notify));
        notices += told(&f).len();
        back(&mut f, &models, &guest);
        assert_eq!(names(&mut f), Vec::<String>::new());
    }
    assert_eq!(notices, 1);
}

/// Another run of Tonarius, before and after the environments could be asked.
#[gpui::test]
fn a_new_start_does_not_tell_of_an_environment_again(cx: &mut TestAppContext) {
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = [format!("environments:one:{}", id(FIRST)), format!("environments:one:{}", id(SECOND))].into();
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::ENVIRONMENT_LIST, list(vec![row("dev-box", FIRST, json!({}))]));
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    let (models, _) = accounts_targets::add(&mut f, "dev-box", FIRST, "down");
    let why = "The guest could not write and verify Tonarius settings.";
    delivery(&mut f, FIRST, None, Some(why));
    pass(&mut f, LINK_AFTER + NOTICE_AFTER);
    assert_eq!(names(&mut f), ["Nothing starts in dev-box"]);
    assert!(told(&f).is_empty());
    assert_eq!(kept(&mut f), [format!("environments:one:{}", id(FIRST))], "one that is gone goes");
    drop(models);
}

// One that gets worse, and what was told of it before.

const LIBRARY_FAILED: &str = "Settings applied · Library failed · No answer from the environment, retrying";
const REFUSED: &str = "The guest could not write and verify Tonarius settings.";

fn mine(quiet: bool) -> Vec<String> {
    vec![format!("{}environments:one:{}", if quiet { "mark:" } else { "" }, id(FIRST))]
}

/// Its page was open while it was a mark: that says nothing of the chats it
/// stops later.
#[gpui::test]
fn a_mark_that_was_seen_is_told_as_it_gets_worse(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    delivery(&mut f, FIRST, Some(LIBRARY_FAILED), None);
    pass(&mut f, SENT_AFTER);
    assert_eq!(all(&mut f), one("Changes do not reach dev-box", Tier::Mark));
    go(&mut f, Some(To::Environment(Some("dev-box".into()))));
    f.escape();
    leave(&mut f);
    assert_eq!(kept(&mut f), mine(true));
    at_work(&mut f, &guest, &models, true);
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER);
    assert_eq!(all(&mut f), one(CUT, Tier::Notify));
    assert!(told(&f).is_empty(), "it has its time as any other");
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
    assert_eq!(kept(&mut f), [format!("1:{}", mine(false)[0])], "and how bad it was");
    pass(&mut f, NOTICE_AFTER * 5);
    assert!(told(&f).is_empty(), "once");
}

/// A hook ticked for it that never got there.
fn hook_unsent() -> Value {
    let mut listing = settled();
    listing["environments"] = json!([{ "id": id(FIRST), "name": "dev-box", "contact": "silent", "accounts": ["claude/box"] }]);
    listing["hooks"][0]["away"] = json!([{ "environment": id(FIRST), "account": "claude/box", "ticked": true, "there": { "state": "asleep", "last": { "code": null, "same": false, "open": true } } }]);
    listing
}

const HALF_HOUR: Duration = Duration::from_secs(30 * 60);

/// A trouble that was told says nothing of a worse one that follows with no
/// well moment between: told as well, once the half hour is over. A milder one
/// after it is not.
#[gpui::test]
fn a_worse_trouble_is_told_after_a_milder_one(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    f.host.answer(cmd::LIBRARY_HOOKS, hook_unsent());
    delivery(&mut f, FIRST, None, Some("Tonarius has no contact with this environment. It keeps trying."));
    pass(&mut f, SENT_AFTER);
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].title.as_str()), (1, "Changes do not reach dev-box"));
    assert_eq!(kept(&mut f), [format!("3:{}", mine(false)[0])]);
    for (step, name) in [(0, CUT), (1, "Nothing starts in dev-box")] {
        match step {
            0 => at_work(&mut f, &guest, &models, true),
            _ => delivery(&mut f, FIRST, None, Some(REFUSED)),
        }
        link(&mut f, &models, LinkState::Down, None);
        pass(&mut f, LINK_AFTER);
        assert_eq!(all(&mut f), one(name, Tier::Notify));
        pass(&mut f, NOTICE_AFTER * 2);
        assert!(told(&f).is_empty(), "not this soon");
        pass(&mut f, HALF_HOUR);
        let notices = told(&f);
        assert_eq!(notices.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), [name]);
    }
    assert_eq!(kept(&mut f), mine(false), "nothing is worse");
    delivery(&mut f, FIRST, None, None);
    pass(&mut f, LINK_AFTER);
    assert_eq!(all(&mut f), one(CUT, Tier::Notify));
    pass(&mut f, HALF_HOUR * 2);
    assert!(told(&f).is_empty());
}

/// Another run of Tonarius, to which the last one left how bad it was.
#[gpui::test]
fn a_new_start_tells_what_got_worse(cx: &mut TestAppContext) {
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = [format!("3:{}", mine(false)[0])].into();
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::ENVIRONMENT_LIST, list(vec![row("dev-box", FIRST, json!({}))]));
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    accounts_targets::add(&mut f, "dev-box", FIRST, "down");
    delivery(&mut f, FIRST, None, Some(REFUSED));
    pass(&mut f, LINK_AFTER + NOTICE_AFTER);
    assert_eq!((told(&f).len(), kept(&mut f)), (1, mine(false)));
}

/// While Docker does not answer its own row stands in for the environment's,
/// and settles nothing: back as it was, it is not told again.
#[gpui::test]
fn a_silent_docker_settles_no_environment(cx: &mut TestAppContext) {
    let (mut f, models, _) = with_one(cx, json!({}));
    delivery(&mut f, FIRST, None, Some(REFUSED));
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER + NOTICE_AFTER);
    assert_eq!((told(&f).len(), kept(&mut f)), (1, mine(false)));
    now(&mut f, silent(&[("dev-box", FIRST)], DOWN));
    (0..4).for_each(|_| pass(&mut f, LINK_AFTER));
    assert_eq!(all(&mut f), one("Docker Desktop does not answer", Tier::Mark));
    assert_eq!(kept(&mut f), mine(false));
    now(&mut f, list(vec![row("dev-box", FIRST, json!({}))]));
    pass(&mut f, LINK_AFTER);
    assert_eq!(all(&mut f), one("Nothing starts in dev-box", Tier::Notify));
    pass(&mut f, HALF_HOUR * 2);
    assert!(told(&f).is_empty());
}

/// Docker's row, which no environment has a say in: told as it rises, and not
/// anew each time a chat there comes and goes.
#[gpui::test]
fn dockers_row_is_told_as_a_chat_is_stopped_and_not_anew(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    now(&mut f, silent(&[("dev-box", FIRST)], DOWN));
    pass(&mut f, LINK_AFTER * 2);
    let name = "Docker Desktop does not answer";
    assert_eq!(all(&mut f), one(name, Tier::Mark));
    go(&mut f, Some(To::Environment(None)));
    f.escape();
    leave(&mut f);
    at_work(&mut f, &guest, &models, true);
    assert_eq!(all(&mut f), one(name, Tier::Notify));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
    for works in [false, true, false, true] {
        at_work(&mut f, &guest, &models, works);
        pass(&mut f, NOTICE_AFTER * 2);
        assert_eq!(all(&mut f), one(name, if works { Tier::Notify } else { Tier::Mark }));
    }
    assert!(told(&f).is_empty(), "it never settled");
}

/// Another run of Tonarius, which has only the mark's name.
#[gpui::test]
fn a_new_start_tells_what_was_only_a_mark(cx: &mut TestAppContext) {
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = mine(true).into_iter().collect();
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::ENVIRONMENT_LIST, list(vec![row("dev-box", FIRST, json!({}))]));
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    accounts_targets::add(&mut f, "dev-box", FIRST, "down");
    delivery(&mut f, FIRST, None, Some(REFUSED));
    pass(&mut f, LINK_AFTER + NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
    assert_eq!(kept(&mut f), mine(false));
}

// What cannot be told holds back itself alone.

/// One of another version with no link at all, one whose link never stands,
/// and a look for updates that always fails: another's name goes as it is
/// mended.
#[gpui::test]
fn one_that_cannot_be_told_holds_no_other_back(cx: &mut TestAppContext) {
    let old = json!({ "status": "Stopped", "recreate": true });
    let third = 'd';
    let mut rows = list(vec![row("dev-box", FIRST, json!({})), row("staging", SECOND, json!({})), row("research", third, old)]);
    rows["updateError"] = json!("no network");
    let mut f = listed(cx, rows);
    let (first, guest) = accounts_targets::add(&mut f, "dev-box", FIRST, "up");
    let (second, _) = accounts_targets::add(&mut f, "staging", SECOND, "up");
    link(&mut f, &second, LinkState::Starting, None);
    link(&mut f, &first, LinkState::Down, None);
    delivery(&mut f, FIRST, None, Some(REFUSED));
    pass(&mut f, LINK_AFTER + NOTICE_AFTER);
    assert_eq!((told(&f).len(), kept(&mut f)), (1, mine(false)));
    delivery(&mut f, FIRST, Some(APPLIED), None);
    back(&mut f, &first, &guest);
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(names(&mut f), Vec::<String>::new());
    assert_eq!(kept(&mut f), Vec::<String>::new());
}

/// One of another version never gets a link: that it is silent is known
/// without one, and its name goes.
#[gpui::test]
fn one_of_another_version_is_known_without_a_link(cx: &mut TestAppContext) {
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = mine(false).into_iter().collect();
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::ENVIRONMENT_LIST, list(vec![row("dev-box", FIRST, json!({ "recreate": true }))]));
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(kept(&mut f), Vec::<String>::new());
}

/// With nothing listed Docker is asked for while the page is up, and not in
/// the background for good.
#[gpui::test]
fn docker_is_left_alone_where_there_is_no_environment(cx: &mut TestAppContext) {
    let mut f = listed(cx, silent(&[], DOWN));
    let asked = |f: &mut Fixture<'_>, passes: usize| {
        let before = f.host.calls_of(cmd::ENVIRONMENT_LIST).len();
        (0..passes).for_each(|_| pass(f, LINK_AFTER));
        f.host.calls_of(cmd::ENVIRONMENT_LIST).len() - before
    };
    asked(&mut f, 2);
    assert_eq!(asked(&mut f, 10), 0);
    f.environments();
    asked(&mut f, 2);
    assert!(asked(&mut f, 10) >= 8, "the page shows Docker come back");
    f.escape();
    asked(&mut f, 2);
    assert_eq!(asked(&mut f, 10), 0);
}

/// After a sleep Docker and the links over it take their minutes again.
#[gpui::test]
fn docker_and_the_links_have_their_time_after_a_wake(cx: &mut TestAppContext) {
    let (mut f, models, guest) = with_one(cx, json!({}));
    crate::diagnostics::resumed();
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, DOCKER_AFTER - LINK_AFTER);
    assert_eq!(names(&mut f), Vec::<String>::new());
    pass(&mut f, LINK_AFTER);
    assert_eq!(names(&mut f), [CUT]);
    back(&mut f, &models, &guest);
    crate::diagnostics::resumed();
    now(&mut f, silent(&[("dev-box", FIRST)], DOWN));
    pass(&mut f, DOCKER_AFTER - LINK_AFTER);
    assert_eq!(names(&mut f), Vec::<String>::new());
    pass(&mut f, LINK_AFTER);
    assert_eq!(names(&mut f), ["Docker Desktop does not answer"]);
    // Past that, the usual half minute.
    now(&mut f, list(vec![row("dev-box", FIRST, json!({}))]));
    assert_eq!(names(&mut f), Vec::<String>::new());
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER);
    assert_eq!(names(&mut f), [CUT]);
}

/// Work on it ends and its entry is another one: the update is still there,
/// until a look says otherwise or the update itself went well.
#[gpui::test]
fn an_update_stands_after_work_until_it_is_made(cx: &mut TestAppContext) {
    let ready = "An update for dev-box is ready";
    let mut f = listed(cx, list(vec![row("dev-box", FIRST, json!({ "offeredDigest": "new" }))]));
    assert_eq!(names(&mut f), [ready]);
    let ends = |f: &mut Fixture<'_>, serial: u64, result: Value| {
        let mut failed = list(vec![row("dev-box", FIRST, json!({ "fingerprint": format!("f{serial}") }))]);
        failed["updateError"] = json!("no network");
        f.host.answer(cmd::ENVIRONMENT_LIST, failed);
        let work = json!([{ "serial": serial, "id": id(FIRST), "name": "dev-box", "phase": "pullingImage", "result": result }]);
        f.host.answer(cmd::ENVIRONMENT_WORK, work);
        pass(f, Duration::from_secs(5));
    };
    ends(&mut f, 7, json!({ "Err": "no space left" }));
    assert_eq!(names(&mut f), [ready]);
    ends(&mut f, 8, json!({ "Ok": null }));
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// With every environment stopped no link is there to drop. This PC's core
/// asks for each all the same, and says of its link that Docker went.
#[gpui::test]
fn docker_that_goes_while_all_are_stopped_is_noticed(cx: &mut TestAppContext) {
    let (mut f, models, _) = with_one(cx, json!({ "status": "Stopped" }));
    link(&mut f, &models, LinkState::Stopped, None);
    pass(&mut f, LINK_AFTER);
    f.host.answer(cmd::ENVIRONMENT_LIST, silent(&[("dev-box", FIRST)], DOWN));
    link(&mut f, &models, LinkState::Down, None);
    pass(&mut f, LINK_AFTER * 2);
    assert_eq!(all(&mut f), one("Docker Desktop does not answer", Tier::Mark));
}

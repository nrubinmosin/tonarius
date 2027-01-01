//! What is wrong with Tonarius itself on This PC is told outside its page: by the
//! core in one answer (`core_troubles`), by the window's own host, by the power
//! state and by the Library's overview.

use super::*;
use crate::event::{CORE_TROUBLES, WINDOW_UNSAVED};
use crate::library::signal::{HOOKS_EVERY, SECOND_LOOK};
use crate::settings::Page;
use crate::waits::Open;

fn well() -> Value {
    json!({ "refused": [], "copies": [] })
}

fn away_with(cx: &mut TestAppContext, troubles: Value) -> Fixture<'_> {
    away_as(cx, |host| host.answer(cmd::CORE_TROUBLES, troubles))
}

/// The core says that something changed, and answers with `now`.
fn core(f: &mut Fixture<'_>, now: Value) {
    f.host.answer(cmd::CORE_TROUBLES, now);
    assert!(f.mailbox.event(CORE_TROUBLES, Value::Null));
    f.cx.run_until_parked();
}

/// Told on the chip and, by a notification, on the desktop: whose click it is.
fn notified(f: &mut Fixture<'_>, title: &str) -> Open {
    assert_eq!(names(f), [title]);
    pass(f, NOTICE_AFTER);
    let notices = told(f);
    assert_eq!(notices.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(), [title]);
    notices[0].open.clone().expect("a way in")
}

/// Told on the chip alone.
fn marked(f: &mut Fixture<'_>, title: &str) -> Open {
    assert_eq!(names(f), [title]);
    pass(f, NOTICE_AFTER * 2);
    assert!(told(f).is_empty(), "work goes on meanwhile");
    f.cx.update(|_, cx| waits::entity(cx).read(cx).in_order()[0].open.clone())
}

/// The click leads to the page, whatever empty panel is in the way.
fn leads(f: &mut Fixture<'_>, open: &Open) {
    f.show(if matches!(open, Open::Settings(_)) { Panel::Accounts } else { Panel::Settings });
    come_back(f);
    go(f, Some(open.clone()));
    assert!(f.cx.update(|_, cx| super::super::super::ways::is_up(open, cx)), "{open:?}");
}

fn nothing(f: &mut Fixture<'_>) {
    assert_eq!(names(f), Vec::<String>::new());
}

#[cfg(debug_assertions)]
fn drawn(f: &mut Fixture<'_>, selector: &'static str) -> bool {
    roomy(f);
    f.cx.run_until_parked();
    shown(f.cx, selector)
}

#[gpui::test]
fn an_account_the_provider_refuses_is_told_until_it_answers(cx: &mut TestAppContext) {
    let refused = json!([{ "provider": "claude", "name": "work", "reason": "The provider suspended this account." }]);
    let mut f = away_with(cx, well());
    nothing(&mut f);
    core(&mut f, json!({ "refused": refused, "copies": [] }));
    let open = notified(&mut f, "claude/work is refused by its provider");
    leads(&mut f, &open);
    // The accounts could not be listed: what was told stands.
    core(&mut f, json!({ "refused": null, "copies": null }));
    assert_eq!(names(&mut f).len(), 1);
    core(&mut f, well());
    nothing(&mut f);
}

/// The status bar's own word of it, with Accounts closed, asks the core again.
#[gpui::test]
fn an_accounts_health_is_heard_with_accounts_closed(cx: &mut TestAppContext) {
    let f = away_with(cx, well());
    let asked = f.host.calls_of(cmd::CORE_TROUBLES).len();
    assert!(f.mailbox.event(crate::panels::event::ACCOUNT_HEALTH, Value::Null));
    f.cx.run_until_parked();
    assert_eq!(f.host.calls_of(cmd::CORE_TROUBLES).len(), asked + 1);
}

fn copies(failed: Value, gone: bool) -> Value {
    json!({ "refused": [], "copies": [{ "provider": "claude", "from": "work", "gone": gone, "failed": failed }] })
}

#[gpui::test]
fn settings_that_did_not_reach_an_account_are_marked_there_too(cx: &mut TestAppContext) {
    let mut f = away_with(cx, copies(json!([{ "name": "home", "why": "the file is in use" }]), false));
    let open = marked(&mut f, "Shared settings did not reach claude/home");
    leads(&mut f, &open);
    #[cfg(debug_assertions)]
    assert!(drawn(&mut f, "accounts-not-copied"));
    core(&mut f, json!({ "refused": [], "copies": null }));
    assert_eq!(names(&mut f).len(), 1, "the accounts did not read");
    core(&mut f, well());
    nothing(&mut f);
    #[cfg(debug_assertions)]
    assert!(!drawn(&mut f, "accounts-not-copied"));
    core(&mut f, copies(json!([]), true));
    marked(&mut f, "claude/work, whose settings are shared, is gone");
}

fn start(change: Value) -> Value {
    let mut start = json!({ "id": "c-codex", "folder": "C:/work/site" });
    start.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
    json!({ "refused": [], "copies": [], "starts": [start] })
}

#[gpui::test]
fn a_chat_without_its_projects_hooks_is_told_until_it_has_them(cx: &mut TestAppContext) {
    let mut f = away_with(cx, start(json!({ "project": 2 })));
    let open = notified(&mut f, "Hooks of site do not run");
    assert_eq!(open, Open::Properties("c-codex".into()));
    leads(&mut f, &open);
    #[cfg(debug_assertions)]
    assert!(drawn(&mut f, "props-without-hooks"));
    // A core that does not answer says nothing of it.
    f.host.fail(cmd::CORE_TROUBLES, Some("the core is busy"));
    assert!(f.mailbox.event(CORE_TROUBLES, Value::Null));
    f.cx.run_until_parked();
    assert_eq!(names(&mut f).len(), 1);
    f.host.fail(cmd::CORE_TROUBLES, None);
    core(&mut f, well());
    nothing(&mut f);
}

#[gpui::test]
fn the_librarys_hooks_unchecked_at_a_start_are_told_as_a_whole(cx: &mut TestAppContext) {
    let mut f = away_with(cx, start(json!({ "unchecked": true })));
    let open = notified(&mut f, "The Library's hooks could not be checked");
    leads(&mut f, &open);
    core(&mut f, well());
    nothing(&mut f);
}

/// A hook that has a row of its own says it there; one that has none says it
/// here, and leads to the same page.
#[gpui::test]
fn a_hook_skipped_at_a_start_is_told_once(cx: &mut TestAppContext) {
    let mut f = away_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, only("check-secrets"));
        host.answer(cmd::CORE_TROUBLES, start(json!({ "shared": ["check-secrets"] })));
    });
    assert_eq!(names(&mut f), ["check-secrets changed in the folder"]);
    // What is wrong with it in an environment is none of this chat's.
    hooks(&mut f, in_box(BY_HAND, |_| {}));
    assert_eq!(names(&mut f), ["check-secrets needs a look in dev-box", "check-secrets does not run in a chat"]);
    hooks(&mut f, settled());
    assert_eq!(names(&mut f), ["check-secrets does not run in a chat"]);
    told(&f);
    let open = Open::Hook("check-secrets".into());
    go(&mut f, Some(open));
    assert!(hook_up(&mut f, "check-secrets"));
    core(&mut f, well());
    nothing(&mut f);
}

/// A new core starts the chats of the last one again: until it has, one it
/// does not name yet is not taken for settled, nor told a second time.
#[gpui::test]
fn a_core_that_restarts_does_not_tell_again(cx: &mut TestAppContext) {
    let mut f = away_with(cx, start(json!({ "project": 1 })));
    notified(&mut f, "Hooks of site do not run");
    core(&mut f, json!({ "refused": [], "copies": [], "starting": true }));
    assert_eq!(names(&mut f), ["Hooks of site do not run"]);
    f.host.answer(cmd::CORE_TROUBLES, start(json!({ "project": 1 })));
    pass(&mut f, Duration::from_secs(60));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(names(&mut f), ["Hooks of site do not run"]);
    assert!(told(&f).is_empty(), "the same stretch");
    core(&mut f, well());
    nothing(&mut f);
}

fn power(f: &mut Fixture<'_>, refused: bool) {
    let state = json!({ "keepAwake": true, "holding": false, "awakeRefused": refused });
    assert!(f.mailbox.event(crate::status::event::POWER_STATE, state));
    f.cx.run_until_parked();
}

#[gpui::test]
fn an_awake_request_that_windows_refused_is_told_until_one_is_granted(cx: &mut TestAppContext) {
    let mut f = away_with(cx, well());
    power(&mut f, true);
    let open = notified(&mut f, "Windows does not keep the PC awake");
    leads(&mut f, &open);
    #[cfg(debug_assertions)]
    assert!(drawn(&mut f, "power-awake-refused"));
    // Without its core nothing is known of it.
    f.host.disconnect();
    let gone = CoreState { state: LinkState::Down, revision: 2, ..Default::default() };
    assert!(f.mailbox.event(crate::event::CORE_STATE, serde_json::to_value(gone).unwrap()));
    f.cx.run_until_parked();
    assert_eq!(names(&mut f).len(), 1);
    f.connect(3);
    power(&mut f, false);
    nothing(&mut f);
}

/// The core's files and the window's are one thing to the person: it ends when
/// both are saved again.
#[gpui::test]
fn files_that_cannot_be_saved_are_one_mark(cx: &mut TestAppContext) {
    let mut f = away_with(cx, well());
    let window = |f: &mut Fixture<'_>, stuck: bool| {
        assert!(f.mailbox.event(WINDOW_UNSAVED, json!({ "stuck": stuck })));
        f.cx.run_until_parked();
    };
    window(&mut f, true);
    let open = marked(&mut f, "Tonarius cannot save its settings");
    assert_eq!(open, Open::Settings(Page::Pc));
    leads(&mut f, &open);
    #[cfg(debug_assertions)]
    assert!(drawn(&mut f, "settings-unsaved"));
    core(&mut f, json!({ "refused": [], "copies": [], "unsaved": true }));
    assert_eq!(names(&mut f).len(), 1);
    window(&mut f, false);
    assert_eq!(names(&mut f).len(), 1, "the core's still are not");
    core(&mut f, well());
    nothing(&mut f);
    #[cfg(debug_assertions)]
    assert!(!drawn(&mut f, "settings-unsaved"));
}

/// It goes as soon as the core has read them.
#[gpui::test]
fn what_the_core_cannot_read_is_marked_and_named_in_settings(cx: &mut TestAppContext) {
    let mut f = away_with(cx, json!({ "refused": [], "copies": [], "unread": ["helpers.json"] }));
    let open = marked(&mut f, "Tonarius cannot read what it saved");
    assert_eq!(open, Open::Settings(Page::Pc));
    leads(&mut f, &open);
    #[cfg(debug_assertions)]
    assert!(drawn(&mut f, "settings-core-unread") && !drawn(&mut f, "settings-unsaved"));
    core(&mut f, well());
    nothing(&mut f);
    #[cfg(debug_assertions)]
    assert!(!drawn(&mut f, "settings-core-unread"));
}

/// A row of its own, which stands as long as the core that found it.
#[gpui::test]
fn what_the_core_found_damaged_is_marked_and_named_in_settings(cx: &mut TestAppContext) {
    let mut f = away_with(cx, json!({ "refused": [], "copies": [], "damaged": ["helpers.json"] }));
    let open = marked(&mut f, "What Tonarius saved was damaged");
    assert_eq!(open, Open::Settings(Page::Pc));
    leads(&mut f, &open);
    #[cfg(debug_assertions)]
    assert!(drawn(&mut f, "settings-core-damaged") && !drawn(&mut f, "settings-core-unread"));
    core(&mut f, json!({ "refused": [], "copies": [], "unread": ["chat-ties.json"], "damaged": ["helpers.json"] }));
    assert_eq!(names(&mut f).len(), 2);
    core(&mut f, well());
    nothing(&mut f);
}

#[gpui::test]
fn a_core_without_its_listener_is_marked(cx: &mut TestAppContext) {
    let mut f = away_with(cx, json!({ "refused": [], "copies": [], "hooksOff": true }));
    let open = marked(&mut f, "Sessions cannot reach Tonarius");
    assert_eq!(open, Open::Settings(Page::Updates));
    leads(&mut f, &open);
    #[cfg(debug_assertions)]
    assert!(drawn(&mut f, "settings-hooks-off"));
    // The next core listens.
    f.host.answer(cmd::CORE_TROUBLES, well());
    f.connect(2);
    nothing(&mut f);
}

fn overview(change: impl FnOnce(&mut Value)) -> Value {
    let mut all = calm();
    change(&mut all);
    all
}

fn library_is(f: &mut Fixture<'_>, now: Value) {
    f.host.answer(cmd::LIBRARY_OVERVIEW, now);
    pass(f, HOOKS_EVERY);
}

#[gpui::test]
fn a_library_folder_that_cannot_be_read_is_told_at_a_second_look(cx: &mut TestAppContext) {
    let mut f = away_with(cx, well());
    let broken = || overview(|o| o["sourceProblem"] = json!("C:\\lib cannot be read: access denied"));
    library_is(&mut f, broken());
    nothing(&mut f);
    f.host.answer(cmd::LIBRARY_OVERVIEW, calm());
    pass(&mut f, SECOND_LOOK);
    nothing(&mut f);
    library_is(&mut f, broken());
    pass(&mut f, SECOND_LOOK);
    let open = notified(&mut f, "The Library cannot be used");
    leads(&mut f, &open);
    f.escape();
    f.host.fail(cmd::LIBRARY_OVERVIEW, Some("the core is busy"));
    pass(&mut f, HOOKS_EVERY);
    assert_eq!(names(&mut f).len(), 1);
    f.host.fail(cmd::LIBRARY_OVERVIEW, None);
    library_is(&mut f, calm());
    nothing(&mut f);
}

/// An account whose hooks were never read holds back what there is to fix, and
/// not the folder: mended and gone again, that is news.
#[gpui::test]
fn an_account_that_does_not_read_silences_no_other_row_of_the_library(cx: &mut TestAppContext) {
    let mut f = away_as(cx, |host| {
        host.answer(cmd::CORE_TROUBLES, well());
        host.answer(cmd::EDIT_ACCOUNT_IDENTITY, json!({ "path": "", "id": "f00d:01" }));
        host.fail(cmd::ACCOUNT_HOOKS, Some("the core is busy"));
    });
    for round in 0..2 {
        library_is(&mut f, overview(|o| o["sourceProblem"] = json!("C:\\lib cannot be read: access denied")));
        pass(&mut f, SECOND_LOOK + NOTICE_AFTER);
        let titles: Vec<_> = told(&f).into_iter().map(|n| n.title).collect();
        assert_eq!(titles, ["The Library cannot be used"], "{round}");
        library_is(&mut f, calm());
        pass(&mut f, SECOND_LOOK);
        assert!(names(&mut f).iter().all(|name| name.ends_with("to fix in the Library")), "{:?}", names(&mut f));
    }
}

/// Tonarius and its core start again: a chat that has not started yet keeps its
/// name, and is not told of anew as it does.
#[gpui::test]
fn a_start_still_to_come_does_not_tell_again(cx: &mut TestAppContext) {
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = ["project:C:/work/site".to_owned()].into();
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::CORE_TROUBLES, json!({ "refused": [], "copies": [], "starting": true }));
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    assert_eq!(kept(&mut f), ["project:C:/work/site"]);
    core(&mut f, start(json!({ "project": 1 })));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!((names(&mut f), told(&f).len()), (vec!["Hooks of site do not run".to_owned()], 0));
    core(&mut f, well());
    assert_eq!(kept(&mut f), Vec::<String>::new());
}

/// The folder of the shared hooks is asked for apart from the overview: the
/// row goes with the answer that it reads, not at the next overview.
#[gpui::test]
fn a_hooks_folder_that_reads_again_is_settled_at_once(cx: &mut TestAppContext) {
    let mut f = away_with(cx, well());
    let mut unread = settled();
    unread["hooks"] = json!([]);
    unread["problem"] = json!("access denied");
    let hooks_are = |f: &mut Fixture<'_>, now: Value| {
        f.host.answer(cmd::LIBRARY_HOOKS, now);
        assert!(f.mailbox.event(crate::event::LIBRARY_HOOKS_TOLD, json!({ "id": "check-secrets" })));
        f.cx.run_until_parked();
    };
    hooks_are(&mut f, unread);
    pass(&mut f, SECOND_LOOK);
    assert_eq!(names(&mut f), ["1 to fix in the Library"]);
    hooks_are(&mut f, settled());
    nothing(&mut f);
}

/// The folder still does not read as Tonarius starts again: nothing is told anew.
/// Once it reads, what does not wait is settled.
#[gpui::test]
fn a_folder_unread_at_a_start_does_not_tell_again(cx: &mut TestAppContext) {
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = ["library", "fix"].map(String::from).into();
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_OVERVIEW, overview(|o| o["sourceProblem"] = json!("C:\\lib cannot be read: access denied")));
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    assert_eq!(kept(&mut f), ["fix", "library"], "before the second look");
    pass(&mut f, SECOND_LOOK + NOTICE_AFTER);
    assert_eq!((names(&mut f).len(), told(&f).len()), (1, 0));
    assert_eq!(kept(&mut f), ["fix", "library"]);
    library_is(&mut f, calm());
    assert_eq!(kept(&mut f), Vec::<String>::new());
}

#[gpui::test]
fn copies_that_wait_for_a_yes_are_marked(cx: &mut TestAppContext) {
    let waits =
        |o: &mut Value| o["removalConfirmation"] = json!({ "token": "t", "message": "The library folder is empty.\nreview: claude/work" });
    let mut f = away_with(cx, well());
    library_is(&mut f, overview(waits));
    let open = marked(&mut f, "Library asks before it takes copies out");
    leads(&mut f, &open);
    f.escape();
    // What the page is answered settles it with no look between.
    f.host.answer(cmd::LIBRARY_OVERVIEW, calm());
    f.library();
    nothing(&mut f);
}

#[gpui::test]
fn what_there_is_to_fix_is_counted_with_the_library_closed(cx: &mut TestAppContext) {
    let blank = |o: &mut Value| o["skills"][2]["problem"] = json!("The front matter has no description");
    let mut f = away_with(cx, well());
    library_is(&mut f, overview(blank));
    nothing(&mut f);
    pass(&mut f, SECOND_LOOK);
    let open = marked(&mut f, "1 to fix in the Library");
    leads(&mut f, &open);
    f.escape();
    // Settings that do not read: what is here is of before.
    library_is(&mut f, overview(|o| o["settingsUnread"] = json!(true)));
    assert_eq!(names(&mut f).len(), 1);
    // A remark is the page's alone, and settles the rest.
    library_is(&mut f, overview(|o| o["notRemoved"] = json!(["C:\\lib\\review: held open"])));
    nothing(&mut f);
    let lib = f.library();
    assert_eq!(lib.read_with(f.cx, |v, cx| v.to_fix(cx).len()), 1);
}

/// A core that restarts has the accounts' hooks read anew: until they are,
/// what was told of them stands, and what is settled elsewhere goes.
#[gpui::test]
fn hooks_that_do_not_read_after_a_restart_settle_nothing(cx: &mut TestAppContext) {
    let blank = |o: &mut Value| o["skills"][2]["problem"] = json!("The front matter has no description");
    for asked in [cmd::ACCOUNT_HOOKS, cmd::EDIT_ACCOUNT_IDENTITY] {
        let mut f = away_with(cx, well());
        f.host.answer(cmd::EDIT_ACCOUNT_IDENTITY, json!({ "path": "", "id": "f00d:01" }));
        let file = |error: Value| json!([{ "file": "settings.json", "revision": "r", "hooks": [], "error": error, "cut": false, "off": false, "willOverwriteOnSync": false }]);
        f.host.answer(cmd::ACCOUNT_HOOKS, file(json!("settings.json is not valid JSON")));
        library_is(&mut f, overview(blank));
        pass(&mut f, SECOND_LOOK);
        let count = |f: &mut Fixture<'_>| -> usize {
            let names = names(f);
            assert_eq!(names.len(), 1, "{names:?}");
            names[0].strip_suffix(" to fix in the Library").unwrap().parse().unwrap()
        };
        let all = count(&mut f);
        assert!(all > 1, "the skill and the hooks");
        f.host.fail(asked, Some("the core is busy"));
        f.connect(2);
        assert_eq!(count(&mut f), all, "{asked}");
        pass(&mut f, SECOND_LOOK);
        assert!(count(&mut f) >= all, "{asked}");
        // The skill is settled meanwhile, and the hooks are not.
        let unread = count(&mut f);
        f.host.fail(asked, Some("the file is in use"));
        pass(&mut f, HOOKS_EVERY);
        pass(&mut f, SECOND_LOOK);
        assert_eq!(count(&mut f), unread, "one reason in place of the other: {asked}");
        library_is(&mut f, calm());
        assert_eq!(count(&mut f), unread - 1, "{asked}");
        f.host.fail(asked, None);
        pass(&mut f, HOOKS_EVERY);
        assert_eq!(count(&mut f), all - 1, "{asked}");
        f.host.answer(cmd::ACCOUNT_HOOKS, file(Value::Null));
        pass(&mut f, HOOKS_EVERY);
        nothing(&mut f);
    }
}

/// A core older than the question: nothing waits, and all else is as it was.
#[gpui::test]
fn a_core_that_does_not_know_the_question_waits_for_nothing(cx: &mut TestAppContext) {
    let mut f = away_as(cx, |host| host.fail(cmd::CORE_TROUBLES, Some("unknown command: core_troubles")));
    assert!(f.mailbox.event(crate::status::event::POWER_STATE, json!({ "keepAwake": true, "holding": false })));
    pass(&mut f, HOOKS_EVERY);
    nothing(&mut f);
    assert!(told(&f).is_empty());
}

/// An environment's core tells nothing of This PC, by the wire's list nor past
/// it.
#[gpui::test]
fn an_environments_core_tells_nothing_of_it(cx: &mut TestAppContext) {
    let mut f = away_with(cx, well());
    let guest = FakeHost::new();
    guest.session_paths_as(crate::SessionPaths::GuestLinux(1));
    *guest.target.lock().unwrap() = crate::identity::Target::Docker(crate::identity::EnvironmentId::try_from("b".repeat(32)).unwrap());
    guest.answer(cmd::CORE_TROUBLES, json!({ "refused": [], "copies": [], "hooksOff": true, "unsaved": true, "unread": ["helpers.json"] }));
    f.mailbox.attachment(1, "guest".into(), guest.clone());
    f.cx.run_until_parked();
    let asked = f.host.calls_of(cmd::CORE_TROUBLES).len();
    for (event, payload) in [
        (CORE_TROUBLES, Value::Null),
        (WINDOW_UNSAVED, json!({ "stuck": true })),
        (crate::status::event::POWER_STATE, json!({ "keepAwake": true, "holding": false, "awakeRefused": true })),
    ] {
        f.mailbox.scoped_event(guest.binding(), event, payload, 256, || true);
        f.cx.run_until_parked();
    }
    nothing(&mut f);
    assert!(guest.calls_of(cmd::CORE_TROUBLES).is_empty(), "nor is it asked");
    assert_eq!(f.host.calls_of(cmd::CORE_TROUBLES).len(), asked);
}

/// The page in view with Tonarius in front is the notification.
#[gpui::test]
fn a_page_in_view_is_not_told_of(cx: &mut TestAppContext) {
    let mut f = away_with(cx, well());
    come_back(&mut f);
    go(&mut f, Some(Open::Account(Provider::Claude, "work".into())));
    f.show(Panel::Accounts);
    core(&mut f, json!({ "refused": [{ "provider": "claude", "name": "work", "reason": "Suspended." }], "copies": [] }));
    leave(&mut f);
    pass(&mut f, NOTICE_AFTER * 2);
    assert!(told(&f).is_empty());
    assert_eq!(names(&mut f).len(), 1);
}

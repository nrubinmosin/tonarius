//! What waits for the person is told outside its page: the chip's list, one
//! notification a stretch, and the way to the thing itself.

use super::*;
use crate::Host;
use crate::account_hooks::HookFile;
use crate::desktop::Notice;
use crate::shared_hooks::{Code, Contact, Environment, Folder, Last, Listing, Now, OnAway, SharedHook, Standing, There};
use crate::waits::{self, NOTICE_AFTER};

mod environments;
#[cfg(debug_assertions)]
mod unfinished;
mod updates;
mod within;

fn listing(change: impl FnOnce(&mut Vec<SharedHook>)) -> Value {
    let mut all: Listing = serde_json::from_value(crate::library::demo::shared::waiting(true)).unwrap();
    // check-secrets changed in the folder, guard-main without its program,
    // log-turns not approved yet.
    change(&mut all.hooks);
    serde_json::to_value(all).unwrap()
}

fn only(name: &'static str) -> Value {
    listing(|hooks| hooks.retain(|h| h.name == name))
}

fn settled() -> Value {
    listing(|hooks| {
        hooks.truncate(1);
        hooks[0].folder = Some(Folder::Same);
    })
}

const BY_HAND: There = There::Told { code: Code::Changed { file: HookFile::Settings } };

/// One hook, ticked for an account of dev-box as well, where it stands so.
fn in_box(there: There, change: impl FnOnce(&mut SharedHook)) -> Value {
    let mut all: Listing = serde_json::from_value(settled()).unwrap();
    all.environments = vec![Environment { id: "b".repeat(32), name: "dev-box".into(), contact: Contact::Here, accounts: vec![] }];
    all.hooks[0].away = vec![OnAway { environment: "b".repeat(32), account: "claude/box".into(), ticked: true, there }];
    change(&mut all.hooks[0]);
    serde_json::to_value(all).unwrap()
}

/// The demo's Library with nothing to fix in it.
fn calm() -> Value {
    let mut all = demo::overview();
    for kind in ["instructions", "skills"] {
        for item in all[kind].as_array_mut().unwrap() {
            item["problem"] = Value::Null;
        }
    }
    all
}

/// The window in the background, its core answering with `hooks`.
fn away(cx: &mut TestAppContext, hooks: Value) -> Fixture<'_> {
    away_as(cx, |host| host.answer(cmd::LIBRARY_HOOKS, hooks))
}

fn away_as(cx: &mut TestAppContext, first: impl FnOnce(&FakeHost)) -> Fixture<'_> {
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        first(host);
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&crate::demo::chats_state(2, true)));
    });
    leave(&mut f);
    f
}

fn leave(f: &mut Fixture<'_>) {
    f.cx.deactivate_window();
    f.cx.run_until_parked();
}

fn come_back(f: &mut Fixture<'_>) {
    f.cx.update(|window, _| window.activate_window());
    f.cx.run_until_parked();
}

fn pass(f: &mut Fixture<'_>, time: Duration) {
    f.cx.executor().advance_clock(time);
    f.cx.run_until_parked();
}

/// The hooks as the core has them from now on, and the window's next look.
fn hooks(f: &mut Fixture<'_>, now: Value) {
    f.host.answer(cmd::LIBRARY_HOOKS, now);
    pass(f, crate::library::signal::HOOKS_EVERY);
}

fn names(f: &mut Fixture<'_>) -> Vec<String> {
    f.cx.update(|_, cx| waits::entity(cx).read(cx).in_order().iter().map(|w| w.name.clone()).collect())
}

fn told(f: &Fixture<'_>) -> Vec<Notice> {
    std::mem::take(&mut *f.host.desktop.notices.lock().unwrap())
}

fn go(f: &mut Fixture<'_>, open: Option<waits::Open>) {
    // As the host answers a click on a notification.
    assert!(f.mailbox.request(crate::desktop::Request::Open(open.expect("a way in"))));
    f.cx.run_until_parked();
}

#[gpui::test]
fn a_hook_changed_in_the_folder_is_told_once_until_it_is_settled(cx: &mut TestAppContext) {
    let mut f = away(cx, settled());
    assert_eq!(names(&mut f), Vec::<String>::new());
    hooks(&mut f, only("check-secrets"));
    assert_eq!(names(&mut f), ["check-secrets changed in the folder"], "the chip has it at once");
    assert!(told(&f).is_empty(), "not before it has waited");
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].title, "check-secrets changed in the folder");
    assert_eq!(notices[0].body, "The version you approved keeps running.");
    // Changed again, and later gone: the same stretch.
    hooks(
        &mut f,
        listing(|hooks| {
            hooks.truncate(1);
            hooks[0].folder = Some(Folder::Gone);
        }),
    );
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(names(&mut f), ["check-secrets is gone from the folder"]);
    assert!(told(&f).is_empty(), "one notification a stretch");
    // The click leads to its page.
    go(&mut f, notices[0].open.clone());
    assert!(f.cx.update(|_, cx| super::super::hook_open("check-secrets", cx)));
    f.escape();
    // Settled, the mark goes; waiting again is news again.
    hooks(&mut f, settled());
    assert_eq!(names(&mut f), Vec::<String>::new());
    hooks(&mut f, only("check-secrets"));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
}

#[gpui::test]
fn a_hook_that_is_not_approved_is_told_and_its_approval_clears_it(cx: &mut TestAppContext) {
    let mut f = away(cx, only("log-turns"));
    assert_eq!(names(&mut f), ["log-turns is not approved yet"]);
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].body.as_str()), (1, "It runs in no session until you let it run."));
    // The Library's own list has it as well.
    let library = f.library();
    let fix = library.read_with(f.cx, |v, cx| v.to_fix(cx));
    assert!(fix.iter().any(|(name, text)| name == "log-turns" && text.starts_with("Not approved yet.")), "{fix:?}");
    // What the page is answered settles it at once, with no look between.
    f.host.answer(cmd::LIBRARY_HOOK_PUT_BACK, settled());
    let asked = f.calls(cmd::LIBRARY_HOOKS).len();
    library.update(f.cx, |v, cx| v.put_back_shared("log-turns", cx));
    f.cx.run_until_parked();
    assert_eq!(names(&mut f), Vec::<String>::new());
    assert_eq!(f.calls(cmd::LIBRARY_HOOKS).len(), asked);
}

/// In front the chip is in view; what still waits is told as Tonarius leaves.
#[gpui::test]
fn nothing_is_told_in_front_nor_once_the_page_was_open(cx: &mut TestAppContext) {
    let mut f = away(cx, settled());
    come_back(&mut f);
    hooks(&mut f, only("check-secrets"));
    pass(&mut f, NOTICE_AFTER);
    assert!(told(&f).is_empty(), "in front");
    leave(&mut f);
    assert_eq!(told(&f).len(), 1, "it came due meanwhile");
    hooks(&mut f, settled());
    come_back(&mut f);
    hooks(&mut f, only("check-secrets"));
    go(&mut f, Some(waits::Open::Hook("check-secrets".into())));
    f.escape();
    leave(&mut f);
    pass(&mut f, NOTICE_AFTER * 2);
    assert!(told(&f).is_empty(), "its page was open");
    assert_eq!(names(&mut f).len(), 1, "and the mark stands until it is settled");
}

#[gpui::test]
fn things_due_together_share_one_notification_that_leads_to_the_list(cx: &mut TestAppContext) {
    let mut f = away(cx, listing(|_| {}));
    assert_eq!(names(&mut f)[0], "guard-main does not run", "what does not run first");
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].title.as_str()), (1, "3 things to settle"));
    go(&mut f, notices[0].open.clone());
    assert!(f.cx.update(|_, cx| waits::entity(cx).read(cx).listed()));
    // Nothing left to list takes it down.
    hooks(&mut f, settled());
    assert!(!f.cx.update(|_, cx| waits::entity(cx).read(cx).listed()));
}

#[gpui::test]
fn review_waits_as_one_thing_with_its_own_notification(cx: &mut TestAppContext) {
    let mut f = away(cx, settled());
    let pending = |f: &mut Fixture<'_>, n: usize| {
        assert!(f.mailbox.event(crate::event::LIBRARY_INCOMING, json!({ "pending": n })));
        f.cx.run_until_parked();
    };
    pending(&mut f, 2);
    pending(&mut f, 3);
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].title.as_str(), notices[0].body.as_str()), (1, "Library review", "3 items waiting in Tonarius."));
    assert_eq!(notices[0].open, Some(waits::Open::Review));
    pending(&mut f, 0);
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// A listing without the folder, an older core that knows no such question
/// and one that is gone tell nothing new: what was told last stands.
#[gpui::test]
fn a_source_that_cannot_be_read_keeps_what_waits(cx: &mut TestAppContext) {
    let mut f = away(cx, listing(|_| {}));
    pass(&mut f, NOTICE_AFTER);
    told(&f);
    let before = names(&mut f);
    let mut unread = settled();
    unread["hooks"] = json!([]);
    unread["problem"] = json!("access denied");
    hooks(&mut f, unread);
    assert_eq!(names(&mut f)[..before.len()], before, "beside the folder itself");
    f.host.fail(cmd::LIBRARY_HOOKS, Some("unknown command: library_hooks"));
    pass(&mut f, crate::library::signal::HOOKS_EVERY * 2);
    assert_eq!(names(&mut f)[..before.len()], before);
    f.host.fail(cmd::LIBRARY_HOOKS, None);
    hooks(&mut f, listing(|_| {}));
    pass(&mut f, NOTICE_AFTER);
    assert!(told(&f).is_empty(), "still the same stretch");
}

/// A core older than the question: no chip, no notification, and the rest of
/// the window as it was.
#[gpui::test]
fn an_older_core_waits_for_nothing(cx: &mut TestAppContext) {
    let mut f = away_as(cx, |host| host.fail(cmd::LIBRARY_HOOKS, Some("unknown command: library_hooks")));
    leave(&mut f);
    pass(&mut f, crate::library::signal::HOOKS_EVERY);
    assert_eq!(names(&mut f), Vec::<String>::new());
    assert!(told(&f).is_empty());
}

#[gpui::test]
fn an_answer_older_than_the_pages_says_nothing(cx: &mut TestAppContext) {
    let mut f = away(cx, only("check-secrets"));
    let library = f.library();
    f.host.defer(cmd::LIBRARY_HOOKS);
    pass(&mut f, crate::library::signal::HOOKS_EVERY);
    f.host.answer(cmd::LIBRARY_HOOK_PUT_BACK, settled());
    library.update(f.cx, |v, cx| v.put_back_shared("check-secrets", cx));
    f.cx.run_until_parked();
    assert_eq!(names(&mut f), Vec::<String>::new());
    while f.host.resolve(cmd::LIBRARY_HOOKS, Ok(only("check-secrets"))) {}
    f.cx.run_until_parked();
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// Another run of Tonarius, with the state the first one kept.
#[gpui::test]
fn a_new_start_does_not_tell_again(cx: &mut TestAppContext) {
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = ["hook:check-secrets", "hook:settled-since", "newer:thing"].map(String::from).into();
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::LIBRARY_HOOKS, only("check-secrets"));
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(names(&mut f), ["check-secrets changed in the folder"]);
    assert!(told(&f).is_empty());
    let kept = f.view.read_with(f.cx, |v, cx| v.models().workspace.read(cx).state.waits_told.clone());
    assert_eq!(kept.into_iter().collect::<Vec<_>>(), ["hook:check-secrets", "newer:thing"], "what is settled goes");
}

/// An environment's core is not one of This PC's: none of its events puts a
/// wait here, by the wire's list nor past it.
#[gpui::test]
fn an_environment_puts_nothing_on_this_pcs_list(cx: &mut TestAppContext) {
    let mut f = away(cx, settled());
    let guest = FakeHost::new();
    guest.session_paths_as(crate::SessionPaths::GuestLinux(1));
    *guest.target.lock().unwrap() = crate::identity::Target::Docker(crate::identity::EnvironmentId::try_from("b".repeat(32)).unwrap());
    guest.answer(cmd::LIBRARY_HOOKS, listing(|_| {}));
    guest.answer(cmd::LIBRARY_PENDING, json!({ "pending": 4 }));
    f.mailbox.attachment(1, "guest".into(), guest.clone());
    f.cx.run_until_parked();
    let asked = f.calls(cmd::LIBRARY_HOOKS).len();
    let held = json!({ "id": "c".repeat(32), "name": "dev-box", "question": { "environment": "b".repeat(32), "id": "c".repeat(32),
        "image": "postgres:17", "target": "db", "command": [], "entrypoint": [], "fields": ["Uses the host's network"] } });
    for (event, payload) in [
        (crate::event::LIBRARY_HOOKS_TOLD, json!({ "id": "b".repeat(32) })),
        (crate::event::LIBRARY_INCOMING, json!({ "pending": 4 })),
        (crate::event::DOCKER_HELD, held),
    ] {
        assert!(!crate::guest_wire::valid_event(event, &payload, 16384), "{event}");
        f.mailbox.scoped_event(guest.binding(), event, payload, 256, || true);
        f.cx.run_until_parked();
    }
    pass(&mut f, crate::library::signal::HOOKS_EVERY);
    assert_eq!(names(&mut f), Vec::<String>::new());
    assert!(told(&f).is_empty());
    assert!(guest.calls_of(cmd::LIBRARY_HOOKS).is_empty(), "nor is it asked");
    assert_eq!(f.calls(cmd::LIBRARY_HOOKS).len(), asked + 1, "its event makes This PC's core look at nothing");
}

fn hook_up(f: &mut Fixture<'_>, name: &str) -> bool {
    f.cx.update(|_, cx| super::super::hook_open(name, cx))
}

fn listed(f: &mut Fixture<'_>) -> bool {
    f.cx.update(|_, cx| waits::entity(cx).read(cx).listed())
}

fn kept(f: &mut Fixture<'_>) -> Vec<String> {
    let told = f.view.read_with(f.cx, |v, cx| v.models().workspace.read(cx).state.waits_told.clone());
    told.into_iter().collect()
}

/// Text not saved stays as it was, with no question put over it.
#[gpui::test]
fn a_click_leaves_text_not_saved_where_it_is(cx: &mut TestAppContext) {
    let mut f = away(cx, only("check-secrets"));
    come_back(&mut f);
    let lib = f.library();
    f.select(&lib, Sel::Skill("review".into()));
    let doc = lib.read_with(f.cx, |v, _| v.editor.clone().unwrap());
    let state = doc.read_with(f.cx, |d, _| d.state.clone());
    state.update_in(f.cx, |s, window, cx| s.set_value("Not saved.", window, cx));
    f.cx.run_until_parked();
    assert!(doc.read_with(f.cx, |d, cx| d.dirty(cx)));
    go(&mut f, Some(waits::Open::Hook("check-secrets".into())));
    assert_eq!(lib.read_with(f.cx, |v, _| v.selected.clone()), Some(Sel::Skill("review".into())));
    assert!(doc.read_with(f.cx, |d, cx| d.dirty(cx)), "the text is still there");
    assert!(!hook_up(&mut f, "check-secrets"));
    assert!(kept(&mut f).is_empty(), "nor is the page taken for seen");
    for open in [waits::Open::List, waits::Open::Review] {
        go(&mut f, Some(open));
        assert!(!listed(&mut f) && !f.cx.update(|_, cx| super::super::review_open(cx)));
        assert!(doc.read_with(f.cx, |d, cx| d.dirty(cx)) && !lib.read_with(f.cx, |v, _| v.asking()));
    }
}

/// What is over the Library's page goes for a click: the list comes up at the
/// first, and a hook's page is in view, not behind a form.
#[gpui::test]
fn a_click_takes_down_what_is_over_the_library(cx: &mut TestAppContext) {
    let mut f = away(cx, listing(|_| {}));
    come_back(&mut f);
    let lib = f.library();
    let sheet = |f: &mut Fixture<'_>| lib.update(f.cx, |v, cx| v.show_layout_problems(cx));
    let form = |f: &mut Fixture<'_>| {
        assert!(lib.update_in(f.cx, |v, window, cx| v.drive_shared("add", "", window, cx)));
        f.cx.run_until_parked();
    };
    let to = |name: &str| Some(waits::Open::Hook(name.into()));
    f.cx.update(super::super::open_review);
    f.cx.run_until_parked();
    go(&mut f, to("check-secrets"));
    assert!(hook_up(&mut f, "check-secrets"), "over Review");
    sheet(&mut f);
    assert!(!hook_up(&mut f, "check-secrets"), "behind a sheet");
    go(&mut f, to("guard-main"));
    assert!(hook_up(&mut f, "guard-main"));
    form(&mut f);
    assert!(!hook_up(&mut f, "guard-main"), "behind a form");
    go(&mut f, to("log-turns"));
    assert!(hook_up(&mut f, "log-turns"));
    // A form with something in it stays, and is not the page.
    form(&mut f);
    assert!(lib.update_in(f.cx, |v, window, cx| v.drive_shared("text", "exit 0", window, cx)));
    go(&mut f, to("check-secrets"));
    assert!(!hook_up(&mut f, "check-secrets") && !hook_up(&mut f, "log-turns"));
    assert_eq!(lib.read_with(f.cx, |v, cx| v.shared_up(cx).0), Some("form"));
}

#[gpui::test]
fn the_list_comes_up_at_the_first_click_over_review_and_a_sheet(cx: &mut TestAppContext) {
    for review in [true, false] {
        let mut f = away(cx, listing(|_| {}));
        come_back(&mut f);
        let lib = f.library();
        match review {
            true => f.cx.update(super::super::open_review),
            false => lib.update(f.cx, |v, cx| v.show_layout_problems(cx)),
        }
        f.cx.run_until_parked();
        go(&mut f, Some(waits::Open::List));
        assert!(listed(&mut f), "review: {review}");
        assert!(!f.cx.update(|_, cx| super::super::shown(cx).is_some()));
        f.cx.update(|_, cx| waits::entity(cx).update(cx, |w, cx| w.show_list(false, cx)));
    }
}

/// A page left open says nothing of what came after Tonarius went to the
/// background: it is told, and the page has it.
#[gpui::test]
fn a_page_left_open_is_not_seen_from_the_background(cx: &mut TestAppContext) {
    let mut f = away(cx, settled());
    come_back(&mut f);
    go(&mut f, Some(waits::Open::Hook("check-secrets".into())));
    assert!(hook_up(&mut f, "check-secrets"));
    leave(&mut f);
    hooks(&mut f, only("check-secrets"));
    let lib = f.library();
    assert_eq!(lib.read_with(f.cx, |v, cx| v.shared_folder("check-secrets", cx)), Some(Folder::Changed), "the page shows it");
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
    // In front with the page in view, the next one is seen.
    hooks(&mut f, settled());
    come_back(&mut f);
    hooks(&mut f, only("check-secrets"));
    leave(&mut f);
    pass(&mut f, NOTICE_AFTER * 2);
    assert!(told(&f).is_empty());
}

/// The hook's page behind a sheet, in front, as the hook changes.
fn behind_a_sheet(cx: &mut TestAppContext) -> Fixture<'_> {
    let mut f = away(cx, settled());
    come_back(&mut f);
    go(&mut f, Some(waits::Open::Hook("check-secrets".into())));
    let lib = f.library();
    lib.update(f.cx, |v, cx| v.show_layout_problems(cx));
    f.cx.run_until_parked();
    hooks(&mut f, only("check-secrets"));
    f
}

#[gpui::test]
fn a_page_behind_a_sheet_is_not_seen(cx: &mut TestAppContext) {
    let mut f = behind_a_sheet(cx);
    leave(&mut f);
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
}

#[gpui::test]
fn a_page_is_seen_once_the_sheet_over_it_is_gone(cx: &mut TestAppContext) {
    let mut f = behind_a_sheet(cx);
    f.escape();
    assert!(hook_up(&mut f, "check-secrets"));
    leave(&mut f);
    pass(&mut f, NOTICE_AFTER * 2);
    assert!(told(&f).is_empty());
}

/// The hook is asked for once more as its notification comes due.
#[gpui::test]
fn a_change_undone_meanwhile_is_not_told(cx: &mut TestAppContext) {
    let mut f = away(cx, only("check-secrets"));
    f.host.answer(cmd::LIBRARY_HOOKS, settled());
    pass(&mut f, NOTICE_AFTER);
    assert!(told(&f).is_empty());
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// The core does not answer: what else is due waits for that once, and the
/// folder is asked about no more often than before.
#[gpui::test]
fn a_folder_that_does_not_read_holds_nothing_else_back(cx: &mut TestAppContext) {
    let mut f = away(cx, only("check-secrets"));
    f.host.fail(cmd::LIBRARY_HOOKS, Some("access denied"));
    let asked = f.calls(cmd::LIBRARY_HOOKS).len();
    pass(&mut f, Duration::from_secs(5));
    assert!(f.mailbox.event(crate::event::LIBRARY_INCOMING, json!({ "pending": 2 })));
    f.cx.run_until_parked();
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].title.as_str()), (1, "Library review"), "Review's own, on time");
    for _ in 0..8 {
        pass(&mut f, NOTICE_AFTER);
    }
    assert_eq!(f.calls(cmd::LIBRARY_HOOKS).len(), asked + 1, "once ahead of the notification");
    assert!(told(&f).is_empty(), "nor is the hook told of unseen");
    // It reads again: told at the next look.
    f.host.fail(cmd::LIBRARY_HOOKS, None);
    hooks(&mut f, only("check-secrets"));
    assert_eq!(told(&f).len(), 1);
}

/// An answer that never comes holds the rest back for ten seconds, once.
#[gpui::test]
fn an_answer_that_does_not_come_is_waited_for_once(cx: &mut TestAppContext) {
    let mut f = away(cx, only("check-secrets"));
    assert!(f.mailbox.event(crate::event::LIBRARY_INCOMING, json!({ "pending": 2 })));
    f.cx.run_until_parked();
    f.host.defer(cmd::LIBRARY_HOOKS);
    pass(&mut f, NOTICE_AFTER);
    assert!(told(&f).is_empty(), "they are to share one");
    pass(&mut f, Duration::from_secs(10));
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].title.as_str()), (1, "Library review"));
}

fn busy() -> Value {
    use crate::shared_hooks::Standing;
    let why = "the settings of work are being changed by another program; try again";
    listing(|hooks| {
        hooks.truncate(1);
        hooks[0].folder = Some(Folder::Same);
        hooks[0].accounts[0].standing = Standing::Failed { why: why.into() };
    })
}

/// A file that another program has for a moment is no news: only one that
/// still cannot be read at a second look is.
#[gpui::test]
fn a_file_being_written_is_told_only_at_a_second_look(cx: &mut TestAppContext) {
    let second = crate::library::signal::SECOND_LOOK;
    let mut f = away(cx, busy());
    assert_eq!(names(&mut f), Vec::<String>::new(), "not on the chip either");
    f.host.answer(cmd::LIBRARY_HOOKS, settled());
    pass(&mut f, second);
    assert_eq!(names(&mut f), Vec::<String>::new());
    hooks(&mut f, busy());
    pass(&mut f, second);
    assert_eq!(names(&mut f), ["check-secrets needs a look"]);
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
}

/// A look that fails for a moment takes nothing down that waited before.
#[gpui::test]
fn what_waited_before_stands_while_a_file_is_being_written(cx: &mut TestAppContext) {
    let mut f = away(cx, only("check-secrets"));
    pass(&mut f, NOTICE_AFTER);
    told(&f);
    // Right after the window's next look.
    f.host.answer(cmd::LIBRARY_HOOKS, busy());
    pass(&mut f, crate::library::signal::HOOKS_EVERY - NOTICE_AFTER);
    assert_eq!(names(&mut f), ["check-secrets changed in the folder"]);
    pass(&mut f, crate::library::signal::SECOND_LOOK);
    pass(&mut f, NOTICE_AFTER);
    assert!(told(&f).is_empty(), "the same stretch");
}

/// The folder cannot be read as Tonarius starts: what it told before is kept.
#[gpui::test]
fn an_unreadable_folder_at_a_start_does_not_tell_again(cx: &mut TestAppContext) {
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = ["hook:check-secrets".to_owned()].into();
    let mut unread = settled();
    unread["hooks"] = json!([]);
    unread["problem"] = json!("access denied");
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::LIBRARY_HOOKS, unread);
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(kept(&mut f), ["hook:check-secrets"]);
    hooks(&mut f, only("check-secrets"));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(names(&mut f), ["check-secrets changed in the folder"]);
    assert!(told(&f).is_empty());
}

/// Told while an update holds the chat list: kept once it takes changes.
#[gpui::test]
fn what_is_told_while_the_list_is_frozen_is_kept_after(cx: &mut TestAppContext) {
    let mut f = away(cx, only("check-secrets"));
    let ws = f.view.read_with(f.cx, |v, _| v.models().workspace.clone());
    ws.update(f.cx, |w, cx| w.freeze(cx));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
    assert_eq!(kept(&mut f), Vec::<String>::new());
    ws.update(f.cx, |w, cx| w.thaw(cx));
    pass(&mut f, Duration::from_secs(5));
    assert_eq!(kept(&mut f), ["hook:check-secrets"]);
}

/// Seen before the chat list is read: kept once it is.
#[gpui::test]
fn what_is_seen_before_the_list_is_read_is_kept_after(cx: &mut TestAppContext) {
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, only("check-secrets"));
        host.defer(crate::cmd::WINDOW_STATE);
    });
    come_back(&mut f);
    go(&mut f, Some(waits::Open::Hook("check-secrets".into())));
    assert!(hook_up(&mut f, "check-secrets"));
    assert!(f.host.resolve(crate::cmd::WINDOW_STATE, Ok(crate::demo::kept(&crate::demo::chats_state(2, true)))));
    pass(&mut f, Duration::from_secs(5));
    assert_eq!(kept(&mut f), ["hook:check-secrets"]);
}

/// What This PC's core says of an environment is told with its name.
#[gpui::test]
fn a_hook_changed_by_hand_in_an_environment_is_told(cx: &mut TestAppContext) {
    let mut f = away(cx, in_box(BY_HAND, |_| {}));
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].body.as_str()), (1, "claude/box: Changed by hand."));
    assert_eq!(notices[0].title, "check-secrets needs a look in dev-box");
}

/// It may say in turn that the hook runs and that it does not, as often as it
/// likes: one notification in half an hour.
#[gpui::test]
fn a_hook_in_an_environment_cannot_flood_the_desktop(cx: &mut TestAppContext) {
    let mut f = away(cx, settled());
    let mut notices = 0;
    // Five minutes to each look.
    for _ in 0..3 {
        hooks(&mut f, in_box(BY_HAND, |_| {}));
        assert_eq!(names(&mut f), ["check-secrets needs a look in dev-box"]);
        pass(&mut f, NOTICE_AFTER);
        notices += told(&f).len();
        hooks(&mut f, in_box(There::Told { code: Code::Runs }, |_| {}));
        assert_eq!((names(&mut f), kept(&mut f)), (vec![], vec![]));
    }
    assert_eq!(notices, 1);
    hooks(&mut f, in_box(BY_HAND, |_| {}));
    pass(&mut f, NOTICE_AFTER * 2);
    assert_eq!(told(&f).len(), 1, "and one more after it");
}

/// The hook's fault on This PC is another, told whatever was told of an
/// environment, and neither settles the other's.
#[gpui::test]
fn a_hooks_fault_in_an_environment_hides_none_of_this_pcs(cx: &mut TestAppContext) {
    let mut f = away(cx, in_box(BY_HAND, |_| {}));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
    let there = format!("hook-in:{}:check-secrets", "b".repeat(32));
    assert_eq!(kept(&mut f), std::slice::from_ref(&there));
    let by_hand = |hook: &mut SharedHook| {
        hook.accounts[0].standing = Standing::Changed { file: HookFile::Settings, revision: None, named: vec![] };
    };
    hooks(&mut f, in_box(BY_HAND, by_hand));
    assert_eq!(names(&mut f), ["check-secrets needs a look", "check-secrets needs a look in dev-box"]);
    pass(&mut f, NOTICE_AFTER);
    let notices = told(&f);
    assert_eq!((notices.len(), notices[0].body.as_str()), (1, "claude/work: Changed by hand."));
    assert_eq!(kept(&mut f), [there, "hook:check-secrets".into()], "This PC's is kept as ever");
    hooks(&mut f, in_box(There::Told { code: Code::Runs }, by_hand));
    assert_eq!(kept(&mut f), ["hook:check-secrets"]);
}

/// One that does not answer has a row of its own and none for each hook. What
/// was told of a hook there is not told again once it does, nor after an answer
/// that leaves the environment out.
#[gpui::test]
fn an_environment_that_goes_silent_does_not_settle_its_hooks(cx: &mut TestAppContext) {
    let unsent = There::Unsent { now: Now::Nothing };
    let mut f = away(cx, in_box(unsent, |_| {}));
    pass(&mut f, crate::library::signal::SECOND_LOOK);
    pass(&mut f, NOTICE_AFTER);
    assert_eq!((names(&mut f).len(), told(&f).len()), (1, 1));
    let was = kept(&mut f);
    hooks(&mut f, in_box(There::Asleep { last: Last::default() }, |_| {}));
    assert_eq!((names(&mut f), kept(&mut f)), (vec![], was.clone()));
    hooks(&mut f, settled());
    assert_eq!((names(&mut f), kept(&mut f)), (vec![], was.clone()));
    for _ in 0..8 {
        hooks(&mut f, in_box(unsent, |_| {}));
    }
    assert_eq!((names(&mut f).len(), kept(&mut f)), (1, was));
    assert!(told(&f).is_empty(), "past the half hour too");
}

#[cfg(debug_assertions)]
#[gpui::test]
fn the_chip_goes_to_one_thing_and_lists_several(cx: &mut TestAppContext) {
    let click = |f: &mut Fixture<'_>, id: &'static str| {
        let at = f.cx.debug_bounds(id).unwrap_or_else(|| panic!("no {id} drawn")).center();
        f.cx.simulate_click(at, gpui::Modifiers::none());
        f.cx.run_until_parked();
    };
    let mut f = away(cx, only("check-secrets"));
    roomy(&mut f);
    f.cx.run_until_parked();
    click(&mut f, "status-waits");
    assert!(f.cx.update(|_, cx| super::super::hook_open("check-secrets", cx)));
    f.escape();
    hooks(&mut f, listing(|_| {}));
    click(&mut f, "status-waits");
    assert!(shown(f.cx, "waits-panel"));
    // Its own click takes the list down and leads on.
    click(&mut f, "waits-open-0");
    assert!(!shown(f.cx, "waits-panel"));
    assert!(f.cx.update(|_, cx| super::super::hook_open("guard-main", cx)));
    f.escape();
    hooks(&mut f, settled());
    assert!(!shown(f.cx, "status-waits"), "gone once nothing waits");
}

/// One button on every row, whatever it is of and wherever it leads: as wide
/// as the next.
#[cfg(debug_assertions)]
#[gpui::test]
fn every_row_of_the_list_has_the_same_button(cx: &mut TestAppContext) {
    let mut f = away_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, only("check-secrets"));
        host.answer(cmd::LIBRARY_PENDING, json!({ "pending": 3 }));
        let refused = json!([{ "provider": "claude", "name": "work", "reason": "Refused." }]);
        let starts = json!([{ "id": "c-codex", "folder": "C:/work/site", "project": 1 }]);
        host.answer(
            cmd::CORE_TROUBLES,
            json!({ "refused": refused, "copies": [], "starts": starts, "unsaved": true, "unread": ["helpers.json"], "hooksOff": true }),
        );
        host.answer(cmd::LIBRARY_OVERVIEW, demo::overview());
    });
    roomy(&mut f);
    f.cx.run_until_parked();
    let rows = names(&mut f);
    assert!(rows.len() >= 6, "{rows:?}");
    go(&mut f, Some(waits::Open::List));
    let wide = |f: &mut Fixture<'_>, i: usize| f.cx.debug_bounds(format!("waits-open-{i}").leak()).expect("drawn").size.width;
    let first = wide(&mut f, 0);
    for (i, name) in rows.iter().enumerate() {
        assert_eq!(wide(&mut f, i), first, "{name}");
    }
}

/// A hook whose file is being written holds back its own name alone.
#[gpui::test]
fn a_hook_that_cannot_be_told_holds_no_other_back(cx: &mut TestAppContext) {
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = ["hook:check-secrets", "hook:log-turns"].map(String::from).into();
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, busy());
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    assert_eq!(kept(&mut f), ["hook:check-secrets"]);
}

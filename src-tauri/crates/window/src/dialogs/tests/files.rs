//! A chat's request for one file (file.rs): who may ask and how often, what
//! allows it, and what the dialog says of how it ended.
#![cfg(debug_assertions)]

use super::*;
use crate::Host;
use crate::dialogs::file::{GAP, MISSED_IN, MISSES, NO_FIRST, NO_MOST, ask, sample, withdraw};
use crate::file_copy::wire::NotAsked;
use crate::file_copy::{Failure, File, LEAST_LEFT, Note, OFFERS, Outcome, PER_ENVIRONMENT, Refused, Request, Verdict};
use crate::waits::{self, Asked, Source};
use std::time::Duration;

/// Of the chats the environment has.
const CHATS: [&str; 5] = ["c-parser", "c-codex", "c-notes", "c-old", "c-extra"];

/// The window with the environment "work" linked, whose chats it knows.
pub(super) fn window(cx: &mut TestAppContext) -> (D<'_>, Arc<FakeHost>) {
    let mut d = open(cx);
    d.cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(620.)));
    d.cx.update(|window, _| window.activate_window());
    let guest = environment(&mut d, 1, "a", "work");
    (d, guest)
}

pub(super) fn environment(d: &mut D<'_>, n: u64, id: &str, name: &str) -> Arc<FakeHost> {
    let guest = FakeHost::new();
    guest.session_paths_as(crate::SessionPaths::GuestLinux(n));
    guest.reconnect(1);
    *guest.target.lock().unwrap() = crate::identity::Target::Docker(crate::identity::EnvironmentId::try_from(id.repeat(32)).unwrap());
    let mut state = crate::demo::chats_state(1, true);
    let mut extra = state.find("c-parser").unwrap().clone();
    extra.id = "c-extra".into();
    state.folders[0].chats.push(extra);
    guest.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    d.host.desktop.guests.lock().unwrap().get_or_insert_default().push(guest.clone());
    d.mailbox.attachment(n as usize, name.into(), guest.clone());
    d.settle();
    d.models.workspace.update(d.cx, |ws, cx| ws.seat_guest(&guest.binding().target, &state, cx));
    d.settle();
    guest
}

/// `which` of the demo's, by the `n`th chat.
pub(super) fn request(which: &str, n: usize) -> Request {
    Request { id: format!("{n:032x}"), chat: CHATS[n].into(), ..sample(which) }
}

pub(super) fn put(d: &mut D<'_>, guest: &Arc<FakeHost>, request: Request) -> Result<(), Refused> {
    let host: Arc<dyn Host> = guest.clone();
    let answer = d.cx.update(|_, cx| ask(&host, &guest.binding(), request, cx));
    d.settle();
    answer
}

/// Shift+Esc turns no file down, as it does no other request.
#[gpui::test]
fn shift_esc_leaves_a_file_request_as_it_is(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    assert_eq!(put(&mut d, &guest, request("", 0)), Ok(()));
    d.wait(600);
    d.click("request-card-look");
    assert_eq!(d.name(), Some("file-copy"));
    d.press("shift-escape");
    assert_eq!(d.name(), Some("file-copy"));
    assert!(verdicts(&guest).is_empty());
}

/// The same once the environment may ask again.
fn put_next(d: &mut D<'_>, guest: &Arc<FakeHost>, request: Request) -> Result<(), Refused> {
    d.wait(GAP.as_millis() as u64);
    put(d, guest, request)
}

fn take_back(d: &mut D<'_>, guest: &Arc<FakeHost>, n: usize) {
    let host: Arc<dyn Host> = guest.clone();
    d.cx.update(|_, cx| withdraw(&host, &guest.binding(), &format!("{n:032x}"), cx));
    d.settle();
}

fn verdicts(guest: &FakeHost) -> Vec<Verdict> {
    guest.files.lock().unwrap().iter().map(|(_, verdict)| *verdict).collect()
}

fn said(d: &mut D<'_>) -> Option<(&'static str, String)> {
    let Some(Dialog::File(v)) = d.dialog() else { panic!("a file is asked about") };
    v.read_with(d.cx, |v, _| v.said())
}

fn waiting(d: &mut D<'_>) -> usize {
    d.view.read_with(d.cx, |v, cx| v.dialogs.read(cx).waiting().len())
}

fn saved() -> Outcome {
    Outcome::Saved { folder: r"D:\Downloads".into(), name: "quarterly-summary (2).pdf".into() }
}

/// It opens nothing by itself, a click meant for what was there allows nothing,
/// and the dialog says how the copy ended.
#[gpui::test]
fn a_file_goes_by_an_explicit_click_and_the_dialog_says_how_it_ended(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let focused = d.cx.update(|window, cx| window.focused(cx));
    let asked = request("", 0);
    assert_eq!(put(&mut d, &guest, asked.clone()), Ok(()));
    d.wait(600);
    assert_eq!((d.name(), waiting(&mut d)), (None, 1));
    assert_eq!(d.cx.update(|window, cx| window.focused(cx)), focused);
    d.click("request-card-look");
    d.click("file-allow");
    assert!(verdicts(&guest).is_empty(), "it has just come up");
    d.wait(500);
    d.click("file-allow");
    assert_eq!(*guest.files.lock().unwrap(), vec![(asked, Verdict::Allowed)], "the very request that was shown");
    assert!(d.files_waits().is_empty(), "answered, it waits for nobody");
    for button in ["file-deny", "file-copy-close", "file-allow"] {
        d.click(button);
    }
    d.press("escape");
    assert_eq!((d.name(), said(&mut d)), (Some("file-copy"), None), "clicks meant for the request");
    guest.file_ends(saved());
    d.settle();
    assert_eq!(said(&mut d).unwrap().0, "The file is on this PC");
    d.host.answer(crate::cmd::OPEN_SESSION_FOLDER, Value::Null);
    for button in ["file-allow", "file-deny"] {
        d.click(button);
        assert_eq!(d.name(), Some("file-copy"), "a click meant for the request");
    }
    d.wait(500);
    d.click("file-allow");
    assert_eq!(d.calls(crate::cmd::OPEN_SESSION_FOLDER), vec![json!({ "path": r"D:\Downloads" })], "the folder, never the file");
    assert_eq!(d.name(), None);
    assert_eq!(verdicts(&guest), [Verdict::Allowed], "and no no after it");
    assert_eq!(d.told(), 1, "of the request alone: the dialog was there to say the rest");
    assert!(guest.calls_of(crate::cmd::OPEN_SESSION_FOLDER).is_empty(), "This PC opens it");
}

#[gpui::test]
fn a_folder_that_does_not_open_is_said(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    d.host.fail(crate::cmd::OPEN_SESSION_FOLDER, Some("folder does not exist"));
    put(&mut d, &guest, request("", 0)).unwrap();
    d.look();
    d.wait(500);
    d.click("file-allow");
    guest.file_ends(saved());
    d.settle();
    d.wait(500);
    assert!(!d.drawn("file-unopened"));
    d.click("file-allow");
    assert!(d.name() == Some("file-copy") && d.drawn("file-unopened"));
}

/// What is typed for a chat as it opens allows nothing; Tab, Tab, Enter does.
#[gpui::test]
fn a_file_is_answered_from_the_keyboard_by_the_rules_of_every_request(cx: &mut TestAppContext) {
    use crate::dialogs::keys::Stop;
    let (mut d, guest) = window(cx);
    put(&mut d, &guest, request("ask", 0)).unwrap();
    d.look();
    for key in ["tab", "tab", "enter", "space", "y"] {
        d.press(key);
        d.wait(200);
    }
    assert!(verdicts(&guest).is_empty() && d.name() == Some("file-copy"));
    d.wait(600);
    d.press("tab");
    assert_eq!(d.on_button(), Some(Stop::Deny));
    d.press("tab");
    assert_eq!(d.on_button(), Some(Stop::Allow));
    d.press("enter");
    assert!(verdicts(&guest).is_empty(), "too soon after the last key");
    d.wait(600);
    d.press("enter");
    assert_eq!(verdicts(&guest), [Verdict::Allowed]);
    guest.file_ends(Outcome::Copied);
    d.settle();
    d.wait(600);
    d.press("tab");
    d.press("tab");
    assert_eq!(d.on_button(), Some(Stop::Close), "there is no folder to show");
    d.press("enter");
    assert_eq!(d.name(), None);
}

/// The reason can be long: a yes waits until its end was in view.
#[gpui::test]
fn a_long_request_is_read_to_its_end_before_a_yes(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    d.cx.simulate_resize(gpui::size(gpui::px(683.), gpui::px(400.)));
    put(&mut d, &guest, request("long", 0)).unwrap();
    d.look();
    d.wait(500);
    assert!(d.drawn("file-more"));
    d.click("file-allow");
    assert!(verdicts(&guest).is_empty());
    d.press("end");
    d.wait(600);
    assert!(!d.drawn("file-more"));
    d.click("file-allow");
    assert_eq!(verdicts(&guest), [Verdict::Allowed]);
}

/// Each way a dialog goes is one no, after which the environment waits, twice as
/// long each time. A yes ends that; another environment never waited.
#[gpui::test]
fn after_a_no_the_environment_waits_longer_each_time(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let other = environment(&mut d, 2, "b", "docs");
    let deny: [fn(&mut D<'_>); 5] = [
        |d| d.click("file-deny"),
        |d| d.click("file-copy-close"),
        |d| d.press("escape"),
        |d| d.click("file-deny"),
        |d| d.click("file-deny"),
    ];
    let mut long = NO_FIRST;
    for (n, deny) in deny.into_iter().enumerate() {
        assert_eq!(put(&mut d, &guest, request("", 0)), Ok(()), "{n}");
        d.look();
        deny(&mut d);
        assert_eq!((d.name(), verdicts(&guest)), (None, vec![Verdict::Denied; n + 1]));
        // From another chat too: the environment may name any.
        assert_eq!(put(&mut d, &guest, request("ask", 1)), Err(Refused::AfterNo(long)));
        d.wait(long.as_millis() as u64 - 1);
        assert_eq!(put(&mut d, &guest, request("", 0)), Err(Refused::AfterNo(Duration::from_millis(1))));
        d.wait(1);
        long = (long * 2).min(NO_MOST);
    }
    assert_eq!(long, NO_MOST);
    assert_eq!(put(&mut d, &other, request("", 0)), Ok(()));
    take_back(&mut d, &other, 0);
    // A yes, and it starts anew.
    put_next(&mut d, &guest, request("", 0)).unwrap();
    d.look();
    d.wait(500);
    d.click("file-allow");
    guest.file_ends(saved());
    d.settle();
    d.wait(500);
    d.click("file-deny");
    put_next(&mut d, &guest, request("", 0)).unwrap();
    d.look();
    d.press("escape");
    assert_eq!(put(&mut d, &guest, request("", 0)), Err(Refused::AfterNo(NO_FIRST)));
}

#[gpui::test]
fn a_chat_has_one_open_and_an_environment_four(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    assert_eq!(put(&mut d, &guest, request("", 0)), Ok(()));
    assert_eq!(put(&mut d, &guest, request("ask", 0)), Err(Refused::Invalid), "the id of one that is open");
    assert_eq!(put(&mut d, &guest, Request { id: "9".repeat(32), ..request("ask", 0) }), Err(Refused::OneOpen));
    for n in 1..PER_ENVIRONMENT {
        assert_eq!(put_next(&mut d, &guest, request("", n)), Ok(()));
    }
    assert_eq!(put(&mut d, &guest, request("", 4)), Err(Refused::TooMany));
    // One that is copied counts until that has ended.
    d.look();
    d.wait(500);
    d.click("file-allow");
    assert_eq!(put(&mut d, &guest, request("", 4)), Err(Refused::TooMany));
    guest.file_ends(saved());
    d.settle();
    assert_eq!(put_next(&mut d, &guest, request("", 4)), Ok(()));
    assert_eq!(waiting(&mut d), PER_ENVIRONMENT);
    let other = environment(&mut d, 2, "b", "docs");
    assert_eq!(put(&mut d, &other, request("", 0)), Ok(()), "another has its own four");
}

/// Nothing of these comes before the person, nor counts as open.
#[gpui::test]
fn only_a_known_chat_of_a_linked_environment_may_ask(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let unknown = Request { chat: "c-gone".into(), ..request("", 0) };
    assert_eq!(put(&mut d, &guest, unknown), Err(Refused::UnknownChat));
    let long = Request { why: "x".repeat(501), ..request("", 0) };
    assert_eq!(put(&mut d, &guest, long), Err(Refused::Invalid));
    let native = d.host.clone();
    assert_eq!(put(&mut d, &native, request("", 0)), Err(Refused::NoLink), "a chat of This PC's has the files");
    // It came on a link that has been replaced since.
    let (host, before): (Arc<dyn Host>, _) = (guest.clone(), guest.binding());
    guest.session_paths_as(crate::SessionPaths::GuestLinux(1));
    guest.reconnect(7);
    assert_eq!(d.cx.update(|_, cx| ask(&host, &before, request("", 0), cx)), Err(Refused::NoLink));
    assert_eq!((waiting(&mut d), d.told()), (0, 0));
    assert!(verdicts(&guest).is_empty());
}

/// The chat is told that nobody answered, once; where the link is gone, nobody
/// is there to be told. The dialog says which it was.
#[gpui::test]
fn a_request_ends_with_its_time_and_with_its_link(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let short = |n| Request { left: Duration::from_millis(40), ..request("", n) };
    put(&mut d, &guest, short(0)).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    d.wait(1000);
    assert_eq!((waiting(&mut d), verdicts(&guest)), (0, vec![Verdict::Unanswered]));
    assert!(d.files_waits().is_empty());
    put_next(&mut d, &guest, Request { left: Duration::from_millis(400), ..request("", 0) }).unwrap();
    d.look();
    assert_eq!(d.name(), Some("file-copy"));
    std::thread::sleep(Duration::from_millis(450));
    d.wait(1000);
    assert!(said(&mut d).unwrap().1.contains("time ran out"));
    assert_eq!(verdicts(&guest), [Verdict::Unanswered; 2]);
    d.press("escape");
    assert_eq!(d.name(), Some("file-copy"), "what it says has just come");
    d.wait(500);
    d.press("escape");
    assert_eq!((d.name(), verdicts(&guest).len()), (None, 2), "and that is no no");
    assert_eq!(put_next(&mut d, &guest, request("", 0)), Ok(()), "nor has the environment to wait as after one");
    d.look();
    guest.reconnect(7);
    d.wait(1000);
    assert!(said(&mut d).unwrap().1.contains("lost the link"));
    assert!(!d.drawn("file-allow"));
    assert_eq!(verdicts(&guest).len(), 2);
}

#[gpui::test]
fn one_taken_back_goes_from_the_card_and_is_said_on_its_dialog(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    put(&mut d, &guest, request("", 0)).unwrap();
    take_back(&mut d, &guest, 0);
    assert_eq!((waiting(&mut d), d.name()), (0, None));
    put_next(&mut d, &guest, request("", 0)).unwrap();
    d.look();
    d.wait(500);
    take_back(&mut d, &guest, 0);
    assert!(said(&mut d).unwrap().1.contains("took it back"));
    d.wait(500);
    d.click("file-deny");
    assert!(verdicts(&guest).is_empty() && d.name().is_none());
    // After a yes the host says how it ended.
    put_next(&mut d, &guest, request("", 0)).unwrap();
    d.look();
    d.wait(500);
    d.click("file-allow");
    take_back(&mut d, &guest, 0);
    assert_eq!(said(&mut d), None);
    guest.file_ends(Outcome::Failed(Failure::Canceled));
    d.settle();
    assert_eq!(said(&mut d).unwrap().0, "Nothing was copied");
}

/// A copy that moves takes as long as it takes: only the host knows that it ended.
#[gpui::test]
fn a_slow_copy_is_on_its_way_until_the_host_says_its_end(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    put(&mut d, &guest, request("", 0)).unwrap();
    d.look();
    d.wait(500);
    d.click("file-allow");
    d.wait(30 * 60 * 1000);
    assert_eq!(said(&mut d), None);
    guest.file_ends(Outcome::Unsure);
    d.settle();
    assert!(said(&mut d).unwrap().0.contains("cannot tell"));
}

/// The environment sets the pace of a copy, and a helper's request has two
/// minutes: it can be taken up meanwhile, and so can anything else. How the copy
/// ended is then notified, in Tonarius's words.
#[gpui::test]
fn a_copy_under_way_holds_nobody(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let leave: [(fn(&mut D<'_>), Option<&str>); 5] = [
        (|d| d.click("file-deny"), None),
        (|d| d.click("file-copy-close"), None),
        (|d| d.press("escape"), None),
        (
            |d| {
                d.mailbox.event(crate::event::HELPER_APPROVAL, short("1"));
                d.settle();
                assert!(d.drawn("approval-behind"));
                d.show_it("approval-show");
            },
            Some("helper-approval"),
        ),
        (
            |d| {
                d.new_chat();
            },
            Some("new-chat"),
        ),
    ];
    let ends = [
        (saved(), "A file you allowed is on this PC"),
        (Outcome::Saved { folder: r"D:\Downloads".into(), name: "quarterly-summary (3).pdf".into() }, "A file you allowed is on this PC"),
        (Outcome::Failed(Failure::Changed), "A file you allowed was not copied"),
        (Outcome::Unsure, "Tonarius cannot tell if a file was copied"),
        (Outcome::Copied, "The environment has the copy you allowed"),
    ];
    for (n, ((leave, up), (how, title))) in leave.into_iter().zip(ends).enumerate() {
        put_next(&mut d, &guest, request("", 0)).unwrap();
        d.look();
        d.wait(500);
        d.click("file-allow");
        d.wait(500);
        leave(&mut d);
        assert_eq!(d.name(), up, "{n}");
        let told = d.told();
        guest.file_ends(how);
        d.settle();
        assert_eq!((d.name(), d.told()), (up, told + 1), "{n}: it takes no dialog's place");
        let notice = d.host.desktop.notices.lock().unwrap().last().unwrap().clone();
        assert_eq!(notice.title, format!("work · {title}"), "{n}");
        assert!(!notice.body.contains("quarterly"), "{n}: {}", notice.body);
        assert_eq!(notice.body.contains("took the name"), n == 1, "{n}: {}", notice.body);
        if up.is_some() {
            d.press("escape");
        }
        assert_eq!(d.name(), None, "{n}: nothing was under it");
    }
    assert_eq!(verdicts(&guest), [Verdict::Allowed; 5], "to leave is no no");
}

/// A copy fails as its environment stops, is linked anew or is removed, and a
/// notice of an origin that is gone is dropped: so it is This PC's, and its title
/// has the name the environment had.
#[gpui::test]
fn how_a_copy_ended_is_told_though_its_environment_is_gone(cx: &mut TestAppContext) {
    use crate::desktop::{Desktop, Notice};
    let (mut d, work) = window(cx);
    let (docs, site) = (environment(&mut d, 2, "b", "docs"), environment(&mut d, 3, "c", "site"));
    let gone: [(_, _, fn(&mut D<'_>, &FakeHost)); 3] = [
        ("work", work, |_, guest| guest.disconnect()),
        ("docs", docs, |_, guest| guest.reconnect(7)),
        ("site", site, |d, guest| {
            guest.disconnect();
            d.mailbox.removed(guest.binding().target);
        }),
    ];
    for (name, guest, goes) in gone {
        put(&mut d, &guest, request("", 0)).unwrap();
        d.look();
        d.wait(500);
        d.click("file-allow");
        d.wait(500);
        d.press("escape");
        assert_eq!((d.name(), verdicts(&guest)), (None, vec![Verdict::Allowed]), "{name}");
        let (told, before) = (d.told(), guest.binding());
        goes(&mut d, &guest);
        d.settle();
        d.host.notify(Notice { origin: before, ..Default::default() }).unwrap();
        assert_eq!(d.told(), told, "{name}: one of its own is dropped");
        guest.file_ends(Outcome::Failed(Failure::Link));
        d.settle();
        assert_eq!(d.told(), told + 1, "{name}");
        let notice = d.host.desktop.notices.lock().unwrap().last().unwrap().clone();
        assert_eq!((notice.origin, notice.chat_id), (d.host.binding(), None), "{name}");
        assert_eq!(notice.title, format!("{name} · A file you allowed was not copied"));
        assert!(notice.body.contains("lost the link"), "{name}: {}", notice.body);
    }
}

/// Its time runs out, and before the look at that, which comes each second, the
/// person presses a no or takes up something else: the chat hears of it all the
/// same, and of no no.
#[gpui::test]
fn one_that_lapsed_just_before_a_press_is_told(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let leave: [fn(&mut D<'_>); 4] = [
        |d| d.click("file-deny"),
        |d| d.click("file-copy-close"),
        |d| d.press("escape"),
        |d| {
            d.new_chat();
            d.press("escape");
        },
    ];
    for (n, leave) in leave.into_iter().enumerate() {
        put_next(&mut d, &guest, Request { left: Duration::from_millis(400), ..request("", 0) }).unwrap();
        d.look();
        assert_eq!(d.name(), Some("file-copy"), "{n}");
        std::thread::sleep(Duration::from_millis(450));
        leave(&mut d);
        assert_eq!((d.name(), verdicts(&guest)), (None, vec![Verdict::Unanswered; n + 1]), "{n}");
        d.wait(1000);
        assert_eq!(verdicts(&guest).len(), n + 1, "{n}: once");
    }
    assert_eq!(put_next(&mut d, &guest, request("", 0)), Ok(()), "nor has the environment to wait as after a no");
}

/// A guest that takes each back and asks anew brings a card, and two lines of the
/// log, once in `GAP`, over a new link too; and all that wait have one watch.
#[gpui::test]
fn an_environment_asks_no_faster_than_the_gap(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let other = environment(&mut d, 2, "b", "docs");
    put(&mut d, &guest, request("", 0)).unwrap();
    take_back(&mut d, &guest, 0);
    assert_eq!(put(&mut d, &guest, request("", 1)), Err(Refused::TooSoon(GAP)));
    assert_eq!(put(&mut d, &other, request("", 0)), Ok(()), "another has its own");
    d.wait(GAP.as_millis() as u64 - 1);
    guest.reconnect(7);
    assert_eq!(put(&mut d, &guest, request("", 1)), Err(Refused::TooSoon(Duration::from_millis(1))));
    d.wait(1);
    assert_eq!(put(&mut d, &guest, request("", 1)), Ok(()));
    put_next(&mut d, &guest, request("", 2)).unwrap();
    put_next(&mut d, &guest, request("", 3)).unwrap();
    assert_eq!(waiting(&mut d), 4);
    let looks = Rc::new(std::cell::Cell::new(0));
    let (layer, count) = (d.view.read_with(d.cx, |v, _| v.dialogs.clone()), looks.clone());
    d.cx.update(|_, cx| cx.observe(&layer, move |_, _| count.set(count.get() + 1)).detach());
    d.wait(1000);
    assert_eq!(looks.get(), 1, "one look a second, for all four");
}

/// While anything still goes by an id, no other request gets it, or what the host
/// keeps under it would be of another file. One of another id is looked after,
/// whatever the dialog that is up says.
#[gpui::test]
fn an_id_is_taken_till_nothing_goes_by_it(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    put(&mut d, &guest, request("", 0)).unwrap();
    d.look();
    take_back(&mut d, &guest, 0);
    assert!(said(&mut d).is_some());
    assert_eq!(put_next(&mut d, &guest, request("ask", 0)), Err(Refused::Invalid), "its dialog still says how it ended");
    let next = Request { id: "9".repeat(32), left: Duration::from_millis(400), ..request("ask", 0) };
    assert_eq!(put(&mut d, &guest, next), Ok(()));
    std::thread::sleep(Duration::from_millis(450));
    d.wait(1000);
    assert_eq!((waiting(&mut d), verdicts(&guest)), (0, vec![Verdict::Unanswered]));
    d.press("escape");
    assert_eq!(put_next(&mut d, &guest, request("", 0)), Ok(()), "gone with the dialog");
}

/// A copy runs on with no dialog up: it keeps its id, its chat's turn and its place until the host has its end.
#[gpui::test]
fn a_copy_without_an_end_keeps_its_place(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    put(&mut d, &guest, request("", 0)).unwrap();
    d.look();
    d.wait(500);
    d.click("file-allow");
    d.wait(500);
    let another = || Request { id: "9".repeat(32), ..request("ask", 0) };
    for up in [Some("file-copy"), None] {
        assert_eq!(d.name(), up);
        assert_eq!(put_next(&mut d, &guest, request("", 0)), Err(Refused::Invalid));
        assert_eq!(put(&mut d, &guest, another()), Err(Refused::OneOpen));
        d.press("escape");
    }
    for n in 1..PER_ENVIRONMENT {
        assert_eq!(put_next(&mut d, &guest, request("", n)), Ok(()));
    }
    assert_eq!(put_next(&mut d, &guest, request("", 4)), Err(Refused::TooMany));
    guest.file_ends(saved());
    d.settle();
    assert_eq!(put(&mut d, &guest, another()), Ok(()));
}

/// Its row, its card and its notification say Tonarius's words; the chat's name is
/// the window's own, and stands apart. Neither the file nor the reason is in the
/// notification, which comes once in 30 s of an environment.
#[gpui::test]
fn what_the_guest_says_is_not_among_tonarius_words(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    put(&mut d, &guest, request("", 0)).unwrap();
    put_next(&mut d, &guest, request("ask", 1)).unwrap();
    let name = d.models.workspace.read_with(d.cx, |w, _| w.state.find("c-parser").unwrap().name.clone());
    let rows = d.files_waits();
    let Asked::File { environment, id } = (match &rows[0].key {
        waits::Key::Asks { asked, who } => {
            assert_eq!(*who, name);
            asked.clone()
        }
        key => panic!("{key:?}"),
    }) else {
        panic!("a file's")
    };
    assert_eq!((environment, id), ("a".repeat(32), format!("{:032x}", 0)));
    assert!(rows[0].says.starts_with("In the environment work. ") && rows[0].says.contains("ten minutes"));
    let notices = d.host.desktop.notices.lock().unwrap().clone();
    assert_eq!(notices.len(), 1);
    let words: String = rows
        .iter()
        .map(|w| format!("{}{}{}", w.name, w.says, w.short))
        .chain([format!("{}{}", notices[0].title, notices[0].body)])
        .collect();
    for theirs in ["quarterly", "invoices", "summary you asked", name.as_str()] {
        assert!(!words.contains(theirs), "{theirs}: {words}");
    }
}

/// **Later** is for all of the same environment's, a helper's request among them,
/// and answers none.
#[gpui::test]
fn later_puts_an_environments_requests_aside_together(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    put(&mut d, &guest, request("", 0)).unwrap();
    d.mailbox.scoped_event(guest.binding(), crate::event::HELPER_APPROVAL, short("1"), 64, || true);
    d.mailbox.event(crate::event::HELPER_APPROVAL, short("2"));
    d.settle();
    d.wait(600);
    d.click("request-card-later");
    let carded = |d: &mut D<'_>| d.view.read_with(d.cx, |v, cx| v.dialogs.read(cx).carded().len());
    assert_eq!(carded(&mut d), 1, "This PC's is no part of the environment's");
    d.wait(600);
    d.click("request-card-later");
    assert_eq!((carded(&mut d), waiting(&mut d)), (0, 3));
    assert!(verdicts(&guest).is_empty());
}

/// Another dialog over it answers nothing.
#[gpui::test]
fn a_dialog_over_a_file_answers_nothing(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    put(&mut d, &guest, request("", 0)).unwrap();
    d.look();
    d.new_chat();
    assert_eq!((waiting(&mut d), verdicts(&guest).len()), (1, 0));
    assert!(d.drawn("file-behind"));
    d.show_it("file-show");
    assert_eq!(d.name(), Some("file-copy"));
    d.press("escape");
    assert_eq!((d.name(), verdicts(&guest)), (Some("new-chat"), vec![Verdict::Denied]), "it was under the request");
}

/// What is not a plain file says so before anything else.
#[gpui::test]
fn a_file_that_may_run_and_one_that_may_leave_are_warned_of(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let warned = ["program", "installer", "script", "macros", "page", "image", "dangerous", "unknown", "ask"];
    for (which, warned) in [("", false), ("unmarked", false)].into_iter().chain(warned.map(|which| (which, true))) {
        put_next(&mut d, &guest, request(which, 0)).unwrap();
        d.look();
        assert_eq!(d.drawn("file-warns"), warned, "{which}");
        assert!(d.drawn("file-why"));
        take_back(&mut d, &guest, 0);
        d.wait(500);
        d.press("escape");
        assert_eq!(d.name(), None);
    }
    assert!(matches!(sample("ask").file, File::FromPc(_)));
}

/// An offer as a guest's core sends it.
fn offer(n: usize, id: &str) -> Value {
    json!({ "id": id.repeat(32), "offer": {
        "chat": CHATS[n], "leftMs": 600_000, "why": "It is done.", "name": "summary.pdf", "size": 24, "sha256": "0f".repeat(32)
    } })
}

fn send(d: &mut D<'_>, guest: &Arc<FakeHost>, payload: Value) {
    assert!(crate::guest_wire::valid_event(crate::event::FILE_COPY, &payload, 64));
    d.mailbox.scoped_event(guest.binding(), crate::event::FILE_COPY, payload, 64, || true);
    d.settle();
}

/// The host's look at the oldest offer ends with a request, or with why there is none.
fn looked(d: &mut D<'_>, guest: &FakeHost, unfit: Option<&str>) {
    looked_as(d, guest, unfit.map(|why| NotAsked::Unfit(why.into())));
}

fn looked_as(d: &mut D<'_>, guest: &FakeHost, refused: Option<NotAsked>) {
    let (offer, told) = guest.looks.lock().unwrap().remove(0);
    let request = sample(if offer.to_pc() { "" } else { "ask" });
    let _ = told.send(refused.map_or(Ok(Request { id: offer.id, chat: offer.chat, why: offer.why, ..request }), Err));
    d.settle();
}

/// The same for a file of This PC's, by the `n`th chat.
fn wants(n: usize, id: &str) -> Value {
    json!({ "id": id.repeat(32), "wants": { "chat": CHATS[n], "leftMs": 600_000, "why": "For the totals.", "path": "Downloads/invoices.xlsx" } })
}

fn refused(guest: &FakeHost) -> Vec<(String, NotAsked)> {
    std::mem::take(&mut *guest.refused.lock().unwrap())
}

#[gpui::test]
fn an_offer_is_looked_at_and_then_put_to_the_person(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    send(&mut d, &guest, offer(0, "1"));
    assert_eq!((guest.looks.lock().unwrap().len(), waiting(&mut d)), (1, 0), "nobody is asked before This PC looked");
    // The same id again is no second request.
    send(&mut d, &guest, offer(0, "1"));
    assert_eq!(guest.looks.lock().unwrap().len(), 1);
    looked(&mut d, &guest, None);
    assert_eq!((waiting(&mut d), d.told()), (1, 1));
    send(&mut d, &guest, offer(0, "1"));
    assert_eq!(refused(&guest), [("1".repeat(32), NotAsked::Invalid)], "nor while it is open");
    send(&mut d, &guest, json!({ "id": "1".repeat(32) }));
    assert_eq!((waiting(&mut d), verdicts(&guest).len()), (0, 0), "taken back");
}

#[gpui::test]
fn a_chat_is_told_why_the_person_was_not_asked(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let mut stranger = offer(0, "1");
    stranger["offer"]["chat"] = json!("c-gone");
    send(&mut d, &guest, stranger);
    assert!(guest.looks.lock().unwrap().is_empty(), "This PC looks at nothing for a chat it does not know");
    assert_eq!(refused(&guest), [("1".repeat(32), NotAsked::UnknownChat)]);
    send(&mut d, &guest, offer(0, "2"));
    looked(&mut d, &guest, Some("No room."));
    assert_eq!(refused(&guest), [("2".repeat(32), NotAsked::Unfit("No room.".into()))]);
    d.wait(GAP.as_millis() as u64);
    send(&mut d, &guest, offer(0, "3"));
    looked(&mut d, &guest, None);
    send(&mut d, &guest, offer(0, "4"));
    assert_eq!(refused(&guest), [("4".repeat(32), NotAsked::OneOpen)]);
    d.look();
    d.press("escape");
    assert_eq!(verdicts(&guest), [Verdict::Denied]);
    send(&mut d, &guest, offer(1, "5"));
    assert!(matches!(refused(&guest)[..], [(_, NotAsked::AfterNo(1..=31))]));
    assert!(guest.looks.lock().unwrap().is_empty());
}

/// Two honest chats at once: the second waits, and neither hears of it.
#[gpui::test]
fn an_offer_just_after_another_waits_out_the_gap(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    send(&mut d, &guest, offer(0, "1"));
    send(&mut d, &guest, offer(1, "2"));
    looked(&mut d, &guest, None);
    assert_eq!((guest.looks.lock().unwrap().len(), waiting(&mut d)), (0, 1));
    d.wait(GAP.as_millis() as u64);
    looked(&mut d, &guest, None);
    assert_eq!((waiting(&mut d), refused(&guest).len()), (2, 0));
    // One taken back while it waits its turn is never looked at.
    send(&mut d, &guest, offer(2, "3"));
    send(&mut d, &guest, json!({ "id": "3".repeat(32) }));
    d.wait(GAP.as_millis() as u64);
    assert!(guest.looks.lock().unwrap().is_empty());
}

/// Asked and taken back over and over, or never reading what it is told, an
/// environment holds no more than its few places and looks no faster than its turn.
#[gpui::test]
fn a_flood_of_offers_is_bounded(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    *guest.deaf.lock().unwrap() = true;
    for n in 0..100 {
        let mut stranger = offer(0, "1");
        (stranger["id"], stranger["offer"]["chat"]) = (json!(format!("{n:032x}")), json!("c-gone"));
        let id = stranger["id"].clone();
        send(&mut d, &guest, stranger);
        // Taken back, its refusal still has a thread that waits for an answer.
        send(&mut d, &guest, json!({ "id": id }));
    }
    assert_eq!(refused(&guest).len(), OFFERS);
    let other = environment(&mut d, 2, "b", "other");
    for n in 0..20 {
        let id = json!(format!("{n:032x}"));
        let mut one = offer(0, "1");
        one["id"] = id.clone();
        send(&mut d, &other, one);
        send(&mut d, &other, json!({ "id": id }));
    }
    assert_eq!(other.looks.lock().unwrap().len(), 1, "one look in a turn");
}

/// This PC's core can be another while the environment's link stands: its chat
/// hears that the request is gone. Of a link that is gone nobody hears.
#[gpui::test]
fn a_request_lost_with_this_pcs_core_is_told(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    put(&mut d, &guest, request("", 0)).unwrap();
    *guest.coordinator.lock().unwrap() = Some(("b".repeat(32), 1));
    d.wait(1100);
    assert_eq!(waiting(&mut d), 0);
    assert_eq!(refused(&guest), [(format!("{:032x}", 0), NotAsked::Restarted)]);
    put_next(&mut d, &guest, request("", 0)).unwrap();
    guest.reconnect(2);
    d.wait(1100);
    assert_eq!((waiting(&mut d), refused(&guest).len()), (0, 0));
}

/// The same where the request had not come before the person yet.
#[gpui::test]
fn an_offer_lost_with_this_pcs_core_is_told(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let restart = |n| *guest.coordinator.lock().unwrap() = Some(("b".repeat(32), n));
    send(&mut d, &guest, offer(0, "1"));
    restart(1);
    looked(&mut d, &guest, None);
    assert_eq!(refused(&guest), [("1".repeat(32), NotAsked::Restarted)], "while This PC looked at it");
    send(&mut d, &guest, offer(1, "2"));
    assert!(guest.looks.lock().unwrap().is_empty());
    restart(2);
    d.wait(GAP.as_millis() as u64);
    assert_eq!(refused(&guest), [("2".repeat(32), NotAsked::Restarted)], "while it waited its turn");
    assert_eq!(waiting(&mut d), 0);
    send(&mut d, &guest, offer(1, "3"));
    guest.reconnect(2);
    d.wait(GAP.as_millis() as u64);
    assert!(refused(&guest).is_empty(), "its own link is gone, and with it whom to tell");
}

#[gpui::test]
fn an_offer_taken_back_while_this_pc_looks_is_put_to_nobody(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    send(&mut d, &guest, offer(0, "1"));
    send(&mut d, &guest, json!({ "id": "1".repeat(32) }));
    looked(&mut d, &guest, None);
    assert_eq!((waiting(&mut d), d.told(), refused(&guest).len()), (0, 0, 0));
    d.wait(GAP.as_millis() as u64);
    send(&mut d, &guest, offer(0, "1"));
    assert_eq!(guest.looks.lock().unwrap().len(), 1, "its place is free again");
}

/// What the host noted can hold a folder of the person's, and a dialog can stand
/// for hours after its request has ended.
#[gpui::test]
fn a_request_that_ended_holds_nothing_of_the_hosts(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let held = Arc::new(());
    put(&mut d, &guest, Request { note: Note::of(held.clone()), ..request("", 0) }).unwrap();
    d.look();
    assert_eq!(Arc::strong_count(&held), 2);
    take_back(&mut d, &guest, 0);
    assert!(said(&mut d).is_some());
    assert_eq!(Arc::strong_count(&held), 1);
}

#[gpui::test]
fn a_file_of_this_pcs_is_judged_before_anybody_is_asked(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    send(&mut d, &guest, wants(0, "1"));
    assert_eq!((waiting(&mut d), d.told()), (0, 0));
    let path = crate::file_copy::About::Wants { path: "Downloads/invoices.xlsx".into() };
    assert_eq!(guest.looks.lock().unwrap()[0].0.about, path);
    looked_as(&mut d, &guest, Some(NotAsked::Missed));
    assert_eq!((waiting(&mut d), d.told()), (0, 0));
    assert_eq!(refused(&guest), [("1".repeat(32), NotAsked::Missed)]);
    d.wait(GAP.as_millis() as u64);
    send(&mut d, &guest, wants(0, "2"));
    looked_as(&mut d, &guest, None);
    assert_eq!((waiting(&mut d), d.told()), (1, 1));
    let title = d.host.desktop.notices.lock().unwrap()[0].title.clone();
    assert!(title.contains("wants a copy of a file of this PC"), "{title}");
}

/// Files it cannot have, and files that are there and were asked for only to see
/// that: with five of these the environment names no more for the rest of ten minutes.
#[gpui::test]
fn an_environment_that_looks_for_files_rests(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let other = environment(&mut d, 2, "b", "docs");
    let gap = GAP.as_millis() as u64;
    let ways: [fn(&mut D<'_>, &Arc<FakeHost>); MISSES] = [
        |d, guest| looked_as(d, guest, Some(NotAsked::Missed)),
        |d, guest| looked_as(d, guest, Some(NotAsked::Missed)),
        |d, guest| {
            looked_as(d, guest, None);
            send(d, guest, json!({ "id": "1".repeat(32) }));
            assert_eq!(waiting(d), 0);
        },
        |d, guest| {
            looked_as(d, guest, None);
            d.look();
            send(d, guest, json!({ "id": "1".repeat(32) }));
            assert!(said(d).is_some());
            d.wait(500);
            d.press("escape");
        },
        |d, guest| {
            looked_as(d, guest, None);
            guest.reconnect(2);
            d.wait(1000);
            assert_eq!(waiting(d), 0);
        },
    ];
    for (n, way) in ways.into_iter().enumerate() {
        send(&mut d, &guest, wants(n % 2, "1"));
        assert_eq!(guest.looks.lock().unwrap().len(), 1, "{n}");
        way(&mut d, &guest);
        d.wait(gap);
    }
    refused(&guest);
    send(&mut d, &guest, wants(2, "2"));
    assert!(guest.looks.lock().unwrap().is_empty(), "nothing is looked at");
    let left = match &refused(&guest)[..] {
        [(_, NotAsked::Rests(left))] => *left,
        other => panic!("{other:?}"),
    };
    assert!(left > 0 && left < MISSED_IN.as_secs(), "{left}");
    // What it has for This PC, and another environment, have nothing to do with it.
    send(&mut d, &guest, offer(0, "3"));
    looked(&mut d, &guest, None);
    send(&mut d, &other, wants(0, "1"));
    assert_eq!(other.looks.lock().unwrap().len(), 1);
    d.wait(left * 1000);
    send(&mut d, &guest, wants(2, "4"));
    assert_eq!(guest.looks.lock().unwrap().len(), 1, "and then it may again");
}

/// How many requests of the window's environments count as misses.
pub(super) fn misses(d: &mut D<'_>) -> usize {
    d.view.read_with(d.cx, |v, cx| v.dialogs.read(cx).file_misses.values().map(|misses| misses.len()).sum())
}

/// By whatever way a request goes whose file is there, it counts as one whose file is
/// not, and until the person has it before them its chat hears the same.
#[gpui::test]
fn every_end_without_the_persons_word_is_a_miss(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let gap = GAP.as_millis() as u64;
    let missed = |id: &str| vec![(id.repeat(32), NotAsked::Missed)];
    // Taken back while This PC looks.
    send(&mut d, &guest, wants(0, "1"));
    send(&mut d, &guest, json!({ "id": "1".repeat(32) }));
    looked_as(&mut d, &guest, None);
    assert_eq!((misses(&mut d), waiting(&mut d), refused(&guest).len()), (1, 0, 0));
    // Its chat has another before the person by the end of the look.
    d.wait(gap);
    send(&mut d, &guest, wants(0, "2"));
    put_next(&mut d, &guest, request("", 0)).unwrap();
    looked_as(&mut d, &guest, None);
    assert_eq!((misses(&mut d), refused(&guest)), (2, missed("2")));
    take_back(&mut d, &guest, 0);
    assert_eq!(misses(&mut d), 2, "a file for This PC says nothing of it");
    // This PC's core is another by then.
    d.wait(gap);
    send(&mut d, &guest, wants(0, "3"));
    *guest.coordinator.lock().unwrap() = Some(("b".repeat(32), 1));
    looked_as(&mut d, &guest, None);
    assert_eq!((misses(&mut d), refused(&guest)), (3, missed("3")));
    // Its time runs out, on the card and on the dialog.
    let short = |n| Request { left: Duration::from_millis(400), ..request("ask", n) };
    put_next(&mut d, &guest, short(0)).unwrap();
    std::thread::sleep(Duration::from_millis(450));
    d.wait(1000);
    assert_eq!((misses(&mut d), verdicts(&guest)), (4, vec![Verdict::Unanswered]));
    put_next(&mut d, &guest, short(0)).unwrap();
    d.look();
    std::thread::sleep(Duration::from_millis(450));
    d.wait(1000);
    assert!(said(&mut d).is_some());
    assert_eq!((misses(&mut d), verdicts(&guest).len()), (MISSES, 2));
}

/// With less time than a person needs, a request would only be a way to have This PC look.
#[gpui::test]
fn a_time_too_short_to_read_in_is_refused_before_a_look(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    for left in [1, 1000, LEAST_LEFT.as_millis() as u64 - 1] {
        let (mut wish, mut has) = (wants(0, "1"), offer(0, "2"));
        (wish["wants"]["leftMs"], has["offer"]["leftMs"]) = (json!(left), json!(left));
        send(&mut d, &guest, wish);
        send(&mut d, &guest, has);
        assert!(guest.looks.lock().unwrap().is_empty(), "{left}");
        assert_eq!(refused(&guest), ["1", "2"].map(|id| (id.repeat(32), NotAsked::Invalid)));
    }
    assert_eq!(misses(&mut d), 0);
    send(&mut d, &guest, wants(0, "3"));
    assert_eq!(guest.looks.lock().unwrap().len(), 1, "nor did they take its turn");
}

/// What the person said themselves tells a chat no more than they chose to.
#[gpui::test]
fn an_answered_request_is_no_miss(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    for n in 0..MISSES + 1 {
        send(&mut d, &guest, wants(0, "1"));
        assert_eq!(guest.looks.lock().unwrap().len(), 1, "{n}");
        looked_as(&mut d, &guest, None);
        d.look();
        d.wait(500);
        d.click("file-allow");
        guest.file_ends(Outcome::Copied);
        d.settle();
        d.wait(500);
        d.press("escape");
        d.wait(GAP.as_millis() as u64);
    }
}

impl D<'_> {
    fn files_waits(&mut self) -> Vec<waits::Wait> {
        self.cx.update(|_, cx| waits::of(Source::Asks, cx))
    }

    fn told(&self) -> usize {
        self.host.desktop.notices.lock().unwrap().len()
    }
}

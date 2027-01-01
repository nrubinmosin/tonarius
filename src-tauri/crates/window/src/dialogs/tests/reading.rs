//! A request's time while the person reads it (reading.rs): what counts as
//! reading, and when it runs on.
#![cfg(debug_assertions)]

use super::cards::guest_asks;
use super::files::{misses, put, request, window as with_environment};
use super::*;
use crate::dialogs::file::GAP;
use crate::file_copy::{HOLDS, Request};
use crate::reading::{AHEAD, IDLE, LEAST, LONGEST, UNREAD};
use gpui::{Pixels, Point, ScrollDelta, ScrollEvent, point, px};
use std::time::Duration;

const S: fn(u64) -> Duration = Duration::from_secs;

fn request_up(cx: &mut TestAppContext, left_ms: u64) -> D<'_> {
    let mut d = open_as(cx, |host| host.answer(cmd::HELPER_APPROVAL_READING, json!({ "leftMs": (IDLE + S(60)).as_millis() as u64 })));
    d.cx.simulate_resize(gpui::size(px(1000.), px(620.)));
    d.cx.update(|window, _| window.activate_window());
    let mut ask = crate::dialogs::approval::sample(false);
    ask["leftMs"] = json!(left_ms);
    d.mailbox.event(crate::event::HELPER_APPROVAL, ask);
    d.settle();
    d.look();
    assert_eq!(d.name(), Some("helper-approval"));
    d
}

/// The words of reading its core had.
fn told(d: &D<'_>) -> usize {
    d.calls(cmd::HELPER_APPROVAL_READING).len()
}

fn stands(d: &mut D<'_>) -> bool {
    d.drawn("request-stands")
}

/// The time is `at` after the start, and the watch has looked.
fn ahead(d: &mut D<'_>, at: Duration) {
    AHEAD.set(at);
    d.wait(1000);
}

fn mouse_to(d: &mut D<'_>, at: Point<Pixels>) {
    d.cx.simulate_mouse_move(at, None, Modifiers::none());
    d.settle();
}

fn middle(d: &mut D<'_>, dialog: &'static str) -> Point<Pixels> {
    d.cx.debug_bounds(dialog).expect("the dialog is drawn").center()
}

fn left(d: &mut D<'_>) -> Duration {
    let Some(Dialog::HelperApproval(v)) = d.dialog() else { panic!("the request is up") };
    v.read_with(d.cx, |v, _| v.unanswered().expect("it is open").until()).saturating_duration_since(crate::reading::now())
}

/// The mouse moved, the wheel or a key in the dialog, with the window in front.
/// Neither that the dialog is up and has the focus, nor what happens beside it.
#[gpui::test]
fn only_what_is_done_in_the_dialog_is_reading(cx: &mut TestAppContext) {
    let mut d = request_up(cx, 120_000);
    let middle = middle(&mut d, "helper-approval");
    let (near, beside) = (middle + point(px(9.), px(0.)), point(px(3.), px(300.)));
    d.wait(5000);
    mouse_to(&mut d, middle);
    mouse_to(&mut d, middle);
    assert_eq!((told(&d), stands(&mut d)), (0, false), "it is up, and the mouse was over it already");
    mouse_to(&mut d, near);
    assert_eq!(d.calls(cmd::HELPER_APPROVAL_READING), vec![json!({ "id": "e".repeat(32) })]);
    assert!(stands(&mut d));
    mouse_to(&mut d, middle);
    d.press("tab");
    assert_eq!(told(&d), 1, "once in ten seconds");

    ahead(&mut d, S(11));
    mouse_to(&mut d, beside);
    mouse_to(&mut d, beside + point(px(9.), px(0.)));
    d.key_down("down", true);
    assert_eq!(told(&d), 1, "beside it, and a key that is held");
    d.press("down");
    assert_eq!(told(&d), 2);

    ahead(&mut d, S(22));
    let wheel = |position| ScrollEvent { position, delta: ScrollDelta::Lines(point(0., -1.)), ..Default::default() };
    d.cx.simulate_event(wheel(beside));
    d.settle();
    assert_eq!(told(&d), 2);
    d.cx.simulate_event(wheel(middle));
    d.settle();
    assert_eq!(told(&d), 3);

    ahead(&mut d, S(33));
    d.cx.deactivate_window();
    d.settle();
    mouse_to(&mut d, near);
    mouse_to(&mut d, middle);
    assert_eq!(told(&d), 3, "another window is in front");
    d.cx.update(|window, _| window.activate_window());
    d.settle();
    mouse_to(&mut d, near);
    assert_eq!(told(&d), 3, "where the mouse was as the window came back");
    mouse_to(&mut d, middle);
    assert_eq!(told(&d), 4);
    d.unanswered("reading answers nothing");
}

#[gpui::test]
fn two_minutes_after_the_last_act_the_time_runs_on(cx: &mut TestAppContext) {
    let mut d = request_up(cx, 60_000);
    d.press("down");
    assert!(stands(&mut d));
    ahead(&mut d, IDLE - S(10));
    assert_eq!((d.name(), stands(&mut d)), (Some("helper-approval"), true), "past the minute it had");
    ahead(&mut d, IDLE + S(10));
    assert_eq!((d.name(), stands(&mut d)), (Some("helper-approval"), false));
    assert!(left(&mut d) <= S(50));
    ahead(&mut d, IDLE + S(61));
    assert_eq!(d.name(), None);
}

/// A core from before this has no such word: the request ends when it says.
#[gpui::test]
fn the_time_stands_still_only_once_the_core_says_so(cx: &mut TestAppContext) {
    let mut d = request_up(cx, 60_000);
    d.host.fail(cmd::HELPER_APPROVAL_READING, Some("unknown command"));
    d.press("down");
    assert_eq!((told(&d), stands(&mut d)), (1, false));
    ahead(&mut d, S(61));
    assert_eq!(d.name(), None);
}

/// The word goes to the core that asks, and what a guest says of its time is
/// cut to this window's own limits.
#[gpui::test]
fn a_guests_longer_time_is_cut(cx: &mut TestAppContext) {
    let (mut d, guest) = with_environment(cx);
    guest.answer(cmd::HELPER_APPROVAL_READING, json!({ "leftMs": LONGEST.as_millis() as u64 }));
    guest_asks(&mut d, &guest, &"a".repeat(32), LONGEST.as_millis() as u64);
    d.look();
    assert!(left(&mut d) <= UNREAD);
    d.press("down");
    assert_eq!(guest.calls_of(cmd::HELPER_APPROVAL_READING), vec![json!({ "id": "a".repeat(32) })]);
    assert_eq!(told(&d), 0, "This PC's core heard nothing of it");
    assert!(stands(&mut d) && left(&mut d) <= IDLE + UNREAD);
    ahead(&mut d, IDLE + UNREAD + S(1));
    assert_eq!(d.name(), None);
}

fn held_up(cx: &mut TestAppContext, age: u64, says: Value) -> D<'_> {
    let mut d = open_as(cx, |host| host.answer(cmd::HELD_READING, says));
    d.cx.simulate_resize(gpui::size(px(1000.), px(620.)));
    d.cx.update(|window, _| window.activate_window());
    let mut ask = crate::dialogs::held::sample();
    ask["question"]["age"] = json!(age);
    d.mailbox.event(crate::event::DOCKER_HELD, ask);
    d.settle();
    d.look();
    assert_eq!(d.name(), Some("docker-held"));
    d
}

fn held_left(d: &mut D<'_>) -> Duration {
    let Some(Dialog::Held(v)) = d.dialog() else { panic!("the request is up") };
    v.read_with(d.cx, |v, _| v.unanswered().expect("it is open").left())
}

fn held_ended(d: &mut D<'_>) -> bool {
    let Some(Dialog::Held(v)) = d.dialog() else { panic!("the dialog stays and says so") };
    v.read_with(d.cx, |v, _| v.told())
}

#[gpui::test]
fn a_docker_request_waits_while_it_is_read(cx: &mut TestAppContext) {
    let mut d = held_up(cx, 540, json!({ "leftMs": (IDLE + S(60)).as_millis() as u64 }));
    assert!(!stands(&mut d) && held_left(&mut d) <= S(60));
    let middle = middle(&mut d, "docker-held");
    mouse_to(&mut d, middle);
    assert!(d.calls(cmd::HELD_READING).is_empty());
    mouse_to(&mut d, middle + point(px(9.), px(0.)));
    assert_eq!(d.calls(cmd::HELD_READING), vec![json!({ "environment": "a".repeat(32), "id": "c".repeat(32) })]);
    assert!(stands(&mut d));
    ahead(&mut d, S(100));
    assert!(stands(&mut d) && !held_ended(&mut d), "more than ten minutes after it came");
    // A dialog that takes its place gives it back with the time it had.
    let before = held_left(&mut d);
    d.drive("dialog", "new-chat");
    d.escape();
    d.look();
    assert!(held_left(&mut d) <= before && held_left(&mut d) + S(5) > before);
    ahead(&mut d, IDLE + S(10));
    assert!(!stands(&mut d) && !held_ended(&mut d));
    ahead(&mut d, IDLE + S(61));
    assert!(held_ended(&mut d));
    assert!(d.calls(cmd::HELD_ANSWER).is_empty());
}

/// Twenty-five minutes from when the proxy put it up, however long the window has
/// it, and whatever is said of its time.
#[gpui::test]
fn a_docker_request_that_is_read_ends_twenty_five_minutes_after_it_was_put(cx: &mut TestAppContext) {
    let mut d = held_up(cx, 540, json!({ "leftMs": LONGEST.as_millis() as u64 }));
    let end = LONGEST - S(540);
    for at in (0..end.as_secs() - 30).step_by(60) {
        ahead(&mut d, S(at));
        d.press("down");
        assert!(!held_ended(&mut d), "{at}");
        assert_eq!(stands(&mut d), end - S(at) > IDLE, "{at}");
    }
    ahead(&mut d, end + S(1));
    assert!(held_ended(&mut d));
}

/// Its proxy is from before the word, so the ten minutes run on, and the dialog
/// says nothing else.
#[gpui::test]
fn a_docker_request_of_an_older_proxy_keeps_ten_minutes(cx: &mut TestAppContext) {
    let mut d = held_up(cx, 0, Value::Null);
    d.press("down");
    assert_eq!((d.calls(cmd::HELD_READING).len(), stands(&mut d)), (1, false));
    ahead(&mut d, S(590));
    d.press("down");
    assert!(!held_ended(&mut d) && !stands(&mut d) && held_left(&mut d) <= S(10));
    ahead(&mut d, S(601));
    assert!(held_ended(&mut d));
}

/// Of a file the window has the only clock.
#[gpui::test]
fn a_file_waits_while_it_is_read_for_twenty_five_minutes(cx: &mut TestAppContext) {
    let (mut d, guest) = with_environment(cx);
    put(&mut d, &guest, Request { left: LONGEST, ..request("", 0) }).unwrap();
    d.look();
    let up = |d: &mut D<'_>| {
        let Some(Dialog::File(v)) = d.dialog() else { panic!("a file is asked about") };
        v.read_with(d.cx, |v, _| v.unanswered().is_some())
    };
    let middle = middle(&mut d, "file-copy");
    mouse_to(&mut d, middle);
    assert!(!stands(&mut d));
    let last = LONGEST - LEAST;
    for at in (0..=last.as_secs()).step_by(60) {
        ahead(&mut d, S(at));
        assert!(up(&mut d), "{at}");
        mouse_to(&mut d, middle + point(px((at % 120) as f32 / 10. + 3.), px(0.)));
        assert_eq!(stands(&mut d), LONGEST - S(at) > IDLE, "{at}: its last two minutes are counted down");
    }
    ahead(&mut d, LONGEST + S(1));
    assert!(!up(&mut d));
    assert_eq!(guest.files.lock().unwrap().len(), 1, "the chat is told that nobody answered");
}

/// Reading is no answer: a file of This PC's whose request ends so counts as a miss, once.
#[gpui::test]
fn a_file_that_was_read_and_not_answered_is_a_miss(cx: &mut TestAppContext) {
    let (mut d, guest) = with_environment(cx);
    put(&mut d, &guest, Request { left: LONGEST, ..request("ask", 0) }).unwrap();
    d.look();
    for minute in 0..=12 {
        ahead(&mut d, S(minute * 60));
        d.press("down");
        assert!(stands(&mut d), "{minute}");
        assert_eq!(misses(&mut d), 0, "{minute}: it is before the person");
    }
    for _ in 0..2 {
        ahead(&mut d, LONGEST + S(1));
        assert_eq!((misses(&mut d), guest.files.lock().unwrap().len()), (1, 1));
    }
}

/// The chat holds a file for so long and no longer: whoever reads on after that would
/// allow what nobody waits for. Unread it has ten minutes, however long the chat waits.
#[gpui::test]
fn a_file_that_is_read_ends_with_its_chats_waiting(cx: &mut TestAppContext) {
    let (mut d, guest) = with_environment(cx);
    let waiting = |d: &mut D<'_>| d.view.read_with(d.cx, |v, cx| v.dialogs.read(cx).waiting().len());
    put(&mut d, &guest, Request { left: LONGEST, ..request("", 0) }).unwrap();
    ahead(&mut d, HOLDS - S(5));
    assert_eq!(waiting(&mut d), 1);
    ahead(&mut d, HOLDS + S(1));
    assert_eq!((waiting(&mut d), guest.files.lock().unwrap().len()), (0, 1), "nobody read it");

    // Its window came back to it late.
    let from = HOLDS + S(60);
    ahead(&mut d, from);
    d.wait(GAP.as_millis() as u64);
    put(&mut d, &guest, Request { left: S(240), ..request("", 1) }).unwrap();
    d.look();
    for at in [0, 60, 120, 180, 230] {
        ahead(&mut d, from + S(at));
        d.press("down");
        assert_eq!(stands(&mut d), at < 120, "{at}: its last two minutes are counted down");
    }
    ahead(&mut d, from + S(241));
    assert_eq!(guest.files.lock().unwrap().len(), 2, "the chat is told that nobody answered");
}

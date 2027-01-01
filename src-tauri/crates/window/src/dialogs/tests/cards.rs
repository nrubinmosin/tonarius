//! The card a request shows as (card.rs), over a window in use: what it leaves
//! alone, when it takes a click, where it stands, and what becomes of a request
//! put aside.
#![cfg(debug_assertions)]

use super::*;
use crate::Host;
use crate::demo::TermDemo;
use crate::waits::{self, Asked, Key, Source};
use gpui::{Bounds, Pixels, Point, px};

/// Two chats side by side, the card's place over the right one, `c-codex`.
fn window(cx: &mut TestAppContext) -> D<'_> {
    let mut d = open_as(cx, |host| {
        host.answer(cmd::HELPER_APPROVAL_ANSWER, Value::Null);
        host.answer(cmd::HELD_ANSWER, Value::Null);
    });
    d.cx.simulate_resize(gpui::size(px(1000.), px(620.)));
    d.cx.update(|window, _| window.activate_window());
    d.settle();
    d
}

fn helper(id: &str, left_ms: u64) -> Value {
    let mut ask = short(id);
    ask["leftMs"] = json!(left_ms);
    ask
}

/// The environment's core has a request, by its whole id.
pub(super) fn guest_asks(d: &mut D<'_>, guest: &FakeHost, id: &str, left_ms: u64) {
    let mut ask = helper("0", left_ms);
    ask["id"] = json!(id);
    d.mailbox.scoped_event(guest.binding(), crate::event::HELPER_APPROVAL, ask, 64, || true);
    d.settle();
}

fn core(id: &str) -> Asked {
    Asked::Core { environment: None, id: id.repeat(32) }
}

impl D<'_> {
    fn asks(&mut self, ask: Value) {
        self.mailbox.event(crate::event::HELPER_APPROVAL, ask);
        self.settle();
    }

    fn holds(&mut self) {
        self.mailbox.event(crate::event::DOCKER_HELD, crate::dialogs::held::sample());
        self.settle();
    }

    fn over(&mut self, id: &str) {
        self.asks(json!({ "id": id.repeat(32) }));
    }

    fn shows(&mut self) -> Option<(Asked, usize)> {
        self.view.read_with(self.cx, |v, cx| v.corner.read(cx).shows())
    }

    fn card(&mut self) -> Bounds<Pixels> {
        assert!(self.shows().is_some(), "a card is up");
        self.cx.debug_bounds("request-card").expect("the card is drawn")
    }

    fn center(&mut self, selector: &'static str) -> Point<Pixels> {
        self.cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector} drawn")).center()
    }

    fn click_at(&mut self, at: Point<Pixels>) {
        self.cx.simulate_click(at, Modifiers::none());
        self.settle();
    }

    fn move_to(&mut self, at: Point<Pixels>) {
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.settle();
    }

    fn pane(&mut self, id: &str) -> Entity<crate::term::TermPane> {
        self.view.read_with(self.cx, |v, cx| v.board.read(cx).terminal_of(id)).expect("its terminal")
    }

    fn prints(&mut self, id: &str, text: &str) {
        assert!(self.host.output(id, text.as_bytes()));
        self.pane(id).read_with(self.cx, |p, _| p.parser().settle());
        self.cx.update(|window, _| window.refresh());
        self.settle();
    }

    /// A line begun in the prompt at the foot of the pane.
    fn prompts(&mut self, id: &str) {
        self.prints(id, &crate::demo::term_output(TermDemo::Prompt));
    }

    fn type_in(&mut self, id: &'static str) {
        let board = self.view.read_with(self.cx, |v, _| v.board.clone());
        self.cx.update(|window, cx| board.update(cx, |b, cx| b.focus_chat(id, window, cx)));
        self.settle();
        assert_eq!(self.typing_in().as_deref(), Some(id));
    }

    /// The chat whose terminal has the keyboard.
    fn typing_in(&mut self) -> Option<String> {
        ["c-parser", "c-codex"]
            .into_iter()
            .find(|id| {
                let pane = self.pane(id);
                self.cx.update(|window, cx| pane.read(cx).prompt(window).is_some_and(|p| p.typed.is_some()))
            })
            .map(str::to_owned)
    }

    fn typed(&self, id: &str) -> String {
        let sent = self.host.sends_of(crate::cmd::WRITE_SESSION);
        sent.iter().filter(|a| a["id"] == id).map(|a| a["data"].as_str().unwrap()).collect()
    }

    /// The prompt of that pane, from its first row to its last.
    fn prompt(&mut self, id: &str) -> std::ops::Range<Pixels> {
        self.prompt_of(id).expect("its prompt")
    }

    fn prompt_of(&mut self, id: &str) -> Option<std::ops::Range<Pixels>> {
        let pane = self.pane(id);
        self.cx.update(|window, cx| pane.read(cx).prompt(window)).map(|p| p.rows)
    }

    fn notices(&self) -> usize {
        self.host.desktop.notices.lock().unwrap().len()
    }

    fn asks_waits(&mut self) -> Vec<waits::Wait> {
        self.cx.update(|_, cx| waits::of(Source::Asks, cx))
    }
}

/// None of it takes a key or the keyboard, and what is typed all goes where it
/// was going.
#[gpui::test]
fn a_card_that_comes_moves_and_goes_leaves_the_typing_alone(cx: &mut TestAppContext) {
    let mut d = window(cx);
    d.type_in("c-codex");
    let focused = d.cx.update(|window, cx| window.focused(cx));
    d.press("a");
    d.asks(helper("1", 100_000));
    d.press("enter");
    let corner = d.card();
    d.wait(700);
    d.press("b");
    // The line typed in is under it now.
    d.prompts("c-codex");
    d.press("space");
    d.wait(500);
    assert!(d.card().bottom() <= d.prompt("c-codex").start && corner.bottom() > d.prompt("c-codex").start);
    d.press("c");
    d.press("escape");
    d.over("1");
    assert_eq!(d.shows(), None);
    d.press("tab");
    assert_eq!(d.cx.update(|window, cx| window.focused(cx)), focused);
    assert_eq!(d.typed("c-codex"), "a\rb c\x1b\t");
    assert!(d.calls(cmd::HELPER_APPROVAL_ANSWER).is_empty() && d.name().is_none());
}

/// A click on its way to the terminal as the card comes, changes, moves or is
/// uncovered reaches the terminal, and presses neither button.
#[gpui::test]
fn a_click_meant_for_what_was_there_presses_nothing(cx: &mut TestAppContext) {
    let mut d = window(cx);
    let quiet = |d: &mut D<'_>, why: &str| {
        for button in ["request-card-look", "request-card-later"] {
            d.type_in("c-parser");
            let at = d.center(button);
            d.click_at(at);
            assert!(d.name().is_none() && d.shows().is_some(), "{why}: {button}");
            assert_eq!(d.typing_in().as_deref(), Some("c-codex"), "{why}: the terminal has the click");
        }
        // Down before it takes clicks, up after.
        let at = d.center("request-card-look");
        d.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        d.wait(600);
        d.cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        d.settle();
        assert_eq!(d.name(), None, "{why}: begun before");
        d.move_to(gpui::point(px(300.), px(300.)));
    };
    d.asks(helper("1", 100_000));
    quiet(&mut d, "it comes");
    d.asks(helper("2", 50_000));
    for _ in 0..50 {
        if d.shows() == Some((core("2"), 1)) {
            break;
        }
        d.wait(50);
    }
    assert_eq!(d.shows(), Some((core("2"), 1)));
    quiet(&mut d, "it changes");
    d.wait(500);
    d.over("2");
    assert_eq!(d.shows(), Some((core("1"), 0)));
    quiet(&mut d, "the one before went");
    d.drive("dialog", "new-chat");
    d.wait(600);
    d.escape();
    quiet(&mut d, "it is uncovered");
    d.prompts("c-codex");
    let before = d.card();
    for _ in 0..60 {
        d.wait(50);
        if d.card() != before {
            break;
        }
    }
    assert!(d.card().bottom() < before.bottom());
    quiet(&mut d, "it moves");
    d.wait(1000);
    d.cx.simulate_resize(gpui::size(px(1000.), px(600.)));
    d.settle();
    quiet(&mut d, "the board's edge moves it");
    d.wait(1500);
    // Then it takes one, and the keyboard stays with the terminal.
    d.type_in("c-parser");
    let at = d.center("request-card-look");
    d.cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    d.settle();
    assert_eq!(d.typing_in().as_deref(), Some("c-parser"), "pressed, not let go of");
    let away = gpui::point(px(300.), px(300.));
    d.move_to(away);
    d.cx.simulate_mouse_up(away, MouseButton::Left, Modifiers::none());
    d.settle();
    assert_eq!(d.name(), None);
    d.click("request-card-later");
    assert_eq!((d.shows(), d.typing_in().as_deref()), (None, Some("c-parser")));
    d.asks(helper("4", 10_000));
    d.wait(500);
    d.click("request-card-look");
    assert_eq!(d.name(), Some("helper-approval"));
    d.escape();
    assert_eq!(d.calls(cmd::HELPER_APPROVAL_ANSWER), vec![json!({ "id": "4".repeat(32), "allow": false })]);
    assert_eq!(d.typing_in().as_deref(), Some("c-parser"));
}

/// However many an environment sends, it is one card of one size, This PC's
/// requests are on it first, and a click counts for the one that was read there.
#[gpui::test]
fn a_flood_is_one_card_that_holds_still_under_the_pointer(cx: &mut TestAppContext) {
    let mut d = window(cx);
    let guest = attached_guest(&mut d);
    d.asks(helper("f", 100_000));
    let one = d.card();
    d.wait(500);
    let look = d.center("request-card-look");
    d.move_to(look);
    for n in 0..40 {
        guest_asks(&mut d, &guest, &format!("{n:032x}"), 90_000 - n * 1000);
    }
    d.holds();
    d.wait(1000);
    let most = crate::dialogs::approval::PER_TARGET;
    assert_eq!(d.shows(), Some((core("f"), most + 1)));
    assert_eq!(d.card().bottom_right(), one.bottom_right());
    assert_eq!(d.center("request-card-look"), look);
    d.click_at(look);
    d.escape();
    assert_eq!(d.calls(cmd::HELPER_APPROVAL_ANSWER), vec![json!({ "id": "f".repeat(32), "allow": false })]);
    // Docker's is This PC's too, however long it still has.
    assert_eq!(d.shows(), Some((Asked::Docker("c".repeat(32)), most)));
    d.wait(500);
    d.click("request-card-later");
    let environment = Some("a".repeat(32));
    let first = Asked::Core { environment, id: format!("{:032x}", most - 1) };
    assert_eq!(d.shows(), Some((first, most - 1)), "Later was for that one alone");
    // Here it is for all of theirs.
    d.wait(500);
    d.click("request-card-later");
    assert_eq!(d.shows(), None);
    assert_eq!(d.asks_waits().len(), most);
    assert!(guest.calls_of(cmd::HELPER_APPROVAL_ANSWER).is_empty() && d.calls(cmd::HELD_ANSWER).is_empty());
}

/// Each new one lapses sooner than all before it, faster than the card is armed
/// after a change: it takes clicks all the same, and This PC's gets on it.
#[gpui::test]
fn a_flood_of_ever_shorter_ones_keeps_the_card_usable(cx: &mut TestAppContext) {
    let mut d = window(cx);
    let guest = attached_guest(&mut d);
    let mut left = 100_000;
    let mut next = |d: &mut D<'_>| {
        left -= 1000;
        // The one before is withdrawn, so that the core's limit is not reached.
        let (id, gone) = (format!("{left:032x}"), format!("{:032x}", left + 5000));
        guest_asks(d, &guest, &id, left);
        d.mailbox.scoped_event(guest.binding(), crate::event::HELPER_APPROVAL, json!({ "id": gone }), 64, || true);
        d.wait(200);
    };
    guest_asks(&mut d, &guest, &"f".repeat(32), 110_000);
    let (first, _) = d.shows().unwrap();
    (0..3).for_each(|_| next(&mut d));
    assert_eq!(d.shows().unwrap().0, first);
    // This PC's has the longest time of all.
    d.asks(helper("1", 115_000));
    (0..9).for_each(|_| next(&mut d));
    assert_eq!(d.shows().unwrap().0, core("1"));
    (0..3).for_each(|_| next(&mut d));
    d.click("request-card-look");
    assert_eq!(d.name(), Some("helper-approval"));
    d.escape();
    assert_eq!(d.calls(cmd::HELPER_APPROVAL_ANSWER), vec![json!({ "id": "1".repeat(32), "allow": false })]);
}

/// Later says nothing of a request that was behind an environment's: This PC's
/// has its own card next.
#[gpui::test]
fn later_at_an_environments_request_leaves_this_pcs(cx: &mut TestAppContext) {
    let mut d = window(cx);
    let guest = attached_guest(&mut d);
    guest_asks(&mut d, &guest, &"1".repeat(32), 50_000);
    guest_asks(&mut d, &guest, &"2".repeat(32), 60_000);
    d.wait(500);
    d.asks(helper("3", 100_000));
    assert_eq!(d.shows().unwrap().1, 2, "it has just come");
    d.click("request-card-later");
    assert_eq!(d.shows(), Some((core("3"), 0)));
    d.wait(500);
    d.holds();
    d.click("request-card-later");
    assert_eq!(d.shows(), Some((Asked::Docker("c".repeat(32)), 0)));
    assert_eq!(d.asks_waits().len(), 3);
}

/// It goes with its request, however that ends.
#[gpui::test]
fn a_card_goes_with_its_request(cx: &mut TestAppContext) {
    let mut d = window(cx);
    // Out of time.
    d.asks(helper("1", 3000));
    assert!(d.shows().is_some());
    std::thread::sleep(std::time::Duration::from_millis(3050));
    d.wait(1000);
    assert_eq!((d.shows(), d.asks_waits().len()), (None, 0));
    // Withdrawn, or answered in another window: the next is on it.
    d.asks(helper("2", 50_000));
    d.asks(helper("3", 60_000));
    assert_eq!(d.shows(), Some((core("2"), 1)));
    d.over("2");
    assert_eq!((d.shows(), d.asks_waits().len()), (Some((core("3"), 0)), 1));
    d.over("3");
    assert_eq!((d.shows(), d.asks_waits().len()), (None, 0));
    // Docker's too.
    d.holds();
    assert_eq!(d.shows(), Some((Asked::Docker("c".repeat(32)), 0)));
    d.mailbox.event(crate::event::DOCKER_HELD, json!({ "id": "c".repeat(32) }));
    d.settle();
    assert_eq!(d.shows(), None);
    assert!(d.calls(cmd::HELPER_APPROVAL_ANSWER).is_empty() && d.calls(cmd::HELD_ANSWER).is_empty());
}

/// Later answers nothing: the request is in the status bar's list with its
/// time, a new one shows a card of its own, and "Look at it" there leads to it.
#[gpui::test]
fn one_put_aside_waits_in_the_list(cx: &mut TestAppContext) {
    let mut d = window(cx);
    d.asks(helper("1", 100_000));
    let mut settings = crate::dialogs::approval::settings_sample();
    settings["id"] = json!("2".repeat(32));
    d.asks(settings);
    d.holds();
    d.wait(500);
    assert_eq!(d.shows(), Some((core("1"), 2)));
    d.click("request-card-later");
    assert_eq!(d.shows(), Some((Asked::Docker("c".repeat(32)), 0)), "Docker's is not one of theirs");
    d.wait(500);
    d.click("request-card-later");
    assert_eq!((d.shows(), d.name()), (None, None));
    // It is not back by itself, nor said over a panel.
    d.wait(5000);
    assert_eq!(d.shows(), None);
    d.cx.update(|window, cx| assert!(crate::panels::drive("panel", "settings", window, cx)));
    d.settle();
    assert!(!d.drawn("approval-show") && !d.drawn("held-show"));
    d.press("escape");
    d.asks(helper("3", 110_000));
    assert_eq!(d.shows(), Some((core("3"), 0)));
    assert!(d.calls(cmd::HELPER_APPROVAL_ANSWER).is_empty() && d.calls(cmd::HELD_ANSWER).is_empty());
    let names: Vec<_> = d.asks_waits().into_iter().map(|w| w.name).collect();
    assert_eq!(names, ["A helper needs your approval", "A chat wants to change Tonarius's settings", "A helper needs your approval"]);
    d.click("status-waits");
    // Theirs, then Docker's.
    d.click("waits-open-3");
    assert_eq!(d.name(), Some("docker-held"));
    d.click("held-deny");
    d.click("status-waits");
    d.click("waits-open-0");
    assert_eq!(d.name(), Some("helper-approval"));
    d.escape();
    assert_eq!(d.calls(cmd::HELPER_APPROVAL_ANSWER), vec![json!({ "id": "1".repeat(32), "allow": false })]);
    assert_eq!(d.asks_waits().len(), 2);
    // A row whose request ended since leads nowhere.
    let gone = waits::Open::Asked(core("1"));
    d.cx.update(|window, cx| waits::go(&gone, window, cx));
    d.settle();
    assert_eq!(d.name(), None);
}

/// Told on the desktop once, as it came, with Tonarius in the background.
#[gpui::test]
fn a_helpers_request_in_the_list_is_not_told_twice(cx: &mut TestAppContext) {
    let mut d = window(cx);
    d.cx.deactivate_window();
    d.settle();
    d.asks(helper("1", 100_000));
    d.wait(60_000);
    assert_eq!(d.asks_waits().len(), 1);
    assert_eq!(d.notices(), 1);
}

/// A card is no proof that somebody looked: who leaves with a Docker request
/// unanswered is told of it, once, and not after they opened it or put it aside.
#[gpui::test]
fn a_docker_request_seen_on_its_card_alone_is_told_once(cx: &mut TestAppContext) {
    for noticed in [false, true] {
        let mut d = window(cx);
        d.holds();
        d.wait(1000);
        assert!(d.shows().is_some() && d.notices() == 0);
        if noticed {
            d.click("request-card-later");
        }
        for _ in 0..2 {
            d.cx.deactivate_window();
            d.wait(2000);
            assert_eq!(d.notices(), usize::from(!noticed));
            d.cx.update(|window, _| window.activate_window());
            d.wait(2000);
        }
        assert_eq!(d.notices(), usize::from(!noticed));
    }
    // Opened, and behind another dialog again.
    let mut d = window(cx);
    d.holds();
    d.look();
    assert_eq!(d.name(), Some("docker-held"));
    d.new_chat();
    d.escape();
    assert!(d.shows().is_some());
    d.cx.deactivate_window();
    d.wait(2000);
    assert_eq!(d.notices(), 0);
}

/// An environment's request says so, in the list too, and is answered there.
#[gpui::test]
fn an_environments_request_has_its_card_and_its_row(cx: &mut TestAppContext) {
    let mut d = window(cx);
    let guest = attached_guest(&mut d);
    guest.answer(cmd::HELPER_APPROVAL_ANSWER, Value::Null);
    guest_asks(&mut d, &guest, &"1".repeat(32), 50_000);
    // Two cores may give theirs one id.
    d.asks(helper("1", 100_000));
    d.holds();
    let theirs = Asked::Core { environment: Some("a".repeat(32)), id: "1".repeat(32) };
    assert_eq!(d.shows(), Some((theirs.clone(), 2)));
    let listed: Vec<_> = d.cx.update(|_, cx| waits::entity(cx).read(cx).in_order().into_iter().map(|w| w.key.clone()).collect());
    assert!(matches!(listed[..3], [Key::Asks { .. }, Key::Held(_), Key::Asks { .. }]), "{listed:?}");
    let rows = d.asks_waits();
    assert!(!rows[0].says.contains("environment") && rows[1].says.starts_with("In the environment work. "), "{rows:?}");
    // The name an agent chose is apart from Tonarius's words.
    assert!(rows.iter().all(|w| !format!("{}{}{}", w.name, w.says, w.short).contains("Review the lexer")));
    assert_eq!(rows[1].key, Key::Asks { asked: theirs, who: "Review the lexer".into() });
    d.wait(500);
    d.click("request-card-look");
    d.escape();
    assert_eq!(guest.calls_of(cmd::HELPER_APPROVAL_ANSWER), vec![json!({ "id": "1".repeat(32), "allow": false })]);
    assert!(d.calls(cmd::HELPER_APPROVAL_ANSWER).is_empty());
    assert_eq!(d.shows(), Some((core("1"), 1)));
}

/// It comes over a prompt that is there, goes up off one that comes under it
/// once nobody types, and no output takes it down again.
#[gpui::test]
fn a_card_does_not_jump_while_someone_types(cx: &mut TestAppContext) {
    let mut d = window(cx);
    d.type_in("c-parser");
    d.asks(helper("1", 100_000));
    let corner = d.card();
    d.prompts("c-codex");
    for _ in 0..12 {
        d.press("x");
        d.wait(250);
    }
    assert_eq!(d.card(), corner, "typed in the other pane");
    // Nor under a pointer that has just come to it. One that rests there holds
    // nothing.
    d.move_to(corner.center());
    d.wait(2000);
    assert_eq!(d.card(), corner);
    d.wait(4000);
    let up = d.card();
    assert!(up.bottom() <= d.prompt("c-codex").start && up.bottom() < corner.bottom());
    // The screen is blank for a while, with no caret, and drawn again: it stays.
    for _ in 0..2 {
        d.prints("c-codex", "\x1b[?25l\x1b[2J\x1b[H");
        assert!(d.prompt_of("c-codex").is_none());
        d.wait(3000);
        assert_eq!(d.card(), up);
        d.prints("c-codex", "\x1b[?25h");
        d.prompts("c-codex");
        d.wait(3000);
        assert_eq!(d.card(), up);
    }
    d.prints("c-codex", "\x1b[2J\x1b[H");
    d.wait(1000);
    // The next one's card comes anew.
    d.over("1");
    d.asks(helper("2", 100_000));
    assert_eq!(d.card(), corner);
    d.over("2");
    d.prompts("c-codex");
    d.asks(helper("3", 100_000));
    assert_eq!(d.card().bottom(), up.bottom(), "clear of the prompt from the start");
}

/// The pointer was where the card came up and lies there: it holds neither its
/// place nor its request, also when the system says again where it is.
#[gpui::test]
fn a_pointer_at_rest_under_the_card_holds_nothing(cx: &mut TestAppContext) {
    let mut d = window(cx);
    d.type_in("c-parser");
    d.asks(helper("1", 100_000));
    let corner = d.card();
    d.over("1");
    d.move_to(corner.center());
    d.asks(helper("2", 100_000));
    d.move_to(corner.center());
    d.asks(helper("3", 50_000));
    d.wait(2250);
    assert_eq!(d.shows(), Some((core("3"), 1)));
    d.prompts("c-codex");
    d.wait(1000);
    assert!(d.card().bottom() < corner.bottom());
}

/// The program in the pane typed in has its caret now where the card is, now
/// where it went: the card takes clicks all the same.
#[gpui::test]
fn a_caret_to_and_fro_does_not_keep_the_card_moving(cx: &mut TestAppContext) {
    let mut d = window(cx);
    d.type_in("c-codex");
    d.asks(helper("1", 100_000));
    let mut low = false;
    let mut turn = |d: &mut D<'_>| {
        low = !low;
        d.prints("c-codex", if low { "\x1b[2J\x1b[27;1H" } else { "\x1b[2J\x1b[18;1H" });
        d.wait(600);
    };
    let (mut at, mut moves) = (d.card(), vec![]);
    for n in 0..20 {
        turn(&mut d);
        let now = d.card();
        if now != at {
            (at, moves) = (now, [moves, vec![n]].concat());
        }
    }
    assert!(moves.len() > 2 && moves.windows(2).all(|two| two[1] - two[0] >= 3), "{moves:?}");
    // Right after a move, and with the caret on its way still.
    for _ in 0..8 {
        turn(&mut d);
        if d.card() != at {
            break;
        }
    }
    assert_ne!(d.card(), at);
    turn(&mut d);
    d.click("request-card-look");
    assert_eq!(d.name(), Some("helper-approval"));
}

/// The one shown is not always the first to lapse: both say how long the other
/// has. The line keeps to one for a while too, and takes no click for the next
/// at once.
#[gpui::test]
fn one_that_lapses_sooner_is_said(cx: &mut TestAppContext) {
    let mut d = window(cx);
    let guest = attached_guest(&mut d);
    d.asks(helper("1", 100_500));
    let says = |d: &mut D<'_>| {
        d.view.read_with(d.cx, |v, cx| {
            let waiting = v.dialogs.read(cx).carded();
            crate::dialogs::requests::others(&waiting[0], &waiting).map(|others| others.says)
        })
    };
    assert_eq!(says(&mut d), None);
    d.asks(helper("2", 110_000));
    assert_eq!(says(&mut d).as_deref(), Some("1 more waits"));
    let one = d.card();
    guest_asks(&mut d, &guest, &"3".repeat(32), 50_900);
    let said = says(&mut d).unwrap();
    assert!(said.starts_with("2 more wait, the first denied in 0:"), "{said}");
    assert!(d.card().top() < one.top() && d.card().bottom() == one.bottom());
    d.over("2");
    let said = says(&mut d).unwrap();
    assert!(said.starts_with("1 more waits, denied in 0:"), "{said}");
    // Over a panel, where this PC's goes and the environment's is named.
    d.cx.update(|window, cx| assert!(crate::panels::drive("panel", "settings", window, cx)));
    d.wait(500);
    d.over("1");
    d.click("approval-show");
    assert_eq!(d.name(), None, "it was for the one before");
    // One of this PC's comes: the line names it in its turn.
    d.wait(500);
    d.asks(helper("4", 100_000));
    d.click("approval-show");
    assert_eq!(d.name(), Some("helper-approval"));
    d.escape();
    assert_eq!(guest.calls_of(cmd::HELPER_APPROVAL_ANSWER).len(), 1);
    assert!(d.calls(cmd::HELPER_APPROVAL_ANSWER).is_empty());
}

/// Another size of the window lets it back down.
#[gpui::test]
fn a_card_stays_in_a_window_made_smaller(cx: &mut TestAppContext) {
    let mut d = window(cx);
    d.prompts("c-codex");
    d.asks(helper("1", 100_000));
    d.cx.simulate_resize(gpui::size(px(683.), px(400.)));
    d.settle();
    let card = d.card();
    assert!(card.top() >= crate::title_bar::height() && card.left() > px(0.) && card.right() < px(683.), "{card:?}");
    d.prints("c-codex", "\x1b[2J\x1b[H");
    d.wait(4000);
    assert_eq!(d.card().bottom(), px(400.) - crate::status::height() - px(13.), "the corner");
}

/// The keyboard's ways to it: Ctrl+Shift+L from the terminal, over a panel too,
/// and the stops of Shift+F6.
#[gpui::test]
fn a_request_is_reached_from_the_keyboard(cx: &mut TestAppContext) {
    let mut d = window(cx);
    d.type_in("c-codex");
    // With none there it goes nowhere, and not to the CLI as Ctrl+L.
    d.press("ctrl-shift-l");
    assert_eq!((d.name(), d.typed("c-codex")), (None, String::new()));
    d.asks(helper("1", 100_000));
    d.press("ctrl-shift-l");
    assert_eq!(d.name(), Some("helper-approval"));
    d.press("ctrl-shift-l");
    d.unanswered("it is up");
    d.escape();
    // One put aside is reached as well, and over a panel.
    d.asks(helper("2", 100_000));
    d.wait(500);
    d.click("request-card-later");
    d.cx.update(|window, cx| assert!(crate::panels::drive("panel", "settings", window, cx)));
    d.settle();
    d.press("ctrl-shift-l");
    assert_eq!(d.name(), Some("helper-approval"));
    d.escape();
    d.press("escape");
    d.type_in("c-codex");
    d.asks(helper("3", 100_000));
    d.wait(500);
    let on = |d: &mut D<'_>| {
        let corner = d.view.read_with(d.cx, |v, _| v.corner.clone());
        d.cx.update(|window, cx| corner.read(cx).keyboard(window))
    };
    let stops = (0..60).take_while(|_| {
        d.press("shift-f6");
        on(&mut d) != (false, true)
    });
    assert!(stops.count() < 60);
    d.press("tab");
    assert_eq!(on(&mut d), (true, false));
    d.press("shift-tab");
    d.press("space");
    assert_eq!((d.shows(), d.name()), (None, None), "Later");
    assert!(d.typing_in().is_some(), "the keyboard is back in the terminal");
    assert_eq!(d.typed("c-codex"), "");
}

/// What is up says what waits under it, and how long it does.
#[gpui::test]
fn a_panel_says_what_waits(cx: &mut TestAppContext) {
    let mut d = window(cx);
    d.cx.update(|window, cx| assert!(crate::panels::drive("panel", "settings", window, cx)));
    d.settle();
    assert!(!d.drawn("approval-show") && !d.drawn("held-show"));
    let panel = d.cx.debug_bounds("settings");
    let close = d.center("settings-close");
    d.asks(helper("1", 100_000));
    d.holds();
    assert_eq!(d.cx.debug_bounds("settings"), panel, "it moves nothing");
    let line = d.cx.debug_bounds("approval-behind").expect("its line");
    assert!(line.top() < panel.unwrap().top() && line.bottom() < close.y, "{line:?} over {panel:?}");
    assert!(!d.drawn("held-behind"), "one row for all");
    // A click on its way as it comes is not for it.
    let show = d.center("approval-show");
    d.click_at(show);
    assert_eq!(d.name(), None);
    let look = d.center("request-card-look");
    d.wait(500);
    d.click_at(look);
    assert_eq!(d.name(), None, "the card is under the panel");
    d.click("approval-show");
    assert_eq!(d.name(), Some("helper-approval"));
    d.escape();
    // The line is uncovered, and names the next.
    d.click("held-show");
    assert_eq!(d.name(), None);
    d.show_it("held-show");
    assert_eq!(d.name(), Some("docker-held"));
    d.click("held-deny");
    assert!(!d.drawn("approval-show") && !d.drawn("held-show"));
    assert!(d.cx.update(|_, cx| crate::panels::any_up(cx)));
}

/// A click on a link goes by the strip that shows its address, at the foot of
/// the pane as the card is: the strip is over it while it is up, and never over
/// a dialog.
#[gpui::test]
fn the_card_never_stands_over_the_address_of_a_web_link(cx: &mut TestAppContext) {
    let mut d = open_as(cx, |host| {
        host.session_paths_as(crate::SessionPaths::GuestLinux(1));
        host.answer(cmd::HELPER_APPROVAL_ANSWER, Value::Null);
    });
    d.cx.simulate_resize(gpui::size(px(683.), px(400.)));
    d.cx.update(|window, _| window.activate_window());
    d.settle();
    let address = "https://example.org/a/page";
    d.prints("c-codex", &format!("\x1b[2J\x1b[H\x1b]8;;{address}\x07the docs\x1b]8;;\x07"));
    let pane = d.pane("c-codex");
    let geom = pane.read_with(d.cx, |p, _| p.geom());
    let at = geom.origin + gpui::point(geom.cell_w * 2.5, geom.line_h * 0.5);
    let keys = if cfg!(target_os = "macos") { Modifiers::command() } else { Modifiers::control() };
    let ground = d.models.shell.read_with(d.cx, |shell, _| shell.palette().raise);
    let look = |d: &mut D<'_>| {
        d.cx.simulate_mouse_move(at, None, keys);
        d.settle();
        d.cx.update(|window, _| crate::selector::clips::painted_from("terminal-link-target", ground, window))
    };
    let alone = look(&mut d);
    assert!(!alone.is_empty());
    d.asks(short("0"));
    let card = d.card();
    let strip = crate::selector::clips::hitbox("terminal-link-target").unwrap().bounds;
    assert!(card.intersects(&strip), "{card:?} {strip:?}");
    assert_eq!(look(&mut d), alone);
    d.cx.executor().advance_clock(std::time::Duration::from_millis(400));
    d.cx.simulate_mouse_down(at, MouseButton::Left, keys);
    d.cx.simulate_mouse_up(at, MouseButton::Left, keys);
    d.settle();
    assert_eq!(*d.host.desktop.browsed.lock().unwrap(), [address]);
    // Brought up from the keyboard, the pointer where it was.
    d.cx.update(|window, cx| d.view.read(cx).corner.clone().update(cx, |corner, cx| corner.look_at(window, cx)));
    d.settle();
    assert!(d.dialog().is_some());
    let painted = d.cx.update(|window, _| crate::selector::clips::painted_from("terminal-link-target", ground, window));
    assert!(painted.is_empty(), "{painted:?}");
}

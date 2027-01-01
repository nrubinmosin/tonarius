//! The peek as the mouse and the keyboard work it: what a click, a double
//! click and Show here do, and where Esc and Shift+Esc go (root.rs).

use super::*;
use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, px, size};

const ESC: &str = "\u{1b}";

fn at(w: &mut W<'_>, selector: &'static str) -> Point<Pixels> {
    w.cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector} drawn")).center()
}

fn drawn(w: &mut W<'_>, selector: &'static str) -> bool {
    w.cx.debug_bounds(selector).is_some()
}

/// A click as the system counts it: the second of a double one is its `nth` 2.
fn nth_click(w: &mut W<'_>, selector: &'static str, nth: usize) {
    let (position, modifiers, button) = (at(w, selector), Modifiers::none(), MouseButton::Left);
    w.cx.simulate_event(MouseDownEvent { position, modifiers, button, click_count: nth, first_mouse: false });
    w.cx.simulate_event(MouseUpEvent { position, modifiers, button, click_count: nth });
    w.cx.run_until_parked();
}

fn click(w: &mut W<'_>, selector: &'static str) {
    nth_click(w, selector, 1);
}

fn double_click(w: &mut W<'_>, selector: &'static str) {
    nth_click(w, selector, 1);
    nth_click(w, selector, 2);
}

fn down(w: &mut W<'_>, key: &'static str, is_held: bool) {
    let keystroke = Keystroke::parse(key).unwrap();
    w.cx.simulate_event(KeyDownEvent { keystroke, is_held, prefer_character_input: false });
    w.cx.run_until_parked();
}

fn up(w: &mut W<'_>, key: &'static str) {
    w.cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() });
    w.cx.run_until_parked();
}

/// Held down: the press, repeats for a second and a half, let go of.
fn hold(w: &mut W<'_>, key: &'static str) {
    down(w, key, false);
    // The system's longest wait before the first repeat.
    w.cx.executor().advance_clock(Duration::from_secs(1));
    for _ in 0..15 {
        down(w, key, true);
        w.cx.executor().advance_clock(Duration::from_millis(33));
    }
    up(w, key);
}

/// Enter held on a chat's row in the list.
fn enter_on_row(w: &mut W<'_>, id: &str) {
    let sidebar = w.view.read_with(w.cx, |v, _| v.sidebar.clone());
    w.cx.update(|window, cx| {
        let row = sidebar.read(cx).row_focus(id);
        window.focus(&row, cx);
    });
    w.cx.run_until_parked();
    hold(w, "enter");
}

fn chat(id: &str) -> Option<Peek> {
    Some(Peek::Chat(id.into()))
}

/// The chat on the board's one pane, and two others, of either CLI.
const OTHERS: [(&str, &str); 2] = [("c-codex", "row-c-codex"), ("c-notes", "row-c-notes")];

#[gpui::test]
fn a_click_peeks_over_one_pane_and_a_double_click_switches_it(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    for (id, row) in OTHERS {
        w.ws(|w, cx| w.put(0, "c-parser", cx));
        click(&mut w, row);
        assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser")], chat(id)));
        assert!(w.peek_frame_focused());
        // The pane's own chat: the keyboard goes back to it, and no more.
        click(&mut w, "row-c-parser");
        assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser")], None));
        assert_eq!(w.focused_terminal(), s("c-parser"));
        click(&mut w, "row-c-parser");
        assert_eq!((w.state().peek, w.focused_terminal()), (None, s("c-parser")));
        // Two clicks too slow for a double one peek it and put it back.
        click(&mut w, row);
        let peeked = w.terminal_of(id);
        click(&mut w, row);
        assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser")], None));
        // In time they put it in the pane, in the terminal it was peeked in.
        double_click(&mut w, row);
        assert_eq!((w.seats(), w.state().peek), (vec![s(id)], None));
        assert_eq!((w.focused_terminal(), w.terminal_of(id)), (s(id), peeked));
        // One up already, and a click more than two.
        w.ws(|w, cx| w.put(0, "c-parser", cx));
        click(&mut w, row);
        double_click(&mut w, row);
        nth_click(&mut w, row, 3);
        assert_eq!((w.seats(), w.state().peek), (vec![s(id)], None));
        assert!(w.typed(id).is_empty() && w.typed("c-parser").is_empty());
    }
}

/// The rows moved between the two clicks of a double one: the second was not
/// aimed at the chat that is under the pointer now.
#[gpui::test]
fn a_double_click_over_two_rows_only_peeks(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    nth_click(&mut w, "row-c-codex", 1);
    nth_click(&mut w, "row-c-notes", 2);
    assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser")], chat("c-notes")));
}

/// Nor with a press between the two that was no click on the row, though the
/// system counts on: one on a menu over the row, or the start of a drag.
#[gpui::test]
fn a_press_between_two_clicks_makes_them_no_double_click(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    let away = at(&mut w, "pane-1");
    let drag_off = |w: &mut W<'_>, nth: usize| {
        let (position, modifiers, button) = (at(w, "row-c-codex"), Modifiers::none(), MouseButton::Left);
        w.cx.simulate_event(MouseDownEvent { position, modifiers, button, click_count: nth, first_mouse: false });
        w.cx.simulate_mouse_move(away, Some(button), modifiers);
        w.keys("escape");
        w.cx.simulate_event(MouseUpEvent { position: away, modifiers, button, click_count: nth });
        w.cx.run_until_parked();
    };
    // Each leaves the chat peeked and ends on its row: put back, not switched to.
    let put_back = |w: &mut W<'_>, nth: usize, what: &str| {
        assert_eq!(w.state().peek, chat("c-codex"), "{what}");
        nth_click(w, "row-c-codex", nth);
        assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser")], None), "{what}");
    };
    click(&mut w, "row-c-codex");
    let row = at(&mut w, "row-c-notes");
    w.cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    w.cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    w.cx.run_until_parked();
    click(&mut w, "sidebar-menu-copy-tonarius-id");
    put_back(&mut w, 2, "an item of a menu");
    click(&mut w, "row-c-codex");
    drag_off(&mut w, 1);
    put_back(&mut w, 2, "a drag");
    click(&mut w, "row-c-codex");
    drag_off(&mut w, 2);
    put_back(&mut w, 3, "a drag counted with the click");
}

/// A row opened with the keyboard between the two clicks is no click of the
/// mouse's.
#[gpui::test]
fn enter_on_another_row_between_two_clicks_leaves_them_a_double_click(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    nth_click(&mut w, "row-c-codex", 1);
    enter_on_row(&mut w, "c-notes");
    assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser")], chat("c-notes")));
    nth_click(&mut w, "row-c-codex", 2);
    assert_eq!((w.seats(), w.state().peek), (vec![s("c-codex")], None));
}

#[gpui::test]
fn a_double_click_with_several_panes_takes_the_one_worked_in(cx: &mut TestAppContext) {
    let mut w = chats(cx, 2);
    w.ws(|w, cx| w.set_active_pane(1, cx));
    click(&mut w, "row-c-notes");
    assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser"), s("c-codex")], chat("c-notes")));
    nth_click(&mut w, "row-c-notes", 2);
    assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser"), s("c-notes")], None));
    assert_eq!(w.focused_terminal(), s("c-notes"));
    // One in another pane is held up by a click, and gone to by a double one.
    click(&mut w, "row-c-parser");
    assert_eq!(w.state().peek, Some(Peek::Pane(0)));
    assert!(!drawn(&mut w, "peek-show-here"), "it has a pane");
    nth_click(&mut w, "row-c-parser", 2);
    assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser"), s("c-notes")], None));
    assert_eq!(w.focused_terminal(), s("c-parser"));
}

#[gpui::test]
fn show_here_puts_the_peeked_chat_in_the_pane(cx: &mut TestAppContext) {
    for (id, row) in OTHERS {
        let mut w = chats(cx, 1);
        click(&mut w, row);
        click(&mut w, "peek-show-here");
        assert_eq!((w.seats(), w.state().peek), (vec![s(id)], None));
        assert_eq!(w.focused_terminal(), s(id));
        // To board splits the pane instead, and Ctrl+digit switches at once.
        w.ws(|w, cx| w.put(0, "c-parser", cx));
        w.keys("ctrl-2");
        assert_eq!((w.seats(), w.state().peek), (vec![s("c-codex")], None));
        w.ws(|w, cx| w.put(0, "c-parser", cx));
        click(&mut w, row);
        click(&mut w, "peek-to-board");
        assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser"), s(id)], None));
    }
}

#[gpui::test]
fn an_environments_chat_is_peeked_and_shown_here_the_same_way(cx: &mut TestAppContext) {
    use crate::state::Place;
    const ROW: &str = "env-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb-row-c-codex";
    let mut w = chats(cx, 1);
    w.cx.simulate_resize(size(px(1280.), px(1000.)));
    let (guest, host) = attach_catalog(&mut w, &demo::chats_state(1, true), super::up());
    let place = Place::new(&guest.host.binding().target, "c-codex");
    w.ws(|w, cx| w.set_layout(1, cx));
    w.ws(|w, cx| w.put(0, "c-parser", cx));
    let typed = || -> Vec<Value> { host.sends_of(cmd::WRITE_SESSION).iter().map(|a| a["data"].clone()).collect() };
    click(&mut w, ROW);
    assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser")], Some(Peek::Chat(place.clone()))));
    hold(&mut w, "shift-escape");
    assert_eq!(typed(), [ESC]);
    down(&mut w, "escape", false);
    assert_eq!((w.state().peek, typed().len()), (None, 1));
    double_click(&mut w, ROW);
    assert_eq!((w.state().seat(0).cloned(), w.state().peek), (Some(place), None));
}

/// A word of the name being edited picked by a double click is no double click
/// on the row.
#[gpui::test]
fn a_double_click_in_a_name_being_edited_switches_nothing(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    let sidebar = w.view.read_with(w.cx, |v, _| v.sidebar.clone());
    w.cx.update(|window, cx| sidebar.update(cx, |s, cx| s.rename("c-notes", window, cx)));
    w.cx.run_until_parked();
    double_click(&mut w, "rename-input");
    assert!(drawn(&mut w, "rename-input"));
    assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser")], None));
}

/// Esc closes the peek in one press, a chat's or a pane's, whoever has the
/// keyboard, and no CLI hears of it.
#[gpui::test]
fn esc_closes_the_peek_whoever_has_the_keyboard(cx: &mut TestAppContext) {
    for layout in [1, 2] {
        let mut w = chats(cx, layout);
        for (id, row) in OTHERS {
            let closed = |w: &mut W<'_>, who: &str, typed: &[&str]| {
                w.keys("escape");
                assert_eq!(w.state().peek, None, "{who}");
                assert_eq!(w.typed(id), typed, "{who}");
                assert!(w.typed("c-parser").is_empty(), "{who}");
            };
            click(&mut w, row);
            assert!(w.peek_frame_focused());
            closed(&mut w, "the frame", &[]);
            click(&mut w, row);
            if w.state().peek.is_none() {
                // The pane worked in by now: held up by its key.
                w.keys("alt-2");
            }
            w.keys("x");
            assert_eq!(w.focused_terminal(), s(id));
            closed(&mut w, "its terminal", &["x"]);
            w.ws(|w, cx| w.open_chat(id, cx));
            w.keys("shift-f6");
            assert!(!w.peek_frame_focused() && w.focused_terminal().is_none());
            closed(&mut w, "a control of its bar", &["x"]);
            // A field first lets go of what is typed there.
            w.ws(|w, cx| w.open_chat(id, cx));
            click(&mut w, "peek-menu");
            click(&mut w, "menu-rename");
            assert!(drawn(&mut w, "peek-rename"));
            w.keys("escape");
            assert!(!drawn(&mut w, "peek-rename"));
            assert!(w.state().peek.is_some(), "one layer for each press");
            closed(&mut w, "after a field", &["x"]);
        }
    }
}

/// Shift+Esc is one Esc to the peeked CLI for each press, its repeats none.
/// The keyboard stays where it is, so the CLI hears of no focus beside it.
#[gpui::test]
fn shift_esc_in_the_peek_is_the_clis_esc(cx: &mut TestAppContext) {
    for (id, row) in OTHERS {
        let mut w = chats(cx, 1);
        click(&mut w, row);
        assert!(w.host.output(id, b"\x1b[?1004h"));
        w.settle(id);
        hold(&mut w, "shift-escape");
        assert_eq!(w.typed(id), [ESC], "one press");
        assert!(w.peek_frame_focused());
        for _ in 0..2 {
            down(&mut w, "shift-escape", false);
            up(&mut w, "shift-escape");
        }
        assert_eq!(w.typed(id), [ESC; 3], "a double Esc is two presses");
        // Its terminal with the keyboard.
        w.keys("x");
        assert_eq!(w.focused_terminal(), s(id));
        let before = w.typed(id).len();
        hold(&mut w, "shift-escape");
        assert_eq!(w.typed(id)[before..], [ESC]);
        assert_eq!(w.state().peek, chat(id));
        assert!(w.typed("c-parser").is_empty());
    }
}

/// Enter on a row peeks its chat. Held, or pressed again there, it answers
/// nothing the chat asks: on the peek's frame it gives the terminal the
/// keyboard, and only the next one is the CLI's.
#[gpui::test]
fn enter_on_the_peeks_frame_is_not_sent(cx: &mut TestAppContext) {
    for id in ["c-codex", "c-notes"] {
        let mut w = chats(cx, 1);
        enter_on_row(&mut w, id);
        assert_eq!(w.state().peek, chat(id));
        assert!(w.peek_frame_focused());
        hold(&mut w, "enter");
        assert_eq!(w.focused_terminal(), s(id));
        assert!(w.typed(id).is_empty() && w.typed("c-parser").is_empty());
        down(&mut w, "enter", false);
        up(&mut w, "enter");
        assert_eq!(w.typed(id), ["\r"]);
        // Another key typed on the frame is sent.
        w.keys("escape");
        w.ws(|w, cx| w.open_chat(id, cx));
        assert!(w.peek_frame_focused());
        w.keys("x");
        assert_eq!(w.typed(id), ["\r", "x"]);
    }
}

/// What is over the peek keeps Shift+Esc from its CLI: a field and a menu go
/// back first, a panel and a dialog leave it without effect.
#[gpui::test]
fn shift_esc_reaches_no_cli_under_something_else(cx: &mut TestAppContext) {
    use crate::panels::Panel;
    let mut w = chats(cx, 1);
    click(&mut w, "row-c-notes");
    click(&mut w, "peek-menu");
    down(&mut w, "shift-escape", false);
    assert!(!drawn(&mut w, "menu-rename"), "the menu closed");
    click(&mut w, "peek-menu");
    click(&mut w, "menu-rename");
    assert!(drawn(&mut w, "peek-rename"));
    down(&mut w, "shift-escape", false);
    assert!(!drawn(&mut w, "peek-rename"), "the name let go of");
    let (panels, dialogs) = w.view.read_with(w.cx, |v, _| (v.panels.clone(), v.dialogs.clone()));
    w.cx.update(|window, cx| panels.update(cx, |l, cx| l.open(Panel::Settings, window, cx)));
    w.cx.run_until_parked();
    down(&mut w, "shift-escape", false);
    assert_eq!(panels.read_with(w.cx, |l, _| l.shown()), Some(Panel::Settings));
    w.keys("escape");
    assert_eq!(panels.read_with(w.cx, |l, _| l.shown()), None);
    w.keys("ctrl-n");
    down(&mut w, "shift-escape", false);
    assert_eq!(dialogs.read_with(w.cx, |d, _| d.shown()), Some("new-chat"));
    w.keys("escape");
    assert_eq!(dialogs.read_with(w.cx, |d, _| d.shown()), None);
    assert_eq!(w.state().peek, chat("c-notes"));
    assert!(w.typed("c-notes").is_empty() && w.typed("c-parser").is_empty());
    down(&mut w, "shift-escape", false);
    assert_eq!(w.typed("c-notes"), [ESC], "nothing over it now");
}

/// Nor does it close a panel or a dialog with no peek up.
#[gpui::test]
fn shift_esc_closes_no_panel_and_no_dialog(cx: &mut TestAppContext) {
    use crate::panels::Panel;
    let mut w = chats(cx, 1);
    w.focus("c-parser");
    let (panels, dialogs) = w.view.read_with(w.cx, |v, _| (v.panels.clone(), v.dialogs.clone()));
    w.cx.update(|window, cx| panels.update(cx, |l, cx| l.open(Panel::Settings, window, cx)));
    w.cx.run_until_parked();
    hold(&mut w, "shift-escape");
    assert_eq!(panels.read_with(w.cx, |l, _| l.shown()), Some(Panel::Settings));
    w.keys("escape ctrl-n");
    hold(&mut w, "shift-escape");
    assert_eq!(dialogs.read_with(w.cx, |d, _| d.shown()), Some("new-chat"));
    assert!(w.typed("c-parser").is_empty());
}

/// With no peek both are the CLI's as typed, repeats and all.
#[gpui::test]
fn esc_and_its_repeats_go_to_the_cli_with_nothing_up(cx: &mut TestAppContext) {
    let mut w = chats(cx, 2);
    for id in ["c-parser", "c-codex"] {
        w.focus(id);
        for key in ["escape", "shift-escape"] {
            let before = w.typed(id).len();
            hold(&mut w, key);
            assert_eq!(w.typed(id)[before..], [ESC; 16], "{id} {key}");
        }
    }
}

/// After an Esc has closed the peek none reaches the chat under it, be it a
/// repeat, a new press or one with Shift, until 500 ms have passed without.
#[gpui::test]
fn no_esc_follows_the_one_that_closed_the_peek(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    w.focus("c-parser");
    for (id, row) in OTHERS {
        let before = w.typed("c-parser").len();
        let wait = |w: &mut W<'_>, ms| w.cx.executor().advance_clock(Duration::from_millis(ms));
        click(&mut w, row);
        hold(&mut w, "escape");
        assert_eq!((w.state().peek, w.focused_terminal()), (None, s("c-parser")));
        // Each starts the time again.
        for key in ["escape", "shift-escape", "escape"] {
            wait(&mut w, 400);
            down(&mut w, key, false);
            up(&mut w, key);
        }
        wait(&mut w, 499);
        down(&mut w, "escape", false);
        up(&mut w, "escape");
        assert_eq!(w.typed("c-parser").len(), before, "over {id}");
        w.keys("y");
        assert_eq!(w.typed("c-parser")[before..], ["y"], "another key is the chat's at once");
        wait(&mut w, 500);
        down(&mut w, "escape", false);
        assert_eq!(w.typed("c-parser")[before..], ["y", ESC]);
        up(&mut w, "escape");
        assert!(w.typed(id).is_empty());
    }
}

/// The time goes by when the key went down, not by when the window came to it.
#[gpui::test]
fn an_esc_handled_late_still_followed_the_one_that_closed_the_peek(cx: &mut TestAppContext) {
    use crate::diagnostics::keys::MESSAGE_AGE;
    let mut w = chats(cx, 1);
    w.focus("c-parser");
    click(&mut w, "row-c-notes");
    w.keys("escape");
    w.cx.executor().advance_clock(Duration::from_millis(900));
    MESSAGE_AGE.set(Duration::from_millis(800));
    w.keys("escape");
    MESSAGE_AGE.set(Duration::ZERO);
    assert!(w.typed("c-parser").is_empty());
}

/// So is the one that closed it: the window came late to both, and they were
/// not near each other.
#[gpui::test]
fn the_esc_that_closed_the_peek_late_counts_from_its_press(cx: &mut TestAppContext) {
    use crate::diagnostics::keys::MESSAGE_AGE;
    for (second, typed) in [(300, 1), (301, 0)] {
        let mut w = chats(cx, 1);
        w.focus("c-parser");
        click(&mut w, "row-c-notes");
        // 800 ms ago, and the other 500 ms or 499 after it.
        MESSAGE_AGE.set(Duration::from_millis(800));
        down(&mut w, "escape", false);
        up(&mut w, "escape");
        assert_eq!(w.state().peek, None);
        MESSAGE_AGE.set(Duration::from_millis(second));
        down(&mut w, "escape", false);
        MESSAGE_AGE.set(Duration::ZERO);
        assert_eq!(w.typed("c-parser").len(), typed, "{second} ms ago");
    }
}

/// An Esc that calls off a drag in that time starts it again, as any does.
#[gpui::test]
fn an_esc_that_calls_off_a_carry_is_no_pause(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    w.focus("c-parser");
    let wait = |w: &mut W<'_>, ms| w.cx.executor().advance_clock(Duration::from_millis(ms));
    click(&mut w, "row-c-notes");
    w.keys("escape");
    let (row, over) = (at(&mut w, "row-c-codex"), at(&mut w, "pane-1"));
    w.cx.simulate_mouse_down(row, MouseButton::Left, Modifiers::none());
    w.cx.simulate_mouse_move(over, Some(MouseButton::Left), Modifiers::none());
    w.cx.run_until_parked();
    wait(&mut w, 250);
    w.keys("escape");
    w.cx.simulate_mouse_up(over, MouseButton::Left, Modifiers::none());
    w.cx.run_until_parked();
    assert_eq!((w.seats(), w.focused_terminal()), (vec![s("c-parser")], s("c-parser")));
    wait(&mut w, 300);
    w.keys("escape");
    assert!(w.typed("c-parser").is_empty());
    w.esc_rests();
    w.keys("escape");
    assert_eq!(w.typed("c-parser"), [ESC]);
}

/// Another peek opened in that time is closed by the next press as any is, and
/// a repeat closes none.
#[gpui::test]
fn a_peek_opened_at_once_takes_its_own_esc(cx: &mut TestAppContext) {
    let mut w = chats(cx, 2);
    for pane in ["alt-1", "alt-2"] {
        w.keys(pane);
        assert!(w.state().peek.is_some());
        w.keys("escape");
        assert_eq!(w.state().peek, None, "{pane}");
    }
    w.keys("alt-1");
    down(&mut w, "escape", true);
    assert_eq!(w.state().peek, Some(Peek::Pane(0)));
    down(&mut w, "shift-escape", false);
    assert_eq!(w.typed("c-parser"), [ESC]);
}

/// A dialog that comes up in that time is not closed unread by the same hand.
#[gpui::test]
fn a_dialog_up_at_once_is_not_closed_by_that_esc(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    let dialogs = w.view.read_with(w.cx, |v, _| v.dialogs.clone());
    click(&mut w, "row-c-notes");
    w.keys("escape ctrl-n escape");
    assert_eq!(dialogs.read_with(w.cx, |d, _| d.shown()), Some("new-chat"));
    w.esc_rests();
    w.keys("escape");
    assert_eq!(dialogs.read_with(w.cx, |d, _| d.shown()), None);
}

/// A held Esc closes the one layer its press closed.
#[gpui::test]
fn a_held_esc_closes_one_layer(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    w.focus("c-parser");
    click(&mut w, "row-c-notes");
    let row = at(&mut w, "row-c-codex");
    w.cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    w.cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    w.cx.run_until_parked();
    assert!(drawn(&mut w, "sidebar-menu"));
    hold(&mut w, "escape");
    assert!(!drawn(&mut w, "sidebar-menu"));
    assert_eq!(w.state().peek, chat("c-notes"));
    w.ws(|w, cx| w.close_peek(cx));
    click(&mut w, "pane-1-menu");
    assert!(drawn(&mut w, "pane-menu"));
    hold(&mut w, "escape");
    assert!(!drawn(&mut w, "pane-menu"));
    assert!(w.typed("c-parser").is_empty() && w.typed("c-notes").is_empty());
}

/// Esc calls off a chat on its way to a pane, and the peek over the panes
/// stays.
#[gpui::test]
fn esc_that_calls_off_a_carry_leaves_the_peek(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    click(&mut w, "row-c-notes");
    let (row, over) = (at(&mut w, "row-c-codex"), at(&mut w, "peek"));
    w.cx.simulate_mouse_down(row, MouseButton::Left, Modifiers::none());
    w.cx.simulate_mouse_move(over, Some(MouseButton::Left), Modifiers::none());
    w.cx.run_until_parked();
    w.keys("escape");
    assert_eq!(w.state().peek, chat("c-notes"));
    w.cx.simulate_mouse_up(over, MouseButton::Left, Modifiers::none());
    w.cx.run_until_parked();
    assert_eq!((w.seats(), w.state().peek), (vec![s("c-parser")], chat("c-notes")));
}

/// While the list is frozen for an update the peek stays, and its CLI gets no
/// Esc meant for the peek.
#[gpui::test]
fn esc_on_a_frozen_peek_is_not_its_clis(cx: &mut TestAppContext) {
    let mut w = chats(cx, 1);
    click(&mut w, "row-c-notes");
    w.keys("x");
    w.ws(|w, cx| w.freeze(cx));
    w.keys("escape");
    assert_eq!(w.state().peek, chat("c-notes"));
    assert_eq!(w.typed("c-notes"), ["x"]);
}

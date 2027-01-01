//! Whose a request is (whose.rs): its chat and board, which the card and the
//! dialog show before what is asked.
#![cfg(debug_assertions)]

use super::files::{environment, put, request, window};
use super::*;
use crate::dialogs::{approval::LONG_CHAT, approval::Named, card::TALLEST, whose::Is, whose::Whose};
use crate::{Host, identity::Target};
use gpui::{Bounds, Pixels};

impl D<'_> {
    fn whose(&mut self, target: &Target, id: &str) -> Whose {
        let asked = Named { id: id.into(), name: "as its core says".into() };
        self.cx.update(|_, cx| Whose::of(target, &asked, cx))
    }

    /// The chat's name and its board, by the window's lists.
    fn chat_of(&mut self, target: &Target, id: &str) -> Option<(String, usize)> {
        self.whose(target, id).chat.map(|(chat, board)| (chat.name, board))
    }

    /// The person renames a chat of `target` and moves it to a board.
    fn moves(&mut self, target: &Target, id: &str, name: &str, board: usize) {
        self.cx.update(|_, cx| {
            let models = crate::target_models(target, cx).expect("the target");
            models.workspace.update(cx, |w, cx| {
                let chat = w.state.find_mut(id).expect("the chat");
                (chat.name, chat.board) = (name.into(), board);
                cx.notify();
            });
        });
        self.settle();
    }

    fn at(&mut self, selector: &'static str) -> Bounds<Pixels> {
        self.cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector} drawn"))
    }

    fn asks_for(&mut self, id: &str, session: &str) {
        let mut ask = short(id);
        ask["question"]["session"] = json!({ "id": session, "name": "as its core says" });
        self.mailbox.event(crate::event::HELPER_APPROVAL, ask);
        self.settle();
    }
}

/// By the window's own lists as they are now, each target's its own, whatever
/// name came with the request.
#[gpui::test]
fn a_requests_chat_and_board_are_the_windows_own(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let (here, there) = (Target::ThisPc, guest.binding().target);
    d.moves(&here, "c-parser", "Parser", 1);
    d.moves(&there, "c-parser", "Guest parser", 4);
    assert_eq!(d.chat_of(&here, "c-parser"), Some(("Parser".into(), 1)));
    assert_eq!(d.chat_of(&there, "c-parser"), Some(("Guest parser".into(), 4)));
    assert_eq!(d.whose(&here, "c-parser").environment, None);
    assert_eq!(d.whose(&there, "c-parser").environment.as_deref(), Some("work"));
    // A chat of the environment's alone is none of This PC's.
    assert_eq!(d.chat_of(&there, "c-extra").map(|(_, board)| board), Some(0));
    let unknown = d.whose(&here, "c-extra");
    assert!(unknown.chat.is_none());
    assert!(matches!(&unknown.session, Some((named, Is::Unknown)) if named.name == "as its core says"));
}

/// A helper that has one of its own is no chat: it is named as a helper, after
/// the chat it works for, where the window has that.
#[gpui::test]
fn a_helper_above_a_request_is_not_called_a_chat(cx: &mut TestAppContext) {
    let mut d = open(cx);
    d.moves(&Target::ThisPc, "c-parser", "Parser", 3);
    let lead = d.whose(&Target::ThisPc, "h-review");
    assert!(matches!(&lead.chat, Some((chat, 3)) if chat.id == "c-parser" && chat.name == "Parser"));
    assert!(matches!(&lead.session, Some((named, Is::Helper)) if named.id == "h-review"));
    // Its chat is gone.
    let stray = d.whose(&Target::ThisPc, "h-loose");
    assert!(stray.chat.is_none() && matches!(stray.session, Some((_, Is::Helper))));
}

/// The lines that say so: what the name that comes first is of, and the lead's own.
#[gpui::test]
fn each_name_of_a_request_says_whose_it_is(cx: &mut TestAppContext) {
    let mut d = open_as(cx, |host| host.answer(cmd::HELPER_APPROVAL_ANSWER, Value::Null));
    d.cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(620.)));
    let asks = |d: &mut D<'_>, n: &str, spawn: bool, session: &str| {
        let mut ask = super::super::approval::sample(spawn);
        ask["id"] = json!(n.repeat(32));
        ask["question"]["session"] = json!({ "id": session, "name": "as its core says" });
        d.mailbox.event(crate::event::HELPER_APPROVAL, ask);
        d.settle();
    };
    const ABOVE: &str = "approval-Helper above it";
    const ASKED: &str = "approval-Asked by";
    let below = |d: &mut D<'_>| (d.drawn(ABOVE), d.drawn(ASKED));
    // A lead under its chat, which a request to start one has asked for itself.
    asks(&mut d, "1", false, "h-review");
    assert!(!d.drawn("card-chat-Helper") && !d.drawn("card-chat-Session"), "the chat's name needs no word on the card");
    d.look();
    assert!(d.drawn("asks-chat-Chat"));
    assert_eq!(below(&mut d), (true, false));
    d.escape();
    asks(&mut d, "2", true, "h-review");
    d.look();
    assert!(d.drawn("asks-chat-Chat"));
    assert_eq!(below(&mut d), (false, true));
    d.escape();
    // The chat itself.
    asks(&mut d, "3", false, "c-parser");
    d.look();
    assert!(d.drawn("asks-chat-Chat"));
    assert_eq!(below(&mut d), (false, false));
    d.escape();
    // A helper whose chat is gone, and a session in neither list.
    asks(&mut d, "4", false, "h-loose");
    assert!(d.drawn("card-chat-Helper") && !d.drawn("card-chat-Session"));
    d.look();
    assert!(d.drawn("asks-chat-Helper above it") && !d.drawn("asks-chat-Chat"));
    assert_eq!(below(&mut d), (false, false), "named once");
    d.escape();
    asks(&mut d, "5", false, "c-gone");
    assert!(d.drawn("card-chat-Session") && !d.drawn("card-chat-Helper"));
    d.look();
    assert!(d.drawn("asks-chat-Session") && !d.drawn("asks-chat-Chat"));
}

/// They come before what is asked, on the card and on the dialog. One the window
/// does not know has no board, and one that is moved meanwhile has its new one.
#[gpui::test]
fn the_chat_and_its_board_come_first(cx: &mut TestAppContext) {
    let mut d = open(cx);
    d.asks_for("1", "c-gone");
    assert!(d.drawn("card-chat") && !d.drawn("card-board"));
    d.look();
    assert!(d.drawn("asks-chat") && !d.drawn("asks-board"));
    d.escape();
    d.asks_for("2", "c-parser");
    let (chat, board, says) = (d.at("card-chat"), d.at("card-board"), d.at("card-says"));
    assert!(chat.bottom() <= says.top() && board.bottom() <= says.top(), "{chat:?} {board:?} {says:?}");
    d.look();
    let (chat, board, asks) = (d.at("asks-chat"), d.at("asks-board"), d.at("approval-asks"));
    assert!(chat.right() <= board.left() && chat.bottom() <= asks.top() && board.bottom() <= asks.top(), "{chat:?} {board:?} {asks:?}");
    d.moves(&Target::ThisPc, "c-parser", "Parser", 0);
    d.wait(1000);
    let narrow = d.at("asks-board").size.width;
    d.moves(&Target::ThisPc, "c-parser", "Parser", 2);
    d.wait(1000);
    assert!(d.at("asks-board").size.width > narrow, "III is wider than I");
}

/// Two environments whose names differ late are told apart on the dialog, which has
/// the whole name on a line of its own.
#[gpui::test]
fn a_long_environments_name_is_whole_on_the_dialog(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let long = environment(&mut d, 2, "b", &format!("{}\u{202e}2", "staging-of-the-parser-".repeat(6)));
    let mut tall = Vec::new();
    for (n, host) in [("1", &guest), ("2", &long)] {
        host.answer(cmd::HELPER_APPROVAL_ANSWER, Value::Null);
        d.mailbox.scoped_event(host.binding(), crate::event::HELPER_APPROVAL, short(n), 64, || true);
        d.settle();
        d.look();
        let (name, dialog) = (d.at("asks-environment"), d.at("helper-approval"));
        assert!(name.left() > dialog.left() && name.right() < dialog.right(), "{name:?} in {dialog:?}");
        tall.push(name.size.height);
        d.escape();
    }
    assert!(tall[1] > tall[0] * 2., "{tall:?}");
}

/// Its whole name is part of what a yes covers: with more of it than the smallest
/// screen shows, Allow stays closed until the rest was in view.
#[gpui::test]
fn allow_opens_only_once_the_environments_whole_name_was_in_view(cx: &mut TestAppContext) {
    let (mut d, _) = window(cx);
    let guest = environment(&mut d, 2, "b", &"staging-of-the-parser-".repeat(40));
    guest.answer(cmd::HELPER_APPROVAL_ANSWER, Value::Null);
    d.cx.simulate_resize(gpui::size(gpui::px(683.), gpui::px(400.)));
    d.mailbox.scoped_event(guest.binding(), crate::event::HELPER_APPROVAL, short("1"), 64, || true);
    d.settle();
    d.look();
    d.arm_approval();
    d.click("approval-allow");
    assert!(d.drawn("approval-more") && guest.calls_of(cmd::HELPER_APPROVAL_ANSWER).is_empty(), "the name goes on below");
    let Some(Dialog::HelperApproval(view)) = d.dialog() else { panic!("the request is up") };
    let scroll = view.read_with(d.cx, |v, cx| v.keys.read(cx).scroll.clone());
    view.update(d.cx, |_, cx| {
        scroll.scroll_to_bottom();
        cx.notify();
    });
    d.settle();
    view.update(d.cx, |_, cx| cx.notify());
    d.settle();
    d.click("approval-allow");
    assert_eq!(guest.calls_of(cmd::HELPER_APPROVAL_ANSWER).len(), 1);
}

/// On the smallest screen that line leaves a short permission of an environment's
/// unscrolled. A request to start a helper has two rows more, and is scrolled first.
#[gpui::test]
fn a_short_permission_from_an_environment_is_allowed_unscrolled_on_a_small_screen(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    guest.answer(cmd::HELPER_APPROVAL_ANSWER, Value::Null);
    d.cx.simulate_resize(gpui::size(gpui::px(683.), gpui::px(400.)));
    let mut unscrolled = Vec::new();
    for (id, spawn) in [("1", false), ("2", true)] {
        let mut ask = super::super::approval::sample(spawn);
        ask["id"] = json!(id.repeat(32));
        d.mailbox.scoped_event(guest.binding(), crate::event::HELPER_APPROVAL, ask, 64, || true);
        d.settle();
        d.look();
        assert!(d.drawn("asks-environment"));
        d.arm_approval();
        unscrolled.push(!d.drawn("approval-more"));
        d.escape();
    }
    assert_eq!(unscrolled, [true, false]);
}

/// The id Tonarius gives a chat is whole beside a name of any length, and a longer one
/// gives way to the name.
#[gpui::test]
fn a_usual_id_is_whole_beside_a_long_name(cx: &mut TestAppContext) {
    const USUAL: &str = "c19b6e1f2a3c41";
    let mut d = open_as(cx, |host| host.answer(cmd::HELPER_APPROVAL_ANSWER, Value::Null));
    d.cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(620.)));
    let ids = [USUAL.to_owned(), USUAL.repeat(9)];
    d.cx.update(|_, cx| {
        let models = crate::target_models(&Target::ThisPc, cx).expect("the target");
        models.workspace.update(cx, |w, _| {
            let chat = w.state.find("c-parser").expect("the chat").clone();
            let more = ids.iter().map(|id| crate::state::Chat { id: id.clone(), ..chat.clone() });
            w.state.folders[0].chats.extend(more);
        });
    });
    let mut wide = Vec::new();
    for (n, (id, name)) in [(&ids[0], "Parser"), (&ids[0], LONG_CHAT), (&ids[1], LONG_CHAT)].into_iter().enumerate() {
        d.moves(&Target::ThisPc, id, name, 2);
        d.asks_for(&(n + 1).to_string(), id);
        d.look();
        let (chat, board, id) = (d.at("asks-chat"), d.at("asks-board"), d.at("asks-id"));
        let dialog = d.at("helper-approval");
        assert!(chat.right() <= board.left() && board.right() <= id.left() && id.right() < dialog.right(), "{chat:?} {board:?} {id:?}");
        wide.push((chat.size.width, id.size.width));
        d.escape();
    }
    assert_eq!(wide[0].1, wide[1].1, "the usual id is whole");
    assert!(wide[2].1 < wide[1].1 && wide[2].0 > wide[1].0, "the long one is cut for the name: {wide:?}");
}

/// However long the names are, the card keeps its size, and the board is whole
/// on it beside as much of the chat's name as there is room for.
#[gpui::test]
fn long_names_leave_the_chat_and_its_board_on_the_card(cx: &mut TestAppContext) {
    let (mut d, guest) = window(cx);
    let there = guest.binding().target;
    d.moves(&Target::ThisPc, "c-parser", LONG_CHAT, 2);
    d.moves(&there, "c-parser", LONG_CHAT, 2);
    let fits = |d: &mut D<'_>| {
        let (card, chat, board) = (d.at("request-card"), d.at("card-chat"), d.at("card-board"));
        assert!(card.size.height <= crate::scale::u(TALLEST), "{card:?}");
        assert!(chat.left() >= card.left() && chat.right() <= board.left() && board.right() < card.right(), "{chat:?} {board:?} {card:?}");
        assert!(chat.size.width > card.size.width * 0.4, "{chat:?} in {card:?}");
    };
    for sample in [super::super::approval::sample(false), super::super::approval::sample(true), super::super::approval::settings_sample()] {
        d.mailbox.event(crate::event::HELPER_APPROVAL, sample.clone());
        d.settle();
        fits(&mut d);
        d.mailbox.event(crate::event::HELPER_APPROVAL, json!({ "id": sample["id"] }));
        d.settle();
    }
    put(&mut d, &guest, request("long", 0)).unwrap();
    fits(&mut d);
}

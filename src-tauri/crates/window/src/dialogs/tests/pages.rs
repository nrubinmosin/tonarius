//! The list of question pages: what opens it, what each control asks the host for
//! and when it asks the person first, and the mark of a page not opened yet.
#![cfg(debug_assertions)]

use super::*;
use crate::dialogs::demo::{pages, unread_page};
use crate::dialogs::pages::Mark;
use crate::state::{Place, Status};
use cmd::{
    COPY_QUESTION_PAGE as COPY, LIST_QUESTION_PAGES as LIST, OPEN_QUESTION_PAGE as OPEN, PIN_QUESTION_PAGE as PIN,
    REMOVE_QUESTION_PAGE as REMOVE,
};

/// The window over a host that has the demo's pages and opens one as `opening`
/// says.
fn listed<'a>(cx: &'a mut TestAppContext, opening: Value) -> D<'a> {
    let mut d = open_as(cx, |host| {
        host.answer(LIST, pages());
        host.answer(OPEN, opening);
        host.answer(COPY, json!("Rules of the new grammar.html"));
        host.answer(REMOVE, json!({ "state": "removed" }));
    });
    d.cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(760.)));
    d.cx.update(|window, _| window.activate_window());
    d.settle();
    d
}

fn opened() -> Value {
    json!({ "state": "opened" })
}

fn mark(d: &mut D<'_>, chat: &str) -> Mark {
    d.cx.update(|_, cx| crate::dialogs::pages::mark(&Place::from(chat), cx))
}

fn shown(d: &mut D<'_>, chat: &str) -> Status {
    d.models.workspace.read_with(d.cx, |w, cx| w.shown_status(w.state.find(chat).unwrap(), cx))
}

fn tell(d: &mut D<'_>, what: Value) {
    d.mailbox.event(crate::host::event::QUESTION_PAGES, what);
    d.settle();
}

/// From the menu every page; from a chat's header and its menus that chat's, and
/// from there all of them.
#[gpui::test]
fn the_pages_open_from_the_menu_and_from_their_chat(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    d.click("title-menu");
    d.click("title-question-pages");
    assert_eq!(d.name(), Some("question-pages"));
    for page in ["pages-row-p-rules", "pages-row-p-names", "pages-row-p-cases", "pages-row-p-words", "pages-row-p-gone"] {
        assert!(d.drawn(page), "{page}");
    }
    assert!(d.drawn("pages-away-p-gone") && !d.drawn("pages-away-p-rules"), "why its answers cannot be sent");
    assert!(d.drawn("pages-new-p-cases") && !d.drawn("pages-new-p-rules"));
    assert!(!d.drawn("pages-all"));
    d.escape();
    for way in ["pane-1-pages", "pane-2-new-pages", "sidebar-pages-c-codex"] {
        d.click(way);
        assert_eq!(d.name(), Some("question-pages"), "{way}");
        let parsers = way == "pane-1-pages";
        assert_eq!((d.drawn("pages-row-p-rules"), d.drawn("pages-row-p-cases")), (parsers, !parsers), "{way}");
        d.click("pages-all");
        assert!(d.drawn("pages-row-p-rules") && d.drawn("pages-row-p-cases"), "{way}");
        d.escape();
        assert_eq!(d.name(), None);
    }
    d.click("pane-1-menu");
    d.click("menu-question-pages");
    assert!(d.drawn("pages-row-p-rules") && !d.drawn("pages-row-p-cases"));
    d.escape();
    let row = d.cx.debug_bounds("row-c-parser").unwrap().center();
    d.cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    d.cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    d.settle();
    d.click("sidebar-menu-question-pages");
    assert!(d.drawn("pages-row-p-rules") && !d.drawn("pages-row-p-cases"));
    assert!(d.calls(OPEN).is_empty(), "a page opens by its own button alone");
}

/// A page not opened yet marks its chat, which then waits for the person where it
/// is at rest; opened, the mark is the plain button.
#[gpui::test]
fn a_new_page_marks_its_chat_until_it_is_opened(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    assert_eq!(mark(&mut d, "c-codex"), Mark { all: 1, new: 1 });
    assert_eq!(mark(&mut d, "c-parser"), Mark { all: 2, new: 0 });
    assert_eq!(mark(&mut d, "c-notes"), Mark::default());
    assert_eq!((shown(&mut d, "c-codex"), shown(&mut d, "c-parser")), (Status::Waiting, Status::Resting));
    assert!(d.drawn("pane-2-new-pages") && !d.drawn("pane-2-pages") && d.drawn("pane-1-pages"));
    assert!(!d.drawn("status-questions"), "a page is no question of a report");
    let name = d.cx.debug_bounds("sidebar-name-c-codex").unwrap();
    assert!(name.size.width >= crate::scale::u(44.), "the chat is still to be told by its name: {name:?}");
    let mut now = pages();
    now[2]["page"]["new"] = false.into();
    d.host.answer(LIST, now);
    tell(&mut d, json!({ "what": "list" }));
    assert_eq!(mark(&mut d, "c-codex"), Mark { all: 1, new: 0 });
    assert_eq!(shown(&mut d, "c-codex"), Status::Resting);
    assert!(!d.drawn("pane-2-new-pages") && d.drawn("pane-2-pages") && !d.drawn("sidebar-pages-c-codex"));
}

/// One notification for a new page, by its chat's name; nothing comes up by
/// itself. What only the list shows is read while that is up.
#[gpui::test]
fn a_new_page_is_told_once_and_opens_nothing(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    let asked = d.calls(LIST).len();
    tell(&mut d, json!({ "what": "new", "id": "p-cases", "environment": null, "chat": "c-codex", "title": "Which cases\nstay\u{202e}?" }));
    let told: Vec<_> =
        d.host.desktop.notices.lock().unwrap().iter().map(|n| (n.title.clone(), n.body.clone(), n.chat_id.clone())).collect();
    let [(title, body, chat)] = &told[..] else { panic!("{told:?}") };
    assert_eq!((title.as_str(), chat.as_deref()), ("Codex has a question page", Some("c-codex")));
    assert!(body.starts_with("\u{201c}Lexer tests\u{201d} asks: Which cases") && !body.contains(['\n', '\u{202e}']), "{body}");
    assert_eq!((d.name(), d.calls(LIST).len()), (None, asked + 1));
    tell(&mut d, json!({ "what": "page" }));
    assert_eq!(d.calls(LIST).len(), asked + 1, "nothing outside the list shows it");
    d.drive("dialog", "pages");
    tell(&mut d, json!({ "what": "page" }));
    assert_eq!(d.calls(LIST).len(), asked + 3);
    tell(&mut d, json!({ "what": "other" }));
    assert_eq!(d.calls(LIST).len(), asked + 3);
}

/// The list is read once at a time, and once more for all that changed meanwhile.
#[gpui::test]
fn changes_while_the_list_is_read_are_read_after(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    let asked = d.calls(LIST).len();
    d.host.defer(LIST);
    for _ in 0..3 {
        tell(&mut d, json!({ "what": "list" }));
    }
    assert_eq!(d.calls(LIST).len(), asked + 1);
    assert!(d.host.resolve(LIST, Ok(json!([]))));
    d.settle();
    assert_eq!(d.calls(LIST).len(), asked + 2);
    assert!(d.host.resolve(LIST, Ok(pages())));
    d.settle();
    assert_eq!((d.calls(LIST).len(), mark(&mut d, "c-parser").all), (asked + 2, 2));
}

/// The button opens its page, once, and the list goes as the page is there.
#[gpui::test]
fn a_page_opens_by_its_button_and_the_list_goes(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    d.host.defer(OPEN);
    d.click("pane-1-pages");
    d.click("pages-open-p-rules");
    d.click("pages-open-p-rules");
    assert_eq!(d.calls(OPEN), [json!({ "id": "p-rules", "defaultBrowser": false })]);
    assert_eq!(d.name(), Some("question-pages"), "until it is there");
    assert!(d.host.resolve(OPEN, Ok(opened())));
    d.settle();
    assert_eq!(d.name(), None);
}

/// Why a page did not come is said with the way to try again, and by a
/// notification where the list is gone.
#[gpui::test]
fn a_page_that_does_not_open_says_why(cx: &mut TestAppContext) {
    let failed = || json!({ "state": "failed", "why": "The browser did not start." });
    let mut d = listed(cx, failed());
    d.drive("dialog", "pages");
    d.click("pages-open-p-rules");
    assert!(d.drawn("pages-not-opened"));
    d.click("pages-open-again");
    assert_eq!(d.calls(OPEN).len(), 2);
    assert!(d.drawn("pages-not-opened") && d.host.desktop.notices.lock().unwrap().is_empty());
    d.host.defer(OPEN);
    d.click("pages-open-again");
    d.escape();
    assert_eq!(d.name(), None);
    assert!(d.host.resolve(OPEN, Ok(failed())));
    d.settle();
    let told: Vec<_> = d.host.desktop.notices.lock().unwrap().iter().map(|n| n.body.clone()).collect();
    assert_eq!(told, ["The browser did not start."]);
}

/// The person's own browser is used after they agreed, each time anew.
#[gpui::test]
fn the_default_browser_is_used_after_a_yes_each_time(cx: &mut TestAppContext) {
    let mut d = listed(cx, json!({ "state": "noBrowser" }));
    d.drive("dialog", "pages");
    d.click("pages-open-p-rules");
    assert!(d.drawn("pages-ask"));
    d.click("pages-ask-no");
    assert!(!d.drawn("pages-ask") && d.name().is_some());
    assert_eq!(d.calls(OPEN).len(), 1, "a no opens nothing");
    d.click("pages-open-p-rules");
    d.host.answer(OPEN, opened());
    d.click("pages-ask-yes");
    let asked: Vec<_> = d.calls(OPEN).iter().map(|a| a["defaultBrowser"] == true).collect();
    assert_eq!(asked, [false, false, true]);
    assert_eq!(d.name(), None);
    d.host.answer(OPEN, json!({ "state": "noBrowser" }));
    d.drive("dialog", "pages");
    d.click("pages-open-p-rules");
    assert!(d.drawn("pages-ask"), "the yes was for that once");
}

/// Remove asks where answers would go that were not sent, and only there.
#[gpui::test]
fn answers_not_sent_are_removed_after_a_question(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    d.drive("dialog", "pages");
    d.click("pages-more-p-names");
    d.click("pages-menu-remove");
    assert_eq!(d.calls(REMOVE), [json!({ "id": "p-names", "agreed": null })], "its answers are in the chat");
    d.click("pages-more-p-rules");
    d.click("pages-menu-remove");
    assert_eq!(d.calls(REMOVE).len(), 1);
    d.escape();
    assert!(!d.drawn("pages-ask") && d.name().is_some(), "Esc is a no, and leaves the list up");
    d.click("pages-more-p-rules");
    d.click("pages-menu-remove");
    d.click("pages-ask-yes");
    assert_eq!(d.calls(REMOVE)[1..], [json!({ "id": "p-rules", "agreed": { "revision": 9, "sending": false } })]);
    assert!(!d.drawn("pages-ask"));
}

/// The list is older than what is kept: the host asks, and the person agrees to
/// what it has.
#[gpui::test]
fn a_removal_by_an_old_list_asks_by_what_is_kept(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    d.drive("dialog", "pages");
    d.host.defer(LIST);
    tell(&mut d, json!({ "what": "page" }));
    let asks = |revision: u64, sending: bool| json!({ "state": "asks", "unsent": { "revision": revision, "sending": sending } });
    d.host.answer(REMOVE, asks(5, false));
    d.click("pages-more-p-names");
    d.click("pages-menu-remove");
    assert!(d.drawn("pages-ask"), "the row still says that all of it was sent");
    // And once more, where more was saved while that question was up.
    d.host.answer(REMOVE, asks(6, true));
    d.click("pages-ask-yes");
    assert!(d.drawn("pages-ask"));
    d.host.answer(REMOVE, json!({ "state": "removed" }));
    d.click("pages-ask-yes");
    assert!(!d.drawn("pages-ask"));
    let agreed: Vec<_> = d.calls(REMOVE).iter().map(|args| args["agreed"].clone()).collect();
    assert_eq!(agreed, [Value::Null, json!({ "revision": 5, "sending": false }), json!({ "revision": 6, "sending": true })]);
}

/// A question is not changed for another as the person goes to answer it: what
/// came meanwhile is said in its own row.
#[gpui::test]
fn a_question_stays_while_another_page_has_one(cx: &mut TestAppContext) {
    let none = || json!({ "state": "noBrowser" });
    let mut d = listed(cx, none());
    d.drive("dialog", "pages");
    d.host.defer(OPEN);
    d.click("pages-open-p-rules");
    d.click("pages-open-p-names");
    assert!(d.host.resolve(OPEN, Ok(none())));
    d.settle();
    assert!(d.drawn("pages-ask"));
    assert!(d.host.resolve(OPEN, Ok(none())));
    d.settle();
    d.click("pages-ask-yes");
    let asked: Vec<_> = d.calls(OPEN).iter().map(|args| (args["id"].clone(), args["defaultBrowser"] == true)).collect();
    assert_eq!(asked, [(json!("p-rules"), false), (json!("p-names"), false), (json!("p-rules"), true)]);
    assert!(d.drawn("pages-undone-p-names") && !d.drawn("pages-undone-p-rules"));
    // Asked for again, it has its own question.
    d.click("pages-open-p-names");
    assert!(!d.drawn("pages-undone-p-names"));
    assert_eq!(d.calls(OPEN).len(), 4);
}

#[gpui::test]
fn a_page_is_pinned_and_copied_from_its_menu(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    d.drive("dialog", "pages");
    for (page, more, pinned) in [("p-rules", "pages-more-p-rules", true), ("p-names", "pages-more-p-names", false)] {
        d.click(more);
        d.click("pages-menu-pin");
        assert_eq!(d.calls(PIN).last(), Some(&json!({ "id": page, "pinned": pinned })));
        assert!(!d.drawn("pages-menu"));
    }
    d.click("pages-more-p-rules");
    d.click("pages-menu-copy");
    assert_eq!(d.calls(COPY), [json!({ "id": "p-rules" })]);
    assert!(d.drawn("pages-said"), "the name of the file");
    // A second press on the button puts the menu away.
    d.click("pages-more-p-rules");
    assert!(d.drawn("pages-menu"));
    d.click("pages-more-p-rules");
    assert!(!d.drawn("pages-menu"));
}

/// Tab goes round the list, and stays in a menu or a question while one is up.
#[gpui::test]
fn the_keyboard_works_the_list(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    d.drive("dialog", "pages c-parser");
    // The close box takes no keyboard: Open, "…", and so on by the rows.
    d.press("tab");
    d.press("tab");
    d.press("enter");
    assert!(d.drawn("pages-menu"));
    for _ in 0..2 {
        d.press("tab");
    }
    d.press("enter");
    assert!(d.drawn("pages-ask"), "the third line of the menu is Remove…");
    d.press("tab");
    d.press("enter");
    assert!(!d.drawn("pages-ask") && d.calls(REMOVE).is_empty(), "Cancel comes first");
    d.press("enter");
    assert!(d.drawn("pages-menu"), "the keyboard is back where it was");
    d.escape();
    assert!(!d.drawn("pages-menu") && d.name().is_some());
    d.escape();
    assert_eq!(d.name(), None);
}

/// A list that cannot be read says so, and a page that cannot can still go.
#[gpui::test]
fn what_cannot_be_read_is_said(cx: &mut TestAppContext) {
    let mut d = listed(cx, opened());
    d.host.fail(LIST, Some("The folder does not read."));
    d.drive("dialog", "pages");
    assert!(d.drawn("pages-unread") && d.drawn("pages-row-p-rules"), "with the rows as they were");
    d.host.fail(LIST, None);
    d.host.answer(LIST, json!([unread_page()]));
    d.click("pages-read-again");
    assert!(!d.drawn("pages-unread"));
    d.click("pages-open-p-torn");
    assert!(d.calls(OPEN).is_empty());
    d.click("pages-more-p-torn");
    d.click("pages-menu-copy");
    assert_eq!(d.calls(COPY), [json!({ "id": "p-torn" })], "its answers can be had");
    d.click("pages-more-p-torn");
    d.click("pages-menu-remove");
    d.click("pages-ask-yes");
    assert_eq!(d.calls(REMOVE), [json!({ "id": "p-torn", "agreed": { "revision": 3, "sending": false } })]);
    // One of which nothing can be had.
    let mut torn = unread_page();
    torn["copies"] = false.into();
    d.host.answer(LIST, json!([torn]));
    tell(&mut d, json!({ "what": "list" }));
    d.click("pages-more-p-torn");
    assert!(d.drawn("pages-menu-remove") && !d.drawn("pages-menu-copy"));
}

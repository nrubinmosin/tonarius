//! Folders made for chats, in New chat and as a chat is deleted.
#![cfg(debug_assertions)]

use super::*;
use crate::dialogs::approval::ARM;
use crate::dialogs::demo::{temporary_folder, temporary_folders};
use crate::temp_folders::ChatFolders;

const MADE: &str = r"C:\work\temp\tonarius-chats\chat-2026-11-19-4c81d2";

fn old(name: &str) -> String {
    format!(r"C:\work\temp\tonarius-chats\{name}")
}

/// The dialog, where two folders are there without a chat.
fn with_two(cx: &mut TestAppContext, first: impl FnOnce(&FakeHost)) -> D<'_> {
    open_as(cx, |host| {
        let folders = json!([temporary_folder("1f:2", "chat-b"), temporary_folder("1f:1", "chat-a")]);
        host.answer(cmd::TEMPORARY_FOLDERS, temporary_folders(folders));
        first(host);
    })
}

fn folder(v: &Entity<super::super::NewChat>, d: &mut D<'_>) -> String {
    v.read_with(d.cx, |v, _| v.folder.clone())
}

#[gpui::test]
fn a_new_one_is_made_as_the_chat_starts_and_not_before(cx: &mut TestAppContext) {
    let mut d = open(cx);
    let v = d.new_chat();
    let checks = d.calls(cmd::CHAT_FOLDER_CHECK).len();
    d.click("newchat-temporary");
    assert!(d.drawn("newchat-temporary-note") && !d.drawn("newchat-worktree"));
    let said = v.read_with(d.cx, |v, cx| v.said(cx).unwrap().0);
    assert!(said.contains(" in a new temporary folder"), "{said}");
    assert_eq!(d.calls(cmd::CHAT_FOLDER_CHECK).len(), checks, "no folder is there to look at");
    assert!(d.calls(cmd::TEMPORARY_FOLDER_MAKE).is_empty());
    assert!(v.read_with(d.cx, |v, _| v.can_create()));
    d.drive("newchat", "create");
    assert_eq!(d.name(), None);
    assert_eq!(d.calls(cmd::TEMPORARY_FOLDER_MAKE), [json!({})]);
    assert_eq!(d.calls(cmd::CHAT_FOLDER_CHECK).last(), Some(&json!({ "folder": MADE, "worktree": false })));
    let state = d.state();
    let chat = state.active.as_deref().and_then(|id| state.find(id)).expect("the new chat");
    assert_eq!(state.folder_of(&chat.id).unwrap().path, MADE);
    assert!(!chat.worktree);
    // The chat's folder is an ordinary one of the list from then on.
    assert_eq!(state.new_chat.last_folder.as_deref(), Some(MADE));
}

#[gpui::test]
fn closing_the_dialog_makes_none(cx: &mut TestAppContext) {
    let mut d = open(cx);
    d.new_chat();
    d.click("newchat-temporary");
    d.escape();
    assert_eq!(d.name(), None);
    assert!(d.calls(cmd::TEMPORARY_FOLDER_MAKE).is_empty());
    assert!(!d.state().folders.iter().any(|f| f.path.contains("tonarius-chats")), "nor is a folder that is not there kept");
}

#[gpui::test]
fn one_that_cannot_be_made_is_said_and_can_be_tried_again(cx: &mut TestAppContext) {
    let mut d = open(cx);
    let v = d.new_chat();
    let before = chat_ids(&d.state());
    d.host.fail(cmd::TEMPORARY_FOLDER_MAKE, Some("Could not create a temporary folder in C:\\work: the disk is full"));
    d.click("newchat-temporary");
    d.drive("newchat", "create");
    assert_eq!(d.name(), Some("new-chat"));
    assert!(d.drawn("newchat-error"));
    assert_eq!(chat_ids(&d.state()), before);
    d.host.fail(cmd::TEMPORARY_FOLDER_MAKE, None);
    assert!(v.read_with(d.cx, |v, _| v.can_create()));
    d.click("newchat-create");
    assert_eq!((d.name(), chat_ids(&d.state()).len()), (None, before.len() + 1));
}

/// The folder is there and the chat is not: the next try takes that folder, so
/// that no second one is left behind.
#[gpui::test]
fn a_chat_refused_after_its_folder_was_made_is_tried_again_in_it(cx: &mut TestAppContext) {
    let mut d = open(cx);
    let v = d.new_chat();
    d.click("newchat-temporary");
    d.host.answer(cmd::CHAT_FOLDER_CHECK, json!({ "refusal": "The folder is not there.", "inGit": false }));
    d.drive("newchat", "create");
    assert_eq!(folder(&v, &mut d), MADE);
    assert!(d.drawn("newchat-left-0"), "it stands with those without a chat");
    d.host.answer(cmd::CHAT_FOLDER_CHECK, json!({ "refusal": null, "inGit": false }));
    v.update(d.cx, |v, cx| v.refresh(cx));
    d.settle();
    d.drive("newchat", "create");
    assert_eq!(d.name(), None);
    assert_eq!(d.calls(cmd::TEMPORARY_FOLDER_MAKE).len(), 1);
}

#[gpui::test]
fn no_folder_is_made_for_an_account_that_is_gone(cx: &mut TestAppContext) {
    let mut d = open(cx);
    d.new_chat();
    d.click("newchat-temporary");
    d.host.answer(crate::cmd::LIST_ACCOUNTS, json!([]));
    d.drive("newchat", "create");
    assert!(d.calls(cmd::TEMPORARY_FOLDER_MAKE).is_empty());
    assert_eq!(d.name(), Some("new-chat"), "the page stays, and asks for an account");
}

#[gpui::test]
fn where_none_can_be_made_the_reason_is_said(cx: &mut TestAppContext) {
    let mut d = open_as(cx, |host| {
        let mut said = temporary_folders(json!([]));
        said["refusal"] = json!("Temporary folders would go in C:\\data\\tonarius-temp, which is in Tonarius's own folder.");
        host.answer(cmd::TEMPORARY_FOLDERS, said);
    });
    let v = d.new_chat();
    d.click("newchat-temporary");
    assert!(d.drawn("newchat-refusal") && !v.read_with(d.cx, |v, _| v.can_create()));
    d.click("newchat-folder-0");
    assert!(!d.drawn("newchat-refusal") && v.read_with(d.cx, |v, _| v.can_create()));
}

/// What the account would be asked there: Claude Code goes by the folders above,
/// and its box marks the folder once it is there.
#[gpui::test]
fn claude_codes_trust_is_told_by_the_folder_above_and_given_to_the_new_one(cx: &mut TestAppContext) {
    let mut d = open_as(cx, |host| host.answer(cmd::CLAUDE_FOLDER_TRUSTED, json!("asks")));
    d.new_chat();
    d.click("newchat-temporary");
    assert_eq!(d.calls(cmd::CLAUDE_FOLDER_TRUSTED).last().unwrap()["folder"], json!(r"C:\work"));
    d.click("newchat-trust");
    d.drive("newchat", "create");
    assert_eq!(d.calls(cmd::CLAUDE_TRUST_FOLDER).last().unwrap()["folder"], json!(MADE));

    let mut d = open(cx);
    d.new_chat();
    d.click("newchat-temporary");
    assert!(d.drawn("newchat-trust-through"), "trusted above: nothing to tick");
}

/// Codex's consent is for one folder by its identity: it is taken once that is there,
/// and for that folder alone.
#[gpui::test]
fn codexs_trust_is_for_the_folder_made_and_no_other(cx: &mut TestAppContext) {
    for (key, given) in [(MADE, true), (r"C:\work", false)] {
        let mut d = open_as(cx, |host| host.answer(cmd::CODEX_FOLDER_TRUSTED, json!({ "trusted": false, "project": null })));
        d.new_chat();
        d.drive("newchat", "account 2");
        d.click("newchat-temporary");
        d.click("newchat-trust");
        let project = json!({ "key": key, "canonicalPath": key, "fileId": null });
        d.host.answer(cmd::CODEX_FOLDER_TRUSTED, json!({ "trusted": false, "project": project }));
        d.drive("newchat", "create");
        let state = d.state();
        let chat = state.active.as_deref().and_then(|id| state.find(id)).expect("the new chat");
        assert_eq!(chat.codex_trust.as_ref().map(|trust| trust.key.as_str()), given.then_some(MADE), "{key}");
        d.cx.update(|window, _| window.remove_window());
        d.settle();
    }
}

#[gpui::test]
fn those_without_a_chat_are_a_group_and_open_again(cx: &mut TestAppContext) {
    let mut d = with_two(cx, |_| {});
    let v = d.new_chat();
    d.click("newchat-left-1");
    assert_eq!(folder(&v, &mut d), old("chat-a"));
    assert!(d.drawn("newchat-temporary-note") && !d.drawn("newchat-left-1-x"), "it goes only from Settings");
    d.drive("newchat", "create");
    let chat = chat_ids(&d.state()).into_iter().find(|id| d.state().folder_of(id).is_some_and(|f| f.path == old("chat-a")));
    assert!(chat.is_some() && d.calls(cmd::TEMPORARY_FOLDER_MAKE).is_empty());
    // With a chat again, it stands among the folders worked in.
    let v = d.new_chat();
    assert!(!d.drawn("newchat-left-1"));
    let recent = v.read_with(d.cx, |v, cx| v.folder_rows(cx).into_iter().map(|row| row.path).collect::<Vec<_>>());
    assert!(recent.contains(&old("chat-a")), "{recent:?}");
}

/// Without the chat list nobody can tell which have none. The dialog says itself that
/// it waits for it.
#[gpui::test]
fn none_is_offered_before_the_chat_list_is_read(cx: &mut TestAppContext) {
    let mut d = with_two(cx, |host| host.defer(crate::cmd::WINDOW_STATE));
    d.new_chat();
    assert!(d.calls(cmd::TEMPORARY_FOLDERS).iter().all(|asked| *asked == json!({ "chats": [], "whole": false })));
    assert!(!d.drawn("newchat-left-0"));
    assert!(d.host.resolve(crate::cmd::WINDOW_STATE, Ok(crate::demo::kept(&crate::demo::chats_state(2, true)))));
    d.settle();
    assert_eq!(d.calls(cmd::TEMPORARY_FOLDERS).last().unwrap()["whole"], json!(true));
    assert!(d.drawn("newchat-left-1"));
}

#[gpui::test]
fn none_is_offered_while_the_chat_list_is_frozen(cx: &mut TestAppContext) {
    let mut d = with_two(cx, |_| {});
    d.new_chat();
    assert!(d.drawn("newchat-left-0") && !d.drawn("newchat-left-waits"));
    let ws = d.models.workspace.clone();
    ws.update(d.cx, |w, cx| w.freeze(cx));
    d.settle();
    assert!(!d.drawn("newchat-left-0") && d.drawn("newchat-left-waits"));
    ws.update(d.cx, |w, cx| w.thaw(cx));
    d.settle();
    assert!(d.drawn("newchat-left-0") && !d.drawn("newchat-left-waits"));
}

#[gpui::test]
fn a_clean_list_with_a_loss_notice_waits_for_the_host_to_acknowledge_ok(cx: &mut TestAppContext) {
    let mut d = with_two(cx, |host| {
        let mut state = crate::demo::kept(&crate::demo::chats_state(2, true));
        state["lossMark"] = json!(r"C:\data\window\chats.unreadable-1-abcdef.json");
        state["aside"] = state["lossMark"].clone();
        host.answer(crate::cmd::WINDOW_STATE, state);
    });
    d.new_chat();
    assert!(!d.drawn("newchat-left-0") && d.drawn("newchat-left-waits"));
    let workspace = d.models.workspace.clone();
    assert!(workspace.read_with(d.cx, |w, _| w.notices().iter().any(|n| n.key == "aside" && n.ok)));
    d.host.defer(crate::cmd::WINDOW_STATE);
    workspace.update(d.cx, |w, cx| w.dismiss("aside", cx));
    d.settle();
    assert_eq!(
        d.calls(crate::cmd::WINDOW_STATE).last().unwrap()["acknowledgeLoss"],
        json!(r"C:\data\window\chats.unreadable-1-abcdef.json")
    );
    assert!(!d.drawn("newchat-left-0"));
    assert!(d.host.resolve(crate::cmd::WINDOW_STATE, Ok(Value::Null)));
    d.settle();
    assert!(d.drawn("newchat-left-0") && !d.drawn("newchat-left-waits"));
}

/// The core is told where each chat works: what it calls left behind goes by it.
#[gpui::test]
fn the_core_is_told_where_each_chat_works(cx: &mut TestAppContext) {
    let mut d = open(cx);
    d.new_chat();
    let asked: Vec<ChatFolders> = serde_json::from_value(d.calls(cmd::TEMPORARY_FOLDERS).last().unwrap()["chats"].clone()).unwrap();
    let state = d.state();
    assert_eq!(asked.iter().map(|chat| chat.id.clone()).collect::<Vec<_>>(), chat_ids(&state));
    for chat in &asked {
        assert_eq!(chat.paths[0], state.folder_of(&chat.id).unwrap().path);
    }
}

/// Up and Down go through all of the rows, past the headings between them.
#[gpui::test]
fn the_arrows_go_through_every_group(cx: &mut TestAppContext) {
    let mut d = with_two(cx, |_| {});
    let v = d.new_chat();
    let recent = v.read_with(d.cx, |v, cx| v.folder_rows(cx).len());
    let on = |d: &mut D<'_>| d.cx.update(|window, cx| v.read(cx).focused(window, cx)).unwrap_or_default();
    for _ in 0..80 {
        d.press("tab");
        if on(&mut d).starts_with("newchat-folder-") {
            break;
        }
    }
    for _ in 0..recent {
        d.press("up");
    }
    assert_eq!(on(&mut d), "newchat-temporary");
    d.press("up");
    assert_eq!(on(&mut d), "newchat-temporary");
    for _ in 0..recent + 1 {
        d.press("down");
    }
    assert_eq!(on(&mut d), "newchat-left-0");
    d.press("down");
    d.press("down");
    assert_eq!(on(&mut d), "newchat-left-1");
    d.press("enter");
    assert_eq!(folder(&v, &mut d), old("chat-a"));
}

// ------------------------------------------------------------ deleting a chat

/// The chat `c-notes` is in a temporary folder, of which the core says `more`.
fn of_notes(d: &mut D<'_>, more: Value) {
    let mut said = temporary_folder("1f:2", "chat-b");
    said["chats"] = json!(["c-notes"]);
    for (key, value) in more.as_object().unwrap() {
        said[key] = value.clone();
    }
    d.host.answer(cmd::TEMPORARY_FOLDERS, temporary_folders(json!([said])));
}

#[gpui::test]
fn delete_waits_for_the_folder_reply_and_the_new_buttons_to_arm(cx: &mut TestAppContext) {
    let mut d = open(cx);
    d.host.defer(cmd::TEMPORARY_FOLDERS);
    d.drive("dialog", "delete c-notes");
    let cancel = d.cx.debug_bounds("delete-cancel").unwrap();
    d.press("enter");
    assert_eq!(d.name(), Some("delete"));
    d.click("delete-yes");
    assert!(!d.drawn("delete-both"));
    assert!(d.calls(cmd::DELETE_SESSION).is_empty());

    let mut folder = temporary_folder("1f:2", "chat-b");
    folder["chats"] = json!(["c-notes"]);
    assert!(d.host.resolve(cmd::TEMPORARY_FOLDERS, Ok(temporary_folders(json!([folder])))));
    d.settle();
    assert!(d.drawn("delete-folder-path"));
    d.cx.simulate_click(cancel.center(), Modifiers::none());
    d.settle();
    d.press("enter");
    d.click("delete-yes");
    d.click("delete-both");
    assert_eq!(d.name(), Some("delete"));
    assert!(d.calls(cmd::DELETE_SESSION).is_empty());
    wait_for_delete(&mut d);
    d.click("delete-yes");
    assert_eq!(d.calls(cmd::DELETE_SESSION).len(), 1);
    assert!(d.calls(cmd::TEMPORARY_FOLDER_DELETE).is_empty());
}

fn wait_for_delete(d: &mut D<'_>) {
    d.cx.executor().advance_clock(ARM);
    d.settle();
}

#[gpui::test]
fn a_pending_folder_reply_can_be_canceled(cx: &mut TestAppContext) {
    let mut d = open(cx);
    d.host.defer(cmd::TEMPORARY_FOLDERS);
    for close in ["delete-cancel", "escape", "delete-close"] {
        d.drive("dialog", "delete c-notes");
        if close == "escape" {
            d.escape();
        } else {
            d.click(close);
        }
        assert_eq!(d.name(), None);
        assert!(d.host.resolve(cmd::TEMPORARY_FOLDERS, Err("folder look failed".into())));
        d.settle();
    }
}

#[gpui::test]
fn a_reply_without_a_folder_keeps_the_layout_and_allows_deletion_at_once(cx: &mut TestAppContext) {
    for reply in [Err("folder look failed".into()), Ok(temporary_folders(json!([])))] {
        let mut d = open(cx);
        d.host.defer(cmd::TEMPORARY_FOLDERS);
        d.drive("dialog", "delete c-notes");
        let cancel = d.cx.debug_bounds("delete-cancel").unwrap();
        let frame = d.cx.debug_bounds("delete").unwrap();
        assert!(d.host.resolve(cmd::TEMPORARY_FOLDERS, reply));
        d.settle();
        assert_eq!(d.cx.debug_bounds("delete-cancel"), Some(cancel));
        assert_eq!(d.cx.debug_bounds("delete"), Some(frame));
        d.click("delete-yes");
        assert_eq!(d.calls(cmd::DELETE_SESSION).len(), 1);
        d.cx.update(|window, _| window.remove_window());
        d.settle();
    }
}

#[gpui::test]
fn a_chats_folder_stays_by_the_main_button_and_goes_by_the_other(cx: &mut TestAppContext) {
    for (button, goes) in [("delete-yes", false), ("delete-both", true)] {
        let mut d = open(cx);
        of_notes(&mut d, json!({}));
        d.drive("dialog", "delete c-notes");
        assert!(d.drawn("delete-folder-path"));
        wait_for_delete(&mut d);
        d.click(button);
        assert_eq!(d.name(), None);
        assert_eq!(d.calls(cmd::DELETE_SESSION), [json!({ "id": "c-notes" })]);
        let deleted = d.calls(cmd::TEMPORARY_FOLDER_DELETE);
        assert_eq!(deleted.len(), usize::from(goes), "{button}");
        if let Some(asked) = deleted.first() {
            assert_eq!((asked["id"].clone(), asked["path"].clone()), (json!("1f:2"), json!(old("chat-b"))));
            assert_eq!(asked["whole"], json!(true));
            let chats: Vec<ChatFolders> = serde_json::from_value(asked["chats"].clone()).unwrap();
            assert!(chats.iter().all(|chat| chat.id != "c-notes"), "the chat is no longer one that uses it");
        }
        assert_eq!(d.models.workspace.read_with(d.cx, |w, _| w.admitted_for_tests()), 0);
        d.cx.update(|window, _| window.remove_window());
        d.settle();
    }
}

/// One that was lost from the list may work there too.
#[gpui::test]
fn no_folder_goes_while_chats_of_the_list_are_lost(cx: &mut TestAppContext) {
    let mut d = open_as(cx, |host| {
        let mut state = crate::demo::kept(&crate::demo::chats_state(2, true));
        state["kept"] = json!(r"C:\data\window\chats.old.json");
        state["saved"]["folders"][0]["chats"][0]["provider"] = json!("gemini");
        host.answer(crate::cmd::WINDOW_STATE, state);
    });
    of_notes(&mut d, json!({}));
    d.drive("dialog", "delete c-notes");
    assert_eq!(d.calls(cmd::TEMPORARY_FOLDERS).last().unwrap()["whole"], json!(false));
    wait_for_delete(&mut d);
    d.click("delete-both");
    assert!(d.calls(cmd::TEMPORARY_FOLDER_DELETE).is_empty());
    let said = d.models.workspace.read_with(d.cx, |w, _| w.notices().into_iter().map(|n| n.text).collect::<String>());
    assert!(said.contains(&old("chat-b")) && said.contains("could not be read"), "{said}");
}

/// Enter does what the main button does: the files stay.
#[gpui::test]
fn enter_keeps_the_folder(cx: &mut TestAppContext) {
    let mut d = open(cx);
    of_notes(&mut d, json!({}));
    d.drive("dialog", "delete c-notes");
    wait_for_delete(&mut d);
    d.press("enter");
    assert_eq!(d.calls(cmd::DELETE_SESSION).len(), 1);
    assert!(d.calls(cmd::TEMPORARY_FOLDER_DELETE).is_empty());
}

#[gpui::test]
fn a_folder_goes_only_once_the_session_is_gone(cx: &mut TestAppContext) {
    let mut d = open(cx);
    of_notes(&mut d, json!({}));
    d.host.defer(cmd::DELETE_SESSION);
    d.drive("dialog", "delete c-notes");
    wait_for_delete(&mut d);
    d.click("delete-both");
    assert!(d.calls(cmd::TEMPORARY_FOLDER_DELETE).is_empty());
    assert!(d.host.resolve(cmd::DELETE_SESSION, Ok(Value::Null)));
    d.settle();
    assert_eq!(d.calls(cmd::TEMPORARY_FOLDER_DELETE).len(), 1);

    let mut d = open(cx);
    of_notes(&mut d, json!({}));
    d.host.fail(cmd::DELETE_SESSION, Some("the session does not stop"));
    d.drive("dialog", "delete c-notes");
    wait_for_delete(&mut d);
    d.click("delete-both");
    assert!(d.calls(cmd::TEMPORARY_FOLDER_DELETE).is_empty(), "what runs in it may still run");
    let said = d.models.workspace.read_with(d.cx, |w, _| w.notices().into_iter().map(|n| n.text).collect::<String>());
    assert!(said.contains(&old("chat-b")), "{said}");
}

#[gpui::test]
fn a_folder_that_was_not_deleted_is_said_with_its_path(cx: &mut TestAppContext) {
    let mut d = open(cx);
    of_notes(&mut d, json!({}));
    d.host.fail(cmd::TEMPORARY_FOLDER_DELETE, Some("Nothing was deleted: notes.md is open in another program"));
    d.drive("dialog", "delete c-notes");
    wait_for_delete(&mut d);
    d.click("delete-both");
    assert!(d.state().find("c-notes").is_none());
    let said = d.models.workspace.read_with(d.cx, |w, _| w.notices().into_iter().map(|n| n.text).collect::<String>());
    assert!(said.contains(&old("chat-b")) && said.contains("notes.md"), "{said}");
}

#[gpui::test]
fn a_folder_something_else_works_in_cannot_go_with_the_chat(cx: &mut TestAppContext) {
    for held in [json!({ "chats": ["c-notes", "c-parser"] }), json!({ "helpers": true, "used": "A helper still works in this folder." })] {
        let mut d = open(cx);
        of_notes(&mut d, held);
        d.drive("dialog", "delete c-notes");
        wait_for_delete(&mut d);
        d.click("delete-both");
        d.drive("deletechat", "both");
        assert_eq!(d.name(), Some("delete"));
        assert!(d.calls(cmd::DELETE_SESSION).is_empty() && d.calls(cmd::TEMPORARY_FOLDER_DELETE).is_empty());
        d.click("delete-yes");
        assert_eq!(d.calls(cmd::DELETE_SESSION).len(), 1);
        d.cx.update(|window, _| window.remove_window());
        d.settle();
    }
}

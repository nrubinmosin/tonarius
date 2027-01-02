//! Settings → Disk space: the folders made for chats that have none.

use super::*;
use crate::dialogs::cmd as chats;
use crate::dialogs::demo::{disk, disk_of_a_guest, temporary_folder, temporary_folders};

fn on_disk(f: &mut Fixture<'_>) -> Entity<SettingsPanel> {
    f.cx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(1300.)));
    let panel = f.settings();
    press(f, "settings-page-disk");
    panel
}

fn drawn(f: &mut Fixture<'_>, id: &'static str) -> bool {
    f.cx.debug_bounds(id).is_some()
}

#[gpui::test]
fn they_are_read_as_the_page_is_shown_and_deleted_after_a_yes(cx: &mut TestAppContext) {
    let mut f = open_as(cx, disk);
    let panel = f.settings();
    assert!(f.calls(chats::TEMPORARY_FOLDERS).is_empty(), "the other pages look at no folder");
    drop(panel);
    let panel = on_disk(&mut f);
    assert_eq!(f.calls(chats::TEMPORARY_FOLDER_SIZE).len(), 3);
    assert_eq!(panel.update(f.cx, |v, cx| v.lines(cx))[5], "3 folders without a chat");
    f.host.fail(chats::TEMPORARY_FOLDER_DELETE, None);
    press(&mut f, "settings-disk-delete-1");
    let (title, body) = panel.update(f.cx, |v, cx| v.asking(cx)).expect("it asks");
    let path = r"C:\work\temp\tonarius-chats\chat-2026-11-12-9e41b7";
    assert!(title.contains("chat-2026-11-12-9e41b7") && body.contains(path), "{title} {body}");
    press(&mut f, "settings-ask-no");
    assert!(f.calls(chats::TEMPORARY_FOLDER_DELETE).is_empty());
    press(&mut f, "settings-disk-delete-1");
    f.host.answer(chats::TEMPORARY_FOLDERS, temporary_folders(json!([temporary_folder("1f:4", "chat-2026-11-18-a02c5d")])));
    press(&mut f, "settings-ask-yes");
    let asked = f.calls(chats::TEMPORARY_FOLDER_DELETE);
    assert_eq!((asked.len(), asked[0]["id"].clone(), asked[0]["path"].clone()), (1, json!("1f:3"), json!(path)));
    assert!(asked[0]["chats"].is_array() && asked[0]["whole"] == json!(true));
    assert!(drawn(&mut f, "settings-disk-delete-0") && !drawn(&mut f, "settings-disk-delete-1"));
}

#[gpui::test]
fn a_deletion_that_failed_says_why_with_the_path_and_can_be_tried_again(cx: &mut TestAppContext) {
    let mut f = open_as(cx, disk);
    let panel = on_disk(&mut f);
    press(&mut f, "settings-disk-delete-0");
    press(&mut f, "settings-ask-yes");
    let (title, body) = panel.update(f.cx, |v, cx| v.asking(cx)).expect("it says so");
    assert_eq!(title, "Could not delete the folder");
    assert!(body.contains("chat-2026-11-18-a02c5d") && body.contains("used by another process"), "{body}");
    assert!(drawn(&mut f, "settings-disk-delete-2"), "all of them are listed still");
    press(&mut f, "settings-ask-yes");
    assert_eq!(f.calls(chats::TEMPORARY_FOLDER_DELETE).len(), 2);
}

#[gpui::test]
fn one_with_a_chat_is_not_offered(cx: &mut TestAppContext) {
    let mut used = temporary_folder("1f:2", "chat-b");
    used["chats"] = json!(["c-notes"]);
    let mut f = open_as(cx, |host| host.answer(chats::TEMPORARY_FOLDERS, temporary_folders(json!([used]))));
    on_disk(&mut f);
    assert!(!drawn(&mut f, "settings-disk-delete-0"));
}

#[gpui::test]
fn open_shows_it_in_the_file_manager(cx: &mut TestAppContext) {
    let mut f = open_as(cx, disk);
    on_disk(&mut f);
    press(&mut f, "settings-disk-open-0");
    let path = r"C:\work\temp\tonarius-chats\chat-2026-11-18-a02c5d";
    assert_eq!(f.calls(crate::cmd::OPEN_SESSION_FOLDER), [json!({ "path": path })]);
}

/// A chat list that is not there has no say over which folders are without a chat: none
/// is asked for or offered until it is, and the page says why.
#[gpui::test]
fn none_is_offered_before_the_chat_list_is_read(cx: &mut TestAppContext) {
    let mut f = open_as(cx, |host| {
        disk(host);
        host.defer(crate::cmd::WINDOW_STATE);
    });
    let ws = f.view.read_with(f.cx, |v, _| v.models().workspace.clone());
    on_disk(&mut f);
    for failed in [false, true] {
        if failed {
            assert!(f.host.resolve(crate::cmd::WINDOW_STATE, Ok(json!({ "readError": "in use" }))));
            f.cx.run_until_parked();
        }
        assert!(f.calls(chats::TEMPORARY_FOLDERS).is_empty(), "failed: {failed}");
        assert!(drawn(&mut f, "settings-disk-waits") && !drawn(&mut f, "settings-disk-delete-0"));
    }
    ws.update(f.cx, |w, cx| w.retry("read", cx));
    f.cx.run_until_parked();
    assert!(f.host.resolve(crate::cmd::WINDOW_STATE, Ok(crate::demo::kept(&crate::demo::chats_state(2, true)))));
    f.cx.run_until_parked();
    let asked = f.calls(chats::TEMPORARY_FOLDERS);
    assert_eq!((asked.len(), asked[0]["whole"].clone()), (1, json!(true)));
    assert!(!drawn(&mut f, "settings-disk-waits") && drawn(&mut f, "settings-disk-delete-0"));
}

/// Nor has one that did not all read, until the person has seen what it lacks.
#[gpui::test]
fn none_is_offered_while_chats_of_the_list_are_lost(cx: &mut TestAppContext) {
    for (notice, saved) in [("kept", true), ("aside", false)] {
        let mut f = open_as(cx, |host| {
            disk(host);
            let mut state = crate::demo::kept(&crate::demo::chats_state(2, true));
            state[notice] = json!(r"C:\data\window\chats.old.json");
            if saved {
                state["saved"]["folders"][0]["chats"][0]["provider"] = json!("gemini");
            } else {
                state["saved"] = Value::Null;
            }
            host.answer(crate::cmd::WINDOW_STATE, state);
        });
        let ws = f.view.read_with(f.cx, |v, _| v.models().workspace.clone());
        on_disk(&mut f);
        assert!(f.calls(chats::TEMPORARY_FOLDERS).is_empty() && drawn(&mut f, "settings-disk-waits"), "{notice}");
        ws.update(f.cx, |w, cx| w.dismiss(notice, cx));
        f.cx.run_until_parked();
        assert!(drawn(&mut f, "settings-disk-delete-0"), "{notice}");
        f.cx.update(|window, _| window.remove_window());
        f.cx.run_until_parked();
    }
}

/// An update that is being installed stops the list: a yes given before it deletes
/// nothing.
#[gpui::test]
fn nothing_is_deleted_while_the_chat_list_is_frozen(cx: &mut TestAppContext) {
    let mut f = open_as(cx, disk);
    let ws = f.view.read_with(f.cx, |v, _| v.models().workspace.clone());
    let panel = on_disk(&mut f);
    f.host.fail(chats::TEMPORARY_FOLDER_DELETE, None);
    press(&mut f, "settings-disk-delete-0");
    ws.update(f.cx, |w, cx| w.freeze(cx));
    f.cx.run_until_parked();
    press(&mut f, "settings-ask-yes");
    assert!(f.calls(chats::TEMPORARY_FOLDER_DELETE).is_empty());
    let (_, body) = panel.update(f.cx, |v, cx| v.asking(cx)).expect("it says so");
    assert!(body.contains("Nothing was deleted") && body.contains("update is being installed"), "{body}");
    press(&mut f, "settings-ask-no");
    assert!(drawn(&mut f, "settings-disk-waits") && !drawn(&mut f, "settings-disk-delete-0"));
    ws.update(f.cx, |w, cx| w.thaw(cx));
    f.cx.run_until_parked();
    assert!(drawn(&mut f, "settings-disk-delete-0"));
}

/// An environment's link is up before its list is.
#[gpui::test]
fn an_environments_wait_for_its_own_chat_list(cx: &mut TestAppContext) {
    let id = "b".repeat(32);
    let row =
        json!({ "id": id, "name": "dev-box", "status": "Running", "containerId": "c", "volume": "tonarius-dev-box", "fingerprint": "f" });
    let mut f = open_as(cx, |host| {
        disk(host);
        host.answer(cmd::ENVIRONMENT_LIST, json!({ "revision": 1, "available": true, "canCreate": true, "environments": [row] }));
    });
    let (_, guest) = accounts_targets::add_as(&mut f, "dev-box", 'b', "up", |host| {
        disk_of_a_guest(host);
        host.defer(crate::cmd::WINDOW_STATE);
    });
    on_disk(&mut f);
    let waits: &'static str = Box::leak(format!("settings-disk-waits-{id}").into_boxed_str());
    let delete: &'static str = Box::leak(format!("settings-disk-delete-{id}-0").into_boxed_str());
    assert!(guest.calls_of(chats::TEMPORARY_FOLDERS).is_empty());
    assert!(drawn(&mut f, waits) && !drawn(&mut f, delete));
    assert!(drawn(&mut f, "settings-disk-delete-0"), "This PC's do not wait for it");
    assert!(guest.resolve(crate::cmd::WINDOW_STATE, Ok(crate::demo::kept(&crate::demo::chats_state(1, true)))));
    f.cx.run_until_parked();
    assert_eq!(guest.calls_of(chats::TEMPORARY_FOLDERS).len(), 1);
    assert!(!drawn(&mut f, waits) && drawn(&mut f, delete));
}

/// A running environment's are asked of its own core; one that does not run is left
/// as it is.
#[gpui::test]
fn environments_show_theirs_while_they_run_and_none_is_started(cx: &mut TestAppContext) {
    let row = |hex: char, name: &str, status: &str| {
        json!({ "id": hex.to_string().repeat(32), "name": name, "status": status, "containerId": "c", "volume": format!("tonarius-{name}"),
                "fingerprint": "f" })
    };
    let rows = [row('b', "dev-box", "Running"), row('d', "staging", "Stopped")];
    let mut f = open_as(cx, |host| {
        host.answer(cmd::ENVIRONMENT_LIST, json!({ "revision": 1, "available": true, "canCreate": true, "environments": rows }));
    });
    let (_, guest) = accounts_targets::add(&mut f, "dev-box", 'b', "up");
    disk_of_a_guest(&guest);
    guest.answer(chats::TEMPORARY_FOLDER_DELETE, Value::Null);
    on_disk(&mut f);
    let (box_row, box_button) = (format!("settings-disk-delete-{}-0", "b".repeat(32)), "settings-ask-yes");
    let box_row: &'static str = Box::leak(box_row.into_boxed_str());
    press(&mut f, box_row);
    press(&mut f, box_button);
    let asked = guest.calls_of(chats::TEMPORARY_FOLDER_DELETE);
    assert_eq!(asked[0]["path"], json!("/home/agent/projects/tonarius-temp/chat-2026-11-02-5bd018"));
    assert!(f.calls(chats::TEMPORARY_FOLDER_DELETE).is_empty(), "This PC is not asked of it");
    assert!(f.calls(cmd::ENVIRONMENT_START).is_empty());
}

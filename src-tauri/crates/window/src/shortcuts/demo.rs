//! What a core answers the page in the scenes and the tests, and its scenes.

use super::own::{COMMAND, MAX_BINDINGS};
use crate::demo::{FakeHost, Scene};
use serde_json::{Value, json};

/// A file of each CLI, read: of Claude Code's one binding, one key cleared,
/// one action nobody knows, and one key Tonarius takes.
pub(crate) fn keys(args: &Value) -> Value {
    let claude = args["provider"] == "claude";
    let name = args["name"].as_str().unwrap_or_default();
    let own = |context: &str, action: Option<&str>, key: &str| json!({ "context": context, "action": action, "keys": [key], "odd": false });
    let path = match (cfg!(windows), claude) {
        (true, true) => format!("C:\\Users\\me\\tonarius-accounts\\anthropic\\{name}\\keybindings.json"),
        (true, false) => format!("C:\\Users\\me\\tonarius-accounts\\openai\\{name}\\config.toml"),
        (false, true) => format!("/home/me/tonarius-accounts/anthropic/{name}/keybindings.json"),
        (false, false) => format!("/home/me/tonarius-accounts/openai/{name}/config.toml"),
    };
    let file = if claude {
        let bindings = [
            own("Chat", Some("chat:externalEditor"), "ctrl+e"),
            own("Chat", None, "ctrl+s"),
            own("Chat", Some("chat:stash"), "ctrl+shift+n"),
            own("Chat", Some("chat:somethingNew"), "alt+y"),
        ];
        json!({ "state": "read", "bindings": bindings, "cut": false })
    } else {
        json!({ "state": "missing" })
    };
    let version = if claude { "2.1.361" } else { super::cli::CODEX_VERSION };
    json!({ "path": path, "file": file, "chatVersion": args["session"].is_string().then_some(version) })
}

pub(crate) fn answer(host: &FakeHost) {
    host.respond(COMMAND, keys);
}

/// An environment's core, whose files are Linux's on any system.
pub(crate) fn answer_guest(host: &FakeHost) {
    host.respond(COMMAND, |args| {
        let mut answer = keys(args);
        answer["path"] = json!("/home/agent/accounts/anthropic/work/keybindings.json");
        answer
    });
}

pub(crate) fn scenes() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("shortcuts-tonarius", vec!["panel shortcuts"]),
        ("shortcuts-claude", vec!["panel shortcuts", "shortcuts claude"]),
        ("shortcuts-clashes", vec!["panel shortcuts", "shortcuts claude", "shortcuts-show clashes"]),
        ("shortcuts-codex", vec!["panel shortcuts", "shortcuts codex"]),
        ("shortcuts-unread", vec!["panel shortcuts", "shortcuts codex"]),
        ("shortcuts-cut", vec!["panel shortcuts", "shortcuts claude", "shortcuts-show yours"]),
        ("shortcuts-refused", vec!["panel shortcuts", "shortcuts codex", "shortcuts-show yours"]),
        ("shortcuts-accounts", vec!["panel shortcuts", "shortcuts claude", "shortcuts-accounts"]),
        ("shortcuts-guest", vec!["panel shortcuts", "shortcuts claude", "shortcuts-account work/work"]),
        ("shortcuts-listening", vec!["panel shortcuts", "shortcuts-press"]),
        ("shortcuts-key", vec!["panel shortcuts", "shortcuts-key ctrl-n"]),
        ("shortcuts-key-arrives", vec!["panel shortcuts", "shortcuts-key ctrl-shift-b"]),
        ("shortcuts-empty", vec!["panel shortcuts", "shortcuts claude", "shortcuts-find zebra"]),
    ]
}

pub(crate) fn scene(scene: &mut Scene) {
    scene.kept = crate::demo::kept(&crate::demo::chats_state(2, true));
}

/// The scenes whose file is another than `keys` tells.
pub(crate) fn file_of(host: &FakeHost, name: &str) {
    let file = match name {
        "shortcuts-unread" => json!({ "state": "unread", "why": "it does not parse as TOML (line 12)" }),
        "shortcuts-refused" => {
            let own = |context: &str, action: &str, key: &str| json!({ "context": context, "action": action, "keys": [key], "odd": false });
            let bindings = [
                own("global", "copy", "ctrl-t"),
                own("global", "hide_pane", "ctrl-a"),
                own("global", "open_external_editor", "f8"),
                own("editor", "insert_newline", "enter"),
            ];
            json!({ "state": "read", "bindings": bindings, "cut": false })
        }
        "shortcuts-cut" => {
            let long = "a name nobody gives a key, as a file can say anything at all in its place ".repeat(2);
            let own = |i: usize| {
                let key = if i == 0 { long.trim()[..110].to_owned() } else { format!("alt+{}", char::from(b'a' + (i % 26) as u8)) };
                let action = if i == 0 { format!("chat:{}", "stash".repeat(20)) } else { "chat:stash".into() };
                json!({ "context": "Chat", "action": action, "keys": [key], "odd": false })
            };
            json!({ "state": "read", "bindings": (0..MAX_BINDINGS).map(own).collect::<Vec<_>>(), "cut": true })
        }
        _ => return,
    };
    let path = if name == "shortcuts-cut" { "keybindings.json" } else { "config.toml" };
    let answer = json!({ "path": format!("/home/me/accounts/work/{path}"), "file": file, "chatVersion": null });
    host.respond(COMMAND, move |_| answer.clone());
}

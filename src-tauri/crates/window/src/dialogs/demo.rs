//! The dialogs' fixtures: what the fake host answers each of their commands
//! with in the tests and the shots, two main Claude Code models and two older
//! ones under "Older" (one that takes no effort), two Codex ones, levels with
//! hints, a few helpers under a chat and a conversation to watch.

use super::cmd;
use crate::demo::FakeHost;
use crate::term::paste::Provider;
use serde_json::{Value, json};

/// The core's answer where it could ask the CLI, or had its list.
pub fn listed(models: Value) -> Value {
    json!({ "models": models, "lacks": null })
}

pub fn claude_models() -> Value {
    listed(json!([
        { "slug": "opus", "modelId": "claude-opus-5-6", "displayName": "Opus 5.6", "defaultEffort": "high", "efforts": ["low", "medium", "high", "xhigh", "max"], "more": false,
          "effortHints": { "high": "deeper thinking" } },
        { "slug": "sonnet", "modelId": "claude-sonnet-5-6", "displayName": "Sonnet 5.6", "defaultEffort": "medium", "efforts": ["low", "medium", "high"], "more": false },
        { "slug": "claude-haiku-4-5", "modelId": "claude-haiku-4-5", "displayName": "Haiku 4.5", "defaultEffort": null, "efforts": [], "more": true },
        { "slug": "claude-opus-4-7", "modelId": "claude-opus-4-7", "displayName": "Opus 4.7", "defaultEffort": "high", "efforts": ["low", "medium", "high"], "more": true },
    ]))
}

pub fn claude_defaults() -> Value {
    json!({
        "model": { "value": "opus", "source": "account" },
        "effort": { "value": "", "source": "cli" },
        "permissionMode": { "value": "acceptEdits", "source": "account" },
        "allowRules": false,
        "effortByModel": {
            "claude-opus-5-6": { "value": "", "source": "cli" },
            "claude-sonnet-5-6": { "value": "", "source": "cli" },
            "claude-opus-4-7": { "value": "low", "source": "account", "key": "modelSettings.claude-opus-4-7.effortLevel" },
        },
    })
}

pub fn codex_models() -> Value {
    listed(json!([
        { "slug": "gpt-6", "displayName": "GPT-6", "defaultEffort": "medium", "efforts": ["low", "medium", "high"],
          "effortHints": { "low": "Fast responses with lighter reasoning", "high": "Greater reasoning depth for complex problems" } },
        { "slug": "gpt-6-mini", "displayName": "GPT-6 mini", "defaultEffort": "low", "efforts": ["low", "medium"] },
    ]))
}

pub fn codex_defaults() -> Value {
    json!({
        "model": { "value": "gpt-6", "source": "account" },
        "effort": { "value": "medium", "source": "codex" },
        "approval": { "value": "on-request", "source": "account" },
        "reviewer": null,
        "sandbox": null,
        "workspaceWrite": { "folders": 0, "network": false },
        "allowRules": false,
    })
}

/// What the core answers where no file of either CLI sets anything.
pub fn nothing_set(provider: Provider) -> Value {
    match provider {
        Provider::Claude => {
            json!({
                "model": null, "effort": { "value": "", "source": "cli" }, "permissionMode": null, "allowRules": false,
                "effortByModel": { "claude-opus-5-6": { "value": "medium", "source": "model" } },
            })
        }
        Provider::Codex => {
            json!({
                "model": null, "effort": { "value": "", "source": "codex" }, "approval": null, "reviewer": null, "sandbox": null,
                "workspaceWrite": { "folders": 0, "network": false }, "allowRules": false,
            })
        }
    }
}

/// The answers of the new-chat dialog's own scenes, over `answer_all`'s.
pub fn new_chat(host: &FakeHost, scene: &str) {
    let account = |json: Value| json!({ "value": json, "source": "account" });
    match scene {
        "dialog-new-chat" | "dialog-new-chat-keys" => host.answer(cmd::CLAUDE_DEFAULTS, nothing_set(Provider::Claude)),
        "dialog-new-chat-asking" => {
            host.answer(cmd::CLAUDE_DEFAULTS, nothing_set(Provider::Claude));
            host.defer(cmd::CLAUDE_MODELS);
        }
        "dialog-new-chat-codex-asking" => {
            let mut defaults = codex_defaults();
            defaults["effort"] = account(json!("medium"));
            host.answer(cmd::CODEX_DEFAULTS, defaults);
            host.defer(cmd::CODEX_MODELS);
        }
        "dialog-new-chat-models-unavailable" => {
            host.answer(cmd::CLAUDE_DEFAULTS, nothing_set(Provider::Claude));
            host.answer(cmd::CLAUDE_MODELS, listed(json!([])));
        }
        // In an environment, with a list from before: the longest the line gets.
        "dialog-new-chat-models-too-old" => {
            let mut models = claude_models();
            models["lacks"] = json!("belowFloor");
            host.answer(cmd::CLAUDE_MODELS, models);
        }
        "dialog-new-chat-unread" => {
            let mut defaults = nothing_set(Provider::Claude);
            defaults["unread"] = json!(r"C:\accounts\anthropic\work\settings.json");
            host.answer(cmd::CLAUDE_DEFAULTS, defaults);
        }
        "dialog-new-chat-codex-picked" => host.answer(cmd::CODEX_DEFAULTS, nothing_set(Provider::Codex)),
        "dialog-new-chat-untrusted" | "dialog-new-chat-worktree-untrusted" => host.answer(cmd::CLAUDE_FOLDER_TRUSTED, json!("asks")),
        "dialog-new-chat-trusted-above" => host.answer(cmd::CLAUDE_FOLDER_TRUSTED, json!({ "through": "C:/work" })),
        "dialog-new-chat-trust-unknown" => host.answer(cmd::CLAUDE_FOLDER_TRUSTED, json!("unknown")),
        "dialog-new-chat-codex-untrusted" => {
            host.answer(
                cmd::CODEX_FOLDER_TRUSTED,
                json!({ "trusted": false, "project": { "key": r"C:\work", "canonicalPath": r"C:\work", "fileId": null } }),
            );
            let mut defaults = codex_defaults();
            defaults["sandbox"] = account(json!("workspace-write"));
            (defaults["allowRules"], defaults["trustOpen"]) = (json!(true), json!(true));
            host.answer(cmd::CODEX_DEFAULTS, defaults);
        }
        // A folder not in git: no worktree box.
        "dialog-new-chat-no-git" => host.answer(cmd::CHAT_FOLDER_CHECK, json!({ "refusal": null, "inGit": false })),
        "dialog-new-chat-refused" => {
            host.answer(cmd::CHAT_FOLDER_CHECK, json!({ "refusal": r"C:\work\parser is not there any more.", "inGit": false }))
        }
        // The core reads Tonarius's settings for none of what the page asks.
        "dialog-new-chat-settings-unread" => {
            host.answer(crate::host::cmd::SETTINGS_UNREAD, crate::demo::settings_unread());
            host.fail(crate::host::cmd::LIST_ACCOUNTS, Some("Tonarius cannot read its settings"));
        }
        "dialog-new-chat-no-accounts" => host.answer(crate::host::cmd::LIST_ACCOUNTS, json!([])),
        "dialog-new-chat-accounts" | "dialog-new-chat-signed-out" => {
            host.respond(crate::status::cmd::ACCOUNT_LIMITS, |args| {
                if args["accountPath"].as_str().is_some_and(|path| path.ends_with("home")) {
                    return json!({ "signedIn": false });
                }
                json!({ "signedIn": true, "haveUsage": true, "h5": 1.0, "week": 0.41,
                        "resetH5": "2026-11-19T15:05:00Z", "resetWeek": "2026-11-24T12:00:00Z", "scoped": [] })
            });
            host.answer(
                crate::status::cmd::CODEX_LIMITS,
                json!({ "signedIn": true, "haveUsage": true,
                        "windows": [{ "id": "primary", "label": "week", "used": 0.78, "resetsAt": "2026-11-22T09:00:00Z" }] }),
            );
        }
        // Usage refused: what was read before stays on the row, marked old.
        "dialog-new-chat-usage-refused" => host.answer(
            crate::status::cmd::ACCOUNT_LIMITS,
            json!({ "signedIn": true, "haveUsage": true, "h5": 0.42, "week": 0.17, "scoped": [], "usageRefused": true,
                    "resetH5": "2026-11-19T15:05:00Z", "resetWeek": "2026-11-24T12:00:00Z",
                    "fetchedAtMs": 1_795_078_800_000_u64 }),
        ),
        "dialog-new-chat-temporary" | "dialog-new-chat-temporary-left" | "dialog-new-chat-temporary-failed" => {
            host.answer(cmd::CLAUDE_DEFAULTS, nothing_set(Provider::Claude));
            host.answer(cmd::CLAUDE_FOLDER_TRUSTED, json!("asks"));
            host.answer(cmd::TEMPORARY_FOLDERS, temporary_folders(left_folders()));
            host.answer(cmd::CHAT_FOLDER_CHECK, json!({ "refusal": null, "inGit": false }));
            if scene.ends_with("failed") {
                let why = r"Could not create a temporary folder in C:\work\temp\tonarius-chats: Access is denied. (os error 5)";
                host.fail(cmd::TEMPORARY_FOLDER_MAKE, Some(why));
            }
        }
        "dialog-delete-folder" | "dialog-delete-folder-held" => {
            let mut folder = temporary_folder("1f:2", "chat-2026-11-18-0b7f3e");
            folder["chats"] = json!(["c-notes"]);
            folder["helpers"] = json!(scene.ends_with("held"));
            host.answer(cmd::TEMPORARY_FOLDERS, temporary_folders(json!([folder])));
        }
        "dialog-new-chat-retired" => {
            let mut defaults = claude_defaults();
            defaults["model"] = account(json!("claude-opus-4-1"));
            host.answer(cmd::CLAUDE_DEFAULTS, defaults);
        }
        "dialog-new-chat-codex-retired" | "dialog-new-chat-codex-moves" => {
            let mut defaults = codex_defaults();
            defaults["model"] = account(json!(if scene.ends_with("moves") { "gpt-5.5" } else { "gpt-5.4" }));
            host.answer(cmd::CODEX_DEFAULTS, defaults);
            let mut models = codex_models();
            let older = json!({ "slug": "gpt-5.5", "displayName": "GPT-5.5", "defaultEffort": "medium", "efforts": ["low", "medium", "high"], "upgrade": "gpt-6" });
            models["models"].as_array_mut().unwrap().push(older);
            host.answer(cmd::CODEX_MODELS, models);
        }
        _ => {}
    }
}

/// The helpers `background_helpers` lists: two under the chat `c-parser`, one
/// of them with a helper of its own and one the chat `c-notes` waits on, and
/// one under a chat that is gone.
pub fn helpers() -> Value {
    let now = crate::panels::now_ms();
    json!([
        { "id": "h-review", "parent": "c-parser", "name": "review-plan", "provider": "claude", "state": "working", "account": "work",
          "model": "sonnet", "effort": "medium", "startedMs": now - 12 * 60_000, "turnStartedMs": now - 4 * 60_000,
          "lastActivityMs": now - 5_000, "task": "Review the parser plan for missed error paths", "top": "c-parser" },
        { "id": "h-sub", "parent": "h-review", "name": "grep-callers", "provider": "claude", "state": "question", "account": "work",
          "model": "haiku", "effort": "", "startedMs": now - 3 * 60_000, "turnStartedMs": now - 60_000,
          "ask": { "kind": "question", "questions": [{ "text": "Include the vendored folder?" }] }, "task": "Find the callers of lex()",
          "top": "c-parser" },
        { "id": "h-done", "parent": "c-parser", "name": "write-tests", "provider": "codex", "state": "idle", "account": "main",
          "model": "gpt-6", "effort": "medium", "startedMs": now - 50 * 60_000, "lastActivityMs": now - 20 * 60_000,
          "task": "Write tests for the lexer", "top": "c-parser", "watchedBy": ["c-notes"] },
        { "id": "h-loose", "parent": "c-gone", "name": "stray", "provider": "claude", "state": "idle", "account": "work",
          "model": "opus", "effort": "high", "startedMs": now - 90 * 60_000, "task": null },
    ])
}

/// Three helpers under chat `parent`, for the popover its pane's badge
/// opens: one at work on a long task that asks a question, one between turns
/// with two jobs it started still running, which another chat waits on, and
/// one at work.
pub fn badge_helpers(parent: &str) -> Value {
    let now = crate::panels::now_ms();
    json!([
        { "id": "h-ask", "parent": parent, "name": "migrate-config", "provider": "claude", "state": "question", "account": "work",
          "model": "sonnet", "effort": "medium", "startedMs": now - 9 * 60_000, "turnStartedMs": now - 2 * 60_000,
          "lastActivityMs": now - 40_000, "top": parent,
          "ask": { "kind": "question", "questions": [{ "text": "Keep the old keys as aliases for one release?" }] },
          "task": "Move the settings file to the new schema, keep reading the old one for a release, warn once where an old key is found, and list every key that changed its name or its meaning" },
        { "id": "h-job", "parent": parent, "name": "dev-server", "provider": "codex", "state": "background", "account": "main",
          "model": "gpt-6", "effort": "low", "startedMs": now - 40 * 60_000, "lastActivityMs": now - 3 * 60_000, "top": parent,
          "leftRunning": ["npm run dev", "cargo watch -x test"], "watchedBy": ["c-notes"],
          "task": "Start the dev server and watch the tests" },
        { "id": "h-top", "parent": parent, "name": "review-plan", "provider": "claude", "state": "working", "account": "work",
          "model": "opus", "effort": "high", "startedMs": now - 12 * 60_000, "turnStartedMs": now - 4 * 60_000,
          "lastActivityMs": now - 5_000, "top": parent,
          "task": "Review the parser plan for missed error paths" },
    ])
}

/// Fourteen helpers at work under the chat `c-parser`: more than any window
/// is tall.
pub fn many_helpers() -> Value {
    let now = crate::panels::now_ms();
    Value::Array(
        (0..14)
            .map(|i| {
                json!({ "id": format!("h-many-{i}"), "parent": "c-parser", "name": format!("helper-{i}"), "provider": "claude",
                        "state": "working", "account": "work", "model": "sonnet", "effort": "medium",
                        "startedMs": now - (i as i64 + 1) * 60_000, "lastActivityMs": now - 5_000, "task": format!("Task number {i}"),
                        "top": "c-parser" })
            })
            .collect(),
    )
}

pub fn transcript() -> Value {
    json!({
        "messages": [
            { "role": "user", "text": "Review the parser plan for missed error paths.\nStart with lex()." },
            { "role": "assistant", "text": "I read plan.md. Two paths are not handled: a lone surrogate in a string, and an unterminated block comment at the end of the file." },
            { "role": "assistant", "text": "[tool] Read crates/parser/src/lex.rs" },
        ],
        "cursor": 3,
        "file": "C:\\accounts\\work\\projects\\x\\h-review.jsonl",
        "running": false,
    })
}

/// Every command of the dialogs' answered as a person's Tonarius might: nothing
/// is refused, every folder is trusted and in git, the run before ended by
/// itself.
pub fn answer_all(host: &FakeHost) {
    host.answer(cmd::CLAUDE_DEFAULTS, claude_defaults());
    host.answer(cmd::CLAUDE_MODELS, claude_models());
    host.answer(cmd::CODEX_DEFAULTS, codex_defaults());
    host.answer(cmd::CODEX_MODELS, codex_models());
    host.answer(cmd::CHAT_FOLDER_CHECK, json!({ "refusal": null, "inGit": true }));
    host.answer(cmd::CLAUDE_FOLDER_TRUSTED, json!("own"));
    host.answer(cmd::CODEX_FOLDER_TRUSTED, json!({ "trusted": true, "project": null }));
    host.answer(cmd::CLAUDE_TRUST_FOLDER, Value::Null);
    host.answer(cmd::DELETE_SESSION, json!(null));
    host.answer(cmd::BACKGROUND_HELPERS, helpers());
    host.answer(
        cmd::BACKGROUND_AT_STAKE,
        json!([
            { "id": "h-review", "working": "a turn, 4m in" },
            { "id": "h-sub", "working": "asks a question" },
            { "id": "h-done" },
        ]),
    );
    host.answer(cmd::BACKGROUND_DELETE, json!({}));
    host.answer(cmd::BACKGROUND_KILL, Value::Null);
    host.answer(cmd::BACKGROUND_TRANSCRIPT, transcript());
    host.answer(cmd::CRASH_REPORT, Value::Null);
    host.answer(cmd::LIST_QUESTION_PAGES, json!([]));
    host.answer(cmd::TEMPORARY_FOLDERS, temporary_folders(json!([])));
    host.answer(cmd::TEMPORARY_FOLDER_MAKE, temporary_folder("1f:9", "chat-2026-11-19-4c81d2"));
    host.answer(cmd::TEMPORARY_FOLDER_SIZE, json!({ "bytes": 5_242_880, "inCloud": false, "unread": false }));
    host.answer(cmd::TEMPORARY_FOLDER_DELETE, Value::Null);
}

/// What the core says of the folders it made for chats, with these there.
pub fn temporary_folders(folders: Value) -> Value {
    json!({ "place": r"C:\work\temp\tonarius-chats", "near": r"C:\work", "refusal": null, "folders": folders })
}

/// What the Disk space page finds on This PC, one of the folders half deleted; the
/// next deletion is refused.
pub fn disk(host: &FakeHost) {
    let mut folders = left_folders();
    folders[2]["unfinished"] = json!(true);
    host.answer(cmd::TEMPORARY_FOLDERS, temporary_folders(folders));
    host.respond(cmd::TEMPORARY_FOLDER_SIZE, |args| match args["id"].as_str() {
        Some("1f:4") => json!({ "bytes": 25_165_824, "inCloud": false, "unread": false }),
        Some("1f:3") => json!({ "bytes": 113_246_208, "inCloud": true, "unread": false }),
        _ => json!({ "bytes": 8_388_608, "inCloud": false, "unread": false }),
    });
    let why = r"Nothing was deleted from C:\work\temp\tonarius-chats\chat-2026-11-18-a02c5d: notes.md: The process cannot access the file because it is being used by another process. (os error 32)";
    host.fail(cmd::TEMPORARY_FOLDER_DELETE, Some(why));
}

/// And in an environment.
pub fn disk_of_a_guest(guest: &FakeHost) {
    let place = "/home/agent/projects/tonarius-temp";
    let folder = json!({ "id": "1f:8", "path": format!("{place}/chat-2026-11-02-5bd018"), "madeMs": 1_795_078_800_000_u64,
                         "unfinished": false, "chats": [], "used": null, "helpers": false });
    guest.answer(cmd::TEMPORARY_FOLDERS, json!({ "place": place, "near": "/home/agent/projects", "refusal": null, "folders": [folder] }));
}

/// Three without a chat.
pub fn left_folders() -> Value {
    json!([
        temporary_folder("1f:4", "chat-2026-11-18-a02c5d"),
        temporary_folder("1f:3", "chat-2026-11-12-9e41b7"),
        temporary_folder("1f:2", "chat-2026-10-30-37d6f0"),
    ])
}

/// One of them, without a chat.
pub fn temporary_folder(id: &str, name: &str) -> Value {
    json!({ "id": id, "path": format!(r"C:\work\temp\tonarius-chats\{name}"), "madeMs": 1_795_078_800_000_u64, "unfinished": false,
            "chats": [], "used": null, "helpers": false })
}

/// The scenes of the card a request shows as (card.rs), each with the panes of
/// its board; its list and its lines over a dialog and a panel are among the
/// others.
pub fn cards() -> Vec<(&'static str, usize, Vec<&'static str>)> {
    // One of an environment's lapses before This PC's.
    let sooner = vec!["request helper-approval long", "request helper-approval environment-soon", "request docker-held"];
    let several = vec!["request docker-held", "request helper-approval settings", "request helper-approval"];
    vec![
        ("card-rest", 2, vec!["request docker-held"]),
        ("card-docker", 2, vec!["request docker-held"]),
        ("card-helper", 2, vec!["request helper-approval"]),
        ("card-spawn", 2, vec!["request helper-approval spawn"]),
        ("card-settings", 2, vec!["request helper-approval settings"]),
        ("card-long", 2, vec!["request helper-approval long"]),
        ("card-lead", 2, vec!["request helper-approval lead"]),
        ("card-environment", 2, vec!["request helper-approval environment"]),
        ("card-environment-long", 2, vec!["request helper-approval environment-long"]),
        ("card-file", 2, vec!["request file-copy environment"]),
        ("card-file-ask", 2, vec!["request file-copy environment ask"]),
        ("card-file-program", 2, vec!["request file-copy environment program"]),
        ("card-file-long", 2, vec!["request file-copy environment long"]),
        ("card-several", 2, several.clone()),
        ("card-several-panes", 4, several),
        ("card-sooner", 2, sooner),
    ]
}

/// A report's questions as the core hands them over: numbered ones, or a
/// report that stays whole.
pub(crate) fn report_questions(list: bool) -> Value {
    let source = json!({ "key": "0", "conversation": "c".repeat(64), "cursor": 4096, "digest": "d".repeat(64) });
    let items = if list {
        vec![
            "1. Which separators may a quoted field hold: commas alone, or line breaks too?\n",
            "2. Should `parse_line` stay as an alias for one release?\n   It has 14 callers outside this repository.\n",
            "3. May I delete the fixtures under tests/legacy? Nothing has read them since the rewrite.\n",
        ]
    } else {
        vec![
            "The parser is done and its tests pass. Before I go on with the writer I would like to know how it should treat empty rows, \
             since the old one dropped them, and whether the limit of 4 MB a row still stands.",
        ]
    };
    let marked = |(i, text): (usize, &&str)| json!({ "marker": list.then(|| format!("{}.", i + 1)), "text": text });
    json!({
        "status": "available", "source": source, "text": items.concat(), "truncated": false, "kind": if list { "list" } else { "section" },
        "items": items.iter().enumerate().map(marked).collect::<Vec<_>>(), "beforeItems": "", "afterItems": "", "fromBadge": true,
    })
}

/// What the host kept of an earlier report's answers.
pub(crate) fn kept_answers(digest: &str, answers: [&str; 3], submission: Option<&str>) -> Value {
    let report = report_questions(true);
    let mut source = report["source"].clone();
    source["digest"] = digest.repeat(64).into();
    json!({
        "chat": "c-parser", "source": source, "answers": answers, "at": 1_750_000_000_000_i64, "submission": submission,
        "questions": { "kind": "list", "truncated": false, "items": report["items"], "before": "", "after": "" },
    })
}

/// The answers of the question sheet's scenes, over `answer_all`'s.
pub(crate) fn questions(scene: &str) -> Vec<(&'static str, Value)> {
    let report = match scene {
        "dialog-questions-whole" => report_questions(false),
        "dialog-questions-unavailable" => json!({ "status": "unavailable" }),
        "dialog-questions-many" => {
            let mut many = report_questions(true);
            let item = |n: usize| json!({ "marker": format!("{n}."), "text": format!("{n}. Is part {n} of the format still in use?\n") });
            many["items"] = (1..=12).map(item).collect::<Vec<_>>().into();
            many
        }
        _ => report_questions(true),
    };
    let sent = match scene {
        "dialog-questions-waiting" => json!({ "state": "waiting", "why": "draft" }),
        // One that the core does not know is asked about at once (`LOOKS`).
        "dialog-questions-unsure" => json!({ "state": "unknown" }),
        _ => json!({ "state": "refused", "why": "otherConversation" }),
    };
    let kept = match scene {
        "dialog-questions-earlier" => json!([kept_answers("e", ["Line breaks too.", "", "Yes."], None)]),
        _ => json!([]),
    };
    vec![
        (crate::cmd::SESSIONS_META, crate::demo::asking_looks()),
        (crate::cmd::REPORT_QUESTIONS, report),
        (crate::cmd::SUBMISSION, sent),
        (crate::panels::cmd::QUESTION_ANSWERS, json!({ "answers": kept, "unread": false })),
    ]
}

/// Question pages of the demo's chats, each as far as another: two of one chat, a
/// new one with a long title, one on its way in, and one whose chat is gone.
pub(crate) fn pages() -> Value {
    let page = |id: &str, title: &str, (chat, name, account): (&str, &str, &str), stands: &str, (answered, items): (usize, usize)| {
        json!({
            "id": id, "opened": 1_750_000_000_000_u64, "pinned": false, "stands": stands, "copies": true,
            "unsent": (!matches!(stands, "sent" | "unanswered")).then(|| json!({ "revision": answered, "sending": stands == "waiting" })),
            "page": {
                "title": title, "environment": null, "chat": chat, "new": false, "items": items, "answered": answered,
                "place": { "name": name, "account": account, "environment": null, "away": null },
            },
        })
    };
    let parser = ("c-parser", "Parser fix", "Claude Code · work");
    let mut all = [
        page("p-rules", "Rules of the new grammar", parser, "inProgress", (9, 15)),
        page("p-names", "Names for the public functions", parser, "sent", (4, 4)),
        page(
            "p-cases",
            "Which of the recorded cases stay in the test suite, and which of them go with the old reader",
            ("c-codex", "Lexer tests", "Codex · personal"),
            "unanswered",
            (0, 8),
        ),
        page("p-words", "Wording of the release notes", ("c-old", "Release notes", "Claude Code · work"), "waiting", (6, 6)),
        page("p-gone", "Colors of the landing page", ("c-gone", "", ""), "inProgress", (2, 5)),
    ];
    all[1]["pinned"] = true.into();
    all[2]["page"]["new"] = true.into();
    all[4]["page"]["place"]["away"] = "noChat".into();
    json!(all)
}

/// The row of a page whose file was cut, and its answers were not.
pub(crate) fn unread_page() -> Value {
    json!({
        "id": "p-torn", "page": null, "opened": 1_750_000_000_000_u64, "pinned": false, "stands": "unread",
        "unsent": { "revision": 3, "sending": false }, "copies": true,
    })
}

/// The answers of the question pages' scenes, over `answer_all`'s.
pub(crate) fn pages_answers(scene: &str) -> Vec<(&'static str, Value)> {
    let listed = match scene {
        "dialog-pages-none" => json!([]),
        "dialog-pages-many" => {
            let one = pages()[0].clone();
            let nth = |n: usize| {
                let mut one = one.clone();
                one["id"] = format!("p-{n}").into();
                one["page"]["title"] = format!("Part {n} of the format").into();
                one
            };
            (1..=14).map(nth).collect::<Vec<_>>().into()
        }
        "dialog-pages-unread" => {
            let mut all = pages();
            all.as_array_mut().expect("rows").insert(0, unread_page());
            all
        }
        _ => pages(),
    };
    let opened = match scene {
        "dialog-pages-browser" | "dialog-pages-unread" => json!({ "state": "noBrowser" }),
        _ => json!({ "state": "failed", "why": "The browser did not start. Tonarius's log says why." }),
    };
    vec![
        (cmd::LIST_QUESTION_PAGES, listed),
        (cmd::OPEN_QUESTION_PAGE, opened),
        (cmd::COPY_QUESTION_PAGE, json!("Rules of the new grammar.html")),
        (cmd::REMOVE_QUESTION_PAGE, json!({ "state": "removed" })),
    ]
}

/// A request of each kind, put aside: the status bar's list has them. Later is for
/// the helpers and chats of one place, or for one Docker request.
pub(crate) fn asked_aside(window: &mut gpui::Window, cx: &mut gpui::App) {
    for line in ["docker-held", "helper-approval", "helper-approval settings", "file-copy environment", "later", "later", "later"] {
        super::drive("request", line, window, cx);
    }
    crate::waits::go(&crate::waits::Open::List, window, cx);
}

/// The sheet with two of three questions answered.
const ANSWERED: &[&str] = &[
    "dialog questions c-parser",
    "questions answer 1 Line breaks too, as long as the field is quoted.",
    "questions answer 3 Yes, delete them.",
];

/// The scenes the shots take: the dialogs, each a driver script.
pub fn scenes() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("dialog-new-chat", vec!["dialog new-chat"]),
        ("dialog-new-chat-asking", vec!["dialog new-chat"]),
        ("dialog-new-chat-codex-asking", vec!["dialog new-chat", "newchat account 3"]),
        ("dialog-new-chat-models-unavailable", vec!["dialog new-chat"]),
        ("dialog-new-chat-models-too-old", vec!["dialog new-chat"]),
        ("dialog-new-chat-targets", vec!["dialog new-chat"]),
        ("dialog-new-chat-places", vec!["dialog new-chat", "newchat menu target"]),
        ("dialog-new-chat-stopped", vec!["dialog new-chat", "newchat target staging"]),
        ("dialog-new-chat-starting", vec!["dialog new-chat", "newchat target staging", "newchat start"]),
        ("dialog-new-chat-start-failed", vec!["dialog new-chat", "newchat target staging", "newchat start"]),
        ("dialog-new-chat-place-down", vec!["dialog new-chat", "newchat target staging"]),
        ("dialog-new-chat-connecting", vec!["dialog new-chat"]),
        ("dialog-new-chat-environment-one-folder", vec!["dialog new-chat", "newchat target work"]),
        ("dialog-new-chat-environment-no-folders", vec!["dialog new-chat", "newchat target work"]),
        ("dialog-new-chat-guest-folder", vec!["dialog new-chat ~/projects", "newchat browse"]),
        ("dialog-new-chat-guest-folder-create", vec!["dialog new-chat ~/projects", "newchat browse", "newchat new-folder"]),
        ("dialog-new-chat-codex", vec!["dialog new-chat", "newchat account 3"]),
        ("dialog-new-chat-picked", vec!["dialog new-chat", "newchat model claude-opus-4-7", "newchat effort high", "newchat perm plan"]),
        (
            "dialog-new-chat-codex-picked",
            vec![
                "dialog new-chat",
                "newchat account 3",
                "newchat approval on-request",
                "newchat reviewer auto_review",
                "newchat sandbox read-only",
                "newchat network on",
            ],
        ),
        ("dialog-new-chat-unread", vec!["dialog new-chat"]),
        ("dialog-new-chat-codex-environment", vec!["dialog new-chat ~/projects", "newchat account 2"]),
        ("dialog-new-chat-accounts", vec!["dialog new-chat", "newchat account 1"]),
        ("dialog-new-chat-signed-out", vec!["dialog new-chat", "newchat account 2"]),
        ("dialog-new-chat-usage-refused", vec!["dialog new-chat"]),
        ("dialog-new-chat-no-accounts", vec!["dialog new-chat"]),
        ("dialog-new-chat-settings-unread", vec!["dialog new-chat"]),
        ("dialog-new-chat-no-folder", vec!["dialog new-chat"]),
        ("dialog-new-chat-refused", vec!["dialog new-chat"]),
        ("dialog-new-chat-perms", vec!["dialog new-chat", "newchat menu perm"]),
        ("dialog-new-chat-sandboxes", vec!["dialog new-chat", "newchat account 3", "newchat menu sandbox"]),
        ("dialog-new-chat-retired", vec!["dialog new-chat"]),
        ("dialog-new-chat-codex-retired", vec!["dialog new-chat", "newchat account 3"]),
        ("dialog-new-chat-codex-moves", vec!["dialog new-chat", "newchat account 3"]),
        (
            "dialog-new-chat-keys",
            vec!["dialog new-chat", "newchat perm plan", "keys shift-tab shift-tab shift-tab shift-tab shift-tab shift-tab"],
        ),
        ("dialog-new-chat-models", vec!["dialog new-chat", "newchat menu model"]),
        ("dialog-new-chat-codex-models", vec!["dialog new-chat", "newchat account 3", "newchat menu model"]),
        ("dialog-new-chat-untrusted", vec!["dialog new-chat"]),
        ("dialog-new-chat-trusted-above", vec!["dialog new-chat"]),
        ("dialog-new-chat-trust-unknown", vec!["dialog new-chat", "newchat worktree on"]),
        ("dialog-new-chat-codex-untrusted", vec!["dialog new-chat", "newchat account 3"]),
        ("dialog-new-chat-worktree", vec!["dialog new-chat", "newchat worktree"]),
        ("dialog-new-chat-worktree-untrusted", vec!["dialog new-chat", "newchat worktree on"]),
        ("dialog-new-chat-no-git", vec!["dialog new-chat"]),
        ("dialog-new-chat-temporary", vec!["dialog new-chat", "newchat temporary"]),
        ("dialog-new-chat-temporary-left", vec!["dialog new-chat", r"newchat folder C:\work\temp\tonarius-chats\chat-2026-11-12-9e41b7"]),
        ("dialog-new-chat-temporary-failed", vec!["dialog new-chat", "newchat temporary", "newchat create"]),
        ("dialog-quick-chat", vec!["dialog quick"]),
        ("dialog-delete", vec!["dialog delete c-notes"]),
        ("dialog-delete-folder", vec!["dialog delete c-notes"]),
        ("dialog-delete-folder-held", vec!["dialog delete c-notes"]),
        ("dialog-delete-helpers", vec!["dialog delete c-parser", "deletechat helpers", "deletechat stop"]),
        ("dialog-helpers", vec!["dialog helpers c-parser"]),
        ("dialog-helpers-idle", vec!["dialog helpers c-parser", "helpers tab idle"]),
        ("dialog-helpers-watch", vec!["dialog helpers c-parser", "helpers watch h-review"]),
        ("dialog-helpers-many", vec!["dialog helpers c-parser"]),
        // Hung from what opened it: a top pane's badge, a bottom pane's
        // (over it where it does not fit under), and the status bar's count.
        ("dialog-helpers-badge", vec!["dialog helpers c-parser pane-1-helpers/c-parser"]),
        ("dialog-helpers-badge-task", vec!["dialog helpers c-parser pane-1-helpers/c-parser", "helpers tab waiting", "helpers task h-ask"]),
        ("dialog-helpers-badge-bottom", vec!["dialog helpers c-old pane-4-helpers/c-old"]),
        ("dialog-helpers-status", vec!["dialog helpers all status-background"]),
        ("dialog-questions", ANSWERED.to_vec()),
        ("dialog-questions-message", [ANSWERED, &["questions message"]].concat()),
        ("dialog-questions-empty", vec!["dialog questions c-parser"]),
        ("dialog-questions-many", vec!["dialog questions c-parser", "questions answer 12 Yes.", "questions end"]),
        ("dialog-questions-whole", vec!["dialog questions c-parser", "questions answer 1 Keep empty rows. The limit stands."]),
        ("dialog-questions-none", vec!["dialog questions c-site"]),
        ("dialog-questions-unavailable", vec!["dialog questions c-parser"]),
        ("dialog-questions-earlier", vec!["dialog questions c-parser", "questions earlier"]),
        ("dialog-questions-waiting", [ANSWERED, &["questions send"]].concat()),
        ("dialog-questions-unsure", [ANSWERED, &["questions send"]].concat()),
        ("dialog-questions-refused", [ANSWERED, &["questions send"]].concat()),
        ("dialog-pages", vec!["dialog pages"]),
        ("dialog-pages-chat", vec!["dialog pages c-parser"]),
        ("dialog-pages-none", vec!["dialog pages"]),
        ("dialog-pages-many", vec!["dialog pages"]),
        ("dialog-pages-menu", vec!["dialog pages", "pages menu p-rules"]),
        ("dialog-pages-copied", vec!["dialog pages c-parser", "pages copy p-rules"]),
        ("dialog-pages-failed", vec!["dialog pages", "pages open p-rules"]),
        ("dialog-pages-browser", vec!["dialog pages", "pages open p-rules"]),
        ("dialog-pages-remove", vec!["dialog pages", "pages remove p-rules"]),
        // One that does not read, and one not opened as another was asked about.
        ("dialog-pages-unread", vec!["dialog pages", "pages open p-rules", "pages open p-names", "pages no"]),
        ("dialog-crash", vec!["dialog crash"]),
        ("dialog-settings-defaults", vec!["dialog defaults"]),
        ("dialog-docker-held", vec!["dialog docker-held"]),
        ("dialog-docker-held-keys", vec!["dialog docker-held", "keys", "keys", "keys", "keys tab tab tab"]),
        ("dialog-docker-held-reading", vec!["dialog docker-held reading"]),
        ("dialog-docker-network-join", vec!["dialog docker-network-join"]),
        ("dialog-docker-answer-sent", vec!["dialog docker-held", "held-answer yes"]),
        // Its Dismiss waits half a second: some steps go by.
        ("dialog-docker-answer-lost", vec!["dialog docker-held", "held-answer yes", "keys", "keys", "keys"]),
        ("dialog-docker-answer-unsure", vec!["dialog docker-network-join", "held-answer yes", "keys", "keys", "keys"]),
        ("dialog-docker-ended", vec!["dialog docker-held", "held-answer none", "keys", "keys", "keys"]),
        ("dialog-docker-ended-next", vec!["dialog docker-held", "held-answer none", "request docker-held", "keys", "keys", "keys"]),
        ("dialog-helper-approval", vec!["dialog helper-approval"]),
        // Its keyboard wakes half a second after it came up: some steps go by.
        ("dialog-helper-approval-keys", vec!["dialog helper-approval", "keys", "keys", "keys", "keys tab"]),
        ("dialog-helper-approval-reading", vec!["dialog helper-approval reading"]),
        ("dialog-helper-approval-spawn", vec!["dialog helper-approval spawn"]),
        ("dialog-helper-approval-turn", vec!["dialog helper-approval turn"]),
        ("dialog-helper-approval-long", vec!["dialog helper-approval long"]),
        ("dialog-helper-approval-environment-long", vec!["dialog helper-approval environment-long"]),
        ("dialog-helper-approval-lead", vec!["dialog helper-approval lead"]),
        ("dialog-helper-approval-settings", vec!["dialog helper-approval settings"]),
        ("dialog-helper-approval-settings-after", vec!["dialog helper-approval settings-after"]),
        ("dialog-helper-approval-settings-long", vec!["dialog helper-approval settings-long"]),
        // Its yes and its Close wait half a second: some steps go by.
        ("dialog-file", vec!["dialog file-copy environment", "keys", "keys", "keys"]),
        ("dialog-file-reading", vec!["dialog file-copy environment reading"]),
        ("dialog-file-program", vec!["dialog file-copy environment program", "keys", "keys", "keys"]),
        ("dialog-file-unknown", vec!["dialog file-copy environment unknown", "keys", "keys", "keys"]),
        ("dialog-file-unmarked", vec!["dialog file-copy environment unmarked", "keys", "keys", "keys"]),
        ("dialog-file-long", vec!["dialog file-copy environment long", "keys", "keys", "keys"]),
        ("dialog-file-ask", vec!["dialog file-copy environment ask", "keys", "keys", "keys"]),
        ("dialog-file-ask-link", vec!["dialog file-copy environment ask-link", "keys", "keys", "keys"]),
        ("dialog-file-copying", vec!["dialog file-copy environment", "file-answer copying"]),
        ("dialog-file-copied", vec!["dialog file-copy environment", "file-answer copied", "keys", "keys", "keys"]),
        ("dialog-file-ask-copied", vec!["dialog file-copy environment ask", "file-answer copied", "keys", "keys", "keys"]),
        ("dialog-file-changed", vec!["dialog file-copy environment", "file-answer changed", "keys", "keys", "keys"]),
        ("dialog-file-unsure", vec!["dialog file-copy environment", "file-answer unsure", "keys", "keys", "keys"]),
        ("dialog-file-late", vec!["dialog file-copy environment", "file-answer late", "keys", "keys", "keys"]),
        ("dialog-file-canceled", vec!["dialog file-copy environment", "file-answer canceled", "keys", "keys", "keys"]),
        ("dialog-file-lost", vec!["dialog file-copy environment", "file-answer lost", "keys", "keys", "keys"]),
        ("dialog-new-chat-file-waits", vec!["dialog new-chat", "request file-copy environment"]),
        ("dialog-new-chat-approval-waits", vec!["dialog new-chat", "request helper-approval"]),
        ("dialog-helpers-approval-waits", vec!["dialog helpers all", "request helper-approval"]),
        ("settings-request-waits", vec!["panel settings", "request helper-approval", "request docker-held"]),
        (
            "settings-request-sooner",
            vec!["panel settings", "request helper-approval spawn", "request helper-approval environment-soon", "request docker-held"],
        ),
        ("dialog-new-chat-docker-waits", vec!["dialog new-chat", "request docker-held"]),
    ]
}

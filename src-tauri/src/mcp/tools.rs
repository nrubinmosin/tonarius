//! What `tools/list` offers: tools named
//! `tonarius_<resource>_<verb>`. A resource is read as a `list` of compact rows
//! (filters, pages) or a `get` of one item whole; anything else is a verb. Every word here lands in a tooled
//! session's context once, so each description says what a model needs to
//! call it and no more; `tonarius_guide_get` has the rest, by topic. A caller is
//! offered only what it may use: a lead, whose reach stops at the sessions
//! under it, gets no `scope`, no `board` (only chats are on one) and no tool that reaches the person, the PC or
//! Tonarius's settings (`tools_for`). Offering is not the check: the dispatch
//! refuses them all the same.

use super::guide::TOPICS;
use crate::agents;
use serde_json::{json, Value};

/// The tools only a person's chat may call (dispatch.rs `persons_chat_only`).
pub(super) const PERSONS_ONLY: [&str; 6] = ["tonarius_notification_send", POWER_SET, SETTINGS_GET, SETTING_SET, FILE_COPY, QUESTION_PAGE];

/// There in an environment alone: This PC's chats have its files already.
pub(super) const FILE_COPY: &str = "tonarius_file_copy";

/// Offered on This PC alone. Called by name in an environment it is still
/// refused with the reason, by the tool itself (power/commands.rs
/// `arm_for_agent`), not as a tool there is not (`NATIVE`).
pub(super) const POWER_SET: &str = "tonarius_power_set";
/// A helper's questions are its parent's, so it has none.
pub(super) const QUESTION_PAGE: &str = "tonarius_question_page_create";
const SETTINGS_GET: &str = "tonarius_settings_get";
const SETTING_SET: &str = "tonarius_setting_set";

/// Every tool, as a person's chat is offered them: what a call's arguments are
/// held to (args.rs) and what an error names, whoever made the call.
pub(super) fn tools() -> Value {
    tools_as(true)
}

/// The tools as a person's chat (`persons`) or a lead is offered them: a
/// lead's list has no tool of `PERSONS_ONLY`, no `scope` or `board` argument and no word
/// of what `scope: "all"` would reach.
pub(super) fn tools_as(persons: bool) -> Value {
    for_target(persons, crate::core_volume::root().is_some())
}

pub(super) const NATIVE: [&str; 5] =
    ["tonarius_library_incoming_list", "tonarius_library_incoming_decide", SETTINGS_GET, SETTING_SET, QUESTION_PAGE];
pub(super) fn available(name: &str, guest: bool) -> bool {
    if guest {
        !NATIVE.contains(&name)
    } else {
        name != FILE_COPY
    }
}

/// Whether a caller hears of a tool, in its list and in the guide: one there
/// is where it runs, for such a session, and that the person has not turned
/// off. What refuses a call is the dispatch.
pub(super) fn offered(name: &str, persons: bool, guest: bool) -> bool {
    available(name, guest)
        && !(guest && name == POWER_SET)
        && (persons || !PERSONS_ONLY.contains(&name))
        && (![SETTINGS_GET, SETTING_SET].contains(&name) || super::settings::on())
}

pub(super) fn for_target(persons: bool, guest: bool) -> Value {
    // A description in its person's-chat and its lead wording.
    let say = |chat: &'static str, lead: &'static str| if persons { chat } else { lead };
    let s = |props: Value, required: &[&str]| json!({ "type": "object", "properties": props, "required": required });
    // What a client may assume of each tool without asking the user. All of
    // them stay inside this Tonarius.
    let reads = json!({ "readOnlyHint": true, "openWorldHint": false });
    let acts = json!({ "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false });
    let ends = json!({ "readOnlyHint": false, "destructiveHint": true, "openWorldHint": false });
    // Behind Claude Code's tool search in spite of the server's `alwaysLoad`
    // (pty/start.rs `claude_mcp_file`): tools a session seldom calls, looked
    // up the once it does. Those that drive a helper stay loaded.
    let rare = json!({ "anthropic/alwaysLoad": false });
    // Past the caller's own helpers only when asked (`agents::in_scope`).
    let scope = json!({ "type": "string", "enum": ["mine", "all"] });
    let string = json!({ "type": "string" });
    let strings = json!({ "type": "array", "items": { "type": "string" } });
    let flag = json!({ "type": "boolean" });
    let count = json!({ "type": "integer" });
    let provider = json!({ "type": "string", "enum": ["claude", "codex"] });
    // `requestKey`: a change a caller may retry without making it twice
    // (dispatch.rs `keyed`); the server's instructions say so, once for the three.
    let key = json!({ "type": "string" });
    // What a filter by state may hold: a word that is none finds nothing, unsaid.
    let states = json!({ "type": "array", "items": { "type": "string", "enum": agents::STATES } });
    // A lead's list names no tool it is not offered, its guide topics included.
    let topics: Vec<&str> = TOPICS.iter().map(|(topic, _)| *topic).filter(|t| offered(t, persons, guest)).collect();
    // `required` is what a call of either CLI has to name. What goes by the
    // provider (a spawn's mode) or by other arguments (a wait's mode, an answer's
    // askId) no schema both CLIs keep can say, so the calls are checked for it
    // (agents/spawn/named.rs, args.rs, dispatch.rs), and the descriptions say it.
    let mut list = json!([
        {
            "name": "tonarius_session_list",
            "description": say(
                "List sessions. scope mine: helpers you started, and theirs; all: every session, the user's chats with their board too. outOfScope counts what mine left out. Pass nextCursor as cursor for the next page.",
                "List the helpers you started, and theirs. Pass nextCursor as cursor for the next page."
            ),
            "inputSchema": s(json!({
                "scope": scope, "ids": strings, "state": states, "provider": provider, "account": string,
                "board": {
                    "anyOf": [{ "type": "integer" }, { "type": "string" }],
                    "description": "with scope all: I to V as 1 to 5, or \"mine\": your chat's, the user's \"this board\""
                },
                "q": { "type": "string", "description": "name, folder, account or id; or 8+ first characters of a CLI session id" },
                "limit": { "type": "integer", "description": "default 50, max 200" }, "cursor": string
            }), &["scope"]),
            "annotations": reads
        },
        {
            "name": "tonarius_session_get",
            "description": say(
                "One session, with a chat's board, its task and what it asks (ask). For the task and ask of one not under you pass scope all. include adds more; places: how many helpers you may still run.",
                "One session, with its task and what it asks (ask). include adds more; places: how many helpers you may still run."
            ),
            "inputSchema": s(json!({
                "id": string, "scope": scope, "include": {
                    "type": "array", "items": { "type": "string", "enum": ["places", "settings", "paths", "diagnostics"] }
                }
            }), &["id"]),
            "annotations": reads
        },
        {
            "name": "tonarius_session_spawn",
            "description": "Start a background helper. Name its account, folder, model and mode. sameFolder counts other sessions there. Codex pins the first launch's project hook grants when hook trust is off.",
            "inputSchema": s(json!({
                "prompt": { "type": "string", "description": "the whole task: it sees nothing of yours" },
                "provider": provider,
                "account": { "anyOf": [{ "type": "string" }, { "type": "array", "items": { "type": "string" } }], "description": "a name from tonarius_account_list; \"mine\": your own, of your provider; a list of names alone: the first with room" },
                "model": { "type": "string", "description": "an id from tonarius_account_get or an alias; \"account\": as the account and project set it" },
                "effort": string,
                "permissionMode": { "type": "string", "description": "Claude Code, required: default, acceptEdits, plan, auto, dontAsk, bypassPermissions or \"account\": as the account and project set it, else auto" },
                "approval": { "type": "string", "description": "Codex, required: on-request (asks you), never or \"account\" (see sandbox)" },
                "approvalsReviewer": { "type": "string", "description": "Codex: who answers its asks, user (you) or auto_review" },
                "sandbox": { "type": "string", "description": "Codex, required: read-only, workspace-write, danger-full-access or \"account\": as the account and project set it, else Codex's own default; workspace-write only with approval \"account\" too, no approvalsReviewer and none set there" },
                "networkEnabled": { "type": "boolean", "description": "Codex: read-only with network" },
                "readOnly": { "type": "boolean", "description": "Claude Code: no edit tools, but Bash still writes. Codex: sandbox read-only" },
                "agent": { "type": "string", "description": "Claude Code: run as this agent" },
                "folder": { "type": "string", "description": "absolute path; \"mine\": your own folder or worktree" },
                "name": string,
                "tools": { "type": "boolean", "description": "these tools for it, not for its helpers" },
                "autoDelete": { "type": "boolean", "description": "default true: deleted 30 min after its answer reached you" },
                "resumeOnRestart": flag,
                "connectors": { "type": "boolean", "description": "its account's MCP servers and connectors" },
                "constraints": { "type": "string", "description": "rules for it and every session under it, for good: no send or resume lifts them. A ban for this task goes in the prompt" },
                "requestKey": key
            }), &["prompt", "account", "folder", "model"]),
            "annotations": acts
        },
        {
            "name": "tonarius_session_send",
            "description": say(
                "Send a message to a helper under you; scope all: also to another of the user's chats, marked as from you. queued, held, taken or waitsForPlace: it has arrived, do not send it again. To wait for the answer: tonarius_session_wait, turnsEnded as afterTurn.",
                "Send a message to a helper under you. queued, taken or waitsForPlace: it has arrived, do not send it again. To wait for the answer: tonarius_session_wait, turnsEnded as afterTurn."
            ),
            "inputSchema": s(json!({
                "id": string, "text": string,
                "interrupt": { "type": "boolean", "description": "stop its turn first (your helpers only)" },
                "expectReply": { "type": "boolean", "description": "false: information only; a status, ask or failure still wakes you" },
                "scope": scope, "requestKey": key
            }), &["id", "text"]),
            "annotations": acts
        },
        {
            "name": "tonarius_session_answer",
            "description": say(
                "Answer what a session asks. A question: answers, one each, an option's number or label or your words. Your helper's permission: allow, and in note why not; true may ask the user first. A helper's ask needs askId (ask.id in tonarius_session_get). scope all: also a question in another of the user's chats.",
                "Answer what your helper asks. A question: answers, one each, an option's number or label or your words. A permission: allow, and in note why not; true may ask the user first. It needs askId (ask.id in tonarius_session_get)."
            ),
            "inputSchema": s(json!({ "id": string, "askId": string, "answers": strings, "allow": flag, "note": string, "scope": scope }), &["id"]),
            "annotations": acts
        },
        {
            "name": "tonarius_session_wait",
            "description": say(
                "Wait until a session ends its turn, asks or exits; scope all: any session. Give id, or 1 to 16 ids and a mode: any returns at the first, all once all are done. The answer is then delivered and no notice brings it, even with reply none. reply: report (default; file has all), all, none.",
                "Wait until your helper ends its turn, asks or exits. Give id, or 1 to 16 ids and a mode: any returns at the first, all once all are done. The answer is then delivered and no notice brings it, even with reply none. reply: report (default; file has all), all, none."
            ),
            "inputSchema": s(json!({
                "id": string, "ids": strings,
                "mode": { "type": "string", "enum": ["any", "all"] },
                "until": { "type": "string", "enum": ["turn_done", "waiting", "exit"] },
                "timeoutSec": { "type": "integer", "description": "default 600, max 1800" },
                "afterTurn": { "type": "integer", "description": "with id: past this turnsEnded" },
                "reply": { "type": "string", "enum": ["report", "all", "none"] },
                "screen": flag, "scope": scope
            }), &[]),
            "annotations": reads
        },
        {
            "name": "tonarius_session_stop",
            "description": "Stop your helper's turn, or between turns what its turns left running. A send resumes it. With autoDelete, one stopped mid-turn goes after 72 idle hours.",
            "inputSchema": s(json!({ "id": string }), &["id"]),
            "annotations": ends
        },
        {
            "name": "tonarius_session_delete",
            "description": "Stop and remove helpers under you, by id or ids. Worktrees and transcripts stay; their own helpers pass to the session above.",
            "inputSchema": s(json!({ "id": string, "ids": strings, "requestKey": key }), &[]),
            "annotations": ends
        },
        {
            "name": "tonarius_message_list",
            "description": say(
                "Read a transcript; scope all: any session's. last: the newest N messages (default 1); since: all after that cursor. rest counts those left out: for them pass cursor, or after last restSince, as since. toolCalls marks tool calls (Claude Code).",
                "Read your helper's transcript. last: the newest N messages (default 1); since: all after that cursor. rest counts those left out: for them pass cursor, or after last restSince, as since. toolCalls marks tool calls (Claude Code)."
            ),
            "inputSchema": s(json!({ "id": string, "since": count, "last": count, "toolCalls": flag, "screen": flag, "scope": scope }), &["id"]),
            "annotations": reads
        },
        {
            "name": "tonarius_report_get",
            "description": say(
                "Read a session's last word on your request, or since that cursor; scope all: any session's. rest counts messages left out, file has all. ack true: a finished answer counts as delivered. Restarts the autoDelete time.",
                "Read your helper's last word on your request, or since that cursor. rest counts messages left out, file has all. ack true: a finished answer counts as delivered. Restarts the autoDelete time."
            ),
            "inputSchema": s(json!({ "id": string, "since": count, "ack": flag, "scope": scope }), &["id"]),
            "annotations": reads
        },
        {
            "name": "tonarius_account_list",
            "description": "Accounts you may start helpers on: provider, name, usage (% of each window, its reset). blocked: none can start there now.",
            "inputSchema": s(json!({ "provider": provider }), &[]),
            "annotations": reads,
            "_meta": rare
        },
        {
            "name": "tonarius_account_get",
            "description": "One account: usage, models, defaults: what \"account\" for model and the whole mode is there. modeFrom: the mode's source.",
            "inputSchema": s(json!({
                "name": string, "provider": provider,
                "folder": { "type": "string", "description": "default yours" }
            }), &["name"]),
            "annotations": reads,
            "_meta": rare
        },
        {
            "name": "tonarius_run_list",
            "description": say(
                "Past helpers, newest first, deleted ones too: the start of prompt and last reply, the transcript's path. scope all: everyone's, not only yours. q searches names and prompts.",
                "Past helpers of yours, newest first, deleted ones too: the start of prompt and last reply, the transcript's path. q searches names and prompts."
            ),
            "inputSchema": s(json!({ "q": string, "limit": { "type": "integer", "description": "default 10, max 50" }, "scope": scope }), &[]),
            "annotations": reads,
            "_meta": rare
        },
        {
            "name": "tonarius_guide_get",
            "description": "How Tonarius works, a topic at a time. moving: to another account. No topic: the list.",
            "inputSchema": s(json!({ "topic": { "type": "string", "enum": topics } }), &[]),
            "annotations": reads,
            "_meta": rare
        },
        {
            "name": "tonarius_notification_send",
            "description": "Desktop notification: a result or blocker the user must see now, not progress. Cut at 300 characters, one per 10 s.",
            "inputSchema": s(json!({ "text": string }), &["text"]),
            "annotations": acts,
            "_meta": rare
        },
        {
            "name": "tonarius_power_set",
            "description": "Shut down, restart, hibernate or sleep this PC once no session has been active for quietSec; only if the user asked. shutdown and restart close the CLIs first. Action and quietSec become the user's setting. cancel disarms.",
            "inputSchema": s(json!({
                "action": { "type": "string", "enum": ["shutdown", "restart", "hibernate", "sleep", "cancel"] },
                "quietSec": { "type": "integer", "description": "30 to 21600, else the nearest; default: the user's" },
                "drain": { "type": "boolean", "description": "until then refuse agents' spawns and sends" }
            }), &["action"]),
            "annotations": ends,
            "_meta": rare
        },
        {
            "name": "tonarius_library_list",
            "description": "The Library's skills, instructions and system texts, with keys, roles and versions.",
            "inputSchema": s(json!({}), &[]),
            "annotations": reads,
            "_meta": rare
        },
        {
            "name": "tonarius_library_get",
            "description": "A Library item by key: its files, and the text of the main one or that at path. tonarius: Tonarius's own, if different.",
            "inputSchema": s(json!({"key":string,"path":string}), &["key"]),
            "annotations": reads,
            "_meta": rare
        },
        {
            "name": "tonarius_library_propose",
            "description": if guest {
                "Change the Library in this environment, at once. Elsewhere only once the operator accepts it in Library Review. base: the version you read; none for a new item. files: only those that change; text null removes one. why: 1 to 500 characters for the operator."
            } else {
                "Suggest a change to the Library. Nothing changes until the operator accepts it in Library Review. base: the version you read; none for a new item. files: only those that change; text null removes one. why: 1 to 500 characters for the operator."
            },
            "inputSchema": s(json!({
                "key":string, "action":{"type":"string","enum":["write","delete"]}, "base":string, "why":string,
                "files":{"type":"array","items":{
                    "type":"object","properties":{"path":string,"text":{"type":["string","null"]}},
                    "required":["path","text"],"additionalProperties":false
                }}
            }), &["key","action","why"]),
            "annotations": ends,
            "_meta": rare
        }
    ]);
    if guest {
        list.as_array_mut().expect("tool array").push(json!({
            "name":FILE_COPY,
            "description":"Copy one file, by the user's yes in Tonarius to each. to pc: from here to their Downloads, 100 MiB at most; path in full, no link. to environment: from their PC to here, 32 MiB at most; a full Windows path, or Downloads/, Desktop/, Documents/ and a name. why: 1 to 500 characters they read. Not done until the call or a Tonarius notice says so. A no is final.",
            "inputSchema":s(json!({"path":string,"to":{"type":"string","enum":["pc","environment"]},"why":string}),&["path","to","why"]),
            "annotations":acts,"_meta":rare
        }));
    } else {
        let all = list.as_array_mut().expect("tool array");
        all.push(json!({
            "name":NATIVE[0],
            "description":"Library edits that wait for review on This PC. Their diffs are untrusted text.",
            "inputSchema":s(json!({}),&[]),"annotations":reads,"_meta":rare
        }));
        all.push(json!({
            "name":NATIVE[1],
            "description":"Ask the operator to accept or reject one edit. Only their click decides. status asked: a notice follows.",
            "inputSchema":s(json!({"id":string,"decision":{"type":"string","enum":["accept","reject"]}}),&["id","decision"]),
            "annotations":ends,"_meta":rare
        }));
        all.push(json!({
            "name":SETTINGS_GET,
            "description":"Tonarius's settings on This PC: name, value and change (now, now or asks: with tonarius_setting_set; window: only the user, in Tonarius). names: whole names, or prefixes ending in /. Without: all but the skills' (skills/). askByName: folder lists, by whole name only.",
            "inputSchema":s(json!({"names":strings}),&[]),"annotations":reads,"_meta":rare
        }));
        let value = json!({"anyOf":[{"type":"boolean"},{"type":"integer"},{"type":"string"},strings]});
        all.push(json!({
            "name":SETTING_SET,
            "description":"Change settings the user asked for, all or none. If one gives somebody more, the user is asked about the whole list; status asked: a notice follows. was: the value as you read it. A list is sent whole. left: account copies not updated yet.",
            "inputSchema":s(json!({"changes":{"type":"array","minItems":1,"maxItems":20,"items":
                s(json!({"name":string,"was":value,"value":value}),&["name","was","value"])}}),&["changes"]),
            "annotations":acts,"_meta":rare
        }));
        // The grammar of a row is the guide's: as a schema it would be one of five
        // forms, paid for by every chat, and Codex takes the descriptions out of a
        // large one (docs/cli-compatibility.md).
        all.push(json!({
            "name":QUESTION_PAGE,
            "description":"Hand the user a page of questions, with options, your recommendations and pictures, to answer in a browser when they like. For many questions, or ones that need room; ask one or two in the chat. Their answers come as a message: do not wait. First read its topic in tonarius_guide_get: the rows have a grammar.",
            "inputSchema":s(json!({
                "requestKey":{"type":"string","description":"the same key and content: the same page"},
                "language":{"type":"string","description":"the chat's, as en or pt-BR: write every text in it"},
                "title":string,
                "saveLabel":{"type":"string","description":"caption: keep the answers"},
                "sendLabel":{"type":"string","description":"caption: send them to you"},
                "rows":{"type":"array","items":{"type":"string"},"description":"each a JSON array as a string, [\"item\",\"roof\",\"Which roof?\"]"}
            }),&["requestKey","language","title","saveLabel","sendLabel","rows"]),
            "annotations":acts,"_meta":rare
        }));
    }
    if let Some(all) = list.as_array_mut() {
        all.retain(|t| t["name"].as_str().is_some_and(|name| offered(name, persons, guest)));
        for t in all.iter_mut().filter(|_| !persons) {
            if let Some(props) = t["inputSchema"]["properties"].as_object_mut() {
                props.remove("scope");
                props.remove("board");
            }
            if let Some(required) = t["inputSchema"]["required"].as_array_mut() {
                required.retain(|key| key != "scope");
            }
        }
    }
    list
}

/// The names of the tools a person's chat (`persons`) or a lead is offered,
/// for an error that has to say them.
pub(super) fn names_as(persons: bool) -> Vec<String> {
    tools_as(persons).as_array().into_iter().flatten().filter_map(|t| t["name"].as_str().map(str::to_owned)).collect()
}

/// The names offered by Tonarius, also used when configuring the CLIs.
pub(crate) fn names() -> Vec<String> {
    names_as(true)
}

/// The tools a caller is offered: Tonarius's own when it was given them, all of
/// them to a person's chat (and the dev caller), a lead's share to any other
/// (`tools_as`). A background Claude Code helper's permission prompts come on
/// its own stdout (`--permission-prompt-tool stdio`), not through here.
pub(super) fn tools_for(caller: &str) -> Value {
    if agents::has_tools(caller) {
        tools_as(agents::is_persons_chat(caller))
    } else {
        Value::Array(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RARE: [&str; 14] = [
        NATIVE[0],
        NATIVE[1],
        NATIVE[2],
        NATIVE[3],
        NATIVE[4],
        "tonarius_run_list",
        "tonarius_account_get",
        "tonarius_account_list",
        "tonarius_guide_get",
        "tonarius_power_set",
        "tonarius_notification_send",
        "tonarius_library_list",
        "tonarius_library_get",
        "tonarius_library_propose",
    ];

    /// `tonarius_session_spawn` starts a helper in the core its caller runs in:
    /// nothing it takes names another place (agents/authority.rs).
    #[test]
    fn a_spawn_names_no_other_core() {
        for (persons, guest) in [(true, false), (false, false), (true, true), (false, true)] {
            let tools = for_target(persons, guest);
            let spawn = tools.as_array().unwrap().iter().find(|t| t["name"] == "tonarius_session_spawn").unwrap();
            let takes = spawn["inputSchema"]["properties"].as_object().unwrap();
            assert!(takes.contains_key("folder"));
            for place in ["target", "targetId", "environment", "environmentId", "core", "host"] {
                assert!(!takes.contains_key(place), "{place}");
            }
        }
    }

    #[test]
    fn guest_never_sees_or_calls_incoming_tools() {
        for persons in [true, false] {
            let guest = for_target(persons, true);
            assert_eq!(names_in(&guest).len(), if persons { 19 } else { 17 });
            for name in ["tonarius_library_list", "tonarius_library_get", "tonarius_library_propose"] {
                let tool = guest.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap();
                assert_eq!(tool["_meta"], json!({ "anthropic/alwaysLoad": false }));
                assert!(super::super::guide::guide_for_target(Some(name), persons, true).unwrap().starts_with("## The Library"));
            }
            for name in [
                "tonarius_library_incoming_list",
                "tonarius_library_incoming_decide",
                "tonarius_settings_get",
                "tonarius_setting_set",
                "tonarius_question_page_create",
            ] {
                assert!(!guest.to_string().contains(name));
                assert!(!available(name, true));
                assert!(available(name, false));
            }
        }
        use super::super::args::arguments_fit;
        assert!(arguments_fit(NATIVE[1], &json!({"id":"a","decision":"accept","scope":"all"}), true).is_err());
        assert!(arguments_fit(NATIVE[1], &json!({"id":"a","decision":"reject","approved":true}), false).is_err());
        assert!(arguments_fit(NATIVE[1], &json!({"id":"a","decision":"accept"}), false).is_ok());
    }

    /// Only This PC controls its power: in an environment neither the list nor
    /// the guide has the tool, in a chat or a lead. On This PC a chat has both.
    #[test]
    fn an_environment_is_not_offered_the_power_tool() {
        use super::super::guide::{guide_for_target, TOPICS};
        for persons in [true, false] {
            assert!(!for_target(persons, true).to_string().contains(POWER_SET));
            assert!(!guide_for_target(None, persons, true).unwrap().contains(POWER_SET));
            assert!(guide_for_target(Some(POWER_SET), persons, true).unwrap_err().starts_with("no topic"));
            for (topic, _) in TOPICS.iter().filter(|(topic, _)| offered(topic, persons, true)) {
                let text = guide_for_target(Some(topic), persons, true).unwrap();
                assert!(!text.contains(POWER_SET), "{topic}: {text}");
            }
        }
        // The section keeps its other lines, a chat's own among them.
        let helpers = guide_for_target(Some("helpers"), true, true).unwrap();
        assert!(helpers.contains("`tonarius_notification_send`") && helpers.contains("`tonarius_run_list`"), "{helpers}");
        // Whoever reads it, and wherever, keeps the check before a stop.
        let check = "- Before anything that stops Tonarius's core or the PC: `tonarius_session_list` for helpers at work";
        for (persons, guest) in [(true, false), (false, false), (true, true), (false, true)] {
            assert!(guide_for_target(Some("helpers"), persons, guest).unwrap().contains(check), "persons {persons}, guest {guest}");
        }
        assert!(names_in(&for_target(true, false)).contains(&POWER_SET));
        assert!(guide_for_target(Some(POWER_SET), true, false).unwrap().contains("To turn the PC off use `tonarius_power_set`"));
    }

    /// The file tool is a chat's in an environment, and nobody else hears of it.
    #[test]
    fn only_a_chat_in_an_environment_is_offered_the_file_tool() {
        use super::super::args::arguments_fit;
        use super::super::guide::guide_for_target;
        for (persons, guest, has) in [(true, true, true), (false, true, false), (true, false, false), (false, false, false)] {
            let list = for_target(persons, guest);
            assert_eq!(names_in(&list).contains(&FILE_COPY), has, "persons {persons}, guest {guest}");
            assert_eq!(list.to_string().contains(FILE_COPY), has);
            assert_eq!(guide_for_target(None, persons, guest).unwrap().contains(FILE_COPY), has);
            assert_eq!(guide_for_target(Some(FILE_COPY), persons, guest).is_ok(), has);
        }
        let list = for_target(true, true);
        let tool = list.as_array().unwrap().iter().find(|t| t["name"] == FILE_COPY).unwrap();
        assert_eq!(tool["_meta"], json!({ "anthropic/alwaysLoad": false }));
        assert!(guide_for_target(Some(FILE_COPY), true, true).unwrap().starts_with("## Files to and from the user's PC"));
        let volume = std::env::temp_dir();
        crate::core_volume::as_guest(&volume, || {
            let fits = |args: Value| arguments_fit(FILE_COPY, &args, true).is_ok();
            for to in ["pc", "environment"] {
                assert!(fits(json!({ "path": "/work/a.pdf", "to": to, "why": "Done." })));
                assert!(crate::file_copy::To::read(to).is_some());
            }
            for bad in [
                json!({ "path": "/work/a.pdf", "to": "D:\\Work", "why": "Done." }),
                json!({ "path": "/work/a.pdf", "why": "Done." }),
                json!({ "path": "/work/a.pdf", "to": "pc" }),
                json!({ "path": "/work/a.pdf", "to": "pc", "why": "Done.", "folder": "C:\\Windows" }),
            ] {
                assert!(!fits(bad.clone()), "{bad}");
            }
        });
    }

    /// A page is a person's chat's to make. Its schema is the same small one for
    /// every page, as both CLIs cut a large or a nested one.
    #[test]
    fn a_chat_is_offered_the_question_page_and_its_grammar() {
        use super::super::args::arguments_fit;
        use super::super::guide::guide_for_target;
        for (persons, guest) in [(true, false), (false, false), (true, true), (false, true)] {
            let has = persons && !guest;
            let list = for_target(persons, guest);
            assert_eq!(list.to_string().contains(QUESTION_PAGE), has, "persons {persons}, guest {guest}");
            assert_eq!(guide_for_target(None, persons, guest).unwrap().contains(QUESTION_PAGE), has);
            assert_eq!(guide_for_target(Some(QUESTION_PAGE), persons, guest).is_ok(), has);
        }
        let list = for_target(true, false);
        let tool = list.as_array().unwrap().iter().find(|t| t["name"] == QUESTION_PAGE).unwrap();
        let takes = tool["inputSchema"]["properties"].as_object().unwrap();
        assert!(takes.values().all(|it| it["type"] == "string" || it["items"] == json!({ "type": "string" })), "{takes:?}");
        assert_eq!(takes.len(), tool["inputSchema"]["required"].as_array().unwrap().len());
        let text = guide_for_target(Some(QUESTION_PAGE), true, false).unwrap();
        for kind in ["section", "item", "option", "recommend", "picture"] {
            assert!(text.contains(&format!("`[\"{kind}\", ")), "{kind}: {text}");
        }
        // The example in the description is a row that a page takes, after its section.
        let rows = json!(["[\"section\",\"Roof\"]", "[\"item\",\"roof\",\"Which roof?\"]"]);
        let said = tool["inputSchema"]["properties"]["rows"]["description"].as_str().unwrap();
        assert!(said.contains(rows[1].as_str().unwrap()), "{said}");
        let page = json!({ "requestKey": "1", "language": "en", "title": "Roofs", "saveLabel": "Save", "sendLabel": "Send", "rows": rows });
        assert!(crate::questions::checked(&page).is_ok());
        assert!(arguments_fit(QUESTION_PAGE, &page, true).is_ok());
        for (key, value) in
            [("environment", json!("a")), ("conversation", json!("b")), ("rows", json!([["section", "Roof"]])), ("title", json!(null))]
        {
            let mut bad = page.clone();
            bad[key] = value;
            assert!(arguments_fit(QUESTION_PAGE, &bad, true).is_err(), "{key}");
        }
    }

    fn names_in(list: &Value) -> Vec<&str> {
        list.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect()
    }

    /// A person's chat is offered every tool, and only the rare ones behind
    /// Claude Code's tool search: what drives a helper, `tonarius_report_get`
    /// after each notice among it, stays loaded.
    #[test]
    fn a_chat_gets_every_tool_and_only_the_rare_ones_deferred() {
        let list = tools_as(true);
        assert_eq!(list, tools());
        assert_eq!(names_in(&list).len(), 24);
        for t in list.as_array().unwrap() {
            let name = t["name"].as_str().unwrap();
            if RARE.contains(&name) {
                assert_eq!(t["_meta"], json!({ "anthropic/alwaysLoad": false }), "{name}");
            } else {
                assert!(t.get("_meta").is_none(), "{name} is to stay loaded");
            }
        }
        assert!(list.to_string().contains("scope all"));
    }

    /// A lead is offered the tools it may use: none of a person's chat's
    /// own, and no word of a scope, in a schema, a description or a topic.
    #[test]
    fn a_lead_gets_no_persons_tool_and_no_scope() {
        let list = tools_as(false);
        let names = names_in(&list);
        assert_eq!(names.len(), 19, "{names:?}");
        assert!(PERSONS_ONLY.iter().all(|n| !names.contains(n)), "{names:?}");
        let text = list.to_string();
        assert!(!text.contains("scope"), "{text}");
        assert!(PERSONS_ONLY.iter().all(|n| !text.contains(n)), "{text}");
        // The same tools otherwise, in the same order, deferred alike.
        let chat = tools_as(true);
        let kept: Vec<&Value> = chat.as_array().unwrap().iter().filter(|t| !PERSONS_ONLY.iter().any(|n| t["name"] == *n)).collect();
        for (lead, chat) in list.as_array().unwrap().iter().zip(kept) {
            assert_eq!(lead["name"], chat["name"]);
            assert_eq!(lead["_meta"], chat["_meta"], "{}", lead["name"]);
            assert_eq!(lead["annotations"], chat["annotations"], "{}", lead["name"]);
        }
    }

    /// Who is offered which list: a tooled person's chat all of it, the dev
    /// caller too (in the test build alone), a lead its share, a session
    /// without tools nothing. A lead whose chat is gone stays one; a helper
    /// the person took over is their chat from its next start.
    #[test]
    fn the_list_goes_by_the_callers_role() {
        use crate::provider::Provider;
        let acc = "C:/acc/anthropic/one";
        let bg = json!({ "background": true });
        agents::register("tr-chat", Provider::Claude, "C:/p", acc, None, true, json!({}));
        agents::register("tr-lead", Provider::Claude, "C:/p", acc, Some("tr-chat"), true, bg.clone());
        agents::register("tr-plain", Provider::Claude, "C:/p", acc, Some("tr-chat"), false, bg.clone());
        assert_eq!(tools_for("tr-chat"), tools_as(true));
        assert_eq!(tools_for("tr-lead"), tools_as(false));
        assert_eq!(tools_for("tr-plain"), json!([]));
        if cfg!(tonarius_test) {
            assert_eq!(tools_for(agents::DEV_CALLER), tools_as(true));
        }
        // Orphaned: its chat deleted, and started again with no parent and
        // not in the background, it is still no person's chat.
        agents::forget("tr-chat");
        assert_eq!(agents::parent_of("tr-lead"), None);
        assert_eq!(tools_for("tr-lead"), tools_as(false));
        agents::register("tr-lead", Provider::Claude, "C:/p", acc, None, true, json!({}));
        assert_eq!(tools_for("tr-lead"), tools_as(false), "an orphan stays a lead");
        // Taken over by the person and started as their chat.
        agents::register("tr-top", Provider::Claude, "C:/p", acc, None, true, json!({}));
        agents::register("tr-took", Provider::Claude, "C:/p", acc, Some("tr-top"), true, bg);
        assert_eq!(tools_for("tr-took"), tools_as(false));
        agents::take_over("tr-took", || None).unwrap();
        agents::register("tr-took", Provider::Claude, "C:/p", acc, None, true, json!({}));
        assert_eq!(tools_for("tr-took"), tools_as(true), "the person's chat now");
        for id in ["tr-took", "tr-top", "tr-plain", "tr-lead"] {
            agents::forget(id);
        }
    }

    #[test]
    fn spawn_explains_when_project_hook_grants_are_pinned() {
        let tools = tools();
        let spawn = tools.as_array().unwrap().iter().find(|t| t["name"] == "tonarius_session_spawn").unwrap();
        assert!(spawn["description"].as_str().unwrap().contains("pins the first launch's project hook grants when hook trust is off"));
    }

    /// Whose account, where, on which model and with what rights a helper runs is its
    /// caller's to name: the schema requires what goes for both CLIs, and the
    /// settings of the mode say themselves which one requires them.
    #[test]
    fn a_spawn_requires_what_decides_whose_where_and_how() {
        use super::super::guide::guide_text;
        for (persons, guest) in [(true, false), (false, false), (true, true), (false, true)] {
            let list = for_target(persons, guest);
            let of = |name: &str| list.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["inputSchema"].clone();
            let spawn = of("tonarius_session_spawn");
            assert_eq!(spawn["required"], json!(["prompt", "account", "folder", "model"]));
            let said = |key: &str| spawn["properties"][key]["description"].as_str().unwrap().to_owned();
            assert!(["account", "folder"].iter().all(|k| said(k).contains("\"mine\"")));
            assert!(["model", "permissionMode", "approval", "sandbox"].iter().all(|k| said(k).contains("\"account\"")));
            assert!(said("permissionMode").starts_with("Claude Code, required") && said("approval").starts_with("Codex, required"));
            assert!(said("sandbox").starts_with("Codex, required") && !said("approvalsReviewer").contains("required"));
            // What `"account"` comes to where nothing is set, by the provider and by part.
            assert!(said("permissionMode").ends_with("else auto") && said("sandbox").contains("Codex's own default"));
            assert!(said("account").contains("of names alone"));
            let whole = |name: &str| {
                let tool = list.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap();
                tool["description"].as_str().unwrap().to_owned()
            };
            assert!(whole("tonarius_session_send").contains("tonarius_session_wait, turnsEnded as afterTurn"));
            assert!(whole("tonarius_session_stop").contains("one stopped mid-turn goes after 72"));
            // A lead has no scope to name.
            let scope = if persons { json!(["scope"]) } else { json!([]) };
            assert_eq!(of("tonarius_session_list")["required"], scope);
            assert_eq!(of("tonarius_session_list")["properties"]["state"]["items"]["enum"], json!(agents::STATES));
        }
        let guide = guide_text(Some("tonarius_session_spawn")).unwrap();
        for part in ["starts nothing", "`accountChoice`", "`autoDelete`", "`modeFrom`", "settles no mode"] {
            assert!(guide.contains(part), "{part}: {guide}");
        }
        let accounts = guide_text(Some("tonarius_account_list")).unwrap();
        assert!(accounts.contains("never moved to another") && accounts.contains("`[\"mine\"]`"), "{accounts}");
    }

    /// What a lead's tools do not take is not in the guide it reads: a board, and
    /// the scope that finds one, are a chat's (dispatch would refuse both).
    #[test]
    fn a_lead_reads_of_no_board() {
        use super::super::guide::guide_for_target;
        for guest in [false, true] {
            let read = |persons| guide_for_target(Some("tonarius_session_list"), persons, guest).unwrap();
            let (chat, lead) = (read(true), read(false));
            assert!(chat.contains("`board: \"mine\"`") && chat.contains("`outOfScope`"), "{chat}");
            for words in ["board: \"mine\"", "This board", "outOfScope", "each chat with its `board`"] {
                assert!(!lead.contains(words), "{words}: {lead}");
            }
            assert!(lead.contains("`tonarius_session_list` rows have") && lead.contains("leaves `scope` out"), "{lead}");
        }
    }

    /// In an environment a Library change holds there at once; on This PC
    /// nothing changes before the operator's click.
    #[test]
    fn a_library_change_says_where_it_holds_at_once() {
        let said = |guest: bool| {
            let list = for_target(true, guest);
            let tool = list.as_array().unwrap().iter().find(|t| t["name"] == "tonarius_library_propose").unwrap();
            tool["description"].as_str().unwrap().to_owned()
        };
        assert!(said(true).contains("in this environment, at once"), "{}", said(true));
        assert!(said(false).contains("Nothing changes until the operator accepts it"), "{}", said(false));
    }

    /// The two tools of Library review are answered by the Library's section:
    /// how edits wait, what a decision asks for and who accepts, to a chat and
    /// a lead. In an environment the section has none of it.
    #[test]
    fn the_incoming_topics_return_the_library_section() {
        use super::super::guide::guide_for_target;
        let library = |persons, guest| guide_for_target(Some("tonarius_library_list"), persons, guest).unwrap();
        for persons in [true, false] {
            for topic in ["tonarius_library_incoming_list", "tonarius_library_incoming_decide"] {
                let text = guide_for_target(Some(topic), persons, false).unwrap();
                assert!(text.starts_with("## The Library") && !text.contains("Working with helpers"), "{text}");
                for part in
                    ["nothing changes until the operator", "asks the operator to accept", "only their click", "had not decided after 20 s"]
                {
                    assert!(text.contains(part), "{part}: {text}");
                }
                assert_eq!(text, library(persons, false));
            }
            let guest = library(persons, true);
            assert!(guest.contains("Read an item before you change it") && !guest.contains("incoming"), "{guest}");
        }
    }

    /// Moving work to another account has a topic of its own, offered to a
    /// chat and a lead alike and named in the tool's description: a chat gets
    /// the procedure, a lead what it can do itself, wherever it runs.
    #[test]
    fn the_guide_tells_how_to_move_to_another_account() {
        use super::super::guide::{guide_for_target, guide_text, sections, MOVING_LEAD};
        let text = guide_text(Some("moving")).unwrap();
        assert!(text.starts_with("## Moving to another account") && text.contains("user's chats"), "{text}");
        assert!(sections().contains(&("Moving to another account", text.as_str())), "a chat gets the whole section");
        for guest in [false, true] {
            assert_eq!(guide_for_target(Some("moving"), true, guest).unwrap(), text);
            let lead = guide_for_target(Some("moving"), false, guest).unwrap();
            assert_eq!(lead, MOVING_LEAD, "nothing in it is dropped");
            assert!(lead.starts_with("## Moving to another account") && lead.contains("`BLOCKED:`"), "{lead}");
            assert!(!lead.contains("scope") && !lead.contains("The user starts the new chat"), "{lead}");
        }
        assert!(guide_text(None).unwrap().contains("Moving to another account: moving"));
        let tools = tools();
        let guide = tools.as_array().unwrap().iter().find(|t| t["name"] == "tonarius_guide_get").unwrap();
        assert!(guide["description"].as_str().unwrap().contains("moving"));
        assert!(guide["inputSchema"]["properties"]["topic"]["enum"].as_array().unwrap().iter().any(|t| t == "moving"));
    }

    /// What a lead reads in the guide and hears in an error names only what
    /// it is offered; what it is not offered stays refused.
    #[test]
    fn a_lead_is_told_only_of_what_it_is_offered() {
        use super::super::args::arguments_fit;
        use super::super::guide::{guide_text, guide_text_as, TOPICS};
        let lead_names = |text: &str| PERSONS_ONLY.iter().any(|n| text.contains(n));
        let index = guide_text_as(None, false).unwrap();
        assert!(!lead_names(&index) && index.contains("tonarius_run_list"), "{index}");
        assert!(lead_names(&guide_text(None).unwrap()));
        for (topic, _) in TOPICS.iter().filter(|(t, _)| !PERSONS_ONLY.contains(t)) {
            let text = guide_text_as(Some(topic), false).unwrap();
            assert!(!lead_names(&text), "{topic}: {text}");
        }
        // The section the two are in keeps the rest of its lines.
        let helpers = guide_text_as(Some("helpers"), false).unwrap();
        assert!(helpers.starts_with("## Working with helpers") && helpers.contains("`tonarius_run_list`"), "{helpers}");
        assert!(helpers.contains("`tonarius_guide_get` with no topic"), "{helpers}");
        assert!(guide_text(Some("helpers")).unwrap().contains("tonarius_power_set"));
        for topic in PERSONS_ONLY {
            let e = guide_text_as(Some(topic), false).unwrap_err();
            let offered = e.split("the topics: ").nth(1).unwrap_or_default();
            assert!(e.starts_with("no topic") && offered.contains("tonarius_run_list") && !lead_names(offered), "{e}");
        }
        // An argument's error names the lead's arguments and values, and a
        // scope it is not offered is to be left out; a chat's names them all.
        let e = arguments_fit("tonarius_session_list", &json!({ "bogus": 1 }), false).unwrap_err().told;
        assert!(e.contains("it takes: ") && !e.contains("scope"), "{e}");
        assert!(arguments_fit("tonarius_session_list", &json!({ "bogus": 1 }), true).unwrap_err().told.contains("scope"));
        let e = arguments_fit("tonarius_session_list", &json!({ "scope": "everyone" }), false).unwrap_err().told;
        assert!(e.contains("leave it out") && !e.contains("all"), "{e}");
        assert!(arguments_fit("tonarius_session_list", &json!({ "scope": "everyone" }), true).unwrap_err().told.contains("mine, all"));
        let e = arguments_fit("tonarius_guide_get", &json!({ "topic": "weather" }), false).unwrap_err().told;
        assert!(e.contains("tonarius_run_list") && !lead_names(&e), "{e}");
        // The check is the same for both: a scope it says is passed on to be
        // refused (or not) by the tool, as is a tool it is not offered.
        assert!(arguments_fit("tonarius_session_list", &json!({ "scope": "all" }), false).is_ok());
        assert!(arguments_fit("tonarius_guide_get", &json!({ "topic": "tonarius_power_set" }), false).is_ok());
        assert!(arguments_fit("tonarius_power_set", &json!({ "action": "cancel" }), false).is_ok());
        assert!(!names_as(false).iter().any(|n| PERSONS_ONLY.contains(&n.as_str())) && names_as(true).len() == 24);
    }
}

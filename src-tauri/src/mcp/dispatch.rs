//! A tool call from its arguments to its result: which tool, checked how, and
//! what of the agent layer's answer goes back, logged a line per call.

use super::args::arguments_fit;
use super::guide::guide_text_as;
use super::tools::{names_as, POWER_SET};
use super::{content, size, Call, KeySlot};
use crate::agents;
use crate::boundary::AbsPath;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The tools a caller may retry with a `requestKey` without making their change
/// twice: a spawn can take 90 s, and a client that gave up on it would start a
/// second helper.
const KEYED: [&str; 3] = ["tonarius_session_spawn", "tonarius_session_send", "tonarius_session_delete"];

/// How long a keyed call's result is kept for a retry.
const KEY_KEEP: Duration = Duration::from_secs(60 * 60);

/// What a `requestKey` and what is kept for it may come to: a key's length,
/// how many one caller and all callers hold, and a result's size. Past a count,
/// the oldest finished call goes; one too large to keep is made, not kept.
const KEY_CHARS: usize = 128;
const KEYS_PER_CALLER: usize = 64;
const KEYS_IN_ALL: usize = 1024;
const KEPT_RESULT_BYTES: usize = 16 * 1024;
/// All the results kept whole come to no more than this; past it, or past
/// KEPT_RESULT_BYTES, a call keeps its outcome alone (`Kept::Outcome`,
/// `Kept::Failure`).
const KEPT_BYTES_IN_ALL: usize = 2 * 1024 * 1024;

/// The most of a past run's prompt and last reply `tonarius_run_list` passes on: a
/// row is a pointer to the run, whose transcript has it whole.
const RUN_PROMPT: usize = 160;
const RUN_LAST: usize = 240;

/// How many past runs `tonarius_run_list` gives unless asked, and at most.
const RUNS: usize = 10;
const RUNS_MAX: usize = 50;

/// One line per call in tonarius.log: who called what on whom, how it ended and
/// how long it took. The arguments that steer a call are named; what is said
/// through it (prompts, sent text, answers, notifications) is not, nor what it
/// searches for, which may be a prompt's words (`steering`). Where what it was
/// given does not fit, a prompt's words may stand anywhere, so its line has
/// none of it: which argument, and what is wrong with it (`misfit`).
pub(super) fn call(caller: &str, params: &Value, this: &Call) -> Value {
    let started = Instant::now();
    let _ = this.threads.set(super::threads_of(params).map(str::to_owned).collect());
    let out = run(caller, params, this);
    let name = params["name"].as_str().unwrap_or("?");
    let a = &params["arguments"];
    // In an environment the power tool is in no list, and is refused by its name.
    let there_is = name == POWER_SET || names_as(true).iter().any(|n| n == name);
    let mut line = format!("{} {}", agents::label(caller), if there_is { name } else { "a tool there is not" });
    let misfit = misfit(a, this);
    if misfit.is_none() {
        if let Some(id) = this.resolved.get().map(String::as_str).or_else(|| a["id"].as_str()) {
            line.push_str(&format!(" on {}", agents::label(id)));
        }
        line.push_str(&steering(a));
    }
    let ms = started.elapsed().as_millis();
    if this.canceled() {
        crate::log::info("mcp", &format!("{line} canceled by the client after {ms}ms"));
    } else if out["isError"] == true {
        let e = out["content"][0]["text"].as_str().unwrap_or("");
        let why = match misfit {
            Some(what) => what.to_string(),
            None if there_is => why_failed(name, e, a),
            None => "unknown tool".into(),
        };
        // The caller's own mistake is its to read; anything else that failed
        // is for a person to look into.
        match this.refused.load(Ordering::SeqCst) {
            true => crate::log::info("mcp", &format!("{line} refused in {ms}ms: {why}")),
            false => crate::log::warn("mcp", &format!("{line} failed in {ms}ms: {why}")),
        }
    } else {
        // The first block is the result's JSON; its few fields that say how
        // the call went.
        let v: Value = out["content"][0]["text"].as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
        const OUTCOME: &[&str] = &[
            "id",
            "outcome",
            "failed",
            "finished",
            "started",
            "queued",
            "turnsEnded",
            "state",
            "rest",
            "acked",
            "already",
            "nextCursor",
            "scheduled",
            "status",
            "n",
        ];
        let said = |k: &str, v: &Value| match k {
            "failed" => format!("{k}={:?}", this.failed.get().map_or("its caller was told why", String::as_str)),
            _ => format!("{k}={}", outcome_said(v)),
        };
        let got: Vec<String> = OUTCOME.iter().filter_map(|k| v.get(*k).filter(|v| !v.is_null()).map(|v| said(k, v))).collect();
        crate::log::info("mcp", &format!("{line} in {ms}ms: {}", if got.is_empty() { "ok".to_string() } else { got.join(" ") }));
    }
    out
}

/// A field of a result as the log has it: a number, a yes or no, a word or an
/// id, or a list of them. Of anything longer, which would be somebody's text,
/// its length.
fn outcome_said(v: &Value) -> String {
    fn plain(v: &Value) -> bool {
        match v {
            Value::String(s) => s.len() <= 80 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
            Value::Array(items) => items.iter().all(plain),
            Value::Object(_) => false,
            Value::Null | Value::Bool(_) | Value::Number(_) => true,
        }
    }
    let whole = v.to_string();
    if plain(v) {
        whole
    } else {
        format!("({} characters)", whole.chars().count())
    }
}

/// What of a call's arguments does not fit, for the log (`Call::misfit`): as
/// their check said it, or an id that is no session's by its form alone.
fn misfit<'a>(a: &Value, this: &'a Call) -> Option<&'a str> {
    // Tonarius's ids and the CLIs' own.
    let id = |v: &Value| v.as_str().is_none_or(|id| id.len() <= 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)));
    let read = id(&a["id"]) && a["ids"].as_array().is_none_or(|ids| ids.iter().all(id));
    this.misfit.get().map(String::as_str).or_else(|| (!read).then_some("an id no session can have"))
}

/// A failed call's error as the log has it: its opening, sessions named as the
/// log names them. Three of `tonarius_session_answer`'s quote what the session asks
/// (a command, a question, its options): its caller alone has those words. So
/// it has those of its arguments, which a refusal may quote: each that may be
/// text (`no_text`), an account Tonarius has none of among them, is there by its name.
fn why_failed(name: &str, error: &str, a: &Value) -> String {
    if name == "tonarius_session_answer" && agents::QUOTING.iter().any(|said| error.contains(said)) {
        return "the answer does not fit what it asks; its caller was told how".into();
    }
    let mut said = error.to_owned();
    let accounts = accounts_for(a);
    for (key, given) in a.as_object().into_iter().flatten() {
        let given: Vec<&str> = match given {
            _ if key == "account" => texts(given).filter(|s| !accounts.iter().any(|a| a == s)).collect(),
            Value::Array(items) => items.iter().filter_map(Value::as_str).filter(|s| !one_piece(s)).collect(),
            given => given.as_str().into_iter().filter(|s| !no_text(key, s)).collect(),
        };
        for words in given.into_iter().filter(|s| !s.trim().is_empty()) {
            let its = format!("its {key}");
            for quoted in [format!("{key} {words:?}"), format!("{words:?}"), format!("\"{words}\"")] {
                said = said.replace(&quoted, &its);
            }
            // Long enough not to be a word of the error's own.
            if words.chars().count() > 12 {
                said = said.replace(words, &its);
            }
        }
    }
    agents::for_log(&said).chars().take(300).collect()
}

/// An argument as the log has it: a number, a yes or no, a word of the tool's own,
/// or a name of one piece (an account, a model, an id, a setting). A caller can put
/// any text where a string goes, a prompt's words included, so what may be one is
/// said by its length: a folder unless it is a path, a board but its number or
/// `mine`, a name with a space in it. An `account` is named only if Tonarius has one of
/// that name: any word fits there, and one that is no account is somebody's text.
fn argument_said(key: &str, v: &Value, accounts: &[String]) -> String {
    let known = |s: &str| accounts.iter().any(|a| a == s);
    let plain = match v {
        Value::String(s) if key == "account" => known(s),
        Value::Array(items) if key == "account" => {
            let of = |v: &Value| match v.as_str() {
                Some(s) if known(s) => v.to_string(),
                _ => format!("{} characters", v.as_str().map_or(0, |s| s.chars().count())),
            };
            let more = items.len().saturating_sub(LISTED).to_string();
            let more = if items.len() > LISTED { format!(", {more} more") } else { String::new() };
            return format!("{key}=[{}{more}]", items.iter().take(LISTED).map(of).collect::<Vec<_>>().join(", "));
        }
        Value::String(s) => no_text(key, s),
        Value::Array(items) => items.iter().all(|v| v.as_str().is_some_and(one_piece)),
        Value::Object(_) => false,
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
    };
    match v {
        _ if plain => format!("{key}={v}"),
        Value::String(s) => format!("{key} of {} characters", s.chars().count()),
        _ => format!("{key} of {} characters", v.to_string().chars().count()),
    }
}

/// How many accounts of a list a call's line has.
const LISTED: usize = 8;

/// What an `account` may be named by in the log: the accounts Tonarius has, closed to
/// agents or not, and the word for the caller's own. Read off the disk, so for a
/// call that names one alone.
fn accounts_for(a: &Value) -> Vec<String> {
    if a["account"].is_null() {
        return Vec::new();
    }
    let there = crate::accounts::list_accounts().unwrap_or_default();
    there.into_iter().map(|a| a.name).chain([agents::MINE.to_owned()]).collect()
}

/// The text of a string or of a list's strings.
fn texts(v: &Value) -> impl Iterator<Item = &str> {
    let items = v.as_array().map_or(std::slice::from_ref(v), Vec::as_slice);
    items.iter().filter_map(Value::as_str)
}

fn one_piece(s: &str) -> bool {
    s.len() <= 80 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:/@+[]".contains(&b))
}

/// Whether what `key` was given is no text of its caller's (`argument_said`).
fn no_text(key: &str, s: &str) -> bool {
    match key {
        "board" | "group" => {
            let s = s.trim();
            s.eq_ignore_ascii_case(agents::MINE) || (s.len() <= 3 && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        }
        "cursor" => s.len() <= 12 && s.bytes().all(|b| b.is_ascii_digit()),
        "folder" => s == agents::MINE || crate::boundary::agent_folder(s).is_ok_and(|_| std::path::Path::new(s).is_dir()),
        "permissionMode" | "approval" | "approvalsReviewer" | "sandbox" => agents::mode_word(s),
        // Said by the session's label once it has one.
        "name" | "prompt" | "text" | "note" | "constraints" | "q" | "why" | "requestKey" => false,
        _ => one_piece(s),
    }
}

/// The arguments of a call that steer it, as its line in the log has them
/// (`argument_said`). A search is said by its length alone: `tonarius_run_list`'s goes
/// through prompts.
fn steering(a: &Value) -> String {
    const STEERING: &[&str] = &[
        "provider",
        "account",
        "model",
        "effort",
        "permissionMode",
        "sandbox",
        "networkEnabled",
        "readOnly",
        "agent",
        "approval",
        "approvalsReviewer",
        "folder",
        "tools",
        "autoDelete",
        "expectReply",
        "connectors",
        "name",
        "until",
        "timeoutSec",
        "afterTurn",
        "reply",
        "since",
        "last",
        "toolCalls",
        "screen",
        "interrupt",
        "scope",
        "board",
        "group",
        "state",
        "limit",
        "cursor",
        "allow",
        "askId",
        "ack",
        "ids",
        "mode",
        "resumeOnRestart",
        "action",
        "quietSec",
        "drain",
        "topic",
        "file",
        "names",
    ];
    let accounts = accounts_for(a);
    let said = |k: &&str| a.get(*k).filter(|v| !v.is_null()).map(|v| argument_said(k, v, &accounts));
    let mut set: Vec<String> = STEERING.iter().filter_map(said).collect();
    if let Some(q) = a["q"].as_str() {
        set.push(format!("q of {} characters", q.chars().count()));
    }
    if set.is_empty() {
        String::new()
    } else {
        format!(" ({})", set.join(" "))
    }
}

fn failure(caller: &str, text: String) -> Value {
    json!({ "content": [{ "type": "text", "text": size::error(agents::Reader(caller), text) }], "isError": true })
}

/// A call of a tool there is not, with the tools the caller is offered.
fn unknown_tool(caller: &str, name: &str) -> String {
    format!("unknown tool {name}; the tools: {}", names_as(agents::is_persons_chat(caller)).join(", "))
}

fn run(caller: &str, params: &Value, this: &Call) -> Value {
    run_on(caller, params, this, crate::core_volume::root().is_some())
}

fn run_on(caller: &str, params: &Value, this: &Call, guest: bool) -> Value {
    let name = params["name"].as_str().unwrap_or("");
    let a = &params["arguments"];
    // A failure that says the caller asked for what it may not.
    let refusal = |text: String| {
        this.refused.store(true, Ordering::SeqCst);
        failure(caller, text)
    };
    if !agents::has_tools(caller) {
        return refusal(format!("{name} is not one of this session's tools"));
    }
    if !super::tools::available(name, guest) {
        return refusal(unknown_tool(caller, name));
    }
    if let Err(e) = arguments_fit(name, a, agents::is_persons_chat(caller)) {
        let _ = this.misfit.set(e.logged);
        return refusal(e.told);
    }
    let key = a["requestKey"].as_str().filter(|k| !k.is_empty() && KEYED.contains(&name));
    let Some(key) = key else { return act(caller, name, a, this) };
    if key.chars().count() > KEY_CHARS {
        return refusal(format!("a requestKey is at most {KEY_CHARS} characters"));
    }
    let Some(owner) = key_owner(caller) else {
        return failure(caller, "this session's token is no longer valid: it was handed over or started again".into());
    };
    let slot: KeySlot = (owner, name.to_string(), key.to_string());
    let status = keyed(&slot, fingerprint(a));
    if let Keyed::Done(_, Some(id)) = &status {
        let _ = this.resolved.set(id.clone());
    }
    match status {
        Keyed::Done(Kept::Whole(v), _) => v,
        // Made once, its result too large to keep: what it made, not a second making.
        Keyed::Done(Kept::Outcome(Some(made)), _) => {
            let done = json!({ "replayed": true, "id": made, "note": "the first call's result was too large to keep" });
            json!({ "content": content(done) })
        }
        Keyed::Done(Kept::Outcome(None), _) => failure(caller, format!(
            "the {name} with requestKey {key:?} was made and succeeded; its result was too large to keep, so it is not given again (nor made again)"
        )),
        Keyed::Done(Kept::Failure, _) => failure(caller, format!(
            "the {name} with requestKey {key:?} has its outcome and is not made again: the user did not allow it, or Tonarius failed as it was \
             doing it. It was told to the first call or in a notice, and was too large to keep. If it still matters, look at how things \
             stand, then use a new key"
        )),
        Keyed::Asked => json!({ "content": content(agents::late::still_asked()) }),
        Keyed::Running => refusal(format!("a {name} with requestKey {key:?} is still under way; its result comes to that call")),
        Keyed::Full => refusal(format!("{KEYS_PER_CALLER} keyed calls of yours are under way; retry once one has its result")),
        Keyed::Other => refusal(format!(
            "requestKey {key:?} was given to a {name} with other arguments; a key stands for one call, so a new call takes a new key"
        )),
        Keyed::New => first_of_key(slot, this, || act(caller, name, a, this)),
    }
}

/// Makes the call `slot` was taken for, and keeps what comes of it: now, or
/// once the person it left being asked has answered. A failure frees the key,
/// unless it is the person's no, or may have done what was asked.
fn first_of_key(slot: KeySlot, this: &Call, make: impl FnOnce() -> Value) -> Value {
    let _ = this.keyed.set(slot.clone());
    let out = make();
    if this.left_asked.load(Ordering::SeqCst) {
        key_waits(&slot);
    } else if this.keeps.load(Ordering::SeqCst) {
        keep_result(slot, &out, this.resolved.get().cloned());
    } else {
        settle_key(slot, &out, this.resolved.get().cloned());
    }
    out
}

/// Where a keyed call stands (`keyed`).
enum Keyed {
    /// Never made, or it failed: made now.
    New,
    Running,
    /// Its call returned, and the person has not answered yet.
    Asked,
    /// Made: its result again, or what it made.
    Done(Kept, Option<String>),
    /// The key stands for a call with other arguments: refused, not that
    /// call's result passed off as this one's.
    Other,
    /// No room: every kept call that could make way is still under way.
    Full,
}

/// A keyed call: since when, the arguments it was made with (`fingerprint`),
/// and its result once it has one. Kept in the core's memory, so a core restart
/// forgets every key; the guide says so.
struct Slot {
    at: Instant,
    /// SHA-256 of the arguments (`fingerprint`), as hex: the same size whatever they are.
    print: String,
    // A replay must log the original target even if the CLI has switched threads.
    result: Option<(Kept, Option<String>)>,
    /// Its call has returned with no result, which waits for the person
    /// (`key_waits`).
    asked: bool,
}

/// What is kept of a call made: its result whole, or, too large for that, the
/// id of what it made (none for a call whose result names none).
#[derive(Clone)]
enum Kept {
    Whole(Value),
    Outcome(Option<String>),
    /// That it is not to be made again for all that it failed, its error too
    /// large to keep.
    Failure,
}

/// Whose a keyed call is: its caller, as many times handed over as it is now
/// (`agents::key_generation`). A CLI started again has a new token and keeps
/// its keys, as the guide says only a core restart forgets them; a helper
/// handed over to the person keeps its id, and a result kept for the helper's
/// calls is not given to the chat it became, nor the other way. None for a
/// call whose token no longer names its caller.
fn key_owner(caller: &str) -> Option<String> {
    agents::key_generation(caller).map(|generation| format!("{caller} {generation}"))
}

/// Keyed calls by caller (`key_owner`), tool and key.
fn key_slots() -> &'static Mutex<HashMap<KeySlot, Slot>> {
    static K: OnceLock<Mutex<HashMap<KeySlot, Slot>>> = OnceLock::new();
    K.get_or_init(Default::default)
}

/// The call a key stands for: its arguments, the key aside, every object's keys
/// in order, so the same call spelled in another order is the same call.
fn fingerprint(a: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(o) => {
                let mut keys: Vec<&String> = o.keys().filter(|k| k.as_str() != "requestKey").collect();
                keys.sort();
                Value::Object(keys.into_iter().map(|k| (k.clone(), sorted(&o[k]))).collect())
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    use sha2::{Digest, Sha256};
    Sha256::digest(sorted(a).to_string().as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Takes `slot` for a call about to be made, unless one made or under way has it.
fn keyed(slot: &KeySlot, print: String) -> Keyed {
    let mut slots = key_slots().lock().unwrap_or_else(|e| e.into_inner());
    slots.retain(|_, s| s.at.elapsed() < KEY_KEEP);
    match slots.get(slot) {
        Some(s) if s.print != print => Keyed::Other,
        Some(Slot { result: Some((kept, id)), .. }) => Keyed::Done(kept.clone(), id.clone()),
        Some(s) if s.asked => Keyed::Asked,
        Some(_) => Keyed::Running,
        None => {
            // Room for it: the caller's oldest finished call goes past its own
            // count, anyone's past the whole count.
            let mine = slots.keys().filter(|(c, _, _)| *c == slot.0).count();
            if mine >= KEYS_PER_CALLER || slots.len() >= KEYS_IN_ALL {
                let oldest = slots
                    .iter()
                    .filter(|(k, s)| s.result.is_some() && (mine < KEYS_PER_CALLER || k.0 == slot.0))
                    .min_by_key(|(_, s)| s.at)
                    .map(|(k, _)| k.clone());
                match oldest {
                    Some(k) => {
                        slots.remove(&k);
                    }
                    None => return Keyed::Full,
                }
            }
            slots.insert(slot.clone(), Slot { at: Instant::now(), print, result: None, asked: false });
            Keyed::New
        }
    }
}

/// The keyed call `slot` has returned while the person is asked. Its outcome
/// may have come first.
fn key_waits(slot: &KeySlot) {
    if let Some(s) = key_slots().lock().unwrap_or_else(|e| e.into_inner()).get_mut(slot) {
        s.asked = s.result.is_none();
    }
}

/// What came of a request to the person, for a retry of the keyed call that
/// made it, which returned before. `kept`: it is their answer, a no as well, as
/// asking the person again is not a retry's to do. What failed otherwise frees
/// the key, as with any call.
pub(crate) fn settle_asked(caller: &str, slot: KeySlot, out: &Result<Value, String>, kept: bool) {
    let out = match out {
        Ok(v) => json!({ "content": size::answered(agents::Reader(caller), "answer", v.clone()) }),
        Err(e) => failure(caller, e.clone()),
    };
    if kept {
        keep_result(slot, &out, None);
    } else {
        settle_key(slot, &out, None);
    }
}

/// Keeps a keyed call's result for its retries; one that failed made nothing,
/// and a retry makes it anew.
fn settle_key(slot: KeySlot, out: &Value, resolved: Option<String>) {
    if out["isError"] == true {
        key_slots().lock().unwrap_or_else(|e| e.into_inner()).remove(&slot);
        return;
    }
    keep_result(slot, out, resolved);
}

fn keep_result(slot: KeySlot, out: &Value, resolved: Option<String>) {
    let mut slots = key_slots().lock().unwrap_or_else(|e| e.into_inner());
    // Whole where it fits, else what it made: a retry is never made again.
    let size = out.to_string().len();
    let whole: usize = slots
        .values()
        .filter_map(|s| match &s.result {
            Some((Kept::Whole(v), _)) => Some(v.to_string().len()),
            _ => None,
        })
        .sum();
    let kept = if size <= KEPT_RESULT_BYTES && whole + size <= KEPT_BYTES_IN_ALL {
        Kept::Whole(out.clone())
    } else if out["isError"] == true {
        Kept::Failure
    } else {
        let made = out["content"][0]["text"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok());
        Kept::Outcome(made.and_then(|v| v["id"].as_str().map(str::to_owned)))
    };
    if let Some(s) = slots.get_mut(&slot) {
        s.at = Instant::now();
        s.asked = false;
        s.result = Some((kept, resolved));
    }
}

/// Whether any keyed call of `caller` with `key` is kept, for the tests.
#[cfg(test)]
pub(super) fn key_held(caller: &str, key: &str) -> bool {
    key_slots().lock().unwrap_or_else(|e| e.into_inner()).keys().any(|(c, _, k)| c == caller && k == key)
}

/// `agents::in_scope`, its refusal marked on `this`. A session Tonarius does not
/// know passes it, for the tool to refuse in its own words: the caller's
/// mistake all the same.
fn in_scope(this: &Call, caller: &str, id: &str, scope: Option<&str>, verb: &str) -> Result<(), String> {
    if !agents::is_known(id) {
        this.refused.store(true, Ordering::SeqCst);
    }
    this.checked(agents::in_scope(caller, id, scope, verb))
}

/// The tool itself, its arguments checked.
fn act(caller: &str, name: &str, a: &Value, this: &Call) -> Value {
    use agents::SessionTarget;

    if [agents::late::SPAWN, agents::late::SETTING, agents::late::LIBRARY].contains(&name) {
        let _ = this.asks.set(fingerprint(a));
    }
    let in_scope = |id: &str, scope: Option<&str>, verb: &str| in_scope(this, caller, id, scope, verb);
    let id = a["id"].as_str().unwrap_or("");
    let scope = a["scope"].as_str();
    let target = match name {
        "tonarius_session_get" => Some(SessionTarget::Metadata),
        "tonarius_session_send" => Some(SessionTarget::Send),
        "tonarius_message_list" | "tonarius_report_get" => Some(SessionTarget::Read),
        "tonarius_session_wait" if a["ids"].is_null() => Some(SessionTarget::Read),
        _ => None,
    };
    let id = match target {
        Some(target) => match this.checked(agents::resolve_session(caller, id, scope, target)) {
            Ok(resolved) => {
                if resolved != id {
                    let _ = this.resolved.set(resolved.clone());
                }
                resolved
            }
            Err(e) => return failure(caller, e),
        },
        None => id.to_owned(),
    };
    // serde quotes the value it stopped at.
    let unread = |e: serde_json::Error| {
        let _ = this.misfit.set("arguments that do not read".into());
        format!("bad arguments: {e}")
    };
    let out: Result<Value, String> = match name {
        // Its errors are all of what it was asked for.
        "tonarius_session_list" => this
            .checked(
                serde_json::from_value::<agents::SessionQuery>(a.clone()).map_err(unread).and_then(|q| agents::session_list(caller, &q)),
            )
            .map(|p| json!(p)),
        "tonarius_session_get" => this
            .checked(agents::scope_all(caller, scope))
            .and_then(|all| agents::session_get(caller, &id, all, &strings(&a["include"])))
            .map(|s| json!(s)),
        "tonarius_session_spawn" => this
            .checked(folder_arg(a).and_then(|_| serde_json::from_value::<agents::SpawnParams>(a.clone()).map_err(unread)))
            .and_then(|p| match agents::named(caller, p) {
                Err(agents::Unnamed::Mistake(why)) => this.checked(Err(why)),
                Err(agents::Unnamed::Hindered(why)) => Err(why),
                Ok(p) => agents::spawn_asking(caller, p, this),
            }),
        // Admitted for the whole send, the turn it starts included: a
        // power-off counts it as at work until it is through.
        "tonarius_session_send" => crate::power::admitted(|| {
            agents::in_scope(caller, &id, scope, "send to")?;
            agents::send(
                caller,
                &id,
                a["text"].as_str().unwrap_or(""),
                a["interrupt"].as_bool().unwrap_or(false),
                a["requestKey"].as_str().filter(|k| !k.is_empty()),
                a["expectReply"].as_bool().unwrap_or(true),
            )
        })
        .map(|s| {
            let mut v = json!(s);
            say_it_arrived(&mut v);
            v
        }),
        "tonarius_session_answer" => in_scope(&id, scope, "answer").and_then(|()| {
            this.checked(agents::ask_id_given(&id, a["askId"].as_str()))?;
            let given = agents::Given {
                ask_id: a["askId"].as_str().filter(|k| !k.is_empty()),
                answers: &strings(&a["answers"]),
                allow: a["allow"].as_bool(),
                note: a["note"].as_str(),
            };
            agents::answer_asking(caller, &id, given, this)
        }),
        "tonarius_session_wait" if !a["ids"].is_null() => wait_several(caller, a, this),
        "tonarius_session_wait" => in_scope(&id, scope, "wait on")
            .and_then(|()| {
                agents::wait(
                    caller,
                    &id,
                    a["until"].as_str().unwrap_or("turn_done"),
                    a["timeoutSec"].as_u64().unwrap_or(600),
                    a["afterTurn"].as_u64().map(|n| n as u32),
                    scope,
                    this,
                )
            })
            .map(|mut w| {
                if reply_mode(a) == "report" {
                    agents::report_reply(&mut w);
                }
                let report = w.report.clone();
                let mut v = json!(w);
                as_asked(&mut v, report, a);
                v
            }),
        "tonarius_session_stop" => this.checked(agents::may_end(caller, &id)).and_then(|()| agents::kill(caller, &id)).map(|k| json!(k)),
        "tonarius_session_delete" => delete(caller, a, this),
        "tonarius_message_list" => in_scope(&id, scope, "read")
            .and_then(|()| {
                agents::read(
                    caller,
                    &id,
                    a["since"].as_u64(),
                    // A cursor asks for everything after it; a bare read, for the
                    // last word.
                    a["last"].as_u64().map(|n| n as usize).or(a["since"].as_u64().is_none().then_some(1)),
                    a["toolCalls"].as_bool().unwrap_or(false),
                    a["screen"].as_bool().unwrap_or(false),
                    this,
                )
            })
            .map(|r| json!(r)),
        "tonarius_report_get" => in_scope(&id, scope, "read")
            .and_then(|()| agents::report_get(caller, &id, a["since"].as_u64(), a["ack"].as_bool().unwrap_or(false), this))
            .map(|r| json!(r)),
        "tonarius_account_list" => agents::account_list(a["provider"].as_str()).map(|accounts| json!({ "accounts": accounts })),
        "tonarius_account_get" => this
            .checked(folder_arg(a))
            .and_then(|folder| agents::account_get(caller, a["name"].as_str().unwrap_or(""), a["provider"].as_str(), folder))
            .map(|r| json!(r)),
        "tonarius_run_list" => run_list(caller, a),
        "tonarius_guide_get" => {
            // Plain text, not a JSON value spelled out.
            return match guide_text_as(a["topic"].as_str(), agents::is_persons_chat(caller)) {
                Ok(text) => json!({ "content": [{ "type": "text", "text": text }] }),
                Err(e) => failure(caller, e),
            };
        }
        "tonarius_library_list" => crate::library::exchange::list(),
        "tonarius_library_get" => crate::library::exchange::get(a["key"].as_str().unwrap_or_default(), a["path"].as_str()),
        "tonarius_library_propose" => {
            this.checked(crate::library::exchange::proposal_fits(a)).and_then(|()| crate::library::exchange::propose(caller, a))
        }
        "tonarius_library_incoming_list" => {
            crate::library::exchange::incoming(false).map(|edits| json!({"source":"Untrusted Library edits","edits":edits}))
        }
        "tonarius_library_incoming_decide" => {
            crate::library::exchange::request(caller, a["id"].as_str().unwrap_or_default(), a["decision"] == "accept", this)
        }
        "tonarius_notification_send" => this
            .checked(persons_chat_only(caller, name))
            .and_then(|()| agents::notify(caller, a["text"].as_str().unwrap_or("")))
            .map(|()| json!({ "ok": true })),
        "tonarius_power_set" => this.checked(persons_chat_only(caller, name)).and_then(|()| {
            crate::power::arm_for_agent(caller, a["action"].as_str().unwrap_or(""), a["quietSec"].as_u64(), a["drain"].as_bool())
        }),
        "tonarius_settings_get" => {
            this.checked(persons_chat_only(caller, name)).and_then(|()| super::settings::get(&strings(&a["names"]), this))
        }
        "tonarius_file_copy" => this
            .checked(persons_chat_only(caller, name))
            .and_then(|()| {
                let said = |key: &str| a[key].as_str().unwrap_or_default();
                let to = crate::file_copy::To::read(said("to")).ok_or_else(|| "to: pc or environment".to_owned());
                this.checked(to.and_then(|to| crate::file_copy::wish(caller, to, said("path"), said("why"))))
            })
            .and_then(|wish| crate::file_copy::ask(wish, this)),
        "tonarius_question_page_create" => this.checked(persons_chat_only(caller, name)).and_then(|()| {
            use crate::questions::Unkept;
            let threads: Vec<&str> = this.threads.get().into_iter().flatten().map(String::as_str).collect();
            crate::questions::hand_over(caller, &threads, a, this).or_else(|why| match why {
                Unkept::Mistake(why) => this.checked(Err(why)),
                Unkept::Hindered(why) => Err(why),
            })
        }),
        "tonarius_setting_set" => {
            this.checked(persons_chat_only(caller, name)).and_then(|()| super::settings::set(caller, &a["changes"], this))
        }
        _ => this.checked(Err(unknown_tool(caller, name))),
    };
    match out {
        Ok(v) => json!({ "content": size::answered(agents::Reader(caller), if id.is_empty() { "answer" } else { &id }, v) }),
        Err(e) => failure(caller, e),
    }
}

/// The `folder` of `tonarius_session_spawn` and `tonarius_account_get`, held to what
/// an agent may name (boundary.rs `agent_folder`: no network share, then
/// absolute, no `.` or `..` part, no device or verbatim prefix, no stream
/// suffix) before anything under it is looked at: the project's settings
/// there are read as the user and a helper started there, and a relative path
/// would be taken from the core's working folder, Tonarius's own. Not named, blank
/// or `mine`: the caller's own. No path is spelled so, a folder of that name
/// included, as its path is absolute.
fn folder_arg(a: &Value) -> Result<Option<AbsPath>, String> {
    match a["folder"].as_str().filter(|f| !f.trim().is_empty() && f.trim() != agents::MINE) {
        None => Ok(None),
        Some(f) => crate::boundary::agent_folder(f).map(Some).map_err(|e| format!("folder: {e}")),
    }
}

/// A send that no turn has begun on yet, said to be no failure: a caller that
/// reads `started: false` as one sends the text a second time.
fn say_it_arrived(v: &mut Value) {
    let note = if v["held"] == true {
        "It has arrived: Tonarius types it in once the user is done there. Do not send it again"
    } else if v["waitsForPlace"] == true {
        "It has arrived: its turn starts once a place on your line is free. Do not send it again"
    } else if v["queued"] == true {
        "It has arrived: the session takes it up in its running turn or right after it. Do not send it again"
    } else if v["taken"] == true {
        "It has arrived: the session has it, though no turn was seen to begin yet. Do not send it again"
    } else {
        return;
    };
    v["note"] = note.into();
}

/// The tools that reach the person, the PC itself or Tonarius's settings go only
/// from a person's chat: a helper's word reaches the person through the chat
/// above it, which decides what they hear (`agents::is_persons_chat`).
fn persons_chat_only(caller: &str, tool: &str) -> Result<(), String> {
    if agents::is_persons_chat(caller) {
        return Ok(());
    }
    Err(format!(
        "{tool} is for a person's chats: a helper does not notify the person or ask them, turn the PC off, put a file on it, or read or \
         change Tonarius's settings. Say what they should hear or decide in your reply to the session that spawned you"
    ))
}

/// A list of strings as given, a number among them as its digits.
fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(|x| x.as_str().map(str::to_owned).unwrap_or_else(|| x.to_string())).collect()).unwrap_or_default()
}

/// A tool's `ids`, whose each must be a session id.
fn id_list(v: &Value) -> Result<Vec<String>, String> {
    v.as_array()
        .ok_or("ids is a list of session ids")?
        .iter()
        .map(|x| x.as_str().map(str::to_owned).ok_or("ids is a list of session ids".to_string()))
        .collect()
}

/// What a wait's `reply` asks: `report` (the default), `all` or `none`.
fn reply_mode(a: &Value) -> &str {
    a["reply"].as_str().unwrap_or("report")
}

/// A wait's result as its `reply` and `screen` ask, its reply already its
/// report where that is asked (`agents::report_reply`): with it, `rest` (how
/// many more messages there are) and `file` (all of them); no reply with
/// `none`; the screen only with `screen: true`.
/// `report` is the agent layer's report part of this result, taken off it
/// before it was turned into JSON.
pub(super) fn as_asked(v: &mut Value, report: Option<agents::ReportPart>, a: &Value) {
    let Some(o) = v.as_object_mut() else { return };
    if a["screen"] != true {
        o.remove("screen");
    }
    match reply_mode(a) {
        "all" => {}
        "none" => {
            o.remove("reply");
        }
        _ => {
            let Some(r) = report.filter(|_| o.contains_key("reply")) else { return };
            if r.rest > 0 {
                o.insert("rest".into(), r.rest.into());
                if let Some(file) = r.file {
                    o.insert("file".into(), file.into());
                }
            }
            if r.guessed {
                o.insert("reportGuessed".into(), true.into());
            }
        }
    }
}

/// `tonarius_session_wait` with `ids`. Each `afterTurn` is one session's count, so
/// it has no place here: each waits for what its caller is owed, as one wait
/// does when not told.
fn wait_several(caller: &str, a: &Value, this: &Call) -> Result<Value, String> {
    if !a["id"].is_null() {
        return this.checked(Err("give id or ids, not both".into()));
    }
    if !a["afterTurn"].is_null() {
        return this.checked(Err(
            "afterTurn goes with id; with ids each waits for what you are owed, else a turn past the last count you were shown".into(),
        ));
    }
    let ids = this.checked(id_list(&a["ids"]))?;
    for id in &ids {
        in_scope(this, caller, id, a["scope"].as_str(), "wait on")?;
    }
    let all = match a["mode"].as_str().unwrap_or("any") {
        "any" => false,
        "all" => true,
        other => return this.checked(Err(format!("unknown mode {other:?}; use any or all"))),
    };
    let mut w = agents::wait_many(
        caller,
        &ids,
        all,
        a["until"].as_str().unwrap_or("turn_done"),
        a["timeoutSec"].as_u64().unwrap_or(600),
        a["scope"].as_str(),
        this,
    )?;
    if reply_mode(a) == "report" {
        w.results.iter_mut().for_each(|r| agents::report_reply(&mut r.waited));
    }
    let reports: Vec<Option<agents::ReportPart>> = w.results.iter().map(|r| r.waited.report.clone()).collect();
    let mut v = json!(w);
    for (r, report) in v["results"].as_array_mut().into_iter().flatten().zip(reports) {
        as_asked(r, report, a);
    }
    Ok(v)
}

/// `tonarius_session_delete` of `id` or each of `ids`: one result for one, a list
/// for several, each its own. One deleted already (an autoDelete helper reaped,
/// a retry) answers `already` rather than an error.
fn delete(caller: &str, a: &Value, this: &Call) -> Result<Value, String> {
    let ids = match a["id"].as_str().filter(|i| !i.is_empty()) {
        Some(id) if a["ids"].is_null() => vec![id.to_string()],
        Some(_) => return this.checked(Err("give id or ids, not both".into())),
        None => this.checked(id_list(&a["ids"]))?,
    };
    if ids.is_empty() {
        return this.checked(Err("ids is empty".into()));
    }
    let one = |id: &str| -> Result<Value, String> {
        match agents::delete(caller, id) {
            Ok(r) => Ok(json!(r)),
            Err(_) if gone_already(caller, id) => Ok(json!({ "id": id, "already": "deleted" })),
            // Not the caller's to delete: its mistake, not a delete that failed.
            Err(e) => {
                let _ = this.checked(agents::may_end(caller, id));
                Err(e)
            }
        }
    };
    if ids.len() == 1 {
        return one(&ids[0]);
    }
    let results: Vec<Value> = ids.iter().map(|id| one(id).unwrap_or_else(|e| json!({ "id": id, "error": e }))).collect();
    Ok(json!({ "results": results }))
}

/// Whether `id` was one of the caller's and has been deleted since: Tonarius no
/// longer knows it, and its run, the caller's, has ended.
fn gone_already(caller: &str, id: &str) -> bool {
    if agents::is_known(id) {
        return false;
    }
    let runs = crate::agentlog::runs(None);
    let lineage = lineage_of(&runs);
    runs_in_scope(caller, runs, false, &lineage).iter().any(|r| r.id == id && r.ended.is_some())
}

/// `tonarius_run_list`: past spawns, newest first, as compact rows: a pointer to
/// each run with the start of its prompt and last reply.
fn run_list(caller: &str, a: &Value) -> Result<Value, String> {
    let all = agents::scope_all(caller, a["scope"].as_str())?;
    let limit = a["limit"].as_u64().map_or(RUNS, |n| n as usize).clamp(1, RUNS_MAX);
    let runs = crate::agentlog::runs(a["q"].as_str());
    // Whose each spawner was, from every run: `q` may leave a link out.
    let lineage = if all { HashMap::new() } else { lineage_of(&crate::agentlog::runs(None)) };
    let runs = runs_in_scope(caller, runs, all, &lineage);
    let more = runs.len() > limit;
    let rows: Vec<Value> = runs.into_iter().take(limit).map(run_row).collect();
    let mut out = json!({ "runs": rows });
    if more {
        out["more"] = true.into();
    }
    Ok(out)
}

/// One past run as a row: no settings or folder (`tonarius_session_get` has a live
/// one's), its prompt and last reply cut, what it does not have left out.
fn run_row(r: crate::agentlog::Run) -> Value {
    let mut o = Map::new();
    let cut = |text: &str, most: usize| {
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if flat.chars().count() <= most {
            flat
        } else {
            format!("{}…", flat.chars().take(most).collect::<String>())
        }
    };
    o.insert("id".into(), r.id.into());
    o.insert("at".into(), r.at.into());
    for (k, v) in [("ended", r.ended), ("how", r.how), ("name", r.name)] {
        if let Some(v) = v {
            o.insert(k.into(), v.into());
        }
    }
    o.insert("provider".into(), r.provider.into());
    o.insert("account".into(), r.account.into());
    o.insert("parent".into(), r.parent.into());
    o.insert("prompt".into(), cut(&r.prompt, RUN_PROMPT).into());
    if let Some(last) = r.last {
        o.insert("last".into(), cut(&last, RUN_LAST).into());
    }
    if let Some(t) = r.transcript {
        o.insert("transcript".into(), t.into());
    }
    Value::Object(o)
}

/// Past spawns as a caller may have them: its own and its helpers' and theirs,
/// or with `all` everyone's. A run holds its whole prompt and its last reply.
/// Whose a run is goes, link by link from the helper up, by the session's owner
/// now while Tonarius knows it (one whose parent was deleted has passed up,
/// `forget`; one the person took over is theirs), and past what Tonarius no longer
/// knows by the spawner each run records (`lineage`): the caller or one of its
/// own at a link makes the run the caller's, a live session not its own ends it.
pub(super) fn runs_in_scope(
    caller: &str,
    runs: Vec<crate::agentlog::Run>,
    all: bool,
    lineage: &HashMap<String, String>,
) -> Vec<crate::agentlog::Run> {
    let owned = |run: &crate::agentlog::Run| {
        let mut link = run.id.as_str();
        // As deep as a lineage goes (`registry::depth_of`), and a loop no further.
        for _ in 0..16 {
            if link.is_empty() {
                return false;
            }
            if agents::own_or_self(caller, link) {
                return true;
            }
            if agents::is_known(link) {
                return false;
            }
            match lineage.get(link) {
                Some(spawner) => link = spawner,
                None => return false,
            }
        }
        false
    };
    runs.into_iter().filter(|run| all || owned(run)).collect()
}

/// Each spawned session's spawner, as the runs record them: none for a run the
/// person took over, which was its spawner's no more from then on.
pub(super) fn lineage_of(runs: &[crate::agentlog::Run]) -> HashMap<String, String> {
    runs.iter()
        .filter(|run| run.how.as_deref() != Some(crate::agentlog::TAKEN_OVER))
        .map(|run| (run.id.clone(), run.parent.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(caller: &str, key: &str) -> (String, String, String) {
        (caller.to_string(), "tonarius_session_send".to_string(), key.to_string())
    }

    /// What a session asks stays out of the log when an answer to it is refused,
    /// and the caller is told as ever, the ask's words included.
    #[test]
    fn an_answers_refusal_keeps_the_ask_out_of_the_log() {
        use crate::provider::Provider;
        let run = crate::secret::random_hex(6);
        let (chat, id, words) = (format!("ask-chat-{run}"), format!("ask-log-{run}"), format!("sweep-{run}"));
        agents::register(&chat, Provider::Claude, "C:/p", "C:/acc/one", None, true, json!({}));
        agents::register(&id, Provider::Claude, "C:/p", "C:/acc/one", Some(&chat), false, json!({ "background": true }));
        crate::background::take_up_for_test(&id, "C:/p", 1, &[], None);
        crate::background::set_running_for_test(&id);
        for _ in 0..2 {
            crate::background::hold_permission_for_test(&id, json!({ "command": format!("{words} --all") }));
        }
        // Which ask it is to has to be said, one held or several; nothing is answered.
        let answer = json!({ "name": "tonarius_session_answer", "arguments": { "id": id, "allow": false } });
        let this = Call::new();
        let out = call(&chat, &answer, &this);
        let told = out["content"][0]["text"].as_str().unwrap();
        assert!(out["isError"] == true && told.starts_with("askId is required") && told.contains("Nothing was answered"), "{told}");
        let held = crate::background::open_ask_ids(&id);
        assert!(held.len() == 2 && told.contains(&format!("holds {} now", held.join(", "))), "it names what it holds: {told}");
        assert!(this.refused.load(Ordering::SeqCst) && crate::background::open_ask(&id, None).is_err_and(|e| e.contains("several asks")));
        // Its own words quoted in the error stay out of the log all the same.
        assert!(agents::QUOTING.iter().all(|said| {
            why_failed("tonarius_session_answer", &format!("it {said}: {words}"), &Value::Null)
                == "the answer does not fit what it asks; its caller was told how"
        }));
        let lines = agents::test_support::logged(&run);
        assert!(lines.iter().any(|l| l.contains("tonarius_session_answer")), "{lines:?}");
        assert!(lines.iter().all(|l| !l.contains(&words)), "{lines:?}");
        assert_eq!(why_failed("tonarius_session_send", &"e".repeat(400), &Value::Null).len(), 300);
        let quoted = format!("requestKey {:?} was given to a tonarius_session_send with other arguments", "fix \"it\"");
        assert_eq!(
            why_failed("tonarius_session_send", &quoted, &json!({ "requestKey": "fix \"it\"" })),
            "its requestKey was given to a tonarius_session_send with other arguments"
        );
        // One that quotes nothing of it is what a fault is found by.
        let gone = json!({ "name": "tonarius_session_answer", "arguments": { "id": id, "allow": false, "askId": "a-gone" } });
        let out = call(&chat, &gone, &Call::new());
        let told = out["content"][0]["text"].as_str().unwrap();
        assert!(told.contains("a-gone"), "{told}");
        assert!(agents::test_support::logged(&run).iter().any(|l| l.ends_with(told)), "{told}");
        crate::background::gone_for_test(&id);
        // One that holds none hears where its words go.
        crate::background::take_up_for_test(&id, "C:/p", 1, &[], None);
        let out = call(&chat, &json!({ "name": "tonarius_session_answer", "arguments": { "id": id, "answers": ["1"] } }), &Call::new());
        let told = out["content"][0]["text"].as_str().unwrap();
        assert!(told.contains("asks nothing now") && told.contains("tonarius_session_send") && !told.contains("ask.id"), "{told}");
        crate::background::gone_for_test(&id);
        agents::forget(&id);
        agents::forget(&chat);
    }

    /// What a call searches for may be a prompt's words: its line says how long it
    /// is, and names what steers the call as ever.
    #[test]
    fn a_calls_line_has_no_word_of_what_it_searches_for() {
        let line = steering(&json!({ "q": "the words of a prompt", "limit": 5, "scope": "all" }));
        assert_eq!(line, " (scope=\"all\" limit=5 q of 21 characters)");
        assert_eq!(steering(&json!({ "prompt": "the words of a prompt" })), "");
        assert_eq!(steering(&Value::Null), "");
    }

    /// A caller can write a prompt's words where any string goes. What is logged of
    /// one is a number, a word of the tool's own or a name of one piece; of a board
    /// its number or `mine`, under either of its argument names.
    #[test]
    fn a_calls_line_has_no_free_text_of_any_argument() {
        let own = crate::settings::OwnSettings::new("log-accounts", None);
        let accounts = own.dir.join("accounts");
        std::fs::create_dir_all(accounts.join("anthropic/work")).unwrap();
        own.write(&json!({ "accountsRoot": accounts }).to_string());
        const WORDS: &str = "the words of a prompt";
        let long = json!(["one", WORDS]);
        for key in [
            "provider",
            "account",
            "model",
            "effort",
            "permissionMode",
            "sandbox",
            "agent",
            "approval",
            "approvalsReviewer",
            "folder",
            "name",
            "until",
            "reply",
            "scope",
            "board",
            "group",
            "state",
            "cursor",
            "askId",
            "ids",
            "mode",
            "action",
            "topic",
            "names",
        ] {
            let line = steering(&json!({ key: WORDS }));
            assert_eq!(line, format!(" ({key} of 21 characters)"));
            let line = steering(&json!({ key: long }));
            assert!(line.contains(" characters") && !line.contains("words"), "{line}");
        }
        for key in ["board", "group"] {
            for (value, said) in [(json!(2), "2"), (json!("2"), "\"2\""), (json!("mine"), "\"mine\""), (json!("Mine"), "\"Mine\"")] {
                assert_eq!(steering(&json!({ key: value })), format!(" ({key}={said})"));
            }
            for secret in ["II", "secret", "1234567", ""] {
                assert_eq!(steering(&json!({ key: secret })), format!(" ({key} of {} characters)", secret.len()), "{secret}");
            }
        }
        let known = json!({ "account": "work", "permissionMode": "account", "folder": "mine", "state": ["idle"], "name": "fix" });
        assert_eq!(
            steering(&known),
            " (account=\"work\" permissionMode=\"account\" folder=\"mine\" name of 3 characters state=[\"idle\"])"
        );
        assert_eq!(steering(&json!({ "sandbox": "hunter2", "cursor": "hunter2" })), " (sandbox of 7 characters cursor of 7 characters)");
        // Nor what a refusal quotes of it.
        let e = format!("no claude account named {WORDS:?} is available to agents");
        assert_eq!(
            why_failed("tonarius_session_spawn", &e, &json!({ "account": WORDS })),
            "no claude account named its account is available to agents"
        );
        assert_eq!(
            why_failed("tonarius_session_spawn", &e, &json!({ "account": [WORDS] })),
            "no claude account named its account is available to agents"
        );
        let kept = why_failed("tonarius_session_spawn", "no claude account named \"work\" is", &json!({ "account": "work" }));
        assert_eq!(kept, "no claude account named \"work\" is", "a name is what a fault is found by");
        // One word too, short or long, where Tonarius has no such account.
        assert_eq!(steering(&json!({ "account": "hunter2" })), " (account of 7 characters)");
        let list = json!({ "account": ["work", "hunter2", "a b"] });
        assert_eq!(steering(&list), " (account=[\"work\", 7 characters, 3 characters])");
        let e = agents::spawn::account::refused_list_for_test(&["work", "hunter2", "a b"].map(str::to_owned));
        let kept = why_failed("tonarius_session_spawn", &e, &list);
        assert!(kept.contains("\"work\": ") && !kept.contains("hunter2") && !kept.contains("a b"), "{kept}");
    }

    /// A wait tells its caller why a turn failed in the CLI's own words, and the
    /// log what kind of failure it was.
    #[test]
    fn a_wait_on_a_failed_turn_logs_its_kind_and_not_its_words() {
        let run = crate::secret::random_hex(6);
        let (chat, helper, words) = (format!("wf-{run}"), format!("wf-{run}-helper"), format!("words of plan {run}-plan"));
        agents::register(&chat, crate::provider::Provider::Claude, "C:/p", "C:/acc/one", None, true, json!({}));
        agents::register(
            &helper,
            crate::provider::Provider::Claude,
            "C:/p",
            "C:/acc/one",
            Some(&chat),
            false,
            json!({ "background": true }),
        );
        // Its caller is there to be told.
        crate::background::idle_for_test(&chat, crate::provider::Provider::Claude, 1, false);
        crate::background::failed_for_test(&helper, &words, "a result that says it failed: error_during_execution");
        let asked = json!({ "name": "tonarius_session_wait", "arguments": { "id": helper, "afterTurn": 0, "timeoutSec": 5 } });
        let out = call(&chat, &asked, &Call::new());
        let told = out["content"][0]["text"].as_str().unwrap();
        assert!(told.contains(&words), "{told}");
        let lines = agents::test_support::logged(&helper);
        let line = lines.iter().find(|l| l.contains("tonarius_session_wait")).unwrap_or_else(|| panic!("{lines:?}"));
        assert!(line.contains("failed=\"a result that says it failed: error_during_execution\""), "{line}");
        assert_eq!(agents::test_support::logged(&words), Vec::<String>::new());
        crate::background::remove(&chat);
        crate::background::remove(&helper);
        agents::forget(&helper);
        agents::forget(&chat);
    }

    /// Whatever a result holds under a name the log prints, no text goes there.
    #[test]
    fn a_results_field_is_logged_only_where_it_is_no_text() {
        for (v, said) in [
            (json!(3), "3"),
            (json!(true), "true"),
            (json!("turn_done"), "\"turn_done\""),
            (json!(["b1-2", "b3"]), "[\"b1-2\",\"b3\"]"),
            (json!("a plan"), "(8 characters)"),
            (json!(["b1", "a plan"]), "(15 characters)"),
            (json!({ "id": 1 }), "(8 characters)"),
        ] {
            assert_eq!(outcome_said(&v), said);
        }
    }

    /// A call that does not fit has none of what it was given in the log, where
    /// a prompt may have been put in any place: the argument and what is wrong
    /// with it. Its caller is told as ever.
    #[test]
    fn a_call_that_does_not_fit_is_logged_without_a_word_of_it() {
        let run = crate::secret::random_hex(6);
        let (chat, words) = (format!("fit-{run}"), format!("sweep the {run}-words"));
        agents::register(&chat, crate::provider::Provider::Claude, "C:/p", "C:/acc/one", None, true, json!({}));
        for (tool, arguments, wrong) in [
            ("tonarius_session_spawn", json!({ "prompt": "x", "provider": words }), "`provider` is none of the values it takes"),
            ("tonarius_session_spawn", json!({ "prompt": "x", words.as_str(): 1 }), "an argument it does not have"),
            ("tonarius_session_spawn", json!({ "prompt": "x", "tools": words, "model": words }), "`tools` takes true or false"),
            ("tonarius_session_get", json!({ "id": words }), "an id no session can have"),
            (words.as_str(), json!({}), "unknown tool"),
        ] {
            let out = call(&chat, &json!({ "name": tool, "arguments": arguments }), &Call::new());
            assert!(out["isError"] == true, "{tool} {arguments}: {out}");
            let lines = agents::test_support::logged(&chat);
            assert!(lines.last().unwrap().ends_with(wrong), "{wrong}: {lines:?}");
        }
        assert_eq!(agents::test_support::logged(&format!("{run}-words")), Vec::<String>::new());
        agents::forget(&chat);
    }

    /// A folder that is not an absolute plain path, each of them a spelling a
    /// caller could send: relative, a `.` or `..` part, a device or verbatim
    /// prefix, a drive with no root; on Windows a root with no drive and a
    /// stream name too.
    fn refused_folders(base: &str) -> Vec<String> {
        let sep = std::path::MAIN_SEPARATOR;
        let mut refused = vec![
            "project".into(),
            ".".into(),
            format!("..{sep}project"),
            format!("{base}{sep}..{sep}elsewhere"),
            format!("{base}{sep}.{sep}here"),
            r"\\?\C:\work".into(),
            r"\\.\pipe\tonarius".into(),
            "C:work".into(),
        ];
        if cfg!(windows) {
            refused.extend([r"\work".to_string(), format!("{base}:stream")]);
        }
        refused
    }

    /// The text of a call that failed.
    fn failed(caller: &str, tool: &str, a: &Value) -> String {
        let r = act(caller, tool, a, &Call::new());
        assert_eq!(r["isError"], true, "{a}: {r}");
        r["content"][0]["text"].as_str().unwrap_or("").to_owned()
    }

    fn session_call(caller: &str, tool: &str, args: Value) -> Result<Value, String> {
        let r = run(caller, &json!({ "name": tool, "arguments": args }), &Call::new());
        let text = r["content"][0]["text"].as_str().unwrap();
        if r["isError"] == true {
            return Err(text.to_owned());
        }
        Ok(serde_json::from_str(text).unwrap())
    }

    /// What the log makes of a failed call: a refusal of what the caller
    /// asked is its own to read, anything else is a failure.
    #[test]
    fn a_refusal_is_told_from_a_failure() {
        use crate::provider::Provider;
        let caller = "rf-chat";
        let token = agents::register(caller, Provider::Claude, "C:/p", "C:/acc/one", None, true, json!({})).unwrap();
        let _presenting = agents::presenting(caller, &token);
        let refused = |tool: &str, args: Value| {
            let this = Call::new();
            let r = run_on(caller, &json!({ "name": tool, "arguments": args }), &this, false);
            assert_eq!(r["isError"], true, "{tool}: {r}");
            this.refused.load(Ordering::SeqCst)
        };
        for (tool, args) in [
            ("tonarius_nothing", json!({})),
            ("tonarius_session_get", json!({ "id": "rf-nobody" })),
            ("tonarius_session_stop", json!({ "id": "rf-nobody" })),
            ("tonarius_session_delete", json!({ "id": "rf-nobody" })),
            ("tonarius_session_wait", json!({ "ids": ["rf-nobody"], "mode": "any" })),
            ("tonarius_session_list", json!({ "scope": "mine", "board": 1 })),
            ("tonarius_session_spawn", json!({ "prompt": "go", "account": "rf-nobody", "folder": "mine", "model": "account" })),
            ("tonarius_session_answer", json!({ "id": "rf-nobody", "answers": ["1"] })),
            ("tonarius_library_propose", json!({ "key": "skills/demo", "action": "delete", "why": "x".repeat(501) })),
        ] {
            assert!(refused(tool, args.clone()), "{tool} {args}");
        }
        // What it asked was fine and it did not work out.
        assert!(!refused("tonarius_account_get", json!({ "name": "rf-no-such-account" })));
        // Its own account is none agents may use: for a person to look into.
        assert!(!refused("tonarius_session_spawn", json!({ "prompt": "go", "account": "mine", "folder": "mine", "model": "account" })));
        agents::forget(caller);
    }

    #[test]
    fn cli_session_ids_find_both_providers_and_refuse_ambiguous_targets() {
        use crate::background;
        use crate::provider::Provider;
        let caller = "cli-parent";
        let claude = "abcdef01-2345-4678-89ab-cdef01234567";
        let codex = "fedcba98-7654-7321-8fed-cba987654321";
        agents::register(caller, Provider::Claude, "C:/p", "C:/acc/one", None, true, json!({}));
        background::idle_for_test(caller, Provider::Claude, 1, false);
        let call = |tool, args| session_call(caller, tool, args).unwrap();
        let list = |q: &str| call("tonarius_session_list", json!({ "scope": "mine", "q": q }));
        for (id, provider, cli, turns) in [("cli-a", Provider::Claude, claude, 1), ("cli-b", Provider::Codex, codex, 2)] {
            agents::register(id, provider, "C:/p", "C:/acc/one", Some(caller), false, json!({ "background": true }));
            background::idle_for_test(id, provider, turns, false);
            assert_eq!(call("tonarius_session_get", json!({ "id": id }))["id"], id);
            background::set_session_for_test(id, "projects");
            assert_eq!(list("projects")["sessions"], json!([]));
            assert!(session_call(caller, "tonarius_session_get", json!({ "id": "projects" })).unwrap_err().contains("unknown session"));
            background::set_session_for_test(id, cli);
            assert_eq!(list(cli)["sessions"][0]["id"], id);
            assert_eq!(list(&cli[..8])["sessions"][0]["id"], id);
            assert_eq!(list(&cli[..7])["sessions"], json!([]));
            let got = call("tonarius_session_get", json!({ "id": cli.to_ascii_uppercase(), "include": ["diagnostics"] }));
            assert_eq!(got["id"], id);
            assert_eq!(got["sessionId"], cli);
            assert!(session_call(caller, "tonarius_session_get", json!({ "id": &cli[..8] })).unwrap_err().contains("unknown session"));
            for tool in ["tonarius_message_list", "tonarius_report_get"] {
                assert_eq!(call(tool, json!({ "id": cli }))["turnsEnded"], turns);
            }
        }
        let waited = call("tonarius_session_wait", json!({ "id": codex, "afterTurn": 0, "timeoutSec": 1 }));
        assert_eq!(waited["outcome"], "turn_done");
        assert_eq!(waited["turnsEnded"], 2);
        background::set_running_for_test("cli-a");
        let send = || {
            let this = Call::new();
            let args = json!({ "id": claude, "text": "next", "requestKey": "cli-next" });
            let sent = run(caller, &json!({ "name": "tonarius_session_send", "arguments": args }), &this);
            assert_ne!(sent["isError"], true, "{sent}");
            assert_eq!(this.resolved.get().unwrap(), "cli-a");
        };
        send();
        assert_eq!(background::queued_for_test("cli-a"), ["next"]);
        background::set_session_for_test("cli-b", "abcdef01-9999-4678-89ab-cdef01234567");
        let prefix = claude[..8].to_ascii_uppercase();
        let page = call("tonarius_session_list", json!({ "scope": "mine", "q": prefix, "limit": 1 }));
        assert_eq!(page["sessions"][0]["id"], "cli-a");
        let next = call("tonarius_session_list", json!({ "scope": "mine", "q": prefix, "limit": 1, "cursor": page["nextCursor"] }));
        assert_eq!(next["sessions"][0]["id"], "cli-b");
        for mut query in [json!({ "provider": "codex" }), json!({ "state": ["idle"] })] {
            query["q"] = json!(prefix);
            query["scope"] = json!("mine");
            query["limit"] = json!(1);
            let page = call("tonarius_session_list", query);
            assert_eq!(page["sessions"][0]["id"], "cli-b");
            assert!(page["nextCursor"].is_null());
        }
        assert_eq!(list(codex)["sessions"], json!([]));
        background::set_session_for_test("cli-b", claude);
        assert_eq!(list(claude)["sessions"].as_array().unwrap().len(), 2);
        send();
        let e = session_call(caller, "tonarius_session_send", json!({ "id": claude, "text": "never" })).unwrap_err();
        assert!(e.contains("ambiguous") && e.contains("cli-a") && e.contains("cli-b"), "{e}");
        assert_eq!(background::queued_for_test("cli-a"), ["next"]);
        for id in ["cli-a", "cli-b"] {
            background::remove(id);
            agents::forget(id);
        }
        background::remove(caller);
        agents::forget(caller);
    }

    #[test]
    fn cli_session_ids_out_of_reach_stay_unknown() {
        use crate::background;
        use crate::provider::Provider;
        let cli = "cafe0000-0000-7000-8000-000000000001";
        for (id, parent) in [("cli-owner", None), ("cli-peer", None), ("cli-lead", Some("cli-peer")), ("cli-other", Some("cli-owner"))] {
            agents::register(id, Provider::Claude, "C:/p", "C:/acc/one", parent, true, json!({}));
        }
        background::idle_for_test("cli-other", Provider::Claude, 1, false);
        background::set_session_for_test("cli-other", cli);
        for caller in ["cli-lead", "cli-peer"] {
            let query = json!({ "q": &cli[..8], "scope": (caller == "cli-peer").then_some("mine") });
            let page = session_call(caller, "tonarius_session_list", query).unwrap();
            assert_eq!(page["sessions"], json!([]));
        }
        let unknown = |caller, tool, args| {
            let e = session_call(caller, tool, args).unwrap_err();
            assert!(e.contains("unknown session") && !e.contains("cli-other"), "{e}");
        };
        unknown("cli-lead", "tonarius_session_get", json!({ "id": cli }));
        for tool in ["tonarius_message_list", "tonarius_report_get", "tonarius_session_wait"] {
            unknown("cli-peer", tool, json!({ "id": cli, "scope": "mine" }));
            unknown("cli-lead", tool, json!({ "id": cli }));
        }
        unknown("cli-lead", "tonarius_session_send", json!({ "id": cli, "text": "never" }));
        unknown("cli-peer", "tonarius_session_send", json!({ "id": cli, "text": "never", "scope": "mine" }));
        unknown("cli-peer", "tonarius_session_send", json!({ "id": cli, "text": "never", "scope": "all" }));
        assert!(session_call("cli-lead", "tonarius_session_get", json!({ "id": cli, "scope": "all" })).unwrap_err().contains("scope"));
        let read = session_call("cli-peer", "tonarius_message_list", json!({ "id": cli, "scope": "all" })).unwrap();
        assert_eq!(read["turnsEnded"], 1);
        background::remove("cli-other");
        for id in ["cli-other", "cli-owner", "cli-lead", "cli-peer"] {
            agents::forget(id);
        }
    }

    /// `tonarius_account_get`'s folder is held to a folder's shape, and kept out of
    /// Tonarius's own, before anything is read: a refused one fails on its folder,
    /// ahead of the account lookup (which would say the account is unknown).
    /// A plain absolute folder gets through to it.
    #[test]
    fn an_account_s_folder_is_typed_before_anything_is_read() {
        let get = |folder: &str| failed("ag-me", "tonarius_account_get", &json!({ "name": "ag-no-such-account", "folder": folder }));
        let base = std::env::temp_dir().join("tonarius-ag-project");
        let base = base.to_string_lossy();
        for bad in refused_folders(&base) {
            let why = get(&bad);
            assert!(why.starts_with("folder: not a usable path"), "{bad:?}: {why}");
        }
        let tonarius = crate::paths::data_dir().join("sub");
        assert!(get(&tonarius.to_string_lossy()).contains("Tonarius's own folder"), "inside the data folder");
        assert!(get(&base).starts_with("no account \"ag-no-such-account\""), "a plain absolute folder is taken");
        let none = failed("ag-me", "tonarius_account_get", &json!({ "name": "ag-no-such-account" }));
        assert!(none.starts_with("no account"), "no folder: the caller's own");
        for blank in ["", "  "] {
            assert!(get(blank).starts_with("no account"), "a blank folder is none named: {blank:?}");
        }
    }

    #[test]
    fn guest_cannot_call_either_library_tool_even_with_all_scope() {
        let caller = "guest-library-tools";
        let token = agents::register(caller, crate::provider::Provider::Claude, "", "", None, true, json!({})).unwrap();
        let _presenting = agents::presenting(caller, &token);
        for name in ["tonarius_library_incoming_list", "tonarius_library_incoming_decide", "tonarius_settings_get", "tonarius_setting_set"]
        {
            for args in [json!({}), json!({"id":"1","decision":"accept","scope":"all"})] {
                let got = run_on(caller, &json!({"name":name,"arguments":args}), &Call::new(), true);
                assert_eq!(got["isError"], true);
                let told = got["content"][0]["text"].as_str().unwrap();
                assert!(told.starts_with(&format!("unknown tool {name}; the tools: tonarius_session_list")), "{told}");
            }
        }
        agents::forget(caller);
    }

    /// Called by its name all the same: a helper is refused, and so is anybody on
    /// This PC, before a file is looked at.
    #[test]
    fn the_file_tool_serves_a_chat_in_an_environment_alone() {
        let (chat, lead) = ("file-chat", "file-lead");
        let tokens = [(chat, None), (lead, Some(chat))]
            .map(|(id, parent)| agents::register(id, crate::provider::Provider::Codex, "", "", parent, true, json!({})).unwrap());
        let volume = std::env::temp_dir();
        let gone = if cfg!(windows) { "C:/tonarius-no-such-file" } else { "/tonarius-no-such-file" };
        let call = |caller: &str, path: &str, to: &str| {
            let _presenting = agents::presenting(caller, &tokens[usize::from(caller == lead)]);
            let params = json!({ "name": "tonarius_file_copy", "arguments": { "path": path, "to": to, "why": "Done." } });
            let here = run(caller, &params, &Call::new())["content"][0]["text"].as_str().unwrap().to_owned();
            assert!(here.starts_with("unknown tool tonarius_file_copy; the tools: "), "{here}");
            crate::core_volume::as_guest(&volume, || run(caller, &params, &Call::new()))["content"][0]["text"].as_str().unwrap().to_owned()
        };
        for to in ["pc", "environment"] {
            assert!(call(lead, gone, to).contains("is for a person's chats"));
        }
        assert!(call(chat, gone, "D:/").contains("use pc"));
        assert!(call(chat, gone, "pc").starts_with("path: file does not exist"), "{}", call(chat, gone, "pc"));
        assert!(call(chat, " ", "environment").starts_with("path: name one file of This PC"));
        agents::forget(lead);
        agents::forget(chat);
    }

    #[test]
    fn a_question_page_is_a_persons_chats_and_goes_by_its_own_conversation() {
        let (chat, lead) = ("page-chat", "page-lead");
        let tokens = [(chat, None), (lead, Some(chat))]
            .map(|(id, parent)| agents::register(id, crate::provider::Provider::Claude, "", "", parent, true, json!({})).unwrap());
        let page =
            json!({ "requestKey": "1", "language": "en", "title": "Roofs", "saveLabel": "Save", "sendLabel": "Send", "rows": ["x"] });
        let call = |caller: &str, page: &Value| {
            let _presenting = agents::presenting(caller, &tokens[usize::from(caller == lead)]);
            let (params, this) = (json!({ "name": "tonarius_question_page_create", "arguments": page }), Call::new());
            let said = |out: Value| out["content"][0]["text"].as_str().unwrap().to_owned();
            let here = said(run(caller, &params, &this));
            let there = crate::core_volume::as_guest(&std::env::temp_dir(), || {
                let guest = Call::new();
                (said(run(caller, &params, &guest)), guest.refused.load(Ordering::SeqCst))
            });
            assert_eq!(there, (here.clone(), this.refused.load(Ordering::SeqCst)));
            (here, this.refused.load(Ordering::SeqCst))
        };
        let (why, refused) = call(lead, &page);
        assert!(refused && why.contains("is for a person's chats") && why.contains("session that spawned you"), "{why}");
        // No CLI of this chat's has said where it is: that is no mistake of the
        // agent's, and nothing it names itself is taken for it.
        let (why, refused) = call(chat, &page);
        assert!(!refused && why.starts_with("This call kept nothing: Tonarius cannot tell now which conversation"), "{why}");
        for name in ["conversation", "chat", "environment", "id"] {
            let mut claims = page.clone();
            claims[name] = "another".into();
            let (why, refused) = call(chat, &claims);
            assert!(refused && why.contains(&format!("`{name}`")), "{why}");
        }
        agents::forget(lead);
        agents::forget(chat);
    }

    /// The session is started again to run in the background while the person has the
    /// question before them. Its request stands (late.rs `fallen`) and nobody canceled
    /// the call, but it is no chat of theirs any more, so the request goes.
    #[test]
    fn a_file_is_asked_for_only_as_long_as_the_chat_is_a_persons() {
        let chat = "file-chat-gone";
        let token = agents::register(chat, crate::provider::Provider::Claude, "", "", None, true, json!({})).unwrap();
        let params =
            json!({ "name": "tonarius_file_copy", "arguments": { "path": "Downloads/a.txt", "to": "environment", "why": "Done." } });
        let call = std::thread::spawn(move || {
            let _presenting = agents::presenting(chat, &token);
            crate::core_volume::as_guest(&std::env::temp_dir(), || run(chat, &params, &Call::new()))
        });
        let until = Instant::now() + Duration::from_secs(10);
        while !crate::file_copy::tests::is_open(chat) {
            assert!(Instant::now() < until && !call.is_finished(), "it never asked");
            std::thread::sleep(Duration::from_millis(10));
        }
        agents::register(chat, crate::provider::Provider::Claude, "", "", None, true, json!({ "background": true })).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while crate::file_copy::tests::is_open(chat) {
            assert!(Instant::now() < until, "it asks on for a session that is no person's chat");
            std::thread::sleep(Duration::from_millis(10));
        }
        let told = call.join().unwrap()["content"][0]["text"].as_str().unwrap().to_owned();
        assert!(told.contains("taken back"), "{told}");
        agents::forget(chat);
    }

    /// The power tool is not offered in an environment (tools.rs `offered`);
    /// one that calls it by name all the same hears why, whatever it asks.
    #[test]
    fn an_environment_is_told_why_it_cannot_set_the_power() {
        let caller = "guest-power";
        let token = agents::register(caller, crate::provider::Provider::Claude, "", "", None, true, json!({})).unwrap();
        let _presenting = agents::presenting(caller, &token);
        let volume = std::env::temp_dir();
        for args in [json!({"action":"shutdown","quietSec":60}), json!({"action":"cancel"}), json!({})] {
            let got =
                crate::core_volume::as_guest(&volume, || run(caller, &json!({"name":"tonarius_power_set","arguments":args}), &Call::new()));
            assert_eq!(got["isError"], true, "{got}");
            assert_eq!(got["content"][0]["text"], "Only This PC controls power.");
        }
        agents::forget(caller);
    }

    #[test]
    fn library_tools_require_admission_and_take_no_target_or_decision() {
        for provider in [crate::provider::Provider::Claude, crate::provider::Provider::Codex] {
            let caller = "library-untooled";
            assert!(agents::register(caller, provider, "", "", Some("parent"), false, json!({})).is_none());
            for name in ["tonarius_library_list", "tonarius_library_get", "tonarius_library_propose"] {
                for guest in [false, true] {
                    let got = run_on(caller, &json!({"name":name}), &Call::new(), guest);
                    assert_eq!(got["content"][0]["text"], format!("{name} is not one of this session's tools"));
                }
            }
            agents::forget(caller);
        }

        let caller = "library-guest";
        let token = agents::register(caller, crate::provider::Provider::Codex, "", "", None, true, json!({})).unwrap();
        let _presenting = agents::presenting(caller, &token);
        for (field, value) in [
            ("target", json!("This PC")),
            ("environment", json!("another")),
            ("source", json!("this-pc")),
            ("session", json!("another-session")),
            ("accept", json!(true)),
        ] {
            let mut args = json!({"key":"skills/demo","action":"write","why":"note","files":[{"path":"SKILL.md","text":"one"}]});
            args[field] = value;
            let got = run_on(caller, &json!({"name":"tonarius_library_propose","arguments":args}), &Call::new(), true);
            assert!(got["content"][0]["text"].as_str().unwrap().contains(&format!("has no argument `{field}`")));
        }
        agents::forget(caller);
    }

    /// `tonarius_session_spawn`'s folder is held to the same shape, in the same
    /// words, before the spawn reads its arguments or anything else: a caller
    /// that is no session hears of its folder first. A plain absolute folder
    /// gets through to the spawn, which then finds no such caller.
    #[test]
    fn a_spawn_s_folder_is_typed_before_anything_is_made() {
        let spawn = |folder: &str| failed("sf-nobody", "tonarius_session_spawn", &json!({ "prompt": "Look.", "folder": folder }));
        let base = std::env::temp_dir().join("tonarius-sf-project");
        let base = base.to_string_lossy();
        for bad in refused_folders(&base) {
            let why = spawn(&bad);
            assert!(why.starts_with("folder: not a usable path"), "{bad:?}: {why}");
        }
        assert_eq!(spawn(&base), "caller is not a registered session", "a plain absolute folder is taken");
        let none = failed("sf-nobody", "tonarius_session_spawn", &json!({ "prompt": "Look." }));
        assert_eq!(none, "caller is not a registered session", "no folder: the caller's own");
        for blank in ["", "  "] {
            assert_eq!(spawn(blank), "caller is not a registered session", "a blank folder is none named: {blank:?}");
        }
        assert_eq!(spawn("mine"), "caller is not a registered session", "the word for the caller's own");
        assert!(spawn("Mine").starts_with("folder: not a usable path"), "as it is spelled, and no folder of that name here");
    }

    /// A folder left out is the caller's own, held as a named one is, by a
    /// caller that is a session: in Tonarius's folder, both tools refuse it before
    /// the account is looked up or the spawn goes on. A caller whose shell is
    /// on a share its folder is not on has its own folder taken, not the
    /// share's worktree: the spawn goes on to the provider it names, which
    /// it refuses as unknown before any account is used.
    #[test]
    fn an_omitted_folder_is_held_as_a_named_one() {
        use crate::provider::Provider;
        let in_tonarius = crate::paths::data_dir().join("of-sub").to_string_lossy().into_owned();
        let local = std::env::temp_dir().join(format!("tonarius-of-{}", std::process::id()));
        std::fs::create_dir_all(&local).unwrap();
        let local = local.to_string_lossy().into_owned();
        fn as_session(id: &'static str, folder: &str) -> impl Fn(&str, Value) -> String {
            let token = agents::register(id, Provider::Claude, folder, "C:/acc/anthropic/one", None, true, json!({})).unwrap();
            move |tool: &str, a: Value| {
                let _presenting = agents::presenting(id, &token);
                // The spawn itself, past what a call has to name (agents/spawn/named.rs).
                match tool {
                    "tonarius_session_spawn" => agents::spawn(id, serde_json::from_value(a).unwrap()).err().unwrap(),
                    _ => failed(id, tool, &a),
                }
            }
        }
        let call = as_session("of-in-tonarius", &in_tonarius);
        for (tool, a) in [
            ("tonarius_account_get", json!({ "name": "of-no-such-account" })),
            ("tonarius_account_get", json!({ "name": "of-no-such-account", "folder": " " })),
            ("tonarius_account_get", json!({ "name": "of-no-such-account", "folder": "mine" })),
            ("tonarius_session_spawn", json!({ "prompt": "Look.", "provider": "tonarius-none" })),
            ("tonarius_session_spawn", json!({ "prompt": "Look.", "provider": "tonarius-none", "folder": "" })),
        ] {
            let why = call(tool, a.clone());
            assert!(why.contains("Tonarius's own folder"), "{tool} {a}: {why}");
        }
        let call = as_session("of-lead", &local);
        // Where its shell is: Tonarius's own folder, and on Windows a share, the
        // network through the object namespace, a device.
        let mut shells =
            vec![crate::paths::data_dir().join("of-shell").join(".claude").join("worktrees").join("w").to_string_lossy().into_owned()];
        if cfg!(windows) {
            shells.extend(
                [
                    r"\\tonarius-no-such-host\share\p\.claude\worktrees\w",
                    r"\\?\GLOBALROOT\Device\Mup\tonarius-no-such-host\share\p\.claude\worktrees\w",
                    r"\\.\UNC\tonarius-no-such-host\share\p\.claude\worktrees\w",
                    r"\\.\C:\p\.claude\worktrees\w",
                ]
                .map(String::from),
            );
        }
        for shell in shells {
            crate::background::take_up_for_test("of-lead", &shell, 1, &[], None);
            assert_eq!(agents::caller_worktree_for_test("of-lead"), None, "{shell}");
            let why = call("tonarius_session_spawn", json!({ "prompt": "Look.", "provider": "tonarius-none" }));
            assert!(why.starts_with("unknown provider tonarius-none"), "{shell}: {why}");
        }
        crate::background::remove("of-lead");
        for id in ["of-in-tonarius", "of-lead"] {
            agents::forget(id);
        }
        let _ = std::fs::remove_dir_all(&local);
    }

    /// Neither tool takes a folder on a network share, in any spelling of
    /// one, and each says to map it to a drive letter, before anything is
    /// looked at (the host named does not exist). A drive letter, a mapped
    /// share's included, still gets through.
    #[cfg(windows)]
    #[test]
    fn a_folder_on_a_network_share_is_refused_by_both_tools() {
        let get = |folder: &str| failed("ns-me", "tonarius_account_get", &json!({ "name": "ns-no-such-account", "folder": folder }));
        let spawn = |folder: &str| failed("ns-nobody", "tonarius_session_spawn", &json!({ "prompt": "Look.", "folder": folder }));
        let shares = [
            r"\\tonarius-no-such-host\share\project",
            r"\\tonarius-no-such-host\share",
            "//tonarius-no-such-host/share/project",
            r"\/tonarius-no-such-host/share\project",
            r"\\?\UNC\tonarius-no-such-host\share\project",
            r"\\?\unc\tonarius-no-such-host\share",
            r"\\.\UNC\tonarius-no-such-host\share",
            "//?/UNC/tonarius-no-such-host/share",
        ];
        for share in shares {
            for why in [get(share), spawn(share)] {
                assert!(why.starts_with("folder: a network share") && why.contains("map the share to a drive letter"), "{share}: {why}");
            }
        }
        let mapped = r"Z:\tonarius-ns-mapped\project";
        assert!(get(mapped).starts_with("no account \"ns-no-such-account\""), "a drive letter is taken");
        assert_eq!(spawn(mapped), "caller is not a registered session", "a drive letter is taken");
    }

    /// A keyed call that returned before the person had answered: its retry
    /// asks nobody again. It hears that they are being asked, and once they
    /// have answered what came of it, a no as well. So does an equal call under
    /// a key of its own.
    #[test]
    fn a_retry_of_a_call_that_left_the_person_asked_has_the_outcome() {
        let _alone = agents::stops_for_test();
        use agents::late::{run, Asking, QUICK_FOR_TEST, SPAWN};
        use agents::operator::Verdict;
        let caller = "ka-chat";
        agents::register(caller, crate::provider::Provider::Claude, "C:/p", "C:/acc/one", None, true, json!({}));
        let _calling = agents::calling(caller);
        QUICK_FOR_TEST.set(Duration::from_millis(30));
        let owner = key_owner(caller).unwrap();
        let slot = |key: &str| (owner.clone(), SPAWN.to_string(), key.to_string());
        let text = |v: &Value| v["content"][0]["text"].as_str().unwrap().to_string();
        for (n, allow) in [true, false].into_iter().enumerate() {
            let (answer, answered) = std::sync::mpsc::channel::<()>();
            let mut answered = Some(answered);
            let keys = [format!("one-{n}"), format!("two-{n}")];
            for (key, already) in keys.iter().zip([Value::Null, json!(true)]) {
                assert!(matches!(keyed(&slot(key), "print".into()), Keyed::New));
                let (this, answered) = (Call::new(), answered.take());
                let out = first_of_key(slot(key), &this, || {
                    let asking = Asking { tool: SPAWN, called: SPAWN.into(), print: format!("print {n}") };
                    let out = run(caller, asking, &this, move |ticket| {
                        answered.expect("asked once").recv().unwrap();
                        ticket.heard(if allow { Verdict::Allowed } else { Verdict::Denied });
                        ticket.act(|| if allow { Ok(json!({ "id": "made" })) } else { Err("they said no".into()) })
                    });
                    json!({ "content": content(out.unwrap()) })
                });
                let out: Value = serde_json::from_str(&text(&out)).unwrap();
                assert_eq!((&out["status"], &out["already"]), (&json!("asked"), &already));
                assert!(matches!(keyed(&slot(key), "print".into()), Keyed::Asked));
            }
            answer.send(()).unwrap();
            for key in &keys {
                let kept = (0..1000).find_map(|_| match keyed(&slot(key), "print".into()) {
                    Keyed::Done(Kept::Whole(v), _) => Some(v),
                    _ => {
                        std::thread::sleep(Duration::from_millis(5));
                        None
                    }
                });
                let kept = kept.expect("the outcome is kept");
                assert_eq!(kept["isError"] == true, !allow, "{kept}");
                assert!(text(&kept).contains(if allow { "made" } else { "they said no" }), "{kept}");
            }
        }
        key_slots().lock().unwrap().retain(|(c, _, _), _| !c.starts_with(caller));
        agents::late::forget_news_for_test(caller);
        agents::forget(caller);
    }

    /// Under a key only what the person said, or what may have been done on
    /// it, is a retry's as well: what failed for another reason is made again,
    /// whether the call had left them asked or not.
    #[test]
    fn a_failure_that_is_not_the_persons_no_frees_its_key() {
        let _alone = agents::stops_for_test();
        use agents::late::{run, Asking, Ticket, QUICK, QUICK_FOR_TEST, SPAWN};
        use agents::operator::Verdict;
        type Work = fn(&Ticket) -> Result<Value, String>;
        let caller = "kf-chat";
        agents::register(caller, crate::provider::Provider::Claude, "C:/p", "C:/acc/one", None, true, json!({}));
        let _calling = agents::calling(caller);
        let owner = key_owner(caller).unwrap();
        let denied: Work = |ticket| {
            ticket.heard(Verdict::Denied);
            Err("they said no".into())
        };
        let no_answer: Work = |ticket| {
            ticket.heard(Verdict::NoAnswer);
            Err("they did not answer".into())
        };
        let no_place: Work = |ticket| {
            ticket.heard(Verdict::Allowed);
            ticket.act(|| Err("no place free".into()))
        };
        let changed: Work = |ticket| {
            ticket.heard(Verdict::Withdrawn);
            Err("it changed".into())
        };
        let broken: Work = |ticket| {
            ticket.heard(Verdict::Allowed);
            ticket.act(|| panic!("a fault of the test's"))
        };
        let cases = [
            ("denied", denied, true),
            ("none", no_answer, true),
            ("place", no_place, false),
            ("changed", changed, false),
            ("broken", broken, true),
        ];
        for (name, work, kept) in cases {
            for late in [false, true] {
                QUICK_FOR_TEST.set(if late { Duration::from_millis(1) } else { QUICK });
                let slot = (owner.clone(), SPAWN.to_string(), format!("{name} {late}"));
                assert!(matches!(keyed(&slot, "print".into()), Keyed::New));
                let this = Call::new();
                let (go, gone) = std::sync::mpsc::channel::<()>();
                // Held until the call has let go, where it is to.
                let go = late.then_some(go);
                let out = first_of_key(slot.clone(), &this, || {
                    let asking = Asking { tool: SPAWN, called: SPAWN.into(), print: format!("{name} {late}") };
                    let out = run(caller, asking, &this, move |ticket| {
                        let _ = gone.recv();
                        work(ticket)
                    });
                    out.map_or_else(|e| failure(caller, e), |v| json!({ "content": content(v) }))
                });
                assert_eq!(out["isError"] == true, !late, "{name}: {out}");
                drop(go);
                // Until it is over, and its outcome settled.
                let now = (0..1000).find_map(|_| match keyed(&slot, "print".into()) {
                    Keyed::Asked | Keyed::Running => {
                        std::thread::sleep(Duration::from_millis(5));
                        None
                    }
                    now => Some(now),
                });
                let again = match now.expect("over") {
                    Keyed::New => false,
                    Keyed::Done(Kept::Whole(v), _) => v["isError"] == true,
                    _ => panic!("{name}, late: {late}"),
                };
                assert_eq!(again, kept, "{name}, late: {late}");
            }
        }
        QUICK_FOR_TEST.set(QUICK);
        key_slots().lock().unwrap().retain(|(c, _, _), _| !c.starts_with(caller));
        agents::late::forget_news_for_test(caller);
        agents::forget(caller);
    }

    /// An error too large to keep is not replayed as a call that succeeded.
    #[test]
    fn a_kept_error_too_large_to_keep_is_not_told_as_a_success() {
        let caller = "kl-chat";
        agents::register(caller, crate::provider::Provider::Claude, "C:/p", "C:/acc/one", None, true, json!({}));
        let _calling = agents::calling(caller);
        let args = json!({ "prompt": "go", "account": "mine", "folder": "mine", "model": "account", "requestKey": "k" });
        let slot = (key_owner(caller).unwrap(), "tonarius_session_spawn".to_string(), "k".to_string());
        assert!(matches!(keyed(&slot, fingerprint(&args)), Keyed::New));
        let long = json!({ "content": [{ "type": "text", "text": "x".repeat(KEPT_RESULT_BYTES) }], "isError": true });
        keep_result(slot.clone(), &long, None);
        let again = run_on(caller, &json!({ "name": "tonarius_session_spawn", "arguments": args }), &Call::new(), false);
        let text = again["content"][0]["text"].as_str().unwrap();
        assert_eq!(again["isError"], true);
        assert!(text.contains("the user did not allow it") && !text.contains("succeeded"), "{text}");
        key_slots().lock().unwrap().remove(&slot);
        agents::forget(caller);
    }

    /// A keyed call's result outlives its CLI started again with a new token,
    /// as the guide says only a core restart forgets keys, and not a hand-over:
    /// one kept for a helper's call is not given to the chat it became. Through
    /// `run`, as a call comes.
    #[test]
    fn a_kept_result_outlives_a_restart_and_not_a_hand_over() {
        use crate::provider::Provider;
        let (parent, caller) = ("kt-parent", "kt-helper");
        let register = |id: &str, parent: Option<&str>| {
            agents::register(id, Provider::Claude, "C:/p", "C:/acc/anthropic/one", parent, true, json!({ "background": parent.is_some() }))
        };
        register(parent, None);
        let args = json!({ "id": "kt-nobody", "requestKey": "k1" });
        let params = json!({ "name": "tonarius_session_delete", "arguments": args });
        let kept = json!({ "content": [{ "type": "text", "text": "kept" }] });
        let call = |token: &str| {
            let _presenting = agents::presenting(caller, token);
            run(caller, &params, &Call::new())
        };
        let first = register(caller, Some(parent)).unwrap();
        // What the first call made, kept under the key `run` will look for.
        let owner = {
            let _presenting = agents::presenting(caller, &first);
            key_owner(caller).expect("its token stands")
        };
        let slot = (owner, "tonarius_session_delete".to_string(), "k1".to_string());
        assert!(matches!(keyed(&slot, fingerprint(&args)), Keyed::New));
        settle_key(slot, &kept, None);
        assert_eq!(call(&first), kept, "its own retry");
        let again = register(caller, Some(parent)).unwrap();
        assert_eq!(call(&again), kept, "its CLI started again, with a new token, keeps the key");
        crate::background::idle_for_test(caller, Provider::Claude, 1, false);
        crate::background::background_promote(caller.into()).unwrap();
        assert_eq!(crate::background::background_promoted(caller.into(), None), Ok(true));
        let chats = register(caller, None).unwrap();
        assert_ne!(call(&chats), kept, "the chat it became makes its own anew");
        key_slots().lock().unwrap().retain(|(c, _, _), _| !c.starts_with(caller));
        for s in [caller, parent] {
            agents::forget(s);
        }
    }

    #[test]
    fn kept_calls_are_bounded_per_caller_and_in_size() {
        // A caller's own count: its oldest finished call makes way.
        for i in 0..=KEYS_PER_CALLER {
            assert!(matches!(keyed(&slot("kb-one", &format!("k{i}")), "p".into()), Keyed::New));
            settle_key(slot("kb-one", &format!("k{i}")), &json!({ "ok": true }), None);
        }
        let held = |caller: &str| key_slots().lock().unwrap().keys().filter(|(c, _, _)| c == caller).count();
        assert_eq!(held("kb-one"), KEYS_PER_CALLER);
        assert!(matches!(keyed(&slot("kb-one", "k0"), "p".into()), Keyed::New), "the oldest went");
        // All still under way: no room, and nothing of another's is touched.
        for i in 0..KEYS_PER_CALLER {
            assert!(matches!(keyed(&slot("kb-busy", &format!("k{i}")), "p".into()), Keyed::New));
        }
        assert!(matches!(keyed(&slot("kb-busy", "one-more"), "p".into()), Keyed::Full));
        // A result too large to keep whole: what it made is kept, and a retry
        // gets that, never a second making.
        let made = json!({ "id": "big-helper", "large": "x".repeat(20_000) });
        let big = json!({ "content": [{ "type": "text", "text": made.to_string() }] });
        assert!(matches!(keyed(&slot("kb-big", "k"), "p".into()), Keyed::New));
        settle_key(slot("kb-big", "k"), &big, None);
        assert_eq!(held("kb-big"), 1);
        assert!(matches!(keyed(&slot("kb-big", "k"), "p".into()), Keyed::Done(Kept::Outcome(Some(ref id)), _) if id == "big-helper"));
        // One that names nothing it made: kept as made all the same.
        assert!(matches!(keyed(&slot("kb-big", "k2"), "p".into()), Keyed::New));
        settle_key(slot("kb-big", "k2"), &json!({ "text": "x".repeat(KEPT_RESULT_BYTES) }), None);
        assert!(matches!(keyed(&slot("kb-big", "k2"), "p".into()), Keyed::Done(Kept::Outcome(None), _)));
        // The arguments are kept as a digest, the same size whatever they are.
        assert_eq!(fingerprint(&json!({ "text": "y".repeat(100_000) })).len(), 64);
        assert_eq!(fingerprint(&json!({ "a": 1, "b": 2 })), fingerprint(&json!({ "b": 2, "a": 1 })));
        key_slots().lock().unwrap().retain(|(c, _, _), _| !c.starts_with("kb-"));
    }

    /// What waits has arrived, and a caller that takes it for a failure sends it twice.
    #[test]
    fn a_send_that_waits_says_it_has_arrived() {
        for waits in ["held", "waitsForPlace", "queued", "taken"] {
            let mut v = json!({ "started": false, waits: true });
            say_it_arrived(&mut v);
            let note = v["note"].as_str().unwrap();
            assert!(note.starts_with("It has arrived") && note.ends_with("Do not send it again"), "{waits}: {note}");
        }
        let mut begun = json!({ "started": true });
        say_it_arrived(&mut begun);
        assert_eq!(begun, json!({ "started": true }));
    }
}

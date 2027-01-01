//! A tool call's arguments held to the tool's own schema before it runs.

use super::tools::{tools, tools_as};
use serde_json::Value;

/// What a caller that asks Tonarius for a worktree is to do instead.
fn worktree_instead(key: &str) -> Option<&'static str> {
    match key {
        "worktree" => {
            Some("for isolation create one yourself with `git worktree add`, pass it as `folder`, and remove it when you are done")
        }
        "dropWorktree" => Some("one you made for a helper is yours to remove, with `git worktree remove`, once its work is merged or kept"),
        _ => None,
    }
}

/// What a caller means that gives a tool an argument by the name it has elsewhere:
/// what to write instead. Never taken for it, as the caller would then not learn
/// the name, nor hear of the one it is not (`args_named_elsewhere_are_real`).
fn named_here(tool: &str, key: &str) -> Option<&'static str> {
    Some(match (tool, key) {
        ("tonarius_session_send" | "tonarius_notification_send", "prompt" | "message") => "use `text`",
        ("tonarius_session_spawn", "task" | "message" | "text") => "use `prompt`",
        ("tonarius_session_spawn", "cwd" | "path") => "use `folder`",
        ("tonarius_session_spawn", "settings") => "give model, effort, permissionMode and the rest each by its own name",
        ("tonarius_session_spawn", "mode") => "use `permissionMode` for Claude Code, `approval` and `sandbox` for Codex",
        ("tonarius_account_get", "account" | "id") => "use `name`",
        ("tonarius_session_get", "diagnostics") => "use `include`: [\"diagnostics\"]",
        ("tonarius_session_get", "settings") => "use `include`: [\"settings\"]",
        ("tonarius_session_get", "paths") => "use `include`: [\"paths\"]",
        ("tonarius_session_get", "places") => "use `include`: [\"places\"]",
        ("tonarius_session_answer", "answer" | "text" | "message") => "use `answers`, a list with one string for each question",
        ("tonarius_session_list", "id") => "use `ids`, a list",
        ("tonarius_message_list", "limit") => "use `last`",
        ("tonarius_library_get" | "tonarius_library_propose", "id" | "name") => "use `key`",
        (
            "tonarius_session_get"
            | "tonarius_session_send"
            | "tonarius_session_answer"
            | "tonarius_session_wait"
            | "tonarius_session_stop"
            | "tonarius_session_delete"
            | "tonarius_message_list"
            | "tonarius_report_get",
            "session" | "sessionId",
        ) => "use `id`",
        _ => return None,
    })
}

/// What `key` of `tool` is, for a refusal that it is missing: what to write.
fn to_write(tool: &str, key: &str) -> Option<&'static str> {
    Some(match (tool, key) {
        ("tonarius_session_spawn", "account") => {
            "account: whose account it uses, a name from tonarius_account_list, a list of them, or \"mine\" for your own"
        }
        ("tonarius_session_spawn", "folder") => {
            "folder: where it works, an absolute path, or \"mine\" for the folder or worktree you work in"
        }
        ("tonarius_session_spawn", "model") => {
            "model: an id from tonarius_account_get or an alias, or \"account\" for what the account and project set"
        }
        ("tonarius_session_list", "scope") => {
            "scope: \"mine\" for the helpers you started and theirs, or \"all\" for every session, the \
             user's chats too"
        }
        _ => return None,
    })
}

/// The mode of a spawn that names no part of it, said with what else is missing
/// so that a caller hears it at once. One that names a part is held to its
/// provider's in agents/spawn/named.rs.
const MODE: &str = "its mode: permissionMode for Claude Code, approval and sandbox for Codex, each a value or \"account\" for what the \
                    account and project set";

/// Arguments that do not fit: what the caller is `told`, which may quote what it
/// gave, and what is `logged`, which names the arguments alone: words of a
/// prompt may stand where another value belongs, or as a key.
#[derive(Debug)]
pub(super) struct Misfit {
    pub told: String,
    pub logged: String,
}

impl From<String> for Misfit {
    fn from(said: String) -> Misfit {
        Misfit { logged: said.clone(), told: said }
    }
}

/// A call's arguments held to its tool's schema (`tools`) before anything runs:
/// an object, of keys the tool has, each of the type it says (an `integer` a
/// whole number from 0, an `enum` one of its values), the `required` ones
/// there and not empty. A key it does not know is refused rather than passed
/// over, naming those it does: `read_only` for `readOnly` would otherwise
/// spawn a helper that writes, and `interrupt: "true"` would be no interrupt.
/// A null is a key left out. Not for an unknown tool, which `run` refuses by
/// name. The check is the whole schema's, whoever calls; what an error names
/// is what the caller is offered (`persons`: a person's chat; else a lead, whose
/// schemas have no `scope`), and an argument it is not offered is to be left
/// out, whatever it holds.
pub(super) fn arguments_fit(name: &str, a: &Value, persons: bool) -> Result<(), Misfit> {
    let schema_of = |list: Value| list.as_array().and_then(|t| t.iter().find(|t| t["name"] == name)).map(|t| t["inputSchema"].clone());
    let Some(schema) = schema_of(tools()) else {
        return Ok(());
    };
    // A tool it is not offered at all is refused by the dispatch, after this.
    let own = schema_of(tools_as(persons)).unwrap_or_else(|| schema.clone());
    let empty = serde_json::Map::new();
    let props = schema["properties"].as_object().unwrap_or(&empty);
    let offered = own["properties"].as_object().unwrap_or(&empty);
    let given = match a {
        Value::Null => &empty,
        Value::Object(o) => o,
        _ => return Err(format!("{name} takes its arguments as an object").into()),
    };
    let known: Vec<&str> = offered.keys().map(String::as_str).collect();
    for (key, v) in given.iter().filter(|(_, v)| !v.is_null()) {
        let Some(spec) = props.get(key) else {
            if let Some(instead) = worktree_instead(key) {
                return Err(format!("{name} has no argument `{key}`: Tonarius does not create or remove worktrees; {instead}").into());
            }
            if let Some(instead) = named_here(name, key) {
                return Err(Misfit {
                    told: format!("{name} has no argument `{key}`: {instead}"),
                    logged: format!("an argument it does not have: {instead}"),
                });
            }
            // `read_only`, `ReadOnly`, `read-only`: the one meant, by its spelling.
            let loose = |k: &str| k.replace(['_', '-'], "").to_lowercase();
            let meant = known.iter().find(|k| loose(k) == loose(key)).map(|k| format!(" (did you mean `{k}`?)")).unwrap_or_default();
            let takes = if known.is_empty() { "no arguments".to_string() } else { known.join(", ") };
            return Err(Misfit {
                told: format!("{name} has no argument `{key}`{meant}; it takes: {takes}"),
                logged: format!("an argument it does not have{meant}"),
            });
        };
        // Said by the schema it is offered: a lead hears no topic or value it lacks.
        fits(key, spec, v).map_err(|e| match offered.get(key) {
            Some(own) => fits(key, own, v).err().unwrap_or(e),
            None => format!("`{key}` is for a person's chats: leave it out").into(),
        })?;
    }
    // Empty is not named, nor is a list of nobody, nor a blank where the refusal
    // can say what to write; any other blank is the tool's to refuse in its words.
    let present = |k: &str| match given.get(k) {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) if to_write(name, k).is_some() => !s.trim().is_empty(),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(_) => true,
    };
    // By the schema it is offered: a lead's list takes no scope.
    let missing: Vec<&str> =
        own["required"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|key| !present(key)).collect();
    if !missing.is_empty() {
        let mut write: Vec<&str> = missing.iter().filter_map(|key| to_write(name, key)).collect();
        if name == "tonarius_session_spawn" && !["permissionMode", "approval", "sandbox", "readOnly"].iter().any(|k| present(k)) {
            write.push(MODE);
        }
        let is = if missing.len() == 1 { "is" } else { "are" };
        let mut said = format!("{} {is} required", missing.join(", "));
        if !write.is_empty() {
            said.push_str(&format!(". Write {}", write.join("; ")));
        }
        if name == "tonarius_session_spawn" {
            said.push_str(". Nothing was started");
        }
        return Err(said.into());
    }
    // `tonarius_session_wait` and `tonarius_session_delete` name theirs by one or the other.
    if props.contains_key("id") && props.contains_key("ids") && !present("id") && given.get("ids").is_none_or(Value::is_null) {
        return Err("id or ids is required".to_string().into());
    }
    if name == "tonarius_session_wait" && present("ids") && !present("id") && !present("mode") {
        let said = "mode is required with ids. Write mode: \"any\" to return at the first of them, or \
                    \"all\" to return once every one is done";
        return Err(said.to_string().into());
    }
    Ok(())
}

/// Whether `v` is what `spec` (a property of a tool's schema) says `key` takes.
fn fits(key: &str, spec: &Value, v: &Value) -> Result<(), Misfit> {
    if let Some(any) = spec["anyOf"].as_array() {
        if any.iter().any(|one| fits(key, one, v).is_ok()) {
            return Ok(());
        }
        return Err(format!("`{key}` takes {}", any.iter().map(kind_of).collect::<Vec<_>>().join(" or ")).into());
    }
    let ok = match spec["type"].as_str() {
        Some("string") => v.is_string(),
        Some("boolean") => v.is_boolean(),
        Some("integer") => v.is_u64(),
        Some("object") => v.is_object(),
        Some("array") => v.as_array().is_some_and(|items| items.iter().all(|x| fits(key, &spec["items"], x).is_ok())),
        _ => true,
    };
    if !ok {
        return Err(format!("`{key}` takes {}", kind_of(spec)).into());
    }
    if let (Some(allowed), Some(given)) = (spec["enum"].as_array(), v.as_str()) {
        if !allowed.iter().any(|x| x == given) {
            let names: Vec<&str> = allowed.iter().filter_map(Value::as_str).collect();
            return Err(Misfit {
                told: format!("unknown {key} {given:?}; use {}", names.join(", ")),
                logged: format!("`{key}` is none of the values it takes"),
            });
        }
    }
    Ok(())
}

/// What a schema's type is, as an error says it.
fn kind_of(spec: &Value) -> String {
    match spec["type"].as_str() {
        Some("string") => "a string".into(),
        Some("boolean") => "true or false".into(),
        Some("integer") => "a whole number, 0 or more".into(),
        Some("object") => "an object".into(),
        Some("array") if spec["items"]["type"] == "string" => match spec["items"]["enum"].as_array() {
            Some(allowed) => {
                format!("a list of these values ({})", allowed.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            }
            None => "a list of strings".into(),
        },
        Some("array") => "a list".into(),
        _ => "a value".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hint is for a key its tool does not have, and names one that it has.
    #[test]
    fn args_named_elsewhere_are_real() {
        let list = tools();
        let schemas = || list.as_array().unwrap().iter().map(|t| (t["name"].as_str().unwrap(), &t["inputSchema"]["properties"]));
        let mut keys: Vec<&str> = schemas().flat_map(|(_, props)| props.as_object().unwrap().keys().map(String::as_str)).collect();
        keys.extend(["message", "task", "cwd", "path", "settings", "diagnostics", "paths", "places", "answer", "session", "sessionId"]);
        let mut hints = 0;
        for (tool, props) in schemas() {
            for key in &keys {
                let Some(hint) = named_here(tool, key) else { continue };
                hints += 1;
                assert!(props.get(*key).is_none(), "{tool} has {key} itself");
                let named = hint.split('`').nth(1).unwrap_or("model");
                assert!(props.get(named).is_some(), "{tool} has no {named}: {hint}");
            }
        }
        assert!(hints > 20, "{hints}");
    }
}

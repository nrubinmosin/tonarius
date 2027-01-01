//! What a spawn's answer says its helper runs on: every setting that decides on
//! whose account, where and with what rights, whether the spawn named it or left
//! it to the account. It is what Tonarius starts the helper with: read off the `Spec`
//! it starts from, and off the CLI's files for what no flag goes for, before the
//! CLI is up. What Tonarius cannot tell from them is said to be unknown; what the CLI
//! made of it is in `tonarius_session_get`'s diagnostics.

use crate::agents::spawn::background::{asked, model_id};
use crate::agents::spawn::SpawnParams;
use crate::background::Spec;
use crate::codex::defaults::{network_of, HelperDefaults, Mode};
use crate::provider::Provider;
use serde::Serialize;
use serde_json::Value;

/// Of a setting no config names: the CLI's own to pick.
const CLI_DEFAULT: &str = "the CLI's default";
/// Of an agent a Claude Code helper runs as: its file is Claude Code's to read.
pub(super) const AGENT_MAY: &str = "its definition may set another model, effort or mode";

/// A setting a spawn left to its CLI's files, as far as Tonarius can tell.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Left {
    /// No file sets it.
    Unset,
    Set(String),
    /// A file may, and why Tonarius cannot say what.
    Unknown(&'static str),
}

impl Left {
    /// A file that will not read, or what it says is nothing Tonarius knows.
    pub(crate) const UNREAD: &'static str = "unknown: Tonarius could not read it in the CLI's settings";

    /// A model as a file names it. Text that is no model's name does not come back
    /// whole: a project's file is any folder's.
    pub(crate) fn model(m: String) -> Left {
        if model_id(&m) {
            Left::Set(m)
        } else {
            Left::Unknown(Left::UNREAD)
        }
    }

    /// In words, None where no file sets it.
    pub(crate) fn known(self) -> Option<String> {
        match self {
            Left::Unset => None,
            Left::Set(v) => Some(v),
            Left::Unknown(why) => Some(why.into()),
        }
    }
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    pub provider: &'static str,
    pub account: String,
    pub folder: String,
    pub model: String,
    pub effort: String,
    /// Claude Code's mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    /// The agent it runs as, with what that leaves open (`AGENT_MAY`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Codex's mode, in its three parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approvals_reviewer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<String>,
    /// True, or in words where it hangs on what Tonarius cannot tell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network_enabled: Option<Value>,
    /// Codex's permission profile, where its config has one in the sandbox's place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_permissions: Option<String>,
    /// Where the parts of the mode the spawn did not name came from: `cli` (the
    /// account's and the project's settings), `tonarius` (they set none) or `closed`
    /// (Tonarius could not read them and passes its narrowest). None where it named all, no
    /// file names the rest, or the rest is unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode_from: Option<&'static str>,
    /// When Tonarius deletes the helper, in words.
    pub auto_delete: String,
}

impl Taken {
    pub(super) fn of(params: &SpawnParams, spec: &Spec, auto_delete: bool) -> Taken {
        let own = |v: Left| v.known().unwrap_or_else(|| CLI_DEFAULT.into());
        let mut taken = Taken {
            provider: spec.provider.as_str(),
            account: params.account_name().unwrap_or_default().to_owned(),
            folder: spec.folder.clone(),
            read_only: spec.read_only,
            agent: spec.agent.as_ref().map(|agent| format!("{agent}: {AGENT_MAY}")),
            auto_delete: match auto_delete {
                true => format!("{} min after its answer reached you", crate::agents::teardown::AUTO_DELETE_IDLE_MS / 60_000),
                false => "off: it stays until you delete it".into(),
            },
            ..Default::default()
        };
        let (model, effort) = match spec.provider {
            Provider::Claude => {
                let left = crate::claude::defaults::left_to_files(&spec.account_path, &spec.folder, spec.model.as_deref());
                taken.permission_mode = Some(match (spec.own_mode, left.mode) {
                    (false, _) => spec.mode.clone(),
                    (true, Left::Set(mode)) => mode,
                    (true, _) => Left::UNREAD.into(),
                });
                if asked(&params.permission_mode).is_none() {
                    taken.mode_from = Some(if spec.own_mode { "cli" } else { "tonarius" });
                }
                (left.model, left.effort)
            }
            Provider::Codex => {
                let d = crate::codex::defaults::helper_defaults(&spec.account_path, &spec.folder);
                taken.codex_mode(params, spec, &d);
                // Tonarius passes the config's, but for one it could not read.
                let effort = if matches!(d.effort, Left::Unknown(_)) { d.effort } else { Left::Unset };
                (d.model, effort)
            }
        };
        taken.model = own(spec.model.clone().map_or(model, Left::Set));
        taken.effort = own(Some(spec.effort.clone()).filter(|e| !e.is_empty()).map_or(effort, Left::Set));
        taken
    }

    /// Codex's: what the spec passes, and for a part it does not, what the config
    /// says. What `d` shows is Tonarius's own mode where the config sets none
    /// (`Mode::Unset`), which counts only for a spawn that named no part: then the
    /// spec passes it.
    fn codex_mode(&mut self, params: &SpawnParams, spec: &Spec, d: &HelperDefaults) {
        let shown = crate::codex::defaults::mode_settings(spec.approval.as_deref(), spec.reviewer.as_deref(), &spec.mode);
        let passed = |key: &str| shown[key].as_str().map(str::to_owned);
        let set = |key: &str| d.shown[key].as_str().filter(|_| d.mode == Mode::Own);
        // None: no file names it.
        let part = |key: &str| match d.mode {
            _ if passed(key).is_some() => passed(key),
            Mode::Closed => Some(Left::UNREAD.to_owned()),
            _ => set(key).map(str::to_owned),
        };
        let or_default = |v: Option<String>| Some(v.unwrap_or_else(|| CLI_DEFAULT.to_owned()));
        self.approval = or_default(part("approval"));
        self.approvals_reviewer = or_default(part("approvalsReviewer"));
        let sandbox = part("sandbox");
        self.default_permissions = set("defaultPermissions").filter(|_| sandbox.is_none()).map(str::to_owned);
        if self.default_permissions.is_none() {
            self.network_enabled = match shown["networkEnabled"] == true {
                true => Some(true.into()),
                false => network_of(&d.network, sandbox.as_deref()),
            };
            self.sandbox = or_default(sandbox);
        }
        let named = [&params.approval, &params.approvals_reviewer, &params.sandbox].map(|v| asked(v).is_some());
        let of_config = |key: &str| passed(key).is_none() && set(key).is_some();
        self.mode_from = match named {
            [true, true, true] => None,
            [false, false, false] => Some(d.mode.source()),
            // Tonarius passes its narrowest for these two alone.
            _ if d.mode == Mode::Closed => {
                let narrowed = (!named[0] && passed("approval").is_some()) || (!named[2] && passed("sandbox").is_some());
                narrowed.then_some("closed")
            }
            _ if ["approval", "approvalsReviewer", "sandbox"].into_iter().any(of_config) || self.default_permissions.is_some() => {
                Some("cli")
            }
            _ => None,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::spawn::background::background_spec;
    use serde_json::json;

    fn taken(provider: Provider, account: &str, asked: Value) -> Value {
        let mut all = json!({ "prompt": "go", "account": "first" });
        all.as_object_mut().unwrap().extend(asked.as_object().unwrap().clone());
        let params: SpawnParams = serde_json::from_value(all).unwrap();
        let spec = background_spec(&params, provider, account, "").unwrap();
        json!(Taken::of(&params, &spec, params.auto_delete.unwrap_or(true)))
    }

    /// Whatever part of a Codex mode a spawn leaves out is in the answer, with
    /// where it came from: never silent, and never Tonarius's word for the CLI's.
    #[test]
    fn a_part_of_a_codex_mode_left_out_is_said() {
        crate::codex::config::use_empty_machine_layers_for_test();
        let dir = tempfile::tempdir().unwrap();
        let account = dir.path().to_str().unwrap();
        let never = json!({ "approval": "never" });
        let two = json!({ "approval": "never", "sandbox": "read-only" });
        let whole = json!({ "approval": "never", "approvalsReviewer": "user", "sandbox": "read-only", "networkEnabled": true });
        for (config, asked, [approval, reviewer, sandbox], from) in [
            ("", json!({}), ["on-request", "user", "workspace-write"], json!("tonarius")),
            ("", never.clone(), ["never", CLI_DEFAULT, CLI_DEFAULT], Value::Null),
            ("", two.clone(), ["never", CLI_DEFAULT, "read-only"], Value::Null),
            ("sandbox_mode = \"workspace-write\"\n", two.clone(), ["never", CLI_DEFAULT, "read-only"], Value::Null),
            ("approvals_reviewer = \"auto_review\"\n", two.clone(), ["never", "auto_review", "read-only"], json!("cli")),
            ("sandbox_mode = \"danger-full-access\"\n", never.clone(), ["never", CLI_DEFAULT, "danger-full-access"], json!("cli")),
            ("sandbox_mode = \"read-only\"\n", json!({}), [CLI_DEFAULT, CLI_DEFAULT, "read-only"], json!("cli")),
            ("approval_policy = \"sometimes\"\n", never.clone(), ["never", Left::UNREAD, "read-only"], json!("closed")),
            ("approval_policy = \"sometimes\"\n", two.clone(), ["never", Left::UNREAD, "read-only"], Value::Null),
            ("sandbox_mode = \"workspace-write\"\n", whole, ["never", "user", "read-only"], Value::Null),
        ] {
            std::fs::write(dir.path().join("config.toml"), config).unwrap();
            let said = taken(Provider::Codex, account, asked.clone());
            assert_eq!(
                (&said["approval"], &said["approvalsReviewer"], &said["sandbox"]),
                (&json!(approval), &json!(reviewer), &json!(sandbox))
            );
            assert_eq!(said["modeFrom"], from, "{config:?} {asked}: {said}");
            assert_eq!(said["networkEnabled"], asked["networkEnabled"]);
            assert!(said.get("permissionMode").is_none(), "{said}");
        }
        std::fs::write(dir.path().join("config.toml"), "default_permissions = \":workspace\"\nmodel = \"gpt-own\"\n").unwrap();
        let said = taken(Provider::Codex, account, never);
        assert_eq!(
            (&said["defaultPermissions"], &said["sandbox"], &said["model"]),
            (&json!(":workspace"), &Value::Null, &json!("gpt-own"))
        );
    }

    #[test]
    fn a_claude_helpers_mode_model_and_end_are_said() {
        if crate::claude::defaults::managed_mode_for_test() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let account = dir.path().to_str().unwrap();
        let said = taken(Provider::Claude, account, json!({}));
        assert_eq!((&said["permissionMode"], &said["modeFrom"]), (&json!("auto"), &json!("tonarius")));
        assert_eq!((&said["model"], &said["effort"]), (&json!(CLI_DEFAULT), &json!(CLI_DEFAULT)));
        assert_eq!(said["autoDelete"], "30 min after its answer reached you");
        assert!(said.get("sandbox").is_none() && said.get("readOnly").is_none(), "{said}");
        let settings = r#"{ "model": "opus", "permissions": { "defaultMode": "bypassPermissions" } }"#;
        std::fs::write(dir.path().join("settings.json"), settings).unwrap();
        let said = taken(Provider::Claude, account, json!({}));
        assert_eq!(
            (&said["permissionMode"], &said["modeFrom"], &said["model"]),
            (&json!("bypassPermissions"), &json!("cli"), &json!("opus"))
        );
        let named = json!({ "permissionMode": "plan", "model": "sonnet", "effort": "low", "readOnly": true, "autoDelete": false });
        let said = taken(Provider::Claude, account, named);
        assert_eq!((&said["permissionMode"], &said["modeFrom"]), (&json!("plan"), &Value::Null));
        assert_eq!((&said["model"], &said["effort"], &said["readOnly"]), (&json!("sonnet"), &json!("low"), &json!(true)));
        assert!(said["autoDelete"].as_str().unwrap().starts_with("off"), "{said}");
        std::fs::write(dir.path().join("settings.json"), "{ broken").unwrap();
        let said = taken(Provider::Claude, account, json!({}));
        for key in ["permissionMode", "model", "effort"] {
            assert_eq!(said[key], Left::UNREAD, "no setting names it, for all Tonarius knows: {said}");
        }
        assert_eq!(taken(Provider::Claude, account, json!({ "model": "opus" }))["effort"], Left::UNREAD, "a level for opus, too");
    }

    /// A layer above that Tonarius cannot read, or whose mode it does not know, leaves
    /// open what a lower one says: that one's value is not the answer.
    #[test]
    fn a_lower_layers_value_is_not_said_under_one_tonarius_cannot_read() {
        if crate::claude::defaults::managed_mode_for_test() {
            return;
        }
        crate::codex::config::use_empty_machine_layers_for_test();
        let (account, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let dot = project.path().join(".claude");
        std::fs::create_dir_all(&dot).unwrap();
        let said = |provider: Provider, asked: Value| {
            let mut asked = asked;
            asked["prompt"] = "go".into();
            let params: SpawnParams = serde_json::from_value(asked).unwrap();
            let spec = background_spec(&params, provider, account.path().to_str().unwrap(), project.path().to_str().unwrap()).unwrap();
            json!(Taken::of(&params, &spec, true))
        };
        let settings = r#"{ "model": "opus", "permissions": { "defaultMode": "acceptEdits" } }"#;
        std::fs::write(account.path().join("settings.json"), settings).unwrap();
        for (theirs, model) in [
            (r#"{ "permissions": { "defaultMode": "yolo" } }"#, "opus"),
            (r#"{ "permissions": { "defaultMode": 7 } }"#, "opus"),
            ("{ broken", Left::UNREAD),
        ] {
            std::fs::write(dot.join("settings.json"), theirs).unwrap();
            let said = said(Provider::Claude, json!({}));
            assert_eq!((&said["permissionMode"], &said["model"]), (&json!(Left::UNREAD), &json!(model)), "{theirs}: {said}");
        }
        std::fs::write(account.path().join("config.toml"), "model = \"gpt-own\"\nmodel_reasoning_effort = \"high\"\n").unwrap();
        let named = json!({ "approval": "never", "sandbox": "workspace-write" });
        let plain = said(Provider::Codex, named.clone());
        assert_eq!((&plain["model"], &plain["effort"]), (&json!("gpt-own"), &json!("high")));
        std::fs::create_dir_all(project.path().join(".codex")).unwrap();
        std::fs::write(project.path().join(".codex/config.toml"), "model = [broken\n").unwrap();
        let under = said(Provider::Codex, named);
        for key in ["model", "effort", "approvalsReviewer", "networkEnabled"] {
            assert_eq!(under[key], Left::UNREAD, "{key}: {under}");
        }
        assert_eq!((&under["approval"], &under["sandbox"]), (&json!("never"), &json!("workspace-write")), "what Tonarius passes");
    }

    /// Claude Code keeps an effort by model, under an alias too: said where it is
    /// that very model's, unknown where only the CLI can tell.
    #[test]
    fn an_effort_kept_by_model_is_said_or_unknown() {
        if crate::claude::defaults::managed_mode_for_test() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let effort = |settings: Value, asked: Value| {
            std::fs::write(dir.path().join("settings.json"), settings.to_string()).unwrap();
            taken(Provider::Claude, dir.path().to_str().unwrap(), asked)["effort"].as_str().unwrap().to_owned()
        };
        let by = |model: &str| json!({ "modelSettings": { (model): { "effortLevel": "high" } } });
        let opus = json!({ "model": "opus" });
        assert_eq!(effort(by("opus"), opus.clone()), "high");
        assert_eq!(effort(json!({ "model": "opus", "modelSettings": by("opus")["modelSettings"] }), json!({})), "high");
        assert_eq!(effort(by("claude-opus-5-5"), json!({ "model": "claude-opus-5-5" })), "high");
        assert_eq!(effort(by("sonnet"), opus.clone()), CLI_DEFAULT, "another model's");
        for (settings, asked) in [
            (by("claude-opus-5-5"), opus.clone()),
            (by("opus"), json!({ "model": "claude-opus-5-5" })),
            (by("sonnet"), json!({})),
            (json!({ "effortLevel": "low" }), opus),
        ] {
            assert!(effort(settings.clone(), asked.clone()).starts_with("unknown: it goes by the model"), "{settings} {asked}");
        }
        // A level no setting names but the account's list has of a model by its id.
        let catalog = dir.path().join("cache").join("model-catalog");
        std::fs::create_dir_all(&catalog).unwrap();
        let list = include_str!("../../claude/testdata/model-catalog-2.1.322.json");
        std::fs::write(catalog.join("org-user-cc.json"), list).unwrap();
        assert_eq!(effort(json!({}), json!({ "model": "claude-opus-5-5" })), "medium");
        for alias in ["opus", "haiku"] {
            assert!(effort(json!({}), json!({ "model": alias })).starts_with("unknown: it goes by the model"), "{alias}");
        }
        assert_eq!(effort(json!({}), json!({})), CLI_DEFAULT, "nor is a model named");
    }

    /// The network a config opens in `workspace-write` holds whoever picks that
    /// sandbox, and an agent's own definition may say otherwise than all of this.
    #[test]
    fn a_configs_network_and_an_agents_own_word_are_said() {
        crate::codex::config::use_empty_machine_layers_for_test();
        let dir = tempfile::tempdir().unwrap();
        let account = dir.path().to_str().unwrap();
        std::fs::write(dir.path().join("config.toml"), "[sandbox_workspace_write]\nnetwork_access = true\n").unwrap();
        let network = |asked: Value| taken(Provider::Codex, account, asked)["networkEnabled"].clone();
        assert_eq!(network(json!({ "approval": "never", "sandbox": "workspace-write" })), true);
        assert_eq!(network(json!({})), true, "Tonarius's own mode is that sandbox");
        assert_eq!(network(json!({ "approval": "never", "sandbox": "read-only" })), Value::Null);
        assert!(network(json!({ "approval": "never" })).as_str().unwrap().contains("if that is what the CLI picks"));
        let d = crate::codex::defaults::helper_defaults(account, "").shown;
        assert_eq!((&d["sandbox"], &d["networkEnabled"]), (&json!("workspace-write"), &json!(true)), "tonarius_account_get says it too");
        let said = taken(Provider::Claude, "", json!({ "permissionMode": "plan", "agent": "checker" }));
        assert_eq!(said["agent"], format!("checker: {AGENT_MAY}"));
    }
}

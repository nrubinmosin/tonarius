//! What a `tonarius_session_spawn` has to name: whose account pays, where the helper
//! works, on which model and with what rights. An agent's call leaves none of
//! them out (mcp/args.rs), and asks for a default in so many words:
//! `MINE` for the account and the folder, `BY_ACCOUNT` for the model and the mode.
//! Here the words become what `SpawnParams` has for them, nothing named, which is
//! what a spawn of Tonarius's own code leaves out and what a record on disk keeps.

use crate::accounts::AccountInfo;
use crate::agents::registry::{reg, stands, Known, TOKEN_GONE};
use crate::agents::spawn::account::{allowed_account_dirs, list_provider, no_account};
use crate::agents::spawn::background::{asked, CLAUDE_MODES};
use crate::agents::spawn::{AccountAsk, SpawnParams};
use crate::provider::Provider;

/// "As my own chat": the caller's own account, its worktree or folder.
pub(crate) const MINE: &str = "mine";
/// "As the account and the project set it": the CLI's config, and Tonarius's own
/// mode for helpers where that sets none.
pub(crate) const BY_ACCOUNT: &str = "account";

/// Why `named` refused.
#[derive(Debug)]
pub enum Unnamed {
    /// What the call says: its caller's to put right.
    Mistake(String),
    /// What stands in its way whatever it says: settings unread, the caller's own
    /// account closed to agents or blocked, its token ended.
    Hindered(String),
}

impl From<String> for Unnamed {
    fn from(why: String) -> Unnamed {
        Unnamed::Hindered(why)
    }
}

impl Unnamed {
    pub(super) fn said(self) -> String {
        match self {
            Unnamed::Mistake(why) | Unnamed::Hindered(why) => why,
        }
    }
}

/// A call's params with its words taken for what they stand for, and its
/// provider settled. Refused, with what to write, where the account is not one
/// alone or the mode is not named: which settings make up a mode goes by the
/// provider, so no schema can say it. Nothing has started by then.
pub fn named(caller: &str, mut params: SpawnParams) -> Result<SpawnParams, Unnamed> {
    use Unnamed::Mistake;
    crate::starts::settings_known()?;
    let me = {
        let r = reg().lock().unwrap_or_else(|e| e.into_inner());
        let me = r.known.get(caller).cloned().ok_or_else(|| "caller is not a registered session".to_string())?;
        if !stands(&r, caller) {
            return Err(TOKEN_GONE.to_string().into());
        }
        me
    };
    let provider = match params.provider.as_deref() {
        None => None,
        Some("claude") => Some(Provider::Claude),
        Some("codex") => Some(Provider::Codex),
        Some(other) => return Err(Mistake(format!("unknown provider {other}; use claude or codex"))),
    };
    let allowed = allowed_account_dirs()?;
    let provider = match &params.account {
        Some(AccountAsk::One(name)) if name.trim() == MINE => {
            // Its own by that very name has one meaning, wherever that one is now.
            if let Some(real) = allowed.iter().find(|a| a.name == MINE && me.account != MINE) {
                return Err(Mistake(format!(
                    "account \"{MINE}\" could be your own, {own:?}, or the {} account really named {MINE}: write {own:?} for yours, \
                     or [\"{MINE}\"] for the other (a list has names alone). Nothing was started",
                    real.provider.as_str(),
                    own = me.account,
                )));
            }
            params.account = None;
            own_account(&me, provider, &allowed)?.provider
        }
        Some(AccountAsk::One(name)) if !allowed.iter().any(|a| a.name == *name && provider.is_none_or(|p| a.provider == p)) => {
            return Err(Mistake(no_account(provider, name)));
        }
        Some(AccountAsk::One(name)) => one_provider(std::slice::from_ref(name), provider, &allowed, me.provider).map_err(Mistake)?,
        Some(AccountAsk::List(names)) => {
            // Passed over as a name nobody has, the word would hand the helper to
            // the next account of the list.
            let real = allowed.iter().any(|a| a.name == MINE && provider.is_none_or(|p| a.provider == p));
            if !real && names.iter().any(|n| n.trim() == MINE) {
                return Err(Mistake(format!(
                    "a list of accounts has names alone, and none agents may use is named \"{MINE}\": write {:?} there for your own, or \
                     account \"{MINE}\" with no list. Nothing was started",
                    me.account
                )));
            }
            one_provider(names, provider, &allowed, me.provider).map_err(Mistake)?
        }
        None => return Err(Mistake("account is required".into())),
    };
    mode_named(&params, provider).map_err(Mistake)?;
    params.provider = Some(provider.as_str().into());
    if asked(&params.folder) == Some(MINE) {
        params.folder = None;
    }
    for word in [
        &mut params.model,
        &mut params.effort,
        &mut params.permission_mode,
        &mut params.approval,
        &mut params.approvals_reviewer,
        &mut params.sandbox,
    ] {
        if asked(word) == Some(BY_ACCOUNT) {
            *word = None;
        }
    }
    Ok(params)
}

/// Whether `s` is a word a mode's setting takes, for the log: anything else in its
/// place is the caller's text.
pub(crate) fn mode_word(s: &str) -> bool {
    let of_codex = ["on-request", "never", "user", "auto_review", "read-only", "workspace-write", "danger-full-access"];
    s == BY_ACCOUNT || CLAUDE_MODES.contains(&s) || of_codex.contains(&s)
}

/// By its folder too, the one on the disk however it is spelled: with the accounts
/// kept elsewhere since the caller started, one of its name there is another.
fn is_own(me: &Known, a: &AccountInfo) -> bool {
    a.provider == me.provider && a.name == me.account && crate::checkout::same_place_read(&a.path, &me.account_path)
}

/// The caller's own account, for a spawn that names it by `MINE` (or, of Tonarius's
/// own, names none): that one or a refusal with the reason, never another.
pub(super) fn own_account(me: &Known, asked: Option<Provider>, allowed: &[AccountInfo]) -> Result<AccountInfo, Unnamed> {
    let own = format!("your own account, {:?} ({}),", me.account, me.provider.as_str());
    if let Some(other) = asked.filter(|p| *p != me.provider) {
        return Err(Unnamed::Mistake(format!(
            "account \"{MINE}\" is {own} and the call asks for provider {}: name an account of it, as tonarius_account_list has them. \
             Nothing was started",
            other.as_str()
        )));
    }
    let own = allowed.iter().find(|a| is_own(me, a)).ok_or_else(|| {
        format!(
            "{own} is not one agents may use now: {}. Tonarius takes no other in its place. tonarius_account_list has the ones they may. \
             Nothing was started",
            why_not(me)
        )
    })?;
    crate::account_blocks::check(own.provider, &own.path)?;
    Ok(own.clone())
}

/// Why `me`'s own account is not among those agents may use: the one reason that
/// holds, as what to do about it goes by it.
fn why_not(me: &Known) -> &'static str {
    match crate::accounts::list_accounts() {
        Err(_) => "Tonarius cannot read its accounts folder",
        Ok(all) if all.iter().any(|a| is_own(me, a)) => "the user keeps it from agents, in Tonarius's settings",
        Ok(_) if crate::checkout::directory_stamp(std::path::Path::new(&me.account_path)).is_none() => {
            "its folder is gone or cannot be read"
        }
        Ok(_) => "Tonarius's accounts folder is another one than when you started, and an account of the same name there is not yours",
    }
}

/// The provider the accounts a spawn names are of: the one it names too, else
/// theirs. A name both providers have stands for two accounts, and which is
/// the caller's to say.
fn one_provider(names: &[String], asked: Option<Provider>, allowed: &[AccountInfo], mine: Provider) -> Result<Provider, String> {
    let provider = list_provider(names, allowed, asked, mine)?;
    let has = |p: Provider, name: &String| allowed.iter().any(|a| a.provider == p && a.name == *name);
    let other = if provider == Provider::Claude { Provider::Codex } else { Provider::Claude };
    let known: Vec<&String> = names.iter().filter(|n| has(provider, n) || has(other, n)).collect();
    if asked.is_none() && !known.is_empty() && known.iter().all(|n| has(provider, n) && has(other, n)) {
        return Err(format!(
            "both providers have an account {:?}: say which with provider, claude or codex. Nothing was started",
            known[0]
        ));
    }
    Ok(provider)
}

/// What a refusal says each part of a mode takes, `BY_ACCOUNT` last: the
/// word for what the account's and the project's settings say.
fn takes(values: &[&str]) -> String {
    format!("write one of {}, or \"{BY_ACCOUNT}\" for what the account's and the project's settings say", values.join(", "))
}

/// Whether the call says with what rights the helper runs. `readOnly` says it
/// for one part alone, Codex's sandbox: Claude Code's Bash still runs by the
/// permission mode, and Codex's approval is a setting of its own.
fn mode_named(params: &SpawnParams, provider: Provider) -> Result<(), String> {
    let read_only = params.read_only == Some(true);
    let mut missing = Vec::new();
    match provider {
        Provider::Claude => {
            if asked(&params.permission_mode).is_none() {
                let also = if read_only { "; readOnly does not settle it, as Bash still runs by that mode" } else { "" };
                missing.push(format!("permissionMode: {}{also}", takes(&CLAUDE_MODES)));
            }
        }
        Provider::Codex => {
            if asked(&params.approval).is_none() {
                let also = if read_only { "; readOnly settles the sandbox alone" } else { "" };
                missing.push(format!("approval: {}{also}", takes(&["on-request", "never"])));
            }
            if asked(&params.sandbox).is_none() && !read_only {
                missing.push(format!("sandbox: {}", takes(&["read-only", "workspace-write", "danger-full-access"])));
            }
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    let (cli, unset) = match provider {
        Provider::Claude => ("Claude Code", "\"account\" where they set none is Tonarius's own mode for helpers, auto"),
        Provider::Codex => (
            "Codex",
            "\"account\" for the whole mode, approvalsReviewer left out too, is Tonarius's own for helpers where they set none of it, \
             on-request with workspace-write; for one part, where they do not set that one, it is Codex's own default",
        ),
    };
    Err(format!("a {cli} helper's mode has to be named. {}. {unset}. Nothing was started", missing.join(". ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::registry::register;
    use crate::agents::spawn::{spawn_through, Spawned, Stopped};
    use crate::agents::teardown::forget;
    use crate::settings::OwnSettings;
    use serde_json::{json, Value};

    /// Of an account that is not among those there are now.
    const MOVED: &str = "Tonarius's accounts folder is another one than when you started";

    /// Accounts of both providers, a caller on one of them, and its project.
    struct Place {
        own: OwnSettings,
        project: tempfile::TempDir,
        caller: &'static str,
    }

    impl Place {
        fn new(caller: &'static str, provider: Provider, account: &str, accounts: &[&str]) -> Place {
            crate::codex::config::use_empty_machine_layers_for_test();
            let own = OwnSettings::new(caller, None);
            for name in accounts {
                std::fs::create_dir_all(own.dir.join("accounts").join(name)).unwrap();
            }
            let place = Place { own, project: tempfile::tempdir().unwrap(), caller };
            place.closed(&[]);
            let path = place.own.dir.join("accounts").join(provider.accounts_dir()).join(account);
            register(caller, provider, &place.folder(), &path.to_string_lossy(), None, true, json!({}));
            place
        }

        fn closed(&self, names: &[&str]) {
            self.own.write(&json!({ "accountsRoot": self.own.dir.join("accounts"), "agentBlockedAccounts": names }).to_string());
        }

        fn folder(&self) -> String {
            self.project.path().to_string_lossy().into_owned()
        }

        fn named(&self, args: Value) -> Result<SpawnParams, String> {
            let mut all = json!({ "prompt": "go", "account": "mine", "folder": "mine", "model": "account" });
            all.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
            named(self.caller, serde_json::from_value(all).unwrap()).map_err(Unnamed::said)
        }

        /// The spawn itself, its helper's first turn not started; what it says.
        fn spawned(&self, args: Value) -> Result<Value, String> {
            let started = |_: &str, _: crate::background::Spec, _: &str, _: Option<u64>| Ok(Default::default());
            match spawn_through(self.caller, self.named(args)?, None, None, started) {
                Ok(made) => {
                    let Spawned { id, .. } = &made;
                    let on = reg().lock().unwrap().known[id].clone();
                    forget(id);
                    let said = json!(made);
                    assert_eq!(said["account"], on.account.as_str(), "the answer is what it runs on");
                    assert_eq!(said["folder"], on.folder.as_str());
                    Ok(said)
                }
                Err(Stopped::Refused(why)) => Err(why),
                Err(Stopped::Operator(_)) => Err("the operator is asked".into()),
            }
        }

        fn helpers(&self) -> usize {
            reg().lock().unwrap().known.values().filter(|k| k.parent.as_deref() == Some(self.caller)).count()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            forget(self.caller);
        }
    }

    /// `mine` is the caller's own account, or a refusal with the reason: the user
    /// having closed it to agents moves the helper to no other.
    #[test]
    fn mine_is_the_callers_own_account_and_never_another() {
        let at = Place::new("nm-own", Provider::Claude, "first", &["anthropic/first", "anthropic/second", "openai/third"]);
        let login = r#"{"claudeAiOauth": {"accessToken": "a", "refreshToken": "r"}}"#;
        std::fs::write(at.own.dir.join("accounts/anthropic/second/.credentials.json"), login).unwrap();
        let plan = json!({ "permissionMode": "plan" });
        let said = at.spawned(plan.clone()).unwrap();
        assert_eq!((&said["account"], &said["provider"]), (&json!("first"), &json!("claude")), "signed in or not: {said}");
        assert_eq!(said["folder"], at.folder(), "and its folder");
        at.closed(&["claude/first"]);
        let e = at.spawned(plan).unwrap_err();
        assert!(e.contains("\"first\"") && e.contains("no other in its place") && e.contains("tonarius_account_list"), "{e}");
        assert!(e.contains("the user keeps it from agents") && !e.contains("accounts folder"), "the reason that holds alone: {e}");
        // Nor by a spawn of Tonarius's own that names none.
        let none: SpawnParams = serde_json::from_value(json!({ "prompt": "go", "permissionMode": "plan" })).unwrap();
        let e = match spawn_through(at.caller, none, None, None, |_, _, _, _| Ok(Default::default())) {
            Err(Stopped::Refused(why)) => why,
            _ => panic!("no account in its place"),
        };
        assert!(e.contains("no other in its place"), "{e}");
        // Of another provider it is no answer to `mine`.
        at.closed(&[]);
        let e = at.named(json!({ "provider": "codex", "approval": "never", "sandbox": "read-only" })).unwrap_err();
        assert!(e.contains("asks for provider codex") && e.contains("Nothing was started"), "{e}");
        assert_eq!(at.helpers(), 0);
    }

    /// With the accounts kept elsewhere since the caller started, one of its name
    /// there is another account: `mine` is not it.
    #[test]
    fn mine_is_not_an_account_of_its_name_in_another_root() {
        for name in ["first", "mine"] {
            let caller: &'static str = if name == "first" { "nm-moved" } else { "nm-moved-mine" };
            let at = Place::new(caller, Provider::Claude, name, &[&format!("anthropic/{name}")]);
            let plan = json!({ "permissionMode": "plan" });
            assert_eq!(at.spawned(plan.clone()).unwrap()["account"], name);
            let elsewhere = at.own.dir.join("elsewhere");
            std::fs::create_dir_all(elsewhere.join("anthropic").join(name)).unwrap();
            at.own.write(&json!({ "accountsRoot": elsewhere }).to_string());
            let e = at.spawned(plan).unwrap_err();
            assert!(e.contains(&format!("{name:?}")) && e.contains(MOVED) && !e.contains("keeps it from agents"), "{e}");
            let none: SpawnParams = serde_json::from_value(json!({ "prompt": "go", "permissionMode": "plan" })).unwrap();
            let made = spawn_through(at.caller, none, None, None, |_, _, _, _| Ok(Default::default()));
            assert!(matches!(made, Err(Stopped::Refused(why)) if why.contains(MOVED)), "one of Tonarius's own that names none");
            assert_eq!(at.helpers(), 0);
        }
    }

    /// Two folders are told apart on the disk: `x\\y` is one folder's name there.
    #[cfg(unix)]
    #[test]
    fn mine_is_not_an_account_whose_folder_is_only_spelled_alike() {
        let at = Place::new("nm-alike", Provider::Claude, "first", &["anthropic/first"]);
        let (own, other) = (at.own.dir.join("x/y"), at.own.dir.join("x\\y"));
        for root in [&own, &other] {
            std::fs::create_dir_all(root.join("anthropic/first")).unwrap();
        }
        let mine = own.join("anthropic/first").to_string_lossy().into_owned();
        register(at.caller, Provider::Claude, &at.own.dir.to_string_lossy(), &mine, None, true, json!({}));
        let plan = || at.named(json!({ "permissionMode": "plan" }));
        at.own.write(&json!({ "accountsRoot": own }).to_string());
        plan().unwrap();
        at.own.write(&json!({ "accountsRoot": other }).to_string());
        assert!(plan().unwrap_err().contains(MOVED));
        std::fs::remove_dir_all(&own).unwrap();
        assert!(plan().unwrap_err().contains("its folder is gone or cannot be read"));
    }

    /// The word in a list would be passed over as a name nobody has, and the next
    /// account's quota spent.
    #[test]
    fn mine_in_a_list_is_refused_unless_an_account_has_that_name() {
        let at = Place::new("nm-list", Provider::Claude, "first", &["anthropic/first", "anthropic/second", "openai/mine"]);
        let login = r#"{"claudeAiOauth": {"accessToken": "a", "refreshToken": "r"}}"#;
        for name in ["first", "second"] {
            std::fs::write(at.own.dir.join("accounts/anthropic").join(name).join(".credentials.json"), login).unwrap();
        }
        let list = |names: Value| at.spawned(json!({ "permissionMode": "plan", "provider": "claude", "account": names }));
        for names in [json!(["mine", "second"]), json!(["second", "mine"]), json!([" mine"])] {
            let e = list(names).unwrap_err();
            assert!(
                e.contains("a list of accounts has names alone") && e.contains("\"first\"") && e.contains("Nothing was started"),
                "{e}"
            );
        }
        assert_eq!(list(json!(["first", "second"])).unwrap()["account"], "first");
        std::fs::create_dir_all(at.own.dir.join("accounts/anthropic/mine")).unwrap();
        let said = list(json!(["mine", "second"])).unwrap();
        assert_eq!((&said["account"], &said["accountChoice"]["skipped"][0]["why"]), (&json!("second"), &json!("not signed in")));
    }

    /// The log keeps apart what a caller wrote wrong and what stood in its way.
    #[test]
    fn a_refusal_says_whether_the_call_was_at_fault() {
        let at = Place::new("nm-fault", Provider::Claude, "first", &["anthropic/first"]);
        let ask = |args: Value| {
            let mut all = json!({ "prompt": "go", "account": "mine", "folder": "mine", "model": "account", "permissionMode": "plan" });
            all.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
            named(at.caller, serde_json::from_value(all).unwrap()).unwrap_err()
        };
        for args in [json!({ "permissionMode": null }), json!({ "account": "nobody" }), json!({ "account": ["mine"] })] {
            assert!(matches!(ask(args.clone()), Unnamed::Mistake(_)), "{args}");
        }
        at.closed(&["claude/first"]);
        assert!(matches!(ask(json!({})), Unnamed::Hindered(_)));
        at.own.write(OwnSettings::CUT);
        assert!(named("nm-nobody", SpawnParams::default()).is_err_and(|e| matches!(e, Unnamed::Hindered(_))));
    }

    /// An account can really be named `mine`: a call that could mean either is
    /// refused with both ways to say it, and a list has names alone.
    #[test]
    fn an_account_really_named_mine_is_not_taken_for_the_word() {
        let at = Place::new("nm-real", Provider::Claude, "first", &["anthropic/first", "anthropic/mine"]);
        let plan = |account: Value| json!({ "permissionMode": "plan", "account": account });
        let e = at.spawned(plan("mine".into())).unwrap_err();
        assert!(e.contains("write \"first\" for yours") && e.contains("[\"mine\"] for the other"), "{e}");
        assert_eq!(at.spawned(plan("first".into())).unwrap()["account"], "first");
        let login = r#"{"claudeAiOauth": {"accessToken": "a", "refreshToken": "r"}}"#;
        std::fs::write(at.own.dir.join("accounts/anthropic/mine/.credentials.json"), login).unwrap();
        assert_eq!(at.spawned(plan(json!(["mine"]))).unwrap()["account"], "mine");
        // A spawn kept over a restart has the name alone, and is not read as the word.
        let kept: SpawnParams =
            serde_json::from_value(json!({ "prompt": "go", "account": "mine", "provider": "claude", "permissionMode": "plan" })).unwrap();
        let Ok(made) = spawn_through(at.caller, kept, None, None, |_, _, _, _| Ok(Default::default())) else { panic!("it is an account") };
        assert_eq!(json!(made)["account"], "mine");
        forget(&made.id);
        // Closed to agents it is no account of theirs, and the word is plain again.
        at.closed(&["claude/mine"]);
        assert_eq!(at.spawned(plan("mine".into())).unwrap()["account"], "first");
        drop(at);
        // The caller's own by that name: one account, one meaning.
        let same = Place::new("nm-same", Provider::Claude, "mine", &["anthropic/mine", "anthropic/first"]);
        assert_eq!(same.spawned(plan("mine".into())).unwrap()["account"], "mine");
    }

    #[test]
    fn a_name_both_providers_have_is_not_picked_between() {
        let at = Place::new("nm-both", Provider::Claude, "work", &["anthropic/work", "openai/work", "openai/solo"]);
        for account in [json!("work"), json!(["work"])] {
            let e = at.named(json!({ "permissionMode": "plan", "account": account })).unwrap_err();
            assert!(e.contains("both providers") && e.contains("with provider"), "{e}");
        }
        let codex = json!({ "approval": "never", "sandbox": "read-only", "account": "work", "provider": "codex" });
        assert_eq!(at.named(codex).unwrap().provider.as_deref(), Some("codex"));
        // One provider's alone brings it, and with it which settings are its mode.
        let e = at.named(json!({ "permissionMode": "plan", "account": "solo" })).unwrap_err();
        assert!(e.contains("a Codex helper's mode") && e.contains("approval: ") && e.contains("sandbox: "), "{e}");
    }

    #[test]
    fn a_mode_left_out_is_refused_with_what_to_write() {
        let at = Place::new("nm-mode", Provider::Claude, "first", &["anthropic/first", "openai/second"]);
        for args in [json!({}), json!({ "permissionMode": " " }), json!({ "permissionMode": null }), json!({ "readOnly": true })] {
            let e = at.named(args.clone()).unwrap_err();
            assert!(e.contains("permissionMode: ") && e.contains("acceptEdits") && e.contains("\"account\""), "{args}: {e}");
            assert_eq!(e.contains("Bash still runs"), args.get("readOnly").is_some(), "{e}");
        }
        let codex = |args: Value| {
            let mut args = args;
            args["account"] = "second".into();
            at.named(args)
        };
        let e = codex(json!({ "sandbox": "read-only" })).unwrap_err();
        assert!(e.contains("approval: ") && !e.contains("sandbox: ") && e.contains("Nothing was started"), "{e}");
        let e = codex(json!({ "approval": "never", "approvalsReviewer": "user" })).unwrap_err();
        assert!(e.contains("sandbox: ") && !e.contains("approval: "), "the reviewer may be left out: {e}");
        let e = codex(json!({ "readOnly": true })).unwrap_err();
        assert!(e.contains("approval: ") && e.contains("readOnly settles the sandbox alone") && !e.contains("sandbox: "), "{e}");
        assert!(codex(json!({ "readOnly": true, "approval": "never" })).is_ok());
        assert_eq!(at.helpers(), 0, "a refusal starts nothing");
    }

    /// `account` names nothing for the CLI, and no word of it reaches one. A name stays the name given, never more.
    #[test]
    fn account_names_nothing_and_a_name_is_kept() {
        let at = Place::new("nm-word", Provider::Codex, "first", &["openai/first"]);
        let word = json!("account");
        let all = json!({
            "approval": word, "approvalsReviewer": word, "sandbox": word, "model": word, "effort": word,
        });
        let p = at.named(all).unwrap();
        assert!([&p.approval, &p.approvals_reviewer, &p.sandbox, &p.model, &p.effort].iter().all(|v| v.is_none()), "{p:?}");
        assert!(p.account.is_none() && p.folder.is_none());
        let p = at.named(json!({ "approval": "never", "sandbox": "read-only", "folder": "C:\\p\\mine", "model": "gpt-x" })).unwrap();
        assert_eq!((p.approval.as_deref(), p.sandbox.as_deref()), (Some("never"), Some("read-only")));
        assert_eq!((p.folder.as_deref(), p.model.as_deref()), (Some("C:\\p\\mine"), Some("gpt-x")), "a folder of that name");
        // `readOnly` with the sandbox left to the account is the narrower of the two.
        std::fs::write(at.own.dir.join("accounts/openai/first/config.toml"), "sandbox_mode = \"workspace-write\"\n").unwrap();
        let said = at.spawned(json!({ "approval": "never", "sandbox": word, "readOnly": true })).unwrap();
        assert_eq!(said["sandbox"], "read-only", "{said}");
    }
}

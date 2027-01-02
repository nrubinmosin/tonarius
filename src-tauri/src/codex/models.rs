//! The models Codex offers an account, with the reasoning levels each takes —
//! what `/model` inside Codex shows, so the new-chat dialog can offer the same
//! buttons instead of a box to type a slug into.
//!
//! The list comes in Codex's own order, by `priority`: the first model is the
//! one Codex runs when nothing names another.
//!
//! The list is always Codex's own and always one account's: what an account
//! may run depends on its plan, so another account's list is never borrowed
//! (a model one lists and the other does not would be offered, or refused,
//! wrongly). From wherever it can be had soonest:
//! 1. `<CODEX_HOME>/models_cache.json`, which the CLI keeps up to date
//!    whenever it runs on the account;
//! 2. `codex debug models` on the account, which fetches the catalog and
//!    refreshes the cache file as it does;
//! 3. `codex debug models --bundled`, the catalog built into the binary,
//!    for when there is no network.

use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::boundary::{AccountPath, OrEmpty};
use crate::provider::Provider;
use tonarius_window::dto::ModelList;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CodexModel {
    pub slug: String,
    pub display_name: String,
    pub default_effort: Option<String>,
    pub efforts: Vec<String>,
    /// What Codex says each level is for, by level.
    pub effort_hints: BTreeMap<String, String>,
    /// The model Codex names as this one's successor: as a session on this one
    /// starts it may ask to go to that one instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upgrade: Option<String>,
}

/// The catalog JSON as both the cache file and `debug models` write it.
fn parse(text: &str) -> Vec<CodexModel> {
    // `debug models` may print a warning ahead of the JSON.
    let Some(start) = text.find('{') else { return vec![] };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text[start..]) else { return vec![] };
    let Some(models) = v["models"].as_array() else { return vec![] };
    let mut listed: Vec<_> = models
        .iter()
        .filter(|m| m["visibility"].as_str().unwrap_or("list") == "list")
        .filter_map(|m| {
            let slug = m["slug"].as_str()?.to_string();
            let levels = m["supported_reasoning_levels"].as_array();
            let model = CodexModel {
                display_name: m["display_name"].as_str().unwrap_or(&slug).to_string(),
                default_effort: m["default_reasoning_level"].as_str().map(str::to_owned),
                efforts: levels.map(|a| a.iter().filter_map(|l| l["effort"].as_str().map(str::to_owned)).collect()).unwrap_or_default(),
                effort_hints: levels
                    .map(|a| {
                        a.iter().filter_map(|l| Some((l["effort"].as_str()?.to_owned(), l["description"].as_str()?.to_owned()))).collect()
                    })
                    .unwrap_or_default(),
                upgrade: m["upgrade"]["model"].as_str().filter(|to| *to != slug).map(str::to_owned),
                slug,
            };
            Some((m["priority"].as_i64().unwrap_or(i64::MAX), model))
        })
        .collect();
    // Stable, so models of equal priority keep the catalog's order.
    listed.sort_by_key(|(priority, _)| *priority);
    listed.into_iter().map(|(_, m)| m).collect()
}

/// What an account's catalog says of a model's window (codex/compact.rs).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct CatalogWindow {
    pub context_window: Option<u64>,
    pub max_context_window: Option<u64>,
    pub auto_compact_token_limit: Option<u64>,
    /// The share of the window a turn may fill (`effective_context_window_percent`).
    pub effective_percent: Option<u64>,
}

pub(crate) fn read_catalog_file(path: &Path) -> Option<Vec<u8>> {
    crate::boundary::read_settings_file(path, crate::boundary::SETTINGS_MAX).ok()?
}

/// The catalog's window metadata, kept independently of which model starts.
pub(crate) fn catalog_windows(bytes: &[u8]) -> Option<HashMap<String, CatalogWindow>> {
    let v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let mut windows = HashMap::new();
    for model in v["models"].as_array()? {
        // One in a form Tonarius does not know says nothing of the others.
        let Some(slug) = model["slug"].as_str() else { continue };
        let n = |key: &str| model[key].as_u64().filter(|n| *n > 0);
        windows.entry(slug.to_owned()).or_insert_with(|| CatalogWindow {
            context_window: n("context_window"),
            max_context_window: n("max_context_window"),
            auto_compact_token_limit: n("auto_compact_token_limit"),
            effective_percent: n("effective_context_window_percent").filter(|p| *p <= 100),
        });
    }
    Some(windows)
}

pub fn read_models(account_path: &str) -> Vec<CodexModel> {
    read_catalog_file(&Path::new(account_path).join("models_cache.json"))
        .and_then(|bytes| std::str::from_utf8(&bytes).ok().map(parse))
        .unwrap_or_default()
}

/// `codex debug models`, bounded: a hung network must not hold the dialog.
fn from_cli(exe: &Path, prefix: &[&str], account_path: &str, bundled: bool) -> Vec<CodexModel> {
    let _slot = crate::chat_models::probe_slot();
    let mut cmd = Command::new(exe);
    if crate::core_volume::root().is_some() {
        cmd.env_remove(crate::core_volume::DRIVER_VOLUME);
    }
    cmd.args(prefix).args(["debug", "models"]);
    if bundled {
        cmd.arg("--bundled");
    }
    cmd.env("CODEX_HOME", account_path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    read_cli_output(cmd, bundled)
}

fn read_cli_output(cmd: Command, bundled: bool) -> Vec<CodexModel> {
    let operation = if bundled { "codex debug models --bundled" } else { "codex debug models" };
    let Ok(mut tree) = crate::cli::probe::Tree::spawn(cmd) else { return vec![] };
    let deadline = Instant::now() + Duration::from_secs(if bundled { 10 } else { 20 });
    let stdout = tree.child.stdout.take();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::Read;
        let Some(stdout) = stdout else { return };
        let mut out = String::new();
        let max = crate::boundary::SETTINGS_MAX;
        if stdout.take(max + 1).read_to_string(&mut out).is_ok() && out.len() as u64 <= max {
            let _ = send.send(out);
        }
    });
    loop {
        match tree.try_finish() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => {
                crate::log::warn("codex-models", &format!("`{operation}` failed: {status}"));
                return vec![];
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                tree.end();
                crate::log::warn("codex-models", &format!("`{operation}` timed out"));
                return vec![];
            }
        }
    }
    match receive.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(out) => parse(&out),
        Err(_) => {
            crate::log::warn("codex-models", &format!("`{operation}` left no complete output"));
            vec![]
        }
    }
}

/// What the CLI said per account, for half an hour: asking it costs a process
/// and, without `--bundled`, a request.
#[derive(Default)]
struct Asked {
    results: HashMap<String, ProbeResult>,
    signed_in_again: std::collections::HashSet<String>,
}

impl Asked {
    fn login_changed(&mut self, account_path: &str) {
        self.results.remove(account_path);
        self.signed_in_again.insert(account_path.to_owned());
    }

    fn cli_changed(&mut self, bundled: &BundledCache) {
        self.results.clear();
        bundled.results.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

struct ProbeResult {
    at: Instant,
    models: Vec<CodexModel>,
    from_account: bool,
    login: Option<crate::accounts::LoginStamp>,
}

impl ProbeResult {
    fn current(&self) -> bool {
        self.current_at(Instant::now())
    }

    fn current_at(&self, now: Instant) -> bool {
        let minutes = if self.from_account { 30 } else { 10 };
        now.duration_since(self.at) < Duration::from_secs(minutes * 60)
    }
}

fn asked() -> &'static Mutex<Asked> {
    static A: OnceLock<Mutex<Asked>> = OnceLock::new();
    A.get_or_init(Default::default)
}

/// The account's list as far as it can be had without running the CLI: its
/// cache file, or what the CLI said of it lately. Empty where neither is
/// there: never another account's.
pub fn models_known(account_path: &str) -> Vec<CodexModel> {
    let own = read_models(account_path);
    if !own.is_empty() {
        return own;
    }
    let login = crate::accounts::login_stamp(Provider::Codex, account_path);
    cached_probe(account_path, true, login).unwrap_or_default()
}

fn cached_probe(account_path: &str, account_only: bool, login: Option<crate::accounts::LoginStamp>) -> Option<Vec<CodexModel>> {
    let asked = asked().lock().unwrap_or_else(|e| e.into_inner());
    let result = asked.results.get(account_path)?;
    (result.login == login && result.current() && (!account_only || result.from_account)).then(|| result.models.clone())
}

fn cached_for_chat(account_path: &str) -> Option<Vec<CodexModel>> {
    let login = crate::accounts::login_stamp(Provider::Codex, account_path);
    if asked().lock().unwrap_or_else(|e| e.into_inner()).results.get(account_path).is_some_and(|result| result.login != login) {
        return None;
    }
    let own = read_models(account_path);
    if own.is_empty() {
        cached_probe(account_path, false, login)
    } else {
        Some(own)
    }
}

/// The dialog and the prefetch share one result, including a failure.
fn asking() -> &'static Mutex<()> {
    static A: OnceLock<Mutex<()>> = OnceLock::new();
    A.get_or_init(|| Mutex::new(()))
}

pub fn models_for(account_path: &str) -> ModelList<CodexModel> {
    let signed_in_again = asked().lock().unwrap_or_else(|e| e.into_inner()).signed_in_again.contains(account_path);
    if !signed_in_again {
        if let Some(models) = cached_for_chat(account_path) {
            return models.into();
        }
    }
    let _one = asking().lock().unwrap_or_else(|e| e.into_inner());
    let signed_in_again = asked().lock().unwrap_or_else(|e| e.into_inner()).signed_in_again.contains(account_path);
    if !signed_in_again {
        if let Some(models) = cached_for_chat(account_path) {
            return models.into();
        }
    }
    let unasked = || ModelList { models: vec![], lacks: crate::cli::lacks(Provider::Codex) };
    if crate::elevation::guard().is_err() || !crate::token_use::allowed("asking Codex for its models", account_path) {
        return unasked();
    }
    // Keep the version directory held while the CLI runs.
    let Ok((exe, _on_version, prefix)) = crate::cli::for_account(Provider::Codex, account_path, None) else { return unasked() };
    let found = from_cli(&exe, prefix, account_path, false);
    let from_account = !found.is_empty();
    let models = if from_account { found } else { bundled_for_cli(&exe, prefix, account_path) };
    let login = crate::accounts::login_stamp(Provider::Codex, account_path);
    let result = ProbeResult { at: Instant::now(), models: models.clone(), from_account, login };
    let mut asked = asked().lock().unwrap_or_else(|e| e.into_inner());
    asked.results.insert(account_path.to_owned(), result);
    asked.signed_in_again.remove(account_path);
    models.into()
}

pub(crate) fn login_changed(account_path: &str) {
    let _one = asking().lock().unwrap_or_else(|e| e.into_inner());
    asked().lock().unwrap_or_else(|e| e.into_inner()).login_changed(account_path);
}

pub(crate) fn cli_changed() {
    let _one = asking().lock().unwrap_or_else(|e| e.into_inner());
    asked().lock().unwrap_or_else(|e| e.into_inner()).cli_changed(bundled_cache());
}

#[derive(Eq, Hash, PartialEq)]
struct BundledKey {
    exe: PathBuf,
    prefix: &'static [&'static str],
}

type BundledResults = HashMap<BundledKey, (Instant, Vec<CodexModel>)>;

#[derive(Default)]
struct BundledCache {
    asking: Mutex<()>,
    results: Mutex<BundledResults>,
}

fn bundled_cache() -> &'static BundledCache {
    static B: OnceLock<BundledCache> = OnceLock::new();
    B.get_or_init(BundledCache::default)
}

/// The built-in catalog belongs to the CLI version, so it can be reused
/// across accounts. A failed read can be retried after a short cooldown.
fn bundled_for_cli(exe: &Path, prefix: &'static [&'static str], account_path: &str) -> Vec<CodexModel> {
    if !crate::token_use::allowed("asking Codex for its bundled models", account_path) {
        return Vec::new();
    }
    let key = BundledKey { exe: exe.to_owned(), prefix };
    bundled_cache().models(key, || from_cli(exe, prefix, account_path, true))
}

impl BundledCache {
    fn models(&self, key: BundledKey, probe: impl FnOnce() -> Vec<CodexModel>) -> Vec<CodexModel> {
        // Serialize only bundled probes here. A spawn need not wait for a dialog's
        // network probe, and readers of the cached efforts can proceed meanwhile.
        let _one = self.asking.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, models)) = self
            .results
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .filter(|(at, models)| at.elapsed() < Duration::from_secs(if models.is_empty() { 30 } else { 10 * 60 }))
        {
            return models.clone();
        }
        let models = probe();
        self.results.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (Instant::now(), models.clone()));
        models
    }
}

/// Async and off to a blocking thread: the CLI fallbacks take seconds.
///
/// A miss in the catalog runs the CLI with `CODEX_HOME` set to the account,
/// which reads its config and auth and may write its cache there: the window's
/// path is held to an account folder of Tonarius's (boundary.rs). An empty one,
/// no account chosen yet, lists nothing and runs nothing.
pub async fn codex_models(account_path: OrEmpty<AccountPath>) -> ModelList<CodexModel> {
    let account_path = account_path.into_string();
    if account_path.is_empty() {
        return ModelList::default();
    }
    crate::runtime::spawn_blocking(move || models_for(&account_path)).await.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "subprocess fixture for the bundled catalog probe"]
    fn bundled_probe_child() {
        let Ok(exit) = std::env::var("TONARIUS_BUNDLED_PROBE_TEST_EXIT") else { return };
        if exit == "keep-pipe" {
            eprintln!("ready");
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        if exit == "leave-child" {
            let mut child = bundled_probe_command("keep-pipe");
            child.stdout(Stdio::inherit()).stderr(Stdio::piped());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                child.creation_flags(0x0800_0000);
            }
            // The probe owns the tree and should clean up this descendant.
            #[allow(clippy::zombie_processes)]
            let mut fixture = child.spawn().unwrap();
            // Let the test harness write its prefix to stdout before the
            // parent writes the catalog. The child holds stdout open after that.
            use std::io::BufRead;
            let mut ready = String::new();
            std::io::BufReader::new(fixture.stderr.take().unwrap()).read_line(&mut ready).unwrap();
            assert_eq!(ready.trim(), "ready");
        }
        println!(r#"{{"models":[{{"slug":"test-bundled","visibility":"list"}}]}}"#);
        std::io::Write::flush(&mut std::io::stdout()).unwrap();
        std::process::exit(if exit == "leave-child" { 0 } else { exit.parse().unwrap() });
    }

    fn bundled_probe_command(scenario: &str) -> Command {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--ignored", "--exact", "codex::models::tests::bundled_probe_child", "--nocapture"])
            .env("TONARIUS_BUNDLED_PROBE_TEST_EXIT", scenario)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        cmd
    }

    #[test]
    fn codex_model_probe_finishes_when_a_descendant_inherits_stdout() {
        let started = Instant::now();
        let models = read_cli_output(bundled_probe_command("leave-child"), true);
        assert!(started.elapsed() < Duration::from_secs(15), "the probe must not wait for the descendant's exit");
        assert_eq!(models[0].slug, "test-bundled");
    }

    #[test]
    fn bundled_probe_caches_by_binary_and_prefix_and_cools_down_after_failure() {
        let cache = BundledCache::default();
        let key = |exe, prefix| BundledKey { exe: PathBuf::from(exe), prefix };
        let probe = |exit| read_cli_output(bundled_probe_command(exit), true);
        assert!(cache.models(key("codex-a", &[]), || probe("1")).is_empty());
        assert!(cache.models(key("codex-a", &[]), || panic!("failure should be cached")).is_empty());
        assert_eq!(cache.models(key("codex-b", &[]), || probe("0"))[0].slug, "test-bundled");
        assert_eq!(cache.models(key("codex-a", &["test"]), || probe("0"))[0].slug, "test-bundled");
        assert_eq!(cache.models(key("codex-b", &[]), || panic!("success should be cached"))[0].slug, "test-bundled");
    }

    #[test]
    fn lists_visible_models_with_their_levels() {
        let root = std::env::temp_dir().join(format!("tonarius-codex-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("models_cache.json"),
            r#"{"models":[
              {"slug":"gpt-6-sol","display_name":"GPT-6-Sol","priority":4,"visibility":"list"},
              {"slug":"gpt-6-astra","display_name":"GPT-6-Astra","default_reasoning_level":"medium","priority":2,
               "supported_reasoning_levels":[{"effort":"low","description":"Fast"},{"effort":"high"},{"effort":"ultra"}],"visibility":"list"},
              {"slug":"gpt-reserve","display_name":"GPT-Reserve","supported_reasoning_levels":[],"visibility":"hide","priority":1}
            ]}"#,
        )
        .unwrap();
        let m = read_models(&root.to_string_lossy());
        assert_eq!(m.len(), 2, "hidden models stay out");
        assert_eq!(m[0].slug, "gpt-6-astra", "lowest priority first");
        assert_eq!(m[1].slug, "gpt-6-sol");
        assert_eq!(m[0].display_name, "GPT-6-Astra");
        assert_eq!(m[0].default_effort.as_deref(), Some("medium"));
        assert_eq!(m[0].efforts, vec!["low", "high", "ultra"]);
        assert_eq!(m[0].effort_hints.get("low").map(String::as_str), Some("Fast"));
        assert!(!m[0].effort_hints.contains_key("high"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_account_s_catalog_is_its_own_and_never_another_account_s() {
        let base = std::env::temp_dir().join(format!("tonarius-codex-models-per-account-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (ran, fresh) = (base.join("ran"), base.join("fresh"));
        for dir in [&ran, &fresh] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(
            ran.join("models_cache.json"),
            r#"{"models":[{"slug":"gpt-6-sol","display_name":"Sol","supported_reasoning_levels":[{"effort":"low"}],"visibility":"list"}]}"#,
        )
        .unwrap();
        let (ran, fresh) = (ran.to_string_lossy().into_owned(), fresh.to_string_lossy().into_owned());
        assert_eq!(models_known(&ran).iter().map(|m| m.slug.as_str()).collect::<Vec<_>>(), ["gpt-6-sol"]);
        // Never run, whichever accounts have: nothing known, so nothing to refuse a model by.
        assert!(models_known(&fresh).is_empty());
        // What the CLI said of it lately, once it has said.
        let result = ProbeResult { at: Instant::now(), models: read_models(&ran), from_account: true, login: None };
        asked().lock().unwrap().results.insert(fresh.clone(), result);
        assert_eq!(models_known(&fresh).len(), 1);
        asked().lock().unwrap().results.remove(&fresh);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn codex_model_cache_refreshes_after_a_login_and_a_new_cli() {
        let mut state = Asked::default();
        let bundled = BundledCache::default();
        let at = Instant::now();
        let later = at + Duration::from_secs(11 * 60);
        let models = parse(r#"{"models":[{"slug":"fixture-model","visibility":"list"}]}"#);
        let result = |from_account| ProbeResult { at, models: models.clone(), from_account, login: None };
        assert!(result(true).current_at(later));
        assert!(!result(false).current_at(later), "a bundled account fallback expires in ten minutes");
        state.results.insert("one".into(), result(true));
        state.results.insert("two".into(), result(true));
        state.login_changed("one");
        assert!(!state.results.contains_key("one") && state.signed_in_again.contains("one"));
        assert!(state.results.contains_key("two"));
        let key = || BundledKey { exe: "fixture".into(), prefix: &[] };
        assert_eq!(bundled.models(key(), || models.clone())[0].slug, "fixture-model");
        state.cli_changed(&bundled);
        assert!(state.results.is_empty());
        assert!(state.signed_in_again.contains("one"));
        assert!(bundled.models(key(), Vec::new).is_empty(), "the old bundled result is gone even at the same path");
    }

    #[test]
    fn codex_model_cache_is_not_used_after_the_login_file_changes() {
        let dir = std::env::temp_dir().join(format!("tonarius-codex-model-login-stamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.to_str().unwrap();
        let file = dir.join("auth.json");
        std::fs::write(&file, r#"{"OPENAI_API_KEY":"fixture-key"}"#).unwrap();
        let login = crate::accounts::login_stamp(Provider::Codex, path);
        assert!(login.is_some());
        let models = parse(r#"{"models":[{"slug":"fixture-model","visibility":"list"}]}"#);
        let result = ProbeResult { at: Instant::now(), models, from_account: true, login };
        asked().lock().unwrap().results.insert(path.to_owned(), result);
        assert_eq!(cached_for_chat(path).unwrap()[0].slug, "fixture-model");
        assert_eq!(models_known(path)[0].slug, "fixture-model");
        std::fs::write(&file, r#"{"OPENAI_API_KEY":"other-fixture-key"}"#).unwrap();
        assert!(cached_for_chat(path).is_none());
        assert!(models_known(path).is_empty());
        asked().lock().unwrap().results.remove(path);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn debug_models_output_parses_past_a_leading_warning() {
        let out = "WARNING: proceeding, even though we could not create PATH aliases\n\
                   {\"models\":[{\"slug\":\"gpt-6-sol\",\"display_name\":\"GPT-6-Sol\",\
                   \"supported_reasoning_levels\":[{\"effort\":\"minimal\"},{\"effort\":\"max\"}],\"visibility\":\"list\"}]}";
        let m = parse(out);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].slug, "gpt-6-sol");
        assert_eq!(m[0].efforts, vec!["minimal", "max"]);
        assert_eq!(m[0].upgrade, None);
    }

    /// A model Codex means to retire names the one it would move to.
    #[test]
    fn a_models_successor_is_the_catalogs() {
        let m = parse(
            r#"{"models":[{"slug":"gpt-5.5","upgrade":{"model":"gpt-6-sol","migration_markdown":"Move"}},{"slug":"gpt-6-sol","upgrade":null}]}"#,
        );
        assert_eq!(m.iter().map(|m| m.upgrade.as_deref()).collect::<Vec<_>>(), [Some("gpt-6-sol"), None]);
    }
}

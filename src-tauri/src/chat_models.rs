//! Background model discovery uses the same caches as New chat. Both CLIs
//! may refresh credentials, so only one model probe runs at a time. It asks the
//! CLI that is installed here, at or above the floor, and never installs one
//! (`cli::for_account`).

use crate::provider::Provider;
use serde_json::json;
use std::sync::{Condvar, Mutex};

static PROBE_BUSY: Mutex<bool> = Mutex::new(false);
static PROBE_FREE: Condvar = Condvar::new();

pub(crate) struct Probe(());

impl Drop for Probe {
    fn drop(&mut self) {
        *PROBE_BUSY.lock().unwrap_or_else(|e| e.into_inner()) = false;
        PROBE_FREE.notify_one();
    }
}

pub(crate) fn probe_slot() -> Probe {
    let busy = PROBE_BUSY.lock().unwrap_or_else(|e| e.into_inner());
    let mut busy = PROBE_FREE.wait_while(busy, |busy| *busy).unwrap_or_else(|e| e.into_inner());
    *busy = true;
    Probe(())
}

pub(crate) fn prefetch() {
    std::thread::spawn(|| warm_accounts(None));
}

pub(crate) fn cli_installed(provider: Provider) {
    std::thread::spawn(move || {
        if provider == Provider::Codex {
            crate::codex::models::cli_changed();
        }
        changed(provider, None, false);
        warm_accounts(Some(provider));
    });
}

/// A finished login is counted only if its folder is still the account
/// it started on and now holds a login.
pub(crate) fn login_finished(provider: Provider, path: String, identity: String, before: Option<crate::accounts::LoginStamp>) {
    std::thread::spawn(move || {
        finish_login(provider, &path, before, || crate::accounts::still_the_account(&path, &identity).is_ok());
    });
}

fn finish_login(provider: Provider, path: &str, before: Option<crate::accounts::LoginStamp>, still_the_account: impl FnOnce() -> bool) {
    if !still_the_account() || crate::accounts::login_stamp(provider, path) == before {
        return;
    }
    warm(provider, path, || {
        match provider {
            Provider::Claude => crate::claude::models::login_changed(path),
            Provider::Codex => crate::codex::models::login_changed(path),
        }
        changed(provider, Some(path), false);
    });
}

fn changed(provider: Provider, path: Option<&str>, catalog_ready: bool) {
    crate::emit::to_ui("models://refresh", json!({ "provider": provider, "accountPath": path, "catalogReady": catalog_ready }));
}

fn warm_accounts(only: Option<Provider>) {
    for account in crate::accounts::list_accounts().unwrap_or_default() {
        if only.is_none_or(|provider| account.provider == provider)
            && crate::cli::runnable_version(account.provider).is_some()
            && crate::boundary::account(&account.path).is_ok()
        {
            warm(account.provider, &account.path, || {});
        }
    }
}

fn warm(provider: Provider, path: &str, before: impl FnOnce()) -> bool {
    if !crate::accounts::signed_in(provider, path) {
        return false;
    }
    before();
    let count = match provider {
        Provider::Claude => crate::claude::models::models_for(path).models.len(),
        Provider::Codex => crate::codex::models::models_for(path).models.len(),
    };
    if count > 0 {
        crate::log::info("chat-models", &format!("{}: prefetched {count} models for {path}", provider.as_str()));
        changed(provider, Some(path), true);
    }
    count > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn warm_sends_a_refresh_when_it_finds_a_catalog() {
        let account = std::env::temp_dir().join(format!("tonarius-model-prefetch-{}", std::process::id()));
        std::fs::create_dir_all(&account).unwrap();
        let path = account.to_str().unwrap();
        std::fs::write(account.join("auth.json"), r#"{"OPENAI_API_KEY":"fixture-key"}"#).unwrap();
        std::fs::write(account.join("models_cache.json"), r#"{"models":[{"slug":"fixture-model","visibility":"list"}]}"#).unwrap();
        assert!(warm(Provider::Codex, path, || {}));
        let refreshes = crate::emit::sent_for_test("models://refresh");
        assert!(refreshes.contains(&json!({"provider":"codex","accountPath":path,"catalogReady":true})));
        std::fs::remove_dir_all(account).unwrap();
    }

    #[test]
    fn finishing_a_login_with_an_unchanged_stamp_sends_no_refresh() {
        let account = std::env::temp_dir().join(format!("tonarius-unchanged-login-{}", std::process::id()));
        std::fs::create_dir_all(&account).unwrap();
        let path = account.to_str().unwrap();
        std::fs::write(account.join("auth.json"), r#"{"OPENAI_API_KEY":"fixture-key"}"#).unwrap();
        std::fs::write(account.join("models_cache.json"), r#"{"models":[{"slug":"fixture-model","visibility":"list"}]}"#).unwrap();
        let before = crate::accounts::login_stamp(Provider::Codex, path);
        assert!(before.is_some());
        finish_login(Provider::Codex, path, before, || true);
        assert!(!crate::emit::sent_for_test("models://refresh").iter().any(|event| event["accountPath"] == path));
        std::fs::remove_dir_all(account).unwrap();
    }

    #[test]
    fn only_background_model_discovery_requires_a_known_login() {
        let account = std::env::temp_dir().join(format!("tonarius-model-discovery-login-{}", std::process::id()));
        let claude_cache = account.join("cache/model-catalog");
        std::fs::create_dir_all(&claude_cache).unwrap();
        let path = account.to_str().unwrap();
        let mut catalog: serde_json::Value = serde_json::from_str(include_str!("claude/testdata/model-catalog-2.1.354.json")).unwrap();
        catalog["staleAt"] = u64::MAX.into();
        std::fs::write(claude_cache.join("fixture-cc.json"), catalog.to_string()).unwrap();
        std::fs::write(account.join("models_cache.json"), r#"{"models":[{"slug":"fixture-model","visibility":"list"}]}"#).unwrap();
        for provider in Provider::ALL {
            assert!(!warm(provider, path, || panic!("prefetch may not proceed without a login")));
        }
        assert_eq!(crate::codex::models::models_for(path).models[0].slug, "fixture-model");
        assert!(!crate::claude::models::models_for(path).models.is_empty());
        std::fs::remove_dir_all(account).unwrap();
    }

    #[test]
    fn a_model_probe_slot_waits_and_is_released_on_return_and_unwind() {
        let first = probe_slot();
        let (ready, waiting) = std::sync::mpsc::channel();
        let (release, acquired) = std::sync::mpsc::channel();
        let second = std::thread::spawn(move || {
            ready.send(()).unwrap();
            let _slot = probe_slot();
            release.send(()).unwrap();
        });
        waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        let blocked = acquired.recv_timeout(Duration::from_millis(50));
        drop(first);
        assert!(blocked.is_err(), "a second asker cannot enter while the slot is held");
        acquired.recv_timeout(Duration::from_secs(5)).unwrap();
        second.join().unwrap();

        assert!(std::panic::catch_unwind(|| {
            let _slot = probe_slot();
            panic!("a failed probe");
        })
        .is_err());
        let (release, acquired) = std::sync::mpsc::channel();
        let third = std::thread::spawn(move || {
            let _slot = probe_slot();
            release.send(()).unwrap();
        });
        acquired.recv_timeout(Duration::from_secs(5)).unwrap();
        third.join().unwrap();
    }
}

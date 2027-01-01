//! What this core knows to be wrong and nobody asked for: the accounts a
//! provider refuses, shared settings that did not reach an account, hooks a
//! chat runs without, files it cannot save, what it saved before and cannot
//! read, and its own listener. The window
//! asks for all of it at once (`core_troubles`) and hears `core://troubles`
//! as something of it changes (docs/architecture/native-window.md, "What waits
//! for the person"). Nothing here is kept across cores.

use crate::codex::project_hooks::Skipped;
use crate::provider::Provider;
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tonarius_window::troubles::{Copies, Missed, Refused, Start, Troubles, Unsaved};

/// How long into this core's life the chats of the last one are still being
/// started again, and what they start without is not all known.
const STARTING: Duration = Duration::from_secs(60);

static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);
static STARTS: Mutex<BTreeMap<String, Start>> = Mutex::new(BTreeMap::new());
static UNSAVED: Mutex<Unsaved> = Mutex::new(Unsaved::new());
/// Of each provider, the source and the accounts its last copy did not reach.
static COPIED: Mutex<[Option<(String, Vec<Missed>)>; 2]> = Mutex::new([None, None]);

fn lock<T>(of: &'static Mutex<T>) -> MutexGuard<'static, T> {
    of.lock().unwrap_or_else(|e| e.into_inner())
}

/// Something told here changed.
pub(crate) fn changed() {
    crate::emit::to_ui("core://troubles", ());
}

pub(crate) fn windows_word(provider: Provider) -> tonarius_window::panels::Provider {
    match provider {
        Provider::Claude => tonarius_window::panels::Provider::Claude,
        Provider::Codex => tonarius_window::panels::Provider::Codex,
    }
}

/// This core begins: from now on the chats of the last one come back.
pub(crate) fn begin() {
    LazyLock::force(&BEGAN);
}

/// One of the person's chats started, without what `skipped` names. In place
/// of what its last start left out. A helper's goes to its parent instead.
pub(crate) fn started(id: &str, folder: &str, skipped: &Skipped) {
    let shared: Vec<_> = skipped.library.iter().filter(|s| !s.chosen()).filter_map(|s| s.hook.clone()).collect();
    let start = Start {
        id: id.to_owned(),
        folder: folder.to_owned(),
        // Set to have Codex ask about hooks, the person is asked in the chat.
        project: if crate::settings::get().trust_codex_hooks { skipped.project.iter().filter(|s| s.left_out()).count() } else { 0 },
        unchecked: skipped.library.iter().any(|s| s.hook.is_none()),
        shared,
    };
    if start.project == 0 && !start.unchecked && start.shared.is_empty() {
        return ended(id);
    }
    let before = lock(&STARTS).insert(id.to_owned(), start.clone());
    if before != Some(start) {
        changed();
    }
}

/// The chat's process is gone, and with it what it ran without.
pub(crate) fn ended(id: &str) {
    let was = lock(&STARTS).remove(id);
    if was.is_some() {
        changed();
    }
}

/// Something this core saves by itself was written, or was not.
pub(crate) fn saved(what: &str, ok: bool) {
    let told = lock(&UNSAVED).attempt(what, ok, Instant::now());
    if told {
        changed();
    }
}

/// The settings of `from` were copied to the provider's other accounts, but
/// for `failed`.
pub(crate) fn copied(provider: Provider, from: &str, failed: Vec<Missed>) {
    let now = Some((from.to_owned(), failed));
    let before = std::mem::replace(&mut lock(&COPIED)[provider.index()], now.clone());
    if before != now {
        changed();
    }
}

/// The accounts the last copy from `from` did not reach.
fn not_copied(provider: Provider, from: &str) -> Vec<Missed> {
    lock(&COPIED)[provider.index()].as_ref().filter(|(of, _)| of == from).map(|(_, failed)| failed.clone()).unwrap_or_default()
}

pub fn core_troubles() -> Troubles {
    let accounts = crate::accounts::list_accounts().ok();
    let parents = crate::settings::get().settings_parents;
    Troubles {
        refused: accounts.as_ref().map(|all| {
            let refused = |a: &crate::accounts::AccountInfo| {
                let blocked = crate::account_blocks::for_account(a.provider, &a.path)?;
                Some(Refused { provider: windows_word(a.provider), name: a.name.clone(), reason: blocked.reason.into() })
            };
            all.iter().filter_map(refused).collect()
        }),
        copies: accounts.as_ref().map(|all| {
            [(Provider::Claude, parents.claude), (Provider::Codex, parents.codex)]
                .into_iter()
                .filter_map(|(provider, from)| {
                    let names: Vec<_> = all.iter().filter(|a| a.provider == provider).map(|a| a.name.as_str()).collect();
                    let from = from?;
                    let failed = not_copied(provider, &from);
                    copies(provider, from, &names, failed)
                })
                .collect()
        }),
        starts: lock(&STARTS).values().cloned().collect(),
        starting: BEGAN.elapsed() < STARTING,
        unsaved: lock(&UNSAVED).stuck(),
        unread: crate::agents::unread_files(),
        damaged: crate::agents::damaged_files(),
        hooks_off: crate::hub::is_off(),
    }
}

/// None: nothing is wrong, which holds for a lone account too, since there is
/// nothing to copy to.
fn copies(provider: Provider, from: String, names: &[&str], mut failed: Vec<Missed>) -> Option<Copies> {
    let gone = !names.contains(&from.as_str());
    failed.retain(|missed| names.contains(&missed.name.as_str()));
    if names.len() < 2 || !gone && failed.is_empty() {
        return None;
    }
    Some(Copies { provider: windows_word(provider), from, gone, failed })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::project_hooks::{SkippedHook, SkippedShared};

    fn missed_by(name: &str) -> Missed {
        Missed { name: name.to_owned(), why: "in use".into() }
    }

    fn start_of(id: &str) -> Option<Start> {
        core_troubles().starts.into_iter().find(|s| s.id == id)
    }

    #[test]
    fn a_start_without_a_hook_stands_until_the_chat_starts_whole_or_ends() {
        let shared = |hook: Option<&str>, reason| SkippedShared { hook: hook.map(Into::into), reason, detail: None };
        let project = || vec![SkippedHook::Diagnostic { reason: "hooks not inspected: denied".into(), file: true }];
        let id = "troubles-start";
        started(id, "C:/work/site", &Skipped { project: project(), library: vec![shared(None, "x"), shared(Some("one"), "y")] });
        let told = start_of(id).unwrap();
        assert_eq!((told.project, told.unchecked, told.shared), (1, true, vec!["one".to_owned()]));
        started(id, "C:/work/site", &Skipped::default());
        assert_eq!(start_of(id), None);
        started(id, "C:/work/site", &Skipped { project: project(), ..Default::default() });
        assert!(start_of(id).is_some());
        ended(id);
        assert_eq!(start_of(id), None);
    }

    #[test]
    fn what_says_nothing_of_the_projects_hooks_is_no_fault() {
        let project = vec![SkippedHook::Diagnostic { reason: "hooks not inspected: a trusted root is away".into(), file: false }];
        started("troubles-root", "C:/work/site", &Skipped { project, ..Default::default() });
        assert_eq!(start_of("troubles-root"), None);
    }

    #[test]
    fn a_hook_the_person_keeps_from_running_is_no_fault() {
        for reason in SkippedShared::CHOSEN {
            let library = vec![SkippedShared { hook: Some("one".into()), reason, detail: None }];
            started("troubles-chosen", "C:/work/site", &Skipped { library, ..Default::default() });
            assert_eq!(start_of("troubles-chosen"), None, "{reason}");
        }
    }

    #[test]
    fn a_copy_is_told_by_the_accounts_there_are() {
        let of = |names: &[&str], failed: &[&str]| {
            copies(Provider::Codex, "work".into(), names, failed.iter().map(|name| missed_by(name)).collect()).map(|c| (c.gone, c.failed))
        };
        assert_eq!(of(&["work", "spare"], &[]), None);
        assert_eq!(of(&["work", "spare"], &["spare"]), Some((false, vec![missed_by("spare")])));
        assert_eq!(of(&["work", "other"], &["spare"]), None, "an account that is gone wants no copy");
        assert_eq!(of(&["one", "two"], &[]), Some((true, vec![])));
        assert_eq!(of(&["one"], &[]), None, "one account has nothing to share");
    }

    #[test]
    fn a_copy_that_works_or_comes_from_another_account_ends_the_last_ones_failure() {
        let missed = || vec![missed_by("spare")];
        copied(Provider::Codex, "work", missed());
        assert_eq!(not_copied(Provider::Codex, "work"), missed());
        assert!(not_copied(Provider::Codex, "other").is_empty());
        copied(Provider::Codex, "work", vec![]);
        assert!(not_copied(Provider::Codex, "work").is_empty());
    }
}

//! Where a spawn's caller works, and who else is there.

use crate::agents::admission::{key, within, Kept};
use crate::agents::list::disk_meta;
use crate::agents::registry::{is_descendant, persons_chat_in, reg};
use crate::checkout;
use std::path::Path;

/// Live sessions other than `skip` that run in `dir`, by what the CLI says
/// its cwd is: the project folder for a chat in it, the worktree for one in
/// a worktree. Only those in `caller`'s reach: any for a person's chat, its
/// own subtree for a helper, which learns of no session past it (ADR-0025).
pub(in crate::agents) fn count_neighbors(dir: &str, caller: &str, skip: &[&str]) -> usize {
    let ids: Vec<String> = {
        let r = reg().lock().unwrap_or_else(|e| e.into_inner());
        let all = persons_chat_in(&r, caller);
        r.known.keys().filter(|id| all || is_descendant(&r, caller, id)).cloned().collect()
    };
    let pty = crate::pty::manager();
    ids.into_iter()
        .filter(|id| !skip.contains(&id.as_str()))
        .filter(|id| {
            let cwd = crate::background::working_dir(id).or_else(|| {
                let probe = pty.probe(id)?;
                Some(disk_meta(&probe).and_then(|m| m.cwd).unwrap_or(probe.cwd))
            });
            cwd.is_some_and(|cwd| crate::pty::same_dir(&cwd, dir))
        })
        .count()
}

/// The worktree a caller started with `--worktree` runs in. It registers
/// with the project folder, the only one known at spawn, and the CLI makes
/// the worktree itself; what it leaves on disk says where that went. None where
/// its shell is in no worktree of the caller's; the refusal, with its reason, where
/// it is in one no helper works in or that cannot be told to be one, and the
/// folder itself does not stand in for it.
///
/// Its own is one where its CLI puts them, both folders resolved, that is of the
/// repository its folder is of, by Git's registration. A shell anywhere in it counts,
/// in a submodule or a folder Git ignores too: the caller works in that worktree.
pub(in crate::agents) fn caller_worktree(caller: &str) -> Result<Option<String>, String> {
    let works_in = || {
        let folder = reg().lock().unwrap_or_else(|e| e.into_inner()).known.get(caller)?.folder.clone();
        let cwd = match crate::background::working_dir(caller) {
            Some(dir) => dir,
            None => crate::pty::manager().probe(caller)?.working_dir()?,
        };
        Some((folder, cwd))
    };
    let Some((folder, cwd)) = works_in() else { return Ok(None) };
    // Where the CLI says its shell is, which a `cd` sets: no plain absolute
    // path, or on a share its own folder is not on, it is none, before
    // anything there is looked at.
    // By the text it may be the caller's own all the same: a folder kept on a share.
    let unseen = || {
        if !may_be_own(Path::new(&cwd), Path::new(&folder)) {
            return Ok(None);
        }
        Err(format!(
            "{cwd} is where a CLI puts worktrees, on a share or a drive that is not there, where Tonarius does not look to see whether it \
             is of the folder you work in: name the folder to use"
        ))
    };
    if !crate::boundary::derived_ok(&cwd, &folder) {
        return if crate::boundary::on_a_share(&cwd) { unseen() } else { Ok(None) };
    }
    // Nor is anything on a share a link of it leads to.
    let Ok(shell) = checkout::followed(Path::new(&cwd)) else { return unseen() };
    let home = crate::library::resolved(Path::new(&folder));
    let kept = Kept::now();
    for root in shell.ancestors().filter(|root| !within(&key(&home), &key(root))) {
        let codex = kept.codex_worktree(root).is_some_and(|made| made == root);
        let from = claude_made_at(root).filter(|_| !codex);
        if !codex && from.is_none() {
            continue;
        }
        let project = checkout::checkouts(&home).next();
        let found = checkout::checkout_at(root);
        let holds = found.as_ref().is_some_and(|found| found.proof == checkout::Proof::Holds);
        // One of Claude Code's that is gone was of the repository it was made in.
        let of = found.or_else(|| checkout::checkouts(from?).next());
        // Claude Code puts one in the main checkout, which need not hold the folder:
        // that may be a worktree too.
        let one = match (&of, &project) {
            (Some(of), Some(project)) => of.same_repository(project),
            (None, Some(_)) if codex => None,
            // No repository: one a hook made for the folder itself.
            (of, None) if from.is_some_and(|from| key(from) == key(&home)) && of.as_ref().is_none_or(|of| of.common.is_none()) => None,
            _ => Some(false),
        };
        if one == Some(false) {
            continue;
        }
        let tree = spelled(&cwd, &shell, root);
        crate::agents::refuse_tonarius(&tree)?;
        // Claude Code removes a clean one on exit and makes it again by name.
        let gone = !codex && project.is_some() && !root.exists();
        if !gone && !(one == Some(true) && holds) {
            return Err(format!(
                "{cwd} is where a CLI puts the worktrees of the folder you work in, and Git does not confirm it as one: name the folder to \
                 use. If the project was moved, `git worktree repair <the worktree>`, run in the project, mends that"
            ));
        }
        return Ok(Some(tree));
    }
    Ok(None)
}

/// Whether `cwd`, where nothing is looked at, may be in a worktree of the caller's that
/// its folder is not in: it is where a CLI puts them, and that is in the folder or in
/// the accounts, or the folder or its repository is not looked at either.
fn may_be_own(cwd: &Path, folder: &Path) -> bool {
    let own = key(folder);
    let placed = |dir: &&Path| claude_made_at(dir).is_some() || checkout::codex_shaped(&dir.to_string_lossy());
    let places: Vec<&Path> = cwd.ancestors().filter(placed).filter(|dir| !within(&own, &key(dir))).collect();
    let in_accounts = |kept: Kept| kept.codex_worktree(cwd).is_some_and(|made| places.contains(&made));
    !places.is_empty()
        && (places.iter().any(|dir| claude_made_at(dir).is_some_and(|from| key(from) == own))
            || in_accounts(Kept::written())
            || in_accounts(Kept::now())
            || checkout::followed(folder)
                .map_or(true, |home| checkout::checkouts(&home).next().is_some_and(|project| project.proof == checkout::Proof::Away)))
}

/// The folder Claude Code made a worktree at `root` from, by its place alone.
fn claude_made_at(root: &Path) -> Option<&Path> {
    let from = root.ancestors().nth(3)?;
    (key(root.parent()?) == key(&from.join(".claude").join("worktrees"))).then_some(from)
}

/// `root`, a folder `shell` lies in, as `cwd` has it where no link is on its way:
/// `shell` is what `cwd` resolves to.
fn spelled(cwd: &str, shell: &Path, root: &Path) -> String {
    let below = shell.components().count() - root.components().count();
    let written = Path::new(cwd).ancestors().nth(below).and_then(Path::to_str);
    let plain = |written: &&str| checkout::plain_folder(Path::new(written)) && checkout::same_place_read(written, &root.to_string_lossy());
    written.filter(plain).map_or_else(|| root.to_string_lossy().into_owned(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::registry::register;
    use crate::agents::teardown::forget;
    use crate::provider::Provider;

    #[test]
    fn a_folder_lies_where_claude_code_puts_its_worktrees_by_its_place_alone() {
        let native = |p: &str| if cfg!(windows) { p.to_owned() } else { p.replace("E:\\", "/").replace('\\', "/") };
        let of = |tree: &str| claude_made_at(Path::new(&native(tree))).map(|from| from.to_str().unwrap().to_owned());
        assert_eq!(of(r"E:\p\.claude\worktrees\x"), Some(native(r"E:\p")));
        for not in [r"E:\p\.claude\worktrees", r"E:\p\.codex\worktrees\x", r"E:\p\.claude\worktrees-old\x", r"E:\p\.claude\worktrees\x\src"]
        {
            assert_eq!(of(not), None, "{not}");
        }
        assert_eq!(of(r"E:\p\.CLAUDE\worktrees\x").is_some(), cfg!(windows));
    }

    /// `sameFolder` counts, for a helper, only the sessions under it; a person's
    /// chat hears of every session in the folder.
    #[test]
    fn a_helper_hears_of_no_neighbor_past_its_own_subtree() {
        let dir = "C:\\nb-shared\\project";
        let bg = serde_json::json!({ "background": true });
        register("nb-top", Provider::Claude, dir, "C:\\acc\\anthropic\\one", None, true, serde_json::json!({}));
        register("nb-lead", Provider::Claude, dir, "C:\\acc\\anthropic\\one", Some("nb-top"), true, bg.clone());
        register("nb-mine", Provider::Claude, dir, "C:\\acc\\anthropic\\one", Some("nb-lead"), false, bg.clone());
        register("nb-sib", Provider::Claude, dir, "C:\\acc\\anthropic\\one", Some("nb-top"), false, bg.clone());
        register("nb-other", Provider::Claude, dir, "C:\\acc\\anthropic\\one", None, false, serde_json::json!({}));
        register("nb-theirs", Provider::Claude, dir, "C:\\acc\\anthropic\\one", Some("nb-other"), false, bg);
        let ids = ["nb-lead", "nb-mine", "nb-sib", "nb-theirs"];
        for id in ids {
            crate::background::take_up_for_test(id, dir, 1, &[], None);
        }
        let near = |caller: &str| count_neighbors(dir, caller, &[caller]);
        assert_eq!(near("nb-lead"), 1, "its own only");
        assert_eq!(near("nb-mine"), 0);
        assert_eq!(near("nb-top"), 4, "a person's chat hears of every one");
        for id in ids {
            crate::background::remove(id);
        }
        for id in ["nb-mine", "nb-lead", "nb-sib", "nb-theirs", "nb-other", "nb-top"] {
            forget(id);
        }
    }
}

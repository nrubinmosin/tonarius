//! What Tonarius lets an agent put into a session, as Tonarius's own admission and
//! not a judgment of the CLI's modes: no helper sits in a folder of Tonarius's or
//! one that holds it (`refuse_tonarius`), text is plain text (`plain_text`), and text
//! a CLI would read as a command goes only into the caller's own helpers
//! (`command_reach`). Whose a session is, and so what reaches it at all, is
//! the registry's (agents/registry.rs `is_descendant`, `authorize_send`).

use crate::agents::registry::{is_descendant, is_dev, reg};
use crate::checkout::{Checkout, Proof};
use std::path::Path;

/// The folders no helper works in, as they are now, each as `place` has it:
///
/// - Tonarius's data folder, inside it or above it: a helper there could edit
///   Tonarius's settings and what it keeps of its sessions;
/// - the accounts folder, inside it or above it: the accounts' sign-ins;
/// - an account elsewhere that a session known here is on, or inside it: Settings may
///   name another accounts folder while sessions go on in the former one;
/// - the Library's folder or inside it: its texts reach every session. Above it
///   is open, as a person may keep the Library in a project.
///
/// The accounts folder and the Library's go by the settings as they are now; while
/// those were never read, that is a reason too (`unread`).
pub(super) struct Kept {
    data: String,
    accounts: Option<String>,
    sessions: Vec<String>,
    library: Option<String>,
    unread: Option<String>,
}

impl Kept {
    pub(super) fn now() -> Kept {
        Kept::named(place)
    }

    /// The same as they are written, for a path that is not looked at.
    pub(super) fn written() -> Kept {
        Kept::named(key)
    }

    /// The same, each written as `place` is told to.
    fn named(place: impl Fn(&Path) -> String) -> Kept {
        let root = |configured: Option<&str>| {
            // None only where nothing is chosen and the system has no
            // Documents folder, or an environment's is not there.
            let volume = crate::core_volume::root();
            crate::accounts::accounts_root_for(configured, volume, crate::accounts::default_accounts_root).ok()
        };
        let data = place(&crate::paths::data_dir());
        // An environment keeps its accounts in its data folder, and its Library is
        // a working copy its helpers may edit: what they change there reaches This
        // PC only by the person's review (library/exchange).
        if crate::core_volume::root().is_some() {
            return Kept { data, accounts: root(None).map(|root| place(&root)), sessions: Vec::new(), library: None, unread: None };
        }
        match crate::settings::known() {
            Ok(settings) => {
                let accounts = root(settings.accounts_root.as_deref());
                let root = accounts.as_deref().map(key);
                let mut sessions = crate::agents::account_paths_of_sessions();
                // Those in the accounts folder are closed with it, and take no look.
                sessions.retain(|path| path.is_absolute() && !root.as_deref().is_some_and(|root| within(&key(path), root)));
                sessions.sort();
                sessions.dedup();
                Kept {
                    data,
                    accounts: accounts.as_deref().map(&place),
                    sessions: sessions.iter().map(|path| place(path)).collect(),
                    library: Some(place(&crate::library::root_by(&settings))),
                    unread: None,
                }
            }
            Err(why) => Kept { data, accounts: None, sessions: Vec::new(), library: None, unread: Some(why) },
        }
    }

    /// The same without their drives.
    fn without_drives(&self) -> Kept {
        let bare = |kept: &String| if kept.as_bytes().get(1) == Some(&b':') { kept[2..].to_owned() } else { kept.clone() };
        Kept {
            data: bare(&self.data),
            accounts: self.accounts.as_ref().map(bare),
            sessions: self.sessions.iter().map(bare).collect(),
            library: self.library.as_ref().map(bare),
            unread: self.unread.clone(),
        }
    }

    /// `why` for a repository named by a path with a root and no drive, as WSL or a
    /// container names one (`checkout::onward`): `\mnt\d\` and `\d\` are read as the drive
    /// `d:`, and the path as it is may be on any.
    fn why_on_any_drive(&self, at: &str) -> Option<String> {
        let mut drives = [Some(at), at.strip_prefix(r"\mnt")].into_iter().flatten().filter_map(|path| {
            let path = path.strip_prefix('\\')?;
            let (drive, below) = path.split_once('\\').unwrap_or((path, ""));
            let letter = drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic();
            letter.then(|| format!(r"{drive}:\{below}").trim_end_matches('\\').to_owned())
        });
        drives.find_map(|at| self.why(&at, false)).or_else(|| self.without_drives().why(at, false))
    }

    /// Why no helper works at `at`, a `place`, said after the folder's name; None
    /// where one may. Which folder it is is said by its kind alone: the caller is
    /// not told where it or an account in it is. `codex`: it lies in a worktree
    /// Codex made, which the accounts folder does not close for being in it, nor
    /// does the data folder where that holds the accounts.
    fn why(&self, at: &str, codex: bool) -> Option<String> {
        let accounts = self.accounts.as_deref();
        let open = |root: &str| codex && within(at, root) && accounts.is_some_and(|accounts| within(accounts, root));
        let closed = |root: &str| within_or_above(at, root) && !open(root);
        if closed(&self.data) {
            return Some(
                "holds or is inside Tonarius's own folder (its settings, logs and the CLIs it runs): no helper works there".into(),
            );
        }
        if let Some(why) = &self.unread {
            return Some(format!("cannot be told from Tonarius's accounts and Library folders: {why}"));
        }
        if accounts.is_some_and(closed) {
            return Some(
                "holds or is inside Tonarius's accounts folder (its accounts' sign-ins and settings): no helper works there".into(),
            );
        }
        if !codex && self.sessions.iter().any(|account| within(at, account)) {
            return Some(
                "is or is inside the folder of an account that sessions are still on, outside Tonarius's accounts folder (its sign-in and \
                 settings): no helper works there"
                    .into(),
            );
        }
        self.library.as_deref().is_some_and(|library| within(at, library)).then(|| {
            "is or is inside Tonarius's Library folder (the skills and instructions its sessions get): no helper works there. A change to \
             the Library is proposed with tonarius_library_propose"
                .into()
        })
    }

    /// Which of these folders `at`, a `place`, is or is in. `test`: the data folder is
    /// the test build's.
    fn holds(&self, at: &str, test: bool) -> Option<String> {
        let in_any = |roots: &[String]| roots.iter().any(|root| within(at, root));
        if !test && within(at, &self.data) {
            return Some("is in Tonarius's own folder".into());
        }
        if let Some(why) = &self.unread {
            return Some(format!("cannot be told from Tonarius's accounts and Library folders: {why}"));
        }
        if in_any(self.accounts.as_slice()) || in_any(&self.sessions) {
            return Some("is in the accounts folder".into());
        }
        in_any(self.library.as_slice()).then(|| "is in the Library's folder".into())
    }

    /// The folder Codex puts a worktree in that `real`, a resolved path, is or lies
    /// in, by its place alone: `<accounts>/openai/<account>/worktrees/<4 hex>/<repo>`
    /// (`CODEX_HOME` is the account), or in such an account elsewhere that sessions are
    /// on. Whether one is there, Git says.
    pub(super) fn codex_worktree<'a>(&self, real: &'a Path) -> Option<&'a Path> {
        let of_codex = |account: &Path| {
            let Some((provider, root)) = account.parent().and_then(|provider| Some((provider, provider.parent()?))) else { return false };
            key(provider) == key(&root.join(crate::provider::Provider::Codex.accounts_dir()))
                && (self.accounts.as_ref() == Some(&key(root)) || self.sessions.contains(&key(account)))
        };
        if real.components().any(|part| part == std::path::Component::ParentDir) {
            return None;
        }
        real.ancestors().find(|dir| {
            let mut up = dir.ancestors().skip(2);
            let (worktrees, account) = (up.next(), up.next());
            crate::checkout::codex_shaped(&dir.to_string_lossy())
                && worktrees.zip(account).is_some_and(|(w, a)| key(w) == key(&a.join("worktrees")) && of_codex(a))
        })
    }

    /// Why no helper works in `found`, for where it writes: the folder its `.git`
    /// names, the repository, and the project that has it as its `.git`. Whether the
    /// rest of its registration holds makes no difference.
    fn why_of(&self, found: &Checkout) -> Option<String> {
        let project = found.common.as_deref().filter(|common| common.file_name().is_some_and(|name| name == ".git")).and_then(Path::parent);
        let mut stores = found.git.as_deref().into_iter().chain(found.common.as_deref()).chain(project);
        stores.find_map(|store| {
            if crate::checkout::names_a_device(store) {
                return Some("is named as a device, which Tonarius cannot compare with its own folders: no helper works there".into());
            }
            let at = key(store);
            let why = |kept: &Kept| {
                if cfg!(windows) && at.starts_with('\\') && !at.starts_with(r"\\") {
                    return kept.why_on_any_drive(&at);
                }
                kept.why(&at, false)
            };
            // Not looked at, it is written as it is; so are Tonarius's folders then.
            why(self).or_else(|| (found.proof == Proof::Away).then(|| why(&Kept::written())).flatten())
        })
    }
}

/// The refusal of a folder no helper works in, as a spawn there, `tonarius_account_get`
/// about one and a helper's turn about to start in one say it: an accounts or
/// Library folder chosen since the helper was spawned counts from its next turn.
///
/// The folder is judged first, before anything in it, a `.git` too, is read, and then
/// the repository of every checkout it lies in that has it elsewhere, whatever its path
/// (`checkout::checkouts`): a worktree writes into its repository. To refuse, what
/// its files name is enough, and so is a file of them that says something nobody
/// here can read. A worktree Codex made lies in an account, and is
/// judged by its repository instead of by the accounts folder. That takes its
/// exact place and Git's whole registration, from both sides, so an agent in one
/// that rewrites its `.git` opens no folder but the one it is in. The repository
/// itself is never such an exception: one in the accounts, a clone inside a
/// worktree of Codex's too, is closed.
pub(crate) fn refuse_tonarius(dir: &str) -> Result<(), String> {
    let kept = Kept::now();
    let real = crate::library::resolved(Path::new(dir));
    let at = key(&real);
    let codex = kept.codex_worktree(&real);
    if let Some(why) = kept.why(&at, codex.is_some()) {
        return Err(format!("{dir} {why}"));
    }
    let mut proof = None;
    for found in crate::checkout::checkouts(&real).filter(|found| found.proof != Proof::Own) {
        // Git named that folder and not the caller, who is not told its path.
        if let Some(why) = kept.why_of(&found) {
            return Err(format!("{dir} belongs to a repository that {why}"));
        }
        if found.proof == Proof::Unread {
            return Err(format!(
                "{dir} lies in a checkout whose Git file (its .git, or the commondir of its repository's record) cannot be read as Git \
                 reads it, so Tonarius cannot tell which repository work there goes into: no helper works there"
            ));
        }
        if codex.is_some_and(|root| key(&found.root) == key(root)) {
            proof = Some(found.proof);
        }
    }
    if codex.is_none() || proof == Some(Proof::Holds) {
        return Ok(());
    }
    let why = kept.why(&at, false).unwrap_or_default();
    Err(if proof == Some(Proof::Away) {
        format!("{dir} {why}. Its repository is on a share or a drive that is not there, or named by another system's path, where Tonarius does not look, so it cannot be told to be a worktree Codex made")
    } else {
        format!("{dir} {why}. Git does not confirm it as a worktree Codex made. If its account was renamed or moved, `git worktree repair`, run in the worktree, mends that")
    })
}

/// Which of Tonarius's folders `dir` is or is in, said after its name: the folders it
/// makes for chats go in none of them (temp_folders.rs), as nothing an agent works
/// on does. The test build's own folder is left out: its accounts are in it, and so
/// is what goes beside them.
pub(crate) fn inside_tonarius(dir: &Path) -> Option<String> {
    Kept::now().holds(&place(dir), crate::paths::is_test())
}

/// Tonarius's own folders as they are now, each a `place`, with what is said of a folder
/// that holds it: the deletion of one would take them along (temp_folders.rs). An error
/// while it cannot be told where they are.
pub(crate) fn own_places() -> Result<Vec<(String, &'static str)>, String> {
    let Kept { data, accounts, sessions, library, unread } = Kept::now();
    if let Some(why) = unread {
        return Err(format!("it cannot be told whether Tonarius's accounts or Library are in it: {why}"));
    }
    let mut places = vec![(data, "Tonarius's own folder is in this folder, so it stays.")];
    places.extend(accounts.map(|at| (at, "The accounts folder is in this folder, so it stays. Choose another for the accounts first.")));
    places.extend(sessions.into_iter().map(|at| (at, "An account that sessions are still on is in this folder, so it stays.")));
    places.extend(library.map(|at| (at, "The Library is in this folder, so it stays. Choose another folder for the Library first.")));
    Ok(places)
}

/// `place` for what compares paths with `within` outside the checks here.
pub(crate) fn place_key(path: &Path) -> String {
    key(path)
}

/// The refusal of the project the worktree `dir` belongs to, where no Git
/// registration is left to tell it by (`checkout::project_of`). The caller is not
/// told its path.
pub(super) fn refuse_project(dir: &str, project: &str) -> Result<(), String> {
    let why = Kept::now().why(&place(Path::new(project)), false);
    why.map_or(Ok(()), |why| Err(format!("{dir} is a worktree of a project that {why}")))
}

/// A folder as the checks here compare it: resolved (links followed, short names
/// written out) as far as the path exists, the rest put back on, as
/// `library::resolved` has it. So one whose drive is away is compared as it is
/// written, without the verbatim prefix a resolved one has on Windows.
fn place(folder: &Path) -> String {
    key(&crate::library::resolved(folder))
}

/// How a path that is already resolved is compared.
pub(super) fn key(resolved: &Path) -> String {
    plain(crate::paths::path_key(&resolved.to_string_lossy()))
}

/// A `path_key` without Windows' verbatim prefix.
fn plain(key: String) -> String {
    if !cfg!(windows) {
        return key;
    }
    match key.strip_prefix(r"\\?\unc\") {
        Some(share) => format!(r"\\{share}"),
        None => key.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(key),
    }
}

/// Two `place`s: one is the other or inside it.
fn within_or_above(a: &str, b: &str) -> bool {
    within(a, b) || within(b, a)
}

/// `inner` is `outer` or inside it. A Unix root's key is empty, and holds
/// everything.
pub(crate) fn within(inner: &str, outer: &str) -> bool {
    outer.is_empty() || inner == outer || inner.strip_prefix(outer).is_some_and(|r| r.starts_with(std::path::MAIN_SEPARATOR))
}

/// Whether `id` is one of the caller's helpers, directly or through one.
pub(super) fn owns(caller: &str, id: &str) -> bool {
    is_descendant(&reg().lock().unwrap_or_else(|e| e.into_inner()), caller, id)
}

/// The first non-blank character a CLI's composer reads as a command rather
/// than a prompt: `/` (slash commands; Codex's `/permissions` switches its
/// sandbox with no dialog) and `!` (shell mode: the command runs as the user,
/// outside the model and its sandbox), in both CLIs. Claude Code 2.1.318 has
/// no `#` shortcut (its hints: `!`, `/`, `@` for file paths, `?` for help).
pub(crate) fn command_prefix(text: &str) -> Option<char> {
    text.trim_start().chars().next().filter(|c| matches!(c, '/' | '!'))
}

/// Text sent to a session is a prompt for its model. One the CLI would take as
/// a command goes only into the caller's own helpers, or from the dev caller;
/// it is refused, not escaped, as no escape is known to hold in both CLIs.
/// Into a chat's terminal, or another's helper, it never goes: the chats there
/// are the person's, and what runs in another's helper is its owner's.
pub(super) fn command_reach(text: &str, dev: bool, own: bool) -> Result<(), String> {
    let Some(c) = command_prefix(text) else { return Ok(()) };
    if dev || own {
        return Ok(());
    }
    let what = if c == '/' { "a slash command" } else { "shell mode, a command run as the user" };
    Err(format!(
        "text starting with \"{c}\" is {what} to the CLI, not a prompt: it goes only into your own helpers. Start the \
         text with something else"
    ))
}

/// `command_reach` for a caller and a target as they stand now: checked when
/// text is taken and again when it is typed, held text and resumes included.
pub(crate) fn command_reach_now(caller: &str, id: &str, text: &str) -> Result<(), String> {
    if command_prefix(text).is_none() {
        return Ok(());
    }
    command_reach(text, is_dev(caller), owns(caller, id))
}

/// Text an agent sends, refused if it holds what a terminal takes as keys:
/// Esc (and so any escape sequence, the end of a bracketed paste among them),
/// other C0 and C1 controls, DEL. Line breaks and tabs are text.
pub(super) fn plain_text(text: &str) -> Result<(), String> {
    match text.chars().find(|&c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        Some(c) => Err(format!("the text holds control character U+{:04X}, which a terminal takes as a key; send plain text", c as u32)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkout::register_linked;

    #[test]
    fn no_helper_works_in_tonarius_own_folder_or_above_it() {
        let sep = std::path::MAIN_SEPARATOR;
        let k = |p: &str| crate::paths::path_key(&p.replace('/', &sep.to_string()));
        let data = k("/apps/tonarius");
        assert!(within_or_above(&data, &data));
        assert!(within_or_above(&k("/apps/tonarius/accounts/x"), &data), "inside");
        assert!(within_or_above(&k("/apps"), &data), "above: it holds Tonarius's folder");
        assert!(within_or_above(&k("/"), &data), "the root holds everything");
        assert!(!within_or_above(&k("/apps/tonarius-test"), &data), "a sibling whose name starts the same");
        assert!(!within_or_above(&k("/projects/x"), &data));
        assert!(why(&crate::paths::data_dir().join("sub")).contains("own folder"));
        assert_eq!(why(&std::env::temp_dir().join("tonarius-some-project")), "");
    }

    /// A chat in a temporary folder is a chat like any other: its helpers work where it
    /// does, by default in its folder.
    #[test]
    fn helpers_work_in_temporary_folders_as_anywhere() {
        let at = Outside::new("temporary-folders");
        let accounts = at.path("work/cli-accounts");
        for place in [
            crate::temp_folders::place_beside(Some(&accounts), Err("no Documents".into())).unwrap(),
            crate::temp_folders::place_beside(None, Ok(accounts.clone())).unwrap(),
        ] {
            assert_eq!(inside_tonarius(&place), None, "{}", place.display());
            let folder = place.join("chat-2027-01-02-0a1b2c");
            std::fs::create_dir_all(folder.join("notes")).unwrap();
            for dir in [&place, &folder, &folder.join("notes")] {
                assert_eq!(why(dir), "");
            }
        }
        // It writes to others, here and in an environment, and is written to.
        use crate::agents::registry::{authorize_send, authorize_view, register};
        use crate::agents::teardown::forget;
        use crate::provider::Provider;
        let account = accounts.join("anthropic").join("quill");
        let start = |id: &str, folder: &str, parent: Option<&str>| {
            register(id, Provider::Claude, folder, account.to_str().unwrap(), parent, true, serde_json::json!({}))
        };
        let here = at.path("work/tonarius-temp/chat-2027-01-02-0a1b2c");
        for (i, folder) in [here.to_str().unwrap(), "/home/agent/projects/tonarius-temp/chat-2027-01-02-0a1b2c"].into_iter().enumerate() {
            let [chat, other, helper] = ["chat", "other", "helper"].map(|who| format!("temporary-folder-{who}-{i}"));
            assert!(start(&chat, folder, None).is_some(), "it has Tonarius's tools");
            start(&other, at.path("work/project").to_str().unwrap(), None);
            start(&helper, folder, Some(&chat));
            for (from, to) in [(&chat, &other), (&other, &chat), (&chat, &helper)] {
                assert!(authorize_send(from, to).is_ok() && authorize_view(from, to).is_ok(), "{from} to {to}");
            }
            for id in [&helper, &other, &chat] {
                forget(id);
            }
        }
        // And where a helper could not work, none is made.
        for (inside, which) in [
            (crate::paths::data_dir().join("tonarius-temp"), "own folder"),
            (accounts.join("tonarius-temp"), "accounts folder"),
            (at.path("work/library/tonarius-temp"), "Library's folder"),
        ] {
            let holds = Kept::now().holds(&place(&inside), false);
            assert!(holds.as_deref().is_some_and(|why| why.contains(which)), "{}: {holds:?}", inside.display());
        }
    }

    /// Accounts and a Library kept outside the data folder, in a folder of
    /// this test's: `work/cli-accounts` and `work/library`.
    struct Outside {
        own: crate::settings::OwnSettings,
        dir: tempfile::TempDir,
    }

    impl Outside {
        fn new(name: &str) -> Outside {
            let at = Outside { own: crate::settings::OwnSettings::new(name, None), dir: tempfile::tempdir().unwrap() };
            for folder in ["work/cli-accounts/anthropic/orchid", "work/library/skills/review", "work/drafts/project", "work/library-old"] {
                std::fs::create_dir_all(at.path(folder)).unwrap();
            }
            at.keep(&at.path("work/cli-accounts"), &at.path("work/library"));
            at
        }

        fn path(&self, below: &str) -> std::path::PathBuf {
            below.split('/').fold(self.dir.path().to_path_buf(), |path, part| path.join(part))
        }

        /// The roots, as Settings saves them.
        fn keep(&self, accounts: &Path, library: &Path) {
            self.own.write(&serde_json::json!({ "accountsRoot": accounts, "library": { "source": library } }).to_string());
        }
    }

    fn why(folder: &Path) -> String {
        refuse_tonarius(folder.to_str().unwrap()).err().unwrap_or_default()
    }

    const ACCOUNTS: &str = "accounts folder";
    const LIBRARY: &str = "Library folder";

    #[test]
    fn no_helper_works_in_the_accounts_or_the_library_kept_elsewhere() {
        let at = Outside::new("kept-elsewhere");
        for folder in ["work/cli-accounts", "work/cli-accounts/anthropic/orchid", "work/cli-accounts/not/there/yet", "work"] {
            let said = why(&at.path(folder));
            assert!(said.contains(ACCOUNTS), "{folder}: {said}");
        }
        assert!(why(at.dir.path()).contains(ACCOUNTS), "further above");
        for folder in ["work/library", "work/library/skills/review", "work/library/new"] {
            let said = why(&at.path(folder));
            assert!(said.contains(LIBRARY), "{folder}: {said}");
        }
        for folder in ["work/drafts", "work/drafts/project", "work/library-old", "work/cli-accounts-old"] {
            assert_eq!(why(&at.path(folder)), "", "{folder} is a neighbor");
        }
        // A project may hold the Library, and its other folders stay open.
        at.keep(&at.path("work/cli-accounts"), &at.path("work/drafts/project/library"));
        assert_eq!(why(&at.path("work/drafts/project")), "");
        assert_eq!(why(&at.path("work/drafts/project/src")), "");
        assert!(why(&at.path("work/drafts/project/library")).contains(LIBRARY));
    }

    #[test]
    fn the_kept_folders_are_known_through_links() {
        use crate::checkout::link_dir;
        let at = Outside::new("kept-links");
        let alias = at.path("links/alias");
        std::fs::create_dir(at.path("links")).unwrap();
        for (to, kind) in [("work/cli-accounts/anthropic", ACCOUNTS), ("work", ACCOUNTS), ("work/library/skills", LIBRARY)] {
            link_dir(&alias, &at.path(to));
            let said = why(&alias);
            assert!(said.contains(kind), "a link to {to}: {said}");
            assert!(!said.contains(at.path(to).to_str().unwrap()), "where the link leads is not said: {said}");
            // In `work` itself, a neighbor of both.
            assert_eq!(why(&alias.join("new")).contains(kind), to != "work", "below a link to {to}");
            unlink(&alias);
        }
        // The roots themselves named by a link.
        link_dir(&alias, &at.path("work"));
        at.keep(&alias.join("cli-accounts"), &alias.join("library"));
        assert!(why(&at.path("work/cli-accounts/anthropic")).contains(ACCOUNTS));
        assert!(why(&at.path("work/library/skills")).contains(LIBRARY));
        assert_eq!(why(&at.path("work/drafts/project")), "");
        unlink(&alias);
    }

    fn unlink(link: &Path) {
        #[cfg(windows)]
        std::fs::remove_dir(link).unwrap();
        #[cfg(not(windows))]
        std::fs::remove_file(link).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn the_kept_folders_are_known_in_any_case_and_by_their_short_names() {
        let at = Outside::new("kept-spelled");
        let spelled = |below: &str, kind: &str| {
            let path = at.path(below);
            let text = path.to_str().unwrap();
            for other in [text.to_uppercase(), text.to_lowercase(), text.replace('\\', "/")] {
                let said = why(Path::new(&other));
                assert!(said.contains(kind), "{other}: {said}");
            }
        };
        spelled("work/cli-accounts/anthropic", ACCOUNTS);
        spelled("work/library/skills", LIBRARY);
        for (long, kind) in [("work/cli-accounts of mine", ACCOUNTS), ("work/library of mine", LIBRARY)] {
            let long = at.path(long);
            std::fs::create_dir_all(long.join("sub")).unwrap();
            let Some(short) = crate::checkout::short_alias(&long) else { continue };
            let other = at.path("work/other");
            // The folder by its short name, then the root by its.
            for (root, folder) in [(&long, &short), (&short, &long)] {
                let (accounts, library) = if kind == ACCOUNTS { (root, &other) } else { (&other, root) };
                at.keep(accounts, library);
                assert!(why(folder).contains(kind), "{}", folder.display());
                assert!(why(&folder.join("sub")).contains(kind), "{}", folder.display());
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn another_case_is_another_folder_where_the_system_has_it_so() {
        let at = Outside::new("kept-case");
        if at.path("WORK").exists() {
            return;
        }
        assert_eq!(why(&at.path("work/Cli-accounts")), "");
    }

    /// A letter no drive has; None, said aloud, where all are taken.
    #[cfg(windows)]
    fn free_drive() -> Option<char> {
        let free = ('D'..='Z').rev().find(|drive| !Path::new(&format!(r"{drive}:\")).exists());
        if free.is_none() {
            let _ = std::io::Write::write_all(&mut std::io::stderr(), b"NOT CHECKED: no drive letter is free\n");
        }
        free
    }

    /// Its drive unplugged, a root cannot be resolved: it counts as it is written.
    #[test]
    fn a_root_that_is_away_still_keeps_its_folders() {
        let at = Outside::new("kept-away");
        #[cfg(windows)]
        let away = {
            let Some(drive) = free_drive() else { return };
            std::path::PathBuf::from(format!(r"{drive}:\work"))
        };
        #[cfg(not(windows))]
        let away = std::path::PathBuf::from("/not-mounted-for-this-test/work");
        at.keep(&away.join("cli-accounts"), &away.join("library"));
        assert!(why(&away.join("cli-accounts").join("anthropic")).contains(ACCOUNTS));
        assert!(why(&away).contains(ACCOUNTS));
        assert!(why(&away.join("library").join("skills")).contains(LIBRARY));
        assert_eq!(why(&away.join("temp")), "");
        #[cfg(windows)]
        {
            let other = away.join("cli-accounts").to_str().unwrap().to_uppercase().replace('\\', "/");
            assert!(why(Path::new(&other)).contains(ACCOUNTS), "{other}");
            assert_eq!(plain(r"\\?\x:\work".into()), r"x:\work", "one resolved as its drive came back is the same place");
            assert_eq!(plain(r"\\?\unc\box\share\work".into()), r"\\box\share\work");
        }
    }

    #[test]
    fn the_kept_folders_are_the_ones_the_settings_name_now() {
        let at = Outside::new("kept-moved");
        let (accounts, library) = (at.path("work/cli-accounts"), at.path("work/library"));
        let (next_accounts, next_library) = (at.path("next/accounts"), at.path("next/library"));
        for (now, then) in
            [((&accounts, &library), (&next_accounts, &next_library)), ((&next_accounts, &next_library), (&accounts, &library))]
        {
            at.keep(now.0, now.1);
            assert!(why(now.0).contains(ACCOUNTS) && why(now.1).contains(LIBRARY));
            assert_eq!((why(then.0), why(then.1)), (String::new(), String::new()));
        }
        // None chosen: the Library is in the data folder.
        at.own.write("{}");
        assert!(why(&at.own.dir.join("library")).contains(LIBRARY));
    }

    #[test]
    fn settings_never_read_leave_no_folder_open() {
        let own = crate::settings::OwnSettings::new("kept-unread", Some(crate::settings::OwnSettings::CUT));
        let project = tempfile::tempdir().unwrap();
        assert!(why(project.path()).contains(crate::settings::UNREAD));
        own.write("{}");
        assert_eq!(why(project.path()), "");
    }

    /// Its accounts are in its data folder; its Library is its helpers' to edit.
    #[test]
    fn an_environments_working_copy_of_the_library_is_open() {
        let volume = tempfile::tempdir().unwrap();
        let skill = volume.path().join("library").join("skills");
        std::fs::create_dir_all(&skill).unwrap();
        crate::core_volume::as_guest(volume.path(), || assert_eq!(why(&skill), ""));
    }

    /// The repository's folder comes from Git, not from the caller.
    fn refused_for_its_project(folder: &Path, kind: &str) {
        let said = why(folder);
        assert!(said.contains(" belongs to a repository that ") && said.contains(kind), "{}: {said}", folder.display());
        assert!(!said.contains("hidden"), "{said}");
    }

    #[test]
    fn a_linked_worktree_is_judged_by_its_repository_wherever_it_lies() {
        let at = Outside::new("kept-linked");
        for (repo, kind) in [("work/cli-accounts/anthropic/orchid/hidden", ACCOUNTS), ("work/library/hidden", LIBRARY)] {
            let repo = at.path(repo);
            // Claude Code's, Codex's on an account elsewhere, and an agent's own.
            for (id, tree) in
                [("c", "work/drafts/project/.claude/worktrees/c"), ("x", "elsewhere/worktrees/0a1b/project"), ("a", "work/drafts/tree")]
            {
                let tree = at.path(tree);
                register_linked(&repo, &tree, id);
                refused_for_its_project(&tree, kind);
                std::fs::create_dir_all(tree.join("src")).unwrap();
                refused_for_its_project(&tree.join("src"), kind);
                refused_for_its_project(&tree.join("not/there/yet"), kind);
                // A repository of its own in it, as a submodule is.
                std::fs::create_dir_all(tree.join("vendor/.git")).unwrap();
                refused_for_its_project(&tree.join("vendor"), kind);
                // By a link to the worktree, and with the repository named through one.
                let (to_tree, to_repo) = (at.path("to-tree"), at.path("to-repo"));
                crate::checkout::link_dir(&to_tree, &tree);
                crate::checkout::link_dir(&to_repo, &repo);
                refused_for_its_project(&to_tree, kind);
                let marker = std::fs::read_to_string(tree.join(".git")).unwrap();
                std::fs::write(tree.join(".git"), format!("gitdir: {}\n", to_repo.join(".git/worktrees").join(id).display())).unwrap();
                refused_for_its_project(&tree, kind);
                std::fs::write(tree.join(".git"), marker).unwrap();
                unlink(&to_tree);
                unlink(&to_repo);
                // To refuse, the rest of the registration need not hold.
                let record = repo.join(".git/worktrees").join(id);
                std::fs::write(record.join("gitdir"), "elsewhere/.git\n").unwrap();
                refused_for_its_project(&tree, kind);
                std::fs::remove_dir_all(&record).unwrap();
                refused_for_its_project(&tree, kind);
                // An open folder whose `commondir` leads there.
                let open = at.path("elsewhere/record");
                std::fs::create_dir_all(&open).unwrap();
                std::fs::write(open.join("commondir"), format!("{}\n", repo.join(".git").display())).unwrap();
                std::fs::write(tree.join(".git"), format!("gitdir: {}\n", open.display())).unwrap();
                refused_for_its_project(&tree, kind);
                std::fs::write(tree.join(".git"), "gitdir: nowhere\n").unwrap();
                assert_eq!(why(&tree), "");
                std::fs::remove_dir_all(&tree).unwrap();
            }
            std::fs::remove_dir_all(&repo).unwrap();
        }
        let tree = at.path("work/drafts/tree");
        register_linked(&at.path("work/drafts/project"), &tree, "open");
        assert_eq!(why(&tree), "", "of an open project");
        // One that is gone is known by where it was alone.
        let project = at.path("work/cli-accounts/anthropic/orchid/hidden");
        let said = refuse_project("the-worktree", project.to_str().unwrap()).unwrap_err();
        assert!(said.starts_with("the-worktree is a worktree of a project that") && said.contains(ACCOUNTS), "{said}");
        assert!(!said.contains("hidden"), "{said}");
        assert_eq!(refuse_project("the-worktree", at.path("work/drafts/project").to_str().unwrap()), Ok(()));
    }

    /// Where Codex puts them: in the account, `<4 hex>/<repo>` below `worktrees`.
    const CODEX: &str = "work/cli-accounts/openai/orchid/worktrees/0a1b/project";

    #[test]
    fn a_worktree_codex_made_in_an_account_is_judged_by_its_project() {
        let at = Outside::new("kept-codex");
        let (project, tree) = (at.path("work/drafts/project"), at.path(CODEX));
        register_linked(&project, &tree, "0a1b");
        std::fs::create_dir(tree.join("src")).unwrap();
        assert_eq!((why(&tree), why(&tree.join("src"))), (String::new(), String::new()));
        // Claude Code's in it, as a chat in it makes one.
        let inner = tree.join(".claude/worktrees/c");
        register_linked(&project, &inner, "c");
        assert_eq!(why(&inner), "");

        // Everything else of the account, a folder that only looks like one
        // included, whether or not it is registered.
        let account = "work/cli-accounts/openai/orchid";
        for closed in ["", "/worktrees", "/worktrees/0a1b", "/sessions", "/worktrees/0a1b/other", "/worktrees/0a1b/not-there"] {
            let folder = at.path(&format!("{account}{closed}"));
            if !closed.ends_with("not-there") {
                std::fs::create_dir_all(&folder).unwrap();
            }
            assert!(why(&folder).contains(ACCOUNTS), "{closed}: {}", why(&folder));
        }
        for (id, lookalike) in [
            "work/cli-accounts/openai/orchid/worktrees/0a1bc/project",
            "work/cli-accounts/openai/orchid/worktrees/0a1g/project",
            "work/cli-accounts/openai/orchid/sessions/0a1b/project",
            "work/cli-accounts/openai/orchid/old/worktrees/0a1b/project",
            "work/cli-accounts/openai/worktrees/0a1b/project",
            "work/cli-accounts/anthropic/orchid/worktrees/0a1b/project",
            "work/cli-accounts/anthropic/orchid/.claude/worktrees/project",
        ]
        .into_iter()
        .enumerate()
        {
            let folder = at.path(lookalike);
            register_linked(&project, &folder, &format!("like-{id}"));
            assert!(why(&folder).contains(ACCOUNTS), "{lookalike}: {}", why(&folder));
        }
        // By a link it is the folder it leads to.
        let alias = at.path("alias");
        crate::checkout::link_dir(&alias, &at.path(account));
        assert_eq!(why(&alias.join("worktrees/0a1b/project")), "");
        assert!(why(&alias.join("worktrees/0a1b")).contains(ACCOUNTS));
        unlink(&alias);

        // Its project closed since.
        at.keep(&at.path("work/cli-accounts"), &project);
        refused_by_library(&tree);
        at.keep(&at.path("work/cli-accounts"), &tree.join("library"));
        assert_eq!(why(&tree), "", "it holds the Library, as a project may");
        assert!(why(&tree.join("library")).contains(LIBRARY));
    }

    fn refused_by_library(tree: &Path) {
        let said = why(tree);
        assert!(said.contains(" belongs to a repository that ") && said.contains(LIBRARY), "{said}");
    }

    /// A repository's own Git folder, a bare one's, and one kept elsewhere, as
    /// Git keeps a submodule's too: each as Git itself lays it out.
    #[test]
    fn a_worktree_is_judged_by_its_repository_in_every_layout_of_git() {
        let at = Outside::new("kept-layouts");
        for (n, (kind, bare)) in [("main", None), ("bare.git", Some(true)), ("kept", Some(false)), ("super/.git/modules/sub", Some(false))]
            .into_iter()
            .enumerate()
        {
            for (root, closed) in [("work/drafts", false), ("work/library", true), ("work/cli-accounts/anthropic/orchid", true)] {
                let main = at.path(&if bare.is_none() { format!("{root}/{kind}") } else { format!("work/drafts/main-{n}-{}", root.len()) });
                let store = at.path(&format!("{root}/{kind}"));
                // One where Codex puts it, one of an agent's own.
                for (own, tree) in [CODEX, "work/drafts/tree"].into_iter().enumerate() {
                    let (main, tree) = (main.with_extension(format!("{own}")), at.path(tree));
                    let store = store.with_extension(format!("{own}"));
                    if !crate::checkout::git_worktree(&main, bare.map(|bare| (store.as_path(), bare)), &tree) {
                        return;
                    }
                    let said = why(&tree);
                    if closed {
                        let of = if root == "work/library" { LIBRARY } else { ACCOUNTS };
                        assert!(said.contains(" belongs to a repository that ") && said.contains(of), "{kind} in {root}: {said}");
                    } else {
                        assert_eq!(said, "", "{kind} in {root}");
                        std::fs::create_dir(tree.join("src")).unwrap();
                        assert_eq!(why(&tree.join("src")), "", "{kind} in {root}");
                        // Git's record of it gone: open only where nothing has to be shown.
                        let named = std::fs::read_to_string(tree.join(".git")).unwrap();
                        let record = Path::new(named.trim().strip_prefix("gitdir: ").unwrap());
                        std::fs::remove_file(record.join("gitdir")).unwrap();
                        assert_eq!(why(&tree).contains("Git does not confirm it"), own == 0, "{kind}: {}", why(&tree));
                    }
                    std::fs::remove_dir_all(&tree).unwrap();
                }
            }
        }
    }

    /// Nothing is looked at there, so its path as it is written decides.
    #[test]
    fn a_repository_that_is_away_is_judged_by_its_written_path() {
        let at = Outside::new("kept-store-away");
        let away = if cfg!(windows) { r"\\tonarius-no-such-host\share" } else { "/net/tonarius-no-such-host" };
        let away = Path::new(away);
        let (codex, tree) = (at.path(CODEX), at.path("work/drafts/tree"));
        let record = |repo: &str| format!("gitdir: {}\n", away.join(repo).join(".git").join("worktrees").join("t").display());
        for folder in [&codex, &tree] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join(".git"), record("project")).unwrap();
        }
        assert_eq!(why(&tree), "");
        let said = why(&codex);
        assert!(said.contains(ACCOUNTS) && said.contains("on a share or a drive that is not there"), "{said}");
        assert!(!said.contains("Git does not confirm") && !said.contains("no-such-host"), "{said}");
        #[cfg(windows)]
        {
            // The Library on a drive that is unplugged, and a repository in it.
            let Some(drive) = free_drive() else { return };
            at.keep(&at.path("work/cli-accounts"), Path::new(&format!(r"{drive}:\library")));
            std::fs::write(tree.join(".git"), format!("gitdir: {drive}:/library/project/.git/worktrees/t\n")).unwrap();
            refused_by_library(&tree);
            std::fs::write(tree.join(".git"), "gitdir: //?/GLOBALROOT/Device/HarddiskVolume1/p/.git/worktrees/t\n").unwrap();
            assert!(why(&tree).contains("named as a device"), "{}", why(&tree));
        }
    }

    /// What a Git file says that cannot be read here closes the folder; one that says
    /// nothing Git would take does not.
    #[test]
    fn a_folder_whose_git_file_cannot_be_read_is_closed() {
        let at = Outside::new("kept-unread");
        let (project, tree) = (at.path("work/drafts/project"), at.path("work/drafts/tree"));
        register_linked(&project, &tree, "t");
        std::fs::create_dir(tree.join("src")).unwrap();
        let (marker, common) = (tree.join(".git"), project.join(".git/worktrees/t/commondir"));
        let long = |text: &str| [text.as_bytes(), b"\0", &vec![b' '; 1 << 20]].concat();
        let library = at.path("work/library/project/.git");
        let library = library.to_str().unwrap();
        let mut unread = vec![(&marker, long(&format!("gitdir: {library}/worktrees/t"))), (&common, long(library))];
        if cfg!(windows) {
            let (drive, below) = library.split_at(2);
            let loose = format!("{drive}..{below}");
            unread.extend([(&marker, format!("gitdir: {loose}\n").into_bytes()), (&common, loose.into_bytes())]);
            unread.extend([(&marker, b"gitdir: p\xff\n".to_vec()), (&common, b"p\xff\n".to_vec())]);
        }
        for (file, bytes) in unread {
            let own = std::fs::read(file).unwrap();
            std::fs::write(file, &bytes).unwrap();
            for folder in [&tree, &tree.join("src")] {
                let said = why(folder);
                assert!(said.contains("cannot be read as Git reads it"), "{}: {said}", file.display());
            }
            std::fs::write(file, own).unwrap();
            assert_eq!(why(&tree), "");
        }
        for nothing in ["", "gitdir: \n", "no Git file\n"] {
            std::fs::write(&marker, nothing).unwrap();
            assert_eq!(why(&tree), "", "{nothing:?}");
        }
    }

    /// Git for Windows cannot use one, and a helper may read it all the same.
    #[cfg(windows)]
    #[test]
    fn a_worktree_made_in_wsl_or_a_container_is_closed_only_for_a_kept_folder() {
        let at = Outside::new("kept-wsl");
        let (project, tree) = (at.path("work/drafts/project"), at.path("work/drafts/tree"));
        register_linked(&project, &tree, "t");
        let (marker, common) = (tree.join(".git"), project.join(".git/worktrees/t/commondir"));
        // As WSL, Git Bash and a container that mounts the drive's folders have it.
        let spelled = |folder: &str| {
            let path = at.path(folder).to_str().unwrap().replace('\\', "/");
            let (drive, below) = path.split_once(':').unwrap();
            let drive = drive.to_lowercase();
            [format!("/mnt/{drive}{below}"), format!("/{drive}{below}"), below.to_owned()]
        };
        let elsewhere = ["/app", "/mnt/wsl/p", "/mnt/d", "/"].map(str::to_owned);
        for (folder, of) in [("work/library/p", LIBRARY), ("work/cli-accounts/anthropic/orchid", ACCOUNTS), ("work/drafts/project", "")] {
            for path in spelled(folder) {
                for (file, text) in [(&marker, format!("gitdir: {path}/.git/worktrees/t\n")), (&common, format!("{path}/.git\n"))] {
                    let own = std::fs::read(file).unwrap();
                    std::fs::write(file, text).unwrap();
                    assert!(why(&tree).contains(of) && why(&tree).is_empty() == of.is_empty(), "{path}: {}", why(&tree));
                    std::fs::write(file, own).unwrap();
                }
            }
        }
        for path in elsewhere {
            std::fs::write(&marker, format!("gitdir: {}/.git/worktrees/t\n", path.trim_end_matches('/'))).unwrap();
            assert_eq!(why(&tree), "", "{path}");
        }
    }

    /// Sessions go on in the accounts Settings named before: theirs stay closed, and
    /// what holds them does not.
    #[test]
    fn an_account_a_session_is_on_stays_closed_when_settings_name_another_folder() {
        const STILL: &str = "an account that sessions are still on";
        let at = Outside::new("kept-former");
        let (account, tree) = (at.path("work/cli-accounts/openai/orchid"), at.path(CODEX));
        register_linked(&at.path("work/drafts/project"), &tree, "0a1b");
        let id = "kept-former";
        let folder = at.path("work/drafts/project").to_str().unwrap().to_owned();
        let on = account.to_str().unwrap();
        crate::agents::registry::register(id, crate::provider::Provider::Codex, &folder, on, None, true, serde_json::json!({})).unwrap();
        at.keep(&at.path("next/accounts"), &at.path("work/library"));
        let own = own_places().unwrap();
        assert!(own.iter().any(|(at, says)| *at == place(&account) && says.contains("sessions are still on")));
        for closed in [account.clone(), account.join("sessions"), tree.parent().unwrap().to_owned()] {
            assert!(why(&closed).contains(STILL), "{}: {}", closed.display(), why(&closed));
        }
        for open in ["work", "work/cli-accounts", "work/cli-accounts/anthropic/orchid"] {
            assert_eq!(why(&at.path(open)), "", "{open}");
        }
        // Its worktree is judged by Git, as in the accounts folder.
        assert_eq!(why(&tree), "");
        std::fs::remove_file(at.path("work/drafts/project/.git/worktrees/0a1b/gitdir")).unwrap();
        assert!(why(&tree).contains(STILL) && why(&tree).contains("Git does not confirm it"), "{}", why(&tree));
        crate::agents::teardown::forget(id);
        assert_eq!(why(&account), "");
    }

    /// The account's folder is renamed with the worktrees in it, and Git's record is not.
    #[test]
    fn a_renamed_accounts_worktree_is_refused_with_what_mends_it() {
        let at = Outside::new("kept-renamed");
        if !crate::checkout::git_worktree(&at.path("work/drafts/project"), None, &at.path(CODEX)) {
            return;
        }
        assert_eq!(why(&at.path(CODEX)), "");
        std::fs::rename(at.path("work/cli-accounts/openai/orchid"), at.path("work/cli-accounts/openai/maple")).unwrap();
        let tree = at.path(&CODEX.replace("orchid", "maple"));
        assert!(why(&tree).contains("`git worktree repair`, run in the worktree"), "{}", why(&tree));
        crate::checkout::run_git(&tree, &["worktree", "repair"]);
        assert_eq!(why(&tree), "");
    }

    /// An agent in a worktree of Codex's can write all that is in it, its `.git` too.
    #[test]
    fn a_registration_made_from_inside_a_worktree_opens_no_other_folder() {
        let at = Outside::new("kept-forged");
        let (project, tree) = (at.path("work/drafts/project"), at.path(CODEX));
        register_linked(&project, &tree, "0a1b");
        let pointer = |to: &Path| format!("gitdir: {}\n", to.display());
        let own = std::fs::read_to_string(tree.join(".git")).unwrap();

        // Another folder of the account with a copy of its `.git`.
        let other = at.path("work/cli-accounts/openai/orchid/worktrees/2c3d/project");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join(".git"), &own).unwrap();
        let said = why(&other);
        assert!(said.contains(ACCOUNTS) && said.contains("Git does not confirm it"), "{said}");
        // Its registration is Git's own here, and it still opens itself alone.
        assert_eq!(why(&tree), "");
        assert!(why(tree.parent().unwrap()).contains(ACCOUNTS));

        // A repository made in the worktree that has it, or another, as its own.
        for folder in [&tree, &other] {
            register_linked(&tree.join("made"), folder, "forged");
            assert!(why(folder).contains(ACCOUNTS), "{}: {}", folder.display(), why(folder));
        }
        // No pointer at all, one to nothing, and one to the account's own folder.
        for marker in [String::new(), pointer(&at.path("nowhere/.git/worktrees/x")), pointer(&at.path("work/cli-accounts/openai/orchid"))] {
            std::fs::write(tree.join(".git"), marker).unwrap();
            assert!(why(&tree).contains(ACCOUNTS), "{}", why(&tree));
        }
        std::fs::write(tree.join(".git"), own).unwrap();
        assert_eq!(why(&tree), "");
    }

    /// An environment's accounts are in its data folder, as a test build's are.
    #[test]
    fn accounts_in_the_data_folder_leave_codex_worktrees_open_and_nothing_else() {
        let at = Outside::new("kept-within");
        let mut kept = Kept::now();
        kept.data = place(&at.path("work"));
        let (tree, settings) = (at.path(CODEX), at.path("work/settings"));
        assert!(kept.codex_worktree(&crate::library::resolved(&tree)).is_some());
        assert_eq!(kept.why(&place(&tree), true), None);
        assert!(kept.why(&place(&tree), false).is_some_and(|why| why.contains("own folder")));
        assert!(kept.codex_worktree(&crate::library::resolved(&settings)).is_none());
        // Tonarius's data folder elsewhere, or in the worktree itself.
        kept.data = place(&tree.join("test-build"));
        assert!(kept.why(&place(&tree), true).is_some_and(|why| why.contains("own folder")), "it holds the data folder");
        assert!(kept.why(&place(&tree.join("test-build/logs")), true).is_some_and(|why| why.contains("own folder")));
    }

    #[cfg(windows)]
    #[test]
    fn the_kept_folders_are_known_through_a_subst_letter() {
        let at = Outside::new("kept-subst");
        let letter = crate::desktop::volume::Subst::of(&at.path("work"));
        let by_letter = |below: &str| below.split('/').fold(letter.root.clone(), |path, part| path.join(part));
        assert!(why(&by_letter("cli-accounts/anthropic")).contains(ACCOUNTS));
        assert!(why(&by_letter("library/skills")).contains(LIBRARY));
        assert_eq!(why(&by_letter("drafts/project")), "");
        // The roots themselves named by it.
        at.keep(&by_letter("cli-accounts"), &by_letter("library"));
        assert!(why(&at.path("work/cli-accounts/anthropic")).contains(ACCOUNTS));
        assert!(why(&at.path("work/library/skills")).contains(LIBRARY));
        assert_eq!(why(&at.path("work/drafts/project")), "");
        let tree = at.path(CODEX);
        register_linked(&at.path("work/drafts/project"), &tree, "0a1b");
        assert_eq!(why(&tree), "");
    }

    #[test]
    fn sent_text_holds_no_keys() {
        assert_eq!(plain_text("two lines\r\nand\ta tab, \u{fc}nicode, \u{65e5}\u{672c}"), Ok(()));
        for bad in ["\x1b[201~y\r", "\x1b", "a\x03", "\x7f", "\u{9b}2~", "\x00"] {
            assert!(plain_text(bad).unwrap_err().contains("control character"), "{bad:?}");
        }
    }

    /// Whatever the modes either side runs in: into one's own helpers, yes;
    /// into anything else, a person's chats included, never.
    #[test]
    fn text_a_cli_reads_as_a_command_goes_only_into_ones_own_helpers() {
        for text in ["/permissions :workspace", "! rm -rf build", "!cmd", "  /approve-for-me", "\n\t! whoami", "\u{3000}/x"] {
            assert!(command_prefix(text).is_some(), "{text:?}");
        }
        for text in ["fix /src/main.rs", "why ! there", "# heading", "@file.rs look", "?", "", "   "] {
            assert!(command_prefix(text).is_none(), "{text:?}");
        }
        for text in ["/permissions :workspace", "  ! cmd"] {
            assert_eq!(command_reach(text, false, true), Ok(()), "{text:?}: its own helper");
            assert!(command_reach(text, false, false).unwrap_err().contains("only into your own helpers"), "{text:?}");
            assert_eq!(command_reach(text, true, false), Ok(()), "the dev caller");
        }
        assert_eq!(command_reach("plain words", false, false), Ok(()));
    }
}

//! `tonarius --uninstall-places <file>`, for the Windows uninstaller
//! (windows/uninstall.nsh): what in Tonarius's folders is of its own making
//! (own.rs), which is all that may be deleted there, what of the person's the
//! uninstaller has to list, and which of Tonarius's own folders it may not delete
//! from because something of theirs is in one. It only reads. The uninstaller
//! deletes none of Tonarius's data unless this ran to its end: settings that do
//! not read say nothing of where the accounts are, and a folder that holds them
//! may be the next it takes.
//!
//! The file has a line for each, UTF-16: its kind, one letter, and the text.
//! First the data folder this looked in and what is Tonarius's own there. The last
//! line is `END`.

mod own;
mod place;

pub(crate) use own::{digits, hex};
use place::{Finder, Place};

use crate::account_settings::hook_files::HookFiles;
use crate::paths::path_key;
use crate::provider::Provider;
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

/// The data folder this is about.
const DATA: char = 'D';
/// What is Tonarius's own in it, by its path there.
const OWN: char = 'O';
/// The accounts' folder, and the one where it cannot be reached now.
const ACCOUNTS: char = 'A';
const ACCOUNTS_AWAY: char = 'U';
/// The Library's folder where the person chose it, and as above.
const LIBRARY: char = 'L';
const LIBRARY_AWAY: char = 'M';
/// A project's folder that chats are on record for, or a worktree of theirs, and
/// as above.
const PROJECT: char = 'F';
const PROJECT_AWAY: char = 'G';
/// A folder that holds temporary folders Tonarius made (`temp_folders.rs`), which
/// stay with whatever is in them, and as above.
const TEMPORARY: char = 'T';
const TEMPORARY_AWAY: char = 'V';
/// A Docker environment by its name, and that the list of them does not read.
const ENVIRONMENT: char = 'E';
const ENVIRONMENTS_UNREAD: char = 'X';
/// A name at the top of the data folder that is not to be deleted.
const HELD: char = 'H';
/// A hook of an account that names a program the uninstall takes.
const CALLS: char = 'P';
const END: &str = ".\n";

/// What NSIS's strings of 1024 units hold, with room for its own words.
const LINE_MAX: usize = 900;

/// What a hook of the person's may name in the data folder that an uninstall
/// always takes, besides the exe.
const GONE: &[&str] = &["claude-cli", "codex-cli", "core", "hooks", "mcp", "role-layers", "session-skills", "updates"];

type Line = (char, OsString);

pub(crate) fn places_from_args() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new("--uninstall-places")) {
        return false;
    }
    crate::paths::set_data_dir(crate::paths::data_dir_untouched());
    let data = crate::paths::data_dir();
    let told = args.next().ok_or_else(|| "no file named".to_string()).and_then(|file| tell(&data, file.as_ref()));
    if told.is_err() {
        std::process::exit(1);
    }
    true
}

/// Writes `file`, whole or not at all.
fn tell(data: &Path, file: &Path) -> Result<(), String> {
    let mut own = vec![(DATA, data.into())];
    own.extend(own::own(data)?);
    // Cut, a name would be another's: one that is too long is not told, and stays.
    own.retain(|(_, text)| wide(text).len() <= LINE_MAX);
    own.extend(places(data, crate::accounts::default_accounts_root().ok())?);
    let mut said = written(&own);
    said.extend(END.encode_utf16().flat_map(u16::to_le_bytes));
    std::fs::write(file, said).map_err(|e| e.to_string())
}

fn places(data: &Path, default_accounts: Option<PathBuf>) -> Result<Vec<Line>, String> {
    let settings = crate::settings::on_disk(data)?;
    let mut finder = Finder::new();
    // On a share, Tonarius's folder itself has more names than can be compared.
    let real = match finder.find(data)? {
        Place::Here(real) => real,
        _ => return Err(format!("{} is not on a drive of this PC", data.display())),
    };
    let mut lines = Vec::new();
    let mut held = BTreeSet::new();
    let mut find = |path: &Path| {
        let place = finder.find(path)?;
        held.extend(top(data, path));
        if let Place::Here(path) = &place {
            held.extend(top(&real, path));
        }
        Ok::<_, String>(place)
    };

    let chosen = settings.accounts_root.as_deref().map(PathBuf::from);
    // Those that Settings named before, where a hook of the Library's was written.
    let before = crate::library::hook_account_roots(data)?;
    let mut roots: Vec<(PathBuf, bool)> = Vec::new();
    for (root, named) in chosen.iter().map(|root| (root, true)).chain(default_accounts.iter().chain(&before).map(|root| (root, false))) {
        if roots.iter().any(|(known, _)| same(known, root)) {
            continue;
        }
        let place = find(root)?;
        let there = is_there(root, &place);
        match there {
            Some(false) if named || place == Place::Away => lines.push((ACCOUNTS_AWAY, root.into())),
            // Never made, or gone.
            Some(false) => {}
            _ => lines.push((ACCOUNTS, root.into())),
        }
        roots.push((root.clone(), there == Some(true)));
    }

    if let Some(library) = settings.library.source.as_deref().map(PathBuf::from) {
        let there = is_there(&library, &find(&library)?);
        lines.push((if there == Some(false) { LIBRARY_AWAY } else { LIBRARY }, library.into()));
    }

    match crate::environments::names_in(data) {
        Ok(names) => lines.extend(names.into_iter().map(|name| (ENVIRONMENT, name.into()))),
        Err(_) => lines.push((ENVIRONMENTS_UNREAD, OsString::new())),
    }

    let mut temporary: Vec<PathBuf> = Vec::new();
    let recorded = crate::temp_folders::places_in(data);
    // Where the list of them does not read, the place they would go to now.
    let unread = recorded.is_err();
    let now = || crate::temp_folders::place_beside(chosen.as_deref(), default_accounts.clone().ok_or_else(String::new)).ok();
    for at in recorded.unwrap_or_else(|_| now().into_iter().collect()) {
        let place = find(&at)?;
        match is_there(&at, &place) {
            Some(false) if place != Place::Away => continue,
            Some(false) => lines.push((TEMPORARY_AWAY, at.clone().into())),
            Some(true) if !unread && !crate::temp_folders::any_in(data, &at) => continue,
            _ => lines.push((TEMPORARY, at.clone().into())),
        }
        temporary.push(at);
    }

    let chats = crate::native::state_file::all_launches(data)?;
    let worked_in = chats.folders.iter().flat_map(|folder| {
        let worktrees = folder.chats.iter().filter_map(|chat| chat.worktree_path.as_deref());
        std::iter::once(folder.path.as_str()).chain(worktrees).map(PathBuf::from)
    });
    // One in an environment is named as Linux does, and goes with its volume.
    let mut projects: Vec<PathBuf> = Vec::new();
    for project in worked_in.filter(|place| place.is_absolute()) {
        if projects.iter().any(|known| same(known, &project)) {
            continue;
        }
        let place = find(&project)?;
        match is_there(&project, &place) {
            // Deleted since, unless its whole drive is away.
            Some(false) if place != Place::Away => {}
            // Told with the folder that holds it.
            _ if temporary.iter().any(|at| top(at, &project).is_some()) => {}
            Some(false) => lines.push((PROJECT_AWAY, project.clone().into())),
            _ => lines.push((PROJECT, project.clone().into())),
        }
        projects.push(project);
    }
    lines.extend(held.into_iter().map(|name| (HELD, name)));

    for (root, _) in roots.iter().filter(|(_, there)| *there) {
        lines.extend(calling(data, root).into_iter().map(|hook| (CALLS, hook.into())));
    }
    Ok(lines)
}

/// Whether a folder is there; None for one of another machine, which is not
/// asked.
fn is_there(path: &Path, place: &Place) -> Option<bool> {
    match place {
        Place::Here(_) => Some(path.is_dir()),
        Place::Away => Some(false),
        Place::Elsewhere => None,
    }
}

fn same(a: &Path, b: &Path) -> bool {
    path_key(&a.to_string_lossy()) == path_key(&b.to_string_lossy())
}

/// The name at the top of `data` that `place` is or is in, by how both are written.
fn top(data: &Path, place: &Path) -> Option<OsString> {
    let key = |part: Component| path_key(&part.as_os_str().to_string_lossy());
    let mut place = place.components();
    if !data.components().all(|part| place.next().is_some_and(|other| key(part) == key(other))) {
        return None;
    }
    match place.next() {
        Some(Component::Normal(name)) => Some(name.into()),
        _ => None,
    }
}

/// The hooks in the accounts under `root` that name a program in `data` which
/// goes. Tonarius writes none (its own go with each start, the Library's run
/// from a folder that stays), so they are the person's: told, never changed. An
/// account that does not read is passed over, as nothing is done to it.
fn calling(data: &Path, root: &Path) -> Vec<String> {
    let exe = std::env::current_exe().ok().and_then(|exe| exe.file_name().map(|name| name.to_string_lossy().to_lowercase()));
    let gone = |name: &str| GONE.contains(&name) || exe.as_deref() == Some(name);
    let mut found = Vec::new();
    for provider in Provider::ALL {
        for account in crate::accounts::list_in(&root.join(provider.accounts_dir()), provider).unwrap_or_default() {
            let Ok(files) = HookFiles::read(root, provider, &account.name) else { continue };
            let hooks = files.naming(&data.to_string_lossy(), gone);
            found.extend(hooks.into_iter().map(|hook| format!("{} account {}, {hook}", provider.as_str(), account.name)));
        }
    }
    found
}

/// The lines as the uninstaller reads them: nothing in one that would end it
/// early, and none longer than its strings.
fn written(lines: &[Line]) -> Vec<u8> {
    let mut units = Vec::new();
    for (kind, text) in lines {
        let text: Vec<u16> = wide(text).into_iter().map(|unit| if unit < 0x20 { 0x20 } else { unit }).collect();
        units.push(*kind as u16);
        units.extend(&text[..text.len().min(LINE_MAX)]);
        if text.len() > LINE_MAX {
            units.push(0x2026);
        }
        units.push(u16::from(b'\n'));
    }
    units.into_iter().flat_map(u16::to_le_bytes).collect()
}

#[cfg(windows)]
fn wide(text: &OsStr) -> Vec<u16> {
    std::os::windows::ffi::OsStrExt::encode_wide(text).collect()
}

#[cfg(not(windows))]
fn wide(text: &OsStr) -> Vec<u16> {
    text.to_string_lossy().encode_utf16().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Bench(PathBuf);

    fn list(folders: &[serde_json::Value]) -> serde_json::Value {
        json!({ "version": 1, "folders": folders })
    }

    impl Bench {
        fn new(tag: &str) -> Self {
            let base = crate::paths::data_dir().join(format!("uninstall-{tag}-{}", crate::secret::random_hex(8)));
            std::fs::create_dir_all(base.join("data")).unwrap();
            Self(base)
        }

        fn data(&self) -> PathBuf {
            self.0.join("data")
        }

        fn folder(&self, name: &str) -> PathBuf {
            let folder = self.0.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            folder
        }

        fn settings(&self, accounts: Option<&Path>, library: Option<&Path>) {
            let settings = json!({ "accountsRoot": accounts, "library": { "source": library } });
            std::fs::write(self.data().join("settings.json"), settings.to_string()).unwrap();
        }

        fn chats(&self, folder: &Path) {
            self.chat_list("chats.json", &list(&[json!({ "id": "f", "path": folder, "open": true, "chats": [] })]));
        }

        fn chat_list(&self, name: &str, list: &serde_json::Value) {
            std::fs::create_dir_all(self.data().join("window")).unwrap();
            std::fs::write(self.data().join("window").join(name), list.to_string()).unwrap();
        }

        fn places(&self) -> Result<Vec<Line>, String> {
            places(&self.data(), Some(self.0.join("never-made")))
        }

        fn held(&self) -> Vec<String> {
            let lines = self.places().unwrap().into_iter();
            lines.filter(|(kind, _)| *kind == HELD).map(|(_, name)| name.to_string_lossy().into_owned()).collect()
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_folder_of_tonarius_that_holds_something_of_the_persons_is_held() {
        let bench = Bench::new("held");
        let data = bench.data();
        bench.settings(Some(&bench.folder("accounts")), Some(&bench.folder("texts")));
        assert!(bench.held().is_empty(), "elsewhere, they hold nothing here");

        bench.settings(Some(&bench.folder("data/updates/accounts")), Some(&bench.folder("data/hooks")));
        bench.chats(&data.join("core").join("project"));
        assert_eq!(bench.held(), ["core", "hooks", "updates"]);
        let told = |bench: &Bench| bench.places().unwrap().into_iter().filter(|(kind, _)| *kind == PROJECT).count();
        assert_eq!(told(&bench), 0, "one that is gone is held, and not told");
        bench.folder("data/core/project");
        assert_eq!(told(&bench), 1);
        // The data folder itself holds them at its top, under names not Tonarius's.
        bench.settings(Some(&data), None);
        bench.chats(&bench.0);
        assert!(bench.held().is_empty());
    }

    #[test]
    fn a_link_into_the_data_folder_holds_what_it_leads_to() {
        let bench = Bench::new("link");
        let real = bench.folder("data/updates/accounts");
        crate::checkout::link_dir(&bench.0.join("way"), &real);
        bench.settings(Some(&bench.0.join("way")), None);
        assert_eq!(bench.held(), ["updates"]);
    }

    #[test]
    fn nothing_is_told_where_what_says_it_does_not_read() {
        let bench = Bench::new("unread");
        assert!(bench.places().unwrap().is_empty(), "a first run, and nothing in it");
        std::fs::write(bench.data().join("settings.json"), "{").unwrap();
        assert!(bench.places().is_err());
        assert!(!bench.data().join("settings.unread").exists(), "and nothing is written");
        // Gone since, with the mark that it did not read.
        std::fs::remove_file(bench.data().join("settings.json")).unwrap();
        std::fs::write(bench.data().join("settings.unread"), "").unwrap();
        assert!(bench.places().is_err());
        bench.settings(None, None);
        assert!(bench.places().is_ok());
        std::fs::create_dir_all(bench.data().join("window")).unwrap();
        std::fs::write(bench.data().join("window/chats.json"), "{").unwrap();
        assert!(bench.places().is_err(), "a project may be in one of Tonarius's folders");
    }

    /// What the list lost may be in one of Tonarius's folders.
    #[test]
    fn a_chat_list_read_in_part_is_not_read() {
        let bench = Bench::new("partial");
        let theirs = bench.folder("data/updates/project");
        let whole = json!({ "id": "f", "path": bench.folder("elsewhere"), "open": true, "chats": [] });
        let no_id = json!({ "path": theirs, "open": true, "chats": [] });
        let no_account = json!({ "id": "g", "path": bench.0, "open": true, "chats": [{ "id": "c", "worktreePath": theirs }] });
        bench.chat_list("chats.json", &list(std::slice::from_ref(&whole)));
        assert!(bench.places().is_ok());
        for (at, lost) in [&no_id, &no_account].into_iter().enumerate() {
            bench.chat_list("chats.json", &list(&[whole.clone(), lost.clone()]));
            assert!(bench.places().is_err(), "entry {at}");
        }
        // Written anew since, with what did not read put aside.
        bench.chat_list("chats.json", &list(std::slice::from_ref(&whole)));
        bench.chat_list("chats.kept-1783990000-a1b2c3.json", &list(std::slice::from_ref(&whole)));
        assert!(bench.places().is_ok(), "a copy that lost no folder");
        bench.chat_list("chats.kept-1783990001-a1b2c3.json", &list(&[no_id]));
        assert!(bench.places().is_err());
        std::fs::remove_file(bench.data().join("window/chats.kept-1783990001-a1b2c3.json")).unwrap();
        assert!(bench.places().is_ok());
        bench.chat_list("chats.unreadable-1783990000-a1b2c3.json", &json!("{"));
        assert!(bench.places().is_err());
    }

    /// Its path by the share leads to a folder that goes, and does not say so.
    #[cfg(windows)]
    #[test]
    fn a_share_of_this_pc_may_be_any_of_its_folders() {
        let bench = Bench::new("share");
        let own = [r"\\localhost\c$\any", r"\\127.0.0.1\c$\any", r"\\?\UNC\localhost\c$\any", r"\\no-such-machine.invalid\any\one"];
        let name = std::env::var("COMPUTERNAME").unwrap();
        for path in own.into_iter().map(str::to_owned).chain([format!(r"\\{name}\c$\any")]) {
            let path = Path::new(&path);
            bench.settings(Some(path), None);
            assert!(bench.places().is_err(), "accounts in {}", path.display());
            bench.settings(None, Some(path));
            assert!(bench.places().is_err(), "the Library in {}", path.display());
            bench.settings(None, None);
            bench.chats(path);
            assert!(bench.places().is_err(), "a project in {}", path.display());
            bench.chat_list("chats.json", &list(&[]));
            assert!(bench.places().is_ok());
        }
        let theirs = Path::new(r"\\198.51.100.7\shared\accounts");
        bench.settings(Some(theirs), None);
        assert_eq!(bench.places().unwrap(), [(ACCOUNTS, theirs.into())], "another machine's");
    }

    #[test]
    fn what_cannot_be_reached_is_told_as_such() {
        let bench = Bench::new("away");
        let (accounts, library) = (bench.0.join("away"), bench.0.join("away-too"));
        bench.settings(Some(&accounts), Some(&library));
        assert_eq!(bench.places().unwrap(), [(ACCOUNTS_AWAY, accounts.into()), (LIBRARY_AWAY, library.into())]);
        // One that Settings named before: gone with its folder, or its drive away.
        bench.settings(None, None);
        #[cfg(windows)]
        {
            let letter = (b'A'..=b'Z').rev().map(|letter| format!("{}:\\accounts", letter as char));
            let away =
                letter.map(PathBuf::from).find(|path| crate::desktop::volume::absent_or_removable(path)).expect("a free drive letter");
            let places = places(&bench.data(), Some(away.clone())).unwrap();
            assert_eq!(places, [(ACCOUNTS_AWAY, away.into())]);
        }
    }

    #[test]
    fn temporary_folders_are_told_by_the_place_that_holds_them() {
        let bench = Bench::new("temporary");
        let told = |bench: &Bench| {
            let mut lines = bench.places().unwrap();
            lines.retain(|(kind, _)| [TEMPORARY, TEMPORARY_AWAY, PROJECT].contains(kind));
            lines
        };
        // As the walk to a record's parent sees it: no link on the way.
        let base = std::fs::canonicalize(&bench.0).unwrap();
        let base = PathBuf::from(base.to_string_lossy().trim_start_matches(r"\\?\"));
        let accounts = base.join("work").join("accounts");
        std::fs::create_dir_all(&accounts).unwrap();
        bench.settings(Some(&accounts), None);
        assert!(told(&bench).is_empty(), "none was made");

        let place = crate::temp_folders::place_beside(Some(&accounts), Err(String::new())).unwrap();
        let made = crate::temp_folders::made_for_test(&bench.data(), &place);
        bench.chats(&made);
        assert_eq!(told(&bench), [(TEMPORARY, place.clone().into())], "the chat's folder goes by its place");
        let other = bench.folder("project");
        bench.chats(&other);
        assert_eq!(told(&bench), [(TEMPORARY, place.clone().into()), (PROJECT, other.into())]);

        // A list that does not read keeps nothing else from being told.
        let records = bench.data().join(crate::temp_folders::RECORDS);
        let whole = std::fs::read(&records).unwrap();
        std::fs::write(&records, "{").unwrap();
        bench.chat_list("chats.json", &list(&[]));
        assert_eq!(told(&bench), [(TEMPORARY, place.clone().into())]);
        std::fs::write(&records, whole).unwrap();
        std::fs::remove_dir(&made).unwrap();
        assert!(told(&bench).is_empty(), "the last was deleted by hand");
    }

    #[test]
    fn a_hook_that_calls_what_goes_is_told_and_the_librarys_is_not() {
        let bench = Bench::new("calls");
        let root = bench.folder("accounts");
        let account = bench.folder("accounts/anthropic/quill");
        bench.settings(Some(&root), None);
        let data = bench.data();
        let command = |name: &str| json!({ "hooks": [{ "type": "command", "command": format!("\"{}\" --token s3cret", data.join(name).display()) }] });
        let script = format!("library-hooks/{}/guard.sh", "a".repeat(64));
        let hooks = json!({ "hooks": { "Stop": [command("codex-cli/tool.exe"), command(&script), command("library/own.sh"), command("mine.sh")] } });
        let text = hooks.to_string();
        std::fs::write(account.join("settings.json"), &text).unwrap();
        let told: Vec<_> = bench.places().unwrap().into_iter().filter(|(kind, _)| *kind == CALLS).collect();
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].1, "claude account quill, Stop: codex-cli/tool.exe", "with no argument, which may be a secret");
        assert_eq!(std::fs::read_to_string(account.join("settings.json")).unwrap(), text, "never changed");
    }

    fn units(bytes: &[u8]) -> Vec<u16> {
        bytes.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect()
    }

    #[test]
    fn the_file_says_what_is_its_own_first_and_is_whole_or_not_there() {
        let bench = Bench::new("told");
        let file = bench.0.join("places.txt");
        let told = || String::from_utf16(&units(&std::fs::read(&file).unwrap())).unwrap();
        bench.settings(Some(&bench.folder("accounts")), None);
        std::fs::create_dir_all(bench.data().join("core/0123456789abcdef")).unwrap();
        std::fs::write(bench.data().join("core").join("x".repeat(240)), "").unwrap();
        assert!(tell(&bench.data(), &file).is_ok());
        let said = told();
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(lines[0], format!("D{}", bench.data().display()));
        let end = lines.iter().rposition(|line| line.starts_with('O')).unwrap() + 1;
        let mut own = lines[1..end].to_vec();
        own.sort_unstable();
        assert_eq!(own, ["Ocore\\0123456789abcdef", "Osettings.json"]);
        assert!(lines[end].starts_with('A') && said.ends_with("\n.\n"));

        std::fs::write(bench.data().join("settings.json"), "{").unwrap();
        std::fs::remove_file(&file).unwrap();
        assert!(tell(&bench.data(), &file).is_err());
        assert!(!file.exists());
    }

    #[test]
    fn a_line_is_whole_and_fits_the_uninstallers_strings() {
        let text = String::from_utf16(&units(&written(&[(ACCOUNTS, "a\nb".into()), (LIBRARY, "x".repeat(2000).into())]))).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!((lines.len(), lines[0]), (2, "Aa b"));
        assert!(lines[1].encode_utf16().count() < 1000 && lines[1].ends_with('…'));
        // The uninstaller's names for them.
        let script = include_str!("../windows/uninstall.nsh");
        for kind in [
            DATA,
            OWN,
            ACCOUNTS,
            ACCOUNTS_AWAY,
            LIBRARY,
            LIBRARY_AWAY,
            PROJECT,
            PROJECT_AWAY,
            TEMPORARY,
            TEMPORARY_AWAY,
            ENVIRONMENT,
            ENVIRONMENTS_UNREAD,
            HELD,
            CALLS,
        ] {
            assert!(script.contains(&format!("\"{kind}\"")), "{kind}");
        }
        for name in GONE {
            let kind = if *name == "core" { "core" } else { "remade" };
            assert!(script.contains(&format!("!insertmacro TonariusName {kind} \"{name}\"")), "{name} goes always");
        }
        // What is in a folder that can go is asked about; what is in none of
        // these is a file.
        let can_go = script.lines().filter_map(|line| line.strip_prefix("  !insertmacro TonariusName ")?.split_once(' '));
        let can_go = can_go.filter(|(kind, _)| ["core", "remade", "asked", "says"].contains(kind)).map(|(_, name)| name.trim_matches('"'));
        const FILES: &[&str] = &[
            "account-settings-draft.json",
            "account-settings.lock",
            "agents.jsonl",
            "chat-ties.json",
            "chat-ties.since.json",
            "claude-models.json",
            "guest-settings.json",
            "helpers.json",
            "helpers.since.json",
            "library-state.json.lock",
            "notes-served.json",
            "nvidia-profile.lock",
            "question-answers.json",
            "settings.json",
            "settings.json.lock",
            "settings.unread",
            "temporary-folders.json",
            "tonarius.core.run",
            "tonarius.log",
            "tonarius.log.1",
            "tonarius.log.lock",
            "tonarius.run",
            "tonarius.window.lock",
            "tonarius.window.sock",
            "update-stop.json",
            "window-state.json",
            "window.json",
        ];
        let mut can_go: Vec<&str> = can_go.collect();
        can_go.sort_unstable();
        let mut known: Vec<&str> = own::FOLDERS.iter().map(|(folder, _)| *folder).chain(FILES.iter().copied()).collect();
        known.sort_unstable();
        assert_eq!(can_go, known);
    }
}

//! What in Tonarius's folders is of its own making. The uninstaller deletes of a
//! folder that can go (windows/uninstall.nsh `TonariusNames`) only the entries
//! listed here, each by name: what a person put beside them, or Tonarius's
//! folder's name on a folder of theirs, proves nothing. Of an entry of Tonarius's
//! own, all goes. An entry that is not known for one stays and is named, so a
//! form missing here costs a leftover, and one too wide costs somebody a file.
//!
//! The forms are the ones this PC's Tonarius writes; what an environment's core
//! has in its volume goes with that.

use super::{Line, OWN};
use crate::paths::is_id_file_name;
use crate::secret::is_set_aside;
use std::ffi::OsString;
use std::path::Path;
use Kind::{File, Folder, Writing};

/// What an entry is: a file still being written has a name to go by and no more.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Folder,
    File,
    Writing,
}

/// Whether the entry at a path, of this name, is Tonarius's.
pub(super) type Form = fn(&Path, &str, Kind) -> bool;

/// Every folder of Tonarius's at the top of the data folder that can go.
pub(super) const FOLDERS: &[(&str, Form)] = &[
    ("agents", |path, name, kind| kind == Folder && is_id_file_name(name) && all_in(path, note)),
    ("claude-cli", cli_entry),
    (crate::account_settings::CLAUDE_CONFIG_LOCKS, |_, name, kind| kind != Folder && around(name, "", 16, ".lock")),
    // Only ever the folder a Claude Code runs in.
    (crate::claude::models::ASK_CWD, |_, _, _| false),
    ("codex-cli", cli_entry),
    ("core", core_entry),
    (crate::environments::artifact::CACHE, |_, name, kind| kind != Folder && crate::environments::artifact::is_own(name)),
    ("hooks", |path, name, kind| match kind {
        Folder => is_id_file_name(name) && all_in(path, layers),
        File => of_session(name) && reads(path).is_some_and(|settings| denies_core(path, &settings)),
        Writing => of_session(name),
    }),
    ("kept-jobs", |_, name, kind| kind != Folder && hex(name, 32)),
    ("mcp", |path, name, kind| match kind {
        Folder => false,
        File => of_session(name) && reads(path).is_some_and(|config| names_tonarius_alone(&config)),
        Writing => of_session(name),
    }),
    // All in one is the browser's.
    (crate::questions::PROFILES_DIR, |_, name, kind| kind == Folder && crate::questions::is_profile(name)),
    (crate::questions::PAGES_DIR, |path, name, kind| {
        kind == Folder && crate::questions::is_page(name) && all_in(path, |_, name, kind| kind != Folder && crate::questions::is_file(name))
    }),
    (crate::library::SPILL_DIR, |_, name, kind| kind != Folder && around(name, "", 16, ".md")),
    (crate::library::PLUGINS_DIR, |path, name, kind| {
        kind == Folder && is_id_file_name(name) && all_in(path, |path, _, kind| kind == Folder && crate::library::is_plugin(path))
    }),
    ("tied-jobs", |_, name, kind| {
        // `<pid>-<time>-<session>` (keeper/ties.rs `mark_of`).
        let mark = name.strip_suffix(".json").or_else(|| name.strip_suffix(".tmp")).unwrap_or_default();
        let mut parts = mark.splitn(3, '-');
        kind != Folder && parts.by_ref().take(2).all(digits) && parts.next().is_some()
    }),
    (crate::records::ASIDE, |_, name, kind| kind != Folder && crate::records::is_aside(name)),
    ("updates", |path, name, kind| kind != Folder && crate::desktop::updater::is_own(path, name)),
    (crate::native::state_file::DIR, |_, name, kind| match kind {
        Folder => around(name, "environment-", 32, ""),
        _ => crate::native::state_file::is_own(name),
    }),
];

/// `<root>/versions` and the rest of a CLI's tree (cli.rs).
fn cli_entry(_: &Path, name: &str, kind: Kind) -> bool {
    crate::cli::is_own(name, kind == Folder)
}

fn core_entry(_: &Path, name: &str, kind: Kind) -> bool {
    match kind {
        // The exe's copies by build, and a query's Git folder (checkout.rs).
        Folder => hex(name, 16) || around(name, "ignore-", 32, ""),
        _ => ["core.json", "core.lock", crate::paths::VERIFIED_MARKER].contains(&name),
    }
}

/// A file of what sessions said (agents/said.rs `note_at`).
fn note(_: &Path, name: &str, kind: Kind) -> bool {
    let stem = name.strip_suffix(".copy.md").or_else(|| name.strip_suffix(".md"));
    kind != Folder && stem.and_then(|stem| stem.rsplit_once('-')).is_some_and(|(id, digest)| is_id_file_name(id) && hex(digest, 32))
}

/// A session's role layers (pty/start.rs `claude_instructions_dir`).
fn layers(path: &Path, name: &str, kind: Kind) -> bool {
    let ours = || {
        let text = crate::boundary::read_settings_file(path, crate::boundary::SETTINGS_MAX).ok().flatten();
        text.is_some_and(|text| crate::library::is_role_layers(&String::from_utf8_lossy(&text)))
    };
    name == "CLAUDE.md" && (kind == Writing || (kind == File && ours()))
}

/// `<session>.json`.
fn of_session(name: &str) -> bool {
    name.strip_suffix(".json").is_some_and(is_id_file_name)
}

fn reads(path: &Path) -> Option<serde_json::Value> {
    let bytes = crate::boundary::read_settings_file(path, crate::boundary::SETTINGS_MAX).ok()??;
    serde_json::from_slice(&bytes).ok()
}

/// Whether a session's settings deny it the core's folder, as all that Tonarius
/// writes do (claude/launch.rs `claude_settings`): a file a person keeps there
/// under such a name does not.
fn denies_core(path: &Path, settings: &serde_json::Value) -> bool {
    let Some(data) = path.parent().and_then(Path::parent) else { return false };
    let rules = crate::claude::launch::claude_read_deny(&data.join("core").to_string_lossy());
    let folders: Vec<_> = rules.iter().map(|rule| rule.trim_start_matches("Read(").trim_end_matches("**)").to_lowercase()).collect();
    let denied = settings["permissions"]["deny"].as_array().into_iter().flatten().filter_map(|rule| rule.as_str());
    denied.map(str::to_lowercase).any(|rule| folders.iter().any(|folder| rule.contains(folder)))
}

/// Whether an MCP config is one of Tonarius's server and no other (pty/start.rs
/// `claude_mcp_file`).
fn names_tonarius_alone(config: &serde_json::Value) -> bool {
    let servers = config.as_object().filter(|all| all.len() == 1).and_then(|all| all.get("mcpServers")?.as_object());
    servers.is_some_and(|servers| servers.len() == 1 && servers.contains_key("tonarius"))
}

pub(crate) fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `text` is `len` hex digits as `secret::random_hex` writes them.
pub(crate) fn hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `name` is `prefix`, `len` hex digits and `suffix`.
fn around(name: &str, prefix: &str, len: usize, suffix: &str) -> bool {
    name.strip_prefix(prefix).and_then(|name| name.strip_suffix(suffix)).is_some_and(|middle| hex(middle, len))
}

/// The name of which `name` is a file being written (secret.rs
/// `write_private`), or one put aside as others could open it
/// (`is_set_aside`); else itself. Whether it was being written.
fn of_name(name: &str) -> (&str, bool) {
    if is_set_aside(name.as_ref()) {
        return (name.rsplit_once('.').map_or(name, |(of, _)| of), false);
    }
    match name.strip_suffix(".tmp").and_then(|name| name.rsplit_once('.')) {
        Some((of, id)) if hex(id, 16) => (of, true),
        _ => (name, false),
    }
}

/// Whether the entry at `path` is of `form`. A link never is.
fn is_own(path: &Path, form: Form) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else { return false };
    let Ok(meta) = std::fs::symlink_metadata(path) else { return false };
    if crate::boundary::is_link(&meta) || !(meta.is_dir() || meta.is_file()) {
        return false;
    }
    match of_name(name) {
        (of, true) => meta.is_file() && form(path, of, Writing),
        (of, false) => form(path, of, if meta.is_dir() { Folder } else { File }),
    }
}

fn all_in(dir: &Path, form: Form) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    entries.into_iter().all(|entry| entry.is_ok_and(|entry| is_own(&entry.path(), form)))
}

/// A line for each entry of Tonarius's own in `data`, by its name there: a file at
/// its top (`settings.json`), or what is in one of `FOLDERS` (`hooks\<entry>`).
/// A folder in a file's place, and a file in a folder's, is none of them.
pub(super) fn own(data: &Path) -> Result<Vec<Line>, String> {
    let mut lines = Vec::new();
    let why = |e: std::io::Error| format!("{}: {e}", data.display());
    let entries = match std::fs::read_dir(data) {
        // Nothing was ever kept.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(lines),
        entries => entries.map_err(why)?,
    };
    for entry in entries {
        let entry = entry.map_err(why)?;
        let (path, top) = (entry.path(), entry.file_name());
        let Some(name) = top.to_str() else { continue };
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        let of = of_name(name).0;
        let folder = FOLDERS.iter().find(|(folder, _)| folder.eq_ignore_ascii_case(of));
        if crate::boundary::is_link(&meta) {
            continue;
        }
        match folder {
            Some((_, form)) if meta.is_dir() => {
                let entries = std::fs::read_dir(&path).into_iter().flatten().flatten();
                let own = entries.filter(|entry| is_own(&entry.path(), *form));
                lines.extend(own.map(|entry| {
                    let mut line = OsString::from(&top);
                    line.push("\\");
                    line.push(entry.file_name());
                    (OWN, line)
                }));
            }
            None if meta.is_file() && crate::paths::tonarius_own(name, "") => lines.push((OWN, top)),
            _ => {}
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::id_file_name;
    use serde_json::json;

    const ID: &str = "c19f0a2b3c41";

    /// What `own` tells of the folder `top` in a data folder that `make` filled.
    fn told(top: &str, make: impl FnOnce(&Path)) -> Vec<String> {
        let data = tempfile::tempdir().unwrap();
        let folder = data.path().join(top);
        std::fs::create_dir_all(&folder).unwrap();
        make(&folder);
        let prefix = format!("{top}\\");
        let mut names: Vec<_> = own(data.path())
            .unwrap()
            .into_iter()
            .map(|(_, line)| line.to_str().unwrap().strip_prefix(&prefix).expect("of that folder").to_owned())
            .collect();
        names.sort();
        names
    }

    fn file(folder: &Path, name: &str, text: &str) {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// What a person might put into any of them is none of Tonarius's there.
    #[test]
    fn in_no_folder_is_a_persons_own_file_or_project_tonarius_s() {
        for (top, _) in FOLDERS {
            let found = told(top, |folder| {
                for name in ["family.zip", "notes.md", "notes.json", "notes.txt", "settings.json", "setup.exe", "0123", "backup.tmp"] {
                    file(folder, name, "{}");
                }
                for project in ["project", "my-project", "c19f0a2b3c41", "environment-old", "tonarius"] {
                    file(folder, &format!("{project}/src/main.rs"), "fn main() {}");
                    file(folder, &format!("{project}/readme.md"), "mine");
                }
                crate::checkout::link_dir(&folder.join("versions"), &folder.join("project"));
                crate::checkout::link_dir(&folder.join("0123456789abcdef"), &folder.join("project"));
            });
            assert!(found.is_empty(), "{top}: {found:?}");
        }
    }

    /// One of Tonarius's own forms, in each.
    #[test]
    fn what_tonarius_writes_in_each_folder_is_its_own() {
        let (word, half) = ("0123456789abcdef", "ab".repeat(16));
        let cases: &[(&str, &[&str])] = &[
            ("agents", &[&format!("{ID}/{ID}-{half}.md"), &format!("{ID}/{ID}-{half}.copy.md"), &format!(".~/{ID}-{half}.md.{word}.tmp")]),
            ("claude-cli", &["versions/1.2.3/claude.exe", "staging/1.2.3-new/claude.exe", "in-use/1.2.3", "state.json", "state.lock"]),
            ("claude-config-locks", &[&format!("{word}.lock"), &format!("{word}.lock.untrusted-{word}")]),
            ("codex-cli", &["versions/1.2.3/bin/codex.exe", "state.json", &format!("state.json.{word}.tmp")]),
            ("core", &["core.json", "core.lock", "private-verified", &format!("{word}/tonarius-core.exe"), &format!("ignore-{half}/HEAD")]),
            ("environment-cores", &["tonarius-1.2.3-linux-x86_64.verified", &format!("core-{half}.partial")]),
            ("hooks", &[&format!("{ID}/CLAUDE.md"), &format!("{ID}.json.{word}.tmp")]),
            ("kept-jobs", &[&half]),
            ("mcp", &[&format!("{ID}.json.{word}.tmp")]),
            ("question-browser", &[&format!("{half}/Default/Preferences")]),
            (
                "question-pages",
                &[
                    &format!("{half}/page.json"),
                    &format!("{half}/state.json.{word}.tmp"),
                    &format!("{half}/picture-8.png"),
                    &format!("{half}/answers-0000000012.json"),
                    &format!("{half}/removed"),
                ],
            ),
            ("role-layers", &[&format!("{word}.md")]),
            ("session-skills", &[&format!("{ID}/garden/.claude-plugin/plugin.json")]),
            ("tied-jobs", &[&format!("4711-1783990000000-{ID}.json"), &format!("4711-1783990000000-{ID}.tmp")]),
            ("unread-records", &["chat-ties-1783990000000-0123abcd.json", "deleted-helpers-1783990000000-0123abcd.json"]),
            ("updates", &["tonarius_1.2.3_x64-setup.exe", "tonarius_1.2.3_x64-setup.exe.staged"]),
            (
                "window",
                &[
                    "chats.json",
                    "chats.loss.json",
                    "chats.kept-1783990000-a1b2c3.json",
                    "chats.unreadable-1783990000-a1b2c3.json",
                    &format!("environment-{half}/chats.json"),
                ],
            ),
        ];
        for (top, files) in cases {
            let found = told(top, |folder| {
                for name in *files {
                    let text = match name.rsplit('/').next().unwrap() {
                        "CLAUDE.md" => "# Your role\n\nYou tend the garden.",
                        "plugin.json" => r#"{ "name": "tonarius-garden" }"#,
                        _ => "{}",
                    };
                    file(folder, name, text);
                }
            });
            let mut first: Vec<_> = files.iter().map(|name| name.split('/').next().unwrap().to_owned()).collect();
            first.sort();
            first.dedup();
            assert_eq!(found, first, "{top}");
        }
        // And each folder has been asked about, but the one nothing is in.
        let asked: Vec<_> = cases.iter().map(|(top, _)| *top).chain(["claude-models-cwd"]).collect();
        assert!(FOLDERS.iter().all(|(top, _)| asked.contains(top)) && FOLDERS.len() == asked.len());
    }

    #[test]
    fn a_form_that_a_person_may_use_too_goes_by_what_is_in_it() {
        let data = tempfile::tempdir().unwrap();
        let core = data.path().join("core").to_string_lossy().into_owned();
        let settings = crate::claude::launch::claude_settings(None, &Default::default(), &core, None);
        let hooks = data.path().join("hooks");
        file(&hooks, &format!("{ID}.json"), &serde_json::to_string(&settings).unwrap());
        file(&hooks, "theirs.json", &json!({ "permissions": { "deny": ["Read(//x/core/**)"] } }).to_string());
        file(&hooks, &format!("{ID}b/CLAUDE.md"), "# Instructions: garden\n\nWater it.");
        file(&hooks, "docs/CLAUDE.md", "# The garden\n\nMine, and its name one that a session may have.");
        file(&hooks, "theirs/CLAUDE.md", "mine");
        file(&hooks, "theirs/notes.txt", "mine");
        let skills = data.path().join("session-skills");
        file(&skills, &format!("{ID}/garden/.claude-plugin/plugin.json"), r#"{ "name": "tonarius-garden" }"#);
        file(&skills, "plugins/garden/.claude-plugin/plugin.json", r#"{ "name": "garden" }"#);
        file(&skills, "others/garden/.claude-plugin/plugin.json", r#"{ "name": "tonarius-shed" }"#);
        let mcp = data.path().join("mcp");
        file(&mcp, &format!("{ID}.json"), &json!({ "mcpServers": { "tonarius": { "type": "http" } } }).to_string());
        file(&mcp, "theirs.json", &json!({ "mcpServers": { "tonarius": {}, "other": {} } }).to_string());
        file(&data.path().join("updates"), "tonarius_1.2.3_x64-setup.exe", "no record of staging it");
        let pages = data.path().join("question-pages");
        for (page, name) in [("ab", "notes.txt"), ("cd", "picture-9.png"), ("ef", "answers-12.json"), ("01", "state.json/mine.txt")] {
            file(&pages, &format!("{}/page.json", page.repeat(16)), "{}");
            file(&pages, &format!("{}/{name}", page.repeat(16)), "mine");
        }
        let mut found: Vec<_> = own(data.path()).unwrap().into_iter().map(|(_, line)| line.into_string().unwrap()).collect();
        found.sort();
        assert_eq!(
            found,
            [format!("hooks\\{ID}.json"), format!("hooks\\{ID}b"), format!("mcp\\{ID}.json"), format!("session-skills\\{ID}")]
        );
    }

    #[test]
    fn at_the_top_a_file_is_a_file_and_a_folder_a_folder() {
        let data = tempfile::tempdir().unwrap();
        file(data.path(), "agents.jsonl/mine.txt", "a folder");
        file(data.path(), "updates", "a file");
        file(data.path(), "letter.txt", "mine");
        file(data.path(), "Settings.json", "{}");
        file(data.path(), "settings.json.0123456789abcdef.tmp", "{");
        file(data.path(), "hooks.untrusted-0123456789abcdef/c1/CLAUDE.md", "# Your role\n\nTend it.");
        let mut found: Vec<_> = own(data.path()).unwrap().into_iter().map(|(_, line)| line.into_string().unwrap()).collect();
        found.sort();
        assert_eq!(found, ["Settings.json", "hooks.untrusted-0123456789abcdef\\c1", "settings.json.0123456789abcdef.tmp"]);
    }

    /// What the writers that take a data folder write in one. No test makes
    /// these as Tonarius does, and their forms above are by hand: the exe's copy
    /// and `core.json` (a core that starts; their names are asked for below),
    /// `private-verified` (one name for both), a file in `kept-jobs` (a keeper's
    /// process), and what a write that was cut short leaves.
    #[test]
    fn all_that_the_writers_leave_in_a_data_folder_is_its_own() {
        let held = tempfile::tempdir().unwrap();
        let data = held.path();
        crate::cli::fill_for_test(&data.join(crate::claude::cli::SOURCE.root_name));
        crate::cli::fill_for_test(&data.join(crate::codex::cli::SOURCE.root_name));
        std::fs::create_dir(data.join("core")).unwrap();
        crate::coreproc::lock_for_test(&data.join("core"));
        crate::environments::artifact::tests::fill_for_test(&crate::held::Dir::open_itself(data).unwrap());
        let long = "Water the garden. ".repeat(4000);
        let spilled = crate::library::codex_developer_instructions(None, &long, &[], data).unwrap();
        crate::library::write_spill(&spilled.spill.expect("too long for a command line"), ID).unwrap();
        #[cfg(unix)]
        crate::keeper::record_for_test(data, "Own:garden");
        crate::records::fill_for_test(data);
        crate::desktop::updater::stage_for_test(data);
        crate::native::state_file::fill_for_test(data);
        crate::questions::fill_for_test(data);

        let own: Vec<_> = own(data).unwrap().into_iter().map(|(_, line)| line.into_string().unwrap()).collect();
        let mut filled = Vec::new();
        for (top, _) in FOLDERS {
            for entry in std::fs::read_dir(data.join(top)).into_iter().flatten() {
                let line = format!("{top}\\{}", entry.unwrap().file_name().into_string().unwrap());
                assert!(own.contains(&line), "{line} is not in {own:?}");
                filled.push(*top);
            }
        }
        let times = |of: &str| filled.iter().filter(|top| **top == of).count();
        let of = [
            "claude-cli",
            "codex-cli",
            "core",
            "environment-cores",
            "question-pages",
            "role-layers",
            "tied-jobs",
            "unread-records",
            "updates",
            "window",
        ];
        assert_eq!(of.map(times), [5, 5, 1, 2, 1, 1, usize::from(cfg!(unix)), 4, 2, 5]);
    }

    /// The names the writers give what they write, by the writers themselves.
    #[test]
    fn the_writers_give_the_forms_asked_for() {
        let form = |top: &str| FOLDERS.iter().find(|(folder, _)| *folder == top).expect("a folder of Tonarius's").1;
        for source in [&crate::claude::cli::SOURCE, &crate::codex::cli::SOURCE] {
            form(source.root_name);
        }
        let data = crate::paths::data_dir();
        let owns = |path: &Path| {
            let top = path.strip_prefix(&data).unwrap().components().next().unwrap().as_os_str().to_str().unwrap();
            let entry = data.join(path.strip_prefix(&data).unwrap().components().take(2).collect::<std::path::PathBuf>());
            assert!(is_own(&entry, form(top)), "{}", entry.display());
        };
        let id = format!("Own:{}", crate::secret::random_hex(6));
        let (settings, ..) = crate::pty::claude_settings_file(&id, false, &Default::default(), None, &[], false).unwrap();
        owns(&settings);
        let constraints = ["Keep to the garden.".to_string()];
        let layers = crate::library::role_layers(&Default::default(), &Default::default(), &constraints).unwrap();
        let layers = crate::pty::claude_instructions_dir(&id, Some(&layers)).unwrap().unwrap();
        owns(&layers);
        let note = crate::agents::note_file(crate::agents::Reader(&id), &id, "said").unwrap();
        crate::agents::copy_file(crate::agents::Reader(&id), &id, "said").unwrap();
        owns(&note);
        let mcp = crate::pty::claude_mcp_file_for(&id, "http://127.0.0.1:1/mcp").unwrap();
        owns(&mcp);
        let plugin = crate::library::FolderPlugin { slug: "garden".into(), skills: Default::default() };
        let mut skills = crate::library::SessionSkills { plugins: vec![plugin], ..Default::default() };
        crate::library::give_plugins(&id, &mut skills).unwrap();
        owns(Path::new(skills.args.last().unwrap()));
        crate::library::drop_plugins(&id);
        crate::checkout::with_ignore_folder(owns);
        let locked = crate::account_settings::rewriting_claude_config(&id, std::time::Duration::from_secs(5)).unwrap();
        drop(locked);
        for entry in std::fs::read_dir(data.join(crate::account_settings::CLAUDE_CONFIG_LOCKS)).unwrap() {
            owns(&entry.unwrap().path());
        }
        let _ = (std::fs::remove_file(settings), std::fs::remove_file(mcp));
        let _ = (std::fs::remove_dir_all(layers), std::fs::remove_dir_all(note.parent().unwrap()));
        assert!(hex(&crate::ipc::copy_key(), 16));
        assert!(core_entry(Path::new(""), crate::ipc::discovery_file().file_name().unwrap().to_str().unwrap(), File));
        assert!(is_id_file_name(&id_file_name(&id)) && is_id_file_name(&id_file_name(&"Long ".repeat(90))));
        for id in ["", "nul", "login:claude:Work", "c1", "\u{e9}"] {
            assert!(is_id_file_name(&id_file_name(id)), "{id}");
        }
        for not in ["", ".", "My Project", "a.b", "a.zz", ".61", "nul", "a.7e~"] {
            assert!(!is_id_file_name(not), "{not}");
        }
    }

    /// Where the code reaches each of the folders, and how often each of those
    /// files, and each of a CLI's tree, writes: most are handed the folder, and
    /// write there without naming it. One more of either may put something new
    /// there, which `FOLDERS` has to know or the uninstaller leaves. Say its
    /// form there, if it lies directly in the folder (what is below an entry of
    /// Tonarius's own goes with that), then mend the number here. A name at the
    /// data folder's top has to be one of `paths::tonarius_own`.
    // Windows runs its tests away from the sources.
    #[cfg(not(windows))]
    #[test]
    fn every_place_that_reaches_these_folders_is_known() {
        const REACHED: &[(&str, &str, usize)] = &[
            ("(PAGES_DIR", "questions/store.rs", 2),
            ("(PROFILES_DIR", "questions/browser.rs", 5),
            ("ASIDE)", "records.rs", 3),
            ("ASK_CWD", "claude/models.rs", 2),
            ("CLAUDE_CONFIG_LOCKS)", "account_settings/mod.rs", 1),
            ("KEPT_JOBS_DIR", "paths.rs", 1),
            ("KEPT_JOBS_DIR", "procs/mod.rs", 1),
            ("KEPT_JOBS_DIR", "procs/win.rs", 1),
            ("KEPT_JOBS_DIR", "procs/win/keep.rs", 2),
            ("PLUGINS_DIR", "library/session_plugin.rs", 4),
            ("PLUGINS_DIR", "pty/probe.rs", 2),
            ("SPILL_DIR", "library/role.rs", 2),
            ("[\"hooks\", \"mcp\"]", "background/control.rs", 1),
            ("[\"hooks\", \"mcp\"]", "pty/control.rs", 1),
            ("[\"hooks\", \"mcp\"]", "pty/probe.rs", 1),
            ("core_dir()", "checkout.rs", 1),
            ("core_dir()", "corelink.rs", 2),
            ("core_dir()", "coreproc.rs", 2),
            ("core_dir()", "endpoint/mod.rs", 1),
            ("core_dir()", "endpoint/unix.rs", 2),
            ("core_dir()", "environments/control.rs", 1),
            ("core_dir()", "environments/facts.rs", 1),
            ("core_dir()", "environments/inspect.rs", 2),
            ("core_dir()", "environments/seed.rs", 2),
            ("core_dir()", "ipc.rs", 5),
            ("core_dir()", "pty/start.rs", 3),
            ("core_dir()", "relay.rs", 2),
            ("data.join(DIR)", "native/state_file.rs", 5),
            ("join(\"hooks\")", "pty/probe.rs", 1),
            ("join(\"hooks\")", "pty/start.rs", 2),
            ("join(\"mcp\")", "pty/start.rs", 1),
            ("join(\"tied-jobs\")", "environments/inspect.rs", 1),
            ("join(\"tied-jobs\")", "keeper/ties.rs", 1),
            ("make_in(", "cli.rs", 3),
            ("make_in(", "cli/in_use.rs", 1),
            ("notes_dir()", "agents/delivery.rs", 2),
            ("notes_dir()", "agents/said.rs", 1),
            ("notes_dir()", "pty/probe.rs", 2),
            ("notes_of(", "agents/delivery.rs", 3),
            ("notes_of(", "agents/said.rs", 2),
            ("notes_of(", "claude/launch.rs", 1),
            ("open_updates(", "desktop/updater.rs", 3),
            ("own_child_dir(CACHE)", "environments/artifact.rs", 1),
            ("state_file::DIR", "environments/lifecycle_driver.rs", 2),
            ("state_file::DIR", "native.rs", 1),
            ("state_file::DIR", "native/environments.rs", 1),
        ];
        const WRITING: &[(&str, usize)] = &[
            ("account_settings/mod.rs", 3),
            ("agents/said.rs", 4),
            ("checkout.rs", 18),
            ("claude/cli.rs", 1),
            ("claude/models.rs", 1),
            ("cli.rs", 10),
            ("cli/in_use.rs", 3),
            ("cli/state.rs", 2),
            ("codex/cli.rs", 2),
            ("corelink.rs", 3),
            ("coreproc.rs", 3),
            ("endpoint/unix.rs", 1),
            ("environments/artifact.rs", 1),
            ("environments/control.rs", 1),
            ("environments/facts.rs", 1),
            ("environments/inspect.rs", 1),
            ("environments/lifecycle_driver.rs", 4),
            ("environments/seed.rs", 2),
            ("keeper/ties.rs", 2),
            ("library/role.rs", 4),
            ("native.rs", 1),
            ("native/state_file.rs", 4),
            ("paths.rs", 3),
            ("procs/win/keep.rs", 1),
            ("pty/probe.rs", 11),
            ("pty/start.rs", 4),
            ("questions/store.rs", 1),
            ("records.rs", 6),
            ("relay.rs", 1),
        ];
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (mut found, mut writing) = (Vec::new(), Vec::new());
        let mut folders = vec![src.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let name = path.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
                if !name.ends_with(".rs")
                    || name.starts_with("uninstall")
                    || name.contains("test")
                    || name == "live.rs"
                    || name == "golden.rs"
                {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                let code = text.split("mod tests {\n").next().unwrap();
                let code: String = code.lines().filter(|line| !line.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
                for needle in NEEDLES {
                    let times = code.matches(needle).count();
                    if times > 0 {
                        found.push((*needle, name.clone(), times));
                    }
                }
                for top in code.split("data_dir().join(\"").skip(1).filter_map(|rest| rest.split('"').next()) {
                    // Kept in an environment's volume alone.
                    let elsewhere = top == "guest-retirement.json" || top.contains("test");
                    assert!(elsewhere || crate::paths::tonarius_own(top, ""), "{name}: {top}");
                }
                let of_a_cli = name == "cli.rs" || name.starts_with("cli/") || name.ends_with("/cli.rs");
                let times: usize = WRITES.iter().map(|write| code.matches(write).count()).sum();
                if times > 0 && (of_a_cli || REACHED.iter().any(|(_, file, _)| *file == name)) {
                    writing.push((name, times));
                }
            }
        }
        found.sort();
        let known: Vec<_> = REACHED.iter().map(|(needle, name, times)| (*needle, name.to_string(), *times)).collect();
        assert_eq!(found, known);
        writing.sort();
        let known: Vec<_> = WRITING.iter().map(|(name, times)| (name.to_string(), *times)).collect();
        assert_eq!(writing, known);
        for needle in NEEDLES {
            assert!(found.iter().any(|(reached, ..)| reached == needle), "{needle} is nowhere");
        }
    }

    /// How the code names them.
    #[cfg(not(windows))]
    const NEEDLES: &[&str] = &[
        "KEPT_JOBS_DIR",
        "(PAGES_DIR",
        "(PROFILES_DIR",
        "PLUGINS_DIR",
        "SPILL_DIR",
        "ASIDE)",
        "ASK_CWD",
        "CLAUDE_CONFIG_LOCKS)",
        "core_dir()",
        "join(\"hooks\")",
        "join(\"mcp\")",
        "join(\"tied-jobs\")",
        "[\"hooks\", \"mcp\"]",
        "make_in(",
        "data.join(DIR)",
        "state_file::DIR",
        "notes_dir()",
        "notes_of(",
        "open_updates(",
        "own_child_dir(CACHE)",
    ];

    /// How the code makes a file or a folder.
    #[cfg(not(windows))]
    const WRITES: &[&str] = &[
        "write_private",
        "create_private",
        "open_private",
        "fs::write(",
        "fs::rename(",
        "hard_link(",
        "File::create",
        ".create_new(",
        ".create(true)",
        "create_dir",
        "unpack_in(",
        "link_dir(",
    ];
}

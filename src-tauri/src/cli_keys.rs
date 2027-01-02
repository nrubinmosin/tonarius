//! The person's own key bindings, for the window's Shortcuts page: read from
//! an account's `keybindings.json` (Claude Code) or the `[tui.keymap]` tables
//! of its `config.toml` (Codex), and never written. `config.toml` can hold
//! tokens, so only the bindings leave, and an error says where a file stops
//! making sense, not what is there.

use crate::held::Dir;
use crate::provider::Provider;
use serde_json::Value;
use std::io::{ErrorKind, Read};
use std::path::Path;
use tonarius_window::shortcuts::own::{plain, reason, Own, OwnFile, OwnKeys, MAX_BINDINGS, MAX_KEYS};

/// Claude Code's file holds bindings and nothing else.
const CLAUDE_MAX: u64 = 1024 * 1024;

/// `session`: the chat whose version is wanted.
pub(crate) fn cli_keybindings(provider: Provider, name: String, session: Option<String>) -> Result<OwnKeys, String> {
    let root = crate::accounts::accounts_root()?;
    let mut keys = read(&root, provider, &name)?;
    keys.chat_version = session.and_then(|id| crate::cli::session_version(&id)).map(|v| plain(&v));
    Ok(keys)
}

fn read(root: &Path, provider: Provider, name: &str) -> Result<OwnKeys, String> {
    crate::accounts::validate_name(name)?;
    let account = root.join(provider.accounts_dir()).join(name);
    let held = crate::accounts::held_local_account(root, &account)?;
    let (file, max) = match provider {
        Provider::Claude => ("keybindings.json", CLAUDE_MAX),
        Provider::Codex => ("config.toml", crate::boundary::SETTINGS_MAX),
    };
    let read = match text(&held, file, max) {
        Ok(None) => OwnFile::Missing,
        Ok(Some(text)) => match provider {
            Provider::Claude => claude(&text),
            Provider::Codex => codex(&text),
        }
        .unwrap_or_else(|why| OwnFile::Unread { why }),
        Err(why) => OwnFile::Unread { why: reason(&why) },
    };
    Ok(OwnKeys { path: account.join(file).to_string_lossy().into_owned(), file: read, chat_version: None })
}

fn text(dir: &Dir, name: &str, max: u64) -> Result<Option<String>, String> {
    let file = match dir.open_file(name) {
        Ok(None) => return Ok(None),
        Ok(Some(file)) => file,
        Err(e) if e.kind() == ErrorKind::InvalidInput => {
            return Err("it is a link or not a regular file, which Tonarius does not follow here".into());
        }
        Err(e) => return Err(e.to_string()),
    };
    // Its other name can stand outside the account, as a link's target does.
    if !Dir::single_link(&file).map_err(|e| e.to_string())? {
        return Err("it has more than one hard link, which Tonarius does not read here".into());
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max {
        return Err(format!("it is larger than {} MiB", max / (1024 * 1024)));
    }
    let text = String::from_utf8(bytes).map_err(|_| "it is not UTF-8 text")?;
    Ok(Some(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)))
}

/// The bindings as they are found, up to the most passed on.
#[derive(Default)]
struct Found {
    bindings: Vec<Own>,
    cut: bool,
}

impl Found {
    fn add(&mut self, own: Own) {
        if self.bindings.len() < MAX_BINDINGS {
            self.bindings.push(own);
        } else {
            self.cut = true;
        }
    }

    fn file(self) -> OwnFile {
        OwnFile::Read { bindings: self.bindings, cut: self.cut }
    }
}

const UNKNOWN_FORM: &str = "its bindings are not in a form Tonarius knows";

fn claude(text: &str) -> Result<OwnFile, String> {
    // An empty file binds nothing.
    if text.trim().is_empty() {
        return Ok(Found::default().file());
    }
    if crate::account_settings::crowded(Provider::Claude, text) {
        return Err("it holds too much to be read here".into());
    }
    let config: Value =
        serde_json::from_str(text).map_err(|e| format!("it does not parse as JSON (line {}, column {})", e.line(), e.column()))?;
    let blocks = config.get("bindings").and_then(Value::as_array).ok_or(UNKNOWN_FORM)?;
    let mut found = Found::default();
    for block in blocks {
        let context = block.get("context").and_then(Value::as_str);
        let Some(keys) = block.get("bindings").and_then(Value::as_object) else {
            found.add(Own { context: plain(context.unwrap_or_default()), action: None, keys: Vec::new(), odd: true });
            continue;
        };
        for (key, does) in keys {
            found.add(Own {
                context: plain(context.unwrap_or_default()),
                action: does.as_str().map(plain),
                keys: vec![plain(key)],
                odd: context.is_none() || !(does.is_null() || does.is_string()),
            });
        }
    }
    Ok(found.file())
}

fn codex(text: &str) -> Result<OwnFile, String> {
    if crate::account_settings::crowded(Provider::Codex, text) {
        return Err("it holds too much to be read here".into());
    }
    let config = text.parse::<toml_edit::DocumentMut>().map_err(|e| format!("it {}", crate::codex::config::toml_unparsed(text, &e)))?;
    let Some(keymap) = config.get("tui").and_then(|tui| tui.get("keymap")) else { return Ok(Found::default().file()) };
    let keymap = keymap.as_table_like().ok_or(UNKNOWN_FORM)?;
    let mut found = Found::default();
    for (context, actions) in keymap.iter() {
        let Some(actions) = actions.as_table_like() else {
            found.add(Own { context: plain(context), action: None, keys: Vec::new(), odd: true });
            continue;
        };
        for (action, keys) in actions.iter() {
            let (keys, odd) = codex_keys(keys);
            found.add(Own { context: plain(context), action: Some(plain(action)), keys, odd });
        }
    }
    Ok(found.file())
}

/// One key or a list of them, and whether it is neither.
fn codex_keys(item: &toml_edit::Item) -> (Vec<String>, bool) {
    if let Some(key) = item.as_str() {
        return (vec![plain(key)], false);
    }
    let Some(list) = item.as_array() else { return (Vec::new(), true) };
    let keys = list.iter().take(MAX_KEYS).filter_map(|key| key.as_str()).map(plain).collect::<Vec<_>>();
    let odd = keys.len() != list.len();
    (keys, odd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// An accounts root of the test's own with an account of each CLI.
    fn root(tag: &str) -> PathBuf {
        let root = Path::new(&crate::golden::project()).join(tag);
        for provider in [Provider::Claude, Provider::Codex] {
            std::fs::create_dir_all(root.join(provider.accounts_dir()).join("work")).unwrap();
        }
        root
    }

    fn file(root: &Path, provider: Provider) -> PathBuf {
        let name = if provider == Provider::Claude { "keybindings.json" } else { "config.toml" };
        root.join(provider.accounts_dir()).join("work").join(name)
    }

    fn of(root: &Path, provider: Provider) -> OwnFile {
        let keys = read(root, provider, "work").unwrap();
        assert!(keys.valid(), "{keys:?}");
        assert_eq!(Path::new(&keys.path), file(root, provider));
        keys.file
    }

    fn own(context: &str, action: Option<&str>, keys: &[&str]) -> Own {
        Own { context: context.into(), action: action.map(Into::into), keys: keys.iter().map(|k| (*k).into()).collect(), odd: false }
    }

    fn why(file: OwnFile) -> String {
        match file {
            OwnFile::Unread { why } => why,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_account_with_no_file_has_none_of_its_own() {
        let root = root("keys-none");
        for provider in [Provider::Claude, Provider::Codex] {
            assert_eq!(of(&root, provider), OwnFile::Missing);
            std::fs::write(file(&root, provider), "").unwrap();
            assert_eq!(of(&root, provider), OwnFile::Read { bindings: vec![], cut: false });
        }
        for name in ["..", "gone", "a/b", ""] {
            assert!(read(&root, Provider::Claude, name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn claude_codes_bindings_are_read_and_nothing_else_of_the_file() {
        let root = root("keys-claude");
        let path = file(&root, Provider::Claude);
        std::fs::write(
            &path,
            r#"{"secret":"abc","bindings":[
                {"context":"Chat","bindings":{"ctrl+e":"chat:externalEditor","ctrl+s":null,"ctrl+u":7}},
                {"context":"Chat"},
                {"bindings":{"a":"b"}}
            ]}"#,
        )
        .unwrap();
        let before = std::fs::read(&path).unwrap();
        let odd = |own: Own| Own { odd: true, ..own };
        assert_eq!(
            of(&root, Provider::Claude),
            OwnFile::Read {
                bindings: vec![
                    own("Chat", Some("chat:externalEditor"), &["ctrl+e"]),
                    own("Chat", None, &["ctrl+s"]),
                    odd(own("Chat", None, &["ctrl+u"])),
                    odd(own("Chat", None, &[])),
                    odd(own("", Some("b"), &["a"])),
                ],
                cut: false
            }
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn codexs_bindings_are_read_and_nothing_else_of_its_config() {
        let root = root("keys-codex");
        std::fs::write(
            file(&root, Provider::Codex),
            "model = 'x'\n[mcp_servers.a]\nbearer_token = 'hush'\n[tui.keymap]\nvim = 3\n[tui.keymap.global]\ncopy = 'ctrl-y'\n\
             [tui.keymap.composer]\nsubmit = ['ctrl-enter', 'ctrl-x ctrl-s']\nqueue = []\nundo = 5\nredo = ['f7', 1]\n",
        )
        .unwrap();
        let read = of(&root, Provider::Codex);
        assert!(!format!("{read:?}").contains("hush"));
        let odd = |own: Own| Own { odd: true, ..own };
        assert_eq!(
            read,
            OwnFile::Read {
                bindings: vec![
                    odd(own("vim", None, &[])),
                    own("global", Some("copy"), &["ctrl-y"]),
                    own("composer", Some("submit"), &["ctrl-enter", "ctrl-x ctrl-s"]),
                    own("composer", Some("queue"), &[]),
                    odd(own("composer", Some("undo"), &[])),
                    odd(own("composer", Some("redo"), &["f7"])),
                ],
                cut: false
            }
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_says_why_and_nothing_of_what_it_holds() {
        let root = root("keys-broken");
        for (provider, text, says) in [
            (Provider::Claude, "{\n  hush", "line 2, column 3"),
            (Provider::Claude, r#"{"hush":1}"#, "a form Tonarius knows"),
            (Provider::Claude, "[]", "a form Tonarius knows"),
            (Provider::Codex, "a = 1\nhush = = 2", "line 2, column"),
            (Provider::Codex, "tui.keymap = 'hush'", "a form Tonarius knows"),
        ] {
            std::fs::write(file(&root, provider), text).unwrap();
            let why = why(of(&root, provider));
            assert!(why.contains(says) && !why.contains("hush"), "{why}");
        }
        for provider in [Provider::Claude, Provider::Codex] {
            std::fs::write(file(&root, provider), [0xff, 0xfe, 0x00]).unwrap();
            assert!(why(of(&root, provider)).contains("UTF-8"));
            std::fs::write(file(&root, provider), "[".repeat(200_000)).unwrap();
            assert!(why(of(&root, provider)).contains("too much"));
            std::fs::remove_file(file(&root, provider)).unwrap();
            std::fs::create_dir(file(&root, provider)).unwrap();
            assert!(!why(of(&root, provider)).is_empty());
        }
    }

    #[test]
    fn sizes_and_counts_are_bounded() {
        let root = root("keys-large");
        let path = file(&root, Provider::Claude);
        std::fs::write(&path, " ".repeat(CLAUDE_MAX as usize + 1)).unwrap();
        assert!(why(of(&root, Provider::Claude)).contains("larger than 1 MiB"));
        let long = "x".repeat(5000);
        let many = (0..MAX_BINDINGS + 1).map(|i| format!(r#""{i}{long}":"a""#)).take(150).collect::<Vec<_>>().join(",");
        std::fs::write(&path, format!(r#"{{"bindings":[{{"context":"Chat","bindings":{{{many}}}}}]}}"#)).unwrap();
        // `of` checks each text against the bounds.
        assert!(matches!(of(&root, Provider::Claude), OwnFile::Read { bindings, cut: false } if bindings.len() == 150));
        let many = (0..MAX_BINDINGS + 1).map(|i| format!(r#""{i}":"a""#)).collect::<Vec<_>>().join(",");
        std::fs::write(&path, format!(r#"{{"bindings":[{{"context":"Chat","bindings":{{{many}}}}}]}}"#)).unwrap();
        assert!(matches!(of(&root, Provider::Claude), OwnFile::Read { bindings, cut: true } if bindings.len() == MAX_BINDINGS));
        let keys = vec!["'a'"; MAX_KEYS + 1].join(",");
        std::fs::write(file(&root, Provider::Codex), format!("[tui.keymap.list]\naccept = [{keys}]\n")).unwrap();
        assert!(
            matches!(of(&root, Provider::Codex), OwnFile::Read { bindings, .. } if bindings[0].odd && bindings[0].keys.len() == MAX_KEYS)
        );
    }

    #[test]
    fn a_link_in_the_files_place_is_not_followed() {
        let root = root("keys-link");
        let aside = root.join("aside.json");
        std::fs::write(&aside, r#"{"bindings":[]}"#).unwrap();
        let path = file(&root, Provider::Claude);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&aside, &path).unwrap();
        #[cfg(windows)]
        if std::os::windows::fs::symlink_file(&aside, &path).is_err() {
            eprintln!("not checked: this account may not make links");
            return;
        }
        assert!(why(of(&root, Provider::Claude)).contains("a link"));
    }

    #[test]
    fn a_file_with_another_name_elsewhere_is_not_read() {
        let root = root("keys-hard-link");
        for (provider, text) in [(Provider::Claude, r#"{"bindings":[]}"#), (Provider::Codex, "[tui.keymap.list]\naccept = 'a'\n")] {
            let (aside, path) = (root.join(format!("aside-{provider:?}")), file(&root, provider));
            std::fs::write(&aside, text).unwrap();
            std::fs::hard_link(&aside, &path).unwrap();
            assert!(why(of(&root, provider)).contains("more than one hard link"), "{provider:?}");
            std::fs::remove_file(&aside).unwrap();
            assert!(matches!(of(&root, provider), OwnFile::Read { .. }), "{provider:?}");
        }
    }
}

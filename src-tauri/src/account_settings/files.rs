//! An account's settings file, found, checked and written.

use super::*;

pub(super) fn config_file(provider: Provider, account_path: &str) -> Result<PathBuf, String> {
    match provider {
        Provider::Claude => claude_file(account_path),
        Provider::Codex => crate::codex::config::account_file(account_path),
    }
}

fn claude_file(account_path: &str) -> Result<PathBuf, String> {
    if account_path.is_empty() {
        return Err("No account selected".into());
    }
    Ok(Path::new(account_path).join("settings.json"))
}

/// A settings file's new text, written to a sibling temp file and on disk
/// before it is renamed (`place`), so that neither a crash mid-write nor a
/// power cut leaves the person's file cut short or empty.
pub(super) struct Staged {
    tmp: PathBuf,
    path: PathBuf,
}

impl Staged {
    /// Takes as long as the drive does (`secret::flush`): never under
    /// `editing()` or an account's hold, which chats that start wait for.
    pub(super) fn new(path: &Path, text: &str) -> Result<Self, String> {
        use std::io::Write;
        // A temp file of this write's own: two writers sharing one could
        // rename the other's half-written bytes into place (the start-up sync
        // runs on a thread of its own beside the window's commands).
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".{}-{}.tmp", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let staged = Self { tmp: PathBuf::from(tmp), path: path.to_path_buf() };
        let write = || {
            let mut file = std::fs::File::create(&staged.tmp)?;
            file.write_all(text.as_bytes())?;
            crate::secret::flush(&file, path)
        };
        write().map_err(|e: std::io::Error| e.to_string())?;
        Ok(staged)
    }

    pub(super) fn place(self) -> Result<(), String> {
        std::fs::rename(&self.tmp, &self.path).map_err(|e| e.to_string())
    }
}

/// One not put in place leaves nothing behind: a rename refused (the CLI
/// holding the file), a write cut short, a text no longer wanted.
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.tmp);
    }
}

#[cfg(test)]
#[test]
fn a_settings_file_is_on_disk_before_it_takes_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    let staged = Staged::new(&file, "{}").unwrap();
    assert_eq!(crate::secret::flushes::of(&file), 1);
    assert!(!file.exists());
    staged.place().unwrap();
    drop(Staged::new(&file, "[]").unwrap());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no temp file left");
}

/// Whether `text` is a settings file this provider can read: a JSON object
/// for Claude Code, TOML for Codex. The message says where it breaks, and
/// for TOML nothing of what is there (codex/config.rs `toml_unparsed`): it
/// goes to the log, and the parent's file may be a link to one that is no
/// config.
pub(super) fn check_config(provider: Provider, text: &str) -> Result<(), String> {
    parse_config(provider, text).map(|_| ()).map_err(|e| e.to_string())
}

#[derive(Debug, Serialize)]
pub(crate) struct ConfigProblem {
    message: &'static str,
    pub(super) line: usize,
    pub(super) column: usize,
}

impl std::fmt::Display for ConfigProblem {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{} (line {}, column {})", self.message, self.line, self.column)
    }
}

pub(super) enum Parsed {
    Json,
    Toml(DocumentMut),
}

pub(super) fn parse_config(provider: Provider, text: &str) -> Result<Parsed, ConfigProblem> {
    match provider {
        Provider::Claude => match serde_json::from_str::<Value>(text) {
            Ok(value) if value.is_object() => Ok(Parsed::Json),
            Ok(_) => Err(ConfigProblem { message: "settings.json must contain one JSON object", line: 1, column: 1 }),
            Err(error) => {
                let detail = error.to_string();
                let message = if detail.contains("surrogate")
                    || detail.contains("unexpected end of hex escape")
                    || detail.contains("number out of range")
                {
                    "Tonarius cannot parse this JSON number or Unicode escape. Claude Code may still accept it."
                } else {
                    "does not parse as JSON"
                };
                Err(ConfigProblem { message, line: error.line().max(1), column: error.column().max(1) })
            }
        },
        Provider::Codex => text.parse().map(Parsed::Toml).map_err(|error| {
            let (line, column) = crate::codex::config::toml_error_position(text, &error).unwrap_or((1, 1));
            ConfigProblem { message: "does not parse as TOML", line, column }
        }),
    }
}

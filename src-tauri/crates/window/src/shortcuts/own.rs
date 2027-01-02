//! A person's own bindings as a core reads them from an account's file
//! (the core's cli_keys.rs), for This PC's accounts and an environment's alike.

use crate::kit::text::{unsafe_text, visible};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `{ provider, name, session }`: an `OwnKeys`.
pub const COMMAND: &str = "cli_keybindings";

/// The most bindings read from a file. Both CLIs' defaults come to under 300.
pub const MAX_BINDINGS: usize = 500;
/// The most keys of one binding.
pub const MAX_KEYS: usize = 16;
/// The longest key, context or action passed on, in characters.
pub const MAX_TEXT: usize = 120;
const MAX_PATH: usize = 4096;
const MAX_WHY: usize = 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnKeys {
    /// The file looked for, whether or not it is there: as it is, to open it by.
    pub path: String,
    pub file: OwnFile,
    /// The version the chat asked about runs.
    pub chat_version: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "camelCase", deny_unknown_fields)]
pub enum OwnFile {
    /// No file.
    Missing,
    /// `cut`: the file holds more than `bindings` does.
    Read { bindings: Vec<Own>, cut: bool },
    /// Why, in words, with nothing the file says.
    Unread { why: String },
}

/// One binding as the file gives it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Own {
    pub context: String,
    /// None: the key is given no action (Claude Code's `null`).
    pub action: Option<String>,
    /// Claude Code binds one key to an action; Codex gives an action all its
    /// keys, and none to leave it without.
    pub keys: Vec<String>,
    /// Not in a form the CLI's bindings are known to take.
    pub odd: bool,
}

/// `text` as passed on: at most `MAX_TEXT` characters, and what does not show
/// spelled out, since it goes on a page that is trusted.
pub fn plain(text: &str) -> String {
    spelled(text, MAX_TEXT)
}

/// The same for what went wrong, which can name the file.
pub fn reason(text: &str) -> String {
    spelled(text, MAX_WHY)
}

fn spelled(text: &str, max: usize) -> String {
    // No more is read than can be shown.
    let text = text.chars().take(max + 1).collect::<String>();
    let mut shown = visible(&text);
    if shown.chars().count() > max {
        shown = shown.chars().take(max - 1).chain(['…']).collect();
    }
    shown
}

fn bounded(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.chars().any(unsafe_text)
}

impl OwnKeys {
    /// Whether a core may have answered this: within the bounds above, and
    /// with nothing in it that hides.
    pub fn valid(&self) -> bool {
        let file = match &self.file {
            OwnFile::Missing => true,
            OwnFile::Unread { why } => !why.is_empty() && bounded(why, MAX_WHY),
            OwnFile::Read { bindings, .. } => {
                bindings.len() <= MAX_BINDINGS
                    && bindings.iter().all(|own| {
                        bounded(&own.context, MAX_TEXT)
                            && own.action.as_deref().is_none_or(|action| bounded(action, MAX_TEXT))
                            && own.keys.len() <= MAX_KEYS
                            && own.keys.iter().all(|key| bounded(key, MAX_TEXT))
                    })
            }
        };
        file && !self.path.is_empty()
            && self.path.chars().count() <= MAX_PATH
            && self.chat_version.as_deref().is_none_or(|v| !v.is_empty() && bounded(v, MAX_TEXT))
    }

    pub fn read(value: Value) -> Result<Self, String> {
        serde_json::from_value::<Self>(value)
            .ok()
            .filter(Self::valid)
            .ok_or_else(|| "the answer is not in a form this version of Tonarius knows".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bindings: Vec<Own>) -> OwnKeys {
        OwnKeys { path: "/home/me/keybindings.json".into(), file: OwnFile::Read { bindings, cut: false }, chat_version: None }
    }

    fn own(key: &str) -> Own {
        Own { context: "Chat".into(), action: Some("chat:submit".into()), keys: vec![key.into()], odd: false }
    }

    #[test]
    fn text_is_cut_and_what_hides_is_shown_by_its_number() {
        assert_eq!(plain("ctrl+a"), "ctrl+a");
        assert_eq!(plain("a\u{202e}b\n"), "a\\u{202e}b\\u{a}");
        let long = plain(&"x".repeat(10_000));
        assert_eq!(long.chars().count(), MAX_TEXT);
        assert!(long.ends_with('…'));
        for text in ["\u{202e}".repeat(500), "<b>&amp;".repeat(90), "é".repeat(MAX_TEXT)] {
            assert!(read(vec![own(&plain(&text))]).valid(), "{text}");
        }
    }

    #[test]
    fn an_answer_past_the_bounds_is_none() {
        assert!(read(vec![own("ctrl+a"); MAX_BINDINGS]).valid());
        assert!(!read(vec![own("ctrl+a"); MAX_BINDINGS + 1]).valid());
        assert!(!read(vec![own(&"x".repeat(MAX_TEXT + 1))]).valid());
        assert!(!read(vec![own("a\u{202e}")]).valid());
        assert!(!read(vec![Own { keys: vec!["a".into(); MAX_KEYS + 1], ..own("a") }]).valid());
        assert!(!OwnKeys { path: String::new(), ..read(vec![]) }.valid());
        assert!(!OwnKeys { chat_version: Some("2\u{200b}".into()), ..read(vec![]) }.valid());
        let value = serde_json::to_value(read(vec![own("ctrl+a")])).unwrap();
        assert_eq!(OwnKeys::read(value.clone()), Ok(read(vec![own("ctrl+a")])));
        let mut more = value;
        more["text"] = "the whole file".into();
        assert!(OwnKeys::read(more).is_err());
    }
}

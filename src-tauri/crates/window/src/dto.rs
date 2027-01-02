//! What the host's answers and events carry, as the window reads them.
//! tonarius_lib's tests serialize its own types and read them back as these, so
//! the two cannot drift apart.

use serde::{Deserialize, Serialize};

pub use crate::environments::Environments;

mod properties;
pub use properties::*;

/// Something a skill does beyond its text, such as a tool it allows itself
/// (`library/skill_runs.rs` in tonarius_lib).
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillRun {
    /// Tonarius's words, with the file's path in quotes.
    pub says: String,
    /// The skill's own words, such as a command. Drawn apart from Tonarius's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// Why Accept all leaves an edit that brings one. Review shows them in its place.
pub const SKILL_RUNS: &str = "It can run commands or allow tools without asking. Review it separately.";

/// What a chat's last report leaves with its person, by the words its last line
/// ends on (`agents/question.rs` in tonarius_lib). Beside the chat's state, never part of it.
#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Question {
    /// How many it says there are; 0 where it says only that it waits.
    pub count: u32,
    /// The same line says that the chat waits for them.
    pub waits: bool,
    /// Or that it works on meanwhile. With neither, only that there are questions.
    pub goes_on: bool,
    /// The report it stands on: what a clear by hand names.
    pub key: String,
    /// The report it was last worth telling the person of: another one than
    /// was told is told once.
    pub tell: String,
}

/// A standalone heading looked for in reports. This preference comes from
/// the window, including when the report lives in an environment.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String")]
pub struct ReportQuestionHeading(String);

impl Default for ReportQuestionHeading {
    fn default() -> Self {
        Self("QUESTIONS".into())
    }
}

impl TryFrom<String> for ReportQuestionHeading {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        const BAD: &str = "The report question heading must have words on one line of at most 80 characters.";
        if value.trim().chars().count() > 80 || value.contains(|c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
            return Err(BAD);
        }
        let heading = Self::words(&value);
        if heading.trim_matches(['`', '~']).trim().is_empty() || heading.starts_with('>') {
            return Err(BAD);
        }
        Ok(Self(heading.into()))
    }
}

impl ReportQuestionHeading {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Also recognizes an inline code span delimited with multiple backticks.
    pub fn words(text: &str) -> &str {
        let text = bare(text);
        let width = text.bytes().take_while(|b| *b == b'`').count();
        if width > 1 && text.len() > width * 2 && text.bytes().rev().take_while(|b| *b == b'`').count() == width {
            bare(&text[width..text.len() - width])
        } else {
            text
        }
    }
}

/// The byte cursor in an opaque conversation identity, and the digest of
/// the exact report before any truncation. No filesystem path crosses the wire.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportQuestionSource {
    pub key: String,
    pub conversation: String,
    pub cursor: u64,
    pub digest: String,
}

/// How confidently the report could be divided into separate questions.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReportQuestionKind {
    List,
    Section,
    Tail,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReportQuestionItem {
    pub marker: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum ReportQuestions {
    /// The same badge can be requested again after temporary contention.
    Busy,
    Unavailable,
    Available {
        source: ReportQuestionSource,
        text: String,
        truncated: bool,
        kind: ReportQuestionKind,
        items: Vec<ReportQuestionItem>,
        before_items: String,
        after_items: String,
        from_badge: bool,
    },
}

impl ReportQuestions {
    pub const TEXT_MAX: usize = 128 * 1024;
    pub const TAIL_MAX: usize = 16 * 1024;
    pub const ITEMS_MAX: usize = 999;
    pub const WAIT: std::time::Duration = std::time::Duration::from_secs(3);

    pub(crate) fn fits(&self) -> bool {
        let Self::Available { source, text, truncated, kind, items, before_items, after_items, .. } = self else { return true };
        let digest = |value: &str| value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit());
        let item_bytes = items.iter().map(|item| item.text.len()).sum::<usize>();
        !source.key.is_empty()
            && source.key.len() <= 20
            && source.key.bytes().all(|b| b.is_ascii_digit())
            && digest(&source.conversation)
            && digest(&source.digest)
            && !text.is_empty()
            && text.len() <= Self::TEXT_MAX
            && item_bytes + before_items.len() + after_items.len() <= text.len()
            && match kind {
                ReportQuestionKind::List => {
                    !*truncated
                        && !items.is_empty()
                        && items.len() <= Self::ITEMS_MAX
                        && items
                            .iter()
                            .all(|item| !item.text.is_empty() && item.marker.as_ref().is_some_and(|m| !m.is_empty() && m.len() <= 10))
                        && text.contains(
                            [before_items.as_str()]
                                .into_iter()
                                .chain(items.iter().map(|item| item.text.as_str()))
                                .chain([after_items.as_str()])
                                .collect::<String>()
                                .as_str(),
                        )
                }
                ReportQuestionKind::Section => {
                    before_items.is_empty()
                        && after_items.is_empty()
                        && matches!(items.as_slice(), [item]
                        if item.marker.is_none() && !*truncated && !item.text.is_empty() && text.contains(item.text.as_str()))
                }
                ReportQuestionKind::Tail => {
                    before_items.is_empty()
                        && after_items.is_empty()
                        && matches!(items.as_slice(), [item]
                    if item.marker.is_none() && !item.text.is_empty() && item_bytes <= Self::TAIL_MAX
                        && text.ends_with(item.text.as_str()) && (!*truncated || item_bytes == text.len()))
                }
            }
    }
}

/// The texts a report's last line is held against (`agents/question.rs` in
/// tonarius_lib): one of them there, and the chat waits for its person. A text
/// ending in a colon takes a number, and 0 is no question.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct WaitingTexts {
    pub on: bool,
    pub texts: Vec<String>,
}

impl Default for WaitingTexts {
    fn default() -> Self {
        Self { on: true, texts: vec!["AWAITING OPERATOR".into(), "QUESTIONS:".into()] }
    }
}

/// `text` without the marks Markdown sets words off with: emphasis, a heading,
/// and one pair of backticks round the whole of it.
pub fn bare(text: &str) -> &str {
    let mut text = text;
    loop {
        let was = text;
        text = text.trim().trim_matches(['*', '_', '#']).trim();
        if let Some(inner) = text.strip_prefix('`').and_then(|t| t.strip_suffix('`')).filter(|t| !t.contains('`')) {
            text = inner;
        }
        if text == was {
            return text;
        }
    }
}

impl WaitingTexts {
    /// What a part of a report's last line, or a listed text, comes to without
    /// its marks: whether it opens `STATUS:`, and the words after that.
    pub fn words(text: &str) -> (bool, &str) {
        let text = bare(text);
        text.strip_prefix("STATUS:").map_or((false, text), |rest| (true, bare(rest)))
    }

    /// How many there may be, and how long each.
    pub const MOST: usize = 20;
    pub const LONGEST: usize = 80;

    /// The texts as they are kept: trimmed, each once, none empty; or why not.
    pub fn checked(self) -> Result<Self, String> {
        let mut texts: Vec<String> = Vec::new();
        for text in self.texts.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
            if text.chars().count() > Self::LONGEST || text.chars().any(char::is_control) {
                return Err(format!("A text is one line of at most {} characters.", Self::LONGEST));
            }
            // The line is looked at part by part, so neither could ever match.
            if text.contains('\u{b7}') {
                return Err(format!(
                    "\u{201c}{text}\u{201d} is more than one part of the line. List what stands before and after \u{201c}\u{b7}\u{201d} as texts of their own."
                ));
            }
            if Self::words(text).1.is_empty() {
                return Err(format!("\u{201c}{text}\u{201d} has no words to look for."));
            }
            if !texts.iter().any(|t| t == text) {
                texts.push(text.into());
            }
        }
        if texts.len() > Self::MOST {
            return Err(format!("At most {} texts.", Self::MOST));
        }
        Ok(Self { on: self.on, texts })
    }
}

/// One stretch of PTY output up to a reattach, in the same UTF-8 byte
/// offsets as output events, at the PTY size before the repaint nudge.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BacklogPart {
    pub end: u64,
    pub rows: u16,
    pub cols: u16,
}

/// Bound the extra work and wire size even for a session repeatedly
/// moved between panes while it prints very little.
pub const MAX_REATTACHES: usize = 128;

/// The most a start hands over of the last output of a session that failed
/// (`LastOutput::text`), in bytes: a screen's worth and more.
pub const LAST_OUTPUT_MAX: usize = 16 * 1024;

/// What a chat's session before this one left on its screen as it ended with
/// an error, plain text: the pane shows it beside the terminal, never in it.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
pub struct LastOutput {
    /// The CLI's exit code; none when it could not be read.
    #[serde(default)]
    pub code: Option<u32>,
    pub text: String,
}

/// The project directory shown when the person decides whether to grant trust.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTrust {
    pub key: String,
    pub canonical_path: String,
    pub file_id: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CodexFolderTrust {
    pub trusted: bool,
    pub project: Option<ProjectTrust>,
}

/// Whether Claude Code trusts the folder a chat would start in.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ClaudeTrust {
    /// By a mark of its own.
    Own,
    /// By the mark of another folder, this one.
    Through(String),
    Asks,
    Unknown,
}

impl ClaudeTrust {
    /// The core's answer. One from before Tonarius knew the CLI's rule says only
    /// whether the folder has a mark of its own.
    pub fn read(answer: &serde_json::Value) -> Option<ClaudeTrust> {
        match answer.as_bool() {
            Some(true) => Some(ClaudeTrust::Own),
            Some(false) => Some(ClaudeTrust::Unknown),
            None => ClaudeTrust::deserialize(answer).ok(),
        }
    }

    pub fn trusted(&self) -> bool {
        matches!(self, ClaudeTrust::Own | ClaudeTrust::Through(_))
    }
}

/// A folder a Claude Code account's config marks trusted, by its name there.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeTrustedFolder {
    pub folder: String,
    pub without: ClaudeWithout,
}

/// What an interactive Claude Code does in a marked folder once its own mark
/// is gone. The mark says more than that: a run with `-p` goes by it for some
/// of the project's settings, whatever other folder is trusted.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ClaudeWithout {
    /// Trusts it all the same, through this folder.
    Through(String),
    /// Asks again.
    Asks,
    /// May trust it all the same, for all Tonarius can tell.
    Unknown,
    /// Goes by no mark under this name.
    Unused,
}

/// Claude Code reads the mode from its own settings on each start.
pub const CLAUDE_OWN_MODE: &str = "claude";

/// A guest core's refusal that lets a Codex pane offer an explicit retry.
pub const CODEX_ENVIRONMENT_SANDBOX_UNAVAILABLE: &str = "This Docker environment cannot provide the Codex sandbox. Codex needs \
    unprivileged user namespaces, which Docker's default profile does not allow. Choose danger-full-access to run within the \
    container's limits, or run the session on This PC.";

/// What the account and project select when Tonarius leaves the sandbox to Codex.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CodexOwnSandbox {
    FullAccess,
    Sandboxed,
    #[default]
    Unknown,
}

/// Tonarius's settings file, which the core has never been able to read, and why:
/// nothing starts until it can (`settings/unread.rs` in tonarius_lib).
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
pub struct SettingsUnread {
    pub path: String,
    pub why: String,
    /// It was there and did not read, and is gone now: the person may start
    /// with the defaults (`cmd::SETTINGS_DEFAULTS`).
    #[serde(default)]
    pub gone: bool,
}

/// The window's line to the core (corelink.rs `LinkState`).
#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CoreState {
    pub state: LinkState,
    #[serde(default)]
    pub core: Option<Core>,
    #[serde(default)]
    pub error: Option<String>,
    /// Counts up with every change of the line (corelink.rs `set`): a state
    /// older than one already taken is stale, however late it arrives. 0 from
    /// a host that does not count.
    #[serde(default)]
    pub revision: u64,
    /// Down, and the last core met has exited for certain.
    #[serde(default)]
    pub gone: bool,
}

impl CoreState {
    /// The same state for whoever shows it, whatever the revisions.
    pub fn shows_as(&self, other: &CoreState) -> bool {
        (self.state, &self.core, &self.error, self.gone) == (other.state, &other.core, &other.error, other.gone)
    }
}

/// A CLI version the person's yes would install (`cli_install`), and what it
/// is to the one here.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CliOffer {
    pub version: String,
    pub why: CliOfferWhy,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CliOfferWhy {
    /// There is no copy that can start.
    Missing,
    /// The one here is older than this Tonarius runs: nothing starts until it
    /// is in.
    Required,
    Newer,
}

/// Why a CLI could not be asked for something.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CliLacks {
    /// There is no copy of it.
    Missing,
    /// The one here is older than this Tonarius runs.
    BelowFloor,
}

/// The models a CLI lists for an account (`claude_models`, `codex_models`).
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelList<T> {
    pub models: Vec<T>,
    /// The list had to be asked for and could not, for want of the CLI:
    /// `models` is what was known before, or nothing.
    pub lacks: Option<CliLacks>,
}

impl<T> Default for ModelList<T> {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl<T> From<Vec<T>> for ModelList<T> {
    fn from(models: Vec<T>) -> Self {
        ModelList { models, lacks: None }
    }
}

impl CliOffer {
    /// Whether the version reads as one: an environment's core names it, and
    /// it stands on a button.
    pub fn plain(&self) -> bool {
        plain_version(&self.version)
    }
}

pub fn plain_version(version: &str) -> bool {
    (1..=64).contains(&version.len()) && version.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
}

/// Where the line to the core stands.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LinkState {
    /// Being found, started, or replaced: what asks for it waits.
    #[default]
    Starting,
    Up,
    /// It stopped, and its sessions with it.
    Down,
    /// A registered environment is stopped. Its chats stay listed.
    Stopped,
    /// One of another build runs the sessions.
    Mismatch,
    /// No core that is not run as administrator.
    Elevated,
}

/// Who the core is (ipc.rs `Welcome`; `CoreDto`).
#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Core {
    pub pid: u32,
    pub version: String,
    pub build: String,
    pub fingerprint: String,
    /// Epoch ms.
    pub started: u64,
    #[serde(default)]
    pub sessions: usize,
    /// Why it starts no session: it runs as administrator.
    #[serde(default)]
    pub refused: Option<String>,
    #[serde(default)]
    pub codex_sandbox_available: Option<bool>,
    /// An environment is in use, or the core could not tell that none is.
    #[serde(default)]
    pub environment_work: bool,
    /// Its hook listener did not start: its sessions have no hooks and none of
    /// Tonarius's tools. A core older than the word does not say.
    #[serde(default)]
    pub hooks_off: bool,
}

/// The theme the person chose.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ThemePref {
    /// As the window's appearance: the system's, on every platform.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePref {
    /// The next one the theme button goes to.
    pub fn next(self) -> ThemePref {
        match self {
            ThemePref::System => ThemePref::Light,
            ThemePref::Light => ThemePref::Dark,
            ThemePref::Dark => ThemePref::System,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ThemePref::System => "system",
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
        }
    }
}

#[cfg(test)]
mod waiting_tests {
    use super::WaitingTexts;

    #[test]
    fn the_waiting_texts_are_kept_trimmed_each_once_and_within_bounds() {
        let checked =
            |texts: &[&str]| WaitingTexts { on: true, texts: texts.iter().map(|t| (*t).into()).collect() }.checked().map(|w| w.texts);
        assert_eq!(checked(&[" ASK ", "", "ASK", "N:"]), Ok(vec!["ASK".into(), "N:".into()]));
        assert_eq!(checked(&[]), Ok(vec![]));
        assert!(checked(&["two\nlines"]).is_err());
        assert!(checked(&[&"x".repeat(WaitingTexts::LONGEST + 1)]).is_err());
        let many: Vec<String> = (0..=WaitingTexts::MOST).map(|n| n.to_string()).collect();
        assert!(checked(&many.iter().map(String::as_str).collect::<Vec<_>>()).is_err());
        // What could never match is refused, saying why; the rest is kept as typed.
        assert!(checked(&["BLOCKED \u{b7} QUESTIONS:"]).unwrap_err().contains("more than one part"));
        for empty in ["STATUS:", "**", "`STATUS:`"] {
            assert!(checked(&[empty]).unwrap_err().contains("no words"), "{empty}");
        }
        assert_eq!(checked(&["STATUS: BLOCKED", "**ASK**"]), Ok(vec!["STATUS: BLOCKED".into(), "**ASK**".into()]));
    }
}

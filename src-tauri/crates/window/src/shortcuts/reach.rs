//! What becomes of a key pressed in a chat: whether Tonarius takes it, and
//! what its CLI gets where the terminal has no code of the key's own. Worked
//! out from `mine` and the terminal's own encoder, so it cannot drift from them.

use super::mine::{Mine, Takes, taker};
use super::stroke::Stroke;
use crate::panels::Provider;
use crate::term::keys::{Key, Modes, Mods, encode};

/// What a chat's CLI runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum System {
    Windows,
    MacOs,
    Linux,
}

impl System {
    pub const HERE: System = if cfg!(windows) {
        System::Windows
    } else if cfg!(target_os = "macos") {
        System::MacOs
    } else {
        System::Linux
    };
}

pub(crate) enum Reach<'a> {
    /// The CLI gets the key as pressed.
    Sent,
    /// It does, but not when the words hold.
    SentUnless(&'static str),
    Taken(&'a Mine),
    /// The CLI gets another key.
    As(Stroke),
    /// Nothing is sent.
    Never,
}

pub(crate) fn reach<'a>(rows: &'a [Mine], stroke: &Stroke, provider: Provider, system: System) -> Reach<'a> {
    let unless = match taker(rows, stroke, system != System::Windows) {
        Some(Mine { takes: Takes::Sometimes(unless), .. }) => Some(*unless),
        Some(row) => return Reach::Taken(row),
        None => None,
    };
    if stroke.key.starts_with("wheel") {
        return Reach::Sent;
    }
    let Some(sent) = bytes(stroke, system) else { return Reach::Never };
    match first_with(&sent, provider, system).filter(|first| first != stroke) {
        Some(first) => Reach::As(first),
        None => unless.map_or(Reach::Sent, Reach::SentUnless),
    }
}

fn bytes(stroke: &Stroke, system: System) -> Option<Vec<u8>> {
    if stroke.cmd {
        return None;
    }
    if let Some(text) = stroke.types() {
        return Some(text.into_bytes());
    }
    let mods = Mods { shift: stroke.shift, alt: stroke.alt, ctrl: stroke.ctrl };
    let modes = Modes { windows_console: system == System::Windows, ..Modes::default() };
    encode(&Key { key: &stroke.key, key_char: None, mods, prefer_text: false }, modes)
}

/// The key a CLI takes `sent` for: of those that send the same, the one it
/// names first.
fn first_with(sent: &[u8], provider: Provider, system: System) -> Option<Stroke> {
    // One byte for both: Claude Code reads it as its undo, Codex as its side
    // conversation (docs/cli-compatibility.md).
    let slash = match provider {
        Provider::Claude => "ctrl-_",
        Provider::Codex => "ctrl-/",
    };
    let named = ["enter", "escape", "tab", "space", "backspace", "shift-tab", "alt-enter", "alt-backspace", "ctrl-backspace", "ctrl-space"];
    let control = ('a'..='z').map(|c| format!("ctrl-{c}"));
    let alt = ('a'..='z').map(|c| format!("alt-{c}"));
    let others = [slash, "ctrl-\\", "ctrl-]", "ctrl-^"];
    let keys = named.into_iter().map(str::to_owned).chain(others.into_iter().map(str::to_owned)).chain(control).chain(alt);
    keys.map(|key| Stroke::of(&key)).find(|stroke| bytes(stroke, system).as_deref() == Some(sent))
}

#[cfg(test)]
mod tests {
    use super::super::mine::mine;
    use super::*;

    fn says(key: &str, provider: Provider, system: System) -> String {
        match reach(&mine(), &Stroke::of(key), provider, system) {
            Reach::Sent => "sent".into(),
            Reach::SentUnless(_) => "sent, mostly".into(),
            Reach::Taken(row) => row.does.into(),
            Reach::As(other) => format!("as {}", other.shown()),
            Reach::Never => "never".into(),
        }
    }

    #[test]
    fn a_key_is_sent_or_taken_or_comes_as_another() {
        use Provider::{Claude, Codex};
        use System::{Linux, Windows};
        for (key, provider, system, says_so) in [
            ("ctrl-n", Claude, Windows, "Start a new chat"),
            ("ctrl-shift-tab", Codex, Windows, "Go to the board with chats before"),
            ("ctrl-t", Claude, Windows, "sent"),
            ("ctrl-c", Claude, Windows, "sent, mostly"),
            ("escape", Codex, Windows, "sent, mostly"),
            ("ctrl-shift-b", Claude, Windows, "as Ctrl+B"),
            ("ctrl-shift-z", Codex, Windows, "as Ctrl+Z"),
            ("ctrl-shift-z", Codex, Linux, "Undo in the prompt"),
            ("ctrl-enter", Claude, Windows, "as Enter"),
            ("ctrl-m", Claude, Linux, "as Enter"),
            ("ctrl-[", Claude, Windows, "as Esc"),
            ("ctrl-h", Codex, Windows, "as Ctrl+Backspace"),
            ("ctrl-h", Codex, Linux, "sent"),
            ("ctrl-/", Claude, Windows, "as Ctrl+_"),
            ("ctrl-/", Codex, Windows, "sent"),
            ("ctrl-_", Codex, Windows, "as Ctrl+/"),
            ("shift-space", Codex, Windows, "as Space"),
            ("shift-g", Claude, Windows, "sent"),
            ("shift-f7", Codex, Windows, "sent"),
            ("ctrl-.", Codex, Windows, "never"),
            ("cmd-k", Claude, Windows, "never"),
        ] {
            assert_eq!(says(key, provider, system), says_so, "{key} {provider:?} {system:?}");
        }
    }
}

//! A key with its modifiers, whoever wrote it: Tonarius's own bindings and a
//! key pressed (gpui's names), Claude Code's `ctrl+x ctrl+s` and Codex's
//! `ctrl-x ctrl-s` come to the same strokes, which the page compares and shows.

use gpui::Keystroke;

/// One press. `key` is gpui's name for it. A character Shift gives on a US
/// keyboard is that character without Shift, as gpui on Windows and both CLIs
/// have it: `Ctrl+Shift+-` is `Ctrl+_`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Stroke {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
    pub key: String,
}

/// Strokes one after another.
pub(crate) type Chord = Vec<Stroke>;

const SHIFTED: [(char, char); 21] = [
    ('1', '!'),
    ('2', '@'),
    ('3', '#'),
    ('4', '$'),
    ('5', '%'),
    ('6', '^'),
    ('7', '&'),
    ('8', '*'),
    ('9', '('),
    ('0', ')'),
    ('-', '_'),
    ('=', '+'),
    ('[', '{'),
    (']', '}'),
    ('\\', '|'),
    (';', ':'),
    ('\'', '"'),
    (',', '<'),
    ('.', '>'),
    ('/', '?'),
    ('`', '~'),
];

/// A key's name to gpui and as the page shows it.
const NAMED: [(&str, &str); 18] = [
    ("enter", "Enter"),
    ("escape", "Esc"),
    ("tab", "Tab"),
    ("space", "Space"),
    ("backspace", "Backspace"),
    ("delete", "Delete"),
    ("insert", "Insert"),
    ("up", "Up"),
    ("down", "Down"),
    ("left", "Left"),
    ("right", "Right"),
    ("home", "Home"),
    ("end", "End"),
    ("pageup", "PageUp"),
    ("pagedown", "PageDown"),
    ("menu", "Menu"),
    ("wheelup", "Wheel up"),
    ("wheeldown", "Wheel down"),
];

impl Stroke {
    /// `key` by gpui's name or as the one character it is.
    fn canonical(mut self) -> Stroke {
        let mut chars = self.key.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if c == ' ' {
                self.key = "space".into();
            } else if c.is_uppercase() {
                self.shift = true;
                self.key = c.to_lowercase().to_string();
            } else if SHIFTED.iter().any(|(_, shifted)| *shifted == c) {
                self.shift = false;
            } else if let Some((_, shifted)) = SHIFTED.iter().find(|(plain, _)| *plain == c && self.shift) {
                self.shift = false;
                self.key = shifted.to_string();
            }
        }
        self
    }

    /// A key as the window got it.
    pub fn pressed(ks: &Keystroke) -> Stroke {
        let m = &ks.modifiers;
        // AltGr comes as Ctrl+Alt: what it types is the key.
        if m.control
            && m.alt
            && let Some(typed) = ks.key_char.as_deref().filter(|t| t.chars().count() == 1 && *t != ks.key)
        {
            return Stroke { key: typed.into(), ..Stroke::default() }.canonical();
        }
        Stroke { ctrl: m.control, alt: m.alt, shift: m.shift, cmd: m.platform, key: ks.key.clone() }.canonical()
    }

    /// One of Tonarius's own, in gpui's words (`ctrl-shift-n`).
    pub fn of(keys: &str) -> Stroke {
        let (mut stroke, mut key) = (Stroke::default(), keys);
        while let Some((modifier, rest)) = key.split_once('-').filter(|(_, rest)| !rest.is_empty()) {
            match modifier {
                "ctrl" => stroke.ctrl = true,
                "alt" => stroke.alt = true,
                "shift" => stroke.shift = true,
                "cmd" => stroke.cmd = true,
                _ => unreachable!("{keys} is a key of Tonarius's own"),
            }
            key = rest;
        }
        stroke.key = key.into();
        stroke.canonical()
    }

    fn known(&self) -> bool {
        self.key.chars().count() == 1
            || NAMED.iter().any(|(name, _)| *name == self.key)
            || self.key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n))
    }

    /// Whether it types a character rather than being a command.
    pub fn types(&self) -> Option<String> {
        if self.ctrl || self.alt || self.cmd {
            return None;
        }
        match self.key.as_str() {
            "space" => Some(" ".into()),
            key if key.chars().count() == 1 => Some(if self.shift { key.to_uppercase() } else { key.into() }),
            _ => None,
        }
    }

    pub fn shown(&self) -> String {
        let mut out = String::new();
        // With another modifier a digit's Shift is told apart, as one presses it.
        let digit = SHIFTED[..10].iter().find(|(_, shifted)| (self.ctrl || self.alt || self.cmd) && self.key == shifted.to_string());
        for (on, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, if cfg!(target_os = "macos") { "Option" } else { "Alt" }),
            (self.shift || digit.is_some(), "Shift"),
            (self.cmd, "Cmd"),
        ] {
            if on {
                out.push_str(name);
                out.push('+');
            }
        }
        out.push_str(&match (digit, NAMED.iter().find(|(name, _)| *name == self.key)) {
            (Some((digit, _)), _) => digit.to_string(),
            (_, Some((_, shown))) => (*shown).to_owned(),
            _ => self.key.to_uppercase(),
        });
        out
    }
}

pub(crate) fn shown(chord: &[Stroke]) -> String {
    chord.iter().map(Stroke::shown).collect::<Vec<_>>().join(" ")
}

/// A key of Claude Code's `keybindings.json`; None where it is none it knows.
pub(crate) fn claude(text: &str) -> Option<Chord> {
    // The space bar can be written as the space itself.
    if text == " " {
        return Some(vec![Stroke { key: "space".into(), ..Stroke::default() }]);
    }
    let chord = text.split_whitespace().map(claude_stroke).collect::<Option<Chord>>()?;
    (!chord.is_empty()).then_some(chord)
}

fn claude_stroke(text: &str) -> Option<Stroke> {
    let (modifiers, key) = match text.strip_suffix('+') {
        Some("") => ("", "+"),
        Some(before) => (before.strip_suffix('+')?, "+"),
        None => text.rsplit_once('+').unwrap_or(("", text)),
    };
    let mut stroke = Stroke::default();
    for modifier in modifiers.split('+').filter(|_| !modifiers.is_empty()) {
        match modifier.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => stroke.ctrl = true,
            "alt" | "opt" | "option" | "meta" => stroke.alt = true,
            "shift" => stroke.shift = true,
            "cmd" | "command" | "super" | "win" => stroke.cmd = true,
            _ => return None,
        }
    }
    // A capital alone is the letter with Shift; beside a modifier it is only
    // how the letter is written.
    stroke.key = if modifiers.is_empty() && key.chars().count() == 1 { key.into() } else { named(&key.to_lowercase()) };
    Some(stroke.canonical()).filter(Stroke::known)
}

/// A key of Codex's `[tui.keymap]`; None where Codex refuses it. `leader` is
/// written for the key set as the leader, which the caller puts in.
pub(crate) fn codex(text: &str) -> Option<Chord> {
    let chord = text.split_whitespace().map(codex_stroke).collect::<Option<Chord>>()?;
    let leads = |stroke: &Stroke| stroke.key == LEADER;
    (matches!(chord.len(), 1 | 2) && !chord.iter().skip(1).any(leads) && !(chord.len() == 1 && leads(&chord[0]))).then_some(chord)
}

/// The stroke `leader` stands as until the leader's own key is put in.
pub(crate) const LEADER: &str = "leader";

fn codex_stroke(text: &str) -> Option<Stroke> {
    let text = text.to_lowercase();
    if text == LEADER {
        return Some(Stroke { key: text, ..Stroke::default() });
    }
    let mut stroke = Stroke::default();
    let mut key = Vec::new();
    for part in text.split('-').filter(|part| !part.is_empty()) {
        let on = match part {
            "ctrl" | "control" => &mut stroke.ctrl,
            "alt" | "option" => &mut stroke.alt,
            "shift" => &mut stroke.shift,
            "super" | "cmd" | "command" => &mut stroke.cmd,
            _ => {
                key.push(part);
                continue;
            }
        };
        if *on || !key.is_empty() {
            return None;
        }
        *on = true;
    }
    stroke.key = match key.join("-").as_str() {
        "" => return None,
        "minus" => "-".into(),
        "page-up" | "pgup" => "pageup".into(),
        "page-down" | "pgdn" => "pagedown".into(),
        key => named(key),
    };
    Some(stroke.canonical()).filter(Stroke::known)
}

fn named(key: &str) -> String {
    match key {
        "esc" => "escape",
        "return" => "enter",
        "del" => "delete",
        "spacebar" => "space",
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        key => key,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(chord: Option<Chord>) -> Option<String> {
        chord.as_deref().map(shown)
    }

    #[test]
    fn one_key_written_three_ways_is_one_stroke() {
        for (gpui, claude_says, codex_says, shows) in [
            ("ctrl-n", "ctrl+n", "ctrl-n", "Ctrl+N"),
            ("ctrl-shift-n", "Shift+Control+N", "shift-control-n", "Ctrl+Shift+N"),
            ("shift-g", "G", "shift-g", "Shift+G"),
            ("escape", "esc", "esc", "Esc"),
            ("pageup", "pageup", "page-up", "PageUp"),
            ("ctrl-_", "ctrl+shift+-", "ctrl-shift-minus", "Ctrl+_"),
            ("ctrl-!", "ctrl+shift+1", "ctrl-shift-1", "Ctrl+Shift+1"),
            ("?", "shift+/", "shift-?", "?"),
            ("f12", "f12", "f12", "F12"),
            ("space", " ", "space", "Space"),
            ("alt-.", "alt+.", "alt-.", "Alt+."),
            ("ctrl-+", "ctrl++", "ctrl-+", "Ctrl++"),
        ] {
            let stroke = Stroke::of(gpui);
            assert_eq!(claude(claude_says), Some(vec![stroke.clone()]), "{claude_says}");
            assert_eq!(codex(codex_says), Some(vec![stroke.clone()]), "{codex_says}");
            let shows = if cfg!(target_os = "macos") { shows.replace("Alt", "Option") } else { shows.into() };
            assert_eq!(stroke.shown(), shows);
        }
        assert_eq!(of(claude("ctrl+x  ctrl+s")).as_deref(), Some("Ctrl+X Ctrl+S"));
        assert_eq!(of(codex("leader c")), Some("LEADER C".into()));
    }

    #[test]
    fn what_neither_cli_would_take_is_no_key() {
        for text in ["", "ctrl+", "hyper+a", "ctrl+bogus", "ctrl+x nope", "f25", "a+b"] {
            assert_eq!(claude(text), None, "{text:?}");
        }
        for text in ["", "ctrl", "ctrl-ctrl-a", "a-ctrl", "ctrl-a b c", "leader", "a leader", "bogus", "f0"] {
            assert_eq!(codex(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_character_typed_with_altgr_is_that_character() {
        let mut ks = Keystroke::parse("ctrl-alt-q").unwrap();
        assert_eq!(Stroke::pressed(&ks).shown().matches('+').count(), 2);
        ks.key_char = Some("@".into());
        assert_eq!(Stroke::pressed(&ks).shown(), "@");
    }
}

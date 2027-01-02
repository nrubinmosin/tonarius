//! Tonarius's own keys, in one table: the page's rows, and what a CLI's key is
//! held against (reach.rs). The bindings are where they act (keys.rs,
//! term/mod.rs, panels, dialogs); the tests below hold them against this table
//! both ways, and the listeners too: by the test each puts to a key where that
//! can be asked, else by a list, with the listeners themselves counted. So a
//! key added there without its row here fails one, and a row no one takes.

use super::stroke::Stroke;
use crate::keys::{layout_chord, primary_chord};

/// Whether a chat's CLI gets the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Takes {
    /// Never while the keyboard is in a chat.
    Always,
    /// Only in a chat on Linux or macOS, an environment's among them.
    OnUnix,
    /// Not when what the words say holds.
    Sometimes(&'static str),
    /// It does, or the key is of another part of the window.
    No,
}

pub(crate) struct Mine {
    pub keys: Vec<Stroke>,
    /// For a run of keys, in place of each.
    pub shown: Option<String>,
    pub does: &'static str,
    /// Where it holds.
    pub when: &'static str,
    pub takes: Takes,
    pub note: &'static str,
}

pub(crate) const WINDOW: &str = "Window";
pub(crate) const TERMINAL: &str = "Chat";
/// What Tonarius does in a CLI's place, by these words.
pub(crate) const COPY: &str = "Copy the selection";
pub(crate) const PASTE: &str = "Paste text or an image";

const LIST: &str = "Chat list";
const MENU: &str = "Chat's menu";
const PEEK: &str = "Peek";
const VIEWER: &str = "File viewer";
const PANEL: &str = "Library, Accounts";
const DIALOG: &str = "Dialog";
const NEW_CHAT: &str = "New chat";
const REQUEST: &str = "Request";
const PAGE: &str = "Shortcuts";
const PANELS: &str = "Panels and dialogs";
const CARRYING: &str = "Carrying a chat";
const FIRST_START: &str = "First start";
pub(crate) const TEXT: &str = "Text field";

fn row(keys: &[&str], does: &'static str, when: &'static str, takes: Takes) -> Mine {
    Mine { keys: keys.iter().map(|keys| Stroke::of(keys)).collect(), shown: None, does, when, takes, note: "" }
}

impl Mine {
    fn note(mut self, note: &'static str) -> Mine {
        self.note = note;
        self
    }

    fn shown(mut self, shown: String) -> Mine {
        self.shown = Some(shown);
        self
    }
}

/// `1…4` in place of the last of a run's keys.
fn run(first: &str) -> String {
    let shown = Stroke::of(first).shown();
    format!("{}1…4", shown.trim_end_matches('1'))
}

pub(crate) fn mine() -> Vec<Mine> {
    use Takes::{Always, No, OnUnix, Sometimes};
    let layouts = (1..=4).map(layout_chord).collect::<Vec<_>>();
    let layouts = layouts.iter().map(String::as_str).collect::<Vec<_>>();
    let primary = |key: &str| primary_chord(key);
    let mut rows = vec![
        row(&["ctrl-n"], "Start a new chat", WINDOW, Always),
        row(&["ctrl-shift-n"], "Start a quick chat", WINDOW, Always),
        row(&layouts, "Set how many panes the board shows", WINDOW, Always).shown(run(layouts[0])),
        row(&["ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4"], "Move to that pane; with one pane, to that chat of the list", WINDOW, {
            Sometimes("Tonarius moves to that pane where there is one")
        })
        .shown(run("ctrl-1"))
        .note("With no such pane the key goes to the chat"),
        row(&["alt-1", "alt-2", "alt-3", "alt-4"], "Peek at that pane's chat; again puts it back", WINDOW, {
            Sometimes("Tonarius peeks at that pane's chat where there is one")
        })
        .shown(run("alt-1"))
        .note("With no such pane the key goes to the chat"),
        row(&["ctrl-shift-w"], "Go to the next waiting chat", WINDOW, Always),
        row(&["ctrl-shift-l"], "Open the corner request", WINDOW, Always),
        row(&["ctrl-tab"], "Go to the next board with chats", WINDOW, Always),
        row(&["ctrl-shift-tab"], "Go to the board with chats before", WINDOW, Always),
        row(&["f6"], "Move to the chat list", WINDOW, Always),
        row(&["shift-f6"], "Move to the controls round the panes", WINDOW, Always),
        row(&[&primary("="), &primary("+")], "Make everything a step larger", WINDOW, Always),
        row(&[&primary("-")], "Make everything a step smaller", WINDOW, Always),
        row(&[&primary("0")], "Put the size back to 100%", WINDOW, Always),
        row(&["escape"], "Close what is up, one layer for each press", WINDOW, Sometimes("In a peek, Tonarius closes the peek first"))
            .note("With nothing up it goes to the chat"),
        row(&["ctrl-c"], COPY, TERMINAL, Sometimes("With text selected, Tonarius copies it instead"))
            .note("With nothing selected it goes to the CLI"),
        row(&["ctrl-shift-c", "ctrl-insert"], COPY, TERMINAL, Always),
        row(&["ctrl-v", "ctrl-shift-v", "shift-insert"], PASTE, TERMINAL, Always),
        row(&["shift-pageup", "shift-pagedown"], "Scroll a page", TERMINAL, Always),
        row(&["shift-enter"], "Insert a new line in the prompt", TERMINAL, No).note("The terminal sends it as Alt+Enter"),
        row(&["ctrl-z", "ctrl-shift-z"], "Undo in the prompt", TERMINAL, OnUnix)
            .note("In a chat on Linux or macOS, by the CLI's own key for it"),
        row(&["shift-escape"], "Send Esc to the chat in the peek", PEEK, No),
        row(&["menu", "shift-f10"], "Open the chat's menu", LIST, No),
        row(&["f2"], "Rename the chat", LIST, No),
        row(&["delete"], "Delete the chat", LIST, No).note("It asks first"),
        row(&["tab", "shift-tab", "down", "up", "right", "left"], "Move through the menu", MENU, No),
        row(&[&primary("f")], "Find in the file", VIEWER, No),
        row(&["tab", "shift-tab"], "Go to the next line or control, or the one before", VIEWER, No),
        row(&[&primary("s")], "Save the text being edited", PANEL, No),
        row(&["enter"], "Do what the main button does", DIALOG, No),
        row(&["tab", "shift-tab"], "Go to the next control, or the one before", PANELS, No),
        row(&["tab", "shift-tab"], "Go to the next control of the CLIs to download, or the one before", FIRST_START, No),
        row(&["down", "up"], "Move through a list", NEW_CHAT, No),
        row(&["enter", "space"], "Press the button the keyboard is on", REQUEST, No).note("It acts as the key comes up"),
        row(&["down", "up", "pagedown", "pageup", "home", "end"], "Scroll the request", REQUEST, No),
        row(&["down", "up", "pagedown", "pageup", "home", "end"], "Scroll the page, with the keyboard on it", PAGE, No),
        row(&["escape"], "Put the chat you carry back", CARRYING, No),
    ];
    if cfg!(target_os = "macos") {
        rows.push(row(&["cmd-c"], COPY, TERMINAL, Always));
        rows.push(row(&["cmd-v"], PASTE, TERMINAL, Always));
    }
    if cfg!(windows) {
        rows.push(row(&["alt-f4"], "Close the window", WINDOW, Always).note("Windows does this"));
        rows.push(row(&["alt-space"], "Open the window's own menu", WINDOW, Always).note("Windows does this"));
    }
    rows.extend(text_fields());
    rows
}

/// The keys of a field one types in, which its component binds: some differ
/// by system. The tests name those it binds that do nothing in Tonarius's fields.
fn text_fields() -> Vec<Mine> {
    let field = |keys: &[&str], does| row(keys, does, TEXT, Takes::No);
    let mac = cfg!(target_os = "macos");
    let by_system = |mac_keys: &'static [&'static str], keys: &'static [&'static str]| if mac { mac_keys } else { keys };
    let mut rows = vec![
        field(by_system(&["cmd-c"], &["ctrl-c", "ctrl-insert"]), "Copy"),
        field(by_system(&["cmd-x"], &["ctrl-x", "shift-delete"]), "Cut"),
        field(by_system(&["cmd-v"], &["ctrl-v", "shift-insert"]), "Paste"),
        field(by_system(&["cmd-z"], &["ctrl-z"]), "Undo"),
        field(by_system(&["cmd-shift-z"], &["ctrl-y"]), "Redo"),
        field(by_system(&["cmd-a"], &["ctrl-a"]), "Select all"),
        field(by_system(&["left", "ctrl-b"], &["left"]), "Move left"),
        field(by_system(&["right", "ctrl-f"], &["right"]), "Move right"),
        field(&["up"], "Move a line up"),
        field(&["down"], "Move a line down"),
        field(&["pageup"], "Move a page up"),
        field(&["pagedown"], "Move a page down"),
        field(by_system(&["alt-left"], &["ctrl-left"]), "Go a word back"),
        field(by_system(&["alt-right"], &["ctrl-right"]), "Go a word on"),
        field(by_system(&["home", "cmd-left", "ctrl-a"], &["home"]), "Go to the line's start"),
        field(by_system(&["end", "cmd-right", "ctrl-e"], &["end"]), "Go to the line's end"),
        field(by_system(&["cmd-up"], &["ctrl-home"]), "Go to the start of the text"),
        field(by_system(&["cmd-down"], &["ctrl-end"]), "Go to the end of the text"),
        field(if cfg!(windows) { &["shift-left", "shift-alt-left"] } else { &["shift-left"] }, "Select to the left"),
        field(if cfg!(windows) { &["shift-right", "shift-alt-right"] } else { &["shift-right"] }, "Select to the right"),
        field(&["shift-up", "shift-down"], "Select a line up or down"),
        field(
            if mac {
                &["alt-shift-left"]
            } else if cfg!(windows) {
                &["ctrl-shift-left"]
            } else {
                &["ctrl-shift-left", "alt-shift-left"]
            },
            "Select a word back",
        ),
        field(
            if mac {
                &["alt-shift-right"]
            } else if cfg!(windows) {
                &["ctrl-shift-right"]
            } else {
                &["ctrl-shift-right", "alt-shift-right"]
            },
            "Select a word on",
        ),
        field(by_system(&["shift-home", "shift-cmd-left", "ctrl-shift-a"], &["shift-home"]), "Select to the line's start"),
        field(by_system(&["shift-end", "shift-cmd-right", "ctrl-shift-e"], &["shift-end"]), "Select to the line's end"),
        field(by_system(&["cmd-shift-up"], &["ctrl-shift-home"]), "Select to the start of the text"),
        field(by_system(&["cmd-shift-down"], &["ctrl-shift-end"]), "Select to the end of the text"),
        field(
            by_system(&["backspace", "shift-backspace", "ctrl-h", "ctrl-backspace"], &["backspace", "shift-backspace"]),
            "Delete the character before",
        ),
        field(by_system(&["delete", "shift-delete"], &["delete"]), "Delete the character after"),
        field(by_system(&["alt-backspace"], &["ctrl-backspace"]), "Delete the word before"),
        field(by_system(&["alt-delete"], &["ctrl-delete"]), "Delete the word after"),
        field(&["enter", "shift-enter"], "Start a new line, where there is room for more than one"),
        field(&["tab"], "Indent the line, in an editor"),
        field(&["shift-tab"], "Take the line's indent back, in an editor"),
        field(by_system(&["cmd-]"], &["ctrl-]"]), "Indent the lines selected, in an editor"),
        field(by_system(&["cmd-["], &["ctrl-["]), "Take their indent back, in an editor"),
        field(
            if mac {
                &["cmd-alt-up", "cmd-alt-down"]
            } else if cfg!(windows) {
                &["ctrl-alt-up", "ctrl-alt-down"]
            } else {
                &["shift-alt-up", "shift-alt-down"]
            },
            "Type on the line above or below too, in an editor",
        ),
    ];
    if mac {
        rows.push(field(&["cmd-backspace"], "Delete to the line's start"));
        rows.push(field(&["cmd-delete", "ctrl-k"], "Delete to the line's end"));
        rows.push(field(&["ctrl-cmd-space"], "Open the character palette"));
    }
    rows
}

/// The row a key pressed in a chat is taken by, or may be.
pub(crate) fn taker<'a>(rows: &'a [Mine], stroke: &Stroke, unix: bool) -> Option<&'a Mine> {
    rows.iter().find(|row| {
        matches!(row.when, WINDOW | TERMINAL)
            && (row.takes != Takes::No)
            && (unix || row.takes != Takes::OnUnix)
            && row.keys.contains(stroke)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{KeyDownEvent, Keystroke, Modifiers, NoAction, TestAppContext};

    /// What the field's component binds and Tonarius's fields do nothing on: no
    /// code actions, its own search is opened by the window (Find), and Esc is
    /// the window's before it comes to a field.
    const IDLE: [&str; 9] = ["escape", "ctrl-.", "cmd-.", "ctrl-f", "cmd-f", "ctrl-h", "cmd-shift-f", "ctrl-enter", "cmd-enter"];

    /// What no binding has, and a listener takes by a test of its own that
    /// nothing here can ask: root.rs and carry.rs (Esc), term/mod.rs (the
    /// scrollback, undo on Linux), term/keys.rs (Shift+Enter).
    const LISTENED: [(&str, &[&str]); 4] = [
        (WINDOW, &["escape"]),
        (TERMINAL, &["shift-pageup", "shift-pagedown", "shift-enter", "ctrl-z", "ctrl-shift-z"]),
        (PEEK, &["shift-escape"]),
        (CARRYING, &["escape"]),
    ];

    /// What the other listeners go by, asked as they ask it, and where the
    /// table has their keys.
    const HANDLED: [(fn(&Keystroke) -> bool, &[&str]); 11] = [
        // Shift makes no difference to these two.
        (|ks| crate::keys::is_systems(ks) && !ks.modifiers.shift, &[WINDOW]),
        (|ks| crate::dialogs::new_chat_hears(ks) && (ks.key == "tab" || !ks.modifiers.shift), &[NEW_CHAT, PANELS]),
        (crate::dialogs::questions_hears, &[PANELS]),
        (crate::term::is_paste_key, &[TERMINAL]),
        (crate::sidebar::hears_on_row, &[LIST]),
        (crate::sidebar::hears_in_menu, &[MENU]),
        (crate::dialogs::keys::ours, &[REQUEST, PANELS]),
        (tabs, &[VIEWER]),
        (tabs, &[PANELS]),
        (tabs, &[FIRST_START]),
        (super::super::view::scrolls, &[PAGE]),
    ];

    /// viewer.rs, the panels' frame and first_start.rs.
    fn tabs(ks: &Keystroke) -> bool {
        crate::kit::tab_key(&KeyDownEvent { keystroke: ks.clone(), is_held: false, prefer_character_input: false }).is_some()
    }

    /// Every key with every set of modifiers a shortcut has.
    fn every_key() -> Vec<Keystroke> {
        let named = "enter escape tab space backspace delete insert up down left right home end pageup pagedown menu";
        let keys = named.split(' ').map(str::to_owned).chain((1..=12).map(|n| format!("f{n}")));
        let keys = keys.chain(('a'..='z').chain('0'..='9').chain("-=[];',./".chars()).map(String::from)).collect::<Vec<_>>();
        let all = (0..16_u8).flat_map(|bits| {
            let [control, alt, shift, platform] = [1, 2, 4, 8].map(|bit| bits & bit != 0);
            let modifiers = Modifiers { control, alt, shift, platform, function: false };
            keys.iter().map(move |key| Keystroke { modifiers, key: key.clone(), key_char: None }).collect::<Vec<_>>()
        });
        all.collect()
    }

    /// The contexts of bindings that reach a person, and where the table has them.
    const BOUND: [(&str, &[&str]); 5] = [
        (crate::keys::CONTEXT, &[WINDOW, VIEWER]),
        ("Terminal", &[TERMINAL]),
        (crate::panels::CONTEXT, &[PANEL]),
        ("TonariusDialog", &[DIALOG]),
        ("Input", &[TEXT]),
    ];

    #[gpui::test]
    fn every_binding_has_its_row_and_every_row_its_binding(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::term::bind_keys(cx);
            crate::keys::bind(cx);
            crate::panels::bind_keys(cx);
            crate::dialogs::bind_keys(cx);
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let rows = mine();
            let mut bound = Vec::new();
            for binding in keymap.bindings() {
                let Some(context) = binding.predicate().map(|predicate| predicate.to_string()) else { continue };
                if binding.action().partial_eq(&NoAction) {
                    continue;
                }
                let Some((_, places)) = BOUND.iter().find(|(name, _)| *name == context) else {
                    assert!(!context.contains("Tonarius"), "{context} has a key and no place in the table");
                    continue;
                };
                let [key] = binding.keystrokes() else { panic!("{context} binds a chord, which the table has no form for") };
                let stroke = Stroke::pressed(key.inner());
                if context == "Input" && IDLE.iter().any(|idle| Stroke::of(idle) == stroke) {
                    continue;
                }
                let has = rows.iter().any(|row| places.contains(&row.when) && row.keys.contains(&stroke));
                assert!(has, "{} in {context} has no row in shortcuts/mine.rs", stroke.shown());
                bound.push((places, stroke));
            }
            assert!(bound.len() > 60, "{} bindings", bound.len());
            let mut heard = Vec::new();
            for ks in every_key() {
                let stroke = Stroke::pressed(&ks);
                for (_, places) in HANDLED.iter().filter(|(hears, _)| hears(&ks)) {
                    let has = rows.iter().any(|row| places.contains(&row.when) && row.keys.contains(&stroke));
                    assert!(has, "{} is heard in {places:?} and has no row in shortcuts/mine.rs", stroke.shown());
                    heard.push((places, stroke.clone()));
                }
            }
            assert!(heard.len() > 20, "{} keys heard", heard.len());
            for (place, keys) in LISTENED {
                for stroke in keys.iter().map(|key| Stroke::of(key)) {
                    let has = rows.iter().any(|row| row.when == place && row.keys.contains(&stroke));
                    assert!(has, "{} in {place} has no row in shortcuts/mine.rs", stroke.shown());
                }
            }
            for row in &rows {
                let here = |(places, key): &(&&[&str], Stroke), stroke: &Stroke| places.contains(&row.when) && key == stroke;
                for stroke in &row.keys {
                    let listened =
                        LISTENED.iter().any(|(place, keys)| *place == row.when && keys.iter().any(|key| Stroke::of(key) == *stroke));
                    let is = listened || bound.iter().chain(&heard).any(|taken| here(taken, stroke));
                    assert!(is, "{} ({}) is in the table and nothing takes it", stroke.shown(), row.when);
                }
            }
        });
    }

    #[test]
    fn a_row_says_what_where_and_by_which_key() {
        let rows = mine();
        for row in &rows {
            assert!(!row.keys.is_empty() && !row.does.is_empty() && !row.when.is_empty());
            assert!(!row.does.ends_with('.') && !row.note.ends_with('.'), "{}", row.does);
        }
        // One press does one thing in one place.
        for (i, row) in rows.iter().enumerate() {
            for other in rows[..i].iter().filter(|other| other.when == row.when) {
                assert!(!row.keys.iter().any(|key| other.keys.contains(key)), "{} and {}", row.does, other.does);
            }
        }
        let undo = Stroke::of("ctrl-z");
        assert!(taker(&rows, &undo, true).is_some() && taker(&rows, &undo, false).is_none());
    }

    /// Keys heard without a binding, file by file: one more listener is one
    /// more place whose keys the table may lack. Not on Windows, whose tests
    /// run away from the sources (kit/mod.rs).
    #[cfg(not(windows))]
    #[test]
    fn a_new_listener_for_keys_is_looked_at() {
        fn count(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, usize)>) {
            for entry in std::fs::read_dir(dir).expect("the sources").flatten() {
                let path = entry.path();
                let name = path.strip_prefix(root).unwrap().display().to_string();
                if path.is_dir() {
                    count(&path, root, out);
                } else if name.ends_with(".rs") && !name.contains("test") {
                    let text = std::fs::read_to_string(&path).expect("a source");
                    let n = ["key_down", "key_up"].map(|on| [format!(".on_{on}("), format!(".capture_{on}(")]).concat();
                    let n: usize = n.iter().map(|call| text.matches(call.as_str()).count()).sum();
                    let n = n + text.matches(concat!("intercept_", "keystrokes(")).count();
                    if n > 0 {
                        out.push((name, n));
                    }
                }
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        count(&src, &src, &mut found);
        found.sort();
        let known = HEARD.map(|(file, n)| (file.to_owned(), n)).to_vec();
        assert_eq!(found, known, "give what it listens for its row in mine(), then count it here");
    }

    #[cfg(not(windows))]
    const HEARD: [(&str, usize); 17] = [
        ("board.rs", 2),
        ("board/header.rs", 1),
        ("carry.rs", 1),
        ("dialogs/card.rs", 2),
        ("dialogs/keys.rs", 3),
        ("dialogs/mod.rs", 3),
        ("first_start.rs", 1),
        ("keys.rs", 1),
        ("kit/menu.rs", 1),
        ("library/view.rs", 1),
        ("panels/mod.rs", 1),
        ("root.rs", 3),
        ("shortcuts/listen.rs", 1),
        ("shortcuts/view.rs", 3),
        ("sidebar.rs", 2),
        ("term/mod.rs", 1),
        ("viewer.rs", 1),
    ];
}

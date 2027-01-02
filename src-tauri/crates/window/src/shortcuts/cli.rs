//! The keys of Claude Code and Codex: the defaults of the versions named here
//! with the person's own bindings over them (own.rs), as rows of the page.
//!
//! The defaults are data, in the form each CLI's own file has, so that a new
//! version's are compared with them line by line: Claude Code's as its
//! `/keybindings` writes them, and apart from it what that leaves out and its
//! documentation names; Codex's `built_in_defaults` and the keys no setting
//! moves. docs/cli-compatibility.md says how each was taken.

use super::mine::{COPY, Mine, PASTE};
use super::own::{Own, OwnFile};
use super::reach::{Reach, System, reach};
use super::stroke::{self, Chord, LEADER, Stroke, shown};
use crate::panels::Provider;
use codex::codex;
use serde::Deserialize;
use serde::de::{MapAccess, Visitor};
use std::collections::HashMap;
use std::sync::LazyLock;

pub(crate) const CLAUDE_VERSION: &str = "2.1.358";
pub(crate) const CODEX_VERSION: &str = "0.180.0";

pub(crate) fn version(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => CLAUDE_VERSION,
        Provider::Codex => CODEX_VERSION,
    }
}

const CLAUDE: [&str; 2] = [include_str!("data/claude-2.1.358.json"), include_str!("data/claude-more.json")];
const CODEX: [&str; 2] = [include_str!("data/codex-0.180.0.json"), include_str!("data/codex-fixed.json")];

/// A JSON object in the order it is written in.
struct Pairs<T>(Vec<(String, T)>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Pairs<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct InOrder<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for InOrder<T> {
            type Value = Pairs<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut pairs = Vec::new();
                while let Some(pair) = map.next_entry()? {
                    pairs.push(pair);
                }
                Ok(Pairs(pairs))
            }
        }
        deserializer.deserialize_map(InOrder(std::marker::PhantomData))
    }
}

/// What the contexts and the actions are called on the page.
#[derive(Deserialize)]
struct Words {
    contexts: HashMap<String, String>,
    actions: HashMap<String, String>,
}

fn words(provider: Provider) -> &'static Words {
    static BOTH: LazyLock<[Words; 2]> = LazyLock::new(|| {
        [include_str!("data/claude-words.json"), include_str!("data/codex-words.json")]
            .map(|text| serde_json::from_str(text).expect("the page's own words"))
    });
    &BOTH[match provider {
        Provider::Claude => 0,
        Provider::Codex => 1,
    }]
}

fn when(provider: Provider, context: &str) -> String {
    words(provider).contexts.get(context).cloned().unwrap_or_else(|| context.into())
}

/// What an action does; None for one Tonarius does not know.
fn does(provider: Provider, context: &str, action: &str) -> Option<String> {
    let actions = &words(provider).actions;
    let known = actions.get(action).or_else(|| actions.get(&format!("{context}.{action}"))).cloned();
    // Claude Code runs a command of its own by such a name.
    known.or_else(|| action.strip_prefix("command:").filter(|_| provider == Provider::Claude).map(|command| format!("Run /{command}")))
}

/// One key of one action.
#[derive(Clone)]
struct Bind {
    context: String,
    action: String,
    chord: Chord,
    own: bool,
    note: Option<String>,
}

impl Bind {
    /// The CLI lets no file change it.
    fn fixed(&self) -> bool {
        self.action.starts_with("fixed")
    }
}

/// What a person's file did with a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Yours {
    Bound,
    Unbound,
    /// Shown as written: Tonarius cannot say what it does.
    Unknown,
}

/// Why a key does not do in Tonarius what it does elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Clash {
    Taken,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// As the page shows them.
    pub keys: Vec<String>,
    pub chords: Vec<Chord>,
    pub does: String,
    pub when: String,
    pub yours: Option<Yours>,
    pub clash: Option<Clash>,
    pub notes: Vec<String>,
}

/// Every key of `provider`, for a chat on `system`: a person's own first, then
/// the defaults in the order of the CLI's own table.
pub(crate) fn rows(provider: Provider, own: &[Own], system: System, mine: &[Mine]) -> Vec<Row> {
    let (binds, mut rows) = match provider {
        Provider::Claude => claude(own, system),
        Provider::Codex => codex(own, system),
    };
    // Once for each, and looked up from there on: a file can hold thousands.
    let mut by_key = HashMap::new();
    for bind in &binds {
        by_key.entry((bind.context.as_str(), bind.chord.as_slice())).or_insert(bind);
    }
    let mut reached = HashMap::new();
    let met = binds.iter().map(|bind| clash(provider, bind, &by_key, system, mine, &mut reached)).collect::<Vec<_>>();
    let free = binds.iter().zip(&met).filter(|(_, (clash, _))| clash.is_none()).map(|(bind, _)| bind);
    let mut through: HashMap<_, Vec<&Bind>> = HashMap::new();
    for bind in free.clone() {
        through.entry((bind.context.as_str(), bind.action.as_str())).or_default().push(bind);
    }
    let newline = |bind: &&Bind| matches!(bind.action.as_str(), "insert_newline" | "chat:newline" | "fixed:newline");
    let lines = either(free.filter(newline)).map(|keys| format!("For a new line: {keys}"));
    // What is unbound or unknown stands behind what is bound.
    let mut out = Vec::new();
    for yours in [true, false] {
        let mut at = HashMap::new();
        for (bind, met) in binds.iter().zip(&met).filter(|(bind, _)| bind.own == yours) {
            let does_it = (bind.context.as_str(), bind.action.as_str());
            let (clash, notes) = fate(bind, met, through.get(&does_it), lines.as_ref());
            if clash.is_none()
                && let Some(i) = at.get(&does_it)
            {
                let row: &mut Row = &mut out[*i];
                if !row.chords.contains(&bind.chord) {
                    row.keys.push(shown(&bind.chord));
                    row.chords.push(bind.chord.clone());
                }
                for note in notes {
                    if !row.notes.contains(&note) {
                        row.notes.push(note);
                    }
                }
                continue;
            }
            if clash.is_none() {
                at.insert(does_it, out.len());
            }
            out.push(Row {
                keys: vec![shown(&bind.chord)],
                chords: vec![bind.chord.clone()],
                does: does(provider, &bind.context, &bind.action).unwrap_or_else(|| bind.action.clone()),
                when: when(provider, &bind.context),
                yours: bind.own.then_some(Yours::Bound),
                clash,
                notes,
            });
        }
        if yours {
            out.append(&mut rows);
        }
    }
    out
}

/// What a key meets on its way to the CLI, and what is to be said of it all the same.
type Met = (Option<(Clash, String)>, Vec<String>);

/// What comes of `bind` in a chat, and the words for it: `met` of its own key,
/// the keys of its action that come `through`, and those for a new line.
fn fate(bind: &Bind, (clash, more): &Met, through: Option<&Vec<&Bind>>, lines: Option<&String>) -> (Option<Clash>, Vec<String>) {
    // What sends a message names the keys that start a line instead: most try
    // Enter for it first.
    let sends = matches!(bind.action.as_str(), "submit" | "chat:submit") && bind.chord == [Stroke::of("enter")];
    let mut notes: Vec<String> = bind.note.iter().chain(lines.filter(|_| sends)).chain(more).cloned().collect();
    let Some((clash, why)) = clash else { return (None, notes) };
    let mut said = why.clone();
    if let Some(keys) = through.and_then(|binds| either(binds.iter().copied())) {
        said.push_str(&format!(" Use {keys}."));
    }
    notes.insert(0, said);
    (Some(*clash), notes)
}

/// Every key of a CLI by its context, the first of two.
type ByKey<'a> = HashMap<(&'a str, &'a [Stroke]), &'a Bind>;

fn clash<'a>(
    provider: Provider,
    bind: &'a Bind,
    all: &ByKey<'a>,
    system: System,
    mine: &'a [Mine],
    reached: &mut HashMap<&'a Stroke, Reach<'a>>,
) -> Met {
    let mut notes = Vec::new();
    for (i, stroke) in bind.chord.iter().enumerate() {
        // Of two keys the page says which one it is about.
        let about = if bind.chord.len() > 1 { format!("{}: ", stroke.shown()) } else { String::new() };
        match reached.entry(stroke).or_insert_with(|| reach(mine, stroke, provider, system)) {
            Reach::Sent => {}
            Reach::SentUnless(unless) => {
                let note = (*unless).to_owned();
                if at_the_prompt(&bind.context) && !notes.contains(&note) {
                    notes.push(note);
                }
            }
            Reach::Taken(row) => match (bind.action.as_str(), row.does) {
                ("selection:copy", COPY) => notes.push("Tonarius copies the selection itself".into()),
                ("chat:imagePaste" | "fixed.paste_image", PASTE) => {
                    notes.push("Tonarius pastes, and hands an image on by the CLI's own key".into());
                }
                (_, does) => return (Some((Clash::Taken, format!("{about}{does}."))), notes),
            },
            Reach::As(other) => {
                let mut chord = bind.chord.clone();
                chord[i] = other.clone();
                let found = asked(bind, &chord, all);
                if found.is_some_and(|found| found.action == bind.action) {
                    continue;
                }
                let does = found.and_then(|found| does(provider, &found.context, &found.action));
                let does = does.map(|does| format!(": {}", lowered(&does))).unwrap_or_default();
                return (Some((Clash::Unavailable, upper(&format!("{about}arrives as {}{does}.", other.shown())))), notes);
            }
            Reach::Never => {
                return (Some((Clash::Unavailable, upper(&format!("{about}this terminal has no way to send it.")))), notes);
            }
        }
    }
    (None, notes)
}

fn upper(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

fn lowered(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_lowercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

/// What the CLI does with `chord` where `bind` holds. Codex's prompt asks what
/// is wide first and what edits the text last, Claude Code the nearest context
/// first; a list or a dialog has nothing of the prompt's.
fn asked<'a>(bind: &Bind, chord: &Chord, all: &ByKey<'a>) -> Option<&'a Bind> {
    let (before, behind): (&[&str], &[&str]) = match bind.context.as_str() {
        "global" | "chat" | "composer" | "editor" | "vim_normal" | "vim_operator" | "vim_search" | "vim_text_object" => {
            (&["global", "chat", "composer"], &["editor"])
        }
        "Global" | "Chat" | "Task" | "Autocomplete" | "Scroll" | "Footer" | "Attachments" => (&[], &["Chat", "Task", "Global"]),
        _ => (&[], &["Global"]),
    };
    let order = before.iter().copied().chain([bind.context.as_str()]).chain(behind.iter().copied());
    order.into_iter().find_map(|context| all.get(&(context, chord.as_slice())).copied())
}

/// The keys as a choice, three at most.
fn either<'a>(binds: impl Iterator<Item = &'a Bind>) -> Option<String> {
    let mut keys = Vec::new();
    for key in binds.map(|bind| shown(&bind.chord)) {
        if !keys.contains(&key) {
            keys.push(key);
        }
        if keys.len() == 3 {
            break;
        }
    }
    let last = keys.pop()?;
    Some(if keys.is_empty() { last } else { format!("{} or {last}", keys.join(", ")) })
}

fn at_the_prompt(context: &str) -> bool {
    matches!(context, "Global" | "Chat" | "global" | "chat" | "composer")
}

/// A binding of the person's that Tonarius only shows, `why` in its words: a
/// key it can read as any other, and found by it, the rest as the file has it.
fn unknown(provider: Provider, own: &Own, why: &str) -> Row {
    let read = |key: &String| match provider {
        Provider::Claude => stroke::claude(key),
        Provider::Codex => stroke::codex(key).filter(|chord| chord[0].key != LEADER),
    };
    Row {
        keys: own.keys.iter().map(|key| read(key).map_or_else(|| key.clone(), |chord| shown(&chord))).collect(),
        chords: own.keys.iter().filter_map(read).collect(),
        does: own.action.clone().unwrap_or_else(|| "Nothing".into()),
        when: when(provider, &own.context),
        yours: Some(Yours::Unknown),
        clash: None,
        notes: vec![why.into()],
    }
}

fn unbound(provider: Provider, context: &str, chords: Vec<Chord>, was: Option<&str>) -> Row {
    Row {
        keys: chords.iter().map(|chord| shown(chord)).collect(),
        chords,
        does: was.and_then(|was| does(provider, context, was)).unwrap_or_else(|| "Nothing".into()),
        when: when(provider, context),
        yours: Some(Yours::Unbound),
        clash: None,
        notes: vec![match provider {
            Provider::Claude => "Your file clears this key".into(),
            Provider::Codex => "Your file leaves this without a key".into(),
        }],
    }
}

fn claude_defaults(system: System) -> Vec<Bind> {
    #[derive(Deserialize)]
    struct File {
        bindings: Vec<Block>,
    }
    #[derive(Deserialize)]
    struct Block {
        context: String,
        bindings: Pairs<String>,
    }
    let mut binds = Vec::new();
    for text in CLAUDE {
        let file: File = serde_json::from_str(text).expect("Claude Code's defaults");
        for block in file.bindings {
            for (key, action) in block.bindings.0 {
                let chord = stroke::claude(&key).expect("a key of Claude Code's");
                let chord = if action == "chat:imagePaste" && system != System::Windows { vec![Stroke::of("ctrl-v")] } else { chord };
                binds.push(Bind { context: block.context.clone(), action, chord, own: false, note: None });
            }
        }
    }
    binds
}

const ODD: &str = "Not in a form Tonarius knows";
const NO_KEY: &str = "Tonarius does not know this key";
const NO_ACTION: &str = "Tonarius does not know this action";
const NO_CONTEXT: &str = "Tonarius does not know this context";

/// A person's key takes the default's place in its context, and the action
/// keeps its other keys.
fn claude(own: &[Own], system: System) -> (Vec<Bind>, Vec<Row>) {
    const P: Provider = Provider::Claude;
    let mut binds = claude_defaults(system);
    let fixed = binds.iter().filter(|b| b.fixed() && b.context == "Global").map(|b| b.chord.clone()).collect::<Vec<_>>();
    let mut rows = Vec::new();
    for own in own {
        let chord = own.keys.first().and_then(|key| stroke::claude(key));
        let why = if own.odd {
            ODD
        } else if !words(P).contexts.contains_key(&own.context) {
            NO_CONTEXT
        } else if chord.is_none() {
            NO_KEY
        } else if own.action.as_deref().is_some_and(|action| does(P, &own.context, action).is_none()) {
            NO_ACTION
        } else if chord.as_ref().is_some_and(|chord| fixed.contains(chord)) {
            "Claude Code does not let this key be changed"
        } else {
            ""
        };
        let (Some(chord), "") = (chord, why) else {
            rows.push(unknown(P, own, why));
            continue;
        };
        let same = |bind: &Bind| bind.context == own.context && bind.chord == chord;
        let was = binds.iter().find(|bind| same(bind) && !bind.own).map(|bind| bind.action.clone());
        binds.retain(|bind| !same(bind) || bind.own || bind.fixed() && own.action.is_none());
        match &own.action {
            Some(action) => binds.push(Bind { context: own.context.clone(), action: action.clone(), chord, own: true, note: None }),
            None => rows.push(unbound(P, &own.context, vec![chord], was.as_deref())),
        }
    }
    (binds, rows)
}

fn codex_defaults(system: System) -> Vec<(String, String, Vec<String>)> {
    let read = |text: &str| {
        let contexts: Pairs<Pairs<Vec<String>>> = serde_json::from_str(text).expect("Codex's defaults");
        contexts
            .0
            .into_iter()
            .flat_map(|(context, actions)| actions.0.into_iter().map(move |(action, keys)| (context.clone(), action, keys)))
    };
    let mut all = CODEX.iter().flat_map(|text| read(text).collect::<Vec<_>>()).collect::<Vec<_>>();
    // Undo and redo alone differ by what Codex was built for.
    let (undo, redo): (&[&str], &[&str]) = match system {
        System::Windows => return all,
        System::Linux => (&["alt-z", "f7"], &["alt-shift-z", "shift-f7"]),
        System::MacOs => (&["alt-z", "super-z", "f7"], &["alt-shift-z", "super-shift-z", "shift-f7"]),
    };
    for (context, action, keys) in &mut all {
        let here = match (context.as_str(), action.as_str()) {
            ("composer", "undo") => undo,
            ("composer", "redo") => redo,
            _ => continue,
        };
        *keys = here.iter().map(|key| (*key).to_owned()).collect();
    }
    all
}

/// A person's bindings out of what was read of their file.
pub(crate) fn read(file: &OwnFile) -> &[Own] {
    match file {
        OwnFile::Read { bindings, .. } => bindings,
        OwnFile::Missing | OwnFile::Unread { .. } => &[],
    }
}

mod codex;
#[cfg(test)]
mod tests;

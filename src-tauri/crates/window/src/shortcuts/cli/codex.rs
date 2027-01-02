//! A person's Codex keys over its defaults, by the rules of the version cli.rs
//! names. An action they set loses all its defaults. A default of another
//! action on the same key either gives way or stays, and with one that stays
//! Codex refuses the whole file, or asks the two in turn: which of these it
//! is, Codex settles action by action, and the tables here say. Side panes
//! have actions of their own, which hold only in a session that has them.

use super::*;
use std::collections::HashSet;

/// What is set or stands by default, and how it came to be.
struct Held {
    bind: Bind,
    /// Written with `leader`.
    led: bool,
    /// The default's place in the table.
    at: usize,
}

/// A default that gives way: to what `single` names on its key, and to chords
/// of what `prefix` names that begin with it. The words are contexts, or
/// actions with their context; `!` takes one out again. The leader counts only
/// where it is named, `panes` are the actions of the side panes.
struct Yields {
    of: &'static str,
    single: &'static str,
    prefix: &'static str,
}

macro_rules! prompt {
    () => {
        "global chat composer editor vim_normal vim_operator vim_text_object"
    };
    ($($more:literal),*) => {
        concat!(prompt!(), $(" ", $more),*)
    };
}

const YIELDS: [Yields; 17] = [
    Yields { of: "global.toggle_side_conversation", single: prompt!("global.leader list approval"), prefix: "" },
    Yields { of: "global.focus_activity global.fixed.open_warnings", single: "*", prefix: "*" },
    Yields { of: "global.find_transcript", single: prompt!("vim_search list approval"), prefix: prompt!("vim_search list approval") },
    Yields { of: "chat.toggle_voice_mute", single: prompt!("global.leader vim_search"), prefix: prompt!("vim_search pager") },
    Yields { of: "chat.toggle_voice", single: prompt!("global.leader vim_search"), prefix: prompt!("vim_search list") },
    Yields {
        of: "chat.prompt_stack_back chat.skip_question",
        single: prompt!("global.leader vim_search list"),
        prefix: prompt!("vim_search list"),
    },
    // Of these two the arrows alone (`yields_to`).
    Yields { of: "chat.decrease_reasoning_effort chat.increase_reasoning_effort", single: prompt!("global.leader"), prefix: "" },
    Yields {
        of: "composer.undo composer.redo",
        single: "global global.leader chat composer editor",
        prefix: "global chat composer editor",
    },
    Yields { of: "vim_normal.start_change_operator vim_normal.substitute_char", single: "vim_normal", prefix: "" },
    Yields {
        of: "vim_normal.replace_char vim_normal.repeat_last_change vim_normal.find_forward vim_normal.find_backward \
             vim_normal.till_forward vim_normal.till_backward vim_normal.jump_bottom",
        single: "vim_normal",
        prefix: "vim_normal",
    },
    Yields {
        of: "vim_normal.undo vim_normal.redo vim_normal.enter_replace_mode vim_normal.paste_before \
             vim_normal.delete_char_backward vim_normal.substitute_line",
        single: "global chat composer vim_normal vim_search !composer.undo !composer.redo",
        prefix: "global chat composer vim_normal vim_search !composer.undo !composer.redo",
    },
    Yields {
        of: "vim_operator.select_inner_text_object vim_operator.select_around_text_object",
        single: "vim_operator !vim_operator.select_inner_text_object !vim_operator.select_around_text_object",
        prefix: "",
    },
    Yields {
        of: "vim_operator.motion_find_forward vim_operator.motion_find_backward vim_operator.motion_till_forward \
             vim_operator.motion_till_backward vim_operator.motion_jump_bottom",
        single: "vim_operator !vim_operator.select_inner_text_object !vim_operator.select_around_text_object",
        prefix: "vim_operator",
    },
    Yields { of: "vim_search", single: "vim_normal vim_operator", prefix: "global chat composer vim_normal vim_operator vim_search" },
    Yields { of: "pager.find", single: "pager chat.toggle_voice_mute panes", prefix: "pager chat.toggle_voice_mute panes" },
    Yields {
        of: "pager.mark_markdown",
        single: "pager chat.toggle_voice_mute panes global.find_transcript global.select_transcript",
        prefix: "pager chat.toggle_voice_mute panes global.find_transcript global.select_transcript",
    },
    Yields {
        of: "list.move_left list.move_right list.page_up list.page_down list.jump_top list.jump_bottom",
        single: "global.open_agents global.open_transcript global.find_transcript global.select_transcript global.focus_activity \
                 global.open_external_editor global.copy global.clear_terminal global.toggle_vim_mode global.toggle_fast_mode \
                 global.toggle_raw_output global.toggle_side_conversation list.move_up list.move_down list.accept list.cancel approval",
        prefix: "",
    },
];

/// The agents' keys give way too; the one the prompt's editor shares stays
/// while that has it, as the two are never up together.
const AGENTS: Yields = Yields { of: "agents", single: "agents list global global.leader", prefix: "agents list" };
const GROUPING: Yields = Yields { of: "agents.toggle_grouping", single: "agents list", prefix: "agents list" };
/// With side panes that one gives way to chords of these as well, which go
/// from the agents to a pane.
const LEAVES_AGENTS: &str = "global.open_agents global.focus_main_composer global.focus_pane_left global.focus_pane_right";

/// The most chords Codex makes of `leader`, each of its keys with each
/// shortcut written with it. A file with more it refuses; its own defaults go
/// in, in this order, while there is room.
const MOST_LED: usize = 1024;
pub(super) const LED_ORDER: &str = "b [ p c s minus left h right l z shift-h shift-l = r , . w t shift-tab tab up k down j v e a o";

/// Two actions that may not have one key: Codex refuses the file. Those of one
/// context, what the prompt asks aside, may not either.
const REFUSED: [(&str, &str); 12] = [
    ("global chat composer !global.fixed.select_transcript", "global chat composer !global.fixed.select_transcript"),
    (
        "global.open_agents global.open_transcript global.find_transcript global.select_transcript global.focus_activity \
         global.fixed.open_warnings global.open_external_editor global.copy global.clear_terminal global.toggle_vim_mode \
         global.toggle_fast_mode global.toggle_raw_output global.toggle_side_conversation",
        "list approval",
    ),
    ("chat.interrupt_turn", "list.move_left list.move_right"),
    ("chat.prompt_stack_back chat.skip_question", "list.move_up list.move_down list.accept"),
    (
        "global chat composer !fixed !chat.edit_queued_message !composer.queue !composer.toggle_shortcuts \
         !composer.history_search_next",
        "editor",
    ),
    ("chat.scroll_up chat.scroll_down", "vim_normal vim_operator vim_search vim_text_object global.fixed.select_transcript"),
    ("vim_search", "vim_normal vim_operator"),
    ("pager", "backtrack global.select_transcript panes"),
    ("list", "global.focus_activity global.find_transcript global.select_transcript panes"),
    ("list", "approval"),
    ("agents", "fixed"),
    ("global.leader", "fixed"),
];

/// The pairs Codex lets stand on one key all the same.
const ALLOWED: [(&str, &str, &str); 5] = [
    ("composer.submit", "editor.insert_newline", "enter"),
    ("chat.interrupt_turn", "composer.fixed.backtrack", "escape"),
    ("global.clear_terminal", "list.move_right", "ctrl-l"),
    ("list.cancel", "approval.decline", "escape"),
    ("agents.search", "composer.fixed.slash_command", "/"),
];

/// Who is asked before whom, where both may have the key.
const FIRST: [(&str, &str); 2] =
    [("global chat composer", "editor vim_normal vim_operator vim_search vim_text_object"), ("list.cancel", "approval.decline")];

fn is(bind: &Bind, path: &str) -> bool {
    path.split_once('.').is_some_and(|(context, action)| bind.context == context && bind.action == action)
}

/// What only a session with side panes knows.
fn of_panes(bind: &Bind) -> bool {
    of_moving_panes(bind)
        || bind.context == "global"
            && matches!(
                bind.action.as_str(),
                "hide_all_sidebars"
                    | "minimize_pane_width"
                    | "maximize_pane_width"
                    | "equalize_pane_widths"
                    | "resize_panes"
                    | "move_divider_left"
                    | "move_divider_right"
                    | "toggle_pane_zoom"
            )
}

/// Of those, the ones whose keys elsewhere are as if not set.
fn of_moving_panes(bind: &Bind) -> bool {
    bind.context == "global"
        && matches!(
            bind.action.as_str(),
            "focus_main_composer"
                | "focus_sidebar_content"
                | "focus_sidebar_tabs"
                | "hide_pane"
                | "close_sidebar_tab"
                | "sidebar_up"
                | "sidebar_down"
                | "focus_pane_left"
                | "focus_pane_right"
        )
}

fn only_with_panes(bind: &Bind) -> bool {
    of_moving_panes(bind) || is(bind, "global.hide_all_sidebars")
}

/// Keys Codex keeps at the prompt, whatever is in the file.
fn kept(bind: &Bind) -> bool {
    bind.fixed() && bind.context != "backtrack" && !is(bind, "global.fixed.open_warnings") && !is(bind, "global.fixed.select_transcript")
}

fn named(words: &str, bind: &Bind) -> bool {
    let one = |word: &str| match word {
        "*" => true,
        "panes" => of_panes(bind),
        "fixed" => kept(bind),
        word if word.contains('.') => is(bind, word),
        word => bind.context == word && !is(bind, "global.leader"),
    };
    let mut words = words.split_whitespace();
    words.clone().any(one) && !words.any(|word| word.strip_prefix('!').is_some_and(one))
}

/// Ctrl+5 and Ctrl+] are one byte to a terminal, and one key to Codex.
fn key(stroke: &Stroke) -> &Stroke {
    static ONE: LazyLock<[Stroke; 2]> = LazyLock::new(|| ["ctrl-5", "ctrl-]"].map(Stroke::of));
    if *stroke == ONE[0] { &ONE[1] } else { stroke }
}

/// So are Ctrl+7 and Ctrl+/, in a chord and for the side conversation.
fn slash(stroke: &Stroke) -> &Stroke {
    static ONE: LazyLock<[Stroke; 2]> = LazyLock::new(|| ["ctrl-7", "ctrl-/"].map(Stroke::of));
    if *stroke == ONE[0] { &ONE[1] } else { key(stroke) }
}

fn same_chord(a: &[Stroke], b: &[Stroke]) -> bool {
    a.iter().map(slash).eq(b.iter().map(slash))
}

/// Two spellings of Shift with a letter, of which Codex takes back only one:
/// the key stays with the default as well.
fn stays_by_half(bind: &Bind) -> bool {
    ["vim_normal.jump_bottom", "vim_operator.motion_jump_bottom", "vim_search.previous"].iter().any(|path| is(bind, path))
}

/// What of `theirs` the default gives way to, in a session with side `panes`
/// or in one without.
fn yields_to<'a>(default: &Bind, theirs: &'a [Held], editor_has_it: bool, panes: bool) -> Option<&'a Bind> {
    let mut theirs = theirs.iter().map(|held| &held.bind).filter(|bind| panes || !only_with_panes(bind));
    let [stroke] = default.chord.as_slice() else {
        // Of two keys there is only vim's g g.
        return theirs.find(|bind| {
            (bind.chord[..] == default.chord[..1] || bind.chord == default.chord) && together(&default.context, &bind.context)
        });
    };
    let grouping = is(default, GROUPING.of);
    let way = if default.context == "agents" {
        if editor_has_it && grouping { &GROUPING } else { &AGENTS }
    } else {
        YIELDS.iter().find(|way| named(way.of, default))?
    };
    if default.action.ends_with("_reasoning_effort") && !matches!(stroke.key.as_str(), "up" | "down") {
        return None;
    }
    let side = is(default, "global.toggle_side_conversation");
    let same = |other: &Stroke| if side { slash(other) == slash(stroke) } else { key(other) == key(stroke) };
    // The key first: it is the cheap half, and a file can hold thousands.
    theirs.filter(|bind| same(&bind.chord[0]) && !is(bind, "global.hide_all_sidebars")).find(|bind| match bind.chord.len() {
        1 => named(way.single, bind),
        _ => named(way.prefix, bind) || panes && grouping && named(LEAVES_AGENTS, bind),
    })
}

/// Whether two contexts can hold at once.
fn together(a: &str, b: &str) -> bool {
    let prompt = |c: &str| matches!(c, "global" | "chat" | "composer");
    let text = |c: &str| matches!(c, "editor" | "vim_normal" | "vim_operator" | "vim_search" | "vim_text_object");
    let pair = |x: &str, y: &str| a == x && b == y || a == y && b == x;
    a == b
        || prompt(a) && (prompt(b) || text(b))
        || text(a) && prompt(b)
        || pair("vim_search", "vim_normal")
        || pair("vim_search", "vim_operator")
        || pair("list", "approval")
        || pair("list", "agents")
        || pair("list", "chat")
}

/// Whether two actions can be asked at once, which a chord is held against.
/// Written with `leader` it is held against the transcript's too.
fn overlaps(a: &Bind, b: &Bind, led: bool) -> bool {
    const LOOKS: &str = "global.focus_activity global.find_transcript global.select_transcript";
    let either = |x: &str, y: &str| named(x, a) && named(y, b) || named(x, b) && named(y, a);
    if either("panes", "list pager") {
        return true;
    }
    if either("composer.undo composer.redo", "vim_normal vim_operator vim_search vim_text_object")
        || either("chat.scroll_up chat.scroll_down chat.open_presets chat.toggle_voice_mute", "list")
    {
        return false;
    }
    const SELECTS: &str = "pager global.find_transcript global.select_transcript";
    const BROWSES: &str = "pager global.open_transcript global.select_transcript !pager.mark_markdown";
    const CHATS: &str =
        "pager.close_transcript global chat !global.change_host !global.choose_cloud_environment !panes !chat.scroll_up !chat.scroll_down";
    together(&a.context, &b.context)
        || either("list", LOOKS)
        || either("chat.toggle_voice_mute", "pager")
        || either("global.select_transcript pager.mark_markdown", SELECTS) && named(SELECTS, a) && named(SELECTS, b)
        || led && [BROWSES, CHATS].iter().any(|words| named(words, a) && named(words, b))
}

/// What comes of two actions on one key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tie {
    Refused,
    /// Both have it, and the other is asked first.
    Behind,
    Before,
    /// Both have it, and no rule says which does it.
    Open,
}

fn tie(own: &Held, other: &Held, yields: bool) -> Option<Tie> {
    let (a, b) = (&own.bind, &other.bind);
    if yields {
        return stays_by_half(b).then_some(Tie::Open);
    }
    if let ([x], [y]) = (a.chord.as_slice(), b.chord.as_slice()) {
        return single_tie(a, x, b, y);
    }
    let refused = if a.chord.len() == b.chord.len() {
        let find = |bind: &Bind| is(bind, "global.find_transcript") || is(bind, "pager.find");
        same_chord(&a.chord, &b.chord) && (overlaps(a, b, own.led) || overlaps(b, a, other.led)) && !(find(a) && find(b))
    } else {
        let (chord, led, one) = if a.chord.len() > 1 { (a, own.led, b) } else { (b, other.led, a) };
        let (first, stroke) = (&chord.chord[0], &one.chord[0]);
        if one.fixed() && !is(one, "global.fixed.open_warnings") {
            // Codex keeps these out of either place of a chord.
            let guards = match chord.context.as_str() {
                "pager" => one.context == "backtrack",
                "list" | "agents" | "approval" => is(one, "global.fixed.interrupt_or_quit") || is(one, "composer.fixed.backtrack"),
                _ => kept(one),
            };
            guards && chord.chord.contains(stroke)
        } else {
            !is(one, "global.leader") && slash(first) == slash(stroke) && overlaps(chord, one, led)
        }
    };
    refused.then_some(Tie::Refused)
}

fn single_tie(a: &Bind, x: &Stroke, b: &Bind, y: &Stroke) -> Option<Tie> {
    let side = |bind: &Bind, stroke: &Stroke, other: &Stroke| {
        is(bind, "global.toggle_side_conversation") && *stroke == Stroke::of("ctrl-/") && *other == Stroke::of("ctrl-7")
    };
    if key(x) != key(y) && !side(a, x, y) && !side(b, y, x) {
        return None;
    }
    let either = |(one, two): &(&str, &str)| named(one, a) && named(two, b) || named(one, b) && named(two, a);
    let allowed = ALLOWED.iter().any(|(one, two, on)| (is(a, one) && is(b, two) || is(a, two) && is(b, one)) && *x == Stroke::of(on));
    let leader = is(a, "global.leader") || is(b, "global.leader");
    if !allowed && (REFUSED.iter().any(either) || a.context == b.context && a.context != "global") {
        return Some(Tie::Refused);
    }
    if is(a, "global.fixed.select_transcript") || is(b, "global.fixed.select_transcript") {
        return (!leader && together(&a.context, &b.context)).then_some(Tie::Open);
    }
    FIRST.iter().find_map(|(first, then)| {
        let order = |p: &Bind, q: &Bind| named(first, p) && named(then, q);
        if order(a, b) { Some(Tie::Before) } else { order(b, a).then_some(Tie::Behind) }
    })
}

fn title(bind: &Bind) -> String {
    does(Provider::Codex, &bind.context, &bind.action).unwrap_or_else(|| bind.action.clone())
}

fn tied(tie: Tie, own: &Bind, other: &Bind) -> String {
    let panes = if only_with_panes(own) || only_with_panes(other) { "With side panes, " } else { "" };
    let other = title(other);
    match tie {
        Tie::Refused => format!("{panes}Codex refuses this file: “{other}” has the key too"),
        Tie::Behind => format!("“{other}” has the key too, and comes first where both apply"),
        Tie::Before => format!("Comes before “{other}”, which has the key too"),
        Tie::Open => format!("“{other}” keeps the key too, and Tonarius cannot say which of them it does"),
    }
}

/// What is set and what stands, by key: two that share none have no quarrel,
/// and a file can hold too many to hold each against each.
struct Near<'a> {
    held: Vec<&'a Held>,
    singles: HashMap<&'a Stroke, Vec<usize>>,
    chords: HashMap<[&'a Stroke; 2], Vec<usize>>,
    /// Of an action's chords with one first key, the first.
    begin: HashMap<&'a Stroke, Vec<usize>>,
}

impl<'a> Near<'a> {
    fn new(held: Vec<&'a Held>) -> Self {
        let (mut singles, mut chords, mut begin) = (HashMap::<_, Vec<_>>::new(), HashMap::<_, Vec<_>>::new(), HashMap::<_, Vec<_>>::new());
        let mut begun = HashSet::new();
        for (i, it) in held.iter().enumerate() {
            let first = slash(&it.bind.chord[0]);
            let Some(second) = it.bind.chord.get(1) else {
                singles.entry(first).or_default().push(i);
                continue;
            };
            chords.entry([first, slash(second)]).or_default().push(i);
            if begun.insert((first, &it.bind.context, &it.bind.action, it.led)) {
                begin.entry(first).or_default().push(i);
            }
        }
        Near { held, singles, chords, begin }
    }

    /// What `tie` can hold against `bind`, in the order given.
    fn near(&self, bind: &Bind) -> impl Iterator<Item = &'a Held> {
        let first = slash(&bind.chord[0]);
        let mut at = self.singles.get(first).cloned().unwrap_or_default();
        match bind.chord.get(1).map(slash) {
            // Codex keeps some keys out of the second place too.
            Some(second) => at.extend([self.singles.get(second), self.chords.get(&[first, second])].into_iter().flatten().flatten()),
            None => at.extend(self.begin.get(first).into_iter().flatten()),
        }
        at.sort_unstable();
        at.dedup();
        at.into_iter().map(move |i| self.held[i])
    }
}

/// The actions of the prompt that `global` sets too.
const FALL_BACK: [&str; 3] = ["submit", "queue", "toggle_shortcuts"];

pub(super) fn codex(own: &[Own], system: System) -> (Vec<Bind>, Vec<Row>) {
    const P: Provider = Provider::Codex;
    let defaults = codex_defaults(system);
    let set = |context: &str, action: &str| own.iter().any(|o| o.context == context && o.action.as_deref() == Some(action));
    let mut rows = Vec::new();
    let mut given: Vec<(String, String, Vec<&String>)> = Vec::new();
    for own in own {
        let action = own.action.as_deref().unwrap_or_default();
        if own.odd {
            rows.push(unknown(P, own, ODD));
        } else if !defaults.iter().any(|(context, _, _)| *context == own.context) {
            rows.push(unknown(P, own, NO_CONTEXT));
        } else if !defaults.iter().any(|(context, a, _)| *context == own.context && a == action && !a.starts_with("fixed")) {
            rows.push(unknown(P, own, NO_ACTION));
        } else {
            let falls_back = own.context == "global" && FALL_BACK.contains(&action);
            if falls_back && set("composer", action) {
                continue;
            }
            let context = if falls_back { "composer" } else { own.context.as_str() };
            if given.iter().any(|(c, a, _)| c == context && a == action) {
                // No file says it twice; an environment's answer could.
                rows.push(unknown(P, own, ODD));
                continue;
            }
            let mut keys = Vec::new();
            for key in &own.keys {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
            given.push((context.to_owned(), action.to_owned(), keys));
        }
    }
    let is_given = |context: &str, action: &str| given.iter().any(|(c, a, _)| c == context && a == action);
    let bind = |context: &str, action: &str, chord: Chord, own: bool| Bind {
        context: context.into(),
        action: action.into(),
        chord,
        own,
        note: None,
    };
    let leads = |chord: &Chord| chord[0].key == LEADER;

    let mut theirs = Vec::new();
    for (context, action, keys) in &given {
        for chord in keys.iter().filter_map(|key| stroke::codex(key)).filter(|chord| !leads(chord)) {
            // The leader is one key.
            if action != "leader" || chord.len() == 1 {
                theirs.push(Held { bind: bind(context, action, chord, true), led: false, at: 0 });
            }
        }
    }

    // The leader's own default gives way to all that is on its key or begins
    // with it, hiding every sidebar apart.
    let ctrl_x = Stroke::of("ctrl-x");
    let on_leader = |held: &&Held| held.bind.chord[0] == ctrl_x && !is(&held.bind, "global.hide_all_sidebars");
    let leader_set = is_given("global", "leader");
    let (moved, in_panes) = match leader_set {
        true => (false, None),
        false => (
            theirs.iter().filter(on_leader).any(|held| !only_with_panes(&held.bind)),
            theirs.iter().find(on_leader).map(|held| title(&held.bind)),
        ),
    };
    let mut leaders: Vec<Stroke> = match leader_set {
        true => theirs.iter().filter(|held| is(&held.bind, "global.leader")).map(|held| held.bind.chord[0].clone()).collect(),
        false if moved => Vec::new(),
        false => vec![ctrl_x],
    };
    let mut once = HashSet::new();
    leaders.retain(|leader| once.insert(slash(leader).clone()));

    // Counted before a chord is made of any.
    let with_leader = |key: &str| stroke::codex(key).as_ref().is_some_and(leads);
    let moving = |context: &str, action: &str| only_with_panes(&bind(context, action, Vec::new(), true));
    let too_many = |panes: bool| {
        let counted = given.iter().filter(|(context, action, _)| panes || !moving(context, action));
        let written = counted.flat_map(|(_, _, keys)| keys).filter(|key| with_leader(key)).count();
        written * leaders.len() > MOST_LED
    };
    let full = too_many(false);
    let full_in_panes = full || in_panes.is_none() && too_many(true);
    let refused = full_in_panes.then(|| {
        let panes = if full { "" } else { "With side panes, " };
        format!("{panes}Codex refuses this file: its leader keys and the shortcuts written with “leader” make more than 1,024 chords")
    });
    let chords = |key: &str| -> Option<Vec<Chord>> {
        let chord = stroke::codex(key)?;
        if !leads(&chord) {
            return Some(vec![chord]);
        }
        Some(leaders.iter().map(|leader| vec![leader.clone(), chord[1].clone()]).collect())
    };
    let gives_way = |to: &str| Some(format!("Gives way to “{to}” in a session with side panes"));

    // All that is set, a chord for each leader.
    let mut out = Vec::new();
    for (context, action, keys) in &given {
        let defaults = defaults.iter().filter(|(c, a, _)| c == context && a == action).flat_map(|(_, _, keys)| keys);
        if keys.is_empty() {
            let was = defaults.filter_map(|key| chords(key)).flatten().collect();
            rows.push(unbound(P, context, was, Some(action)));
        }
        let only = |keys: Vec<String>| Own { context: context.clone(), action: does(P, context, action), keys, odd: false };
        // Of too many none is made: they stand as written.
        let apart = full || full_in_panes && moving(context, action);
        let (written, keys): (Vec<&String>, Vec<&String>) = keys.iter().copied().partition(|key| apart && with_leader(key));
        if let Some(why) = refused.as_deref().filter(|_| !written.is_empty()) {
            rows.push(Row { yours: Some(Yours::Bound), ..unknown(P, &only(written.into_iter().cloned().collect()), why) });
        }
        for key in keys {
            let Some(found) = chords(key).filter(|found| !found.is_empty()) else {
                let why = if stroke::codex(key).is_some() { "No leader is set" } else { NO_KEY };
                rows.push(unknown(P, &only(vec![key.clone()]), why));
                continue;
            };
            let led = with_leader(key);
            out.extend(found.into_iter().map(|chord| Held { bind: bind(context, action, chord, true), led, at: 0 }));
        }
    }

    // The defaults of one key, and vim's g g.
    let ctrl_g = Stroke::of("ctrl-g");
    let editor_has_it = !is_given("global", "open_external_editor")
        || theirs.iter().any(|held| is(&held.bind, "global.open_external_editor") && held.bind.chord == [ctrl_g.clone()]);
    let free = defaults.iter().enumerate().filter(|(_, (context, action, _))| !is_given(context, action));
    let mut stand = Vec::new();
    for (at, (context, action, keys)) in free.clone() {
        for chord in keys.iter().map(|key| stroke::codex(key).expect("a key of Codex's")).filter(|chord| !leads(chord)) {
            let mut bind = bind(context, action, chord, false);
            if is(&bind, "global.leader") {
                if moved {
                    continue;
                }
                bind.note = in_panes.as_deref().and_then(gives_way);
            } else if !stays_by_half(&bind)
                && let Some(to) = yields_to(&bind, &out, editor_has_it, true)
            {
                if yields_to(&bind, &out, editor_has_it, false).is_some() {
                    continue;
                }
                bind.note = gives_way(&title(to));
            }
            stand.push(Held { bind, led: false, at });
        }
    }

    // The leader's defaults stand where their chord and its first key are free.
    let mut led = Vec::new();
    let marks = !is_given("pager", "mark_markdown") && !stand.iter().any(|held| is(&held.bind, "pager.mark_markdown"));
    let mark = marks.then_some((defaults.len(), ("pager", "mark_markdown", "leader v")));
    let place = |key: &str| key.strip_prefix("leader ").and_then(|key| LED_ORDER.split(' ').position(|other| other == key));
    let free =
        free.flat_map(|(at, (context, action, keys))| keys.iter().map(move |key| (at, (context.as_str(), action.as_str(), key.as_str()))));
    let mut with_leader = free.chain(mark).filter_map(|(at, it)| Some((place(it.2)?, at, it))).collect::<Vec<_>>();
    with_leader.sort_by_key(|(place, _, _)| *place);
    // What room is left for them, with side panes and without.
    let made = |panes: bool| {
        let made = out.iter().filter(|held| held.led && (panes || !only_with_panes(&held.bind)));
        made.map(|held| (&held.bind.context, &held.bind.action, held.bind.chord.iter().map(slash).collect::<Vec<_>>()))
            .collect::<HashSet<_>>()
            .len()
    };
    let mut room = if full { 0 } else { MOST_LED.saturating_sub(made(false)) };
    let mut room_in_panes = if full_in_panes || in_panes.is_some() { 0 } else { MOST_LED.saturating_sub(made(true)) };
    for (_, at, (context, action, written)) in with_leader {
        for chord in chords(written).unwrap_or_default() {
            let mut bind = bind(context, action, chord, false);
            let needs_panes = of_panes(&bind) || is(&bind, "global.open_agents");
            let taken = |held: &&Held| match held.bind.chord.as_slice() {
                [one] => {
                    slash(one) == slash(&bind.chord[0])
                        && !is(&held.bind, "global.leader")
                        && !(held.bind.fixed() && !is(&held.bind, "global.fixed.open_warnings"))
                        && (held.bind.context == "pager" || overlaps(&bind, &held.bind, true))
                }
                other => same_chord(other, &bind.chord) && overlaps(&bind, &held.bind, true),
            };
            let by = stand.iter().chain(&out).filter(taken).map(|held| &held.bind).collect::<Vec<_>>();
            let with_panes = room_in_panes > 0 && by.is_empty();
            let without = room > 0 && !needs_panes && by.iter().all(|by| only_with_panes(by));
            if !with_panes && !without {
                continue;
            }
            room_in_panes -= usize::from(with_panes);
            room -= usize::from(without);
            if !with_panes {
                let to = by.first().map(|by| title(by)).or_else(|| in_panes.clone());
                let no_room = || Some("Not in a session with side panes, where the leader has its 1,024 chords without it".to_owned());
                bind.note = to.as_deref().and_then(gives_way).or_else(|| refused.clone()).or_else(no_room);
            }
            led.push(Held { bind, led: true, at });
        }
    }

    let by_key = Near::new(stand.iter().chain(&led).chain(&out).collect());
    let told = |it: &Held| {
        let leader = is(&it.bind, "global.leader");
        if leader && refused.is_some() {
            return refused.clone();
        }
        let others = by_key.near(&it.bind).filter(|other| {
            (other.bind.context.as_str(), other.bind.action.as_str()) != (it.bind.context.as_str(), it.bind.action.as_str())
        });
        let yields = |other: &Held| !other.bind.own && yields_to(&other.bind, std::slice::from_ref(it), editor_has_it, true).is_some();
        let mut first = None;
        for other in others {
            match tie(it, other, yields(other)) {
                Some(Tie::Refused) => return Some(tied(Tie::Refused, &it.bind, &other.bind)),
                Some(tie) => first = first.or(Some((tie, &other.bind))),
                None => {}
            }
        }
        if let Some((tie, other)) = first {
            return Some(tied(tie, &it.bind, other));
        }
        if !leader || led.iter().any(|held| held.bind.chord[0] == it.bind.chord[0]) {
            return None;
        }
        let on_it = |held: &&Held| matches!(held.bind.chord.as_slice(), [one] if slash(one) == slash(&it.bind.chord[0]));
        let has = stand.iter().chain(&out).filter(on_it).find(|held| !is(&held.bind, "global.leader"));
        has.map(|held| format!("No shortcut of Codex's own begins with it: “{}” has the key", title(&held.bind)))
    };
    let notes = out.iter().map(told).collect::<Vec<_>>();
    for (held, note) in out.iter_mut().zip(notes) {
        held.bind.note = note;
    }
    for held in stand.iter_mut().filter(|held| is(&held.bind, "global.leader") && held.bind.note.is_none()) {
        held.bind.note.clone_from(&refused);
    }

    stand.append(&mut led);
    stand.sort_by_key(|held| held.at);
    drop_what_is_never_asked(&mut stand, &out);
    (stand.into_iter().chain(out).map(|held| held.bind).collect(), rows)
}

/// The defaults name two keys twice: Enter sends before the text has it for a
/// new line, and Esc closes an approval before it could decline.
fn drop_what_is_never_asked(stand: &mut Vec<Held>, out: &[Held]) {
    for (first, then, on) in [ALLOWED[0], ALLOWED[3]] {
        let on = [Stroke::of(on)];
        if stand.iter().chain(out).any(|held| is(&held.bind, first) && held.bind.chord == on) {
            stand.retain(|held| !(is(&held.bind, then) && held.bind.chord == on));
        }
    }
}

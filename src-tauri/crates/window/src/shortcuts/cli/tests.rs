use super::super::mine::mine;
use super::*;
use std::collections::BTreeSet;

fn own(context: &str, action: Option<&str>, keys: &[&str]) -> Own {
    Own { context: context.into(), action: action.map(Into::into), keys: keys.iter().map(|k| (*k).into()).collect(), odd: false }
}

fn all(provider: Provider, own: &[Own], system: System) -> Vec<Row> {
    rows(provider, own, system, &mine())
}

/// The one row of `key` for what it `does`.
fn find<'a>(rows: &'a [Row], key: &str, says: &str) -> &'a Row {
    let found: Vec<_> = rows.iter().filter(|row| row.does == says && row.keys.iter().any(|k| k == key)).collect();
    assert_eq!(found.len(), 1, "{key} for {says}: {found:#?}");
    found[0]
}

/// As the page shows it on the system the tests run on.
fn alt(key: &str) -> String {
    if cfg!(target_os = "macos") { key.replace("Alt", "Option") } else { key.into() }
}

fn there(rows: &[Row], key: &str, says: &str) -> bool {
    rows.iter().any(|row| row.does == says && row.keys.iter().any(|k| k == key))
}

#[test]
fn every_default_is_a_key_and_has_its_words() {
    let claude = claude_defaults(System::Windows);
    let codex = codex_defaults(System::Windows);
    assert!(claude.len() > 200 && codex.len() > 150, "{} and {}", claude.len(), codex.len());
    for bind in &claude {
        assert!(does(Provider::Claude, &bind.context, &bind.action).is_some(), "{} {}", bind.context, bind.action);
        assert!(words(Provider::Claude).contexts.contains_key(&bind.context), "{}", bind.context);
    }
    for (context, action, keys) in &codex {
        assert!(does(Provider::Codex, context, action).is_some(), "{context}.{action}");
        assert!(words(Provider::Codex).contexts.contains_key(context), "{context}");
        for key in keys {
            assert!(stroke::codex(key).is_some(), "{key}");
        }
    }
    // Words for a key that went with an older version are not kept. Claude
    // Code knows contexts and actions it gives no key (they may be bound).
    let named: BTreeSet<String> = codex.iter().flat_map(|(context, action, _)| [format!("{context}.{action}"), action.clone()]).collect();
    let stale: Vec<_> = words(Provider::Codex).actions.keys().filter(|action| !named.contains(*action)).collect();
    assert!(stale.is_empty(), "{stale:?}");
    for provider in Provider::ALL {
        for text in words(provider).actions.values().chain(words(provider).contexts.values()) {
            assert!(!text.is_empty() && !text.ends_with('.') && text.trim() == text, "{text:?}");
        }
    }
}

#[test]
fn a_key_that_does_not_come_through_says_so_and_what_does() {
    let claude = all(Provider::Claude, &[], System::Windows);
    let n = claude.iter().find(|row| row.when == when(Provider::Claude, "Select") && row.keys == ["Ctrl+N"]).unwrap();
    let taken = n.clash == Some(Clash::Taken) && n.notes[0].starts_with("Start a new chat.") && n.notes[0].contains(" Use ");
    assert!(taken, "{n:?}");
    let brief = find(&claude, "Ctrl+Shift+B", &does(Provider::Claude, "Global", "app:toggleBrief").unwrap());
    assert_eq!(brief.clash, Some(Clash::Unavailable));
    assert!(brief.notes[0].starts_with("Arrives as Ctrl+B: "), "{brief:?}");
    let now = find(&claude, "Ctrl+Enter", &does(Provider::Claude, "Chat", "chat:sendNow").unwrap());
    assert!(now.notes[0].starts_with("Arrives as Enter") && now.notes[0].ends_with("Use Ctrl+X Ctrl+S."), "{now:?}");
    // What comes through stands apart from what does not, with no clash.
    let free = find(&claude, "Ctrl+X Ctrl+S", &now.does);
    assert_eq!((free.clash, free.notes.len()), (None, 0));

    let codex = all(Provider::Codex, &[], System::Windows);
    let redo = find(&codex, "Ctrl+Shift+Z", &does(Provider::Codex, "composer", "redo").unwrap());
    assert!(redo.clash == Some(Clash::Unavailable) && redo.notes[0].ends_with("Use Shift+F7."), "{redo:?}");
    // Two spellings of one thing are no clash.
    assert!(!codex.iter().any(|row| row.clash.is_some() && row.keys == ["Ctrl+Alt+V"] && row.notes[0].contains("Paste an image")));
}

#[test]
fn the_same_key_can_come_through_on_one_system_alone() {
    let word = does(Provider::Codex, "editor", "delete_backward").unwrap();
    let windows = all(Provider::Codex, &[], System::Windows);
    assert_eq!(find(&windows, "Ctrl+H", &word).clash, Some(Clash::Unavailable));
    assert_eq!(find(&all(Provider::Codex, &[], System::Linux), "Ctrl+H", &word).clash, None);
    let undo = does(Provider::Codex, "composer", "undo").unwrap();
    assert!(there(&windows, "Ctrl+Z", &undo) && !there(&windows, "Alt+Z", &undo) || cfg!(target_os = "macos"));
    let linux = all(Provider::Codex, &[], System::Linux);
    assert!(there(&linux, "F7", &undo) && !there(&linux, "Ctrl+Z", &undo));
}

#[test]
fn claude_code_takes_a_persons_key_over_its_own() {
    let editor = does(Provider::Claude, "Chat", "chat:externalEditor").unwrap();
    let stash = does(Provider::Claude, "Chat", "chat:stash").unwrap();
    let file = [
        own("Chat", Some("chat:externalEditor"), &["ctrl+s"]),
        own("Chat", None, &["ctrl+g"]),
        own("Chat", Some("command:review"), &["ctrl+x v"]),
        own("Chat", Some("chat:nobodyKnows"), &["f5"]),
        own("Nowhere", Some("chat:stash"), &["f6"]),
        own("Chat", Some("chat:stash"), &["hyper+q"]),
        own("Chat", Some("chat:stash"), &["ctrl+c"]),
        Own { odd: true, ..own("Chat", None, &["f7"]) },
    ];
    let rows = all(Provider::Claude, &file, System::Windows);
    // The person's stand first.
    let at = rows.iter().position(|row| row.yours.is_none()).unwrap();
    assert!(rows[..at].len() == file.len() && rows[at..].iter().all(|row| row.yours.is_none()));
    assert_eq!(find(&rows, "Ctrl+S", &editor).yours, Some(Yours::Bound));
    assert!(!there(&rows, "Ctrl+S", &stash), "its default gave way in that context");
    let cleared = rows.iter().find(|row| row.yours == Some(Yours::Unbound)).unwrap();
    assert_eq!((cleared.keys.as_slice(), cleared.does.as_str()), (["Ctrl+G".to_owned()].as_slice(), editor.as_str()));
    assert!(there(&rows, "Ctrl+X Ctrl+E", &editor), "the action keeps its other key");
    assert!(there(&rows, "Ctrl+X V", "Run /review"));
    for (key, why) in [("F5", NO_ACTION), ("F6", NO_CONTEXT), ("hyper+q", NO_KEY), ("Ctrl+C", "does not let"), ("F7", ODD)] {
        let row = rows.iter().find(|row| row.yours == Some(Yours::Unknown) && row.keys == [key]).unwrap_or_else(|| panic!("{key}"));
        assert!(row.notes[0].contains(why), "{row:?}");
        assert_eq!(row.chords.len(), usize::from(why != NO_KEY), "found by its key: {row:?}");
    }
    // The key cleared in one context stays in another.
    assert!(
        all(Provider::Claude, &[own("Chat", None, &["escape"])], System::Windows)
            .iter()
            .any(|row| row.yours.is_none() && row.keys.contains(&"Esc".into()))
    );
}

#[test]
fn codex_gives_an_action_a_persons_keys_in_place_of_all_its_own() {
    let (copy, send) = (does(Provider::Codex, "global", "copy").unwrap(), does(Provider::Codex, "composer", "submit").unwrap());
    let transcript = does(Provider::Codex, "global", "open_transcript").unwrap();
    let file = [
        own("global", Some("copy"), &["alt-c", "f6"]),
        own("global", Some("open_transcript"), &[]),
        own("global", Some("submit"), &["ctrl-enter"]),
        own("global", Some("nothing_such"), &["f5"]),
        own("list", Some("accept"), &["bogus"]),
        own("editor", Some("yank"), &["ctrl-k"]),
    ];
    let rows = all(Provider::Codex, &file, System::Windows);
    assert!(!there(&rows, "Ctrl+O", &copy), "the default is gone");
    assert_eq!(rows.iter().filter(|row| row.does == copy).flat_map(|row| &row.keys).count(), 2);
    let none = rows.iter().find(|row| row.does == transcript && row.yours == Some(Yours::Unbound)).unwrap();
    assert_eq!(none.keys, ["Ctrl+T"]);
    // `global` is asked where the prompt has none of its own.
    assert!(rows.iter().any(|row| row.does == send && row.yours == Some(Yours::Bound) && row.keys == ["Ctrl+Enter"]));
    let unknown = |key: &str| rows.iter().any(|row| row.yours == Some(Yours::Unknown) && row.keys == [key]);
    assert!(unknown("F5") && unknown("bogus"));
    let twice = find(&rows, "Ctrl+K", &does(Provider::Codex, "editor", "yank").unwrap());
    assert!(twice.notes.iter().any(|note| note == "Codex refuses this file: “Cut to the line's end” has the key too"), "{twice:?}");

    let both = [own("global", Some("submit"), &["f5"]), own("composer", Some("submit"), &["f6"])];
    let rows = all(Provider::Codex, &both, System::Windows);
    assert!(there(&rows, "F6", &send) && !there(&rows, "F5", &send), "the prompt's own wins");
}

#[test]
fn codexs_leader_is_the_persons_or_gives_way() {
    let agents = does(Provider::Codex, "global", "open_agents").unwrap();
    assert!(there(&all(Provider::Codex, &[], System::Windows), "Ctrl+X A", &agents));
    let moved = all(Provider::Codex, &[own("global", Some("leader"), &["alt-x"])], System::Windows);
    assert!(there(&moved, &alt("Alt+X A"), &agents) && !there(&moved, "Ctrl+X A", &agents));
    for file in [own("global", Some("leader"), &[]), own("editor", Some("kill_whole_line"), &["ctrl-x"])] {
        let gone = all(Provider::Codex, &[file], System::Windows);
        assert!(!gone.iter().any(|row| row.yours.is_none() && row.does == agents));
    }
}

/// Every note of the row of `key` for `action`.
fn notes(rows: &[Row], provider: Provider, (context, action): (&str, &str), key: &str) -> String {
    let (does, when) = (does(provider, context, action).unwrap(), when(provider, context));
    let found = rows.iter().find(|row| row.does == does && row.when == when && row.keys.contains(&alt(key)));
    found.unwrap_or_else(|| panic!("no row of {key} for {does}")).notes.join(" / ")
}

/// Whether the file's keys leave `context.action` its default `key`.
fn keeps(file: &[Own], path: &str, key: &str) -> bool {
    let (context, action) = path.split_once('.').unwrap();
    let (does, when) = (does(Provider::Codex, context, action).unwrap(), when(Provider::Codex, context));
    let rows = all(Provider::Codex, file, System::Windows);
    rows.iter().any(|row| row.yours.is_none() && row.does == does && row.when == when && row.keys.contains(&alt(key)))
}

#[test]
fn enter_sends_and_the_row_names_the_keys_for_a_new_line() {
    let codex = all(Provider::Codex, &[], System::Windows);
    let newline = does(Provider::Codex, "editor", "insert_newline").unwrap();
    assert!(!there(&codex, "Enter", &newline), "the prompt sends on it before the text has it");
    let m = find(&codex, "Ctrl+M", &newline);
    assert_eq!(m.clash, Some(Clash::Unavailable));
    assert_eq!(m.notes[0], alt("Arrives as Enter: send the message. Use Ctrl+J, Shift+Enter or Alt+Enter."));
    for (provider, action) in [(Provider::Codex, ("composer", "submit")), (Provider::Claude, ("Chat", "chat:submit"))] {
        for system in [System::Windows, System::Linux] {
            let rows = all(provider, &[], system);
            assert_eq!(notes(&rows, provider, action, "Enter"), alt("For a new line: Ctrl+J, Shift+Enter or Alt+Enter"));
        }
    }
    // With sending moved, Enter is the text's again.
    let moved = all(Provider::Codex, &[own("composer", Some("submit"), &["f5"])], System::Windows);
    assert!(there(&moved, "Enter", &newline) && there(&moved, "Ctrl+M", &newline));
    assert_eq!(notes(&moved, Provider::Codex, ("composer", "submit"), "F5"), "");
}

#[test]
fn what_an_arriving_key_does_is_asked_where_the_key_holds() {
    // Codex's prompt is asked before its text.
    let rows = all(Provider::Codex, &[own("editor", Some("kill_whole_line"), &["ctrl-shift-t"])], System::Windows);
    let told = notes(&rows, Provider::Codex, ("editor", "kill_whole_line"), "Ctrl+Shift+T");
    assert!(told.starts_with("Arrives as Ctrl+T: open the transcript."), "{told}");
    // A list of Claude Code's has nothing of its prompt's.
    let rows = all(Provider::Claude, &[own("Select", Some("select:accept"), &["ctrl+shift+s"])], System::Windows);
    let told = notes(&rows, Provider::Claude, ("Select", "select:accept"), "Ctrl+Shift+S");
    assert!(told.starts_with("Arrives as Ctrl+S.") && told.contains("Use Enter"), "{told}");
    let rows = all(Provider::Claude, &[own("Footer", Some("footer:down"), &["ctrl+shift+s"])], System::Windows);
    let told = notes(&rows, Provider::Claude, ("Footer", "footer:down"), "Ctrl+Shift+S");
    assert!(told.starts_with("Arrives as Ctrl+S: put the draft aside"), "{told}");
}

#[test]
fn esc_closes_an_approval_and_n_declines() {
    assert!(!keeps(&[], "approval.decline", "Esc") && keeps(&[], "approval.decline", "N"));
    assert!(keeps(&[own("list", Some("cancel"), &["f5"])], "approval.decline", "Esc"));
}

#[test]
fn a_default_of_codexs_gives_way_where_its_source_says() {
    let set = |path: &str, key: &str| {
        let (context, action) = path.split_once('.').unwrap();
        [own(context, Some(action), &[key])]
    };
    // What is set, its key, the default and its key, and whether that is left.
    for (theirs, with, default, key, left) in [
        // Ctrl+7 is Ctrl+/ to the side conversation, and a chord's first too.
        ("global.open_transcript", "ctrl-/", "global.toggle_side_conversation", "Ctrl+/", false),
        ("global.open_transcript", "ctrl-7", "global.toggle_side_conversation", "Ctrl+/", false),
        ("list.accept", "ctrl-7", "global.toggle_side_conversation", "Ctrl+/", false),
        ("pager.find", "ctrl-7", "global.toggle_side_conversation", "Ctrl+/", true),
        // Ctrl+5 is Ctrl+].
        ("editor.yank", "ctrl-5", "chat.skip_question", "Ctrl+]", false),
        ("list.accept", "ctrl-] a", "chat.skip_question", "Ctrl+]", false),
        ("chat.toggle_voice", "f4 v", "global.focus_activity", "F4", false),
        ("approval.deny", "f4", "global.focus_activity", "F4", false),
        ("agents.stop", "f2", "global.fixed.open_warnings", "F2", false),
        ("vim_search.next", "f8", "chat.toggle_voice", "F8", false),
        ("pager.find", "f8", "chat.toggle_voice", "F8", true),
        ("pager.find", "f9 f", "chat.toggle_voice_mute", "F9", false),
        ("editor.yank", "shift-up", "chat.increase_reasoning_effort", "Shift+Up", false),
        ("editor.yank", "shift-up", "chat.increase_reasoning_effort", "Alt+.", true),
        ("editor.yank", "f7", "composer.undo", "F7", false),
        ("editor.yank", "f7", "composer.undo", "Ctrl+Z", true),
        ("global.leader", "f7", "composer.undo", "F7", false),
        ("vim_normal.delete_char", "u", "vim_normal.undo", "U", false),
        ("vim_normal.delete_char", "r x", "vim_normal.replace_char", "R", false),
        ("vim_normal.delete_char", "g", "vim_normal.jump_top", "G G", false),
        ("vim_normal.delete_char", "n", "vim_search.next", "N", false),
        ("vim_operator.delete_line", "i", "vim_operator.select_inner_text_object", "I", false),
        ("list.accept", "f3", "global.find_transcript", "F3", false),
        ("pager.close", "m", "pager.mark_markdown", "M", false),
        ("pager.close", "m", "pager.mark_markdown", "Ctrl+X V", true),
        ("list.accept", "x", "agents.stop", "X", false),
        ("global.copy", "page-up", "list.page_up", "PageUp", false),
        ("list.accept", "page-up", "list.page_up", "PageUp", false),
        // The agents' own has the editor's key, and both keep it.
        ("global.copy", "f5", "agents.toggle_grouping", "Ctrl+G", true),
        // The leader, and a chord of its own.
        ("editor.yank", "ctrl-x", "global.change_host", "Ctrl+X B", false),
        ("editor.yank", "ctrl-x y", "global.change_host", "Ctrl+X B", false),
        ("global.hide_all_sidebars", "ctrl-x y", "global.change_host", "Ctrl+X B", true),
        ("global.copy", "leader b", "global.change_host", "Ctrl+X B", false),
        ("global.copy", "leader b", "chat.open_presets", "Ctrl+X P", true),
        ("list.accept", "leader p", "chat.open_presets", "Ctrl+X P", true),
    ] {
        assert!(left || keeps(&[], default, key), "{default} has {key}");
        assert_eq!(keeps(&set(theirs, with), default, key), left, "{theirs} = {with} and {default} on {key}");
        if !left {
            let rows = all(Provider::Codex, &set(theirs, with), System::Windows);
            let refused = rows.iter().any(|row| row.notes.iter().any(|note| note.contains("refuses")));
            assert!(!refused, "{theirs} = {with}: what gave way is no quarrel");
        }
    }
}

#[test]
fn codex_refuses_a_file_whose_key_is_held_by_what_stays() {
    let told = |file: &[Own], path: &str, key: &str| {
        let rows = all(Provider::Codex, file, System::Windows);
        notes(&rows, Provider::Codex, path.split_once('.').unwrap(), key)
    };
    let one = |path: &str, key: &str, shows: &str| {
        let (context, action) = path.split_once('.').unwrap();
        told(&[own(context, Some(action), &[key])], path, shows)
    };
    let refuses = |does: &str| format!("Codex refuses this file: “{does}” has the key too");
    for (path, key, shows, other) in [
        ("global.copy", "ctrl-t", "Ctrl+T", "Open the transcript"),
        ("global.copy", "ctrl-a", "Ctrl+A", "Go to the line's start"),
        ("global.copy", "tab", "Tab", "Queue the message while a turn runs, else send it"),
        ("global.copy", "ctrl-c", "Ctrl+C", "Clear the prompt, else interrupt or leave Codex"),
        ("global.copy", "y", "Y", "Approve"),
        ("list.accept", "y", "Y", "Approve"),
        ("pager.find", "left", "Left", "Go to the message before"),
        ("vim_normal.undo", "x", "X", "Delete the character"),
        // The first of a chord, and a key Codex keeps in the second place.
        ("global.copy", "ctrl-t a", "Ctrl+T A", "Open the transcript"),
        ("global.copy", "ctrl-k ctrl-d", "Ctrl+K Ctrl+D", "Cut to the line's end"),
        ("global.copy", "f5 ctrl-d", "F5 Ctrl+D", "Leave Codex, on an empty prompt"),
        ("global.leader", "ctrl-d", "Ctrl+D", "Leave Codex, on an empty prompt"),
    ] {
        let told = one(path, key, shows);
        assert_eq!(told.split(" / ").next(), Some(refuses(other).as_str()), "{path} = {key}");
    }
    // Two of the person's own, each told of the other.
    let both = [own("global", Some("toggle_side_conversation"), &["ctrl-/"]), own("global", Some("copy"), &["ctrl-7"])];
    assert!(told(&both, "global.copy", "Ctrl+7").ends_with(&refuses("Go between the side conversation and its parent")));
    assert!(told(&both, "global.toggle_side_conversation", "Ctrl+/").ends_with(&refuses("Copy the last answer")));
    let chords = [own("global", Some("copy"), &["f5 a"]), own("chat", Some("open_presets"), &["f5 a"])];
    assert_eq!(told(&chords, "global.copy", "F5 A"), refuses("Open the saved prompts and commands"));

    // Places that are never asked together share a key in peace.
    assert_eq!(one("pager.find", "ctrl-t a", "Ctrl+T A"), refuses("Close the transcript"));
    assert_eq!(one("pager.find", "ctrl-r", "Ctrl+R"), "");
    assert_eq!(one("global.clear_terminal", "ctrl-l", "Ctrl+L"), "");
    // Codex lets these stand, one asked first.
    let behind = "“Send the message” has the key too, and comes first where both apply";
    assert_eq!(one("editor.insert_newline", "enter", "Enter"), behind);
    let before = one("chat.edit_queued_message", "ctrl-a", "Ctrl+A");
    assert_eq!(before, "Comes before “Go to the line's start”, which has the key too");
    // It takes one spelling of Shift+G off the default and leaves the other.
    let half = one("vim_normal.delete_char", "shift-g", "Shift+G");
    assert!(half.contains("“Go to the bottom” keeps the key too"), "{half}");
}

#[test]
fn a_shortcut_of_the_side_panes_counts_only_where_they_are() {
    let file = [own("global", Some("hide_pane"), &["f8"])];
    let rows = all(Provider::Codex, &file, System::Windows);
    let word = does(Provider::Codex, "global", "hide_pane").unwrap();
    let voice = notes(&rows, Provider::Codex, ("chat", "toggle_voice"), "F8");
    assert_eq!(voice, format!("Gives way to “{word}” in a session with side panes"));
    let file = [own("global", Some("hide_pane"), &["ctrl-t"])];
    let told = notes(&all(Provider::Codex, &file, System::Windows), Provider::Codex, ("global", "hide_pane"), "Ctrl+T");
    assert_eq!(told, "With side panes, Codex refuses this file: “Open the transcript” has the key too");
}

#[test]
fn the_agents_grouping_key_gives_way_to_a_chord_that_leaves_them() {
    let grouping = ("agents", "toggle_grouping");
    let free = own("global", Some("open_external_editor"), &[]);
    for action in ["focus_main_composer", "focus_pane_left", "focus_pane_right", "open_agents"] {
        let file = [free.clone(), own("global", Some(action), &["ctrl-g c"])];
        let rows = all(Provider::Codex, &file, System::Windows);
        let word = does(Provider::Codex, "global", action).unwrap();
        assert_eq!(notes(&rows, Provider::Codex, grouping, "Ctrl+G"), format!("Gives way to “{word}” in a session with side panes"));
    }
    // Another pane's chord is not asked there, and a list's gives no quarter.
    let file = [free.clone(), own("global", Some("hide_pane"), &["ctrl-g c"])];
    assert_eq!(notes(&all(Provider::Codex, &file, System::Windows), Provider::Codex, grouping, "Ctrl+G"), "");
    assert!(!keeps(&[free, own("list", Some("accept"), &["ctrl-g c"])], "agents.toggle_grouping", "Ctrl+G"));
}

#[test]
fn a_chord_written_with_the_leader_takes_a_default_off_its_first_key() {
    let leader = own("global", Some("leader"), &["f3"]);
    assert!(keeps(std::slice::from_ref(&leader), "global.find_transcript", "F3"));
    assert!(!keeps(&[leader, own("global", Some("copy"), &["leader c"])], "global.find_transcript", "F3"));
}

/// Sixteen keys for the leader, and `n` shortcuts written with it.
fn with_leaders(n: usize, action: impl Fn(usize) -> &'static str) -> Vec<Own> {
    let leaders = (1..=12).map(|i| format!("alt-f{i}")).chain((1..=4).map(|i| format!("ctrl-f{i}"))).collect::<Vec<_>>();
    let mut file = vec![own("global", Some("leader"), &leaders.iter().map(String::as_str).collect::<Vec<_>>())];
    let letters = ('a'..='z').collect::<Vec<_>>();
    for (i, some) in (0..n).collect::<Vec<_>>().chunks(16).enumerate() {
        let keys = some.iter().map(|k| {
            format!(
                "leader {}{}",
                if *k < 26 {
                    ""
                } else if *k < 52 {
                    "ctrl-"
                } else {
                    "alt-"
                },
                letters[k % 26]
            )
        });
        file.push(own("global", Some(action(i)), &keys.collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>()));
    }
    file
}

const MANY: &str = "Codex refuses this file: its leader keys and the shortcuts written with “leader” make more than 1,024 chords";

#[test]
fn the_leader_makes_as_many_chords_as_codex_lets_it() {
    let common = ["copy", "clear_terminal", "open_transcript", "toggle_vim_mode", "toggle_fast_mode"];
    let chords = |rows: &[Row]| rows.iter().flat_map(|row| &row.chords).filter(|chord| chord.len() > 1 && chord[0].key != "g").count();
    // At the most there are, none is left for a default.
    let rows = all(Provider::Codex, &with_leaders(64, |i| common[i]), System::Windows);
    assert!(!rows.iter().any(|row| row.notes.iter().any(|note| note.contains(MANY))));
    assert_eq!(chords(&rows), 1024);
    // One below it there is room for the first of them, on every key.
    let file = with_leaders(63, |i| common[i]);
    assert_eq!(chords(&all(Provider::Codex, &file, System::Windows)), 1024);
    // One more, and none is made: they stand as written.
    let rows = all(Provider::Codex, &with_leaders(65, |i| common[i]), System::Windows);
    assert_eq!(chords(&rows), 0);
    let copy = does(Provider::Codex, "global", "copy").unwrap();
    let row = find(&rows, "leader a", &copy);
    assert_eq!((row.yours, row.keys.len(), row.notes.as_slice()), (Some(Yours::Bound), 16, [MANY.to_owned()].as_slice()));
    let leader = notes(&rows, Provider::Codex, ("global", "leader"), "Alt+F1");
    assert_eq!(leader, MANY);

    // A side pane's count only with side panes.
    let panes = ["hide_pane", "copy", "clear_terminal", "open_transcript", "toggle_vim_mode"];
    let rows = all(Provider::Codex, &with_leaders(65, |i| panes[i]), System::Windows);
    let told = format!("With side panes, {MANY}");
    assert_eq!(find(&rows, "leader a", &does(Provider::Codex, "global", "hide_pane").unwrap()).notes, std::slice::from_ref(&told));
    assert!(!notes(&rows, Provider::Codex, ("global", "copy"), "Alt+F1 Q").contains(MANY));
    assert!(
        rows.iter()
            .filter(|row| row.yours.is_none() && row.chords.iter().any(|c| c.len() > 1 && c[0].key != "g"))
            .all(|row| row.notes.contains(&told))
    );
}

#[test]
fn every_default_of_the_leader_has_its_place() {
    let defaults = codex_defaults(System::Windows);
    let written = defaults.iter().flat_map(|(_, _, keys)| keys).filter_map(|key| key.strip_prefix("leader ")).chain(["v"]);
    assert_eq!(written.collect::<BTreeSet<_>>(), codex::LED_ORDER.split(' ').collect());
}

/// The reader passes on so much and no more, and an environment's answer may
/// be made to cost the most: the page works its rows out as it is typed in.
#[test]
fn the_largest_file_is_worked_out_in_bounded_time() {
    use super::super::own::{MAX_BINDINGS, MAX_KEYS};
    let actions = codex_defaults(System::Windows).into_iter().filter(|(_, action, _)| !action.starts_with("fixed") && action != "leader");
    let actions = actions.map(|(context, action, _)| (context, action)).collect::<Vec<_>>();
    let codex = |key: &dyn Fn(usize, usize) -> String, leaders: bool| {
        let leader = (0..MAX_KEYS).map(|k| format!("alt-f{}", k + 1)).collect();
        let leader =
            Own { context: "global".into(), action: Some("leader".into()), keys: if leaders { leader } else { vec![] }, odd: false };
        // Past the actions there are, the same ones over again.
        let rest = (0..MAX_BINDINGS - 1).map(|i| {
            let (context, action) = actions[i % actions.len()].clone();
            Own { context, action: Some(action), keys: (0..MAX_KEYS).map(|k| key(i, k)).collect(), odd: false }
        });
        [leader].into_iter().chain(rest).collect::<Vec<_>>()
    };
    let letter = |n: usize| char::from(b'a' + (n % 26) as u8);
    let claude = |i: usize| own("Chat", Some("chat:submit"), &[format!("ctrl+shift+{} ctrl+{}", letter(i), letter(i / 26)).as_str()]);
    let claude = (0..MAX_BINDINGS).map(claude).collect::<Vec<_>>();
    for (name, provider, file) in [
        ("leaders", Provider::Codex, codex(&|i, k| format!("leader {}{}", ["", "ctrl-", "alt-"][i % 3], letter(i / 3 + k)), true)),
        ("one key", Provider::Codex, codex(&|_, k| if k == 0 { "ctrl-k".into() } else { format!("ctrl-k f{k}") }, false)),
        ("chords", Provider::Codex, codex(&|i, k| format!("ctrl-shift-{} ctrl-shift-{}", letter(i), letter(k + i / 26)), false)),
        (
            "keys",
            Provider::Codex,
            codex(&|i, k| format!("{}{}", ["ctrl-", "alt-", "ctrl-shift-", "ctrl-alt-"][i % 4], letter(i + k)), false),
        ),
        ("Claude Code", Provider::Claude, claude),
    ] {
        let began = std::time::Instant::now();
        let rows = all(provider, &file, System::Windows);
        let took = began.elapsed();
        println!("{name}: {} rows in {took:?}", rows.len());
        assert!(!rows.is_empty() && took < std::time::Duration::from_secs(20), "{name}: {took:?}");
    }
}

#[test]
fn a_leader_on_a_key_in_use_leads_nowhere() {
    let file = [own("global", Some("leader"), &["ctrl-a"])];
    let rows = all(Provider::Codex, &file, System::Windows);
    assert!(!keeps(&file, "global.open_agents", "Ctrl+A A"));
    let told = notes(&rows, Provider::Codex, ("global", "leader"), "Ctrl+A");
    assert_eq!(told, "No shortcut of Codex's own begins with it: “Go to the line's start” has the key");
    let file = [own("global", Some("leader"), &["ctrl-a"]), own("global", Some("copy"), &["leader c"])];
    let told = notes(&all(Provider::Codex, &file, System::Windows), Provider::Codex, ("global", "copy"), "Ctrl+A C");
    assert_eq!(told, "Codex refuses this file: “Go to the line's start” has the key too");
}

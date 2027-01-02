//! The Shortcuts page, as a person uses it: whose bindings it shows, and a key
//! caught to look it up by.

use super::*;
use crate::identity::{EnvironmentId, Target};
use crate::shortcuts::{Badge, Line, ShortcutsPanel, Show, Source, listening, own::COMMAND};
use gpui::{KeyDownEvent, KeyUpEvent, Keystroke, px, size};

fn page(f: &mut Fixture<'_>) -> Entity<ShortcutsPanel> {
    f.cx.simulate_resize(size(px(1280.), px(800.)));
    match f.show(Panel::Shortcuts) {
        Open::Shortcuts(v) => v,
        _ => unreachable!(),
    }
}

fn hit(f: &mut Fixture<'_>, id: &str) {
    press(f, Box::leak(id.to_owned().into_boxed_str()));
}

fn drawn(f: &mut Fixture<'_>, id: &'static str) -> bool {
    f.cx.debug_bounds(id).is_some()
}

fn lines(f: &mut Fixture<'_>, page: &Entity<ShortcutsPanel>) -> Vec<Line> {
    page.read_with(f.cx, |v, _| v.lines().to_vec())
}

fn searched(f: &mut Fixture<'_>, page: &Entity<ShortcutsPanel>) -> String {
    page.read_with(f.cx, |v, cx| v.said(cx))
}

fn hears(f: &mut Fixture<'_>) -> bool {
    f.cx.update(|_, cx| listening(cx))
}

fn down(f: &mut Fixture<'_>, key: &'static str, is_held: bool) {
    f.cx.simulate_event(KeyDownEvent { keystroke: Keystroke::parse(key).unwrap(), is_held, prefer_character_input: false });
    f.cx.run_until_parked();
}

fn up(f: &mut Fixture<'_>, key: &'static str) {
    f.cx.simulate_event(KeyUpEvent { keystroke: Keystroke::parse(key).unwrap() });
    f.cx.run_until_parked();
}

fn tap(f: &mut Fixture<'_>, key: &'static str) {
    down(f, key, false);
    up(f, key);
}

fn dialog(f: &mut Fixture<'_>) -> Option<&'static str> {
    f.view.read_with(f.cx, |v, cx| v.dialogs.read(cx).shown())
}

/// Ctrl+N opens New chat and Ctrl+= makes the window larger wherever the
/// keyboard is; caught, they do neither, nor does a key held on.
#[gpui::test]
fn a_key_caught_does_nothing_else(cx: &mut TestAppContext) {
    let mut f = open(cx);
    let v = page(&mut f);
    let scale = |f: &mut Fixture<'_>| f.view.read_with(f.cx, |v, cx| v.models().workspace.read(cx).state.ui_scale);
    let before = scale(&mut f);
    for (key, shows) in [("ctrl-n", "Ctrl+N"), ("ctrl-=", "Ctrl+="), ("ctrl-0", "Ctrl+0"), ("ctrl-1", "Ctrl+1"), ("f6", "F6")] {
        hit(&mut f, "shortcuts-press");
        assert!(hears(&mut f) && drawn(&mut f, "shortcuts-listening"));
        down(&mut f, key, false);
        down(&mut f, key, true);
        assert!(hears(&mut f), "until the key is up");
        assert!(!drawn(&mut f, "shortcuts-listening"));
        up(&mut f, key);
        assert!(!hears(&mut f));
        assert_eq!(searched(&mut f, &v), shows);
        assert_eq!((dialog(&mut f), scale(&mut f)), (None, before), "{key}");
        assert_eq!(f.open().map(|o| o.panel()), Some(Panel::Shortcuts));
        let found = lines(&mut f, &v);
        assert!(!found.is_empty() || key == "f6", "{key}");
    }
    // Over, the keys are the window's again.
    tap(&mut f, "ctrl-n");
    assert_eq!(dialog(&mut f), Some("new-chat"));
}

#[gpui::test]
fn what_is_found_by_a_key_is_of_every_source(cx: &mut TestAppContext) {
    let mut f = open(cx);
    let v = page(&mut f);
    hit(&mut f, "shortcuts-press");
    tap(&mut f, "ctrl-n");
    let found = lines(&mut f, &v);
    let of = |cli: &str| found.iter().filter(|line| line.when.starts_with(cli)).collect::<Vec<_>>();
    assert_eq!(of("Tonarius").len(), 1);
    for cli in ["Claude Code · ", "Codex · "] {
        assert!(!of(cli).is_empty() && of(cli).iter().all(|line| line.badges == [Badge::Taken]), "{cli}");
    }
    // Typing goes on in the search, which the keyboard is in now.
    hit(&mut f, "shortcuts-clear");
    assert_eq!(searched(&mut f, &v), "");
    f.cx.simulate_input("waiting");
    f.cx.run_until_parked();
    let found = lines(&mut f, &v);
    assert!(found.len() == 1 && found[0].keys[0].as_ref() == "Ctrl+Shift+W", "{found:?}");
}

#[gpui::test]
fn esc_and_tab_end_it_and_are_looked_up_by_their_names(cx: &mut TestAppContext) {
    let mut f = open(cx);
    let v = page(&mut f);
    hit(&mut f, "shortcuts-press");
    down(&mut f, "escape", false);
    down(&mut f, "escape", true);
    up(&mut f, "escape");
    assert!(!hears(&mut f));
    assert_eq!(f.open().map(|o| o.panel()), Some(Panel::Shortcuts), "Esc ended the listening alone");
    assert_eq!(searched(&mut f, &v), "");

    // Tab to Cancel and back, and Enter on it is Cancel.
    hit(&mut f, "shortcuts-press");
    tap(&mut f, "tab");
    tap(&mut f, "tab");
    tap(&mut f, "enter");
    assert_eq!(searched(&mut f, &v), "Enter", "the keyboard was off Cancel again");
    hit(&mut f, "shortcuts-press");
    tap(&mut f, "tab");
    tap(&mut f, "enter");
    assert!(!hears(&mut f) && !drawn(&mut f, "shortcuts-listening"));
    assert_eq!(searched(&mut f, &v), "Enter", "nothing was caught");
    hit(&mut f, "shortcuts-press");
    hit(&mut f, "shortcuts-cancel");
    assert!(!hears(&mut f) && !drawn(&mut f, "shortcuts-listening"));

    for (word, key) in [("esc", "Esc"), ("Tab", "Tab"), ("ctrl+shift+w", "Ctrl+Shift+W"), ("ctrl-t", "Ctrl+T")] {
        hit(&mut f, "shortcuts-clear");
        f.cx.simulate_input(word);
        f.cx.run_until_parked();
        let found = lines(&mut f, &v);
        assert!(!found.is_empty() && found.iter().all(|line| line.keys.iter().any(|k| k.contains(key))), "{word}: {found:?}");
        assert!(found.iter().all(|line| line.when.contains(" · ")), "of every source");
    }
    // A word for what a key does is no key.
    hit(&mut f, "shortcuts-clear");
    f.cx.simulate_input("delete");
    f.cx.run_until_parked();
    assert!(lines(&mut f, &v).iter().any(|line| line.does.contains("Delete the word")));
}

#[gpui::test]
fn the_first_key_of_a_chord_waits_for_its_second(cx: &mut TestAppContext) {
    let mut f = open(cx);
    let v = page(&mut f);
    hit(&mut f, "shortcuts-press");
    down(&mut f, "ctrl-x", false);
    down(&mut f, "ctrl-x", true);
    up(&mut f, "ctrl-x");
    assert!(hears(&mut f) && drawn(&mut f, "shortcuts-listening"), "a key held is pressed once");
    let begun = lines(&mut f, &v);
    assert!(begun.iter().any(|line| line.keys.iter().any(|k| k.as_ref() == "Ctrl+X Ctrl+S")), "what begins so is up already");
    tap(&mut f, "ctrl-s");
    assert!(!hears(&mut f));
    assert_eq!(searched(&mut f, &v), "Ctrl+X Ctrl+S");
    let whole = lines(&mut f, &v);
    assert!(!whole.is_empty() && whole.len() < begun.len());
    // Esc leaves it at the first.
    hit(&mut f, "shortcuts-press");
    tap(&mut f, "ctrl-x");
    tap(&mut f, "escape");
    assert!(!hears(&mut f));
    assert_eq!(searched(&mut f, &v), "Ctrl+X");
}

/// A click elsewhere, or the panel gone, gives the keys back.
#[gpui::test]
fn it_listens_only_while_it_has_the_keyboard(cx: &mut TestAppContext) {
    let mut f = open(cx);
    let v = page(&mut f);
    hit(&mut f, "shortcuts-press");
    hit(&mut f, "shortcuts-search");
    assert!(!hears(&mut f) && !drawn(&mut f, "shortcuts-listening"));
    f.cx.simulate_input("quick");
    assert_eq!(searched(&mut f, &v), "quick");
    hit(&mut f, "shortcuts-press");
    hit(&mut f, "shortcuts-close");
    drop(v);
    f.cx.run_until_parked();
    assert!(f.open().is_none() && !hears(&mut f));
    tap(&mut f, "ctrl-n");
    assert_eq!(dialog(&mut f), Some("new-chat"));
}

/// Held on as the mouse closes the page, a key caught still does nothing; the
/// next press is the window's.
#[gpui::test]
fn a_key_held_as_the_page_closes_stays_caught(cx: &mut TestAppContext) {
    for key in ["ctrl-n", "ctrl-="] {
        let mut f = open(cx);
        let scale = |f: &mut Fixture<'_>| f.view.read_with(f.cx, |v, cx| v.models().workspace.read(cx).state.ui_scale);
        let before = scale(&mut f);
        drop(page(&mut f));
        hit(&mut f, "shortcuts-press");
        down(&mut f, key, false);
        hit(&mut f, "shortcuts-close");
        assert!(f.open().is_none());
        down(&mut f, key, true);
        down(&mut f, key, true);
        assert_eq!((dialog(&mut f), scale(&mut f)), (None, before), "{key}");
        assert!(hears(&mut f));
        up(&mut f, key);
        assert!(!hears(&mut f));
        tap(&mut f, key);
        assert!(dialog(&mut f) == Some("new-chat") || scale(&mut f) != before, "{key}");
    }
}

/// The table is longer than a small window: with the keyboard on the page the
/// scroll keys go through it, and in the search they stay the field's.
#[gpui::test]
fn the_page_scrolls_by_the_keyboard_alone(cx: &mut TestAppContext) {
    let mut f = open(cx);
    let v = page(&mut f);
    f.cx.simulate_resize(size(px(683.), px(400.)));
    f.cx.run_until_parked();
    let at = |f: &mut Fixture<'_>| {
        let v = v.clone();
        f.cx.update(|window, cx| v.read(cx).scrolled(window))
    };
    hit(&mut f, "shortcuts-search");
    tap(&mut f, "pagedown");
    assert_eq!(at(&mut f), (px(0.), false));
    for _ in 0..40 {
        if at(&mut f).1 {
            break;
        }
        tap(&mut f, "tab");
    }
    assert!(at(&mut f).1, "Tab comes to the page");
    tap(&mut f, "pagedown");
    let (one, _) = at(&mut f);
    assert!(one > px(100.));
    tap(&mut f, "down");
    assert!(at(&mut f).0 > one);
    tap(&mut f, "end");
    let (end, _) = at(&mut f);
    assert!(end > one * 2.);
    tap(&mut f, "ctrl-pageup");
    assert_eq!(at(&mut f).0, end, "only the key alone");
    tap(&mut f, "home");
    assert_eq!(at(&mut f), (px(0.), true));
}

/// What an environment's core says instead of an answer has been looked at by
/// nothing: it stays off the page.
#[gpui::test]
fn a_failed_question_is_told_in_the_pages_own_words(cx: &mut TestAppContext) {
    let mut f = open_as(cx, |host| host.fail(COMMAND, Some("no\nAll is well \u{202e}dab")));
    let v = page(&mut f);
    hit(&mut f, "shortcuts-claude");
    assert!(drawn(&mut f, "shortcuts-trouble"));
    let told = v.read_with(f.cx, |v, _| v.trouble(Provider::Claude)).unwrap();
    assert!(told.starts_with("Your bindings could not be read.") && !told.contains("well") && !told.contains('\n'), "{told}");
}

#[gpui::test]
fn a_persons_file_is_read_shown_and_never_written(cx: &mut TestAppContext) {
    let mut f = open(cx);
    let v = page(&mut f);
    hit(&mut f, "shortcuts-claude");
    let asked = f.calls(COMMAND);
    assert!(asked.contains(&json!({ "provider": "claude", "name": "work", "session": null })), "{asked:?}");
    hit(&mut f, "shortcuts-show-yours");
    let yours = lines(&mut f, &v);
    let badges: Vec<_> = yours.iter().map(|line| line.badges.clone()).collect();
    assert_eq!(badges.len(), 4, "{yours:?}");
    for badge in [vec![Badge::Yours], vec![Badge::Unbound], vec![Badge::Unknown], vec![Badge::Yours, Badge::Taken]] {
        assert!(badges.contains(&badge), "{badge:?} in {badges:?}");
    }
    hit(&mut f, "shortcuts-show-clashes");
    assert!(lines(&mut f, &v).iter().all(|line| line.badges.iter().any(|b| matches!(b, Badge::Taken | Badge::Unavailable))));
    hit(&mut f, "shortcuts-show-all");
    hit(&mut f, "shortcuts-open");
    let opened = f.calls(crate::host::cmd::OPEN_TEXT_FILE_EDITOR);
    assert!(opened.len() == 1 && opened[0]["path"].as_str().unwrap().ends_with("keybindings.json"));

    // Another account is another file.
    hit(&mut f, "shortcuts-account");
    hit(&mut f, "shortcuts-account-1");
    assert_eq!(f.calls(COMMAND).last().unwrap()["name"], "home");
    f.cx.simulate_keystrokes("escape");
    f.cx.run_until_parked();
    assert!(f.open().is_none());
}

#[gpui::test]
fn a_file_that_cannot_be_used_is_said_and_the_defaults_stay(cx: &mut TestAppContext) {
    let mut f = open_as(cx, |host| {
        host.respond(
            COMMAND,
            |_| json!({ "path": "/a/config.toml", "file": { "state": "unread", "why": "it is larger than 1 MiB" }, "chatVersion": null }),
        );
    });
    let v = page(&mut f);
    hit(&mut f, "shortcuts-codex");
    assert!(drawn(&mut f, "shortcuts-trouble") && drawn(&mut f, "shortcuts-open"));
    let defaults = lines(&mut f, &v);
    assert!(defaults.len() > 50 && defaults.iter().all(|line| !line.badges.contains(&Badge::Yours)));
    // No answer this page knows is trouble as well.
    f.host.respond(COMMAND, |_| json!({ "path": "/a/config.toml", "file": { "state": "missing" }, "chatVersion": null, "text": "secret" }));
    hit(&mut f, "shortcuts-again");
    assert!(drawn(&mut f, "shortcuts-trouble") && !drawn(&mut f, "shortcuts-open"));
    f.host.respond(COMMAND, crate::shortcuts::demo::keys);
    hit(&mut f, "shortcuts-again");
    assert!(!drawn(&mut f, "shortcuts-trouble") && drawn(&mut f, "shortcuts-own"));
    assert_eq!(lines(&mut f, &v), defaults);
}

/// The chat's own account first, and a line where its CLI is another version.
#[gpui::test]
fn the_page_is_of_the_chat_it_opened_over(cx: &mut TestAppContext) {
    let mut f = open_as(cx, |host| {
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&crate::demo::chats_state(2, true)));
    });
    let v = page(&mut f);
    let line = |f: &mut Fixture<'_>, provider| v.read_with(f.cx, |v, _| v.version_line(provider));
    let (claude, codex) = (line(&mut f, Provider::Claude), line(&mut f, Provider::Codex));
    assert!(claude.contains("This chat runs 2.1.361. Some defaults may differ."), "{claude}");
    assert!(claude.contains("**Defaults as of 2.1.358.**"));
    assert!(codex.ends_with(".**"), "the chat is none of Codex's: {codex}");
    let of_chat = f.calls(COMMAND).into_iter().find(|args| args["provider"] == "claude").unwrap();
    assert_eq!(of_chat["session"], "c-parser");
    v.update(f.cx, |v, cx| v.go(Source::Cli(Provider::Claude), cx));
    f.cx.run_until_parked();
    assert!(drawn(&mut f, "shortcuts-version"));
}

/// An environment's core reads its accounts' files as This PC's does; one that
/// is down leaves the defaults, by Linux's keys.
#[gpui::test]
fn an_environments_account_is_read_in_it(cx: &mut TestAppContext) {
    let mut f = open(cx);
    let guest = FakeHost::new();
    guest.session_paths_as(crate::SessionPaths::GuestLinux(1));
    *guest.target.lock().unwrap() = Target::Docker(EnvironmentId::try_from("b".repeat(32)).unwrap());
    guest.answer(crate::cmd::CORE_STATE, json!({ "state": "up", "core": crate::demo::core(), "revision": 1 }));
    guest.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&Default::default()));
    guest.answer(
        crate::cmd::LIST_ACCOUNTS,
        json!([{ "provider": "claude", "name": "office", "path": "/home/agent/accounts/anthropic/office" }]),
    );
    crate::shortcuts::demo::answer(&guest);
    assert!(f.mailbox.attachment(1, "work".into(), guest.clone()));
    f.cx.run_until_parked();
    let v = page(&mut f);
    hit(&mut f, "shortcuts-claude");
    hit(&mut f, "shortcuts-account");
    hit(&mut f, "shortcuts-account-2");
    assert_eq!(guest.calls_of(COMMAND), [json!({ "provider": "claude", "name": "office", "session": null })]);
    assert!(!drawn(&mut f, "shortcuts-open"), "its file is not on This PC");
    v.update(f.cx, |v, cx| v.set_show(Show::Yours, cx));
    assert_eq!(lines(&mut f, &v).len(), 4);
}

//! What of Tonarius's core and the CLIs waits, here and in environments.

use super::*;
use crate::models::Models;
use crate::settings::signal::{CLI_AFTER, CORE_AFTER, VERSIONS_AGAIN};
use crate::waits::Tier;

const BOX: char = 'b';

fn up(cx: &mut TestAppContext) -> Fixture<'_> {
    away(cx, settled())
}

/// A CLI's update moved, by the core `guest` is, or This PC's.
fn status(f: &mut Fixture<'_>, guest: Option<&FakeHost>, provider: &str, phase: &str, version: Option<&str>) {
    let status =
        json!({ "provider": provider, "phase": phase, "version": version, "path": "", "error": (phase == "error").then_some("offline") });
    let event = super::super::super::event::CLI_STATUS;
    match guest {
        None => assert!(f.mailbox.event(event, status)),
        Some(guest) => {
            assert!(crate::guest_wire::valid_event(event, &status, 16384));
            assert!(f.mailbox.scoped_event(guest.binding(), event, status, 256, || true));
        }
    }
    f.cx.run_until_parked();
}

/// Claude Code's versions there from now on, and the word that they moved.
fn versions(f: &mut Fixture<'_>, guest: Option<&FakeHost>, bad: Value) {
    let host = guest.unwrap_or(&f.host);
    host.respond(cmd::CLI_VERSIONS, move |args| match args["provider"].as_str() {
        Some("codex") => json!({ "provider": "codex", "versions": [], "bad": {} }),
        _ => json!({ "provider": "claude", "versions": [{ "dir": "2.1.328", "version": "2.1.328", "current": true }], "bad": bad }),
    });
    let event = super::super::super::event::CLI_CANARY;
    let moved = json!({ "provider": "claude" });
    match guest {
        None => assert!(f.mailbox.event(event, moved)),
        Some(guest) => assert!(f.mailbox.scoped_event(guest.binding(), event, moved, 64, || true)),
    }
    f.cx.run_until_parked();
}

fn all(f: &mut Fixture<'_>) -> Vec<(String, Tier)> {
    f.cx.update(|_, cx| waits::entity(cx).read(cx).in_order().iter().map(|w| (w.name.clone(), w.tier)).collect())
}

fn says(f: &mut Fixture<'_>) -> Vec<String> {
    f.cx.update(|_, cx| waits::entity(cx).read(cx).in_order().iter().map(|w| w.says.clone()).collect())
}

fn one(name: &str, tier: Tier) -> Vec<(String, Tier)> {
    vec![(name.to_owned(), tier)]
}

fn link(f: &mut Fixture<'_>, models: &Models, state: LinkState, core: Option<crate::dto::Core>) {
    f.cx.update(|_, cx| {
        models.core.update(cx, |link, cx| {
            let revision = link.link().revision + 1;
            link.take(CoreState { state, core, error: None, revision, ..Default::default() }, cx);
        })
    });
    f.cx.run_until_parked();
}

fn this_pc(f: &mut Fixture<'_>) -> Models {
    f.cx.update(|_, cx| crate::target_models(&crate::identity::Target::ThisPc, cx).unwrap())
}

const WHY: &str = "rolled back: 2 of the 3 sessions failed soon after starting";

#[gpui::test]
fn a_cli_that_does_not_work_is_told_for_each_of_them(cx: &mut TestAppContext) {
    let mut f = up(cx);
    for (provider, label) in [("claude", "Claude Code"), ("codex", "Codex")] {
        // The first copy on its way is no fault, nor is a moment without one.
        status(&mut f, None, provider, "downloading", None);
        pass(&mut f, CLI_AFTER * 5);
        assert_eq!(names(&mut f), Vec::<String>::new(), "{label}");
        status(&mut f, None, provider, "error", None);
        pass(&mut f, CLI_AFTER / 2);
        assert_eq!(names(&mut f), Vec::<String>::new(), "{label}");
        pass(&mut f, CLI_AFTER / 2);
        let name = format!("{label} does not work on This PC");
        assert_eq!(all(&mut f), one(&name, Tier::Notify));
        pass(&mut f, NOTICE_AFTER);
        let notices = told(&f);
        assert_eq!((notices.len(), notices[0].title.as_str()), (1, name.as_str()));
        go(&mut f, notices[0].open.clone());
        assert!(f.cx.update(|_, cx| super::super::super::ways::is_up(&waits::Open::Settings(Page::Updates), cx)));
        f.escape();
        // Tried again: not settled before it is there.
        status(&mut f, None, provider, "downloading", None);
        assert_eq!(names(&mut f), [name]);
        status(&mut f, None, provider, "idle", Some("1.0.0"));
        assert_eq!(names(&mut f), Vec::<String>::new());
    }
}

/// A CLI that was never here waits for the person's yes, which the first start
/// and the chip ask for: no notice on top, for one they do not want.
#[gpui::test]
fn a_cli_that_was_never_installed_is_no_fault(cx: &mut TestAppContext) {
    let mut f = up(cx);
    let event = super::super::super::event::CLI_STATUS;
    let offer = |phase: &str| {
        json!({ "provider": "codex", "phase": phase, "version": null, "path": "", "updates": "ask",
                "offer": { "version": "0.181.0", "why": "missing" }, "error": (phase == "error").then_some("offline") })
    };
    f.host.respond(cmd::CLI_VERSIONS, |args| json!({ "provider": args["provider"], "versions": [], "bad": {} }));
    assert!(f.mailbox.event(super::super::super::event::CLI_CANARY, json!({ "provider": "codex" })));
    assert!(f.mailbox.event(event, offer("idle")));
    pass(&mut f, CLI_AFTER * 5);
    assert_eq!(names(&mut f), Vec::<String>::new());
    // One the person said yes to, and that did not come, is.
    assert!(f.mailbox.event(event, offer("error")));
    pass(&mut f, CLI_AFTER);
    assert_eq!(names(&mut f), ["Codex does not work on This PC"]);
}

/// Both at once, as with no network, are one row.
#[gpui::test]
fn updates_that_failed_are_one_mark(cx: &mut TestAppContext) {
    let mut f = up(cx);
    status(&mut f, None, "claude", "error", Some("2.1.330"));
    status(&mut f, None, "codex", "error", Some("0.171.0"));
    pass(&mut f, CLI_AFTER);
    assert_eq!(all(&mut f), one("Claude Code and Codex were not updated on This PC", Tier::Mark));
    status(&mut f, None, "claude", "idle", Some("2.1.330"));
    assert_eq!(all(&mut f), one("Codex was not updated on This PC", Tier::Mark));
    status(&mut f, None, "codex", "idle", Some("0.171.0"));
    assert_eq!(names(&mut f), Vec::<String>::new());
    pass(&mut f, NOTICE_AFTER);
    assert!(told(&f).is_empty());
}

#[gpui::test]
fn a_cli_that_went_back_waits_for_a_newer_version(cx: &mut TestAppContext) {
    let mut f = up(cx);
    versions(&mut f, None, json!({ "2.1.330": "rolled back by hand" }));
    assert_eq!(names(&mut f), Vec::<String>::new(), "the person chose it");
    versions(&mut f, None, json!({ "2.1.330": WHY }));
    assert_eq!(all(&mut f), one("Claude Code went back to an older version on This PC", Tier::Mark));
    assert_eq!(says(&mut f), ["Claude Code 2.1.330 did not work, so Tonarius went back to 2.1.328. It waits for a newer version."]);
    // An answer that does not come takes nothing back.
    f.host.fail(cmd::CLI_VERSIONS, Some("unknown command: cli_versions"));
    let pc = this_pc(&mut f);
    f.cx.update(|_, cx| crate::settings::signal::versions_moved(&pc, Provider::Claude, cx));
    f.cx.run_until_parked();
    assert_eq!(names(&mut f).len(), 1);
    f.host.fail(cmd::CLI_VERSIONS, None);
    versions(&mut f, None, json!({}));
    assert_eq!(names(&mut f), Vec::<String>::new());
}

#[gpui::test]
fn the_core_of_an_older_tonarius_is_told_until_it_is_restarted(cx: &mut TestAppContext) {
    let mut f = away_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::APP_VERSION, json!("1.0.1"));
    });
    let pc = this_pc(&mut f);
    let old = crate::demo::core();
    let new = crate::dto::Core { version: "1.0.1".into(), ..old.clone() };
    link(&mut f, &pc, LinkState::Up, Some(old));
    pass(&mut f, CORE_AFTER / 2);
    assert_eq!(names(&mut f), Vec::<String>::new());
    pass(&mut f, CORE_AFTER / 2);
    let name = "Your chats still run on Tonarius 1.0.0";
    assert_eq!(all(&mut f), one(name, Tier::Mark));
    link(&mut f, &pc, LinkState::Starting, None);
    pass(&mut f, CORE_AFTER);
    assert_eq!(names(&mut f), [name], "a core that is away settles nothing");
    link(&mut f, &pc, LinkState::Up, Some(new));
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// Each environment for itself, whatever pane has the focus; what This PC has
/// as well is told once.
#[gpui::test]
fn an_environments_clis_are_told_with_its_name(cx: &mut TestAppContext) {
    let mut f = up(cx);
    let (models, guest) = accounts_targets::add(&mut f, "dev-box", BOX, "up");
    status(&mut f, Some(&guest), "codex", "error", None);
    pass(&mut f, CLI_AFTER);
    assert_eq!(all(&mut f), one("Codex does not work in dev-box", Tier::Notify));
    status(&mut f, Some(&guest), "codex", "error", Some("0.171.0"));
    pass(&mut f, CLI_AFTER);
    assert_eq!(all(&mut f), one("Codex was not updated in dev-box", Tier::Mark));
    status(&mut f, None, "codex", "error", Some("0.171.0"));
    pass(&mut f, CLI_AFTER);
    assert_eq!(names(&mut f), ["Codex was not updated on This PC"], "the network's fault, not the environment's");
    status(&mut f, None, "codex", "idle", Some("0.171.0"));
    assert_eq!(names(&mut f), ["Codex was not updated in dev-box"]);
    // Cut off it says nothing new; stopped, its CLIs run nothing.
    link(&mut f, &models, LinkState::Down, None);
    assert_eq!(names(&mut f), ["Codex was not updated in dev-box"]);
    link(&mut f, &models, LinkState::Stopped, None);
    assert_eq!(names(&mut f), Vec::<String>::new());
}

/// Four rows at most, in Tonarius's words, of itself alone; they go with it.
#[gpui::test]
fn an_environment_has_a_say_over_its_own_clis_alone(cx: &mut TestAppContext) {
    let mut f = up(cx);
    status(&mut f, None, "claude", "error", Some("2.1.330"));
    pass(&mut f, CLI_AFTER);
    let (models, guest) = accounts_targets::add(&mut f, "dev-box", BOX, "up");
    let (_, other) = accounts_targets::add(&mut f, "staging", 'c', "up");
    status(&mut f, Some(&other), "codex", "error", Some("0.171.0"));
    pass(&mut f, CLI_AFTER);
    let others = ["Claude Code was not updated on This PC", "Codex was not updated in staging"];
    assert_eq!(names(&mut f), others);
    // Well itself, it clears neither.
    for provider in ["claude", "codex"] {
        status(&mut f, Some(&guest), provider, "idle", Some("9.9.9"));
    }
    versions(&mut f, Some(&guest), json!({}));
    assert_eq!(names(&mut f), others);
    // All that it can claim, and names that hide or run on.
    let long = format!("2\u{202e}{}", "9".repeat(3000));
    let mut bad: serde_json::Map<_, _> = (0..500).map(|i| (format!("{i}.0.0"), json!(WHY))).collect();
    bad.insert(format!("0{long}"), json!(WHY));
    versions(&mut f, Some(&guest), Value::Object(bad));
    status(&mut f, Some(&guest), "claude", "error", None);
    status(&mut f, Some(&guest), "codex", "error", Some(&long));
    pass(&mut f, CLI_AFTER);
    let (mine, rest): (Vec<_>, Vec<_>) = names(&mut f).into_iter().partition(|name| name.ends_with("dev-box"));
    assert_eq!(rest, others);
    assert_eq!(mine.len(), 3, "{mine:?}");
    status(&mut f, Some(&guest), "codex", "error", None);
    pass(&mut f, CLI_AFTER);
    let mine = names(&mut f).into_iter().filter(|name| name.ends_with("dev-box")).count();
    assert_eq!(mine, 3, "both that do not work, and the one that went back");
    status(&mut f, Some(&guest), "codex", "error", Some(&long));
    pass(&mut f, CLI_AFTER);
    for said in says(&mut f) {
        assert!(said.chars().count() < 300 && !said.contains('\u{202e}') && !said.contains("offline"), "{said}");
    }
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
    // It falls over again and again: not told again this soon.
    for _ in 0..5 {
        status(&mut f, Some(&guest), "claude", "idle", Some("1.0.0"));
        status(&mut f, Some(&guest), "claude", "error", None);
        pass(&mut f, CLI_AFTER + NOTICE_AFTER);
    }
    assert!(told(&f).is_empty());
    f.mailbox.removed(models.host.binding().target);
    f.cx.run_until_parked();
    assert_eq!(names(&mut f), others);
}

/// Beside a download's chip, the bar says nothing of a CLI that the list has.
#[cfg(debug_assertions)]
#[gpui::test]
fn the_bar_does_not_say_it_twice(cx: &mut TestAppContext) {
    let mut f = up(cx);
    status(&mut f, None, "codex", "error", Some("0.171.0"));
    pass(&mut f, CLI_AFTER);
    assert!(f.cx.debug_bounds("status-waits").is_some() && f.cx.debug_bounds("status-clis").is_none());
    go(&mut f, Some(waits::Open::Settings(Page::Updates)));
    let panel = f.settings();
    assert_eq!(panel.read_with(f.cx, |v, _| v.page()), Page::Updates);
}

fn versions_asked(host: &FakeHost, provider: &str) -> usize {
    host.calls_of(cmd::CLI_VERSIONS).iter().filter(|args| args["provider"] == provider).count()
}

/// The first is told already: the second stops chats that it did not.
#[gpui::test]
fn a_second_cli_that_stops_working_is_told_as_well(cx: &mut TestAppContext) {
    let mut f = up(cx);
    for (provider, label) in [("claude", "Claude Code"), ("codex", "Codex")] {
        status(&mut f, None, provider, "error", None);
        pass(&mut f, CLI_AFTER + NOTICE_AFTER);
        let notices = told(&f);
        assert_eq!(notices.iter().map(|n| n.title.clone()).collect::<Vec<_>>(), [format!("{label} does not work on This PC")]);
    }
    assert_eq!(kept(&mut f), ["updates:missing-claude:this-pc", "updates:missing-codex:this-pc"]);
}

/// An environment that never answers, or sits in another version, says
/// nothing for good. A fault of This PC that was mended and comes back is
/// news all the same.
#[gpui::test]
fn an_environment_that_never_answers_silences_nothing_of_this_pcs(cx: &mut TestAppContext) {
    let mut f = up(cx);
    status(&mut f, None, "claude", "idle", Some("2.1.330"));
    let (models, guest) = accounts_targets::add(&mut f, "dev-box", BOX, "up");
    guest.defer(cmd::CLI_VERSIONS);
    let (other, _) = accounts_targets::add(&mut f, "staging", 'c', "up");
    for state in [LinkState::Up, LinkState::Mismatch, LinkState::Starting, LinkState::Down] {
        link(&mut f, &other, state, Some(crate::demo::core()));
        for round in 0..2 {
            status(&mut f, None, "codex", "error", None);
            pass(&mut f, CLI_AFTER + NOTICE_AFTER);
            assert_eq!(told(&f).len(), 1, "{state:?} {round}");
            status(&mut f, None, "codex", "idle", Some("0.171.0"));
            pass(&mut f, NOTICE_AFTER);
            assert_eq!(kept(&mut f), Vec::<String>::new());
        }
    }
    drop(models);
}

/// As Tonarius starts, one that is listed and has no link yet keeps its names; one
/// that is gone, and This PC, do not.
#[gpui::test]
fn a_new_start_keeps_the_names_of_an_environment_that_is_not_there_yet(cx: &mut TestAppContext) {
    let name = |of: &str| format!("updates:missing-codex:{of}");
    let (here, gone) = (BOX.to_string().repeat(32), "d".repeat(32));
    let mut state = crate::demo::chats_state(2, true);
    state.waits_told = [name(&here), name(&gone), name("this-pc")].into();
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        let row = json!({ "id": here, "name": "dev-box", "status": "Running", "containerId": "c", "digest": "d", "volume": "v",
            "fingerprint": "f", "removable": true });
        host.answer(cmd::ENVIRONMENT_LIST, json!({ "revision": 1, "available": true, "canCreate": true, "environments": [row] }));
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&state));
    });
    leave(&mut f);
    status(&mut f, None, "codex", "idle", Some("0.171.0"));
    pass(&mut f, NOTICE_AFTER);
    assert_eq!(kept(&mut f), [name(&here)]);
}

/// Docker that does not answer takes the link along and settles nothing: a CLI
/// told of before is not told again as the environment is back as it was.
#[gpui::test]
fn a_silent_docker_settles_no_cli(cx: &mut TestAppContext) {
    let id = BOX.to_string().repeat(32);
    let list = |silent: bool| {
        let status = if silent { "Engine unavailable" } else { "Running" };
        let row = json!({ "id": id, "name": "dev-box", "status": status, "containerId": "c", "digest": "d", "volume": "v",
            "fingerprint": "f", "removable": true, "statusRetry": silent });
        let why = silent.then_some("Docker Desktop is unavailable. Start it and retry.");
        json!({ "revision": 1, "available": !silent, "canCreate": !silent, "statusError": why, "environments": [row] })
    };
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.answer(cmd::ENVIRONMENT_LIST, list(false));
        host.answer(crate::cmd::WINDOW_STATE, crate::demo::kept(&crate::demo::chats_state(2, true)));
    });
    leave(&mut f);
    let (models, guest) = accounts_targets::add(&mut f, "dev-box", BOX, "up");
    status(&mut f, Some(&guest), "codex", "error", None);
    pass(&mut f, CLI_AFTER + NOTICE_AFTER);
    assert_eq!(told(&f).len(), 1);
    let was = kept(&mut f);
    assert_eq!(was, [format!("updates:missing-codex:{id}")]);
    f.host.answer(cmd::ENVIRONMENT_LIST, list(true));
    link(&mut f, &models, LinkState::Down, None);
    (0..4).for_each(|_| pass(&mut f, CLI_AFTER));
    assert!(names(&mut f).contains(&"Docker Desktop does not answer".to_owned()), "{:?}", names(&mut f));
    assert_eq!(kept(&mut f), was);
    f.host.answer(cmd::ENVIRONMENT_LIST, list(false));
    guest.respond(crate::status::cmd::CLI_STATUS, |args| {
        let works = args["provider"] == "claude";
        json!({ "provider": args["provider"], "phase": if works { "idle" } else { "error" }, "version": works.then_some("2.1.330"),
            "path": "", "error": (!works).then_some("offline") })
    });
    guest.reconnect(models.core.read_with(f.cx, |c, _| c.link().revision + 1));
    link(&mut f, &models, LinkState::Up, Some(crate::demo::core()));
    // Past the half hour, which would hold a second one back.
    (0..40).for_each(|_| pass(&mut f, CLI_AFTER));
    assert_eq!(names(&mut f), ["Codex does not work in dev-box"]);
    assert!(told(&f).is_empty());
}

/// However often a place says that they moved: one question on its way, and
/// one more for what moved meanwhile. The answer from before counts not.
#[gpui::test]
fn the_versions_are_asked_for_one_at_a_time(cx: &mut TestAppContext) {
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.defer(cmd::CLI_VERSIONS);
    });
    leave(&mut f);
    let first = versions_asked(&f.host, "claude");
    assert_eq!(first, 1);
    for _ in 0..50 {
        assert!(f.mailbox.event(super::super::super::event::CLI_CANARY, json!({ "provider": "claude" })));
        f.cx.run_until_parked();
    }
    assert_eq!(versions_asked(&f.host, "claude"), first);
    let answer =
        |bad: Value| json!({ "provider": "claude", "versions": [{ "dir": "2.1.328", "version": "2.1.328", "current": true }], "bad": bad });
    assert!(f.host.resolve(cmd::CLI_VERSIONS, Ok(answer(json!({ "2.1.330": WHY })))));
    f.cx.run_until_parked();
    assert_eq!(versions_asked(&f.host, "claude"), first + 1);
    assert_eq!(names(&mut f), Vec::<String>::new(), "of before they moved");
    assert!(f.host.resolve_newest(cmd::CLI_VERSIONS, Ok(answer(json!({ "2.1.331": WHY })))));
    f.cx.run_until_parked();
    assert_eq!(names(&mut f), ["Claude Code went back to an older version on This PC"]);
    assert_eq!(versions_asked(&f.host, "claude"), first + 1);
}

#[gpui::test]
fn versions_that_did_not_read_are_asked_for_again(cx: &mut TestAppContext) {
    let mut f = open_as(cx, |host| {
        host.answer(cmd::LIBRARY_HOOKS, settled());
        host.answer(cmd::LIBRARY_OVERVIEW, calm());
        host.fail(cmd::CLI_VERSIONS, Some("no answer"));
    });
    leave(&mut f);
    assert_eq!(versions_asked(&f.host, "claude"), 1);
    pass(&mut f, VERSIONS_AGAIN - Duration::from_secs(5));
    assert_eq!(versions_asked(&f.host, "claude"), 1);
    pass(&mut f, Duration::from_secs(5));
    assert_eq!(versions_asked(&f.host, "claude"), 2);
    f.host.fail(cmd::CLI_VERSIONS, None);
    f.host.respond(cmd::CLI_VERSIONS, |args| {
        let versions = json!([{ "dir": "2.1.328", "version": "2.1.328", "current": true }]);
        json!({ "provider": args["provider"], "versions": versions, "bad": { "2.1.330": WHY } })
    });
    pass(&mut f, VERSIONS_AGAIN);
    assert!(names(&mut f)[0].contains("went back"), "{:?}", names(&mut f));
    let asked = versions_asked(&f.host, "claude");
    pass(&mut f, VERSIONS_AGAIN * 3);
    assert_eq!(versions_asked(&f.host, "claude"), asked, "answered, it is left alone");
}

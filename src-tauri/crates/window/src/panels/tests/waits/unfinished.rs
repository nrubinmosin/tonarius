//! What a click on a notification or on the list leaves alone, panel by panel:
//! each case has one thing up that would be lost or that waits for an answer,
//! and beside them what holds nothing and goes.

use super::super::accounts_targets::{add, choose};
use super::*;
use crate::library::demo::answer as library;

fn run(f: &mut Fixture<'_>, lines: &[&str]) {
    for line in lines {
        let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
        assert!(f.cx.update(|window, cx| crate::panels::drive(verb, rest, window, cx)), "{line}");
        f.cx.run_until_parked();
    }
}

fn unfinished(f: &mut Fixture<'_>) -> bool {
    f.view.read_with(f.cx, |v, cx| v.panels.read(cx).unfinished(cx))
}

fn up(f: &mut Fixture<'_>) -> Option<gpui::EntityId> {
    f.open().map(|open| open.view().entity_id())
}

/// No click takes the panel, what is over it or its page away, nor asks.
fn stays(f: &mut Fixture<'_>, what: &str) {
    let panel = up(f);
    assert!(panel.is_some() && unfinished(f), "{what}");
    let calls = f.host.calls().len();
    let claude = Provider::Claude;
    for to in [
        waits::Open::List,
        waits::Open::Review,
        waits::Open::Hook("check-secrets".into()),
        waits::Open::Environment(None),
        waits::Open::Environment(Some("dev-box".into())),
        waits::Open::Library,
        waits::Open::Fix,
        waits::Open::Account(claude, "home".into()),
        waits::Open::Shared(claude),
        waits::Open::Properties("c-codex".into()),
        waits::Open::Power,
        waits::Open::Settings(Page::Updates),
    ] {
        go(f, Some(to.clone()));
        assert_eq!(up(f), panel, "{what}, to {to:?}");
        assert!(unfinished(f), "{what}, to {to:?}");
        assert!(!listed(f) && !hook_up(f, "check-secrets"), "{what}, to {to:?}");
    }
    assert_eq!(f.host.calls().len(), calls, "{what}: nothing was sent");
}

/// The first click takes it all down.
fn goes(f: &mut Fixture<'_>, what: &str) {
    assert!(up(f).is_some() && !unfinished(f), "{what}");
    go(f, Some(waits::Open::List));
    assert!(up(f).is_none() && listed(f), "{what}");
    f.cx.update(|_, cx| waits::entity(cx).update(cx, |w, cx| w.show_list(false, cx)));
}

fn started(cx: &mut TestAppContext, first: impl FnOnce(&FakeHost)) -> Fixture<'_> {
    let mut f = open_as(cx, |host| {
        first(host);
        host.answer(cmd::LIBRARY_HOOKS, listing(|_| {}));
    });
    roomy(&mut f);
    f
}

fn accounts<'a>(cx: &'a mut TestAppContext, scene: &'static str) -> Fixture<'a> {
    let mut f = started(cx, |host| {
        demo::account_editor(host, scene);
        if scene == "paste" {
            demo::account_paste(host, false);
        }
    });
    run(&mut f, &["panel accounts"]);
    f
}

fn name_as(f: &mut Fixture<'_>, field: Entity<gpui_component::input::InputState>, text: &'static str) {
    field.update_in(f.cx, |field, window, cx| field.set_value(text, window, cx));
    f.cx.run_until_parked();
}

#[gpui::test]
fn a_click_leaves_a_sign_in_running(cx: &mut TestAppContext) {
    let mut f = accounts(cx, "");
    run(&mut f, &["signin 0"]);
    let login = |f: &mut Fixture<'_>| f.accounts().read_with(f.cx, |v, _| v.login().map(|login| login.entity_id()));
    let before = login(&mut f);
    assert!(before.is_some());
    stays(&mut f, "a sign-in");
    assert_eq!(login(&mut f), before);
    assert!(f.host.calls_of(crate::cmd::KILL_SESSION).is_empty());
}

#[gpui::test]
fn a_click_leaves_what_accounts_asks_and_what_is_typed_there(cx: &mut TestAppContext) {
    for (scene, lines) in [
        ("", &["adding claude office"][..]),
        ("", &["accounts-root other"]),
        ("", &["delete 0"]),
        ("", &["account-shared claude", "accounts-copy claude"]),
        ("paste", &["paste-settings 0"]),
        ("", &["edit-account 0", "config text {}"]),
        ("accounts-editor-recovery", &["edit-account 0"]),
    ] {
        let mut f = accounts(cx, scene);
        run(&mut f, lines);
        stays(&mut f, lines[lines.len() - 1]);
    }
}

#[gpui::test]
fn a_click_leaves_an_accounts_new_name_and_the_question_after_it(cx: &mut TestAppContext) {
    let mut f = accounts(cx, "");
    let place = f.accounts();
    run(&mut f, &["rename 0"]);
    let field = place.read_with(f.cx, |v, _| v.rename_field()).unwrap();
    name_as(&mut f, field.clone(), "office");
    stays(&mut f, "a new name");
    assert_eq!(field.read_with(f.cx, |field, _| field.value().to_string()), "office");
    // Its rules may move with it: that waits for an answer.
    let (_, _guest) = add(&mut f, "work", 'b', "up");
    let place = choose(&mut f, "This PC");
    f.host.answer(cmd::ACCOUNT_SELECTORS, json!({ "revision": "r", "from": ["agent block"], "to": [] }));
    run(&mut f, &["rename-to office"]);
    assert!(place.read_with(f.cx, |v, _| v.rules_question().is_some()));
    stays(&mut f, "whether the rules move");
    assert!(place.read_with(f.cx, |v, _| v.rules_question().is_some()));
}

#[gpui::test]
fn a_click_takes_down_what_holds_nothing_in_accounts(cx: &mut TestAppContext) {
    for lines in [&["account 0", "accounts-menu more"][..], &["adding claude"], &["rename 0"], &["edit-account 0"]] {
        let mut f = accounts(cx, "");
        run(&mut f, lines);
        goes(&mut f, lines[lines.len() - 1]);
    }
}

#[gpui::test]
fn a_click_leaves_what_settings_asks_and_what_is_typed_there(cx: &mut TestAppContext) {
    let mut f = started(cx, |_| {});
    let settings = f.settings();
    run(&mut f, &["settings-ask accounts-root"]);
    stays(&mut f, "a question of Settings");
    f.escape();
    settings.update_in(f.cx, |v, window, cx| v.type_waiting("QUESTIONS:, Stop here", window, cx));
    stays(&mut f, "the waiting texts");
    f.cx.update(|_, cx| crate::panels::make_way(cx));
    f.cx.update(|window, cx| crate::panels::drive("panel", "none", window, cx));
    f.settings();
    press(&mut f, "settings-editor-input");
    f.cx.simulate_input("code --wait");
    f.cx.run_until_parked();
    stays(&mut f, "the editor's command");
    press(&mut f, "settings-editor-save");
    goes(&mut f, "Settings with all of it saved");
}

fn with_environment(cx: &mut TestAppContext) -> Fixture<'_> {
    let row = json!({ "id": "b".repeat(32), "name": "work", "status": "Running", "containerId": "c", "volume": "tonarius-work", "fingerprint": "f" });
    let mut f = started(cx, |host| {
        host.answer(cmd::ENVIRONMENT_LIST, json!({ "revision": 1, "available": true, "canCreate": true, "environments": [row] }));
    });
    let (_, guest) = add(&mut f, "work", 'b', "up");
    guest.answer(cmd::LIBRARY_FOLDER_OVERVIEW, demo::guest_folder_scope_overview());
    guest.answer(
        crate::cmd::FOLDER_CHILDREN,
        json!({ "path": "/home/agent/projects", "parent": "/home/agent", "entries": ["repo"], "next": null, "id": "projects" }),
    );
    f
}

/// The picker of a folder in an environment, in Settings and in Library.
#[gpui::test]
fn a_click_leaves_a_folder_being_picked(cx: &mut TestAppContext) {
    let mut f = with_environment(cx);
    run(&mut f, &["panel settings", "page trust", "trust-folder work"]);
    stays(&mut f, "a folder to trust");
    run(&mut f, &["panel none", "panel library", "select skill review", "library-rule work"]);
    stays(&mut f, "a folder for a skill");
}

#[gpui::test]
fn a_click_leaves_the_name_of_a_first_environment(cx: &mut TestAppContext) {
    let mut f = started(cx, |host| {
        host.answer(cmd::ENVIRONMENT_LIST, json!({ "revision": 1, "available": true, "canCreate": true, "environments": [] }));
    });
    f.environments();
    goes(&mut f, "Environments");
    f.environments();
    press(&mut f, "environment-name");
    f.cx.simulate_input("dev-box");
    f.cx.run_until_parked();
    stays(&mut f, "an environment's name");
}

fn library_on<'a>(cx: &'a mut TestAppContext, scene: &'static str) -> Fixture<'a> {
    let mut f = started(cx, |host| {
        host.answer(cmd::LIBRARY_OVERVIEW, demo::folder_scope_overview());
        library(host, &FakeHost::new(), scene);
    });
    run(&mut f, &["panel library"]);
    f
}

#[gpui::test]
fn a_click_leaves_what_the_library_asks_and_what_is_typed_there(cx: &mut TestAppContext) {
    const FIND: &str = "shared-hook find guard-main";
    for lines in [
        &["library-group folder-remove"][..],
        &["library-hook add", "library-hook command echo hi"],
        &["shared-hook add", "shared-hook name no-push"],
        &[FIND, "shared-hook rename guard-branches"],
        &[FIND, "shared-hook delete"],
        &[FIND, "shared-hook folder"],
    ] {
        let mut f = library_on(cx, "library-shared-approval-warned");
        run(&mut f, lines);
        stays(&mut f, lines[lines.len() - 1]);
    }
}

#[gpui::test]
fn a_click_leaves_a_new_entry_and_an_entrys_new_name(cx: &mut TestAppContext) {
    for item in ["lib-new-skill", "lib-new-ins"] {
        let mut f = library_on(cx, "library-shared");
        let lib = f.library();
        press(&mut f, "lib-new");
        press(&mut f, item);
        let field = lib.read_with(f.cx, |v, _| if item == "lib-new-skill" { v.new_skill_field() } else { v.new_instructions_field() });
        name_as(&mut f, field, "triage");
        stays(&mut f, item);
    }
    let mut f = library_on(cx, "library-shared");
    let lib = f.library();
    let field = lib.update_in(f.cx, |v, window, cx| v.name_field_of(Entry::Skill("review".into()), window, cx));
    name_as(&mut f, field.clone(), "audit");
    stays(&mut f, "a skill's new name");
    name_as(&mut f, field, "review");
    goes(&mut f, "a name left as it was");
}

#[gpui::test]
fn a_click_leaves_the_question_before_a_hook_goes(cx: &mut TestAppContext) {
    let mut f = hooks_of(cx, "codex", "main");
    run(&mut f, &["library-hook find check", "library-hook remove 0"]);
    assert!(hooks_question(&mut f).is_some());
    stays(&mut f, "a hook to remove");
    assert!(hooks_question(&mut f).is_some());
}

#[gpui::test]
fn a_click_leaves_accept_all(cx: &mut TestAppContext) {
    let mut f = review_with(cx, |_| batch_plan());
    let lib = f.library();
    lib.update(f.cx, |v, cx| assert!(v.drive_accept_all(true, cx)));
    f.cx.run_until_parked();
    stays(&mut f, "Accept all");
    assert!(shown(f.cx, "lib-batch"));
}

#[gpui::test]
fn a_click_takes_down_what_holds_nothing_in_the_library(cx: &mut TestAppContext) {
    for lines in [&["library-group folders"][..], &["library-hook add"], &["shared-hook add"], &["library-incoming"]] {
        let mut f = library_on(cx, "library-shared");
        run(&mut f, lines);
        goes(&mut f, lines[0]);
    }
    let mut f = library_on(cx, "library-shared");
    press(&mut f, "lib-new");
    press(&mut f, "lib-new-skill");
    goes(&mut f, "a new skill without a name");
}

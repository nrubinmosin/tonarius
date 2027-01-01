//! The status bar's screenshot scenes (the harness in shots.rs): the bar in
//! its states over the fixture's chats and the demo's accounts, the panels,
//! and the orphan line. The clock stands still at `NOW_MS`, so the countdowns
//! on them read the same every run.

use super::{Popover, Vitals, cmd, event};
use crate::demo::{self, Scene};
use crate::desktop;
use crate::dto::{CoreState, LinkState, ThemePref};
use crate::host::cmd as host_cmd;
use serde_json::{Value, json};
use std::rc::Rc;
use std::time::Duration;

/// 2026-11-19T12:00:00Z: the instant every demo reads.
pub const NOW_MS: u64 = 1_795_089_600_000;

/// What a shot holds still: the clock, and the pause between the accounts'
/// asks (a shot is taken a moment after the window opens).
#[cfg_attr(not(feature = "shots"), allow(dead_code))]
pub fn hold(v: &mut Vitals) {
    v.set_clock(Rc::new(|| NOW_MS));
    v.set_gap(Duration::ZERO);
}

fn claude() -> Value {
    json!({
        "signedIn": true, "plan": "Max", "haveUsage": true, "h5": 0.42, "week": 0.17,
        "resetH5": "2026-11-19T15:05:00Z", "resetWeek": "2026-11-24T12:00:00Z",
        "scoped": [{ "kind": "weekly", "label": "Fable", "used": 0.91, "resetsAt": "2026-11-24T12:00:00Z" }], "other": [],
        "fetchedAtMs": NOW_MS as f64, "stale": false, "refreshError": null, "rateLimited": null
    })
}

fn codex() -> Value {
    json!({
        "signedIn": true, "plan": "Pro", "haveUsage": true,
        "windows": [
            { "id": "primary", "label": "week", "used": 0.01, "resetsAt": "2026-11-19T12:54:00Z" }
        ],
        "fetchedAtMs": NOW_MS as f64, "stale": false, "rateLimited": null
    })
}

fn offer(core: &str) -> Value {
    json!({ "current": "1.0.0", "offer": {
        "version": "1.0.1",
        "notes": "- The status bar: counts, accounts with usage meters, the update, the CLIs and the power rule.\n- Fixes the orphan line's wording.",
        "pubDate": null, "coreFingerprint": core
    } })
}

/// A power state with the sessions given (id, turn, busy) and the rule.
fn power(holding: bool, armed: Option<(&str, u64, bool)>, ends: Option<u64>, waiting: usize, sessions: &[(&str, &str, bool)]) -> Value {
    json!({
        "keepAwake": true, "holding": holding,
        "armed": armed.map(|(action, quiet, drain)| json!({ "action": action, "quietS": quiet, "armedAtMs": NOW_MS - 600_000, "drain": drain })),
        "countdownEndsAtMs": ends,
        "summary": { "busy": sessions.iter().filter(|s| s.2).count(), "waiting": waiting, "stalled": 0, "idleSinceMs": null,
            "sessions": sessions.iter().map(|(id, turn, busy)| json!({
                "id": id, "turn": turn, "procs": [], "outputFresh": false, "busy": busy, "stalled": null
            })).collect::<Vec<_>>() }
    })
}

fn orphans() -> Value {
    json!([
        { "id": "s-lost-1", "start": { "generation": 1, "core": "c1" }, "provider": "claude", "pid": 5120, "cwd": "C:\\work\\parser", "accountPath": "C:\\accounts\\anthropic\\work", "title": "Parser fix", "status": "busy" },
        { "id": "s-lost-2", "start": { "generation": 2, "core": "c1" }, "provider": "codex", "pid": 6044, "cwd": "C:\\work\\site", "accountPath": "C:\\accounts\\openai\\personal", "title": null, "status": null }
    ])
}

fn base(name: &'static str, theme: ThemePref) -> Scene {
    let up = CoreState { state: LinkState::Up, core: Some(demo::core()), error: None, revision: 1, ..Default::default() };
    Scene {
        name,
        theme,
        core: up,
        then: Vec::new(),
        terminal: None,
        kept: demo::kept(&demo::chats_state(2, true)),
        menu: None,
        click: None,
        answers: vec![(cmd::ACCOUNT_LIMITS, claude()), (cmd::CODEX_LIMITS, codex())],
        failures: Vec::new(),
        events: Vec::new(),
        act: None,
        window_act: None,
        drive: Vec::new(),
        output: None,
        hover: None,
    }
}

/// Enough accounts to overflow in both wide and narrow windows.
pub(super) fn many() -> Value {
    Value::Array(
        (0..15)
            .map(|i| {
                let (p, vendor) = if i == 1 || i % 2 == 0 && i != 2 { ("claude", "anthropic") } else { ("codex", "openai") };
                let n = match i {
                    0 => "an-account-with-a-long-name".into(),
                    1 => "work".into(),
                    2 => "personal".into(),
                    _ => format!("team-{i}"),
                };
                json!({ "provider": p, "name": n, "path": format!("C:\\accounts\\{vendor}\\{n}") })
            })
            .collect(),
    )
}

pub fn scenes(theme: ThemePref) -> Vec<Scene> {
    let two_working = || power(true, None, None, 0, &[("c-codex", "busy", true), ("c-site", "busy", true)]);

    let mut bar = base("status-bar", theme);
    bar.events = vec![(event::POWER_STATE, two_working())];

    let mut chips = base("status-chips", theme);
    chips.answers.push((desktop::cmd::UPDATE_CHECK, offer(&demo::core().fingerprint)));
    chips.events = vec![
        (event::CLI_STATUS, json!({ "provider": "claude", "phase": "downloading", "version": null, "got": 31, "total": 100 })),
        (event::CLI_STATUS, json!({ "provider": "codex", "phase": "downloading", "version": "0.1.0", "got": 100, "total": 100 })),
        (event::POWER_STATE, two_working()),
    ];

    // Every chip at once, with a countdown and its Cancel: the most the bar
    // has to fit.
    let every_chip = |name| {
        let mut all = base(name, theme);
        all.answers.push((desktop::cmd::UPDATE_CHECK, offer(&demo::core().fingerprint)));
        all.events = vec![
            (event::CLI_STATUS, json!({ "provider": "claude", "phase": "downloading", "version": null, "got": 31, "total": 100 })),
            (event::CLI_STATUS, json!({ "provider": "codex", "phase": "downloading", "version": "0.1.0", "got": 100, "total": 100 })),
            (event::POWER_STATE, power(false, Some(("shutdown", 120, false)), Some(NOW_MS + 42_000), 0, &[])),
        ];
        all
    };
    let all = every_chip("status-chips-all");
    // The same on a narrow window, where the update's and the CLIs' chips are
    // under the "…" button: its list opened.
    let mut more = every_chip("status-more");
    more.window_act = Some(|w, _, cx| w.status_bar.update(cx, |s, cx| s.open_more(cx)));

    let mut update = base("status-update-panel", theme);
    update.answers.push((desktop::cmd::UPDATE_CHECK, offer("another-core")));
    update.events = vec![(event::POWER_STATE, power(false, None, None, 0, &[("c-codex", "busy", true), ("c-parser", "waiting", false)]))];
    update.act = Some(|v, cx| v.open_popover(Popover::Update, cx));

    let mut unsaved = base("status-update-unsaved", theme);
    unsaved.answers.push((desktop::cmd::UPDATE_CHECK, offer("another-core")));
    // The sessions stop in the demo core, so the install is asked for.
    let core = serde_json::to_value(desktop::CoreId::of(&demo::core())).expect("a core id");
    unsaved.answers.push((cmd::STOP_ALL_SESSIONS, json!({ "stopped": 2, "core": core })));
    unsaved.failures = vec![(
        desktop::cmd::UPDATE_INSTALL,
        "unsaved: the chat list could not be written (the file is locked by another process, os error 32)",
    )];
    // Confirmed as the panel shows it.
    unsaved.act = Some(|v, cx| {
        if let super::Update::Available(offer) = v.phase().clone() {
            let seen = v.confirmation(&offer, cx);
            v.install(&seen, cx);
        }
    });

    let mut counting = base("status-countdown", theme);
    counting.events = vec![(event::POWER_STATE, power(false, Some(("shutdown", 120, false)), Some(NOW_MS + 42_000), 0, &[]))];

    let mut panel = base("status-power-panel", theme);
    panel.events = vec![(
        event::POWER_STATE,
        power(
            true,
            // What every OS can do, and the note the panel shows for it.
            Some(("shutdown", 300, true)),
            None,
            1,
            &[("c-codex", "busy", true), ("c-site", "busy", true), ("c-parser", "waiting", false)],
        ),
    )];
    panel.events[0].1["summary"]["busy"] = json!(3);
    panel.events[0].1["summary"]["remote"] = json!([{
        "target": "Linux", "name": "Parser", "reason": "working", "processes": ["cargo"]
    }]);
    panel.act = Some(|v, cx| v.open_popover(Popover::Power, cx));

    let mut crowded = base("status-accounts-many", theme);
    crowded.answers.push((host_cmd::LIST_ACCOUNTS, many()));

    let mut overflow = base("status-accounts-overflow", theme);
    overflow.answers.push((host_cmd::LIST_ACCOUNTS, many()));
    overflow.window_act = Some(|w, _, cx| w.status_bar.update(cx, |s, cx| s.open_more_accounts(cx)));

    let mut variants = base("status-accounts-variants", theme);
    let mut yellow = claude();
    yellow["scoped"][0]["used"] = json!(0.78);
    variants.answers.extend([
        (cmd::ACCOUNT_LIMITS, yellow),
        (cmd::CODEX_LIMITS, json!({ "signedIn": false, "haveUsage": false })),
        (crate::panels::cmd::AGENT_BLOCKED_ACCOUNTS, json!(["claude/work"])),
    ]);

    // Usage refused: one account with figures from before, one with none.
    let mut refused = base("status-accounts-refused", theme);
    let mut old = claude();
    old["usageRefused"] = json!(true);
    old["fetchedAtMs"] = json!((NOW_MS - 3 * 3_600_000) as f64);
    refused.answers.extend([
        (cmd::ACCOUNT_LIMITS, old),
        (cmd::CODEX_LIMITS, json!({ "signedIn": true, "haveUsage": false, "windows": [], "usageRefused": true })),
    ]);
    // Enough of them to overflow at any width, and the list opened.
    refused.answers.push((host_cmd::LIST_ACCOUNTS, many()));
    refused.window_act = Some(|w, _, cx| w.status_bar.update(cx, |s, cx| s.open_more_accounts(cx)));

    // What waits for the person: one thing, several, the list of them, and
    // beside every other chip with many accounts.
    let mut review = base("status-review", theme);
    review.answers.push((crate::panels::cmd::LIBRARY_PENDING, json!({ "pending": 3 })));
    review.events = vec![(event::POWER_STATE, two_working())];
    let mut review_crowded = every_chip("status-review-crowded");
    review_crowded.answers.push((host_cmd::LIST_ACCOUNTS, many()));
    review_crowded.answers.push((crate::panels::cmd::LIBRARY_PENDING, json!({ "pending": 12 })));

    let hooks = |several| (crate::panels::cmd::LIBRARY_HOOKS, crate::library::demo::shared::waiting(several));
    let mut waits_one = base("status-waits-one", theme);
    waits_one.answers.push(hooks(false));
    waits_one.events = vec![(event::POWER_STATE, two_working())];
    let several = |name| {
        let mut scene = base(name, theme);
        scene.answers.extend([hooks(true), (crate::panels::cmd::LIBRARY_PENDING, json!({ "pending": 3 }))]);
        scene.events = vec![(event::POWER_STATE, two_working())];
        scene
    };
    let waits = several("status-waits");
    let mut waits_list = several("status-waits-list");
    waits_list.window_act = Some(|_, window, cx| crate::waits::go(&crate::waits::Open::List, window, cx));
    let mut waits_asked = base("status-waits-asked", theme);
    waits_asked.window_act = Some(|_, window, cx| crate::dialogs::demo::asked_aside(window, cx));

    // What of environments, a hook in them and updates waits, more than the list
    // shows at once. Most is put as it is: each is told only after a while.
    let mut outside = base("status-waits-outside", theme);
    outside.answers.push((crate::panels::cmd::LIBRARY_HOOKS, crate::library::demo::shared::listed("library-shared-env-states")));
    outside.window_act = Some(|_, window, cx| {
        crate::waits::put(crate::waits::Source::Environments, crate::environments::signal::examples(), cx);
        crate::waits::put(crate::waits::Source::Updates, crate::settings::signal::examples(), cx);
        crate::waits::go(&crate::waits::Open::List, window, cx);
    });
    // What is wrong inside Tonarius, a row of each kind.
    let mut waits_inside = several("status-waits-inside");
    let troubles = json!({
        "refused": [{ "provider": "claude", "name": "work", "reason": "Your organization asks you to verify your identity." }],
        "copies": [{ "provider": "claude", "from": "work", "failed": [{ "name": "home", "why": "another program has settings.json open" }] }],
        "starts": [
            { "id": "c-codex", "folder": "C:\\work\\lexer", "project": 2 },
            { "id": "c-site", "folder": "C:\\work\\site", "unchecked": true }
        ],
        "unsaved": true, "unread": ["helpers.json"], "damaged": ["chat-ties.json"], "hooksOff": true
    });
    let refused_awake = |mut state: Value| {
        state["awakeRefused"] = json!(true);
        state["holding"] = json!(false);
        state
    };
    waits_inside.answers.push((crate::panels::cmd::CORE_TROUBLES, troubles));
    waits_inside.events = vec![(event::POWER_STATE, refused_awake(two_working()))];
    waits_inside.window_act = waits_list.window_act;
    let mut power_refused = base("status-power-refused", theme);
    power_refused.events = vec![(event::POWER_STATE, refused_awake(two_working()))];
    power_refused.act = Some(|v, cx| v.open_popover(Popover::Power, cx));

    let helper_rows = crate::dialogs::demo::badge_helpers("c-parser");
    let mut helpers = base("status-helper-pills", theme);
    helpers.answers.push((crate::dialogs::cmd::BACKGROUND_HELPERS, helper_rows.clone()));

    let mut waiting = base("status-helper-waiting", theme);
    waiting.answers.push((crate::dialogs::cmd::BACKGROUND_HELPERS, helper_rows));
    waiting.window_act = Some(|_, window, cx| crate::dialogs::open_waiting_helpers_from(None, "status-helpers-waiting", window, cx));

    let mut orphan = base("orphan-line", theme);
    orphan.answers.push((cmd::ORPHAN_SESSIONS, orphans()));
    let mut asking = base("orphan-ask", theme);
    asking.answers.push((cmd::ORPHAN_SESSIONS, orphans()));
    asking.act = Some(|v, cx| v.kill_all(cx));
    let mut listed = base("orphan-list", theme);
    listed.answers.push((cmd::ORPHAN_SESSIONS, orphans()));
    listed.act = Some(|v, cx| v.toggle_orphans(cx));
    let mut asking_one = base("orphan-ask-one", theme);
    asking_one.answers.push((cmd::ORPHAN_SESSIONS, orphans()));
    asking_one.act = Some(|v, cx| {
        v.toggle_orphans(cx);
        v.kill_one("s-lost-2", cx);
    });

    vec![
        bar,
        chips,
        all,
        more,
        update,
        unsaved,
        counting,
        panel,
        crowded,
        overflow,
        variants,
        refused,
        review,
        review_crowded,
        waits_one,
        waits,
        waits_list,
        waits_asked,
        outside,
        waits_inside,
        power_refused,
        helpers,
        waiting,
        orphan,
        asking,
        listed,
        asking_one,
    ]
}

//! Settings → Updates: Tonarius, what runs its sessions, and each CLI in every
//! place. What asks for something comes first, in the page's sentence and as
//! a mark in the list.

use super::parts::{Draw, card, plural, with_start};
use super::view::{Place, SettingsPanel, sentence, slot, words};
use super::{APP_UPDATES, CLI_UPDATES, CliState, CliStatus, CliVersions, VersionRow, starts};
use crate::dto::LinkState;
use crate::environments::Environment;
use crate::kit::{self as ui, Tipped, Tone};
use crate::panels::{self, Provider, local_time};
use crate::scale::u;
use crate::selector::Selector;
use crate::status::{Update, percent};
use gpui::{AnyElement, App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString, Stateful, Styled, div};

/// Something on the page that asks for the person: in a few words for the
/// list, and as a sentence.
struct Matter {
    line: String,
    say: String,
}

/// How the core's word for a rollback by itself begins; a person's is
/// `BY_HAND`.
const BY_ITSELF: &str = "rolled back: ";
const BY_HAND: &str = "rolled back by hand";

/// A version Tonarius went back from by itself, and skips since.
pub(super) fn went_back(versions: &CliVersions) -> Option<&str> {
    versions.bad.iter().find(|(_, why)| why.starts_with(BY_ITSELF)).map(|(version, _)| version.as_str())
}

/// A CLI's own line. Not the core's note that the newest was turned away,
/// where the page says so of that version itself.
fn stands(status: &CliStatus, versions: Option<&CliVersions>) -> String {
    let said = |note: &str| versions.is_some_and(|versions| versions.bad.keys().any(|version| note.starts_with(&format!("{version}, "))));
    match &status.note {
        Some(note) if said(note) => CliStatus { note: None, ..status.clone() }.line(),
        _ => status.line(),
    }
}

fn cli_updates_say(value: &str) -> String {
    let what = match value {
        "automatic" => "Automatic: new versions install as Tonarius finds them.",
        _ => "Ask me: Tonarius says when a version is out, and installs it once you click.",
    };
    with_start(format!("{what} It holds in your environments too."), value, starts::CLI_UPDATES, |_| "asking you".into())
}

fn app_updates_say(value: &str) -> String {
    let text = match value {
        "never" => "Never: Tonarius looks for a newer one of itself, or of the environments' image, only when you ask it to.",
        _ => {
            "At start: Tonarius looks by itself as it starts, and once a day for the environments' image. Nothing installs without your click."
        }
    };
    with_start(text, value, starts::APP_UPDATES, |_| "looking by itself".into())
}

impl SettingsPanel {
    /// The places whose CLIs can be read now, by name, This PC first.
    fn places(&self, cx: &App) -> Vec<(Place, String)> {
        let rows = self.environments.read(cx).rows();
        let up = rows.iter().filter(|row| self.guest(row, cx).is_ok()).map(|row| (Some(row.id.clone()), row.name.clone()));
        std::iter::once((None, "This PC".to_owned())).chain(up).collect()
    }

    fn cli(&self, place: &Place, provider: Provider) -> Option<&CliState> {
        match place {
            None => Some(&self.clis[slot(provider)]),
            Some(id) => self.guest_clis.get(id).map(|guest| &guest.clis[slot(provider)]),
        }
    }

    /// The core that runs, where it is of another version than Tonarius.
    fn old_core<'a>(&self, cx: &'a App) -> Option<&'a str> {
        let link = self.models.core.read(cx).link();
        let core = link.core.as_ref().filter(|_| link.state == LinkState::Up)?;
        (self.version.as_ref()? != &core.version).then_some(core.version.as_str())
    }

    fn matters(&self, cx: &App) -> Vec<Matter> {
        let mut all = Vec::new();
        if let Update::Available(offer) | Update::Unsaved { offer, .. } | Update::Failed { offer: Some(offer), .. } =
            self.models.status.read(cx).phase()
        {
            let new = &offer.version;
            let have = self.version.as_ref().map(|have| format!(" You have {have}.")).unwrap_or_default();
            all.push(Matter { line: format!("Tonarius {new} is out"), say: format!("**Tonarius {new}** is out.{have}") });
        }
        if let Some(old) = self.old_core(cx) {
            let say = format!("Your sessions still run on Tonarius **{old}**.");
            all.push(Matter { line: "restart to finish the last one".into(), say });
        }
        let link = self.models.core.read(cx).link();
        // One with sessions in it that this window may not use is no core
        // that is not there.
        let wrong = match (link.state, &link.core) {
            (LinkState::Mismatch, Some(core)) if core.sessions == 0 => {
                Some(("the core is of another build", "The core of another build of Tonarius is still running."))
            }
            (LinkState::Mismatch, _) => Some(("sessions run in another build", "Your sessions run in another build of Tonarius.")),
            (LinkState::Elevated, Some(_)) => {
                Some(("sessions run as administrator", "Your sessions run in a Tonarius that was started as administrator."))
            }
            (LinkState::Down | LinkState::Elevated, _) => Some(("no session can run now", "No session can run now.")),
            _ => None,
        };
        if let Some((line, say)) = wrong {
            all.push(Matter { line: line.into(), say: format!("{say} See **What runs your sessions**.") });
        }
        for (place, name) in self.places(cx) {
            for provider in Provider::ALL {
                let Some(state) = self.cli(&place, provider) else { continue };
                let cli = provider.label();
                if let Some((versions, bad)) = state.versions.as_ref().and_then(|versions| Some((versions, went_back(versions)?))) {
                    let to = versions.current().map(|row| format!(" to {}", row.version)).unwrap_or_default();
                    let say = format!("**{cli} {bad}** did not work on {name}, so Tonarius went back{to}.");
                    all.push(Matter { line: "a new version failed".into(), say });
                }
                let Some(status) = state.status.as_ref().filter(|status| !status.passing()) else { continue };
                if status.version.is_none() {
                    let say = format!("**{cli}** has no working copy on {name} yet.");
                    all.push(Matter { line: format!("no working {cli} yet"), say });
                } else if status.below_floor {
                    let say = format!("**{cli}** on {name} is too old for this Tonarius.");
                    all.push(Matter { line: format!("{cli} is too old"), say });
                } else if status.phase == "error" {
                    let say = format!("Tonarius could not update **{cli}** on {name}.");
                    all.push(Matter { line: "an update failed".into(), say });
                } else if let Some(offer) = &status.offer {
                    let new = &offer.version;
                    all.push(Matter { line: format!("{cli} {new} is out"), say: format!("**{cli} {new}** is out for {name}.") });
                }
            }
        }
        all
    }

    /// Whether Tonarius and every CLI that can be read was checked since Tonarius
    /// started: only then is anything said to be up to date.
    fn all_checked(&self, cx: &App) -> bool {
        self.models.status.read(cx).current_at().is_some()
            && self.places(cx).iter().all(|(place, _)| {
                Provider::ALL.into_iter().all(|provider| {
                    let status = self.cli(place, provider).and_then(|state| state.status.as_ref());
                    status.is_some_and(|status| status.checked_at_ms.is_some() && !status.passing())
                })
            })
    }

    pub(super) fn updates_marked(&self, cx: &App) -> bool {
        !self.matters(cx).is_empty()
    }

    pub(super) fn updates_line(&self, cx: &App) -> String {
        if let Some(matter) = self.matters(cx).into_iter().next() {
            return matter.line;
        }
        let version = self.version.as_ref().map(|version| format!("Tonarius {version}, ")).unwrap_or_default();
        format!("{version}{}", if self.all_checked(cx) { "nothing to do" } else { "not all checked yet" })
    }

    /// What asks for the person, as the list would say each.
    #[cfg(test)]
    pub(crate) fn updates_lines(&self, cx: &App) -> Vec<String> {
        self.matters(cx).into_iter().map(|matter| matter.line).collect()
    }

    pub(crate) fn updates_say(&self, cx: &App) -> String {
        let matters = self.matters(cx);
        if !matters.is_empty() {
            return matters.into_iter().map(|matter| matter.say).collect::<Vec<_>>().join(" ");
        }
        let updating = match self.models.status.read(cx).phase() {
            Update::Downloading { offer, .. } | Update::Stopping(offer) | Update::Installing(offer) => Some(&offer.version),
            _ => None,
        };
        if let Some(version) = updating {
            return format!("**Tonarius {version}** is being installed.");
        }
        if !self.all_checked(cx) {
            return "Not everything here has been checked since Tonarius started.".into();
        }
        let up = self.places(cx).len() > self.environments.read(cx).rows().len();
        if up { "Everything is up to date.".into() } else { "**This PC** is up to date.".into() }
    }

    /// Check all: Tonarius, and each CLI wherever it can be read.
    fn check_all(&mut self, cx: &mut Context<Self>) {
        self.check_update(cx);
        for (place, _) in self.places(cx) {
            for provider in Provider::ALL {
                let passing = |state: &CliState| state.status.as_ref().is_some_and(CliStatus::passing);
                if self.cli(&place, provider).is_some_and(|state| !passing(state)) {
                    self.check_cli_of(place.clone(), provider, cx);
                }
            }
        }
    }

    pub(super) fn check_all_button(&self, d: &Draw<'_>, cx: &Context<Self>) -> Stateful<Div> {
        let ready = !self.models.status.read(cx).checking();
        let label = if ready { "Check all" } else { "Checking…" };
        let check = self.act(cx, |v, _, cx| v.check_all(cx));
        self.stop(ui::button("settings-check-all", d.p, label, ready, check), ready)
    }

    pub(super) fn updates_page(&self, d: &Draw<'_>, cx: &Context<Self>) -> Vec<AnyElement> {
        let p = d.p;
        let mut parts = vec![
            sentence(p, d.narrow, &self.updates_say(cx)).into_any_element(),
            card(p, "Tonarius")
                .child(self.tonarius_row(d, cx))
                .child(self.app_updates_row(d, cx))
                .child(self.core_row(d, cx))
                .into_any_element(),
            card(p, "Claude Code and Codex").child(self.cli_updates_row(d, cx)).into_any_element(),
        ];
        parts.extend(Provider::ALL.map(|provider| self.cli_card(provider, d, cx).into_any_element()));
        let some = !self.environments.read(cx).rows().is_empty();
        let back = "If the first sessions on a new version fail, Tonarius goes back to the one before by itself.";
        parts.push(ui::note(p, back).into_any_element());
        if some {
            let open = self.act(cx, |_, window, cx| window.defer(cx, |window, cx| panels::open_environment(None, window, cx)));
            let link = self.stop(ui::link("settings-open-environments", p, "Open Environments", true, open), true);
            let own = div().flex().flex_wrap().gap_x(u(8.)).child(ui::note(p, "An environment's own updates are on its page."));
            parts.push(own.child(link).into_any_element());
        }
        parts
    }

    fn tonarius_row(&self, d: &Draw<'_>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let vitals = self.models.status.read(cx);
        let (about, offer) = match vitals.phase() {
            _ if vitals.checking() => ("Looking for a new version…".into(), None),
            Update::Idle => match vitals.current_at() {
                Some(at) => match i64::try_from(at).ok().and_then(local_time) {
                    Some(at) => (format!("The newest. Checked at {at}."), None),
                    None => ("The newest.".into(), None),
                },
                None => ("Not checked since Tonarius started.".into(), None),
            },
            Update::Available(offer) => (format!("{} is ready to download.", offer.version), Some("Update…")),
            Update::Downloading { offer, got, total } => {
                let pct = percent(*got, *total).map(|pct| format!(": {pct}%")).unwrap_or_default();
                (format!("Downloading {}{pct}", offer.version), None)
            }
            Update::Stopping(offer) => (format!("Stopping the sessions before {} is installed…", offer.version), None),
            Update::Installing(offer) => {
                (format!("Starting the installer of {}: Tonarius closes and comes back on it.", offer.version), None)
            }
            Update::Unsaved { offer, .. } => {
                (format!("{} waits: Tonarius could not write what it holds first.", offer.version), Some("Choose…"))
            }
            Update::Failed { offer: Some(offer), why } => (format!("{} was not installed: {why}", offer.version), Some("Update…")),
            Update::Failed { offer: None, why } => (format!("Tonarius could not look for a new version: {why}"), None),
        };
        let failed = matches!(vitals.phase(), Update::Failed { .. }) && !vitals.checking();
        let about = if failed { ui::marked(d.p, Tone::Trouble, div().min_w_0().child(about)) } else { div().child(about) };
        let update = offer.map(|label| {
            let update = self.act(cx, |v, _, cx| v.open_update(cx));
            self.stop(ui::primary("settings-update-install", d.p, label, true, update), true)
        });
        let name = self.version.as_ref().map_or_else(|| "Tonarius".to_owned(), |version| format!("Tonarius {version}"));
        ui::setting_row("settings-tonarius-update", d.p, d.tips, name, about, div().children(update))
    }

    /// When Tonarius looks by itself, and a look now, which works with either.
    fn app_updates_row(&self, d: &Draw<'_>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let value = self.known(&self.update_settings, cx).map(|settings| settings.app.as_str());
        let about = value.map_or_else(|| self.not_known(cx), app_updates_say);
        let choices = APP_UPDATES
            .iter()
            .map(|&(key, label)| (label.into(), value == Some(key), self.act(cx, move |v, _, cx| v.set_app_updates(key, cx))));
        let choices = self.choices("settings-app-updates", choices.collect(), value.is_some(), d.p);
        let vitals = self.models.status.read(cx);
        let (ready, label) = (vitals.may_check(), if vitals.checking() { "Checking…" } else { "Check now" });
        let check = self.act(cx, |v, _, cx| v.check_update(cx));
        let check = self.stop(ui::button("settings-tonarius-check", d.p, label, ready, check), ready);
        let control = div().flex().flex_wrap().justify_end().items_center().gap(u(6.)).child(choices).child(check);
        ui::next_setting_row("settings-app-updates-row", d.p, d.tips, "Check for Tonarius updates", about, control)
    }

    fn cli_updates_row(&self, d: &Draw<'_>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let value = self.known(&self.update_settings, cx).map(|settings| settings.cli.as_str());
        let about = value.map_or_else(|| self.not_known(cx), cli_updates_say);
        let choices = CLI_UPDATES
            .iter()
            .map(|&(key, label)| (label.into(), value == Some(key), self.act(cx, move |v, _, cx| v.set_cli_updates(key, cx))));
        let control = self.choices("settings-cli-updates", choices.collect(), value.is_some(), d.p);
        ui::setting_row("settings-cli-updates-row", d.p, d.tips, "CLI updates", about, control)
    }

    /// What the row of the core says of it, and how it is marked, if at all.
    pub(crate) fn core_words(&self, cx: &App) -> (Option<Tone>, String) {
        let link = self.models.core.read(cx).link();
        let core = link.core.as_ref();
        let started = core.and_then(|core| i64::try_from(core.started).ok()).and_then(local_time);
        let since = started.map(|at| format!(", running since {at}")).unwrap_or_default();
        // Why the core here did not stop for a restart.
        let refused = link.error.as_ref().map(|why| format!(" It did not restart: {}.", why.trim_end_matches('.'))).unwrap_or_default();
        match (link.state, core) {
            (LinkState::Up, Some(core)) => match (self.old_core(cx), &self.version) {
                (Some(old), Some(new)) => {
                    (Some(Tone::Attention), format!("Still Tonarius {old}{since}. Restart it to use {new} everywhere.{refused}"))
                }
                _ => ((!refused.is_empty()).then_some(Tone::Attention), format!("Tonarius's core {}{since}.{refused}", core.version)),
            },
            (LinkState::Up, None) => (None, "Running.".into()),
            (LinkState::Starting, _) => (None, "Starting…".into()),
            (LinkState::Mismatch, Some(core)) if core.sessions == 0 => (
                Some(Tone::Attention),
                format!("Tonarius's core {}, of another build, with no session in it. Restart it to go on.{refused}", core.version),
            ),
            (LinkState::Mismatch, Some(core)) => (
                Some(Tone::Attention),
                format!(
                    "Tonarius's core {}, of another build, with {} in it. Restart it to work with {} here.{refused}",
                    core.version,
                    plural(core.sessions, "session"),
                    if core.sessions == 1 { "it" } else { "them" }
                ),
            ),
            (LinkState::Elevated, Some(core)) => (
                Some(Tone::Attention),
                format!(
                    "Tonarius's core {}, started as administrator, with {} in it. Restart it to run them as usual.{refused}",
                    core.version,
                    plural(core.sessions, "session")
                ),
            ),
            _ => {
                let why = link.error.as_ref().map(|why| format!(" {}.", why.trim_end_matches('.'))).unwrap_or_default();
                (Some(Tone::Trouble), format!("Not running, so no session can work.{why}"))
            }
        }
    }

    fn core_row(&self, d: &Draw<'_>, cx: &Context<Self>) -> impl IntoElement + use<> {
        let p = d.p;
        let link = self.models.core.read(cx).link();
        let core = link.core.as_ref();
        let old = self.old_core(cx);
        let about = match self.core_words(cx) {
            (Some(tone), says) => ui::marked(p, tone, div().min_w_0().child(says)),
            (None, says) => div().child(says),
        };
        // A core that is there is asked about first: what works in it stops.
        // So is one that may be, for the power rule it may hold.
        let there = self.core_there(cx);
        let asks = there || self.models.rule_canceled(cx).is_some();
        let held = self.models.status.read(cx).core_held();
        let ready = link.state != LinkState::Starting && !held;
        let click = self.act(cx, move |v, window, cx| {
            if asks {
                v.ask_restart(window, cx);
            } else {
                v.models.restart_core(cx);
            }
        });
        let why = held.then(|| SharedString::from("Tonarius is being updated."));
        let label = match (there, asks) {
            (true, _) => "Restart…",
            (false, true) => "Start…",
            (false, false) => "Start",
        };
        let button = ui::Button::new("settings-core-restart", label);
        let button = if there && old.is_none() { button } else { button.gel() };
        let button = self.stop(button.enabled(ready).on_click_rc(click).render(p), ready);
        let button = button.tip(d.tips && held, p, why.into_iter().collect());
        let pid = core.map(|core| SharedString::from(format!("Process {}", core.pid)));
        let about = div().id("settings-core-says").child(about).tip(d.tips && pid.is_some(), p, pid.into_iter().collect());
        ui::next_setting_row("settings-core-update", p, d.tips, "What runs your sessions", about, button)
    }

    /// Whether there is a core to restart, not one to start.
    pub(super) fn core_there(&self, cx: &App) -> bool {
        let link = self.models.core.read(cx).link();
        link.core.is_some() && link.state != LinkState::Down
    }

    /// What Restart stops, as the core's board counts it now, and the power
    /// rule it ends.
    pub(super) fn restart_text(&self, cx: &App) -> String {
        const BACK: &str = "Chats come back with their history once it runs again.";
        let status = self.models.status.read(cx);
        let rule = self.models.rule_canceled(cx).map(|says| format!(" {says}")).unwrap_or_default();
        if !self.core_there(cx) {
            return format!("{BACK}{rule}");
        }
        // The chats' states and the helpers come by two ways: nothing is said
        // to be idle before both are in.
        if !status.power_known() || !self.models.workspace.read(cx).helpers_known() {
            return format!("Tonarius does not know what works in it now. What does stops, and loses the answer it is on.{rule} {BACK}");
        }
        let (chats, helpers) = (status.counts(), status.helpers());
        let some = |chats: usize, helpers: usize| {
            let named = [(chats, "chat"), (helpers, "helper")].into_iter().filter(|(n, _)| *n > 0).map(|(n, what)| plural(n, what));
            let named = named.collect::<Vec<_>>().join(" and ");
            (!named.is_empty()).then(|| (named, chats + helpers == 1))
        };
        let mut text = match some(chats.working, helpers.working) {
            None => "Nothing in it is working now.".to_owned(),
            Some((named, true)) => format!("{named} is working. It stops now, and loses the answer it is on."),
            Some((named, false)) => format!("{named} are working. They stop now, and lose the answer they are on."),
        };
        if let Some((named, one)) = some(chats.waiting, helpers.waiting) {
            text.push_str(&format!(
                " {named} {} for you, and {} too.",
                if one { "waits" } else { "wait" },
                if one { "stops" } else { "stop" }
            ));
        }
        if chats.background > 0 {
            text.push_str(&format!(
                " What {} in the background ends.",
                if chats.background == 1 { "1 chat runs".into() } else { format!("{} chats run", chats.background) }
            ));
        }
        format!("{text}{rule} {BACK}")
    }

    /// A CLI in every place: This PC, then each environment.
    fn cli_card(&self, provider: Provider, d: &Draw<'_>, cx: &Context<Self>) -> Div {
        let mut all = card(d.p, provider.label())
            .child(ui::note(d.p, "Sessions use a new version from their next start.").px(u(10.)))
            .child(self.cli_rows(None, "This PC", &self.clis[slot(provider)], provider, d, cx));
        for row in self.environments.read(cx).rows() {
            let state = match self.guest(row, cx) {
                Ok(_) => self.guest_clis.get(&row.id).map(|guest| &guest.clis[slot(provider)]).ok_or("Connecting…".to_owned()),
                Err(why) => Err(why),
            };
            let line = ui::fade(d.p).mx(u(10.));
            all = all.child(line).child(match state {
                Ok(state) => self.cli_rows(Some(row.id.clone()), &row.name, state, provider, d, cx),
                Err(why) => self.cli_out_of_reach(row, provider, why, d, cx),
            });
        }
        all
    }

    fn cli_out_of_reach(&self, row: &Environment, provider: Provider, why: String, d: &Draw<'_>, cx: &Context<Self>) -> Div {
        let id = format!("settings-cli-version-{}-{}", provider.key(), row.id);
        let way = self.way(&format!("settings-cli-{}-{}", provider.key(), row.id), row, d.p, cx);
        div().child(ui::setting_row(&id, d.p, d.tips, row.name.clone(), why, div().children(way)))
    }

    fn cli_rows(&self, place: Place, name: &str, state: &CliState, provider: Provider, d: &Draw<'_>, cx: &Context<Self>) -> Div {
        let p = d.p;
        let key = place.as_ref().map_or_else(|| provider.key().to_owned(), |id| format!("{}-{id}", provider.key()));
        let status = state.status.as_ref();
        let given = self.vitals_of(&place, cx).is_some_and(|vitals| vitals.read(cx).yes_given(provider.into()));
        let coming = given || status.is_some_and(|status| status.target.is_some() || status.agreed.is_some());
        let passing = coming || status.is_some_and(CliStatus::passing);
        let current = state.versions.as_ref().and_then(CliVersions::current).map(|row| row.version.as_str());
        let current = current.or(status.and_then(|status| status.version.as_deref()));
        let none = status.is_some() && current.is_none() && !passing;
        let stands = status.map_or_else(|| "Not read yet.".to_owned(), |status| stands(status, state.versions.as_ref()));
        let mut about = div().flex().flex_col().min_w_0().child(match current {
            Some(version) => div().child(words(p, &format!("**{version}** · {stands}"))),
            None if none => ui::marked(p, Tone::Trouble, div().min_w_0().child(stands)),
            None => div().child(stands),
        });
        if let Some(far) = status.filter(|status| status.phase == "downloading").and_then(|status| percent(status.got, status.total)) {
            about = about.child(div().flex().py(u(4.)).child(ui::meter(p, Some(far as f32 / 100.), p.info)));
        }
        if let Some(versions) = &state.versions {
            for (version, why) in &versions.bad {
                let line = skipped(version, why);
                let id = format!("settings-{key}-skipped-{version}");
                about = about.child(div().selector(move || id.clone()).child(line));
            }
            let kept: Vec<String> = versions.versions.iter().filter(|row| !row.current).map(kept).collect();
            if !kept.is_empty() {
                about = about.child(format!("Also kept: {}.", kept.join(", ")));
            }
        }
        let back = state.versions.as_ref().and_then(CliVersions::back_to).map(|(to, refused)| {
            let of = place.clone();
            let ready = refused.is_none() && !state.rolling;
            let label = if state.rolling { "Going back…".to_owned() } else { format!("Back to {to}…") };
            let ask = self.act(cx, move |v, window, cx| v.ask_roll_back_of(of.clone(), provider, window, cx));
            let button = ui::button(&format!("settings-cli-rollback-{key}"), p, label, ready, ask);
            let why: Vec<SharedString> = refused.map(|why| format!("Tonarius cannot go back to it: {why}.").into()).into_iter().collect();
            self.stop(button, ready).tip(d.tips && !why.is_empty(), p, why)
        });
        // The click is the yes to the version the button names, and to no
        // other that is out by then.
        let offer = status.and_then(|status| status.offer.as_ref()).map(|offer| offer.version.clone());
        let newer = offer.is_some();
        let label: SharedString = match &offer {
            _ if coming => "Installing…".into(),
            _ if passing => "Checking…".into(),
            Some(version) => format!("Install {version}").into(),
            None if none => "Try again".into(),
            None => "Check".into(),
        };
        let check = self.act(cx, move |v, _, cx| match &offer {
            Some(version) => v.install_cli_of(place.clone(), provider, version.clone(), cx),
            None => v.check_cli_of(place.clone(), provider, cx),
        });
        let button = ui::Button::new(format!("settings-cli-check-{key}"), label).enabled(!passing).on_click_rc(check);
        let button = if newer && !passing { button.gel() } else { button };
        let check = self.stop(button.render(p), !passing);
        let buttons = div().flex().flex_wrap().justify_end().gap(u(4.)).children(back).child(check);
        let row = ui::setting_row(&format!("settings-cli-version-{key}"), p, d.tips, name.to_owned(), about, buttons);
        let canary = state.versions.as_ref().and_then(|versions| versions.canary.as_ref()).filter(|canary| !canary.failures.is_empty());
        let canary = canary.map(|canary| {
            let (failed, of, version) = (canary.failures.len(), canary.watched, &canary.version);
            let text =
                format!("{failed} of the {of} sessions started on {} {version} so far failed soon after starting.", provider.label());
            ui::alert(p, Tone::Attention, text)
        });
        let rolled = state.rolled.as_ref().map(|rolled| match rolled {
            Ok(done) => ui::alert(p, Tone::Done, format!("{} went back from {} to {}.", provider.label(), done.from, done.to)),
            Err(why) => ui::alert(p, Tone::Trouble, why.clone()),
        });
        let error = state.error.clone().map(|why| ui::alert(p, Tone::Trouble, why));
        div().flex().flex_col().gap(u(3.)).child(row).children(canary).children(rolled).children(error)
    }
}

/// A version Tonarius does not run, and why.
fn skipped(version: &str, why: &str) -> String {
    let why = if why == BY_HAND { "you went back from it" } else { why.trim_start_matches(BY_ITSELF).trim_end_matches('.') };
    format!("{version} is skipped: {why}. Tonarius waits for the one after it.")
}

/// A version beside the current one, and what it is there for.
fn kept(row: &VersionRow) -> String {
    let tags = [
        (row.previous, "the one before"),
        (row.in_use, "a session runs it"),
        (row.bad.is_some(), "skipped"),
        (row.below_floor, "too old to run"),
    ];
    let tags: Vec<&str> = tags.into_iter().filter(|(on, _)| *on).map(|(_, tag)| tag).collect();
    if tags.is_empty() { row.version.clone() } else { format!("{} ({})", row.version, tags.join(", ")) }
}

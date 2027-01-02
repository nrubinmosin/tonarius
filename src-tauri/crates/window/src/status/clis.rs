//! The CLIs on the bar: one chip while a version is on offer or on its way in
//! any place, This PC or an environment, whichever the bar is about, and the
//! panel a click on it opens there. Each row of it is one CLI in one place, and
//! its button names the one version its click is a yes to, for that place alone
//! (`Vitals::install_cli`).

use super::bar::{StatusBar, panel_frame};
use super::dto::CliStatus;
use super::updates::{Tone, percent};
use super::vitals::{PROVIDERS, Vitals, Yes, cli_shown, provider_key};
use crate::dto::{CliOfferWhy, LinkState};
use crate::identity::Target;
use crate::kit::{self, Gel};
use crate::scale::u;
use crate::selector::Selector;
use crate::settings::Page;
use crate::term::paste::Provider;
use crate::theme::Palette;
use crate::waits;
use gpui::{
    AnyElement, App, Context, Div, Entity, FontWeight, InteractiveElement, MouseDownEvent, ParentElement, Pixels, Styled, Window, div,
};
use std::rc::Rc;

/// A CLI in a place, with something to install there, on its way, refused or
/// failed.
pub(super) struct Row {
    /// The place in a control's name: an environment's id, or `this-pc`.
    key: String,
    place: String,
    vitals: Entity<Vitals>,
    provider: Provider,
    status: CliStatus,
    yes: Option<Yes>,
}

/// What of the rows is drawn: the bar is drawn again only where this changed.
pub(super) type Shown = Vec<(String, Provider, CliStatus, Option<Yes>)>;

impl Row {
    fn installing(&self) -> bool {
        self.status.installing() || matches!(self.yes, Some(Yes::Given(_)))
    }

    fn offered(&self) -> bool {
        !self.installing() && self.status.on_offer().is_some()
    }

    /// Something here is for the person to do, to wait for or to know of a yes.
    /// Without it only a failure is left, which the panel tells of those it has
    /// shown since it opened: the failure took the offer along.
    fn live(&self) -> bool {
        self.installing() || self.offered() || matches!(self.yes, Some(Yes::Refused { .. }))
    }

    pub(super) fn of(&self) -> Of {
        (self.key.clone(), self.provider)
    }
}

/// A CLI in a place, as the panel remembers the ones it has shown.
pub(super) type Of = (String, Provider);

/// Those the open panel has to show as `rows` are now, `seen` being the ones it
/// has shown already.
pub(super) fn listed(rows: Vec<Row>, seen: &[Of]) -> Vec<Row> {
    rows.into_iter().filter(|row| row.live() || seen.contains(&row.of())).collect()
}

/// Every CLI of every place that can be asked now, This PC first.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let Some(targets) = cx.try_global::<crate::Targets>() else { return Vec::new() };
    let up = targets.0.iter().filter(|(_, models)| models.core.read(cx).link().state == LinkState::Up);
    up.flat_map(|(name, models)| {
        let key = match models.host.binding().target {
            Target::ThisPc => "this-pc".to_owned(),
            Target::Docker(id) => id.as_str().to_owned(),
        };
        PROVIDERS.into_iter().filter_map(move |provider| {
            let vitals = models.status.read(cx);
            let row = Row {
                key: key.clone(),
                place: waits::named(name),
                vitals: models.status.clone(),
                provider,
                status: vitals.cli(provider)?.clone(),
                yes: vitals.yes(provider).cloned(),
            };
            (row.live() || row.status.phase == "error").then_some(row)
        })
    })
    .collect()
}

pub(super) fn shown(cx: &App) -> Shown {
    rows(cx).into_iter().map(|row| (row.key, row.provider, cli_shown(&row.status), row.yes)).collect()
}

/// The chip: what is on its way comes first, as what is on offer waits.
pub(super) fn chip(rows: &[Row]) -> Option<(Tone, String)> {
    let many = |n: usize, one: &str, more: &str| if n == 1 { one.to_owned() } else { more.replace("{n}", &n.to_string()) };
    let coming = rows.iter().filter(|row| row.installing()).count();
    if coming > 0 {
        return Some((Tone::Busy, many(coming, "Installing CLI…", "Installing {n} CLIs…")));
    }
    let offered: Vec<_> = rows.iter().filter(|row| row.offered()).collect();
    let first = |row: &&Row| row.status.on_offer().is_some_and(|offer| offer.why == CliOfferWhy::Missing);
    match offered.len() {
        0 => None,
        n if offered.iter().all(first) => Some((Tone::Loud, many(n, "CLI to download", "{n} CLIs to download"))),
        n => Some((Tone::Loud, many(n, "CLI update", "{n} CLI updates"))),
    }
}

/// How far an install is, in words, and as a part of 1 where that is known.
pub(crate) fn progress(status: Option<&CliStatus>, yes: Option<&Yes>) -> (String, Option<f32>) {
    let given = match yes {
        Some(Yes::Given(version)) => Some(version.as_str()),
        _ => None,
    };
    let of = status.and_then(|status| status.target.as_deref().or(status.agreed.as_deref()));
    let version = of.or(given).map(waits::named);
    let version = version.map(|version| format!(" {version}")).unwrap_or_default();
    match status.filter(|status| status.phase == "downloading").map(|status| percent(status.got, status.total)) {
        // All of it is there: it is checked and made current.
        Some(Some(100)) | None => (format!("Installing{version}…"), None),
        Some(Some(pct)) => (format!("Downloading{version} · {pct}%"), Some(pct as f32 / 100.)),
        Some(None) => (format!("Downloading{version}…"), None),
    }
}

pub(crate) fn provider_capsule(p: &Palette, provider: Provider) -> Div {
    let gel = match provider {
        Provider::Claude => Gel::claude(p),
        Provider::Codex => Gel::codex(p),
    };
    kit::capsule_gel(gel, false, crate::workspace::provider_label(provider))
}

impl StatusBar {
    pub(super) fn cli_panel(&self, p: &Palette, rows: &[Row], max_h: Pixels, cx: &Context<Self>) -> AnyElement {
        let mut body = div().flex().flex_col();
        if rows.is_empty() {
            body = body.child("Nothing to install now.");
        } else {
            body = body.child(kit::note(p, "New chats use a new version once it is installed."));
        }
        body = body.children(rows.iter().map(|row| cli_row(p, row)));
        let open = cx.weak_entity();
        let open: kit::OnClick = Rc::new(move |window, cx| {
            let _ = open.update(cx, |bar, cx| bar.show_clis(false, cx));
            // The bar is in the middle of this click.
            window.defer(cx, |window, cx| waits::go(&waits::Open::Settings(Page::Updates), window, cx));
        });
        let body = body.child(div().flex().child(kit::link("cli-panel-settings", p, "Open Updates", true, open)));
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |bar, cx| bar.show_clis(false, cx));
        };
        let panel = panel_frame(p, "cli-panel", "CLI updates", max_h, close, body)
            .on_mouse_down_out(cx.listener(|bar, e: &MouseDownEvent, window, cx| bar.away(e, window, cx)));
        crate::motion::come_in("cli-panel-in", true, panel)
    }
}

fn cli_row(p: &Palette, row: &Row) -> Div {
    let status = &row.status;
    let name = crate::workspace::provider_label(row.provider);
    let have = status.version.as_deref().map(waits::named);
    let offer = status.on_offer().filter(|_| row.offered());
    // The version on offer is on the button.
    let (says, far) = match (offer, &have) {
        _ if row.installing() => progress(Some(status), row.yes.as_ref()),
        (Some(offer), Some(have)) if offer.why == CliOfferWhy::Required => (format!("{have} is too old for this Tonarius"), None),
        (_, Some(have)) => (format!("{have} installed"), None),
        (_, None) => ("Not installed".to_owned(), None),
    };
    let button = offer.map(|offer| {
        let (vitals, provider, version) = (row.vitals.clone(), row.provider, offer.version.clone());
        let yes: kit::OnClick = Rc::new(move |_, cx| {
            vitals.update(cx, |v, cx| v.install_cli(provider, version.clone(), cx));
        });
        let id = format!("cli-install-{}-{}", provider_key(provider), row.key);
        kit::primary(&id, p, format!("Install {}", offer.version), true, yes)
    });
    let title = div()
        .flex()
        .items_center()
        .min_w_0()
        .gap(u(8.))
        .child(provider_capsule(p, row.provider))
        .child(div().min_w_0().truncate().font_weight(FontWeight::BOLD).child(row.place.clone()));
    let words = div().flex().flex_col().flex_1().min_w_0().gap(u(4.)).child(title).child(kit::note(p, says));
    let meter = far.map(|far| div().flex().child(kit::meter(p, Some(far), p.info)));
    let id = format!("cli-row-{}-{}", provider_key(row.provider), row.key);
    let card = kit::card(p).selector(move || id.clone());
    card.child(div().flex().items_center().gap(u(8.)).child(words).children(button)).children(meter).children(trouble(
        p,
        name,
        status,
        row.yes.as_ref(),
    ))
}

/// Why the last yes was not taken, or what it came to if it failed.
pub(crate) fn trouble(p: &Palette, name: &str, status: &CliStatus, yes: Option<&Yes>) -> Option<Div> {
    match yes {
        Some(Yes::Refused { version, why }) => Some(kit::alert(p, kit::Tone::Attention, refused(name, version, why))),
        None if status.phase == "error" && !status.installing() => {
            let why = status.error.as_deref().unwrap_or("Tonarius does not know why");
            Some(kit::alert(p, kit::Tone::Trouble, format!("{name} was not installed: {}", waits::sentence(why))))
        }
        _ => None,
    }
}

/// A yes that came too late for its version, mostly. The core's reason names
/// Settings → Updates; what is on offer now stands beside this.
pub(crate) fn refused(name: &str, version: &str, why: &str) -> String {
    let why = why.split("; look at Settings").next().unwrap_or(why);
    format!("{name} {} was not installed: {}", waits::named(version), waits::sentence(why))
}

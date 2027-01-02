//! The card of the first start: nothing runs yet, for no CLI is there, so it
//! asks which ones to download. It is the one thing of the CLIs that opens by
//! itself, and comes once: Download, Not now and Close each answer it for good
//! (`Prefs::cli_ask`), and after that the status bar's chip and Settings →
//! Updates offer what is missing.
//!
//! It stands over the board and takes nothing by itself: the keyboard stays
//! where it is until Tab brings it here, and the rest of the window works beside
//! it. It is there
//! only while there is no chat, so it is never over one; a chat whose CLI is
//! missing says so itself (term/for_cli.rs).
//!
//! Each tick is a yes to the version beside it as it was drawn, on This PC,
//! given by Download alone. Without a core there is nobody to give it to:
//! Download waits, and the card is answered only once a yes went out.

use crate::dto::{CliOfferWhy, LinkState};
use crate::kit::{self, Button, OnClick};
use crate::models::Models;
use crate::scale::u;
use crate::selector::Selector;
use crate::status::clis::{progress, trouble};
use crate::status::vitals::{PROVIDERS, provider_key};
use crate::term::paste::Provider;
use crate::theme::Palette;
use crate::workspace::provider_label;
use gpui::prelude::FluentBuilder;
use gpui::{
    App, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, Stateful, StatefulInteractiveElement, Styled,
    Window, div,
};
use std::rc::Rc;
use std::time::{Duration, Instant};

const WIDTH: f32 = 400.;
/// Close comes where Download was: the second click of a double one is not for
/// it.
const ARM: Duration = Duration::from_millis(600);

/// A CLI the card asks about.
struct Choice {
    provider: Provider,
    /// The one on offer, or that was last, while the core looks again.
    version: String,
    ticked: bool,
}

enum Stage {
    /// Not known yet whether there is anything to ask.
    Looking,
    Asking(Vec<Choice>),
    /// What was said yes to, and since when it shows how far that is.
    Coming(Vec<Provider>, Instant),
    Over,
}

pub(crate) struct FirstStart {
    models: Models,
    stage: Stage,
}

/// The version of `provider` that waits for the first yes on This PC.
fn missing(models: &Models, provider: Provider, cx: &App) -> Option<String> {
    let offer = models.status.read(cx).cli(provider)?.on_offer()?;
    (offer.why == CliOfferWhy::Missing).then(|| offer.version.clone())
}

impl FirstStart {
    pub(crate) fn new(models: Models, cx: &mut Context<Self>) -> FirstStart {
        cx.observe(&models.status, |this, _, cx| this.look(cx)).detach();
        cx.observe(&models.workspace, |this, _, cx| this.look(cx)).detach();
        cx.observe(&models.core, |this, _, cx| this.look(cx)).detach();
        cx.observe(&models.shell, |this, _, cx| {
            if this.up(cx) {
                cx.notify();
            }
        })
        .detach();
        let mut card = FirstStart { models, stage: Stage::Looking };
        card.look(cx);
        card
    }

    /// No chat is there, and the list is known to have none.
    fn bare(&self, cx: &App) -> bool {
        let workspace = self.models.workspace.read(cx);
        workspace.loaded_yet() && workspace.state.chats().next().is_none()
    }

    /// Whether the card is drawn.
    pub(crate) fn up(&self, cx: &App) -> bool {
        matches!(self.stage, Stage::Asking(_) | Stage::Coming(..)) && self.bare(cx)
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let vitals = self.models.status.read(cx);
        let clis = PROVIDERS.map(|provider| vitals.cli(provider));
        let bare = self.bare(cx);
        let up = self.linked(cx);
        // What the core that is there now has to say of each, it has said.
        let looked = up && clis.iter().all(|cli| cli.is_some_and(|cli| cli.phase != "checking"));
        let asks = clis.iter().flatten().all(|cli| cli.updates == "ask");
        match &mut self.stage {
            Stage::Over => return,
            // The first chat is made: what is missing for it is said there.
            Stage::Asking(_) | Stage::Coming(..) if !bare => self.stage = Stage::Over,
            Stage::Coming(..) => {}
            // One that runs, or is on its way without this card: no first start.
            Stage::Looking | Stage::Asking(_) if clis.iter().flatten().any(|cli| cli.runs() || cli.installing()) => {
                self.stage = Stage::Over;
            }
            Stage::Looking => {
                let Some(prefs) = self.models.workspace.read(cx).settled_prefs() else { return };
                if !prefs.cli_ask {
                    self.stage = Stage::Over;
                    return;
                }
                // Once each was looked for: the card does not grow under the
                // pointer, and names every version it asks about.
                let offered = PROVIDERS.into_iter().filter_map(|provider| Some((provider, missing(&self.models, provider, cx)?)));
                let offered: Vec<_> = offered.map(|(provider, version)| Choice { provider, version, ticked: true }).collect();
                if !looked || !asks || offered.is_empty() || !bare {
                    return;
                }
                self.stage = Stage::Asking(offered);
            }
            Stage::Asking(choices) => {
                for provider in PROVIDERS {
                    let Some(version) = missing(&self.models, provider, cx) else { continue };
                    match choices.iter_mut().find(|choice| choice.provider == provider) {
                        Some(choice) => choice.version = version,
                        // One that was found late is there to tick: no yes was
                        // meant for it by what the card showed until now.
                        None => choices.push(Choice { provider, version, ticked: false }),
                    }
                }
                // While the core is away, or looks again, the card keeps its
                // rows and its ticks.
                if looked {
                    choices.retain(|choice| missing(&self.models, choice.provider, cx).is_some());
                }
                if choices.is_empty() || !asks {
                    self.stage = Stage::Looking;
                }
            }
        }
        cx.notify();
    }

    /// Whether there is a core to give a yes to.
    fn linked(&self, cx: &App) -> bool {
        self.models.core.read(cx).link().state == LinkState::Up
    }

    fn answered(&mut self, next: Stage, cx: &mut Context<Self>) {
        self.stage = next;
        self.models.workspace.update(cx, |w, cx| w.first_start_answered(cx));
        cx.notify();
    }

    fn act(cx: &Context<Self>, f: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> OnClick {
        let this = cx.weak_entity();
        Rc::new(move |_, cx| {
            let _ = this.update(cx, |card, cx| f(card, cx));
        })
    }

    /// The yes to each version that was ticked, as it was drawn. Where none went
    /// out, the card still asks.
    fn download(&mut self, chosen: &[(Provider, String)], cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Asking(_)) {
            return;
        }
        let now = cx.background_executor().now();
        let mut given = Vec::new();
        for (provider, version) in chosen.iter().cloned() {
            if self.models.status.update(cx, |v, cx| v.install_cli(provider, version, cx)) {
                given.push(provider);
            }
        }
        if !given.is_empty() {
            self.answered(Stage::Coming(given, now), cx);
        }
    }

    /// Download as its button gives it (the shots').
    #[cfg(any(test, feature = "shots"))]
    pub(crate) fn demo_download(&mut self, cx: &mut Context<Self>) {
        let chosen: Vec<_> = PROVIDERS.into_iter().filter_map(|p| Some((p, missing(&self.models, p, cx)?))).collect();
        self.download(&chosen, cx);
    }

    fn asking(&self, p: &Palette, choices: &[Choice], cx: &Context<Self>) -> Div {
        let ticked = || choices.iter().filter(|choice| choice.ticked);
        let chosen: Vec<_> = ticked().map(|choice| (choice.provider, choice.version.clone())).collect();
        let rows = choices.iter().map(|&Choice { provider, ref version, ticked }| {
            let flip = Self::act(cx, move |card, cx| {
                if let Stage::Asking(choices) = &mut card.stage {
                    choices.iter_mut().filter(|choice| choice.provider == provider).for_each(|choice| choice.ticked = !choice.ticked);
                }
                cx.notify();
            });
            let id = format!("first-start-{}", provider_key(provider));
            let tick = stop(kit::check(&id, p, provider_label(provider), ticked, true, flip));
            line(p, tick, div().text_color(p.text_dim).child(version.clone()))
        });
        let not_now = Self::act(cx, |card, cx| card.answered(Stage::Over, cx));
        // A version is to be had from a core that is there and offers it.
        let wait = if !self.linked(cx) {
            Some("Tonarius's core is not connected, so nothing can be downloaded now.")
        } else if ticked().any(|choice| missing(&self.models, choice.provider, cx).is_none()) {
            Some("Looking up the newest versions…")
        } else {
            None
        };
        let wait = wait.map(|why| div().selector(|| "first-start-wait".into()).child(kit::note(p, why)));
        let some = !chosen.is_empty() && wait.is_none();
        let download = Self::act(cx, move |card, cx| card.download(&chosen, cx));
        let download = kit::primary("first-start-download", p, "Download", some, download);
        frame(p, "Download", "Choose the CLIs you want to use on this PC.").child(list(p, rows)).children(wait).child(
            foot().child(stop(Button::new("first-start-not-now", "Not now").flat().on_click_rc(not_now).render(p))).child(if some {
                stop(download)
            } else {
                download
            }),
        )
    }

    fn coming(&self, p: &Palette, chosen: &[Provider], since: Instant, cx: &Context<Self>) -> Div {
        let vitals = self.models.status.read(cx);
        let ready = |provider: Provider| vitals.cli(provider).is_some_and(|cli| cli.runs());
        let rows = chosen.iter().map(|&provider| {
            let (status, yes) = (vitals.cli(provider), vitals.yes(provider));
            let name = div().font_weight(FontWeight::BOLD).child(provider_label(provider));
            if ready(provider) {
                return line(p, name, kit::capsule(p, Some(p.ok), "Ready"));
            }
            // A yes of its own to what is on offer now.
            let again = || {
                let offer = status.and_then(|status| status.on_offer());
                let version = offer.filter(|_| self.linked(cx) && !vitals.yes_given(provider))?.version.clone();
                let label = format!("Download {version}");
                let yes = Self::act(cx, move |card, cx| {
                    card.models.status.update(cx, |v, cx| v.install_cli(provider, version.clone(), cx));
                });
                Some(stop(kit::button(&format!("first-start-again-{}", provider_key(provider)), p, label, true, yes)))
            };
            let wrong = status.and_then(|status| trouble(p, provider_label(provider), status, yes));
            if let Some(wrong) = wrong {
                return div().flex().flex_col().child(line(p, name, div().children(again()))).child(wrong.mx(u(10.)).mb(u(8.)));
            }
            let (says, far) = match status.filter(|status| status.installing()) {
                None if !vitals.yes_given(provider) => match again() {
                    // The core that had the yes is gone, and took it along.
                    Some(again) => return line(p, name, again),
                    None => ("Not installed".to_owned(), None),
                },
                status => progress(status, yes),
            };
            let meter = far.map(|far| div().flex().px(u(10.)).pb(u(8.)).child(kit::meter(p, Some(far), p.info)));
            div().flex().flex_col().child(line(p, name, div().text_color(p.text_dim).child(says))).children(meter)
        });
        // Each is in, or did not come.
        let still = |&provider: &Provider| vitals.yes_given(provider) || vitals.cli(provider).is_some_and(|cli| cli.installing());
        let (title, says) = match (chosen.iter().all(|&provider| ready(provider)), chosen.len()) {
            (false, _) if !chosen.iter().any(still) => ("Not everything was downloaded", "A chat can start once its CLI is ready."),
            (false, 1) => ("Downloading the CLI", "Your chats can start as soon as it is ready."),
            (false, _) => ("Downloading the CLIs", "Your chats can start as soon as their CLI is ready."),
            (true, 1) => ("The CLI is ready", "Your chats can start."),
            (true, _) => ("The CLIs are ready", "Your chats can start."),
        };
        let close = Self::act(cx, move |card, cx| {
            if cx.background_executor().now().saturating_duration_since(since) >= ARM {
                card.stage = Stage::Over;
                cx.notify();
            }
        });
        let close = stop(kit::button("first-start-close", p, "Close", true, close));
        frame(p, title, says).child(list(p, rows)).child(foot().child(kit::note(p, "On This PC")).child(close))
    }
}

/// A control the Tab key reaches once the keyboard is on the card.
fn stop(control: Stateful<Div>) -> Stateful<Div> {
    control.focusable().tab_stop(true)
}

fn frame(p: &Palette, title: &'static str, says: &'static str) -> Div {
    let title = div().text_size(u(14.)).font_weight(FontWeight::BOLD).child(title);
    div().flex().flex_col().gap(u(10.)).p(u(14.)).child(title).child(kit::note(p, says))
}

fn list(p: &Palette, rows: impl Iterator<Item = Div>) -> Div {
    let rows = rows
        .enumerate()
        .map(|(i, row)| row.relative().when(i > 0, |d| d.child(kit::paint::fade_line(p).absolute().top_0().left_0().right_0())));
    div().flex().flex_col().rounded(u(kit::R_WELL)).bg(p.well).shadow(kit::sunk(p)).children(rows)
}

fn line(p: &Palette, left: impl IntoElement, right: impl IntoElement) -> Div {
    div().flex().items_center().justify_between().gap(u(10.)).min_h(u(38.)).px(u(10.)).text_color(p.text).child(left).child(right)
}

fn foot() -> Div {
    div().flex().items_center().justify_between().gap(u(8.))
}

impl Render for FirstStart {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let place = div().absolute().inset_0();
        if !self.up(cx) {
            return place;
        }
        let p = self.models.shell.read(cx).palette();
        let card = match &self.stage {
            Stage::Asking(choices) => self.asking(&p, choices, cx),
            Stage::Coming(chosen, since) => self.coming(&p, chosen, *since, cx),
            Stage::Looking | Stage::Over => return place,
        };
        let card = div()
            .id("first-start")
            .selector(|| "first-start".into())
            .on_key_down(kit::tab_controls)
            .occlude()
            .flex()
            .flex_col()
            .w(u(WIDTH))
            .max_w_full()
            .max_h_full()
            .rounded(u(kit::R_CARD))
            .bg(p.board)
            .text_color(p.text)
            .shadow(kit::paint::menu_shadow(&p))
            .child(kit::scroll("first-start-body", &p, div().flex_1().min_h_0().child(card)).gutter_on_overflow());
        place.flex().items_center().justify_center().p(u(12.)).child(card)
    }
}

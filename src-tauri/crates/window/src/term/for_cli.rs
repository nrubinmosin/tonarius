//! A chat whose CLI is not there, or is too old for this Tonarius, in the pane
//! itself (`Phase::ForCli`): what is missing and where, and the download of
//! exactly the version its button names, for the place the chat is in. Once the
//! CLI is in, the chat starts by itself (`on_cli`).

use super::{Phase, TermPane};
use crate::identity::Target;
use crate::kit::{self, OnClick, Tone};
use crate::scale::u;
use crate::selector::Selector;
use crate::settings::Page;
use crate::status::clis::{progress, refused};
use crate::status::vitals::Yes;
use crate::theme::Palette;
use crate::waits;
use crate::workspace::provider_label;
use gpui::{App, Context, Div, FontWeight, InteractiveElement, ParentElement, Styled, div};
use std::rc::Rc;

const WIDTH: f32 = 460.;

/// What the card says.
pub(super) struct Said {
    pub(super) title: String,
    pub(super) text: String,
    /// How the last try ended, where it did not go well: said in its tone.
    pub(super) wrong: Option<Tone>,
    /// Nothing comes before the person clicks.
    pub(super) asks: bool,
}

impl TermPane {
    /// The card's button: the person's yes to `install`, the version it named,
    /// or with none on offer another look.
    pub(super) fn retry_cli(&mut self, install: Option<String>, cx: &mut Context<Self>) {
        let provider = self.spec.provider;
        self.models.status.update(cx, |v, cx| match install {
            Some(version) => {
                v.install_cli(provider, version, cx);
            }
            None => v.retry_cli(provider, cx),
        });
    }

    /// The version the card's button would install.
    pub(super) fn cli_offer(&self, cx: &App) -> Option<String> {
        Some(self.cli(cx)?.on_offer()?.version.clone())
    }

    pub(super) fn cli_said(&self, cx: &App) -> Option<Said> {
        if self.phase != Phase::ForCli {
            return None;
        }
        let name = provider_label(self.spec.provider);
        let at = match self.models.host.binding().target {
            Target::ThisPc => "on This PC".to_owned(),
            target => format!("in {}", waits::named(crate::target_name(&target, cx).unwrap_or("its environment"))),
        };
        let vitals = self.models.status.read(cx);
        let (status, yes) = (self.cli(cx), vitals.yes(self.spec.provider));
        let title = match status.and_then(|s| s.version.as_deref()) {
            Some(_) => format!("{name} is too old {at}"),
            None => format!("{name} is missing {at}"),
        };
        if matches!(yes, Some(Yes::Given(_))) || status.is_some_and(|s| s.installing()) {
            let (far, _) = progress(status, yes);
            let of = status.and_then(|s| s.total.filter(|_| s.phase == "downloading")).map(|total| total.div_ceil(1 << 20));
            let of = of.map(|mb| format!(" of {mb} MB")).unwrap_or_default();
            let text = format!("{far}{of}. The chat starts once {name} is in.");
            return Some(Said { title: format!("Installing {name} {at}"), text, wrong: None, asks: false });
        }
        let offer = status.and_then(|s| s.on_offer());
        let (text, wrong) = match (yes, status) {
            (Some(Yes::Refused { version, why }), _) => (refused(name, version, why), Some(Tone::Attention)),
            (_, Some(s)) if s.phase == "error" => {
                let why = s.error.as_deref().map(|why| format!(": {}", waits::sentence(why))).unwrap_or(".".into());
                (format!("Tonarius could not download {name}, which this chat runs{why}"), Some(Tone::Trouble))
            }
            (_, Some(s)) if offer.is_some() && s.version.is_some() => {
                let old = waits::named(s.version.as_deref().unwrap_or_default());
                (format!("{old} is too old for this Tonarius. Download a newer one to start this chat."), None)
            }
            _ if offer.is_some() => (format!("This chat runs {name}, which is not installed here. Download it to start the chat."), None),
            (_, Some(s)) if s.phase == "idle" && s.note.is_some() => {
                let note = waits::sentence(s.note.as_deref().unwrap_or_default());
                (format!("Tonarius has not installed {name}, which this chat runs: {note}"), Some(Tone::Attention))
            }
            _ => {
                let text = format!("Looking up the newest version of {name}, which this chat runs.");
                return Some(Said { title, text, wrong: None, asks: false });
            }
        };
        Some(Said { title, text, wrong, asks: true })
    }

    /// What the pane says while it waits for its CLI, and whether it waits for
    /// the person: nothing comes before they click its button.
    #[cfg(any(test, tonarius_test))]
    pub(crate) fn cli_wait(&self, cx: &App) -> Option<(String, bool)> {
        self.cli_said(cx).map(|said| (said.text, said.asks))
    }

    pub(super) fn cli_card(&self, p: &Palette, cx: &Context<Self>) -> Option<Div> {
        let Said { title, text, wrong, asks } = self.cli_said(cx)?;
        let text = match wrong {
            Some(tone) => kit::alert(p, tone, text),
            None => kit::note(p, text),
        };
        let (_, far) = progress(self.cli(cx), None);
        let meter = far.filter(|_| !asks).map(|far| div().flex().child(kit::meter(p, Some(far), p.info)));
        let buttons = asks.then(|| {
            let install = self.cli_offer(cx);
            let label = install.as_ref().map_or_else(|| "Try again".to_owned(), |version| format!("Download {version}"));
            let this = cx.weak_entity();
            let yes: OnClick = Rc::new(move |_, cx| {
                let _ = this.update(cx, |pane, cx| pane.retry_cli(install.clone(), cx));
            });
            let open: OnClick = Rc::new(|window, cx| {
                window.defer(cx, |window, cx| waits::go(&waits::Open::Settings(Page::Updates), window, cx));
            });
            div().flex().flex_wrap().items_center().gap(u(12.)).child(kit::primary("term-cli-retry", p, label, true, yes)).child(kit::link(
                "term-cli-updates",
                p,
                "Open Updates",
                true,
                open,
            ))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(u(8.))
            .p(u(12.))
            .child(div().font_weight(FontWeight::BOLD).child(title))
            .child(text)
            .children(meter)
            .children(buttons);
        // In a pane too low for it, it scrolls: the button stays in reach.
        let card = div()
            .id("term-cli-wait")
            .selector(|| "term-cli-wait".into())
            .occlude()
            .cursor_default()
            .flex()
            .flex_col()
            .w(u(WIDTH))
            .max_w_full()
            .max_h_full()
            .rounded(u(kit::R_CARD))
            .bg(p.surface)
            .text_color(p.text)
            .font_family(crate::font::FAMILY)
            .text_size(crate::scale::text())
            .shadow(kit::card_shadow(p))
            .child(kit::scroll("term-cli-body", p, div().flex_1().min_h_0().child(body)).gutter_on_overflow());
        // Clear of the cursor on an empty screen's first line.
        Some(div().absolute().inset_0().flex().items_start().justify_center().p(u(10.)).pt(u(28.)).child(card))
    }
}

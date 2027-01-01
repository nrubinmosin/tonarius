//! Whose a request is: the chat it comes from and the board that lists it. The
//! card (card.rs) and the dialogs (approval.rs, file.rs) show that first, above
//! what is asked.
//!
//! The board and the lookup are the window's own, as they are now: the chat is found
//! by the session's id among the chats of the target the request came from. A core
//! or a guest gives the id alone, and of a helper which chat is at the top of its
//! line, so a guest can at most name another chat of its own environment.
//!
//! The chat's name is the window's record too, but its words can be that target's:
//! unless the person named the chat in Tonarius, they are the title or the opening
//! prompt its core reports (workspace.rs `apply`, `SAVED_TITLE`). So the name is
//! drawn as any other from outside, spelled out and cut in a box, and stands beside
//! what a core has no say in: the board, the environment and, on a dialog, the id.
use super::approval::{Named, chip, line, name, whole};
use super::card::start;
use crate::{identity::Target, scale::u, selector::Selector, state::board_label, theme::Palette};
use gpui::{App, Div, FontWeight, ParentElement, Styled, div};

/// The size of the chat's name and its board, over that of the lines below.
const LARGE: f32 = 15.;
/// The longest id that is never cut, in characters: Tonarius's own have some 14.
const USUAL_ID: usize = 16;

pub(super) struct Whose {
    /// The chat, and its board; None: the window knows of none.
    pub chat: Option<(Named, usize)>,
    /// The session a core named, where that is not the chat itself.
    pub session: Option<(Named, Is)>,
    /// None: This PC.
    pub environment: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Is {
    /// Under the chat, or under none the window has.
    Helper,
    /// Neither a chat nor a helper of the window's lists.
    Unknown,
}

impl Whose {
    /// Of a request that session `asked` of `target` made, or stands above.
    pub fn of(target: &Target, asked: &Named, cx: &App) -> Whose {
        let models = crate::target_models(target, cx);
        let workspace = models.as_ref().map(|m| m.workspace.read(cx));
        let chat = |id: &str| {
            let chat = workspace?.state.find(id)?;
            // No more of a name is read than is shown: a card is drawn over and over.
            Some((Named { id: chat.id.clone(), name: start(&chat.name) }, chat.board))
        };
        let environment =
            (target != &Target::ThisPc).then(|| crate::target_name(target, cx).unwrap_or("a disconnected environment").to_owned());
        if let Some(chat) = chat(&asked.id) {
            return Whose { chat: Some(chat), session: None, environment };
        }
        let helper = workspace.and_then(|w| w.helper(&asked.id));
        let is = if helper.is_some() { Is::Helper } else { Is::Unknown };
        let top = helper.and_then(|h| chat(h.top.as_deref()?));
        Whose { chat: top, session: Some((Named { id: start(&asked.id), name: start(&asked.name) }, is)), environment }
    }

    /// The name that comes first, and whose it is.
    fn first(&self) -> Option<(&Named, Option<Is>)> {
        match (&self.chat, &self.session) {
            (Some((chat, _)), _) => Some((chat, None)),
            (None, session) => session.as_ref().map(|(session, is)| (session, Some(*is))),
        }
    }

    /// The card's first line.
    pub fn on_card(&self, p: &Palette) -> Div {
        self.row(p, ["card-chat", "card-board"], |is| {
            Some(match is? {
                Is::Helper => "Helper",
                Is::Unknown => "Session",
            })
        })
    }

    /// The dialog's first line: the card's, with what the name is of and its id.
    /// `above`: what the session is to the request, where it is a helper with no
    /// chat to name before it.
    pub fn on_dialog(&self, p: &Palette, above: &'static str) -> Div {
        let label = |is| match is {
            None => "Chat",
            Some(Is::Helper) => above,
            Some(Is::Unknown) => "Session",
        };
        // A longer id than Tonarius gives is cut before the names, but for its start.
        let id = self.first().filter(|(named, _)| !named.name.trim().is_empty()).map(|(named, _)| {
            let id = div().text_color(p.text_dim).child(name(&named.id));
            let usual = named.id.chars().count() <= USUAL_ID;
            let id = if usual { id.flex_none() } else { id.flex_shrink(1000.).min_w(u(80.)).truncate() };
            id.selector(|| "asks-id".into())
        });
        self.row(p, ["asks-chat", "asks-board"], |is| Some(label(is))).children(id).pb(u(4.))
    }

    /// The environment by its whole name, on a line of a dialog's: two may differ
    /// only past where the first line cuts them.
    pub fn environment_line(&self, p: &Palette) -> Option<Div> {
        let name = whole(p, self.environment.as_ref()?).selector(|| "asks-environment".into());
        Some(line(p, "In the environment", div().flex().min_w_0().child(name)))
    }

    /// One line, no taller than another: a request has to fit the smallest screen
    /// below it. Where it is short of room, a long environment's name and an id
    /// longer than Tonarius gives are cut first, each to its start, then the chat's
    /// name. The board, a usual id and a short environment's name never are.
    fn row(&self, p: &Palette, [chat, board]: [&'static str; 2], label: impl Fn(Option<Is>) -> Option<&'static str>) -> Div {
        let environment = self.environment.as_ref().map(|name| {
            let chip = chip(p, name);
            // A short name has no more to give.
            let chip = if name.chars().count() > 8 { chip.flex_shrink(1000.).min_w(u(64.)) } else { chip.flex_none() };
            [div().flex_none().text_color(p.text_dim).child("in"), chip]
        });
        div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(u(6.))
            .line_height(u(18.))
            .children(self.first().map(|(named, is)| {
                let label = label(is)
                    .map(|label| div().flex_none().text_color(p.text_dim).child(label).selector(move || format!("{chat}-{label}")));
                let name = large(chip(p, named.shown())).selector(move || chat.into());
                div().flex().min_w_0().items_center().gap(u(6.)).children(label).child(name)
            }))
            .children(self.chat.as_ref().map(|(_, on)| {
                let on = format!("Board {}", board_label(*on));
                large(div().flex_none().child(on)).selector(move || board.into())
            }))
            .children(environment.into_iter().flatten())
    }
}

/// `text` as what the eye meets first.
fn large(text: Div) -> Div {
    text.text_size(u(LARGE)).font_weight(FontWeight::BOLD)
}

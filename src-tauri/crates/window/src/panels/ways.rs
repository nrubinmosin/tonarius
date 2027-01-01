//! Where a click on what waits leads (waits.rs): to the page of the thing
//! itself. A panel in the way, with all that is over it, goes first, unless
//! something in it is unfinished: then nothing is touched.

use super::{Layer, Open as Up, Panel, PanelLayer};
use crate::library::AccountRef;
use crate::status::vitals::Popover;
use crate::waits::Open;
use gpui::{App, Context, Entity, Window};

fn layer(cx: &App) -> Option<Entity<PanelLayer>> {
    cx.try_global::<Layer>()?.0.upgrade()
}

pub(crate) fn open(to: &Open, window: &mut Window, cx: &mut App) {
    if *to == Open::Power {
        // Over the bar, where no panel covers it.
        if super::make_way(cx)
            && let Some(models) = crate::target_models(&crate::identity::Target::ThisPc, cx)
        {
            models.status.update(cx, |v, cx| {
                if v.popover() != Some(Popover::Power) {
                    v.open_popover(Popover::Power, cx);
                }
            });
        }
    } else if let Some(layer) = layer(cx) {
        layer.update(cx, |l, cx| {
            if !l.unfinished(cx) {
                l.lead(to, window, cx);
            }
        });
    }
    if is_up(to, cx) {
        crate::waits::opened(to.clone(), cx);
    }
}

pub(crate) fn is_up(what: &Open, cx: &App) -> bool {
    if *what == Open::Power {
        return !super::any_up(cx)
            && crate::target_models(&crate::identity::Target::ThisPc, cx)
                .is_some_and(|models| models.status.read(cx).popover() == Some(Popover::Power));
    }
    let Some(layer) = layer(cx) else { return false };
    match (&layer.read(cx).open, what) {
        (Some(Up::Library(v)), Open::Library) => v.read(cx).banners_in_view(cx),
        (Some(Up::Library(v)), Open::Fix) => v.read(cx).problems_in_view(),
        (Some(Up::Accounts(v)), Open::Account(..) | Open::Shared(_)) => v.read(cx).in_view(cx).as_ref() == Some(what),
        (Some(Up::Properties(v)), Open::Properties(id)) => v.read(cx).is_of(id),
        // What it says over any page it says over the list.
        (Some(Up::Environments(v)), Open::Environment(name)) => name.is_none() || v.read(cx).in_view() == name.as_deref(),
        (Some(Up::Settings(v)), Open::Settings(_)) => v.read(cx).in_view().as_ref() == Some(what),
        _ => false,
    }
}

impl PanelLayer {
    /// What is up is not `unfinished`.
    fn lead(&mut self, to: &Open, window: &mut Window, cx: &mut Context<Self>) {
        match to {
            Open::Library | Open::Fix => {
                let Some(v) = self.library_for(window, cx) else { return };
                v.update(cx, |v, cx| {
                    if v.clear_over(window, cx) {
                        match to {
                            Open::Fix => v.show_layout_problems(cx),
                            _ => v.show_banners(cx),
                        }
                    }
                });
            }
            Open::Account(..) | Open::Shared(_) => {
                self.open(Panel::Accounts, window, cx);
                let Some(Up::Accounts(v)) = &self.open else { return };
                v.update(cx, |v, cx| {
                    // The most there is one over another, and some to spare.
                    if !(0..12).any(|_| v.may_close(window, cx)) {
                        return;
                    }
                    match to {
                        Open::Account(provider, name) => {
                            v.show_account(crate::identity::Target::ThisPc, &AccountRef { provider: *provider, name: name.clone() }, cx);
                        }
                        Open::Shared(provider) => v.show_shared(*provider, cx),
                        _ => {}
                    }
                });
            }
            Open::Properties(id) => {
                if let Some(models) = crate::target_models(&crate::identity::Target::ThisPc, cx) {
                    self.properties_for(models, id, window, cx);
                }
            }
            Open::Environment(name) => {
                self.open(Panel::Environments, window, cx);
                if let Some(Up::Environments(v)) = &self.open {
                    v.update(cx, |v, cx| match name {
                        Some(name) => v.show(name, cx),
                        None => v.show_list(cx),
                    });
                }
            }
            Open::Settings(page) => {
                self.open(Panel::Settings, window, cx);
                if let Some(Up::Settings(v)) = &self.open {
                    v.update(cx, |v, cx| v.show(*page, cx));
                }
            }
            Open::Review | Open::Hook(_) | Open::Asked(_) | Open::Power | Open::List => {}
        }
    }
}

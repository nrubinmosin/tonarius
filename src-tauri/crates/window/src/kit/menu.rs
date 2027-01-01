//! Menus and the drop-down list: a rounded window casting a shadow, its
//! lines in the selection bar under the pointer, a tick before the one
//! chosen, headings and fade lines between groups. A drop-down's face is a
//! sunken field with the choice and a caret that turns, its list such a
//! menu hung under it.

use super::button::{Button, OnClick, id_of};
use super::paint::{
    H, R, R_MENU, R_WELL, Ringed, bar_edges, disabled_text, fade, hover_glow, menu_danger_text, menu_ground, menu_highlight, menu_shadow,
    ring, sunk, sunk_edged, vgrad,
};
use super::scroll::scroll;
use super::tip::Tipped;
use crate::glow::{Look, drawn, posed_lit};
use crate::scale::u;
use crate::selector::Selector;
use crate::theme::Palette;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ClickEvent, Div, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels,
    RenderOnce, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, StyleRefinement, Styled, Window, anchored, deferred, div,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(crate) const PANE_MENU_ROW_H: f32 = 18.;

/// One line of a menu.
pub enum Line {
    Item(MenuItem),
    /// A group's heading, dim, with its selector where it has one.
    Heading(SharedString, Option<String>),
    /// A rule between groups.
    Rule,
    /// A few buttons side by side after what they are about.
    Picks(SharedString, Vec<Pick>),
}

/// One button of `Line::Picks`.
pub struct Pick {
    pub id: String,
    pub label: SharedString,
    /// What stands already: marked, and it takes no click.
    pub on: bool,
    pub tip: Option<SharedString>,
    pub focus: Option<FocusHandle>,
    pub on_click: OnClick,
}

pub struct MenuItem {
    pub id: String,
    pub label: SharedString,
    hint: Option<SharedString>,
    focus: Option<FocusHandle>,
    /// A tick before it: the one chosen, or a box ticked.
    pub ticked: bool,
    pub enabled: bool,
    /// Performs a destructive action.
    pub danger: bool,
    /// Levels under a heading or parent item.
    indent: usize,
    pub on_click: OnClick,
    tip: Option<Vec<SharedString>>,
    informational: bool,
    keyboard: bool,
}

impl MenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<SharedString>, on_click: OnClick) -> MenuItem {
        MenuItem {
            id: id.into(),
            label: label.into(),
            hint: None,
            focus: None,
            ticked: false,
            enabled: true,
            danger: false,
            indent: 0,
            on_click,
            tip: None,
            informational: false,
            keyboard: false,
        }
    }

    /// A read-only value in a menu, drawn as ordinary text.
    pub fn information(id: impl Into<String>, label: impl Into<SharedString>) -> MenuItem {
        let mut item = Self::new(id, label, Rc::new(|_, _| {})).enabled(false);
        item.informational = true;
        item
    }

    pub fn hint(mut self, hint: Option<SharedString>) -> Self {
        self.hint = hint;
        self
    }

    pub fn with_focus(mut self, focus: Option<FocusHandle>) -> Self {
        self.focus = focus;
        self
    }

    pub fn ticked(mut self, ticked: bool) -> Self {
        self.ticked = ticked;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn indent(mut self, indent: usize) -> Self {
        self.indent = indent;
        self
    }

    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    pub fn keyboard(mut self) -> Self {
        self.keyboard = true;
        self
    }

    /// Constrain a row to the menu's width and offer its details on hover.
    pub fn truncate(mut self, tips: bool, lines: Vec<SharedString>) -> Self {
        self.tip = Some(if tips { lines } else { Vec::new() });
        self
    }
}

/// A stop of the keyboard's, ringed while it is there; `radius` its face's
/// rounding.
pub(crate) fn key_target(d: Stateful<Div>, p: &Palette, radius: f32) -> Stateful<Div> {
    d.tab_index(0).ring_round(p, radius)
}

/// The same for a flat face, which the ring round an opaque one would fill.
pub(crate) fn flat_key_target(d: Stateful<Div>, p: &Palette, radius: f32) -> Stateful<Div> {
    d.tab_index(0).ring_inside(p, radius)
}

/// Whether the key is Tab, and then whether it goes back.
pub(crate) fn tab_key(event: &KeyDownEvent) -> Option<bool> {
    let modifiers = event.keystroke.modifiers;
    let plain = !(modifiers.control || modifiers.alt || modifiers.platform || modifiers.function);
    (event.keystroke.key == "tab" && plain).then_some(modifiers.shift)
}

pub(crate) fn tab_controls(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let Some(back) = tab_key(event) else { return };
    if back {
        window.focus_prev(cx);
    } else {
        window.focus_next(cx);
    }
    cx.stop_propagation();
}

/// A menu's window: its lines, at least `min_w` wide, its own id and
/// selector `id`. It takes the clicks under it (`occlude`).
pub fn menu(id: &str, p: &Palette, min_w: Pixels, lines: Vec<Line>) -> Stateful<Div> {
    menu_list(id, p, min_w, lines, None, None)
}

pub(crate) fn menu_with_scroll(
    id: &str,
    p: &Palette,
    min_w: Pixels,
    lines: Vec<Line>,
    keyboard: Option<(&ScrollHandle, &FocusHandle)>,
) -> Stateful<Div> {
    menu_list(id, p, min_w, lines, None, keyboard)
}

fn menu_list(
    id: &str,
    p: &Palette,
    min_w: Pixels,
    lines: Vec<Line>,
    tips: Option<bool>,
    keyboard: Option<(&ScrollHandle, &FocusHandle)>,
) -> Stateful<Div> {
    let any_tick = lines.iter().any(|l| matches!(l, Line::Item(i) if i.ticked));
    let selector = id.to_owned();
    let mut first = keyboard.map(|(_, first)| first);
    let stops: Rc<[String]> = lines
        .iter()
        .filter_map(|l| match l {
            Line::Item(item) if item.enabled && item.keyboard => Some(item.id.clone()),
            _ => None,
        })
        .collect();
    let row_height = u(if keyboard.is_some() { PANE_MENU_ROW_H } else { H });
    let rows = lines.into_iter().enumerate().map(|(index, row)| {
        let focus = match &row {
            Line::Item(item) if item.enabled && item.keyboard => first.take().cloned(),
            _ => None,
        };
        line(p, any_tick, row, tips, row_height, keyboard.map(|(scroll, _)| (scroll.clone(), index, focus.map(|f| (f, stops.clone())))))
    });
    let area = scroll(id_of("menu-scroll"), p, div().flex().flex_col().min_h_0().p(u(4.)).children(rows)).gutter_on_overflow();
    let area = match keyboard {
        Some((scroll, _)) => area.tracked(scroll),
        None => area,
    };
    div()
        .id(id_of(id))
        .when(keyboard.is_some(), |menu| menu.tab_index(-1).tab_stop(false).tab_group().on_key_down(tab_controls))
        .selector(move || selector.clone())
        .occlude()
        .flex()
        .flex_col()
        .min_w(min_w)
        .when(tips.is_some(), |d| d.w(min_w))
        .max_h(u(320.))
        .bg(menu_ground(p))
        .text_color(p.text)
        .rounded(u(R_MENU))
        .shadow(menu_shadow(p))
        .child(area)
}

/// The handle a menu's opener gives the keyboard to, and the ids of the lines
/// it stops at.
type Entry = (FocusHandle, Rc<[String]>);

/// The line the keyboard was on as last drawn, and its handle.
type LastFocus = RefCell<Option<(SharedString, FocusHandle)>>;

/// A line the keyboard stops at, with a handle of its own by its id, so that it
/// stays on that action as lines come and go. The first line takes it from
/// the menu's entry, and from a line that left while the keyboard was on it.
#[derive(IntoElement)]
struct FocusRow {
    id: SharedString,
    row: Stateful<Div>,
    scroll: ScrollHandle,
    index: usize,
    first: Option<Entry>,
}

impl RenderOnce for FocusRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = SharedString::from(format!("menu-row-focus-{}", self.id));
        let state = window.use_keyed_state(key, cx, |_, cx| (cx.focus_handle().tab_stop(true), Rc::new(Cell::new(false))));
        let (focus, was_focused) = state.read(cx);
        let (focus, was_focused) = (focus.clone(), was_focused.clone());
        let last = window.use_keyed_state("menu-last-focus", cx, |_, _| LastFocus::default());
        if let Some((entry, stops)) = &self.first {
            let left = |(id, handle): &(SharedString, FocusHandle)| {
                let id: &str = id;
                handle.is_focused(window) && !stops.iter().any(|stop| stop == id)
            };
            if entry.is_focused(window) || last.read(cx).borrow().as_ref().is_some_and(left) {
                window.focus(&focus, cx);
            }
        }
        let focused = focus.is_focused(window);
        if focused {
            last.read(cx).replace(Some((self.id.clone(), focus.clone())));
        }
        let previously_focused = was_focused.replace(focused);
        if focused && !previously_focused {
            self.scroll.scroll_to_item(self.index);
        }
        self.row.track_focus(&focus)
    }
}

fn line(
    p: &Palette,
    any_tick: bool,
    l: Line,
    tips: Option<bool>,
    row_height: Pixels,
    scroll: Option<(ScrollHandle, usize, Option<Entry>)>,
) -> AnyElement {
    match l {
        Line::Rule => fade(p).into_any_element(),
        Line::Picks(label, picks) => div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(4.))
            .px(u(8.))
            .py(u(2.))
            .text_color(p.text)
            .whitespace_nowrap()
            .child(div().flex_1().min_w_0().truncate().child(label))
            .children(picks.into_iter().map(|pick| {
                let Pick { id, label, on, tip, focus, on_click } = pick;
                let button = Button::new(id, label).small().w(u(24.)).on(on);
                let button = if on { button } else { button.on_click_rc(on_click) };
                button
                    .render(p)
                    .when_some(focus.filter(|_| !on), |d, focus| d.track_focus(&focus))
                    .when_some(tip, |d, tip| d.tip(true, p, vec![tip]))
            }))
            .into_any_element(),
        Line::Heading(text, selector) => div()
            .when_some(selector, |d, s| d.selector(move || s.clone()))
            .px(u(10.))
            .pt(u(4.))
            .h(row_height)
            .flex_none()
            .flex()
            .items_center()
            .text_size(u(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(p.text_dim)
            .whitespace_nowrap()
            .child(div().flex_1().min_w_0().truncate().child(text))
            .into_any_element(),
        Line::Item(item) => {
            let MenuItem { id, label, hint, focus, ticked, enabled, danger, indent, on_click, tip, informational, keyboard } = item;
            let fg = if !enabled && !informational {
                disabled_text(p)
            } else if danger {
                menu_danger_text(p)
            } else {
                p.text
            };
            let sel = id.clone();
            let (top, bottom, hi_fg) = menu_highlight(p);
            // Lit by the pointer or by the keyboard, one look for both.
            let lit = move |s: StyleRefinement| s.bg(vgrad(top, 0., bottom, 1.)).text_color(hi_fg).shadow(bar_edges(true));
            let tip = tip.or_else(|| tips.map(|show| if show { vec![label.clone()] } else { Vec::new() }));
            let row = div()
                .id(id_of(&id))
                .selector(move || sel.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.))
                .relative()
                .pl(u(8. + 10. * indent.min(6) as f32))
                .pr(u(8.))
                .h(row_height)
                .rounded(u(4.))
                .text_color(fg)
                .whitespace_nowrap()
                .when(any_tick, |d| {
                    d.child(div().relative().flex_none().w(u(12.)).font_weight(FontWeight::BOLD).children(ticked.then_some("✓")))
                })
                .child(div().relative().flex_1().when(tip.is_some(), |d| d.min_w_0().truncate()).child(label))
                .children(hint.map(|hint| div().flex_none().opacity(0.75).child(hint)))
                .when_some(tip.filter(|lines| !lines.is_empty()), |d, lines| d.tip(true, p, lines))
                .when_some(focus, |d, focus| d.track_focus(&focus).focus_visible(lit))
                .when(enabled && keyboard, |d| d.tab_index(0).focus_visible(lit))
                .when(posed_lit(), |mut d| {
                    let style = lit(std::mem::take(d.style()));
                    *d.style() = style;
                    d
                })
                .when(enabled, |d| {
                    d.when(tips.is_some(), |d| d.focusable().tab_stop(true).focus(lit)).hover(lit).on_click(
                        move |_: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            on_click(window, cx)
                        },
                    )
                });
            if let (true, Some((scroll, index, first))) = (enabled && keyboard, scroll) {
                FocusRow { id: id.into(), row, scroll, index, first }.into_any_element()
            } else {
                row.into_any_element()
            }
        }
    }
}

/// A drop-down list: its face says what is chosen; open, the items hang
/// under it over whatever is there, until one is picked or a click lands
/// elsewhere (`on_close`); a list of boxes ticked one after another keeps
/// it open from its picks. Items of a group follow its
/// heading, indented, as the items are given in order.
pub struct Dropdown {
    pub id: String,
    pub face: SharedString,
    pub open: bool,
    pub enabled: bool,
    pub width: Pixels,
    pub items: Vec<DropItem>,
    pub on_toggle: OnClick,
    pub on_close: OnClick,
}

pub struct DropItem {
    pub label: SharedString,
    /// Chosen, or a box ticked: a tick before it.
    pub chosen: bool,
    pub enabled: bool,
    /// The heading it is listed under; None for the items before any.
    pub group: Option<SharedString>,
    pub pick: OnClick,
}

pub fn caret(open: bool, color: gpui::Hsla, enabled: bool) -> Div {
    div().relative().flex_none().size(u(12.)).child(drawn(Look::Caret { open, color }, u(R)).enabled(enabled))
}

impl Dropdown {
    pub fn render(self, p: &Palette) -> Stateful<Div> {
        self.draw(p, None)
    }

    /// Constrain a long list label to the supplied width and offer its text on hover.
    pub fn render_fitted(self, p: &Palette, list_width: Pixels, tips: bool) -> Stateful<Div> {
        self.draw(p, Some((list_width, tips)))
    }

    fn draw(self, p: &Palette, fitted: Option<(Pixels, bool)>) -> Stateful<Div> {
        let Dropdown { id, face, open, enabled, width, items, on_toggle, on_close } = self;
        let fg = if enabled { p.text } else { disabled_text(p) };
        let look = Look::Well { well: p.well, sunk: if enabled { sunk_edged(p) } else { sunk(p) }, glow: hover_glow(p), ring: ring(p) };
        let inner = div()
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap(u(8.))
            .w(width)
            .h(u(H))
            .pl(u(8.))
            .pr(u(4.))
            .rounded(u(R_WELL))
            .text_color(fg)
            .font_weight(FontWeight::BOLD)
            .child(drawn(look, u(R_WELL)).when(enabled, |f| f.hover()))
            .child(div().relative().flex_1().min_w_0().truncate().child(face.clone()))
            .child(caret(open, p.muted(), enabled));
        let selector = id.clone();
        let toggle = on_toggle.clone();
        let mut root =
            div().id(id_of(&id)).selector(move || selector.clone()).flex_none().ring_round(p, R_WELL).child(inner).when(enabled, |d| {
                d.on_click(move |_: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    toggle(window, cx)
                })
            });
        if let Some((_, tips)) = fitted {
            root = root.tip(tips && !open, p, vec![face]);
        }
        if open {
            let list = menu_list(
                &format!("{id}-list"),
                p,
                fitted.map_or(width, |(list_width, _)| list_width),
                grouped(&id, items),
                fitted.map(|(_, tips)| tips),
                None,
            )
            .on_mouse_down_out(move |_, window, cx| on_close(window, cx));
            // Hung under the face: anchored where it is laid out, which a
            // box just below the face's top left puts there.
            let below = div()
                .absolute()
                .top(u(H + 5.))
                .left_0()
                .child(deferred(anchored().snap_to_window_with_margin(u(8.)).child(list)).with_priority(1));
            root = root.relative().child(below);
        }
        root
    }
}

/// The list's lines: each item, and a group's heading before its first.
/// Items keep their numbers (`{id}-{i}`) whatever the headings between them.
fn grouped(id: &str, items: Vec<DropItem>) -> Vec<Line> {
    let mut out = Vec::with_capacity(items.len());
    let mut under: Option<SharedString> = None;
    for (i, item) in items.into_iter().enumerate() {
        if let Some(g) = item.group.clone().filter(|_| item.group != under) {
            out.push(Line::Heading(g, Some(format!("{id}-group-{i}"))));
        }
        under.clone_from(&item.group);
        let DropItem { label, chosen, enabled, group, pick } = item;
        let item = MenuItem::new(format!("{id}-{i}"), label, pick).ticked(chosen).enabled(enabled).indent(usize::from(group.is_some()));
        out.push(Line::Item(item));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, Modifiers, Render, TestAppContext, Window, point};

    /// The keyboard stays on its action while lines come before it, and goes to
    /// the first line once its own is gone.
    #[gpui::test]
    fn the_keyboard_stays_on_its_action_as_lines_come_and_go(cx: &mut TestAppContext) {
        struct Changing {
            ids: Vec<&'static str>,
            picked: Rc<Cell<Option<&'static str>>>,
            scroll: ScrollHandle,
            entry: FocusHandle,
        }

        impl Render for Changing {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let item = |id: &&'static str| {
                    let (id, picked) = (*id, self.picked.clone());
                    Line::Item(MenuItem::new(id, id, Rc::new(move |_, _| picked.set(Some(id)))).keyboard())
                };
                let lines = self.ids.iter().map(item).collect();
                menu_with_scroll("changing", &Palette::light(), u(180.), lines, Some((&self.scroll, &self.entry)))
            }
        }

        let picked = Rc::new(Cell::new(None));
        let (view, cx) = cx.add_window_view(|_, cx| Changing {
            ids: vec!["copy", "rename"],
            picked: picked.clone(),
            scroll: ScrollHandle::new(),
            entry: cx.focus_handle().tab_stop(true),
        });
        let entry = view.read_with(cx, |v, _| v.entry.clone());
        cx.update(|window, cx| window.focus(&entry, cx));
        cx.run_until_parked();
        for (ids, on) in [
            (vec!["copy", "rename"], "copy"),
            (vec!["folder", "copy", "rename"], "copy"),
            (vec!["copy", "rename"], "copy"),
            (vec!["folder", "rename"], "folder"),
            (vec!["rename"], "rename"),
        ] {
            view.update(cx, |v, cx| {
                v.ids = ids.clone();
                cx.notify();
            });
            cx.run_until_parked();
            let keystroke = gpui::Keystroke::parse("enter").unwrap();
            cx.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: false, prefer_character_input: false });
            cx.simulate_event(gpui::KeyUpEvent { keystroke });
            assert_eq!(picked.take(), Some(on), "of {ids:?}");
        }
    }

    #[gpui::test]
    fn a_long_menu_scrolls_to_its_last_action_with_the_aqua_track(cx: &mut TestAppContext) {
        struct LongMenu(Rc<Cell<Option<usize>>>);

        impl Render for LongMenu {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let lines = (0..16)
                    .map(|i| {
                        let chosen = self.0.clone();
                        Line::Item(MenuItem::new(format!("option-{i}"), format!("Option {i}"), Rc::new(move |_, _| chosen.set(Some(i)))))
                    })
                    .collect();
                menu("long-menu", &Palette::light(), u(180.), lines).w(u(180.)).max_h(u(100.))
            }
        }

        let chosen = Rc::new(Cell::new(None));
        let (_, cx) = cx.add_window_view(|_, _| LongMenu(chosen.clone()));
        cx.run_until_parked();
        // A list that overflows makes room for the bar on its next frame.
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        cx.simulate_click(point(u(173.), u(96.)), Modifiers::none());
        assert_eq!(chosen.get(), None, "the gutter never picks a row");
        cx.simulate_click(point(u(20.), u(100. - 4. - H / 2.)), Modifiers::none());
        assert_eq!(chosen.get(), Some(15));
    }
}

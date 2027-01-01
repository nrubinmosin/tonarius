//! The first request that waits for the person (requests.rs), as a small card
//! in the board's bottom right corner.
//!
//! It says whose the request is, the chat and its board first (whose.rs), then
//! what is asked and by whom, and how long there is, and leads to the dialog; it
//! gives no yes. What an agent or a guest wrote stands in a box or
//! a well, on one line, spelled out and cut (`approval::chip`,
//! `kit::text::show`), and Tonarius's words stand in neither. Of several requests
//! it shows the first (requests.rs) and counts the rest, so that no number of
//! them takes more of the window than one. One keeps its place for `STAYS` at
//! least, so that no number of them keeps it from taking clicks either.
//!
//! It comes over a window in use, so it takes nothing that was not meant for
//! it. It never takes the keyboard. For `ARM` after it has come, moved, been
//! uncovered or changed to another request it is not there for the mouse: a
//! click goes to what is under it (`Shown::armed`). It stays on the request it
//! shows while the keyboard is on it, or a pointer that was moved there, and
//! moves by a rule of its own (`Corner::settle`).

use super::{
    DialogLayer,
    approval::{ARM, chip, clock},
    requests::{Others, others},
    whose::Whose,
};
use crate::{
    board::Board,
    kit::{self as ui, Button, OnClick, Tipped, Tone, text::show_to},
    models::Models,
    panels::PanelLayer,
    scale::u,
    selector::Selector,
    state::Place,
    term::prompt::Prompt,
    theme::Palette,
    waits::Asked,
};
use gpui::prelude::FluentBuilder;
use gpui::{
    App, Bounds, Context, Div, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, MouseMoveEvent, ParentElement, Pixels,
    Point, Render, Styled, Task, Window, canvas, div,
};
use std::{
    cell::Cell,
    ops::Range,
    rc::Rc,
    time::{Duration, Instant},
};

/// Its width at 100%.
const WIDTH: f32 = 360.;
/// The most it is tall, by which it is kept off a prompt.
pub(super) const TALLEST: f32 = 142.;
/// The second row of what it says of the others, where one lapses sooner.
const SOONER: f32 = 17.;
/// From the board's edges.
const GAP: f32 = 12.;
/// The most of what is asked that is drawn, in characters.
pub(super) const ASKS: usize = 160;
/// How long a request keeps its place on the card, whatever comes before it, and
/// the card its own once it moved.
pub(super) const STAYS: Duration = Duration::from_secs(2);
/// How long the pointer counts as on the card after it was last moved there.
const POINTS: Duration = Duration::from_secs(5);
/// Between two looks at what is under it. It moves on what two in a row saw: a
/// CLI that draws its screen anew has no prompt for a moment.
const LOOKS: Duration = Duration::from_millis(250);
/// How long nobody has typed before it moves.
const STILL: Duration = Duration::from_secs(1);

/// The key that brings the card's dialog up (keys.rs), for its tip.
const KEY: &str = "Ctrl+Shift+L";

/// A piece of a line.
pub(super) enum Part {
    Tonarius(String),
    /// A name somebody else chose.
    Theirs(String),
    /// A tool's, which a long name beside it leaves its room.
    Tool(String),
}

/// What is asked.
pub(super) enum Asks {
    Tonarius(String),
    /// Text of an agent's or a guest's, `cut`.
    Theirs(String),
}

pub(super) struct Request {
    pub title: &'static str,
    /// Its chat, but for Docker's.
    pub whose: Option<Whose>,
    /// Who asks, and for what: a line each.
    pub says: Vec<Vec<Part>>,
    pub asks: Asks,
    pub left: Duration,
}

/// The rows of a prompt that the card could be over.
struct Rows {
    at: Range<Pixels>,
    /// The person types there.
    typed: bool,
}

/// How far its lower edge stands above that of the `board`, an extent of the
/// window: None, in the corner, unless it would be over one of the `prompts`
/// there; then over that one, and over any it would meet in turn. Where the
/// board has no room clear of them all, over the lowest, or wherever it is off
/// the one that is typed in.
fn stand(board: Range<Pixels>, tall: Pixels, prompts: &[Rows]) -> Option<Pixels> {
    let foot = |at: Option<Pixels>| board.end - at.unwrap_or(u(GAP));
    let meets = |at: Option<Pixels>, rows: &Rows| rows.at.start < foot(at) && rows.at.end > foot(at) - tall;
    let mut at = None;
    let mut tried = Vec::new();
    loop {
        let Some(highest) = prompts.iter().filter(|rows| meets(at, rows)).map(|rows| rows.at.start).reduce(Pixels::min) else {
            return at;
        };
        tried.push(at);
        let over = board.end - highest + u(GAP / 2.);
        if foot(Some(over)) - tall < board.start {
            break;
        }
        at = Some(over);
    }
    // The corner comes last: there it is over a prompt by all of its height.
    tried.rotate_left(1);
    let clear = tried.iter().find(|at| !prompts.iter().any(|rows| rows.typed && meets(**at, rows)));
    *clear.unwrap_or(&tried[0])
}

/// What the panes looked like as the card was placed: another board, another
/// size of the window, and it may go back down.
#[derive(PartialEq)]
struct Layout {
    board: Bounds<Pixels>,
    panes: Vec<(Place, Bounds<Pixels>)>,
}

/// A chat's terminal on the board, and its prompt where one is found.
type Pane = (Place, Bounds<Pixels>, Option<Prompt>);

/// The card as it is up.
struct Shown {
    first: Asked,
    /// The others that wait, but for those put aside.
    more: Vec<Asked>,
    /// When `first` took its place.
    since: Instant,
    /// A panel or a dialog is over it.
    covered: bool,
    /// It takes clicks.
    armed: bool,
    /// Counts what `arm` began: a press begun before is no click after.
    turn: usize,
    arming: Task<()>,
    /// `stand`, as it is placed and as the last look found it.
    at: Option<Pixels>,
    found: Option<Pixels>,
    /// When it last moved by itself.
    moved: Option<Instant>,
    layout: Layout,
    /// It may go back down once it can.
    falls: bool,
    _looks: Task<()>,
}

/// The board's corner, where the card is, over the board and under a panel or
/// a dialog (root.rs).
pub(crate) struct Corner {
    models: Models,
    dialogs: Entity<DialogLayer>,
    panels: Entity<PanelLayer>,
    board: Entity<Board>,
    shown: Option<Shown>,
    look: FocusHandle,
    later: FocusHandle,
    /// When a key was last pressed.
    typed: Option<Instant>,
    /// Where the pointer was as the card was last armed or the pointer moved on
    /// it, and when it was last moved there since.
    pointer: Point<Pixels>,
    moved: Option<Instant>,
    /// Where the board and the card were last laid out.
    room: Rc<Cell<Bounds<Pixels>>>,
    card: Rc<Cell<Bounds<Pixels>>>,
}

impl Corner {
    pub fn new(
        models: Models,
        dialogs: Entity<DialogLayer>,
        panels: Entity<PanelLayer>,
        board: Entity<Board>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Corner {
        cx.observe_in(&dialogs, window, |this, _, window, cx| this.follow(window, cx)).detach();
        cx.observe_in(&panels, window, |this, _, window, cx| this.follow(window, cx)).detach();
        let (this, own) = (cx.weak_entity(), window.window_handle());
        cx.intercept_keystrokes(move |_, window, cx| {
            if window.window_handle() == own {
                let now = cx.background_executor().now();
                let _ = this.update(cx, |this, _| this.typed = Some(now));
            }
        })
        .detach();
        let stop = |cx: &mut Context<Self>| cx.focus_handle().tab_index(0);
        let (look, later) = (stop(cx), stop(cx));
        Corner {
            models,
            dialogs,
            panels,
            board,
            shown: None,
            look,
            later,
            typed: None,
            pointer: Point::default(),
            moved: None,
            room: Rc::default(),
            card: Rc::default(),
        }
    }

    /// The keyboard's way to the card's dialog, wherever it is; with no card, to
    /// that of the first to lapse of those put aside.
    pub(crate) fn look_at(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.shown.as_ref().map(|s| s.first.clone());
        self.dialogs.update(cx, |l, cx| l.look_at(first.as_ref(), window, cx));
    }

    /// The request it shows, and how many wait behind that.
    #[cfg(test)]
    pub(super) fn shows(&self) -> Option<(Asked, usize)> {
        self.shown.as_ref().map(|s| (s.first.clone(), s.more.len()))
    }

    /// The keyboard is on its "Look at it", or on its "Later".
    #[cfg(test)]
    pub(super) fn keyboard(&self, window: &Window) -> (bool, bool) {
        (self.look.is_focused(window), self.later.is_focused(window))
    }

    /// The person has the pointer on the card: it was moved there since the card
    /// came, and lately. One at rest where a card came up means nothing by it.
    /// The window keeps the last place of one that has left it.
    fn pointed(&self, window: &Window, cx: &Context<Self>) -> bool {
        let lately = self.moved.is_some_and(|at| cx.background_executor().now().saturating_duration_since(at) < POINTS);
        lately && ui::tips_on(window) && self.card.get().contains(&window.mouse_position())
    }

    /// The system also tells of a pointer that has not moved.
    fn pointer_on(&mut self, at: Point<Pixels>, cx: &Context<Self>) {
        if std::mem::replace(&mut self.pointer, at) != at {
            self.moved = Some(cx.background_executor().now());
        }
    }

    /// Goes by what waits now, and by what is up over the board.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting: Vec<_> = self.dialogs.read(cx).carded().into_iter().map(|w| w.asked).collect();
        let covered = self.panels.read(cx).shown().is_some() || self.dialogs.read(cx).shown().is_some();
        let now = cx.background_executor().now();
        let new = self.shown.as_ref().is_some_and(|s| now.saturating_duration_since(s.since) < STAYS);
        let held = new || self.pointed(window, cx) || self.look.is_focused(window) || self.later.is_focused(window);
        let stays = self.shown.as_ref().map(|s| &s.first).filter(|first| held && waiting.contains(first));
        let Some(first) = stays.or(waiting.first()).cloned() else {
            if self.shown.take().is_some() {
                self.card.take();
                cx.notify();
            }
            return;
        };
        let more: Vec<_> = waiting.into_iter().filter(|asked| *asked != first).collect();
        match &mut self.shown {
            Some(shown) => {
                if (&shown.first, &shown.more, shown.covered) == (&first, &more, covered) {
                    return;
                }
                let (other, uncovered) = (shown.first != first, shown.covered && !covered);
                (shown.first, shown.more, shown.covered) = (first, more, covered);
                shown.falls |= other;
                if other {
                    shown.since = now;
                }
                if other || uncovered {
                    self.arm(window.mouse_position(), cx);
                }
            }
            None => {
                let (layout, at) = self.stand(self.tall(&first, cx), &self.board.read(cx).prompts(window, cx));
                let looks = cx.spawn_in(window, async move |this, cx| {
                    loop {
                        cx.background_executor().timer(LOOKS).await;
                        let looked = this.update_in(cx, |this, window, cx| {
                            this.follow(window, cx);
                            this.settle(window, cx);
                        });
                        if looked.is_err() {
                            break;
                        }
                    }
                });
                let arming = Task::ready(());
                self.shown = Some(Shown {
                    first,
                    more,
                    since: now,
                    covered,
                    armed: false,
                    turn: 0,
                    arming,
                    at,
                    found: at,
                    moved: None,
                    layout,
                    falls: false,
                    _looks: looks,
                });
                self.arm(window.mouse_position(), cx);
            }
        }
        cx.notify();
    }

    /// It takes no click for `ARM` from now, and the `pointer` is not on it until
    /// it is moved.
    fn arm(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.shown else { return };
        (self.pointer, self.moved) = (pointer, None);
        (shown.armed, shown.turn) = (false, shown.turn + 1);
        shown.arming = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ARM).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(shown) = &mut this.shown {
                    shown.armed = true;
                    cx.notify();
                }
            });
        });
        cx.notify();
    }

    /// Whether it takes a click on what was drawn in that `turn`.
    fn takes(&self, turn: usize) -> bool {
        self.shown.as_ref().is_some_and(|s| s.armed && s.turn == turn)
    }

    /// Its edges from left to right.
    fn across(&self) -> Range<Pixels> {
        let room = self.room.get();
        let right = room.right() - u(GAP);
        (right - u(WIDTH)).max(room.left() + u(GAP))..right
    }

    /// What it says of the others than `first`.
    fn others(&self, first: &Asked, cx: &App) -> Option<Others> {
        let waiting = self.dialogs.read(cx).carded();
        others(waiting.iter().find(|w| w.asked == *first)?, &waiting)
    }

    /// The most it is tall with `first` on it.
    fn tall(&self, first: &Asked, cx: &App) -> Pixels {
        let sooner = self.others(first, cx).is_some_and(|others| others.sooner);
        u(TALLEST + if sooner { SOONER } else { 0. })
    }

    /// Where it would be placed now, by the `prompts` of the panes.
    fn stand(&self, tall: Pixels, panes: &[Pane]) -> (Layout, Option<Pixels>) {
        let (room, across) = (self.room.get(), self.across());
        let under = panes.iter().filter(|(_, grid, _)| grid.right() > across.start && grid.left() < across.end);
        let rows = under.filter_map(|(_, _, p)| p.as_ref().map(|p| Rows { at: p.rows.clone(), typed: p.typed.is_some() }));
        let at = stand(room.top()..room.bottom(), tall, &rows.collect::<Vec<_>>());
        (Layout { board: room, panes: panes.iter().map(|(place, grid, _)| (place.clone(), *grid)).collect() }, at)
    }

    /// The rule it moves by. It is placed as it comes. After that it goes up
    /// where it is over a prompt, and back down only once another request took
    /// its place or the panes changed, so that no output moves it to and fro.
    /// It does neither under the pointer, nor before nobody has typed for
    /// `STILL`, but where it is over the very line typed in: there it goes at
    /// once. Nothing moves it again for `STAYS` after it moved: a program can have
    /// its caret now here, now there, and the card would never take a click.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panes = self.board.read(cx).prompts(window, cx);
        let Some(tall) = self.shown.as_ref().map(|s| self.tall(&s.first, cx)) else { return };
        let ((layout, at), across) = (self.stand(tall, &panes), self.across());
        let now = cx.background_executor().now();
        let recent = self.typed.is_some_and(|typed| now.saturating_duration_since(typed) < STILL);
        let busy = recent || self.pointed(window, cx) || panes.iter().any(|(_, _, p)| p.as_ref().is_some_and(|p| p.composing));
        let foot = self.room.get().bottom();
        let Some(shown) = &mut self.shown else { return };
        if shown.layout != layout {
            (shown.layout, shown.falls) = (layout, true);
        }
        if std::mem::replace(&mut shown.found, at) != at {
            return;
        }
        if shown.at == at {
            shown.falls = false;
            return;
        }
        if shown.moved.is_some_and(|moved| now.saturating_duration_since(moved) < STAYS) {
            return;
        }
        let card = foot - shown.at.unwrap_or(u(GAP));
        let card = card - tall..card;
        let in_the_way = panes.iter().any(|(_, grid, p)| {
            let beside = grid.right() <= across.start || grid.left() >= across.end;
            let typed = p.as_ref().and_then(|p| p.typed.as_ref());
            !beside && typed.is_some_and(|line| line.start < card.end && line.end > card.start)
        });
        if in_the_way || !busy && (at > shown.at || shown.falls) {
            (shown.at, shown.falls, shown.moved) = (at, false, Some(now));
            self.arm(window.mouse_position(), cx);
        }
    }
}

impl Render for Corner {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = self.room.clone();
        let place = div().absolute().inset_0();
        let place = place.child(canvas(move |bounds, _, _| room.set(bounds), |_, _, _, _| {}).absolute().inset_0());
        let Some(shown) = &self.shown else { return place };
        let Some(request) = self.dialogs.read(cx).request(&shown.first, cx) else { return place };
        let p = self.models.shell.read(cx).palette();
        // What the buttons do is about the request they were drawn with.
        let (others, tall) = (self.others(&shown.first, cx), self.tall(&shown.first, cx));
        let first = shown.first.clone();
        let with: Vec<_> = std::iter::once(&first).chain(shown.more.iter().filter(|more| first.goes_with(more))).cloned().collect();
        let act = |act: Rc<dyn Fn(&mut DialogLayer, &mut Window, &mut Context<DialogLayer>)>| -> OnClick {
            let (this, dialogs, turn) = (cx.weak_entity(), self.dialogs.clone(), shown.turn);
            Rc::new(move |window, cx| {
                if this.upgrade().is_some_and(|this| this.read(cx).takes(turn)) {
                    dialogs.update(cx, |l, cx| act(l, window, cx));
                }
            })
        };
        let look = act(Rc::new(move |l, window, cx| l.look_at(Some(&first), window, cx)));
        let later = act(Rc::new(move |l, _, cx| l.put_aside(&with, cx)));
        let focused = [&self.look, &self.later].into_iter().any(|stop| stop.is_focused(window));
        let button = |button: Button, act: OnClick, stop: &FocusHandle| {
            let button = if shown.armed { button.on_click_rc(act) } else { button };
            // One that can have the keyboard takes it at a press of the mouse.
            let stops = shown.armed || focused;
            button.render(&p).when(stops, |b| b.track_focus(&stop.clone().tab_stop(!shown.covered)))
        };
        let look = button(Button::new("request-card-look", "Look at it").gel(), look, &self.look);
        let look = look.tip(ui::tips_on(window), &p, vec![format!("{KEY} from anywhere in Tonarius").into()]);
        let later = button(Button::new("request-card-later", "Later").flat(), later, &self.later);
        // What moves its corner is the board's edge, by a line under the board or
        // another size of the window, or `settle`.
        let (at, this) = (self.card.clone(), cx.weak_entity());
        let note = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let was = at.replace(bounds);
            if was != Bounds::default() && was.bottom_right() != bounds.bottom_right() {
                let (this, pointer) = (this.clone(), window.mouse_position());
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| this.arm(pointer, cx));
                });
            }
        };
        let noted = canvas(note, |_, _, _, _| {}).absolute().inset_0();
        let card = card(&p, &request, others.map(|others| others.says), later, look).child(noted);
        let card = div()
            .id(("request-card", shown.turn))
            .on_key_down(ui::tab_controls)
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.pointer_on(e.position, cx)))
            .when(shown.armed, |d| {
                // The keyboard stays where it is, and the wheel is the board's.
                d.block_mouse_except_scroll().capture_any_mouse_down(|_, window, _| window.prevent_default())
            })
            .max_w_full()
            .child(card);
        let room = self.room.get().size;
        let highest = (room.height - tall).max(u(GAP));
        let at = shown.at.map_or(u(GAP), |at| at.min(highest));
        place.child(div().absolute().right(u(GAP)).bottom(at).max_w_full().pl(u(GAP)).child(card))
    }
}

/// The card of `first`, and what is said of those behind it.
fn card(p: &Palette, first: &Request, others: Option<String>, later: impl IntoElement, look: impl IntoElement) -> Div {
    let line = |parts: &Vec<Part>| {
        div().flex().min_w_0().items_center().gap(u(6.)).children(parts.iter().map(|part| match part {
            Part::Tonarius(words) => div().flex_none().child(words.clone()),
            Part::Theirs(name) => chip(p, name),
            Part::Tool(name) => div().flex_none().max_w(u(120.)).child(chip(p, name).max_w_full()),
        }))
    };
    let asks = match &first.asks {
        Asks::Tonarius(words) => div().min_w_0().truncate().text_color(p.text_dim).child(words.clone()),
        Asks::Theirs(text) => ui::well(p, div().min_w_0().truncate().text_color(p.text).child(text.clone())),
    };
    let title = div().min_w_0().truncate().font_weight(FontWeight::BOLD).child(first.title);
    let left = format!("Denied in {}", clock(first.left));
    div()
        .selector(|| "request-card".into())
        .relative()
        .flex()
        .flex_col()
        .w(u(WIDTH))
        .max_w_full()
        .gap(u(5.))
        .p(u(10.))
        .rounded(u(ui::R_CARD))
        .bg(p.board)
        .text_color(p.text)
        .shadow(ui::paint::menu_shadow(p))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(8.))
                .child(div().flex_1().min_w_0().child(ui::marked(p, Tone::Attention, title)))
                .child(ui::capsule(p, Some(p.attention), left)),
        )
        // Nearer to who asks than the rest is, within `TALLEST`.
        .children(first.whose.as_ref().map(|whose| whose.on_card(p).mb(u(-2.))))
        .children(first.says.iter().map(|says| line(says).selector(|| "card-says".into())))
        .child(asks)
        .child(
            div()
                .flex()
                // The buttons stay where they are beside a second row.
                .items_end()
                .gap(u(8.))
                .pt(u(1.))
                .child(div().flex_1().min_w_0().text_color(p.text_dim).children(others))
                .child(later)
                .child(look),
        )
}

/// What somebody else wrote, on one line. The text can be long, and the card is
/// drawn over and over: no more of it is read than is shown.
pub(super) fn cut(text: &str) -> String {
    let end = text.char_indices().nth(ASKS).map_or(text.len(), |(at, _)| at);
    let line = show_to(text, end);
    match line.char_indices().nth(ASKS) {
        Some((at, _)) => format!("{}\u{2026}", &line[..at]),
        None if end < text.len() => format!("{line}\u{2026}"),
        None => line,
    }
}

/// As much of a name as is ever read of it here.
pub(super) fn start(name: &str) -> String {
    name.chars().take(ASKS + 1).collect()
}

/// It has nothing to show, as far as that is read.
pub(super) fn blank(text: &str) -> bool {
    let mut chars = text.chars();
    chars.by_ref().take(ASKS).all(char::is_whitespace) && chars.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::px;

    #[test]
    fn it_stands_in_the_corner_unless_a_prompt_is_there() {
        let at = |prompts: &[(f32, f32, bool)]| {
            let rows = |(top, end, typed): &(f32, f32, bool)| Rows { at: px(*top)..px(*end), typed: *typed };
            stand(px(32.)..px(592.), u(TALLEST), &prompts.iter().map(rows).collect::<Vec<_>>())
        };
        let over = |top: f32| Some(px(592. - top + GAP / 2.));
        assert_eq!(at(&[]), None);
        // A new chat's, near the top of its pane.
        assert_eq!(at(&[(80., 140., true)]), None);
        // At the foot of the pane, and the higher of two.
        assert_eq!(at(&[(520., 584., false)]), over(520.));
        assert_eq!(at(&[(520., 584., false), (480., 584., true)]), over(480.));
        // Over one, it would meet another: over both.
        assert_eq!(at(&[(520., 584., true), (300., 390., false)]), over(300.));
        // No room over the upper one: over the lower alone, unless the upper is
        // the one typed in.
        assert_eq!(at(&[(400., 584., false), (120., 390., false)]), over(400.));
        assert_eq!(at(&[(400., 584., false), (120., 390., true)]), None);
        // One that leaves no room over it.
        assert_eq!(at(&[(150., 584., true)]), None);
    }

    #[test]
    fn what_is_asked_is_one_line_and_cut() {
        assert_eq!(cut("ls\nDenied in 9:59"), "ls\\u{a}Denied in 9:59");
        let long = cut(&"x".repeat(ASKS * 2));
        assert_eq!((long.chars().count(), long.ends_with('\u{2026}')), (ASKS + 1, true));
        assert_eq!(cut(&"x".repeat(ASKS)), "x".repeat(ASKS));
        // What is not shown is not read either, whatever its length.
        assert_eq!(cut(&format!("a{}b", " ".repeat(ASKS * 2))), format!("a[{} spaces]\u{2026}", ASKS - 1));
        assert!(blank(" \n ") && blank("") && !blank(" ls") && !blank(&" ".repeat(ASKS + 1)));
        assert_eq!(start(&"n".repeat(ASKS * 9)).len(), ASKS + 1);
    }
}

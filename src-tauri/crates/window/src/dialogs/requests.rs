//! The requests that wait for the person: a core's (approval.rs), the Docker
//! proxy's (held.rs) and a chat's for one file (file.rs). None opens its dialog by itself. The first of them
//! shows as a card in the window's corner (card.rs), a dialog or a panel that is
//! up has a line over it that says so, and the status bar's list has them all
//! (waits.rs). Each of these leads to the dialog (`look_at`), where alone the
//! answer is given.
//!
//! This PC's come first, the Docker proxy's among them, then those of the cores
//! in environments, which say themselves how long theirs have; of each the first
//! to lapse.
//!
//! One put aside has no card and no line: it waits in the list, and its time
//! runs on there.

use super::{
    Dialog, DialogLayer, Layer,
    approval::{ARM, clock},
    card::{Request, STAYS},
};
use crate::{
    kit::{self as ui, Button, OnClick, Tone},
    reading,
    scale::u,
    selector::Selector,
    theme::Palette,
    waits::{self, Asked, Source},
};
use gpui::prelude::FluentBuilder;
use gpui::{App, Bounds, Context, Div, InteractiveElement, ParentElement, Pixels, Styled, Task, WeakEntity, Window, canvas, div};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

/// One whose dialog is not up.
pub(super) struct Waiting {
    pub asked: Asked,
    /// When it lapses.
    pub until: Instant,
    pub aside: bool,
}

impl Waiting {
    fn order(&self) -> (bool, Instant) {
        (self.asked.of_guest(), self.until)
    }
}

/// Those that wait behind the one that is shown.
pub(super) struct Others {
    pub says: String,
    /// One of them lapses before it, which is said.
    pub sooner: bool,
}

/// The others of `waiting` than `first`, which need not be the one that lapses
/// first of all.
pub(super) fn others(first: &Waiting, waiting: &[Waiting]) -> Option<Others> {
    let more = waiting.iter().filter(|w| w.asked != first.asked);
    let count = more.clone().count();
    let sooner = more.map(|w| w.until).min().filter(|until| *until < first.until);
    let mut says = match count {
        0 => return None,
        1 => "1 more waits".to_owned(),
        _ => format!("{count} more wait"),
    };
    if let Some(until) = sooner {
        let first = if count > 1 { "the first " } else { "" };
        says.push_str(&format!(", {first}denied in {}", left(until)));
    }
    Some(Others { says, sooner: sooner.is_some() })
}

fn left(until: Instant) -> String {
    clock(until.saturating_duration_since(reading::now()))
}

/// The line of what waits, as a panel or a dialog has it over it. For `ARM`
/// after it came, was uncovered or names another request its button is not there
/// for the mouse: a click then is meant for what was there. It keeps to a
/// request for `STAYS`, as the card does.
#[derive(Default)]
pub(crate) struct Line {
    /// The request its button leads to, and since when.
    names: RefCell<Option<(Asked, Instant)>>,
    /// Counts the requests it named: a press begun at one is no click at the next.
    turn: Cell<usize>,
    armed: Cell<bool>,
    arming: RefCell<Option<Task<()>>>,
    /// Where it was last drawn.
    at: Cell<Bounds<Pixels>>,
}

impl Line {
    pub(crate) fn gone(&self) {
        self.disarm();
        self.names.take();
        self.at.take();
    }

    fn disarm(&self) {
        self.armed.set(false);
        self.arming.take();
        self.turn.set(self.turn.get() + 1);
    }

    /// Which of `waiting` it names, the first unless it has just named another.
    fn name<'a>(&self, waiting: &'a [Waiting], now: Instant) -> Option<&'a Waiting> {
        let mut names = self.names.borrow_mut();
        let new = names.as_ref().filter(|(_, since)| now.saturating_duration_since(*since) < STAYS);
        let first = new.and_then(|(asked, _)| waiting.iter().find(|w| w.asked == *asked)).or(waiting.first())?;
        if names.as_ref().is_none_or(|(asked, _)| *asked != first.asked) {
            *names = Some((first.asked.clone(), now));
            self.disarm();
        }
        Some(first)
    }

    /// The pointer is on it.
    pub(super) fn pointed(&self, window: &Window) -> bool {
        self.at.get().contains(&window.mouse_position())
    }
}

/// Brings up the dialog of the request `asked`; None: of the first that waits.
/// One that is over since brings up nothing.
pub(crate) fn look_at(asked: Option<&Asked>, window: &mut Window, cx: &mut App) {
    if let Some(layer) = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()) {
        layer.update(cx, |l, cx| l.look_at(asked, window, cx));
    }
}

/// Whether the person took notice of the Docker request `id`: its dialog is up,
/// or they put it aside. A card alone may have come while nobody looked.
pub(crate) fn held_seen(id: &str, cx: &App) -> bool {
    cx.try_global::<Layer>().and_then(|l| l.0.upgrade()).is_some_and(|l| l.read(cx).held_seen(id, cx))
}

/// The line of what waits, for a panel that is up over the card.
pub(crate) fn waiting_line(line: &Rc<Line>, p: &Palette, cx: &App) -> Option<Div> {
    let layer = cx.try_global::<Layer>()?.0.upgrade()?;
    let banner = layer.read(cx).waiting_banner(line, layer.downgrade(), p, true, cx);
    // Under a dialog it takes no click, and none at once when that has gone.
    if layer.read(cx).open.is_some() {
        line.disarm();
    }
    banner
}

impl DialogLayer {
    /// Those that wait, in their order.
    pub(super) fn waiting(&self) -> Vec<Waiting> {
        let asks = self.approvals.iter().filter(|p| p.current()).map(|p| p.waiting());
        let files = self.files.iter().filter(|p| p.current()).map(|p| p.waiting());
        let mut all: Vec<_> = asks.chain(files).chain(self.held.iter().filter(|p| p.current()).map(|p| p.waiting())).collect();
        all.sort_by_key(Waiting::order);
        all
    }

    /// What the card says of it.
    pub(super) fn request(&self, asked: &Asked, cx: &App) -> Option<Request> {
        let ask = self.approvals.iter().find(|p| p.waiting().asked == *asked).map(|p| p.request(cx));
        let ask = ask.or_else(|| self.files.iter().find(|p| p.waiting().asked == *asked).map(|p| p.request(cx)));
        ask.or_else(|| self.held.iter().find(|p| p.waiting().asked == *asked).map(|p| p.request()))
    }

    /// What the line says of one, and in short.
    fn words(&self, asked: &Asked) -> (&'static str, &'static str) {
        let ask = self.approvals.iter().find(|p| p.waiting().asked == *asked).map(|p| p.words());
        let ask = ask.or_else(|| self.files.iter().find(|p| p.waiting().asked == *asked).map(|p| p.words()));
        ask.unwrap_or(("A Docker request waits for your answer", "Docker request"))
    }

    /// Those the card is about: all that wait but for those put aside.
    pub(super) fn carded(&self) -> Vec<Waiting> {
        self.waiting().into_iter().filter(|w| !w.aside).collect()
    }

    /// The person takes one up: its dialog comes over what is up, which is
    /// back after it, unless that is a request itself.
    pub(crate) fn look_at(&mut self, asked: Option<&Asked>, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.as_ref().is_some_and(|open| !open.may_wait(cx)) {
            return;
        }
        let Some(asked) = asked.cloned().or_else(|| self.waiting().into_iter().next().map(|w| w.asked)) else { return };
        let Some(dialog) = self.approval_of(&asked, cx).or_else(|| self.held_of(&asked, cx)).or_else(|| self.file_of(&asked, cx)) else {
            return;
        };
        match self.open.take() {
            // What became of the one before, read by now, or a copy under way, whose
            // end is then notified: it does not come back.
            Some(Dialog::Held(_) | Dialog::File(_)) => self.put_up(dialog, None, window, cx),
            Some(open) => {
                let under = (open, self.deleting.take());
                self.lay_under(Some(under));
                self.put_up(dialog, None, window, cx);
            }
            None => self.show(dialog, window, cx),
        }
        waits::look_soon(cx);
    }

    /// The person wants none of `these` before them now. It answers nothing.
    pub(super) fn put_aside(&mut self, these: &[Asked], cx: &mut Context<Self>) {
        self.approvals.iter_mut().filter(|p| these.contains(&p.waiting().asked)).for_each(|p| p.aside = true);
        self.held.iter_mut().filter(|p| these.contains(&p.waiting().asked)).for_each(|p| p.aside = true);
        self.files.iter_mut().filter(|p| these.contains(&p.waiting().asked)).for_each(|p| p.aside = true);
        waits::look_soon(cx);
        cx.notify();
    }

    /// What waits.rs is told: again whenever one comes, is answered or is over.
    pub(super) fn tell_waits(&self, cx: &mut Context<Self>) {
        let held = self.held_waits(cx);
        waits::put(Source::Held, held, cx);
        let mut asks = self.approval_waits(cx);
        asks.extend(self.file_waits(cx));
        waits::put(Source::Asks, asks, cx);
    }

    /// Over a dialog or a panel, on one row whatever their number: what waits,
    /// how long the first still does, and, where what is up `may_wait`, the
    /// button that brings that up; of the others, how long the first of them has
    /// where that is less. Over a request of a core's or a chat's it is about
    /// Docker's alone: the next of theirs has its card after the answer.
    pub(super) fn waiting_banner(&self, line: &Rc<Line>, me: WeakEntity<Self>, p: &Palette, may_wait: bool, cx: &App) -> Option<Div> {
        let answering = match &self.open {
            Some(Dialog::HelperApproval(_)) => true,
            Some(Dialog::File(v)) => !v.read(cx).answered(),
            _ => false,
        };
        let mut waiting = self.waiting();
        waiting.retain(|w| !w.aside && (!answering || matches!(w.asked, Asked::Docker(_))));
        let Some(first) = line.name(&waiting, cx.background_executor().now()) else {
            line.gone();
            return None;
        };
        if !may_wait {
            line.disarm();
        } else if line.arming.borrow().is_none() {
            let (armed, layer) = (Rc::downgrade(line), me.clone());
            *line.arming.borrow_mut() = Some(cx.spawn(async move |cx| {
                cx.background_executor().timer(ARM).await;
                if let Some(line) = armed.upgrade() {
                    line.armed.set(true);
                    let _ = layer.update(cx, |_, cx| cx.notify());
                }
            }));
        }
        let kind = match first.asked {
            Asked::Docker(_) => "held",
            Asked::Core { .. } => "approval",
            Asked::File { .. } => "file",
        };
        let left = left(first.until);
        let mut says = match others(first, &waiting) {
            None => format!("{}. Denied in {left} without an answer.", self.words(&first.asked).0),
            // On one row in a small window.
            Some(others) if others.sooner => format!("{}, denied in {left}. {}", self.words(&first.asked).1, others.says),
            Some(_) => format!("{} requests need your answer. The first is denied in {left} without one.", waiting.len()),
        };
        if !may_wait {
            if !says.ends_with('.') {
                says.push('.');
            }
            says.push_str(if waiting.len() == 1 {
                " It waits until you have answered this one."
            } else {
                " They wait until you have answered this one."
            });
        }
        let (asked, armed) = (first.asked.clone(), line.armed.get());
        let look: OnClick = Rc::new(move |window, cx| {
            let _ = me.update(cx, |l, cx| l.look_at(Some(&asked), window, cx));
        });
        let button = may_wait.then(|| {
            let button = Button::new(format!("{kind}-show"), "Show it");
            if armed { button.on_click_rc(look) } else { button }.render(p)
        });
        let at = line.clone();
        let noted = canvas(move |bounds, _, _| at.at.set(bounds), |_, _, _, _| {}).absolute().inset_0();
        let words = div().selector(move || format!("{kind}-behind")).min_w_0().when(may_wait, |d| d.truncate()).child(says);
        let row = div().id(("waiting-line", line.turn.get())).flex().items_center().gap(u(10.)).child(words).children(button);
        Some(ui::alert_content(p, Tone::Attention, row).flex_none().max_w_full().when(armed, |d| d.occlude()).child(noted))
    }

    /// A request of the demo's comes and waits.
    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(super) fn example(&mut self, what: &str, which: &str, cx: &mut Context<Self>) -> Asked {
        let guest =
            cx.global::<crate::Targets>().0.get(1).filter(|_| which.starts_with("environment")).map(|(_, models)| models.host.clone());
        let scope = crate::host::Attachment::capture(guest.as_ref().unwrap_or(&self.models.host));
        let n = self.approvals.len() + self.held.len() + self.files.len();
        let asked = if what == "helper-approval" {
            self.list_gone = (which == "settings-after").then(Instant::now);
            let ask = super::approval::example(which, scope).numbered(n);
            let asked = ask.waiting().asked;
            self.approvals.push_back(ask);
            asked
        } else if what == "file-copy" {
            let ask = super::file::example(which.strip_prefix("environment").unwrap_or(which).trim_start(), scope).numbered(n);
            let asked = ask.waiting().asked;
            self.files.push_back(ask);
            asked
        } else {
            let example = if what == "docker-network-join" { super::held::network_example } else { super::held::example };
            let ask = example(which, scope).numbered(n);
            let asked = ask.waiting().asked;
            self.held.push_back(ask);
            asked
        };
        self.tell_waits(cx);
        cx.notify();
        asked
    }
}

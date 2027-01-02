//! The question pages the person can open: those of one chat, from its header, or
//! every one, from the window's menu. The host keeps them and opens one in the
//! browser (questions/ in tonarius_lib); here they are listed, opened by the
//! person's click, pinned, copied and removed.
//!
//! The rows are read once as the window starts, and again when the host says that
//! they changed. Outside the dialog they give each chat its mark (`mark`): how
//! many pages it has, and how many the person has yet to open.

use super::{Dialog, DialogLayer, Layer};
use crate::host::Host;
use crate::identity::Target;
use crate::kit::{self as ui, Confirm, Line, MenuItem, OnClick, Tipped, Tone};
use crate::models::Models;
use crate::panels::ask;
use crate::question_pages::{
    About, COPY, Changed, LIST, NO_BROWSER, OPEN, One, OpenPage, Opening, PIN, Pin, REMOVE, Remove, Removed, Row, Stands, Unsent,
};
use crate::scale::u;
use crate::selector::Selector;
use crate::state::Place;
use crate::theme::Palette;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Bounds, Context, Div, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, anchored, canvas, deferred, div,
    point, px,
};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// What the window's menu and a chat's call the list.
pub(crate) const ALL: &str = "Question pages";
pub(crate) const OF_A_CHAT: &str = "Question pages…";
/// What a press on a chat's mark does, for its tip.
pub(crate) const BY_CLICK: &str = "Click for the chat's question pages";

/// How many question pages a chat has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Mark {
    pub all: usize,
    /// Those the person has not opened yet.
    pub new: usize,
}

impl Mark {
    /// What the chat's row and header say of those not opened yet, `short` where
    /// there is little room.
    pub(crate) fn tag(self, short: bool) -> Option<String> {
        match (self.new, short) {
            (0, _) => None,
            (1, true) => Some("1 page".into()),
            (n, true) => Some(format!("{n} pages")),
            (1, false) => Some("1 new page".into()),
            (n, false) => Some(format!("{n} new pages")),
        }
    }

    pub(crate) fn tip(self) -> Option<SharedString> {
        match self.new {
            0 => None,
            1 => Some("A question page for you, not opened yet".into()),
            n => Some(format!("{n} question pages for you, not opened yet").into()),
        }
    }
}

struct Marks(HashMap<Place, Mark>);
impl gpui::Global for Marks {}

pub(crate) fn mark(place: &Place, cx: &App) -> Mark {
    cx.try_global::<Marks>().and_then(|marks| marks.0.get(place)).copied().unwrap_or_default()
}

/// The chat a page is of.
fn place_of(page: &About) -> Option<Place> {
    let target = match &page.environment {
        None => Target::ThisPc,
        Some(id) => Target::Docker(id.clone().try_into().ok()?),
    };
    Some(Place::new(&target, &page.chat))
}

/// Every page, as the host last listed them.
pub(crate) struct Shelf {
    host: Arc<dyn Host>,
    /// None until the host has answered once.
    rows: Option<Vec<Row>>,
    /// Why it could not say, the last time it was asked.
    failed: Option<String>,
    asking: bool,
    /// Something changed since it was asked.
    again: bool,
}

struct Shared(Entity<Shelf>);
impl gpui::Global for Shared {}

impl Shelf {
    /// The one shelf of the window, over This PC's `host`.
    pub(super) fn start(host: Arc<dyn Host>, cx: &mut App) {
        let shelf = cx.new(|cx| {
            let mut shelf = Shelf { host, rows: None, failed: None, asking: false, again: false };
            shelf.read(cx);
            shelf
        });
        cx.set_global(Shared(shelf));
    }

    /// Asks for the rows, once at a time.
    fn read(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.asking, true) {
            self.again = true;
            return;
        }
        let asked = ask::<Vec<Row>>(&self.host, LIST, json!({}));
        cx.spawn(async move |this, cx| {
            let rows = asked.await;
            let _ = this.update(cx, |shelf, cx| shelf.came(rows, cx));
        })
        .detach();
    }

    fn came(&mut self, rows: Result<Vec<Row>, String>, cx: &mut Context<Self>) {
        self.asking = false;
        match rows {
            Ok(rows) => {
                note(&rows, cx);
                (self.rows, self.failed) = (Some(rows), None);
            }
            Err(why) => self.failed = Some(why),
        }
        cx.notify();
        if std::mem::take(&mut self.again) {
            self.read(cx);
        }
    }
}

/// Gives each chat its mark. Every list of chats is drawn again where one is
/// another than before, and what counts the chats that wait counts again.
fn note(rows: &[Row], cx: &mut App) {
    let mut marks = HashMap::<Place, Mark>::new();
    for page in rows.iter().filter_map(|row| row.page.as_ref()) {
        let Some(place) = place_of(page) else { continue };
        let mark = marks.entry(place).or_default();
        mark.all += 1;
        mark.new += usize::from(page.new);
    }
    if cx.try_global::<Marks>().map_or(marks.is_empty(), |before| before.0 == marks) {
        return;
    }
    cx.set_global(Marks(marks));
    let targets = cx.try_global::<crate::Targets>().map(|targets| targets.0.clone()).unwrap_or_default();
    for (_, models) in targets {
        models.workspace.update(cx, |_, cx| cx.notify());
    }
}

/// Which of a workspace's queued notices still have an unopened page.
/// None while the shelf's answer is outstanding or needs to be read again.
pub(crate) fn new_pages(ids: &mut HashSet<String>, target: &Target, cx: &mut App) -> Option<Vec<About>> {
    let shelf = cx.try_global::<Shared>()?.0.clone();
    let showing = shelf.read(cx);
    if showing.asking || showing.again {
        return None;
    }
    if showing.failed.is_some() {
        shelf.update(cx, Shelf::read);
        return None;
    }
    let mut still_new = HashSet::new();
    let mut pages = Vec::new();
    for row in showing.rows.as_ref()? {
        if ids.contains(&row.id)
            && let Some(page) = row.page.as_ref()
            && page.new
            && place_of(page).is_some_and(|place| &place.target() == target)
        {
            still_new.insert(row.id.clone());
            pages.push(page.clone());
        }
    }
    *ids = still_new;
    Some(pages)
}

/// `event::QUESTION_PAGES`.
pub(crate) fn changed(payload: Value, cx: &mut App) {
    let what = match serde_json::from_value::<Changed>(payload) {
        Ok(what) => what,
        Err(e) => return log::warn!("{}: {e}", crate::host::event::QUESTION_PAGES),
    };
    if let Changed::New { id, environment, chat, title } = &what {
        tell(id, environment.as_deref(), chat, title, cx);
    }
    // How far a page is shows in the list alone, which reads it as it comes up.
    if (what != Changed::Page || showing(cx))
        && let Some(shelf) = cx.try_global::<Shared>().map(|shared| shared.0.clone())
    {
        shelf.update(cx, Shelf::read);
    }
}

/// The notification of a new page, as the one of a question in a report.
fn tell(id: &str, environment: Option<&str>, chat: &str, title: &str, cx: &mut App) {
    let target = match environment.map(|id| id.to_owned().try_into()) {
        None => Target::ThisPc,
        Some(Ok(id)) => Target::Docker(id),
        Some(Err(_)) => return,
    };
    if let Some(models) = crate::target_models(&target, cx) {
        models.workspace.update(cx, |w, cx| w.tell_page(id, chat, title, cx));
    }
}

/// Whether the list is up, or comes up again after a request over it.
fn showing(cx: &App) -> bool {
    let Some(layer) = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()) else { return false };
    let layer = layer.read(cx);
    layer.open.iter().chain(layer.under.iter().map(|(dialog, _)| dialog)).any(|dialog| matches!(dialog, Dialog::Pages(_)))
}

/// The pages of `chat`, or every one.
pub(crate) fn open(chat: Option<Place>, window: &mut Window, cx: &mut App) {
    let Some(layer) = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()) else { return };
    let Some(shelf) = cx.try_global::<Shared>().map(|shared| shared.0.clone()) else { return };
    shelf.update(cx, Shelf::read);
    layer.update(cx, |l, cx| {
        let (models, layer) = (l.models.clone(), cx.weak_entity());
        let view = cx.new(|cx| View::new(models, layer, shelf, chat, cx));
        l.show(Dialog::Pages(view), window, cx);
    });
}

/// A question over the list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Question {
    /// The page would open in the person's own browser.
    Browser(String),
    /// It has answers that were not sent. What the person is asked about is what
    /// they agree to, whatever the list says by the time they answer.
    Remove { id: String, unsent: Unsent },
}

/// What came of something the person asked for, over the rows.
#[derive(Clone, Debug)]
enum Came {
    NotOpened { id: String, why: String },
    Said(Tone, String),
}

pub(crate) struct View {
    models: Models,
    layer: WeakEntity<DialogLayer>,
    shelf: Entity<Shelf>,
    /// The chat whose pages these are; None: every one.
    of: Option<Place>,
    /// The pages on their way into the browser.
    opening: HashSet<String>,
    /// Pinned, copied or removed at the moment.
    busy: HashSet<String>,
    came: Option<Came>,
    /// What was not done with a page while a question about another was up, in
    /// its row until it is asked for again.
    undone: HashMap<String, &'static str>,
    /// The page whose menu is open.
    menu: Option<String>,
    menu_scroll: ScrollHandle,
    menu_first: FocusHandle,
    menu_focus: FocusHandle,
    /// Where the button of that menu was last laid out.
    menu_at: Rc<Cell<Bounds<Pixels>>>,
    question: Option<Question>,
    question_focus: FocusHandle,
    /// What had the keyboard before the menu or the question took it.
    before: Option<FocusHandle>,
    scroll: ScrollHandle,
    /// The keyboard in a row, by its page.
    spots: RefCell<HashMap<String, FocusHandle>>,
    _shelf: gpui::Subscription,
    _shell: gpui::Subscription,
}

impl View {
    fn new(models: Models, layer: WeakEntity<DialogLayer>, shelf: Entity<Shelf>, of: Option<Place>, cx: &mut Context<Self>) -> View {
        let _shelf = cx.observe(&shelf, |_, _, cx| cx.notify());
        let _shell = cx.observe(&models.shell, |_, _, cx| cx.notify());
        View {
            models,
            layer,
            shelf,
            of,
            opening: HashSet::new(),
            busy: HashSet::new(),
            came: None,
            undone: HashMap::new(),
            menu: None,
            menu_scroll: ScrollHandle::new(),
            menu_first: cx.focus_handle(),
            menu_focus: cx.focus_handle(),
            menu_at: Rc::default(),
            question: None,
            question_focus: cx.focus_handle(),
            before: None,
            scroll: ScrollHandle::new(),
            spots: RefCell::default(),
            _shelf,
            _shell,
        }
    }

    /// What Tab stays in, where that is not the whole dialog.
    pub(super) fn scope(&self) -> Option<FocusHandle> {
        match (&self.question, &self.menu) {
            (Some(_), _) => Some(self.question_focus.clone()),
            (None, Some(_)) => Some(self.menu_focus.clone()),
            (None, None) => None,
        }
    }

    /// Esc: the question or the menu goes first, and then the dialog may.
    pub(super) fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.question.is_none() && self.menu.is_none() {
            return true;
        }
        self.put_away(window, cx);
        false
    }

    /// Takes down the menu or the question, and the keyboard back to where it was.
    fn put_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.question, self.menu) = (None, None);
        if let Some(before) = self.before.take() {
            before.focus(window, cx);
        }
        cx.notify();
    }

    fn put(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        self.before = window.focused(cx);
        (self.menu, self.question) = (None, Some(question));
        self.question_focus.focus(window, cx);
        cx.notify();
    }

    fn toggle_menu(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.as_deref() == Some(id) {
            return self.put_away(window, cx);
        }
        self.before = window.focused(cx);
        self.menu = Some(id.to_owned());
        self.menu_scroll.set_offset(point(px(0.), px(0.)));
        if window.last_input_was_keyboard() {
            self.menu_first.focus(window, cx);
        }
        cx.notify();
    }

    fn rows<'a>(&self, cx: &'a App) -> impl Iterator<Item = &'a Row> + use<'a> {
        let of = self.of.clone();
        let its = move |row: &&Row| of.is_none() || of == row.page.as_ref().and_then(place_of);
        self.shelf.read(cx).rows.iter().flatten().filter(its)
    }

    fn row(&self, id: &str, cx: &App) -> Option<Row> {
        self.shelf.read(cx).rows.iter().flatten().find(|row| row.id == id).cloned()
    }

    /// The page's title, as a sentence names it.
    fn title(&self, id: &str, cx: &App) -> String {
        let title = self.row(id, cx).and_then(|row| row.page).map(|page| ui::text::title(&page.title));
        title.unwrap_or_else(|| "the question page".into())
    }

    /// The person's click: the page comes up in the browser, and the list has
    /// done its part. One that does not come is told here, or in a notification
    /// where the list is gone by then.
    fn open(&mut self, id: &str, default_browser: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.opening.insert(id.to_owned()) {
            return;
        }
        self.came = None;
        self.undone.remove(id);
        let asked = ask::<Opening>(&self.shelf.read(cx).host, OPEN, json!(OpenPage { id: id.to_owned(), default_browser }));
        let (id, held) = (id.to_owned(), cx.entity());
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await.unwrap_or_else(|why| Opening::Failed { why });
            let _ = this.update_in(cx, |v, window, cx| v.opened(&id, answer, window, cx));
            drop(held);
        })
        .detach();
        cx.notify();
    }

    fn opened(&mut self, id: &str, answer: Opening, window: &mut Window, cx: &mut Context<Self>) {
        self.opening.remove(id);
        cx.notify();
        let me = cx.entity_id();
        let up = self.layer.read_with(cx, |l, _| l.keeps(me)).unwrap_or(false);
        match answer {
            // Not from under a question or a menu that the person is at.
            Opening::Opened if self.question.is_none() && self.menu.is_none() => {
                let _ = self.layer.update(cx, |l, cx| l.close_done(me, window, cx));
            }
            Opening::Opened => {}
            // A question stays what it was as the person goes to answer it.
            Opening::NoBrowser if up && self.question.is_some() => {
                self.undone.insert(id.to_owned(), "Not opened: Tonarius found neither Microsoft Edge nor Google Chrome.");
            }
            Opening::NoBrowser if up => self.put(Question::Browser(id.to_owned()), window, cx),
            Opening::NoBrowser => self.tell_not_opened("Tonarius found neither Microsoft Edge nor Google Chrome.", cx),
            Opening::Failed { why } if up => self.came = Some(Came::NotOpened { id: id.to_owned(), why }),
            Opening::Failed { why } => self.tell_not_opened(&why, cx),
        }
    }

    fn tell_not_opened(&self, why: &str, cx: &mut Context<Self>) {
        let Some(pc) = crate::target_models(&Target::ThisPc, cx) else { return };
        pc.workspace.update(cx, |w, cx| w.on_notice(NOT_OPENED.into(), why.to_owned(), None, cx));
    }

    /// Asks the host for something about one page. `done` has its answer; an error
    /// is said over the rows.
    fn act_on<T: serde::de::DeserializeOwned + 'static>(
        &mut self,
        id: &str,
        (cmd, args): (&'static str, Value),
        done: fn(&mut Self, &str, T, &mut Window, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.busy.insert(id.to_owned()) {
            return;
        }
        self.came = None;
        self.undone.remove(id);
        let asked = ask::<T>(&self.shelf.read(cx).host, cmd, args);
        let id = id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await;
            let _ = this.update_in(cx, |v, window, cx| {
                v.busy.remove(&id);
                match answer {
                    Ok(answer) => done(v, &id, answer, window, cx),
                    Err(why) => v.came = Some(Came::Said(Tone::Trouble, why)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn pin(&mut self, id: &str, pinned: bool, window: &mut Window, cx: &mut Context<Self>) {
        let pin = json!(Pin { id: id.to_owned(), pinned });
        self.act_on(id, (PIN, pin), |_, _, (): (), _, _| {}, window, cx);
    }

    fn copy(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let said = |v: &mut Self, _: &str, name: String, _: &mut Window, _: &mut Context<Self>| {
            let text = format!("Saved to Downloads as \u{201c}{}\u{201d}.", ui::text::visible(&name));
            v.came = Some(Came::Said(Tone::Done, text));
        };
        self.act_on(id, (COPY, json!(One { id: id.to_owned() })), said, window, cx);
    }

    /// At once, where nothing is lost that was not sent.
    fn ask_remove(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.row(id, cx).map(|row| row.unsent) {
            Some(Some(unsent)) => self.put(Question::Remove { id: id.to_owned(), unsent }, window, cx),
            Some(None) => self.remove(id, None, window, cx),
            None => {}
        }
    }

    /// `agreed`: what the person was asked about. The rows may be older than what
    /// the host has, which asks by its own where more would be lost.
    fn remove(&mut self, id: &str, agreed: Option<Unsent>, window: &mut Window, cx: &mut Context<Self>) {
        let remove = json!(Remove { id: id.to_owned(), agreed });
        self.act_on(id, (REMOVE, remove), Self::removed, window, cx);
    }

    fn removed(&mut self, id: &str, answer: Removed, window: &mut Window, cx: &mut Context<Self>) {
        match answer {
            Removed::Removed => {}
            Removed::Asks { .. } if self.question.is_some() => {
                self.undone.insert(id.to_owned(), "Not removed: it has answers that were not sent.");
            }
            Removed::Asks { unsent } => self.put(Question::Remove { id: id.to_owned(), unsent }, window, cx),
        }
    }

    /// Yes to the question that is up.
    fn yes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = self.question.clone();
        self.put_away(window, cx);
        match question {
            Some(Question::Browser(id)) => self.open(&id, true, window, cx),
            Some(Question::Remove { id, unsent }) => self.remove(&id, Some(unsent), window, cx),
            None => {}
        }
    }

    /// Every page, from a chat's own.
    fn show_all(&mut self, cx: &mut Context<Self>) {
        (self.of, self.came) = (None, None);
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn act(&self, cx: &Context<Self>, f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> OnClick {
        let this = cx.weak_entity();
        Rc::new(move |window, cx| {
            let _ = this.update(cx, |v, cx| f(v, window, cx));
        })
    }

    /// The driver's lines and the scenes': each does what its click does, on the
    /// page `id`.
    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(super) fn drive(&mut self, what: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "open" => self.open(id, false, window, cx),
            "menu" => self.toggle_menu(id, window, cx),
            "pin" => {
                let pinned = self.row(id, cx).is_some_and(|row| row.pinned);
                self.pin(id, !pinned, window, cx);
            }
            "copy" => self.copy(id, window, cx),
            "remove" => self.ask_remove(id, window, cx),
            "yes" => self.yes(window, cx),
            "no" => self.put_away(window, cx),
            "all" => self.show_all(cx),
            _ => log::warn!("drive: pages {what}: not understood"),
        }
    }
}

const NOT_OPENED: &str = "Could not open the question page";

fn when(ms: u64) -> Option<String> {
    crate::panels::wall(crate::panels::instant(ms.try_into().ok()?)?, crate::panels::zone_at, ["Today, %H:%M", "%-d %B, %H:%M"])
}

/// What stands under a page's title: whose it is, when it was last opened, and how
/// far it is. In the list of all pages (`whose`) that names the chat and its account.
fn under(row: &Row, whose: bool) -> String {
    let mut words = Vec::new();
    if let Some(page) = &row.page {
        if whose {
            words.extend([Some(page.place.name.clone()), page.place.environment.clone()].into_iter().flatten());
            words.push(page.place.account.clone());
        } else {
            words.extend(page.place.account.split(" · ").next().map(str::to_owned));
        }
    }
    words.extend(when(row.opened));
    words.extend(row.page.as_ref().map(|page| format!("{} of {} answered", page.answered, page.items)));
    words.extend(row.pinned.then(|| "Pinned".to_owned()));
    words.retain(|word| !word.is_empty());
    words.join(" · ")
}

impl View {
    /// The chip of how far the answers are: what is done is green, what waits for
    /// the person yellow.
    fn chip(p: &Palette, stands: Stands) -> Div {
        let fill = match stands {
            Stands::InProgress | Stands::Unread => None,
            Stands::Sent => Some(p.ok),
            Stands::Waiting => Some(p.info),
            Stands::Unanswered | Stands::Unsure => Some(p.attention),
        };
        ui::capsule(p, fill, stands.words())
    }

    fn line(&self, p: &Palette, row: &Row, first: bool, tips: bool, window: &Window, cx: &Context<Self>) -> AnyElement {
        let id = row.id.clone();
        let named = |what: &str| format!("pages-{what}-{id}");
        let title = row.page.as_ref().map_or("A question page that cannot be read now".into(), |page| ui::text::title(&page.title));
        let new = row.page.as_ref().is_some_and(|page| page.new);
        let away = row.page.as_ref().and_then(|page| page.place.away);
        let undone = self.undone.get(&row.id);
        let under = under(row, self.of.is_none());
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .id(SharedString::from(named("title")))
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(u(6.))
                    .tip(
                        tips,
                        p,
                        [Some(title.clone()), new.then(|| "Not opened yet".into())].into_iter().flatten().map(Into::into).collect(),
                    )
                    .children(new.then(|| {
                        let selector = named("new");
                        ui::dot(p, p.attention, 8.).selector(move || selector.clone())
                    }))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::BOLD).child(title)),
            )
            .child(
                // Whole, on a second line where the window is narrow: how far the
                // page is stands last.
                div().min_w_0().whitespace_normal().text_color(p.text_dim).child(under),
            )
            .children(away.map(|away| {
                let selector = named("away");
                ui::note(p, away.words()).whitespace_normal().selector(move || selector.clone())
            }))
            .children(undone.map(|why| {
                let selector = named("undone");
                ui::note(p, *why).whitespace_normal().selector(move || selector.clone())
            }));
        let opening = self.opening.contains(&row.id);
        let label = match (opening, row.stands) {
            (true, _) => "Opening…",
            (false, Stands::InProgress) => "Continue",
            (false, _) => "Open",
        };
        let may_open = !opening && row.page.is_some();
        let to_open = row.id.clone();
        let button = ui::Button::new(named("open"), label)
            .enabled(may_open)
            .on_click_rc(self.act(cx, move |v, window, cx| v.open(&to_open, false, window, cx)))
            .render(p)
            .focusable()
            .tab_stop(may_open);
        let spot = self.spots.borrow_mut().entry(row.id.clone()).or_insert_with(|| cx.focus_handle()).clone();
        let focused = window.last_input_was_keyboard() && spot.contains_focused(window, cx);
        let scroll = self.scroll.clone();
        // A row the keyboard is in comes into view.
        let reveal = canvas(
            move |row, window, _| {
                let view = scroll.bounds();
                let by = if row.top() < view.top() { view.top() - row.top() } else { (view.bottom() - row.bottom()).min(px(0.)) };
                if focused && by != px(0.) {
                    let at = scroll.offset();
                    scroll.set_offset(point(at.x, at.y + by));
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        );
        let selector = named("row");
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .track_focus(&spot)
            .selector(move || selector.clone())
            .child(reveal.absolute().inset_0())
            .when(!first, |d| d.child(ui::fade(p)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(6.))
                    .py(u(6.))
                    .child(words)
                    .child(Self::chip(p, row.stands))
                    .child(button)
                    .child(self.more(p, row, tips, cx)),
            )
            .into_any_element()
    }

    /// The row's "…", and its menu while that is open.
    fn more(&self, p: &Palette, row: &Row, tips: bool, cx: &Context<Self>) -> Div {
        let id = row.id.clone();
        let open = self.menu.as_ref() == Some(&id);
        let toggle = {
            let id = id.clone();
            self.act(cx, move |v, window, cx| v.toggle_menu(&id, window, cx))
        };
        let busy = self.busy.contains(&id);
        let button = ui::Button::new(format!("pages-more-{id}"), "…")
            .on(open)
            .enabled(!busy)
            .on_click_rc(toggle)
            .render(p)
            .focusable()
            .tab_stop(!busy)
            .tip(tips && !open, p, vec!["More for this page".into()]);
        let list = open.then(|| {
            let item = |key: &str, label: &'static str, act: fn(&mut Self, &str, &mut Window, &mut Context<Self>)| {
                let id = id.clone();
                let run = self.act(cx, move |v, window, cx| {
                    v.put_away(window, cx);
                    act(v, &id, window, cx);
                });
                MenuItem::new(format!("pages-menu-{key}"), label, run).keyboard()
            };
            let mut lines = vec![match row.pinned {
                true => Line::Item(item("pin", "Unpin", |v, id, window, cx| v.pin(id, false, window, cx))),
                false => Line::Item(item("pin", "Pin", |v, id, window, cx| v.pin(id, true, window, cx))),
            }];
            if row.copies {
                lines.push(Line::Item(item("copy", "Save a copy to Downloads", |v, id, window, cx| v.copy(id, window, cx))));
            }
            lines.push(Line::Rule);
            let remove = if row.unsent.is_some() { "Remove…" } else { "Remove" };
            lines.push(Line::Item(item("remove", remove, |v, id, window, cx| v.ask_remove(id, window, cx)).danger(true)));
            let (this, at) = (cx.weak_entity(), self.menu_at.clone());
            let list = ui::menu_with_scroll("pages-menu", p, u(190.), lines, Some((&self.menu_scroll, &self.menu_first)))
                .on_mouse_down_out(move |e, _, cx| {
                    // On its button the press is a click there, which closes it.
                    if !at.get().contains(&e.position) {
                        let _ = this.update(cx, |v, cx| {
                            (v.menu, v.before) = (None, None);
                            cx.notify();
                        });
                    }
                });
            let list = div().track_focus(&self.menu_focus).child(list);
            let hung = anchored().snap_to_window_with_margin(u(8.)).anchor(gpui::Anchor::TopRight).child(list);
            div().absolute().top(u(ui::H + 5.)).right_0().child(deferred(hung).with_priority(1))
        });
        let at = self.menu_at.clone();
        let noted = open.then(|| canvas(move |bounds, _, _| at.set(bounds), |_, _, _, _| {}).absolute().inset_0());
        div().relative().flex_none().child(button).children(noted).children(list)
    }

    /// What came of the last thing asked, and why the rows are not here.
    fn alerts(&self, p: &Palette, cx: &Context<Self>) -> Vec<Div> {
        let again = |id: &'static str, act: OnClick| {
            div().flex().child(ui::Button::new(id, "Try again").small().on_click_rc(act).render(p).focusable().tab_stop(true))
        };
        let words = |title: &'static str, why: String| {
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(u(4.))
                .child(title)
                .child(div().min_w_0().whitespace_normal().font_weight(FontWeight::NORMAL).child(why))
        };
        let mut all = Vec::new();
        if let Some(why) = &self.shelf.read(cx).failed {
            let read = self.act(cx, |v, _, cx| v.shelf.update(cx, Shelf::read));
            let line = words("Could not read the question pages", why.clone()).child(again("pages-read-again", read));
            all.push(ui::alert_content(p, Tone::Trouble, line).selector(|| "pages-unread".into()));
        }
        match &self.came {
            None => {}
            Some(Came::NotOpened { id, why }) => {
                let answers = self.row(id, cx).and_then(|row| row.page).is_some_and(|page| page.answered > 0);
                let saved = if answers { " Your answers are still saved." } else { "" };
                let text = format!("\u{201c}{}\u{201d}: {why}{saved}", self.title(id, cx));
                let id = id.clone();
                let retry = self.act(cx, move |v, window, cx| v.open(&id, false, window, cx));
                let line = words(NOT_OPENED, text).child(again("pages-open-again", retry));
                all.push(ui::alert_content(p, Tone::Trouble, line).selector(|| "pages-not-opened".into()));
            }
            Some(Came::Said(tone, text)) => all.push(ui::alert(p, *tone, text.clone()).selector(|| "pages-said".into())),
        }
        all.into_iter().map(|line| line.flex_none()).collect()
    }

    fn body(&self, p: &Palette, tips: bool, window: &Window, cx: &Context<Self>) -> Div {
        let (head, note) = match &self.of {
            Some(chat) => (self.chat_name(chat, cx).unwrap_or_else(|| ALL.into()), "Question pages from this chat."),
            None => (ALL.into(), "Question pages from your chats."),
        };
        let rows: Vec<&Row> = self.rows(cx).collect();
        let area = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(u(10.))
            .px(u(16.))
            .py(u(12.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(u(2.))
                    .child(div().truncate().text_size(u(18.)).font_weight(FontWeight::BOLD).child(head))
                    .child(ui::note(p, note)),
            )
            .children(self.alerts(p, cx));
        if rows.is_empty() {
            let shelf = self.shelf.read(cx);
            return match (&shelf.rows, &shelf.failed) {
                (Some(_), _) => area.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .text_center()
                        .gap(u(4.))
                        .selector(|| "pages-none".into())
                        .child(div().font_weight(FontWeight::BOLD).child("No question pages yet"))
                        .child(ui::note(p, "When an agent makes a question page, it appears here.")),
                ),
                (None, None) => area.child(ui::note(p, "Reading the question pages…")),
                (None, Some(_)) => area,
            };
        }
        let over = match (&self.of, rows.len()) {
            (None, _) => "All chats".into(),
            (Some(_), 1) => "1 page".into(),
            (Some(_), n) => format!("{n} pages"),
        };
        let lines = rows.into_iter().enumerate().map(|(i, row)| self.line(p, row, i == 0, tips, window, cx));
        area.child(ui::card(p).px(u(12.)).child(div().font_weight(FontWeight::BOLD).child(over)).children(lines))
    }

    /// The chat as its list has it now, or as the pages have it where it is gone.
    fn chat_name(&self, chat: &Place, cx: &App) -> Option<String> {
        let models = crate::target_models(&chat.target(), cx);
        let listed = models.and_then(|m| m.workspace.read(cx).state.find(chat.id()).map(|chat| ui::text::visible(&chat.name)));
        let kept = || self.rows(cx).find_map(|row| Some(row.page.as_ref()?.place.name.clone()));
        listed.or_else(kept).filter(|name| !name.trim().is_empty())
    }

    fn asked(&self, p: &Palette, cx: &Context<Self>) -> Option<Div> {
        let (on_yes, on_no) = (self.act(cx, |v, window, cx| v.yes(window, cx)), self.act(cx, |v, window, cx| v.put_away(window, cx)));
        let confirm = match self.question.as_ref()? {
            Question::Browser(id) => Confirm {
                title: "Open in your default browser?".into(),
                body: format!("\u{201c}{}\u{201d}: {NO_BROWSER}", self.title(id, cx)).into(),
                yes: "Open there".into(),
                danger: false,
                on_yes: Some(on_yes),
                on_no,
            },
            Question::Remove { id, unsent } => Confirm {
                title: "Remove the question page?".into(),
                body: {
                    let how = if unsent.sending { "may not have reached the chat" } else { "were not sent" };
                    format!("\u{201c}{}\u{201d} has answers that {how}. They are removed with it.", self.title(id, cx)).into()
                },
                yes: "Remove".into(),
                danger: true,
                on_yes: Some(on_yes),
                on_no,
            },
        };
        Some(div().absolute().inset_0().track_focus(&self.question_focus).child(confirm.render(p, "pages-ask")))
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.models.shell.read(cx).palette();
        let layer = self.layer.clone();
        let close: OnClick = Rc::new(move |window, cx| _ = layer.update(cx, |l, cx| l.close(window, cx)));
        let body = ui::scroll("pages-scroll", &p, self.body(&p, ui::tips_on(window), window, cx)).tracked(&self.scroll);
        let foot = self.of.is_some().then(|| {
            let all = self.act(cx, |v, _, cx| v.show_all(cx));
            let link = ui::link("pages-all", &p, "All question pages", true, all).focusable().tab_stop(true);
            div().flex().flex_col().flex_none().child(ui::fade(&p)).child(div().flex().justify_end().px(u(12.)).py(u(8.)).child(link))
        });
        let whole = div().relative().flex().flex_col().flex_1().min_h_0().child(body).children(foot).children(self.asked(&p, cx));
        let width = if self.of.is_some() { 640. } else { 1000. };
        ui::frame(&p, "pages", ALL, u(width), close, whole).h(u(620.))
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;

    #[test]
    fn a_page_says_whose_it_is_among_all_pages() {
        let rows: Vec<Row> = serde_json::from_value(super::super::demo::pages()).unwrap();
        let (all, own) = (under(&rows[1], true), under(&rows[1], false));
        assert!(all.starts_with("Parser fix · Claude Code · work · "), "{all}");
        assert!(own.starts_with("Claude Code · ") && !own.contains("work") && !own.contains("Parser fix"), "{own}");
        for under in [all, own] {
            assert!(under.ends_with(" · 4 of 4 answered · Pinned"), "{under}");
        }
        assert!(under(&rows[4], true).ends_with(" · 2 of 5 answered") && !under(&rows[4], true).starts_with(" · "));
    }
}

//! What a folder of an environment holds, as its core lists it: names, folders
//! first, and sizes. All of it is the environment's word, so a name is shown
//! with what it hides spelled out, and names a path there and nowhere else.

use super::{FileView, GUEST_ERROR_MAX, Shown, Viewer, center, size_text};
use crate::host::{Attachment, FOLDER_MAX, FOLDER_SCAN};
use crate::kit::{self, Tipped};
use crate::scale::u;
use crate::selector::Selector;
use crate::theme::Palette;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Window, canvas, div, point, px,
};
use serde::Deserialize;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// A Linux name has 255 bytes at most, each of which can become three where
/// the name is no UTF-8.
const NAME_MAX: usize = 3 * 255;
/// How much of a name a row draws, spelled out. The tooltip has it whole.
const NAME_SHOWN: usize = 160;
/// A row's height, and the room above the first and below the last.
const ROW: f32 = 24.;
const PAD: f32 = 4.;
/// Rows drawn beyond each edge of the view.
const BESIDE: usize = 8;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Folder,
    File,
    Link,
    Other,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    kind: Kind,
    size: Option<u64>,
}

impl Entry {
    fn valid(&self) -> bool {
        !matches!(self.name.as_str(), "" | "." | "..")
            && self.name.len() <= NAME_MAX
            && !self.name.contains(['/', '\0'])
            && (self.size.is_none() || self.kind == Kind::File)
    }

    /// Whether the viewer goes there: not through a link, nor by a name its
    /// reader refuses.
    fn opens(&self) -> bool {
        matches!(self.kind, Kind::Folder | Kind::File) && !self.name.contains('\\') && !self.name.chars().any(char::is_control)
    }

    fn shown(&self) -> String {
        let whole = kit::text::show(&self.name);
        let mut shown: String = whole.chars().take(NAME_SHOWN).collect();
        if shown.len() < whole.len() {
            shown.push('…');
        }
        if self.kind == Kind::Folder {
            shown.push('/');
        }
        shown
    }

    fn beside(&self) -> String {
        match self.kind {
            Kind::Folder => "folder".into(),
            Kind::File => self.size.map_or_else(|| "file".into(), size_text),
            Kind::Link => "link".into(),
            Kind::Other => "other".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    entries: Vec<Entry>,
    /// How many the core looked at, and whether it stopped there.
    total: usize,
    more: bool,
}

/// A folder's list an environment's core answered with, checked again before
/// it gets here.
pub(crate) fn valid_guest_folder(value: &serde_json::Value) -> bool {
    Reply::deserialize(value).is_ok_and(|reply| {
        reply.entries.len() == reply.total.min(FOLDER_MAX) && reply.total <= FOLDER_SCAN && reply.entries.iter().all(Entry::valid)
    })
}

pub(super) fn parent(path: &str) -> Option<String> {
    let (parent, name) = path.rsplit_once('/')?;
    (!name.is_empty()).then(|| if parent.is_empty() { "/".into() } else { parent.to_owned() })
}

pub(super) struct Listing {
    reply: Reply,
    scroll: ScrollHandle,
    /// The view's height as last laid out, by which the rows in sight are told.
    height: Rc<Cell<Pixels>>,
    /// The keyboard's, of the rows drawn so far that open.
    focus: RefCell<BTreeMap<usize, FocusHandle>>,
}

impl Listing {
    fn new(reply: Reply) -> Self {
        // A tall window's until the first layout.
        Self { reply, scroll: ScrollHandle::new(), height: Rc::new(Cell::new(px(2400.))), focus: Default::default() }
    }

    fn focus_of(&self, index: usize, cx: &App) -> FocusHandle {
        self.focus.borrow_mut().entry(index).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone()
    }

    pub(super) fn focused(&self, window: &Window) -> Option<usize> {
        self.focus.borrow().iter().find(|(_, focus)| focus.is_focused(window)).map(|(index, _)| *index)
    }

    /// From the row the keyboard is on to the next that opens, drawn or not.
    /// False where there is none, and off the list.
    pub(super) fn step(&self, back: bool, window: &mut Window, cx: &mut App) -> bool {
        let entries = &self.reply.entries;
        let opens = |index: &usize| entries[*index].opens();
        let next = self.focused(window).and_then(|at| if back { (0..at).rev().find(opens) } else { (at + 1..entries.len()).find(opens) });
        let Some(next) = next else { return false };
        let focus = self.focus_of(next, cx);
        window.focus(&focus, cx);
        self.reveal_focused(window);
        true
    }

    /// Scrolls the row the keyboard is on into view.
    pub(super) fn reveal_focused(&self, window: &Window) {
        let Some(index) = self.focused(window) else { return };
        let (row, offset) = (u(ROW), self.scroll.offset());
        let top = row * index as f32;
        // With the room above the first row and below the last.
        let bottom = top + row + u(2. * PAD);
        let to = (-offset.y).min(top).max(bottom - self.height.get());
        self.scroll.set_offset(point(offset.x, -to));
    }

    pub(super) fn status(&self) -> SharedString {
        let Reply { total, more, .. } = &self.reply;
        let count = match (total, more) {
            (_, true) => format!("more than {total} entries"),
            (1, _) => "1 entry".into(),
            _ => format!("{total} entries"),
        };
        format!("Folder · {count} · read-only").into()
    }

    /// What the list leaves out.
    fn left_out(&self) -> Option<String> {
        let Reply { entries, total, more } = &self.reply;
        let shown = entries.len();
        if *more {
            Some(format!("Showing {shown} of more than {total} entries. Tonarius looked at the first {total} only."))
        } else {
            (shown < *total).then(|| format!("Showing {shown} of {total} entries, folders first."))
        }
    }

    pub(super) fn render(&self, p: &Palette, tips: bool, window: &Window, cx: &Context<Viewer>) -> AnyElement {
        let entries = &self.reply.entries;
        if entries.is_empty() {
            return center("This folder is empty.", kit::Tone::Working, p);
        }
        // The rows are of one height, so those out of sight are only room.
        let row = u(ROW);
        let height = self.height.get();
        // The wheel can turn past the end, which only the layout corrects.
        let end = (row * entries.len() as f32 - height).max(px(0.));
        let first = ((-self.scroll.offset().y).clamp(px(0.), end) / row) as usize;
        let last = (first + (height / row).ceil() as usize + BESIDE).min(entries.len());
        let first = first.saturating_sub(BESIDE);
        let (measured, viewer) = (self.height.clone(), cx.entity().downgrade());
        let measure = canvas(
            move |bounds, _, cx| {
                // Another height shows other rows: once more, with those.
                if measured.replace(bounds.size.height) != bounds.size.height {
                    cx.defer(move |cx| {
                        let _ = viewer.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        );
        // And the row the keyboard is on, which it would lose, with the one it
        // comes in by.
        let keyed = [entries.iter().position(Entry::opens), self.focused(window)];
        let drawn: BTreeSet<_> = (first..last).chain(keyed.into_iter().flatten()).collect();
        let room = |from: usize, to: usize| (to > from).then(|| div().flex_none().h(row * (to - from) as f32));
        let mut rows = div().size_full().flex().flex_col().py(u(PAD));
        let mut end = 0;
        for index in drawn {
            let entry = &entries[index];
            rows = rows.children(room(end, index));
            end = index + 1;
            let focus = entry.opens().then(|| self.focus_of(index, cx));
            let face = focus.as_ref().map_or_else(|| kit::list::row(p, false), |focus| kit::list::row_for(p, false, focus));
            let viewer = cx.entity().downgrade();
            rows = rows.child(
                face.id(("viewer-entry", index))
                    .selector(move || format!("viewer-entry-{index}"))
                    .tip(tips, p, vec![kit::text::show(&entry.name).into()])
                    .when(focus.is_none(), |row| row.text_color(p.text_dim))
                    .when_some(focus, |row, focus| {
                        row.track_focus(&focus).cursor_pointer().on_click(move |event, window, cx| {
                            // The rest of a double click falls on what the
                            // first one opened.
                            if event.click_count() < 2 {
                                let _ = viewer.update(cx, |viewer, cx| viewer.enter(index, window, cx));
                            }
                        })
                    })
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(entry.kind == Kind::Folder, |name| name.font_weight(FontWeight::BOLD))
                            .child(entry.shown()),
                    )
                    .child(div().relative().flex_none().text_color(p.text_dim).child(entry.beside())),
            );
        }
        rows = rows.children(room(end, entries.len()));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(measure.absolute().size_full())
                    .child(kit::scroll("viewer-folder-list", p, rows).tracked(&self.scroll)),
            )
            .children(self.left_out().map(|said| {
                kit::marked(p, kit::Tone::Attention, div().child(said))
                    .flex_none()
                    .mx(u(12.))
                    .mt(u(4.))
                    .selector(|| "viewer-left-out".into())
            }))
            .into_any_element()
    }
}

impl Viewer {
    pub(super) fn read_folder(&mut self, scope: Attachment, window: &mut Window, cx: &mut Context<Self>) {
        let Some(FileView { path, .. }) = &self.view else { return };
        let answer = scope.list_folder(path.clone());
        self.read = Some(cx.spawn_in(window, async move |viewer, cx| {
            let result = answer.await.and_then(|value| {
                serde_json::from_value::<Reply>(value).map_err(|_| "The environment's answer is not one Tonarius can show.".to_owned())
            });
            let _ = viewer.update(cx, |viewer, cx| {
                let Some(view) = &mut viewer.view else { return };
                view.read = Some(match result {
                    Ok(reply) => Ok(Shown::Folder(Listing::new(reply))),
                    Err(error) => Err(error.chars().take(GUEST_ERROR_MAX).collect()),
                });
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn enter(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = &self.view else { return };
        let Some(Ok(Shown::Folder(listing))) = &view.read else { return };
        let Some(entry) = listing.reply.entries.get(index).filter(|entry| entry.opens()) else { return };
        let path = view.scope.session_paths().child(&view.path, &entry.name);
        self.go(path, entry.kind == Kind::Folder, window, cx);
    }
}

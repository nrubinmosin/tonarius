//! The strip that says where the link under the pointer leads. A click goes by
//! what a person reads there, and the pane under it is a program's, which can
//! draw anything in its cells and choose the terminal's own colors. So the
//! strip has the window's colors alone and reaches past the grid to the pane's
//! frame, where no cell is; and it is painted last (`over`), so that nothing of
//! the window's stands over it either, whatever a pane or the board may show.

use super::element::{Drawn, Metrics};
use super::web::WebLink;
use crate::font::FAMILY;
use crate::kit::paint::menu_shadow;
use crate::scale::u;
use crate::selector::Selector;
use crate::theme::Palette;
use gpui::{
    AnyElement, App, Bounds, ContentMask, Element, ElementId, FontWeight, GlobalElementId, HighlightStyle, Hitbox, InspectorElementId,
    IntoElement, LayoutId, ParentElement, Pixels, Size, Style, Styled, StyledText, Window, div, point, px,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// Between the pane's frame and its grid.
pub(super) const PAD: f32 = 4.;
/// Where a text is cut at the end of a row, and where it goes on. No address
/// has it: what the strip shows of one is ASCII.
const CUT: char = '\u{2026}';

/// A row of the strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub text: String,
    kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// Tonarius's own words.
    Says,
    /// A file's path.
    Path,
    /// A web address, and the part of the row that stands out.
    Address(Range<usize>),
    /// A site alone, and that part of it.
    Site(Range<usize>),
}

/// Tonarius's words, broken between them.
pub(super) fn says(text: &str, cols: usize) -> Vec<Row> {
    let mut rows: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match rows.last_mut().filter(|row| row.len() + 1 + word.len() <= cols) {
            Some(row) => {
                row.push(' ');
                row.push_str(word);
            }
            None => rows.push(word.to_owned()),
        }
    }
    rows.into_iter().map(|text| Row { text, kind: Kind::Says }).collect()
}

pub(super) fn path(text: &str) -> Row {
    Row { text: text.to_owned(), kind: Kind::Path }
}

/// `text`, which is ASCII, in rows of `cols`, each cut marked on both of its
/// sides. `whole` stands out and is never cut: None where a row cannot hold it.
pub(super) fn broken(text: &str, cols: usize, whole: Range<usize>) -> Option<Vec<Row>> {
    let mut rows = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let lead = usize::from(at > 0);
        let mut end = text.len();
        if lead + end - at > cols {
            end = at + cols.checked_sub(lead + 1).filter(|&n| n > 0)?;
            if whole.start < end && end < whole.end {
                end = whole.start;
            }
            if end <= at {
                return None;
            }
        }
        let mut row = String::new();
        row.extend((at > 0).then_some(CUT));
        let before = row.len();
        row.push_str(&text[at..end]);
        row.extend((end < text.len()).then_some(CUT));
        let strong = whole.start.clamp(at, end) - at + before..whole.end.clamp(at, end) - at + before;
        rows.push(Row { text: row, kind: Kind::Address(strong) });
        at = end;
    }
    Some(rows)
}

/// A site in rows as `broken` has them. None of it is dimmed: on a host that
/// many share, whose page it is stands before the part that stands out.
pub(super) fn site(text: &str, cols: usize, whole: Range<usize>) -> Option<Vec<Row>> {
    let mut rows = broken(text, cols, whole)?;
    for row in &mut rows {
        if let Kind::Address(strong) = &row.kind {
            row.kind = Kind::Site(strong.clone());
        }
    }
    Some(rows)
}

impl Row {
    pub fn dimmed(&self) -> bool {
        matches!(self.kind, Kind::Address(_))
    }

    fn draw(&self, m: Metrics, p: &Palette) -> AnyElement {
        let row = div().h(m.line_h).flex_none().px(px(4.));
        let strong = HighlightStyle { color: Some(p.text), font_weight: Some(FontWeight::BOLD), ..Default::default() };
        match &self.kind {
            Kind::Says => row.bg(p.info).text_color(p.on_status).font_weight(FontWeight::BOLD).child(self.text.clone()).into_any_element(),
            Kind::Path => row.child(self.text.clone()).into_any_element(),
            Kind::Address(part) | Kind::Site(part) => {
                let cuts = self.text.match_indices(CUT).map(|(at, cut)| at..at + cut.len());
                let mut parts: Vec<_> = cuts.chain(std::iter::once(part.clone())).filter(|part| !part.is_empty()).collect();
                parts.sort_by_key(|part| part.start);
                let text = StyledText::new(self.text.clone()).with_highlights(parts.into_iter().map(|part| (part, strong)));
                row.text_color(if self.dimmed() { p.text_dim } else { p.text }).child(text).into_any_element()
            }
        }
    }
}

/// The strip and where it stands.
pub(super) struct Strip {
    element: AnyElement,
    at: Bounds<Pixels>,
}

impl Strip {
    /// At the `foot` of the pane whose grid is `grid`, or at its head.
    pub fn new(lines: &[Row], grid: Bounds<Pixels>, foot: bool, m: Metrics, p: &Palette, window: &mut Window, cx: &mut App) -> Strip {
        let pane = grid.dilate(u(PAD));
        let mut element = div()
            .selector(|| "terminal-link-target".into())
            .w(pane.size.width)
            .flex()
            .border_1()
            .border_color(p.frame)
            .bg(p.raise)
            .text_color(p.text)
            .shadow(menu_shadow(p))
            .font_family(FAMILY)
            .text_size(m.font_size)
            .line_height(m.line_h)
            .whitespace_nowrap()
            .child(div().flex_none().w(u(4.)).bg(p.info))
            .child(div().flex_1().min_w_0().py(px(2.)).flex().flex_col().children(lines.iter().map(|line| line.draw(m, p))))
            .into_any_element();
        let size = element.layout_as_root(pane.size.into(), window, cx);
        let top = if foot { pane.bottom() - size.height } else { pane.top() };
        Strip { element, at: Bounds::new(point(pane.left(), top), size) }
    }

    /// Whether all of it is on the screen: inside its pane, what that shows of
    /// itself, and the window.
    pub fn whole(&self, grid: Bounds<Pixels>, window: &Window) -> bool {
        let window_ = Bounds::new(point(px(0.), px(0.)), window.viewport_size());
        inside(self.at, grid.dilate(u(PAD))) && inside(self.at, window.content_mask().bounds) && inside(self.at, window_)
    }

    /// Paints it over all there is, while the pointer is on the link's `cells`.
    /// It is painted after every element of the window: gpui draws the deferred
    /// ones last, the highest number at the end. Only what follows a drag, a
    /// tip of what the pointer is on, and gpui's own prompt come later.
    ///
    /// `web`: the link, where all of what has to be read is in the strip.
    /// `Drawn::web` is told of it here and nowhere else.
    pub fn over(
        self,
        cells: Vec<Hitbox>,
        web: Option<WebLink>,
        drawn: Rc<RefCell<Drawn>>,
        grid: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mask = ContentMask { bounds: grid.dilate(u(PAD)).intersect(&window.content_mask().bounds) };
        let mut over = Over { strip: self.element, size: self.at.size, cells, web, drawn }.into_any_element();
        // gpui prepaints a deferred element without laying it out.
        over.layout_as_root(self.at.size.into(), window, cx);
        window.defer_draw(over, self.at.origin, usize::MAX, Some(mask));
    }
}

/// But for the rounding to the screen's pixels.
fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    let outer = outer.dilate(px(0.5));
    inner.left() >= outer.left() && inner.right() <= outer.right() && inner.top() >= outer.top() && inner.bottom() <= outer.bottom()
}

/// The strip as `Strip::new` laid it out, `size` large.
struct Over {
    strip: AnyElement,
    size: Size<Pixels>,
    cells: Vec<Hitbox>,
    web: Option<WebLink>,
    drawn: Rc<RefCell<Drawn>>,
}

impl Element for Over {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style { size: self.size.map(|side| side.into()), ..Default::default() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        at: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.strip.prepaint_at(at.origin, window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let shown = self.cells.iter().any(|cells| cells.is_hovered(window));
        if shown {
            self.strip.paint(window, cx);
        }
        let read = shown && !cx.has_active_drag() && !window.has_active_prompt();
        self.drawn.borrow_mut().reads(self.web.take().filter(|_| read), cx.background_executor().now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn rows(text: &str, cols: usize, whole: &str) -> Option<Vec<String>> {
        let at = text.find(whole).unwrap();
        let rows = broken(text, cols, at..at + whole.len())?;
        for row in &rows {
            assert!(row.text.chars().count() <= cols, "{row:?}");
            let Kind::Address(strong) = &row.kind else { panic!("{row:?}") };
            assert!(row.text[strong.clone()].is_empty() || row.text[strong.clone()] == *whole, "{row:?}");
        }
        assert_eq!(rows.iter().filter(|row| matches!(&row.kind, Kind::Address(strong) if !strong.is_empty())).count(), 1);
        Some(rows.into_iter().map(|row| row.text).collect())
    }

    /// The program in the pane knows how wide it is, and makes the name as long
    /// as it needs for the cut to come where it wants it.
    #[test]
    fn a_name_is_never_cut_without_a_mark_nor_within_its_domain() {
        assert_eq!(rows("github.com.evil.example", 23, "evil.example").unwrap(), ["github.com.evil.example"]);
        assert_eq!(rows("github.com.evil.example", 22, "evil.example").unwrap(), ["github.com.\u{2026}", "\u{2026}evil.example"]);
        for cols in 13..60 {
            for text in ["github.com.evil.example", "https://github.com.evil.example/github.com/a", "https://a.github.com.evil.example/"] {
                let Some(rows) = rows(text, cols, "evil.example") else {
                    // It and the marks on both of its sides.
                    assert!(cols < 14, "{cols}: {text}");
                    continue;
                };
                for (i, row) in rows.iter().enumerate() {
                    assert_eq!(row.starts_with(CUT), i > 0, "{cols}: {rows:?}");
                    assert_eq!(row.ends_with(CUT), i + 1 < rows.len(), "{cols}: {rows:?}");
                }
                assert_eq!(rows.concat().replace(CUT, ""), text);
            }
        }
        assert_eq!(rows("evil.example", 11, "evil.example"), None);
        assert_eq!(broken("https://example.org/", 1, 0..0), None);
    }

    #[test]
    fn tonarius_words_are_broken_between_them() {
        let rows: Vec<_> = says("Click to open in this PC's browser:", 20).into_iter().map(|line| line.text).collect();
        assert_eq!(rows, ["Click to open in", "this PC's browser:"]);
    }

    #[test]
    fn a_strip_that_reaches_out_of_its_room_is_not_whole() {
        let room = Bounds::new(point(px(10.), px(10.)), size(px(100.), px(50.)));
        assert!(inside(room, room));
        for (x, y, w, h) in [(9., 10., 100., 50.), (10., 9., 100., 50.), (10., 10., 101., 50.), (10., 10., 100., 51.)] {
            assert!(!inside(Bounds::new(point(px(x), px(y)), size(px(w), px(h))), room));
        }
    }
}

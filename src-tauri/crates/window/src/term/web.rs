//! Web addresses in an environment's pane. A program there can open no browser,
//! so a click with the link key held opens the address in this PC's
//! (docs/security/threat-model/b2-environment-links.md, B2-S17). The cells are a
//! guest's: an address that cannot be read whole is no link, never a shorter
//! one. Both CLIs write theirs as OSC 8 links, which hold all of it however the
//! text is wrapped or cut (docs/cli-compatibility.md).

use super::links;
use super::strip::{self, Row, broken, says};
use crate::web_address::{Web, WebAddress, after_scheme, read};
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Flags, Hyperlink};
use alacritty_terminal::term::{Term, TermMode};
use gpui::{App, Global};
use std::ops::Range;
use std::time::{Duration, Instant};

/// How long the strip has to have shown an address before a click opens it. A
/// guest hears of the pointer and can change what is under it, so a click made
/// with the eyes on one address must not open the one that has just taken its
/// place.
pub(super) const SEEN: Duration = Duration::from_millis(400);
/// No two addresses are opened within it, from whatever panes: a double click
/// opens one page.
pub(super) const APART: Duration = Duration::from_secs(1);
/// The parser takes 16 parts of an OSC at `;` and drops the rest without a
/// word: the 8, the parameters and 14 of the address.
const MAX_SEMICOLONS: usize = 12;
/// In a strip of fewer columns no address opens: a site would be a column of
/// pieces, which nobody reads as one name. Between the marks of a cut it leaves
/// 18 characters, which most names that are registered fit in; a longer one
/// asks for a strip that holds it on one row (`broken`).
const NARROWEST: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WebLink {
    pub cells: Range<usize>,
    pub web: Web,
}

impl WebLink {
    /// The address, where a click opens it.
    pub fn opens(&self) -> Option<&WebAddress> {
        match &self.web {
            Web::Opens(address) => Some(address),
            Web::Inside(_) => None,
        }
    }
}

/// What the strip says of a link: what a click does and the site, which always
/// stay, and the whole address, which the wheel turns where it does not fit.
pub(super) struct Shown {
    head: Vec<Row>,
    body: Vec<Row>,
    /// The rows left for the address.
    room: usize,
}

impl Shown {
    /// In a strip of `cols` by `rows`. `early`: the person clicked before the
    /// address could be read.
    pub fn of(link: &WebLink, (cols, rows): (usize, usize), early: bool) -> Self {
        let (does, site, body) = match &link.web {
            Web::Opens(address) => {
                let does = if early { "Read the address, then click again to open it" } else { "Click to open" };
                let (site, domain) = (address.site_at(), address.domain());
                let whole = |from: usize| from + domain.start..from + domain.end;
                let wide = cols >= NARROWEST;
                let name = wide.then(|| strip::site(address.site(), cols, whole(0))).flatten();
                (format!("{does} in this PC's browser"), name, broken(address.as_str(), cols, whole(site)))
            }
            Web::Inside(address) => {
                let why = "Not opened: this address is inside this PC, its network or the environment";
                (why.to_owned(), Some(Vec::new()), broken(address, cols, 0..0))
            }
        };
        let (Some(site), Some(body)) = (site, body) else { return Self::NONE };
        let head = |does: String| says(&does, cols).into_iter().chain(site.iter().cloned()).collect::<Vec<_>>();
        let mut says = head(format!("{does}:"));
        if says.len() + body.len() > rows {
            let turned = head(format!("{does}. Turn the wheel for all of the address:"));
            if turned.len() < rows {
                says = turned;
            }
        }
        let room = rows.saturating_sub(says.len());
        if room == 0 { Self::NONE } else { Self { head: says, body, room } }
    }

    const NONE: Self = Self { head: Vec::new(), body: Vec::new(), room: 0 };

    /// What has to be read is there: the site, and the address with it.
    pub fn fits(&self) -> bool {
        self.room > 0
    }

    pub fn last_offset(&self) -> usize {
        if self.fits() { self.body.len().saturating_sub(self.room) } else { 0 }
    }

    /// The rows of it, those of `too_small` where it does not fit.
    pub fn lines(&self, offset: usize) -> Vec<Row> {
        if !self.fits() {
            return too_small(usize::MAX);
        }
        let offset = offset.min(self.last_offset());
        self.head.iter().chain(self.body.iter().skip(offset).take(self.room)).cloned().collect()
    }
}

/// Said where an address cannot be read, and so does not open.
pub(super) fn too_small(cols: usize) -> Vec<Row> {
    says("Pane too small", cols)
}

/// When an address was last handed to the browser.
#[derive(Default)]
struct Opened(Option<Instant>);
impl Global for Opened {}

/// Whether an address may be opened at `now`; it counts as opened then.
pub(super) fn admit(now: Instant, cx: &mut App) -> bool {
    let last = &mut cx.default_global::<Opened>().0;
    let admitted = last.is_none_or(|last| now.saturating_duration_since(last) >= APART);
    if admitted {
        *last = Some(now);
    }
    admitted
}

/// The web address under a cell of the viewport. `own`: this PC's names.
pub(super) fn at(term: &Term<impl EventListener>, col: usize, row: usize, history_truncated: bool, own: &[String]) -> Option<WebLink> {
    let (cols, rows) = (term.columns(), term.screen_lines());
    if col >= cols || row >= rows {
        return None;
    }
    let offset = term.grid().display_offset() as i32;
    let cell = &term.grid()[Line(row as i32 - offset)][Column(col)];
    if cell.flags.contains(Flags::HIDDEN) {
        return None;
    }
    match cell.hyperlink() {
        Some(link) => linked(term, row * cols + col, &link, own),
        None => written(term, col, row, history_truncated, own),
    }
}

/// An OSC 8 link's. Never the text it covers.
fn linked(term: &Term<impl EventListener>, hit: usize, link: &Hyperlink, own: &[String]) -> Option<WebLink> {
    after_scheme(link.uri())?;
    if link.uri().matches(';').count() > MAX_SEMICOLONS {
        return None;
    }
    let web = read(link.uri(), own)?;
    let cols = term.columns();
    let end = cols * term.screen_lines();
    let offset = term.grid().display_offset() as i32;
    let other = |i: usize| term.grid()[Line((i / cols) as i32 - offset)][Column(i % cols)].hyperlink();
    // Codex gives its links no id, and the terminal numbers each piece.
    let unnamed = |link: &Hyperlink| link.id().ends_with("_alacritty");
    let same = |other: &Hyperlink| other.uri() == link.uri() && (other.id() == link.id() || (unnamed(other) && unnamed(link)));
    if (0..end).any(|i| other(i).is_some_and(|other| other.id() == link.id() && other.uri() != link.uri())) {
        return None;
    }
    // The cells next to one another are one link's, or it is not plain which
    // of them was pointed at.
    let mut cells = hit..hit + 1;
    while let Some(next) = cells.start.checked_sub(1).and_then(other) {
        if !same(&next) {
            return None;
        }
        cells.start -= 1;
    }
    while let Some(next) = Some(cells.end).filter(|&i| i < end).and_then(other) {
        if !same(&next) {
            return None;
        }
        cells.end += 1;
    }
    Some(WebLink { cells, web })
}

/// One written as plain text.
fn written(term: &Term<impl EventListener>, col: usize, row: usize, history_truncated: bool, own: &[String]) -> Option<WebLink> {
    let cols = term.columns();
    let rows = links::rows_of(term, row, history_truncated)?;
    // A cell another link has or that is not shown ends the text there.
    let line = links::line_text(term, rows.start * cols..rows.end * cols, row * cols + col, '\0')?;
    let (address, end) = address_at(&line.text, line.hit)?;
    let web = read(&line.text[address.clone()], own)?;
    let (start, end) = (line.cell(address.start), line.cell(end));
    let one_row = start / cols == (end - 1) / cols;
    // A program that draws the whole screen places each row itself: that two of
    // them are one text is only the terminal's guess.
    if (!one_row && term.mode().contains(TermMode::ALT_SCREEN)) || cut(term, start, end) {
        return None;
    }
    Some(WebLink { cells: start..line.cell(address.end), web })
}

/// The address around the byte `hit`, and where the text it stands in ends,
/// with the punctuation after it. None where what is there may be a part of
/// something longer.
fn address_at(text: &str, hit: usize) -> Option<(Range<usize>, usize)> {
    let mut from = 0;
    loop {
        let start = from + text[from..].char_indices().find(|&(i, _)| after_scheme(&text[from + i..]).is_some())?.0;
        if start > hit {
            return None;
        }
        let raw = &text[start..];
        let raw = &raw[..raw.find(ends).unwrap_or(raw.len())];
        let end = start + raw.len();
        if hit >= end {
            from = end;
            continue;
        }
        let joined = |c: char| c.is_alphanumeric() || "+-.:/@\\%&?#~$_\0".contains(c);
        if text[..start].ends_with(joined) || text[end..].starts_with('\0') || raw.contains(['|', '\u{2026}']) {
            return None;
        }
        let address = &raw[..links::before_closing(&text[..start], raw)];
        let address = address.trim_end_matches(trails);
        let rest = &raw[address.len()..];
        // Three dots stand for what was left out.
        if rest.contains("...") || !rest.chars().all(|c| trails(c) || matches!(c, ')' | ']')) {
            return None;
        }
        let address = start..start + address.len();
        return address.contains(&hit).then_some((address, end));
    }
}

/// What no address holds.
fn ends(c: char) -> bool {
    c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>' | '`') || frame(c)
}

/// Lines and blocks, which tables and boxes are drawn with.
fn frame(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{259f}')
}

/// The punctuation of the prose an address stands in.
fn trails(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*')
        || matches!(c, '\u{ab}' | '\u{bb}' | '\u{2018}'..='\u{201f}' | '\u{2039}' | '\u{203a}')
        || matches!(c, '\u{3001}' | '\u{3002}' | '\u{300d}' | '\u{300f}' | '\u{3011}' | '\u{ff01}' | '\u{ff09}' | '\u{ff0c}')
        || matches!(c, '\u{ff1a}' | '\u{ff1b}' | '\u{ff1f}')
}

/// Whether the text in the cells `start..end` may go on in the row below: it is
/// the last in its row or in its cell of a table, and there is something under
/// it. A CLI breaks a long address short of the edge, with nothing to tell it
/// from one that is over.
fn cut(term: &Term<impl EventListener>, start: usize, end: usize) -> bool {
    let cols = term.columns();
    let grid = term.grid();
    let row = (end - 1) / cols;
    let line = Line(row as i32 - grid.display_offset() as i32);
    let after = end - row * cols;
    let char_at = |line: Line, col: usize| {
        let cell = &grid[line][Column(col)];
        (!cell.flags.contains(Flags::WIDE_CHAR_SPACER)).then_some(cell.c)
    };
    let blank = |line: Line, col: usize| char_at(line, col) == Some(' ');
    let edge = |col: usize| char_at(line, col).is_some_and(|c| frame(c) || c == '|');
    if after < cols && !edge(after) {
        let goes_on = after + 1 < cols && !blank(line, after + 1) && !edge(after + 1);
        // A quote closed it, or the text goes on after one space.
        if !blank(line, after) || goes_on {
            return false;
        }
    }
    if line == term.bottommost_line() {
        return term.mode().contains(TermMode::ALT_SCREEN);
    }
    let first = start.saturating_sub(row * cols);
    let first = (0..first).rev().find(|&col| edge(col)).map_or(0, |col| col + 1);
    (first..after).any(|col| !blank(line + 1, col))
}

#[cfg(test)]
mod tests {
    use super::super::bench::replay;
    use super::*;
    use alacritty_terminal::event::VoidListener;

    const OWN: &[String] = &[];

    fn screen(raw: &str, cols: usize, rows: usize) -> Term<VoidListener> {
        replay(raw.as_bytes(), &[(0, cols, rows)])
    }

    /// What a click on the cell opens, and the cells underlined.
    fn on(term: &Term<VoidListener>, col: usize, row: usize) -> Option<(String, Range<usize>)> {
        let link = at(term, col, row, false, OWN)?;
        link.opens().map(|address| (address.as_str().to_owned(), link.cells.clone()))
    }

    fn osc8(params: &str, uri: &str, text: &str) -> String {
        format!("\x1b]8;{params};{uri}\x1b\\{text}\x1b]8;;\x1b\\")
    }

    #[test]
    fn a_web_link_opens_its_address_and_never_its_text() {
        let term = screen(&format!("see {} now", osc8("id=a", "https://example.org/a", "https://example.com/")), 60, 4);
        assert_eq!(on(&term, 6, 0), Some(("https://example.org/a".into(), 4..24)));
        assert_eq!(on(&term, 1, 0), None);
        for refused in ["javascript:alert(1)", "https://a@example.org/", "ftp://example.org/", "file://example.org/a", "https://"] {
            let term = screen(&osc8("", refused, "https://example.com/"), 60, 4);
            assert_eq!(at(&term, 3, 0, false, OWN), None, "{refused}");
        }
        let term = screen(&osc8("", "http://127.0.0.1:8080/", "https://example.com/"), 60, 4);
        assert_eq!(at(&term, 3, 0, false, OWN).unwrap().web, Web::Inside("http://127.0.0.1:8080/".into()));
    }

    /// As Claude Code and Codex draw an address cut by a table's cell: the
    /// first with an id, the second with none, which numbers each piece.
    #[test]
    fn a_web_link_cut_by_a_table_holds_the_whole_address() {
        let whole = "https://example.org/one/two/three";
        for params in ["id=a", ""] {
            let raw = format!("| {} | x\r\n| {} | y", osc8(params, whole, "https://example.org/on"), osc8(params, whole, "e/two/three"));
            let term = screen(&raw, 40, 4);
            assert_eq!(on(&term, 5, 0), Some((whole.into(), 2..24)), "{params}");
            assert_eq!(on(&term, 5, 1), Some((whole.into(), 42..53)), "{params}");
            let halves = format!("{}{}", osc8(params, whole, "https://example"), osc8(params, whole, ".org/"));
            assert_eq!(on(&screen(&halves, 40, 4), 5, 0), Some((whole.into(), 0..20)), "{params}");
        }
    }

    #[test]
    fn a_web_link_that_changes_over_its_cells_is_refused() {
        let (a, b) = ("https://example.org/a", "https://example.org/b");
        for (first, second) in [
            // Another address: with the same id, another one, or none.
            (osc8("id=a", a, "one"), osc8("id=a", b, "two")),
            (osc8("id=a", a, "one"), osc8("id=b", b, "two")),
            (osc8("", a, "one"), osc8("", b, "two")),
            // The same address with another id.
            (osc8("id=a", a, "one"), osc8("id=b", a, "two")),
            (osc8("id=a", a, "one"), osc8("", a, "two")),
        ] {
            let term = screen(&format!("{first}{second}"), 40, 4);
            for col in [1, 4] {
                assert_eq!(at(&term, col, 0, false, OWN), None, "{first}{second}");
            }
        }
        // Apart, two links are two, but one id has one address.
        let apart = |first: &str, second: &str| screen(&format!("{}\r\n\r\n{}", osc8(first, a, "one"), osc8(second, b, "two")), 40, 4);
        assert_eq!(on(&apart("id=a", "id=b"), 1, 0).unwrap().0, a);
        assert_eq!(on(&apart("id=a", "id=b"), 1, 2).unwrap().0, b);
        assert_eq!(on(&apart("id=a", "id=a"), 1, 0), None);
        assert_eq!(on(&apart("id=a", "id=a"), 1, 2), None);
    }

    /// The parser drops the parts past the sixteenth and says nothing.
    #[test]
    fn a_web_link_with_more_parts_than_the_parser_keeps_is_refused() {
        for (parts, whole) in [(12, true), (13, false), (14, false), (40, false)] {
            let uri = format!("https://example.org/?{}", "a;".repeat(parts));
            let found = on(&screen(&osc8("", &uri, "link"), 40, 4), 1, 0);
            assert_eq!(found.map(|(address, _)| address), whole.then_some(uri), "{parts}");
        }
    }

    #[test]
    fn a_web_address_in_plain_text_stands_apart_from_the_prose() {
        for (text, address) in [
            ("https://example.org/a", "https://example.org/a"),
            ("see https://example.org/a, then", "https://example.org/a"),
            ("(https://example.org/a).", "https://example.org/a"),
            ("[x](https://example.org/a(b)) c", "https://example.org/a(b)"),
            ("**https://example.org/a**", "https://example.org/a"),
            ("\"https://example.org/a\" b", "https://example.org/a"),
            ("<https://example.org/a> b", "https://example.org/a"),
            ("URL=https://example.org/?u=https://example.com/", "https://example.org/?u=https://example.com/"),
            ("\u{201c}https://example.org/a\u{201d}", "https://example.org/a"),
            ("https://example.org/a...b c", "https://example.org/a...b"),
        ] {
            let term = screen(text, 60, 4);
            let col = text.chars().position(|c| c == 'h').unwrap();
            let (found, cells) = on(&term, col + 9, 0).unwrap_or_else(|| panic!("{text}"));
            assert_eq!((found.as_str(), cells), (address, col..col + address.len()), "{text}");
        }
        let term = screen("https://example.org/a, https://example.com/b.", 60, 4);
        assert_eq!(on(&term, 30, 0).unwrap().0, "https://example.com/b");
        assert_eq!(on(&term, 21, 0), None, "the comma");
        assert_eq!(on(&term, 44, 0), None, "the period");
    }

    #[test]
    fn a_web_address_in_plain_text_that_is_a_part_of_something_is_refused() {
        for text in [
            "view-source:https://example.org/",
            "xhttps://example.org/",
            "git+https://example.org/",
            "https://user@example.org/",
            "https://example.org/a\\b",
            "https://example.org/a|b",
            // Cut short by whoever wrote it.
            "https://example.org/a\u{2026}",
            "https://example.org/a...",
            "(https://example.org/a)b",
        ] {
            let term = screen(text, 60, 4);
            let col = text.find("http").unwrap() + 9;
            assert_eq!(at(&term, col, 0, false, OWN), None, "{text}");
        }
        // Beside another link's cells, or hidden ones.
        for next in [osc8("", "https://example.com/", "x"), "\x1b[8mx\x1b[0m".to_owned()] {
            for text in [format!("https://example.org/a{next}"), format!("{next}https://example.org/a")] {
                assert_eq!(at(&screen(&text, 60, 4), 9, 0, false, OWN), None, "{text}");
            }
        }
    }

    #[test]
    fn a_web_address_wrapped_or_cut_in_plain_text_is_no_shorter_link() {
        let full = "\x1b[?1049h";
        for raw in [
            // Wrapped short of the edge, at it, and with an indent.
            "https://example.org/one\r\n/two".to_owned(),
            "https://example.org/one/two/th\r\nree".to_owned(),
            "  see https://example.org/one\r\n  /two".to_owned(),
            // In a table: with lines, with bars, and with none.
            "\u{2502} https://example.org/one \u{2502} b\r\n\u{2502} /two      \u{2502}".to_owned(),
            "| https://example.org/one | b\r\n| /two      |".to_owned(),
            "https://example.org/one   b\r\n/two".to_owned(),
            // Over the frame at its foot, which may hide the rest.
            "https://example.org/one\r\n\u{2500}\u{2500}\u{2500}".to_owned(),
            // By the terminal itself, on a screen a program draws whole.
            format!("{full}https://example.org/one/two/three"),
            // In the last row of such a screen.
            format!("{full}\x1b[4;1Hhttps://example.org/one"),
        ] {
            let term = screen(&raw, 30, 4);
            let row = if raw.contains("[4;1H") { 3 } else { 0 };
            assert_eq!(at(&term, 12, row, false, OWN), None, "{raw:?}");
        }
        for (raw, address) in [
            // The text goes on after it, or there is nothing below.
            ("https://example.org/one b\r\nc", "https://example.org/one"),
            ("https://example.org/one\r\n\r\nb", "https://example.org/one"),
            ("\x1b[?1049hhttps://example.org/one", "https://example.org/one"),
            // A terminal's own wrap, on a screen it scrolls.
            ("https://example.org/one/two/three b", "https://example.org/one/two/three"),
        ] {
            assert_eq!(on(&screen(raw, 30, 4), 12, 0).map(|(found, _)| found).as_deref(), Some(address), "{raw:?}");
        }
    }

    fn link(raw: &str) -> WebLink {
        WebLink { cells: 0..1, web: read(raw, OWN).unwrap() }
    }

    fn texts(shown: &Shown, offset: usize) -> Vec<String> {
        shown.lines(offset).into_iter().map(|line| line.text).collect()
    }

    /// Whatever the wheel shows of a long address, its site stays in sight.
    #[test]
    fn a_long_web_address_keeps_its_site_in_sight() {
        let long = link(&format!("https://example.org/{}end", "a/".repeat(500)));
        let shown = Shown::of(&long, (40, 6), false);
        assert!(shown.fits() && shown.last_offset() > 0);
        let mut read = String::new();
        for offset in 0..=shown.last_offset() {
            let lines = texts(&shown, offset);
            assert!(lines.len() <= 6 && lines.iter().all(|line| line.chars().count() <= 40));
            let head = ["Click to open in this PC's browser. Turn", "the wheel for all of the address:", "example.org"];
            assert_eq!(lines[..shown.head.len()], head);
            read.push_str(&lines[shown.head.len()]);
        }
        let read = read.replace('\u{2026}', "");
        assert!(long.opens().unwrap().as_str().starts_with(&read));
        assert!(texts(&shown, usize::MAX).concat().ends_with("/end"));

        let short = Shown::of(&link("https://example.org/a"), (60, 6), false);
        assert_eq!(texts(&short, 9), ["Click to open in this PC's browser:", "example.org", "https://example.org/a"]);
        let inside = Shown::of(&link("http://localhost:3000/"), (90, 6), true);
        let why = "Not opened: this address is inside this PC, its network or the environment:";
        assert_eq!(texts(&inside, 0), [why, "http://localhost:3000/"]);
    }

    /// At any width a site is on one row, or its cuts are marked and its end is
    /// on one.
    #[test]
    fn a_web_address_whose_name_is_made_to_be_cut_shows_whose_it_is() {
        for raw in [
            "https://github.com.evil.example/",
            "https://github.com.evil.example/github.com/login",
            "https://a.b.github.com.evil.example:81/",
        ] {
            let link = link(raw);
            let site = link.opens().unwrap().site();
            for cols in 1..80 {
                let shown = Shown::of(&link, (cols, 40), false);
                assert_eq!(shown.fits(), cols >= NARROWEST, "{cols}");
                if !shown.fits() {
                    continue;
                }
                let lines = texts(&shown, 0);
                assert!(lines.iter().all(|line| line.chars().count() <= cols), "{cols}: {lines:?}");
                if site.len() <= cols {
                    assert!(lines.contains(&site.to_owned()), "{cols}: {lines:?}");
                }
                let bare = |line: &&String| line.ends_with("github.com") || line.ends_with("github.com.");
                let forged = lines.iter().filter(bare).filter(|line| !line.starts_with('\u{2026}')).count();
                assert_eq!(forged, 0, "{cols}: {lines:?}");
            }
        }
    }

    /// On a host that many share the owner is named before the bold end.
    #[test]
    fn a_web_addresss_site_is_dimmed_only_within_the_address() {
        let link = link("https://somebody.pages.example.net/a");
        for cols in [NARROWEST, 60] {
            let shown = Shown::of(&link, (cols, 40), false);
            assert!(shown.head.iter().all(|row| !row.dimmed()) && shown.body.iter().all(Row::dimmed), "{cols}");
            let site: String = shown.head.iter().map(|row| row.text.replace('\u{2026}', "")).collect();
            assert!(site.ends_with("somebody.pages.example.net"), "{site}");
        }
    }

    #[test]
    fn a_web_address_whose_site_does_not_fit_is_not_readable() {
        // Too many rows for its site, too long a name for one, and too narrow.
        let many = link(&format!("https://{}example.org/", "abcdefg.".repeat(28)));
        let name = link(&format!("https://{}.example/", "a".repeat(40)));
        for (link, shape) in [(&many, (40, 6)), (&name, (40, 6)), (&link("https://a.example/"), (NARROWEST - 1, 40))] {
            assert!(!Shown::of(link, shape, false).fits());
            assert_eq!(texts(&Shown::of(link, shape, false), 3), ["Pane too small"]);
        }
        assert!(Shown::of(&many, (80, 6), false).fits() && Shown::of(&name, (50, 6), false).fits());
    }
}

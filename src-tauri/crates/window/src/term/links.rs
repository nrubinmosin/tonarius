//! File and folder references in the cells under the pointer. Hover parses the
//! grid and asks no disk, so it knows a folder only where the path is written
//! as one, with a separator at its end; a deliberate click asks the host what
//! is there. Paths follow the rules of the machine that holds the file, which
//! is not always the one that runs the window: an environment's are Linux
//! paths on Windows too.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, TermMode};
use gpui::Modifiers;
use std::ops::Range;

const MAX_CELLS: usize = 4096;
const MAX_PATH: usize = 4096;
const MAX_LINE_BYTES: usize = 4 * MAX_CELLS;
/// The endings that make a dotted name a site's: common on the web, and not
/// usual endings of files kept in projects. Left out for being a file's too:
/// `.rs`, `.md`, `.sh`, `.py`, `.pl`, `.zip`, `.mov`, `.app` (macOS bundles),
/// `.info` (`lcov.info`) and country codes (`README.de`). Three are in although
/// files have them: `.org` (Emacs) and `.dev` are among the common endings of
/// sites, and `.ai` sites are named in chats far more often than an
/// Illustrator file lies in a project.
const SITE_ENDINGS: [&str; 8] = ["ai", "com", "dev", "edu", "gov", "io", "net", "org"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Link {
    pub cells: Range<usize>,
    pub path: String,
    pub line: Option<u32>,
    /// Written as a folder's path.
    pub folder: bool,
}

/// What a path as text names.
#[derive(Debug, PartialEq, Eq)]
struct Target {
    path: String,
    line: Option<u32>,
    folder: bool,
}

/// The machine whose files a pane's paths name.
#[derive(Clone, Copy)]
pub(super) struct Machine<'a> {
    pub windows: bool,
    /// Whether a name or an id is that of the container the pane's session
    /// runs in.
    pub own_container: &'a dyn Fn(&str) -> bool,
}

impl Link {
    /// What a click does. `lists`: folders are listed in the viewer, not
    /// opened in the file manager.
    pub(super) fn preview_text(&self, lists: bool) -> String {
        let does = match (self.folder, self.line) {
            (true, _) if lists => "List folder",
            (true, _) => "Open folder",
            (false, Some(_)) => "File",
            (false, None) => "File or folder",
        };
        format!("{does}: {}", self.display_target())
    }

    pub(super) fn display_target(&self) -> String {
        let mut shown = String::new();
        for ch in self.path.chars() {
            // An ASCII spelling keeps even strong right-to-left characters
            // from changing the order in which the destination is displayed.
            if ch.is_ascii() {
                shown.extend(ch.escape_debug());
            } else {
                shown.extend(ch.escape_unicode());
            }
        }
        if let Some(line) = self.line {
            use std::fmt::Write as _;
            let _ = write!(shown, ":{line}");
        }
        shown
    }
}

pub(crate) fn modifier(mods: Modifiers) -> bool {
    if cfg!(target_os = "macos") { mods.platform } else { mods.control }
}

pub(super) fn at(
    term: &Term<impl EventListener>,
    col: usize,
    row: usize,
    folder: &str,
    history_truncated: bool,
    machine: Machine,
) -> Option<Link> {
    if col >= term.columns() || row >= term.screen_lines() {
        return None;
    }
    let cols = term.columns();
    let grid = term.grid();
    let offset = grid.display_offset() as i32;
    let cell = |i: usize| &grid[Line((i / cols) as i32 - offset)][Column(i % cols)];
    let rows = rows_of(term, row, history_truncated)?;
    let (start, end) = (rows.start * cols, rows.end * cols);
    let hit = row * cols + col;
    if cell(hit).flags.contains(Flags::HIDDEN) {
        return None;
    }
    if let Some(hyperlink) = cell(hit).hyperlink() {
        // Never the text it covers, which may name another file.
        let (path, folder) = address(hyperlink.uri(), machine.windows)?;
        let same = |i: usize| cell(i).hyperlink().is_some_and(|other| other.uri() == hyperlink.uri());
        let left = (start..hit).rev().take_while(|&i| same(i)).last().unwrap_or(hit);
        let right = (hit + 1..end).take_while(|&i| same(i)).last().unwrap_or(hit) + 1;
        return Some(Link { cells: left..right, path, line: None, folder });
    }

    let line = line_text(term, start..end, hit, ' ')?;
    let range = token_at(&line.text, line.hit)?;
    let cells = line.cell(range.start)..line.cell(range.end);
    let Target { path, line, folder } = target(&line.text[range], folder, machine)?;
    Some(Link { cells, path, line, folder })
}

/// The rows of the viewport whose text is one line with that of `row`. None
/// where the line may go on out of sight.
pub(super) fn rows_of(term: &Term<impl EventListener>, row: usize, history_truncated: bool) -> Option<Range<usize>> {
    let cols = term.columns();
    let grid = term.grid();
    let offset = grid.display_offset() as i32;
    let wraps = |r: usize| joins(term, Line(r as i32 - offset));
    let mut first = row;
    let mut last = row;
    while first > 0 && wraps(first - 1) {
        first -= 1;
        if (row - first + 1) * cols > MAX_CELLS {
            return None;
        }
    }
    while last + 1 < term.screen_lines() && wraps(last) {
        last += 1;
        if (last - first + 1) * cols > MAX_CELLS {
            return None;
        }
    }
    // Never turn a clipped suffix or prefix into a different valid path.
    let before = Line(first as i32 - offset - 1);
    let oldest = grid.topmost_line();
    let clipped_top = if before >= oldest {
        joins(term, before)
    } else {
        !term.mode().contains(TermMode::ALT_SCREEN) && (grid.history_size() >= super::parser::SCROLLBACK || history_truncated)
    };
    if clipped_top || wraps(last) {
        return None;
    }
    ((last + 1 - first) * cols <= MAX_CELLS).then_some(first..last + 1)
}

/// The text of a run of cells, and the cells its characters are in.
pub(super) struct LineText {
    pub text: String,
    /// The byte of `text` the pointer is on.
    pub hit: usize,
    /// Where each cell's character starts in `text`.
    positions: Vec<(usize, usize)>,
    end: usize,
}

impl LineText {
    /// The cell of the character that starts at `byte`, or the one after them
    /// all.
    pub fn cell(&self, byte: usize) -> usize {
        self.positions.binary_search_by_key(&byte, |&(b, _)| b).ok().map_or(self.end, |i| self.positions[i].1)
    }
}

/// `covered` stands for each cell that is hidden or has a link of its own.
pub(super) fn line_text(term: &Term<impl EventListener>, cells: Range<usize>, hit: usize, covered: char) -> Option<LineText> {
    let cols = term.columns();
    let grid = term.grid();
    let offset = grid.display_offset() as i32;
    let end = cells.end;
    let mut text = String::new();
    let mut positions: Vec<(usize, usize)> = Vec::new();
    let mut hit_byte = None;
    for i in cells {
        let c = &grid[Line((i / cols) as i32 - offset)][Column(i % cols)];
        if c.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        if i == hit {
            hit_byte = Some(if c.flags.contains(Flags::WIDE_CHAR_SPACER) { positions.last()?.0 } else { text.len() });
        }
        if c.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        positions.push((text.len(), i));
        if c.flags.contains(Flags::HIDDEN) || c.hyperlink().is_some() {
            text.push(covered);
            continue;
        }
        text.push(c.c);
        if let Some(marks) = c.zerowidth() {
            for &mark in marks {
                if text.len() + mark.len_utf8() > MAX_LINE_BYTES {
                    return None;
                }
                text.push(mark);
            }
        }
    }
    Some(LineText { text, hit: hit_byte?, positions, end })
}

/// Whether what `line` shows goes on in the line below. The mark for it alone
/// does not say so: Claude Code pads its rows with spaces to the edge and draws
/// the next without a line break, and scrolling leaves such marks on most of the
/// screen (docs/cli-compatibility.md). Two blanks in a row across the edge are
/// padding or an indent; one can be a space in a quoted path.
fn joins(term: &Term<impl EventListener>, line: Line) -> bool {
    let grid = term.grid();
    let last = &grid[line][term.last_column()];
    if !last.flags.contains(Flags::WRAPLINE) {
        return false;
    }
    let blank = |line: Line, col: usize| {
        let cell = &grid[line][Column(col)];
        cell.c == ' ' && !cell.flags.contains(Flags::WIDE_CHAR_SPACER)
    };
    // The cell a wide character left free at the edge is no blank of the text.
    let edge = term.columns() - usize::from(last.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER));
    let tail = (0..edge).rev().take(2).take_while(|&col| blank(line, col)).count();
    let below = line + 1;
    let head = if below <= term.bottommost_line() { (0..2).take_while(|&col| blank(below, col)).count() } else { 0 };
    tail + head < 2
}

/// The local file or folder an OSC 8 address names, and whether it is written
/// as a folder's. Claude Code writes the path of a Markdown link as it stands
/// there: a drive's, where the files are a Windows machine's, is taken as that
/// path.
fn address(uri: &str, windows: bool) -> Option<(String, bool)> {
    if !windows || Place::root(uri, windows).is_none() {
        return file_uri(uri, windows);
    }
    if uri.len() > MAX_PATH || uri.chars().any(char::is_control) {
        return None;
    }
    local_path(uri, "", windows)
}

/// Quoted paths can contain spaces. Paired quotes must start at a token
/// boundary so apostrophes inside ordinary names remain part of the name.
fn token_at(text: &str, hit: usize) -> Option<Range<usize>> {
    let delim = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '`' | '"' | '[' | ']' | '(' | ')' | '<' | '>' | '|');
    let mut at = 0;
    while at <= hit && at < text.len() {
        let tail = &text[at..];
        let ch = tail.chars().next()?;
        if matches!(ch, '`' | '"' | '\'')
            && let Some(stop) = tail[1..].find(ch)
        {
            let range = at + 1..at + 1 + stop;
            if range.contains(&hit) {
                return Some(range);
            }
            at = range.end + 1;
        } else if delim(ch) {
            at += ch.len_utf8();
        } else {
            // URI components can contain punctuation such as parentheses.
            let stop = if file_scheme(tail) {
                let stop = tail.find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '`' | '"' | '<' | '>'));
                before_closing(&text[..at], &tail[..stop.unwrap_or(tail.len())])
            } else {
                tail.find(delim).unwrap_or(tail.len())
            };
            let range = at..at + stop;
            if range.contains(&hit) {
                return Some(range);
            }
            at += stop;
        }
    }
    None
}

/// Where `uri` ends: before a bracket that closes one `before` it left open. A
/// pair of its own, or a bracket nothing opened, belongs to the name.
pub(super) fn before_closing(before: &str, uri: &str) -> usize {
    let mut outer = [0usize; 2];
    let mut inner = [0usize; 2];
    let kind = |c: char| usize::from(matches!(c, '[' | ']'));
    for c in before.chars() {
        match c {
            '(' | '[' => outer[kind(c)] += 1,
            ')' | ']' => outer[kind(c)] = outer[kind(c)].saturating_sub(1),
            _ => {}
        }
    }
    for (at, c) in uri.char_indices() {
        match c {
            '(' | '[' => inner[kind(c)] += 1,
            ')' | ']' if inner[kind(c)] > 0 => inner[kind(c)] -= 1,
            ')' | ']' if outer[kind(c)] > 0 => return at,
            _ => {}
        }
    }
    uri.len()
}

fn file_scheme(text: &str) -> bool {
    text.get(..7).is_some_and(|s| s.eq_ignore_ascii_case("file://"))
}

fn target(text: &str, folder: &str, machine: Machine) -> Option<Target> {
    let windows = machine.windows;
    if text.is_empty() || text.len() > MAX_PATH || text.chars().any(char::is_control) {
        return None;
    }
    if file_scheme(text) {
        let (path, folder) = file_uri(text, windows)?;
        return Some(Target { path, line: None, folder });
    }
    let (name, line) = location(text);
    if !looks_like_path(name) || site_address(name) {
        return None;
    }
    let (path, folder) = match in_container(name) {
        // Its files are Linux's, by an absolute path.
        Some((container, path)) => {
            if windows || !(machine.own_container)(container) {
                return None;
            }
            local_path(path, "", false)?
        }
        None => local_path(name, folder, windows)?,
    };
    Some(Target { path, line: line.filter(|_| !folder), folder })
}

/// `name:/absolute/path` taken apart, as docker and scp write a path in a
/// container or on another host. One letter is a drive's.
fn in_container(text: &str) -> Option<(&str, &str)> {
    let (name, path) = text.split_once(':')?;
    let drive = matches!(name.as_bytes(), [letter] if letter.is_ascii_alphabetic());
    (path.starts_with('/') && !drive && !name.contains(['/', '\\'])).then_some((name, path))
}

fn looks_like_path(name: &str) -> bool {
    if name.chars().all(|ch| ch.is_ascii_punctuation() || ch.is_whitespace()) {
        return false;
    }
    if name.contains(['/', '\\']) {
        return true;
    }
    // A dotted token alone can also be an email address or a version number.
    !name.contains('@')
        && name.rsplit_once('.').is_some_and(|(_, suffix)| !suffix.is_empty())
        && !name.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.')
}

/// A token that starts with a site's name is an address written without its
/// scheme: with a port, as a git remote (`git@example.com:user/repo.git`), as
/// a pattern (`*.example.com`), and in the punctuation of the prose around it.
/// A file or folder named like that is spelled `./name` or by its full path.
fn site_address(name: &str) -> bool {
    // Bold's asterisks, typographic quotes, dashes and the ellipsis.
    let around = |c: char| {
        matches!(
            c,
            '*' | '\'' | '\u{ab}' | '\u{bb}' | '\u{2013}' | '\u{2014}' | '\u{2018}'..='\u{201f}' | '\u{2026}' | '\u{2039}' | '\u{203a}'
        )
    };
    let first = name.split(['/', '?', '#']).next().unwrap_or(name);
    // A Windows path, whose names can hold an `@`.
    if first.contains('\\') {
        return false;
    }
    let mut host = first.trim_start_matches(around);
    // Not a dot of its own: `.com` is a dotfile.
    if first[..first.len() - host.len()].ends_with('*') {
        host = host.strip_prefix('.').unwrap_or(host);
    }
    host = host.split_once('@').map_or(host, |(_, host)| host);
    host = host.split_once(':').map_or(host, |(host, _)| host);
    host = host.trim_end_matches(|c| around(c) || matches!(c, '.' | ',' | ';' | '!'));
    host.rsplit_once('.').is_some_and(|(labels, ending)| {
        // A first label that ends in `file` is a build file's or its like, not
        // a site's: `Dockerfile.dev`, `Makefile.dev`, `Procfile.dev`.
        let file = labels.split('.').next().is_some_and(|first| first.to_ascii_lowercase().ends_with("file"));
        !file
            && SITE_ENDINGS.iter().any(|known| ending.eq_ignore_ascii_case(known))
            && labels.split('.').all(|label| !label.is_empty() && label.chars().all(|ch| ch.is_alphanumeric() || ch == '-'))
    })
}

/// An absolute path taken apart by the rules of the machine that holds it.
/// `std::path` knows only those of the machine this was built for.
struct Place {
    root: String,
    names: Vec<String>,
    windows: bool,
}

impl Place {
    fn separator(windows: bool) -> impl Fn(char) -> bool {
        move |c| c == '/' || (windows && c == '\\')
    }

    /// The length of the root an absolute path starts with.
    fn root(path: &str, windows: bool) -> Option<usize> {
        match path.as_bytes() {
            _ if network_name(path) => None,
            [letter, b':', b'/' | b'\\', ..] if windows => letter.is_ascii_alphabetic().then_some(3),
            [b'/', ..] if !windows => Some(1),
            _ => None,
        }
    }

    fn of(path: &str, windows: bool) -> Option<Self> {
        let start = Self::root(path, windows)?;
        let root = if windows { format!("{}\\", &path[..2]) } else { "/".to_owned() };
        let mut place = Self { root, names: Vec::new(), windows };
        place.enter(&path[start..])?;
        Some(place)
    }

    /// Goes down a relative path, never up. None for a name that is none on
    /// that machine: a colon on Windows opens a drive or a stream.
    fn enter(&mut self, path: &str) -> Option<()> {
        for name in path.split(Self::separator(self.windows)).filter(|name| !matches!(*name, "" | ".")) {
            if name == ".." || (self.windows && name.contains(':')) {
                return None;
            }
            self.names.push(name.to_owned());
        }
        Some(())
    }

    /// The path of a file: None for the root itself.
    fn text(self) -> Option<String> {
        (!self.names.is_empty()).then(|| self.folder_text())
    }

    /// The path of a folder, which the root is too.
    fn folder_text(self) -> String {
        let separator = if self.windows { "\\" } else { "/" };
        self.root + &self.names.join(separator)
    }

    fn written(self, as_folder: bool) -> Option<(String, bool)> {
        let path = if as_folder { Some(self.folder_text()) } else { self.text() };
        path.map(|path| (path, as_folder))
    }
}

/// The path `name` stands for, and whether it is written as a folder's.
fn local_path(name: &str, folder: &str, windows: bool) -> Option<(String, bool)> {
    if name.contains("://") || network_name(name) {
        return None;
    }
    let as_folder = name.ends_with(Place::separator(windows));
    if Place::root(name, windows).is_some() {
        return Place::of(name, windows)?.written(as_folder);
    }
    if name.starts_with(Place::separator(windows)) {
        return None;
    }
    let mut place = Place::of(folder, windows)?;
    place.enter(name)?;
    place.written(as_folder)
}

/// Resolve URL escaping and dot segments before the host's held walk. A
/// fragment never forms part of the name passed to the reader.
pub(crate) fn markdown_target(destination: &str, current: &str, windows: bool) -> Result<String, &'static str> {
    let bad = "This link has an invalid local file path.";
    let (name, fragment) = destination.split_once('#').map_or((destination, None), |(name, tail)| (name, Some(tail)));
    if name.is_empty() && fragment.is_some() {
        return Ok(current.to_owned());
    }
    if name.is_empty() || name.len() > MAX_PATH || name.contains(['?', '\\']) || name.chars().any(char::is_control) {
        return Err(bad);
    }
    let uri = file_scheme(name);
    let name = if uri { name[7..].strip_prefix('/').ok_or("File links cannot name a network authority.")? } else { name };
    if network_name(name) || (uri && name.starts_with('/')) {
        return Err("File links cannot name a network authority.");
    }
    let (mut place, rest) = if windows && let Some(root) = Place::root(name, windows) {
        (Place::of(&name[..root], windows).ok_or(bad)?, &name[root..])
    } else if !windows && (uri || name.starts_with('/')) {
        (Place::of("/", windows).ok_or(bad)?, name.strip_prefix('/').unwrap_or(name))
    } else if uri || name.starts_with('/') || name.contains(':') {
        return Err("Only local file URIs and paths open in the viewer.");
    } else {
        let mut place = Place::of(current, windows).ok_or(bad)?;
        place.names.pop().ok_or(bad)?;
        (place, name)
    };
    for part in rest.split('/') {
        match decode_component(part, windows).ok_or(bad)?.as_str() {
            "." => {}
            ".." if place.names.pop().is_none() => return Err("This link goes above the filesystem root."),
            ".." => {}
            name => place.names.push(name.to_owned()),
        }
    }
    place.text().ok_or(bad)
}

fn network_name(path: &str) -> bool {
    matches!(path.as_bytes(), [b'/' | b'\\', b'/' | b'\\', ..])
}

/// Read the original URI spelling, before a URL parser can fold dot
/// segments, turn a backslash into a separator, or normalize an authority.
fn file_uri(uri: &str, windows: bool) -> Option<(String, bool)> {
    if uri.len() > MAX_PATH || !uri.get(..8)?.eq_ignore_ascii_case("file:///") || uri.contains(['?', '#', '\\']) {
        return None;
    }
    // The slash before the path is a Linux path's own.
    let path = &uri[if windows { 8 } else { 7 }..];
    let root = Place::root(path, windows)?;
    let mut place = Place::of(&path[..root], windows)?;
    let rest = &path[root..];
    let as_folder = rest.is_empty() || rest.ends_with('/');
    if !rest.is_empty() {
        for part in rest.strip_suffix('/').unwrap_or(rest).split('/') {
            place.names.push(uri_component(part, windows)?);
        }
    }
    place.written(as_folder)
}

fn uri_component(part: &str, windows: bool) -> Option<String> {
    let decoded = decode_component(part, windows)?;
    (!matches!(decoded.as_str(), "." | "..")).then_some(decoded)
}

fn decode_component(part: &str, windows: bool) -> Option<String> {
    let mut bytes = part.bytes();
    let mut decoded = Vec::with_capacity(part.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hi = char::from(bytes.next()?).to_digit(16)?;
            let lo = char::from(bytes.next()?).to_digit(16)?;
            let byte = (hi * 16 + lo) as u8;
            if matches!(byte, b'/' | b'\\' | b':') {
                return None;
            }
            decoded.push(byte);
        } else {
            decoded.push(byte);
        }
    }
    let part = String::from_utf8(decoded).ok()?;
    if part.is_empty() || (windows && part.contains(':')) || part.chars().any(char::is_control) {
        return None;
    }
    Some(part)
}

fn location(text: &str) -> (&str, Option<u32>) {
    fn number(s: &str) -> Option<(&str, u32)> {
        let (head, end) = s.rsplit_once(':')?;
        let n = end.parse().ok()?;
        (n > 0 && !head.is_empty()).then_some((head, n))
    }
    match number(text) {
        Some((head, n)) => number(head).map_or((head, Some(n)), |(name, line)| (name, Some(line))),
        None => (text, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    const HERE: bool = cfg!(windows);

    fn target(text: &str, folder: &str) -> Option<(String, Option<u32>)> {
        on(text, folder, HERE)
    }

    fn machine(windows: bool) -> Machine<'static> {
        Machine { windows, own_container: &|_| false }
    }

    /// `target` with the files on a machine of that kind.
    fn on(text: &str, folder: &str, windows: bool) -> Option<(String, Option<u32>)> {
        super::target(text, folder, machine(windows)).map(|found| (found.path, found.line))
    }

    /// Whether `on` found a path written as a folder's.
    fn folder_on(text: &str, folder: &str, windows: bool) -> Option<(String, bool)> {
        super::target(text, folder, machine(windows)).map(|found| (found.path, found.folder))
    }

    fn seen(term: &Term<impl EventListener>, col: usize, row: usize, folder: &str, truncated: bool, windows: bool) -> Option<Link> {
        super::at(term, col, row, folder, truncated, machine(windows))
    }

    fn address(uri: &str, windows: bool) -> Option<String> {
        super::address(uri, windows).map(|(path, _)| path)
    }

    fn file_uri(uri: &str) -> Option<String> {
        super::file_uri(uri, HERE).map(|(path, _)| path)
    }

    fn at(term: &Term<impl EventListener>, col: usize, row: usize, folder: &str, truncated: bool) -> Option<Link> {
        seen(term, col, row, folder, truncated, HERE)
    }

    /// Whatever machine the window runs on, an environment's paths are read
    /// as Linux reads them and This PC's as this PC does.
    #[test]
    fn terminal_file_links_follow_the_rules_of_the_machine_with_the_file() {
        let linux = |text| on(text, "/home/agent/projects/site", false);
        let site = |name: &str| Some((format!("/home/agent/projects/site/{name}"), None));
        assert_eq!(linux("src/main.rs:19:3"), Some(("/home/agent/projects/site/src/main.rs".into(), Some(19))));
        assert_eq!(linux("./src//./main.rs"), site("src/main.rs"));
        assert_eq!(linux("/etc/hosts"), Some(("/etc/hosts".into(), None)));
        assert_eq!(linux("file:///home/agent/a%20b.txt"), Some(("/home/agent/a b.txt".into(), None)));
        // Names on Linux, and never a drive of This PC.
        assert_eq!(linux(r"C:\Windows\win.ini"), site(r"C:\Windows\win.ini"));
        assert_eq!(linux("C:/Windows/win.ini"), site("C:/Windows/win.ini"));
        assert_eq!(linux("file:///C:/Windows/win.ini"), Some(("/C:/Windows/win.ini".into(), None)));
        for refused in
            ["../notes.txt", "/work/../etc/hosts", "//server/share/a.txt", r"\\server\share\a.txt", "file://server/a.txt", "/", "/."]
        {
            assert_eq!(linux(refused), None, "{refused}");
        }
        for folder in ["", "projects", r"C:\work", "//server/share", "/work/../etc"] {
            assert_eq!(on("notes.txt", folder, false), None, "{folder}");
        }

        let windows = |text| on(text, r"C:\work", true).map(|(path, _)| path);
        assert_eq!(windows("src/main.rs").as_deref(), Some(r"C:\work\src\main.rs"));
        assert_eq!(windows("D:/notes.txt").as_deref(), Some(r"D:\notes.txt"));
        assert_eq!(windows("file:///D:/notes.txt").as_deref(), Some(r"D:\notes.txt"));
        for refused in ["/etc/hosts", r"\notes.txt", "D:notes.txt", "a.txt:stream", "file:///etc/hosts", r"..\notes.txt"] {
            assert_eq!(windows(refused), None, "{refused}");
        }
    }

    #[test]
    fn terminal_folder_links_are_told_by_the_separator_at_their_end() {
        let linux = |text| folder_on(text, "/work/site", false);
        let windows = |text| folder_on(text, r"C:\work", true);
        let folder = |path: &str| Some((path.to_owned(), true));
        for (text, path) in [
            ("src/", "/work/site/src"),
            ("src/term//", "/work/site/src/term"),
            ("/srv/data/", "/srv/data"),
            ("file:///srv/my%20data/", "/srv/my data"),
            ("file:///", "/"),
            // A line is a file's.
            ("src/:12", "/work/site/src"),
        ] {
            assert_eq!(linux(text), folder(path), "{text}");
            assert_eq!(on(text, "/work/site", false).unwrap().1, None, "{text}");
        }
        for (text, path) in
            [(r"src\", r"C:\work\src"), ("src/", r"C:\work\src"), (r"D:\", r"D:\"), ("D:/data/", r"D:\data"), ("file:///D:/", r"D:\")]
        {
            assert_eq!(windows(text), folder(path), "{text}");
        }
        // Without one, only the click finds out.
        assert_eq!(linux("src/term"), Some(("/work/site/src/term".into(), false)));
        assert_eq!(windows(r"D:\data"), Some((r"D:\data".into(), false)));
        for refused in
            ["../", "../docs/", "//server/share/", "file://server/share/", "https://example.org/docs/", "example.org/docs/", "a/../b/"]
        {
            assert_eq!(linux(refused), None, "{refused}");
            assert_eq!(windows(refused), None, "{refused}");
        }
        for refused in [r"\\server\share\", r"\\?\C:\work\", r"\\.\C:\", "/srv/", "D:", r"D:data\", r"D:\a:b\", "shell:/", "shell:startup/"]
        {
            assert_eq!(windows(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_link_says_what_its_click_does() {
        let link = |line, folder| Link { cells: 0..1, path: "/srv/a".into(), line, folder };
        assert_eq!(link(None, true).preview_text(false), "Open folder: /srv/a");
        assert_eq!(link(None, true).preview_text(true), "List folder: /srv/a");
        assert_eq!(link(Some(3), false).preview_text(true), "File: /srv/a:3");
        for lists in [false, true] {
            assert_eq!(link(None, false).preview_text(lists), "File or folder: /srv/a");
        }
    }

    /// As docker and scp write a path elsewhere: only of the container the
    /// session runs in, and never one beside the project.
    #[test]
    fn a_path_in_a_container_is_a_link_only_in_its_own_environment() {
        let id = "0123456789ab";
        let own = |name: &str| name == "shop" || name == id;
        let found = |text: &str, windows| {
            let folder = if windows { r"C:\work" } else { "/work" };
            super::target(text, folder, Machine { windows, own_container: &own }).map(|found| (found.path, found.line, found.folder))
        };
        for (text, path, line, folder) in [
            ("shop:/srv/app", "/srv/app", None, false),
            ("shop:/srv/app/", "/srv/app", None, true),
            ("shop:/", "/", None, true),
            ("0123456789ab:/srv/main.rs:12:5", "/srv/main.rs", Some(12), false),
        ] {
            assert_eq!(found(text, false), Some((path.into(), line, folder)), "{text}");
            // A session of This PC runs in no container.
            assert_eq!(found(text, true), None, "{text}");
        }
        for other in
            ["parser:/srv/app", "agent@shop:/srv/app", "ba9876543210:/srv/app", "main.rs:/srv", "shop:/srv/../etc", "shop://srv/a", ":/srv"]
        {
            assert_eq!(found(other, false), None, "{other}");
            assert_eq!(found(other, true), None, "{other}");
        }
        // Not of this form: a drive, a line, a colon further on.
        assert_eq!(found("C:/srv/app", true), Some((r"C:\srv\app".into(), None, false)));
        assert_eq!(found("C:/srv/app", false), Some(("/work/C:/srv/app".into(), None, false)));
        assert_eq!(found("file.rs:12:5", false), Some(("/work/file.rs".into(), Some(12), false)));
        assert_eq!(found("src/a:/b", false), Some(("/work/src/a:/b".into(), None, false)));
    }

    #[test]
    fn markdown_links_stay_on_the_machine_with_the_file() {
        let linux = |link| markdown_target(link, "/home/agent/projects/site/README.md", false);
        assert_eq!(linux("docs/a.md#top").unwrap(), "/home/agent/projects/site/docs/a.md");
        assert_eq!(linux("../notes.txt").unwrap(), "/home/agent/projects/notes.txt");
        assert_eq!(linux("/etc/hosts").unwrap(), "/etc/hosts");
        assert_eq!(linux("file:///etc/hosts").unwrap(), "/etc/hosts");
        assert_eq!(linux("#top").unwrap(), "/home/agent/projects/site/README.md");
        assert_eq!(linux("file:///C:/Windows/win.ini").unwrap(), "/C:/Windows/win.ini");
        for refused in [
            "C:/Windows/win.ini",
            r"C:\Windows\win.ini",
            "//server/share/a.txt",
            "file://server/a.txt",
            "https://example.com/a.txt",
            "../../../../../a.txt",
            "/",
            "docs/",
            "a%2fb.txt",
            "",
        ] {
            assert!(linux(refused).is_err(), "{refused}");
        }
        let windows = |link| markdown_target(link, r"C:\work\README.md", true);
        assert_eq!(windows("docs/a.md").unwrap(), r"C:\work\docs\a.md");
        assert_eq!(windows("D:/a.md").unwrap(), r"D:\a.md");
        assert!(windows("/etc/hosts").is_err() && windows("file:///etc/hosts").is_err());
    }

    #[test]
    fn terminal_file_links_require_a_path_like_token() {
        let cwd = if cfg!(windows) { r"C:\work\repo" } else { "/work/repo" };
        for (token, name, line) in [
            ("price.py", "price.py", None),
            (".env", ".env", None),
            ("README.md", "README.md", None),
            ("src/Makefile", "src/Makefile", None),
            (r"src\Makefile", r"src\Makefile", None),
            ("~/Makefile", "~/Makefile", None),
            ("price.py:5", "price.py", Some(5)),
            ("src/Makefile:19:3", "src/Makefile", Some(19)),
        ] {
            let expected: PathBuf = Path::new(cwd).join(name).components().collect();
            assert_eq!(target(token, cwd), Some((expected.into_os_string().into_string().unwrap(), line)), "{token}");
        }
        let absolute = if cfg!(windows) { r"C:\work\Makefile" } else { "/work/Makefile" };
        assert_eq!(target(absolute, cwd), Some((absolute.into(), None)));
        for token in [
            "price",
            "Makefile",
            "price.",
            "price:12",
            "Makefile:12:3",
            "!",
            "...",
            ".!?",
            "./_",
            "1.2",
            "1.2.3",
            "1.2.3:12:3",
            "https://example.com/file.rs",
            "ftp://example.com/file.rs",
            "dev@example.com",
            "mailto:dev@example.com",
        ] {
            assert_eq!(target(token, cwd), None, "{token}");
        }
    }

    #[test]
    fn terminal_file_links_leave_a_site_name_alone() {
        for (folder, windows) in [("/work/repo", false), (r"C:\work\repo", true)] {
            let found = |token| on(token, folder, windows);
            for token in [
                "example.org",
                "www.example.com",
                "Example.COM",
                "my-site.example.net",
                "example.io",
                "example.edu",
                "example.gov",
                "example.dev",
                "claude.ai",
                "logo.ai",
                "example.com?q=1",
                "example.org#top",
                "example.org:8080?q=1",
                "example.com/a/b",
                "example.com/user/repo",
                "example.com/a/page.html",
                "example.com/a?b=c",
                "EXAMPLE.ORG/README.md",
                "example.org:8080",
                "example.org:8080/a",
                "example.org:8080,",
                "example.org.",
                "example.org,",
                "example.org;",
                "example.org./a",
                "example.com/a/b.",
                "example.com/a.rs:12:3",
                // A git remote, as git push prints it.
                "github.com:user/repo.git",
                "git@github.com:user/repo.git",
                "git@github.com:user/repo.git.",
                "example.com:repo.git",
                "git@example.com/user/repo.git",
                // The punctuation of the prose around it.
                "**example.com**",
                "*example.com*,",
                "**example.com/a/b**",
                "**example.com:8080**",
                "**git@example.com:user/repo.git**",
                "\u{201c}example.com\u{201d}",
                "\u{201c}example.com\u{201d}.",
                "\u{201e}example.com\u{201c}",
                "\u{2018}example.com\u{2019}",
                "\u{ab}example.com\u{bb},",
                "example.com\u{2026}",
                "*.example.com",
                "**\u{201c}*.example.com\u{201d}**",
            ] {
                assert_eq!(found(token), None, "{token} windows={windows}");
            }
            for token in [
                "main.rs",
                "README.md",
                "run.sh",
                "a.py",
                "a.pl",
                "a.zip",
                "a.mov",
                "Dockerfile.dev",
                "Dockerfile.dev:12",
                "dockerfile.AI",
                "Containerfile.dev",
                "Procfile.dev",
                "Makefile.dev",
                "Caddyfile.dev",
                "Jenkinsfile.dev",
                "JENKINSFILE.DEV:3",
                "main.rs:19:3",
                "**src/main.rs**",
                ".example.com",
                "Sample.app/Contents/Info.plist",
                "lcov.info",
                "README.de",
                ".env",
                ".dev",
                ".app",
                ".com",
                "./example.com",
                "./example.com/a.txt",
                "src/example.com/a.txt",
                "my_site.com/a.txt",
            ] {
                assert!(found(token).is_some(), "{token} windows={windows}");
            }
        }
        let linux = |token| on(token, "/work/repo", false).map(|(path, _)| path);
        assert_eq!(linux("/srv/example.com").as_deref(), Some("/srv/example.com"));
        assert_eq!(linux("file:///srv/example.com").as_deref(), Some("/srv/example.com"));
        let windows = |token| on(token, r"C:\work\repo", true).map(|(path, _)| path);
        assert_eq!(windows(r".\example.com").as_deref(), Some(r"C:\work\repo\example.com"));
        assert_eq!(windows(r"example.com\a.txt").as_deref(), Some(r"C:\work\repo\example.com\a.txt"));
        assert_eq!(windows(r"E:\certs\admin@example.com").as_deref(), Some(r"E:\certs\admin@example.com"));
        assert_eq!(windows(r".\bob@example.org").as_deref(), Some(r"C:\work\repo\bob@example.org"));
        assert_eq!(windows("D:/example.com").as_deref(), Some(r"D:\example.com"));
        assert_eq!(windows("file:///D:/example.com").as_deref(), Some(r"D:\example.com"));
        // Parent traversal is refused, site name or not.
        assert_eq!(linux("../example.com"), None);
    }

    #[test]
    fn terminal_file_links_parse_location_quotes_and_file_urls() {
        let cwd = if cfg!(windows) { r"C:\work\repo" } else { "/work/repo" };
        let expected = Path::new(cwd).join("src").join("main.rs").to_str().unwrap().to_owned();
        assert_eq!(target("src/main.rs:19:3", cwd), Some((expected.clone(), Some(19))));
        let uri = if cfg!(windows) { "file:///C:/work/repo/src/main.rs" } else { "file:///work/repo/src/main.rs" };
        assert_eq!(target(uri, ""), Some((expected, None)));
        assert!(target("file://remote/share/file.rs", cwd).is_none());
        assert!(target("https://example.com/file.rs", cwd).is_none());
        let literal = if cfg!(windows) { "file:///C:/tmp/report(v2).txt" } else { "file:///tmp/report(v2).txt" };
        let text = format!("Edited {literal} today");
        for part in ["report", "(v2)", ".txt"] {
            let range = token_at(&text, text.find(part).unwrap()).unwrap();
            assert_eq!(&text[range.clone()], literal);
            let (path, line) = target(&text[range], cwd).unwrap();
            assert_eq!(Path::new(&path).file_name().unwrap(), "report(v2).txt");
            assert_eq!(line, None);
        }
        for token in ["src/main.rs:19:3", "`a path/main.rs:2`", "\"a path/main.rs:2\"", "(src/main.rs:19:3),"] {
            let text = format!("Edited {token} and more");
            let hit = text.find("main.rs").unwrap();
            let range = token_at(&text, hit).unwrap();
            assert!(text[range].ends_with(if token.contains("path") { "main.rs:2" } else { "main.rs:19:3" }));
        }
    }

    #[test]
    fn terminal_file_links_refuse_ambiguous_uri_and_network_bases() {
        let prefix = if cfg!(windows) { "file:///C:" } else { "file://" };
        for suffix in ["/x/%", "/x/%ax", "/x/%ff", "/x/%00", "/x/%2F", "/x/%5c", "/x/%3a", "/x/../a", "/x/./a", "/x/%2e%2e/a", "/x//a"] {
            assert!(file_uri(&format!("{prefix}{suffix}")).is_none(), "{suffix}");
        }
        for uri in ["file:////host/share", "file://host/share", "file://localhost/share", "https://example.com/a"] {
            assert!(file_uri(uri).is_none(), "{uri}");
        }
        if cfg!(windows) {
            assert!(file_uri("file:///C:/name:12").is_none());
        } else {
            assert_eq!(target("file:///tmp/name:12", ""), Some(("/tmp/name:12".into(), None)));
        }
        let literal = format!("{prefix}/notes.txt.");
        assert_eq!(token_at(&literal, literal.len() - 1), Some(0..literal.len()));
        let cwd = if cfg!(windows) { r"C:\work\repo" } else { "/work/repo" };
        assert!(target("link/../notes.txt", cwd).is_none());
        if cfg!(windows) {
            assert!(target(r"C:\work\D:\notes.txt", cwd).is_none());
            assert!(target(r"work\D:notes.txt", cwd).is_none());
        }
        for path in [r"\\server\share\notes.txt", "//server/share/notes.txt"] {
            assert!(target(path, cwd).is_none());
        }
        for base in [r"\\server\share", "//server/share", r"/\server/share"] {
            assert!(target("notes.txt", base).is_none());
        }
    }

    #[test]
    fn terminal_file_links_show_the_uri_target_as_safe_ascii() {
        let prefix = if cfg!(windows) { "file:///C:" } else { "file://" };
        let raw = format!("\x1b]8;;{prefix}/actual%20target%E2%80%AE%E2%80%8B.txt\x07harmless.txt\x1b]8;;\x07");
        let term = super::super::bench::replay(raw.as_bytes(), &[]);
        let link = at(&term, 1, 0, "", false).unwrap();
        assert!(link.path.contains("actual target\u{202e}\u{200b}.txt"));
        let shown = link.display_target();
        assert!(shown.is_ascii());
        assert!(shown.ends_with(r"actual target\u{202e}\u{200b}.txt"));
        assert!(!shown.contains("harmless"));
    }

    #[test]
    fn terminal_file_links_decline_lines_cut_at_either_viewport_edge() {
        // The second row's token looks like a path only because its prefix
        // scrolled off the top. While scrolled up, the same span is cut below.
        use alacritty_terminal::grid::Scroll;
        let raw = if cfg!(windows) { b"C:/abcderel.txt \r\n" } else { b"/abcdefg/x.txt  \r\n" };
        let folder = if cfg!(windows) { r"C:\work" } else { "/work" };
        let mut term = super::super::bench::replay(raw, &[(0, 8, 2)]);
        assert!(term.grid().history_size() > 0);
        assert!(at(&term, 2, 0, folder, false).is_none());
        let mut term_bottom = super::super::bench::replay(raw, &[(0, 8, 1)]);
        term_bottom.scroll_display(Scroll::Top);
        assert!(at(&term_bottom, 2, 0, folder, false).is_none());
        term.scroll_display(Scroll::Top);
        assert!(at(&term, 2, 0, folder, false).is_some());
    }

    #[test]
    fn terminal_file_links_decline_a_wrapped_suffix_after_history_eviction() {
        use super::super::parser::{Parser, SCROLLBACK};
        use alacritty_terminal::grid::Scroll;
        use alacritty_terminal::term::test::TermSize;
        use std::sync::atomic::Ordering;

        let (parser, _replies) = Parser::start(8, 2);
        parser.feed(format!("01234567keep.txt\r\n{}", "\r\n".repeat(SCROLLBACK)).as_bytes());
        parser.settle();
        let mut term = parser.term.lock();
        let folder = if cfg!(windows) { r"C:\work" } else { "/work" };
        term.scroll_display(Scroll::Top);
        assert_eq!(term.history_size(), SCROLLBACK);
        assert_eq!(term.grid()[term.topmost_line()][Column(0)].c, 'k');
        assert!(at(&term, 2, 0, folder, false).is_none());
        term.resize(TermSize::new(8, 3));
        term.scroll_display(Scroll::Top);
        assert!(term.history_size() < SCROLLBACK);
        assert!(at(&term, 2, 0, folder, false).is_some());
        assert!(parser.history_truncated.load(Ordering::Relaxed));
        assert!(at(&term, 2, 0, folder, true).is_none());
    }

    /// Claude Code 2.1.358 in a ConPTY, a long reply scrolled by one wheel
    /// notch: two of its repaints, 160 × 60, of an invented text.
    const PADDED: &[u8] = include_bytes!("../../../../fixtures/terminal/claude-2.1.358-scrolled-160-conpty.ansi");

    #[test]
    fn terminal_file_links_survive_rows_padded_to_the_edge() {
        let term = super::super::bench::replay(PADDED, &[(0, 160, 60)]);
        let row = |r: usize| -> String { (0..160).map(|c| term.grid()[Line(r as i32)][Column(c)].c).collect() };
        let marked = |r: usize| term.grid()[Line(r as i32)][Column(159)].flags.contains(Flags::WRAPLINE);
        let mut found = Vec::new();
        for r in 0..60 {
            let text = row(r);
            let Some(col) = text.find(r"E:\") else { continue };
            let path = text[col..].split(' ').next().unwrap();
            let marks = (0..r).rev().take_while(|&r| marked(r)).count() + (r..60).take_while(|&r| marked(r)).count();
            assert!((marks + 1) * 160 > MAX_CELLS, "row {r} is in no long run of marked rows");
            let link = seen(&term, col + 3, r, r"C:\work", false, true).unwrap_or_else(|| panic!("no link in row {r}: {text}"));
            assert_eq!((link.path.as_str(), link.cells), (path, r * 160 + col..r * 160 + col + path.len()));
            found.push(path.rsplit('\\').next().unwrap().to_owned());
        }
        assert_eq!(found, ["one.mp4", "one-av1-34f.mp4", "two.mp4", "two-av1-34f.mp4"]);
    }

    #[test]
    fn terminal_file_links_join_only_rows_whose_text_goes_on() {
        // 12 columns, each text written on without a line break.
        for (windows, root) in [(true, "C:/"), (false, "/w/")] {
            let link = |raw: &str, col, row| {
                let term = super::super::bench::replay(raw.as_bytes(), &[(0, 12, 6)]);
                seen(&term, col, row, if windows { r"D:\work" } else { "/work" }, false, windows).map(|link| link.path)
            };
            let path = |name: &str| Some(if windows { format!(r"C:\{}", name.replace('/', r"\")) } else { format!("/w/{name}") });
            for (raw, name) in [
                // Cut by the edge inside a name, over two rows and three.
                (format!("{root}abcdefghijk.txt"), "abcdefghijk.txt"),
                (format!("{root}abcdefgh/abcdefghijklm.txt"), "abcdefgh/abcdefghijklm.txt"),
                // A quoted path with its one space last in the row, then first.
                (format!("\"{root}abcdefg hi.txt\""), "abcdefg hi.txt"),
                (format!("\"{root}abcdefgh ij.txt\""), "abcdefgh ij.txt"),
                // The same beside a wide character: at the edge, and past it.
                (format!("\"{root}abcdef \u{6f22}.txt\""), "abcdef \u{6f22}.txt"),
                (format!("\"{root}abcdef\u{6f22} a.txt\""), "abcdef\u{6f22} a.txt"),
            ] {
                assert_eq!(link(&raw, 4, 0), path(name), "{raw}");
                assert_eq!(link(&raw, 1, 1), path(name), "{raw}, second row");
            }
            // It fills the row, and the next one begins with an indent.
            assert_eq!(link(&format!("{root}abcde.txt  then"), 4, 0), path("abcde.txt"));
            // An unpaired quote rows above takes no path below into its pair.
            assert_eq!(link(&format!("a \"b        {root}c.txt    a\" b"), 4, 1), path("c.txt"));
        }
    }

    #[test]
    fn terminal_file_links_are_not_clipped_by_a_padded_row() {
        use alacritty_terminal::grid::Scroll;
        // Row by row on 12 columns: padded, a path, padded, blank.
        let raw = "above       C:/one.txt  below       last";
        let mut term = super::super::bench::replay(raw.as_bytes(), &[(0, 12, 2)]);
        assert_eq!(term.history_size(), 2);
        term.scroll_display(Scroll::Delta(1));
        assert!(term.grid()[Line(-2)][Column(11)].flags.contains(Flags::WRAPLINE));
        assert_eq!(seen(&term, 3, 0, r"C:\work", false, true).unwrap().path, r"C:\one.txt");
        // Last in view, with the padded row below it out of sight.
        term.scroll_display(Scroll::Top);
        assert_eq!(seen(&term, 3, 1, r"C:\work", false, true).unwrap().path, r"C:\one.txt");
    }

    #[test]
    fn terminal_file_links_take_a_drive_path_as_an_address() {
        let link = |uri: &str, windows| {
            let raw = format!("\x1b]8;id=a;{uri}\x1b\\C:/other.txt\x1b]8;;\x1b\\");
            let term = super::super::bench::replay(raw.as_bytes(), &[]);
            seen(&term, 3, 0, if windows { r"C:\work" } else { "/work" }, false, windows)
        };
        for (uri, path) in [
            (r"E:\work\one.mp4", r"E:\work\one.mp4"),
            ("E:/work/one.mp4", r"E:\work\one.mp4"),
            ("e:\\work/my files\\\u{43e}\u{442}.txt", "e:\\work\\my files\\\u{43e}\u{442}.txt"),
            (r"E:\work\a%20b.txt", r"E:\work\a%20b.txt"),
            ("file:///E:/work/a%20b.txt", r"E:\work\a b.txt"),
        ] {
            let found = link(uri, true).unwrap_or_else(|| panic!("{uri}"));
            assert_eq!((found.path.as_str(), found.cells), (path, 0..12), "{uri}");
        }
        assert_eq!(link(r"E:\work\one.mp4", true).unwrap().preview_text(false), r"File or folder: E:\\work\\one.mp4");
        for (uri, path) in [(r"E:\", r"E:\"), (r"E:\work\", r"E:\work"), ("file:///E:/my%20work/", r"E:\my work"), ("file:///E:/", r"E:\")]
        {
            let found = link(uri, true).unwrap_or_else(|| panic!("{uri}"));
            assert_eq!((found.path.as_str(), found.folder), (path, true), "{uri}");
        }
        // Refused, and the text it covers, a path of its own, is no way out.
        for uri in [
            r"\\server\share\a.txt",
            "//server/share/a.txt",
            r"E:\work\..\a.txt",
            "E:/work/../a.txt",
            r"E:\work\a.txt:stream",
            r"E:\work\D:\a.txt",
            r"E:a.txt",
            "file:///E:/work//",
            "file:///E:/..",
            r"\work\a.txt",
            "/work/a.txt",
            r"\\?\E:\work\a.txt",
            "work/a.txt",
            "https://example.org/a.txt",
        ] {
            assert_eq!(link(uri, true), None, "{uri}");
        }
        assert_eq!(address("E:\\work\\a\u{85}.txt", true), None);
        assert_eq!(address(&format!(r"E:\{}", "a".repeat(MAX_PATH)), true), None);
        // The files of an environment are on no drive.
        for uri in [r"E:\work\one.mp4", "E:/work/one.mp4"] {
            assert_eq!(link(uri, false), None, "{uri}");
        }
        assert_eq!(link("file:///work/one.mp4", false).unwrap().path, "/work/one.mp4");
    }

    #[test]
    fn terminal_file_links_leave_out_the_bracket_around_an_address() {
        for (windows, root) in [(true, "file:///C:/tmp/"), (false, "file:///tmp/")] {
            for (before, name, after) in [
                ("uri (", "five.mp4", ")"),
                ("uri (", "five.mp4", ")."),
                ("(see ", "five.mp4", " or not)"),
                ("(see ", "five.mp4", ")"),
                ("[", "five.mp4", "]"),
                ("[(", "five.mp4", ")]"),
                ("(", "report(v2).txt", ")"),
                ("(", "a[1](2).txt", ")"),
                ("", "report(v2).txt", ""),
                ("(done) ", "a).txt", ""),
                ("", "a).txt", ""),
                ("[x] (", "a].txt", ")"),
            ] {
                let text = format!("{before}{root}{name}{after}");
                let range = token_at(&text, before.len() + root.len()).unwrap();
                assert_eq!(&text[range.clone()], format!("{root}{name}"), "{text}");
                let expected = if windows { format!(r"C:\tmp\{name}") } else { format!("/tmp/{name}") };
                assert_eq!(on(&text[range], "", windows), Some((expected, None)), "{text}");
            }
        }
        // The bracket itself is no part of the link.
        let text = "(file:///tmp/a.txt)";
        assert_eq!(token_at(text, text.len() - 1), None);
    }
}

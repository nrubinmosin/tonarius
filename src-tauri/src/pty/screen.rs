//! What a session's output shows: the screen replayed through a terminal
//! emulator, the composer on it and a person's draft there, the terminal
//! modes and window title the CLI set, and the key events Codex on Windows
//! takes typing as. With what a chat is described by (`SessionMeta`).

use super::start::without_note;
use super::{manager, now_ms, ActivityProbe, PtyManager, Session};
use crate::provider::Provider;
use serde::Serialize;
use std::collections::VecDeque;
use std::num::NonZeroU16;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tonarius_window::dto::{BacklogPart, MAX_REATTACHES};

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub name: Option<String>,
    /// Its lifecycle record's word (`activity::Life::status`): `busy`,
    /// `waiting`, `background` between turns with work of its own going on,
    /// `idle`. Until the record has one, the disk's: Claude Code's registry,
    /// Codex's `working` | `resting`.
    pub status: Option<String>,
    pub cwd: Option<String>,
    pub session_id: Option<String>,
    /// "auto" (AI-titled), "user" (renamed by hand) or "derived" (just the cwd
    /// folder name, which for a worktree session is meaningless noise).
    pub name_source: Option<String>,
    /// The model the session was last seen running, as its CLI records it:
    /// that of Claude Code's last answer, of Codex's last turn. None before
    /// the first. For show alone: nothing is started on it.
    pub model: Option<String>,
    /// The effort recorded beside that model, None where none is.
    pub effort: Option<String>,
    pub context: Option<f64>,
    pub context_tokens: Option<f64>,
    /// The model window reported by the CLI or estimated from its model ID.
    pub context_window: Option<f64>,
    /// Model for the compaction threshold, independent of usage.
    #[serde(skip)]
    pub context_model: Option<String>,
    /// The count usable for estimating tokens left, where it is current.
    #[serde(skip)]
    pub fresh_context_tokens: Option<f64>,
    pub context_auto_compact: bool,
    /// The tokens it can take in before its CLI compacts its context on its
    /// own, estimated (to_compact.rs); None where that is off or not known.
    pub context_to_compact: Option<u64>,
    /// The CLI's own title for the session: a rename, else the one it
    /// generated (Claude Code's `ai-title`, the same it puts on the terminal
    /// tab), else None.
    pub title: Option<String>,
    /// The title is a rename the user gave it in the CLI, not one the CLI
    /// came up with.
    pub title_renamed: bool,
    /// First real prompt of the session — the chat's title until the CLI
    /// comes up with one.
    pub first_prompt: Option<String>,
    /// A person left something typed and not sent in its composer.
    pub draft: bool,
    /// Sends and notices waiting for the composer (agents/held.rs `held_count`).
    pub held: usize,
    /// Messages are waiting and Tonarius cannot see the prompt they go into.
    pub prompt_hidden: bool,
    /// `prompt_hidden`, and why: the terminal shows another session of the
    /// CLI's, or their list (`shows_another`).
    pub another_shown: bool,
    /// Messages are waiting on a draft Tonarius cannot put aside: what the row says
    /// of it (`Stays::tip`).
    pub draft_stays: Option<&'static str>,
    /// The usage limit its last turn stopped on, in Tonarius's words
    /// (activity `limit_of`).
    pub limit: Option<String>,
    /// What its last report asks of its person (agents/question.rs): beside
    /// the status, which it does not change.
    pub question: Option<tonarius_window::dto::Question>,
}

/// A session's title as its CLI has it, and whether the user typed it.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CliTitle {
    pub title: String,
    pub renamed: bool,
}

/// A title has to be something a person can read. Both sources have handed us
/// strings that were not: a registry name made of the terminal's own cursor
/// and mouse reports, which is what a chat row read as for its first minutes.
/// Rejecting them here keeps that out of every place a title is shown.
pub fn sane_title(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty() && !t.chars().any(char::is_control)).then(|| t.to_string())
}

/// A prompt trimmed to a title: whitespace flattened, 48 characters. Slash
/// commands, replayed tool output and system reminders are not titles.
pub fn title_from_prompt(text: &str) -> Option<String> {
    let text = without_note(text).trim();
    if text.is_empty() || text.starts_with('<') || text.starts_with('/') {
        return None;
    }
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut title: String = flat.chars().take(48).collect();
    if flat.chars().count() > 48 {
        title.push('…');
    }
    sane_title(&title)
}

/// A terminal of this size with `bytes` drawn on it, no scrollback. vt100 wants
/// a size above zero; a pane not sized yet (0×0) is drawn as 1×1.
fn replay(bytes: &[u8], rows: u16, cols: u16) -> vt100::Parser {
    let at_least_one = |n: u16| NonZeroU16::new(n).unwrap_or(NonZeroU16::MIN);
    let mut parser = vt100::Parser::new(at_least_one(rows), at_least_one(cols), 0);
    parser.process(bytes);
    parser
}

/// A session's output: as much of the end of it as is kept (spawn.rs
/// `SCROLLBACK_CAP`), and how many bytes were ever written, what was trimmed
/// off the front included. That count is the output's generation: a screen
/// drawn from it (`Drawn`) is good for as long as it stands.
pub(super) struct Scrollback {
    pub(super) bytes: VecDeque<u8>,
    pub(super) written: u64,
    trimmed: Modes,
}

impl Scrollback {
    pub(super) fn with_capacity(n: usize) -> Self {
        Self { bytes: VecDeque::with_capacity(n), written: 0, trimmed: Modes::default() }
    }

    /// Track which screen the first retained byte belongs to. Leave a
    /// partial mode switch (at most 67 bytes) in the slack so the pane
    /// sees the whole switch even when the cut falls inside it.
    pub(super) fn trim(&mut self, n: usize) {
        // Never expand a split UTF-8 character into several replacements
        // at the head of the retained text. The cap has room for the lead
        // and at most two continuation bytes in the slack.
        let mut cut = n;
        while cut > 0 && n - cut < 3 && self.bytes.get(cut).is_some_and(|b| b & 0xc0 == 0x80) {
            cut -= 1;
        }
        let n = if self.bytes.get(cut).is_some_and(|b| (0xc2..=0xf4).contains(b)) { cut } else { n };
        let (a, b) = self.bytes.as_slices();
        let first = n.min(a.len());
        self.trimmed.feed(&a[..first]);
        self.trimmed.feed(&b[..n - first]);
        let keep = match self.trimmed.state {
            1 => 1,
            2 => 2,
            3 => 3 + self.trimmed.params.len(),
            _ => 0,
        };
        if keep > 0 {
            self.trimmed.state = 0;
        }
        self.bytes.drain(..n - keep);
    }

    /// The last `n` bytes kept (all of them when there are fewer), copied out
    /// as they lie: no `make_contiguous`, which moves the deque's two halves
    /// into one while the reader waits on the lock.
    pub(super) fn last(&self, n: usize) -> Vec<u8> {
        let n = n.min(self.bytes.len());
        let (a, b) = self.bytes.as_slices();
        let from_b = n.min(b.len());
        let mut out = Vec::with_capacity(n);
        out.extend_from_slice(&a[a.len() - (n - from_b)..]);
        out.extend_from_slice(&b[b.len() - from_b..]);
        out
    }

    /// Everything kept.
    pub(super) fn all(&self) -> Vec<u8> {
        self.last(self.bytes.len())
    }

    /// What is kept of the output before its byte `at` (`Sent::bytes`): all of
    /// it but the last `written - at` bytes.
    pub(super) fn before(&self, at: u64) -> Vec<u8> {
        let after = usize::try_from(self.written.saturating_sub(at)).unwrap_or(usize::MAX);
        let n = self.bytes.len().saturating_sub(after);
        let (a, b) = self.bytes.as_slices();
        let from_a = n.min(a.len());
        let mut out = Vec::with_capacity(n);
        out.extend_from_slice(&a[..from_a]);
        out.extend_from_slice(&b[..n - from_a]);
        out
    }
}

/// The byte position and screen are needed if this cut becomes the
/// beginning of the next replay. The window uses text offsets only.
#[derive(Clone, Copy)]
struct Cut {
    bytes: u64,
    alternate: bool,
    part: BacklogPart,
}

/// How far a session's output has gone out as `pty://output` (spawn.rs's
/// emitter), so a pane that attaches can be given the backlog up to an exact
/// place in the stream and then take the events from there on, none twice
/// and none missed: the bytes sent, in the scrollback's count, and the text
/// they went out as, in UTF-8 bytes, which each event's `offset` counts (a
/// byte that is not UTF-8 goes out as the three of U+FFFD); and the modes as
/// of the last byte sent, read off the same bytes.
#[derive(Default)]
pub(super) struct Sent {
    pub(super) bytes: u64,
    pub(super) text: u64,
    modes: Modes,
    pending: Option<Cut>,
    reattached: VecDeque<Cut>,
    replay_start: Option<Cut>,
}

impl Sent {
    /// `bytes` went out as `text_len` bytes of text: the offset in the text
    /// they start at.
    pub(super) fn took(&mut self, bytes: &[u8], text_len: usize) -> u64 {
        self.modes.feed(bytes);
        self.bytes += bytes.len() as u64;
        let at = self.text;
        self.text += text_len as u64;
        at
    }

    /// The escapes that put a terminal in the modes as of the last byte sent.
    pub(super) fn modes(&self) -> String {
        self.modes.replay()
    }

    /// Only a pane that reached the repaint nudge actually cleared its
    /// viewport. The snapshot's offset precedes any intervening output.
    pub(super) fn nudged(&mut self, end: u64) {
        let Some(cut) = self.pending.filter(|cut| cut.part.end == end) else { return };
        self.pending = None;
        if self.reattached.back().is_some_and(|last| last.part.end >= end) {
            return;
        }
        if self.reattached.len() == MAX_REATTACHES {
            // Without its viewport reset the oldest stretch would run
            // into the next repaint. Omit it from pane replay only.
            self.replay_start = self.reattached.pop_front();
        }
        self.reattached.push_back(cut);
    }
}

pub(super) struct Backlog {
    pub text: String,
    pub end: u64,
    pub modes: String,
    pub alternate: [bool; 2],
    pub parts: Vec<BacklogPart>,
}

/// A running session's output for a pane that attaches: what is kept of it
/// up to the last byte sent as an event, the text offset it ends at, and the
/// modes as of there. Taken under the scrollback's lock and then the sent
/// count's, the emitter's only one: the bytes sent are in the scrollback
/// by then (the reader keeps them before it hands them on), and nothing is
/// sent while it is taken.
pub(super) fn backlog_at(scrollback: &Mutex<Scrollback>, sent: &Mutex<Sent>, size: &Mutex<(u16, u16)>) -> Backlog {
    let sb = scrollback.lock().unwrap_or_else(|e| e.into_inner());
    let mut sent = sent.lock().unwrap_or_else(|e| e.into_inner());
    let (rows, cols) = *size.lock().unwrap_or_else(|e| e.into_inner());
    let bytes = sb.before(sent.bytes);
    let head = sent.bytes - bytes.len() as u64;
    let (start, screen) = match sent.replay_start {
        Some(cut) if cut.bytes > head => (cut.bytes, cut.alternate),
        _ => (head, sb.trimmed.alternate),
    };
    let alternate = [if start == sent.bytes { sent.modes.alternate } else { screen }, sent.modes.alternate];
    drop(sb);
    let end = sent.text;
    let modes = sent.modes();
    let last = BacklogPart { end, rows, cols };
    sent.pending = Some(Cut { bytes: sent.bytes, alternate: sent.modes.alternate, part: last });
    // Decide which cuts survived in raw bytes, before lossy conversion
    // changes the length of invalid input.
    let mut parts: Vec<_> = sent.reattached.iter().filter(|cut| cut.bytes > start).map(|cut| cut.part).collect();
    drop(sent);
    let text = String::from_utf8_lossy(&bytes[(start - head) as usize..]).into_owned();
    if parts.last().is_none_or(|part| part.end < end) {
        parts.push(last);
    }
    Backlog { text, end, modes, alternate, parts }
}

/// A session's screen as last drawn, kept by the output's generation and the
/// pty's size. Asked for again, it is caught up with only what was written
/// since; it is drawn anew from the whole scrollback when the size changed
/// (the replay draws the output at the size the pty has now) or when what
/// was written since has been trimmed off the scrollback already. Before it,
/// every look at a screen — a draft's, a prompt's, a dialog's, a cursor
/// query's — replayed up
/// to two megabytes of output through a fresh terminal. Caught up rather
/// than replayed, the terminal has also seen output from before where the
/// scrollback starts now, as a pane that stayed attached has; a TUI repaints
/// what it shows.
#[derive(Default)]
pub(super) struct Drawn {
    parser: Option<vt100::Parser>,
    /// vt100 does not track synchronized output. Read its boundaries from
    /// exactly the bytes drawn, even when a read splits an escape sequence.
    modes: Modes,
    /// The generation (`Scrollback::written`) it is drawn to.
    at: u64,
    size: (u16, u16),
    /// How many times it was drawn from the whole scrollback.
    #[cfg(test)]
    replays: u32,
}

#[cfg(test)]
impl Drawn {
    pub(super) fn replays(&self) -> u32 {
        self.replays
    }
}

/// `f` on the screen the output in `scrollback` draws at `size` now, through
/// the one kept in `drawn`. Lock order: `drawn`, then `scrollback`, which is
/// held only to copy out what the screen has not seen.
pub(super) fn drawn_screen<R>(
    drawn: &Mutex<Drawn>,
    scrollback: &Mutex<Scrollback>,
    size: (u16, u16),
    f: impl FnOnce(&vt100::Screen) -> R,
) -> R {
    drawn_with_modes(drawn, scrollback, size, |screen, _| f(screen))
}

fn drawn_with_modes<R>(
    drawn: &Mutex<Drawn>,
    scrollback: &Mutex<Scrollback>,
    size: (u16, u16),
    f: impl FnOnce(&vt100::Screen, &Modes) -> R,
) -> R {
    let mut d = drawn.lock().unwrap_or_else(|e| e.into_inner());
    let d = &mut *d;
    let (anew, bytes, written) = {
        let sb = scrollback.lock().unwrap_or_else(|e| e.into_inner());
        let behind = sb.written.checked_sub(d.at).and_then(|n| usize::try_from(n).ok());
        match behind.filter(|n| d.parser.is_some() && d.size == size && *n <= sb.bytes.len()) {
            Some(n) => (false, sb.last(n), sb.written),
            None => {
                d.modes = sb.trimmed.clone();
                (true, sb.all(), sb.written)
            }
        }
    };
    (d.at, d.size) = (written, size);
    let parser = match d.parser.take() {
        Some(mut p) if !anew => {
            p.process(&bytes);
            p
        }
        _ => {
            #[cfg(test)]
            {
                d.replays += 1;
            }
            replay(&bytes, size.0, size.1)
        }
    };
    d.modes.feed(&bytes);
    f(d.parser.insert(parser).screen(), &d.modes)
}

/// Replays raw pty output through a terminal emulator and returns the visible
/// screen as text, blank trailing lines dropped. The scrollback is capped
/// (SCROLLBACK_CAP), so a very long session starts mid-stream; a fullscreen
/// TUI repaints everything on each frame, so that costs nothing visible.
pub fn render_screen(bytes: &[u8], rows: u16, cols: u16) -> String {
    screen_text(replay(bytes, rows, cols).screen())
}

/// A screen as text, blank trailing lines dropped.
fn screen_text(screen: &vt100::Screen) -> String {
    let contents = screen.contents();
    let mut lines: Vec<&str> = contents.lines().map(str::trim_end).collect();
    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines.join("\n")
}

/// Codex reads key presses, not text. ConPTY makes a key press out of each
/// character it is given, on the console's keyboard layout, and a character
/// that layout has no key for reached Codex as nothing: on a Russian layout
/// `[ ] { } < > ' ` ~ @ # $ ^ & |` and typographic quotes and dashes all
/// vanished, from a person's typing and from `tonarius_session_send` alike. Given as
/// win32-input-mode key events (ConPTY is opened with WIN32_INPUT_MODE), every
/// character arrives as itself whatever the layout. Ctrl+<letter> is the same
/// story: ConPTY hands Codex the control byte and Codex asks the layout which
// lang-check: allow
/// letter that key is, so on a Russian one Ctrl+C came in as Ctrl+С — no
/// shortcut of its: a selection was dropped instead of copied. Sent as the
/// Latin letter with Ctrl held, it is Ctrl+C on any layout. The control bytes
/// of keys of their own (Backspace, Tab, Enter) and escape sequences — arrows,
/// focus and mouse reports, a cursor report — go through as they are. So does
/// a lone ESC, which may be half of something here: an Esc pressed is an event
/// before it comes this far (`key_event`).
pub(super) fn as_key_events(bytes: &[u8]) -> Vec<u8> {
    use std::fmt::Write as _;
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::with_capacity(bytes.len() * 24);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            out.push(c);
            match chars.next() {
                // CSI: parameters and intermediates up to the final byte.
                Some('[') => {
                    out.push('[');
                    for n in chars.by_ref() {
                        out.push(n);
                        if ('\x40'..='\x7e').contains(&n) {
                            break;
                        }
                    }
                }
                // SS3 (application cursor keys, F1-F4): one more character.
                Some('O') => {
                    out.push('O');
                    if let Some(n) = chars.next() {
                        out.push(n);
                    }
                }
                // Alt with a key.
                Some(n) => out.push(n),
                None => {}
            }
        } else if let Some(letter) = ctrl_letter(c) {
            // Vk;Sc;Uc;Kd;Cs;Rc with LEFT_CTRL_PRESSED. The real virtual key,
            // so a console still in processed input mode takes Ctrl+C as one.
            let vk = letter.to_ascii_uppercase() as u32;
            let uc = letter as u32;
            let _ = write!(out, "\x1b[{vk};0;{uc};1;8;1_\x1b[{vk};0;{uc};0;8;1_");
        } else if c < ' ' || c == '\x7f' {
            out.push(c);
        } else {
            let mut units = [0u16; 2];
            let units = c.encode_utf16(&mut units);
            // Vk;Sc;Uc;Kd;Cs;Rc — down, then up. The halves of a surrogate
            // pair go down only: Codex took the release of the first half for
            // the end of the character and dropped it.
            let pair = units.len() == 2;
            for u in units.iter() {
                let _ = write!(out, "\x1b[0;0;{u};1;0;1_");
                if !pair {
                    let _ = write!(out, "\x1b[0;0;{u};0;0;1_");
                }
            }
        }
    }
    out.into_bytes()
}

/// The key event for a key the pseudoconsole loses or takes for another once a
/// character has come in as one (`as_key_events`), down then up; None for any
/// other input. As Codex 0.180.0 read the bytes themselves then: Esc and
/// Alt+Backspace did not arrive, Ctrl+J was Ctrl+Enter, Ctrl+/ was Ctrl+Shift+-
/// and Ctrl+Space was Ctrl+Shift+2.
///
/// `data` is one whole write of a person's keys (`take_keys`). The window gives
/// each key a write of its own and no sequence more than one, and a paste holds
/// none of these bytes (its `term/keys.rs`), so a write that is ESC alone is the
/// Esc key. Nothing else is asked: not a terminal's answer, not text of
/// Tonarius's, whose line breaks Codex takes as they are among its characters.
pub(super) fn key_event(data: &[u8]) -> Option<&'static [u8]> {
    // Vk;Sc;Uc;Kd;Cs;Rc, with LEFT_ALT_PRESSED (2) or LEFT_CTRL_PRESSED (8). The
    // key of `/` differs from layout to layout: its character says it.
    Some(match data {
        b"\x1b" => b"\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_",
        b"\n" => b"\x1b[74;36;10;1;8;1_\x1b[74;36;10;0;8;1_",
        b"\x1b\x7f" => b"\x1b[8;14;8;1;2;1_\x1b[8;14;8;0;2;1_",
        b"\x1f" => b"\x1b[0;0;47;1;8;1_\x1b[0;0;47;0;8;1_",
        b"\0" => b"\x1b[32;57;32;1;8;1_\x1b[32;57;32;0;8;1_",
        _ => return None,
    })
}

/// The letter a terminal's Ctrl+<letter> byte stands for, except the bytes that
/// are keys of their own: Backspace, Tab, Ctrl+J and Enter.
fn ctrl_letter(c: char) -> Option<char> {
    match c {
        '\x08' | '\t' | '\n' | '\r' => None,
        '\x01'..='\x1a' => Some((b'a' + c as u8 - 1) as char),
        _ => None,
    }
}

/// Set in the draft state when the last character typed was a backslash.
const DRAFT_BACKSLASH: u64 = 1 << 63;
/// Set in the draft state inside a bracketed paste, which may span writes:
/// its Enters are text it pastes, not sends.
const DRAFT_PASTE: u64 = 1 << 62;
/// The state's flags, apart from the count.
pub(super) const DRAFT_FLAGS: u64 = DRAFT_BACKSLASH | DRAFT_PASTE;
/// How long after a key the screen may still not show it: until then the
/// keys' word on a draft stands (see `has_draft`).
const DRAFT_SETTLE_MS: u64 = 1_500;
/// How long after the key for the editor the CLI may still show its prompt as
/// if it had not been pressed: until then the key's word stands.
const EDITOR_SETTLE_MS: u64 = 10_000;
/// How long after a key the CLI may still show the composer from before it. For
/// a key that typed, though output has come since: that may have been on its way
/// already. For any other, with none come: an arrow may draw nothing.
const DRAWN_SETTLE_MS: u64 = 10_000;
/// The same for a key that typed, with no output since: for as long as the CLI
/// was looked at and silent, and only where all that was typed may be commands
/// of Claude Code's vim mode (`VIM_COMMANDS`).
const MUTE_SETTLE_MS: u64 = 60_000;
/// The commonest commands of that mode that draw nothing on an empty composer
/// (2.1.358): no message is to wait for good on one. Nearly every other command
/// draws nothing either, but with those let in most short words would pass.
const VIM_COMMANDS: &str = "hjklwbexd0$";
/// Two looks further apart than this say nothing of the time between them: the
/// PC may have slept.
const LOOKS_APART_MS: u64 = 30_000;

/// What the keys say of how far the screen can be believed about the composer
/// (`Session::draft_shown`).
#[derive(Default)]
pub(super) struct Keyed {
    /// When the person last pressed a key, one that types nothing included
    /// (`any_key`): Up, Tab or Esc may put text in with none counted.
    at_ms: u64,
    /// `Scrollback::written` at that key: only output past it can show what the
    /// key did.
    key_at: u64,
    /// The same when a key last added to the count.
    typed_at: u64,
    /// The composer has been seen with text in it since.
    shown: bool,
    /// What it typed went somewhere else, as into a dialog: no composer was up
    /// when it came, or at two looks since with nothing drawn between them, so
    /// that a repaint half way is not taken for one.
    elsewhere: bool,
    /// The last look found no composer, on the screen drawn to here.
    none_at: Option<u64>,
    /// `Scrollback::written` when Tonarius last typed something.
    tonarius_at: u64,
    /// The same when the person last pressed Ctrl+S, which puts a draft aside.
    stash_at: Option<u64>,
    /// That was their last key.
    stash_last: bool,
    /// Their last key was Ctrl+X, which begins a chord (`chord_over`).
    chord: bool,
    /// All counted since the composer was last seen empty may be commands of
    /// vim mode.
    commands: bool,
    /// When the person last pressed Left, which on an empty composer opens the
    /// CLI's list of agents (`agents_view`; Codex's Command Center): what is
    /// drawn next may still be of the chat, with that list on its way. None
    /// once it has shown.
    view_due: Option<u64>,
    /// The CLI's list of agents came up over the chat's composer, which a Left
    /// opens it from only while that is empty; it, or a session opened from it,
    /// was there at the last look.
    behind: bool,
    /// Where the person's keys went, while `behind`.
    way: Way,
    /// How long the looks since the last key have covered, the last one's time.
    looked: (u64, u64),
    /// How many texts of Tonarius's went in, or were on their way in as the
    /// write failed (`PtyManager::pasted`).
    pub(super) pastes: u32,
    /// Tonarius's own text, left in the composer with its Enter missed, and what
    /// the composer showed of it.
    left: Option<(String, String)>,
    /// There may be text in the composer: a key has come since it was seen
    /// empty, or Tonarius's own was left there.
    possible: bool,
    /// Tonarius's own text went into the composer with no key since, and may be
    /// what stands there, or is about to.
    ours: bool,
    /// The log has it that the count and the screen disagree.
    told: bool,
    /// The composer shows text that may be the CLI's own or a person's, and the
    /// log has it.
    unsure: bool,
    /// The last look found the caret nowhere (`Caret::Away`), on the screen drawn
    /// to here.
    away_at: Option<u64>,
    /// The composer was last seen empty with a draft put aside: that comes back
    /// with no key pressed.
    aside: bool,
    /// Why the draft in the composer stays there and holds messages, as the log
    /// has it.
    stays: Option<Stays>,
    /// The text a Ctrl+S of Tonarius's left as it was, and how many did.
    in_vain: Option<(String, u8)>,
    /// A Ctrl+S has told the composer's text to be the CLI's own
    /// (`not_a_draft`), which is good for one text of Tonarius's.
    proved: bool,
}

/// Where the person's keys went since the CLI's list of agents came up over the
/// chat, by the keys and the looks at what is shown (`Keyed::behind`).
#[derive(Clone, Copy, Default, PartialEq)]
enum Way {
    /// To the list, or the session opened from it: that still showed after them,
    /// or they only move about there.
    There,
    /// The last one, an Enter or an Esc, may have brought the chat back.
    Back,
    /// Not known: some may have gone into the chat's composer.
    #[default]
    Unknown,
}

/// How many times Ctrl+S is pressed on a text it leaves as it is, until the
/// person presses a key or the text changes.
const STASH_TRIES: u8 = 3;

/// Why a draft stays in the composer and holds Tonarius's text (`draft_stays`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stays {
    /// One is put aside already, and the CLI keeps one.
    Aside,
    /// The screen does not show the composer, or not whole.
    Unread,
    /// Ctrl+S did nothing to it.
    InVain,
}

impl Stays {
    /// For the log.
    fn why(self) -> &'static str {
        match self {
            Stays::Aside => "a draft is put aside already, and the composer has text",
            Stays::Unread => "the composer has a draft and cannot be read",
            Stays::InVain => "Ctrl+S did not put the draft in the composer aside",
        }
    }

    /// For the row's balloon. With one aside it may be the CLI's own text that
    /// stands there, which nobody can clear.
    fn tip(self) -> &'static str {
        match self {
            Stays::Aside => "A draft is put aside already, so Tonarius leaves the composer as it is. They go in after your next prompt.",
            Stays::Unread | Stays::InVain => STAYS_TIP,
        }
    }
}

/// What the row says of a draft that stays, Codex's too, which has no key to put
/// one aside.
pub(super) const STAYS_TIP: &str = "Tonarius cannot put this draft aside. Send or clear it, and they go in.";

impl Keyed {
    /// A person's key, `data`, at `now`; one that `typed` adds to the count,
    /// with the output at `written`.
    pub(super) fn key(&mut self, now: u64, data: &str, typed: bool, written: u64) {
        (self.at_ms, self.key_at, self.possible, self.ours) = (now, written, true, false);
        (self.looked, self.left) = ((0, now), None);
        (self.stays, self.in_vain) = (None, None);
        (self.stash_last, self.chord) = (data.ends_with('\x13'), data.ends_with('\x18'));
        if data.contains('\x13') {
            self.stash_at = Some(written);
        }
        if ["\x1b[D", "\x1bOD"].iter().any(|left| data.contains(*left)) {
            self.view_due = Some(now);
        }
        self.way = match (self.way, data) {
            // The one that may open the list.
            (_, "\x1b[D" | "\x1bOD") if !self.behind => Way::There,
            (Way::There, "\x1b[A" | "\x1bOA" | "\x1b[B" | "\x1bOB" | "\x1b[D" | "\x1bOD") => Way::There,
            (Way::There, "\r" | "\x1b") => Way::Back,
            _ => Way::Unknown,
        };
        if typed {
            self.commands &= data.chars().all(|c| VIM_COMMANDS.contains(c));
            (self.typed_at, self.shown) = (written, false);
            self.elsewhere = self.none_at == Some(written);
        }
    }

    /// A look finds the list of agents, or another session, on a screen drawn to
    /// `drawn_to`; `typed` says that characters are counted.
    fn in_view(&mut self, typed: bool, drawn_to: u64, now: u64) {
        self.behind |= self.view_due.is_some() && !typed;
        // Up still, once the last key is drawn and done with: they all went there.
        if now.saturating_sub(self.at_ms) >= DRAFT_SETTLE_MS && self.shows_key(drawn_to, now) {
            self.way = Way::There;
        }
    }

    /// A look finds the chat's composer. Whether it is just back from there and as
    /// empty as it was left: no key since can have put anything into it.
    fn back(&mut self) -> bool {
        std::mem::take(&mut self.behind) && self.way != Way::Unknown
    }

    /// A look at `now`, for `mute`.
    fn look(&mut self, now: u64) {
        let (covered, last) = self.looked;
        let since = now.saturating_sub(last);
        self.looked = (covered + if since > LOOKS_APART_MS { 0 } else { since }, last.max(now));
    }

    /// Whether the last key is long gone, with no output from a CLI that runs.
    fn mute(&self) -> bool {
        self.looked.0 >= MUTE_SETTLE_MS
    }

    /// Whether a screen drawn to `drawn_to` can show what the last key did, one
    /// that types nothing too.
    fn shows_key(&self, drawn_to: u64, now: u64) -> bool {
        drawn_to > self.key_at || now.saturating_sub(self.at_ms) >= DRAWN_SETTLE_MS
    }

    /// The same of that key and of all typed before it.
    fn shows_last(&self, drawn_to: u64, now: u64) -> bool {
        self.shows_key(drawn_to, now) && (drawn_to > self.typed_at || (self.commands && self.mute()))
    }

    /// Whether Tonarius's Ctrl+S meets the composer that screen shows: nothing the
    /// person or Tonarius typed, a Ctrl+S least of all, is still to be drawn.
    pub(super) fn may_stash(&self, drawn_to: u64, now: u64) -> bool {
        self.shows_key(drawn_to, now)
            && (drawn_to > self.typed_at || self.mute())
            && self.shows_tonarius(drawn_to)
            && self.stash_at.is_none_or(|at| drawn_to > at)
            && self.chord_over(drawn_to, now)
    }

    /// Whether no chord waits for its second key. Claude Code (2.1.358) gives up
    /// on one 3 s after Ctrl+X, and says so on the screen; until then a Ctrl+S
    /// makes it "send now", and sends the draft. A CLI that draws nothing may not
    /// have read the first key yet.
    fn chord_over(&self, drawn_to: u64, now: u64) -> bool {
        !self.chord || self.mute() || (drawn_to > self.key_at && now.saturating_sub(self.at_ms) >= DRAWN_SETTLE_MS)
    }

    /// Whether the person's last key put a draft aside, on a screen drawn since.
    fn put_aside(&self, drawn_to: u64) -> bool {
        self.stash_last && drawn_to > self.key_at
    }

    /// Whether it can show what Tonarius typed last.
    pub(super) fn shows_tonarius(&self, drawn_to: u64) -> bool {
        drawn_to > self.tonarius_at
    }

    pub(super) fn leave(&mut self, left: Option<(String, String)>) {
        self.left = left;
    }

    pub(super) fn left(&self) -> Option<&(String, String)> {
        self.left.as_ref()
    }

    /// Tonarius types something, with the output at `written`. That uses up what a
    /// Ctrl+S told: a CLI that had stalled may put a draft aside after all, and
    /// bring it back once Tonarius's text is sent.
    pub(super) fn tonarius(&mut self, written: u64) {
        self.tonarius_at = written;
        self.possible |= std::mem::take(&mut self.proved);
    }

    pub(super) fn ours(&mut self, ours: bool) {
        self.ours = ours;
    }

    #[cfg(test)]
    pub(super) fn key_at(&mut self, at: u64) {
        if self.at_ms > 0 {
            (self.at_ms, self.looked) = (at, (0, at));
            self.view_due = self.view_due.map(|_| at);
        }
    }
}

/// What a CLI's composer holds, read off its screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composer {
    /// What is typed in it, blank lines and the edges trimmed; empty when
    /// nothing is. A placeholder, drawn dim, is not text.
    pub text: String,
    /// Claude Code holds a draft put aside with Ctrl+S, and says so above
    /// the composer until it is back: another Ctrl+S on text would replace
    /// it.
    pub stashed: bool,
    pub caret: Caret,
}

impl Composer {
    /// Nothing of a person's in it for all the screen says: empty, or text that
    /// may be the CLI's own.
    pub(crate) fn may_be_bare(&self) -> bool {
        self.text.is_empty() || self.caret == Caret::First
    }

    /// The text, where it may have been typed or pasted with nothing done to it
    /// since: that has the caret after it, never before.
    pub(crate) fn typed(&self) -> Option<&str> {
        (self.caret != Caret::First).then_some(self.text.as_str())
    }
}

/// Where the caret stands in text that Claude Code draws without color. With
/// NO_COLOR its own placeholder or suggestion looks like typed text, and nothing
/// else on the screen tells.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Caret {
    /// The text is a person's, or Tonarius's: the caret is seen elsewhere in it, or
    /// the CLI draws in color, and its own would have a look.
    #[default]
    Typed,
    /// Before all of it, as over the CLI's own: it may be either.
    First,
    /// Elsewhere in it by a cursor that does not show: a draft in a pane without
    /// the focus, or a frame half drawn.
    Hidden,
    /// Not in the composer, and it does not show: a frame half drawn, which says
    /// nothing.
    Away,
}

/// The composer on a session's screen, read where the cursor is: both CLIs
/// put the terminal's cursor at the caret. Its first row starts with the
/// prompt mark — Claude Code's `❯` under a rule, Codex's `›` (`»` at Ultra),
/// which it draws dim in the conversation. The frame or padding below
/// the input separates it from the footer.
/// None with the cursor hidden or anywhere else: a dialog, a picker, a mode
/// with a mark of its own (`!`), a screen not drawn yet.
#[cfg(test)]
pub fn read_composer(bytes: &[u8], rows: u16, cols: u16, provider: Provider) -> Option<Composer> {
    let mut modes = Modes::default();
    modes.feed(bytes);
    composer_on(replay(bytes, rows, cols).screen(), rows, cols, provider, &modes)
}

/// Whether Claude Code shows its agents view (2.1.358: Left on an empty
/// composer): the sessions it runs, and under them a composer of its own, where
/// a prompt sent starts a new session in the background. That is no prompt of
/// this chat, with text in it or not. Told by the placeholder in that composer,
/// cut short in a narrow pane, by its words and the caret alone where NO_COLOR
/// leaves it no look of its own; or, with text there, by the footer under it; or by
/// the terminal's title, "1 awaiting input · claude agents", which another takes
/// the place of as the view goes. A chat may have such a name, so the title
/// says nothing over an empty composer without that placeholder. Codex's
/// (0.180.0) needs no telling: it stands beside the chat, or in a narrow pane in
/// its place, and no composer reads there (`composer_on`).
fn agents_view(screen: &vt100::Screen, rows: u16, cols: u16, provider: Provider, modes: &Modes) -> bool {
    if provider != Provider::Claude {
        return false;
    }
    let titled = modes.title.as_deref().is_some_and(agents_title);
    let first = |r: u16| screen.cell(r, 0).map_or("", |c| c.contents());
    let Some(top) = (1..rows).rev().find(|&r| first(r) == "❯" && first(r - 1) == "─") else { return titled };
    let end = (top + 1..rows).find(|&r| first(r) == "─").unwrap_or(rows);
    let text = |rows: std::ops::Range<u16>, from: u16| -> String {
        rows.flat_map(|r| (from..cols).filter_map(move |c| screen.cell(r, c))).map(|c| c.contents()).collect()
    };
    let solid = |s: String| s.split_whitespace().collect::<String>();
    let (words, placeholder) = (solid(text(top..end, 2)), claude_placeholder(screen, top, end, cols));
    let its_own = words.trim_end_matches('…');
    ((placeholder || caret(screen, top, end, cols) == Caret::First)
        && its_own.starts_with("describe")
        && "describeataskforanewsession".starts_with(its_own))
        || (end..rows).any(|r| solid(text(r..r + 1, 0)).contains("·entertocreate"))
        || (titled && !placeholder && !words.is_empty())
}

/// Whether a title is the agents view's: how many sessions wait, work and so
/// on, then its name. The name alone may as well be a chat's.
fn agents_title(title: &str) -> bool {
    title
        .strip_suffix(" · claude agents")
        .is_some_and(|counts| counts.split(" · ").all(|one| one.starts_with(|c: char| c.is_ascii_digit())))
}

/// `read_composer` of a screen drawn already.
fn composer_on(screen: &vt100::Screen, rows: u16, cols: u16, provider: Provider, modes: &Modes) -> Option<Composer> {
    if screen.hide_cursor()
        || (provider == Provider::Codex && modes.synchronized)
        || editor_open(screen, rows, cols, provider, modes)
        || agents_view(screen, rows, cols, provider, modes)
    {
        return None;
    }
    let (cursor, column) = screen.cursor_position();
    let first = |r: u16| screen.cell(r, 0).map_or("", |c| c.contents());
    let rule = |r: u16| first(r) == "─";
    let blank = |r: u16| (0..cols).all(|c| screen.cell(r, c).is_none_or(|x| x.contents().trim().is_empty()));
    let top = (0..=cursor).rev().find(|&r| match provider {
        Provider::Claude => first(r) == "❯",
        Provider::Codex => matches!(first(r), "›" | "»"),
    })?;
    let end = match provider {
        Provider::Claude => {
            if top == 0 || !rule(top - 1) {
                return None;
            }
            // A pane too short for the rule under it ends with the composer.
            (top + 1..rows).find(|&r| rule(r)).unwrap_or(rows)
        }
        Provider::Codex => {
            let mark = screen.cell(top, 0)?;
            let ultra = first(top) == "»";
            if mark.dim() || (ultra && !mark.bold()) {
                return None;
            }
            // 0.177.4 frames the composer with rules. The footer follows
            // immediately, and a blank line inside the rules is still input.
            // An older "─ Worked for ..." divider is not a frame.
            // Codex can leave the last column or two blank.
            let full_rule = |r| {
                let run = (0..cols).find(|&c| screen.cell(r, c).is_none_or(|x| x.contents() != "─")).unwrap_or(cols);
                run > 0 && cols - run <= 2 && (run..cols).all(|c| screen.cell(r, c).is_some_and(|x| x.contents().trim().is_empty()))
            };
            let framed = top > 0 && full_rule(top - 1);
            // Only older primary-screen `›` prompts can stand alone.
            let strict = ultra || screen.alternate_screen() || modes.alternate;
            if !framed && strict {
                // 0.178.0 can paint the composer instead of drawing rules.
                // Its bold mark sits one row inside the block. Follow the
                // fill down the left margin across blank lines in a draft.
                if top == 0 || !mark.bold() || column < 2 || !blank(top - 1) {
                    return None;
                }
                let bg = mark.bgcolor();
                let end = if bg == vt100::Color::Default {
                    (top + 1..rows).find(|&r| rule(r) || blank(r))?
                } else {
                    let same = |r| screen.cell(r, 0).is_some_and(|cell| cell.bgcolor() == bg);
                    if !same(top - 1) {
                        return None;
                    }
                    (top + 1..rows).find(|&r| !same(r)).unwrap_or(rows) - 1
                };
                if end <= top || !blank(end) || !codex_padded_input(screen, top, end, cols, ultra) {
                    return None;
                }
                end
            } else {
                let end = (top + 1..rows).find(|&r| rule(r) || (!framed && blank(r))).unwrap_or(rows);
                if strict && (end == rows || !full_rule(end)) {
                    return None;
                }
                // Codex marks hidden lines at the top and bottom of the
                // input. Dropping these dim cells could leave a blank draft.
                let indicator =
                    |row, arrow: &str| (2..cols).filter_map(|c| screen.cell(row, c)).any(|cell| cell.dim() && cell.contents() == arrow);
                if framed && (indicator(top, "↑") || indicator(end - 1, "↓")) {
                    return None;
                }
                end
            }
        }
    };
    if cursor >= end {
        return None;
    }
    let lines = input_rows(screen, top, end, cols);
    // Claude Code's placeholder, its first letter under the caret, and drawn
    // gray rather than dim by some themes: nothing typed.
    let lines = if provider == Provider::Claude && claude_placeholder(screen, top, end, cols) && cursor == top {
        lines.iter().map(|_| String::new()).collect()
    } else {
        lines
    };
    let claude = provider == Provider::Claude;
    let text = lines.join("\n").trim().to_string();
    let caret = if claude { caret_in(&text, screen, top, end, cols) } else { Caret::default() };
    Some(Composer { text, stashed: claude && claude_stashed(screen, top, cols), caret })
}

/// `Composer::caret` of Claude Code's `text`.
fn caret_in(text: &str, screen: &vt100::Screen, top: u16, end: u16, cols: u16) -> Caret {
    if text.is_empty() || !plain_rule(screen, top) {
        Caret::default()
    } else {
        caret(screen, top, end, cols)
    }
}

/// Whether the rule over Claude Code's composer, whose first row is `top`, is in
/// the default color: every theme gives it one, and NO_COLOR takes it (2.1.358).
fn plain_rule(screen: &vt100::Screen, top: u16) -> bool {
    let rule = top.checked_sub(1).and_then(|r| screen.cell(r, 0));
    rule.is_some_and(|c| !c.dim() && c.fgcolor() == vt100::Color::Default)
}

/// Where the caret of Claude Code's composer, rows `top` to `end`, stands: at the
/// terminal's cursor; or, with that hidden, at the one cell drawn in reverse,
/// which NO_COLOR leaves as it is. A pane without the focus has none on Linux, and
/// there the cursor, hidden, is where it would be once a frame is whole (2.1.358).
fn caret(screen: &vt100::Screen, top: u16, end: u16, cols: u16) -> Caret {
    let mut carets = (top..end)
        .flat_map(|r| (0..cols).map(move |c| (r, c)))
        .filter(|&(r, c)| screen.cell(r, c).is_some_and(|cell| cell.inverse() && !cell.is_wide_continuation()));
    let (cursor, hidden, drawn) = (screen.cursor_position(), screen.hide_cursor(), carets.next());
    let at = if hidden { drawn.unwrap_or(cursor) } else { cursor };
    if at == (top, 2) && drawn.is_none_or(|first| first == at) && carets.next().is_none() {
        Caret::First
    } else if !hidden || drawn.is_some() {
        Caret::Typed
    } else if (top..end).contains(&cursor.0) {
        Caret::Hidden
    } else {
        Caret::Away
    }
}

/// Whether Claude Code says over its composer, whose first row is `top`, that
/// it holds a draft put aside.
fn claude_stashed(screen: &vt100::Screen, top: u16, cols: u16) -> bool {
    (top.saturating_sub(3)..top.saturating_sub(1)).any(|r| {
        // A note's look: dim, or in a gray of its own where the theme
        // draws it so rather than dim (seen live on 2.1.330).
        let note = |c: &vt100::Cell| c.dim() || c.fgcolor() != vt100::Color::Default;
        let text = |notes_only: bool| -> String {
            (0..cols)
                .filter_map(|c| screen.cell(r, c))
                .map(|c| if c.has_contents() && (!notes_only || note(c)) { c.contents() } else { " " })
                .collect()
        };
        let row = text(false);
        // 2.1.330 on: `draft stashed`, drawn as a note, alone or after
        // the row's other notes. Its look tells it from a line of the
        // conversation in the default color that ends in those words.
        let dim = text(true);
        // The mark that stays up to 2.1.325, or the word the stash
        // first flashes.
        dim.trim_end().ends_with("draft stashed")
            || dim.contains("draft stashed · ")
            || row.trim_end().ends_with("› stashed")
            || row.contains("stashed · ")
            || (r + 2 == top && at_the_right(&row, "draft stashed"))
    })
}

/// Whether `row` ends in `note` where Claude Code puts its notes: against the
/// right edge, alone or after another. That tells the mark with NO_COLOR, which
/// takes its look: a draft put aside and not seen would be lost to the next.
fn at_the_right(row: &str, note: &str) -> bool {
    let shown = row.trim_end();
    row.chars().count() - shown.chars().count() <= 3
        && shown.strip_suffix(note).is_some_and(|before| before.is_empty() || before.ends_with("  ") || before.ends_with(" · "))
}

/// The rows of a composer's input, past the prompt mark. What is drawn dim is not
/// typed.
fn input_rows(screen: &vt100::Screen, top: u16, end: u16, cols: u16) -> Vec<String> {
    let row = |r: u16| -> String {
        (2..cols)
            .filter_map(|c| screen.cell(r, c))
            .filter(|c| !c.dim() && !c.is_wide_continuation())
            .map(|c| if c.has_contents() { c.contents() } else { " " })
            .collect()
    };
    (top..end).map(|r| row(r).trim_end().to_string()).collect()
}

/// What stands in the composer of a chat nobody may be looking at: as
/// `composer_on` reads it, or Claude Code's with the cursor hidden, found as
/// `at_empty_prompt` finds it. None in the middle of a repaint, where a row
/// may be cleared and not yet drawn.
fn composer_seen_on(screen: &vt100::Screen, rows: u16, cols: u16, provider: Provider, modes: &Modes) -> Option<Composer> {
    if modes.synchronized {
        return None;
    }
    if let Some(c) = composer_on(screen, rows, cols, provider, modes) {
        return Some(c);
    }
    if provider != Provider::Claude
        || !screen.hide_cursor()
        || editor_open(screen, rows, cols, provider, modes)
        || agents_view(screen, rows, cols, provider, modes)
    {
        return None;
    }
    let first = |r: u16| screen.cell(r, 0).map_or("", |c| c.contents());
    let top = (1..rows).rev().find(|&r| first(r) == "❯").filter(|&r| first(r - 1) == "─")?;
    let end = (top + 1..rows).find(|&r| first(r) == "─").unwrap_or(rows);
    let text = if claude_placeholder(screen, top, end, cols) {
        String::new()
    } else {
        input_rows(screen, top, end, cols).join("\n").trim().to_string()
    };
    let caret = caret_in(&text, screen, top, end, cols);
    Some(Composer { text, stashed: claude_stashed(screen, top, cols), caret })
}

/// Whether the screen shows the CLI at its prompt with nothing in it, for a chat
/// nobody may be looking at. `read_composer` goes by the cursor, and that says
/// nothing here: Claude Code asks to be told of the focus (`?1004`) and until it
/// has it keeps the terminal's cursor hidden, drawing a caret of its own, as
/// in a helper no pane has ever shown (2.1.358 on Linux keeps it hidden with the
/// focus too). So its composer is also the last `❯` on
/// screen, under a rule and with a rule or the screen's end below it, nothing but
/// a placeholder after it. A dialog's `❯` picks a line with words on it.
#[cfg(test)]
pub fn at_empty_prompt(bytes: &[u8], rows: u16, cols: u16, provider: Provider) -> bool {
    let mut modes = Modes::default();
    modes.feed(bytes);
    at_empty_prompt_on(replay(bytes, rows, cols).screen(), rows, cols, provider, &modes)
}

/// `at_empty_prompt` of a screen drawn already.
fn at_empty_prompt_on(screen: &vt100::Screen, rows: u16, cols: u16, provider: Provider, modes: &Modes) -> bool {
    if let Some(c) = composer_on(screen, rows, cols, provider, modes) {
        return c.text.is_empty();
    }
    if provider != Provider::Claude || editor_open(screen, rows, cols, provider, modes) || agents_view(screen, rows, cols, provider, modes)
    {
        return false;
    }
    let first = |r: u16| screen.cell(r, 0).map_or("", |c| c.contents());
    let rule = |r: u16| first(r) == "─";
    let Some(top) = (0..rows).rev().find(|&r| first(r) == "❯") else { return false };
    let nothing = |r: u16, from: u16| (from..cols).filter_map(|c| screen.cell(r, c)).all(|c| c.dim() || c.contents().trim().is_empty());
    // In a narrow pane its placeholder wraps onto the rows under it: up to
    // the rule under the composer, or the screen's end where a short pane has
    // no room for one, nothing but that placeholder.
    let below = (top + 1..rows).find(|&r| rule(r)).unwrap_or(rows);
    // A pane so short its first row is the composer has no room for the rule
    // over it either: an empty mark there, nothing under it, is the prompt.
    let over = top == 0 || rule(top - 1);
    over && (claude_placeholder(screen, top, below, cols) || (nothing(top, 1) && (top + 1..below).all(|r| nothing(r, 0))))
}

/// What a look at the screen finds of the composer (`Session::draft_shown`).
struct Look {
    composer: Option<Composer>,
    /// The composer is empty, in a pane too short for all of it.
    at_prompt: bool,
    /// The CLI's agents view has the screen (`agents_view`).
    view: bool,
    /// The CLI is in the middle of a repaint.
    repaint: bool,
    /// The screen is drawn at least to here (`Scrollback::written`).
    drawn_to: u64,
}

/// What a CLI that has begun no turn yet shows (`at_start_on`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AtStart {
    /// A prompt of the CLI's own that waits for a key: folder trust, a review
    /// of hooks, a sign-in, a theme to pick.
    Held,
    /// Its composer.
    Prompt,
    /// Neither: not drawn yet, or at work.
    #[default]
    Neither,
}

/// How many rows at the end of a start-up prompt may hold the keys it takes:
/// the longest wraps onto three in a quarter of the board, and one more may
/// stand under them.
const KEYS_ROWS: usize = 4;

/// Words of each prompt a CLI starts with, in lower case: of its options as
/// well as its heading, which a short pane has scrolled away. Those not seen
/// live are from the CLI's binary (docs/cli-compatibility.md).
fn start_prompts(provider: Provider) -> &'static [&'static str] {
    match provider {
        Provider::Claude => &[
            "trust this folder",
            "choose the text style",
            "ctrl+t to disable",
            "select login method",
            "claude account with subscription",
            "anthropic console account",
            "settings error",
            "fix with claude",
            "exit and fix manually",
            "continue without these settings",
            "new mcp server",
            "using this mcp server",
            "select any you wish to enable",
            "allow external claude.md file imports",
            "disable external imports",
            "yes, i accept",
            "do you want to use this api key",
            "managed settings require approval",
            "yes, i trust these settings",
        ],
        Provider::Codex => &[
            "hooks need review",
            "trust all and continue",
            "continue without trusting",
            "trust this folder?",
            "trust and continue",
            "choose how you want to use codex",
            "sign in with chatgpt",
            "sign in with device code",
            "try new model",
            "use existing model",
            "update now",
            "skip until next version",
        ],
    }
}

/// Where a CLI stands before its first turn, of which it leaves no other
/// word. Its composer is found as anywhere (`composer_on`). A prompt it starts
/// with has words of one Tonarius knows (`start_prompts`), and names the keys it
/// takes, Enter or Esc among them, at the end of its screen (`KEYS_ROWS`), or,
/// as Claude Code's choice of a sign-in does, is a numbered list with the
/// cursor on a line of it. Any other screen is not known: a composer a new
/// version draws otherwise has keys in its footer too. None in the middle of a
/// repaint, which says nothing either way.
///
/// The keys are looked for in the last rows that are together, not in the last
/// alone: in a narrow pane they wrap, and Claude Code's folder trust has a row
/// of the folder's path under them.
fn at_start_on(screen: &vt100::Screen, rows: u16, cols: u16, provider: Provider, modes: &Modes) -> Option<AtStart> {
    if modes.synchronized {
        return None;
    }
    let text = screen_text(screen);
    // A turn whose hook was lost, its rollout not found yet.
    if text.contains("esc to interrupt") {
        return Some(AtStart::Neither);
    }
    if at_empty_prompt_on(screen, rows, cols, provider, modes) || composer_on(screen, rows, cols, provider, modes).is_some() {
        return Some(AtStart::Prompt);
    }
    // Claude Code's with text in it and the cursor hidden, as in a pane
    // without the focus: its mark right under the rule over it. No line of a
    // prompt it starts with stands there, and what the text says is no prompt.
    let first = |r: u16| screen.cell(r, 0).map_or("", |c| c.contents());
    if provider == Provider::Claude && (0..rows).rev().find(|&r| first(r) == "❯").is_some_and(|r| r > 0 && first(r - 1) == "─") {
        return Some(AtStart::Prompt);
    }
    let mut end = text.lines().rev().take_while(|row| !row.trim().is_empty()).take(KEYS_ROWS);
    let names_key = |row: &str| row.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|word| matches!(word, "enter" | "esc"));
    let keys = end.any(names_key);
    let picked = |row: &str| {
        let option = row.trim_start().strip_prefix('❯').map(str::trim_start).unwrap_or("");
        option.split_once(". ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    };
    let list = provider == Provider::Claude && text.lines().any(picked);
    // In a narrow pane they wrap.
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let known = start_prompts(provider).iter().any(|prompt| words.contains(prompt));
    Some(if known && (keys || list) { AtStart::Held } else { AtStart::Neither })
}

/// A dim scroll arrow can stand over a draft that is out of view. Trust
/// only visible input or a dim placeholder with the caret at its start: any
/// words and no arrow, as Codex has more than one. A history search leaves the
/// placeholder in place and has the cursor in the footer.
/// Ultra's mark needs evidence on its own row on either screen.
fn codex_padded_input(screen: &vt100::Screen, top: u16, end: u16, cols: u16, ultra: bool) -> bool {
    let input = |r| (2..cols).filter_map(|c| screen.cell(r, c)).any(|cell| !cell.dim() && !cell.contents().trim().is_empty());
    if input(top) || (!ultra && (top + 1..end).any(input)) {
        return true;
    }
    if end != top + 1 || screen.cursor_position() != (top, 2) {
        return false;
    }
    let rest: String = (2..cols).filter_map(|c| screen.cell(top, c)).map(|c| if c.has_contents() { c.contents() } else { " " }).collect();
    rest.contains(char::is_alphabetic) && !rest.contains(['↑', '↓'])
}

/// Dim, or in a plain gray: how Claude Code draws what is not the person's
/// text. A light theme's placeholder is gray and not dim. What a person types
/// is in the default color, a command or a word it knows in a hue.
fn muted(cell: &vt100::Cell) -> bool {
    use vt100::Color;
    cell.dim()
        || match cell.fgcolor() {
            Color::Rgb(r, g, b) => r.max(g).max(b) - r.min(g).min(b) <= 8,
            Color::Idx(i) => i == 8 || i >= 232,
            Color::Default => false,
        }
}

/// Whether Claude Code's composer, rows `top` to `end` of `screen`, shows a
/// placeholder. Told by its look, as its words change with the version and with
/// what the chat has just done (`Try "…"`, `Once fixed, send a message`): all
/// of it `muted`, wrapped rows too, but for the letter under the caret, which
/// is drawn in reverse and stands at the start. A pane without the focus has no
/// caret. One letter alone under the caret may be a draft.
fn claude_placeholder(screen: &vt100::Screen, top: u16, end: u16, cols: u16) -> bool {
    let drawn = || {
        (top..end)
            .flat_map(|r| (if r == top { 2 } else { 0 }..cols).map(move |c| (r, c)))
            .filter_map(|(r, c)| screen.cell(r, c).map(|cell| (r, c, cell)))
    };
    let mut words = drawn().filter(|(_, _, cell)| !cell.inverse() && !cell.contents().trim().is_empty()).peekable();
    let caret_at_start = drawn().filter(|(_, _, cell)| cell.inverse()).all(|(r, c, _)| r == top && c < 4);
    caret_at_start && words.peek().is_some() && words.all(|(_, _, cell)| muted(cell))
}

/// The composer's length after a person's keys, roughly: characters add,
/// Backspace takes one off, Enter, Ctrl+C and Ctrl+U empty it — but not an
/// Enter right after a backslash, which is how a Claude Code prompt gets its
/// next line — and the sequences a terminal sends for other keys (arrows,
/// focus, mouse) do nothing, except a bracketed paste, whose text counts.
/// Edits it cannot follow (a word deleted with Ctrl+W, a selection cut) leave
/// it high, so `has_draft` checks the screen. The top bit
/// carries the backslash across writes, one key arriving per write.
pub(super) fn draft_after(state: u64, data: &str) -> u64 {
    let mut n = state & !DRAFT_FLAGS;
    let mut backslash = state & DRAFT_BACKSLASH != 0;
    let mut paste = state & DRAFT_PASTE != 0;
    let mut chars = data.chars().peekable();
    while let Some(c) = chars.next() {
        let was_backslash = std::mem::replace(&mut backslash, c == '\\');
        match c {
            // A sequence types nothing; the paste markers open and close a
            // paste, whose text, its line breaks included, is counted.
            '\x1b' => {
                if chars.peek() == Some(&'[') {
                    chars.next();
                    let mut params = String::new();
                    for p in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&p) {
                            if p == '~' && params == "200" {
                                paste = true;
                            } else if p == '~' && params == "201" {
                                paste = false;
                            }
                            break;
                        }
                        params.push(p);
                    }
                } else if chars.next() == Some('O') {
                    // SS3: arrows in application mode, F1-F4.
                    chars.next();
                }
            }
            _ if paste => n += 1,
            '\r' if was_backslash => n += 1,
            '\r' | '\x03' | '\x15' => n = 0,
            '\x7f' | '\x08' => n = n.saturating_sub(1),
            c if c < ' ' => {}
            _ => n += 1,
        }
    }
    n | if backslash { DRAFT_BACKSLASH } else { 0 } | if paste { DRAFT_PASTE } else { 0 }
}

/// Whether `data` has a key that opens the prompt in the person's editor:
/// Ctrl+G in both CLIs, and Claude Code's Ctrl+X Ctrl+E, whose first key may
/// have come in an earlier write (`ctrl_x`, kept for the next). Ctrl+E alone
/// moves the caret. A key bound to it by the person is not known here:
/// `Modes::aways` tells of that.
pub(super) fn opens_editor(provider: Provider, data: &str, ctrl_x: &mut bool) -> bool {
    if !typed_by_person(data) {
        return false;
    }
    if data.contains("\x1b[200~") {
        *ctrl_x = false;
        return false;
    }
    let mut opens = false;
    for c in data.chars() {
        opens |= c == '\x07' || (provider == Provider::Claude && *ctrl_x && c == '\x05');
        *ctrl_x = c == '\x18';
    }
    opens
}

/// Whether the CLI has the prompt open in the person's editor. Both let go of
/// the terminal for as long as it runs (`Modes::away`), whatever key opened
/// it, and say so in a line, which is taken only where they draw it, or a
/// reply that quotes it would hold the chat: Claude Code in the composer's
/// place, between its rules, before it clears the screen for an editor that
/// runs in the terminal; Codex in bold under the composer.
fn editor_open(screen: &vt100::Screen, rows: u16, cols: u16, provider: Provider, modes: &Modes) -> bool {
    if modes.away() {
        return true;
    }
    let first = |r: u16| screen.cell(r, 0).map_or("", |c| c.contents());
    let rule = |r: u16| r >= rows || first(r) == "─";
    let says = |r: u16, line: &str| {
        let row: String = (0..cols).filter_map(|c| screen.cell(r, c)).map(|c| if c.has_contents() { c.contents() } else { " " }).collect();
        row.trim_start().starts_with(line)
    };
    match provider {
        Provider::Claude => (1..rows).any(|r| rule(r - 1) && rule(r + 1) && says(r, "Save and close the editor to continue")),
        Provider::Codex => {
            let bold =
                |r: u16| (0..cols).filter_map(|c| screen.cell(r, c)).find(|c| !c.contents().trim().is_empty()).is_some_and(|c| c.bold());
            let mark = (0..rows).rev().find(|&r| matches!(first(r), "›" | "»"));
            mark.is_some_and(|mark| (mark + 1..rows).any(|r| bold(r) && says(r, "Save and close external editor to continue")))
        }
    }
}

/// How long a paste may go without its end marker before it is taken as
/// over: Tonarius's own terminal writes both markers in one write, so a pause
/// this long means the end was lost.
pub(super) const PASTE_LAPSE_MS: u64 = 2_000;

/// `state` with a paste that has had no input for PASTE_LAPSE_MS taken as
/// over: what it pasted stays counted, as text in the composer; only its
/// Enters stop being text.
pub(super) fn paste_lapsed(state: u64, last_key_ms: u64, now: u64) -> u64 {
    if state & DRAFT_PASTE != 0 && now.saturating_sub(last_key_ms) >= PASTE_LAPSE_MS {
        state & !DRAFT_PASTE
    } else {
        state
    }
}

/// Whether a write of `data` from the terminal is a person at the keys: a
/// key that types (anything not led by Esc), a paste, and an Esc-led key
/// that is none of what the terminal sends of itself or moves nothing (a
/// lone Esc, an arrow, a focus or mouse report, a cursor position or device
/// answer, an OSC or DCS reply). Alt with a key, a function key: a person.
pub(super) fn typed_by_person(data: &str) -> bool {
    let Some(rest) = data.strip_prefix('\x1b') else { return !data.is_empty() };
    if data.contains("\x1b[200~") {
        return true;
    }
    if rest.is_empty() || rest.starts_with(']') || rest.starts_with('P') {
        return false;
    }
    if let Some(csi) = rest.strip_prefix('[') {
        let last = csi.chars().last().unwrap_or(' ');
        let arrow = matches!(last, 'A' | 'B' | 'C' | 'D' | 'H' | 'F') && csi.len() <= 6;
        let report = matches!(last, 'I' | 'O' | 'R' | 'c' | 'M' | 'm' | 'n') || csi.starts_with('<') || csi.starts_with('M');
        return !(arrow || report);
    }
    if let Some(ss3) = rest.strip_prefix('O') {
        return !matches!(ss3, "A" | "B" | "C" | "D" | "H" | "F");
    }
    true
}

/// Whether a write of `data` from the terminal is any key of a person's, the
/// ones `typed_by_person` leaves out included: an arrow, Home, End, a lone Esc.
pub(super) fn any_key(data: &str) -> bool {
    let moves = |rest: &str| rest.len() <= 6 && rest.ends_with(['A', 'B', 'C', 'D', 'H', 'F']);
    typed_by_person(data) || data == "\x1b" || data.strip_prefix("\x1b[").or_else(|| data.strip_prefix("\x1bO")).is_some_and(moves)
}

/// Where the cursor stands once `bytes` have been drawn at this size, zero-based
/// (row, col).
#[cfg(test)]
pub(super) fn cursor_at(bytes: &[u8], rows: u16, cols: u16) -> (u16, u16) {
    let parser = replay(bytes, rows, cols);
    parser.screen().cursor_position()
}

/// The DEC private modes worth carrying over to a pane that attaches late:
/// cursor visibility, cursor-key mode, mouse reporting and its encodings
/// (UTF-8, 1005, and SGR, 1006), focus reporting, bracketed paste and reports
/// of the theme (2031), by which the pane knows to send one. A CLI
/// can switch these once at start, long gone from the capped scrollback
/// when a pane reattaches and restores them on a clean terminal.
/// Without them the pane drew
/// its own cursor wherever the CLI last wrote, on top of the one the CLI
/// draws in its input box, and the stray one wandered the screen with every
/// repaint. The alternate screen (1049) travels separately at both ends
/// of the backlog. Never restore synchronized output
/// (2026), which would freeze the pane if it were replayed mid-frame.
const KEPT_MODES: &[u16] = &[1, 25, 1000, 1002, 1003, 1004, 1005, 1006, 2004, 2031];

/// The longest window title kept (`Modes::title`): a thread id is 36.
const TITLE_MAX: usize = 256;

/// The thread id a Codex title holds (`CODEX_TITLE`), or as much of it as the
/// title gives: Codex 0.166 cuts each item to 29 characters and an ellipsis,
/// whatever the width, which leaves 25 of its 32 hex digits — no two threads
/// share them. The first run shaped like one, hex in groups of 8-4-4-4-12, at
/// least into the fifth group; the shortest is told apart where it is used.
fn thread_in_title(title: &str) -> Option<&str> {
    const SHORTEST: usize = 25;
    let b = title.as_bytes();
    let fits = |j: usize, c: u8| if matches!(j, 8 | 13 | 18 | 23) { c == b'-' } else { c.is_ascii_hexdigit() };
    (0..b.len()).find_map(|i| {
        if i > 0 && (b[i - 1].is_ascii_hexdigit() || b[i - 1] == b'-') {
            return None;
        }
        let len = b[i..].iter().take(36).enumerate().take_while(|(j, c)| fits(*j, **c)).count();
        let ends = b.get(i + len).is_none_or(|c| !c.is_ascii_hexdigit() && *c != b'-');
        (len >= SHORTEST && ends).then(|| &title[i..i + len])
    })
}

/// Whether Codex's Command Center is up, beside the chat or, in a narrow pane,
/// in its place (0.180.0): its name heads the screen.
fn command_center(screen: &vt100::Screen, cols: u16) -> bool {
    let head: String = (0..cols).filter_map(|c| screen.cell(0, c)).map(|c| c.contents()).collect();
    let head = head.trim_start().to_ascii_lowercase();
    head.starts_with("command center") || head.starts_with("agent command center")
}

/// What the Command Center says under the task being opened, for the 50 ms
/// until it is there (0.180.0). `/new` and `/clear`, which work in the chat
/// beside the list too, and a task begun from it say nothing of the kind.
const OPENING: &str = "Opening…";
/// How long the word on its way stands for the title after it, the list drawn
/// over before the title came.
const OPENING_FOR: std::time::Duration = std::time::Duration::from_secs(3);

/// Whether a task is being opened from the Command Center on this screen.
fn opening(screen: &vt100::Screen, (rows, cols): (u16, u16)) -> bool {
    /// How wide the list is beside the chat.
    const LIST: u16 = 36;
    let said = |row| {
        let row: String = (0..cols.min(LIST)).filter_map(|c| screen.cell(row, c)).map(|c| c.contents()).collect();
        row.trim() == OPENING
    };
    command_center(screen, cols) && (1..rows).any(said)
}

/// Takes a read of the CLI's output into `modes`, before it is in
/// `scrollback`; whether the chat went on in another thread with it (Codex).
/// A thread opened in the Command Center is another session in the chat's
/// terminal: Codex says `OPENING` there, names the thread in the title, then
/// draws it.
pub(super) fn take_modes(
    provider: Provider,
    modes: &Mutex<Modes>,
    (drawn, scrollback, size): (&Mutex<Drawn>, &Mutex<Scrollback>, &Mutex<(u16, u16)>),
    read: &[u8],
) -> bool {
    let mut modes = modes.lock().unwrap_or_else(|e| e.into_inner());
    if provider != Provider::Codex {
        modes.feed(read);
        return false;
    }
    let (chats, shown) = (modes.chats_thread().map(str::to_owned), modes.thread().map(str::to_owned));
    modes.feed(read);
    let size = || *size.lock().unwrap_or_else(|e| e.into_inner());
    let on_screen = |f: fn(&vt100::Screen, (u16, u16)) -> bool| {
        let size = size();
        drawn_screen(drawn, scrollback, size, |screen| f(screen, size))
    };
    if read.windows(OPENING.len()).any(|said| said == OPENING.as_bytes()) && on_screen(|screen, size| command_center(screen, size.1)) {
        modes.opening = Some(std::time::Instant::now());
    }
    if modes.thread().is_none() || modes.thread() == shown.as_deref() {
        return false;
    }
    let picked = modes.opening.take().is_some_and(|at| at.elapsed() < OPENING_FOR) || on_screen(opening);
    modes.turned(shown, picked);
    modes.chats_thread() != chats.as_deref()
}

/// The last state of each of `KEPT_MODES`, read off the output as it streams,
/// so the scrollback cap cannot take it away, and the window title the CLI last
/// set (OSC 0 or 2), which no pane shows. The scanner keeps its place between
/// reads, so a sequence split across two of them still counts.
#[derive(Clone, Default)]
pub(super) struct Modes {
    pub(super) on: std::collections::BTreeMap<u16, bool>,
    alternate: bool,
    synchronized: bool,
    /// How many times bracketed paste, once on, was turned off: the CLI let
    /// go of the terminal, as both do for as long as the person's editor has
    /// the prompt (Claude Code 2.1.354, Codex 0.179.0; `away`).
    aways: u32,
    /// An editor in the terminal reads its keys: bracketed paste is on again
    /// after the CLI let go of it, and nothing that only the CLIs turn on has
    /// come since (`apply`).
    edits: bool,
    /// 0 ground, 1 after ESC, 2 after ESC [, 3 in the parameters of ESC [ ?,
    /// 4 in the number of ESC ], 5 in the text of a title.
    state: u8,
    params: Vec<u8>,
    title: Option<String>,
    /// The chat's own Codex thread while another one, opened in the Command
    /// Center, has its terminal (`take_modes`).
    left: Option<String>,
    /// The threads opened so and not the chat's own since: they go on in the
    /// chat's process and run its hooks (`PtyManager::hook_of_another`).
    opened: Vec<String>,
    /// When the list last said that it was opening one (`OPENING`), until a title
    /// names it.
    opening: Option<std::time::Instant>,
}

/// The most of `Modes::opened` kept, the oldest going first.
const OPENED_KEPT: usize = 256;

impl Modes {
    /// The CLI reads no keys now: it has let go of the terminal, and nothing
    /// has taken it since. An editor in the terminal does, as nano and vim turn
    /// bracketed paste on for themselves: from then on `Session::prompt_out` holds,
    /// until the CLI's prompt is on the screen. Focus reporting does not tell
    /// the two apart: vim turns it on too, and Codex on Windows turns it off as
    /// it comes back. `edits` does where it holds, and says nothing where not.
    fn away(&self) -> bool {
        self.aways > 0 && self.on.get(&2004) == Some(&false)
    }

    pub(super) fn thread(&self) -> Option<&str> {
        self.title.as_deref().and_then(thread_in_title)
    }

    /// The thread that is the chat's, whichever its terminal shows.
    pub(super) fn chats_thread(&self) -> Option<&str> {
        self.left.as_deref().or_else(|| self.thread())
    }

    /// The title names another thread than `shown`, the one it named before.
    /// `picked`: opened in the Command Center. The chat's own `/new`, `/clear`,
    /// `/resume` and `/fork` take the chat along, and so does a task begun from
    /// the list, which looks like them; in another session they lead to one more.
    fn turned(&mut self, shown: Option<String>, picked: bool) {
        let Some(now) = self.thread().map(str::to_owned) else { return };
        let away = self.left.is_some();
        self.left = self.left.take().or(shown.filter(|_| picked)).filter(|own| *own != now);
        self.opened.retain(|t| *t != now);
        if self.left.is_some() {
            if self.opened.len() >= OPENED_KEPT {
                self.opened.remove(0);
            }
            self.opened.push(now);
        }
        if away != self.left.is_some() {
            crate::log::info("pty", if away { "a Codex chat's own thread is back" } else { "another Codex thread was opened in a chat" });
        }
    }

    pub(super) fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.state = match (self.state, b) {
                // BEL ends a title, as does ST (ESC \), whose ESC ends it here.
                (5, 0x07 | 0x1b) => {
                    self.title = Some(String::from_utf8_lossy(&self.params).into_owned());
                    if b == 0x1b {
                        1
                    } else {
                        0
                    }
                }
                (5, _) => {
                    if self.params.len() < TITLE_MAX {
                        self.params.push(b);
                    }
                    5
                }
                (_, 0x1b) => 1,
                (1, b'c') => {
                    self.alternate = false;
                    self.synchronized = false;
                    self.edits = false;
                    self.on.clear();
                    0
                }
                (1, b'[') => 2,
                (1, b']') => {
                    self.params.clear();
                    4
                }
                (4, b'0'..=b'9') if self.params.len() < 4 => {
                    self.params.push(b);
                    4
                }
                (4, b';') if matches!(self.params.as_slice(), b"0" | b"2") => {
                    self.params.clear();
                    5
                }
                (2, b'?') => {
                    self.params.clear();
                    3
                }
                (3, b'0'..=b'9' | b';') if self.params.len() < 64 => {
                    self.params.push(b);
                    3
                }
                (3, b'h' | b'l') => {
                    self.apply(b == b'h');
                    0
                }
                _ => 0,
            };
        }
    }

    fn apply(&mut self, set: bool) {
        for p in self.params.split(|&c| c == b';') {
            let n = std::str::from_utf8(p).ok().and_then(|p| p.parse::<u16>().ok());
            // What a CLI with the terminal back turns on at once, and nano and vim
            // do not: every motion of the mouse, both; reports of the theme, Claude
            // Code; synchronized output, Codex with each frame (seen with Claude Code
            // 2.1.358 and Codex 0.180.0). An editor that does is not known as one.
            if set && matches!(n, Some(1003 | 2026 | 2031)) {
                self.edits = false;
            }
            if n == Some(1049) {
                self.alternate = set;
            } else if n == Some(2026) {
                self.synchronized = set;
            } else if let Some(n) = n.filter(|n| KEPT_MODES.contains(n)) {
                // Alacritty keeps just the last reporting mode and the
                // last encoding enabled, regardless of numeric order.
                if set {
                    let group: &[u16] = match n {
                        1000 | 1002 | 1003 => &[1000, 1002, 1003],
                        1005 | 1006 => &[1005, 1006],
                        _ => &[],
                    };
                    for other in group {
                        self.on.remove(other);
                    }
                }
                let was = self.on.insert(n, set);
                if n == 2004 {
                    self.edits = set && (self.edits || (self.aways > 0 && was == Some(false)));
                    if !set && was == Some(true) {
                        self.aways = self.aways.wrapping_add(1);
                    }
                }
            }
        }
    }

    fn replay(&self) -> String {
        self.on.iter().map(|(n, set)| format!("\x1b[?{n}{}", if *set { 'h' } else { 'l' })).collect()
    }
}

/// The escapes that put a pane's terminal back in the modes the session's CLI
/// switched — written after a reattaching pane resets (see `Modes`). Empty for
/// a session that is not there.
pub fn session_modes(id: String) -> String {
    let state = manager();
    let modes = {
        let sessions = state.sessions.lock().unwrap_or_else(|e| e.into_inner());
        match sessions.get(&id) {
            Some(s) => Arc::clone(&s.modes),
            None => return String::new(),
        }
    };
    let replay = modes.lock().unwrap_or_else(|e| e.into_inner()).replay();
    replay
}

impl Session {
    /// Whether the person's editor has the prompt, or may be about to, by
    /// what the screen shows now: its `editor_open` and `Modes::aways`.
    /// Notes in `prompt_out` an editor that has the prompt, or has had it since
    /// the last look. The key has a clock of its own: an editor seen may be an
    /// earlier one than it opens, and pressed in an editor it opens nothing.
    fn in_editor(&self, editor: bool, aways: u32, now: u64) -> bool {
        // Whatever key it was: nobody need have looked while it had it.
        if self.aways.swap(aways, Ordering::Relaxed) != aways || editor {
            self.prompt_out.store(true, Ordering::Relaxed);
        }
        let key = self.editor_key_ms.load(Ordering::Relaxed);
        let settling = key > 0 && now.saturating_sub(key) < EDITOR_SETTLE_MS;
        if !settling {
            // What it opened, if anything, `prompt_out` has.
            self.editor_key_ms.store(0, Ordering::Relaxed);
        }
        editor || settling
    }

    /// `has_draft_at` by what the screen shows, with `n` counted from the keys.
    /// Notes what it finds: the prompt back from an editor, the draft in it, or
    /// no composer. With it, a line for the log where the two first disagree.
    fn draft_shown(&self, n: u64, look: Look, now: u64) -> (Option<bool>, Option<String>) {
        let Look { composer, at_prompt, view, repaint, drawn_to } = look;
        let (mut n, flags) = (n & !DRAFT_FLAGS, n & DRAFT_FLAGS);
        let mut editing = self.prompt_out.load(Ordering::Relaxed);
        let mut keyed = self.keyed.lock().unwrap_or_else(|e| e.into_inner());
        if composer.is_some() || at_prompt {
            self.prompt_out.store(false, Ordering::Relaxed);
            if keyed.back() {
                // What was counted, or had an editor, was typed there. And a CLI
                // that opened the list has read every Ctrl+S from before it.
                self.draft.store(0, Ordering::Relaxed);
                (n, editing, keyed.possible, keyed.proved) = (0, false, false, false);
            }
        } else if view && self.provider == Provider::Claude {
            keyed.in_view(n > 0, drawn_to, now);
        }
        let typed = n > 0;
        // Either side of now: a key may be stamped as the look begins.
        let settling = keyed.at_ms.abs_diff(now) < DRAFT_SETTLE_MS;
        keyed.look(now);
        let current = keyed.shows_last(drawn_to, now);
        let view_due = keyed.view_due.is_some_and(|at| now.saturating_sub(at) < DRAWN_SETTLE_MS);
        let ago = now.saturating_sub(keyed.at_ms) / 1000;
        // A pane too short for the composer's rule still shows it empty.
        let shown = composer.or_else(|| at_prompt.then(Composer::default));
        // Without color, text under the caret is the CLI's own where nobody can
        // have put it there: no key since the composer was seen empty, and no
        // draft come back from the stash; or the person's last key put away what
        // they had. In color its look would have said so.
        let own = shown.as_ref().is_some_and(|c| {
            let untouched = !typed && !keyed.possible && (c.stashed || !keyed.aside);
            c.caret == Caret::First && !editing && (untouched || (c.stashed && keyed.put_aside(drawn_to)))
        });
        let (stashed, caret) = shown.as_ref().map_or((false, Caret::default()), |c| (c.stashed, c.caret));
        let unsure = caret != Caret::Typed && !typed && !editing;
        let away = (unsure && caret == Caret::Away).then_some(drawn_to);
        let half_drawn = std::mem::replace(&mut keyed.away_at, away) != away;
        let text = shown.map(|c| if own { String::new() } else { c.text });
        let none_before = std::mem::replace(&mut keyed.none_at, (text.is_none() && !editing && !repaint).then_some(drawn_to));
        let elsewhere = keyed.none_at.is_some() && none_before == keyed.none_at;
        match text {
            Some(text) if text.is_empty() => {
                let quiet = now.saturating_sub(self.typed_ms.load(Ordering::Relaxed));
                if typed && !(current && (keyed.shown || keyed.elsewhere || quiet >= DRAWN_SETTLE_MS)) {
                    let since = if current { "drawn since, but not that text" } else { "nothing drawn since" };
                    let told = std::mem::replace(&mut keyed.told, true);
                    let line = (!told).then(|| format!("{n} characters counted, the composer shows none; {since}, last key {ago} s ago"));
                    return (Some(true), line);
                }
                if settling || !current || view_due {
                    return (typed.then_some(true), None);
                }
                self.draft.store(0, Ordering::Relaxed);
                (keyed.shown, keyed.elsewhere, keyed.possible, keyed.told) = (false, false, false, false);
                (keyed.commands, keyed.aside, keyed.unsure) = (true, stashed, false);
                (keyed.stays, keyed.in_vain) = (None, None);
                (Some(false), None)
            }
            // The rest of the frame will tell, unless none has come by the next
            // look: then it may be a draft, and the row says so.
            Some(_) if away.is_some() && half_drawn => (None, None),
            // What was sent a moment ago may still stand there.
            Some(_) if !typed && settling => (None, None),
            Some(_) if !typed && keyed.ours => {
                keyed.possible = true;
                (Some(true), None)
            }
            Some(text) => {
                let shown = text.chars().count() as u64;
                keyed.shown |= drawn_to > keyed.typed_at;
                keyed.told = false;
                let told = std::mem::replace(&mut keyed.unsure, unsure);
                let line = (!typed && !editing && !(unsure && told)).then(|| {
                    let key = if keyed.at_ms == 0 { "no key yet".into() } else { format!("last key {ago} s ago") };
                    let own = if unsure { ", maybe the CLI's own" } else { "" };
                    format!("no characters counted, the composer shows {shown}{own}; {key}")
                });
                // What may be the CLI's own is not counted as typed: a Ctrl+S
                // can still tell (`not_a_draft`).
                if !unsure {
                    self.draft.store(n.max(shown) | flags, Ordering::Relaxed);
                }
                (Some(true), line)
            }
            // The keys go into the view's own composer, or open a session. What
            // the chat's holds shows once it is back.
            None if view => {
                keyed.elsewhere |= elsewhere;
                (keyed.possible, keyed.view_due) = (true, None);
                (None, None)
            }
            // A blank screen, or an editor's own, is no prompt.
            None if editing || typed => {
                keyed.elsewhere |= elsewhere;
                (Some(true), None)
            }
            None if self.provider == Provider::Claude && !keyed.possible => (Some(false), None),
            None => (None, None),
        }
    }
}

impl PtyManager {
    /// Whether the prompt is in the person's editor, or a key of theirs may
    /// be opening it (`Session::in_editor`): no key of Tonarius's may go then,
    /// not even around a draft the composer still shows.
    pub(crate) fn may_be_in_editor(&self, id: &str) -> bool {
        let Some((editor, aways)) =
            self.with_screen(id, |screen, rows, cols, provider, modes| (editor_open(screen, rows, cols, provider, modes), modes.aways))
        else {
            return false;
        };
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.get(id).is_some_and(|s| s.in_editor(editor, aways, now_ms()))
    }

    /// Whether the prompt is in the person's editor, for a key that only the
    /// composer knows (`write_for`): it has been, and the CLI's prompt is not
    /// on the screen again. An editor still to come up does not count.
    pub(super) fn editor_has_prompt(&self, id: &str) -> bool {
        let Some((editor, aways, back)) = self.with_screen(id, |screen, rows, cols, provider, modes| {
            let back =
                composer_on(screen, rows, cols, provider, modes).is_some() || at_empty_prompt_on(screen, rows, cols, provider, modes);
            (editor_open(screen, rows, cols, provider, modes), modes.aways, back)
        }) else {
            return false;
        };
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.get(id).is_some_and(|s| {
            s.in_editor(editor, aways, now_ms());
            !back && s.prompt_out.load(Ordering::Relaxed)
        })
    }

    /// Whether an editor in the terminal is what reads the next key, for one
    /// that would press something in the CLI (`write_for`). Only where that is
    /// sure: the prompt is out, the terminal was taken by what is no CLI, and
    /// the CLI asks nothing, which it may draw the moment the editor is gone.
    pub(super) fn editor_reads_keys(&self, id: &str) -> bool {
        self.with_screen(id, |_, _, _, _, modes| modes.edits) == Some(true)
            && self.editor_has_prompt(id)
            && !crate::agents::state_of(id).1.is_some_and(|a| a.blocking)
    }

    /// Whether to show a draft tag. A screen that cannot tell (`has_draft_at`)
    /// gives no evidence for a tag, nor permission to type.
    pub fn has_draft(&self, id: &str) -> bool {
        self.has_draft_at(id, now_ms()).unwrap_or(false)
    }

    /// Whether Tonarius may type directly into the composer: seen empty, or, in
    /// Claude Code, not to be read with nothing that could be in it.
    pub(crate) fn can_type(&self, id: &str) -> bool {
        self.has_draft_at(id, now_ms()) == Some(false)
    }

    /// Recheck the screen on every look once keys have settled, whatever the
    /// count: a line of history, a stash or a prompt given back, or text from
    /// the person's editor stands in the composer with no key counted. While
    /// the editor has the prompt the answer is always yes: Codex loses
    /// what comes, Claude Code sends it along with the prompt.
    /// An unreadable screen preserves any count indefinitely, and an empty
    /// composer clears one only on a screen drawn since the keys
    /// (`Session::draft_shown`). None means it cannot tell: no count, but the
    /// last key has not settled, or the composer cannot be read and may hold
    /// text (in Claude Code its agents view, and else only after a key since it was seen empty, as its
    /// screen need not show one); or the session has gone away.
    ///
    /// Another session in the terminal is as the agents view: its composer, and
    /// what is typed there, are none of the chat's.
    pub(super) fn has_draft_at(&self, id: &str, now: u64) -> Option<bool> {
        // Before the screen, which the CLI draws after it says which it is.
        let another = self.shows_another(id);
        let (generation, n, typed_ms, key_ms, editor_key, prompt_out, drawn_to) = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = sessions.get(id)?;
            let n = s.draft.load(Ordering::Relaxed);
            let typed_ms = s.typed_ms.load(Ordering::Relaxed);
            if !another && n & !DRAFT_FLAGS > 0 && now.saturating_sub(typed_ms) < DRAFT_SETTLE_MS {
                return Some(true);
            }
            let key_ms = s.keyed.lock().unwrap_or_else(|e| e.into_inner()).at_ms;
            // Before the screen is drawn, which is then drawn at least to here.
            let drawn_to = s.scrollback.lock().unwrap_or_else(|e| e.into_inner()).written;
            let (editor_key, prompt_out) = (s.editor_key_ms.load(Ordering::Relaxed), s.prompt_out.load(Ordering::Relaxed));
            (s.generation, n, typed_ms, key_ms, editor_key, prompt_out, drawn_to)
        };
        // Drawn already caches by bytes appended. Two pieces of a repaint
        // can arrive in one millisecond, with the cursor hidden in between.
        let (editor, aways, look) = self.with_screen(id, |screen, rows, cols, provider, modes| {
            let composer = composer_seen_on(screen, rows, cols, provider, modes).filter(|_| !another);
            let at_prompt =
                !another && composer.is_none() && !modes.synchronized && at_empty_prompt_on(screen, rows, cols, provider, modes);
            let view = another || composer.is_none() && !at_prompt && agents_view(screen, rows, cols, provider, modes);
            let look = Look { composer, at_prompt, view, repaint: modes.synchronized, drawn_to };
            (editor_open(screen, rows, cols, provider, modes), modes.aways, look)
        })?;
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let s = sessions.get(id)?;
        // A key or a replacement session while we read gets its own look.
        if s.generation != generation
            || s.draft.load(Ordering::Relaxed) != n
            || s.typed_ms.load(Ordering::Relaxed) != typed_ms
            || s.keyed.lock().unwrap_or_else(|e| e.into_inner()).at_ms != key_ms
            || s.editor_key_ms.load(Ordering::Relaxed) != editor_key
            || s.prompt_out.load(Ordering::Relaxed) != prompt_out
        {
            return Some(true);
        }
        let held = s.in_editor(editor, aways, now);
        // What the screen shows is noted while the key holds too: a question
        // may cover the prompt before the key's time is over.
        let (draft, disagree) = s.draft_shown(n, look, now);
        drop(sessions);
        if let Some(line) = disagree {
            crate::log::info("pty", &format!("{id}: {line}"));
        }
        if held && !another {
            Some(true)
        } else {
            draft
        }
    }

    /// The draft count as the keys have it (see `draft_after`), to be put
    /// back with `set_draft` once a draft Tonarius stashed is back in place.
    pub fn draft_count(&self, id: &str) -> u64 {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.get(id).map_or(0, |s| s.draft.load(Ordering::Relaxed))
    }

    pub fn set_draft(&self, id: &str, n: u64) {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = sessions.get(id) {
            s.draft.store(n, Ordering::Relaxed);
            let mut keyed = s.keyed.lock().unwrap_or_else(|e| e.into_inner());
            keyed.ours(false);
            (keyed.stays, keyed.in_vain) = (None, None);
        }
    }

    /// Notes that a draft stays in the composer and holds Tonarius's text, and logs
    /// why: once, until a key of the person's or an empty composer, and not at
    /// each look that finds it there still. Of another session's, nothing.
    pub(crate) fn draft_stays(&self, id: &str, why: Stays) {
        if self.shows_another(id) {
            return;
        }
        let new = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            sessions.get(id).is_some_and(|s| s.keyed.lock().unwrap_or_else(|e| e.into_inner()).stays.replace(why) != Some(why))
        };
        if new {
            crate::log::warn("pty", &format!("{id}: {}; the text for this chat waits", why.why()));
        }
    }

    /// What the row says of the draft that stays (`draft_stays`), where the last
    /// try to type met one.
    pub(super) fn draft_that_stays(&self, id: &str) -> Option<&'static str> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.get(id).and_then(|s| s.keyed.lock().unwrap_or_else(|e| e.into_inner()).stays).map(Stays::tip)
    }

    /// Whether another Ctrl+S on `text` may do anything: `STASH_TRIES` have not
    /// left it as it was.
    pub(crate) fn stash_may_work(&self, id: &str, text: &str) -> bool {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.get(id).is_some_and(|s| {
            let keyed = s.keyed.lock().unwrap_or_else(|e| e.into_inner());
            !keyed.in_vain.as_ref().is_some_and(|(was, tries)| was == text && *tries >= STASH_TRIES)
        })
    }

    /// Notes that Ctrl+S left `shown` in the composer as it was. True where that
    /// makes it the CLI's own text, which counts as an empty composer until
    /// Tonarius's next text is in (`Keyed::tonarius`): drawn without color, the caret
    /// stands before it, and Ctrl+S is the CLI's key for the stash, which leaves
    /// no draft in its place. Characters counted are gone, then, by a key that
    /// Tonarius does not count. A CLI that has not read that Ctrl+S yet reads it
    /// before what is typed after it, and so puts a draft aside first. What
    /// `shown` read may be another session's by now, and says nothing of the
    /// chat's then.
    pub(crate) fn not_a_draft(&self, id: &str, shown: &Composer) -> bool {
        if self.shows_another(id) {
            return false;
        }
        let account = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let Some(s) = sessions.get(id) else { return false };
            let mut keyed = s.keyed.lock().unwrap_or_else(|e| e.into_inner());
            let tries = keyed.in_vain.take().filter(|(was, _)| *was == shown.text).map_or(0, |(_, n)| n);
            keyed.in_vain = Some((shown.text.clone(), tries.saturating_add(1)));
            if shown.caret != Caret::First || shown.stashed || s.prompt_out.load(Ordering::Relaxed) {
                return false;
            }
            s.account_path.clone()
        };
        if !super::undo::claude_stash_in(std::path::Path::new(&account)) {
            return false;
        }
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let Some(s) = sessions.get(id) else { return false };
        let mut keyed = s.keyed.lock().unwrap_or_else(|e| e.into_inner());
        s.draft.store(0, Ordering::Relaxed);
        (keyed.possible, keyed.aside, keyed.shown, keyed.elsewhere, keyed.commands) = (false, false, false, false, true);
        (keyed.proved, keyed.in_vain) = (true, None);
        true
    }

    /// The session's composer as its screen shows it, None where the screen
    /// does not show one (see `read_composer`).
    pub fn composer(&self, id: &str) -> Option<Composer> {
        self.with_screen(id, composer_on).flatten()
    }

    /// The composer also where the CLI hides the cursor, as in a pane without
    /// the focus (`composer_seen_on`).
    pub(crate) fn composer_seen(&self, id: &str) -> Option<Composer> {
        self.with_screen(id, composer_seen_on).flatten()
    }

    /// Whether the CLI has put something out since Tonarius last typed into it.
    pub(crate) fn drawn_since_tonarius(&self, id: &str) -> bool {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.get(id).is_some_and(|s| {
            let written = s.scrollback.lock().unwrap_or_else(|e| e.into_inner()).written;
            s.keyed.lock().unwrap_or_else(|e| e.into_inner()).shows_tonarius(written)
        })
    }

    /// How many texts Tonarius has put into the session: another number than
    /// before, and some of one may be there, whatever was said of it. None for
    /// a session not there.
    pub(crate) fn pasted(&self, id: &str) -> Option<u32> {
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.get(id).map(|s| s.keyed.lock().unwrap_or_else(|e| e.into_inner()).pastes)
    }

    /// Notes that the composer still holds `text`, Tonarius's own, its Enter missed.
    pub(crate) fn left_standing(&self, id: &str, text: &str) {
        let left = self.composer_seen(id).and_then(|c| Some((text.to_string(), c.typed()?.to_string())));
        if let Some(s) = self.sessions.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            s.keyed.lock().unwrap_or_else(|e| e.into_inner()).leave(left);
        }
    }

    /// The text of Tonarius's that stands in the composer as `left_standing` noted
    /// it, no key of the person's come since.
    pub(crate) fn still_standing(&self, id: &str) -> Option<String> {
        let (text, was) = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = sessions.get(id)?;
            let keyed = s.keyed.lock().unwrap_or_else(|e| e.into_inner());
            keyed.left().cloned()?
        };
        (self.composer_seen(id)?.typed()? == was).then_some(text)
    }

    /// `f` on the session's screen as it stands now, at the pty's size
    /// (`drawn_screen`); None for a session that is not there.
    fn with_screen<R>(&self, id: &str, f: impl FnOnce(&vt100::Screen, u16, u16, Provider, &Modes) -> R) -> Option<R> {
        let (provider, scrollback, size, drawn) = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = sessions.get(id)?;
            (s.provider, Arc::clone(&s.scrollback), Arc::clone(&s.size), Arc::clone(&s.drawn))
        };
        let (rows, cols) = *size.lock().unwrap_or_else(|e| e.into_inner());
        Some(drawn_with_modes(&drawn, &scrollback, (rows, cols), |screen, modes| f(screen, rows, cols, provider, modes)))
    }

    /// The thread a Codex chat is on now, as its TUI says (`CODEX_TITLE`), by
    /// its id or the start of it (`thread_in_title`): not another opened in its
    /// terminal (`shows_another`). None before it says, for a session gone, and
    /// for Claude Code.
    pub fn codex_thread(&self, id: &str) -> Option<String> {
        let modes = {
            let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            let s = sessions.get(id).filter(|s| s.provider == Provider::Codex)?;
            Arc::clone(&s.modes)
        };
        let m = modes.lock().unwrap_or_else(|e| e.into_inner());
        m.chats_thread().map(str::to_owned)
    }

    /// Whether the terminal shows another session than the chat's own, or the
    /// list one is opened from: the person went there with Left on an empty
    /// composer, and what stands there may look just like the chat. Nothing of
    /// Tonarius's is typed meanwhile. Claude Code's registry says it (`another_in_view`),
    /// and of Codex its title (`take_modes`).
    pub(crate) fn shows_another(&self, id: &str) -> bool {
        let Some(p) = self.probe(id) else { return false };
        match p.provider {
            Provider::Claude => crate::claude::session::another_in_view(p.pid, p.resume.as_deref(), &p.account_path),
            Provider::Codex => self.with_modes(id, |m| m.left.is_some()).unwrap_or(false),
        }
    }

    /// Whether a hook that came in the chat's name is another session's, opened
    /// or kept ready beside the chat: both CLIs run those with the hooks the
    /// chat was started with. `job` is the background session a Claude Code
    /// hook ran in, by its folder (`CLAUDE_JOB_DIR`), empty in the terminal's own
    /// process: another's unless the terminal's entry names it as the chat's own;
    /// `session` the one its body names, which Codex's thread is.
    pub(crate) fn hook_of_another(&self, id: &str, job: &str, session: Option<&str>) -> bool {
        self.probe(id).is_some_and(|p| self.is_another(id, &p, job, session))
    }

    fn is_another(&self, id: &str, p: &ActivityProbe, job: &str, session: Option<&str>) -> bool {
        match p.provider {
            Provider::Claude => {
                !job.is_empty()
                    && crate::claude::session::background_job(p.pid, p.resume.as_deref(), &p.account_path).as_deref() != Some(job)
            }
            Provider::Codex => session.is_some_and(|session| {
                self.with_modes(id, |m| m.opened.iter().any(|thread| session.starts_with(thread.as_str()))).unwrap_or(false)
            }),
        }
    }

    /// Whether a tool call that came with the chat's token is another session's,
    /// told as `hook_of_another` tells a hook's. `threads` are the ids a Codex call
    /// carries: its thread's, and that of the thread a subagent works under. A
    /// background session cannot be the chat's where Tonarius has no terminal of it.
    pub(crate) fn call_of_another<'a>(&self, id: &str, job: &str, mut threads: impl Iterator<Item = &'a str>) -> bool {
        let Some(p) = self.probe(id) else { return !job.is_empty() };
        self.is_another(id, &p, job, None) || threads.any(|thread| self.is_another(id, &p, "", Some(thread)))
    }

    /// The Codex threads opened in the chat's terminal beside its own, and the
    /// one of them it shows now.
    pub(crate) fn codex_others(&self, id: &str) -> (Vec<String>, Option<String>) {
        let others = |m: &Modes| (m.opened.clone(), m.left.as_ref().and_then(|_| m.thread()).map(str::to_owned));
        self.with_modes(id, others).unwrap_or_default()
    }

    fn with_modes<R>(&self, id: &str, f: impl FnOnce(&Modes) -> R) -> Option<R> {
        let modes = Arc::clone(&self.sessions.lock().unwrap_or_else(|e| e.into_inner()).get(id)?.modes);
        let m = modes.lock().unwrap_or_else(|e| e.into_inner());
        Some(f(&m))
    }

    /// Whether the CLI shows its agents view instead of the chat
    /// (`agents_view`): no key of Tonarius's is for what stands there.
    pub(crate) fn on_agents_view(&self, id: &str) -> bool {
        self.with_screen(id, agents_view).unwrap_or(false)
    }

    /// Whether its CLI stands at an empty prompt (see `at_empty_prompt`).
    pub fn at_prompt(&self, id: &str) -> bool {
        self.with_screen(id, at_empty_prompt_on).unwrap_or(false)
    }

    /// What its CLI shows before its first turn (`at_start_on`); None for a
    /// session gone too.
    pub(crate) fn at_start(&self, id: &str) -> Option<AtStart> {
        self.with_screen(id, at_start_on).flatten()
    }

    /// What the session's terminal shows right now: its output drawn by a
    /// terminal emulator at the pty's size (`drawn_screen`), as plain text,
    /// rows joined by newlines. This is how an agent sees what its helper is
    /// stuck on — a first-run notice, a picker, an error the transcript will
    /// never carry — and what a person would see in the pane.
    pub fn screen(&self, id: &str) -> Option<String> {
        self.with_screen(id, |screen, _, _, _, _| screen_text(screen))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(sb: &Mutex<Scrollback>, bytes: &[u8]) {
        let mut sb = sb.lock().unwrap();
        sb.bytes.extend(bytes.iter().copied());
        sb.written += bytes.len() as u64;
    }

    /// Ctrl+E alone moves the caret; Ctrl+X before it makes it the editor's
    /// key in Claude Code, in one write or two, nothing between them.
    #[test]
    fn the_editors_keys_are_ctrl_g_and_claude_codes_ctrl_x_ctrl_e() {
        let opens = |provider: Provider, writes: &[&str]| {
            let (mut opens, mut ctrl_x) = (false, false);
            for data in writes {
                opens |= opens_editor(provider, data, &mut ctrl_x);
            }
            opens
        };
        for (claude, codex, writes) in [
            (true, true, vec!["\x07"]),
            (true, false, vec!["\x18", "\x05"]),
            (true, false, vec!["\x18\x05"]),
            (true, false, vec!["\x18", "\x1b[I", "\x05"]),
            (false, false, vec!["\x05"]),
            (false, false, vec!["abc", "\x05", "\x05"]),
            (false, false, vec!["\x18", "a", "\x05"]),
            (false, false, vec!["\x05\x18"]),
            (false, false, vec!["\x1b[200~\x07 \x18\x05\x1b[201~"]),
            (false, false, vec!["\x1b]11;rgb:0000/0000/0000\x07"]),
        ] {
            assert_eq!(opens(Provider::Claude, &writes), claude, "{writes:?}");
            assert_eq!(opens(Provider::Codex, &writes), codex, "{writes:?}");
        }
    }

    #[test]
    fn the_end_of_the_scrollback_is_copied_as_it_lies_wrapped_or_not() {
        let mut sb = Scrollback::with_capacity(8);
        sb.bytes.extend(b"abcdef".iter().copied());
        sb.bytes.drain(..4);
        sb.bytes.extend(b"ghijk".iter().copied());
        assert_eq!(sb.bytes.iter().copied().collect::<Vec<u8>>(), b"efghijk");
        assert_eq!(sb.last(3), b"ijk");
        assert_eq!(sb.last(6), b"fghijk");
        assert_eq!(sb.last(100), b"efghijk");
        assert_eq!(sb.all(), b"efghijk");
        assert_eq!(sb.last(0), b"");
    }

    /// Output with something of everything a TUI does: colors, characters of
    /// two and three bytes, a scroll region (DECSTBM) scrolled inside, the
    /// alternate screen (1049) left and taken again.
    fn busy_output() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice("caf\u{e9} \u{2713} \u{65e5}\u{672c}\r\n".as_bytes());
        out.extend_from_slice(b"\x1b[31mred\x1b[0m and \x1b[1;4mbold\x1b[0m\r\n");
        out.extend_from_slice(b"\x1b[2;4r\x1b[4;1Ha\r\nb\r\nc\r\nd\r\n\x1b[r");
        out.extend_from_slice(b"\x1b[?1049h\x1b[H\x1b[2Jalt\x1b[3;5Hthere\x1b[?1049l");
        out.extend_from_slice(b"\x1b[6;1Hback \x1b[?25l\x1b[?1049h\x1b[Hstill alt \xe2\x9c\x93");
        out
    }

    /// What a screen shows, its looks and where the cursor is included.
    fn shown(s: &vt100::Screen) -> (String, (u16, u16), bool, bool) {
        (s.contents_formatted(), s.cursor_position(), s.alternate_screen(), s.hide_cursor())
    }

    /// Caught up a piece at a time, however the output is cut (a sequence or
    /// a character split between two pieces), the screen is the one a replay
    /// of all of it draws, and it is drawn once. So it is with the front of
    /// the scrollback trimmed as it goes, so long as each look comes before
    /// what it has not seen is trimmed.
    #[test]
    fn a_screen_caught_up_in_pieces_is_the_one_all_the_output_draws() {
        let out = busy_output();
        let whole = shown(replay(&out, 8, 30).screen());
        for keep in [usize::MAX, 24] {
            for piece in 1..=9 {
                let sb = Mutex::new(Scrollback::with_capacity(64));
                let drawn = Mutex::new(Drawn::default());
                for chunk in out.chunks(piece) {
                    written(&sb, chunk);
                    {
                        let mut sb = sb.lock().unwrap();
                        let excess = sb.bytes.len().saturating_sub(keep.max(piece));
                        sb.bytes.drain(..excess);
                    }
                    drawn_screen(&drawn, &sb, (8, 30), |_| ());
                }
                assert_eq!(drawn_screen(&drawn, &sb, (8, 30), shown), whole, "pieces of {piece}, keeping {keep}");
                assert_eq!(drawn.lock().unwrap().replays, 1, "pieces of {piece}, keeping {keep}: drawn once");
            }
        }
    }

    #[test]
    fn a_screen_is_drawn_once_and_then_caught_up_with_new_output() {
        let sb = Mutex::new(Scrollback::with_capacity(256));
        let drawn = Mutex::new(Drawn::default());
        let text = |size: (u16, u16)| drawn_screen(&drawn, &sb, size, screen_text);
        let replays = || drawn.lock().unwrap().replays;
        written(&sb, b"hello");
        assert_eq!(text((5, 20)), "hello");
        assert_eq!(text((5, 20)), "hello");
        assert_eq!(replays(), 1, "the same output: not drawn again");

        written(&sb, b"\r\nworld\x1b[1;3H");
        assert_eq!(text((5, 20)), "hello\nworld");
        assert_eq!(drawn_screen(&drawn, &sb, (5, 20), |s| s.cursor_position()), (0, 2));
        assert_eq!(replays(), 1, "new output: caught up, not replayed");
        let whole = sb.lock().unwrap().all();
        assert_eq!(text((5, 20)), render_screen(&whole, 5, 20), "as a replay of all of it draws it");

        assert_eq!(text((5, 30)), "hello\nworld");
        assert_eq!(replays(), 2, "a new size: drawn anew");

        // More written since the last look than the scrollback still holds:
        // the screen cannot be caught up, and is drawn from what is kept.
        written(&sb, b"\x1b[2J\x1b[Hfresh");
        sb.lock().unwrap().bytes.drain(..19);
        assert_eq!(text((5, 30)), "fresh");
        assert_eq!(replays(), 3);
    }

    #[test]
    fn alternate_screen_at_both_ends_of_a_trimmed_backlog() {
        let sb = Mutex::new(Scrollback::with_capacity(64));
        let sent = Mutex::new(Sent::default());
        let enter = b"\x1b[?25;1049h";
        let leave = b"\x1b[?1049l";
        written(&sb, enter);
        written(&sb, b"alt");
        written(&sb, leave);
        sent.lock().unwrap().took(&enter[..6], 6);
        sent.lock().unwrap().took(&enter[6..], enter.len() - 6);
        sent.lock().unwrap().took(b"alt", 3);
        sb.lock().unwrap().trim(6);
        let size = Mutex::new((24, 80));
        let snapshot = backlog_at(&sb, &sent, &size);
        assert_eq!(snapshot.text.as_bytes(), [enter.as_slice(), b"alt"].concat());
        assert_eq!(snapshot.alternate, [false, true]);
        assert_eq!(snapshot.modes, "\x1b[?25h");
        sb.lock().unwrap().trim(enter.len());
        assert_eq!(backlog_at(&sb, &sent, &size).alternate, [true, true], "the reader is ahead of the emitter");
        sent.lock().unwrap().took(leave, leave.len());
        assert_eq!(backlog_at(&sb, &sent, &size).alternate, [true, false]);
        let mut modes = Modes::default();
        modes.feed(enter);
        modes.feed(b"\x1bc");
        assert!(!modes.alternate && modes.replay().is_empty());
    }

    #[test]
    fn only_nudged_snapshots_still_in_the_backlog_split_replay() {
        let sb = Mutex::new(Scrollback::with_capacity(64));
        let sent = Mutex::new(Sent::default());
        let size = Mutex::new((3, 10));
        let emit = |bytes: &[u8]| {
            written(&sb, bytes);
            sent.lock().unwrap().took(bytes, String::from_utf8_lossy(bytes).len());
        };
        emit(b"\xffA");
        let first = backlog_at(&sb, &sent, &size);
        assert_eq!(first.parts, [BacklogPart { end: 4, rows: 3, cols: 10 }]);
        emit(b"B");
        *size.lock().unwrap() = (5, 15);
        sent.lock().unwrap().nudged(first.end);
        let missed = backlog_at(&sb, &sent, &size);
        sent.lock().unwrap().nudged(missed.end + 1);
        emit(b"C");
        let next = backlog_at(&sb, &sent, &size);
        assert_eq!(next.parts, [first.parts[0], BacklogPart { end: 6, rows: 5, cols: 15 }]);
        sb.lock().unwrap().trim(2);
        assert_eq!(backlog_at(&sb, &sent, &size).parts, [next.parts[1]]);
    }

    #[test]
    fn a_trim_inside_utf8_after_a_cut_keeps_later_parts_on_character_boundaries() {
        for split in 1..4 {
            let sb = Mutex::new(Scrollback::with_capacity(64));
            let sent = Mutex::new(Sent::default());
            let size = Mutex::new((3, 10));
            let emit = |bytes: &[u8]| {
                written(&sb, bytes);
                sent.lock().unwrap().took(bytes, String::from_utf8_lossy(bytes).len());
            };
            emit(b"old");
            let first = backlog_at(&sb, &sent, &size);
            sent.lock().unwrap().nudged(first.end);
            emit(b"\xf0\x9f\x98\x80\xffB");
            let second = backlog_at(&sb, &sent, &size);
            sent.lock().unwrap().nudged(second.end);
            emit(b"C");
            sb.lock().unwrap().trim(3 + split);
            let next = backlog_at(&sb, &sent, &size);
            assert_eq!(next.text, "\u{1f600}\u{fffd}BC");
            assert_eq!(next.parts, [second.parts[1], BacklogPart { end: next.end, rows: 3, cols: 10 }]);
            let start = next.end - next.text.len() as u64;
            assert_eq!(&next.text[(second.end - start) as usize..], "C");
        }
    }

    #[test]
    fn evicting_a_cut_discards_its_stretch_before_the_next_repaint() {
        let sb = Mutex::new(Scrollback::with_capacity(8192));
        let sent = Mutex::new(Sent::default());
        let size = Mutex::new((3, 10));
        let mut stretches = VecDeque::new();
        for i in 0..130 {
            let switch = match i {
                0 => "\x1b[?1049h",
                1 => "\x1b[?1049l",
                _ => "",
            };
            let frame = format!("{switch}\x1b[2J\x1b[Hframe {i}\r\nB\r\nC");
            written(&sb, frame.as_bytes());
            sent.lock().unwrap().took(frame.as_bytes(), frame.len());
            stretches.push_back(frame);
            let snapshot = backlog_at(&sb, &sent, &size);
            assert_eq!(snapshot.parts.len(), stretches.len());
            let mut start = snapshot.end - snapshot.text.len() as u64;
            let mut rest = snapshot.text.as_str();
            for (part, stretch) in snapshot.parts.iter().zip(&stretches) {
                let (piece, tail) = rest.split_at((part.end - start) as usize);
                assert_eq!(piece, stretch);
                start = part.end;
                rest = tail;
            }
            assert!(rest.is_empty());
            assert_eq!(snapshot.alternate[0], i == 129);
            sent.lock().unwrap().nudged(snapshot.end);
            if stretches.len() > MAX_REATTACHES {
                stretches.pop_front();
            }
        }
        let next = backlog_at(&sb, &sent, &size);
        assert_eq!(next.alternate, [false, false]);
        assert!(next.text.starts_with("\x1b[2J\x1b[Hframe 2\r\n"));
    }

    #[test]
    fn mouse_reporting_and_encoding_restore_the_last_enabled_in_either_order() {
        let mut m = Modes::default();
        m.feed(b"\x1b[?1003;1006h\x1b[?1002h\x1b[?1000;1005h");
        assert_eq!(m.replay(), "\x1b[?1000h\x1b[?1005h");
        m.feed(b"\x1b[?1003;1006h");
        assert_eq!(m.replay(), "\x1b[?1003h\x1b[?1006h");
        m.feed(b"\x1b[?1003;1006l");
        assert_eq!(m.replay(), "\x1b[?1003l\x1b[?1006l");
    }

    #[test]
    fn modes_survive_split_reads_and_keep_only_the_last_word() {
        let mut m = Modes::default();
        m.feed(b"\x1b[?25l\x1b[?20");
        m.feed(b"04h\x1b[?1049h\x1b[?2026h\x1b[?1000;1006h");
        m.feed(b"text\x1b[?1000l\x1b[31m\x1b[?");
        m.feed(b"1004h");
        assert_eq!(m.replay(), "\x1b[?25l\x1b[?1000l\x1b[?1004h\x1b[?1006h\x1b[?2004h");
    }

    /// Claude Code turns 2031 on once at start, and off while an editor has
    /// the terminal and as it exits.
    #[test]
    fn a_wish_for_theme_reports_outlives_the_output_that_made_it() {
        let (mut sb, mut sent) = (Scrollback::with_capacity(64), Sent::default());
        let mut write = |sb: &mut Scrollback, bytes: &[u8]| {
            sb.bytes.extend(bytes);
            sb.written += bytes.len() as u64;
            sent.took(bytes, bytes.len());
            sent.modes()
        };
        write(&mut sb, b"\x1b[?2004h\x1b[?2031h\x1b[?1004h");
        sb.trim(sb.bytes.len());
        assert_eq!(write(&mut sb, b"later"), "\x1b[?1004h\x1b[?2004h\x1b[?2031h");
        assert_eq!(sb.all(), b"later");
        assert_eq!(write(&mut sb, b"\x1b[?2031l"), "\x1b[?1004h\x1b[?2004h\x1b[?2031l");
        assert_eq!(write(&mut sb, b"\x1bc"), "");
    }

    #[test]
    fn the_title_is_read_across_reads_whichever_way_it_ends() {
        let mut m = Modes::default();
        assert_eq!(m.title, None);
        m.feed(b"\x1b[?25l\x1b]0;01a1a632-e9d4-79");
        assert_eq!(m.title, None, "not over yet");
        m.feed(b"13-af6d-a936925dd16c\x07text");
        assert_eq!(m.title.as_deref(), Some("01a1a632-e9d4-7913-af6d-a936925dd16c"));
        assert_eq!(thread_in_title(m.title.as_deref().unwrap()), Some("01a1a632-e9d4-7913-af6d-a936925dd16c"));
        // ST ends one too, and what follows it is read as ever.
        m.feed(b"\x1b]2;work \xe2\x80\x94 01a1a631-dc9f-7170-a47e-388412a20b13\x1b\\\x1b[?2004h");
        assert_eq!(thread_in_title(m.title.as_deref().unwrap()), Some("01a1a631-dc9f-7170-a47e-388412a20b13"));
        assert!(m.replay().contains("\x1b[?2004h"));
        // Another OSC (a hyperlink, Codex's run state) is no title.
        m.feed(b"\x1b]8;;https://x\x07link\x1b]8;;\x07\x1b]7501;state=idle:app=codex\x07");
        assert_eq!(thread_in_title(m.title.as_deref().unwrap()), Some("01a1a631-dc9f-7170-a47e-388412a20b13"));
        // As Codex 0.166 draws it under ConPTY: cut to 29 and an ellipsis, alone
        // or beside another item.
        assert_eq!(thread_in_title("01a1a697-6e85-7be0-b03c-583f7..."), Some("01a1a697-6e85-7be0-b03c-583f7"));
        assert_eq!(thread_in_title("01a1a698-30e8-7c22-86a3-0d5ef... | Ready"), Some("01a1a698-30e8-7c22-86a3-0d5ef"));
        assert_eq!(thread_in_title("codex"), None);
        assert_eq!(thread_in_title("E:\\Software\\Tonarius\\codex-cli\\versions\\0.166.0\\bin\\codex.exe"), None);
        assert_eq!(thread_in_title("01a1a631-dc9f-7170-a47e-"), None, "too little of one to tell");
        assert_eq!(thread_in_title("01a1a631-dc9f-7170-a47e-3..."), Some("01a1a631-dc9f-7170-a47e-3"), "enough");
        assert_eq!(
            thread_in_title("x01a1a631-dc9f-7170-a47e-388412a20b13"),
            Some("01a1a631-dc9f-7170-a47e-388412a20b13"),
            "a letter not hex before it"
        );
        assert_eq!(thread_in_title("f01a1a631-dc9f-7170-a47e-388412a20b13"), None, "a run that is not shaped like one");
    }

    #[test]
    fn codex_gets_characters_as_key_events_and_sequences_as_they_are() {
        let k = |u: u32| format!("\x1b[0;0;{u};1;0;1_\x1b[0;0;{u};0;0;1_");
        assert_eq!(String::from_utf8(as_key_events(b"[")).unwrap(), k(91));
        // Enter, an arrow, a focus report, a cursor report, Alt+x: untouched.
        let raw = "\r\x1b[A\x1b[I\x1b[12;3R\x1bx\x1bOP\x7f";
        assert_eq!(String::from_utf8(as_key_events(raw.as_bytes())).unwrap(), raw);
        // Outside the basic plane: both halves of the surrogate pair, pressed.
        let down = |u: u32| format!("\x1b[0;0;{u};1;0;1_");
        assert_eq!(String::from_utf8(as_key_events("😀".as_bytes())).unwrap(), format!("{}{}", down(0xD83D), down(0xDE00)));
        // lang-check: allow
        assert_eq!(String::from_utf8(as_key_events("a\rя".as_bytes())).unwrap(), format!("{}\r{}", k(97), k(0x44F)));
        // Ctrl+C and Ctrl+T by their Latin letters, whatever the layout.
        let ctrl = |vk: u32, u: u32| format!("\x1b[{vk};0;{u};1;8;1_\x1b[{vk};0;{u};0;8;1_");
        assert_eq!(String::from_utf8(as_key_events(b"\x03\x14")).unwrap(), format!("{}{}", ctrl(67, 99), ctrl(84, 116)));
        // Backspace, Tab, a line break and Enter stay keys of their own.
        assert_eq!(String::from_utf8(as_key_events(b"\x08\t\n\r")).unwrap(), "\x08\t\n\r");
        // A lone ESC is not known to be the key here.
        assert_eq!(as_key_events(b"\x1b"), b"\x1b");
    }

    #[test]
    fn keys_the_pseudoconsole_loses_are_events_only_where_they_are_the_whole_write() {
        for (key, event) in [
            ("\x1b", "\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_"),
            ("\n", "\x1b[74;36;10;1;8;1_\x1b[74;36;10;0;8;1_"),
            ("\x1b\x7f", "\x1b[8;14;8;1;2;1_\x1b[8;14;8;0;2;1_"),
            ("\x1f", "\x1b[0;0;47;1;8;1_\x1b[0;0;47;0;8;1_"),
            ("\0", "\x1b[32;57;32;1;8;1_\x1b[32;57;32;0;8;1_"),
        ] {
            let got = key_event(key.as_bytes()).unwrap();
            assert_eq!(String::from_utf8_lossy(got), event, "{key:?}");
            // The writer leaves an event as it is.
            assert_eq!(as_key_events(got), got, "{key:?}");
        }
        for no in [
            "",
            "\r",
            "\t",
            "\x08",
            "\x7f",
            "a",
            "a\nb",
            "\n\n",
            "\x1b\x1b",
            "\x1b\r",
            "\x1b[",
            "\x1b[A",
            "\x1bO",
            "\x1bOP",
            "\x1bz",
            "\x1b[1;3D",
            "\x1b[I",
            "\x1b[1;1R",
            "\x1b[200~\n\x1b[201~",
            "\x1b[200~\x1b\x1b[201~",
        ] {
            assert_eq!(key_event(no.as_bytes()), None, "{no:?}");
        }
    }

    /// A screen drawn the way the CLIs draw theirs: text put at rows and
    /// columns (1-based, as the escapes count), the cursor left at the end.
    fn drawn(parts: &[(u16, u16, &str)], cursor: (u16, u16)) -> Vec<u8> {
        let mut out = String::from("\x1b[2J");
        for (r, c, text) in parts {
            out.push_str(&format!("\x1b[{r};{c}H{text}"));
        }
        out.push_str(&format!("\x1b[{};{}H", cursor.0, cursor.1));
        out.into_bytes()
    }

    #[test]
    fn the_agents_views_title_is_told_from_a_chats() {
        for title in ["1 awaiting input · claude agents", "1 awaiting input · 2 working · claude agents"] {
            assert!(agents_title(title), "{title}");
        }
        for title in [
            "claude agents",
            "✳ Claude Code",
            "current session",
            "✳ claude agents",
            "✳ 3 claude agents",
            "3 claude agents",
            "Fix · claude agents",
        ] {
            assert!(!agents_title(title), "{title}");
        }
    }

    /// What each CLI shows before its first turn, as seen live on Codex
    /// 0.180.0 and Claude Code 2.1.357 (docs/cli-compatibility.md).
    #[test]
    fn a_clis_start_up_prompts_are_told_from_its_composer() {
        let look = |rows: &[&str], provider, hidden: bool| {
            let parts: Vec<(u16, u16, &str)> = rows.iter().enumerate().map(|(i, row)| (i as u16 + 1, 1, *row)).collect();
            let mut bytes = drawn(&parts, (rows.len() as u16, 3));
            bytes.extend_from_slice(if hidden { b"\x1b[?25l" } else { b"" });
            let mut modes = Modes::default();
            modes.feed(&bytes);
            at_start_on(replay(&bytes, 20, 80).screen(), 20, 80, provider, &modes)
        };
        for held in [
            &[
                "  Hooks need review",
                "  1 hook is new or changed.",
                "",
                "› 1. Review hooks",
                "  2. Trust all and continue",
                "",
                "  enter confirm · esc skip",
            ][..],
            &[
                "  Folder access",
                "  Trust this folder?",
                "",
                "› 1. Trust and continue",
                "  2. Back to Agent Command Center",
                "",
                "  enter continue · esc back · ctrl+c quit",
            ],
            &["  Meet GPT-6 Sol", "", "› 1. Try new model", "  2. Use existing model", "", "  enter/esc confirm · ctrl+c quit"],
            &["  Welcome to Codex", "", "> 1. Sign in with ChatGPT", "  2. Sign in with Device Code", "", "  Press enter to continue"],
        ] {
            assert_eq!(look(held, Provider::Codex, true), Some(AtStart::Held), "{held:?}");
        }
        for held in [
            &[
                " Trust this folder?",
                " Files here can run code without asking.",
                " ❯ No, exit",
                "   Yes, I trust this folder",
                " enter to confirm · esc to cancel",
            ][..],
            &[
                "  New MCP server found in this project: probe",
                "  ❯ Continue without using this MCP server",
                "  enter to confirm · esc to reject",
            ],
            &["  Allow external CLAUDE.md file imports?", "  ❯ No, disable external imports", "  enter to confirm · esc to disable"],
            &[
                " Choose the text style",
                " ❯ ✔ Auto (match terminal)",
                " ↑/↓ to navigate · enter to continue · ctrl+t to disable highlighting",
            ],
            &[
                "  Settings Error",
                "  └ Invalid or malformed JSON (line 1, column 20)",
                "",
                "  ❯ 1. Fix with Claude",
                "    2. Exit and fix manually",
                "    3. Continue without these settings",
                "",
                "  enter to confirm · esc to cancel",
            ],
            // In a quarter of the board.
            &["  ❯ 1. Fix with Claude", "  ↓ 2. Exit and fix manually", "", "  enter to confirm · esc to", "  cancel"],
            &[" ❯ No, exit", "   Yes, I trust this folder", " enter to confirm · esc to cancel", " Trusting: E:\\w… [+76 chars] …proj"],
            &["  ↑/↓ to navigate · enter to", "  continue · ctrl+t to disable", "  highlighting"],
            &[" Select login method:", " ❯ 1. Claude account with subscription", "   2. Anthropic Console account"],
        ] {
            assert_eq!(look(held, Provider::Claude, true), Some(AtStart::Held), "{held:?}");
        }
        let rule = "─".repeat(80);
        let codex = ["  >_ OpenAI Codex (v0.180.0)", &rule, "› ", &rule, "  GPT-5.5 default"];
        let composer = drawn(&[(1, 1, codex[0]), (2, 1, codex[1]), (3, 1, codex[2]), (4, 1, codex[3]), (5, 1, codex[4])], (3, 3));
        let at = |bytes: &[u8]| {
            let mut modes = Modes::default();
            modes.feed(bytes);
            at_start_on(replay(bytes, 20, 80).screen(), 20, 80, Provider::Codex, &modes)
        };
        assert_eq!(at(&composer), Some(AtStart::Prompt));
        let footer = [&composer[..], b"\x1b[6;1H  enter to send \x1b[3;3H"].concat();
        assert_eq!(at(&footer), Some(AtStart::Prompt), "the composer's own footer names keys too");
        let working = [&composer[..], b"\x1b[7;1H  Working (3s \xe2\x80\xa2 esc to interrupt)\x1b[3;3H"].concat();
        assert_eq!(at(&working), Some(AtStart::Neither), "at work");
        assert_eq!(at(&[&composer[..], b"\x1b[?2026h"].concat()), None, "mid-repaint");
        for provider in [Provider::Claude, Provider::Codex] {
            assert_eq!(look(&[], provider, false), Some(AtStart::Neither), "blank");
            assert_eq!(look(&["Entering the folder"], provider, false), Some(AtStart::Neither), "no key named");
            let unread = ["  * a composer drawn anew", "", "  enter to send · esc to clear"];
            assert_eq!(look(&unread, provider, false), Some(AtStart::Neither), "keys, but no prompt known");
            let above = ["  Trust this folder?", "  Press enter for more", "", "  Loading"];
            assert_eq!(look(&above, provider, false), Some(AtStart::Neither), "keys of what is above, not of the end");
        }
    }

    #[test]
    fn claude_codes_composer_is_read_between_its_rules() {
        let rule = "─".repeat(40);
        let read = |parts: &[(u16, u16, &str)], cursor| read_composer(&drawn(parts, cursor), 10, 40, Provider::Claude);
        let empty = read(&[(1, 1, "❯ Reply with just OK."), (6, 1, &rule), (7, 1, "❯ "), (8, 1, &rule)], (7, 3));
        assert_eq!(empty, Some(Composer { text: String::new(), stashed: false, ..Composer::default() }));
        // A lone space is no draft either.
        let space = read(&[(6, 1, &rule), (7, 1, "❯  "), (8, 1, &rule)], (7, 4));
        assert_eq!(space.map(|c| c.text), Some(String::new()));
        let typed = read(&[(5, 1, &rule), (6, 1, "❯ line2"), (7, 1, "  third[Pasted text #1 +29 lines]"), (8, 1, &rule)], (7, 34));
        assert_eq!(typed.map(|c| c.text).as_deref(), Some("line2\nthird[Pasted text #1 +29 lines]"));
        let short = read(&[(9, 1, &rule), (10, 1, "❯ my draft")], (10, 11));
        assert_eq!(short.map(|c| c.text).as_deref(), Some("my draft"), "no room left for the rule under it");
        // The mark as 2.1.325 and 2.1.330 draw it, dim, alone, after
        // another note on its row or before one.
        let dim = |s: &str| format!("\x1b[2m{s}\x1b[0m");
        let gray = read(&[(5, 27, "\x1b[38;5;246mdraft stashed\x1b[0m"), (6, 1, &rule), (7, 1, "❯ "), (8, 1, &rule)], (7, 3));
        assert_eq!(gray.map(|c| c.stashed), Some(true), "drawn gray rather than dim");
        let marks =
            ["› stashed", "draft stashed", "? for shortcuts · › stashed", "? for shortcuts · draft stashed", "draft stashed · goal set"];
        for mark in marks {
            let at = 40 - mark.chars().count() as u16;
            let stashed = read(&[(5, at, &dim(mark)), (6, 1, &rule), (7, 1, "❯ "), (8, 1, &rule)], (7, 3));
            assert_eq!(stashed, Some(Composer { text: String::new(), stashed: true, ..Composer::default() }), "{mark}");
        }
        let typed = read(&[(5, 27, &dim("draft stashed")), (6, 1, &rule), (7, 1, "❯ more"), (8, 1, &rule)], (7, 7));
        assert_eq!(typed, Some(Composer { text: "more".into(), stashed: true, ..Composer::default() }));
        // The words in the conversation are no mark: far above the
        // composer, or right over it in the default color.
        for (row, words) in [(1, dim("draft stashed")), (5, "my draft stashed".to_string())] {
            let plain = read(&[(row, 1, &words), (6, 1, &rule), (7, 1, "❯ "), (8, 1, &rule)], (7, 3));
            assert_eq!(plain, Some(Composer { text: String::new(), stashed: false, ..Composer::default() }), "{words}");
        }
        // A prompt in the conversation, with no rule over it: a dialog has
        // the cursor, not the composer.
        assert_eq!(read(&[(2, 1, "❯ Reply with just OK."), (4, 1, "Do you trust this folder?")], (5, 1)), None);
        let hidden = [drawn(&[(6, 1, &rule), (7, 1, "❯ hi"), (8, 1, &rule)], (7, 5)), b"\x1b[?25l".to_vec()].concat();
        assert_eq!(read_composer(&hidden, 10, 40, Provider::Claude), None);
    }

    #[test]
    fn an_empty_prompt_is_told_with_the_cursor_hidden_as_in_a_helper_with_no_pane() {
        let rule = "─".repeat(40);
        let hidden = |parts: &[(u16, u16, &str)]| [b"\x1b[?25l".to_vec(), drawn(parts, (1, 1))].concat();
        let at = |bytes: &[u8]| at_empty_prompt(bytes, 10, 40, Provider::Claude);
        // What Claude Code 2.1.316 draws: a no-break space, its own caret in reverse.
        let caret = "❯\u{a0}\x1b[7m \x1b[27m\x1b[K";
        assert!(at(&hidden(&[(1, 1, "❯ say hello"), (6, 1, &rule), (7, 1, caret), (8, 1, &rule)])));
        assert!(
            at(&hidden(&[(6, 1, &rule), (7, 1, "❯ \x1b[2mTry something\x1b[22m"), (8, 1, &rule)])),
            "a dim placeholder is nothing typed"
        );
        assert!(at(&hidden(&[(9, 1, &rule), (10, 1, caret)])), "no room left for the rule under it");
        // A quarter pane: the placeholder wraps under the caret, the footer is
        // gone, and the screen ends with the composer or its rule.
        let narrow = |bytes: &[u8]| at_empty_prompt(bytes, 8, 16, Provider::Claude);
        let rule16 = "─".repeat(16);
        let wrapped = "❯\u{a0}\x1b[7m \x1b[27m\x1b[2mTry \"fix lint \x1b[22m";
        assert!(narrow(&hidden(&[(5, 1, &rule16), (6, 1, wrapped), (7, 1, "\x1b[2merrors\"\x1b[22m"), (8, 1, &rule16)])));
        assert!(narrow(&hidden(&[(6, 1, &rule16), (7, 1, wrapped), (8, 1, "\x1b[2merrors\"\x1b[22m")])), "no rule under it");
        assert!(!narrow(&hidden(&[(5, 1, &rule16), (6, 1, caret), (7, 1, "typed text"), (8, 1, &rule16)])), "a draft's next line");
        // After the first-run screens and the auto-mode offer, in a quarter
        // pane: the composer, its placeholder wrapped, the rule, the footer.
        let quarter = |bytes: &[u8]| at_empty_prompt(bytes, 10, 30, Provider::Claude);
        let rule30 = "─".repeat(30);
        let footer = "\x1b[2mmanual mode on · ? for shortcuts\x1b[22m";
        let placeholder = "❯\u{a0}\x1b[7m \x1b[27m\x1b[2mTry \"refactor the move\x1b[22m";
        assert!(quarter(&hidden(&[
            (5, 1, &rule30),
            (6, 1, placeholder),
            (7, 1, "\x1b[2mdialog\"\x1b[22m"),
            (8, 1, &rule30),
            (9, 1, footer)
        ])));
        // As Claude Code 2.1.319 draws a quarter pane, a theme picked at its
        // first start: the rule fills its row, the composer right under it,
        // its placeholder in a gray that is no dim, the caret in reverse on
        // its first letter.
        let live = [
            b"\x1b[?25l".to_vec(),
            drawn(
                &[
                    (1, 1, " \u{259d}\u{259d} \u{259d}\u{259d}   Claude Ultra"),
                    (2, 1, "E:\\Codebase\\F"),
                    (3, 1, "ixture\u{2026}"),
                    (7, 1, &"\u{2500}".repeat(24)),
                    (8, 1, "\u{276f} \x1b[7mT\x1b[27m\x1b[38;5;246mry \"write a test for\u{2026}\x1b[39m"),
                ],
                (1, 1),
            ),
        ]
        .concat();
        assert!(at_empty_prompt(&live, 9, 24, Provider::Claude), "the live run's composer, placeholder gray");
        // The same with the caret a space before the placeholder.
        let spaced = [
            b"\x1b[?25l".to_vec(),
            drawn(&[(7, 1, &"\u{2500}".repeat(24)), (8, 1, "\u{276f}\u{a0}\x1b[7m \x1b[27m\x1b[90mTry \"fix it\"\x1b[39m")], (1, 1)),
        ]
        .concat();
        assert!(at_empty_prompt(&spaced, 9, 24, Provider::Claude));
        // A caret after typed words is a draft.
        let typed =
            [b"\x1b[?25l".to_vec(), drawn(&[(7, 1, &"\u{2500}".repeat(24)), (8, 1, "\u{276f} Try \"mine\x1b[7m \x1b[27m")], (1, 1))]
                .concat();
        assert!(!at_empty_prompt(&typed, 9, 24, Provider::Claude));
        // The person's own `Try "mine"`, the caret moved to its start: drawn in
        // the default foreground, it is text, hidden cursor or not.
        let theirs =
            [b"\x1b[?25l".to_vec(), drawn(&[(7, 1, &"\u{2500}".repeat(24)), (8, 1, "\u{276f} \x1b[7mT\x1b[27mry \"mine\"")], (1, 1))]
                .concat();
        assert!(!at_empty_prompt(&theirs, 9, 24, Provider::Claude), "a draft that reads like the placeholder");
        let theirs_focused = drawn(&[(7, 1, &"\u{2500}".repeat(24)), (8, 1, "\u{276f} \x1b[7mT\x1b[27mry \"mine\"")], (8, 3));
        assert_eq!(read_composer(&theirs_focused, 9, 24, Provider::Claude).map(|c| c.text).as_deref(), Some("Try \"mine\""));
        // The cursor where a focused pane has it, on the caret: read as empty.
        let focused = drawn(&[(7, 1, &"\u{2500}".repeat(24)), (8, 1, "\u{276f} \x1b[7mT\x1b[27m\x1b[90mry \"x\"\x1b[39m")], (8, 3));
        assert_eq!(read_composer(&focused, 9, 24, Provider::Claude).map(|c| c.text), Some(String::new()));
        // Shrunk to three rows: the composer first, its placeholder, its rule.
        let tiny = |bytes: &[u8]| at_empty_prompt(bytes, 3, 16, Provider::Claude);
        assert!(tiny(&hidden(&[(1, 1, wrapped), (2, 1, "\x1b[2merrors\"\x1b[22m"), (3, 1, &rule16)])));
        assert!(!tiny(&hidden(&[(1, 1, "❯ say hello"), (3, 1, "working")])), "a prompt in the conversation is no composer");
        assert!(!at(&hidden(&[(6, 1, &rule), (7, 1, "❯ a draft"), (8, 1, &rule)])), "text in it");
        assert!(!at(&hidden(&[(3, 1, "Use this API key?"), (5, 1, "❯ No (recommended)"), (6, 1, "  Yes")])), "a dialog's choice");
        assert!(!at(&hidden(&[(1, 1, "❯ say hello"), (3, 1, "working")])), "a prompt in the conversation, with no composer under it");
        assert!(!at(b""), "not drawn yet");
        // The cursor where a pane has it: the composer as `read_composer` has it.
        assert!(at(&drawn(&[(6, 1, &rule), (7, 1, "❯ "), (8, 1, &rule)], (7, 3))));
        // Codex has one way of showing it, the cursor at its caret.
        assert!(at_empty_prompt(&drawn(&[(6, 1, "› "), (8, 1, "? for shortcuts")], (6, 3)), 10, 40, Provider::Codex));
        assert!(!at_empty_prompt(&drawn(&[(6, 1, "› a draft"), (8, 1, "? for shortcuts")], (6, 10)), 10, 40, Provider::Codex));
        assert!(
            !at_empty_prompt(&hidden(&[(6, 1, "› "), (8, 1, "? for shortcuts")]), 10, 40, Provider::Codex),
            "not by the cursor, not at all"
        );
    }

    /// Claude Code 2.1.357 as captured at 100 columns after a "Not logged in"
    /// error, in a dark, a light and an ANSI theme, with the focus and
    /// without; and the drafts it draws in colors of their own.
    #[test]
    fn claude_codes_placeholder_is_told_by_its_look_not_its_words() {
        let rule = "─".repeat(60);
        let shown = |input: &str, hidden: bool| {
            let mut bytes = drawn(&[(6, 1, &rule), (7, 1, &format!("❯\u{a0}{input}\x1b[m")), (8, 1, &rule)], (7, 3));
            bytes.extend_from_slice(if hidden { b"\x1b[?25l" } else { b"" });
            bytes
        };
        let empty = |input: &str, hidden| at_empty_prompt(&shown(input, hidden), 10, 60, Provider::Claude);
        for (theme, focused, unfocused) in [
            ("dark", "\x1b[7mO\x1b[27m\x1b[2mnce fixed, send a message", "\x1b[2mOnce fixed, send a message"),
            ("light", "\x1b[7mO\x1b[27m\x1b[38;2;95;95;95mnce fixed, send a message", "\x1b[38;2;95;95;95mOnce fixed, send a message"),
            ("ansi gray", "\x1b[7mO\x1b[27m\x1b[90mnce fixed, send a message", "\x1b[90mOnce fixed, send a message"),
        ] {
            for hidden in [false, true] {
                assert!(empty(focused, hidden), "{theme}, cursor hidden: {hidden}");
                assert!(empty(unfocused, hidden), "{theme} without the focus, cursor hidden: {hidden}");
            }
        }
        for (draft, input) in [
            ("a command, the caret at its start", "\x1b[7m/\x1b[27mcompact"),
            ("a command", "\x1b[38;2;177;185;249m/compact\x1b[39m\x1b[7m \x1b[27m"),
            ("a command in a light theme", "\x1b[38;2;76;76;238m/compact"),
            ("a word drawn in hues", "\x1b[7mu\x1b[27m\x1b[38;2;235;95;87mltra\x1b[38;2;245;139;87mthink\x1b[39m now"),
            ("only the word in hues", "\x1b[7mu\x1b[27m\x1b[38;2;235;95;87mltra\x1b[38;2;245;139;87mthink"),
            ("words", "\x1b[7mo\x1b[27mnce fixed, send a message"),
            ("one letter under the caret", "\x1b[7mo\x1b[27m"),
            ("a paste, the caret at its start", "\x1b[7m[\x1b[27mPasted text #1 +29 lines]"),
            ("a command being completed", "/com\x1b[7mp\x1b[27m\x1b[2mact"),
        ] {
            for hidden in [false, true] {
                assert!(!empty(input, hidden), "{draft}, cursor hidden: {hidden}");
            }
        }
        // Wrapped in a narrow pane; and a draft's second row in the default color.
        let rule16 = "─".repeat(16);
        let narrow = |second: &str| {
            let first = "❯\u{a0}\x1b[7mO\x1b[27m\x1b[38;2;95;95;95mnce fixed,\x1b[m";
            read_composer(&drawn(&[(5, 1, &rule16), (6, 1, first), (7, 1, second), (8, 1, &rule16)], (6, 3)), 10, 16, Provider::Claude)
        };
        assert_eq!(narrow("  \x1b[38;2;95;95;95msend a message\x1b[m").map(|c| c.text), Some(String::new()));
        assert!(narrow("  and my words").is_some_and(|c| c.text.contains("and my words")));
    }

    /// 2.1.358 with NO_COLOR, 30 × 100: only the caret and the notes' place tell
    /// the CLI's own text and marks. Codex keeps its placeholder dim.
    #[test]
    fn without_color_the_caret_says_what_may_be_the_clis_own() {
        macro_rules! shows {
            ($name:literal, $provider:expr) => {
                read_composer(include_bytes!(concat!("../../fixtures/terminal/", $name, ".ansi")), 30, 100, $provider).unwrap()
            };
        }
        let own = |text: &str, stashed| Composer { text: text.into(), stashed, caret: Caret::First };
        let placeholder = shows!("claude-2.1.358-nocolor-placeholder-conpty", Provider::Claude);
        assert_eq!(placeholder, own("Try \"fix lint errors\"", false));
        assert_eq!(shows!("claude-2.1.358-nocolor-stashed-conpty", Provider::Claude), own("Try \"fix lint errors\"", true));
        assert_eq!(shows!("claude-2.1.358-nocolor-suggestion-conpty", Provider::Claude), own("run it", false));
        assert_eq!(shows!("claude-2.1.358-nocolor-draft-home-conpty", Provider::Claude), own("alpha beta", false));
        assert_eq!(shows!("codex-0.180.0-nocolor-placeholder-conpty", Provider::Codex), Composer::default());
        // Its cursor hidden, the caret is the one letter in reverse.
        let screen = replay(include_bytes!("../../fixtures/terminal/claude-2.1.358-nocolor-queued-linux.ansi"), 30, 100);
        let queued = composer_seen_on(screen.screen(), 30, 100, Provider::Claude, &Modes::default());
        assert_eq!(queued, Some(own("Press up to edit queued messages", false)));

        let rule = "─".repeat(40);
        let at = |note: (u16, u16, &str), text: &str, column: u16| {
            let screen = drawn(&[note, (6, 1, &rule), (7, 1, text), (8, 1, &rule)], (7, column));
            read_composer(&screen, 20, 40, Provider::Claude).unwrap()
        };
        assert_eq!(at((1, 1, ""), "❯ typed", 8).caret, Caret::Typed, "the caret after it");
        let gray = drawn(&[(6, 1, &format!("\x1b[38;5;8m{rule}\x1b[m")), (7, 1, "❯ typed"), (8, 1, &rule)], (7, 3));
        let gray = read_composer(&gray, 20, 40, Provider::Claude).unwrap();
        assert_eq!(gray.caret, Caret::Typed, "in color its own text has a look");
        assert_eq!(at((1, 1, ""), "❯ \x1b[7mt\x1b[27my\x1b[7mp\x1b[27med", 3).caret, Caret::Typed, "part of it selected");
        // Without the focus Linux draws none; the cursor, hidden, is there still.
        let hidden = |row: u16, column: u16| {
            let bytes = drawn(&[(6, 1, &rule), (7, 1, "❯ typed"), (8, 1, &rule), (1, 1, "\x1b[?25l")], (row, column));
            composer_seen_on(replay(&bytes, 20, 40).screen(), 20, 40, Provider::Claude, &Modes::default()).map(|c| c.caret)
        };
        assert_eq!(hidden(7, 3), Some(Caret::First));
        assert_eq!(hidden(7, 8), Some(Caret::Hidden));
        assert_eq!(hidden(3, 8), Some(Caret::Away));
        macro_rules! unfocused {
            ($name:literal) => {{
                let screen = replay(include_bytes!(concat!("../../fixtures/terminal/", $name, ".ansi")), 30, 100);
                composer_seen_on(screen.screen(), 30, 100, Provider::Claude, &Modes::default()).unwrap()
            }};
        }
        let queued = unfocused!("claude-2.1.358-nocolor-queued-unfocused-linux");
        assert_eq!(queued, own("Press up to edit queued messages", false));
        let draft = unfocused!("claude-2.1.358-nocolor-draft-unfocused-linux");
        assert_eq!(draft, Composer { text: "alpha beta".into(), stashed: false, caret: Caret::Hidden });
        assert!(at((5, 26, "draft stashed"), "❯ ", 3).stashed);
        assert!(at((5, 15, "◐ medium · draft stashed"), "❯ ", 3).stashed);
        assert!(!at((5, 1, "of a draft stashed"), "❯ ", 3).stashed, "a line of the conversation");
        assert!(!at((4, 26, "draft stashed"), "❯ ", 3).stashed, "not where the notes stand");
    }

    /// The agents view's own composer is known by its words where they have no
    /// look: a message there would start a session.
    #[test]
    fn without_color_the_agents_view_is_told_by_its_words() {
        let rule = "─".repeat(40);
        let view = |text: &str, column| {
            let bytes = drawn(&[(6, 1, &rule), (7, 1, text), (8, 1, &rule)], (7, column));
            agents_view(replay(&bytes, 20, 40).screen(), 20, 40, Provider::Claude, &Modes::default())
        };
        assert!(view("❯ describe a task for a new session", 3));
        assert!(view("❯ describe a task for a n…", 3));
        assert!(!view("❯ describe a task for a new session", 38), "typed, the caret after it");
        assert!(!view("❯ describe the plan", 3));
    }

    /// Text in a composer without the focus is no start-up prompt, whatever it
    /// says.
    #[test]
    fn a_claude_draft_that_quotes_a_start_up_prompt_is_none() {
        let rule = "─".repeat(60);
        let draft = "❯ 1. Settings Error: what does Enter do there?";
        let bytes = [drawn(&[(6, 1, &rule), (7, 1, draft), (8, 1, &rule), (9, 3, "esc to clear")], (7, 3)), b"\x1b[?25l".to_vec()].concat();
        let mut modes = Modes::default();
        modes.feed(&bytes);
        assert_eq!(at_start_on(replay(&bytes, 10, 60).screen(), 10, 60, Provider::Claude, &modes), Some(AtStart::Prompt));
    }

    #[test]
    fn codex_keeps_the_warning_and_footer_outside_the_composer() {
        // ConPTY, 30 x 100. Only the working folder is anonymized.
        let rule = format!("\x1b[38;5;244m{}\x1b[0m", "─".repeat(100));
        let read = |input: &str, cursor| {
            let prompt = format!("\x1b[1m›\x1b[C{input}\x1b[0m");
            let bytes = drawn(
                &[
                    (1, 1, "\x1b[?1049h"),
                    (24, 66, "\x1b[38;5;179m⚠ weekly limit: 50% left · /status\x1b[0m"),
                    (25, 1, &rule),
                    (26, 1, &prompt),
                    (27, 1, &rule),
                    (28, 3, "\x1b[38;5;223mGPT-6.3-Astra low \x1b[m· \x1b[38;5;151mC:\\src\\test-build\\live-chat-"),
                    (29, 3, "cm123456789\x1b[m"),
                    (30, 3, "\x1b[1m←\x1b[m for agents · \x1b[1m?\x1b[C\x1b[mfor\x1b[Cshortcuts"),
                    (30, 76, "⚠\x1b[C\x1b[38;5;179m1 warning\x1b[C\x1b[m·\x1b[C\x1b[1mf2\x1b[C\x1b[mto\x1b[Cview"),
                ],
                cursor,
            );
            read_composer(&bytes, 30, 100, Provider::Codex).map(|c| c.text)
        };
        assert_eq!(read("\x1b[2mAsk Codex to do anything", (26, 3)).as_deref(), Some(""));
        assert_eq!(read("\x1b[mdraft123", (26, 11)).as_deref(), Some("draft123"));
        assert_eq!(read("\x1b[36;22m[Pasted Content 1000 chars]", (26, 30)).as_deref(), Some("[Pasted Content 1000 chars]"));
        assert_eq!(read("\x1b[mdraft123", (30, 3)), None);
        assert_eq!(read("\x1b[2mAsk Codex to do anything", (30, 21)), None, "Ctrl+R search has the cursor");
    }

    #[test]
    fn codex_0178_reads_both_prompt_marks_with_and_without_rules() {
        // ConPTY at 30 x 100, then 22 x 72. Low with TERM=xterm had
        // blank padding. Ultra with xterm-256color had both rules.
        for (mark, framed) in [("\x1b[1m›", false), ("\x1b[1m›", true), ("\x1b[1;38;5;141m»", true)] {
            for (rows, cols, top) in [(30, 100, 27), (22, 72, 18)] {
                let rule = if framed { "─".repeat(cols as usize) } else { String::new() };
                let read = |input: &str, cursor, hint| {
                    let prompt = format!("{mark}\x1b[m {input}\x1b[m");
                    let bytes = drawn(
                        &[
                            (1, 1, "\x1b[?1049h"),
                            (top - 3, 3, "Local  \x1b[1mctrl+x b\x1b[22;2m cycle\x1b[m"),
                            (top - 1, 1, &rule),
                            (top, 1, &prompt),
                            (top + 1, 1, &rule),
                            (top + 2, 3, "GPT-6.3-Astra low · C:\\src"),
                            (rows, 3, hint),
                        ],
                        cursor,
                    );
                    read_composer(&bytes, rows, cols, Provider::Codex).map(|c| c.text)
                };
                let empty = "\x1b[2mAsk Codex to do anything";
                assert_eq!(read(empty, (top, 3), "← for agents · ? for shortcuts").as_deref(), Some(""));
                assert_eq!(read("\x1b[2m↑", (top, 3), ""), None);
                assert_eq!(read("\x1b[2m↓", (top, 3), ""), None);
                assert_eq!(read("↑↓", (top, 5), "").as_deref(), Some("↑↓"));
                assert_eq!(read("draft178", (top, 11), "").as_deref(), Some("draft178"));
                let paste = "\x1b[36m[Pasted Content 1000 chars]";
                assert_eq!(read(paste, (top, 30), "").as_deref(), Some("[Pasted Content 1000 chars]"));
                assert_eq!(read(empty, (rows, 21), "\x1b[2mreverse-i-search: "), None);
                assert_eq!(read(empty, (top + 2, 3), ""), None);
            }
        }
    }

    #[test]
    fn codex_0178_filled_prompt_moves_down_when_typing_hides_the_footer() {
        // Guest PTY, 30 x 100, after the GPUI test pane answered OSC 10/11.
        // Only the composer and footer of the first frame and the updates
        // through the first draft. The live mark was the single chevron.
        let empty = include_str!("../../fixtures/terminal/codex-0.178.0-filled-empty.ansi");
        let draft = include_str!("../../fixtures/terminal/codex-0.178.0-filled-draft.ansi");
        let read = |s: &str| read_composer(s.as_bytes(), 30, 100, Provider::Codex).map(|c| c.text);
        assert_eq!(read(empty).as_deref(), Some(""));
        assert_eq!(read(&format!("{empty}{draft}")).as_deref(), Some("draft178"));

        for prefix in ["", "\x1b[?1049h"] {
            let ultra = empty.replace("\x1b[?1049h", prefix).replace('›', "»");
            assert_eq!(read(&ultra).as_deref(), Some(""));
            assert_eq!(read(&format!("{ultra}{}", draft.replace('›', "»"))).as_deref(), Some("draft178"));
            assert_eq!(read(&ultra.replace("Ask Codex to do anything", "↑")), None);
            assert_eq!(read(&format!("{ultra}\x1b[28;4H")), None);
        }
    }

    #[test]
    fn codex_0178_a_lone_ultra_mark_on_the_primary_screen_is_inconclusive() {
        let bytes = drawn(&[(5, 1, "\x1b[1m» ")], (5, 3));
        assert_eq!(read_composer(&bytes, 10, 60, Provider::Codex), None);
    }

    #[test]
    fn codex_0178_a_blank_ultra_prompt_above_a_draft_is_inconclusive() {
        let padding = format!("\x1b[48;5;237m{}\x1b[m", " ".repeat(60));
        let bytes = drawn(
            &[
                (3, 1, &padding),
                (4, 1, "\x1b[48;5;237;1m» \x1b[m"),
                (5, 1, &padding),
                (6, 1, "\x1b[48;5;237m  draft\x1b[m"),
                (7, 1, &padding),
            ],
            (4, 3),
        );
        assert_eq!(read_composer(&bytes, 10, 60, Provider::Codex), None);
    }

    fn padded_codex(input: &str, column: u16) -> Option<Composer> {
        let prompt = format!("\x1b[1m› \x1b[22;2m{input}\x1b[m");
        let bytes = drawn(&[(1, 1, "\x1b[?1049h"), (5, 1, &prompt)], (5, column));
        read_composer(&bytes, 10, 60, Provider::Codex)
    }

    #[test]
    fn codex_0178_a_search_is_not_a_placeholder() {
        assert_eq!(padded_codex("reverse-i-search: ", 21), None);
    }

    #[test]
    fn codex_dim_words_at_the_caret_are_a_placeholder_whatever_they_say() {
        // The second is in the 0.180.0 binary beside the first.
        for words in ["Ask Codex to do anything", "Ask a follow-up question"] {
            assert_eq!(padded_codex(words, 3).map(|c| c.text), Some(String::new()), "{words}");
        }
        for not in ["↑ more", "↓", ""] {
            assert_eq!(padded_codex(not, 3), None, "{not:?}");
        }
    }

    #[test]
    fn codex_0178_the_empty_caret_must_be_at_the_start() {
        assert_eq!(padded_codex("Ask Codex to do anything", 21), None);
    }

    #[test]
    fn codex_0178_an_up_arrow_can_hide_a_draft() {
        assert_eq!(padded_codex("↑", 3), None);
    }

    #[test]
    fn codex_0178_plain_padding_cannot_identify_a_continuation_after_a_blank_line() {
        let bytes = drawn(&[(1, 1, "\x1b[?1049h"), (4, 1, "\x1b[1m› \x1b[mfirst"), (6, 3, "second")], (6, 9));
        assert_eq!(read_composer(&bytes, 10, 60, Provider::Codex), None);
    }

    #[test]
    fn codex_needs_more_than_a_mark_on_the_alternate_screen() {
        let rule = "─".repeat(60);
        let read = |above, prompt, below| {
            let parts = [(1, 1, "\x1b[?1049h"), (4, 1, above), (5, 1, prompt), (6, 1, below)];
            read_composer(&drawn(&parts, (5, 3)), 10, 60, Provider::Codex)
        };
        let empty = "\x1b[1m› \x1b[22;2mAsk Codex to do anything\x1b[m";
        assert_eq!(read("", "\x1b[1m› ", ""), None);
        assert_eq!(read("", "› draft", ""), None);
        assert_eq!(read("", "\x1b[2m› history", ""), None);
        assert_eq!(read("", empty, &rule), None);
        assert_eq!(read(&rule, empty, ""), None);
        assert_eq!(read("─ Worked for 1m ───", empty, ""), None);
        assert_eq!(read(&rule, "» draft", &rule), None);
    }

    #[test]
    fn codex_0178_reads_the_padded_composer_through_blank_lines() {
        // The fill as 256-color and as 24-bit, which Codex may paint once
        // COLORTERM says the terminal has it: the reader compares cells.
        for bg in ["48;5;237", "48;2;58;58;58"] {
            padded_composer_through_blank_lines(bg);
        }
    }

    fn padded_composer_through_blank_lines(bg: &str) {
        let padding = format!("\x1b[{bg}m{}\x1b[m", " ".repeat(72));
        let second = format!("\x1b[{bg}m  second\x1b[m");
        let read = |input: &str, cursor| {
            let prompt = format!("\x1b[{bg};1m›\x1b[22m {input}\x1b[m");
            let bytes = drawn(
                &[
                    (1, 1, "\x1b[?1049h"),
                    (14, 3, "⚠ weekly limit: 50% left · /status"),
                    (15, 1, &padding),
                    (16, 1, &prompt),
                    (17, 1, &padding),
                    (18, 1, &second),
                    (19, 1, &padding),
                    (20, 3, "GPT-6.3-Astra low · C:\\src"),
                    (21, 3, "← for agents · ? for shortcuts"),
                    (22, 3, "⚠ 1 warning · f2 to view"),
                ],
                cursor,
            );
            read_composer(&bytes, 22, 72, Provider::Codex).map(|c| c.text)
        };
        assert_eq!(read("first", (18, 9)).as_deref(), Some("first\n\nsecond"));
        assert_eq!(read("", (16, 3)).as_deref(), Some("second"));
        assert_eq!(read("first", (19, 3)), None);
        assert_eq!(read("first", (20, 3)), None);
    }

    #[test]
    fn codex_rules_can_leave_the_last_column_blank() {
        let read = |len| {
            let rule = "─".repeat(len);
            let parts = [(1, 1, "\x1b[?1049h"), (4, 1, rule.as_str()), (5, 1, "› "), (6, 1, &rule), (7, 1, "  footer")];
            at_empty_prompt(&drawn(&parts, (5, 3)), 10, 60, Provider::Codex)
        };
        assert!(read(59));
        assert!(read(58));
        assert!(!read(57));
    }

    #[test]
    fn a_blank_row_ends_only_an_unframed_codex_composer() {
        let rule = "─".repeat(60);
        let read = |above: &str, cursor| {
            let rows = [(4, 1, above), (5, 1, "› first"), (7, 3, "second"), (8, 1, rule.as_str()), (9, 3, "footer")];
            read_composer(&drawn(&rows, cursor), 10, 60, Provider::Codex).map(|c| c.text)
        };
        assert_eq!(read(&rule, (7, 9)).as_deref(), Some("first\n\nsecond"));
        assert_eq!(read("─ Worked for 1m 22s ─────────", (5, 8)).as_deref(), Some("first"));
    }

    #[test]
    fn codexs_composer_leaves_its_dim_placeholder_out() {
        let read = |parts: &[(u16, u16, &str)], cursor| read_composer(&drawn(parts, cursor), 10, 60, Provider::Codex);
        let history = (2, 1, "\x1b[2m› \x1b[22mReply with just OK.");
        let footer = (9, 1, "  GPT-6.1-Sol low · C:\\src");
        let empty = read(&[history, (6, 1, "› \x1b[2mAsk Codex to do anything\x1b[22m"), footer], (6, 3));
        assert_eq!(empty, Some(Composer { text: String::new(), stashed: false, ..Composer::default() }));
        let typed = read(&[history, (6, 1, "› hello world"), (7, 1, "  second"), footer], (7, 9));
        assert_eq!(typed.map(|c| c.text).as_deref(), Some("hello world\nsecond"));
        // The cursor on a prompt in the conversation, drawn dim: not a composer.
        assert_eq!(read(&[history, footer], (2, 3)), None);
    }

    #[test]
    fn a_paste_is_text_line_breaks_and_all_across_writes() {
        // Its Enter is text it pastes, not a send.
        assert_eq!(draft_after(0, "\x1b[200~Try \"mine\"\r\x1b[201~") & !DRAFT_FLAGS, 11);
        // Split across writes: the paste goes on in the next.
        let s = draft_after(0, "\x1b[200~one\r");
        assert!(s & DRAFT_PASTE != 0);
        let s = draft_after(s, "two\r\x1b[201~");
        assert_eq!((s & !DRAFT_FLAGS, s & DRAFT_PASTE), (8, 0), "closed by its end marker");
        // After it, an Enter sends again.
        assert_eq!(draft_after(s, "\r") & !DRAFT_FLAGS, 0);
    }

    #[test]
    fn a_paste_whose_end_never_came_is_over_after_a_pause_its_text_kept() {
        let open = draft_after(0, "\x1b[200~half a paste");
        assert!(open & DRAFT_PASTE != 0);
        assert_eq!(paste_lapsed(open, 1_000, 1_500), open, "still coming");
        let over = paste_lapsed(open, 1_000, 1_000 + PASTE_LAPSE_MS);
        assert_eq!((over & DRAFT_PASTE, over & !DRAFT_FLAGS), (0, 12), "over, what it pasted still a draft");
        // An Enter after it sends again, as one does.
        assert_eq!(draft_after(over, "\r") & !DRAFT_FLAGS, 0);
    }

    #[test]
    fn a_person_at_the_keys_is_told_from_what_the_terminal_sends_itself() {
        for person in ["a", "\r", "\x1b[200~text\x1b[201~", "\x1bx", "\x1b[15~", "\x1b[3~"] {
            assert!(typed_by_person(person), "{person:?}");
        }
        for terminal in
            ["\x1b", "\x1b[A", "\x1bOB", "\x1b[I", "\x1b[O", "\x1b[<35;1;14M", "\x1b[12;3R", "\x1b[?62;22c", "\x1b]11;rgb:0/0/0\x07", ""]
        {
            assert!(!typed_by_person(terminal), "{terminal:?}");
        }
    }

    #[test]
    fn a_draft_is_what_was_typed_since_enter() {
        assert_eq!(draft_after(0, "abc"), 3);
        assert_eq!(draft_after(3, "\x7f"), 2);
        assert_eq!(draft_after(2, "\r"), 0);
        assert_eq!(draft_after(0, "\x1b[A\x1b[I\x1b[<35;1;14M\x1bOP"), 0, "keys that type nothing");
        assert_eq!(draft_after(0, "\x1b[200~hi\x1b[201~"), 2, "a paste is text");
        assert_eq!(draft_after(5, "\x03"), 0);
        assert_eq!(draft_after(5, "\x15"), 0);
        // lang-check: allow
        assert_eq!(draft_after(0, "привет"), 6);
        assert_eq!(draft_after(1, "\x7f\x7f\x7f"), 0);
        // A backslash and Enter, one key per write: a second line, not a send.
        let s = draft_after(draft_after(0, "ab\\"), "\r");
        assert_eq!(s & !DRAFT_FLAGS, 4);
        assert_eq!(draft_after(draft_after(s, "c"), "\r"), 0);
    }

    #[test]
    fn the_answer_is_where_the_cursor_stands() {
        assert_eq!(cursor_at(b"", 30, 100), (0, 0));
        assert_eq!(cursor_at(b"hello\r\nab", 30, 100), (1, 2));
        assert_eq!(cursor_at(b"\x1b[5;7H", 30, 100), (4, 6));
    }
}

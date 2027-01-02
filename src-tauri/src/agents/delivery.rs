//! `tonarius_session_send`, and typing into a terminal: one writer per terminal at a time
//! (`TypingInto`), a person's draft put aside and back. Every terminal is a chat
//! of the person's (helpers run in the background); text that cannot go in yet
//! is held (held.rs).

use crate::agents::admission::{command_reach_now, plain_text};
use crate::agents::ask::{live, state_of};
use crate::agents::handover::handovers_of;
use crate::agents::held::{hold, words};
use crate::agents::owed::{owe_sent, seen, Asked};
use crate::agents::read::send_cursor;
use crate::agents::registry::{authorize_send, is_mine, label, reg};
use crate::provider::Provider;
use crate::throttle::now_ms;
use serde::Serialize;
use std::sync::{Condvar, Mutex, OnceLock};

/// Enter, sent after the text so the TUI sees a paste and then a keypress.
/// Both CLIs treat bytes arriving in a quick burst as one paste, and an Enter
/// inside the burst as a newline in it: at 80 ms Codex 0.157 left the text
/// sitting in its composer. Well past the burst window, then.
pub(super) const ENTER_GAP: std::time::Duration = std::time::Duration::from_millis(400);

/// Text Tonarius types into Codex on Windows goes in as one key event a
/// character, which Codex takes in at its own pace and holds as a paste until
/// the last has come; an Enter that comes in before it is through, or within
/// 120 ms of it, is a newline in the paste. Seen on 0.171.0: 7,800 characters
/// took between 5 and 15 s, and the Enter at 400 ms and the second one at
/// 3.4 s both went into the paste. So the Enter waits for the composer to
/// show the text and stay as it is for ENTER_GAP, for this long at most.
const KEYS_TAKEN_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
/// Where the composer cannot be read, the Enter waits ENTER_GAP and this
/// much per character instead, about twice what Codex took above.
const KEY_EVENT_TIME: std::time::Duration = std::time::Duration::from_micros(2000);

/// Whether text typed as key events has been taken in: what `read` gives
/// (the composer's text, None where there is no composer to read) is not
/// empty and has not changed for `quiet`. False once `limit` has passed, or
/// `blind` with no composer read at all.
fn taken_in(
    mut read: impl FnMut() -> Option<String>,
    quiet: std::time::Duration,
    blind: std::time::Duration,
    limit: std::time::Duration,
) -> bool {
    let begun = std::time::Instant::now();
    let (mut last, mut since, mut seen) = (None::<String>, begun, false);
    loop {
        let now = read();
        seen |= now.is_some();
        if now != last {
            (last, since) = (now, std::time::Instant::now());
        } else if last.as_deref().is_some_and(|t| !t.is_empty()) && since.elapsed() >= quiet {
            return true;
        }
        if begun.elapsed() >= limit || (!seen && begun.elapsed() >= blind) {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// If no turn has begun this long after Enter, Enter is pressed once more, on a
/// composer that still holds the text (`still_holds`).
const ENTER_RETRY: std::time::Duration = std::time::Duration::from_secs(3);

/// The same for text typed into a running session: a turn should begin
/// within a few samples of Enter.
const SEND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(12);

/// The disk is read for the records every 5 s; the probes here look between reads
/// so the answer comes as soon as the verdict is in.
pub(super) const POLL: std::time::Duration = std::time::Duration::from_millis(500);

/// The rendered screen as an agent gets it: the last lines of the terminal,
/// enough to read a dialog, not a transcript.
const SCREEN_LINES: usize = 40;

/// The same for `send`, whose text is held until then: a person who
/// stopped typing this long ago has likely paused.
pub(super) const SEND_TYPING_MS: u64 = 5_000;

/// How long a tool call waits for other text Tonarius is typing into the same
/// terminal: more than a notice takes to go in, a draft put aside and back
/// included, and its turn to start (SEND_TIMEOUT).
pub(super) const TYPING_WAIT: std::time::Duration = std::time::Duration::from_secs(25);

/// How long Claude Code gets to show a draft put aside, or back, after the
/// key that does it.
const STASH_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

/// How long Claude Code gets to draw its stash mark once the composer has
/// emptied: the two may come in separate frames.
const MARK_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// A terminal Tonarius is typing into, for as long as this is held, whatever it is
/// typing: a notice, a send, a held send, an answer. Text goes in as a paste and
/// an Enter 400 ms later, with a draft put aside first and brought back after,
/// and anything else typed in between lands in it or breaks the draft's return.
/// Held until the turn the text starts has begun, which a notice does off the
/// notifier's loop: one slow caller is not to keep the others waiting.
pub(super) struct TypingInto(String);

impl TypingInto {
    pub(super) fn all() -> &'static (Mutex<std::collections::HashSet<String>>, Condvar) {
        static T: OnceLock<(Mutex<std::collections::HashSet<String>>, Condvar)> = OnceLock::new();
        T.get_or_init(Default::default)
    }

    /// The terminal if nothing else is typing into it now.
    pub(super) fn claim(id: &str) -> Option<TypingInto> {
        Self::all().0.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string()).then(|| TypingInto(id.to_string()))
    }

    /// The terminal once what is typing into it is done, for a tool call that
    /// has text to put in now; None if that takes longer than `timeout`.
    pub(super) fn wait_for(id: &str, timeout: std::time::Duration) -> Option<TypingInto> {
        let (m, cv) = Self::all();
        let deadline = std::time::Instant::now() + timeout;
        let mut typing = m.lock().unwrap_or_else(|e| e.into_inner());
        while !typing.insert(id.to_string()) {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return None;
            }
            typing = cv.wait_timeout(typing, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        Some(TypingInto(id.to_string()))
    }

    pub(super) fn under_way(id: &str) -> bool {
        Self::all().0.lock().unwrap_or_else(|e| e.into_inner()).contains(id)
    }
}

impl Drop for TypingInto {
    fn drop(&mut self) {
        let (m, cv) = Self::all();
        m.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
        cv.notify_all();
    }
}

/// The screen says the CLI did not know the slash command `text` opens with.
/// Claude Code answers an unknown one on the spot and starts no turn, so
/// there is no start to wait out.
pub(super) fn unknown_command(pty: &crate::pty::PtyManager, id: &str, text: &str) -> bool {
    let Some(cmd) = text.trim_start().strip_prefix('/').and_then(|rest| rest.split_whitespace().next()) else {
        return false;
    };
    pty.screen(id).is_some_and(|s| s.contains(&format!("Unknown command: /{cmd}")))
}

/// The last lines of a session's terminal, for a caller that has to see
/// what a session is stuck on.
pub(super) fn screen_of(pty: &crate::pty::PtyManager, id: &str) -> Option<String> {
    // A helper with no terminal has what it did instead.
    if crate::background::has(id) {
        return crate::background::screen(id, SCREEN_LINES);
    }
    let full = pty.screen(id)?;
    let lines: Vec<&str> = full.lines().collect();
    let from = lines.len().saturating_sub(SCREEN_LINES);
    Some(lines[from..].join("\n"))
}

/// True once the session has begun a turn — or finished one — since
/// `after_turn` turns had ended.
fn has_started(pty: &crate::pty::PtyManager, id: &str, after_turn: u32) -> bool {
    use crate::activity::Turn;
    crate::activity::turn_state(id).is_some_and(|t| match t.turn {
        Turn::Busy => turn_on(pty, id, Some(t.turn)) == Some(Turn::Busy),
        // A permission prompt is inside a turn: one that comes up before the
        // first sample has seen the session busy is still a start. One the
        // CLI starts with is in none.
        Turn::Waiting => turn_on(pty, id, Some(t.turn)) == Some(Turn::Waiting) && !crate::activity::held_at_start(id),
        Turn::Idle => false,
    } || t.turns_ended > after_turn)
}

/// The turn a chat is in, as text typed into it goes by: `turn` as recorded,
/// but for a CLI not heard from yet. What it does is not known, which the record
/// counts as at work, or it is still that of the CLI before it, or of a prompt
/// answered since; at its composer it has begun none. Taken for a turn, an Enter
/// it missed would never be looked into, and the text would stay in the
/// composer, counted as delivered.
pub(super) fn turn_on(pty: &crate::pty::PtyManager, id: &str, turn: Option<crate::activity::Turn>) -> Option<crate::activity::Turn> {
    use crate::activity::Turn;
    use crate::pty::AtStart;
    let none_yet = matches!(turn, Some(Turn::Busy | Turn::Waiting))
        && pty.probe(id).is_some_and(|p| crate::activity::nothing_heard(id, p.spawned_at_ms))
        && match pty.at_start(id) {
            Some(AtStart::Prompt) => true,
            Some(AtStart::Neither) => false,
            Some(AtStart::Held) | None => turn == Some(Turn::Busy),
        };
    if none_yet {
        Some(Turn::Idle)
    } else {
        turn
    }
}

/// Whether a chat's CLI stands on a prompt it starts with (folder trust, a
/// review of hooks, a broken settings file), where text would land in it and
/// Enter would answer it for the person, or may be on its way to one. The
/// screen as it is now, not as last read: one just come up holds the text at
/// once, and one just answered lets it go once the composer is there. Until
/// Claude Code is heard from only its composer does: it has several such
/// prompts, one after another with nothing in between, and nothing else would
/// hold the text (`can_type`). A Codex composer that cannot be read holds it
/// anyway.
pub(super) fn at_start_prompt(pty: &crate::pty::PtyManager, id: &str) -> bool {
    use crate::pty::AtStart;
    let Some(p) = pty.probe(id) else { return false };
    let Some(held) = crate::activity::unheard(id, p.spawned_at_ms) else { return false };
    match pty.at_start(id) {
        Some(AtStart::Held) => true,
        Some(AtStart::Prompt) => false,
        Some(AtStart::Neither) | None => held || p.provider == Provider::Claude,
    }
}

/// How long a composer has to stand before text goes into a CLI not heard
/// from: Codex 0.180.0 painted its own for 20 to 70 ms on the way to its
/// review of hooks.
const COMPOSER_STANDS: std::time::Duration = std::time::Duration::from_millis(500);

/// `at_start_prompt`, looked at for as long as `COMPOSER_STANDS`. One look for a
/// CLI heard from.
fn start_prompt_comes(pty: &crate::pty::PtyManager, id: &str) -> bool {
    let until = std::time::Instant::now() + COMPOSER_STANDS;
    loop {
        if at_start_prompt(pty, id) {
            return true;
        }
        let heard = pty.probe(id).is_none_or(|p| crate::activity::unheard(id, p.spawned_at_ms).is_none());
        if heard || std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Whether an Enter would answer a prompt the CLI starts with, for the person:
/// only one that shows counts, as text just put in may keep the composer from
/// being read.
fn enter_would_answer(pty: &crate::pty::PtyManager, id: &str) -> bool {
    pty.at_start(id) == Some(crate::pty::AtStart::Held)
        && pty.probe(id).is_some_and(|p| crate::activity::unheard(id, p.spawned_at_ms).is_some())
}

/// True while the CLI has not drawn anything yet: alive, no turn begun or
/// over, and a blank terminal. Claude Code syncs the org's skills and plugins
/// and makes its worktree before it draws a thing — minutes on a bad day,
/// with the session looking dead all along. Text typed now would be lost. Of
/// this process's turns only: the count goes on across respawns, and one started
/// again after a core's restart is as blank as a new one.
pub(super) fn still_starting(pty: &crate::pty::PtyManager, id: &str) -> bool {
    use crate::activity::Turn;
    if crate::background::has(id) {
        return false;
    }
    let Some(p) = pty.probe(id) else { return false };
    !crate::activity::turn_state(id).is_some_and(|t| matches!(t.turn, Turn::Busy | Turn::Waiting))
        && crate::activity::turns_of_process(id, p.spawned_at_ms) == 0
        && pty.screen(id).is_some_and(|s| s.trim().is_empty())
}

/// Polls until the session starts working on `text` (see `has_started`),
/// turns it down as an unknown command, exits, or `timeout` passes. Returns
/// whether it started.
pub(super) fn await_start(pty: &crate::pty::PtyManager, id: &str, text: &str, after_turn: u32, timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if has_started(pty, id, after_turn) {
            return true;
        }
        if !pty.alive(id) || unknown_command(pty, id, text) || std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL);
    }
}

/// Past this many characters a message goes to a terminal as a file it is told
/// to read: a Codex composer takes typed text one key event at a time.
const LONG_TEXT: usize = 8000;

/// Where long messages are put for the sessions they are for, and the answers
/// and notes Tonarius writes for its callers: a folder to each of them (`notes_of`).
pub fn notes_dir() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(dir) = NOTES_AT.take() {
        NOTES_AT.set(Some(dir.clone()));
        return dir;
    }
    crate::paths::data_dir().join("agents")
}

/// The folder of what Tonarius writes for `reader`, a session by its id, which alone
/// is let read there without asking (claude/launch.rs `notes_rules`).
pub fn notes_of(reader: &str) -> std::path::PathBuf {
    notes_dir().join(crate::paths::id_file_name(reader))
}

/// `notes_of` a reader in `notes`, made where it is not there yet, `notes` too:
/// each private from the moment it is there.
pub(super) fn make_notes_of(notes: &std::path::Path, reader: Reader) -> std::io::Result<std::path::PathBuf> {
    let dir = notes.join(crate::paths::id_file_name(reader.0));
    crate::secret::own_dir(notes).and_then(|()| crate::secret::own_dir(&dir)).map(|()| dir)
}

/// The session a file is written for, by its id: a type of its own, so that it is
/// not taken for the session the file is about.
#[derive(Clone, Copy)]
pub(crate) struct Reader<'a>(pub(crate) &'a str);

impl Reader<'_> {
    /// Of what no session is to hear of: the log names the file, for the
    /// person. No session's id is empty.
    pub(super) const NOBODY: Reader<'static> = Reader("");
}

#[cfg(test)]
thread_local! {
    static NOTES_AT: std::cell::Cell<Option<std::path::PathBuf>> = const { std::cell::Cell::new(None) };
}

/// `then` with `dir` for the notes folder, for this thread.
#[cfg(test)]
pub(crate) fn with_notes_at<T>(dir: &std::path::Path, then: impl FnOnce() -> T) -> T {
    NOTES_AT.set(Some(dir.to_path_buf()));
    let done = then();
    NOTES_AT.set(None);
    done
}

/// `then` with a notes folder nothing can be written in, for this thread:
/// below a file, where no folder can be made.
#[cfg(test)]
pub(crate) fn with_no_notes<T>(then: impl FnOnce() -> T) -> T {
    with_notes_at(&std::env::current_exe().unwrap().join("agents"), then)
}

/// What `spill`'s line opens on once it has said how long the message is, and
/// what it ends on: `spilled` finds the file between them.
const SPILLED: &str = "so Tonarius put it in a file: ";
const READ_IT: &str = ". Read the whole file first and take it as this message.";

/// What the files of `spill` are named for (`note_file`).
const MESSAGE: &str = "message";

/// `text` as it is to be typed or passed to `reader`: itself, or past LONG_TEXT
/// a line that points at a file holding it.
fn spill(reader: Reader, text: &str) -> String {
    spill_or_none(reader, text).unwrap_or_else(|| text.to_string())
}

/// `spill`, None where the file could not be written.
pub(super) fn spill_or_none(reader: Reader, text: &str) -> Option<String> {
    let n = text.chars().count();
    if n <= LONG_TEXT {
        return Some(text.to_string());
    }
    let path = super::said::note_file(reader, MESSAGE, text)?;
    Some(format!("This message is {n} characters long, {SPILLED}{}{READ_IT}", path.display()))
}

/// The words of a message `id` was sent as a file (`spill`), for whoever reads
/// what `id` was told: the file is in `id`'s own folder, where its reader may not
/// look. Only one `spill` wrote for `id`, whatever path the text names. None for
/// any other text, or once the file is gone.
pub(super) fn spilled(id: &str, text: &str) -> Option<String> {
    const MOST: u64 = 16 * 1024 * 1024;
    let path = std::path::Path::new(text.split_once(SPILLED)?.1.trim_end().strip_suffix(READ_IT)?);
    let name = path.file_name()?.to_str().filter(|name| name.starts_with(&format!("{MESSAGE}-")))?;
    let own = notes_of(id).join(name);
    if own != path {
        return None;
    }
    String::from_utf8(crate::secret::read_private(&own, MOST).ok()??).ok()
}

/// `spill` of text the caller sends `id`, already `as_sent`: past LONG_TEXT the
/// line pointing at the file is what the session reads first, and it says
/// whose the message is as the text would have (`as_sent`).
pub(super) fn spill_sent(caller: &str, id: &str, sent: &str) -> String {
    let typed = spill(Reader(id), sent);
    if typed == sent {
        return typed;
    }
    as_sent(caller, id, &typed)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    pub ok: bool,
    /// Where the session stood when the text went in (see `state_of`).
    pub state_before: &'static str,
    /// It was working: the text joins the turn in flight or is taken up
    /// after it (a background Codex helper: always after), and `started` says
    /// nothing yet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub queued: bool,
    /// Of `queued`, a background Claude Code helper's stdin has it: it takes it in
    /// at its next tool boundary, and this turn's end is the answer.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub joined: bool,
    /// The turn it was working on was stopped for this text (`interrupt`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub interrupted: bool,
    /// Not typed in yet: a person is typing there, left a draft Tonarius cannot
    /// put aside, or has a prompt its CLI starts with to answer. Tonarius types it
    /// in once they send or clear the draft, or have answered; the
    /// answer comes as a notice, or to a `wait`, which waits for that too.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// Queued for a helper between turns whose line has every place taken:
    /// its turn starts once one frees, in the order such turns came, and its
    /// end is the answer (background/places.rs).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub waits_for_place: bool,
    /// Of `joined`, a Claude Code helper's: the tool call its turn is in,
    /// which the text waits behind (background `waits_behind_tool`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind_tool: Option<BehindTool>,
    /// A turn began on the text within SEND_TIMEOUT. False on a session that
    /// was not working, `taken` says whether its CLI has the text all the same.
    pub started: bool,
    /// No turn was seen to begin, but the text left the composer: the CLI has it,
    /// and sent again it would come twice. Without this, `screen` shows where
    /// the text went.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub taken: bool,
    /// The `afterTurn` for the `wait` that collects the reply: turns over
    /// before the text went in, the one it is queued behind counted for a
    /// background helper whose queue holds the text until that turn ends.
    pub turns_ended: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
}

/// The tool a Claude Code helper's turn is in, which text sent to it waits
/// for: the CLI takes it in at its next tool boundary, however long the tool
/// (a build, a subagent) runs. With what lets the caller cut that short.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BehindTool {
    pub tool: String,
    /// Since the call started: its permission's answer or its task's start
    /// where the CLI's stream says, else the call itself.
    pub since_sec: u64,
    pub hint: &'static str,
}

/// `BehindTool::hint`. An interrupt only asks: the CLI may not stop (the
/// send is then `queued`), and the next turn starts on what was queued
/// before it (control.rs `interrupt`, events.rs `sort_out_untaken`).
const BEHIND_TOOL_HINT: &str =
    "taken in once that tool ends; interrupt: true asks to stop the turn instead, and the next starts on what is queued";

/// What text `qid` sent to helper `id` waits behind, if it is a Claude Code
/// helper in a tool call and the text is still to be taken in.
fn behind_tool(id: &str, qid: &str) -> Option<BehindTool> {
    let (tool, ms) = crate::background::waits_behind_tool(id, qid)?;
    Some(BehindTool { tool, since_sec: ms / 1000, hint: BEHIND_TOOL_HINT })
}

/// What became of text typed into a session, its Enter sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Typed {
    /// A turn was on: the CLI queues it, and nothing here can tell when it is
    /// taken up.
    Queued,
    /// A turn began on it.
    Started,
    /// No turn was seen to begin, but the CLI has it: its composer is empty
    /// again, or the session has gone since, as on `/exit`.
    Taken,
    /// The CLI has not taken it: it stands in the composer still.
    Unsent,
    /// Nothing says that the CLI has it, or that it has not: something else is
    /// on the screen.
    Unsure,
}

/// Whether `shown`, what a composer holds, is `text` as typed into it:
/// `as_typed`, what it held right before the first Enter; or the text, wherever
/// its lines wrap; or, drawn only since that Enter, the one mark a CLI puts for a
/// long paste.
fn still_holds(shown: &str, as_typed: Option<&str>, text: &str) -> bool {
    let solid = |s: &str| s.split_whitespace().collect::<String>();
    let paste = shown.strip_prefix("[Pasted ").and_then(|rest| rest.strip_suffix(']')).is_some_and(|mark| !mark.contains(']'));
    let late = as_typed.is_none_or(str::is_empty);
    !shown.is_empty() && (as_typed == Some(shown) || solid(shown) == solid(text) || (paste && late))
}

/// Types text into a session and presses Enter after it; returns what became
/// of it. Ok(None): the composer was no longer seen empty right before the
/// text went, and none did; or a prompt the CLI starts with came up once it was
/// in, and no Enter went (`enter_would_answer`). `hold` has kept a person's keys back since before the last look at
/// the session, and does until the Enter: one landing in between would go out with
/// the text. They go on after it, into an empty composer.
pub(super) fn type_in(
    pty: &crate::pty::PtyManager,
    id: &str,
    text: &str,
    turn_before: Option<crate::activity::Turn>,
    baseline: u32,
    hold: crate::pty::KeyHold,
) -> Result<Option<Typed>, String> {
    // Every text Tonarius types goes through here or `stash_and_type`: none of it
    // as keys, whoever wrote it and whenever it was kept.
    plain_text(text)?;
    // The gate first, so a text is never pasted and its Enter then refused; and
    // once in, the whole of it goes, whatever a power-off decides meanwhile.
    // An update's stop refuses it too (`crate::starts`): a notice stays owed,
    // a send is held, for once the gate opens again.
    crate::starts::open_or_refuse(id)?;
    let typing = crate::power::typing()?;
    let turn_before = turn_on(pty, id, turn_before);
    #[cfg(test)]
    super::test_support::reached("before the paste", id);
    // Again right here, the person's keys held: text come into the composer
    // since the look that let this one in would go out with it.
    if !pty.can_type(id) {
        return Ok(None);
    }
    pty.paste_in(id, text, &typing)?;
    if pty.types_keys(id) {
        let blind = (ENTER_GAP + KEY_EVENT_TIME * text.chars().count() as u32).min(KEYS_TAKEN_WAIT);
        if !taken_in(|| pty.composer(id).map(|c| c.text), ENTER_GAP, blind, KEYS_TAKEN_WAIT) {
            crate::log::warn(
                "agents",
                &format!("{}: the text typed in did not settle in the composer; Enter goes all the same", label(id)),
            );
        }
    } else {
        std::thread::sleep(ENTER_GAP);
    }
    if enter_would_answer(pty, id) {
        crate::log::warn("agents", &format!("{}: a prompt its CLI starts with came up; no Enter after the text", label(id)));
        return Ok(None);
    }
    if pty.shows_another(id) {
        crate::log::warn("agents", &format!("{}: its terminal went to another session; no Enter after the text", label(id)));
        return Ok(None);
    }
    let as_typed = as_typed(pty, id);
    enter_and_see(pty, id, text, as_typed.as_deref(), turn_before, baseline, (hold, typing))
}

/// What the composer shows of Tonarius's text right before its Enter, in a pane
/// without the focus too. A CLI that has not drawn it yet may show its own there,
/// under the caret (`Composer::typed`), and in a frame half drawn the caret is
/// nowhere: neither is known to be it.
fn as_typed(pty: &crate::pty::PtyManager, id: &str) -> Option<String> {
    use crate::pty::Caret;
    pty.composer_seen(id).filter(|c| matches!(c.caret, Caret::Typed | Caret::Hidden)).map(|c| c.text)
}

/// Presses Enter on `text`, in the composer as `as_typed` shows it, and says
/// what became of it (`type_in`).
fn enter_and_see(
    pty: &crate::pty::PtyManager,
    id: &str,
    text: &str,
    as_typed: Option<&str>,
    turn_before: Option<crate::activity::Turn>,
    baseline: u32,
    (hold, typing): (crate::pty::KeyHold, crate::power::Entered),
) -> Result<Option<Typed>, String> {
    let keys_at = pty.typed_at_ms(id);
    pty.write_in(id, b"\r", &typing)?;
    drop(typing);
    drop(hold);
    // Only an idle session is expected to start now.
    if turn_before == Some(crate::activity::Turn::Busy) {
        return Ok(Some(Typed::Queued));
    }
    if await_start(pty, id, text, baseline, ENTER_RETRY) {
        return Ok(Some(Typed::Started));
    }
    // An Enter the CLI missed gets another where the text still stands: not a
    // dialog come up since, which it would answer, nor a draft, which it would
    // send. A person's next key waits while this looks. The session gone since,
    // as on `/exit`, took the text; there is just no turn to wait for.
    let Some(again) = pty.hold_keys(id) else { return Ok(Some(Typed::Taken)) };
    if enter_would_answer(pty, id) || pty.shows_another(id) {
        return Ok(Some(Typed::Unsure));
    }
    let holds = || pty.composer_seen(id).is_some_and(|c| c.typed().is_some_and(|shown| still_holds(shown, as_typed, text)));
    if pty.typed_at_ms(id) == keys_at && holds() {
        #[cfg(test)]
        super::test_support::reached("before the second Enter", id);
        // Gated as the first was: a power-off or an update's stop under way
        // sends no second Enter, and what stands there is still to go.
        let Some(retry) = Some(()).filter(|()| crate::starts::open(id)).and_then(|()| crate::power::typing().ok()) else {
            return Ok(Some(still_there(pty, id, text)));
        };
        if pty.write_in(id, b"\r", &retry).is_err() {
            return Ok(Some(Typed::Taken));
        }
    }
    drop(again);
    if await_start(pty, id, text, baseline, SEND_TIMEOUT.saturating_sub(ENTER_RETRY)) {
        return Ok(Some(Typed::Started));
    }
    Ok(Some(no_turn_seen(pty, id, text, as_typed, keys_at)))
}

/// What to say of text that stands in the composer after its Enter: not sent,
/// and noted so (`press_what_stands`), once the CLI has drawn something since
/// that key. One stalled with the Enter unread shows the text too, and takes
/// it later.
fn still_there(pty: &crate::pty::PtyManager, id: &str, text: &str) -> Typed {
    if !pty.drawn_since_tonarius(id) {
        return Typed::Unsure;
    }
    pty.left_standing(id, text);
    Typed::Unsent
}

/// Enter on text of Tonarius's that a try whose Enter was missed left in the
/// composer: `text` typed again would go in beside its old copy. A draft put
/// aside for it comes back as it goes. Where it is not `text`, which has changed
/// since or is another's, Ok(None) as well: `text` is still to follow. The hold
/// back where nothing stands there as Tonarius left it.
fn press_what_stands(
    pty: &crate::pty::PtyManager,
    id: &str,
    text: &str,
    turn_before: Option<crate::activity::Turn>,
    baseline: u32,
    hold: crate::pty::KeyHold,
) -> Result<Result<Option<Typed>, String>, crate::pty::KeyHold> {
    let Some(left) = pty.still_standing(id) else { return Err(hold) };
    let go = || {
        crate::starts::open_or_refuse(id)?;
        let typing = crate::power::typing()?;
        let turn_before = turn_on(pty, id, turn_before);
        if enter_would_answer(pty, id) {
            return Ok(None);
        }
        let Some(before) = pty.composer_seen(id).filter(|c| c.typed().is_some()) else { return Ok(None) };
        let typed = enter_and_see(pty, id, &left, Some(&before.text), turn_before, baseline, (hold, typing))?;
        let restored = before.stashed && pty.composer_seen(id).is_some_and(|c| !c.stashed);
        let typed = typed.map(|t| if t == Typed::Unsure && restored { Typed::Taken } else { t });
        Ok(typed.filter(|_| left == text))
    };
    Ok(go())
}

/// What to say of text no turn was seen to begin on. An empty composer has let
/// it go to the CLI, if no person's key emptied it and the CLI did not turn it
/// down. `as_typed` as for `still_holds`.
fn no_turn_seen(pty: &crate::pty::PtyManager, id: &str, text: &str, as_typed: Option<&str>, keys_at: u64) -> Typed {
    let shown = pty.composer_seen(id);
    let gone = shown.as_ref().is_some_and(|c| c.may_be_bare()) && pty.typed_at_ms(id) == keys_at;
    if !pty.alive(id) || (gone && !unknown_command(pty, id, text)) {
        Typed::Taken
    } else if shown.is_some_and(|c| c.typed().is_some_and(|shown| still_holds(shown, as_typed, text))) {
        still_there(pty, id, text)
    } else {
        Typed::Unsure
    }
}

/// What text sent to a session that is not the caller's opens with: whose words
/// they are, which that session would otherwise take for its user's.
pub(super) fn from_line(caller: &str) -> String {
    format!("[From session {caller} via Tonarius]")
}

/// Text as it goes into `id`: as written, into the caller's own helper, which
/// knows its parent's voice; into any other session after `from_line`, on the
/// same line, so the transcript keeps whose it was too.
pub(super) fn as_sent(caller: &str, id: &str, text: &str) -> String {
    if is_mine(caller, id) {
        text.to_string()
    } else {
        format!("{} {text}", from_line(caller))
    }
}

/// Puts text into the session and reports whether a turn began: a helper's
/// queue takes it as a message, a chat's terminal as typed text. With
/// `interrupt` the turn in flight, and any prompt it is stopped on, is cut short
/// first (its process stopped), and the text is the next turn rather than one
/// queued after it: only in the caller's own helpers, as stopping a turn ends
/// work and dismisses a question that is someone else's to answer.
/// `key`: the `requestKey` it came with, which notices name its answer by;
/// `reply`: whether it asks for one, as one that does not wakes the caller only
/// for a status word, ask, or failure.
pub fn send(caller: &str, id: &str, text: &str, interrupt: bool, key: Option<&str>, reply: bool) -> Result<Sent, String> {
    authorize_send(caller, id)?;
    let mine = is_mine(caller, id);
    if interrupt && !mine {
        return Err(format!(
            "interrupt only stops sessions you spawned, directly or through a helper; {id} is not one. Send without \
             interrupt: the text is queued after its turn"
        ));
    }
    let pty = crate::pty::manager();
    let background = crate::background::has(id);
    if !live(pty, id) {
        return Err(format!("session {id} is not running"));
    }
    plain_text(text)?;
    command_reach_now(caller, id, text)?;
    // Checked as written: a `/` or `!` the line would hide is refused all the same.
    let text = &as_sent(caller, id, text);
    // Before anything is read of a chat: what is going in now may be a notice,
    // and the chat busy on it by the time this text's turn comes. Not there in
    // time, the text is held like any other (`hold`), and goes in when it can.
    let terminal = if background { None } else { TypingInto::wait_for(id, TYPING_WAIT) };
    let (state_before, ask) = state_of(id);
    // The person's to answer, and in the way of any text until then: it is
    // held, whether or not the prompt reads as an ask.
    let at_start = !background && at_start_prompt(pty, id);
    if let Some(a) = ask.as_ref().filter(|a| a.blocking && !interrupt && !at_start) {
        let way_out = if mine { ", or send with interrupt: true to dismiss it" } else { "; its own chat or the user may" };
        let which = a.id.as_ref().map_or(String::new(), |ask| format!(", askId {ask}"));
        return Err(format!(
            "session {id} is on a {}: typed text would land in its dialog. Answer it with tonarius_session_answer{which}{way_out}",
            a.kind
        ));
    }
    let before = crate::activity::turn_state(id);
    let mut baseline = before.map(|t| t.turns_ended).unwrap_or(0);
    if background {
        // Queued, it would wait for the file with nobody told.
        crate::starts::settings_known()?;
        // Taken before the text goes in: a turn it starts may be over, and
        // written, by the time the call returns.
        let cursor = send_cursor(id);
        // And this, for the debt below: the person may take the helper over
        // once the text is in, which takes it back out (handover.rs).
        let handovers = handovers_of(id);
        use crate::background::{Placed, PublishingRequest, Queued};
        let q = Queued::new(Some(caller.into()), text.clone());
        let publishing = PublishingRequest::begin(&q);
        let place = || {
            if !interrupt {
                return crate::background::send_tracked(id, q).map(|(placed, qid)| (placed, false, qid));
            }
            let i = crate::background::interrupt(id, q)?;
            let placed = if i.waits {
                Placed::Waits
            } else if i.queued {
                Placed::Queued
            } else {
                Placed::Started
            };
            Ok((placed, i.stopped, i.id))
        };
        #[cfg(test)]
        super::test_support::reached("send cleared", caller);
        let placed = place();
        // Deleted since this send began: `forget` may have looked for its text
        // before this was there.
        if !super::registry::is_known(caller) {
            crate::background::sender_gone(caller);
        }
        let (placed, interrupted, qid) = placed?;
        #[cfg(test)]
        super::test_support::reached("send placed", caller);
        let (queued, joined) = (placed != Placed::Started, placed == Placed::Joined);
        // Its turn waits for a place on its line: no turn runs before it, so
        // the answer still ends the next one.
        let waits_for_place = placed == Placed::Waits;
        // The turn it was on ends before the one this text starts, and is
        // counted: the answer ends the turn after that. Text that joined that
        // turn is answered by its end.
        if placed == Placed::Queued || interrupted {
            baseline += 1;
        }
        if !owe_sent(caller, id, baseline, cursor, Some(handovers), &Asked { text, key, reply }, (queued, Some(qid.clone()), false)) {
            if !reg().lock().unwrap_or_else(|e| e.into_inner()).known.contains_key(id) {
                return Err(format!("{id} was deleted as this was sent: nothing will answer it"));
            }
            return Err(format!(
                "the person took {id} over as their own chat as this was sent: the text did not go in, and your next notice \
                 says where it is"
            ));
        }
        drop(publishing);
        // Queued, it may have gone onto the stdin of the process running
        // since, ahead of the debt (background/events.rs `feed_queued`), and
        // that process be over already: the debt ends with that process then.
        if placed == Placed::Queued {
            if let Some(n) = crate::agents::moved_onto_stdin(id, std::slice::from_ref(&qid)) {
                baseline = baseline.min(n);
            }
        }
        seen(caller, id, baseline);
        // What it waits behind, unless the caller has already asked to cut
        // that short. Text queued, not joined, waits for the turn's end.
        let behind_tool = if !interrupt && placed == Placed::Joined { behind_tool(id, &qid) } else { None };
        return Ok(Sent {
            ok: true,
            state_before,
            queued,
            joined,
            interrupted,
            held: false,
            waits_for_place,
            behind_tool,
            started: !queued,
            taken: false,
            turns_ended: baseline,
            screen: None,
        });
    }
    // Only a helper is ever the caller's own, and helpers have no terminal.
    if interrupt {
        return Err(format!("{id} is a chat of the person's: interrupt stops only a helper's turn"));
    }
    if still_starting(pty, id) {
        return Err(format!(
            "session {id} has not come up yet (its terminal is still blank), so typed text would be lost; send it again shortly"
        ));
    }
    // Text typed now would land in the middle of what a person is typing, or
    // go out with a draft they left: it waits for them (`deliver_held`),
    // unless the draft can be put aside (`type_text`).
    let typing = pty.typed_ago_ms(id).is_some_and(|ms| ms < SEND_TYPING_MS);
    // Under the notifier's exclusion for the chat: a handover started since
    // the look above waits for this text, or the text is held.
    let going = if typing || at_start || terminal.is_none() { None } else { crate::agents::notifier::going_into(id) };
    // The start gate closed (an update's stop, a power-off), nothing is typed
    // and the text is held, as for a draft, to go in once it opens.
    let typed = if going.is_none() || !crate::starts::open(id) {
        None
    } else {
        match put_in(caller, id, &spill_sent(caller, id, text), before, baseline, key, reply) {
            Err(e) if crate::starts::refused(&e) => None,
            typed => typed?,
        }
    };
    drop(going);
    let Some(sent) = typed else {
        hold(caller, id, text, key, reply)?;
        return Ok(Sent {
            ok: true,
            state_before,
            queued: false,
            joined: false,
            interrupted: false,
            held: true,
            waits_for_place: false,
            behind_tool: None,
            started: false,
            taken: false,
            turns_ended: baseline,
            screen: None,
        });
    };
    Ok(Sent { state_before, ..sent })
}

/// Types a caller's text into a chat and owes the caller the answer; None when
/// a person's draft is in the way and stays there.
pub(super) fn put_in(
    caller: &str,
    id: &str,
    text: &str,
    before: Option<crate::activity::TurnState>,
    baseline: u32,
    key: Option<&str>,
    reply: bool,
) -> Result<Option<Sent>, String> {
    // Held text too comes through here, typed long after it was taken.
    command_reach_now(caller, id, text)?;
    let pty = crate::pty::manager();
    let turn_before = before.map(|t| t.turn);
    let asked = turn_on(pty, id, turn_before) == Some(crate::activity::Turn::Waiting);
    // Before the text goes in: `type_in` waits for the turn to start, and a
    // short one is over, and written, by then.
    let cursor = send_cursor(id);
    let Some(typed) = type_text(pty, id, text, &[], turn_before, baseline)? else { return Ok(None) };
    let (queued, started) = (typed == Typed::Queued, typed == Typed::Started);
    if asked {
        reg().lock().unwrap_or_else(|e| e.into_inner()).answered.insert((caller.to_string(), id.to_string()), now_ms());
    }
    let screen = (!started && !queued).then(|| screen_of(pty, id)).flatten();
    // The count before the text went in: the reply to it ends the next
    // turn, which the caller has not seen even if it is already over. Typed
    // mid-turn, that is the turn running now or the one the CLI starts on
    // the text after it, whichever the CLI makes of it (QUEUED_GRACE_MS).
    seen(caller, id, baseline);
    owe_sent(caller, id, baseline, cursor, None, &Asked { text, key, reply }, (queued, None, started));
    Ok(Some(Sent {
        ok: true,
        state_before: "",
        queued,
        joined: false,
        interrupted: false,
        held: false,
        waits_for_place: false,
        behind_tool: None,
        started,
        taken: typed == Typed::Taken,
        turns_ended: baseline,
        screen,
    }))
}

/// Types text in as a prompt (`type_in`) — around a person's draft where
/// there is one and the CLI can put it aside (`stash_and_type`). Ok(None):
/// a draft or a prompt the CLI starts with (`at_start_prompt`) is in the way, or
/// the terminal shows another session (`shows_another`), whose draft is no more
/// Tonarius's to put aside; and nothing was sent. A notice's job footers
/// (`jobs`) are read again right before the paste (`with_fresh_jobs`), the
/// draft put aside first.
pub(super) fn type_text(
    pty: &crate::pty::PtyManager,
    id: &str,
    text: &str,
    jobs: &[crate::background::JobFooter],
    turn_before: Option<crate::activity::Turn>,
    baseline: u32,
) -> Result<Option<Typed>, String> {
    let hold = pty.hold_keys(id).ok_or("no such session")?;
    if pty.shows_another(id) || start_prompt_comes(pty, id) {
        return Ok(None);
    }
    let hold = match press_what_stands(pty, id, &fresh_jobs(text, jobs), turn_before, baseline, hold) {
        Ok(typed) => return typed,
        Err(hold) => hold,
    };
    if pty.can_type(id) {
        return type_in(pty, id, &fresh_jobs(text, jobs), turn_before, baseline, hold);
    }
    if !puts_draft_aside(pty.provider(id)) {
        return Ok(None);
    }
    stash_and_type(pty, id, text, jobs, turn_before, baseline, hold)
}

/// `text` with its job footers as the jobs hold now; as it was where there
/// are none, or where what they hold would not go in as plain text.
fn fresh_jobs(text: &str, jobs: &[crate::background::JobFooter]) -> String {
    if jobs.is_empty() {
        return text.to_string();
    }
    let fresh = crate::background::with_fresh_jobs(text, jobs);
    if plain_text(&fresh).is_ok() {
        fresh
    } else {
        text.to_string()
    }
}

/// Whether the CLI puts a draft aside and brings it back: Claude Code does
/// (Ctrl+S). Codex 0.169's keymap has no such action (`keymap.rs`: Tab queues
/// the draft itself for after the running turn; Ctrl+S is the next match of
/// the history search), and a draft that leaves the composer by other keys (a
/// line cut, a whole buffer selected) does not come back with its pastes and
/// images. So a Codex chat's draft is never typed over: the text is held until
/// the composer is empty (held.rs `deliver_held`, notifier/mod.rs
/// `notice_readiness`).
pub(super) fn puts_draft_aside(provider: Option<Provider>) -> bool {
    provider == Some(Provider::Claude)
}

/// Whether the composer, as it shows now, would take text (`type_text`): empty,
/// with a draft the CLI can put aside, or with text of Tonarius's whose Enter was
/// missed. For a caller that has to do something before it types.
pub(super) fn would_take(pty: &crate::pty::PtyManager, id: &str) -> bool {
    pty.can_type(id) || pty.still_standing(id).is_some() || (puts_draft_aside(pty.provider(id)) && draft_to_stash(pty, id).is_some())
}

/// The draft in the composer that Ctrl+S may put aside (`stash_and_type`). Where
/// one is in the way and stays, the row is told.
fn draft_to_stash(pty: &crate::pty::PtyManager, id: &str) -> Option<crate::pty::Composer> {
    use crate::pty::Stays;
    if pty.may_be_in_editor(id) {
        return None;
    }
    let why = match pty.composer_seen(id) {
        Some(c) if c.text.is_empty() => return None,
        Some(c) if !c.stashed && pty.stash_may_work(id, &c.text) => return Some(c),
        Some(c) if !c.stashed => Stays::InVain,
        Some(_) => Stays::Aside,
        None if pty.has_draft(id) => Stays::Unread,
        None => return None,
    };
    pty.draft_stays(id, why);
    None
}

/// Claude Code puts a draft aside on Ctrl+S and brings it back, pastes and
/// images and all, when the next prompt goes (a toast, "Draft restored" up
/// to 2.1.325 and "draft restored" from 2.1.330 on): Tonarius's text goes in
/// between, the person's keys held back meanwhile. Not when a draft is aside
/// already (its mark over the composer, `pty::read_composer`) — the CLI keeps
/// one, and another Ctrl+S on text replaces it, and it is lost —
/// nor when the composer will not read or does not empty, nor while the
/// person's editor may have the draft: Ok(None), and the draft is where it
/// was. The log says so once, and the row for as long (`draft_stays`).
///
/// With NO_COLOR the CLI's placeholder looks like a draft, and stands in the
/// composer again once one is aside: there the mark says that it is, and the
/// caret at the start of what shows that this is no draft (`may_be_bare`). Text
/// that Ctrl+S leaves as it was may turn out to be the CLI's own too
/// (`not_a_draft`), and Tonarius's goes in as into an empty composer.
fn stash_and_type(
    pty: &crate::pty::PtyManager,
    id: &str,
    text: &str,
    jobs: &[crate::background::JobFooter],
    turn_before: Option<crate::activity::Turn>,
    baseline: u32,
    hold: crate::pty::KeyHold,
) -> Result<Option<Typed>, String> {
    use crate::pty::{Caret, Stays};
    plain_text(text)?;
    let Some(before) = draft_to_stash(pty, id) else { return Ok(None) };
    // The gate before the draft is put aside, and the whole dance one piece of
    // work for a power-off: a refusal half way would leave the draft stashed
    // and the text pasted unsent.
    crate::starts::open_or_refuse(id)?;
    let typing = crate::power::typing()?;
    let turn_before = turn_on(pty, id, turn_before);
    let keys_at = pty.typed_at_ms(id);
    let count = pty.draft_count(id);
    let until = |timeout: std::time::Duration, ok: &dyn Fn(crate::pty::Composer) -> bool| {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            if pty.composer_seen(id).is_some_and(ok) {
                return true;
            }
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    };
    if !pty.press_stash(id, &typing)? {
        return Ok(None);
    }
    let marked = |c: crate::pty::Composer| c.may_be_bare() && c.stashed;
    let gone = |c: crate::pty::Composer| c.text.is_empty() || (c.caret == Caret::First && c.text != before.text);
    // A CLI slow to redraw gets as long again to empty the composer, and then
    // a moment for its mark: a draft put aside late is aside all the same,
    // and Tonarius's text goes on as if it were on time.
    let aside = until(STASH_WAIT, &marked) || (until(STASH_WAIT, &gone) && until(MARK_WAIT, &marked));
    if !aside {
        // Gone from the composer with no mark of the stash: Ctrl+S again on
        // the empty composer brings a stashed draft back, and does nothing to
        // an empty one. Never on text: it would stash that over the draft,
        // which would be lost. A draft still in the composer is left be.
        let left = pty.composer_seen(id);
        if let Some(left) = left.as_ref().filter(|c| c.text == before.text && pty.typed_at_ms(id) == keys_at) {
            if pty.not_a_draft(id, left) {
                crate::log::info("agents", &format!("{}: Ctrl+S left the composer as it was: its text is the CLI's own", label(id)));
                drop(typing);
                return type_in(pty, id, &fresh_jobs(text, jobs), turn_before, baseline, hold);
            }
        } else if left.is_some_and(gone) && !(pty.press_stash(id, &typing)? && until(STASH_WAIT, &|c| !gone(c))) {
            // It comes back with the next prompt sent, the CLI's way.
            crate::log::warn("agents", &format!("{}: the draft Tonarius put aside did not come back", label(id)));
        }
        pty.draft_stays(id, Stays::InVain);
        return Ok(None);
    }
    let text = &fresh_jobs(text, jobs);
    #[cfg(test)]
    super::test_support::reached("before the paste", id);
    // As in `type_in`. The draft stays aside: Ctrl+S now would put what has
    // come up in its place.
    if !until(MARK_WAIT, &marked) || pty.shows_another(id) {
        crate::log::warn("agents", &format!("{}: the composer did not stay empty once the draft was aside; the text waits", label(id)));
        return Ok(None);
    }
    pty.paste_in(id, text, &typing)?;
    std::thread::sleep(ENTER_GAP);
    #[cfg(test)]
    super::test_support::reached("after the paste", id);
    if pty.shows_another(id) {
        crate::log::warn("agents", &format!("{}: its terminal went to another session; no Enter after the text", label(id)));
        return Ok(None);
    }
    let as_typed = as_typed(pty, id);
    pty.write_in(id, b"\r", &typing)?;
    // The draft coming back is the CLI taking the text, its mark still there or
    // not: Ctrl+S would put it aside again.
    let back = |c: crate::pty::Composer| !c.stashed || c.text == before.text;
    let mut restored = until(ENTER_RETRY, &back);
    // Tonarius's own text still sitting there, word for word, takes another
    // Enter; anything else may be the draft back, its mark not gone yet.
    if !restored
        && pty.composer_seen(id).is_some_and(|c| c.stashed && c.typed().is_some_and(|shown| words(shown) == words(text)))
        && !pty.shows_another(id)
    {
        pty.write_in(id, b"\r", &typing)?;
        restored = until(ENTER_RETRY, &back);
    }
    if !restored && pty.composer_seen(id).is_some_and(marked) && pty.press_stash(id, &typing)? {
        restored = until(STASH_WAIT, &back);
    }
    if restored {
        pty.set_draft(id, count);
    } else {
        crate::log::warn("agents", &format!("{}: the draft Tonarius put aside did not come back", label(id)));
    }
    drop(typing);
    drop(hold);
    // A turn as `type_in` judges one, without its second Enter: that one
    // would send the draft.
    if turn_before == Some(crate::activity::Turn::Busy) {
        return Ok(Some(Typed::Queued));
    }
    if await_start(pty, id, text, baseline, SEND_TIMEOUT.saturating_sub(ENTER_RETRY)) {
        return Ok(Some(Typed::Started));
    }
    // The draft back in the composer is the CLI having taken the text.
    Ok(Some(if restored { Typed::Taken } else { no_turn_seen(pty, id, text, as_typed.as_deref(), keys_at) }))
}

#[cfg(test)]
pub(in crate::agents) mod tests {
    use super::*;
    use crate::agents::admission::command_reach_now;
    use crate::agents::registry::{register, DEV_CALLER};
    use crate::agents::teardown::forget;

    /// The composer as Codex draws it while it takes key events in: empty
    /// until the paste is through, then the paste, which then stays.
    fn composer_over<'a>(states: &'a [(u64, Option<&'a str>)]) -> impl FnMut() -> Option<String> + 'a {
        let begun = std::time::Instant::now();
        move || {
            let at = begun.elapsed().as_millis() as u64;
            states.iter().rev().find(|(from, _)| at >= *from).and_then(|(_, s)| s.map(str::to_owned))
        }
    }

    #[test]
    fn enter_waits_until_the_composer_has_taken_the_text_in() {
        let ms = std::time::Duration::from_millis;
        // Empty for 600 ms, the paste then: taken in once it stood for the
        // quiet time, well past where a fixed gap would have pressed Enter.
        let begun = std::time::Instant::now();
        let states = [(0, Some("")), (600, Some("[Pasted Content 7830 chars]"))];
        assert!(taken_in(composer_over(&states), ms(200), ms(5_000), ms(5_000)));
        assert!(begun.elapsed() >= ms(800), "{:?}", begun.elapsed());
        // Text still coming in moves the wait along with it.
        let begun = std::time::Instant::now();
        let states = [(0, Some("a")), (150, Some("ab")), (300, Some("abc"))];
        assert!(taken_in(composer_over(&states), ms(200), ms(5_000), ms(5_000)));
        assert!(begun.elapsed() >= ms(500), "{:?}", begun.elapsed());
        // Never taken in: false at the limit.
        let begun = std::time::Instant::now();
        assert!(!taken_in(composer_over(&[(0, Some(""))]), ms(100), ms(5_000), ms(500)));
        assert!(begun.elapsed() >= ms(500) && begun.elapsed() < ms(2_000), "{:?}", begun.elapsed());
        // No composer to read: false after the blind wait, not the limit.
        let begun = std::time::Instant::now();
        assert!(!taken_in(composer_over(&[(0, None)]), ms(100), ms(300), ms(5_000)));
        assert!(begun.elapsed() >= ms(300) && begun.elapsed() < ms(2_000), "{:?}", begun.elapsed());
    }

    #[test]
    fn a_notice_goes_around_a_claude_draft_and_waits_for_a_codex_one() {
        assert!(puts_draft_aside(Some(Provider::Claude)));
        assert!(!puts_draft_aside(Some(Provider::Codex)), "no stash in Codex: its draft is never typed over");
        assert!(!puts_draft_aside(None), "a session that is gone is not typed into");
    }

    /// A draft on its way into the person's editor still shows in a slow
    /// Claude Code: no Ctrl+S goes after the key that sent it there.
    #[test]
    fn no_draft_is_put_aside_while_the_editor_may_have_it() {
        let id = "ty-claude-editor";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        let rule = "─".repeat(100);
        terminal.show_output(&format!("\x1b[?2004h\x1b[2J\x1b[3;1H{rule}\x1b[4;1H❯ a draft\x1b[5;1H{rule}\x1b[?25h\x1b[4;10H"));
        let keys = || terminal.input.recv_timeout(std::time::Duration::from_millis(300)).ok();
        crate::pty::write_for(id.into(), "\x07".into(), None, None, None).unwrap();
        assert_eq!(keys().as_deref(), Some("\x07"));
        // Past the pause a message leaves after a person's keys.
        terminal.typed_at(now_ms() - 6_000);
        assert_eq!(pty.composer(id).map(|c| c.text).as_deref(), Some("a draft"));
        assert!(pty.may_be_in_editor(id));
        assert_eq!(type_text(pty, id, "held", &[], None, 1).unwrap(), None);
        assert_eq!(keys(), None, "nothing is typed, Ctrl+S least of all");
        // The key opened nothing: the draft can be put aside again.
        terminal.typed_at(now_ms() - 11_000);
        assert!(!pty.may_be_in_editor(id));
        crate::activity::forget(id);
    }

    /// Claude Code's composer with `text` in it, its stash mark over it with
    /// `stashed`, and its cursor hidden without the pane's focus.
    pub(in crate::agents) fn claude_composer(text: &str, stashed: bool, focused: bool) -> String {
        let (rule, mark) = (format!("\x1b[90m{}\x1b[m", "─".repeat(100)), if stashed { "\x1b[2m draft stashed\x1b[m" } else { "" });
        let cursor = if focused { format!("\x1b[?25h\x1b[4;{}H", 3 + text.chars().count()) } else { "\x1b[?25l".into() };
        format!("\x1b[2J\x1b[2;1H{mark}\x1b[3;1H{rule}\x1b[4;1H❯ {text}\x1b[5;1H{rule}{cursor}")
    }

    /// Text in the composer goes aside before Tonarius's, though no key is counted
    /// for it, with the pane's focus or without.
    #[test]
    fn a_draft_no_key_is_counted_for_is_put_aside() {
        for (id, focused) in [("zc-focus", true), ("zc-away", false)] {
            let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
            let pty = crate::pty::manager();
            terminal.show_output(&claude_composer("déjà vu", false, focused));
            assert_eq!(pty.draft_count(id), 0, "{id}");
            let typing = std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1));
            let key = || terminal.input.recv_timeout(std::time::Duration::from_secs(10)).ok();
            assert_eq!(key().as_deref(), Some("\x13"), "{id}: the draft first");
            terminal.show_output(&claude_composer("", true, focused));
            assert_eq!(key().as_deref(), Some("a notice"), "{id}");
            terminal.show_output(&claude_composer("a notice", true, focused));
            assert_eq!(key().as_deref(), Some("\r"), "{id}");
            terminal.show_output(&claude_composer("déjà vu", false, focused));
            assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Queued)), "{id}");
            assert!(pty.has_draft(id), "{id}: back in place");
            crate::activity::forget(id);
        }
    }

    /// Claude Code 2.1.358 with NO_COLOR, as it drew in a terminal of 30 × 100:
    /// nothing is dim or gray, its own text in the composer looks as typed.
    macro_rules! no_color {
        ($name:literal) => {
            include_str!(concat!("../../fixtures/terminal/claude-2.1.358-nocolor-", $name, ".ansi"))
        };
    }

    /// What the row says of a draft that Tonarius cannot put aside.
    const STAYS: &str = "Tonarius cannot put this draft aside. Send or clear it, and they go in.";

    fn keys_in(terminal: &crate::pty::NoticeTerminal<'_>, ms: u64) -> Option<String> {
        terminal.input.recv_timeout(std::time::Duration::from_millis(ms)).ok()
    }

    /// The next `n` keys the CLI got, which come through a thread of their own,
    /// and any there is after them.
    fn all_keys(terminal: &crate::pty::NoticeTerminal<'_>, n: usize) -> Vec<String> {
        let mut keys: Vec<_> = (0..n).map_while(|_| keys_in(terminal, 10_000)).collect();
        keys.extend(keys_in(terminal, 200));
        keys
    }

    /// A key that is not counted, long ago, and the CLI's answer to it: `shows`.
    fn pressed(terminal: &crate::pty::NoticeTerminal<'_>, id: &str, key: &str, shows: &str) {
        crate::pty::write_for(id.into(), key.into(), None, None, None).unwrap();
        assert_eq!(keys_in(terminal, 10_000).as_deref(), Some(key), "{id}");
        terminal.typed_at(now_ms() - 60_000);
        terminal.show_output(shows);
    }

    /// The CLI's own text in the composer is no draft, whatever it looks like:
    /// Tonarius's goes in at once, with no Ctrl+S and no word of a draft.
    #[test]
    fn without_color_the_clis_own_text_holds_nothing() {
        for (id, shows) in [
            ("nc-placeholder", no_color!("placeholder-conpty")),
            ("nc-suggestion", no_color!("suggestion-conpty")),
            ("nc-queued", no_color!("queued-linux")),
            // The pane has lost the focus: no caret is drawn, and the hidden
            // cursor stands where it was.
            ("nc-queued-unfocused", no_color!("queued-unfocused-linux")),
        ] {
            let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
            let pty = crate::pty::manager();
            terminal.show_output(shows);
            for look in 0..2 {
                assert!(pty.can_type(id) && !pty.has_draft(id), "{id}, look {look}");
            }
            let typed = type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1);
            assert_eq!(typed, Ok(Some(Typed::Queued)), "{id}");
            assert_eq!(all_keys(&terminal, 2), ["a notice", "\r"], "{id}");
            crate::activity::forget(id);
        }
    }

    /// A person's text goes aside and comes back though the placeholder that
    /// shows meanwhile looks as typed, and though their caret stands at its start:
    /// by Home, or by Down through the history.
    #[test]
    fn without_color_a_draft_goes_aside_and_comes_back() {
        for (id, key, shows) in
            [("nc-home", "\x1b[H", no_color!("draft-home-conpty")), ("nc-history", "\x1b[B", no_color!("history-conpty"))]
        {
            let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
            let pty = crate::pty::manager();
            terminal.show_output(no_color!("placeholder-conpty"));
            assert!(pty.can_type(id), "{id}");
            pressed(&terminal, id, key, shows);
            assert!(pty.has_draft(id) && !pty.can_type(id), "{id}");
            let typing = std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1));
            assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\x13"), "{id}: the draft first");
            terminal.show_output(no_color!("stashed-conpty"));
            assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("a notice"), "{id}");
            assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\r"), "{id}");
            terminal.show_output(shows);
            assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Queued)), "{id}");
            assert!(pty.has_draft(id), "{id}: back in place");
            crate::activity::forget(id);
        }
    }

    /// The person cleared what they typed with keys Tonarius does not count, Esc twice
    /// or Ctrl+W: the count left over holds nothing once Ctrl+S has left the
    /// CLI's own text as it was.
    #[test]
    fn without_color_a_count_left_over_goes_with_a_ctrl_s() {
        for (id, clears) in [("nc-esc-esc", &["\x1b", "\x1b"][..]), ("nc-ctrl-w", &["\x17"])] {
            let account = std::env::temp_dir().join(format!("tonarius-{id}-{}", std::process::id()));
            std::fs::create_dir_all(&account).unwrap();
            let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
            terminal.resumed("s", ".", &account.to_string_lossy());
            let pty = crate::pty::manager();
            pressed(&terminal, id, "abc", no_color!("placeholder-conpty"));
            terminal.show_output("\x1b[28;3Habc\x1b[K");
            assert!(pty.has_draft(id), "{id}: typed");
            for clear in clears {
                pressed(&terminal, id, clear, no_color!("placeholder-conpty"));
            }
            let typed = type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1);
            assert_eq!(typed, Ok(Some(Typed::Queued)), "{id}");
            assert_eq!(all_keys(&terminal, 3), ["\x13", "a notice", "\r"], "{id}");
            assert_eq!(pty.draft_count(id), 0, "{id}");
            crate::activity::forget(id);
            let _ = std::fs::remove_dir_all(&account);
        }
    }

    /// A look at a frame half drawn, the cursor hidden and somewhere else, takes
    /// the CLI's own text for no draft, and leaves nothing counted.
    #[test]
    fn without_color_a_look_between_two_halves_of_a_frame_counts_nothing() {
        for (id, half) in [("nc-half-above", "\x1b[?25l\x1b[12;40H"), ("nc-half-inside", "\x1b[?25l\x1b[28;20H")] {
            let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
            let pty = crate::pty::manager();
            terminal.show_output(no_color!("placeholder-conpty"));
            terminal.show_output(half);
            assert!(!pty.can_type(id), "{id}: it cannot tell");
            assert!(pty.has_draft(id), "{id}: no more of it by the next look, so it may be one");
            assert_eq!(pty.draft_count(id), 0, "{id}");
            terminal.show_output("\x1b[28;3H\x1b[?25h");
            assert!(pty.can_type(id) && !pty.has_draft(id), "{id}: the whole frame");
            crate::activity::forget(id);
        }
    }

    /// A draft in a pane without the focus has no caret drawn on Linux: it is one
    /// all the same, and goes aside.
    #[test]
    fn without_color_a_draft_without_the_focus_goes_aside() {
        let id = "nc-draft-unfocused";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        // By Up, so that nothing is counted.
        pressed(&terminal, id, "\x1b[A", no_color!("draft-unfocused-linux"));
        assert!(pty.has_draft(id) && !pty.can_type(id));
        let typing = std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\x13"));
        terminal.show_output(no_color!("stashed-conpty"));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("a notice"));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\r"));
        terminal.show_output(no_color!("draft-unfocused-linux"));
        assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Queued)));
        crate::activity::forget(id);
    }

    /// In color the CLI's own text has its look, and a Ctrl+S that does nothing
    /// proves nothing: the draft counts, and holds while a pane too short for it
    /// hides it.
    #[test]
    fn in_color_a_ctrl_s_that_does_nothing_makes_no_draft_the_clis_own() {
        let id = "color-in-vain";
        let account = std::env::temp_dir().join(format!("tonarius-{id}-{}", std::process::id()));
        std::fs::create_dir_all(&account).unwrap();
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed("s", ".", &account.to_string_lossy());
        let pty = crate::pty::manager();
        let rule = format!("\x1b[90m{}\x1b[39m", "─".repeat(100));
        let recalled = format!("\x1b[2J\x1b[27;1H{rule}\x1b[28;1H❯ run it\x1b[29;1H{rule}\x1b[28;3H\x1b[?25h");
        pressed(&terminal, id, "\x1b[B", &recalled);
        assert!(pty.has_draft(id));
        assert_eq!(type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1), Ok(None));
        assert_eq!(all_keys(&terminal, 1), ["\x13"]);
        terminal.show_output("\x1b[2J\x1b[H  some output\x1b[?25l");
        assert!(!pty.can_type(id), "it may be there still");
        crate::activity::forget(id);
        let _ = std::fs::remove_dir_all(&account);
    }

    /// Ctrl+X begins a chord, which the CLI waits 3 s for: a Ctrl+S then would
    /// send what is in the composer, not put it aside. None goes until it is over.
    fn a_chord_is_let_end(id: &str, shows: &str) {
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        let send = || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1);
        pressed(&terminal, id, "\x1b[B", shows);
        pressed(&terminal, id, "\x18", "\x1b7\x1b[26;1H.\x1b8");
        terminal.typed_at(now_ms() - 2_000);
        assert_eq!(send(), Ok(None));
        assert_eq!(keys_in(&terminal, 200), None, "the chord may be open");
        terminal.typed_at(now_ms() - 60_000);
        send().unwrap();
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\x13"), "it is over");
        crate::activity::forget(id);
    }

    #[test]
    fn no_ctrl_s_goes_into_a_chord_the_person_began() {
        let rule = format!("\x1b[90m{}\x1b[39m", "─".repeat(100));
        let screen = format!("\x1b[2J\x1b[27;1H{rule}\x1b[28;1H❯ run it\x1b[29;1H{rule}\x1b[28;9H\x1b[?25h");
        a_chord_is_let_end("chord-color", &screen);
    }

    #[test]
    fn without_color_no_ctrl_s_goes_into_a_chord_the_person_began() {
        a_chord_is_let_end("chord-no-color", no_color!("history-conpty"));
    }

    /// The draft is back with its caret at the start and the mark not gone yet: no
    /// Ctrl+S puts it aside again.
    #[test]
    fn without_color_a_draft_that_came_back_is_not_put_aside_again() {
        let id = "nc-back";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        pressed(&terminal, id, "\x1b[B", no_color!("history-conpty"));
        let typing = std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\x13"));
        terminal.show_output(no_color!("stashed-conpty"));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("a notice"));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\r"));
        terminal.show_output(no_color!("history-conpty"));
        terminal.show_output("\x1b[26;1H\x1b[K\x1b[26;86Hdraft stashed\x1b[28;3H");
        assert!(pty.composer(id).is_some_and(|c| c.stashed && !c.text.is_empty()));
        assert_eq!(keys_in(&terminal, 5_000), None, "it is where it was");
        assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Queued)));
        crate::activity::forget(id);
    }

    /// A CLI that draws nothing for a while shows its own text where Tonarius's went:
    /// a second Enter would come after the draft the first brings back, and send
    /// it. Where the person put theirs aside, and where Ctrl+S left it as it was.
    #[test]
    fn without_color_a_stalled_cli_gets_one_enter() {
        std::thread::scope(|s| {
            s.spawn(|| {
                let id = "nc-stalled-theirs";
                let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
                let pty = crate::pty::manager();
                pressed(&terminal, id, "alpha beta", no_color!("draft-home-conpty"));
                pressed(&terminal, id, "\x13", no_color!("stashed-conpty"));
                let typed = type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Idle), 9);
                assert_ne!(typed, Ok(Some(Typed::Unsent)), "{id}");
                assert_eq!(all_keys(&terminal, 2), ["a notice", "\r"], "{id}");
                crate::activity::forget(id);
            });
            s.spawn(|| {
                let id = "nc-stalled-recalled";
                let account = std::env::temp_dir().join(format!("tonarius-{id}-{}", std::process::id()));
                std::fs::create_dir_all(&account).unwrap();
                let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
                terminal.resumed("s", ".", &account.to_string_lossy());
                let pty = crate::pty::manager();
                pressed(&terminal, id, "\x1b[B", no_color!("history-conpty"));
                let typed = type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Idle), 9);
                assert_ne!(typed, Ok(Some(Typed::Unsent)), "{id}");
                assert_eq!(all_keys(&terminal, 3), ["\x13", "a notice", "\r"], "{id}");
                crate::activity::forget(id);
                let _ = std::fs::remove_dir_all(&account);
            });
        });
    }

    /// A CLI that woke after Tonarius took its silence for an answer: it puts the
    /// draft aside, sends the first notice and brings the draft back, the caret
    /// before it. The next notice goes in only after a Ctrl+S of its own.
    #[test]
    fn without_color_a_draft_back_after_a_stall_is_not_the_clis_own() {
        std::thread::scope(|s| {
            for (id, key, draft) in [
                ("nc-woke-recalled", "\x1b[B", no_color!("history-conpty")),
                ("nc-woke-typed", "alpha beta", no_color!("draft-home-conpty")),
            ] {
                s.spawn(move || {
                    let account = std::env::temp_dir().join(format!("tonarius-{id}-{}", std::process::id()));
                    std::fs::create_dir_all(&account).unwrap();
                    let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
                    terminal.resumed("s", ".", &account.to_string_lossy());
                    let pty = crate::pty::manager();
                    pressed(&terminal, id, key, draft);
                    let typed = type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1);
                    assert_eq!(typed, Ok(Some(Typed::Queued)), "{id}");
                    assert_eq!(all_keys(&terminal, 3), ["\x13", "a notice", "\r"], "{id}: it draws nothing");
                    terminal.show_output(draft);
                    let typing = std::thread::spawn(move || type_text(pty, id, "the next", &[], Some(crate::activity::Turn::Busy), 1));
                    assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\x13"), "{id}: the draft first");
                    terminal.show_output(no_color!("stashed-conpty"));
                    assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("the next"), "{id}");
                    assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\r"), "{id}");
                    terminal.show_output(draft);
                    assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Queued)), "{id}");
                    assert!(pty.has_draft(id), "{id}: back in place");
                    crate::activity::forget(id);
                    let _ = std::fs::remove_dir_all(&account);
                });
            }
        });
    }

    /// The CLI's own text that only a Ctrl+S tells from a draft lets every notice
    /// in, one Ctrl+S each, however many come.
    #[test]
    fn without_color_the_clis_own_text_is_proved_for_each_notice() {
        let id = "nc-proved";
        let account = std::env::temp_dir().join(format!("tonarius-{id}-{}", std::process::id()));
        std::fs::create_dir_all(&account).unwrap();
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed("s", ".", &account.to_string_lossy());
        let pty = crate::pty::manager();
        pressed(&terminal, id, "\x17", no_color!("placeholder-conpty"));
        // One more than the tries a text gets that no Ctrl+S tells (`STASH_TRIES`).
        for nth in 1..=4 {
            let typed = type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1);
            assert_eq!(typed, Ok(Some(Typed::Queued)), "notice {nth}");
            assert_eq!(all_keys(&terminal, 3), ["\x13", "a notice", "\r"], "notice {nth}");
            terminal.show_output(no_color!("placeholder-conpty"));
        }
        crate::activity::forget(id);
        let _ = std::fs::remove_dir_all(&account);
    }

    /// In a pane without the focus, on Linux, no caret shows Tonarius's text to be
    /// typed. What stood there before the Enter is known all the same: a draft
    /// that comes back as the one mark of a long paste is not it, and gets none.
    #[test]
    fn without_color_a_long_draft_back_without_the_focus_gets_no_enter() {
        let id = "nc-back-unfocused";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        let rule = "─".repeat(100);
        let shows = |text: &str| {
            let caret = 3 + text.chars().count();
            format!("\x1b[?25l\x1b[2J\x1b[3;1H{rule}\x1b[4;1H❯\u{a0}{text}\x1b[5;1H{rule}\x1b[4;{caret}H")
        };
        terminal.show_output(&shows(""));
        let typing = std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Idle), 9));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("a notice"));
        terminal.show_output(&shows("a notice"));
        assert!(pty.composer_seen(id).is_some_and(|c| c.caret == crate::pty::Caret::Hidden));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\r"));
        terminal.show_output(&shows("[Pasted text #1 +29 lines]"));
        assert_ne!(typing.join().unwrap(), Ok(Some(Typed::Unsent)));
        assert_eq!(keys_in(&terminal, 300), None, "it would send the draft");
        crate::activity::forget(id);
    }

    /// With one draft aside and a key since, the text in the composer may be the
    /// CLI's own or a second draft, and no Ctrl+S may tell: it holds, and the row
    /// says what lets the messages in, true of both.
    #[test]
    fn without_color_what_stands_beside_a_draft_put_aside_is_not_called_one() {
        let (id, caller) = ("nc-aside-key", "nc-aside-key-caller");
        for (who, tools) in [(caller, true), (id, false)] {
            register(who, Provider::Claude, "C:\\p", "C:\\acc\\one", None, tools, serde_json::json!({}));
        }
        let _sweep = crate::agents::test_support::sweep_only(&[id]);
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        pressed(&terminal, id, "alpha beta", no_color!("draft-home-conpty"));
        pressed(&terminal, id, "\x13", no_color!("stashed-conpty"));
        pressed(&terminal, id, "\x1b[C", "\x1b7\x1b[1;1H.\x1b8");
        assert!(send(caller, id, "hello", false, None, true).unwrap().held);
        assert_eq!(keys_in(&terminal, 300), None);
        let row = serde_json::to_value(crate::pty::row_for_test(id)).unwrap();
        let says = "A draft is put aside already, so Tonarius leaves the composer as it is. They go in after your next prompt.";
        assert_eq!((&row["held"], &row["draftStays"]), (&1.into(), &says.into()));
        drop(terminal);
        crate::activity::forget(id);
        for who in [id, caller] {
            forget(who);
        }
    }

    /// The mark of a draft put aside is seen without its color: no Ctrl+S goes on
    /// a new draft, which would take the place of the one aside.
    #[test]
    fn without_color_a_draft_put_aside_is_not_replaced() {
        let id = "nc-aside";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        terminal.show_output(no_color!("stashed-conpty"));
        pressed(&terminal, id, "x", "\x1b[28;3Hx\x1b[K");
        assert!(pty.composer(id).is_some_and(|c| c.stashed && c.text == "x"));
        assert_eq!(type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1), Ok(None));
        assert_eq!(keys_in(&terminal, 300), None);
        crate::activity::forget(id);
    }

    /// The person put theirs aside themselves: what shows then is the CLI's own.
    #[test]
    fn without_color_text_goes_in_once_the_person_put_theirs_aside() {
        let id = "nc-theirs";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        pressed(&terminal, id, "alpha beta", no_color!("draft-home-conpty"));
        assert!(pty.has_draft(id));
        pressed(&terminal, id, "\x13", no_color!("stashed-conpty"));
        assert!(pty.can_type(id) && !pty.has_draft(id));
        let typed = type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1);
        assert_eq!(typed, Ok(Some(Typed::Queued)));
        assert_eq!(all_keys(&terminal, 2), ["a notice", "\r"]);
        crate::activity::forget(id);
    }

    /// A draft scrolled so far that its first row is out of view does not read:
    /// it holds the text, no Ctrl+S goes, and the row says why.
    #[test]
    fn a_draft_scrolled_out_of_view_holds_and_the_row_says_so() {
        let (id, caller) = ("nc-scrolled", "nc-scrolled-caller");
        for (who, tools) in [(caller, true), (id, false)] {
            register(who, Provider::Claude, "C:\\p", "C:\\acc\\one", None, tools, serde_json::json!({}));
        }
        let _sweep = crate::agents::test_support::sweep_only(&[id]);
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let (over, under) = ("─── ↑ 4 more ", "─── ↓ 3 more ");
        let scrolled = format!("\x1b[2J\x1b[3;1H{over}\x1b[4;1H  one line\x1b[5;1H  and another\x1b[6;1H{under}\x1b[?25h\x1b[5;6H");
        pressed(&terminal, id, "one line and another", &scrolled);
        assert!(send(caller, id, "hello", false, None, true).unwrap().held);
        assert_eq!(keys_in(&terminal, 300), None);
        let row = serde_json::to_value(crate::pty::row_for_test(id)).unwrap();
        assert_eq!((&row["held"], &row["draft"], &row["draftStays"]), (&1.into(), &true.into(), &STAYS.into()));
        drop(terminal);
        crate::activity::forget(id);
        for who in [id, caller] {
            forget(who);
        }
    }

    /// After a key that may have put text there, the placeholder is told by a
    /// Ctrl+S, which leaves it as it was.
    #[test]
    fn without_color_text_ctrl_s_leaves_as_it_was_is_the_clis_own() {
        let id = "nc-esc";
        let account = std::env::temp_dir().join(format!("tonarius-nc-esc-{}", std::process::id()));
        std::fs::create_dir_all(&account).unwrap();
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed("s", ".", &account.to_string_lossy());
        let pty = crate::pty::manager();
        pressed(&terminal, id, "\x1b", no_color!("placeholder-conpty"));
        let typed = type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1);
        assert_eq!(typed, Ok(Some(Typed::Queued)));
        assert_eq!(all_keys(&terminal, 3), ["\x13", "a notice", "\r"]);
        assert!(!pty.can_type(id), "good for that one text");
        crate::activity::forget(id);
        let _ = std::fs::remove_dir_all(&account);
    }

    /// Where Ctrl+S is another key of the person's it proves nothing: the text
    /// may be a draft and stays, Tonarius's waits, the row says why, and Ctrl+S is not
    /// pressed for good. A key of the person's begins it anew.
    #[test]
    fn a_draft_ctrl_s_does_nothing_to_holds_and_the_row_says_so() {
        let id = "nc-rebound";
        let caller = "nc-rebound-caller";
        let account = std::env::temp_dir().join(format!("tonarius-nc-rebound-{}", std::process::id()));
        std::fs::create_dir_all(&account).unwrap();
        let bindings = r#"{"bindings":[{"context":"Chat","bindings":{"ctrl+s":"chat:submit"}}]}"#;
        std::fs::write(account.join("keybindings.json"), bindings).unwrap();
        for (who, tools) in [(caller, true), (id, false)] {
            register(who, Provider::Claude, "C:\\p", "C:\\acc\\one", None, tools, serde_json::json!({}));
        }
        let _sweep = crate::agents::test_support::sweep_only(&[id]);
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed("s", ".", &account.to_string_lossy());
        let pty = crate::pty::manager();
        pressed(&terminal, id, "\x1b[B", no_color!("history-conpty"));
        let row = || serde_json::to_value(crate::pty::row_for_test(id)).unwrap();
        assert!(send(caller, id, "hello", false, None, true).unwrap().held);
        assert_eq!((&row()["held"], &row()["draft"], &row()["draftStays"]), (&1.into(), &true.into(), &STAYS.into()));
        for _ in 0..4 {
            terminal.show_output("\x1b7\x1b[1;1H.\x1b8");
            assert_eq!(type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1), Ok(None));
        }
        assert_eq!(all_keys(&terminal, 3), ["\x13"; 3], "and no more");
        pressed(&terminal, id, "\x1b[C", "\x1b[28;4H");
        assert_eq!(row()["draftStays"], serde_json::Value::Null, "a key of theirs: looked at anew");
        assert_eq!(type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1), Ok(None));
        assert_eq!(all_keys(&terminal, 1), ["\x13"]);
        drop(terminal);
        crate::activity::forget(id);
        for who in [id, caller] {
            forget(who);
        }
        let _ = std::fs::remove_dir_all(&account);
    }

    /// Text come into the composer since the look that let Tonarius's in: the paste
    /// does not go, and the text waits.
    #[test]
    fn the_composer_is_looked_at_again_right_before_the_paste() {
        use crate::agents::test_support::stop_at;
        let wait = std::time::Duration::from_millis(300);
        for (provider, id) in [(Provider::Claude, "bp-claude"), (Provider::Codex, "bp-codex")] {
            let terminal = crate::pty::notice_terminal(id, provider, false);
            let pty = crate::pty::manager();
            let show = |text: &str| match provider {
                Provider::Claude => terminal.show_output(&claude_composer(text, false, true)),
                Provider::Codex => terminal.show_output(&format!("\x1b[2J\x1b[H› {text}")),
            };
            show("");
            let stop = stop_at("before the paste", id);
            let typing = std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1));
            stop.wait();
            show("a prompt put back");
            stop.go();
            assert_eq!(typing.join().unwrap(), Ok(None), "{id}: it waits");
            assert!(terminal.input.recv_timeout(wait).is_err(), "{id}: nothing is typed");
            crate::activity::forget(id);
        }
        // A key of the person's waits behind the text, and does not go with it.
        let id = "bp-keys";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        terminal.show_output(&claude_composer("", false, true));
        let stop = stop_at("before the paste", id);
        let typing = std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1));
        stop.wait();
        crate::pty::write_for(id.into(), "x".into(), None, None, None).unwrap();
        stop.go();
        assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Queued)));
        assert_eq!(terminal.input.recv_timeout(wait * 10).as_deref(), Ok("a notice"));
        assert_eq!(terminal.input.recv_timeout(wait * 10).as_deref(), Ok("\r"));
        assert_eq!(terminal.input.recv_timeout(wait * 10).as_deref(), Ok("x"));
        crate::activity::forget(id);
    }

    /// With a draft aside, a composer no longer empty takes no paste, and
    /// no second Ctrl+S, which would replace the draft put aside.
    #[test]
    fn text_come_up_over_a_stashed_draft_takes_no_paste() {
        let id = "bp-stash";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        terminal.show_output(&claude_composer("a draft", false, true));
        let stop = crate::agents::test_support::stop_at("before the paste", id);
        let typing = std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1));
        assert_eq!(terminal.input.recv_timeout(std::time::Duration::from_secs(10)).as_deref(), Ok("\x13"));
        terminal.show_output(&claude_composer("", true, true));
        stop.wait();
        terminal.show_output(&claude_composer("a prompt put back", true, true));
        stop.go();
        assert_eq!(typing.join().unwrap(), Ok(None));
        assert!(terminal.input.recv_timeout(std::time::Duration::from_millis(300)).is_err());
        crate::activity::forget(id);
    }

    /// Ctrl+S goes to a composer the CLI has drawn since the last key that typed,
    /// and since Tonarius's own last one: pressed again on a stalled CLI, it would
    /// put what came since in the place of the draft put aside.
    #[test]
    fn a_stalled_cli_gets_no_second_ctrl_s() {
        let id = "ss-stalled";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        let send = || std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1));
        let key = |ms: u64| terminal.input.recv_timeout(std::time::Duration::from_millis(ms)).ok();
        terminal.show_output(&claude_composer("a draft", false, true));
        crate::pty::write_for(id.into(), "x".into(), None, None, None).unwrap();
        assert_eq!(key(10_000).as_deref(), Some("x"));
        terminal.typed_at(now_ms() - 30_000);
        assert_eq!(send().join().unwrap(), Ok(None), "the key is not drawn yet");
        assert_eq!(key(0), None);
        terminal.show_output(&claude_composer("a draftx", false, true));
        assert_eq!(send().join().unwrap(), Ok(None), "the CLI never took the key");
        assert_eq!(key(0).as_deref(), Some("\x13"));
        assert_eq!(send().join().unwrap(), Ok(None));
        assert_eq!(key(0), None, "nothing drawn since the first Ctrl+S");
        terminal.show_output(&claude_composer("a draftx", false, true));
        let sending = send();
        assert_eq!(key(10_000).as_deref(), Some("\x13"), "drawn again, the draft in place");
        sending.join().unwrap().unwrap();
        crate::activity::forget(id);
    }

    /// After a key that is not counted, a CLI slow to draw it gets no text over
    /// its old empty composer, though the key has long settled.
    #[test]
    fn text_waits_out_a_key_the_cli_has_not_drawn() {
        for (provider, id) in [(Provider::Claude, "wk-claude"), (Provider::Codex, "wk-codex")] {
            let terminal = crate::pty::notice_terminal(id, provider, false);
            let pty = crate::pty::manager();
            let send = || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1);
            if provider == Provider::Claude {
                terminal.show_output(&claude_composer("", false, true));
            }
            crate::pty::write_for(id.into(), "\x1b[A".into(), None, None, None).unwrap();
            assert!(terminal.input.recv_timeout(std::time::Duration::from_secs(10)).is_ok(), "{id}");
            terminal.typed_at(now_ms() - 4_000);
            assert_eq!(send(), Ok(None), "{id}");
            assert!(terminal.input.try_recv().is_err(), "{id}: nothing is typed");
            terminal.typed_at(now_ms() - 11_000);
            assert_eq!(send(), Ok(Some(Typed::Queued)), "{id}: it was an arrow that draws nothing");
            crate::activity::forget(id);
        }
    }

    /// A panel left open over the prompt holds messages in either CLI, and the
    /// row says why; the prompt in view, it does not say it is missing.
    #[test]
    fn a_row_says_the_prompt_is_not_visible_in_either_cli() {
        for (provider, id) in [(Provider::Claude, "np-claude"), (Provider::Codex, "np-codex")] {
            let caller = format!("{id}-caller");
            for (who, tools) in [(caller.as_str(), true), (id, false)] {
                register(who, provider, "C:\\p", "C:\\acc\\one", None, tools, serde_json::json!({}));
            }
            let _sweep = crate::agents::test_support::sweep_only(&[id]);
            let terminal = crate::pty::notice_terminal(id, provider, false);
            let row = || serde_json::to_value(crate::pty::row_for_test(id)).unwrap();
            crate::pty::write_for(id.into(), "\x1b[A".into(), None, None, None).unwrap();
            assert!(terminal.input.recv_timeout(std::time::Duration::from_secs(10)).is_ok(), "{id}");
            terminal.typed_at(now_ms() - 60_000);
            terminal.show_output("\x1b[2J\x1b[H  Settings\r\n\r\n  Theme  dark\x1b[?25l");
            assert!(send(&caller, id, "hello", false, None, true).unwrap().held, "{id}");
            let looks = row();
            assert_eq!((&looks["held"], &looks["draft"]), (&1.into(), &false.into()), "{id}: {looks}");
            assert_eq!(looks["promptHidden"], true, "{id}: {looks}");
            if provider == Provider::Claude {
                // Esc, the way back the row names, would dismiss a question.
                question_up(id);
                assert_ne!(row()["promptHidden"], true, "{id}: a question over the prompt");
                crate::agents::on_hook(id, r#"{"hook_event_name":"Stop"}"#);
            }
            let prompt =
                if provider == Provider::Claude { claude_composer("", false, true) } else { "\x1b[2J\x1b[H› \x1b[?25h\x1b[1;3H".into() };
            terminal.show_output(&prompt);
            terminal.typed_at(now_ms());
            assert_ne!(row()["promptHidden"], true, "{id}: a key a moment ago hides nothing");
            drop(terminal);
            crate::activity::forget(id);
            for who in [id, caller.as_str()] {
                forget(who);
            }
        }
    }

    /// A prompt a CLI starts with is the person's to answer: a send into the
    /// chat is held and says so, and goes in once the composer is up.
    #[test]
    fn text_waits_for_a_start_up_prompt_to_be_answered() {
        let rule = "─".repeat(60);
        for (id, provider, prompt, composer) in [
            (
                "st-claude",
                Provider::Claude,
                "  Settings Error\r\n\r\n  ❯ 1. Fix with Claude\r\n    2. Exit and fix manually\r\n\r\n  enter to confirm · esc to cancel\x1b[?25l",
                format!("\x1b[3;1H{rule}\x1b[4;1H❯ \x1b[5;1H{rule}\x1b[?25h\x1b[4;3H"),
            ),
            (
                "st-codex",
                Provider::Codex,
                "  Hooks need review\r\n\r\n› 1. Review hooks\r\n  2. Trust all and continue\r\n\r\n  enter confirm · esc skip\x1b[?25l",
                "› \x1b[?25h\x1b[1;3H".to_string(),
            ),
        ] {
            let caller = format!("{id}-caller");
            for (who, tools) in [(caller.as_str(), true), (id, false)] {
                register(who, provider, "C:\\p", "C:\\acc\\one", None, tools, serde_json::json!({}));
            }
            let _sweep = crate::agents::test_support::sweep_only(&[id]);
            let terminal = crate::pty::notice_terminal(id, provider, false);
            let pty = crate::pty::manager();
            let spawned = pty.probe(id).unwrap().spawned_at_ms;
            let quiet = || assert!(terminal.input.recv_timeout(std::time::Duration::from_millis(600)).is_err(), "{id}: nothing is typed");
            terminal.show_output(&format!("\x1b[2J\x1b[H{prompt}"));
            // As last read, and before any read of a CLI started again: its
            // track still has the word of the one before it.
            for read_of in [spawned, spawned - 1] {
                crate::activity::started_for_test(id, read_of, crate::pty::AtStart::Held);
                assert!(at_start_prompt(pty, id), "{id}");
                assert_eq!(type_text(pty, id, "a notice", &[], None, 0), Ok(None), "{id}");
            }
            crate::activity::started_for_test(id, spawned, crate::pty::AtStart::Held);
            assert!(!has_started(pty, id, 0), "{id}: a prompt it starts with is no turn begun");
            let sent = send(&caller, id, "hello", false, None, true).unwrap();
            assert!(sent.held && !sent.started && !sent.queued, "{id}");
            quiet();
            crate::agents::held::deliver_held(pty);
            assert!(crate::agents::held::is_held(&caller, id), "{id}: held for as long as the prompt stands");
            quiet();
            // Answered, the CLI on its way to its composer: not yet.
            terminal.show_output("\x1b[2J\x1b[H  Loading");
            crate::agents::held::deliver_held(pty);
            quiet();
            // Nor once a read has found it there, off the prompt.
            crate::activity::started_for_test(id, spawned, crate::pty::AtStart::Neither);
            crate::agents::held::deliver_held(pty);
            quiet();
            assert!(crate::agents::held::is_held(&caller, id), "{id}: held until the composer shows");
            terminal.show_output(&format!("\x1b[2J\x1b[H{composer}"));
            assert!(!at_start_prompt(pty, id), "{id}");
            crate::agents::held::deliver_held(pty);
            assert!(!crate::agents::held::is_held(&caller, id), "{id}: in, once answered");
            let typed: String = terminal.input.try_iter().collect();
            assert!(typed.contains("hello") && typed.ends_with('\r'), "{id}: {typed:?}");
            drop(terminal);
            crate::activity::forget(id);
            for who in [id, caller.as_str()] {
                forget(who);
            }
        }
    }

    /// A CLI at its composer that has said nothing yet is in no turn: an Enter it
    /// missed goes again, and the text counts as taken once it is.
    #[test]
    fn an_enter_missed_by_a_cli_not_heard_from_goes_again() {
        use crate::activity::Turn;
        let rule = "─".repeat(60);
        for (id, provider, composer) in [
            ("me-claude", Provider::Claude, format!("\x1b[2J\x1b[3;1H{rule}\x1b[4;1H❯ hello\x1b[5;1H{rule}\x1b[?25h\x1b[4;8H")),
            ("me-codex", Provider::Codex, "\x1b[2J\x1b[H› hello\x1b[?25h\x1b[1;8H".to_string()),
        ] {
            let terminal = crate::pty::notice_terminal(id, provider, false);
            let pty = crate::pty::manager();
            let key = || terminal.input.recv_timeout(std::time::Duration::from_secs(10)).ok();
            terminal.show_output(&composer.replace("hello", "").replace(";8H", ";3H"));
            // As last read: on its way to the composer it now shows.
            crate::activity::started_for_test(id, pty.probe(id).unwrap().spawned_at_ms, crate::pty::AtStart::Neither);
            let turn = crate::activity::turn_state(id).map(|t| t.turn);
            assert_eq!(turn, Some(Turn::Busy), "{id}: not known");
            // No turn ends past this count: only the screen can tell of one.
            let typing = std::thread::spawn(move || type_text(pty, id, "hello", &[], turn, 9));
            assert_eq!(key().as_deref(), Some("hello"), "{id}");
            assert_eq!(key().as_deref(), Some("\r"), "{id}");
            terminal.show_output(&composer);
            assert_eq!(key().as_deref(), Some("\r"), "{id}: the text still sits there");
            terminal.show_output("\x1b[2J\x1b[H  Working (1s • esc to interrupt)");
            assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Started)), "{id}");
            drop(terminal);
            crate::activity::forget(id);
        }
    }

    fn composer(provider: Provider, holds: &str) -> String {
        let (rule, at) = ("─".repeat(60), 3 + holds.chars().count());
        match provider {
            Provider::Claude => format!("\x1b[2J\x1b[3;1H{rule}\x1b[4;1H❯ {holds}\x1b[5;1H{rule}\x1b[?25h\x1b[4;{at}H"),
            Provider::Codex => format!("\x1b[2J\x1b[H› {holds}\x1b[?25h\x1b[1;{at}H"),
        }
    }

    /// Text that changed while its old copy stood unsent in the composer: the
    /// copy goes first, neither stashed nor waited out, and the new text after
    /// it. Not once the person has pressed a key there.
    #[test]
    fn a_changed_text_follows_the_copy_left_standing() {
        let one = |provider: Provider, key: bool| {
            let id = format!("ch-{provider:?}-{key}");
            let terminal = crate::pty::notice_terminal(&id, provider, false);
            let pty = crate::pty::manager();
            let input = || terminal.input.recv_timeout(std::time::Duration::from_secs(10)).ok();
            terminal.turns.store(false, std::sync::atomic::Ordering::SeqCst);
            terminal.show_output(&composer(provider, ""));
            let typing = std::thread::spawn({
                let id = id.clone();
                move || type_text(pty, &id, "one", &[], Some(crate::activity::Turn::Idle), 9)
            });
            assert_eq!(input().as_deref(), Some("one"), "{id}");
            for _ in 0..2 {
                assert_eq!(input().as_deref(), Some("\r"), "{id}");
                terminal.show_output(&composer(provider, "one"));
            }
            assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Unsent)), "{id}");
            terminal.turns.store(true, std::sync::atomic::Ordering::SeqCst);
            let two = |baseline| type_text(pty, &id, "two", &[], Some(crate::activity::Turn::Idle), baseline);
            if key {
                crate::pty::write_for(id.clone(), "\x1b[C".into(), None, None, None).unwrap();
                assert_eq!(input().as_deref(), Some("\x1b[C"), "{id}");
                assert_eq!(two(1), Ok(None), "{id}");
                assert!(!terminal.input.try_iter().any(|sent| sent == "\r"), "{id}: theirs to send now");
            } else {
                assert_eq!(two(1), Ok(None), "{id}: still to go");
                assert_eq!(terminal.input.try_iter().collect::<Vec<_>>(), ["\r"], "{id}: the copy");
                terminal.show_output(&composer(provider, ""));
                assert_eq!(two(2), Ok(Some(Typed::Started)), "{id}");
                assert_eq!(terminal.input.try_iter().collect::<Vec<_>>(), ["two", "\r"], "{id}");
            }
            crate::activity::forget(&id);
        };
        std::thread::scope(|s| {
            for provider in Provider::ALL {
                for key in [false, true] {
                    s.spawn(move || one(provider, key));
                }
            }
        });
    }

    /// The second Enter goes to Tonarius's text and to nothing that has come in its
    /// place, and the caller hears what became of the text.
    #[test]
    fn a_second_enter_goes_only_where_the_text_still_stands() {
        const DIALOG: &str =
            "\x1b[2J\x1b[H  Switch the model?\r\n\r\n❯ 1. Yes\r\n  2. No\r\n\r\n  enter to confirm · esc to cancel\x1b[?25l";
        let one = |provider: Provider, case: &str| {
            let id = format!("se-{}-{case}", if provider == Provider::Claude { "claude" } else { "codex" });
            let terminal = crate::pty::notice_terminal(&id, provider, false);
            let pty = crate::pty::manager();
            terminal.show_output(&composer(provider, ""));
            let typing = std::thread::spawn({
                let id = id.clone();
                // No turn ends past this count.
                move || type_text(pty, &id, "hello", &[], Some(crate::activity::Turn::Idle), 9)
            });
            let key = |wait: u64| terminal.input.recv_timeout(std::time::Duration::from_secs(wait)).ok();
            assert_eq!(key(10).as_deref(), Some("hello"), "{id}");
            if case == "stalled" {
                // The CLI takes nothing in once the text shows: it may yet.
                terminal.show_output(&composer(provider, "hello"));
                assert_eq!(key(10).as_deref(), Some("\r"), "{id}");
                assert_eq!(key(5).as_deref(), Some("\r"), "{id}: the text still stands");
                assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Unsure)), "{id}: it may run later");
                crate::activity::forget(&id);
                return;
            }
            assert_eq!(key(10).as_deref(), Some("\r"), "{id}");
            let (shows, again, outcome) = match case {
                "text" => (composer(provider, "hello"), Some("\r"), Typed::Unsent),
                "unseen" => (composer(provider, "hello").replace("\x1b[?25h", "\x1b[?25l"), Some("\r"), Typed::Unsent),
                "taken" => (composer(provider, ""), None, Typed::Taken),
                "draft" => (composer(provider, "a draft"), None, Typed::Unsure),
                _ => (DIALOG.to_string(), None, Typed::Unsure),
            };
            terminal.show_output(&shows);
            let second = key(5);
            // The test terminal clears a Codex composer on Enter.
            terminal.show_output(&shows);
            assert_eq!(second.as_deref(), again, "{id}");
            assert_eq!(typing.join().unwrap(), Ok(Some(outcome)), "{id}");
            assert_eq!(key(0), None, "{id}: and no third");
            crate::activity::forget(&id);
        };
        std::thread::scope(|s| {
            for case in ["text", "taken", "draft", "dialog"] {
                for provider in Provider::ALL {
                    s.spawn(move || one(provider, case));
                }
            }
            // As Claude Code draws it in a pane without the focus.
            s.spawn(move || one(Provider::Claude, "unseen"));
            s.spawn(move || one(Provider::Claude, "stalled"));
        });
    }

    /// An update's stop that comes as the second Enter is due: the text still
    /// stands there, unsent, and goes with the CLI.
    #[test]
    fn text_an_updates_stop_leaves_standing_is_unsent() {
        let _alone = crate::agents::stops_for_test();
        let id = "us-claude";
        crate::starts::under_update_for_test(id);
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        let key = || terminal.input.recv_timeout(std::time::Duration::from_secs(10)).ok();
        terminal.show_output(&claude_composer("", false, true));
        let stop = crate::agents::test_support::stop_at("before the second Enter", id);
        let typing = std::thread::spawn(move || type_text(pty, id, "hello", &[], Some(crate::activity::Turn::Idle), 9));
        assert_eq!(key().as_deref(), Some("hello"));
        assert_eq!(key().as_deref(), Some("\r"));
        terminal.show_output(&claude_composer("hello", false, true));
        stop.wait();
        crate::starts::set_update(true);
        stop.go();
        let typed = typing.join().unwrap();
        crate::starts::set_update(false);
        assert_eq!(typed, Ok(Some(Typed::Unsent)));
        assert!(terminal.input.try_recv().is_err(), "no second Enter");
        crate::activity::forget(id);
    }

    /// With the agents view up, nothing goes into its composer, where it would
    /// start a session of its own: the text waits, the row says that the
    /// prompt is not in view, and it goes in once the person is back. No answer
    /// is pressed there either.
    #[test]
    fn nothing_is_typed_into_the_agents_view() {
        const VIEW: &str = include_str!(concat!("../../fixtures/terminal/", "claude-2.1.358-agents-view-linux.ansi"));
        const LEFT: &str = include_str!(concat!("../../fixtures/terminal/", "claude-2.1.358-agents-view-left-linux.ansi"));
        let (id, caller) = ("vw-claude", "vw-caller");
        for (who, tools) in [(caller, true), (id, false)] {
            register(who, Provider::Claude, "C:\\p", "C:\\acc\\one", None, tools, serde_json::json!({}));
        }
        let _sweep = crate::agents::test_support::sweep_only(&[id]);
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        let quiet = || assert!(terminal.input.recv_timeout(std::time::Duration::from_millis(600)).is_err(), "nothing is typed");
        terminal.show_output(VIEW);
        assert!(send(caller, id, "hello", false, None, true).unwrap().held);
        crate::agents::held::deliver_held(pty);
        quiet();
        assert_eq!(serde_json::to_value(crate::pty::row_for_test(id)).unwrap()["promptHidden"], true);
        question_up(id);
        let e = crate::agents::answer::answer(caller, id, None, &["One".to_string()], None, None, false).err().unwrap();
        assert!(e.contains("agents view"), "{e}");
        quiet();
        crate::agents::on_hook(id, r#"{"hook_event_name":"Stop"}"#);
        crate::activity::between_turns_for_test(id);
        terminal.show_output(LEFT);
        crate::agents::held::deliver_held(pty);
        assert!(!crate::agents::held::is_held(caller, id), "in, once back");
        let typed: String = terminal.input.try_iter().collect();
        assert!(typed.contains("hello") && typed.ends_with('\r'), "{typed:?}");
        drop(terminal);
        crate::activity::forget(id);
        for who in [id, caller] {
            forget(who);
        }
    }

    /// Another session opened from the agents view looks just like the chat,
    /// composer and all: nothing goes into it, no Ctrl+S on a draft there and no
    /// answer either. The row says where the text waits, and it goes in once
    /// the chat's own session is back.
    #[test]
    fn nothing_is_typed_into_another_session_in_the_chats_terminal() {
        const ANOTHER: &str = include_str!(concat!("../../fixtures/terminal/", "claude-2.1.358-another-session-linux.ansi"));
        const BACK: &str = include_str!(concat!("../../fixtures/terminal/", "claude-2.1.358-back-in-the-chat-linux.ansi"));
        let (id, caller, own) = ("ot-claude", "ot-caller", "9c89f2bf-0000-4000-8000-000000000001");
        let account = std::env::temp_dir().join(format!("tonarius-another-session-{}", std::process::id()));
        let shows = |another: bool| crate::claude::session::parked_for_test(&account, own, another);
        for (who, tools) in [(caller, true), (id, false)] {
            register(who, Provider::Claude, "C:\\p", "C:\\acc\\one", None, tools, serde_json::json!({}));
        }
        let _sweep = crate::agents::test_support::sweep_only(&[id]);
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed(own, "/o/proj", account.to_str().unwrap());
        let pty = crate::pty::manager();
        let quiet = || assert!(terminal.input.recv_timeout(std::time::Duration::from_millis(600)).is_err(), "nothing is typed");
        shows(true);
        terminal.show_output(ANOTHER);
        assert_eq!(pty.composer_seen(id).map(|c| c.text).as_deref(), Some(""), "it reads as an empty prompt");
        assert!(send(caller, id, "hello", false, None, true).unwrap().held);
        crate::agents::held::deliver_held(pty);
        quiet();
        let row = serde_json::to_value(crate::pty::row_for_test(id)).unwrap();
        assert_eq!((&row["promptHidden"], &row["anotherShown"], &row["held"]), (&true.into(), &true.into(), &1.into()));
        // The list up in front of it is a view of the CLI's, which Esc closes.
        terminal.show_output(include_str!(concat!("../../fixtures/terminal/", "claude-2.1.358-agents-view-linux.ansi")));
        let row = serde_json::to_value(crate::pty::row_for_test(id)).unwrap();
        assert_eq!(&row["promptHidden"], &serde_json::Value::Bool(true));
        assert_ne!(&row["anotherShown"], &serde_json::Value::Bool(true));
        terminal.show_output(&claude_composer("a draft", false, true));
        assert!(!pty.has_draft(id), "not the chat's");
        crate::agents::held::deliver_held(pty);
        quiet();
        assert!(!crate::agents::notifier::ready_for_notice(pty, id));
        question_up(id);
        let e = crate::agents::answer::answer(caller, id, None, &["One".to_string()], None, None, false).err().unwrap();
        assert!(e.contains("another session"), "{e}");
        quiet();
        crate::agents::on_hook(id, r#"{"hook_event_name":"Stop"}"#);
        crate::activity::between_turns_for_test(id);
        shows(false);
        terminal.show_output(BACK);
        crate::agents::held::deliver_held(pty);
        assert!(!crate::agents::held::is_held(caller, id), "in, once back");
        let typed: String = terminal.input.try_iter().collect();
        assert!(typed.contains("hello") && typed.ends_with('\r'), "{typed:?}");
        drop(terminal);
        crate::activity::forget(id);
        for who in [id, caller] {
            forget(who);
        }
        let _ = std::fs::remove_dir_all(&account);
    }

    /// The terminal goes to another session between the look that let a text in
    /// and its paste.
    #[test]
    fn a_text_does_not_follow_the_terminal_into_another_session() {
        let (id, own) = ("ot-late", "9c89f2bf-0000-4000-8000-000000000001");
        let account = std::env::temp_dir().join(format!("tonarius-another-late-{}", std::process::id()));
        crate::claude::session::parked_for_test(&account, own, false);
        for text in ["", "a draft"] {
            crate::claude::session::parked_for_test(&account, own, false);
            let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
            terminal.resumed(own, "/o/proj", account.to_str().unwrap());
            terminal.show_output(&claude_composer(text, false, true));
            let stop = crate::agents::test_support::stop_at("before the paste", id);
            let typing = std::thread::spawn(move || type_text(crate::pty::manager(), id, "hello", &[], None, 9));
            if !text.is_empty() {
                assert_eq!(terminal.input.recv_timeout(std::time::Duration::from_secs(10)).as_deref(), Ok("\x13"));
                terminal.show_output(&claude_composer("", true, true));
            }
            stop.wait();
            crate::claude::session::parked_for_test(&account, own, true);
            stop.go();
            assert_eq!(typing.join().unwrap(), Ok(None), "{text:?}");
            assert!(terminal.input.try_recv().is_err(), "{text:?}: nothing is typed");
            drop(terminal);
            crate::activity::forget(id);
        }
        // Gone there with the text in, a draft put aside for it: no Enter.
        crate::claude::session::parked_for_test(&account, own, false);
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed(own, "/o/proj", account.to_str().unwrap());
        terminal.show_output(&claude_composer("a draft", false, true));
        let stop = crate::agents::test_support::stop_at("after the paste", id);
        let typing = std::thread::spawn(move || type_text(crate::pty::manager(), id, "hello", &[], None, 9));
        assert_eq!(terminal.input.recv_timeout(std::time::Duration::from_secs(10)).as_deref(), Ok("\x13"));
        terminal.show_output(&claude_composer("", true, true));
        stop.wait();
        crate::claude::session::parked_for_test(&account, own, true);
        stop.go();
        assert_eq!(typing.join().unwrap(), Ok(None));
        let typed: String = terminal.input.try_iter().collect();
        assert!(typed.contains("hello") && !typed.contains('\r'), "{typed:?}");
        drop(terminal);
        crate::activity::forget(id);
        let _ = std::fs::remove_dir_all(&account);
    }

    /// The terminal goes to another session in the middle of putting a draft
    /// aside: no further Ctrl+S goes there, where it would put aside what stands
    /// in that one's composer or bring its own draft back.
    #[test]
    fn no_ctrl_s_follows_the_terminal_into_another_session() {
        let (id, own) = ("ot-stash", "9c89f2bf-0000-4000-8000-000000000001");
        let account = std::env::temp_dir().join(format!("tonarius-another-stash-{}", std::process::id()));
        let shows = |another: bool| crate::claude::session::parked_for_test(&account, own, another);
        // Its empty composer looks like the draft gone with no mark, its own
        // draft put aside like the chat's not back yet.
        for sent in [false, true] {
            shows(false);
            let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
            terminal.resumed(own, "/o/proj", account.to_str().unwrap());
            terminal.show_output(&claude_composer("a draft", false, true));
            let typing =
                std::thread::spawn(move || type_text(crate::pty::manager(), id, "hello", &[], Some(crate::activity::Turn::Busy), 9));
            assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\x13"), "{sent}");
            if sent {
                terminal.show_output(&claude_composer("", true, true));
                assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("hello"));
                assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\r"));
            }
            shows(true);
            terminal.show_output(&claude_composer("", sent, true));
            assert_eq!(typing.join().unwrap(), Ok(sent.then_some(Typed::Queued)), "{sent}");
            assert_eq!(keys_in(&terminal, 300), None, "{sent}: nothing more is pressed");
            drop(terminal);
            crate::activity::forget(id);
        }
        // Without color its placeholder reads as the text Ctrl+S left as it was.
        shows(false);
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed(own, "/o/proj", account.to_str().unwrap());
        pressed(&terminal, id, "\x1b", no_color!("placeholder-conpty"));
        let typing = std::thread::spawn(move || type_text(crate::pty::manager(), id, "hello", &[], Some(crate::activity::Turn::Busy), 9));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\x13"));
        shows(true);
        assert_eq!(typing.join().unwrap(), Ok(None));
        assert_eq!(keys_in(&terminal, 300), None);
        shows(false);
        assert!(!crate::pty::manager().can_type(id), "nothing has told that it is no draft");
        drop(terminal);
        crate::activity::forget(id);
        let _ = std::fs::remove_dir_all(&account);
    }

    /// Left opens the list over an empty composer, and what is typed until the
    /// chat is back goes to the list or into another session: without color too,
    /// the CLI's own text in the chat's is no draft then. What comes after the
    /// key that led back may be one.
    #[test]
    fn without_color_the_way_back_from_another_session_leaves_no_draft() {
        const DOWN: &str = "\x1b[B";
        let own = "9c89f2bf-0000-4000-8000-000000000001";
        let account = std::env::temp_dir().join(format!("tonarius-nc-back-{}", std::process::id()));
        let shows = |another: bool| crate::claude::session::parked_for_test(&account, own, another);
        let placeholder = no_color!("placeholder-conpty");
        // The keys in the other session, those back, and whether none can have
        // gone into the chat's composer.
        for (id, there, back, bare) in [
            ("nc-back-esc", &["\r", "fix the build", "\r"][..], &["\x1b"][..], true),
            ("nc-back-list", &["\r"][..], &["\x1b[D", DOWN, "\r"][..], true),
            ("nc-back-unseen", &["\r"][..], &["ab", "\x1b"][..], false),
            ("nc-back-key", &["\r"][..], &["\x1b", DOWN][..], false),
        ] {
            shows(false);
            let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
            terminal.resumed(own, "/o/proj", account.to_str().unwrap());
            let pty = crate::pty::manager();
            terminal.show_output(placeholder);
            assert!(pty.can_type(id), "{id}");
            shows(true);
            for key in ["\x1b[D"].iter().chain(there) {
                pressed(&terminal, id, key, placeholder);
                assert!(!pty.can_type(id) && !pty.has_draft(id), "{id}: not the chat's");
            }
            for key in back {
                pressed(&terminal, id, key, placeholder);
            }
            shows(false);
            for look in 0..2 {
                assert_eq!((pty.can_type(id), pty.has_draft(id)), (bare, !bare), "{id}, look {look}");
            }
            let typing = std::thread::spawn(move || type_text(pty, id, "a notice", &[], Some(crate::activity::Turn::Busy), 1));
            let first = if bare { "a notice" } else { "\x13" };
            assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some(first), "{id}");
            assert_eq!(typing.join().unwrap(), Ok(Some(Typed::Queued)), "{id}");
            drop(terminal);
            crate::activity::forget(id);
        }
        let _ = std::fs::remove_dir_all(&account);
    }

    /// What a Ctrl+S told is good for one text, what the way back tells for more:
    /// one told before the visit, its text not in yet, does not count after it.
    /// With no visit, Left and Esc over a draft that came back change nothing.
    #[test]
    fn without_color_the_way_back_and_a_proof_by_ctrl_s_go_together() {
        let own = "9c89f2bf-0000-4000-8000-000000000001";
        let account = std::env::temp_dir().join(format!("tonarius-nc-both-{}", std::process::id()));
        let shows = |another: bool| crate::claude::session::parked_for_test(&account, own, another);
        let placeholder = no_color!("placeholder-conpty");
        let send = |id: &'static str| type_text(crate::pty::manager(), id, "a notice", &[], Some(crate::activity::Turn::Busy), 1);

        let id = "nc-both-visit";
        shows(false);
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed(own, "/o/proj", account.to_str().unwrap());
        let pty = crate::pty::manager();
        pressed(&terminal, id, "\x1b", placeholder);
        let stop = crate::agents::test_support::stop_at("before the paste", id);
        let typing = std::thread::spawn(move || send(id));
        assert_eq!(keys_in(&terminal, 10_000).as_deref(), Some("\x13"));
        stop.wait();
        shows(true);
        stop.go();
        assert_eq!(typing.join().unwrap(), Ok(None), "told, and its text not in");
        pressed(&terminal, id, "\x1b[D", placeholder);
        assert!(!pty.can_type(id));
        pressed(&terminal, id, "\x1b", placeholder);
        shows(false);
        for nth in 1..=2 {
            assert_eq!(send(id), Ok(Some(Typed::Queued)), "notice {nth}");
            assert_eq!(all_keys(&terminal, 2), ["a notice", "\r"], "notice {nth}: no Ctrl+S");
            terminal.show_output(placeholder);
        }
        drop(terminal);
        crate::activity::forget(id);

        let id = "nc-both-stalled";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed(own, "/o/proj", account.to_str().unwrap());
        let draft = no_color!("history-conpty");
        pressed(&terminal, id, "\x1b[B", draft);
        assert_eq!(send(id), Ok(Some(Typed::Queued)));
        assert_eq!(all_keys(&terminal, 3), ["\x13", "a notice", "\r"], "it draws nothing");
        for key in ["\x1b[D", "\x1b"] {
            pressed(&terminal, id, key, draft);
            assert!(!pty.can_type(id) && pty.has_draft(id), "the draft is back, and no list came up");
        }
        drop(terminal);
        crate::activity::forget(id);
        let _ = std::fs::remove_dir_all(&account);
    }

    /// `id` asks its person something, in a turn.
    fn question_up(id: &str) {
        let spawned = crate::pty::manager().probe(id).unwrap().spawned_at_ms;
        crate::activity::started_for_test(id, spawned, crate::pty::AtStart::Neither);
        let options = serde_json::json!([{ "label": "One", "description": "" }, { "label": "Two", "description": "" }]);
        let asks =
            serde_json::json!({ "questions": [{ "question": "Which one?", "header": "Pick", "multiSelect": false, "options": options }] });
        let hook = serde_json::json!({ "hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion", "tool_input": asks });
        crate::agents::on_hook(id, &hook.to_string());
        assert!(state_of(id).1.is_some_and(|a| a.blocking));
    }

    #[test]
    fn a_composer_is_told_to_hold_the_text_typed_into_it() {
        let long = "[From session a via Tonarius] one two\nthree";
        assert!(still_holds("[From session a via\nTonarius] one tw\no\nthree", None, long), "wrapped");
        assert!(still_holds("two\nthree", Some("two\nthree"), long), "its end, in a short pane");
        assert!(still_holds("[Pasted text #1 +29 lines]", None, long));
        assert!(still_holds("[Pasted Content 3500 chars]", None, long));
        assert!(!still_holds("[Pasted text #1 +29 lines]", Some("two"), long), "another's");
        for other in ["", "a draft", "see [Pasted text #1 +29 lines]", "[Pasted text #1 +2 lines] and [Pasted text #2 +3 lines]"] {
            assert!(!still_holds(other, Some("two"), long), "{other:?}");
        }
    }

    /// The word of a CLI killed on a permission, and of a prompt answered since,
    /// is none of the one at its composer now.
    #[test]
    fn a_word_from_before_the_composer_is_no_turn() {
        use crate::activity::Turn;
        let id = "wb-claude";
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        let pty = crate::pty::manager();
        let rule = "─".repeat(60);
        let spawned = pty.probe(id).unwrap().spawned_at_ms;
        crate::activity::started_for_test(id, spawned, crate::pty::AtStart::Held);
        terminal.show_output("\x1b[2J\x1b[H  Loading");
        assert_eq!(turn_on(pty, id, Some(Turn::Waiting)), Some(Turn::Waiting), "at work, for all that shows");
        terminal.show_output(&format!("\x1b[2J\x1b[3;1H{rule}\x1b[4;1H❯ \x1b[5;1H{rule}\x1b[?25h\x1b[4;3H"));
        for read_of in [spawned - 1, spawned] {
            crate::activity::started_for_test(id, read_of, crate::pty::AtStart::Held);
            assert_eq!(turn_on(pty, id, Some(Turn::Waiting)), Some(Turn::Idle));
        }
        crate::activity::between_turns_for_test(id);
        assert_eq!(turn_on(pty, id, Some(Turn::Waiting)), Some(Turn::Waiting), "heard from since");
        drop(terminal);
        crate::activity::forget(id);
    }

    /// Codex paints its composer on the way to its review of hooks, and that may
    /// come up at any moment until the CLI is heard from: no text goes into a
    /// composer that does not stand, and no Enter into the review.
    #[test]
    fn a_start_up_prompt_that_comes_up_late_gets_no_enter() {
        const REVIEW: &str =
            "\x1b[2J\x1b[H  Hooks need review\r\n\r\n› 1. Review hooks\r\n  2. Trust all and continue\r\n\r\n  enter confirm · esc skip\x1b[?25l";
        let second = std::time::Duration::from_secs(1);
        for (id, after, outcome) in
            [("sl-flash", None, Ok(None)), ("sl-enter", Some("hello"), Ok(None)), ("sl-retry", Some("\r"), Ok(Some(Typed::Unsure)))]
        {
            let terminal = crate::pty::notice_terminal(id, Provider::Codex, false);
            let pty = crate::pty::manager();
            crate::activity::started_for_test(id, pty.probe(id).unwrap().spawned_at_ms, crate::pty::AtStart::Prompt);
            assert!(!at_start_prompt(pty, id), "{id}: the composer shows");
            let typing = std::thread::spawn(move || type_text(pty, id, "hello", &[], None, 9));
            let mut typed = String::new();
            match after {
                None => std::thread::sleep(std::time::Duration::from_millis(60)),
                Some(key) => {
                    while !typed.ends_with(key) {
                        typed.push_str(&terminal.input.recv_timeout(5 * second).expect(id));
                    }
                }
            }
            terminal.show_output(REVIEW);
            assert_eq!(typing.join().unwrap(), outcome, "{id}");
            let before = typed.len();
            typed.extend(terminal.input.try_iter());
            assert!(!typed[before..].contains('\r'), "{id}: {typed:?}");
            assert_eq!(typed.is_empty(), after.is_none(), "{id}: {typed:?}");
            drop(terminal);
            crate::activity::forget(id);
        }
    }

    #[test]
    fn one_at_a_time_is_typed_into_a_session() {
        let first = TypingInto::claim("ty-chat").expect("nobody is typing into it");
        assert!(TypingInto::under_way("ty-chat"));
        assert!(TypingInto::claim("ty-chat").is_none(), "a notice and a held send would land in each other");
        assert!(TypingInto::claim("ty-other").is_some(), "another session is another matter");
        drop(first);
        assert!(!TypingInto::under_way("ty-chat"));
        assert!(TypingInto::claim("ty-chat").is_some());
    }

    #[test]
    fn a_tool_call_waits_its_turn_at_a_terminal() {
        use std::time::{Duration, Instant};
        let notice = TypingInto::claim("tw-chat").expect("nobody is typing into it");
        // As a send finds it with a notice going in.
        assert!(TypingInto::wait_for("tw-chat", Duration::from_millis(60)).is_none(), "not in time: it is held, not typed over the notice");
        let send = std::thread::spawn(|| {
            let started = Instant::now();
            let got = TypingInto::wait_for("tw-chat", Duration::from_secs(10)).expect("its turn comes");
            (started.elapsed(), got)
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(!send.is_finished(), "still behind the notice");
        assert!(TypingInto::claim("tw-chat").is_none(), "and nothing gets in between");
        drop(notice);
        let (waited, got) = send.join().unwrap();
        assert!(waited >= Duration::from_millis(150), "it went in after the notice, not during it");
        assert!(TypingInto::under_way("tw-chat"), "now it is the one typing");
        assert!(TypingInto::wait_for("tw-other", Duration::from_millis(1)).is_some(), "another terminal is another matter");
        drop(got);
        assert!(!TypingInto::under_way("tw-chat"));
    }

    #[test]
    fn an_interrupt_stops_only_the_callers_own() {
        let (claude, codex, none) = ("C:\\acc\\anthropic\\one", "C:\\acc\\openai\\two", serde_json::json!({}));
        let background = serde_json::json!({ "background": true });
        register("ir-me", Provider::Claude, "C:\\p", claude, None, true, none.clone());
        // A person's chats, one of each provider, and their helpers: one
        // working in the background and stopped on a question of its own.
        register("ir-chat", Provider::Claude, "C:\\p", claude, None, true, none.clone());
        register("ir-codex-chat", Provider::Codex, "C:\\p", codex, None, false, none.clone());
        register("ir-theirs", Provider::Claude, "C:\\p", claude, Some("ir-chat"), false, background.clone());
        crate::background::take_up_for_test("ir-theirs", "C:\\p", 1, &[], None);
        crate::background::set_running_for_test("ir-theirs");
        crate::background::hold_for_test("ir-theirs");
        register("ir-codex-theirs", Provider::Codex, "C:\\p", codex, Some("ir-codex-chat"), false, background.clone());
        for id in ["ir-chat", "ir-codex-chat"] {
            let e = send("ir-me", id, "drop that and do this", true, None, true).err().unwrap_or_else(|| panic!("{id} was interrupted"));
            assert!(e.contains("interrupt only stops sessions you spawned"), "{id}: {e}");
        }
        // Another chat's helper takes no text from it at all (ADR-0028).
        for id in ["ir-theirs", "ir-codex-theirs"] {
            let e = send("ir-me", id, "drop that and do this", true, None, true).err().unwrap_or_else(|| panic!("{id} was interrupted"));
            assert!(e.contains("only the sessions above it"), "{id}: {e}");
        }
        // Its turn goes on, and its question still waits for whoever owns it.
        assert!(crate::background::ask("ir-theirs").is_some(), "its question was dismissed");
        // Its own helper, either provider, is not refused for being someone else's
        // (here they are simply not running).
        register("ir-mine", Provider::Claude, "C:\\p", claude, Some("ir-me"), false, background.clone());
        register("ir-mine-codex", Provider::Codex, "C:\\p", codex, Some("ir-mine"), false, background);
        for id in ["ir-mine", "ir-mine-codex"] {
            let e = send("ir-me", id, "drop that and do this", true, None, true).err().unwrap();
            assert!(e.contains("is not running"), "{id}: {e}");
        }
        crate::background::remove("ir-theirs");
        for id in ["ir-mine-codex", "ir-mine", "ir-theirs", "ir-codex-theirs", "ir-chat", "ir-codex-chat", "ir-me"] {
            forget(id);
        }
    }

    #[test]
    fn text_to_a_session_not_the_callers_says_whose_it_is() {
        let (claude, none) = ("C:\\acc\\anthropic\\one", serde_json::json!({}));
        let background = serde_json::json!({ "background": true });
        register("ff-me", Provider::Claude, "C:\\p", claude, None, true, none.clone());
        register("ff-chat", Provider::Claude, "C:\\p", claude, None, true, none);
        register("ff-theirs", Provider::Claude, "C:\\p", claude, Some("ff-chat"), false, background.clone());
        register("ff-mine", Provider::Claude, "C:\\p", claude, Some("ff-me"), false, background);
        for id in ["ff-theirs", "ff-mine"] {
            crate::background::take_up_for_test(id, "C:\\p", 1, &[], None);
            crate::background::set_running_for_test(id);
        }
        // Another chat's helper takes text only from above it (ADR-0028); the dev
        // caller, standing in for the person, is the one left to write into it.
        assert!(send("ff-me", "ff-theirs", "the build is green", false, None, true).is_err());
        assert!(send(DEV_CALLER, "ff-theirs", "the build is green", false, None, true).unwrap().queued);
        assert!(send("ff-me", "ff-mine", "the build is green", false, None, true).unwrap().queued);
        assert_eq!(crate::background::queued_for_test("ff-theirs"), ["[From session dev via Tonarius] the build is green"]);
        assert_eq!(crate::background::queued_for_test("ff-mine"), ["the build is green"], "its own helper knows its parent");
        // A command goes into one's own helper as written, and into another's not.
        assert!(send("ff-me", "ff-mine", "/permissions", false, None, true).unwrap().queued);
        assert!(send("ff-me", "ff-theirs", "/permissions", false, None, true).is_err());
        for id in ["ff-theirs", "ff-mine"] {
            crate::background::remove(id);
        }
        for id in ["ff-theirs", "ff-mine", "ff-chat", "ff-me"] {
            forget(id);
        }
    }

    /// A parent that writes again while its helper's turn waits on its
    /// background work is owed that turn's answer still, though its debt now
    /// counts from the turn its text starts: when the CLI cuts that work off,
    /// the parent hears of it. A caller who wrote only after the cut does not.
    #[test]
    fn a_message_queued_behind_a_cut_off_turn_still_hears_of_the_cut() {
        use crate::agents::owed::{background_stopped_note, hand_over_said, owe_from};
        let (account, none) = ("C:\\acc\\anthropic\\one", serde_json::json!({}));
        // Its parent, a lead, and the chat above that lead, which writes later.
        let (me, later, id) = ("qc-me", "qc-later", "qc-kid");
        register(later, Provider::Claude, "C:\\p", account, None, true, none);
        register(me, Provider::Claude, "C:\\p", account, Some(later), true, serde_json::json!({ "background": true }));
        register(id, Provider::Claude, "C:\\p", account, Some(me), false, serde_json::json!({ "background": true }));
        crate::background::test_helper(id, account, Some("sid"), true);
        // Its spawn's answer is the end of its first turn, which waits on a subagent.
        owe_from(me, id, 0, 0);
        assert!(send(me, id, "and the docs too", false, None, true).unwrap().queued);
        let baseline = || reg().lock().unwrap().owed.get(&(me.to_string(), id.to_string())).map(|o| o.baseline);
        assert_eq!(baseline(), Some(1), "owed from the turn its text starts");
        crate::background::stderr_for_test(
            id,
            "Background tasks still running 3h after the last turn (1 agent: \"docs\"); stopping them. Set CLAUDE_CODE_PRINT_BG_WAIT_CEILING_MS=0 to wait indefinitely.",
        );
        // That turn ends, the queued text starts the next, and another caller writes.
        crate::background::test_turn_ended(id);
        crate::background::set_running_for_test(id);
        assert!(send(later, id, "how is it going?", false, None, true).unwrap().queued);
        assert!(background_stopped_note(me, id).0.is_some(), "the parent is told");
        assert_eq!(background_stopped_note(later, id).0, None, "it wrote after the cut");
        // The answer to the parent's text, at the next turn's end, carries it.
        crate::background::test_turn_ended(id);
        drop(hand_over_said(me, id, 2, None, background_stopped_note(me, id).1));
        assert_eq!(background_stopped_note(me, id).0, None);
        assert!(!crate::background::background_stopped(id), "everyone it concerned has had it");
        crate::background::remove(id);
        for id in [id, me, later] {
            forget(id);
        }
    }

    /// Text for a Claude Code helper in a tool call waits for that call to
    /// end: the result names the tool, since when it has run, and that an
    /// interrupt asks to stop the turn instead. Not for a call of a
    /// subagent's, nor once the call is answered, nor once the CLI has taken
    /// the text in (here between its placing and the result), nor while the
    /// turn's process is gone or being stopped.
    #[test]
    fn a_send_behind_a_running_tool_says_which_and_since_when() {
        use crate::agents::test_support::stop_at;
        use crate::background::claude_event_for_test as event;
        use serde_json::json;
        let (account, none) = ("C:\\acc\\anthropic\\one", json!({}));
        let (me, id) = ("bt-me", "bt-kid");
        register(me, Provider::Claude, "C:\\p", account, None, true, none);
        register(id, Provider::Claude, "C:\\p", account, Some(me), false, json!({ "background": true }));
        crate::background::test_helper(id, account, Some("sid"), true);
        let lines = crate::background::feeding_for_test(id);
        let sent = |text: &str| send(me, id, text, false, None, true).unwrap();
        let calls = |parent: serde_json::Value, ids: &[(&str, &str)]| {
            let content: Vec<_> = ids.iter().map(|(call, name)| json!({ "type": "tool_use", "id": call, "name": name })).collect();
            json!({ "type": "assistant", "parent_tool_use_id": parent, "message": { "model": "claude-haiku", "content": content } })
        };
        let results = |ids: &[&str]| {
            let content: Vec<_> = ids.iter().map(|call| json!({ "type": "tool_result", "tool_use_id": call, "content": "ok" })).collect();
            json!({ "type": "user", "parent_tool_use_id": null, "message": { "role": "user", "content": content } })
        };

        // No tool under way: joined, and nothing to say of a wait.
        let first = sent("first");
        assert!(first.joined && first.behind_tool.is_none());
        assert!(!serde_json::to_string(&first).unwrap().contains("behindTool"));

        // A long Bash call and, later, a subagent beside it: the one running longest.
        event(id, &calls(json!(null), &[("toolu_bash", "Bash")]));
        crate::background::tools_older_for_test(id, 340_000);
        event(id, &calls(json!(null), &[("toolu_agent", "Agent")]));
        event(id, &calls(json!("toolu_agent"), &[("toolu_inner", "Read")]));
        let behind = sent("second").behind_tool.expect("it waits behind the Bash call");
        assert_eq!((behind.tool.as_str(), behind.since_sec), ("Bash", 340));
        let shown = serde_json::to_value(sent("third")).unwrap();
        assert_eq!((shown["behindTool"]["tool"].as_str(), shown["behindTool"]["sinceSec"].as_u64()), (Some("Bash"), Some(340)));
        let hint = shown["behindTool"]["hint"].as_str().unwrap();
        assert!(hint.contains("interrupt: true asks to stop") && !hint.contains("now"), "{hint}");

        // Bash answered: the subagent is what it waits for now.
        event(id, &results(&["toolu_bash"]));
        assert_eq!(sent("fourth").behind_tool.map(|b| b.tool).as_deref(), Some("Agent"));
        // A subagent's own result ends nothing of its parent's.
        let inner = json!([{ "type": "tool_result", "tool_use_id": "toolu_agent" }]);
        event(id, &json!({ "type": "user", "parent_tool_use_id": "toolu_agent", "message": { "content": inner } }));
        assert!(sent("fifth").behind_tool.is_some());
        event(id, &results(&["toolu_agent"]));
        assert!(sent("sixth").behind_tool.is_none(), "between tool calls it takes text at once");

        // Placed behind Bash; before the result is made, Bash ends, the CLI
        // takes the text in and starts a Read: the Read is not its blocker.
        event(id, &calls(json!(null), &[("toolu_bash2", "Bash")]));
        let stop = stop_at("send placed", me);
        let sending = std::thread::spawn(move || send(me, id, "seventh", false, None, true));
        stop.wait();
        let line: serde_json::Value = serde_json::from_str(&lines.try_iter().last().expect("its line, on stdin")).unwrap();
        event(id, &results(&["toolu_bash2"]));
        event(id, &json!({ "type": "user", "isReplay": true, "uuid": line["uuid"] }));
        event(id, &calls(json!(null), &[("toolu_read", "Read")]));
        stop.go();
        let seventh = sending.join().unwrap().unwrap();
        assert!(seventh.joined && seventh.behind_tool.is_none(), "taken in already");
        assert_eq!(sent("eighth").behind_tool.map(|b| b.tool).as_deref(), Some("Read"), "text that came after it waits on it");

        // Its process gone with the call open, its pipes still draining; then
        // a turn Tonarius is stopping.
        crate::background::run_exited_for_test(id);
        assert!(sent("ninth").behind_tool.is_none(), "it runs nothing any more");
        let _restarted = crate::background::feeding_for_test(id);
        event(id, &calls(json!(null), &[("toolu_bash3", "Bash")]));
        assert!(sent("tenth").behind_tool.is_some());
        crate::background::tonarius_stopped_for_test(id);
        assert!(sent("eleventh").behind_tool.is_none(), "it is being stopped");

        // A turn's result leaves no call under way.
        let _last = crate::background::feeding_for_test(id);
        event(id, &calls(json!(null), &[("toolu_late", "Bash")]));
        event(id, &json!({ "type": "result", "subtype": "success", "duration_ms": 10 }));
        assert!(sent("twelfth").behind_tool.is_none());
        crate::background::remove(id);
        for id in [id, me] {
            forget(id);
        }
    }

    #[test]
    fn a_long_message_points_at_its_file_in_the_senders_name() {
        let (account, none) = ("C:\\acc\\anthropic\\one", serde_json::json!({}));
        register("sp-me", Provider::Claude, "C:\\p", account, None, true, none.clone());
        register("sp-kid", Provider::Claude, "C:\\p", account, Some("sp-me"), false, none.clone());
        register("sp-chat", Provider::Claude, "C:\\p", account, None, false, none);
        let long = "word ".repeat(LONG_TEXT / 4);
        let file_of = |line: &str| {
            let after = line.split("put it in a file: ").nth(1).unwrap();
            after.split(". Read the whole file").next().unwrap().to_string()
        };
        // To a session not the caller's: the pointer opens as the message would.
        let theirs = spill_sent("sp-me", "sp-chat", &as_sent("sp-me", "sp-chat", &long));
        assert!(theirs.starts_with("[From session sp-me via Tonarius] This message is"), "{theirs}");
        let file = file_of(&theirs);
        assert!(std::fs::read_to_string(&file).unwrap().starts_with("[From session sp-me via Tonarius] word"));
        assert_eq!(std::path::Path::new(&file).parent(), Some(notes_of("sp-chat").as_path()), "for who it is sent to alone");
        // Who reads what the chat was told gets the words, and no other file's.
        assert_eq!(spilled("sp-chat", &theirs), std::fs::read_to_string(&file).ok());
        assert_eq!(spilled("sp-kid", &theirs), None, "a file that is another session's");
        let answer = super::super::said::note_file(Reader("sp-chat"), "sp-kid", "an answer to it").unwrap();
        for path in [&answer, &notes_of("sp-chat").join("..").join("sp-chat").join(answer.file_name().unwrap())] {
            assert_eq!(spilled("sp-chat", &theirs.replace(&file, &path.to_string_lossy())), None, "no message: {}", path.display());
        }
        std::fs::remove_file(answer).unwrap();
        let _ = std::fs::remove_file(&file);
        assert_eq!(spilled("sp-chat", &theirs), None);
        // To its own helper; a short one as it is.
        let mine = spill_sent("sp-me", "sp-kid", &as_sent("sp-me", "sp-kid", &long));
        assert!(mine.starts_with("This message is"), "{mine}");
        assert_eq!(std::path::Path::new(&file_of(&mine)).parent(), Some(notes_of("sp-kid").as_path()));
        let _ = std::fs::remove_file(file_of(&mine));
        assert_eq!(spill_sent("sp-me", "sp-chat", "[From session sp-me via Tonarius] hi"), "[From session sp-me via Tonarius] hi");
        for id in ["sp-kid", "sp-chat", "sp-me"] {
            forget(id);
        }
    }

    #[test]
    fn a_command_is_checked_again_when_held_text_is_typed() {
        let none = serde_json::json!({ "permissionMode": "default" });
        let bypass = serde_json::json!({ "permissionMode": "bypassPermissions" });
        register("cr-asks", Provider::Claude, "C:\\p", "C:\\acc\\one", None, true, none.clone());
        register("cr-full", Provider::Claude, "C:\\p", "C:\\acc\\one", None, true, bypass);
        register("cr-chat", Provider::Codex, "C:\\p", "C:\\acc\\one", None, false, none.clone());
        register("cr-kid", Provider::Codex, "C:\\p", "C:\\acc\\one", Some("cr-full"), false, none);
        // `put_in` types what `send` took and what was held: refused there
        // before anything reaches the terminal.
        let e = put_in("cr-asks", "cr-chat", "/permissions :workspace", None, 0, None, true).err().unwrap();
        assert!(e.contains("not a prompt"), "{e}");
        assert!(put_in("cr-full", "cr-chat", " !whoami", None, 0, None, true).err().unwrap().contains("not a prompt"), "not its helper");
        assert_eq!(command_reach_now("cr-full", "cr-kid", "/permissions :workspace"), Ok(()));
        assert_eq!(command_reach_now("cr-asks", "cr-chat", "permissions, please"), Ok(()));
        for id in ["cr-kid", "cr-chat", "cr-asks", "cr-full"] {
            forget(id);
        }
    }

    #[test]
    fn a_readers_folder_is_private_from_the_moment_it_is_made() {
        let data = crate::secret::open_dir_for_test("agents");
        let notes = data.join("agents");
        let dir = make_notes_of(&notes, Reader("s-1")).unwrap();
        assert_eq!(dir, notes.join("s-1"));
        assert!(crate::secret::is_private_for_test(&notes) && crate::secret::is_private_for_test(&dir));
        // In one that others can open, its own is private all the same.
        let old = data.join("old");
        std::fs::create_dir(&old).unwrap();
        assert!(!crate::secret::is_private_for_test(&old));
        assert!(crate::secret::is_private_for_test(&make_notes_of(&old, Reader("s-1")).unwrap()));
        std::fs::remove_dir_all(data).unwrap();
    }
}

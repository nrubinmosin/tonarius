//! What the person answers a report with, outside its terminal, put into that
//! chat as their own message: the one way in for it, whatever it was written in.
//! The window alone asks (corecmd.rs), and the text goes in unsigned: no
//! session's words, no answer owed, none of a session's rights.
//!
//! It is typed as any text of Tonarius's is (delivery.rs), and waits where that
//! would: never into a turn, a dialog, another session's view or a Codex draft.
//! It goes to the conversation the report is from (question.rs `where_is`), and
//! it is typed once: that it is going in is on disk before the first key, and a
//! core gone in between leaves it `Unsure`, which nothing types again. Nor is it
//! said to be over while the disk still has it waiting, for the next core to type.

use crate::agents::ask::ask_of;
use crate::agents::delivery::{
    at_start_prompt, spill_or_none, spilled, still_starting, turn_on, type_text, would_take, Reader, Typed, TypingInto, SEND_TYPING_MS,
};
use crate::agents::held::{words, NEEDLE};
use crate::agents::notifier::{going_into, NOTIFY_EVERY};
use crate::agents::persist::{chats_frozen, chats_saved, chats_unread, SESSION_RETURN_MS};
use crate::agents::question::{where_is, Where};
use crate::agents::read::{transcript_path, Message};
use crate::agents::registry::{is_persons_chat, label, provider_of, reg, Registry};
use crate::agents::said::stretch;
use crate::agents::stretch::Most;
use crate::provider::Provider;
use crate::throttle::now_ms;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use tonarius_window::submission::{inert, valid_conversation, Ask, Refusal, State, Waits, TEXT_MAX};

/// How many may wait for one chat.
const WAITING_MOST: usize = 4;
/// How many that are over are remembered for each chat, the newest: a window
/// that lost the answer to its send asks again.
const OVER_KEPT: usize = 16;

/// One message of the person's. No `Debug`: it would put their words in a log.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Submission {
    pub(super) chat: String,
    /// The window's name for this press of Send.
    id: String,
    /// The conversation the report is from (`ReportQuestionSource`).
    conversation: String,
    /// Empty once it is not to be typed any more.
    text: String,
    /// Of the text: the same id with other words is another message.
    digest: String,
    stage: Stage,
    /// What it waits for, as last looked.
    #[serde(skip)]
    why: Waits,
    /// Since when its chat was seen not to run.
    #[serde(skip)]
    absent: Option<u64>,
    /// The line that points at a long text's file, once that is written.
    #[serde(skip)]
    line: Option<String>,
    /// Over, with nothing typed, and not on disk yet: it still counts as waiting.
    #[serde(skip)]
    unsaved: bool,
    /// Taken back while it was going in: it goes no more if that typed nothing.
    #[serde(skip)]
    wanted_back: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Stage {
    Waiting,
    /// On disk before it is typed.
    GoingIn(Entry),
    Standing(Entry),
    Unsure(Entry),
    Sent,
    TakenBack,
    Refused(Refusal),
}

/// How to tell later whether it arrived.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    /// The start of what was typed, words only, and whether that is all of it.
    needle: String,
    whole: bool,
    /// Where the chat's transcript ended before it went in.
    transcript: Option<PathBuf>,
    cursor: u64,
}

impl Entry {
    fn of(typed: &str, transcript: Option<PathBuf>) -> Self {
        let words = words(typed);
        let needle: String = words.chars().take(NEEDLE).collect();
        let cursor = transcript.as_ref().and_then(|path| std::fs::metadata(path).ok()).map_or(0, |m| m.len());
        Self { whole: needle.len() == words.len(), needle, transcript, cursor }
    }

    fn is(&self, said: &Message) -> bool {
        let said_words = words(&said.text);
        said.role == "user" && if self.whole { said_words == self.needle } else { said_words.starts_with(&self.needle) }
    }

    /// Whether the chat's conversation has it by now. Only in the transcript it
    /// was to go into: in another the place is none.
    fn arrived(&self, pty: &crate::pty::PtyManager, chat: &str) -> bool {
        let (Some(path), Some(provider)) = (transcript_path(pty, chat), provider_of(chat)) else { return false };
        self.transcript.as_ref() == Some(&path) && self.is_in(&path, provider)
    }

    fn is_in(&self, path: &std::path::Path, provider: Provider) -> bool {
        // The readers start over in a file shorter than the cursor.
        if !std::fs::metadata(path).is_ok_and(|m| m.len() >= self.cursor) {
            return false;
        }
        let mut at = self.cursor;
        loop {
            let read = stretch(path, provider, at, Most::bytes(1024 * 1024));
            if read.messages.iter().any(|said| self.is(said)) {
                return true;
            }
            if !read.more || read.cursor <= at {
                return false;
            }
            at = read.cursor;
        }
    }
}

impl Submission {
    pub(super) fn waits(&self) -> bool {
        matches!(self.stage, Stage::Waiting)
    }

    fn state(&self) -> State {
        match &self.stage {
            _ if self.unsaved => State::Waiting { why: self.why },
            Stage::Waiting => State::Waiting { why: self.why },
            Stage::GoingIn(_) => State::GoingIn,
            Stage::Standing(_) => State::Standing,
            Stage::Unsure(_) => State::Unsure,
            Stage::Sent => State::Sent,
            Stage::TakenBack => State::TakenBack,
            Stage::Refused(why) => State::Refused { why: *why },
        }
    }

    /// How much a record knows of what became of it. One over as it lay unread
    /// says no more than one that waits: nobody has been told so yet.
    fn known(&self) -> u8 {
        match &self.stage {
            Stage::Waiting => 0,
            Stage::Refused(Refusal::Late) if self.unsaved => 0,
            Stage::GoingIn(_) | Stage::Standing(_) | Stage::Unsure(_) => 1,
            Stage::Sent | Stage::TakenBack | Stage::Refused(_) => 2,
        }
    }

    /// It is not to be typed from here on.
    fn over(&mut self, stage: Stage) {
        self.stage = stage;
        self.text.clear();
        self.line = None;
    }

    /// Where it waits, it is not to be typed any more. That is still to be
    /// written (`settle`).
    fn end(&mut self, stage: Stage) {
        if self.waits() {
            self.over(stage);
            self.unsaved = true;
        }
    }

    /// Found in a file the core could not read for a while: of any age by now.
    pub(super) fn too_late(&mut self) {
        self.end(Stage::Refused(Refusal::Late));
    }

    /// What is left of a submission this core never had, for one that may still
    /// be on its way here or in a file not read yet.
    fn retired(chat: &str, id: &str) -> Self {
        Self {
            chat: chat.into(),
            id: id.into(),
            conversation: String::new(),
            text: String::new(),
            digest: String::new(),
            stage: Stage::TakenBack,
            why: Waits::Turn,
            absent: None,
            line: None,
            unsaved: true,
            wanted_back: false,
        }
    }
}

/// The submissions a core before this one left. One still waiting was never
/// typed, and goes in once its chat is back. One that was going in may have
/// arrived, and is not typed again. Two files may each have the same one
/// (`join_loaded`): the record that is further on holds, whichever is read first,
/// or one that is over would be typed in.
pub(super) fn take_up(saved: Vec<Submission>) {
    let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
    for mut s in saved {
        if r.gone.contains_key(&s.chat) {
            continue;
        }
        if let Stage::GoingIn(entry) = &s.stage {
            s.over(Stage::Unsure(entry.clone()));
        }
        match r.submissions.iter_mut().find(|known| known.id == s.id) {
            Some(known) if s.known() > known.known() => *known = s,
            Some(_) => {}
            None => r.submissions.push(s),
        }
    }
}

fn found<'a>(r: &'a mut Registry, chat: &str, id: &str) -> Option<&'a mut Submission> {
    r.submissions.iter_mut().find(|s| s.id == id && s.chat == chat)
}

/// `then` on the submission, if it is there.
fn with<T>(chat: &str, id: &str, then: impl FnOnce(&mut Submission) -> T) -> Option<T> {
    found(&mut reg().lock().unwrap_or_else(|e| e.into_inner()), chat, id).map(then)
}

fn state_of(chat: &str, id: &str) -> State {
    with(chat, id, |s| s.state()).unwrap_or(State::Unknown)
}

/// One of the window's words about a submission (`corecmd.rs` holds it to the
/// window).
pub(crate) fn submission(ask: Ask) -> Result<State, String> {
    let (Ask::Send { chat, submission, .. } | Ask::Look { chat, submission } | Ask::TakeBack { chat, submission }) = &ask;
    let hex = |text: &str, len: usize| text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if chat.is_empty() || chat.len() > 200 || !hex(submission, 32) {
        return Err("bad arguments: no chat or submission by that name".into());
    }
    let pty = crate::pty::manager();
    Ok(match ask {
        Ask::Send { chat, submission, conversation, text } => {
            if !valid_conversation(&conversation) {
                return Err("bad arguments: no conversation by that name".into());
            }
            accept(pty, chat, submission, conversation, text)
        }
        Ask::Look { chat, submission } => look(pty, &chat, &submission),
        Ask::TakeBack { chat, submission } => take_back(pty, &chat, &submission),
    })
}

fn accept(pty: &crate::pty::PtyManager, chat: String, id: String, conversation: String, text: String) -> State {
    let digest = format!("{:x}", Sha256::digest(&text));
    let again = |r: &mut Registry| {
        let s = r.submissions.iter().find(|s| s.id == id)?;
        let same = (&s.chat, &s.conversation, &s.digest) == (&chat, &conversation, &digest);
        // One retired before it came has no words to compare.
        Some(if same || s.digest.is_empty() { s.state() } else { State::Refused { why: Refusal::Changed } })
    };
    if let Some(state) = again(&mut reg().lock().unwrap_or_else(|e| e.into_inner())) {
        return state;
    }
    let refused = |why| State::Refused { why };
    if text.len() > TEXT_MAX || !inert(&text) {
        return refused(Refusal::NotPlain);
    }
    if !pty.alive(&chat) || !is_persons_chat(&chat) {
        return refused(Refusal::NotRunning);
    }
    if where_is(pty, &chat, &conversation) == Where::Elsewhere {
        return refused(Refusal::OtherConversation);
    }
    {
        let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
        // Asked twice at once, or deleted since the look above.
        if let Some(state) = again(&mut r) {
            return state;
        }
        if !r.known.get(&chat).is_some_and(|k| k.is_persons_chat()) {
            return refused(Refusal::NotRunning);
        }
        if r.submissions.iter().filter(|s| s.chat == chat && s.waits()).count() >= WAITING_MOST {
            return refused(Refusal::Full);
        }
        r.submissions.push(Submission {
            chat: chat.clone(),
            id: id.clone(),
            conversation,
            text,
            digest,
            stage: Stage::Waiting,
            why: Waits::Turn,
            absent: None,
            line: None,
            unsaved: false,
            wanted_back: false,
        });
        forget_old(&mut r, &chat);
    }
    // "Waiting" is a promise past the life of this core.
    if !chats_saved() {
        let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
        let unsent = r.submissions.iter().position(|s| s.id == id && s.waits());
        if let Some(at) = unsent {
            r.submissions.remove(at);
            return refused(Refusal::Unsaved);
        }
    }
    crate::log::info("agents", &format!("an answer of the person's to {} is taken on", label(&chat)));
    wake();
    state_of(&chat, &id)
}

fn forget_old(r: &mut Registry, chat: &str) {
    let is_over = |s: &Submission| s.chat == chat && !s.waits() && !s.unsaved && !matches!(s.stage, Stage::GoingIn(_));
    let mut over = r.submissions.iter().filter(|s| is_over(s)).count().saturating_sub(OVER_KEPT);
    r.submissions.retain(|s| {
        let drop = over > 0 && is_over(s);
        over -= usize::from(drop);
        !drop
    });
}

/// Where it stands. What could not be told is looked for in the conversation.
fn look(pty: &crate::pty::PtyManager, chat: &str, id: &str) -> State {
    let open = with(chat, id, |s| match &s.stage {
        Stage::Standing(entry) | Stage::Unsure(entry) => Some(entry.clone()),
        _ => None,
    });
    if open.flatten().is_some_and(|entry| entry.arrived(pty, chat)) {
        with(chat, id, |s| s.over(Stage::Sent));
        chats_saved();
    }
    state_of(chat, id)
}

/// From here on `id` is never typed, whatever comes of it later: what waits is
/// taken back, what is going in is as soon as that typed nothing, and one not
/// known here is remembered as taken back.
fn take_back(pty: &crate::pty::PtyManager, chat: &str, id: &str) -> State {
    {
        let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = found(&mut r, chat, id) {
            s.end(Stage::TakenBack);
            s.wanted_back |= matches!(s.stage, Stage::GoingIn(_));
        } else if r.gone.contains_key(chat) || !(r.known.contains_key(chat) || chats_unread()) {
            // Nothing goes into a chat that is not there, and nothing is kept of it.
            return State::TakenBack;
        } else if r.submissions.iter().all(|s| s.id != id) {
            r.submissions.push(Submission::retired(chat, id));
            forget_old(&mut r, chat);
        }
    }
    settle(chat, id);
    look(pty, chat, id)
}

/// Writes that a submission is over, where that is not on disk yet. Until it is,
/// the next core would find it waiting and type it in: so it is said to wait, and
/// each beat of `deliver` tries again.
fn settle(chat: &str, id: &str) {
    if with(chat, id, |s| s.unsaved) != Some(true) {
        return;
    }
    #[cfg(test)]
    super::test_support::reached("submission over", chat);
    let (saved, frozen) = (chats_saved(), chats_frozen());
    with(chat, id, |s| {
        s.unsaved = !saved;
        s.why = if frozen { Waits::Stopping } else { Waits::Unsaved };
    });
    if saved {
        crate::log::info("agents", &format!("an answer of the person's to {} does not go in: {:?}", label(chat), state_of(chat, id)));
    }
}

static WAKE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

fn wake() {
    *WAKE.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
    WAKE.1.notify_all();
}

/// Types in what waits, on a thread of its own: typing one waits for its turn
/// to begin, which is to keep neither the notices nor the sends back.
pub(super) fn sender() {
    loop {
        {
            let woken = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
            let wait = WAKE.1.wait_timeout_while(woken, NOTIFY_EVERY, |woken| !*woken);
            *wait.unwrap_or_else(|e| e.into_inner()).0 = false;
        }
        deliver(crate::pty::manager());
    }
}

/// What keeps a message out of its chat.
#[derive(Clone, Copy)]
enum Stop {
    Wait(Waits),
    Never(Refusal),
}

/// The first waiting of each chat, so they go in in the order they came.
pub(super) fn deliver(pty: &crate::pty::PtyManager) {
    let (mut firsts, mut unsaved) = (Vec::<Submission>::new(), Vec::new());
    for s in &reg().lock().unwrap_or_else(|e| e.into_inner()).submissions {
        #[cfg(test)]
        if !crate::agents::sweep_includes(&s.chat) {
            continue;
        }
        if s.unsaved {
            unsaved.push((s.chat.clone(), s.id.clone()));
        } else if s.waits() && !firsts.iter().any(|first| first.chat == s.chat) {
            firsts.push(s.clone());
        }
    }
    unsaved.iter().for_each(|(chat, id)| settle(chat, id));
    for s in firsts {
        match put_in(pty, &s) {
            Ok(()) => {}
            Err(Stop::Wait(why)) => {
                with(&s.chat, &s.id, |s| s.waits().then(|| s.why = why));
            }
            Err(Stop::Never(why)) => {
                with(&s.chat, &s.id, |s| s.end(Stage::Refused(why)));
                settle(&s.chat, &s.id);
            }
        }
    }
}

/// Whether text may go into the chat now.
fn way(pty: &crate::pty::PtyManager, s: &Submission) -> Result<(), Stop> {
    use crate::activity::Turn;
    let (chat, wait) = (s.chat.as_str(), |why| Err(Stop::Wait(why)));
    if crate::settings::unread().is_some() || chats_frozen() || !crate::starts::open(chat) {
        return wait(Waits::Stopping);
    }
    if !pty.alive(chat) {
        // Started again, or about to be by the window after a core's restart.
        let since = with(chat, &s.id, |s| *s.absent.get_or_insert_with(now_ms)).unwrap_or_default();
        let gone = now_ms().saturating_sub(since) >= SESSION_RETURN_MS;
        return if gone { Err(Stop::Never(Refusal::NotRunning)) } else { wait(Waits::Away) };
    }
    with(chat, &s.id, |s| s.absent = None);
    if !is_persons_chat(chat) {
        return Err(Stop::Never(Refusal::NotRunning));
    }
    if still_starting(pty, chat) {
        return wait(Waits::Starting);
    }
    if at_start_prompt(pty, chat) || ask_of(chat).is_some_and(|ask| ask.blocking) {
        return wait(Waits::Dialog);
    }
    match turn_on(pty, chat, crate::activity::turn_state(chat).map(|t| t.turn)) {
        Some(Turn::Idle) => {}
        Some(Turn::Busy) => return wait(Waits::Working),
        Some(Turn::Waiting) => return wait(Waits::Dialog),
        None => return wait(Waits::Starting),
    }
    if pty.shows_another(chat) {
        return wait(Waits::OutOfView);
    }
    if pty.typed_ago_ms(chat).is_some_and(|ms| ms < SEND_TYPING_MS) {
        return wait(Waits::Typing);
    }
    // A Codex draft, or a menu of Claude Code's over its prompt: looked at here,
    // as what is about to be typed is written down first.
    if !would_take(pty, chat) {
        return wait(in_the_way(pty, chat));
    }
    match where_is(pty, chat, &s.conversation) {
        Where::There => Ok(()),
        Where::Elsewhere => Err(Stop::Never(Refusal::OtherConversation)),
        Where::CannotTell => wait(Waits::Conversation),
    }
}

/// What kept text out of a composer that took none.
fn in_the_way(pty: &crate::pty::PtyManager, chat: &str) -> Waits {
    if pty.has_draft(chat) {
        Waits::Draft
    } else if pty.can_type(chat) {
        // Other text of Tonarius's went instead, its Enter missed before.
        Waits::Turn
    } else {
        Waits::OutOfView
    }
}

fn put_in(pty: &crate::pty::PtyManager, s: &Submission) -> Result<(), Stop> {
    way(pty, s)?;
    let chat = s.chat.as_str();
    let busy = Stop::Wait(Waits::Turn);
    let _typing = TypingInto::claim(chat).ok_or(busy)?;
    // Under the notifier's exclusion for the chat, as any text (held.rs).
    let _going = going_into(chat).ok_or(busy)?;
    // What went in until now may have begun a turn.
    way(pty, s)?;
    let line = match s.line.clone().filter(|line| spilled(chat, line).is_some()) {
        Some(line) => line,
        None => spill_or_none(Reader(chat), &s.text).ok_or(Stop::Never(Refusal::NoFile))?,
    };
    let entry = Entry::of(&line, transcript_path(pty, chat));
    // Taken back until here, it does not go.
    let marked = with(chat, &s.id, |s| {
        s.line = (line != s.text).then(|| line.clone());
        s.waits().then(|| s.stage = Stage::GoingIn(entry.clone()))
    });
    if marked.flatten().is_none() {
        return Ok(());
    }
    // Nothing was typed: it waits on, or is taken back if that was asked for
    // meanwhile, and the disk is to have it so.
    let back = |stop| {
        with(chat, &s.id, |s| {
            s.stage = Stage::Waiting;
            if std::mem::take(&mut s.wanted_back) {
                s.end(Stage::TakenBack);
            }
        });
        settle(chat, &s.id);
        Err(stop)
    };
    if !chats_saved() {
        return back(Stop::Wait(if chats_frozen() { Waits::Stopping } else { Waits::Unsaved }));
    }
    #[cfg(test)]
    super::test_support::reached("submission marked", chat);
    // Writing may have taken its time, and the person went on meanwhile.
    if let Err(stop) = way(pty, s) {
        let held = back(stop);
        chats_saved();
        return held;
    }
    let before = crate::activity::turn_state(chat);
    let pasted = pty.pasted(chat);
    let typed = type_text(pty, chat, &line, &[], before.map(|t| t.turn), before.map_or(0, |t| t.turns_ended));
    let stage = match typed {
        Ok(Some(Typed::Started | Typed::Queued)) => Stage::Sent,
        Ok(Some(Typed::Unsent)) => Stage::Standing(entry),
        // An empty composer is no word that the CLI has it: one that has read
        // nothing yet shows that too. The conversation says so (`look`).
        Ok(Some(Typed::Taken | Typed::Unsure)) => Stage::Unsure(entry),
        Ok(None) | Err(_) if pasted.is_some() && pty.pasted(chat) == pasted => {
            let why = match &typed {
                Err(e) if crate::starts::refused(e) => Waits::Stopping,
                Err(_) => Waits::Turn,
                Ok(_) => in_the_way(pty, chat),
            };
            let held = back(Stop::Wait(why));
            chats_saved();
            return held;
        }
        // Some of it is there, and no Enter was pressed on it.
        Ok(None) | Err(_) => Stage::Unsure(entry),
    };
    with(chat, &s.id, |s| s.over(stage));
    chats_saved();
    crate::log::info("agents", &format!("an answer of the person's typed into {}: {:?}", label(chat), look(pty, chat, &s.id)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::HookEvent;
    use crate::agents::delivery::{with_no_notes, with_notes_at};
    use crate::agents::persist::{chats_now, read_chats, stops_for_test, take_up_chats, SavedChats};
    use crate::agents::registry::register;
    use crate::agents::teardown::forget;
    use crate::agents::test_support::{saves, stop_at, sweep_only};
    use serde_json::json;
    use std::path::Path;

    const OWN: &str = "5b0c4c1e-0000-4000-8000-000000000001";
    const NEW: &str = "5b0c4c1e-0000-4000-8000-000000000002";
    const TEXT: &str = "1. Ship it.";

    /// A chat of the person's whose last report asks something, its CLI at an
    /// empty prompt.
    struct Chat {
        id: &'static str,
        provider: Provider,
        root: PathBuf,
        path: PathBuf,
        terminal: crate::pty::NoticeTerminal<'static>,
        conversation: String,
    }

    impl Chat {
        fn new(id: &'static str, provider: Provider) -> Self {
            let root = std::env::temp_dir().join(format!("tonarius-submit-{id}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("sessions")).unwrap();
            register(id, provider, "/o/proj", root.to_str().unwrap(), None, false, json!({}));
            let terminal = crate::pty::notice_terminal(id, provider, false);
            let path = match provider {
                Provider::Claude => {
                    terminal.resumed(OWN, "/o/proj", root.to_str().unwrap());
                    terminal.runs_as(4_000_000);
                    Self::claude_on(&root, OWN);
                    let path = crate::claude::session::named_transcript(Some(4_000_000), Some(OWN), root.to_str().unwrap()).unwrap();
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    path
                }
                Provider::Codex => {
                    terminal.resumed(OWN, "E:\\p", root.to_str().unwrap());
                    terminal.reads(&format!("\x1b]0;codex {OWN}\x07"));
                    crate::codex::session::cli_rollout_for_test(&root, now_ms() - 60_000, OWN)
                }
            };
            let mut chat = Self { id, provider, root, path, terminal, conversation: String::new() };
            chat.says("user", "Go on.");
            chat.says("assistant", "Which one?\n\n`STATUS: WORKING · QUESTIONS: 1`");
            assert!(crate::agents::question_of(id).is_some(), "{provider:?}: it asks");
            chat.conversation = crate::agents::question::reported_in(id).unwrap();
            saves(true);
            chat
        }

        fn claude_on(root: &Path, session: &str) {
            let entry = json!({ "pid": 4_000_000, "cwd": "/o/proj", "startedAt": 2000, "entrypoint": "cli", "kind": "interactive",
                "status": "idle", "sessionId": session });
            std::fs::write(root.join("sessions/4000000.json"), entry.to_string()).unwrap();
        }

        fn says(&self, role: &str, text: &str) {
            use std::io::Write;
            let line = match (self.provider, role) {
                (Provider::Claude, "user") => json!({ "type": "user", "message": { "role": "user", "content": text } }),
                (Provider::Claude, _) => json!({ "type": "assistant", "message":
                    { "role": "assistant", "stop_reason": "end_turn", "content": [{ "type": "text", "text": text }] } }),
                (Provider::Codex, "user") => json!({ "type": "response_item", "payload":
                    { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": text }] } }),
                (Provider::Codex, _) => json!({ "type": "response_item", "payload":
                    { "type": "message", "role": "assistant", "phase": "final_answer", "content": [{ "type": "output_text", "text": text }] } }),
            };
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&self.path).unwrap();
            writeln!(file, "{line}").unwrap();
        }

        /// The person goes to a conversation of its own in the same terminal:
        /// `/clear` in Claude Code, `/new` in Codex. Nothing is said there yet.
        fn starts_anew(&self) {
            match self.provider {
                Provider::Claude => Self::claude_on(&self.root, NEW),
                Provider::Codex => drop(self.terminal.reads(&format!("\x1b]0;codex {NEW}\x07"))),
            }
        }

        fn sends(&self, submission: &str, text: &str) -> State {
            submission_of(Ask::Send {
                chat: self.id.into(),
                submission: submission.into(),
                conversation: self.conversation.clone(),
                text: text.into(),
            })
        }

        fn looks(&self, submission: &str) -> State {
            submission_of(Ask::Look { chat: self.id.into(), submission: submission.into() })
        }

        fn takes_back(&self, submission: &str) -> State {
            submission_of(Ask::TakeBack { chat: self.id.into(), submission: submission.into() })
        }

        fn typed(&self) -> String {
            self.terminal.input.try_iter().collect()
        }

        /// As a core goes and the next one reads what it left.
        fn another_core(&self) {
            let saved = SavedChats { submissions: chats_now().submissions, ..SavedChats::default() };
            let saved = serde_json::to_vec(&saved).unwrap();
            reg().lock().unwrap().submissions.retain(|s| s.chat != self.id);
            let mut saved = read_chats(&saved);
            saved.submissions.retain(|s| s.chat == self.id);
            take_up_chats(saved);
        }
    }

    impl Drop for Chat {
        fn drop(&mut self) {
            crate::activity::forget(self.id);
            forget(self.id);
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn submission_of(ask: Ask) -> State {
        submission(ask).unwrap()
    }

    fn id(n: u8) -> String {
        format!("{n:032x}")
    }

    fn waits(why: Waits) -> State {
        State::Waiting { why }
    }

    fn refused(why: Refusal) -> State {
        State::Refused { why }
    }

    /// As the person's own words: no session named in them, no answer owed, and
    /// the question mark goes out with them.
    #[test]
    fn an_answer_goes_in_once_as_the_persons_own_message() {
        let _alone = stops_for_test();
        for (name, provider) in [("su-claude", Provider::Claude), ("su-codex", Provider::Codex)] {
            let _sweep = sweep_only(&[name]);
            let chat = Chat::new(name, provider);
            assert_eq!(chat.sends(&id(1), TEXT), waits(Waits::Turn));
            assert_eq!(crate::agents::held_count(name), 1, "the row says so");
            deliver(crate::pty::manager());
            assert_eq!(chat.looks(&id(1)), State::Sent, "{provider:?}");
            let typed = chat.typed();
            assert!(typed.contains(TEXT) && typed.ends_with('\r') && typed.matches('\r').count() == 1, "{typed:?}");
            assert!(!typed.contains("[From session") && !typed.contains("Tonarius"), "{typed:?}");
            assert!(!reg().lock().unwrap().owed.keys().any(|(who, of)| who == name || of == name));
            chat.says("user", TEXT);
            assert_eq!(crate::agents::question_of(name), None, "{provider:?}: answered");
            // The same press of Send again, its answer lost, or another look.
            assert_eq!(chat.sends(&id(1), TEXT), State::Sent);
            assert_eq!(chat.sends(&id(1), "1. Hold it."), refused(Refusal::Changed));
            deliver(crate::pty::manager());
            assert_eq!(chat.typed(), "", "{provider:?}");
            assert_eq!(chat.takes_back(&id(1)), State::Sent, "too late");
            let saved = serde_json::to_string(&chats_now().submissions).unwrap();
            assert!(!saved.contains("Ship it"), "what is over keeps none of the text");
        }
    }

    #[test]
    fn it_waits_for_the_chat_and_can_be_taken_back_until_it_is_typed() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-wait"]);
        let pty = crate::pty::manager();
        let chat = Chat::new("su-wait", Provider::Codex);
        crate::activity::on_hook("su-wait", HookEvent::Submitted);
        assert_eq!(chat.sends(&id(1), TEXT), waits(Waits::Turn));
        deliver(pty);
        assert_eq!(chat.looks(&id(1)), waits(Waits::Working));
        // Codex's own hook ends no turn: its rollout does.
        crate::activity::forget("su-wait");
        crate::activity::between_turns_for_test("su-wait");
        chat.terminal.typed_at(now_ms());
        deliver(pty);
        assert_eq!(chat.looks(&id(1)), waits(Waits::Typing));
        chat.terminal.typed_at(now_ms() - 2 * SEND_TYPING_MS);
        chat.terminal.show_output("\r\x1b[K› a thought of my own");
        deliver(pty);
        assert_eq!(chat.looks(&id(1)), waits(Waits::Draft), "Codex keeps its draft");
        assert_eq!(chat.takes_back(&id(1)), State::TakenBack);
        chat.terminal.show_output("\r\x1b[K› ");
        deliver(pty);
        assert_eq!((chat.typed().as_str(), chat.looks(&id(1))), ("", State::TakenBack));
        assert_eq!(crate::agents::held_count("su-wait"), 0);
    }

    /// A dialog of the CLI's would be answered by the Enter.
    #[test]
    fn no_dialog_is_answered_by_it() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-dialog"]);
        let chat = Chat::new("su-dialog", Provider::Claude);
        let asks = json!({ "questions": [{ "question": "Which one?", "header": "Pick", "multiSelect": false,
            "options": [{ "label": "One", "description": "" }, { "label": "Two", "description": "" }] }] });
        let hook = json!({ "hook_event_name": "PreToolUse", "tool_name": "AskUserQuestion", "tool_input": asks });
        crate::agents::on_hook("su-dialog", &hook.to_string());
        crate::activity::on_hook("su-dialog", HookEvent::Waiting);
        chat.sends(&id(1), TEXT);
        deliver(crate::pty::manager());
        assert_eq!((chat.looks(&id(1)), chat.typed().as_str()), (waits(Waits::Dialog), ""));
    }

    /// A Claude Code draft goes aside for it and comes back.
    #[test]
    fn a_draft_is_not_sent_along_with_it() {
        use crate::agents::delivery::tests::claude_composer;
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-draft"]);
        let chat = Chat::new("su-draft", Provider::Claude);
        chat.terminal.show_output(&claude_composer("a thought of my own", false, true));
        chat.sends(&id(1), TEXT);
        // On this thread the terminal, whose keys one thread alone may read.
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _sweep = sweep_only(&["su-draft"]);
                saves(true);
                deliver(crate::pty::manager());
            });
            let key = || chat.terminal.input.recv_timeout(std::time::Duration::from_secs(10)).ok();
            assert_eq!(key().as_deref(), Some("\x13"));
            chat.terminal.show_output(&claude_composer("", true, true));
            assert_eq!(key().as_deref(), Some(TEXT));
            chat.terminal.show_output(&claude_composer(TEXT, true, true));
            assert_eq!(key().as_deref(), Some("\r"));
            chat.terminal.show_output(&claude_composer("a thought of my own", false, true));
        });
        assert_eq!(chat.looks(&id(1)), State::Sent);
        assert!(crate::pty::manager().has_draft("su-draft"), "the person's words are where they were");
    }

    /// The person went to another conversation in the same terminal, before the
    /// send or while it waited.
    #[test]
    fn it_goes_to_the_conversation_the_report_is_from_or_nowhere() {
        let _alone = stops_for_test();
        for (name, provider) in [("su-clear", Provider::Claude), ("su-new", Provider::Codex)] {
            let _sweep = sweep_only(&[name]);
            let chat = Chat::new(name, provider);
            assert_eq!(chat.sends(&id(1), TEXT), waits(Waits::Turn));
            chat.starts_anew();
            assert_eq!(where_is(crate::pty::manager(), name, &chat.conversation), Where::Elsewhere, "{provider:?}");
            deliver(crate::pty::manager());
            assert_eq!(chat.looks(&id(1)), refused(Refusal::OtherConversation), "{provider:?}");
            assert_eq!(chat.sends(&id(2), TEXT), refused(Refusal::OtherConversation), "{provider:?}");
            assert_eq!(chat.looks(&id(2)), State::Unknown);
            deliver(crate::pty::manager());
            assert_eq!(chat.typed(), "", "{provider:?}");
        }
    }

    /// What a question page is kept under is what its answers are held to: a chat
    /// that asks nothing in its reports has a conversation too.
    #[test]
    fn a_question_page_goes_by_the_conversation_its_chat_is_in() {
        use crate::agents::{conversation_of_call, CallOf};
        let _alone = stops_for_test();
        for (name, provider) in [("su-page", Provider::Claude), ("su-page-codex", Provider::Codex)] {
            let _sweep = sweep_only(&[name]);
            let chat = Chat::new(name, provider);
            chat.says("user", "The second.");
            chat.says("assistant", "I make a page of the rest.");
            assert_eq!(crate::agents::question_of(name), None);
            // Codex names the thread of each call.
            let threads: &[&str] = if provider == Provider::Codex { &[OWN] } else { &[] };
            assert_eq!(conversation_of_call(name, threads), CallOf::In(chat.conversation.clone()), "{provider:?}");
            assert_eq!(where_is(crate::pty::manager(), name, &chat.conversation), Where::There);
            chat.starts_anew();
            assert_eq!(conversation_of_call(name, threads), CallOf::CannotTell, "{provider:?}: nothing is said there yet");
        }
        assert_eq!(conversation_of_call("su-nobody", &[]), CallOf::CannotTell);
    }

    /// Codex keeps the chat's token over a `/new`, and says whose a call is.
    #[test]
    fn a_call_of_the_thread_before_is_not_the_new_ones() {
        use crate::agents::{conversation_of_call, CallOf};
        const KID: &str = "5b0c4c1e-0000-4000-8000-000000000003";
        let _alone = stops_for_test();
        let name = "su-page-late";
        let _sweep = sweep_only(&[name]);
        let mut chat = Chat::new(name, Provider::Codex);
        let first = CallOf::In(chat.conversation.clone());
        assert_eq!(conversation_of_call(name, &[OWN, OWN]), first);
        assert_eq!(conversation_of_call(name, &[KID, OWN]), first, "a subagent's, which works for the chat's");
        assert_eq!(conversation_of_call(name, &[KID, KID]), CallOf::CannotTell, "of none that is known");
        assert_eq!(conversation_of_call(name, &[]), CallOf::CannotTell, "of one that is not said");
        chat.starts_anew();
        assert_eq!(conversation_of_call(name, &[OWN, OWN]), CallOf::CannotTell);
        chat.path = crate::codex::session::cli_rollout_for_test(&chat.root, now_ms() - 30_000, NEW);
        chat.says("user", "Something else.");
        chat.says("assistant", "Yes.");
        let CallOf::In(second) = conversation_of_call(name, &[NEW, NEW]) else { panic!("the new thread has a conversation") };
        assert_ne!(second, chat.conversation);
        assert_eq!(conversation_of_call(name, &[OWN, OWN]), CallOf::Another);
    }

    /// Codex watching a subagent of the chat's would give the text to that one.
    #[test]
    fn it_waits_while_codex_shows_another_thread() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-agent"]);
        let chat = Chat::new("su-agent", Provider::Codex);
        crate::codex::session::cut_off_pair_for_test(&chat.root, now_ms() - 50_000, OWN, NEW, false);
        chat.terminal.reads(&format!("\x1b]0;codex {NEW}\x07"));
        assert_eq!(where_is(crate::pty::manager(), "su-agent", &chat.conversation), Where::CannotTell);
        assert_eq!(chat.sends(&id(1), TEXT), waits(Waits::Turn));
        deliver(crate::pty::manager());
        let state = chat.looks(&id(1));
        assert!(matches!(state, State::Waiting { why: Waits::OutOfView | Waits::Conversation }), "{state:?}");
        assert_eq!(chat.typed(), "", "the subagent gets nothing");
    }

    #[test]
    fn a_deleted_chat_gets_nothing_and_leaves_nothing() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-gone"]);
        let chat = Chat::new("su-gone", Provider::Claude);
        chat.sends(&id(1), TEXT);
        forget("su-gone");
        assert_eq!(chat.looks(&id(1)), State::Unknown);
        assert_eq!(chat.sends(&id(2), TEXT), refused(Refusal::NotRunning));
        assert_eq!(chat.takes_back(&id(1)), State::TakenBack, "nothing of it can go in any more");
        assert!(!reg().lock().unwrap().submissions.iter().any(|s| s.chat == "su-gone"));
        deliver(crate::pty::manager());
        assert_eq!(chat.typed(), "");
    }

    /// It is on disk that it is going in before the first key. Where that
    /// cannot be written, it does not go.
    #[test]
    fn nothing_is_typed_before_the_record_of_it_is_written() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-record"]);
        let pty = crate::pty::manager();
        let chat = Chat::new("su-record", Provider::Claude);
        saves(false);
        assert_eq!(chat.sends(&id(1), TEXT), refused(Refusal::Unsaved), "no promise it could not keep");
        assert_eq!(chat.looks(&id(1)), State::Unknown);
        saves(true);
        chat.sends(&id(2), TEXT);
        saves(false);
        deliver(pty);
        assert_eq!((chat.looks(&id(2)), chat.typed().as_str()), (waits(Waits::Unsaved), ""));
        saves(true);
        let stop = stop_at("submission marked", "su-record");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _sweep = sweep_only(&["su-record"]);
                saves(true);
                deliver(crate::pty::manager());
            });
            stop.wait();
            let saved = serde_json::to_value(chats_now().submissions.iter().find(|s| s.chat == "su-record")).unwrap();
            assert_eq!(saved["stage"]["goingIn"]["needle"], TEXT);
            assert_eq!(chat.typed(), "");
            assert_eq!(chat.takes_back(&id(2)), State::GoingIn, "too late");
            stop.go();
        });
        assert_eq!(chat.looks(&id(2)), State::Sent);
    }

    /// `then` while a try of `chat`'s has written that it goes in, and typed
    /// nothing yet.
    fn while_it_is_written(chat: &Chat, then: impl FnOnce()) {
        let (name, stop) = (chat.id, stop_at("submission marked", chat.id));
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let _sweep = sweep_only(&[name]);
                saves(true);
                deliver(crate::pty::manager());
            });
            stop.wait();
            then();
            stop.go();
        });
    }

    /// The disk may take its time, and the chat went on meanwhile.
    #[test]
    fn it_looks_again_once_the_record_is_written() {
        let _alone = stops_for_test();
        for (name, provider) in [("su-slow-claude", Provider::Claude), ("su-slow-codex", Provider::Codex)] {
            let _sweep = sweep_only(&[name]);
            let chat = Chat::new(name, provider);
            chat.sends(&id(1), TEXT);
            while_it_is_written(&chat, || crate::activity::on_hook(name, HookEvent::Submitted));
            assert_eq!((chat.looks(&id(1)), chat.typed().as_str()), (waits(Waits::Working), ""), "{provider:?}: a turn began");
            crate::activity::forget(name);
            crate::activity::between_turns_for_test(name);
            while_it_is_written(&chat, || chat.starts_anew());
            let elsewhere = refused(Refusal::OtherConversation);
            assert_eq!((chat.looks(&id(1)), chat.typed().as_str()), (elsewhere, ""), "{provider:?}: another conversation");
        }
    }

    /// Taken back as it goes in, it is not typed by a later try where this one
    /// typed nothing.
    #[test]
    fn a_take_back_while_it_goes_in_is_not_forgotten() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-wish"]);
        let chat = Chat::new("su-wish", Provider::Claude);
        chat.sends(&id(1), TEXT);
        while_it_is_written(&chat, || {
            crate::activity::on_hook("su-wish", HookEvent::Submitted);
            assert_eq!(chat.takes_back(&id(1)), State::GoingIn);
        });
        assert_eq!(chat.looks(&id(1)), State::TakenBack);
        crate::activity::forget("su-wish");
        crate::activity::between_turns_for_test("su-wish");
        deliver(crate::pty::manager());
        assert_eq!(chat.typed(), "");
    }

    /// The next core types in what the disk has waiting: nobody is told before
    /// that it does not go.
    #[test]
    fn it_is_over_only_once_the_disk_has_it() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-over"]);
        let pty = crate::pty::manager();
        let chat = Chat::new("su-over", Provider::Claude);
        chat.sends(&id(1), TEXT);
        let stop = stop_at("submission over", "su-over");
        std::thread::scope(|scope| {
            let back = scope.spawn(|| {
                saves(true);
                submission_of(Ask::TakeBack { chat: "su-over".into(), submission: id(1) })
            });
            stop.wait();
            assert_eq!(chat.looks(&id(1)), waits(Waits::Turn), "another look, before it is written");
            stop.go();
            assert_eq!(back.join().unwrap(), State::TakenBack);
        });
        assert_eq!(chat.looks(&id(1)), State::TakenBack);

        chat.sends(&id(2), TEXT);
        chat.sends(&id(3), TEXT);
        saves(false);
        assert_eq!(chat.takes_back(&id(2)), waits(Waits::Unsaved));
        chat.starts_anew();
        deliver(pty);
        assert_eq!((chat.looks(&id(2)), chat.looks(&id(3))), (waits(Waits::Unsaved), waits(Waits::Unsaved)));
        saves(true);
        deliver(pty);
        assert_eq!((chat.looks(&id(2)), chat.looks(&id(3))), (State::TakenBack, refused(Refusal::OtherConversation)));
        assert_eq!(chat.typed(), "");
    }

    /// The window goes on with a send of another name once this one is taken
    /// back, whether the core had it or not.
    #[test]
    fn one_taken_back_before_it_came_never_goes_in() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-retired"]);
        let chat = Chat::new("su-retired", Provider::Claude);
        assert_eq!(chat.looks(&id(1)), State::Unknown);
        assert_eq!(chat.takes_back(&id(1)), State::TakenBack);
        chat.another_core();
        // Held up on its way here.
        assert_eq!(chat.sends(&id(1), TEXT), State::TakenBack);
        // In a file that could not be read until now.
        chat.sends(&id(2), TEXT);
        let late = chats_now().submissions.into_iter().filter(|s| s.id == id(2) && s.chat == "su-retired").collect();
        reg().lock().unwrap().submissions.retain(|s| s.id != id(2) || s.chat != "su-retired");
        assert_eq!(chat.takes_back(&id(2)), State::TakenBack);
        take_up_chats(SavedChats { submissions: late, ..SavedChats::default() });
        deliver(crate::pty::manager());
        assert_eq!((chat.looks(&id(1)), chat.looks(&id(2)), chat.typed().as_str()), (State::TakenBack, State::TakenBack, ""));
    }

    /// The file written while another could not be read may have it waiting still,
    /// or may be the one that knows better.
    #[test]
    fn what_is_over_holds_whichever_file_says_it() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-files"]);
        let chat = Chat::new("su-files", Provider::Claude);
        let record = || chats_now().submissions.into_iter().find(|s| s.chat == "su-files").unwrap();
        let forget_it = || reg().lock().unwrap().submissions.retain(|s| s.chat != "su-files");
        chat.sends(&id(1), TEXT);
        let waiting = record();
        let at = |stage| {
            let mut s = waiting.clone();
            s.over(stage);
            s
        };
        let entry = || Entry::of(TEXT, transcript_path(crate::pty::manager(), "su-files"));
        let (sent, back, unsure) = (at(Stage::Sent), at(Stage::TakenBack), at(Stage::Unsure(entry())));
        let (refused_it, mut going_in) = (at(Stage::Refused(Refusal::OtherConversation)), waiting.clone());
        going_in.stage = Stage::GoingIn(entry());
        let mut late = waiting.clone();
        late.too_late();
        for (one, other, holds) in [
            (&waiting, &back, State::TakenBack),
            (&waiting, &refused_it, refused(Refusal::OtherConversation)),
            (&waiting, &sent, State::Sent),
            (&waiting, &going_in, State::Unsure),
            (&unsure, &back, State::TakenBack),
            (&going_in, &sent, State::Sent),
        ] {
            for files in [[one, other], [other, one]] {
                forget_it();
                take_up_chats(SavedChats { submissions: files.map(Clone::clone).into(), ..SavedChats::default() });
                deliver(crate::pty::manager());
                assert_eq!((chat.looks(&id(1)), chat.typed().as_str()), (holds, ""));
            }
        }
        // One that lay unread says nothing against the one that waits here.
        forget_it();
        take_up_chats(SavedChats { submissions: vec![waiting.clone(), late], ..SavedChats::default() });
        assert_eq!(chat.looks(&id(1)), waits(Waits::Turn));
    }

    /// Nothing is written down, over and over, for a prompt that takes no text.
    #[test]
    fn a_prompt_that_takes_no_text_is_seen_before_anything_is_written() {
        use crate::agents::delivery::tests::claude_composer;
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-full"]);
        let chat = Chat::new("su-full", Provider::Claude);
        // One draft is aside already, and Claude Code keeps only one.
        chat.terminal.show_output(&claude_composer("a thought of my own", true, true));
        chat.sends(&id(1), TEXT);
        saves(false);
        deliver(crate::pty::manager());
        assert_eq!((chat.looks(&id(1)), chat.typed().as_str()), (waits(Waits::Draft), ""));
    }

    /// A core that ends with it waiting has typed nothing: the next one does.
    /// One that ends as it goes in leaves that open, and nothing types it again,
    /// whether the conversation shows later that it arrived or never does.
    #[test]
    fn the_next_core_goes_on_from_each_step() {
        let _alone = stops_for_test();
        let pty = crate::pty::manager();
        for (name, provider) in [("su-core-claude", Provider::Claude), ("su-core-codex", Provider::Codex)] {
            let _sweep = sweep_only(&[name]);
            let chat = Chat::new(name, provider);
            chat.sends(&id(1), TEXT);
            chat.another_core();
            assert_eq!(chat.looks(&id(1)), waits(Waits::Turn));
            deliver(pty);
            assert_eq!(chat.looks(&id(1)), State::Sent);
            assert_eq!(chat.typed().matches(TEXT).count(), 1);
            chat.another_core();
            assert_eq!(chat.looks(&id(1)), State::Sent, "remembered");

            chat.says("user", TEXT);
            chat.sends(&id(2), TEXT);
            let entry = Entry::of(TEXT, transcript_path(pty, name));
            with(name, &id(2), |s| s.stage = Stage::GoingIn(entry)).unwrap();
            chat.another_core();
            deliver(pty);
            assert_eq!((chat.looks(&id(2)), chat.typed().as_str()), (State::Unsure, ""), "{provider:?}: the older one is not it");
            chat.says("user", "1. Ship it. Or rather not.");
            assert_eq!(chat.looks(&id(2)), State::Unsure, "another message");
            chat.says("user", TEXT);
            assert_eq!(chat.looks(&id(2)), State::Sent, "{provider:?}");
        }
    }

    #[test]
    fn what_lay_in_an_unread_file_is_not_typed_any_more() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-late"]);
        let chat = Chat::new("su-late", Provider::Claude);
        chat.sends(&id(1), TEXT);
        with("su-late", &id(1), Submission::too_late);
        deliver(crate::pty::manager());
        assert_eq!((chat.looks(&id(1)), chat.typed().as_str()), (refused(Refusal::Late), ""));
    }

    /// The CLI says nothing after the Enter, and its prompt is not in view.
    #[test]
    fn what_cannot_be_told_is_not_typed_again() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-unsure"]);
        let chat = Chat::new("su-unsure", Provider::Claude);
        chat.terminal.turns.store(false, std::sync::atomic::Ordering::SeqCst);
        chat.sends(&id(1), TEXT);
        deliver(crate::pty::manager());
        assert_eq!(chat.looks(&id(1)), State::Unsure);
        assert!(chat.typed().contains(TEXT));
        deliver(crate::pty::manager());
        assert_eq!(chat.typed(), "");
    }

    /// A CLI that has read nothing yet shows an empty prompt as well: only the
    /// conversation says that it has the message.
    #[test]
    fn an_empty_prompt_alone_is_no_proof() {
        use crate::agents::delivery::tests::claude_composer;
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-empty"]);
        let chat = Chat::new("su-empty", Provider::Claude);
        chat.terminal.turns.store(false, std::sync::atomic::Ordering::SeqCst);
        chat.terminal.show_output(&claude_composer("", false, true));
        chat.sends(&id(1), TEXT);
        deliver(crate::pty::manager());
        assert_eq!(chat.looks(&id(1)), State::Unsure);
        assert!(chat.typed().contains(TEXT));
        chat.says("user", TEXT);
        assert_eq!(chat.looks(&id(1)), State::Sent);
    }

    #[test]
    fn a_long_answer_goes_in_as_a_file_or_not_at_all() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-long"]);
        let chat = Chat::new("su-long", Provider::Claude);
        let long = format!("1. {}", "word ".repeat(2000)).trim_end().to_owned();
        chat.sends(&id(1), &long);
        with_no_notes(|| deliver(crate::pty::manager()));
        assert_eq!((chat.looks(&id(1)), chat.typed().as_str()), (refused(Refusal::NoFile), ""));
        chat.sends(&id(2), &long);
        with_notes_at(&chat.root.join("agents"), || {
            deliver(crate::pty::manager());
            let typed = chat.typed();
            assert!(typed.starts_with("This message is") && typed.len() < 1000, "{typed:?}");
            assert_eq!(spilled("su-long", typed.trim_end()).as_deref(), Some(long.as_str()));
        });
        assert_eq!(chat.looks(&id(2)), State::Sent);
    }

    #[test]
    fn only_a_message_is_taken_and_only_so_many() {
        let _alone = stops_for_test();
        let _sweep = sweep_only(&["su-plain"]);
        let chat = Chat::new("su-plain", Provider::Claude);
        for text in ["/clear it", "!ls -la", "1. a\u{1b}[201~", "1. a\rb", "exit", "1. take\\", "", &format!("1. {}", "x".repeat(TEXT_MAX))]
        {
            assert_eq!(chat.sends(&id(9), text), refused(Refusal::NotPlain), "{text:.20?}");
        }
        crate::activity::on_hook("su-plain", HookEvent::Submitted);
        for n in 0..WAITING_MOST as u8 {
            assert_eq!(chat.sends(&id(n), TEXT), waits(Waits::Turn));
        }
        assert_eq!(chat.sends(&id(9), TEXT), refused(Refusal::Full));
        for (chat, submission) in [("", id(1)), ("su-plain", "x".repeat(32)), ("su-plain", "../1".into())] {
            assert!(super::submission(Ask::Look { chat: chat.into(), submission }).is_err());
        }
    }
}

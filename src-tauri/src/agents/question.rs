//! What a chat's last report leaves with its person: a turn whose last
//! message ends on one of the texts listed in Settings (`WaitingTexts`) reads
//! as a question standing, until the person writes, clears it, or a newer
//! report's status line has none.
//!
//! Only finished messages are read, off the transcript both CLIs keep, and
//! only of the person's own chats: a helper's questions are its parent's
//! (notifier/). It is a word beside the lifecycle record, never in it: for
//! power/ the turn is over, and neither the PC nor "off when done" waits on a
//! question nobody may be there to answer (ADR-0030, ADR-0031).

use crate::admit::Slots;
use crate::agents::read::{transcript_seen, Message};
use crate::agents::registry::{is_persons_chat, reg, Registry};
use crate::agents::stretch::{Most, Record};
use crate::claude::session::Copied;
use crate::provider::Provider;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};
use tonarius_window::dto::{
    bare, Question, ReportQuestionHeading, ReportQuestionKind, ReportQuestionSource, ReportQuestions, WaitingTexts,
};

mod extract;

/// How far back a conversation that was there before Tonarius looked is read for
/// the question it ended on.
const HISTORY: u64 = 4 * 1024 * 1024;

/// The most questions a report counts as having.
const MOST_COUNTED: u32 = 999;

/// One line of transcript to reopen for a badge, even in a very long chat.
const REPORT_RECORD_MAX: u64 = 4 * 1024 * 1024;
const REPORT_SNAPSHOT_WAIT: Duration = Duration::from_millis(30);
const REPORT_READ_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Source {
    transcript: PathBuf,
    provider: Provider,
    record: Record,
    /// Identity of the original report, stable if Claude copies the record.
    conversation: String,
    cursor: u64,
    digest: String,
}

fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text))
}

/// What a conversation is called outside the core (`ReportQuestionSource`).
fn conversation_of(provider: Provider, transcript: &Path) -> Option<String> {
    Some(digest(&format!("{}\0{}", provider.as_str(), transcript.to_str()?)))
}

/// How many conversations one that goes on from them answers for (`Reports::holds`).
const HOLDS_MOST: usize = 32;

impl Source {
    fn new(transcript: &Path, provider: Provider, record: Record, text: &str) -> Option<Self> {
        let len = record.end.checked_sub(record.start)?;
        if !(1..=REPORT_RECORD_MAX).contains(&len) {
            return None;
        }
        Some(Self {
            transcript: transcript.to_owned(),
            provider,
            record,
            conversation: conversation_of(provider, transcript)?,
            cursor: record.start,
            digest: digest(text),
        })
    }

    fn read(&self) -> Option<String> {
        let len = self.record.end.checked_sub(self.record.start)?;
        if !(1..=REPORT_RECORD_MAX).contains(&len) {
            return None;
        }
        let mut file = open_report(&self.transcript)?;
        file.seek(SeekFrom::Start(self.record.start)).ok()?;
        let mut bytes = vec![0; len as usize];
        file.read_exact(&mut bytes).ok()?;
        let line = std::str::from_utf8(&bytes).ok()?.strip_suffix('\n')?.trim_end_matches('\r');
        let text = match self.provider {
            Provider::Claude => crate::claude::session::report_at(line)?,
            Provider::Codex => crate::codex::session::report_at(line)?,
        };
        (digest(&text) == self.digest).then_some(text)
    }

    fn reply(&self, key: String, text: &str, found: extract::Extracted<'_>, from_badge: bool) -> ReportQuestions {
        ReportQuestions::Available {
            source: ReportQuestionSource { key, conversation: self.conversation.clone(), cursor: self.cursor, digest: self.digest.clone() },
            text: found.text.into(),
            truncated: found.text.len() != text.len(),
            kind: found.kind,
            items: found.items,
            before_items: found.before_items.into(),
            after_items: found.after_items.into(),
            from_badge,
        }
    }
}

fn open_report(path: &Path) -> Option<File> {
    // The core recorded this path. Resolve the CLI's linked folders first,
    // then open the resolved local file through the viewer's held walk.
    let resolved = path.canonicalize().ok()?;
    let resolved = resolved.to_str()?;
    #[cfg(windows)]
    let resolved = resolved.strip_prefix(r"\\?\").unwrap_or(resolved);
    let (_, file) = crate::native::files::hold(resolved).ok()?;
    Some(file)
}

fn last_line(text: &str) -> usize {
    text.trim_end().rfind('\n').map_or(0, |at| at + 1)
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct SectionSource {
    source: Source,
    heading: ReportQuestionHeading,
    count: u32,
    footer: Option<usize>,
}

#[derive(Debug, Eq, PartialEq)]
struct ReportSnapshot {
    badge: Source,
    count: u32,
    section: Option<SectionSource>,
}

impl ReportSnapshot {
    fn questions(&self, key: String, heading: &ReportQuestionHeading, texts: &[String]) -> Option<ReportQuestions> {
        let text = self.badge.read()?;
        // This was recognized when the badge was set, even if the waiting
        // texts have since changed.
        let footer = Some(last_line(&text));
        if let Some(section) = self.section.as_ref().filter(|section| {
            self.count != 0
                && (section.count == 0 || self.count <= section.count)
                && extract::headings(&text, heading.as_str(), footer) == extract::Headings::Absent
        }) {
            let from_badge = section.source == self.badge;
            let earlier = if from_badge { None } else { section.source.read() };
            let previous = if from_badge { Some(text.as_str()) } else { earlier.as_deref() };
            if let Some(previous) = previous {
                let found = extract::extract(previous, section.heading.as_str(), section.count, texts, section.footer);
                let enough = section.count != 0 || found.kind == ReportQuestionKind::List && found.items.len() >= self.count as usize;
                if found.kind != ReportQuestionKind::Tail && enough {
                    return Some(section.source.reply(key, previous, found, from_badge));
                }
            }
        }
        let found = extract::extract(&text, heading.as_str(), self.count, texts, footer);
        Some(self.badge.reply(key, &text, found, true))
    }
}

/// What a report's last line says of its person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ending {
    /// `count`: how many questions it says there are, 0 where it says none
    /// but waits. `waits`: it says the chat waits, not only that there are
    /// questions. `goes_on`: its status is `WORKING`. With any other status, or
    /// none, it says neither.
    Asks { count: u32, waits: bool, goes_on: bool },
    /// A status line with no question.
    Settled,
    /// No status line.
    Silent,
}

/// What follows `listed` where `part` starts with it, as a word of its own.
fn after<'a>(part: &'a str, listed: &str) -> Option<&'a str> {
    let rest = part.strip_prefix(listed)?;
    let ends_in_word = listed.ends_with(char::is_alphanumeric);
    (!ends_in_word || !rest.starts_with(char::is_alphanumeric)).then_some(rest)
}

/// How a message ends, by its last line that is not empty: a part of it
/// between ` · ` counts as its start does, `STATUS:` before one or not. A
/// listed text ending in a colon takes a number, and 0 is no question. A line
/// quoted, or indented as code, says nothing, nor does a fence's end.
fn ending(said: &str, texts: &[String]) -> Ending {
    let Some(line) = said.lines().rev().find(|l| !l.trim().is_empty()) else { return Ending::Silent };
    if line.trim_start().starts_with('>') || line.starts_with("    ") || line.starts_with('\t') {
        return Ending::Silent;
    }
    let texts: Vec<(bool, &str)> = texts.iter().map(|t| WaitingTexts::words(t)).filter(|(_, words)| !words.is_empty()).collect();
    let (mut count, mut waits, mut asks, mut status, mut works) = (0, false, false, false, false);
    for part in bare(line).split('·') {
        let (stated, part) = WaitingTexts::words(part);
        status |= stated;
        // A text listed with `STATUS:` before it wants that of the line too.
        let listed = texts.iter().filter(|(of_status, _)| stated || !of_status).find_map(|(_, t)| Some((*t, after(part, t)?)));
        match listed {
            Some((text, rest)) if text.ends_with(':') => {
                status = true;
                let digits = rest.trim_start_matches([' ', '*', '_', '`']);
                let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
                // A number too long to read is a great many, not none.
                let n = if end == 0 { 0 } else { digits[..end].parse::<u32>().unwrap_or(MOST_COUNTED).min(MOST_COUNTED) };
                count = count.max(n);
                asks |= n > 0;
            }
            Some(_) => (waits, asks) = (true, true),
            None => works |= stated && after(part, "WORKING").is_some(),
        }
    }
    match (asks, status) {
        (true, _) => Ending::Asks { count, waits, goes_on: works && !waits },
        (false, true) => Ending::Settled,
        (false, false) => Ending::Silent,
    }
}

/// Text Tonarius typed into the chat, by how it opens: a notice of its own, or
/// what another session sent. The person said none of it.
fn typed_by_tonarius(text: &str) -> bool {
    let opens =
        |start: &str, end: &str| text.strip_prefix(start).and_then(|t| t.split_once(']')).is_some_and(|(tag, _)| tag.ends_with(end));
    opens("[Tonarius ", "not typed by the user") || opens("[From session ", " via Tonarius")
}

/// One chat's reports as far as they were read.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Reports {
    /// The conversation read, and the cursor in it past the last message that
    /// changed anything here: what a core started later reads on from.
    transcript: PathBuf,
    provider: Option<Provider>,
    from: u64,
    /// How far this core has read.
    #[serde(skip)]
    read: u64,
    /// The key of the last report that asked something: the time it was read,
    /// or the next number, so that no later one repeats it.
    last: u64,
    /// How many questions the person was left with at the last report since
    /// their last message.
    count: u32,
    question: Option<Question>,
    /// What this badge stands on, even when later reports say nothing about it.
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<Source>,
    /// Last finished report with a section since the person's own input.
    #[serde(skip_serializing_if = "Option::is_none")]
    section: Option<SectionSource>,
    heading: ReportQuestionHeading,
    /// The conversations `transcript` is the going on of, its own last: those it
    /// was forked off or copied from, whose reports stand in it. An answer to a
    /// report of any of them belongs here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    holds: Vec<String>,
    /// The person cleared it: hidden until something is worth telling again.
    cleared: bool,
}

impl Reports {
    /// Takes in one message; whether it was one that says anything here.
    fn take(&mut self, message: &Message, texts: &[String]) -> bool {
        if message.role == "user" {
            if typed_by_tonarius(&message.text) {
                return false;
            }
            self.settle();
            return true;
        }
        if !message.final_answer {
            return false;
        }
        match ending(message.text.trim(), texts) {
            Ending::Silent => return false,
            Ending::Settled => self.settle(),
            Ending::Asks { count, waits, goes_on } => {
                self.last = crate::throttle::now_ms().max(self.last + 1);
                let key = self.last.to_string();
                // A chat that goes on says the same question in every report.
                let news = waits || count > self.count;
                let tell = match self.question.take() {
                    Some(was) if !news => was.tell,
                    _ => key.clone(),
                };
                self.cleared &= !news;
                self.count = count.max(1);
                self.question = Some(Question { count, waits, goes_on, key, tell });
                self.source = None;
            }
        }
        true
    }

    fn settle(&mut self) {
        (self.count, self.question, self.cleared) = (0, None, false);
        self.source = None;
        self.section = None;
    }

    /// Reads on in `path`. `resumed`: the chat's session went on from an
    /// earlier one, so what is there at a first look was said before it.
    /// `copied`: what it opens with of the one read last (`copied_on`).
    fn read_on(&mut self, path: &Path, provider: Provider, resumed: bool, copied: Option<Copied>, texts: &[String]) {
        let Ok(at) = std::fs::metadata(path) else { return };
        let moved = self.transcript != path;
        let first = self.transcript.as_os_str().is_empty();
        // Ties written before there were any have at least the report's own.
        if self.holds.is_empty() && !first {
            self.holds.extend(self.source.iter().map(|source| source.conversation.clone()));
            self.hold(&self.transcript.clone(), provider);
        }
        // The same conversation gone on in another file: what it asked stands,
        // told as it was. Whether what was said before is there again.
        let forked = (moved && !first).then(|| forked_off(path, provider, &self.transcript)).flatten();
        // Gone on under Claude Code's daemon, in an unmarked copy: read on from
        // the same place there, what stands and what was cleared as they are.
        let copied = copied.filter(|_| moved && !first && forked.is_none());
        let history = if !moved {
            at.len() < self.read
        } else if copied.is_some() {
            false
        } else if first {
            resumed
        } else if let Some(copied) = forked {
            copied
        } else {
            // Another conversation: the person went to it, and what the last
            // one asked stays behind there.
            let made = |p: &Path| std::fs::metadata(p).and_then(|m| m.created()).ok();
            !matches!((made(path), made(&self.transcript)), (Some(now), Some(was)) if now > was)
        };
        if moved {
            if let Some(copy) = &copied {
                for source in self.source.iter_mut().chain(self.section.iter_mut().map(|section| &mut section.source)) {
                    if source.transcript == self.transcript {
                        if let Some(record) = copy.record(source.record.start) {
                            source.transcript = path.to_owned();
                            source.record = record;
                        }
                    }
                }
            }
            (self.transcript, self.provider) = (path.to_owned(), Some(provider));
            if forked.is_none() && copied.is_none() {
                self.holds.clear();
            }
        }
        self.hold(path, provider);
        if let Some(copied) = &copied {
            (self.read, self.from) = (copied.place(self.read), copied.place(self.from));
        } else if forked == Some(false) {
            (self.read, self.from) = (0, 0);
        } else if moved || history {
            self.settle();
            self.read = if history { at.len().saturating_sub(HISTORY) } else { 0 };
            self.from = self.read;
        } else if at.len() == self.read {
            return;
        }
        let mut said = false;
        loop {
            let most = Most::bytes(1024 * 1024);
            let heard = match provider {
                Provider::Claude => crate::claude::session::heard_from(path, self.read, history, most),
                Provider::Codex => crate::codex::session::heard_from(path, self.read, most),
            };
            // The readers start over in a file shorter than the cursor.
            if heard.cursor < self.read {
                return;
            }
            self.read = heard.cursor;
            debug_assert_eq!(heard.messages.len(), heard.records.len());
            let mut records = heard.records.into_iter();
            for message in &heard.messages {
                let record = records.next();
                let changed = self.take(message, texts);
                said |= changed;
                if message.role != "assistant" || !message.final_answer || changed && self.question.is_none() {
                    continue;
                }
                let footer = changed.then(|| last_line(&message.text));
                let has_section = record.is_some_and(|record| record.end.saturating_sub(record.start) <= REPORT_RECORD_MAX)
                    && extract::headings(&message.text, self.heading.as_str(), footer) == extract::Headings::Unique;
                let set_badge = changed && self.question.is_some();
                if set_badge || has_section {
                    let source = record.and_then(|record| Source::new(path, provider, record, &message.text));
                    if set_badge {
                        self.source.clone_from(&source);
                    }
                    if let Some(source) = source.filter(|_| has_section) {
                        let count = if set_badge { self.question.as_ref().map_or(0, |badge| badge.count) } else { 0 };
                        self.section = Some(SectionSource { source, heading: self.heading.clone(), count, footer });
                        said = true;
                    }
                }
            }
            if said || moved || history {
                self.from = heard.cursor;
            }
            if !heard.more {
                break;
            }
        }
        // Said before Tonarius looked: shown, and nobody is called to it.
        if let Some(q) = self.question.as_mut().filter(|_| history) {
            q.tell.clear();
        }
    }

    /// Counts the conversation at `path` among `holds`.
    fn hold(&mut self, path: &Path, provider: Provider) {
        let Some(own) = conversation_of(provider, path) else { return };
        if self.holds.last() != Some(&own) {
            self.holds.retain(|held| *held != own);
            self.holds.push(own);
            let over = self.holds.len().saturating_sub(HOLDS_MOST);
            self.holds.drain(..over);
        }
    }

    /// Reads on in the transcript read last: its session does not run, or has
    /// yet to show one.
    fn read_last(&mut self, texts: &[String]) {
        if let Some(provider) = self.provider {
            let path = self.transcript.clone();
            // Deleted or put away, while its folder is there to say so: there is
            // nothing left to answer.
            let gone = |p: &Path| std::fs::metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
            if gone(&path) && path.parent().is_some_and(Path::is_dir) {
                self.settle();
                return;
            }
            self.read_on(&path, provider, true, None, texts);
        }
    }

    fn shown(&self) -> Option<Question> {
        self.question.clone().filter(|_| !self.cleared)
    }
}

/// Whether the conversation at `path` was forked off the one at `last`, and if so
/// whether it holds what was said there as if said in it: Claude Code marks the
/// lines it copies, which its reader leaves out, and Codex copies none, or, an
/// older one, all of them unmarked.
fn forked_off(path: &Path, provider: Provider, last: &Path) -> Option<bool> {
    let (id, copied) = match provider {
        Provider::Claude => (crate::claude::session::forked_from(path)?, false),
        Provider::Codex => crate::codex::session::forked_from(path)?,
    };
    // Claude Code names the file by the session, Codex ends the name on it.
    last.file_stem()?.to_str()?.ends_with(&id).then_some(copied)
}

/// What a Claude Code conversation at `path` opens with of the one at `last`,
/// where it goes on from it unmarked.
fn copied_on(path: &Path, provider: Provider, last: &Path) -> Option<Copied> {
    let moved = provider == Provider::Claude && !last.as_os_str().is_empty() && last != path;
    (moved && forked_off(path, provider, last).is_none()).then(|| crate::claude::session::copied(last, path)).flatten()
}

/// Whether `path` is the chat's for certain. A Claude Code chat gone on from an
/// earlier session is found by its folder until its own registry entry is there,
/// and that may be another chat's: moved there and back, its question would be
/// lost, or told again.
fn surely_its(path: &Path, probe: &crate::pty::ActivityProbe) -> bool {
    probe.provider != Provider::Claude
        || probe.resume.is_none()
        || crate::claude::session::named_transcript(probe.pid, probe.resume.as_deref(), &probe.account_path).is_some_and(|p| p == path)
}

pub(super) type Chats = BTreeMap<String, Reports>;

static CHATS: Mutex<Chats> = Mutex::new(BTreeMap::new());

/// Every chat's reports. A read of a transcript is done under it, so it is taken
/// before the registry, never under it.
pub(super) fn chats() -> MutexGuard<'static, Chats> {
    CHATS.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Eq, PartialEq)]
enum ReportReadError {
    Busy,
    Unavailable,
}

/// Uses the badge the polling reader already found. The call allows brief
/// contention with a poll and keeps one disk worker at most if I/O stalls.
pub(crate) fn report_questions(id: String, key: String, heading: ReportQuestionHeading) -> ReportQuestions {
    static READERS: OnceLock<Slots> = OnceLock::new();
    let readers = READERS.get_or_init(|| Slots::new(1));
    match read_questions(id, key, heading, readers, |id, key, heading| shown_report(&CHATS, reg(), id, key, heading)) {
        Ok(reply) => reply,
        Err(ReportReadError::Busy) => ReportQuestions::Busy,
        Err(ReportReadError::Unavailable) => ReportQuestions::Unavailable,
    }
}

fn read_questions(
    id: String,
    key: String,
    heading: ReportQuestionHeading,
    readers: &Slots,
    snapshot: impl Fn(&str, &str, Option<&ReportQuestionHeading>) -> Result<ReportSnapshot, ReportReadError> + Send + 'static,
) -> Result<ReportQuestions, ReportReadError> {
    use ReportReadError::{Busy, Unavailable};
    let report = snapshot(&id, &key, Some(&heading))?;
    let slot = readers.take().ok_or(Busy)?;
    let (send, receive) = mpsc::channel();
    let _worker = std::thread::Builder::new()
        .name("tonarius-report-questions".into())
        .spawn(move || {
            let reply = (|| {
                let settings = crate::settings::known().map_err(|_| Unavailable)?;
                if !settings.waiting_texts.on {
                    return Err(Unavailable);
                }
                let questions = report.questions(key.clone(), &heading, &settings.waiting_texts.texts);
                if snapshot(&id, &key, None)? != report {
                    return Err(Busy);
                }
                questions.ok_or(Unavailable)
            })();
            drop(slot);
            let _ = send.send(reply);
        })
        .map_err(|_| Busy)?;
    match receive.recv_timeout(REPORT_READ_WAIT) {
        Ok(reply) => reply,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(Busy),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(Unavailable),
    }
}

fn shown_report(
    chats: &Mutex<Chats>,
    registry: &Mutex<Registry>,
    id: &str,
    key: &str,
    heading: Option<&ReportQuestionHeading>,
) -> Result<ReportSnapshot, ReportReadError> {
    use ReportReadError::{Busy, Unavailable};
    let look = || {
        let mut chats = try_report_lock(chats)?;
        let asked = chats.get_mut(id).ok_or(Unavailable)?;
        let badge = asked.question.as_ref().filter(|q| !asked.cleared && q.key == key).ok_or(Unavailable)?;
        let source = asked.source.as_ref().ok_or(Unavailable)?;
        let registry = try_report_lock(registry)?;
        if registry.gone.contains_key(id) || registry.known.get(id).is_some_and(|chat| !chat.is_persons_chat()) {
            return Err(Unavailable);
        }
        if let Some(heading) = heading {
            asked.heading.clone_from(heading);
        }
        Ok(ReportSnapshot { badge: source.clone(), count: badge.count, section: asked.section.clone() })
    };
    // Take chats before the registry. Release both before retrying so a poll
    // or a registry update can finish while this Call waits.
    let until = Instant::now() + REPORT_SNAPSHOT_WAIT;
    loop {
        match look() {
            Err(Busy) => {
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(Busy);
                }
                std::thread::sleep(left.min(Duration::from_millis(2)));
            }
            reply => return reply,
        }
    }
}

fn try_report_lock<T>(lock: &Mutex<T>) -> Result<MutexGuard<'_, T>, ReportReadError> {
    match lock.try_lock() {
        Ok(held) => Ok(held),
        // As `chats` and the registry take theirs.
        Err(TryLockError::Poisoned(held)) => Ok(held.into_inner()),
        Err(TryLockError::WouldBlock) => Err(ReportReadError::Busy),
    }
}

/// What the chat's last report asks of its person, read up to now. It stands
/// while no session of the chat runs, too: neither an exit nor a restart
/// answers it. Settings never read are nobody's choice, and say nothing.
pub fn question_of(id: &str) -> Option<Question> {
    question_by(id, &crate::settings::known().ok()?.waiting_texts)
}

fn question_by(id: &str, listed: &WaitingTexts) -> Option<Question> {
    let pty = crate::pty::manager();
    let probe = pty.probe(id);
    if probe.is_some() && !is_persons_chat(id) {
        return None;
    }
    let seen = probe.and_then(|probe| Some((transcript_seen(pty, id).0?, probe)));
    let read_last = |chats: &Chats| chats.get(id).map(|asked| asked.transcript.clone()).unwrap_or_default();
    // Two whole conversations compared, before the lock every chat waits on.
    let (mut chats, seen) = loop {
        let last = read_last(&chats());
        let seen = seen.as_ref().map(|(path, probe)| {
            let its = last == *path || surely_its(path, probe);
            (path, probe, its, its.then(|| copied_on(path, probe.provider, &last)).flatten())
        });
        let chats = chats();
        if read_last(&chats) == last {
            break (chats, seen);
        }
    };
    // Turned off, the reports are read past all the same: turned on again, it
    // goes by those from then on.
    let texts: &[String] = if listed.on { &listed.texts } else { &[] };
    let asked = match seen {
        Some((path, probe, its, copied)) => {
            let asked = chats.entry(id.to_owned()).or_default();
            if its {
                asked.read_on(path, probe.provider, probe.resume.is_some(), copied, texts);
            } else {
                asked.read_last(texts);
            }
            asked
        }
        // Only a chat of the person's is ever in here.
        None => {
            let asked = chats.get_mut(id)?;
            asked.read_last(texts);
            asked
        }
    };
    if !listed.on && asked.question.is_some() {
        asked.settle();
    }
    asked.shown()
}

/// The conversation chat `id`'s last report is from.
#[cfg(test)]
pub(super) fn reported_in(id: &str) -> Option<String> {
    chats().get(id)?.source.as_ref().map(|source| source.conversation.clone())
}

/// Where a chat is beside the conversation an answer belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Where {
    /// In it, or in one gone on from it.
    There,
    Elsewhere,
    /// Its CLI has not said, or its terminal shows another thread.
    CannotTell,
}

/// Whether text typed into chat `id` now goes into `conversation`, as the CLI
/// has it and not as last read: after a `/clear`, a `/new` or a `/resume` the
/// terminal is the same and the conversation is not. To be asked with no lock
/// of the registry's held.
pub(super) fn where_is(pty: &crate::pty::PtyManager, id: &str, conversation: &str) -> Where {
    match holds_now(pty, id) {
        Ok(holds) if holds.iter().any(|held| held == conversation) => Where::There,
        Ok(_) => Where::Elsewhere,
        Err(place) => place,
    }
}

/// The conversation a tool call came from.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CallOf {
    /// By the name `where_is` knows it by.
    In(String),
    /// Not the one its chat is in.
    Another,
    /// The CLI has not said which one its chat is in.
    CannotTell,
}

/// The conversation that made a call in the name of chat `id`: the one the chat is
/// in now, also once that has gone on in a fork or a copy, which answers for the
/// one before too. To be asked with no lock of the registry's held, and the
/// caller then looks whether the call was canceled meanwhile.
///
/// `threads` are those its CLI names in the call, of which the conversation has
/// to hold one. Codex names its thread, and for a subagent's call the one that
/// works for (`_meta`, docs/cli-compatibility.md): its token stays the same in a
/// `/new`, and a call that was under way then is the old thread's. Every version
/// that Tonarius runs names them, so of a call without nobody can tell. Claude Code
/// names none, and needs none: a `/clear` typed during a call waits for the end
/// of the turn, and an Esc first cancels the call (seen on 2.1.358), so a call of
/// its that stands is of the conversation its chat is in.
pub(crate) fn conversation_of_call(id: &str, threads: &[&str]) -> CallOf {
    let pty = crate::pty::manager();
    let Some(probe) = pty.probe(id) else { return CallOf::CannotTell };
    let Ok((path, mut holds)) = on_now(pty, &probe) else { return CallOf::CannotTell };
    if probe.provider == Provider::Codex {
        let own = path.file_name().and_then(|name| crate::codex::session::parse_name(name.to_str()?)).map(|(_, own)| own);
        let held = |thread: &str| -> Option<bool> {
            if own.as_deref() == Some(thread) {
                return Some(true);
            }
            let of = conversation_of(Provider::Codex, &crate::codex::session::rollout_of_thread(&probe.account_path, thread)?)?;
            Some(holds.contains(&of))
        };
        let held: Vec<_> = threads.iter().map(|thread| held(thread)).collect();
        if !held.contains(&Some(true)) {
            // One whose file is not there yet may still be found.
            return if held.is_empty() || held.contains(&None) { CallOf::CannotTell } else { CallOf::Another };
        }
    }
    holds.pop().map_or(CallOf::CannotTell, CallOf::In)
}

/// The conversations that the one chat `id` is in now answers for, its own last.
fn holds_now(pty: &crate::pty::PtyManager, id: &str) -> Result<Vec<String>, Where> {
    let probe = pty.probe(id).ok_or(Where::CannotTell)?;
    on_now(pty, &probe).map(|(_, holds)| holds)
}

/// The transcript a chat is on, and what its conversation answers for.
fn on_now(pty: &crate::pty::PtyManager, probe: &crate::pty::ActivityProbe) -> Result<(PathBuf, Vec<String>), Where> {
    let path = match probe.provider {
        Provider::Claude => claude_now(pty, probe),
        Provider::Codex => codex_now(pty, probe),
    }?;
    // Read up to now, which follows a fork or a copy.
    question_of(&probe.id);
    let holds = chats().get(&probe.id).filter(|asked| asked.transcript == path).map(|asked| asked.holds.clone());
    holds.map(|holds| (path, holds)).ok_or(Where::CannotTell)
}

/// The transcript a Claude Code chat is on.
fn claude_now(pty: &crate::pty::PtyManager, probe: &crate::pty::ActivityProbe) -> Result<PathBuf, Where> {
    use crate::claude::session::{named_transcript, transcript_of};
    // None while a switch its hook announced is not in the registry yet.
    let session = pty.claude_conversation_id(probe).ok_or(Where::CannotTell)?;
    let resume = probe.resume.as_deref();
    // One gone on from an earlier session is told by its own entry alone, as
    // `surely_its` has it.
    let path = named_transcript(probe.pid, resume, &probe.account_path).or_else(|| {
        let by_folder = || transcript_of(probe.pid, resume, &probe.cwd, probe.spawned_at_ms, &probe.account_path);
        resume.is_none().then(by_folder).flatten()
    });
    let path = path.filter(|path| path.file_stem().is_some_and(|stem| stem == session.as_str())).ok_or(Where::CannotTell)?;
    // A new session's file is made with its first prompt.
    if path.is_file() {
        Ok(path)
    } else {
        Err(Where::Elsewhere)
    }
}

/// The rollout a Codex chat is on.
fn codex_now(pty: &crate::pty::PtyManager, probe: &crate::pty::ActivityProbe) -> Result<PathBuf, Where> {
    use crate::codex::session::{current_thread_id, parse_name, rollout_for, thread_known, Live};
    let live = Live {
        chat_id: &probe.id,
        cwd: &probe.cwd,
        spawned_at_ms: probe.spawned_at_ms,
        resume: probe.resume.as_deref(),
        account_path: &probe.account_path,
    };
    let title = pty.codex_thread(&probe.id);
    let on = rollout_for(&live).and_then(|path| Some((parse_name(path.file_name()?.to_str()?)?.1, path)));
    let shown = on.as_ref().is_some_and(|(own, _)| title.as_ref().is_none_or(|thread| own.starts_with(thread)));
    // `/new` names its thread at once, and writes its file with the first prompt.
    if !shown && title.as_deref().is_some_and(|thread| !thread_known(&probe.account_path, thread)) {
        return Err(Where::Elsewhere);
    }
    let (own, path) = on.ok_or(Where::CannotTell)?;
    // Its terminal on a subagent's thread would give the text to that one.
    if shown && current_thread_id(&live).as_deref() == Some(own.as_str()) {
        Ok(path)
    } else {
        Err(Where::CannotTell)
    }
}

/// The person says it is dealt with. Only the report they saw (`key`): one
/// that came meanwhile stands.
pub fn clear_question(id: String, key: String) {
    if let Some(asked) = chats().get_mut(&id).filter(|a| a.question.as_ref().is_some_and(|q| q.key == key)) {
        asked.cleared = true;
    }
}

/// What the next core goes on from.
pub(super) fn saved_questions() -> Chats {
    chats().clone()
}

pub(super) fn take_up_questions(saved: Chats) {
    let mut chats = chats();
    for (id, mut asked) in saved {
        asked.read = asked.from;
        chats.entry(id).or_insert(asked);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use serde_json::json;

    fn texts() -> Vec<String> {
        WaitingTexts::default().texts
    }

    fn ends(said: &str) -> Ending {
        ending(said, &texts())
    }

    #[test]
    fn a_report_is_read_by_its_last_line() {
        let waits = |count| Ending::Asks { count, waits: true, goes_on: false };
        let goes_on = |count| Ending::Asks { count, waits: false, goes_on: true };
        let neither = |count| Ending::Asks { count, waits: false, goes_on: false };
        for (said, want) in [
            ("Ship it?\n\nAWAITING OPERATOR", waits(0)),
            ("Ship it?\n\n`STATUS: AWAITING OPERATOR · QUESTIONS: 2`\n\n", waits(2)),
            ("**STATUS: AWAITING OPERATOR**", waits(0)),
            ("STATUS: **AWAITING OPERATOR**: which one?", waits(0)),
            ("On it.\nSTATUS: WORKING · QUESTIONS: 1", goes_on(1)),
            ("`STATUS: WORKING` · `QUESTIONS: 12`", goes_on(12)),
            // A status that says neither, or none.
            ("STATUS: BLOCKED · QUESTIONS: 1", neither(1)),
            ("STATUS: SESSION COMPLETE · QUESTIONS: 1", neither(1)),
            ("**QUESTIONS:** 3", neither(3)),
            // More than can be read is not none.
            ("STATUS: WORKING · QUESTIONS: 99999999999999999999", goes_on(MOST_COUNTED)),
            ("QUESTIONS: 5000", neither(MOST_COUNTED)),
            ("STATUS: WORKING", Ending::Settled),
            ("`STATUS: SESSION COMPLETE`", Ending::Settled),
            ("STATUS: WORKING · QUESTIONS: 0", Ending::Settled),
            ("QUESTIONS: none", Ending::Settled),
            ("Done.", Ending::Silent),
            ("", Ending::Silent),
            // Quoted, in code, along the way, or another word.
            ("> STATUS: AWAITING OPERATOR", Ending::Silent),
            ("    AWAITING OPERATOR", Ending::Silent),
            ("```\nAWAITING OPERATOR\n```", Ending::Silent),
            ("`AWAITING OPERATOR` is the text it looks for", Ending::Silent),
            ("The text is AWAITING OPERATOR", Ending::Silent),
            ("AWAITING OPERATORS", Ending::Silent),
            ("AWAITING OPERATOR\n\nNever mind, found it.", Ending::Silent),
        ] {
            assert_eq!(ends(said), want, "{said:?}");
        }
        assert_eq!(ending("AWAITING OPERATOR", &[]), Ending::Silent, "nothing listed");
    }

    /// A text is listed as people write it: with `STATUS:`, which the line must
    /// have then too, or with marks round it.
    #[test]
    fn a_listed_text_matches_without_its_marks_and_with_its_status() {
        let waits = Ending::Asks { count: 0, waits: true, goes_on: false };
        for (listed, said, want) in [
            ("STATUS: BLOCKED", "`STATUS: BLOCKED`", waits),
            ("STATUS: BLOCKED", "**STATUS:** BLOCKED · PR 12", waits),
            ("STATUS: BLOCKED", "BLOCKED", Ending::Silent),
            ("STATUS: BLOCKED", "STATUS: WORKING", Ending::Settled),
            ("BLOCKED", "STATUS: BLOCKED", waits),
            ("**BLOCKED**", "BLOCKED", waits),
            ("`STATUS: ASKS:`", "STATUS: ASKS: 2", Ending::Asks { count: 2, waits: false, goes_on: false }),
            ("STATUS:", "STATUS: WORKING", Ending::Settled),
        ] {
            assert_eq!(ending(said, &[listed.into()]), want, "{listed:?} in {said:?}");
        }
    }

    fn message(role: &str, text: &str) -> Message {
        Message { role: role.into(), text: text.into(), after_cli: false, joined: false, final_answer: role == "assistant" }
    }

    /// Takes each of them in; what is shown after the last.
    fn after_all(asked: &mut Reports, said: &[(&str, &str)]) -> Option<Question> {
        for (role, text) in said {
            asked.take(&message(role, text), &texts());
        }
        asked.shown()
    }

    const WORKING_1: (&str, &str) = ("assistant", "STATUS: WORKING · QUESTIONS: 1");
    const WORKING_2: (&str, &str) = ("assistant", "STATUS: WORKING · QUESTIONS: 2");
    const AWAITING: (&str, &str) = ("assistant", "STATUS: AWAITING OPERATOR");

    fn badge_for_report_read() -> (Mutex<Chats>, String, String) {
        let mut asked = Reports::default();
        let earlier = after_all(&mut asked, &[AWAITING]).unwrap();
        let badge = after_all(&mut asked, &[AWAITING]).unwrap();
        asked.source = Source::new(Path::new("example.jsonl"), Provider::Claude, Record { start: 0, end: 100 }, AWAITING.1);
        (Mutex::new(BTreeMap::from([("report-chat".into(), asked)])), badge.key, earlier.key)
    }

    #[test]
    fn report_question_read_is_busy_when_a_snapshot_lock_or_reader_slot_is_held() {
        use std::sync::Arc;
        let (chats, key, _) = badge_for_report_read();
        let chats = Arc::new(chats);
        let registry = Arc::new(Mutex::new(Registry::default()));
        let readers = Slots::new(1);
        let ask = || {
            let chats = Arc::clone(&chats);
            let registry = Arc::clone(&registry);
            read_questions("report-chat".into(), key.clone(), ReportQuestionHeading::default(), &readers, move |id, key, heading| {
                shown_report(&chats, &registry, id, key, heading)
            })
        };
        {
            let _held = chats.lock().unwrap();
            assert_eq!(ask(), Err(ReportReadError::Busy));
        }
        {
            let _held = registry.lock().unwrap();
            assert_eq!(ask(), Err(ReportReadError::Busy));
        }
        let _slot = readers.take().unwrap();
        assert!(shown_report(&chats, &registry, "report-chat", &key, None).is_ok());
        assert_eq!(ask(), Err(ReportReadError::Busy));
    }

    #[test]
    fn report_question_read_keeps_a_stale_key_unavailable_even_when_the_reader_slot_is_held() {
        let (chats, _, stale) = badge_for_report_read();
        let registry = Mutex::new(Registry::default());
        let readers = Slots::new(1);
        let _slot = readers.take().unwrap();
        let result = read_questions("report-chat".into(), stale, ReportQuestionHeading::default(), &readers, move |id, key, heading| {
            shown_report(&chats, &registry, id, key, heading)
        });
        assert_eq!(result, Err(ReportReadError::Unavailable));
    }

    #[test]
    fn a_chat_that_goes_on_is_told_of_when_its_questions_grow() {
        let mut asked = Reports::default();
        let first = after_all(&mut asked, &[WORKING_1]).unwrap();
        let again = after_all(&mut asked, &[WORKING_1]).unwrap();
        assert_ne!(first.key, again.key, "another report");
        assert_eq!(first.tell, again.tell, "with the same question");
        let more = after_all(&mut asked, &[WORKING_2]).unwrap();
        assert_ne!(more.tell, again.tell);
        let fewer = after_all(&mut asked, &[WORKING_1]).unwrap();
        assert_eq!(fewer.tell, more.tell);
        assert_ne!(after_all(&mut asked, &[WORKING_2]).unwrap().tell, fewer.tell, "up again");
        let told = asked.shown().unwrap().tell;
        let since = after_all(&mut asked, &[("user", "Take the first."), WORKING_1]).unwrap();
        assert_ne!(since.tell, told, "the first since the person wrote");
        // One that waits is told of each time.
        let waits = after_all(&mut asked, &[AWAITING]).unwrap();
        assert_ne!(waits.tell, since.tell);
        assert_ne!(after_all(&mut asked, &[AWAITING]).unwrap().tell, waits.tell);
    }

    #[test]
    fn the_person_or_a_status_without_a_question_ends_it() {
        let stands = |said: (&str, &str)| after_all(&mut Reports::default(), &[AWAITING, said]).is_some();
        assert!(!stands(("user", "Yes, ship it.")));
        assert!(!stands(("assistant", "STATUS: WORKING")));
        assert!(!stands(("assistant", "`STATUS: SESSION COMPLETE`")));
        assert!(stands(("assistant", "A helper finished; nothing new.")));
        assert!(stands(("user", "[Tonarius notice, not typed by the user] Your helper \"tests\" finished its turn.")));
        assert!(stands(("user", "[From session 5f0c via Tonarius] The build is green.")));
        assert!(!stands(("user", "[From session notes] what does this mean?")));
        let working = Message { final_answer: false, ..message("assistant", "STATUS: WORKING") };
        let mut asked = Reports::default();
        after_all(&mut asked, &[AWAITING]);
        asked.take(&working, &texts());
        assert!(asked.shown().is_some(), "a message along the way is no answer");
    }

    #[test]
    fn a_question_cleared_by_hand_stays_so_until_there_is_news() {
        let mut asked = Reports::default();
        after_all(&mut asked, &[WORKING_1]);
        asked.cleared = true;
        assert!(after_all(&mut asked, &[WORKING_1]).is_none(), "the same question in the next report");
        assert!(after_all(&mut asked, &[WORKING_2]).is_some());
        asked.cleared = true;
        assert!(after_all(&mut asked, &[AWAITING]).is_some());
    }

    struct Transcript(PathBuf, Provider);

    impl Transcript {
        fn new(name: &str, provider: Provider) -> Self {
            let dir = std::env::temp_dir();
            #[cfg(unix)]
            let dir = dir.canonicalize().unwrap_or(dir);
            let path = dir.join(format!("tonarius-question-{name}-{}.jsonl", std::process::id()));
            std::fs::write(&path, "").unwrap();
            Self(path, provider)
        }

        /// One line of the CLI's own, as each writes it.
        fn say(&self, role: &str, text: &str) {
            let lines = match (self.1, role) {
                (Provider::Claude, "user") => vec![json!({ "type": "user", "message": { "role": "user", "content": text } })],
                (Provider::Claude, _) => vec![json!({
                    "type": "assistant",
                    "message": { "role": "assistant", "stop_reason": "end_turn", "content": [{ "type": "text", "text": text }] },
                })],
                (Provider::Codex, "user") => vec![
                    json!({ "type": "event_msg", "payload": { "type": "task_started" } }),
                    json!({ "type": "response_item", "payload": { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": text }] } }),
                ],
                (Provider::Codex, _) => vec![
                    json!({ "type": "response_item", "payload": { "type": "message", "role": "assistant", "phase": "final_answer", "content": [{ "type": "output_text", "text": text }] } }),
                    json!({ "type": "event_msg", "payload": { "type": "task_complete", "last_agent_message": text } }),
                ],
            };
            for line in lines {
                self.line(&line);
            }
        }

        fn line(&self, line: &serde_json::Value) {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new().append(true).open(&self.0).unwrap();
            writeln!(file, "{line}").unwrap();
        }

        fn look(&self, asked: &mut Reports, resumed: bool) -> Option<Question> {
            asked.read_on(&self.0, self.1, resumed, copied_on(&self.0, self.1, &asked.transcript), &texts());
            asked.shown()
        }
    }

    impl Drop for Transcript {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// An answer to a report goes on into a fork or a copy of its conversation,
    /// and into no other one.
    #[test]
    fn a_conversation_answers_for_those_it_goes_on_from() {
        let own = |t: &Transcript| conversation_of(t.1, &t.0).unwrap();
        for provider in [Provider::Claude, Provider::Codex] {
            let (one, two) =
                (Transcript::new(&format!("holds-{provider:?}"), provider), Transcript::new(&format!("other-{provider:?}"), provider));
            let mut asked = Reports::default();
            one.say("assistant", "Which one?\n\n`STATUS: WORKING · QUESTIONS: 1`");
            one.look(&mut asked, false);
            assert_eq!(asked.holds, [own(&one)]);
            // Ties from before they were kept.
            asked.holds.clear();
            one.look(&mut asked, false);
            assert_eq!(asked.holds, [own(&one)]);
            two.say("user", "Something else.");
            two.look(&mut asked, false);
            assert_eq!(asked.holds, [own(&two)], "{provider:?}");
        }
        let mut asked = Reports::default();
        for n in 0..HOLDS_MOST + 5 {
            asked.hold(Path::new(&format!("/o/{n}.jsonl")), Provider::Claude);
        }
        assert_eq!(asked.holds.len(), HOLDS_MOST);
        assert_eq!(asked.holds.last(), conversation_of(Provider::Claude, Path::new(&format!("/o/{}.jsonl", HOLDS_MOST + 4))).as_ref());
    }

    #[test]
    fn both_clis_transcripts_are_read_on_as_they_grow() {
        for provider in [Provider::Claude, Provider::Codex] {
            let t = Transcript::new(&format!("grow-{provider:?}"), provider);
            let mut asked = Reports::default();
            assert_eq!(t.look(&mut asked, false), None);
            t.say("user", "Go on.");
            t.say("assistant", "Which one?\n\n`STATUS: WORKING · QUESTIONS: 1`");
            let first = t.look(&mut asked, false).unwrap();
            assert_eq!((first.count, first.goes_on, first.tell.is_empty()), (1, true, false), "{provider:?}");
            assert_eq!(t.look(&mut asked, false), Some(first.clone()), "nothing new");
            t.say("user", "[Tonarius notice, not typed by the user] Your helper finished its turn.");
            t.say("assistant", "STATUS: AWAITING OPERATOR");
            let waits = t.look(&mut asked, false).unwrap();
            assert_eq!((waits.count, waits.goes_on), (0, false));
            assert_ne!(waits.tell, first.tell);
            t.say("user", "The first.");
            assert_eq!(t.look(&mut asked, false), None, "{provider:?}");
        }
    }

    #[test]
    fn report_question_sources_survive_silence_interruption_and_restart_on_both_clis() {
        let report = "\r\n## QUESTIONS\r\n1. Which color?  \r\nSTATUS: AWAITING OPERATOR · QUESTIONS: 1\r\n";
        for provider in [Provider::Claude, Provider::Codex] {
            let t = Transcript::new(&format!("report-source-{provider:?}"), provider);
            t.say("user", "Go on.");
            let cursor = std::fs::metadata(&t.0).unwrap().len();
            t.say("assistant", report);
            let mut asked = Reports::default();
            let badge = t.look(&mut asked, true).unwrap();
            let source = asked.source.clone().unwrap();
            assert_eq!(source.record.start, cursor);
            assert_eq!(source.read().as_deref(), Some(report));

            t.say("assistant", "The checks are complete.");
            match provider {
                Provider::Claude => t.line(&json!({
                    "type": "assistant", "message": { "role": "assistant", "stop_reason": "max_tokens",
                    "content": [{ "type": "text", "text": "Interrupted\nSTATUS: AWAITING OPERATOR" }] },
                })),
                Provider::Codex => {
                    t.line(&json!({ "type": "event_msg", "payload": { "type": "task_started" } }));
                    t.line(&json!({ "type": "response_item", "payload": {
                        "type": "message", "role": "assistant", "phase": "commentary",
                        "content": [{ "type": "output_text", "text": "Interrupted\nSTATUS: AWAITING OPERATOR" }],
                    }}));
                    t.line(&json!({ "type": "event_msg", "payload": { "type": "turn_aborted" } }));
                }
            }
            assert_eq!(t.look(&mut asked, false), Some(badge.clone()));
            let mut resumed: Reports = serde_json::from_value(serde_json::to_value(&asked).unwrap()).unwrap();
            resumed.read = resumed.from;
            assert_eq!(t.look(&mut resumed, true), Some(badge.clone()));
            assert_eq!(resumed.source, Some(source.clone()));

            let snapshot = ReportSnapshot { badge: source.clone(), count: badge.count, section: resumed.section };
            let reply = snapshot.questions(badge.key.clone(), &ReportQuestionHeading::default(), &texts()).unwrap();
            let wire = serde_json::to_value(&reply).unwrap();
            assert!(tonarius_window::guest_wire::valid_reply(tonarius_window::cmd::REPORT_QUESTIONS, &wire));
            let ReportQuestions::Available { source: identity, text, items, .. } = reply else { panic!("report missing") };
            assert_eq!(identity.key, badge.key);
            assert_eq!(identity.cursor, cursor);
            assert_eq!(identity.digest, digest(report));
            assert_eq!(text, report);
            assert_eq!(items[0].text, "1. Which color?  \r\n");

            let bytes = std::fs::read_to_string(&t.0).unwrap().replace("Which color?", "Which label?");
            std::fs::write(&t.0, bytes).unwrap();
            assert_eq!(source.read(), None, "replacement at the same place");
            std::fs::remove_file(&t.0).unwrap();
            assert_eq!(source.read(), None, "missing transcript");
        }
    }

    #[test]
    fn report_question_short_updates_reuse_the_last_section_until_the_person_writes() {
        let t = Transcript::new("earlier-report", Provider::Claude);
        let questions = "## QUESTIONS\n1. Which color?\n2. Which label?\nSTATUS: WORKING · QUESTIONS: 2";
        t.say("assistant", questions);
        let chats = Mutex::new(BTreeMap::from([("report-chat".into(), Reports::default())]));
        let registry = Mutex::new(Registry::default());
        let look = || t.look(chats.lock().unwrap().get_mut("report-chat").unwrap(), false).unwrap();
        let ask = |key: &str, heading: &ReportQuestionHeading| {
            shown_report(&chats, &registry, "report-chat", key, Some(heading)).unwrap().questions(key.into(), heading, &texts()).unwrap()
        };
        let first = look();
        t.say("assistant", "Question 1 still stands.\nSTATUS: WORKING · QUESTIONS: 1");
        let latest = look();
        assert_ne!(first.key, latest.key);
        let ReportQuestions::Available { source, items, from_badge, .. } = ask(&latest.key, &ReportQuestionHeading::default()) else {
            panic!("earlier report missing");
        };
        assert!(!from_badge);
        assert_eq!(source.key, latest.key);
        assert_eq!(source.digest, digest(questions));
        assert_eq!(items.len(), 2, "the count belongs to the report supplying the section");

        let decisions = ReportQuestionHeading::try_from("DECISIONS".to_string()).unwrap();
        assert!(matches!(ask(&latest.key, &decisions), ReportQuestions::Available { from_badge: false, .. }));
        {
            let mut chats = chats.lock().unwrap();
            let mut saved: Reports = serde_json::from_value(serde_json::to_value(&chats["report-chat"]).unwrap()).unwrap();
            saved.read = saved.from;
            assert_eq!(saved.heading.as_str(), "DECISIONS");
            assert_eq!(saved.section.as_ref().unwrap().heading.as_str(), "QUESTIONS");
            chats.insert("report-chat".into(), saved);
        }
        let decisions_report = "## DECISIONS\n- Which title?\n";
        t.say("assistant", decisions_report);
        assert_eq!(look(), latest, "a section without a status leaves the badge alone");
        t.say("assistant", "One decision stands.\nSTATUS: WORKING · QUESTIONS: 1");
        let ReportQuestions::Available { text, from_badge, .. } = ask(&look().key, &decisions) else { panic!("decision report missing") };
        assert_eq!(text, decisions_report);
        assert!(!from_badge);

        t.say("user", "Use the short title.");
        t.say("assistant", "I have one question.\nSTATUS: WORKING · QUESTIONS: 1");
        let ReportQuestions::Available { kind, from_badge, .. } = ask(&look().key, &decisions) else { panic!("latest report missing") };
        assert_eq!(kind, ReportQuestionKind::Tail);
        assert!(from_badge);
    }

    #[test]
    fn report_question_settled_clears_the_older_section_and_records_no_replacement() {
        for (case, settled) in
            [("status", "STATUS: WORKING · QUESTIONS: 0"), ("section", "## QUESTIONS\n- This is settled.\nSTATUS: WORKING · QUESTIONS: 0")]
        {
            let t = Transcript::new(&format!("settled-section-{case}"), Provider::Claude);
            let mut reports = Reports::default();
            t.say("assistant", "## QUESTIONS\n- Which color?\nSTATUS: WORKING · QUESTIONS: 1");
            assert!(t.look(&mut reports, false).is_some());
            assert!(reports.section.is_some());
            t.say("assistant", settled);
            assert_eq!(t.look(&mut reports, false), None);
            assert!(reports.section.is_none(), "{case}");
        }
    }

    #[test]
    fn report_question_older_section_requires_an_absent_heading_and_a_supported_count() {
        let counted = "## QUESTIONS\n1. Which color?\n2. Which label?\nSTATUS: WORKING · QUESTIONS: 2";
        let uncounted = "## QUESTIONS\n- Which color?\n- Which label?";
        for (i, (earlier, latest, reuse)) in [
            (counted, "One stands.\nSTATUS: WORKING · QUESTIONS: 1", true),
            (uncounted, "Both stand.\nSTATUS: WORKING · QUESTIONS: 2", true),
            (counted, "Which size?\nSTATUS: AWAITING OPERATOR", false),
            (counted, "Three stand.\nSTATUS: WORKING · QUESTIONS: 3", false),
            (uncounted, "Three stand.\nSTATUS: WORKING · QUESTIONS: 3", false),
            ("## QUESTIONS\nWhich color?\n", "One stands.\nSTATUS: WORKING · QUESTIONS: 1", false),
            (counted, "## QUESTIONS\nWhich one?\n**Questions**\nAny more?\nSTATUS: WORKING · QUESTIONS: 1", false),
        ]
        .into_iter()
        .enumerate()
        {
            let t = Transcript::new(&format!("section-count-{i}"), Provider::Claude);
            let mut reports = Reports::default();
            t.say("assistant", earlier);
            t.look(&mut reports, false);
            assert!(reports.section.is_some());
            t.say("assistant", latest);
            let badge = t.look(&mut reports, false).unwrap();
            let snapshot = ReportSnapshot { badge: reports.source.unwrap(), count: badge.count, section: reports.section };
            let reply = snapshot.questions(badge.key, &ReportQuestionHeading::default(), &texts()).unwrap();
            let ReportQuestions::Available { text, kind, from_badge, .. } = reply else { panic!("report missing") };
            assert_eq!(!from_badge, reuse, "{latest:?}");
            assert_eq!(text, if reuse { earlier } else { latest });
            assert_eq!(kind, if reuse { ReportQuestionKind::List } else { ReportQuestionKind::Tail });
        }
    }

    #[test]
    fn report_question_unreadable_older_section_falls_back_to_the_badge_report() {
        let earlier = Transcript::new("missing-earlier-section", Provider::Claude);
        earlier.say("assistant", "## QUESTIONS\n- Which color?\nSTATUS: WORKING · QUESTIONS: 1");
        let mut reports = Reports::default();
        earlier.look(&mut reports, false).unwrap();
        let section = reports.section.take();
        drop(earlier);

        let badge_report = "One stands.\nSTATUS: WORKING · QUESTIONS: 1";
        let latest = Transcript::new("present-badge-report", Provider::Claude);
        latest.say("assistant", badge_report);
        let badge = latest.look(&mut reports, false).unwrap();
        let snapshot = ReportSnapshot { badge: reports.source.unwrap(), count: badge.count, section };
        let reply = snapshot.questions(badge.key, &ReportQuestionHeading::default(), &texts()).unwrap();
        let ReportQuestions::Available { text, kind, from_badge, .. } = reply else { panic!("badge report missing") };
        assert_eq!(text, badge_report);
        assert_eq!(kind, ReportQuestionKind::Tail);
        assert!(from_badge);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn report_question_source_reads_through_linked_cli_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let actual = root.join("actual-projects");
        std::fs::create_dir(&actual).unwrap();
        let account = root.join("account");
        std::fs::create_dir(&account).unwrap();
        let link_dir = |link: &Path, target: &Path| {
            #[cfg(unix)]
            std::os::unix::fs::symlink(target, link).unwrap();
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let result = std::process::Command::new("cmd")
                    .args(["/d", "/c", "mklink", "/J"])
                    .arg(link)
                    .arg(target)
                    .creation_flags(0x0800_0000)
                    .output()
                    .unwrap();
                assert!(result.status.success());
            }
        };
        link_dir(&account.join("projects"), &actual);
        let linked_account = root.join("linked-account");
        link_dir(&linked_account, &account);
        let transcript = Transcript(actual.join("conversation.jsonl"), Provider::Claude);
        std::fs::write(&transcript.0, "").unwrap();
        let report = "## QUESTIONS\n- Which color?\nSTATUS: AWAITING OPERATOR";
        transcript.say("assistant", report);
        let end = std::fs::metadata(&transcript.0).unwrap().len();
        for account in [account, linked_account] {
            let path = account.join("projects").join("conversation.jsonl");
            let source = Source::new(&path, Provider::Claude, Record { start: 0, end }, report).unwrap();
            assert_eq!(source.read().as_deref(), Some(report));
        }
    }

    #[test]
    fn report_question_source_uses_codex_completion_and_recovers_original_response_spacing() {
        let t = Transcript::new("report-source-completion", Provider::Codex);
        let mut asked = Reports::default();
        let report = "## QUESTIONS\n- Which one?\nSTATUS: AWAITING OPERATOR\n ";
        let response = json!({ "type": "response_item", "payload": {
            "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": report }],
        }});
        let completed = |text: &str| json!({ "type": "event_msg", "payload": { "type": "task_complete", "last_agent_message": text } });
        t.say("user", "Go on.");
        t.line(&response);
        // When the response is included, use its exact text. The completion
        // may quote it without its trailing whitespace.
        t.line(&completed(report.trim()));
        assert!(t.look(&mut asked, false).is_some());
        assert_eq!(asked.source.as_ref().unwrap().read().as_deref(), Some(report));

        t.say("user", "Again.");
        t.line(&response);
        assert_eq!(t.look(&mut asked, false), None);
        let cursor = std::fs::metadata(&t.0).unwrap().len();
        t.line(&completed(report));
        assert!(t.look(&mut asked, false).is_some());
        let source = asked.source.unwrap();
        assert_eq!(source.record.start, cursor, "the completion carried the report");
        assert_eq!(source.read().as_deref(), Some(report));
    }

    #[test]
    fn report_question_source_follows_a_claude_copy_with_the_same_identity() {
        let report = "## QUESTIONS\n- Which one?\nSTATUS: AWAITING OPERATOR";
        let line = json!({
            "type": "assistant", "uuid": "0cafe628-0000-4000-8000-000000000003",
            "message": { "role": "assistant", "stop_reason": "end_turn", "content": [{ "type": "text", "text": report }] },
        });
        let original = Transcript::new("report-source-original", Provider::Claude);
        original.line(&line);
        let mut asked = Reports::default();
        let badge = original.look(&mut asked, false).unwrap();
        let source = asked.source.clone().unwrap();
        let copy = Transcript::new("report-source-copied", Provider::Claude);
        copy.line(&json!({ "type": "file-history-snapshot" }));
        copy.line(&line);
        copy.say("assistant", "The checks are complete.");
        assert_eq!(copy.look(&mut asked, true), Some(badge));
        let copied = asked.source.unwrap();
        assert_ne!(copied.record.start, source.record.start);
        assert_eq!((&copied.conversation, copied.cursor), (&source.conversation, source.cursor));
        drop(original);
        assert_eq!(copied.read().as_deref(), Some(report));
    }

    /// The core after this one shows what stood, cleared what was, and calls
    /// nobody again.
    #[test]
    fn a_question_outlives_the_core_without_being_told_again() {
        for provider in [Provider::Claude, Provider::Codex] {
            let t = Transcript::new(&format!("restart-{provider:?}"), provider);
            let mut asked = Reports::default();
            t.say("user", "Go on.");
            t.say("assistant", "STATUS: WORKING · QUESTIONS: 1");
            let stood = t.look(&mut asked, false).unwrap();
            t.say("assistant", "No status here.");
            t.look(&mut asked, false);
            let restarted = |asked: &Reports| {
                let mut next: Reports = serde_json::from_value(serde_json::to_value(asked).unwrap()).unwrap();
                next.read = next.from;
                next
            };
            let mut next = restarted(&asked);
            assert_eq!(t.look(&mut next, true), Some(stood.clone()), "{provider:?}");
            t.say("assistant", "STATUS: WORKING · QUESTIONS: 1");
            assert_eq!(t.look(&mut next, true).unwrap().tell, stood.tell);
            next.cleared = true;
            assert_eq!(t.look(&mut restarted(&next), true), None);
        }
    }

    /// The command and skill lines as Claude Code 2.1.358 writes them, and a
    /// subagent's message taken into the turn under way, as 2.1.357 does.
    #[test]
    fn a_skill_is_the_persons_word_and_another_sessions_message_is_not() {
        let stands = |line: serde_json::Value| {
            let t = Transcript::new("line", Provider::Claude);
            t.say("assistant", "STATUS: AWAITING OPERATOR");
            t.line(&line);
            t.look(&mut Reports::default(), false).is_some()
        };
        let user = |content: &str| json!({ "type": "user", "origin": { "kind": "human" }, "turnOrigin": "human", "message": { "role": "user", "content": content } });
        assert!(!stands(user(
            "<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>the first</command-args>"
        )));
        assert!(stands(user(
            "<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args></command-args>"
        )));
        assert!(stands(user("<local-command-stdout>Set model to Opus</local-command-stdout>")));
        let mut scheduled = user("<command-message>review</command-message>\n<command-name>/review</command-name>");
        (scheduled["origin"], scheduled["turnOrigin"]) = (serde_json::Value::Null, "scheduled".into());
        assert!(stands(scheduled), "a schedule gave it");
        let queued = |origin: serde_json::Value, prompt: &str| json!({ "type": "attachment", "attachment": { "type": "queued_command", "prompt": prompt, "origin": origin } });
        assert!(stands(queued(json!({ "kind": "peer", "from": "tests" }), "<agent-message from=\"tests\">\nAll green.\n</agent-message>")));
        assert!(!stands(queued(json!({ "kind": "human" }), "Ship it.")));
        // With no word of where it came from, the tag tells.
        let bare_line = |content: &str| json!({ "type": "user", "message": { "role": "user", "content": content } });
        assert!(stands(bare_line("<cross-session-message from=\"a\">\nDone.\n</cross-session-message>")));
        assert!(stands(bare_line("<teammate-message teammate_id=\"a\">\nDone.\n</teammate-message>")));
        assert!(!stands(user("<agent-message> is what I saw, why?")), "the person's own, by its origin");
    }

    /// Codex writes a skill as the words typed, and its text after them.
    #[test]
    fn a_skill_ends_the_question_in_codex() {
        let t = Transcript::new("skill", Provider::Codex);
        t.say("assistant", "STATUS: AWAITING OPERATOR");
        let mut asked = Reports::default();
        assert!(t.look(&mut asked, false).is_some());
        t.say("user", "$review the first");
        t.say("user", "<skill>\n<name>review</name>\n</skill>");
        assert_eq!(t.look(&mut asked, false), None);
    }

    /// A look between a Codex message with no `phase` and the end of its turn:
    /// the turn's end makes it the answer, once.
    #[test]
    fn a_codex_answer_read_before_its_turn_ended_is_taken_when_it_does() {
        let t = Transcript::new("race", Provider::Codex);
        let said = "Which one?\n\nSTATUS: AWAITING OPERATOR";
        let message = |phase: Option<&str>| {
            let mut payload = json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": said }] });
            if let Some(phase) = phase {
                payload["phase"] = phase.into();
            }
            json!({ "type": "response_item", "payload": payload })
        };
        let end = json!({ "type": "event_msg", "payload": { "type": "task_complete", "last_agent_message": said } });
        t.say("user", "Go on.");
        let mut asked = Reports::default();
        t.line(&message(None));
        assert_eq!(t.look(&mut asked, false), None, "no word that it is the answer");
        t.line(&end);
        let first = t.look(&mut asked, false).expect("its turn ended on it");
        t.say("user", "Again.");
        t.line(&message(Some("final_answer")));
        let second = t.look(&mut asked, false).unwrap();
        assert_ne!(second.key, first.key);
        t.line(&end);
        assert_eq!(t.look(&mut asked, false), Some(second), "one report, not two");
    }

    /// Claude Code copies the conversation into the fork, each line marked;
    /// Codex names the one it left and copies nothing (0.180.0).
    #[test]
    fn a_fork_keeps_the_question_and_tells_nothing_again() {
        for provider in [Provider::Claude, Provider::Codex] {
            let t = Transcript::new(&format!("forked-{provider:?}"), provider);
            let mut asked = Reports::default();
            t.say("user", "Go on.");
            t.say("assistant", "STATUS: AWAITING OPERATOR");
            let stood = t.look(&mut asked, false).unwrap();
            // A file made in the same tick is no newer one.
            std::thread::sleep(Duration::from_millis(30));
            let fork = Transcript::new(&format!("fork-{provider:?}"), provider);
            let left = t.0.file_stem().unwrap().to_str().unwrap();
            match provider {
                Provider::Claude => fork.line(&json!({
                    "type": "assistant", "forkedFrom": { "sessionId": left, "messageUuid": "m" },
                    "message": { "role": "assistant", "stop_reason": "end_turn", "content": [{ "type": "text", "text": "STATUS: AWAITING OPERATOR" }] },
                })),
                Provider::Codex => fork.line(&json!({ "type": "session_meta", "payload": { "id": "f", "forked_from_id": left, "history_mode": "paginated" } })),
            }
            assert_eq!(fork.look(&mut asked, false), Some(stood.clone()), "{provider:?}");
            fork.say("assistant", "STATUS: AWAITING OPERATOR");
            assert_ne!(fork.look(&mut asked, false).unwrap().tell, stood.tell, "a report of its own");
            fork.say("user", "The first.");
            assert_eq!(fork.look(&mut asked, false), None);
        }
        // Claude Code's daemon copies it all with no mark but the lines' ids: it
        // is the same conversation, and one put away stays so.
        let line = |n: u32, text: &str| {
            json!({
                "type": "assistant", "uuid": format!("0cafe628-0000-4000-8000-{n:012}"),
                "message": { "role": "assistant", "stop_reason": "end_turn", "content": [{ "type": "text", "text": text }] },
            })
        };
        let t = Transcript::new("parked", Provider::Claude);
        let mut asked = Reports::default();
        t.line(&line(1, "STATUS: AWAITING OPERATOR"));
        let stood = t.look(&mut asked, false).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let copy = Transcript::new("parked-copy", Provider::Claude);
        copy.line(&line(1, "STATUS: AWAITING OPERATOR"));
        let mut put_away = asked.clone();
        put_away.cleared = true;
        assert_eq!(copy.look(&mut put_away, false), None);
        assert_eq!(copy.look(&mut asked, false), Some(stood.clone()));
        copy.line(&line(2, "STATUS: AWAITING OPERATOR"));
        assert_ne!(copy.look(&mut asked, false).unwrap().tell, stood.tell, "a report of its own");
        // An older Codex copied it all, with no mark: shown, and told by nobody.
        let t = Transcript::new("copied", Provider::Codex);
        let mut asked = Reports::default();
        t.say("assistant", "STATUS: AWAITING OPERATOR");
        t.look(&mut asked, false);
        let fork = Transcript::new("copy", Provider::Codex);
        let left = t.0.file_stem().unwrap().to_str().unwrap();
        fork.line(&json!({ "type": "session_meta", "payload": { "id": "f", "forked_from_id": left } }));
        fork.say("assistant", "STATUS: AWAITING OPERATOR");
        assert_eq!(fork.look(&mut asked, false).map(|q| q.tell), Some(String::new()));
    }

    #[test]
    fn what_was_asked_before_tonarius_looked_is_shown_and_not_told() {
        let t = Transcript::new("history", Provider::Claude);
        t.say("user", "Go on.");
        t.say("assistant", "STATUS: AWAITING OPERATOR");
        let mut asked = Reports::default();
        assert_eq!(t.look(&mut asked, true).map(|q| q.tell), Some(String::new()));
        t.say("assistant", "STATUS: AWAITING OPERATOR");
        assert!(!t.look(&mut asked, true).unwrap().tell.is_empty());
    }

    /// A live chat of the person's, a helper beside it, and the setting.
    #[test]
    fn only_a_persons_chat_asks_and_only_while_the_setting_is_on() {
        let (chat, helper) = ("question-chat", "question-helper");
        let on = WaitingTexts::default();
        let register = |id: &str, parent: Option<&str>| {
            crate::agents::register(id, Provider::Claude, "C:/p", "C:/acc/anthropic/one", parent, false, json!({}));
        };
        register(chat, None);
        register(helper, Some(chat));
        let terminals = [chat, helper].map(|id| crate::pty::notice_terminal(id, Provider::Claude, false));
        let transcripts = [chat, helper].map(|id| Transcript::new(id, Provider::Claude));
        for (id, t) in [chat, helper].into_iter().zip(&transcripts) {
            t.say("assistant", "STATUS: AWAITING OPERATOR");
            crate::agents::read::transcripts().lock().unwrap().insert(id.into(), t.0.clone());
        }
        assert_eq!(question_by(helper, &on), None, "its parent answers");
        let asks = question_by(chat, &on).expect("asks");
        clear_question(chat.into(), "another".into());
        assert_eq!(question_by(chat, &on), Some(asks.clone()), "not the report the person saw");
        clear_question(chat.into(), asks.key);
        assert_eq!(question_by(chat, &on), None);
        transcripts[0].say("assistant", "STATUS: AWAITING OPERATOR");
        assert!(question_by(chat, &on).is_some());
        assert!(saved_questions().contains_key(chat));

        let off = WaitingTexts { on: false, ..on.clone() };
        assert_eq!(question_by(chat, &off), None);
        transcripts[0].say("assistant", "STATUS: AWAITING OPERATOR");
        assert_eq!(question_by(chat, &off), None);
        assert_eq!(question_by(chat, &on), None, "what came while it was off is past");

        // Its CLI ends: what it asked stands, also in a core that has not run
        // the chat, until the person answers it somewhere.
        transcripts[0].say("assistant", "STATUS: AWAITING OPERATOR");
        let asks = question_by(chat, &on).expect("asks");
        drop(terminals);
        assert_eq!(question_by(chat, &on), Some(asks.clone()), "its CLI ended");
        let saved = serde_json::from_value(serde_json::to_value(saved_questions()).unwrap()).unwrap();
        crate::agents::forget(chat);
        assert_eq!(question_by(chat, &on), None);
        take_up_questions(saved);
        assert_eq!(question_by(chat, &on), Some(asks.clone()), "a core started since, the chat not opened in it");
        clear_question(chat.into(), asks.key);
        assert_eq!(question_by(chat, &on), None);
        transcripts[0].say("assistant", "STATUS: AWAITING OPERATOR");
        assert!(question_by(chat, &on).is_some(), "written as it ended, read after");
        transcripts[0].say("user", "The first.");
        assert_eq!(question_by(chat, &on), None);
        for id in [helper, chat] {
            crate::agents::forget(id);
        }
        assert!(!saved_questions().contains_key(chat));
    }

    /// Two chats in one folder, one gone on from an earlier session and yet to
    /// write its registry entry: the other's looks like its own by the folder.
    #[test]
    fn a_resumed_chat_does_not_go_by_another_chats_conversation() {
        let (id, on) = ("question-resumed", WaitingTexts::default());
        let account = std::env::temp_dir().join(format!("tonarius-question-account-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&account);
        std::fs::create_dir_all(account.join("sessions")).unwrap();
        let acct = account.to_string_lossy().into_owned();
        let cwd = if cfg!(windows) { "E:\\p" } else { "/p" };
        let of = |session: &str| {
            let path = crate::claude::session::transcript_file(&acct, cwd, session);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        };
        let (own, other) = (Transcript(of("own"), Provider::Claude), Transcript(of("other"), Provider::Claude));
        own.say("assistant", "STATUS: AWAITING OPERATOR");
        other.say("assistant", "STATUS: AWAITING OPERATOR · QUESTIONS: 7");
        let register = |session: &str| {
            let entry = json!({ "pid": std::process::id(), "sessionId": session, "cwd": cwd, "startedAt": u64::MAX, "entrypoint": "cli" });
            std::fs::write(account.join("sessions").join(format!("{session}.json")), entry.to_string()).unwrap();
        };
        crate::agents::register(id, Provider::Claude, cwd, &acct, None, false, json!({}));
        let terminal = crate::pty::notice_terminal(id, Provider::Claude, false);
        terminal.resumed("own", cwd, &acct);
        register("other");
        let seen = || transcript_seen(crate::pty::manager(), id).0;
        assert_eq!(seen().as_ref(), Some(&other.0), "by the folder");
        assert_eq!(question_by(id, &on), None, "with nothing of its own read yet");

        register("own");
        assert_eq!(seen().as_ref(), Some(&own.0));
        let asks = question_by(id, &on).expect("its own");
        assert_eq!(asks.count, 0);
        clear_question(id.into(), asks.key);
        std::fs::remove_file(account.join("sessions").join("own.json")).unwrap();
        assert_eq!(seen().as_ref(), Some(&other.0));
        assert_eq!(question_by(id, &on), None, "not the other's, and cleared as it was");
        register("own");
        assert_eq!(question_by(id, &on), None, "nor told again");
        drop(terminal);
        crate::agents::forget(id);
        let _ = std::fs::remove_dir_all(&account);
    }

    #[test]
    fn a_question_goes_with_its_transcript() {
        let t = Transcript::new("gone", Provider::Codex);
        t.say("assistant", "STATUS: AWAITING OPERATOR");
        let mut asked = Reports::default();
        assert!(t.look(&mut asked, false).is_some());
        asked.read_last(&texts());
        assert!(asked.shown().is_some());
        std::fs::remove_file(&t.0).unwrap();
        asked.read_last(&texts());
        assert_eq!(asked.shown(), None);
    }

    #[test]
    fn another_conversation_leaves_the_question_behind() {
        let (old, new) = (Transcript::new("old", Provider::Claude), Transcript::new("new", Provider::Claude));
        old.say("assistant", "STATUS: AWAITING OPERATOR");
        let mut asked = Reports::default();
        assert!(old.look(&mut asked, false).is_some());
        assert_eq!(new.look(&mut asked, false), None);
    }
}

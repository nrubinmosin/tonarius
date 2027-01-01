//! What only the operator can settle, put to them: a request in every window
//! linked to this core, with Allow, Deny and the time left, and a desktop
//! notification (docs/adr/0046-authority-is-one-bit.md).
//!
//! Whoever needs the answer waits here, on a thread of its own or the one its
//! MCP request already has, with no lock held, for `OPERATOR_WAIT`: no answer is
//! a no. While the person reads the request that time stands still, for as long
//! as `tonarius_window::reading` says. An answer names the request by an id nobody outside this
//! process and its windows was given, and counts once. Two that need the same
//! answer share one request (`About`).
//!
//! A request is shown whole or not at all: one too long for the window
//! (`too_long`), or whose reach is not known, is refused, as a yes to it would
//! be a yes to more than the person read.
//!
//! The limits below are this core's: a Docker environment has a core of its
//! own, with limits of its own, and the window queues what each sends
//! (dialogs/approval.rs `PER_TARGET`).

use serde::Serialize;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tonarius_window::reading::Clock;

/// How long the operator has to answer, but for the time they read it: what a
/// Library request gives them.
pub(crate) const OPERATOR_WAIT: Duration = tonarius_window::reading::UNREAD;

/// How many requests may be up at once in this core, of one session and in
/// all. More is a flood nobody reads, and each holds a thread.
pub(super) const PER_CALLER: usize = 4;
pub(super) const IN_ALL: usize = 16;

/// How often a wait looks whether its request still stands.
const LOOK: Duration = Duration::from_millis(500);

/// The event a request goes out in, and is taken back in.
pub(crate) const EVENT: &str = "helper-approval://ask";

/// The most a request may come to as it is sent, in bytes: what the window
/// takes (dialogs/approval.rs `TEXT_MAX`, which leaves room for the event
/// around it).
const WHOLE_MAX: usize = 192 * 1024;
const NAME_MAX: usize = 256;

/// How long one that waits on another's request gives that one, once what it
/// was about is settled, to say how.
const SETTLING: Duration = Duration::from_secs(5);

/// A session as a request names it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(super) struct Named {
    id: String,
    name: String,
}

impl Named {
    pub(super) fn of(id: &str) -> Named {
        Named { id: cut(id, NAME_MAX), name: cut(&crate::agents::chat_name(id).unwrap_or_default(), NAME_MAX) }
    }
}

/// What the operator is asked, as the window shows it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Question {
    /// `spawn`: a helper that would run unrestricted. `answer`: a helper's
    /// permission its parent wants allowed. `settings`: a chat's changes to
    /// Tonarius's settings, `changes`, which alone say what a yes covers.
    pub(super) kind: &'static str,
    pub(super) session: Named,
    /// The mode the asking session runs in, and where that came from.
    pub(super) session_mode: String,
    /// The helper whose permission it is; none for one not started yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) helper: Option<Named>,
    pub(super) provider: &'static str,
    /// The mode asked for, or the tool the permission is for.
    pub(super) asks: String,
    /// All that a yes covers, as the CLI or the spawn has it.
    pub(super) details: Vec<Detail>,
    /// How long it covers that.
    pub(super) reach: Reach,
    /// Where that came from.
    pub(super) from: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) folder: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) changes: Vec<Wanted>,
}

/// One change of `settings`, in Tonarius's words but for the names in it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// The setting as the window calls it, and whose it is: an account's or a
    /// skill's name.
    pub(crate) setting: &'static str,
    pub(crate) item: Option<String>,
    /// It lets somebody do or get more than now.
    pub(crate) gives: bool,
    pub(crate) was: Said,
    pub(crate) value: Said,
    /// Who gets it that does not now, and who no longer will.
    pub(crate) adds: Vec<Entry>,
    pub(crate) drops: Vec<Entry>,
    /// What a yes lets happen, where it `gives`.
    pub(crate) lets: Option<String>,
    /// Where it holds.
    pub(crate) place: &'static str,
}

/// One of a list: Tonarius's words, or a name somebody else chose, which the
/// window draws in a box of its own, with what Tonarius says before it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Entry {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) words: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
}

impl Entry {
    pub(crate) fn words(words: impl Into<String>) -> Entry {
        Entry { words: words.into(), name: None }
    }

    pub(crate) fn name(name: impl Into<String>) -> Entry {
        Entry { words: String::new(), name: Some(name.into()) }
    }
}

/// A setting's value: Tonarius's words, or a list with names in it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub(crate) enum Said {
    Words(String),
    Entries(Vec<Entry>),
}

const SETTINGS: &str = "settings";

/// One thing a yes covers: an argument by its name, or a setting.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Detail {
    pub(crate) name: String,
    pub(crate) value: String,
}

impl Detail {
    pub(crate) fn new(name: impl Into<String>, value: impl Into<String>) -> Detail {
        Detail { name: name.into(), value: value.into() }
    }
}

/// How far a yes goes, which the dialog says in words and on its button.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Reach {
    /// The one call it was asked for.
    Once,
    /// Whatever the helper does with it in the rest of its turn.
    Turn,
    /// The helper is out of plan mode from then on.
    PlanOver,
    /// The helper, for as long as it stays under the session that asked.
    Helper,
    /// The settings asked for, until somebody sets them anew.
    Settings,
}

/// All that a yes covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Covers {
    pub(crate) details: Vec<Detail>,
    pub(crate) reach: Reach,
}

/// Why a request is too long to be shown.
const TOO_LONG: &str = "it is too long to show whole";

/// What a request is about, where more than one may need its answer: a
/// helper and its ask.
pub(super) type About = (String, String);

/// `text` whole, or its first `most` bytes and how much is missing.
fn cut(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let at = (0..=most).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
    format!("{}… [{} more characters not shown]", &text[..at], text[at..].chars().count())
}

struct Pending {
    id: String,
    about: Option<About>,
    question: Question,
    clock: Clock,
    verdict: Option<bool>,
    /// How it ended, once that has been acted on.
    outcome: Arc<OnceLock<Outcome>>,
}

/// How a request ended, and what came of acting on it.
pub(super) type Outcome = (Verdict, Result<(), String>);

/// The time of a request that was taken back while what it was about still
/// stood: it goes on from there if somebody else puts the same up.
struct LeftOff {
    about: About,
    clock: Clock,
    at: Instant,
}

fn left_off() -> std::sync::MutexGuard<'static, Vec<LeftOff>> {
    static LEFT_OFF: Mutex<Vec<LeftOff>> = Mutex::new(Vec::new());
    LEFT_OFF.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps `clock` for the next request `about` the same, for as long as a helper
/// may hold an ask.
fn leave_off(about: About, clock: Clock) {
    let mut all = left_off();
    all.retain(|l| l.about != about && l.at.elapsed() < crate::background::ASK_TIMEOUT);
    all.push(LeftOff { about, clock, at: Instant::now() });
}

/// The clock of a request put up now.
fn clock_for(about: Option<&About>) -> Clock {
    let now = Instant::now();
    let mut all = left_off();
    match all.iter().position(|l| Some(&l.about) == about) {
        Some(at) => {
            let before = all.swap_remove(at);
            before.clock.again(before.at, now)
        }
        None => Clock::new(now, wait_now()),
    }
}

fn pending() -> &'static (Mutex<Vec<Pending>>, Condvar) {
    static PENDING: OnceLock<(Mutex<Vec<Pending>>, Condvar)> = OnceLock::new();
    PENDING.get_or_init(Default::default)
}

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Allowed,
    Denied,
    NoAnswer,
    /// What it was about is no longer so, or its caller is gone.
    Withdrawn,
    /// Neither a yes nor a no to what was asked: what came of it is told in the
    /// tool's own words. An edit of the Library that was decided the other way, or
    /// not yet.
    Otherwise,
    /// Too many are up already: it was never shown.
    Full,
    /// The chat has one about settings up already: it was never shown.
    Another,
    /// All that a yes covers cannot be shown, and this is why: it was not
    /// shown.
    Unshown(&'static str),
}

impl Verdict {
    /// Why it is not a yes, a clause of its own.
    pub(crate) fn why(self) -> String {
        match self {
            Verdict::Allowed => "the operator allowed it".into(),
            Verdict::Denied => "the operator denied it".into(),
            Verdict::NoAnswer => "the operator was asked and did not answer in time, which counts as a no".into(),
            Verdict::Withdrawn => "the request to the operator was withdrawn: what it was about had changed".into(),
            Verdict::Otherwise => "the operator neither allowed nor denied it".into(),
            Verdict::Unshown(why) => format!("the operator was not asked, as they cannot be shown all that a yes would cover: {why}"),
            Verdict::Full => "too many requests wait for the operator already, so this one was not shown; try again later".into(),
            Verdict::Another => "another change of yours waits for the operator already, so this one was not shown".into(),
        }
    }
}

#[cfg(not(test))]
pub(crate) fn wait_now() -> Duration {
    OPERATOR_WAIT
}

#[cfg(test)]
thread_local! {
    /// A shorter wait, for the asking thread of a test alone.
    pub(crate) static WAIT_FOR_TEST: std::cell::Cell<Duration> = const { std::cell::Cell::new(OPERATOR_WAIT) };
}

#[cfg(test)]
pub(crate) fn wait_now() -> Duration {
    WAIT_FOR_TEST.get()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shown<'a> {
    id: &'a str,
    /// How long it is still open if nobody reads it, in milliseconds: the window's clock runs on
    /// from there, as a container's is not this PC's.
    #[serde(skip_serializing_if = "Option::is_none")]
    left_ms: Option<u64>,
    /// None: it is over, and its dialog goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<&'a Question>,
}

fn show(p: &Pending) {
    let left = p.clock.left(Instant::now()).as_millis() as u64;
    crate::emit::to_ui(EVENT, Shown { id: &p.id, left_ms: Some(left), question: Some(&p.question) });
}

/// Whether no window would take `question`: past `WHOLE_MAX`, or of more
/// parts than the link to a Docker environment passes on.
fn too_long(question: &Question) -> bool {
    let event = serde_json::json!(Shown { id: "", left_ms: Some(0), question: Some(question) });
    !tonarius_window::guest_wire::event_fits(&event) || serde_json::to_vec(question).map_or(true, |text| text.len() > WHOLE_MAX)
}

/// Takes a request back however its wait ends.
struct Up(String);

impl Drop for Up {
    fn drop(&mut self) {
        pending().0.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p.id != self.0);
        crate::emit::to_ui(EVENT, Shown { id: &self.0, left_ms: None, question: None });
    }
}

/// Puts `question` to the operator and waits for the answer. `still`: whether
/// what it is about stands, asked every `LOOK` with no lock held.
pub(super) fn ask(question: Question, still: &dyn Fn() -> bool) -> Verdict {
    let (of, kind) = (crate::agents::label(&question.session.id), question.kind);
    let (verdict, _) = settle(question, None, None, still, &|_| Ok(()));
    if verdict == Verdict::Full {
        crate::log::warn("agents", &format!("{of}: {kind} not put to the operator, too many wait already"));
    }
    verdict
}

/// Puts a chat's `changes` to the operator, and waits. `still`: whether they
/// stand as they are shown; that the chat is there and a person's, and what
/// vouches for it good, is looked at here.
pub(crate) fn ask_for_settings(caller: &str, changes: Vec<Wanted>, still: &dyn Fn() -> bool) -> Verdict {
    let mode = crate::agents::authority::mode_of_session(caller);
    let provider = crate::agents::provider_of(caller);
    let question = Question {
        kind: SETTINGS,
        session: Named::of(caller),
        session_mode: format!("{} ({})", mode.words, mode.from),
        helper: None,
        provider: provider.map_or("", |p| p.as_str()),
        asks: String::new(),
        details: Vec::new(),
        reach: Reach::Settings,
        from: String::new(),
        account: None,
        folder: None,
        changes,
    };
    ask(question, &|| crate::agents::still_persons_chat(caller) && still())
}

/// `ask`, for one request between all who need the answer `about` something:
/// the first puts it up and, once it has ended, acts on it with `act`, still
/// alone; whoever comes meanwhile waits for that and has the same outcome.
/// `ends`: when nobody waits for the answer any more, where that may come
/// before the operator's time is up. One of too many is the caller's to log,
/// as it may well ask again.
pub(super) fn settle(
    question: Question,
    about: Option<About>,
    ends: Option<Instant>,
    still: &dyn Fn() -> bool,
    act: &dyn Fn(Verdict) -> Result<(), String>,
) -> Outcome {
    let (of, kind) = (crate::agents::label(&question.session.id), question.kind);
    let (m, cv) = pending();
    if too_long(&question) {
        crate::log::warn("agents", &format!("{of}: {kind} not put to the operator, too long to show whole"));
        return (Verdict::Unshown(TOO_LONG), act(Verdict::Unshown(TOO_LONG)));
    }
    let outcome = Arc::new(OnceLock::new());
    let up = {
        let mut all = m.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(there) = all.iter().find(|p| about.is_some() && p.about == about).map(|p| p.outcome.clone()) {
            drop(all);
            return wait_on(&there, still);
        }
        let by_it = || all.iter().filter(|p| p.question.session.id == question.session.id);
        // Two lists of one chat would each be read beside the other's.
        if kind == SETTINGS && by_it().any(|p| p.question.kind == SETTINGS) {
            return (Verdict::Another, Ok(()));
        }
        let mine = by_it().count();
        if mine >= PER_CALLER || all.len() >= IN_ALL {
            return (Verdict::Full, Ok(()));
        }
        let id = crate::secret::random_hex(16);
        let clock = clock_for(about.as_ref());
        let clock = ends.map_or(clock, |ends| clock.by(ends));
        let p = Pending { id: id.clone(), about: about.clone(), question, clock, verdict: None, outcome: outcome.clone() };
        show(&p);
        all.push(p);
        Up(id)
    };
    crate::log::info("agents", &format!("{of}: {kind} put to the operator"));
    notify_without_window(kind);
    let verdict = loop {
        if !still() {
            break Verdict::Withdrawn;
        }
        let all = m.lock().unwrap_or_else(|e| e.into_inner());
        let Some(p) = all.iter().find(|p| p.id == up.0) else { break Verdict::Withdrawn };
        if let Some(allow) = p.verdict {
            break if allow { Verdict::Allowed } else { Verdict::Denied };
        }
        let left = p.clock.left(Instant::now());
        if left.is_zero() {
            break Verdict::NoAnswer;
        }
        drop(cv.wait_timeout(all, left.min(LOOK)));
    };
    // The yes may have waited out most of a `LOOK`: it is good for what stands
    // as it is acted on.
    let verdict = if verdict == Verdict::Allowed && !still() { Verdict::Withdrawn } else { verdict };
    if let (Verdict::Withdrawn, Some(about)) = (verdict, about) {
        let clock = m.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|p| p.id == up.0).map(|p| p.clock);
        if let Some(clock) = clock {
            leave_off(about, clock);
        }
    }
    crate::log::info("agents", &format!("{of}: {kind} put to the operator: {verdict:?}"));
    let ended = (verdict, act(verdict));
    let _ = outcome.set(ended.clone());
    ended
}

/// Waits for how another's request ends. `still` covers what that one is
/// about, which its end may settle before it is said.
fn wait_on(outcome: &Arc<OnceLock<Outcome>>, still: &dyn Fn() -> bool) -> Outcome {
    let (m, cv) = pending();
    let mut gone: Option<Instant> = None;
    loop {
        // Looked at first: it goes from the list once its outcome is set.
        let up = m.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|p| Arc::ptr_eq(&p.outcome, outcome));
        if let Some(ended) = outcome.get() {
            return ended.clone();
        }
        if !up || (!still() && gone.get_or_insert_with(Instant::now).elapsed() >= SETTLING) {
            return (Verdict::Withdrawn, Ok(()));
        }
        let all = m.lock().unwrap_or_else(|e| e.into_inner());
        drop(cv.wait_timeout(all, LOOK / 5));
    }
}

/// The operator's answer, from a window (`helper_approval_answer`). Refused
/// for a request that is over or answered.
pub(crate) fn answered(id: &str, allow: bool) -> Result<(), String> {
    let (m, cv) = pending();
    {
        let mut all = m.lock().unwrap_or_else(|e| e.into_inner());
        open_in(&mut all, id)?.verdict = Some(allow);
    }
    cv.notify_all();
    Ok(())
}

/// The request `id`, while it waits for its answer.
fn open_in<'a>(all: &'a mut [Pending], id: &str) -> Result<&'a mut Pending, String> {
    let now = Instant::now();
    let open = all.iter_mut().find(|p| p.id == id && p.verdict.is_none() && !p.clock.over(now));
    open.ok_or_else(|| "This request is no longer open.".into())
}

/// A window's word that the person reads request `id`
/// (`helper_approval_reading`): how long it is open if they do nothing more.
pub(crate) fn reading(id: &str) -> Result<Duration, String> {
    let mut all = pending().0.lock().unwrap_or_else(|e| e.into_inner());
    let open = open_in(&mut all, id)?;
    let now = Instant::now();
    open.clock.act(now);
    Ok(open.clock.left(now))
}

/// Shows what is open to a window that has just connected. The others have
/// it already, by its id.
pub(crate) fn show_open() {
    let all = pending().0.lock().unwrap_or_else(|e| e.into_inner());
    for p in all.iter().filter(|p| p.verdict.is_none()) {
        show(p);
    }
}

/// With no window process up nobody shows the notification a window would
/// (dialogs/approval.rs), so the core does. Its text is fixed: what an agent
/// wrote belongs in the dialog. A container's core has no desktop.
fn notify_without_window(kind: &str) {
    if cfg!(test) || crate::core_volume::root().is_some() || crate::coreproc::has_window() {
        return;
    }
    let (title, body) = tonarius_window::approval_words(kind == SETTINGS);
    let notice = crate::desktop::notify::Notice { title: title.into(), body: body.into(), ..Default::default() };
    if let Err(e) = crate::desktop::notify::show(notice) {
        crate::log::warn("agents", &format!("could not notify of a request to the operator: {e}"));
    }
}

/// The open requests of `session`, by id, as the window was sent them.
#[cfg(test)]
pub(crate) fn open_for_test(session: &str) -> Vec<(String, serde_json::Value)> {
    let all = pending().0.lock().unwrap();
    all.iter()
        .filter(|p| p.question.session.id == session && p.verdict.is_none())
        .map(|p| (p.id.clone(), serde_json::json!(p.question)))
        .collect()
}

/// A spawn's question of `session`.
#[cfg(test)]
pub(super) fn question_for_test(session: &str) -> Question {
    Question {
        kind: "spawn",
        session: Named { id: session.into(), name: String::new() },
        session_mode: "permissionMode auto".into(),
        helper: None,
        provider: "claude",
        asks: "permissionMode bypassPermissions".into(),
        from: "named in the spawn".into(),
        details: vec![Detail::new("prompt", "x".repeat(20_000))],
        reach: Reach::Helper,
        account: None,
        folder: None,
        changes: Vec::new(),
    }
}

/// Answers the next request of `session` as the operator would, from a thread
/// of its own: what it asked comes back.
#[cfg(test)]
pub(crate) fn operator_says(session: &'static str, allow: bool) -> std::thread::JoinHandle<serde_json::Value> {
    std::thread::spawn(move || {
        for _ in 0..1000 {
            if let Some((id, question)) = open_for_test(session).pop() {
                answered(&id, allow).unwrap();
                return question;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{session} never asked the operator");
    })
}

#[cfg(test)]
mod tests {
    use super::question_for_test as question;
    use super::*;
    use crate::agents::test_support::until;

    fn sent(id: &str) -> Vec<serde_json::Value> {
        crate::emit::sent_for_test(EVENT).into_iter().filter(|v| v["id"] == id).collect()
    }

    #[test]
    fn the_operators_answer_is_taken_once_and_its_dialog_goes() {
        for (session, allow, verdict) in [("op-yes", true, Verdict::Allowed), ("op-no", false, Verdict::Denied)] {
            let asked = std::thread::spawn(move || ask(question(session), &|| true));
            let id = up(session);
            assert!(answered("another", true).is_err(), "only by its own id");
            answered(&id, allow).unwrap();
            assert!(answered(&id, true).is_err(), "a second answer changes nothing");
            assert_eq!(asked.join().unwrap(), verdict);
            assert!(answered(&id, true).unwrap_err().contains("no longer open"));
            let sent = sent(&id);
            let up = &sent[0];
            assert!(up["leftMs"].as_u64().is_some_and(|ms| ms > 100_000 && ms <= 120_000), "{up}");
            assert_eq!(up["question"]["details"][0]["value"].as_str().unwrap().len(), 20_000, "whole");
            assert_eq!(sent.last().unwrap(), &serde_json::json!({ "id": id }), "taken back");
        }
    }

    #[test]
    fn no_answer_is_a_no_and_what_no_longer_stands_is_withdrawn() {
        WAIT_FOR_TEST.set(Duration::from_millis(30));
        let verdict = ask(question("op-late"), &|| true);
        assert_eq!(verdict, Verdict::NoAnswer);
        assert!(verdict.why().contains("did not answer in time"), "{}", verdict.why());
        assert!(open_for_test("op-late").is_empty());
        WAIT_FOR_TEST.set(OPERATOR_WAIT);
        assert_eq!(ask(question("op-gone"), &|| false), Verdict::Withdrawn);
        assert!(open_for_test("op-gone").is_empty());
    }

    /// The wait of the one that asks goes by it, not only the answer.
    #[test]
    fn a_request_outlasts_its_time_while_it_is_read_and_not_after() {
        let asked = std::thread::spawn(|| {
            WAIT_FOR_TEST.set(Duration::from_millis(1500));
            ask(question("op-read"), &|| true)
        });
        let id = up("op-read");
        let left = reading(&id).unwrap();
        assert!(
            left > tonarius_window::reading::IDLE && left <= tonarius_window::reading::IDLE + tonarius_window::reading::LEAST,
            "{left:?}"
        );
        std::thread::sleep(Duration::from_secs(2));
        assert!(!asked.is_finished(), "past the time it had");
        assert!(reading("another").is_err(), "only by its own id");
        answered(&id, true).unwrap();
        assert!(reading(&id).unwrap_err().contains("no longer open"), "answered");
        assert_eq!(asked.join().unwrap(), Verdict::Allowed);
        assert!(reading(&id).is_err(), "and gone");
    }

    fn up(session: &str) -> String {
        until("asked", || open_for_test(session).pop()).0
    }

    /// A request that went with its session's call and is put up by the ask's
    /// watcher: the person gets no new time, and no new end.
    #[test]
    fn a_request_put_up_again_goes_on_with_the_time_it_had() {
        let clock = |id: &str| pending().0.lock().unwrap().iter().find(|p| p.id == id).unwrap().clock;
        let put = |ask: &'static str, wait: u64, gone: Arc<std::sync::atomic::AtomicBool>| {
            std::thread::spawn(move || {
                WAIT_FOR_TEST.set(Duration::from_secs(wait));
                let still = || !gone.load(std::sync::atomic::Ordering::SeqCst);
                settle(question("op-again"), Some(("op-again-kid".into(), ask.into())), None, &still, &|_| Ok(())).0
            })
        };
        let taken_back = || Arc::new(std::sync::atomic::AtomicBool::new(false));
        let gone = taken_back();
        let first = put("a1", 60, gone.clone());
        let first_clock = clock(&up("op-again"));
        gone.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(first.join().unwrap(), Verdict::Withdrawn);

        // Another ask has all of its time.
        for (ask, most) in [("a2", 120), ("a1", 60)] {
            let gone = taken_back();
            let next = put(ask, 120, gone.clone());
            let id = up("op-again");
            let left = clock(&id).left(Instant::now()).as_secs();
            assert!(left <= most && left > most - 30, "{ask}: {left}");
            assert_eq!(clock(&id).end() == first_clock.end(), ask == "a1", "{ask}");
            answered(&id, false).unwrap();
            assert_eq!(next.join().unwrap(), Verdict::Denied);
        }
    }

    /// Two that need one answer are one request to the person, acted on once.
    #[test]
    fn who_needs_the_same_answer_shares_the_request() {
        use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
        let acted = Arc::new(AtomicU32::new(0));
        let about = || Some(("op-kid".to_string(), "a1".to_string()));
        let asked: Vec<_> = (0..2)
            .map(|_| {
                let acted = acted.clone();
                std::thread::spawn(move || {
                    settle(question("op-shared"), about(), None, &|| true, &|verdict| {
                        assert_eq!(verdict, Verdict::Allowed);
                        acted.fetch_add(1, SeqCst);
                        Err("said once".into())
                    })
                })
            })
            .collect();
        up("op-shared");
        std::thread::sleep(Duration::from_millis(100));
        let open = open_for_test("op-shared");
        assert_eq!(open.len(), 1);
        answered(&open[0].0, true).unwrap();
        for one in asked {
            assert_eq!(one.join().unwrap(), (Verdict::Allowed, Err("said once".into())));
        }
        assert_eq!(acted.load(SeqCst), 1);
    }

    #[test]
    fn what_cannot_be_shown_whole_is_not_shown() {
        let mut long = question("op-long");
        long.details[0].value = "x".repeat(WHOLE_MAX);
        assert_eq!(ask(long, &|| panic!("it waits for nothing")), Verdict::Unshown(TOO_LONG));
        // Short, and of more parts than the guest's link passes on.
        let mut many = question("op-long");
        many.details = vec![Detail::new("file", "a.rs"); 1000];
        assert_eq!(ask(many, &|| panic!("it waits for nothing")), Verdict::Unshown(TOO_LONG));
        assert!(open_for_test("op-long").is_empty());
    }

    #[test]
    fn one_session_cannot_flood_the_operator() {
        let gone = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let asks: Vec<_> = (0..PER_CALLER)
            .map(|_| {
                let gone = gone.clone();
                std::thread::spawn(move || ask(question("op-flood"), &|| !gone.load(std::sync::atomic::Ordering::SeqCst)))
            })
            .collect();
        until("all are up", || (open_for_test("op-flood").len() == PER_CALLER).then_some(()));
        assert_eq!(ask(question("op-flood"), &|| true), Verdict::Full);
        // A window that comes later is shown what is open.
        let (id, _) = open_for_test("op-flood").pop().unwrap();
        let before = sent(&id).len();
        show_open();
        assert_eq!(sent(&id).len(), before + 1);
        gone.store(true, std::sync::atomic::Ordering::SeqCst);
        for asked in asks {
            assert_eq!(asked.join().unwrap(), Verdict::Withdrawn);
        }
    }
}

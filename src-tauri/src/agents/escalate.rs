//! A helper's permission that no session above it may allow, put to the
//! operator (docs/adr/0046-authority-is-one-bit.md).
//!
//! Each permission a helper's CLI holds is watched from the moment it is held
//! (`watch`), so that it never waits on a session that cannot settle it. With
//! no live session above it that runs unrestricted and has heard of the ask,
//! the operator is asked at once, and their time starts then. One that has
//! (`told`: a notice that went in, or a `wait` that came back with it) has it
//! to itself for a while, a shorter one if it is in no turn, and is then taken
//! not to answer (`Times`). So has, briefly, one that is about to hear of it.
//!
//! However many sessions above have had it to themselves, and however often a
//! request for it was taken back and put up anew, the operator is asked while
//! the helper's CLI still waits for their whole time, and no request stays up
//! past that (`last_call`, `ends`).
//!
//! A session above that cannot allow may still say so (`answer_asking`): its
//! `allow` waits on the same request, and its `allow: false` settles the ask,
//! which takes the request back.

use crate::agents::ask::{state_of, Ask};
use crate::agents::authority;
use crate::agents::late::Ticket;
use crate::agents::operator::{self, Named, Question, Verdict};
use crate::agents::registry::{is_descendant, is_dev, parent_of, reg, Registry};
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

/// How long things may take before the operator is asked, or a helper told no.
#[derive(Clone, Copy)]
struct Times {
    /// A session that was told, and is in no turn.
    idle: Duration,
    /// One that was told, whatever it does.
    work: Duration,
    /// One the ask is on its way to: a `wait` it has out, a notice that is going
    /// in, or one due as it is in no turn.
    hear: Duration,
    /// An ask that finds the operator's requests full.
    room: Duration,
}

const TIMES: Times =
    Times { idle: Duration::from_secs(30), work: operator::OPERATOR_WAIT, hear: Duration::from_secs(12), room: operator::OPERATOR_WAIT };

/// How often a held ask is looked at.
const LOOK: Duration = Duration::from_millis(500);

/// How long before the helper's CLI is told that nobody answered the operator's
/// request for its ask is over: their yes has to get there.
const MARGIN: Duration = Duration::from_secs(5);

/// When a request for the permission `ask_id` of `id` has to be over; None if
/// it is no longer held.
fn ends(id: &str, ask_id: &str) -> Option<Instant> {
    crate::background::ask_until(id, ask_id).map(|until| until.checked_sub(MARGIN).unwrap_or(until))
}

/// Whether what is left of the helper's own wait is only the operator's time.
fn last_call(id: &str, ask_id: &str) -> bool {
    ends(id, ask_id).is_some_and(|ends| ends.saturating_duration_since(Instant::now()) <= operator::OPERATOR_WAIT + LOOK)
}

/// Session `key.0` has been told that helper `key.1` asks for the permission
/// `ask_id`. The first telling counts: the time it has runs from there. A notice
/// tells as it is taken for the session, also where it is queued behind a turn on
/// something else: nothing says for sure when that is read, and a request put up
/// meanwhile would be taken back a moment later. The cost is that behind a long
/// such turn the operator is asked up to `Times::work` later.
pub(super) fn told(r: &mut Registry, key: (String, String), ask_id: String) {
    if r.asks_told.get(&key).is_none_or(|(told, _)| *told != ask_id) {
        r.asks_told.insert(key, (ask_id, Instant::now()));
    }
}

/// A notice on its way into session `who` that tells of permissions its helpers
/// ask for. Its turn begins before the text is known to be in, and `told` comes
/// only then: until this is dropped the session is about to hear of them, at work
/// or not.
pub(super) struct Going(Vec<(String, String)>);

/// `asks`: each helper and its permission's id.
pub(super) fn going<'a>(who: &str, asks: impl Iterator<Item = (&'a str, &'a str)>) -> Going {
    let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
    Going(
        asks.map(|(id, ask_id)| {
            let key = (who.to_string(), id.to_string());
            r.asks_going.insert(key.clone(), ask_id.to_string());
            key
        })
        .collect(),
    )
}

impl Drop for Going {
    fn drop(&mut self) {
        let mut r = reg().lock().unwrap_or_else(|e| e.into_inner());
        for key in &self.0 {
            r.asks_going.remove(key);
        }
    }
}

/// `told`, for a `wait` that hands `ask` to its caller.
pub(super) fn told_of(caller: &str, id: &str, ask: Option<&Ask>) {
    let Some(ask_id) = ask.filter(|a| a.kind == "permission").and_then(|a| a.id.clone()) else { return };
    told(&mut reg().lock().unwrap_or_else(|e| e.into_inner()), (caller.to_string(), id.to_string()), ask_id);
}

/// Whether a session above a helper can settle its permission now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Above {
    /// One that may allow has the ask, or is about to.
    Has,
    /// One that may has it, but is in no turn.
    Idle,
    Nobody,
}

/// Who above helper `id` has its permission `ask_id`, held for `held` now.
fn above(id: &str, ask_id: &str, held: Duration, times: &Times) -> Above {
    let mut found = Above::Nobody;
    let mut cur = id.to_string();
    for _ in 0..16 {
        let Some(parent) = parent_of(&cur) else { break };
        if is_dev(&parent) {
            return Above::Has;
        }
        let key = (parent, id.to_string());
        // What it does is read before what it was told, never after: a notice is on
        // record as going in before it can begin a turn, and as told before it is
        // off that record, so a turn found here that one began has either in the
        // registry by now. Read the other way round, one that goes in between the
        // two looks like a turn on something else, and the operator is asked.
        let state = state_of(&key.0).0;
        #[cfg(test)]
        tests::between_the_reads();
        let (told, hears, owed) = {
            let r = reg().lock().unwrap_or_else(|e| e.into_inner());
            if r.standing.get(&key.0).is_some_and(|s| s.load(SeqCst)) {
                let told = r.asks_told.get(&key).filter(|(told, _)| told == ask_id).map(|(_, at)| at.elapsed());
                let hears = r.waits.contains_key(&key)
                    || r.reserved.contains_key(&key)
                    || r.asks_going.get(&key).is_some_and(|going| going == ask_id);
                (told, hears, r.owed.get(&key).is_some_and(|o| o.active()))
            } else {
                (None, false, false)
            }
        };
        match told {
            _ if state == "exited" => {}
            Some(ago) if ago >= times.work => {}
            Some(_) if state == "working" => return Above::Has,
            Some(_) => found = Above::Idle,
            // A notice yet to go in waits for its turn to end. A `wait` does
            // not, and with one going in the turn that runs may be its own.
            None if held < times.hear && (hears || (owed && state != "working")) => return Above::Has,
            None => {}
        }
        cur = key.0;
    }
    found
}

/// Whether helper `id` still holds the permission `ask_id`.
fn open(id: &str, ask_id: &str) -> bool {
    crate::background::holds_ask(id, ask_id)
}

/// Watches the permission `ask_id` helper `id` has begun to hold, on a thread
/// of its own, until it is settled. The tests that want it say so.
pub(crate) fn watch(id: &str, ask_id: String) {
    #[cfg(test)]
    let Some((wait, times)) = WATCH_FOR_TEST.get() else {
        return;
    };
    #[cfg(not(test))]
    let times = TIMES;
    let of = crate::agents::label(id);
    let id = id.to_string();
    let spawned = std::thread::Builder::new().name(format!("tonarius-ask-{id}")).spawn(move || {
        #[cfg(test)]
        operator::WAIT_FOR_TEST.set(wait);
        watching(&id, &ask_id, &times);
    });
    if let Err(e) = spawned {
        crate::log::warn("agents", &format!("cannot watch {of}'s ask: {e}"));
    }
}

#[cfg(test)]
thread_local! {
    /// How long the operator has, and the rest of the times, for the asks a
    /// test's thread sees held; None: they are not watched.
    static WATCH_FOR_TEST: std::cell::Cell<Option<(Duration, Times)>> = const { std::cell::Cell::new(None) };
}

fn watching(id: &str, ask_id: &str, times: &Times) {
    let since = Instant::now();
    let mut idle_since: Option<Instant> = None;
    let mut full_since: Option<Instant> = None;
    while open(id, ask_id) {
        let due = match above(id, ask_id, since.elapsed(), times) {
            Above::Nobody => true,
            Above::Has => {
                idle_since = None;
                false
            }
            Above::Idle => idle_since.get_or_insert_with(Instant::now).elapsed() >= times.idle,
        };
        if due || last_call(id, ask_id) {
            // Its own parent is who the request names: whose word was not enough.
            let by = parent_of(id).unwrap_or_else(|| id.to_string());
            match put_up(&by, id, ask_id, &|| open(id, ask_id), None) {
                (Verdict::Full, _) => {
                    if full_since.is_none() {
                        crate::log::warn("agents", &format!("{}: its ask waits, too many requests are up", crate::agents::label(id)));
                    }
                    if full_since.get_or_insert_with(Instant::now).elapsed() >= times.room {
                        crate::log::warn("agents", &format!("{}: its ask is denied, no request came free", crate::agents::label(id)));
                        let _ = tell(id, ask_id, Verdict::Full);
                        return;
                    }
                }
                // A session's own request for the same, which went with its
                // call: asked anew, with the time that one had left.
                (Verdict::Withdrawn, _) => {}
                // Nor did the helper hear of it where that session was no longer
                // the one to pass it on.
                (_, Err(_)) => {}
                (_, Ok(())) => return,
            }
        }
        std::thread::sleep(LOOK);
    }
}

/// Gives helper `id` what came of its permission `ask_id`: allowed, or not and
/// why.
fn tell(id: &str, ask_id: &str, verdict: Verdict) -> Result<(), String> {
    let allow = verdict == Verdict::Allowed;
    let note = (!allow).then(|| format!("Not allowed: {}.", verdict.why()));
    crate::background::answer(id, Some(ask_id), &[], Some(allow), note.as_deref(), |ask| match ask.kind {
        "permission" => Ok(()),
        _ => Err("not a permission".into()),
    })
}

/// Passes on the operator's yes to what `by` asked for with `ticket`: that `by`
/// may still have it, and that the helper is still its own, is looked at in
/// the hold of the registry it is passed on in.
fn pass_on(ticket: &Ticket, by: &str, id: &str, ask_id: &str) -> Result<(), String> {
    {
        let r = reg().lock().unwrap_or_else(|e| e.into_inner());
        ticket.stands_in(&r)?;
        if !is_descendant(&r, by, id) {
            return Err("nothing was done: the helper is no longer under the session that asked".into());
        }
        crate::background::allow_checked(id, ask_id)?;
    }
    crate::background::changed();
    Ok(())
}

/// Puts the permission `ask_id` of helper `id` to the operator in `by`'s
/// stead, and gives the helper their answer: a yes to that ask alone, or a no
/// with why. One withdrawn, or one of too many, leaves the ask as it is.
/// `ticket`: `by` asked for it itself, and a yes is good for as long as it may.
pub(super) fn put_up(by: &str, id: &str, ask_id: &str, still: &dyn Fn() -> bool, ticket: Option<&Ticket>) -> operator::Outcome {
    let act = |verdict: Verdict| match (verdict, ticket) {
        (Verdict::Withdrawn | Verdict::Full, _) => Ok(()),
        (Verdict::Allowed, Some(ticket)) => ticket.act(|| pass_on(ticket, by, id, ask_id)),
        _ => tell(id, ask_id, verdict),
    };
    let (ask, covers) = match crate::background::open_ask(id, Some(ask_id)) {
        Ok(open) => open,
        Err(why) => return (Verdict::Withdrawn, Err(why)),
    };
    let covers = match covers {
        Ok(covers) => covers,
        Err(why) => {
            crate::log::warn("agents", &format!("{}: its ask is denied unseen: {why}", crate::agents::label(id)));
            return (Verdict::Unshown(why), act(Verdict::Unshown(why)));
        }
    };
    let parent = authority::mode_of_session(by);
    let provider = reg().lock().unwrap_or_else(|e| e.into_inner()).known.get(id).map_or("", |k| k.provider.as_str());
    let question = Question {
        kind: "answer",
        session: Named::of(by),
        session_mode: format!("{} ({})", parent.words, parent.from),
        helper: Some(Named::of(id)),
        provider,
        asks: ask.tool.clone().unwrap_or_else(|| "a tool it does not name".into()),
        details: covers.details,
        reach: covers.reach,
        from: ask.asker(),
        account: None,
        folder: crate::background::working_dir(id),
        changes: Vec::new(),
    };
    operator::settle(question, Some((id.to_string(), ask_id.to_string())), ends(id, ask_id), still, &act)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::operator::{open_for_test, operator_says};
    use crate::agents::registry::{register, turn_starts};
    use crate::agents::teardown::forget;
    use crate::agents::test_support::until;
    use crate::background::{
        ask, ask_ends_in_for_test, gone_for_test, held_answer_for_test, hold_permission_for_test, in_turn_for_test, let_for_test,
    };
    use crate::provider::Provider;
    use serde_json::json;

    thread_local! {
        /// What a test has happen once in its own thread's next look (`above`),
        /// between what that reads of a session's turn and of the registry.
        static BETWEEN: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    }

    pub(super) fn between_the_reads() {
        if let Some(run) = BETWEEN.take() {
            run();
        }
    }

    const LONG: Duration = Duration::from_secs(60);
    const PATIENT: Times = Times { idle: LONG, work: LONG, hear: LONG, room: LONG };
    const SOON: Duration = Duration::from_millis(50);

    fn session(id: &str, parent: Option<&str>, mode: &str) {
        let settings = json!({ "permissionMode": mode, "background": parent.is_some() });
        register(id, Provider::Claude, "C:/p", "C:/acc", parent, true, settings);
    }

    fn helper(id: &str, parent: &str) {
        session(id, Some(parent), "default");
        let_for_test(id, Provider::Claude, Some(false), None, Some(false));
        in_turn_for_test(id);
    }

    /// Holds a permission, watched, and gives its id.
    fn holds(id: &str, wait: Duration, times: Times) -> String {
        let ask_id = hold_permission_for_test(id, json!({ "command": "rm -rf build", "timeout": 5 }));
        WATCH_FOR_TEST.set(Some((wait, times)));
        watch(id, ask_id.clone());
        WATCH_FOR_TEST.set(None);
        ask_id
    }

    fn told_answer(id: &str, ask_id: &str) -> serde_json::Value {
        for _ in 0..1000 {
            if let Some(answer) = held_answer_for_test(id, ask_id) {
                return answer;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{ask_id} was never answered");
    }

    /// With every session above held, the ask reaches the operator with no
    /// word from any of them, and their answer the helper.
    #[test]
    fn a_held_helpers_permission_reaches_the_operator_by_itself() {
        session("es-top", None, "auto");
        helper("es-lead", "es-top");
        helper("es-kid", "es-lead");
        for allow in [true, false] {
            let said = operator_says("es-lead", allow);
            let ask_id = holds("es-kid", LONG, PATIENT);
            let shown = said.join().unwrap();
            assert_eq!((&shown["helper"]["id"], &shown["asks"]), (&json!("es-kid"), &json!("Bash")));
            assert_eq!(shown["details"][0], json!({ "name": "command", "value": "rm -rf build" }));
            assert_eq!(shown["details"][1], json!({ "name": "timeout", "value": "5" }));
            assert_eq!(told_answer("es-kid", &ask_id)["behavior"], if allow { "allow" } else { "deny" });
        }
        // Nobody answers: the helper hears so then, not at its CLI's limit.
        let ask_id = holds("es-kid", SOON, PATIENT);
        assert!(told_answer("es-kid", &ask_id)["message"].as_str().unwrap().contains("did not answer in time"));
        for id in ["es-kid", "es-lead", "es-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// A held session's allow waits on the request that is up, and its no
    /// takes that back.
    #[test]
    fn a_held_sessions_word_and_the_request_are_one() {
        let _alone = crate::agents::stops_for_test();
        use crate::agents::{answer_asking, Given};
        session("ej-top", None, "auto");
        helper("ej-kid", "ej-top");
        let up = || {
            for _ in 0..1000 {
                if let [(id, _)] = &open_for_test("ej-top")[..] {
                    return id.clone();
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("no request, or several: {}", open_for_test("ej-top").len());
        };
        let say = |ask_id: String, allow: bool| {
            let given = Given { ask_id: Some(&ask_id), allow: Some(allow), ..Default::default() };
            let _calling = crate::agents::calling("ej-top");
            answer_asking("ej-top", "ej-kid", given, &crate::mcp::Call::new()).map(|_| ())
        };
        let first = holds("ej-kid", LONG, PATIENT);
        let request = up();
        let asked = std::thread::spawn({
            let first = first.clone();
            move || say(first, true)
        });
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(up(), request, "still the one");
        operator::answered(&request, true).unwrap();
        asked.join().unwrap().unwrap();
        assert_eq!(told_answer("ej-kid", &first)["behavior"], "allow");

        let second = holds("ej-kid", LONG, PATIENT);
        up();
        say(second.clone(), false).unwrap();
        assert_eq!(told_answer("ej-kid", &second)["behavior"], "deny");
        for _ in 0..1000 {
            if open_for_test("ej-top").is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(open_for_test("ej-top").is_empty(), "taken back");
        for id in ["ej-kid", "ej-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// Has `who` hear of the permission, as a notice or a `wait` would.
    fn hears(who: &str, id: &str, ask_id: &str) {
        told(&mut reg().lock().unwrap(), (who.into(), id.into()), ask_id.into());
    }

    fn raise(id: &str) -> crate::agents::Standing {
        let (_, standing) = turn_starts(id).unwrap();
        standing.store(true, SeqCst);
        standing
    }

    /// One that may allow has an ask it was told of to itself while it is at
    /// work, for a while when idle, and not at all once its process has gone.
    #[test]
    fn a_session_that_could_allow_holds_the_operator_off_only_while_it_is_there() {
        session("ei-top", None, "auto");
        helper("ei-lead", "ei-top");
        helper("ei-kid", "ei-lead");
        let look = |ask_id: &str| above("ei-kid", ask_id, Duration::ZERO, &PATIENT);
        let standing = raise("ei-lead");
        let ask_id = hold_permission_for_test("ei-kid", json!({ "command": "ls" }));
        hears("ei-lead", "ei-kid", &ask_id);
        assert_eq!(look(&ask_id), Above::Has);
        assert_eq!(look("another"), Above::Nobody, "told of the one before");
        WATCH_FOR_TEST.set(Some((LONG, PATIENT)));
        watch("ei-kid", ask_id.clone());
        WATCH_FOR_TEST.set(None);
        std::thread::sleep(Duration::from_millis(100));
        assert!(open_for_test("ei-lead").is_empty(), "it is the lead's to answer");

        // Gone without a word: the operator's at once.
        let said = operator_says("ei-lead", true);
        crate::agents::turn_exited("ei-lead", &standing);
        assert_eq!(look(&ask_id), Above::Nobody);
        said.join().unwrap();
        assert_eq!(told_answer("ei-kid", &ask_id)["behavior"], "allow");
        assert!(ask("ei-kid").is_none());

        // There, and in no turn; then at work, and not answering.
        for (idle, work) in [(SOON, LONG), (LONG, SOON)] {
            raise("ei-lead");
            if work == LONG {
                crate::background::idle_for_test("ei-lead", Provider::Claude, 1, false);
            } else {
                in_turn_for_test("ei-lead");
            }
            let said = operator_says("ei-lead", false);
            let ask_id = hold_permission_for_test("ei-kid", json!({ "command": "ls" }));
            hears("ei-lead", "ei-kid", &ask_id);
            assert_eq!(look(&ask_id), if work == LONG { Above::Idle } else { Above::Has });
            WATCH_FOR_TEST.set(Some((LONG, Times { idle, work, ..PATIENT })));
            watch("ei-kid", ask_id.clone());
            WATCH_FOR_TEST.set(None);
            said.join().unwrap();
            assert_eq!(told_answer("ei-kid", &ask_id)["behavior"], "deny");
        }
        for id in ["ei-kid", "ei-lead", "ei-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// An unrestricted session whose held lead's helper asks hears nothing of it
    /// while the lead does: being there holds nobody off.
    #[test]
    fn one_that_was_never_told_does_not_hold_the_operator_off() {
        session("en-top", None, "auto");
        helper("en-boss", "en-top");
        helper("en-lead", "en-boss");
        helper("en-kid", "en-lead");
        raise("en-boss");
        let ask_id = hold_permission_for_test("en-kid", json!({ "command": "ls" }));
        hears("en-lead", "en-kid", &ask_id);
        let look = |held| above("en-kid", &ask_id, held, &TIMES);
        assert_eq!(look(Duration::ZERO), Above::Nobody);
        // A `wait` of its own brings it: for as long as that takes, and no more.
        let key = ("en-boss".to_string(), "en-kid".to_string());
        reg().lock().unwrap().waits.insert(key.clone(), 1);
        assert_eq!((look(Duration::ZERO), look(TIMES.hear)), (Above::Has, Above::Nobody));
        reg().lock().unwrap().waits.remove(&key);
        for id in ["en-kid", "en-lead", "en-boss", "en-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// As `raise`, for a session of either CLI that is then in no turn.
    fn raised_and_idle(id: &str, provider: Provider) {
        raise(id);
        crate::background::idle_for_test(id, provider, 1, false);
    }

    /// The turn a notice starts begins before the notice is known to be in. The
    /// session it tells of the ask is about to hear of it all that time, so
    /// nothing is put to the operator to be taken back a moment later.
    #[test]
    fn a_notice_on_its_way_holds_the_operator_off_as_its_turn_begins() {
        for (provider, lead, kid) in [(Provider::Claude, "eg-cl-lead", "eg-cl-kid"), (Provider::Codex, "eg-cx-lead", "eg-cx-kid")] {
            session("eg-top", None, "auto");
            register(lead, provider, "C:/p", "C:/acc", Some("eg-top"), true, json!({ "background": true }));
            raised_and_idle(lead, provider);
            helper(kid, lead);
            crate::agents::test_support::owe_for_test(lead, kid);
            let ask_id = holds(kid, LONG, Times { hear: TIMES.hear, ..PATIENT });
            let look = |held| above(kid, &ask_id, held, &TIMES);
            assert_eq!(look(Duration::ZERO), Above::Has, "a notice is due");
            crate::agents::notifier::deliver_ask_for_test(lead, kid, &ask_id, || {
                in_turn_for_test(lead);
                assert_eq!(state_of(lead).0, "working");
                // Longer than the watch goes without a look.
                std::thread::sleep(LOOK * 3);
                assert!(open_for_test(lead).is_empty(), "the operator was asked for what the session is hearing of");
                assert_eq!(look(Duration::ZERO), Above::Has);
                assert_eq!(look(TIMES.hear), Above::Nobody, "no longer than it takes to hear");
                assert_eq!(above(kid, "another", Duration::ZERO, &TIMES), Above::Nobody, "a notice of another ask");
                true
            });
            assert_eq!(look(TIMES.hear), Above::Has, "told: it has its time from here");
            assert!(open_for_test(lead).is_empty());
            for id in [kid, lead, "eg-top"] {
                gone_for_test(id);
                forget(id);
            }
        }
    }

    /// A look is two reads, and a notice can go in, its turn begin and it be told
    /// between them: the look never finds the turn without what began it.
    #[test]
    fn a_notice_that_goes_in_between_the_reads_of_a_look_is_not_missed() {
        session("eb-top", None, "auto");
        helper("eb-lead", "eb-top");
        for already_told in [false, true] {
            raised_and_idle("eb-lead", Provider::Claude);
            helper("eb-kid", "eb-lead");
            crate::agents::test_support::owe_for_test("eb-lead", "eb-kid");
            let ask_id = hold_permission_for_test("eb-kid", json!({ "command": "ls" }));
            let kept = std::rc::Rc::new(std::cell::RefCell::new(None));
            let (keep, ask) = (kept.clone(), ask_id.clone());
            BETWEEN.set(Some(Box::new(move || {
                let notice = going("eb-lead", [("eb-kid", ask.as_str())].into_iter());
                in_turn_for_test("eb-lead");
                if already_told {
                    hears("eb-lead", "eb-kid", &ask);
                } else {
                    *keep.borrow_mut() = Some(notice);
                }
            })));
            assert_ne!(above("eb-kid", &ask_id, Duration::ZERO, &TIMES), Above::Nobody, "told already: {already_told}");
            assert!(BETWEEN.take().is_none(), "it went in");
            assert_eq!(above("eb-kid", &ask_id, Duration::ZERO, &TIMES), Above::Has);
            gone_for_test("eb-kid");
            forget("eb-kid");
        }
        for id in ["eb-lead", "eb-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// Once it is in, the session has heard, whatever became of the debt the
    /// notice told of as it was typed.
    #[test]
    fn a_notice_that_went_in_is_told_though_its_debt_changed() {
        session("ed-top", None, "auto");
        helper("ed-lead", "ed-top");
        raised_and_idle("ed-lead", Provider::Claude);
        helper("ed-kid", "ed-lead");
        crate::agents::test_support::owe_for_test("ed-lead", "ed-kid");
        let ask_id = hold_permission_for_test("ed-kid", json!({ "command": "ls" }));
        crate::agents::notifier::deliver_ask_for_test("ed-lead", "ed-kid", &ask_id, || {
            in_turn_for_test("ed-lead");
            reg().lock().unwrap().owed.get_mut(&("ed-lead".to_string(), "ed-kid".to_string())).unwrap().delivery_rev += 1;
            true
        });
        assert_eq!(above("ed-kid", &ask_id, TIMES.hear, &TIMES), Above::Has);
        for id in ["ed-kid", "ed-lead", "ed-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// One queued behind a turn on something else has told its session all the same:
    /// the operator is held off from there, and for the time at work at most.
    #[test]
    fn a_notice_queued_behind_another_turn_holds_the_operator_off_for_the_working_time() {
        for (provider, lead, kid) in [(Provider::Claude, "eq-cl-lead", "eq-cl-kid"), (Provider::Codex, "eq-cx-lead", "eq-cx-kid")] {
            session("eq-top", None, "auto");
            register(lead, provider, "C:/p", "C:/acc", Some("eq-top"), true, json!({ "background": true }));
            raised_and_idle(lead, provider);
            helper(kid, lead);
            crate::agents::test_support::owe_for_test(lead, kid);
            in_turn_for_test(lead);
            let ask_id = hold_permission_for_test(kid, json!({ "command": "ls" }));
            let look = |work| above(kid, &ask_id, TIMES.hear, &Times { work, ..TIMES });
            assert_eq!(look(LONG), Above::Nobody, "at work, and not told");
            crate::agents::notifier::send_ask_for_test(lead, kid, &ask_id);
            assert_eq!(crate::background::queued_for_test(lead).len(), 1, "behind the turn that runs");
            assert_eq!(look(LONG), Above::Has);
            std::thread::sleep(SOON * 2);
            assert_eq!(look(SOON), Above::Nobody, "the turn before runs on, and its time is over");
            for id in [kid, lead, "eq-top"] {
                gone_for_test(id);
                forget(id);
            }
        }
    }

    /// Only a notice that is going in counts, for as long as that takes, and only
    /// to a session that may allow: not one that waits for a turn to end, nor one
    /// that did not go in.
    #[test]
    fn a_notice_that_waits_or_fails_does_not_hold_the_operator_off() {
        session("ew-top", None, "auto");
        helper("ew-lead", "ew-top");
        raised_and_idle("ew-lead", Provider::Claude);
        helper("ew-kid", "ew-lead");
        crate::agents::test_support::owe_for_test("ew-lead", "ew-kid");
        in_turn_for_test("ew-lead");
        let ask_id = hold_permission_for_test("ew-kid", json!({ "command": "ls" }));
        let look = || above("ew-kid", &ask_id, Duration::ZERO, &TIMES);
        assert_eq!(look(), Above::Nobody, "its notice waits for the turn before");
        crate::agents::notifier::deliver_ask_for_test("ew-lead", "ew-kid", &ask_id, || {
            assert_eq!(look(), Above::Has, "while it is going in");
            false
        });
        assert_eq!(look(), Above::Nobody, "it did not go in");
        // Held from now on, whatever goes in.
        raise("ew-lead").store(false, SeqCst);
        crate::agents::notifier::deliver_ask_for_test("ew-lead", "ew-kid", &ask_id, || {
            assert_eq!(look(), Above::Nobody, "it may not allow");
            false
        });
        for id in ["ew-kid", "ew-lead", "ew-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// However an ask came by the time that is left of it, a request for it is
    /// over before its helper's CLI is told that nobody answered, and says so.
    #[test]
    fn a_request_ends_before_the_helpers_own_ask_does() {
        session("el-top", None, "auto");
        helper("el-kid", "el-top");
        let ask_id = hold_permission_for_test("el-kid", json!({ "command": "ls" }));
        let left = MARGIN + Duration::from_millis(400);
        ask_ends_in_for_test("el-kid", &ask_id, left);
        let (started, ends_at) = (Instant::now(), crate::background::ask_until("el-kid", &ask_id).unwrap());
        assert_eq!(operator::OPERATOR_WAIT, Duration::from_secs(120), "longer than what is left");
        let (verdict, told) = put_up("el-top", "el-kid", &ask_id, &|| open("el-kid", &ask_id), None);
        assert_eq!((verdict, told), (Verdict::NoAnswer, Ok(())));
        assert!(started.elapsed() >= Duration::from_millis(300) && Instant::now() < ends_at, "{:?}", started.elapsed());
        assert!(told_answer("el-kid", &ask_id)["message"].as_str().unwrap().contains("did not answer in time"));
        let up = crate::emit::sent_for_test(operator::EVENT);
        let up = up.iter().find(|v| v["question"]["session"]["id"] == "el-top").expect("shown");
        assert!(up["leftMs"].as_u64().unwrap() <= 400, "{up}");
        for id in ["el-kid", "el-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// Nor does reading a request take it past that.
    #[test]
    fn a_request_that_is_read_ends_before_the_helpers_own_ask_does() {
        session("er-top", None, "auto");
        helper("er-kid", "er-top");
        let ask_id = hold_permission_for_test("er-kid", json!({ "command": "ls" }));
        ask_ends_in_for_test("er-kid", &ask_id, Duration::from_secs(180));
        let asked = std::thread::spawn({
            let ask_id = ask_id.clone();
            move || put_up("er-top", "er-kid", &ask_id, &|| open("er-kid", &ask_id), None)
        });
        let (request, _) = until("asked", || open_for_test("er-top").pop());
        let left = operator::reading(&request).unwrap();
        assert!(left > operator::OPERATOR_WAIT && left <= Duration::from_secs(180) - MARGIN, "{left:?}");
        operator::answered(&request, false).unwrap();
        assert_eq!(asked.join().unwrap(), (Verdict::Denied, Ok(())));
        for id in ["er-kid", "er-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// Sessions above may each have an ask to themselves for a while: with no
    /// more than the operator's time left of it they are asked all the same.
    #[test]
    fn the_operator_is_asked_while_there_is_time_left_for_them() {
        session("em-top", None, "auto");
        helper("em-lead", "em-top");
        helper("em-kid", "em-lead");
        raise("em-lead");
        let ask_id = hold_permission_for_test("em-kid", json!({ "command": "ls" }));
        hears("em-lead", "em-kid", &ask_id);
        assert_eq!(above("em-kid", &ask_id, Duration::ZERO, &PATIENT), Above::Has);
        assert!(!last_call("em-kid", &ask_id));
        ask_ends_in_for_test("em-kid", &ask_id, operator::OPERATOR_WAIT + MARGIN);
        assert!(last_call("em-kid", &ask_id));
        let said = operator_says("em-lead", true);
        WATCH_FOR_TEST.set(Some((LONG, PATIENT)));
        watch("em-kid", ask_id.clone());
        WATCH_FOR_TEST.set(None);
        said.join().unwrap();
        assert_eq!(told_answer("em-kid", &ask_id)["behavior"], "allow");
        for id in ["em-kid", "em-lead", "em-top"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// The operator's yes to what a session asked for goes to the helper only
    /// while that session may have it, looked at as it is passed on, and the
    /// helper is then not left waiting: they are asked again in its parent's
    /// stead.
    #[test]
    fn a_yes_is_passed_on_only_for_a_session_that_may_still_have_it() {
        let _alone = crate::agents::stops_for_test();
        use crate::agents::late::held;
        session("ep-top", None, "auto");
        session("ep-other", None, "auto");
        helper("ep-kid", "ep-top");
        type Change = fn();
        let changes: [(&str, Change); 3] = [
            ("changed hands", || crate::agents::handed_for_test("ep-top")),
            ("was stopped", || assert_eq!(crate::agents::late::stopped("ep-top").requests, 1)),
            ("no longer under", || reg().lock().unwrap().known.get_mut("ep-kid").unwrap().parent = Some("ep-other".into())),
        ];
        for (says, change) in changes {
            let ask_id = hold_permission_for_test("ep-kid", json!({ "command": "ls" }));
            let asking = crate::agents::late::Asking { tool: crate::agents::late::ANSWER, called: "it".into(), print: String::new() };
            let passed = held("ep-top", asking, |ticket| {
                change();
                pass_on(ticket, "ep-top", "ep-kid", &ask_id)
            });
            assert!(passed.unwrap_err().contains(says), "{says}");
            assert!(open("ep-kid", &ask_id), "as it was: {says}");
            crate::background::answer("ep-kid", Some(&ask_id), &[], Some(false), None, |_| Ok(())).unwrap();
            reg().lock().unwrap().known.get_mut("ep-kid").unwrap().parent = Some("ep-top".into());
        }
        // One whose yes was not passed on is asked for again.
        let ask_id = hold_permission_for_test("ep-kid", json!({ "command": "ls" }));
        let asking = crate::agents::late::Asking { tool: crate::agents::late::ANSWER, called: "it".into(), print: String::new() };
        let first = operator_says("ep-top", true);
        WATCH_FOR_TEST.set(Some((LONG, PATIENT)));
        held("ep-top", asking, |ticket| {
            let watched = std::cell::Cell::new(false);
            let still = || {
                // Up by now, so that the watch joins it.
                if !watched.replace(true) {
                    watch("ep-kid", ask_id.clone());
                }
                true
            };
            ticket.act(|| Ok(())).unwrap();
            let (verdict, told) = put_up("ep-top", "ep-kid", &ask_id, &still, Some(ticket));
            assert_eq!(verdict, Verdict::Allowed);
            assert!(told.unwrap_err().contains("begun already"));
        });
        first.join().unwrap();
        operator_says("ep-top", true).join().unwrap();
        WATCH_FOR_TEST.set(None);
        assert_eq!(told_answer("ep-kid", &ask_id)["behavior"], "allow");
        for id in ["ep-kid", "ep-top", "ep-other"] {
            gone_for_test(id);
            forget(id);
        }
    }

    /// With no room for its request an ask waits, says so once, and is a no in
    /// the end.
    #[test]
    fn an_ask_that_finds_no_room_is_denied_in_the_end() {
        session("ef-top", None, "auto");
        helper("ef-kid", "ef-top");
        let ids: Vec<_> = (0..4).map(|_| holds("ef-kid", LONG, PATIENT)).collect();
        until("all are up", || (open_for_test("ef-top").len() == 4).then_some(()));
        let last = holds("ef-kid", LONG, Times { room: SOON, ..PATIENT });
        let answer = told_answer("ef-kid", &last);
        assert_eq!(answer["behavior"], "deny");
        assert!(answer["message"].as_str().unwrap().contains("too many requests"), "{answer}");
        assert_eq!(open_for_test("ef-top").len(), 4, "the others are still up");
        gone_for_test("ef-kid");
        assert!(ids.iter().all(|id| *id != last));
        for id in ["ef-kid", "ef-top"] {
            forget(id);
        }
    }

    /// What Codex would take a yes for is not known: denied, and nobody asked.
    #[test]
    fn a_request_of_unknown_reach_is_denied_unseen() {
        session("eu-top", None, "auto");
        helper("eu-kid", "eu-top");
        let ask_id = crate::background::hold_patch_for_test("eu-kid", json!({ "grantRoot": "C:/all", "changes": [] }));
        let (verdict, told) = put_up("eu-top", "eu-kid", &ask_id, &|| panic!("it waits for nothing"), None);
        assert!(matches!(verdict, Verdict::Unshown(why) if why.contains("how long")) && told.is_ok(), "{verdict:?}");
        assert_eq!(told_answer("eu-kid", &ask_id)["behavior"], "deny");
        for id in ["eu-kid", "eu-top"] {
            gone_for_test(id);
            forget(id);
        }
    }
}

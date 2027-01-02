//! The environment holds a page in memory while this call stands. A ticket
//! belongs to the window socket that received it, even across a reconnect.

use super::pace::{Pace, GAP};
use super::{cannot_tell, not_given, not_given_yet, told, Unkept, LOOK};
use crate::{mcp::Fate, pty::GuestUi};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tonarius_window::file_copy::{wire::Piece, PIECE};
use tonarius_window::question_pages::wire::{
    guest::{Ask, Offer, MAX_BYTES, WITHIN},
    Word,
};

const GONE: &str = "This question page call is no longer waiting on this connection.";
const CANCELED: &str = "the question page call was canceled";
const BURST: u32 = 2;
const QUEUE_WAIT: Duration = Duration::from_secs(20);
const BEGIN_WAIT: Duration = Duration::from_secs(10);

fn no_window() -> Unkept {
    Unkept::Hindered(not_given("no Tonarius window is connected to this environment"))
}

struct Waiting {
    id: String,
    owner: GuestUi,
    fate: Fate,
    until: Instant,
    first_until: Instant,
    bytes: Vec<u8>,
    next: usize,
    ready: bool,
    word: Option<Word>,
}

impl Waiting {
    fn closes_at(&self) -> Instant {
        if self.next == 0 {
            self.until.min(self.first_until)
        } else {
            self.until
        }
    }

    fn stands(&self, now: Instant) -> bool {
        now < self.closes_at() && !self.owner.closed() && !self.fate.canceled()
    }

    fn answer(&mut self, ask: Ask) -> Result<Value, String> {
        if self.word.is_some() {
            return Err(GONE.into());
        }
        let pieces = self.bytes.len().div_ceil(PIECE);
        match ask {
            Ask::Chunk { index, .. } if !self.ready && index == self.next && index < pieces => {
                let offset = index * PIECE;
                let end = (offset + PIECE).min(self.bytes.len());
                self.next += 1;
                Ok(json!(Piece::of(&self.bytes[offset..end])))
            }
            Ask::Ready { .. } if !self.ready && self.next == pieces => {
                self.ready = true;
                Ok(Value::Null)
            }
            Ask::Said { word, .. } if self.ready || !matches!(word, Word::Kept { .. }) => {
                self.word = Some(word);
                Ok(Value::Null)
            }
            _ => Err("The question page window did not ask for the next step.".into()),
        }
    }

    fn outcome(self, offered: bool) -> Result<Value, Unkept> {
        match self.word {
            Some(Word::Kept { page, items, new }) => Ok(told((page, items, new))),
            Some(Word::Refused { why }) => Err(Unkept::Mistake(why)),
            Some(Word::Failed { why }) => Err(Unkept::Hindered(why)),
            None if !offered && self.fate.canceled() => Err(Unkept::Hindered(not_given(CANCELED))),
            None if !offered => Err(no_window()),
            None if self.ready => Err(Unkept::Hindered(cannot_tell("its window did not answer"))),
            None if self.next == 0 && Instant::now() >= self.first_until => {
                Err(Unkept::Hindered(not_given_yet("the window did not begin to take the question page", 10)))
            }
            None => Err(Unkept::Hindered(not_given("the window did not finish taking the question page"))),
        }
    }
}

#[derive(Default)]
struct Desk {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    pace: Pace,
    reserved: bool,
    waiting: Option<Waiting>,
}

static DESK: LazyLock<Desk> = LazyLock::new(Desk::default);

/// Held from before selecting the window until the last word or abandonment.
struct Turn<'a>(&'a Desk);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.waiting = None;
        state.reserved = false;
        self.0.changed.notify_all();
    }
}

impl Desk {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, fate: &Fate, wait: Duration) -> Result<Turn<'_>, Unkept> {
        let until = Instant::now() + wait;
        let mut state = self.state();
        loop {
            if fate.canceled() {
                return Err(Unkept::Hindered(not_given(CANCELED)));
            }
            let now = Instant::now();
            let rate_wait = state.pace.wait(now, BURST);
            if now >= until {
                let retry = rate_wait.max(if state.reserved { GAP } else { Duration::ZERO });
                let seconds = (retry.as_millis() as u64).div_ceil(1000).max(1);
                return Err(Unkept::Hindered(not_given_yet("this environment is still busy with question pages", seconds)));
            }
            if !state.reserved && rate_wait.is_zero() {
                state.reserved = true;
                state.pace.spend(now);
                return Ok(Turn(self));
            }
            let pause = LOOK.min(until.saturating_duration_since(now));
            state = self.changed.wait_timeout(state, pause).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    fn word(&self, ask: Ask, from: &GuestUi, now: Instant) -> Result<Value, String> {
        let mut state = self.state();
        let waiting = state.waiting.as_mut().filter(|it| it.id == ask.id() && it.owner == *from && it.stands(now)).ok_or(GONE)?;
        let answer = waiting.answer(ask);
        if waiting.word.is_some() {
            self.changed.notify_all();
        }
        answer
    }
}

impl Turn<'_> {
    fn put(&self, waiting: Waiting) {
        self.0.state().waiting = Some(waiting);
    }

    fn take(&self, offered: bool) -> Waiting {
        let mut state = self.0.state();
        loop {
            let waiting = state.waiting.as_ref().expect("this call put its ticket on the desk");
            let now = Instant::now();
            if !offered || waiting.word.is_some() || !waiting.stands(now) {
                return state.waiting.take().unwrap();
            }
            let pause = LOOK.min(waiting.closes_at().saturating_duration_since(now));
            state = self.0.changed.wait_timeout(state, pause).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

pub(super) fn hand_over(chat: &str, conversation: String, args: &Value, fate: Fate) -> Result<Value, Unkept> {
    let turn = DESK.begin(&fate, QUEUE_WAIT)?;
    let until = Instant::now() + WITHIN;
    let (window, owner) = crate::coreproc::guest_question_window().ok_or_else(no_window)?;
    let bytes = serde_json::to_vec(args).map_err(|_| Unkept::Hindered(not_given("the question page could not be encoded")))?;
    let offer = Offer {
        id: crate::secret::random_hex(16),
        chat: chat.to_owned(),
        conversation,
        size: bytes.len(),
        sha256: super::page::hex(&Sha256::digest(&bytes)),
        left_ms: until.saturating_duration_since(Instant::now()).as_millis() as u64,
    };
    if bytes.len() > MAX_BYTES {
        return Err(Unkept::Mistake("This call kept nothing: the encoded question page is over 4 MiB.".into()));
    }
    if !offer.valid() {
        return Err(Unkept::Hindered(not_given("Tonarius could not make a valid offer for this chat")));
    }
    turn.put(Waiting {
        id: offer.id.clone(),
        owner,
        fate: fate.clone(),
        until,
        first_until: Instant::now() + BEGIN_WAIT,
        bytes,
        next: 0,
        ready: false,
        word: None,
    });
    let offered = !fate.canceled() && crate::coreproc::offer_question_page(window, &offer);
    turn.take(offered).outcome(offered)
}

pub(crate) fn guest_word(ask: Ask, from: &GuestUi) -> Result<Value, String> {
    DESK.word(ask, from, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::Call;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    fn waiting(call: &Call, owner: &GuestUi, now: Instant) -> Waiting {
        Waiting {
            id: ID.into(),
            owner: owner.clone(),
            fate: call.fate(),
            until: now + WITHIN,
            first_until: now + BEGIN_WAIT,
            bytes: vec![3; PIECE + 5],
            next: 0,
            ready: false,
            word: None,
        }
    }

    fn chunk(index: usize) -> Ask {
        Ask::Chunk { id: ID.into(), index }
    }

    fn ready() -> Ask {
        Ask::Ready { id: ID.into() }
    }

    #[test]
    fn question_guest_ticket_stays_with_its_window_and_each_piece_goes_once() {
        let (desk, from, replacement, call, now) = (Desk::default(), GuestUi::default(), GuestUi::default(), Call::new(), Instant::now());
        let turn = desk.begin(&call.fate(), QUEUE_WAIT).unwrap();
        turn.put(waiting(&call, &from, now));
        let ask = |cmd| desk.word(cmd, &from, now);
        assert!(desk.word(chunk(0), &replacement, now).is_err());
        assert!(ask(ready()).is_err());
        let kept = || Ask::Said { id: ID.into(), word: Word::Kept { page: "a".repeat(32), items: 1, new: true } };
        assert!(ask(kept()).is_err());
        assert!(ask(chunk(1)).is_err());
        for (index, len) in [(0, PIECE), (1, 5)] {
            let piece: Piece = serde_json::from_value(ask(chunk(index)).unwrap()).unwrap();
            assert_eq!(piece.bytes().unwrap(), vec![3; len]);
            assert!(ask(chunk(index)).is_err());
        }
        assert!(ask(chunk(2)).is_err());
        assert!(desk.word(ready(), &replacement, now).is_err());
        assert_eq!(ask(ready()), Ok(Value::Null));
        assert!(ask(ready()).is_err());
        assert!(desk.word(kept(), &replacement, now).is_err());
        assert_eq!(ask(kept()), Ok(Value::Null));
        assert!(ask(kept()).is_err());
        assert!(matches!(turn.take(true).word, Some(Word::Kept { .. })));
        assert!(ask(chunk(0)).is_err());
    }

    #[test]
    fn question_guest_ticket_expires_and_cancellation_stops_the_next_piece() {
        let (desk, from, call, now) = (Desk::default(), GuestUi::default(), Call::new(), Instant::now());
        let turn = desk.begin(&call.fate(), QUEUE_WAIT).unwrap();
        turn.put(waiting(&call, &from, now));
        assert!(desk.word(chunk(0), &from, now + WITHIN + Duration::from_secs(1)).is_err());
        assert!(desk.word(chunk(0), &from, now).is_ok());
        call.cancel();
        assert!(desk.word(chunk(1), &from, now).is_err());
        assert!(!turn.take(true).ready);
    }

    #[test]
    fn question_guest_offer_that_does_not_begin_returns_a_retry_time() {
        let (desk, from, call, now) = (Desk::default(), GuestUi::default(), Call::new(), Instant::now());
        let turn = desk.begin(&call.fate(), QUEUE_WAIT).unwrap();
        let mut page = waiting(&call, &from, now);
        page.first_until = now + Duration::from_millis(20);
        page.until = now + Duration::from_secs(2);
        let too_late = page.first_until;
        turn.put(page);
        assert!(desk.word(chunk(0), &from, too_late).is_err(), "the deadline also holds before the desk clears the ticket");
        let result = turn.take(true).outcome(true);
        assert_eq!(result, Err(Unkept::Hindered(not_given_yet("the window did not begin to take the question page", 10))));
        assert!(desk.word(chunk(0), &from, Instant::now()).is_err());
    }

    #[test]
    fn question_guest_first_piece_extends_the_wait_to_the_transfer_deadline() {
        let (desk, from, call, now) = (Desk::default(), GuestUi::default(), Call::new(), Instant::now());
        let turn = desk.begin(&call.fate(), QUEUE_WAIT).unwrap();
        let mut page = waiting(&call, &from, now);
        page.first_until = now + Duration::from_millis(20);
        page.until = now + Duration::from_secs(2);
        turn.put(page);
        assert!(desk.word(chunk(0), &from, now).is_ok());
        std::thread::scope(|scope| {
            let (done, result) = std::sync::mpsc::channel();
            scope.spawn(move || done.send(turn.take(true).outcome(true)).unwrap());
            assert!(matches!(result.recv_timeout(Duration::from_millis(40)), Err(std::sync::mpsc::RecvTimeoutError::Timeout)));
            let said = Ask::Said { id: ID.into(), word: Word::Refused { why: "A row was refused.".into() } };
            assert_eq!(desk.word(said, &from, Instant::now()), Ok(Value::Null));
            assert_eq!(result.recv_timeout(Duration::from_secs(1)).unwrap(), Err(Unkept::Mistake("A row was refused.".into())));
        });
    }

    #[test]
    fn question_guest_cancel_after_final_piece_withholds_the_save_permit() {
        let (desk, from, call, now) = (Desk::default(), GuestUi::default(), Call::new(), Instant::now());
        let turn = desk.begin(&call.fate(), QUEUE_WAIT).unwrap();
        turn.put(waiting(&call, &from, now));
        for index in 0..2 {
            assert!(desk.word(chunk(index), &from, now).is_ok());
        }
        call.cancel();
        assert!(desk.word(ready(), &from, now).is_err());
        assert!(!turn.take(true).ready);
    }

    #[test]
    fn question_guest_lost_word_reports_uncertainty_after_the_save_permit() {
        for permit in [false, true] {
            let (desk, from, call, now) = (Desk::default(), GuestUi::default(), Call::new(), Instant::now());
            let turn = desk.begin(&call.fate(), QUEUE_WAIT).unwrap();
            turn.put(waiting(&call, &from, now));
            for index in 0..2 {
                assert!(desk.word(chunk(index), &from, now).is_ok());
            }
            if permit {
                assert_eq!(desk.word(ready(), &from, now), Ok(Value::Null));
            }
            from.disconnect();
            let Err(Unkept::Hindered(why)) = turn.take(true).outcome(true) else {
                panic!("the window disconnected before it gave its word");
            };
            assert!(why.contains("same requestKey"));
            assert_eq!(why.starts_with("This call kept nothing:"), !permit);
            assert_eq!(why.contains("cannot tell whether the page was kept"), permit);
            assert_eq!(why.contains("do not call again"), permit);
        }
    }

    #[test]
    fn question_guest_chats_take_turns_and_run_out_of_burst() {
        let desk = Desk::default();
        let call = Call::new();
        let first = desk.begin(&call.fate(), QUEUE_WAIT).unwrap();
        std::thread::scope(|scope| {
            let refused = scope.spawn(|| {
                let retry = desk.begin(&Call::new().fate(), Duration::from_millis(30));
                assert!(matches!(retry, Err(Unkept::Hindered(why)) if why.contains("Call again in 10 s")));
            });
            let (waiting, arrived) = std::sync::mpsc::channel();
            let desk = &desk;
            let other = scope.spawn(move || {
                waiting.send(()).unwrap();
                let second = desk.begin(&Call::new().fate(), QUEUE_WAIT);
                assert!(second.is_ok());
            });
            arrived.recv_timeout(Duration::from_secs(5)).unwrap();
            refused.join().unwrap();
            drop(first);
            other.join().unwrap();
        });
        let no_third = desk.begin(&Call::new().fate(), Duration::from_millis(20));
        assert!(matches!(no_third, Err(Unkept::Hindered(why)) if why.contains("Call again in") && why.contains("kept nothing")));
    }
}

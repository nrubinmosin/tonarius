//! A guest's offer costs a bounded pull on its own link. Only a whole, checked
//! page goes near the store, and the window chooses its environment and ID.

use super::{environments, pages, Desktop};
use crate::corelink::GuestLink;
use crate::questions::{check_page, not_given, pace::Pace, page_hex, Asker, Kept, Listed, Pages, UnderWay, World, UNDER_WAY};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use tonarius_window::file_copy::{wire::Piece, PIECE};
use tonarius_window::identity::{Binding, EnvironmentId, Target};
use tonarius_window::question_pages::wire::{
    guest::{Ask, Offer, COMMAND, PIECE_WAIT},
    Word,
};

const AT_ONCE: usize = 3;
const BURST: u32 = 4;
const RECENT_MAX: usize = 128;

#[derive(Debug, PartialEq, Eq)]
enum Admission {
    Accepted,
    Busy,
    Ignore,
}

#[derive(Default)]
struct Budget {
    active: HashMap<EnvironmentId, String>,
    recent: HashMap<EnvironmentId, Pace>,
}

impl Budget {
    fn admit(&mut self, id: &EnvironmentId, ticket: &str, now: Instant) -> Admission {
        let active = self.active.get(id);
        if active.is_some_and(|active| active == ticket) {
            return Admission::Ignore;
        }
        self.recent.retain(|_, pace| !pace.full(now));
        if self.recent.len() >= RECENT_MAX && !self.recent.contains_key(id) {
            return Admission::Ignore;
        }
        let pace = self.recent.entry(id.clone()).or_default();
        if !pace.wait(now, BURST).is_zero() {
            return Admission::Ignore;
        }
        pace.spend(now);
        if active.is_some() || self.active.len() >= AT_ONCE {
            return Admission::Busy;
        }
        self.active.insert(id.clone(), ticket.to_owned());
        Admission::Accepted
    }
}

#[derive(Default)]
struct Gate(Mutex<Budget>);

static GATE: OnceLock<Gate> = OnceLock::new();

enum Decision<'a> {
    Take(Slot<'a>, Kept<'a>),
    Busy(Word),
    Ignore,
}

impl Gate {
    fn budget(&self) -> std::sync::MutexGuard<'_, Budget> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn offer<'a>(
        &'a self,
        origin: &Binding,
        offer: &Offer,
        received: Instant,
        current: impl FnOnce(&EnvironmentId) -> bool,
        workers: &'a UnderWay,
    ) -> Decision<'a> {
        let Target::Docker(id) = &origin.target else { return Decision::Ignore };
        if !offer.valid() || !current(id) {
            return Decision::Ignore;
        }
        let admission = self.budget().admit(id, &offer.id, received);
        match admission {
            Admission::Accepted => {}
            Admission::Busy => return Decision::Busy(UnderWay::none_left()),
            // Refusing every excess offer would let a flood fill the reply queue.
            Admission::Ignore => return Decision::Ignore,
        }
        let slot = Slot { gate: self, environment: id.clone() };
        match workers.begin() {
            Ok(place) => Decision::Take(slot, place),
            Err(word) => Decision::Busy(word),
        }
    }
}

struct Slot<'a> {
    gate: &'a Gate,
    environment: EnvironmentId,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.gate.budget().active.remove(&self.environment);
    }
}

pub(in crate::native) fn guest_offer(link: Arc<GuestLink>, origin: Binding, payload: Value) {
    let received = Instant::now();
    let Ok(offer) = Offer::deserialize(payload) else { return };
    let ticket = offer.id.clone();
    let at_once = |word| {
        let _ = link.post_question_word(&origin, ticket, word);
    };
    let current = |id: &EnvironmentId| environments::question_link_current(id, &origin, &link);
    let (slot, place) = match GATE.get_or_init(Gate::default).offer(&origin, &offer, received, current, &UNDER_WAY) {
        Decision::Take(slot, place) => (slot, place),
        Decision::Busy(word) => return at_once(word),
        Decision::Ignore => return,
    };
    let run = {
        let (origin, link) = (origin.clone(), link.clone());
        move || {
            let _place = place;
            let current = || environments::question_link_current(&slot.environment, &origin, &link);
            let until = received + Duration::from_millis(offer.left_ms);
            let ask = |ask, within| link.request(&origin, COMMAND.into(), json!(ask), Some(within));
            let incoming = Incoming { offer: &offer, environment: &slot.environment, until };
            incoming.receive(&current, ask, |asker| Desktop.place(asker).listed, || pages().as_ref());
            drop(slot);
        }
    };
    if let Err(e) = std::thread::Builder::new().name("tonarius-question-guest".into()).spawn(run) {
        crate::log::warn("questions", &format!("no thread to receive a question page: {e}"));
        at_once(UnderWay::none_left());
    }
}

struct Incoming<'a> {
    offer: &'a Offer,
    environment: &'a EnvironmentId,
    until: Instant,
}

impl Incoming<'_> {
    fn receive<'a>(
        &self,
        current: &dyn Fn() -> bool,
        ask: impl Fn(Ask, Duration) -> Result<Value, String>,
        listed: impl Fn(&Asker) -> Listed,
        store: impl FnOnce() -> &'a Pages,
    ) {
        let Self { offer, environment, until } = *self;
        // The generation and the deadline apply before and after each reply,
        // including the last permit. A new reader never takes over this work.
        let live = || Instant::now() < until && current();
        let call = |cmd| {
            let within = PIECE_WAIT.min(until.saturating_duration_since(Instant::now()));
            if within.is_zero() || !live() {
                return None;
            }
            let answer = ask(cmd, within).ok()?;
            live().then_some(answer)
        };
        let asker = Asker {
            environment: Some(environment.as_str().to_owned()),
            chat: offer.chat.clone(),
            conversation: offer.conversation.clone(),
        };
        let known = || match listed(&asker) {
            Listed::Yes => Ok(()),
            Listed::No => Err(Word::Refused {
                why: "This call kept no question page. This chat is not on the window's list for this environment.".into(),
            }),
            Listed::Unread => Err(Word::Failed { why: not_given("Tonarius cannot tell now whether this chat is on the window's list") }),
        };
        let pull = || {
            known()?;
            let bad = || Word::Failed { why: not_given("the page did not arrive as offered") };
            let mut bytes = Vec::with_capacity(offer.size);
            for index in 0..offer.pieces() {
                let reply = call(Ask::Chunk { id: offer.id.clone(), index }).ok_or_else(bad)?;
                let piece = serde_json::from_value::<Piece>(reply).ok().and_then(|piece| piece.bytes()).ok_or_else(bad)?;
                if piece.len() != (offer.size - bytes.len()).min(PIECE) {
                    return Err(bad());
                }
                bytes.extend_from_slice(&piece);
            }
            if bytes.len() != offer.size || page_hex(&Sha256::digest(&bytes)) != offer.sha256 || !live() {
                return Err(bad());
            }
            let args = serde_json::from_slice(&bytes).map_err(|_| bad())?;
            let page = check_page(&args)?;
            if !call(Ask::Ready { id: offer.id.clone() }).is_some_and(|reply| reply.is_null()) {
                return Err(bad());
            }
            // The chat may have left the list while the guest answered.
            known()?;
            if !live() {
                return Err(bad());
            }
            Ok(page)
        };
        if !live() {
            return;
        }
        let word = match pull() {
            Ok(page) => store().keep_page(&asker, page),
            Err(word) => word,
        };
        let _ = call(Ask::Said { id: offer.id.clone(), word });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::questions::pace::GAP;
    use crate::questions::{full_picture_page_for_test, with_environment_room, Place};
    use std::cell::{Cell, RefCell};
    use tonarius_window::dto::ThemePref;
    use tonarius_window::question_pages::wire::guest::WITHIN;
    use tonarius_window::question_pages::Changed;

    struct Window;

    impl World for Window {
        fn place(&self, _: &Asker) -> Place {
            Place { listed: Listed::Yes, ..Place::default() }
        }
        fn ask(&self, _: &Asker, _: tonarius_window::submission::Ask) -> Option<tonarius_window::submission::State> {
            panic!("receiving a page sends nothing into its chat")
        }
        fn theme(&self) -> ThemePref {
            ThemePref::default()
        }
        fn tell(&self, _: &Asker, _: &str) {}
        fn changed(&self, what: Changed) {
            assert!(matches!(what, Changed::New { environment: Some(_), .. }));
        }
    }

    fn env(number: u8) -> EnvironmentId {
        format!("{number:032x}").try_into().unwrap()
    }

    fn small_page(key: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "requestKey": key, "language": "en", "title": "The roof", "saveLabel": "Save", "sendLabel": "Send",
            "rows": [r#"["section","Repairs"]"#, r#"["item","roof","Which roof?"]"#],
        }))
        .unwrap()
    }

    fn offer(bytes: &[u8]) -> Offer {
        Offer {
            id: "c".repeat(32),
            chat: "chat-roof".into(),
            conversation: "a".repeat(64),
            size: bytes.len(),
            left_ms: WITHIN.as_millis() as u64,
            sha256: page_hex(&Sha256::digest(bytes)),
        }
    }

    fn binding(number: u8) -> Binding {
        Binding { target: Target::Docker(env(number)), incarnation: Some("a".repeat(32)), ..Binding::default() }
    }

    #[test]
    fn question_guest_offer_can_mend_a_refusal_immediately() {
        let data = tempfile::tempdir().unwrap();
        let store = Pages::new(data.path(), Box::new(Window));
        let gate = Gate::default();
        let workers = UnderWay::new(1);
        let origin = binding(1);
        let now = Instant::now();
        let bad = b"{}";
        let correct = small_page("roof-1");
        let first = offer(bad);
        let mut next = offer(&correct);
        next.id = "d".repeat(32);
        for (offered, bytes, kept) in [(&first, bad.as_slice(), false), (&next, &correct, true)] {
            let Decision::Take(slot, _place) = gate.offer(&origin, offered, now, |_| true, &workers) else {
                panic!("an immediate offer was ignored");
            };
            let word = receive(&store, offered, &slot.environment, bytes);
            assert!(if kept { matches!(word, Word::Kept { new: true, .. }) } else { matches!(word, Word::Refused { .. }) });
        }
    }

    #[test]
    fn question_guest_offer_repeat_cannot_end_the_call_under_way() {
        let data = tempfile::tempdir().unwrap();
        let store = Pages::new(data.path(), Box::new(Window));
        let gate = Gate::default();
        let workers = UnderWay::new(2);
        let origin = binding(1);
        let bytes = small_page("roof-1");
        let offer = offer(&bytes);
        let now = Instant::now();
        let Decision::Take(slot, _place) = gate.offer(&origin, &offer, now, |_| true, &workers) else { panic!("no worker") };
        let word = RefCell::new(None);
        let incoming = Incoming { offer: &offer, environment: &slot.environment, until: Instant::now() + WITHIN };
        incoming.receive(
            &|| true,
            |ask, _| {
                if matches!(ask, Ask::Ready { .. }) {
                    if let Decision::Busy(reply) = gate.offer(&origin, &offer, now + GAP, |_| true, &workers) {
                        // The busy reply would resolve the original call on the same connection.
                        word.replace(Some(reply));
                    }
                }
                Ok(step(ask, &bytes, &word))
            },
            |_| Listed::Yes,
            || &store,
        );
        assert!(matches!(word.into_inner(), Some(Word::Kept { new: true, .. })));
    }

    fn step(ask: Ask, bytes: &[u8], word: &RefCell<Option<Word>>) -> Value {
        match ask {
            Ask::Chunk { index, .. } => {
                let offset = index * PIECE;
                json!(Piece::of(&bytes[offset..(offset + PIECE).min(bytes.len())]))
            }
            Ask::Ready { .. } => Value::Null,
            Ask::Said { word: said, .. } => {
                assert!(word.replace(Some(said)).is_none());
                Value::Null
            }
        }
    }

    fn receive(store: &Pages, o: &Offer, environment: &EnvironmentId, bytes: &[u8]) -> Word {
        assert!(o.valid());
        let word = RefCell::new(None);
        let receive = Incoming { offer: o, environment, until: Instant::now() + WITHIN };
        receive.receive(&|| true, |ask, _| Ok(step(ask, bytes, &word)), |_| Listed::Yes, || store);
        word.into_inner().unwrap()
    }

    #[test]
    fn question_guest_host_refuses_wrong_sizes_and_digests_before_the_store() {
        let bytes = small_page("roof-1");
        for fault in ["short", "more", "digest"] {
            let mut offer = offer(&bytes);
            match fault {
                "short" => offer.size += 1,
                "more" => offer.size -= 1,
                _ => offer.sha256 = "d".repeat(64),
            }
            let word = RefCell::new(None);
            let receive = Incoming { offer: &offer, environment: &env(1), until: Instant::now() + WITHIN };
            receive.receive(
                &|| true,
                |ask, wait| {
                    assert!(wait <= PIECE_WAIT);
                    assert!(!matches!(ask, Ask::Ready { .. }), "{fault}");
                    Ok(step(ask, &bytes, &word))
                },
                |_| Listed::Yes,
                || panic!("a bad piece must never reach the store: {fault}"),
            );
            assert!(matches!(word.into_inner(), Some(Word::Failed { why }) if why.starts_with("This call kept nothing:")));
        }
    }

    #[test]
    fn question_guest_host_looks_only_in_the_bound_environments_list() {
        let bytes = small_page("roof-1");
        let offer = offer(&bytes);
        let environment = env(1);
        let receive = Incoming { offer: &offer, environment: &environment, until: Instant::now() + WITHIN };
        for listed in [Listed::No, Listed::Unread] {
            let word = RefCell::new(None);
            receive.receive(
                &|| true,
                |ask, _| {
                    assert!(matches!(ask, Ask::Said { .. }));
                    Ok(step(ask, &bytes, &word))
                },
                |asker| {
                    assert_eq!(asker.environment.as_deref(), Some(environment.as_str()));
                    assert_eq!(asker.chat, "chat-roof");
                    listed
                },
                || panic!("a chat that could not be found must not reach the store"),
            );
            match (listed, word.into_inner().unwrap()) {
                (Listed::No, Word::Refused { why }) => assert!(why.contains("not on the window's list")),
                (Listed::Unread, Word::Failed { why }) => assert!(why.contains("cannot tell now") && why.contains("same requestKey")),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn question_guest_host_does_not_take_an_expired_or_replaced_offer() {
        let now = Instant::now();
        let offer = offer(&small_page("roof-1"));
        let environment = env(1);
        for (until, current) in [(now, true), (now + WITHIN, false)] {
            Incoming { offer: &offer, environment: &environment, until }.receive(
                &|| current,
                |_, _| panic!("the old offer gets no commands"),
                |_| panic!("the old offer gets no chat lookup"),
                || panic!("the old offer gets no store access"),
            );
        }
    }

    #[test]
    fn question_guest_host_rechecks_the_chat_after_the_save_permit() {
        let bytes = small_page("roof-1");
        let offer = offer(&bytes);
        let word = RefCell::new(None);
        let listed = Cell::new(Listed::Yes);
        Incoming { offer: &offer, environment: &env(1), until: Instant::now() + WITHIN }.receive(
            &|| true,
            |ask, _| {
                if matches!(ask, Ask::Ready { .. }) {
                    listed.set(Listed::No);
                }
                Ok(step(ask, &bytes, &word))
            },
            |_| listed.get(),
            || panic!("a chat removed during the pull must not reach the store"),
        );
        assert!(matches!(word.into_inner(), Some(Word::Refused { .. })));
    }

    #[test]
    fn question_guest_host_link_loss_leaves_either_no_page_or_one_whole_page() {
        let bytes = serde_json::to_vec(&full_picture_page_for_test()).unwrap();
        let offer = offer(&bytes);
        let environment = env(1);
        for broken_at in 0..offer.pieces() + 2 {
            let data = tempfile::tempdir().unwrap();
            let store = Pages::new(data.path(), Box::new(Window));
            let current = Cell::new(true);
            let calls = Cell::new(0);
            Incoming { offer: &offer, environment: &environment, until: Instant::now() + WITHIN }.receive(
                &|| current.get(),
                |ask, _| {
                    let at = calls.replace(calls.get() + 1);
                    if at == broken_at {
                        // The reply itself can have arrived just as the link ended.
                        current.set(false);
                    }
                    Ok(step(ask, &bytes, &RefCell::new(None)))
                },
                |_| Listed::Yes,
                || store.as_ref(),
            );
            assert_eq!(calls.get(), broken_at + 1);
            let rows = store.list().unwrap();
            let kept = broken_at == offer.pieces() + 1;
            assert_eq!(rows.len(), usize::from(kept), "call {broken_at}");
            if kept {
                let page = rows[0].page.as_ref().unwrap();
                assert_eq!(page.environment.as_deref(), Some(environment.as_str()));
                assert!(matches!(receive(&store, &offer, &environment, &bytes), Word::Kept { new: false, .. }));
            } else {
                assert!(!data.path().join(crate::questions::PAGES_DIR).exists(), "no partial directory at {broken_at}");
            }
        }
    }

    #[test]
    fn question_guest_host_budget_stays_with_the_environment_and_caps_all_transfers() {
        let gate = Gate::default();
        let workers = UnderWay::new(AT_ONCE);
        let now = Instant::now();
        let mut first = binding(1);
        let mut offer = offer(b"{}");
        assert!(matches!(gate.offer(&first, &offer, now, |_| false, &workers), Decision::Ignore));
        let start = gate.offer(&first, &offer, now, |id| id == &env(1), &workers);
        assert!(matches!(start, Decision::Take(..)));
        for _ in 0..BURST {
            assert!(matches!(gate.offer(&first, &offer, now, |_| true, &workers), Decision::Ignore));
        }
        for n in 1..BURST {
            offer.id = format!("{n:032x}");
            assert!(matches!(gate.offer(&first, &offer, now, |_| true, &workers), Decision::Busy(Word::Failed { .. })));
        }
        drop(start);
        first.revision = Some(2);
        assert!(matches!(gate.offer(&first, &offer, now, |_| true, &workers), Decision::Ignore), "reconnect keeps the budget");
        let others: Vec<_> = (2..=AT_ONCE as u8 + 1).map(|id| gate.offer(&binding(id), &offer, now, |_| true, &workers)).collect();
        assert!(others.iter().all(|decision| matches!(decision, Decision::Take(..))));
        assert!(matches!(gate.offer(&first, &offer, now + GAP, |_| true, &workers), Decision::Busy(..)));
        drop(others);
        assert!(matches!(gate.offer(&first, &offer, now + GAP * 2, |_| true, &workers), Decision::Take(..)));
    }

    #[test]
    fn question_guest_offer_shares_the_windows_places_and_gives_them_back() {
        let gate = Gate::default();
        let workers = UnderWay::new(1);
        let now = Instant::now();
        let origin = binding(1);
        let offer = offer(b"{}");
        let native = workers.begin().unwrap();
        assert!(matches!(gate.offer(&origin, &offer, now, |_| true, &workers), Decision::Busy(..)));
        drop(native);
        let guest = gate.offer(&origin, &offer, now, |_| true, &workers);
        assert!(matches!(guest, Decision::Take(..)));
        assert!(workers.begin().is_err(), "a guest takes the same place as a local page");
        drop(guest);
        assert!(workers.begin().is_ok());
    }

    #[test]
    fn question_guest_host_keeps_the_same_key_once_and_preserves_a_full_environment() {
        let data = tempfile::tempdir().unwrap();
        let store = with_environment_room(data.path(), Box::new(Window));
        let (environment, other) = (env(1), env(2));
        let first = small_page("roof-1");
        let mut o = offer(&first);
        let Word::Kept { page, new: true, .. } = receive(&store, &o, &environment, &first) else {
            panic!("the first page should have room");
        };
        // A new call on a new attachment has a different ticket and the same page ID.
        o.id = "d".repeat(32);
        assert_eq!(receive(&store, &o, &environment, &first), Word::Kept { page: page.clone(), items: 1, new: false });
        let second = small_page("roof-2");
        let o = offer(&second);
        assert!(matches!(receive(&store, &o, &environment, &second), Word::Failed { why } if why.contains("no room")));
        assert!(matches!(receive(&store, &o, &other, &second), Word::Kept { new: true, .. }));
        assert!(store.list().unwrap().iter().any(|row| row.id == page));
    }

    #[test]
    fn question_guest_host_admits_one_of_two_overlapping_calls_with_the_same_key() {
        let data = tempfile::tempdir().unwrap();
        let store = Pages::new(data.path(), Box::new(Window));
        let bytes = small_page("roof-1");
        let offer = offer(&bytes);
        let environment = env(1);
        let gate = Gate::default();
        let workers = UnderWay::new(1);
        let origin = binding(1);
        let now = Instant::now();
        let original = gate.offer(&origin, &offer, now, |_| true, &workers);
        assert!(matches!(original, Decision::Take(..)));
        let mut retry = self::offer(&bytes);
        retry.id = "d".repeat(32);
        std::thread::scope(|scope| {
            let (started, waiting) = std::sync::mpsc::channel();
            let (go, resumed) = std::sync::mpsc::channel();
            let (store, bytes, environment, offer) = (store.as_ref(), bytes.as_slice(), &environment, &offer);
            let worker = scope.spawn(move || {
                let word = RefCell::new(None);
                Incoming { offer, environment, until: Instant::now() + WITHIN }.receive(
                    &|| true,
                    |ask, _| {
                        if matches!(ask, Ask::Chunk { index: 0, .. }) {
                            started.send(()).unwrap();
                            resumed.recv_timeout(PIECE_WAIT).unwrap();
                        }
                        Ok(step(ask, bytes, &word))
                    },
                    |_| Listed::Yes,
                    || store,
                );
                word.into_inner().unwrap()
            });
            waiting.recv_timeout(PIECE_WAIT).unwrap();
            let admitted = gate.offer(&origin, &retry, now, |_| true, &workers);
            go.send(()).unwrap();
            assert!(matches!(admitted, Decision::Busy(..)));
            assert!(matches!(worker.join().unwrap(), Word::Kept { new: true, .. }));
        });
        assert_eq!(store.list().unwrap().len(), 1);
    }
}

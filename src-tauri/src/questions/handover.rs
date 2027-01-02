//! A page's way from the chat that made it to the store: the core's end, which
//! the tool calls, and `Pages::take_in`, the end of the process that keeps it
//! (mod.rs says why that is the window's).
//!
//! The core gives the page to one window (`wire::EVENT`) and waits for its word
//! (`wire::COMMAND`), which comes once the page is on the drive. It looks at
//! nothing of the page itself: what a page may be is checked in one place, where
//! it is kept. Who asks is the core's to say, from its own record of the session
//! and never from the tool's arguments.
//!
//! **A page is there or it is not, and the chat is told which.** Where no word
//! came, or the drive failed as the page was all but there, nobody here can tell,
//! and the chat is told that: the same call again is the same page
//! (`Store::keep`), so it may ask as often as it likes, of another window and
//! another core too. A call that gave nothing to a window kept nothing, and what
//! an earlier one with the same `requestKey` did is not known here: the chat is
//! told both.

use super::page::{self, Refused};
use super::pages::Pages;
use super::store::{Asker, Problem};
use crate::agents::CallOf;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tonarius_window::question_pages::wire::{self, Said, Word};
use tonarius_window::question_pages::Changed;

mod guest;
pub(crate) use guest::guest_word;
pub(crate) mod pace;

/// How many pages are on their way at once, of all chats.
const AT_ONCE: usize = 4;
/// How many pages the window has under way at once, those of environments'
/// chats included: past `WITHIN` a core waits for one no longer and gives the
/// next, and the window is still at it.
const KEEPING: usize = 2 * AT_ONCE;
/// How long the window has: a page of many pictures is checked and written to a
/// slow drive in this.
const WITHIN: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 45 });
/// How often a wait looks whether it is still of use.
const LOOK: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 250 });
/// How often the chat's conversation is asked for, where its CLI has not said it
/// yet.
const TRIES: u32 = 8;

/// Why no page was kept, in words for the chat.
#[derive(Debug, PartialEq)]
pub(crate) enum Unkept {
    /// What it handed over: its own to put right.
    Mistake(String),
    /// Whatever it had handed over.
    Hindered(String),
}

/// The window the pages go to.
trait Link {
    /// Gives `page` to one window, and says which.
    fn give(&self, page: &wire::Page) -> Option<u64>;
    /// Whether that window is still there to say a word.
    fn holds(&self, window: u64) -> bool;
}

/// This PC's own window.
struct Native;

impl Link for Native {
    fn give(&self, page: &wire::Page) -> Option<u64> {
        let window = crate::coreproc::approval_window()?;
        crate::coreproc::to_window(window, wire::EVENT, serde_json::to_value(page).ok()?).then_some(window)
    }
    fn holds(&self, window: u64) -> bool {
        crate::coreproc::is_linked(window)
    }
}

struct Waiting {
    id: String,
    word: Option<Word>,
}

/// The pages on their way.
struct Desk {
    waiting: Mutex<Vec<Waiting>>,
    said: Condvar,
}

static DESK: Desk = Desk { waiting: Mutex::new(Vec::new()), said: Condvar::new() };

const ASK_IN_CHAT: &str = "Ask your questions in the chat instead.";
/// After `AGAIN`. Who has a page and the same questions in the chat answers
/// twice.
const NEVER_ASKED: &str = "If no earlier call had this requestKey, you can also ask your questions in the chat instead.";
const AGAIN: &str = "Call again with the same requestKey and the same content: a page that was kept is not made twice.";
/// After `AGAIN`, where this answer may come to each of these calls.
const NOT_FOR_EVER: &str = "If you get this answer a second time, do not call again: tell the user.";
const NEXT: &str = "The user has it in this chat's Pages and opens it when they like. Their answers come into this chat as a message that \
    names this page's id. Do not wait or look for them: go on with what does not need them, or end your turn.";

/// Why a page was given to no window.
pub(crate) fn not_given(why: &str) -> String {
    format!("This call kept nothing: {why}. {AGAIN} {NEVER_ASKED}")
}

fn not_given_yet(why: &str, seconds: u64) -> String {
    format!("This call kept nothing: {why}. Call again in {seconds} s with the same requestKey and the same content. {NEVER_ASKED}")
}

/// Nobody knows whether it is on the drive.
fn cannot_tell(why: &str) -> String {
    format!("Tonarius cannot tell whether the page was kept: {why}. {AGAIN} {NOT_FOR_EVER}")
}

/// The pages being kept in this process: one counts from before its thread is
/// there until that has ended, whether anybody still waits for it or not.
pub(crate) struct UnderWay {
    most: usize,
    now: AtomicUsize,
}

/// The one count of the window, for This PC's pages and environments' alike.
pub(crate) static UNDER_WAY: UnderWay = UnderWay::new(KEEPING);

/// A page's place among them, given back as this goes.
pub(crate) struct Kept<'a>(&'a UnderWay);

impl UnderWay {
    pub(crate) const fn new(most: usize) -> Self {
        Self { most, now: AtomicUsize::new(0) }
    }

    /// A place for one more, or the word its chat gets instead.
    pub(crate) fn begin(&self) -> Result<Kept<'_>, Word> {
        let one_more = |now: usize| (now < self.most).then_some(now + 1);
        match self.now.try_update(Ordering::SeqCst, Ordering::SeqCst, one_more) {
            Ok(_) => Ok(Kept(self)),
            Err(_) => Err(UnderWay::none_left()),
        }
    }

    /// What a chat hears of a page that the window could not begin on.
    pub(crate) fn none_left() -> Word {
        Word::Failed { why: not_given("the Tonarius window is still busy with other question pages") }
    }
}

impl Drop for Kept<'_> {
    fn drop(&mut self) {
        self.0.now.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Hands the page in `args` over for the chat `chat`, and returns once it is on
/// this PC's drive: what the chat is told. `threads`: those its CLI says the call
/// is of (`agents::conversation_of_call`).
pub(crate) fn hand_over(chat: &str, threads: &[&str], args: &Value, call: &crate::mcp::Call) -> Result<Value, Unkept> {
    let canceled = || call.canceled();
    let conversation = conversation(|| crate::agents::conversation_of_call(chat, threads), &canceled)?;
    if crate::core_volume::root().is_some() {
        return guest::hand_over(chat, conversation, args, call.fate());
    }
    let page = wire::Page { id: crate::secret::random_hex(16), chat: chat.to_owned(), conversation, page: args.clone() };
    DESK.hand_over(&page, &Native, &canceled).map(told)
}

/// Where the answers are to go: into the conversation that made the call. None is
/// made up: answers that went into another would be lost there. A chat may have
/// gone to another one while this was looked up, and a call does not outlive
/// that uncanceled, so whether it still stands is asked last.
fn conversation(now: impl Fn() -> CallOf, canceled: &dyn Fn() -> bool) -> Result<String, Unkept> {
    let hindered = |why| Err(Unkept::Hindered(not_given(why)));
    for _ in 0..TRIES {
        let of = now();
        if canceled() {
            return hindered("the call was canceled");
        }
        match of {
            CallOf::In(conversation) => return Ok(conversation),
            CallOf::Another => return hindered("this chat has gone on to another conversation since the call was made"),
            CallOf::CannotTell => std::thread::sleep(LOOK),
        }
    }
    hindered("Tonarius cannot tell now which conversation this chat is in, and so where the answers would go")
}

fn told((page, items, new): (String, usize, bool)) -> Value {
    let mut told = json!({ "status": "saved", "page": page, "items": items, "next": NEXT });
    if !new {
        told["already"] = true.into();
    }
    told
}

/// The window's word on a page it was given (`wire::COMMAND`). One that nobody
/// waits for any more changes nothing.
pub(crate) fn said(said: Said) {
    DESK.said(said);
}

impl Desk {
    fn waiting(&self) -> std::sync::MutexGuard<'_, Vec<Waiting>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn said(&self, said: Said) {
        if let Some(waiting) = self.waiting().iter_mut().find(|waiting| waiting.id == said.id) {
            waiting.word.get_or_insert(said.word);
            self.said.notify_all();
        }
    }

    fn hand_over(&self, page: &wire::Page, link: &dyn Link, canceled: &dyn Fn() -> bool) -> Result<(String, usize, bool), Unkept> {
        let hindered = |why: String| Err(Unkept::Hindered(why));
        {
            let mut waiting = self.waiting();
            if waiting.len() >= AT_ONCE {
                return hindered(not_given("other question pages are on their way already"));
            }
            // Before the window has it: its word may be there at once.
            waiting.push(Waiting { id: page.id.clone(), word: None });
        }
        let word = link.give(page).map(|window| self.wait(&page.id, || link.holds(window) && !canceled()));
        self.waiting().retain(|waiting| waiting.id != page.id);
        match word {
            None => hindered(not_given("no Tonarius window on the user's PC could take the page")),
            Some(None) => hindered(cannot_tell("its window did not answer")),
            Some(Some(Word::Kept { page, items, new })) => Ok((page, items, new)),
            Some(Some(Word::Refused { why })) => Err(Unkept::Mistake(why)),
            Some(Some(Word::Failed { why })) => hindered(why),
        }
    }

    /// The word on `id`, or None where it did not come while `stands`.
    fn wait(&self, id: &str, stands: impl Fn() -> bool) -> Option<Word> {
        let until = Instant::now() + WITHIN;
        let mut waiting = self.waiting();
        loop {
            if let Some(word) = waiting.iter_mut().find(|it| it.id == id)?.word.take() {
                return Some(word);
            }
            drop(waiting);
            // Not under the lock: it takes another of the core's. A word that
            // came as the window went is still taken below.
            let over = Instant::now() >= until || !stands();
            waiting = self.waiting();
            if waiting.iter().any(|it| it.id == id && it.word.is_some()) {
                continue;
            }
            if over {
                return None;
            }
            waiting = self.said.wait_timeout(waiting, LOOK).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

impl Pages {
    /// Checks the page in `args` and keeps it as `asker`'s: on the drive before
    /// this returns. The caller vouches for `asker`.
    pub fn take_in(&self, asker: &Asker, args: &Value) -> Word {
        let page = match check(args) {
            Ok(page) => page,
            Err(word) => return word,
        };
        self.keep_page(asker, page)
    }

    pub(crate) fn keep_page(&self, asker: &Asker, page: page::Submission) -> Word {
        let items = page.page.items().count();
        match self.store.keep(asker, &page) {
            Ok(receipt) => {
                if receipt.new {
                    self.world.changed(Changed::New {
                        id: receipt.id.clone(),
                        environment: asker.environment.clone(),
                        chat: asker.chat.clone(),
                        title: page.page.title,
                    });
                }
                Word::Kept { page: receipt.id, items, new: receipt.new }
            }
            Err(Problem::Conflict) => Word::Refused {
                why: "Nothing was kept: this requestKey was given to a page with other content. A page cannot be changed once the user has \
                      it. To hand over another one, use a new requestKey."
                    .into(),
            },
            Err(Problem::Unfit(why)) => Word::Refused { why: format!("Nothing was kept: {why}.") },
            Err(Problem::Full) => Word::Failed {
                why: format!(
                    "Nothing was kept: there is no room for another question page on the user's PC. {ASK_IN_CHAT} The user can remove pages \
                     under Question pages in Tonarius's menu."
                ),
            },
            Err(Problem::Broken) => Word::Failed {
                why: "Nothing was kept: a page with this requestKey is there and does not read any more. Use a new requestKey.".into(),
            },
            Err(why @ Problem::Untold(_)) => Word::Failed { why: cannot_tell(&why.to_string()) },
            Err(why) => Word::Failed { why: format!("Nothing was kept: {why}. {ASK_IN_CHAT}") },
        }
    }
}

pub(crate) fn check(args: &Value) -> Result<page::Submission, Word> {
    page::read(args).map_err(|refused| Word::Refused { why: refusal(&refused) })
}

/// All that is known to be wrong, so that the page can be mended in one go, and
/// whether that is all.
fn refusal(refused: &Refused) -> String {
    let faults: Vec<String> = refused.faults.iter().map(ToString::to_string).collect();
    let more = if refused.more { " There may be more that is not named here." } else { "" };
    format!("Nothing was kept. {}.{more} Put it right and hand the whole page over again, with the same requestKey.", faults.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A window played by the test: what it does with a page it is given.
    struct Window<'a> {
        takes: Box<dyn Fn(&wire::Page) + Sync + 'a>,
        open: AtomicBool,
    }

    impl Link for Window<'_> {
        fn give(&self, page: &wire::Page) -> Option<u64> {
            let open = self.open.load(Ordering::SeqCst);
            if open {
                (self.takes)(page);
            }
            open.then_some(7)
        }
        fn holds(&self, window: u64) -> bool {
            assert_eq!(window, 7);
            self.open.load(Ordering::SeqCst)
        }
    }

    fn window<'a>(takes: impl Fn(&wire::Page) + Sync + 'a) -> Window<'a> {
        Window { takes: Box::new(takes), open: true.into() }
    }

    fn desk() -> Desk {
        Desk { waiting: Mutex::default(), said: Condvar::new() }
    }

    fn page(id: &str) -> wire::Page {
        wire::Page { id: id.into(), chat: "chat-1".into(), conversation: "0f".repeat(32), page: json!({}) }
    }

    fn kept(page: &str) -> Word {
        Word::Kept { page: page.into(), items: 3, new: true }
    }

    fn hindered(said: Result<(String, usize, bool), Unkept>) -> String {
        match said {
            Err(Unkept::Hindered(why)) => why,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_chat_hears_what_became_of_its_page() {
        let desk = desk();
        let says = |word: Word| {
            let window = window(|page| desk.said(Said { id: page.id.clone(), word: word.clone() }));
            desk.hand_over(&page("1"), &window, &|| false)
        };
        assert_eq!(says(kept("p1")), Ok(("p1".into(), 3, true)));
        assert_eq!(says(Word::Refused { why: "row 3".into() }), Err(Unkept::Mistake("row 3".into())));
        assert_eq!(says(Word::Failed { why: "full".into() }), Err(Unkept::Hindered("full".into())));
        assert!(desk.waiting().is_empty());

        let told = told(("p1".into(), 3, true));
        assert_eq!((&told["status"], &told["page"], &told["items"], told.get("already")), (&json!("saved"), &json!("p1"), &json!(3), None));
        assert_eq!(super::told(("p1".into(), 3, false))["already"], json!(true));
    }

    #[test]
    fn with_no_window_it_is_told_to_ask_in_the_chat() {
        let desk = desk();
        let none = window(|_| panic!("there is nobody to give it to"));
        none.open.store(false, Ordering::SeqCst);
        let why = hindered(desk.hand_over(&page("1"), &none, &|| false));
        // Also where there is one and its queue is full.
        assert!(why.starts_with("This call kept nothing: no Tonarius window on the user's PC could take"), "{why}");
        // An earlier call may have: what became of that is not known here.
        assert!(why.contains(AGAIN) && why.ends_with(NEVER_ASKED) && !why.contains(ASK_IN_CHAT), "{why}");
        assert!(desk.waiting().is_empty());
    }

    /// It may be on the drive: that nothing was kept would be a guess.
    #[test]
    fn with_no_word_nobody_says_that_nothing_was_kept() {
        let desk = desk();
        let silent = window(|_| {});
        let why = hindered(desk.hand_over(&page("1"), &silent, &|| false));
        assert!(why.starts_with("Tonarius cannot tell whether the page was kept") && why.contains(AGAIN), "{why}");
        assert!(why.ends_with(NOT_FOR_EVER), "a window that never answers is not asked for ever: {why}");
        // A window that closes does not leave the chat to wait its time out.
        let given = AtomicBool::new(false);
        let closes = window(|_| given.store(true, Ordering::SeqCst));
        std::thread::scope(|scope| {
            let begun = Instant::now();
            scope.spawn(|| {
                while !given.load(Ordering::SeqCst) {
                    std::thread::yield_now();
                }
                closes.open.store(false, Ordering::SeqCst);
            });
            assert_eq!(hindered(desk.hand_over(&page("2"), &closes, &|| false)), why);
            assert!(begun.elapsed() < WITHIN);
        });
        // One that came too late finds nobody, and is no other page's.
        desk.said(Said { id: "1".into(), word: kept("p1") });
        assert!(desk.waiting().is_empty());
    }

    #[test]
    fn each_of_many_at_once_gets_its_own_word_and_no_more_are_taken_than_that() {
        let desk = desk();
        let given = Mutex::new(Vec::new());
        let window = window(|page| given.lock().unwrap().push(page.id.clone()));
        std::thread::scope(|scope| {
            let calls: Vec<_> = (0..AT_ONCE)
                .map(|n| {
                    let (desk, window) = (&desk, &window);
                    scope.spawn(move || (n, desk.hand_over(&page(&n.to_string()), window, &|| false)))
                })
                .collect();
            while given.lock().unwrap().len() < AT_ONCE {
                std::thread::yield_now();
            }
            let why = hindered(desk.hand_over(&page("one more"), &window, &|| false));
            assert!(why.contains("on their way already") && why.ends_with(NEVER_ASKED), "{why}");
            for id in given.lock().unwrap().iter().rev() {
                desk.said(Said { id: id.clone(), word: kept(&format!("page {id}")) });
            }
            for call in calls {
                let (n, said) = call.join().unwrap();
                assert_eq!(said, Ok((format!("page {n}"), 3, true)));
            }
        });
        assert_eq!(given.lock().unwrap().len(), AT_ONCE);
    }

    #[test]
    fn a_call_that_was_given_up_waits_no_longer() {
        let (desk, silent, begun) = (desk(), window(|_| {}), Instant::now());
        hindered(desk.hand_over(&page("1"), &silent, &|| true));
        assert!(begun.elapsed() < WITHIN);
    }

    #[test]
    fn a_conversation_is_waited_for_and_never_made_up() {
        let asked = std::cell::Cell::new(0);
        let third = || {
            asked.set(asked.get() + 1);
            if asked.get() == 3 {
                CallOf::In("a".into())
            } else {
                CallOf::CannotTell
            }
        };
        assert_eq!(conversation(third, &|| false), Ok("a".into()));
        let refused = |of: fn() -> CallOf, canceled: bool| match conversation(of, &|| canceled) {
            Err(Unkept::Hindered(why)) => why,
            other => panic!("{other:?}"),
        };
        let why = refused(|| CallOf::CannotTell, false);
        assert!(why.starts_with("This call kept nothing") && why.ends_with(NEVER_ASKED), "{why}");
        assert!(refused(|| CallOf::Another, false).contains("another conversation"));
        // Canceled while it was looked up: what was found may be the next one's.
        assert!(refused(|| CallOf::In("b".into()), true).contains("canceled"));
    }

    /// The core has long given the call up, and the thread is still at it.
    #[test]
    fn the_window_takes_as_many_pages_as_it_is_at_and_no_more() {
        let under_way = UnderWay { most: 2, now: AtomicUsize::new(0) };
        let (one, two) = (under_way.begin(), under_way.begin());
        assert!(one.is_ok() && two.is_ok());
        let Err(Word::Failed { why }) = under_way.begin() else { panic!("a third is taken") };
        assert!(why.starts_with("This call kept nothing") && why.ends_with(NEVER_ASKED), "{why}");
        drop(one);
        let three = under_way.begin();
        assert!(three.is_ok() && under_way.begin().is_err());
    }
}

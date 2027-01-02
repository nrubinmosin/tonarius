//! The pages that are open in a browser window: who may speak for one, what the
//! person gives there, and what the page is told. What goes over the wire is
//! `serve.rs`'s, the browser `browser.rs`'s, the way into the chat
//! `deliver.rs`'s.
//!
//! **One ticket, one page.** An opening has a ticket of its own, which is good
//! once and for a minute. It is traded for the secret every later request
//! shows; neither is kept anywhere but here and in the page.
//!
//! **One window writes.** A page that is claimed again is over in the window
//! before: it says so and saves nothing more. So a tab that was forgotten, or
//! that the browser brought back, writes over nothing. Nothing it saved is lost,
//! as the store has it, and the one after begins from there.
//!
//! What the page is told of itself is one value (`Visit::told`), numbered as it
//! changes; the page asks after the number it has and is answered as soon as
//! there is a newer one.

use super::browser::{self, Running};
use super::copy::Copied;
use super::deliver::Sending;
use super::page::{Item, Page};
use super::serve;
use super::store::{Answer, Asker, Opened, Problem, Row, Store};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tonarius_window::dto::ThemePref;
use tonarius_window::question_pages::{self as window, Away, Changed, Removed, Stands, Unsent};
use tonarius_window::submission::{Ask, State};

/// How long a ticket is good, and so how long a browser has to come up.
pub(super) const TICKET: Duration = Duration::from_secs(60);
/// How long its page may then take to be read. The page waits for longer than
/// this and the ticket's time (`page.js` `CLAIM_WAIT`), so none that was said to
/// be open has given up.
pub(super) const READING: Duration = Duration::from_secs(60);
/// How many pages may be open at once.
const VISITS_MAX: usize = 8;
/// How long the page is left without an answer where nothing changes.
const LOOK: Duration = Duration::from_secs(20);
/// How often the chat's name, whether it can be reached and the theme are read
/// anew while the page waits.
const AGAIN: Duration = Duration::from_secs(4);
/// How long a page that stopped asking is still taken to be open: a browser may
/// hold a hidden one back. In turns of `TURN` of this process, so that a PC
/// that slept finds its page still open.
const ABSENT: u32 = 180;
const TURN: Duration = Duration::from_secs(1);
/// How long one that is over is still answered, so that it learns of it.
const FAREWELL: u32 = 30;

/// The chat a page's answers go to, in words the person knows it by.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Place {
    pub name: String,
    /// With its CLI.
    pub account: String,
    /// The name of the Docker environment; None for This PC.
    pub environment: Option<String>,
    pub listed: Listed,
    /// Its core answers.
    pub up: bool,
    /// Its Docker environment was removed, and no core will answer for it.
    pub gone: bool,
}

/// Whether a chat is in the window's list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Listed {
    Yes,
    #[default]
    No,
    /// The list cannot be read now, which says nothing of the chat.
    Unread,
}

/// What a page needs of the window's process.
pub(crate) trait World: Send + Sync {
    fn place(&self, asker: &Asker) -> Place;
    /// A word with the chat's core about a submission; None where none came.
    fn ask(&self, asker: &Asker, ask: Ask) -> Option<State>;
    fn theme(&self) -> ThemePref;
    /// Answers did not arrive, and no page is open to say so.
    fn tell(&self, asker: &Asker, why: &str);
    /// What the window lists of the pages is another than it was. Said with locks
    /// of this module's held: it only passes that on.
    fn changed(&self, what: Changed);
}

/// What opens a page.
pub(crate) enum Way {
    /// Edge or Chrome, in a window and a profile of its own.
    Own { headless: bool },
    /// The browser the person has set for web pages, handed a port and a ticket.
    Default(fn(u16, &str) -> Result<(), String>),
}

/// The same once a browser was found.
pub(super) enum Through<'a> {
    Own {
        found: browser::Found,
        headless: bool,
        /// A test's own.
        extra: &'a [String],
    },
    Default(fn(u16, &str) -> Result<(), String>),
}

#[derive(Debug, PartialEq)]
pub(crate) enum Opening {
    Opened,
    /// Neither Edge nor Chrome is here.
    NoBrowser,
    Failed(String),
}

/// Why a page is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Over {
    /// It was opened again.
    Elsewhere,
    /// The answers in the store are not those this page knew.
    Changed,
    /// The page was removed, or does not read any more.
    Gone,
    /// The window of Tonarius closes.
    Closed,
    /// Nobody asked for it for a while, or the browser ended.
    Left,
}

impl Over {
    pub(super) fn word(self) -> &'static str {
        match self {
            Over::Elsewhere => "elsewhere",
            Over::Changed => "changed",
            Over::Gone => "gone",
            Over::Closed => "closed",
            Over::Left => "left",
        }
    }
}

/// Why a request of a page's was not done.
#[derive(Debug, PartialEq)]
pub(super) enum Refused {
    /// No such page, ticket or secret: nothing more is said.
    Stranger,
    Over(Over),
    /// A newer edit of this page's came before it.
    Late,
    /// Not what the page can take.
    Unfit(String),
    /// The drive is full, or does not take it now.
    Storage,
}

/// How the last send ended, or why there was none.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Said {
    Sent,
    TakenBack,
    /// In words for the person.
    Not(String),
}

struct Ticket {
    word: String,
    until: Instant,
}

/// How far a browser has come.
enum Entry {
    Awaited(Ticket),
    /// Its ticket was good, and the page is being read for it, until then at most.
    Reading(Instant),
    /// It is in, and shows this secret with each request.
    In(String),
    /// The page could not be read for it: why, in words for the person.
    Failed(String),
}

struct Visit {
    page: String,
    asker: Asker,
    entry: Entry,
    /// The highest number of an edit that came.
    heard: u64,
    /// The one the next edit is made from.
    revision: u64,
    /// The revision last sent and how many answers it had, where known.
    sent: Option<(u64, Option<usize>)>,
    items: usize,
    said: Option<Said>,
    place: Place,
    theme: ThemePref,
    pictures: Vec<Option<Arc<Vec<u8>>>>,
    over: Option<Over>,
    /// How many requests wait for news, and for how many turns there was none.
    looking: usize,
    absent: u32,
    /// What the page was last told, and its number.
    told: Value,
    seq: u64,
}

#[derive(Default)]
pub(super) struct Now {
    visits: HashMap<u64, Visit>,
    /// By page: what is on its way into a chat.
    pub(super) sends: HashMap<String, Sending>,
    next: u64,
    closed: bool,
}

pub(crate) struct Pages {
    pub(super) store: Store,
    pub(super) world: Box<dyn World>,
    now: Mutex<Now>,
    /// Anything in `now` changed.
    pub(super) changed: Condvar,
    /// Held over each edit, and while a page goes from one window to another:
    /// of two windows one is over before the other reads the answers.
    writing: Mutex<()>,
}

impl Now {
    /// The page this secret is of. A secret is good for its own visit alone.
    fn visit(&mut self, number: u64, secret: &str) -> Result<&mut Visit, Refused> {
        let visit = self.visits.get_mut(&number).ok_or(Refused::Stranger)?;
        if !matches!(&visit.entry, Entry::In(own) if crate::secret::same(secret, own)) {
            return Err(Refused::Stranger);
        }
        visit.absent = 0;
        Ok(visit)
    }

    /// The same, where it may still change something.
    fn open(&mut self, number: u64, secret: &str) -> Result<&mut Visit, Refused> {
        let visit = self.visit(number, secret)?;
        visit.over.map_or(Ok(visit), |over| Err(Refused::Over(over)))
    }

    fn refresh(&mut self, number: u64) {
        let Now { visits, sends, .. } = self;
        let Some(visit) = visits.get_mut(&number) else { return };
        let told = visit.tell(sends.get(&visit.page));
        if told != visit.told {
            (visit.told, visit.seq) = (told, visit.seq + 1);
        }
    }

    /// Whether a window shows `page` now.
    pub(super) fn is_read(&self, page: &str) -> bool {
        self.visits.values().any(|visit| visit.page == page && visit.is_in() && visit.over.is_none())
    }

    /// How the send of `page` ended, for who has it open. Whether anyone has.
    pub(super) fn said(&mut self, page: &str, said: &Said, sent: Option<(u64, usize)>) -> bool {
        for visit in self.visits.values_mut().filter(|visit| visit.page == page) {
            visit.said = Some(said.clone());
            if let Some((revision, count)) = sent {
                visit.sent = Some((revision, Some(count)));
            }
        }
        self.is_read(page)
    }
}

impl Visit {
    fn is_in(&self) -> bool {
        matches!(self.entry, Entry::In(_))
    }

    fn tell(&self, sending: Option<&Sending>) -> Value {
        let Place { name, account, environment, listed, up, gone } = &self.place;
        let listed = match listed {
            Listed::Yes => Some(true),
            Listed::No => Some(false),
            Listed::Unread => None,
        };
        let sent = self.sent.map(|(revision, count)| json!({ "revision": revision, "count": count, "items": self.items }));
        let said = self.said.as_ref().filter(|_| sending.is_none()).map(|said| match said {
            Said::Sent => json!({ "how": "sent" }),
            Said::TakenBack => json!({ "how": "takenBack" }),
            Said::Not(why) => json!({ "how": "not", "why": why }),
        });
        json!({
            "theme": self.theme,
            "place": { "name": name, "account": account, "environment": environment, "listed": listed, "up": up, "gone": gone },
            "revision": self.revision,
            "sent": sent,
            "sending": sending.map(Sending::told),
            "said": said,
            "over": self.over.map(Over::word),
        })
    }

    fn answer(&self) -> Value {
        let mut told = self.told.clone();
        told["seq"] = self.seq.into();
        told
    }

    /// Nobody writes there any more, and what it had is let go.
    fn end(&mut self, over: Over) {
        if self.over.is_none() {
            (self.over, self.absent) = (Some(over), 0);
            self.pictures.clear();
        }
    }
}

impl Pages {
    pub fn new(data: &std::path::Path, world: Box<dyn World>) -> Arc<Pages> {
        Arc::new(Pages { store: Store::new(data), world, now: Mutex::default(), changed: Condvar::new(), writing: Mutex::new(()) })
    }

    pub(super) fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn writing(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens the page `id` in a browser window, and returns once it is there or
    /// did not come. Blocks for as long as that takes, two minutes at most.
    pub fn open(self: &Arc<Self>, id: &str, way: &Way) -> Result<Opening, Problem> {
        // Said before a window comes up.
        self.store.open(id)?;
        match way {
            Way::Own { headless } => match browser::find() {
                Some(found) => self.open_in(id, &Through::Own { found, headless: *headless, extra: &[] }),
                None => Ok(Opening::NoBrowser),
            },
            Way::Default(open) => self.open_in(id, &Through::Default(*open)),
        }
    }

    pub(super) fn open_in(self: &Arc<Self>, id: &str, through: &Through<'_>) -> Result<Opening, Problem> {
        let failed = |why: String| {
            crate::log::warn("questions", &format!("a question page's browser did not start: {why}"));
            Ok(Opening::Failed("The browser did not start. Tonarius's log says why.".into()))
        };
        let listener = match std::net::TcpListener::bind(("127.0.0.1", 0)) {
            Ok(listener) => listener,
            Err(e) => return failed(format!("no port: {e}")),
        };
        let port = listener.local_addr().map_err(Problem::from)?.port();
        let Some((number, ticket)) = self.expect(id)? else {
            return Ok(Opening::Failed("Too many question pages are open. Close one and try again.".into()));
        };
        let started = match through {
            Through::Own { found, headless, extra } => {
                let wish = browser::Wish { port, headless: *headless, extra };
                browser::start(&self.store.data, found, &wish).map(|running| Some(Arc::new(running)))
            }
            Through::Default(open) => open(port, &ticket).map(|()| None),
        };
        let running = match started {
            Ok(running) => running,
            Err(why) => {
                self.now().visits.remove(&number);
                return failed(why);
            }
        };
        let door = match serve::start(self.clone(), number, listener, running.clone()) {
            Ok(door) => door,
            Err(e) => {
                self.now().visits.remove(&number);
                running.iter().for_each(|running| running.stop());
                return failed(format!("no thread: {e}"));
            }
        };
        if let Some(Err(why)) = running.as_ref().map(|running| running.go()) {
            self.now().visits.remove(&number);
            door.close();
            return failed(why);
        }
        let came = self.came(number, running.as_deref());
        if came.is_err() {
            self.now().visits.remove(&number);
            running.iter().for_each(|running| running.stop());
        }
        let spawn =
            |keep: Box<dyn FnOnce() + Send>| std::thread::Builder::new().name("tonarius-question-page".into()).spawn(keep).map(drop);
        let kept = self.look_after(number, running, door, spawn);
        Ok(match came.and(kept) {
            Ok(()) => Opening::Opened,
            Err(why) => Opening::Failed(why),
        })
    }

    /// Hands the visit to a thread of its own. Without one there is nobody to
    /// close its listener: it ends here, and so does the browser.
    pub(super) fn look_after(
        self: &Arc<Self>,
        number: u64,
        running: Option<Arc<Running>>,
        door: serve::Door,
        spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> io::Result<()>,
    ) -> Result<(), String> {
        let (pages, door) = (self.clone(), Arc::new(door));
        let (its_running, its_door) = (running.clone(), door.clone());
        let keep = move || pages.keep(number, its_running.as_deref(), &its_door);
        spawn(Box::new(keep)).map_err(|e| {
            crate::log::warn("questions", &format!("no thread looks after a question page: {e}"));
            self.now().visits.remove(&number);
            self.changed.notify_all();
            door.close();
            if let Some(running) = running {
                running.stop();
                running.clear_away();
            }
            "Tonarius is short of memory, and closed the page again. Your saved answers are kept.".into()
        })
    }

    /// Expects a browser to come for the page `id`: the number of its visit, and
    /// the ticket it has to show. None where too many are open.
    pub(super) fn expect(&self, id: &str) -> Result<Option<(u64, String)>, Problem> {
        // A removal finds either no page here or this visit to end.
        let _writing = self.writing();
        let Opened { asker, page, .. } = self.store.open(id)?;
        let (place, theme) = (self.world.place(&asker), self.world.theme());
        let mut now = self.now();
        if now.closed || now.visits.len() >= VISITS_MAX {
            return Ok(None);
        }
        now.next += 1;
        let (number, word) = (now.next, crate::secret::random_hex(32));
        let visit = Visit {
            page: id.to_owned(),
            asker,
            entry: Entry::Awaited(Ticket { word: word.clone(), until: Instant::now() + TICKET }),
            heard: 0,
            revision: 0,
            sent: None,
            items: page.items().count(),
            said: None,
            place,
            theme,
            pictures: Vec::new(),
            over: None,
            looking: 0,
            absent: 0,
            told: Value::Null,
            seq: 0,
        };
        now.visits.insert(number, visit);
        Ok(Some((number, word)))
    }

    /// Waits until the browser is in. An error is why it is not, in words for
    /// the person: its ticket ran out, it ended, or the page did not read.
    pub(super) fn came(&self, number: u64, running: Option<&Running>) -> Result<(), String> {
        let not = || Err("The browser did not open the page.".to_owned());
        let mut now = self.now();
        loop {
            match now.visits.get(&number).filter(|visit| !visit.is_in()).and_then(|visit| visit.over) {
                Some(Over::Gone) => return Err("The page was removed.".into()),
                Some(_) => return not(),
                None => {}
            }
            let until = match now.visits.get(&number).map(|visit| &visit.entry) {
                Some(Entry::In(_)) => return Ok(()),
                Some(Entry::Failed(why)) => return Err(why.clone()),
                Some(Entry::Awaited(ticket)) => ticket.until,
                Some(Entry::Reading(until)) => *until,
                None => return not(),
            };
            if Instant::now() >= until || running.is_some_and(|running| !running.lives()) {
                // A claim that is still at it finds this, and takes nothing over.
                if let Some(visit) = now.visits.get_mut(&number) {
                    visit.entry = Entry::Failed("The browser did not open the page.".into());
                }
                return not();
            }
            now = self.changed.wait_timeout(now, Duration::from_millis(200)).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Looks after a visit until nobody is there, and then after the browser
    /// until it has let go of its profile.
    fn keep(&self, number: u64, running: Option<&Running>, door: &serve::Door) {
        while self.turn(number, running.is_none_or(Running::lives)) {
            std::thread::sleep(TURN);
        }
        door.close();
        if let Some(running) = running {
            running.clear_away();
        }
    }

    /// One turn of a visit's time. Whether it goes on.
    pub(super) fn turn(&self, number: u64, lives: bool) -> bool {
        let mut now = self.now();
        let Some(visit) = now.visits.get_mut(&number) else { return false };
        visit.absent = if visit.looking > 0 && visit.over.is_none() { 0 } else { visit.absent + 1 };
        if visit.over.is_some() {
            if visit.absent > FAREWELL || !lives {
                now.visits.remove(&number);
                return false;
            }
        } else if !lives || visit.absent > ABSENT {
            visit.end(Over::Left);
            now.refresh(number);
            self.changed.notify_all();
        }
        true
    }

    /// What the page is handed before it says anything, where the one who asks
    /// is known to be the browser this was opened for.
    pub(super) fn ticket(&self, number: u64) -> Option<String> {
        let now = self.now();
        let Entry::Awaited(ticket) = &now.visits.get(&number)?.entry else { return None };
        (Instant::now() < ticket.until).then(|| ticket.word.clone())
    }

    /// Trades a ticket for the page. Any other window of it is over from here,
    /// unless nobody waits for this one any more.
    pub(super) fn claim(&self, number: u64, ticket: &str) -> Result<Value, Refused> {
        let _writing = self.writing();
        let (id, asker, place) = {
            let mut now = self.now();
            let visit = now.visits.get_mut(&number).ok_or(Refused::Stranger)?;
            let good = |own: &Ticket| Instant::now() < own.until && crate::secret::same(ticket, &own.word);
            if !matches!(&visit.entry, Entry::Awaited(own) if good(own)) {
                return Err(Refused::Stranger);
            }
            if let Some(over) = visit.over {
                return Err(Refused::Over(over));
            }
            // `came` waits on for this one.
            visit.entry = Entry::Reading(Instant::now() + READING);
            (visit.page.clone(), visit.asker.clone(), visit.place.clone())
        };
        let opened = match self.store.open(&id) {
            Ok(opened) => opened,
            Err(why) => {
                if let Some(visit) = self.now().visits.get_mut(&number) {
                    visit.entry = Entry::Failed(format!("The page could not be opened: {why}."));
                }
                self.changed.notify_all();
                return Err(match why {
                    Problem::Gone | Problem::Broken => Refused::Over(Over::Gone),
                    _ => Refused::Storage,
                });
            }
        };
        let (place, theme) = (self.place(&asker, &place), self.world.theme());
        let secret = crate::secret::random_hex(32);
        let mut view = view(&opened);
        let mut now = self.now();
        match now.visits.get(&number) {
            Some(Visit { entry: Entry::Reading(_), over: None, .. }) => {}
            own => return Err(Refused::Over(own.and_then(|visit| visit.over).unwrap_or(Over::Left))),
        }
        let others: Vec<u64> = now.visits.iter().filter(|(other, visit)| **other != number && visit.page == id).map(|(n, _)| *n).collect();
        for other in others {
            // One that is still coming up comes for itself.
            if now.visits[&other].is_in() {
                now.visits.get_mut(&other).expect("it is there").end(Over::Elsewhere);
                now.refresh(other);
            }
        }
        let visit = now.visits.get_mut(&number).ok_or(Refused::Stranger)?;
        visit.revision = opened.revision;
        visit.sent = opened.sent.map(|(revision, answers)| (revision, answers.map(|answers| answers.len())));
        visit.pictures = opened.pictures.into_iter().map(|png| png.map(Arc::new)).collect();
        (visit.place, visit.theme, visit.entry) = (place, theme, Entry::In(secret.clone()));
        now.refresh(number);
        let visit = &now.visits[&number];
        (view["secret"], view["now"]) = (secret.into(), visit.answer());
        drop(now);
        self.changed.notify_all();
        let first = self.store.mark_opened(&id).unwrap_or(false);
        self.world.changed(if first { Changed::List } else { Changed::Page });
        Ok(view)
    }

    /// Where the answers go now. While the list of chats cannot be read, where
    /// they went as it last could.
    fn place(&self, asker: &Asker, last: &Place) -> Place {
        let now = self.world.place(asker);
        if now.listed == Listed::Unread && last.listed != Listed::Unread {
            Place { up: now.up, gone: now.gone, ..last.clone() }
        } else {
            now
        }
    }

    /// The picture at `at` in the page's order.
    pub(super) fn picture(&self, number: u64, secret: &str, at: usize) -> Result<Option<Arc<Vec<u8>>>, Refused> {
        Ok(self.now().open(number, secret)?.pictures.get(at).cloned().flatten())
    }

    /// Saves the answers as the page has them, its edit number `n`: on disk
    /// before this returns.
    pub(super) fn save(&self, number: u64, secret: &str, n: u64, answers: Vec<Answer>) -> Result<Value, Refused> {
        let _writing = self.writing();
        self.save_in(number, secret, n, answers)?;
        self.told(number)
    }

    fn told(&self, number: u64) -> Result<Value, Refused> {
        let mut now = self.now();
        now.refresh(number);
        self.changed.notify_all();
        now.visits.get(&number).map(Visit::answer).ok_or(Refused::Stranger)
    }

    /// Under `writing`. The page and the revision its answers are now.
    fn save_in(&self, number: u64, secret: &str, n: u64, answers: Vec<Answer>) -> Result<(String, u64), Refused> {
        let (page, base) = {
            let mut now = self.now();
            let visit = now.open(number, secret)?;
            if n < visit.heard {
                return Err(Refused::Late);
            }
            visit.heard = n;
            (visit.page.clone(), visit.revision)
        };
        let over = |over| {
            let mut now = self.now();
            if let Some(visit) = now.visits.get_mut(&number) {
                visit.end(over);
            }
            now.refresh(number);
            Err(Refused::Over(over))
        };
        match self.store.save(&page, base, answers) {
            Ok(revision) => {
                if let Some(visit) = self.now().visits.get_mut(&number) {
                    visit.revision = revision;
                }
                self.world.changed(Changed::Page);
                Ok((page, revision))
            }
            Err(Problem::Stale(_)) => over(Over::Changed),
            Err(Problem::Gone | Problem::Broken) => over(Over::Gone),
            Err(Problem::Unfit(why)) => Err(Refused::Unfit(why.into())),
            Err(Problem::Storage(_) | Problem::Untold(_) | Problem::Conflict | Problem::Full) => Err(Refused::Storage),
        }
    }

    /// Saves the answers and sends them, `to` being the chat and the account
    /// the page showed as the person pressed.
    pub(super) fn send(
        self: &Arc<Self>,
        number: u64,
        secret: &str,
        n: u64,
        answers: Vec<Answer>,
        to: (&str, &str),
    ) -> Result<Value, Refused> {
        let _writing = self.writing();
        let (page, revision) = self.save_in(number, secret, n, answers)?;
        let (asker, place) = {
            let mut now = self.now();
            let visit = now.open(number, secret)?;
            (visit.asker.clone(), visit.place.clone())
        };
        let place = self.place(&asker, &place);
        let moved = (place.name.as_str(), place.account.as_str()) != to;
        self.now().open(number, secret)?.place = place.clone();
        let why = if moved && place.listed == Listed::Yes {
            Some("The chat's name or account has changed. Look at where the answers go, and send them again.".to_owned())
        } else {
            self.set_off(&page, revision, &asker, &place).err()
        };
        // Set off, a send speaks for itself.
        self.now().open(number, secret)?.said = why.map(Said::Not);
        self.told(number)
    }

    /// Answers once the page does not know all there is to tell, or after
    /// `LOOK`.
    pub(super) fn look(&self, number: u64, secret: &str, seen: u64) -> Result<Value, Refused> {
        let until = Instant::now() + LOOK;
        let (page, asker, mut last) = {
            let mut now = self.now();
            let visit = now.visit(number, secret)?;
            visit.looking += 1;
            (visit.page.clone(), visit.asker.clone(), visit.place.clone())
        };
        let answer = loop {
            self.hold_to_store(number, &page);
            let (place, theme) = (self.place(&asker, &last), self.world.theme());
            last = place.clone();
            let mut now = self.now();
            let Some(visit) = now.visits.get_mut(&number) else { break Err(Refused::Stranger) };
            (visit.place, visit.theme) = (place, theme);
            now.refresh(number);
            let again = (Instant::now() + AGAIN).min(until);
            let news = |now: &Now| now.visits.get(&number).is_none_or(|visit| visit.seq != seen);
            while !news(&now) && Instant::now() < again {
                let left = again.saturating_duration_since(Instant::now());
                now = self.changed.wait_timeout(now, left).unwrap_or_else(PoisonError::into_inner).0;
                now.refresh(number);
            }
            if news(&now) || Instant::now() >= until {
                break now.visits.get(&number).map(Visit::answer).ok_or(Refused::Stranger);
            }
        };
        if let Some(visit) = self.now().visits.get_mut(&number) {
            visit.looking -= 1;
        }
        answer
    }

    /// Ends the visit where its page was removed, or its answers were changed by
    /// another than it.
    fn hold_to_store(&self, number: u64, page: &str) {
        // No save is between the store and `revision` now.
        let _writing = self.writing();
        let stored = self.store.highest(page);
        let mut now = self.now();
        let Some(visit) = now.visits.get_mut(&number) else { return };
        match stored {
            Ok(revision) if revision != visit.revision => visit.end(Over::Changed),
            Err(Problem::Gone) => visit.end(Over::Gone),
            // A drive that does not answer now says nothing of the page.
            _ => {}
        }
    }

    /// The page's word on the send it showed: `deliver.rs`.
    pub(super) fn about_send(&self, number: u64, secret: &str, send: &str, word: super::deliver::Word) -> Result<Value, Refused> {
        let page = self.now().open(number, secret)?.page.clone();
        self.word(&page, send, word);
        self.told(number)
    }

    /// Tells every open page that Tonarius goes. Does not wait for a drive.
    pub fn close(&self) {
        let mut now = self.now();
        now.closed = true;
        let numbers: Vec<u64> = now.visits.keys().copied().collect();
        for number in numbers {
            now.visits.get_mut(&number).expect("it is there").end(Over::Closed);
            now.refresh(number);
        }
        drop(now);
        self.changed.notify_all();
    }

    /// As Tonarius starts: profiles and pages an ended run left, and sends it
    /// did not see the end of.
    pub fn begin(self: &Arc<Self>) {
        browser::sweep(&self.store.data);
        self.tidy();
        self.resume();
    }

    /// Once a day: pages whose time is over go (`Store::tidy`).
    pub fn tidy(&self) {
        if self.store.tidy().is_ok_and(|gone| gone > 0) {
            self.world.changed(Changed::List);
        }
    }

    /// Every page for the window's list, the last opened first. Blocks for a
    /// drive, as all of these do.
    pub fn list(&self) -> Result<Vec<window::Row>, Problem> {
        let rows = self.store.list(None)?;
        let sends: HashMap<String, bool> = self.now().sends.iter().map(|(page, sending)| (page.clone(), sending.rests())).collect();
        // Of each chat once: its list may have to be read from the drive.
        let mut places: Vec<(Asker, window::Place)> = Vec::new();
        let mut place = |asker: &Asker| {
            if let Some((_, place)) = places.iter().find(|(other, _)| other.is_same_chat(asker)) {
                return place.clone();
            }
            let Place { name, account, environment, listed, gone, .. } = self.world.place(asker);
            let away = match listed {
                _ if gone => Some(Away::NoEnvironment),
                Listed::No => Some(Away::NoChat),
                Listed::Yes | Listed::Unread => None,
            };
            let place = window::Place { name, account, environment, away };
            places.push((asker.clone(), place.clone()));
            place
        };
        let row = |row: Row| {
            let answered = row.page.as_ref().is_some_and(|page| page.answered > 0);
            window::Row {
                unsent: row.loses(),
                copies: row.copies,
                stands: match sends.get(&row.id) {
                    _ if row.page.is_none() => Stands::Unread,
                    Some(true) => Stands::Unsure,
                    Some(false) => Stands::Waiting,
                    None if row.sending => Stands::Waiting,
                    None if !answered && !row.sent => Stands::Unanswered,
                    None if row.sent && !row.unsent => Stands::Sent,
                    None => Stands::InProgress,
                },
                page: row.page.map(|page| window::About {
                    place: place(&page.asker),
                    title: shown(&page.title),
                    environment: page.asker.environment,
                    chat: page.asker.chat,
                    new: !row.seen,
                    items: page.items,
                    answered: page.answered,
                }),
                id: row.id,
                opened: row.opened,
                pinned: row.pinned,
            }
        };
        Ok(rows.into_iter().map(row).collect())
    }

    pub fn pin(&self, id: &str, pinned: bool) -> Result<(), Problem> {
        self.store.pin(id, pinned)?;
        self.world.changed(Changed::Page);
        Ok(())
    }

    /// Takes the page away for good, by the person's word, and no more with it
    /// than they `agreed` to. Not while its answers are on their way: they would
    /// go in with nothing left here to say so.
    pub fn remove(self: &Arc<Self>, id: &str, agreed: Option<Unsent>) -> Result<Removed, Problem> {
        let _writing = self.writing();
        // One that could not be followed as the window started.
        self.take_up(id);
        let rests = self.now().sends.get(id).map(Sending::rests);
        if rests == Some(false) {
            return Err(Problem::ON_THEIR_WAY);
        }
        match self.store.remove(id, agreed, rests.is_some()) {
            // What was asked for is so.
            Ok(Removed::Removed) | Err(Problem::Gone) => {}
            other => return other,
        }
        let mut now = self.now();
        now.sends.remove(id);
        // Also one whose browser is still coming: a page made later may have this
        // name, and is none of its.
        let here: Vec<u64> = now.visits.iter().filter(|(_, visit)| visit.page == id).map(|(number, _)| *number).collect();
        for number in here {
            now.visits.get_mut(&number).expect("it is there").end(Over::Gone);
            now.refresh(number);
        }
        drop(now);
        self.changed.notify_all();
        self.world.changed(Changed::List);
        Ok(Removed::Removed)
    }

    /// For a copy in Downloads.
    pub fn copied(&self, id: &str) -> Result<Copied, Problem> {
        self.store.copied(id)
    }
}

#[cfg(test)]
impl Pages {
    pub(super) fn with_store_for_test(store: Store, world: Box<dyn World>) -> Arc<Pages> {
        Arc::new(Pages { store, world, now: Mutex::default(), changed: Condvar::new(), writing: Mutex::new(()) })
    }

    pub(super) fn minute_over_for_test(&self, number: u64) {
        let mut now = self.now();
        match &mut now.visits.get_mut(&number).unwrap().entry {
            Entry::Awaited(Ticket { until, .. }) | Entry::Reading(until) => *until = Instant::now(),
            _ => panic!("its time is over"),
        }
    }

    pub(super) fn open_for_test(&self) -> usize {
        self.now().visits.len()
    }

    pub(super) fn looking_for_test(&self, number: u64) -> usize {
        self.now().visits[&number].looking
    }
}

/// Text of the agent's, or a name from elsewhere, as it stands: without the
/// characters that turn the text round them, or that no text has.
pub(crate) fn shown(text: &str) -> String {
    let turns = |c: char| matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let text = text.replace('\t', "    ");
    text.trim().chars().filter(|c| *c == '\n' || !c.is_control() && !turns(*c)).collect()
}

/// The page and its answers, as the browser gets them: JSON that the page's
/// script sets as text and nothing else.
fn view(opened: &Opened) -> Value {
    let Page { language, title, save_label, send_label, sections } = &opened.page;
    let mut at = 0;
    let mut item = |item: &Item| {
        let options: Vec<_> = item.options.iter().map(|option| json!({ "id": option.id, "label": shown(&option.label) })).collect();
        let pictures: Vec<_> = item
            .pictures
            .iter()
            .map(|picture| {
                at += 1;
                let there = opened.pictures.get(at - 1).is_some_and(Option::is_some);
                json!({
                    "at": there.then_some(at - 1),
                    "caption": shown(&picture.caption),
                    "width": picture.width,
                    "height": picture.height,
                })
            })
            .collect();
        json!({
            "id": item.id,
            "question": shown(&item.question),
            "options": options,
            "recommendation": item.recommendation.as_ref().map(|it| json!({ "option": it.option, "why": shown(&it.why) })),
            "pictures": pictures,
        })
    };
    let sections: Vec<_> = sections
        .iter()
        .map(|section| json!({ "title": shown(&section.title), "items": section.items.iter().map(&mut item).collect::<Vec<_>>() }))
        .collect();
    json!({
        "language": language,
        "title": shown(title),
        "saveLabel": shown(save_label),
        "sendLabel": shown(send_label),
        "sections": sections,
        "answers": opened.answers,
        "recovered": opened.recovered,
    })
}

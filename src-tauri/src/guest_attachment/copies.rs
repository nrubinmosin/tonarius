//! Copies of files of This PC's (`tonarius_file_copy`, ../file_copy.rs) in the store of
//! pasted files. They lie where a paste does, under the same quotas, and go with
//! their chat as it does. But a chat asked for them, for the work at hand, so they do
//! not stay five days: a copy goes once the chat has been at rest for a while.
//!
//! This is no guard. A chat can keep what it read or copy the file elsewhere, and the
//! person was told so. It is so that no file of theirs is left lying about.

use super::*;
use crate::file_copy::{Copying, Store};
use tonarius_window::file_copy::wire::{NOT_KEPT, NO_ROOM};

/// In the record's folder of a copy, whose lifetime is this core's to count: the next
/// one, which cannot go on with that, removes it as it starts.
pub(super) const MARK: &str = ".copied";
/// How long the chat has to be at rest after its answer.
const REST: Duration = Duration::from_secs(2 * 60);
/// The longest a copy stays after the first turn that ended with it there, whatever
/// still runs.
const MOST: Duration = Duration::from_secs(60 * 60);
/// The longest it waits for a turn, where its answer came between two.
const BETWEEN: Duration = Duration::from_secs(10 * 60);
/// The longest the notice with its path may be on its way with no time counted: none is
/// after a turn has ended, whatever other notice waits then.
const UNTOLD: Duration = Duration::from_secs(60 * 60);

/// What a chat is at, as the core sees it now.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seen {
    /// The process that asked still runs.
    alive: bool,
    in_turn: bool,
    /// A turn, a background shell, a subagent or a helper under it in a turn.
    busy: bool,
    /// How many turns it has ended.
    turns: u32,
    /// A notice for it is still to go out: the one with the path, it may be.
    untold: bool,
}

impl Seen {
    fn of(chat: &str, generation: u64) -> Self {
        use crate::activity::{life, summary, turns_counted, Phase};
        let life = life(chat);
        // A chat the core cannot read is not taken to be at rest.
        let in_turn = life.as_ref().is_none_or(|life| life.phase != Phase::Ended);
        // Not its crons: they are turns to come, and can be there for as long as it is.
        let beside = life.is_some_and(|life| {
            let background = &life.background;
            background.shells > 0 || background.subagents > 0 || background.unlisted
        });
        let helpers = || {
            let busy: Vec<_> = summary().sessions.into_iter().filter(|s| s.busy).map(|s| s.id).collect();
            crate::agents::any_under(chat, &busy)
        };
        Self {
            alive: crate::pty::manager().attachment_session(chat, generation),
            in_turn,
            busy: in_turn || beside || helpers(),
            turns: turns_counted(chat).unwrap_or(0),
            untold: crate::agents::late::untold(chat),
        }
    }
}

/// The time of one copy.
struct Life {
    came: Instant,
    /// When its chat was told, as far as is known.
    given: Instant,
    /// The turns the chat had ended at the last look.
    turns: u32,
    /// It has been in a turn since.
    turned: bool,
    /// When the first turn with the copy there had ended.
    ended: Option<Instant>,
    /// Since when it is at rest.
    rests: Option<Instant>,
}

impl Life {
    fn new(given: Instant, turns: u32) -> Self {
        Self { came: given, given, turns, turned: false, ended: None, rests: None }
    }

    /// Whether the copy's time is over. Asked every few seconds: a turn shorter than
    /// that shows in the count.
    fn over(&mut self, now: Instant, seen: Seen) -> bool {
        if !seen.alive {
            return true;
        }
        if seen.untold && self.ended.is_none() && now.saturating_duration_since(self.came) < UNTOLD {
            *self = Self { came: self.came, ..Self::new(now, seen.turns) };
            return false;
        }
        self.turned |= seen.in_turn;
        let one_ended = seen.turns > self.turns;
        self.turns = self.turns.max(seen.turns);
        if self.ended.is_none() && (one_ended || self.turned && !seen.in_turn) {
            self.ended = Some(now);
        }
        if one_ended {
            self.rests = None;
        }
        self.rests = if seen.busy { None } else { self.rests.or(Some(now)) };
        let for_long = |since: Option<Instant>, long| since.is_some_and(|at| now.saturating_duration_since(at) >= long);
        match self.ended {
            Some(ended) => for_long(Some(ended), MOST) || for_long(self.rests, REST),
            None => !self.turned && for_long(Some(self.given), BETWEEN),
        }
    }
}

struct Kept {
    chat: String,
    generation: u64,
    ticket: String,
    life: Life,
    /// Its time is over, whatever the chat does now: it is only not gone yet.
    over: bool,
    /// The log has it that it could not be removed.
    said: bool,
}

/// The copies that are there.
#[derive(Default)]
pub(super) struct Copies(Vec<Kept>);

impl Copies {
    fn add(&mut self, chat: &str, generation: u64, ticket: &str) {
        let life = Life::new(Instant::now(), crate::activity::turns_counted(chat).unwrap_or(0));
        self.0.push(Kept { chat: chat.into(), generation, ticket: ticket.into(), life, over: false, said: false });
    }

    /// The chat is deleted, and all of its files with it.
    pub(super) fn forget(&mut self, chat: &str) {
        self.0.retain(|copy| copy.chat != chat);
    }

    pub(super) fn look(&mut self) {
        self.look_with(Instant::now(), Seen::of, |chat, ticket| {
            let Some(store) = root(false, true)? else { return Ok(()) };
            remove(&store, &pasted_root(false), chat, ticket)
        });
    }

    fn look_with(&mut self, now: Instant, seen: impl Fn(&str, u64) -> Seen, remove: impl Fn(&str, &str) -> io::Result<()>) {
        self.0.retain_mut(|copy| {
            copy.over = copy.over || copy.life.over(now, seen(&copy.chat, copy.generation));
            if !copy.over {
                return true;
            }
            let removed = remove(&copy.chat, &copy.ticket).is_ok();
            if !removed && !std::mem::replace(&mut copy.said, true) {
                warn("A copy of a file of This PC could not be removed yet.");
            }
            !removed
        });
    }
}

/// Removes the copy `ticket` of `chat`, if it is there still: a quota can have taken
/// it before.
fn remove(store: &Dir, pasted: &io::Result<Option<Dir>>, chat: &str, ticket: &str) -> io::Result<()> {
    let Some(dir) = store.private_child(chat, false)? else { return Ok(()) };
    let committed = format!("{SHORT}{ticket}");
    // One whose removal was broken off has another name.
    for name in [format!("{REMOVING}{committed}"), committed] {
        if let Some(batch) = dir.attachment_child(&name)? {
            remove_batch(&dir, &name, &batch, pasted)?;
        }
    }
    Ok(())
}

pub(super) fn mark(stage: &Dir) -> io::Result<()> {
    stage.create_new(MARK, true)?.sync_all()?;
    stage.sync()
}

/// A step of a copy, for the store's one worker.
pub(super) enum Step {
    Begin {
        chat: String,
        item: Item,
    },
    Put(Vec<u8>),
    Publish,
    /// Published, and nobody hears of it.
    Discard {
        chat: String,
    },
}

/// The path it is at after `Step::Publish`, and nothing of note after the others.
pub(super) type Stepped = Result<String, &'static str>;

pub(super) fn step(
    active: &mut BTreeMap<(u64, String), Active>,
    copies: &mut Copies,
    client: &Arc<Client>,
    ticket: &str,
    step: Step,
) -> Stepped {
    let told = |why: String| if why == FULL || why == NO_QUOTA { NO_ROOM } else { NOT_KEPT };
    let key = (client.id, ticket.to_owned());
    let _maintenance = match step {
        Step::Discard { .. } => None,
        _ => Some(crate::environments::update::guest_command().map_err(|_| NOT_KEPT)?),
    };
    match step {
        Step::Begin { chat, item } => {
            let generation = crate::pty::manager().attachment_generation(&chat).ok_or(NOT_KEPT)?;
            if active.values().filter(|entry| !entry.transfer.keep).count() >= MAX_ACTIVE {
                return Err(NOT_KEPT);
            }
            let gone = || !client.owns(ticket);
            let mut transfer = Transfer::begin(chat, generation, vec![item], ticket.into(), true, &gone).map_err(told)?;
            transfer.timed = false;
            mark(&transfer.stage_dir).map_err(|_| NOT_KEPT)?;
            active.insert(key, Active { client: client.clone(), transfer });
        }
        Step::Put(bytes) => {
            // Out of the map on an error, and so off the disk.
            let mut entry = active.remove(&key).ok_or(NOT_KEPT)?;
            entry.transfer.write(0, &bytes).map_err(told)?;
            entry.transfer.heard = Instant::now();
            active.insert(key, entry);
        }
        Step::Publish => {
            let mut entry = active.remove(&key).ok_or(NOT_KEPT)?;
            let transfer = &mut entry.transfer;
            let Reply::Published { paths } = transfer.publish(client).map_err(told)? else { return Err(NOT_KEPT) };
            copies.add(&transfer.chat, transfer.generation, ticket);
            return paths.into_iter().next().ok_or(NOT_KEPT);
        }
        Step::Discard { chat } => {
            copies.0.iter_mut().filter(|copy| copy.chat == chat && copy.ticket == ticket).for_each(|copy| copy.over = true);
            copies.look();
        }
    }
    Ok(String::new())
}

/// The store, for the core's own end of a copy.
pub(crate) struct Pasted;

impl Store for Pasted {
    fn begin(&self, chat: &str, ticket: &str, name: &str, size: u64) -> Result<Box<dyn Copying>, &'static str> {
        let copy = OnItsWay { link: Connection::new(), chat: chat.into(), ticket: ticket.into() };
        if !copy.link.0.register(ticket) {
            return Err(NOT_KEPT);
        }
        copy.asks(Step::Begin { chat: chat.into(), item: Item { name: wire::short_name(name), size } })?;
        Ok(Box::new(copy))
    }
}

/// Dropped, it lets its stage go, and `reap` removes that.
struct OnItsWay {
    link: Connection,
    chat: String,
    ticket: String,
}

impl OnItsWay {
    fn asks(&self, step: Step) -> Stepped {
        let (answer, answered) = mpsc::channel();
        let work = Work::Copy { client: self.link.0.clone(), ticket: self.ticket.clone(), step, answer };
        worker().send(work).map_err(|_| NOT_KEPT)?;
        answered.recv().unwrap_or(Err(NOT_KEPT))
    }
}

impl Copying for OnItsWay {
    fn put(&mut self, bytes: Vec<u8>) -> Result<(), &'static str> {
        self.asks(Step::Put(bytes)).map(drop)
    }

    fn publish(&mut self) -> Result<String, &'static str> {
        self.asks(Step::Publish)
    }

    fn discard(&mut self) {
        let _ = self.asks(Step::Discard { chat: self.chat.clone() });
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{committed_short, stage_short};
    use super::*;
    use std::cell::{Cell, RefCell};

    const IN_TURN: Seen = Seen { alive: true, in_turn: true, busy: true, turns: 3, untold: false };
    const AT_REST: Seen = Seen { alive: true, in_turn: false, busy: false, turns: 4, untold: false };
    const BESIDE: Seen = Seen { busy: true, ..AT_REST };

    /// When a copy goes whose chat is seen as `at` says, by the second after the answer.
    fn goes_at(at: impl Fn(u64) -> Seen) -> Option<u64> {
        let given = Instant::now();
        let mut life = Life::new(given, 3);
        (0..4 * 3600).step_by(2).find(|&second| life.over(given + Duration::from_secs(second), at(second)))
    }

    #[test]
    fn a_copy_goes_two_minutes_after_its_chat_came_to_rest() {
        assert_eq!(goes_at(|s| if s < 600 { IN_TURN } else { AT_REST }), Some(720));
        // A turn, a shell or a helper in between starts the two minutes anew.
        let again = |s| match s {
            0..600 | 700..800 => IN_TURN,
            800..900 => BESIDE,
            _ => AT_REST,
        };
        assert_eq!(goes_at(again), Some(1020));
        assert_eq!(goes_at(|_| IN_TURN), None, "never within a turn");
    }

    #[test]
    fn an_hour_after_its_first_turn_it_goes_whatever_still_runs() {
        assert_eq!(goes_at(|s| if s < 600 { IN_TURN } else { BESIDE }), Some(600 + 3600));
        // Of a later turn too: the first counts.
        assert_eq!(goes_at(|s| if s == 600 { AT_REST } else { IN_TURN }), Some(600 + 3600));
    }

    #[test]
    fn an_answer_between_turns_waits_ten_minutes_for_one() {
        let before = Seen { turns: 3, ..AT_REST };
        assert_eq!(goes_at(|_| before), Some(600));
        assert_eq!(goes_at(|_| Seen { busy: true, ..before }), Some(600), "a shell is no turn");
        let late = |s| match s {
            0..590 => before,
            590..2000 => IN_TURN,
            _ => AT_REST,
        };
        assert_eq!(goes_at(late), Some(2120));
        // A turn that came and went between two looks shows in the count.
        assert_eq!(goes_at(|s| if s < 300 { before } else { AT_REST }), Some(420));
    }

    /// Its answer came in a turn, and the notice with it waits for the person's draft.
    #[test]
    fn no_time_is_counted_before_the_chat_was_told() {
        let waits = Seen { untold: true, ..AT_REST };
        let told_at = |at: u64| move |s: u64| if s < at { waits } else { AT_REST };
        assert_eq!(goes_at(told_at(1000)), Some(998 + 600), "no turn followed");
        let turn = |s| match s {
            0..1000 => waits,
            1000..1100 => IN_TURN,
            _ => AT_REST,
        };
        assert_eq!(goes_at(turn), Some(1220));
        assert_eq!(goes_at(|_| waits), Some(3598 + 600), "an hour at most");
        assert_eq!(goes_at(|s| Seen { alive: s < 30, ..waits }), Some(30));
    }

    /// Any notice for the chat counts as untold. One that has nothing to do with the copy
    /// comes long after it was told.
    #[test]
    fn a_later_notice_does_not_begin_its_hour_anew() {
        let another = |s| Seen { untold: (3300..3900).contains(&s), ..BESIDE };
        assert_eq!(goes_at(|s| if s < 600 { IN_TURN } else { another(s) }), Some(600 + 3600));
        assert_eq!(goes_at(|s| if s < 600 { IN_TURN } else { Seen { untold: s > 650, ..AT_REST } }), Some(720), "nor its rest");
    }

    #[test]
    fn it_goes_at_once_with_its_chats_process() {
        assert_eq!(goes_at(|s| Seen { alive: s < 30, ..IN_TURN }), Some(30));
    }

    #[test]
    fn a_copy_that_cannot_be_removed_is_tried_again() {
        let mut copies = Copies::default();
        copies.add("chat", 1, "a");
        copies.add("other", 1, "b");
        let (now, gone) = (Instant::now(), Seen { alive: false, ..AT_REST });
        let (tried, works) = (RefCell::new(Vec::new()), Cell::new(false));
        let mut look = |seen: Seen| {
            let of = |chat: &str, _| if chat == "chat" { seen } else { IN_TURN };
            copies.look_with(now, of, |chat, ticket| {
                tried.borrow_mut().push(format!("{chat} {ticket}"));
                if works.get() {
                    Ok(())
                } else {
                    Err(io::ErrorKind::ResourceBusy.into())
                }
            });
            copies.0.len()
        };
        assert_eq!(look(IN_TURN), 2);
        assert_eq!(look(gone), 2);
        works.set(true);
        assert_eq!((look(IN_TURN), tried.take()), (1, vec!["chat a".to_owned(); 2]));
        copies.forget("other");
        assert!(copies.0.is_empty());
    }

    /// A pasted file stays where a copy goes: by its time, or as a core starts that
    /// knows nothing of that.
    #[test]
    fn a_copy_is_removed_and_a_paste_beside_it_stays() {
        let temp = tempfile::tempdir().unwrap();
        let home = Dir::open_itself(temp.path()).unwrap();
        let store = home.private_child("attachment-records", true).unwrap().unwrap();
        let pasted = prepare_pasted(&home).unwrap();
        let committed = |digit: &str, copy: bool| {
            let t = stage_short(&store, &pasted, "chat", &digit.repeat(32));
            if copy {
                mark(&t.stage_dir).unwrap();
            }
            temp.path().join(wire::PASTED).join(committed_short(t, &pasted))
        };
        let [paste, by_time, by_start] = [("a", false), ("b", true), ("c", true)].map(|(digit, copy)| committed(digit, copy));
        // One that is not there yet leaves its mark as little as its bytes.
        let unfinished = stage_short(&store, &pasted, "chat", &"d".repeat(32));
        mark(&unfinished.stage_dir).unwrap();
        drop(unfinished);
        let records = temp.path().join("attachment-records/chat");
        assert_eq!(std::fs::read_dir(&records).unwrap().count(), 3);

        let public = Ok(Some(pasted));
        remove(&store, &public, "chat", &"b".repeat(32)).unwrap();
        assert!(!by_time.exists() && paste.exists() && by_start.exists());
        remove(&store, &public, "chat", &"b".repeat(32)).unwrap();
        assert!(!sweep(&store, &public, false, SystemTime::now()).unwrap());
        assert!(by_start.exists(), "this core counts its time");
        assert!(!sweep(&store, &public, true, SystemTime::now()).unwrap());
        assert!(!by_start.exists() && paste.exists());
        assert_eq!(std::fs::read_dir(&records).unwrap().count(), 1);
    }
}

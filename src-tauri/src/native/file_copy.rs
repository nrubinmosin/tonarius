//! The window's half of a file between an environment and This PC: the look before the
//! person is asked, at where a file would go or at the one a chat wants, and the copy
//! after their yes. What asks and shows is the window crate's (dialogs/file.rs), what
//! writes and reads is `environments/host_file`. What a guest says is held here to
//! what the person was shown: of a file for Downloads its answers are bytes for the
//! piece that was asked for, of the length that piece has, and nothing else. To a file
//! of This PC's it has no say after the yes.

use crate::corelink::coordinate;
use crate::environments::coordinator::Operation;
use crate::environments::host_file::{self, Answer, Downloads, Judged, Kind, Look, NotSaved, Reading, Refused, Saved, CHUNK};
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use tonarius_window::file_copy::wire::{self, Ended, NotAsked, Piece, Word};
use tonarius_window::file_copy::{
    About, Class, Failure, File, FromPc, Note, Offer, Outcome, Request, ToPc, MAX_FROM_PC, MAX_PATH, PER_ENVIRONMENT,
};

/// What a yes is acted on with, noted at the look.
struct Kept {
    to: Downloads,
    look: Look,
    sha256: [u8; 32],
}

pub(super) fn look(offer: Offer) -> Result<Request, NotAsked> {
    match &offer.about {
        About::Has { .. } => look_in(Downloads::current(judged), offer),
        About::Wants { path } => {
            let judged = coordinate(Operation::JudgeFile { name: path.clone() });
            wanted(judged.and_then(|judged| serde_json::from_value(judged).map_err(|e| e.to_string())), offer)
        }
    }
}

/// A request for a file of This PC's as its core judged it. Where that says no, the
/// chat hears one text for all but the two that its own words bring about: also when
/// the check itself failed or took too long, as that can depend on what is there.
fn wanted(judged: Result<Judged, String>, offer: Offer) -> Result<Request, NotAsked> {
    let found = match judged {
        Ok(Judged::Offer(found)) => found,
        Ok(Judged::Refused(answer @ (Answer::Name | Answer::Protected))) => return Err(NotAsked::Unfit(answer.words().into())),
        Ok(Judged::Refused(_)) => return Err(NotAsked::Missed),
        Err(why) => {
            crate::log::warn("window", &format!("a file an environment wants could not be checked: {why}"));
            return Err(NotAsked::Missed);
        }
    };
    // Shown whole or not at all.
    let shown = |path: &Path| path.to_str().filter(|path| path.chars().nth(MAX_PATH).is_none()).map(str::to_owned).ok_or(NotAsked::Missed);
    let file = File::FromPc(FromPc {
        path: shown(&found.path)?,
        named: found.named.as_deref().map(shown).transpose()?,
        size: found.size,
        changed: since_1970(found.written),
    });
    Ok(Request { id: offer.id, chat: offer.chat, left: offer.left, why: offer.why, file, note: Note::of(found) })
}

/// A Windows file time, 100 ns each since 1601, in milliseconds.
fn since_1970(written: u64) -> i64 {
    (written / 10_000) as i64 - 11_644_473_600_000
}

/// The word of This PC's core on the folder, by its real path.
pub(super) fn judged(path: &Path) -> Result<bool, String> {
    let path = path.to_str().ok_or("a path that is no text")?.to_owned();
    coordinate(Operation::JudgeDownloads { path })?.as_bool().ok_or("no answer to that".into())
}

fn look_in(to: Result<Downloads, NotSaved>, offer: Offer) -> Result<Request, NotAsked> {
    let unfit = |why: NotSaved| NotAsked::Unfit(for_chat(&why));
    let About::Has { name, size, sha256 } = offer.about else { return Err(NotAsked::Invalid) };
    let to = to.map_err(unfit)?;
    let look = to.look(&name, size).map_err(unfit)?;
    let file = File::ToPc(ToPc {
        name: look.wanted.clone(),
        size: look.size,
        kind: look.kind.said_of(&look.wanted),
        class: class(look.kind),
        folder: to.path().to_str().ok_or_else(|| NotAsked::Unfit("The path of Downloads is not one Tonarius can show.".into()))?.to_owned(),
        saved_as: (look.name != look.wanted).then(|| look.name.clone()),
        marked: look.marked,
    });
    let note = Note::of(Kept { to, look, sha256 });
    Ok(Request { id: offer.id, chat: offer.chat, left: offer.left, why: offer.why, file, note })
}

fn class(kind: Kind) -> Class {
    match kind {
        Kind::Text | Kind::Pdf | Kind::Picture | Kind::Document | Kind::Archive => Class::Plain,
        Kind::Program => Class::Program,
        Kind::Installer => Class::Installer,
        Kind::Script => Class::Script,
        Kind::MacroDocument => Class::Macros,
        Kind::WebPage => Class::WebPage,
        Kind::DiskImage => Class::DiskImage,
        // The first is never asked about (`Downloads::look`).
        Kind::Acts | Kind::Dangerous => Class::Dangerous,
        Kind::Unknown => Class::Unknown,
    }
}

/// Windows' own words on a failure stay on this PC: they are in the person's
/// language, and what they name is not the chat's to know. The log has the number.
fn for_chat(why: &NotSaved) -> String {
    match why {
        NotSaved::Windows(error) => {
            let (kind, code) = (error.kind(), error.raw_os_error());
            crate::log::warn("window", &format!("a file from an environment met a Windows error in Downloads: {kind:?}, {code:?}"));
            "Windows did not allow it.".into()
        }
        why => wire::sentence(&why.to_string()),
    }
}

fn failure(why: NotSaved) -> (Failure, String) {
    let says = for_chat(&why);
    let failure = match why {
        NotSaved::Changed => Failure::Changed,
        NotSaved::Full => Failure::NoRoom,
        why => Failure::Other(why.to_string()),
    };
    (failure, says)
}

/// The whole copy a yes allows. `ask` puts a word to the environment and has its
/// answer; `linked`: the link the request came on still stands. It has no deadline
/// as a whole, so that no copy that moves is cut off: `ask` gives each piece its own
/// (`PIECE_WAIT`), and there are 200 at most. It always knows how it ended: the file
/// is in Downloads only once `Saving::finish` says so.
pub(super) fn copy(request: &Request, ask: &dyn Fn(Word) -> Result<Value, String>, linked: &dyn Fn() -> bool) -> Outcome {
    let id = &request.id;
    if !request.file.to_pc() {
        return match request.note.take::<host_file::Offer>() {
            Some(offer) => give(id, &offer, ask, linked),
            None => Outcome::Failed(Failure::Other("This request was answered already.".into())),
        };
    }
    let Some(kept) = request.note.take::<Kept>() else {
        // The copy there was says its own end.
        return Outcome::Failed(Failure::Other("This request was answered already.".into()));
    };
    let copied = pull(id, &kept, ask, linked).map(|saved| (saved, kept.to.path().to_string_lossy().into_owned()));
    let (how, outcome) = match copied {
        Ok((saved, folder)) => (Ended::Saved(saved.name.clone()), Outcome::Saved { folder, name: saved.name }),
        Err((failure, says)) => (Ended::Failed(says), Outcome::Failed(failure)),
    };
    let _ = ask(Word::Ended { id: id.clone(), how });
    outcome
}

/// The copy of a file of This PC's for an environment, which has it only once it says
/// so after the last word: until then the pieces are nothing there.
fn give(id: &str, offer: &host_file::Offer, ask: &dyn Fn(Word) -> Result<Value, String>, linked: &dyn Fn() -> bool) -> Outcome {
    if let Err((failure, says)) = push(id, offer, ask, linked) {
        let _ = ask(Word::Ended { id: id.into(), how: Ended::Failed(says) });
        return Outcome::Failed(failure);
    }
    match ask(Word::Ended { id: id.into(), how: Ended::Sent }) {
        Ok(_) => Outcome::Copied,
        // Its word that it does not have it. Any other error leaves that open.
        Err(why) if [wire::CANCELED, wire::NO_ROOM, wire::NOT_KEPT].contains(&why.as_str()) => Outcome::Failed(lost_after(why, linked).0),
        Err(_) => Outcome::Unsure,
    }
}

fn push(
    id: &str,
    offer: &host_file::Offer,
    ask: &dyn Fn(Word) -> Result<Value, String>,
    linked: &dyn Fn() -> bool,
) -> Result<(), (Failure, String)> {
    let lost = |why| lost(why, linked);
    // The yes goes first, as for a file to This PC. To begin can take as long as a
    // file that is only online takes to come.
    ask(Word::Allowed { id: id.into() }).map_err(lost)?;
    let lost = |why| lost_after(why, linked);
    // All of it first: the environment sets the pace of what follows, and would else say
    // how long nobody can write to the person's file.
    let _room = Room::take(offer.size).ok_or_else(|| (Failure::Other(NO_MEMORY.into()), NO_MEMORY.to_owned()))?;
    let bytes = Reading::begin(offer).and_then(Reading::whole).map_err(refused)?;
    // The name the chat knows it by: where a link led on, the other one is not its
    // to know.
    let path = offer.named.as_ref().unwrap_or(&offer.path);
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    ask(Word::Sends { id: id.into(), name, size: offer.size }).map_err(lost)?;
    for (index, piece) in (0..).zip(bytes.chunks(CHUNK)) {
        ask(Word::Put { id: id.into(), index, data: wire::encoded(piece) }).map_err(lost)?;
    }
    Ok(())
}

const TOO_SLOW: &str = "It took too long to read the file, which can be one that is kept online, and the environment waited no longer. \
                        The chat can ask again.";
const NO_MEMORY: &str = "Tonarius is copying as many files of this PC as it can at a time. The chat can ask again in a few minutes.";
/// The most that all files on their way to environments may take in memory: those of two
/// environments with all their requests allowed at once, each of the largest size.
const IN_MEMORY: u64 = 2 * PER_ENVIRONMENT as u64 * MAX_FROM_PC;
static TAKEN: AtomicU64 = AtomicU64::new(0);

/// Room in memory for one file, until its copy is over.
struct Room(u64);

impl Room {
    fn take(size: u64) -> Option<Self> {
        let more = |taken: u64| taken.checked_add(size).filter(|taken| *taken <= IN_MEMORY);
        TAKEN.try_update(Ordering::Relaxed, Ordering::Relaxed, more).ok().map(|_| Self(size))
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        TAKEN.fetch_sub(self.0, Ordering::Relaxed);
    }
}

/// What the person sees of a refusal after their yes is why it really was, and what
/// the chat hears is one of its fixed texts.
fn refused(why: Refused) -> (Failure, String) {
    let failure = match why.answer {
        Answer::Changed => Failure::Changed,
        Answer::Busy | Answer::NotFetched => Failure::Other(why.answer.words().into()),
        _ => Failure::Other(format!("Tonarius did not copy it: {}.", why.reason)),
    };
    crate::log::warn("window", &format!("an allowed file did not go to its environment: {}", why.reason));
    (failure, why.answer.words().into())
}

/// Why a word to the environment came to nothing, for the person and for the chat.
fn lost(why: String, linked: &dyn Fn() -> bool) -> (Failure, String) {
    let other = |says: &str| (Failure::Other(says.into()), says.to_owned());
    match why.as_str() {
        wire::CANCELED => (Failure::Canceled, why),
        wire::CHANGED => failure(NotSaved::Changed),
        wire::NO_ROOM => (Failure::NoRoom, why),
        wire::NOT_KEPT => other(wire::NOT_KEPT),
        _ if !linked() => (Failure::Link, "The link to the PC was lost.".into()),
        _ if why.starts_with(crate::corelink::NO_ANSWER) => other("The environment did not answer in time."),
        _ => other("The environment stopped the copy."),
    }
}

/// The same once the yes to a file of This PC's was taken. From then on its chat takes
/// nothing back: only its core does, when it has heard nothing for too long.
fn lost_after(why: String, linked: &dyn Fn() -> bool) -> (Failure, String) {
    if why == wire::CANCELED {
        return (Failure::Other(TOO_SLOW.into()), why);
    }
    lost(why, linked)
}

fn pull(id: &str, kept: &Kept, ask: &dyn Fn(Word) -> Result<Value, String>, linked: &dyn Fn() -> bool) -> Result<Saved, (Failure, String)> {
    let lost = |why| lost(why, linked);
    // The yes goes first: a chat that knows of none waits on when the rest fails.
    ask(Word::Allowed { id: id.into() }).map_err(lost)?;
    let mut saving = kept.to.save(&kept.look, kept.sha256).map_err(failure)?;
    let mut left = kept.look.size;
    for index in 0..wire::pieces(kept.look.size) {
        let answer = ask(Word::Chunk { id: id.into(), index }).map_err(lost)?;
        let bytes = Piece::deserialize(&answer).ok().and_then(|piece| piece.bytes());
        let bytes = bytes.filter(|bytes| bytes.len() as u64 == left.min(CHUNK as u64)).ok_or_else(|| failure(NotSaved::Changed))?;
        left -= bytes.len() as u64;
        saving = saving.chunk(&bytes).map_err(failure)?;
    }
    if !linked() {
        return Err(lost(String::new()));
    }
    saving.finish().map_err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::environments::host_file::Pc;
    use crate::file_copy::tests::{Guest, SHELF};
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::cell::RefCell;
    use std::fs;
    use std::time::Duration;

    fn offer(name: &str, bytes: &[u8]) -> Offer {
        Offer {
            id: "1a".repeat(16),
            chat: "c-report".into(),
            left: Duration::from_secs(600),
            why: "It is done.".into(),
            about: About::Has { name: name.into(), size: bytes.len() as u64, sha256: Sha256::digest(bytes).into() },
        }
    }

    fn asked(folder: &Path, name: &str, bytes: &[u8]) -> Request {
        look_in(Downloads::open(folder, |_| Ok(true)), offer(name, bytes)).unwrap()
    }

    fn names(folder: &Path) -> Vec<String> {
        fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
    }

    /// The environment's own end with a file of these bytes, and the request the
    /// window makes of its offer. `from` keeps the file's folder.
    fn guest(folder: &Path, bytes: &[u8]) -> (tempfile::TempDir, Guest, Request) {
        let from = crate::file_copy::tests::folder();
        let path = from.path().join("a.txt");
        fs::write(&path, bytes).unwrap();
        let guest = Guest::offers(path.to_str().unwrap());
        let request = look_in(Downloads::open(folder, |_| Ok(true)), guest.offer.clone()).unwrap();
        (from, guest, request)
    }

    #[test]
    fn a_copy_is_asked_for_piece_by_piece_and_its_end_is_told() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.txt"), "older").unwrap();
        for (bytes, name) in [(vec![7; 2 * CHUNK + 1], "a (2).txt"), (vec![7; CHUNK], "a (3).txt"), (Vec::new(), "a (4).txt")] {
            let (_from, guest, request) = guest(dir.path(), &bytes);
            assert!(request.valid());
            let File::ToPc(file) = &request.file else { panic!() };
            assert_eq!((file.name.as_str(), file.saved_as.as_deref(), file.class), ("a.txt", Some(name), Class::Plain));
            assert_eq!(Path::new(&file.folder).file_name(), dir.path().file_name());
            let heard = RefCell::new(Vec::new());
            let ask = |word: Word| {
                heard.borrow_mut().push(word.clone());
                guest.word(word)
            };
            assert_eq!(copy(&request, &ask, &|| true), Outcome::Saved { folder: file.folder.clone(), name: name.into() });
            assert_eq!(fs::read(dir.path().join(name)).unwrap(), bytes);
            let id = request.id.clone();
            let mut words = vec![Word::Allowed { id: id.clone() }];
            words.extend((0..wire::pieces(bytes.len() as u64)).map(|index| Word::Chunk { id: id.clone(), index }));
            words.push(Word::Ended { id, how: Ended::Saved(name.into()) });
            assert_eq!(heard.take(), words);
            // The same yes again copies nothing, and has no word on the copy there was.
            assert!(matches!(copy(&request, &ask, &|| true), Outcome::Failed(Failure::Other(_))));
            assert!(heard.borrow().is_empty());
            assert_eq!(guest.told().unwrap()["saved"], name);
        }
        assert_eq!(names(dir.path()).len(), 4);
    }

    /// The environment's own end with a wish for the file at `path`, and the request
    /// the window makes of This PC's core's word on it.
    fn wish(pc: &Pc, path: &Path) -> (Guest, Request) {
        let guest = Guest::wants(path.to_str().unwrap());
        // As it comes over the link to that core.
        let judged = serde_json::from_value(json!(Judged::Offer(pc.offer(path).unwrap()))).map_err(|e| e.to_string());
        let request = wanted(judged, guest.offer.clone()).unwrap();
        assert!(request.valid());
        (guest, request)
    }

    #[test]
    fn a_file_of_this_pcs_goes_piece_by_piece_and_is_there_once_the_environment_says_so() {
        let pc = Pc::new();
        for size in [0, 1, 2 * CHUNK + 1] {
            let bytes: Vec<u8> = (0..size).map(|n| (n % 251) as u8).collect();
            let path = pc.file(r"Work\plan.txt", &bytes);
            let (guest, request) = wish(&pc, &path);
            let File::FromPc(file) = &request.file else { panic!() };
            assert_eq!((Path::new(&file.path), &file.named, file.size), (path.as_path(), &None, size as u64));
            let written = fs::metadata(&path).unwrap().modified().unwrap();
            let written = written.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            assert_eq!(file.changed, written);

            assert!(guest.shelf.lock().unwrap().name.is_empty(), "the look tells the environment nothing");
            assert_eq!(copy(&request, &|word| guest.word(word), &|| true), Outcome::Copied);
            assert_eq!(guest.shelf.lock().unwrap().bytes, bytes);
            assert_eq!(guest.told().unwrap()["path"], format!("{SHELF}plan.txt"));
            // The same yes again gives nothing.
            let silent = |word: Word| -> Result<Value, String> { panic!("{word:?}") };
            assert!(matches!(copy(&request, &silent, &|| true), Outcome::Failed(Failure::Other(_))));
        }
    }

    /// The environment has the name its chat wrote, and the person is shown both.
    #[test]
    fn where_a_link_led_on_the_environment_does_not_hear_of_it() {
        let pc = Pc::new();
        let real = pc.file(r"Work\in\plan.txt", b"x");
        crate::checkout::link_dir(&pc.path("link"), &pc.path(r"Work\in"));
        let named = pc.path(r"link\plan.txt");
        let (guest, request) = wish(&pc, &named);
        let File::FromPc(file) = &request.file else { panic!() };
        assert_eq!((Path::new(&file.path), file.named.as_deref()), (real.as_path(), named.to_str()));
        let heard = RefCell::new(String::new());
        let ask = |word: Word| {
            heard.borrow_mut().push_str(&json!(word).to_string());
            guest.word(word)
        };
        assert_eq!(copy(&request, &ask, &|| true), Outcome::Copied);
        assert!(heard.borrow().contains("plan.txt") && !heard.borrow().contains("Work"), "{}", heard.borrow());
        fs::remove_dir(pc.path("link")).unwrap();
    }

    #[test]
    fn an_allowed_file_that_is_another_by_now_is_not_given() {
        let pc = Pc::new();
        let path = pc.file(r"Work\plan.txt", b"agreed");
        let told = |guest: &Guest, says: &str| {
            let told = guest.told().unwrap_err();
            assert!(told.starts_with("The user said yes, but nothing was copied: ") && told.contains(says), "{told}");
            assert!(!told.contains("Work"), "{told}");
            let shelf = guest.shelf.lock().unwrap();
            assert!(!shelf.there && shelf.bytes.is_empty());
        };
        let (guest, request) = wish(&pc, &path);
        fs::write(&path, "agreed and more").unwrap();
        assert_eq!(copy(&request, &|word| guest.word(word), &|| true), Outcome::Failed(Failure::Changed));
        told(&guest, "changed after the user was asked");

        let (guest, request) = wish(&pc, &path);
        let writer = fs::OpenOptions::new().append(true).open(&path).unwrap();
        assert!(matches!(copy(&request, &|word| guest.word(word), &|| true), Outcome::Failed(Failure::Other(_))));
        told(&guest, "Another program has the file open");
        drop(writer);
        let (guest, request) = wish(&pc, &path);
        assert_eq!(copy(&request, &|word| guest.word(word), &|| true), Outcome::Copied);
        guest.told().unwrap();
    }

    /// The person sees "copied" only on the environment's word, and neither side
    /// claims to know what it cannot.
    #[test]
    fn a_file_of_this_pcs_that_did_not_arrive_is_not_said_to_have() {
        let pc = Pc::new();
        let path = pc.file(r"Work\plan.txt", &vec![7; CHUNK + 10]);
        for (says, failure) in [(wire::NO_ROOM, Failure::NoRoom), (wire::NOT_KEPT, Failure::Other(wire::NOT_KEPT.into()))] {
            // At its first piece, and at its end.
            for last in [false, true] {
                let (guest, request) = wish(&pc, &path);
                let ask = |word: Word| {
                    let now = if last { matches!(word, Word::Ended { .. }) } else { matches!(word, Word::Put { .. }) };
                    if now {
                        guest.shelf.lock().unwrap().fails = Some(says);
                    }
                    guest.word(word)
                };
                assert_eq!(copy(&request, &ask, &|| true), Outcome::Failed(failure.clone()));
                assert!(guest.told().unwrap_err().ends_with(says));
            }
        }
        // The chat took it back before the yes came, or its core waited no longer: for a
        // file that is slow to come, or for a piece.
        for at in ["allowed", "sends", "put"] {
            let (guest, request) = wish(&pc, &path);
            let ask = |word: Word| {
                if json!(word)["op"] == at {
                    guest.gives_up();
                }
                guest.word(word)
            };
            let why = if at == "allowed" { Failure::Canceled } else { Failure::Other(TOO_SLOW.into()) };
            assert_eq!(copy(&request, &ask, &|| true), Outcome::Failed(why), "{at}");
            assert!(guest.shelf.lock().unwrap().bytes.is_empty());
        }
        // The link goes: before the end it is known that nothing is there, and at it
        // nothing is.
        for last in [false, true] {
            let (guest, request) = wish(&pc, &path);
            let ask = |word: Word| match word {
                Word::Put { index: 1, .. } if !last => Err("the core attachment changed".into()),
                Word::Ended { .. } => Err("the core attachment changed".into()),
                word => guest.word(word),
            };
            let expected = if last { Outcome::Unsure } else { Outcome::Failed(Failure::Link) };
            assert_eq!(copy(&request, &ask, &|| false), expected);
        }
    }

    /// However slowly the environment takes the pieces, the file is the person's again.
    #[test]
    fn a_file_of_this_pcs_is_open_to_all_once_it_has_been_read() {
        let pc = Pc::new();
        let path = pc.file(r"Work\plan.txt", &vec![7; CHUNK + 10]);
        let (guest, request) = wish(&pc, &path);
        let ask = |word: Word| {
            if matches!(word, Word::Sends { .. }) {
                fs::write(&path, "written meanwhile").unwrap();
                fs::remove_file(&path).unwrap();
            }
            guest.word(word)
        };
        assert_eq!(copy(&request, &ask, &|| true), Outcome::Copied);
        assert_eq!(guest.shelf.lock().unwrap().bytes, vec![7; CHUNK + 10], "and the copy is what was allowed");
    }

    /// Other tests copy at the same time, a few MiB at most.
    #[test]
    fn the_files_on_their_way_have_a_bounded_room_in_memory() {
        assert!(Room::take(IN_MEMORY + 1).is_none() && Room::take(u64::MAX).is_none());
        let most = IN_MEMORY - 16 * CHUNK as u64;
        let held = Room::take(most).unwrap();
        assert!(Room::take(MAX_FROM_PC).is_none());
        drop(held);
        drop(Room::take(most).unwrap());
    }

    /// Which of the reasons it was would tell a chat what is on this PC.
    #[test]
    fn a_chat_hears_one_text_of_a_file_it_cannot_have() {
        let pc = Pc::new();
        let offer = |path: &str| Offer { about: About::Wants { path: path.into() }, ..offer("a", b"x") };
        let asked = |judged| wanted(judged, offer(r"D:\Work\a.txt")).unwrap_err();
        assert_eq!(asked(Ok(Judged::Refused(Answer::Unavailable))), NotAsked::Missed);
        assert_eq!(asked(Err("no answer in 10000 ms".into())), NotAsked::Missed);
        for answer in [Answer::Name, Answer::Protected] {
            assert_eq!(asked(Ok(Judged::Refused(answer))), NotAsked::Unfit(answer.words().into()));
        }
        // One that cannot be shown whole is not asked about.
        let mut found = pc.offer(&pc.file(r"Work\a.txt", b"x")).unwrap();
        found.path = Path::new(r"D:\").join("x".repeat(MAX_PATH));
        assert_eq!(asked(Ok(Judged::Offer(found))), NotAsked::Missed);
        assert_eq!((since_1970(116_444_736_000_000_000), since_1970(0)), (0, -11_644_473_600_000));
    }

    /// What goes wrong on This PC goes wrong at once for the chat too, whether or
    /// not it heard of the yes: else it waits out its time.
    #[test]
    fn a_copy_that_cannot_begin_is_told_at_once() {
        let dir = tempfile::tempdir().unwrap();
        for yes_arrives in [true, false] {
            let (_from, guest, request) = guest(dir.path(), b"x");
            let mut kept = request.note.take::<Kept>().unwrap();
            kept.look.size = u64::MAX;
            let request = Request { note: Note::of(kept), ..request };
            let ask = |word: Word| match word {
                Word::Allowed { .. } if !yes_arrives => Err(format!("{} 20000 ms", crate::corelink::NO_ANSWER)),
                word => guest.word(word),
            };
            let Outcome::Failed(why) = copy(&request, &ask, &|| true) else { panic!("it was saved") };
            assert_eq!(why == Failure::NoRoom, yes_arrives);
            let told = guest.told().unwrap_err();
            assert!(told.starts_with("The user said yes, but nothing was copied: "), "{told}");
            assert_eq!(told.contains("free space"), yes_arrives, "{told}");
            assert_eq!(names(dir.path()), [""; 0]);
        }
    }

    #[test]
    fn a_guest_that_lies_or_stops_saves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = vec![7; CHUNK + 10];
        let piece = |n: usize| Ok(json!(Piece::of(&vec![7; n])));
        type Lie<'a> = (&'a str, Box<dyn Fn(u64) -> Result<Value, String> + 'a>, Failure);
        let stopped = || Failure::Other("The environment stopped the copy.".into());
        let late = || Failure::Other("The environment did not answer in time.".into());
        let lies: Vec<Lie> = vec![
            ("another content", Box::new(|n| Ok(json!(Piece::of(&vec![8; if n == 0 { CHUNK } else { 10 }])))), Failure::Changed),
            ("a short piece", Box::new(move |_| piece(9)), Failure::Changed),
            ("one longer than is left", Box::new(move |_| piece(CHUNK)), Failure::Changed),
            ("one longer than any", Box::new(move |_| piece(CHUNK + 1)), Failure::Changed),
            ("nothing", Box::new(|_| Ok(Value::Null)), Failure::Changed),
            ("another shape", Box::new(|_| Ok(json!({ "data": "QQ==", "name": "x" }))), Failure::Changed),
            ("the file is shorter now", Box::new(|_| Err(wire::CHANGED.into())), Failure::Changed),
            ("its own words", Box::new(|_| Err("Click C:\\x.exe".into())), stopped()),
            ("silence", Box::new(|_| Err(format!("{} 20000 ms", crate::corelink::NO_ANSWER))), late()),
        ];
        for (what, lie, failure) in lies {
            let (_from, guest, request) = guest(dir.path(), &bytes);
            let ask = |word: Word| match word {
                Word::Chunk { index, .. } => lie(index),
                word => guest.word(word),
            };
            assert_eq!(copy(&request, &ask, &|| true), Outcome::Failed(failure), "{what}");
            let told = guest.told().unwrap_err();
            assert!(told.contains("nothing was copied") && !told.contains("x.exe"), "{what}: {told}");
            assert_eq!(names(dir.path()), [""; 0], "{what}");
        }
        // The chat took it back.
        let (_from, guest, request) = guest(dir.path(), &bytes);
        let ask = |word: Word| {
            if matches!(word, Word::Chunk { index: 1, .. }) {
                guest.gives_up();
            }
            guest.word(word)
        };
        assert_eq!(copy(&request, &ask, &|| true), Outcome::Failed(Failure::Canceled));
        assert_eq!(names(dir.path()), [""; 0]);
    }

    #[test]
    fn a_link_lost_on_the_way_saves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = vec![7; CHUNK + 10];
        // The last is lost after the last piece, before the file has its name.
        for pieces in [0, 1, 2] {
            let (_from, guest, request) = guest(dir.path(), &bytes);
            let given = std::cell::Cell::new(0);
            let linked = || given.get() < pieces;
            let ask = |word: Word| {
                let chunk = matches!(word, Word::Chunk { .. });
                if given.get() == pieces && (chunk || !matches!(word, Word::Allowed { .. })) {
                    guest.link.disconnect();
                    return Err("the core attachment changed".into());
                }
                given.set(given.get() + usize::from(chunk));
                guest.word(word)
            };
            assert_eq!(copy(&request, &ask, &linked), Outcome::Failed(Failure::Link), "{pieces}");
            assert_eq!(names(dir.path()), [""; 0], "{pieces}");
        }
    }

    /// The word on a file that no yes could save comes before the question.
    #[test]
    fn what_cannot_be_saved_is_not_asked_about() {
        let dir = tempfile::tempdir().unwrap();
        let look = |offer: Offer| look_in(Downloads::open(dir.path(), |_| Ok(true)), offer);
        let unfit = |asked: Result<Request, NotAsked>, says: &str| {
            assert!(matches!(asked, Err(NotAsked::Unfit(why)) if why.contains(says)), "{says}");
        };
        unfit(look(offer("desktop.ini", b"x")), ".zip");
        let large = About::Has { name: "a.zip".into(), size: (100 << 20) + 1, sha256: [0; 32] };
        unfit(look(Offer { about: large, ..offer("a.zip", b"x") }), "larger than 100 MiB");
        unfit(look_in(Downloads::open(dir.path(), |_| Ok(false)), offer("a.txt", b"x")), "inside a folder of Tonarius's");
        unfit(look_in(Downloads::open(dir.path(), |_| Err("no core".into())), offer("a.txt", b"x")), "could not check");
        let secret = std::io::Error::other("D:\\Somewhere\\else");
        assert_eq!(for_chat(&NotSaved::Windows(secret)), "Windows did not allow it.");
        assert_eq!(names(dir.path()), [""; 0]);
    }

    #[test]
    fn each_type_has_the_words_the_dialog_has_for_it() {
        let dir = tempfile::tempdir().unwrap();
        for (name, class, kind) in [
            ("a.pdf", Class::Plain, "PDF (.pdf)"),
            ("a.pdf.exe", Class::Program, "Program (.exe)"),
            ("a.msi", Class::Installer, "Installer (.msi)"),
            ("a.ps1", Class::Script, "Script (.ps1)"),
            ("a.docm", Class::Macros, "Document that can hold macros (.docm)"),
            ("a.htm", Class::WebPage, "Web page (.htm)"),
            ("a.iso", Class::DiskImage, "Disk image (.iso)"),
            ("a.reg", Class::Dangerous, "A type Windows calls dangerous (.reg)"),
            ("Makefile", Class::Unknown, "A type Tonarius does not know"),
        ] {
            let request = asked(dir.path(), name, b"x");
            let File::ToPc(file) = &request.file else { panic!() };
            assert_eq!((file.class, file.kind.as_str()), (class, kind), "{name}");
            assert!(request.valid(), "{name}");
        }
    }
}

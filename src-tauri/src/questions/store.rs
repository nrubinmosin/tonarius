//! Where question pages and a person's answers to them are kept: the folder
//! `question-pages` of the data folder, one folder in it for each page, by its
//! id:
//!
//! | File | |
//! | --- | --- |
//! | `page.json` | the page and where it came from, written once and last, so that a page is there whole or not at all |
//! | `picture-<n>.png` | its pictures, from 1, in its order |
//! | `state.json` | when it was last opened and whether it ever was, whether it is pinned, which answers were sent, which are being sent and as which submission; with a count of its writes |
//! | `answers-<revision>.json` | the answers, all of them in each; the newest two, the ones last sent and the ones being sent |
//! | `removed` | the page is being taken away: what is left of it goes at the next look |
//!
//! **Nothing is lost unsaid.** Every file is written beside its name, flushed
//! and then renamed (`put`), so a name stands on a whole file or on none. The
//! JSON files begin with a digest of the rest all the same, as a drive may do
//! what it likes: one that does not hold counts as broken, never as what it
//! says. An edit is a file of its own, never written over the one before.
//! Where the newest does not read, the one before it is given, with word of
//! that (`Opened::recovered`). A write that was cut short just before its
//! rename, or whose rename a power cut undid, is finished from the file beside
//! it if that is whole, and for the state the newer of the two (`settle`).
//!
//! **Nobody's edit is written over unseen.** An edit names the revision it was
//! made from, and is refused where another came since, one that does not read
//! included.
//!
//! Everything goes through a handle on the folder, which has to be this user's
//! alone, and no link is followed in it. What is there and not of the forms
//! above is left alone.
//!
//! One lock holds over each call. A call flushes files, which may take seconds
//! on a slow drive: none is for the window's thread.

use super::copy::{Copied, Sent};
use super::page::{hex, Page, Submission, PICTURES_MAX};
use super::picture::KEPT_MAX;
use crate::held::{Dir, EntryKind};
use crate::uninstall::hex as is_hex;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tonarius_window::question_pages::{Removed, Unsent};

/// One of Tonarius's own names in the data folder (paths.rs).
pub(crate) const PAGES_DIR: &str = "question-pages";
const PAGE: &str = "page.json";
const STATE: &str = "state.json";
const REMOVED: &str = "removed";

/// How long a page is kept after it was last opened.
pub(super) const KEPT_MS: u64 = 90 * 24 * 60 * 60 * 1000;
/// What one answer may say in words.
pub(super) const WORDS_MAX: usize = 32 << 10;
/// A revision of the answers, as its file has it.
pub(super) const ANSWERS_MAX: usize = 128 << 10;
/// Room held for each page's answers from the start: the newest two revisions,
/// the one sent and the one being sent. So a page that was taken can always be
/// answered.
pub(super) const ANSWERS_ROOM: u64 = 4 * ANSWERS_MAX as u64;
/// How many of the newest revisions stay where the state does not read, which
/// says what was sent.
pub(super) const UNSURE_KEPT: usize = 8;
/// A page's JSON at the most its texts escape to, and with room to spare.
const PAGE_MAX: u64 = 2 << 20;
const STATE_MAX: u64 = 4 << 10;
/// What a page that cannot be looked at now is taken to weigh, with as many
/// answers as `drop_older` leaves.
const WEIGHT_MAX: u64 = PAGE_MAX + STATE_MAX + (PICTURES_MAX * KEPT_MAX + (UNSURE_KEPT + 1) * ANSWERS_MAX) as u64;
const ASKER_MAX: usize = 256;

/// The chat that asks, by what tells it from any other for good: a page is
/// kept under it, and the same `requestKey` of two chats, or of two
/// conversations in one, is two keys. None is looked up here: the caller
/// vouches for them, from the hub's own record of the session and never from
/// the tool's arguments. A page whose chat or environment is gone stays as it
/// was.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Asker {
    /// The id of a Docker environment, as this PC has it; None for This PC.
    pub environment: Option<String>,
    pub chat: String,
    /// The one the page was asked in, as `submission::Ask::Send` names it:
    /// answers go into no other.
    pub conversation: String,
}

impl Asker {
    pub fn is_same_chat(&self, other: &Asker) -> bool {
        (&self.environment, &self.chat) == (&other.environment, &other.chat)
    }
}

/// The person's answer to one item.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Answer {
    pub item: String,
    pub option: Option<String>,
    /// The answer in words, or a comment to the option, or one without it.
    pub words: String,
}

#[derive(Debug)]
pub(crate) enum Problem {
    /// The chat gave this `requestKey` to a page with other content.
    Conflict,
    /// There is no room for another page.
    Full,
    /// There is no such page, or it was removed.
    Gone,
    /// The page is there and does not read.
    Broken,
    /// The answers are at this revision, which is not the one the edit was
    /// made from: nothing was written.
    Stale(u64),
    /// Not what the page can take.
    Unfit(&'static str),
    /// What the system said is in the log, and not in what this says: it may
    /// have a path or an access list in it.
    Storage(io::Error),
    /// The same as a page was to be kept, where it may be there all the same:
    /// kept by this call, or by an earlier one.
    Untold(io::Error),
}

impl Problem {
    /// Why a page stays.
    pub(super) const ON_THEIR_WAY: Problem =
        Problem::Unfit("its answers are on their way into the chat. Wait for them, or take them back on the page");

    fn untold(e: io::Error) -> Problem {
        crate::log::warn("questions", &format!("whether a question page was kept cannot be told: {e}"));
        Problem::Untold(e)
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::Conflict => f.write_str("this requestKey was given to a page with other content"),
            Problem::Full => f.write_str("there is no room for another question page"),
            Problem::Gone => f.write_str("the question page is not there any more"),
            Problem::Broken => f.write_str("the question page does not read"),
            Problem::Stale(_) => f.write_str("the answers were changed elsewhere since"),
            Problem::Unfit(why) => f.write_str(why),
            Problem::Storage(_) | Problem::Untold(_) => f.write_str("question pages cannot be kept or read now (Tonarius's log says why)"),
        }
    }
}

impl From<io::Error> for Problem {
    fn from(e: io::Error) -> Self {
        crate::log::warn("questions", &format!("question pages cannot be kept or read: {e}"));
        Problem::Storage(e)
    }
}

/// What a page was kept as.
#[derive(Debug, PartialEq)]
pub(crate) struct Receipt {
    pub id: String,
    /// Not there before: the same page handed over again is not.
    pub new: bool,
}

/// A page in a list.
#[derive(Debug, PartialEq)]
pub(crate) struct Row {
    pub id: String,
    /// None where the page does not read now: only its id is known then, and
    /// it can still be removed.
    pub page: Option<Head>,
    /// In milliseconds of the PC's clock, as every time here.
    pub opened: u64,
    pub pinned: bool,
    /// The highest there is, as in `Opened`.
    pub revision: u64,
    /// The person opened it once.
    pub seen: bool,
    /// Some answers of it reached the chat.
    pub sent: bool,
    /// There are answers, or changes to them, that did not reach the chat as
    /// far as is known (`unsent`).
    pub unsent: bool,
    /// Some are on their way, as far as is known.
    pub sending: bool,
    /// There is something to copy (`Store::copied`).
    pub copies: bool,
}

impl Row {
    /// What goes with the page that did not reach the chat.
    pub fn loses(&self) -> Option<Unsent> {
        self.unsent.then_some(Unsent { revision: self.revision, sending: self.sending })
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Head {
    pub asker: Asker,
    pub title: String,
    pub created: u64,
    pub items: usize,
    pub answered: usize,
}

#[derive(Debug)]
pub(crate) struct Opened {
    pub asker: Asker,
    pub created: u64,
    pub page: Page,
    /// In the order of `Page::pictures`; None for one that does not read.
    pub pictures: Vec<Option<Vec<u8>>>,
    /// The highest revision there is, 0 before the first: the next edit is made
    /// from it.
    pub revision: u64,
    pub answers: Vec<Answer>,
    /// That revision does not read: these are the answers of an older one.
    /// Saved, changed or not, they are a revision of their own.
    pub recovered: bool,
    /// The revision last sent, and its answers where they still read.
    pub sent: Option<(u64, Option<Vec<Answer>>)>,
    /// The same of the one that `mark_sending` named, where neither
    /// `mark_sent` nor `give_up_sending` came after it: it may have reached the
    /// chat or not.
    pub sending: Option<(u64, Option<Vec<Answer>>)>,
    /// What that send is named to the chat's core.
    pub submission: Option<String>,
    pub opened: u64,
    pub pinned: bool,
}

/// `page.json`.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Kept {
    version: u32,
    asker: Asker,
    key: String,
    content: String,
    created: u64,
    page: Page,
}

const VERSION: u32 = 1;

/// `state.json`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct State {
    /// One more at each write: of two files the newer is known by it.
    count: u64,
    /// As the page was kept, until the person opens it.
    opened: u64,
    /// The person opened it.
    seen: bool,
    pinned: bool,
    /// The last revision of the answers that was sent, 0 for none.
    sent: u64,
    /// The one being sent, 0 for none.
    sending: u64,
    /// The name of that send, as `mark_sending` made it up.
    submission: Option<String>,
}

impl State {
    /// The send of `revision` is over, if that is the one.
    fn over(&mut self, revision: u64) {
        if self.sending == revision {
            (self.sending, self.submission) = (0, None);
        }
    }
}

/// `answers-<revision>.json`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Revision {
    revision: u64,
    /// The one the edit was made from.
    base: u64,
    saved: u64,
    answers: Vec<Answer>,
}

/// The answers as they are now.
struct Current {
    /// The newest that reads, or none at revision 0.
    last: Revision,
    /// The highest revision there ever was, as far as can be told: whatever has
    /// its name now, and one that was sent or is being sent even where nothing
    /// has it any more. The next is one more, so that none is taken for it.
    highest: u64,
}

/// A file as it was found: one that cannot be looked at now is an error instead.
enum Found<T> {
    Absent,
    Whole(T),
    /// Cut, changed, open to others, a link, or of another version.
    Broken,
}

impl<T> Found<T> {
    fn whole(self) -> Option<T> {
        match self {
            Found::Whole(it) => Some(it),
            _ => None,
        }
    }
}

/// How much room pages may take, the room held for their answers included.
#[derive(Clone, Copy)]
pub(super) struct Room {
    pub all: u64,
    /// The pages of one environment's chats.
    pub environment: u64,
}

/// There is one for a data folder, in the window's process alone: its lock is
/// what keeps two calls apart, and another process's would not know of it.
pub(crate) struct Store {
    pub(super) data: PathBuf,
    room: Room,
    one: Mutex<()>,
}

/// Whether `name` is a page's folder by its name.
pub(crate) fn is_page(name: &str) -> bool {
    is_hex(name, 32)
}

/// Whether a file in a page's folder is Tonarius's, by its name.
pub(crate) fn is_file(name: &str) -> bool {
    let picture = || name.strip_prefix("picture-").and_then(|name| name.strip_suffix(".png"));
    [PAGE, STATE, REMOVED].contains(&name)
        || revision_of(name).is_some()
        || picture().is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'8']))
}

fn picture_file(n: usize) -> String {
    format!("picture-{n}.png")
}

fn answers_file(revision: u64) -> String {
    format!("answers-{revision:010}.json")
}

fn revision_of(name: &str) -> Option<u64> {
    let digits = name.strip_prefix("answers-")?.strip_suffix(".json")?;
    let revision = digits.bytes().all(|b| b.is_ascii_digit()).then(|| digits.parse().ok())??;
    (answers_file(revision) == name).then_some(revision)
}

/// The file that `name` is being written for (`put`).
fn target_of(name: &str) -> Option<&str> {
    let (target, id) = name.strip_suffix(".tmp")?.rsplit_once('.')?;
    (is_hex(id, 16) && is_file(target)).then_some(target)
}

/// The digest of the rest, a line feed, and the rest.
fn seal(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let json = serde_json::to_vec(value)?;
    Ok([hex(&Sha256::digest(&json)).as_bytes(), b"\n", &json].concat())
}

fn unseal(bytes: &[u8]) -> Option<&[u8]> {
    let (digest, json) = bytes.split_at_checked(64)?;
    let json = json.strip_prefix(b"\n")?;
    (hex(&Sha256::digest(json)).as_bytes() == digest).then_some(json)
}

/// A point where a run may end: a test ends it there, and nothing is written or
/// removed from then on.
fn alive() -> io::Result<()> {
    #[cfg(test)]
    return super::tests::alive();
    #[cfg(not(test))]
    Ok(())
}

/// Writes `name` in `dir`, whole and on disk, or leaves it as it was.
fn put(dir: &Dir, name: &str, bytes: &[u8], replace: bool) -> io::Result<()> {
    use std::io::Write;
    alive()?;
    let tmp = format!("{name}.{}.tmp", crate::secret::random_hex(8));
    let file = dir.create_new(&tmp, true)?;
    let write = || {
        alive()?;
        let (one, other) = bytes.split_at(bytes.len() / 2);
        (&file).write_all(one)?;
        alive()?;
        (&file).write_all(other)?;
        flush(&file, name)?;
        alive()?;
        dir.rename(dir, &file, &tmp, name, replace)
    };
    if let Err(e) = write() {
        if alive().is_ok() {
            dir.remove_file(&file, &tmp);
        }
        return Err(e);
    }
    sync(dir)?;
    alive()
}

/// What is in `file` on disk, before it takes the name `name`.
fn flush(file: &std::fs::File, name: &str) -> io::Result<()> {
    crate::secret::flush(file, Path::new(name))?;
    #[cfg(test)]
    super::tests::flushed(name);
    Ok(())
}

/// A folder's entries on disk (secret.rs `sync_dir`).
fn sync(dir: &Dir) -> io::Result<()> {
    #[cfg(unix)]
    return dir.sync();
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

fn read(dir: &Dir, name: &str, most: u64) -> io::Result<Found<Vec<u8>>> {
    use std::io::Read;
    let file = match dir.open_file(name) {
        Ok(Some(file)) => file,
        Ok(None) => return Ok(Found::Absent),
        // A link or a folder.
        Err(e) if e.kind() == io::ErrorKind::InvalidInput => return Ok(Found::Broken),
        Err(e) => return Err(e),
    };
    if crate::secret::private_file(&file)?.is_err() {
        return Ok(Found::Broken);
    }
    let mut bytes = Vec::new();
    file.take(most + 1).read_to_end(&mut bytes)?;
    Ok(if bytes.len() as u64 > most { Found::Broken } else { Found::Whole(bytes) })
}

fn sealed<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    serde_json::from_slice(unseal(bytes)?).ok()
}

fn read_sealed<T: DeserializeOwned>(dir: &Dir, name: &str, most: u64) -> io::Result<Found<T>> {
    Ok(match read(dir, name, most)? {
        Found::Whole(bytes) => match sealed(&bytes) {
            Some(it) => Found::Whole(it),
            None => Found::Broken,
        },
        Found::Absent => Found::Absent,
        Found::Broken => Found::Broken,
    })
}

/// The most bytes that the file `name` of Tonarius's has.
fn most_of(name: &str) -> u64 {
    match name {
        PAGE => PAGE_MAX,
        STATE | REMOVED => STATE_MAX,
        _ if revision_of(name).is_some() => ANSWERS_MAX as u64,
        _ => KEPT_MAX as u64,
    }
}

/// The files of Tonarius's in a page's folder, by name.
fn files(dir: &Dir) -> io::Result<BTreeSet<String>> {
    let entries = dir.entries()?.into_iter();
    Ok(entries.filter(|(name, kind)| *kind == EntryKind::File && is_file(name)).map(|(name, _)| name).collect())
}

/// Sees to what a run that ended in a write left: under the lock nobody is
/// writing. A whole file whose name is not there takes it, as it may have had
/// it before a power cut, and so does a state newer than the one there; any
/// other goes, and one that is larger than its name may be is not whole.
/// `REMOVED` has nothing in it to be whole by, and is written for one thing
/// only.
fn settle(dir: &Dir) -> io::Result<()> {
    for (name, kind) in dir.entries()? {
        let Some(target) = target_of(&name).filter(|_| kind == EntryKind::File) else { continue };
        let beside = read(dir, &name, most_of(target))?.whole();
        // A picture is held against the page's digest as it is read.
        let whole = target == REMOVED || beside.as_ref().is_some_and(|bytes| target.ends_with(".png") || unseal(bytes).is_some());
        let newer = match beside.as_deref().filter(|_| target == STATE).and_then(sealed::<State>) {
            Some(beside) => match read_sealed::<State>(dir, STATE, STATE_MAX)? {
                Found::Whole(there) => beside.count > there.count,
                Found::Absent | Found::Broken => true,
            },
            None => false,
        };
        alive()?;
        if newer || (whole && matches!(read(dir, target, 0)?, Found::Absent)) {
            let file = dir.open_to_settle(&name)?.ok_or(io::ErrorKind::NotFound)?;
            // It reads, and may still be in the system's memory alone: the run
            // that wrote it may have ended before its flush.
            flush(&file, target)?;
            alive()?;
            dir.rename(dir, &file, &name, target, newer)?;
            sync(dir)?;
        } else {
            dir.remove_single_file(&name)?;
        }
    }
    Ok(())
}

fn page_of(dir: &Dir) -> io::Result<Found<Kept>> {
    Ok(match read_sealed::<Kept>(dir, PAGE, PAGE_MAX)? {
        Found::Whole(kept) if kept.version != VERSION => Found::Broken,
        found => found,
    })
}

/// A state that does not read is that of a pinned page with nothing sent: both
/// keep it here.
fn state_of(dir: &Dir) -> io::Result<State> {
    let lost = State { count: 0, opened: 0, seen: true, pinned: true, sent: 0, sending: 0, submission: None };
    Ok(read_sealed(dir, STATE, STATE_MAX)?.whole().unwrap_or(lost))
}

fn revision(dir: &Dir, number: u64) -> io::Result<Option<Revision>> {
    let found = read_sealed::<Revision>(dir, &answers_file(number), ANSWERS_MAX as u64)?;
    Ok(found.whole().filter(|it| it.revision == number))
}

/// The revisions whose names are taken, and by what, the highest last. A link or
/// a folder in the place of answers is not theirs, and says that they are lost.
fn revisions(dir: &Dir) -> io::Result<Vec<(u64, EntryKind)>> {
    let entries = dir.entries()?.into_iter();
    let mut taken: Vec<_> = entries.filter_map(|(name, kind)| Some((revision_of(&name)?, kind))).collect();
    taken.sort_unstable_by_key(|(number, _)| *number);
    Ok(taken)
}

fn highest(taken: &[(u64, EntryKind)], state: &State) -> u64 {
    taken.last().map_or(0, |(number, _)| *number).max(state.sent).max(state.sending)
}

fn answers_of(dir: &Dir, state: &State) -> io::Result<Current> {
    let taken = revisions(dir)?;
    let highest = highest(&taken, state);
    let mut current = Current { last: Revision { revision: 0, base: 0, saved: 0, answers: Vec::new() }, highest };
    for (number, _) in taken.into_iter().rev() {
        if let Some(last) = revision(dir, number)? {
            current.last = last;
            break;
        }
    }
    Ok(current)
}

/// The room that the page in `dir` takes.
fn weight(dir: &Dir) -> io::Result<u64> {
    let (mut page, mut answers) = (0, 0);
    for name in files(dir)? {
        let size = match dir.open_file(&name)? {
            Some(file) => file.metadata()?.len(),
            None => 0,
        };
        *(if revision_of(&name).is_some() { &mut answers } else { &mut page }) += size;
    }
    Ok(page + ANSWERS_ROOM.max(answers))
}

/// Takes a page's folder away. First the page takes the name `REMOVED`, which
/// needs no room on a full drive: however far this comes after that, the page
/// is gone and the next look goes on.
fn clear(root: &Dir, id: &str) -> io::Result<()> {
    let Some(dir) = root.child_dir(id, false)? else { return Ok(()) };
    if !files(&dir)?.contains(REMOVED) {
        alive()?;
        if dir.move_file(PAGE, &dir, REMOVED).is_err() {
            // It is not there, or is none of Tonarius's.
            put(&dir, REMOVED, b"", false)?;
        }
        sync(&dir)?;
    }
    sweep(root, id, dir)
}

/// Whether nothing is left of a page but what a next look takes away.
fn is_gone(root: &Dir, id: &str) -> bool {
    match root.child_dir(id, false) {
        Ok(None) => true,
        Ok(Some(dir)) => files(&dir).is_ok_and(|files| files.is_empty() || files.contains(REMOVED)),
        Err(_) => false,
    }
}

/// What is not Tonarius's stays, and the folder with it.
fn sweep(root: &Dir, id: &str, dir: Dir) -> io::Result<()> {
    let ours = |dir: &Dir| {
        let entries = dir.entries()?.into_iter();
        let ours = entries.filter(|(name, kind)| *kind == EntryKind::File && (is_file(name) || target_of(name).is_some()));
        Ok::<Vec<String>, io::Error>(ours.map(|(name, _)| name).filter(|name| name != REMOVED).collect())
    };
    for name in ours(&dir)? {
        alive()?;
        dir.remove_single_file(&name)?;
    }
    if !ours(&dir)?.is_empty() {
        return Err(io::Error::other("a file of the page is in use"));
    }
    alive()?;
    dir.remove_single_file(REMOVED)?;
    alive()?;
    if dir.entries()?.is_empty() {
        let same = dir.id()?;
        drop(dir);
        // An empty folder is no page: one that is held open may stay.
        if root.remove_empty_child(id, &same).is_ok() {
            sync(root)?;
        }
    }
    Ok(())
}

/// The folder of the page `id`, what an ended run left in it seen to; None
/// where there is no page. One with answers and without its page is there, and
/// broken: the answers are not to go unsaid.
fn page_dir(root: &Dir, id: &str) -> io::Result<Option<Dir>> {
    let Some(dir) = (if is_page(id) { root.child_dir(id, false)? } else { None }) else { return Ok(None) };
    if !files(&dir)?.contains(REMOVED) {
        settle(&dir)?;
    }
    let own = files(&dir)?;
    // A link or a folder in the page's place, too: whose it is, the person is
    // to see.
    let page = !own.is_empty() && dir.entries()?.iter().any(|(name, _)| name == PAGE);
    if own.contains(REMOVED) || !(page || own.iter().any(|name| revision_of(name).is_some())) {
        sweep(root, id, dir)?;
        return Ok(None);
    }
    Ok(Some(dir))
}

/// The ids of the pages in the store's folder.
fn ids(root: &Dir) -> io::Result<Vec<String>> {
    let entries = root.entries()?.into_iter();
    Ok(entries.filter(|(name, kind)| *kind == EntryKind::Directory && is_page(name)).map(|(name, _)| name).collect())
}

impl Store {
    pub fn new(data: &Path) -> Store {
        Store { data: data.to_path_buf(), room: Room { all: 256 << 20, environment: 64 << 20 }, one: Mutex::new(()) }
    }

    #[cfg(test)]
    pub(super) fn with_room(data: &Path, room: Room) -> Store {
        Store { room, ..Store::new(data) }
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.one.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The store's folder, held open and shown to be this user's alone; None
    /// where there is none and it is not to be made.
    fn root(&self, make: bool) -> io::Result<Option<Dir>> {
        let data = Dir::open_followed(&self.data)?;
        let root = if make { Some(data.own_child_dir(PAGES_DIR)?) } else { data.child_dir(PAGES_DIR, false)? };
        let Some(root) = root else { return Ok(None) };
        if let Err(why) = crate::secret::private_folder(&root)? {
            return Err(io::Error::other(format!("{PAGES_DIR} is not this user's alone ({why})")));
        }
        if make {
            sync(&data)?;
        }
        Ok(Some(root))
    }

    /// The folder of the page `id`, with the store's.
    fn there(&self, id: &str) -> Result<(Dir, Dir), Problem> {
        let root = self.root(false)?.ok_or(Problem::Gone)?;
        match page_dir(&root, id) {
            Ok(Some(dir)) => Ok((root, dir)),
            Err(e) if !is_gone(&root, id) => Err(e.into()),
            _ => Err(Problem::Gone),
        }
    }

    /// Keeps a page, on disk before this returns. The same page of the same
    /// chat under the same key is the one that is there. Where there is no
    /// room this one is refused: none that is kept goes for it. That `asker` is
    /// the chat that asks is the caller's word, and not looked at here.
    pub fn keep(&self, asker: &Asker, page: &Submission) -> Result<Receipt, Problem> {
        let parts = asker.environment.iter().chain([&asker.chat, &asker.conversation]);
        if parts.clone().any(|part| part.is_empty() || part.len() > ASKER_MAX) {
            return Err(Problem::Unfit("the chat that asks has no proper name"));
        }
        let _one = self.lock();
        // Until it is known that the page is not there, an earlier call may have
        // kept it.
        let root = self.root(true).map_err(Problem::untold)?.ok_or(Problem::Gone)?;
        // By what makes it the same page, so that it is found without a look
        // at the others.
        let mut id = Sha256::new();
        for part in [asker.environment.as_deref().unwrap_or_default(), &asker.chat, &asker.conversation, &page.key] {
            id.update((part.len() as u64).to_le_bytes());
            id.update(part);
        }
        let id = hex(&id.finalize()[..16]);
        if let Some(dir) = page_dir(&root, &id).map_err(Problem::untold)? {
            return match page_of(&dir).map_err(Problem::untold)? {
                Found::Whole(kept) if kept.content == page.content => Ok(Receipt { id, new: false }),
                Found::Whole(_) => Err(Problem::Conflict),
                _ => Err(Problem::Broken),
            };
        }

        let now = crate::throttle::now_ms();
        let kept = seal(&Kept {
            version: VERSION,
            asker: asker.clone(),
            key: page.key.clone(),
            content: page.content.clone(),
            created: now,
            page: page.page.clone(),
        })?;
        if kept.len() as u64 > PAGE_MAX {
            return Err(Problem::Unfit("the page is too large"));
        }
        let state = seal(&State { count: 1, opened: now, seen: false, pinned: false, sent: 0, sending: 0, submission: None })?;
        let needs = (kept.len() + state.len() + page.pictures.iter().map(Vec::len).sum::<usize>()) as u64 + ANSWERS_ROOM;
        tidy_in(&root)?;
        let (mut all, mut environment) = (needs, needs);
        for other in ids(&root)? {
            let (weight, of) = match page_dir(&root, &other) {
                Ok(None) => continue,
                Ok(Some(dir)) => (weight(&dir).unwrap_or(WEIGHT_MAX), page_of(&dir).ok().and_then(Found::whole)),
                Err(_) => (WEIGHT_MAX, None),
            };
            all += weight;
            // One that does not say whose it is may be anyone's.
            if of.is_none_or(|kept| kept.asker.environment == asker.environment) {
                environment += weight;
            }
        }
        if all > self.room.all || (asker.environment.is_some() && environment > self.room.environment) {
            return Err(Problem::Full);
        }

        alive()?;
        let dir = root.own_child_dir(&id)?;
        sync(&root)?;
        for (at, picture) in page.pictures.iter().enumerate() {
            put(&dir, &picture_file(at + 1), picture, true)?;
        }
        put(&dir, STATE, &state, true)?;
        if let Err(e) = put(&dir, PAGE, &kept, false) {
            // It may have its name for all that, or be whole beside it, and the
            // next look takes it up (`settle`).
            let named = |name: &str| name == PAGE || target_of(name) == Some(PAGE);
            let there = dir.entries().map_or(true, |entries| entries.iter().any(|(name, _)| named(name)));
            return Err(if there { Problem::untold(e) } else { e.into() });
        }
        Ok(Receipt { id, new: true })
    }

    /// The pages of one chat, or all of them, the last opened first. One that
    /// does not read now is among all, and of no chat.
    pub fn list(&self, asker: Option<&Asker>) -> Result<Vec<Row>, Problem> {
        let _one = self.lock();
        let Some(root) = self.root(false)? else { return Ok(Vec::new()) };
        let mut rows = Vec::new();
        for id in ids(&root)? {
            let row = match page_dir(&root, &id) {
                Ok(None) => continue,
                Ok(Some(dir)) => row(&dir, &id).unwrap_or_else(|_| unread(&id)),
                Err(_) if is_gone(&root, &id) => continue,
                Err(_) => unread(&id),
            };
            if asker.is_none_or(|asker| row.page.as_ref().is_some_and(|page| page.asker.is_same_chat(asker))) {
                rows.push(row);
            }
        }
        rows.sort_by(|a, b| b.opened.cmp(&a.opened).then_with(|| a.id.cmp(&b.id)));
        Ok(rows)
    }

    /// The page with its answers. That it was opened is said by
    /// `mark_opened`, once it is shown.
    pub fn open(&self, id: &str) -> Result<Opened, Problem> {
        let _one = self.lock();
        let (_, dir) = self.there(id)?;
        opened(&dir)
    }

    /// The highest revision of its answers there is, as `save` counts.
    pub fn highest(&self, id: &str) -> Result<u64, Problem> {
        let _one = self.lock();
        let (_, dir) = self.there(id)?;
        Ok(highest(&revisions(&dir)?, &state_of(&dir)?))
    }

    /// Saves the person's answers, all of them as they are now, made from the
    /// revision `base`: on disk before this returns, with the revision they
    /// are. The same edit sent again is the one that was saved. `base` is held
    /// against the highest revision there is, whether that reads or not: who
    /// never saw it is told (`Stale`), and who was given older answers for it
    /// (`Opened::recovered`) goes on from there.
    pub fn save(&self, id: &str, base: u64, answers: Vec<Answer>) -> Result<u64, Problem> {
        let _one = self.lock();
        let (_, dir) = self.there(id)?;
        let page = page_of(&dir)?.whole().ok_or(Problem::Broken)?.page;
        let answers = fitting(&page, answers)?;
        let state = state_of(&dir)?;
        let Current { last, highest } = answers_of(&dir, &state)?;
        // Older answers that stand in for the newest are not them.
        let same = last.revision == highest && last.answers == answers;
        if base != highest {
            return if same && base == last.base { Ok(highest) } else { Err(Problem::Stale(highest)) };
        }
        if same {
            return Ok(highest);
        }
        let next = highest.checked_add(1).ok_or(Problem::Broken)?;
        let next = Revision { revision: next, base, saved: crate::throttle::now_ms(), answers };
        let bytes = seal(&next)?;
        if bytes.len() > ANSWERS_MAX {
            return Err(Problem::Unfit("the answers are too long in all"));
        }
        match put(&dir, &answers_file(next.revision), &bytes, false) {
            // Another process's: there is one window for a data folder, but it
            // costs nothing not to go by that.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(Problem::Stale(answers_of(&dir, &state)?.highest)),
            put => put?,
        }
        // The answers are saved, whatever comes of this.
        let _ = drop_older(&dir, last.revision);
        Ok(next.revision)
    }

    /// The page was shown to the person: it is kept for 90 days from now.
    /// Whether that was for the first time.
    pub fn mark_opened(&self, id: &str) -> Result<bool, Problem> {
        let mut first = false;
        self.change(id, |state| {
            // A clock that went back takes nothing off.
            state.opened = state.opened.max(crate::throttle::now_ms());
            first = !std::mem::replace(&mut state.seen, true);
        })?;
        Ok(first)
    }

    /// A pinned page never goes by itself.
    pub fn pin(&self, id: &str, pinned: bool) -> Result<(), Problem> {
        self.change(id, |state| state.pinned = pinned)
    }

    /// To be called before these answers go to the chat: they stay as they are,
    /// however many edits come, until `mark_sent` or `give_up_sending`. One
    /// revision at a time. Returns the name of the send, on disk before it is
    /// used: the same revision again is the same send, under the same name, so
    /// that the chat's core can tell that it had it already.
    pub fn mark_sending(&self, id: &str, revision: u64) -> Result<String, Problem> {
        let _one = self.lock();
        let (_, dir) = self.there(id)?;
        sendable(&dir, revision)?;
        let State { sending, submission, .. } = state_of(&dir)?;
        if ![0, revision].contains(&sending) {
            return Err(Problem::Unfit("other answers are still being sent"));
        }
        let name = submission.filter(|_| sending == revision).unwrap_or_else(|| crate::secret::random_hex(16));
        change(&dir, |state| (state.sending, state.submission) = (revision, Some(name.clone())))?;
        Ok(name)
    }

    /// These answers reached the chat. What was saved since is unsent. The ones
    /// being sent read as they went, and have arrived whether they still do or not.
    pub fn mark_sent(&self, id: &str, revision: u64) -> Result<(), Problem> {
        let _one = self.lock();
        let (_, dir) = self.there(id)?;
        if revision == 0 || state_of(&dir)?.sending != revision {
            sendable(&dir, revision)?;
        }
        change(&dir, |state| {
            state.sent = state.sent.max(revision);
            state.over(revision);
        })
    }

    /// These answers did not reach the chat, and are not being sent any more.
    pub fn give_up_sending(&self, id: &str, revision: u64) -> Result<(), Problem> {
        self.change(id, |state| state.over(revision))
    }

    fn change(&self, id: &str, change_it: impl FnOnce(&mut State)) -> Result<(), Problem> {
        let _one = self.lock();
        let (_, dir) = self.there(id)?;
        change(&dir, change_it)
    }

    /// Takes the page and its answers away for good, pinned or broken as it may
    /// be: by the person's word alone, and no more with it than they `agreed`
    /// to. They were asked by a list that may be older than what is here, so
    /// what goes unsent is looked at under the same lock. Refused where a send is
    /// under way, unless it `rests` on that word; of a page that does not read
    /// nobody can ask after it.
    pub fn remove(&self, id: &str, agreed: Option<Unsent>, rests: bool) -> Result<Removed, Problem> {
        let _one = self.lock();
        let (root, dir) = self.there(id)?;
        let row = row(&dir, id).unwrap_or_else(|_| unread(id));
        if row.sending && row.page.is_some() && !rests {
            return Err(Problem::ON_THEIR_WAY);
        }
        if let Some(unsent) = row.loses().filter(|unsent| agreed != Some(*unsent)) {
            return Ok(Removed::Asks { unsent });
        }
        drop(dir);
        match clear(&root, id) {
            Err(e) if !is_gone(&root, id) => Err(e.into()),
            _ => Ok(Removed::Removed),
        }
    }

    /// The page with its pictures and the answers as they are now, for a copy of
    /// it (`Copied::html`). Where the page does not read, the answers come
    /// without it.
    pub fn copied(&self, id: &str) -> Result<Copied, Problem> {
        let _one = self.lock();
        let (_, dir) = self.there(id)?;
        let page = page_of(&dir)?.whole().map(|kept| kept.page);
        let state = state_of(&dir)?;
        let Current { last, highest } = answers_of(&dir, &state)?;
        if page.is_none() && last.revision == 0 {
            return Err(Problem::Broken);
        }
        Ok(Copied {
            pictures: page.as_ref().map_or(Ok(Vec::new()), |page| pictures_of(&dir, page))?,
            page,
            recovered: highest > last.revision,
            sent: match state {
                State { sending: 1.., .. } => Sent::Untold,
                State { sent: 0, .. } => Sent::Never,
                State { sent, .. } if sent == last.revision => Sent::These,
                _ => Sent::Others,
            },
            answers: last.answers,
        })
    }

    /// Takes away the pages whose time is over, and what runs that ended left;
    /// how many pages went. To be called as the window starts and once a day.
    pub fn tidy(&self) -> Result<usize, Problem> {
        let _one = self.lock();
        Ok(self.root(false)?.map_or(Ok(0), |root| tidy_in(&root))?)
    }
}

/// One that cannot be looked at now stays, and is no reason not to go on.
fn tidy_in(root: &Dir) -> io::Result<usize> {
    let mut gone = 0;
    for id in ids(root)? {
        let over = || page_dir(root, &id)?.map_or(Ok(false), |dir| is_over(&dir));
        if over().unwrap_or(false) && clear(root, &id).is_ok() {
            gone += 1;
        }
    }
    if gone > 0 {
        crate::log::info("questions", &format!("{gone} question page(s) went, 90 days after they were last opened"));
    }
    Ok(gone)
}

/// Whether a page may go by itself: the page and its state read, it is not
/// pinned, nothing in it is `unsent`, and it was not opened for `KEPT_MS`. A
/// clock that went back makes it none older.
fn is_over(dir: &Dir) -> io::Result<bool> {
    let (Found::Whole(_), Found::Whole(state)) = (page_of(dir)?, read_sealed::<State>(dir, STATE, STATE_MAX)?) else { return Ok(false) };
    let age = crate::throttle::now_ms().saturating_sub(state.opened);
    Ok(!state.pinned && age >= KEPT_MS && !unsent(&state, &answers_of(dir, &state)?))
}

/// Whether there are answers, or changes to them, that did not reach the chat
/// as far as is known: one still being sent counts. Where none were ever sent
/// and the newest say nothing, there is nothing to send.
fn unsent(state: &State, answers: &Current) -> bool {
    let emptied = state.sent == 0 && answers.last.revision == answers.highest && answers.last.answers.is_empty();
    state.sending != 0 || (answers.highest > state.sent && !emptied)
}

/// Refuses what does not read: nobody could say what was sent.
fn sendable(dir: &Dir, number: u64) -> Result<(), Problem> {
    revision(dir, number)?.map(|_| ()).ok_or(Problem::Unfit("there are no such answers, or they do not read"))
}

fn change(dir: &Dir, change: impl FnOnce(&mut State)) -> Result<(), Problem> {
    let before = state_of(dir)?;
    let mut state = before.clone();
    if state.opened == 0 {
        // Lost: unpinned, the page is to have its 90 days all the same.
        state.opened = crate::throttle::now_ms();
    }
    change(&mut state);
    if state != before {
        state.count = before.count.saturating_add(1);
        put(dir, STATE, &seal(&state)?, true)?;
    }
    Ok(())
}

/// Takes away the answers before the revision `last`, but for those last sent
/// and those being sent. Where the state does not read, which those are is not
/// known, and the newest `UNSURE_KEPT` stay. One that cannot go now, as it is
/// held open, keeps none of the others: it goes at a later edit.
fn drop_older(dir: &Dir, last: u64) -> io::Result<()> {
    let state = read_sealed::<State>(dir, STATE, STATE_MAX)?.whole();
    let files = revisions(dir)?.into_iter().filter(|(_, kind)| *kind == EntryKind::File);
    let numbers: Vec<u64> = files.map(|(number, _)| number).collect();
    let unsure = &numbers[numbers.len().saturating_sub(UNSURE_KEPT)..];
    for number in &numbers {
        let stays = match &state {
            Some(state) => [state.sent, state.sending].contains(number),
            None => unsure.contains(number),
        };
        if *number < last && !stays {
            alive()?;
            let _ = dir.remove_single_file(&answers_file(*number));
        }
    }
    Ok(())
}

/// The row of a page that cannot be looked at now: it may have anything in it.
fn unread(id: &str) -> Row {
    Row {
        id: id.to_owned(),
        page: None,
        opened: 0,
        pinned: true,
        revision: 0,
        seen: true,
        sent: false,
        unsent: true,
        sending: false,
        copies: false,
    }
}

fn row(dir: &Dir, id: &str) -> io::Result<Row> {
    let state = state_of(dir)?;
    let answers = answers_of(dir, &state)?;
    let page = page_of(dir)?.whole().map(|kept| Head {
        asker: kept.asker,
        created: kept.created,
        items: kept.page.items().count(),
        answered: answers.last.answers.len(),
        title: kept.page.title,
    });
    Ok(Row {
        id: id.to_owned(),
        copies: page.is_some() || answers.last.revision > 0,
        page,
        opened: state.opened,
        pinned: state.pinned,
        revision: answers.highest,
        seen: state.seen,
        sent: state.sent != 0,
        unsent: unsent(&state, &answers),
        sending: state.sending != 0,
    })
}

/// In the page's order; None for one that does not read.
fn pictures_of(dir: &Dir, page: &Page) -> io::Result<Vec<Option<Vec<u8>>>> {
    let mut pictures = Vec::new();
    for (at, picture) in page.pictures().enumerate() {
        let bytes = read(dir, &picture_file(at + 1), KEPT_MAX as u64)?.whole();
        pictures.push(bytes.filter(|bytes| hex(&Sha256::digest(bytes)) == picture.sha256));
    }
    Ok(pictures)
}

fn opened(dir: &Dir) -> Result<Opened, Problem> {
    let Kept { asker, created, page, .. } = page_of(dir)?.whole().ok_or(Problem::Broken)?;
    let pictures = pictures_of(dir, &page)?;
    let state = state_of(dir)?;
    let Current { last, highest } = answers_of(dir, &state)?;
    let at = |number: u64| match number {
        0 => Ok::<_, io::Error>(None),
        number => Ok(Some((number, revision(dir, number)?.map(|it| it.answers)))),
    };
    let (sent, sending) = (at(state.sent)?, at(state.sending)?);
    Ok(Opened {
        asker,
        created,
        page,
        pictures,
        revision: highest,
        answers: last.answers,
        recovered: highest > last.revision,
        sent,
        sending,
        submission: state.submission,
        opened: state.opened,
        pinned: state.pinned,
    })
}

/// The answers in the page's order, those that say nothing left out.
fn fitting(page: &Page, answers: Vec<Answer>) -> Result<Vec<Answer>, Problem> {
    let mut given = std::collections::HashMap::new();
    for answer in answers {
        if given.insert(answer.item.clone(), answer).is_some() {
            return Err(Problem::Unfit("an item has two answers"));
        }
    }
    let mut fitting = Vec::new();
    for item in page.items() {
        let Some(answer) = given.remove(&item.id) else { continue };
        if answer.option.as_ref().is_some_and(|option| !item.options.iter().any(|known| known.id == *option)) {
            return Err(Problem::Unfit("an answer has an option that the item does not have"));
        }
        if answer.words.len() > WORDS_MAX {
            return Err(Problem::Unfit("an answer is too long"));
        }
        if answer.option.is_some() || !answer.words.trim().is_empty() {
            fitting.push(answer);
        }
    }
    if given.is_empty() {
        Ok(fitting)
    } else {
        Err(Problem::Unfit("an answer is to an item that the page does not have"))
    }
}

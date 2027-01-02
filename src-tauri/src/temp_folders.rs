//! The folders Tonarius makes for chats that are to have one of their own ("Temporary
//! folder" in New chat): where they go, which there are, and their deletion, which
//! only a person asks for. Nothing here deletes or reminds by itself.
//!
//! A folder is Tonarius's to offer and to delete only by the record of its making
//! (`RECORDS`, in the data folder): the folder it was made in, and its identity on
//! its drive. So one that came from elsewhere is never taken for one of them,
//! whatever its name; one renamed in its place is found again; and one moved
//! elsewhere is neither offered nor deleted until it is back. The record names the
//! parent, so that folders made before the place changed stay known.
//!
//! What a run that ends leaves, step by step:
//!
//! - made, and not on record yet: an empty folder that is never offered or deleted;
//! - on record, and no chat started in it: a folder without a chat, like any other;
//! - its deletion noted, and nothing gone yet: a folder like any other, once the next
//!   look has found all in it that was there (`Record::entries`);
//! - its deletion begun: the rest of it, listed as one whose deletion did not finish
//!   (`Record::going`), to be deleted again;
//! - deleted, and still on record: dropped from the record with the next look.

use crate::held::Dir;
use crate::paths::path_key;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tonarius_window::temp_folders::{ChatFolders, TempFolder, TempFolderSize, TempFolders};

/// In the data folder.
pub(crate) const RECORDS: &str = "temporary-folders.json";
const RECORDS_MAX: u64 = 4 << 20;

/// The last name of each folder that temporary folders were ever made in. A record
/// that names another parent is not Tonarius's.
const PLACE: &str = "tonarius-temp";
const PLACE_IN_TEMP: &str = "tonarius-chats";

/// A CLI that just ended can take a moment to let go of its folder.
const LOOK_TIME: Duration = Duration::from_secs(2);
const TRY_AGAIN: Duration = Duration::from_millis(250);

/// Where new temporary folders go. This alone decides it, and a setting for the
/// folder that agents work in is to be read here once there is one: no folder made
/// before then is lost, as each record names its own parent.
///
/// `tonarius-temp` beside the accounts folder in Documents; for an accounts folder
/// the person chose, `temp/tonarius-chats` beside it, or `tonarius-temp` where beside
/// it is the top of a drive. In an environment `~/projects/tonarius-temp`, which is in
/// its volume.
fn place() -> Result<PathBuf, String> {
    if let Some(volume) = crate::core_volume::root() {
        return Ok(volume.join("projects").join(PLACE));
    }
    let settings = crate::settings::known()?;
    place_beside(settings.accounts_root.as_deref().map(Path::new), crate::accounts::default_accounts_root())
}

pub(crate) fn place_beside(chosen: Option<&Path>, default: Result<PathBuf, String>) -> Result<PathBuf, String> {
    let same = |a: &Path, b: &Path| path_key(&a.to_string_lossy()) == path_key(&b.to_string_lossy());
    let Some(chosen) = chosen.filter(|chosen| !default.as_ref().is_ok_and(|default| same(chosen, default))) else {
        return Ok(default?.with_file_name(PLACE));
    };
    let beside = chosen.parent().ok_or_else(|| {
        format!(
            "Temporary folders go beside the accounts folder, and {} is a whole drive. Choose a folder on it for the accounts.",
            chosen.display()
        )
    })?;
    Ok(match beside.parent() {
        Some(_) => beside.join("temp").join(PLACE_IN_TEMP),
        None => beside.join(PLACE),
    })
}

/// Why no temporary folder is made in `place`.
fn closed(place: &Path) -> Option<String> {
    let why = crate::agents::inside_tonarius(place)?;
    Some(format!("Temporary folders would go in {}, which {why}. Choose another accounts folder in Settings.", place.display()))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    /// `Dir::lasting_id`. A copy of it, and one restored from a backup, have another:
    /// they are not known for Tonarius's, and never deleted.
    id: String,
    /// The folder it was made in, every link on the way to it followed.
    parent: PathBuf,
    /// Its name there when last seen, and those it had before: chats may name it by
    /// one of them.
    name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    former: Vec<String>,
    made_ms: u64,
    /// Its deletion was begun.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    going: bool,
    /// How many files and folders were in it as that was noted. None once some are
    /// known to have gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    entries: Option<u64>,
}

impl Record {
    fn path(&self) -> PathBuf {
        self.parent.join(&self.name)
    }

    fn is(&self, dir: &Dir) -> io::Result<bool> {
        Ok(dir.lasting_id()?.as_deref() == Some(&self.id))
    }

    fn sound(&self) -> bool {
        // None is made on a share, and to look there would be to ask a host for it.
        if crate::boundary::on_a_share(&self.parent.to_string_lossy()) {
            return false;
        }
        let own = self.parent.file_name().is_some_and(|name| [PLACE, PLACE_IN_TEMP].iter().any(|own| name.eq_ignore_ascii_case(own)));
        let plain = crate::boundary::absolute(&self.path().to_string_lossy()).is_ok_and(|path| path.parent() == Some(&self.parent));
        // An agent of an environment can write this file, and there is one place there.
        let here = crate::core_volume::root().is_none_or(|volume| self.parent == volume.join("projects").join(PLACE));
        own && plain && here
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Records {
    version: u32,
    folders: Vec<Record>,
}

const VERSION: u32 = 1;

enum Found {
    Here {
        parent: Dir,
        /// The folder itself. While it is held, no other gets its inode.
        dir: Dir,
        name: String,
    },
    /// The folder it was made in is there, and nothing is at its name there.
    Gone,
    /// It cannot be told, and why: the folder it was made in cannot be looked into, or
    /// something else is at its name.
    Away(String),
}

/// What is looked for by the folders it works in.
struct Use {
    who: Who,
    at: Seen,
}

#[derive(Clone)]
enum Who {
    Chat(String),
    Session,
    Helper,
    /// A folder of Tonarius's own (`agents::own_places`), as a sentence.
    Tonarius(&'static str),
}

/// A path as it is compared with a temporary folder: as written, as it leads, and by
/// the identity of each folder on the way. So it is found over a link, a letter
/// `subst` made or another mount of it, too.
struct Seen {
    keys: [String; 2],
    ids: Vec<String>,
    /// Of a path on a share, which is not looked at: its names. A temporary folder's is
    /// one nothing else has.
    names: Vec<String>,
}

/// The identities of folders already looked at.
type Ids = HashMap<PathBuf, Option<String>>;

impl Seen {
    fn of(path: &Path, ids: &mut Ids) -> Seen {
        let written = key(path);
        if crate::boundary::on_a_share(&path.to_string_lossy()) {
            let names = path.components().map(|part| path_key(&part.as_os_str().to_string_lossy())).collect();
            return Seen { keys: [written.clone(), written], ids: Vec::new(), names };
        }
        let real = crate::library::resolved(path);
        let on_the_way = real
            .ancestors()
            .filter_map(|dir| ids.entry(dir.to_owned()).or_insert_with(|| crate::held::lasting_id_at(dir)).clone())
            .collect();
        Seen { keys: [written, key(&real)], ids: on_the_way, names: Vec::new() }
    }

    fn in_folder(&self, record: &Record) -> bool {
        let matches = |name| {
            let folder = key(&record.parent.join(name));
            self.keys.iter().any(|at| crate::agents::within(at, &folder)) || self.names.contains(&path_key(name))
        };
        self.ids.contains(&record.id)
            || matches(record.name.as_str())
            || record.former.iter().any(|name| {
                matches(name)
                    && walk(&record.parent)
                        .is_ok_and(|parent| parent.glance(name, false).is_err_and(|e| e.kind() == io::ErrorKind::NotFound))
            })
    }
}

/// A path as two are compared, without the verbatim prefix a resolved one has on
/// Windows.
fn key(path: &Path) -> String {
    crate::agents::place_key(path)
}

/// The folders whose deletion runs: no session starts in one (`being_deleted`), and a
/// count of what is in one ends.
static CLOSING: Mutex<Vec<Record>> = Mutex::new(Vec::new());
static ONE: Mutex<()> = Mutex::new(());

fn closing() -> MutexGuard<'static, Vec<Record>> {
    CLOSING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `folder` is or is in a temporary folder that is being deleted now.
pub(crate) fn being_deleted(folder: &Path) -> bool {
    let closing = closing().clone();
    if closing.is_empty() {
        return false;
    }
    let at = Seen::of(folder, &mut Ids::new());
    closing.iter().any(|record| at.in_folder(record))
}

struct Closing(String);

impl Closing {
    fn of(record: &Record) -> Result<Closing, String> {
        let mut closing = closing();
        if closing.iter().any(|other| other.id == record.id) {
            return Err(format!("{} is being deleted already.", record.path().display()));
        }
        closing.push(record.clone());
        Ok(Closing(record.id.clone()))
    }
}

impl Drop for Closing {
    fn drop(&mut self) {
        closing().retain(|record| record.id != self.0);
    }
}

fn closes(id: &str) -> bool {
    closing().iter().any(|record| record.id == id)
}

#[cfg(test)]
type Meanwhile = Box<dyn FnOnce(&Path)>;

#[cfg(test)]
thread_local! {
    /// Run once with the folder, when its next deletion was noted and nothing went yet.
    static BEFORE_REMOVAL: std::cell::Cell<Option<Meanwhile>> = const { std::cell::Cell::new(None) };
    /// And when it is open for its next count.
    static WHILE_COUNTED: std::cell::Cell<Option<Meanwhile>> = const { std::cell::Cell::new(None) };
}

/// The records of one data folder.
struct Keeper {
    data: PathBuf,
}

impl Keeper {
    fn now() -> Keeper {
        Keeper { data: crate::paths::data_dir() }
    }

    fn file(&self) -> PathBuf {
        self.data.join(RECORDS)
    }

    /// One that does not read is never written over: it is all that tells the folders
    /// from others.
    fn read(&self) -> Result<Records, String> {
        let unread = |why: String| format!("The list of temporary folders could not be read, so none is made or deleted: {why}");
        let Some(bytes) = crate::secret::read_private(&self.file(), RECORDS_MAX).map_err(|e| unread(e.to_string()))? else {
            return Ok(Records { version: VERSION, folders: Vec::new() });
        };
        let records: Records = serde_json::from_slice(&bytes).map_err(|e| unread(format!("{}: {e}", self.file().display())))?;
        if records.version != VERSION {
            return Err(unread(format!("{} is of another version of Tonarius", self.file().display())));
        }
        Ok(records)
    }

    /// Those that can be of Tonarius's making. Another stays in the file and is never
    /// offered or deleted.
    fn sound(&self) -> Result<Vec<Record>, String> {
        let mut records = self.read()?.folders;
        records.retain(Record::sound);
        Ok(records)
    }

    /// Reads the records, has `change` at them and writes them where it says that they
    /// are others now.
    fn change<T>(&self, change: impl FnOnce(&mut Vec<Record>) -> (bool, T)) -> Result<T, String> {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut records = self.read()?;
        let (changed, out) = change(&mut records.folders);
        if changed {
            let bytes = serde_json::to_vec(&records).map_err(|e| e.to_string())?;
            crate::secret::write_private_synced(&self.file(), &bytes)
                .map_err(|e| format!("The list of temporary folders could not be saved in {}: {e}", self.file().display()))?;
        }
        Ok(out)
    }

    /// Those that are there, each with its record as it is now, the newest first.
    fn present(&self) -> Result<Vec<Record>, String> {
        let mut here = Vec::new();
        let mut renamed = Vec::new();
        let mut done = Vec::new();
        // Whose deletion a run that ended had noted, and whether anything of them went.
        let mut left = Vec::new();
        for mut record in self.sound()? {
            match find(&record) {
                Found::Here { parent, dir, name } => {
                    if let Some(some) = some_gone(&record, &parent, &dir, &name) {
                        left.push((record.id.clone(), record.entries, some));
                        (record.going, record.entries) = (some, None);
                    }
                    if name != record.name {
                        rename(&mut record, name.clone());
                        renamed.push((record.id.clone(), name));
                    }
                    here.push(record);
                }
                Found::Gone if record.going && !closes(&record.id) => done.push(record.id),
                Found::Gone | Found::Away(_) => {}
            }
        }
        if !renamed.is_empty() || !done.is_empty() || !left.is_empty() {
            // Seen again with the next look where this cannot be saved now.
            let _ = self.change(|records| {
                records.retain(|record| !(record.going && done.contains(&record.id)));
                for record in records.iter_mut() {
                    if let Some((_, name)) = renamed.iter().find(|(id, _)| *id == record.id) {
                        rename(record, name.clone());
                    }
                    let noted = left.iter().find(|(id, entries, _)| *id == record.id && *entries == record.entries);
                    if let Some((.., some)) = noted.filter(|_| !closes(&record.id)) {
                        (record.going, record.entries) = (*some, None);
                    }
                }
                (true, ())
            });
        }
        here.sort_by(|a, b| b.made_ms.cmp(&a.made_ms).then_with(|| b.name.cmp(&a.name)));
        Ok(here)
    }

    fn list(&self, uses: &[Use]) -> Result<Vec<TempFolder>, String> {
        Ok(self.present()?.iter().map(|record| told(record, uses)).collect())
    }

    /// Makes one in `place`, where `closed` has nothing against it. `day` is for the
    /// person to tell it by. The rest of its name is random: a CLI keeps what it knows
    /// of a folder (its trust, its memory) by the path, so no folder gets the path of
    /// one that is gone.
    fn make(&self, place: &Path, closed: impl Fn(&Path) -> Option<String>, day: &str) -> Result<TempFolder, String> {
        let failed = |e: &dyn std::fmt::Display| format!("Could not create a temporary folder in {}: {e}", place.display());
        // Before anything is made there, and for what it leads to once it is.
        closed(place).map_or(Ok(()), Err)?;
        self.read()?;
        std::fs::create_dir_all(place).map_err(|e| failed(&e))?;
        let held = Dir::open_itself(place).map_err(|e| failed(&e))?;
        let real = plain(std::fs::canonicalize(place).map_err(|e| failed(&e))?);
        closed(&real).map_or(Ok(()), Err)?;
        if crate::core_volume::root().is_some() && real != place {
            return Err(failed(&"a link is on the way to it"));
        }
        let parent = walk(&real).map_err(|e| failed(&e))?;
        if !matches!((parent.id(), held.id()), (Ok(a), Ok(b)) if a == b) {
            return Err(failed(&"it was replaced meanwhile"));
        }
        let (dir, name) = loop {
            let name = format!("chat-{day}-{}", crate::secret::random_hex(3));
            match parent.make_dir(&name) {
                Ok(dir) => break (dir, name),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(failed(&e)),
            }
        };
        let id = dir.id();
        let record = match dir.lasting_id() {
            Ok(Some(id)) => Ok(Record {
                id,
                parent: real,
                name: name.clone(),
                former: Vec::new(),
                made_ms: crate::throttle::now_ms(),
                going: false,
                entries: None,
            }),
            Ok(None) => Err(failed(&NO_IDENTITY)),
            Err(e) => Err(failed(&e)),
        };
        let kept = record.and_then(|record| {
            self.change(|records| {
                records.push(record.clone());
                (true, ())
            })?;
            Ok(told(&record, &[]))
        });
        if kept.is_err() {
            // Empty still, and no other: a folder nobody has on record would stay for good.
            drop(dir);
            if let Ok(id) = id {
                let _ = parent.remove_empty_child(&name, &id);
            }
        }
        kept
    }

    /// The record of `id`, the folder it is in and the folder itself, or why it is not
    /// to be had.
    fn known(&self, id: &str) -> Result<(Record, Dir, Dir), String> {
        let record = self.sound()?.into_iter().find(|record| record.id == id);
        let mut record = record.ok_or("This is not a folder that Tonarius made for a chat.")?;
        match find(&record) {
            Found::Here { parent, dir, name } => {
                if name != record.name {
                    rename(&mut record, name);
                }
                Ok((record, parent, dir))
            }
            Found::Gone => Err(format!("{} is no longer there: it was moved or deleted.", record.path().display())),
            Found::Away(why) => Err(why),
        }
    }

    fn size(&self, id: &str) -> Result<TempFolderSize, String> {
        let (record, parent, _) = self.known(id)?;
        let failed = |e: io::Error| format!("{} could not be looked into: {e}", record.path().display());
        // Its deletion does not wait for the count: the count ends.
        let dir = parent.glance(&record.name, true).map_err(failed)?;
        if !record.is(&dir).map_err(failed)? {
            return Err(failed(io::Error::other("it was replaced meanwhile")));
        }
        #[cfg(test)]
        if let Some(then) = WHILE_COUNTED.take() {
            then(&record.path());
        }
        let found = dir.survey(&|| !closes(id)).map_err(failed)?;
        if closes(id) {
            return Err(format!("{} is being deleted.", record.path().display()));
        }
        Ok(TempFolderSize { bytes: found.bytes, in_cloud: found.in_cloud, unread: found.unread })
    }

    /// Deletes the folder `id` and all that is in it, which a person was shown at
    /// `shown`. Refused, with nothing gone, where anything still uses it or the look
    /// over it finds what would stop the deletion halfway.
    fn delete(&self, id: &str, shown: &str, uses: impl Fn() -> Result<Vec<Use>, String>) -> Result<(), String> {
        let (record, parent, dir) = match self.known(id) {
            Err(why) => {
                // Gone since the run that was deleting it ended.
                let gone = |record: &Record| record.id == id && record.going && matches!(find(record), Found::Gone);
                if self.sound()?.iter().any(gone) {
                    return self.forget(id);
                }
                return Err(why);
            }
            known => known?,
        };
        let path = record.path();
        if key(&path) != key(Path::new(shown)) {
            return Err(format!("The folder is now {}. Look at it again before you delete it.", path.display()));
        }
        // From here no session starts in it, so what is found next stays true.
        let _closing = Closing::of(&record)?;
        let busy = |e: &dyn std::fmt::Display| format!("Nothing was deleted from {}: {e}", path.display());
        if let Some(why) = uses().map_err(|e| busy(&e))?.iter().find(|used| used.at.in_folder(&record)).map(|used| used.who.says()) {
            return Err(why.into());
        }
        // Held to what it is at this moment, as `dir`, which is held through all of it,
        // keeps its inode from another.
        let now = dir.id().map_err(|e| busy(&e))?;
        let entries = look_before_delete(|| {
            #[cfg(target_os = "linux")]
            if let Some(program) = program_in(&path) {
                return Err(io::Error::other(program));
            }
            parent.check_removable(&record.name, &now)
        })
        .map_err(|e| busy(&e))?;
        // Once each folder in it can be read, and closed again before it goes.
        let worktree = match parent.read_child(&record.name) {
            Ok(Some(dir)) => worktree_elsewhere(&dir, &path, &path, 0),
            Ok(None) => return Err(busy(&"it was moved meanwhile")),
            Err(e) => return Err(busy(&e)),
        };
        if let Some(worktree) = worktree {
            return Err(busy(&format!("the worktree {worktree} belongs to a repository in it. Remove the worktree first.")));
        }
        let noted = self.change(|records| {
            let record = records.iter_mut().find(|record| record.id == id);
            let noted = record.map(|record| {
                if !record.going {
                    record.entries = Some(entries);
                } else if record.entries != Some(entries) {
                    record.entries = None;
                }
                record.going = true;
            });
            (noted.is_some(), noted.is_some())
        });
        if !noted.map_err(|e| busy(&e))? {
            return Err(busy(&"it is no longer on record"));
        }
        #[cfg(test)]
        if let Some(then) = BEFORE_REMOVAL.take() {
            then(&path);
        }
        let mut some = false;
        let why = match parent.remove_tree_told(&record.name, Some(&now), &mut some) {
            Ok(true) => None,
            Ok(false) => Some("it was moved meanwhile".to_owned()),
            Err(e) => Some(e.to_string()),
        };
        if let Some(why) = why.filter(|_| !some || !matches!(find(&record), Found::Gone)) {
            // Where this cannot be saved, the next look tells by what is there.
            let _ = self.change(|records| {
                if let Some(record) = records.iter_mut().find(|record| record.id == id) {
                    (record.going, record.entries) = (some || record.entries.is_none(), None);
                }
                (true, ())
            });
            if !some {
                return Err(busy(&why));
            }
            return Err(format!(
                "Only a part of {} was deleted: {why}. The rest is still there, and the folder stays listed under Settings, Disk space.",
                path.display()
            ));
        }
        // The folder is gone; where this cannot be saved, the next look drops it.
        let _ = self.forget(id);
        Ok(())
    }

    fn forget(&self, id: &str) -> Result<(), String> {
        self.change(|records| {
            let before = records.len();
            records.retain(|record| record.id != id);
            (records.len() != before, ())
        })
    }
}

/// Bound the retries. A look already under way runs to completion.
fn look_before_delete(mut look: impl FnMut() -> io::Result<u64>) -> io::Result<u64> {
    let deadline = Instant::now() + LOOK_TIME;
    loop {
        let error = match look() {
            Ok(entries) => return Ok(entries),
            Err(error) => error,
        };
        let pause = TRY_AGAIN.min(deadline.saturating_duration_since(Instant::now()));
        if !pause.is_zero() {
            std::thread::sleep(pause);
        }
        if Instant::now() >= deadline {
            return Err(error);
        }
    }
}

impl Who {
    fn says(&self) -> &'static str {
        match self {
            Who::Chat(_) => "A chat still uses this folder. Delete the chat first.",
            Who::Session => "A session still runs in this folder.",
            Who::Helper => "A helper still works in this folder. Delete the helper first.",
            Who::Tonarius(says) => says,
        }
    }
}

fn told(record: &Record, uses: &[Use]) -> TempFolder {
    let here = || uses.iter().filter(|used| used.at.in_folder(record));
    let mut chats: Vec<String> = Vec::new();
    for used in here() {
        if let Who::Chat(id) = &used.who {
            chats.push(id.clone());
        }
    }
    chats.dedup();
    TempFolder {
        id: record.id.clone(),
        path: record.path().to_string_lossy().into_owned(),
        made_ms: record.made_ms,
        unfinished: record.going,
        helpers: here().any(|used| matches!(used.who, Who::Helper)),
        used: here().find(|used| !matches!(used.who, Who::Chat(_))).map(|used| used.who.says().into()),
        chats,
    }
}

fn rename(record: &mut Record, name: String) {
    let before = std::mem::replace(&mut record.name, name);
    record.former.retain(|former| *former != record.name);
    record.former.push(before);
}

/// The folder at `path`, each on the way opened as itself: a link there is refused.
fn walk(path: &Path) -> io::Result<Dir> {
    let mut down: Vec<&Path> = path.ancestors().collect();
    let root = down.pop().ok_or(io::ErrorKind::InvalidInput)?;
    down.reverse();
    let mut dir = Dir::comparison_root(root)?;
    for (left, at) in down.iter().enumerate().map(|(i, at)| (down.len() - 1 - i, at)) {
        let name = at.file_name().and_then(|name| name.to_str()).ok_or(io::ErrorKind::InvalidInput)?;
        dir = match left {
            0 => dir.read_child(name)?.ok_or(io::ErrorKind::NotFound)?,
            _ => dir.comparison_child(name)?,
        };
    }
    Ok(dir)
}

#[cfg(windows)]
const NO_IDENTITY: &str = "its drive gives folders no identity Tonarius could know this one by again (FAT, exFAT or a network share). Keep the accounts folder on an NTFS drive of this PC.";
#[cfg(not(windows))]
const NO_IDENTITY: &str = "its drive does not keep when a folder was made, so Tonarius could not tell this one from a later one.";

/// Gone is said only where nothing is at its name and each other folder there was told
/// for another: whatever else is met leaves it open.
fn find(record: &Record) -> Found {
    let parent = match walk(&record.parent) {
        Ok(parent) => parent,
        Err(e) => return Found::Away(format!("{} cannot be reached now: {e}", record.parent.display())),
    };
    // The device is held against the parent's alone: its number does not last.
    let look = |name: &str| {
        let dir = parent.glance(name, false)?;
        io::Result::Ok((record.is(&dir)? && parent.same_device(&dir)?).then_some(dir))
    };
    let unseen = |path: PathBuf, e: io::Error| Found::Away(format!("{} could not be looked at: {e}", path.display()));
    let found = match look(&record.name) {
        Ok(Some(dir)) => return Found::Here { name: record.name.clone(), parent, dir },
        Ok(None) => Found::Away(format!("Another folder is at {} now.", record.path().display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Found::Gone,
        Err(e) => unseen(record.path(), e),
    };
    let names = match parent.folder_names() {
        Ok(names) => names,
        Err(e) => return unseen(record.parent.clone(), e),
    };
    let mut other = None;
    for name in names.into_iter().filter(|name| *name != record.name) {
        match look(&name) {
            Ok(Some(dir)) => return Found::Here { parent, dir, name },
            Ok(None) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => other = Some(unseen(record.parent.join(name), e)),
        }
    }
    match found {
        Found::Gone => other.unwrap_or(Found::Gone),
        found => found,
    }
}

/// Of a folder whose deletion a run that ended had noted: whether anything of it went,
/// by what is in it now. None where no such run was, or where it cannot be told yet.
fn some_gone(record: &Record, parent: &Dir, dir: &Dir, name: &str) -> Option<bool> {
    let noted = record.entries.filter(|_| record.going && !closes(&record.id))?;
    let now = parent.check_removable(name, &dir.id().ok()?).ok()?;
    Some(now != noted)
}

/// A resolved path as a CLI is given it: without Windows' verbatim prefix.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(text) if cfg!(windows) && !text.starts_with("UNC") => text.into(),
        _ => path,
    }
}

/// A worktree outside `folder` of a repository that is in `dir`, a folder in it at
/// `at`: Git has the worktree's history in the repository. One that is gone is nobody's.
/// What a repository names on a share is not looked at, and taken for there.
fn worktree_elsewhere(dir: &Dir, at: &Path, folder: &Path, deep: usize) -> Option<String> {
    use std::io::Read;
    const DEEPEST: usize = 512;
    const LINE_MAX: u64 = 64 * 1024;
    for name in dir.folder_names().ok()? {
        let Ok(Some(child)) = dir.read_child(&name) else { continue };
        let at = at.join(&name);
        if name == "worktrees" {
            for id in child.folder_names().unwrap_or_default() {
                let Ok(Some(file)) = child.read_child(&id).and_then(|entry| entry.map_or(Ok(None), |entry| entry.open_file("gitdir")))
                else {
                    continue;
                };
                let mut named = String::new();
                if file.take(LINE_MAX).read_to_string(&mut named).is_err() {
                    continue;
                }
                let Some(worktree) =
                    normal(&at.join(&id).join(named.trim_end_matches(['\r', '\n']))).and_then(|git| Some(git.parent()?.to_owned()))
                else {
                    continue;
                };
                if crate::agents::within(&key(&worktree), &key(folder)) {
                    continue;
                }
                let text = worktree.to_string_lossy().into_owned();
                if crate::boundary::foreign_share(&text, &folder.to_string_lossy()) || std::fs::symlink_metadata(&worktree).is_ok() {
                    return Some(text);
                }
            }
        }
        if deep < DEEPEST {
            if let Some(found) = worktree_elsewhere(&child, &at, folder, deep + 1) {
                return Some(found);
            }
        }
    }
    None
}

/// `path` without its `.` and `..`, by its text: Git may name a worktree by the way
/// there from its record.
fn normal(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            part => out.push(part),
        }
    }
    crate::boundary::absolute(&out.to_string_lossy()).ok()
}

/// What a program does in `folder`, as `/proc` has it: its working folder or its own
/// file is there, or a file it has open. Linux would delete all of them from under it;
/// Windows refuses by itself (`Dir::check_removable`).
#[cfg(target_os = "linux")]
fn program_in(folder: &Path) -> Option<String> {
    let of_process = |name: std::ffi::OsString| {
        let pid: u32 = name.to_str()?.parse().ok().filter(|pid| *pid != std::process::id())?;
        let proc = Path::new("/proc").join(&name);
        // Of one that is another user's, or has just ended, nothing is said.
        let leads_in = |link: PathBuf| std::fs::read_link(link).is_ok_and(|at| at.starts_with(folder));
        let does = if leads_in(proc.join("cwd")) || leads_in(proc.join("exe")) {
            "still runs in it"
        } else if std::fs::read_dir(proc.join("fd")).ok()?.flatten().any(|open| leads_in(open.path())) {
            "has a file open in it"
        } else {
            return None;
        };
        let name = std::fs::read_to_string(proc.join("comm")).unwrap_or_default();
        Some(format!("{} (process {pid}) {does}", name.trim()))
    };
    std::fs::read_dir("/proc").ok()?.flatten().find_map(|entry| of_process(entry.file_name()))
}

/// Who works where: the chats the window names, and what this core runs or keeps.
fn uses(chats: &[ChatFolders]) -> Vec<Use> {
    let mut ids = Ids::new();
    let of_chats = chats.iter().flat_map(|chat| chat.paths.iter().map(|path| (Who::Chat(chat.id.clone()), path.clone())));
    let of_sessions = crate::pty::manager().folders_in_use().into_iter().map(|path| (Who::Session, path));
    let of_helpers = crate::background::folders_in_use().into_iter().map(|path| (Who::Helper, path));
    let all: Vec<_> = of_chats.chain(of_sessions).chain(of_helpers).collect();
    all.into_iter().map(|(who, path)| Use { who, at: Seen::of(Path::new(&path), &mut ids) }).collect()
}

/// Tonarius's own folders, which are in none of these but by a person's choice; an error
/// while it cannot be told where they are.
fn own() -> Result<Vec<Use>, String> {
    let mut ids = Ids::new();
    let places = crate::agents::own_places()?;
    Ok(places.into_iter().map(|(at, says)| Use { who: Who::Tonarius(says), at: Seen::of(Path::new(&at), &mut ids) }).collect())
}

/// All that keeps a folder from its deletion.
fn everything(chats: &[ChatFolders]) -> Result<Vec<Use>, String> {
    let mut uses = uses(chats);
    uses.extend(own()?);
    Ok(uses)
}

/// `whole`: `chats` are all the window has. While it has not read its list, none is said
/// to be without a chat.
pub(crate) fn list(chats: Vec<ChatFolders>, whole: bool) -> Result<TempFolders, String> {
    let folders = if whole {
        let mut uses = uses(&chats);
        uses.extend(own().unwrap_or_default());
        Keeper::now().list(&uses)?
    } else {
        Vec::new()
    };
    Ok(match place() {
        Ok(place) => TempFolders {
            near: place.ancestors().find(|above| above.is_dir()).map(|above| above.to_string_lossy().into_owned()),
            refusal: closed(&place),
            place: Some(place.to_string_lossy().into_owned()),
            folders,
        },
        Err(why) => TempFolders { place: None, near: None, refusal: Some(why), folders },
    })
}

pub(crate) fn make() -> Result<TempFolder, String> {
    let now = crate::throttle::now_ms() as i64;
    let day = crate::codex::session::local_at(now).map(|at| at.strftime("%Y-%m-%d").to_string());
    Keeper::now().make(&place()?, closed, &day.unwrap_or_else(|| "new".into()))
}

pub(crate) fn size(id: String) -> Result<TempFolderSize, String> {
    Keeper::now().size(&id)
}

/// `whole`, as for `list`.
pub(crate) fn delete(id: String, path: String, chats: Vec<ChatFolders>, whole: bool) -> Result<(), String> {
    if !whole {
        return Err("Nothing was deleted: the list of chats is not there yet, so a chat may still use this folder.".into());
    }
    Keeper::now().delete(&id, &path, || everything(&chats))
}

/// Where the temporary folders on record in `data` were made, for the uninstaller,
/// which leaves them: no disk but that of `data` is asked.
pub(crate) fn places_in(data: &Path) -> Result<Vec<PathBuf>, String> {
    let mut places: Vec<PathBuf> = Keeper { data: data.into() }.sound()?.into_iter().map(|record| record.parent).collect();
    places.sort();
    places.dedup();
    Ok(places)
}

/// Whether one of them is in `place` still, or may be.
pub(crate) fn any_in(data: &Path, place: &Path) -> bool {
    let records = Keeper { data: data.into() }.sound().unwrap_or_default();
    records.iter().any(|record| record.parent == place && !matches!(find(record), Found::Gone))
}

/// A folder made in `place` and on record in `data`.
#[cfg(test)]
pub(crate) fn made_for_test(data: &Path, place: &Path) -> PathBuf {
    Keeper { data: data.into() }.make(place, |_| None, "2026-07-23").unwrap().path.into()
}

#[cfg(test)]
mod tests;

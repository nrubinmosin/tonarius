//! A registry a core reads once, as it starts, and writes back whole from then
//! on: the helpers (`helpers.json`) and what the person's chats are owed
//! (`chat-ties.json`). What such a file says is nowhere else, so what this core
//! could not read of it is never written over:
//!
//! - Only a file that is not there is an empty registry. One that does not read
//!   for `PATIENCE` is unread: this core goes on without it and saves into a
//!   file beside it (`<name>.since.json`), looks again every `LOOK`, and takes
//!   up what it says once it reads. The file itself is written again only then.
//!   A core that goes before that leaves both, and the next one reads both.
//! - Records are read one by one. One this build cannot read is set aside in
//!   `unread-records/`, as is a whole file that is no JSON, before the registry
//!   is next written; where that fails, the registry is not written. Each start
//!   tries what is set aside again, so the version that knows a record takes it
//!   back.
//!
//! The log says how many records and which file, never what is in them, serde's
//! words included: they quote it.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a start waits for a file another program may hold for a moment.
const PATIENCE: Duration = Duration::from_millis(1500);
const AGAIN: Duration = Duration::from_millis(100);
/// How often a file still unread is looked at from then on.
const LOOK: Duration = Duration::from_secs(1);

/// The folder of what is set aside, one of Tonarius's own names (paths.rs).
pub(crate) const ASIDE: &str = "unread-records";

/// What the stores are called, and so what is set aside of them
/// (`set_aside`): `<store>-<time>-<8 hex digits>.json`.
const STORES: [&str; 2] = ["chat-ties", "helpers"];

/// Whether an entry of `ASIDE` is of Tonarius's making, by its name.
pub(crate) fn is_aside(name: &str) -> bool {
    use crate::uninstall::{digits, hex};
    let name = name.strip_prefix("deleted-").unwrap_or(name);
    let stamp = STORES.iter().find_map(|store| name.strip_prefix(store)?.strip_prefix('-')?.strip_suffix(".json"));
    stamp.and_then(|stamp| stamp.split_once('-')).is_some_and(|(time, id)| digits(time) && hex(id, 8))
}
/// How many files are kept there of each registry: one more takes the place of
/// the oldest.
const KEPT: usize = 10;

/// What a registry's bytes come to, record by record.
pub(crate) struct Split<R> {
    pub read: R,
    /// How many records are in `read`.
    pub count: usize,
    /// The records this build cannot read, as a file of the same shape, and how
    /// many.
    pub left: Option<(Vec<u8>, usize)>,
}

/// None: the bytes are no such registry at all.
pub(crate) type Splitter<R> = fn(&[u8]) -> Option<Split<R>>;

/// What was read, a part for each file. What is in more than one of them is
/// `main`'s, then `since`'s.
pub(crate) struct Loaded<R> {
    pub main: Option<R>,
    pub since: Option<R>,
    pub aside: Vec<R>,
    /// A file was there and no registry at all.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub torn: bool,
}

impl<R> Default for Loaded<R> {
    fn default() -> Self {
        Self { main: None, since: None, aside: Vec::new(), torn: false }
    }
}

#[derive(Default)]
struct State {
    /// The file the last look read, until `joined`.
    looked: Option<File>,
    /// Set aside before the next write.
    left: Vec<Vec<u8>>,
    /// Likewise, for a person to find: nothing takes these up again.
    deleted: Vec<Vec<u8>>,
    /// Files the next write of `main` makes needless: removed after it, or left
    /// with these bytes.
    spent: Vec<(PathBuf, Option<Vec<u8>>)>,
    /// Of those, the ones due.
    due: Vec<(PathBuf, Option<Vec<u8>>)>,
}

pub(crate) struct Store {
    dir: PathBuf,
    name: &'static str,
    patience: Duration,
    /// What was loaded is taken up: the registry may be written. Like the next
    /// two apart from `state`, which a write holds for as long as the disk
    /// takes: they are asked for under the registries' own locks.
    open: AtomicBool,
    main_unread: AtomicBool,
    since_unread: AtomicBool,
    /// The files found damaged and set aside whole, by name: told for as long
    /// as this core runs.
    damaged: Mutex<Vec<String>>,
    state: Mutex<State>,
}

impl Store {
    pub fn new(dir: PathBuf, name: &'static str) -> Store {
        debug_assert!(cfg!(test) || STORES.contains(&name), "{name}");
        Store {
            dir,
            name,
            patience: PATIENCE,
            open: AtomicBool::new(false),
            main_unread: AtomicBool::new(false),
            since_unread: AtomicBool::new(false),
            damaged: Mutex::default(),
            state: Mutex::default(),
        }
    }

    #[cfg(test)]
    pub fn for_test(dir: &Path, name: &'static str) -> Store {
        Store { patience: Duration::ZERO, ..Store::new(dir.to_path_buf(), name) }
    }

    pub fn main(&self) -> PathBuf {
        self.dir.join(format!("{}.json", self.name))
    }

    pub fn since(&self) -> PathBuf {
        self.dir.join(format!("{}.since.json", self.name))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The files of it this core has yet to read, by name.
    pub fn unread(&self) -> Vec<String> {
        let main = self.main_unread.load(SeqCst).then(|| name_of(&self.main()));
        main.into_iter().chain(self.since_unread.load(SeqCst).then(|| name_of(&self.since()))).collect()
    }

    pub fn damaged(&self) -> Vec<String> {
        self.damaged.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Whether a save goes into the file beside `main` now.
    pub fn writes_beside(&self) -> bool {
        self.main_unread.load(SeqCst) && !self.since_unread.load(SeqCst)
    }

    pub fn is_unread(&self) -> bool {
        self.main_unread.load(SeqCst) || self.since_unread.load(SeqCst)
    }

    /// Whether what was loaded is taken up.
    pub fn is_open(&self) -> bool {
        self.open.load(SeqCst)
    }

    /// What was loaded is taken up: from now on the registry is written.
    pub fn open(&self) {
        self.open.store(true, SeqCst);
    }

    /// `path` is left over once `main` was next written.
    pub fn spent(&self, path: PathBuf) {
        self.state().spent.push((path, None));
    }

    /// `count` records of sessions deleted while a file of this registry was
    /// unread: not taken up now, nor by a later core from where they are kept.
    /// Another build may have worked on with them in between.
    pub fn keep_deleted(&self, bytes: Vec<u8>, count: usize) {
        crate::log::warn(
            "records",
            &format!("{}: {count} record(s) of what was deleted before they could be read, kept in {ASIDE} and not taken up", self.name),
        );
        self.state().deleted.push(bytes);
    }

    /// The first read, as the core starts. Writes nothing.
    pub fn load<R>(&self, split: Splitter<R>) -> Loaded<R> {
        let mut loaded = Loaded::default();
        let main = patiently(&self.main(), self.patience);
        let since = patiently(&self.since(), self.patience);
        for (path, read) in [(self.main(), &main), (self.since(), &since)] {
            if let Err(e) = read {
                crate::log::error(
                    "records",
                    &format!(
                        "cannot read {}: {e}. What it says is missing until it reads; nothing is written over it, and it is tried again every second. Moved out of its folder, it is waited for no more, and what it says is gone",
                        path.display()
                    ),
                );
            }
        }
        self.main_unread.store(main.is_err(), SeqCst);
        self.since_unread.store(since.is_err(), SeqCst);
        if let Ok(bytes) = since {
            self.take_since(bytes, split, &mut loaded);
        }
        if let Ok(bytes) = main {
            self.take_main(bytes, split, &mut loaded);
        }
        self.drop_since();
        loaded
    }

    /// Once both are read, `main` holds what is in `since` from its next write
    /// on.
    fn drop_since(&self) {
        if !self.is_unread() {
            self.spent(self.since());
        }
    }

    /// Another look at a file still unread: what it says, once it reads. The
    /// registry goes on being saved where it was until `joined`.
    fn look<R>(&self, split: Splitter<R>) -> Option<(File, Loaded<R>)> {
        let mut loaded = Loaded::default();
        if self.main_unread.load(SeqCst) {
            if let Ok(bytes) = read(&self.main()) {
                self.take_main(bytes, split, &mut loaded);
                return Some((File::Main, loaded));
            }
        }
        if self.since_unread.load(SeqCst) {
            if let Ok(bytes) = read(&self.since()) {
                self.take_since(bytes, split, &mut loaded);
                return Some((File::Since, loaded));
            }
        }
        None
    }

    /// What the last look read is in the registry. To be called under the lock
    /// that a save holds from its snapshot to its write: one that took its
    /// snapshot before the records joined would go over the file that has them.
    pub fn joined(&self) {
        match self.state().looked.take() {
            Some(File::Main) => self.main_unread.store(false, SeqCst),
            Some(File::Since) => self.since_unread.store(false, SeqCst),
            None => return,
        }
        self.drop_since();
        crate::log::info("records", &format!("{}: what could not be read as the core started is taken up now", self.name));
    }

    fn take_main<R>(&self, bytes: Option<Vec<u8>>, split: Splitter<R>, loaded: &mut Loaded<R>) {
        loaded.main = bytes.and_then(|bytes| self.split(&self.main(), bytes, split, &mut loaded.torn));
        for (path, bytes) in self.set_asides() {
            // Whole files of another shape stay as they are.
            let Some(Split { read, count: 1.., left }) = split(&bytes) else { continue };
            loaded.aside.push(read);
            self.state().spent.push((path, left.map(|(bytes, _)| bytes)));
        }
    }

    fn take_since<R>(&self, bytes: Option<Vec<u8>>, split: Splitter<R>, loaded: &mut Loaded<R>) {
        loaded.since = bytes.and_then(|bytes| self.split(&self.since(), bytes, split, &mut loaded.torn));
    }

    fn split<R>(&self, path: &Path, bytes: Vec<u8>, split: Splitter<R>, torn: &mut bool) -> Option<R> {
        let Some(Split { read, left, .. }) = split(&bytes) else {
            *torn = true;
            crate::log::error("records", &format!("{} is damaged: set aside whole in {ASIDE}, and none of it is taken up", path.display()));
            self.state().left.push(bytes);
            self.damaged.lock().unwrap_or_else(|e| e.into_inner()).push(name_of(path));
            return None;
        };
        if let Some((left, count)) = left {
            crate::log::error(
                "records",
                &format!("{}: {count} record(s) this version of Tonarius cannot read, set aside in {ASIDE}", path.display()),
            );
            self.state().left.push(left);
        }
        Some(read)
    }

    /// Writes the registry, once what could not be read of it is set aside.
    /// Into the file beside it while it is unread, and nowhere with both unread.
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let mut state = self.state();
        if !self.is_open() {
            return Err(io::Error::other("it is yet to be read"));
        }
        let State { left, deleted, .. } = &mut *state;
        for (name, all) in [(self.name.to_owned(), left), (self.deleted(), deleted)] {
            while let Some(bytes) = all.last() {
                self.set_aside(&name, bytes)
                    .map_err(|e| io::Error::new(e.kind(), format!("cannot set aside what is not taken up: {e}")))?;
                all.pop();
            }
        }
        if !self.main_unread.load(SeqCst) {
            crate::secret::write_private_synced(&self.main(), bytes)?;
            let spent = std::mem::take(&mut state.spent);
            state.due.extend(spent);
        } else if !self.since_unread.load(SeqCst) {
            crate::secret::write_private_synced(&self.since(), bytes)?;
        } else {
            return Err(io::Error::other("neither it nor the file beside it reads"));
        }
        self.tidy_in(&mut state);
        Ok(())
    }

    /// Tries again what a write could not remove, on the save's beat.
    pub fn tidy(&self) {
        self.tidy_in(&mut self.state());
    }

    fn tidy_in(&self, state: &mut State) {
        state.due.retain(|(path, bytes)| {
            let done = match bytes {
                Some(bytes) => crate::secret::write_private_synced(path, bytes),
                None => std::fs::remove_file(path),
            };
            done.is_err_and(|e| e.kind() != io::ErrorKind::NotFound)
        });
    }

    /// The name `keep_deleted` keeps files under: none `set_asides` looks for.
    fn deleted(&self) -> String {
        format!("deleted-{}", self.name)
    }

    /// What is set aside under `name`, the oldest first.
    fn aside_files(&self, name: &str) -> io::Result<Vec<PathBuf>> {
        let prefix = format!("{name}-");
        let mut files = Vec::new();
        match std::fs::read_dir(self.dir.join(ASIDE)) {
            Ok(entries) => {
                for entry in entries {
                    let entry = entry?;
                    if entry.file_name().to_str().is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".json")) {
                        files.push(entry.path());
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        files.sort();
        Ok(files)
    }

    fn set_asides(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let files = self.aside_files(self.name).unwrap_or_else(|e| {
            crate::log::warn("records", &format!("cannot look into {}: {e}", self.dir.join(ASIDE).display()));
            Vec::new()
        });
        files.into_iter().filter_map(|path| std::fs::read(&path).ok().map(|bytes| (path, bytes))).collect()
    }

    /// Keeps `bytes` under a name of their own, unless a core that went before
    /// it wrote the registry has done so already.
    fn set_aside(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let mut files = self.aside_files(name)?;
        if files.iter().any(|path| std::fs::read(path).is_ok_and(|kept| kept == bytes)) {
            return Ok(());
        }
        let dir = self.dir.join(ASIDE);
        crate::secret::private_dir(&dir)?;
        let path = dir.join(format!("{name}-{:013}-{}.json", crate::throttle::now_ms(), crate::secret::random_hex(4)));
        crate::secret::write_private_synced(&path, bytes)?;
        files.push(path);
        let over = files.len().saturating_sub(KEPT);
        for oldest in files.drain(..over) {
            match std::fs::remove_file(&oldest) {
                Ok(()) => crate::log::warn("records", &format!("removed {}: {ASIDE} keeps the last {KEPT} of each kind", oldest.display())),
                Err(e) => crate::log::warn("records", &format!("could not remove {}: {e}", oldest.display())),
            }
        }
        Ok(())
    }

    /// One look at what is unread: `join` takes up what reads now, with the
    /// registry saved where it was until `joined`. Whether something did.
    pub fn catch_up<R>(&self, split: Splitter<R>, join: impl FnOnce(Loaded<R>)) -> bool {
        let Some((file, loaded)) = self.look(split) else { return false };
        self.state().looked = Some(file);
        join(loaded);
        true
    }

    /// Looks until everything is read, on a thread of its own: `join` as in
    /// `catch_up`, then `then`, which says `joined`.
    pub fn watch<R: 'static>(&'static self, split: Splitter<R>, join: fn(Loaded<R>), then: fn()) {
        if !self.is_unread() {
            return;
        }
        crate::troubles::changed();
        let watching = move || {
            while self.is_unread() {
                std::thread::sleep(LOOK);
                if self.catch_up(split, join) {
                    then();
                    crate::troubles::changed();
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("tonarius-unread".into()).spawn(watching) {
            crate::log::error("records", &format!("cannot watch {}: {e}", self.main().display()));
        }
    }
}

#[derive(Clone, Copy)]
enum File {
    Main,
    Since,
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The file's bytes; None where there is no such file. A link to a file that is
/// not there is something: its drive may be back in a moment.
fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound && absent(path) => Ok(None),
        Err(e) => Err(e),
    }
}

pub(crate) fn absent(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

fn patiently(path: &Path, within: Duration) -> io::Result<Option<Vec<u8>>> {
    let until = Instant::now() + within;
    loop {
        match read(path) {
            Err(_) if Instant::now() < until => std::thread::sleep(AGAIN),
            read => return read,
        }
    }
}

/// A file nobody can read, as another program or its access rights make it:
/// held open without sharing on Windows, no bit set on Unix. Can be read again
/// once this is dropped.
#[cfg(test)]
pub(crate) struct Unreadable {
    #[cfg(windows)]
    _held: std::fs::File,
    #[cfg(unix)]
    path: PathBuf,
}

#[cfg(test)]
impl Unreadable {
    #[cfg(windows)]
    pub fn hold(path: &Path) -> Unreadable {
        use std::os::windows::fs::OpenOptionsExt;
        // Others may still rename over it or delete it: what a scanner allows.
        const FILE_SHARE_DELETE: u32 = 4;
        Unreadable { _held: std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_DELETE).open(path).unwrap() }
    }

    #[cfg(unix)]
    pub fn hold(path: &Path) -> Unreadable {
        // A link round in a circle is refused to root too, which the tests may
        // run as; the file waits beside it.
        std::fs::rename(path, path.with_extension("held")).unwrap();
        std::os::unix::fs::symlink(path, path).unwrap();
        Unreadable { path: path.to_path_buf() }
    }
}

#[cfg(all(test, unix))]
impl Drop for Unreadable {
    fn drop(&mut self) {
        assert!(std::thread::panicking() || std::fs::read_link(&self.path).is_ok(), "it was written over");
        let _ = std::fs::rename(self.path.with_extension("held"), &self.path);
    }
}

/// What is set aside of each store in the data folder `data`, for
/// uninstall/own.rs.
#[cfg(test)]
pub(crate) fn fill_for_test(data: &Path) {
    for name in STORES {
        let store = Store::for_test(data, name);
        store.set_aside(name, b"left").unwrap();
        store.keep_deleted(b"deleted".to_vec(), 1);
        store.open();
        store.write(b"{}").unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers are this version's records; anything else is not.
    fn numbers(bytes: &[u8]) -> Option<Split<Vec<u64>>> {
        let all: Vec<serde_json::Value> = serde_json::from_slice(bytes).ok()?;
        let (read, left): (Vec<_>, Vec<_>) = all.into_iter().partition(|v| v.is_u64());
        let read: Vec<u64> = read.iter().filter_map(|v| v.as_u64()).collect();
        let left = (!left.is_empty()).then(|| (serde_json::to_vec(&left).unwrap(), left.len()));
        Some(Split { count: read.len(), read, left })
    }

    struct At(tempfile::TempDir);

    impl At {
        fn with(main: &str) -> At {
            let at = At(tempfile::tempdir().unwrap());
            std::fs::write(at.0.path().join("numbers.json"), main).unwrap();
            at
        }

        fn store(&self) -> Store {
            Store::for_test(self.0.path(), "numbers")
        }

        fn main(&self) -> String {
            std::fs::read_to_string(self.0.path().join("numbers.json")).unwrap()
        }

        fn aside(&self) -> Vec<String> {
            self.store().set_asides().into_iter().map(|(_, bytes)| String::from_utf8(bytes).unwrap()).collect()
        }
    }

    #[test]
    fn only_a_file_that_is_not_there_is_an_empty_registry() {
        let at = At::with("[1]");
        std::fs::remove_file(at.store().main()).unwrap();
        let store = at.store();
        let loaded = store.load(numbers);
        assert!(loaded.main.is_none() && !store.is_unread());
        assert!(store.write(b"[]").is_err(), "nothing is written before what was read is taken up");
        store.open();
        store.write(b"[2]").unwrap();
        assert_eq!(at.main(), "[2]");
    }

    #[test]
    fn an_unread_file_is_never_written_and_joins_what_was_saved_since() {
        let at = At::with("[1]");
        let held = Unreadable::hold(&at.store().main());
        let store = at.store();
        assert!(store.load(numbers).main.is_none());
        assert_eq!(store.unread(), ["numbers.json"]);
        store.open();
        store.write(b"[2]").unwrap();
        assert!(!store.catch_up(numbers, |_| panic!("still held")));
        // A core that goes now leaves both to the next.
        let next = at.store();
        assert_eq!(next.load(numbers).since, Some(vec![2]));
        drop(held);
        assert_eq!(at.main(), "[1]", "the save went beside it");
        let both = at.store().load(numbers);
        assert_eq!((both.main, both.since), (Some(vec![1]), Some(vec![2])));
        // The core that waited has it join.
        assert!(store.catch_up(numbers, |loaded| assert_eq!(loaded.main, Some(vec![1]))));
        store.write(b"[2]").unwrap();
        assert_eq!(at.main(), "[1]", "a save from before they joined");
        store.joined();
        assert!(!store.is_unread());
        assert!(store.since().exists(), "gone only once the registry holds both");
        store.write(b"[1,2]").unwrap();
        assert_eq!(at.main(), "[1,2]");
        assert!(!store.since().exists());
    }

    #[test]
    fn with_both_files_unread_nothing_is_written() {
        let at = At::with("[1]");
        std::fs::write(at.store().since(), "[2]").unwrap();
        let (main, since) = (Unreadable::hold(&at.store().main()), Unreadable::hold(&at.store().since()));
        let store = at.store();
        store.load(numbers);
        store.open();
        assert!(store.write(b"[3]").is_err());
        drop(main);
        assert!(store.catch_up(numbers, |loaded| assert_eq!(loaded.main, Some(vec![1]))));
        store.joined();
        store.write(b"[1,3]").unwrap();
        drop(since);
        assert!(store.is_unread(), "the one beside it is still to be read");
        assert!(store.catch_up(numbers, |loaded| assert_eq!(loaded.since, Some(vec![2]))));
        store.joined();
        store.write(b"[1,2,3]").unwrap();
        assert!(!store.is_unread() && !store.since().exists());
        assert_eq!(at.main(), "[1,2,3]");
    }

    #[test]
    fn a_record_this_version_cannot_read_waits_for_the_one_that_can() {
        let at = At::with(r#"[1,"new",3]"#);
        let store = at.store();
        assert_eq!(store.load(numbers).main, Some(vec![1, 3]));
        store.open();
        store.write(b"[1,3]").unwrap();
        assert_eq!((at.main().as_str(), at.aside()), ("[1,3]", vec![r#"["new"]"#.to_owned()]));

        // The version that knows words, and no numbers.
        fn words(bytes: &[u8]) -> Option<Split<Vec<String>>> {
            let all: Vec<serde_json::Value> = serde_json::from_slice(bytes).ok()?;
            let read: Vec<String> = all.iter().filter_map(|v| v.as_str().map(Into::into)).collect();
            Some(Split { count: read.len(), read, left: None })
        }
        let newer = at.store();
        assert_eq!(newer.load(words).aside, [["new".to_owned()]]);
        assert_eq!(at.aside().len(), 1, "there until the registry holds it");
        newer.open();
        newer.write(br#"["new"]"#).unwrap();
        assert!(at.aside().is_empty());
    }

    #[test]
    fn a_core_that_goes_between_setting_aside_and_saving_leaves_one_copy() {
        let at = At::with(r#"[1,"bad"]"#);
        for _ in 0..3 {
            let store = at.store();
            store.load(numbers);
            let left = store.state().left.pop().unwrap();
            store.set_aside("numbers", &left).unwrap();
            assert_eq!(at.main(), r#"[1,"bad"]"#);
        }
        let store = at.store();
        store.load(numbers);
        store.open();
        store.write(b"[1]").unwrap();
        assert_eq!(at.aside(), [r#"["bad"]"#]);
    }

    #[test]
    fn what_cannot_be_set_aside_keeps_the_file_from_being_written() {
        for main in [r#"[1,"bad"]"#, r#"[1,"#] {
            let at = At::with(main);
            let in_the_way = at.0.path().join(ASIDE);
            std::fs::write(&in_the_way, "").unwrap();
            let store = at.store();
            store.load(numbers);
            store.open();
            assert!(store.write(b"[]").is_err());
            assert_eq!(at.main(), main);
            std::fs::remove_file(&in_the_way).unwrap();
            store.write(b"[]").unwrap();
            assert_eq!(at.main(), "[]");
            assert_eq!(at.aside().len(), 1);
        }
    }

    #[test]
    fn a_file_that_is_no_json_is_kept_whole_and_the_oldest_go() {
        let at = At::with("");
        for n in 0..KEPT + 2 {
            std::fs::write(at.store().main(), format!("[{n},")).unwrap();
            let store = at.store();
            assert!(store.load(numbers).torn);
            assert_eq!(store.damaged(), ["numbers.json"], "the person is told");
            store.open();
            store.write(b"[]").unwrap();
            // Their order goes by the millisecond.
            std::thread::sleep(Duration::from_millis(2));
        }
        let kept = at.aside();
        assert_eq!((kept.len(), kept[0].as_str(), kept[KEPT - 1].as_str()), (KEPT, "[2,", "[11,"));
        assert!(crate::secret::is_private_for_test(&at.0.path().join(ASIDE)));
    }

    /// The way out where it never reads.
    #[test]
    fn an_unread_file_moved_away_ends_the_wait() {
        let at = At::with("[1]");
        let held = Unreadable::hold(&at.store().main());
        let store = at.store();
        store.load(numbers);
        store.open();
        store.write(b"[2]").unwrap();
        drop(held);
        std::fs::rename(store.main(), at.0.path().join("elsewhere")).unwrap();
        assert!(store.catch_up(numbers, |loaded| assert!(loaded.main.is_none())));
        store.joined();
        store.write(b"[2]").unwrap();
        assert_eq!((at.main().as_str(), store.is_unread(), store.since().exists()), ("[2]", false, false));
    }

    #[test]
    fn a_file_held_for_a_moment_is_waited_for() {
        let at = At::with("[1]");
        let held = Unreadable::hold(&at.store().main());
        let freed = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(250));
            drop(held);
        });
        let store = Store::new(at.0.path().to_path_buf(), "numbers");
        assert_eq!(store.load(numbers).main, Some(vec![1]));
        assert!(!store.is_unread());
        freed.join().unwrap();
    }

    /// As its access rights have it, which a rename over it does not go by. Root,
    /// as CI runs, is refused nothing: the thread reads as nobody for a moment.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_whose_access_is_denied_is_unread() {
        use std::os::unix::fs::PermissionsExt;
        const NOBODY: libc::uid_t = 65_534;
        let at = At::with("[1]");
        let mode = |path: &Path, bits| std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).unwrap();
        mode(at.0.path(), 0o777);
        mode(&at.store().main(), 0);
        // SAFETY: neither call has a precondition, and the second changes what
        // this thread alone may open.
        let root = unsafe { libc::geteuid() } == 0;
        let read_as = |uid| {
            if root {
                // SAFETY: as above.
                unsafe { libc::setfsuid(uid) };
            }
        };
        read_as(NOBODY);
        let store = at.store();
        store.load(numbers);
        store.open();
        let wrote = store.write(b"[2]");
        read_as(0);
        mode(&at.store().main(), 0o600);
        assert_eq!(store.unread(), ["numbers.json"]);
        wrote.unwrap();
        assert_eq!(at.main(), "[1]");
        assert_eq!(std::fs::read(store.since()).unwrap(), b"[2]");
    }
}

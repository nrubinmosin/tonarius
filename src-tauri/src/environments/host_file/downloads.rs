//! A new file in this PC's Downloads, from bytes an environment sends. It is
//! never an existing file: nothing is replaced, and a name in use gets a number.
//!
//! The order of `save` and `finish` is what keeps half a file and an unmarked
//! one from anybody's sight. The file is made as `Tonarius-<random>.part`, marked as
//! come from the internet, and set to vanish when its handle closes, all before
//! the first byte: so a lost link, a full disk or a crash of Tonarius leaves
//! nothing. Only a file whose size and SHA-256 are the promised ones is kept, and
//! then renamed without replacing. The mark comes first because a file set to
//! vanish cannot be opened again, not even for its mark, and the rename last
//! because one cannot be renamed. A `.part` can stay only when Windows itself
//! goes down, or Tonarius between those last two steps, when it is whole and checked.

use super::super::host_read::{final_path_with, verbatim, Policy, Walk};
use super::names::{clean, numbered, Class, Kind};
use crate::desktop::volume;
use crate::held::Dir;
use sha2::{Digest, Sha256};
use std::fmt;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_DISK_FULL, ERROR_DISK_QUOTA_EXCEEDED, ERROR_HANDLE_DISK_FULL};

/// The most one file from an environment may have.
pub(crate) const MAX_FILE: u64 = 100 << 20;
/// How many files of one name Tonarius numbers.
const MAX_NUMBER: u32 = 999;
/// `FILE_NAMED_STREAMS`: the volume keeps the stream the mark is.
const NAMED_STREAMS: u32 = 0x0004_0000;

/// Why no file was saved, for the person and the log. None names a path.
#[derive(Debug)]
pub(crate) enum NotSaved {
    TooLarge,
    /// Not enough room, found before the first byte or while writing.
    Full,
    /// `Class::Refused`.
    Acts,
    /// `Class::Warned`, on a volume that cannot keep the mark.
    Unmarked(Kind),
    /// The bytes are not the size or the SHA-256 the person was asked about.
    Changed,
    Folder(&'static str),
    Names,
    Windows(io::Error),
}

impl fmt::Display for NotSaved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(f, "The file is larger than {} MiB.", MAX_FILE >> 20),
            Self::Full => f.write_str("The drive with Downloads does not have enough free space."),
            Self::Acts => f.write_str(
                "Files of this type can act without being opened, or change a program beside them. Put the file in a .zip archive first.",
            ),
            Self::Unmarked(kind) => write!(
                f,
                "The drive with Downloads cannot mark a file as come from outside, and this one is not harmless by its type ({}).",
                kind.label()
            ),
            Self::Changed => f.write_str("The file changed while it was copied."),
            Self::Folder(why) => f.write_str(why),
            Self::Names => f.write_str("Downloads has too many files of this name."),
            Self::Windows(error) => write!(f, "Windows did not allow it: {error}"),
        }
    }
}

impl From<io::Error> for NotSaved {
    fn from(error: io::Error) -> Self {
        let full = [ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL, ERROR_DISK_QUOTA_EXCEEDED].map(|full| full.0 as i32);
        if error.raw_os_error().is_some_and(|code| full.contains(&code)) {
            Self::Full
        } else {
            Self::Windows(error)
        }
    }
}

/// The Downloads folder, held open: what `look` said of it and what `save`
/// writes into are the same folder, wherever its path leads by then.
pub(crate) struct Downloads {
    dir: Dir,
    path: PathBuf,
    marks: bool,
}

/// What a file will be, before anything is written: for the question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Look {
    /// The name free now. `Saved::name` can be the next one.
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    /// Whether the file will carry the mark of one from the internet.
    pub marked: bool,
    /// The file's own name, where `name` may have a number.
    pub wanted: String,
}

#[derive(Debug)]
pub(crate) struct Saved {
    pub name: String,
    pub path: PathBuf,
    /// The name of the look was taken meanwhile, and this is the next.
    pub renumbered: bool,
}

/// Whether a file from an environment may go into the folder whose real path is
/// `path`: not into Tonarius's data, a CLI account's folder or the Library. The core
/// of This PC says so, as it is the one that knows where those are.
pub(crate) fn judge(path: &Path) -> Result<bool, String> {
    Policy::current().map(|kept| kept.kept_back(path).is_none())
}

impl Downloads {
    /// Where Downloads is now: it is asked anew for each file, since the
    /// person can move it. `judge` has `judge`'s word on its real path.
    pub(crate) fn current(judge: impl FnOnce(&Path) -> Result<bool, String>) -> Result<Self, NotSaved> {
        let folder = crate::paths::known_folder(&windows::Win32::UI::Shell::FOLDERID_Downloads)
            .ok_or(NotSaved::Folder("Windows has no Downloads folder for this user."))?;
        Self::open(&folder, judge)
    }

    /// Links on the way to `folder` are the person's own and followed. It is held
    /// open before it is judged: what was judged is what is written to.
    pub(crate) fn open(folder: &Path, judge: impl FnOnce(&Path) -> Result<bool, String>) -> Result<Self, NotSaved> {
        let dir = Dir::open_followed(folder)?;
        let path = final_path_with(dir.handle(), Walk::File).map_err(|_| NotSaved::Folder("Downloads is not on a drive of this PC."))?;
        match judge(&path) {
            Ok(true) => {}
            Ok(false) => return Err(NotSaved::Folder("Downloads is inside a folder of Tonarius's own or of a CLI account.")),
            Err(_) => return Err(NotSaved::Folder("Tonarius could not check where its own folders and the CLI accounts are.")),
        }
        let volume = volume::of(dir.handle(), &path.to_string_lossy())?;
        Ok(Self { dir, path, marks: volume.flags & NAMED_STREAMS != 0 })
    }

    /// The folder's real path, for the dialog.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// What a file the environment calls `name` would be here. Writes nothing,
    /// and refuses what no yes can change.
    pub(crate) fn look(&self, name: &str, size: u64) -> Result<Look, NotSaved> {
        let wanted = clean(name);
        let kind = Kind::of(&wanted);
        match kind.class() {
            Class::Refused => return Err(NotSaved::Acts),
            Class::Warned if !self.marks => return Err(NotSaved::Unmarked(kind)),
            Class::Warned | Class::Plain => {}
        }
        if size > MAX_FILE {
            return Err(NotSaved::TooLarge);
        }
        fits(size, self.free()?)?;
        let name = (1..=MAX_NUMBER).map(|n| numbered(&wanted, n)).find(|name| !self.dir.taken(name)).ok_or(NotSaved::Names)?;
        Ok(Look { name, kind, size, marked: self.marks, wanted })
    }

    /// Begins the file of `look`, whose content the environment said has the
    /// hash `sha256`. Nothing is seen in Downloads under its name until
    /// `Saving::finish`.
    pub(crate) fn save(&self, look: &Look, sha256: [u8; 32]) -> Result<Saving<'_>, NotSaved> {
        fits(look.size, self.free()?)?;
        let part = format!("Tonarius-{}.part", crate::secret::random_hex(8));
        let file = self.dir.create_new(&part, false)?;
        let begun = if look.marked { Dir::mark_from_internet(&file) } else { Ok(()) }.and_then(|()| Dir::vanishes(&file, true));
        if let Err(error) = begun {
            self.dir.remove_file(&file, &part);
            return Err(error.into());
        }
        Ok(Saving { to: self, look: look.clone(), file, part, left: look.size, hash: Sha256::new(), sha256 })
    }

    /// Renames the finished file to the first free name. A name can be taken
    /// at any moment, so the rename itself finds out.
    fn name(&self, file: &File, part: &str, wanted: &str) -> Result<String, NotSaved> {
        for name in (1..=MAX_NUMBER).map(|n| numbered(wanted, n)) {
            match self.dir.rename(&self.dir, file, part, &name, false) {
                Ok(()) => return Ok(name),
                Err(_) if self.dir.taken(&name) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(NotSaved::Names)
    }

    fn free(&self) -> Result<u64, NotSaved> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let path: Vec<u16> = verbatim(&self.path).as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0;
        // SAFETY: a NUL-terminated path and a number to write, both live
        // through the call.
        unsafe { GetDiskFreeSpaceExW(PCWSTR(path.as_ptr()), Some(&mut free), None, None) }.map_err(io::Error::from)?;
        Ok(free)
    }
}

fn fits(size: u64, free: u64) -> Result<(), NotSaved> {
    if size < free {
        Ok(())
    } else {
        Err(NotSaved::Full)
    }
}

/// A file on its way. Dropped, by an error or a caller that gives up, it
/// leaves nothing.
pub(crate) struct Saving<'a> {
    to: &'a Downloads,
    look: Look,
    file: File,
    part: String,
    left: u64,
    hash: Sha256,
    sha256: [u8; 32],
}

impl Saving<'_> {
    /// The next bytes. Takes the file and gives it back, so that after an
    /// error there is none to go on with.
    pub(crate) fn chunk(mut self, bytes: &[u8]) -> Result<Self, NotSaved> {
        self.left = self.left.checked_sub(bytes.len() as u64).ok_or(NotSaved::Changed)?;
        self.file.write_all(bytes)?;
        self.hash.update(bytes);
        Ok(self)
    }

    /// The whole file under its name, if it is the one that was promised.
    pub(crate) fn finish(self) -> Result<Saved, NotSaved> {
        if self.left != 0 || self.hash.finalize()[..] != self.sha256 {
            return Err(NotSaved::Changed);
        }
        // A drive can say only now that it had no room.
        self.file.sync_all()?;
        Dir::vanishes(&self.file, false)?;
        let named = self.to.name(&self.file, &self.part, &self.look.wanted);
        if named.is_err() && Dir::vanishes(&self.file, true).is_err() {
            self.to.dir.remove_file(&self.file, &self.part);
        }
        let name = named?;
        Ok(Saved { path: self.to.path.join(&name), renumbered: name != self.look.name, name })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::host_read::{protection_path, ProtectedFolder};
    use super::*;
    use crate::checkout::link_dir;
    use std::fs;

    fn by(kept: &Policy) -> impl FnOnce(&Path) -> Result<bool, String> + '_ {
        |path| Ok(kept.kept_back(path).is_none())
    }

    fn open(folder: &Path) -> Downloads {
        Downloads::open(folder, |_| Ok(true)).unwrap()
    }

    fn hash(bytes: &[u8]) -> [u8; 32] {
        Sha256::digest(bytes).into()
    }

    fn save(to: &Downloads, name: &str, bytes: &[u8]) -> Result<Saved, NotSaved> {
        let look = to.look(name, bytes.len() as u64)?;
        bytes.chunks(3).try_fold(to.save(&look, hash(bytes))?, Saving::chunk)?.finish()
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    fn mark(file: &Path) -> String {
        fs::read_to_string(format!("{}:Zone.Identifier", file.display())).unwrap()
    }

    #[test]
    fn host_file_a_whole_file_is_saved_marked_and_under_its_own_name() {
        let dir = tempfile::tempdir().unwrap();
        let to = open(dir.path());
        let saved = save(&to, "/home/agent/projects/site/report.pdf", b"the report").unwrap();
        assert_eq!((saved.name.as_str(), saved.renumbered), ("report.pdf", false));
        assert_eq!(fs::read(&saved.path).unwrap(), b"the report");
        assert_eq!(mark(&saved.path), "[ZoneTransfer]\r\nZoneId=3\r\n");
        assert_eq!(names(dir.path()), ["report.pdf"]);
        // It is an ordinary file from here on.
        drop(to);
        fs::write(&saved.path, "edited").unwrap();
        fs::remove_file(&saved.path).unwrap();
        assert!(save(&open(dir.path()), "empty.txt", b"").is_ok());
    }

    #[test]
    fn host_file_a_look_writes_nothing_and_says_what_will_be() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("Report.PDF"), "older").unwrap();
        fs::create_dir(dir.path().join("report (2).pdf")).unwrap();
        let to = open(dir.path());
        let look = to.look("out/report.pdf", 5).unwrap();
        assert_eq!((look.name.as_str(), look.kind, look.marked), ("report (3).pdf", Kind::Pdf, true));
        assert_eq!(to.look("setup.pdf.exe", 5).unwrap().kind, Kind::Program);
        assert_eq!(names(dir.path()), ["Report.PDF", "report (2).pdf"]);
        assert_eq!(to.path(), protection_path(dir.path()).unwrap());
    }

    #[test]
    fn host_file_the_part_is_marked_before_the_first_byte_and_nobody_else_opens_it() {
        let dir = tempfile::tempdir().unwrap();
        let to = open(dir.path());
        let saving = to.save(&to.look("a.exe", 4).unwrap(), hash(b"MZ!!")).unwrap();
        let [part] = &names(dir.path())[..] else { panic!("one file") };
        assert!(part.starts_with("Tonarius-") && part.ends_with(".part"), "{part}");
        assert!(fs::read(dir.path().join(part)).is_err());
        let saved = saving.chunk(b"MZ!!").unwrap().finish().unwrap();
        assert!(mark(&saved.path).contains("ZoneId=3"));
    }

    #[test]
    fn host_file_another_size_or_content_than_promised_saves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let to = open(dir.path());
        let look = to.look("a.txt", 6).unwrap();
        let begin = || to.save(&look, hash(b"agreed")).unwrap();
        assert!(matches!(begin().chunk(b"agree").unwrap().finish(), Err(NotSaved::Changed)), "short");
        assert!(matches!(begin().chunk(b"agreed").unwrap().chunk(b"!"), Err(NotSaved::Changed)), "long");
        assert!(matches!(begin().chunk(b"AGREED").unwrap().finish(), Err(NotSaved::Changed)), "other");
        // Given up halfway, as by a lost link.
        drop(begin().chunk(b"agr").unwrap());
        assert_eq!(names(dir.path()), [""; 0]);
        assert!(begin().chunk(b"agreed").unwrap().finish().is_ok());
    }

    #[test]
    fn host_file_a_name_taken_in_between_is_left_alone_and_the_next_one_said() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let to = open(dir.path());
        let look = to.look("a.txt", 3).unwrap();
        assert_eq!(look.name, "a.txt");
        let saving = to.save(&look, hash(b"new")).unwrap().chunk(b"new").unwrap();
        fs::write(dir.path().join("A.txt"), "theirs").unwrap();
        link_dir(&dir.path().join("a (2).txt"), elsewhere.path());
        let saved = saving.finish().unwrap();
        assert_eq!((saved.name.as_str(), saved.renumbered), ("a (3).txt", true));
        assert_eq!(fs::read(dir.path().join("A.txt")).unwrap(), b"theirs");
        assert_eq!(names(elsewhere.path()), [""; 0]);
        assert_eq!(names(dir.path()), ["A.txt", "a (2).txt", "a (3).txt"]);
        fs::remove_dir(dir.path().join("a (2).txt")).unwrap();
    }

    /// Neither Tonarius's own files nor a browser's, which it finishes by a rename.
    #[test]
    fn host_file_a_copy_out_of_downloads_holds_up_no_file_coming_in() {
        use super::super::{places::tests::Pc, reader::Reading};
        let pc = Pc::new();
        let file = pc.file(r"Users\sam\Downloads\out.txt", b"going out");
        let folder = file.parent().unwrap();
        let mut reading = Reading::begin(&pc.offer(&file).unwrap()).unwrap();
        fs::write(folder.join("page.crdownload"), "x").unwrap();
        fs::rename(folder.join("page.crdownload"), folder.join("page.html")).unwrap();
        fs::rename(pc.file(r"Work\moved.txt", b"x"), folder.join("moved.txt")).unwrap();
        assert_eq!(save(&open(folder), "in.txt", b"coming in").unwrap().name, "in.txt");
        assert_eq!(reading.chunk().unwrap().unwrap(), b"going out");
        drop(reading);
        assert_eq!(names(folder), ["in.txt", "moved.txt", "out.txt", "page.html"]);
    }

    #[test]
    fn host_file_with_no_name_left_nothing_stays() {
        let dir = tempfile::tempdir().unwrap();
        let to = open(dir.path());
        let look = to.look("a.txt", 1).unwrap();
        let saving = to.save(&look, hash(b"x")).unwrap().chunk(b"x").unwrap();
        for n in 1..=MAX_NUMBER {
            fs::write(dir.path().join(numbered("a.txt", n)), "").unwrap();
        }
        assert!(matches!(saving.finish(), Err(NotSaved::Names)));
        assert_eq!(names(dir.path()).len(), MAX_NUMBER as usize);
        assert!(matches!(to.look("a.txt", 1), Err(NotSaved::Names)));
    }

    #[test]
    fn host_file_refuses_by_type_size_and_room() {
        let dir = tempfile::tempdir().unwrap();
        let mut to = open(dir.path());
        for name in ["desktop.ini", "x/ desktop.ini. ", "a.lnk", "version.dll", "tool.exe.config"] {
            assert!(matches!(to.look(name, 1), Err(NotSaved::Acts)), "{name}");
        }
        assert!(to.look("a.zip", MAX_FILE).is_ok());
        assert!(matches!(to.look("a.zip", MAX_FILE + 1), Err(NotSaved::TooLarge)));
        // A volume that keeps no mark, such as exFAT.
        to.marks = false;
        assert!(matches!(to.look("a.exe", 1), Err(NotSaved::Unmarked(Kind::Program))));
        assert!(matches!(to.look("a.qqq", 1), Err(NotSaved::Unmarked(Kind::Unknown))));
        assert!(!to.look("a.txt", 1).unwrap().marked);
        let plain = save(&to, "a.txt", b"x").unwrap();
        assert!(fs::read(format!("{}:Zone.Identifier", plain.path.display())).is_err());
    }

    /// No drive is filled for this: the check takes the free space as a
    /// number, and what Windows says of a full one while writing is told apart.
    #[test]
    fn host_file_a_full_drive_is_said_as_such() {
        assert!(fits(10, 11).is_ok());
        for free in [0, 9, 10] {
            assert!(matches!(fits(10, free), Err(NotSaved::Full)));
        }
        for code in [112, 39, 1295] {
            assert!(matches!(NotSaved::from(io::Error::from_raw_os_error(code)), NotSaved::Full), "{code}");
        }
        assert!(matches!(NotSaved::from(io::Error::from_raw_os_error(5)), NotSaved::Windows(_)));
        let dir = tempfile::tempdir().unwrap();
        assert!(open(dir.path()).free().unwrap() > 0);
    }

    #[test]
    fn host_file_a_moved_downloads_is_followed_and_one_in_tonarius_folders_refused() {
        let base = tempfile::tempdir().unwrap();
        let (real, account) = (base.path().join("real"), base.path().join("account"));
        fs::create_dir_all(account.join("Downloads")).unwrap();
        fs::create_dir(&real).unwrap();
        let link = base.path().join("Downloads");
        link_dir(&link, &real);
        let to = open(&link);
        assert_eq!(to.path().file_name(), real.file_name());
        // Led elsewhere after the look, the file still goes where it said.
        let look = to.look("a.txt", 1).unwrap();
        fs::remove_dir(&link).unwrap();
        link_dir(&link, &account);
        to.save(&look, hash(b"x")).unwrap().chunk(b"x").unwrap().finish().unwrap();
        assert_eq!((names(&real), names(&account)), (vec!["a.txt".to_owned()], vec!["Downloads".to_owned()]));

        for folder in [ProtectedFolder::Accounts, ProtectedFolder::TonariusData, ProtectedFolder::Library] {
            let kept = Policy::new(vec![(protection_path(&account).unwrap(), folder)]);
            for path in [&link, &account.join("Downloads")] {
                assert!(matches!(Downloads::open(path, by(&kept)), Err(NotSaved::Folder(_))));
            }
        }
        // The profile, closed to binds, has Downloads in it.
        let profile = Policy::new(vec![(protection_path(base.path()).unwrap(), ProtectedFolder::Profile)]);
        assert!(Downloads::open(&real, by(&profile)).is_ok());
        assert!(matches!(Downloads::open(&real, |_| Err("no core".into())), Err(NotSaved::Folder(_))), "unjudged");
        fs::remove_dir(&link).unwrap();
        assert!(Downloads::open(&link, |_| Ok(true)).is_err());
    }
}

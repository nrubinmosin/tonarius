//! Reads the one file the person allowed, and only that: the file at the real
//! path of the `Offer`, reached by no link, with the identity, size and times
//! noted when they were asked. From here to the end nobody can write to it,
//! rename it or put another in its place: Windows lets no writer in, and refuses
//! the file to begin with while one has it open or mapped for writing. The
//! folders on the way keep their names and are no links until the end, and
//! others still save and rename files in them.

use super::super::host_read::{final_path_with, open_with, Walk};
use super::places::{beginning, content, facts, private_key, Answer, Offer, Reason, Refused, LOOKED_THROUGH};
use std::fs::File;
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use windows::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};

/// An allowed file, open for its copy.
pub(crate) struct Reading {
    file: File,
    /// The folders on the way, held against a rename (`Walk::File`).
    _parents: Vec<File>,
    /// What was looked through for a key and not handed out yet.
    start: Vec<u8>,
    left: u64,
    /// What the person was told, and the file had when it was opened.
    size: u64,
    written: u64,
    here: bool,
}

fn differs(what: &'static str) -> Refused {
    Refused::new(Answer::Changed, Reason::Differs(what))
}

/// A failure to read, told apart where the person can do something about it.
fn failed(error: io::Error, here: bool) -> Refused {
    let busy = [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION].map(|busy| busy.0 as i32);
    let answer = match error.raw_os_error() {
        Some(code) if busy.contains(&code) => Answer::Busy,
        _ if !here => Answer::NotFetched,
        _ => Answer::Unavailable,
    };
    Refused::new(answer, Reason::Windows(error))
}

impl Reading {
    /// After the person's yes to `offer`. Fetches a file its cloud provider
    /// keeps online, so it can take as long as that does.
    pub(crate) fn begin(offer: &Offer) -> Result<Self, Refused> {
        let opened = open_with(&offer.path, Walk::File).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => differs("its place"),
            _ => failed(error, true),
        })?;
        if opened.redirected {
            return Err(differs("its place"));
        }
        // Judged by this handle alone, which is the one read from.
        let mut file = content(&offer.path, &opened, true).map_err(|error| failed(error, true))?;
        let now = facts(&file).map_err(|reason| Refused::new(Answer::Changed, reason))?;
        let same = [
            (final_path_with(&file, Walk::File).is_ok_and(|path| path == offer.path), "its path"),
            (now.identity == offer.identity, "its identity"),
            (now.size == offer.size, "its size"),
            (now.written == offer.written, "the time of its last change"),
            // Fetched or let go in between, it has no such time to compare.
            (now.changed.is_none() || offer.changed.is_none() || now.changed == offer.changed, "the time of its last change of any kind"),
        ];
        if let Some((_, what)) = same.into_iter().find(|(same, _)| !same) {
            return Err(differs(what));
        }
        let start = beginning(&mut file).map_err(|error| failed(error, now.here))?;
        let (size, written) = (now.size, now.written);
        let reading = Self { file, _parents: opened.parents, start, left: size, size, written, here: now.here };
        reading.still_the_same()?;
        if private_key(&reading.start) {
            return Err(Refused::unavailable(Reason::PrivateKey));
        }
        Ok(reading)
    }

    /// Writers are shut out, but not the provider of a file kept online: it can
    /// have a newer version by now and bring that one when the file is fetched.
    fn still_the_same(&self) -> Result<(), Refused> {
        let now = self.file.metadata().map_err(|error| failed(error, self.here))?;
        if now.file_size() != self.size {
            return Err(differs("its size"));
        }
        if now.last_write_time() != self.written {
            return Err(differs("the time of its last change"));
        }
        Ok(())
    }

    /// The whole file, `MAX_FILE` at most. Whoever wants to write to it can again.
    pub(crate) fn whole(mut self) -> Result<Vec<u8>, Refused> {
        let mut bytes = Vec::with_capacity(self.size as usize);
        while let Some(piece) = self.chunk()? {
            bytes.extend(piece);
        }
        Ok(bytes)
    }

    /// The next piece, at most `CHUNK` long; None after the last, when all of
    /// the size the person was told has been handed out and the file is still
    /// the same. Without that None the pieces are not the file.
    pub(super) fn chunk(&mut self) -> Result<Option<Vec<u8>>, Refused> {
        const _: () = assert!(LOOKED_THROUGH <= super::CHUNK);
        let mut piece = std::mem::take(&mut self.start);
        if piece.is_empty() {
            let wanted = self.left.min(super::CHUNK as u64);
            (&mut self.file).take(wanted).read_to_end(&mut piece).map_err(|error| failed(error, self.here))?;
        }
        self.left = self.left.checked_sub(piece.len() as u64).ok_or_else(|| differs("its size"))?;
        match (piece.is_empty(), self.left) {
            (true, 0) => self.still_the_same().map(|()| None),
            (true, _) => Err(differs("its size")),
            (false, _) => Ok(Some(piece)),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::online::{placeholder, Root, View, FETCHED, LONGER, NEWER, PLAIN, TIME};
    use super::super::places::tests::Pc;
    use super::*;
    use crate::checkout::link_dir;
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;
    use std::sync::atomic::Ordering;

    fn read(offer: &Offer) -> Result<Vec<u8>, Refused> {
        let mut reading = Reading::begin(offer)?;
        let mut all = Vec::new();
        while let Some(piece) = reading.chunk()? {
            assert!(piece.len() <= super::super::CHUNK);
            all.extend(piece);
        }
        Ok(all)
    }

    fn changed(offer: &Offer, what: &str) {
        let refused = read(offer).unwrap_err();
        assert_eq!(refused.answer, Answer::Changed, "{what}: {:?}", refused.reason);
    }

    #[test]
    fn host_file_an_allowed_file_is_read_whole_and_nobody_writes_to_it_meanwhile() {
        let pc = Pc::new();
        let content: Vec<u8> = (0..200_000u32).map(|n| n as u8).collect();
        let file = pc.file(r"Work\in\data.bin", &content);
        let offer = pc.offer(&file).unwrap();
        // The question holds nothing: the folder is moved away and back.
        fs::rename(pc.path(r"Work\in"), pc.path(r"Work\out")).unwrap();
        fs::rename(pc.path(r"Work\out"), pc.path(r"Work\in")).unwrap();
        assert_eq!(read(&offer).unwrap(), content);
        let mut reading = Reading::begin(&offer).unwrap();
        reading.chunk().unwrap().unwrap();
        assert!(fs::write(&file, "other").is_err());
        assert!(fs::remove_file(&file).is_err());
        assert!(fs::rename(&file, pc.path(r"Work\in\b.bin")).is_err());
        assert!(fs::rename(pc.path(r"Work\in"), pc.path(r"Work\gone")).is_err());
        assert_eq!(fs::read(&file).unwrap(), content, "reading stays open to all");
        drop(reading);
        fs::write(&file, "other").unwrap();
        let empty = pc.file(r"Work\empty.txt", b"");
        assert_eq!(read(&pc.offer(&empty).unwrap()).unwrap(), b"");
    }

    #[test]
    fn host_file_any_change_between_the_question_and_the_copy_is_found() {
        let pc = Pc::new();
        let fresh = || {
            let _ = fs::remove_file(pc.path(r"Work\b.txt"));
            let _ = fs::remove_file(pc.path(r"Work\a.txt"));
            let file = pc.file(r"Work\a.txt", b"agreed");
            (pc.offer(&file).unwrap(), file)
        };
        let (offer, file) = fresh();
        fs::write(&file, "agreed and more").unwrap();
        changed(&offer, "size");

        // The same size, and the time set back as a tool in a guest can.
        let (offer, file) = fresh();
        let before = fs::metadata(&file).unwrap().modified().unwrap();
        // Past the tick of the file system's clock the file was made in.
        std::thread::sleep(std::time::Duration::from_millis(100));
        fs::write(&file, "AGREED").unwrap();
        fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(before).unwrap();
        changed(&offer, "content");

        let (offer, file) = fresh();
        fs::rename(&file, pc.path(r"Work\b.txt")).unwrap();
        changed(&offer, "gone");
        fs::copy(pc.path(r"Work\b.txt"), &file).unwrap();
        changed(&offer, "another file");

        let (offer, file) = fresh();
        fs::hard_link(&file, pc.path(r"Work\b.txt")).unwrap();
        changed(&offer, "a second name");

        let (offer, file) = fresh();
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(read(&offer).is_err());
        fs::remove_dir(&file).unwrap();
    }

    #[test]
    fn host_file_a_junction_put_in_the_way_after_the_question_is_not_followed() {
        let pc = Pc::new();
        let file = pc.file(r"Work\in\a.txt", b"agreed");
        let offer = pc.offer(&file).unwrap();
        pc.file(r"Users\sam\AppData\Roaming\a.txt", b"secret");
        for target in [r"Users\sam\AppData\Roaming", r"Work\moved"] {
            // The second leads back to the very file that was allowed.
            fs::rename(pc.path(r"Work\in"), pc.path(r"Work\moved")).unwrap();
            link_dir(&pc.path(r"Work\in"), &pc.path(target));
            changed(&offer, target);
            fs::remove_dir(pc.path(r"Work\in")).unwrap();
            fs::rename(pc.path(r"Work\moved"), pc.path(r"Work\in")).unwrap();
        }
        assert_eq!(read(&offer).unwrap(), b"agreed");
        // Asked for through a link that is turned after: the real path counts.
        let link = pc.path("link");
        link_dir(&link, &pc.path(r"Work\in"));
        let offer = pc.offer(&link.join("a.txt")).unwrap();
        fs::remove_dir(&link).unwrap();
        link_dir(&link, &pc.path(r"Users\sam\AppData\Roaming"));
        assert_eq!(read(&offer).unwrap(), b"agreed");
        fs::remove_dir(&link).unwrap();
    }

    #[test]
    fn host_file_one_that_is_open_for_writing_is_said_to_be() {
        let pc = Pc::new();
        let file = pc.file(r"Work\a.txt", b"agreed");
        let offer = pc.offer(&file).unwrap();
        let writer = fs::OpenOptions::new().write(true).share_mode(7).open(&file).unwrap();
        assert_eq!(read(&offer).unwrap_err().answer, Answer::Busy);
        drop(writer);
        assert_eq!(read(&offer).unwrap(), b"agreed");
    }

    /// The times can be set by a handle no sharing keeps out.
    #[test]
    fn host_file_one_whose_time_moves_during_the_copy_does_not_end_well() {
        let pc = Pc::new();
        let file = pc.file(r"Work\a.bin", &[b'a'; 100_000]);
        let offer = pc.offer(&file).unwrap();
        let mut reading = Reading::begin(&offer).unwrap();
        let mut length = 0;
        while length < 100_000 {
            length += reading.chunk().unwrap().unwrap().len();
        }
        let later = fs::metadata(&file).unwrap().modified().unwrap() + std::time::Duration::from_secs(1);
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        fs::OpenOptions::new().access_mode(FILE_WRITE_ATTRIBUTES).open(&file).unwrap().set_modified(later).unwrap();
        assert_eq!(reading.chunk().unwrap_err().answer, Answer::Changed);
    }

    /// A program can close its handle and go on writing through a view.
    #[test]
    fn host_file_one_that_is_mapped_for_writing_is_said_to_be() {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_WRITE, PAGE_READWRITE};
        let pc = Pc::new();
        let file = pc.file(r"Work\a.txt", b"agreed");
        let writer = fs::OpenOptions::new().read(true).write(true).share_mode(7).open(&file).unwrap();
        // SAFETY: the file is open; the mapping made of it is closed once, and
        // the view taken down below.
        let view = unsafe {
            let mapping = CreateFileMappingW(HANDLE(writer.as_raw_handle()), None, PAGE_READWRITE, 0, 0, None).unwrap();
            let view = MapViewOfFile(mapping, FILE_MAP_WRITE, 0, 0, 0);
            CloseHandle(mapping).unwrap();
            view
        };
        assert!(!view.Value.is_null());
        drop(writer);
        let offer = pc.offer(&file).unwrap();
        assert_eq!(read(&offer).unwrap_err().answer, Answer::Busy);
        // SAFETY: the view made above, nothing of which is used after.
        unsafe { UnmapViewOfFile(view) }.unwrap();
        assert_eq!(read(&pc.offer(&file).unwrap()).unwrap(), b"agreed");
    }

    /// Makes the folder a junction to `target` where it stands, as a program
    /// can that writes to it.
    pub(in super::super) fn turn(folder: &Path, target: &Path) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::IO::DeviceIoControl;
        const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
        const MOUNT_POINT: u32 = 0xA000_0003;
        let name: Vec<u8> = format!(r"\??\{}", target.display()).encode_utf16().flat_map(u16::to_le_bytes).collect();
        let length = name.len() as u16;
        let mut data = MOUNT_POINT.to_le_bytes().to_vec();
        // The length of what follows; then where the two names are, the second empty.
        for number in [length + 12, 0, 0, length, length + 2, 0] {
            data.extend(number.to_le_bytes());
        }
        data.extend(name);
        data.extend([0; 4]);
        let folder = fs::OpenOptions::new().write(true).share_mode(7).custom_flags(0x0220_0000).open(folder)?;
        let mut done = 0;
        // SAFETY: a folder open through the call, and a buffer of the length given.
        unsafe {
            let (handle, length) = (HANDLE(folder.as_raw_handle()), data.len() as u32);
            DeviceIoControl(handle, FSCTL_SET_REPARSE_POINT, Some(data.as_ptr().cast()), length, None, 0, Some(&mut done), None)
        }?;
        Ok(())
    }

    #[test]
    fn host_file_no_folder_on_the_way_is_swapped_during_the_copy() {
        let pc = Pc::new();
        let file = pc.file(r"Work\in\deep\a.txt", b"agreed");
        let other = pc.file(r"Other\a.txt", b"secret").parent().unwrap().to_owned();
        let mut reading = Reading::begin(&pc.offer(&file).unwrap()).unwrap();
        for folder in ["Work", r"Work\in", r"Work\in\deep"] {
            let folder = pc.path(folder);
            assert!(fs::rename(&folder, pc.path("aside")).is_err(), "{}", folder.display());
            assert!(fs::remove_dir_all(&folder).is_err());
            assert!(turn(&folder, &other).is_err());
        }
        assert_eq!(reading.chunk().unwrap().unwrap(), b"agreed");
        drop(reading);
        // The same is done to an empty folder nobody holds.
        fs::remove_file(&file).unwrap();
        turn(&pc.path(r"Work\in\deep"), &other).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"secret");
        fs::remove_dir(pc.path(r"Work\in\deep")).unwrap();
    }

    #[test]
    fn host_file_one_kept_online_is_a_file_and_fetched_only_after_the_yes() {
        kept_online(false);
        kept_online(true);
    }

    fn kept_online(as_they_are: bool) {
        let _view = View::new(as_they_are);
        let pc = Pc::new();
        let folder = pc.path(r"Users\sam\Online");
        fs::create_dir(&folder).unwrap();
        let Some(mut root) = Root::new(&folder) else { return };
        placeholder(&folder, "Documents", -1, 0);
        let documents = folder.join("Documents");
        placeholder(&documents, "plan.txt", 100_000, 0);
        placeholder(&documents, "server.pem", 1000, 1);
        placeholder(&documents, "id_rsa", 1000, 1);
        placeholder(&documents, "longer.bin", 100_000, LONGER);
        placeholder(&documents, "newer.bin", 100_000, NEWER);

        // The question fetches nothing, and does without the provider.
        let offer = pc.offer(&documents.join("plan.txt")).unwrap();
        let key = pc.offer(&documents.join("server.pem")).unwrap();
        assert_eq!((offer.size, offer.here, offer.written), (100_000, false, TIME as u64));
        assert_eq!(offer.path, documents.join("plan.txt"));
        assert_eq!(pc.offer(&documents.join("id_rsa")).unwrap_err().answer, Answer::Protected);
        assert_eq!(read(&offer).unwrap_err().answer, Answer::NotFetched);
        // Known as the provider's in either view, whose noting it in step moves
        // the time that is left out.
        assert_eq!(offer.changed, None);
        // Binds go by the older rule, which refuses the reparse points it sees.
        assert_eq!(open_with(&documents, Walk::Bind).is_err(), as_they_are);

        let updated = [("longer.bin", "its size", 200_000), ("newer.bin", "the time of its last change", 100_000)]
            .map(|(name, what, size)| (documents.join(name), pc.offer(&documents.join(name)).unwrap(), what, size));

        let before = FETCHED.load(Ordering::SeqCst);
        root.connect();
        assert!(pc.offer(&documents.join("plan.txt")).is_ok());
        assert_eq!(FETCHED.load(Ordering::SeqCst), before);
        assert_eq!(read(&offer).unwrap(), vec![PLAIN; 100_000]);
        assert_eq!(FETCHED.load(Ordering::SeqCst), before + 1);
        // Fetched since the question, it is still the file that was shown.
        assert_eq!(read(&offer).unwrap(), vec![PLAIN; 100_000]);
        // A key can be seen only once it is here, and goes no further.
        let refused = read(&key).unwrap_err();
        assert!(matches!((refused.answer, refused.reason), (Answer::Unavailable, Reason::PrivateKey)));

        // The provider has a newer version by the time it is asked for the file.
        for (path, offer, expected, size) in updated {
            let before = FETCHED.load(Ordering::SeqCst);
            let refused = Reading::begin(&offer).err().unwrap();
            assert!(FETCHED.load(Ordering::SeqCst) > before, "it was as agreed until it was fetched");
            assert_eq!(refused.answer, Answer::Changed);
            assert!(matches!(refused.reason, Reason::Differs(what) if what == expected), "{:?}", refused.reason);
            assert_eq!(read(&pc.offer(&path).unwrap()).unwrap(), vec![PLAIN; size]);
        }

        // Now it is here, and still a file of the provider's.
        let offer = pc.offer(&documents.join("plan.txt")).unwrap();
        assert!(offer.here);
        fs::write(documents.join("plan.txt"), "other").unwrap();
        changed(&offer, "written to");
    }
}

//! What the volume a file or folder is on can be trusted with, as Windows
//! tells it through a handle on that file: whether it keeps ACLs (a private
//! file is private only where it does) and whether a file's id names it for
//! as long as it exists (the single instance's key, single.rs).

/// `FILE_PERSISTENT_ACLS`: the volume keeps the ACLs set on its files.
const PERSISTENT_ACLS: u32 = 0x0000_0008;
/// `FILE_SUPPORTS_OPEN_BY_FILE_ID`: a file can be opened by its id, which
/// the file system therefore keeps for the file's life.
const OPEN_BY_FILE_ID: u32 = 0x0100_0000;

/// A volume, as `GetVolumeInformationByHandleW` and the path to a file on it
/// describe it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// The file system's name: NTFS, ReFS, FAT32, exFAT and so on.
    pub file_system: String,
    /// Its `FILE_*` flags.
    pub flags: u32,
    /// Reached over the network: its path is a UNC one.
    pub remote: bool,
}

impl Volume {
    /// Whether the volume keeps ACLs: FAT and exFAT keep none, so a file
    /// made private there is readable by everyone who can reach the volume.
    pub fn persistent_acls(&self) -> bool {
        self.flags & PERSISTENT_ACLS != 0
    }

    /// Whether a file's id stays its own for as long as the file does: a
    /// local volume that opens files by id. Not FAT or exFAT, whose ids are
    /// where a directory entry sits and change as entries move, whatever the
    /// flags say; not a share, whose server may make ids up, give part of
    /// one, or fail to give any.
    pub fn stable_ids(&self) -> bool {
        let fat = matches!(self.file_system.to_ascii_lowercase().as_str(), "fat" | "fat12" | "fat16" | "fat32" | "vfat" | "exfat");
        !self.remote && !fat && self.flags & OPEN_BY_FILE_ID != 0
    }
}

/// The path Windows resolves the handle `file` to, normalized, in its `\\?\`
/// form (`\\?\C:\…`, `\\?\UNC\server\share\…`): every link and junction on
/// the way followed as it was when the file was opened, each name spelled as
/// the volume keeps it.
#[cfg(windows)]
pub fn final_path(file: &std::fs::File) -> std::io::Result<String> {
    use windows::Win32::Storage::FileSystem::{FILE_NAME_NORMALIZED, VOLUME_NAME_DOS};
    path_with_flags(file, FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0)
}

/// `final_path` without the volume, which some RAM disks have no name for: the
/// names of the file and of the folders above it, each as the volume keeps it.
#[cfg(windows)]
pub fn long_names(file: &std::fs::File) -> std::io::Result<String> {
    use windows::Win32::Storage::FileSystem::{FILE_NAME_NORMALIZED, VOLUME_NAME_NONE};
    path_with_flags(file, FILE_NAME_NORMALIZED.0 | VOLUME_NAME_NONE.0)
}

/// Whether Windows tells where the folder `dir` is in any of the forms the
/// setup asks for, one after another (windows/items.nsh `TonariusOpenItem`): some
/// RAM disks have no name by letter. True for one that does not open.
#[cfg(windows)]
pub fn tells_places(dir: &std::path::Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, VOLUME_NAME_DOS, VOLUME_NAME_GUID, VOLUME_NAME_NONE, VOLUME_NAME_NT,
    };
    let Ok(dir) = std::fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(dir) else { return true };
    [VOLUME_NAME_DOS, VOLUME_NAME_GUID, VOLUME_NAME_NT, VOLUME_NAME_NONE].iter().any(|form| path_with_flags(&dir, form.0).is_ok())
}

#[cfg(windows)]
fn path_with_flags(file: &std::fs::File, flags: u32) -> std::io::Result<String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW, GETFINALPATHNAMEBYHANDLE_FLAGS};
    let handle = HANDLE(file.as_raw_handle());
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: a handle open for as long as `file`; the buffer is the
        // length passed with it.
        let n = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, GETFINALPATHNAMEBYHANDLE_FLAGS(flags)) } as usize;
        if n == 0 {
            return Err(std::io::Error::last_os_error());
        }
        // Too small: `n` is the length it needs, its NUL counted.
        if n >= buf.len() {
            buf.resize(n, 0);
            continue;
        }
        buf.truncate(n);
        break;
    }
    String::from_utf16(&buf).map_err(|_| std::io::Error::other("the path is not Unicode"))
}

#[cfg(windows)]
pub(crate) fn direct_disk_target(name: &str) -> bool {
    name.strip_prefix(r"\Device\HarddiskVolume").is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(windows)]
pub(crate) fn local_drive(path: &std::path::Path) -> bool {
    // A drive alias can hide a share or a path through a junction. Inspect
    // the DOS name mapping before asking for the drive type or opening it.
    drive_letter(path).is_some_and(|letter| drive_target(letter).is_ok_and(|name| direct_disk_target(&name)) && drive_type(letter) == 3)
}

/// Whether the letter of a path stands for nothing now, or for a removable
/// disk: nothing there passes `local_drive`. Not said of an alias of another
/// path, whose files can be reached without the letter.
#[cfg(windows)]
pub(crate) fn absent_or_removable(path: &std::path::Path) -> bool {
    drive_letter(path).is_some_and(|letter| none_or_removable(drive_target(letter), || drive_type(letter)))
}

#[cfg(windows)]
fn none_or_removable(target: std::io::Result<String>, kind: impl FnOnce() -> u32) -> bool {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    match target {
        Ok(name) => direct_disk_target(&name) && kind() == 2,
        Err(e) => e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND.0 as i32),
    }
}

/// `path` with a letter `subst` made written out as the path it is an alias of.
/// None where its letter is no alias, or is one of a share (one of this
/// computer's own among them): that is no path of a local drive.
#[cfg(windows)]
pub(crate) fn unaliased(path: &std::path::Path) -> Option<std::path::PathBuf> {
    written_out(path, drive_target)
}

#[cfg(windows)]
fn written_out(path: &std::path::Path, target: impl Fn(u8) -> std::io::Result<String>) -> Option<std::path::PathBuf> {
    let mut at = path.to_path_buf();
    // An alias can lead to another one's letter, each letter once.
    for hop in 0..=26 {
        let name = target(drive_letter(&at)?).unwrap_or_default();
        let Some(alias) = name.strip_prefix(r"\??\").map(std::path::Path::new) else { return (hop > 0).then_some(at) };
        drive_letter(alias)?;
        // Past the drive and its root.
        at = alias.join(at.components().skip(2).collect::<std::path::PathBuf>());
    }
    None
}

/// The server of the share `path` is on, by its own words (`\\server\share\…`) or
/// by what its letter stands for; None where it is on none. An error for a
/// letter of a share that does not say.
#[cfg(windows)]
pub(crate) fn share_server(path: &std::path::Path) -> std::io::Result<Option<String>> {
    use std::path::{Component, Prefix};
    const DRIVE_REMOTE: u32 = 4;
    if let Some(Component::Prefix(prefix)) = path.components().next() {
        if let Prefix::UNC(server, _) | Prefix::VerbatimUNC(server, _) = prefix.kind() {
            return Ok(Some(server.to_string_lossy().into_owned()));
        }
    }
    let Some(letter) = drive_letter(path).filter(|letter| drive_type(*letter) == DRIVE_REMOTE) else { return Ok(None) };
    let target = drive_target(letter)?;
    redirected(&target).map(Some).ok_or_else(|| std::io::Error::other(format!("{target} names no server")))
}

/// The server in what the letter of a share stands for:
/// `\Device\LanmanRedirector\;Z:<session>\server\share`, or `\??\UNC\server\share`
/// of one that `subst` made.
#[cfg(any(windows, test))]
fn redirected(target: &str) -> Option<String> {
    let mut parts = target.strip_prefix(r"\??\UNC\").map(|rest| rest.split('\\')).or_else(|| {
        let (_, rest) = target.rsplit_once(r"\;")?;
        Some(rest.split_once('\\')?.1.split('\\'))
    })?;
    parts.next().filter(|server| !server.is_empty()).map(str::to_owned)
}

/// A letter standing for `folder` until dropped, as `subst` makes one. Nothing
/// is left of it on the disk; one at a time.
#[cfg(all(test, windows))]
pub(crate) struct Subst {
    pub root: std::path::PathBuf,
    target: Vec<u16>,
    _one: std::sync::MutexGuard<'static, ()>,
}

#[cfg(all(test, windows))]
impl Subst {
    pub fn of(folder: &std::path::Path) -> Subst {
        use std::os::windows::ffi::OsStrExt;
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // Not from either end, where other tests look for a letter that is free.
        let letter = (b'H'..=b'T').find(|&letter| drive_target(letter).is_err()).expect("a free drive letter");
        let target = folder.as_os_str().encode_wide().chain([0]).collect();
        let made = Subst { root: format!("{}:\\", letter as char).into(), target, _one };
        made.define(0).unwrap();
        made
    }

    fn define(&self, flags: u32) -> windows::core::Result<()> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{DefineDosDeviceW, DEFINE_DOS_DEVICE_FLAGS};
        let name: Vec<u16> = self.root.as_os_str().encode_wide().take(2).chain([0]).collect();
        // SAFETY: both are NUL-terminated and live through the call.
        unsafe { DefineDosDeviceW(DEFINE_DOS_DEVICE_FLAGS(flags), PCWSTR(name.as_ptr()), PCWSTR(self.target.as_ptr())) }
    }
}

#[cfg(all(test, windows))]
impl Drop for Subst {
    fn drop(&mut self) {
        use windows::Win32::Storage::FileSystem::{DDD_EXACT_MATCH_ON_REMOVE, DDD_REMOVE_DEFINITION};
        let _ = self.define(DDD_REMOVE_DEFINITION.0 | DDD_EXACT_MATCH_ON_REMOVE.0);
    }
}

/// The letter of a path that starts at the root of a drive.
#[cfg(windows)]
fn drive_letter(path: &std::path::Path) -> Option<u8> {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else { return None };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else { return None };
    path.has_root().then_some(letter)
}

/// The device a letter stands for, or the path it is an alias of.
#[cfg(windows)]
fn drive_target(letter: u8) -> std::io::Result<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::QueryDosDeviceW;
    let drive = [u16::from(letter), u16::from(b':'), 0];
    let mut target = [0; 1024];
    // SAFETY: drive is NUL-terminated and target is writable.
    if unsafe { QueryDosDeviceW(PCWSTR(drive.as_ptr()), Some(&mut target)) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let name = target.split(|&ch| ch == 0).next().unwrap_or_default();
    String::from_utf16(name).map_err(|_| std::io::Error::other("the device name is not Unicode"))
}

#[cfg(windows)]
fn drive_type(letter: u8) -> u32 {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: root is NUL-terminated.
    unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }
}

#[cfg(windows)]
pub(crate) fn local_handle(file: &std::fs::File) -> std::io::Result<bool> {
    use windows::Win32::Storage::FileSystem::{FILE_NAME_OPENED, VOLUME_NAME_NT};
    Ok(local_nt_path(&path_with_flags(file, FILE_NAME_OPENED.0 | VOLUME_NAME_NT.0)?))
}

#[cfg(windows)]
pub(crate) fn local_opened_name(file: &std::fs::File) -> std::io::Result<String> {
    use windows::Win32::Storage::FileSystem::{FILE_NAME_NORMALIZED, VOLUME_NAME_NT};
    let path = path_with_flags(file, FILE_NAME_NORMALIZED.0 | VOLUME_NAME_NT.0)?;
    Ok(path.rsplit('\\').next().unwrap_or_default().into())
}

#[cfg(windows)]
fn local_nt_path(path: &str) -> bool {
    let prefix = r"\Device\";
    path.strip_prefix(prefix)
        .and_then(|rest| rest.split('\\').next())
        .is_some_and(|volume| direct_disk_target(&path[..prefix.len() + volume.len()]))
}
/// The volume the file open on `file` is on; `path` is where it resolves
/// (`final_path`), which tells a share.
#[cfg(windows)]
pub fn of(file: &std::fs::File, path: &str) -> std::io::Result<Volume> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::GetVolumeInformationByHandleW;
    let mut flags = 0u32;
    let mut name = [0u16; 64];
    // SAFETY: a handle open for as long as `file`; the flags are written
    // once, the name into the buffer of the length passed.
    unsafe { GetVolumeInformationByHandleW(HANDLE(file.as_raw_handle()), None, None, None, Some(&mut flags), Some(&mut name)) }?;
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    Ok(Volume { file_system: String::from_utf16_lossy(&name[..len]), flags, remote: is_remote(path) })
}

/// A directory's resolved spelling and identity, where the volume keeps IDs.
#[cfg(windows)]
pub(crate) fn directory_stamp(file: &std::fs::File) -> Option<(String, Option<String>)> {
    let path = final_path(file).ok()?;
    let id = of(file, &path).ok().filter(Volume::stable_ids).and_then(|_| file_id(file));
    Some((path, id))
}

/// Whether `path`, as `final_path` gives it, is on a share.
pub fn is_remote(path: &str) -> bool {
    let upper = path.get(..8).map(str::to_ascii_uppercase);
    upper.as_deref() == Some(r"\\?\UNC\") || (path.starts_with(r"\\") && !path.starts_with(r"\\?\"))
}

/// The folder's volume serial number and 128-bit file id; None where the
/// volume gives none.
#[cfg(windows)]
pub(crate) fn file_id(file: &std::fs::File) -> Option<String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO};
    let mut id = FILE_ID_INFO::default();
    // SAFETY: the handle is the File's, open through the call; the buffer is
    // of the size the call is told.
    let got = unsafe {
        GetFileInformationByHandleEx(HANDLE(file.as_raw_handle()), FileIdInfo, (&raw mut id).cast(), size_of::<FILE_ID_INFO>() as u32)
    };
    if got.is_err() || id.FileId.Identifier.iter().all(|b| *b == 0) {
        return None;
    }
    let hex: String = id.FileId.Identifier.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!("{:016x}:{hex}", id.VolumeSerialNumber))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(file_system: &str, flags: u32, remote: bool) -> Volume {
        Volume { file_system: file_system.into(), flags, remote }
    }

    #[test]
    fn a_letter_of_a_share_names_its_server() {
        for target in [
            r"\Device\LanmanRedirector\;Z:0000000000012345\greenhouse\shared",
            r"\Device\Mup\;LanmanRedirector\;Z:0000000000012345\greenhouse\shared\folder",
            r"\??\UNC\greenhouse\shared",
        ] {
            assert_eq!(redirected(target).as_deref(), Some("greenhouse"), "{target}");
        }
        for none in [r"\Device\HarddiskVolume3", r"\??\C:\folder", r"\Device\LanmanRedirector\;Z:0000", r"\??\UNC\"] {
            assert_eq!(redirected(none), None, "{none}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_is_told_the_place_of_as_the_setup_asks_for_it() {
        assert!(tells_places(&std::env::temp_dir()));
        let items = include_str!("../../windows/items.nsh");
        assert!(items.contains("StrCpy $TonariusItemForm \"0124\" 1 $R2"), "the four VOLUME_NAME_ values, in this order");
    }

    /// NTFS, as a Windows 11 drive gives its flags.
    const NTFS: u32 = 0x03E7_2EFF;
    /// FAT32 and exFAT: case kept and Unicode names, and nothing like ACLs
    /// or ids.
    const FAT: u32 = 0x0000_0006;

    #[test]
    fn only_a_local_volume_that_opens_by_id_has_ids_for_good() {
        assert!(volume("NTFS", NTFS, false).stable_ids());
        assert!(volume("ReFS", OPEN_BY_FILE_ID | PERSISTENT_ACLS, false).stable_ids());
        assert!(!volume("NTFS", NTFS, true).stable_ids(), "a share");
        assert!(!volume("NTFS", NTFS & !OPEN_BY_FILE_ID, false).stable_ids());
        for fat in ["FAT", "FAT32", "exFAT", "vfat"] {
            assert!(!volume(fat, FAT, false).stable_ids(), "{fat}");
            assert!(!volume(fat, FAT | OPEN_BY_FILE_ID, false).stable_ids(), "{fat} whatever its flags say");
        }
    }

    #[test]
    fn fat_keeps_no_acls_and_ntfs_does() {
        assert!(volume("NTFS", NTFS, false).persistent_acls());
        assert!(!volume("exFAT", FAT, false).persistent_acls());
        assert!(!volume("FAT32", FAT, false).persistent_acls());
    }

    #[test]
    fn a_unc_path_is_a_share_and_a_drive_is_not() {
        assert!(is_remote(r"\\?\UNC\server\share\Tonarius"));
        assert!(is_remote(r"\\?\unc\server\share\Tonarius"));
        assert!(is_remote(r"\\server\share\Tonarius"));
        assert!(!is_remote(r"\\?\C:\Tonarius"));
        assert!(!is_remote(r"C:\Tonarius"));
        assert!(!is_remote(""));
    }

    #[cfg(windows)]
    #[test]
    fn a_letter_is_absent_or_removable_only_where_it_hides_no_other_path() {
        use std::io::Error;
        let disk = || Ok(r"\Device\HarddiskVolume7".to_owned());
        assert!(none_or_removable(Err(Error::from_raw_os_error(2)), || unreachable!()));
        assert!(!none_or_removable(Err(Error::from_raw_os_error(5)), || unreachable!()));
        assert!(none_or_removable(disk(), || 2));
        assert!(!none_or_removable(disk(), || 3));
        // `subst`, of a folder on any drive, and a mapped share.
        for alias in [r"\??\E:\project", r"\Device\LanmanRedirector\;Z:0\server\share"] {
            assert!(!none_or_removable(Ok(alias.into()), || 2), "{alias}");
        }
        for path in [r"\\server\share\x", r"\\?\Volume{00000000-0000-0000-0000-000000000001}\x", "x", "E:x"] {
            assert!(!absent_or_removable(std::path::Path::new(path)), "{path}");
        }
        let here = tempfile::tempdir().unwrap();
        assert!(local_drive(here.path()) && !absent_or_removable(here.path()));
    }

    #[cfg(windows)]
    #[test]
    fn a_subst_letter_is_written_out_and_one_of_a_share_is_not() {
        use std::path::{Path, PathBuf};
        let target = |letter: u8| {
            Ok(match letter {
                b'E' => r"\Device\HarddiskVolume7",
                b'P' => r"\??\E:\project",
                b'Q' => r"\??\P:\sub",
                b'R' => r"\??\E:\",
                b'G' => r"\??\Y:\gone",
                b'S' => r"\??\UNC\this-computer\share",
                b'Z' => r"\Device\LanmanRedirector\;Z:0\server\share",
                b'L' => r"\??\L:\round",
                _ => return Err(std::io::Error::from_raw_os_error(2)),
            }
            .to_owned())
        };
        let out = |path: &str| written_out(Path::new(path), target);
        for (path, real) in [
            (r"P:\library", r"E:\project\library"),
            (r"P:\", r"E:\project\"),
            (r"Q:\library", r"E:\project\sub\library"),
            (r"R:\library", r"E:\library"),
            (r"\\?\P:\library", r"E:\project\library"),
            (r"G:\library", r"Y:\gone\library"),
        ] {
            assert_eq!(out(path), Some(PathBuf::from(real)), "{path}");
        }
        for path in [r"E:\library", r"S:\library", r"Z:\library", r"Y:\library", r"L:\library", r"\\server\share\library", "library"] {
            assert_eq!(out(path), None, "{path}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn account_editor_refuses_unc_and_mapped_share_targets() {
        use std::path::Path;
        for path in [r"\\server\share\accounts", r"\\?\UNC\server\share\accounts"] {
            assert!(!local_drive(Path::new(path)));
        }
        // QueryDosDeviceW's drive mapping and the resolved NT path of a
        // handle on a share both name a network redirector.
        for target in [r"\Device\Mup\server\share", r"\Device\LanmanRedirector\server\share", r"\??\Z:\project"] {
            assert!(!direct_disk_target(target));
            assert!(!local_nt_path(target));
        }
        assert!(direct_disk_target(r"\Device\HarddiskVolume12"));
        assert!(local_nt_path(r"\Device\HarddiskVolume12\accounts"));
    }
}

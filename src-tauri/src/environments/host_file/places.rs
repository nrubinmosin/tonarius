//! Which file of this PC an environment's chat may ask for at all. What is
//! refused here is refused whatever the person would say; for the rest the
//! person decides, on what `Offer` tells them.
//!
//! The path as written is judged first, by its shape alone and before anything
//! is opened, then the real one it leads to. The walk between them is the one
//! binds are checked by (`host_read.rs`), which stays as strict for them: a
//! bind still reaches nothing in the profile.

use super::super::host_read::{below, clipped, final_path_with, open_with, protection_path, verbatim, OpenPath, Policy, Walk};
use crate::desktop::volume::absent_or_removable;
use crate::held::Dir;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tonarius_docker_proxy::host_bind::windows_source;
use tonarius_window::file_copy::wire::MISSED;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_ProgramData, FOLDERID_UserProfiles, FOLDERID_Windows,
};

/// The most one file of this PC may have: what a paste may (`guest_attachment`).
pub(crate) const MAX_FILE: u64 = tonarius_window::guest_attachment::MAX_FILE;
/// How much of a file is looked through for a private key.
pub(super) const LOOKED_THROUGH: usize = 64 << 10;

/// All that a guest may hear of a refusal. It holds no text and no value of
/// this PC: the reason is `Reason`, for the person's log alone.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) enum Answer {
    /// Not a name of one file. Says nothing of this PC.
    Name,
    /// Protected by the path as written, whether or not anything is there.
    Protected,
    /// Everything else before the person's yes: one answer, or a chat could
    /// find out what is on this PC, whose it is and where Tonarius keeps things.
    Unavailable,
    /// After the yes: it is not the file the person was asked about.
    Changed,
    /// After the yes: another program has it open for writing.
    Busy,
    /// After the yes: OneDrive or its like did not fetch it.
    NotFetched,
}

impl Answer {
    /// What follows on "nothing was copied".
    pub(crate) fn words(self) -> &'static str {
        match self {
            Self::Name => "Name one file by its full Windows path, or as Downloads/, Desktop/ or Documents/ and its name there.",
            Self::Protected => {
                "Tonarius protects this place or this kind of file on Windows, whatever the user would say. That goes by the path alone: \
                 keys, `.env` files, settings, and all in a `.git`, `.docker`, `.codex` or `.claude` folder but the worktrees of the last. \
                 They can paste the file if you need it."
            }
            Self::Unavailable => MISSED,
            Self::Changed => "The file changed after the user was asked.",
            Self::Busy => "Another program has the file open for writing.",
            Self::NotFetched => "The file is kept online and could not be fetched to the PC.",
        }
    }
}

/// Why, for the person and the log on this PC. Never for a guest.
#[derive(Debug)]
pub(crate) enum Reason {
    NotAName,
    /// A folder of Windows' own.
    System,
    /// `AppData`, a name with a dot or the registry's file at the top of a profile.
    ProfilePrivate,
    OtherProfile,
    /// A name that keeps secrets or settings wherever it is.
    SecretName,
    /// A folder of Tonarius's or of a CLI account, in `Policy`'s words.
    Kept(&'static str),
    NoFolder,
    NotAFile,
    HardLinks,
    TooLarge(u64),
    PrivateKey,
    /// What differs from the file the person was asked about.
    Differs(&'static str),
    Unverified,
    Windows(io::Error),
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAName => f.write_str("it is not a full Windows path or a name in Downloads, Desktop or Documents"),
            Self::System => f.write_str("it is in a folder of Windows itself"),
            Self::ProfilePrivate => f.write_str("it is in a part of a Windows profile that holds settings and sign-ins"),
            Self::OtherProfile => f.write_str("it is in another person's Windows profile"),
            Self::SecretName => f.write_str("its name or its folder's is one that holds sign-ins, keys or settings"),
            Self::Kept(why) => f.write_str(why),
            Self::NoFolder => f.write_str("Windows does not have that folder for this user"),
            Self::NotAFile => f.write_str("it is not a file"),
            Self::HardLinks => f.write_str("the file has more than one hard link, so it can have another name in a protected place"),
            Self::TooLarge(size) => write!(f, "it has {size} bytes, more than {} MiB", MAX_FILE >> 20),
            Self::PrivateKey => f.write_str("it holds a private key"),
            Self::Differs(what) => write!(f, "{what} is not that of the file the person was asked about"),
            Self::Unverified => f.write_str("Tonarius could not verify its Windows path"),
            Self::Windows(error) => write!(f, "Windows did not allow it: {error}"),
        }
    }
}

/// A refusal: what the guest may hear, and why it really was.
#[derive(Debug)]
pub(crate) struct Refused {
    pub answer: Answer,
    pub reason: Reason,
}

impl Refused {
    pub(super) fn new(answer: Answer, reason: Reason) -> Self {
        Self { answer, reason }
    }

    pub(super) fn unavailable(reason: Reason) -> Self {
        Self::new(Answer::Unavailable, reason)
    }
}

/// One file the person can be asked about, and what tells it from any other
/// at the copy. No file is open meanwhile. This PC's core makes it, its window shows
/// it and copies by it.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Offer {
    /// The real path, for the dialog.
    pub path: PathBuf,
    /// The path as named, where a link led on from it.
    pub named: Option<PathBuf>,
    pub size: u64,
    /// The last change of its content, as a Windows file time.
    pub written: u64,
    /// Whether its content is on this PC. If not, the copy fetches it first,
    /// and looks for a private key only then.
    pub here: bool,
    pub(super) identity: String,
    pub(super) changed: Option<i64>,
}

/// The core's word on a file a chat named, for the window: never the reason.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Judged {
    Offer(Offer),
    Refused(Answer),
}

/// Which file of this PC `name` is, if the person may be asked about it. The core of
/// This PC says so, as it is the one that knows where Tonarius's data and the CLI
/// accounts are; the log there has the reason.
pub(crate) fn judge(name: &str) -> Judged {
    judged(name, Places::current().and_then(|places| places.offer(name)))
}

fn judged(name: &str, offer: Result<Offer, Refused>) -> Judged {
    match offer {
        Ok(offer) => Judged::Offer(offer),
        Err(Refused { answer, reason }) => {
            static FREE: Mutex<Free> = Mutex::new(Free { last: None, unsaid: 0 });
            let unsaid = match answer {
                Answer::Name | Answer::Protected => FREE.lock().unwrap_or_else(|e| e.into_inner()).says(Instant::now()),
                _ => Some(0),
            };
            if let Some(unsaid) = unsaid {
                crate::log::info("environments", &line(name, &reason, unsaid));
            }
            Judged::Refused(answer)
        }
    }
}

fn line(name: &str, reason: &Reason, unsaid: u32) -> String {
    let more = if unsaid > 0 { format!(" ({unsaid} more since the last such line)") } else { String::new() };
    format!("a chat may not ask for \"{}\" of this PC: {reason}{more}", clipped(name))
}

/// The refusals that go by the chat's words alone. They cost an environment nothing, so it
/// can bring about as many as it is let ask: one line in `ONE_IN` has them all, or the log
/// would soon hold nothing else.
struct Free {
    last: Option<Instant>,
    unsaid: u32,
}

const ONE_IN: Duration = Duration::from_secs(60);

impl Free {
    /// How many went unsaid before this one; None if this one does too.
    fn says(&mut self, now: Instant) -> Option<u32> {
        if self.last.is_some_and(|last| now.saturating_duration_since(last) < ONE_IN) {
            self.unsaid = self.unsaid.saturating_add(1);
            return None;
        }
        self.last = Some(now);
        Some(std::mem::take(&mut self.unsaid))
    }
}

/// The file's own word on itself, by the handle.
pub(super) struct Facts {
    pub identity: String,
    pub size: u64,
    pub written: u64,
    /// NTFS's own time of the last change of any kind, which a program does not
    /// set back along with the other. It moves in ticks of some 16 ms, so a
    /// second change in the tick of the first does not show. None for a file a cloud provider
    /// keeps: fetching it and noting that it is in step both move it.
    pub changed: Option<i64>,
    pub here: bool,
}

/// Holds a plain file with one name and at most `MAX_FILE`, or why not.
pub(super) fn facts(file: &File) -> Result<Facts, Reason> {
    let meta = file.metadata().map_err(Reason::Windows)?;
    if !meta.is_file() {
        return Err(Reason::NotAFile);
    }
    if !Dir::single_link(file).map_err(Reason::Windows)? {
        return Err(Reason::HardLinks);
    }
    if meta.file_size() > MAX_FILE {
        return Err(Reason::TooLarge(meta.file_size()));
    }
    let away = FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;
    let cloud = Dir::in_cloud(file).map_err(Reason::Windows)?;
    Ok(Facts {
        identity: Dir::file_id(file).map_err(Reason::Windows)?,
        size: meta.file_size(),
        written: meta.last_write_time(),
        changed: if cloud { None } else { Some(change_time(file).map_err(Reason::Windows)?) },
        here: meta.file_attributes() & away == 0,
    })
}

fn change_time(file: &File) -> io::Result<i64> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{FileBasicInfo, GetFileInformationByHandleEx, FILE_BASIC_INFO};
    let mut basic = FILE_BASIC_INFO::default();
    let size = size_of::<FILE_BASIC_INFO>() as u32;
    // SAFETY: the File's handle, open through the call; the buffer is of the size passed.
    unsafe { GetFileInformationByHandleEx(HANDLE(file.as_raw_handle()), FileBasicInfo, (&raw mut basic).cast(), size) }?;
    Ok(basic.ChangeTime)
}

/// Whether the beginning of a file has the header of a private key in PEM or
/// one of its relatives (OpenSSH, PGP, SSH2), in a JSON string or as UTF-16 too.
pub(super) fn private_key(start: &[u8]) -> bool {
    const BEGIN: &[u8] = b"-- BEGIN ";
    // The dashes of the forms differ by a space.
    let text: Vec<u8> = start.iter().copied().filter(|b| *b != 0).collect();
    let text = String::from_utf8_lossy(&text).replace("--BEGIN ", "-- BEGIN ");
    let mut rest = text.as_bytes();
    while let Some(at) = rest.windows(BEGIN.len()).position(|w| w == BEGIN) {
        rest = &rest[at + BEGIN.len()..];
        let line = rest[..rest.len().min(64)].split(|b| *b == b'-' || b.is_ascii_control()).next().unwrap_or_default();
        if line.windows(11).any(|w| w == b"PRIVATE KEY") {
            return true;
        }
    }
    false
}

/// Up to `LOOKED_THROUGH` bytes from where the file is.
pub(super) fn beginning(file: &mut File) -> io::Result<Vec<u8>> {
    let mut start = Vec::with_capacity(LOOKED_THROUGH);
    file.take(LOOKED_THROUGH as u64).read_to_end(&mut start)?;
    Ok(start)
}

/// The folders of this PC the rules go by, as they are at the moment of one
/// question.
pub(crate) struct Places {
    /// The person's own profile, as named and as it really is.
    home: Vec<PathBuf>,
    /// The folder the profiles of this PC are in, both ways.
    profiles: Vec<PathBuf>,
    /// Folders with profiles in them, by name: those of another Windows too.
    like_profiles: Vec<PathBuf>,
    /// Where the private parts of the person's profile really are (`moved`).
    moved: Vec<PathBuf>,
    /// Windows' own folders, both ways, beside those `SYSTEM` names.
    system: Vec<PathBuf>,
    kept: Policy,
    downloads: Option<PathBuf>,
    desktop: Option<PathBuf>,
    documents: Option<PathBuf>,
}

/// At the top of any drive, which can hold another Windows. Beside these are
/// what starts with a `$` there (recycle bins, setup's folders) and with
/// `OLD_WINDOWS`.
const SYSTEM: [&str; 4] = ["Windows", "ProgramData", "Recycler", "System Volume Information"];
/// Setup numbers the ones after the first (`Windows.old.000`).
const OLD_WINDOWS: &str = "windows.old";
/// The most entries of a profile looked through for `moved`.
const MAX_IN_PROFILE: usize = 10_000;
/// Anywhere, as a folder or a file: the CLIs', the tools' and git's own.
const SECRET_NAMES: [&str; 15] = [
    ".credentials.json",
    ".git",
    ".ssh",
    ".aws",
    ".azure",
    ".kube",
    ".docker",
    ".claude",
    ".codex",
    ".gnupg",
    ".npmrc",
    ".pypirc",
    ".netrc",
    "_netrc",
    ".git-credentials",
];
const SECRET_EXTENSIONS: [&str; 6] = ["pfx", "p12", "ppk", "kdbx", "jks", "keystore"];
/// With any extension but the public half's.
const KEY_NAMES: [&str; 7] = ["id_rsa", "id_dsa", "id_ecdsa", "id_ecdsa_sk", "id_ed25519", "id_ed25519_sk", "id_xmss"];

/// Whether `parts`, a path from a secret name on, lead into a worktree of Claude
/// Code's, `<project>\.claude\worktrees\<name>`: a checkout of the project, whose
/// files are as secret as the project's own. The rest of the path is judged by itself.
fn in_worktree(parts: &[String]) -> bool {
    matches!(parts, [claude, worktrees, _, _, ..] if is(claude, ".claude") && is(worktrees, "worktrees"))
}

fn is(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn starts(name: &str, start: &str) -> bool {
    name.get(..start.len()).is_some_and(|there| is(there, start))
}

/// The names of a path below its drive.
fn parts(path: &Path) -> Vec<String> {
    let name = |part: Component| match part {
        Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
        _ => None,
    };
    path.components().filter_map(name).collect()
}

fn below_any(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| below(path, root))
}

/// What follows `root` in a path below it.
fn after(path: &Path, root: &Path) -> Option<Vec<String>> {
    below(path, root).then(|| parts(path).split_off(parts(root).len()))
}

/// Settings, sign-ins and the registry at the top of a profile. By shape, not
/// by a list of tools: so the next tool's folder is among them.
fn private_in_profile(top: &str) -> bool {
    top.starts_with('.') || is(top, "AppData") || starts(top, "NTUSER")
}

fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    // `.env`, `.env.local`, `.envrc` and `prod.env`.
    let environment = name.starts_with(".env") || name.ends_with(".env");
    let key = extension != "pub" && name.split('.').next().is_some_and(|stem| KEY_NAMES.contains(&stem));
    SECRET_NAMES.contains(&name.as_str()) || environment || key || SECRET_EXTENSIONS.contains(&extension)
}

/// Where `AppData`, its three folders and what has a dot at the top of the
/// profile `home` lead, where a person moved one behind a link: the path of what
/// is there does not show whose it is. Links deeper inside are not looked for.
fn moved(home: &Path, most: usize) -> Result<Vec<PathBuf>, Refused> {
    let unverified = || Refused::unavailable(Reason::Unverified);
    let mut private: Vec<_> = ["AppData", r"AppData\Local", r"AppData\LocalLow", r"AppData\Roaming"].map(|name| home.join(name)).into();
    for (n, entry) in std::fs::read_dir(verbatim(home)).map_err(|_| unverified())?.enumerate() {
        let entry = entry.map_err(|_| unverified())?;
        if n == most {
            return Err(unverified());
        }
        let link = entry.file_type().map_err(|_| unverified())?.is_symlink();
        if link && entry.file_name().to_string_lossy().starts_with('.') {
            private.push(home.join(entry.file_name()));
        }
    }
    let (mut real, mut unserved) = (Vec::new(), Vec::new());
    for path in private {
        // No file comes from a share, nor from a removable drive or one that is
        // not there, so nothing on them has to be known.
        if below_any(&path, &unserved) {
            continue;
        }
        match protection_path(&path) {
            Ok(path) => real.push(path),
            Err(_) if std::fs::read_link(verbatim(&path)).is_ok_and(|to| on_share(&to) || absent_or_removable(&to)) => unserved.push(path),
            Err(_) => return Err(unverified()),
        }
    }
    Ok(real)
}

fn on_share(path: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false };
    matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
}

impl Places {
    pub(crate) fn current() -> Result<Self, Refused> {
        use crate::paths::known_folder;
        let unverified = || Refused::unavailable(Reason::Unverified);
        // A folder the shell cannot name is one no rule could go by.
        let both = |path: PathBuf| protection_path(&path).map(|real| vec![path, real]).map_err(|_| unverified());
        let known = |id| known_folder(id).ok_or_else(unverified).and_then(both);
        let profiles = known(&FOLDERID_UserProfiles)?;
        let mut like_profiles: Vec<_> = ('A'..='Z').map(|drive| PathBuf::from(format!(r"{drive}:\Users"))).collect();
        like_profiles.extend(profiles.iter().cloned());
        let home = both(dirs::home_dir().ok_or_else(unverified)?)?;
        Ok(Self {
            moved: moved(&home[1], MAX_IN_PROFILE)?,
            home,
            profiles,
            like_profiles,
            system: [known(&FOLDERID_Windows)?, known(&FOLDERID_ProgramData)?].concat(),
            kept: Policy::current().map_err(|_| unverified())?,
            downloads: known_folder(&FOLDERID_Downloads),
            desktop: known_folder(&FOLDERID_Desktop),
            documents: known_folder(&FOLDERID_Documents),
        })
    }

    /// The file a chat named, if the person may be asked about it.
    pub(crate) fn offer(&self, name: &str) -> Result<Offer, Refused> {
        let written = self.written(name)?;
        if let Some(reason) = self.by_shape(&written) {
            return Err(Refused::new(Answer::Protected, reason));
        }
        self.at(&written).map_err(Refused::unavailable)
    }

    /// The Windows path a name stands for.
    fn written(&self, name: &str) -> Result<PathBuf, Refused> {
        let not_a_name = || Refused::new(Answer::Name, Reason::NotAName);
        if name.as_bytes().get(1) == Some(&b':') {
            return windows_source(name).map(PathBuf::from).ok_or_else(not_a_name);
        }
        let (folder, rest) = name.split_once(['/', '\\']).ok_or_else(not_a_name)?;
        let folder = match folder.to_ascii_lowercase().as_str() {
            "downloads" => &self.downloads,
            "desktop" => &self.desktop,
            "documents" => &self.documents,
            _ => return Err(not_a_name()),
        };
        // Held to the rules for a path before it is put to one.
        let rest = windows_source(&format!(r"X:\{rest}")).ok_or_else(not_a_name)?;
        let folder = folder.as_ref().ok_or_else(|| Refused::unavailable(Reason::NoFolder))?;
        Ok(folder.join(&rest[3..]))
    }

    fn at(&self, written: &Path) -> Result<Offer, Reason> {
        // Tonarius's own and another person's: not even opened.
        self.refused(written)?;
        let opened = open_with(written, Walk::File).map_err(Reason::Windows)?;
        let path = final_path_with(&opened.file, Walk::File).map_err(|_| Reason::Unverified)?;
        self.refused(&path)?;
        let facts = facts(&opened.file)?;
        // Not fetched before the yes. The copy looks through every file again.
        if facts.here {
            let mut file = content(&path, &opened, false).map_err(Reason::Windows)?;
            if Dir::file_id(&file).map_err(Reason::Windows)? != facts.identity {
                return Err(Reason::Unverified);
            }
            if private_key(&beginning(&mut file).map_err(Reason::Windows)?) {
                return Err(Reason::PrivateKey);
            }
        }
        let named = !(below(written, &path) && below(&path, written));
        let Facts { identity, size, written: last, changed, here } = facts;
        Ok(Offer { named: named.then(|| written.to_owned()), path, size, written: last, here, identity, changed })
    }

    /// All that is refused of a path, whoever's word it is.
    fn refused(&self, path: &Path) -> Result<(), Reason> {
        self.by_shape(path).or_else(|| self.by_this_pc(path)).map_or(Ok(()), Err)
    }

    /// What the names in the path alone refuse. Only this may be told as
    /// "protected": it is the same for every user name and for a path with
    /// nothing at it, so it confirms no guess.
    fn by_shape(&self, path: &Path) -> Option<Reason> {
        let parts = parts(path);
        let top = parts.first()?;
        if top.starts_with('$') || starts(top, OLD_WINDOWS) || SYSTEM.iter().any(|name| is(top, name)) || below_any(path, &self.system) {
            return Some(Reason::System);
        }
        let mut in_profile = self.like_profiles.iter().filter_map(|root| after(path, root)?.into_iter().nth(1));
        if in_profile.any(|top| private_in_profile(&top)) {
            return Some(Reason::ProfilePrivate);
        }
        let secret = |n: usize| secret_name(&parts[n]) && !in_worktree(&parts[n..]);
        (0..parts.len()).any(secret).then_some(Reason::SecretName)
    }

    /// What depends on whose this PC is and on where Tonarius keeps things.
    fn by_this_pc(&self, path: &Path) -> Option<Reason> {
        if let Some(why) = self.kept.kept_from_reading(path) {
            return Some(Reason::Kept(why));
        }
        // A profile can lie outside the folder of the profiles, and a part of it
        // outside the profile.
        if below_any(path, &self.moved)
            || self.home.iter().any(|home| after(path, home).is_some_and(|rest| rest.first().is_some_and(|top| private_in_profile(top))))
        {
            return Some(Reason::ProfilePrivate);
        }
        let public = |root: &PathBuf| below(path, &root.join("Public"));
        let other = below_any(path, &self.profiles) && !below_any(path, &self.home) && !self.profiles.iter().any(public);
        other.then_some(Reason::OtherProfile)
    }
}

/// The content of the file at `path`, reached through the folders `opened`
/// holds. Another file can have taken its name: the caller compares.
pub(super) fn content(path: &Path, opened: &OpenPath, alone: bool) -> io::Result<File> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    let name = path.file_name().and_then(|name| name.to_str()).ok_or_else(invalid)?;
    Dir::host_file(opened.parents.last().ok_or_else(invalid)?, name, alone)
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::super::host_read::ProtectedFolder;
    use super::*;
    use crate::checkout::link_dir;
    use std::fs;

    /// A PC in a folder: a profile, another person's, Windows and Tonarius's data.
    pub(crate) struct Pc {
        pub dir: tempfile::TempDir,
        pub places: Places,
    }

    impl Pc {
        pub(crate) fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let base = protection_path(dir.path()).unwrap();
            for folder in [
                r"Users\sam\Downloads",
                r"Users\sam\Desktop",
                r"Users\sam\AppData\Roaming",
                r"Users\kim\Desktop",
                r"Users\Public",
                "System",
                r"Tonarius\core",
            ] {
                fs::create_dir_all(base.join(folder)).unwrap();
            }
            let home = base.join(r"Users\sam");
            let places = Places {
                home: vec![home.clone()],
                profiles: vec![base.join("Users")],
                like_profiles: vec![base.join("Users")],
                moved: Vec::new(),
                system: vec![base.join("System")],
                kept: Policy::new(vec![(base.join("Tonarius"), ProtectedFolder::TonariusData), (home.clone(), ProtectedFolder::Profile)]),
                downloads: Some(home.join("Downloads")),
                desktop: Some(home.join("Desktop")),
                documents: None,
            };
            Self { dir, places }
        }

        /// A path in it, as Windows itself spells it.
        pub(crate) fn path(&self, path: &str) -> PathBuf {
            self.places.profiles[0].parent().unwrap().join(path)
        }

        pub(crate) fn file(&self, path: &str, content: &[u8]) -> PathBuf {
            let path = self.path(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            path
        }

        pub(crate) fn offer(&self, path: &Path) -> Result<Offer, Refused> {
            self.places.offer(path.to_str().unwrap())
        }

        fn refused(&self, path: &Path) -> (Answer, Reason) {
            let refused = self.offer(path).expect_err(path.to_str().unwrap());
            (refused.answer, refused.reason)
        }
    }

    #[test]
    fn host_file_an_ordinary_file_is_offered_by_its_path_and_by_its_folders_name() {
        let pc = Pc::new();
        let file = pc.file(r"Users\sam\Downloads\in\plan.txt", b"the plan");
        for name in [file.to_str().unwrap(), &file.to_str().unwrap().replace('\\', "/"), "Downloads/in/plan.txt", r"downloads\in\plan.txt"]
        {
            let offer = pc.places.offer(name).unwrap();
            assert_eq!((&offer.path, offer.size, offer.here, offer.named), (&file, 8, true, None), "{name}");
        }
        for path in [r"Users\Public\note.txt", r"Work\note.txt", r"Users\sam\note.txt", r"Users\sam\Work\AppData\note.txt"] {
            assert!(pc.offer(&pc.file(path, b"x")).is_ok(), "{path}");
        }
    }

    #[test]
    fn host_file_what_is_no_full_path_is_told_so_and_never_opened() {
        let pc = Pc::new();
        for name in [
            "",
            "notes.txt",
            "Downloads",
            "Downloads/",
            "Downloads/../x.txt",
            "Downloads/a:b",
            "Downloads//a",
            "Downloads/C:/x",
            "Pictures/a.png",
            "../x",
            "/etc/passwd",
            r"\\server\share\x.txt",
            "//server/share/x.txt",
            r"\\?\C:\x.txt",
            r"\\.\C:\x.txt",
            r"\\.\pipe\x",
            "C:x.txt",
            r"C:\",
            r"C:\work\..\x.txt",
            r"C:\work\x.txt:stream",
            r"C:\work\x.txt::$DATA",
            r"C:\work\x.txt.",
            r"C:\work\x.txt ",
            "C:\\work\\a\u{202e}b",
            "/mnt/host/c/work/x.txt",
            r"C:\work\*.txt",
        ] {
            let refused = pc.places.offer(name).unwrap_err();
            assert_eq!(refused.answer, Answer::Name, "{name:?}");
        }
        // Known, but not to this Windows.
        assert_eq!(pc.places.offer("Documents/a.txt").unwrap_err().answer, Answer::Unavailable);
    }

    #[test]
    fn host_file_places_and_names_that_hold_secrets_are_protected_with_nothing_there_too() {
        let pc = Pc::new();
        let there = [r"Users\sam\AppData\Roaming\tool\token.txt", r"Users\sam\.tool\config", r"Work\.env"].map(|path| pc.file(path, b"x"));
        let gone = [
            r"Users\sam\appdata\local\x",
            r"Users\nobody\AppData\x",
            r"Users\nobody\.ssh\config",
            r"Users\sam\.gitconfig",
            r"Users\sam\NTUSER.DAT",
            r"Users\sam\ntuser.dat.LOG1",
            r"System\notepad.exe",
            r"Work\site\.git\config",
            r"Work\.ssh\known_hosts",
            r"Work\.aws\credentials",
            r"Work\.Claude\settings.json",
            r"Work\.codex\config.toml",
            r"Work\.codex\worktrees\ab12\site\a.txt",
            r"Work\.claude\worktrees",
            r"Work\.claude\worktrees\a.txt",
            r"Work\.claude\worktrees\fix\.git",
            r"Work\.claude\worktrees\fix\.env",
            r"Work\.claude\worktrees\fix\.claude\settings.local.json",
            r"Work\.git\.claude\worktrees\fix\a.txt",
            r"Users\sam\.claude\worktrees\fix\a.txt",
            r"Users\nobody\.claude\worktrees\fix\a.txt",
            r"Work\.env.local",
            r"Work\.ENV.production",
            r"Work\.env.example",
            r"Work\.envrc",
            r"Work\.Envrc.local",
            r"Work\prod.env",
            r"Work\PROD.ENV",
            r"Work\.env\notes.txt",
            r"Work\.npmrc",
            r"Work\.credentials.json",
            r"Work\.pypirc",
            r"Work\.netrc",
            r"Work\_netrc",
            r"Work\.git-credentials",
            r"Work\id_rsa",
            r"Work\id_ed25519.bak",
            r"Work\cert.pfx",
            r"Work\cert.P12",
            r"Work\key.ppk",
            r"Work\safe.kdbx",
            r"Work\app.jks",
            r"Work\app.keystore",
        ]
        .map(|path| pc.path(path));
        for path in there.iter().chain(&gone) {
            assert_eq!(pc.refused(path).0, Answer::Protected, "{}", path.display());
        }
        for path in [
            r"C:\Windows\win.ini",
            r"Q:\WINDOWS\x",
            r"Q:\Windows.old\Users\sam\x",
            r"Q:\Windows.old.000\Users\sam\x",
            r"Q:\WINDOWS.OLD(1)\x",
            r"C:\ProgramData\x",
            r"Q:\$Recycle.Bin\S-1\x",
            r"Q:\System Volume Information\x",
        ] {
            assert_eq!(pc.refused(Path::new(path)).0, Answer::Protected, "{path}");
        }
        for path in [
            r"Work\id_rsa.pub",
            r"Work\.gitignore",
            r"Work\env",
            r"Work\env.txt",
            r"Work\prod.env.txt",
            r"Work\dotenv",
            // A worktree of Claude Code's is one more checkout of the project.
            r"Work\.claude\worktrees\fix\a.txt",
            r"Users\sam\site\.Claude\Worktrees\fix\docs\a.txt",
        ] {
            assert!(pc.offer(&pc.file(path, b"x")).is_ok(), "{path}");
        }
    }

    /// One answer for them all, or a chat could tell a user name, Tonarius's
    /// folder or a file from a guess.
    #[test]
    fn host_file_every_other_refusal_reads_the_same() {
        let pc = Pc::new();
        let long = pc.path(r"Work\long.bin");
        fs::create_dir_all(pc.path("Work")).unwrap();
        File::create(&long).unwrap().set_len(MAX_FILE + 1).unwrap();
        let twice = pc.file(r"Work\one.txt", b"x");
        fs::hard_link(&twice, pc.path(r"Work\two.txt")).unwrap();
        let locked = pc.file(r"Work\locked.txt", b"x");
        use std::os::windows::fs::OpenOptionsExt;
        let _held = fs::OpenOptions::new().read(true).share_mode(0).open(&locked).unwrap();
        for (path, expected) in [
            (pc.path(r"Work\missing.txt"), "Windows"),
            (pc.path(r"Nowhere\missing.txt"), "Windows"),
            (pc.file(r"Users\kim\Desktop\a.txt", b"x"), "OtherProfile"),
            (pc.path(r"Users\nobody\Desktop\a.txt"), "OtherProfile"),
            (pc.file(r"Tonarius\core\core.json", b"x"), "Kept"),
            (pc.path(r"Tonarius\missing"), "Kept"),
            (pc.file(r"test-build\accounts\a\x.json", b"x"), "Kept"),
            (pc.path("Work"), "NotAFile"),
            (long, "TooLarge"),
            (twice, "HardLinks"),
            (locked, "Windows"),
            (pc.file(r"Work\server.pem", b"-----BEGIN RSA PRIVATE KEY-----\nMII"), "PrivateKey"),
        ] {
            let (answer, reason) = pc.refused(&path);
            assert_eq!(answer, Answer::Unavailable, "{}", path.display());
            assert!(format!("{reason:?}").starts_with(expected), "{}: {reason:?}", path.display());
        }
        assert!(pc
            .offer(&{
                let whole = pc.path(r"Work\whole.bin");
                File::create(&whole).unwrap().set_len(MAX_FILE).unwrap();
                whole
            })
            .is_ok());
    }

    #[test]
    fn host_file_a_link_is_judged_by_both_ends_and_shown_with_them() {
        let pc = Pc::new();
        let target = pc.file(r"Work\plan.txt", b"x");
        pc.file(r"Users\sam\AppData\Roaming\token.txt", b"x");
        pc.file(r"Users\kim\Desktop\a.txt", b"x");
        let link = |name: &str, to: &str| {
            let link = pc.path(name);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            link_dir(&link, &pc.path(to));
            link
        };
        let open = link(r"Links\work", "Work");
        let offer = pc.offer(&open.join("plan.txt")).unwrap();
        assert_eq!((&offer.path, offer.named), (&target, Some(open.join("plan.txt"))));
        // The real place is protected: not said, since the name did not show it.
        for (name, to, file) in [
            (r"Links\roaming", r"Users\sam\AppData\Roaming", "token.txt"),
            (r"Links\kim", r"Users\kim", r"Desktop\a.txt"),
            (r"Links\tonarius", "Tonarius", "x"),
        ] {
            pc.file(r"Tonarius\x", b"x");
            assert_eq!(pc.refused(&link(name, to).join(file)).0, Answer::Unavailable, "{name}");
        }
        // And one written as protected stays so, wherever it leads.
        assert_eq!(pc.refused(&link(r"Site\.git", "Work").join("plan.txt")).0, Answer::Protected);
        for name in [r"Links\work", r"Links\roaming", r"Links\kim", r"Links\tonarius", r"Site\.git"] {
            fs::remove_dir(pc.path(name)).unwrap();
        }
    }

    #[test]
    fn host_file_a_profile_outside_the_folder_of_profiles_is_not_confirmed() {
        let mut pc = Pc::new();
        pc.places.home = vec![pc.path("sam")];
        for (path, there) in [(r"sam\.tool\x", true), (r"sam\AppData\x", false)] {
            let path = if there { pc.file(path, b"x") } else { pc.path(path) };
            assert_eq!(pc.refused(&path).0, Answer::Unavailable);
        }
        assert!(pc.offer(&pc.file(r"sam\note.txt", b"x")).is_ok());
    }

    #[test]
    fn host_file_a_private_part_of_the_profile_moved_behind_a_junction_is_kept_back_there_too() {
        let mut pc = Pc::new();
        for (name, to) in [
            (r"Users\sam\AppData\Local", r"Other\local"),
            (r"Users\sam\.docker", r"Other\docker"),
            (r"Users\sam\.gone", r"Other\gone"),
            (r"Users\sam\Pictures", r"Other\pictures"),
        ] {
            fs::create_dir_all(pc.path(to)).unwrap();
            link_dir(&pc.path(name), &pc.path(to));
        }
        fs::remove_dir(pc.path(r"Other\gone")).unwrap();
        let home = pc.path(r"Users\sam");
        let config = pc.file(r"Other\docker\config.json", b"x");
        assert!(pc.offer(&config).is_ok(), "nothing about the path itself shows it");
        pc.places.moved = moved(&home, MAX_IN_PROFILE).unwrap();
        for path in [config, pc.file(r"Other\local\tool\token.txt", b"x"), pc.path(r"Other\local\none")] {
            assert_eq!(pc.refused(&path).0, Answer::Unavailable, "{}", path.display());
        }
        assert_eq!(pc.refused(&home.join(r".docker\config.json")).0, Answer::Protected);
        for path in [r"Other\pictures\a.png", r"Other\dockers.txt", r"Users\sam\note.txt"] {
            assert!(pc.offer(&pc.file(path, b"x")).is_ok(), "{path}");
        }
        // One that led nowhere is looked for anew at the next question.
        let gone = pc.file(r"Other\gone\x.txt", b"x");
        assert!(pc.offer(&gone).is_ok());
        pc.places.moved = moved(&home, MAX_IN_PROFILE).unwrap();
        assert_eq!(pc.refused(&gone).0, Answer::Unavailable);
        // More than is looked through is no profile Tonarius can vouch for.
        assert!(moved(&home, 2).is_err());
        assert!(on_share(Path::new(r"\\server\share\x")) && on_share(Path::new(r"\\?\UNC\server\share\x")));
        assert!(!on_share(Path::new(r"\\?\D:\x")) && !on_share(Path::new(r"D:\x")) && !on_share(Path::new("x")));
        for name in [r"AppData\Local", ".docker", ".gone", "Pictures"] {
            fs::remove_dir(home.join(name)).unwrap();
        }
    }

    #[test]
    fn host_file_a_private_folder_on_a_drive_that_is_gone_stops_no_question() {
        let mut pc = Pc::new();
        let home = pc.path(r"Users\sam");
        let note = pc.file(r"Users\sam\note.txt", b"x");
        let tool = home.join(".tool");
        let lead = |to: &Path| {
            fs::create_dir(&tool).unwrap();
            super::super::reader::tests::turn(&tool, to).unwrap();
        };
        // A volume by its own name can be one a letter stands for too.
        lead(Path::new(r"Volume{00000000-0000-0000-0000-000000000001}\tool"));
        assert!(moved(&home, MAX_IN_PROFILE).is_err());
        fs::remove_dir(&tool).unwrap();

        let free = ('A'..='Z').map(|letter| PathBuf::from(format!(r"{letter}:\tool"))).find(|path| absent_or_removable(path));
        let Some(gone) = free else {
            println!("NOT CHECKED: every letter has a drive");
            return;
        };
        lead(&gone);
        pc.places.moved = moved(&home, MAX_IN_PROFILE).unwrap();
        assert!(pc.offer(&note).is_ok());
        assert_eq!(pc.refused(&tool.join("config.json")).0, Answer::Protected);
        assert_eq!(pc.refused(&gone.join("config.json")).0, Answer::Unavailable);
        fs::remove_dir(&tool).unwrap();
    }

    #[test]
    fn host_file_a_private_key_is_seen_in_each_form_and_a_public_one_let_through() {
        // Put together here: written out, one header after another reads as a
        // key to a scan of the repository for secrets.
        let header = |of: &str| format!("-----BEGIN {of}-----");
        let plain = header("PRIVATE KEY");
        for key in [
            plain.clone().into_bytes(),
            header("ENCRYPTED PRIVATE KEY").into_bytes(),
            header("OPENSSH PRIVATE KEY").into_bytes(),
            header("PGP PRIVATE KEY BLOCK").into_bytes(),
            b"---- BEGIN SSH2 ENCRYPTED PRIVATE KEY ----".to_vec(),
            format!(r#"{{"private_key":"{plain}\nMII"}}"#).into_bytes(),
            format!("{}\nMII\n-----END CERTIFICATE-----\n{}", header("CERTIFICATE"), header("RSA PRIVATE KEY")).into_bytes(),
            format!("\u{feff}{plain}\r\n").encode_utf16().flat_map(u16::to_le_bytes).collect(),
            format!("{}\n{}\n", "x".repeat(LOOKED_THROUGH - 40), header("EC PRIVATE KEY")).into_bytes(),
        ] {
            assert!(private_key(&key), "{}", String::from_utf8_lossy(&key[..key.len().min(80)]));
        }
        for other in [&b""[..], b"-----BEGIN CERTIFICATE-----\nMII", b"-----BEGIN PUBLIC KEY-----", b"BEGIN PRIVATE KEY", b"-----BEGIN "] {
            assert!(!private_key(other));
        }
    }

    #[test]
    fn host_file_no_answer_to_a_guest_names_anything_of_this_pc() {
        for answer in [Answer::Name, Answer::Protected, Answer::Unavailable, Answer::Changed, Answer::Busy, Answer::NotFetched] {
            assert!(answer.words().ends_with('.') && !answer.words().contains('\\'), "{answer:?}");
        }
    }

    /// What goes from the core to the window: the offer as it was made, or an answer
    /// and nothing of the reason.
    #[test]
    fn host_file_the_window_gets_the_offer_whole_and_of_a_refusal_the_answer_alone() {
        let pc = Pc::new();
        let file = pc.file(r"Work\a.txt", b"agreed");
        let offer = pc.offer(&file).unwrap();
        let sent = serde_json::to_string(&judged("a", Ok(offer.clone()))).unwrap();
        let Judged::Offer(got) = serde_json::from_str(&sent).unwrap() else { panic!("{sent}") };
        assert_eq!(format!("{got:?}"), format!("{offer:?}"));
        for name in [r"Work\gone.txt", r"Work\.env"] {
            let refused = pc.offer(&pc.path(name)).unwrap_err();
            let answer = refused.answer;
            let sent = serde_json::to_string(&judged(name, Err(refused))).unwrap();
            assert_eq!(sent, format!(r#"{{"Refused":"{answer:?}"}}"#));
        }
    }

    /// An environment can ask for such names one after another, as long as it runs.
    #[test]
    fn host_file_a_refusal_takes_little_of_the_log() {
        for name in ["\u{10fffd}".repeat(1024), "\n".repeat(1024), format!(r"D:\{}", "x".repeat(1021))] {
            let said = line(&name, &Reason::SecretName, 5);
            assert!(said.len() < 600 && !said.contains('\n') && said.contains("(5 more since"), "{}: {said}", said.len());
        }
        assert!(line(r"D:\Work\.env", &Reason::SecretName, 0).contains(r#""D:\Work\.env" of this PC: its name"#));
        let (start, mut free) = (Instant::now(), Free { last: None, unsaid: 0 });
        let says: Vec<_> = (0..13).filter_map(|n| free.says(start + n * Duration::from_secs(10))).collect();
        assert_eq!(says, [0, 5, 5]);
    }

    #[test]
    fn host_file_windows_tells_where_its_folders_are() {
        for id in [&FOLDERID_UserProfiles, &FOLDERID_Windows, &FOLDERID_ProgramData] {
            assert!(crate::paths::known_folder(id).is_some_and(|path| path.is_absolute()));
        }
    }
}

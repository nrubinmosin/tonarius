//! The private control link carries source spellings to the Windows host.
//! Only the host can resolve them and decide what they may expose.
use serde::{Deserialize, Serialize};

pub const DESCRIPTION_PREFIX: &str = "Windows path ";
pub const CONTROL_REVISION: u32 = 7;
pub const WORKLOAD: &str = "tonarius-workload";
pub const STAMP: &str = "tonarius-receipt";
pub const RESERVATION_GRACE_SECS: u64 = 600;

pub const OWN_LIMIT: &str = "this environment already has as many Windows folder mounts as Tonarius records for one";
pub const SHARED_LIMIT: &str = "Tonarius has no room to record another Windows folder mount";
/// Nothing was found against the request, so asking again can help.
pub const LATE: &str =
    "Tonarius did not finish its check of this request on the PC in time, so the request was refused. Run the command again";
pub const UNLINKED: &str =
    "Tonarius's link to this environment closed while it checked this request on the PC, so the request was refused. Run the command again";
pub const STOPPING: &str = "Docker proxy is stopping";
/// The refusal of a Windows path that the request spells as protected
/// (`protected_as_written`), and of any other that the check on the PC refused.
/// A guest learns nothing more from either: not whether the path exists, whose
/// profile it is or what it met. Tonarius's log on the PC has the reason.
pub const PROTECTED: &str = "Tonarius protects this Windows folder. No container can mount it, and nobody was asked. For one file use `tonarius_file_copy` if you have Tonarius's tools; else ask the person to copy it.";
pub const REFUSED: &str = "Tonarius refused this Windows path without asking: it is missing, could not be checked, or is one Tonarius protects (its data, CLI accounts).";
pub const BUSY: &str = "too many requests of this environment wait for their check on the PC";

/// Which limit on recorded binds a reservation met.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Full {
    /// What one environment may have.
    Environment,
    /// What all of them may have together.
    Shared,
}

impl Full {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Environment => OWN_LIMIT,
            Self::Shared => SHARED_LIMIT,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Bind {
    pub source: String,
    pub read_only: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub id: String,
    pub environment: String,
    pub binds: Vec<Bind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub network_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_join: Option<crate::net_join::Join>,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Check,
    Reserve,
    Verify,
    Commit,
    Release,
    NetworkCheck,
    NetworkVerify,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub path: String,
    pub read_only: bool,
    pub identity: String,
    pub parents: Vec<String>,
}

pub fn overlaps(a: &Source, b: &Source) -> bool {
    if a.read_only && b.read_only {
        return false;
    }
    let path_a = Backend::Vmm.source(&a.path).map(|p| p.to_lowercase());
    let path_b = Backend::Vmm.source(&b.path).map(|p| p.to_lowercase());
    let related = path_a.zip(path_b).is_some_and(|(a, b)| {
        let (a, b) = (std::path::Path::new(&a), std::path::Path::new(&b));
        a.starts_with(b) || b.starts_with(a)
    });
    related || a.identity == b.identity || a.parents.contains(&b.identity) || b.parents.contains(&a.identity)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Resolved {
    pub source: Source,
    pub granted: bool,
    pub remember_folder: Option<String>,
}

const DESKTOP: &str = "/run/desktop/mnt/host/";
pub(crate) const ALIASES: [&str; 3] = [DESKTOP, "/host_mnt/", "/mnt/host/"];

/// Parse absolute drive-letter forms only. The VM has other mounts that
/// cannot be mapped to a Windows file from their source spelling.
pub fn windows_source(source: &str) -> Option<String> {
    let (drive, tail) = if let Some(tail) = ALIASES.iter().find_map(|prefix| source.strip_prefix(prefix)) {
        let (drive, tail) = tail.split_once('/')?;
        (drive.as_bytes(), tail)
    } else {
        let (drive, tail) = source.split_once(':')?;
        (drive.as_bytes(), tail.strip_prefix(['/', '\\'])?)
    };
    let [drive] = drive else { return None };
    let valid = |part: &str| {
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part.contains([':', '<', '>', '"', '|', '?', '*'])
            && !part.eq_ignore_ascii_case("docker.sock")
            && !part.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    };
    let tail = tail.trim_end_matches(['/', '\\']);
    if !drive.is_ascii_alphabetic() || !tail.split(['/', '\\']).all(valid) {
        return None;
    }
    Some(format!("{}:\\{}", char::from(drive.to_ascii_uppercase()), tail.replace('/', "\\")))
}

/// Whether the text of a source names a whole drive, or `C:\Users` or anything
/// in it, where Windows keeps the profiles. Not so `C:\Users\Public`, which can
/// be mounted and has that name on every PC. Nothing is looked up, on the PC
/// least of all: an answer that knew the real profile or its folder would
/// confirm a guessed user name. Takes more spellings than `windows_source`, as
/// it only chooses the words of a refusal.
pub fn protected_as_written(source: &str) -> bool {
    let (drive, tail) = if let Some(tail) = ALIASES.iter().find_map(|prefix| source.strip_prefix(prefix)) {
        let (drive, tail) = tail.split_once('/').unwrap_or((tail, ""));
        (drive.to_owned(), tail.to_owned())
    } else {
        let source = source.replace('/', "\\");
        let plain = [r"\\?\", r"\\.\"].iter().find_map(|prefix| source.strip_prefix(prefix)).unwrap_or(&source);
        match plain.split_once(':') {
            Some((drive, tail)) if tail.is_empty() || tail.starts_with('\\') => (drive.to_owned(), tail.to_owned()),
            _ => return false,
        }
    };
    let [letter] = drive.as_bytes() else { return false };
    if !letter.is_ascii_alphabetic() || tail.split(['/', '\\']).any(|part| part == "..") {
        return false;
    }
    // Windows drops the dots and spaces a name ends in.
    let mut names = tail.split(['/', '\\']).map(|part| part.trim_end_matches(['.', ' '])).filter(|part| !part.is_empty());
    let Some(first) = names.next() else { return true };
    letter.eq_ignore_ascii_case(&b'c')
        && first.eq_ignore_ascii_case("users")
        && names.next().is_none_or(|profile| !profile.eq_ignore_ascii_case("public"))
}

/// What a request is told whose sources the check on the PC refused, chosen
/// from their text alone.
pub fn refusal(binds: &[Bind]) -> &'static str {
    if binds.iter().any(|bind| protected_as_written(&bind.source)) { PROTECTED } else { REFUSED }
}

#[derive(Clone, Copy)]
pub enum Backend {
    Vmm,
    Wsl2,
}

impl Backend {
    pub fn from_kernel(kernel: &str) -> Option<Self> {
        let kernel = kernel.to_ascii_lowercase();
        if kernel.ends_with("-linuxkit") {
            Some(Self::Vmm)
        } else if kernel.contains("microsoft-standard-wsl2") {
            Some(Self::Wsl2)
        } else {
            None
        }
    }

    pub fn source(self, path: &str) -> Option<String> {
        let path = windows_source(path)?;
        let drive = char::from(path.as_bytes()[0].to_ascii_lowercase());
        let prefix = match self {
            Self::Vmm => "/host_mnt/",
            Self::Wsl2 => DESKTOP,
        };
        Some(format!("{prefix}{drive}/{}", path[3..].replace('\\', "/")))
    }
}

#[cfg(test)]
#[test]
fn host_bind_sources_map_to_one_drive_spelling() {
    for form in [r"E:\work\repo", "E:/work/repo", "/run/desktop/mnt/host/e/work/repo", "/host_mnt/e/work/repo", "/mnt/host/E/work/repo"] {
        assert_eq!(windows_source(form).as_deref(), Some(r"E:\work\repo"));
        assert_eq!(Backend::Vmm.source(form).as_deref(), Some("/host_mnt/e/work/repo"));
        assert_eq!(Backend::Wsl2.source(form).as_deref(), Some("/run/desktop/mnt/host/e/work/repo"));
    }
    for form in [r"E:\", r"E:repo", r"\\server\share", "/host_mnt/e", "/run/desktop/mnt/host/e/../c/file", "/outside", "E:/a:b", "E:/a."] {
        assert!(windows_source(form).is_none(), "{form}");
    }
}

#[cfg(test)]
#[test]
fn host_bind_words_tell_a_guessed_profile_from_the_real_one_in_no_spelling() {
    // The names stand for a real one, its short form and guesses.
    for name in ["person", "SAMPLE~1.PER", "demo", "Public2", "Publicity", "Public.x", "Public~1", "x Public"] {
        for form in [
            format!(r"C:\Users\{name}"),
            format!(r"C:\Users\{name}\notes.txt"),
            format!("C:/Users/{name}/notes.txt"),
            format!(r"c:/uSERS\{name}\"),
            format!(r"C:\\Users\.\{name}"),
            format!(r"C:\Users.\{name} \x"),
            format!(r"\\?\C:\Users\{name}"),
            format!(r"\\.\c:\users\{name}"),
            format!("//?/C:/Users/{name}"),
            format!("/host_mnt/c/Users/{name}"),
            format!("/mnt/host/C/users/{name}"),
            format!("/run/desktop/mnt/host/c/Users/{name}/x"),
        ] {
            assert!(protected_as_written(&form), "{form}");
            assert_eq!(refusal(&[Bind { source: form, read_only: true }]), PROTECTED);
        }
    }
    for form in [r"C:\Users", "C:/users/", r"E:\", "E:", "e:/", r"\\?\E:\", "/host_mnt/e", "/mnt/host/e/", "/run/desktop/mnt/host/E/"] {
        assert!(protected_as_written(form), "{form}");
    }
    for form in [
        r"E:\work",
        r"E:\Users\demo",
        r"C:\Users2\demo",
        r"C:\work\Users\demo",
        r"C:\Users\..\work",
        r"C:Users\demo",
        r"C:\Users\Public",
        r"c:\USERS\pUBLIC\",
        "C:/users/PUBLIC/notes.txt",
        r"C:/Users\\Public. \x",
        r"\\?\C:\Users\Public\x",
        "/host_mnt/c/Users/public",
        "/run/desktop/mnt/host/C/Users/Public/x",
        r"\\server\share",
        r"\\?\UNC\server\share",
        "/home/agent/C:/Users",
        "/mnt/host/",
        "/run/desktop/mnt/host/wsl/x",
        "",
    ] {
        assert!(!protected_as_written(form), "{form}");
        let bind = |source: &str| Bind { source: source.into(), read_only: true };
        assert_eq!(refusal(&[bind(form)]), REFUSED);
        for both in [[form, r"C:\Users\demo"], [r"C:\Users\demo", form]] {
            assert_eq!(refusal(&both.map(bind)), PROTECTED, "{form}");
        }
    }
}

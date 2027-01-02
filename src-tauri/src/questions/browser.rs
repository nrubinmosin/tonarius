//! The browser window a question page opens in: Edge or Chrome as this PC has
//! it, in app mode, so without tabs or an address bar, and in a profile of its
//! own, so without the person's cookies, extensions and sign-ins.
//!
//! **Which program.** One at the vendor's own place under the system's known
//! folders, never one that PATH or the registry names, with the vendor's valid
//! signature; the file is held against a change from that check to its start.
//! No shell is asked, and its arguments are `arguments` alone: a port and a
//! folder, nothing of a page, and no ticket, which every program of the
//! person's could read there.
//!
//! **Who connects.** The browser is started suspended and put into a job before
//! it runs, which everything it starts is born into. For a connection Windows
//! says which process has its other end, and that one has to be in the job
//! (`Running::made`). So another program does not get at the page by finding
//! its port. It is no boundary against one that gets into the browser itself,
//! by a debugger or by its window, as any program of the same user may.
//!
//! **The profile** is a folder in `PROFILES_DIR` of the data folder, this
//! user's alone, a new one for each opening. It goes once the job is empty, and
//! what an ended run left at the next start (`sweep`). Nothing is ended that is
//! not in the job, and that only where no page came up.
//!
//! Off Windows nothing here is found, and a page opens in the default browser.

use std::path::Path;

/// One of Tonarius's own names in the data folder (paths.rs).
pub(crate) const PROFILES_DIR: &str = "question-browser";

/// How a browser is to come up.
pub(super) struct Wish<'a> {
    pub port: u16,
    /// With no window: for a test, and a Tonarius run in the background.
    pub headless: bool,
    /// A test's own.
    pub extra: &'a [String],
}

/// Whether `name` is a profile's folder by its name.
pub(crate) fn is_profile(name: &str) -> bool {
    crate::uninstall::hex(name, 32)
}

/// What the browser is told, and all of it.
///
/// Flags that Chromium warns of in a bar over the page (`bad_flags_prompt.cc`)
/// are none of these.
#[cfg_attr(not(windows), allow(dead_code))]
fn arguments(profile: &Path, wish: &Wish<'_>) -> Vec<std::ffi::OsString> {
    let mut dir = std::ffi::OsString::from("--user-data-dir=");
    dir.push(profile);
    let mut all: Vec<std::ffi::OsString> = vec![format!("--app=http://127.0.0.1:{}/", wish.port).into(), dir];
    let plain = [
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-extensions",
        "--disable-sync",
        "--disable-background-networking",
        "--disable-component-update",
        // A page in another language than the browser's is not to go to a
        // translator.
        "--disable-features=Translate",
        "--window-size=1100,820",
    ];
    all.extend(plain.map(Into::into));
    if wish.headless {
        all.push("--headless=new".into());
    }
    all.extend(wish.extra.iter().map(Into::into));
    all
}

#[cfg(all(test, windows))]
pub(super) use win::{all, checked};
#[cfg(windows)]
pub(super) use win::{find, start, sweep, Found, Running};

#[cfg(windows)]
mod win {
    use super::{arguments, is_profile, Wish, PROFILES_DIR};
    use crate::held::Dir;
    use crate::procs::Job;
    use std::fs::File;
    use std::net::SocketAddr;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    /// Where each is under the known folders, and who signs it. Edge comes with
    /// Windows.
    const PROGRAMS: [(&str, &str); 2] =
        [(r"Microsoft\Edge\Application\msedge.exe", "Microsoft Corporation"), (r"Google\Chrome\Application\chrome.exe", "Google LLC")];

    /// A browser's program, its signature checked.
    pub(in super::super) struct Found {
        pub program: PathBuf,
        /// Open to readers alone: nobody writes, renames or removes it now.
        _held: File,
    }

    pub(in super::super) fn find() -> Option<Found> {
        all().next()
    }

    /// Each that is here, once.
    pub(in super::super) fn all() -> impl Iterator<Item = Found> {
        use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86};
        let folders = [&FOLDERID_ProgramFilesX86, &FOLDERID_ProgramFiles, &FOLDERID_LocalAppData];
        let folders: Vec<PathBuf> = folders.into_iter().filter_map(crate::paths::known_folder).collect();
        PROGRAMS.iter().filter_map(move |(at, signer)| folders.iter().find_map(|folder| checked(folder.join(at), signer)))
    }

    /// The program at `program`, if `signer` signed it.
    pub(in super::super) fn checked(program: PathBuf, signer: &str) -> Option<Found> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
        let held = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&program).ok()?;
        let name = program.file_name()?.to_string_lossy().into_owned();
        match crate::cli::authenticode::signer_of(&program) {
            Ok(by) if by == signer => Some(Found { program, _held: held }),
            Ok(_) => {
                crate::log::warn("questions", &format!("{name} is signed by another than its vendor, and is not used"));
                None
            }
            Err(why) => {
                crate::log::warn("questions", &format!("{name} is not used: it is {why}"));
                None
            }
        }
    }

    /// A browser that Tonarius started, with all it starts.
    pub(in super::super) struct Running {
        job: Job,
        child: std::process::Child,
        profiles: Dir,
        profile: String,
    }

    /// Starts `found` on the page at the wished port, in a new profile. It does
    /// nothing before `go`.
    pub(in super::super) fn start(data: &Path, found: &Found, wish: &Wish<'_>) -> Result<Running, String> {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        use windows::Win32::System::Threading::CREATE_SUSPENDED;

        let said = |what: &str, e: std::io::Error| format!("{what}: {e}");
        let folder = Dir::open_followed(data).map_err(|e| said("the data folder", e))?;
        let profiles = folder.own_child_dir(PROFILES_DIR).map_err(|e| said(PROFILES_DIR, e))?;
        if let Err(why) = crate::secret::private_folder(&profiles).map_err(|e| said(PROFILES_DIR, e))? {
            return Err(format!("{PROFILES_DIR} is not this user's alone ({why})"));
        }
        let profile = crate::secret::random_hex(16);
        profiles.own_child_dir(&profile).map_err(|e| said("a profile", e))?;

        let mut command = Command::new(&found.program);
        command.args(arguments(&data.join(PROFILES_DIR).join(&profile), wish));
        crate::pty::clean_env(&mut command);
        crate::pty::without_tonarius_env(&mut command, std::env::vars_os().map(|(key, _)| key));
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_SUSPENDED.0);
        let started = command.spawn().map_err(|e| said("the browser", e)).and_then(|mut child| match crate::procs::adopt(child.id()) {
            Some(job) => Ok((child, job)),
            None => {
                let _ = child.kill();
                Err("the browser could not be put into a job".into())
            }
        });
        match started {
            Ok((child, job)) => Ok(Running { job, child, profiles, profile }),
            Err(why) => {
                remove(&profiles, &profile);
                Err(why)
            }
        }
    }

    impl Running {
        pub fn go(&self) -> Result<(), String> {
            crate::procs::resume_primary(&self.child).map_err(|e| {
                self.stop();
                format!("the browser did not run: {e}")
            })
        }

        /// Whether anything of it still runs.
        pub fn lives(&self) -> bool {
            self.job.occupied()
        }

        /// Ends all of it.
        pub fn stop(&self) {
            self.job.end();
        }

        /// Whether the connection from `from` to `to` is one that a process of
        /// this browser made. No where Windows does not say.
        pub fn made(&self, from: SocketAddr, to: SocketAddr) -> bool {
            owner(from, to).is_some_and(|pid| self.job.holds(pid))
        }

        /// Waits until it has ended, and takes its profile away.
        pub fn clear_away(&self) {
            while self.lives() {
                std::thread::sleep(Duration::from_secs(1));
            }
            // A scanner may have a file of it open for a moment.
            for _ in 0..10 {
                if remove(&self.profiles, &self.profile) {
                    return;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            crate::log::warn("questions", "a question page's browser profile is in use, and goes at the next start");
        }
    }

    /// The process that has the end `from` of a connection to `to`.
    pub(super) fn owner(from: SocketAddr, to: SocketAddr) -> Option<u32> {
        use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR, WIN32_ERROR};
        use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_CONNECTIONS};
        use windows::Win32::Networking::WinSock::AF_INET;

        let (SocketAddr::V4(from), SocketAddr::V4(to)) = (from, to) else { return None };
        // As the table has them: the address and the port in the net's order.
        let end = |at: std::net::SocketAddrV4| (u32::from_ne_bytes(at.ip().octets()), u32::from(at.port().to_be()));
        let (from, to) = (end(from), end(to));
        let mut size = 64 * 1024;
        // Connections come between two calls.
        for _ in 0..4 {
            // Of u32, as the table is aligned.
            let mut table = vec![0u32; (size as usize).div_ceil(4)];
            // SAFETY: the buffer is writable for the size passed with it.
            let got = unsafe {
                GetExtendedTcpTable(
                    Some(table.as_mut_ptr().cast()),
                    &mut size,
                    false,
                    u32::from(AF_INET.0),
                    TCP_TABLE_OWNER_PID_CONNECTIONS,
                    0,
                )
            };
            match WIN32_ERROR(got) {
                ERROR_INSUFFICIENT_BUFFER => continue,
                NO_ERROR => {}
                _ => return None,
            }
            // The count, then the rows, each of six u32.
            const ROW: usize = size_of::<MIB_TCPROW_OWNER_PID>() / 4;
            let (count, rows) = table.split_first()?;
            // State, local address and port, remote address and port, process.
            let row = rows.as_chunks::<ROW>().0.iter().take(*count as usize).find(|row| {
                let port = |port: u32| port & 0xffff;
                ((row[1], port(row[2])), (row[3], port(row[4]))) == (from, to)
            })?;
            return Some(row[5]);
        }
        None
    }

    /// Takes the profile `name` away, unless a browser has it. Windows renames
    /// no folder with an open file in it, so none goes in part.
    fn remove(profiles: &Dir, name: &str) -> bool {
        let away = || {
            let Some(dir) = profiles.child_dir(name, false)? else { return Ok(()) };
            let id = dir.id()?;
            drop(dir);
            let free = crate::secret::random_hex(16);
            profiles.rename_child_dir(name, &free, &id)?;
            profiles.remove_tree(&free, Some(&id)).map(drop)
        };
        away().map_err(|_: std::io::Error| ()).is_ok()
    }

    /// Takes away the profiles that an ended run left. One whose window is still
    /// open stays until the next start.
    pub(in super::super) fn sweep(data: &Path) {
        let Ok(Some(profiles)) = Dir::open_followed(data).and_then(|data| data.child_dir(PROFILES_DIR, false)) else { return };
        for (name, kind) in profiles.entries().unwrap_or_default() {
            if kind == crate::held::EntryKind::Directory && is_profile(&name) {
                remove(&profiles, &name);
            }
        }
    }
}

#[cfg(not(windows))]
pub(super) use none::{find, start, sweep, Found, Running};

#[cfg(not(windows))]
mod none {
    use super::Wish;
    use std::convert::Infallible;
    use std::net::SocketAddr;
    use std::path::Path;

    pub(in super::super) struct Found(Infallible);

    pub(in super::super) struct Running(Infallible);

    pub(in super::super) fn find() -> Option<Found> {
        None
    }

    pub(in super::super) fn start(_: &Path, found: &Found, _: &Wish<'_>) -> Result<Running, String> {
        match found.0 {}
    }

    pub(in super::super) fn sweep(_: &Path) {}

    impl Running {
        pub fn go(&self) -> Result<(), String> {
            match self.0 {}
        }
        pub fn lives(&self) -> bool {
            match self.0 {}
        }
        pub fn stop(&self) {
            match self.0 {}
        }
        pub fn made(&self, _: SocketAddr, _: SocketAddr) -> bool {
            match self.0 {}
        }
        pub fn clear_away(&self) {
            match self.0 {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All a program of the person's can read of a start: no ticket, no word of
    /// a page.
    #[test]
    fn a_browser_is_told_a_port_and_a_folder_and_no_more() {
        let told = arguments(Path::new("profile"), &Wish { port: 4711, headless: false, extra: &[] });
        assert_eq!(told[..2], ["--app=http://127.0.0.1:4711/", "--user-data-dir=profile"]);
        assert!(told[2..].iter().all(|flag| flag.to_str().unwrap().starts_with("--") && flag != "--headless=new"));
        let hidden = arguments(Path::new("profile"), &Wish { port: 4711, headless: true, extra: &[] });
        assert!(hidden.iter().any(|flag| flag == "--headless=new"));
        assert!(is_profile(&"0f".repeat(16)) && !is_profile("Default") && !is_profile(&"0F".repeat(16)));
    }
}

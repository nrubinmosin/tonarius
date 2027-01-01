//! The endpoint off Windows: a Unix socket in the core folder, which is this
//! user's alone (0700, secret.rs `private_dir`), so another user cannot reach
//! it at all; who of this user's connected is the peer check's (peer.rs).

use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The longest path a Unix socket takes, in bytes: `sun_path` without the NUL
/// that ends it. 103 on macOS, 107 on Linux.
const PATH_MAX: usize = size_of::<libc::sockaddr_un>() - std::mem::offset_of!(libc::sockaddr_un, sun_path) - 1;

const PREFIX: &str = "core-";
const SUFFIX: &str = ".sock";

pub fn fresh_name() -> String {
    format!("{PREFIX}{}{SUFFIX}", crate::secret::random_hex(8))
}

/// A file name in the core folder and nothing else: no path, no `..`.
pub fn valid_name(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .and_then(|rest| rest.strip_suffix(SUFFIX))
        .is_some_and(|hex| hex.len() == 16 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// Socket files a core left behind when it did not end by leaving (a crash,
/// a kill). Called by a core that holds the lock, so none of them is served.
pub fn sweep_stale() {
    let Ok(entries) = std::fs::read_dir(crate::ipc::core_dir()) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if valid_name(&name) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Why no socket can be served or reached at `path`, where it is longer than
/// one takes. Moving it to a shorter place is not for here to do: the folder
/// it is in is what keeps other users out.
pub(crate) fn too_long(path: &Path) -> Option<String> {
    let len = path.as_os_str().len();
    (len > PATH_MAX).then(|| {
        format!(
            "the path of Tonarius's socket is {len} bytes long and this system takes {PATH_MAX} at most, so Tonarius's data folder has to \
             be at a shorter path: {}",
            path.display()
        )
    })
}

/// `too_long` for the endpoint of a core of this data folder, whichever name
/// it draws: they are all of one length.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn out_of_reach() -> Option<String> {
    too_long(&super::socket_path(&fresh_name()))
}

/// Sets how long a read of `s` waits (`limited`).
pub(crate) fn limit_reads(s: &UnixStream, within: Option<Duration>) -> io::Result<()> {
    limited(s, s.set_read_timeout(within))
}

/// What came of setting a time limit on `s`. macOS refuses every option of a
/// socket closed both ways with `EINVAL` (xnu, `sosetoptlock`), so of one whose
/// peer wrote and left before it was read, as a second launch does and a core
/// that was told to stop. Nothing waits on such a socket: a read gives what is left in it
/// and then the end, a write fails at once. So it needs no limit, and is read
/// like any other. Only where the socket itself says that its peer is gone:
/// any other refusal stands, or a silent peer could be waited on for good.
fn limited(s: &UnixStream, set: io::Result<()>) -> io::Result<()> {
    match set {
        Err(e) if cfg!(target_os = "macos") && e.raw_os_error() == Some(libc::EINVAL) && hung_up(s) => Ok(()),
        set => set,
    }
}

/// Whether the peer of `s` has closed its end, asked without waiting.
fn hung_up(s: &UnixStream) -> bool {
    let mut poll = libc::pollfd { fd: s.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: one pollfd, as counted, of a descriptor borrowed for the call.
    unsafe { libc::poll(&mut poll, 1, 0) == 1 && poll.revents & libc::POLLHUP != 0 }
}

pub struct Stream(UnixStream);

impl Stream {
    /// Connects to the endpoint `name`, giving up at `within`: a core whose
    /// backlog is full, its accept loop stuck, holds no window, restart or
    /// `--stop-core` past it.
    pub fn connect(name: &str, within: Duration) -> io::Result<Stream> {
        if !valid_name(name) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a core endpoint"));
        }
        connect_within(&super::socket_path(name), within).map(Stream)
    }

    pub fn try_clone(&self) -> io::Result<Stream> {
        self.0.try_clone().map(Stream)
    }

    /// Ends the connection both ways: what waits on it returns, and the other
    /// end hears the end.
    pub fn shutdown(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }

    pub fn set_read_timeout(&self, within: Option<Duration>) -> io::Result<()> {
        limit_reads(&self.0, within)
    }

    pub fn set_write_timeout(&self, within: Option<Duration>) -> io::Result<()> {
        limited(&self.0, self.0.set_write_timeout(within))
    }

    /// The process serving the endpoint this end connected to: the one that
    /// called `listen` on it.
    pub fn server_pid(&self) -> io::Result<u32> {
        peer_pid(self.raw())
    }

    /// The socket, for reading who is at the other end (peer.rs).
    pub(crate) fn raw(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

/// A stream socket, nonblocking and close-on-exec (no child inherits it).
fn nonblocking_socket() -> io::Result<OwnedFd> {
    #[cfg(target_os = "linux")]
    let kind = libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC;
    #[cfg(not(target_os = "linux"))]
    let kind = libc::SOCK_STREAM;
    // SAFETY: plain arguments; the descriptor is owned from here.
    let fd = unsafe { libc::socket(libc::AF_UNIX, kind, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a fresh descriptor of this process's.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    // macOS takes no flags in the type: set them after.
    #[cfg(not(target_os = "linux"))]
    {
        // SAFETY: fcntl on a descriptor this function owns.
        let ok = unsafe {
            libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) == 0
                && libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) | libc::O_NONBLOCK) == 0
        };
        if !ok {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(fd)
}

/// Connects to the socket at `path` by `within`. Nonblocking: a listener whose
/// backlog is full answers `EAGAIN` (Linux), and the connect is tried again
/// until the deadline; one that answers `EINPROGRESS` is waited on for as
/// long. macOS refuses at once (`ECONNREFUSED`), as where nobody listens.
/// Blocking again once connected, as the rest of the stream expects.
pub(crate) fn connect_within(path: &Path, within: Duration) -> io::Result<UnixStream> {
    use std::os::unix::ffi::OsStrExt;
    let bytes = path.as_os_str().as_bytes();
    // SAFETY: a plain C struct, all zeroes a valid value.
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    if let Some(why) = too_long(path) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
    }
    if bytes.contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "the socket's path has a NUL in it"));
    }
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (to, from) in addr.sun_path.iter_mut().zip(bytes) {
        *to = *from as libc::c_char;
    }
    let len = (std::mem::offset_of!(libc::sockaddr_un, sun_path) + bytes.len() + 1) as libc::socklen_t;
    let fd = nonblocking_socket()?;
    let deadline = std::time::Instant::now() + within;
    let timed_out = || io::Error::new(io::ErrorKind::TimedOut, format!("{} took no connection in time", path.display()));
    loop {
        // SAFETY: the address and its length match; the socket is this one's.
        let rc = unsafe { libc::connect(fd.as_raw_fd(), (&addr as *const libc::sockaddr_un).cast(), len) };
        if rc == 0 {
            break;
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::EAGAIN) => {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                if left.is_zero() {
                    return Err(timed_out());
                }
                std::thread::sleep(left.min(Duration::from_millis(10)));
            }
            Some(libc::EINPROGRESS) => {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                let mut poll = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
                // SAFETY: one pollfd, as counted.
                let ready = unsafe { libc::poll(&mut poll, 1, left.as_millis().min(i32::MAX as u128) as libc::c_int) };
                match ready {
                    0 => return Err(timed_out()),
                    r if r < 0 => return Err(io::Error::last_os_error()),
                    _ => {}
                }
                let mut err: libc::c_int = 0;
                let mut err_len = size_of::<libc::c_int>() as libc::socklen_t;
                // SAFETY: a socket of this process; `err` and its length match.
                let got = unsafe {
                    libc::getsockopt(fd.as_raw_fd(), libc::SOL_SOCKET, libc::SO_ERROR, (&mut err as *mut libc::c_int).cast(), &mut err_len)
                };
                if got != 0 {
                    return Err(io::Error::last_os_error());
                }
                if err != 0 {
                    return Err(io::Error::from_raw_os_error(err));
                }
                break;
            }
            _ => return Err(e),
        }
    }
    // SAFETY: fcntl on a descriptor this function owns.
    let blocking = unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        flags >= 0 && libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK) == 0
    };
    if !blocking {
        return Err(io::Error::last_os_error());
    }
    Ok(UnixStream::from(fd))
}

/// The pid of the process at the other end of `fd`, as the kernel recorded it
/// at connect (or listen, for a client asking after its server).
#[cfg(target_os = "linux")]
pub(crate) fn peer_pid(fd: RawFd) -> io::Result<u32> {
    let cred = peer_cred(fd)?;
    u32::try_from(cred.pid).ok().filter(|&p| p != 0).ok_or_else(|| io::Error::other("the peer's pid is not visible here"))
}

#[cfg(target_os = "linux")]
pub(crate) fn peer_cred(fd: RawFd) -> io::Result<libc::ucred> {
    let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: a socket of this process; `cred` and `len` match.
    let rc = unsafe { libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut cred as *mut libc::ucred).cast(), &mut len) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(cred)
}

/// macOS keeps the pid apart from the credentials (`LOCAL_PEERPID`).
#[cfg(not(target_os = "linux"))]
pub(crate) fn peer_pid(fd: RawFd) -> io::Result<u32> {
    let mut pid: libc::pid_t = 0;
    let mut len = size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: a socket of this process; `pid` and `len` match.
    let rc = unsafe { libc::getsockopt(fd, libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&mut pid as *mut libc::pid_t).cast(), &mut len) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    u32::try_from(pid).ok().filter(|&p| p != 0).ok_or_else(|| io::Error::other("the peer's pid is not visible here"))
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (&self.0).read(buf)
    }
}

impl Read for &Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (&self.0).read(buf)
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&self.0).write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        (&self.0).flush()
    }
}

impl Write for &Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&self.0).write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        (&self.0).flush()
    }
}

pub struct Listener {
    listener: UnixListener,
    path: PathBuf,
}

impl Listener {
    /// Serves `name` in the core folder, refusing it when anything is there
    /// already: a fresh name is never there unless someone put it there.
    pub fn bind(name: &str) -> io::Result<Listener> {
        if !valid_name(name) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a core endpoint"));
        }
        let path = super::socket_path(name);
        if let Some(why) = too_long(&path) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, why));
        }
        if std::fs::symlink_metadata(&path).is_ok() {
            return Err(io::Error::new(io::ErrorKind::AddrInUse, format!("{} is there already", path.display())));
        }
        let listener = UnixListener::bind(&path)?;
        // The folder keeps everyone else out already; the socket too.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        Ok(Listener { listener, path })
    }

    pub fn accept(&self) -> io::Result<Stream> {
        self.listener.accept().map(|(s, _)| Stream(s))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
pub(super) fn test_name() -> String {
    let _ = std::fs::create_dir_all(crate::ipc::core_dir());
    fresh_name()
}

#[cfg(test)]
pub(super) fn invalid_names() -> Vec<&'static str> {
    vec![
        "",
        "core-.sock",
        "core-0123456789ABCDEF.sock",
        "core-0123456789abcdef0.sock",
        "../core-0123456789abcdef.sock",
        "/tmp/core-0123456789abcdef.sock",
        "core-0123456789abcdef.sock/x",
        r"\\.\pipe\tonarius-core-0123456789abcdef0123456789abcdef",
    ]
}

#[cfg(test)]
fn fd_inheritable(fd: RawFd) -> bool {
    // SAFETY: a descriptor of this process; F_GETFD reads its flags only.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    flags >= 0 && flags & libc::FD_CLOEXEC == 0
}

#[cfg(test)]
pub(super) fn inheritable(s: &Stream) -> bool {
    fd_inheritable(s.raw())
}

#[cfg(test)]
pub(super) fn inheritable_listener(l: &Listener) -> bool {
    fd_inheritable(l.listener.as_raw_fd())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name someone put a file at first is not served.
    #[test]
    fn a_squatted_name_is_refused() {
        let name = test_name();
        let path = super::super::socket_path(&name);
        std::fs::write(&path, b"").unwrap();
        let err = Listener::bind(&name).err().expect("the name is taken");
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse, "{err:?}");
        std::fs::remove_file(&path).unwrap();
        let l = Listener::bind(&name).expect("free again");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        drop(l);
        assert!(std::fs::symlink_metadata(&path).is_err(), "the socket goes with the listener");
    }

    /// A path is too long by the kernel's own measure: the longest that passes
    /// is served and reached, one byte more is refused with why.
    #[test]
    fn a_path_too_long_for_a_socket_is_said_plainly() {
        let dir = std::env::temp_dir().join(format!("tonarius-long-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let of = |len: usize| dir.join("s".repeat(len - dir.as_os_str().len() - 1));
        let longest = of(PATH_MAX);
        assert_eq!(too_long(&longest), None);
        let _listener = UnixListener::bind(&longest).expect("the longest a socket takes");
        connect_within(&longest, Duration::from_secs(2)).expect("reached there");

        let longer = of(PATH_MAX + 1);
        assert!(UnixListener::bind(&longer).is_err(), "the kernel's own limit");
        let err = connect_within(&longer, Duration::from_secs(2)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        let said = err.to_string();
        assert!(said.contains(&format!("{PATH_MAX} at most")) && said.contains(&longer.display().to_string()), "{said}");
        std::fs::remove_dir_all(&dir).unwrap();
        // The tests' own core folder is short enough, or none here would run.
        assert_eq!(out_of_reach(), None);
    }

    /// A peer that says its word and leaves before it is read is heard under a
    /// time limit all the same, and then its end.
    #[test]
    fn a_peer_gone_before_it_was_read_is_still_heard() {
        let (_l, mut client, server) = super::super::tests::pair();
        client.write_all(b"last").unwrap();
        drop(client);
        let begun = std::time::Instant::now();
        let mut got = Vec::new();
        crate::admit::Deadline::new(&server, Duration::from_secs(5)).read_to_end(&mut got).unwrap();
        assert_eq!(got, b"last");
        server.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        assert!((&server).write_all(b"x").is_err(), "nobody is there to write to");
        assert!(begun.elapsed() < Duration::from_secs(2), "{:?}", begun.elapsed());
    }

    /// `EINVAL` is passed over only for a peer that is gone. From a peer still
    /// there it stands, on every system: no limit was set, so none is held to.
    #[test]
    fn a_limit_refused_while_the_peer_is_there_stands() {
        let refused = || Err(io::Error::from_raw_os_error(libc::EINVAL));
        let (here, there) = UnixStream::pair().unwrap();
        assert!(!hung_up(&here));
        assert!(limited(&here, refused()).is_err());
        (&there).write_all(b"x").unwrap();
        assert!(limited(&here, refused()).is_err(), "something to read is no end");
        // A limit of no time is the caller's mistake, whoever is there.
        drop(there);
        assert!(limit_reads(&here, Some(Duration::ZERO)).is_err());
        assert_eq!(limited(&here, refused()).is_ok(), cfg!(target_os = "macos"));
        assert!(limited(&here, Err(io::Error::from_raw_os_error(libc::EBADF))).is_err(), "another refusal");
    }

    /// What `limited` is for, as macOS has it: a limit is taken while either
    /// way is open, and refused with `EINVAL` once both are closed.
    #[cfg(target_os = "macos")]
    #[test]
    fn macos_refuses_a_limit_once_both_ways_are_closed() {
        let within = Some(Duration::from_secs(5));
        let (here, there) = UnixStream::pair().unwrap();
        here.set_read_timeout(within).expect("both ways open");
        there.shutdown(std::net::Shutdown::Write).unwrap();
        here.set_read_timeout(within).expect("one way open");
        drop(there);
        assert_eq!(here.set_read_timeout(within).unwrap_err().raw_os_error(), Some(libc::EINVAL));
        assert_eq!(here.set_write_timeout(within).unwrap_err().raw_os_error(), Some(libc::EINVAL));
        assert!(hung_up(&here));
    }

    /// A core that takes no connections, its backlog full and its accept loop
    /// stuck, does not hold a window's (or `--stop-core`'s) connect past the
    /// deadline the caller gave. Linux has it wait, macOS refuses it at once.
    #[test]
    fn a_connect_to_a_full_backlog_gives_up_at_its_deadline() {
        let name = test_name();
        let path = super::super::socket_path(&name);
        let listener = UnixListener::bind(&path).unwrap();
        // Room for as few as the system allows, which these take. Not 0, by
        // which macOS means the most it has.
        // SAFETY: listen again on a listening socket of this process only
        // changes its backlog.
        assert_eq!(unsafe { libc::listen(listener.as_raw_fd(), 1) }, 0);
        let waiting: Vec<_> = (0..64).map_while(|_| connect_within(&path, Duration::from_millis(50)).ok()).collect();
        assert!((1..64).contains(&waiting.len()), "{} fit in the backlog", waiting.len());
        let (tx, rx) = std::sync::mpsc::channel();
        let connecting = name.clone();
        std::thread::spawn(move || {
            let begun = std::time::Instant::now();
            let got = Stream::connect(&connecting, Duration::from_millis(300)).map(drop);
            let _ = tx.send((got, begun.elapsed()));
        });
        let (got, took) = rx.recv_timeout(Duration::from_secs(5)).expect("the connect came back at all");
        let full = if cfg!(target_os = "macos") { io::ErrorKind::ConnectionRefused } else { io::ErrorKind::TimedOut };
        assert_eq!(got.err().map(|e| e.kind()), Some(full));
        assert!(took < Duration::from_secs(2), "{took:?}");
        drop(listener);
        let _ = std::fs::remove_file(&path);
    }
}

//! Where a folder that Tonarius's settings or chats name really is. Two paths can
//! lead to one folder: over a link, a letter `subst` made, a short name, or a
//! share of this PC's own. One that may be this PC's and cannot be followed to
//! its end is an error, as it may end in a folder the uninstaller deletes.

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Place {
    /// On this PC, every link on the way to it followed.
    Here(PathBuf),
    /// On a drive that is not there now.
    Away,
    /// On a share of another machine: not asked, as one that is away keeps its
    /// caller waiting.
    Elsewhere,
}

/// Finds places, each server looked up once.
pub(super) struct Finder {
    servers: HashMap<String, Result<(), String>>,
    lookup: fn(&str) -> io::Result<Vec<IpAddr>>,
}

impl Finder {
    pub fn new() -> Self {
        Self { servers: HashMap::new(), lookup }
    }

    pub fn find(&mut self, path: &Path) -> Result<Place, String> {
        let at = |why: String| format!("cannot tell where {} is: {why}", path.display());
        if self.shared(path).map_err(at)? {
            return Ok(Place::Elsewhere);
        }
        if away(path) {
            return Ok(Place::Away);
        }
        let real = followed(path).map_err(|e| at(e.to_string()))?;
        // A link can lead to a share too.
        Ok(if self.shared(&real).map_err(at)? { Place::Elsewhere } else { Place::Here(real) })
    }

    /// Whether `path` is on a share of another machine. An error for one of
    /// this PC's, or that may be.
    fn shared(&mut self, path: &Path) -> Result<bool, String> {
        let Some(server) = server_of(path).map_err(|e| e.to_string())? else { return Ok(false) };
        let lookup = self.lookup;
        self.servers.entry(server.to_lowercase()).or_insert_with_key(|server| another_machine(server, lookup)).clone().map(|()| true)
    }
}

/// Ok where the server of a share is another machine than this PC, by the
/// addresses its name has: this PC goes by more names than it knows of.
fn another_machine(server: &str, lookup: fn(&str) -> io::Result<Vec<IpAddr>>) -> Result<(), String> {
    // `server@SSL@8443` is one of WebDAV's.
    let name = server.split('@').next().unwrap_or_default();
    let found = lookup(name).map_err(|e| format!("{name}: {e}"))?;
    if found.is_empty() {
        return Err(format!("{name} has no address"));
    }
    for ip in found {
        if crate::desktop::web::is_this_pc(ip)? {
            return Err(format!("{name} is this PC"));
        }
    }
    Ok(())
}

fn lookup(name: &str) -> io::Result<Vec<IpAddr>> {
    const SMB: u16 = 445;
    Ok((name, SMB).to_socket_addrs()?.map(|at| at.ip()).collect())
}

#[cfg(windows)]
fn server_of(path: &Path) -> io::Result<Option<String>> {
    crate::desktop::volume::share_server(path)
}

#[cfg(not(windows))]
fn server_of(_: &Path) -> io::Result<Option<String>> {
    Ok(None)
}

/// Whether the drive a path is on is not there now.
#[cfg(windows)]
fn away(path: &Path) -> bool {
    crate::desktop::volume::absent_or_removable(path) && !path.ancestors().last().is_some_and(Path::exists)
}

#[cfg(not(windows))]
fn away(_: &Path) -> bool {
    false
}

/// `path` with each link on the way to it followed as far as it is there, and
/// the rest as it is written. An error where that cannot be told, as where the
/// account may not look.
fn followed(path: &Path) -> io::Result<PathBuf> {
    let mut rest = Vec::new();
    let mut at = path;
    loop {
        match std::fs::canonicalize(at) {
            Ok(real) => return Ok(rest.iter().rev().fold(real, |real, part| real.join(part))),
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
                // One that is there and does not open leads to what is not.
                if std::fs::symlink_metadata(at).is_ok() {
                    return Err(io::Error::other(format!("{} leads nowhere now", at.display())));
                }
                let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else { return Err(e) };
                rest.push(name);
                at = parent;
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_another_machines_only_by_its_address() {
        let of = |name: &str, lookup| another_machine(name, lookup);
        assert_eq!(of("198.51.100.7", lookup), Ok(()));
        for own in ["127.0.0.1", "127.9.9.9", "::1", "localhost", "localhost@SSL@8443", "0.0.0.0"] {
            assert!(of(own, lookup).unwrap_err().ends_with("is this PC"), "{own}");
        }
        assert!(of("greenhouse", |_| Ok(vec!["198.51.100.7".parse().unwrap(), "::ffff:127.0.0.1".parse().unwrap()])).is_err());
        assert!(of("greenhouse", |_| Ok(vec![])).is_err());
        assert!(of("greenhouse", |_| Err(io::Error::other("no such host"))).is_err(), "one that does not resolve may be");
    }

    #[test]
    fn a_folder_is_found_where_the_links_to_it_lead() {
        let base = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(base.path()).unwrap();
        std::fs::create_dir(base.join("real")).unwrap();
        crate::checkout::link_dir(&base.join("way"), &base.join("real"));
        let mut finder = Finder::new();
        assert_eq!(finder.find(&base.join("way/not/there")), Ok(Place::Here(base.join("real").join("not").join("there"))));
        std::fs::remove_dir(base.join("real")).unwrap();
        assert!(finder.find(&base.join("way/not/there")).is_err(), "what the link led to may come back");
    }
}

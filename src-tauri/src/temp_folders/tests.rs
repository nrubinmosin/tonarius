use super::*;
use crate::checkout::{link_dir, register_linked};

struct Bench {
    dir: tempfile::TempDir,
    keeper: Keeper,
    place: PathBuf,
}

const DAY: &str = "2027-01-02";

impl Bench {
    fn new() -> Bench {
        let dir = tempfile::tempdir().unwrap();
        let base = plain(std::fs::canonicalize(dir.path()).unwrap());
        std::fs::create_dir(base.join("data")).unwrap();
        Bench { keeper: Keeper { data: base.join("data") }, place: base.join("tonarius-temp"), dir }
    }

    fn base(&self) -> PathBuf {
        self.place.parent().unwrap().to_owned()
    }

    fn make(&self) -> TempFolder {
        self.keeper.make(&self.place, |_| None, DAY).unwrap()
    }

    /// One with a file in it, and a folder with another.
    fn filled(&self) -> TempFolder {
        let folder = self.make();
        std::fs::create_dir(Path::new(&folder.path).join("src")).unwrap();
        std::fs::write(Path::new(&folder.path).join("notes.md"), "12345").unwrap();
        std::fs::write(Path::new(&folder.path).join("src").join("main.rs"), "123").unwrap();
        folder
    }

    fn list(&self) -> Vec<TempFolder> {
        self.keeper.list(&[]).unwrap()
    }

    fn paths(&self) -> Vec<String> {
        self.list().into_iter().map(|folder| folder.path).collect()
    }

    fn delete(&self, folder: &TempFolder) -> Result<(), String> {
        self.keeper.delete(&folder.id, &folder.path, || Ok(Vec::new()))
    }

    /// A `filled` one noted as about to be deleted, by a run that ended then.
    fn begun(&self, folder: &TempFolder) {
        let mark = |records: &mut Vec<Record>| {
            let record = records.iter_mut().find(|record| record.id == folder.id).unwrap();
            (record.going, record.entries) = (true, Some(3));
            (true, ())
        };
        self.keeper.change(mark).unwrap();
    }

    fn on_record(&self) -> usize {
        self.keeper.read().unwrap().folders.len()
    }
}

fn used(who: Who, at: &Path) -> Use {
    Use { who, at: Seen::of(at, &mut Ids::new()) }
}

fn whole(folder: &TempFolder) -> bool {
    let path = Path::new(&folder.path);
    path.join("notes.md").is_file() && path.join("src").join("main.rs").is_file()
}

#[test]
fn new_ones_go_beside_the_accounts_folder() {
    let at = |path: &str| PathBuf::from(if cfg!(windows) { format!("D:{}", path.replace('/', "\\")) } else { path.into() });
    let default = || Ok(at("/Documents/tonarius-accounts"));
    assert_eq!(place_beside(None, default()), Ok(at("/Documents/tonarius-temp")));
    assert_eq!(place_beside(Some(&at("/Documents/tonarius-accounts")), default()), Ok(at("/Documents/tonarius-temp")));
    assert_eq!(place_beside(Some(&at("/Agents/accounts")), default()), Ok(at("/Agents/temp/tonarius-chats")));
    assert_eq!(place_beside(Some(&at("/accounts")), default()), Ok(at("/tonarius-temp")), "no /temp out of nowhere");
    assert!(place_beside(Some(&at("/")), default()).unwrap_err().contains("whole drive"));
    assert!(place_beside(None, Err("Documents directory not found".into())).is_err());
    let volume = at("/home/agent");
    assert_eq!(crate::core_volume::as_guest(&volume, place), Ok(volume.join("projects").join("tonarius-temp")));
}

#[test]
fn each_is_a_new_empty_folder_on_record() {
    let bench = Bench::new();
    assert!(bench.list().is_empty(), "before the first");
    let made: Vec<TempFolder> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(|| bench.make())).collect();
        threads.into_iter().map(|thread| thread.join().unwrap()).collect()
    });
    let mut paths: Vec<_> = made.iter().map(|folder| folder.path.clone()).collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), 8, "two made at once are two folders");
    let mut listed = bench.paths();
    listed.sort();
    assert_eq!(listed, paths);
    for folder in &made {
        assert!(folder.name().starts_with("chat-2027-01-02-") && !folder.unfinished);
        assert!(std::fs::read_dir(&folder.path).unwrap().next().is_none());
        assert!(!folder.path.starts_with(r"\\?\"), "a CLI is given the path as a person writes it: {}", folder.path);
    }
}

#[test]
fn none_is_made_where_tonarius_keeps_its_own() {
    let bench = Bench::new();
    let refused = bench.keeper.make(&bench.place, |_| Some("it is in the Library's folder".into()), DAY);
    assert!(refused.unwrap_err().contains("Library"));
    assert!(!bench.place.exists(), "nothing is made there, the place neither");
    // By where it leads, too.
    let real = bench.base().join("real");
    std::fs::create_dir(&real).unwrap();
    link_dir(&bench.base().join("way"), &real);
    let closed = |at: &Path| (at == real.join("tonarius-temp")).then(|| "closed".to_string());
    assert_eq!(bench.keeper.make(&bench.base().join("way").join("tonarius-temp"), closed, DAY), Err("closed".into()));
    assert!(std::fs::read_dir(real.join("tonarius-temp")).unwrap().next().is_none());
}

#[test]
fn a_link_at_the_place_is_not_followed() {
    let bench = Bench::new();
    let elsewhere = bench.base().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    link_dir(&bench.place, &elsewhere);
    assert!(bench.keeper.make(&bench.place, |_| None, DAY).is_err());
    assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none());
}

#[cfg(unix)]
#[test]
fn an_environments_place_is_the_one_in_its_volume() {
    let bench = Bench::new();
    let volume = bench.base();
    std::fs::create_dir_all(volume.join("projects")).unwrap();
    crate::core_volume::as_guest(&volume, || {
        let folder = bench.keeper.make(&place().unwrap(), |_| None, DAY).unwrap();
        assert!(folder.path.starts_with(volume.join("projects/tonarius-temp/chat-").to_str().unwrap()));
        assert_eq!(bench.paths(), [folder.path.as_str()]);
        // An agent there can write the record: another parent is taken for none.
        let project = volume.join("projects/shop/tonarius-temp");
        std::fs::create_dir_all(project.join("chat-x")).unwrap();
        bench.keeper.change(|records| (true, records.iter_mut().for_each(|record| record.parent = project.clone()))).unwrap();
        assert!(bench.list().is_empty() && bench.delete(&folder).is_err());
        // Nor is a link to somewhere else followed on the way.
        std::fs::remove_dir_all(volume.join("projects/tonarius-temp")).unwrap();
        std::fs::rename(volume.join("projects"), volume.join("moved")).unwrap();
        link_dir(&volume.join("projects"), &volume.join("moved"));
        assert!(bench.keeper.make(&place().unwrap(), |_| None, DAY).unwrap_err().contains("link"));
    });
}

/// By more than its name: a folder that took the name of one is not it.
#[test]
fn a_folder_of_the_same_name_is_not_taken_for_one() {
    let bench = Bench::new();
    let folder = bench.filled();
    let aside = bench.base().join("aside");
    std::fs::rename(&folder.path, &aside).unwrap();
    std::fs::create_dir(&folder.path).unwrap();
    std::fs::write(Path::new(&folder.path).join("theirs.md"), "theirs").unwrap();
    assert!(bench.list().is_empty());
    assert!(bench.delete(&folder).unwrap_err().contains("Another folder is at"));
    assert!(Path::new(&folder.path).join("theirs.md").is_file() && aside.join("notes.md").is_file());
    // Nor is one that Tonarius has no record of, whatever it is called.
    std::fs::create_dir(bench.place.join("chat-2027-01-02-ffffff")).unwrap();
    assert!(bench.list().is_empty());
    let stray = TempFolder { id: "1:2".into(), path: bench.place.join("chat-2027-01-02-ffffff").to_string_lossy().into(), ..folder };
    assert!(bench.delete(&stray).unwrap_err().contains("not a folder that Tonarius made"));
    assert!(Path::new(&stray.path).is_dir());
}

/// An inode is given out again once its folder is gone, and the device's number may be
/// another after a restart: neither alone is what a folder is known by.
#[cfg(unix)]
#[test]
fn a_folder_with_the_inode_of_one_is_not_taken_for_one() {
    use std::os::unix::fs::MetadataExt;
    let bench = Bench::new();
    let folder = bench.filled();
    let inode = std::fs::metadata(&folder.path).unwrap().ino();
    let (held, born) = folder.id.split_once(':').unwrap();
    assert_eq!(held, format!("{inode:x}"), "no device in it");
    let earlier = format!("{inode:x}:{:x}", u128::from_str_radix(born, 16).unwrap() - 1);
    let older = |records: &mut Vec<Record>| {
        records[0].id = earlier.clone();
        (true, ())
    };
    bench.keeper.change(older).unwrap();
    assert!(bench.list().is_empty());
    let gone = TempFolder { id: earlier.clone(), ..folder.clone() };
    assert!(bench.delete(&gone).unwrap_err().contains("Another folder is at"));
    assert!(whole(&folder) && bench.on_record() == 1);
}

/// Something else at its name, or a look that fails, is no proof that it is gone, its
/// deletion begun or not.
#[test]
fn only_a_name_with_nothing_at_it_is_gone() {
    for file in [false, true] {
        let bench = Bench::new();
        let folder = bench.filled();
        bench.begun(&folder);
        std::fs::rename(&folder.path, bench.base().join("aside")).unwrap();
        if file {
            std::fs::write(&folder.path, "theirs").unwrap();
        } else {
            std::fs::create_dir(&folder.path).unwrap();
        }
        assert!(bench.list().is_empty() && bench.delete(&folder).is_err());
        assert!(bench.on_record() == 1 && any_in(&bench.keeper.data, &bench.place));
        assert!(Path::new(&folder.path).exists());
        std::fs::remove_dir(&folder.path).or_else(|_| std::fs::remove_file(&folder.path)).unwrap();
        assert!(bench.list().is_empty() && bench.on_record() == 0);
    }
}

#[test]
fn a_link_in_its_place_is_not_followed() {
    let bench = Bench::new();
    let folder = bench.filled();
    let aside = bench.base().join("aside");
    std::fs::rename(&folder.path, &aside).unwrap();
    link_dir(Path::new(&folder.path), &aside);
    assert!(bench.list().is_empty() && bench.delete(&folder).is_err(), "it is the folder itself, and not at its place");
    // A link on the way to it.
    std::fs::rename(&bench.place, bench.base().join("moved")).unwrap();
    link_dir(&bench.place, &bench.base().join("moved"));
    assert!(bench.delete(&folder).unwrap_err().contains("cannot be reached"));
    assert!(aside.join("notes.md").is_file());
}

#[test]
fn one_renamed_by_hand_is_found_again_and_one_moved_away_waits() {
    let bench = Bench::new();
    let folder = bench.filled();
    let renamed = bench.place.join("My draft");
    std::fs::rename(&folder.path, &renamed).unwrap();
    let chat = used(Who::Chat("fern".into()), Path::new(&folder.path));
    let listed = bench.keeper.list(std::slice::from_ref(&chat)).unwrap();
    assert_eq!((listed[0].path.as_str(), listed[0].id.as_str()), (renamed.to_str().unwrap(), folder.id.as_str()));
    assert_eq!(listed[0].chats, ["fern"], "a chat has the name it was made with");
    assert!(bench.delete(&folder).unwrap_err().contains("The folder is now"), "the person was shown another path");
    let now = listed[0].clone();
    assert!(bench.keeper.delete(&now.id, &now.path, || Ok(vec![used(Who::Chat("fern".into()), Path::new(&folder.path))])).is_err());

    let away = bench.base().join("away");
    std::fs::rename(&renamed, &away).unwrap();
    assert!(bench.list().is_empty());
    assert!(bench.delete(&now).unwrap_err().contains("moved or deleted"));
    assert!(away.join("notes.md").is_file());
    std::fs::rename(&away, &renamed).unwrap();
    assert_eq!(bench.paths(), [renamed.to_str().unwrap()], "back, it is one again");
    bench.delete(&now).unwrap();
    assert!(!renamed.exists() && bench.list().is_empty());
}

#[test]
fn a_former_name_with_a_copy_no_longer_names_the_temporary_folder() {
    let bench = Bench::new();
    let folder = bench.filled();
    let renamed = bench.place.join("My draft");
    std::fs::rename(&folder.path, &renamed).unwrap();
    std::fs::create_dir(&folder.path).unwrap();
    std::fs::copy(renamed.join("notes.md"), Path::new(&folder.path).join("notes.md")).unwrap();
    let chat = |path: &str| used(Who::Chat("fern".into()), Path::new(path));
    let listed = bench.keeper.list(&[chat(&folder.path)]).unwrap();
    assert!(listed[0].chats.is_empty());
    assert_eq!(bench.keeper.list(&[chat(renamed.to_str().unwrap())]).unwrap()[0].chats, ["fern"]);
    std::fs::remove_dir_all(&folder.path).unwrap();
    assert_eq!(bench.keeper.list(&[chat(&folder.path)]).unwrap()[0].chats, ["fern"]);
}

#[test]
fn a_record_that_does_not_read_stays_and_nothing_is_done_by_it() {
    let bench = Bench::new();
    let folder = bench.filled();
    for text in ["{", r#"{"version":9,"folders":[]}"#] {
        crate::secret::write_private(&bench.keeper.file(), text.as_bytes()).unwrap();
        let before = std::fs::read_dir(&bench.place).unwrap().count();
        assert!(
            bench.keeper.list(&[]).is_err() && bench.keeper.make(&bench.place, |_| None, DAY).is_err() && bench.delete(&folder).is_err()
        );
        assert_eq!(std::fs::read_to_string(bench.keeper.file()).unwrap(), text);
        assert!(whole(&folder) && std::fs::read_dir(&bench.place).unwrap().count() == before);
    }
}

/// A full drive, or a data folder that takes no file: the folder nobody could tell for
/// Tonarius's later goes again.
#[test]
fn a_folder_that_cannot_be_put_on_record_is_taken_back() {
    let bench = Bench::new();
    let keeper = Keeper { data: bench.base().join("not").join("there") };
    assert!(keeper.make(&bench.place, |_| None, DAY).unwrap_err().contains("could not be saved"));
    assert!(std::fs::read_dir(&bench.place).unwrap().next().is_none());
    std::fs::write(bench.base().join("file"), "").unwrap();
    assert!(keeper
        .make(&bench.base().join("file").join("tonarius-temp"), |_| None, DAY)
        .unwrap_err()
        .contains("Could not create a temporary folder"));
}

#[test]
fn one_that_is_used_is_not_deleted() {
    let bench = Bench::new();
    let folder = bench.filled();
    let at = Path::new(&folder.path);
    let way = bench.base().join("way");
    link_dir(&way, at);
    for (who, at, says) in [
        (Who::Chat("fern".into()), at.to_owned(), "chat"),
        (Who::Chat("fern".into()), at.join("src"), "chat"),
        // Opened a second time by hand, over another path.
        (Who::Chat("fern".into()), way.join("src"), "chat"),
        // Its worktree there is gone; the folder above is still this one.
        (Who::Chat("fern".into()), at.join("gone").join("deep"), "chat"),
        (Who::Session, at.to_owned(), "session"),
        (Who::Helper, at.join("src"), "helper"),
    ] {
        let why = bench.keeper.delete(&folder.id, &folder.path, || Ok(vec![used(who.clone(), &at)])).unwrap_err();
        assert!(why.contains(says), "{}: {why}", at.display());
        let listed = bench.keeper.list(&[used(Who::Session, &at)]).unwrap();
        assert!(listed[0].used.is_some() && !listed[0].unfinished && listed[0].chats.is_empty());
    }
    assert!(whole(&folder));
    for other in [bench.place.clone(), bench.base().join("elsewhere"), PathBuf::from(format!("{}-2", folder.path))] {
        assert!(!used(Who::Session, &other).at.in_folder(&bench.keeper.sound().unwrap()[0]), "{}", other.display());
    }
    std::fs::remove_dir(&way).or_else(|_| std::fs::remove_file(&way)).unwrap();
    bench.delete(&folder).unwrap();
}

/// Settings takes a folder in one for the accounts or the Library: with them in it, by
/// where they are now, it stays.
#[test]
fn one_that_holds_a_folder_of_tonariuss_own_stays() {
    let bench = Bench::new();
    let folder = bench.filled();
    let (inside, outside, way) = (Path::new(&folder.path).join("src"), bench.base().join("outside"), bench.base().join("way"));
    std::fs::create_dir(&outside).unwrap();
    link_dir(&way, &inside);
    let delete = || bench.keeper.delete(&folder.id, &folder.path, || everything(&[]));
    for (accounts, library, says) in
        [(&inside, &outside, "The accounts folder is in"), (&outside, &inside, "The Library is in"), (&outside, &way, "The Library is in")]
    {
        // New ones each time: a file as long as the last one, written in the same instant,
        // is taken for that one.
        let settings = serde_json::json!({ "accountsRoot": accounts, "library": { "source": library } }).to_string();
        let _own = crate::settings::OwnSettings::new("temporary-folder-own", Some(&settings));
        let why = delete().unwrap_err();
        assert!(why.contains(says), "{why}");
        assert!(bench.keeper.list(&everything(&[]).unwrap()).unwrap()[0].used.as_ref().is_some_and(|used| used.contains(says)));
    }
    // Not while it cannot be told where they are.
    let own = crate::settings::OwnSettings::new("temporary-folder-unread", Some(crate::settings::OwnSettings::CUT));
    assert!(delete().unwrap_err().starts_with("Nothing was deleted"));
    drop(own);
    assert!(whole(&folder));
    let own = crate::settings::OwnSettings::new("temporary-folder-outside", None);
    own.write(&serde_json::json!({ "accountsRoot": outside, "library": { "source": outside.join("library") } }).to_string());
    delete().unwrap();
    assert!(!Path::new(&folder.path).exists());
}

/// On a share nothing is looked at: its name there, which no other folder has, is
/// enough to leave it.
#[cfg(windows)]
#[test]
fn a_chat_on_a_share_is_compared_by_name_alone() {
    let bench = Bench::new();
    let folder = bench.make();
    let record = &bench.keeper.sound().unwrap()[0];
    let on_share = |name: &str| used(Who::Session, Path::new(&format!(r"\\host.invalid\d$\temp\{name}\src"))).at.in_folder(record);
    assert!(on_share(folder.name()) && !on_share("chat-2027-01-02-ffffff-2"));
}

#[test]
fn a_deletion_takes_the_folder_and_nothing_past_it() {
    let bench = Bench::new();
    let (folder, other) = (bench.filled(), bench.filled());
    let outside = bench.base().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("keep.md"), "keep").unwrap();
    link_dir(&Path::new(&folder.path).join("src").join("link"), &outside);
    let read_only = Path::new(&folder.path).join("notes.md");
    let mut permissions = std::fs::metadata(&read_only).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&read_only, permissions).unwrap();
    bench.delete(&folder).unwrap();
    assert!(!Path::new(&folder.path).exists() && outside.join("keep.md").is_file() && whole(&other));
    assert_eq!(bench.paths(), [other.path.as_str()]);
    assert!(bench.delete(&folder).unwrap_err().contains("not a folder that Tonarius made"), "it is off the record");
}

/// To look whether it is there would sign in to a host that only the record names.
#[cfg(windows)]
#[test]
fn a_record_that_names_a_share_is_not_followed() {
    let bench = Bench::new();
    let folder = bench.make();
    for share in [r"\\host.invalid\d$\tonarius-temp", r"\\?\UNC\host.invalid\d$\tonarius-temp"] {
        let move_away = |records: &mut Vec<Record>| {
            records[0].parent = share.into();
            (true, ())
        };
        bench.keeper.change(move_away).unwrap();
        assert!(bench.keeper.sound().unwrap().is_empty() && bench.list().is_empty(), "{share}");
        assert!(bench.delete(&folder).unwrap_err().contains("not a folder that Tonarius made"));
        assert_eq!(places_in(&bench.keeper.data), Ok(Vec::new()));
        assert_eq!(bench.on_record(), 1);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_folder_its_owner_may_not_write_to_goes_too() {
    use std::os::unix::fs::PermissionsExt;
    let bench = Bench::new();
    let folder = bench.filled();
    for (dir, mode) in [(Path::new(&folder.path).join("src"), 0o500), (PathBuf::from(&folder.path), 0o000)] {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    assert_eq!(bench.paths(), [folder.path.as_str()]);
    bench.delete(&folder).unwrap();
    assert!(!Path::new(&folder.path).exists());
}

/// A program that goes on for the length of a test, its working folder in `at`. On
/// Windows it takes hold of that only once it runs: its first word is waited for.
struct Running(std::process::Child);

impl Running {
    fn at(at: &Path) -> Running {
        let (program, args) = if cfg!(windows) { ("ping", ["-n", "60", "127.0.0.1"].as_slice()) } else { ("sleep", ["60"].as_slice()) };
        let mut command = std::process::Command::new(program);
        command.args(args).current_dir(at).stdin(std::process::Stdio::null());
        Running::of(command)
    }

    /// One whose own file is in `dir`, and whose working folder is `at`.
    fn from(dir: &Path, at: &Path) -> Running {
        let (program, name) =
            if cfg!(windows) { (std::env::var_os("ComSpec").unwrap().into(), "tool.exe") } else { (PathBuf::from("/bin/sleep"), "sleep") };
        let copy = dir.join(name);
        std::fs::copy(program, &copy).unwrap();
        let mut command = std::process::Command::new(&copy);
        // This one waits for more on its input, which stays open.
        command.args(if cfg!(windows) { ["/d", "/k", "echo up"].as_slice() } else { ["60"].as_slice() });
        command.current_dir(at).stdin(std::process::Stdio::piped());
        Running::of(command)
    }

    fn of(mut command: std::process::Command) -> Running {
        command.stdout(std::process::Stdio::piped());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let mut child = loop {
            match command.spawn() {
                // Another test's process was started while the copy was written, and has
                // it open until it runs its own program.
                Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy => std::thread::sleep(TRY_AGAIN / 10),
                child => break child.unwrap(),
            }
        };
        if cfg!(windows) {
            io::Read::read_exact(child.stdout.as_mut().unwrap(), &mut [0]).unwrap();
        }
        Running(child)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn one_a_program_runs_in_is_left_whole() {
    let bench = Bench::new();
    let folder = bench.filled();
    let running = Running::at(&Path::new(&folder.path).join("src"));
    let why = bench.delete(&folder).unwrap_err();
    assert!(why.starts_with("Nothing was deleted"), "{why}");
    assert!(whole(&folder) && !bench.list()[0].unfinished);
    drop(running);
    bench.delete(&folder).unwrap();
}

/// Its own file is there, and nothing else of it. Windows opens such a file for its
/// deletion, and refuses that only once others have gone.
#[cfg(any(windows, target_os = "linux"))]
#[test]
fn one_a_program_runs_from_is_left_whole() {
    let bench = Bench::new();
    let folder = bench.filled();
    let running = Running::from(&Path::new(&folder.path).join("src"), &bench.base());
    let why = bench.delete(&folder).unwrap_err();
    assert!(why.starts_with("Nothing was deleted"), "{why}");
    assert!(whole(&folder) && !bench.list()[0].unfinished);
    drop(running);
    bench.delete(&folder).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn one_a_program_has_a_file_open_in_is_left_whole() {
    let bench = Bench::new();
    let folder = bench.filled();
    let mut command = std::process::Command::new("sleep");
    command.arg("60").current_dir("/").stdin(std::fs::File::open(Path::new(&folder.path).join("src/main.rs")).unwrap());
    let running = Running::of(command);
    let why = bench.delete(&folder).unwrap_err();
    assert!(why.starts_with("Nothing was deleted") && why.contains("has a file open in it"), "{why}");
    assert!(whole(&folder));
    drop(running);
    bench.delete(&folder).unwrap();
}

#[cfg(windows)]
#[test]
fn a_file_held_open_stops_a_deletion_before_it_starts() {
    use std::os::windows::fs::OpenOptionsExt;
    let bench = Bench::new();
    let folder = bench.filled();
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(Path::new(&folder.path).join("src").join("main.rs")).unwrap();
    let why = bench.delete(&folder).unwrap_err();
    assert!(why.starts_with("Nothing was deleted") && why.contains(r"src\main.rs"), "{why}");
    assert!(whole(&folder) && !bench.list()[0].unfinished);
    drop(held);
    bench.delete(&folder).unwrap();
}

#[test]
fn no_session_starts_in_one_while_it_goes() {
    let bench = Bench::new();
    let folder = bench.filled();
    let id = folder.id.clone();
    let keeper = Keeper { data: bench.keeper.data.clone() };
    BEFORE_REMOVAL.set(Some(Box::new(move |path: &Path| {
        for at in [path.to_owned(), path.join("src")] {
            let refused = crate::pty::folder_refusal(at.to_str().unwrap(), false);
            assert!(refused.is_some_and(|why| why.contains("being deleted")));
        }
        assert_eq!(crate::pty::folder_refusal(path.parent().unwrap().to_str().unwrap(), false), None);
        assert!(keeper.delete(&id, path.to_str().unwrap(), || Ok(Vec::new())).unwrap_err().contains("already"));
        // A count that comes to it ends.
        assert!(keeper.size(&id).unwrap_err().contains("is being deleted"));
    })));
    bench.delete(&folder).unwrap();
    assert!(!Path::new(&folder.path).exists());
}

#[test]
fn a_count_that_runs_stops_no_deletion() {
    let bench = Bench::new();
    let folder = bench.filled();
    let (keeper, shown) = (Keeper { data: bench.keeper.data.clone() }, folder.clone());
    let deleted = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = deleted.clone();
    WHILE_COUNTED.set(Some(Box::new(move |_: &Path| out.set(Some(keeper.delete(&shown.id, &shown.path, || Ok(Vec::new())))))));
    let _ = bench.keeper.size(&folder.id);
    assert_eq!(deleted.take(), Some(Ok(())));
    assert!(!Path::new(&folder.path).exists());
    let other = bench.filled();
    let none = Dir::open_itself(Path::new(&other.path)).unwrap().survey(&|| false).unwrap();
    assert_eq!(none.bytes, 0, "it ends where it is told to");
}

#[test]
fn a_deletion_look_can_succeed_after_the_retry_time() {
    let result = look_before_delete(|| {
        std::thread::sleep(LOOK_TIME + Duration::from_millis(5));
        Ok(3)
    });
    assert_eq!(result.unwrap(), 3);
}

#[test]
fn failed_deletion_looks_retry_and_return_the_last_error() {
    let began = Instant::now();
    let mut scans = 0;
    let blocked = look_before_delete(|| {
        assert!(scans < 2 + LOOK_TIME.as_millis() / TRY_AGAIN.as_millis(), "too many retries");
        scans += 1;
        Err(io::Error::other(format!("notes-{scans}.md is in use")))
    });
    assert!(scans > 1 && began.elapsed() >= LOOK_TIME);
    assert_eq!(blocked.unwrap_err().to_string(), format!("notes-{scans}.md is in use"));
}

/// What the look over it could not foresee, with the first of its files: it is whole, and
/// stays one to work in.
#[test]
fn one_of_which_nothing_went_is_not_called_half_deleted() {
    let bench = Bench::new();
    let folder = bench.filled();
    #[cfg(unix)]
    crate::held::REFUSE_UNLINK.set(Some(false));
    #[cfg(windows)]
    let held = std::rc::Rc::new(std::cell::RefCell::new(None));
    #[cfg(windows)]
    {
        let held = held.clone();
        BEFORE_REMOVAL.set(Some(Box::new(move |path: &Path| {
            use std::os::windows::fs::OpenOptionsExt;
            *held.borrow_mut() = Some(std::fs::OpenOptions::new().read(true).share_mode(1).open(path.join("notes.md")).unwrap());
        })));
    }
    let why = bench.delete(&folder).unwrap_err();
    assert!(why.starts_with("Nothing was deleted from "), "{why}");
    assert!(whole(&folder) && !bench.list()[0].unfinished);
    #[cfg(windows)]
    drop(held.borrow_mut().take());
    bench.delete(&folder).unwrap();
}

/// The same once some has gone: what is left says so, stays on the list, and goes when
/// it is deleted again.
#[test]
fn one_deleted_in_part_stays_listed() {
    let bench = Bench::new();
    let folder = bench.filled();
    #[cfg(unix)]
    {
        // One way down, as a folder's entries come in no order: the file at its end
        // goes first.
        let deep = Path::new(&folder.path).join("src").join("deep");
        for name in ["notes.md", "src/main.rs"] {
            std::fs::remove_file(Path::new(&folder.path).join(name)).unwrap();
        }
        std::fs::create_dir(&deep).unwrap();
        std::fs::write(deep.join("main.rs"), "123").unwrap();
        crate::held::REFUSE_UNLINK.set(Some(true));
    }
    #[cfg(windows)]
    let held = std::rc::Rc::new(std::cell::RefCell::new(None));
    #[cfg(windows)]
    {
        let held = held.clone();
        BEFORE_REMOVAL.set(Some(Box::new(move |path: &Path| {
            use std::os::windows::fs::OpenOptionsExt;
            *held.borrow_mut() = Some(std::fs::OpenOptions::new().read(true).share_mode(1).open(path.join("src").join("main.rs")).unwrap());
        })));
    }
    let why = bench.delete(&folder).unwrap_err();
    assert!(why.starts_with("Only a part of ") && why.contains(&folder.path), "{why}");
    let left = bench.list();
    assert!(left[0].unfinished && left[0].path == folder.path);
    assert!(Path::new(&folder.path).join("src").is_dir());
    #[cfg(windows)]
    drop(held.borrow_mut().take());
    bench.delete(&folder).unwrap();
    assert!(bench.list().is_empty() && !Path::new(&folder.path).exists());
}

#[test]
fn a_retry_that_deletes_nothing_keeps_an_interrupted_folder_unfinished() {
    let bench = Bench::new();
    let folder = bench.filled();
    bench.begun(&folder);
    std::fs::remove_dir_all(Path::new(&folder.path).join("src")).unwrap();
    #[cfg(unix)]
    crate::held::REFUSE_UNLINK.set(Some(false));
    #[cfg(windows)]
    let held = {
        let held = std::rc::Rc::new(std::cell::RefCell::new(None));
        let open = held.clone();
        BEFORE_REMOVAL.set(Some(Box::new(move |path| {
            use std::os::windows::fs::OpenOptionsExt;
            *open.borrow_mut() = Some(std::fs::OpenOptions::new().read(true).share_mode(1).open(path.join("notes.md")).unwrap());
        })));
        held
    };
    let why = bench.delete(&folder).unwrap_err();
    assert!(why.starts_with("Nothing was deleted from "), "{why}");
    #[cfg(windows)]
    drop(held.borrow_mut().take());
    assert!(Path::new(&folder.path).join("notes.md").is_file() && bench.list()[0].unfinished);
    bench.delete(&folder).unwrap();
}

#[test]
fn what_an_ended_run_leaves_is_told_apart() {
    let bench = Bench::new();
    // Ended as its deletion was noted, and as it ran.
    let (noted, partly) = (bench.filled(), bench.filled());
    bench.begun(&noted);
    bench.begun(&partly);
    std::fs::remove_file(Path::new(&partly.path).join("notes.md")).unwrap();
    for _ in 0..2 {
        let listed = bench.list();
        let unfinished = |of: &TempFolder| listed.iter().find(|folder| folder.id == of.id).unwrap().unfinished;
        assert!(!unfinished(&noted) && unfinished(&partly), "nothing of the one went");
    }
    bench.delete(&noted).unwrap();
    bench.delete(&partly).unwrap();
    // Ended with the folder gone and the record not written: gone with the next look,
    // or by asking again.
    for ask_again in [false, true] {
        let folder = bench.filled();
        bench.begun(&folder);
        std::fs::remove_dir_all(&folder.path).unwrap();
        if ask_again {
            bench.delete(&folder).unwrap();
        } else {
            assert!(bench.list().is_empty());
        }
        assert_eq!(bench.on_record(), 0);
    }
    // One a person deleted by hand, or whose drive is away, is not listed, and kept on
    // record in case it comes back.
    let folder = bench.filled();
    std::fs::rename(&bench.place, bench.base().join("unplugged")).unwrap();
    bench.begun(&folder);
    assert!(bench.list().is_empty() && bench.on_record() == 1);
    std::fs::rename(bench.base().join("unplugged"), &bench.place).unwrap();
    assert!(!bench.list()[0].unfinished && whole(&folder));
}

/// Git keeps a worktree's history in its repository.
#[test]
fn a_repository_with_a_worktree_elsewhere_stays() {
    let bench = Bench::new();
    let folder = bench.filled();
    let repo = Path::new(&folder.path).join("shop");
    let (inside, outside) = (repo.join("trees").join("a"), bench.base().join("trees").join("b"));
    for dir in [&repo.join(".git"), &inside, &outside] {
        std::fs::create_dir_all(dir).unwrap();
    }
    register_linked(&repo, &inside, "a");
    register_linked(&repo, &outside, "b");
    let why = bench.delete(&folder).unwrap_err();
    assert!(why.starts_with("Nothing was deleted") && why.contains(outside.file_name().unwrap().to_str().unwrap()), "{why}");
    assert!(whole(&folder));
    // Named by the way from its record, as Git can.
    let record = repo.join(".git").join("worktrees").join("b").join("gitdir");
    std::fs::write(&record, "../../../../../../trees/b/.git\n").unwrap();
    assert!(bench.delete(&folder).unwrap_err().contains("worktree"));
    std::fs::remove_dir_all(&outside).unwrap();
    bench.delete(&folder).unwrap();
}

#[test]
fn its_size_is_of_its_own_files() {
    let bench = Bench::new();
    let folder = bench.filled();
    assert_eq!(bench.keeper.size(&bench.make().id), Ok(TempFolderSize::default()));
    let outside = bench.base().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("large.bin"), vec![0; 4096]).unwrap();
    link_dir(&Path::new(&folder.path).join("link"), &outside);
    assert_eq!(bench.keeper.size(&folder.id), Ok(TempFolderSize { bytes: 8, in_cloud: false, unread: false }));
    assert!(bench.keeper.size("1:2").is_err());
}

/// Nobody nests so far; a program gone wrong can, and the look ends before the stack.
#[cfg(target_os = "linux")]
#[test]
fn folders_nested_without_end_are_left() {
    let bench = Bench::new();
    let folder = bench.make();
    let mut dir = Dir::open_itself(Path::new(&folder.path)).unwrap();
    for _ in 0..700 {
        dir = dir.make_dir("d").unwrap();
    }
    assert!(bench.keeper.size(&folder.id).unwrap().unread);
    let why = bench.delete(&folder).unwrap_err();
    assert!(why.starts_with("Nothing was deleted") && why.contains("nested"), "{why}");
}

#[test]
fn a_forged_record_offers_nothing() {
    let bench = Bench::new();
    let folder = bench.filled();
    let project = bench.base().join("shop");
    std::fs::create_dir(&project).unwrap();
    let id = Dir::open_itself(&project).unwrap().lasting_id().unwrap().unwrap();
    for (parent, name) in [(bench.base(), "shop"), (bench.place.clone(), "../shop"), (bench.place.clone(), "..")] {
        let forge = |records: &mut Vec<Record>| {
            records.push(Record { id: id.clone(), parent, name: name.into(), former: Vec::new(), made_ms: 1, going: false, entries: None });
            (true, ())
        };
        bench.keeper.change(forge).unwrap();
        assert_eq!(bench.paths(), [folder.path.as_str()], "{name}");
        assert!(bench.keeper.delete(&id, project.to_str().unwrap(), || Ok(Vec::new())).is_err());
        assert!(bench.keeper.size(&id).is_err());
    }
    assert!(project.is_dir());
}

#[test]
fn the_uninstaller_is_told_the_places_that_hold_some() {
    let bench = Bench::new();
    assert_eq!(places_in(&bench.keeper.data), Ok(Vec::new()));
    let (one, two) = (bench.make(), bench.make());
    assert_eq!(places_in(&bench.keeper.data), Ok(vec![bench.place.clone()]));
    bench.delete(&one).unwrap();
    assert!(any_in(&bench.keeper.data, &bench.place));
    assert!(!any_in(&bench.keeper.data, &bench.base()), "a folder on the way to it holds none itself");
    std::fs::remove_dir(&two.path).unwrap();
    assert!(!any_in(&bench.keeper.data, &bench.place), "none is left in it");
    assert!(bench.dir.path().exists());
}

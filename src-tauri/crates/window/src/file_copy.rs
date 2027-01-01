//! One file between an environment's chat and This PC, as the person is asked
//! about it (dialogs/file.rs) and as the host is told the answer
//! (`Host::answer_file`). Both directions are one kind of request.
//!
//! What stands here is what a yes covers. A guest gives the name, the size and
//! the reason, or names the file it wants; the host adds the rest: what kind of
//! file it is, where it goes and what it is called there, or the real path. No
//! chat's name is among it: the window has that from its own list.

use crate::guest_attachment;
use crate::reading::LONGEST;
use std::any::Any;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub mod wire;

/// How long one waits for the person, but for the time they read it. Who holds
/// it for the chat has to wait for `reading::LONGEST`.
pub const HOLDS: Duration = Duration::from_secs(10 * 60);
/// The least time a request has left as it is taken up: with less nobody could read it
/// and answer.
pub const LEAST_LEFT: Duration = Duration::from_secs(30);
/// The largest file to This PC. To an environment it is a paste's.
pub const MAX_TO_PC: u64 = 100 << 20;
pub const MAX_FROM_PC: u64 = guest_attachment::MAX_FILE;
/// The longest reason, name and path, in characters. What is longer is refused
/// and not cut: a yes covers all of it.
pub const MAX_WHY: usize = 500;
pub const MAX_NAME: usize = 120;
pub const MAX_PATH: usize = 1024;
/// The longest name a file gets where its own is taken: with " (999)" at most.
pub const MAX_SAVED_AS: usize = MAX_NAME + 6;
/// The longest name of a type, in Tonarius's words.
const MAX_KIND: usize = 80;
/// What one piece of a file is on its way, in both directions. Each is one call
/// and its answer, so that their number sets the pace and not their size.
pub const PIECE: usize = 512 << 10;
/// How many of one environment wait or are under way at a time, one of each chat.
/// One is under way until `Host::answer_file` says how it ended.
pub const PER_ENVIRONMENT: usize = 4;
/// How many of an environment's requests the window looks at or refuses at a time.
/// What comes beyond that is dropped unanswered, as an answer is what a flood is
/// after: so the environment's own core offers no more (`src/file_copy.rs`).
pub const OFFERS: usize = 2 * PER_ENVIRONMENT;

/// A chat's request, checked by the host as far as that goes without the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// 32 hexadecimal digits: the request on the link it came on.
    pub id: String,
    /// The chat, by the id the environment gave.
    pub chat: String,
    /// How long its chat still waits for the answer, `reading::LONGEST` at most.
    pub left: Duration,
    /// The chat's reason, in its own words.
    pub why: String,
    pub file: File,
    pub note: Note,
}

/// What the host noted of the file for the copy itself, its hash or its identity:
/// it goes with the request, so that it is gone when that is, and is taken once,
/// so that one yes is one copy.
#[derive(Clone, Default)]
pub struct Note(Option<Arc<Mutex<Option<Box<dyn Any + Send>>>>>);

impl Note {
    pub fn of(noted: impl Any + Send) -> Self {
        Self(Some(Arc::new(Mutex::new(Some(Box::new(noted))))))
    }

    pub fn take<T: Any>(&self) -> Option<T> {
        let noted = self.0.as_ref()?.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        noted.downcast().ok().map(|noted| *noted)
    }

    /// The request is over, whatever still shows it: what was noted can hold a
    /// folder of the person's.
    pub(crate) fn forget(&self) {
        if let Some(noted) = &self.0 {
            noted.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
    }
}

impl std::fmt::Debug for Note {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Note" } else { "no Note" })
    }
}

impl PartialEq for Note {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        }
    }
}

impl Eq for Note {}

/// A file a chat in an environment has for This PC, or wants of it, as its guest
/// tells of it: nothing here is more than a guest's word (`wire::Event::read`). The
/// host makes a `Request` of it (`Host::look_at_file`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub chat: String,
    pub left: Duration,
    pub why: String,
    pub about: About,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    /// It has this file.
    Has {
        /// The last part of its path.
        name: String,
        size: u64,
        sha256: [u8; 32],
    },
    /// It wants a copy of the file at this path of This PC's, as the chat wrote it.
    Wants { path: String },
}

impl Offer {
    pub fn to_pc(&self) -> bool {
        matches!(self.about, About::Has { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum File {
    ToPc(ToPc),
    FromPc(FromPc),
}

/// A file of the environment's that is to be saved on This PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToPc {
    /// Its name as cleaned for This PC.
    pub name: String,
    pub size: u64,
    /// Its type by its real ending, in Tonarius's words: "PDF document (.pdf)".
    pub kind: String,
    pub class: Class,
    /// The real path of the folder it is saved in.
    pub folder: String,
    /// The name it gets where `name` is taken there.
    pub saved_as: Option<String>,
    /// The drive keeps the mark that it came from the internet. Without it only
    /// a `Class::Plain` file may be asked about.
    pub marked: bool,
}

/// What opening a file does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// It is shown, and runs nothing.
    Plain,
    Program,
    Installer,
    Script,
    /// A document that can hold macros.
    Macros,
    WebPage,
    DiskImage,
    /// Windows calls the type dangerous.
    Dangerous,
    /// Tonarius does not know the type.
    Unknown,
}

/// A file of This PC's that a chat asks for a copy of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FromPc {
    /// Its real path.
    pub path: String,
    /// The path the chat named, where a link leads from there to `path`.
    pub named: Option<String>,
    pub size: u64,
    /// When it was last changed, in milliseconds since the epoch.
    pub changed: i64,
}

/// Why a request is not put to the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It is not whole, or has the id of one that waits, is under way or whose end
    /// a dialog still says: what the host keeps under that id has to stay as it is.
    Invalid,
    /// It did not come from an environment that is linked now.
    NoLink,
    /// No chat of that id is on the window's list.
    UnknownChat,
    /// That chat has one open.
    OneOpen,
    /// The environment has `PER_ENVIRONMENT` open.
    TooMany,
    /// The person said no to the environment a moment ago: so long it waits.
    AfterNo(Duration),
    /// The environment's last request came just before this one: so long it waits.
    /// The person said no no.
    TooSoon(Duration),
    /// It asked for too many files of This PC that it cannot have: so long it waits
    /// with the next.
    Rests(Duration),
}

/// What became of the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    Denied,
    /// Its time ran out.
    Unanswered,
}

/// How an allowed copy ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It is on This PC, in `folder` as `name`.
    Saved { folder: String, name: String },
    /// The environment has its copy.
    Copied,
    /// Nothing was copied.
    Failed(Failure),
    /// It may be there or not.
    Unsure,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The file is not the one the person was asked about any more.
    Changed,
    /// No room where it goes.
    NoRoom,
    /// The link to the environment was lost on the way.
    Link,
    /// The chat took the request back on the way.
    Canceled,
    /// In words of the host's, a sentence: never a guest's.
    Other(String),
}

impl File {
    pub fn size(&self) -> u64 {
        match self {
            File::ToPc(file) => file.size,
            File::FromPc(file) => file.size,
        }
    }

    pub fn to_pc(&self) -> bool {
        matches!(self, File::ToPc(_))
    }

    /// The file's own name.
    pub fn name(&self) -> &str {
        match self {
            File::ToPc(file) => &file.name,
            File::FromPc(file) => file.path.rsplit(['\\', '/']).next().unwrap_or_default(),
        }
    }
}

impl Request {
    /// Whether it says all that a person has to know, and no more than is shown.
    pub fn valid(&self) -> bool {
        let id = self.id.len() == 32 && self.id.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'));
        let within = |s: &str, most: usize| !s.trim().is_empty() && s.chars().nth(most).is_none();
        let name = |s: &str, most: usize| within(s, most) && !s.contains(['\\', '/', ':']);
        let file = match &self.file {
            File::ToPc(f) => {
                name(&f.name, MAX_NAME)
                    && f.saved_as.as_deref().is_none_or(|saved| name(saved, MAX_SAVED_AS))
                    && within(&f.kind, MAX_KIND)
                    && within(&f.folder, MAX_PATH)
                    && f.size <= MAX_TO_PC
                    && (f.marked || f.class == Class::Plain)
            }
            File::FromPc(f) => {
                within(&f.path, MAX_PATH)
                    && !self.file.name().is_empty()
                    && f.named.as_deref().is_none_or(|named| within(named, MAX_PATH))
                    && f.size <= MAX_FROM_PC
            }
        };
        id && file && guest_attachment::valid_chat(&self.chat) && within(&self.why, MAX_WHY) && !self.left.is_zero() && self.left <= LONGEST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_pc() -> Request {
        let file = ToPc {
            name: "summary.pdf".into(),
            size: 2_400_000,
            kind: "PDF document (.pdf)".into(),
            class: Class::Plain,
            folder: r"D:\Downloads".into(),
            saved_as: Some("summary (2).pdf".into()),
            marked: true,
        };
        Request {
            id: "1a".repeat(16),
            chat: "c-report".into(),
            left: LONGEST,
            why: "It is done.".into(),
            file: File::ToPc(file),
            note: Note::default(),
        }
    }

    fn from_pc() -> Request {
        let path = r"D:\Archive\invoices.xlsx".to_owned();
        let file = FromPc { named: Some(r"D:\Current\invoices.xlsx".into()), path, size: MAX_FROM_PC, changed: 0 };
        Request { file: File::FromPc(file), ..to_pc() }
    }

    #[test]
    fn only_a_whole_request_of_a_bounded_length_is_one() {
        assert!(to_pc().valid() && from_pc().valid());
        assert_eq!((to_pc().file.name(), from_pc().file.name()), ("summary.pdf", "invoices.xlsx"));
        let bad: [(&str, fn(&mut Request)); 7] = [
            ("another id", |r| r.id = "../1".into()),
            ("capitals make a second id of one", |r| r.id = "1A".repeat(16)),
            ("no chat's id", |r| r.chat = "c report".into()),
            ("no reason", |r| r.why = " \n".into()),
            ("a reason too long to show whole", |r| r.why = "\u{43f}".repeat(MAX_WHY + 1)),
            ("over already", |r| r.left = Duration::ZERO),
            ("longer than any waits", |r| r.left = LONGEST + Duration::from_secs(1)),
        ];
        for (what, change) in bad {
            for mut request in [to_pc(), from_pc()] {
                change(&mut request);
                assert!(!request.valid(), "{what}");
            }
        }
        let mut longest = to_pc();
        longest.why = "\u{43f}".repeat(MAX_WHY);
        assert!(longest.valid(), "counted in characters");
    }

    #[test]
    fn what_the_host_noted_is_taken_once_and_goes_with_the_request() {
        let kept = Arc::new(());
        let request = Request { note: Note::of(kept.clone()), ..to_pc() };
        let shown = request.clone();
        assert!(request == shown && request != Request { note: Note::of(kept.clone()), ..to_pc() });
        assert!(shown.note.take::<Arc<()>>().is_some() && request.note.take::<Arc<()>>().is_none(), "one yes, one copy");
        let request = Request { note: Note::of(kept.clone()), ..to_pc() };
        let shown = request.clone();
        shown.note.forget();
        assert_eq!(Arc::strong_count(&kept), 1, "gone from each that shows it");
        let request = Request { note: Note::of(kept.clone()), ..to_pc() };
        assert_eq!(Arc::strong_count(&kept), 2);
        drop(request);
        assert_eq!(Arc::strong_count(&kept), 1);
        assert!(to_pc().note.take::<Arc<()>>().is_none());
    }

    #[test]
    fn a_file_to_this_pc_has_a_bare_name_and_a_place() {
        let bad: [(&str, fn(&mut ToPc)); 10] = [
            ("a name with a folder in it", |f| f.name = r"..\summary.pdf".into()),
            ("a stream of another file", |f| f.name = "summary.pdf:x".into()),
            ("a long name", |f| f.name = "x".repeat(MAX_NAME + 1)),
            ("the name it gets, likewise", |f| f.saved_as = Some("a/b".into())),
            ("nor is that one longer than its number makes it", |f| f.saved_as = Some("x".repeat(MAX_SAVED_AS + 1))),
            ("no type", |f| f.kind = String::new()),
            ("no folder", |f| f.folder = String::new()),
            ("too large", |f| f.size = MAX_TO_PC + 1),
            ("a program without the mark", |f| (f.class, f.marked) = (Class::Program, false)),
            ("nor what may be one", |f| (f.class, f.marked) = (Class::Unknown, false)),
        ];
        for (what, change) in bad {
            let mut request = to_pc();
            let File::ToPc(file) = &mut request.file else { unreachable!() };
            change(file);
            assert!(!request.valid(), "{what}");
        }
        let mut request = to_pc();
        let File::ToPc(file) = &mut request.file else { unreachable!() };
        file.marked = false;
        assert!(request.valid(), "a plain one may go where no mark is kept");
        let File::ToPc(file) = &mut request.file else { unreachable!() };
        file.name = format!("{}.pdf", "x".repeat(MAX_NAME - 4));
        file.saved_as = Some(format!("{} (999).pdf", "x".repeat(MAX_NAME - 4)));
        assert!(request.valid(), "the longest name has room for its number");
    }

    #[test]
    fn a_file_of_this_pc_has_its_whole_path() {
        let bad: [(&str, fn(&mut FromPc)); 5] = [
            ("no path", |f| f.path = String::new()),
            ("a folder", |f| f.path = r"D:\Archive\".into()),
            ("a path too long to show whole", |f| f.path = "x".repeat(MAX_PATH + 1)),
            ("the one the chat named, likewise", |f| f.named = Some("x".repeat(MAX_PATH + 1))),
            ("too large", |f| f.size = MAX_FROM_PC + 1),
        ];
        for (what, change) in bad {
            let mut request = from_pc();
            let File::FromPc(file) = &mut request.file else { unreachable!() };
            change(file);
            assert!(!request.valid(), "{what}");
        }
    }
}

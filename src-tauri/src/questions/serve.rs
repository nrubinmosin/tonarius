//! The door a question page's browser comes through: a listener on 127.0.0.1,
//! on a port of the system's choice, one for each page that is opened and there
//! only as long as it is. Behind it is that page and nothing else: not the hub,
//! not a command of the window's, not a file.
//!
//! What is asked of every request, before a word of it is acted on:
//!
//! - The connection comes from the browser that Tonarius started for the page
//!   (`browser.rs` `Running::made`). The default browser cannot be told so.
//! - `Host` is this address, in numbers and with its port: a name that somebody
//!   points at 127.0.0.1 is none.
//! - But for the empty page itself, it is a `POST` with this very `Origin` and a
//!   body said to be JSON, which no other site can send without asking first
//!   (CORS), and the answer to that question is no.
//! - But for the ticket's trade, it shows the page's secret in a header.
//! - It is one request on a connection, its head, body and time bounded
//!   (hub.rs `read_head`), and there are `CONNECTIONS` at once at most.
//!
//! What the browser is given is one document that may load nothing, run nothing
//! but its own script and go nowhere (`POLICY`); everything the agent wrote
//! comes after it, as JSON. Nothing of a request is logged.

use super::browser::Running;
use super::deliver::Word;
use super::pages::{Over, Pages, Refused};
use super::store::{Answer, ANSWERS_MAX};
use crate::admit::{Deadline, Slots};
use crate::hub::{read_body, read_head, Head};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

/// A browser opens six to one address.
const CONNECTIONS: usize = 16;
const HEAD_DEADLINE: Duration = Duration::from_secs(5);
const BODY_DEADLINE: Duration = Duration::from_secs(10);
const WRITE_DEADLINE: Duration = Duration::from_secs(10);
const DRAIN_DEADLINE: Duration = Duration::from_millis(200);
/// The answers as JSON, which may write a character in six.
const BODY_MAX: usize = 6 * ANSWERS_MAX + 4096;
/// The header that shows the page's secret. Its name alone makes a request one
/// that another site's page would have to ask for first.
const SECRET: &str = "x-tonarius-page";

/// The document, its style and script in it, and the policy that lets these two
/// through by their digests.
struct Document {
    /// Around where the ticket goes.
    html: [String; 2],
    policy: String,
}

static DOCUMENT: LazyLock<Document> = LazyLock::new(|| {
    // A browser reads a script with its line ends made `\n`, and digests that.
    let file = |text: &str| text.replace("\r\n", "\n");
    let (style, script) = (file(include_str!("web/page.css")), file(include_str!("web/page.js")));
    let html = file(include_str!("web/page.html")).replace("/*style*/", &style).replace("/*script*/", &script);
    let (head, rest) = html.split_once("{ticket}").expect("the document has a place for the ticket");
    let digest = |text: &str| {
        use base64::{engine::general_purpose::STANDARD, Engine};
        use sha2::{Digest, Sha256};
        STANDARD.encode(Sha256::digest(text))
    };
    let policy = format!(
        "default-src 'none'; script-src 'sha256-{}'; style-src 'sha256-{}'; connect-src 'self'; img-src blob:; \
         base-uri 'none'; form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types 'none'",
        digest(&script),
        digest(&style)
    );
    Document { html: [head.to_owned(), rest.to_owned()], policy }
});

/// The listener of one page. It is closed by hand: the thread that waits on it
/// knows nothing of the page's end.
pub(super) struct Door {
    at: SocketAddr,
    shut: Arc<AtomicBool>,
}

impl Door {
    pub fn close(&self) {
        self.shut.store(true, Ordering::Release);
        // Wakes the wait, which then finds the door shut.
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_secs(1));
    }
}

/// Lets requests in for the visit `number`. With `running`, only that
/// browser's, and the document then has the ticket in it.
pub(super) fn start(pages: Arc<Pages>, number: u64, listener: TcpListener, running: Option<Arc<Running>>) -> io::Result<Door> {
    let door = Door { at: listener.local_addr()?, shut: Arc::default() };
    let (at, shut) = (door.at, door.shut.clone());
    let serve = move || {
        let slots = Slots::new(CONNECTIONS);
        for stream in listener.incoming() {
            if shut.load(Ordering::Acquire) {
                return;
            }
            // One too many is closed unanswered, and the page tries again.
            let (Ok(stream), Some(slot)) = (stream, slots.take()) else { continue };
            let (pages, running) = (pages.clone(), running.clone());
            let _ = std::thread::Builder::new().spawn(move || {
                let _slot = slot;
                let visitor = Visitor { pages: &pages, number, at, running: running.as_deref() };
                let _ = visitor.connection(&stream);
            });
        }
    };
    std::thread::Builder::new().name("tonarius-question-door".into()).spawn(serve)?;
    Ok(door)
}

struct Visitor<'a> {
    pages: &'a Arc<Pages>,
    number: u64,
    at: SocketAddr,
    running: Option<&'a Running>,
}

enum Body {
    Nothing,
    Html(String),
    Json(Value),
    Png(Arc<Vec<u8>>),
}

type Reply = (u16, Body);

const NO: Reply = (403, Body::Nothing);

impl Visitor<'_> {
    fn connection(&self, stream: &TcpStream) -> io::Result<()> {
        // Before anything is read of it.
        if let Some(running) = self.running {
            if !running.made(stream.peer_addr()?, self.at) {
                return Ok(());
            }
        }
        let mut reader = BufReader::new(Deadline::new(stream, HEAD_DEADLINE));
        let head = read_head(&mut reader)?;
        let reply = match self.admit(&head) {
            Err(reply) => reply,
            Ok(Asked::Document) => (200, Body::Html(self.document())),
            Ok(Asked::Post) => {
                reader.get_mut().extend(BODY_DEADLINE);
                match read_body(&mut reader, &head, BODY_MAX) {
                    Ok(body) => self.post(&head, &body).unwrap_or_else(|| (400, Body::Nothing)),
                    Err(e) if e.kind() == io::ErrorKind::FileTooLarge => (413, Body::Nothing),
                    Err(e) => return Err(e),
                }
            }
        };
        answer(stream, reply);
        Ok(())
    }

    /// What may be asked at all, by the head alone.
    fn admit(&self, head: &Head) -> Result<Asked, Reply> {
        let one = |name: &str| {
            let mut all = head.headers.iter().filter(|(known, _)| known == name);
            all.next().filter(|_| all.next().is_none()).map(|(_, value)| value.as_str())
        };
        let host = self.at.to_string();
        if one("host") != Some(&host) {
            return Err(NO);
        }
        // A browser says with these where a request comes from. One that does
        // not say it is held to the rest.
        let fetched = |name: &str, fits: &[&str]| head.header(name).is_none_or(|word| fits.contains(&word));
        match (head.method.as_str(), head.path.as_str()) {
            ("GET", "/") => {
                // Gone to by nobody's link, and into no frame.
                let fits = fetched("sec-fetch-site", &["none", "same-origin"]) && fetched("sec-fetch-dest", &["document"]);
                if fits {
                    Ok(Asked::Document)
                } else {
                    Err(NO)
                }
            }
            ("GET", _) => Err((404, Body::Nothing)),
            ("POST", _) => {
                let fits = one("origin") == Some(&format!("http://{host}"))
                    && one("content-type") == Some("application/json")
                    && fetched("sec-fetch-site", &["same-origin"]);
                if fits {
                    Ok(Asked::Post)
                } else {
                    Err(NO)
                }
            }
            _ => Err((405, Body::Nothing)),
        }
    }

    fn document(&self) -> String {
        let ticket = self.running.and_then(|_| self.pages.ticket(self.number)).unwrap_or_default();
        DOCUMENT.html.join(&ticket)
    }

    /// None for a body that is not what the path takes.
    fn post(&self, head: &Head, body: &[u8]) -> Option<Reply> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Claim {
            ticket: String,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Save {
            n: u64,
            answers: Vec<Answer>,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Send {
            n: u64,
            answers: Vec<Answer>,
            name: String,
            account: String,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Look {
            seen: u64,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Picture {
            at: usize,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct About {
            send: String,
        }
        fn read<'a, T: Deserialize<'a>>(body: &'a [u8]) -> Option<T> {
            serde_json::from_slice(body).ok()
        }

        let (pages, number) = (self.pages, self.number);
        let secret = head.header(SECRET).unwrap_or_default();
        let word = |word| read::<About>(body).map(|about| pages.about_send(number, secret, &about.send, word));
        let done = match head.path.as_str() {
            "/claim" => pages.claim(number, &read::<Claim>(body)?.ticket),
            "/save" => {
                let Save { n, answers } = read(body)?;
                pages.save(number, secret, n, answers)
            }
            "/send" => {
                let Send { n, answers, name, account } = read(body)?;
                pages.send(number, secret, n, answers, (&name, &account))
            }
            "/look" => pages.look(number, secret, read::<Look>(body)?.seen),
            "/take-back" => word(Word::TakeBack)?,
            "/arrived" => word(Word::Arrived)?,
            "/not-arrived" => word(Word::NotArrived)?,
            "/picture" => {
                return Some(match pages.picture(number, secret, read::<Picture>(body)?.at) {
                    Ok(Some(png)) => (200, Body::Png(png)),
                    Ok(None) => (404, Body::Nothing),
                    Err(why) => refused(why),
                });
            }
            _ => return Some((404, Body::Nothing)),
        };
        Some(done.map_or_else(refused, |value| (200, Body::Json(value))))
    }
}

enum Asked {
    Document,
    Post,
}

fn refused(why: Refused) -> Reply {
    let over = |over: Over| (410, Body::Json(json!({ "over": over.word() })));
    match why {
        Refused::Stranger => NO,
        Refused::Over(why) => over(why),
        Refused::Late => (409, Body::Nothing),
        Refused::Unfit(why) => (422, Body::Json(json!({ "why": why }))),
        Refused::Storage => (507, Body::Nothing),
    }
}

/// Writes the answer within one deadline and closes the connection, what the
/// browser may still be sending read away first (hub.rs `answer`).
fn answer(stream: &TcpStream, (status, body): Reply) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        410 => "Gone",
        413 => "Content Too Large",
        422 => "Unprocessable Content",
        _ => "Insufficient Storage",
    };
    let json;
    let (kind, bytes): (&str, &[u8]) = match &body {
        Body::Nothing => ("text/plain", b""),
        Body::Html(html) => ("text/html; charset=utf-8", html.as_bytes()),
        Body::Json(value) => {
            json = value.to_string();
            ("application/json", json.as_bytes())
        }
        Body::Png(png) => ("image/png", png),
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
         Content-Security-Policy: {}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\n\
         Cross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Resource-Policy: same-origin\r\n\
         Permissions-Policy: camera=(), microphone=(), geolocation=(), display-capture=(), usb=(), serial=(), hid=(), payment=()\r\n\r\n",
        bytes.len(),
        DOCUMENT.policy
    );
    let mut out = Deadline::new(stream, WRITE_DEADLINE);
    let _ = out.write_all(head.as_bytes()).and_then(|()| out.write_all(bytes));
    let _ = stream.shutdown(Shutdown::Write);
    let _ = Deadline::new(stream, DRAIN_DEADLINE).take(64 * 1024).read_to_end(&mut Vec::new());
}

//! A page that is open in a browser window (pages.rs), the door it comes
//! through (serve.rs) and its answers' way into the chat (deliver.rs), with a
//! browser and a core played by the test.

use super::super::pages::{Listed, Opening, Over, Pages, Place, Refused, Way, World, READING, TICKET};
use super::super::serve::{self, Door};
use super::super::store::{Problem, Store, PAGES_DIR};
use super::*;
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tonarius_window::dto::ThemePref;
use tonarius_window::question_pages::Changed;
use tonarius_window::submission::{inert, Ask, Refusal, State, Waits};

/// The chat and its core, as the test has them.
#[derive(Default)]
pub(super) struct Chat {
    pub place: Mutex<Place>,
    pub asked: Mutex<Vec<Ask>>,
    /// What the core says, one after the other, the last from then on.
    pub says: Mutex<VecDeque<Option<State>>>,
    /// What it says to a take-back, and from then on; None where that is no
    /// other than the rest.
    pub gives_up: Mutex<Option<State>>,
    /// Held by a test, it leaves each question without its answer.
    pub slow: Mutex<()>,
    pub told: Mutex<Vec<String>>,
    /// What the window was told of its list.
    pub changed: Mutex<Vec<Changed>>,
}

struct Here(Arc<Chat>);

impl World for Here {
    fn place(&self, _: &Asker) -> Place {
        self.0.place.lock().unwrap().clone()
    }
    fn ask(&self, asker: &Asker, ask: Ask) -> Option<State> {
        if let Ask::Send { conversation, text, .. } = &ask {
            assert_eq!(*conversation, asker.conversation);
            assert!(inert(text), "{text}");
        }
        let taken_back = matches!(ask, Ask::TakeBack { .. });
        self.0.asked.lock().unwrap().push(ask);
        drop(self.0.slow.lock().unwrap());
        let mut says = self.0.says.lock().unwrap();
        if let (true, Some(word)) = (taken_back, *self.0.gives_up.lock().unwrap()) {
            *says = [Some(word)].into();
        }
        if says.len() > 1 {
            says.pop_front().unwrap()
        } else {
            says.front().copied().flatten()
        }
    }
    fn theme(&self) -> ThemePref {
        ThemePref::Dark
    }
    fn tell(&self, _: &Asker, why: &str) {
        self.0.told.lock().unwrap().push(why.into());
    }
    fn changed(&self, what: Changed) {
        self.0.changed.lock().unwrap().push(what);
    }
}

impl Chat {
    pub fn new(says: &[Option<State>]) -> Arc<Chat> {
        Arc::new(Chat {
            place: listed("Claude Code · garden").into(), says: Mutex::new(says.iter().copied().collect()), ..Chat::default()
        })
    }

    pub fn world(self: &Arc<Self>) -> Box<dyn World> {
        Box::new(Here(self.clone()))
    }

    /// What the core says from now on.
    pub fn now_says(&self, says: &[Option<State>]) {
        *self.says.lock().unwrap() = says.iter().copied().collect();
    }

    fn taken_back(&self) -> usize {
        self.asked.lock().unwrap().iter().filter(|ask| matches!(ask, Ask::TakeBack { .. })).count()
    }

    /// The names and texts of what was sent, and how often it was asked after.
    fn sent(&self) -> (Vec<(String, String)>, usize) {
        let asked = self.asked.lock().unwrap();
        let sent = asked.iter().filter_map(|ask| match ask {
            Ask::Send { submission, text, .. } => Some((submission.clone(), text.clone())),
            _ => None,
        });
        (sent.collect(), asked.iter().filter(|ask| matches!(ask, Ask::Look { .. })).count())
    }
}

fn listed(account: &str) -> Place {
    Place { name: "Green house".into(), account: account.into(), listed: Listed::Yes, up: true, ..Place::default() }
}

pub(super) fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !holds() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A page in a data folder of its own, and the pages that are open there.
pub(super) struct Garden {
    pub data: tempfile::TempDir,
    pub chat: Arc<Chat>,
    pub pages: Arc<Pages>,
    pub id: String,
}

/// One opening of it: who came, by which ticket.
struct Window {
    number: u64,
    ticket: String,
    at: SocketAddr,
    door: Door,
}

/// One that was claimed.
pub(super) struct Claimed {
    window: Window,
    secret: String,
    view: Value,
}

impl Drop for Window {
    fn drop(&mut self) {
        self.door.close();
    }
}

pub(super) fn planted(says: &[Option<State>]) -> Garden {
    planted_as(says, &page("garden-1"))
}

fn planted_as(says: &[Option<State>], page: &Submission) -> Garden {
    let data = tempfile::tempdir().unwrap();
    let id = Store::new(data.path()).keep(&local("chat-1"), page).unwrap().id;
    let chat = Chat::new(says);
    let pages = Pages::new(data.path(), chat.world());
    Garden { data, chat, pages, id }
}

impl Garden {
    /// As the default browser is let in, which nobody can tell from another.
    fn window(&self) -> Window {
        let (number, ticket) = self.pages.expect(&self.id).unwrap().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let door = serve::start(self.pages.clone(), number, listener, None).unwrap();
        Window { number, ticket, at, door }
    }

    pub fn open(&self) -> Claimed {
        let window = self.window();
        let (status, view) = window.post("/claim", "", &json!({ "ticket": window.ticket }));
        assert_eq!(status, 200);
        Claimed { secret: view["secret"].as_str().unwrap().into(), view, window }
    }

    /// The one there is: two at a time are not made for one folder.
    pub fn store(&self) -> &Store {
        &self.pages.store
    }

    pub fn folder(&self) -> std::path::PathBuf {
        self.data.path().join(PAGES_DIR).join(&self.id)
    }

    fn answers(&self) -> Vec<Answer> {
        self.store().open(&self.id).unwrap().answers
    }
}

/// The status, the head and the body of an answer; 0 where none came.
fn exchange(at: SocketAddr, request: &[u8]) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(at).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    // One that is turned away may be before all is written.
    let _ = stream.write_all(request);
    let mut all = Vec::new();
    let _ = stream.read_to_end(&mut all);
    let Some(end) = all.windows(4).position(|at| at == b"\r\n\r\n") else { return (0, String::new(), all) };
    let head = String::from_utf8(all[..end].to_vec()).unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, head, all[end + 4..].to_vec())
}

fn request(line: &str, headers: &[(&str, &str)], body: &str) -> Vec<u8> {
    let mut text = format!("{line} HTTP/1.1\r\n");
    for (name, value) in headers {
        text += &format!("{name}: {value}\r\n");
    }
    if !body.is_empty() {
        text += &format!("Content-Length: {}\r\n", body.len());
    }
    (text + "\r\n" + body).into_bytes()
}

/// As the page's script asks the door at `at`.
fn request_from(at: SocketAddr, path: &str, secret: &str, body: &Value) -> Vec<u8> {
    let (host, origin) = (at.to_string(), format!("http://{at}"));
    let headers = [("Host", host.as_str()), ("Origin", &origin), ("Content-Type", "application/json"), ("X-Tonarius-Page", secret)];
    request(&format!("POST {path}"), &headers, &body.to_string())
}

fn answered(at: SocketAddr, request: &[u8]) -> (u16, Value) {
    let (status, _, body) = exchange(at, request);
    (status, serde_json::from_slice(&body).unwrap_or_default())
}

impl Window {
    fn post(&self, path: &str, secret: &str, body: &Value) -> (u16, Value) {
        answered(self.at, &request_from(self.at, path, secret, body))
    }
}

impl Claimed {
    fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.window.post(path, &self.secret, body)
    }

    pub fn save(&self, n: u64, answers: &[Answer]) -> (u16, Value) {
        self.post("/save", &json!({ "n": n, "answers": answers }))
    }

    pub fn send(&self, n: u64, answers: &[Answer]) -> (u16, Value) {
        let to = &self.view["now"]["place"];
        self.post("/send", &json!({ "n": n, "answers": answers, "name": to["name"], "account": to["account"] }))
    }

    /// The person's word on the send that `now` shows.
    pub fn word(&self, path: &str, now: &Value) -> (u16, Value) {
        self.post(path, &json!({ "send": now["sending"]["send"] }))
    }

    /// The same for a word that settles it, and what the page is told then.
    fn settle(&self, path: &str, now: &Value) -> Value {
        assert_eq!(self.word(path, now).0, 200);
        self.told("it is settled", |now| now["sending"].is_null())
    }

    /// What the page is told once `holds` of it.
    pub fn told(&self, what: &str, holds: impl Fn(&Value) -> bool) -> Value {
        let mut seen = json!(0);
        for _ in 0..40 {
            let (status, now) = self.post("/look", &json!({ "seen": seen }));
            assert_eq!(status, 200, "{what}");
            if holds(&now) {
                return now;
            }
            seen = now["seq"].clone();
        }
        panic!("{what}");
    }
}

pub(super) fn north() -> Vec<Answer> {
    vec![answer("bed", "north", "")]
}

pub(super) fn south() -> Vec<Answer> {
    vec![answer("bed", "south", "If it rains."), answer("seeds", "", "Forty.")]
}

// ---- The door.

#[test]
fn the_document_is_given_to_who_comes_by_its_address_alone() {
    let garden = planted(&[]);
    let window = garden.window();
    let host = window.at.to_string();
    let get = |line: &str, headers: &[(&str, &str)]| exchange(window.at, &request(line, headers, "")).0;
    assert_eq!(get("GET /", &[("Host", &host)]), 200);
    assert_eq!(get("GET /", &[("Host", &host), ("Sec-Fetch-Site", "none"), ("Sec-Fetch-Dest", "document")]), 200);

    let port = window.at.port();
    for strange in
        [format!("localhost:{port}"), format!("garden.example:{port}"), "127.0.0.1".into(), format!("127.0.0.1:{port}."), String::new()]
    {
        assert_eq!(get("GET /", &[("Host", &strange)]), 403, "{strange}");
    }
    assert_eq!(get("GET /", &[]), 403);
    assert_eq!(get("GET /", &[("Host", &host), ("Host", "garden.example")]), 403);
    for (name, value) in
        [("Sec-Fetch-Site", "cross-site"), ("Sec-Fetch-Site", "same-site"), ("Sec-Fetch-Dest", "iframe"), ("Sec-Fetch-Dest", "script")]
    {
        assert_eq!(get("GET /", &[("Host", &host), (name, value)]), 403, "{value}");
    }
    for line in ["GET /claim", "GET /page.js", "GET /..%2fstate.json", "GET //", "GET /?a"] {
        assert_eq!(get(line, &[("Host", &host)]), 404, "{line}");
    }
    for line in ["OPTIONS /save", "PUT /save", "DELETE /", "HEAD /", "CONNECT /"] {
        assert_eq!(get(line, &[("Host", &host), ("Origin", "http://garden.example")]), 405, "{line}");
    }
    // Whoever reads it there is given no way in.
    let (_, _, html) = exchange(window.at, &request("GET /", &[("Host", &host)], ""));
    assert!(!String::from_utf8(html).unwrap().contains(&window.ticket));
}

/// Its script and style are let through by what they are, and nothing else
/// runs, loads or frames it.
#[test]
fn the_document_runs_its_own_script_and_nothing_else() {
    use sha2::{Digest, Sha256};
    let garden = planted(&[]);
    let window = garden.window();
    let (_, head, html) = exchange(window.at, &request("GET /", &[("Host", &window.at.to_string())], ""));
    let html = String::from_utf8(html).unwrap();
    for (tag, of) in [("script", "script-src"), ("style", "style-src")] {
        assert_eq!(html.matches(&format!("<{tag}")).count(), 1);
        let text = html.split_once(&format!("<{tag}>")).unwrap().1.split_once(&format!("</{tag}>")).unwrap().0;
        assert!(!text.contains('\r') && text.len() > 1000);
        let digest = STANDARD.encode(Sha256::digest(text));
        assert!(head.contains(&format!("{of} 'sha256-{digest}';")), "{head}");
    }
    for rule in [
        "default-src 'none'",
        "connect-src 'self'",
        "img-src blob:;",
        "base-uri 'none'",
        "form-action 'none'",
        "frame-ancestors 'none'",
        "require-trusted-types-for 'script'",
        "trusted-types 'none'",
        "\r\nX-Content-Type-Options: nosniff",
        "\r\nX-Frame-Options: DENY",
        "\r\nReferrer-Policy: no-referrer",
        "\r\nCache-Control: no-store",
        "\r\nCross-Origin-Resource-Policy: same-origin",
    ] {
        assert!(head.contains(rule), "{rule}");
    }
    for open in ["unsafe", "http:", "https:", "Access-Control", "Set-Cookie"] {
        assert!(!head.contains(open), "{open}");
    }
}

/// No site and no other program's page gets as far as a word of the page's, and
/// what they try takes nothing from who is let in.
#[test]
fn another_origins_request_is_refused_whatever_it_asks() {
    let garden = planted(&[Some(State::Sent)]);
    let here = garden.open();
    let other = garden.window();
    let (host, own) = (here.window.at.to_string(), format!("http://{}", here.window.at));
    let neighbor = format!("http://{}", other.at);
    let body = json!({ "n": 1, "answers": north(), "name": "Green house", "account": "Claude Code · garden" }).to_string();
    let secret = ("X-Tonarius-Page", here.secret.as_str());
    let json = ("Content-Type", "application/json");
    for path in ["/claim", "/save", "/send", "/look", "/picture", "/take-back", "/arrived", "/not-arrived"] {
        let wrong: [&[(&str, &str)]; 9] = [
            &[("Host", &host), json, secret],
            &[("Host", &host), ("Origin", "https://garden.example"), json, secret],
            &[("Host", &host), ("Origin", "null"), json, secret],
            &[("Host", &host), ("Origin", &neighbor), json, secret],
            &[("Host", &host), ("Origin", &own), ("Origin", "https://garden.example"), json, secret],
            &[("Host", &host), ("Origin", &own), ("Content-Type", "text/plain"), secret],
            &[("Host", &host), ("Origin", &own), secret],
            &[("Host", &host), ("Origin", &own), json, ("Sec-Fetch-Site", "cross-site"), secret],
            &[("Host", "garden.example"), ("Origin", "http://garden.example"), json, secret],
        ];
        for headers in wrong {
            let (status, head, said) = exchange(here.window.at, &request(&format!("POST {path}"), headers, &body));
            assert_eq!((status, said.len()), (403, 0), "{path} {headers:?}");
            assert!(!head.to_ascii_lowercase().contains("access-control"));
        }
        // Nor one that has everything but the secret, or another window's.
        if path != "/claim" {
            let fits = json!({ "n": 1, "answers": [], "name": "", "account": "", "seen": 0, "at": 0, "send": "" });
            let of =
                |fields: &[&str]| fields.iter().map(|field| ((*field).to_owned(), fits[*field].clone())).collect::<serde_json::Map<_, _>>();
            let body = match path {
                "/save" => of(&["n", "answers"]),
                "/send" => of(&["n", "answers", "name", "account"]),
                "/look" => of(&["seen"]),
                "/picture" => of(&["at"]),
                _ => of(&["send"]),
            };
            for secret in ["", "0", &"0".repeat(64), &other.ticket] {
                assert_eq!(here.window.post(path, secret, &body.clone().into()).0, 403, "{path}");
            }
            assert_eq!(other.post(path, &here.secret, &body.into()).0, 403, "{path} at another page's door");
        }
    }
    assert_eq!(garden.answers(), []);
    assert!(garden.chat.asked.lock().unwrap().is_empty());
    assert_eq!(here.save(1, &north()).0, 200, "the page itself goes on");
}

#[test]
fn what_is_not_what_the_page_says_is_refused() {
    let garden = planted(&[]);
    let here = garden.open();
    let long = "a".repeat(1 << 20);
    for (path, body, status) in [
        ("/save", json!({ "n": 1, "answers": [], "more": 1 }), 400),
        ("/save", json!({ "n": -1, "answers": [] }), 400),
        ("/save", json!([]), 400),
        ("/look", json!({ "seen": 0, "path": "state.json" }), 400),
        ("/picture", json!({ "at": "../state.json" }), 400),
        ("/picture", json!({ "at": 17 }), 404),
        ("/arrived", json!({}), 400),
        ("/export", json!({}), 404),
        ("/save", json!({ "n": 1, "answers": [answer("hoe", "", "No such item.")] }), 422),
        ("/save", json!({ "n": 2, "answers": [answer("bed", "west", "")] }), 422),
        ("/save", json!({ "n": 3, "answers": [answer("seeds", "", &long)] }), 413),
    ] {
        assert_eq!(here.post(path, &body).0, status, "{path} {status}");
    }
    assert_eq!(garden.answers(), []);
    let (status, said) = here.save(4, &north());
    assert_eq!((status, &said["revision"]), (200, &json!(1)));
}

#[test]
fn a_ticket_is_good_once_and_for_a_minute() {
    let garden = planted(&[]);
    let window = garden.window();
    let claim = |ticket: &str| window.post("/claim", "", &json!({ "ticket": ticket }));
    for wrong in ["", "0", &"0".repeat(64), &garden.window().ticket] {
        assert_eq!(claim(wrong).0, 403, "{wrong}");
    }
    let (status, view) = claim(&window.ticket);
    assert_eq!((status, &view["title"]), (200, &json!("The garden")));
    for _ in 0..2 {
        assert_eq!(claim(&window.ticket), (403, Value::Null), "a second time");
    }
    assert_eq!(window.post("/look", view["secret"].as_str().unwrap(), &json!({ "seen": 0 })).0, 200, "the first is still there");

    let late = garden.window();
    garden.pages.minute_over_for_test(late.number);
    assert_eq!(late.post("/claim", "", &json!({ "ticket": late.ticket })).0, 403);
    assert_eq!(garden.pages.ticket(late.number), None);
}

/// One that says nothing, one that never ends and more than there is room for
/// keep nobody else out for longer than a head may take.
#[test]
fn slow_and_endless_clients_are_let_go() {
    let garden = planted(&[]);
    let here = garden.open();
    let at = here.window.at;
    let begun = Instant::now();
    let trickle = std::thread::spawn(move || {
        let mut stream = TcpStream::connect(at).unwrap();
        let mut sent = 0;
        while stream.write_all(b"G").is_ok() && sent < 400 {
            sent += 1;
            std::thread::sleep(Duration::from_millis(50));
        }
        begun.elapsed()
    });
    let endless = std::thread::spawn(move || {
        let mut stream = TcpStream::connect(at).unwrap();
        let mut sent = 0usize;
        while stream.write_all(&[b'a'; 4096]).is_ok() && sent < 64 << 20 {
            sent += 4096;
        }
        sent
    });
    assert!(endless.join().unwrap() < 64 << 20, "a head without an end is cut off");
    // A body that is said to be large is refused before it comes.
    let origin = format!("http://{at}");
    let large = format!(
        "POST /save HTTP/1.1\r\nHost: {at}\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nContent-Length: 999999999\r\n\r\n"
    );
    assert_eq!(exchange(at, large.as_bytes()).0, 413);

    let idle: Vec<TcpStream> = (0..40).map(|_| TcpStream::connect(at).unwrap()).collect();
    until("the page is let in again", || here.post("/save", &json!({ "n": 1, "answers": north() })).0 == 200);
    assert!(begun.elapsed() < Duration::from_secs(15), "{:?}", begun.elapsed());
    drop(idle);
    assert!(trickle.join().unwrap() < Duration::from_secs(15));
}

#[test]
fn a_shut_door_is_no_listener() {
    let garden = planted(&[]);
    let window = garden.window();
    let at = window.at;
    drop(window);
    until("nobody listens", || TcpStream::connect_timeout(&at, Duration::from_millis(200)).is_err());
}

// ---- The page.

/// The agent's words come as text in JSON, and are nowhere in the document.
#[test]
fn a_hostile_pages_words_stay_words() {
    let hostile = "</script><script>alert(1)</script><img src=x onerror=alert(1)>";
    let mut rows = garden();
    rows[1] = json!(["item", "bed", format!("{hostile}\n\u{202e}javascript:alert(1)\u{2066}")]);
    rows[2] = json!(["option", "north", hostile]);
    let mut args = args(&rows);
    args["title"] = json!(format!("{hostile}\u{202e}esuoh"));
    let planted = planted_as(&[], &submission(&args));
    let here = planted.open();
    let item = &here.view["sections"][0]["items"][0];
    assert_eq!(item["question"], json!(format!("{hostile}\njavascript:alert(1)")));
    assert_eq!(item["options"][0]["label"], json!(hostile));
    assert_eq!(here.view["title"], json!(format!("{hostile}esuoh")), "nothing turns the words round it");

    let plain = self::planted(&[]);
    let document = |window: &Window| exchange(window.at, &request("GET /", &[("Host", &window.at.to_string())], "")).2;
    assert!(document(&here.window) == document(&plain.window()), "one document for every page");
}

#[test]
fn the_page_says_where_its_answers_go_and_what_was_given() {
    let garden = planted(&[]);
    garden.store().save(&garden.id, 0, south()).unwrap();
    let here = garden.open();
    let place = json!({
        "name": "Green house", "account": "Claude Code · garden", "environment": null, "listed": true, "up": true, "gone": false,
    });
    assert_eq!(here.view["now"]["place"], place);
    assert_eq!((&here.view["now"]["theme"], &here.view["now"]["revision"]), (&json!("dark"), &json!(1)));
    assert_eq!(here.view["answers"], json!(south()));
    let picture = &here.view["sections"][0]["items"][0]["pictures"][0];
    assert_eq!((&picture["at"], &picture["caption"]), (&json!(0), &json!("Both beds")));
    let (host, origin) = (here.window.at.to_string(), format!("http://{}", here.window.at));
    let headers = [("Host", host.as_str()), ("Origin", &origin), ("Content-Type", "application/json"), ("X-Tonarius-Page", &here.secret)];
    let (status, head, png) = exchange(here.window.at, &request("POST /picture", &headers, &json!({ "at": 0 }).to_string()));
    assert!(status == 200 && head.contains("Content-Type: image/png") && png.starts_with(b"\x89PNG"));

    // It moves while the page is open.
    garden.chat.place.lock().unwrap().name = "Orchard".into();
    here.told("the new name", |now| now["place"]["name"] == "Orchard");
}

/// What is acknowledged is on disk, a request that came twice is one edit, and
/// one that a newer overtook is none.
#[test]
fn edits_are_saved_in_their_order_and_once() {
    let garden = planted(&[]);
    let here = garden.open();
    let revision = |(status, now): (u16, Value)| (status, now["revision"].as_u64());
    assert_eq!(revision(here.save(1, &north())), (200, Some(1)));
    assert_eq!(garden.answers(), north());
    assert_eq!(revision(here.save(1, &north())), (200, Some(1)), "its answer was lost, and it came again");
    assert_eq!(revision(here.save(3, &south())), (200, Some(2)));
    assert_eq!(here.save(2, &north()).0, 409);
    assert_eq!(garden.answers(), south());
}

#[test]
fn a_page_opened_again_goes_on_in_the_newer_window() {
    let garden = planted(&[]);
    let first = garden.open();
    assert_eq!(first.save(1, &north()).0, 200);
    // One that only comes up takes nothing from it.
    let window = garden.window();
    assert_eq!(first.save(2, &south()).0, 200);
    drop(window);
    let second = garden.open();
    assert_eq!(second.view["answers"], json!(south()));

    let told = first.told("it is over", |now| now["over"] == "elsewhere");
    assert_eq!(told["revision"], json!(2));
    for (path, body) in
        [("/save", json!({ "n": 3, "answers": north() })), ("/picture", json!({ "at": 0 })), ("/arrived", json!({ "send": "" }))]
    {
        assert_eq!(first.post(path, &body), (410, json!({ "over": "elsewhere" })), "{path}");
    }
    assert_eq!(first.send(4, &north()).0, 410);
    assert_eq!(garden.answers(), south());
    assert!(garden.chat.asked.lock().unwrap().is_empty());
    assert_eq!(second.save(1, &north()).0, 200);
    assert_eq!(garden.answers(), north());
}

/// However far a save comes on a drive that is full, the page is told that it
/// is not saved, and the same edit sent again is.
#[test]
fn a_save_on_a_full_drive_is_said_and_made_good() {
    for steps in 0.. {
        let garden = planted(&[]);
        garden.store().save(&garden.id, 0, north()).unwrap();
        let (number, ticket) = garden.pages.expect(&garden.id).unwrap().unwrap();
        let view = garden.pages.claim(number, &ticket).unwrap();
        let secret = view["secret"].as_str().unwrap();
        let save = || garden.pages.save(number, secret, 1, south());
        let (saved, whole) = ending_after(steps, save);
        // It is saved with its file, before older ones are cleared away.
        assert!(saved.is_ok() || !whole, "{steps}");
        match saved {
            Ok(_) => assert_eq!(garden.answers(), south(), "{steps}"),
            Err(why) => {
                assert_eq!(why, Refused::Storage, "{steps}");
                let there = garden.answers();
                assert!(there == north() || there == south(), "{steps}");
            }
        }
        save().unwrap();
        assert_eq!(garden.answers(), south(), "{steps}");
        if whole {
            assert!(steps > 2, "the save went through its steps");
            return;
        }
    }
}

#[test]
fn answers_changed_or_a_page_removed_behind_its_back_end_it() {
    let garden = planted(&[]);
    let here = garden.open();
    garden.store().save(&garden.id, 0, south()).unwrap();
    assert_eq!(here.save(1, &north()), (410, json!({ "over": "changed" })));
    assert_eq!(garden.answers(), south());

    let here = garden.open();
    let unsent = garden.store().list(None).unwrap()[0].loses();
    garden.store().remove(&garden.id, unsent, false).unwrap();
    assert_eq!(here.save(1, &north()), (410, json!({ "over": "gone" })));
    assert!(matches!(garden.pages.expect(&garden.id), Err(Problem::Gone)));
}

/// By turns of this process and not by the clock, which goes on while a PC
/// sleeps.
#[test]
fn a_page_ends_once_nobody_asks_for_it() {
    let garden = planted(&[]);
    let here = garden.open();
    let (number, secret) = (here.window.number, here.secret.as_str());
    std::thread::scope(|scope| {
        let looking = scope.spawn(|| garden.pages.look(number, secret, 1));
        until("it looks", || garden.pages.looking_for_test(number) == 1);
        for _ in 0..1000 {
            assert!(garden.pages.turn(number, true));
        }
        assert_eq!(looking.join().unwrap().unwrap()["over"], Value::Null, "a page that waits is there");
    });
    for _ in 0..180 {
        assert!(garden.pages.turn(number, true));
    }
    assert!(garden.pages.look(number, secret, 0).unwrap()["over"].is_null(), "it may come back from that");
    for _ in 0..181 {
        assert!(garden.pages.turn(number, true));
    }
    assert_eq!(garden.pages.save(number, secret, 1, north()), Err(Refused::Over(Over::Left)));
    assert!((0..40).any(|_| !garden.pages.turn(number, true)), "and then it is let go");
    assert_eq!(garden.pages.save(number, secret, 2, north()), Err(Refused::Stranger));

    // The browser's end is the page's.
    let here = garden.open();
    assert!(garden.pages.turn(here.window.number, false));
    assert!(!garden.pages.turn(here.window.number, false));
}

#[test]
fn no_more_than_eight_pages_are_open_and_none_once_tonarius_goes() {
    let garden = planted(&[]);
    let here = garden.open();
    for _ in 1..8 {
        garden.pages.expect(&garden.id).unwrap().unwrap();
    }
    assert!(garden.pages.expect(&garden.id).unwrap().is_none());
    garden.pages.close();
    here.told("it says so", |now| now["over"] == "closed");
    assert_eq!(here.save(1, &north()), (410, json!({ "over": "closed" })));

    let garden = planted(&[]);
    garden.pages.close();
    assert!(garden.pages.expect(&garden.id).unwrap().is_none());
}

// ---- The way into the chat.

#[test]
fn answers_are_saved_handed_over_once_and_marked_as_sent() {
    let waits = Some(State::Waiting { why: Waits::Working });
    let garden = planted(&[waits]);
    let here = garden.open();
    let (status, now) = here.send(1, &south());
    assert_eq!((status, &now["said"], now["sending"]["send"].is_string()), (200, &Value::Null, true));
    let now_of_send = here.told("it waits", |now| now["sending"]["may"] == "takeBack")["sending"]["send"].clone();
    garden.chat.now_says(&[Some(State::GoingIn), Some(State::Sent)]);
    let now = here.told("it arrived", |now| now["said"]["how"] == "sent");
    assert_eq!((&now["sent"], &now["sending"]), (&json!({ "revision": 1, "count": 2, "items": 3 }), &Value::Null));

    let (sent, looks) = garden.chat.sent();
    let [(name, text)] = &sent[..] else { panic!("{sent:?}") };
    assert_eq!(now_of_send, *name);
    assert!(crate::uninstall::hex(name, 32) && looks >= 2);
    let id = &garden.id;
    assert_eq!(
        *text,
        format!(
            "My answers to question page {id}, revision 1:\n- bed = south; comment: If it rains.\n- seeds: Forty.\nNot answered: spade."
        )
    );
    let opened = garden.store().open(id).unwrap();
    assert_eq!((opened.sent, opened.sending), (Some((1, Some(south()))), None));

    // Once more sends nothing; a change does, and says what it replaces.
    let (_, now) = here.send(2, &south());
    assert_eq!(now["said"]["why"], "These answers were sent already.");
    garden.chat.says.lock().unwrap().extend([Some(State::Sent)]);
    here.send(3, &north());
    here.told("the second arrived", |now| now["sent"]["revision"] == 2);
    let (sent, _) = garden.chat.sent();
    assert_eq!(sent.len(), 2);
    assert!(sent[1].1.contains("They take the place of all those of revision 1.") && sent[1].0 != sent[0].0);
}

#[test]
fn nothing_goes_where_it_should_not() {
    let garden = planted(&[Some(State::Sent)]);
    let here = garden.open();
    let why = |n: u64, answers: &[Answer]| here.send(n, answers).1["said"]["why"].as_str().unwrap().to_owned();
    assert_eq!(why(1, &[]), "Nothing is answered yet.");
    garden.chat.place.lock().unwrap().up = false;
    assert_eq!(why(2, &north()), "Green house is offline. Try again when the chat is back.");
    assert_eq!(garden.answers(), north(), "saved all the same");
    *garden.chat.place.lock().unwrap() = Place { up: true, ..Place::default() };
    assert_eq!(why(3, &north()), "This chat is not in the list any more.");
    // The person pressed with another name before them.
    *garden.chat.place.lock().unwrap() = listed("Codex · garden");
    let (_, now) = here.send(4, &north());
    assert!(now["said"]["why"].as_str().unwrap().starts_with("The chat's name or account has changed."));
    assert_eq!(now["place"]["account"], "Codex · garden");
    let long = vec![answer("bed", "north", &"a".repeat(32 << 10)), answer("seeds", "", &"b".repeat(32 << 10))];
    let to = json!({ "n": 5, "answers": long, "name": "Green house", "account": "Codex · garden" });
    assert!(garden.chat.asked.lock().unwrap().is_empty());
    assert_eq!(here.post("/send", &to).1["said"], Value::Null, "with the name it has now, it goes");
}

/// The core did not say that it has it: it is asked, and not given it again,
/// in the next run neither.
#[test]
fn a_send_without_a_word_is_asked_after_and_never_made_again() {
    let garden = planted(&[None]);
    let here = garden.open();
    here.send(1, &north());
    let now = here.told("no word", |now| now["sending"]["words"].as_str().is_some_and(|words| words.contains("does not answer now")));
    assert_eq!(now["sending"]["may"], Value::Null);
    let (_, now) = here.send(2, &south());
    assert_eq!(now["said"], Value::Null, "one at a time");
    assert_eq!((garden.chat.sent().0.len(), garden.answers()), (1, south()));
    let name = garden.chat.sent().0[0].0.clone();

    // Tonarius starts anew, with no page open, and the core knows.
    let chat = Chat::new(&[Some(State::GoingIn), Some(State::Sent)]);
    let again = Pages::new(garden.data.path(), chat.world());
    again.begin();
    until("it is marked", || again.store.open(&garden.id).unwrap().sent == Some((1, Some(north()))));
    let asked = chat.asked.lock().unwrap();
    assert!(!asked.is_empty() && asked.iter().all(|ask| matches!(ask, Ask::Look { submission, .. } if *submission == name)), "{asked:?}");
    assert!(chat.told.lock().unwrap().is_empty());
}

#[test]
fn what_only_the_person_can_tell_is_asked_of_them() {
    for arrived in [true, false] {
        let garden = planted(&[Some(State::Unsure)]);
        let here = garden.open();
        here.send(1, &north());
        let now = here.told("it is asked", |now| now["sending"]["may"] == "settle" && now["sending"]["rests"] == true);
        // The chat's conversation may have it a moment later.
        assert!(garden.chat.sent().1 >= 9, "{}", garden.chat.sent().1);
        here.settle(if arrived { "/arrived" } else { "/not-arrived" }, &now);
        // The core is to type it no more before another may go.
        assert_eq!(garden.chat.taken_back() > 0, !arrived);
        let opened = garden.store().open(&garden.id).unwrap();
        assert_eq!((opened.sent.is_some(), opened.sending), (arrived, None));
        assert_eq!(garden.chat.sent().0.len(), 1, "their word alone sends nothing");
        // It goes again by a press of theirs, as a send of its own.
        if !arrived {
            garden.chat.now_says(&[Some(State::Sent)]);
            here.send(2, &north());
            here.told("it arrived", |now| now["said"]["how"] == "sent");
            let (sent, _) = garden.chat.sent();
            assert!(sent.len() == 2 && sent[0].0 != sent[1].0);
        }
        assert!(garden.chat.told.lock().unwrap().is_empty(), "the page says it");
    }
}

#[test]
fn a_send_that_ends_without_arriving_is_said_on_the_page_or_in_a_notice() {
    let refused = Some(State::Refused { why: Refusal::OtherConversation });
    let garden = planted(&[refused]);
    let here = garden.open();
    here.send(1, &north());
    let now = here.told("refused", |now| now["said"]["how"] == "not");
    assert!(now["said"]["why"].as_str().unwrap().contains("another conversation"));
    assert!(garden.chat.told.lock().unwrap().is_empty());
    assert_eq!(garden.store().open(&garden.id).unwrap().sending, None);

    let waits = Some(State::Waiting { why: Waits::Draft });
    let garden = planted(&[waits]);
    let here = garden.open();
    here.send(1, &north());
    garden.pages.turn(here.window.number, false);
    garden.chat.now_says(&[refused]);
    until("the person is told", || garden.chat.told.lock().unwrap().len() == 1);
    assert!(garden.chat.told.lock().unwrap()[0].contains("another conversation"));

    let garden = planted(&[waits]);
    *garden.chat.gives_up.lock().unwrap() = Some(State::TakenBack);
    let here = garden.open();
    here.send(1, &north());
    let now = here.told("it waits", |now| now["sending"]["may"] == "takeBack");
    here.word("/take-back", &now);
    here.told("taken back", |now| now["said"]["how"] == "takenBack");
    assert_eq!(garden.chat.taken_back(), 1);
}

// ---- The moment it comes up.

/// The browser shows its ticket, and then the page is read for it: whoever waits
/// for it waits on.
#[test]
fn a_page_that_is_still_being_read_has_not_failed_to_come() {
    let garden = planted(&[]);
    let (number, ticket) = garden.pages.expect(&garden.id).unwrap().unwrap();
    let (tell, came) = std::sync::mpsc::channel();
    let pages = garden.pages.clone();
    std::thread::spawn(move || tell.send(pages.came(number, None)));
    std::thread::scope(|scope| {
        let slow = garden.chat.place.lock().unwrap();
        let claim = scope.spawn(|| garden.pages.claim(number, &ticket));
        until("the ticket is traded", || garden.pages.ticket(number).is_none());
        assert!(came.recv_timeout(Duration::from_secs(1)).is_err(), "it is neither in nor lost");
        drop(slow);
        claim.join().unwrap().unwrap();
    });
    assert_eq!(came.recv_timeout(Duration::from_secs(20)).unwrap(), Ok(()));
}

/// Whoever waited for it has given up, or its browser is gone: the window the
/// person works in stays theirs.
#[test]
fn a_claim_that_comes_too_late_ends_no_other_window() {
    for left in [false, true] {
        let garden = planted(&[]);
        let here = garden.open();
        let (number, ticket) = garden.pages.expect(&garden.id).unwrap().unwrap();
        std::thread::scope(|scope| {
            let slow = garden.chat.place.lock().unwrap();
            let claim = scope.spawn(|| garden.pages.claim(number, &ticket));
            until("the ticket is traded", || garden.pages.ticket(number).is_none());
            if left {
                garden.pages.turn(number, false);
            } else {
                garden.pages.minute_over_for_test(number);
                assert!(garden.pages.came(number, None).is_err());
            }
            drop(slow);
            assert_eq!(claim.join().unwrap(), Err(Refused::Over(Over::Left)));
        });
        assert_eq!(here.save(1, &north()).0, 200, "the other goes on");
    }
}

/// Once it is removed, the chat may make another page that has its name: who was
/// let in to the one before does not get that.
#[test]
fn a_browser_on_its_way_to_a_removed_page_gets_no_later_one() {
    let garden = planted(&[]);
    let another = || {
        let mut other = args(&super::garden());
        other["title"] = "Another garden".into();
        assert_eq!(garden.store().keep(&local("chat-1"), &submission(&other)).unwrap().id, garden.id);
    };
    let (number, ticket) = garden.pages.expect(&garden.id).unwrap().unwrap();
    garden.pages.remove(&garden.id, None).unwrap();
    another();
    assert_eq!(garden.pages.claim(number, &ticket), Err(Refused::Over(Over::Gone)));
    let begun = Instant::now();
    assert_eq!(garden.pages.came(number, None), Err("The page was removed.".into()));
    assert!(begun.elapsed() < TICKET, "nobody waits its minute out");

    // Nor does one that was let in while the page was being removed.
    std::thread::scope(|scope| {
        let slow = garden.chat.place.lock().unwrap();
        let expected = scope.spawn(|| garden.pages.expect(&garden.id));
        std::thread::sleep(Duration::from_millis(300));
        let removed = scope.spawn(|| garden.pages.remove(&garden.id, None));
        std::thread::sleep(Duration::from_millis(300));
        drop(slow);
        removed.join().unwrap().unwrap();
        let expected = expected.join().unwrap();
        another();
        match expected {
            Ok(let_in) => {
                let (number, ticket) = let_in.unwrap();
                assert_eq!(garden.pages.claim(number, &ticket), Err(Refused::Over(Over::Gone)));
            }
            Err(why) => assert!(matches!(why, Problem::Gone), "{why:?}"),
        }
    });
}

/// A page that gives up before Tonarius does would be said to be open.
#[test]
fn a_page_waits_for_longer_than_it_may_take_to_come() {
    let script = include_str!("../web/page.js");
    let waits = script.split_once("CLAIM_WAIT = ").unwrap().1.split_once(';').unwrap().0;
    assert!(Duration::from_millis(waits.parse().unwrap()) > TICKET + READING);
}

thread_local! {
    /// What `comes` works on: a browser is handed no more than a port and a
    /// ticket.
    static COMES: RefCell<Option<(Arc<Chat>, std::path::PathBuf)>> = const { RefCell::new(None) };
    static ANSWERED: RefCell<Option<std::thread::JoinHandle<(u16, Value)>>> = const { RefCell::new(None) };
}

/// A browser that is as quick as can be, and a page that is slow to read.
fn comes(port: u16, ticket: &str) -> Result<(), String> {
    let (chat, _) = COMES.with_borrow(Clone::clone).unwrap();
    let at = SocketAddr::from(([127, 0, 0, 1], port));
    let claim = request_from(at, "/claim", "", &json!({ "ticket": ticket }));
    let (held, holds) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _slow = chat.place.lock().unwrap();
        held.send(()).unwrap();
        std::thread::sleep(Duration::from_secs(2));
    });
    holds.recv().unwrap();
    ANSWERED.set(Some(std::thread::spawn(move || answered(at, &claim))));
    Ok(())
}

/// One whose page goes while it comes up.
fn comes_too_late(port: u16, ticket: &str) -> Result<(), String> {
    let (_, page) = COMES.with_borrow(Clone::clone).unwrap();
    std::fs::remove_dir_all(page).unwrap();
    let at = SocketAddr::from(([127, 0, 0, 1], port));
    let claim = request_from(at, "/claim", "", &json!({ "ticket": ticket }));
    ANSWERED.set(Some(std::thread::spawn(move || answered(at, &claim))));
    Ok(())
}

#[test]
fn opening_a_page_waits_for_it_and_says_what_became_of_it() {
    let garden = planted(&[]);
    COMES.set(Some((garden.chat.clone(), garden.folder())));
    assert_eq!(garden.pages.open(&garden.id, &Way::Default(comes)).unwrap(), Opening::Opened);
    let (status, view) = ANSWERED.take().unwrap().join().unwrap();
    assert_eq!((status, &view["title"]), (200, &json!("The garden")));
    assert!(garden.pages.look(1, view["secret"].as_str().unwrap(), 0).is_ok(), "the page is there");

    let garden = planted(&[]);
    COMES.set(Some((garden.chat.clone(), garden.folder())));
    let opened = garden.pages.open(&garden.id, &Way::Default(comes_too_late)).unwrap();
    assert!(matches!(&opened, Opening::Failed(why) if why.starts_with("The page could not be opened: ")), "{opened:?}");
    assert_eq!(ANSWERED.take().unwrap().join().unwrap().0, 410);
    assert_eq!(garden.pages.open_for_test(), 0);
}

/// A drive that does not answer is said as what it is: the ticket was good.
#[test]
fn a_page_that_cannot_be_read_now_was_not_opened_before() {
    let garden = planted(&[]);
    let window = garden.window();
    let away = garden.data.path().join("away");
    std::fs::rename(garden.folder(), &away).unwrap();
    std::fs::write(garden.folder(), "in its place").unwrap();
    assert_eq!(window.post("/claim", "", &json!({ "ticket": window.ticket })), (507, Value::Null));
    let why = garden.pages.came(window.number, None).unwrap_err();
    assert!(why.starts_with("The page could not be opened: "), "{why}");
    std::fs::remove_file(garden.folder()).unwrap();
    std::fs::rename(away, garden.folder()).unwrap();
    garden.open();
}

#[test]
fn a_page_that_nobody_looks_after_is_closed() {
    let garden = planted(&[]);
    let (number, ticket) = garden.pages.expect(&garden.id).unwrap().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let door = serve::start(garden.pages.clone(), number, listener, None).unwrap();
    garden.pages.claim(number, &ticket).unwrap();
    let kept = garden.pages.look_after(number, None, door, |_| Err(io::Error::other("no thread")));
    assert!(kept.unwrap_err().contains("short of memory"));
    assert_eq!(garden.pages.open_for_test(), 0, "there is room for another");
    until("nobody listens", || TcpStream::connect_timeout(&at, Duration::from_millis(200)).is_err());
}

// ---- What an open page is told of.

/// It learns of it as it waits, and not by its next save.
#[test]
fn an_open_page_is_told_within_a_turn_that_it_was_removed_or_changed() {
    for (word, removed) in [("gone", true), ("changed", false)] {
        let garden = planted(&[]);
        let here = garden.open();
        assert_eq!(here.save(1, &north()).0, 200);
        let seen = here.post("/look", &json!({ "seen": 0 })).1["seq"].clone();
        std::thread::scope(|scope| {
            let looks = scope.spawn(|| (here.post("/look", &json!({ "seen": seen })).1, Instant::now()));
            until("it looks", || garden.pages.looking_for_test(here.window.number) == 1);
            let then = Instant::now();
            if removed {
                let unsent = garden.store().list(None).unwrap()[0].loses();
                garden.store().remove(&garden.id, unsent, false).unwrap();
            } else {
                garden.store().save(&garden.id, 1, south()).unwrap();
            }
            let (now, at) = looks.join().unwrap();
            assert_eq!(now["over"], word);
            assert!(at - then < Duration::from_secs(10), "{word}: {:?}", at - then);
        });
    }
}

/// A list that does not read says nothing of the chat: the place last known
/// stays, and one that never was known is not guessed.
#[test]
fn a_list_that_cannot_be_read_is_no_deleted_chat() {
    let unread = || Place { listed: Listed::Unread, up: true, ..Place::default() };
    let garden = planted(&[Some(State::Sent)]);
    let here = garden.open();
    *garden.chat.place.lock().unwrap() = unread();
    let now = here.post("/look", &json!({ "seen": 0 })).1;
    assert_eq!((&now["place"]["name"], &now["place"]["listed"]), (&json!("Green house"), &json!(true)));
    here.send(1, &north());
    here.told("it arrived", |now| now["said"]["how"] == "sent");

    let garden = planted(&[Some(State::Sent)]);
    *garden.chat.place.lock().unwrap() = unread();
    let here = garden.open();
    assert_eq!(here.view["now"]["place"]["listed"], Value::Null);
    let why = here.send(1, &north()).1["said"]["why"].clone();
    assert_eq!(why, "Tonarius cannot read its list of chats now. Try again in a moment.");
    assert!(garden.chat.asked.lock().unwrap().is_empty());
}

// ---- A word, and the send it is about.

#[test]
fn a_word_settles_the_send_it_was_shown_with_and_no_other() {
    let garden = planted(&[Some(State::Unsure)]);
    let here = garden.open();
    let asked = |now: &Value| now["sending"]["may"] == "settle";
    here.send(1, &north());
    let first = here.told("the first is asked", asked);
    here.settle("/not-arrived", &first);
    here.send(2, &south());
    let second = here.told("the second is asked", asked);
    assert_ne!(first["sending"]["send"], second["sending"]["send"]);
    let taken_back = garden.chat.taken_back();
    for word in ["/arrived", "/not-arrived", "/take-back"] {
        for (path, now) in [(word, &first), (word, &json!({ "sending": { "send": "" } }))] {
            let (status, now) = here.word(path, now);
            assert_eq!((status, &now["sending"]["send"]), (200, &second["sending"]["send"]), "{word}");
        }
    }
    assert_eq!(garden.chat.taken_back(), taken_back);
    let opened = garden.store().open(&garden.id).unwrap();
    assert!(opened.sent.is_none() && opened.sending.is_some());
    here.settle("/arrived", &second);
    assert_eq!(garden.store().open(&garden.id).unwrap().sent, Some((2, Some(south()))));
}

/// What the core said once is over stays so, though it knows nothing of it the
/// next time and the drive did not take it the first.
#[test]
fn the_cores_last_word_is_kept_until_the_drive_has_it() {
    let refused = State::Refused { why: Refusal::OtherConversation };
    for (word, how) in [(refused, "not"), (State::Sent, "sent"), (State::TakenBack, "takenBack")] {
        let garden = planted(&[Some(State::Waiting { why: Waits::Working })]);
        let here = garden.open();
        here.send(1, &north());
        here.told("it waits", |now| now["sending"]["may"] == "takeBack");
        let name = garden.chat.sent().0[0].0.clone();
        // From then on the core has no such submission, as after its restart.
        garden.chat.now_says(&[Some(State::Unknown)]);
        *garden.chat.gives_up.lock().unwrap() = Some(State::TakenBack);
        let (next, _) = ending_after(0, || garden.pages.heard(&garden.id, &name, Some(word), false));
        assert!(next.is_some(), "it is tried again: {how}");
        let now = here.told("it is over", |now| now["sending"].is_null());
        assert_eq!(now["said"]["how"], how);
        if how == "not" {
            assert!(now["said"]["why"].as_str().unwrap().contains("another conversation"));
        }
        let opened = garden.store().open(&garden.id).unwrap();
        assert_eq!((opened.sent.is_some(), opened.sending), (how == "sent", None));
        assert_eq!(garden.chat.sent().0.len(), 1);
    }
}

/// Another send has room only once the core cannot type the first any more.
#[test]
fn a_send_is_void_before_there_is_room_for_the_next() {
    let garden = planted(&[Some(State::Unknown)]);
    let here = garden.open();
    here.send(1, &north());
    let now = here.told("it is asked", |now| now["sending"]["may"] == "settle");
    // No word of the core's on that: it may hold it still.
    garden.chat.now_says(&[None]);
    let (_, now) = here.word("/not-arrived", &now);
    assert!(now["sending"]["may"].is_null() && now["sending"]["ended"] == "not", "{now}");
    assert!(now["sending"]["words"].as_str().unwrap().contains("still giving up this send"), "{now}");
    here.send(2, &south());
    assert_eq!(garden.chat.sent().0.len(), 1);
    until("it is asked again", || garden.chat.taken_back() > 2);
    garden.chat.now_says(&[Some(State::TakenBack)]);
    let now = here.told("it is void", |now| now["sending"].is_null());
    assert!(now["said"]["why"].as_str().unwrap().starts_with("These answers did not arrive."));
    // One that had arrived after all is not sent twice.
    garden.chat.now_says(&[Some(State::Unknown)]);
    here.send(3, &south());
    let now = here.told("it is asked", |now| now["sending"]["may"] == "settle");
    garden.chat.now_says(&[Some(State::Sent)]);
    assert_eq!(here.settle("/not-arrived", &now)["said"]["how"], "sent");
}

/// The person says that it did not arrive while the core is being asked, and
/// the core says that it did: one thread hears both, and the core's word holds.
#[test]
fn a_send_has_one_that_settles_it_and_its_arrival_wins() {
    let garden = planted(&[Some(State::Unsure)]);
    let here = garden.open();
    here.send(1, &north());
    let now = here.told("it is asked", |now| now["sending"]["may"] == "settle");
    std::thread::scope(|scope| {
        let slow = garden.chat.slow.lock().unwrap();
        let looks = garden.chat.sent().1;
        until("the core is asked", || garden.chat.sent().1 > looks);
        garden.chat.now_says(&[Some(State::Sent), Some(State::Unsure)]);
        let word = scope.spawn(|| here.word("/not-arrived", &now).0);
        std::thread::sleep(Duration::from_secs(1));
        let asked_beside = garden.chat.taken_back();
        drop(slow);
        assert_eq!((asked_beside, word.join().unwrap()), (0, 200));
    });
    let now = here.told("it is settled", |now| now["sending"].is_null());
    assert_eq!(now["said"]["how"], "sent");
    assert_eq!(garden.store().open(&garden.id).unwrap().sent, Some((1, Some(north()))));
}

/// Its environment was removed, and no core will ever say what became of it.
#[test]
fn a_send_to_an_environment_that_is_gone_is_the_persons_to_settle() {
    for arrived in [true, false] {
        let garden = planted(&[None]);
        let here = garden.open();
        here.send(1, &north());
        here.told("no word", |now| now["sending"]["words"].as_str().is_some_and(|words| words.contains("does not answer now")));
        {
            let mut place = garden.chat.place.lock().unwrap();
            (place.up, place.gone) = (false, true);
        }
        let now = here.told("it is asked", |now| now["sending"]["may"] == "settle");
        assert!(now["sending"]["words"].as_str().unwrap().contains("environment was removed"));
        let now = here.settle(if arrived { "/arrived" } else { "/not-arrived" }, &now);
        assert_eq!(now["said"]["how"], if arrived { "sent" } else { "not" });
        assert_eq!(garden.store().open(&garden.id).unwrap().sent.is_some(), arrived);
    }
}

//! A page in the real Edge and Chrome of a GitHub runner, started as Tonarius
//! starts them: with no window, and once with one. Nowhere else, as no browser
//! is to come up on a person's desktop.
//!
//! The browser is driven from outside by its own protocol (CDP), over two pipes
//! it is handed as it starts.

use super::super::browser;
use super::super::pages::{Opening, Pages, Through};
use super::super::store::Store;
use super::opening::{until, Chat};
use super::*;
use std::fs::File;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;
use tonarius_window::submission::{Ask, State};

fn on_github() -> bool {
    std::env::var("GITHUB_ACTIONS").is_ok_and(|on| on == "true")
}

/// A pipe, and whether the reader or the writer is what the browser is handed.
fn pipe(read_is_theirs: bool) -> (File, OwnedHandle) {
    use windows::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};
    use windows::Win32::System::Pipes::CreatePipe;
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: both are the call's to fill, and owned here from then on.
    let (read, write) = unsafe {
        CreatePipe(&mut read, &mut write, None, 1 << 20).unwrap();
        SetHandleInformation(if read_is_theirs { read } else { write }, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).unwrap();
        (OwnedHandle::from_raw_handle(read.0), OwnedHandle::from_raw_handle(write.0))
    };
    if read_is_theirs {
        (write.into(), read)
    } else {
        (read.into(), write)
    }
}

struct Driver {
    out: File,
    heard: Receiver<Value>,
    session: String,
    count: u64,
}

impl Driver {
    fn call(&mut self, method: &str, params: Value) -> Value {
        self.count += 1;
        let mut ask = json!({ "id": self.count, "method": method, "params": params });
        if !self.session.is_empty() {
            ask["sessionId"] = self.session.as_str().into();
        }
        self.out.write_all(format!("{ask}\0").as_bytes()).unwrap();
        loop {
            // `page.js` takes half of that.
            let said = self.heard.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|e| panic!("{method}: {e}"));
            if said["id"] == self.count {
                assert_eq!(said["error"], Value::Null, "{method}");
                return said["result"].clone();
            }
        }
    }

    /// Goes to the page's own tab.
    fn attach(&mut self) {
        let targets = self.call("Target.getTargets", json!({}));
        let pages: Vec<_> = targets["targetInfos"].as_array().unwrap().iter().filter(|target| target["type"] == "page").collect();
        let [page] = &pages[..] else { panic!("{targets}") };
        let attached = self.call("Target.attachToTarget", json!({ "targetId": page["targetId"], "flatten": true }));
        self.session = attached["sessionId"].as_str().unwrap().into();
    }

    fn eval(&mut self, expression: &str) -> Value {
        let said = self.call("Runtime.evaluate", json!({ "expression": expression, "returnByValue": true, "awaitPromise": true }));
        assert_eq!(said["exceptionDetails"], Value::Null, "{expression}");
        said["result"]["value"].clone()
    }

    fn key(&mut self, key: &str, code: u32, text: &str) {
        let of = |kind: &str| json!({ "type": kind, "key": key, "code": key, "windowsVirtualKeyCode": code, "text": if kind == "keyDown" { text } else { "" } });
        self.call("Input.dispatchKeyEvent", of("keyDown"));
        self.call("Input.dispatchKeyEvent", of("keyUp"));
    }

    /// The names a screen reader says of what has this role.
    fn names(&mut self, role: &str) -> Vec<String> {
        let tree = self.call("Accessibility.getFullAXTree", json!({}));
        let nodes = tree["nodes"].as_array().unwrap().iter();
        nodes
            .filter(|node| node["role"]["value"] == role && node["ignored"] == false)
            .map(|node| node["name"]["value"].as_str().unwrap_or_default().to_owned())
            .collect()
    }
}

/// A page of `garden` with hostile words, open in a browser.
struct Shown {
    data: tempfile::TempDir,
    chat: Arc<Chat>,
    pages: Arc<Pages>,
    id: String,
    driver: Driver,
    port: u16,
}

const HOSTILE: &str = "<img src=x onerror=\"window.pwned=1\"><script>window.pwned=1</script>";

/// Opens it as a click does, in the browser `found`.
fn show(found: browser::Found, headless: bool) -> Shown {
    let data = tempfile::tempdir().unwrap();
    let mut rows = garden();
    rows[1] = json!(["item", "bed", format!("Which bed comes first?\n{HOSTILE}")]);
    let id = Store::new(data.path()).keep(&local("chat-1"), &submission(&args(&rows))).unwrap().id;
    let chat = Chat::new(&[Some(State::Sent)]);
    let pages = Pages::new(data.path(), chat.world());

    let ((out, theirs_in), (mut back, theirs_out)) = (pipe(true), pipe(false));
    let (handle_in, handle_out) = (theirs_in.as_raw_handle() as usize, theirs_out.as_raw_handle() as usize);
    let extra = [
        "--remote-debugging-pipe".to_owned(),
        format!("--remote-debugging-io-pipes={handle_in},{handle_out}"),
        // The runner's user is an administrator, as whom Tonarius starts none.
        "--do-not-de-elevate".into(),
    ];
    let opened = pages.open_in(&id, &Through::Own { found, headless, extra: &extra }).unwrap();
    // The browser has its own of the two by now.
    drop((theirs_in, theirs_out));
    assert_eq!(opened, Opening::Opened);

    let (tell, heard) = channel();
    std::thread::spawn(move || {
        let (mut all, mut piece) = (Vec::new(), [0; 64 << 10]);
        while let Ok(n @ 1..) = back.read(&mut piece) {
            all.extend(&piece[..n]);
            while let Some(end) = all.iter().position(|byte| *byte == 0) {
                let said: Vec<u8> = all.drain(..=end).collect();
                let _ = tell.send(serde_json::from_slice(&said[..end]).unwrap());
            }
        }
    });
    let mut driver = Driver { out, heard, session: String::new(), count: 0 };
    driver.attach();
    until("it is drawn", || driver.eval("document.querySelectorAll('.card').length") == 3);
    let port: u16 = driver.eval("location.port").as_str().unwrap().parse().unwrap();

    // This very program is not the browser, and is told nothing.
    let mut stranger = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let _ = stranger.write_all(format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes());
    let mut said = Vec::new();
    let _ = stranger.read_to_end(&mut said);
    assert!(said.is_empty());
    Shown { data, chat, pages, id, driver, port }
}

impl Shown {
    fn answers(&self) -> Vec<Answer> {
        self.pages.store.open(&self.id).unwrap().answers
    }

    /// The browser closes, and everything of it goes by itself.
    fn close(mut self) {
        self.driver.session.clear();
        self.driver.count += 1;
        let close = json!({ "id": self.driver.count, "method": "Browser.close" });
        let _ = self.driver.out.write_all(format!("{close}\0").as_bytes());
        until("the visit ends", || self.pages.open_for_test() == 0);
        until("its door is shut", || TcpStream::connect(("127.0.0.1", self.port)).is_err());
        let left = || std::fs::read_dir(self.data.path().join(browser::PROFILES_DIR)).unwrap().count();
        until("its profile is gone", || left() == 0);
    }
}

#[test]
fn a_page_is_answered_and_sent_in_the_real_browsers() {
    if !on_github() {
        return;
    }
    let mut browsers = 0;
    for found in browser::all() {
        browsers += 1;
        let mut shown = show(found, true);
        let driver = &mut shown.driver;
        assert_eq!(driver.eval("document.title"), "Tonarius · Question page");
        assert_eq!(driver.eval("document.getElementById('chat').textContent"), "Green house");
        assert_eq!(driver.eval("document.documentElement.dataset.theme"), "dark");
        // Nothing of the agent's ran or became an element, and nothing else may.
        assert_eq!(driver.eval("document.querySelector('.more').textContent"), HOSTILE);
        assert_eq!(
            driver.eval("[window.pwned === undefined, document.scripts.length, document.querySelectorAll('img').length]"),
            json!([true, 1, 1])
        );
        let tried = "(() => { try { document.body.innerHTML = '<b>x</b>'; return 'set'; } catch (e) { return e.name; } })()";
        assert_eq!(driver.eval(tried), "TypeError");
        let abroad = format!("fetch('http://localhost:{}/', {{ mode: 'no-cors' }}).then(() => 'went', () => 'refused')", shown.port);
        assert_eq!(driver.eval(&abroad), "refused");
        // Neither the ticket nor the secret is anywhere a script finds it.
        assert_eq!(
            driver.eval("[location.href.endsWith('/'), document.body.dataset.ticket === undefined, document.cookie]"),
            json!([true, true, ""])
        );
        until("the picture", || driver.eval("document.querySelector('img').naturalWidth") == 4);

        // By the keyboard alone.
        driver.eval("document.getElementById('next').focus()");
        driver.key("Enter", 13, "\r");
        assert_eq!(driver.eval("document.activeElement.value"), "north");
        driver.key(" ", 32, " ");
        until("the option is saved", || shown.answers() == [answer("bed", "north", "")]);
        let driver = &mut shown.driver;
        driver.key("Tab", 9, "");
        assert_eq!(driver.eval("document.activeElement.tagName"), "TEXTAREA");
        driver.call("Input.insertText", json!({ "text": "If it rains. \u{5d2}\u{5df}" }));
        until("the words are saved", || shown.answers() == [answer("bed", "north", "If it rains. \u{5d2}\u{5df}")]);

        let driver = &mut shown.driver;
        for (role, name) in [
            ("radio", "The north bed"),
            ("textbox", "Comment (optional) Which bed comes first?"),
            ("textbox", "Your answer Which seeds are there?"),
            ("image", "Both beds"),
            ("button", "Send to the chat"),
            ("progressbar", "1 of 3 answered"),
        ] {
            let names = driver.names(role);
            assert!(names.iter().any(|it| it.contains(name)), "{role} {name}: {names:?}");
        }

        driver.eval("document.getElementById('send').focus()");
        driver.key("Enter", 13, "\r");
        until("it arrives", || {
            driver.eval("document.querySelector('.alert.good strong')?.textContent ?? ''") == "Answers sent to Green house"
        });
        let sent = shown.chat.asked.lock().unwrap().iter().filter(|ask| matches!(ask, Ask::Send { .. })).count();
        assert_eq!(sent, 1);

        // A page that was let go says so, and keeps what was written.
        let driver = &mut shown.driver;
        driver.eval("document.querySelectorAll('textarea')[1].focus()");
        shown.pages.close();
        until("it says so", || driver.eval("document.querySelector('.alert strong')?.textContent ?? ''") == "Tonarius was closed");
        assert_eq!(driver.eval("document.querySelectorAll('textarea')[0].readOnly"), true);
        shown.close();
    }
    assert_eq!(browsers, 2, "the runner has Edge and Chrome");
}

/// What the page does where Tonarius does not answer, a drive is full or a save
/// is slow: `page.js` beside this plays that to it, in it.
#[test]
fn the_page_loses_nothing_and_says_what_it_sent_when_things_go_wrong() {
    if !on_github() {
        return;
    }
    for found in browser::all() {
        let mut shown = show(found, true);
        assert_eq!(shown.driver.eval(include_str!("page.js")), json!([]), "what did not hold");
        shown.close();
    }
}

/// As a person gets it: a window with no tabs and no address bar.
#[test]
fn a_page_has_a_window_of_its_own() {
    if !on_github() {
        return;
    }
    for found in browser::all() {
        let mut shown = show(found, false);
        assert_eq!(shown.driver.eval("matchMedia('(display-mode: standalone)').matches"), true);
        shown.close();
    }
}

#[test]
fn a_program_of_another_signer_is_no_browser() {
    let folder = tempfile::tempdir().unwrap();
    let unsigned = folder.path().join("msedge.exe");
    std::fs::write(&unsigned, b"MZ").unwrap();
    assert!(browser::checked(unsigned, "Microsoft Corporation").is_none());
    assert!(browser::checked(folder.path().join("none.exe"), "Microsoft Corporation").is_none());
    for found in browser::all() {
        let program = found.program.clone();
        assert!(program.is_absolute());
        // Held from the check to the start: nobody puts another in its place.
        assert!(std::fs::OpenOptions::new().write(true).open(&program).is_err());
        assert!(browser::checked(program, "Another Vendor").is_none());
    }
}

#[test]
fn what_an_ended_run_left_goes_and_what_is_in_use_stays() {
    use crate::held::Dir;
    let data = tempfile::tempdir().unwrap();
    browser::sweep(data.path());
    assert!(!data.path().join(browser::PROFILES_DIR).exists(), "a look makes no folder");
    let profiles = Dir::open_followed(data.path()).unwrap().own_child_dir(browser::PROFILES_DIR).unwrap();
    let (left, used) = ("0f".repeat(16), "a0".repeat(16));
    let at = |name: &str| data.path().join(browser::PROFILES_DIR).join(name);
    for name in [left.as_str(), &used, "notes"] {
        std::fs::create_dir_all(at(name).join("Default")).unwrap();
        std::fs::write(at(name).join("Default").join("Cookies"), "x").unwrap();
    }
    use std::os::windows::fs::OpenOptionsExt;
    let open = std::fs::OpenOptions::new().read(true).share_mode(0).open(at(&used).join("Default").join("Cookies")).unwrap();
    browser::sweep(data.path());
    assert!(!at(&left).exists() && at("notes").join("Default").join("Cookies").exists());
    assert!(at(&used).join("Default").join("Cookies").exists());
    drop(open);
    browser::sweep(data.path());
    assert_eq!(profiles.entries().unwrap().len(), 1, "a folder of another name is nobody's here");
}

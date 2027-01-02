//! Windows' own keys at a real window, a terminal of it with the keyboard:
//! Alt+F4 and Alt+Space go on to Windows, which closes the window or opens its
//! menu on them (`keys::is_systems`). A key the window takes is never
//! dispatched to its procedure, so one that comes there is Windows'. Of
//! Alt+Space the command for the menu is seen too; of Alt+F4 Windows makes the
//! one that closes only in an active window, which this one never is. The
//! window is off every display, Alt is held in this thread's own key state, the
//! keys are messages to this window alone, and Alt+F4 and the command are noted
//! and kept from Windows: nothing closes, no menu opens.

use crate::demo::{self, FakeHost};
use crate::dto::{CoreState, LinkState};
use crate::host::{cmd, mailbox};
use crate::{offscreen, root};
use gpui::{AnyWindowHandle, App, AppContext, AsyncApp, WindowBounds, WindowOptions, px, size};
use gpui_component::Root;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState, VK_F4, VK_F5, VK_MENU, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GWLP_WNDPROC, PostMessageW, SC_KEYMENU, SetWindowLongPtrW, WM_SYSCOMMAND, WM_SYSKEYDOWN, WNDPROC,
};

thread_local! {
    static BEFORE: Cell<isize> = const { Cell::new(0) };
    static SEEN: RefCell<Vec<Seen>> = const { RefCell::new(Vec::new()) };
}

#[derive(Debug, PartialEq)]
enum Seen {
    /// A key with Alt that nothing in the window took, by its virtual key.
    Key(u16),
    /// A system command and its parameter.
    Command(u32, isize),
}

/// The window's procedure, but for Alt+F4 and the system commands, which are
/// only noted.
unsafe extern "system" fn noting(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let seen = match msg {
        WM_SYSKEYDOWN => Some(Seen::Key(wparam.0 as u16)),
        // The low four bits are Windows' own.
        WM_SYSCOMMAND => Some(Seen::Command(wparam.0 as u32 & 0xfff0, lparam.0)),
        _ => None,
    };
    let kept = matches!(seen, Some(Seen::Command(..))) || seen == Some(Seen::Key(VK_F4.0));
    SEEN.with_borrow_mut(|s| s.extend(seen));
    if kept {
        return LRESULT(0);
    }
    // SAFETY: the procedure this one took the place of, as Windows gave it.
    unsafe { CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(BEFORE.get()), hwnd, msg, wparam, lparam) }
}

/// Alt with the key `vk` of scan code `scan`, and what came of it to Windows.
async fn alt_with(hwnd: HWND, vk: u16, scan: isize, cx: &mut AsyncApp) -> Vec<Seen> {
    SEEN.take();
    let mut before = [0u8; 256];
    // SAFETY: this thread's own key state, which no other window reads.
    unsafe { GetKeyboardState(&mut before) }.unwrap();
    let mut held = before;
    held[usize::from(VK_MENU.0)] = 0x80;
    // SAFETY: as above; then a message to this thread's own window. Bit 29
    // says that Alt is down.
    unsafe {
        SetKeyboardState(&held).unwrap();
        PostMessageW(Some(hwnd), WM_SYSKEYDOWN, WPARAM(usize::from(vk)), LPARAM(1 | scan << 16 | 1 << 29)).unwrap();
    }
    cx.background_executor().timer(Duration::from_millis(300)).await;
    // SAFETY: as above.
    unsafe { SetKeyboardState(&before) }.unwrap();
    SEEN.take()
}

#[test]
fn alt_f4_and_alt_space_are_windows_own_with_a_terminal_focused() {
    gpui_platform_windows::set_unattended_windows(true);
    let host = FakeHost::new();
    host.answer(cmd::CORE_STATE, {
        let up = CoreState { state: LinkState::Up, core: Some(demo::core()), error: None, revision: 1, ..Default::default() };
        serde_json::to_value(up).unwrap()
    });
    host.answer(cmd::WINDOW_STATE, demo::kept(&demo::chats_state(1, true)));
    host.answer(cmd::LIST_ACCOUNTS, demo::accounts());
    host.answer(cmd::SESSIONS_META, json!([]));
    host.answer(cmd::ENSURE_CLAUDE_SESSION, demo::attached("", 1));
    host.answer(cmd::ENSURE_CODEX_SESSION, demo::attached("", 1));
    let result = Rc::new(RefCell::new(None));
    let (told, asked) = (result.clone(), host.clone());
    gpui_platform::application().run(move |cx: &mut App| {
        cx.spawn(async move |cx| {
            let pressed = press(asked, cx).await;
            *told.borrow_mut() = Some(pressed);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    let (f4, space, f5) = result.take().expect("the keys were pressed");
    assert_eq!(f4, [Seen::Key(VK_F4.0)], "Alt+F4 is Windows'");
    assert_eq!(space, [Seen::Key(VK_SPACE.0), Seen::Command(SC_KEYMENU, isize::from(b' '))], "Alt+Space opens the window's menu");
    assert_eq!(f5, [], "another key with Alt is the CLI's");
    let typed: Vec<_> = host.sends_of(cmd::WRITE_SESSION).iter().map(|a| a["data"].as_str().unwrap().to_owned()).collect();
    assert_eq!(typed, ["\x1b[15;3~"], "and the only one it gets");
}

async fn press(host: Arc<FakeHost>, cx: &mut AsyncApp) -> (Vec<Seen>, Vec<Seen>, Vec<Seen>) {
    let (_mailbox, inbox) = mailbox();
    let made = Rc::new(RefCell::new(None));
    let view_of = made.clone();
    let window = cx.update(|cx| {
        let models = crate::start(host, inbox, crate::ThemePref::Light, cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(offscreen::bounds(size(px(1000.), px(620.)), cx))),
            focus: false,
            show: true,
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| root::TonariusWindow::new(models, window, cx));
            *view_of.borrow_mut() = Some(view.clone());
            cx.new(|cx| Root::new(view, window, cx))
        })
    });
    let window: AnyWindowHandle = window.await.expect("the window opens").into();
    let view = made.take().expect("the view was made");
    cx.background_executor().timer(Duration::from_millis(500)).await;
    let hwnd = window
        .update(cx, |_, window, cx| {
            let board = view.read(cx).board.clone();
            board.update(cx, |b, cx| b.focus_chat("c-parser", window, cx));
            assert!(board.read(cx).terminal_has_keyboard(window, cx), "the terminal has the keyboard");
            crate::desktop::hwnd(window).expect("a window of Windows")
        })
        .unwrap();
    // SAFETY: this thread's own window, whose procedure is called on from
    // `noting` for all but what it keeps.
    BEFORE.set(unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, noting as *const () as isize) });
    let f4 = alt_with(hwnd, VK_F4.0, 0x3e, cx).await;
    let space = alt_with(hwnd, VK_SPACE.0, 0x39, cx).await;
    let f5 = alt_with(hwnd, VK_F5.0, 0x3f, cx).await;
    (f4, space, f5)
}

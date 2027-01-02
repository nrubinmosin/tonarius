//! The next key pressed, caught for the page before anything else in the
//! window hears of it: an interceptor runs ahead of every binding and
//! listener. gpui runs all the interceptors there are, whatever one before
//! has taken, so the one that acts on keys itself asks `listening` first
//! (keys.rs `digit_row`).

use super::stroke::{Chord, Stroke};
use crate::keys;
use gpui::{App, FocusHandle, Global, KeyUpEvent, Keystroke, Subscription, Window};
use std::rc::{Rc, Weak};

/// The `Listen` there is, if any: it goes with it, however that goes.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
struct Listening(Weak<()>);

impl Global for Listening {}

/// Whether the page has the keys now.
#[cfg(any(windows, test))]
pub(crate) fn listening(cx: &App) -> bool {
    cx.try_global::<Listening>().is_some_and(|l| l.0.strong_count() > 0)
}

/// From Press a key… until the key caught is up again: its repeats are no
/// press of anything either.
pub(super) struct Listen {
    _here: Rc<()>,
    _keys: Subscription,
    /// Has the keyboard while it listens, and Cancel, which Tab goes to.
    pub ear: FocusHandle,
    pub cancel: FocusHandle,
    /// The first key of a chord, its second awaited.
    pub first: Option<Stroke>,
    /// The key that is down, by its name.
    down: Option<String>,
    /// It has what it was for, or was ended, and only waits for `down`.
    pub over: bool,
}

/// A key caught that is still down as the page goes, closed by the mouse: kept
/// from the window until it is up, as the page would have.
struct Kept {
    key: String,
    _here: Rc<()>,
    _keys: Subscription,
}

impl Global for Kept {}

/// A key let go of anywhere in the window (root.rs).
pub(crate) fn let_go(event: &KeyUpEvent, cx: &mut App) {
    if cx.try_global::<Kept>().is_some_and(|kept| kept.key == event.keystroke.key) {
        cx.remove_global::<Kept>();
    }
}

/// What a key came to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Heard {
    /// Nothing of the page's: it goes where it would have gone.
    Not,
    /// Taken, and nothing came of it.
    Nothing,
    /// The first of a chord, maybe.
    First(Chord),
    Caught(Chord),
    /// Esc, or Cancel by the keyboard.
    End,
}

impl Listen {
    pub fn new(keys: Subscription, ear: FocusHandle, cancel: FocusHandle, cx: &mut App) -> Listen {
        let here = Rc::new(());
        cx.set_global(Listening(Rc::downgrade(&here)));
        Listen { _here: here, _keys: keys, ear, cancel, first: None, down: None, over: false }
    }

    /// `begins`: whether a chord anyone knows begins with the key.
    pub fn hear(&mut self, ks: &Keystroke, begins: impl Fn(&Stroke) -> bool, window: &mut Window, cx: &mut App) -> Heard {
        if self.down.as_deref() == Some(ks.key.as_str()) {
            return Heard::Nothing;
        }
        if self.over || !self.has_keyboard(window) || keys::is_systems(ks) {
            return Heard::Not;
        }
        self.down = Some(ks.key.clone());
        let m = &ks.modifiers;
        let plain = !(m.control || m.alt || m.platform || m.function);
        let on_cancel = self.cancel.is_focused(window);
        match ks.key.as_str() {
            "tab" if plain => {
                let to = if on_cancel { &self.ear } else { &self.cancel };
                to.focus(window, cx);
                return Heard::Nothing;
            }
            "escape" if plain && !m.shift => return Heard::End,
            "enter" | "space" if plain && on_cancel => return Heard::End,
            _ => {}
        }
        let stroke = pressed(ks);
        match self.first.take() {
            Some(first) => Heard::Caught(vec![first, stroke]),
            None if begins(&stroke) => {
                self.first = Some(stroke.clone());
                Heard::First(vec![stroke])
            }
            None => Heard::Caught(vec![stroke]),
        }
    }

    /// The page is gone.
    pub fn outlived(self, cx: &mut App) {
        let Some(key) = self.down else { return };
        let keys = cx.intercept_keystrokes(|event, _, cx| {
            if cx.try_global::<Kept>().is_some_and(|kept| kept.key == event.keystroke.key) {
                cx.stop_propagation();
            } else if cx.has_global::<Kept>() {
                // Only the last key pressed repeats: this one's end went by unseen.
                cx.remove_global::<Kept>();
            }
        });
        cx.set_global(Kept { key, _here: self._here, _keys: keys });
    }

    pub fn up(&mut self, event: &KeyUpEvent) {
        if self.down.as_deref() == Some(event.keystroke.key.as_str()) {
            self.down = None;
        }
    }

    /// Nothing is left to keep from the window.
    pub fn done(&self) -> bool {
        self.over && self.down.is_none()
    }

    pub fn has_keyboard(&self, window: &Window) -> bool {
        self.ear.is_focused(window) || self.cancel.is_focused(window)
    }
}

/// A digit is the key pressed, on any layout, as the window takes it.
fn pressed(ks: &Keystroke) -> Stroke {
    #[cfg(windows)]
    if let Some(digit) = keys::digit_key(ks, keys::key_is_down, keys::key_names) {
        return of_digit(digit);
    }
    Stroke::pressed(ks)
}

#[cfg(any(windows, test))]
pub(super) fn of_digit(digit: keys::DigitKey) -> Stroke {
    Stroke::of(&match digit {
        keys::DigitKey::Pane(n) => format!("ctrl-{n}"),
        keys::DigitKey::Layout(n) => format!("ctrl-shift-{n}"),
        keys::DigitKey::Peek(n) => format!("alt-{n}"),
        keys::DigitKey::ResetScale => "ctrl-0".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::mine::mine;
    use super::*;
    use crate::keys::DigitKey::{Layout, Pane, Peek, ResetScale};

    #[test]
    fn a_digit_by_its_key_is_the_one_of_its_row() {
        let rows = mine();
        for (digit, does) in
            [(Pane(2), "Move to that pane"), (Peek(3), "Peek at"), (Layout(4), "Set how many"), (ResetScale, "Put the size back")]
        {
            // Only Windows asks; macOS has other keys for two of them.
            if cfg!(target_os = "macos") && matches!(digit, Layout(_) | ResetScale) {
                continue;
            }
            let stroke = of_digit(digit);
            assert!(rows.iter().any(|row| row.does.starts_with(does) && row.keys.contains(&stroke)), "{digit:?}");
        }
    }
}

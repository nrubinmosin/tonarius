//! One clipboard write from a local gesture. Frame raw live OSC before the
//! terminal's general OSC cap can turn a cut sequence into valid-looking text.
//!
//! A write that answers a gesture and is not taken is told of once, by a
//! reason in Tonarius's own words (`Refusal`). One that answers none is not.

use crate::kit::text::{class, is_in, unsafe_text};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use regex_syntax::hir::ClassUnicode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

pub(super) const COPY_WINDOW: Duration = Duration::from_millis(250);
/// How long after the gesture a write is still its answer, come too late to be
/// taken. One after that is the guest's own.
const LATE_WINDOW: Duration = Duration::from_secs(2);
const FOCUS_FRESHNESS: Duration = Duration::from_millis(25);
const DECODED_MAX: usize = 100_000;
const ENCODED_MAX: usize = DECODED_MAX.div_ceil(3) * 4;
const SELECT_CLIPBOARD: &[u8] = b"52;c;";

/// Why a copy the person asked for did not reach the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    TooLong,
    Hidden,
    /// Not Base64, not UTF-8, cut short or empty.
    Unreadable,
    Late,
    /// A copy key with no selection seen before it.
    NoSelection,
    /// Other input or the loss of the keyboard took the grant back.
    Overtaken,
    /// Other output spent the grant, or an escape was open at the gesture.
    Mixed,
    /// The window could not vouch for the focus at the write.
    Unsure,
    /// The answer came in time, and the write could not be made in time.
    Slow,
    /// The system's clipboard failed.
    Clipboard,
    /// A key that copies Tonarius's own selections, pressed over one of the CLI's.
    OtherKey,
}

impl Refusal {
    /// Why, as the pane's strip says it: nothing of it comes from the guest.
    pub(super) fn said(self) -> &'static str {
        match self {
            Self::TooLong => "the text is over Tonarius's limit of 100,000 bytes. Copy it in parts.",
            Self::Hidden => "the text has hidden characters, which could change what you paste.",
            Self::Unreadable => "the chat sent no text Tonarius can read. Shift+drag copies the rows as you see them.",
            Self::Late => "the chat answered too late. Select again, then press Ctrl+C.",
            Self::NoSelection => "Tonarius takes a chat's copy only straight after a selection. Drag to select, then press the key again.",
            Self::Overtaken => "the pane got other input or lost the keyboard before the copy was done. Select again, then press Ctrl+C.",
            Self::Mixed => "other output of the chat got in between. Select again, then press Ctrl+C.",
            Self::Unsure => "Tonarius could not tell that the pane still had the keyboard. Select again, then press Ctrl+C.",
            Self::Slow => {
                "Tonarius could not write to the clipboard in time. Another program may have been using it. Select again, then press Ctrl+C."
            }
            Self::Clipboard => "the clipboard did not take the text. Another program may be using it. Select again, then press Ctrl+C.",
            Self::OtherKey => "the chat made this selection itself. Press Ctrl+C to copy it.",
        }
    }
}

/// What came of a gesture.
pub(super) enum Outcome {
    Copy(Permit, String),
    Refused(Refusal),
}

#[derive(Clone)]
pub(crate) struct Permit {
    until: Instant,
    valid: Arc<AtomicBool>,
}

impl Permit {
    pub(super) fn valid_at(&self, now: Instant) -> bool {
        now < self.until && self.valid.load(Ordering::Acquire)
    }

    pub(super) fn remaining(&self) -> Duration {
        self.until.saturating_duration_since(Instant::now())
    }

    /// Nothing the person did since has taken it back.
    pub(super) fn stands(&self) -> bool {
        self.valid.load(Ordering::Acquire)
    }

    /// Why the write this permit was for was stopped: its text had come in
    /// time. `waited`: the focus had been vouched for, too long before the
    /// clipboard was there to write to.
    pub(super) fn stopped(&self, waited: bool, now: Instant) -> Refusal {
        if !self.stands() {
            Refusal::Overtaken
        } else if waited || now >= self.until {
            Refusal::Slow
        } else {
            Refusal::Unsure
        }
    }

    pub(super) fn can_publish(&self, observed: Instant, now: Instant) -> bool {
        self.valid_at(now) && now.saturating_duration_since(observed) < FOCUS_FRESHNESS
    }
}

#[derive(Default)]
pub(super) struct CopyInput {
    permit: Option<Permit>,
    armed: bool,
    owed: Option<Owed>,
    scan: Scan,
}

/// A gesture whose outcome is not told yet: until when a write is taken for
/// its answer, and why one that finds no grant is refused.
#[derive(Clone, Copy)]
struct Owed {
    until: Instant,
    why: Refusal,
}

impl CopyInput {
    pub(super) fn arm(&mut self, now: Instant) {
        self.forget();
        self.owed = Some(Owed { until: now + LATE_WINDOW, why: Refusal::Mixed });
        if matches!(self.scan, Scan::Ground) {
            self.permit = Some(Permit { until: now + COPY_WINDOW, valid: Arc::new(AtomicBool::new(true)) });
            self.armed = true;
        }
    }

    /// A copy key that opens no grant: a write that answers it is refused and
    /// told of.
    pub(super) fn watch(&mut self, now: Instant) {
        self.forget();
        self.owed = Some(Owed { until: now + COPY_WINDOW, why: Refusal::NoSelection });
    }

    /// Takes the grant back. An answer that still comes is refused and told of.
    pub(super) fn cancel(&mut self) {
        self.armed = false;
        if let Some(permit) = self.permit.take() {
            permit.valid.store(false, Ordering::Release);
            if let Some(owed) = &mut self.owed {
                owed.why = Refusal::Overtaken;
            }
        }
        if let Scan::Osc { payload: payload @ Payload::Data(_), .. } = &mut self.scan {
            *payload = Payload::Refused(Refusal::Overtaken);
        }
    }

    /// Takes the grant back and the gesture with it: the stream broke, or
    /// another gesture follows, and no write can be told to answer this one.
    pub(super) fn forget(&mut self) {
        self.cancel();
        self.owed = None;
        if let Scan::Osc { payload, .. } = &mut self.scan {
            *payload = Payload::Ignore;
        }
    }

    pub(super) fn reset(&mut self) {
        self.forget();
        self.scan = Scan::Ground;
    }

    /// Keep framing across the replay boundary without admitting an offer.
    pub(super) fn replay(&mut self, bytes: &[u8]) {
        self.forget();
        for &byte in bytes {
            let _ = self.scan.step(byte, &mut self.armed, false);
        }
    }

    /// The outcome of the last gesture, told once: by the first write since.
    pub(super) fn receive(&mut self, bytes: &[u8], now: Instant) -> Option<Outcome> {
        if self.owed.is_some_and(|owed| now >= owed.until) {
            self.forget();
        }
        if self.armed && !self.permit.as_ref().is_some_and(|permit| permit.valid_at(now)) {
            self.cancel();
            if let Some(owed) = &mut self.owed {
                owed.why = Refusal::Late;
            }
            if let Scan::Osc { payload: payload @ Payload::Refused(_), .. } = &mut self.scan {
                *payload = Payload::Refused(Refusal::Late);
            }
        }
        let mut outcome = None;
        for &byte in bytes {
            let Some(write) = self.scan.step(byte, &mut self.armed, self.owed.is_some()) else { continue };
            let Some(owed) = self.owed.take() else { continue };
            let granted = std::mem::take(&mut self.armed);
            outcome = Some(match (write, self.permit.clone().filter(|_| granted)) {
                (Write::Refused(why), _) => Outcome::Refused(why),
                (Write::Data(data), Some(permit)) => match decode(&data) {
                    Ok(text) => Outcome::Copy(permit, text),
                    Err(why) => Outcome::Refused(why),
                },
                (Write::Data(_) | Write::Ungranted, _) => Outcome::Refused(owed.why),
            });
        }
        outcome
    }
}

/// A clipboard write that came to its end.
enum Write {
    Data(Vec<u8>),
    Refused(Refusal),
    Ungranted,
}

#[derive(Default)]
enum Scan {
    #[default]
    Ground,
    Escape,
    Csi,
    Intermediate,
    ControlString {
        escaped: bool,
    },
    Osc {
        escaped: bool,
        payload: Payload,
    },
}

enum Payload {
    Header(usize),
    Data(Vec<u8>),
    /// A write under the grant, refused before its end.
    Refused(Refusal),
    /// A write that answers a gesture with no grant left.
    Ungranted,
    Ignore,
}

impl Payload {
    fn write(self) -> Option<Write> {
        match self {
            Self::Data(bytes) => Some(Write::Data(bytes)),
            Self::Refused(why) => Some(Write::Refused(why)),
            Self::Ungranted => Some(Write::Ungranted),
            Self::Header(_) | Self::Ignore => None,
        }
    }

    /// The sequence broke: what it wrote is not taken.
    fn spoil(&mut self) {
        match self {
            Self::Data(_) => *self = Self::Refused(Refusal::Unreadable),
            Self::Header(_) => *self = Self::Ignore,
            Self::Refused(_) | Self::Ungranted | Self::Ignore => {}
        }
    }
}

impl Scan {
    /// One byte of the stream, and the clipboard write it ends. Writes are
    /// followed only while a gesture is `owed` its outcome.
    fn step(&mut self, byte: u8, armed: &mut bool, owed: bool) -> Option<Write> {
        match self {
            Self::Escape if byte == b']' => {
                *self = Self::Osc { escaped: false, payload: if owed { Payload::Header(0) } else { Payload::Ignore } };
            }
            Self::Escape if byte == b'[' => *self = Self::Csi,
            Self::Escape if matches!(byte, b'P' | b'X' | b'^' | b'_') => *self = Self::ControlString { escaped: false },
            Self::Escape if matches!(byte, 0x20..=0x2f) => *self = Self::Intermediate,
            Self::Ground | Self::Escape => *self = if byte == 0x1b { Self::Escape } else { Self::Ground },
            Self::Csi if matches!(byte, 0x40..=0x7e) => *self = Self::Ground,
            Self::Intermediate if matches!(byte, 0x30..=0x7e) => *self = Self::Ground,
            Self::Csi | Self::Intermediate => {
                if matches!(byte, 0x18 | 0x1a) {
                    *self = Self::Ground;
                } else if byte == 0x1b {
                    // An interrupted escape cannot authorize an embedded OSC.
                    *armed = false;
                    *self = Self::Escape;
                }
            }
            Self::ControlString { escaped } => {
                if (*escaped && byte == b'\\') || matches!(byte, 0x18 | 0x1a) {
                    *self = Self::Ground;
                } else {
                    *escaped = byte == 0x1b;
                }
            }
            Self::Osc { escaped, payload } => {
                if (*escaped && byte == b'\\') || (!*escaped && byte == 7) {
                    let finished = std::mem::replace(payload, Payload::Ignore);
                    *self = Self::Ground;
                    if matches!(finished, Payload::Header(n) if n >= 2) {
                        *armed = false;
                    }
                    return finished.write();
                } else if *escaped || (byte.is_ascii_control() && byte != 0x1b) {
                    // An embedded ESC never begins another OSC here. BEL
                    // after an invalid ESC ends the rejected outer OSC.
                    *armed = false;
                    payload.spoil();
                    *escaped = byte == 0x1b;
                    if byte == 7 || matches!(byte, 0x18 | 0x1a) {
                        let finished = std::mem::replace(payload, Payload::Ignore);
                        *self = Self::Ground;
                        return finished.write();
                    }
                } else if byte == 0x1b {
                    *escaped = true;
                } else {
                    payload.push(byte, armed);
                }
            }
        }
        None
    }
}

impl Payload {
    fn push(&mut self, byte: u8, armed: &mut bool) {
        match self {
            Self::Header(n) if byte == SELECT_CLIPBOARD[*n] => {
                *n += 1;
                if *n == SELECT_CLIPBOARD.len() {
                    *self = if *armed { Self::Data(Vec::new()) } else { Self::Ungranted };
                }
            }
            Self::Header(n) => {
                if *n >= 2 {
                    *armed = false;
                }
                *self = Self::Ignore;
            }
            Self::Data(bytes)
                if *armed && bytes.len() < ENCODED_MAX && (byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=')) =>
            {
                bytes.push(byte);
            }
            // Keep framing the open OSC after dropping its payload.
            Self::Data(bytes) => {
                *armed = false;
                *self = match byte {
                    // A question, not a write: it only spends the grant.
                    b'?' if bytes.is_empty() => Self::Ignore,
                    _ if bytes.len() >= ENCODED_MAX => Self::Refused(Refusal::TooLong),
                    _ => Self::Refused(Refusal::Unreadable),
                };
            }
            Self::Ungranted if byte == b'?' => *self = Self::Ignore,
            Self::Refused(_) | Self::Ungranted | Self::Ignore => {}
        }
    }
}

fn decode(encoded: &[u8]) -> Result<String, Refusal> {
    let bytes = STANDARD.decode(encoded).map_err(|_| Refusal::Unreadable)?;
    if bytes.len() > DECODED_MAX {
        return Err(Refusal::TooLong);
    }
    let text = String::from_utf8(bytes).map_err(|_| Refusal::Unreadable)?.replace("\r\n", "\n");
    if hides(&text) {
        return Err(Refusal::Hidden);
    }
    let text = text.strip_suffix('\n').map(str::to_owned).unwrap_or(text);
    if text.is_empty() { Err(Refusal::Unreadable) } else { Ok(text) }
}

/// The text has a control or a character no reader sees, but for those that
/// belong to a sign that is seen: the joiner between two emoji, one selector
/// after what it selects a form of, and the tags of a flag. What may pass and
/// still not be seen, a soft hyphen say, `summary` spells out.
fn hides(text: &str) -> bool {
    let (mut at, mut before) = (0, None);
    while let Some(c) = text[at..].chars().next() {
        let after = at + c.len_utf8();
        let passes = match c {
            '\u{200d}' => joins_emoji(&text[..at], &text[after..]),
            '\u{fe00}'..='\u{fe0f}' => before.is_some_and(seen),
            '\u{e0100}'..='\u{e01ef}' => before.is_some_and(ideograph),
            '\u{180b}'..='\u{180d}' | '\u{180f}' => before.is_some_and(mongolian),
            _ => !refused(c),
        };
        if !passes {
            return true;
        }
        before = Some(c);
        at = after + if c == '\u{1f3f4}' { flag_tags(&text[after..]) } else { 0 };
    }
    false
}

/// Unicode's default ignorable characters but the soft hyphen, the line and
/// paragraph separators, the interlinear marks, and every control but tab and
/// line feed.
fn refused(c: char) -> bool {
    c.is_control() && !matches!(c, '\t' | '\n')
        || matches!(c, '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}')
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}')
        || matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}')
        || matches!(c, '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// A character that shows something a selector can change.
fn seen(c: char) -> bool {
    static BLANK: LazyLock<ClassUnicode> =
        LazyLock::new(|| class(r"[\p{Cc}\p{Cf}\p{Zs}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}\x{2800}]"));
    !is_in(&BLANK, c) && !blank_sign(c)
}

/// Signs and letters that are blank by design: the object replacement, blank
/// and mirrored hieroglyphs, Khitan's filler and music's null notehead.
fn blank_sign(c: char) -> bool {
    matches!(c, '\u{fffc}' | '\u{13440}'..='\u{13442}' | '\u{16fe4}' | '\u{1d159}')
}

fn ideograph(c: char) -> bool {
    static IDEOGRAPHS: LazyLock<ClassUnicode> = LazyLock::new(|| class(r"[\p{Unified_Ideograph}]"));
    is_in(&IDEOGRAPHS, c)
}

fn mongolian(c: char) -> bool {
    matches!(c, '\u{1820}'..='\u{1878}' | '\u{1880}'..='\u{18a8}' | '\u{18aa}')
}

/// The bytes of the tags after a black flag that make it a region's: two
/// letters of the country, one to four letters or digits of the part of it,
/// and the end (Unicode's emoji tag sequences). 0 where they are no such tags.
fn flag_tags(rest: &str) -> usize {
    let end = rest.find(|c: char| !matches!(c, '\u{e0030}'..='\u{e0039}' | '\u{e0061}'..='\u{e007a}')).unwrap_or(rest.len());
    let tags = &rest[..end];
    let country = tags.chars().take(2).all(|c| c >= '\u{e0061}');
    let ended = rest[end..].starts_with('\u{e007f}');
    if country && ended && (3..=6).contains(&tags.chars().count()) { end + '\u{e007f}'.len_utf8() } else { 0 }
}

/// An emoji, with one skin tone or the emoji style (U+FE0F) if any, right
/// before the joiner, and another right after it.
fn joins_emoji(before: &str, after: &str) -> bool {
    let styled = |c: char| matches!(c, '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}');
    let before = before.strip_suffix(styled).unwrap_or(before);
    before.chars().next_back().is_some_and(joinable) && after.chars().next().is_some_and(joinable)
}

/// The blocks of pictures, without the skin tones, and the older signs that
/// Unicode's list of joined emoji (emoji-zwj-sequences.txt) uses.
fn joinable(c: char) -> bool {
    matches!(c, '\u{1f300}'..='\u{1f3fa}' | '\u{1f400}'..='\u{1f64f}' | '\u{1f680}'..='\u{1f6ff}' | '\u{1f7e0}'..='\u{1f7eb}')
        || matches!(c, '\u{1f900}'..='\u{1f9ff}' | '\u{1fa70}'..='\u{1faff}')
        || matches!(c, '\u{2194}' | '\u{2195}' | '\u{2620}' | '\u{2640}' | '\u{2642}' | '\u{2695}' | '\u{2696}' | '\u{26a7}')
        || matches!(c, '\u{26d3}' | '\u{26f9}' | '\u{2708}' | '\u{2744}' | '\u{2764}' | '\u{27a1}' | '\u{2b1b}')
}

/// The counts and the start of a text that passed `hides`. What cannot be seen
/// in it, or not be told from something else, is spelled out by its number.
pub(super) fn summary(text: &str) -> String {
    const PREVIEW: usize = 48;
    static PICTURES: LazyLock<ClassUnicode> = LazyLock::new(|| class(r"[\p{Extended_Pictographic}]"));
    let (mut preview, mut shown, mut before) = (String::new(), 0, None);
    for c in text.split('\n').next().unwrap_or_default().chars() {
        if shown >= PREVIEW {
            preview.push('…');
            break;
        }
        // Both are part of an emoji on the screen.
        let in_emoji = c == '\u{200d}' || c == '\u{fe0f}' && before.is_some_and(|c| is_in(&PICTURES, c));
        if c == '\t' {
            preview.push(' ');
            shown += 1;
        } else if !in_emoji && (unsafe_text(c) || blank_sign(c)) {
            preview.extend(c.escape_unicode());
            shown += c.escape_unicode().len();
        } else {
            preview.push(c);
            shown += 1;
        }
        before = Some(c);
    }
    let chars = text.chars().count();
    let lines = text.split('\n').count();
    let character = if chars == 1 { "character" } else { "characters" };
    let line = if lines == 1 { "line" } else { "lines" };
    format!("Copied {chars} {character}, {lines} {line} · {preview}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFER: &[u8] = b"\x1b]52;c;eA==\x07";

    impl CopyInput {
        fn copied(&mut self, bytes: &[u8], now: Instant) -> Option<(Permit, String)> {
            match self.receive(bytes, now) {
                Some(Outcome::Copy(permit, text)) => Some((permit, text)),
                _ => None,
            }
        }

        fn refused(&mut self, bytes: &[u8], now: Instant) -> Option<Refusal> {
            match self.receive(bytes, now) {
                Some(Outcome::Refused(why)) => Some(why),
                _ => None,
            }
        }
    }

    fn sequence(text: &str) -> Vec<u8> {
        format!("\x1b]52;c;{}\x07", STANDARD.encode(text)).into_bytes()
    }

    #[test]
    fn osc_copy_a_refused_answer_says_why_once() {
        let now = Instant::now();
        let mut input = CopyInput::default();
        for (bytes, why) in [
            (sequence(&"x".repeat(DECODED_MAX + 1)), Refusal::TooLong),
            (sequence(&"x".repeat(DECODED_MAX + 3)), Refusal::TooLong),
            (sequence("a\u{200b}z"), Refusal::Hidden),
            (sequence(""), Refusal::Unreadable),
            (b"\x1b]52;c;YQ=\x07".to_vec(), Refusal::Unreadable),
            (b"\x1b]52;c;/w==\x07".to_vec(), Refusal::Unreadable),
            (b"\x1b]52;c;YQ==\x18".to_vec(), Refusal::Unreadable),
            // A question spends the grant and is not told of; the write is.
            ([b"\x1b]52;c;?\x07", OFFER].concat(), Refusal::Mixed),
        ] {
            input.arm(now);
            assert_eq!(input.refused(&bytes, now), Some(why));
            assert!(input.receive(OFFER, now).is_none(), "{why:?}: told once");
        }

        // Late, and at last not an answer any more.
        input.arm(now);
        assert_eq!(input.refused(OFFER, now + COPY_WINDOW), Some(Refusal::Late));
        input.arm(now);
        assert!(input.receive(b"\x1b]52;c;eA", now).is_none());
        assert_eq!(input.refused(b"==\x07", now + COPY_WINDOW), Some(Refusal::Late), "cut by the end of the grant");
        input.arm(now);
        assert!(input.receive(OFFER, now + LATE_WINDOW).is_none());

        // Taken back, before the answer and in the middle of it.
        input.arm(now);
        input.cancel();
        assert_eq!(input.refused(OFFER, now), Some(Refusal::Overtaken));
        input.arm(now);
        assert!(input.receive(b"\x1b]52;c;eA", now).is_none());
        input.cancel();
        assert_eq!(input.refused(b"==\x07", now), Some(Refusal::Overtaken));

        // An escape was open at the gesture: no grant.
        assert!(input.receive(b"\x1b[3", now).is_none());
        input.arm(now);
        assert_eq!(input.refused(&[b"1m", OFFER].concat(), now), Some(Refusal::Mixed));

        input.watch(now);
        assert_eq!(input.refused(OFFER, now), Some(Refusal::NoSelection));
        input.watch(now);
        assert!(input.receive(OFFER, now + COPY_WINDOW).is_none());
    }

    #[test]
    fn osc_copy_a_write_that_answers_no_gesture_is_not_told_of() {
        let now = Instant::now();
        let long = sequence(&"x".repeat(DECODED_MAX + 1));
        let mut input = CopyInput::default();
        assert!(input.receive(OFFER, now).is_none());
        assert!(input.receive(&long, now).is_none());
        input.cancel();
        assert!(input.receive(OFFER, now).is_none(), "taking back what was never given");
        // Begun before the gesture: not its answer.
        assert!(input.receive(b"\x1b]52;c;eA", now).is_none());
        input.arm(now);
        assert!(input.receive(b"==\x07", now).is_none());
        for forget in [CopyInput::forget, CopyInput::reset, |input: &mut CopyInput| input.replay(OFFER)] {
            input.arm(now);
            forget(&mut input);
            assert!(input.receive(OFFER, now).is_none());
        }
    }

    #[test]
    fn osc_copy_a_write_stopped_at_the_clipboard_says_why() {
        let now = Instant::now();
        let mut input = CopyInput::default();
        input.arm(now);
        let (permit, _) = input.copied(OFFER, now).unwrap();
        assert_eq!(permit.stopped(false, now), Refusal::Unsure);
        // The chat had answered: it is not blamed.
        assert_eq!(permit.stopped(true, now), Refusal::Slow);
        assert_eq!(permit.stopped(false, now + COPY_WINDOW), Refusal::Slow);
        input.cancel();
        assert_eq!(permit.stopped(true, now), Refusal::Overtaken);
    }

    /// The joiner is let through where it makes one emoji of two, and nowhere
    /// a reader could miss it.
    #[test]
    fn osc_copy_takes_the_joiner_between_two_emoji_alone() {
        for joined in [
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "\u{1f469}\u{1f3fd}\u{200d}\u{1f4bb}",
            "\u{1f3f3}\u{fe0f}\u{200d}\u{1f308}",
            "\u{2764}\u{fe0f}\u{200d}\u{1f525}",
            "\u{1f937}\u{200d}\u{2642}\u{fe0f}",
            "\u{26f9}\u{1f3fb}\u{200d}\u{2640}\u{fe0f}",
        ] {
            let text = format!("a {joined} z");
            assert_eq!(decode(STANDARD.encode(&text).as_bytes()), Ok(text));
        }
        for hidden in [
            "a\u{200d}z",
            "\u{200d}",
            "\u{1f468}\u{200d}",
            "\u{200d}\u{1f468}",
            "\u{1f468}\u{200d}z",
            "a\u{200d}\u{1f468}",
            "\u{1f468}\u{200d}\u{200d}\u{1f469}",
            "\u{1f468}\u{200d}\u{1f3fd}",
            "\u{1f468}\u{200d}\u{fe0f}\u{1f469}",
            "\u{fe0f}\u{200d}\u{1f469}",
            "1\u{fe0f}\u{200d}\u{1f469}",
            "\u{1f468}\u{fe0f}\u{fe0f}\u{200d}\u{1f469}",
            "\u{1f468}\u{200b}\u{1f469}",
            "\u{1f468}\u{200c}\u{1f469}",
        ] {
            assert_eq!(decode(STANDARD.encode(hidden).as_bytes()), Err(Refusal::Hidden), "{}", hidden.escape_unicode());
        }
    }

    /// Alone between two letters, a character is refused if it is a control or
    /// Unicode calls it ignorable. The soft hyphen, and a selector, which has a
    /// letter before it there, are not.
    #[test]
    fn osc_copy_refuses_what_unicode_calls_ignorable() {
        let ignorable = class(r"[\p{Cc}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}\x{FFF9}-\x{FFFB}]");
        for c in '\0'..=char::MAX {
            let passes = !is_in(&ignorable, c) || matches!(c, '\t' | '\n' | '\u{ad}' | '\u{fe00}'..='\u{fe0f}');
            assert_eq!(!hides(&format!("a{c}z")), passes, "{}", c.escape_unicode());
        }
    }

    #[test]
    fn osc_copy_takes_selectors_and_tags_only_where_they_belong() {
        let england = "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}";
        for text in [
            "\u{2600}\u{fe0f}",
            "1\u{fe0f}\u{20e3}",
            "\u{2264}\u{fe00}",
            "\u{845b}\u{e0100}",
            "\u{20b9f}\u{e0101}",
            "\u{1820}\u{180b}\u{1821}",
            "\u{1874}\u{180f}",
            england,
            &format!("{england}{england}"),
            // Seen or not, these change nothing around them.
            "soft\u{ad}hyphen",
            "a\u{a0}b\u{2003}c\u{3000}d",
            "\u{2800}",
            "\u{e0b0} \u{f0e7}",
            "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{633}\u{644}\u{627}\u{645}",
        ] {
            assert!(!hides(text), "{}", text.escape_unicode());
        }
        for text in [
            "\u{fe0f}",
            "a \u{fe0f}",
            "a\n\u{fe0f}",
            "\u{ad}\u{fe0f}",
            "\u{2800}\u{fe0f}",
            "\u{fffc}\u{fe0f}",
            "\u{2600}\u{fe0f}\u{fe0f}",
            "\u{845b}\u{e0100}\u{fe00}",
            "\u{845b}\u{fe00}\u{e0100}",
            "\u{845b}\u{e0100}\u{e0100}",
            "a\u{e0100}",
            "\u{2600}\u{e0100}",
            "\u{845b}\u{e01f0}",
            "a\u{180b}",
            "\u{1820}\u{180b}\u{180b}",
            "\u{1820}\u{180e}\u{1821}",
            // Tags without their flag, their end, a country or a limit.
            "\u{e0067}\u{e0062}\u{e0065}\u{e007f}",
            "a\u{e0067}\u{e0062}\u{e0065}\u{e007f}",
            "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}",
            "\u{1f3f4}\u{e007f}",
            "\u{1f3f4}\u{e0067}\u{e0062}\u{e007f}",
            "\u{1f3f4}\u{e0031}\u{e0062}\u{e0065}\u{e007f}",
            "\u{1f3f4}\u{e0067}\u{e0062}\u{e0020}\u{e007f}",
            "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e0067}\u{e0067}\u{e007f}",
            "\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e007f}\u{e007f}",
        ] {
            assert!(hides(text), "{}", text.escape_unicode());
        }
    }

    #[test]
    fn osc_copy_the_preview_spells_out_what_cannot_be_seen() {
        for (text, preview) in [
            ("rm\u{ad} -rf", "rm\\u{ad} -rf"),
            ("a\u{a0}b\u{2003}\u{2800}", "a\\u{a0}b\\u{2003}\\u{2800}"),
            ("a\u{fe01}b", "a\\u{fe01}b"),
            ("1\u{fe0f}", "1\\u{fe0f}"),
            ("\u{845b}\u{e0100}", "\u{845b}\\u{e0100}"),
            ("\u{f0e7}\u{1d159}\u{fffc}", "\\u{f0e7}\\u{1d159}\\u{fffc}"),
            ("\u{1f3f4}\u{e0067}\u{e0062}\u{e0065}\u{e007f}", "\u{1f3f4}\\u{e0067}\\u{e0062}\\u{e0065}\\u{e007f}"),
            ("\u{2764}\u{fe0f}\u{200d}\u{1f525} \u{5e9}", "\u{2764}\u{fe0f}\u{200d}\u{1f525} \u{5e9}"),
        ] {
            assert!(!hides(text), "{}", text.escape_unicode());
            assert_eq!(summary(text).split_once(" · ").unwrap().1, preview);
        }
        // What is spelled counts for its length: the strip stays short.
        assert!(summary(&"\u{ad}".repeat(500)).chars().count() < 100);
    }

    #[test]
    fn osc_copy_is_one_shot_and_expires_before_publication() {
        let now = Instant::now();
        let mut input = CopyInput::default();
        input.arm(now);
        assert!(input.receive(b"\x1b]52;c;dGFiCQ", now).is_none());
        assert!(input.receive(b"o=\x1b", now).is_none());
        let (permit, text) = input.copied(b"\\\x1b]52;c;bGF0ZXI=\x07", now).unwrap();
        assert_eq!(text, "tab\t");
        assert!(input.receive(OFFER, now).is_none());
        assert!(permit.valid_at(now));
        assert!(permit.can_publish(now, now + FOCUS_FRESHNESS / 2));
        assert!(!permit.can_publish(now, now + FOCUS_FRESHNESS));
        assert!(!permit.valid_at(now + COPY_WINDOW));
        input.cancel();
        assert!(!permit.valid_at(now));
        assert!(!permit.can_publish(now, now));
        input.arm(now);
        assert!(input.copied(OFFER, now + COPY_WINDOW).is_none());
    }

    #[test]
    fn osc_copy_a_grant_cannot_be_used_by_another_panes_stream() {
        let now = Instant::now();
        let mut first = CopyInput::default();
        let mut second = CopyInput::default();
        first.arm(now);
        assert!(second.receive(OFFER, now).is_none());
        assert!(first.copied(OFFER, now).is_some());
        assert!(second.receive(OFFER, now).is_none());
    }

    #[test]
    fn osc_copy_malformed_offers_spend_the_grant_and_cannot_restart_inside_an_osc() {
        let now = Instant::now();
        let mut input = CopyInput::default();
        for bytes in [
            &b"\x1b]52;c;?\x07"[..],
            b"\x1b]52;p;eA==\x07",
            b"\x1b]52;;eA==\x07",
            b"\x1b]52;cp;eA==\x07",
            b"\x1b]52;c;\x07",
            b"\x1b]52;c;YQ=\x07",
            b"\x1b]52;c;YQ==;eA==\x07",
            b"\x1b]52;c;YQ==\x1b\x07",
            b"\x1b]52;c;YQ==\x18\x07",
            b"\x1b]52;c;YQ==\n\x07",
            b"\x1b]52;c;/w==\x07",
            b"\x1b]52;c;AA==\x07",
            b"\x1b]52;c;Gw==\x07",
            b"\x1b]52;c;DQ==\x07",
            b"\x1b]52;c;garbled\x1b]52;c;eA==\x07",
            b"\x1b]0;title\x1b]52;c;eA==\x07",
        ] {
            input.arm(now);
            assert!(input.copied(bytes, now).is_none(), "{bytes:?}");
            assert!(input.copied(OFFER, now).is_none());
        }
        input.arm(now);
        assert!(input.receive(b"\x1b]52;c;unfinished", now).is_none());
        input.arm(now + COPY_WINDOW);
        assert!(input.copied(OFFER, now + COPY_WINDOW).is_none());
        input.arm(now);
        assert!(input.receive(b"\x1b]0;title\x07", now).is_none());
        assert!(input.copied(OFFER, now).is_some());
    }

    #[test]
    fn osc_copy_checks_the_independent_encoded_and_decoded_caps() {
        let now = Instant::now();
        let mut input = CopyInput::default();
        assert_eq!(ENCODED_MAX, 133_336);
        for size in [DECODED_MAX + 3, DECODED_MAX + 2, DECODED_MAX + 1, DECODED_MAX] {
            input.arm(now);
            let sequence = format!("\x1b]52;c;{}\x07", STANDARD.encode("x".repeat(size)));
            let copied = sequence.as_bytes().chunks(4096).find_map(|chunk| input.copied(chunk, now));
            assert_eq!(copied.map(|(_, text)| text.len()), (size == DECODED_MAX).then_some(size));
            assert!(input.receive(OFFER, now).is_none());
        }
    }

    #[test]
    fn osc_copy_normalizes_line_endings_and_refuses_invisible_format_controls() {
        assert_eq!(decode(STANDARD.encode("first\r\nsecond\r\n\n").as_bytes()).as_deref(), Ok("first\nsecond\n"));
        for c in ['\u{061c}', '\u{202a}', '\u{202e}', '\u{2066}', '\u{2069}', '\u{200b}', '\u{200f}', '\u{2028}', '\u{2029}', '\u{feff}'] {
            assert_eq!(decode(STANDARD.encode(format!("a{c}z")).as_bytes()), Err(Refusal::Hidden));
        }
        assert_eq!(summary("a\tb\nnext"), "Copied 8 characters, 2 lines · a b");
        assert_eq!(summary(&format!("{}z\nlast", "x".repeat(48))), format!("Copied 54 characters, 2 lines · {}…", "x".repeat(48)));
    }
}

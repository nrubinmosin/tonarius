//! How long a request waits for the person, whose time stands still while they
//! read it (docs/architecture/native-window.md, "While a request is read").
//!
//! An act of theirs in its dialog stops the clock. Once `IDLE` has gone by with
//! no other it runs on from what was left, `LEAST` at least. `LONGEST` after the
//! request was put to them it is over all the same. Whoever holds a request goes
//! by a clock of its own: the core for its own, and the window beside it, which
//! so keeps to these limits whatever a guest's core says; for a file the window
//! alone; for a Docker request the core and the window, and the proxy that holds
//! it has its time from the core; for an edit of the Library the core alone.

use gpui::{
    App, Bounds, DispatchPhase, Hitbox, HitboxBehavior, IntoElement, MouseMoveEvent, Pixels, Point, ScrollEvent, Styled, Window, canvas,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, Instant};

/// How long a request nobody reads waits, but for a file's and a Docker one.
pub const UNREAD: Duration = Duration::from_secs(2 * 60);
/// How long after the last act the clock runs on.
pub const IDLE: Duration = Duration::from_secs(2 * 60);
/// What a request that was read has left at least.
pub const LEAST: Duration = Duration::from_secs(30);
/// The end of it, however long it is read.
pub const LONGEST: Duration = Duration::from_secs(25 * 60);
/// An act within this of the one that counted last is not told, and so the
/// clock stands still for up to this much less than `IDLE` after the last.
pub const TOLD_EVERY: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    /// When it is over, if nothing more is done with it.
    until: Instant,
    /// It stands still till then.
    still: Instant,
    /// The person did something with it since it was put up.
    read: bool,
    /// The latest `until` may be.
    end: Instant,
}

impl Clock {
    /// Of a request put to the person `now`, who has `left` to answer it.
    pub fn new(now: Instant, left: Duration) -> Clock {
        Clock { until: now + left.min(LONGEST), still: now, read: false, end: now + LONGEST }
    }

    pub fn until(&self) -> Instant {
        self.until
    }

    /// The latest it may be over.
    pub fn end(&self) -> Instant {
        self.end
    }

    /// The time till it is over, that in which it stands still included.
    pub fn left(&self, now: Instant) -> Duration {
        self.until.saturating_duration_since(now)
    }

    pub fn over(&self, now: Instant) -> bool {
        self.left(now).is_zero()
    }

    /// What it has left of its own as of `now`: `LEAST` at least once it was read.
    fn own(&self, now: Instant) -> Duration {
        self.until.saturating_duration_since(now.max(self.still)).max(if self.read { LEAST } else { Duration::ZERO })
    }

    /// The person did something with the request.
    pub fn act(&mut self, now: Instant) {
        if self.over(now) {
            return;
        }
        self.read = true;
        let own = self.own(now);
        self.still = now + IDLE;
        self.until = (self.still + own).min(self.end);
    }

    /// Whether it stands still. Its last minutes are counted down, whatever the
    /// person does.
    pub fn stands(&self, now: Instant) -> bool {
        now < self.still && self.still < self.until && self.end.saturating_duration_since(now) > IDLE
    }

    /// The core was told of an act at `at` and answered that the request has
    /// `left`. More than the act gives by this clock does not count.
    pub fn told(&mut self, at: Instant, left: Duration) {
        self.act(at);
        self.until = self.until.min(at + left);
    }

    /// The same, over by `end` however long it is read: nobody waits for the
    /// answer after that.
    pub fn by(self, end: Instant) -> Clock {
        Clock { until: self.until.min(end), end: self.end.min(end), ..self }
    }

    /// Of the same request put up again `now`, taken back at `at`: with what it
    /// had left, no more where nobody read it, and the end it had.
    pub fn again(&self, at: Instant, now: Instant) -> Clock {
        Clock { until: (now + self.own(at)).min(self.end), still: now, read: false, end: self.end }
    }
}

/// What a core answers to the word that its request is being read.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Left {
    left_ms: u64,
}

impl Left {
    pub fn of(left: Duration) -> Left {
        Left { left_ms: left.as_millis() as u64 }
    }

    /// None: no answer of a core's.
    pub fn read(value: &Value) -> Option<Duration> {
        Left::deserialize(value).ok().map(|told| Duration::from_millis(told.left_ms)).filter(|left| *left <= LONGEST)
    }
}

/// What the person does where a request is shown.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Did {
    /// A key gone down afresh: one something lies on is held for good.
    Key,
    Wheel,
    /// The mouse is there, over the request or not.
    MouseAt(Point<Pixels>, bool),
}

/// Which of that is to be told of, as the window's word that the request is read:
/// one every `TOLD_EVERY` at most, and only while the window is in front.
#[derive(Default)]
pub(crate) struct Acts {
    told: Option<Instant>,
    /// Where the mouse was last seen. None as the request comes up and the window
    /// is come back to: what it is seen at first is no move of it.
    pointer: Option<Point<Pixels>>,
}

impl Acts {
    /// Whether it is told that the person `did` something.
    pub fn counts(&mut self, did: Did, window: &Window) -> bool {
        // Not each word of the mouse is a move: the system says where it is when a
        // window comes under it, too.
        if let Did::MouseAt(at, inside) = did
            && (self.pointer.replace(at).is_none_or(|before| before == at) || !inside)
        {
            return false;
        }
        let now = now();
        let told = self.told.is_some_and(|at| now.saturating_duration_since(at) < TOLD_EVERY);
        let counts = window.is_window_active() && !told;
        if counts {
            self.told = Some(now);
        }
        counts
    }

    /// The window was left or come back to.
    pub fn window_left(&mut self) {
        self.pointer = None;
    }
}

/// Lies over a request and tells what the mouse does there. It takes nothing from
/// what is under it, and has nothing of what lies over it.
pub(crate) fn mouse_over(did: impl Fn(Did, &mut Window, &mut App) + Clone + 'static) -> impl IntoElement {
    let area = |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, HitboxBehavior::Normal);
    let paint = move |_, area: Hitbox, window: &mut Window, _: &mut App| {
        let (moves, over) = (did.clone(), area.clone());
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                let inside = over.is_hovered(window);
                moves(Did::MouseAt(e.position, inside), window, cx);
            }
        });
        window.on_mouse_event(move |_: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && area.should_handle_scroll(window) {
                did(Did::Wheel, window, cx);
            }
        });
    };
    canvas(area, paint).absolute().inset_0()
}

/// The time a request in the window goes by.
#[cfg(not(test))]
pub(crate) fn now() -> Instant {
    Instant::now()
}

#[cfg(test)]
thread_local! {
    /// How far a test's thread is ahead of the time.
    pub(crate) static AHEAD: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
}

#[cfg(test)]
pub(crate) fn now() -> Instant {
    Instant::now() + AHEAD.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn the_clock_stands_still_for_two_minutes_after_an_act_and_runs_on_from_there() {
        let put = Instant::now();
        let mut clock = Clock::new(put, S(120));
        assert!(!clock.stands(put) && clock.over(put + S(120)));
        clock.act(put + S(40));
        assert!(clock.stands(put + S(40)) && clock.stands(put + S(159)) && !clock.stands(put + S(160)));
        // Reading on takes none of the 80 seconds it had.
        clock.act(put + S(100));
        assert_eq!(clock.left(put + S(220)), S(80));
        assert!(!clock.over(put + S(299)) && clock.over(put + S(300)));
        // It ran for 20 more.
        clock.act(put + S(240));
        assert_eq!(clock.left(put + S(360)), S(60));
        // Taken up at the last moment.
        let mut late = Clock::new(put, S(120));
        late.act(put + S(118));
        assert_eq!(late.left(put + S(238)), LEAST);
        // One that is over stays so.
        let mut over = Clock::new(put, S(120));
        over.act(put + S(120));
        assert!(over.over(put + S(120)));
    }

    #[test]
    fn reading_ends_after_twenty_five_minutes() {
        let put = Instant::now();
        let mut clock = Clock::new(put, S(120));
        for at in (0..1500).step_by(10) {
            assert!(!clock.over(put + S(at)), "{at}");
            clock.act(put + S(at));
            assert_eq!(clock.stands(put + S(at)), at < 1380, "{at}: the last two minutes are counted down");
        }
        assert_eq!(clock.until(), put + LONGEST);
        clock.act(put + LONGEST);
        assert!(clock.over(put + LONGEST));
        assert_eq!(Clock::new(put, S(3600)).until(), put + LONGEST);
    }

    #[test]
    fn a_core_can_say_less_than_the_window_reckons_and_not_more() {
        let put = Instant::now();
        let clock = Clock::new(put, S(120));
        let told = |left: Duration| {
            let mut clock = clock;
            clock.told(put + S(20), left);
            clock
        };
        assert_eq!(told(LONGEST).left(put + S(20)), IDLE + S(100));
        let end = told(S(90));
        assert_eq!((end.left(put + S(20)), end.stands(put + S(20))), (S(90), false), "its end is near: counted down");
    }

    /// However often it is taken back and put up again.
    #[test]
    fn one_put_up_again_has_what_was_left_and_the_same_end() {
        let put = Instant::now();
        let mut clock = Clock::new(put, S(120));
        let again = clock.again(put + S(50), put + S(51));
        assert_eq!((again.left(put + S(51)), again.stands(put + S(51))), (S(70), false));
        // Nobody read it: no more than it had.
        let mut unread = clock.again(put + S(115), put + S(116));
        assert_eq!(unread.left(put + S(116)), S(5));
        unread = unread.again(put + S(119), put + S(120));
        assert_eq!(unread.left(put + S(120)), S(2));
        assert!(unread.again(put + S(122), put + S(123)).over(put + S(123)));
        // While it was being read: what it stood at.
        clock.act(put + S(50));
        assert_eq!(clock.again(put + S(60), put + S(61)).left(put + S(61)), S(70));
        assert_eq!(clock.again(put + S(239), put + S(240)).left(put + S(240)), LEAST);
        for at in (60..1800).step_by(20) {
            clock.act(put + S(at));
            clock = clock.again(put + S(at + 1), put + S(at + 2));
        }
        assert_eq!(clock.until(), put + LONGEST);
    }

    #[test]
    fn reading_ends_with_the_wait_for_the_answer() {
        let put = Instant::now();
        let mut clock = Clock::new(put, S(120)).by(put + S(175));
        assert_eq!(clock.left(put), S(120));
        for at in (0..175).step_by(5) {
            clock.act(put + S(at));
        }
        assert_eq!((clock.until(), clock.end()), (put + S(175), put + S(175)));
        assert_eq!(Clock::new(put, S(120)).by(put + S(20)).left(put), S(20));
        assert_eq!(Clock::new(put, S(120)).by(put + LONGEST * 2).end(), put + LONGEST);
    }

    #[test]
    fn an_answer_of_more_than_the_longest_is_none() {
        let read = |ms: u64| Left::read(&serde_json::json!({ "leftMs": ms }));
        assert_eq!(read(1000), Some(S(1)));
        assert_eq!(Left::read(&serde_json::json!(Left::of(LONGEST))), Some(LONGEST));
        assert_eq!(read(25 * 60 * 1000 + 1), None);
        for wrong in [serde_json::json!(null), serde_json::json!({}), serde_json::json!({ "leftMs": 1, "more": 1 })] {
            assert_eq!(Left::read(&wrong), None, "{wrong}");
        }
    }
}

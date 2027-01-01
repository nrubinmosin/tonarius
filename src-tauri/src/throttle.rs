//! Per-account hold after a usage endpoint turns a request down: a growing
//! cool-off after a 429, and a longer growing one after a 403, a refusal.
//!
//! Both providers' usage endpoints throttle an eager poller, and may not say
//! for how long: Anthropic's has sent retry-after 0, and real values too (from
//! minutes up to an hour). Observed behavior is that coming back a
//! few minutes later just earns the next 429, so a throttled account sits out
//! a full cool-off without a request; each 429 that follows a hold sat out
//! doubles the wait up to a cap, which is both gentler on the endpoint and
//! what keeps the log to a handful of lines. One that comes while
//! a hold is in force doubles nothing. The UI keeps the last real numbers
//! meanwhile.
//!
//! A refusal is remembered, in memory, until the endpoint answers: it is
//! logged as it comes and when another error is named, and a reading taken
//! before it is shown as old (`refusal_stands`). One of the same kind after a
//! hold was sat out doubles the next, up to a cap. New credentials are asked
//! about at once, and a refusal of theirs goes on from there: a token renewed
//! every few hours is no other account. Its age is told by the monotonic clock,
//! so a wall clock set either way neither ends nor lengthens a hold.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const COOLOFF_MS: u64 = 15 * 60 * 1000;
const MAX_MS: u64 = 60 * 60 * 1000;
/// How long a refused account is not asked again, at first and at most.
/// Nothing says how long a refusal lasts; a person who opens Accounts or
/// presses Refresh has it asked at once.
const REFUSED_FOR: Duration = Duration::from_secs(30 * 60);
const REFUSED_AT_MOST: Duration = Duration::from_secs(4 * 60 * 60);

#[derive(Clone, Copy)]
struct Throttle {
    until_ms: u64,
    cool_ms: u64,
}

fn map() -> &'static Mutex<HashMap<String, Throttle>> {
    static MAP: OnceLock<Mutex<HashMap<String, Throttle>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn now_ms() -> u64 {
    #[cfg(test)]
    if let Some(now) = TEST_TIME.with(std::cell::Cell::get) {
        return now;
    }
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(test)]
thread_local! {
    static TEST_TIME: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn at_time_for_test<T>(now: u64, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<u64>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_TIME.with(|clock| clock.set(self.0));
        }
    }
    let _restore = Restore(TEST_TIME.with(|clock| clock.replace(Some(now))));
    run()
}

/// Seconds left of a hold on this key, if one is in force.
pub fn remaining(key: &str) -> Option<u64> {
    let t = *map().lock().unwrap().get(key)?;
    let now = now_ms();
    (now < t.until_ms).then(|| ((t.until_ms - now) / 1000).max(1))
}

/// An answer means the sentence is served; the next 429 starts over short.
pub(crate) fn clear(key: &str) {
    map().lock().unwrap().remove(key);
}

/// The credentials a request was made with: a hash of the access token, so
/// that a new sign-in is told from the one before, the same user's too. Held
/// in memory and never written out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Login([u8; 32]);

impl Login {
    pub fn of(access_token: &str) -> Self {
        Self(Sha256::digest(access_token.as_bytes()).into())
    }
}

struct Refusal {
    at: Instant,
    /// The one refused: a folder signed in anew is not held.
    login: Login,
    /// The error the server named, where Tonarius knows it: another is news.
    code: Option<String>,
    /// How long it holds the next request back.
    holds: Duration,
}

impl Refusal {
    fn ago(&self) -> Duration {
        instant().saturating_duration_since(self.at)
    }
}

fn refusals() -> &'static Mutex<HashMap<String, Refusal>> {
    static MAP: OnceLock<Mutex<HashMap<String, Refusal>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn instant() -> Instant {
    let now = Instant::now();
    #[cfg(test)]
    let now = now + LATER.with(std::cell::Cell::get);
    now
}

#[cfg(test)]
thread_local! {
    static LATER: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
}

/// `run` with the monotonic clock `by` further on.
#[cfg(test)]
pub(crate) fn later_for_test<T>(by: Duration, run: impl FnOnce() -> T) -> T {
    let before = LATER.with(|later| later.replace(by));
    let out = run();
    LATER.with(|later| later.set(before));
    out
}

/// How long ago `login` at `key` was last refused, with no answer since.
fn refused_since(key: &str, login: Login) -> Option<Duration> {
    refusals().lock().unwrap().get(key).filter(|r| r.login == login).map(Refusal::ago)
}

/// The endpoint answered the request made with `login`. `in_use` reads the
/// credentials the folder holds now: an answer to a login since replaced says
/// nothing of the one there.
pub fn answered(key: &str, login: Login, in_use: impl FnOnce() -> Option<Login>) {
    let mut refused = refusals().lock().unwrap();
    if in_use() == Some(login) {
        let lifted = refused.remove(key).is_some();
        clear(key);
        drop(refused);
        if lifted {
            crate::log::info("limits", &format!("usage is reported again for {key}"));
        }
    }
}

/// Records a 403 to the usage request made with `login` at `key`, `code` the
/// error the server named where Tonarius knows it. Logged the first time and when
/// that changes, until an answer comes; nothing where the folder holds other
/// credentials by now (`in_use`). Asked again before its hold was over (a
/// Refresh), an account refused in the same words is held no longer than it was.
pub fn refused(tag: &str, key: &str, login: Login, code: Option<&str>, in_use: impl FnOnce() -> Option<Login>) {
    if note_refusal(key, login, code, in_use) {
        let code = code.unwrap_or("no error code Tonarius knows");
        let (first, most) = (REFUSED_FOR.as_secs() / 60, REFUSED_AT_MOST.as_secs() / 3600);
        crate::log::warn(
            tag,
            &format!(
                "usage refused for {key}: 403, {code}; asked again in {first} min, then ever less often, up to {most} h; logged again only \
                 once that changes"
            ),
        );
    }
}

/// `refused` but for the log: whether it is news.
fn note_refusal(key: &str, login: Login, code: Option<&str>, in_use: impl FnOnce() -> Option<Login>) -> bool {
    let mut refused = refusals().lock().unwrap();
    if in_use() != Some(login) {
        return false;
    }
    let same = refused.get(key).filter(|before| before.code.as_deref() == code);
    let news = same.is_none();
    let holds = same.map_or(REFUSED_FOR, |before| match before.ago() >= before.holds {
        true => (before.holds * 2).min(REFUSED_AT_MOST),
        false => before.holds,
    });
    refused.insert(key.to_string(), Refusal { at: instant(), login, code: code.map(str::to_owned), holds });
    news
}

/// Who asks for an account's usage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// The regular round, held by all that holds a request.
    Poll,
    /// The person opened Accounts: past the hold of a refusal alone.
    Opened,
    /// The person's Refresh, or a sign-in: at once.
    Refresh,
}

impl Asked {
    /// Whether it goes ahead of what a round waits for, where a refusal of
    /// `login` holds that.
    pub fn at_once(self, key: &str, login: Option<Login>) -> bool {
        match self {
            Asked::Poll => false,
            Asked::Opened => login.is_some_and(|login| refusal_holds(key, login)),
            Asked::Refresh => true,
        }
    }
}

/// Whether a refusal holds the next request back.
pub fn refusal_holds(key: &str, login: Login) -> bool {
    refusals().lock().unwrap().get(key).is_some_and(|r| r.login == login && r.ago() < r.holds)
}

/// Whether a reading taken at `taken_ms` (None: there is none) is to be shown
/// as one usage was refused after: from a refusal until an answer, unless a
/// newer one came another way (the CLI's own) and is younger than
/// `current_ms`.
pub fn refusal_stands(key: &str, login: Login, taken_ms: Option<f64>, current_ms: u64) -> bool {
    refused_since(key, login).is_some_and(|ago| {
        !taken_ms.is_some_and(|taken| {
            let age = now_ms().saturating_sub(taken as u64);
            age < current_ms && u128::from(age) < ago.as_millis()
        })
    })
}

/// Records a 429 and returns the seconds the key is held from now. A real
/// retry-after is honored, but Tonarius never comes back sooner than the cool-off.
/// A 429 while a hold is in force (a request that went out beside the one that
/// set it, or a Refresh) lengthens it only where the server asks for longer
/// than is left; one after a hold was sat out doubles the next.
pub fn hit(tag: &str, key: &str, retry_after_secs: u64) -> u64 {
    let mut m = map().lock().unwrap();
    let now = now_ms();
    let asked_ms = retry_after_secs.saturating_mul(1000);
    let before = m.get(key).copied();
    let held = match before {
        Some(t) if now < t.until_ms => {
            Throttle { until_ms: t.until_ms.max(now.saturating_add(asked_ms)), cool_ms: t.cool_ms.max(asked_ms) }
        }
        _ => {
            let cool_ms = asked_ms.max(before.map_or(COOLOFF_MS, |t| t.cool_ms.saturating_mul(2).min(MAX_MS)));
            Throttle { until_ms: now.saturating_add(cool_ms), cool_ms }
        }
    };
    m.insert(key.to_string(), held);
    let (previous, cool_ms) = (before.map(|t| t.cool_ms), held.cool_ms);
    drop(m);
    // A single 429 is routine — the UI shows the hold and keeps the last
    // numbers — and logging each one would fill the log file. Only a second
    // one in a row says something, and only while the hold is still growing:
    // at the cap this repeats every hour for as long as the account is
    // throttled, and that is the flood the escalation exists to stop.
    if previous.is_some_and(|p| p != cool_ms) {
        crate::log::warn(
            tag,
            &format!(
                "429 for {key}{} — cooling off {}s",
                if retry_after_secs > 0 { format!(", retry-after {retry_after_secs}s") } else { String::new() },
                cool_ms / 1000
            ),
        );
    }
    ((held.until_ms - now) / 1000).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two requests out at once, or a Refresh, earn a 429 each while the first
    /// one's hold is in force: that is one throttling, not two.
    #[test]
    fn a_429_in_a_hold_doubles_nothing_and_one_after_it_does() {
        let key = "/throttle-test/429";
        let at = |ms: u64, retry_after| at_time_for_test(ms, || hit("limits", key, retry_after));
        let t = 1_000_000_000;
        assert_eq!(at(t, 0), 900);
        assert_eq!(at(t + 500, 0), 899, "the same hold");
        assert_eq!(at(t + 1_000, 173), 899, "a shorter wait asked for changes nothing");
        assert_eq!(at(t + 2_000, 2362), 2362, "a longer one is honored");
        assert_eq!(at(t + 3_000, 0), 2361);
        let over = t + 2_000 + 2_362_000;
        assert_eq!(at(over, 0), 3600, "sat out: doubled, to the cap");
        assert_eq!(at(over + 1_000, 5000), 5000, "past the cap where the server asks");
        clear(key);
        assert_eq!(at(t, 0), 900);
        assert_eq!(at(t + 900_000, 0), 1800);
        // Longer than what is left, though not than the whole hold.
        assert_eq!(at(t + 900_000 + 1_700_000, 600), 600);
        clear(key);
    }

    #[test]
    fn a_refusal_holds_one_login_until_its_time_or_an_answer() {
        let key = "/throttle-test/refused";
        let (old, new) = (Login::of("token-1"), Login::of("token-2"));
        refused("limits", key, old, Some("permission_error"), || Some(old));
        later_for_test(REFUSED_FOR - Duration::from_secs(1), || {
            assert!(refusal_holds(key, old));
            assert!(!refusal_holds(key, new), "signed in anew, as the same user or another");
        });
        later_for_test(REFUSED_FOR, || {
            assert!(!refusal_holds(key, old), "asked again");
            assert!(refusal_stands(key, old, Some((now_ms() - 3_600_000) as f64), 60_000), "and old until answered");
        });
        answered(key, old, || Some(old));
        assert!(!refusal_holds(key, old) && !refusal_stands(key, old, None, 60_000));
    }

    /// Refused alike each time its hold was over, an account is asked ever less
    /// often, to four hours at most. A try in between (a Refresh) changes
    /// nothing of that, nor does a renewed token; another error, or an answer,
    /// starts over.
    #[test]
    fn a_refusal_that_repeats_holds_longer_each_time() {
        let key = "/throttle-test/grows";
        let (login, renewed) = (Login::of("token-1"), Login::of("token-2"));
        let holds = || refusals().lock().unwrap()[key].holds.as_secs() / 60;
        let refuse = |login, code| refused("limits", key, login, code, || Some(login));
        let code = Some("permission_error");
        refuse(login, code);
        assert_eq!(holds(), 30);
        refuse(login, code);
        assert_eq!(holds(), 30, "asked early");
        let mut at = Duration::ZERO;
        for (waited, then) in [(30, 60), (60, 120), (120, 240), (240, 240)] {
            at += Duration::from_secs(waited * 60);
            later_for_test(at - Duration::from_secs(1), || assert!(refusal_holds(key, login), "{waited}"));
            later_for_test(at, || {
                assert!(!refusal_holds(key, login), "{waited}");
                refuse(login, code);
                assert_eq!(holds(), then);
            });
        }
        later_for_test(at, || {
            assert!(!refusal_holds(key, renewed), "asked at once");
            refuse(renewed, code);
            assert!(refusal_holds(key, renewed));
            assert_eq!(holds(), 240);
            refuse(renewed, None);
            assert_eq!(holds(), 30, "another error");
            answered(key, renewed, || Some(renewed));
            refuse(renewed, None);
            assert_eq!(holds(), 30);
            answered(key, renewed, || Some(renewed));
        });
    }

    /// The first refusal is news for the log, and then only another error: not
    /// each try, nor a renewed token's.
    #[test]
    fn a_refusal_is_logged_as_it_comes_and_as_it_changes() {
        let key = "/throttle-test/logged";
        let (login, renewed) = (Login::of("token-1"), Login::of("token-2"));
        let code = Some("permission_error");
        let news = |login, code| note_refusal(key, login, code, || Some(login));
        let tries = [(login, None), (login, None), (renewed, None), (renewed, code), (renewed, code)];
        assert_eq!(tries.map(|(login, code)| news(login, code)), [true, false, false, true, false]);
        answered(key, renewed, || Some(renewed));
        assert!(news(renewed, code), "refused anew after an answer");
        answered(key, renewed, || Some(renewed));
    }

    /// The wall clock set either way moves neither end of a hold.
    #[test]
    fn a_hold_is_timed_by_the_monotonic_clock() {
        let key = "/throttle-test/clock";
        let login = Login::of("token");
        at_time_for_test(5_000_000_000, || refused("limits", key, login, None, || Some(login)));
        at_time_for_test(1_000_000_000, || {
            later_for_test(REFUSED_FOR, || assert!(!refusal_holds(key, login), "set back"));
        });
        at_time_for_test(9_000_000_000, || assert!(refusal_holds(key, login), "set forward"));
        answered(key, login, || Some(login));
    }

    #[test]
    fn an_older_logins_answer_changes_nothing_of_the_newer_ones() {
        let key = "/throttle-test/logins";
        let (old, new) = (Login::of("token-1"), Login::of("token-2"));
        refused("limits", key, new, None, || Some(new));
        // Its request was out while the folder signed in anew.
        refused("limits", key, old, None, || Some(new));
        assert!(refusal_holds(key, new), "not written over");
        answered(key, old, || Some(new));
        assert!(refusal_holds(key, new), "nor lifted");
        // And an older login refused late leaves none behind.
        answered(key, new, || Some(new));
        refused("limits", key, old, None, || Some(new));
        assert!(!refusal_holds(key, old) && !refusal_holds(key, new));
    }

    #[test]
    fn only_a_current_reading_taken_since_the_refusal_is_not_old() {
        let key = "/throttle-test/stands";
        let login = Login::of("token");
        let at = 1_000_000_000;
        refused("limits", key, login, None, || Some(login));
        later_for_test(Duration::from_secs(120), || {
            at_time_for_test(at + 120_000, || {
                assert!(refusal_stands(key, login, None, 60_000), "no reading");
                assert!(refusal_stands(key, login, Some((at - 1) as f64), 600_000), "taken before");
                assert!(refusal_stands(key, login, Some((at + 1_000) as f64), 60_000), "taken since, and old by now");
                assert!(!refusal_stands(key, login, Some((at + 100_000) as f64), 60_000), "a current one");
            });
        });
        answered(key, login, || Some(login));
    }
}

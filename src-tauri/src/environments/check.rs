//! What the host looks up for an environment's Docker requests, each on a
//! thread of its own. The link to the proxy goes on meanwhile: a question on
//! the person's screen lasts only as long as that link does.
use super::EnvironmentId;
use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, LazyLock, Mutex,
};
use std::time::{Duration, Instant};

/// How long one may take. The proxy waits eight seconds for a check, and seven
/// more for each one ahead of it (`probe` in its control.rs): with `GRACE`,
/// a refusal from here comes before it stops waiting.
pub(super) const LIMIT: Duration = Duration::from_millis(6500);
/// What one gets past its limit to say itself how it ended.
const GRACE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Kind {
    /// A check the proxy asked for.
    Probe,
    /// The grants of an approval.
    Save,
    #[cfg(windows)]
    Sweep,
}

/// A call into the file system can hang for good, and no thread can be ended
/// from outside. So an environment has one thread of each kind at most, whatever
/// becomes of its links, and what comes after a hung one is refused.
static RUNNING: LazyLock<Mutex<HashSet<(EnvironmentId, Kind)>>> = LazyLock::new(Default::default);

pub(super) struct Slot(EnvironmentId, Kind);

impl Slot {
    /// None while one of this kind still runs for the environment.
    pub fn take(env: &EnvironmentId, kind: Kind) -> Option<Self> {
        let new = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).insert((env.clone(), kind));
        new.then(|| Self(env.clone(), kind))
    }

    pub fn run<T: Send + 'static>(self, at: Instant, work: impl FnOnce(&Until) -> T + Send + 'static) -> Job<T> {
        let until = Until { at, left: Arc::default() };
        let (done, result) = mpsc::sync_channel(1);
        let theirs = until.clone();
        // One that could not be started has dropped its end: `Lost`.
        let _ = std::thread::Builder::new().name("tonarius-docker-check".into()).spawn(move || {
            let found = work(&theirs);
            // First, so that the next can start as soon as this one is known.
            drop(self);
            let _ = done.send(found);
        });
        Job { until, result }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        RUNNING.lock().unwrap_or_else(|e| e.into_inner()).remove(&(self.0.clone(), self.1));
    }
}

/// How long the result is of use.
#[derive(Clone)]
pub(super) struct Until {
    pub at: Instant,
    left: Arc<AtomicBool>,
}

impl Until {
    /// Nobody waits for the result any more: it must change nothing.
    pub fn over(&self) -> bool {
        self.left.load(Ordering::Acquire) || Instant::now() >= self.at
    }
}

pub(super) enum Outcome<T> {
    Running,
    Done(T),
    /// It broke off, or is past its limit and left to end by itself.
    Lost,
}

/// Dropping it leaves the thread to itself, and tells it so.
pub(super) struct Job<T> {
    until: Until,
    result: mpsc::Receiver<T>,
}

impl<T> Job<T> {
    pub fn wait(&self, within: Duration) -> Outcome<T> {
        let left = (self.until.at + GRACE).saturating_duration_since(Instant::now());
        match self.result.recv_timeout(within.min(left)) {
            Ok(found) => Outcome::Done(found),
            Err(mpsc::RecvTimeoutError::Timeout) if within < left => Outcome::Running,
            Err(_) => Outcome::Lost,
        }
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.until.left.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_that_never_ends_is_given_up_and_keeps_its_environment_to_one_thread() {
        let env = super::super::fresh_id();
        let (go, held) = mpsc::channel::<()>();
        let (told, over) = mpsc::channel();
        let job = Slot::take(&env, Kind::Probe).unwrap().run(Instant::now(), move |until| {
            let _ = held.recv();
            told.send(until.over()).unwrap();
        });
        assert!(matches!(job.wait(Duration::from_millis(1)), Outcome::Running));
        assert!(matches!(job.wait(Duration::from_secs(5)), Outcome::Lost));
        drop(job);
        assert!(Slot::take(&env, Kind::Probe).is_none(), "a second thread beside the hung one");
        assert!(Slot::take(&env, Kind::Save).is_some());
        assert!(Slot::take(&super::super::fresh_id(), Kind::Probe).is_some());
        go.send(()).unwrap();
        assert!(over.recv_timeout(Duration::from_secs(5)).unwrap(), "it is told that nobody waits");
        let end = Instant::now() + Duration::from_secs(5);
        while Slot::take(&env, Kind::Probe).is_none() {
            assert!(Instant::now() < end, "an ended check frees its place");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_check_whose_link_is_gone_is_told_before_its_limit() {
        let (go, held) = mpsc::channel::<()>();
        let (told, over) = mpsc::channel();
        // An hour off: only the link's end can tell it.
        let job =
            Slot::take(&super::super::fresh_id(), Kind::Probe).unwrap().run(Instant::now() + Duration::from_secs(3600), move |until| {
                told.send(until.over()).unwrap();
                let _ = held.recv();
                told.send(until.over()).unwrap();
            });
        // Its thread runs before the link goes, however late it starts.
        assert!(!over.recv_timeout(Duration::from_secs(60)).unwrap());
        assert!(matches!(job.wait(Duration::from_millis(1)), Outcome::Running));
        drop(job);
        go.send(()).unwrap();
        assert!(over.recv_timeout(Duration::from_secs(60)).unwrap());
    }

    #[test]
    fn a_check_that_breaks_off_is_lost_and_frees_its_place() {
        let env = super::super::fresh_id();
        let job = Slot::take(&env, Kind::Probe).unwrap().run(Instant::now() + LIMIT, |_| panic!("a check broke off, as this test wants"));
        assert!(matches!(job.wait(LIMIT), Outcome::<()>::Lost));
        assert!(Slot::take(&env, Kind::Probe).is_some());
    }
}

//! What a draft's file holds, kept in memory once it is read. The window
//! sends its drafts on its own thread, at the pace of typing, and must not
//! wait for a file there: a drive can take seconds over the smallest one. So
//! the file is read on a thread of its own, with no lock held, and a change
//! that comes before it has been read is kept and made after it, in the order
//! sent (`change`). A command, on a thread it may wait on, waits for the file
//! (`with`).

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

pub(super) struct Kept<S>(Arc<Inner<S>>);

struct Inner<S> {
    state: Mutex<State<S>>,
    changed: Condvar,
    read: Box<dyn Fn() -> S + Send + Sync>,
}

type Change<S> = Box<dyn FnOnce(&mut S) + Send>;

enum State<S> {
    Unread,
    /// Being read, and what is to be changed in it then.
    Reading(Vec<Change<S>>),
    Read(S),
}

impl<S: Send + 'static> Kept<S> {
    pub(super) fn new(read: impl Fn() -> S + Send + Sync + 'static) -> Self {
        Self(Arc::new(Inner { state: Mutex::new(State::Unread), changed: Condvar::new(), read: Box::new(read) }))
    }

    /// What `f` makes of what is kept, once the file is read: not for the
    /// window's thread. `f` runs under the lock, so it waits for nothing.
    pub(super) fn with<R>(&self, f: impl FnOnce(&mut S) -> R) -> R {
        let mut state = self.0.lock();
        loop {
            match &mut *state {
                State::Read(kept) => return f(kept),
                State::Reading(_) => state = self.0.changed.wait(state).unwrap_or_else(|e| e.into_inner()),
                State::Unread => {
                    *state = State::Reading(Vec::new());
                    drop(state);
                    self.0.load();
                    state = self.0.lock();
                }
            }
        }
    }

    /// `f` made now, and what it answered; or, where the file is not read
    /// yet, once it is, and `None`. Returns at once either way.
    pub(super) fn change<R>(&self, f: impl FnOnce(&mut S) -> R + Send + 'static) -> Option<R> {
        let mut state = self.0.lock();
        match &mut *state {
            State::Read(kept) => return Some(f(kept)),
            State::Reading(waiting) => waiting.push(Box::new(move |kept| drop(f(kept)))),
            State::Unread => {
                *state = State::Reading(vec![Box::new(move |kept| drop(f(kept)))]);
                drop(state);
                let inner = Arc::clone(&self.0);
                // No thread to read it on: here, or the change would be lost.
                if std::thread::Builder::new().name("tonarius-draft-reader".into()).spawn(move || inner.load()).is_err() {
                    self.0.load();
                }
            }
        }
        None
    }

    /// Whether every change sent has been made, `within` waited at most.
    pub(super) fn settled(&self, within: Duration) -> bool {
        let reading = |state: &mut State<S>| matches!(state, State::Reading(_));
        let (mut state, _) = self.0.changed.wait_timeout_while(self.0.lock(), within, reading).unwrap_or_else(|e| e.into_inner());
        !reading(&mut state)
    }
}

impl<S> Inner<S> {
    fn lock(&self) -> MutexGuard<'_, State<S>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// By whoever made the state `Reading`, the lock let go.
    fn load(&self) {
        let mut kept = (self.read)();
        let mut state = self.lock();
        if let State::Reading(waiting) = &mut *state {
            for change in std::mem::take(waiting) {
                change(&mut kept);
            }
        }
        *state = State::Read(kept);
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// The file hangs: changes are taken all the while, at once and in their
    /// order, and whoever may wait gets them made.
    #[test]
    fn a_file_that_hangs_holds_up_no_change() {
        let (open, gate) = mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let kept = Arc::new(Kept::new(move || {
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(30));
            vec!["file"]
        }));
        // On this thread, which stands for the window's: it opens the gate
        // itself, so a change that waited for the file would never return.
        assert!(kept.change(|all| all.push("first")).is_none());
        assert!(kept.change(|all| all.push("second")).is_none());
        assert!(!kept.settled(Duration::from_millis(20)));
        let reader = Arc::clone(&kept);
        let command = std::thread::spawn(move || reader.with(|all| all.clone()));
        open.send(()).unwrap();
        assert_eq!(command.join().unwrap(), ["file", "first", "second"]);
        assert!(kept.settled(Duration::ZERO));
        assert_eq!(kept.change(|all| all.len()), Some(3), "made at once from here on");
    }

    #[test]
    fn a_command_reads_the_file_once() {
        let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = Arc::clone(&reads);
        let kept = Kept::new(move || count.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
        assert_eq!((kept.with(|n| *n), kept.with(|n| *n)), (0, 0));
        assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}

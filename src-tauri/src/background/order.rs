//! The lock on the helpers. It is taken after the agents registry's, never before:
//! the notifier takes this one with that one held (`listen_only_while_owed`), so a
//! thread that asked for the two the other way round could leave both standing for
//! good. A debug build, which the Linux tests in CI are, counts the holds of each
//! thread, and the agents registry refuses one that has this lock
//! (`agents/registry.rs` `reg`).

use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::sync::{LockResult, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

thread_local! {
    /// How many holds this thread has; counted in a debug build alone.
    static HOLDS: Cell<u32> = const { Cell::new(0) };
}

/// Whether this thread holds the lock; never so in a release build.
pub(crate) fn lock_held_here() -> bool {
    HOLDS.get() > 0
}

pub(super) struct Lock<T>(Mutex<T>);

pub(super) struct Condvar(std::sync::Condvar);

/// `MutexGuard`, counted.
pub(super) struct Guard<'a, T> {
    inner: MutexGuard<'a, T>,
    count: Count,
}

struct Count;

impl Count {
    fn one() -> Count {
        if cfg!(debug_assertions) {
            HOLDS.set(HOLDS.get() + 1);
        }
        Count
    }
}

impl Drop for Count {
    fn drop(&mut self) {
        if cfg!(debug_assertions) {
            HOLDS.set(HOLDS.get() - 1);
        }
    }
}

impl<T> Lock<T> {
    pub(super) const fn new(value: T) -> Self {
        Self(Mutex::new(value))
    }

    pub(super) fn lock(&self) -> LockResult<Guard<'_, T>> {
        let counted = |inner| Guard { inner, count: Count::one() };
        self.0.lock().map(counted).map_err(|e| PoisonError::new(counted(e.into_inner())))
    }
}

impl<T> Deref for Guard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.inner
    }
}

impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.inner
    }
}

impl Condvar {
    pub(super) const fn new() -> Self {
        Self(std::sync::Condvar::new())
    }

    pub(super) fn notify_all(&self) {
        self.0.notify_all();
    }

    /// As the standard one's, but for what woke it, which no caller asks. The
    /// hold counts on through the wait, in which its thread does nothing else.
    pub(super) fn wait_timeout<'a, T>(&self, guard: Guard<'a, T>, most: Duration) -> Guard<'a, T> {
        let Guard { inner, count } = guard;
        let (inner, _) = self.0.wait_timeout(inner, most).unwrap_or_else(|e| e.into_inner());
        Guard { inner, count }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name asked for with the helpers locked is refused in a debug build, and
    /// is there again once the lock is let go, waited on or not.
    #[test]
    fn the_agents_registry_is_not_asked_for_with_the_helpers_locked() {
        let named = || std::panic::catch_unwind(|| crate::agents::label("order-none")).is_ok();
        let refuses = cfg!(debug_assertions);
        assert!(named());
        let (lock, cv) = (Lock::new(()), Condvar::new());
        let held = lock.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!((lock_held_here(), named()), (refuses, !refuses));
        let held = cv.wait_timeout(held, Duration::from_millis(1));
        assert_eq!(lock_held_here(), refuses);
        drop(held);
        assert!(!lock_held_here() && named());
        let ours = crate::background::lock();
        assert_eq!(named(), !refuses, "the helpers' own lock is of this kind");
        drop(ours);
        assert!(named());
    }
}

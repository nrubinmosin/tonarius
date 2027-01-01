//! Whether the PC slept, for what takes its minutes after a wake as after a
//! sign-in. Windows tells the window's thread (`diagnostics::resumed`);
//! elsewhere the clocks do: a monotonic one stands still in a sleep.

use std::time::{Duration, Instant, SystemTime};

/// Clocks this far apart did not just drift, as the core has it
/// (`activity::clock_moved`).
const JUMP: Duration = Duration::from_secs(30);

pub(crate) struct Wake {
    resumes: u64,
    at: (Instant, SystemTime),
}

impl Wake {
    pub(crate) fn new() -> Wake {
        Wake { resumes: crate::diagnostics::resumes(), at: (Instant::now(), SystemTime::now()) }
    }

    /// Whether the PC slept, or its clock was set, since this was asked last.
    pub(crate) fn woke(&mut self) -> bool {
        let before = std::mem::replace(self, Wake::new());
        let ran = self.at.0.saturating_duration_since(before.at.0);
        self.resumes != before.resumes || jumped(ran, before.at.1, self.at.1)
    }
}

fn jumped(ran: Duration, before: SystemTime, now: SystemTime) -> bool {
    match now.duration_since(before) {
        Ok(wall) => wall.abs_diff(ran) > JUMP,
        Err(back) => back.duration() + ran > JUMP,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sleep_shows_in_the_clocks() {
        let (s, start) = (Duration::from_secs, SystemTime::now());
        assert!(!jumped(s(60), start, start + s(61)));
        assert!(jumped(s(60), start, start + s(3600)), "the monotonic clock stood still");
        assert!(jumped(s(60), start, start - s(60)), "set back");
    }

    #[test]
    fn a_resume_is_told_once() {
        let mut wake = Wake::new();
        assert!(!wake.woke());
        crate::diagnostics::resumed();
        assert!(wake.woke() && !wake.woke());
    }
}

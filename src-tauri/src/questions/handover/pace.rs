use std::time::{Duration, Instant};

pub(crate) const GAP: Duration = Duration::from_secs(10);

/// One offer refills every gap. The next refill stays at most a burst ahead.
#[derive(Default)]
pub(crate) struct Pace {
    next: Option<Instant>,
}

impl Pace {
    pub(crate) fn wait(&self, now: Instant, burst: u32) -> Duration {
        self.next.map_or(Duration::ZERO, |next| next.saturating_duration_since(now)).saturating_sub(GAP * (burst - 1))
    }

    pub(crate) fn spend(&mut self, now: Instant) {
        self.next = Some(self.next.map_or(now, |next| next.max(now)) + GAP);
    }

    pub(crate) fn full(&self, now: Instant) -> bool {
        self.next.is_none_or(|next| next <= now)
    }
}

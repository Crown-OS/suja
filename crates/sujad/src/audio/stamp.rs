use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Only the PipeWire callback publishes a timestamp. The turn owner reads it
/// after the final batch drains and before it selects the next turn.
pub(super) struct FirstPlayback {
    epoch: Instant,
    turn: AtomicU64,
    nanos: AtomicU64,
}

impl Default for FirstPlayback {
    fn default() -> Self {
        Self {
            epoch: Instant::now(),
            turn: AtomicU64::default(),
            nanos: AtomicU64::default(),
        }
    }
}

impl FirstPlayback {
    pub(super) fn record(&self, turn: u64) {
        if self.turn.load(Ordering::Relaxed) == turn {
            return;
        }
        let elapsed = u64::try_from(self.epoch.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.nanos.store(elapsed, Ordering::Relaxed);
        self.turn.store(turn, Ordering::Release);
    }

    pub(super) fn get(&self, turn: u64) -> Option<Instant> {
        if turn == 0 || self.turn.load(Ordering::Acquire) != turn {
            return None;
        }
        self.epoch
            .checked_add(Duration::from_nanos(self.nanos.load(Ordering::Relaxed)))
    }
}

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use suja_proto::TurnTimings;

pub struct TurnClock {
    started: Instant,
    token_seen: bool,
    chunk_seen: bool,
    pub inference: Arc<OnceLock<Instant>>,
    pub timings: TurnTimings,
}

impl TurnClock {
    pub fn start_at(turn_id: u64, started: Instant) -> Self {
        Self {
            started,
            token_seen: false,
            chunk_seen: false,
            inference: Arc::default(),
            timings: TurnTimings {
                turn_id,
                ..TurnTimings::default()
            },
        }
    }

    fn elapsed_ms(&self) -> u32 {
        u32::try_from(self.started.elapsed().as_millis()).unwrap_or(u32::MAX)
    }

    pub fn mark_first_token(&mut self) {
        if !self.token_seen {
            self.token_seen = true;
            self.timings.first_token_ms = self.elapsed_ms();
        }
    }

    pub fn mark_first_chunk(&mut self) {
        if !self.chunk_seen {
            self.chunk_seen = true;
            self.timings.first_chunk_ms = self.elapsed_ms();
        }
    }

    pub fn mark_llm_done(&mut self) {
        self.timings.llm_done_ms = self.elapsed_ms();
    }

    pub fn mark_playback_done(&mut self, first: Option<Instant>) {
        let millis = |at: Instant| {
            u32::try_from(at.saturating_duration_since(self.started).as_millis())
                .unwrap_or(u32::MAX)
        };
        self.timings.first_audio_ms = first.map_or(0, millis);
        self.timings.llm_start_ms = self.inference.get().copied().map_or(0, millis);
        self.timings.playback_done_ms = self.elapsed_ms();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn first_events_at_zero_are_not_overwritten() {
        let now = Instant::now();
        let mut clock = TurnClock::start_at(1, now + Duration::from_secs(1));
        clock.mark_first_token();
        clock.mark_first_chunk();
        clock.started = now - Duration::from_millis(500);
        clock.mark_first_token();
        clock.mark_first_chunk();
        let _ = clock.inference.set(now - Duration::from_millis(460));
        clock.mark_playback_done(Some(now));
        assert_eq!(clock.timings.first_token_ms, 0);
        assert_eq!(clock.timings.first_chunk_ms, 0);
        assert_eq!(clock.timings.first_audio_ms, 500);
        assert_eq!(clock.timings.llm_start_ms, 40);
    }
}

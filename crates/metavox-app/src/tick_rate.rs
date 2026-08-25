//! MC's `TickRateManager` — controls tick pacing for debugging.

use std::time::Duration;

pub struct TickRateManager {
    tick_rate: f32,
    nanos_per_tick: u64,
    frozen: bool,
    sprint_remaining: u32,
    step_count: u32,
}

impl TickRateManager {
    pub fn new() -> Self {
        Self {
            tick_rate: 20.0,
            nanos_per_tick: 50_000_000,
            frozen: false,
            sprint_remaining: 0,
            step_count: 0,
        }
    }

    pub fn tick_duration(&self) -> Duration {
        Duration::from_nanos(self.nanos_per_tick)
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    pub fn is_sprinting(&self) -> bool {
        self.sprint_remaining > 0
    }

    pub fn tick_rate(&self) -> f32 {
        self.tick_rate
    }

    pub fn freeze(&mut self) {
        self.frozen = true;
    }

    pub fn unfreeze(&mut self) {
        self.frozen = false;
    }

    pub fn sprint(&mut self, ticks: u32) {
        self.sprint_remaining = ticks;
        self.frozen = false;
    }

    pub fn request_step(&mut self, count: u32) {
        self.step_count += count;
    }

    pub fn set_rate(&mut self, tps: f32) {
        self.tick_rate = tps.max(0.1);
        self.nanos_per_tick = (1_000_000_000.0 / self.tick_rate) as u64;
    }

    /// Returns true if this iteration should simulate a tick.
    pub fn should_tick(&mut self) -> bool {
        if self.sprint_remaining > 0 {
            self.sprint_remaining -= 1;
            return true;
        }
        if self.step_count > 0 {
            self.step_count -= 1;
            return true;
        }
        !self.frozen
    }

    /// Whether to skip sleeping this iteration (sprint mode).
    pub fn should_skip_sleep(&self) -> bool {
        self.sprint_remaining > 0
    }
}

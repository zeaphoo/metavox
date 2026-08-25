//! Tick scheduling — 1:1 with MC's `LevelTicks` / `ScheduledTick` / `TickPriority`.
//!
//! Two tick systems:
//! 1. Scheduled ticks: explicit delays (fluid flow, falling blocks, redstone).
//! 2. Random ticks: per-section random block updates (crop growth, leaf decay).

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use crate::block::BlockId;

/// 3D block position for tick scheduling.
pub type BlockPos = [i32; 3];

/// MC's `TickPriority` enum (lower value = higher priority).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TickPriority {
    ExtremelyHigh = -3,
    VeryHigh = -2,
    High = -1,
    Normal = 0,
    Low = 1,
    VeryLow = 2,
    ExtremelyLow = 3,
}

/// A scheduled block tick (MC's `ScheduledTick`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledTick {
    pub block: BlockId,
    pub pos: BlockPos,
    pub trigger_tick: u64,
    pub priority: TickPriority,
    pub sub_tick_order: u64,
}

impl Ord for ScheduledTick {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.trigger_tick
            .cmp(&other.trigger_tick)
            .then(self.priority.cmp(&other.priority))
            .then(self.sub_tick_order.cmp(&other.sub_tick_order))
    }
}

impl PartialOrd for ScheduledTick {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Tick scheduler (MC's `LevelTicks`).
///
/// Processes scheduled ticks in order: (triggerTick, priority, subTickOrder).
/// Deduplicates by (block, pos) — same as MC's `toAddThisTick` set.
pub struct TickScheduler {
    pending: BinaryHeap<Reverse<ScheduledTick>>,
    dedup: HashSet<(BlockId, BlockPos)>,
    next_sub_tick: u64,
}

impl TickScheduler {
    pub fn new() -> Self {
        Self {
            pending: BinaryHeap::new(),
            dedup: HashSet::new(),
            next_sub_tick: 0,
        }
    }

    /// Schedule a tick (MC's `LevelTicks.scheduleTick`).
    /// Does nothing if a tick for the same (block, pos) is already pending.
    pub fn schedule(
        &mut self,
        pos: BlockPos,
        block: BlockId,
        delay: u32,
        priority: TickPriority,
        current_tick: u64,
    ) {
        let key = (block, pos);
        if self.dedup.contains(&key) {
            return;
        }
        self.dedup.insert(key);
        let tick = ScheduledTick {
            block,
            pos,
            trigger_tick: current_tick + delay as u64,
            priority,
            sub_tick_order: self.next_sub_tick,
        };
        self.next_sub_tick += 1;
        self.pending.push(Reverse(tick));
    }

    /// Number of pending ticks.
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// MC's `hasScheduledTick(pos, block)` — any pending tick for (block, pos).
    pub fn has_scheduled_tick(&self, pos: BlockPos, block: BlockId) -> bool {
        self.dedup.contains(&(block, pos))
    }

    /// MC's `willTickThisTick(pos, block)` — a pending tick that fires no
    /// later than `current_tick` (i.e. already due this tick).
    pub fn will_tick_this_tick(&self, pos: BlockPos, block: BlockId, current_tick: u64) -> bool {
        if !self.has_scheduled_tick(pos, block) {
            return false;
        }
        self.pending
            .iter()
            .any(|Reverse(t)| t.block == block && t.pos == pos && t.trigger_tick <= current_tick)
    }

    /// Process all ticks that are due (MC's `LevelTicks.tick`).
    ///
    /// Returns the list of ticks to execute (caller invokes behavior.tick for each).
    /// `max_ticks` caps processing per call (MC default: 65536).
    pub fn collect_due(&mut self, current_tick: u64, max_ticks: usize) -> Vec<ScheduledTick> {
        let mut due = Vec::new();
        while due.len() < max_ticks {
            let Some(&Reverse(ref tick)) = self.pending.peek() else {
                break;
            };
            if tick.trigger_tick > current_tick {
                break;
            }
            let Reverse(tick) = self.pending.pop().unwrap();
            self.dedup.remove(&(tick.block, tick.pos));
            due.push(tick);
        }
        due
    }

    /// Clear all pending ticks (used on world unload).
    pub fn clear(&mut self) {
        self.pending.clear();
        self.dedup.clear();
        self.next_sub_tick = 0;
    }
}

impl Default for TickScheduler {
    fn default() -> Self {
        Self::new()
    }
}

/// MC's random tick LCG: `randValue = randValue * 3 + 1013904223`.
/// Returns the next block offset within a 16×16×16 section.
#[inline]
pub fn random_tick_offset(rand_value: &mut u32) -> (u32, u32, u32) {
    *rand_value = rand_value.wrapping_mul(3).wrapping_add(1013904223);
    let bits = *rand_value >> 2;
    let dx = bits & 15;
    let dz = (bits >> 8) & 15;
    let dy = (bits >> 16) & 15;
    (dx, dy, dz)
}

/// Run random ticks for a section (MC's `ServerLevel.tickChunk`).
///
/// Calls `callback` for each randomly selected block position.
/// `speed` = randomTickSpeed gamerule (default 3).
pub fn random_tick_section(
    section_origin: BlockPos,
    rand_value: &mut u32,
    speed: u32,
    mut callback: impl FnMut(BlockPos),
) {
    for _ in 0..speed {
        let (dx, dy, dz) = random_tick_offset(rand_value);
        let pos = [
            section_origin[0] + dx as i32,
            section_origin[1] + dy as i32,
            section_origin[2] + dz as i32,
        ];
        callback(pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_and_collect() {
        let mut sched = TickScheduler::new();
        let block = BlockId(4); // water

        sched.schedule([0, 64, 0], block, 5, TickPriority::Normal, 100);
        sched.schedule([1, 64, 0], block, 3, TickPriority::Normal, 100);
        sched.schedule([2, 64, 0], block, 5, TickPriority::High, 100);

        assert_eq!(sched.pending_count(), 3);

        // At tick 102: nothing due yet
        let due = sched.collect_due(102, 65536);
        assert!(due.is_empty());

        // At tick 103: [1,64,0] is due (delay=3, trigger=103)
        let due = sched.collect_due(103, 65536);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].pos, [1, 64, 0]);

        // At tick 105: [2,64,0] (High priority) before [0,64,0] (Normal)
        let due = sched.collect_due(105, 65536);
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].pos, [2, 64, 0]); // High priority first
        assert_eq!(due[1].pos, [0, 64, 0]);
    }

    #[test]
    fn dedup_prevents_double_schedule() {
        let mut sched = TickScheduler::new();
        let block = BlockId(6); // sand

        sched.schedule([0, 64, 0], block, 2, TickPriority::Normal, 0);
        sched.schedule([0, 64, 0], block, 5, TickPriority::Normal, 0); // duplicate

        assert_eq!(sched.pending_count(), 1);

        let due = sched.collect_due(2, 65536);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].trigger_tick, 2); // first schedule wins
    }

    #[test]
    fn max_ticks_cap() {
        let mut sched = TickScheduler::new();
        let block = BlockId(4);

        for i in 0..10 {
            sched.schedule([i, 64, 0], block, 0, TickPriority::Normal, 0);
        }

        let due = sched.collect_due(0, 3);
        assert_eq!(due.len(), 3);
        assert_eq!(sched.pending_count(), 7);
    }

    #[test]
    fn random_tick_offset_deterministic() {
        let mut rv = 12345u32;
        let (x1, y1, z1) = random_tick_offset(&mut rv);
        let (x2, y2, z2) = random_tick_offset(&mut rv);
        // Deterministic: same seed → same sequence
        let mut rv2 = 12345u32;
        assert_eq!(random_tick_offset(&mut rv2), (x1, y1, z1));
        assert_eq!(random_tick_offset(&mut rv2), (x2, y2, z2));
        // Values in range 0-15
        assert!(x1 < 16 && y1 < 16 && z1 < 16);
        assert!(x2 < 16 && y2 < 16 && z2 < 16);
    }

    #[test]
    fn random_tick_section_calls_callback() {
        let mut rv = 99u32;
        let mut positions = Vec::new();
        random_tick_section([16, 64, 32], &mut rv, 3, |pos| positions.push(pos));
        assert_eq!(positions.len(), 3);
        for pos in &positions {
            assert!(pos[0] >= 16 && pos[0] < 32);
            assert!(pos[1] >= 64 && pos[1] < 80);
            assert!(pos[2] >= 32 && pos[2] < 48);
        }
    }
}

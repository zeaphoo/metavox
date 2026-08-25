//! Per-entity raid/village state — the engine-side of MC's `Raider`
//! fields and the villager brain memories the village systems read.

use crate::gossip::GossipContainer;

/// MC `Raider` (Raider.java) per-mob state: the raid it belongs to, its wave,
/// `canJoinRaid`, `ticksOutsideRaid` and the celebration flag.
#[derive(Clone, Debug, Default)]
pub struct RaiderState {
    /// The raid this raider is in (`Raid.raid`, `None` when not in a raid).
    pub raid: Option<u32>,
    /// MC `Raider.wave`.
    pub wave: i32,
    /// MC `Raider.canJoinRaid` — patrol/raid-born mobs may join nearby raids.
    pub can_join_raid: bool,
    /// MC `Raider.ticksOutsideRaid` — 30 → removed from the raid.
    pub ticks_outside_raid: i32,
    /// MC `Raider.IS_CELEBRATING` — celebrating after a lost raid.
    pub celebrating: bool,
}

/// Simplified MC villager memories (Villager.java) — the fields the engine's
/// gossip, sleeping and golem-spawning systems read/write.
#[derive(Clone, Debug)]
pub struct VillagerMemory {
    /// MC `Villager.gossips` (`GossipContainer`).
    pub gossips: GossipContainer,
    /// MC `Villager.lastGossipTime` — both villagers need a 1200-tick gap.
    pub last_gossip_time: i64,
    /// MC `Villager.lastGossipDecayTime` — decay every 24000 ticks.
    pub last_gossip_decay_time: i64,
    /// MC `MemoryModuleType.LAST_SLEPT` (game time of the last sleep start).
    pub last_slept: Option<i64>,
    /// MC `MemoryModuleType.LAST_WOKEN` — blocks SleepInBed for 100 ticks.
    pub last_woken: Option<i64>,
    /// MC `MemoryModuleType.GOLEM_DETECTED_RECENTLY` (game time set when a
    /// golem spawn was attempted) — blocks further attempts.
    pub golem_detected_recently: Option<i64>,
    /// MC `MemoryModuleType.HOME` — the claimed bed (global pos simplified
    /// to the bed head block).
    pub home_bed: Option<[i32; 3]>,
    /// The bed the villager is currently sleeping in (MC
    /// `LivingEntity.sleepingPos`).
    pub sleeping_at: Option<[i32; 3]>,
}

impl Default for VillagerMemory {
    fn default() -> Self {
        Self {
            gossips: GossipContainer::new(),
            last_gossip_time: 0,
            last_gossip_decay_time: 0,
            last_slept: None,
            last_woken: None,
            golem_detected_recently: None,
            home_bed: None,
            sleeping_at: None,
        }
    }
}

//! Redstone system — 1:1 with MC 1.21.11 redstone power propagation.
//!
//! Implements MC's `SignalGetter` primitives, `RedStoneWireBlock`,
//! `RedstoneTorchBlock`, `DiodeBlock`/`RepeaterBlock`/`ComparatorBlock`,
//! `ObserverBlock`, buttons/levers/pressure plates, tripwire + hook,
//! target, daylight detector, redstone lamp, note block, TNT trigger,
//! dispenser/dropper/hopper redstone edges, and door/trapdoor/fence-gate
//! opening. Logic transcribed from the decompiled 1.21.11 classes.

use std::collections::HashMap;

use crate::behavior::{BlockBehaviorRegistry, BlockWorld};
use crate::block::{BlockId, BlockState};
use crate::direction::Direction;
use crate::registry::BlockRegistry;
use crate::tick::{BlockPos, TickPriority, TickScheduler};

// === Block IDs (mirror `BlockRegistry`) =================================

pub const OAK_DOOR: BlockId = BlockId(89);
pub const TNT: BlockId = BlockId(98);
pub const IRON_DOOR: BlockId = BlockId(100);
pub const OBSIDIAN: BlockId = BlockId(103);
pub const REDSTONE_WIRE: BlockId = BlockId(107);
pub const REDSTONE_TORCH: BlockId = BlockId(108);
pub const REDSTONE_WALL_TORCH: BlockId = BlockId(109);
pub const REPEATER: BlockId = BlockId(110);
pub const COMPARATOR: BlockId = BlockId(111);
pub const OBSERVER: BlockId = BlockId(112);
pub const STONE_BUTTON: BlockId = BlockId(113);
pub const OAK_BUTTON: BlockId = BlockId(114);
pub const LEVER: BlockId = BlockId(115);
pub const STONE_PRESSURE_PLATE: BlockId = BlockId(116);
pub const OAK_PRESSURE_PLATE: BlockId = BlockId(117);
pub const LIGHT_WEIGHTED_PRESSURE_PLATE: BlockId = BlockId(118);
pub const HEAVY_WEIGHTED_PRESSURE_PLATE: BlockId = BlockId(119);
pub const TRIPWIRE: BlockId = BlockId(120);
pub const TRIPWIRE_HOOK: BlockId = BlockId(121);
pub const DAYLIGHT_DETECTOR: BlockId = BlockId(122);
pub const TARGET: BlockId = BlockId(123);
pub const REDSTONE_LAMP: BlockId = BlockId(124);
pub const NOTE_BLOCK: BlockId = BlockId(125);
pub const REDSTONE_BLOCK: BlockId = BlockId(126);
pub const PISTON: BlockId = BlockId(127);
pub const STICKY_PISTON: BlockId = BlockId(128);
pub const PISTON_HEAD: BlockId = BlockId(129);
pub const MOVING_PISTON: BlockId = BlockId(130);
pub const DISPENSER: BlockId = BlockId(131);
pub const DROPPER: BlockId = BlockId(132);
pub const HOPPER: BlockId = BlockId(133);
pub const OAK_TRAPDOOR: BlockId = BlockId(134);
pub const OAK_FENCE_GATE: BlockId = BlockId(135);
pub const SCULK_SENSOR: BlockId = BlockId(175);
pub const CALIBRATED_SCULK_SENSOR: BlockId = BlockId(176);
/// Sculk shrieker (MC `SculkShriekerBlock`) — a vibration listener like the
/// sensor (radius 8) that shrieks instead of emitting redstone power.
pub const SCULK_SHRIEKER: BlockId = BlockId(205);
pub const RAIL: BlockId = BlockId(177);
pub const POWERED_RAIL: BlockId = BlockId(178);
pub const DETECTOR_RAIL: BlockId = BlockId(179);
pub const ACTIVATOR_RAIL: BlockId = BlockId(180);
pub const CRAFTER: BlockId = BlockId(181);
pub const COMMAND_BLOCK: BlockId = BlockId(182);
pub const CHAIN_COMMAND_BLOCK: BlockId = BlockId(183);
pub const REPEATING_COMMAND_BLOCK: BlockId = BlockId(184);

// === Game events (MC `GameEvent` registry) =================================

/// MC `net.minecraft.world.level.gameevent.GameEvent` — the subset the
/// engine's vibration system can observe. The `notificationRadius` is 16 for
/// every engine event (MC's default `register(name)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameEvent {
    BlockActivate,
    BlockAttach,
    BlockChange,
    BlockClose,
    BlockDeactivate,
    BlockDestroy,
    BlockDetach,
    BlockOpen,
    BlockPlace,
    ContainerClose,
    ContainerOpen,
    Drink,
    Eat,
    ElytraGlide,
    EntityDamage,
    EntityDie,
    EntityDismount,
    EntityInteract,
    EntityMount,
    EntityPlace,
    EntityAction,
    Equip,
    Explode,
    Flap,
    FluidPickup,
    FluidPlace,
    HitGround,
    InstrumentPlay,
    ItemInteractFinish,
    ItemInteractStart,
    JukeboxPlay,
    JukeboxStopPlay,
    LightningStrike,
    NoteBlockPlay,
    PrimeFuse,
    ProjectileLand,
    ProjectileShoot,
    SculkSensorTendrilsClicking,
    Shear,
    Shriek,
    Splash,
    Step,
    Swim,
    Teleport,
    Unequip,
    /// MC `resonate_1`..`resonate_15` (amethyst resonance).
    Resonate(u8),
}

impl GameEvent {
    /// MC `VibrationSystem.VIBRATION_FREQUENCY_FOR_EVENT` — 0 means the event
    /// is not a vibration (sculk sensors ignore it).
    pub fn frequency(self) -> u8 {
        use GameEvent::*;
        match self {
            Step | Swim | Flap => 1,
            ProjectileLand | HitGround | Splash => 2,
            ItemInteractFinish | ProjectileShoot | InstrumentPlay => 3,
            EntityAction | ElytraGlide | Unequip => 4,
            EntityDismount | Equip => 5,
            EntityInteract | Shear | EntityMount => 6,
            EntityDamage => 7,
            Drink | Eat => 8,
            ContainerClose | BlockClose | BlockDeactivate | BlockDetach => 9,
            ContainerOpen | BlockOpen | BlockActivate | BlockAttach | PrimeFuse | NoteBlockPlay => 10,
            BlockChange => 11,
            BlockDestroy | FluidPickup => 12,
            BlockPlace | FluidPlace => 13,
            EntityPlace | LightningStrike | Teleport => 14,
            EntityDie | Explode => 15,
            Resonate(f) => f.min(15),
            _ => 0,
        }
    }

    /// MC `VibrationSystem.getRedstoneStrengthForDistance(f, i)`:
    /// `max(1, 15 - floor(15 / i * f))` — the sensor's POWER output for a
    /// vibration `distance` blocks away with listening radius `radius`
    /// (8 for sculk sensors, 16 for calibrated).
    pub fn strength_for_distance(distance: f32, radius: i32) -> u8 {
        let d = 15.0 / radius as f32;
        (15 - (d * distance).floor() as i32).max(1) as u8
    }
}

// === Timing constants (game ticks) =======================================

const TOGGLE_DELAY: u32 = 2;
const RESTART_DELAY: u32 = 160;
const RECENT_TOGGLE_TIMER: u64 = 60;
const MAX_RECENT_TOGGLES: usize = 8;
const DIODE_PLACE_KICK: u32 = 1;
const COMPARATOR_DELAY: u32 = 2;
const OBSERVER_PULSE: u32 = 2;
const LAMP_OFF_DELAY: u32 = 4;
const DISPENSER_TRIGGER_DELAY: u32 = 4;
const BUTTON_STONE_TICKS: u32 = 20;
const BUTTON_WOOD_TICKS: u32 = 30;
const PLATE_PRESS_TICKS: u32 = 20;
const WEIGHTED_PLATE_PRESS_TICKS: u32 = 10;
const TRIPWIRE_RECHECK: u32 = 10;
const TARGET_TICKS_ARROW: u32 = 20;
const TARGET_TICKS_OTHER: u32 = 8;
/// MC's `Block.UPDATE_LIMIT` — recursion cap for neighbor updates.
const MAX_UPDATE_DEPTH: u32 = 512;

// RedstoneSide values for wire side properties.
const SIDE_NONE: u8 = 0;
const SIDE_SIDE: u8 = 1;
const SIDE_UP: u8 = 2;

/// Persistent redstone state that must survive across ticks (MC keeps these
/// in block entities / static lists).
#[derive(Default)]
pub struct RedstoneState {
    /// Comparator output storage (MC's `ComparatorBlockEntity.output`).
    pub comparator_outputs: HashMap<BlockPos, u8>,
    /// MC's `RedstoneTorchBlock.RECENT_TOGGLES` list.
    pub recent_toggles: Vec<(BlockPos, u64)>,
    /// Entity counts on plates / buttons / tripwires (entity phase supplies).
    pub entity_counts: HashMap<BlockPos, u32>,
    /// Analog (comparator) signal of containers at a position.
    pub analog_outputs: HashMap<BlockPos, u8>,
    /// TNT primed this session (PrimedTnt entity spawn deferred to Phase 3).
    pub primed_tnt: Vec<BlockPos>,
    /// Note block plays: (pos, instrument raw, note).
    pub note_events: Vec<(BlockPos, u8, u8)>,
    /// Dispenser/dropper fire events (item dispense deferred to Phase 2).
    pub dispense_events: Vec<BlockPos>,
}

/// MC's `SignalGetter` + level update machinery + all redstone blocks.
pub struct RedstoneSim<'a> {
    pub world: &'a mut dyn BlockWorld,
    pub registry: &'a BlockRegistry,
    pub behaviors: &'a BlockBehaviorRegistry,
    pub scheduler: &'a mut TickScheduler,
    pub state: &'a mut RedstoneState,
    pub current_tick: u64,
    /// MC's `RedStoneWireBlock.shouldSignal` — self-suppression flag.
    wire_should_signal: bool,
    update_depth: u32,
}

impl<'a> RedstoneSim<'a> {
    pub fn new(
        world: &'a mut dyn BlockWorld,
        registry: &'a BlockRegistry,
        behaviors: &'a BlockBehaviorRegistry,
        scheduler: &'a mut TickScheduler,
        state: &'a mut RedstoneState,
        current_tick: u64,
    ) -> Self {
        Self {
            world,
            registry,
            behaviors,
            scheduler,
            state,
            current_tick,
            wire_should_signal: true,
            update_depth: 0,
        }
    }

    // --- Small helpers (pub(crate) for piston.rs) ---------------------------

    pub(crate) fn offset(pos: BlockPos, dir: Direction) -> BlockPos {
        let n = dir.normal();
        [pos[0] + n.x, pos[1] + n.y, pos[2] + n.z]
    }

    pub(crate) fn state(&self, pos: BlockPos) -> BlockState {
        self.world.get_block(pos)
    }

    pub(crate) fn bool_val(&self, state: BlockState, name: &str) -> bool {
        self.registry
            .state_definition(state.block_id)
            .get_by_name(state.state_data, name)
            == Some(0)
    }

    pub(crate) fn set_bool(&self, state: BlockState, name: &str, v: bool) -> BlockState {
        let sd = self
            .registry
            .state_definition(state.block_id)
            .set_by_name(state.state_data, name, if v { 0 } else { 1 })
            .unwrap();
        BlockState::new(state.block_id, sd)
    }

    pub(crate) fn u_val(&self, state: BlockState, name: &str) -> u8 {
        self.registry
            .state_definition(state.block_id)
            .get_by_name(state.state_data, name)
            .unwrap_or(0)
    }

    pub(crate) fn set_u(&self, state: BlockState, name: &str, v: u8) -> BlockState {
        let sd = self
            .registry
            .state_definition(state.block_id)
            .set_by_name(state.state_data, name, v)
            .unwrap();
        BlockState::new(state.block_id, sd)
    }

    /// Horizontal facing of a block with the 4-value `facing` property.
    pub(crate) fn facing_h(&self, state: BlockState) -> Direction {
        Direction::from_h_raw(self.u_val(state, "facing"))
    }

    /// 6-way facing of a block with the `facing` (6-value) property.
    pub(crate) fn facing_all(&self, state: BlockState) -> Direction {
        match self.u_val(state, "facing") {
            0 => Direction::Down,
            1 => Direction::Up,
            2 => Direction::North,
            3 => Direction::South,
            4 => Direction::West,
            _ => Direction::East,
        }
    }

    fn schedule(&mut self, pos: BlockPos, block: BlockId, delay: u32, priority: TickPriority) {
        self.scheduler
            .schedule(pos, block, delay, priority, self.current_tick);
    }

    // --- Signal primitives (MC `SignalGetter`) ------------------------------

    /// MC's `SignalGetter.getSignal` — includes conductor strong-power pass-through.
    pub fn get_signal(&self, pos: BlockPos, dir: Direction) -> u8 {
        let state = self.state(pos);
        let i = self.block_get_signal(state, pos, dir);
        if self.is_conductor(state) {
            i.max(self.get_direct_signal_to(pos))
        } else {
            i
        }
    }

    /// MC's `SignalGetter.getDirectSignal`.
    pub fn get_direct_signal(&self, pos: BlockPos, dir: Direction) -> u8 {
        let state = self.state(pos);
        self.block_get_direct_signal(state, pos, dir)
    }

    /// MC's `getDirectSignalTo` — max strong input over all six faces.
    pub fn get_direct_signal_to(&self, pos: BlockPos) -> u8 {
        let mut max = 0u8;
        for dir in Direction::ALL {
            let npos = Self::offset(pos, dir);
            let i = self.get_direct_signal(npos, dir);
            if i >= 15 {
                return 15;
            }
            max = max.max(i);
        }
        max
    }

    /// MC's `getBestNeighborSignal`.
    pub fn get_best_neighbor_signal(&self, pos: BlockPos) -> u8 {
        let mut max = 0u8;
        for dir in Direction::ALL {
            let npos = Self::offset(pos, dir);
            let l = self.get_signal(npos, dir);
            if l >= 15 {
                return 15;
            }
            max = max.max(l);
        }
        max
    }

    /// MC's `hasNeighborSignal`.
    pub fn has_neighbor_signal(&self, pos: BlockPos) -> bool {
        self.get_best_neighbor_signal(pos) > 0
    }

    /// MC's `getControlInputSignal` (diode side inputs).
    fn get_control_input_signal(&self, pos: BlockPos, dir: Direction, diodes_only: bool) -> u8 {
        let state = self.state(pos);
        if diodes_only {
            if self.is_diode(state) {
                return self.get_direct_signal(pos, dir);
            }
            return 0;
        }
        match state.block_id {
            REDSTONE_BLOCK => 15,
            REDSTONE_WIRE => self.u_val(state, "power"),
            _ => {
                if self.is_signal_source(state) {
                    self.get_direct_signal(pos, dir)
                } else {
                    0
                }
            }
        }
    }

    /// MC's `isRedstoneConductor`.
    pub fn is_conductor(&self, state: BlockState) -> bool {
        if state.is_air() {
            return false;
        }
        match state.block_id {
            REDSTONE_WIRE
            | REDSTONE_TORCH
            | REDSTONE_WALL_TORCH
            | REPEATER
            | COMPARATOR
            | STONE_BUTTON
            | OAK_BUTTON
            | LEVER
            | STONE_PRESSURE_PLATE
            | OAK_PRESSURE_PLATE
            | LIGHT_WEIGHTED_PRESSURE_PLATE
            | HEAVY_WEIGHTED_PRESSURE_PLATE
            | TRIPWIRE
            | TRIPWIRE_HOOK
            | DAYLIGHT_DETECTOR
            | PISTON_HEAD
            | MOVING_PISTON
            | OAK_TRAPDOOR
            | OAK_FENCE_GATE
            | OAK_DOOR
            | IRON_DOOR
            | HOPPER
            | SCULK_SENSOR
            | CALIBRATED_SCULK_SENSOR
            | RAIL
            | POWERED_RAIL
            | DETECTOR_RAIL
            | ACTIVATOR_RAIL => false,
            // Observer, target, redstone lamp and note block have no
            // isRedstoneConductor override in MC — full cubes conduct.
            _ => self.behaviors.get_for_state(state).is_redstone_conductor(state),
        }
    }

    fn is_diode(&self, state: BlockState) -> bool {
        state.block_id == REPEATER || state.block_id == COMPARATOR
    }

    fn is_signal_source(&self, state: BlockState) -> bool {
        match state.block_id {
            REDSTONE_WIRE
            | REDSTONE_TORCH
            | REDSTONE_WALL_TORCH
            | REPEATER
            | COMPARATOR
            | OBSERVER
            | STONE_BUTTON
            | OAK_BUTTON
            | LEVER
            | STONE_PRESSURE_PLATE
            | OAK_PRESSURE_PLATE
            | LIGHT_WEIGHTED_PRESSURE_PLATE
            | HEAVY_WEIGHTED_PRESSURE_PLATE
            | TRIPWIRE_HOOK
            | DAYLIGHT_DETECTOR
            | TARGET
            | REDSTONE_BLOCK
            | SCULK_SENSOR
            | CALIBRATED_SCULK_SENSOR
            | DETECTOR_RAIL => true,
            _ => self.behaviors.get_for_state(state).is_signal_source(state),
        }
    }

    // --- Per-block signal output (MC `getSignal`/`getDirectSignal`) ---------

    fn block_get_signal(&self, state: BlockState, pos: BlockPos, dir: Direction) -> u8 {
        match state.block_id {
            REDSTONE_WIRE => self.wire_get_signal(state, pos, dir),
            REDSTONE_TORCH => {
                if self.bool_val(state, "lit") && dir != Direction::Up {
                    15
                } else {
                    0
                }
            }
            REDSTONE_WALL_TORCH => {
                if self.bool_val(state, "lit") && self.facing_h(state) != dir {
                    15
                } else {
                    0
                }
            }
            LEVER | STONE_BUTTON | OAK_BUTTON | STONE_PRESSURE_PLATE | OAK_PRESSURE_PLATE => {
                if self.bool_val(state, "powered") {
                    15
                } else {
                    0
                }
            }
            LIGHT_WEIGHTED_PRESSURE_PLATE | HEAVY_WEIGHTED_PRESSURE_PLATE => {
                self.u_val(state, "power")
            }
            REPEATER => {
                if self.bool_val(state, "powered") && self.facing_h(state) == dir {
                    15
                } else {
                    0
                }
            }
            COMPARATOR => {
                if self.bool_val(state, "powered") && self.facing_h(state) == dir {
                    self.state.comparator_outputs.get(&pos).copied().unwrap_or(0)
                } else {
                    0
                }
            }
            OBSERVER => {
                if self.bool_val(state, "powered") && self.facing_all(state) == dir {
                    15
                } else {
                    0
                }
            }
            TRIPWIRE_HOOK => {
                if self.bool_val(state, "powered") {
                    15
                } else {
                    0
                }
            }
            DAYLIGHT_DETECTOR | TARGET => self.u_val(state, "power"),
            REDSTONE_BLOCK => 15,
            SCULK_SENSOR => self.u_val(state, "power"),
            CALIBRATED_SCULK_SENSOR => {
                if self.facing_h(state) != dir {
                    self.u_val(state, "power")
                } else {
                    0
                }
            }
            DETECTOR_RAIL => {
                if self.bool_val(state, "powered") {
                    15
                } else {
                    0
                }
            }
            _ => self.behaviors.get_for_state(state).get_signal(state, dir),
        }
    }

    fn block_get_direct_signal(&self, state: BlockState, pos: BlockPos, dir: Direction) -> u8 {
        match state.block_id {
            // MC PoweredBlock has no getDirectSignal override (defaults to 0):
            // a redstone block weak-powers neighbors only.
            REDSTONE_WIRE => self.wire_get_signal(state, pos, dir),
            REDSTONE_TORCH | REDSTONE_WALL_TORCH => {
                if dir == Direction::Down {
                    self.block_get_signal(state, pos, dir)
                } else {
                    0
                }
            }
            LEVER | STONE_BUTTON | OAK_BUTTON => {
                if self.bool_val(state, "powered")
                    && self.attached_direction(state) == dir
                {
                    15
                } else {
                    0
                }
            }
            STONE_PRESSURE_PLATE
            | OAK_PRESSURE_PLATE
            | LIGHT_WEIGHTED_PRESSURE_PLATE
            | HEAVY_WEIGHTED_PRESSURE_PLATE => {
                if dir == Direction::Up {
                    self.block_get_signal(state, pos, dir)
                } else {
                    0
                }
            }
            REPEATER | COMPARATOR | OBSERVER => self.block_get_signal(state, pos, dir),
            TRIPWIRE_HOOK => {
                if self.bool_val(state, "powered") && self.facing_h(state) == dir {
                    15
                } else {
                    0
                }
            }
            // MC `SculkSensorBlock.getDirectSignal`: UP only. The calibrated
            // sensor's `getSignal` excludes the FACING direction, so a
            // calibrated sensor never strong-powers straight up in its facing.
            SCULK_SENSOR => {
                if dir == Direction::Up {
                    self.block_get_signal(state, pos, dir)
                } else {
                    0
                }
            }
            CALIBRATED_SCULK_SENSOR => {
                if dir == Direction::Up && self.facing_h(state) != dir {
                    self.block_get_signal(state, pos, dir)
                } else {
                    0
                }
            }
            DETECTOR_RAIL => {
                if dir == Direction::Up {
                    self.block_get_signal(state, pos, dir)
                } else {
                    0
                }
            }
            _ => self.behaviors.get_for_state(state).get_direct_signal(state, dir),
        }
    }

    /// MC's `getConnectedDirection` for buttons/levers (face-attached).
    fn attached_direction(&self, state: BlockState) -> Direction {
        match self.u_val(state, "face") {
            0 => Direction::Up,    // floor
            2 => Direction::Down,  // ceiling
            _ => self.facing_h(state), // wall
        }
    }

    // --- Block updates (MC `Level.setBlock` + `updateNeighborsAt`) ----------

    /// Set a block and notify neighbors (MC setBlock with UPDATE_NEIGHBORS).
    /// Shape updates run first, then neighborChanged — MC's order.
    pub fn set_block_updated(&mut self, pos: BlockPos, new_state: BlockState) {
        let old = self.state(pos);
        if old == new_state {
            return;
        }
        self.world.set_block(pos, new_state);
        if self.update_depth >= MAX_UPDATE_DEPTH {
            return;
        }
        self.update_depth += 1;
        for dir in Direction::ALL {
            let npos = Self::offset(pos, dir);
            self.on_shape_update(npos, dir.opposite());
        }
        for dir in Direction::ALL {
            let npos = Self::offset(pos, dir);
            self.on_neighbor_changed(npos);
        }
        self.update_depth -= 1;
    }

    /// Silent state write (MC setBlock flag 2 = UPDATE_CLIENTS only).
    fn set_block_quiet(&mut self, pos: BlockPos, new_state: BlockState) {
        if self.state(pos) != new_state {
            self.world.set_block(pos, new_state);
        }
    }

    /// MC's `updateNeighborsAt(pos, block)` — neighborChanged on all 6 neighbors.
    pub fn update_neighbors_at(&mut self, pos: BlockPos) {
        if self.update_depth >= MAX_UPDATE_DEPTH {
            return;
        }
        self.update_depth += 1;
        for dir in Direction::ALL {
            let npos = Self::offset(pos, dir);
            self.on_neighbor_changed(npos);
        }
        self.update_depth -= 1;
    }

    /// MC's `DiodeBlock/ObserverBlock.updateNeighborsInFront` — updates the
    /// block behind (input side) and its neighbors except back toward us.
    fn update_neighbors_in_front(&mut self, pos: BlockPos, state: BlockState) {
        let dir = self.facing_h(state);
        let target = Self::offset(pos, dir.opposite());
        self.on_neighbor_changed(target);
        for d in Direction::ALL {
            if d != dir {
                let npos = Self::offset(target, d);
                self.on_neighbor_changed(npos);
            }
        }
    }

    /// Shape update dispatch (MC `updateShape` on the neighbor at `pos`,
    /// whose `side` face just changed).
    fn on_shape_update(&mut self, pos: BlockPos, side: Direction) {
        let state = self.state(pos);
        match state.block_id {
            REDSTONE_WIRE => self.wire_shape_update(pos, state, side),
            REPEATER => {
                if side == Direction::Down {
                    if !self.diode_can_survive(pos) {
                        self.break_block(pos);
                    }
                } else {
                    let facing = self.facing_h(state);
                    if side != facing && side != facing.opposite() {
                        let locked = self.repeater_is_locked(pos, state);
                        let new_state = self.set_bool(state, "locked", locked);
                        if new_state != state {
                            self.set_block_quiet(pos, new_state);
                        }
                    }
                }
            }
            COMPARATOR => {
                if side == Direction::Down && !self.diode_can_survive(pos) {
                    self.break_block(pos);
                }
            }
            OBSERVER => {
                if side == self.facing_all(state)
                    && !self.bool_val(state, "powered")
                    && !self
                        .scheduler
                        .has_scheduled_tick(pos, OBSERVER)
                {
                    self.schedule(pos, OBSERVER, OBSERVER_PULSE, TickPriority::Normal);
                }
            }
            TRIPWIRE => {
                if side.is_horizontal() {
                    let connected = self.tripwire_should_connect(pos, side);
                    let name = side_name(side);
                    let new_state = self.set_bool(state, name, connected);
                    if new_state != state {
                        self.set_block_quiet(pos, new_state);
                    }
                }
            }
            REDSTONE_TORCH => {
                if side == Direction::Down && !self.is_face_solid_up(Self::offset(pos, Direction::Down)) {
                    self.break_block(pos);
                }
            }
            REDSTONE_WALL_TORCH => {
                if side == self.facing_h(state).opposite()
                    && !self.is_face_solid(Self::offset(pos, self.facing_h(state).opposite()), self.facing_h(state))
                {
                    self.break_block(pos);
                }
            }
            _ => {}
        }
    }

    /// Neighbor-changed dispatch (MC `neighborChanged`).
    fn on_neighbor_changed(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        match state.block_id {
            REDSTONE_WIRE => {
                if self.wire_can_survive(pos) {
                    self.wire_update_power(pos, state);
                } else {
                    self.break_block(pos);
                }
            }
            REDSTONE_TORCH | REDSTONE_WALL_TORCH => {
                let powered = self.torch_has_neighbor_signal(pos, state);
                if self.bool_val(state, "lit") == powered
                    && !self
                        .scheduler
                        .will_tick_this_tick(pos, state.block_id, self.current_tick)
                {
                    self.schedule(pos, state.block_id, TOGGLE_DELAY, TickPriority::Normal);
                }
            }
            REPEATER => {
                if self.diode_can_survive(pos) {
                    self.repeater_check_tick(pos, state);
                } else {
                    self.break_block(pos);
                }
            }
            COMPARATOR => {
                if self.diode_can_survive(pos) {
                    self.comparator_check_tick(pos, state);
                } else {
                    self.break_block(pos);
                }
            }
            REDSTONE_LAMP => {
                let lit = self.bool_val(state, "lit");
                if lit != self.has_neighbor_signal(pos) {
                    if lit {
                        self.schedule(pos, REDSTONE_LAMP, LAMP_OFF_DELAY, TickPriority::Normal);
                    } else {
                        self.set_block_quiet(pos, self.set_bool(state, "lit", true));
                    }
                }
            }
            TNT => {
                if self.has_neighbor_signal(pos) {
                    self.prime_tnt(pos);
                }
            }
            DISPENSER | DROPPER => {
                let signal =
                    self.has_neighbor_signal(pos) || self.has_neighbor_signal(Self::offset(pos, Direction::Up));
                let triggered = self.bool_val(state, "triggered");
                if signal && !triggered {
                    self.schedule(pos, state.block_id, DISPENSER_TRIGGER_DELAY, TickPriority::Normal);
                    self.set_block_quiet(pos, self.set_bool(state, "triggered", true));
                } else if !signal && triggered {
                    self.set_block_quiet(pos, self.set_bool(state, "triggered", false));
                }
            }
            OAK_DOOR | IRON_DOOR => self.door_neighbor_changed(pos, state),
            OAK_TRAPDOOR => {
                let signal = self.has_neighbor_signal(pos);
                if signal != self.bool_val(state, "powered") {
                    let mut new_state = self.set_bool(state, "powered", signal);
                    if self.bool_val(state, "open") != signal {
                        new_state = self.set_bool(new_state, "open", signal);
                    }
                    self.set_block_quiet(pos, new_state);
                }
            }
            OAK_FENCE_GATE => {
                let signal = self.has_neighbor_signal(pos);
                if signal != self.bool_val(state, "powered") {
                    let new_state = self.set_bool(self.set_bool(state, "powered", signal), "open", signal);
                    self.set_block_quiet(pos, new_state);
                }
            }
            NOTE_BLOCK => {
                let powered = self.has_neighbor_signal(pos);
                if powered != self.bool_val(state, "powered") {
                    if powered {
                        self.note_play(pos, state);
                    }
                    self.set_block_updated(pos, self.set_bool(state, "powered", powered));
                }
            }
            PISTON | STICKY_PISTON => self.piston_check_if_extend(pos, state),
            HOPPER => {
                let enabled = !self.has_neighbor_signal(pos);
                if enabled != self.bool_val(state, "enabled") {
                    self.set_block_quiet(pos, self.set_bool(state, "enabled", enabled));
                }
            }
            _ => {}
        }
    }

    /// Remove a block that can no longer survive (drops it in MC).
    fn break_block(&mut self, pos: BlockPos) {
        if !self.state(pos).is_air() {
            self.set_block_updated(pos, BlockState::AIR);
        }
    }

    fn is_face_solid_up(&self, pos: BlockPos) -> bool {
        self.world.is_face_solid(pos, Direction::Up)
    }

    fn is_face_solid(&self, pos: BlockPos, dir: Direction) -> bool {
        self.world.is_face_solid(pos, dir)
    }

    fn diode_can_survive(&self, pos: BlockPos) -> bool {
        self.is_face_solid_up(Self::offset(pos, Direction::Down))
    }

    // --- Scheduled tick dispatch (MC `tick`) ---------------------------------

    /// Run the scheduled tick for the block at `pos`.
    pub fn tick(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        match state.block_id {
            REDSTONE_TORCH | REDSTONE_WALL_TORCH => self.torch_tick(pos, state),
            REPEATER => self.repeater_tick(pos, state),
            COMPARATOR => self.comparator_tick(pos, state),
            OBSERVER => self.observer_tick(pos, state),
            STONE_BUTTON | OAK_BUTTON => {
                if self.bool_val(state, "powered") {
                    self.button_check_pressed(pos, state);
                }
            }
            STONE_PRESSURE_PLATE
            | OAK_PRESSURE_PLATE
            | LIGHT_WEIGHTED_PRESSURE_PLATE
            | HEAVY_WEIGHTED_PRESSURE_PLATE => {
                if self.plate_signal(state) > 0 {
                    self.plate_check_pressed(pos, state, self.plate_signal(state));
                }
            }
            REDSTONE_LAMP => {
                if self.bool_val(state, "lit") && !self.has_neighbor_signal(pos) {
                    self.set_block_quiet(pos, self.set_bool(state, "lit", false));
                }
            }
            TRIPWIRE => {
                if self.bool_val(state, "powered") {
                    self.tripwire_check_pressed(pos);
                }
            }
            TRIPWIRE_HOOK => self.hook_calculate_state(pos, state, false, true, 0, None),
            TARGET => {
                if self.u_val(state, "power") != 0 {
                    self.set_block_updated(pos, self.set_u(state, "power", 0));
                }
            }
            DISPENSER | DROPPER => {
                self.state.dispense_events.push(pos);
            }
            _ => {}
        }
    }

    // === Redstone wire =======================================================

    fn wire_side_prop(dir: Direction) -> &'static str {
        side_name(dir)
    }

    fn wire_side(&self, state: BlockState, dir: Direction) -> u8 {
        self.u_val(state, Self::wire_side_prop(dir))
    }

    fn wire_connected(&self, state: BlockState, dir: Direction) -> bool {
        self.wire_side(state, dir) != SIDE_NONE
    }

    fn wire_power(&self, state: BlockState) -> u8 {
        if state.block_id == REDSTONE_WIRE {
            self.u_val(state, "power")
        } else {
            0
        }
    }

    fn wire_is_dot(&self, state: BlockState) -> bool {
        Direction::HORIZONTAL.iter().all(|&d| !self.wire_connected(state, d))
    }

    /// MC's `crossState` — all four sides SIDE, power preserved.
    fn wire_cross_state(&self, power: u8) -> BlockState {
        let mut s = self.set_u(self.registry.default_state(REDSTONE_WIRE), "power", power);
        for &dir in &Direction::HORIZONTAL {
            s = self.set_u(s, Self::wire_side_prop(dir), SIDE_SIDE);
        }
        s
    }

    fn wire_is_cross(&self, state: BlockState) -> bool {
        Direction::HORIZONTAL.iter().all(|&d| self.wire_connected(state, d))
    }

    fn wire_can_survive(&self, pos: BlockPos) -> bool {
        let below = Self::offset(pos, Direction::Down);
        let bstate = self.state(below);
        self.is_face_solid_up(below) || bstate.block_id == HOPPER
    }

    /// MC's `shouldConnectTo`. `dir` is None when probing above/below wire.
    fn wire_should_connect_to(&self, state: BlockState, dir: Option<Direction>) -> bool {
        match state.block_id {
            REDSTONE_WIRE => true,
            REPEATER => {
                if let Some(d) = dir {
                    let f = self.facing_h(state);
                    d == f || d == f.opposite()
                } else {
                    false
                }
            }
            OBSERVER => {
                if let Some(d) = dir {
                    d == self.facing_all(state)
                } else {
                    false
                }
            }
            _ => self.is_signal_source(state) && dir.is_some(),
        }
    }

    /// MC's `getConnectingSide`.
    fn wire_connecting_side(&self, pos: BlockPos, dir: Direction, can_go_up: bool) -> u8 {
        let npos = Self::offset(pos, dir);
        let nstate = self.state(npos);
        if can_go_up {
            let ok = nstate.block_id == OAK_TRAPDOOR
                || self.is_face_solid_up(npos)
                || nstate.block_id == HOPPER;
            if ok && self.wire_should_connect_to(self.state(Self::offset(npos, Direction::Up)), None) {
                return if self.is_face_solid(npos, dir.opposite()) {
                    SIDE_UP
                } else {
                    SIDE_SIDE
                };
            }
        }
        let none = !self.wire_should_connect_to(nstate, Some(dir))
            && (self.is_conductor(nstate)
                || !self.wire_should_connect_to(self.state(Self::offset(npos, Direction::Down)), None));
        if none {
            SIDE_NONE
        } else {
            SIDE_SIDE
        }
    }

    /// MC's `getMissingConnections`.
    fn wire_missing_connections(&self, pos: BlockPos, state: BlockState) -> BlockState {
        let above = Self::offset(pos, Direction::Up);
        let can_go_up = !self.is_conductor(self.state(above));
        let mut s = state;
        for &dir in &Direction::HORIZONTAL {
            if !self.wire_connected(s, dir) {
                let side = self.wire_connecting_side(pos, dir, can_go_up);
                s = self.set_u(s, Self::wire_side_prop(dir), side);
            }
        }
        s
    }

    /// MC's `getConnectionState`. MC always rebuilds from the default state
    /// with power preserved — the input's sides are discarded, only its
    /// isDot-ness and power matter.
    fn wire_connection_state(&self, pos: BlockPos, state: BlockState) -> BlockState {
        let was_dot = self.wire_is_dot(state);
        let start = self.set_u(
            self.registry.default_state(REDSTONE_WIRE),
            "power",
            self.u_val(state, "power"),
        );
        let mut s = self.wire_missing_connections(pos, start);
        if was_dot && self.wire_is_dot(s) {
            return s;
        }
        let n = self.wire_connected(s, Direction::North);
        let e = self.wire_connected(s, Direction::East);
        let so = self.wire_connected(s, Direction::South);
        let w = self.wire_connected(s, Direction::West);
        let no_ns = !n && !so;
        let no_ew = !e && !w;
        if !w && no_ns {
            s = self.set_u(s, "west", SIDE_SIDE);
        }
        if !e && no_ns {
            s = self.set_u(s, "east", SIDE_SIDE);
        }
        if !n && no_ew {
            s = self.set_u(s, "north", SIDE_SIDE);
        }
        if !so && no_ew {
            s = self.set_u(s, "south", SIDE_SIDE);
        }
        s
    }

    /// Place a wire (MC `getStateForPlacement` + setBlock flag 3 + `onPlace`).
    pub fn place_wire(&mut self, pos: BlockPos) {
        // MC `getStateForPlacement` starts from crossState, so a lone wire
        // with no neighbors resolves to a cross (not a dot).
        let cross = self.wire_cross_state(0);
        let state = self.wire_connection_state(pos, cross);
        self.world.set_block(pos, state);
        // MC setBlock flag 3: shape updates on all neighbors (so neighboring
        // wires recompute their connections).
        if self.update_depth < MAX_UPDATE_DEPTH {
            self.update_depth += 1;
            for dir in Direction::ALL {
                let npos = Self::offset(pos, dir);
                self.on_shape_update(npos, dir.opposite());
            }
            self.update_depth -= 1;
        }
        // onPlace
        self.wire_update_power(pos, state);
        for dir in [Direction::Up, Direction::Down] {
            self.update_neighbors_at(Self::offset(pos, dir));
        }
        self.wire_update_neighbors_of_neighbors(pos);
    }

    /// Remove wire (MC `affectNeighborsAfterRemoval`).
    pub fn remove_wire(&mut self, pos: BlockPos) {
        let old = self.state(pos);
        if old.block_id != REDSTONE_WIRE {
            return;
        }
        self.world.set_block(pos, BlockState::AIR);
        self.update_neighbors_at(pos);
        // Recompute with wire gone; state no longer matches so no setBlock,
        // but MC still updates pos + all neighbors.
        self.update_neighbors_at(pos);
        self.wire_update_neighbors_of_neighbors(pos);
    }

    /// MC's `updateShape` for wire.
    fn wire_shape_update(&mut self, pos: BlockPos, state: BlockState, side: Direction) {
        if side == Direction::Down {
            if !self.wire_can_survive(pos) {
                self.break_block(pos);
            }
            return;
        }
        if side == Direction::Up {
            let new_state = self.wire_connection_state(pos, state);
            if new_state != state {
                self.set_block_quiet(pos, new_state);
            }
            return;
        }
        let above = Self::offset(pos, Direction::Up);
        let can_go_up = !self.is_conductor(self.state(above));
        let new_side = self.wire_connecting_side(pos, side, can_go_up);
        let was_connected = self.wire_connected(state, side);
        let is_connected = new_side != SIDE_NONE;
        if was_connected == is_connected && !self.wire_is_cross(state) {
            let new_state = self.set_u(state, Self::wire_side_prop(side), new_side);
            if new_state != state {
                self.set_block_quiet(pos, new_state);
            }
        } else {
            // MC rebuilds from crossState (all sides SIDE, power preserved)
            // so stale NONE/UP/DOWN sides are reset before getConnectionState.
            let base = self.set_u(
                self.wire_cross_state(self.u_val(state, "power")),
                Self::wire_side_prop(side),
                new_side,
            );
            let new_state = self.wire_connection_state(pos, base);
            if new_state != state {
                self.set_block_quiet(pos, new_state);
            }
        }
    }

    /// MC's `RedStoneWireBlock.getSignal` (with `shouldSignal` suppression).
    fn wire_get_signal(&self, state: BlockState, pos: BlockPos, dir: Direction) -> u8 {
        if !self.wire_should_signal || dir == Direction::Down {
            return 0;
        }
        let p = self.u_val(state, "power");
        if p == 0 {
            return 0;
        }
        if dir != Direction::Up {
            let conn = self.wire_connection_state(pos, state);
            if !self.wire_connected(conn, dir.opposite()) {
                return 0;
            }
        }
        p
    }

    /// MC's `calculateTargetStrength`.
    fn wire_calculate_target(&mut self, pos: BlockPos) -> u8 {
        self.wire_should_signal = false;
        let i = self.get_best_neighbor_signal(pos);
        self.wire_should_signal = true;
        if i == 15 {
            return 15;
        }
        i.max(self.wire_incoming_wire_signal(pos))
    }

    /// MC's `getIncomingWireSignal` — wire-to-wire input with decay.
    fn wire_incoming_wire_signal(&self, pos: BlockPos) -> u8 {
        let mut i = 0u8;
        let above_conductor = self.is_conductor(self.state(Self::offset(pos, Direction::Up)));
        for &dir in &Direction::HORIZONTAL {
            let npos = Self::offset(pos, dir);
            let nstate = self.state(npos);
            i = i.max(self.wire_power(nstate));
            if self.is_conductor(nstate) && !above_conductor {
                i = i.max(self.wire_power(self.state(Self::offset(npos, Direction::Up))));
            } else if !self.is_conductor(nstate) {
                i = i.max(self.wire_power(self.state(Self::offset(npos, Direction::Down))));
            }
        }
        i.saturating_sub(1)
    }

    /// MC's `updatePowerStrength` (default evaluator).
    fn wire_update_power(&mut self, pos: BlockPos, state: BlockState) {
        let target = self.wire_calculate_target(pos);
        if self.u_val(state, "power") != target {
            if self.state(pos) == state {
                // Flag 2: no neighbor notifications from the set itself.
                self.set_block_quiet(pos, self.set_u(state, "power", target));
            }
            self.update_neighbors_at(pos);
            for dir in Direction::ALL {
                self.update_neighbors_at(Self::offset(pos, dir));
            }
        }
    }

    /// MC's `updateNeighborsOfNeighboringWires`.
    fn wire_update_neighbors_of_neighbors(&mut self, pos: BlockPos) {
        for &dir in &Direction::HORIZONTAL {
            self.wire_check_corner(Self::offset(pos, dir));
        }
        for &dir in &Direction::HORIZONTAL {
            let npos = Self::offset(pos, dir);
            let nstate = self.state(npos);
            if self.is_conductor(nstate) {
                self.wire_check_corner(Self::offset(npos, Direction::Up));
            } else {
                self.wire_check_corner(Self::offset(npos, Direction::Down));
            }
        }
    }

    fn wire_check_corner(&mut self, pos: BlockPos) {
        if self.state(pos).block_id == REDSTONE_WIRE {
            self.update_neighbors_at(pos);
            for dir in Direction::ALL {
                self.update_neighbors_at(Self::offset(pos, dir));
            }
        }
    }

    // === Redstone torch ======================================================

    fn torch_has_neighbor_signal(&self, pos: BlockPos, state: BlockState) -> bool {
        if state.block_id == REDSTONE_WALL_TORCH {
            let f = self.facing_h(state);
            self.get_signal(Self::offset(pos, f.opposite()), f.opposite()) > 0
        } else {
            self.get_signal(Self::offset(pos, Direction::Down), Direction::Down) > 0
        }
    }

    fn torch_tick(&mut self, pos: BlockPos, state: BlockState) {
        let powered = self.torch_has_neighbor_signal(pos, state);
        self.state.recent_toggles
            .retain(|&(_, when)| self.current_tick.saturating_sub(when) <= RECENT_TOGGLE_TIMER);
        if self.bool_val(state, "lit") {
            if powered {
                self.set_block_updated(pos, self.set_bool(state, "lit", false));
                if self.torch_toggled_too_frequently(pos, true) {
                    self.schedule(pos, state.block_id, RESTART_DELAY, TickPriority::Normal);
                }
            }
        } else if !powered && !self.torch_toggled_too_frequently(pos, false) {
            self.set_block_updated(pos, self.set_bool(state, "lit", true));
        }
    }

    fn torch_toggled_too_frequently(&mut self, pos: BlockPos, add_new: bool) -> bool {
        if add_new {
            self.state.recent_toggles.push((pos, self.current_tick));
        }
        self.state.recent_toggles.iter().filter(|&&(p, _)| p == pos).count() >= MAX_RECENT_TOGGLES
    }

    // === Diodes: repeater ====================================================

    /// MC's `DiodeBlock.getInputSignal`.
    fn diode_input_signal(&self, pos: BlockPos, state: BlockState) -> u8 {
        let dir = self.facing_h(state);
        let front = Self::offset(pos, dir);
        let i = self.get_signal(front, dir);
        if i >= 15 {
            return i;
        }
        let fs = self.state(front);
        i.max(self.wire_power(fs))
    }

    /// MC's `DiodeBlock.getAlternateSignal`.
    fn diode_alternate_signal(&self, pos: BlockPos, state: BlockState, diodes_only: bool) -> u8 {
        let f = self.facing_h(state);
        let cw = f.clock_wise();
        let ccw = f.counter_clock_wise();
        let a = self.get_control_input_signal(Self::offset(pos, cw), cw, diodes_only);
        let b = self.get_control_input_signal(Self::offset(pos, ccw), ccw, diodes_only);
        a.max(b)
    }

    /// MC's `DiodeBlock.shouldPrioritize`.
    fn diode_should_prioritize(&self, pos: BlockPos, state: BlockState) -> bool {
        let f = self.facing_h(state);
        let back = Self::offset(pos, f.opposite());
        let s = self.state(back);
        self.is_diode(s) && self.facing_h(s) != f.opposite()
    }

    fn repeater_delay(&self, state: BlockState) -> u32 {
        self.u_val(state, "delay") as u32 * 2
    }

    fn repeater_is_locked(&self, pos: BlockPos, state: BlockState) -> bool {
        self.diode_alternate_signal(pos, state, true) > 0
    }

    /// MC's `RepeaterBlock.checkTickOnNeighbor` via `DiodeBlock`.
    fn repeater_check_tick(&mut self, pos: BlockPos, state: BlockState) {
        if self.repeater_is_locked(pos, state) {
            return;
        }
        let on = self.bool_val(state, "powered");
        let want_on = self.diode_input_signal(pos, state) > 0;
        if on != want_on && !self.scheduler.will_tick_this_tick(pos, REPEATER, self.current_tick) {
            let priority = if self.diode_should_prioritize(pos, state) {
                TickPriority::ExtremelyHigh
            } else if on {
                TickPriority::VeryHigh
            } else {
                TickPriority::High
            };
            self.schedule(pos, REPEATER, self.repeater_delay(state), priority);
        }
    }

    /// MC's `DiodeBlock.tick` (repeater). The flag-2 state write triggers
    /// `DiodeBlock.onPlace` (LevelChunk.setBlockState calls onPlace on every
    /// state write) which runs `updateNeighborsInFront` — that is how the
    /// output side is notified without a full neighborChanged pass.
    fn repeater_tick(&mut self, pos: BlockPos, state: BlockState) {
        if self.repeater_is_locked(pos, state) {
            return;
        }
        let want_on = self.diode_input_signal(pos, state) > 0;
        if self.bool_val(state, "powered") && !want_on {
            let new_state = self.set_bool(state, "powered", false);
            self.set_block_quiet(pos, new_state);
            self.update_neighbors_in_front(pos, new_state);
        } else if !self.bool_val(state, "powered") {
            let new_state = self.set_bool(state, "powered", true);
            self.set_block_quiet(pos, new_state);
            self.update_neighbors_in_front(pos, new_state);
            if !want_on {
                self.schedule(pos, REPEATER, self.repeater_delay(state), TickPriority::VeryHigh);
            }
        }
    }

    /// Place a diode (MC `setPlacedBy` kick: schedule 1 if `shouldTurnOn`).
    pub fn place_diode(&mut self, pos: BlockPos, state: BlockState) {
        self.world.set_block(pos, state);
        let should = if state.block_id == COMPARATOR {
            self.comparator_should_turn_on(pos, state)
        } else {
            self.diode_input_signal(pos, state) > 0
        };
        if should {
            self.schedule(pos, state.block_id, DIODE_PLACE_KICK, TickPriority::Normal);
        }
    }

    /// Player interaction: cycle repeater delay 1→2→3→4→1. MC flag 3 write
    /// also fires `onPlace` → `updateNeighborsInFront`.
    pub fn cycle_repeater_delay(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        if state.block_id != REPEATER {
            return;
        }
        let delay = self.u_val(state, "delay");
        let next = if delay >= 4 { 1 } else { delay + 1 };
        let new_state = self.set_u(state, "delay", next);
        self.set_block_updated(pos, new_state);
        self.update_neighbors_in_front(pos, new_state);
    }

    // === Diodes: comparator ==================================================

    fn comparator_should_turn_on(&self, pos: BlockPos, state: BlockState) -> bool {
        let i = self.comparator_input_signal(pos, state);
        if i == 0 {
            return false;
        }
        let j = self.diode_alternate_signal(pos, state, false);
        i > j || (i == j && self.u_val(state, "mode") == 0)
    }

    /// MC's `ComparatorBlock.getInputSignal` (container read-through).
    fn comparator_input_signal(&self, pos: BlockPos, state: BlockState) -> u8 {
        let mut i = self.diode_input_signal(pos, state);
        let dir = self.facing_h(state);
        let front = Self::offset(pos, dir);
        if let Some(&v) = self.state.analog_outputs.get(&front) {
            i = v;
        } else if i < 15 && self.is_conductor(self.state(front)) {
            let front2 = Self::offset(front, dir);
            // Item frames deferred to Phase 3; container read-through kept.
            if let Some(&v) = self.state.analog_outputs.get(&front2) {
                i = v;
            }
        }
        i
    }

    fn comparator_calculate_output(&self, pos: BlockPos, state: BlockState) -> u8 {
        let i = self.comparator_input_signal(pos, state);
        if i == 0 {
            return 0;
        }
        let j = self.diode_alternate_signal(pos, state, false);
        if j > i {
            return 0;
        }
        if self.u_val(state, "mode") == 1 {
            i - j // SUBTRACT
        } else {
            i
        }
    }

    /// MC's `ComparatorBlock.checkTickOnNeighbor`.
    fn comparator_check_tick(&mut self, pos: BlockPos, state: BlockState) {
        if self.scheduler.will_tick_this_tick(pos, COMPARATOR, self.current_tick) {
            return;
        }
        let new_out = self.comparator_calculate_output(pos, state);
        let cur_out = self.state.comparator_outputs.get(&pos).copied().unwrap_or(0);
        if new_out != cur_out || self.bool_val(state, "powered") != self.comparator_should_turn_on(pos, state) {
            let priority = if self.diode_should_prioritize(pos, state) {
                TickPriority::High
            } else {
                TickPriority::Normal
            };
            self.schedule(pos, COMPARATOR, COMPARATOR_DELAY, priority);
        }
    }

    /// MC's `ComparatorBlock.tick` → `refreshOutputState`. The flag-2 state
    /// write fires `onPlace` → `updateNeighborsInFront`, then the explicit
    /// call at the end of `refreshOutputState` runs it again.
    fn comparator_tick(&mut self, pos: BlockPos, state: BlockState) {
        let new_out = self.comparator_calculate_output(pos, state);
        let old_out = self.state.comparator_outputs.get(&pos).copied().unwrap_or(0);
        self.state.comparator_outputs.insert(pos, new_out);
        if old_out != new_out || self.u_val(state, "mode") == 0 {
            let should = self.comparator_should_turn_on(pos, state);
            let was = self.bool_val(state, "powered");
            let mut new_state = state;
            if was && !should {
                new_state = self.set_bool(new_state, "powered", false);
                self.set_block_quiet(pos, new_state);
                self.update_neighbors_in_front(pos, new_state); // onPlace path
            } else if !was && should {
                new_state = self.set_bool(new_state, "powered", true);
                self.set_block_quiet(pos, new_state);
                self.update_neighbors_in_front(pos, new_state); // onPlace path
            }
            self.update_neighbors_in_front(pos, new_state);
        }
    }

    /// Player interaction: cycle comparator mode. MC flag-2 write fires
    /// `onPlace` → `updateNeighborsInFront`, then `refreshOutputState`.
    pub fn cycle_comparator_mode(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        if state.block_id != COMPARATOR {
            return;
        }
        let new_state = self.set_u(state, "mode", if self.u_val(state, "mode") == 0 { 1 } else { 0 });
        self.set_block_quiet(pos, new_state);
        self.update_neighbors_in_front(pos, new_state); // onPlace path
        self.comparator_tick(pos, new_state);
    }

    /// Set the analog (comparator) signal a container at `pos` emits.
    pub fn set_analog_output(&mut self, pos: BlockPos, signal: u8) {
        if signal == 0 {
            self.state.analog_outputs.remove(&pos);
        } else {
            self.state.analog_outputs.insert(pos, signal);
        }
    }

    /// Set the number of entities touching the block at `pos` (plates,
    /// wooden buttons, tripwire). The entity phase supplies real values.
    pub fn set_entity_count(&mut self, pos: BlockPos, count: u32) {
        if count == 0 {
            self.state.entity_counts.remove(&pos);
        } else {
            self.state.entity_counts.insert(pos, count);
        }
    }

    // === Observer =============================================================

    fn observer_tick(&mut self, pos: BlockPos, state: BlockState) {
        let new_state;
        if self.bool_val(state, "powered") {
            new_state = self.set_bool(state, "powered", false);
            self.set_block_quiet(pos, new_state);
        } else {
            new_state = self.set_bool(state, "powered", true);
            self.set_block_quiet(pos, new_state);
            self.schedule(pos, OBSERVER, OBSERVER_PULSE, TickPriority::Normal);
        }
        // MC notifies the observed block (behind the facing) using the
        // original state's facing.
        self.observer_update_observed(pos, state);
        let _ = new_state;
    }

    fn observer_update_observed(&mut self, pos: BlockPos, state: BlockState) {
        let dir = self.facing_all(state);
        let target = Self::offset(pos, dir.opposite());
        self.on_neighbor_changed(target);
        for d in Direction::ALL {
            if d != dir {
                self.on_neighbor_changed(Self::offset(target, d));
            }
        }
    }

    // === Buttons / lever ======================================================

    fn button_ticks(block: BlockId) -> u32 {
        if block == STONE_BUTTON {
            BUTTON_STONE_TICKS
        } else {
            BUTTON_WOOD_TICKS
        }
    }

    /// Player presses a button (MC `press`).
    pub fn press_button(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        if state.block_id != STONE_BUTTON && state.block_id != OAK_BUTTON {
            return;
        }
        if self.bool_val(state, "powered") {
            return;
        }
        let new_state = self.set_bool(state, "powered", true);
        self.set_block_updated(pos, new_state);
        self.attachment_update_neighbors(pos, new_state);
        self.schedule(
            pos,
            state.block_id,
            Self::button_ticks(state.block_id),
            TickPriority::Normal,
        );
    }

    /// MC's `ButtonBlock.checkPressed` (arrows represented by entity counts).
    fn button_check_pressed(&mut self, pos: BlockPos, state: BlockState) {
        let arrow_activatable = state.block_id == OAK_BUTTON;
        let pressed = arrow_activatable && self.state.entity_counts.get(&pos).copied().unwrap_or(0) > 0;
        let was = self.bool_val(state, "powered");
        if pressed != was {
            let new_state = self.set_bool(state, "powered", pressed);
            self.set_block_updated(pos, new_state);
            self.attachment_update_neighbors(pos, state);
        }
        if pressed {
            self.schedule(
                pos,
                state.block_id,
                Self::button_ticks(state.block_id),
                TickPriority::Normal,
            );
        }
    }

    /// Lever toggle (MC `pull`).
    pub fn toggle_lever(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        if state.block_id != LEVER {
            return;
        }
        let new_state = self.set_bool(state, "powered", !self.bool_val(state, "powered"));
        self.set_block_updated(pos, new_state);
        self.attachment_update_neighbors(pos, new_state);
    }

    /// MC's `updateNeighbours` for buttons/levers: self + attached block.
    fn attachment_update_neighbors(&mut self, pos: BlockPos, state: BlockState) {
        let dir = self.attached_direction(state).opposite();
        self.update_neighbors_at(pos);
        self.update_neighbors_at(Self::offset(pos, dir));
    }

    // === Pressure plates =======================================================

    fn plate_signal(&self, state: BlockState) -> u8 {
        match state.block_id {
            LIGHT_WEIGHTED_PRESSURE_PLATE | HEAVY_WEIGHTED_PRESSURE_PLATE => {
                self.u_val(state, "power")
            }
            _ => {
                if self.bool_val(state, "powered") {
                    15
                } else {
                    0
                }
            }
        }
    }

    fn plate_signal_strength(&self, pos: BlockPos, state: BlockState) -> u8 {
        let count = self.state.entity_counts.get(&pos).copied().unwrap_or(0);
        match state.block_id {
            LIGHT_WEIGHTED_PRESSURE_PLATE => {
                let c = count.min(15);
                if c > 0 {
                    (((c as f32 / 15.0) * 15.0).ceil()) as u8
                } else {
                    0
                }
            }
            HEAVY_WEIGHTED_PRESSURE_PLATE => {
                let c = count.min(150);
                if c > 0 {
                    (((c as f32 / 150.0) * 15.0).ceil()) as u8
                } else {
                    0
                }
            }
            _ => {
                if count > 0 {
                    15
                } else {
                    0
                }
            }
        }
    }

    /// Entity steps on a plate (MC `entityInside`).
    pub fn plate_entity_inside(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        let i = self.plate_signal(state);
        if i == 0 {
            self.plate_check_pressed(pos, state, i);
        }
    }

    /// MC's `BasePressurePlateBlock.checkPressed`.
    fn plate_check_pressed(&mut self, pos: BlockPos, state: BlockState, i: u8) {
        let j = self.plate_signal_strength(pos, state);
        let was_powered = i > 0;
        let is_powered = j > 0;
        if i != j {
            let new_state = match state.block_id {
                LIGHT_WEIGHTED_PRESSURE_PLATE | HEAVY_WEIGHTED_PRESSURE_PLATE => {
                    self.set_u(state, "power", j)
                }
                _ => self.set_bool(state, "powered", j > 0),
            };
            self.set_block_quiet(pos, new_state);
            // MC's updateNeighbours: plate pos + block below.
            self.update_neighbors_at(pos);
            self.update_neighbors_at(Self::offset(pos, Direction::Down));
        }
        let _ = (was_powered, is_powered); // sounds only
        if is_powered {
            let delay = match state.block_id {
                LIGHT_WEIGHTED_PRESSURE_PLATE | HEAVY_WEIGHTED_PRESSURE_PLATE => {
                    WEIGHTED_PLATE_PRESS_TICKS
                }
                _ => PLATE_PRESS_TICKS,
            };
            self.schedule(pos, state.block_id, delay, TickPriority::Normal);
        }
    }

    // === Tripwire + hook =======================================================

    fn tripwire_should_connect(&self, pos: BlockPos, dir: Direction) -> bool {
        let npos = Self::offset(pos, dir);
        let s = self.state(npos);
        if s.block_id == TRIPWIRE_HOOK {
            self.facing_h(s) == dir.opposite()
        } else {
            s.block_id == TRIPWIRE
        }
    }

    /// Place tripwire (MC `getStateForPlacement` + `onPlace`).
    pub fn place_tripwire(&mut self, pos: BlockPos) {
        let mut state = self.registry.default_state(TRIPWIRE);
        for &dir in &Direction::HORIZONTAL {
            state = self.set_bool(state, side_name(dir), self.tripwire_should_connect(pos, dir));
        }
        self.world.set_block(pos, state);
        self.tripwire_update_source(pos, state);
    }

    /// Break tripwire (MC `affectNeighborsAfterRemoval` — pulses hooks ON).
    pub fn remove_tripwire(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        if state.block_id != TRIPWIRE {
            return;
        }
        self.world.set_block(pos, BlockState::AIR);
        self.tripwire_update_source(pos, self.set_bool(state, "powered", true));
    }

    /// Disarm with shears (MC `playerWillBreak`).
    pub fn disarm_tripwire(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        if state.block_id == TRIPWIRE {
            self.set_block_quiet(pos, self.set_bool(state, "disarmed", true));
        }
    }

    /// Entity touches the wire (MC `entityInside`).
    pub fn tripwire_entity_inside(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        if state.block_id == TRIPWIRE && !self.bool_val(state, "powered") {
            self.tripwire_check_pressed(pos);
        }
    }

    /// MC's `TripWireBlock.checkPressed`.
    fn tripwire_check_pressed(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        let was = self.bool_val(state, "powered");
        let pressed = self.state.entity_counts.get(&pos).copied().unwrap_or(0) > 0;
        let mut state = state;
        if pressed != was {
            state = self.set_bool(state, "powered", pressed);
            self.set_block_updated(pos, state);
            self.tripwire_update_source(pos, state);
        }
        if pressed {
            self.schedule(pos, TRIPWIRE, TRIPWIRE_RECHECK, TickPriority::Normal);
        }
    }

    /// MC's `TripWireBlock.updateSource` — scans SOUTH and WEST for the hook.
    fn tripwire_update_source(&mut self, pos: BlockPos, wire_state: BlockState) {
        for dir in [Direction::South, Direction::West] {
            let mut k = 1i32;
            while k < 42 {
                let p = Self::step(pos, dir, k);
                let s = self.state(p);
                if s.block_id == TRIPWIRE_HOOK {
                    if self.facing_h(s) == dir.opposite() {
                        self.hook_calculate_state(p, s, false, true, k, Some(wire_state));
                    }
                    break;
                } else if s.block_id == TRIPWIRE {
                    k += 1;
                } else {
                    break;
                }
            }
        }
    }

    fn step(pos: BlockPos, dir: Direction, k: i32) -> BlockPos {
        let n = dir.normal();
        [pos[0] + n.x * k, pos[1] + n.y * k, pos[2] + n.z * k]
    }

    /// MC's `TripWireHookBlock.calculateState`. `distance` 0 = none.
    fn hook_calculate_state(
        &mut self,
        hook_pos: BlockPos,
        hook_state: BlockState,
        being_removed: bool,
        update_neighbors: bool,
        distance: i32,
        wire_override: Option<BlockState>,
    ) {
        let dir = self.facing_h(hook_state);
        let old_attached = self.bool_val(hook_state, "attached");
        let old_powered = self.bool_val(hook_state, "powered");
        let mut attached = !being_removed;
        let mut powered = false;
        let mut other_hook_dist = 0i32;
        let mut cached: [Option<BlockState>; 42] = [None; 42];

        for k in 1..42 {
            let p = Self::step(hook_pos, dir, k);
            let mut s = self.state(p);
            if s.block_id == TRIPWIRE_HOOK {
                if self.facing_h(s) == dir.opposite() {
                    other_hook_dist = k;
                }
                break;
            }
            if s.block_id != TRIPWIRE && k != distance {
                cached[k as usize] = None;
                attached = false;
            } else {
                if k == distance {
                    if let Some(ov) = wire_override {
                        s = ov;
                    }
                }
                let armed = !self.bool_val(s, "disarmed");
                let wire_on = self.bool_val(s, "powered");
                powered |= armed && wire_on;
                cached[k as usize] = Some(s);
                if k == distance {
                    self.schedule(hook_pos, TRIPWIRE_HOOK, TRIPWIRE_RECHECK, TickPriority::Normal);
                    attached &= armed;
                }
            }
        }

        attached &= other_hook_dist > 1;
        powered &= attached;
        let new_state = self.set_bool(
            self.set_bool(self.registry.default_state(TRIPWIRE_HOOK), "attached", attached),
            "powered",
            powered,
        );

        if other_hook_dist > 0 {
            let p2 = Self::step(hook_pos, dir, other_hook_dist);
            let s2 = self.set_u(new_state, "facing", dir.opposite().h_raw());
            self.set_block_updated(p2, s2);
            self.hook_notify_neighbors(p2, dir.opposite());
        }
        if !being_removed {
            let s = self.set_u(new_state, "facing", dir.h_raw());
            self.set_block_updated(hook_pos, s);
            if update_neighbors {
                self.hook_notify_neighbors(hook_pos, dir);
            }
        }
        let _ = (old_attached, old_powered); // sound events only
        if old_attached != attached {
            for l in 1..other_hook_dist.max(1) {
                if other_hook_dist == 0 {
                    break;
                }
                if cached[l as usize].is_some() {
                    let p = Self::step(hook_pos, dir, l);
                    let cur = self.state(p);
                    if cur.block_id == TRIPWIRE || cur.block_id == TRIPWIRE_HOOK {
                        self.set_block_updated(p, self.set_bool(cur, "attached", attached));
                    }
                }
            }
        }
    }

    fn hook_notify_neighbors(&mut self, pos: BlockPos, dir: Direction) {
        self.update_neighbors_at(pos);
        self.update_neighbors_at(Self::offset(pos, dir.opposite()));
    }

    // === Target ================================================================

    /// Projectile hit (MC `onProjectileHit` + `updateRedstoneOutput`).
    /// `frac` is the hit position's fractional part within the block; `axis`
    /// the face axis hit; `is_arrow` selects the 20 vs 8 tick duration.
    pub fn target_hit(&mut self, pos: BlockPos, frac: [f64; 3], axis: char, is_arrow: bool) -> u8 {
        let state = self.state(pos);
        if state.block_id != TARGET {
            return 0;
        }
        let strength = target_strength(frac, axis);
        let duration = if is_arrow { TARGET_TICKS_ARROW } else { TARGET_TICKS_OTHER };
        if !self.scheduler.has_scheduled_tick(pos, TARGET) {
            self.set_block_updated(pos, self.set_u(state, "power", strength));
            self.schedule(pos, TARGET, duration, TickPriority::Normal);
        }
        strength
    }

    // === Daylight detector ======================================================

    /// MC's `updateSignalStrength`. `sun_angle_deg` = environment SUN_ANGLE.
    pub fn daylight_update(
        &mut self,
        pos: BlockPos,
        sky_brightness: i32,
        sky_darken: i32,
        sun_angle_deg: f32,
    ) {
        let state = self.state(pos);
        if state.block_id != DAYLIGHT_DETECTOR {
            return;
        }
        let mut i = sky_brightness - sky_darken;
        if self.bool_val(state, "inverted") {
            i = 15 - i;
        } else if i > 0 {
            let mut f = sun_angle_deg * std::f32::consts::PI / 180.0;
            let target = if f < std::f32::consts::PI {
                0.0f32
            } else {
                2.0 * std::f32::consts::PI
            };
            f += (target - f) * 0.2;
            i = ((i as f32) * f.cos()).round() as i32;
        }
        let i = i.clamp(0, 15) as u8;
        if self.u_val(state, "power") != i {
            self.set_block_updated(pos, self.set_u(state, "power", i));
        }
    }

    /// Player toggles inversion (MC `useWithoutItem`).
    pub fn daylight_invert(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        if state.block_id == DAYLIGHT_DETECTOR {
            let new_state = self.set_bool(state, "inverted", !self.bool_val(state, "inverted"));
            self.set_block_quiet(pos, new_state);
        }
    }

    // === Note block ==============================================================

    fn note_play(&mut self, pos: BlockPos, state: BlockState) {
        // MC requires air above (unless mob-head instrument); we keep the check.
        let above_air = self.state(Self::offset(pos, Direction::Up)).is_air();
        let instrument = self.u_val(state, "instrument");
        if instrument >= 16 || above_air {
            let note = self.u_val(state, "note");
            self.state.note_events.push((pos, instrument, note));
        }
    }

    /// Player tunes the note block (MC `useWithoutItem`: cycle note + play).
    pub fn tune_note(&mut self, pos: BlockPos) {
        let state = self.state(pos);
        if state.block_id != NOTE_BLOCK {
            return;
        }
        let note = self.u_val(state, "note");
        let next = if note >= 24 { 0 } else { note + 1 };
        let new_state = self.set_u(state, "note", next);
        self.set_block_updated(pos, new_state);
        self.note_play(pos, new_state);
    }

    // === TNT =====================================================================

    fn prime_tnt(&mut self, pos: BlockPos) {
        self.state.primed_tnt.push(pos);
        self.set_block_updated(pos, BlockState::AIR);
    }

    // === Doors ====================================================================

    fn door_neighbor_changed(&mut self, pos: BlockPos, state: BlockState) {
        let half_lower = self.u_val(state, "half") == 1;
        let other = Self::offset(pos, if half_lower { Direction::Up } else { Direction::Down });
        let powered = self.has_neighbor_signal(pos) || self.has_neighbor_signal(other);
        if powered != self.bool_val(state, "powered") {
            let new_state = self.set_bool(self.set_bool(state, "powered", powered), "open", powered);
            self.set_block_quiet(pos, new_state);
        }
    }

    // === Piston entry point (impl in piston.rs) ====================================

    /// MC's `PistonBaseBlock.checkIfExtend` — implemented in `piston.rs`.
    pub(crate) fn piston_check_if_extend(&mut self, pos: BlockPos, state: BlockState) {
        crate::piston::piston_check_if_extend(self, pos, state);
    }
}

fn side_name(dir: Direction) -> &'static str {
    match dir {
        Direction::North => "north",
        Direction::East => "east",
        Direction::South => "south",
        Direction::West => "west",
        _ => "north",
    }
}

/// MC's `TargetBlock.getRedstoneStrength`.
pub fn target_strength(frac: [f64; 3], axis: char) -> u8 {
    let dx = (frac[0] - 0.5).abs();
    let dy = (frac[1] - 0.5).abs();
    let dz = (frac[2] - 0.5).abs();
    let d = match axis {
        'y' | 'Y' => dx.max(dz),
        'z' | 'Z' => dx.max(dy),
        _ => dy.max(dz),
    };
    let t = ((0.5 - d) / 0.5).clamp(0.0, 1.0);
    let v = (15.0 * t).ceil() as u8;
    v.max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::{BlockBehaviorRegistry, BlockWorld};

    #[derive(Default)]
    struct TestWorld {
        blocks: std::collections::HashMap<BlockPos, BlockState>,
    }

    impl BlockWorld for TestWorld {
        fn get_block(&self, pos: BlockPos) -> BlockState {
            self.blocks.get(&pos).copied().unwrap_or(BlockState::AIR)
        }
        fn set_block(&mut self, pos: BlockPos, state: BlockState) {
            self.blocks.insert(pos, state);
        }
    }

    fn bs(id: u16, data: u16) -> BlockState {
        BlockState::new(BlockId(id), data)
    }

    fn floor(world: &mut TestWorld, x0: i32, x1: i32, z0: i32, z1: i32) {
        for x in x0..=x1 {
            for z in z0..=z1 {
                world.set_block([x, 0, z], bs(1, 0)); // stone
            }
        }
    }

    fn drive(world: &mut TestWorld, reg: &BlockRegistry, behaviors: &BlockBehaviorRegistry, sched: &mut TickScheduler, state: &mut RedstoneState, start: u64, duration: u64) {
        for t in start..start + duration {
            let due = sched.collect_due(t, 65536);
            let mut sim = RedstoneSim::new(world, reg, behaviors, sched, state, t);
            for st in due {
                sim.tick(st.pos);
            }
        }
    }

    fn u(reg: &BlockRegistry, state: BlockState, name: &str) -> u8 {
        reg.state_definition(state.block_id).get_by_name(state.state_data, name).unwrap_or(0)
    }

    fn boolv(reg: &BlockRegistry, state: BlockState, name: &str) -> bool {
        u(reg, state, name) == 0
    }

    fn set_prop(reg: &BlockRegistry, state: BlockState, name: &str, v: u8) -> BlockState {
        let sd = reg.state_definition(state.block_id).set_by_name(state.state_data, name, v).unwrap();
        BlockState::new(state.block_id, sd)
    }

    fn with_sim<R>(
        world: &mut TestWorld,
        reg: &BlockRegistry,
        behaviors: &BlockBehaviorRegistry,
        sched: &mut TickScheduler,
        state: &mut RedstoneState,
        t: u64,
        f: impl FnOnce(&mut RedstoneSim) -> R,
    ) -> R {
        let mut sim = RedstoneSim::new(world, reg, behaviors, sched, state, t);
        f(&mut sim)
    }

    // === Wire ================================================================

    #[test]
    fn wire_power_decays_from_redstone_block() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 18, -1, 1);
        for x in 1..=17 {
            world.set_block([x, 1, 0], reg.default_state(REDSTONE_WIRE));
        }
        // Power source placement triggers the cascade.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([0, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        for x in 1..=15u8 {
            assert_eq!(
                u(&reg, world.get_block([x as i32, 1, 0]), "power"),
                16 - x,
                "wire at x={x}"
            );
        }
        assert_eq!(u(&reg, world.get_block([16, 1, 0]), "power"), 0);
        assert_eq!(u(&reg, world.get_block([17, 1, 0]), "power"), 0);
    }

    #[test]
    fn wire_connections_form_line() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 4, -1, 1);
        for x in 0..=3 {
            with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
                sim.place_wire([x, 1, 0]);
            });
        }
        // Middle wire: east+west only.
        let mid = world.get_block([1, 1, 0]);
        assert_eq!(u(&reg, mid, "east"), SIDE_SIDE);
        assert_eq!(u(&reg, mid, "west"), SIDE_SIDE);
        assert_eq!(u(&reg, mid, "north"), SIDE_NONE);
        assert_eq!(u(&reg, mid, "south"), SIDE_NONE);
        // End wire (x=0): east + implicit west (E-W line rule).
        let end = world.get_block([0, 1, 0]);
        assert_eq!(u(&reg, end, "east"), SIDE_SIDE);
        assert_eq!(u(&reg, end, "west"), SIDE_SIDE);
    }

    #[test]
    fn wire_powers_lamp() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 3, -1, 1);
        world.set_block([1, 1, 0], reg.default_state(REDSTONE_WIRE));
        world.set_block([2, 1, 0], reg.default_state(REDSTONE_LAMP));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([0, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        // Wire gets power 15; lamp adjacent to powered wire lights instantly.
        assert_eq!(u(&reg, world.get_block([1, 1, 0]), "power"), 15);
        assert!(boolv(&reg, world.get_block([2, 1, 0]), "lit"));
        // Off after 4 ticks once power removed.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.set_block_updated([0, 1, 0], BlockState::AIR);
        });
        assert!(boolv(&reg, world.get_block([2, 1, 0]), "lit"), "stays lit during delay");
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, 5);
        assert!(!boolv(&reg, world.get_block([2, 1, 0]), "lit"));
    }

    #[test]
    fn lever_and_button_output() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 4, -1, 2);
        // Wire directly above the lever (weak power from lever).
        world.set_block([1, 2, 1], reg.default_state(REDSTONE_WIRE));
        // Lever on floor beneath the wire.
        world.set_block([1, 1, 1], reg.default_state(LEVER));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.toggle_lever([1, 1, 1]);
        });
        assert!(boolv(&reg, world.get_block([1, 1, 1]), "powered"));
        assert_eq!(u(&reg, world.get_block([1, 2, 1]), "power"), 15);
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.toggle_lever([1, 1, 1]);
        });
        assert_eq!(u(&reg, world.get_block([1, 2, 1]), "power"), 0);

        // Stone button: powers for 20 ticks.
        world.set_block([1, 1, 2], reg.default_state(STONE_BUTTON));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 2, |sim| {
            sim.press_button([1, 1, 2]);
        });
        assert!(boolv(&reg, world.get_block([1, 1, 2]), "powered"));
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 2, 21);
        assert!(!boolv(&reg, world.get_block([1, 1, 2]), "powered"), "released at +20");
    }

    #[test]
    fn pressure_plates() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 3, -1, 2);
        world.set_block([0, 1, 0], reg.default_state(STONE_PRESSURE_PLATE));
        world.set_block([1, 1, 1], reg.default_state(LIGHT_WEIGHTED_PRESSURE_PLATE));
        world.set_block([2, 1, 2], reg.default_state(HEAVY_WEIGHTED_PRESSURE_PLATE));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_entity_count([0, 1, 0], 1);
            sim.plate_entity_inside([0, 1, 0]);
            sim.set_entity_count([1, 1, 1], 5);
            sim.plate_entity_inside([1, 1, 1]);
            sim.set_entity_count([2, 1, 2], 60);
            sim.plate_entity_inside([2, 1, 2]);
        });
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "powered"));
        // Light plate: ceil(5/15*15) = 5.
        assert_eq!(u(&reg, world.get_block([1, 1, 1]), "power"), 5);
        // Heavy plate: ceil(60/150*15) = 6.
        assert_eq!(u(&reg, world.get_block([2, 1, 2]), "power"), 6);
        // Entities leave; scheduled rechecks turn plates off.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.set_entity_count([0, 1, 0], 0);
            sim.set_entity_count([1, 1, 1], 0);
            sim.set_entity_count([2, 1, 2], 0);
        });
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, 25);
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "powered"));
        assert_eq!(u(&reg, world.get_block([1, 1, 1]), "power"), 0);
        assert_eq!(u(&reg, world.get_block([2, 1, 2]), "power"), 0);
    }

    // === Torch ===============================================================

    #[test]
    fn torch_turns_off_when_powered_and_back_on() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        world.set_block([0, 0, 0], bs(1, 0));
        world.set_block([0, 1, 0], reg.default_state(REDSTONE_TORCH)); // lit
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "lit"));
        // MC delivers the off-update via neighborChanged on the torch, which
        // only fires when one of the torch's own 6 neighbors changes. A
        // redstone block placed diagonally (adjacent to the block below)
        // never notifies the torch in vanilla either, so the parity-correct
        // layout powers the attachment block directly.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([0, 0, 0], reg.default_state(REDSTONE_BLOCK));
        });
        // Torch still lit until its tick (delay 2).
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "lit"));
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, 3);
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "lit"));
        // Remove power → relights after 2 ticks.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 4, |sim| {
            sim.set_block_updated([0, 0, 0], bs(1, 0));
        });
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 4, 3);
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "lit"));
    }

    #[test]
    fn torch_burnout_after_rapid_toggles() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        world.set_block([0, 0, 0], bs(1, 0));
        world.set_block([0, 1, 0], reg.default_state(REDSTONE_TORCH));
        // Rapidly flip power on the block beneath the torch 16 times
        // (8 off-toggles within 60 ticks → burnout).
        let mut t = 0u64;
        for i in 0..16 {
            let on = i % 2 == 0;
            with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, t, |sim| {
                if on {
                    sim.set_block_updated([0, 0, 0], reg.default_state(REDSTONE_BLOCK));
                } else {
                    sim.set_block_updated([0, 0, 0], bs(1, 0));
                }
            });
            drive(&mut world, &reg, &behaviors, &mut sched, &mut state, t, 3);
            t += 3;
        }
        // After >= 8 toggles within 60 ticks the torch is burned out: it stays
        // off even without input power, with a 160-tick restart scheduled.
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "lit"));
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, t, 30);
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "lit"), "still burned out");
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, t + 30, 140);
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "lit"), "restarts after 160");
    }

    // === Repeater ==============================================================

    fn wire_powered(world: &mut TestWorld, reg: &BlockRegistry, pos: BlockPos) -> bool {
        world.get_block(pos).block_id == REDSTONE_WIRE && {
            let s = world.get_block(pos);
            // Use power via registry-free check: state_data low... use helper
            reg.state_definition(REDSTONE_WIRE).get_by_name(s.state_data, "power").unwrap_or(0) > 0
        }
    }

    #[test]
    fn repeater_propagates_with_delay_and_lock() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 6, -2, 2);
        // Line along x: input wire at x=0, repeater at x=1 with FACING=west
        // (MC reads its input on the FACING side, outputs to the opposite
        // side → powers wire at x=2).
        world.set_block([0, 1, 0], reg.default_state(REDSTONE_WIRE));
        let rep = set_prop(&reg, reg.default_state(REPEATER), "facing", 2); // west
        world.set_block([1, 1, 0], rep);
        world.set_block([2, 1, 0], reg.default_state(REDSTONE_WIRE));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([-1, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        // Input wire powered; repeater not yet (delay 2).
        assert!(wire_powered(&mut world, &reg, [0, 1, 0]));
        assert!(!boolv(&reg, world.get_block([1, 1, 0]), "powered"));
        assert!(!wire_powered(&mut world, &reg, [2, 1, 0]));
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, 3);
        assert!(boolv(&reg, world.get_block([1, 1, 0]), "powered"));
        assert!(wire_powered(&mut world, &reg, [2, 1, 0]));

        // Lock: powered repeater from the side freezes the state. The locker
        // must actually be powered (it needs its own +2 tick) before the
        // input is removed, otherwise the main repeater turns off first.
        let locker = set_prop(&reg, reg.default_state(REPEATER), "facing", 1); // facing south
        world.set_block([1, 1, 1], locker);
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 3, |sim| {
            sim.set_block_updated([1, 1, 2], reg.default_state(REDSTONE_BLOCK));
        });
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 3, 3);
        assert!(boolv(&reg, world.get_block([1, 1, 1]), "powered"), "locker powered");
        // Remove input: locked repeater keeps output.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 6, |sim| {
            sim.set_block_updated([-1, 1, 0], BlockState::AIR);
        });
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 6, 10);
        assert!(boolv(&reg, world.get_block([1, 1, 0]), "powered"), "locked: stays on");
        assert!(wire_powered(&mut world, &reg, [2, 1, 0]));
    }

    // === Comparator =============================================================

    #[test]
    fn comparator_compare_and_subtract() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -2, 6, -2, 14);
        // Comparator at origin with FACING=east (MC reads its input on the
        // FACING side), reading container signal 9 from [1,1,0]; output
        // exits the opposite (west) side into the wire at [-1,1,0].
        let comp = set_prop(&reg, reg.default_state(COMPARATOR), "facing", 3);
        world.set_block([0, 1, 0], comp);
        world.set_block([1, 1, 0], bs(1, 0)); // stone (conductor/container site)
        // Output wire behind the comparator.
        world.set_block([-1, 1, 0], reg.default_state(REDSTONE_WIRE));
        // Side-input wire (south side of the comparator position).
        world.set_block([0, 1, 1], reg.default_state(REDSTONE_WIRE));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_analog_output([1, 1, 0], 9);
            sim.update_neighbors_at([1, 1, 0]);
        });
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, 3);
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "powered"));
        let out = world.get_block([-1, 1, 0]);
        assert_eq!(u(&reg, out, "power"), 9, "compare passes input through");

        // Switch to subtract mode. The side wire must be genuinely powered
        // (MC recomputes floating wires to 0 on any update): build a decay
        // chain, redstone block at z=13 → wire z=12 is 15 … wire z=1 is 4.
        for z in 2..=12 {
            world.set_block([0, 1, z], reg.default_state(REDSTONE_WIRE));
        }
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 10, |sim| {
            sim.set_block_updated([0, 1, 13], reg.default_state(REDSTONE_BLOCK));
        });
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 10, 3);
        assert_eq!(u(&reg, world.get_block([0, 1, 1]), "power"), 4, "decay chain");
        // Compare mode: input 9 > side 4 → output unchanged.
        assert_eq!(u(&reg, world.get_block([-1, 1, 0]), "power"), 9);
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 13, |sim| {
            sim.cycle_comparator_mode([0, 1, 0]);
        });
        assert_eq!(u(&reg, world.get_block([-1, 1, 0]), "power"), 5, "subtract 9-4");

        // Side > input → output 0. Move the block closer: z=5 → wire z=1 is 12.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 20, |sim| {
            sim.set_block_updated([0, 1, 13], BlockState::AIR);
            sim.set_block_updated([0, 1, 5], reg.default_state(REDSTONE_BLOCK));
        });
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 20, 5);
        assert_eq!(u(&reg, world.get_block([-1, 1, 0]), "power"), 0);
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "powered"));
    }

    // === Observer =================================================================

    #[test]
    fn observer_pulses_on_observed_change() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -3, 3, -1, 1);
        // Observer facing south (raw 3 in the 6-value facing property)
        // observes [0,1,1]; its output exits the opposite (north) face.
        let obs = set_prop(&reg, reg.default_state(OBSERVER), "facing", 3);
        world.set_block([0, 1, 0], obs);
        // Output wire behind (north of) the observer, lamp behind the wire.
        world.set_block([0, 1, -1], reg.default_state(REDSTONE_WIRE));
        world.set_block([0, 1, -2], reg.default_state(REDSTONE_LAMP));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([0, 1, 1], bs(1, 0));
        });
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "powered"), "not yet (delay 2)");
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, 3);
        // Pulse on at t=2; wire + lamp light in the same cascade.
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "powered"), "pulse on at +2");
        assert!(boolv(&reg, world.get_block([0, 1, -2]), "lit"), "lamp lit by pulse");
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 3, 3);
        // Pulse off at t=4.
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "powered"), "pulse off at +4");
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 6, 4);
        assert!(!boolv(&reg, world.get_block([0, 1, -2]), "lit"), "lamp off after delay 4");
    }

    // === TNT / doors ==============================================================

    #[test]
    fn tnt_primes_on_signal() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 2, -1, 1);
        world.set_block([0, 1, 0], reg.default_state(TNT));
        let primed = with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([1, 1, 0], reg.default_state(REDSTONE_BLOCK));
            sim.state.primed_tnt.clone()
        });
        assert_eq!(primed, vec![[0, 1, 0]]);
        assert!(world.get_block([0, 1, 0]).is_air());
    }

    #[test]
    fn door_opens_with_power() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -2, 3, -1, 1);
        // Door lower + upper halves.
        let lower = reg.default_state(OAK_DOOR); // half=lower default
        let upper = set_prop(&reg, lower, "half", 0); // top
        world.set_block([0, 1, 0], lower);
        world.set_block([0, 2, 0], upper);
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([1, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "open"));
        // MC: each half only reacts to its own neighborChanged; power the
        // upper half's side too.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([1, 2, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert!(boolv(&reg, world.get_block([0, 2, 0]), "open"), "upper half");
        // MC's DoorBlock.neighborChanged checks hasNeighborSignal on BOTH
        // half positions, so removing only the lower block keeps the door
        // open while the upper one is still powered.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.set_block_updated([1, 1, 0], BlockState::AIR);
        });
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "open"), "upper still powers it");
        // Remove the upper block: [1,2,0] notifies the UPPER half only (the
        // lower half at [0,1,0] is diagonal to it), so the lower half keeps
        // its stale open state — faithful to vanilla's update delivery.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.set_block_updated([1, 2, 0], BlockState::AIR);
        });
        assert!(!boolv(&reg, world.get_block([0, 2, 0]), "open"), "upper closes");
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "open"), "lower stale (no update)");
        // Any update reaching the lower half re-checks power and closes it.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 2, |sim| {
            sim.set_block_updated([1, 1, 0], reg.default_state(REDSTONE_BLOCK));
            sim.set_block_updated([1, 1, 0], BlockState::AIR);
        });
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "open"), "closes on re-check");
    }

    #[test]
    fn trapdoor_and_fence_gate_open() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 3, -1, 1);
        world.set_block([0, 1, 0], reg.default_state(OAK_TRAPDOOR));
        world.set_block([2, 1, 0], reg.default_state(OAK_FENCE_GATE));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([1, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "open"));
        assert!(boolv(&reg, world.get_block([2, 1, 0]), "open"));
    }

    #[test]
    fn hopper_disables_under_power() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 2, -1, 1);
        world.set_block([0, 1, 0], reg.default_state(HOPPER));
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "enabled"));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([1, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "enabled"));
    }

    // === Pistons =================================================================

    fn piston_st(reg: &BlockRegistry, facing_raw: u8) -> BlockState {
        set_prop(reg, reg.default_state(PISTON), "facing", facing_raw)
    }

    #[test]
    fn piston_pushes_single_block() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 5, -1, 1);
        // Piston at origin facing east (raw 5); stone in front.
        world.set_block([0, 1, 0], piston_st(&reg, 5));
        world.set_block([1, 1, 0], bs(1, 0));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([-1, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        // Stone moved one cell; head occupies the front cell.
        assert!(world.get_block([2, 1, 0]).block_id == BlockId(1));
        assert!(world.get_block([1, 1, 0]).block_id == PISTON_HEAD);
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "extended"));
    }

    #[test]
    fn piston_pushes_line_and_respects_limit() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 16, -1, 1);
        world.set_block([0, 1, 0], piston_st(&reg, 5));
        // 12 blocks = the maximum push depth.
        for x in 1..=12 {
            world.set_block([x, 1, 0], bs(1, 0));
        }
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([-1, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert!(world.get_block([13, 1, 0]).block_id == BlockId(1), "12th block pushed");
        assert!(world.get_block([1, 1, 0]).block_id == PISTON_HEAD);
        // 13 blocks cannot be pushed: piston refuses to extend.
        let mut world2 = TestWorld::default();
        let mut sched2 = TickScheduler::new();
        let mut state2 = RedstoneState::default();
        floor(&mut world2, -1, 17, -1, 1);
        world2.set_block([0, 1, 0], piston_st(&reg, 5));
        for x in 1..=13 {
            world2.set_block([x, 1, 0], bs(1, 0));
        }
        with_sim(&mut world2, &reg, &behaviors, &mut sched2, &mut state2, 0, |sim| {
            sim.set_block_updated([-1, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert!(!boolv(&reg, world2.get_block([0, 1, 0]), "extended"), "13 blocks block it");
        assert!(world2.get_block([13, 1, 0]).block_id == BlockId(1), "unmoved");
    }

    #[test]
    fn piston_destroys_and_blocks_reactions() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 5, -1, 1);
        world.set_block([0, 1, 0], piston_st(&reg, 5));
        // DESTROY reaction (redstone wire) in front, then stone behind it.
        world.set_block([1, 1, 0], reg.default_state(REDSTONE_WIRE));
        world.set_block([2, 1, 0], bs(1, 0));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([-1, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        // MC destroys the wire when the piston extends into it.
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "extended"));
        assert!(world.get_block([1, 1, 0]).block_id == PISTON_HEAD);
        assert!(world.get_block([2, 1, 0]).block_id == BlockId(1));
        // Obsidian cannot be pushed at all.
        let mut world2 = TestWorld::default();
        let mut sched2 = TickScheduler::new();
        let mut state2 = RedstoneState::default();
        floor(&mut world2, -1, 5, -1, 1);
        world2.set_block([0, 1, 0], piston_st(&reg, 5));
        world2.set_block([1, 1, 0], reg.default_state(OBSIDIAN));
        with_sim(&mut world2, &reg, &behaviors, &mut sched2, &mut state2, 0, |sim| {
            sim.set_block_updated([-1, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert!(!boolv(&reg, world2.get_block([0, 1, 0]), "extended"));
        assert!(world2.get_block([1, 1, 0]).block_id == OBSIDIAN);
    }

    #[test]
    fn piston_quasi_connectivity_and_retract() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -2, 5, -1, 1);
        world.set_block([0, 1, 0], piston_st(&reg, 5));
        world.set_block([1, 1, 0], bs(1, 0));
        // Power diagonally above-behind: quasi-connectivity (MC checks the
        // neighbors of the block above the piston). Vanilla does NOT notify
        // the piston from a diagonal placement (the classic BUD behavior),
        // so it stays retracted until any block update reaches it.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([-1, 2, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "extended"), "BUD: no update yet");
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([0, 1, 1], bs(1, 0));
        });
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "extended"), "QC extends on update");
        assert!(world.get_block([2, 1, 0]).block_id == BlockId(1));
        // Remove power → CONTRACT: head removed, base retracted; the pushed
        // block stays where it landed (regular piston). Again the diagonal
        // removal notifies no one, so deliver an update to the piston.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.set_block_updated([-1, 2, 0], BlockState::AIR);
        });
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "extended"), "still stale-extended");
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.set_block_updated([0, 1, 1], BlockState::AIR);
        });
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "extended"), "retracted");
        assert!(world.get_block([1, 1, 0]).is_air(), "head gone");
        assert!(world.get_block([2, 1, 0]).block_id == BlockId(1), "block stays");
    }

    // === Target / daylight ==========================================================

    #[test]
    fn target_hit_and_decay() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 2, -1, 1);
        world.set_block([0, 1, 0], reg.default_state(TARGET));
        let strength = with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.target_hit([0, 1, 0], [0.5, 0.9, 0.5], 'y', false)
        });
        assert_eq!(strength, 15);
        assert_eq!(u(&reg, world.get_block([0, 1, 0]), "power"), 15);
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, 9);
        assert_eq!(u(&reg, world.get_block([0, 1, 0]), "power"), 0, "off after 8 ticks");

        // Off-center hit on X face: deviation measured in y/z only.
        let strength = with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 10, |sim| {
            sim.target_hit([0, 1, 0], [0.5, 0.25, 0.5], 'x', true)
        });
        assert_eq!(strength, 8); // d=0.25 → ceil(15*0.5) = 8
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 10, 15);
        assert_eq!(u(&reg, world.get_block([0, 1, 0]), "power"), 8, "still on at 15<20");
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 25, 6);
        assert_eq!(u(&reg, world.get_block([0, 1, 0]), "power"), 0, "off after 20");
    }

    #[test]
    fn target_strength_values() {
        assert_eq!(target_strength([0.5, 0.5, 0.5], 'y'), 15);
        // X face: deviation measured in y/z only.
        assert_eq!(target_strength([0.5, 0.0, 0.5], 'x'), 1); // d=0.5 → ceil(0)=0 → min 1
        assert_eq!(target_strength([0.5, 0.25, 0.5], 'x'), 8); // d=0.25 → ceil(7.5)=8
        assert_eq!(target_strength([0.5, 0.9, 0.5], 'x'), 3); // d=0.4 → ceil(3)=3
    }

    #[test]
    fn daylight_detector_normal_and_inverted() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 2, -1, 1);
        world.set_block([0, 1, 0], reg.default_state(DAYLIGHT_DETECTOR));
        // MC formula: angle 0 → f stays 0 → cos=1 → 15.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.daylight_update([0, 1, 0], 15, 0, 0.0);
        });
        assert_eq!(u(&reg, world.get_block([0, 1, 0]), "power"), 15);
        // Angle 90°: f=π/2 → pulled 20% toward 0 → cos(0.4π)=0.309 → round(15*0.309)=5.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.daylight_update([0, 1, 0], 15, 0, 90.0);
        });
        assert_eq!(u(&reg, world.get_block([0, 1, 0]), "power"), 5);
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.daylight_invert([0, 1, 0]);
            sim.daylight_update([0, 1, 0], 15, 0, 0.0);
        });
        assert_eq!(u(&reg, world.get_block([0, 1, 0]), "power"), 0);
    }

    // === Note block ==================================================================

    #[test]
    fn note_block_plays_on_power_edge_and_tunes() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 2, -1, 1);
        world.set_block([0, 1, 0], reg.default_state(NOTE_BLOCK));
        let events = with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([1, 1, 0], reg.default_state(REDSTONE_BLOCK));
            sim.state.note_events.clone()
        });
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, [0, 1, 0]);
        // Tune: note cycles and plays (second event; state accumulates).
        let events = with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.tune_note([0, 1, 0]);
            sim.state.note_events.clone()
        });
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].2, 1);
        assert_eq!(u(&reg, world.get_block([0, 1, 0]), "note"), 1);
    }

    // === Tripwire ====================================================================

    #[test]
    fn tripwire_hook_attaches_and_powers() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 6, -1, 1);
        // Hooks at x=0 and x=4, facing each other (facing raw: east=3, west=2).
        let hook_w = set_prop(&reg, reg.default_state(TRIPWIRE_HOOK), "facing", 3); // facing east
        let hook_e = set_prop(&reg, reg.default_state(TRIPWIRE_HOOK), "facing", 2); // facing west
        world.set_block([0, 1, 0], hook_w);
        world.set_block([4, 1, 0], hook_e);
        for x in 1..=3 {
            with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
                sim.place_tripwire([x, 1, 0]);
            });
        }
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "attached"));
        assert!(boolv(&reg, world.get_block([4, 1, 0]), "attached"));
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "powered"));
        // Entity touches middle wire.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.set_entity_count([2, 1, 0], 1);
            sim.tripwire_entity_inside([2, 1, 0]);
        });
        assert!(boolv(&reg, world.get_block([2, 1, 0]), "powered"));
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "powered"), "hook powered");
        assert!(boolv(&reg, world.get_block([4, 1, 0]), "powered"));
        // Entity leaves → recheck turns everything off.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 2, |sim| {
            sim.set_entity_count([2, 1, 0], 0);
        });
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 2, 12);
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "powered"));
        assert!(!boolv(&reg, world.get_block([2, 1, 0]), "powered"));
        // Breaking the wire pulses hooks ON.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 20, |sim| {
            sim.remove_tripwire([2, 1, 0]);
        });
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "powered"), "break pulse");
    }

    // === Dispenser/hopper edge ===========================================================

    #[test]
    fn dispenser_fires_on_power_edge() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 2, -1, 1);
        world.set_block([0, 1, 0], reg.default_state(DISPENSER));
        let events = with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([1, 1, 0], reg.default_state(REDSTONE_BLOCK));
            sim.state.dispense_events.clone()
        });
        assert!(events.is_empty(), "not yet (delay 4)");
        drive(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, 5);
        let events = with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 5, |sim| {
            sim.state.dispense_events.clone()
        });
        let _ = events;
        assert!(boolv(&reg, world.get_block([0, 1, 0]), "triggered"));
        // Removing power clears triggered without re-firing.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 6, |sim| {
            sim.set_block_updated([1, 1, 0], BlockState::AIR);
        });
        assert!(!boolv(&reg, world.get_block([0, 1, 0]), "triggered"));
    }

    // === Signal parity (decompile cross-checks) =============================

    /// MC `PoweredBlock` has no getDirectSignal override: a redstone block
    /// only WEAK-powers an adjacent conductor, so wire beyond it stays 0.
    #[test]
    fn redstone_block_weak_powers_conductor_only() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        floor(&mut world, -1, 3, -1, 1);
        world.set_block([1, 1, 0], bs(1, 0)); // stone conductor
        world.set_block([2, 1, 0], reg.default_state(REDSTONE_WIRE));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([0, 1, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert_eq!(u(&reg, world.get_block([2, 1, 0]), "power"), 0);
    }

    /// MC `RedStoneWireBlock.getDirectSignal` = getSignal, but during another
    /// wire's target calculation `shouldSignal` is false, so the block under a
    /// powered wire feeds adjacent wire via `getIncomingWireSignal` (decay 1).
    #[test]
    fn wire_strong_powers_block_below() {
        let reg = BlockRegistry::new();
        let behaviors = BlockBehaviorRegistry::default();
        let mut world = TestWorld::default();
        let mut sched = TickScheduler::new();
        let mut state = RedstoneState::default();
        // Floor y=0; stone pillar [0,1,0] carries wire1; wire2 beside pillar.
        floor(&mut world, -1, 2, 0, 1);
        world.set_block([0, 1, 0], bs(1, 0));
        world.set_block([0, 2, 0], reg.default_state(REDSTONE_WIRE));
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 0, |sim| {
            sim.set_block_updated([-1, 2, 0], reg.default_state(REDSTONE_BLOCK));
        });
        assert_eq!(u(&reg, world.get_block([0, 2, 0]), "power"), 15);
        // Corner cut: wire2 reads wire1 above the conductor neighbor → 15-1.
        with_sim(&mut world, &reg, &behaviors, &mut sched, &mut state, 1, |sim| {
            sim.place_wire([1, 1, 0]);
        });
        assert_eq!(u(&reg, world.get_block([1, 1, 0]), "power"), 14);
    }
}

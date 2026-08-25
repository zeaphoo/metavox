//! Pistons — 1:1 with MC 1.21.11 `PistonBaseBlock` /
//! `PistonStructureResolver`.
//!
//! MC animates movement through MOVING_PISTON blocks + block events; this
//! implementation applies the same resolution rules but moves blocks
//! instantly (animation is a render-phase concern). All trigger conditions
//! (quasi-connectivity, 12-block limit, push reactions, sticky pull) match
//! the decompiled logic.

use crate::block::{BlockId, BlockState};
use crate::direction::Direction;
use crate::redstone::{
    RedstoneSim, COMPARATOR, HOPPER, IRON_DOOR, LEVER, LIGHT_WEIGHTED_PRESSURE_PLATE,
    HEAVY_WEIGHTED_PRESSURE_PLATE, MOVING_PISTON, OAK_BUTTON, OAK_DOOR, OAK_PRESSURE_PLATE,
    OBSIDIAN, PISTON, PISTON_HEAD, REDSTONE_TORCH, REDSTONE_WALL_TORCH, REDSTONE_WIRE, REPEATER,
    STICKY_PISTON, STONE_BUTTON, STONE_PRESSURE_PLATE, TRIPWIRE, TRIPWIRE_HOOK,
};
use crate::tick::BlockPos;

// Torch has no constant in redstone.rs.
const TORCH: BlockId = BlockId(94);

/// MC's `PistonStructureResolver.MAX_PUSH_DEPTH`.
const MAX_PUSH_DEPTH: usize = 12;

/// MC's `PushReaction`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reaction {
    Normal,
    Destroy,
    Block,
    PushOnly,
}

/// MC's `PistonStructureResolver` — collects `to_push` / `to_destroy`.
struct PistonResolver<'r, 'a> {
    sim: &'r mut RedstoneSim<'a>,
    piston_pos: BlockPos,
    extending: bool,
    piston_direction: Direction,
    push_direction: Direction,
    start_pos: BlockPos,
    to_push: Vec<BlockPos>,
    to_destroy: Vec<BlockPos>,
}

impl<'r, 'a> PistonResolver<'r, 'a> {
    fn new(sim: &'r mut RedstoneSim<'a>, piston_pos: BlockPos, direction: Direction, extending: bool) -> Self {
        let (push_direction, start_pos) = if extending {
            (direction, RedstoneSim::offset(piston_pos, direction))
        } else {
            (
                direction.opposite(),
                Self::step(piston_pos, direction, 2),
            )
        };
        Self {
            sim,
            piston_pos,
            extending,
            piston_direction: direction,
            push_direction,
            start_pos,
            to_push: Vec::new(),
            to_destroy: Vec::new(),
        }
    }

    fn step(pos: BlockPos, dir: Direction, k: i32) -> BlockPos {
        let n = dir.normal();
        [pos[0] + n.x * k, pos[1] + n.y * k, pos[2] + n.z * k]
    }

    /// MC's `PistonStructureResolver.resolve`.
    fn resolve(&mut self) -> bool {
        self.to_push.clear();
        self.to_destroy.clear();
        let state = self.sim.state(self.start_pos);
        if !is_pushable(self.sim, state, self.start_pos, self.push_direction, false, self.piston_direction)
        {
            if self.extending && push_reaction(state) == Reaction::Destroy {
                self.to_destroy.push(self.start_pos);
                return true;
            }
            return false;
        }
        if !self.add_block_line(self.start_pos, self.push_direction) {
            return false;
        }
        let mut i = 0;
        while i < self.to_push.len() {
            let p = self.to_push[i];
            if is_sticky(self.sim.state(p)) && !self.add_branching_blocks(p) {
                return false;
            }
            i += 1;
        }
        true
    }

    /// MC's `addBlockLine` — backward sticky scan, then forward scan.
    fn add_block_line(&mut self, origin: BlockPos, source_dir: Direction) -> bool {
        let mut state = self.sim.state(origin);
        if state.is_air() {
            return true;
        }
        if !is_pushable(self.sim, state, origin, self.push_direction, false, source_dir) {
            return true;
        }
        if origin == self.piston_pos {
            return true;
        }
        if self.to_push.contains(&origin) {
            return true;
        }
        let mut i = 1usize;
        if i + self.to_push.len() > MAX_PUSH_DEPTH {
            return false;
        }
        // Backward scan through sticky blocks (notDestroy=false).
        while is_sticky(state) {
            let p = Self::step(origin, self.push_direction.opposite(), i as i32);
            let prev = state;
            state = self.sim.state(p);
            if state.is_air()
                || !can_stick_to_each_other(prev, state)
                || !is_pushable(self.sim, state, p, self.push_direction, false, self.push_direction.opposite())
                || p == self.piston_pos
            {
                break;
            }
            i += 1;
            if i + self.to_push.len() > MAX_PUSH_DEPTH {
                return false;
            }
        }

        let mut j = 0usize;
        let mut k = i as i32 - 1;
        while k >= 0 {
            self.to_push.push(Self::step(origin, self.push_direction.opposite(), k));
            j += 1;
            k -= 1;
        }

        k = 1;
        loop {
            let p2 = Self::step(origin, self.push_direction, k);
            if let Some(l) = self.to_push.iter().position(|&q| q == p2) {
                self.reorder_list_at_collision(j, l);
                let mut i1 = 0;
                while i1 <= l + j {
                    let p3 = self.to_push[i1];
                    if is_sticky(self.sim.state(p3)) && !self.add_branching_blocks(p3) {
                        return false;
                    }
                    i1 += 1;
                }
                return true;
            }
            state = self.sim.state(p2);
            if state.is_air() {
                return true;
            }
            if !is_pushable(self.sim, state, p2, self.push_direction, true, self.push_direction)
                || p2 == self.piston_pos
            {
                return false;
            }
            if push_reaction(state) == Reaction::Destroy {
                self.to_destroy.push(p2);
                return true;
            }
            if self.to_push.len() >= MAX_PUSH_DEPTH {
                return false;
            }
            self.to_push.push(p2);
            j += 1;
            k += 1;
        }
    }

    /// MC's `reorderListAtCollision`.
    fn reorder_list_at_collision(&mut self, count: usize, index: usize) {
        let front: Vec<BlockPos> = self.to_push[..index].to_vec();
        let tail: Vec<BlockPos> = self.to_push[self.to_push.len() - count..].to_vec();
        let middle: Vec<BlockPos> = self.to_push[index..self.to_push.len() - count].to_vec();
        self.to_push.clear();
        self.to_push.extend(front);
        self.to_push.extend(tail);
        self.to_push.extend(middle);
    }

    /// MC's `addBranchingBlocks` — side pulls off sticky blocks.
    fn add_branching_blocks(&mut self, pos: BlockPos) -> bool {
        let state = self.sim.state(pos);
        for dir in Direction::ALL {
            if dir.axis() == self.push_direction.axis() {
                continue;
            }
            let npos = RedstoneSim::offset(pos, dir);
            let nstate = self.sim.state(npos);
            if can_stick_to_each_other(nstate, state) && !self.add_block_line(npos, dir) {
                return false;
            }
        }
        true
    }
}

/// MC's `PistonStructureResolver.isSticky` — slime/honey (none registered yet).
fn is_sticky(_state: BlockState) -> bool {
    false
}

/// MC's `canStickToEachOther`.
fn can_stick_to_each_other(a: BlockState, b: BlockState) -> bool {
    is_sticky(a) || is_sticky(b)
}

/// MC's `PistonBaseBlock.isPushable` (static). Bounds checks elided —
/// metavox worlds have no fixed height limit or border.
fn is_pushable(
    sim: &RedstoneSim,
    state: BlockState,
    _pos: BlockPos,
    move_dir: Direction,
    not_destroy: bool,
    piston_dir: Direction,
) -> bool {
    if state.is_air() {
        return true;
    }
    if state.block_id == OBSIDIAN {
        return false;
    }
    if state.block_id != PISTON && state.block_id != STICKY_PISTON {
        if sim.behaviors.get_for_state(state).destroy_time() == -1.0 {
            return false;
        }
        match push_reaction(state) {
            Reaction::Block => return false,
            Reaction::Destroy => return not_destroy,
            Reaction::PushOnly => return move_dir == piston_dir,
            Reaction::Normal => {}
        }
    } else if sim.bool_val(state, "extended") {
        return false;
    }
    // MC: any remaining block entity holder is unpushable.
    !sim.behaviors.get_for_state(state).is_block_entity()
}

/// MC's `PushReaction` lookup (block properties / overrides).
fn push_reaction(state: BlockState) -> Reaction {
    match state.block_id {
        // Plants / attachments / breakables (MC DESTROY reaction).
        BlockId(35..=52)
        | BlockId(71..=75)
        | TORCH
        | REDSTONE_WIRE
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
        | OAK_DOOR
        | IRON_DOOR
        | BlockId(170..=172) => Reaction::Destroy,
        PISTON_HEAD | MOVING_PISTON => Reaction::Block,
        HOPPER => Reaction::PushOnly,
        _ => Reaction::Normal,
    }
}

fn facing_all_raw(d: Direction) -> u8 {
    match d {
        Direction::Down => 0,
        Direction::Up => 1,
        Direction::North => 2,
        Direction::South => 3,
        Direction::West => 4,
        Direction::East => 5,
    }
}

// === Trigger / extend / retract (MC `checkIfExtend` + `triggerEvent`) =====

/// MC's `PistonBaseBlock.getNeighborSignal` — includes quasi-connectivity.
pub fn piston_neighbor_signal(sim: &RedstoneSim, pos: BlockPos, facing: Direction) -> bool {
    for d in Direction::ALL {
        if d != facing && sim.get_signal(RedstoneSim::offset(pos, d), d) > 0 {
            return true;
        }
    }
    if sim.get_signal(pos, Direction::Down) > 0 {
        return true;
    }
    let above = RedstoneSim::offset(pos, Direction::Up);
    for d in Direction::ALL {
        if d != Direction::Down && sim.get_signal(RedstoneSim::offset(above, d), d) > 0 {
            return true;
        }
    }
    false
}

/// MC's `PistonBaseBlock.checkIfExtend` — runs on placement and neighbor
/// changes.
pub(crate) fn piston_check_if_extend(sim: &mut RedstoneSim, pos: BlockPos, state: BlockState) {
    let facing = sim.facing_all(state);
    let powered = piston_neighbor_signal(sim, pos, facing);
    let extended = sim.bool_val(state, "extended");
    if powered && !extended {
        let mut resolver = PistonResolver::new(sim, pos, facing, true);
        if resolver.resolve() {
            let (to_push, to_destroy) = (resolver.to_push.clone(), resolver.to_destroy.clone());
            drop(resolver);
            piston_move_blocks(sim, pos, facing, true, &to_push, &to_destroy);
        }
    } else if !powered && extended {
        // Mid-animation DROP can't occur with instant movement → CONTRACT.
        piston_retract(sim, pos, state, facing);
    }
}

/// Placement entry point (MC `setPlacedBy` / `onPlace`).
pub fn piston_place(sim: &mut RedstoneSim, pos: BlockPos) {
    let state = sim.state(pos);
    if state.block_id == PISTON || state.block_id == STICKY_PISTON {
        piston_check_if_extend(sim, pos, state);
    }
}

/// MC's `triggerEvent` i=1|2 (CONTRACT), simplified for instant movement.
fn piston_retract(sim: &mut RedstoneSim, pos: BlockPos, state: BlockState, facing: Direction) {
    // MC re-checks the signal at event time; if powered again, stay extended.
    if piston_neighbor_signal(sim, pos, facing) {
        sim.world.set_block(
            pos,
            sim.set_bool(state, "extended", true),
        );
        return;
    }
    let sticky = state.block_id == STICKY_PISTON;
    let head_pos = RedstoneSim::offset(pos, facing);
    if sim.state(head_pos).block_id == PISTON_HEAD {
        sim.world.set_block(head_pos, BlockState::AIR);
    }
    if sticky {
        let back_pos = PistonResolver::step(pos, facing, 2);
        let back_state = sim.state(back_pos);
        if !back_state.is_air()
            && is_pushable(sim, back_state, back_pos, facing.opposite(), false, facing)
            && (push_reaction(back_state) == Reaction::Normal
                || back_state.block_id == PISTON
                || back_state.block_id == STICKY_PISTON)
        {
            let mut resolver = PistonResolver::new(sim, pos, facing, false);
            if resolver.resolve() {
                let (to_push, to_destroy) = (resolver.to_push.clone(), resolver.to_destroy.clone());
                drop(resolver);
                piston_move_blocks(sim, pos, facing, false, &to_push, &to_destroy);
            }
        }
    }
    // Base returns to the retracted state (finalTick equivalent).
    let base = sim.state(pos);
    if base.block_id == PISTON || base.block_id == STICKY_PISTON {
        sim.set_block_updated(pos, sim.set_bool(base, "extended", false));
    }
}

/// MC's `moveBlocks` — instant-move variant (no MOVING_PISTON animation).
/// MC ordering is preserved: destroy in reverse, move farthest-first,
/// clear unvisited sources, then neighbor updates in MC's phase order.
fn piston_move_blocks(
    sim: &mut RedstoneSim,
    pos: BlockPos,
    facing: Direction,
    extending: bool,
    to_push: &[BlockPos],
    to_destroy: &[BlockPos],
) {
    let head_pos = RedstoneSim::offset(pos, facing);
    let move_dir = if extending { facing } else { facing.opposite() };

    // Capture original pushed states (MC's `arraylist`/`hashmap`).
    let originals: Vec<BlockState> = to_push.iter().map(|&p| sim.state(p)).collect();
    let mut remaining: Vec<(BlockPos, BlockState)> = to_push
        .iter()
        .zip(originals.iter())
        .map(|(&p, &s)| (p, s))
        .collect();

    // Phase A: destroy-reaction blocks break (drops deferred to items phase).
    for &p in to_destroy.iter().rev() {
        sim.world.set_block(p, BlockState::AIR);
    }

    // Phase B: move pushed blocks, farthest-first (reverse list order).
    for (idx, &p) in to_push.iter().enumerate().rev() {
        let dest = RedstoneSim::offset(p, move_dir);
        remaining.retain(|&(q, _)| q != dest);
        sim.world.set_block(dest, originals[idx]);
    }

    if extending {
        // Head cell becomes the piston head (finalTick'd moving piston).
        remaining.retain(|&(q, _)| q != head_pos);
        let base = sim.state(pos);
        let sticky = base.block_id == STICKY_PISTON;
        let head = sim.set_bool(
            sim.set_u(
                sim.set_u(
                    sim.registry.default_state(PISTON_HEAD),
                    "facing",
                    facing_all_raw(facing),
                ),
                "type",
                if sticky { 1 } else { 0 },
            ),
            "short",
            false,
        );
        sim.world.set_block(head_pos, head);
    }

    // Phase C: source cells nobody moved into become air.
    for &(p, _) in &remaining {
        sim.world.set_block(p, BlockState::AIR);
    }

    if extending {
        sim.set_block_updated(pos, sim.set_bool(sim.state(pos), "extended", true));
    }

    // Phase D: neighbor updates in MC's order (destroyed rev, pushed rev,
    // head).
    for &p in to_destroy.iter().rev() {
        sim.update_neighbors_at(p);
    }
    for &p in to_push.iter().rev() {
        sim.update_neighbors_at(p);
    }
    if extending {
        sim.update_neighbors_at(head_pos);
    }
}

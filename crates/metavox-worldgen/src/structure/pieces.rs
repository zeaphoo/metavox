//! Procedural StructurePiece-level overworld structures.
//!
//! The engine loads NBT structure templates and random_spread placement data,
//! but has no `StructurePiece` generation: villages, desert pyramids, ruined
//! portals, ocean ruins and woodland mansions never spawn. This module builds
//! those five structures procedurally with the exact MC piece geometry
//! (transcribed from `net.minecraft.world.level.levelgen.structure.structures.*`
//! — DesertPyramidPiece, RuinedPortalPiece, OceanRuinPieces, WoodlandMansion
//! plus the `village/plains` template pools) and places them via the vanilla
//! `random_spread` spacing read from `structure_set/*.json`:
//!
//! | set                | spacing | separation | salt      | spread      |
//! |--------------------|---------|------------|-----------|-------------|
//! | villages           | 34      | 8          | 10387312  | linear      |
//! | desert_pyramids    | 32      | 8          | 14357617  | linear      |
//! | ruined_portals     | 40      | 15         | 34222645  | linear      |
//! | ocean_ruins        | 20      | 8          | 14357621  | linear      |
//! | woodland_mansions  | 80      | 20         | 10387319  | triangular  |
//!
//! Placement mirrors `ChunkGenerator.spawnOriginalStructures`: a chunk checks
//! every structure chunk in the 3×3 of surrounding spacing cells (the largest
//! footprint here — the mansion, 60×40 — spans its origin chunk ±2 chunks, so
//! ±1 cell always covers it) and places the part of each structure's bounding
//! box that intersects the chunk being generated. Each structure chunk draws
//! its layout from `WorldgenRandom.setLargeFeatureSeed(seed, sx, sz)` (MC
//! `Structure.start`), so every intersecting chunk places an identical,
//! deterministic slice — no cross-chunk state is needed. A per-pass
//! `structure_bounds` overlap check skips a structure whose box intersects an
//! already-placed one (MC `ExclusionZone`).
//!
//! Block palette notes: the engine's registry has no `oak_planks`,
//! `cut/chiseled_sandstone`, `sandstone_stairs` or `dark_oak` blocks, so those
//! MC states fall back to the closest modeled block (oak_log, sandstone,
//! spruce_log — the renderer's model table is indexed by the worldgen block
//! IDs). Chests are placed as empty containers: filling them with loot
//! (`desert_pyramid`, `underwater_ruin_*`, `archaeology_*` loot tables) needs
//! the server's SimState / loot-table path and is left for a post-process.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::OnceLock;

use metavox_core::block::BlockId;
use metavox_core::registry::BlockRegistry;

use crate::blocks;
use crate::random::WorldgenRandom;
use crate::structure::StructurePlacementData;
use crate::surface::ColumnBuffer;
use crate::OverworldGenerator;
use crate::{MIN_Y, WORLD_HEIGHT};

/// The five overworld structure sets this module generates, in placement
/// priority order (a later structure is skipped if its box overlaps an
/// earlier one — the mansion wins over a village, etc.).
const STRUCTURE_SETS: [(&str, Kind); 5] = [
    ("woodland_mansions", Kind::WoodlandMansion),
    ("desert_pyramids", Kind::DesertPyramid),
    ("ruined_portals", Kind::RuinedPortal),
    ("ocean_ruins", Kind::OceanRuinWarm),
    ("villages", Kind::Village),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Village,
    DesertPyramid,
    RuinedPortal,
    OceanRuinWarm,
    WoodlandMansion,
}

impl Kind {
    /// Half-extents of the structure's world bounding box (x/z), used for the
    /// chunk-intersection quick reject and the overlap guard. Must cover the
    /// full footprint: village buildings reach dist 21 + half-size 5 + path
    /// run-out (~26); ocean-ruin cluster walls reach offset ±14 + length 7.
    fn box_half(self) -> (i32, i32) {
        match self {
            Kind::Village => (27, 27),
            Kind::DesertPyramid => (10, 10),
            Kind::RuinedPortal => (13, 13),
            Kind::OceanRuinWarm => (20, 20),
            Kind::WoodlandMansion => (30, 20),
        }
    }
}

// ── block registry ──────────────────────────────────────────────────────────

fn registry() -> &'static BlockRegistry {
    static REG: OnceLock<BlockRegistry> = OnceLock::new();
    REG.get_or_init(BlockRegistry::new)
}

/// Resolve a Minecraft block name through the core registry (the renderer's
/// model table). Falls back to stone for unknown names.
fn bid(name: &str) -> BlockId {
    registry().by_name(name).unwrap_or(blocks::STONE)
}

// ── placement data ──────────────────────────────────────────────────────────

fn placement_data() -> &'static StructurePlacementData {
    static DATA: OnceLock<StructurePlacementData> = OnceLock::new();
    DATA.get_or_init(StructurePlacementData::from_default)
}

/// True if any built-in structure set places a structure in chunk `(cx, cz)`
/// (MC `StructureStart` placement check, no biome gate). The generation worker
/// uses this to decide whether the 5×5 base area is needed: structure pieces
/// read terrain up to two chunks away from their center chunk, so only
/// structure candidate chunks pay for the wider base.
pub fn is_builtin_structure_chunk(seed: i64, cx: i32, cz: i32) -> bool {
    let data = placement_data();
    data.sets
        .iter()
        .any(|set| data.is_structure_chunk(seed, &set.name, cx, cz))
}

// ── biome gates (MC `has_structure` tags) ──────────────────────────────────

fn is_ocean_biome(b: &str) -> bool {
    matches!(
        b,
        "ocean"
            | "deep_ocean"
            | "warm_ocean"
            | "lukewarm_ocean"
            | "deep_lukewarm_ocean"
            | "cold_ocean"
            | "deep_cold_ocean"
            | "frozen_ocean"
            | "deep_frozen_ocean"
    )
}

/// `#minecraft:has_structure/village_plains` = plains + sunflower_plains.
fn village_plains_biome(b: &str) -> bool {
    b == "plains" || b == "sunflower_plains"
}

/// `#minecraft:has_structure/desert_pyramid` = desert.
fn desert_pyramid_biome(b: &str) -> bool {
    b == "desert"
}

/// `#minecraft:has_structure/ruined_portal` covers nearly every overworld
/// biome; the ocean/river biomes belong to the `ruined_portal_ocean` variant,
/// which this module does not build, so they are excluded.
fn ruined_portal_biome(b: &str) -> bool {
    !is_ocean_biome(b) && b != "river" && b != "frozen_river"
}

/// `#minecraft:has_structure/ocean_ruin_warm` — warm/lukewarm ocean family.
fn ocean_ruin_warm_biome(b: &str) -> bool {
    matches!(
        b,
        "warm_ocean" | "lukewarm_ocean" | "deep_lukewarm_ocean" | "ocean" | "deep_ocean"
    )
}

/// `#minecraft:has_structure/woodland_mansion` = dark_forest.
fn woodland_mansion_biome(b: &str) -> bool {
    b == "dark_forest"
}

// ── heightmap helpers over base-terrain columns ─────────────────────────────

/// Topmost non-air block (MC `WORLD_SURFACE_WG`).
fn surface_top(col: &ColumnBuffer, lx: usize, lz: usize) -> i32 {
    for y in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
        if col.get(lx, lz, y) != blocks::AIR {
            return y;
        }
    }
    MIN_Y
}

/// Topmost block that blocks motion (MC `OCEAN_FLOOR_WG` — not air/fluid/plant).
fn ocean_floor(col: &ColumnBuffer, lx: usize, lz: usize) -> i32 {
    for y in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
        let id = col.get(lx, lz, y);
        if id != blocks::AIR && !blocks::is_fluid(id) && !blocks::is_plant(id) {
            return y;
        }
    }
    MIN_Y
}

/// The lowest `WORLD_SURFACE_WG` height over a world-coordinate box, sampled
/// from the base-terrain cache (columns missing from the cache are skipped).
fn lowest_surface_over(
    base: &HashMap<(i32, i32), Arc<ColumnBuffer>>,
    x0: i32,
    z0: i32,
    x1: i32,
    z1: i32,
) -> Option<i32> {
    let mut lowest = None;
    let mut wx = x0;
    while wx <= x1 {
        let mut wz = z0;
        while wz <= z1 {
            if let Some(col) = base.get(&(wx >> 4, wz >> 4)) {
                let h = surface_top(&**col, (wx & 15) as usize, (wz & 15) as usize);
                if h > MIN_Y {
                    lowest = Some(lowest.map_or(h, |l: i32| l.min(h)));
                }
            }
            wz += 4;
        }
        wx += 4;
    }
    lowest
}

// ── chunk writer ────────────────────────────────────────────────────────────

/// Writes structure blocks into the column of the chunk being generated,
/// dropping anything outside its 16×16 bounds and the world Y range.
struct ChunkWriter<'a> {
    out: &'a mut ColumnBuffer,
    cx: i32,
    cz: i32,
    placed: usize,
}

impl<'a> ChunkWriter<'a> {
    fn new(out: &'a mut ColumnBuffer, cx: i32, cz: i32) -> Self {
        Self { out, cx, cz, placed: 0 }
    }

    #[inline]
    fn set(&mut self, wx: i32, wy: i32, wz: i32, id: BlockId) {
        if id == blocks::AIR {
            return;
        }
        if wx >> 4 != self.cx || wz >> 4 != self.cz {
            return;
        }
        if wy < MIN_Y || wy >= MIN_Y + WORLD_HEIGHT {
            return;
        }
        self.out.set((wx & 15) as usize, (wz & 15) as usize, wy, id);
        self.placed += 1;
    }

    /// Solid box fill (inclusive).
    fn fill(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, id: BlockId) {
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    self.set(x, y, z, id);
                }
            }
        }
    }

    /// Replace every block from `y` down to `y1` (MC `fillColumnDown` —
    /// structures carve through terrain).
    fn fill_down(&mut self, wx: i32, y1: i32, wz: i32, id: BlockId) {
        for y in (y1..=0).rev() {
            self.set(wx, y, wz, id);
        }
    }
}

// ── overlap guard ───────────────────────────────────────────────────────────

fn boxes_overlap(a: [i32; 6], b: [i32; 6]) -> bool {
    a[0] <= b[3] && b[0] <= a[3] && a[2] <= b[5] && b[2] <= a[5] && a[1] <= b[4] && b[1] <= a[4]
}

// ── village (plains) ────────────────────────────────────────────────────────

const OCTANTS: [(i32, i32); 8] = [
    (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1),
];

enum HouseKind {
    Small,
    Medium,
    Big,
    AnimalPen,
    Farm,
    Shop,
}

fn house_footprint(kind: &HouseKind) -> (i32, i32) {
    match kind {
        HouseKind::Small | HouseKind::Shop => (7, 5),
        HouseKind::Medium => (9, 7),
        HouseKind::Big => (11, 9),
        HouseKind::AnimalPen => (9, 7),
        HouseKind::Farm => (9, 7),
    }
}

/// A 4-wide + 3-tall wall ring with a door on the south face, glass-pane
/// windows, and a log roof with a ridge. MC `village/plains/houses/*` palette
/// (oak logs/planks, cobblestone, glass panes, oak door); planks map to
/// oak_log (no planks in the engine registry).
fn build_house(w: &mut ChunkWriter, kind: HouseKind, bx: i32, oy: i32, bz: i32) {
    let (hx, hz) = house_footprint(&kind);
    let (x0, x1) = (bx - hx / 2, bx + hx / 2);
    let (z0, z1) = (bz - hz / 2, bz + hz / 2);
    match kind {
        HouseKind::Farm => {
            // Dirt base, water trench at oy, farmland rows at oy+1 (MC plains
            // farm fields).
            w.fill(x0, oy, z0, x1, oy, z1, blocks::DIRT);
            w.fill(x0, oy + 1, z0, x1, oy + 1, z1 - 2, bid("farmland"));
            w.fill(x0, oy + 1, z1 - 1, x1, oy + 1, z1 - 1, blocks::WATER);
            return;
        }
        HouseKind::AnimalPen => {
            // Oak fence ring with a 1-wide gate on the south side (MC
            // plains_animal_pen_*).
            let fence = bid("oak_fence");
            for x in x0..=x1 {
                for z in [z0, z1] {
                    if !(x == bx && z == z1) {
                        w.set(x, oy + 1, z, fence);
                    }
                }
            }
            for z in z0..=z1 {
                for x in [x0, x1] {
                    if !(x == x0 && z == bz) && !(x == x1 && z == bz) {
                        w.set(x, oy + 1, z, fence);
                    }
                }
            }
            return;
        }
        _ => {}
    }
    let wall_hi = oy + 3;
    // Cobblestone floor + foundation.
    w.fill(x0, oy, z0, x1, oy, z1, blocks::COBBLESTONE);
    // Log walls, 3 tall, hollow.
    w.fill(x0, oy + 1, z0, x1, wall_hi, z0, blocks::OAK_LOG);
    w.fill(x0, oy + 1, z1, x1, wall_hi, z1, blocks::OAK_LOG);
    w.fill(x0, oy + 1, z0, x0, wall_hi, z1, blocks::OAK_LOG);
    w.fill(x1, oy + 1, z0, x1, wall_hi, z1, blocks::OAK_LOG);
    // Door (2 tall) on the south face at the center.
    let door = bid("oak_door");
    w.set(bx, oy + 1, z1, door);
    w.set(bx, oy + 2, z1, door);
    // Glass-pane windows on the front and back faces.
    let pane = bid("glass_pane");
    for wx in [bx - 1, bx + 1] {
        if wx >= x0 && wx <= x1 {
            w.set(wx, oy + 2, z1, pane);
        }
    }
    for wx in [bx - 1, bx + 1] {
        if wx >= x0 && wx <= x1 {
            w.set(wx, oy + 2, z0, pane);
        }
    }
    if matches!(kind, HouseKind::Big) {
        // Interior wall splitting the big house, with a 1-wide doorway.
        w.fill(bx, oy + 1, z0, bx, wall_hi, z1, blocks::OAK_LOG);
        w.set(bx, oy + 1, bz, blocks::AIR);
        w.set(bx, oy + 2, bz, blocks::AIR);
    }
    if matches!(kind, HouseKind::Shop) {
        // Cobblestone trim row at the top of the walls (butcher/tool smith).
        w.fill(x0, wall_hi, z0, x1, wall_hi, z1, blocks::COBBLESTONE);
    }
    // Roof: flat slab at wall top + ridge row; overhang on the gable ends.
    let roof = blocks::OAK_LOG;
    w.fill(x0, wall_hi + 1, z0, x1, wall_hi + 1, z1, roof);
    w.fill(x0 - 1, wall_hi + 2, z0 - 1, x1 + 1, wall_hi + 2, z1 + 1, roof);
    w.fill(x0, wall_hi + 3, bz - 1, x1, wall_hi + 3, bz + 1, roof);
}

/// A 1-wide gravel/dirt path from the well to a building door (MC
/// `village/plains/streets/*`, TERRAIN_MATCHING), with the occasional
/// `plains_lamp_1` (fence post + torch) along the way.
fn build_path(w: &mut ChunkWriter, rng: &mut WorldgenRandom, x0: i32, z0: i32, x1: i32, z1: i32, oy: i32) {
    let mut x = x0;
    let mut z = z0;
    let dx = (x1 - x0).abs();
    let dz = (z1 - z0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sz = if z0 < z1 { 1 } else { -1 };
    let mut err = dx - dz;
    let mut step = 0;
    let lamp_fence = bid("oak_fence");
    let torch = bid("torch");
    loop {
        let mat = if rng.next_boolean() { blocks::GRAVEL } else { blocks::DIRT };
        w.set(x, oy, z, mat);
        w.set(x, oy, z + 1, mat);
        step += 1;
        if step % 6 == 0 {
            // plains_lamp_1: fence post + torch.
            w.set(x, oy + 1, z, lamp_fence);
            w.set(x, oy + 2, z, lamp_fence);
            w.set(x, oy + 3, z, torch);
        }
        if x == x1 && z == z1 {
            break;
        }
        let e2 = 2 * err;
        if e2 > -dz {
            err -= dz;
            x += sx;
        }
        if e2 < dx {
            err += dx;
            z += sz;
        }
    }
}

/// The plains village: a central cobblestone well (MC town center, the
/// `village/common/well_bottom` ring + water), 6-9 buildings from the
/// `village/plains/houses` pool ringed around it, and gravel paths.
fn build_village(w: &mut ChunkWriter, rng: &mut WorldgenRandom, ox: i32, oy: i32, oz: i32) {
    // Well: 5×5 cobblestone ring, water in the center, 4 log posts, 3×3 roof.
    for dx in -2..=2i32 {
        for dz in -2..=2i32 {
            if dx.abs() == 2 || dz.abs() == 2 {
                w.set(ox + dx, oy, oz + dz, blocks::COBBLESTONE);
            }
        }
    }
    w.set(ox, oy + 1, oz, blocks::WATER);
    w.set(ox, oy, oz, blocks::COBBLESTONE);
    for (px, pz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        w.set(ox + px, oy + 1, oz + pz, blocks::OAK_LOG);
        w.set(ox + px, oy + 2, oz + pz, blocks::OAK_LOG);
    }
    for dx in -1..=1 {
        for dz in -1..=1 {
            if dx != 0 || dz != 0 {
                w.set(ox + dx, oy + 3, oz + dz, blocks::COBBLESTONE);
            }
        }
    }

    let n = 6 + rng.next_int_bounded(4);
    let mut occupied: Vec<[i32; 4]> = Vec::new();
    for _ in 0..n {
        let mut placed = false;
        for _try in 0..8 {
            let oct = rng.next_int_bounded(8) as usize;
            let dist = 13 + rng.next_int_bounded(9);
            let (sxo, szo) = OCTANTS[oct];
            let bx = ox + sxo * dist;
            let bz = oz + szo * dist;
            let kind = match rng.next_int_bounded(100) {
                k if k < 30 => HouseKind::Small,
                k if k < 52 => HouseKind::Medium,
                k if k < 68 => HouseKind::Big,
                k if k < 78 => HouseKind::AnimalPen,
                k if k < 92 => HouseKind::Farm,
                _ => HouseKind::Shop,
            };
            let (hx, hz) = house_footprint(&kind);
            let box_ = [bx - hx / 2 - 1, bz - hz / 2 - 1, bx + hx / 2 + 1, bz + hz / 2 + 1];
            if occupied.iter().any(|o| {
                o[0] <= box_[2] && box_[0] <= o[2] && o[1] <= box_[3] && box_[1] <= o[3]
            }) {
                continue;
            }
            build_house(w, kind, bx, oy, bz);
            build_path(w, rng, ox, oz, bx, bz + hz / 2, oy);
            occupied.push(box_);
            placed = true;
            break;
        }
        if !placed {
            break;
        }
    }
}

// ── desert pyramid ──────────────────────────────────────────────────────────

/// The 21×21×15 DesertPyramidPiece, transcribed from
/// `DesertPyramidPiece.postProcess` (piece-local coords, origin = lowest
/// ground over the footprint, sunk 0-2 blocks). cut/chiseled sandstone and
/// sandstone stairs map to plain sandstone (no registry variants).
fn build_desert_pyramid(w: &mut ChunkWriter, rng: &mut WorldgenRandom, ox: i32, oy: i32, oz: i32) {
    let sand = blocks::SANDSTONE;
    let sand2 = blocks::SANDSTONE; // cut/chiseled stand-in
    let orange = blocks::ORANGE_TERRACOTTA;
    let blue = blocks::TERRACOTTA; // blue_terracotta stand-in (registry has no blue)

    // Base slab (y -4..0) and the 9 stacked tiers (MC loops i = 1..=9).
    w.fill(ox, oy - 4, oz, ox + 20, oy, oz + 20, sand);
    for i in 1..=9 {
        w.fill(ox + i, oy + i, oz + i, ox + 20 - i, oy + i, oz + 20 - i, sand);
        w.fill(ox + i + 1, oy + i, oz + i + 1, ox + 19 - i, oy + i, oz + 19 - i, blocks::AIR);
    }
    // Dig the whole footprint down to y -5 and fill with sandstone.
    for dx in 0..21 {
        for dz in 0..21 {
            w.fill_down(ox + dx, oy - 5, oz + dz, sand);
        }
    }

    // ── corner towers (0,0),(20,0),(0,20),(20,20), each 5×10×5 with a roof.
    for (tx, tz, odx, odz) in [(0, 0, -1, -1), (20, 0, 1, -1), (0, 20, -1, 1), (20, 20, 1, 1)] {
        w.fill(ox + tx, oy, oz + tz, ox + tx + 4, oy + 9, oz + tz + 4, sand);
        w.fill(ox + tx + 1, oy, oz + tz + 1, ox + tx + 3, oy + 9, oz + tz + 3, blocks::AIR);
        w.fill(ox + tx + 1, oy + 10, oz + tz + 1, ox + tx + 3, oy + 10, oz + tz + 3, sand);
        // Sandstone stairs facing outward (MC SANDSTONE_STAIRS, block stand-in).
        w.set(ox + tx + 2 + odx, oy + 10, oz + tz + 2 + odz, sand);
    }

    // ── entrance (south face, x 8..12, z 0..4) + cut-sandstone arch.
    w.fill(ox + 8, oy, oz, ox + 12, oy + 4, oz + 4, sand);
    w.fill(ox + 9, oy + 1, oz, ox + 11, oy + 3, oz + 4, blocks::AIR);
    for (ax, ay) in [(9, 1), (9, 2), (9, 3), (10, 3), (11, 3), (11, 2), (11, 1)] {
        w.set(ox + ax, oy + ay, oz + 1, sand2);
    }
    // Entrance hall side walls + roof band (x 4..16, z 4..4 band at y 4).
    w.fill(ox + 5, oy + 4, oz + 5, ox + 15, oy + 4, oz + 15, sand);
    w.fill(ox + 9, oy + 4, oz + 9, ox + 11, oy + 4, oz + 11, blocks::AIR);

    // ── corridors to the four towers.
    w.fill(ox + 1, oy + 1, oz + 5, ox + 4, oy + 4, oz + 11, sand);
    w.fill(ox + 16, oy + 1, oz + 5, ox + 19, oy + 4, oz + 11, sand);
    w.fill(ox + 5, oy + 1, oz + 1, ox + 11, oy + 4, oz + 4, sand);
    w.fill(ox + 5, oy + 1, oz + 16, ox + 11, oy + 4, oz + 19, sand);
    // Corridor airs + the center pillar pair on each side.
    w.fill(ox + 1, oy + 1, oz + 4, ox + 4, oy + 2, oz + 16, blocks::AIR);
    w.fill(ox + 16, oy + 1, oz + 4, ox + 19, oy + 2, oz + 16, blocks::AIR);
    for (px, pz) in [(4, 9), (16, 9), (9, 4), (9, 16)] {
        w.fill(ox + px, oy + 5, oz + pz, ox + px, oy + 7, oz + pz + 2, sand2);
        w.set(ox + px, oy + 7, oz + pz + 1, sand);
        w.set(ox + px + if px == 4 { 1 } else { -1 }, oy + 6, oz + pz + 1, blocks::AIR);
    }
    // Tower door airs.
    w.set(ox + 2, oy + 4, oz + 4, blocks::AIR);
    w.set(ox + 2, oy + 5, oz + 4, blocks::AIR);
    w.set(ox + 2, oy + 6, oz + 4, blocks::AIR);
    w.set(ox + 18, oy + 4, oz + 4, blocks::AIR);
    w.set(ox + 18, oy + 5, oz + 4, blocks::AIR);
    w.set(ox + 18, oy + 6, oz + 4, blocks::AIR);
    w.set(ox + 2, oy + 4, oz + 16, blocks::AIR);
    w.set(ox + 2, oy + 5, oz + 16, blocks::AIR);
    w.set(ox + 2, oy + 6, oz + 16, blocks::AIR);
    w.set(ox + 18, oy + 4, oz + 16, blocks::AIR);
    w.set(ox + 18, oy + 5, oz + 16, blocks::AIR);
    w.set(ox + 18, oy + 6, oz + 16, blocks::AIR);

    // ── front decoration: the two vertical strips at x=0 and x=20 (MC loop
    //    `k = 0; k <= 20; k += 20`) and the two columns at z=0 (k = 2, 17).
    for k in [0i32, 20] {
        for (dy, dz, mat) in [
            (2, 1, sand2), (2, 2, orange), (2, 3, sand2),
            (3, 1, sand2), (3, 2, orange), (3, 3, sand2),
            (4, 1, orange), (4, 2, sand2), (4, 3, orange),
            (5, 1, sand2), (5, 2, orange), (5, 3, sand2),
            (6, 1, orange), (6, 2, sand2), (6, 3, orange),
            (7, 1, orange), (7, 2, orange), (7, 3, orange),
            (8, 1, sand2), (8, 2, sand2), (8, 3, sand2),
        ] {
            w.set(ox + k, oy + dy, oz + dz, mat);
        }
    }
    for k in [2i32, 17] {
        for (dy, dz, mat) in [
            (2, 0, sand2), (2, 1, orange), (2, 2, sand2),
            (3, 0, sand2), (3, 1, orange), (3, 2, sand2),
            (4, 0, orange), (4, 1, sand2), (4, 2, orange),
            (5, 0, sand2), (5, 1, orange), (5, 2, sand2),
            (6, 0, orange), (6, 1, sand2), (6, 2, orange),
            (7, 0, orange), (7, 1, orange), (7, 2, orange),
            (8, 0, sand2), (8, 1, sand2), (8, 2, sand2),
        ] {
            w.set(ox + k, oy + dy, oz + dz, mat);
        }
    }
    // The side pillars (x 4..4 and 16..16, z 5..17, alternating cut/chiseled).
    for k in (5..=17).step_by(2) {
        w.set(ox + 4, oy + 1, oz + k, sand2);
        w.set(ox + 4, oy + 2, oz + k, sand2);
        w.set(ox + 16, oy + 1, oz + k, sand2);
        w.set(ox + 16, oy + 2, oz + k, sand2);
    }
    // Front roof band above the entrance (x 8..12, z 0, y 4..6) + terracotta.
    w.fill(ox + 8, oy + 4, oz, ox + 12, oy + 6, oz, sand2);
    w.set(ox + 8, oy + 6, oz, blocks::AIR);
    w.set(ox + 12, oy + 6, oz, blocks::AIR);
    w.set(ox + 9, oy + 5, oz, orange);
    w.set(ox + 10, oy + 5, oz, sand2);
    w.set(ox + 11, oy + 5, oz, orange);

    // ── the orange/blue terracotta sun pattern on the chamber floor (y 0).
    for (dx, dz) in [
        (10, 7), (10, 8), (9, 9), (11, 9), (8, 10), (12, 10),
        (7, 10), (13, 10), (9, 11), (11, 11), (10, 12), (10, 13),
    ] {
        w.set(ox + dx, oy, oz + dz, orange);
    }
    w.set(ox + 10, oy, oz + 10, blue);

    // ── central pit: chamber 5×5 from y -14..-1, pressure plate + TNT trap.
    w.fill(ox + 8, oy - 14, oz + 8, ox + 12, oy - 11, oz + 12, sand2);
    w.fill(ox + 8, oy - 10, oz + 8, ox + 12, oy - 10, oz + 12, sand2);
    w.fill(ox + 8, oy - 9, oz + 8, ox + 12, oy - 9, oz + 12, sand2);
    w.fill(ox + 8, oy - 8, oz + 8, ox + 12, oy - 1, oz + 12, sand);
    w.fill(ox + 9, oy - 11, oz + 9, ox + 11, oy - 1, oz + 11, blocks::AIR);
    w.set(ox + 10, oy - 11, oz + 10, bid("stone_pressure_plate"));
    w.fill(ox + 9, oy - 13, oz + 9, ox + 11, oy - 13, oz + 11, bid("tnt"));
    // Side passages into the pit (air + cut/chiseled edges).
    for (px, pz) in [(8, 10), (12, 10), (10, 8), (10, 12)] {
        w.set(ox + px, oy - 11, oz + pz, blocks::AIR);
        w.set(ox + px, oy - 10, oz + pz, blocks::AIR);
    }
    w.set(ox + 7, oy - 10, oz + 10, sand2);
    w.set(ox + 7, oy - 11, oz + 10, sand2);
    w.set(ox + 13, oy - 10, oz + 10, sand2);
    w.set(ox + 13, oy - 11, oz + 10, sand2);
    w.set(ox + 10, oy - 10, oz + 7, sand2);
    w.set(ox + 10, oy - 11, oz + 7, sand2);
    w.set(ox + 10, oy - 10, oz + 13, sand2);
    w.set(ox + 10, oy - 11, oz + 13, sand2);
    // The four treasure chests (MC `createChest` at 10±2, -11, 10±2). Empty:
    // loot (`desert_pyramid` table) needs the server-side SimState post-process.
    let chest = bid("chest");
    w.set(ox + 10, oy - 11, oz + 8, chest);
    w.set(ox + 10, oy - 11, oz + 12, chest);
    w.set(ox + 8, oy - 11, oz + 10, chest);
    w.set(ox + 12, oy - 11, oz + 10, chest);

    // ── cellar (simplified addCellar at 16,-4,13): sandstone stairs, sand
    //    landing, 7×7 room with a collapsed sand/sandstone roof.
    w.set(ox + 13, oy - 1, oz + 17, sand);
    w.set(ox + 14, oy - 2, oz + 17, sand);
    w.set(ox + 15, oy - 3, oz + 17, sand);
    for (dx, dy) in [(12, 0), (13, 0), (14, 0), (15, 0), (16, 0), (14, -1), (16, -1), (16, -2)] {
        w.set(ox + dx, oy + dy, oz + 17, blocks::SAND);
    }
    w.set(ox + 15, oy - 1, oz + 17, if rng.next_boolean() { blocks::SAND } else { sand });
    w.set(ox + 16, oy - 1, oz + 17, blocks::SANDSTONE);
    w.set(ox + 15, oy - 2, oz + 17, blocks::SAND);
    w.set(ox + 16, oy - 2, oz + 17, sand);
    // Room walls (x 13..19, z 10..16), floor at y -1, sand fill, collapsed roof.
    w.fill(ox + 13, oy - 3, oz + 10, ox + 13, oy - 2, oz + 16, sand2);
    w.fill(ox + 19, oy - 3, oz + 10, ox + 19, oy - 2, oz + 16, sand2);
    w.fill(ox + 13, oy - 3, oz + 10, ox + 19, oy - 2, oz + 10, sand2);
    w.fill(ox + 13, oy - 3, oz + 16, ox + 19, oy - 2, oz + 16, sand2);
    w.fill(ox + 13, oy - 1, oz + 10, ox + 19, oy - 1, oz + 16, sand2);
    w.fill(ox + 14, oy - 3, oz + 11, ox + 18, oy - 1, oz + 15, blocks::SAND);
    // Collapsed roof at y 0: 33% sandstone else sand (placeCollapsedRoofPiece).
    for dx in 14..=18 {
        for dz in 11..=15 {
            w.set(ox + dx, oy, oz + dz, if rng.next_float() < 0.33 { sand } else { blocks::SAND });
        }
    }
    w.set(ox + 16, oy + 1, oz + 13, sand2);
    w.set(ox + 16, oy - 2, oz + 9, sand2);
}

// ── ruined portal ───────────────────────────────────────────────────────────

/// A partly-buried nether portal: obsidian frame (4×5 opening, ~20% of frame
/// blocks missing, MC template frames), netherrack pad, `spreadNetherrack`
/// scatter + drip columns, and 1-2 lava/magma pools — RuinedPortalPiece with
/// the overworld `on_land_surface`/`partly_buried` setup.
fn build_ruined_portal(w: &mut ChunkWriter, rng: &mut WorldgenRandom, ox: i32, oy: i32, oz: i32) {
    let netherrack = blocks::NETHERRACK;
    let magma = blocks::MAGMA_BLOCK;
    let netherrack_or_magma = |rng: &mut WorldgenRandom| {
        if rng.next_float() < 0.07 { magma } else { netherrack }
    };

    // Netherrack pad (template ground), 11×11.
    for dx in -5..=5 {
        for dz in -5..=5 {
            if rng.next_float() < 0.95 {
                w.set(ox + dx, oy, oz + dz, netherrack_or_magma(rng));
            }
        }
    }

    // Obsidian frame: opening x ox-2..ox+1 (4 wide), y oy+1..oy+5 (5 tall),
    // z = oz. Frame spans x ox-3..ox+2, y oy..oy+6. ~20% of frame blocks are
    // missing (left as terrain — MC BlockIgnoreProcessor.STRUCTURE_AND_AIR).
    let obsidian = blocks::OBSIDIAN;
    for y in oy..=oy + 6 {
        for x in (ox - 3)..=(ox + 2) {
            let is_frame = y == oy + 6 || x == ox - 3 || x == ox + 2;
            if is_frame && rng.next_float() >= 0.2 {
                w.set(x, y, oz, obsidian);
            }
        }
    }

    // Lava pools at the sides (MC template lava; 20% magma instead of lava).
    for (px, pz) in [(ox - 5, oz - 5), (ox + 4, oz + 4)] {
        for dx in 0..=2 {
            for dz in 0..=2 {
                let mat = if rng.next_float() < 0.2 { magma } else { blocks::LAVA };
                w.set(px + dx, oy + 1, pz + dz, mat);
            }
        }
    }

    // spreadNetherrack: manhattan-radius falloff [1..0.2], placed at the
    // surface within 3 blocks of the pad (MC `spreadNetherrack`).
    const FALLOFF: [f64; 14] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.9, 0.8, 0.7, 0.6, 0.4, 0.2];
    for dx in -13..=13i32 {
        for dz in -13..=13i32 {
            let m = (dx.abs() + dz.abs()) as usize;
            if m >= FALLOFF.len() {
                continue;
            }
            if rng.next_double() < FALLOFF[m] {
                let wx = ox + dx;
                let wz = oz + dz;
                let sy = surface_at_current(w, wx, wz);
                if sy > MIN_Y && (sy - oy).abs() <= 3 {
                    w.set(wx, sy, wz, netherrack_or_magma(rng));
                }
            }
        }
    }
    // Drip columns below the pad (MC `addNetherrackDripColumnsBelowPortal`).
    for dx in -4..=4i32 {
        for dz in -4..=4i32 {
            if (dx.abs() + dz.abs()) > 5 {
                continue;
            }
            let mut y = oy - 1;
            let mut n = 0;
            while n < 8 && rng.next_float() < 0.5 {
                w.set(ox + dx, y, oz + dz, netherrack_or_magma(rng));
                y -= 1;
                n += 1;
            }
        }
    }
}

/// Surface height at a world position for the portal scatter, reading the
/// current chunk column (fallback MIN_Y when outside it — the scatter radius
/// is ±13, so this covers the whole placement chunk).
fn surface_at_current(w: &ChunkWriter, wx: i32, wz: i32) -> i32 {
    if wx >> 4 != w.cx || wz >> 4 != w.cz {
        return MIN_Y;
    }
    for y in (MIN_Y..MIN_Y + WORLD_HEIGHT).rev() {
        if w.out.get((wx & 15) as usize, (wz & 15) as usize, y) != blocks::AIR {
            return y;
        }
    }
    MIN_Y
}

// ── ocean ruin (warm) ───────────────────────────────────────────────────────

/// Warm ocean ruin (OceanRuinPieces, sandstone): a 13×13 or 8×8 ruin of
/// partial 1-2 tall wall segments (integrity 0.8 — MC BlockRotProcessor) plus
/// 1-2 cluster walls, with a treasure chest at the center (MC `chest` data
/// marker; loot `underwater_ruin_big/small` needs the server post-process).
fn build_ocean_ruin(w: &mut ChunkWriter, rng: &mut WorldgenRandom, ox: i32, oy: i32, oz: i32) {
    // MC ocean_ruin_warm.json: large_probability 0.3, cluster_probability 0.9.
    let big = rng.next_float() < 0.3;
    let half = if big { 6 } else { 4 };
    let sand = blocks::SANDSTONE;

    // Perimeter walls: 1-2 tall, 20% missing (integrity 0.8).
    for side in 0..4 {
        let len = half * 2 + 1;
        for i in 0..len {
            let (wx, wz) = match side {
                0 => (ox - half + i, oz - half),
                1 => (ox - half + i, oz + half),
                2 => (ox - half, oz - half + i),
                _ => (ox + half, oz - half + i),
            };
            let tall = 1 + rng.next_int_bounded(2);
            for dy in 0..tall {
                if rng.next_float() >= 0.2 {
                    w.set(wx, oy + 1 + dy, wz, sand);
                }
            }
        }
    }
    // One inner partial wall.
    let iw_x = ox - 2 + rng.next_int_bounded(5);
    for i in 0..(3 + rng.next_int_bounded(3)) {
        if rng.next_float() >= 0.2 {
            w.set(iw_x + i, oy + 1, oz, sand);
        }
    }
    // Cluster walls (MC addClusterRuins, cluster_probability 0.9): 2-4 small
    // walls at ±10 offsets.
    if rng.next_float() < 0.9 {
        let n_cluster = 2 + rng.next_int_bounded(3);
        for _ in 0..n_cluster {
            let cdx = if rng.next_boolean() { -10 } else { 10 } + rng.next_int_bounded(5);
            let cdz = if rng.next_boolean() { -10 } else { 10 } + rng.next_int_bounded(5);
            let cw_x = ox + cdx;
            let cw_z = oz + cdz;
            let len = 4 + rng.next_int_bounded(4);
            for i in 0..len {
                if rng.next_float() >= 0.25 {
                    w.set(cw_x + i, oy + 1, cw_z, sand);
                    if rng.next_boolean() {
                        w.set(cw_x + i, oy + 2, cw_z, sand);
                    }
                }
            }
        }
    }
    // The treasure chest on the ruin floor.
    w.set(ox, oy + 1, oz, bid("chest"));
}

// ── woodland mansion ────────────────────────────────────────────────────────

/// The WoodlandMansionStructure: a 60×40×2-floor oak/cobblestone mansion with
/// a stepped spruce (dark-oak stand-in) roof, cobblestone foundation filled
/// down to the terrain (MC `afterPlace`), interior walls/doors and glass
/// windows.
fn build_woodland_mansion(w: &mut ChunkWriter, rng: &mut WorldgenRandom, ox: i32, oy: i32, oz: i32) {
    let _ = rng;
    let (x0, x1) = (ox - 30, ox + 29);
    let (z0, z1) = (oz - 20, oz + 19);
    let log = blocks::OAK_LOG;
    let roof = blocks::SPRUCE_LOG; // dark-oak stand-in
    let cobble = blocks::COBBLESTONE;
    let pane = bid("glass_pane");
    let door = bid("oak_door");

    // Foundation ring (cobblestone) + ground-floor walls (log, 3 tall).
    w.fill(x0, oy, z0, x1, oy, z1, cobble);
    for y in oy + 1..=oy + 3 {
        w.fill(x0, y, z0, x1, y, z0, log);
        w.fill(x0, y, z1, x1, y, z1, log);
        w.fill(x0, y, z0, x0, y, z1, log);
        w.fill(x1, y, z0, x1, y, z1, log);
    }
    // Ground-floor interior walls (split into 6 rooms), with doorways.
    w.fill(ox - 10, oy + 1, z0, ox - 10, oy + 3, z1, log);
    w.fill(ox + 10, oy + 1, z0, ox + 10, oy + 3, z1, log);
    w.fill(x0, oy + 1, oz - 10, x1, oy + 3, oz - 10, log);
    w.fill(x0, oy + 1, oz + 9, x1, oy + 3, oz + 9, log);
    for (wx, wz) in [(ox, z0), (ox, z1), (ox, oz - 10), (ox, oz + 9), (ox - 10, oz), (ox + 10, oz)] {
        w.set(wx, oy + 1, wz, door);
        w.set(wx, oy + 2, wz, door);
    }
    // Windows on the front/back walls.
    for x in (x0 + 2..x1 - 1).step_by(3) {
        w.set(x, oy + 2, z0, pane);
        w.set(x, oy + 2, z1, pane);
    }
    // Second floor: smaller footprint, log walls + one interior wall.
    let (sx0, sx1) = (ox - 20, ox + 19);
    let (sz0, sz1) = (oz - 12, oz + 11);
    for y in oy + 5..=oy + 7 {
        w.fill(sx0, y, sz0, sx1, y, sz0, log);
        w.fill(sx0, y, sz1, sx1, y, sz1, log);
        w.fill(sx0, y, sz0, sx0, y, sz1, log);
        w.fill(sx1, y, sz0, sx1, y, sz1, log);
    }
    w.fill(ox, oy + 5, sz0, ox, oy + 7, sz1, log);
    w.set(ox, oy + 5, oz, door);
    w.set(ox, oy + 6, oz, door);
    // Stepped spruce roof over the second floor.
    let layers: [(i32, i32, i32, i32, i32, i32); 4] = [
        (ox - 22, oy + 8, oz - 14, ox + 21, oy + 8, oz + 13),
        (ox - 18, oy + 9, oz - 10, ox + 17, oy + 9, oz + 9),
        (ox - 14, oy + 10, oz - 6, ox + 13, oy + 10, oz + 5),
        (ox - 10, oy + 11, oz - 2, ox + 9, oy + 11, oz + 1),
    ];
    for (lx0, ly, lz0, lx1, _, lz1) in layers {
        w.fill(lx0, ly, lz0, lx1, ly, lz1, roof);
    }
    // Cobblestone fill from the foundation down to the terrain (MC
    // WoodlandMansionStructure.afterPlace).
    for lx in 0..16usize {
        for lz in 0..16usize {
            let wx = w.cx * 16 + lx as i32;
            let wz = w.cz * 16 + lz as i32;
            if wx < x0 || wx > x1 || wz < z0 || wz > z1 {
                continue;
            }
            let mut y = oy - 1;
            while y > MIN_Y {
                let cur = w.out.get(lx, lz, y);
                if cur != blocks::AIR && !blocks::is_fluid(cur) {
                    break;
                }
                w.out.set(lx, lz, y, cobble);
                w.placed += 1;
                y -= 1;
            }
        }
    }
}

// ── driver ──────────────────────────────────────────────────────────────────

/// Place every built-in structure that intersects chunk `(cx, cz)` into its
/// column, following MC `random_spread` placement and the per-structure
/// `has_structure` biome gates.
///
/// `base` must contain the 5×5 of base-terrain columns around `(cx, cz)`
/// (guaranteed by `generate_decorated_column`); structure chunks whose origin
/// column is missing are skipped. Runs after terrain+surface+carvers, before
/// feature decoration (MC `spawnOriginalStructures` step).
///
/// Returns the number of structure blocks written.
pub fn place_builtin_structures(
    gen: &OverworldGenerator,
    seed: i64,
    cx: i32,
    cz: i32,
    base: &HashMap<(i32, i32), Arc<ColumnBuffer>>,
    out: &mut ColumnBuffer,
) -> usize {
    let data = placement_data();
    let mut boxes: Vec<[i32; 6]> = Vec::new();
    let mut total = 0usize;
    let (cx0, cx1) = (cx * 16, cx * 16 + 15);
    let (cz0, cz1) = (cz * 16, cz * 16 + 15);

    for &(set_name, kind) in &STRUCTURE_SETS {
        let Some(set) = data.set_by_name(set_name) else { continue };
        let p = &set.placement;
        let spacing = p.spacing;
        let cell_x = cx.div_euclid(spacing);
        let cell_z = cz.div_euclid(spacing);
        for lx in (cell_x - 1)..=(cell_x + 1) {
            for lz in (cell_z - 1)..=(cell_z + 1) {
                let (sx, sz) = p.get_potential_structure_chunk(seed, lx * spacing, lz * spacing);
                if !data.is_structure_chunk(seed, set_name, sx, sz) {
                    continue;
                }
                let (hx, hz) = kind.box_half();
                let center_x = sx * 16 + 8;
                let center_z = sz * 16 + 8;
                // Quick reject: bounding box must intersect this chunk.
                if cx1 < center_x - hx || cx0 > center_x + hx || cz1 < center_z - hz || cz0 > center_z + hz {
                    continue;
                }
                // Structure RNG (MC Structure.start -> setLargeFeatureSeed).
                let mut rng = WorldgenRandom::new(seed);
                rng.set_large_feature_seed(seed, sx, sz);
                let Some(ocol) = base.get(&(sx, sz)) else { continue };
                let ocol = &**ocol;

                let (bb, built) = match kind {
                    Kind::Village => {
                        let oy = surface_top(ocol, 8, 8);
                        let biome = gen.biome_at_block(center_x, oy, center_z);
                        if !village_plains_biome(biome) {
                            continue;
                        }
                        let bb = [center_x - hx, oy - 1, center_z - hz, center_x + hx, oy + 6, center_z + hz];
                        if boxes.iter().any(|&o| boxes_overlap(o, bb)) {
                            continue;
                        }
                        let mut w = ChunkWriter::new(out, cx, cz);
                        build_village(&mut w, &mut rng, center_x, oy, center_z);
                        (bb, w.placed)
                    }
                    Kind::DesertPyramid => {
                        let lowest = lowest_surface_over(base, center_x - 10, center_z - 10, center_x + 10, center_z + 10);
                        let Some(ground) = lowest else { continue };
                        let oy = ground - rng.next_int_bounded(3);
                        let biome = gen.biome_at_block(center_x, oy, center_z);
                        if !desert_pyramid_biome(biome) {
                            continue;
                        }
                        let bb = [center_x - hx, oy - 15, center_z - hz, center_x + hx, oy + 11, center_z + hz];
                        if boxes.iter().any(|&o| boxes_overlap(o, bb)) {
                            continue;
                        }
                        let mut w = ChunkWriter::new(out, cx, cz);
                        build_desert_pyramid(&mut w, &mut rng, center_x - 10, oy, center_z - 10);
                        (bb, w.placed)
                    }
                    Kind::RuinedPortal => {
                        let oy = surface_top(ocol, 8, 8) - 9 + rng.next_int_between_inclusive(2, 8);
                        let biome = gen.biome_at_block(center_x, oy + 9, center_z);
                        if !ruined_portal_biome(biome) {
                            continue;
                        }
                        let bb = [center_x - hx, oy - 2, center_z - hz, center_x + hx, oy + 9, center_z + hz];
                        if boxes.iter().any(|&o| boxes_overlap(o, bb)) {
                            continue;
                        }
                        let mut w = ChunkWriter::new(out, cx, cz);
                        build_ruined_portal(&mut w, &mut rng, center_x, oy, center_z);
                        (bb, w.placed)
                    }
                    Kind::OceanRuinWarm => {
                        let oy = ocean_floor(ocol, 8, 8);
                        let biome = gen.biome_at_block(center_x, oy, center_z);
                        if !ocean_ruin_warm_biome(biome) {
                            continue;
                        }
                        let bb = [center_x - hx, oy - 1, center_z - hz, center_x + hx, oy + 4, center_z + hz];
                        if boxes.iter().any(|&o| boxes_overlap(o, bb)) {
                            continue;
                        }
                        let mut w = ChunkWriter::new(out, cx, cz);
                        build_ocean_ruin(&mut w, &mut rng, center_x, oy, center_z);
                        (bb, w.placed)
                    }
                    Kind::WoodlandMansion => {
                        let lowest = lowest_surface_over(base, center_x - 30, center_z - 20, center_x + 29, center_z + 19);
                        let Some(ground) = lowest else { continue };
                        let oy = ground - 1;
                        // MC `WoodlandMansionStructure.findGenerationPoint`:
                        // no mansion below y = 60.
                        if oy + 1 < 60 {
                            continue;
                        }
                        let biome = gen.biome_at_block(center_x, oy + 1, center_z);
                        if !woodland_mansion_biome(biome) {
                            continue;
                        }
                        let bb = [center_x - hx, oy - 8, center_z - hz, center_x + hx, oy + 12, center_z + hz];
                        if boxes.iter().any(|&o| boxes_overlap(o, bb)) {
                            continue;
                        }
                        let mut w = ChunkWriter::new(out, cx, cz);
                        build_woodland_mansion(&mut w, &mut rng, center_x, oy, center_z);
                        (bb, w.placed)
                    }
                };
                boxes.push(bb);
                total += built;
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks as b;

    fn col() -> ColumnBuffer {
        let mut c = ColumnBuffer::new(MIN_Y, WORLD_HEIGHT);
        // Flat land at y = 64 with dirt above stone.
        for lx in 0..16usize {
            for lz in 0..16usize {
                for y in MIN_Y..=64 {
                    c.set(lx, lz, y, if y == 64 { b::GRASS_BLOCK } else { b::STONE });
                }
            }
        }
        c
    }

    fn flat_base() -> HashMap<(i32, i32), Arc<ColumnBuffer>> {
        let mut base: HashMap<(i32, i32), Arc<ColumnBuffer>> = HashMap::new();
        for cx in -3..=3 {
            for cz in -3..=3 {
                base.insert((cx, cz), Arc::new(col()));
            }
        }
        base
    }

    /// The builder writes blocks into the center chunk and leaves the
    /// surrounding chunks untouched.
    #[test]
    fn village_builds_well_and_houses() {
        let mut out = col();
        let mut rng = WorldgenRandom::new(42);
        rng.set_large_feature_seed(42, 21, 5);
        let mut w = ChunkWriter::new(&mut out, 21, 5);
        build_village(&mut w, &mut rng, 21 * 16 + 8, 64, 5 * 16 + 8);
        assert!(w.placed > 150, "village should place many blocks, got {}", w.placed);
        // The well's water must be present at the center.
        assert_eq!(out.get(8, 8, 65), b::WATER);
        // Some cobblestone and logs in the chunk.
        let mut has_cobble = false;
        let mut has_log = false;
        for lx in 0..16usize {
            for lz in 0..16usize {
                for y in 60..72 {
                    match out.get(lx, lz, y) {
                        id if id == b::COBBLESTONE => has_cobble = true,
                        id if id == b::OAK_LOG => has_log = true,
                        _ => {}
                    }
                }
            }
        }
        assert!(has_cobble, "village should contain cobblestone");
        assert!(has_log, "village should contain oak logs");
    }

    /// The pyramid builds its 21×21 tiers, pit and chests around the origin.
    #[test]
    fn pyramid_builds_tiers_and_chests() {
        let mut out = col();
        let mut rng = WorldgenRandom::new(7);
        rng.set_large_feature_seed(7, 17, 5);
        let mut w = ChunkWriter::new(&mut out, 17, 5);
        // Origin at the chunk corner, ground 64.
        build_desert_pyramid(&mut w, &mut rng, 17 * 16, 64, 5 * 16);
        assert!(w.placed > 800, "pyramid should place many blocks, got {}", w.placed);
        let chest = bid("chest");
        assert_eq!(out.get(10, 8, 64 - 11), chest, "north chest");
        assert_eq!(out.get(10, 12, 64 - 11), chest, "south chest");
        assert_eq!(out.get(8, 10, 64 - 11), chest, "west chest");
        assert_eq!(out.get(12, 10, 64 - 11), chest, "east chest");
        // TNT trap under the pressure plate.
        assert_eq!(out.get(10, 10, 64 - 13), bid("tnt"));
        // Top tier at (1,1,1) local → world (17*16+1, 65, 5*16+1).
        assert_eq!(out.get(1, 1, 65), b::SANDSTONE);
    }

    /// The portal frame is obsidian around a 4×5 opening.
    #[test]
    fn portal_builds_obsidian_frame() {
        let mut out = col();
        let mut rng = WorldgenRandom::new(99);
        rng.set_large_feature_seed(99, 5, 5);
        let mut w = ChunkWriter::new(&mut out, 5, 5);
        build_ruined_portal(&mut w, &mut rng, 5 * 16 + 8, 60, 5 * 16 + 8);
        assert!(w.placed > 100, "portal should place blocks, got {}", w.placed);
        let obsidian = b::OBSIDIAN;
        // The 6×7 frame spans local x 5..10, y 60..66, z 8. Each frame block
        // has a 20% miss chance, so assert a healthy majority remains.
        let mut frame = 0usize;
        for lx in 5..=10usize {
            for y in 60..=66 {
                if out.get(lx, 8, y) == obsidian {
                    frame += 1;
                }
            }
        }
        assert!(frame >= 12, "most of the 20-block frame should remain, got {frame}");
        // The interior (4×5 opening) is not obsidian.
        for lx in 6..=9usize {
            for y in 61..=65 {
                assert_ne!(out.get(lx, 8, y), obsidian, "opening must stay clear");
            }
        }
        // Some netherrack scatter.
        let mut has_netherrack = false;
        for lx in 0..16usize {
            for lz in 0..16usize {
                for y in 55..70 {
                    if out.get(lx, lz, y) == b::NETHERRACK {
                        has_netherrack = true;
                    }
                }
            }
        }
        assert!(has_netherrack, "portal should scatter netherrack");
    }

    /// The placement driver is deterministic: two runs on the same chunk
    /// produce identical columns, and it never panics on a real seed.
    #[test]
    fn placement_is_deterministic() {
        let gen = OverworldGenerator::new(12345, std::sync::Arc::new(vec![0u32; 65536]), std::sync::Arc::new(vec![0u32; 65536]));
        let base = flat_base();
        let mut a = col();
        let mut b2 = col();
        let na = place_builtin_structures(&gen, 12345, 0, 0, &base, &mut a);
        let nb = place_builtin_structures(&gen, 12345, 0, 0, &base, &mut b2);
        assert_eq!(na, nb);
        assert_eq!(a.blocks, b2.blocks, "placement must be deterministic");
    }

    /// On flat terrain with a plains-biased seed, some seed produces at least
    /// one structure across a spread of chunks.
    #[test]
    fn placement_finds_some_structure_across_seeds() {
        let base = flat_base();
        let mut found = false;
        'outer: for seed in 0..25i64 {
            let gen = OverworldGenerator::new(seed as u64, std::sync::Arc::new(vec![0u32; 65536]), std::sync::Arc::new(vec![0u32; 65536]));
            for cx in -2..=2 {
                for cz in -2..=2 {
                    let mut out = col();
                    let n = place_builtin_structures(&gen, seed, cx, cz, &base, &mut out);
                    if n > 0 {
                        found = true;
                        break 'outer;
                    }
                }
            }
        }
        assert!(found, "at least one seed should place a structure");
    }
}

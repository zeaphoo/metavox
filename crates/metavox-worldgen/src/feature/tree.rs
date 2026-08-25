//! Tree feature (`minecraft:tree`), ported 1:1 from `TreeFeature`,
//! `StraightTrunkPlacer`/`FancyTrunkPlacer`, `BlobFoliagePlacer`/
//! `FancyFoliagePlacer`, `TwoLayersFeatureSize` and `BeehiveDecorator`.
//!
//! The RNG stream is reproduced exactly: trunk height draws, per-corner leaf
//! `nextInt(2)` skips, and the beehive decorator's `nextFloat`/shuffle/occupant
//! draws all consume the same values in the same order as the Java code, so a
//! given `(seed, chunk, origin)` produces the identical tree.

use metavox_core::block::BlockId;

use crate::blocks;
use crate::feature::placement::IntProvider;
use crate::feature::provider::StateProvider;
use crate::feature::region::{DecorWrite, DecorationRegion, HeightmapKind};
use crate::random::WorldgenRandom;

/// `TrunkPlacer` — how the trunk is built.
#[derive(Clone, Debug)]
pub enum TrunkPlacer {
    /// `minecraft:straight_trunk_placer`.
    Straight { base_height: i32, height_rand_a: i32, height_rand_b: i32 },
    /// `minecraft:fancy_trunk_placer`.
    Fancy { base_height: i32, height_rand_a: i32, height_rand_b: i32 },
}

impl TrunkPlacer {
    /// `TrunkPlacer.getTreeHeight`.
    fn get_tree_height(&self, rng: &mut WorldgenRandom) -> i32 {
        let (base, rand_a, rand_b) = match self {
            Self::Straight { base_height, height_rand_a, height_rand_b }
            | Self::Fancy { base_height, height_rand_a, height_rand_b } => {
                (*base_height, *height_rand_a, *height_rand_b)
            }
        };
        base + rng.next_int_bounded(rand_a + 1) + rng.next_int_bounded(rand_b + 1)
    }
}

/// `FoliagePlacer` — how the leaf blob is built.
#[derive(Clone, Debug)]
pub enum FoliagePlacer {
    /// `minecraft:blob_foliage_placer`.
    Blob { radius: IntProvider, offset: IntProvider, height: i32 },
    /// `minecraft:fancy_foliage_placer`.
    Fancy { radius: IntProvider, offset: IntProvider, height: i32 },
    /// `minecraft:spruce_foliage_placer`.
    Spruce { radius: IntProvider, offset: IntProvider, trunk_height: IntProvider },
    /// `minecraft:pine_foliage_placer`.
    Pine { radius: IntProvider, offset: IntProvider, height: IntProvider },
}

impl FoliagePlacer {
    fn radius_offset(&self) -> &IntProvider {
        match self {
            Self::Blob { radius, .. }
            | Self::Fancy { radius, .. }
            | Self::Spruce { radius, .. }
            | Self::Pine { radius, .. } => radius,
        }
    }

    fn offset_provider(&self) -> &IntProvider {
        match self {
            Self::Blob { offset, .. }
            | Self::Fancy { offset, .. }
            | Self::Spruce { offset, .. }
            | Self::Pine { offset, .. } => offset,
        }
    }

    /// `FoliagePlacer.foliageHeight`. Blob/fancy return the constant; spruce is
    /// `max(4, treeHeight - trunkHeight.sample)`; pine is `height.sample`.
    fn foliage_height(&self, rng: &mut WorldgenRandom, tree_height: i32) -> i32 {
        match self {
            Self::Blob { height, .. } | Self::Fancy { height, .. } => *height,
            Self::Spruce { trunk_height, .. } => (tree_height - trunk_height.sample(rng)).max(4),
            Self::Pine { height, .. } => height.sample(rng),
        }
    }

    /// `FoliagePlacer.foliageRadius`. Base is `radius.sample`; pine adds an
    /// extra `nextInt(max(k + 1, 1))` draw (`k = treeHeight - foliageHeight`).
    fn foliage_radius(&self, rng: &mut WorldgenRandom, k: i32) -> i32 {
        let base = self.radius_offset().sample(rng);
        match self {
            Self::Pine { .. } => base + rng.next_int_bounded((k + 1).max(1)),
            _ => base,
        }
    }
}

/// `TwoLayersFeatureSize`.
#[derive(Clone, Debug)]
pub struct TwoLayers {
    pub limit: i32,
    pub lower_size: i32,
    pub upper_size: i32,
    pub min_clipped_height: Option<i32>,
}

impl TwoLayers {
    /// `FeatureSize.getSizeAtHeight`.
    fn size_at_height(&self, _height: i32, y: i32) -> i32 {
        if y < self.limit {
            self.lower_size
        } else {
            self.upper_size
        }
    }
}

/// `TreeDecorator`.
#[derive(Clone, Debug)]
pub enum TreeDecorator {
    /// `minecraft:beehive`.
    Beehive { probability: f32 },
    /// `minecraft:place_on_ground` — scatter blocks (e.g. leaf litter) on solid
    /// ground around the trunk base. The provider's states may be `UNMODELED`.
    PlaceOnGround {
        tries: i32,
        radius: i32,
        height: i32,
        provider: StateProvider,
    },
}

/// `TreeConfiguration`.
#[derive(Clone, Debug)]
pub struct TreeConfig {
    pub trunk_provider: StateProvider,
    pub trunk_placer: TrunkPlacer,
    pub foliage_provider: StateProvider,
    pub foliage_placer: FoliagePlacer,
    pub dirt_provider: StateProvider,
    pub minimum_size: TwoLayers,
    pub decorators: Vec<TreeDecorator>,
    pub ignore_vines: bool,
    pub force_dirt: bool,
}

/// `FoliagePlacer.FoliageAttachment`.
#[derive(Clone, Copy, Debug)]
struct FoliageAttachment {
    pos: (i32, i32, i32),
    radius_offset: i32,
    double_trunk: bool,
}

/// `FancyTrunkPlacer.FoliageCoords`.
#[derive(Clone, Copy, Debug)]
struct FoliageCoords {
    attachment: FoliageAttachment,
    branch_base: i32,
}

// ── Block predicates ─────────────────────────────────────────────────

/// `TreeFeature.validTreePos` — air or `REPLACEABLE_BY_TREES`.
fn valid_tree_pos(id: BlockId) -> bool {
    id.0 == blocks::AIR.0
        || blocks::is_leaves(id)
        || blocks::is_plant(id)
        || id.0 == blocks::WATER.0
}

/// `TrunkPlacer.isFree` — `validTreePos` or a log.
fn is_free(id: BlockId) -> bool {
    valid_tree_pos(id) || blocks::is_log(id)
}

/// `TrunkPlacer.isDirt` — `Feature.isDirt` (DIRT tag) minus grass_block/mycelium.
fn is_dirt_strict(id: BlockId) -> bool {
    id.0 == blocks::DIRT.0
        || id.0 == blocks::PODZOL.0
        || id.0 == blocks::COARSE_DIRT.0
        || id.0 == blocks::MUD.0
}

fn set_block(
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    x: i32,
    y: i32,
    z: i32,
    block: BlockId,
) {
    if region.set_block(x, y, z, block) {
        writes.push(DecorWrite { x, y, z, block });
    }
}

// ── TreeFeature.place / doPlace ──────────────────────────────────────

/// `TreeFeature.place` — the top-level driver. Returns whether the tree placed.
pub fn place_tree(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
) -> bool {
    let (bx, by, bz) = pos;
    let mut logs: Vec<(i32, i32, i32)> = Vec::new();
    let mut leaves: Vec<(i32, i32, i32)> = Vec::new();

    let placed = do_place(config, region, writes, rng, bx, by, bz, &mut logs, &mut leaves);

    if placed && (!logs.is_empty() || !leaves.is_empty()) {
        if !config.decorators.is_empty() {
            // `TreeDecorator.Context` sorts logs/leaves by Y (stable).
            logs.sort_by_key(|p| p.1);
            leaves.sort_by_key(|p| p.1);
            for dec in &config.decorators {
                place_decorator(dec, region, writes, rng, &logs, &leaves);
            }
        }
        true
    } else {
        false
    }
}

/// `TreeFeature.doPlace`.
fn do_place(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    bx: i32,
    by: i32,
    bz: i32,
    logs: &mut Vec<(i32, i32, i32)>,
    leaves: &mut Vec<(i32, i32, i32)>,
) -> bool {
    let i = config.trunk_placer.get_tree_height(rng);
    let j = config.foliage_placer.foliage_height(rng, i);
    let k = i - j;
    let l = config.foliage_placer.foliage_radius(rng, k);

    // No root placer: trunk origin == base origin.
    let i1 = by;
    let j1 = by + i + 1;

    let min_y = region.min_y();
    let max_y = min_y + crate::WORLD_HEIGHT;
    if i1 < min_y + 1 || j1 > max_y + 1 {
        return false;
    }

    let min_clip = config.minimum_size.min_clipped_height;
    let k1 = get_max_free_tree_height(config, region, i, bx, by, bz);
    if k1 < i && (min_clip.is_none() || k1 < min_clip.unwrap()) {
        return false;
    }

    let attachments = match &config.trunk_placer {
        TrunkPlacer::Straight { .. } => {
            place_trunk_straight(config, region, writes, rng, k1, bx, by, bz, logs)
        }
        TrunkPlacer::Fancy { .. } => {
            place_trunk_fancy(config, region, writes, rng, k1, bx, by, bz, logs)
        }
    };

    for att in &attachments {
        match &config.foliage_placer {
            FoliagePlacer::Blob { .. } => {
                create_foliage_blob(config, region, writes, rng, att, j, l, leaves);
            }
            FoliagePlacer::Fancy { .. } => {
                create_foliage_fancy(config, region, writes, rng, att, j, l, leaves);
            }
            FoliagePlacer::Spruce { .. } => {
                create_foliage_spruce(config, region, writes, rng, att, j, l, leaves);
            }
            FoliagePlacer::Pine { .. } => {
                create_foliage_pine(config, region, writes, rng, att, j, l, leaves);
            }
        }
    }
    true
}

/// `TreeFeature.getMaxFreeTreeHeight` (no RNG).
fn get_max_free_tree_height(
    config: &TreeConfig,
    region: &DecorationRegion,
    i: i32,
    bx: i32,
    by: i32,
    bz: i32,
) -> i32 {
    for j in 0..=i + 1 {
        let k = config.minimum_size.size_at_height(i, j);
        for l in -k..=k {
            for i1 in -k..=k {
                let id = region.get_block(bx + l, by + j, bz + i1);
                if !is_free(id) {
                    return j - 2;
                }
            }
        }
    }
    i
}

// ── Trunk placers ────────────────────────────────────────────────────

/// `TrunkPlacer.setDirtAt`.
fn set_dirt_at(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    x: i32,
    y: i32,
    z: i32,
) {
    if config.force_dirt || !is_dirt_strict(region.get_block(x, y, z)) {
        let state = config.dirt_provider.get_state(rng, x, y, z);
        set_block(region, writes, x, y, z, state);
    }
}

/// `TrunkPlacer.placeLog`.
fn place_log(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    x: i32,
    y: i32,
    z: i32,
    logs: &mut Vec<(i32, i32, i32)>,
) -> bool {
    if valid_tree_pos(region.get_block(x, y, z)) {
        let state = config.trunk_provider.get_state(rng, x, y, z);
        set_block(region, writes, x, y, z, state);
        logs.push((x, y, z));
        true
    } else {
        false
    }
}

/// `StraightTrunkPlacer.placeTrunk`.
fn place_trunk_straight(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    k1: i32,
    bx: i32,
    by: i32,
    bz: i32,
    logs: &mut Vec<(i32, i32, i32)>,
) -> Vec<FoliageAttachment> {
    set_dirt_at(config, region, writes, rng, bx, by - 1, bz);
    for j in 0..k1 {
        place_log(config, region, writes, rng, bx, by + j, bz, logs);
    }
    vec![FoliageAttachment { pos: (bx, by + k1, bz), radius_offset: 0, double_trunk: false }]
}

/// `FancyTrunkPlacer.placeTrunk`.
fn place_trunk_fancy(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    i: i32,
    bx: i32,
    by: i32,
    bz: i32,
    logs: &mut Vec<(i32, i32, i32)>,
) -> Vec<FoliageAttachment> {
    let j = i + 2;
    let k = ((j as f64) * 0.618).floor() as i32;

    set_dirt_at(config, region, writes, rng, bx, by - 1, bz);
    let l = 1.min((1.382 + (j as f64 / 13.0).powi(2)).floor() as i32);
    let i1 = by + k;
    let mut j1 = j - 5;
    let mut coords: Vec<FoliageCoords> = vec![FoliageCoords {
        attachment: FoliageAttachment { pos: (bx, by + j1, bz), radius_offset: 0, double_trunk: false },
        branch_base: i1,
    }];

    while j1 >= 0 {
        let f = tree_shape(j, j1);
        if f >= 0.0 {
            for _ in 0..l {
                let d2 = (f as f64) * (rng.next_float() as f64 + 0.328);
                let d3 = (rng.next_float() * 2.0) as f64 * std::f64::consts::PI;
                let d4 = d2 * d3.sin() + 0.5;
                let d5 = d2 * d3.cos() + 0.5;
                let blockpos1 = (bx + d4.floor() as i32, by + j1 - 1, bz + d5.floor() as i32);
                let blockpos2 = (blockpos1.0, blockpos1.1 + 5, blockpos1.2);
                if make_limb(config, region, writes, rng, blockpos1, blockpos2, false, logs) {
                    let l1 = bx - blockpos1.0;
                    let i2 = bz - blockpos1.2;
                    let d6 = blockpos1.1 as f64 - ((l1 * l1 + i2 * i2) as f64).sqrt() * 0.381;
                    let j2 = if d6 > i1 as f64 { i1 } else { d6 as i32 };
                    let blockpos3 = (bx, j2, bz);
                    if make_limb(config, region, writes, rng, blockpos3, blockpos1, false, logs) {
                        coords.push(FoliageCoords {
                            attachment: FoliageAttachment {
                                pos: blockpos1,
                                radius_offset: 0,
                                double_trunk: false,
                            },
                            branch_base: blockpos3.1,
                        });
                    }
                }
            }
        }
        j1 -= 1;
    }

    make_limb(config, region, writes, rng, (bx, by, bz), (bx, by + k, bz), true, logs);
    make_branches(config, region, writes, rng, j, (bx, by, bz), &coords, logs);

    coords
        .iter()
        .filter(|fc| trim_branches(j, fc.branch_base - by))
        .map(|fc| fc.attachment)
        .collect()
}

/// `FancyTrunkPlacer.makeLimb`. When `place` is false this only checks that the
/// path is free (consuming no RNG); when true it places logs along the path.
fn make_limb(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    from: (i32, i32, i32),
    to: (i32, i32, i32),
    place: bool,
    logs: &mut Vec<(i32, i32, i32)>,
) -> bool {
    if !place && from == to {
        return true;
    }
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let dz = to.2 - from.2;
    let steps = dx.abs().max(dy.abs()).max(dz.abs());
    let fx = dx as f32 / steps as f32;
    let fy = dy as f32 / steps as f32;
    let fz = dz as f32 / steps as f32;
    for j in 0..=steps {
        let x = from.0 + (0.5 + j as f32 * fx).floor() as i32;
        let y = from.1 + (0.5 + j as f32 * fy).floor() as i32;
        let z = from.2 + (0.5 + j as f32 * fz).floor() as i32;
        if place {
            place_log(config, region, writes, rng, x, y, z, logs);
        } else if !is_free(region.get_block(x, y, z)) {
            return false;
        }
    }
    true
}

/// `FancyTrunkPlacer.makeBranches`.
fn make_branches(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    i: i32,
    base: (i32, i32, i32),
    coords: &[FoliageCoords],
    logs: &mut Vec<(i32, i32, i32)>,
) {
    for fc in coords {
        let j = fc.branch_base;
        let blockpos1 = (base.0, j, base.2);
        if blockpos1 != fc.attachment.pos && trim_branches(i, j - base.1) {
            make_limb(config, region, writes, rng, blockpos1, fc.attachment.pos, true, logs);
        }
    }
}

/// `FancyTrunkPlacer.trimBranches`.
fn trim_branches(i: i32, j: i32) -> bool {
    (j as f64) >= (i as f64) * 0.2
}

/// `FancyTrunkPlacer.treeShape`.
fn tree_shape(i: i32, j: i32) -> f32 {
    if (j as f32) < (i as f32) * 0.3 {
        -1.0
    } else {
        let f = i as f32 / 2.0;
        let f1 = f - j as f32;
        let mut f2 = ((f * f - f1 * f1) as f64).sqrt() as f32;
        if f1 == 0.0 {
            f2 = f;
        } else if f1.abs() >= f {
            return 0.0;
        }
        f2 * 0.5
    }
}

// ── Foliage placers ──────────────────────────────────────────────────

/// `FoliagePlacer.tryPlaceLeaf`.
fn try_place_leaf(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    x: i32,
    y: i32,
    z: i32,
    leaves: &mut Vec<(i32, i32, i32)>,
) -> bool {
    if valid_tree_pos(region.get_block(x, y, z)) {
        let state = config.foliage_provider.get_state(rng, x, y, z);
        set_block(region, writes, x, y, z, state);
        leaves.push((x, y, z));
        true
    } else {
        false
    }
}

/// `FoliagePlacer.shouldSkipLocationSigned`.
fn should_skip_location_signed(
    rng: &mut WorldgenRandom,
    i: i32,
    j: i32,
    k: i32,
    l: i32,
    double_trunk: bool,
    kind: &FoliagePlacer,
) -> bool {
    let (i1, j1) = if double_trunk {
        (i.abs().min((i - 1).abs()), k.abs().min((k - 1).abs()))
    } else {
        (i.abs(), k.abs())
    };
    should_skip_location(rng, i1, j, j1, l, kind)
}

/// `shouldSkipLocation` for blob and fancy.
fn should_skip_location(
    rng: &mut WorldgenRandom,
    i: i32,
    j: i32,
    k: i32,
    l: i32,
    kind: &FoliagePlacer,
) -> bool {
    match kind {
        // `i == l && k == l && (nextInt(2) == 0 || j == 0)`
        FoliagePlacer::Blob { .. } => i == l && k == l && (rng.next_int_bounded(2) == 0 || j == 0),
        // `Mth.square(i + 0.5) + Mth.square(k + 0.5) > l*l` (no RNG)
        FoliagePlacer::Fancy { .. } => {
            let fi = i as f32 + 0.5;
            let fk = k as f32 + 0.5;
            fi * fi + fk * fk > (l * l) as f32
        }
        // `i == l && k == l && l > 0` (no RNG)
        FoliagePlacer::Spruce { .. } | FoliagePlacer::Pine { .. } => i == l && k == l && l > 0,
    }
}

/// `FoliagePlacer.placeLeavesRow`.
fn place_leaves_row(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    pos: (i32, i32, i32),
    i: i32,
    j: i32,
    double_trunk: bool,
    leaves: &mut Vec<(i32, i32, i32)>,
) {
    let k = if double_trunk { 1 } else { 0 };
    let (px, py, pz) = pos;
    for l in -i..=i + k {
        for i1 in -i..=i + k {
            if !should_skip_location_signed(rng, l, j, i1, i, double_trunk, &config.foliage_placer)
            {
                try_place_leaf(config, region, writes, rng, px + l, py + j, pz + i1, leaves);
            }
        }
    }
}

/// `BlobFoliagePlacer.createFoliage`.
fn create_foliage_blob(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    att: &FoliageAttachment,
    j: i32,
    k: i32,
    leaves: &mut Vec<(i32, i32, i32)>,
) {
    let l = config.foliage_placer.offset_provider().sample(rng);
    let mut i1 = l;
    while i1 >= l - j {
        let j1 = (k + att.radius_offset - 1 - i1 / 2).max(0);
        place_leaves_row(config, region, writes, rng, att.pos, j1, i1, att.double_trunk, leaves);
        i1 -= 1;
    }
}

/// `FancyFoliagePlacer.createFoliage`.
fn create_foliage_fancy(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    att: &FoliageAttachment,
    j: i32,
    k: i32,
    leaves: &mut Vec<(i32, i32, i32)>,
) {
    let l = config.foliage_placer.offset_provider().sample(rng);
    let mut i1 = l;
    while i1 >= l - j {
        let j1 = k + if i1 != l && i1 != l - j { 1 } else { 0 };
        place_leaves_row(config, region, writes, rng, att.pos, j1, i1, att.double_trunk, leaves);
        i1 -= 1;
    }
}

/// `SpruceFoliagePlacer.createFoliage`. Rows run from the offset down to
/// `-foliageHeight`; the row radius starts at `nextInt(2)` and grows each row,
/// resetting to a widening floor once it hits the running cap.
fn create_foliage_spruce(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    att: &FoliageAttachment,
    j: i32,
    k: i32,
    leaves: &mut Vec<(i32, i32, i32)>,
) {
    let l = config.foliage_placer.offset_provider().sample(rng);
    let mut i1 = rng.next_int_bounded(2);
    let mut j1 = 1;
    let mut b0 = 0;
    let mut k1 = l;
    while k1 >= -j {
        place_leaves_row(config, region, writes, rng, att.pos, i1, k1, att.double_trunk, leaves);
        if i1 >= j1 {
            i1 = b0;
            b0 = 1;
            j1 = (j1 + 1).min(k + att.radius_offset);
        } else {
            i1 += 1;
        }
        k1 -= 1;
    }
}

/// `PineFoliagePlacer.createFoliage`. Rows run from the offset down to
/// `offset - foliageHeight`; the radius grows to `radius + radiusOffset` then
/// shrinks by one on the second-to-last row.
fn create_foliage_pine(
    config: &TreeConfig,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    att: &FoliageAttachment,
    j: i32,
    k: i32,
    leaves: &mut Vec<(i32, i32, i32)>,
) {
    let l = config.foliage_placer.offset_provider().sample(rng);
    let mut i1 = 0;
    let mut j1 = l;
    while j1 >= l - j {
        place_leaves_row(config, region, writes, rng, att.pos, i1, j1, att.double_trunk, leaves);
        if i1 >= 1 && j1 == l - j + 1 {
            i1 -= 1;
        } else if i1 < k + att.radius_offset {
            i1 += 1;
        }
        j1 -= 1;
    }
}

// ── Tree decorators ──────────────────────────────────────────────────

/// Horizontal directions except NORTH (opposite of the SOUTH worldgen facing),
/// in `Direction.Plane.HORIZONTAL` iteration order: SOUTH, WEST, EAST.
const SPAWN_DIRECTIONS: [(i32, i32, i32); 3] = [(0, 0, 1), (-1, 0, 0), (1, 0, 0)];
const SOUTH: (i32, i32, i32) = (0, 0, 1);

/// Dispatch a single tree decorator. `logs`/`leaves` are Y-sorted (the
/// `TreeDecorator.Context` ordering).
fn place_decorator(
    dec: &TreeDecorator,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    logs: &[(i32, i32, i32)],
    leaves: &[(i32, i32, i32)],
) {
    match dec {
        TreeDecorator::Beehive { probability } => {
            place_beehive(*probability, region, rng, logs, leaves);
        }
        TreeDecorator::PlaceOnGround { tries, radius, height, provider } => {
            place_on_ground(*tries, *radius, *height, provider, region, writes, rng, logs);
        }
    }
}

/// `PlaceOnGroundDecorator.place`. Scatters the provider's state on solid
/// ground near the lowest trunk logs. The RNG stream is reproduced exactly —
/// three position draws per try plus one provider draw per would-be placement —
/// even though `UNMODELED` states (leaf litter) are never actually written.
fn place_on_ground(
    tries: i32,
    radius: i32,
    height: i32,
    provider: &StateProvider,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    logs: &[(i32, i32, i32)],
) {
    // `getLowestTrunkOrRootOfTree` — we have no root placer, so this is `logs`.
    let Some(&(fx, fy, fz)) = logs.first() else {
        return;
    };
    // Bounding box of the lowest-Y logs (logs are Y-sorted, so `fy` is lowest).
    let (mut min_x, mut max_x, mut min_z, mut max_z) = (fx, fx, fz, fz);
    for &(x, y, z) in logs {
        if y == fy {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_z = min_z.min(z);
            max_z = max_z.max(z);
        }
    }
    // `BoundingBox(j, i, l, k, i, i1).inflatedBy(radius, height, radius)`.
    let (bx0, bx1) = (min_x - radius, max_x + radius);
    let (by0, by1) = (fy - height, fy + height);
    let (bz0, bz1) = (min_z - radius, max_z + radius);
    for _ in 0..tries {
        let x = rng.next_int_between_inclusive(bx0, bx1);
        let y = rng.next_int_between_inclusive(by0, by1);
        let z = rng.next_int_between_inclusive(bz0, bz1);
        attempt_to_place_block_above(provider, region, writes, rng, x, y, z);
    }
}

/// `PlaceOnGroundDecorator.attemptToPlaceBlockAbove`. The provider draw happens
/// only when all placement conditions pass, exactly as in MC.
fn attempt_to_place_block_above(
    provider: &StateProvider,
    region: &mut DecorationRegion,
    writes: &mut Vec<DecorWrite>,
    rng: &mut WorldgenRandom,
    x: i32,
    y: i32,
    z: i32,
) {
    let above_air = region.get_block(x, y + 1, z).0 == blocks::AIR.0;
    let solid = blocks::is_solid_render(region.get_block(x, y, z));
    // `getHeightmapPos(MOTION_BLOCKING_NO_LEAVES, pos).getY() <= above.getY()`
    // → `getFirstAvailable <= y + 1` → `get_height <= y`.
    let hm = region.get_height(HeightmapKind::MotionBlockingNoLeaves, x, z);
    if above_air && solid && hm <= y {
        let state = provider.get_state(rng, x, y + 1, z);
        if state.0 != blocks::UNMODELED.0 {
            set_block(region, writes, x, y + 1, z, state);
        }
    }
}

/// `BeehiveDecorator.place`. The bee_nest block itself is not modelled, but the
/// RNG draws (probability check, shuffle, occupant counts) are reproduced so
/// the downstream stream stays in lock-step with MC.
fn place_beehive(
    probability: f32,
    region: &mut DecorationRegion,
    rng: &mut WorldgenRandom,
    logs: &[(i32, i32, i32)],
    leaves: &[(i32, i32, i32)],
) {
    if logs.is_empty() {
        return;
    }
    if rng.next_float() >= probability {
        return;
    }

    let i = if !leaves.is_empty() {
        (leaves[0].1 - 1).max(logs[0].1 + 1)
    } else {
        (logs[0].1 + 1 + rng.next_int_bounded(3)).min(logs[logs.len() - 1].1)
    };

    let mut list: Vec<(i32, i32, i32)> = Vec::new();
    for log in logs.iter().filter(|p| p.1 == i) {
        for d in &SPAWN_DIRECTIONS {
            list.push((log.0 + d.0, log.1 + d.1, log.2 + d.2));
        }
    }
    if list.is_empty() {
        return;
    }

    // `Util.shuffle` — Fisher–Yates from the tail.
    let mut j = list.len();
    while j > 1 {
        let k = rng.next_int_bounded(j as i32) as usize;
        list.swap(j - 1, k);
        j -= 1;
    }

    let found = list.iter().find(|p| {
        region.get_block(p.0, p.1, p.2).0 == blocks::AIR.0
            && region.get_block(p.0 + SOUTH.0, p.1 + SOUTH.1, p.2 + SOUTH.2).0 == blocks::AIR.0
    });
    if found.is_some() {
        // Beehive block-entity occupants: `2 + nextInt(2)` bees, each drawing
        // `nextInt(599)`. The bee_nest block is not modelled, but the draws are.
        let count = 2 + rng.next_int_bounded(2);
        for _ in 0..count {
            rng.next_int_bounded(599);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::ColumnBuffer;
    use crate::{MIN_Y, WORLD_HEIGHT};

    fn oak_config() -> TreeConfig {
        TreeConfig {
            trunk_provider: StateProvider::Simple(blocks::OAK_LOG),
            trunk_placer: TrunkPlacer::Straight { base_height: 4, height_rand_a: 2, height_rand_b: 0 },
            foliage_provider: StateProvider::Simple(blocks::OAK_LEAVES),
            foliage_placer: FoliagePlacer::Blob {
                radius: IntProvider::Constant(2),
                offset: IntProvider::Constant(0),
                height: 3,
            },
            dirt_provider: StateProvider::Simple(blocks::DIRT),
            minimum_size: TwoLayers { limit: 1, lower_size: 0, upper_size: 1, min_clipped_height: None },
            decorators: vec![TreeDecorator::Beehive { probability: 0.05 }],
            ignore_vines: true,
            force_dirt: false,
        }
    }

    /// A flat grass region with the surface at `surface_y`.
    fn flat_region(surface_y: i32) -> DecorationRegion {
        let mut cols = Vec::new();
        for _ in 0..9 {
            let mut c = ColumnBuffer::new(MIN_Y, WORLD_HEIGHT);
            for lx in 0..16usize {
                for lz in 0..16usize {
                    c.set(lx, lz, surface_y, blocks::GRASS_BLOCK);
                }
            }
            cols.push(c);
        }
        DecorationRegion::new(0, 0, cols)
    }

    #[test]
    fn oak_places_trunk_and_leaves() {
        let mut region = flat_region(64);
        let mut writes = Vec::new();
        let mut rng = WorldgenRandom::new(12345);
        let ok = place_tree(&oak_config(), &mut region, &mut writes, &mut rng, (8, 65, 8));
        assert!(ok, "oak should place on flat grass");
        // Dirt below the trunk, logs upward from y=65.
        assert_eq!(region.get_block(8, 64, 8), blocks::DIRT);
        assert_eq!(region.get_block(8, 65, 8), blocks::OAK_LOG);
        assert!(writes.iter().any(|w| w.block == blocks::OAK_LEAVES));
        assert!(writes.iter().any(|w| w.block == blocks::OAK_LOG && w.y > 65));
    }

    #[test]
    fn oak_deterministic_for_same_seed() {
        let run = || {
            let mut region = flat_region(64);
            let mut writes = Vec::new();
            let mut rng = WorldgenRandom::new(999);
            place_tree(&oak_config(), &mut region, &mut writes, &mut rng, (8, 65, 8));
            writes
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn oak_rejected_when_no_space() {
        let mut region = flat_region(64);
        for dx in -3..=3 {
            for dz in -3..=3 {
                region.set_block(8 + dx, 68, 8 + dz, blocks::STONE);
            }
        }
        let mut writes = Vec::new();
        let mut rng = WorldgenRandom::new(12345);
        let ok = place_tree(&oak_config(), &mut region, &mut writes, &mut rng, (8, 65, 8));
        assert!(!ok, "oak should be rejected under a low ceiling");
        assert!(writes.is_empty());
    }

    #[test]
    fn tree_height_draws_two_ints() {
        let mut rng = WorldgenRandom::new(7);
        let placer = TrunkPlacer::Straight { base_height: 4, height_rand_a: 2, height_rand_b: 0 };
        let h = placer.get_tree_height(&mut rng);
        assert!((4..=6).contains(&h));
    }

    fn spruce_config() -> TreeConfig {
        TreeConfig {
            trunk_provider: StateProvider::Simple(blocks::SPRUCE_LOG),
            trunk_placer: TrunkPlacer::Straight { base_height: 5, height_rand_a: 2, height_rand_b: 1 },
            foliage_provider: StateProvider::Simple(blocks::SPRUCE_LEAVES),
            foliage_placer: FoliagePlacer::Spruce {
                radius: IntProvider::Uniform { min: 2, max: 3 },
                offset: IntProvider::Uniform { min: 0, max: 2 },
                trunk_height: IntProvider::Uniform { min: 1, max: 2 },
            },
            dirt_provider: StateProvider::Simple(blocks::DIRT),
            minimum_size: TwoLayers { limit: 2, lower_size: 0, upper_size: 2, min_clipped_height: None },
            decorators: vec![],
            ignore_vines: true,
            force_dirt: false,
        }
    }

    fn pine_config() -> TreeConfig {
        TreeConfig {
            trunk_provider: StateProvider::Simple(blocks::SPRUCE_LOG),
            trunk_placer: TrunkPlacer::Straight { base_height: 6, height_rand_a: 4, height_rand_b: 0 },
            foliage_provider: StateProvider::Simple(blocks::SPRUCE_LEAVES),
            foliage_placer: FoliagePlacer::Pine {
                radius: IntProvider::Constant(1),
                offset: IntProvider::Constant(1),
                height: IntProvider::Uniform { min: 3, max: 4 },
            },
            dirt_provider: StateProvider::Simple(blocks::DIRT),
            minimum_size: TwoLayers { limit: 2, lower_size: 0, upper_size: 2, min_clipped_height: None },
            decorators: vec![],
            ignore_vines: true,
            force_dirt: false,
        }
    }

    #[test]
    fn spruce_places_trunk_and_leaves() {
        let mut region = flat_region(64);
        let mut writes = Vec::new();
        let mut rng = WorldgenRandom::new(12345);
        let ok = place_tree(&spruce_config(), &mut region, &mut writes, &mut rng, (8, 65, 8));
        assert!(ok, "spruce should place on flat grass");
        assert_eq!(region.get_block(8, 64, 8), blocks::DIRT);
        assert_eq!(region.get_block(8, 65, 8), blocks::SPRUCE_LOG);
        assert!(writes.iter().any(|w| w.block == blocks::SPRUCE_LEAVES));
        assert!(writes.iter().any(|w| w.block == blocks::SPRUCE_LOG && w.y > 65));
    }

    #[test]
    fn pine_places_trunk_and_leaves() {
        let mut region = flat_region(64);
        let mut writes = Vec::new();
        let mut rng = WorldgenRandom::new(12345);
        let ok = place_tree(&pine_config(), &mut region, &mut writes, &mut rng, (8, 65, 8));
        assert!(ok, "pine should place on flat grass");
        assert_eq!(region.get_block(8, 64, 8), blocks::DIRT);
        assert_eq!(region.get_block(8, 65, 8), blocks::SPRUCE_LOG);
        assert!(writes.iter().any(|w| w.block == blocks::SPRUCE_LEAVES));
        assert!(writes.iter().any(|w| w.block == blocks::SPRUCE_LOG && w.y > 65));
    }
}

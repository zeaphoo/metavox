//! State-aware model table — maps (BlockId, state_data) to baked models.
//!
//! Replaces the flat `Vec<Option<BakedBlockModel>>` indexed only by BlockId.
//! Supports variant blocks (stairs, doors) and multipart blocks (fences, walls).

use std::collections::HashMap;

use glam::{Mat4, Vec3, Vec4};

use metavox_asset::blockstate::{BlockStateJson, BlockStateResolver};
use metavox_asset::model::{BakedBlockModel, BakedElement, BakedFace, FaceDirection, ModelResolver};
use metavox_asset::AssetSystem;
use metavox_core::block::BlockId;
use metavox_core::registry::BlockRegistry;

/// Pre-baked model table indexed by (BlockId, state_data).
/// Each entry is a list of models to render (multipart blocks have multiple).
pub struct StateModelTable {
    /// blocks[block_id] → Vec indexed by state_data → models to render.
    blocks: Vec<Vec<Vec<BakedBlockModel>>>,
}

impl StateModelTable {
    /// Look up models for a block state. Returns empty slice if no model.
    pub fn get(&self, block_id: BlockId, state_data: u16) -> &[BakedBlockModel] {
        self.blocks
            .get(block_id.0 as usize)
            .and_then(|states| states.get(state_data as usize))
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// Build the full state model table from the registry and assets.
    pub fn build(registry: &BlockRegistry, assets: &AssetSystem) -> Self {
        let mut resolver = ModelResolver::new(assets);
        let mut blocks: Vec<Vec<Vec<BakedBlockModel>>> = Vec::with_capacity(registry.block_count());

        for id in 0..registry.block_count() as u16 {
            let block_id = BlockId(id);
            let name = registry.name(block_id);
            let def = registry.state_definition(block_id);

            if name == "air" {
                blocks.push(vec![vec![]]);
                continue;
            }

            // Beds have no usable block model (MC's block/bed.json is
            // particle-only); MC renders them with BedRenderer, which we
            // replicate as a synthetic model below.
            if let Some(color) = name.strip_suffix("_bed") {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(16);
                for sd in 0..16u16 {
                    let facing = sd & 3;
                    let head = (sd >> 2) & 1 == 0;
                    states.push(vec![synthetic_bed_model(color, facing, head)]);
                }
                blocks.push(states);
                continue;
            }

            // Try to load the blockstate JSON up front — the bell's synthetic
            // body piggybacks on the baked attachment models below.
            let bs_path = format!("blockstates/{}.json", name);
            let bs_json: Option<BlockStateJson> = assets.read_json(&bs_path).ok();

            // The chest's blockstate JSON is particle-only (MC renders it
            // with ChestRenderer); bake a synthetic base + static lid.
            if name == "chest" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(8);
                for sd in 0..8u16 {
                    let facing = sd & 3;
                    let mut m = synthetic_chest_model();
                    if facing != 0 {
                        m = m.rotated(0, facing as i32 * 90);
                    }
                    states.push(vec![m]);
                }
                blocks.push(states);
                continue;
            }

            // Oak trapdoor (MC `TrapDoorBlock`): the vanilla blockstate JSON
            // models (`oak_trapdoor_bottom/top/open`) reference the
            // `oak_trapdoor` sprite, which the client atlas lacks (atlas
            // textures are discovered from the flat model table, ids 0-174).
            // Bake the MC geometry synthetically instead — a 16×3×16 slab
            // (3/16 thick) hinged on the edge opposite FACING that stands
            // vertically when OPEN — using `oak_planks` (already atlas'd via
            // the lectern) as a stand-in, like the chest/bell synthetics.
            if name == "oak_trapdoor" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(64);
                for sd in 0..64u16 {
                    // Bit layout: FACING 2 bits, OPEN bit 2, HALF bit 3
                    // (raw 1 = bottom), POWERED bit 4, WATERLOGGED bit 5.
                    let facing = (sd & 0b11) as usize;
                    let open = sd & 4 == 0; // raw 0 = true
                    let top = sd & 8 == 0; // raw 1 = bottom
                    states.push(vec![synthetic_trapdoor_model(facing, open, top)]);
                }
                blocks.push(states);
                continue;
            }

            // Doors (MC `DoorBlock`): the vanilla blockstate models
            // (`oak_door_bottom/top_*`) reference the `oak_door` sprite,
            // which the client atlas lacks — bake the MC geometry
            // synthetically like the trapdoor: a 16×16×3 panel hinged on the
            // edge opposite FACING, swung 90° against the hinge-side wall
            // when OPEN, with the HINGE bit choosing the side. `oak_planks`
            // (atlas'd via the lectern) / `iron_block` stand in for the
            // missing door sprites. Both halves use the same geometry
            // (MC `template_door_top_*` = `template_door_bottom_*`).
            if name == "oak_door" || name == "iron_door" {
                let door_tex = if name == "oak_door" {
                    "minecraft:block/oak_planks"
                } else {
                    "minecraft:block/iron_block"
                };
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(64);
                for sd in 0..64u16 {
                    // Bit layout: FACING 2 bits, HALF bit 2, HINGE bit 3
                    // (raw 0 = left), OPEN bit 4, POWERED bit 5.
                    let facing = (sd & 0b11) as usize;
                    let open = sd & 16 == 0; // raw 0 = true
                    let hinge_right = sd & 8 != 0;
                    states.push(vec![synthetic_door_model(facing, open, hinge_right, door_tex)]);
                }
                blocks.push(states);
                continue;
            }

            // The campfire blockstate maps to real models (logs + fire), so
            // the block bakes normally below. The enchanting table's book is
            // a block-entity render in MC (`EnchantTableRenderer`); append a
            // synthetic open-book quad pair to the table model.
            if name == "enchanting_table" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(1);
                let base = resolver
                    .resolve("models/block/enchanting_table.json")
                    .ok()
                    .cloned()
                    .unwrap_or_else(|| synthetic_enchant_table_model());
                let mut table = base;
                table.elements.push(open_book_element());
                states.push(vec![table]);
                blocks.push(states);
                continue;
            }

            // Bell: the bell_floor/ceiling/wall models only contain the
            // attachment (bar + posts); MC draws the bell body with
            // `BellRenderer`. Append a synthetic bell body and — when the
            // POWERED bit is set (ringing — the server sets it for 2 ticks,
            // see `SimState.bell_rings`) — bake it swung ~22° about the Y
            // axis. The static mesher cannot per-frame lerp MC's 2-tick
            // swing, so the powered state gets the fixed mid-swing pose.
            if name == "bell" {
                let base_states = match &bs_json {
                    Some(json) => Self::bake_all_states(json, def, &mut resolver),
                    None => (0..def.state_count).map(|_| Vec::new()).collect(),
                };
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(base_states.len());
                for (sd, base) in base_states.into_iter().enumerate() {
                    let ringing = sd & 4 == 0; // POWERED inverted bool, bit 2
                    let mut models = base;
                    if let Some(m) = models.first_mut() {
                        // Mid-swing pose: ±22° yaw about the hinge bar.
                        m.elements.extend(bell_body_elements(ringing));
                    }
                    states.push(models);
                }
                blocks.push(states);
                continue;
            }

            // The decorated pot's block model is particle-only (MC renders
            // it with DecoratedPotRenderer); bake a synthetic pot shape,
            // rotated per FACING.
            if name == "decorated_pot" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(16);
                for sd in 0..16u16 {
                    let facing = sd & 3;
                    let mut m = synthetic_pot_model();
                    if facing != 0 {
                        m = m.rotated(0, facing as i32 * 90);
                    }
                    states.push(vec![m]);
                }
                blocks.push(states);
                continue;
            }

            // Spawner / trial spawner (MC `SpawnerRenderer` +
            // `TrialSpawnerRenderer`): a wireframe cage with a rotating mob
            // inside. The `spawner` sprite isn't in the client atlas, so the
            // cage bakes from atlas textures — see `synthetic_spawner_cage_model`.
            if name == "spawner" || name == "trial_spawner" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(def.state_count as usize);
                for sd in 0..def.state_count {
                    // Trial spawner: OMINOUS is the inverted bool at bit 3
                    // (raw 0 = ominous). Spawner has no states.
                    let ominous = name == "trial_spawner" && sd & 8 == 0;
                    states.push(vec![synthetic_spawner_cage_model(ominous)]);
                }
                blocks.push(states);
                continue;
            }

            // Vault (MC `VaultRenderer`): a stone box with a locked front
            // door panel on the FACING side. The `vault_*` sprites aren't in
            // the client atlas — see `synthetic_vault_model`.
            if name == "vault" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(def.state_count as usize);
                for sd in 0..def.state_count {
                    let facing = sd & 3;
                    states.push(vec![synthetic_vault_model(facing)]);
                }
                blocks.push(states);
                continue;
            }

            // Conduit (MC `ConduitRenderer`): a small eye-like core. The
            // `conduit` sprite isn't in the client atlas — see
            // `synthetic_conduit_model`.
            if name == "conduit" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(def.state_count as usize);
                for _ in 0..def.state_count {
                    states.push(vec![synthetic_conduit_model()]);
                }
                blocks.push(states);
                continue;
            }

            // Skulls (MC `SkullBlockRenderer`): one shared head model with a
            // per-type tint texture, rotated by ROTATION (MC floor-skull yaw
            // = rotation * 22.5°).
            if let Some(skull) = skull_texture_for(name) {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(def.state_count as usize);
                for sd in 0..def.state_count {
                    states.push(vec![synthetic_skull_model(skull, sd)]);
                }
                blocks.push(states);
                continue;
            }

            // Standing sign (MC `StandingSignBlock` + `SignRenderer`): a post
            // + board; the board's front face carries the sign text in MC —
            // the engine's mesher has no text pass, so the text stays
            // data-only (`SimState.sign_texts`, read back on edit).
            if name == "oak_sign" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(def.state_count as usize);
                for sd in 0..def.state_count {
                    let rotation = sd & 15;
                    states.push(vec![synthetic_standing_sign_model(rotation)]);
                }
                blocks.push(states);
                continue;
            }

            // Hanging sign (MC `CeilingHangingSignBlock` +
            // `HangingSignRenderer`): two chains + a hanging board.
            if name == "oak_hanging_sign" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(def.state_count as usize);
                for sd in 0..def.state_count {
                    let rotation = sd & 15;
                    states.push(vec![synthetic_hanging_sign_model(rotation)]);
                }
                blocks.push(states);
                continue;
            }

            // Chiseled bookshelf (MC `ChiseledBookShelfRenderer`): a shelf
            // box with 6 slots; the SLOT_*_OCCUPIED bits (2-7) show books
            // only in occupied slots.
            if name == "chiseled_bookshelf" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(def.state_count as usize);
                for sd in 0..def.state_count {
                    let facing = sd & 3;
                    let mut occupied = [false; 6];
                    for i in 0..6 {
                        occupied[i] = sd & (1 << (2 + i)) == 0; // inverted bool
                    }
                    states.push(vec![synthetic_bookshelf_model(facing, occupied)]);
                }
                blocks.push(states);
                continue;
            }

            // Pistons (MC `PistonBaseBlock` + `PistonHeadBlock`): the vanilla
            // blockstate models reference the `piston_*` sprites, which the
            // client atlas lacks (atlas textures are discovered from the
            // flat model table, ids 0-174) — bake synthetically with `stone`
            // (atlas'd via id 1) as the stand-in: a full base cube and a
            // head plate + shaft protruding in the FACING direction.
            if name == "piston" || name == "sticky_piston" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(16);
                for _ in 0..16u16 {
                    states.push(vec![synthetic_piston_base_model()]);
                }
                blocks.push(states);
                continue;
            }
            if name == "piston_head" {
                let mut states: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(32);
                for sd in 0..32u16 {
                    let facing = (sd & 0b111) as usize;
                    states.push(vec![synthetic_piston_head_model(facing)]);
                }
                blocks.push(states);
                continue;
            }

            match bs_json {
                Some(json) => {
                    let models = Self::bake_all_states(
                        &json, def, &mut resolver,
                    );
                    blocks.push(models);
                }
                None => {
                    // Fallback: try loading a single model by block name.
                    let model_path = format!("models/block/{}.json", name);
                    let model = resolver.resolve(&model_path).ok().cloned();
                    match model {
                        Some(m) => blocks.push(vec![vec![m]]),
                        None => blocks.push(vec![vec![]]),
                    }
                }
            }
        }

        Self { blocks }
    }

    /// Bake models for all valid state_data values of a block.
    fn bake_all_states(
        json: &BlockStateJson,
        def: &metavox_core::state::StateDefinition,
        resolver: &mut ModelResolver,
    ) -> Vec<Vec<BakedBlockModel>> {
        // Determine the max state_data value from bit widths.
        let total_bits: u32 = def.properties.iter().map(|p| p.bit_width()).sum();
        let max_state = if total_bits >= 16 { u16::MAX } else { (1u16 << total_bits) - 1 };

        let mut result: Vec<Vec<BakedBlockModel>> = Vec::with_capacity(max_state as usize + 1);

        for sd in 0..=max_state {
            // Decode state_data into property name→value strings.
            let props = Self::decode_properties(def, sd);
            let resolved = BlockStateResolver::resolve(json, &props);

            let mut models = Vec::new();
            for model_ref in &resolved.models {
                // Resolve the model path.
                let model_path = Self::normalize_model_path(&model_ref.model);
                if let Ok(base_model) = resolver.resolve(&model_path) {
                    let rotated = base_model.rotated(model_ref.x, model_ref.y);
                    models.push(rotated);
                }
            }
            result.push(models);
        }

        result
    }

    /// Decode state_data into a property map for BlockStateResolver.
    fn decode_properties(
        def: &metavox_core::state::StateDefinition,
        state_data: u16,
    ) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for (idx, prop) in def.properties.iter().enumerate() {
            let raw = def.get_raw(state_data, idx);
            let value_str = match prop {
                metavox_core::state::Property::Boolean { .. } => {
                    if raw == 0 { "true" } else { "false" }.to_string()
                }
                metavox_core::state::Property::Integer { min, .. } => {
                    (min + raw).to_string()
                }
                metavox_core::state::Property::Enum { values, .. } => {
                    values.get(raw as usize).unwrap_or(&"").to_string()
                }
            };
            map.insert(prop.name().to_string(), value_str);
        }
        map
    }

    /// Normalize a model path from blockstate JSON to the asset path format.
    fn normalize_model_path(model: &str) -> String {
        // MC blockstate JSONs use "minecraft:block/stone" or "block/stone"
        let path = model
            .strip_prefix("minecraft:")
            .unwrap_or(model);
        if path.starts_with("models/") {
            format!("{}.json", path)
        } else if path.starts_with("block/") || path.starts_with("item/") {
            format!("models/{}.json", path)
        } else {
            format!("models/block/{}.json", path)
        }
    }
}

// ── Synthetic bed models (MC BedRenderer) ─────────────────────────────

/// MC `Direction.toYRot()` for horizontal h_raw (0=NORTH, 1=SOUTH, 2=WEST,
/// 3=EAST): NORTH=180, SOUTH=0, WEST=90, EAST=-90.
const BED_TO_Y_ROT: [f32; 4] = [180.0, 0.0, 90.0, -90.0];

/// One cube of the MC `BedRenderer` head/foot layer: a pixel-space box with
/// the part rotation (`ModelPart.rotationZYX(z, y, x)`) and texture offset.
struct BedCube {
    /// x0, y0, z0, x1, y1, z1 in model pixels (16 px = 1 block).
    bounds: [f32; 6],
    /// Part rotation in degrees (x, y, z) applied about the part origin.
    rot: [f32; 3],
    /// MC `texOffs(u, v)` in texture pixels of the 64×64 bed texture.
    tex_offs: [f32; 2],
}

/// MC `BedRenderer.createHeadLayer` / `createFootLayer` cubes.
fn bed_cubes(head: bool) -> Vec<BedCube> {
    if head {
        vec![
            BedCube { bounds: [0.0, 0.0, 0.0, 16.0, 16.0, 6.0], rot: [0.0, 0.0, 0.0], tex_offs: [0.0, 0.0] },
            BedCube { bounds: [0.0, 6.0, 0.0, 3.0, 9.0, 3.0], rot: [90.0, 0.0, 90.0], tex_offs: [50.0, 6.0] },
            BedCube { bounds: [-16.0, 6.0, 0.0, -13.0, 9.0, 3.0], rot: [90.0, 0.0, 180.0], tex_offs: [50.0, 18.0] },
        ]
    } else {
        vec![
            BedCube { bounds: [0.0, 0.0, 0.0, 16.0, 16.0, 6.0], rot: [0.0, 0.0, 0.0], tex_offs: [0.0, 22.0] },
            BedCube { bounds: [0.0, 6.0, -16.0, 3.0, 9.0, -13.0], rot: [90.0, 0.0, 0.0], tex_offs: [50.0, 0.0] },
            BedCube { bounds: [-16.0, 6.0, -16.0, -13.0, 9.0, -13.0], rot: [90.0, 0.0, 270.0], tex_offs: [50.0, 12.0] },
        ]
    }
}

/// Build the synthetic block model for one bed half.
///
/// Replicates `BedRenderer.submitPiece` → `preparePose` exactly:
/// `translate(0, 9/16, head ? -1 : 0) · RotX(90) · translate(0.5) ·
/// RotZ(180 + toYRot) · translate(-0.5)`, with cube vertices divided by 16
/// and part rotations applied as `rotationZYX(z, y, x)` about the origin.
pub fn synthetic_bed_model(color: &str, facing: u16, head: bool) -> BakedBlockModel {
    let to_y_rot = BED_TO_Y_ROT[(facing & 3) as usize];
    let pose = Mat4::from_translation(Vec3::new(0.0, 0.5625, if head { -1.0 } else { 0.0 }))
        * Mat4::from_rotation_x(90.0_f32.to_radians())
        * Mat4::from_translation(Vec3::new(0.5, 0.5, 0.5))
        * Mat4::from_rotation_z((180.0 + to_y_rot).to_radians())
        * Mat4::from_translation(Vec3::new(-0.5, -0.5, -0.5))
        * Mat4::from_scale(Vec3::splat(1.0 / 16.0));

    let texture = format!("minecraft:entity/bed/{}", color);
    let mut elements = Vec::with_capacity(3);
    for cube in bed_cubes(head) {
        let [x0, y0, z0, x1, y1, z1] = cube.bounds;
        let part_rot = Mat4::from_rotation_z(cube.rot[2].to_radians())
            * Mat4::from_rotation_y(cube.rot[1].to_radians())
            * Mat4::from_rotation_x(cube.rot[0].to_radians());
        let m = pose * part_rot;

        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        for &(px, py, pz) in &[
            (x0, y0, z0), (x1, y0, z0), (x0, y1, z0), (x0, y0, z1),
            (x1, y1, z0), (x1, y0, z1), (x0, y1, z1), (x1, y1, z1),
        ] {
            let v = m * Vec4::new(px, py, pz, 1.0);
            min = min.min(v.truncate());
            max = max.max(v.truncate());
        }

        // MC `ModelPart.Cube` face UV boxes (texture pixels) for a
        // w×h×d box at texOffs (i, j): DOWN/UP/NORTH/SOUTH/WEST/EAST.
        // UP is emitted first so the first face doubles as the particle
        // icon (blanket top for beds), matching MC's visible top surface.
        let (i, j) = (cube.tex_offs[0], cube.tex_offs[1]);
        let (w, h, d) = (x1 - x0, y1 - y0, z1 - z0);
        let face_uvs: [(FaceDirection, [f32; 4]); 6] = [
            (FaceDirection::Up,    [i + d + w, j + d, i + d + w + w, j]),
            (FaceDirection::Down,  [i + d, j, i + d + w, j + d]),
            (FaceDirection::North, [i + d, j + d, i + d + w, j + d + h]),
            (FaceDirection::South, [i + d + w + d, j + d, i + d + w + d + w, j + d + h]),
            (FaceDirection::West,  [i, j + d, i + d, j + d + h]),
            (FaceDirection::East,  [i + d + w, j + d, i + d + w + d, j + d + h]),
        ];

        let mut faces = Vec::with_capacity(6);
        for (mc_dir, tex) in face_uvs {
            let n = mc_normal(mc_dir);
            let nw = m.transform_vector3(n);
            let dir = dominant_dir(nw);
            // Engine UV convention: side faces have v0 at the top; MC's
            // entity-cube faces have v0 at the bottom for sides, and the U
            // axis is mirrored on South/East. Swap to match the engine.
            let [u0, v0, u1, v1] = tex.map(|t| t / 4.0);
            let uv4 = match mc_dir {
                FaceDirection::Up | FaceDirection::Down => [u0, v0, u1, v1],
                FaceDirection::North | FaceDirection::West => [u0, v1, u1, v0],
                FaceDirection::South | FaceDirection::East => [u1, v1, u0, v0],
            };
            faces.push(BakedFace {
                direction: dir,
                texture: texture.clone(),
                uv: uv4,
                cull_dir: None,
                rotation: 0,
                tintindex: None,
            });
        }

        elements.push(BakedElement {
            from: [min.x * 16.0, min.y * 16.0, min.z * 16.0],
            to: [max.x * 16.0, max.y * 16.0, max.z * 16.0],
            faces,
            rotation: None,
        });
    }

    BakedBlockModel { elements, has_tint: false }
}

/// Append an axis-aligned box to `elements`, optionally rotating it about a
/// pivot first (`ModelPart`-style part rotation). The rotated corners are
/// re-bounded to an axis-aligned element and each face's direction is
/// re-derived from the transformed normal via the dominant axis — the same
/// trick `synthetic_bed_model` uses for `BedRenderer` part rotations.
fn push_rotated_box(
    elements: &mut Vec<BakedElement>,
    from: [f32; 3],
    to: [f32; 3],
    pivot: Vec3,
    rot: Mat4,
    texture: &str,
    uv: [f32; 4],
    cull: Option<FaceDirection>,
) {
    let m = Mat4::from_translation(pivot) * rot * Mat4::from_translation(-pivot);
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    for &(px, py, pz) in &[
        (from[0], from[1], from[2]), (to[0], from[1], from[2]),
        (from[0], to[1], from[2]), (from[0], from[1], to[2]),
        (to[0], to[1], from[2]), (to[0], from[1], to[2]),
        (from[0], to[1], to[2]), (to[0], to[1], to[2]),
    ] {
        let v = m * Vec4::new(px, py, pz, 1.0);
        min = min.min(v.truncate());
        max = max.max(v.truncate());
    }
    let mut faces = Vec::with_capacity(6);
    for dir in [
        FaceDirection::Down,
        FaceDirection::Up,
        FaceDirection::North,
        FaceDirection::South,
        FaceDirection::West,
        FaceDirection::East,
    ] {
        let nw = m.transform_vector3(mc_normal(dir));
        faces.push(BakedFace {
            direction: dominant_dir(nw),
            texture: texture.to_string(),
            uv,
            cull_dir: cull,
            rotation: 0,
            tintindex: None,
        });
    }
    elements.push(BakedElement {
        from: [min.x, min.y, min.z],
        to: [max.x, max.y, max.z],
        faces,
        rotation: None,
    });
}

/// Synthetic trapdoor (MC `TrapDoorBlock`, thickness 3/16): a 16×3×16 slab.
/// Closed bottom-half slabs sit at y 0..3, top-half at y 13..16 (MC
/// `template_trapdoor_bottom`/`top`). When OPEN the slab stands vertically
/// in the far 3/16 of the block, hinged on the edge opposite FACING —
/// identical to the vanilla `template_trapdoor_open` geometry (north-facing
/// open → z 13..16) rotated per FACING by the blockstate (y=0/90/180/270).
/// `top` mirrors the slab to hang from the ceiling for HALF=top. Textured
/// with `oak_planks` (atlas'd via the lectern) — the `oak_trapdoor` sprite
/// isn't in the client atlas.
pub fn synthetic_trapdoor_model(facing: usize, open: bool, top: bool) -> BakedBlockModel {
    let texture = "minecraft:block/oak_planks".to_string();
    let face = |dir: FaceDirection, cull: Option<FaceDirection>| BakedFace {
        direction: dir,
        texture: texture.clone(),
        uv: [0.0, 0.0, 16.0, 16.0],
        cull_dir: cull,
        rotation: 0,
        tintindex: None,
    };
    let mut elements = Vec::new();
    if open {
        // Vertical slab on the far edge: facing=north → z 13..16 (vanilla
        // open model), south → z 0..3, east → x 0..3, west → x 13..16.
        let (from, to): ([f32; 3], [f32; 3]) = match facing {
            0 => ([0.0, 0.0, 13.0], [16.0, 16.0, 16.0]),
            1 => ([0.0, 0.0, 0.0], [16.0, 16.0, 3.0]),
            2 => ([0.0, 0.0, 0.0], [3.0, 16.0, 16.0]),
            _ => ([13.0, 0.0, 0.0], [16.0, 16.0, 16.0]),
        };
        elements.push(BakedElement {
            from,
            to,
            faces: vec![
                face(FaceDirection::Up, Some(FaceDirection::Up)),
                face(FaceDirection::Down, None),
                face(FaceDirection::North, Some(FaceDirection::North)),
                face(FaceDirection::South, Some(FaceDirection::South)),
                face(FaceDirection::West, Some(FaceDirection::West)),
                face(FaceDirection::East, Some(FaceDirection::East)),
            ],
            rotation: None,
        });
    } else {
        let y0 = if top { 13.0 } else { 0.0 };
        elements.push(BakedElement {
            from: [0.0, y0, 0.0],
            to: [16.0, y0 + 3.0, 16.0],
            faces: vec![
                face(FaceDirection::Up, if top { Some(FaceDirection::Up) } else { None }),
                face(FaceDirection::Down, if top { None } else { Some(FaceDirection::Down) }),
                face(FaceDirection::North, Some(FaceDirection::North)),
                face(FaceDirection::South, Some(FaceDirection::South)),
                face(FaceDirection::West, Some(FaceDirection::West)),
                face(FaceDirection::East, Some(FaceDirection::East)),
            ],
            rotation: None,
        });
    }
    BakedBlockModel { elements, has_tint: false }
}

/// Synthetic door (MC `DoorBlock`, thickness 3/16): a 16×16×3 panel. Closed
/// panels sit in the near 3/16 of the block on the FACING side (north-facing
/// → z 0..3, matching the vanilla `template_door_*` base geometry). When
/// OPEN the panel swings 90° against the hinge-side wall: hinge=left →
/// west wall (x 0..3) for north/south facing, north wall (z 0..3) for
/// east/west facing; hinge=right mirrors. Both halves (HALF upper/lower)
/// share the geometry, like the vanilla door templates. Textured with
/// `oak_planks`/`iron_block` (atlas'd) — the `oak_door`/`iron_door` sprites
/// aren't in the client atlas.
pub fn synthetic_door_model(
    facing: usize,
    open: bool,
    hinge_right: bool,
    texture: &str,
) -> BakedBlockModel {
    let face = |dir: FaceDirection, cull: Option<FaceDirection>| BakedFace {
        direction: dir,
        texture: texture.to_string(),
        uv: [0.0, 0.0, 16.0, 16.0],
        cull_dir: cull,
        rotation: 0,
        tintindex: None,
    };
    let (from, to): ([f32; 3], [f32; 3]) = if !open {
        // Closed: 16×16×3 panel on the FACING side (north → z 0..3,
        // south → z 13..16, west → x 0..3, east → x 13..16).
        match facing {
            0 => ([0.0, 0.0, 0.0], [16.0, 16.0, 3.0]),
            1 => ([0.0, 0.0, 13.0], [16.0, 16.0, 16.0]),
            2 => ([0.0, 0.0, 0.0], [3.0, 16.0, 16.0]),
            _ => ([13.0, 0.0, 0.0], [16.0, 16.0, 16.0]),
        }
    } else {
        // Open: 3×16×16 panel lying against the hinge-side wall. Looking at
        // the door's front, hinge=left is west (north facing) / east (south
        // facing) / south (west facing) / north (east facing).
        match (facing, hinge_right) {
            (0, false) => ([0.0, 0.0, 0.0], [3.0, 16.0, 16.0]),   // north, left → west wall
            (0, true) => ([13.0, 0.0, 0.0], [16.0, 16.0, 16.0]),  // north, right → east wall
            (1, false) => ([13.0, 0.0, 0.0], [16.0, 16.0, 16.0]), // south, left → east wall
            (1, true) => ([0.0, 0.0, 0.0], [3.0, 16.0, 16.0]),    // south, right → west wall
            (2, false) => ([0.0, 0.0, 13.0], [16.0, 16.0, 16.0]), // west, left → south wall
            (2, true) => ([0.0, 0.0, 0.0], [16.0, 16.0, 3.0]),    // west, right → north wall
            (3, false) => ([0.0, 0.0, 0.0], [16.0, 16.0, 3.0]),   // east, left → north wall
            _ => ([0.0, 0.0, 13.0], [16.0, 16.0, 16.0]),          // east, right → south wall
        }
    };
    let mut elements = Vec::new();
    elements.push(BakedElement {
        from,
        to,
        faces: vec![
            face(FaceDirection::Up, Some(FaceDirection::Up)),
            face(FaceDirection::Down, None),
            face(FaceDirection::North, Some(FaceDirection::North)),
            face(FaceDirection::South, Some(FaceDirection::South)),
            face(FaceDirection::West, Some(FaceDirection::West)),
            face(FaceDirection::East, Some(FaceDirection::East)),
        ],
        rotation: None,
    });
    BakedBlockModel { elements, has_tint: false }
}

/// Synthetic piston base (MC `PistonBaseBlock`): a full 16³ cube. Textured
/// with `stone` (atlas'd via id 1) — the `piston_side`/`piston_top` sprites
/// aren't in the client atlas.
pub fn synthetic_piston_base_model() -> BakedBlockModel {
    let texture = "minecraft:block/stone".to_string();
    let face = |dir: FaceDirection, cull: Option<FaceDirection>| BakedFace {
        direction: dir,
        texture: texture.clone(),
        uv: [0.0, 0.0, 16.0, 16.0],
        cull_dir: cull,
        rotation: 0,
        tintindex: None,
    };
    let elements = vec![BakedElement {
        from: [0.0, 0.0, 0.0],
        to: [16.0, 16.0, 16.0],
        faces: vec![
            face(FaceDirection::Up, Some(FaceDirection::Up)),
            face(FaceDirection::Down, Some(FaceDirection::Down)),
            face(FaceDirection::North, Some(FaceDirection::North)),
            face(FaceDirection::South, Some(FaceDirection::South)),
            face(FaceDirection::West, Some(FaceDirection::West)),
            face(FaceDirection::East, Some(FaceDirection::East)),
        ],
        rotation: None,
    }];
    BakedBlockModel { elements, has_tint: false }
}

/// Synthetic piston head (MC `PistonHeadBlock`): a 16×16×8 head — the 4 px
/// plate flush against the piston base plus the 4 px shaft (MC
/// `template_piston_head` plate + shaft) — protruding on the FACING side.
/// Textured with `stone` like the base.
pub fn synthetic_piston_head_model(facing: usize) -> BakedBlockModel {
    let texture = "minecraft:block/stone".to_string();
    let face = |dir: FaceDirection, cull: Option<FaceDirection>| BakedFace {
        direction: dir,
        texture: texture.clone(),
        uv: [0.0, 0.0, 16.0, 16.0],
        cull_dir: cull,
        rotation: 0,
        tintindex: None,
    };
    let (from, to): ([f32; 3], [f32; 3]) = match facing {
        0 => ([0.0, 8.0, 0.0], [16.0, 16.0, 16.0]), // down → plate at the top
        1 => ([0.0, 0.0, 0.0], [16.0, 8.0, 16.0]),  // up → plate at the bottom
        2 => ([0.0, 0.0, 0.0], [16.0, 16.0, 8.0]),  // north → plate at z 0
        3 => ([0.0, 0.0, 8.0], [16.0, 16.0, 16.0]), // south
        4 => ([0.0, 0.0, 0.0], [8.0, 16.0, 16.0]),  // west
        _ => ([8.0, 0.0, 0.0], [16.0, 16.0, 16.0]), // east
    };
    let elements = vec![BakedElement {
        from,
        to,
        faces: vec![
            face(FaceDirection::Up, Some(FaceDirection::Up)),
            face(FaceDirection::Down, None),
            face(FaceDirection::North, Some(FaceDirection::North)),
            face(FaceDirection::South, Some(FaceDirection::South)),
            face(FaceDirection::West, Some(FaceDirection::West)),
            face(FaceDirection::East, Some(FaceDirection::East)),
        ],
        rotation: None,
    }];
    BakedBlockModel { elements, has_tint: false }
}

/// Synthetic chest (MC `ChestRenderer` + `ChestModel.createSingleBodyLayer`):
/// a 14×10×14 body at (1,0,1), a 14×5×14 lid hinged on the back-top edge
/// (x-axis through (8,9,1)) rotated open ~30°, and the 2×4×1 lock latch that
/// rides on the lid. The real chest texture (`entity/chest/normal.png`) is
/// not in the client atlas, so the body uses `dark_oak_planks` (already
/// atlas'd by the bell attachment model) as a stand-in. The engine has no
/// chest block entity, so the lid pose is fixed at a static mid-open angle
/// (`ChestModel.setupAnim` xRot = -(open·π/2); the 0..1 open amount is
/// driven by the block entity's viewer animation in MC) rather than
/// animating with an open state.
pub fn synthetic_chest_model() -> BakedBlockModel {
    let texture = "minecraft:block/dark_oak_planks".to_string();
    let face = |dir: FaceDirection, cull: Option<FaceDirection>| BakedFace {
        direction: dir,
        texture: texture.clone(),
        uv: [0.0, 0.0, 16.0, 16.0],
        cull_dir: cull,
        rotation: 0,
        tintindex: None,
    };
    let mut elements = vec![BakedElement {
        from: [1.0, 0.0, 1.0],
        to: [15.0, 10.0, 15.0],
        faces: vec![
            face(FaceDirection::Up, None),
            face(FaceDirection::Down, Some(FaceDirection::Down)),
            face(FaceDirection::North, Some(FaceDirection::North)),
            face(FaceDirection::South, Some(FaceDirection::South)),
            face(FaceDirection::West, Some(FaceDirection::West)),
            face(FaceDirection::East, Some(FaceDirection::East)),
        ],
        rotation: None,
    }];
    // Lid: MC `lid` cube 14×5×14 at PartPose.offset(0, 9, 1) — world
    // (1,9,1)..(15,14,15) — with `setupAnim` lid.xRot = -(open·π/2); the
    // static pose uses the ~30° mid-open angle (0.52 rad).
    let lid_rot = Mat4::from_rotation_x(-0.52);
    let hinge = Vec3::new(8.0, 9.0, 1.0);
    push_rotated_box(
        &mut elements,
        [1.0, 9.0, 1.0],
        [15.0, 14.0, 15.0],
        hinge,
        lid_rot,
        &texture,
        [0.0, 0.0, 16.0, 16.0],
        None,
    );
    // Lock latch: MC `lock` cube 2×4×1 at (7,7,15)..(9,11,16), rotated with
    // the lid (`lock.xRot = lid.xRot`).
    push_rotated_box(
        &mut elements,
        [7.0, 7.0, 15.0],
        [9.0, 11.0, 16.0],
        hinge,
        lid_rot,
        &texture,
        [0.0, 0.0, 16.0, 16.0],
        None,
    );
    BakedBlockModel { elements, has_tint: false }
}

/// Fallback enchanting-table body (used only if the asset model fails to
/// resolve): a 16×12 slab with the planks stand-in texture.
pub fn synthetic_enchant_table_model() -> BakedBlockModel {
    let texture = "minecraft:block/dark_oak_planks".to_string();
    let face = |dir: FaceDirection, cull: Option<FaceDirection>| BakedFace {
        direction: dir,
        texture: texture.clone(),
        uv: [0.0, 0.0, 16.0, 16.0],
        cull_dir: cull,
        rotation: 0,
        tintindex: None,
    };
    BakedBlockModel {
        elements: vec![BakedElement {
            from: [0.0, 0.0, 0.0],
            to: [16.0, 12.0, 16.0],
            faces: vec![
                face(FaceDirection::Up, None),
                face(FaceDirection::Down, Some(FaceDirection::Down)),
                face(FaceDirection::North, Some(FaceDirection::North)),
                face(FaceDirection::South, Some(FaceDirection::South)),
                face(FaceDirection::West, Some(FaceDirection::West)),
                face(FaceDirection::East, Some(FaceDirection::East)),
            ],
            rotation: None,
        }],
        has_tint: false,
    }
}

/// The floating open book of MC `EnchantTableRenderer`: two thin page wings
/// raised like a tent over the table top (y=12). The pages are keyed to
/// `entity/enchanting_table_book` — the atlas currently lacks the sprite, so
/// the quads are emitted with the correct key and become visible once the
/// client texture list includes it.
pub fn open_book_element() -> BakedElement {
    let texture = "minecraft:entity/enchanting_table_book".to_string();
    let mut faces = Vec::new();
    // Left wing extends -z from the spine, right wing +z; both pivot on the
    // spine line (x 7.5..8.5, y=13, z=8) and rise ~28°.
    for (from, rot) in [
        ([7.5, 12.5, 4.0], 0.5),   // left wing
        ([7.5, 12.5, 8.0], -0.5),  // right wing
    ] {
        let pivot = Vec3::new(8.0, 13.0, 8.0);
        let m = Mat4::from_translation(pivot)
            * Mat4::from_rotation_x(rot)
            * Mat4::from_translation(-pivot);
        for dir in [
            FaceDirection::Up,
            FaceDirection::Down,
            FaceDirection::North,
            FaceDirection::South,
            FaceDirection::West,
            FaceDirection::East,
        ] {
            let nw = m.transform_vector3(mc_normal(dir));
            faces.push(BakedFace {
                direction: dominant_dir(nw),
                texture: texture.clone(),
                uv: [0.0, 0.0, 16.0, 16.0],
                cull_dir: None,
                rotation: 0,
                tintindex: None,
            });
        }
    }
    BakedElement {
        from: [7.5, 12.5, 4.0],
        to: [8.5, 13.5, 12.0],
        faces,
        rotation: None,
    }
}

/// The bell body MC `BellRenderer` draws hanging from the attachment bar:
/// a crown nub, the dome, a tapered lower section, a rim and the clapper.
/// Textured with `iron_block` (already in the atlas) — the vanilla
/// `entity/bell/bell_body.png` sprite isn't loaded into the client atlas.
pub fn bell_body_elements(ringing: bool) -> Vec<BakedElement> {
    let texture = "minecraft:block/iron_block".to_string();
    let pivot = Vec3::new(8.0, 13.0, 8.0);
    let swing = if ringing {
        // Mid-swing pose of the 2-tick ring impulse (~22° yaw).
        Mat4::from_rotation_y(0.39)
    } else {
        Mat4::IDENTITY
    };
    let mut elements = Vec::new();
    for (from, to) in [
        ([7.0, 11.0, 7.0], [9.0, 13.0, 9.0]),   // crown
        ([2.0, 7.0, 6.0], [14.0, 11.0, 10.0]),  // dome
        ([4.0, 4.0, 6.5], [12.0, 7.0, 9.5]),    // taper
        ([3.0, 2.0, 6.0], [13.0, 4.0, 10.0]),   // rim
        ([7.0, 0.0, 7.0], [9.0, 2.0, 9.0]),     // clapper
    ] {
        push_rotated_box(
            &mut elements,
            from,
            to,
            pivot,
            swing,
            &texture,
            [0.0, 0.0, 16.0, 16.0],
            None,
        );
    }
    elements
}

/// Spawner / trial spawner cage (MC `SpawnerRenderer` +
/// `TrialSpawnerRenderer` + the `models/block/spawner.json` cage look): a
/// wireframe of 4 vertical corner bars + 4 horizontal edge bars around a
/// 16×16×16 box, with a small cube standing in for the rotating display mob.
/// The rotating-mob animation is per-frame (`TrialSpawnerRenderer.submit`
/// spins + tilts the display entity); the static mesher bakes one fixed
/// pose, so the inner cube is static. The vanilla `spawner` sprite isn't in
/// the client atlas, so the cage uses `stone` (spawner) and
/// `dark_oak_planks` when `ominous` (trial spawner's ominous tint).
pub fn synthetic_spawner_cage_model(ominous: bool) -> BakedBlockModel {
    let bar_tex = if ominous {
        "minecraft:block/dark_oak_planks"
    } else {
        "minecraft:block/stone"
    };
    let mob_tex = "minecraft:block/iron_block";
    let uv = [0.0, 0.0, 16.0, 16.0];
    let mut elements = Vec::new();
    // 4 vertical corner bars (2×16×2).
    for (x0, z0) in [(0.0, 0.0), (14.0, 0.0), (0.0, 14.0), (14.0, 14.0)] {
        push_rotated_box(
            &mut elements,
            [x0, 0.0, z0],
            [x0 + 2.0, 16.0, z0 + 2.0],
            Vec3::new(8.0, 8.0, 8.0),
            Mat4::IDENTITY,
            bar_tex,
            uv,
            None,
        );
    }
    // 4 horizontal edge bars (16×2×2): a bottom ring at y 2..4 and a top
    // ring at y 12..14, along the north/south edges.
    for y in [2.0, 12.0] {
        for z in [0.0, 14.0] {
            push_rotated_box(
                &mut elements,
                [0.0, y, z],
                [16.0, y + 2.0, z + 2.0],
                Vec3::new(8.0, 8.0, 8.0),
                Mat4::IDENTITY,
                bar_tex,
                uv,
                None,
            );
        }
    }
    // Static placeholder for the spinning mob (MC `submitEntityInSpawner`
    // at (0.5, 0.4, 0.5) with spin yaw + -30° pitch; scale 0.53125).
    push_rotated_box(
        &mut elements,
        [5.0, 5.0, 5.0],
        [11.0, 11.0, 11.0],
        Vec3::new(8.0, 8.0, 8.0),
        Mat4::IDENTITY,
        mob_tex,
        uv,
        None,
    );
    BakedBlockModel { elements, has_tint: false }
}

/// Vault (MC `VaultRenderer`): a 16×16×16 stone box with a darker locked
/// door panel on the FACING side (MC `VaultBlock` has no door animation —
/// the panel is the front face, `vault_front_*` in vanilla). The `vault_*`
/// sprites aren't in the client atlas; `stone` + `dark_oak_planks` stand in.
pub fn synthetic_vault_model(facing: u16) -> BakedBlockModel {
    let body_tex = "minecraft:block/stone";
    let door_tex = "minecraft:block/dark_oak_planks";
    let uv = [0.0, 0.0, 16.0, 16.0];
    let mut elements = Vec::new();
    // Body.
    push_rotated_box(
        &mut elements,
        [0.0, 0.0, 0.0],
        [16.0, 16.0, 16.0],
        Vec3::new(8.0, 8.0, 8.0),
        Mat4::IDENTITY,
        body_tex,
        uv,
        None,
    );
    // Door panel, baked for FACING=north (z 15..16) then yaw-rotated by the
    // blockstate so the panel always faces the player.
    push_rotated_box(
        &mut elements,
        [1.0, 2.0, 15.0],
        [15.0, 14.0, 16.0],
        Vec3::new(8.0, 8.0, 8.0),
        Mat4::IDENTITY,
        door_tex,
        uv,
        None,
    );
    let m = BakedBlockModel { elements, has_tint: false };
    if facing == 0 {
        m
    } else {
        m.rotated(0, facing as i32 * 90)
    }
}

/// Conduit core (MC `ConduitRenderer` shell 6×6×6 + eye 8×8×8): a two-tone
/// 6×6×6 core with a lighter 4×4×4 center. The `conduit` sprite isn't in
/// the client atlas; `stone` + `iron_block` stand in for the dark shell /
/// glowing eye.
pub fn synthetic_conduit_model() -> BakedBlockModel {
    let uv = [0.0, 0.0, 16.0, 16.0];
    let mut elements = Vec::new();
    push_rotated_box(
        &mut elements,
        [5.0, 5.0, 5.0],
        [11.0, 11.0, 11.0],
        Vec3::new(8.0, 8.0, 8.0),
        Mat4::IDENTITY,
        "minecraft:block/stone",
        uv,
        None,
    );
    push_rotated_box(
        &mut elements,
        [6.0, 6.0, 6.0],
        [10.0, 10.0, 10.0],
        Vec3::new(8.0, 8.0, 8.0),
        Mat4::IDENTITY,
        "minecraft:block/iron_block",
        uv,
        None,
    );
    BakedBlockModel { elements, has_tint: false }
}

/// Per-type skull tint textures (MC `SkullBlockRenderer` uses the entity
/// textures `entity/skeleton/skeleton.png` etc., which aren't in the block
/// atlas). Shared head geometry with the closest atlas color as a tint
/// stand-in: skeleton → `white_terracotta` (bone), wither skeleton →
/// `dark_oak_planks` (charred), zombie → `brown_terracotta` (rotting skin),
/// creeper → `yellow_terracotta` (no green sprite is atlas'd), player →
/// plain `terracotta` (skin tone).
fn skull_texture_for(name: &str) -> Option<&'static str> {
    match name {
        "skeleton_skull" => Some("minecraft:block/white_terracotta"),
        "wither_skeleton_skull" => Some("minecraft:block/dark_oak_planks"),
        "zombie_head" => Some("minecraft:block/brown_terracotta"),
        "player_head" => Some("minecraft:block/terracotta"),
        "creeper_head" => Some("minecraft:block/yellow_terracotta"),
        _ => None,
    }
}

/// Shared skull model (MC `SkullBlockRenderer.createSkullLayer` head
/// 8×8×8 + jaw 6×2×6), rotated by ROTATION — MC floor-skull yaw =
/// `rotation * 22.5°`. `texture` is the per-type tint stand-in.
pub fn synthetic_skull_model(texture: &str, rotation: u16) -> BakedBlockModel {
    // MC `SkullBlockRenderer` yaw = rotation * 22.5°; the mesher's `.rotated`
    // only does 90° steps, so the per-element yaw matrix is applied here.
    let yaw = rotation as f32 * 22.5;
    let pivot = Vec3::new(8.0, 8.0, 8.0);
    let rot = Mat4::from_rotation_y(yaw.to_radians());
    let uv = [0.0, 0.0, 16.0, 16.0];
    let mut elements = Vec::new();
    push_rotated_box(
        &mut elements,
        [4.0, 0.0, 4.0],
        [12.0, 8.0, 12.0],
        pivot,
        rot,
        texture,
        uv,
        None,
    );
    // Lower jaw / chin, slightly smaller than the head.
    push_rotated_box(
        &mut elements,
        [5.0, 0.0, 5.0],
        [11.0, 2.0, 11.0],
        pivot,
        rot,
        texture,
        uv,
        None,
    );
    BakedBlockModel { elements, has_tint: false }
}

/// Standing oak sign (MC `SignRenderer.createSignLayer`: 24×12×2 board +
/// 2×14×2 stick, snapped to clean 16ths): a 14×10×2 board over a 2×9×2
/// post, yaw-rotated by ROTATION (`rotation * 22.5°`). The board's front
/// face carries the sign text in MC — the engine has no text pass, so the
/// text is data-only (`SimState.sign_texts`, edited via SignEditScreen).
/// Textured with `oak_planks` (atlas'd via the lectern); the `oak_sign`
/// sprite is not in the atlas.
pub fn synthetic_standing_sign_model(rotation: u16) -> BakedBlockModel {
    let texture = "minecraft:block/oak_planks";
    let yaw = rotation as f32 * 22.5;
    let pivot = Vec3::new(8.0, 8.0, 8.0);
    let rot = Mat4::from_rotation_y(yaw.to_radians());
    let uv = [0.0, 0.0, 16.0, 16.0];
    let mut elements = Vec::new();
    // Post (MC `stick`).
    push_rotated_box(
        &mut elements,
        [7.0, 0.0, 7.0],
        [9.0, 9.0, 9.0],
        pivot,
        rot,
        texture,
        uv,
        None,
    );
    // Board (MC `sign` 24×12×2 at 2/3 scale ≈ 16×8×1.33 → 14×10×2).
    push_rotated_box(
        &mut elements,
        [1.0, 1.0, 7.0],
        [15.0, 11.0, 9.0],
        pivot,
        rot,
        texture,
        uv,
        None,
    );
    BakedBlockModel { elements, has_tint: false }
}

/// Hanging oak sign (MC `HangingSignRenderer.createHangingSignLayer`): a
/// 16×2×4 top plank, the 14×10×2 board below it, and two thin chains
/// (MC `chainL/R` at x = ∓5, 3×6 thick, y 8..14). Textured with `oak_planks`
/// (atlas'd) — the hanging-sign sprites aren't in the client atlas.
pub fn synthetic_hanging_sign_model(rotation: u16) -> BakedBlockModel {
    let texture = "minecraft:block/oak_planks";
    let yaw = rotation as f32 * 22.5;
    let pivot = Vec3::new(8.0, 8.0, 8.0);
    let rot = Mat4::from_rotation_y(yaw.to_radians());
    let uv = [0.0, 0.0, 16.0, 16.0];
    let mut elements = Vec::new();
    // Top plank (hangs from the ceiling block).
    push_rotated_box(
        &mut elements,
        [0.0, 14.0, 6.0],
        [16.0, 16.0, 10.0],
        pivot,
        rot,
        texture,
        uv,
        None,
    );
    // Board.
    push_rotated_box(
        &mut elements,
        [1.0, 3.0, 7.0],
        [15.0, 13.0, 9.0],
        pivot,
        rot,
        texture,
        uv,
        None,
    );
    // Two chains at x 5..6 and 10..11 (MC chainL/R at ∓5, 3 wide).
    for x in [5.0, 10.0] {
        push_rotated_box(
            &mut elements,
            [x, 8.0, 7.5],
            [x + 1.0, 16.0, 8.5],
            pivot,
            rot,
            texture,
            uv,
            None,
        );
    }
    BakedBlockModel { elements, has_tint: false }
}

/// Decorated pot (MC `DecoratedPotRenderer`): a 12×4×12 bottom, a sherd
/// band (the four side decorations, MC `decorated_pot_sides` — `stone`
/// stands in for the sherd tint), an 8×4×8 neck and a flared 14×2×14 rim.
/// The pot body uses `decorated_pot` (atlas'd via the particle model).
pub fn synthetic_pot_model() -> BakedBlockModel {
    let body_tex = "minecraft:block/decorated_pot";
    let sherd_tex = "minecraft:block/stone";
    let uv = [0.0, 0.0, 16.0, 16.0];
    let mut elements = Vec::new();
    for (from, to, tex) in [
        ([2.0, 0.0, 2.0], [14.0, 4.0, 14.0], body_tex),    // bottom 12×4×12
        ([2.0, 4.0, 2.0], [14.0, 10.0, 14.0], sherd_tex),  // sherd band 12×6×12
        ([4.0, 10.0, 4.0], [12.0, 14.0, 12.0], body_tex),  // neck 8×4×8
        ([1.0, 14.0, 1.0], [15.0, 16.0, 15.0], body_tex),  // rim 14×2×14
    ] {
        push_rotated_box(
            &mut elements,
            from,
            to,
            Vec3::new(8.0, 8.0, 8.0),
            Mat4::IDENTITY,
            tex,
            uv,
            None,
        );
    }
    BakedBlockModel { elements, has_tint: false }
}

/// Chiseled bookshelf (MC `ChiseledBookShelfRenderer`): a 16×16×16 shelf
/// with 6 slots; `occupied` (from the SLOT_*_OCCUPIED bits) shows a thin
/// colored book spine per filled slot. The `chiseled_bookshelf_*` sprites
/// aren't in the client atlas — `oak_planks` stands in for the shelf and
/// the atlas'd terracotta colors for the books. Baked for FACING=north
/// (books on the z 15..16 face) then yaw-rotated.
pub fn synthetic_bookshelf_model(facing: u16, occupied: [bool; 6]) -> BakedBlockModel {
    let uv = [0.0, 0.0, 16.0, 16.0];
    let mut elements = Vec::new();
    push_rotated_box(
        &mut elements,
        [0.0, 0.0, 0.0],
        [16.0, 16.0, 16.0],
        Vec3::new(8.0, 8.0, 8.0),
        Mat4::IDENTITY,
        "minecraft:block/oak_planks",
        uv,
        None,
    );
    // Book spines: 6 slots across the 16-wide front face (slot i spans
    // i * 16/6 .. (i+1) * 16/6); a 1.5-wide, 10-tall, 1-deep spine sits at
    // each occupied slot's center.
    let colors = [
        "minecraft:block/white_terracotta",
        "minecraft:block/yellow_terracotta",
        "minecraft:block/brown_terracotta",
        "minecraft:block/red_terracotta",
        "minecraft:block/light_gray_terracotta",
        "minecraft:block/orange_terracotta",
    ];
    for (i, &filled) in occupied.iter().enumerate() {
        if !filled {
            continue;
        }
        let cx = (i as f32 + 0.5) * (16.0 / 6.0);
        push_rotated_box(
            &mut elements,
            [cx - 0.75, 3.0, 15.0],
            [cx + 0.75, 13.0, 16.0],
            Vec3::new(8.0, 8.0, 8.0),
            Mat4::IDENTITY,
            colors[i],
            uv,
            None,
        );
    }
    let m = BakedBlockModel { elements, has_tint: false };
    if facing == 0 {
        m
    } else {
        m.rotated(0, facing as i32 * 90)
    }
}

fn mc_normal(dir: FaceDirection) -> Vec3 {
    match dir {
        FaceDirection::Down => Vec3::new(0.0, -1.0, 0.0),
        FaceDirection::Up => Vec3::new(0.0, 1.0, 0.0),
        FaceDirection::North => Vec3::new(0.0, 0.0, -1.0),
        FaceDirection::South => Vec3::new(0.0, 0.0, 1.0),
        FaceDirection::West => Vec3::new(-1.0, 0.0, 0.0),
        FaceDirection::East => Vec3::new(1.0, 0.0, 0.0),
    }
}
fn dominant_dir(n: Vec3) -> FaceDirection {
    let (ax, ay, az) = (n.x.abs(), n.y.abs(), n.z.abs());
    if ax >= ay && ax >= az {
        if n.x > 0.0 { FaceDirection::East } else { FaceDirection::West }
    } else if ay >= az {
        if n.y > 0.0 { FaceDirection::Up } else { FaceDirection::Down }
    } else if n.z > 0.0 {
        FaceDirection::South
    } else {
        FaceDirection::North
    }
}

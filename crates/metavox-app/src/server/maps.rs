//! Map saved data on the server — MC `MapItem` + `MapItemSavedData` ticking.
//!
//! `tick_maps` mirrors MC's per-stack `ItemStack.inventoryTick` for
//! `filled_map` items: the `PLAYER` decoration tracks the holder while the
//! map is carried, and held, unlocked maps run `MapItem.update` — the
//! 128×128 column scan that samples the terrain heightmap and writes packed
//! map colors. World access goes through `SharedWorld`; the engine's
//! heightmap is MOTION_BLOCKING where MC samples WORLD_SURFACE, so fluid
//! columns approximate MC's depth/brightness (documented divergence).

use metavox_core::map::{MapItemSavedData, MapStore, MAP_SIZE};
use metavox_core::map_color::{Brightness, MapColor};
use metavox_core::registry::BlockRegistry;
use metavox_render::shared::SharedWorld;
use metavox_worldgen::blocks::{is_fluid, BEDROCK};
use metavox_worldgen::MIN_Y;

use super::SimState;

/// MC `Player.getPlainTextName()` — the single player's decoration key.
const PLAYER_NAME: &str = "Player";

/// A map for the client (MC `ClientboundMapItemDataPacket` equivalent).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClientMapData {
    pub id: i32,
    pub scale: u8,
    pub locked: bool,
    /// Revision for LAN sync; unchanged between sends means the client copy
    /// is current.
    pub version: u64,
    /// Colors changed since the last snapshot (MC HoldingPlayer.dirtyData).
    pub colors_dirty: bool,
    pub colors: Vec<u8>,
    /// Decorations changed since the last snapshot.
    pub decorations_dirty: bool,
    pub decorations: Vec<ClientMapDecoration>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClientMapDecoration {
    pub type_key: String,
    pub x: i8,
    pub y: i8,
    pub rot: i8,
    pub name: Option<String>,
}

/// Snapshot every map in the store with its current colors and decorations.
/// Colors are always full 128×128; the client merges by id.
pub fn snapshot_maps(store: &MapStore) -> Vec<ClientMapData> {
    store
        .ids()
        .filter_map(|id| {
            let data = store.get(id)?;
            Some(ClientMapData {
                id,
                scale: data.scale,
                locked: data.locked,
                version: data.version,
                colors_dirty: data.colors_dirty,
                colors: data.colors.to_vec(),
                decorations_dirty: data.decorations_dirty,
                decorations: data
                    .decorations
                    .iter()
                    .map(|(_, d)| ClientMapDecoration {
                        type_key: d.type_key.clone(),
                        x: d.x,
                        y: d.y,
                        rot: d.rot,
                        name: d.name.clone(),
                    })
                    .collect(),
            })
        })
        .collect()
}

impl SimState {
    /// MC `MapItem.inventoryTick` for every `filled_map` stack in the
    /// player's inventory (main 36 + offhand).
    pub fn tick_maps(&mut self) {
        let Some(player) = self.player_entity else { return };
        let Some(inv) = self
            .entity_world
            .world
            .get::<metavox_entity::PlayerInventory>(player)
        else {
            return;
        };
        let selected = inv.selected_slot() as i32;
        // (slot, map id) — slot -1 = offhand (MC EquipmentSlot.Type.HAND).
        let mut stacks: Vec<(i32, i32)> = Vec::new();
        for slot in 0..metavox_entity::INVENTORY_SIZE {
            if let Some(st) = inv.get(slot) {
                if let Some(id) = st.components.map_id() {
                    stacks.push((slot as i32, id));
                }
            }
        }
        if let Some(id) = inv.get_offhand().components.map_id() {
            stacks.push((-1, id));
        }
        if stacks.is_empty() {
            return;
        }
        let Some(pos) = self
            .entity_world
            .world
            .get::<metavox_entity::Position>(player)
            .map(|p| (p.x, p.z))
        else {
            return;
        };
        let yaw = self
            .entity_world
            .world
            .get::<metavox_entity::WalkAnim>(player)
            .map(|a| a.body_rot as f64)
            .unwrap_or(0.0);

        let maps = &mut self.maps;
        let sw = self.shared_world.read().unwrap();
        let reg = &self.block_registry;
        let game_time = self.game_time;
        for (slot, map_id) in &stacks {
            let Some(data) = maps.get_mut(*map_id) else { continue };
            // MC `MapItemSavedData.tickCarriedBy` — the player carries this
            // stack, so track the PLAYER decoration while the map's
            // dimension and tracking match.
            if data.dimension == "minecraft:overworld" && data.tracking_position() {
                data.add_decoration("player", PLAYER_NAME, pos.0, pos.1, yaw, None, Some(game_time));
            }
            // MC `MapItem.inventoryTick` — only hand-held, unlocked maps
            // refresh their pixel data.
            if !data.locked && (*slot == selected || *slot == -1) {
                map_update(&sw, reg, data, pos.0, pos.1);
            }
        }
    }

    /// MC `MapItem.onCraftedPostProcess` — a crafted stack may carry the
    /// MAP_POST_PROCESSING component; it is removed and SCALE/LOCK store a
    /// fresh scaled/locked map under a NEW id (`MapItem.scaleMap`/`lockMap`),
    /// leaving the old map data intact.
    pub fn map_post_process_stack(
        &mut self,
        stack: &mut metavox_core::item::ItemStack,
    ) {
        let Some(pp) = stack.components.map_post_processing() else {
            return;
        };
        stack
            .components
            .remove(metavox_core::component::ComponentType::MapPostProcessing);
        let Some(old_id) = stack.components.map_id() else { return };
        let Some(data) = self.maps.get(old_id) else { return };
        let new_id = match pp {
            metavox_core::map::MapPostProcessing::Lock => {
                self.maps.insert_new(data.locked())
            }
            metavox_core::map::MapPostProcessing::Scale => {
                self.maps.insert_new(data.scaled())
            }
        };
        stack.components.set(
            metavox_core::component::ComponentType::MapId,
            metavox_core::component::ComponentValue::MapId(new_id),
        );
    }
}

/// MC `MapItem.update` — the per-tick column scan. Each tick only the
/// columns matching `(k1 & 15) == (step & 15)` are sampled (a 1/16th
/// rotation); a column that changed colors keeps the scan running.
fn map_update(sw: &SharedWorld, reg: &BlockRegistry, data: &mut MapItemSavedData, px: f64, pz: f64) {
    let i = 1i32 << data.scale;
    let j = data.center_x;
    let k = data.center_z;
    let l = ((px - j as f64).floor() as i32) / i + 64;
    let i1 = ((pz - k as f64).floor() as i32) / i + 64;
    let j1 = 128 / i;
    data.step += 1;
    let mut flag = false;
    for k1 in (l - j1 + 1)..(l + j1) {
        if (k1 & 15) == (data.step & 15) || flag {
            flag = false;
            let mut d0 = 0.0f64;
            for l1 in (i1 - j1 - 1)..(i1 + j1) {
                if k1 >= 0 && l1 >= -1 && k1 < 128 && l1 < 128 {
                    let dx = k1 - l;
                    let dz = l1 - i1;
                    let i2 = dx * dx + dz * dz;
                    let flag1 = i2 > (j1 - 2) * (j1 - 2);
                    let j2 = (j / i + k1 - 64) * i;
                    let k2 = (k / i + l1 - 64) * i;
                    // MC: `!levelchunk.isEmpty()` — unloaded columns skip.
                    if sw.world.get_column(j2.div_euclid(16), k2.div_euclid(16)).is_some() {
                        let mut l2 = 0i32;
                        let mut d1 = 0.0f64;
                        let mut counts: Vec<(MapColor, u32)> = Vec::new();
                        for i3 in 0..i {
                            for j3 in 0..i {
                                let wx = j2 + i3;
                                let wz = k2 + j3;
                                // MC walks down from WORLD_SURFACE+1; the
                                // engine heightmap is MOTION_BLOCKING, which
                                // agrees at the first non-NONE block except
                                // inside fluid columns.
                                let mut k3 = sw.heightmap.height_at(wx, wz) + 1;
                                let mut state = reg.default_state(BEDROCK);
                                if k3 > MIN_Y {
                                    let mut top = k3;
                                    loop {
                                        top -= 1;
                                        state = sw.world.block_at(wx, top, wz);
                                        if block_map_color(reg, state.block_id) != MapColor::NONE
                                            || top <= MIN_Y
                                        {
                                            break;
                                        }
                                    }
                                    k3 = top;
                                    if k3 > MIN_Y && is_fluid(state.block_id) {
                                        // MC counts fluid depth one block below
                                        // the sampled top (do-while: the first
                                        // check counts unconditionally).
                                        let mut l3 = k3 - 1;
                                        loop {
                                            let below = sw.world.block_at(wx, l3, wz);
                                            l2 += 1;
                                            l3 -= 1;
                                            if l3 <= MIN_Y || !is_fluid(below.block_id) {
                                                break;
                                            }
                                        }
                                    }
                                }
                                d1 += k3 as f64 / (i * i) as f64;
                                let mc = block_map_color(reg, state.block_id);
                                match counts.iter_mut().find(|(c, _)| *c == mc) {
                                    Some((_, n)) => *n += 1,
                                    None => counts.push((mc, 1)),
                                }
                            }
                        }
                        l2 /= i * i;
                        // MC `copyHighestCountFirst` — ties keep insertion
                        // (scan) order, so the first max wins.
                        let mut mapcolor = MapColor::NONE;
                        let mut best = 0u32;
                        for (c, n) in &counts {
                            if *n > best {
                                best = *n;
                                mapcolor = *c;
                            }
                        }
                        let brightness = if mapcolor == MapColor::WATER {
                            let d2 = l2 as f64 * 0.1 + ((k1 + l1) & 1) as f64 * 0.2;
                            if d2 < 0.5 {
                                Brightness::High
                            } else if d2 > 0.9 {
                                Brightness::Low
                            } else {
                                Brightness::Normal
                            }
                        } else {
                            let d2 = (d1 - d0) * 4.0 / (i + 4) as f64
                                + (((k1 + l1) & 1) as f64 - 0.5) * 0.4;
                            if d2 > 0.6 {
                                Brightness::High
                            } else if d2 < -0.6 {
                                Brightness::Low
                            } else {
                                Brightness::Normal
                            }
                        };
                        d0 = d1;
                        if l1 >= 0 && i2 < j1 * j1 && (!flag1 || ((k1 + l1) & 1) != 0) {
                            flag |= data.update_color(k1, l1, mapcolor.packed_id(brightness));
                        }
                    }
                }
            }
        }
    }
}

/// The block's material map color (MC `BlockState.getMapColor`) by registry
/// name. Unknown blocks fall back to NONE (the map walks through them).
fn block_map_color(reg: &BlockRegistry, id: metavox_core::block::BlockId) -> MapColor {
    metavox_core::map_color::block_map_color(reg.name(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_core::block::{BlockId, BlockState};
    use metavox_core::map::MapItemSavedData;
    use metavox_core::registry::BlockRegistry;
    use metavox_render::chunk::{ChunkColumn, ChunkSection};

    fn stone() -> BlockState {
        BlockState { block_id: BlockId(1), state_data: 0 }
    }

    fn water() -> BlockState {
        BlockState { block_id: BlockId(4), state_data: 0 }
    }

    fn column(cx: i32, cz: i32, floor_y: i32, top: BlockState) -> ChunkColumn {
        let mut sections = Vec::new();
        for sy in 0..2i32 {
            let mut blocks = [BlockState::AIR; 4096];
            let origin = [cx * 16, sy * 16, cz * 16];
            for y in 0..16i32 {
                for z in 0..16i32 {
                    for x in 0..16i32 {
                        let wy = origin[1] + y;
                        blocks[(x + z * 16 + y * 256) as usize] = if wy < floor_y {
                            stone()
                        } else if wy == floor_y && top.block_id.0 != 0 {
                            top
                        } else {
                            BlockState::AIR
                        };
                    }
                }
            }
            sections.push(ChunkSection { blocks, origin, sky_light: metavox_core::light::DataLayer::new(0), block_light: metavox_core::light::DataLayer::new(0) });
        }
        ChunkColumn::new(sections, cx, cz)
    }

    /// A 3×3 chunk world: stone floor at y=8 with an optional top block.
    fn world(top: BlockState) -> metavox_render::chunk::ChunkWorld {
        let mut cols = Vec::new();
        for cx in 0..3i32 {
            for cz in 0..3i32 {
                cols.push(column(cx, cz, 8, top));
            }
        }
        metavox_render::chunk::ChunkWorld::new(cols)
    }

    /// MC parity: a flat stone world renders STONE pixels; a water surface
    /// renders WATER (bright). Run 16 ticks so every column group is scanned.
    #[test]
    fn map_update_samples_flat_terrain() {
        let sw = SharedWorld::new(world(BlockState::AIR));
        let reg = BlockRegistry::new();
        let mut data =
            MapItemSavedData::create_fresh(8.0, 8.0, 0, true, false, "minecraft:overworld");
        for _ in 0..16 {
            map_update(&sw, &reg, &mut data, 8.0, 8.0);
        }
        // Center pixel: stone (id 11) with HIGH brightness (elevation ≫ 0.6).
        assert_eq!(data.colors[64 * MAP_SIZE + 64] >> 2, 11);
        // A corner pixel inside the loaded 48×48 block area (map pixels
        // 64..112 for the centered 3×3 chunk world) is stone too.
        assert_eq!(data.colors[111 * MAP_SIZE + 111] >> 2, 11);
        // The map is not empty.
        assert!(data.colors.iter().any(|c| *c != 0));
    }

    #[test]
    fn map_update_renders_water_surface() {
        let sw = SharedWorld::new(world(water()));
        let reg = BlockRegistry::new();
        let mut data =
            MapItemSavedData::create_fresh(8.0, 8.0, 0, true, false, "minecraft:overworld");
        for _ in 0..16 {
            map_update(&sw, &reg, &mut data, 8.0, 8.0);
        }
        // Water over stone: id 12, depth 1 → d2 = 0.1/0.3 → HIGH.
        assert_eq!(data.colors[64 * MAP_SIZE + 64], (12 << 2) | 2);
    }
}

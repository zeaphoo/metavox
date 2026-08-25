//! Map saved data — MC `net.minecraft.world.level.saveddata.maps`.
//!
//! Pure-data port of `MapItemSavedData` (colors, decorations, banner
//! markers, scale/center math, post-processing) plus the decoration-type
//! registry (`MapDecorationTypes`) and `MapBanner`. World access (block
//! sampling for `MapItem.update`, player tracking, banner resolution) lives
//! in the app layer; everything here mirrors the Java class byte-for-byte
//! where the engine has the corresponding data.

use std::collections::HashMap;

use crate::map_color::MapColor;

pub const MAP_SIZE: usize = 128;
pub const MAX_SCALE: u8 = 4;
pub const TRACKED_DECORATION_LIMIT: usize = 256;

/// MC `MapPostProcessing` — set on a crafted filled map and consumed by
/// `Item.onCraftedPostProcess`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MapPostProcessing {
    Lock,
    Scale,
}

impl MapPostProcessing {
    pub fn id(self) -> i32 {
        match self {
            MapPostProcessing::Lock => 0,
            MapPostProcessing::Scale => 1,
        }
    }
}

/// A decoration type — MC `MapDecorationType` record. The 35 vanilla types
/// are registered in `MapDecorationTypes.java` in static-init order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapDecorationType {
    /// Registry key (`MapDecorationTypes` constant name, e.g. "mansion").
    pub key: &'static str,
    /// Sprite asset id (e.g. "woodland_mansion").
    pub asset_id: &'static str,
    pub show_on_item_frame: bool,
    pub map_color: i32,
    pub exploration_map_element: bool,
    pub track_count: bool,
}

impl MapDecorationType {
    pub const NO_MAP_COLOR: i32 = -1;

    pub fn has_map_color(&self) -> bool {
        self.map_color != Self::NO_MAP_COLOR
    }
}

/// The vanilla decoration-type registry (MC `MapDecorationTypes`).
pub static MAP_DECORATION_TYPES: &[MapDecorationType] = &[
    MapDecorationType { key: "player", asset_id: "player", show_on_item_frame: false, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "frame", asset_id: "frame", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "red_marker", asset_id: "red_marker", show_on_item_frame: false, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "blue_marker", asset_id: "blue_marker", show_on_item_frame: false, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "target_x", asset_id: "target_x", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: false },
    MapDecorationType { key: "target_point", asset_id: "target_point", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: false },
    MapDecorationType { key: "player_off_map", asset_id: "player_off_map", show_on_item_frame: false, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "player_off_limits", asset_id: "player_off_limits", show_on_item_frame: false, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "mansion", asset_id: "woodland_mansion", show_on_item_frame: true, map_color: 5393476, exploration_map_element: true, track_count: false },
    MapDecorationType { key: "monument", asset_id: "ocean_monument", show_on_item_frame: true, map_color: 3830373, exploration_map_element: true, track_count: false },
    MapDecorationType { key: "banner_white", asset_id: "white_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_orange", asset_id: "orange_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_magenta", asset_id: "magenta_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_light_blue", asset_id: "light_blue_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_yellow", asset_id: "yellow_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_lime", asset_id: "lime_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_pink", asset_id: "pink_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_gray", asset_id: "gray_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_light_gray", asset_id: "light_gray_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_cyan", asset_id: "cyan_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_purple", asset_id: "purple_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_blue", asset_id: "blue_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_brown", asset_id: "brown_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_green", asset_id: "green_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_red", asset_id: "red_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "banner_black", asset_id: "black_banner", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: true },
    MapDecorationType { key: "red_x", asset_id: "red_x", show_on_item_frame: true, map_color: -1, exploration_map_element: false, track_count: false },
    MapDecorationType { key: "village_desert", asset_id: "desert_village", show_on_item_frame: true, map_color: MapColor::COLOR_LIGHT_GRAY.col, exploration_map_element: true, track_count: false },
    MapDecorationType { key: "village_plains", asset_id: "plains_village", show_on_item_frame: true, map_color: MapColor::COLOR_LIGHT_GRAY.col, exploration_map_element: true, track_count: false },
    MapDecorationType { key: "village_savanna", asset_id: "savanna_village", show_on_item_frame: true, map_color: MapColor::COLOR_LIGHT_GRAY.col, exploration_map_element: true, track_count: false },
    MapDecorationType { key: "village_snowy", asset_id: "snowy_village", show_on_item_frame: true, map_color: MapColor::COLOR_LIGHT_GRAY.col, exploration_map_element: true, track_count: false },
    MapDecorationType { key: "village_taiga", asset_id: "taiga_village", show_on_item_frame: true, map_color: MapColor::COLOR_LIGHT_GRAY.col, exploration_map_element: true, track_count: false },
    MapDecorationType { key: "jungle_temple", asset_id: "jungle_temple", show_on_item_frame: true, map_color: MapColor::COLOR_LIGHT_GRAY.col, exploration_map_element: true, track_count: false },
    MapDecorationType { key: "swamp_hut", asset_id: "swamp_hut", show_on_item_frame: true, map_color: MapColor::COLOR_LIGHT_GRAY.col, exploration_map_element: true, track_count: false },
    MapDecorationType { key: "trial_chambers", asset_id: "trial_chambers", show_on_item_frame: true, map_color: 12741452, exploration_map_element: true, track_count: false },
];

pub fn decoration_type(key: &str) -> Option<&'static MapDecorationType> {
    MAP_DECORATION_TYPES.iter().find(|t| t.key == key)
}

/// A map decoration in its on-map byte form — MC
/// `MapItemSavedData.MapDecoration` record (`rot` masked to 4 bits).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapDecoration {
    pub type_key: String,
    pub x: i8,
    pub y: i8,
    pub rot: i8,
    pub name: Option<String>,
}

/// A banner marker — MC `MapBanner` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapBanner {
    pub pos: [i32; 3],
    pub color: String,
    pub name: Option<String>,
}

impl MapBanner {
    /// MC `MapBanner.getId` — "banner-x,y,z".
    pub fn id(&self) -> String {
        format!("banner-{}, {}, {}", self.pos[0], self.pos[1], self.pos[2])
    }

    /// MC `MapBanner.getDecoration` — dye color → decoration type key.
    pub fn decoration_type_key(&self) -> String {
        match self.color.as_str() {
            "white" => "banner_white",
            "orange" => "banner_orange",
            "magenta" => "banner_magenta",
            "light_blue" => "banner_light_blue",
            "yellow" => "banner_yellow",
            "lime" => "banner_lime",
            "pink" => "banner_pink",
            "gray" => "banner_gray",
            "light_gray" => "banner_light_gray",
            "cyan" => "banner_cyan",
            "purple" => "banner_purple",
            "blue" => "banner_blue",
            "brown" => "banner_brown",
            "green" => "banner_green",
            "red" => "banner_red",
            "black" => "banner_black",
            _ => "banner_white",
        }
        .to_string()
    }
}

/// A map marker for a filled map displayed in an item frame — MC `MapFrame`
/// record (MapItemSavedData.frameMarkers). `rotation` is the frame facing's
/// 2D data value × 90 (MC `itemframe.getDirection().get2DDataValue() * 90`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapFrame {
    pub pos: [i32; 3],
    pub rotation: i32,
    pub entity_id: i32,
}

impl MapFrame {
    /// MC `MapFrame.frameId(blockpos)` — "frame-x, y, z".
    pub fn frame_id(pos: [i32; 3]) -> String {
        format!("frame-{}, {}, {}", pos[0], pos[1], pos[2])
    }

    /// MC `MapItemSavedData.getFrameKey(entityId)` — "frame-<entityId>".
    pub fn frame_key(entity_id: i32) -> String {
        format!("frame-{}", entity_id)
    }

    /// The marker's pos-based id (`MapFrame.frameId`), used to match frame
    /// markers against `frame_id(pos)` keys in `removed_from_frame`.
    pub fn id(&self) -> String {
        Self::frame_id(self.pos)
    }
}

/// Map saved data — MC `MapItemSavedData`. `decorations` keeps insertion
/// order (MC `Maps.newLinkedHashMap`).
#[derive(Debug, Clone)]
pub struct MapItemSavedData {
    pub center_x: i32,
    pub center_z: i32,
    pub dimension: String,
    pub scale: u8,
    pub colors: Box<[u8; MAP_SIZE * MAP_SIZE]>,
    pub locked: bool,
    tracking_position: bool,
    unlimited_tracking: bool,
    pub decorations: Vec<(String, MapDecoration)>,
    pub banner_markers: Vec<MapBanner>,
    /// Item-frame markers — MC `MapItemSavedData.frameMarkers` (a map held
    /// in an item frame renders a `frame` decoration at the frame's block).
    pub frame_markers: Vec<MapFrame>,
    tracked_decoration_count: i32,
    /// Colors changed since the last snapshot (MC HoldingPlayer.dirtyData).
    pub colors_dirty: bool,
    /// Decorations changed since the last snapshot.
    pub decorations_dirty: bool,
    /// MC `MapItemSavedData.step` — column rotation counter for the update
    /// scan; incremented per update, columns `(k1 & 15) == (step & 15)` scan.
    pub step: i32,
    /// Monotonic revision, bumped on every colors/decorations mutation.
    /// Lets the LAN transport send only maps that changed since last sync.
    pub version: u64,
}

impl MapItemSavedData {
    fn new(center_x: i32, center_z: i32, scale: u8, tracking: bool, unlimited: bool, locked: bool, dimension: &str) -> Self {
        Self {
            center_x,
            center_z,
            dimension: dimension.to_string(),
            scale,
            colors: Box::new([0; MAP_SIZE * MAP_SIZE]),
            locked,
            tracking_position: tracking,
            unlimited_tracking: unlimited,
            decorations: Vec::new(),
            banner_markers: Vec::new(),
            frame_markers: Vec::new(),
            tracked_decoration_count: 0,
            colors_dirty: false,
            decorations_dirty: false,
            step: 0,
            version: 0,
        }
    }

    /// MC `createFresh` — center snapped to `128 << scale` grid cells.
    pub fn create_fresh(x: f64, z: f64, scale: u8, tracking: bool, unlimited: bool, dimension: &str) -> Self {
        let i = 128 * (1 << scale);
        let j = ((x + 64.0) / i as f64).floor() as i32;
        let k = ((z + 64.0) / i as f64).floor() as i32;
        let cx = j * i + i / 2 - 64;
        let cz = k * i + i / 2 - 64;
        Self::new(cx, cz, scale, tracking, unlimited, false, dimension)
    }

    pub fn tracking_position(&self) -> bool {
        self.tracking_position
    }

    /// MC `scaled` — a fresh map at the same center with scale+1 (clamped).
    pub fn scaled(&self) -> Self {
        let scale = self.scale.saturating_add(1).min(MAX_SCALE);
        Self::create_fresh(
            self.center_x as f64,
            self.center_z as f64,
            scale,
            self.tracking_position,
            self.unlimited_tracking,
            &self.dimension,
        )
    }

    /// MC `locked` — deep copy with `locked = true`.
    pub fn locked(&self) -> Self {
        let mut m = Self::new(
            self.center_x,
            self.center_z,
            self.scale,
            self.tracking_position,
            self.unlimited_tracking,
            true,
            &self.dimension,
        );
        m.colors = self.colors.clone();
        m.banner_markers.clone_from(&self.banner_markers);
        m.frame_markers.clone_from(&self.frame_markers);
        m.decorations.clone_from(&self.decorations);
        m.tracked_decoration_count = self.tracked_decoration_count;
        m
    }

    /// MC `updateColor` — set if changed; returns whether it changed.
    pub fn update_color(&mut self, i: i32, j: i32, packed: u8) -> bool {
        let idx = (i + j * MAP_SIZE as i32) as usize;
        if self.colors[idx] != packed {
            self.colors[idx] = packed;
            self.colors_dirty = true;
            self.version = self.version.wrapping_add(1);
            true
        } else {
            false
        }
    }

    /// MC `setColor` (unconditional).
    pub fn set_color(&mut self, i: i32, j: i32, packed: u8) {
        let idx = (i + j * MAP_SIZE as i32) as usize;
        self.colors[idx] = packed;
        self.colors_dirty = true;
        self.version = self.version.wrapping_add(1);
    }

    /// MC `isExplorationMap` — any exploration-map-element decoration.
    pub fn is_exploration_map(&self) -> bool {
        self.decorations
            .iter()
            .any(|(_, d)| decoration_type(&d.type_key).map(|t| t.exploration_map_element).unwrap_or(false))
    }

    pub fn is_tracked_count_over_limit(&self, limit: usize) -> bool {
        self.tracked_decoration_count >= limit as i32
    }

    fn find_decoration(&self, key: &str) -> Option<(usize, &MapDecoration)> {
        self.decorations.iter().enumerate().find(|(_, (k, _))| k == key).map(|(i, (_, d))| (i, d))
    }

    /// MC `removeDecoration` — removes by key, decrements the tracked count.
    pub fn remove_decoration(&mut self, key: &str) {
        if let Some((idx, d)) = self.find_decoration(key) {
            let tracked = decoration_type(&d.type_key).map(|t| t.track_count).unwrap_or(false);
            if tracked {
                self.tracked_decoration_count -= 1;
            }
            self.decorations.remove(idx);
            self.decorations_dirty = true;
            self.version = self.version.wrapping_add(1);
        }
    }

    /// MC `addDecoration` — computes the on-map location (clamped byte
    /// coords, player off-map/off-limits fallbacks) and inserts/replaces.
    /// `game_time`: MC's `level.getGameTime()` for the nether rotation
    /// jitter; pass None when MC passes a null level (banner replay from
    /// saved data). Returns true when the decoration was added or updated.
    pub fn add_decoration(
        &mut self,
        type_key: &str,
        key: &str,
        x: f64,
        z: f64,
        rot: f64,
        name: Option<String>,
        game_time: Option<u64>,
    ) -> bool {
        let i = 1 << self.scale;
        let f = (x - self.center_x as f64) / i as f64;
        let f1 = (z - self.center_z as f64) / i as f64;
        let Some((type_key, xb, yb, rotb)) = self.calculate_decoration_location(type_key, f, f1, rot, game_time) else {
            self.remove_decoration(key);
            return false;
        };
        let deco = MapDecoration {
            type_key,
            x: xb,
            y: yb,
            rot: rotb,
            name,
        };
        let new_tracked = decoration_type(&deco.type_key).map(|t| t.track_count).unwrap_or(false);
        let old = self.find_decoration(key).map(|(_, d)| d.clone());
        let changed = old.as_ref() != Some(&deco);
        if let Some((idx, _)) = self.find_decoration(key) {
            self.decorations[idx] = (key.to_string(), deco);
        } else {
            self.decorations.push((key.to_string(), deco));
        }
        if changed {
            if let Some(old) = &old {
                if decoration_type(&old.type_key).map(|t| t.track_count).unwrap_or(false) {
                    self.tracked_decoration_count -= 1;
                }
            }
            if new_tracked {
                self.tracked_decoration_count += 1;
            }
            self.decorations_dirty = true;
            self.version = self.version.wrapping_add(1);
        }
        changed
    }

    fn calculate_decoration_location(
        &self,
        type_key: &str,
        f: f64,
        f1: f64,
        rot: f64,
        game_time: Option<u64>,
    ) -> Option<(String, i8, i8, i8)> {
        let b0 = clamp_map_coordinate(f);
        let b1 = clamp_map_coordinate(f1);
        if type_key == "player" {
            let (type_key, rotb) = if is_inside_map(f, f1) {
                (type_key.to_string(), self.calculate_rotation(rot, game_time))
            } else {
                match self.decoration_type_for_player_outside_map(f, f1) {
                    Some(k) => (k, 0),
                    None => return None,
                }
            };
            Some((type_key, b0, b1, rotb))
        } else if !is_inside_map(f, f1) && !self.unlimited_tracking {
            None
        } else {
            Some((type_key.to_string(), b0, b1, self.calculate_rotation(rot, game_time)))
        }
    }

    fn calculate_rotation(&self, rot: f64, game_time: Option<u64>) -> i8 {
        if self.dimension == "minecraft:the_nether" {
            if let Some(gt) = game_time {
                let i = (gt / 10) as i32;
                // Java int overflow wraps; `i*i*34187121 + i*121 >> 15 & 15`.
                let v = i
                    .wrapping_mul(i)
                    .wrapping_mul(34187121)
                    .wrapping_add(i.wrapping_mul(121))
                    >> 15
                    & 15;
                return v as i8;
            }
        }
        let d = if rot < 0.0 { rot - 8.0 } else { rot + 8.0 };
        ((d * 16.0 / 360.0) as i32) as i8
    }

    fn decoration_type_for_player_outside_map(&self, f: f64, f1: f64) -> Option<String> {
        if f.abs() < 320.0 && f1.abs() < 320.0 {
            Some("player_off_map".to_string())
        } else if self.unlimited_tracking {
            Some("player_off_limits".to_string())
        } else {
            None
        }
    }

    /// MC `toggleBanner` — toggle a banner marker at `pos`. `current` is the
    /// resolved banner at the position (None when the block isn't a banner).
    pub fn toggle_banner(&mut self, pos: [i32; 3], current: Option<MapBanner>) -> bool {
        let d0 = pos[0] as f64 + 0.5;
        let d1 = pos[2] as f64 + 0.5;
        let i = 1 << self.scale;
        let d2 = (d0 - self.center_x as f64) / i as f64;
        let d3 = (d1 - self.center_z as f64) / i as f64;
        if !(d2 >= -63.0 && d3 >= -63.0 && d2 <= 63.0 && d3 <= 63.0) {
            return false;
        }
        let Some(banner) = current else { return false };
        if let Some(idx) = self.banner_markers.iter().position(|b| *b == banner) {
            let id = self.banner_markers[idx].id();
            self.banner_markers.remove(idx);
            self.remove_decoration(&id);
            return true;
        }
        if !self.is_tracked_count_over_limit(TRACKED_DECORATION_LIMIT) {
            let id = banner.id();
            let type_key = banner.decoration_type_key();
            self.banner_markers.push(banner);
            self.add_decoration(&type_key, &id, d0, d1, 180.0, None, None);
            return true;
        }
        false
    }

    /// MC `checkBanners` — called per sampled map column; if a stored banner
    /// at (x, z) no longer matches the world, drop it.
    pub fn check_banner_at(&mut self, x: i32, z: i32, current: Option<&MapBanner>) {
        let mut changed = false;
        let mut i = 0;
        while i < self.banner_markers.len() {
            let b = &self.banner_markers[i];
            if b.pos[0] == x && b.pos[2] == z && Some(b) != current {
                let id = b.id();
                self.banner_markers.remove(i);
                self.remove_decoration(&id);
                changed = true;
            } else {
                i += 1;
            }
        }
        if changed {
            self.decorations_dirty = true;
            self.version = self.version.wrapping_add(1);
        }
    }

    /// Remove the banner marker at (x, z) regardless of y/color — used by the
    /// `/mapmarker remove` command (no banner blocks exist in the engine, so
    /// `check_banner_at` has nothing to resolve against).
    pub fn remove_banner_at(&mut self, x: i32, z: i32) -> bool {
        let mut changed = false;
        let mut i = 0;
        while i < self.banner_markers.len() {
            let b = &self.banner_markers[i];
            if b.pos[0] == x && b.pos[2] == z {
                let id = b.id();
                self.banner_markers.remove(i);
                self.remove_decoration(&id);
                changed = true;
            } else {
                i += 1;
            }
        }
        if changed {
            self.decorations_dirty = true;
            self.version = self.version.wrapping_add(1);
        }
        changed
    }

    /// MC `MapItemSavedData.tickCarriedBy` frame branch: a filled map held in
    /// an item frame at `frame.pos` registers a `frame` decoration keyed by
    /// the frame's entity id. A stale marker for the same position (a
    /// different frame entity) is removed first. Returns true when anything
    /// changed. Renderer note: the engine's client draws decorations from the
    /// `MapDecoration` list, so the frame icon appears once the frame holds
    /// the map; the client-side item-frame model rendering is out of scope.
    pub fn add_frame_marker(&mut self, frame: MapFrame) -> bool {
        let mut changed = false;
        // MC: a different frame entity now at the same block → drop its old
        // decoration (keyed by the OLD entity id).
        if let Some(old) = self.frame_markers.iter().find(|f| f.pos == frame.pos) {
            if old.entity_id != frame.entity_id {
                self.remove_decoration(&MapFrame::frame_key(old.entity_id));
                changed = true;
            }
        }
        // MC `MapItemSavedData.addFrameMarker`: the decoration sits at the
        // frame block's center (+0.5, like `Vec3.atCenterOf`).
        let pos_f = [
            frame.pos[0] as f64 + 0.5,
            frame.pos[2] as f64 + 0.5,
        ];
        let deco_changed = self.add_decoration(
            "frame",
            &MapFrame::frame_key(frame.entity_id),
            pos_f[0],
            pos_f[1],
            frame.rotation as f64,
            None,
            None,
        );
        let key = MapFrame::frame_id(frame.pos);
        let replaced = self
            .frame_markers
            .iter()
            .position(|f| MapFrame::frame_id(f.pos) == key);
        match replaced {
            Some(idx) => {
                if self.frame_markers[idx] != frame {
                    self.frame_markers[idx] = frame;
                    changed = true;
                }
            }
            None => {
                self.frame_markers.push(frame);
                changed = true;
            }
        }
        if changed || deco_changed {
            self.decorations_dirty = true;
            self.version = self.version.wrapping_add(1);
        }
        changed || deco_changed
    }

    /// MC `MapItemSavedData.removedFromFrame` — the frame no longer holds the
    /// map (or the frame entity is gone): drop its decoration and marker.
    pub fn removed_from_frame(&mut self, pos: [i32; 3], entity_id: i32) {
        self.remove_decoration(&MapFrame::frame_key(entity_id));
        let key = MapFrame::frame_id(pos);
        self.frame_markers.retain(|f| f.id() != key);
        self.decorations_dirty = true;
        self.version = self.version.wrapping_add(1);
    }
}

/// MC `Level.mapData` — the map saved-data store. `insert_new` mirrors
/// `ServerLevel.getFreeMapId` (monotonic id allocation).
#[derive(Debug, Default)]
pub struct MapStore {
    maps: HashMap<i32, MapItemSavedData>,
    next_id: i32,
}

impl MapStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, id: i32) -> Option<&MapItemSavedData> {
        self.maps.get(&id)
    }

    pub fn get_mut(&mut self, id: i32) -> Option<&mut MapItemSavedData> {
        self.maps.get_mut(&id)
    }

    pub fn insert(&mut self, id: i32, data: MapItemSavedData) {
        self.maps.insert(id, data);
    }

    /// MC `ServerLevel.getFreeMapId` + `setMapData` — allocate a fresh id.
    pub fn insert_new(&mut self, data: MapItemSavedData) -> i32 {
        let id = self.next_id;
        self.next_id += 1;
        self.maps.insert(id, data);
        id
    }

    pub fn ids(&self) -> impl Iterator<Item = i32> + '_ {
        self.maps.keys().copied()
    }

    pub fn len(&self) -> usize {
        self.maps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.maps.is_empty()
    }
}

/// MC `clampMapCoordinate` — bytes: −128 at/below −63, 127 at/above 63,
/// else truncating `f*2 + 0.5` (Java `(byte)((int)(...))`).
fn clamp_map_coordinate(f: f64) -> i8 {
    if f <= -63.0 {
        i8::MIN
    } else if f >= 63.0 {
        127
    } else {
        (f * 2.0 + 0.5) as i8
    }
}

/// MC `isInsideMap` — the decoration is within the 128×128 map area.
fn is_inside_map(f: f64, f1: f64) -> bool {
    f >= -63.0 && f1 >= -63.0 && f <= 63.0 && f1 <= 63.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_fresh_centers_map() {
        // MC `createFresh(0, 0, 0, ...)`: i=128, j=floor(64/128)=0 → 0*128+64-64=0.
        let m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        assert_eq!((m.center_x, m.center_z), (0, 0));
        assert_eq!(m.scale, 0);
        assert!(!m.locked);
        assert!(m.tracking_position());

        // 2000, -2000: i=128, j=floor(2064/128)=16 → 16*128+64-64=2048;
        // k=floor(-1936/128)=-16 → -16*128+64-64=-2048.
        let m = MapItemSavedData::create_fresh(2000.0, -2000.0, 0, true, false, "minecraft:overworld");
        assert_eq!((m.center_x, m.center_z), (2048, -2048));

        // scale 1 → 256-cell grid; x=0: j=floor(64/256)=0 → 0+128-64=64.
        let m = MapItemSavedData::create_fresh(0.0, 0.0, 1, true, false, "minecraft:overworld");
        assert_eq!((m.center_x, m.center_z), (64, 64));
    }

    #[test]
    fn scaled_increments_scale_and_resets_center() {
        let m = MapItemSavedData::create_fresh(2000.0, -2000.0, 0, true, false, "minecraft:overworld");
        let s = m.scaled();
        assert_eq!(s.scale, 1);
        // scaled() re-snaps the center to the new 256-grid: floor(2112/256)=8
        // → 8*256+128-64=2112; floor(-1984/256)=-8 → -8*256+128-64=-1984.
        assert_eq!((s.center_x, s.center_z), (2112, -1984));
        let m4 = MapItemSavedData::create_fresh(0.0, 0.0, 4, true, false, "minecraft:overworld");
        assert_eq!(m4.scaled().scale, 4, "scale clamps at MAX_SCALE");
    }

    #[test]
    fn locked_copies_and_frees_tracking_updates() {
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        m.update_color(0, 0, 1);
        m.add_decoration("player", "p", 10.0, 10.0, 90.0, None, Some(0));
        let l = m.locked();
        assert!(l.locked);
        assert_eq!(l.colors[0], 1);
        assert_eq!(l.decorations.len(), 1);
        assert_eq!(l.decorations_dirty, false, "locked copy does not inherit dirty flags");
    }

    #[test]
    fn update_color_returns_changed() {
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        assert!(m.update_color(5, 6, 42));
        assert!(!m.update_color(5, 6, 42));
        assert_eq!(m.colors[6 * 128 + 5], 42);
        assert!(m.colors_dirty);
    }

    #[test]
    fn decoration_coords_match_java() {
        // Player at world (10, 10) on a scale-0 map centered at 0,0:
        // f=10, f1=10 → inside; clamp(10)=20; rot 90 → (90+8)*16/360 = 4 (int).
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        m.add_decoration("player", "p", 10.0, 10.0, 90.0, None, None);
        assert_eq!(m.decorations.len(), 1);
        let d = &m.decorations[0].1;
        assert_eq!((d.x, d.y), (20, 20));
        assert_eq!(d.rot, 4);
        assert_eq!(d.type_key, "player");

        // Off-map within 320 → PLAYER_OFF_MAP with clamped byte coords.
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        m.add_decoration("player", "p", 200.0, 200.0, 0.0, None, None);
        let d = &m.decorations[0].1;
        assert_eq!(d.type_key, "player_off_map");
        assert_eq!((d.x, d.y), (127, 127));

        // Off-map past 320 and not unlimited → decoration removed.
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        m.add_decoration("player", "p", 400.0, 0.0, 0.0, None, None);
        assert!(m.decorations.is_empty());

        // Non-player decoration outside the map with unlimited tracking stays.
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, true, "minecraft:overworld");
        m.add_decoration("banner_red", "b", 400.0, 0.0, 180.0, None, None);
        assert_eq!(m.decorations.len(), 1);
        let d = &m.decorations[0].1;
        assert_eq!((d.x, d.y), (127, 0));
    }

    #[test]
    fn rotation_stores_byte_and_masks_to_4_bits() {
        // MC stores `(byte)((int)((rot+8)*16/360))`; render masks & 15.
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        m.add_decoration("player", "p", 0.0, 0.0, 3600.0, None, None);
        // (3600+8)*16/360 = 160.35… → (int) 160 → (byte) -96.
        assert_eq!(m.decorations[0].1.rot, -96);
        assert_eq!(m.decorations[0].1.rot & 15, 0);
    }

    #[test]
    fn toggle_banner_roundtrip() {
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        let banner = MapBanner { pos: [10, 64, 10], color: "red".into(), name: None };
        assert!(m.toggle_banner([10, 64, 10], Some(banner.clone())));
        assert_eq!(m.banner_markers.len(), 1);
        assert_eq!(m.decorations.len(), 1);
        assert_eq!(m.decorations[0].0, "banner-10, 64, 10");
        assert_eq!(m.decorations[0].1.type_key, "banner_red");
        // Block pos +0.5 → f=10.5 → clamp: (int)(10.5*2+0.5)=21.
        assert_eq!((m.decorations[0].1.x, m.decorations[0].1.y), (21, 21));
        assert_eq!(m.decorations[0].1.rot, 8, "fixed 180° rotation");
        // Toggle off removes.
        assert!(m.toggle_banner([10, 64, 10], Some(banner)));
        assert!(m.banner_markers.is_empty());
        assert!(m.decorations.is_empty());
        // Outside the map → false.
        assert!(!m.toggle_banner([1000, 64, 10], Some(MapBanner { pos: [1000, 64, 10], color: "white".into(), name: None })));
        // Non-banner block → false.
        assert!(!m.toggle_banner([10, 64, 10], None));
    }

    #[test]
    fn decoration_table_matches_map_decoration_types_java() {
        assert_eq!(MAP_DECORATION_TYPES.len(), 35);
        assert_eq!(MAP_DECORATION_TYPES[0].key, "player");
        assert!(MAP_DECORATION_TYPES[0].track_count);
        assert_eq!(MAP_DECORATION_TYPES[8].key, "mansion");
        assert_eq!(MAP_DECORATION_TYPES[8].asset_id, "woodland_mansion");
        assert_eq!(MAP_DECORATION_TYPES[8].map_color, 5393476);
        // 6-arg register(s, s1, showOnFrame, color, trackCount, explorationElement).
        assert!(MAP_DECORATION_TYPES[8].exploration_map_element);
        assert!(!MAP_DECORATION_TYPES[8].track_count);
        assert!(MAP_DECORATION_TYPES[9].exploration_map_element);
        assert!(!MAP_DECORATION_TYPES[9].track_count);
        assert_eq!(MAP_DECORATION_TYPES[34].key, "trial_chambers");
        assert_eq!(MAP_DECORATION_TYPES[34].map_color, 12741452);
        assert!(MAP_DECORATION_TYPES[34].exploration_map_element);
        assert!(!MAP_DECORATION_TYPES[34].track_count);
        for i in 27..=33 {
            assert!(MAP_DECORATION_TYPES[i].exploration_map_element, "village/temple types are exploration elements");
            assert!(!MAP_DECORATION_TYPES[i].track_count);
        }
        assert!(MAP_DECORATION_TYPES[10].key.starts_with("banner_"));
        assert_eq!(decoration_type("player").unwrap().key, "player");
        assert!(decoration_type("nope").is_none());
    }

    #[test]
    fn banner_decoration_type_matches_map_banner_java() {
        for (color, expected) in [
            ("white", "banner_white"),
            ("orange", "banner_orange"),
            ("magenta", "banner_magenta"),
            ("light_blue", "banner_light_blue"),
            ("yellow", "banner_yellow"),
            ("lime", "banner_lime"),
            ("pink", "banner_pink"),
            ("gray", "banner_gray"),
            ("light_gray", "banner_light_gray"),
            ("cyan", "banner_cyan"),
            ("purple", "banner_purple"),
            ("blue", "banner_blue"),
            ("brown", "banner_brown"),
            ("green", "banner_green"),
            ("red", "banner_red"),
            ("black", "banner_black"),
        ] {
            let b = MapBanner { pos: [0, 0, 0], color: color.into(), name: None };
            assert_eq!(b.decoration_type_key(), expected);
        }
    }

    #[test]
    fn frame_marker_roundtrip() {
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        let frame = MapFrame { pos: [10, 64, 12], rotation: 0, entity_id: 7 };
        assert!(m.add_frame_marker(frame.clone()));
        assert_eq!(m.frame_markers.len(), 1);
        assert_eq!(m.decorations.len(), 1);
        assert_eq!(m.decorations[0].0, "frame-7");
        assert_eq!(m.decorations[0].1.type_key, "frame");
        // Block pos +0.5 → f=10.5 → clamp: (int)(10.5*2+0.5)=21; z: 12.5→25.
        assert_eq!((m.decorations[0].1.x, m.decorations[0].1.y), (21, 25));
        // No-op re-registration reports no change.
        assert!(!m.add_frame_marker(frame.clone()));
        // A different frame entity at the same position replaces the marker
        // and drops the old decoration key.
        let frame2 = MapFrame { pos: [10, 64, 12], rotation: 90, entity_id: 9 };
        assert!(m.add_frame_marker(frame2.clone()));
        assert_eq!(m.frame_markers.len(), 1);
        assert!(m.decorations.iter().all(|(k, _)| k == "frame-9"));
        // removedFromFrame mirrors MC: drop the decoration + marker.
        m.removed_from_frame([10, 64, 12], 9);
        assert!(m.frame_markers.is_empty());
        assert!(m.decorations.is_empty());
        // Out-of-map frames are dropped by add_decoration (no unlimited
        // tracking) — the marker itself is still recorded like MC's map.
        let far = MapFrame { pos: [1000, 64, 10], rotation: 0, entity_id: 11 };
        assert!(m.add_frame_marker(far.clone()));
        assert_eq!(m.frame_markers.len(), 1);
        assert!(m.decorations.is_empty());
    }

    #[test]
    fn remove_banner_at_matches_xz() {
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        let b = MapBanner { pos: [10, 64, 12], color: "red".into(), name: None };
        assert!(m.toggle_banner([10, 64, 12], Some(b)));
        assert!(m.remove_banner_at(10, 12));
        assert!(m.banner_markers.is_empty());
        assert!(m.decorations.is_empty());
        assert!(!m.remove_banner_at(10, 12));
    }

    #[test]
    fn nether_rotation_uses_game_time_jitter() {
        // dimension the_nether + game time → Java `i*i*34187121 + i*121 >> 15 & 15`.
        let m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:the_nether");
        let i = (12345i64 / 10) as i32;
        let expected = i
            .wrapping_mul(i)
            .wrapping_mul(34187121)
            .wrapping_add(i.wrapping_mul(121))
            >> 15
            & 15;
        assert_eq!(m.calculate_rotation(0.0, Some(12345)), expected as i8);
        // Non-nether ignores the jitter.
        let m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        assert_eq!(m.calculate_rotation(90.0, Some(12345)), 4);
    }

    #[test]
    fn exploration_map_detection() {
        let mut m = MapItemSavedData::create_fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        assert!(!m.is_exploration_map());
        m.add_decoration("banner_white", "b", 0.0, 0.0, 180.0, None, None);
        assert!(!m.is_exploration_map());
        m.add_decoration("mansion", "m", 0.0, 0.0, 180.0, None, None);
        assert!(m.is_exploration_map());
    }
}

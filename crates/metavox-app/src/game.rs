//! Game struct — owns the window, renderer, assets, and runs the main loop.
//!
//! Maps to `net.minecraft.client.Minecraft`.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use metavox_asset::model::{BakedBlockModel, FaceDirection, ModelResolver};
use metavox_asset::texture::{
    decode_png, first_frame, frame_at, parse_animation_mcmeta, AtlasRegion, SimpleAtlas,
};
use metavox_asset::AssetSystem;
use metavox_render::chunk::{is_opaque, snapshot_column_region, ChunkWorld, SectionMesh};
use metavox_render::frustum::Frustum;
use metavox_render::raycast;
use metavox_render::shared::SharedWorld;
use metavox_render::state_models::{synthetic_bed_model, synthetic_pot_model};
use metavox_render::Renderer;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowAttributes};

use crate::keybinds::GameKey;
use crate::mesh_worker::{worker_counts, CompiledMesh, MeshJob, MeshWorkerPool};
use crate::occlusion::SectionOcclusionGraph;
use crate::streamer::{ChunkStreamer, GeneratedColumn};
use crate::ui::{AppScreen, CreateWorldCtx, SelectWorldCtx};
use crate::world::{GameMode, WorldManager};

/// One animated atlas texture (MC `AnimatedTexture`): cycles frames at
/// 20 TPS and re-uploads the current frame into its fixed atlas region.
struct AnimatedAtlasTex {
    /// Atlas pixel position of the (single-frame) region.
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    /// RGBA data per frame, in mcmeta frame order.
    frames: Vec<Vec<u8>>,
    /// Ticks each frame stays visible (MC per-frame `frameTime`).
    frame_times: Vec<u32>,
    frame: usize,
    sub_tick: u32,
}

pub struct Game {
    window: Arc<Window>,
    renderer: Option<Renderer>,
    /// Per-section GPU meshes, keyed by section coordinate (origin >> 4).
    section_meshes: crate::fast_hash::FastMap<[i32; 3], SectionMesh>,
    /// Completed compiles waiting for GPU upload (bounded per frame).
    pending_uploads: std::collections::VecDeque<CompiledMesh>,
    /// Unloaded section meshes awaiting deferred GPU deallocation.
    mesh_garbage: Vec<SectionMesh>,
    /// Columns drained from the streamer but not yet integrated (world lock
    /// was busy); retried next frame.
    pending_cols: Vec<GeneratedColumn>,

    // Chunk data — kept alive for raycasting and mesh rebuilds
    shared_world: Option<Arc<RwLock<SharedWorld>>>,
    /// Resolved block models, shared (read-only) with the mesh worker threads.
    models: Arc<Vec<Option<BakedBlockModel>>>,
    /// Per-(block, state_data) model table (stairs, doors, beds, …), shared
    /// with the mesh worker threads. Takes precedence over `models`.
    state_models: Option<Arc<metavox_render::state_models::StateModelTable>>,
    /// Atlas UV regions, shared (read-only) with the mesh worker threads.
    atlas_uvs: Arc<HashMap<String, AtlasRegion>>,
    /// Animated atlas textures (MC AnimatedTexture set on the block atlas).
    animated_textures: Vec<AnimatedAtlasTex>,
    /// Accumulator advancing animated textures at 20 TPS.
    anim_tick_accum: f64,
    /// Grass colormap pixels (256×256 ARGB), shared with mesh workers.
    grass_pixels: Arc<Vec<u32>>,
    /// Foliage colormap pixels (256×256 ARGB), shared with mesh workers.
    foliage_pixels: Arc<Vec<u32>>,
    /// Feature/decoration tables (biome features, placed/configured features),
    /// loaded once from the vanilla worldgen data and shared with the chunk
    /// generation workers.
    decoration: Arc<metavox_worldgen::feature::features::DecorationData>,

    highlight_pos: Option<[i32; 3]>,

    // Input state
    cursor_captured: bool,
    keys: KeyState,
    /// MC `LocalPlayer.jumpTriggerTime`: counts down a 7-tick window after the
    /// first jump press; pressing jump again inside the window toggles
    /// Creative flight (double-tap space).
    jump_trigger_ticks: i32,
    /// Previous-frame jump state (edge detection for the double-tap window).
    prev_keys_up: bool,
    /// Last successfully-read loaded-chunk count for the F3 overlay. The
    /// world read lock can be held by the server/light worker; falling back
    /// to 0 made the F3 "Chunks" number flicker between the real value and 0
    /// every frame the lock was busy.
    debug_loaded_chunks: usize,

    // UI
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: Option<egui_wgpu::Renderer>,
    screen: AppScreen,

    // World management
    world_manager: WorldManager,
    world_list: Vec<crate::world::LevelSummary>,
    select_ctx: SelectWorldCtx,
    create_ctx: CreateWorldCtx,

    // Track previous screen for transitions
    prev_screen: AppScreen,

    // Currently loaded world dir (empty if test/temp world)
    current_world_dir: Option<String>,
    /// Debug: auto-create a world at startup (METAVOX_AUTOSTART=1).
    auto_start_requested: bool,
    /// Debug auto-start active (skip the death check so the benchmark can run).
    debug_autostart: bool,
    camera_drift: f64,
    edit_timer: f32,
    /// Background light worker (MC computes light on the server thread).
    light_worker: Option<crate::light_worker::LightWorker>,
    /// Background mesh feeder (clones snapshots + submits jobs off-thread).
    mesh_feeder: Option<crate::mesh_feeder::MeshFeeder>,
    /// Frame-timing accumulators (METAVOX_FRAME_TIMING=1).
    _ft_frame: u32,
    _ft_stream_calls: u64,
    _ft_stream_calls_total: u64,
    _ft_step_calls: u64,
    _ft_us_count: u64,
    _ft_ready_checks: u64,
    _ft_us_integrate_sum: f64,
    _ft_us_upload_sum: f64,
    _ft_us_total_sum: f64,
    _ft_up_total: f64,
    _ft_up_count: u64,
    _ft_draw_sum: f64,
    _ft_ent_sum: f64,
    _ft_sim_sum: f64,
    _ft_vis_count: usize,
    smart_cull_block: Option<[i32; 3]>,
    smart_cull_value: bool,
    _ft_drawn_count: usize,
    _ft_present_sum: f64,
    _ft_stream_cols: u64,
    _ft_stream_sum: f64,
    _ft_occl_sum: f64,
    _ft_frame_sum: f64,

    // Seed of the loaded world (drives on-demand chunk generation).
    seed: Option<u64>,

    // Progressive chunk streaming (generation worker + mesh queue).
    streamer: Option<ChunkStreamer>,

    // Off-thread section mesh compilation (MC's SectionRenderDispatcher model).
    mesh_pool: Option<MeshWorkerPool>,
    /// Compile jobs submitted to `mesh_pool` whose results have not been
    /// drained yet (bounds snapshot memory; MC bounds by buffer-pool size).
    mesh_inflight: usize,

    // Write-behind async chunk saving (MC's IOWorker) — keeps disk I/O off the
    // render thread so unloading columns doesn't stutter movement.
    io_worker: Option<crate::io_worker::ChunkIoWorker>,

    // Section-graph occlusion culling (caches the visible-section set per frame).
    occlusion: SectionOcclusionGraph,

    // Entity system — player, mobs, items.
    entity_world: crate::entity::EntityWorld,
    /// The player entity ID, set when a world is loaded.
    player_entity: Option<metavox_entity::Entity>,

    /// Server connection (local integrated or remote LAN) owning the world.
    server: Option<Box<dyn crate::server::ServerBackend>>,
    /// Latest snapshot read from the server (refreshed each frame).
    cached_snapshot: crate::server::ClientSnapshot,

    /// MC `SignRenderer` text pass: glyph-sheet GPU atlas
    /// (`textures/font/ascii.png` — a 16×16 grid of 8×8 px glyphs) and the
    /// per-char UVs into it. `None` until the world initializes.
    sign_glyphs: Option<metavox_render::texture::GpuAtlas>,
    glyph_uvs: [[f32; 4]; 256],
    /// Sign text pipeline (per-frame dynamic glyph quads, like the block
    /// highlight's dynamic draw path). `None` until the world initializes.
    sign_text: Option<metavox_render::entity::SignTextPipeline>,
    /// Animated-block pipeline (MC `LevelRenderer` piston animation + door/
    /// trapdoor swing): per-frame dynamic box quads with the block atlas.
    /// `None` until the world initializes.
    anim_blocks: Option<metavox_render::entity::AnimBlockPipeline>,
    /// Cached block ids of `oak_sign` / `oak_hanging_sign` (200/201) —
    /// the client reads the block state at each sign to get its board yaw.
    sign_stand_id: u16,
    sign_hang_id: u16,
    /// Block registry (MC `BuiltInRegistries.BLOCK`) — the client needs
    /// names for animated-block texture lookups and state bits.
    block_registry: metavox_core::registry::BlockRegistry,
    /// Whether the local singleplayer game is currently open to LAN.
    lan_published: bool,
    /// Persistent state for the "Open to LAN" screen.
    share_to_lan_ctx: crate::ui::ShareToLanCtx,

    /// Shared list populated by the LAN detector thread (MC `LanServerList`).
    mp_server_list: std::sync::Arc<crate::net::lan::LanServerList>,
    /// Running LAN detector thread (alive while on the Multiplayer screen).
    mp_detector: Option<crate::net::lan::LanThread>,
    /// Discovered LAN servers cached for display.
    mp_servers: Vec<crate::ui::MpServerEntry>,
    /// Persistent state for the multiplayer screen.
    mp_ctx: crate::ui::MpCtx,

    // Remote-world rendering (a remote connection has no ChunkStreamer; these
    // track the authoritative columns received from the server). Mirrors MC's
    // ClientChunkCache + SectionRenderDispatcher bookkeeping.
    /// Applied chunk generation per (cx, cz) — detects new/replaced columns.
    remote_applied: HashMap<(i32, i32), u64>,
    /// Mesh version per section, bumped on each enqueue (staleness check).
    remote_versions: HashMap<[i32; 3], u64>,
    /// Sections queued for (re-)meshing from remote chunk updates.
    remote_mesh_queue: Vec<[i32; 3]>,

    // In-progress world generation / loading (drives the Loading screen)
    loading: Option<LoadingState>,
    /// Preloaded column coords, held between begin_start_world and finish_start_world.
    pending_preloaded: Option<Vec<(i32, i32)>>,
    /// Generation worker count, held between begin and finish.
    pending_gen_workers: Option<usize>,

    // Day/night cycle: time in ticks (0..24000), advances 20 ticks/sec.
    day_time: f64,
    timeline: metavox_worldgen::timeline::DayTimeline,
    /// Main-thread generator for biome resolution (fog/sky color).
    main_gen: Option<metavox_worldgen::OverworldGenerator>,

    // Weather state (read from server snapshot each frame).
    raining: bool,
    thundering: bool,

    // Item registry for block placement.
    item_registry: metavox_core::item::ItemRegistry,
    /// MC-style inventory item icons (vanilla textures, one atlas).
    item_icons: Option<crate::item_icons::ItemIcons>,
    /// Vanilla creative mode tabs (1.21.11 definitions).
    creative_tabs: crate::creative_tabs::CreativeTabs,
    /// MC GUI sprites (container/creative backgrounds, tabs, scroller).
    gui_tex: Option<crate::gui_tex::GuiTex>,
    /// Last applied egui zoom factor (MC GuiScale). Written only when the
    /// framebuffer size actually changes, so per-frame displayscale/pixels-
    /// per-point jitter cannot flip the UI size every frame.
    gui_zoom: f32,


    // Inventory container state (opened with E key).
    inventory_container: Option<crate::container::PlayerContainer>,

    // Current game mode (affects block placement consumption).
    game_mode: GameMode,

    // Mob spawning data (loaded from vanilla biome JSONs, shared with server).
    mob_spawn_data: Option<Arc<metavox_worldgen::mob_spawn::MobSpawnData>>,

    // Archaeology loot tables (loaded from vanilla `loot_table/archaeology`,
    // shared with server; suspicious blocks roll them on placement).
    archaeology_loot: Option<Arc<metavox_worldgen::loot::LootTableData>>,

    // Game options (FOV, render distance, etc.).
    options: crate::options::Options,
    options_ctx: crate::ui::OptionsCtx,

    // Debug key state (F3 modifier).
    debug_key_held: bool,
    /// Whether the F3 debug overlay is shown.
    debug_overlay: bool,
    /// Previous game mode (for F3+N spectator toggle).
    previous_game_mode: GameMode,

    /// Timestamp of the previous frame, for computing delta time.
    last_frame_time: Option<std::time::Instant>,
    /// Delta time of the most recent frame (seconds).
    frame_dt: f64,

    /// Frames counted since the last FPS measurement.
    fps_frames: u32,
    /// Accumulated time for the FPS measurement window (seconds).
    fps_time: f64,
    /// Most recently measured frames per second.
    fps: u32,

    /// Camera perspective (F5 cycles: FirstPerson → ThirdBack → ThirdFront).
    camera_type: CameraType,

    // Chat/command input overlay.
    chat_open: bool,
    chat_input: String,
    chat_log: Vec<(String, std::time::Instant)>,
    /// Active subtitles (MC `Gui` subtitle list): (text, remaining seconds).
    subtitles: Vec<(String, f32)>,
    /// Client telemetry recorder (MC `TelemetryManager` — local-only logging).
    telemetry: crate::telemetry::Telemetry,
    /// Create-world game rule presets ([keepInventory, doDaylightCycle,
    /// doMobSpawning, doWeatherCycle]) applied when the server starts.
    pending_world_rules: Option<[bool; 4]>,
    rain_seed: u64,
    rain_uv: [f32; 4],
    #[allow(dead_code)]
    flame_uv: [f32; 4],
    #[allow(dead_code)]
    crit_uv: [f32; 4],
    #[allow(dead_code)]
    heart_uv: [f32; 4],
    splash_uv: [f32; 4],
    #[allow(dead_code)]
    smoke_frames: Vec<[f32; 4]>,
    /// MC `ParticleEngine` EXPLOSION sprites (explosion_0..15).
    explosion_frames: Vec<[f32; 4]>,
    /// RNG for MC `RandomSource`-driven explosion debris particles.
    particle_seed: u64,
    /// MC particle sprite sets for the Phase 6 particle kinds.
    lava_uv: [f32; 4],
    note_uv: [f32; 4],
    angry_uv: [f32; 4],
    glint_uv: [f32; 4],
    bubble_uv: [f32; 4],
    drip_hang_uv: [f32; 4],
    drip_fall_uv: [f32; 4],
    drip_land_uv: [f32; 4],
    splash_frames: Vec<[f32; 4]>,
    glitter_frames: Vec<[f32; 4]>,
    sweep_frames: Vec<[f32; 4]>,
    spark_frames: Vec<[f32; 4]>,
    effect_frames: Vec<[f32; 4]>,
    spell_frames: Vec<[f32; 4]>,
    sga_frames: Vec<[f32; 4]>,
    big_smoke_frames: Vec<[f32; 4]>,
    /// MC `getParticleIcon` UV per block ID (TerrainParticle source).
    block_particle_uv: Vec<[f32; 4]>,
    /// Nether portal block sprite — Gui.renderPortalOverlay uses the portal
    /// block's particle icon tinted white.
    nether_portal_uv: [f32; 4],

    // MC ScreenEffectRenderer / Gui overlays.
    fire_uv: [f32; 4],
    underwater_tex: Option<metavox_render::screen_effect::ScreenEffectTexture>,
    vignette_tex: Option<metavox_render::screen_effect::ScreenEffectTexture>,
    nausea_tex: Option<metavox_render::screen_effect::ScreenEffectTexture>,
    pumpkin_tex: Option<metavox_render::screen_effect::ScreenEffectTexture>,
    spyglass_tex: Option<metavox_render::screen_effect::ScreenEffectTexture>,
    powder_snow_tex: Option<metavox_render::screen_effect::ScreenEffectTexture>,
    /// MC Gui.vignetteBrightness (lerped 0.01/frame toward 1 - brightness).
    vignette_brightness: f32,
    /// MC GameRenderer spinningEffectTime/Speed (nausea/portal warp).
    spinning_time: f32,
    spinning_speed: f32,
    /// MC LocalPlayer.portalEffectIntensity (lerped ±0.1/tick toward
    /// in-portal ? 1 : 0), drives the warp and the portal overlay.
    portal_intensity: f32,

    // Audio engine (MC SoundEngine).
    audio: Option<metavox_audio::AudioEngine>,
    rain_loop: Option<metavox_audio::engine::LoopingHandle>,

    // MC dynamic FOV (sprint/fly lerp).
    fov_modifier: f32,

    // MC view bobbing state (ClientAvatarState walkDist/bob).
    walk_dist: f32,
    bob_amount: f32,
    step_accum: f32,
    /// Last interpolated player position used to measure per-frame movement.
    last_player_xz: Option<(f32, f32)>,
    /// MC bobHurt/bobView camera-space matrix for this frame — shared with
    /// the hand pass (MC renders hands through the same transform).
    hand_view_extra: glam::Mat4,

    // Damage detection for sound + tilt.
    prev_health: f32,
    /// MC `hurtTime` countdown in seconds (`hurtDuration` = 10 ticks = 0.5 s).
    hurt_time: f32,

    // First-person arm swing progress [0,1], rising over 6 ticks (MC
    // `swingTime`/default swing duration) while `swinging`.
    swing_time: f32,
    swinging: bool,
    /// MC `ItemInHandRenderer.itemUsed` edge: previous frame had an active use.
    was_using_item: bool,
    /// MC LivingEntity `xBob`/`yBob` smoothed view orientation (metavox
    /// sign convention: pitch up-positive, yaw = 180 - yRot).
    smooth_pitch: f32,
    smooth_yaw: f32,
    /// Use button currently held down (MC release detection for bows/shields).
    use_key_held: bool,

    // MC `ServerPlayer.changeDimension` / `Level.resetTimeAndWeather`
    // transition: remaining ticks of the 1-second (20 tick) black fade shown
    // whenever the server's `in_end` flag flips (end portal / gateway
    // teleports). 0 = no transition in progress.
    dimension_transition_ticks: u32,
    /// Client's last-seen `in_end` value — the edge that starts the fade.
    prev_in_end: bool,

    // MC ItemInHandRenderer equip/swap animation state.
    held_main_id: Option<metavox_core::item::ItemId>,
    held_off_id: Option<metavox_core::item::ItemId>,
    main_hand_height: f32,
    o_main_hand_height: f32,
    off_hand_height: f32,
    o_off_hand_height: f32,

    // Music scheduler (MC MusicManager).
    music_delay: u32,

    // Data pack resource manager (MC ReloadableResourceManager equivalent).
    resource_manager: Option<std::sync::Arc<metavox_data::ResourceManager>>,

    // Enchantment registry + item tags (MC EnchantmentManager / TagManager) —
    // shared with the server for loot `enchant_with_levels`.
    enchant_registry: metavox_core::enchant::EnchantmentRegistry,
    item_tags: metavox_core::tags::TagRegistry,

    // Crafting & smelting (MC RecipeManager + containers).
    recipe_manager: metavox_core::recipe::RecipeManager,
    crafting_state: crate::crafting_ui::CraftingState,
    furnace_state: crate::furnace::FurnaceState,
    merchant_state: Option<crate::ui::MerchantState>,
    grindstone_state: crate::ui::GrindstoneState,
    stonecutter_state: crate::ui::StonecutterState,
    loom_state: crate::ui::LoomState,
    enchant_state: crate::ui::EnchantState,
    brewing_state: crate::ui::BrewingState,
    beacon_state: crate::ui::BeaconState,
    horse_ui_state: Option<crate::ui::HorseUiState>,
    block_container_ui: Option<crate::ui::BlockContainerUi>,
    creative_state: crate::ui::CreativeState,
    anvil_state: crate::ui::AnvilState,
    map_state: crate::ui::MapState,
    smithing_state: crate::ui::SmithingState,
    crafter_ui_state: crate::ui::CrafterUiState,

    // Book screens (MC BookEditScreen / BookViewScreen / LecternScreen).
    book_edit_state: crate::book_ui::BookEditState,
    book_view_state: crate::book_ui::BookViewState,
    // Sign editor (MC SignEditScreen / HangingSignEditScreen) — opened
    // from `snapshot.sign_edit` when the server pushes a sign edit.
    sign_edit_state: Option<crate::ui::SignEditState>,
    // Command block editor (MC `CommandBlockEditScreen`) — opened from
    // `snapshot.command_block_edit` when the server pushes a command block.
    command_block_edit_state: Option<crate::ui::CommandBlockEditState>,
    // Structure block editor (MC `StructureBlockEditScreen`) — opened from
    // `snapshot.structure_edit`.
    structure_edit_state: Option<crate::ui::StructureEditState>,
    // Jigsaw block editor (MC `JigsawBlockEditScreen`) — opened from
    // `snapshot.jigsaw_edit`.
    jigsaw_edit_state: Option<crate::ui::JigsawEditState>,

    // Advancement system (MC PlayerAdvancements).
    advancement_manager: metavox_core::advancement::AdvancementManager,
    player_advancements: metavox_core::advancement::PlayerAdvancements,
    advancement_toasts: Vec<crate::advancement_ui::AdvancementToast>,
    /// MC `SystemToast` queue (e.g. "Local Game Hosted").
    system_toasts: Vec<crate::advancement_ui::SystemToast>,
    /// MC `RecipeToast` queue (new recipes unlocked).
    recipe_toasts: Vec<crate::advancement_ui::RecipeToast>,
    /// MC `NowPlayingToast` queue (music track started).
    now_playing_toasts: Vec<crate::advancement_ui::NowPlayingToast>,
    /// MC `Tutorial` state machine + its toasts.
    tutorial: crate::tutorial::Tutorial,
    tutorial_toasts: Vec<crate::advancement_ui::TutorialToast>,
    /// Client-side recipe unlock tracking (MC `PlayerRecipeBook`).
    recipe_book: crate::recipe_book::RecipeBook,
    /// Recipe-book overlay toggle in the inventory/crafting screens.
    recipe_book_open: bool,
    /// Tutorial movement/look signals: previous frame's position + camera.
    tutorial_prev_pos: Option<[f64; 3]>,
    tutorial_prev_yaw: Option<f32>,
    tutorial_prev_pitch: Option<f32>,
    advancement_tab: Option<String>,
    /// Statistics screen tab (0 = General, 1-8 = stat types).
    stats_tab: usize,
}

#[derive(Default)]
struct KeyState {
    forward: bool,
    backward: bool,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    sprint: bool,
    /// MC `options.toggleSprint`: latch set by a single sprint-key press.
    sprint_toggled: bool,
    /// Previous-frame sprint key state (edge detection for the toggle latch).
    prev_sprint_key: bool,
}

/// MC's CameraType — cycles with F5.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CameraType {
    FirstPerson,
    ThirdPersonBack,
    ThirdPersonFront,
}

impl CameraType {
    fn cycle(self) -> Self {
        match self {
            Self::FirstPerson => Self::ThirdPersonBack,
            Self::ThirdPersonBack => Self::ThirdPersonFront,
            Self::ThirdPersonFront => Self::FirstPerson,
        }
    }

    fn is_first_person(self) -> bool {
        matches!(self, Self::FirstPerson)
    }
}

/// What kind of world load is in progress.
enum LoadKind {
    /// Freshly created world — needs `create_world` + save on completion.
    Create { name: String, seed: u64 },
    /// Existing world being regenerated — just save on completion.
    Load { dir: String },
    /// World already loaded from disk — only the mesh needs building.
    Ready { dir: String },
}

/// Radius around spawn that must be meshed before entering the game.
const MIN_PLAY_RADIUS: i32 = 1;

/// Sections to submit per frame when the mesh pool is idle. MC has no
/// per-frame compile cap — `SectionRenderDispatcher` enqueues every dirty
/// section and the `SectionBufferBuilderPool` (sized to the CPU count) bounds
/// concurrency — so we keep the pool saturated by submitting up to
/// `worker_count × IN_FLIGHT_PER_WORKER` jobs that are not yet compiled.
///
/// Jobs are grouped by column: one shared `snapshot_column_region` clone (a
/// 3×3-column region with empty+lightless sections skipped) covers every
/// section of a column, and empty (all-air) sections are skipped entirely, so
/// the cap bounds in-flight snapshot memory well below the old per-section
/// ~450 KB-per-job figure (≈20 MB on a 6-8 core machine) while keeping the
/// main thread's per-frame clone + GPU upload work — the render-thread cost MC
/// pays per compiled section — under a frame.
const IN_FLIGHT_PER_WORKER: usize = 8;

/// Max section-mesh uploads per frame — a worker backlog must not stall the
/// frame (MC spreads `uploadAllPendingUploads` across the frame too).
const UPLOAD_BUDGET_PER_FRAME: usize = 24;

/// Sub-phases within the Loading screen.
enum LoadPhase {
    /// Background thread is running find_spawn_position.
    FindingSpawn {
        rx: std::sync::mpsc::Receiver<(f64, f64, f64)>,
    },
    /// Background thread is reading region files.
    LoadingFromDisk {
        rx: std::sync::mpsc::Receiver<Option<ChunkWorld>>,
        seed: u64,
        dir: String,
    },
    /// Streamer active, waiting for spawn-area chunks to mesh.
    Streaming { spawn_center: (i32, i32) },
}

/// Events delivered from background threads to step_loading().
enum PhaseEvent {
    SpawnFound((f64, f64, f64)),
    DiskLoaded(Option<ChunkWorld>, u64, String),
}

/// Tracks the in-progress initial load (drives the Loading screen).
struct LoadingState {
    kind: LoadKind,
    phase: LoadPhase,
    max_progress: f32,
}

impl LoadingState {
    /// Build the UI context for the loading screen.
    fn ctx(&mut self, streamer: Option<&ChunkStreamer>) -> crate::ui::LoadingCtx {
        match &self.phase {
            LoadPhase::FindingSpawn { .. } => crate::ui::LoadingCtx {
                title: "Building terrain".to_string(),
                progress: 0.0,
                detail: "Finding spawn position...".to_string(),
            },
            LoadPhase::LoadingFromDisk { .. } => crate::ui::LoadingCtx {
                title: "Loading world".to_string(),
                progress: 0.0,
                detail: "Reading region files...".to_string(),
            },
            LoadPhase::Streaming { spawn_center } => {
                let (done, total) = streamer
                    .map(|s| s.progress(*spawn_center, MIN_PLAY_RADIUS))
                    .unwrap_or((0, 1));
                let progress = if total == 0 { 1.0 } else { done as f32 / total as f32 };
                self.max_progress = self.max_progress.max(progress);
                let (title, detail) = match &self.kind {
                    LoadKind::Ready { .. } => (
                        "Loading world".to_string(),
                        "Preparing chunks...".to_string(),
                    ),
                    _ => (
                        "Building terrain".to_string(),
                        format!("Preparing spawn area {} / {}", done, total),
                    ),
                };
                crate::ui::LoadingCtx { title, progress: self.max_progress, detail }
            }
        }
    }
}

/// Close a container screen: write the container back into the player
    /// Close a container screen: write the container back into the player
/// inventory, then return the cursor stack to the inventory (MC
/// `AbstractContainerMenu.removed` → `dropOrPlaceInInventory`). The server
/// receives the full inventory snapshot. A free function so close paths can
/// pass the container alongside disjoint `self` field borrows.
fn write_back_inventory(
    container: &mut crate::container::PlayerContainer,
    cached_inventory: &metavox_entity::PlayerInventory,
    server: Option<&dyn crate::server::ServerBackend>,
) {
    let mut inv = cached_inventory.clone();
    container.to_inventory(&mut inv);
    let carried = container.container.on_close();
    if !carried.is_empty() {
        inv.add_item(carried);
    }
    if let Some(server) = server {
        server.send(crate::server::ServerCommand::SetInventory(inv));
    }
}

/// Return a container's carried (cursor) stack to the player inventory and
/// sync it to the server — used by the Q key and the outside-slot click (MC
/// `AbstractContainerScreen` slotId -999). The engine has no screen-level
/// item-entity spawn, so items return to the inventory instead of the world.
/// A free function so screen closures can pass disjoint `self` field borrows.
fn return_carried_to_inventory(
    container: &mut crate::container::Container,
    cached_inventory: &metavox_entity::PlayerInventory,
    server: Option<&dyn crate::server::ServerBackend>,
) {
    if container.carried.is_empty() {
        return;
    }
    let mut inv = cached_inventory.clone();
    let carried = std::mem::take(&mut container.carried);
    let leftover = inv.add_item(carried);
    if !leftover.is_empty() {
        // Inventory full — leave the remainder on the cursor.
        container.carried = leftover;
    }
    if let Some(server) = server {
        server.send(crate::server::ServerCommand::SetInventory(inv));
    }
}

/// Close an open block container screen (MC `AbstractContainerMenu.removed`):
/// return the cursor stack to the player inventory, write the player region
/// back (`SetInventory`), and persist the container region
/// (`SetBlockContainer`). A free function so the egui closure can pass
/// disjoint `self` field borrows.
fn close_block_container(
    ui_state: &mut crate::ui::BlockContainerUi,
    cached_inventory: &metavox_entity::PlayerInventory,
    server: Option<&dyn crate::server::ServerBackend>,
) {
    let n = crate::ui::BlockContainerUi::container_slots(&ui_state.kind);
    // Player inventory from the cached copy + the screen's player region
    // (MC's menu slots *are* the player inventory; the engine copies).
    let mut inv = cached_inventory.clone();
    for i in 0..27 {
        inv.set(9 + i, ui_state.container.slots[ui_state.player_start() + i].item.clone());
    }
    for i in 0..9 {
        inv.set(i, ui_state.container.slots[ui_state.hotbar_start() + i].item.clone());
    }
    // MC `dropOrPlaceInInventory`: the cursor stack goes back into the
    // inventory (or, when full, into an empty container slot so nothing is
    // lost — the engine has no screen-level item-entity spawn).
    let carried = std::mem::take(&mut ui_state.container.carried);
    if !carried.is_empty() {
        let leftover = inv.add_item(carried);
        if !leftover.is_empty() {
            if let Some(empty) = ui_state.container.slots[0..n]
                .iter()
                .position(|s| s.item.is_empty())
            {
                ui_state.container.slots[empty].item = leftover;
            }
        }
    }
    if let Some(server) = server {
        server.send(crate::server::ServerCommand::SetInventory(inv));
        let slots: Vec<_> = ui_state.container.slots[0..n]
            .iter()
            .map(|s| s.item.clone())
            .collect();
        server.send(crate::server::ServerCommand::SetBlockContainer {
            pos: ui_state.pos,
            slots,
        });
    }
}

/// Mirror the server-authoritative menu into a screen container (MC
/// `ClientPacketListener.initializeContents` / `handleContainerSetSlot`).
/// `pos` selects a block menu by position; `None` selects the inventory menu.
fn mirror_server_menu(
    container: &mut crate::container::Container,
    menu: Option<&crate::server::ContainerMenuSnapshot>,
    pos: Option<[i32; 3]>,
) {
    let Some(menu) = menu else { return };
    let matches = match pos {
        Some(p) => menu.pos == Some(p),
        None => menu.kind == "inventory",
    };
    if !matches {
        return;
    }
    container.menu_id = menu.id;
    container.mirror_menu(menu.state_id, &menu.slots, &menu.carried);
}

/// Forward this frame's locally-applied clicks to the server menu (MC
/// `MultiPlayerGameMode.handleInventoryMouseClick` — the local apply is the
/// optimistic prediction; the server is authoritative).
fn forward_pending_clicks(
    container: &mut crate::container::Container,
    server: Option<&dyn crate::server::ServerBackend>,
) {
    if container.pending_clicks.is_empty() {
        return;
    }
    let menu_id = container.menu_id;
    let state_id = container.state_id;
    let clicks: Vec<_> = container.pending_clicks.drain(..).collect();
    if let Some(server) = server {
        for c in clicks {
            server.send(crate::server::ServerCommand::ContainerClick {
                menu_id,
                state_id,
                slot: c.slot as i16,
                button: c.button as i8,
                click_type: c.click_type.to_u8(),
            });
        }
    }
}

impl Game {
    fn new(window: Arc<Window>) -> Self {
        let egui_ctx = egui::Context::default();
        let viewport_id = egui_ctx.viewport_id();
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            viewport_id,
            &window,
            None,
            None,
            None,
        );

        let world_manager = WorldManager::new();
        let world_list = world_manager.list_worlds();

        // Build select screen context
        let world_names: Vec<String> = world_list.iter().map(|w| w.name.clone()).collect();
        let world_last_played: Vec<String> = world_list
            .iter()
            .map(|w| format_last_played(w.last_played))
            .collect();

        let mut game = Self {
            window,
            renderer: None,
            section_meshes: crate::fast_hash::FastMap::default(),
            pending_uploads: std::collections::VecDeque::new(),
            mesh_garbage: Vec::new(),
            pending_cols: Vec::new(),
            shared_world: None,
            models: Arc::new(Vec::new()),
            state_models: None,
            atlas_uvs: Arc::new(HashMap::new()),
            animated_textures: Vec::new(),
            anim_tick_accum: 0.0,
            grass_pixels: Arc::new(vec![0u32; 65536]),
            foliage_pixels: Arc::new(vec![0u32; 65536]),
            decoration: Arc::new(metavox_worldgen::feature::features::DecorationData {
                configured: Vec::new(),
                placed: Vec::new(),
                biome_features: HashMap::new(),
                features_per_step: Vec::new(),
            }),
            highlight_pos: None,
            cursor_captured: false,
            keys: KeyState::default(),
            jump_trigger_ticks: 0,
            prev_keys_up: false,
            debug_loaded_chunks: 0,
            egui_ctx,
            egui_state,
            egui_renderer: None,
            auto_start_requested: false,
            debug_autostart: false,
            camera_drift: 0.0,
            edit_timer: 0.0,
            mesh_feeder: None,
            light_worker: None,
            _ft_frame: 0,
            _ft_stream_calls: 0,
            _ft_stream_calls_total: 0,
            _ft_step_calls: 0,
            _ft_us_count: 0,
            _ft_ready_checks: 0,
            _ft_us_integrate_sum: 0.0,
            _ft_us_upload_sum: 0.0,
            _ft_us_total_sum: 0.0,
            _ft_up_total: 0.0,
            _ft_up_count: 0,
            _ft_draw_sum: 0.0,
            _ft_ent_sum: 0.0,
            _ft_sim_sum: 0.0,
            _ft_vis_count: 0,
            smart_cull_block: None,
            smart_cull_value: true,
            _ft_drawn_count: 0,
            _ft_present_sum: 0.0,
            _ft_stream_cols: 0,
            _ft_stream_sum: 0.0,
            _ft_occl_sum: 0.0,
            _ft_frame_sum: 0.0,
            screen: AppScreen::Title,
            world_manager,
            world_list,
            select_ctx: SelectWorldCtx {
                search_query: String::new(),
                selected_index: None,
                world_names,
                world_last_played,
                world_seeds: Vec::new(),
                world_dirs: Vec::new(),
                confirm_delete: None,
                edit_target: None,
                edit_name: String::new(),
                rename_requested: None,
                delete_confirmed: None,
                recreate: None,
                open_folder: None,
                error: String::new(),
            },
            create_ctx: CreateWorldCtx::default(),
            prev_screen: AppScreen::Title,
            current_world_dir: None,
            seed: None,
            streamer: None,
            mesh_pool: None,
            mesh_inflight: 0,
            io_worker: None,
            occlusion: SectionOcclusionGraph::new(),
            entity_world: crate::entity::EntityWorld::new(),
            player_entity: None,
            server: None,
            cached_snapshot: crate::server::ClientSnapshot::default(),
            sign_glyphs: None,
            glyph_uvs: [[0.0; 4]; 256],
            sign_text: None,
            anim_blocks: None,
            sign_stand_id: 0,
            sign_hang_id: 0,
            lan_published: false,
            share_to_lan_ctx: crate::ui::ShareToLanCtx::default(),
            mp_server_list: std::sync::Arc::new(crate::net::lan::LanServerList::new()),
            mp_detector: None,
            mp_servers: Vec::new(),
            mp_ctx: crate::ui::MpCtx::default(),
            remote_applied: HashMap::new(),
            remote_versions: HashMap::new(),
            remote_mesh_queue: Vec::new(),
            loading: None,
            pending_preloaded: None,
            pending_gen_workers: None,
            day_time: 6000.0,
            timeline: metavox_worldgen::timeline::DayTimeline::new(),
            main_gen: None,
            raining: false,
            thundering: false,
            item_registry: metavox_core::item::ItemRegistry::new(),
            item_icons: None,
            creative_tabs: crate::creative_tabs::CreativeTabs::load(),
            gui_tex: None,
            gui_zoom: 1.0,
            block_registry: metavox_core::registry::BlockRegistry::new(),
            inventory_container: None,
            game_mode: GameMode::Survival,
            mob_spawn_data: None,
            archaeology_loot: None,
            options: crate::options::Options::load(&crate::world::game_dir()),
            // NOTE: `apply_fullscreen` is invoked from `init()` once the
            // window is fully constructed; `Options::load` runs in `new`
            // before the window handle is stored.
            options_ctx: crate::ui::OptionsCtx::default(),
            debug_key_held: false,
            debug_overlay: false,
            previous_game_mode: GameMode::Survival,
            last_frame_time: None,
            frame_dt: 0.0,
            fps_frames: 0,
            fps_time: 0.0,
            fps: 0,
            camera_type: CameraType::FirstPerson,
            chat_open: false,
            chat_input: String::new(),
            chat_log: Vec::new(),
            rain_seed: 42,
            rain_uv: [0.0, 0.0, 1.0, 1.0],
            flame_uv: [0.0, 0.0, 1.0, 1.0],
            crit_uv: [0.0, 0.0, 1.0, 1.0],
            heart_uv: [0.0, 0.0, 1.0, 1.0],
            splash_uv: [0.0, 0.0, 1.0, 1.0],
            smoke_frames: Vec::new(),
            explosion_frames: Vec::new(),
            particle_seed: 0x9E3779B97F4A7C15,
            lava_uv: [0.0, 0.0, 1.0, 1.0],
            note_uv: [0.0, 0.0, 1.0, 1.0],
            angry_uv: [0.0, 0.0, 1.0, 1.0],
            glint_uv: [0.0, 0.0, 1.0, 1.0],
            bubble_uv: [0.0, 0.0, 1.0, 1.0],
            drip_hang_uv: [0.0, 0.0, 1.0, 1.0],
            drip_fall_uv: [0.0, 0.0, 1.0, 1.0],
            drip_land_uv: [0.0, 0.0, 1.0, 1.0],
            splash_frames: Vec::new(),
            glitter_frames: Vec::new(),
            sweep_frames: Vec::new(),
            spark_frames: Vec::new(),
            effect_frames: Vec::new(),
            spell_frames: Vec::new(),
            sga_frames: Vec::new(),
            big_smoke_frames: Vec::new(),
            block_particle_uv: Vec::new(),
            nether_portal_uv: [0.0, 0.0, 1.0, 1.0],
            fire_uv: [0.0, 0.0, 1.0, 1.0],
            underwater_tex: None,
            vignette_tex: None,
            nausea_tex: None,
            pumpkin_tex: None,
            spyglass_tex: None,
            powder_snow_tex: None,
            vignette_brightness: 0.0,
            spinning_time: 0.0,
            spinning_speed: 0.0,
            portal_intensity: 0.0,
            audio: metavox_audio::AudioEngine::new(),
            rain_loop: None,
            fov_modifier: 1.0,
            walk_dist: 0.0,
            bob_amount: 0.0,
            step_accum: 0.0,
            last_player_xz: None,
            hand_view_extra: glam::Mat4::IDENTITY,
            prev_health: 20.0,
            hurt_time: 0.0,
            swing_time: 0.0,
            swinging: false,
            was_using_item: false,
            smooth_pitch: 0.0,
            smooth_yaw: 0.0,
            use_key_held: false,
            dimension_transition_ticks: 0,
            prev_in_end: false,
            held_main_id: None,
            held_off_id: None,
            main_hand_height: 1.0,
            o_main_hand_height: 1.0,
            off_hand_height: 1.0,
            o_off_hand_height: 1.0,
            music_delay: 100,
            resource_manager: None,
            enchant_registry: metavox_core::enchant::EnchantmentRegistry::empty(),
            item_tags: metavox_core::tags::TagRegistry::empty(),
            recipe_manager: metavox_core::recipe::RecipeManager::empty(),
            crafting_state: crate::crafting_ui::CraftingState::default(),
            furnace_state: crate::furnace::FurnaceState::default(),
            merchant_state: None,
            grindstone_state: crate::ui::GrindstoneState::default(),
            stonecutter_state: crate::ui::StonecutterState::default(),
            loom_state: crate::ui::LoomState::default(),
            enchant_state: crate::ui::EnchantState::default(),
            brewing_state: crate::ui::BrewingState::default(),
            beacon_state: crate::ui::BeaconState::default(),
            horse_ui_state: None,
            block_container_ui: None,
            creative_state: crate::ui::CreativeState::default(),
            anvil_state: crate::ui::AnvilState::default(),
            map_state: crate::ui::MapState::default(),
            smithing_state: crate::ui::SmithingState::default(),
            crafter_ui_state: crate::ui::CrafterUiState::default(),
            book_edit_state: crate::book_ui::BookEditState::default(),
            book_view_state: crate::book_ui::BookViewState::default(),
            sign_edit_state: None,
            command_block_edit_state: None,
            structure_edit_state: None,
            jigsaw_edit_state: None,
            advancement_manager: metavox_core::advancement::AdvancementManager::empty(),
            player_advancements: metavox_core::advancement::PlayerAdvancements::default(),
            advancement_toasts: Vec::new(),
            system_toasts: Vec::new(),
            recipe_toasts: Vec::new(),
            now_playing_toasts: Vec::new(),
            tutorial: crate::tutorial::Tutorial::new(),
            tutorial_toasts: Vec::new(),
            recipe_book: crate::recipe_book::RecipeBook::new(),
            recipe_book_open: false,
            tutorial_prev_pos: None,
            tutorial_prev_yaw: None,
            tutorial_prev_pitch: None,
            advancement_tab: None,
            stats_tab: 0,
            subtitles: Vec::new(),
            telemetry: crate::telemetry::Telemetry::new(),
            pending_world_rules: None,
        };
        // MC `TelemetryManager`: "session_start" on client launch (with the
        // launcher version). Recorded locally — the engine never uploads.
        game.telemetry
            .record_prop("session_start", "launcher_version", env!("CARGO_PKG_VERSION"));
        game
    }

    fn init(&mut self) {
        // Apply the saved fullscreen option (winit window is live).
        self.apply_fullscreen();

        // Debug auto-start (METAVOX_AUTOSTART=1/`menu`/`create`): skip the
        // menu — load a world (1), open SelectWorld (menu), or create a fresh
        // random world (create), for headless FPS/UI profiling.
        if let Ok(mode) = std::env::var("METAVOX_AUTOSTART") {
            if mode == "1" || mode == "menu" || mode == "create" {
                self.auto_start_requested = true;
                self.debug_autostart = true;
            }
        }

        // Discover vanilla data root (MC VanillaPackResourcesBuilder equivalent).
        let root = match metavox_data::discover_vanilla_root() {
            Ok(r) => r,
            Err(e) => {
                tracing::error!("Failed to discover vanilla data root: {e}");
                return;
            }
        };

        let asset_dir = metavox_data::asset_dir_for(&root).to_string_lossy().to_string();
        let assets = match AssetSystem::from_dir(&asset_dir) {
            Ok(a) => a,
            Err(e) => {
                tracing::error!("Failed to load assets from {asset_dir}: {e}");
                return;
            }
        };

        tracing::info!("Loaded assets from {}", asset_dir);

        // Build ResourceManager (MC ReloadableResourceManager + MultiPackResourceManager).
        let repo = metavox_data::PackRepository::with_vanilla(root);
        let rm = std::sync::Arc::new(metavox_data::ResourceManager::from_repository(
            &repo,
            metavox_data::PackType::ServerData,
        ));
        self.resource_manager = Some(rm.clone());

        // Load tags then recipes (MC: TagManager loads before RecipeManager).
        let tags = metavox_core::tags::TagRegistry::from_resources(&rm);
        self.item_tags = tags.clone();
        self.enchant_registry = metavox_core::enchant::EnchantmentRegistry::from_resources(&rm);
        tracing::info!("Loaded {} enchantments", self.enchant_registry.len());
        self.recipe_manager = metavox_core::recipe::RecipeManager::from_resources(&rm, tags);
        tracing::info!("Loaded {} recipes", self.recipe_manager.recipes.len());

        self.advancement_manager = metavox_core::advancement::AdvancementManager::from_resources(&rm);
        tracing::info!("Loaded {} advancements", self.advancement_manager.advancements.len());

        // ── Full vanilla item set + MC-style inventory icons ──
        // Enumerate `assets/minecraft/items/*.json` (1.21.11 has one binding
        // file per item — a complete item-id list), register any id the
        // hand-maintained registry lacks, then bake the icon atlas.
        let mut vanilla_ids: Vec<String> = Vec::new();
        let items_dir = std::path::Path::new(&asset_dir).join("items");
        if let Ok(rd) = std::fs::read_dir(&items_dir) {
            for e in rd.flatten() {
                let fname = e.file_name().to_string_lossy().to_string();
                if let Some(stem) = fname.strip_suffix(".json") {
                    vanilla_ids.push(stem.to_string());
                }
            }
        }
        vanilla_ids.sort();
        let before = self.item_registry.item_ids().count();
        self.item_registry.register_vanilla_missing(&vanilla_ids);
        let after = self.item_registry.item_ids().count();
        tracing::info!(
            "Vanilla item set: {} ids ({}+{}), {} icons at {}",
            after,
            before,
            after - before,
            vanilla_ids.len(),
            asset_dir
        );
        let mut icons = crate::item_icons::ItemIcons::build(&assets, &vanilla_ids);
        icons.upload(&self.egui_ctx);
        tracing::info!(
            "item_icons: built {} icons, atlas {}x{}, handle={:?}",
            icons.icon_count(),
            icons.atlas_size()[0],
            icons.atlas_size()[1],
            icons.texture_id(),
        );
        self.item_icons = Some(icons);

        // ── MC GUI sprites (container backgrounds, creative tabs, scroller) ──
        let mut gui_named: Vec<(String, String)> = vec![
            ("container/inventory".to_string(), "textures/gui/container/inventory.png".to_string()),
            ("container/crafting_table".to_string(), "textures/gui/container/crafting_table.png".to_string()),
            ("container/generic_54".to_string(), "textures/gui/container/generic_54.png".to_string()),
            ("creative/tab_items".to_string(), "textures/gui/container/creative_inventory/tab_items.png".to_string()),
            ("creative/tab_item_search".to_string(), "textures/gui/container/creative_inventory/tab_item_search.png".to_string()),
            ("creative/tab_inventory".to_string(), "textures/gui/container/creative_inventory/tab_inventory.png".to_string()),
            ("creative/scroller".to_string(), "textures/gui/sprites/container/creative_inventory/scroller.png".to_string()),
            ("creative/scroller_disabled".to_string(), "textures/gui/sprites/container/creative_inventory/scroller_disabled.png".to_string()),
        ];
        for row in ["top", "bottom"] {
            for st in ["selected", "unselected"] {
                for n in 1..=7 {
                    gui_named.push((
                        format!("tabs/{row}_{st}_{n}"),
                        format!(
                            "textures/gui/sprites/container/creative_inventory/tab_{row}_{st}_{n}.png"
                        ),
                    ));
                }
            }
        }
        // Furnace family + other container backgrounds and progress sprites.
        for (name, path) in [
            ("container/furnace", "textures/gui/container/furnace.png"),
            ("container/blast_furnace", "textures/gui/container/blast_furnace.png"),
            ("container/smoker", "textures/gui/container/smoker.png"),
            ("container/anvil", "textures/gui/container/anvil.png"),
            ("container/grindstone", "textures/gui/container/grindstone.png"),
            ("container/stonecutter", "textures/gui/container/stonecutter.png"),
            ("container/loom", "textures/gui/container/loom.png"),
            ("container/enchanting_table", "textures/gui/container/enchanting_table.png"),
            ("container/brewing_stand", "textures/gui/container/brewing_stand.png"),
            ("container/beacon", "textures/gui/container/beacon.png"),
            ("container/cartography_table", "textures/gui/container/cartography_table.png"),
            ("container/smithing_table", "textures/gui/container/smithing_table.png"),
            ("container/crafter", "textures/gui/container/crafter.png"),
            ("container/villager", "textures/gui/container/villager.png"),
            ("container/hopper", "textures/gui/container/hopper.png"),
            ("container/dispenser", "textures/gui/container/dispenser.png"),
            ("container/horse", "textures/gui/container/horse.png"),
            ("furnace/lit_progress", "textures/gui/sprites/container/furnace/lit_progress.png"),
            ("furnace/burn_progress", "textures/gui/sprites/container/furnace/burn_progress.png"),
        ] {
            gui_named.push((name.to_string(), path.to_string()));
        }
        let gui_refs: Vec<(&str, &str)> =
            gui_named.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let mut gui_tex = crate::gui_tex::GuiTex::build(&assets, &gui_refs);
        tracing::info!(
            "Built GUI sprite atlas: {} sprites, {}x{} px",
            gui_tex.sprite_count(),
            gui_tex.atlas_size()[0],
            gui_tex.atlas_size()[1]
        );
        gui_tex.upload(&self.egui_ctx);
        tracing::info!(
            "GUI atlas upload: texture_id={:?} inv_region={:?}",
            gui_tex.texture_id(),
            gui_tex.region("container/inventory").map(|r| r.uv),
        );
        self.gui_tex = Some(gui_tex);

        // Resolve models first so we can discover which textures are needed
        let mut model_resolver = ModelResolver::new(&assets);
        let mut resolve = |name: &str| -> Option<BakedBlockModel> {
            model_resolver.resolve(&format!("models/block/{name}.json")).ok().cloned()
        };
        let models: Vec<Option<BakedBlockModel>> = vec![
            None,                        // 0: air
            resolve("stone"),            // 1: stone
            resolve("dirt"),             // 2: dirt
            resolve("grass_block"),      // 3: grass_block
            resolve("water"),            // 4: water
            resolve("bedrock"),          // 5: bedrock
            resolve("sand"),             // 6: sand
            resolve("gravel"),           // 7: gravel
            resolve("calcite"),          // 8: calcite
            resolve("coarse_dirt"),      // 9: coarse_dirt
            resolve("deepslate"),        // 10: deepslate
            resolve("ice"),              // 11: ice
            resolve("mud"),              // 12: mud
            resolve("mycelium"),         // 13: mycelium
            resolve("orange_terracotta"),// 14: orange_terracotta
            resolve("packed_ice"),       // 15: packed_ice
            resolve("podzol"),           // 16: podzol
            resolve("powder_snow"),      // 17: powder_snow
            resolve("red_sand"),         // 18: red_sand
            resolve("red_sandstone"),    // 19: red_sandstone
            resolve("sandstone"),        // 20: sandstone
            resolve("snow_block"),       // 21: snow_block (uses "snow_block" model)
            resolve("terracotta"),       // 22: terracotta
            resolve("white_terracotta"), // 23: white_terracotta
            resolve("yellow_terracotta"),// 24: yellow_terracotta
            resolve("brown_terracotta"), // 25: brown_terracotta
            resolve("red_terracotta"),   // 26: red_terracotta
            resolve("light_gray_terracotta"), // 27: light_gray_terracotta
            resolve("lava"),             // 28: lava
            resolve("oak_log"),          // 29: oak_log
            resolve("birch_log"),        // 30: birch_log
            resolve("spruce_log"),       // 31: spruce_log
            resolve("oak_leaves"),       // 32: oak_leaves
            resolve("birch_leaves"),     // 33: birch_leaves
            resolve("spruce_leaves"),    // 34: spruce_leaves
            resolve("short_grass"),      // 35: short_grass
            resolve("fern"),             // 36: fern
            resolve("tall_grass_bottom"),// 37: tall_grass (lower half)
            resolve("tall_grass_top"),   // 38: tall_grass (upper half)
            resolve("large_fern_bottom"),// 39: large_fern (lower half)
            resolve("large_fern_top"),   // 40: large_fern (upper half)
            resolve("dandelion"),        // 41: dandelion
            resolve("poppy"),            // 42: poppy
            resolve("oak_sapling"),      // 43: oak_sapling
            resolve("birch_sapling"),    // 44: birch_sapling
            resolve("spruce_sapling"),   // 45: spruce_sapling
            resolve("azure_bluet"),      // 46: azure_bluet
            resolve("oxeye_daisy"),      // 47: oxeye_daisy
            resolve("cornflower"),       // 48: cornflower
            resolve("orange_tulip"),     // 49: orange_tulip
            resolve("red_tulip"),        // 50: red_tulip
            resolve("pink_tulip"),       // 51: pink_tulip
            resolve("white_tulip"),      // 52: white_tulip
            resolve("coal_ore"),         // 53: coal_ore
            resolve("deepslate_coal_ore"), // 54: deepslate_coal_ore
            resolve("iron_ore"),         // 55: iron_ore
            resolve("deepslate_iron_ore"), // 56: deepslate_iron_ore
            resolve("copper_ore"),       // 57: copper_ore
            resolve("deepslate_copper_ore"), // 58: deepslate_copper_ore
            resolve("gold_ore"),         // 59: gold_ore
            resolve("deepslate_gold_ore"), // 60: deepslate_gold_ore
            resolve("redstone_ore"),     // 61: redstone_ore
            resolve("deepslate_redstone_ore"), // 62: deepslate_redstone_ore
            resolve("lapis_ore"),        // 63: lapis_ore
            resolve("deepslate_lapis_ore"), // 64: deepslate_lapis_ore
            resolve("diamond_ore"),      // 65: diamond_ore
            resolve("deepslate_diamond_ore"), // 66: deepslate_diamond_ore
            resolve("emerald_ore"),      // 67: emerald_ore
            resolve("deepslate_emerald_ore"), // 68: deepslate_emerald_ore
            resolve("clay"),             // 69: clay
            resolve("snow"),             // 70: snow
            resolve("seagrass"),         // 71: seagrass
            resolve("tall_seagrass_bottom"), // 72: tall_seagrass (lower)
            resolve("tall_seagrass_top"), // 73: tall_seagrass (upper)
            resolve("kelp"),             // 74: kelp
            resolve("kelp_plant"),       // 75: kelp_plant
            resolve("brown_mushroom_block"), // 76: brown_mushroom_block
            resolve("red_mushroom_block"), // 77: red_mushroom_block
            resolve("mushroom_stem"),    // 78: mushroom_stem
            // 79-138: netherrack .. cake (no model — unresolved blocks render
            // invisible, matching how ids 79+ were handled before).
            None, None, None, None, None, None, None, None, None, None, // 79-88
            None, None, None, None, None, None, None, None, None, None, // 89-98
            None, None, None, None, None, None, None, None, None, None, // 99-108
            None, None, None, None, None, None, None, None, None, None, // 109-118
            None, None, None, None, None, None, None, None, None, None, // 119-128
            None, None, None, None, None, None, None, None, None, None, // 129-138
            resolve("iron_block"),      // 139: iron_block
            resolve("carved_pumpkin"),  // 140: carved_pumpkin
            resolve("jack_o_lantern"),  // 141: jack_o_lantern
            // 142-149: cake .. end_portal (no model).
            None, None, None, None, None, None, None, None,
            // 150-165: beds. MC renders these with BedRenderer; the flat Vec
            // entry (foot half, south) supplies the particle/held-item icon —
            // the per-state mesh comes from the StateModelTable instead.
            Some(synthetic_bed_model("white", 1, false)), // 150: white_bed
            Some(synthetic_bed_model("orange", 1, false)), // 151: orange_bed
            Some(synthetic_bed_model("magenta", 1, false)), // 152: magenta_bed
            Some(synthetic_bed_model("light_blue", 1, false)), // 153: light_blue_bed
            Some(synthetic_bed_model("yellow", 1, false)), // 154: yellow_bed
            Some(synthetic_bed_model("lime", 1, false)), // 155: lime_bed
            Some(synthetic_bed_model("pink", 1, false)), // 156: pink_bed
            Some(synthetic_bed_model("gray", 1, false)), // 157: gray_bed
            Some(synthetic_bed_model("light_gray", 1, false)), // 158: light_gray_bed
            Some(synthetic_bed_model("cyan", 1, false)), // 159: cyan_bed
            Some(synthetic_bed_model("purple", 1, false)), // 160: purple_bed
            Some(synthetic_bed_model("blue", 1, false)), // 161: blue_bed
            Some(synthetic_bed_model("brown", 1, false)), // 162: brown_bed
            Some(synthetic_bed_model("green", 1, false)), // 163: green_bed
            Some(synthetic_bed_model("red", 1, false)), // 164: red_bed
            Some(synthetic_bed_model("black", 1, false)), // 165: black_bed
            resolve("turtle_egg"), // 166: turtle_egg
            resolve("sniffer_egg"), // 167: sniffer_egg
            None,               // 168: respawn_anchor (no model)
            resolve("bell_floor"), // 169: bell (vanilla has no plain "bell" model)
            resolve("suspicious_sand_0"), // 170: suspicious_sand (DUSTED=0 model)
            resolve("suspicious_gravel_0"), // 171: suspicious_gravel (DUSTED=0 model)
            Some(synthetic_pot_model()), // 172: decorated_pot (particle-only model)
            None,               // 173: end_gateway (no model — portal renderer)
            resolve("lectern"), // 174: lectern
        ];

        // Auto-discover all textures referenced by loaded block models
        let mut texture_paths = collect_texture_paths(&models);
        // Liquid models have no elements (MC renders them via LiquidBlockRenderer),
        // so their sprites aren't discovered above — add them explicitly.
        for liquid_tex in [
            "textures/block/water_still.png",
            "textures/block/water_flow.png",
            "textures/block/lava_still.png",
            "textures/block/lava_flow.png",
            "textures/environment/rain.png",
            "textures/environment/sun.png",
            "textures/environment/moon_phases.png",
            "textures/environment/clouds.png",
            // MC fire screen overlay uses the block fire texture.
            "textures/block/fire_1.png",
            // MC Gui.renderPortalOverlay samples the nether portal sprite.
            "textures/block/nether_portal.png",
            // MC particle sprites (block atlas, like vanilla).
            "textures/particle/flame.png",
            "textures/particle/crit.png",
            "textures/particle/heart.png",
            "textures/particle/splash_0.png",
            "textures/particle/splash_1.png",
            "textures/particle/splash_2.png",
            "textures/particle/splash_3.png",
            "textures/particle/generic_0.png",
            "textures/particle/generic_1.png",
            "textures/particle/generic_2.png",
            "textures/particle/generic_3.png",
            "textures/particle/generic_4.png",
            "textures/particle/generic_5.png",
            "textures/particle/generic_6.png",
            "textures/particle/generic_7.png",
            "textures/particle/lava.png",
            "textures/particle/note.png",
            "textures/particle/angry.png",
            "textures/particle/glint.png",
            "textures/particle/bubble.png",
            "textures/particle/drip_hang.png",
            "textures/particle/drip_fall.png",
            "textures/particle/drip_land.png",
            // MC particle sprite sets (Phase 6 kinds).
            "textures/particle/glitter_0.png",
            "textures/particle/glitter_1.png",
            "textures/particle/glitter_2.png",
            "textures/particle/glitter_3.png",
            "textures/particle/glitter_4.png",
            "textures/particle/glitter_5.png",
            "textures/particle/glitter_6.png",
            "textures/particle/glitter_7.png",
            "textures/particle/sweep_0.png",
            "textures/particle/sweep_1.png",
            "textures/particle/sweep_2.png",
            "textures/particle/sweep_3.png",
            "textures/particle/sweep_4.png",
            "textures/particle/sweep_5.png",
            "textures/particle/sweep_6.png",
            "textures/particle/sweep_7.png",
            "textures/particle/spark_0.png",
            "textures/particle/spark_1.png",
            "textures/particle/spark_2.png",
            "textures/particle/spark_3.png",
            "textures/particle/spark_4.png",
            "textures/particle/spark_5.png",
            "textures/particle/spark_6.png",
            "textures/particle/spark_7.png",
            "textures/particle/effect_0.png",
            "textures/particle/effect_1.png",
            "textures/particle/effect_2.png",
            "textures/particle/effect_3.png",
            "textures/particle/effect_4.png",
            "textures/particle/effect_5.png",
            "textures/particle/effect_6.png",
            "textures/particle/effect_7.png",
            "textures/particle/spell_0.png",
            "textures/particle/spell_1.png",
            "textures/particle/spell_2.png",
            "textures/particle/spell_3.png",
            "textures/particle/spell_4.png",
            "textures/particle/spell_5.png",
            "textures/particle/spell_6.png",
            "textures/particle/spell_7.png",
            "textures/particle/big_smoke_0.png",
            "textures/particle/big_smoke_1.png",
            "textures/particle/big_smoke_2.png",
            "textures/particle/big_smoke_3.png",
            "textures/particle/big_smoke_4.png",
            "textures/particle/big_smoke_5.png",
            "textures/particle/big_smoke_6.png",
            "textures/particle/big_smoke_7.png",
            "textures/particle/big_smoke_8.png",
            "textures/particle/big_smoke_9.png",
            "textures/particle/big_smoke_10.png",
            "textures/particle/big_smoke_11.png",
            // EnchantParticle glyphs (particles/enchant.json, sga_a..z).
            "textures/particle/sga_a.png",
            "textures/particle/sga_b.png",
            "textures/particle/sga_c.png",
            "textures/particle/sga_d.png",
            "textures/particle/sga_e.png",
            "textures/particle/sga_f.png",
            "textures/particle/sga_g.png",
            "textures/particle/sga_h.png",
            "textures/particle/sga_i.png",
            "textures/particle/sga_j.png",
            "textures/particle/sga_k.png",
            "textures/particle/sga_l.png",
            "textures/particle/sga_m.png",
            "textures/particle/sga_n.png",
            "textures/particle/sga_o.png",
            "textures/particle/sga_p.png",
            "textures/particle/sga_q.png",
            "textures/particle/sga_r.png",
            "textures/particle/sga_s.png",
            "textures/particle/sga_t.png",
            "textures/particle/sga_u.png",
            "textures/particle/sga_v.png",
            "textures/particle/sga_w.png",
            "textures/particle/sga_x.png",
            "textures/particle/sga_y.png",
            "textures/particle/sga_z.png",
            // MC HugeExplosionParticle sprites (explosion_0..15).
            "textures/particle/explosion_0.png",
            "textures/particle/explosion_1.png",
            "textures/particle/explosion_2.png",
            "textures/particle/explosion_3.png",
            "textures/particle/explosion_4.png",
            "textures/particle/explosion_5.png",
            "textures/particle/explosion_6.png",
            "textures/particle/explosion_7.png",
            "textures/particle/explosion_8.png",
            "textures/particle/explosion_9.png",
            "textures/particle/explosion_10.png",
            "textures/particle/explosion_11.png",
            "textures/particle/explosion_12.png",
            "textures/particle/explosion_13.png",
            "textures/particle/explosion_14.png",
            "textures/particle/explosion_15.png",
        ] {
            if !texture_paths.iter().any(|p| p == liquid_tex) {
                texture_paths.push(liquid_tex.to_string());
            }
        }
        // Held-item sprites: MC generated item models sample
        // textures/item/<id>.png for every non-block item.
        for id in self.item_registry.item_ids() {
            let is_block_item = self
                .item_registry
                .get(id)
                .map(|p| p.block_id.is_some())
                .unwrap_or(false);
            if is_block_item {
                continue;
            }
            let name = id.0.strip_prefix("minecraft:").unwrap_or(&id.0);
            let path = format!("textures/item/{}.png", name);
            if assets.exists(&path) && !texture_paths.iter().any(|p| *p == path) {
                texture_paths.push(path);
            }
        }
        tracing::info!(
            "Discovered {} textures from block models: {:?}",
            texture_paths.len(),
            texture_paths,
        );

        // Build texture atlas from discovered textures
        let mut atlas = SimpleAtlas::new(1024, 1024);
        let mut cursor = (0u32, 0u32, 0u32);
        let mut animated: Vec<AnimatedAtlasTex> = Vec::new();
        for tex_path in &texture_paths {
            if let Ok(data) = assets.read(tex_path) {
                if let Ok(img) = decode_png(&data) {
                    // MC: animated textures carry a `<path>.png.mcmeta`
                    // animation section; the atlas region holds one frame and
                    // AnimatedTexture swaps its pixels every frametime ticks.
                    let anim_meta = assets
                        .read(&format!("{tex_path}.mcmeta"))
                        .ok()
                        .and_then(|m| String::from_utf8(m).ok())
                        .and_then(|m| parse_animation_mcmeta(&m));
                    let anim_entry = anim_meta.and_then(|meta| {
                        if img.height <= img.width {
                            return None;
                        }
                        let frame_count = img.height / img.width;
                        let order: Vec<u32> = match meta.frames {
                            Some(f) => f
                                .into_iter()
                                .filter(|&i| i < frame_count)
                                .collect(),
                            None => (0..frame_count).collect(),
                        };
                        if order.is_empty() {
                            return None;
                        }
                        let frames: Vec<Vec<u8>> = order
                            .iter()
                            .map(|&i| frame_at(&img, i).data)
                            .collect();
                        Some(AnimatedAtlasTex {
                            x: 0,
                            y: 0,
                            w: img.width,
                            h: img.width,
                            frames,
                            frame_times: vec![meta.frametime.max(1); order.len()],
                            frame: 0,
                            sub_tick: 0,
                        })
                    });
                    let init_img = match &anim_entry {
                        Some(a) => metavox_asset::texture::ImageData {
                            width: a.w,
                            height: a.h,
                            data: a.frames[0].clone(),
                        },
                        None => first_frame(img),
                    };
                    if let Some(region) = atlas.add_texture(tex_path, &init_img, &mut cursor) {
                        if let Some(mut a) = anim_entry {
                            a.x = (region.u0 * atlas.width as f32).round() as u32;
                            a.y = (region.v0 * atlas.height as f32).round() as u32;
                            animated.push(a);
                        }
                    } else {
                        tracing::warn!("Atlas overflow, couldn't add texture: {}", tex_path);
                    }
                }
            } else {
                tracing::warn!("Texture not found in assets: {}", tex_path);
            }
        }
        self.animated_textures = animated;

        // Init renderer
        let window = self.window.clone();
        let mut renderer = match Renderer::new(window) {
            Ok(r) => r,
            Err(e) => {
                tracing::error!("Failed to init renderer: {e}");
                return;
            }
        };

        // Create egui wgpu renderer
        let egui_renderer = egui_wgpu::Renderer::new(
            &renderer.gpu.device,
            renderer.gpu.config.format,
            Some(wgpu::TextureFormat::Depth32Float),
            1,
            true,
        );

        // Clone atlas entries before moving atlas into the renderer
        self.atlas_uvs = Arc::new(atlas.entries.clone());
        if let Some(region) = self.atlas_uvs.get("textures/environment/rain.png") {
            self.rain_uv = [region.u0, region.v0, region.u1, region.v1];
        }
        // MC particle sprite UVs from the block atlas.
        let puv = |p: &str| -> [f32; 4] {
            atlas
                .entries
                .get(p)
                .map(|r| [r.u0, r.v0, r.u1, r.v1])
                .unwrap_or([0.0, 0.0, 1.0, 1.0])
        };
        self.flame_uv = puv("textures/particle/flame.png");
        self.crit_uv = puv("textures/particle/crit.png");
        self.heart_uv = puv("textures/particle/heart.png");
        self.splash_uv = puv("textures/particle/splash_0.png");
        self.smoke_frames = (0..8)
            .map(|i| puv(&format!("textures/particle/generic_{}.png", i)))
            .collect();
        self.explosion_frames = (0..16)
            .map(|i| puv(&format!("textures/particle/explosion_{}.png", i)))
            .collect();
        // Phase 6 particle sprites — MC `particles/*.json` sprite sets.
        self.lava_uv = puv("textures/particle/lava.png");
        self.note_uv = puv("textures/particle/note.png");
        self.angry_uv = puv("textures/particle/angry.png");
        self.glint_uv = puv("textures/particle/glint.png");
        self.bubble_uv = puv("textures/particle/bubble.png");
        self.drip_hang_uv = puv("textures/particle/drip_hang.png");
        self.drip_fall_uv = puv("textures/particle/drip_fall.png");
        self.drip_land_uv = puv("textures/particle/drip_land.png");
        self.splash_frames = (0..4)
            .map(|i| puv(&format!("textures/particle/splash_{}.png", i)))
            .collect();
        self.glitter_frames = (0..8)
            .map(|i| puv(&format!("textures/particle/glitter_{}.png", i)))
            .collect();
        self.sweep_frames = (0..8)
            .map(|i| puv(&format!("textures/particle/sweep_{}.png", i)))
            .collect();
        self.spark_frames = (0..8)
            .map(|i| puv(&format!("textures/particle/spark_{}.png", i)))
            .collect();
        self.effect_frames = (0..8)
            .map(|i| puv(&format!("textures/particle/effect_{}.png", i)))
            .collect();
        self.spell_frames = (0..8)
            .map(|i| puv(&format!("textures/particle/spell_{}.png", i)))
            .collect();
        self.sga_frames = (b'a'..=b'z')
            .map(|c| puv(&format!("textures/particle/sga_{}.png", c as char)))
            .collect();
        self.big_smoke_frames = (0..12)
            .map(|i| puv(&format!("textures/particle/big_smoke_{}.png", i)))
            .collect();
        // MC Gui.renderPortalOverlay: white-tinted nether portal sprite.
        self.nether_portal_uv = puv("textures/block/nether_portal.png");
        // TerrainParticle icon: first face texture of each block model
        // (MC getParticleIcon uses the model's particle sprite, which for
        // cube models resolves to the face texture).
        self.block_particle_uv = models
            .iter()
            .map(|m| {
                m.as_ref()
                    .and_then(|model| model.elements.first().and_then(|e| e.faces.first()))
                    .and_then(|f| {
                        let path = f.texture.strip_prefix("minecraft:").unwrap_or(&f.texture);
                        atlas.entries.get(&format!("textures/{}.png", path))
                    })
                    .map(|r| [r.u0, r.v0, r.u1, r.v1])
                    .unwrap_or([0.0, 0.0, 0.0, 0.0])
            })
            .collect();
        // MC fire overlay samples the block atlas fire texture.
        self.fire_uv = puv("textures/block/fire_1.png");
        // MC ScreenEffectRenderer/Gui misc overlay textures.
        let load_misc = |path: &str, repeat: bool| -> Option<metavox_render::screen_effect::ScreenEffectTexture> {
            let data = assets.read(path).ok()?;
            let img = metavox_asset::texture::decode_png(&data).ok()?;
            Some(renderer.screen_effect.make_texture(
                &renderer.gpu.device,
                &renderer.gpu.queue,
                &renderer.atlas_bgl,
                &img,
                repeat,
            ))
        };
        self.underwater_tex = load_misc("textures/misc/underwater.png", true);
        self.vignette_tex = load_misc("textures/misc/vignette.png", false);
        self.nausea_tex = load_misc("textures/misc/nausea.png", false);
        self.pumpkin_tex = load_misc("textures/misc/pumpkinblur.png", false);
        // MC Gui SPYGLASS_SCOPE_LOCATION / POWDER_SNOW_OUTLINE_LOCATION.
        self.spyglass_tex = load_misc("textures/misc/spyglass_scope.png", false);
        self.powder_snow_tex = load_misc("textures/misc/powder_snow_outline.png", false);
        // MC WorldBorderRenderer forcefield wall texture.
        if let Ok(data) = assets.read("textures/misc/forcefield.png") {
            if let Ok(img) = metavox_asset::texture::decode_png(&data) {
                renderer
                    .border
                    .set_texture(&renderer.gpu.device, &renderer.gpu.queue, &renderer.atlas_bgl, &img);
            }
        }
        // MC TheEndPortalRenderer / TheEndGatewayRenderer textures: the
        // animated portal noise, the end sky behind it, and the beacon beam.
        if let (Ok(sky), Ok(portal_tex), Ok(beam)) = (
            assets.read("textures/environment/end_sky.png"),
            assets.read("textures/entity/end_portal.png"),
            assets.read("textures/entity/end_gateway_beam.png"),
        ) {
            if let (Ok(sky_img), Ok(portal_img), Ok(beam_img)) = (
                metavox_asset::texture::decode_png(&sky),
                metavox_asset::texture::decode_png(&portal_tex),
                metavox_asset::texture::decode_png(&beam),
            ) {
                renderer
                    .portal
                    .set_textures(&renderer.gpu.device, &renderer.gpu.queue, &sky_img, &portal_img, &beam_img);
            }
        }
        renderer.set_atlas(atlas);
        self.models = Arc::new(models);

        // State-aware model table (stairs, doors, beds, …). Beds have no
        // blockstate JSON model in MC (BedRenderer instead), so this table
        // supplies their per-state synthetic models.
        self.state_models = Some(Arc::new(
            metavox_render::state_models::StateModelTable::build(&self.block_registry, &assets),
        ));

        // Build a separate atlas for mob textures.
        let mut entity_atlas = metavox_asset::texture::SimpleAtlas::new(512, 512);
        let mut entity_cursor = (0u32, 0u32, 0u32);
        for t in [
            metavox_entity::EntityType::Player,
            metavox_entity::EntityType::Cow,
            metavox_entity::EntityType::Pig,
            metavox_entity::EntityType::Sheep,
            metavox_entity::EntityType::Chicken,
            metavox_entity::EntityType::Zombie,
            metavox_entity::EntityType::Skeleton,
            metavox_entity::EntityType::Spider,
            metavox_entity::EntityType::Creeper,
        ] {
            if let Some(def) = metavox_render::models::mob_def(t) {
                match assets.read(def.texture) {
                    Ok(data) => match metavox_asset::texture::decode_png(&data) {
                        Ok(img) => {
                            let img = metavox_asset::texture::first_frame(img);
                            if entity_atlas.add_texture(def.texture, &img, &mut entity_cursor).is_none() {
                                tracing::warn!("Entity atlas overflow: {}", def.texture);
                            }
                        }
                        Err(e) => tracing::warn!("Failed to decode entity texture {}: {e}", def.texture),
                    },
                    Err(_) => tracing::warn!("Entity texture not found: {}", def.texture),
                }
            }
        }
        renderer.set_entity_atlas(entity_atlas);

        // Load biome colormap PNGs (256×256) for grass/foliage tinting.
        self.grass_pixels = Arc::new(load_colormap(&assets, "textures/colormap/grass.png"));
        self.foliage_pixels = Arc::new(load_colormap(&assets, "textures/colormap/foliage.png"));

        // Load the vanilla feature/decoration tables (biome features, placed and
        // configured features) used to decorate generated chunks.
        self.decoration =
            Arc::new(metavox_worldgen::feature::data::FeatureLoader::from_default().load());

        // Load mob spawn data from vanilla biome JSONs.
        let data_path = std::path::Path::new("./.links/minecraft_client_1.21.11/data");
        self.mob_spawn_data = Some(Arc::new(metavox_worldgen::mob_spawn::MobSpawnData::load(data_path)));
        tracing::info!("Loaded mob spawn data for {} biomes", 
            self.mob_spawn_data.as_ref().map(|d| d.biomes.len()).unwrap_or(0));

        // Load archaeology loot tables (suspicious blocks roll these).
        self.archaeology_loot = Some(Arc::new(metavox_worldgen::loot::LootTableData::load(data_path)));
        tracing::info!("Loaded {} archaeology loot tables",
            self.archaeology_loot.as_ref().map(|d| d.archaeology.len()).unwrap_or(0));

        self.egui_renderer = Some(egui_renderer);
        self.renderer = Some(renderer);

        // MC `SignRenderer` — cache the sign block ids for the board-yaw
        // lookup, then build the font glyph atlas (the 16×16 grid of 8×8 px
        // glyphs in `textures/font/ascii.png`) and the sign-text pipeline.
        self.sign_stand_id = self.block_registry.by_name("oak_sign").map(|b| b.0).unwrap_or(200);
        self.sign_hang_id = self.block_registry.by_name("oak_hanging_sign").map(|b| b.0).unwrap_or(201);
        if let Some(r) = self.renderer.as_ref() {
            match assets.read("textures/font/ascii.png") {
                Ok(data) => {
                    if let Some(sheet) = metavox_render::texture::GlyphSheet::from_ascii_png(&data) {
                        self.glyph_uvs = sheet.char_uvs;
                        self.sign_glyphs = Some(metavox_render::texture::GpuAtlas::new(
                            &r.gpu.device,
                            &r.gpu.queue,
                            &sheet.atlas,
                            &r.atlas_bgl,
                        ));
                    } else {
                        tracing::warn!("ascii.png is not the 128x128 MC default font sheet");
                    }
                }
                Err(e) => {
                    tracing::warn!("Font texture not found (textures/font/ascii.png): {e}");
                }
            }
            self.sign_text = Some(metavox_render::entity::SignTextPipeline::new(
                &r.gpu.device,
                r.gpu.config.format,
                &r.camera.bind_group_layout,
                &r.atlas_bgl,
            ));
            // MC `LevelRenderer` piston animation + door/trapdoor swing:
            // dynamic per-frame box quads with the block atlas.
            self.anim_blocks = Some(metavox_render::entity::AnimBlockPipeline::new(
                &r.gpu.device,
                r.gpu.config.format,
                &r.camera.bind_group_layout,
                &r.atlas_bgl,
            ));
        }
    }

    /// Advance world loading by one frame: drive chunk streaming (integration +
    /// meshing of the spawn area), and return `true` once the spawn area is
    /// meshed and the game can start.
    fn step_loading(&mut self) -> bool {
        if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
            self._ft_step_calls += 1;
            if self._ft_step_calls % 1200 == 0 {
                let phase = self.loading.as_ref().map(|l| match &l.phase {
                    LoadPhase::FindingSpawn { .. } => "FindingSpawn",
                    LoadPhase::LoadingFromDisk { .. } => "LoadingFromDisk",
                    LoadPhase::Streaming { .. } => "Streaming",
                });
                eprintln!("[SL] step_loading phase={:?} loading={}", phase, self.loading.is_some());
            }
        }
        let phase_result = self.loading.as_ref().map(|ls| match &ls.phase {
            LoadPhase::FindingSpawn { rx } => rx.try_recv().ok().map(|pos| PhaseEvent::SpawnFound(pos)),
            LoadPhase::LoadingFromDisk { rx, seed, dir } => {
                rx.try_recv().ok().map(|w| PhaseEvent::DiskLoaded(w, *seed, dir.clone()))
            }
            LoadPhase::Streaming { .. } => None,
        });

        match phase_result {
            Some(Some(PhaseEvent::SpawnFound(pos))) => {
                self.finish_start_world(pos);
            }
            Some(Some(PhaseEvent::DiskLoaded(world, seed, dir))) => {
                match world {
                    Some(w) => {
                        let preloaded: Vec<(i32, i32)> =
                            w.columns().map(|c| (c.cx(), c.cz())).collect();
                        tracing::info!("Loaded world from disk ({} columns)", preloaded.len());
                        self.begin_start_world(seed, w, preloaded, LoadKind::Ready { dir });
                    }
                    None => {
                        tracing::info!("No chunks on disk, generating fresh world");
                        self.begin_start_world(seed, ChunkWorld::empty(), Vec::new(), LoadKind::Load { dir });
                    }
                }
            }
            _ => {}
        }

        // In Streaming phase, drive the streamer and check readiness.
        let spawn_center = match self.loading.as_ref().map(|ls| &ls.phase) {
            Some(LoadPhase::Streaming { spawn_center }) => Some(*spawn_center),
            _ => None,
        };

        if let Some(center) = spawn_center {
            self.update_streaming();
            let ready = self
                .streamer
                .as_ref()
                .map(|s| s.initial_ready(center, MIN_PLAY_RADIUS))
                .unwrap_or(false);
            if !ready && self._ft_ready_checks % 600 == 0 {
                // Reconciliation: re-queue any unmeshed sections of the spawn
                // area WITHOUT bumping their mesh version (`requeue_sections`,
                // not `enqueue_section` — bumping would invalidate the
                // in-flight compile of a section queued in a flooded pipeline,
                // dropping its result and restarting the cycle forever, i.e.
                // the loading screen stuck at a few percent). Duplicate
                // compiles of in-flight sections are idempotent (same version
                // → same mesh, last result wins).
                let missing: Vec<[i32; 3]> = self
                    .streamer
                    .as_ref()
                    .map(|s| {
                        let mut out = Vec::new();
                        for cx in (center.0 - MIN_PLAY_RADIUS)..=(center.0 + MIN_PLAY_RADIUS) {
                            for cz in (center.1 - MIN_PLAY_RADIUS)..=(center.1 + MIN_PLAY_RADIUS) {
                                for sy in crate::streamer::SEC_Y_MIN..=crate::streamer::SEC_Y_MAX {
                                    if !s.is_section_meshed([cx, sy, cz]) {
                                        out.push([cx, sy, cz]);
                                    }
                                }
                            }
                        }
                        out
                    })
                    .unwrap_or_default();
                if let Some(streamer) = self.streamer.as_mut() {
                    streamer.requeue_sections(&missing);
                }
            }
            if std::env::var("METAVOX_FRAME_TIMING").is_ok() && !ready {
                self._ft_ready_checks += 1;
                if self._ft_ready_checks % 2400 == 0 {
                    if let Some(s) = self.streamer.as_ref() {
                        let mut missing: Vec<[i32; 3]> = Vec::new();
                        for cx in (center.0 - MIN_PLAY_RADIUS)..=(center.0 + MIN_PLAY_RADIUS) {
                            for cz in (center.1 - MIN_PLAY_RADIUS)..=(center.1 + MIN_PLAY_RADIUS) {
                                for sy in crate::streamer::SEC_Y_MIN..=crate::streamer::SEC_Y_MAX {
                                    if !s.is_section_meshed([cx, sy, cz]) {
                                        missing.push([cx, sy, cz]);
                                        if missing.len() >= 6 { break; }
                                    }
                                }
                                if missing.len() >= 6 { break; }
                            }
                            if missing.len() >= 6 { break; }
                        }
                        eprintln!("[READY] center={center:?} missing={missing:?} meshed_total={}", s.meshed_count());
                    }
                }
            }
            if ready {
                self.loading = None;
                return true;
            }
        }

        false
    }

    /// Begin world setup (non-blocking): establish identity, create workers,
    /// and spawn a background thread to find the spawn position.
    fn begin_start_world(
        &mut self,
        seed: u64,
        world: ChunkWorld,
        preloaded: Vec<(i32, i32)>,
        kind: LoadKind,
    ) {
        // Establish the world's identity (level.dat) up front; chunks are saved
        // as they unload and on exit.
        match &kind {
            LoadKind::Create { name, seed } => {
                if let Some(summary) =
                    self.world_manager.create_world(name, *seed, GameMode::Survival)
                {
                    self.current_world_dir = Some(summary.directory_name);
                }
                self.create_ctx = CreateWorldCtx::default();
            }
            LoadKind::Load { dir } | LoadKind::Ready { dir } => {
                self.current_world_dir = Some(dir.clone());
            }
        }

        if self.io_worker.is_none() {
            self.io_worker = self
                .current_world_dir
                .as_ref()
                .map(|dir| crate::io_worker::ChunkIoWorker::new(self.world_manager.region_dir(dir)));
        }

        // MC `TelemetryManager` "world_load" event (seed + world dir).
        {
            let mut props = std::collections::HashMap::new();
            props.insert("seed".to_string(), seed.to_string());
            if let Some(dir) = &self.current_world_dir {
                props.insert("world_dir".to_string(), dir.clone());
            }
            self.telemetry.record("world_load", props);
        }

        self.seed = Some(seed);
        self.main_gen = Some(metavox_worldgen::OverworldGenerator::new(
            seed,
            Arc::clone(&self.grass_pixels),
            Arc::clone(&self.foliage_pixels),
        ));
        // Disk/preloaded columns are lit by the light worker, not inline
        // (MC loads pre-computed light; metavox recomputes it asynchronously).
        self.shared_world = Some(Arc::new(RwLock::new(SharedWorld::unlit(world))));
        // MC: light runs on the server thread, not the render thread.
        self.light_worker = self
            .shared_world
            .as_ref()
            .map(|sw| crate::light_worker::LightWorker::spawn(Arc::clone(sw)));
        // Every preloaded column is re-lit by the light worker over the whole
        // loaded world. Even columns that carry baked light from the save may
        // be incomplete (a column saved while light was still propagating, or
        // whose neighbour was regenerated) — re-running propagation is cheap
        // (~4 ms) and guarantees no black patches at water edges.
        if let Some(ref lw) = self.light_worker {
            for &(cx, cz) in &preloaded {
                lw.pending.lock().unwrap().insert((cx, cz));
                lw.enqueue(cx, cz);
            }
        }
        self.section_meshes.clear();
        self.occlusion.mark_dirty();
        self.highlight_pos = None;

        let (gen_workers, mesh_workers) = worker_counts();
        self.mesh_pool = Some(MeshWorkerPool::new(
            mesh_workers,
            Arc::clone(&self.models),
            Arc::clone(&self.atlas_uvs),
            seed,
            Arc::clone(&self.grass_pixels),
            Arc::clone(&self.foliage_pixels),
            self.state_models.clone(),
        ));
        // MC: mesh compile snapshots are prepared off the render thread.
        self.mesh_feeder = match (
            &self.shared_world,
            &self.mesh_pool,
            &self.light_worker,
        ) {
            (Some(sw), Some(pool), Some(lw)) => Some(crate::mesh_feeder::MeshFeeder::spawn(
                Arc::clone(sw),
                pool.handle(),
                Arc::clone(&lw.pending),
            )),
            _ => None,
        };

        // Store preloaded coords for when the streamer is created.
        self.pending_preloaded = Some(preloaded);
        self.pending_gen_workers = Some(gen_workers);

        // Spawn a background thread to find the spawn position (expensive terrain gen).
        let (tx, rx) = std::sync::mpsc::channel();
        let grass = Arc::clone(&self.grass_pixels);
        let foliage = Arc::clone(&self.foliage_pixels);
        std::thread::spawn(move || {
            let gen = metavox_worldgen::OverworldGenerator::new(seed, grass, foliage);
            let pos = metavox_worldgen::spawn::find_spawn_position(&gen, 0, 0, 10);
            let _ = tx.send(pos);
        });

        self.loading = Some(LoadingState {
            kind,
            phase: LoadPhase::FindingSpawn { rx },
            max_progress: 0.0,
        });
    }

    /// Complete world setup once the spawn position is known: create the chunk
    /// streamer, spawn the player, and transition to the Streaming phase.
    fn finish_start_world(&mut self, spawn_pos: (f64, f64, f64)) {
        let center = (
            (spawn_pos.0 / 16.0).floor() as i32,
            (spawn_pos.2 / 16.0).floor() as i32,
        );

        let seed = self.seed.unwrap_or(0);
        let preloaded = self.pending_preloaded.take().unwrap_or_default();
        let gen_workers = self.pending_gen_workers.take().unwrap_or(2);

        self.streamer = Some(ChunkStreamer::new(
            seed,
            self.options.render_distance as i32,
            center,
            preloaded,
            gen_workers,
            Arc::clone(&self.decoration),
        ));

        // Spawn the player entity at the found position.
        let player_pos = metavox_entity::Position::new(spawn_pos.0, spawn_pos.1, spawn_pos.2);
        let player = self.entity_world.spawn_in_chunk(
            player_pos,
            (
                metavox_entity::Health::new(20.0),
                metavox_entity::Velocity::default(),
                metavox_entity::EntityType::Player,
                metavox_entity::Player,
                metavox_entity::OnGround(false),
                metavox_entity::PlayerInventory::new(),
            ),
        );
        self.entity_world.world.insert(player, metavox_entity::FoodData::default());
        self.entity_world.world.insert(player, metavox_entity::FallDistance::default());
        self.entity_world.world.insert(player, metavox_entity::Air::default());
        self.entity_world.world.insert(player, metavox_entity::OnFire::default());
        self.entity_world.world.insert(player, metavox_entity::Experience::default());
        self.entity_world.world.insert(player, metavox_entity::ActiveEffects::default());
        self.player_entity = Some(player);
        tracing::info!("spawned player entity {:?} at ({:.1}, {:.1}, {:.1})", player, player_pos.x, player_pos.y, player_pos.z);

        // Sync camera to player spawn position (eye height = 1.62 blocks above feet).
        if let Some(ref mut renderer) = self.renderer {
            renderer.camera.position.x = player_pos.x as f32;
            renderer.camera.position.y = player_pos.y as f32 + 1.62;
            renderer.camera.position.z = player_pos.z as f32;
        }

        // Spawn the integrated server — move entity_world ownership to it.
        let entity_world = std::mem::replace(&mut self.entity_world, crate::entity::EntityWorld::new());
        let shared_world = self.shared_world.clone().expect("shared_world must exist");
        self.server = Some(Box::new(crate::server::spawn_server(
            shared_world,
            entity_world,
            Some(player),
            crate::server::ServerConfig {
                seed,
                grass_pixels: Arc::clone(&self.grass_pixels),
                foliage_pixels: Arc::clone(&self.foliage_pixels),
                mob_spawn_data: self.mob_spawn_data.clone(),
                archaeology_loot: self.archaeology_loot.clone(),
                game_mode: self.game_mode,
                day_time: self.day_time,
                spawn_pos: [spawn_pos.0, spawn_pos.1, spawn_pos.2],
                enchant_registry: self.enchant_registry.clone(),
                item_tags: self.item_tags.clone(),
                saves_dir: Some(self.world_manager.saves_dir().to_path_buf()),
                world_dir_name: self.current_world_dir.clone(),
                resource_manager: self.resource_manager.clone(),
                recipe_manager: Some(self.recipe_manager.clone()),
            },
        )));

        // Apply the create-world game rule presets (MC `CreateWorldScreen` →
        // `GameRules`): keepInventory, doDaylightCycle, doMobSpawning
        // (engine: spawnMobs + spawnMonsters), doWeatherCycle.
        if let Some([keep_inv, daylight, mobs, weather]) = self.pending_world_rules.take() {
            if let Some(ref server) = self.server {
                for (rule, on) in [
                    ("keepInventory", keep_inv),
                    ("doDaylightCycle", daylight),
                    ("doMobSpawning", mobs),
                    ("doWeatherCycle", weather),
                ] {
                    let names: &[&str] = if rule == "doMobSpawning" {
                        &["spawnMobs", "spawnMonsters"]
                    } else {
                        std::slice::from_ref(&rule)
                    };
                    for name in names {
                        server.send(crate::server::ServerCommand::Chat(format!(
                            "/gamerule {} {}",
                            name,
                            if on { "true" } else { "false" }
                        )));
                    }
                }
            }
        }

        // Transition to Streaming phase.
        if let Some(ref mut ls) = self.loading {
            ls.phase = LoadPhase::Streaming { spawn_center: center };
        }
    }


    /// Drive progressive chunk streaming: integrate newly generated columns,
    /// unload far ones (saving them to disk), drain completed section compiles
    /// from the mesh workers (GPU upload happens here, on the render thread),
    /// and submit new compile jobs nearest-first.
    fn update_streaming(&mut self) {
        let _us_t0 = std::time::Instant::now();
        if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
            self._ft_stream_calls_total += 1;
        }
        let (Some(streamer), Some(shared), Some(renderer), Some(pool)) = (
            &mut self.streamer,
            &self.shared_world,
            &mut self.renderer,
            &self.mesh_pool,
        ) else {
            return;
        };
        let section_meshes = &mut self.section_meshes;

        // View center = the camera's current chunk.
        let cam = renderer.camera.position;
        let ccx = (cam.x / 16.0).floor() as i32;
        let ccz = (cam.z / 16.0).floor() as i32;
        streamer.set_radius(self.options.render_distance as i32);
        streamer.update_center(ccx, ccz);
        pool.update_center((ccx, ccz));

        // 1. Integrate newly generated columns and invalidate neighbor meshes
        //    (their boundary culling + AO now depend on the new column).
        let new_cols = streamer.drain_generated();
        if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
            self._ft_stream_calls += 1;
            self._ft_stream_cols += new_cols.len() as u64;
            if self._ft_stream_calls % 300 == 0 {
                eprintln!(
                    "[STREAM] have={} queue_pending={} new_cols_avg={:.1} inflight_mesh={} pending_light={} heap={} meshed={} playing={}",
                    streamer.have_count(),
                    streamer.pending_count(),
                    self._ft_stream_cols as f64 / self._ft_stream_calls as f64,
                    self.mesh_inflight,
                    self.light_worker
                        .as_ref()
                        .map(|lw| lw.pending.lock().unwrap().len())
                        .unwrap_or(9999),
                    streamer.mesh_heap_size(),
                    streamer.meshed_count(),
                    matches!(self.screen, AppScreen::Playing) as u8,
                );
                self._ft_stream_cols = 0;
                self._ft_stream_calls = 0;
            }
        }
        let _us_integrate = _us_t0.elapsed();
        if !new_cols.is_empty() {
            let loading = self.screen == AppScreen::Loading;
            // Prepend any columns deferred from previous frames (lock busy).
            if !self.pending_cols.is_empty() {
                let mut all = std::mem::take(&mut self.pending_cols);
                all.extend(new_cols);
                let new_cols = all;
                let Ok(mut sw) = shared.try_write() else {
                    self.pending_cols = new_cols;
                    let _ = loading;
                    return;
                };
                for gc in new_cols {
                    let (cx, cz) = (gc.cx, gc.cz);
                    sw.heightmap.add_column(&gc.column);
                    sw.world.add_column(gc.column);
                    // Every integrated column is re-lit by the light worker
                    // over the whole loaded world (a 3×3 bake truncated
                    // horizontal sky spread → black water edges).
                    if let Some(ref lw) = self.light_worker {
                        lw.pending.lock().unwrap().insert((cx, cz));
                        lw.enqueue(cx, cz);
                    }
                    if !loading {
                        streamer.enqueue_neighbors(cx, cz);
                    }
                }
                drop(sw);
                self.occlusion.mark_dirty();
                let _us_integrate_ok = true;
                let _ = _us_integrate_ok;
                let _ = _us_integrate;
                return;
            }
            let Ok(mut sw) = shared.try_write() else {
                // Light worker / server holds the write lock: defer one frame
                // instead of stalling the render thread.
                self.pending_cols = new_cols;
                let _ = loading;
                let _ = _us_integrate;
                return;
            };
            for gc in new_cols {
                let (cx, cz) = (gc.cx, gc.cz);
                sw.heightmap.add_column(&gc.column);
                sw.world.add_column(gc.column);
                // Re-lit over the full loaded world by the light worker.
                if let Some(ref lw) = self.light_worker {
                    lw.pending.lock().unwrap().insert((cx, cz));
                    lw.enqueue(cx, cz);
                }
                if !loading {
                    streamer.enqueue_neighbors(cx, cz);
                }
            }
            drop(sw);
            self.occlusion.mark_dirty();
        }

        // 2. Unload columns that left the render radius, handing them to the
        //    write-behind IO worker so the serialize/compress/disk-write happens
        //    off the render thread (MC's `IOWorker.store`). Edits survive because
        //    the worker flushes before the world is saved on exit.
        let (removed, removed_meshes) = match shared.try_write() {
            Ok(mut sw) => {
                let (removed, meshes) = streamer.unload_far(&mut sw.world, section_meshes);
                for col in &removed {
                    sw.heightmap.remove_column(col.cx(), col.cz());
                }
                (removed, meshes)
            }
            Err(_) => {
                // Light worker / server busy: defer the unload one frame.
                (Vec::new(), Vec::new())
            }
        };
        if !removed.is_empty() {
            if let Some(ref io) = self.io_worker {
                for col in removed {
                    io.store(col.cx(), col.cz(), col);
                }
            }
            self.occlusion.mark_dirty();
        }
        // Defer the GPU buffer deallocations (wgpu drops are driver calls):
        // drop a bounded number per frame (MC's `toClose` queue).
        self.mesh_garbage.extend(removed_meshes);
        let drop_n = self.mesh_garbage.len().min(32);
        self.mesh_garbage.drain(..drop_n);
        let _us_unload = _us_t0.elapsed();

        // 3. Upload completed compiles (MC's `uploadAllPendingUploads`). A
        //    result is stale — discarded — if its section was re-enqueued
        //    after the snapshot was taken (version mismatch).
        let mut uploaded = false;
        let _us_drain0 = std::time::Instant::now();
        let mut results = pool.drain();
        if !self.pending_uploads.is_empty() {
            let n = self.pending_uploads.len().min(UPLOAD_BUDGET_PER_FRAME);
            let drained: Vec<CompiledMesh> = self.pending_uploads.drain(..n).collect();
            results.extend(drained);
        }
        // Cap per-frame uploads so a compile backlog can't stall one frame;
        // the remainder is uploaded over the next frames.
        if results.len() > UPLOAD_BUDGET_PER_FRAME {
            let rest: Vec<_> = results.split_off(UPLOAD_BUDGET_PER_FRAME);
            self.pending_uploads.extend(rest);
        }
        self.mesh_inflight = self.mesh_inflight.saturating_sub(results.len());
        let _us_upload0 = std::time::Instant::now();
        let mut stale: Vec<[i32; 3]> = Vec::new();
        for result in results {
            if streamer.section_version(result.key) != result.version {
                // The section changed after the snapshot: drop this compile and
                // re-enqueue so it is meshed against the current blocks (the
                // section must not be lost from the pipeline).
                stale.push(result.key);
                continue;
            }
            // Reuse the section's previous buffer objects when they fit
            // (MC keeps one VBO per RenderSection and re-uploads into it).
            let old = section_meshes.remove(&result.key);
            let sm = SectionMesh::from_compiled(
                &renderer.gpu.device,
                Some(&renderer.gpu.queue),
                result.compiled,
                old,
            );
            section_meshes.insert(result.key, sm);
            streamer.mark_meshed(result.key);
            uploaded = true;
        }
        let _us_upload1 = _us_drain0.elapsed();
        if !stale.is_empty() {
            for key in &stale {
                streamer.enqueue_section(*key);
            }
        }
        if !stale.is_empty() {
            for key in &stale {
                streamer.enqueue_section(*key);
            }
        }
        if uploaded {
            self.occlusion.mark_dirty();
        }
        if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
            self._ft_up_total += _us_upload1.as_secs_f64() * 1000.0;
            self._ft_up_count += 1;
            if self._ft_up_count % 600 == 0 {
                eprintln!(
                    "[UP] upload+drain={:.3}ms (per frame, incl. idle)",
                    self._ft_up_total / self._ft_up_count as f64
                );
                self._ft_up_total = 0.0;
                self._ft_up_count = 0;
            }
        }

        // 4. Submit new compile jobs, keeping the worker pool saturated: like
        //    MC's `SectionRenderDispatcher` (no per-frame cap — the buffer-pool
        //    sized to the CPU count bounds concurrency), we feed up to
        //    `worker_count × IN_FLIGHT_PER_WORKER` jobs that have not been
        //    compiled yet.
        //
        //    Jobs are grouped by column: one shared 3×3-column snapshot
        //    (`Arc<ChunkWorld>`) covers every section of a column, so the
        //    render thread clones the region once per column instead of once
        //    per section (24× fewer clone ops). Empty (all-air) sections get
        //    a see-through placeholder instead of a job — matching MC
        //    `LevelChunkSection.hasOnlyAir` (no mesh, no upload) while keeping
        //    the occlusion graph connected through air sections.
        let in_flight_cap = (pool.worker_count() * IN_FLIGHT_PER_WORKER).max(8);
        let budget = in_flight_cap.saturating_sub(self.mesh_inflight);
        let targets = streamer.take_mesh_targets(budget, ccx, ccz);
        if !targets.is_empty() {
            // Clone snapshots under the read lock, submit after dropping it so
            // the world lock isn't held during the (cheap) pool submissions.
            // Cheap per-target bookkeeping on the render thread; the heavy
            // snapshot clones + pool submissions run on the mesh feeder thread.
            let mut to_feed: Vec<([i32; 3], u64)> = Vec::new();
            let mut deferred: Vec<[i32; 3]> = Vec::new();
            {
                let Ok(sw) = shared.try_read() else {
                    // Light worker / server busy: retry these next frame.
                    deferred.extend(&targets);
                    let _ = &mut to_feed;
                    let _ = &mut deferred;
                    if !deferred.is_empty() {
                        streamer.requeue_sections(&deferred);
                    }
                    let _ = _us_t0;
                    return;
                };
                for sec in &targets {
                    let (sx, sz) = (sec[0], sec[2]);
                    // Light still computing on the light worker? Defer so the
                    // snapshot bakes correct light. The check covers the whole
                    // 3×3 neighborhood: a column baked before its neighbors
                    // were lit has incomplete light at its edges (black water
                    // edges), and the mesh would never be rebuilt once the
                    // neighbor's light later propagates in — MC's light engine
                    // is a global queue and `LevelRenderer` recompiles affected
                    // sections on light updates, which this approximates by
                    // waiting for the full neighborhood.
                    let light_pending = self.light_worker.as_ref().map_or(false, |lw| {
                        lw.is_pending(sx, sz)
                            || (-1..=1).any(|dx| {
                                (-1..=1).any(|dz| lw.is_pending(sx + dx, sz + dz))
                            })
                    });
                    if light_pending {
                        deferred.push(*sec);
                        continue;
                    }
                    let Some(column) = sw.world.get_column(sx, sz) else {
                        continue;
                    };
                    let [sx, sy, sz] = *sec;
                    let origin = [sx * 16, sy * 16, sz * 16];
                    let Some(section) =
                        column.sections().iter().find(|s| s.origin == origin)
                    else {
                        continue;
                    };
                    if section.is_empty() {
                        // No geometry: see-through placeholder (MC hasOnlyAir),
                        // counted meshed immediately.
                        section_meshes.insert(
                            *sec,
                            SectionMesh::empty_placeholder([
                                origin[0] as f32,
                                origin[1] as f32,
                                origin[2] as f32,
                                origin[0] as f32 + 16.0,
                                origin[1] as f32 + 16.0,
                                origin[2] as f32 + 16.0,
                            ]),
                        );
                        streamer.mark_meshed(*sec);
                        continue;
                    }
                    to_feed.push((*sec, streamer.section_version(*sec)));
                }
            }
            let sent = to_feed.len();
            if let Some(ref feeder) = self.mesh_feeder {
                feeder.send(to_feed);
            }
            self.mesh_inflight += sent;
            if !deferred.is_empty() {
                streamer.requeue_sections(&deferred);
            }
        }
        let _us_submit_done = _us_t0.elapsed();
        if std::env::var("METAVOX_FRAME_TIMING").is_ok() && _us_submit_done.as_millis() > 10 {
            eprintln!(
                "[USPIKE] total={:.1}ms integrate={:.1} unload={:.1} inflight={}",
                _us_submit_done.as_secs_f64() * 1000.0,
                _us_integrate.as_secs_f64() * 1000.0,
                _us_unload.as_secs_f64() * 1000.0,
                self.mesh_inflight
            );
        }
        if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
            let total = _us_t0.elapsed().as_secs_f64() * 1000.0;
            self._ft_us_integrate_sum += _us_integrate.as_secs_f64() * 1000.0;
            self._ft_us_upload_sum += _us_unload.as_secs_f64() * 1000.0;
            self._ft_us_total_sum += total;
            self._ft_us_count += 1;
            if self._ft_us_count % 600 == 0 {
                let n = self._ft_us_count as f64;
                eprintln!(
                    "[US] total={:.2}ms integrate={:.2}ms thru-upload={:.2}ms (count={})",
                    self._ft_us_total_sum / n,
                    self._ft_us_integrate_sum / n,
                    self._ft_us_upload_sum / n,
                    self._ft_us_count
                );
                self._ft_us_integrate_sum = 0.0;
                self._ft_us_upload_sum = 0.0;
                self._ft_us_total_sum = 0.0;
            }
        }
    }

    /// Drive remote-world rendering for a LAN connection. A remote client has
    /// no [`ChunkStreamer`] (the server is authoritative), so this mirrors MC's
    /// `ClientChunkCache` apply step + `SectionRenderDispatcher`: drain received
    /// column updates / block edits / unloads from the server, apply them to the
    /// shared world, and feed the mesh worker pool.
    fn update_remote_meshing(&mut self) {
        let is_remote = matches!(&self.server, Some(s) if !s.is_local());
        if !is_remote || self.shared_world.is_none() || self.renderer.is_none() {
            return;
        }

        // Build the mesh pool once the login seed is known (correct biome tint).
        if self.mesh_pool.is_none() {
            let seed = self.server.as_ref().and_then(|s| s.spawn_seed());
            if let Some(seed) = seed {
                let (_, mesh_workers) = worker_counts();
                self.mesh_pool = Some(MeshWorkerPool::new(
                    mesh_workers,
                    Arc::clone(&self.models),
                    Arc::clone(&self.atlas_uvs),
                    seed,
                    Arc::clone(&self.grass_pixels),
                    Arc::clone(&self.foliage_pixels),
                    self.state_models.clone(),
                ));
            }
        }
        if self.mesh_pool.is_none() {
            return;
        }

        let shared = self.shared_world.clone().unwrap();
        let cam = self.renderer.as_ref().unwrap().camera.position;
        let ccx = (cam.x / 16.0).floor() as i32;
        let ccz = (cam.z / 16.0).floor() as i32;
        self.mesh_pool.as_ref().unwrap().update_center((ccx, ccz));

        let (columns, edits, forgotten) = self.server.as_ref().unwrap().take_chunk_updates();

        // 1. Unload forgotten columns (MC `handleForgetLevelChunk`).
        if !forgotten.is_empty() {
            let mut sw = shared.write().unwrap();
            for (cx, cz) in forgotten {
                if let Some(col) = sw.world.get_column(cx, cz) {
                    for sec in col.sections() {
                        let key = [sec.origin[0] >> 4, sec.origin[1] >> 4, sec.origin[2] >> 4];
                        self.section_meshes.remove(&key);
                        self.remote_versions.remove(&key);
                    }
                }
                sw.world.remove_column(cx, cz);
                sw.heightmap.remove_column(cx, cz);
                self.remote_applied.remove(&(cx, cz));
            }
            drop(sw);
            self.occlusion.mark_dirty();
        }

        // 2. Incremental block edits (MC `setServerVerifiedBlockState`).
        if !edits.is_empty() {
            let mut sw = shared.write().unwrap();
            let mut affected: Vec<[i32; 3]> = Vec::new();
            for (pos, id) in edits {
                let state = metavox_core::block::BlockState::new(
                    metavox_core::block::BlockId(id),
                    0,
                );
                if !sw.set_block(pos[0], pos[1], pos[2], state) {
                    continue;
                }
                for sx in ((pos[0] - 1) >> 4)..=((pos[0] + 1) >> 4) {
                    for sy in ((pos[1] - 1) >> 4)..=((pos[1] + 1) >> 4) {
                        for sz in ((pos[2] - 1) >> 4)..=((pos[2] + 1) >> 4) {
                            affected.push([sx, sy, sz]);
                        }
                    }
                }
            }
            drop(sw);
            for sec in affected {
                self.enqueue_remote_section(sec);
            }
            self.occlusion.mark_dirty();
        }

        // 3. Full column (re)builds (MC `replaceWithPacketData`).
        let mut new_cols: Vec<(i32, i32)> = Vec::new();
        if !columns.is_empty() {
            let mut sw = shared.write().unwrap();
            for (key, column, gen) in columns.into_iter() {
                if self.remote_applied.get(&key).copied() == Some(gen) {
                    continue;
                }
                self.remote_applied.insert(key, gen);
                sw.heightmap.add_column(&column);
                sw.world.add_column(column);
                sw.light_new_column(key.0, key.1);
                new_cols.push(key);
            }
            drop(sw);
            for (cx, cz) in new_cols {
                self.enqueue_remote_column(cx, cz);
                self.enqueue_remote_neighbors(cx, cz);
            }
            self.occlusion.mark_dirty();
        }

        // 4. Upload completed compiles (MC `uploadAllPendingUploads`).
        let drained = self.mesh_pool.as_ref().unwrap().drain();
        self.mesh_inflight = self.mesh_inflight.saturating_sub(drained.len());
        let results: Vec<_> = drained
            .into_iter()
            .filter(|r| self.remote_versions.get(&r.key).copied() == Some(r.version))
            .collect();
        if !results.is_empty() {
            let device = &self.renderer.as_ref().unwrap().gpu.device;
            for result in results {
                let old = self.section_meshes.remove(&result.key);
                let sm = SectionMesh::from_compiled(
                    device,
                    Some(&self.renderer.as_ref().unwrap().gpu.queue),
                    result.compiled,
                    old,
                );
                self.section_meshes.insert(result.key, sm);
            }
            self.occlusion.mark_dirty();
        }

        // 5. Submit new compile jobs under the same in-flight budget as the
        //    streaming path (MC `SectionRenderDispatcher`: no per-frame cap,
        //    concurrency bounded by the compile pool). Jobs are grouped by
        //    column with one shared snapshot; empty sections are skipped.
        let queue = std::mem::take(&mut self.remote_mesh_queue);
        let pool = self.mesh_pool.as_ref().unwrap();
        let in_flight_cap = (pool.worker_count() * IN_FLIGHT_PER_WORKER).max(8);
        let budget = in_flight_cap.saturating_sub(self.mesh_inflight);
        let mut submitted = false;
        let mut requeue: Vec<[i32; 3]> = Vec::new();
        let mut deferred: Vec<[i32; 3]> = Vec::new();
        let (head, tail) = if queue.len() > budget {
            (queue[..budget].to_vec(), queue[budget..].to_vec())
        } else {
            (queue, Vec::new())
        };
        requeue.extend(tail);
        if !head.is_empty() {
            let mut jobs: Vec<(MeshJob, bool)> = Vec::new();
            {
                let sw = shared.read().unwrap();
                let mut by_col: std::collections::HashMap<(i32, i32), Vec<[i32; 3]>> =
                    std::collections::HashMap::new();
                for sec in &head {
                    by_col.entry((sec[0], sec[2])).or_default().push(*sec);
                }
                for ((sx, sz), secs) in by_col {
                    let Some(column) = sw.world.get_column(sx, sz) else { continue };
                    let light_pending = self.light_worker.as_ref().map_or(false, |lw| {
                        lw.is_pending(sx, sz)
                            || (-1..=1).any(|dx| {
                                (-1..=1).any(|dz| lw.is_pending(sx + dx, sz + dz))
                            })
                    });
                    if light_pending {
                        deferred.extend(secs);
                        continue;
                    }
                    let snapshot = Arc::new(snapshot_column_region(&sw.world, sx, sz));
                    for sec in secs {
                        let [sx, sy, sz] = sec;
                        let origin = [sx * 16, sy * 16, sz * 16];
                        let Some(section) = column.sections().iter().find(|s| s.origin == origin)
                        else {
                            continue;
                        };
                        let version = self.remote_versions.get(&sec).copied().unwrap_or(0);
                        jobs.push((
                            MeshJob {
                                version,
                                snapshot: Arc::clone(&snapshot),
                                section: section.clone(),
                                key: sec,
                            },
                            section.is_empty(),
                        ));
                    }
                }
            }
            for (job, empty) in jobs {
                if empty {
                    let [sx, sy, sz] = job.key;
                    let origin = [sx * 16, sy * 16, sz * 16];
                    self.section_meshes.insert(
                        job.key,
                        SectionMesh::empty_placeholder([
                            origin[0] as f32,
                            origin[1] as f32,
                            origin[2] as f32,
                            origin[0] as f32 + 16.0,
                            origin[1] as f32 + 16.0,
                            origin[2] as f32 + 16.0,
                        ]),
                    );
                } else {
                    pool.submit(job);
                    self.mesh_inflight += 1;
                    submitted = true;
                }
            }
        }
        if !deferred.is_empty() {
            requeue.extend(deferred);
        }
        if !requeue.is_empty() {
            self.remote_mesh_queue.extend(requeue);
        }
        if submitted {
            self.occlusion.mark_dirty();
        }
    }

    /// Queue a remote section for (re-)meshing, bumping its mesh version so any
    /// in-flight compile snapshotted earlier is discarded as stale.
    fn enqueue_remote_section(&mut self, sec: [i32; 3]) {
        *self.remote_versions.entry(sec).or_insert(0) += 1;
        if !self.remote_mesh_queue.contains(&sec) {
            self.remote_mesh_queue.push(sec);
        }
    }

    /// Queue every section of a received column for meshing.
    fn enqueue_remote_column(&mut self, cx: i32, cz: i32) {
        let sys: Vec<i32> = self
            .shared_world
            .as_ref()
            .and_then(|s| {
                let guard = s.read().unwrap();
                guard
                    .world
                    .get_column(cx, cz)
                    .map(|c| c.sections().iter().map(|s| s.origin[1] >> 4).collect())
            })
            .unwrap_or_default();
        for sy in sys {
            self.enqueue_remote_section([cx, sy, cz]);
        }
    }

    /// Queue the loaded horizontal neighbors of a column (their boundary-face
    /// culling + AO now depend on the new column).
    fn enqueue_remote_neighbors(&mut self, cx: i32, cz: i32) {
        let mut neighbors: Vec<(i32, i32)> = Vec::new();
        for dx in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                neighbors.push((cx + dx, cz + dz));
            }
        }
        for (nx, nz) in neighbors {
            if self.remote_applied.contains_key(&(nx, nz)) {
                self.enqueue_remote_column(nx, nz);
            }
        }
    }

    fn refresh_world_list(&mut self) {
        self.world_list = self.world_manager.list_worlds();
        self.select_ctx.world_names = self.world_list.iter().map(|w| w.name.clone()).collect();
        self.select_ctx.world_last_played = self
            .world_list
            .iter()
            .map(|w| format_last_played(w.last_played))
            .collect();
        self.select_ctx.world_seeds = self.world_list.iter().map(|w| w.seed).collect();
        self.select_ctx.world_dirs = self
            .world_list
            .iter()
            .map(|w| w.directory_name.clone())
            .collect();
        self.select_ctx.selected_index = None;
        self.select_ctx.search_query.clear();
    }

    fn render(&mut self) {
        // ── State updates that need &mut self (before renderer borrow) ──
        let _t_frame_start = std::time::Instant::now();

        let prev = self.screen;

        // Debug auto-start: load the most recently modified existing save
        // (mirrors the SelectWorld flow) on the first frame.
        if self.auto_start_requested {
            self.auto_start_requested = false;
            // Debug: METAVOX_AUTOSTART=create opens the CreateWorld flow with
            // a random seed (prints the seed + spawn) — verifies per-create
            // randomness headlessly.
            if std::env::var("METAVOX_AUTOSTART").as_deref() == Ok("create") {
                // Debug: create a fresh world with a random seed headlessly.
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let name = format!("autotest{}", ts % 1000000);
                let seed = ts as u64;
                eprintln!("[CREATE] name={name} seed={seed}");
                self.begin_start_world(
                    seed,
                    ChunkWorld::empty(),
                    Vec::new(),
                    LoadKind::Create { name, seed },
                );
                self.screen = AppScreen::Loading;
                self.refresh_world_list();
            } else if std::env::var("METAVOX_AUTOSTART").as_deref() == Ok("menu") {
                self.screen = AppScreen::SelectWorld;
                self.prev_screen = AppScreen::Title;
                self.refresh_world_list();
            } else {
            self.screen = AppScreen::Loading;
            self.prev_screen = AppScreen::SelectWorld;
            self.refresh_world_list();
            let summary = self
                .world_list
                .iter()
                .filter(|w| !w.directory_name.starts_with("autotest"))
                .min_by_key(|w| {
                    std::fs::metadata(self.world_manager.saves_dir().join(&w.directory_name).join("level.dat"))
                        .and_then(|m| m.modified())
                        .map(|t| t.elapsed().unwrap_or(std::time::Duration::ZERO))
                        .unwrap_or(std::time::Duration::MAX)
                })
                .or_else(|| self.world_list.first())
                .cloned();
            if let Some(summary) = summary {
                tracing::info!("AUTOSTART: loading world '{}'", summary.directory_name);
                self.game_mode = summary.game_mode;
                // Debug: force a game mode (METAVOX_GAMEMODE=creative|spectator|adventure|survival)
                if let Ok(m) = std::env::var("METAVOX_GAMEMODE") {
                    self.game_mode = match m.as_str() {
                        "creative" => GameMode::Creative,
                        "spectator" => GameMode::Spectator,
                        "adventure" => GameMode::Adventure,
                        _ => GameMode::Survival,
                    };
                }
                let seed = summary.seed;
                let dir = summary.directory_name.clone();
                self.current_world_dir = Some(dir.clone());
                self.io_worker = Some(crate::io_worker::ChunkIoWorker::new(
                    self.world_manager.region_dir(&dir),
                ));
                let saves_dir = self.world_manager.saves_dir().to_path_buf();
                let dir_clone = dir.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let wm = WorldManager::with_saves_dir(saves_dir);
                    let _ = tx.send(wm.load_world(&dir_clone));
                });
                let phase_dir = dir.clone();
                self.loading = Some(LoadingState {
                    kind: LoadKind::Load { dir },
                    phase: LoadPhase::LoadingFromDisk { rx, seed, dir: phase_dir },
                    max_progress: 0.0,
                });
            }
            }
        }

        // egui frame start
        let raw_input = self.egui_state.take_egui_input(&self.window);

        let mut screen = self.screen;
        let mut set_cursor: Option<bool> = None;
        // Set when a world was deleted/renamed; refresh the list afterwards.
        let mut worlds_changed = false;

        // Clone context data so the closure can mutate it without borrowing self
        let mut select_ctx = self.select_ctx.clone();
        let mut create_ctx = self.create_ctx.clone();
        let loading_ctx = match &mut self.loading {
            Some(l) => Some(l.ctx(self.streamer.as_ref())),
            None => None,
        };

        // Pre-extract HUD data from the server snapshot.
        let (hud_hotbar, hud_selected) = {
            let inv = &self.cached_snapshot.inventory;
            let items: Vec<metavox_core::item::ItemStack> = (0..9)
                .map(|i| inv.get(i).cloned().unwrap_or_default())
                .collect();
            (items, inv.selected_slot())
        };
        let hud_durability: Vec<f32> = hud_hotbar
            .iter()
            .map(|stack| {
                let max = self
                    .item_registry
                    .get(&stack.item)
                    .map(|p| p.durability as i32)
                    .unwrap_or(0);
                if max <= 0 || stack.is_empty() {
                    -1.0
                } else {
                    stack.durability_fraction(max)
                }
            })
            .collect();
        // MC `ItemCooldowns.getCooldownPercent` per hotbar slot (0 = ready).
        let hud_cooldowns: Vec<f32> = hud_hotbar
            .iter()
            .map(|stack| {
                crate::inventory_ui::cooldown_percent(
                    stack,
                    &self.item_registry,
                    &self.cached_snapshot.player_cooldowns,
                )
                .unwrap_or(0.0)
            })
            .collect();
        let (hud_health, hud_max_health) = (
            self.cached_snapshot.player_health,
            self.cached_snapshot.player_max_health,
        );
        let (hud_food, hud_saturation) = (
            self.cached_snapshot.player_food,
            self.cached_snapshot.player_saturation,
        );
        let (hud_xp_level, hud_xp_progress) = (
            self.cached_snapshot.player_xp_level,
            self.cached_snapshot.player_xp_progress,
        );
        let hud_game_mode: u8 = match self.game_mode {
            GameMode::Creative => 1,
            GameMode::Survival => 0,
            GameMode::Adventure => 2,
            GameMode::Spectator => 3,
        };
        let debug_info = if self.debug_overlay { Some(self.get_debug_info()) } else { None };

        // MC GUI scale (Window.calculateScale): `guiScale=0` (auto) picks the
        // largest `j` with `floor(w/(j+1)) >= 320 && floor(h/(j+1)) >= 240`;
        // a user value stops the ascent at `j == user`. egui's zoom factor
        // then scales every widget/font/icon uniformly, same as MC's
        // guiScaledWidth/Height model (GUI logical resolution = size/j).
        // Recomputing every frame would let displayscale jitter flip the UI
        // size (flickering menus); update only when the framebuffer size
        // moved.
        self.update_gui_zoom();

        let full_output = self.egui_ctx.run(raw_input, |ctx| {
            match screen {
                AppScreen::Title => {
                    if let Some(new_screen) = crate::ui::render_title_screen(ctx) {
                        screen = new_screen;
                    }
                }
                AppScreen::SelectWorld => {
                    let result =
                        crate::ui::render_select_world_screen(ctx, &mut select_ctx);
                    if let Some(new_screen) = result.screen {
                        screen = new_screen;
                        if new_screen == AppScreen::Playing {
                            set_cursor = Some(false);
                        }
                    }
                    // Recreate (MC `RecreateWorldDataScreen`): open the create
                    // screen prefilled with the world's seed + name.
                    if let Some(i) = result.recreate {
                        if let Some(summary) = self.world_list.get(i) {
                            create_ctx.seed = summary.seed.to_string();
                            create_ctx.world_name = summary.name.clone();
                            screen = AppScreen::CreateWorld;
                        }
                    }
                    if let Some(i) = result.delete_confirmed {
                        if let Some(dir) = select_ctx.world_dirs.get(i) {
                            if self.world_manager.delete_world(dir) {
                                select_ctx.error.clear();
                            } else {
                                select_ctx.error =
                                    format!("Failed to delete world '{}'", dir);
                            }
                        }
                        worlds_changed = true;
                    }
                    if let Some((i, new_name)) = result.rename_requested {
                        if let Some(dir) = select_ctx.world_dirs.get(i) {
                            match self.world_manager.rename_world(dir, &new_name) {
                                Ok(()) => select_ctx.error.clear(),
                                Err(e) => select_ctx.error = e,
                            }
                        }
                        worlds_changed = true;
                    }
                    if let Some(i) = result.open_folder {
                        if let Some(dir) = select_ctx.world_dirs.get(i) {
                            // Best-effort: open the save folder in the system
                            // file manager (MC opens the platform explorer).
                            open_world_folder(self.world_manager.saves_dir().join(dir));
                        }
                    }
                }
                AppScreen::Multiplayer => {
                    // Start the LAN detector while on this screen (MC init()).
                    if self.mp_detector.is_none() {
                        if let Ok(det) =
                            crate::net::lan::start_detector(self.mp_server_list.clone())
                        {
                            self.mp_detector = Some(det);
                        }
                    }
                    // Drain discovered servers (MC tick(): takeDirtyServers).
                    if let Some(dirty) = self.mp_server_list.take_dirty_servers() {
                        self.mp_servers = dirty
                            .into_iter()
                            .map(|s| crate::ui::MpServerEntry { motd: s.motd, address: s.address })
                            .collect();
                    }
                    if let Some(action) =
                        crate::ui::render_multiplayer_screen(ctx, &mut self.mp_ctx, &self.mp_servers)
                    {
                        match action {
                            crate::ui::MpAction::Join(addr) => {
                                match crate::net::transport::RemoteServer::connect(&addr, "Player")
                                {
                                    Ok(remote) => {
                                        self.mp_ctx.error.clear();
                                        if let Some(det) = self.mp_detector.take() {
                                            drop(det);
                                        }
                                        // Prepare client-side rendering for the
                                        // authoritative world (MC ClientLevel).
                                        self.shared_world = Some(Arc::new(RwLock::new(
                                            SharedWorld::new(ChunkWorld::empty()),
                                        )));
                                        self.section_meshes.clear();
                                        self.remote_applied.clear();
                                        self.remote_versions.clear();
                                        self.remote_mesh_queue.clear();
                                        self.occlusion.mark_dirty();
                                        self.server = Some(Box::new(remote));
                                        screen = AppScreen::Playing;
                                        set_cursor = Some(false);
                                    }
                                    Err(e) => {
                                        self.mp_ctx.error =
                                            format!("Couldn't connect: {}", e);
                                    }
                                }
                            }
                            crate::ui::MpAction::Back => {
                                if let Some(det) = self.mp_detector.take() {
                                    drop(det);
                                }
                                screen = AppScreen::Title;
                            }
                        }
                    }
                }
                AppScreen::CreateWorld => {
                    if let Some(new_screen) =
                        crate::ui::render_create_world_screen(ctx, &mut create_ctx)
                    {
                        screen = new_screen;
                        if new_screen == AppScreen::Playing {
                            set_cursor = Some(false);
                        }
                    }
                }
                AppScreen::Loading => {
                    if let Some(ref lctx) = loading_ctx {
                        crate::ui::render_loading_screen(ctx, lctx);
                    }
                }
                AppScreen::Paused => {
                    let can_open_lan = self
                        .server
                        .as_ref()
                        .map(|s| s.is_local())
                        .unwrap_or(false)
                        && !self.lan_published;
                    if let Some(new_screen) = crate::ui::render_pause_screen(ctx, can_open_lan) {
                        screen = new_screen;
                        if new_screen == AppScreen::Title || new_screen == AppScreen::Playing {
                            set_cursor = Some(false);
                        }
                    }
                }
                AppScreen::ShareToLan => {
                    if let Some(action) =
                        crate::ui::render_share_to_lan_screen(ctx, &mut self.share_to_lan_ctx)
                    {
                        match action {
                            crate::ui::ShareToLanAction::Start { port, .. } => {
                                let port = port.unwrap_or(0);
                                if let Some(ref server) = self.server {
                                    server.send(crate::server::ServerCommand::PublishLan {
                                        port,
                                        motd: "metavox world".to_string(),
                                    });
                                }
                                self.lan_published = true;
                                // MC SystemToast: "Local Game Hosted" with the port.
                                self.system_toasts.push(crate::advancement_ui::SystemToast {
                                    title: "Local Game Hosted".into(),
                                    description: if port > 0 { format!("Port {}", port) } else { String::new() },
                                    time_remaining: 5.0,
                                });
                                screen = AppScreen::Playing;
                                set_cursor = Some(true);
                            }
                            crate::ui::ShareToLanAction::Cancel => {
                                screen = AppScreen::Paused;
                            }
                        }
                    }
                }
                AppScreen::GameModeSwitcher => {
                    let current_mode = match self.game_mode {
                        GameMode::Creative => 0,
                        GameMode::Survival => 1,
                        GameMode::Adventure => 2,
                        GameMode::Spectator => 3,
                    };
                    let mut gctx = crate::ui::GameModeSwitcherCtx { selected: current_mode };
                    if let Some((new_screen, selected_mode)) =
                        crate::ui::render_game_mode_switcher(ctx, &mut gctx, current_mode)
                    {
                        screen = new_screen;
                        if let Some(mode) = selected_mode {
                            self.game_mode = match mode {
                                0 => GameMode::Creative,
                                1 => GameMode::Survival,
                                2 => GameMode::Adventure,
                                3 => GameMode::Spectator,
                                _ => GameMode::Survival,
                            };
                        }
                    }
                    // Release F3 confirms selection and returns to game
                    if !self.debug_key_held {
                        self.game_mode = match gctx.selected {
                            0 => GameMode::Creative,
                            1 => GameMode::Survival,
                            2 => GameMode::Adventure,
                            3 => GameMode::Spectator,
                            _ => GameMode::Survival,
                        };
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::Options => {
                    let mut octx = self.options_ctx.clone();
                    octx.return_screen = if self.prev_screen == AppScreen::Title {
                        AppScreen::Title
                    } else {
                        AppScreen::Paused
                    };
                    // Sync the MC telemetry opt-in (the Options toggle drives
                    // the Telemetry recorder's consent flag).
                    octx.telemetry_enabled = self.telemetry.enabled();
                    if let Some(new_screen) =
                        crate::ui::render_options_screen(ctx, &mut octx, &mut self.options)
                    {
                        self.options.save(&crate::world::game_dir());
                        screen = new_screen;
                    }
                    self.telemetry.set_enabled(octx.telemetry_enabled);
                    self.options_ctx = octx;
                }
                AppScreen::Inventory => {
                    if let Some(container) = self.inventory_container.as_mut() {
                        // Mirror the authoritative server menu (MC
                        // `ClientboundContainerSetContentPacket`).
                        mirror_server_menu(
                            &mut container.container,
                            self.cached_snapshot.container_menu.as_ref(),
                            None,
                        );
                        // Middle-click CLONE is creative-only (MC
                        // `hasInfiniteMaterials`); cooldown overlays from the
                        // server snapshot.
                        container.container.allow_clone = self.game_mode == GameMode::Creative;
                        container.container.cooldowns = self.cached_snapshot.player_cooldowns.clone();
                        let action = crate::inventory_ui::render_inventory_screen(
                            ctx,
                            container,
                            &self.item_registry,
                            &self.recipe_manager,
                            &mut self.recipe_book,
                            &self.item_tags,
                            &mut self.recipe_book_open,
                            self.item_icons.as_ref(),
                            self.gui_tex.as_ref(),
                        );
                        // Forward the clicks applied this frame (MC
                        // `handleInventoryMouseClick`).
                        forward_pending_clicks(&mut container.container, self.server.as_deref());
                        // Forward a recipe-book fill (MC
                        // `ServerboundPlaceRecipePacket` → `ServerPlaceRecipe`).
                        if let Some(grid) = container.container.pending_recipe_grid.take() {
                            if let Some(ref server) = self.server {
                                server.send(crate::server::ServerCommand::PlaceRecipe { grid });
                            }
                        }
                        match action {
                            crate::inventory_ui::InventoryAction::Close => {
                                // The server menu is authoritative: closing just
                                // sends `ContainerClose`; the server runs
                                // `removed()` (carried → inventory) and flushes.
                                if let Some(container_owned) = self.inventory_container.take() {
                                    if let Some(ref server) = self.server {
                                        server.send(
                                            crate::server::ServerCommand::ContainerClose {
                                                menu_id: container_owned.container.menu_id,
                                            },
                                        );
                                    }
                                }
                                screen = AppScreen::Playing;
                                set_cursor = Some(true);
                            }
                            // MC `InventoryScreen` green hand button → the
                            // creative inventory (only when in creative).
                            crate::inventory_ui::InventoryAction::OpenCreative => {
                                self.creative_state.tab = 0;
                                self.creative_state.search.clear();
                                self.creative_state.scroll = 0.0;
                                screen = AppScreen::CreativeInventory;
                                set_cursor = Some(false);
                            }
                            // Non-slot click with a carried stack → return it
                            // to the inventory (MC `-999`).
                            crate::inventory_ui::InventoryAction::DropCarried => {
                                if let Some(container) = self.inventory_container.as_mut() {
                                    return_carried_to_inventory(
                                        &mut container.container,
                                        &self.cached_snapshot.inventory,
                                        self.server.as_deref(),
                                    );
                                }
                            }
                            _ => {}
                        }
                    } else {
                        screen = AppScreen::Playing;
                    }
                }
                AppScreen::CraftingTable => {
                    let mut close_crafting = false;
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let snap = crate::crafting_ui::render_crafting_ui(
                            ui,
                            &mut self.crafting_state,
                            &self.recipe_manager,
                            &self.cached_snapshot.maps,
                            &self.item_registry,
                            &self.item_tags,
                            &self.cached_snapshot.inventory,
                            self.item_icons.as_ref(),
                            self.gui_tex.as_ref(),
                        );
                        let give_back = snap.give_back;
                        let close = snap.close;
                        let crafted = snap.crafted;
                        // MC `ItemStack.onCraftedBy` → ITEM_CRAFTED.
                        if !crafted.is_empty() {
                            if let Some(ref server) = self.server {
                                for (item, count) in crafted {
                                    server.send(crate::server::ServerCommand::CraftResult {
                                        item,
                                        count,
                                    });
                                }
                            }
                        }
                        if !give_back.is_empty() {
                            if let Some(ref server) = self.server {
                                let mut inv = self.cached_snapshot.inventory.clone();
                                for stack in give_back {
                                    inv.add_item(stack);
                                }
                                server.send(crate::server::ServerCommand::SetInventory(inv));
                            }
                        }
                        if close {
                            close_crafting = true;
                        }
                    });
                    if close_crafting {
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::Furnace => {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.heading("Furnace");
                            ui.add_space(8.0);
                            let fs = &self.furnace_state;
                            ui.label(format!(
                                "Input: {}",
                                if fs.input().is_empty() { "[ ]".to_string() } else { format!("[{} x{}]", fs.input().item.path(), fs.input().count) }
                            ));
                            ui.label(format!(
                                "Fuel: {}",
                                if fs.fuel_item().is_empty() { "[ ]".to_string() } else { format!("[{} x{}]", fs.fuel_item().item.path(), fs.fuel_item().count) }
                            ));
                            // Flame indicator
                            let flame_h = (fs.fuel_progress() * 14.0) as u32;
                            ui.label(format!("🔥 {}", "█".repeat(flame_h as usize)));
                            // Cook progress bar
                            ui.add(
                                egui::ProgressBar::new(fs.cook_progress())
                                    .text(format!("{:.0}%", fs.cook_progress() * 100.0)),
                            );
                            ui.add_space(4.0);
                            ui.label(format!(
                                "Result: {}",
                                if fs.result().is_empty() { "[ ]".to_string() } else { format!("[{} x{}]", fs.result().item.path(), fs.result().count) }
                            ));
                            ui.add_space(8.0);
                            if ui.button("Close").clicked() {
                                screen = AppScreen::Playing;
                                set_cursor = Some(true);
                            }
                        });
                    });
                }
                AppScreen::BlastFurnace | AppScreen::Smoker => {
                    let title = if self.screen == AppScreen::BlastFurnace {
                        "Blast Furnace"
                    } else {
                        "Smoker"
                    };
                    let action = crate::ui::render_furnace_screen(
                        ctx,
                        title,
                        &mut self.furnace_state,
                        &self.recipe_manager,
                        self.inventory_container.as_mut().unwrap(),
                        &self.item_registry,
                        self.item_icons.as_ref(),
                        self.gui_tex.as_ref(),
                    );
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                    if matches!(action, crate::inventory_ui::InventoryAction::DropCarried) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            return_carried_to_inventory(
                                &mut container.container,
                                &self.cached_snapshot.inventory,
                                self.server.as_deref(),
                            );
                        }
                    }
                }
                AppScreen::Hopper | AppScreen::Dispenser | AppScreen::ShulkerBox => {
                    if self.block_container_ui.is_none() {
                        let kind = match self.screen {
                            AppScreen::Hopper => "hopper",
                            AppScreen::Dispenser => "dispenser",
                            _ => "shulker_box",
                        };
                        let n = crate::ui::BlockContainerUi::container_slots(kind);
                        let mut ui_state = crate::ui::BlockContainerUi {
                            pos: [0, 0, 0],
                            kind: kind.to_string(),
                            container: crate::container::Container::new(
                                vec![crate::container::Slot::new(); n],
                            ),
                        };
                        // Number-key SWAP needs the player hotbar offset, and
                        // middle-click CLONE is creative-only.
                        ui_state.container.hotbar_start = Some(ui_state.hotbar_start());
                        ui_state.container.allow_clone = self.game_mode == GameMode::Creative;
                        ui_state.container.cooldowns = self.cached_snapshot.player_cooldowns.clone();
                        // Prefer the server-synced container for the block the
                        // player last used (MC container menu sync).
                        let inv = &self.cached_snapshot.container_inventories;
                        if let Some((pos, slots)) = inv.iter().next() {
                            ui_state.pos = *pos;
                            for (i, slot) in slots.iter().enumerate().take(n) {
                                ui_state.container.slots[i].item = slot.clone();
                            }
                        }
                        self.block_container_ui = Some(ui_state);
                    }
                    // Mirror the authoritative server menu for this block.
                    if let Some(ui_state) = self.block_container_ui.as_mut() {
                        let pos = ui_state.pos;
                        mirror_server_menu(
                            &mut ui_state.container,
                            self.cached_snapshot.container_menu.as_ref(),
                            Some(pos),
                        );
                    }
                    let action = crate::ui::render_block_container_screen(
                        ctx,
                        self.block_container_ui.as_mut().unwrap(),
                        &self.item_registry,
                     self.item_icons.as_ref(),
                    self.gui_tex.as_ref(),
                    );
                    // Forward the clicks applied this frame.
                    if let Some(ui_state) = self.block_container_ui.as_mut() {
                        forward_pending_clicks(&mut ui_state.container, self.server.as_deref());
                    }
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        // The server owns the menu: close it and let `removed()`
                        // flush the container + player regions and the cursor.
                        if let Some(ui_state) = self.block_container_ui.take() {
                            if let Some(ref server) = self.server {
                                server.send(crate::server::ServerCommand::ContainerClose {
                                    menu_id: ui_state.container.menu_id,
                                });
                            }
                        }
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                    if matches!(action, crate::inventory_ui::InventoryAction::DropCarried) {
                        if let Some(ui_state) = self.block_container_ui.as_mut() {
                            // MC `-999`: the cursor stack returns to the
                            // inventory via the server menu click.
                            ui_state.container.clicked(
                                -999,
                                0,
                                crate::container::ClickType::Pickup,
                            );
                            forward_pending_clicks(&mut ui_state.container, self.server.as_deref());
                        }
                    }
                }
                AppScreen::Merchant => {
                    if self.merchant_state.is_none() {
                        self.merchant_state = Some(crate::ui::MerchantState::from_tuples(
                            &self.cached_snapshot.merchant_offers,
                        ));
                    }
                    let action = crate::ui::render_merchant_screen(
                        ctx,
                        self.merchant_state.as_mut().unwrap(),
                        self.inventory_container.as_mut().unwrap(),
                        &self.item_registry,
                     self.item_icons.as_ref(),
                    self.gui_tex.as_ref(),
                    );
                    if let Some(container) = self.inventory_container.as_mut() {
                        container.container.allow_clone = self.game_mode == GameMode::Creative;
                        container.container.cooldowns = self.cached_snapshot.player_cooldowns.clone();
                    }
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                        self.merchant_state = None;
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                    if matches!(action, crate::inventory_ui::InventoryAction::DropCarried) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            return_carried_to_inventory(
                                &mut container.container,
                                &self.cached_snapshot.inventory,
                                self.server.as_deref(),
                            );
                        }
                    }
                }
                AppScreen::Grindstone => {
                    let action = crate::ui::render_grindstone_screen(
                        ctx,
                        &mut self.grindstone_state,
                        &self.enchant_registry,
                        self.inventory_container.as_mut().unwrap(),
                        &self.item_registry,
                     self.item_icons.as_ref(),
                    self.gui_tex.as_ref(),
                    );
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::Stonecutter => {
                    let action = crate::ui::render_stonecutter_screen(
                        ctx,
                        &mut self.stonecutter_state,
                        &self.recipe_manager,
                        &self.item_tags,
                        self.inventory_container.as_mut().unwrap(),
                        &self.item_registry,
                     self.item_icons.as_ref(),
                    self.gui_tex.as_ref(),
                    );
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::Loom => {
                    let action = crate::ui::render_loom_screen(
                        ctx,
                        &mut self.loom_state,
                        self.inventory_container.as_mut().unwrap(),
                        &self.item_registry,
                     self.item_icons.as_ref(),
                    self.gui_tex.as_ref(),
                    );
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::EnchantingTable => {
                    let xp_level = self.cached_snapshot.player_xp_level;
                    let action = crate::ui::render_enchant_screen(
                        ctx,
                        &mut self.enchant_state,
                        &self.enchant_registry,
                        &self.item_tags,
                        self.inventory_container.as_mut().unwrap(),
                        xp_level,
                        &self.item_registry,
                     self.item_icons.as_ref(),
                    self.gui_tex.as_ref(),
                    );
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::BrewingStand => {
                    let action = crate::ui::render_brewing_screen(
                        ctx,
                        &mut self.brewing_state,
                        self.inventory_container.as_mut().unwrap(),
                        &self.item_registry,
                     self.item_icons.as_ref(),
                    self.gui_tex.as_ref(),
                    );
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::Beacon => {
                    let action = crate::ui::render_beacon_screen(
                        ctx,
                        &mut self.beacon_state,
                        self.inventory_container.as_mut().unwrap(),
                        &self.item_registry,
                     self.item_icons.as_ref(),
                    self.gui_tex.as_ref(),
                    );
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::HorseInventory => {
                    if self.horse_ui_state.is_none() {
                        let (slots, has_chest) = self
                            .cached_snapshot
                            .horse_inventory
                            .clone()
                            .unwrap_or((Vec::new(), false));
                        self.horse_ui_state = Some(crate::ui::HorseUiState::new(
                            slots,
                            has_chest,
                            &self.cached_snapshot.inventory,
                        ));
                    }
                    let action = crate::ui::render_horse_inventory_screen(
                        ctx,
                        self.horse_ui_state.as_mut().unwrap(),
                        &self.item_registry,
                     self.item_icons.as_ref(),
                    self.gui_tex.as_ref(),
                    );
                    if matches!(action, crate::inventory_ui::InventoryAction::Close) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                        self.horse_ui_state = None;
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::CreativeInventory => {
                    if let Some(container) = self.inventory_container.as_mut() {
                        // Creative screen: CLONE (middle-click) is enabled.
                        container.container.allow_clone = true;
                        let action = crate::ui::render_creative_screen(
                            ctx,
                            &mut self.creative_state,
                            container,
                            self.cached_snapshot.inventory.selected_slot(),
                            &self.item_registry,
                            self.item_icons.as_ref(),
                            &self.creative_tabs,
                            self.gui_tex.as_ref(),
                        );
                        if let Some(ns) = crate::ui::route_creative_screen(action) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                            screen = ns;
                            set_cursor = Some(true);
                        }
                    }
                }
                AppScreen::Anvil => {
                    if let Some(container) = self.inventory_container.as_mut() {
                        let action = crate::ui::render_anvil_screen(
                            ctx,
                            &mut self.anvil_state,
                            container,
                            &self.item_registry,
                            &self.enchant_registry,
                            self.item_icons.as_ref(),
                        self.gui_tex.as_ref(),
                        );
                        if let Some(ns) = crate::ui::route_anvil_screen(action) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                            screen = ns;
                            set_cursor = Some(true);
                        }
                    }
                }
                AppScreen::Cartography => {
                    if let Some(container) = self.inventory_container.as_mut() {
                        let action = crate::ui::render_cartography_screen(
                            ctx,
                            &mut self.map_state,
                            container,
                            &self.item_registry,
                            &self.cached_snapshot.maps,
                            self.item_icons.as_ref(),
                        self.gui_tex.as_ref(),
                        );
                        if let Some(ns) = crate::ui::route_cartography_screen(action) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                            screen = ns;
                            set_cursor = Some(true);
                        }
                    }
                }
                AppScreen::Smithing => {
                    if let Some(container) = self.inventory_container.as_mut() {
                        let action = crate::ui::render_smithing_screen(
                            ctx,
                            &mut self.smithing_state,
                            container,
                            &self.item_registry,
                         self.item_icons.as_ref(),
                        self.gui_tex.as_ref(),
                        );
                        if let Some(ns) = crate::ui::route_smithing_screen(action) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                            screen = ns;
                            set_cursor = Some(true);
                        }
                    }
                }
                AppScreen::Crafter => {
                    if let Some(container) = self.inventory_container.as_mut() {
                        let action = crate::ui::render_crafter_screen(
                            ctx,
                            &mut self.crafter_ui_state,
                            container,
                            &self.item_registry,
                            &self.recipe_manager,
                            self.item_icons.as_ref(),
                        self.gui_tex.as_ref(),
                        );
                        if let Some(ns) = crate::ui::route_crafter_screen(action) {
                        if let Some(container) = self.inventory_container.as_mut() {
                            write_back_inventory(container, &self.cached_snapshot.inventory, self.server.as_deref());
                            container.from_inventory(&self.cached_snapshot.inventory);
                        }
                            screen = ns;
                            set_cursor = Some(true);
                        }
                    }
                }
                AppScreen::DataPacks => {
                    let packs =
                        crate::ui::datapacks_from_disk(Some(&crate::world::game_dir()));
                    let ns = crate::ui::render_datapack_screen(ctx, &packs, AppScreen::Paused);
                    if ns != AppScreen::DataPacks {
                        screen = ns;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::Telemetry => {
                    let mut enabled = self.telemetry.enabled();
                    let events = self.telemetry.events_snapshot();
                    if crate::ui::render_telemetry_screen(ctx, &mut enabled, &events) {
                        self.telemetry.set_enabled(enabled);
                        screen = AppScreen::Paused;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::Advancements => {
                    let close = crate::advancement_ui::render_advancement_screen(
                        ctx,
                        &self.advancement_manager,
                        &self.player_advancements,
                        &mut self.advancement_tab,
                    );
                    if close {
                        screen = AppScreen::Playing;
                        set_cursor = Some(true);
                    }
                }
                AppScreen::Stats => {
                    let close = crate::ui::render_stats_screen(
                        ctx,
                        &self.cached_snapshot.stats,
                        &mut self.stats_tab,
                        &self.item_registry,
                    );
                    if close {
                        screen = AppScreen::Paused;
                        set_cursor = Some(false);
                    }
                }
                AppScreen::BookEdit => {
                    let slot = self.cached_snapshot.inventory.selected_slot();
                    let action = crate::book_ui::render_book_edit(ctx, &mut self.book_edit_state, slot);
                    match action {
                        crate::book_ui::BookEditAction::Save { slot, pages } => {
                            // MC `saveChanges` → ServerboundEditBookPacket
                            // with no title.
                            if let Some(ref server) = self.server {
                                server.send(crate::server::ServerCommand::EditBook {
                                    slot,
                                    pages,
                                    title: None,
                                });
                            }
                            screen = AppScreen::Playing;
                            set_cursor = Some(true);
                        }
                        crate::book_ui::BookEditAction::Sign {
                            slot,
                            pages,
                            title,
                        } => {
                            // MC `BookSignScreen.signBook` → packet with the
                            // trimmed title.
                            if let Some(ref server) = self.server {
                                server.send(crate::server::ServerCommand::EditBook {
                                    slot,
                                    pages,
                                    title: Some(title),
                                });
                            }
                            screen = AppScreen::Playing;
                            set_cursor = Some(true);
                        }
                        crate::book_ui::BookEditAction::None => {}
                    }
                }
                AppScreen::BookView => {
                    let may_build = self.game_mode.can_interact();
                    let is_lectern = self.book_view_state.lectern_pos.is_some();
                    let action = crate::book_ui::render_book_view(
                        ctx,
                        &mut self.book_view_state,
                        may_build,
                        is_lectern,
                    );
                    match action {
                        crate::book_ui::BookViewAction::Close => {
                            screen = AppScreen::Playing;
                            set_cursor = Some(true);
                        }
                        crate::book_ui::BookViewAction::TakeBook => {
                            // MC `LecternScreen` Take Book → clickMenuButton(3).
                            if let Some(pos) = self.book_view_state.lectern_pos {
                                if let Some(ref server) = self.server {
                                    server.send(crate::server::ServerCommand::TakeLecternBook {
                                        pos,
                                    });
                                }
                            }
                            screen = AppScreen::Playing;
                            set_cursor = Some(true);
                        }
                        crate::book_ui::BookViewAction::PageTurned => {
                            if let Some(pos) = self.book_view_state.lectern_pos {
                                // MC `LecternScreen.sendPageChangeCommand` →
                                // ServerboundLecternSetPagePacket.
                                if let Some(ref server) = self.server {
                                    server.send(crate::server::ServerCommand::LecternPage {
                                        pos,
                                        page: self.book_view_state.current_page as i32,
                                    });
                                }
                            }
                        }
                        crate::book_ui::BookViewAction::None => {}
                    }
                }
                AppScreen::CommandBlockEdit => {
                    if let Some(mut state) = self.command_block_edit_state.take() {
                        let action =
                            crate::ui::render_command_block_edit_screen(ctx, &mut state);
                        match action {
                            Some(_) => {
                                if state.changed() {
                                    if let Some(ref server) = self.server {
                                        server.send(
                                            crate::server::ServerCommand::SetCommandBlock {
                                                pos: state.pos,
                                                command: state.command,
                                            },
                                        );
                                    }
                                }
                                screen = AppScreen::Playing;
                                set_cursor = Some(true);
                            }
                            None => {
                                self.command_block_edit_state = Some(state);
                            }
                        }
                    }
                }
                AppScreen::StructureEdit => {
                    if let Some(mut state) = self.structure_edit_state.take() {
                        let action = crate::ui::render_structure_edit_screen(ctx, &mut state);
                        match action {
                            Some(_) => {
                                // MC `StructureBlockEditScreen.sendToServer`:
                                // Save → SAVE_AREA, Load → LOAD_AREA, Done →
                                // UPDATE_DATA. Cancel/Esc leave `action` None.
                                match state.action.take() {
                                    Some(crate::ui::StructureEditAction::Save) => {
                                        if let Some(ref server) = self.server {
                                            server.send(
                                                crate::server::ServerCommand::StructureSave {
                                                    pos: state.pos,
                                                    name: state.name,
                                                    size: state.size,
                                                    offset: state.offset,
                                                },
                                            );
                                        }
                                    }
                                    Some(crate::ui::StructureEditAction::Load) => {
                                        if let Some(ref server) = self.server {
                                            server.send(
                                                crate::server::ServerCommand::StructureLoad {
                                                    pos: state.pos,
                                                },
                                            );
                                        }
                                    }
                                    Some(crate::ui::StructureEditAction::Done) => {
                                        // Done persists the edit fields
                                        // (mode/name/size/offset/integrity).
                                        if let Some(ref server) = self.server {
                                            server.send(
                                                crate::server::ServerCommand::StructureUpdate {
                                                    pos: state.pos,
                                                    mode: state.mode,
                                                    name: state.name,
                                                    size: state.size,
                                                    offset: state.offset,
                                                    integrity: state.integrity,
                                                },
                                            );
                                        }
                                    }
                                    None => {
                                        // Cancel/Esc — no command.
                                    }
                                }
                                screen = AppScreen::Playing;
                                set_cursor = Some(true);
                            }
                            None => {
                                self.structure_edit_state = Some(state);
                            }
                        }
                    }
                }
                AppScreen::JigsawEdit => {
                    if let Some(mut state) = self.jigsaw_edit_state.take() {
                        let action = crate::ui::render_jigsaw_edit_screen(ctx, &mut state);
                        match action {
                            Some(_) => {
                                // MC `JigsawBlockEditScreen.onDone` →
                                // ServerboundSetJigsawBlockPacket; Cancel/Esc
                                // leaves `action` None (nothing sent).
                                if state.action.take().is_some() {
                                    if let Some(ref server) = self.server {
                                        server.send(
                                            crate::server::ServerCommand::JigsawUpdate {
                                                pos: state.pos,
                                                name: state.name,
                                                target: state.target,
                                                pool: state.pool,
                                                joint: state.joint,
                                            },
                                        );
                                    }
                                }
                                screen = AppScreen::Playing;
                                set_cursor = Some(true);
                            }
                            None => {
                                self.jigsaw_edit_state = Some(state);
                            }
                        }
                    }
                }
                AppScreen::SignEdit => {
                    if let Some(mut state) = self.sign_edit_state.take() {
                        let action = crate::ui::render_sign_edit_screen(ctx, &mut state);
                        match action {
                            Some(_) => {
                                // MC SignEditScreen.finishEditing →
                                // ServerboundSignUpdatePacket; unchanged text
                                // sends nothing (Cancel also lands here).
                                if state.changed() {
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::SignUpdate {
                                            pos: state.pos,
                                            lines: state.lines,
                                        });
                                    }
                                }
                                screen = AppScreen::Playing;
                                set_cursor = Some(true);
                            }
                            None => {
                                self.sign_edit_state = Some(state);
                            }
                        }
                    }
                }
                AppScreen::Death => {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::default().fill(egui::Color32::from_rgba_premultiplied(40, 0, 0, 160)))
                        .show(ctx, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(ui.available_height() * 0.35);
                                ui.label(
                                    egui::RichText::new("You Died!")
                                        .color(egui::Color32::WHITE)
                                        .strong()
                                        .size(32.0),
                                );
                                ui.add_space(24.0);
                                if ui
                                    .add(egui::Button::new("Respawn").min_size(egui::vec2(200.0, 20.0)))
                                    .clicked()
                                {
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::Respawn);
                                    }
                                    screen = AppScreen::Playing;
                                    set_cursor = Some(true);
                                }
                            });
                        });
                }
                AppScreen::Playing | AppScreen::GameModeSwitcher => {
                    // HUD overlay (hotbar, crosshair, health, hunger, XP)
                    let screen_rect = ctx.screen_rect();
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::new("hud"),
                    ));

                    // MC title fade: 10 ticks in, hold, 20 ticks out.
                    let (title_alpha, title_main, title_sub) = {
                        let s = &self.cached_snapshot;
                        if s.title_main.is_empty() && s.title_sub.is_empty() {
                            (0.0f32, "", "")
                        } else {
                            let shown = (s.title_ticks_total - s.title_ticks_left) as f32;
                            let left = s.title_ticks_left as f32;
                            let a = ((shown / 10.0).min(left / 20.0)).clamp(0.0, 1.0);
                            (a, s.title_main.as_str(), s.title_sub.as_str())
                        }
                    };
                    let hud_state = crate::hud::HudState {
                        health: hud_health,
                        max_health: hud_max_health,
                        absorption: 0.0,
                        food_level: hud_food,
                        saturation: hud_saturation,
                        armor: 0,
                        level: hud_xp_level,
                        xp_progress: hud_xp_progress,
                        air_supply: 300,
                        max_air: 300,
                        selected_hotbar: hud_selected,
                        hotbar_items: &hud_hotbar,
                        hotbar_durability: &hud_durability,
                        hotbar_cooldowns: &hud_cooldowns,
                        attack_strength: self.cached_snapshot.attack_strength,
                        icons: self.item_icons.as_ref(),
                        game_mode: hud_game_mode,
                        is_riding: false,
                        title_main,
                        title_sub,
                        title_alpha,
                        raid_bar: self.cached_snapshot.raid_bar.as_ref(),
                        sidebar: self.cached_snapshot.sidebar.clone(),
                        bossbars: &self.cached_snapshot.bossbars,
                        subtitles: &self.subtitles,
                    };
                    crate::hud::render_hud(&painter, screen_rect, &hud_state);

                    // F3 debug overlay
                    if let Some(ref info) = debug_info {
                        crate::debug_overlay::render_debug_overlay(&painter, screen_rect, info);
                    }

                    // Chat/command overlay
                    if self.chat_open {
                        egui::Window::new("chat")
                            .anchor(egui::Align2::LEFT_BOTTOM, [4.0, -4.0])
                            .title_bar(false)
                            .resizable(false)
                            .default_width(400.0)
                            .show(ctx, |ui| {
                                // Clone so the click handler can mutate self.
                                let recent: Vec<String> = self
                                    .chat_log
                                    .iter()
                                    .rev()
                                    .take(10)
                                    .map(|(m, _)| m.clone())
                                    .collect();
                                for msg in &recent {
                                    render_chat_line(
                                        ui,
                                        msg,
                                        self.server.as_deref(),
                                        &mut self.chat_open,
                                        &mut self.chat_input,
                                    );
                                }
                                let response = ui.text_edit_singleline(&mut self.chat_input);
                                response.request_focus();
                                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    let msg = self.chat_input.clone();
                                    if !msg.is_empty() {
                                        if let Some(ref server) = self.server {
                                            server.send(crate::server::ServerCommand::Chat(msg));
                                        }
                                    }
                                    self.chat_input.clear();
                                    self.chat_open = false;
                                    set_cursor = Some(true);
                                }
                                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    self.chat_input.clear();
                                    self.chat_open = false;
                                    set_cursor = Some(true);
                                }
                            });
                    } else if !self.chat_log.is_empty() {
                        // Show recent feedback even when input is closed.
                        egui::Window::new("chat_log")
                            .anchor(egui::Align2::LEFT_BOTTOM, [4.0, -4.0])
                            .title_bar(false)
                            .resizable(false)
                            .interactable(false)
                            .default_width(400.0)
                            .show(ctx, |ui| {
                                let recent: Vec<String> = self
                                    .chat_log
                                    .iter()
                                    .rev()
                                    .take(5)
                                    .map(|(m, _)| m.clone())
                                    .collect();
                                for msg in &recent {
                                    render_chat_line(
                                        ui,
                                        msg,
                                        self.server.as_deref(),
                                        &mut self.chat_open,
                                        &mut self.chat_input,
                                    );
                                }
                            });
                    }

                    // MC chat Tab-completion (Brigadier suggestions) — the
                    // dispatcher's flat command table is the completion source.
                    if self.chat_open
                        && ctx.input(|i| i.key_pressed(egui::Key::Tab))
                        && !self.chat_input.is_empty()
                    {
                        let completions =
                            crate::command::CommandDispatcher::tab_complete(&self.chat_input);
                        if let Some(first) = completions.first() {
                            self.chat_input = first.clone();
                        }
                    }

                    // MC `Gui.renderPlayerList` — hold Tab for the player list.
                    if ctx.input(|i| i.key_down(egui::Key::Tab)) && !self.chat_open {
                        let entry = crate::hud::PlayerListEntry {
                            name: "Player".to_string(),
                            ping: 0,
                            team_color: None,
                        };
                        crate::hud::render_player_list(ctx, &[entry]);
                    }

                    // Advancement toast notifications.
                    crate::advancement_ui::render_toasts(
                        ctx,
                        &mut self.advancement_toasts,
                        &mut self.system_toasts,
                        &mut self.recipe_toasts,
                        &mut self.tutorial_toasts,
                        &mut self.now_playing_toasts,
                        self.frame_dt as f32,
                    );

                    // MC `ServerPlayer.changeDimension` loading-screen fade:
                    // a fullscreen black rect over the 20 ticks (1 s) after
                    // the server's `in_end` flag flips, with a brief
                    // "Loading dimension…" label while the fade is strong
                    // (the engine's cheap stand-in for MC's LoadingRenderer
                    // during dimension travel).
                    if self.dimension_transition_ticks > 0 {
                        let alpha =
                            (self.dimension_transition_ticks as f32 / 20.0).clamp(0.0, 1.0);
                        painter.rect_filled(
                            screen_rect,
                            0.0,
                            egui::Color32::from_rgba_premultiplied(
                                0,
                                0,
                                0,
                                (alpha * 255.0) as u8,
                            ),
                        );
                        if alpha > 0.35 {
                            painter.text(
                                screen_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Loading dimension…",
                                egui::FontId::proportional(16.0),
                                egui::Color32::WHITE,
                            );
                        }
                    }
                }
            }
        });

        // Subtitle timers tick down once per frame (MC `Subtitle` display).
        self.tick_subtitles();

        // Write back mutated context
        self.select_ctx = select_ctx;
        self.create_ctx = create_ctx;
        if worlds_changed {
            self.refresh_world_list();
        }

        // Handle screen transitions
        if screen != prev {
            self.prev_screen = prev;

            // Entering Loading from CreateWorld → begin streaming a fresh world
            if screen == AppScreen::Loading && prev == AppScreen::CreateWorld {
                let name = self.create_ctx.world_name.clone();
                let seed: u64 = self.create_ctx.seed.parse().unwrap_or_else(|_| {
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos() as u64
                });
                if std::env::var("METAVOX_AUTOSTART").as_deref() == Ok("create") {
                    eprintln!("[CREATE] name={} seed={seed}", name);
                }
                // MC `CreateWorldScreen` game rule presets, applied to the
                // integrated server once it starts.
                self.pending_world_rules = Some([
                    self.create_ctx.keep_inventory,
                    self.create_ctx.do_daylight_cycle,
                    self.create_ctx.do_mob_spawning,
                    self.create_ctx.do_weather_cycle,
                ]);
                self.begin_start_world(
                    seed,
                    ChunkWorld::empty(),
                    Vec::new(),
                    LoadKind::Create { name, seed },
                );
            }

            // Entering Loading from SelectWorld → load world asynchronously
            if screen == AppScreen::Loading && prev == AppScreen::SelectWorld {
                if let Some(idx) = self.select_ctx.selected_index {
                    if let Some(summary) = self.world_list.get(idx) {
                        tracing::info!(
                            "Loading world '{}' (dir: {})",
                            summary.name,
                            summary.directory_name
                        );
                        self.world_manager.touch_world(&summary.directory_name);
                        self.game_mode = summary.game_mode;

                        let seed = summary.seed;
                        let dir = summary.directory_name.clone();

                        // Set up io_worker and world dir immediately (fast).
                        self.current_world_dir = Some(dir.clone());
                        self.io_worker = Some(crate::io_worker::ChunkIoWorker::new(
                            self.world_manager.region_dir(&dir),
                        ));

                        // Load region files on a background thread.
                        let saves_dir = self.world_manager.saves_dir().to_path_buf();
                        let dir_clone = dir.clone();
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || {
                            let wm = WorldManager::with_saves_dir(saves_dir);
                            let _ = tx.send(wm.load_world(&dir_clone));
                        });

                        let phase_dir = dir.clone();
                        self.loading = Some(LoadingState {
                            kind: LoadKind::Load { dir },
                            phase: LoadPhase::LoadingFromDisk { rx, seed, dir: phase_dir },
                            max_progress: 0.0,
                        });
                    } else {
                        tracing::warn!(
                            "Selected index {} out of bounds for world_list (len {})",
                            idx,
                            self.world_list.len()
                        );
                    }
                }
            }

            // Entering Title from Playing or Paused → save and clean up
            if screen == AppScreen::Title
                && (prev == AppScreen::Playing || prev == AppScreen::Paused)
            {
                // Stop streaming first so no further columns are stored.
                if let Some(ref mut lw) = self.light_worker {
                    lw.stop();
                }
                self.light_worker = None;
                if let Some(ref mut mf) = self.mesh_feeder {
                    mf.stop();
                }
                self.mesh_feeder = None;
                if let Some(ref mut s) = self.streamer {
                    s.stop();
                }
                self.streamer = None;
                if let Some(ref pool) = self.mesh_pool {
                    pool.stop();
                }
                self.mesh_pool = None;

                // Stop the integrated server (joins the thread).
                if let Some(mut server) = self.server.take() {
                    // MC `PlayerList.onDisconnect` → LEAVE_GAME (awarded before
                    // the server stops).
                    server.send(crate::server::ServerCommand::LeaveGame);
                    server.stop();
                }
                self.lan_published = false;

                // Enqueue all dirty columns into the io_worker, then flush on a
                // background thread so the render thread is never blocked.
                if let Some(io) = self.io_worker.take() {
                    if let Some(ref shared) = self.shared_world {
                        let mut sw = shared.write().unwrap();
                        let keys: Vec<(i32, i32)> = sw.world
                            .columns()
                            .filter(|c| c.dirty)
                            .map(|c| (c.cx(), c.cz()))
                            .collect();
                        for (cx, cz) in keys {
                            if let Some(col) = sw.world.remove_column(cx, cz) {
                                sw.heightmap.remove_column(cx, cz);
                                io.store(cx, cz, col);
                            }
                        }
                    }
                    std::thread::spawn(move || io.close());
                }

                self.seed = None;
                self.loading = None;
                // MC `TelemetryManager` "world_unload" event (world left).
                if let Some(dir) = self.current_world_dir.take() {
                    self.telemetry.record_prop("world_unload", "world_dir", dir);
                }
                self.shared_world = None;
                self.section_meshes.clear();
                self.remote_applied.clear();
                self.remote_versions.clear();
                self.remote_mesh_queue.clear();
                self.highlight_pos = None;
            }

            // Entering SelectWorld from anywhere → refresh list
            if screen == AppScreen::SelectWorld {
                self.refresh_world_list();
            }
        }

        // Advance incremental world loading; when done, enter the game.
        if screen == AppScreen::Loading && self.step_loading() {
            screen = AppScreen::Playing;
            set_cursor = Some(false);
        }

        self.screen = screen;
        if let Some(captured) = set_cursor {
            self.set_cursor_captured(captured);
        }

        self.egui_state
            .handle_platform_output(&self.window, full_output.platform_output);

        let paint_jobs = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);

        // One-shot diagnostic (METAVOX_DEBUG_UI=1): report egui's output ppp
        // vs the renderer's ppp and the number of tessellated paint jobs,
        // plus the first clip rect. Mismatch here = UI drawn off-screen or
        // scaled out of view (the "the panel is invisible" symptom).
        if std::env::var("METAVOX_DEBUG_UI").is_ok() {
            let desc_ppp = egui_winit::pixels_per_point(&self.egui_ctx, &self.window);
            let texids: Vec<_> = full_output.textures_delta.set.iter().map(|(id, _)| *id).collect();
            let icon_handle = self.item_icons.as_ref().and_then(|i| i.texture_id());
            eprintln!(
                "[UI] render: out_ppp={:.3} desc_ppp={:.3} jobs={} screen_rect={:?} first_clip={:?} tex_set={:?} item_icon_handle={:?}",
                full_output.pixels_per_point,
                desc_ppp,
                paint_jobs.len(),
                self.egui_ctx.screen_rect(),
                paint_jobs.first().map(|j| j.clip_rect),
                texids,
                icon_handle,
            );
        }

        if self.screen == AppScreen::Playing {
            self.highlight_pos = self.compute_highlight();
        }

        // Advance the survival simulation (fixed 20 TPS accumulator).
        let _t_sim = std::time::Instant::now();
        self.tick_survival();
        if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
            self._ft_sim_sum += _t_sim.elapsed().as_secs_f64() * 1000.0;
        }

        // Tick furnace at 20 TPS while it has work to do.
        if self.furnace_state.is_lit() || (!self.furnace_state.input().is_empty() && !self.furnace_state.fuel_item().is_empty()) {
            let ticks = (self.frame_dt * 20.0).round() as u32;
            for _ in 0..ticks.min(4) {
                self.furnace_state.server_tick(&self.recipe_manager);
            }
        }

        // Advancement tick trigger + inventory_changed check.
        if self.screen == AppScreen::Playing {
            let tick_result = self.player_advancements.on_tick(&self.advancement_manager);
            for adv_id in &tick_result.newly_completed {
                if let Some(adv) = self.advancement_manager.advancements.get(adv_id) {
                    if let Some(display) = &adv.display {
                        if display.show_toast {
                            self.advancement_toasts.push(crate::advancement_ui::AdvancementToast {
                                title: display.title.text().rsplit('.').next().unwrap_or(adv_id).to_string(),
                                time_remaining: 5.0,
                            });
                        }
                    }
                }
            }

            // Fire inventory_changed for advancements (MC checks on item pickup).
            let inv_items: Vec<metavox_core::item::ItemId> = self.cached_snapshot.inventory
                .non_empty_items()
                .into_iter()
                .map(|(_, stack)| stack.item.clone())
                .collect();
            let inv_result = self.player_advancements.on_inventory_changed(
                &self.advancement_manager,
                &inv_items,
            );
            for adv_id in &inv_result.newly_completed {
                if let Some(adv) = self.advancement_manager.advancements.get(adv_id) {
                    if let Some(display) = &adv.display {
                        if display.show_toast {
                            self.advancement_toasts.push(crate::advancement_ui::AdvancementToast {
                                title: display.title.text().rsplit('.').next().unwrap_or(adv_id).to_string(),
                                time_remaining: 5.0,
                            });
                        }
                    }
                }
            }

            // Recipe book unlocks (MC: picking up an ingredient unlocks recipes).
            let newly_unlocked = self
                .recipe_book
                .on_inventory_changed(&self.recipe_manager, &inv_items);
            if newly_unlocked > 0 {
                self.recipe_toasts.push(crate::advancement_ui::RecipeToast {
                    time_remaining: 5.0,
                });
            }

            // Tutorial step machine (MC Tutorial.tick()), survival only.
            if self.game_mode == GameMode::Survival && !self.tutorial.is_done() {
                let cam_yaw = self.renderer.as_ref().map(|r| r.camera.yaw).unwrap_or(0.0);
                let cam_pitch = self.renderer.as_ref().map(|r| r.camera.pitch).unwrap_or(0.0);
                let moved = match self.tutorial_prev_pos {
                    Some(p) => p != self.cached_snapshot.player_pos,
                    None => false,
                };
                let looked = match (self.tutorial_prev_yaw, self.tutorial_prev_pitch) {
                    (Some(y), Some(p)) => y != cam_yaw || p != cam_pitch,
                    _ => false,
                };
                if self.prev_screen == AppScreen::Inventory {
                    self.tutorial.on_inventory_opened();
                }
                if let Some((title, desc)) = self.tutorial.on_tick(moved, looked) {
                    match self.tutorial_toasts.last_mut() {
                        Some(last) if last.title == title => {
                            last.description = desc.to_string();
                            last.time_remaining = last.time_remaining.max(1.0);
                        }
                        _ => self.tutorial_toasts.push(crate::advancement_ui::TutorialToast {
                            title: title.to_string(),
                            description: desc.to_string(),
                            time_remaining: 1.0,
                        }),
                    }
                }
                self.tutorial_prev_pos = Some(self.cached_snapshot.player_pos);
                self.tutorial_prev_yaw = Some(cam_yaw);
                self.tutorial_prev_pitch = Some(cam_pitch);
            }
        }

        // Stream chunks (integrate/unload/mesh) every frame while in-game.
        // Must run before the renderer is mutably borrowed below.
        let _t_stream = std::time::Instant::now();
        if matches!(self.screen, AppScreen::Playing | AppScreen::Paused | AppScreen::Inventory | AppScreen::GameModeSwitcher | AppScreen::CraftingTable | AppScreen::Furnace | AppScreen::Advancements | AppScreen::Stats | AppScreen::BookEdit | AppScreen::BookView) {
            self.update_streaming();
            self.update_remote_meshing();
        }
        let _t_stream = _t_stream.elapsed();

        // Send player input to the server and read the latest snapshot.
        if let Some(ref server) = self.server {
            let camera_yaw = self.renderer.as_ref().map(|r| r.camera.yaw).unwrap_or(0.0);
            // MC pitch convention: positive = looking down; metavox camera pitch is positive-up.
            let camera_pitch = self.renderer.as_ref().map(|r| -r.camera.pitch).unwrap_or(0.0);
            // MC `Options.autoJump`: walking into a 1-block step presses jump
            // (`LivingEntity` auto-jump in `LocalPlayer.aiStep`).
            let auto_jump = self.auto_jump_wall_ahead();
            // MC `LocalPlayer.aiStep` double-tap jump (jumpTriggerTime=7):
            // pressing jump again inside the 7-tick window toggles Creative
            // flight (Spectator is always flying; Survival/Adventure ignore).
            let jump_edge = self.keys.up && !self.prev_keys_up;
            self.prev_keys_up = self.keys.up;
            if jump_edge {
                if self.jump_trigger_ticks > 0 && self.game_mode == GameMode::Creative {
                    server.send(crate::server::ServerCommand::ToggleFly);
                    self.jump_trigger_ticks = 0;
                } else if self.jump_trigger_ticks == 0 {
                    self.jump_trigger_ticks = 7;
                }
            }
            if self.jump_trigger_ticks > 0 {
                self.jump_trigger_ticks -= 1;
            }
            server.send(crate::server::ServerCommand::SetInput {
                forward: self.keys.forward,
                back: self.keys.backward,
                left: self.keys.left,
                right: self.keys.right,
                jump: self.keys.up || auto_jump,
                sneak: self.keys.down,
                // MC `LocalPlayer.canStartSprinting`: sprinting requires
                // forward input (holding the key alone does not sprint).
                sprint: (self.keys.sprint || self.keys.sprint_toggled) && self.keys.forward,
                yaw: camera_yaw,
                pitch: camera_pitch,
                use_held: self.use_key_held
                    && matches!(self.screen, AppScreen::Playing)
                    && self.cursor_captured,
            });
            self.cached_snapshot = server.read_snapshot();
            self.day_time = self.cached_snapshot.day_time;
            self.raining = self.cached_snapshot.raining;
            self.thundering = self.cached_snapshot.thundering;

            // MC `ServerPlayer.changeDimension` / `Level.resetTimeAndWeather`:
            // dimension travel shows a loading screen with a brief fade in
            // MC. The engine teleports instantly (end portal / gateway), so
            // the client mirrors the transition as a 1-second (20 tick) black
            // fade whenever the server's `in_end` flag flips. Decrement
            // first so the flip frame renders the fade at full strength.
            if self.dimension_transition_ticks > 0 {
                self.dimension_transition_ticks -= 1;
            }
            let in_end_now = self.cached_snapshot.in_end;
            if in_end_now != self.prev_in_end {
                self.prev_in_end = in_end_now;
                self.dimension_transition_ticks = 20;
            }

            // Drain command feedback into chat log.
            for msg in self.cached_snapshot.feedback.drain(..) {
                self.chat_log.push((msg, std::time::Instant::now()));
            }
            self.chat_log.retain(|(_, t)| t.elapsed().as_secs() < 10);

            // Drain server-recorded telemetry (MC TelemetryManager events —
            // the client logs them locally, gated on the consent toggle).
            for ev in self.cached_snapshot.telemetry.drain(..) {
                self.telemetry.push(ev);
            }

            // `/playsound` events (MC ClientboundSoundPacket).
            let mut playsound_subs: Vec<metavox_audio::SoundEvent> = Vec::new();
            if let Some(audio) = &mut self.audio {
                for (id, pos, vol, pitch) in self.cached_snapshot.playsounds.drain(..) {
                    if let Some(ev) = crate::command::mc_sound_to_event(&id) {
                        match &ev {
                            metavox_audio::PlayableSound::Builtin(b) => {
                                audio.play(
                                    *b,
                                    [pos[0] as f32, pos[1] as f32, pos[2] as f32],
                                    vol,
                                    pitch,
                                );
                                playsound_subs.push(*b);
                            }
                            metavox_audio::PlayableSound::Registered(rid) => {
                                audio.play_id(
                                    rid,
                                    metavox_audio::SoundSource::Master,
                                    [pos[0] as f32, pos[1] as f32, pos[2] as f32],
                                    vol,
                                    pitch,
                                );
                            }
                        }
                    }
                }
            }
            for ev in playsound_subs {
                self.push_subtitle(ev);
            }

            // `/advancement grant` — apply to the client-side PlayerAdvancements
            // (MC ServerPlayer advancement packets → toasts + rewards).
            let grants = std::mem::take(&mut self.cached_snapshot.advancement_grants);
            for (adv_id, criterion) in grants {
                if let Some(revoked) = adv_id.strip_prefix("revoke:") {
                    if let Some(prog) = self.player_advancements.progress.get_mut(revoked) {
                        prog.remove(&criterion);
                    }
                    self.player_advancements.completed.remove(revoked);
                    continue;
                }
                let result = self
                    .player_advancements
                    .grant_criterion(&self.advancement_manager, &adv_id, &criterion);
                for completed in &result.newly_completed {
                    if let Some(adv) = self.advancement_manager.advancements.get(completed) {
                        if let Some(display) = &adv.display {
                            if display.show_toast {
                                self.advancement_toasts.push(crate::advancement_ui::AdvancementToast {
                                    title: display.title.text().rsplit('.').next().unwrap_or(completed).to_string(),
                                    time_remaining: 5.0,
                                });
                            }
                        }
                    }
                }
            }

            // `/recipe give` unlocks (MC ClientboundRecipePacket → recipe book).
            let unlocks = std::mem::take(&mut self.cached_snapshot.recipe_unlocks);
            if !unlocks.is_empty() {
                let mut newly = 0;
                for id in unlocks {
                    if self.recipe_book.unlock(&id) {
                        newly += 1;
                    }
                }
                if newly > 0 {
                    self.recipe_toasts.push(crate::advancement_ui::RecipeToast {
                        time_remaining: 5.0,
                    });
                }
            }

            // Remesh columns the server changed (explosions).
            let remesh: Vec<[i32; 3]> = self.cached_snapshot.remesh_requests.drain(..).collect();
            for pos in remesh {
                self.remesh_column_at(pos);
            }
        }

        // MC `LecternBlock.useWithoutItem` → `openScreen` — the server
        // pushed the lectern screen once; open the reader (LecternScreen).
        if self.screen == AppScreen::Playing {
            if let Some(ls) = self.cached_snapshot.lectern_screen.take() {
                if !ls.book.is_empty() {
                    self.open_book_viewer(ls.book, Some(ls.pos), ls.page);
                }
            }
        } else if self.screen == AppScreen::BookView {
            // MC `LecternScreen` server sync (ClientboundContainerSetData →
            // dataChanged → setPage); the menu's `stillValid` (book present)
            // closes the screen when the book is gone.
            if let Some(pos) = self.book_view_state.lectern_pos {
                match self
                    .cached_snapshot
                    .lecterns
                    .iter()
                    .find(|l| l.pos == pos && !l.book.is_empty())
                {
                    Some(l) => {
                        let fresh =
                            crate::book_ui::BookViewState::from_book(l.book.clone(), Some(pos), l.page);
                        self.book_view_state.book = fresh.book;
                        self.book_view_state.page_count = fresh.page_count;
                        self.book_view_state.current_page = fresh.current_page;
                    }
                    None => {
                        self.screen = AppScreen::Playing;
                        self.set_cursor_captured(true);
                    }
                }
            }
        }

        // MC `StandingSignBlock` / `CeilingHangingSignBlock` useWithoutItem →
        // `SignEditScreen`: the server pushed the sign (position + current
        // lines) once; open the editor over the world.
        if self.screen == AppScreen::Playing {
            if let Some((pos, lines)) = self.cached_snapshot.sign_edit.take() {
                self.sign_edit_state = Some(crate::ui::SignEditState::new(pos, lines));
                self.screen = AppScreen::SignEdit;
                self.set_cursor_captured(false);
            }
        }

        // MC `CommandBlock.useWithoutItem` → `CommandBlockEditScreen`: the
        // server pushed the command block (position + current command).
        if self.screen == AppScreen::Playing {
            if let Some((pos, command)) = self.cached_snapshot.command_block_edit.take() {
                self.command_block_edit_state =
                    Some(crate::ui::CommandBlockEditState::new(pos, command));
                self.screen = AppScreen::CommandBlockEdit;
                self.set_cursor_captured(false);
            }
        }

        // MC `StructureBlock.useWithoutItem` → `StructureBlockEditScreen`:
        // the server pushed (pos, mode, name, offset, size, integrity).
        if self.screen == AppScreen::Playing {
            if let Some((pos, mode, name, offset, size, integrity)) =
                self.cached_snapshot.structure_edit.take()
            {
                self.structure_edit_state = Some(crate::ui::StructureEditState::new(
                    pos, mode, name, offset, size, integrity,
                ));
                self.screen = AppScreen::StructureEdit;
                self.set_cursor_captured(false);
            }
        }

        // MC `JigsawBlock.useWithoutItem` → `JigsawBlockEditScreen`: the
        // server pushed (pos, name, target, pool, joint).
        if self.screen == AppScreen::Playing {
            if let Some((pos, name, target, pool, joint)) =
                self.cached_snapshot.jigsaw_edit.take()
            {
                self.jigsaw_edit_state =
                    Some(crate::ui::JigsawEditState::new(pos, name, target, pool, joint));
                self.screen = AppScreen::JigsawEdit;
                self.set_cursor_captured(false);
            }
        }

        // Player camera position from the server snapshot (interpolated).
        let player_pos_for_camera = if self.screen == AppScreen::Playing && self.server.is_some() {
            let snap = &self.cached_snapshot;
            let alpha = self.server.as_ref().map(|s| s.alpha()).unwrap_or(0.0);
            let px = snap.player_prev_pos[0] + (snap.player_pos[0] - snap.player_prev_pos[0]) * alpha;
            let py = snap.player_prev_pos[1] + (snap.player_pos[1] - snap.player_prev_pos[1]) * alpha;
            let pz = snap.player_prev_pos[2] + (snap.player_pos[2] - snap.player_prev_pos[2]) * alpha;
            Some(metavox_entity::Position::new(px, py, pz))
        } else {
            None
        };
        // MC Camera.setupRotations: while sleeping the camera is locked lying
        // down — yaw from the bed orientation, pitch 0 (enforced every frame).
        let player_sleeping = self.cached_snapshot.player_sleeping;
        let sleeping_yaw = self.cached_snapshot.player_sleeping_yaw;

        // Entity snapshots and interpolation alpha from the server.
        let mut entity_snaps = self.cached_snapshot.entities.clone();
        // Patch item entities with the correct block texture UV.
        let item_uv = self.atlas_uvs.get("textures/block/grass_block_side.png")
            .map(|r| [r.u0, r.v0, r.u1, r.v1])
            .unwrap_or([0.0, 0.0, 1.0, 1.0]);
        for snap in entity_snaps.iter_mut() {
            if snap.entity_type == metavox_entity::EntityType::Item {
                snap.item_block_uv = item_uv;
            }
        }
        let sim_alpha = self.server.as_ref().map(|s| s.alpha()).unwrap_or(0.0);
        let shared_for_closures = self.shared_world.clone();

        // Sign instances for the text pass (MC `SignRenderer`): built before
        // the renderer borrow so the draw section only touches local state.
        let sign_instances = self.collect_sign_instances();

        // Animated blocks (MC `LevelRenderer` piston animation + door/
        // trapdoor swing): per-frame dynamic instances from the snapshot.
        let anim_instances = self.collect_anim_instances(sim_alpha);

        // MC ItemInHandRenderer.tick: equip/swap heights (20 TPS step).
        self.tick_hand_heights(self.frame_dt as f32);

        // Options fullscreen toggle / F11 convergence (no-op when unchanged).
        self.apply_fullscreen();

        // ── Now borrow renderer mutably for rendering ────────────────
        let Some(renderer) = &mut self.renderer else { return };

        // MC TextureAtlas.tick: advance animated sprite frames (water, lava,
        // fire, portal) at 20 TPS and upload changed frames.
        if let Some(atlas) = renderer.atlas.as_ref() {
            Self::tick_animated_textures(
                &mut self.animated_textures,
                &mut self.anim_tick_accum,
                self.frame_dt as f32,
                &renderer.gpu.queue,
                &atlas.texture,
            );
        }

        // Apply live options to the camera (MC recomputes FOV every frame).
        // MC getFov: base * fovModifier (sprint lerp).
        let sprinting = self.keys.forward && self.server.as_ref().map(|s| s.alpha()).is_some();
        let fov_target = if sprinting { 1.15_f32 } else { 1.0 };
        self.fov_modifier += (fov_target - self.fov_modifier) * 0.1;
        renderer.camera.fov = self.options.fov * self.fov_modifier;

        // Sync camera to player position after movement (eye height = 1.62).
        if let Some(pos) = player_pos_for_camera {
            renderer.camera.position.x = pos.x as f32;
            // MC sleeping eye height is 0.2 (SLEEPING_DIMENSIONS); the first-
            // person branch adds Camera.move(0, 0.3, 0) on top (+0.5 total).
            renderer.camera.position.y = pos.y as f32 + if player_sleeping { 0.2 } else { 1.62 };
            renderer.camera.position.z = pos.z as f32;

            // MC Camera.setup: `else if (isSleeping)` — the bed-locked yaw only
            // applies in first person; third person keeps the normal placement
            // (looking at the lying player) with the sleeping eye height.
            if player_sleeping && self.camera_type.is_first_person() {
                renderer.camera.position.y = pos.y as f32 + 0.5;
                renderer.camera.set_view_orientation(sleeping_yaw, 0.0);
            } else {
            // MC CameraType: ThirdPersonBack pulls camera behind, ThirdPersonFront places it in front.
            // Direction comes from camera.forward() (consistent units), and the distance is
            // clamped against blocks like MC's Camera.getMaxZoom so the camera never clips.
            match self.camera_type {
                CameraType::ThirdPersonBack => {
                    let fwd = renderer.camera.forward();
                    let eye = [
                        renderer.camera.position.x,
                        renderer.camera.position.y,
                        renderer.camera.position.z,
                    ];
                    let dir = [-fwd.x, -fwd.y, -fwd.z];
                    let dist = Self::max_camera_zoom(&self.shared_world, eye, dir, 4.0);
                    renderer.camera.position.x = eye[0] + dir[0] * dist;
                    renderer.camera.position.y = eye[1] + dir[1] * dist;
                    renderer.camera.position.z = eye[2] + dir[2] * dist;
                    let yaw = renderer.camera.yaw;
                    let pitch = renderer.camera.pitch;
                    renderer.camera.set_view_orientation(yaw, pitch);
                }
                CameraType::ThirdPersonFront => {
                    let fwd = renderer.camera.forward();
                    let eye = [
                        renderer.camera.position.x,
                        renderer.camera.position.y,
                        renderer.camera.position.z,
                    ];
                    let dir = [fwd.x, fwd.y, fwd.z];
                    let dist = Self::max_camera_zoom(&self.shared_world, eye, dir, 4.0);
                    renderer.camera.position.x = eye[0] + dir[0] * dist;
                    renderer.camera.position.y = eye[1] + dir[1] * dist;
                    renderer.camera.position.z = eye[2] + dir[2] * dist;
                    // Flip the rendered view to face back toward the player (MC mirrored
                    // camera) WITHOUT touching yaw/pitch, so movement still follows the
                    // true player facing and the view no longer oscillates (flicker).
                    let yaw = renderer.camera.yaw;
                    let pitch = renderer.camera.pitch;
                    renderer.camera.set_view_orientation(yaw + 180.0, -pitch);
                }
                CameraType::FirstPerson => {
                    let yaw = renderer.camera.yaw;
                    let pitch = renderer.camera.pitch;
                    renderer.camera.set_view_orientation(yaw, pitch);
                }
            }
            }

            // MC view bob + hurt tilt (GameRenderer.bobView/bobHurt). Both
            // are camera-space transforms applied to the whole view; the
            // hand pass receives the same matrix so hands stay fixed while
            // the world bobs (MC cancels and re-applies the view matrix in
            // `renderItemInHand`).
            let dt = self.frame_dt as f32;
            let moved = match self.last_player_xz {
                Some((lx, lz)) => {
                    let mdx = pos.x as f32 - lx;
                    let mdz = pos.z as f32 - lz;
                    (mdx * mdx + mdz * mdz).sqrt()
                }
                None => 0.0,
            };
            self.last_player_xz = Some((pos.x as f32, pos.z as f32));

            let bob_enabled = self.options.bob_view && !player_sleeping;
            if bob_enabled {
                // MC LocalPlayer.move: walkDist += horizontalDistance * 0.6.
                self.walk_dist += moved * 0.6;
                // MC AbstractClientPlayer.updateBob: f = onGround ?
                // min(0.1, deltaMovement.horizontalDistance()) : 0 (per-tick
                // speed); bob lerps toward it by 0.4 per tick. On-ground is
                // approximated by the block directly under the feet.
                let per_tick_speed = moved / dt.max(1.0e-3) / 20.0;
                let on_ground = self
                    .shared_world
                    .as_ref()
                    .and_then(|s| s.try_read().ok())
                    .map(|w| {
                        w.world
                            .block_at(
                                pos.x.floor() as i32,
                                (pos.y - 0.1).floor() as i32,
                                pos.z.floor() as i32,
                            )
                            .block_id
                            .0
                            != 0
                    })
                    .unwrap_or(false);
                let target = if on_ground { per_tick_speed.min(0.1) } else { 0.0 };
                self.bob_amount +=
                    (target - self.bob_amount) * (0.4 * dt * 20.0).min(1.0);
            } else {
                self.bob_amount = 0.0;
            }

            // MC LivingEntity.baseTick: xBob/yBob lerp toward the view
            // orientation by 0.5 per tick (drives the hand lag tilt).
            let wrap_180 = |a: f32| ((a + 180.0).rem_euclid(360.0)) - 180.0;
            let smooth_k = (0.5 * dt * 20.0).min(1.0);
            if self.smooth_pitch == 0.0 && self.smooth_yaw == 0.0 {
                self.smooth_pitch = renderer.camera.pitch;
                self.smooth_yaw = renderer.camera.yaw;
            }
            self.smooth_pitch += wrap_180(renderer.camera.pitch - self.smooth_pitch) * smooth_k;
            self.smooth_yaw += wrap_180(renderer.camera.yaw - self.smooth_yaw) * smooth_k;

            // MC bobHurt: hurtTime counts down over hurtDuration (10 ticks).
            if self.cached_snapshot.player_health < self.prev_health {
                self.hurt_time = 0.5;
            }
            if self.hurt_time > 0.0 {
                self.hurt_time = (self.hurt_time - dt).max(0.0);
            }
            let hurt_f = if self.hurt_time > 0.0 {
                let t = self.hurt_time / 0.5;
                (t * t * t * t * std::f32::consts::PI).sin()
            } else {
                0.0
            };
            let hurt_roll = -hurt_f * 14.0 * self.options.damage_tilt_strength;

            // MC bobView: phase = -walkDist (getBackwardsInterpolatedWalkDistance).
            let pi = std::f32::consts::PI;
            let phase = -self.walk_dist * pi;
            let bob = self.bob_amount;
            let bob_tx = phase.sin() * bob * 0.5;
            let bob_ty = -(phase.cos() * bob).abs();
            let bob_roll = phase.sin() * bob * 3.0;
            let bob_nod = ((phase - 0.2).cos() * bob).abs() * 5.0;

            let mut view_extra = glam::Mat4::from_rotation_z(hurt_roll.to_radians());
            if bob_enabled {
                view_extra *= glam::Mat4::from_translation(glam::Vec3::new(bob_tx, bob_ty, 0.0))
                    * glam::Mat4::from_rotation_z(bob_roll.to_radians())
                    * glam::Mat4::from_rotation_x(bob_nod.to_radians());
            }
            renderer.camera.set_view_offset(view_extra);
            self.hand_view_extra = view_extra;

            renderer.camera.mark_dirty();
        }

        let is_menu = matches!(
            self.screen,
            AppScreen::Title | AppScreen::SelectWorld | AppScreen::CreateWorld | AppScreen::Loading | AppScreen::Options
        );

        if !is_menu {
            if self.section_meshes.is_empty() {
                return;
            }

            // Compute fog for this frame.
            let cam_fwd = renderer.camera.forward();
            let cam_pos = renderer.camera.position;
            let cam_bx = cam_pos.x.floor() as i32;
            let cam_by = cam_pos.y.floor() as i32;
            let cam_bz = cam_pos.z.floor() as i32;
            let biome_name = self
                .main_gen
                .as_ref()
                .map(|g| g.biome_at_block(cam_bx, cam_by, cam_bz))
                .unwrap_or("plains");

            // Check if camera is submerged in fluid.
            let cam_block = self
                .shared_world
                .as_ref()
                .and_then(|s| s.try_read().ok())
                .map(|s| s.world.block_at(cam_bx, cam_by, cam_bz))
                .unwrap_or(metavox_core::block::BlockState::AIR);
            // MC FogRenderer priority: Lava, PowderSnow, Blindness, Darkness,
            // Water, Atmospheric — the first applicable environment wins.
            let rd = (self.options.render_distance * 16) as f32;
            let mut blindness_dur: i32 = -1;
            let mut darkness_blend: f32 = 0.0;
            let mut nausea_blend: f32 = 0.0;
            for &(eff, dur, blend, blend_prev) in &self.cached_snapshot.player_effects {
                if eff == metavox_entity::EffectType::Blindness && blindness_dur < 0 {
                    blindness_dur = dur;
                }
                if eff == metavox_entity::EffectType::Darkness {
                    darkness_blend = blend_prev + (blend - blend_prev) * sim_alpha as f32;
                }
                if eff == metavox_entity::EffectType::Nausea {
                    nausea_blend = blend_prev + (blend - blend_prev) * sim_alpha as f32;
                }
            }
            let fog = if cam_block.block_id.0 == 28 {
                metavox_render::fog::compute_lava_fog()
            } else if cam_block.block_id.0 == 17 {
                metavox_render::fog::compute_powder_snow_fog()
            } else if blindness_dur >= 0 {
                metavox_render::fog::compute_blindness_fog(rd, blindness_dur)
            } else if darkness_blend > 0.0 {
                metavox_render::fog::compute_darkness_fog(rd, darkness_blend)
            } else if cam_block.block_id.0 == 4 {
                metavox_render::fog::compute_water_fog(biome_name)
            } else {
                metavox_render::fog::compute_atmospheric_fog(
                    &self.timeline,
                    self.day_time,
                    biome_name,
                    rd,
                    [cam_fwd.x, cam_fwd.y, cam_fwd.z],
                )
            };
            // Apply weather darkening to fog.
            let mut fog = fog;
            let rain_level = self.cached_snapshot.rain_level;
            let thunder_level = self.cached_snapshot.thunder_level;
            if rain_level > 0.01 || thunder_level > 0.01 {
                let dark_r = (1.0 - 0.5 * rain_level) * (1.0 - 0.5 * thunder_level);
                let dark_g = (1.0 - 0.5 * rain_level) * (1.0 - 0.5 * thunder_level);
                let dark_b = (1.0 - 0.4 * rain_level) * (1.0 - 0.5 * thunder_level);
                fog.color[0] *= dark_r;
                fog.color[1] *= dark_g;
                fog.color[2] *= dark_b;
                fog.sky_color[0] *= dark_r;
                fog.sky_color[1] *= dark_g;
                fog.sky_color[2] *= dark_b;
            }
            // MC void: below the world bottom the fog turns black (dark
            // void under the world; the renderer's fog blends it in).
            if cam_pos.y < metavox_worldgen::MIN_Y as f32 + 1.0 {
                let v = ((metavox_worldgen::MIN_Y as f32 + 1.0 - cam_pos.y) * 0.1)
                    .clamp(0.0, 1.0);
                let inv = 1.0 - v;
                fog.color[0] *= inv;
                fog.color[1] *= inv;
                fog.color[2] *= inv;
                fog.sky_color[0] *= inv;
                fog.sky_color[1] *= inv;
                fog.sky_color[2] *= inv;
                fog.start *= inv;
                fog.end *= inv;
            }
            // MC computeFogColor: darkness factor from blindness/darkness
            // effects squares the (1-d) multiplier; skipped inside lava or
            // powder snow.
            let darkness_factor = if blindness_dur >= 0 {
                if blindness_dur <= 19 {
                    (blindness_dur as f32 / 20.0).max(0.0)
                } else {
                    1.0
                }
            } else {
                darkness_blend
            };
            if cam_block.block_id.0 != 28 && cam_block.block_id.0 != 17 {
                metavox_render::fog::apply_darkness(&mut fog, darkness_factor);
            }
            renderer.camera.set_fog(fog.color, fog.start, fog.end);

            // MC LocalPlayer.tick: portalEffectIntensity ramps ±0.1/tick
            // toward 1 while inside a nether portal block (id 143), 0 out.
            let in_portal = cam_block.block_id.0 == 143;
            let step = (0.1 * (self.frame_dt * 20.0).clamp(0.0, 1.0)) as f32;
            self.portal_intensity = if in_portal {
                (self.portal_intensity + step).min(1.0)
            } else {
                (self.portal_intensity - step).max(0.0)
            };
            let portal_intensity = self.portal_intensity;
            if nausea_blend <= 0.0 && portal_intensity <= 0.0 {
                self.spinning_speed = 0.0;
            } else {
                let total = nausea_blend + portal_intensity;
                self.spinning_speed =
                    (portal_intensity * 20.0 + nausea_blend * 7.0) / total;
                self.spinning_time += self.spinning_speed;
            }
            let warp_amount = nausea_blend.max(portal_intensity); // screenEffectScale=1
            if warp_amount > 0.0 {
                let mut f6 = 5.0 / (warp_amount * warp_amount + 5.0) - warp_amount * 0.04;
                f6 *= f6;
                let axis = glam::Vec3::new(0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
                let angle = self.spinning_time.to_radians();
                let warp = glam::Mat4::from_axis_angle(axis, angle)
                    * glam::Mat4::from_scale(glam::Vec3::new(1.0 / f6, 1.0, 1.0))
                    * glam::Mat4::from_axis_angle(axis, -angle);
                renderer.camera.set_screen_effect(warp);
            } else {
                renderer.camera.set_screen_effect(glam::Mat4::IDENTITY);
            }

            renderer.flush_camera();

            // Update lightmap texture from day/night + weather.
            {
                let rl = self.cached_snapshot.rain_level;
                let tl = self.cached_snapshot.thunder_level;
                let sf = metavox_render::lightmap::sky_factor(&self.timeline, self.day_time, rl, tl);
                let slc = metavox_render::lightmap::sky_light_color(&self.timeline, self.day_time);
                let params = metavox_render::lightmap::LightmapParams {
                    sky_factor: sf,
                    sky_light_color: slc,
                    ..Default::default()
                };
                renderer.lightmap.update(&renderer.gpu.queue, &params);
            }

            renderer.highlight.set_target(self.highlight_pos);
            renderer.highlight.upload(&renderer.gpu.queue);

            // MC `WorldBorderRenderer` — the forcefield wall around the world
            // border, tinted with the border status color and faded by the
            // camera's distance to the border (`extract`).
            {
                let snap = &self.cached_snapshot;
                let half = snap.border_size / 2.0;
                let min_x = snap.border_center_x - half;
                let max_x = snap.border_center_x + half;
                let min_z = snap.border_center_z - half;
                let max_z = snap.border_center_z + half;
                let cam = [
                    renderer.camera.position.x as f64,
                    renderer.camera.position.y as f64,
                    renderer.camera.position.z as f64,
                ];
                let d0 = (self.options.render_distance * 16) as f64;
                let dist = (cam[0] - min_x)
                    .min(max_x - cam[0])
                    .min(cam[2] - min_z)
                    .min(max_z - cam[2]);
                let near_edge = cam[0] >= max_x - d0
                    || cam[0] <= min_x + d0
                    || cam[2] >= max_z - d0
                    || cam[2] <= min_z + d0;
                let within = cam[0] >= min_x - d0
                    && cam[0] <= max_x + d0
                    && cam[2] >= min_z - d0
                    && cam[2] <= max_z + d0;
                let alpha = if near_edge && within {
                    (1.0 - dist / d0).powi(4).clamp(0.0, 1.0) as f32
                } else {
                    0.0
                };
                let c = snap.border_status_color;
                let tint = [
                    ((c >> 16) & 0xff) as f32 / 255.0,
                    ((c >> 8) & 0xff) as f32 / 255.0,
                    (c & 0xff) as f32 / 255.0,
                ];
                let millis = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let scroll = (millis % 3000) as f32 / 3000.0;
                if renderer.border.set_state(
                    min_x,
                    max_x,
                    min_z,
                    max_z,
                    cam,
                    d0,
                    1000.0,
                    tint,
                    alpha,
                    scroll,
                ) {
                    renderer.border.upload(&renderer.gpu.queue);
                }
            }

            // MC `AbstractEndPortalRenderer` / `TheEndGatewayRenderer` — the
            // animated end portal cube (per portal/gateway block, faces toward
            // non-opaque neighbors) and the gateway spawn/cooldown beam.
            {
                let snap = &self.cached_snapshot;
                let sw = self.shared_world.as_ref();
                // One try_read for the whole pass; when the light worker holds
                // the write lock, neighbors read as AIR (portal faces are
                // depth-culled against opaque blocks anyway).
                let sw_guard = sw.and_then(|s| s.try_read().ok());
                let mut cubes: Vec<metavox_render::portal_effect::PortalCube> =
                    Vec::with_capacity(snap.portal_blocks.len());
                let mut layers: u32 = 15;
                let neighbor = |x: i32, y: i32, z: i32| -> metavox_core::block::BlockState {
                    sw_guard
                        .as_ref()
                        .map(|g| g.world.block_at(x, y, z))
                        .unwrap_or(metavox_core::block::BlockState::AIR)
                };
                for &(pos, kind) in &snap.portal_blocks {
                    let (x, y, z) = (pos[0], pos[1], pos[2]);
                    // MC `shouldRenderFace`: hidden only against other portal/
                    // gateway blocks; faces against opaque blocks are drawn
                    // but depth-culled, so skipping them is equivalent.
                    let faces = [
                        !is_opaque(neighbor(x, y, z + 1)), // S
                        !is_opaque(neighbor(x, y, z - 1)), // N
                        !is_opaque(neighbor(x + 1, y, z)), // E
                        !is_opaque(neighbor(x - 1, y, z)), // W
                        !is_opaque(neighbor(x, y - 1, z)), // D
                        !is_opaque(neighbor(x, y + 1, z)), // U
                    ];
                    if kind == 2 {
                        layers = 16;
                    }
                    cubes.push(metavox_render::portal_effect::PortalCube {
                        pos: [x as f64, y as f64, z as f64],
                        kind,
                        faces,
                    });
                }
                let mut beams: Vec<metavox_render::portal_effect::GatewayBeam> =
                    Vec::with_capacity(snap.gateway_beams.len());
                for &(pos, age, cooldown) in &snap.gateway_beams {
                    // MC `TheEndGatewayRenderer.render`: spawning grows over
                    // 200 ticks, cooling shrinks over the 40-tick cooldown.
                    let (progress, d0, color_argb) = if age < 200.0 {
                        (
                            ((age + sim_alpha) / 200.0).clamp(0.0, 1.0),
                            319.0,
                            0xFF00FFu32, // DyeColor.MAGENTA
                        )
                    } else {
                        (
                            (1.0 - (cooldown as f64 - sim_alpha) / 40.0).clamp(0.0, 1.0),
                            50.0,
                            0xA020F0u32, // DyeColor.PURPLE
                        )
                    };
                    let scale = (progress * std::f64::consts::PI).sin() as f32;
                    let height = (scale as f64 * d0).floor() as i32;
                    if height <= 0 {
                        continue;
                    }
                    let anim_time =
                        (snap.game_time % 40) as f32 + sim_alpha as f32; // floorMod(gameTime, 40)
                    beams.push(metavox_render::portal_effect::GatewayBeam {
                        pos: [pos[0] as f64, pos[1] as f64, pos[2] as f64],
                        height,
                        scale,
                        color_argb,
                        anim_time,
                    });
                }
                renderer.portal.set_params(
                    &renderer.gpu.queue,
                    (((snap.game_time % 24000) as f32 + sim_alpha as f32) / 24000.0),
                    layers,
                );
                renderer.portal.set_cubes(&cubes);
                renderer.portal.set_beams(&beams);
                renderer.portal.upload(&renderer.gpu.queue);
            }

            // Cull sections against the camera frustum before drawing.
            let _t_occl = std::time::Instant::now();
            let frustum = Frustum::from_view_proj(&renderer.camera.view_proj());
            self._ft_vis_count = 0;
            self._ft_drawn_count = 0;
            let _t_occ_upd = std::time::Instant::now();

            // Occlusion culling: refresh the visible-section set for this viewpoint.
            let cam_pos = renderer.camera.position;
            let cam_sec = [
                (cam_pos.x / 16.0).floor() as i32,
                (cam_pos.y / 16.0).floor() as i32,
                (cam_pos.z / 16.0).floor() as i32,
            ];
            // Cached: only recompute when the camera's block position changes
            // (the world read lock can block on the light worker's write lock).
            let cam_block_pos = [
                cam_pos.x.floor() as i32,
                cam_pos.y.floor() as i32,
                cam_pos.z.floor() as i32,
            ];
            if self.smart_cull_block != Some(cam_block_pos) {
                self.smart_cull_block = Some(cam_block_pos);
                let _t_lock = std::time::Instant::now();
                self.smart_cull_value = self
                    .shared_world
                    .as_ref()
                    .map(|s| {
                        let sw = s.read().unwrap();
                        !is_opaque(sw.world.block_at(cam_block_pos[0], cam_block_pos[1], cam_block_pos[2]))
                    })
                    .unwrap_or(true);
                if std::env::var("METAVOX_FRAME_TIMING").is_ok()
                    && _t_lock.elapsed().as_millis() > 5
                {
                    eprintln!("[LOCK] smart_cull read-lock wait {:.1}ms", _t_lock.elapsed().as_secs_f64() * 1000.0);
                }
            }
            let smart_cull = self.smart_cull_value;
            self.occlusion.update(&self.section_meshes, cam_sec, smart_cull);
            let _t_occ_upd = _t_occ_upd.elapsed();

            // MC clouds pass state (mesh/offset updated before the pass so the
            // &mut borrow doesn't overlap the render pass's & borrow).
            let cloud_state = {
                let tick = self.day_time % 24000.0;
                let color = self.timeline.cloud_color_at(tick);
                if color[3] > 0.0 {
                    let state = metavox_render::cloud::CloudState {
                        color,
                        height: metavox_render::cloud::CLOUD_HEIGHT,
                        camera: [cam_pos.x as f64, cam_pos.y as f64, cam_pos.z as f64],
                        game_time: self.cached_snapshot.game_time as i64,
                        partial_tick: sim_alpha as f32,
                        fancy: true,
                    };
                    renderer.update_clouds(&state);
                    Some(state)
                } else {
                    None
                }
            };

            let mut frame = match renderer.begin_frame() {
                Ok(f) => f,
                Err(e) => {
                    let msg = format!("{e}");
                    if msg.contains("OutOfMemory") {
                        std::process::exit(1);
                    }
                    return;
                }
            };

            let screen_descriptor = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [
                    renderer.gpu.config.width,
                    renderer.gpu.config.height,
                ],
                pixels_per_point: egui_winit::pixels_per_point(&self.egui_ctx, &self.window),
            };

            let mut encoder = frame.encoder.take().unwrap();
            let Some(ref mut egui_renderer) = self.egui_renderer else { return };

            for (id, delta) in &full_output.textures_delta.set {
                egui_renderer.update_texture(&renderer.gpu.device, &renderer.gpu.queue, *id, delta);
            }
            egui_renderer.update_buffers(
                &renderer.gpu.device,
                &renderer.gpu.queue,
                &mut encoder,
                &paint_jobs,
                &screen_descriptor,
            );

            // Update entity vertices from snapshots; entities sample world
            // (sky/block) light like chunks do instead of full-bright.
            let _t_ent = std::time::Instant::now();
            {
                let world_guard = self.shared_world.as_ref().and_then(|s| s.try_read().ok());
                let light_fn = |x: f32, y: f32, z: f32| -> u32 {
                    match world_guard.as_ref() {
                        Some(w) => {
                            let (sky, block) = w.world.light_at(
                                x.floor() as i32,
                                y.floor() as i32,
                                z.floor() as i32,
                            );
                            (block as u32) << 4 | (sky as u32) << 20
                        }
                        None => metavox_render::lightmap::FULL_BRIGHT,
                    }
                };
                renderer.update_entities(
                    &entity_snaps,
                    sim_alpha,
                    !self.camera_type.is_first_person(),
                    &light_fn,
                );
            }
            if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
                self._ft_ent_sum += _t_ent.elapsed().as_secs_f64() * 1000.0;
            }

            // Spawn rain particles around the camera when raining.
            if self.cached_snapshot.rain_level > 0.01 {
                let rain_count = (self.cached_snapshot.rain_level * 80.0) as u32;
                let cx = renderer.camera.position.x;
                let cy = renderer.camera.position.y;
                let cz = renderer.camera.position.z;
                let ruv = self.rain_uv;
                let suv = self.splash_uv;
                for _ in 0..rain_count {
                    let ox = (rand_f32(&mut self.rain_seed) - 0.5) * 32.0;
                    let oy = 3.0 + rand_f32(&mut self.rain_seed) * 15.0;
                    let oz = (rand_f32(&mut self.rain_seed) - 0.5) * 32.0;
                    renderer.particle.spawn(
                        metavox_render::particle::ParticleKind::Rain { uv: ruv },
                        [cx + ox, cy + oy, cz + oz],
                        1,
                    );
                }
                // MC ClientLevel.tickWeather: rain also produces splash
                // particles at the ground surface.
                if let Some(ref shared) = self.shared_world {
                    if let Ok(sw) = shared.try_read() {
                        for _ in 0..rain_count / 4 {
                            let ox = (rand_f32(&mut self.rain_seed) - 0.5) * 32.0;
                            let oz = (rand_f32(&mut self.rain_seed) - 0.5) * 32.0;
                            let gy = sw.heightmap.ground_y((cx + ox) as f64, (cz + oz) as f64) as f32;
                            renderer.particle.spawn(
                                metavox_render::particle::ParticleKind::Splash { uv: suv },
                                [cx + ox, gy + 0.1, cz + oz],
                                1,
                            );
                        }
                    }
                }
            }

            // Shadow + particle ground checks under a single read lock.
            {
                let sw_guard = shared_for_closures.as_ref().and_then(|s| s.try_read().ok());
                let ground_fn = |x: f64, z: f64| -> f64 {
                    sw_guard.as_ref().map(|sw| sw.heightmap.ground_y(x, z)).unwrap_or(metavox_worldgen::MIN_Y as f64)
                };
                renderer.update_shadows(&entity_snaps, sim_alpha, &ground_fn);

                let ground_fn_f32 = |x: f32, z: f32| -> f32 {
                    sw_guard.as_ref().map(|sw| sw.heightmap.ground_y(x as f64, z as f64) as f32).unwrap_or(metavox_worldgen::MIN_Y as f32)
                };
                // MC ClientExplosionTracker + ClientPacketListener.handleExplosion:
                // one flash per event (small → single flash, big → emitter),
                // plus up to 512 weighted debris particles across all events.
                if !self.cached_snapshot.explosions.is_empty() {
                    let explosions = std::mem::take(&mut self.cached_snapshot.explosions);
                    let mut total = 0i32;
                    for e in &explosions {
                        total += e.block_count.max(0);
                    }
                    for e in &explosions {
                        let center = [e.center[0] as f32, e.center[1] as f32, e.center[2] as f32];
                        if e.small {
                            // Packet xd=1.0 → HugeExplosionParticle size 1.0.
                            renderer.particle.spawn(
                                metavox_render::particle::ParticleKind::Explosion {
                                    frames: self.explosion_frames.clone(),
                                    size: 1.0,
                                },
                                center,
                                1,
                            );
                        } else {
                            renderer.particle.spawn(
                                metavox_render::particle::ParticleKind::ExplosionEmitter {
                                    frames: self.explosion_frames.clone(),
                                },
                                center,
                                1,
                            );
                        }
                    }
                    // MC WeightedRandom.getRandomItem over blockCount weights.
                    for _ in 0..total.min(512) {
                        let mut roll = rand_f32(&mut self.particle_seed) * total as f32;
                        let mut chosen = 0usize;
                        for (i, e) in explosions.iter().enumerate() {
                            roll -= e.block_count.max(0) as f32;
                            if roll < 0.0 {
                                chosen = i;
                                break;
                            }
                        }
                        let e = &explosions[chosen];
                        let radius = e.radius;
                        let mut dir = [
                            rand_f32(&mut self.particle_seed) * 2.0 - 1.0,
                            rand_f32(&mut self.particle_seed) * 2.0 - 1.0,
                            rand_f32(&mut self.particle_seed) * 2.0 - 1.0,
                        ];
                        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
                        if len > 1.0e-6 {
                            dir[0] /= len;
                            dir[1] /= len;
                            dir[2] /= len;
                        }
                        let f = rand_f32(&mut self.particle_seed).cbrt() * radius;
                        let pos = [
                            e.center[0] as f32 + dir[0] * f,
                            e.center[1] as f32 + dir[1] * f,
                            e.center[2] as f32 + dir[2] * f,
                        ];
                        // MC: only where the block is air.
                        let is_air = match &sw_guard {
                            Some(sw) => sw
                                .world
                                .block_at(pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32)
                                .block_id
                                .0
                                == 0,
                            None => true,
                        };
                        if !is_air {
                            continue;
                        }
                        let r5 = rand_f32(&mut self.particle_seed);
                        let r6 = rand_f32(&mut self.particle_seed);
                        let f1 = 0.5 / (f / radius + 0.1) * r5 * r6 + 0.3;
                        let vel = [dir[0] * f1, dir[1] * f1, dir[2] * f1];
                        if rand_f32(&mut self.particle_seed) < 0.5 {
                            // POOF, scaling 0.5.
                            renderer.particle.spawn(
                                metavox_render::particle::ParticleKind::Poof {
                                    frames: self.explosion_frames.clone(),
                                    vel,
                                },
                                [
                                    e.center[0] as f32 + dir[0] * (f * 0.5),
                                    e.center[1] as f32 + dir[1] * (f * 0.5),
                                    e.center[2] as f32 + dir[2] * (f * 0.5),
                                ],
                                1,
                            );
                        } else {
                            // SMOKE, scaling 1.0.
                            renderer.particle.spawn(
                                metavox_render::particle::ParticleKind::Smoke {
                                    frames: self.smoke_frames.clone(),
                                    vel: Some(vel),
                                },
                                pos,
                                1,
                            );
                        }
                    }
                }
                renderer.update_particles(&ground_fn_f32);
            }

            // MC ClientPacketListener.handleParticleEvent — spawn `/particle`
            // events with the packet's pos/delta/speed/count semantics.
            fn rand_gauss(seed: &mut u64) -> f32 {
                // Box-Muller from the LCG; both uniform draws come from the
                // particle RNG stream like MC's Random.nextGaussian.
                let u1 = (rand_f32(seed) * 2.0 - 1.0).max(1e-9);
                let u2 = rand_f32(seed) * 2.0 - 1.0;
                (-2.0 * u1.abs().ln()).sqrt() * (std::f32::consts::TAU * u2).sin()
            }
            for ev in self.cached_snapshot.particle_events.drain(..) {
                use metavox_render::particle::ParticleKind;
                let kind = match ev.id.as_str() {
                    "block" => {
                        let uv = if ev.block_state >= 0
                            && (ev.block_state as usize) < self.block_particle_uv.len()
                        {
                            self.block_particle_uv[ev.block_state as usize]
                        } else {
                            [0.0, 0.0, 1.0, 1.0]
                        };
                        ParticleKind::BlockBreak { uv }
                    }
                    "smoke" => ParticleKind::Smoke {
                        frames: self.smoke_frames.clone(),
                        vel: None,
                    },
                    "flame" => ParticleKind::Flame { uv: self.flame_uv },
                    "crit" => ParticleKind::Crit { uv: self.crit_uv },
                    "heart" => ParticleKind::Heart { uv: self.heart_uv },
                    "splash" => ParticleKind::Splash { uv: self.splash_uv },
                    "rain" => ParticleKind::Rain { uv: self.rain_uv },
                    "explosion" => ParticleKind::Explosion {
                        frames: self.explosion_frames.clone(),
                        size: 1.0,
                    },
                    "explosion_emitter" => ParticleKind::ExplosionEmitter {
                        frames: self.explosion_frames.clone(),
                    },
                    "poof" => ParticleKind::Poof {
                        frames: self.explosion_frames.clone(),
                        vel: [0.0, 0.0, 0.0],
                    },
                    // ── Phase 6 particle kinds (MC 1.21.11) ──────────────
                    "dust" => ParticleKind::Dust {
                        // The packet carries DustParticleOptions (color, scale)
                        // which ParticleEvent doesn't model — defaults.
                        frames: self.smoke_frames.clone().into_iter().rev().collect(),
                        color: [1.0, 1.0, 1.0],
                        scale: 1.0,
                    },
                    "dust_color_transition" => ParticleKind::DustColorTransition {
                        frames: self.smoke_frames.clone().into_iter().rev().collect(),
                        from: [1.0, 1.0, 1.0],
                        to: [0.5, 0.5, 0.5],
                        scale: 1.0,
                    },
                    "portal" => ParticleKind::Portal {
                        frames: self.smoke_frames.clone(),
                        vel: [
                            (rand_f32(&mut self.particle_seed) * 2.0 - 1.0) * 0.5,
                            (rand_f32(&mut self.particle_seed) * 2.0 - 1.0) * 0.5,
                            (rand_f32(&mut self.particle_seed) * 2.0 - 1.0) * 0.5,
                        ],
                    },
                    "lava" => ParticleKind::Lava {
                        uv: self.lava_uv,
                        smoke_frames: self.smoke_frames.clone(),
                    },
                    "large_smoke" => ParticleKind::LargeSmoke {
                        // particles/large_smoke.json: generic_7..generic_0.
                        frames: self.smoke_frames.clone().into_iter().rev().collect(),
                    },
                    "campfire_smoke" | "campfire_cosy_smoke" => ParticleKind::CampfireSmoke {
                        frames: self.big_smoke_frames.clone(),
                        signal: false,
                    },
                    "campfire_signal_smoke" => ParticleKind::CampfireSmoke {
                        frames: self.big_smoke_frames.clone(),
                        signal: true,
                    },
                    "note" => ParticleKind::Note {
                        // MC NoteParticle uses the packet's x-velocity param
                        // as the pitch; `/particle note dx dy dz speed count`.
                        uv: self.note_uv,
                        pitch: ev.delta[0] as f32,
                    },
                    "happy_villager" => ParticleKind::HappyVillager { uv: self.glint_uv },
                    "angry_villager" => ParticleKind::AngryVillager { uv: self.angry_uv },
                    "totem" | "totem_of_undying" => ParticleKind::Totem {
                        frames: self.glitter_frames.clone(),
                    },
                    "sweep_attack" => ParticleKind::SweepAttack {
                        frames: self.sweep_frames.clone(),
                        // MC: quadSize = 1.0 - d3 * 0.5 (d3 = x-velocity param).
                        size: 1.0 - ev.delta[0] as f32 * 0.5,
                    },
                    "end_rod" => ParticleKind::EndRod {
                        frames: self.glitter_frames.clone(),
                    },
                    "bubble" => ParticleKind::Bubble { uv: self.bubble_uv },
                    "squid_ink" => ParticleKind::SquidInk {
                        frames: self.smoke_frames.clone().into_iter().rev().collect(),
                    },
                    "dripping_water" => ParticleKind::DrippingWater {
                        uv: self.drip_hang_uv,
                        fall_uv: self.drip_fall_uv,
                        land_uv: self.drip_land_uv,
                        land_color: [0.2, 0.3, 1.0],
                    },
                    "falling_water" => ParticleKind::FallingWater {
                        uv: self.drip_fall_uv,
                        land_uv: self.drip_land_uv,
                        land_color: [0.2, 0.3, 1.0],
                    },
                    "dripping_lava" => ParticleKind::DrippingLava {
                        uv: self.drip_hang_uv,
                        fall_uv: self.drip_fall_uv,
                        land_uv: self.drip_land_uv,
                        land_color: [1.0, 0.2857143, 0.083333336],
                    },
                    "falling_lava" => ParticleKind::FallingLava {
                        uv: self.drip_fall_uv,
                        land_uv: self.drip_land_uv,
                        land_color: [1.0, 0.2857143, 0.083333336],
                    },
                    "landing_lava" => ParticleKind::DripLand {
                        uv: self.drip_land_uv,
                        color: [1.0, 0.2857143, 0.083333336],
                    },
                    "falling_dust" => ParticleKind::FallingDust {
                        // MC tints with the block color; ParticleEvent has no
                        // color — white with the generic frames
                        // (particles/falling_dust.json: generic_7..0).
                        frames: self.smoke_frames.clone().into_iter().rev().collect(),
                    },
                    "bubble_column_up" => ParticleKind::BubbleColumnUp { uv: self.bubble_uv },
                    "current_down" => ParticleKind::CurrentDown { uv: self.bubble_uv },
                    "fishing" => ParticleKind::Fishing {
                        frames: self.splash_frames.clone(),
                        vel: [
                            ev.delta[0] as f32 * ev.speed as f32,
                            ev.delta[1] as f32 * ev.speed as f32,
                            ev.delta[2] as f32 * ev.speed as f32,
                        ],
                    },
                    "firework" => ParticleKind::Firework {
                        frames: self.spark_frames.clone(),
                    },
                    "effect" | "entity_effect" => ParticleKind::EntityEffect {
                        frames: self.effect_frames.clone(),
                        color: [1.0, 1.0, 1.0],
                    },
                    "instant_effect" => ParticleKind::InstantEffect {
                        frames: self.spell_frames.clone(),
                        color: [1.0, 1.0, 1.0],
                    },
                    "enchant" => ParticleKind::Enchant {
                        frames: self.sga_frames.clone(),
                    },
                    "witch" => ParticleKind::Witch {
                        frames: self.spell_frames.clone(),
                    },
                    _ => continue,
                };
                let (x, y, z) = (ev.pos[0] as f32, ev.pos[1] as f32, ev.pos[2] as f32);
                if ev.count == 0 {
                    // count==0: one particle at the exact position with
                    // velocity = (speed*dx, speed*dy, speed*dz).
                    renderer.particle.spawn(kind, [x, y, z], 1);
                } else {
                    let (dx, dy, dz) = (ev.delta[0] as f32, ev.delta[1] as f32, ev.delta[2] as f32);
                    for _ in 0..ev.count {
                        renderer.particle.spawn(
                            kind.clone(),
                            [
                                x + rand_gauss(&mut self.particle_seed) * dx,
                                y + rand_gauss(&mut self.particle_seed) * dy,
                                z + rand_gauss(&mut self.particle_seed) * dz,
                            ],
                            1,
                        );
                    }
                }
            }

            {
                let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("main_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &frame.view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: fog.sky_color[0] as f64,
                                g: fog.sky_color[1] as f64,
                                b: fog.sky_color[2] as f64,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &renderer.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });

                // Draw sky background first (fullscreen triangle, no depth write).
                renderer.draw_sky(&mut render_pass);

                // MC `LevelRenderer.addSkyPass`: sun/moon/stars/sunrise unless
                // the camera is inside lava or powder snow, or a mob effect
                // (blindness/darkness) blocks the sky. In the End
                // (`SkyRenderer.renderEndSky`) there is no sun/moon — only a
                // dark void and a static star field.
                let effect_blocks_sky = blindness_dur >= 0 || darkness_blend > 0.0;
                if cam_block.block_id.0 != 28
                    && cam_block.block_id.0 != 17
                    && !effect_blocks_sky
                {
                    let state = if self.cached_snapshot.in_end {
                        metavox_render::sky::CelestialState {
                            sun_angle: 0.0,
                            star_brightness: 1.0,
                            moon_phase: 0,
                            rain_brightness: 1.0,
                            sunrise_color: [0.0, 0.0, 0.0, 1.0],
                            eye_y: renderer.camera.position.y,
                            horizon_height: 0.0,
                        }
                    } else {
                        let tick = self.day_time % 24000.0;
                        let sr = self.timeline.sunrise_sunset_color_at(tick);
                        metavox_render::sky::CelestialState {
                            sun_angle: self.timeline.celestial_sun_angle(tick),
                            star_brightness: self.timeline.star_brightness_at(tick),
                            moon_phase: self.timeline.moon_phase(self.day_time),
                            rain_brightness: 1.0 - self.cached_snapshot.rain_level,
                            sunrise_color: [sr[0] as f32, sr[1] as f32, sr[2] as f32, sr[3] as f32],
                            eye_y: renderer.camera.position.y,
                            horizon_height: 0.0,
                        }
                    };
                    renderer.draw_celestials(&mut render_pass, &state);
                }

                // Draw visible opaque sections, then visible translucent sections.
                // Iterate the occlusion graph's visible set (far smaller than
                // the full section map) and look up each mesh. Pipeline and
                // bind groups are set ONCE per pass (MC sets render-layer state
                // once, then draws every section).
                renderer.begin_block_pass(&mut render_pass);
                for key in self.occlusion.visible_keys() {
                    let Some(sm) = self.section_meshes.get(key) else {
                        continue;
                    };
                    self._ft_vis_count += 1;
                    if let Some(ref om) = sm.opaque {
                        if frustum.intersects_aabb(&sm.aabb) {
                            self._ft_drawn_count += 1;
                            renderer.draw_mesh_fast(&mut render_pass, om);
                        }
                    }
                }
                // Translucent sections draw back-to-front (painter's order).
                // MC sorts quads per section (`MeshData.sortQuads`); the
                // section-level approximation removes the worst blending
                // artifacts (far water drawn after near water) for free.
                {
                    let cam = renderer.camera.position;
                    let mut to_draw: Vec<(&metavox_render::mesh::Mesh, f32)> = Vec::new();
                    for key in self.occlusion.visible_keys() {
                        let Some(sm) = self.section_meshes.get(key) else {
                            continue;
                        };
                        if let Some(ref tm) = sm.translucent {
                            if frustum.intersects_aabb(&sm.aabb) {
                                let cx = (sm.aabb[0] + sm.aabb[3]) * 0.5 - cam.x as f32;
                                let cy = (sm.aabb[1] + sm.aabb[4]) * 0.5 - cam.y as f32;
                                let cz = (sm.aabb[2] + sm.aabb[5]) * 0.5 - cam.z as f32;
                                to_draw.push((tm, cx * cx + cy * cy + cz * cz));
                            }
                        }
                    }
                    to_draw.sort_unstable_by(|a, b| b.1.total_cmp(&a.1)); // far first
                    renderer.begin_translucent_pass(&mut render_pass);
                    for (tm, _) in to_draw {
                        renderer.draw_mesh_translucent_fast(&mut render_pass, tm);
                    }
                }

                // Draw entity shadows (before entities for correct blending).
                renderer.draw_shadows(&mut render_pass);

                // Draw entities (mobs, items, etc.).
                renderer.draw_entities(&mut render_pass);
                renderer.draw_items(&mut render_pass);

                // MC render layers (EyesLayer, EnergySwirlLayer,
                // CrackinessLayer, HumanoidArmorLayer, CapeLayer): flat-color
                // overlays submitted right after the textured bodies.
                renderer.entity.draw_overlays(&mut render_pass, &renderer.camera.bind_group);

                // MC `SignRenderer.renderSignText` — per-frame glyph quads on
                // the sign boards (the highlight-style dynamic draw path).
                if let Some(sign_text) = &mut self.sign_text {
                    if let Some(glyphs) = &self.sign_glyphs {
                        sign_text.update(
                            &renderer.gpu.device,
                            &renderer.gpu.queue,
                            &sign_instances,
                            &self.glyph_uvs,
                        );
                        sign_text.draw(
                            &mut render_pass,
                            &renderer.camera.bind_group,
                            &glyphs.bind_group,
                        );
                    }
                }

                // MC `LevelRenderer` piston animation + door/trapdoor swing:
                // per-frame dynamic boxes with the block atlas (the same
                // highlight-style dynamic draw path).
                if let Some(anim_blocks) = &mut self.anim_blocks {
                    if let Some(atlas_bg) = renderer.atlas.as_ref().map(|a| &a.bind_group) {
                        anim_blocks.update(
                            &renderer.gpu.device,
                            &renderer.gpu.queue,
                            &anim_instances,
                        );
                        anim_blocks.draw(
                            &mut render_pass,
                            &renderer.camera.bind_group,
                            atlas_bg,
                        );
                    }
                }

                // Draw particles (after entities, before UI).
                renderer.draw_particles(&mut render_pass);

                // MC clouds pass: after particles, skipped when the cloud
                // color alpha is zero (MC `LevelRenderer.renderLevel`).
                if cloud_state.is_some() {
                    renderer.draw_clouds(&mut render_pass);
                }

                if self.screen == AppScreen::Playing {
                    renderer.draw_highlight(&mut render_pass);
                    // MC `WorldBorderRenderer` — the wall renders with the
                    // weather pass, after the world and before the hand.
                    renderer.draw_border(&mut render_pass);
                    // MC `AbstractEndPortalRenderer` — after the world so the
                    // depth buffer hides faces behind opaque geometry.
                    renderer.draw_portal_effects(&mut render_pass);
                }
            }

            // First-person hand in its own pass with a cleared depth buffer, so
            // world geometry never occludes it (MC GameRenderer clears the depth
            // texture right before renderItemInHand). The hand still self-depth-tests.
            if self.camera_type.is_first_person() && self.screen == AppScreen::Playing {
                // MC `GameRenderer.getFov(flag=false)`: the hand pass always
                // uses the fixed 70° FOV regardless of the world FOV option,
                // near = 0.05 (the arm sits closer than the world near plane).
                let proj = glam::Mat4::perspective_rh(
                    70.0f32.to_radians(),
                    renderer.camera.aspect,
                    0.05,
                    1000.0,
                );
                let alpha = sim_alpha as f32;
                let inv = &self.cached_snapshot.inventory;
                let main_stack = inv.selected_item().clone();
                let off_stack = inv.get_offhand().clone();
                let held_main = Self::held_item_info(
                    &self.item_registry,
                    &self.block_particle_uv,
                    &self.atlas_uvs,
                    &main_stack,
                );
                let held_off = Self::held_item_info(
                    &self.item_registry,
                    &self.block_particle_uv,
                    &self.atlas_uvs,
                    &off_stack,
                );
                // MC: f3 = swapAnimationScale*(1 - Mth.lerp(oH, H, partial));
                // swapAnimationScale is 1 while equipped.
                let equip_main = 1.0
                    - (self.o_main_hand_height
                        + (self.main_hand_height - self.o_main_hand_height) * alpha);
                let equip_off = 1.0
                    - (self.o_off_hand_height
                        + (self.off_hand_height - self.o_off_hand_height) * alpha);

                // MC ItemInHandRenderer use state: only the hand that started
                // the use plays the animation (evaluateWhichHandsToRender).
                let mut use_anim = metavox_render::hand::HandUseAnim::None;
                let mut use_ticks_left = 0.0f32;
                let mut use_duration = 1.0f32;
                let mut use_is_shield = false;
                if let Some(ref stack) = self.cached_snapshot.use_item {
                    if !main_stack.is_empty() && stack.item == main_stack.item {
                        let id = stack.item.0.as_str();
                        use_anim = match id {
                            "minecraft:bow" => metavox_render::hand::HandUseAnim::Bow,
                            "minecraft:crossbow" => metavox_render::hand::HandUseAnim::Crossbow,
                            "minecraft:trident" => metavox_render::hand::HandUseAnim::Trident,
                            "minecraft:brush" => metavox_render::hand::HandUseAnim::Brush,
                            "minecraft:shield" => {
                                use_is_shield = true;
                                metavox_render::hand::HandUseAnim::Block
                            }
                            _ => {
                                let props = self.item_registry.get(&stack.item);
                                match props
                                    .and_then(|p| p.default_components.consumable())
                                    .map(|c| c.animation)
                                {
                                    Some(metavox_core::component::UseAnimation::Eat)
                                    | Some(metavox_core::component::UseAnimation::Drink) => {
                                        metavox_render::hand::HandUseAnim::Eat
                                    }
                                    Some(metavox_core::component::UseAnimation::Block) => {
                                        metavox_render::hand::HandUseAnim::Block
                                    }
                                    Some(metavox_core::component::UseAnimation::Bow) => {
                                        metavox_render::hand::HandUseAnim::Bow
                                    }
                                    Some(metavox_core::component::UseAnimation::Crossbow) => {
                                        metavox_render::hand::HandUseAnim::Crossbow
                                    }
                                    Some(metavox_core::component::UseAnimation::Spear) => {
                                        metavox_render::hand::HandUseAnim::Trident
                                    }
                                    Some(metavox_core::component::UseAnimation::Brush) => {
                                        metavox_render::hand::HandUseAnim::Brush
                                    }
                                    _ => metavox_render::hand::HandUseAnim::None,
                                }
                            }
                        };
                        if use_anim != metavox_render::hand::HandUseAnim::None {
                            use_ticks_left =
                                self.cached_snapshot.use_item_remaining as f32 - alpha + 1.0;
                            use_duration =
                                (self.cached_snapshot.use_item_total.max(1)) as f32;
                        }
                    }
                }
                // MC: bow/crossbow use hides the off hand.
                let render_off = !(matches!(
                    use_anim,
                    metavox_render::hand::HandUseAnim::Bow
                        | metavox_render::hand::HandUseAnim::Crossbow
                ));

                // MC `ItemInHandRenderer.renderArmWithItem` MAP_ID branch: a
                // main-hand map with an empty offhand is held two-handed in
                // front of the face; otherwise one-handed per hand. The held
                // item sprites are suppressed for map hands (the map quads
                // replace them), and the two-handed case skips the normal
                // arm pass entirely — both arms are drawn in the map grip.
                let main_map_id = main_stack.components.map_id();
                let off_map_id = off_stack.components.map_id();
                let two_handed_map = main_map_id.is_some() && off_stack.is_empty();

                // MC `renderHandsWithItems`: hands lag the view by 10% of
                // the smoothed-orientation delta (xBob/yBob), X then Y.
                let wrap_180 = |a: f32| ((a + 180.0).rem_euclid(360.0)) - 180.0;
                let tilt_x_deg = wrap_180(self.smooth_pitch - renderer.camera.pitch) * 0.1;
                let tilt_y_deg = wrap_180(self.smooth_yaw - renderer.camera.yaw) * 0.1;

                let hand_frame = metavox_render::hand::HandFrame {
                    pitch_deg: renderer.camera.pitch,
                    tilt_x_deg,
                    tilt_y_deg,
                    swing_main: self.swing_time.clamp(0.0, 1.0),
                    swing_off: 0.0,
                    equip_main,
                    equip_off,
                    held_main: if main_map_id.is_some() {
                        None
                    } else {
                        held_main
                    },
                    held_off: if off_map_id.is_some() {
                        None
                    } else {
                        held_off
                    },
                    use_anim,
                    use_ticks_left,
                    use_duration,
                    use_is_shield,
                    render_off,
                    // MC renderArmWithItem: the bare arm renders only when
                    // the main hand is empty.
                    render_main_arm: main_stack.is_empty(),
                };

                let mut hand_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("hand_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &frame.view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &renderer.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                // Always entered: resets the per-frame uniform ring. For the
                // two-handed map MC skips the normal arm pass entirely (the
                // HandFrame suppresses everything — arms draw in the map grip).
                renderer.draw_hands(&mut hand_pass, proj, self.hand_view_extra, &hand_frame);
                if main_map_id.is_some() || off_map_id.is_some() {
                    let map_id = main_map_id.or(off_map_id).unwrap();
                    let map_data = self
                        .cached_snapshot
                        .maps
                        .iter()
                        .find(|m| m.id == map_id);
                    if let Some(md) = map_data {
                        renderer.update_map_texture(md.id, md.colors.as_ref(), md.colors_dirty);
                    }
                    let arrows: Vec<(f32, f32, f32)> = map_data
                        .map(|md| {
                            md.decorations
                                .iter()
                                .filter(|d| d.type_key == "player")
                                .map(|d| (d.x as f32, d.y as f32, d.rot as f32))
                                .collect()
                        })
                        .unwrap_or_default();
                    if two_handed_map {
                        let pose = metavox_render::hand::map_pose(
                            tilt_x_deg,
                            tilt_y_deg,
                            renderer.camera.pitch,
                            equip_main,
                            self.swing_time.clamp(0.0, 1.0),
                            true,
                            true,
                        );
                        renderer.draw_held_map(
                            &mut hand_pass,
                            proj,
                            self.hand_view_extra,
                            pose,
                            map_data.is_some(),
                            &arrows,
                            true,
                            None,
                        );
                    } else {
                        if main_map_id.is_some() {
                            let pose = metavox_render::hand::map_pose(
                                tilt_x_deg,
                                tilt_y_deg,
                                renderer.camera.pitch,
                                equip_main,
                                self.swing_time.clamp(0.0, 1.0),
                                false,
                                true,
                            );
                            let arm = metavox_render::hand::one_handed_map_arm_pose(
                                tilt_x_deg,
                                tilt_y_deg,
                                equip_main,
                                self.swing_time.clamp(0.0, 1.0),
                                true,
                            );
                            renderer.draw_held_map(
                                &mut hand_pass,
                                proj,
                                self.hand_view_extra,
                                pose,
                                map_data.is_some(),
                                &arrows,
                                false,
                                Some((arm, true)),
                            );
                        }
                        if off_map_id.is_some() {
                            let pose = metavox_render::hand::map_pose(
                                tilt_x_deg,
                                tilt_y_deg,
                                renderer.camera.pitch,
                                equip_off,
                                0.0,
                                false,
                                false,
                            );
                            let arm = metavox_render::hand::one_handed_map_arm_pose(
                                tilt_x_deg,
                                tilt_y_deg,
                                equip_off,
                                0.0,
                                false,
                            );
                            renderer.draw_held_map(
                                &mut hand_pass,
                                proj,
                                self.hand_view_extra,
                                pose,
                                map_data.is_some(),
                                &arrows,
                                false,
                                Some((arm, false)),
                            );
                        }
                    }
                }
            }

            // UI pass: screen overlay effects + egui (MC ScreenEffectRenderer + GUI).
            {
                let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ui_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &frame.view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &renderer.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });

                // Screen-effect overlays (MC ScreenEffectRenderer + Gui overlays).
                if self.camera_type.is_first_person() && self.screen == AppScreen::Playing {
                    use metavox_render::screen_effect::{fire_quads, water_quad, BlendMode, ScreenQuad};

                    // Approximation of MC LightTexture.getBrightness(dim, maxLocalRawBrightness):
                    // sky factor (day/night + weather) mapped through the brightness curve.
                    let sky_f = metavox_render::lightmap::sky_factor(
                        &self.timeline,
                        self.day_time,
                        self.cached_snapshot.rain_level,
                        self.cached_snapshot.thunder_level,
                    );
                    let brightness = metavox_render::lightmap::get_brightness(0.0, sky_f);

                    if let Some(atlas) = renderer.atlas.as_ref() {
                        // MC renderTex: view-blocking block fills the screen.
                        if is_opaque(cam_block)
                            && cam_block.block_id.0 != 4
                            && cam_block.block_id.0 != 28
                        {
                            if let Some(&uv) =
                                self.block_particle_uv.get(cam_block.block_id.0 as usize)
                            {
                                if uv[2] > uv[0] && uv[3] > uv[1] {
                                    let quad = ScreenQuad::fullscreen(uv, [0.1, 0.1, 0.1, 1.0]);
                                    renderer.screen_effect.draw(
                                        &mut render_pass,
                                        &renderer.gpu.device,
                                        &renderer.gpu.queue,
                                        &atlas.bind_group,
                                        std::slice::from_ref(&quad),
                                        BlendMode::Alpha,
                                    );
                                }
                            }
                        }
                        // MC renderFire: burning player sees two fire quads.
                        if self.cached_snapshot.player_fire_ticks > 0 {
                            let quads = fire_quads(self.fire_uv);
                            renderer.screen_effect.draw(
                                &mut render_pass,
                                &renderer.gpu.device,
                                &renderer.gpu.queue,
                                &atlas.bind_group,
                                &quads,
                                BlendMode::Alpha,
                            );
                        }
                        // MC Gui.renderPortalOverlay: the nether portal sprite
                        // tinted white, alpha = portal intensity (squared
                        // twice then remapped below full strength).
                        if portal_intensity > 0.0 {
                            let mut f = portal_intensity;
                            if f < 1.0 {
                                f *= f;
                                f *= f;
                                f = f * 0.8 + 0.2;
                            }
                            let quad =
                                ScreenQuad::blit(self.nether_portal_uv, [1.0, 1.0, 1.0, f]);
                            renderer.screen_effect.draw(
                                &mut render_pass,
                                &renderer.gpu.device,
                                &renderer.gpu.queue,
                                &atlas.bind_group,
                                std::slice::from_ref(&quad),
                                BlendMode::Alpha,
                            );
                        }
                    }

                    // MC renderWater: underwater tint (underwater.png, 4x tiled).
                    if cam_block.block_id.0 == 4 {
                        if let Some(tex) = self.underwater_tex.as_ref() {
                            let quad = water_quad(
                                renderer.camera.yaw,
                                renderer.camera.pitch,
                                brightness,
                            );
                            renderer.screen_effect.draw(
                                &mut render_pass,
                                &renderer.gpu.device,
                                &renderer.gpu.queue,
                                &tex.bind_group,
                                std::slice::from_ref(&quad),
                                BlendMode::Alpha,
                            );
                        }
                    }

                    // MC Gui vignette (updateVignetteBrightness + renderVignette).
                    let target = (1.0 - brightness).clamp(0.0, 1.0);
                    self.vignette_brightness += (target - self.vignette_brightness) * 0.01;
                    // MC renderVignette: near the world border the vignette
                    // turns red — `colorFromFloat(1, 0, f, f)` with
                    // f = 1 − dist / max(warningBlocks, min(lerpSpeed *
                    // warningTime, |lerpTarget − size|)).
                    let mut border_vignette = 0.0f32;
                    {
                        let snap = &self.cached_snapshot;
                        let half = snap.border_size / 2.0;
                        let (px, pz) = (snap.player_pos[0], snap.player_pos[2]);
                        let f1 = (px - (snap.border_center_x - half))
                            .min((snap.border_center_x + half) - px)
                            .min(pz - (snap.border_center_z - half))
                            .min((snap.border_center_z + half) - pz);
                        let d0 = (snap.border_lerp_speed * snap.border_warning_time as f64)
                            .min((snap.border_lerp_target - snap.border_size).abs());
                        let d1 = (snap.border_warning_blocks as f64).max(d0);
                        if f1 < d1 {
                            border_vignette = 1.0 - (f1 / d1) as f32;
                        }
                    }
                    let vignette_color = if border_vignette > 0.0 {
                        let f = border_vignette.clamp(0.0, 1.0);
                        [0.0, f, f, 1.0]
                    } else {
                        let f2 = self.vignette_brightness.clamp(0.0, 1.0);
                        [f2, f2, f2, 1.0]
                    };
                    if vignette_color[0] + vignette_color[1] + vignette_color[2] > 0.001 {
                        if let Some(tex) = self.vignette_tex.as_ref() {
                            let quad = ScreenQuad::blit([0.0, 0.0, 1.0, 1.0], vignette_color);
                            renderer.screen_effect.draw(
                                &mut render_pass,
                                &renderer.gpu.device,
                                &renderer.gpu.queue,
                                &tex.bind_group,
                                std::slice::from_ref(&quad),
                                BlendMode::MultiplyInverse,
                            );
                        }
                    }

                    // MC Gui nausea overlay — drawn only when the distortion
                    // setting is below 100% (Gui.render f4 < 1.0 branch).
                    let se_scale = self.options.screen_effect_scale;
                    if nausea_blend > 0.0 && se_scale < 1.0 {
                        if let Some(tex) = self.nausea_tex.as_ref() {
                            let f = nausea_blend * (1.0 - se_scale);
                            let f1 = 2.0 - f; // Mth.lerp(f, 2.0, 1.0)
                            let mut quad = ScreenQuad::blit(
                                [0.0, 0.0, 1.0, 1.0],
                                [0.2 * f, 0.4 * f, 0.2 * f, 1.0],
                            );
                            for c in quad.corners.iter_mut() {
                                c[0] *= f1;
                                c[1] *= f1;
                            }
                            renderer.screen_effect.draw(
                                &mut render_pass,
                                &renderer.gpu.device,
                                &renderer.gpu.queue,
                                &tex.bind_group,
                                std::slice::from_ref(&quad),
                                BlendMode::Additive,
                            );
                        }
                    }

                    // MC Gui cameraOverlay: pumpkin worn on the head.
                    let head = self
                        .cached_snapshot
                        .inventory
                        .get_armor(3)
                        .map(|s| s.item.0.as_str());
                    if matches!(head, Some("minecraft:pumpkin") | Some("minecraft:carved_pumpkin"))
                    {
                        if let Some(tex) = self.pumpkin_tex.as_ref() {
                            let quad =
                                ScreenQuad::blit([0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]);
                            renderer.screen_effect.draw(
                                &mut render_pass,
                                &renderer.gpu.device,
                                &renderer.gpu.queue,
                                &tex.bind_group,
                                std::slice::from_ref(&quad),
                                BlendMode::Alpha,
                            );
                        }
                    }

                    // MC Gui.renderSpyglassOverlay: black bars around a
                    // centered spyglass_scope.png square while scoping.
                    let scoping = self
                        .cached_snapshot
                        .use_item
                        .as_ref()
                        .map(|s| {
                            s.item.0.as_str() == "minecraft:spyglass"
                                && self.cached_snapshot.use_item_remaining > 0
                        })
                        .unwrap_or(false);
                    if scoping {
                        if let Some(tex) = self.spyglass_tex.as_ref() {
                            // MC: i = floor(min(w,h) * min(w/h, h/w) * 1.125).
                            let w = renderer.gpu.config.width as f32;
                            let h = renderer.gpu.config.height as f32;
                            let side =
                                (w.min(h) * (w / h).min(h / w) * 1.125).floor().max(1.0);
                            let a = (side / w).min(1.0); // NDC half-width
                            let b = (side / h).min(1.0); // NDC half-height
                            // Black bars: fullscreen fill first, then the
                            // scope ring (transparent center) on top.
                            renderer.screen_effect.draw(
                                &mut render_pass,
                                &renderer.gpu.device,
                                &renderer.gpu.queue,
                                &tex.bind_group,
                                &[ScreenQuad {
                                    corners: [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]],
                                    uvs: [[0.0, 0.0]; 4],
                                    color: [0.0, 0.0, 0.0, 1.0],
                                }],
                                BlendMode::Alpha,
                            );
                            renderer.screen_effect.draw(
                                &mut render_pass,
                                &renderer.gpu.device,
                                &renderer.gpu.queue,
                                &tex.bind_group,
                                &[ScreenQuad {
                                    corners: [[-a, -b], [a, -b], [a, b], [-a, b]],
                                    uvs: [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                                    color: [1.0, 1.0, 1.0, 1.0],
                                }],
                                BlendMode::Alpha,
                            );
                        }
                    }

                    // MC Gui POWDER_SNOW_OUTLINE_LOCATION: white frost overlay
                    // when freezing — approximated by standing in powder snow
                    // (no freeze-tick tracking in the snapshot).
                    if cam_block.block_id.0 == 17 {
                        if let Some(tex) = self.powder_snow_tex.as_ref() {
                            let quad = ScreenQuad::blit(
                                [0.0, 0.0, 1.0, 1.0],
                                [1.0, 1.0, 1.0, 0.7],
                            );
                            renderer.screen_effect.draw(
                                &mut render_pass,
                                &renderer.gpu.device,
                                &renderer.gpu.queue,
                                &tex.bind_group,
                                std::slice::from_ref(&quad),
                                BlendMode::Alpha,
                            );
                        }
                    }
                }

                {
                    let queue = &renderer.gpu.queue;
                    // Hurt flash: red overlay when recently damaged.
                    if self.cached_snapshot.player_health < self.prev_health {
                        renderer.overlay.draw(&mut render_pass, queue, [1.0, 0.0, 0.0, 0.3]);
                    }
                    // Low health pulse.
                    if self.cached_snapshot.player_health <= 4.0 && self.cached_snapshot.player_health > 0.0 {
                        let pulse = ((self.cached_snapshot.game_time as f32 * 0.1).sin() * 0.5 + 0.5) * 0.2;
                        renderer.overlay.draw(&mut render_pass, queue, [1.0, 0.0, 0.0, pulse]);
                    }
                    // MC lightning flash: while thundering the screen flashes
                    // toward light blue with alpha scaled by thunder level
                    // (the lightmap pulses the same factor).
                    let tl = thunder_level;
                    if self.cached_snapshot.thundering && tl > 0.01 {
                        renderer.overlay.draw(
                            &mut render_pass,
                            queue,
                            [1.0 - tl * 0.25, 1.0 - tl * 0.25, 1.0, tl * 0.35],
                        );
                    }
                }

                let render_pass: &mut wgpu::RenderPass<'static> =
                    unsafe { std::mem::transmute(&mut render_pass) };
                egui_renderer.render(render_pass, &paint_jobs, &screen_descriptor);
            }

            frame.encoder = Some(encoder);
            if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
                const LOG_EVERY: u32 = 120;
                self._ft_frame += 1;
                let frame_ms = _t_frame_start.elapsed().as_secs_f64() * 1000.0;
                self._ft_stream_sum += _t_stream.as_secs_f64() * 1000.0;
                self._ft_occl_sum += _t_occl.elapsed().as_secs_f64() * 1000.0;
                self._ft_frame_sum += frame_ms;
                if self._ft_frame % LOG_EVERY == 0 {
                    let n = LOG_EVERY as f64;
                    let scr_name = match self.screen {
                        AppScreen::Playing => "Playing",
                        AppScreen::Loading => "Loading",
                        AppScreen::Title => "Title",
                        AppScreen::Paused => "Paused",
                        AppScreen::Death => "Death",
                        AppScreen::Inventory => "Inventory",
                        AppScreen::SelectWorld => "SelectWorld",
                        _ => "Other",
                    };
                    eprintln!(
                        "[FRAME] fps={:.1} frame={:.2}ms stream={:.2}ms occl+draw={:.2}ms draw={:.2}ms present={:.2}ms ent={:.2}ms sim={:.2}ms occ_upd={:.2}ms vis={} drawn={} loaded_sections={} pending_light={} scr={}",
                        1000.0 / (self._ft_frame_sum / n),
                        self._ft_frame_sum / n,
                        self._ft_stream_sum / n,
                        self._ft_occl_sum / n,
                        self._ft_draw_sum / n,
                        self._ft_present_sum / n,
                        self._ft_ent_sum / n,
                        self._ft_sim_sum / n,
                        _t_occ_upd.as_secs_f64() * 1000.0,
                        self._ft_vis_count,
                        self._ft_drawn_count,
                        self.section_meshes.len(),
                        self.light_worker
                            .as_ref()
                            .map(|lw| lw.pending.lock().unwrap().len())
                            .unwrap_or(9999),
                        scr_name
                    );
                    eprintln!(
                        "[POS] health={:.0} pos=({:.0},{:.0},{:.0})",
                        self.cached_snapshot.player_health,
                        self.cached_snapshot.player_pos[0],
                        self.cached_snapshot.player_pos[1],
                        self.cached_snapshot.player_pos[2]
                    );
                    // Debug: surface sky-light scan around the camera
                    // (METAVOX_LIGHT_SCAN=1) — finds columns whose surface
                    // baked light is 0 (rendered black).
                    if std::env::var("METAVOX_DECOR_SCAN").is_ok() {
                        // Count decoration blocks (trees/plants) near the camera
                        // to verify the decorated column reaches the world.
                        let p0 = self.cached_snapshot.player_pos;
                        if let Some(sw) = self.shared_world.as_ref().and_then(|s| s.try_read().ok()) {
                            let ccx = (p0[0].floor() as i32).div_euclid(16);
                            let ccz = (p0[2].floor() as i32).div_euclid(16);
                            let mut grass = 0u32;
                            let mut leaves = 0u32;
                            let mut logs = 0u32;
                            for dz in -1..=1i32 {
                                for dx in -1..=1i32 {
                                    let Some(col) = sw.world.get_column(ccx + dx, ccz + dz) else { continue };
                                    for sec in col.sections() {
                                        for b in sec.blocks.iter() {
                                            match b.block_id.0 {
                                                35 => grass += 1,          // short_grass
                                                32 => leaves += 1,         // oak_leaves
                                                29 => logs += 1,           // oak_log
                                                _ => {}
                                            }
                                        }
                                    }
                                }
                            }
                            eprintln!("[DECOR] grass={grass} leaves={leaves} logs={logs}");
                        }
                    }
                    if std::env::var("METAVOX_LIGHT_SCAN").is_ok() {
                        let p0 = self.cached_snapshot.player_pos;
                        let ccx = (p0[0].floor() as i32).div_euclid(16);
                        let ccz = (p0[2].floor() as i32).div_euclid(16);
                        if let Some(sw) = self.shared_world.as_ref().and_then(|s| s.try_read().ok()) {
                            for dz in -1..=1i32 {
                                for dx in -1..=1i32 {
                                    let (cx, cz) = (ccx + dx, ccz + dz);
                                    let Some(col) = sw.world.get_column(cx, cz) else { continue };
                                    let gy = sw.heightmap.ground_y((cx * 16 + 8) as f64, (cz * 16 + 8) as f64) as i32;
                                    let sky = col.sky_light_at(cx * 16 + 8, gy, cz * 16 + 8);
                                    let blk = col.block_light_at(cx * 16 + 8, gy, cz * 16 + 8);
                                    eprintln!("[LSCAN] col=({cx},{cz}) ground_y={gy} sky={sky} block={blk}");
                                }
                            }
                        }
                    }
                    self._ft_stream_sum = 0.0;
                    self._ft_occl_sum = 0.0;
                    self._ft_frame_sum = 0.0;
                    self._ft_draw_sum = 0.0;
                    self._ft_present_sum = 0.0;
                    self._ft_ent_sum = 0.0;
                    self._ft_sim_sum = 0.0;
                }
            }
            let _t_draw_done = std::time::Instant::now();
            let _draw_ms = _t_draw_done.duration_since(_t_frame_start).as_secs_f64() * 1000.0;
            let _present_ms = {
                renderer.finish_frame(frame);
                _t_draw_done.elapsed().as_secs_f64() * 1000.0
            };
            if std::env::var("METAVOX_FRAME_TIMING").is_ok() {
                self._ft_draw_sum += _draw_ms;
                self._ft_present_sum += _present_ms;
            }

            for id in &full_output.textures_delta.free {
                egui_renderer.free_texture(id);
            }

            // ── Per-frame audio/polish updates ──────────────────────
            // Subtitle events collected here and pushed after the audio
            // borrow ends (the push needs &mut self).
            let mut subtitle_events: Vec<metavox_audio::SoundEvent> = Vec::new();
            if let Some(ref mut audio) = self.audio {
                let cp = renderer.camera.position;
                let fwd = renderer.camera.forward();
                audio.set_listener([cp.x, cp.y, cp.z], [fwd.x, fwd.y, fwd.z]);
                audio.set_category_volume(metavox_audio::SoundSource::Master, self.options.volume_master);
                audio.set_category_volume(metavox_audio::SoundSource::Music, self.options.volume_music);
                audio.set_category_volume(metavox_audio::SoundSource::Blocks, self.options.volume_blocks);
                audio.set_category_volume(metavox_audio::SoundSource::Weather, self.options.volume_weather);
                audio.set_category_volume(metavox_audio::SoundSource::Players, self.options.volume_players);
                audio.set_category_volume(metavox_audio::SoundSource::Hostile, self.options.volume_hostile);

                if self.cached_snapshot.player_health < self.prev_health && self.cached_snapshot.player_health > 0.0 {
                    audio.play(metavox_audio::SoundEvent::PlayerHurt, [cp.x, cp.y, cp.z], 1.0, 1.0);
                    subtitle_events.push(metavox_audio::SoundEvent::PlayerHurt);
                }
                if self.cached_snapshot.player_health <= 0.0 && self.prev_health > 0.0 {
                    audio.play(metavox_audio::SoundEvent::PlayerDeath, [cp.x, cp.y, cp.z], 1.0, 1.0);
                    subtitle_events.push(metavox_audio::SoundEvent::PlayerDeath);
                }

                // Entity sounds — drained from server snapshot each frame.
                for ev in self.cached_snapshot.entity_sounds.drain(..) {
                    let pos = [ev.pos[0] as f32, ev.pos[1] as f32, ev.pos[2] as f32];
                    match ev.kind {
                        crate::server::EntitySoundKind::Hurt => {
                            audio.play(metavox_audio::SoundEvent::EntityHurt, pos, 1.0, 1.0);
                            subtitle_events.push(metavox_audio::SoundEvent::EntityHurt);
                        }
                        crate::server::EntitySoundKind::Death => {
                            audio.play(metavox_audio::SoundEvent::EntityDeath, pos, 1.0, 1.0);
                            subtitle_events.push(metavox_audio::SoundEvent::EntityDeath);
                        }
                        crate::server::EntitySoundKind::Ambient => {
                            audio.play(metavox_audio::SoundEvent::EntityHurt, pos, 0.5, 1.0);
                            subtitle_events.push(metavox_audio::SoundEvent::EntityHurt);
                        }
                    }
                }

                // General sound events — drained from server snapshot each frame.
                for (event, pos, volume, pitch) in self.cached_snapshot.sound_events.drain(..) {
                    audio.play(event, [pos[0] as f32, pos[1] as f32, pos[2] as f32], volume, pitch);
                    subtitle_events.push(event);
                }

                if self.cached_snapshot.rain_level > 0.01 && self.rain_loop.is_none() {
                    self.rain_loop = audio.play_looping(metavox_audio::SoundEvent::AmbientRain, self.cached_snapshot.rain_level * 0.5);
                } else if self.cached_snapshot.rain_level <= 0.01 {
                    if let Some(handle) = self.rain_loop.take() {
                        audio.stop_looping(handle);
                    }
                }

                if self.music_delay > 0 {
                    self.music_delay -= 1;
                } else {
                    audio.play_ui(metavox_audio::SoundEvent::MusicGame, 0.3, 1.0);
                    // MC NowPlayingToast (musicToast: pause_and_toast option).
                    if matches!(self.options.music_toast, crate::options::MusicToast::PauseAndToast) {
                        self.now_playing_toasts.push(crate::advancement_ui::NowPlayingToast {
                            track: "Minecraft".to_string(),
                            time_remaining: 5.0,
                        });
                    }
                    self.music_delay = 12000 + (self.cached_snapshot.game_time % 12000) as u32;
                }
            }
            for ev in subtitle_events {
                self.push_subtitle(ev);
            }

            if self.swinging {
                // MC default swing duration is 6 ticks; attackAnim rises 0→1.
                self.swing_time += self.frame_dt as f32 * 20.0 / 6.0;
                if self.swing_time >= 1.0 {
                    self.swinging = false;
                    self.swing_time = 0.0;
                }
            }

            // Debug: auto-drift the camera forward + periodically mine blocks
            // (METAVOX_AUTOSTART=1), reproducing in-game movement + edits.
            if self.debug_autostart && self.screen == AppScreen::Playing {
                self.camera_drift += self.frame_dt * 3.0; // ~3 blocks/s
                if let Some(r) = self.renderer.as_mut() {
                    r.camera.position.x += (self.frame_dt * 3.0) as f32;
                }
                // Debug: simulate forward+sprint+jump input (METAVOX_FLYTEST=1)
                // to exercise the server movement tick headlessly.
                if std::env::var("METAVOX_FLYTEST").is_ok() {
                    self.keys.forward = true;
                    self.keys.sprint = true;
                    self.keys.up = true;
                }
                let _ = self.camera_drift;
                self.edit_timer += self.frame_dt as f32;
                if self.edit_timer > 0.5 && std::env::var("METAVOX_MINETEST").is_ok() {
                    self.edit_timer = 0.0;
                    // Mine the block in front of the camera.
                    if let Some(server) = &self.server {
                        let pos = self.place_target().map(|(_, b, _, _)| b).unwrap_or([0, 0, 0]);
                        server.send(crate::server::ServerCommand::BreakBlock(pos));
                    }
                }
            }

            // Player death → death screen (survival/adventure only).
            if !self.debug_autostart
                && self.screen == AppScreen::Playing
                && self.cached_snapshot.player_health <= 0.0
                && matches!(self.game_mode, GameMode::Survival | GameMode::Adventure)
            {
                self.screen = AppScreen::Death;
                self.set_cursor_captured(false);
            }

            self.prev_health = self.cached_snapshot.player_health;
        } else {
            // Menu screens: render egui only (no game world)
            let mut frame = match renderer.begin_frame() {
                Ok(f) => f,
                Err(e) => {
                    let msg = format!("{e}");
                    if msg.contains("OutOfMemory") {
                        std::process::exit(1);
                    }
                    return;
                }
            };

            let screen_descriptor = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [
                    renderer.gpu.config.width,
                    renderer.gpu.config.height,
                ],
                pixels_per_point: egui_winit::pixels_per_point(&self.egui_ctx, &self.window),
            };

            let mut encoder = frame.encoder.take().unwrap();
            let Some(ref mut egui_renderer) = self.egui_renderer else { return };

            for (id, delta) in &full_output.textures_delta.set {
                egui_renderer.update_texture(&renderer.gpu.device, &renderer.gpu.queue, *id, delta);
            }
            egui_renderer.update_buffers(
                &renderer.gpu.device,
                &renderer.gpu.queue,
                &mut encoder,
                &paint_jobs,
                &screen_descriptor,
            );

            {
                let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("menu_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &frame.view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.08, g: 0.08, b: 0.08, a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &renderer.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });

                let render_pass: &mut wgpu::RenderPass<'static> =
                    unsafe { std::mem::transmute(&mut render_pass) };
                egui_renderer.render(render_pass, &paint_jobs, &screen_descriptor);
            }

            frame.encoder = Some(encoder);
            renderer.finish_frame(frame);

            for id in &full_output.textures_delta.free {
                egui_renderer.free_texture(id);
            }
        }
    }

    fn get_debug_info(&mut self) -> crate::debug_overlay::DebugInfo {
        let pos = (
            self.cached_snapshot.player_pos[0],
            self.cached_snapshot.player_pos[1],
            self.cached_snapshot.player_pos[2],
        );

        let chunk_x = (pos.0.floor() as i32) >> 4;
        let chunk_z = (pos.2.floor() as i32) >> 4;
        let section_x = pos.0.floor() as i32 & 15;
        let section_y = pos.1.floor() as i32;
        let section_z = pos.2.floor() as i32 & 15;

        let facing = if let Some(r) = self.renderer.as_ref() {
            let yaw = r.camera.yaw.to_degrees().rem_euclid(360.0);
            match yaw {
                0.0..=45.0 | 315.0..=360.0 => "south (Towards positive Z)",
                45.0..=135.0 => "west (Towards negative X)",
                135.0..=225.0 => "north (Towards negative Z)",
                _ => "east (Towards positive X)",
            }
        } else {
            "south"
        };

        let biome = self
            .main_gen
            .as_ref()
            .map(|g| g.biome_at_block(pos.0.floor() as i32, pos.1.floor() as i32, pos.2.floor() as i32).to_string())
            .unwrap_or_else(|| "unknown".to_string());

        let entity_count = self.cached_snapshot.entity_count;

        crate::debug_overlay::DebugInfo {
            fps: self.fps,
            position: pos,
            chunk_pos: (chunk_x, chunk_z),
            chunk_section: (section_x, section_y, section_z),
            facing,
            biome,
            loaded_chunks: {
                if let Some(n) = self
                    .shared_world
                    .as_ref()
                    .and_then(|s| s.try_read().ok())
                    .map(|g| g.world.column_count())
                {
                    self.debug_loaded_chunks = n;
                }
                self.debug_loaded_chunks
            },
            loaded_sections: self.section_meshes.len(),
            entity_count,
            game_mode: format!("{:?}", self.game_mode),
            day_time: self.day_time,
            dimension: "minecraft:overworld",
        }
    }

    fn compute_highlight(&self) -> Option<[i32; 3]> {
        let renderer = self.renderer.as_ref()?;
        let shared = self.shared_world.as_ref()?;
        let sw = shared.try_read().ok()?;
        let origin = [
            renderer.camera.position.x,
            renderer.camera.position.y,
            renderer.camera.position.z,
        ];
        let fwd = renderer.camera.forward();
        let dir = [fwd.x, fwd.y, fwd.z];

        let hit = raycast::raycast(origin, dir, 8.0, |wx, wy, wz| {
            !sw.world.block_at(wx, wy, wz).is_air()
        });

        hit.map(|h| h.block_pos)
    }

    /// Collect sign instances for the text pass (MC `SignRenderer`): every
    /// `sign_texts` entry whose block is still an oak_sign / oak_hanging_sign
    /// — the server's `SimState.sign_texts` persists even after the block is
    /// broken, so the client verifies the block. The board yaw comes from
    /// the block state's `ROTATION_16` property (`state_data & 15`, the same
    /// packing `state_models.rs` uses); 0 = facing south (MC
    /// `Direction.fromYRot(0)`). Signs beyond 128 blocks (MC block-entity
    /// render distance) are skipped.
    fn collect_sign_instances(&self) -> Vec<metavox_render::entity::SignInstance> {
        let mut out = Vec::new();
        if self.sign_text.is_none() || self.sign_glyphs.is_none() {
            return out;
        }
        // try_read: the light worker / server holds the world write lock for
        // up to seconds while lighting a slow column — a blocking read here
        // would freeze the whole frame (gdb: render thread stuck in
        // `read_contended`). Signs are cosmetic; skip them for a frame when
        // the lock is busy.
        let Some(sw) = self.shared_world.as_ref().and_then(|s| s.try_read().ok()) else {
            return out;
        };
        let cam = self.cached_snapshot.player_pos;
        for (&pos, lines) in &self.cached_snapshot.sign_texts {
            let dx = pos[0] as f64 - cam[0];
            let dz = pos[2] as f64 - cam[2];
            if dx * dx + dz * dz > 128.0 * 128.0 {
                continue;
            }
            let bs = sw.world.block_at(pos[0], pos[1], pos[2]);
            let (hanging, yaw_deg) = if bs.block_id.0 == self.sign_stand_id {
                (false, ((bs.state_data & 15) as f32) * 22.5)
            } else if bs.block_id.0 == self.sign_hang_id {
                (true, ((bs.state_data & 15) as f32) * 22.5)
            } else {
                continue;
            };
            out.push(metavox_render::entity::SignInstance {
                pos: [pos[0] as f32, pos[1] as f32, pos[2] as f32],
                yaw_deg,
                hanging,
                lines: lines.clone(),
            });
        }
        out
    }

    /// MC `LevelRenderer` piston animation + door/trapdoor swing overlay:
    /// build the per-frame animated-block instances from the snapshot's
    /// `piston_animations` (translation lerp over 2 ticks) and `door_swings`
    /// (hinged panel rotation over 3 ticks). Pistons draw a full cube at the
    /// lerped position; doors/trapdoors draw the 3/16 panel rotated about
    /// the hinge edge — the static per-state bake takes over when the
    /// animation ends.
    fn collect_anim_instances(
        &self,
        alpha: f64,
    ) -> Vec<metavox_render::entity::AnimBlockInstance> {
        let mut out = Vec::new();
        if self.anim_blocks.is_none() {
            return out;
        }
        let tick = self.cached_snapshot.game_time as f64 + alpha;
        let block_uv = |id: u16| -> [f32; 4] {
            let name = self
                .block_registry
                .name(metavox_core::block::BlockId(id));
            self.atlas_uvs
                .get(&format!("textures/block/{name}.png"))
                .map(|r| [r.u0, r.v0, r.u1, r.v1])
                .unwrap_or([0.0, 0.0, 1.0, 1.0])
        };
        let white = u32::from_le_bytes([255, 255, 255, 255]);
        // Pistons: each moved block lerps from → to over 2 ticks (MC's
        // piston extend/retract duration).
        for &(from, to, start) in &self.cached_snapshot.piston_animations {
            let t = ((tick - start as f64) / 2.0).clamp(0.0, 1.0);
            if t >= 1.0 {
                continue;
            }
            let pos = [
                from[0] as f32 + (to[0] - from[0]) as f32 * t as f32,
                from[1] as f32 + (to[1] - from[1]) as f32 * t as f32,
                from[2] as f32 + (to[2] - from[2]) as f32 * t as f32,
            ];
            // The moved block's texture: read the destination cell (the
            // server already finished the instant move).
            let uv = {
                let sw = self.shared_world.as_ref().and_then(|s| s.try_read().ok());
                let bs = sw.as_ref().map(|g| g.world.block_at(to[0], to[1], to[2]));
                bs.map(|b| block_uv(b.block_id.0)).unwrap_or([0.0, 0.0, 1.0, 1.0])
            };
            out.push(metavox_render::entity::AnimBlockInstance {
                pos,
                size: [1.0, 1.0, 1.0],
                pitch_deg: 0.0,
                roll_deg: 0.0,
                yaw_deg: 0.0,
                pivot: [pos[0] + 0.5, 0.0, pos[2] + 0.5],
                uv,
                color: white,
            });
        }
        // Doors / trapdoors: the panel rotates 0→90° (opening, dir=1) or
        // 90→0° (closing) about the hinge edge over 3 ticks.
        for &(pos, start, dir) in &self.cached_snapshot.door_swings {
            let t = ((tick - start as f64) / 3.0).clamp(0.0, 1.0) as f32;
            if t >= 1.0 {
                continue;
            }
            let sw_read = self.shared_world.as_ref().and_then(|s| s.try_read().ok());
            let Some(guard) = sw_read.as_ref() else { continue };
            let bs = guard.world.block_at(pos[0], pos[1], pos[2]);
            let id = bs.block_id.0;
            let is_door = id == 89 || id == 100; // oak_door / iron_door
            let is_trapdoor = id == 134; // oak_trapdoor
            if !is_door && !is_trapdoor {
                continue;
            }
            let uv = block_uv(id);
            let p = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
            if is_door {
                // FACING 2 bits, HINGE bit 3 (raw 0 = left), OPEN bit 4.
                let facing = (bs.state_data & 0b11) as usize;
                let hinge_right = bs.state_data & 8 != 0;
                // Hinge edge for the closed pose: the corner on the hinge
                // side of the FACING edge (the panel is at the facing side).
                let (hx, hz) = match (facing, hinge_right) {
                    (0, false) => (0.0, 0.0), // north, left → west corner
                    (0, true) => (1.0, 0.0),  // north, right → east corner
                    (1, false) => (1.0, 1.0), // south, left → east corner
                    (1, true) => (0.0, 1.0),  // south, right → west corner
                    (2, false) => (0.0, 1.0), // west, left → south corner
                    (2, true) => (0.0, 0.0),  // west, right → north corner
                    (3, false) => (1.0, 0.0), // east, left → north corner
                    _ => (1.0, 1.0),          // east, right → south corner
                };
                let angle = if dir == 1 { t * 90.0 } else { 90.0 * (1.0 - t) };
                out.push(metavox_render::entity::AnimBlockInstance {
                    pos: p,
                    size: [1.0, 1.0, 3.0 / 16.0],
                    pitch_deg: 0.0,
                    roll_deg: 0.0,
                    yaw_deg: angle,
                    pivot: [p[0] + hx, 0.0, p[2] + hz],
                    uv,
                    color: white,
                });
            } else {
                // Trapdoor: FACING 2 bits, OPEN bit 2, HALF bit 3 (raw 1 =
                // bottom). The closed slab (y 0..3/16 bottom, 13/16..1 top)
                // swings about the hinge edge opposite FACING: north → the
                // z=1 edge (pitch), south → z=0 (pitch), west → x=0 (roll),
                // east → x=1 (roll).
                let facing = (bs.state_data & 0b11) as usize;
                let top = bs.state_data & 8 == 0; // raw 1 = bottom
                let sweep = if dir == 1 { t * 90.0 } else { 90.0 * (1.0 - t) };
                let (pivot, pitch, roll) = match facing {
                    // Bottom trapdoors swing the free edge down (negative
                    // pitch), top trapdoors up.
                    0 => ([0.0, if top { 1.0 } else { 0.0 }, 1.0], if top { sweep } else { -sweep }, 0.0),
                    1 => ([0.0, if top { 1.0 } else { 0.0 }, 0.0], if top { sweep } else { -sweep }, 0.0),
                    2 => ([0.0, if top { 1.0 } else { 0.0 }, 0.0], 0.0, if top { -sweep } else { sweep }),
                    _ => ([1.0, if top { 1.0 } else { 0.0 }, 0.0], 0.0, if top { -sweep } else { sweep }),
                };
                out.push(metavox_render::entity::AnimBlockInstance {
                    pos: [p[0], p[1] + if top { 13.0 / 16.0 } else { 0.0 }, p[2]],
                    size: [1.0, 3.0 / 16.0, 1.0],
                    pitch_deg: pitch,
                    roll_deg: roll,
                    yaw_deg: 0.0,
                    pivot: [p[0] + pivot[0], p[1] + pivot[1], p[2] + pivot[2]],
                    uv,
                    color: white,
                });
            }
        }
        out
    }

    /// Raycast the camera ray against snapshot entities (MC `Minecraft.pick`
    /// entity branch). Returns the raw id of the nearest living entity whose
    /// inflated bounding box the ray hits within `max_dist`, or `None`.
    fn pick_entity(&self, max_dist: f32) -> Option<u64> {
        let renderer = self.renderer.as_ref()?;
        let origin = [
            renderer.camera.position.x as f64,
            renderer.camera.position.y as f64,
            renderer.camera.position.z as f64,
        ];
        let fwd = renderer.camera.forward();
        let dir = [fwd.x as f64, fwd.y as f64, fwd.z as f64];

        let mut best: Option<(f64, u64)> = None;
        for snap in &self.cached_snapshot.entities {
            if snap.is_player {
                continue;
            }
            // Approximate per-type half-width / height (position is at the feet).
            let (hw, h) = match snap.entity_type {
                metavox_entity::EntityType::Item => (0.125, 0.25),
                metavox_entity::EntityType::Chicken => (0.2, 0.7),
                metavox_entity::EntityType::Spider => (0.7, 0.9),
                metavox_entity::EntityType::Cow
                | metavox_entity::EntityType::Pig
                | metavox_entity::EntityType::Sheep => (0.45, 1.4),
                _ => (0.3, 1.8),
            };
            // MC inflates the pick box; add a little forgiveness.
            let inf = 0.1;
            let min = [snap.pos[0] - hw - inf, snap.pos[1] - inf, snap.pos[2] - hw - inf];
            let max = [snap.pos[0] + hw + inf, snap.pos[1] + h + inf, snap.pos[2] + hw + inf];

            if let Some(t) = ray_aabb(origin, dir, min, max) {
                if t <= max_dist as f64 && best.map(|(bt, _)| t < bt).unwrap_or(true) {
                    best = Some((t, snap.id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// MC Camera.getMaxZoom — clamp the third-person camera distance so it does
    /// not clip into blocks. Casts 8 rays from the corners of a 0.2-block cube
    /// around the eye position along `dir` and returns the nearest hit distance.
    fn max_camera_zoom(
        shared: &Option<Arc<RwLock<SharedWorld>>>,
        eye: [f32; 3],
        dir: [f32; 3],
        max_dist: f32,
    ) -> f32 {
        let Some(shared) = shared else {
            return max_dist;
        };
        let Ok(sw) = shared.try_read() else {
            return max_dist; // light worker busy: keep the previous zoom
        };
        let mut dist = max_dist;
        for i in 0..8u32 {
            let ox = ((i & 1) as f32 * 2.0 - 1.0) * 0.1;
            let oy = (((i >> 1) & 1) as f32 * 2.0 - 1.0) * 0.1;
            let oz = (((i >> 2) & 1) as f32 * 2.0 - 1.0) * 0.1;
            let start = [eye[0] + ox, eye[1] + oy, eye[2] + oz];
            if let Some(hit) = raycast::raycast(start, dir, dist, |wx, wy, wz| {
                !sw.world.block_at(wx, wy, wz).is_air()
            }) {
                // MC measures the hit distance from the eye position, not the ray start.
                let hx = start[0] + dir[0] * hit.distance - eye[0];
                let hy = start[1] + dir[1] * hit.distance - eye[1];
                let hz = start[2] + dir[2] * hit.distance - eye[2];
                let d = (hx * hx + hy * hy + hz * hz).sqrt();
                if d < dist {
                    dist = d;
                }
            }
        }
        dist
    }

    /// MC `AnimatedTexture.tick` driven at 20 TPS: advance each animated
    /// texture's frame and re-upload changed frames into their atlas region.
    fn tick_animated_textures(
        anims: &mut [AnimatedAtlasTex],
        accum: &mut f64,
        dt: f32,
        queue: &wgpu::Queue,
        atlas: &wgpu::Texture,
    ) {
        if anims.is_empty() {
            return;
        }
        *accum += dt as f64;
        let mut steps = 0u32;
        while *accum >= 0.05 {
            *accum -= 0.05;
            steps += 1;
        }
        if steps == 0 {
            return;
        }
        for anim in anims.iter_mut() {
            for _ in 0..steps {
                anim.sub_tick += 1;
                if anim.sub_tick >= anim.frame_times[anim.frame] {
                    anim.sub_tick = 0;
                    anim.frame = (anim.frame + 1) % anim.frames.len();
                    queue.write_texture(
                        wgpu::ImageCopyTexture {
                            texture: atlas,
                            mip_level: 0,
                            origin: wgpu::Origin3d { x: anim.x, y: anim.y, z: 0 },
                            aspect: wgpu::TextureAspect::All,
                        },
                        &anim.frames[anim.frame],
                        wgpu::ImageDataLayout {
                            offset: 0,
                            bytes_per_row: Some(anim.w * 4),
                            rows_per_image: Some(anim.h),
                        },
                        wgpu::Extent3d {
                            width: anim.w,
                            height: anim.h,
                            depth_or_array_layers: 1,
                        },
                    );
                }
            }
        }
    }

    /// MC `ItemInHandRenderer.tick`: advance main/off-hand equip heights by
    /// ±0.4 per tick toward 1 (item displayed) or 0 (item changed); when a
    /// height drops below 0.1 the displayed item switches to the new one.
    fn tick_hand_heights(&mut self, dt: f32) {
        self.o_main_hand_height = self.main_hand_height;
        self.o_off_hand_height = self.off_hand_height;
        let inv = &self.cached_snapshot.inventory;
        let main = inv.selected_item();
        let off = inv.get_offhand();

        // MC `ItemInHandRenderer.itemUsed`: starting to use an item resets
        // that hand's height to 0 → the item pops back up on re-equip.
        let using_now = self.cached_snapshot.use_item.is_some();
        if using_now && !self.was_using_item {
            if let Some(ref stack) = self.cached_snapshot.use_item {
                if !main.is_empty() && main.item == stack.item {
                    self.main_hand_height = 0.0;
                } else {
                    self.off_hand_height = 0.0;
                }
            }
        }
        self.was_using_item = using_now;

        let main_id = if main.is_empty() { None } else { Some(main.item.clone()) };
        let off_id = if off.is_empty() { None } else { Some(off.item.clone()) };
        let step = (dt * 20.0 * 0.4).min(0.4);
        let f_main = if self.held_main_id == main_id { 1.0 } else { 0.0 };
        let f_off = if self.held_off_id == off_id { 1.0 } else { 0.0 };
        self.main_hand_height = (self.main_hand_height
            + (f_main - self.main_hand_height).clamp(-step, step))
            .clamp(0.0, 1.0);
        self.off_hand_height = (self.off_hand_height
            + (f_off - self.off_hand_height).clamp(-step, step))
            .clamp(0.0, 1.0);
        if self.main_hand_height < 0.1 {
            self.held_main_id = main_id;
        }
        if self.off_hand_height < 0.1 {
            self.held_off_id = off_id;
        }
    }

    /// MC `LocalPlayer.swing`: restart the swing unless one is already in
    /// its first half (swing duration 6 ticks, half = 0.5 progress).
    fn start_swing(&mut self) {
        if !self.swinging || self.swing_time >= 0.5 {
            self.swinging = true;
            self.swing_time = 0.0;
        }
    }

    /// Resolve a held stack to render info: block items use their particle
    /// icon as a cube texture, flat items use their `textures/item` sprite.
    fn held_item_info(
        registry: &metavox_core::item::ItemRegistry,
        block_particle_uv: &[[f32; 4]],
        atlas_uvs: &HashMap<String, AtlasRegion>,
        stack: &metavox_core::item::ItemStack,
    ) -> Option<metavox_render::hand::HeldItemInfo> {
        if stack.is_empty() {
            return None;
        }
        let props = registry.get(&stack.item)?;
        if let Some(bid) = props.block_id {
            let uv = block_particle_uv.get(bid as usize).copied()?;
            if uv[2] > uv[0] && uv[3] > uv[1] {
                return Some(metavox_render::hand::HeldItemInfo { uv, is_block: true });
            }
            return None;
        }
        let name = stack.item.0.strip_prefix("minecraft:").unwrap_or(&stack.item.0);
        let region = atlas_uvs.get(&format!("textures/item/{name}.png"))?;
        Some(metavox_render::hand::HeldItemInfo {
            uv: [region.u0, region.v0, region.u1, region.v1],
            is_block: false,
        })
    }

    /// Measure frame delta time and FPS (survival sim now runs on the server).
    fn tick_survival(&mut self) {
        let now = std::time::Instant::now();
        let dt = self
            .last_frame_time
            .map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);
        self.last_frame_time = Some(now);
        self.frame_dt = dt;

        // Measure FPS across every rendered frame, refreshing twice per second.
        self.fps_frames += 1;
        self.fps_time += dt;
        if self.fps_time >= 0.5 {
            self.fps = (self.fps_frames as f64 / self.fps_time).round() as u32;
            self.fps_frames = 0;
            self.fps_time = 0.0;
        }
    }

    fn break_block(&mut self, pos: [i32; 3]) {
        let Some(ref shared) = self.shared_world else { return };
        let block = {
            let Ok(sw) = shared.try_read() else { return };
            sw.world.block_at(pos[0], pos[1], pos[2])
        };
        if block.is_air() {
            return;
        }

        // MC Tutorial.onDestroyBlock advances the PUNCH_TREE step.
        self.tutorial.on_block_broken();

        // Spawn block break particles — MC levelEvent 2001 spawns 20
        // TerrainParticles using the block's particle icon.
        if let Some(ref mut renderer) = self.renderer {
            let uv = self
                .block_particle_uv
                .get(block.block_id.0 as usize)
                .copied()
                .unwrap_or([0.0, 0.0, 0.0, 0.0]);
            if uv[2] > uv[0] && uv[3] > uv[1] {
                let center = [pos[0] as f32 + 0.5, pos[1] as f32 + 0.5, pos[2] as f32 + 0.5];
                renderer.particle.spawn(
                    metavox_render::particle::ParticleKind::BlockBreak { uv },
                    center,
                    20,
                );
            }
        }

        // MC: play block break sound + start arm swing.
        if let Some(ref mut audio) = self.audio {
            let p = [pos[0] as f32 + 0.5, pos[1] as f32 + 0.5, pos[2] as f32 + 0.5];
            audio.play(metavox_audio::SoundEvent::BlockBreak, p, 1.0, 1.0);
        }
        self.push_subtitle(metavox_audio::SoundEvent::BlockBreak);
        self.start_swing();

        // Server handles set_block + item drop.
        if let Some(ref server) = self.server {
            server.send(crate::server::ServerCommand::BreakBlock(pos));
        }
        self.remesh_column_at(pos);
    }

    fn place_block(&mut self, pos: [i32; 3], clicked: [i32; 3], face: u8, inside: bool) {
        let Some(ref shared) = self.shared_world else { return };
        {
            let Ok(sw) = shared.try_read() else { return };
            if !sw.world.block_at(pos[0], pos[1], pos[2]).is_air() {
                return;
            }
        }

        // Look up the block ID from the snapshot inventory.
        let inv = &self.cached_snapshot.inventory;
        let selected = inv.selected_item();
        if selected.is_empty() {
            return;
        }
        let Some(props) = self.item_registry.get(&selected.item) else {
            return;
        };
        let Some(block_id) = props.block_id else {
            return;
        };

        // Server handles set_block + inventory decrement.
        if let Some(ref server) = self.server {
            server.send(crate::server::ServerCommand::PlaceBlock(pos, block_id, clicked, face, inside));
        }
        if let Some(ref mut audio) = self.audio {
            let p = [pos[0] as f32 + 0.5, pos[1] as f32 + 0.5, pos[2] as f32 + 0.5];
            audio.play(metavox_audio::SoundEvent::BlockPlace, p, 1.0, 1.0);
        }
        self.push_subtitle(metavox_audio::SoundEvent::BlockPlace);
        self.start_swing();
        self.remesh_column_at(pos);
    }

    /// Enqueue the minimal set of sections affected by an edit at `pos` (its own
    /// faces plus adjacent faces/AO that read this block) for remeshing, instead
    /// of rebuilding the whole column. The streaming update rebuilds them next frame.
    fn remesh_column_at(&mut self, pos: [i32; 3]) {
        if let Some(ref mut s) = self.streamer {
            s.enqueue_block_edit(pos);
        }
    }

    /// Returns (placement cell, clicked block, hit face ordinal, inside_block).
    fn place_target(&self) -> Option<([i32; 3], [i32; 3], u8, bool)> {
        let renderer = self.renderer.as_ref()?;
        let shared = self.shared_world.as_ref()?;
        let sw = shared.try_read().ok()?;
        let origin = [
            renderer.camera.position.x,
            renderer.camera.position.y,
            renderer.camera.position.z,
        ];
        let fwd = renderer.camera.forward();
        let dir = [fwd.x, fwd.y, fwd.z];

        let hit = raycast::raycast(origin, dir, 8.0, |wx, wy, wz| {
            !sw.world.block_at(wx, wy, wz).is_air()
        })?;

        // MC VoxelShape.clip: inside = the raycast origin (eye) is inside the
        // clicked block's shape; metavox blocks are full cubes.
        let eye_cell = [
            origin[0].floor() as i32,
            origin[1].floor() as i32,
            origin[2].floor() as i32,
        ];
        let inside = eye_cell == hit.block_pos;

        let offset = face_offset(hit.face);
        Some((
            [
                hit.block_pos[0] + offset[0],
                hit.block_pos[1] + offset[1],
                hit.block_pos[2] + offset[2],
            ],
            hit.block_pos,
            face_to_ord(hit.face),
            inside,
        ))
    }

    fn handle_resize(&mut self, width: u32, height: u32) {
        if let Some(renderer) = &mut self.renderer {
            renderer.resize(width, height);
        }
    }

    // ── Input ──────────────────────────────────────────────────────

    fn handle_mouse_motion(&mut self, dx: f64, dy: f64) {
        if self.screen == AppScreen::Playing && self.cursor_captured {
            if let Some(renderer) = &mut self.renderer {
                renderer.camera.rotate(dx as f32, -dy as f32);
            }
        }
    }

    fn handle_key(&mut self, key: KeyCode, pressed: bool) {
        if !pressed {
            if self.options.key_bindings.matches(GameKey::FORWARD, key) {
                self.keys.forward = false;
            }
            if self.options.key_bindings.matches(GameKey::BACK, key) {
                self.keys.backward = false;
            }
            if self.options.key_bindings.matches(GameKey::LEFT, key) {
                self.keys.left = false;
            }
            if self.options.key_bindings.matches(GameKey::RIGHT, key) {
                self.keys.right = false;
            }
            if self.options.key_bindings.matches(GameKey::JUMP, key) {
                self.keys.up = false;
            }
            if self.options.key_bindings.matches(GameKey::SNEAK, key) {
                self.keys.down = false;
            }
            if self.options.key_bindings.matches(GameKey::SPRINT, key) {
                if self.options.toggle_sprint {
                    self.keys.prev_sprint_key = false;
                } else {
                    self.keys.sprint = false;
                }
            }
            if self.options.key_bindings.matches(GameKey::DEBUG_MODIFIER, key) {
                self.debug_key_held = false;
            }
            return;
        }

        match self.screen {
            AppScreen::Title
            | AppScreen::SelectWorld
            | AppScreen::CreateWorld
            | AppScreen::Death
            | AppScreen::Loading
            | AppScreen::Inventory
            | AppScreen::CraftingTable
            | AppScreen::Furnace
            | AppScreen::BlastFurnace
            | AppScreen::Smoker
            | AppScreen::Hopper
            | AppScreen::Dispenser
            | AppScreen::Merchant
            | AppScreen::Grindstone
            | AppScreen::Stonecutter
            | AppScreen::Loom
            | AppScreen::EnchantingTable
            | AppScreen::BrewingStand
            | AppScreen::Beacon
            | AppScreen::ShulkerBox
            | AppScreen::HorseInventory
            | AppScreen::CreativeInventory
            | AppScreen::Anvil
            | AppScreen::Cartography
            | AppScreen::Smithing
            | AppScreen::Crafter
            | AppScreen::DataPacks
            | AppScreen::Telemetry
            | AppScreen::SignEdit
            | AppScreen::CommandBlockEdit
            | AppScreen::StructureEdit
            | AppScreen::JigsawEdit => {
                // Keyboard handled by egui in menus
            }
            AppScreen::Playing => {
                // When chat is open, game keys are ignored (egui handles input).
                if self.chat_open {
                    return;
                }

                // T: Open chat/command input (MC's key.chat).
                if key == KeyCode::KeyT {
                    self.chat_open = true;
                    self.chat_input.clear();
                    self.set_cursor_captured(false);
                    return;
                }

                // Track debug modifier key + toggle debug overlay (MC's
                // keyDebugModifier / keyDebugOverlay, both default F3).
                if self.options.key_bindings.matches(GameKey::DEBUG_MODIFIER, key) {
                    self.debug_key_held = true;
                }
                if self.options.key_bindings.matches(GameKey::DEBUG_OVERLAY, key) {
                    self.debug_overlay = !self.debug_overlay;
                }

                // F3+N: Toggle spectator mode (MC's keyDebugSpectate).
                if self.debug_key_held && self.options.key_bindings.matches(GameKey::DEBUG_SPECTATE, key) {
                    if self.game_mode != GameMode::Spectator {
                        self.previous_game_mode = self.game_mode;
                        self.game_mode = GameMode::Spectator;
                        tracing::info!("Game mode: Spectator");
                    } else {
                        self.game_mode = self.previous_game_mode;
                        tracing::info!("Game mode: {:?}", self.game_mode);
                    }
                }

                // F3+F4: Open game mode switcher (MC's keyDebugSwitchGameMode).
                if self.debug_key_held && self.options.key_bindings.matches(GameKey::DEBUG_SWITCH_GAME_MODE, key) {
                    self.screen = AppScreen::GameModeSwitcher;
                    self.set_cursor_captured(false);
                }

                // F5: Cycle perspective (MC's keyTogglePerspective).
                if self.options.key_bindings.matches(GameKey::TOGGLE_PERSPECTIVE, key) {
                    self.camera_type = self.camera_type.cycle();
                }

                // F11: Toggle fullscreen (MC's keyFullscreen → winit
                // `Window::set_fullscreen`, borderless on the current
                // monitor).
                if self.options.key_bindings.matches(GameKey::FULLSCREEN, key) {
                    self.options.fullscreen = !self.options.fullscreen;
                    self.apply_fullscreen();
                }

                // E: Open inventory (MC's keyInventory). In creative mode this opens
                // the creative inventory (MC `Minecraft.handleKeybinds` →
                // creative menu), everywhere else the survival inventory.
                if self.options.key_bindings.matches(GameKey::INVENTORY, key) {
                    if self.game_mode == GameMode::Creative {
                        let mut container = crate::container::PlayerContainer::new();
                        container.from_inventory(&self.cached_snapshot.inventory);
                        self.inventory_container = Some(container);
                        self.creative_state.tab = 0;
                        self.creative_state.search.clear();
                        self.creative_state.scroll = 0.0;
                        self.screen = AppScreen::CreativeInventory;
                    } else {
                        let mut container = crate::container::PlayerContainer::new();
                        container.from_inventory(&self.cached_snapshot.inventory);
                        self.inventory_container = Some(container);
                        self.screen = AppScreen::Inventory;
                    }
                    // Ask the server to build the authoritative menu backing
                    // the screen we opened (metavox addition; MC opens the menu
                    // server-side via `player.openMenu`).
                    if let Some(ref server) = self.server {
                        server.send(crate::server::ServerCommand::OpenMenu {
                            kind: "inventory".to_string(),
                            pos: None,
                        });
                    }
                    self.set_cursor_captured(false);
                }

                // MC `key.hotbar.1..9`: select the matching hotbar slot.
                if let Some(k) = hotbar_digit_key(key) {
                    if let Some(ref server) = self.server {
                        server.send(crate::server::ServerCommand::SelectSlot(k));
                    }
                }

                // L: Open advancements screen (MC key.advancements).
                if key == KeyCode::KeyL {
                    self.screen = AppScreen::Advancements;
                    self.set_cursor_captured(false);
                }

                if self.options.key_bindings.matches(GameKey::FORWARD, key) {
                    self.keys.forward = true;
                }
                if self.options.key_bindings.matches(GameKey::BACK, key) {
                    self.keys.backward = true;
                }
                if self.options.key_bindings.matches(GameKey::LEFT, key) {
                    self.keys.left = true;
                }
                if self.options.key_bindings.matches(GameKey::RIGHT, key) {
                    self.keys.right = true;
                }
                if self.options.key_bindings.matches(GameKey::JUMP, key) {
                    self.keys.up = true;
                }
                if self.options.key_bindings.matches(GameKey::SNEAK, key) {
                    self.keys.down = true;
                }
                if self.options.key_bindings.matches(GameKey::SPRINT, key) {
                    if self.options.toggle_sprint {
                        // MC `toggleSprint`: a single press latches/unlatches.
                        if !self.keys.prev_sprint_key {
                            self.keys.sprint_toggled = !self.keys.sprint_toggled;
                        }
                        self.keys.prev_sprint_key = true;
                    } else {
                        self.keys.sprint = true;
                    }
                }
                // Q: drop one of the selected item (MC `key.drop` →
                // `ServerPlayer.drop` → ITEM_DROPPED + DROP).
                if self.options.key_bindings.matches(GameKey::DROP, key) {
                    if let Some(ref server) = self.server {
                        server.send(crate::server::ServerCommand::DropSelected);
                    }
                }
                // F: swap the held item with the offhand (MC `key.swapOffhand`).
                if self.options.key_bindings.matches(GameKey::SWAP_OFFHAND, key) {
                    self.swap_hand_with_offhand();
                }
                if key == KeyCode::Escape {
                    self.set_cursor_captured(false);
                    self.screen = AppScreen::Paused;
                }
            }
            AppScreen::Paused => {
                if key == KeyCode::Escape {
                    self.screen = AppScreen::Playing;
                    self.set_cursor_captured(false);
                }
            }
            AppScreen::ShareToLan => {
                if key == KeyCode::Escape {
                    self.screen = AppScreen::Paused;
                }
            }
            AppScreen::Multiplayer => {
                if key == KeyCode::Escape {
                    self.mp_detector = None;
                    self.screen = AppScreen::Title;
                }
            }
            AppScreen::Inventory => {
                // Inventory key or Escape closes the inventory
                if self.options.key_bindings.matches(GameKey::INVENTORY, key) || key == KeyCode::Escape {
                    if let Some(mut container_owned) = self.inventory_container.take() {
                        write_back_inventory(
                            &mut container_owned,
                            &self.cached_snapshot.inventory,
                            self.server.as_deref(),
                        );
                    }
                    self.screen = AppScreen::Playing;
                    self.set_cursor_captured(true);
                }
                // MC: digits 1-9 swap/pick the matching hotbar slot; Q drops
                // the carried stack back into the inventory.
                if let Some(k) = hotbar_digit_key(key) {
                    self.screen_hotbar_key(k);
                }
                if self.options.key_bindings.matches(GameKey::DROP, key) {
                    self.screen_drop_key();
                }
                // F inside the inventory screen: swap the hovered slot with
                // the offhand (MC `key.swapOffhand` → SWAP button 40).
                if self.options.key_bindings.matches(GameKey::SWAP_OFFHAND, key) {
                    if let Some(container) = self.inventory_container.as_mut() {
                        if let Some(h) = container.container.hovered_slot {
                            container
                                .container
                                .clicked(h as i32, 40, crate::container::ClickType::Swap);
                        }
                    }
                }
            }
            AppScreen::CreativeInventory => {
                // MC creative screen: digit 1-9 places the carried stack into
                // the matching hotbar slot (or picks it up when empty); Q
                // drops the carried stack.
                if let Some(k) = hotbar_digit_key(key) {
                    self.screen_hotbar_key(k);
                }
                if self.options.key_bindings.matches(GameKey::DROP, key) {
                    self.screen_drop_key();
                }
            }
            AppScreen::CraftingTable => {
                if key == KeyCode::Escape {
                    let items = self.crafting_state.drain_grid();
                    if !items.is_empty() {
                        if let Some(ref server) = self.server {
                            let mut inv = self.cached_snapshot.inventory.clone();
                            for stack in items {
                                inv.add_item(stack);
                            }
                            server.send(crate::server::ServerCommand::SetInventory(inv));
                        }
                    }
                    self.screen = AppScreen::Playing;
                    self.set_cursor_captured(true);
                }
                // Q inside the crafting menu (MC `key.drop` THROW): the
                // cursor stack returns to the inventory.
                if self.options.key_bindings.matches(GameKey::DROP, key)
                    && !self.crafting_state.carried.is_empty()
                {
                    let carried = std::mem::take(&mut self.crafting_state.carried);
                    if let Some(ref server) = self.server {
                        let mut inv = self.cached_snapshot.inventory.clone();
                        let leftover = inv.add_item(carried);
                        if !leftover.is_empty() {
                            self.crafting_state.carried = leftover;
                        }
                        server.send(crate::server::ServerCommand::SetInventory(inv));
                    }
                }
            }
            AppScreen::Furnace => {
                if key == KeyCode::Escape {
                    self.screen = AppScreen::Playing;
                    self.set_cursor_captured(true);
                }
                // Q inside the furnace menu (MC `key.drop`): the cursor stack
                // is persisted in the shared player container.
                if self.options.key_bindings.matches(GameKey::DROP, key) {
                    self.screen_drop_key();
                }
            }
            AppScreen::Advancements => {
                if key == KeyCode::Escape || key == KeyCode::KeyL {
                    self.screen = AppScreen::Playing;
                    self.set_cursor_captured(true);
                }
            }
            AppScreen::Stats => {
                if key == KeyCode::Escape {
                    self.screen = AppScreen::Paused;
                    self.set_cursor_captured(false);
                }
            }
            AppScreen::BookEdit => {
                // MC BookEditScreen has no onClose override — Escape closes
                // WITHOUT saving (only the Done button calls saveChanges).
                if key == KeyCode::Escape {
                    self.screen = AppScreen::Playing;
                    self.set_cursor_captured(true);
                }
                // MC keys 266/267 (PageUp/PageDown) turn pages.
                if key == KeyCode::PageUp || key == KeyCode::PageDown {
                    crate::book_ui::edit_page_turn(
                        &mut self.book_edit_state,
                        key == KeyCode::PageDown,
                    );
                }
            }
            AppScreen::BookView => {
                if key == KeyCode::Escape {
                    self.screen = AppScreen::Playing;
                    self.set_cursor_captured(true);
                }
                // MC keys 266/267 (PageUp/PageDown) turn pages; the lectern
                // reports the turn to the server (LecternScreen button 1/2).
                if key == KeyCode::PageUp || key == KeyCode::PageDown {
                    let changed = crate::book_ui::view_page_turn(
                        &mut self.book_view_state,
                        key == KeyCode::PageDown,
                    );
                    if changed {
                        if let Some(pos) = self.book_view_state.lectern_pos {
                            if let Some(ref server) = self.server {
                                server.send(crate::server::ServerCommand::LecternPage {
                                    pos,
                                    page: self.book_view_state.current_page as i32,
                                });
                            }
                        }
                    }
                }
            }
            AppScreen::GameModeSwitcher => {
                if key == KeyCode::Escape {
                    self.screen = AppScreen::Playing;
                    self.set_cursor_captured(true);
                }
                // The switcher key cycles through game modes while open
                if self.options.key_bindings.matches(GameKey::DEBUG_SWITCH_GAME_MODE, key) {
                    let current = match self.game_mode {
                        GameMode::Creative => 0,
                        GameMode::Survival => 1,
                        GameMode::Adventure => 2,
                        GameMode::Spectator => 3,
                    };
                    let next = (current + 1) % 4;
                    self.game_mode = match next {
                        0 => GameMode::Creative,
                        1 => GameMode::Survival,
                        2 => GameMode::Adventure,
                        _ => GameMode::Spectator,
                    };
                    if let Some(ref server) = self.server {
                        server.send(crate::server::ServerCommand::SetGameMode(self.game_mode));
                    }
                    tracing::info!("Game mode: {:?}", self.game_mode);
                }
            }
            AppScreen::Options => {
                // Key rebinding (MC's KeyBindsScreen.keyPressed): the next key
                // press assigns the binding; Escape unbinds it.
                if let Some(gk) = self.options_ctx.rebinding {
                    if key == KeyCode::Escape {
                        self.options
                            .key_bindings
                            .set(gk, crate::keybinds::BoundKey::None);
                    } else {
                        self.options
                            .key_bindings
                            .set(gk, crate::keybinds::BoundKey::Key(key));
                    }
                    self.options_ctx.rebinding = None;
                    self.options.save(&crate::world::game_dir());
                    return;
                }
                if key == KeyCode::Escape {
                    self.options.save(&crate::world::game_dir());
                    self.screen = if self.prev_screen == AppScreen::Title {
                        AppScreen::Title
                    } else {
                        AppScreen::Paused
                    };
                }
            }
        }
    }

    /// MC `Gui` subtitle bookkeeping: queue a subtitle when a sound plays.
    fn push_subtitle(&mut self, ev: metavox_audio::SoundEvent) {
        if !self.options.show_subtitles {
            return;
        }
        if let Some(text) = crate::hud::sound_subtitle(ev) {
            self.subtitles.push((text.to_string(), 5.0));
        }
    }

    /// Tick subtitle timers down (MC `Subtitle` 5.0s display).
    fn tick_subtitles(&mut self) {
        for (_, t) in self.subtitles.iter_mut() {
            *t -= self.frame_dt as f32;
        }
        self.subtitles.retain(|(_, t)| *t > 0.0);
    }

    /// MC `Options.autoJump` (`LivingEntity` auto-jump): walking forward into a
    /// 1-block step presses jump — the block at feet level in front is solid
    /// while the block one higher is air, and the player stands on ground.
    fn auto_jump_wall_ahead(&self) -> bool {
        if !self.options.auto_jump || !self.keys.forward || self.keys.up {
            return false;
        }
        // Player feet (MC bounding box bottom). Uses the cached snapshot; on a
        // remote connection the shared world is the client-level (sparse), so
        // missing blocks read as air and auto-jump safely does nothing.
        let pos = self.cached_snapshot.player_pos;
        let feet = (pos[1] - 0.01).floor() as i32;
        let yaw = self
            .renderer
            .as_ref()
            .map(|r| r.camera.yaw)
            .unwrap_or(0.0);
        // MC yaw convention: 0 = +Z (south), 90 = -X (west).
        let yaw_rad = yaw.to_radians();
        let (dx, dz) = (-yaw_rad.sin(), yaw_rad.cos());
        let (sx, sz) = (
            if dx > 0.5 {
                1
            } else if dx < -0.5 {
                -1
            } else {
                0
            },
            if dz > 0.5 {
                1
            } else if dz < -0.5 {
                -1
            } else {
                0
            },
        );
        if sx == 0 && sz == 0 {
            return false;
        }
        let Some(shared) = self.shared_world.as_ref() else {
            return false;
        };
        let Ok(sw) = shared.try_read() else {
            return false;
        };
        let px = pos[0].floor() as i32;
        let pz = pos[2].floor() as i32;
        let is_solid = |x: i32, y: i32, z: i32| sw.world.block_at(x, y, z).block_id.0 != 0;
        // On ground (block below feet) and a jumpable step ahead: solid at
        // feet, air at feet+1 and feet+2 (head clearance).
        is_solid(px, feet - 1, pz)
            && is_solid(px + sx, feet, pz + sz)
            && !is_solid(px + sx, feet + 1, pz + sz)
            && !is_solid(px + sx, feet + 2, pz + sz)
    }

    fn handle_mouse_button(&mut self, button: MouseButton, pressed: bool) {
        if !pressed {
            if self.options.key_bindings.matches_mouse(GameKey::USE, button) {
                self.use_key_held = false;
            }
            return;
        }

        match self.screen {
            AppScreen::Title
            | AppScreen::SelectWorld
            | AppScreen::Multiplayer
            | AppScreen::CreateWorld
            | AppScreen::Paused
            | AppScreen::Loading
            | AppScreen::Inventory
            | AppScreen::GameModeSwitcher
            | AppScreen::ShareToLan
            | AppScreen::Options
            | AppScreen::CraftingTable
            | AppScreen::Furnace
            | AppScreen::Advancements
            | AppScreen::Stats
            | AppScreen::BookEdit
            | AppScreen::BookView
            | AppScreen::Death
            | AppScreen::BlastFurnace
            | AppScreen::Smoker
            | AppScreen::Hopper
            | AppScreen::Dispenser
            | AppScreen::Merchant
            | AppScreen::Grindstone
            | AppScreen::Stonecutter
            | AppScreen::Loom
            | AppScreen::EnchantingTable
            | AppScreen::BrewingStand
            | AppScreen::Beacon
            | AppScreen::ShulkerBox
            | AppScreen::HorseInventory
            | AppScreen::CreativeInventory
            | AppScreen::Anvil
            | AppScreen::Cartography
            | AppScreen::Smithing
            | AppScreen::Crafter
            | AppScreen::DataPacks
            | AppScreen::Telemetry
            | AppScreen::SignEdit
            | AppScreen::CommandBlockEdit
            | AppScreen::StructureEdit
            | AppScreen::JigsawEdit => {
                // Mouse clicks handled by egui
            }
            AppScreen::Playing => {
                if !self.cursor_captured {
                    if button == MouseButton::Left {
                        self.set_cursor_captured(true);
                    }
                    return;
                }
                match button {
                    _ if self.options.key_bindings.matches_mouse(GameKey::ATTACK, button) => {
                        if self.game_mode.can_interact() {
                            // MC picks entities before blocks within reach.
                            let entity_reach = 3.0;
                            let target_id = self.pick_entity(entity_reach);
                            let block_dist = self.highlight_pos.and_then(|bp| {
                                let renderer = self.renderer.as_ref()?;
                                let ex = renderer.camera.position.x as f64;
                                let ey = renderer.camera.position.y as f64;
                                let ez = renderer.camera.position.z as f64;
                                let dx = bp[0] as f64 + 0.5 - ex;
                                let dy = bp[1] as f64 + 0.5 - ey;
                                let dz = bp[2] as f64 + 0.5 - ez;
                                Some((dx * dx + dy * dy + dz * dz).sqrt())
                            });
                            let attack_entity = match (target_id, block_dist) {
                                (Some(_), None) => true,
                                (Some(_), Some(bd)) => entity_reach as f64 <= bd,
                                (None, _) => false,
                            };
                            if attack_entity {
                                if let Some(id) = target_id {
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::Attack(id));
                                    }
                                    self.start_swing();
                                }
                            } else if let Some(pos) = self.highlight_pos {
                                self.break_block(pos);
                            }
                        }
                    }
                    _ if self.options.key_bindings.matches_mouse(GameKey::USE, button) => {
                        self.use_key_held = true;
                        if self.game_mode.can_interact() {
                            // MC `startUseItem` picks entities before items
                            // and blocks: right-clicking a mob interacts,
                            // never eats/places.
                            let entity_reach = 3.0f32;
                            let target_id = self.pick_entity(entity_reach);
                            let block_dist = self.highlight_pos.and_then(|bp| {
                                let renderer = self.renderer.as_ref()?;
                                let ex = renderer.camera.position.x as f64;
                                let ey = renderer.camera.position.y as f64;
                                let ez = renderer.camera.position.z as f64;
                                let dx = bp[0] as f64 + 0.5 - ex;
                                let dy = bp[1] as f64 + 0.5 - ey;
                                let dz = bp[2] as f64 + 0.5 - ez;
                                Some((dx * dx + dy * dy + dz * dz).sqrt())
                            });
                            let interact_entity = match (target_id, block_dist) {
                                (Some(_), None) => true,
                                (Some(_), Some(bd)) => entity_reach as f64 <= bd,
                                (None, _) => false,
                            };
                            if interact_entity {
                                if let Some(id) = target_id {
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::InteractEntity(id));
                                    }
                                    self.start_swing();
                                    return;
                                }
                            }
                            // MC `CakeBlock.useWithoutItem` — cake is eaten
                            // even with food in hand (useItemOn only
                            // intercepts candles → candle cake, TODO); runs
                            // before the held-food path like MC's block use.
                            if let Some(pos) = self.highlight_pos {
                                let block = self.shared_world.as_ref()
                                    .and_then(|sw| sw.try_read().ok())
                                    .map(|g| g.world.block_at(pos[0], pos[1], pos[2]))
                                    .unwrap_or(metavox_core::block::BlockState::AIR);
                                if block.block_id.0 == 138 {
                                    // cake
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::UseBlock(pos));
                                    }
                                    self.remesh_column_at(pos);
                                    return;
                                }
                            }
                            // MC `RespawnAnchorBlock.useItemOn`: glowstone fuel
                            // with charges < 4 → charge; charges > 0 (any
                            // held item) → useWithoutItem → set spawn or
                            // explode; uncharged without glowstone falls
                            // through to block placement.
                            if let Some(pos) = self.highlight_pos {
                                let block = self.shared_world.as_ref()
                                    .and_then(|sw| sw.try_read().ok())
                                    .map(|g| g.world.block_at(pos[0], pos[1], pos[2]))
                                    .unwrap_or(metavox_core::block::BlockState::AIR);
                                if block.block_id.0 == 168 {
                                    let charges = block.state_data as i32;
                                    let held_glowstone = {
                                        let s = self.cached_snapshot.inventory.selected_item();
                                        !s.is_empty() && s.item.0 == "minecraft:glowstone"
                                    };
                                    if (held_glowstone && charges < 4) || charges > 0 {
                                        if let Some(ref server) = self.server {
                                            server.send(crate::server::ServerCommand::UseBlock(pos));
                                        }
                                        self.start_swing();
                                        return;
                                    }
                                }
                            }
                            // MC `BellBlock.useWithoutItem`: ringing the bell
                            // (always possible, no conditions) → server rings
                            // it, which alerts nearby raiders.
                            if let Some(pos) = self.highlight_pos {
                                let block = self.shared_world.as_ref()
                                    .and_then(|sw| sw.try_read().ok())
                                    .map(|g| g.world.block_at(pos[0], pos[1], pos[2]))
                                    .unwrap_or(metavox_core::block::BlockState::AIR);
                                if block.block_id.0 == 169 {
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::UseBlock(pos));
                                    }
                                    self.start_swing();
                                    return;
                                }
                            }
                            // MC `DecoratedPotBlock.useItemOn/useWithoutItem`:
                            // any right-click (even empty-handed) hits the pot
                            // first — insert the held item or play the fail
                            // sound (1.21.11 has no take-item-with-hand).
                            if let Some(pos) = self.highlight_pos {
                                let block = self.shared_world.as_ref()
                                    .and_then(|sw| sw.try_read().ok())
                                    .map(|g| g.world.block_at(pos[0], pos[1], pos[2]))
                                    .unwrap_or(metavox_core::block::BlockState::AIR);
                                if block.block_id.0 == 172 {
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::UseBlock(pos));
                                    }
                                    self.start_swing();
                                    return;
                                }
                                // MC `LecternBlock.useItemOn`/`useWithoutItem`:
                                // the server decides from its HAS_BOOK state
                                // (book placement vs. opening the LecternMenu).
                                if block.block_id.0 == 174 {
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::UseBlock(pos));
                                    }
                                    self.start_swing();
                                    return;
                                }
                            }
                            // Check if interacting with a container block
                            // (MC `useItemOn` — the block wins over the held
                            // item's `use`).
                            let interacted = if let Some(pos) = self.highlight_pos {
                                let block = self.shared_world.as_ref()
                                    .and_then(|sw| sw.try_read().ok())
                                    .map(|g| g.world.block_at(pos[0], pos[1], pos[2]))
                                    .unwrap_or(metavox_core::block::BlockState::AIR);
                                match block.block_id.0 {
                                    95 => { // crafting_table
                                        self.crafting_state = crate::crafting_ui::CraftingState::default();
                                        self.screen = AppScreen::CraftingTable;
                                        self.set_cursor_captured(false);
                                        // MC `ServerPlayerGameMode.useItemOn` → CraftingMenu
                                        // open → `interact_with_crafting_table` stat.
                                        if let Some(ref server) = self.server {
                                            server.send(crate::server::ServerCommand::OpenUi {
                                                kind: "crafting_table".to_string(),
                                            });
                                        }
                                        true
                                    }
                                    96 => { // furnace
                                        self.screen = AppScreen::Furnace;
                                        self.set_cursor_captured(false);
                                        // MC `FurnaceBlock.use` → `interact_with_furnace`.
                                        if let Some(ref server) = self.server {
                                            server.send(crate::server::ServerCommand::OpenUi {
                                                kind: "furnace".to_string(),
                                            });
                                        }
                                        true
                                    }
                                    // MC `DispenserBlock` / `DropperBlock` /
                                    // `HopperBlock` / `ChestBlock`
                                    // `useWithoutItem` → `player.openMenu`.
                                    131 | 132 => {
                                        let kind = if block.block_id.0 == 131 {
                                            "dispenser"
                                        } else {
                                            "dropper"
                                        };
                                        self.open_block_container(kind, pos);
                                        true
                                    }
                                    133 => {
                                        self.open_block_container("hopper", pos);
                                        true
                                    }
                                    188 => {
                                        self.open_block_container("chest", pos);
                                        true
                                    }
                                    _ => false,
                                }
                            } else {
                                false
                            };
                            if !interacted {
                                // Eat the held food if edible (MC `Item.use` —
                                // before the placement fallback).
                                let ate = {
                                    let inv = &self.cached_snapshot.inventory;
                                    let selected = inv.selected_item();
                                    match self.item_registry.get(&selected.item).and_then(|p| p.food) {
                                        Some(food) if !selected.is_empty()
                                            && (self.cached_snapshot.player_food < 20 || food.always_eat) =>
                                        {
                                            true
                                        }
                                        _ => false,
                                    }
                                };
                                if ate {
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::UseItem);
                                    }
                                    self.start_swing();
                                    return;
                                }
                                // MC `WritableBookItem.use` / `WrittenBookItem.use`:
                                // `openItemGui` (client) + awardStat(ITEM_USED)
                                // (server via UseItem). The GUI opens on air and
                                // on non-interactive blocks alike.
                                let held = self.cached_snapshot.inventory.selected_item();
                                if held.item.0 == "minecraft:writable_book"
                                    || held.item.0 == "minecraft:written_book"
                                {
                                    self.open_book_screen(held.clone());
                                    if let Some(ref server) = self.server {
                                        server.send(crate::server::ServerCommand::UseItem);
                                    }
                                    self.start_swing();
                                    return;
                                }
                                if let Some((place_pos, clicked_pos, face, inside)) = self.place_target() {
                                    self.place_block(place_pos, clicked_pos, face, inside);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// MC `LocalPlayer.openItemGui` (writable book → BookEditScreen) and
    /// `ClientboundOpenBookPacket` → `BookViewScreen` (written book);
    /// `WritableBookItem.use` / `WrittenBookItem.use` award ITEM_USED on the
    /// server via `UseItem`. Like MC `BookAccess.fromItem`, nothing opens
    /// when the stack carries no book content.
    fn open_book_screen(&mut self, book: metavox_core::item::ItemStack) {
        if book.components.writable_book().is_some() {
            self.book_edit_state = crate::book_ui::BookEditState::from_book(&book);
            self.screen = AppScreen::BookEdit;
        } else if book.components.written_book().is_some() {
            self.open_book_viewer(book, None, 0);
        } else {
            return;
        }
        self.set_cursor_captured(false);
    }

    /// Open the reader — MC BookViewScreen for a held written book, or
    /// LecternScreen when `lectern_pos` is set (page turns go to the
    /// server, the page follows `ClientboundContainerSetData`).
    fn open_book_viewer(
        &mut self,
        book: metavox_core::item::ItemStack,
        lectern_pos: Option<[i32; 3]>,
        page: i32,
    ) {
        self.book_view_state = crate::book_ui::BookViewState::from_book(book, lectern_pos, page);
        self.screen = AppScreen::BookView;
        self.set_cursor_captured(false);
    }

    /// Apply the `options.fullscreen` flag to the window (winit
    /// `Fullscreen::Borderless` on the current monitor). No-op when the
    /// window is already in the requested state, so it is safe to call
    /// every frame — the options toggle and F11 both converge here.
    fn apply_fullscreen(&mut self) {
        let want = self.options.fullscreen;
        let is_fullscreen = self.window.fullscreen().is_some();
        if want != is_fullscreen {
            self.window.set_fullscreen(if want {
                Some(winit::window::Fullscreen::Borderless(None))
            } else {
                None
            });
        }
    }

    fn set_cursor_captured(&mut self, captured: bool) {
        self.cursor_captured = captured;
        if captured {
            let _ = self.window.set_cursor_grab(CursorGrabMode::Confined);
            self.window.set_cursor_visible(false);
        } else {
            let _ = self.window.set_cursor_grab(CursorGrabMode::None);
            self.window.set_cursor_visible(true);
        }
    }

    /// MC GuiScale application. egui's `pixels_per_point` already accounts for
    /// the OS display scale, so the GUI Scale option is an additional
    /// multiplier on top (the old, comfortable behavior): 0 = auto (2×),
    /// 1-4 the user-chosen factor. Reapplied only when the value changes so
    /// display-scale jitter can never flicker the UI size.
    /// GUI scale, the simple way: egui's `zoom_factor` is the single knob
    /// that controls the on-screen UI size (it multiplies every widget/font
    /// and the effective pixels-per-point). Bind it straight to the GUI
    /// Scale option — 0 = auto (2×), n = the chosen factor — and re-apply
    /// only when the value changes. No MC `calculateScale` port, no native
    /// DPI math: reading the DPI would only reintroduce the feedback loop
    /// where writing the zoom changed the next read and the UI oscillated
    /// between two sizes.
    fn update_gui_zoom(&mut self) {
    let zoom = match self.options.gui_scale {
        0 => 2.0f32,
        n => (n as f32).clamp(1.0, 8.0),
    };
    if (self.gui_zoom - zoom).abs() < 1e-3 {
        return; // unchanged — keep the current, stable zoom
    }
    tracing::info!("GUI scale: {} -> zoom {}x", self.options.gui_scale, zoom);
    self.gui_zoom = zoom;
    self.egui_ctx.options_mut(|o| o.zoom_factor = zoom);
}

    /// Open a block container screen (MC `player.openMenu` for the chest /
    /// hopper / dispenser menus). The server keeps the contents in
    /// `block_inventories` and syncs them via the snapshot; the client works
    /// on a local copy and persists it on close.
    fn open_block_container(&mut self, kind: &str, pos: [i32; 3]) {
        let block_slots = self
            .cached_snapshot
            .container_inventories
            .get(&pos)
            .cloned()
            .unwrap_or_default();
        let mut ui_state = crate::ui::BlockContainerUi::new(
            kind,
            pos,
            &block_slots,
            &self.cached_snapshot.inventory,
        );
        ui_state.container.hotbar_start = Some(ui_state.hotbar_start());
        ui_state.container.allow_clone = self.game_mode == GameMode::Creative;
        ui_state.container.cooldowns = self.cached_snapshot.player_cooldowns.clone();
        self.block_container_ui = Some(ui_state);
        self.screen = AppScreen::ShulkerBox;
        self.set_cursor_captured(false);
        // MC `ServerPlayerGameMode.useItemOn` → the block's `useWithoutItem`
        // creates the block container server-side. The client requests the
        // authoritative menu to back the screen it opened.
        if let Some(ref server) = self.server {
            server.send(crate::server::ServerCommand::OpenMenu {
                kind: kind.to_string(),
                pos: Some(pos),
            });
        }
    }

    /// Digit 1-9 inside a container screen: swap the hovered slot with the
    /// matching hotbar slot (MC `AbstractContainerScreen.keyPressed` →
    /// `ClickType.SWAP`). Creative screens instead place the carried stack
    /// into (or pick it up from) the hotbar slot directly, like MC's
    /// `CreativeModeInventoryScreen`.
    fn screen_hotbar_key(&mut self, k: usize) {
        // Block containers (hopper/dispenser/shulker) own a separate
        // Container whose hotbar region differs from the player menu.
        if matches!(self.screen, AppScreen::Hopper | AppScreen::Dispenser | AppScreen::ShulkerBox) {
            if let Some(ui_state) = self.block_container_ui.as_mut() {
                if let Some(h) = ui_state.container.hovered_slot {
                    ui_state
                        .container
                        .clicked(h as i32, k as i32, crate::container::ClickType::Swap);
                }
            }
            return;
        }
        if let Some(container) = self.inventory_container.as_mut() {
            if self.game_mode == GameMode::Creative {
                let idx = crate::container::PlayerContainer::HOTBAR_START + k.min(8);
                let _ = container
                    .container
                    .clicked(idx as i32, 0, crate::container::ClickType::Pickup);
            } else if let Some(h) = container.container.hovered_slot {
                // Hotbar-slot hovers are a no-op (MC swaps slot ↔ hotbar).
                let start = crate::container::PlayerContainer::HOTBAR_START as i32;
                if (start..start + 9).contains(&(h as i32)) {
                    return;
                }
                container
                    .container
                    .clicked(h as i32, k as i32, crate::container::ClickType::Swap);
            }
        }
    }

    /// Q inside a container screen (MC `key.drop` THROW): give the cursor
    /// stack back to the player inventory (no per-screen item-entity spawn in
    /// the engine, so items land in the inventory instead of the world).
    fn screen_drop_key(&mut self) {
        match self.screen {
            AppScreen::Hopper | AppScreen::Dispenser | AppScreen::ShulkerBox => {
                if let Some(ui_state) = self.block_container_ui.as_mut() {
                    return_carried_to_inventory(
                        &mut ui_state.container,
                        &self.cached_snapshot.inventory,
                        self.server.as_deref(),
                    );
                }
            }
            _ => {
                if let Some(container) = self.inventory_container.as_mut() {
                    return_carried_to_inventory(
                        &mut container.container,
                        &self.cached_snapshot.inventory,
                        self.server.as_deref(),
                    );
                }
            }
        }
    }

    /// F in world (MC `key.swapOffhand` → `ServerPlayer.swapItemWithOffHand`):
    /// swap the selected item with the offhand.
    fn swap_hand_with_offhand(&mut self) {
        let mut inv = self.cached_snapshot.inventory.clone();
        let sel = inv.selected_slot();
        let main = inv.get(sel).cloned().unwrap_or_default();
        let off = inv.get_offhand().clone();
        inv.set(sel, off);
        inv.set_offhand(main);
        if let Some(ref server) = self.server {
            server.send(crate::server::ServerCommand::SetInventory(inv));
        }
    }

    fn handle_device_event(&mut self, event: &DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event {
            self.handle_mouse_motion(delta.0, delta.1);
        }
        // MC `MouseHandler.onScroll` → creative/search hotbar scrolling: the
        // wheel cycles the selected hotbar slot while playing.
        if let DeviceEvent::MouseWheel { delta, .. } = event {
            if self.screen == AppScreen::Playing && self.cursor_captured {
                let dy = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => *y as i32,
                    winit::event::MouseScrollDelta::PixelDelta(p) => (p.y / 64.0) as i32,
                };
                if dy != 0 {
                    let cur = self.cached_snapshot.inventory.selected_slot() as i32;
                    let next = (cur + dy).rem_euclid(9) as usize;
                    if let Some(ref server) = self.server {
                        server.send(crate::server::ServerCommand::SelectSlot(next));
                    }
                }
            }
        }
    }
}

fn rand_f32(seed: &mut u64) -> f32 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*seed >> 33) as f32) / (u32::MAX as f32)
}

fn face_offset(face: FaceDirection) -> [i32; 3] {
    match face {
        FaceDirection::Down => [0, -1, 0],
        FaceDirection::Up => [0, 1, 0],
        FaceDirection::North => [0, 0, -1],
        FaceDirection::South => [0, 0, 1],
        FaceDirection::West => [-1, 0, 0],
        FaceDirection::East => [1, 0, 0],
    }
}

/// MC `key.hotbar.1..9` → hotbar slot index (0-8).
fn hotbar_digit_key(key: winit::keyboard::KeyCode) -> Option<usize> {
    use winit::keyboard::KeyCode;
    Some(match key {
        KeyCode::Digit1 => 0,
        KeyCode::Digit2 => 1,
        KeyCode::Digit3 => 2,
        KeyCode::Digit4 => 3,
        KeyCode::Digit5 => 4,
        KeyCode::Digit6 => 5,
        KeyCode::Digit7 => 6,
        KeyCode::Digit8 => 7,
        KeyCode::Digit9 => 8,
        _ => return None,
    })
}

/// MC `Direction` ordinal (DOWN=0 … EAST=5) for the UseItemOn packet.
fn face_to_ord(face: FaceDirection) -> u8 {
    match face {
        FaceDirection::Down => 0,
        FaceDirection::Up => 1,
        FaceDirection::North => 2,
        FaceDirection::South => 3,
        FaceDirection::West => 4,
        FaceDirection::East => 5,
    }
}

/// Best-effort: open a save folder in the system file manager (MC opens the
/// platform file explorer from the world list; the engine shells out).
fn open_world_folder(path: std::path::PathBuf) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&path).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(&path).spawn();
}

/// Render one chat log line: tellraw JSON components (clickable, hoverable)
/// or legacy §-coded text — MC `Gui.renderChat` + `ClickEvent` dispatch.
/// Free function so the egui closure only captures disjoint `Game` fields.
fn render_chat_line(
    ui: &mut egui::Ui,
    msg: &str,
    server: Option<&dyn crate::server::ServerBackend>,
    chat_open: &mut bool,
    chat_input: &mut String,
) {
    let ctx = ui.ctx().clone();
    let font = egui::FontId::proportional(14.0);
    crate::hud::render_rich_chat(ui, msg, font, &mut |action, value| match action {
        "run_command" => {
            // MC `ClickEvent.Action.RUN_COMMAND`: run the command through
            // the normal chat path.
            let cmd = if value.starts_with('/') {
                value.to_string()
            } else {
                format!("/{}", value)
            };
            if let Some(server) = server {
                server.send(crate::server::ServerCommand::Chat(cmd));
            }
        }
        "suggest_command" => {
            // MC `ClickEvent.Action.SUGGEST_COMMAND`: fill the chat input.
            *chat_input = value.to_string();
            *chat_open = true;
        }
        "copy_to_clipboard" => {
            // MC `ClickEvent.Action.COPY_TO_CLIPBOARD`.
            ctx.copy_text(value.to_string());
        }
        "open_url" => {
            // MC `ClickEvent.Action.OPEN_URL` — the engine has no
            // browser-open helper, so the link is ignored.
            let _ = value;
        }
        _ => {}
    });
}

fn format_last_played(timestamp: u64) -> String {
    if timestamp == 0 {
        return "Never".to_string();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let diff = now.saturating_sub(timestamp);

    if diff < 60 {
        "Just now".to_string()
    } else if diff < 3600 {
        format!("{} minutes ago", diff / 60)
    } else if diff < 86400 {
        format!("{} hours ago", diff / 3600)
    } else if diff < 604800 {
        format!("{} days ago", diff / 86400)
    } else {
        format!("{} weeks ago", diff / 604800)
    }
}

/// Load a 256×256 colormap PNG and return its pixels as a flat u32 array
/// (index = y*256+x, value = 0x00RRGGBB).
fn load_colormap(assets: &AssetSystem, path: &str) -> Vec<u32> {
    let mut pixels = vec![0u32; 65536];
    if let Ok(data) = assets.read(path) {
        if let Ok(img) = metavox_asset::texture::decode_png(&data) {
            let img = metavox_asset::texture::first_frame(img);
            for (i, chunk) in img.data.chunks(4).enumerate() {
                if i >= 65536 {
                    break;
                }
                let (r, g, b) = (chunk[0] as u32, chunk[1] as u32, chunk[2] as u32);
                pixels[i] = (r << 16) | (g << 8) | b;
            }
        }
    }
    pixels
}

/// Scan resolved block models and collect all unique texture paths needed.
fn collect_texture_paths(models: &[Option<BakedBlockModel>]) -> Vec<String> {
    let mut paths = std::collections::BTreeSet::new();
    for model in models.iter().flatten() {
        for element in &model.elements {
            for face in &element.faces {
                let path = face
                    .texture
                    .strip_prefix("minecraft:")
                    .unwrap_or(&face.texture);
                paths.insert(format!("textures/{}.png", path));
            }
        }
    }
    paths.into_iter().collect()
}

struct App {
    game: Option<Game>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let window_attrs = WindowAttributes::default()
            .with_title("metavox")
            .with_inner_size(LogicalSize::new(1280, 720));

        let window = Arc::new(event_loop.create_window(window_attrs).unwrap());
        let mut game = Game::new(window);
        game.init();
        self.game = Some(game);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let Some(game) = &mut self.game else { return };

        // Forward to egui first
        let egui_consumed = game.egui_state.on_window_event(&game.window, &event).consumed;

        // If egui consumed the event and we're in a menu, don't forward to game
        let in_menu = matches!(
            game.screen,
            AppScreen::Title | AppScreen::SelectWorld | AppScreen::CreateWorld | AppScreen::Paused | AppScreen::Loading
        );
        if egui_consumed && in_menu {
            if let WindowEvent::CloseRequested = event {
                event_loop.exit();
            }
            if let WindowEvent::RedrawRequested = event {
                game.window.request_redraw();
            }
            return;
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                game.render();
                game.window.request_redraw();
            }
            WindowEvent::Resized(size) => {
                game.handle_resize(size.width, size.height);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(keycode) = event.physical_key {
                    game.handle_key(keycode, event.state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseInput { button, state, .. } if !egui_consumed => {
                game.handle_mouse_button(button, state == ElementState::Pressed);
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if let Some(game) = &mut self.game {
            if game.screen == AppScreen::Playing {
                game.handle_device_event(&event);
            }
        }
    }
}

pub fn run() {
    let event_loop = EventLoop::new().unwrap();
    let mut app = App { game: None };
    event_loop.run_app(&mut app).unwrap();
}

/// Ray vs axis-aligned bounding box (slab method). Returns the nearest
/// positive intersection distance, or `None` for a miss.
fn ray_aabb(origin: [f64; 3], dir: [f64; 3], min: [f64; 3], max: [f64; 3]) -> Option<f64> {
    let mut tmin = 0.0_f64;
    let mut tmax = f64::INFINITY;
    for i in 0..3 {
        if dir[i].abs() < 1e-12 {
            if origin[i] < min[i] || origin[i] > max[i] {
                return None;
            }
        } else {
            let inv = 1.0 / dir[i];
            let mut t1 = (min[i] - origin[i]) * inv;
            let mut t2 = (max[i] - origin[i]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

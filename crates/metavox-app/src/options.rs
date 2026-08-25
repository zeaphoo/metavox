//! Game options — mirrors MC's `Options.java`.
//!
//! Stores all user-configurable settings and persists them to `options.txt`.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::keybinds::KeyBindings;

/// Graphics quality preset (MC's `GraphicsStatus`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum GraphicsQuality {
    Fast,
    #[default]
    Fancy,
    Fabulous,
}

impl GraphicsQuality {
    pub fn name(self) -> &'static str {
        match self {
            GraphicsQuality::Fast => "Fast",
            GraphicsQuality::Fancy => "Fancy",
            GraphicsQuality::Fabulous => "Fabulous",
        }
    }

    pub fn next(self) -> Self {
        match self {
            GraphicsQuality::Fast => GraphicsQuality::Fancy,
            GraphicsQuality::Fancy => GraphicsQuality::Fabulous,
            GraphicsQuality::Fabulous => GraphicsQuality::Fast,
        }
    }
}

/// Cloud rendering mode (MC's `CloudStatus`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum CloudStatus {
    Off,
    #[default]
    Fast,
    Fancy,
}

impl CloudStatus {
    pub fn name(self) -> &'static str {
        match self {
            CloudStatus::Off => "OFF",
            CloudStatus::Fast => "Fast",
            CloudStatus::Fancy => "Fancy",
        }
    }

    pub fn next(self) -> Self {
        match self {
            CloudStatus::Off => CloudStatus::Fast,
            CloudStatus::Fast => CloudStatus::Fancy,
            CloudStatus::Fancy => CloudStatus::Off,
        }
    }
}

/// Particle rendering mode (MC's `ParticleStatus`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum ParticleStatus {
    All,
    #[default]
    Decreased,
    Minimal,
}

impl ParticleStatus {
    pub fn name(self) -> &'static str {
        match self {
            ParticleStatus::All => "All",
            ParticleStatus::Decreased => "Decreased",
            ParticleStatus::Minimal => "Minimal",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ParticleStatus::All => ParticleStatus::Decreased,
            ParticleStatus::Decreased => ParticleStatus::Minimal,
            ParticleStatus::Minimal => ParticleStatus::All,
        }
    }
}

/// Main hand preference (MC's `HumanoidArm`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum MainHand {
    #[default]
    Right,
    Left,
}

impl MainHand {
    pub fn name(self) -> &'static str {
        match self {
            MainHand::Right => "Right",
            MainHand::Left => "Left",
        }
    }

    pub fn next(self) -> Self {
        match self {
            MainHand::Right => MainHand::Left,
            MainHand::Left => MainHand::Right,
        }
    }
}

/// Attack indicator mode (MC's `AttackIndicatorStatus`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum AttackIndicator {
    Off,
    #[default]
    Crosshair,
    Hotbar,
}

impl AttackIndicator {
    pub fn name(self) -> &'static str {
        match self {
            AttackIndicator::Off => "OFF",
            AttackIndicator::Crosshair => "Crosshair",
            AttackIndicator::Hotbar => "Hotbar",
        }
    }

    pub fn next(self) -> Self {
        match self {
            AttackIndicator::Off => AttackIndicator::Crosshair,
            AttackIndicator::Crosshair => AttackIndicator::Hotbar,
            AttackIndicator::Hotbar => AttackIndicator::Off,
        }
    }
}

/// Chat visibility mode (MC's `ChatVisibility`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum ChatVisibility {
    #[default]
    Full,
    Commands,
    Hidden,
}

impl ChatVisibility {
    pub fn name(self) -> &'static str {
        match self {
            ChatVisibility::Full => "Shown",
            ChatVisibility::Commands => "Commands Only",
            ChatVisibility::Hidden => "Hidden",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ChatVisibility::Full => ChatVisibility::Commands,
            ChatVisibility::Commands => ChatVisibility::Hidden,
            ChatVisibility::Hidden => ChatVisibility::Full,
        }
    }
}

/// Narrator mode (MC's `NarratorStatus`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum NarratorStatus {
    #[default]
    Off,
    All,
    Chat,
    System,
}

impl NarratorStatus {
    pub fn name(self) -> &'static str {
        match self {
            NarratorStatus::Off => "OFF",
            NarratorStatus::All => "Narrates All",
            NarratorStatus::Chat => "Narrates Chat",
            NarratorStatus::System => "Narrates System",
        }
    }

    pub fn next(self) -> Self {
        match self {
            NarratorStatus::Off => NarratorStatus::All,
            NarratorStatus::All => NarratorStatus::Chat,
            NarratorStatus::Chat => NarratorStatus::System,
            NarratorStatus::System => NarratorStatus::Off,
        }
    }

    /// Numeric level used by the options file / UI (MC `NarratorStatus.getId`:
    /// 0 = OFF, 1 = ALL, 2 = CHAT, 3 = SYSTEM).
    pub fn level(self) -> u8 {
        match self {
            NarratorStatus::Off => 0,
            NarratorStatus::All => 1,
            NarratorStatus::Chat => 2,
            NarratorStatus::System => 3,
        }
    }

    /// Whether this mode narrates chat messages (MC `NarratorStatus` CHAT
    /// includes chat; ALL includes everything).
    pub fn narrates_chat(self) -> bool {
        matches!(self, NarratorStatus::All | NarratorStatus::Chat)
    }

    /// Whether this mode narrates system messages (MC SYSTEM = system only;
    /// ALL includes everything).
    pub fn narrates_system(self) -> bool {
        matches!(self, NarratorStatus::All | NarratorStatus::System)
    }
}

/// Chunk builder mode (MC's `PrioritizeChunkUpdates`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum ChunkBuilder {
    #[default]
    None,
    PlayerAffected,
    Nearby,
}

impl ChunkBuilder {
    pub fn name(self) -> &'static str {
        match self {
            ChunkBuilder::None => "Threaded",
            ChunkBuilder::PlayerAffected => "Semi Blocking",
            ChunkBuilder::Nearby => "Fully Blocking",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ChunkBuilder::None => ChunkBuilder::PlayerAffected,
            ChunkBuilder::PlayerAffected => ChunkBuilder::Nearby,
            ChunkBuilder::Nearby => ChunkBuilder::None,
        }
    }
}

/// Texture filtering method (MC's `TextureFilteringMethod`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum TextureFiltering {
    #[default]
    None,
    Rgss,
    Anisotropic,
}

impl TextureFiltering {
    pub fn name(self) -> &'static str {
        match self {
            TextureFiltering::None => "None",
            TextureFiltering::Rgss => "RGSS",
            TextureFiltering::Anisotropic => "Anisotropic",
        }
    }

    pub fn next(self) -> Self {
        match self {
            TextureFiltering::None => TextureFiltering::Rgss,
            TextureFiltering::Rgss => TextureFiltering::Anisotropic,
            TextureFiltering::Anisotropic => TextureFiltering::None,
        }
    }
}

/// Inactivity FPS limit mode (MC's `InactivityFpsLimit`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum InactivityFpsLimit {
    Minimized,
    #[default]
    Afk,
}

impl InactivityFpsLimit {
    pub fn name(self) -> &'static str {
        match self {
            InactivityFpsLimit::Minimized => "Minimized",
            InactivityFpsLimit::Afk => "AFK",
        }
    }

    pub fn next(self) -> Self {
        match self {
            InactivityFpsLimit::Minimized => InactivityFpsLimit::Afk,
            InactivityFpsLimit::Afk => InactivityFpsLimit::Minimized,
        }
    }
}

/// Music playback frequency (MC's `MusicManager.MusicFrequency`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum MusicFrequency {
    #[default]
    Default,
    Frequent,
    Constant,
}

impl MusicFrequency {
    pub fn name(self) -> &'static str {
        match self {
            MusicFrequency::Default => "Default",
            MusicFrequency::Frequent => "Frequent",
            MusicFrequency::Constant => "Constant",
        }
    }

    pub fn next(self) -> Self {
        match self {
            MusicFrequency::Default => MusicFrequency::Frequent,
            MusicFrequency::Frequent => MusicFrequency::Constant,
            MusicFrequency::Constant => MusicFrequency::Default,
        }
    }
}

/// Music toast display state (MC's `MusicToastDisplayState`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum MusicToast {
    #[default]
    Never,
    Pause,
    PauseAndToast,
}

impl MusicToast {
    pub fn name(self) -> &'static str {
        match self {
            MusicToast::Never => "Never",
            MusicToast::Pause => "Pause Menu",
            MusicToast::PauseAndToast => "Pause Menu and Toast",
        }
    }

    pub fn next(self) -> Self {
        match self {
            MusicToast::Never => MusicToast::Pause,
            MusicToast::Pause => MusicToast::PauseAndToast,
            MusicToast::PauseAndToast => MusicToast::Never,
        }
    }
}

/// All game options, persisted to `options.txt`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Options {
    // ── Video: Display ─────────────────────────────────────────────
    pub fov: f32,
    pub framerate_limit: u32,
    pub vsync: bool,
    pub inactivity_fps_limit: InactivityFpsLimit,
    pub gui_scale: u32,
    pub fullscreen: bool,
    pub gamma: f32,

    // ── Video: Quality ─────────────────────────────────────────────
    pub graphics: GraphicsQuality,
    pub render_distance: u32,
    pub simulation_distance: u32,
    pub prioritize_chunk_updates: ChunkBuilder,
    pub biome_blend: u32,
    pub ambient_occlusion: bool,
    pub clouds: CloudStatus,
    pub particles: ParticleStatus,
    pub mipmap_levels: u32,
    pub entity_shadows: bool,
    pub entity_distance: f32,
    pub menu_background_blurriness: u32,
    pub cloud_range: u32,
    pub cutout_leaves: bool,
    pub improved_transparency: bool,
    pub texture_filtering: TextureFiltering,
    pub max_anisotropy: u32,
    pub weather_radius: u32,

    // ── Video: Preferences ─────────────────────────────────────────
    pub show_autosave_indicator: bool,
    pub vignette: bool,
    pub attack_indicator: AttackIndicator,
    pub chunk_fade_time: f32,

    // ── Controls ────────────────────────────────────────────────────
    pub toggle_crouch: bool,
    pub toggle_sprint: bool,
    pub toggle_attack: bool,
    pub toggle_use: bool,
    pub auto_jump: bool,
    pub sprint_window: u32,
    pub operator_items_tab: bool,

    // ── Key Bindings ────────────────────────────────────────────────
    // Persisted via the manual MC-format parser (key_<name>:<input> lines),
    // not serde, since winit's KeyCode/MouseButton aren't serde-friendly.
    #[serde(skip)]
    pub key_bindings: KeyBindings,

    // ── Mouse Settings ─────────────────────────────────────────────
    pub sensitivity: f32,
    pub touchscreen: bool,
    pub mouse_wheel_sensitivity: f32,
    pub discrete_mouse_scroll: bool,
    pub invert_x: bool,
    pub invert_y: bool,
    pub allow_cursor_changes: bool,
    pub raw_mouse_input: bool,

    // ── Audio ───────────────────────────────────────────────────────
    pub volume_master: f32,
    pub volume_music: f32,
    pub volume_records: f32,
    pub volume_weather: f32,
    pub volume_blocks: f32,
    pub volume_hostile: f32,
    pub volume_neutral: f32,
    pub volume_players: f32,
    pub volume_ambient: f32,
    pub volume_voice: f32,
    pub sound_device: String,
    pub show_subtitles: bool,
    pub directional_audio: bool,
    pub music_frequency: MusicFrequency,
    pub music_toast: MusicToast,

    // ── Chat ────────────────────────────────────────────────────────
    pub chat_visibility: ChatVisibility,
    pub chat_colors: bool,
    pub chat_links: bool,
    pub chat_links_prompt: bool,
    pub chat_opacity: f32,
    pub text_background_opacity: f32,
    pub chat_scale: f32,
    pub chat_line_spacing: f32,
    pub chat_delay: f32,
    pub chat_width: f32,
    pub chat_height_focused: f32,
    pub chat_height_unfocused: f32,
    pub auto_suggestions: bool,
    pub hide_matched_names: bool,
    pub reduced_debug_info: bool,
    pub only_show_secure_chat: bool,
    pub save_chat_drafts: bool,

    // ── Accessibility ───────────────────────────────────────────────
    pub narrator: NarratorStatus,
    pub high_contrast: bool,
    pub background_for_chat_only: bool,
    pub notification_display_time: f32,
    pub bob_view: bool,
    pub screen_effect_scale: f32,
    pub fov_effect_scale: f32,
    pub darkness_effect_scale: f32,
    pub damage_tilt_strength: f32,
    pub glint_speed: f32,
    pub glint_strength: f32,
    pub hide_lightning_flashes: bool,
    pub dark_mojang_background: bool,
    pub panorama_speed: f32,
    pub hide_splash_texts: bool,
    pub narrator_hotkey: bool,
    pub rotate_with_minecart: bool,
    pub high_contrast_block_outline: bool,

    // ── Skin Customization ──────────────────────────────────────────
    pub skin_cape: bool,
    pub skin_jacket: bool,
    pub skin_left_sleeve: bool,
    pub skin_right_sleeve: bool,
    pub skin_left_pants: bool,
    pub skin_right_pants: bool,
    pub skin_hat: bool,
    pub main_hand: MainHand,

    // ── Misc ────────────────────────────────────────────────────────
    pub language: String,
    pub pause_on_lost_focus: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            // Video: Display
            fov: 70.0,
            framerate_limit: 120,
            vsync: true,
            inactivity_fps_limit: InactivityFpsLimit::Afk,
            gui_scale: 0,
            fullscreen: false,
            gamma: 0.5,
            // Video: Quality
            graphics: GraphicsQuality::Fancy,
            render_distance: 12,
            simulation_distance: 12,
            prioritize_chunk_updates: ChunkBuilder::None,
            biome_blend: 2,
            ambient_occlusion: true,
            clouds: CloudStatus::Fancy,
            particles: ParticleStatus::Decreased,
            mipmap_levels: 4,
            entity_shadows: true,
            entity_distance: 1.0,
            menu_background_blurriness: 5,
            cloud_range: 128,
            cutout_leaves: true,
            improved_transparency: false,
            texture_filtering: TextureFiltering::None,
            max_anisotropy: 2,
            weather_radius: 10,
            // Video: Preferences
            show_autosave_indicator: true,
            vignette: true,
            attack_indicator: AttackIndicator::Crosshair,
            chunk_fade_time: 0.75,
            // Controls
            toggle_crouch: false,
            toggle_sprint: false,
            toggle_attack: false,
            toggle_use: false,
            auto_jump: false,
            sprint_window: 7,
            operator_items_tab: false,
            // Key Bindings
            key_bindings: KeyBindings::new(),
            // Mouse
            sensitivity: 0.5,
            touchscreen: false,
            mouse_wheel_sensitivity: 1.0,
            discrete_mouse_scroll: false,
            invert_x: false,
            invert_y: false,
            allow_cursor_changes: true,
            raw_mouse_input: true,
            // Audio
            volume_master: 1.0,
            volume_music: 1.0,
            volume_records: 1.0,
            volume_weather: 1.0,
            volume_blocks: 1.0,
            volume_hostile: 1.0,
            volume_neutral: 1.0,
            volume_players: 1.0,
            volume_ambient: 1.0,
            volume_voice: 1.0,
            sound_device: String::new(),
            show_subtitles: true,
            directional_audio: false,
            music_frequency: MusicFrequency::Default,
            music_toast: MusicToast::Never,
            // Chat
            chat_visibility: ChatVisibility::Full,
            chat_colors: true,
            chat_links: true,
            chat_links_prompt: true,
            chat_opacity: 1.0,
            text_background_opacity: 0.5,
            chat_scale: 1.0,
            chat_line_spacing: 0.0,
            chat_delay: 0.0,
            chat_width: 1.0,
            chat_height_focused: 1.0,
            chat_height_unfocused: 0.5,
            auto_suggestions: true,
            hide_matched_names: true,
            reduced_debug_info: false,
            only_show_secure_chat: false,
            save_chat_drafts: false,
            // Accessibility
            narrator: NarratorStatus::Off,
            high_contrast: false,
            background_for_chat_only: true,
            notification_display_time: 1.0,
            bob_view: true,
            screen_effect_scale: 1.0,
            fov_effect_scale: 1.0,
            darkness_effect_scale: 1.0,
            damage_tilt_strength: 1.0,
            glint_speed: 0.5,
            glint_strength: 0.75,
            hide_lightning_flashes: false,
            dark_mojang_background: false,
            panorama_speed: 1.0,
            hide_splash_texts: false,
            narrator_hotkey: true,
            rotate_with_minecart: false,
            high_contrast_block_outline: false,
            // Skin
            skin_cape: true,
            skin_jacket: true,
            skin_left_sleeve: true,
            skin_right_sleeve: true,
            skin_left_pants: true,
            skin_right_pants: true,
            skin_hat: true,
            main_hand: MainHand::Right,
            // Misc
            language: "en_us".to_string(),
            pause_on_lost_focus: true,
        }
    }
}

impl Options {
    /// Load options from the given directory (options.txt).
    pub fn load(dir: &PathBuf) -> Self {
        let path = dir.join("options.txt");
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(opts) = Self::parse(&content) {
                return opts;
            }
        }
        Self::default()
    }

    /// Save options to the given directory (options.txt).
    pub fn save(&self, dir: &PathBuf) {
        let path = dir.join("options.txt");
        if let Ok(content) = self.serialize() {
            let _ = fs::write(&path, content);
        }
    }

    /// Parse options from MC-style key:value format.
    fn parse(content: &str) -> Result<Self, ()> {
        let mut opts = Self::default();

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let Some((key, value)) = line.split_once(':') else {
                continue;
            };

            // Key binding lines: `key_key.forward:key.keyboard.w`
            if let Some(mc_name) = key.strip_prefix("key_") {
                if let Some(game_key) = crate::keybinds::GameKey::by_name(mc_name) {
                    opts.key_bindings
                        .set(game_key, crate::keybinds::BoundKey::from_mc_name(value));
                }
                continue;
            }

            match key {
                "fov" => opts.fov = value.parse().unwrap_or(opts.fov),
                "framerateLimit" => opts.framerate_limit = value.parse().unwrap_or(opts.framerate_limit),
                "enableVsync" => opts.vsync = value == "true",
                "inactivityFpsLimit" => {
                    opts.inactivity_fps_limit = match value {
                        "minimized" => InactivityFpsLimit::Minimized,
                        _ => InactivityFpsLimit::Afk,
                    }
                }
                "guiScale" => opts.gui_scale = value.parse().unwrap_or(opts.gui_scale),
                "fullscreen" => opts.fullscreen = value == "true",
                "gamma" => opts.gamma = value.parse().unwrap_or(opts.gamma),
                "graphicsMode" => {
                    opts.graphics = match value {
                        "fast" => GraphicsQuality::Fast,
                        "fancy" => GraphicsQuality::Fancy,
                        "fabulous" => GraphicsQuality::Fabulous,
                        _ => GraphicsQuality::Fancy,
                    }
                }
                "renderDistance" => opts.render_distance = value.parse().unwrap_or(opts.render_distance),
                "simulationDistance" => opts.simulation_distance = value.parse().unwrap_or(opts.simulation_distance),
                "prioritizeChunkUpdates" => {
                    opts.prioritize_chunk_updates = match value {
                        "0" | "none" => ChunkBuilder::None,
                        "1" | "player_affected" => ChunkBuilder::PlayerAffected,
                        "2" | "nearby" => ChunkBuilder::Nearby,
                        _ => ChunkBuilder::None,
                    }
                }
                "biomeBlendRadius" => opts.biome_blend = value.parse().unwrap_or(opts.biome_blend),
                "ao" => opts.ambient_occlusion = value == "true",
                "renderClouds" => {
                    opts.clouds = match value {
                        "off" => CloudStatus::Off,
                        "fast" => CloudStatus::Fast,
                        "fancy" => CloudStatus::Fancy,
                        _ => CloudStatus::Fancy,
                    }
                }
                "particles" => {
                    opts.particles = match value {
                        "all" => ParticleStatus::All,
                        "decreased" => ParticleStatus::Decreased,
                        "minimal" => ParticleStatus::Minimal,
                        _ => ParticleStatus::Decreased,
                    }
                }
                "mipmapLevels" => opts.mipmap_levels = value.parse().unwrap_or(opts.mipmap_levels),
                "entityShadows" => opts.entity_shadows = value == "true",
                "entityDistanceScaling" => opts.entity_distance = value.parse().unwrap_or(opts.entity_distance),
                "menuBackgroundBlurriness" => opts.menu_background_blurriness = value.parse().unwrap_or(opts.menu_background_blurriness),
                "cloudRange" => opts.cloud_range = value.parse().unwrap_or(opts.cloud_range),
                "cutoutLeaves" => opts.cutout_leaves = value == "true",
                "improvedTransparency" => opts.improved_transparency = value == "true",
                "textureFiltering" => {
                    opts.texture_filtering = match value {
                        "0" | "none" => TextureFiltering::None,
                        "1" | "rgss" => TextureFiltering::Rgss,
                        "2" | "anisotropic" => TextureFiltering::Anisotropic,
                        _ => TextureFiltering::None,
                    }
                }
                "maxAnisotropyBit" => opts.max_anisotropy = value.parse().unwrap_or(opts.max_anisotropy),
                "weatherRadius" => opts.weather_radius = value.parse().unwrap_or(opts.weather_radius),
                "vignette" => opts.vignette = value == "true",
                "showAutosaveIndicator" => opts.show_autosave_indicator = value == "true",
                "attackIndicator" => {
                    opts.attack_indicator = match value {
                        "0" => AttackIndicator::Off,
                        "1" => AttackIndicator::Crosshair,
                        "2" => AttackIndicator::Hotbar,
                        _ => AttackIndicator::Crosshair,
                    }
                }
                "chunkSectionFadeInTime" => opts.chunk_fade_time = value.parse().unwrap_or(opts.chunk_fade_time),
                "toggleCrouch" => opts.toggle_crouch = value == "true",
                "toggleSprint" => opts.toggle_sprint = value == "true",
                "toggleAttack" => opts.toggle_attack = value == "true",
                "toggleUse" => opts.toggle_use = value == "true",
                "autoJump" => opts.auto_jump = value == "true",
                "sprintWindow" => opts.sprint_window = value.parse().unwrap_or(opts.sprint_window),
                "operatorItemsTab" => opts.operator_items_tab = value == "true",
                "mouseSensitivity" => opts.sensitivity = value.parse().unwrap_or(opts.sensitivity),
                "touchscreen" => opts.touchscreen = value == "true",
                "mouseWheelSensitivity" => opts.mouse_wheel_sensitivity = value.parse().unwrap_or(opts.mouse_wheel_sensitivity),
                "discreteMouseScroll" => opts.discrete_mouse_scroll = value == "true",
                "invertXMouse" => opts.invert_x = value == "true",
                "invertYMouse" => opts.invert_y = value == "true",
                "allowCursorChanges" => opts.allow_cursor_changes = value == "true",
                "rawMouseInput" => opts.raw_mouse_input = value == "true",
                "soundCategory_master" => opts.volume_master = value.parse().unwrap_or(opts.volume_master),
                "soundCategory_music" => opts.volume_music = value.parse().unwrap_or(opts.volume_music),
                "soundCategory_record" => opts.volume_records = value.parse().unwrap_or(opts.volume_records),
                "soundCategory_weather" => opts.volume_weather = value.parse().unwrap_or(opts.volume_weather),
                "soundCategory_block" => opts.volume_blocks = value.parse().unwrap_or(opts.volume_blocks),
                "soundCategory_hostile" => opts.volume_hostile = value.parse().unwrap_or(opts.volume_hostile),
                "soundCategory_neutral" => opts.volume_neutral = value.parse().unwrap_or(opts.volume_neutral),
                "soundCategory_player" => opts.volume_players = value.parse().unwrap_or(opts.volume_players),
                "soundCategory_ambient" => opts.volume_ambient = value.parse().unwrap_or(opts.volume_ambient),
                "soundCategory_voice" => opts.volume_voice = value.parse().unwrap_or(opts.volume_voice),
                "soundDevice" => opts.sound_device = value.to_string(),
                "showSubtitles" => opts.show_subtitles = value == "true",
                "directionalAudio" => opts.directional_audio = value == "true",
                "musicFrequency" => {
                    opts.music_frequency = match value {
                        "frequent" => MusicFrequency::Frequent,
                        "constant" => MusicFrequency::Constant,
                        _ => MusicFrequency::Default,
                    }
                }
                "musicToast" => {
                    opts.music_toast = match value {
                        "pause" => MusicToast::Pause,
                        "pause_and_toast" => MusicToast::PauseAndToast,
                        _ => MusicToast::Never,
                    }
                }
                "chatVisibility" => {
                    opts.chat_visibility = match value {
                        "full" => ChatVisibility::Full,
                        "system" => ChatVisibility::Commands,
                        "hidden" => ChatVisibility::Hidden,
                        _ => ChatVisibility::Full,
                    }
                }
                "chatColours" => opts.chat_colors = value == "true",
                "chatLinks" => opts.chat_links = value == "true",
                "chatLinksPrompt" => opts.chat_links_prompt = value == "true",
                "chatOpacity" => opts.chat_opacity = value.parse().unwrap_or(opts.chat_opacity),
                "textBackgroundOpacity" => opts.text_background_opacity = value.parse().unwrap_or(opts.text_background_opacity),
                "chatScale" => opts.chat_scale = value.parse().unwrap_or(opts.chat_scale),
                "chatLineSpacing" => opts.chat_line_spacing = value.parse().unwrap_or(opts.chat_line_spacing),
                "chatDelay" => opts.chat_delay = value.parse().unwrap_or(opts.chat_delay),
                "chatWidth" => opts.chat_width = value.parse().unwrap_or(opts.chat_width),
                "chatHeightFocused" => opts.chat_height_focused = value.parse().unwrap_or(opts.chat_height_focused),
                "chatHeightUnfocused" => opts.chat_height_unfocused = value.parse().unwrap_or(opts.chat_height_unfocused),
                "autoSuggestions" => opts.auto_suggestions = value == "true",
                "hideMatchedNames" => opts.hide_matched_names = value == "true",
                "reducedDebugInfo" => opts.reduced_debug_info = value == "true",
                "onlyShowSecureChat" => opts.only_show_secure_chat = value == "true",
                "saveChatDrafts" => opts.save_chat_drafts = value == "true",
                "narrator" => {
                    opts.narrator = match value {
                        "0" => NarratorStatus::Off,
                        "1" => NarratorStatus::All,
                        "2" => NarratorStatus::Chat,
                        "3" => NarratorStatus::System,
                        _ => NarratorStatus::Off,
                    }
                }
                "highContrast" => opts.high_contrast = value == "true",
                "backgroundForChatOnly" => opts.background_for_chat_only = value == "true",
                "notificationDisplayTime" => opts.notification_display_time = value.parse().unwrap_or(opts.notification_display_time),
                "bobView" => opts.bob_view = value == "true",
                "screenEffectScale" => opts.screen_effect_scale = value.parse().unwrap_or(opts.screen_effect_scale),
                "fovEffectScale" => opts.fov_effect_scale = value.parse().unwrap_or(opts.fov_effect_scale),
                "darknessEffectScale" => opts.darkness_effect_scale = value.parse().unwrap_or(opts.darkness_effect_scale),
                "damageTiltStrength" => opts.damage_tilt_strength = value.parse().unwrap_or(opts.damage_tilt_strength),
                "glintSpeed" => opts.glint_speed = value.parse().unwrap_or(opts.glint_speed),
                "glintStrength" => opts.glint_strength = value.parse().unwrap_or(opts.glint_strength),
                "hideLightningFlashes" => opts.hide_lightning_flashes = value == "true",
                "darkMojangStudiosBackground" => opts.dark_mojang_background = value == "true",
                "panoramaSpeed" => opts.panorama_speed = value.parse().unwrap_or(opts.panorama_speed),
                "hideSplashTexts" => opts.hide_splash_texts = value == "true",
                "narratorHotkey" => opts.narrator_hotkey = value == "true",
                "rotateWithMinecart" => opts.rotate_with_minecart = value == "true",
                "highContrastBlockOutline" => opts.high_contrast_block_outline = value == "true",
                "modelParts_cape" => opts.skin_cape = value == "true",
                "modelParts_jacket" => opts.skin_jacket = value == "true",
                "modelParts_left_sleeve" => opts.skin_left_sleeve = value == "true",
                "modelParts_right_sleeve" => opts.skin_right_sleeve = value == "true",
                "modelParts_left_pants" => opts.skin_left_pants = value == "true",
                "modelParts_right_pants" => opts.skin_right_pants = value == "true",
                "modelParts_hat" => opts.skin_hat = value == "true",
                "mainHand" => {
                    opts.main_hand = match value {
                        "left" => MainHand::Left,
                        _ => MainHand::Right,
                    }
                }
                "language" => opts.language = value.to_string(),
                "pauseOnLostFocus" => opts.pause_on_lost_focus = value == "true",
                _ => {}
            }
        }

        Ok(opts)
    }

    /// Serialize options to MC-style key:value format.
    fn serialize(&self) -> Result<String, ()> {
        let mut lines = Vec::new();

        // Video: Display
        lines.push(format!("fov:{}", self.fov));
        lines.push(format!("framerateLimit:{}", self.framerate_limit));
        lines.push(format!("enableVsync:{}", self.vsync));
        lines.push(format!("inactivityFpsLimit:{}", match self.inactivity_fps_limit {
            InactivityFpsLimit::Minimized => "minimized",
            InactivityFpsLimit::Afk => "afk",
        }));
        lines.push(format!("guiScale:{}", self.gui_scale));
        lines.push(format!("fullscreen:{}", self.fullscreen));
        lines.push(format!("gamma:{}", self.gamma));
        // Video: Quality
        lines.push(format!("graphicsMode:{}", match self.graphics {
            GraphicsQuality::Fast => "fast",
            GraphicsQuality::Fancy => "fancy",
            GraphicsQuality::Fabulous => "fabulous",
        }));
        lines.push(format!("renderDistance:{}", self.render_distance));
        lines.push(format!("simulationDistance:{}", self.simulation_distance));
        lines.push(format!("prioritizeChunkUpdates:{}", match self.prioritize_chunk_updates {
            ChunkBuilder::None => "0",
            ChunkBuilder::PlayerAffected => "1",
            ChunkBuilder::Nearby => "2",
        }));
        lines.push(format!("biomeBlendRadius:{}", self.biome_blend));
        lines.push(format!("ao:{}", self.ambient_occlusion));
        lines.push(format!("renderClouds:{}", match self.clouds {
            CloudStatus::Off => "off",
            CloudStatus::Fast => "fast",
            CloudStatus::Fancy => "fancy",
        }));
        lines.push(format!("particles:{}", match self.particles {
            ParticleStatus::All => "all",
            ParticleStatus::Decreased => "decreased",
            ParticleStatus::Minimal => "minimal",
        }));
        lines.push(format!("mipmapLevels:{}", self.mipmap_levels));
        lines.push(format!("entityShadows:{}", self.entity_shadows));
        lines.push(format!("entityDistanceScaling:{}", self.entity_distance));
        lines.push(format!("menuBackgroundBlurriness:{}", self.menu_background_blurriness));
        lines.push(format!("cloudRange:{}", self.cloud_range));
        lines.push(format!("cutoutLeaves:{}", self.cutout_leaves));
        lines.push(format!("improvedTransparency:{}", self.improved_transparency));
        lines.push(format!("textureFiltering:{}", match self.texture_filtering {
            TextureFiltering::None => "0",
            TextureFiltering::Rgss => "1",
            TextureFiltering::Anisotropic => "2",
        }));
        lines.push(format!("maxAnisotropyBit:{}", self.max_anisotropy));
        lines.push(format!("weatherRadius:{}", self.weather_radius));
        // Video: Preferences
        lines.push(format!("showAutosaveIndicator:{}", self.show_autosave_indicator));
        lines.push(format!("vignette:{}", self.vignette));
        lines.push(format!("attackIndicator:{}", match self.attack_indicator {
            AttackIndicator::Off => "0",
            AttackIndicator::Crosshair => "1",
            AttackIndicator::Hotbar => "2",
        }));
        lines.push(format!("chunkSectionFadeInTime:{}", self.chunk_fade_time));
        // Controls
        lines.push(format!("toggleCrouch:{}", self.toggle_crouch));
        lines.push(format!("toggleSprint:{}", self.toggle_sprint));
        lines.push(format!("toggleAttack:{}", self.toggle_attack));
        lines.push(format!("toggleUse:{}", self.toggle_use));
        lines.push(format!("autoJump:{}", self.auto_jump));
        lines.push(format!("sprintWindow:{}", self.sprint_window));
        lines.push(format!("operatorItemsTab:{}", self.operator_items_tab));
        // Key Bindings
        for i in 0..crate::keybinds::KEY_MAPPINGS.len() {
            let game_key = crate::keybinds::GameKey(i);
            lines.push(format!(
                "{}:{}",
                game_key.options_key(),
                self.key_bindings.get(game_key).to_mc_name()
            ));
        }
        // Mouse
        lines.push(format!("mouseSensitivity:{}", self.sensitivity));
        lines.push(format!("touchscreen:{}", self.touchscreen));
        lines.push(format!("mouseWheelSensitivity:{}", self.mouse_wheel_sensitivity));
        lines.push(format!("discreteMouseScroll:{}", self.discrete_mouse_scroll));
        lines.push(format!("invertXMouse:{}", self.invert_x));
        lines.push(format!("invertYMouse:{}", self.invert_y));
        lines.push(format!("allowCursorChanges:{}", self.allow_cursor_changes));
        lines.push(format!("rawMouseInput:{}", self.raw_mouse_input));
        // Audio
        lines.push(format!("soundCategory_master:{}", self.volume_master));
        lines.push(format!("soundCategory_music:{}", self.volume_music));
        lines.push(format!("soundCategory_record:{}", self.volume_records));
        lines.push(format!("soundCategory_weather:{}", self.volume_weather));
        lines.push(format!("soundCategory_block:{}", self.volume_blocks));
        lines.push(format!("soundCategory_hostile:{}", self.volume_hostile));
        lines.push(format!("soundCategory_neutral:{}", self.volume_neutral));
        lines.push(format!("soundCategory_player:{}", self.volume_players));
        lines.push(format!("soundCategory_ambient:{}", self.volume_ambient));
        lines.push(format!("soundCategory_voice:{}", self.volume_voice));
        lines.push(format!("soundDevice:{}", self.sound_device));
        lines.push(format!("showSubtitles:{}", self.show_subtitles));
        lines.push(format!("directionalAudio:{}", self.directional_audio));
        lines.push(format!("musicFrequency:{}", match self.music_frequency {
            MusicFrequency::Default => "default",
            MusicFrequency::Frequent => "frequent",
            MusicFrequency::Constant => "constant",
        }));
        lines.push(format!("musicToast:{}", match self.music_toast {
            MusicToast::Never => "never",
            MusicToast::Pause => "pause",
            MusicToast::PauseAndToast => "pause_and_toast",
        }));
        // Chat
        lines.push(format!("chatVisibility:{}", match self.chat_visibility {
            ChatVisibility::Full => "full",
            ChatVisibility::Commands => "system",
            ChatVisibility::Hidden => "hidden",
        }));
        lines.push(format!("chatColours:{}", self.chat_colors));
        lines.push(format!("chatLinks:{}", self.chat_links));
        lines.push(format!("chatLinksPrompt:{}", self.chat_links_prompt));
        lines.push(format!("chatOpacity:{}", self.chat_opacity));
        lines.push(format!("textBackgroundOpacity:{}", self.text_background_opacity));
        lines.push(format!("chatScale:{}", self.chat_scale));
        lines.push(format!("chatLineSpacing:{}", self.chat_line_spacing));
        lines.push(format!("chatDelay:{}", self.chat_delay));
        lines.push(format!("chatWidth:{}", self.chat_width));
        lines.push(format!("chatHeightFocused:{}", self.chat_height_focused));
        lines.push(format!("chatHeightUnfocused:{}", self.chat_height_unfocused));
        lines.push(format!("autoSuggestions:{}", self.auto_suggestions));
        lines.push(format!("hideMatchedNames:{}", self.hide_matched_names));
        lines.push(format!("reducedDebugInfo:{}", self.reduced_debug_info));
        lines.push(format!("onlyShowSecureChat:{}", self.only_show_secure_chat));
        lines.push(format!("saveChatDrafts:{}", self.save_chat_drafts));
        // Accessibility
        lines.push(format!("narrator:{}", match self.narrator {
            NarratorStatus::Off => "0",
            NarratorStatus::All => "1",
            NarratorStatus::Chat => "2",
            NarratorStatus::System => "3",
        }));
        lines.push(format!("highContrast:{}", self.high_contrast));
        lines.push(format!("backgroundForChatOnly:{}", self.background_for_chat_only));
        lines.push(format!("notificationDisplayTime:{}", self.notification_display_time));
        lines.push(format!("bobView:{}", self.bob_view));
        lines.push(format!("screenEffectScale:{}", self.screen_effect_scale));
        lines.push(format!("fovEffectScale:{}", self.fov_effect_scale));
        lines.push(format!("darknessEffectScale:{}", self.darkness_effect_scale));
        lines.push(format!("damageTiltStrength:{}", self.damage_tilt_strength));
        lines.push(format!("glintSpeed:{}", self.glint_speed));
        lines.push(format!("glintStrength:{}", self.glint_strength));
        lines.push(format!("hideLightningFlashes:{}", self.hide_lightning_flashes));
        lines.push(format!("darkMojangStudiosBackground:{}", self.dark_mojang_background));
        lines.push(format!("panoramaSpeed:{}", self.panorama_speed));
        lines.push(format!("hideSplashTexts:{}", self.hide_splash_texts));
        lines.push(format!("narratorHotkey:{}", self.narrator_hotkey));
        lines.push(format!("rotateWithMinecart:{}", self.rotate_with_minecart));
        lines.push(format!("highContrastBlockOutline:{}", self.high_contrast_block_outline));
        // Skin
        lines.push(format!("modelParts_cape:{}", self.skin_cape));
        lines.push(format!("modelParts_jacket:{}", self.skin_jacket));
        lines.push(format!("modelParts_left_sleeve:{}", self.skin_left_sleeve));
        lines.push(format!("modelParts_right_sleeve:{}", self.skin_right_sleeve));
        lines.push(format!("modelParts_left_pants:{}", self.skin_left_pants));
        lines.push(format!("modelParts_right_pants:{}", self.skin_right_pants));
        lines.push(format!("modelParts_hat:{}", self.skin_hat));
        lines.push(format!("mainHand:{}", match self.main_hand {
            MainHand::Right => "right",
            MainHand::Left => "left",
        }));
        // Misc
        lines.push(format!("language:{}", self.language));
        lines.push(format!("pauseOnLostFocus:{}", self.pause_on_lost_focus));

        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_options() {
        let opts = Options::default();
        assert_eq!(opts.fov, 70.0);
        assert_eq!(opts.render_distance, 12);
        assert!(opts.vsync);
        assert_eq!(opts.graphics, GraphicsQuality::Fancy);
    }

    #[test]
    fn test_serialize_parse_roundtrip() {
        let opts = Options::default();
        let serialized = opts.serialize().unwrap();
        let parsed = Options::parse(&serialized).unwrap();

        assert_eq!(opts.fov, parsed.fov);
        assert_eq!(opts.render_distance, parsed.render_distance);
        assert_eq!(opts.vsync, parsed.vsync);
        assert_eq!(opts.graphics, parsed.graphics);
        assert_eq!(opts.volume_master, parsed.volume_master);
        assert_eq!(opts.skin_cape, parsed.skin_cape);
        assert_eq!(opts.prioritize_chunk_updates, parsed.prioritize_chunk_updates);
        assert_eq!(opts.texture_filtering, parsed.texture_filtering);
        assert_eq!(opts.inactivity_fps_limit, parsed.inactivity_fps_limit);
        assert_eq!(opts.music_frequency, parsed.music_frequency);
        assert_eq!(opts.music_toast, parsed.music_toast);
        assert_eq!(opts.chunk_fade_time, parsed.chunk_fade_time);
    }

    #[test]
    fn test_graphics_cycle() {
        assert_eq!(GraphicsQuality::Fast.next(), GraphicsQuality::Fancy);
        assert_eq!(GraphicsQuality::Fancy.next(), GraphicsQuality::Fabulous);
        assert_eq!(GraphicsQuality::Fabulous.next(), GraphicsQuality::Fast);
    }
}

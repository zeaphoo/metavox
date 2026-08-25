//! Key bindings — mirrors MC's `KeyMapping` / `KeyBindsScreen` / `KeyBindsList`.
//!
//! The full set of key mappings is defined data-driven (like MC's `KeyMapping`
//! registration in `Options.java`), with names, defaults, categories and ordering
//! taken 1:1 from `net/minecraft/client/Options.java` and labels from
//! `assets/minecraft/lang/en_us.json`. Persistence uses MC's `key_<name>:<input>`
//! format (`Options.java` fieldaccess `"key_" + name`).

use std::cmp::Ordering;
use std::collections::HashMap;

use winit::event::MouseButton;
use winit::keyboard::KeyCode;

/// A bindable input: a physical keyboard key, a mouse button, or unbound.
/// Mirrors MC's `InputConstants.Key` (KEYSYM / MOUSE / UNKNOWN).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoundKey {
    Key(KeyCode),
    Mouse(MouseButton),
    None,
}

/// Key binding category. Declaration order mirrors MC's
/// `KeyMapping.Category.SORT_ORDER` (movement, misc, multiplayer, gameplay,
/// inventory, creative, spectator, debug).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Movement,
    Misc,
    Multiplayer,
    Gameplay,
    Inventory,
    Creative,
    Spectator,
    Debug,
}

impl Category {
    /// Translated category label (en_us `key.category.minecraft.<id>`).
    pub fn label(self) -> &'static str {
        match self {
            Category::Movement => "Movement",
            Category::Misc => "Miscellaneous",
            Category::Multiplayer => "Multiplayer",
            Category::Gameplay => "Gameplay",
            Category::Inventory => "Inventory",
            Category::Creative => "Creative Mode",
            Category::Spectator => "Spectator",
            Category::Debug => "Debug",
        }
    }
}

/// A key mapping definition — mirrors MC's `KeyMapping` (name, defaultKey,
/// category, order). `label` is the en_us translation of `name`.
pub struct KeyMappingDef {
    /// MC's mapping name, e.g. `key.forward`.
    pub name: &'static str,
    /// en_us translation of `name`.
    pub label: &'static str,
    /// Default binding (MC's `defaultKey`).
    pub default: BoundKey,
    pub category: Category,
    /// MC's `order` (used for sorting within a category; negative = first).
    pub order: i32,
}

macro_rules! km {
    ($name:expr, $label:expr, $default:expr, $cat:ident, $order:expr) => {
        KeyMappingDef {
            name: $name,
            label: $label,
            default: $default,
            category: Category::$cat,
            order: $order,
        }
    };
}

/// The full key mapping table, 1:1 with `Options.java` (GLFW keycodes decoded)
/// and `en_us.json` (labels). Grouped by category.
pub static KEY_MAPPINGS: &[KeyMappingDef] = &[
    // ── Movement ────────────────────────────────────────────────────
    km!("key.forward", "Walk Forward", BoundKey::Key(KeyCode::KeyW), Movement, 0),
    km!("key.left", "Strafe Left", BoundKey::Key(KeyCode::KeyA), Movement, 0),
    km!("key.back", "Walk Backward", BoundKey::Key(KeyCode::KeyS), Movement, 0),
    km!("key.right", "Strafe Right", BoundKey::Key(KeyCode::KeyD), Movement, 0),
    km!("key.jump", "Jump", BoundKey::Key(KeyCode::Space), Movement, 0),
    km!("key.sneak", "Sneak", BoundKey::Key(KeyCode::ShiftLeft), Movement, 0),
    km!("key.sprint", "Sprint", BoundKey::Key(KeyCode::ControlLeft), Movement, 0),
    // ── Misc ────────────────────────────────────────────────────────
    km!("key.screenshot", "Take Screenshot", BoundKey::Key(KeyCode::F2), Misc, 0),
    km!("key.togglePerspective", "Toggle Perspective", BoundKey::Key(KeyCode::F5), Misc, 0),
    km!("key.smoothCamera", "Toggle Cinematic Camera", BoundKey::None, Misc, 0),
    km!("key.fullscreen", "Toggle Fullscreen", BoundKey::Key(KeyCode::F11), Misc, 0),
    km!("key.advancements", "Advancements", BoundKey::Key(KeyCode::KeyL), Misc, 0),
    km!("key.quickActions", "Quick Actions", BoundKey::Key(KeyCode::KeyG), Misc, 0),
    km!("key.toggleGui", "Toggle GUI", BoundKey::Key(KeyCode::F1), Misc, 0),
    km!("key.toggleSpectatorShaderEffects", "Toggle Spectator Shader Effects", BoundKey::Key(KeyCode::F4), Misc, 0),
    // ── Multiplayer ─────────────────────────────────────────────────
    km!("key.chat", "Open Chat", BoundKey::Key(KeyCode::KeyT), Multiplayer, 0),
    km!("key.playerlist", "List Players", BoundKey::Key(KeyCode::Tab), Multiplayer, 0),
    km!("key.command", "Open Command", BoundKey::Key(KeyCode::Slash), Multiplayer, 0),
    km!("key.socialInteractions", "Social Interactions Screen", BoundKey::Key(KeyCode::KeyP), Multiplayer, 0),
    // ── Gameplay ────────────────────────────────────────────────────
    km!("key.attack", "Attack/Destroy", BoundKey::Mouse(MouseButton::Left), Gameplay, 0),
    km!("key.use", "Use Item/Place Block", BoundKey::Mouse(MouseButton::Right), Gameplay, 0),
    km!("key.pickItem", "Pick Block", BoundKey::Mouse(MouseButton::Middle), Gameplay, 0),
    // ── Inventory ───────────────────────────────────────────────────
    km!("key.inventory", "Open/Close Inventory", BoundKey::Key(KeyCode::KeyE), Inventory, 0),
    km!("key.swapOffhand", "Swap Item With Off Hand", BoundKey::Key(KeyCode::KeyF), Inventory, 0),
    km!("key.drop", "Drop Selected Item", BoundKey::Key(KeyCode::KeyQ), Inventory, 0),
    km!("key.hotbar.1", "Hotbar Slot 1", BoundKey::Key(KeyCode::Digit1), Inventory, 0),
    km!("key.hotbar.2", "Hotbar Slot 2", BoundKey::Key(KeyCode::Digit2), Inventory, 0),
    km!("key.hotbar.3", "Hotbar Slot 3", BoundKey::Key(KeyCode::Digit3), Inventory, 0),
    km!("key.hotbar.4", "Hotbar Slot 4", BoundKey::Key(KeyCode::Digit4), Inventory, 0),
    km!("key.hotbar.5", "Hotbar Slot 5", BoundKey::Key(KeyCode::Digit5), Inventory, 0),
    km!("key.hotbar.6", "Hotbar Slot 6", BoundKey::Key(KeyCode::Digit6), Inventory, 0),
    km!("key.hotbar.7", "Hotbar Slot 7", BoundKey::Key(KeyCode::Digit7), Inventory, 0),
    km!("key.hotbar.8", "Hotbar Slot 8", BoundKey::Key(KeyCode::Digit8), Inventory, 0),
    km!("key.hotbar.9", "Hotbar Slot 9", BoundKey::Key(KeyCode::Digit9), Inventory, 0),
    // ── Creative ────────────────────────────────────────────────────
    km!("key.saveToolbarActivator", "Save Hotbar Activator", BoundKey::Key(KeyCode::KeyC), Creative, 0),
    km!("key.loadToolbarActivator", "Load Hotbar Activator", BoundKey::Key(KeyCode::KeyX), Creative, 0),
    // ── Spectator ───────────────────────────────────────────────────
    km!("key.spectatorOutlines", "Highlight Players", BoundKey::None, Spectator, 0),
    km!("key.spectatorHotbar", "Select On Hotbar", BoundKey::Mouse(MouseButton::Middle), Spectator, 0),
    // ── Debug ───────────────────────────────────────────────────────
    km!("key.debug.overlay", "Toggle Overlay", BoundKey::Key(KeyCode::F3), Debug, -2),
    km!("key.debug.modifier", "Debug Modifier Key", BoundKey::Key(KeyCode::F3), Debug, -1),
    km!("key.debug.crash", "Debug Crash", BoundKey::Key(KeyCode::KeyC), Debug, 0),
    km!("key.debug.reloadChunk", "Reload Chunks", BoundKey::Key(KeyCode::KeyA), Debug, 0),
    km!("key.debug.showHitboxes", "Show Hitboxes", BoundKey::Key(KeyCode::KeyB), Debug, 0),
    km!("key.debug.clearChat", "Clear Chat", BoundKey::Key(KeyCode::KeyD), Debug, 0),
    km!("key.debug.showChunkBorders", "Show Chunk Boundaries", BoundKey::Key(KeyCode::KeyG), Debug, 0),
    km!("key.debug.showAdvancedTooltips", "Show Advanced Tooltips", BoundKey::Key(KeyCode::KeyH), Debug, 0),
    km!("key.debug.copyRecreateCommand", "Copy Data", BoundKey::Key(KeyCode::KeyI), Debug, 0),
    km!("key.debug.spectate", "Cycle Spectator", BoundKey::Key(KeyCode::KeyN), Debug, 0),
    km!("key.debug.switchGameMode", "Game Mode Switcher", BoundKey::Key(KeyCode::F4), Debug, 0),
    km!("key.debug.debugOptions", "Debug Options", BoundKey::Key(KeyCode::F6), Debug, 0),
    km!("key.debug.focusPause", "Toggle Lost Focus Pause", BoundKey::Key(KeyCode::KeyP), Debug, 0),
    km!("key.debug.dumpDynamicTextures", "Dump Dynamic Textures", BoundKey::Key(KeyCode::KeyS), Debug, 0),
    km!("key.debug.reloadResourcePacks", "Reload Resource Packs", BoundKey::Key(KeyCode::KeyT), Debug, 0),
    km!("key.debug.profiling", "Start/Stop Profiling", BoundKey::Key(KeyCode::KeyL), Debug, 0),
    km!("key.debug.copyLocation", "Copy Location", BoundKey::Key(KeyCode::KeyC), Debug, 0),
    km!("key.debug.dumpVersion", "Dump Version Info", BoundKey::Key(KeyCode::KeyV), Debug, 0),
    km!("key.debug.profilingChart", "Profiling Chart", BoundKey::Key(KeyCode::Digit1), Debug, 1),
    km!("key.debug.fpsCharts", "FPS Charts", BoundKey::Key(KeyCode::Digit2), Debug, 2),
    km!("key.debug.networkCharts", "Network Charts", BoundKey::Key(KeyCode::Digit3), Debug, 3),
];

/// A reference to a key mapping — an index into `KEY_MAPPINGS`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GameKey(pub usize);

impl GameKey {
    // Named references for wiring in game.rs (indices into KEY_MAPPINGS).
    pub const FORWARD: GameKey = GameKey(0);
    pub const LEFT: GameKey = GameKey(1);
    pub const BACK: GameKey = GameKey(2);
    pub const RIGHT: GameKey = GameKey(3);
    pub const JUMP: GameKey = GameKey(4);
    pub const SNEAK: GameKey = GameKey(5);
    pub const SPRINT: GameKey = GameKey(6);
    pub const ATTACK: GameKey = GameKey(19);
    pub const USE: GameKey = GameKey(20);
    pub const PICK_ITEM: GameKey = GameKey(21);
    pub const INVENTORY: GameKey = GameKey(22);
    pub const SWAP_OFFHAND: GameKey = GameKey(23);
    pub const DROP: GameKey = GameKey(24);
    /// MC `key.playerlist` — hold Tab to show the player list overlay.
    pub const PLAYER_LIST: GameKey = GameKey(16);
    /// MC `key.chat` — open chat input.
    pub const CHAT: GameKey = GameKey(15);
    pub const FULLSCREEN: GameKey = GameKey(10);
    pub const TOGGLE_PERSPECTIVE: GameKey = GameKey(8);
    pub const SCREENSHOT: GameKey = GameKey(7);
    pub const DEBUG_OVERLAY: GameKey = GameKey(38);
    pub const DEBUG_MODIFIER: GameKey = GameKey(39);
    pub const DEBUG_SPECTATE: GameKey = GameKey(47);
    pub const DEBUG_SWITCH_GAME_MODE: GameKey = GameKey(48);

    pub fn def(self) -> &'static KeyMappingDef {
        &KEY_MAPPINGS[self.0]
    }

    pub fn name(self) -> &'static str {
        self.def().name
    }

    pub fn label(self) -> &'static str {
        self.def().label
    }

    pub fn category(self) -> Category {
        self.def().category
    }

    pub fn default(self) -> BoundKey {
        self.def().default
    }

    /// MC's options.txt key: `"key_" + name` (e.g. `key_key.forward`).
    pub fn options_key(self) -> String {
        format!("key_{}", self.name())
    }

    /// Look up a mapping by its MC name.
    pub fn by_name(name: &str) -> Option<GameKey> {
        KEY_MAPPINGS.iter().position(|d| d.name == name).map(GameKey)
    }

    /// All mappings, sorted the way MC's `KeyBindsList` displays them
    /// (category sort order, then `order`, then translated name).
    pub fn sorted() -> Vec<GameKey> {
        let mut v: Vec<GameKey> = (0..KEY_MAPPINGS.len()).map(GameKey).collect();
        v.sort_by(|a, b| cmp_mappings(a.def(), b.def()));
        v
    }
}

/// MC's `KeyMapping.compareTo`: category sort order, then `order`, then
/// translated name.
fn cmp_mappings(a: &KeyMappingDef, b: &KeyMappingDef) -> Ordering {
    if a.category != b.category {
        (a.category as usize).cmp(&(b.category as usize))
    } else if a.order != b.order {
        a.order.cmp(&b.order)
    } else {
        a.label.cmp(b.label)
    }
}

/// The full set of key bindings (MC's `options.keyMappings` current values).
#[derive(Clone, Debug, Default)]
pub struct KeyBindings {
    map: HashMap<GameKey, BoundKey>,
}

impl KeyBindings {
    pub fn new() -> Self {
        Self { map: HashMap::new() }
    }

    /// Current binding for an action (falls back to the default).
    pub fn get(&self, key: GameKey) -> BoundKey {
        self.map.get(&key).copied().unwrap_or_else(|| key.default())
    }

    pub fn set(&mut self, key: GameKey, bound: BoundKey) {
        self.map.insert(key, bound);
    }

    /// MC's `setKey(defaultKey)` for one mapping.
    pub fn reset(&mut self, key: GameKey) {
        self.map.insert(key, key.default());
    }

    /// MC's "Reset All": set every mapping back to its default.
    pub fn reset_all(&mut self) {
        for i in 0..KEY_MAPPINGS.len() {
            let gk = GameKey(i);
            self.map.insert(gk, gk.default());
        }
    }

    /// MC's `isDefault()` — whether the binding equals its default.
    pub fn is_default(&self, key: GameKey) -> bool {
        self.get(key) == key.default()
    }

    /// Whether any mapping is non-default (drives the "Reset All" button's
    /// active state, mirroring `KeyBindsScreen.render`).
    pub fn any_non_default(&self) -> bool {
        (0..KEY_MAPPINGS.len()).any(|i| !self.is_default(GameKey(i)))
    }

    /// MC's `KeyEntry.refreshEntry` collision check: another mapping bound to
    /// the same input, where at least one of the two is non-default.
    pub fn conflicts(&self, key: GameKey) -> Vec<GameKey> {
        let bound = self.get(key);
        if bound == BoundKey::None {
            return Vec::new();
        }
        (0..KEY_MAPPINGS.len())
            .map(GameKey)
            .filter(|other| {
                *other != key
                    && self.get(*other) == bound
                    && (!self.is_default(*other) || !self.is_default(key))
            })
            .collect()
    }

    /// Whether a physical keyboard key currently triggers `action`.
    pub fn matches(&self, action: GameKey, key: KeyCode) -> bool {
        self.get(action) == BoundKey::Key(key)
    }

    /// Whether a mouse button currently triggers `action`.
    pub fn matches_mouse(&self, action: GameKey, button: MouseButton) -> bool {
        self.get(action) == BoundKey::Mouse(button)
    }
}

// ── MC name <-> BoundKey conversion ─────────────────────────────────

impl BoundKey {
    /// MC's serialized form (`InputConstants.Key.getName`), e.g.
    /// `key.keyboard.w` or `key.mouse.left`.
    pub fn to_mc_name(self) -> String {
        match self {
            BoundKey::Key(code) => keycode_to_mc_name(code),
            BoundKey::Mouse(button) => mouse_to_mc_name(button).to_string(),
            BoundKey::None => "key.keyboard.unknown".to_string(),
        }
    }

    /// Parse MC's serialized form back into a `BoundKey`.
    pub fn from_mc_name(name: &str) -> BoundKey {
        if let Some(mouse) = name.strip_prefix("key.mouse.") {
            return match mouse {
                "left" => BoundKey::Mouse(MouseButton::Left),
                "right" => BoundKey::Mouse(MouseButton::Right),
                "middle" => BoundKey::Mouse(MouseButton::Middle),
                _ => BoundKey::None,
            };
        }
        if let Some(key) = name.strip_prefix("key.keyboard.") {
            return mc_name_to_keycode(key)
                .map(BoundKey::Key)
                .unwrap_or(BoundKey::None);
        }
        BoundKey::None
    }

    /// Display name mirroring MC's `getDisplayName` (en_us translation of the
    /// key name), e.g. `Space`, `Left Shift`, `Left Button`, `Not Bound`.
    pub fn display_name(self) -> String {
        match self {
            BoundKey::Key(code) => keycode_display(code),
            BoundKey::Mouse(button) => match button {
                MouseButton::Left => "Left Button".to_string(),
                MouseButton::Right => "Right Button".to_string(),
                MouseButton::Middle => "Middle Button".to_string(),
                MouseButton::Back => "Button 4".to_string(),
                MouseButton::Forward => "Button 5".to_string(),
                MouseButton::Other(n) => format!("Button {}", n),
            },
            BoundKey::None => "Not Bound".to_string(),
        }
    }
}

fn mouse_to_mc_name(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "key.mouse.left",
        MouseButton::Right => "key.mouse.right",
        MouseButton::Middle => "key.mouse.middle",
        _ => "key.mouse.unknown",
    }
}

/// Map a winit `KeyCode` to MC's `key.keyboard.<name>`.
fn keycode_to_mc_name(code: KeyCode) -> String {
    let name = match code {
        KeyCode::Space => "space",
        KeyCode::KeyA => "a",
        KeyCode::KeyB => "b",
        KeyCode::KeyC => "c",
        KeyCode::KeyD => "d",
        KeyCode::KeyE => "e",
        KeyCode::KeyF => "f",
        KeyCode::KeyG => "g",
        KeyCode::KeyH => "h",
        KeyCode::KeyI => "i",
        KeyCode::KeyJ => "j",
        KeyCode::KeyK => "k",
        KeyCode::KeyL => "l",
        KeyCode::KeyM => "m",
        KeyCode::KeyN => "n",
        KeyCode::KeyO => "o",
        KeyCode::KeyP => "p",
        KeyCode::KeyQ => "q",
        KeyCode::KeyR => "r",
        KeyCode::KeyS => "s",
        KeyCode::KeyT => "t",
        KeyCode::KeyU => "u",
        KeyCode::KeyV => "v",
        KeyCode::KeyW => "w",
        KeyCode::KeyX => "x",
        KeyCode::KeyY => "y",
        KeyCode::KeyZ => "z",
        KeyCode::Digit0 => "0",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::F1 => "f1",
        KeyCode::F2 => "f2",
        KeyCode::F3 => "f3",
        KeyCode::F4 => "f4",
        KeyCode::F5 => "f5",
        KeyCode::F6 => "f6",
        KeyCode::F7 => "f7",
        KeyCode::F8 => "f8",
        KeyCode::F9 => "f9",
        KeyCode::F10 => "f10",
        KeyCode::F11 => "f11",
        KeyCode::F12 => "f12",
        KeyCode::Escape => "escape",
        KeyCode::Tab => "tab",
        KeyCode::Slash => "slash",
        KeyCode::ShiftLeft => "left.shift",
        KeyCode::ShiftRight => "right.shift",
        KeyCode::ControlLeft => "left.control",
        KeyCode::ControlRight => "right.control",
        KeyCode::AltLeft => "left.alt",
        KeyCode::AltRight => "right.alt",
        KeyCode::Enter => "enter",
        KeyCode::Backspace => "backspace",
        KeyCode::Delete => "delete",
        KeyCode::ArrowUp => "up",
        KeyCode::ArrowDown => "down",
        KeyCode::ArrowLeft => "left",
        KeyCode::ArrowRight => "right",
        _ => return "key.keyboard.unknown".to_string(),
    };
    format!("key.keyboard.{}", name)
}

/// Map an MC `key.keyboard.<suffix>` back to a winit `KeyCode`.
fn mc_name_to_keycode(name: &str) -> Option<KeyCode> {
    let code = match name {
        "space" => KeyCode::Space,
        "a" => KeyCode::KeyA,
        "b" => KeyCode::KeyB,
        "c" => KeyCode::KeyC,
        "d" => KeyCode::KeyD,
        "e" => KeyCode::KeyE,
        "f" => KeyCode::KeyF,
        "g" => KeyCode::KeyG,
        "h" => KeyCode::KeyH,
        "i" => KeyCode::KeyI,
        "j" => KeyCode::KeyJ,
        "k" => KeyCode::KeyK,
        "l" => KeyCode::KeyL,
        "m" => KeyCode::KeyM,
        "n" => KeyCode::KeyN,
        "o" => KeyCode::KeyO,
        "p" => KeyCode::KeyP,
        "q" => KeyCode::KeyQ,
        "r" => KeyCode::KeyR,
        "s" => KeyCode::KeyS,
        "t" => KeyCode::KeyT,
        "u" => KeyCode::KeyU,
        "v" => KeyCode::KeyV,
        "w" => KeyCode::KeyW,
        "x" => KeyCode::KeyX,
        "y" => KeyCode::KeyY,
        "z" => KeyCode::KeyZ,
        "0" => KeyCode::Digit0,
        "1" => KeyCode::Digit1,
        "2" => KeyCode::Digit2,
        "3" => KeyCode::Digit3,
        "4" => KeyCode::Digit4,
        "5" => KeyCode::Digit5,
        "6" => KeyCode::Digit6,
        "7" => KeyCode::Digit7,
        "8" => KeyCode::Digit8,
        "9" => KeyCode::Digit9,
        "f1" => KeyCode::F1,
        "f2" => KeyCode::F2,
        "f3" => KeyCode::F3,
        "f4" => KeyCode::F4,
        "f5" => KeyCode::F5,
        "f6" => KeyCode::F6,
        "f7" => KeyCode::F7,
        "f8" => KeyCode::F8,
        "f9" => KeyCode::F9,
        "f10" => KeyCode::F10,
        "f11" => KeyCode::F11,
        "f12" => KeyCode::F12,
        "escape" => KeyCode::Escape,
        "tab" => KeyCode::Tab,
        "slash" => KeyCode::Slash,
        "left.shift" => KeyCode::ShiftLeft,
        "right.shift" => KeyCode::ShiftRight,
        "left.control" => KeyCode::ControlLeft,
        "right.control" => KeyCode::ControlRight,
        "left.alt" => KeyCode::AltLeft,
        "right.alt" => KeyCode::AltRight,
        "enter" => KeyCode::Enter,
        "backspace" => KeyCode::Backspace,
        "delete" => KeyCode::Delete,
        "up" => KeyCode::ArrowUp,
        "down" => KeyCode::ArrowDown,
        "left" => KeyCode::ArrowLeft,
        "right" => KeyCode::ArrowRight,
        _ => return None,
    };
    Some(code)
}

/// Human-readable key label (en_us `key.keyboard.*` translation).
fn keycode_display(code: KeyCode) -> String {
    match code {
        KeyCode::Space => "Space".to_string(),
        KeyCode::KeyA => "A".to_string(),
        KeyCode::KeyB => "B".to_string(),
        KeyCode::KeyC => "C".to_string(),
        KeyCode::KeyD => "D".to_string(),
        KeyCode::KeyE => "E".to_string(),
        KeyCode::KeyF => "F".to_string(),
        KeyCode::KeyG => "G".to_string(),
        KeyCode::KeyH => "H".to_string(),
        KeyCode::KeyI => "I".to_string(),
        KeyCode::KeyJ => "J".to_string(),
        KeyCode::KeyK => "K".to_string(),
        KeyCode::KeyL => "L".to_string(),
        KeyCode::KeyM => "M".to_string(),
        KeyCode::KeyN => "N".to_string(),
        KeyCode::KeyO => "O".to_string(),
        KeyCode::KeyP => "P".to_string(),
        KeyCode::KeyQ => "Q".to_string(),
        KeyCode::KeyR => "R".to_string(),
        KeyCode::KeyS => "S".to_string(),
        KeyCode::KeyT => "T".to_string(),
        KeyCode::KeyU => "U".to_string(),
        KeyCode::KeyV => "V".to_string(),
        KeyCode::KeyW => "W".to_string(),
        KeyCode::KeyX => "X".to_string(),
        KeyCode::KeyY => "Y".to_string(),
        KeyCode::KeyZ => "Z".to_string(),
        KeyCode::Digit0 => "0".to_string(),
        KeyCode::Digit1 => "1".to_string(),
        KeyCode::Digit2 => "2".to_string(),
        KeyCode::Digit3 => "3".to_string(),
        KeyCode::Digit4 => "4".to_string(),
        KeyCode::Digit5 => "5".to_string(),
        KeyCode::Digit6 => "6".to_string(),
        KeyCode::Digit7 => "7".to_string(),
        KeyCode::Digit8 => "8".to_string(),
        KeyCode::Digit9 => "9".to_string(),
        KeyCode::F1 => "F1".to_string(),
        KeyCode::F2 => "F2".to_string(),
        KeyCode::F3 => "F3".to_string(),
        KeyCode::F4 => "F4".to_string(),
        KeyCode::F5 => "F5".to_string(),
        KeyCode::F6 => "F6".to_string(),
        KeyCode::F7 => "F7".to_string(),
        KeyCode::F8 => "F8".to_string(),
        KeyCode::F9 => "F9".to_string(),
        KeyCode::F10 => "F10".to_string(),
        KeyCode::F11 => "F11".to_string(),
        KeyCode::F12 => "F12".to_string(),
        KeyCode::Escape => "Escape".to_string(),
        KeyCode::Tab => "Tab".to_string(),
        KeyCode::Slash => "/".to_string(),
        KeyCode::ShiftLeft => "Left Shift".to_string(),
        KeyCode::ShiftRight => "Right Shift".to_string(),
        KeyCode::ControlLeft => "Left Control".to_string(),
        KeyCode::ControlRight => "Right Control".to_string(),
        KeyCode::AltLeft => "Left Alt".to_string(),
        KeyCode::AltRight => "Right Alt".to_string(),
        KeyCode::Enter => "Enter".to_string(),
        KeyCode::Backspace => "Backspace".to_string(),
        KeyCode::Delete => "Delete".to_string(),
        KeyCode::ArrowUp => "Up Arrow".to_string(),
        KeyCode::ArrowDown => "Down Arrow".to_string(),
        KeyCode::ArrowLeft => "Left Arrow".to_string(),
        KeyCode::ArrowRight => "Right Arrow".to_string(),
        _ => "Not Bound".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_named_constants_point_to_right_names() {
        assert_eq!(GameKey::FORWARD.name(), "key.forward");
        assert_eq!(GameKey::LEFT.name(), "key.left");
        assert_eq!(GameKey::BACK.name(), "key.back");
        assert_eq!(GameKey::RIGHT.name(), "key.right");
        assert_eq!(GameKey::JUMP.name(), "key.jump");
        assert_eq!(GameKey::SNEAK.name(), "key.sneak");
        assert_eq!(GameKey::ATTACK.name(), "key.attack");
        assert_eq!(GameKey::USE.name(), "key.use");
        assert_eq!(GameKey::INVENTORY.name(), "key.inventory");
        assert_eq!(GameKey::DEBUG_OVERLAY.name(), "key.debug.overlay");
    }

    #[test]
    fn test_defaults_match_mc() {
        let kb = KeyBindings::new();
        assert_eq!(kb.get(GameKey::FORWARD), BoundKey::Key(KeyCode::KeyW));
        assert_eq!(kb.get(GameKey::JUMP), BoundKey::Key(KeyCode::Space));
        assert_eq!(kb.get(GameKey::SNEAK), BoundKey::Key(KeyCode::ShiftLeft));
        assert_eq!(kb.get(GameKey::SPRINT), BoundKey::Key(KeyCode::ControlLeft));
        assert_eq!(kb.get(GameKey::ATTACK), BoundKey::Mouse(MouseButton::Left));
        assert_eq!(kb.get(GameKey::USE), BoundKey::Mouse(MouseButton::Right));
        assert_eq!(kb.get(GameKey::INVENTORY), BoundKey::Key(KeyCode::KeyE));
        assert_eq!(kb.get(GameKey::FULLSCREEN), BoundKey::Key(KeyCode::F11));
    }

    #[test]
    fn test_rebind_and_match() {
        let mut kb = KeyBindings::new();
        kb.set(GameKey::FORWARD, BoundKey::Key(KeyCode::ArrowUp));
        assert!(kb.matches(GameKey::FORWARD, KeyCode::ArrowUp));
        assert!(!kb.matches(GameKey::FORWARD, KeyCode::KeyW));
        assert!(!kb.is_default(GameKey::FORWARD));
        assert!(kb.any_non_default());
    }

    #[test]
    fn test_conflict_detection() {
        let mut kb = KeyBindings::new();
        assert!(kb.conflicts(GameKey::FORWARD).is_empty());
        kb.set(GameKey::BACK, BoundKey::Key(KeyCode::KeyW)); // same as Forward default
        assert!(!kb.conflicts(GameKey::FORWARD).is_empty());
        assert!(!kb.conflicts(GameKey::BACK).is_empty());
    }

    #[test]
    fn test_mc_name_roundtrip() {
        for code in [
            KeyCode::KeyW,
            KeyCode::Space,
            KeyCode::ShiftLeft,
            KeyCode::F3,
            KeyCode::Digit1,
            KeyCode::Slash,
        ] {
            let name = BoundKey::Key(code).to_mc_name();
            assert_eq!(BoundKey::from_mc_name(&name), BoundKey::Key(code), "{}", name);
        }
        assert_eq!(
            BoundKey::from_mc_name("key.mouse.left"),
            BoundKey::Mouse(MouseButton::Left)
        );
        assert_eq!(BoundKey::from_mc_name("key.keyboard.unknown"), BoundKey::None);
    }

    #[test]
    fn test_sorted_order_groups_categories() {
        let sorted = GameKey::sorted();
        // First category in SORT_ORDER is Movement; its first entry by name is
        // "Jump" (order 0, alphabetical within the category).
        assert_eq!(sorted[0].category(), Category::Movement);
        // Categories must be contiguous (grouped) in sorted output.
        let mut seen = Vec::new();
        for gk in &sorted {
            let c = gk.category();
            if seen.last() != Some(&c) {
                assert!(!seen.contains(&c), "category {:?} not contiguous", c);
                seen.push(c);
            }
        }
        assert_eq!(seen[0], Category::Movement);
        assert_eq!(*seen.last().unwrap(), Category::Debug);
    }

    #[test]
    fn test_options_key_format() {
        assert_eq!(GameKey::FORWARD.options_key(), "key_key.forward");
        assert_eq!(GameKey::DEBUG_OVERLAY.options_key(), "key_key.debug.overlay");
    }
}

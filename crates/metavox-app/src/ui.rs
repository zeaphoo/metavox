//! Menu UI rendered with egui.
//!
//! Models Minecraft's TitleScreen, SelectWorldScreen, CreateWorldScreen, and PauseScreen.
//! Styling approximates Minecraft's widget textures (grayscale button with 3px bevel border,
//! dark overlay backgrounds, etc.).

use egui::{Color32, Frame, RichText, Rounding, Stroke};

/// Which screen / menu is currently active.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppScreen {
    /// Main menu — shown at startup.
    Title,
    /// World selection list.
    SelectWorld,
    /// Multiplayer / LAN server list (MC JoinMultiplayerScreen).
    Multiplayer,
    /// Create new world dialog.
    CreateWorld,
    /// World generation / loading progress screen.
    Loading,
    /// Normal gameplay — no menu overlay.
    Playing,
    /// In-game inventory screen (E key).
    Inventory,
    /// Crafting table 3x3 screen.
    CraftingTable,
    /// Furnace screen.
    Furnace,
    /// Blast furnace screen (MC `BlastFurnaceScreen`).
    BlastFurnace,
    /// Smoker screen (MC `SmokerScreen`).
    Smoker,
    /// Hopper screen (MC `HopperScreen`).
    Hopper,
    /// Dispenser screen (MC `DispenserScreen`).
    Dispenser,
    /// Merchant / villager trade screen (MC `MerchantScreen`).
    Merchant,
    /// Grindstone screen (MC `GrindstoneScreen`).
    Grindstone,
    /// Stonecutter screen (MC `StonecutterScreen`).
    Stonecutter,
    /// Loom screen (MC `LoomScreen`).
    Loom,
    /// Enchanting table screen (MC `EnchantmentScreen`).
    EnchantingTable,
    /// Brewing stand screen (MC `BrewingStandScreen`).
    BrewingStand,
    /// Beacon screen (MC `BeaconScreen`).
    Beacon,
    /// Shulker box screen (MC `ShulkerBoxScreen`).
    ShulkerBox,
    /// Horse inventory screen (MC `HorseInventoryScreen`).
    HorseInventory,
    /// Pause menu overlay on top of gameplay.
    Paused,
    /// Game mode switcher (F3+F4).
    GameModeSwitcher,
    /// "Open to LAN" configuration screen (MC ShareToLanScreen).
    ShareToLan,
    /// Options screen.
    Options,
    /// Advancements screen (L key).
    Advancements,
    /// Statistics screen (MC StatsScreen).
    Stats,
    /// Player death screen ("You Died!" + respawn).
    Death,
    /// Writable book editor (MC BookEditScreen + BookSignScreen).
    BookEdit,
    /// Written book / lectern reader (MC BookViewScreen / LecternScreen).
    BookView,
    /// Sign editor (MC SignEditScreen / HangingSignEditScreen) — 4-line
    /// text input over the sign block.
    SignEdit,
    /// Command block editor (MC `CommandBlockEditScreen`) — command text
    /// input over a command block.
    CommandBlockEdit,
    /// Structure block editor (MC `StructureBlockEditScreen`) — mode,
    /// name, offset, size and integrity over a structure block.
    StructureEdit,
    /// Jigsaw block editor (MC `JigsawBlockEditScreen`) — pool, name,
    /// target and joint over a jigsaw block.
    JigsawEdit,
    /// Creative mode item list (MC `CreativeModeInventoryScreen`).
    CreativeInventory,
    /// Anvil screen (MC `AnvilScreen`).
    Anvil,
    /// Cartography table screen (MC `CartographyTableScreen`).
    Cartography,
    /// Smithing table screen (MC `SmithingScreen`).
    Smithing,
    /// Crafter screen (MC `CrafterScreen`).
    Crafter,
    /// Data pack list / load-failure screen (MC `DatapackLoadFailureScreen`).
    DataPacks,
    /// Telemetry consent + recent events (MC Options → Telemetry).
    Telemetry,
}

// ── Minecraft-style constants ─────────────────────────────────────────

/// Standard button width (Minecraft uses 200px wide buttons).
const BTN_WIDTH: f32 = 200.0;
/// Standard button height (Minecraft button texture is 20px tall).
const BTN_HEIGHT: f32 = 20.0;
/// Spacing between consecutive buttons.
const BTN_SPACING: f32 = 4.0;

/// Dark background fill color, matching Minecraft's dimmed menu overlay.
const BG_DARK: Color32 = Color32::from_rgb(20, 20, 20);
/// Slightly lighter background for panels within menus.
const BG_PANEL: Color32 = Color32::from_rgb(30, 30, 30);
/// Minecraft button base color — approximates the tinted grayscale button texture.
const BTN_NORMAL: Color32 = Color32::from_rgb(76, 76, 76);
/// Button hover color.
const BTN_HOVER: Color32 = Color32::from_rgb(108, 108, 108);
/// Button disabled color.
const BTN_DISABLED: Color32 = Color32::from_rgb(44, 44, 44);
/// Disabled text color.
const TEXT_DISABLED: Color32 = Color32::from_rgb(128, 128, 128);
/// Primary white text.
const TEXT_WHITE: Color32 = Color32::WHITE;
/// Muted gray text for secondary info.
const TEXT_MUTED: Color32 = Color32::from_rgb(160, 160, 160);
/// Dimmer text.
const TEXT_DIM: Color32 = Color32::from_rgb(100, 100, 100);
/// World list entry normal background.
const ENTRY_BG: Color32 = Color32::from_rgb(42, 42, 42);
/// World list entry hover background.
const ENTRY_HOVER: Color32 = Color32::from_rgb(55, 55, 55);
/// World list entry selected background (blue-tinted, like Minecraft).
const ENTRY_SELECTED: Color32 = Color32::from_rgb(50, 50, 70);
/// Separator line color for world list entries.
const SEPARATOR_COLOR: Color32 = Color32::from_rgb(50, 50, 50);

// ── Button helpers ────────────────────────────────────────────────────

/// Render a Minecraft-style button (200×20, gray with bevel effect).
///
/// Returns the response for click detection.
fn mc_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let fill = if enabled { BTN_NORMAL } else { BTN_DISABLED };
    let text_color = if enabled { TEXT_WHITE } else { TEXT_DISABLED };

    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(BTN_WIDTH, BTN_HEIGHT),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );

    let is_hovered = response.hovered() && enabled;

    // Draw beveled button background (lighter top-left, darker bottom-right)
    if ui.is_rect_visible(rect) {
        let base = if is_hovered { BTN_HOVER } else { fill };
        ui.painter().rect_filled(rect, Rounding::same(2.0), base);

        // Top-left highlight border (1px)
        let highlight = if is_hovered {
            Color32::from_rgb(160, 160, 160)
        } else {
            Color32::from_rgb(120, 120, 120)
        };
        let shadow = if is_hovered {
            Color32::from_rgb(30, 30, 30)
        } else {
            Color32::from_rgb(20, 20, 20)
        };

        // Top edge
        ui.painter().hline(
            rect.left()..=rect.right(),
            rect.top(),
            Stroke::new(1.0_f32, highlight),
        );
        // Left edge
        ui.painter().vline(
            rect.left(),
            rect.top()..=rect.bottom(),
            Stroke::new(1.0_f32, highlight),
        );
        // Bottom edge
        ui.painter().hline(
            rect.left()..=rect.right(),
            rect.bottom(),
            Stroke::new(1.0_f32, shadow),
        );
        // Right edge
        ui.painter().vline(
            rect.right(),
            rect.top()..=rect.bottom(),
            Stroke::new(1.0_f32, shadow),
        );

        // Center text
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(14.0),
            text_color,
        );
    }

    response
}

/// A smaller button variant for side-by-side buttons (e.g., Edit / Delete).
fn small_button(ui: &mut egui::Ui, text: &str, enabled: bool, width: f32) -> egui::Response {
    let fill = if enabled { BTN_NORMAL } else { BTN_DISABLED };
    let text_color = if enabled { TEXT_WHITE } else { TEXT_DISABLED };

    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, BTN_HEIGHT),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );

    let is_hovered = response.hovered() && enabled;

    if ui.is_rect_visible(rect) {
        let base = if is_hovered { BTN_HOVER } else { fill };
        ui.painter().rect_filled(rect, Rounding::same(2.0), base);

        let highlight = if is_hovered {
            Color32::from_rgb(160, 160, 160)
        } else {
            Color32::from_rgb(120, 120, 120)
        };
        let shadow = if is_hovered {
            Color32::from_rgb(30, 30, 30)
        } else {
            Color32::from_rgb(20, 20, 20)
        };

        ui.painter().hline(rect.left()..=rect.right(), rect.top(), Stroke::new(1.0_f32, highlight));
        ui.painter().vline(rect.left(), rect.top()..=rect.bottom(), Stroke::new(1.0_f32, highlight));
        ui.painter().hline(rect.left()..=rect.right(), rect.bottom(), Stroke::new(1.0_f32, shadow));
        ui.painter().vline(rect.right(), rect.top()..=rect.bottom(), Stroke::new(1.0_f32, shadow));

        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(14.0),
            text_color,
        );
    }

    response
}

/// Custom checkbox styled like Minecraft's toggle (ON / OFF text).
fn mc_toggle(ui: &mut egui::Ui, label: &str, value: &mut bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.0).color(TEXT_MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = if *value { "ON" } else { "OFF" };
            let fill = if *value { BTN_NORMAL } else { BTN_DISABLED };
            let text_color = if *value { Color32::from_rgb(160, 255, 160) } else { TEXT_DISABLED };

            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(40.0, BTN_HEIGHT),
                egui::Sense::click(),
            );
            if response.clicked() {
                *value = !*value;
            }

            if ui.is_rect_visible(rect) {
                let base = if response.hovered() { BTN_HOVER } else { fill };
                ui.painter().rect_filled(rect, Rounding::same(2.0), base);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(13.0),
                    text_color,
                );
            }
        });
    });
}

/// Cycle button that shows current value and cycles to next on click.
fn cycle_button(ui: &mut egui::Ui, label: &str, current: usize, options: &[&str]) -> usize {
    let mut next = current;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.0).color(TEXT_MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = options[current];
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(110.0, BTN_HEIGHT),
                egui::Sense::click(),
            );
            if response.clicked() {
                next = (current + 1) % options.len();
            }

            if ui.is_rect_visible(rect) {
                let fill = if response.hovered() { BTN_HOVER } else { BTN_NORMAL };
                ui.painter().rect_filled(rect, Rounding::same(2.0), fill);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(13.0),
                    TEXT_WHITE,
                );
            }
        });
    });
    next
}

// ── Title Screen ────────────────────────────────────────────────────

/// Render the main menu (TitleScreen).
pub fn render_title_screen(ctx: &egui::Context) -> Option<AppScreen> {
    let mut action = None;

    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();

            // --- Title ---
            let title_y = avail.y * 0.18;
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2(0.0, title_y),
                        egui::vec2(avail.x, avail.y * 0.15),
                    )),
                |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("METAVOX")
                                .size(52.0)
                                .color(Color32::from_rgb(220, 220, 220))
                                .strong(),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Rust + wgpu Edition")
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                    });
                },
            );

            // --- Buttons ---
            let total_button_h = 5.0 * BTN_HEIGHT + 4.0 * BTN_SPACING;
            // Clamp into the window: at small logical heights (large
            // gui_scale / small window) the fixed column would overflow the
            // bottom edge and clip the last button.
            let buttons_y = (avail.y * 0.40).min((avail.y - total_button_h - 20.0).max(4.0f32));

            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2((avail.x - BTN_WIDTH) / 2.0, buttons_y),
                        egui::vec2(BTN_WIDTH, total_button_h),
                    )),
                |ui| {
                    ui.vertical_centered(|ui| {
                        ui.style_mut().spacing.item_spacing =
                            egui::vec2(0.0, BTN_SPACING);
                        ui.set_min_size(egui::vec2(BTN_WIDTH, total_button_h));

                        if mc_button(ui, "Singleplayer", true).clicked() {
                            action = Some(AppScreen::SelectWorld);
                        }
                        if mc_button(ui, "Multiplayer", true).clicked() {
                            action = Some(AppScreen::Multiplayer);
                        }
                        if mc_button(ui, "Options...", true).clicked() {
                            action = Some(AppScreen::Options);
                        }
                        if mc_button(ui, "Quit Game", true).clicked() {
                            std::process::exit(0);
                        }
                    });
                },
            );

            // --- Version text (bottom-left) ---
            let version_y = avail.y - 24.0;
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2(4.0, version_y),
                        egui::vec2(200.0, 20.0),
                    )),
                |ui| {
                    ui.label(
                        RichText::new("metavox 0.1.0")
                            .size(12.0)
                            .color(TEXT_DIM),
                    );
                },
            );

            // --- Copyright text (bottom-center) ---
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2(0.0, version_y),
                        egui::vec2(avail.x, 20.0),
                    )),
                |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Copyright Mojang AB. Do not distribute.")
                                .size(11.0)
                                .color(TEXT_DIM),
                        );
                    });
                },
            );
        });

    action
}

// ── Multiplayer / LAN Join Screen ───────────────────────────────────

/// One discovered LAN server row (MC `LanServer` display data).
#[derive(Clone)]
pub struct MpServerEntry {
    pub motd: String,
    pub address: String,
}

/// Persistent state for the multiplayer screen (MC `JoinMultiplayerScreen`).
#[derive(Clone, Default)]
pub struct MpCtx {
    /// Index of the selected server row (combined saved + LAN list).
    pub selected: Option<usize>,
    /// Direct-connect address text box.
    pub direct_addr: String,
    /// Last connection error (shown until the next attempt).
    pub error: String,
    /// Manually added servers (MC `ServerList` — persisted to servers.json).
    pub saved_servers: Vec<SavedServer>,
    /// "Add server" form fields.
    pub new_name: String,
    pub new_addr: String,
    /// Whether `saved_servers` was loaded from disk yet (lazy load).
    pub servers_loaded: bool,
    /// Latest ping outcome per address (MC `ServerPinger`): (motd, players,
    /// max players), None = unreachable.
    pub ping_results: std::collections::HashMap<String, Option<(String, i32, i32)>>,
}

/// Result of interacting with the multiplayer screen.
#[derive(Clone, PartialEq, Eq)]
pub enum MpAction {
    /// Connect to the given `host:port`.
    Join(String),
    /// Return to the title screen.
    Back,
}

/// `<game_dir>/servers.json` — MC `ServerList` persisted list.
fn servers_path() -> std::path::PathBuf {
    crate::world::game_dir().join("servers.json")
}

fn load_saved_servers() -> Vec<SavedServer> {
    std::fs::read_to_string(servers_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<SavedServer>>(&s).ok())
        .unwrap_or_default()
}

fn save_saved_servers(servers: &[SavedServer]) {
    let path = servers_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string(servers) {
        let _ = std::fs::write(path, json);
    }
}

/// Render the multiplayer / LAN server list screen (MC `JoinMultiplayerScreen`
/// + `ServerList` + `ServerPinger`). Saved servers render above the LAN
/// detection rows; each saved row has a Ping action (2s timeout status query)
/// and can be deleted.
pub fn render_multiplayer_screen(
    ctx: &egui::Context,
    mp: &mut MpCtx,
    servers: &[MpServerEntry],
) -> Option<MpAction> {
    let mut action = None;

    if !mp.servers_loaded {
        mp.saved_servers = load_saved_servers();
        mp.servers_loaded = true;
    }

    egui::CentralPanel::default()
        .frame(Frame { fill: BG_DARK, ..Default::default() })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            let dialog_w = 380.0;
            let dialog_h = 420.0f32.min((avail.y - avail.y * 0.08 - 16.0).max(120.0));

            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2((avail.x - dialog_w) / 2.0, avail.y * 0.08),
                        egui::vec2(dialog_w, dialog_h),
                    )),
                |ui| {
                    Frame::none()
                        .fill(BG_PANEL)
                        .rounding(Rounding::same(4.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 60, 60)))
                        .inner_margin(egui::Margin::same(16.0))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("Play on a Server")
                                        .size(18.0)
                                        .color(Color32::from_rgb(220, 220, 220)),
                                );
                                ui.add_space(10.0);
                            });

                            ui.style_mut().spacing.item_spacing = egui::vec2(0.0, 6.0);

                            // ── Add server form (MC AddServerScreen) ──
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Name").size(12.0).color(TEXT_MUTED));
                                ui.add_sized(
                                    [140.0, 18.0],
                                    egui::TextEdit::singleline(&mut mp.new_name),
                                );
                                ui.label(RichText::new("Address").size(12.0).color(TEXT_MUTED));
                                ui.add_sized(
                                    [140.0, 18.0],
                                    egui::TextEdit::singleline(&mut mp.new_addr)
                                        .hint_text("host:port"),
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 0.0);
                                let name = mp.new_name.trim().to_string();
                                let addr = mp.new_addr.trim().to_string();
                                if mc_button(ui, "Add Server", !name.is_empty() && !addr.is_empty())
                                    .clicked()
                                    && !name.is_empty()
                                    && !addr.is_empty()
                                {
                                    mp.saved_servers.push(SavedServer {
                                        name: name.clone(),
                                        address: addr.clone(),
                                    });
                                    save_saved_servers(&mp.saved_servers);
                                    mp.new_name.clear();
                                    mp.new_addr.clear();
                                }
                                if small_button(ui, "Remove Selected", mp.selected.is_some(), 130.0)
                                    .clicked()
                                {
                                    if let Some(i) = mp.selected {
                                        if i < mp.saved_servers.len() {
                                            mp.ping_results
                                                .remove(&mp.saved_servers[i].address);
                                            mp.saved_servers.remove(i);
                                            save_saved_servers(&mp.saved_servers);
                                            mp.selected = None;
                                        }
                                    }
                                }
                            });

                            // ── Server list (saved + LAN) ──
                            // Combined rows: saved servers first, then LAN.
                            // (name/motd, address, is_saved)
                            let mut combined: Vec<(String, String, bool)> = mp
                                .saved_servers
                                .iter()
                                .map(|s| (s.name.clone(), s.address.clone(), true))
                                .collect();
                            combined.extend(
                                servers
                                    .iter()
                                    .map(|s| (s.motd.clone(), s.address.clone(), false)),
                            );

                            egui::ScrollArea::vertical()
                                .max_height(170.0)
                                .show(ui, |ui| {
                                    if combined.is_empty() {
                                        ui.label(
                                            RichText::new("Scanning for games on your local network...")
                                                .size(12.0)
                                                .color(TEXT_MUTED),
                                        );
                                    }
                                    for (i, (title, addr, is_saved)) in combined.iter().enumerate() {
                                        let selected = mp.selected == Some(i);
                                        let fill = if selected {
                                            Color32::from_rgb(70, 90, 130)
                                        } else {
                                            Color32::from_rgb(40, 40, 40)
                                        };
                                        let row = Frame::none()
                                            .fill(fill)
                                            .rounding(Rounding::same(2.0))
                                            .inner_margin(egui::Margin::same(6.0))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.style_mut().spacing.item_spacing =
                                                        egui::vec2(8.0, 0.0);
                                                    ui.vertical(|ui| {
                                                        ui.label(
                                                            RichText::new(title.clone())
                                                                .size(13.0)
                                                                .color(TEXT_WHITE),
                                                        );
                                                        ui.label(
                                                            RichText::new(addr.clone())
                                                                .size(11.0)
                                                                .color(TEXT_MUTED),
                                                        );
                                                        if let Some(ping) =
                                                            mp.ping_results.get(addr)
                                                        {
                                                            match ping {
                                                                Some((motd, players, max)) => {
                                                                    ui.label(
                                                                        RichText::new(format!(
                                                                            "{motd} — {players}/{max} players"
                                                                        ))
                                                                        .size(10.0)
                                                                        .color(Color32::from_rgb(120, 220, 120)),
                                                                    );
                                                                }
                                                                None => {
                                                                    ui.label(
                                                                        RichText::new("Can't connect to server")
                                                                            .size(10.0)
                                                                            .color(Color32::from_rgb(255, 100, 100)),
                                                                    );
                                                                }
                                                            }
                                                        }
                                                    });
                                                    if *is_saved {
                                                        if small_button(ui, "Ping", true, 48.0)
                                                            .clicked()
                                                        {
                                                            // Blocking status query with a 2s
                                                            // timeout (MC ServerPinger is
                                                            // threaded; the manual action is
                                                            // intentionally synchronous).
                                                            let result =
                                                                crate::net::transport::ping_server(
                                                                    addr,
                                                                );
                                                            mp.ping_results
                                                                .insert(addr.clone(), result);
                                                        }
                                                    }
                                                })
                                                .response
                                            })
                                            .response;
                                        if row.clicked() {
                                            mp.selected = Some(i);
                                        }
                                    }
                                });

                            ui.add_space(6.0);

                            // Direct connect address.
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Address").size(13.0).color(TEXT_MUTED));
                                ui.add_sized(
                                    [220.0, 20.0],
                                    egui::TextEdit::singleline(&mut mp.direct_addr)
                                        .hint_text("host:port"),
                                );
                            });

                            if !mp.error.is_empty() {
                                ui.label(
                                    RichText::new(mp.error.clone())
                                        .size(11.0)
                                        .color(Color32::from_rgb(255, 100, 100)),
                                );
                            }

                            ui.add_space(8.0);

                            let sel_addr = mp
                                .selected
                                .and_then(|i| combined.get(i))
                                .map(|(_, addr, _)| addr.clone());
                            ui.horizontal(|ui| {
                                ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 0.0);
                                if mc_button(ui, "Join Server", sel_addr.is_some()).clicked() {
                                    if let Some(addr) = sel_addr {
                                        action = Some(MpAction::Join(addr));
                                    }
                                }
                                let direct = mp.direct_addr.trim().to_string();
                                if mc_button(ui, "Direct Connect", !direct.is_empty()).clicked()
                                    && !direct.is_empty()
                                {
                                    action = Some(MpAction::Join(direct));
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 0.0);
                                if mc_button(ui, "Refresh", true).clicked() {
                                    mp.selected = None;
                                }
                                if mc_button(ui, "Back", true).clicked() {
                                    action = Some(MpAction::Back);
                                }
                            });
                        });
                },
            );
        });

    action
}

// ── Select World Screen ─────────────────────────────────────────────

/// Context needed by the select world screen.
#[derive(Clone)]
pub struct SelectWorldCtx {
    pub search_query: String,
    pub selected_index: Option<usize>,
    pub world_names: Vec<String>,        // parallel to world summaries
    pub world_last_played: Vec<String>,  // pre-formatted date strings
    pub world_seeds: Vec<u64>,           // parallel arrays (MC WorldSummary)
    pub world_dirs: Vec<String>,
    /// Index awaiting the delete confirmation dialog (MC `ConfirmScreen`).
    pub confirm_delete: Option<usize>,
    /// Index being renamed (MC `EditWorldScreen` rename field).
    pub edit_target: Option<usize>,
    pub edit_name: String,
    /// Rename confirmed: (world index, new name).
    pub rename_requested: Option<(usize, String)>,
    /// Delete confirmed: world index.
    pub delete_confirmed: Option<usize>,
    /// "Recreate" clicked: world index (opens create-world with its seed).
    pub recreate: Option<usize>,
    /// "Open folder" clicked: world index (best-effort xdg-open).
    pub open_folder: Option<usize>,
    /// Error message from a failed world operation.
    pub error: String,
}

/// Result of interacting with the select world screen (MC `SelectWorldScreen`).
pub struct SelectWorldResult {
    /// Screen transition, if any.
    pub screen: Option<AppScreen>,
    /// "Recreate" on this world index.
    pub recreate: Option<usize>,
    /// Delete confirmed on this world index.
    pub delete_confirmed: Option<usize>,
    /// Rename confirmed: (world index, new name).
    pub rename_requested: Option<(usize, String)>,
    /// "Open folder" on this world index.
    pub open_folder: Option<usize>,
}

/// Render the world selection screen.
pub fn render_select_world_screen(
    ctx: &egui::Context,
    sctx: &mut SelectWorldCtx,
) -> SelectWorldResult {
    let mut result = SelectWorldResult {
        screen: None,
        recreate: None,
        delete_confirmed: None,
        rename_requested: None,
        open_folder: None,
    };

    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();

            // --- Header: title + search ---
            let header_y = avail.y * 0.06;
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2(0.0, header_y),
                        egui::vec2(avail.x, 65.0),
                    )),
                |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Select World")
                                .size(22.0)
                                .color(Color32::from_rgb(220, 220, 220)),
                        );
                        ui.add_space(6.0);
                        ui.add_sized(
                            [200.0, 20.0],
                            egui::TextEdit::singleline(&mut sctx.search_query)
                                .hint_text("Search worlds...")
                                .font(egui::TextStyle::Body),
                        );
                    });
                },
            );

            // --- World list ---
            let filtered: Vec<(usize, String, String)> = sctx
                .world_names
                .iter()
                .enumerate()
                .filter(|(_i, name)| {
                    sctx.search_query.is_empty()
                        || name.to_lowercase().contains(&sctx.search_query.to_lowercase())
                })
                .map(|(i, name)| (i, name.clone(), sctx.world_last_played[i].clone()))
                .collect();

            let list_top = avail.y * 0.06 + 75.0;
            // Footer holds 5 button rows (Play/Create/Edit-Delete/Recreate-
            // OpenFolder/Cancel) + the error line; reserving only 110 px for
            // it clipped the last (Cancel) button.
            let total_footer_h = 5.0 * BTN_HEIGHT + 4.0 * BTN_SPACING + 34.0;
            let list_h = (avail.y - list_top - total_footer_h - 20.0).max(40.0f32);
            let list_w = 300.0;

            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2((avail.x - list_w) / 2.0, list_top),
                        egui::vec2(list_w, list_h),
                    )),
                |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            ui.set_min_width(list_w - 8.0);
                            ui.style_mut().spacing.item_spacing = egui::vec2(0.0, 0.0);

                            if filtered.is_empty() {
                                ui.add_space(24.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new("No worlds found")
                                            .size(14.0)
                                            .color(TEXT_DIM),
                                    );
                                });
                            } else {
                                for (i, (idx, name, last_played)) in
                                    filtered.iter().enumerate()
                                {
                                    let is_selected =
                                        sctx.selected_index == Some(*idx);

                                    let desired_size = egui::vec2(list_w - 8.0, 38.0);
                                    let (rect, response) = ui.allocate_exact_size(
                                        desired_size,
                                        egui::Sense::click(),
                                    );

                                    let bg = if is_selected {
                                        ENTRY_SELECTED
                                    } else if response.hovered() {
                                        ENTRY_HOVER
                                    } else {
                                        ENTRY_BG
                                    };

                                    if ui.is_rect_visible(rect) {
                                        ui.painter().rect_filled(rect, 0.0, bg);

                                        // World icon: MC screenshots the world;
                                        // the engine draws a generated colored
                                        // square with the name's initial.
                                        let icon_rect = egui::Rect::from_min_size(
                                            egui::pos2(rect.left() + 6.0, rect.top() + 5.0),
                                            egui::vec2(28.0, 28.0),
                                        );
                                        ui.painter().rect_filled(icon_rect, 2.0, world_icon_color(*idx));
                                        let initial = name
                                            .chars()
                                            .next()
                                            .map(|c| c.to_uppercase().collect::<String>())
                                            .unwrap_or_else(|| "?".to_string());
                                        ui.painter().text(
                                            icon_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            initial,
                                            egui::FontId::proportional(16.0),
                                            Color32::WHITE,
                                        );

                                        // World name
                                        ui.painter().text(
                                            egui::pos2(rect.left() + 42.0, rect.top() + 6.0),
                                            egui::Align2::LEFT_TOP,
                                            name,
                                            egui::FontId::proportional(14.0),
                                            TEXT_WHITE,
                                        );

                                        // Last played
                                        ui.painter().text(
                                            egui::pos2(rect.left() + 42.0, rect.top() + 22.0),
                                            egui::Align2::LEFT_TOP,
                                            last_played,
                                            egui::FontId::proportional(11.0),
                                            Color32::from_rgb(140, 140, 140),
                                        );

                                        // Separator line
                                        if i < filtered.len() - 1 {
                                            ui.painter().hline(
                                                rect.left() + 4.0..=rect.right() - 4.0,
                                                rect.bottom(),
                                                Stroke::new(1.0_f32, SEPARATOR_COLOR),
                                            );
                                        }
                                    }

                                    if response.clicked() {
                                        sctx.selected_index = Some(*idx);
                                    }
                                }
                            }
                        });
                },
            );

            // --- Footer buttons ---
            // Clamp into the window like the title screen: at small logical
            // heights the fixed footer would overflow the bottom edge and clip
            // the last (Cancel) button.
            let footer_y = (list_top + list_h + 8.0)
                .min((avail.y - total_footer_h - 8.0).max(4.0f32));
            let has_selection = sctx.selected_index.is_some();

            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2((avail.x - BTN_WIDTH) / 2.0, footer_y),
                        egui::vec2(BTN_WIDTH, total_footer_h),
                    )),
                |ui| {
                    ui.vertical_centered(|ui| {
                        ui.style_mut().spacing.item_spacing =
                            egui::vec2(0.0, BTN_SPACING);

                        if mc_button(ui, "Play Selected World", has_selection)
                            .clicked()
                        {
                            result.screen = Some(AppScreen::Loading);
                        }
                        if mc_button(ui, "Create New World", true).clicked() {
                            result.screen = Some(AppScreen::CreateWorld);
                        }

                        ui.horizontal(|ui| {
                            ui.style_mut().spacing.item_spacing = egui::vec2(4.0, 0.0);
                            if small_button(ui, "Edit", has_selection, 98.0).clicked() {
                                if let Some(idx) = sctx.selected_index {
                                    sctx.edit_target = Some(idx);
                                    sctx.edit_name =
                                        sctx.world_names.get(idx).cloned().unwrap_or_default();
                                }
                            }
                            if small_button(ui, "Delete", has_selection, 98.0).clicked() {
                                sctx.confirm_delete = sctx.selected_index;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.style_mut().spacing.item_spacing = egui::vec2(4.0, 0.0);
                            if small_button(ui, "Recreate", has_selection, 98.0).clicked() {
                                result.recreate = sctx.selected_index;
                            }
                            if small_button(ui, "Open Folder", has_selection, 98.0).clicked() {
                                result.open_folder = sctx.selected_index;
                            }
                        });

                        if mc_button(ui, "Cancel", true).clicked() {
                            result.screen = Some(AppScreen::Title);
                        }

                        if !sctx.error.is_empty() {
                            ui.label(
                                RichText::new(sctx.error.clone())
                                    .size(11.0)
                                    .color(Color32::from_rgb(255, 100, 100)),
                            );
                        }
                    });
                },
            );

            // --- Rename dialog (MC EditWorldScreen) ---
            if let Some(idx) = sctx.edit_target {
                egui::Window::new("Edit World")
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.label(
                            RichText::new("Rename world")
                                .size(14.0)
                                .color(TEXT_WHITE),
                        );
                        ui.add_sized(
                            [240.0, 20.0],
                            egui::TextEdit::singleline(&mut sctx.edit_name),
                        );
                        ui.horizontal(|ui| {
                            ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 0.0);
                            let new_name = sctx.edit_name.trim().to_string();
                            if mc_button(ui, "Save", !new_name.is_empty()).clicked()
                                && !new_name.is_empty()
                            {
                                result.rename_requested = Some((idx, new_name));
                                sctx.edit_target = None;
                            }
                            if mc_button(ui, "Cancel", true).clicked() {
                                sctx.edit_target = None;
                            }
                        });
                    });
            }

            // --- Delete confirmation dialog (MC ConfirmScreen) ---
            if let Some(idx) = sctx.confirm_delete {
                let name = sctx
                    .world_names
                    .get(idx)
                    .cloned()
                    .unwrap_or_else(|| "this world".to_string());
                egui::Window::new("Delete World")
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "Are you sure you want to delete \"{}\"?\nThis cannot be undone.",
                                name
                            ))
                            .size(13.0)
                            .color(TEXT_WHITE),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 0.0);
                            if mc_button(ui, "Delete World", true).clicked() {
                                result.delete_confirmed = Some(idx);
                                sctx.confirm_delete = None;
                                sctx.selected_index = None;
                            }
                            if mc_button(ui, "Cancel", true).clicked() {
                                sctx.confirm_delete = None;
                            }
                        });
                    });
            }
        });

    result
}

/// Deterministic icon color per world index (placeholder for the MC world
/// screenshot icon).
fn world_icon_color(idx: usize) -> Color32 {
    let palette = [
        Color32::from_rgb(60, 90, 140),
        Color32::from_rgb(90, 120, 60),
        Color32::from_rgb(140, 90, 60),
        Color32::from_rgb(100, 60, 120),
        Color32::from_rgb(60, 120, 120),
        Color32::from_rgb(120, 90, 50),
    ];
    palette[idx % palette.len()]
}

// ── Create World Screen ─────────────────────────────────────────────

/// Tab selection for the create world screen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CreateTab {
    Game,
    World,
}

/// Context for the create world screen.
#[derive(Clone)]
pub struct CreateWorldCtx {
    pub active_tab: CreateTab,
    pub world_name: String,
    pub game_mode: usize,       // 0=Survival, 1=Creative
    pub difficulty: usize,      // 0=Peaceful, 1=Easy, 2=Normal, 3=Hard
    pub allow_commands: bool,
    pub seed: String,
    pub generate_structures: bool,
    pub bonus_chest: bool,
    /// 0 = Default, 1 = Flat (MC superflat). The engine's generator has no
    /// flat option; the choice is stored and applied only if trivial (i.e.
    /// it is exposed here for parity but terrain stays default).
    pub world_type: usize,
    /// Game rule presets applied at world creation (MC
    /// `CreateWorldScreen` → `GameRules`).
    pub keep_inventory: bool,
    pub do_daylight_cycle: bool,
    pub do_mob_spawning: bool,
    pub do_weather_cycle: bool,
}

impl Default for CreateWorldCtx {
    fn default() -> Self {
        Self {
            active_tab: CreateTab::Game,
            world_name: String::from("New World"),
            game_mode: 0,
            difficulty: 2,
            allow_commands: false,
            seed: String::new(),
            generate_structures: true,
            bonus_chest: false,
            world_type: 0,
            keep_inventory: false,
            do_daylight_cycle: true,
            do_mob_spawning: true,
            do_weather_cycle: true,
        }
    }
}

/// Render the world creation screen.
pub fn render_create_world_screen(
    ctx: &egui::Context,
    cctx: &mut CreateWorldCtx,
) -> Option<AppScreen> {
    let mut action = None;

    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();

            // --- Tab bar ---
            let tab_y = avail.y * 0.05;
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2(0.0, tab_y),
                        egui::vec2(avail.x, 32.0),
                    )),
                |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.style_mut().spacing.item_spacing = egui::vec2(0.0, 0.0);

                        // Game tab
                        let game_is_active = cctx.active_tab == CreateTab::Game;
                        {
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(100.0, 24.0),
                                egui::Sense::click(),
                            );
                            let bg = if game_is_active {
                                Color32::from_rgb(60, 60, 60)
                            } else {
                                Color32::from_rgb(40, 40, 40)
                            };
                            let bg = if response.hovered() && !game_is_active {
                                Color32::from_rgb(50, 50, 50)
                            } else {
                                bg
                            };
                            if ui.is_rect_visible(rect) {
                                ui.painter().rect_filled(rect, Rounding::ZERO, bg);
                                // Top-left highlight for active tab
                                if game_is_active {
                                    ui.painter().hline(
                                        rect.left()..=rect.right(),
                                        rect.top(),
                                        Stroke::new(1.0_f32, Color32::from_rgb(120, 120, 120)),
                                    );
                                    ui.painter().vline(
                                        rect.left(),
                                        rect.top()..=rect.bottom(),
                                        Stroke::new(1.0_f32, Color32::from_rgb(120, 120, 120)),
                                    );
                                    ui.painter().vline(
                                        rect.right(),
                                        rect.top()..=rect.bottom(),
                                        Stroke::new(1.0_f32, Color32::from_rgb(30, 30, 30)),
                                    );
                                }
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Game",
                                    egui::FontId::proportional(14.0),
                                    TEXT_WHITE,
                                );
                            }
                            if response.clicked() {
                                cctx.active_tab = CreateTab::Game;
                            }
                        }

                        // World tab
                        let world_is_active = cctx.active_tab == CreateTab::World;
                        {
                            let (rect, response) = ui.allocate_exact_size(
                                egui::vec2(100.0, 24.0),
                                egui::Sense::click(),
                            );
                            let bg = if world_is_active {
                                Color32::from_rgb(60, 60, 60)
                            } else {
                                Color32::from_rgb(40, 40, 40)
                            };
                            let bg = if response.hovered() && !world_is_active {
                                Color32::from_rgb(50, 50, 50)
                            } else {
                                bg
                            };
                            if ui.is_rect_visible(rect) {
                                ui.painter().rect_filled(rect, Rounding::ZERO, bg);
                                if world_is_active {
                                    ui.painter().hline(
                                        rect.left()..=rect.right(),
                                        rect.top(),
                                        Stroke::new(1.0_f32, Color32::from_rgb(120, 120, 120)),
                                    );
                                    ui.painter().vline(
                                        rect.left(),
                                        rect.top()..=rect.bottom(),
                                        Stroke::new(1.0_f32, Color32::from_rgb(120, 120, 120)),
                                    );
                                    ui.painter().vline(
                                        rect.right(),
                                        rect.top()..=rect.bottom(),
                                        Stroke::new(1.0_f32, Color32::from_rgb(30, 30, 30)),
                                    );
                                }
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "World",
                                    egui::FontId::proportional(14.0),
                                    TEXT_WHITE,
                                );
                            }
                            if response.clicked() {
                                cctx.active_tab = CreateTab::World;
                            }
                        }
                    });
                },
            );

            // --- Tab content ---
            let content_y = avail.y * 0.05 + 42.0;
            let content_w = 220.0;

            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2((avail.x - content_w) / 2.0, content_y),
                        egui::vec2(content_w, avail.y - content_y - 60.0),
                    )),
                |ui| match cctx.active_tab {
                    CreateTab::Game => render_game_tab(ui, cctx),
                    CreateTab::World => render_world_tab(ui, cctx),
                },
            );

            // --- Footer buttons ---
            let footer_y = avail.y - 50.0;
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2((avail.x - 420.0) / 2.0, footer_y),
                        egui::vec2(420.0, 40.0),
                    )),
                |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.style_mut().spacing.item_spacing = egui::vec2(8.0, 0.0);
                        if mc_button(
                            ui,
                            "Create New World",
                            !cctx.world_name.is_empty(),
                        )
                        .clicked()
                        {
                            action = Some(AppScreen::Loading);
                        }
                        if mc_button(ui, "Cancel", true).clicked() {
                            action = Some(AppScreen::SelectWorld);
                        }
                    });
                },
            );
        });

    action
}

fn render_game_tab(ui: &mut egui::Ui, cctx: &mut CreateWorldCtx) {
    ui.style_mut().spacing.item_spacing = egui::vec2(0.0, 10.0);

    // World Name
    ui.label(
        RichText::new("World Name")
            .size(13.0)
            .color(TEXT_MUTED),
    );
    ui.add_sized(
        [210.0, 20.0],
        egui::TextEdit::singleline(&mut cctx.world_name),
    );

    // Game Mode
    cctx.game_mode = cycle_button(ui, "Game Mode", cctx.game_mode, &["Survival", "Creative"]);

    // Difficulty
    cctx.difficulty = cycle_button(
        ui,
        "Difficulty",
        cctx.difficulty,
        &["Peaceful", "Easy", "Normal", "Hard"],
    );

    // Allow Commands
    mc_toggle(ui, "Allow Commands", &mut cctx.allow_commands);
}

fn render_world_tab(ui: &mut egui::Ui, cctx: &mut CreateWorldCtx) {
    ui.style_mut().spacing.item_spacing = egui::vec2(0.0, 10.0);

    // Seed
    ui.label(
        RichText::new("Seed for the world generator")
            .size(13.0)
            .color(TEXT_MUTED),
    );
    ui.add_sized(
        [210.0, 20.0],
        egui::TextEdit::singleline(&mut cctx.seed)
            .hint_text("Leave blank for a random seed"),
    );

    // World type (MC `WorldType`): the generator only implements the default
    // overworld; "Flat" is stored for parity (MC superflat preset).
    cctx.world_type = cycle_button(ui, "World Type", cctx.world_type, &["Default", "Flat"]);

    // Generate Structures
    mc_toggle(ui, "Generate Structures", &mut cctx.generate_structures);

    // Bonus Chest
    mc_toggle(ui, "Bonus Chest", &mut cctx.bonus_chest);

    ui.add_space(6.0);
    ui.label(
        RichText::new("Game Rules")
            .size(13.0)
            .color(TEXT_WHITE),
    );
    mc_toggle(ui, "Keep Inventory", &mut cctx.keep_inventory);
    mc_toggle(ui, "Do Daylight Cycle", &mut cctx.do_daylight_cycle);
    mc_toggle(ui, "Do Mob Spawning", &mut cctx.do_mob_spawning);
    mc_toggle(ui, "Do Weather Cycle", &mut cctx.do_weather_cycle);
}

// ── Loading Screen ──────────────────────────────────────────────────

/// Context for the world generation / loading progress screen.
#[derive(Clone)]
pub struct LoadingCtx {
    /// Main title, e.g. "Building terrain".
    pub title: String,
    /// Progress in `0.0..=1.0`.
    pub progress: f32,
    /// Secondary detail line, e.g. "Generating chunk 5 / 9".
    pub detail: String,
}

/// Render the Minecraft-style loading / progress screen.
///
/// Models Minecraft's `ProgressScreen` ("Building terrain… X%") — a dark
/// full-screen overlay with a centered title and a beveled progress bar.
pub fn render_loading_screen(ctx: &egui::Context, lctx: &LoadingCtx) {
    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            let progress = lctx.progress.clamp(0.0, 1.0);

            // --- Title ---
            let title_y = avail.y * 0.38;
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2(0.0, title_y),
                        egui::vec2(avail.x, 24.0),
                    )),
                |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(&lctx.title)
                                .size(18.0)
                                .color(Color32::from_rgb(220, 220, 220)),
                        );
                    });
                },
            );

            // --- Progress bar ---
            let bar_w = 300.0;
            let bar_h = 12.0;
            let bar_y = avail.y * 0.38 + 40.0;
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2((avail.x - bar_w) / 2.0, bar_y),
                        egui::vec2(bar_w, bar_h),
                    )),
                |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(bar_w, bar_h), egui::Sense::hover());
                    if ui.is_rect_visible(rect) {
                        // Track (dark inset background)
                        ui.painter()
                            .rect_filled(rect, Rounding::same(2.0), Color32::from_rgb(10, 10, 10));

                        // Fill (Minecraft green)
                        let fill_w = (bar_w - 2.0) * progress;
                        if fill_w > 0.0 {
                            let fill_rect = egui::Rect::from_min_size(
                                egui::pos2(rect.left() + 1.0, rect.top() + 1.0),
                                egui::vec2(fill_w, bar_h - 2.0),
                            );
                            ui.painter().rect_filled(
                                fill_rect,
                                Rounding::same(1.0),
                                Color32::from_rgb(112, 185, 60),
                            );
                        }

                        // Beveled border (darker bottom-right, lighter top-left)
                        ui.painter().hline(
                            rect.left()..=rect.right(),
                            rect.top(),
                            Stroke::new(1.0_f32, Color32::from_rgb(20, 20, 20)),
                        );
                        ui.painter().vline(
                            rect.left(),
                            rect.top()..=rect.bottom(),
                            Stroke::new(1.0_f32, Color32::from_rgb(20, 20, 20)),
                        );
                        ui.painter().hline(
                            rect.left()..=rect.right(),
                            rect.bottom(),
                            Stroke::new(1.0_f32, Color32::from_rgb(90, 90, 90)),
                        );
                        ui.painter().vline(
                            rect.right(),
                            rect.top()..=rect.bottom(),
                            Stroke::new(1.0_f32, Color32::from_rgb(90, 90, 90)),
                        );
                    }
                },
            );

            // --- Percentage + detail ---
            let text_y = bar_y + bar_h + 12.0;
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2(0.0, text_y),
                        egui::vec2(avail.x, 40.0),
                    )),
                |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(format!("{}%", (progress * 100.0) as u32))
                                .size(14.0)
                                .color(TEXT_WHITE),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(&lctx.detail).size(12.0).color(TEXT_MUTED),
                        );
                    });
                },
            );
        });
}

// ── Pause Screen ────────────────────────────────────────────────────

/// Render the pause menu overlay.
pub fn render_pause_screen(ctx: &egui::Context, can_open_lan: bool) -> Option<AppScreen> {
    let mut action = None;

    egui::CentralPanel::default()
        .frame(Frame {
            fill: Color32::from_rgba_unmultiplied(0, 0, 0, 160),
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();

            let dialog_w = 220.0;
            let dialog_h = (if can_open_lan { 250.0 } else { 220.0f32 })
                .min((avail.y - avail.y * 0.25 - 16.0).max(100.0));

            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2(
                            (avail.x - dialog_w) / 2.0,
                            avail.y * 0.25,
                        ),
                        egui::vec2(dialog_w, dialog_h),
                    )),
                |ui| {
                    Frame::none()
                        .fill(BG_PANEL)
                        .rounding(Rounding::same(4.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 60, 60)))
                        .inner_margin(egui::Margin::same(16.0))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Game Menu")
                                        .size(18.0)
                                        .color(Color32::from_rgb(220, 220, 220)),
                                );
                                ui.add_space(16.0);

                                let sp = 4.0;
                                ui.style_mut().spacing.item_spacing =
                                    egui::vec2(0.0, sp);

                                if mc_button(ui, "Return to Game", true).clicked() {
                                    action = Some(AppScreen::Playing);
                                }

                                if mc_button(ui, "Statistics...", true).clicked() {
                                    action = Some(AppScreen::Stats);
                                }

                                if mc_button(ui, "Options...", true).clicked() {
                                    action = Some(AppScreen::Options);
                                }

                                if can_open_lan
                                    && mc_button(ui, "Open to LAN", true).clicked()
                                {
                                    action = Some(AppScreen::ShareToLan);
                                }

                                if mc_button(ui, "Save and Quit to Title", true)
                                    .clicked()
                                {
                                    action = Some(AppScreen::Title);
                                }
                            });
                        });
                },
            );
        });

    action
}

// ── Share to LAN Screen (Open to LAN) ───────────────────────────────

/// Persistent state for the "Open to LAN" screen (MC `ShareToLanScreen`).
#[derive(Clone)]
pub struct ShareToLanCtx {
    /// Game mode index (0=Survival, 1=Spectator, 2=Creative, 3=Adventure — MC order).
    pub game_mode: usize,
    /// Whether commands are allowed for remote players.
    pub allow_commands: bool,
    /// Port text box contents (empty = pick an available port).
    pub port_text: String,
}

impl Default for ShareToLanCtx {
    fn default() -> Self {
        Self { game_mode: 0, allow_commands: false, port_text: String::new() }
    }
}

/// Result of interacting with the Share to LAN screen.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ShareToLanAction {
    /// Publish the game (port None = pick an available port automatically).
    Start { game_mode: usize, allow_commands: bool, port: Option<u16> },
    /// Return to the pause menu without publishing.
    Cancel,
}

/// Validate the port text: empty → auto (None); otherwise a number in range.
fn parse_lan_port(text: &str) -> Result<Option<u16>, ()> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    match trimmed.parse::<u32>() {
        Ok(p) if (1024..=65535).contains(&p) => Ok(Some(p as u16)),
        _ => Err(()),
    }
}

/// Render the "Open to LAN" configuration screen (MC `ShareToLanScreen`).
pub fn render_share_to_lan_screen(
    ctx: &egui::Context,
    sctx: &mut ShareToLanCtx,
) -> Option<ShareToLanAction> {
    let mut action = None;

    egui::CentralPanel::default()
        .frame(Frame {
            fill: Color32::from_rgba_unmultiplied(0, 0, 0, 180),
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            let dialog_w = 280.0;
            let dialog_h = 240.0f32.min((avail.y - avail.y * 0.25 - 16.0).max(100.0));

            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2((avail.x - dialog_w) / 2.0, avail.y * 0.25),
                        egui::vec2(dialog_w, dialog_h),
                    )),
                |ui| {
                    Frame::none()
                        .fill(BG_PANEL)
                        .rounding(Rounding::same(4.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 60, 60)))
                        .inner_margin(egui::Margin::same(16.0))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("LAN World")
                                        .size(18.0)
                                        .color(Color32::from_rgb(220, 220, 220)),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("Other players on your local network")
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.label(
                                    RichText::new("can join your singleplayer world.")
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.add_space(12.0);

                                ui.style_mut().spacing.item_spacing = egui::vec2(0.0, 8.0);

                                // Game mode (MC cycle order).
                                sctx.game_mode = cycle_button(
                                    ui,
                                    "Game Mode",
                                    sctx.game_mode,
                                    &["Survival", "Spectator", "Creative", "Adventure"],
                                );

                                // Allow commands.
                                mc_toggle(ui, "Allow Commands", &mut sctx.allow_commands);

                                // Port.
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Port").size(13.0).color(TEXT_MUTED),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.add_sized(
                                                [80.0, 20.0],
                                                egui::TextEdit::singleline(&mut sctx.port_text)
                                                    .hint_text("auto"),
                                            );
                                        },
                                    );
                                });

                                let port = parse_lan_port(&sctx.port_text);
                                if port.is_err() {
                                    ui.label(
                                        RichText::new("Invalid port (1024-65535)")
                                            .size(11.0)
                                            .color(Color32::from_rgb(255, 100, 100)),
                                    );
                                }

                                ui.add_space(10.0);

                                if mc_button(ui, "Start LAN World", port.is_ok()).clicked()
                                    && port.is_ok()
                                {
                                    action = Some(ShareToLanAction::Start {
                                        game_mode: sctx.game_mode,
                                        allow_commands: sctx.allow_commands,
                                        port: port.unwrap(),
                                    });
                                }
                                if mc_button(ui, "Cancel", true).clicked() {
                                    action = Some(ShareToLanAction::Cancel);
                                }
                            });
                        });
                },
            );
        });

    action
}

// ── Game Mode Switcher Screen (F3+F4) ───────────────────────────────

/// Game mode switcher context.
#[derive(Clone, Copy, Default)]
pub struct GameModeSwitcherCtx {
    /// Currently selected game mode index (0=Creative, 1=Survival, 2=Adventure, 3=Spectator).
    pub selected: usize,
}

/// Render the game mode switcher screen (MC's GameModeSwitcherScreen).
pub fn render_game_mode_switcher(
    ctx: &egui::Context,
    gctx: &mut GameModeSwitcherCtx,
    current_mode: usize,
) -> Option<(AppScreen, Option<usize>)> {
    let action = None;

    egui::CentralPanel::default()
        .frame(Frame {
            fill: Color32::from_rgba_unmultiplied(0, 0, 0, 180),
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();

            let dialog_w = 280.0;
            let dialog_h = 140.0f32.min((avail.y - avail.y * 0.30 - 16.0).max(80.0));

            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(egui::Rect::from_min_size(
                        egui::pos2(
                            (avail.x - dialog_w) / 2.0,
                            avail.y * 0.30,
                        ),
                        egui::vec2(dialog_w, dialog_h),
                    )),
                |ui| {
                    Frame::none()
                        .fill(BG_PANEL)
                        .rounding(Rounding::same(4.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 60, 60)))
                        .inner_margin(egui::Margin::same(16.0))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("Select Game Mode")
                                        .size(16.0)
                                        .color(Color32::from_rgb(220, 220, 220)),
                                );
                                ui.add_space(12.0);

                                let modes = ["Creative", "Survival", "Adventure", "Spectator"];
                                let mode_colors = [
                                    Color32::from_rgb(112, 185, 60),  // Creative - green
                                    Color32::from_rgb(200, 80, 80),   // Survival - red
                                    Color32::from_rgb(80, 160, 200),  // Adventure - blue
                                    Color32::from_rgb(160, 100, 200), // Spectator - purple
                                ];

                                ui.horizontal(|ui| {
                                    ui.style_mut().spacing.item_spacing = egui::vec2(8.0, 0.0);

                                    for (i, mode) in modes.iter().enumerate() {
                                        let is_selected = gctx.selected == i;
                                        let is_current = current_mode == i;

                                        let (rect, response) = ui.allocate_exact_size(
                                            egui::vec2(56.0, 56.0),
                                            egui::Sense::click(),
                                        );

                                        if response.clicked() {
                                            gctx.selected = i;
                                        }

                                        if ui.is_rect_visible(rect) {
                                            let bg = if is_selected {
                                                mode_colors[i]
                                            } else if response.hovered() {
                                                Color32::from_rgb(60, 60, 60)
                                            } else {
                                                Color32::from_rgb(40, 40, 40)
                                            };

                                            ui.painter().rect_filled(
                                                rect,
                                                Rounding::same(4.0),
                                                bg,
                                            );

                                            // Border for current mode
                                            if is_current {
                                                ui.painter().rect_stroke(
                                                    rect,
                                                    Rounding::same(4.0),
                                                    Stroke::new(2.0, Color32::WHITE),
                                                );
                                            }

                                            // Mode icon (simple colored square)
                                            let icon_size = 24.0;
                                            let icon_rect = egui::Rect::from_center_size(
                                                rect.center() - egui::vec2(0.0, 6.0),
                                                egui::vec2(icon_size, icon_size),
                                            );
                                            ui.painter().rect_filled(
                                                icon_rect,
                                                Rounding::same(2.0),
                                                if is_selected { Color32::WHITE } else { mode_colors[i] },
                                            );

                                            // Mode name
                                            ui.painter().text(
                                                egui::pos2(rect.center().x, rect.bottom() - 8.0),
                                                egui::Align2::CENTER_CENTER,
                                                *mode,
                                                egui::FontId::proportional(10.0),
                                                TEXT_WHITE,
                                            );
                                        }
                                    }
                                });

                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Press F4 to cycle, release F3 to confirm")
                                        .size(11.0)
                                        .color(TEXT_DIM),
                                );
                            });
                        });
                },
            );
        });

    action
}

// ── Options Screen (MC's OptionsScreen + sub-screens) ───────────────

/// Width of a small option button (MC `OptionsList`: 150px).
const OPT_SMALL_W: f32 = 150.0;
/// Width of a big option button / full row (MC `OptionsList.getRowWidth()`: 310px).
const OPT_BIG_W: f32 = 310.0;
/// Height of an option button (MC: 20px).
const OPT_H: f32 = 20.0;
/// Horizontal gap between the two small buttons in a row (MC: 160 - 150 = 10px).
const OPT_COL_GAP: f32 = 10.0;
/// Vertical gap between option rows (MC item height 25 - 20 = 5px).
const OPT_ROW_GAP: f32 = 5.0;

/// Options sub-page — mirrors MC's `OptionsScreen` → `OptionsSubScreen` hierarchy.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum OptionsPage {
    /// Main options menu (MC's `OptionsScreen`).
    #[default]
    Main,
    /// MC's `VideoSettingsScreen`.
    VideoSettings,
    /// MC's `ControlsScreen`.
    Controls,
    /// MC's `KeyBindsScreen`.
    KeyBinds,
    /// MC's `MouseSettingsScreen`.
    MouseSettings,
    /// MC's `SoundOptionsScreen`.
    Sounds,
    /// MC's `SkinCustomizationScreen`.
    SkinCustomization,
    /// MC's `ChatOptionsScreen`.
    Chat,
    /// MC's `AccessibilityOptionsScreen`.
    Accessibility,
    /// MC's `ResourcePackListScreen` (subset — ordering only).
    ResourcePacks,
    /// MC's Telemetry consent + event list page (Options → Telemetry Data...).
    Telemetry,
}

/// One saved multiplayer server (MC `ServerData` subset) — persisted to
/// `<game_dir>/servers.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedServer {
    pub name: String,
    pub address: String,
}

/// Options screen context.
#[derive(Clone)]
pub struct OptionsCtx {
    pub page: OptionsPage,
    pub return_screen: AppScreen,
    /// The key mapping awaiting a new binding (MC's `KeyBindsScreen.selectedKey`).
    pub rebinding: Option<crate::keybinds::GameKey>,
    /// MC telemetry opt-in (mirrors the "Telemetry Data..." options entry);
    /// the game applies it to the `Telemetry` recorder.
    pub telemetry_enabled: bool,
    /// Resource pack stack (MC `ResourcePackList` — ordered pack ids). The
    /// engine ships a single "vanilla" pack; the list is persisted to
    /// `<game_dir>/resourcepacks.json`.
    pub pack_list: Vec<String>,
    /// Whether `pack_list` was loaded from disk yet (lazy load).
    pub pack_loaded: bool,
    /// MC `ServerResourcePackManager` prompt — set when the server pushes a
    /// pack; Accept/Decline are UI-only (the engine has no server-pack flow).
    pub pending_server_pack: Option<String>,
    /// Recorded telemetry events for the Telemetry page table (populated by
    /// the routing pass from `Telemetry::events_snapshot()`).
    pub telemetry_events: Vec<crate::telemetry::TelemetryEvent>,
}

impl Default for OptionsCtx {
    fn default() -> Self {
        Self {
            page: OptionsPage::Main,
            return_screen: AppScreen::Paused,
            rebinding: None,
            telemetry_enabled: true,
            pack_list: Vec::new(),
            pack_loaded: false,
            pending_server_pack: None,
            telemetry_events: Vec::new(),
        }
    }
}

// ── Option widget helpers (MC-style "Label: Value" buttons/sliders) ──

/// Draw a beveled border (lighter top-left, darker bottom-right).
fn mc_bevel(painter: &egui::Painter, rect: egui::Rect, hovered: bool) {
    let hl = if hovered {
        Color32::from_rgb(160, 160, 160)
    } else {
        Color32::from_rgb(120, 120, 120)
    };
    let sh = if hovered {
        Color32::from_rgb(30, 30, 30)
    } else {
        Color32::from_rgb(20, 20, 20)
    };
    painter.hline(rect.left()..=rect.right(), rect.top(), Stroke::new(1.0_f32, hl));
    painter.vline(rect.left(), rect.top()..=rect.bottom(), Stroke::new(1.0_f32, hl));
    painter.hline(rect.left()..=rect.right(), rect.bottom(), Stroke::new(1.0_f32, sh));
    painter.vline(rect.right(), rect.top()..=rect.bottom(), Stroke::new(1.0_f32, sh));
}

/// MC-style option button showing "Label: Value". Click to cycle.
fn opt_button(ui: &mut egui::Ui, text: &str, enabled: bool, width: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, OPT_H), egui::Sense::click());
    let hovered = response.hovered() && enabled;
    if ui.is_rect_visible(rect) {
        let fill = if !enabled {
            BTN_DISABLED
        } else if hovered {
            BTN_HOVER
        } else {
            BTN_NORMAL
        };
        let text_color = if enabled { TEXT_WHITE } else { TEXT_DISABLED };
        ui.painter().rect_filled(rect, Rounding::same(2.0), fill);
        mc_bevel(ui.painter(), rect, hovered);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(11.0),
            text_color,
        );
    }
    response
}

/// MC-style option slider with "Label: Value" text rendered on the bar.
fn opt_slider_f32(
    ui: &mut egui::Ui,
    label: &str,
    value_text: &str,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    width: f32,
) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, OPT_H), egui::Sense::click_and_drag());
    if response.dragged() || response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            let mut v = min + t * (max - min);
            if step > 0.0 {
                v = ((v - min) / step).round() * step + min;
            }
            *value = v.clamp(min, max);
        }
    }
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let base = if hovered { BTN_HOVER } else { BTN_NORMAL };
        ui.painter().rect_filled(rect, Rounding::same(2.0), base);
        let t = ((*value - min) / (max - min)).clamp(0.0, 1.0);
        let fw = (rect.width() - 2.0) * t;
        if fw > 1.0 {
            let fill_rect = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 1.0, rect.top() + 1.0),
                egui::vec2(fw, rect.height() - 2.0),
            );
            ui.painter()
                .rect_filled(fill_rect, Rounding::same(1.0), Color32::from_rgb(96, 96, 96));
        }
        mc_bevel(ui.painter(), rect, hovered);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("{}: {}", label, value_text),
            egui::FontId::proportional(11.0),
            TEXT_WHITE,
        );
    }
}

/// Integer-snapping slider variant.
fn opt_slider_u32(
    ui: &mut egui::Ui,
    label: &str,
    value_text: &str,
    value: &mut u32,
    min: u32,
    max: u32,
    width: f32,
) {
    let mut v = *value as f32;
    opt_slider_f32(ui, label, value_text, &mut v, min as f32, max as f32, 1.0, width);
    *value = v.round() as u32;
}

/// MC-style ON/OFF toggle button ("Label: ON" / "Label: OFF").
fn opt_toggle(ui: &mut egui::Ui, label: &str, value: &mut bool, width: f32) {
    let text = format!("{}: {}", label, if *value { "ON" } else { "OFF" });
    if opt_button(ui, &text, true, width).clicked() {
        *value = !*value;
    }
}

/// A row holding up to two small (150px) option widgets.
fn opt_row(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(OPT_COL_GAP, 0.0);
        content(ui);
    });
}

/// Section header (MC `OptionsList.addHeader`).
fn opt_header(ui: &mut egui::Ui, text: &str, first: bool) {
    if !first {
        ui.add_space(13.0);
    }
    ui.label(RichText::new(text).size(13.0).color(TEXT_WHITE));
    ui.add_space(2.0);
}

// ── Option value label helpers (mirror MC's OptionInstance captions) ──

fn fov_label(fov: f32) -> String {
    match fov.round() as i32 {
        70 => "Normal".to_string(),
        110 => "Quake Pro".to_string(),
        v => format!("{}", v),
    }
}

fn framerate_label(v: u32) -> String {
    if v >= 260 {
        "Unlimited".to_string()
    } else {
        format!("{} fps", v)
    }
}

fn gamma_label(g: f32) -> String {
    match (g * 100.0).round() as i32 {
        0 => "Moody".to_string(),
        50 => "Default".to_string(),
        100 => "Bright".to_string(),
        p => format!("{}%", p),
    }
}

fn gui_scale_label(v: u32) -> String {
    if v == 0 {
        "Auto".to_string()
    } else {
        format!("{}", v)
    }
}

fn biome_blend_label(v: u32) -> String {
    let n = 2 * v + 1;
    format!("{}x{}", n, n)
}

fn percent_label(v: f32) -> String {
    format!("{}%", (v * 100.0).round() as i32)
}

fn percent_or_off(v: f32) -> String {
    if v <= 0.0 {
        "OFF".to_string()
    } else {
        percent_label(v)
    }
}

fn sensitivity_label(v: f32) -> String {
    if v <= 0.0 {
        "*yawn*".to_string()
    } else if v >= 1.0 {
        "HYPERSPEED!!!".to_string()
    } else {
        format!("{}%", (v * 200.0).round() as i32)
    }
}

fn mipmap_label(v: u32) -> String {
    if v == 0 {
        "OFF".to_string()
    } else {
        format!("{}", v)
    }
}

fn anisotropy_label(v: u32) -> String {
    format!("{}x", 1u32 << v)
}

fn chunk_fade_label(v: f32) -> String {
    if v <= 0.0 {
        "None".to_string()
    } else {
        format!("{:.2}s", v)
    }
}

fn chat_delay_label(v: f32) -> String {
    if v <= 0.0 {
        "None".to_string()
    } else {
        format!("{:.1}s", v)
    }
}

fn int_or_off(v: u32) -> String {
    if v == 0 {
        "OFF".to_string()
    } else {
        format!("{}", v)
    }
}

/// Render the options screen (dispatches to the active sub-page).
pub fn render_options_screen(
    ctx: &egui::Context,
    octx: &mut OptionsCtx,
    opts: &mut crate::options::Options,
) -> Option<AppScreen> {
    let mut action = None;

    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            match octx.page {
                OptionsPage::Main => {
                    action = render_options_main(ui, avail, octx, opts);
                }
                OptionsPage::VideoSettings => {
                    options_sub_screen(ui, avail, "Video Settings", octx, opts, render_video_settings);
                }
                OptionsPage::Controls => {
                    options_sub_screen(ui, avail, "Controls", octx, opts, render_controls_settings);
                }
                OptionsPage::KeyBinds => {
                    render_key_binds_screen(ui, avail, octx, opts);
                }
                OptionsPage::MouseSettings => {
                    options_sub_screen(ui, avail, "Mouse Settings", octx, opts, render_mouse_settings);
                }
                OptionsPage::Sounds => {
                    options_sub_screen(ui, avail, "Music & Sound Options", octx, opts, render_sound_options);
                }
                OptionsPage::SkinCustomization => {
                    options_sub_screen(ui, avail, "Skin Customization", octx, opts, render_skin_customization);
                }
                OptionsPage::Chat => {
                    options_sub_screen(ui, avail, "Chat Settings", octx, opts, render_chat_options);
                }
                OptionsPage::Accessibility => {
                    options_sub_screen(ui, avail, "Accessibility Settings", octx, opts, render_accessibility_settings);
                }
                OptionsPage::ResourcePacks => {
                    render_resource_packs_screen(ui, avail, octx);
                }
                OptionsPage::Telemetry => {
                    options_sub_screen(
                        ui,
                        avail,
                        "Telemetry Data",
                        octx,
                        opts,
                        render_telemetry_page,
                    );
                }
            }
        });

    action
}

/// Shared frame for MC's `OptionsSubScreen`: title header, scrollable 310px
/// options column, and a footer "Done" button that returns to the main menu.
fn options_sub_screen(
    ui: &mut egui::Ui,
    avail: egui::Vec2,
    title: &str,
    octx: &mut OptionsCtx,
    opts: &mut crate::options::Options,
    content: fn(&mut egui::Ui, &mut OptionsCtx, &mut crate::options::Options),
) {
    // --- Title ---
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2(0.0, 8.0),
                egui::vec2(avail.x, 24.0),
            )),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(title)
                        .size(20.0)
                        .color(Color32::from_rgb(220, 220, 220)),
                );
            });
        },
    );

    // --- Scrollable options column (MC OptionsList: 310px wide) ---
    let content_y = 40.0;
    let content_h = (avail.y - content_y - 40.0).max(40.0);
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2((avail.x - OPT_BIG_W) / 2.0, content_y),
                egui::vec2(OPT_BIG_W, content_h),
            )),
        |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    ui.set_min_width(OPT_BIG_W);
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, OPT_ROW_GAP);
                    content(ui, octx, opts);
                });
        },
    );

    // --- Done button (returns to the main options menu) ---
    let footer_y = avail.y - 28.0;
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2((avail.x - BTN_WIDTH) / 2.0, footer_y),
                egui::vec2(BTN_WIDTH, 24.0),
            )),
        |ui| {
            ui.vertical_centered(|ui| {
                if mc_button(ui, "Done", true).clicked() {
                    octx.page = OptionsPage::Main;
                }
            });
        },
    );
}

/// MC's `OptionsScreen`: FOV + Online header row, a 2-column grid of
/// sub-screen buttons, and a footer "Done" button.
fn render_options_main(
    ui: &mut egui::Ui,
    avail: egui::Vec2,
    octx: &mut OptionsCtx,
    opts: &mut crate::options::Options,
) -> Option<AppScreen> {
    let mut action = None;

    // --- Title ---
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2(0.0, 8.0),
                egui::vec2(avail.x, 24.0),
            )),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Options")
                        .size(20.0)
                        .color(Color32::from_rgb(220, 220, 220)),
                );
            });
        },
    );

    // --- Header row: FOV slider + Online button (MC spacing 8) ---
    let header_w = OPT_SMALL_W * 2.0 + 8.0;
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2((avail.x - header_w) / 2.0, 40.0),
                egui::vec2(header_w, OPT_H),
            )),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                opt_slider_f32(
                    ui,
                    "FOV",
                    &fov_label(opts.fov),
                    &mut opts.fov,
                    30.0,
                    110.0,
                    1.0,
                    OPT_SMALL_W,
                );
                opt_button(ui, "Online...", false, OPT_SMALL_W);
            });
        },
    );

    // --- 2-column grid of sub-screen buttons (MC GridLayout) ---
    let grid_w = OPT_SMALL_W * 2.0 + 8.0;
    let grid_y = 72.0;
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2((avail.x - grid_w) / 2.0, grid_y),
                egui::vec2(grid_w, avail.y - grid_y - 40.0),
            )),
        |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);

                // (label, target page, enabled)
                let rows: [[(&str, Option<OptionsPage>, bool); 2]; 5] = [
                    [
                        ("Skin Customization...", Some(OptionsPage::SkinCustomization), true),
                        ("Music & Sounds...", Some(OptionsPage::Sounds), true),
                    ],
                    [
                        ("Video Settings...", Some(OptionsPage::VideoSettings), true),
                        ("Controls...", Some(OptionsPage::Controls), true),
                    ],
                    [
                        ("Language...", None, false),
                        ("Chat Settings...", Some(OptionsPage::Chat), true),
                    ],
                    [
                        ("Resource Packs...", Some(OptionsPage::ResourcePacks), true),
                        ("Accessibility...", Some(OptionsPage::Accessibility), true),
                    ],
                    [
                        ("Telemetry Data...", Some(OptionsPage::Telemetry), true),
                        ("Language...", None, false),
                    ],
                ];

                for row in rows {
                    ui.horizontal(|ui| {
                        for (label, target, enabled) in row {
                            if opt_button(ui, label, enabled, OPT_SMALL_W).clicked() {
                                if let Some(page) = target {
                                    octx.page = page;
                                }
                            }
                        }
                    });
                }

                // MC's telemetry consent entry: "Telemetry Data..." toggles
                // the opt-in (MC opens a consent screen; the engine has no
                // network, so the toggle is the whole UI).
                ui.horizontal(|ui| {
                    opt_toggle(ui, "Telemetry", &mut octx.telemetry_enabled, OPT_SMALL_W);
                    opt_button(ui, "", false, OPT_SMALL_W);
                });
            });
        },
    );

    // --- Done button (returns to the previous screen) ---
    let footer_y = avail.y - 28.0;
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2((avail.x - BTN_WIDTH) / 2.0, footer_y),
                egui::vec2(BTN_WIDTH, 24.0),
            )),
        |ui| {
            ui.vertical_centered(|ui| {
                if mc_button(ui, "Done", true).clicked() {
                    action = Some(octx.return_screen);
                }
            });
        },
    );

    action
}

// ── Video Settings (MC's VideoSettingsScreen) ───────────────────────

fn render_video_settings(ui: &mut egui::Ui, _octx: &mut OptionsCtx, opts: &mut crate::options::Options) {
    // ── Display ──
    opt_header(ui, "Display", true);
    opt_button(ui, "Fullscreen Resolution: Unavailable", false, OPT_BIG_W);
    opt_row(ui, |ui| {
        opt_slider_u32(ui, "Max Framerate", &framerate_label(opts.framerate_limit), &mut opts.framerate_limit, 10, 260, OPT_SMALL_W);
        opt_toggle(ui, "VSync", &mut opts.vsync, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        if opt_button(ui, &format!("Reduce FPS when: {}", opts.inactivity_fps_limit.name()), true, OPT_SMALL_W).clicked() {
            opts.inactivity_fps_limit = opts.inactivity_fps_limit.next();
        }
        opt_slider_u32(ui, "GUI Scale", &gui_scale_label(opts.gui_scale), &mut opts.gui_scale, 0, 4, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Fullscreen", &mut opts.fullscreen, OPT_SMALL_W);
        opt_slider_f32(ui, "Brightness", &gamma_label(opts.gamma), &mut opts.gamma, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });

    // ── Quality & Performance ──
    opt_header(ui, "Quality & Performance", false);
    if opt_button(ui, &format!("Graphics: {}", opts.graphics.name()), true, OPT_BIG_W).clicked() {
        opts.graphics = opts.graphics.next();
    }
    opt_row(ui, |ui| {
        opt_slider_u32(ui, "Biome Blend", &biome_blend_label(opts.biome_blend), &mut opts.biome_blend, 0, 7, OPT_SMALL_W);
        opt_slider_u32(ui, "Render Distance", &format!("{} chunks", opts.render_distance), &mut opts.render_distance, 2, 32, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        if opt_button(ui, &format!("Chunk Builder: {}", opts.prioritize_chunk_updates.name()), true, OPT_SMALL_W).clicked() {
            opts.prioritize_chunk_updates = opts.prioritize_chunk_updates.next();
        }
        opt_slider_u32(ui, "Simulation Distance", &format!("{} chunks", opts.simulation_distance), &mut opts.simulation_distance, 5, 32, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Smooth Lighting", &mut opts.ambient_occlusion, OPT_SMALL_W);
        if opt_button(ui, &format!("Clouds: {}", opts.clouds.name()), true, OPT_SMALL_W).clicked() {
            opts.clouds = opts.clouds.next();
        }
    });
    opt_row(ui, |ui| {
        if opt_button(ui, &format!("Particles: {}", opts.particles.name()), true, OPT_SMALL_W).clicked() {
            opts.particles = opts.particles.next();
        }
        opt_slider_u32(ui, "Mipmap Levels", &mipmap_label(opts.mipmap_levels), &mut opts.mipmap_levels, 0, 4, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Entity Shadows", &mut opts.entity_shadows, OPT_SMALL_W);
        opt_slider_f32(ui, "Entity Distance", &percent_label(opts.entity_distance), &mut opts.entity_distance, 0.5, 5.0, 0.25, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_u32(ui, "Menu Background Blur", &int_or_off(opts.menu_background_blurriness), &mut opts.menu_background_blurriness, 0, 10, OPT_SMALL_W);
        opt_slider_u32(ui, "Cloud Distance", &format!("{} Chunks", opts.cloud_range), &mut opts.cloud_range, 2, 128, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "See-Through Leaves", &mut opts.cutout_leaves, OPT_SMALL_W);
        opt_toggle(ui, "Improved Transparency", &mut opts.improved_transparency, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        if opt_button(ui, &format!("Texture Filtering: {}", opts.texture_filtering.name()), true, OPT_SMALL_W).clicked() {
            opts.texture_filtering = opts.texture_filtering.next();
        }
        opt_slider_u32(ui, "Anisotropic Filtering", &anisotropy_label(opts.max_anisotropy), &mut opts.max_anisotropy, 1, 3, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_u32(ui, "Weather Effect Radius", &format!("{} Blocks", opts.weather_radius), &mut opts.weather_radius, 3, 10, OPT_SMALL_W);
    });

    // ── Preferences ──
    opt_header(ui, "Preferences", false);
    opt_row(ui, |ui| {
        opt_toggle(ui, "Autosave Indicator", &mut opts.show_autosave_indicator, OPT_SMALL_W);
        opt_toggle(ui, "Show Vignette", &mut opts.vignette, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        if opt_button(ui, &format!("Attack Indicator: {}", opts.attack_indicator.name()), true, OPT_SMALL_W).clicked() {
            opts.attack_indicator = opts.attack_indicator.next();
        }
        opt_slider_f32(ui, "Chunk Fade Time", &chunk_fade_label(opts.chunk_fade_time), &mut opts.chunk_fade_time, 0.0, 2.0, 0.05, OPT_SMALL_W);
    });
}

// ── Controls (MC's ControlsScreen) ──────────────────────────────────

fn render_controls_settings(ui: &mut egui::Ui, octx: &mut OptionsCtx, opts: &mut crate::options::Options) {
    opt_row(ui, |ui| {
        if opt_button(ui, "Mouse Settings...", true, OPT_SMALL_W).clicked() {
            octx.page = OptionsPage::MouseSettings;
        }
        if opt_button(ui, "Key Binds...", true, OPT_SMALL_W).clicked() {
            octx.page = OptionsPage::KeyBinds;
        }
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Sneak", &mut opts.toggle_crouch, OPT_SMALL_W);
        opt_toggle(ui, "Sprint", &mut opts.toggle_sprint, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Attack", &mut opts.toggle_attack, OPT_SMALL_W);
        opt_toggle(ui, "Use", &mut opts.toggle_use, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Auto-Jump", &mut opts.auto_jump, OPT_SMALL_W);
        opt_slider_u32(ui, "Sprint Window", &int_or_off(opts.sprint_window), &mut opts.sprint_window, 0, 10, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Operator Items Tab", &mut opts.operator_items_tab, OPT_SMALL_W);
    });
}

// ── Key Binds (MC's KeyBindsScreen + KeyBindsList) ──────────────────

/// Width of the key binds list column (MC's `KeyBindsList.getRowWidth` = 340).
const KEYBIND_LIST_W: f32 = 340.0;
/// Width of the "change key" button (MC's changeButton = 75px).
const KEYBIND_CHANGE_W: f32 = 75.0;
/// Width of the per-row "Reset" button (MC's resetButton = 50px).
const KEYBIND_RESET_W: f32 = 50.0;

/// The mouse button pressed this frame, if any (egui `PointerButton` → winit
/// `MouseButton`). Used for mouse rebinding on the Key Binds screen.
fn pressed_mouse_button(ctx: &egui::Context) -> Option<winit::event::MouseButton> {
    use winit::event::MouseButton;
    ctx.input(|i| {
        if i.pointer.button_pressed(egui::PointerButton::Primary) {
            Some(MouseButton::Left)
        } else if i.pointer.button_pressed(egui::PointerButton::Secondary) {
            Some(MouseButton::Right)
        } else if i.pointer.button_pressed(egui::PointerButton::Middle) {
            Some(MouseButton::Middle)
        } else if i.pointer.button_pressed(egui::PointerButton::Extra1) {
            Some(MouseButton::Back)
        } else if i.pointer.button_pressed(egui::PointerButton::Extra2) {
            Some(MouseButton::Forward)
        } else {
            None
        }
    })
}

/// MC's `KeyBindsScreen`: a scrollable list of key mappings grouped by
/// category, with a "Reset All" + "Done" footer.
fn render_key_binds_screen(
    ui: &mut egui::Ui,
    avail: egui::Vec2,
    octx: &mut OptionsCtx,
    opts: &mut crate::options::Options,
) {
    // MC's `KeyBindsScreen.mouseClicked`: while a mapping is selected, the next
    // mouse press binds it. egui consumes mouse events on this screen, so the
    // press is detected here rather than in game.rs's `handle_mouse_button`.
    // The click that starts rebinding is ignored: `rebinding` is still `None`
    // at this point in that frame (the button's `clicked()` sets it later).
    if let Some(gk) = octx.rebinding {
        if let Some(button) = pressed_mouse_button(ui.ctx()) {
            opts.key_bindings.set(gk, crate::keybinds::BoundKey::Mouse(button));
            octx.rebinding = None;
            opts.save(&crate::world::game_dir());
        }
    }

    // --- Title (controls.keybinds.title = "Key Binds") ---
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2(0.0, 8.0),
                egui::vec2(avail.x, 24.0),
            )),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Key Binds")
                        .size(20.0)
                        .color(Color32::from_rgb(220, 220, 220)),
                );
            });
        },
    );

    // --- Scrollable list of bindings ---
    let content_y = 40.0;
    let content_h = (avail.y - content_y - 40.0).max(40.0);
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2((avail.x - KEYBIND_LIST_W) / 2.0, content_y),
                egui::vec2(KEYBIND_LIST_W, content_h),
            )),
        |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    ui.set_min_width(KEYBIND_LIST_W);
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 2.0);
                    render_key_binds_list(ui, octx, opts);
                });
        },
    );

    // --- Footer: Reset All + Done (MC's KeyBindsScreen.addFooter) ---
    let footer_y = avail.y - 28.0;
    let total_w = BTN_WIDTH * 2.0 + 8.0;
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2((avail.x - total_w) / 2.0, footer_y),
                egui::vec2(total_w, 24.0),
            )),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                let reset_enabled = opts.key_bindings.any_non_default();
                if mc_button(ui, "Reset All", reset_enabled).clicked() && reset_enabled {
                    opts.key_bindings.reset_all();
                    octx.rebinding = None;
                }
                if mc_button(ui, "Done", true).clicked() {
                    octx.rebinding = None;
                    octx.page = OptionsPage::Controls;
                }
            });
        },
    );
}

/// MC's `KeyBindsList`: category headers interleaved with key entries, sorted
/// by MC's `KeyMapping.compareTo` (category, order, name).
fn render_key_binds_list(
    ui: &mut egui::Ui,
    octx: &mut OptionsCtx,
    opts: &mut crate::options::Options,
) {
    use crate::keybinds::{Category, GameKey};

    let sorted = GameKey::sorted();
    let mut prev_category: Option<Category> = None;

    for gk in sorted {
        let category = gk.category();
        if prev_category != Some(category) {
            prev_category = Some(category);
            // Category header (MC's CategoryEntry), centered.
            ui.add_space(6.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(category.label())
                        .size(12.0)
                        .color(Color32::from_rgb(255, 255, 80)),
                );
            });
        }
        render_key_entry(ui, octx, opts, gk);
    }
}

/// MC's `KeyBindsList.KeyEntry`: name label, a change button showing the
/// current binding, and a per-row reset button.
fn render_key_entry(
    ui: &mut egui::Ui,
    octx: &mut OptionsCtx,
    opts: &mut crate::options::Options,
    gk: crate::keybinds::GameKey,
) {
    let bound = opts.key_bindings.get(gk);
    let is_selected = octx.rebinding == Some(gk);
    let conflicts = opts.key_bindings.conflicts(gk);
    let has_collision = !conflicts.is_empty();

    // Button label: "> key <" when selected, "[ key ]" on conflict, else "key".
    let key_text = bound.display_name();
    let label = if is_selected {
        format!("> {} <", key_text)
    } else if has_collision {
        format!("[ {} ]", key_text)
    } else {
        key_text
    };
    let label_color = if is_selected || has_collision {
        Color32::from_rgb(255, 255, 80) // yellow (ChatFormatting.YELLOW)
    } else {
        TEXT_WHITE
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);

        // Name label (left-aligned, fixed width so buttons line up).
        let name_w = KEYBIND_LIST_W - KEYBIND_CHANGE_W - KEYBIND_RESET_W - 5.0 * 2.0 - 12.0;
        ui.allocate_ui_with_layout(
            egui::vec2(name_w, OPT_H),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(RichText::new(gk.label()).size(11.0).color(TEXT_WHITE));
            },
        );

        // Change button (MC's changeButton, 75px).
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(KEYBIND_CHANGE_W, OPT_H),
            egui::Sense::click(),
        );
        let hovered = response.hovered();
        if ui.is_rect_visible(rect) {
            let base = if hovered { BTN_HOVER } else { BTN_NORMAL };
            ui.painter().rect_filled(rect, Rounding::same(2.0), base);
            mc_bevel(ui.painter(), rect, hovered);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                &label,
                egui::FontId::proportional(10.0),
                label_color,
            );
            // Red collision marker bar (MC's hasCollision fill, color -256 = 0xFFFFFF00 → red).
            if has_collision {
                let mx = rect.left() - 6.0;
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(egui::pos2(mx, rect.top() - 1.0), egui::vec2(3.0, rect.height() + 1.0)),
                    Rounding::ZERO,
                    Color32::from_rgb(255, 80, 80),
                );
            }
        }
        if response.clicked() {
            octx.rebinding = Some(gk);
        }

        // Per-row Reset button (MC's resetButton, 50px; active when non-default).
        let reset_enabled = !opts.key_bindings.is_default(gk);
        if small_button(ui, "Reset", reset_enabled, KEYBIND_RESET_W).clicked() && reset_enabled {
            opts.key_bindings.reset(gk);
        }
    });
}

// ── Mouse Settings (MC's MouseSettingsScreen) ───────────────────────

fn render_mouse_settings(ui: &mut egui::Ui, _octx: &mut OptionsCtx, opts: &mut crate::options::Options) {
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Sensitivity", &sensitivity_label(opts.sensitivity), &mut opts.sensitivity, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_toggle(ui, "Touchscreen Mode", &mut opts.touchscreen, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Scroll Sensitivity", &format!("{:.2}", opts.mouse_wheel_sensitivity), &mut opts.mouse_wheel_sensitivity, 0.1, 10.0, 0.1, OPT_SMALL_W);
        opt_toggle(ui, "Discrete Scrolling", &mut opts.discrete_mouse_scroll, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Invert Mouse X", &mut opts.invert_x, OPT_SMALL_W);
        opt_toggle(ui, "Invert Mouse Y", &mut opts.invert_y, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Allow Cursor Changes", &mut opts.allow_cursor_changes, OPT_SMALL_W);
        opt_toggle(ui, "Raw Input", &mut opts.raw_mouse_input, OPT_SMALL_W);
    });
    // MC `Options.AUTO_JUMP` — lives under Keyboard Settings in MC; exposed
    // here next to the other movement-adjacent toggles.
    opt_row(ui, |ui| {
        opt_toggle(ui, "Auto-Jump", &mut opts.auto_jump, OPT_SMALL_W);
        opt_button(ui, "", false, OPT_SMALL_W);
    });
}

// ── Music & Sounds (MC's SoundOptionsScreen) ────────────────────────

fn render_sound_options(ui: &mut egui::Ui, _octx: &mut OptionsCtx, opts: &mut crate::options::Options) {
    opt_slider_f32(ui, "Master Volume", &percent_label(opts.volume_master), &mut opts.volume_master, 0.0, 1.0, 0.01, OPT_BIG_W);
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Music", &percent_label(opts.volume_music), &mut opts.volume_music, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Jukebox/Note Blocks", &percent_label(opts.volume_records), &mut opts.volume_records, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Weather", &percent_label(opts.volume_weather), &mut opts.volume_weather, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Blocks", &percent_label(opts.volume_blocks), &mut opts.volume_blocks, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Hostile Mobs", &percent_label(opts.volume_hostile), &mut opts.volume_hostile, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Friendly Mobs", &percent_label(opts.volume_neutral), &mut opts.volume_neutral, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Players", &percent_label(opts.volume_players), &mut opts.volume_players, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Ambient/Environment", &percent_label(opts.volume_ambient), &mut opts.volume_ambient, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Narrator/Voice", &percent_label(opts.volume_voice), &mut opts.volume_voice, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    let device = if opts.sound_device.is_empty() {
        "System Default".to_string()
    } else {
        opts.sound_device.clone()
    };
    opt_button(ui, &format!("Device: {}", device), false, OPT_BIG_W);
    opt_row(ui, |ui| {
        opt_toggle(ui, "Closed Captions", &mut opts.show_subtitles, OPT_SMALL_W);
        opt_toggle(ui, "Directional Audio", &mut opts.directional_audio, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        if opt_button(ui, &format!("Music Frequency: {}", opts.music_frequency.name()), true, OPT_SMALL_W).clicked() {
            opts.music_frequency = opts.music_frequency.next();
        }
        if opt_button(ui, &format!("Music Toast: {}", opts.music_toast.name()), true, OPT_SMALL_W).clicked() {
            opts.music_toast = opts.music_toast.next();
        }
    });
}

// ── Skin Customization (MC's SkinCustomizationScreen) ───────────────

fn render_skin_customization(ui: &mut egui::Ui, _octx: &mut OptionsCtx, opts: &mut crate::options::Options) {
    opt_row(ui, |ui| {
        opt_toggle(ui, "Cape", &mut opts.skin_cape, OPT_SMALL_W);
        opt_toggle(ui, "Jacket", &mut opts.skin_jacket, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Left Sleeve", &mut opts.skin_left_sleeve, OPT_SMALL_W);
        opt_toggle(ui, "Right Sleeve", &mut opts.skin_right_sleeve, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Left Pant Leg", &mut opts.skin_left_pants, OPT_SMALL_W);
        opt_toggle(ui, "Right Pant Leg", &mut opts.skin_right_pants, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Hat", &mut opts.skin_hat, OPT_SMALL_W);
        if opt_button(ui, &format!("Main Hand: {}", opts.main_hand.name()), true, OPT_SMALL_W).clicked() {
            opts.main_hand = opts.main_hand.next();
        }
    });
}

// ── Chat Settings (MC's ChatOptionsScreen) ──────────────────────────

fn render_chat_options(ui: &mut egui::Ui, _octx: &mut OptionsCtx, opts: &mut crate::options::Options) {
    opt_row(ui, |ui| {
        if opt_button(ui, &format!("Chat: {}", opts.chat_visibility.name()), true, OPT_SMALL_W).clicked() {
            opts.chat_visibility = opts.chat_visibility.next();
        }
        opt_toggle(ui, "Colors", &mut opts.chat_colors, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Web Links", &mut opts.chat_links, OPT_SMALL_W);
        opt_toggle(ui, "Prompt on Links", &mut opts.chat_links_prompt, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Chat Text Opacity", &percent_label(opts.chat_opacity), &mut opts.chat_opacity, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Text Background Opacity", &percent_label(opts.text_background_opacity), &mut opts.text_background_opacity, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Chat Text Size", &percent_or_off(opts.chat_scale), &mut opts.chat_scale, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Line Spacing", &percent_label(opts.chat_line_spacing), &mut opts.chat_line_spacing, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Chat Delay", &chat_delay_label(opts.chat_delay), &mut opts.chat_delay, 0.0, 6.0, 0.1, OPT_SMALL_W);
        opt_slider_f32(ui, "Width", &percent_label(opts.chat_width), &mut opts.chat_width, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Focused Height", &percent_label(opts.chat_height_focused), &mut opts.chat_height_focused, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Unfocused Height", &percent_label(opts.chat_height_unfocused), &mut opts.chat_height_unfocused, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        if opt_button(ui, &format!("Narrator: {}", opts.narrator.name()), true, OPT_SMALL_W).clicked() {
            opts.narrator = opts.narrator.next();
        }
        opt_toggle(ui, "Command Suggestions", &mut opts.auto_suggestions, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Hide Matched Names", &mut opts.hide_matched_names, OPT_SMALL_W);
        opt_toggle(ui, "Reduced Debug Info", &mut opts.reduced_debug_info, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Only Show Secure Chat", &mut opts.only_show_secure_chat, OPT_SMALL_W);
        opt_toggle(ui, "Save Unsent Chats", &mut opts.save_chat_drafts, OPT_SMALL_W);
    });
}

// ── Accessibility (MC's AccessibilityOptionsScreen) ─────────────────

fn render_accessibility_settings(ui: &mut egui::Ui, octx: &mut OptionsCtx, opts: &mut crate::options::Options) {
    opt_row(ui, |ui| {
        if opt_button(ui, &format!("Narrator: {}", opts.narrator.name()), true, OPT_SMALL_W).clicked() {
            opts.narrator = opts.narrator.next();
        }
        if opt_button(ui, "Controls...", true, OPT_SMALL_W).clicked() {
            octx.page = OptionsPage::Controls;
        }
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Closed Captions", &mut opts.show_subtitles, OPT_SMALL_W);
        opt_toggle(ui, "High Contrast", &mut opts.high_contrast, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_u32(ui, "Menu Background Blur", &int_or_off(opts.menu_background_blurriness), &mut opts.menu_background_blurriness, 0, 10, OPT_SMALL_W);
        opt_slider_f32(ui, "Text Background Opacity", &percent_label(opts.text_background_opacity), &mut opts.text_background_opacity, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        let label = if opts.background_for_chat_only { "Chat Only" } else { "All" };
        if opt_button(ui, &format!("Text Background: {}", label), true, OPT_SMALL_W).clicked() {
            opts.background_for_chat_only = !opts.background_for_chat_only;
        }
        opt_slider_f32(ui, "Chat Text Opacity", &percent_label(opts.chat_opacity), &mut opts.chat_opacity, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Line Spacing", &percent_label(opts.chat_line_spacing), &mut opts.chat_line_spacing, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Chat Delay", &chat_delay_label(opts.chat_delay), &mut opts.chat_delay, 0.0, 6.0, 0.1, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Notification Time", &format!("{}x", opts.notification_display_time), &mut opts.notification_display_time, 0.5, 10.0, 0.1, OPT_SMALL_W);
        opt_toggle(ui, "View Bobbing", &mut opts.bob_view, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Distortion Effects", &percent_or_off(opts.screen_effect_scale), &mut opts.screen_effect_scale, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "FOV Effects", &percent_or_off(opts.fov_effect_scale), &mut opts.fov_effect_scale, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Darkness Pulsing", &percent_or_off(opts.darkness_effect_scale), &mut opts.darkness_effect_scale, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Damage Tilt", &percent_or_off(opts.damage_tilt_strength), &mut opts.damage_tilt_strength, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Glint Speed", &percent_or_off(opts.glint_speed), &mut opts.glint_speed, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_slider_f32(ui, "Glint Strength", &percent_or_off(opts.glint_strength), &mut opts.glint_strength, 0.0, 1.0, 0.01, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Hide Sky Flashes", &mut opts.hide_lightning_flashes, OPT_SMALL_W);
        opt_toggle(ui, "Monochrome Logo", &mut opts.dark_mojang_background, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_slider_f32(ui, "Panorama Scroll Speed", &percent_label(opts.panorama_speed), &mut opts.panorama_speed, 0.0, 1.0, 0.01, OPT_SMALL_W);
        opt_toggle(ui, "Hide Splash Texts", &mut opts.hide_splash_texts, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "Narrator Hotkey", &mut opts.narrator_hotkey, OPT_SMALL_W);
        opt_toggle(ui, "Rotate with Minecarts", &mut opts.rotate_with_minecart, OPT_SMALL_W);
    });
    opt_row(ui, |ui| {
        opt_toggle(ui, "High Contrast Block Outlines", &mut opts.high_contrast_block_outline, OPT_SMALL_W);
    });
}

// ── Resource Packs (MC's ResourcePackListScreen) ─────────────────────

/// `<game_dir>/resourcepacks.json` — persisted pack order (MC stores it in
/// `options.txt` as `resourcePacks:[]`; a separate JSON file is used here).
fn resource_packs_path() -> std::path::PathBuf {
    crate::world::game_dir().join("resourcepacks.json")
}

fn load_pack_list() -> Vec<String> {
    std::fs::read_to_string(resource_packs_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| vec!["vanilla".to_string()])
}

fn save_pack_list(packs: &[String]) {
    let path = resource_packs_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_string(packs) {
        let _ = std::fs::write(path, json);
    }
}

/// MC `ResourcePackListScreen` (subset): ordered pack stack with up/down
/// ordering (the engine's `ResourceManager` is built once at startup from the
/// vanilla repository, so reordering only persists the desired stack) and the
/// MC "server pack" accept/decline prompt (UI-only — the engine never pushes
/// server packs).
fn render_resource_packs_screen(ui: &mut egui::Ui, avail: egui::Vec2, octx: &mut OptionsCtx) {
    if !octx.pack_loaded {
        octx.pack_list = load_pack_list();
        octx.pack_loaded = true;
    }

    // --- Title ---
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2(0.0, 8.0),
                egui::vec2(avail.x, 24.0),
            )),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Resource Packs")
                        .size(20.0)
                        .color(Color32::from_rgb(220, 220, 220)),
                );
            });
        },
    );

    // --- Pack list with up/down reorder ---
    let content_y = 40.0;
    let content_h = (avail.y - content_y - 90.0).max(60.0);
    let mut changed = false;
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2((avail.x - OPT_BIG_W) / 2.0, content_y),
                egui::vec2(OPT_BIG_W, content_h),
            )),
        |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    ui.set_min_width(OPT_BIG_W);
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 4.0);
                    ui.label(
                        RichText::new("Available Packs")
                            .size(13.0)
                            .color(TEXT_WHITE),
                    );
                    ui.add_space(4.0);
                    let n = octx.pack_list.len();
                    let mut move_up: Option<usize> = None;
                    let mut move_down: Option<usize> = None;
                    for (i, pack) in octx.pack_list.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 0.0);
                            ui.label(
                                RichText::new(pack.clone())
                                    .size(13.0)
                                    .color(if i == 0 { Color32::from_rgb(160, 255, 160) } else { TEXT_WHITE }),
                            );
                            if small_button(ui, "▲", i > 0, 32.0).clicked() {
                                move_up = Some(i);
                            }
                            if small_button(ui, "▼", i + 1 < n, 32.0).clicked() {
                                move_down = Some(i);
                            }
                        });
                    }
                    if let Some(i) = move_up {
                        octx.pack_list.swap(i, i - 1);
                        changed = true;
                    }
                    if let Some(i) = move_down {
                        octx.pack_list.swap(i, i + 1);
                        changed = true;
                    }
                });
        },
    );

    if changed {
        save_pack_list(&octx.pack_list);
    }

    // --- Server pack prompt (MC `ServerResourcePackManager`) ---
    let prompt_y = content_y + content_h + 8.0;
    if let Some(pack) = octx.pending_server_pack.clone() {
        ui.allocate_new_ui(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_size(
                    egui::pos2((avail.x - OPT_BIG_W) / 2.0, prompt_y),
                    egui::vec2(OPT_BIG_W, 70.0),
                )),
            |ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("Server offers resource pack '{}'", pack))
                            .size(12.0)
                            .color(TEXT_MUTED),
                    );
                    ui.horizontal(|ui| {
                        ui.style_mut().spacing.item_spacing = egui::vec2(6.0, 0.0);
                        // The engine has no server-pack flow (no pack download
                        // channel); Accept/Decline only dismiss the prompt.
                        if small_button(ui, "Accept", true, 90.0).clicked() {
                            octx.pending_server_pack = None;
                        }
                        if small_button(ui, "Decline", true, 90.0).clicked() {
                            octx.pending_server_pack = None;
                        }
                    });
                });
            },
        );
    }

    // --- Done button ---
    let footer_y = avail.y - 28.0;
    ui.allocate_new_ui(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_size(
                egui::pos2((avail.x - BTN_WIDTH) / 2.0, footer_y),
                egui::vec2(BTN_WIDTH, 24.0),
            )),
        |ui| {
            ui.vertical_centered(|ui| {
                if mc_button(ui, "Done", true).clicked() {
                    octx.page = OptionsPage::Main;
                }
            });
        },
    );
}

// ── Statistics Screen (MC StatsScreen) ────────────────────────────────

/// Statistics screen tab ids: 0 = General (CUSTOM), 1-8 map to
/// `STAT_TYPES[1..]` (mined … killed_by).
pub const STAT_TAB_LABELS: [&str; 9] = [
    "General", "Mined", "Crafted", "Used", "Broken", "Picked Up",
    "Dropped", "Killed", "Killed By",
];

/// Render the statistics screen (MC `StatsScreen`). `stats` is the
/// (type, id, value) snapshot from the server. Returns true when the
/// screen should close.
pub fn render_stats_screen(
    ctx: &egui::Context,
    stats: &[(String, String, i32)],
    tab: &mut usize,
    item_registry: &metavox_core::item::ItemRegistry,
) -> bool {
    use crate::server::statistics::{CUSTOM_STATS, STAT_TYPES, StatFormatter};
    let mut close = false;

    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::pos2(avail.x * 0.1, avail.y * 0.06),
                    egui::vec2(avail.x * 0.8, avail.y * 0.88),
                )),
                |ui| {
                    Frame::none()
                        .fill(BG_PANEL)
                        .rounding(Rounding::same(4.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 60, 60)))
                        .inner_margin(egui::Margin::same(16.0))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("Statistics")
                                        .size(18.0)
                                        .color(Color32::from_rgb(220, 220, 220)),
                                );
                            });
                            ui.add_space(8.0);
                            // Tab row (MC `StatsScreen` category tabs).
                            ui.horizontal_wrapped(|ui| {
                                for (i, label) in STAT_TAB_LABELS.iter().enumerate() {
                                    if mc_button(ui, label, *tab != i).clicked() {
                                        *tab = i;
                                    }
                                }
                            });
                            ui.add_space(8.0);

                            let stat_value = |ty: &str, id: &str| -> i32 {
                                stats
                                    .iter()
                                    .find(|(t, i, _)| t == ty && i == id)
                                    .map(|(_, _, v)| *v)
                                    .unwrap_or(0)
                            };
                            let stat_text = |ty: &str, id: &str| -> String {
                                let v = stat_value(ty, id);
                                if ty == "custom" {
                                    CUSTOM_STATS
                                        .iter()
                                        .find(|(_, i)| *i == id)
                                        .map(|(f, _)| f.format(v))
                                        .unwrap_or_else(|| v.to_string())
                                } else {
                                    StatFormatter::Default.format(v)
                                }
                            };
                            let row = |ui: &mut egui::Ui, name: &str, text: &str| {
                                ui.label(
                                    RichText::new(name)
                                        .size(13.0)
                                        .color(TEXT_WHITE),
                                );
                                ui.label(
                                    RichText::new(text)
                                        .size(13.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.end_row();
                            };

                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    egui::Grid::new("stats_grid")
                                        .striped(true)
                                        .num_columns(2)
                                        .spacing([32.0, 2.0])
                                        .show(ui, |ui| {
                                            if *tab == 0 {
                                                // General: only awarded
                                                // custom stats (MC shows the
                                                // non-zero entries).
                                                for (_, id, _) in stats
                                                    .iter()
                                                    .filter(|(t, _, _)| t == "custom")
                                                {
                                                    let name = id
                                                        .strip_prefix("minecraft:")
                                                        .unwrap_or(id)
                                                        .replace('_', " ");
                                                    row(ui, &name, &stat_text("custom", id));
                                                }
                                            } else if *tab <= 6 {
                                                // Item-registry types:
                                                // mined/crafted/used/broken/
                                                // picked_up/dropped — all
                                                // registered items (zeros
                                                // included, MC
                                                // ItemStatisticsList).
                                                let ty = STAT_TYPES[*tab];
                                                let mut ids: Vec<String> =
                                                    item_registry
                                                        .item_ids()
                                                        .map(|i| i.0.clone())
                                                        .collect();
                                                ids.sort();
                                                for id in ids {
                                                    if id == "minecraft:air" {
                                                        continue;
                                                    }
                                                    let name = id
                                                        .strip_prefix("minecraft:")
                                                        .unwrap_or(&id)
                                                        .replace('_', " ");
                                                    row(ui, &name, &stat_text(ty, &id));
                                                }
                                            } else {
                                                // Entity-type registry:
                                                // killed / killed_by.
                                                let ty = STAT_TYPES[*tab];
                                                let mut ets: Vec<&'static str> =
                                                    metavox_entity::EntityType::all()
                                                        .iter()
                                                        .map(|e| e.id())
                                                        .collect();
                                                ets.sort();
                                                for id in ets {
                                                    let name = id
                                                        .strip_prefix("minecraft:")
                                                        .unwrap_or(id)
                                                        .replace('_', " ");
                                                    row(ui, &name, &stat_text(ty, id));
                                                }
                                            }
                                        });
                                });

                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                if mc_button(ui, "Done", true).clicked() {
                                    close = true;
                                }
                            });
                        });
                },
            );
        });

    close
}

// ═══════════════════════════════════════════════════════════════════════════
// Phase 5 container screens (MC AbstractContainerScreen family)
// ═══════════════════════════════════════════════════════════════════════════

use crate::container::{Container, PlayerContainer, Slot};
use crate::inventory_ui::{draw_panel, render_carried, render_player_slots, render_slot, InventoryAction, SLOT_HOVER, SLOT_SIZE};
use metavox_core::item::{ItemId, ItemStack};

/// Common frame for MC-style container screens: dark backdrop, centered
/// beveled panel, title text. `body` receives the ui and the panel origin.
fn container_frame<T>(
    ctx: &egui::Context,
    title: &str,
    panel_w: f32,
    panel_h: f32,
    gui: Option<&crate::gui_tex::GuiTex>,
    bg_name: Option<&str>,
    body: impl FnOnce(&mut egui::Ui, egui::Pos2) -> T,
) -> T {
    let mut out = None;
    egui::CentralPanel::default()
        .frame(egui::Frame {
            fill: Color32::from_rgba_premultiplied(0, 0, 0, 160),
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            let px = (avail.x - panel_w) / 2.0;
            let py = (avail.y - panel_h) / 2.0;
            let panel_rect = egui::Rect::from_min_size(egui::Pos2::new(px, py), egui::vec2(panel_w, panel_h));
            // egui-drawn MC-style bevel panel (no external texture — the
            // vanilla GUI art is inconsistent across GPUs, so we draw it).
            let _ = (gui, bg_name);
            draw_panel(ui, panel_rect);
            ui.painter().rect_filled(
                panel_rect,
                0.0,
                Color32::from_rgba_premultiplied(0, 0, 0, 24),
            );
            ui.painter().text(
                egui::Pos2::new(px + 8.0, py + 6.0),
                egui::Align2::LEFT_TOP,
                title,
                egui::FontId::proportional(12.0),
                crate::inventory_ui::TEXT_DARK,
            );
            out = Some(body(ui, egui::Pos2::new(px, py)));
        });
    out.expect("container_frame always runs")
}

/// Escape key closes every container screen (MC `Screen.keyPressed` Esc).
pub fn esc_closes(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

// ── Block containers (hopper / dispenser / shulker box) ─────────────────────

/// Open block-container screen state (MC `HopperScreen` / `DispenserScreen`
/// / `ShulkerBoxScreen`): the container's slots followed by the player's 36
/// inventory slots (27 main + 9 hotbar), like MC's `AbstractContainerMenu`.
pub struct BlockContainerUi {
    pub pos: [i32; 3],
    pub kind: String,
    pub container: Container,
}

impl BlockContainerUi {
    /// Container slot count by kind (hopper 5, dispenser 9, shulker_box 27).
    pub fn container_slots(kind: &str) -> usize {
        match kind {
            "hopper" => 5,
            "dispenser" | "dropper" => 9,
            "chest" | "shulker_box" => 27,
            _ => 9,
        }
    }

    pub fn player_start(&self) -> usize {
        Self::container_slots(&self.kind)
    }

    pub fn hotbar_start(&self) -> usize {
        self.player_start() + 27
    }

    pub fn new(
        kind: &str,
        pos: [i32; 3],
        block_slots: &[ItemStack],
        inv: &metavox_entity::PlayerInventory,
    ) -> Self {
        let n = Self::container_slots(kind);
        let mut slots: Vec<Slot> = Vec::with_capacity(n + 36);
        for i in 0..n {
            slots.push(Slot::new().with_stack(block_slots.get(i).cloned().unwrap_or_default()));
        }
        for i in 0..27 {
            slots.push(Slot::new().with_stack(inv.get(9 + i).cloned().unwrap_or_default()));
        }
        for i in 0..9 {
            slots.push(Slot::new().with_stack(inv.get(i).cloned().unwrap_or_default()));
        }
        BlockContainerUi {
            pos,
            kind: kind.to_string(),
            container: Container::new(slots),
        }
    }

    /// Container slots for the server write-back.
    pub fn block_slots(&self) -> Vec<ItemStack> {
        self.container.slots[..Self::container_slots(&self.kind)]
            .iter()
            .map(|s| s.item.clone())
            .collect()
    }

    /// Player inventory write-back (MC `ContainerMenu.removed` → player slots).
    pub fn to_inventory(&self, inv: &mut metavox_entity::PlayerInventory) {
        let p = self.player_start();
        for i in 0..27 {
            inv.set(9 + i, self.container.slots[p + i].item.clone());
        }
        for i in 0..9 {
            inv.set(i, self.container.slots[p + 27 + i].item.clone());
        }
    }
}

/// Render a block-container screen: container slots at the top (layout by
/// kind), player inventory below (MC `AbstractContainerScreen`).
pub fn render_block_container_screen(
    ctx: &egui::Context,
    state: &mut BlockContainerUi,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let n = BlockContainerUi::container_slots(&state.kind);
    let title = match state.kind.as_str() {
        "hopper" => "Hopper",
        "dispenser" | "dropper" => "Dispenser",
        "chest" => "Chest",
        "shulker_box" => "Shulker Box",
        _ => "Container",
    };
    // MC imageHeights: hopper 133, dispenser/shulker 166.
    let panel_h = if state.kind == "hopper" { 133.0 } else { 166.0 };
    let panel_w = 176.0;
    let bg = match state.kind.as_str() {
        "hopper" => Some("container/hopper"),
        "dispenser" | "dropper" => Some("container/dispenser"),
        // Shulker boxes use the two-part `generic_54` sheet (MC splits the
        // blit at rows*18+17 / v=126); a single-region blit would paint
        // phantom slot rows, so the beveled panel stands in for now.
        "shulker_box" => None,
        _ => None,
    };

    container_frame(ctx, title, panel_w, panel_h, gui, bg, |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `AbstractContainerScreen` slotId -999: a click on a non-slot
        // area returns the cursor stack (registered before the slots so they
        // stay on top).
        let outside = ui.interact(
            ui.max_rect(),
            ui.id().with("container_outside"),
            egui::Sense::click(),
        );
        state.container.hovered_slot = None;
        // Shulker boxes: two-part `generic_54` blit (MC `ContainerScreen.
        // renderBg` — container region v=0..rows*18+17, player region
        // v=126..126+96).
        if state.kind == "shulker_box" || state.kind == "chest" {
            if let Some(g) = gui {
                let rows = 3u32;
                let top_h = rows * 18 + 17;
                g.blit_region(
                    ui,
                    "container/generic_54",
                    egui::Rect::from_min_size(
                        egui::pos2(px, py),
                        egui::vec2(176.0, top_h as f32),
                    ),
                    [0, 0, 176, top_h],
                );
                g.blit_region(
                    ui,
                    "container/generic_54",
                    egui::Rect::from_min_size(
                        egui::pos2(px, py + top_h as f32),
                        egui::vec2(176.0, 96.0),
                    ),
                    [0, 126, 176, 96],
                );
            }
        }
        // Container slots (MC coordinates).
        match state.kind.as_str() {
            // MC `HopperMenu`: 5 slots at (44+j*18, 20).
            "hopper" => {
                for i in 0..5 {
                    render_slot(ui, &mut state.container, i, px + 44.0 + i as f32 * 18.0, py + 20.0, item_registry, icons);
                }
            }
            // MC `DispenserMenu`: 3×3 at (62,17).
            "dispenser" | "dropper" => {
                for row in 0..3 {
                    for col in 0..3 {
                        render_slot(
                            ui,
                            &mut state.container,
                            row * 3 + col,
                            px + 62.0 + col as f32 * 18.0,
                            py + 17.0 + row as f32 * 18.0,
                            item_registry,
                            icons,
                        );
                    }
                }
            }
            // Shulker box / generic container: 3×9 at (8,18) (MC `ChestMenu`).
            _ => {
                for row in 0..3 {
                    for col in 0..9 {
                        render_slot(
                            ui,
                            &mut state.container,
                            row * 9 + col,
                            px + 8.0 + col as f32 * 18.0,
                            py + 18.0 + row as f32 * 18.0,
                            item_registry,
                            icons,
                        );
                    }
                }
            }
        }
        // Player inventory: hopper at (8,51); others at (8,84).
        let inv_y = if state.kind == "hopper" { 51.0 } else { 84.0 };
        let p_start = state.player_start();
        let h_start = state.hotbar_start();
        render_player_slots(
            ui,
            &mut state.container,
            p_start,
            h_start,
            px + 8.0,
            inv_y,
            item_registry,
            icons,
        );
        render_carried(ui, &state.container, icons);
        // MC `-999`: forward the outside-slot click (the server menu returns
        // the cursor stack to the inventory).
        if outside.clicked() && !state.container.carried.is_empty() {
            state.container.clicked(-999, 0, crate::container::ClickType::Pickup);
        }
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    })
}

// ── Furnace family (Furnace / BlastFurnace / Smoker) ────────────────────────

/// Render the furnace-family screen (MC `AbstractFurnaceScreen`): input,
/// fuel and result slots with the flame + cook-progress indicators, plus the
/// player inventory. `state` is the client's `FurnaceBlockEntity` copy; the
/// slots are synced back through `set_item` so cooking continues.
pub fn render_furnace_screen(
    ctx: &egui::Context,
    title: &str,
    state: &mut crate::furnace::FurnaceState,
    recipes: &metavox_core::recipe::RecipeManager,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    // 3 furnace slots + 36 player slots in one Container for click logic.
    let mut slots: Vec<Slot> = Vec::with_capacity(39);
    slots.push(Slot::new().with_stack(state.input().clone()));       // 0 input
    slots.push(Slot::new().with_stack(state.fuel_item().clone()));   // 1 fuel
    slots.push(Slot::output().with_stack(state.result().clone()));   // 2 result
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    // MC `AbstractContainerMenu.getCarried`: the cursor stack lives in the
    // shared player container so it survives across frames.
    container.carried = std::mem::take(&mut player.container.carried);
    const INV_START: usize = 3;
    const HOTBAR_START: usize = 30;

    // MC `AbstractFurnaceScreen`: furnace.png background; input (56,17),
    // fuel (56,53), result (116,35), flame (56,36 14×14), arrow (79,35 22×16).
    let action = container_frame(ctx, title, 176.0, 166.0, gui, Some("container/furnace"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `AbstractContainerScreen` slotId -999: an outside-slot click
        // returns the cursor stack to the inventory.
        let outside = ui.interact(
            ui.max_rect(),
            ui.id().with("furnace_outside"),
            egui::Sense::click(),
        );
        // Input slot (left).
        render_slot(ui, &mut container, 0, px + 56.0, py + 17.0, item_registry, icons);
        // Fuel slot (bottom-left).
        render_slot(ui, &mut container, 1, px + 56.0, py + 53.0, item_registry, icons);
        // Result slot (right).
        render_slot(ui, &mut container, 2, px + 116.0, py + 35.0, item_registry, icons);

        // Flame indicator (MC `lit_progress` sprite, bottom `f` pixels of the
        // 14×14 sprite are blitted, rising as fuel burns).
        let flame_f = (state.fuel_progress() * 14.0).round() as u32;
        let flame_f = flame_f.min(14);
        if flame_f > 0 && gui.is_some() {
            let sprite_h = flame_f as f32;
            let rect = egui::Rect::from_min_size(
                egui::Pos2::new(px + 56.0, py + 36.0 + 14.0 - sprite_h),
                egui::vec2(14.0, sprite_h),
            );
            gui.unwrap().blit_region(ui, "furnace/lit_progress", rect, [0, 14 - flame_f, 14, flame_f]);
        }

        // Cook progress arrow (MC `burn_progress` sprite, `w` pixels of the
        // 22×16 sprite, growing left→right).
        let arrow_w = (state.cook_progress() * 22.0).round() as u32;
        if arrow_w > 0 && gui.is_some() {
            let rect = egui::Rect::from_min_size(
                egui::Pos2::new(px + 79.0, py + 35.0),
                egui::vec2(arrow_w as f32, 16.0),
            );
            gui.unwrap().blit_region(ui, "furnace/burn_progress", rect, [0, 0, arrow_w, 16]);
        }

        // Player inventory (MC: main 3×9 at 8,84, hotbar at 8,142).
        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 84.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if outside.clicked() && !container.carried.is_empty() {
            action = InventoryAction::DropCarried;
        }
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    // Persist the cursor stack back into the shared player container (MC
    // `AbstractContainerMenu.getCarried` survives across frames).
    player.container.carried = container.carried.clone();

    // Sync the furnace slots back into the block entity (MC
    // `AbstractFurnaceMenu.removed` / `slotsChanged`).
    if container.slots[0].item != *state.input() {
        state.set_item(0, container.slots[0].item.clone(), recipes);
    }
    if container.slots[1].item != *state.fuel_item() {
        state.set_item(1, container.slots[1].item.clone(), recipes);
    }
    if container.slots[2].item != *state.result() {
        // The player took the result (or it changed) — clear the entity's
        // result so the next completed cook refills it.
        state.set_item(2, container.slots[2].item.clone(), recipes);
    }
    // Player slots back into the shared PlayerContainer.
    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }

    action
}

// ── Merchant (MC MerchantScreen) ────────────────────────────────────────────

/// Open merchant screen state: the offer list (MC `MerchantOffers`), the
/// selected trade and the 3 trade slots (2 costs + 1 result).
pub struct MerchantState {
    pub offers: Vec<metavox_core::trading::MerchantOffer>,
    pub selected: Option<usize>,
    pub slots: [ItemStack; 3],
}

impl MerchantState {
    /// Build from the snapshot wire form (item-in, count, item-out, count,
    /// max-uses, xp).
    pub fn from_tuples(tuples: &[(String, i32, String, i32, i32, i32)]) -> Self {
        let offers = tuples
            .iter()
            .map(|(in_id, in_count, out_id, out_count, max_uses, xp)| {
                metavox_core::trading::MerchantOffer::single_cost(
                    metavox_core::trading::ItemCost::new(ItemId::new(in_id), *in_count),
                    ItemStack::new(ItemId::new(out_id), *out_count),
                    *max_uses,
                    *xp,
                    0.05,
                )
            })
            .collect();
        MerchantState {
            offers,
            selected: None,
            slots: [ItemStack::empty(), ItemStack::empty(), ItemStack::empty()],
        }
    }

    pub fn to_tuples(&self) -> Vec<(String, i32, String, i32, i32, i32)> {
        self.offers
            .iter()
            .map(|o| {
                let in_s = o.base_cost_a.item_stack();
                let out_s = o.result.clone();
                (
                    in_s.item.0.clone(),
                    o.modified_cost_count(&o.base_cost_a),
                    out_s.item.0.clone(),
                    out_s.count,
                    o.max_uses,
                    o.xp,
                )
            })
            .collect()
    }
}

/// Render the merchant screen: trade list on the left, 3 trade slots in the
/// middle, player inventory below. Clicking a trade with the inputs in the
/// player's inventory executes it (server-agnostic — the engine has no
/// villager trade site; the write-back happens through the player inventory
/// container like MC's `MerchantMenu`).
pub fn render_merchant_screen(
    ctx: &egui::Context,
    state: &mut MerchantState,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    container_frame(ctx, "Merchant", 276.0, 168.0, gui, Some("container/villager"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);

        // MC `AbstractContainerScreen` slotId -999: a click on a non-slot
        // area returns the cursor stack, like the inventory/container screens.
        let outside = ui.interact(
            ui.max_rect(),
            ui.id().with("merchant_outside"),
            egui::Sense::click(),
        );
        player.container.hovered_slot = None;

        // Trade list (left column, MC `MerchantScreen` scroll list).
        let list_rect = egui::Rect::from_min_size(
            egui::Pos2::new(px + 8.0, py + 18.0),
            egui::vec2(110.0, 60.0),
        );
        ui.painter().rect_filled(list_rect, 0.0, Color32::from_rgb(120, 120, 120));
        let mut y = list_rect.top() + 2.0;
        let offers = state.offers.clone();
        for (i, offer) in offers.iter().enumerate() {
            if y > list_rect.bottom() - 14.0 {
                break;
            }
            let row = egui::Rect::from_min_size(egui::Pos2::new(list_rect.left() + 2.0, y), egui::vec2(106.0, 13.0));
            let selected = state.selected == Some(i);
            let hovered = ui.rect_contains_pointer(row);
            if selected || hovered {
                ui.painter().rect_filled(row, 0.0, if selected { Color32::from_rgb(90, 120, 160) } else { Color32::from_rgba_premultiplied(255, 255, 255, 64) });
            }
            let cost = offer.cost_a();
            let out = &offer.result;
            let out_of_stock = offer.uses >= offer.max_uses;
            ui.painter().text(
                egui::Pos2::new(row.left(), row.top() + 1.0),
                egui::Align2::LEFT_TOP,
                format!("{} x{} → {} x{}", cost.item.path(), cost.count, out.item.path(), out.count),
                egui::FontId::proportional(8.0),
                if out_of_stock { Color32::from_rgb(80, 80, 80) } else { crate::inventory_ui::TEXT_DARK },
            );
            if out_of_stock {
                ui.painter().text(
                    egui::Pos2::new(row.right(), row.top() + 1.0),
                    egui::Align2::RIGHT_TOP,
                    "SOLD",
                    egui::FontId::proportional(8.0),
                    Color32::from_rgb(120, 0, 0),
                );
            }
            if hovered && ui.input(|i| i.pointer.any_click()) && !out_of_stock {
                state.selected = Some(i);
                // Auto-fill the trade slots from the player inventory (MC
                // `MerchantScreen` fills the cost slots when a trade is
                // clicked; the actual exchange happens on the Trade button).
                state.slots[0] = cost.clone();
                state.slots[1] = offer.cost_b();
                state.slots[2] = out.clone();
            }
            y += 14.0;
        }
        if state.offers.is_empty() {
            ui.painter().text(
                egui::Pos2::new(list_rect.center().x, list_rect.top() + 20.0),
                egui::Align2::CENTER_TOP,
                "No trades available",
                egui::FontId::proportional(9.0),
                crate::inventory_ui::TEXT_DARK,
            );
        }

        // Trade slots (MC `MerchantMenu`: cost A (136,37), cost B (162,37),
        // result (220,37)); the exchange happens on the Trade button below.
        let slots_xy = [(136.0, 37.0), (162.0, 37.0), (220.0, 37.0)];
        let slots_x = px + 136.0;

        // Entity preview (MC `MerchantScreen` renders the villager mob next
        // to the trades via `EntityRenderDispatcher`; the engine's GUI has
        // no mob renderer, so a 2D stand-in icon + label is drawn in the
        // free space right of the trade slots).
        crate::inventory_ui::draw_entity_preview(ui, "villager", egui::Pos2::new(px + 210.0, py + 18.0), 44.0);

        for (i, s) in state.slots.iter().enumerate() {
            let (sx, sy) = slots_xy[i];
            let rect = egui::Rect::from_min_size(
                egui::Pos2::new(px + sx, py + sy),
                egui::vec2(SLOT_SIZE, SLOT_SIZE),
            );
            ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(139, 139, 139));
            ui.painter().hline(rect.left()..=rect.right(), rect.top(), Stroke::new(1.0, Color32::from_rgb(55, 55, 55)));
            ui.painter().vline(rect.left(), rect.top()..=rect.bottom(), Stroke::new(1.0, Color32::from_rgb(55, 55, 55)));
            ui.painter().hline(rect.left()..=rect.right(), rect.bottom(), Stroke::new(1.0, Color32::from_rgb(255, 255, 255)));
            ui.painter().vline(rect.right(), rect.top()..=rect.bottom(), Stroke::new(1.0, Color32::from_rgb(255, 255, 255)));
            if !s.is_empty() {
                ui.painter().rect_filled(rect.shrink(2.0), 2.0, crate::inventory_ui::item_color(&s.item.0));
                if s.count > 1 {
                    ui.painter().text(rect.max - egui::vec2(2.0, 1.0), egui::Align2::RIGHT_BOTTOM, format!("{}", s.count), egui::FontId::monospace(9.0), Color32::WHITE);
                }
            }
        }
        // Trade button (MC's green arrow button).
        let trade_btn = egui::Rect::from_min_size(
            egui::Pos2::new(slots_x + 3.0 * (SLOT_SIZE + 2.0) + 4.0, py + 40.0),
            egui::vec2(40.0, 16.0),
        );
        let can_trade = state.selected.is_some_and(|i| {
            state
                .offers
                .get(i)
                .is_some_and(|o| o.uses < o.max_uses && offer_payable(&state.slots[0], &state.slots[1], o, player))
        });
        let hovered = ui.rect_contains_pointer(trade_btn);
        ui.painter().rect_filled(trade_btn, 2.0, if can_trade { Color32::from_rgb(80, 160, 80) } else { Color32::from_rgb(70, 70, 70) });
        ui.painter().text(trade_btn.center(), egui::Align2::CENTER_CENTER, "Trade", egui::FontId::proportional(9.0), if can_trade { Color32::WHITE } else { Color32::from_rgb(150, 150, 150) });
        if hovered && ui.input(|i| i.pointer.any_click()) && can_trade {
            if let Some(i) = state.selected {
                if let Some(offer) = state.offers.get_mut(i) {
                    // Pay the costs from the player container, receive the result.
                    pay_offer(player, &offer.cost_a(), &offer.cost_b());
                    let leftover = player.container.carried.clone();
                    let _ = leftover;
                    let mut result = offer.assemble();
                    let overflow = give_to_player(player, &mut result);
                    // MC drops overflow beside the villager; we return it via
                    // the carried slot so nothing vanishes.
                    if !overflow.is_empty() {
                        player.container.carried = overflow;
                    }
                    offer.increase_uses();
                }
            }
            // Recompute slots.
            if let Some(i) = state.selected {
                let offer = &state.offers[i];
                state.slots[0] = offer.cost_a();
                state.slots[1] = offer.cost_b();
                state.slots[2] = offer.result.clone();
            }
        }

        // Player inventory.
        render_player_slots(
            ui,
            &mut player.container,
            PlayerContainer::INV_START,
            PlayerContainer::HOTBAR_START,
            px + 8.0,
            py + 84.0,
            item_registry,
        icons,
        );
        render_carried(ui, &player.container, icons);
        if outside.clicked() && !player.container.carried.is_empty() {
            action = InventoryAction::DropCarried;
        }
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    })
}

/// Whether the player's inventory covers both costs of the offer.
fn offer_payable(
    cost_a: &ItemStack,
    cost_b: &ItemStack,
    offer: &metavox_core::trading::MerchantOffer,
    player: &PlayerContainer,
) -> bool {
    let mut have_a = 0i32;
    let mut have_b = 0i32;
    for s in &player.container.slots {
        if !s.item.is_empty() {
            if offer.base_cost_a.test(&s.item) {
                have_a += s.item.count;
            }
            if let Some(b) = &offer.cost_b {
                if b.test(&s.item) {
                    have_b += s.item.count;
                }
            }
        }
    }
    have_a >= offer.modified_cost_count(&offer.base_cost_a) && have_b >= cost_b.count
}

/// Remove `cost_a`/`cost_b` counts from the player container (MC
/// `MerchantOffer.take`).
fn pay_offer(player: &mut PlayerContainer, cost_a: &ItemStack, cost_b: &ItemStack) {
    for cost in [cost_a, cost_b] {
        let mut remaining = cost.count;
        for s in player.container.slots.iter_mut() {
            if remaining <= 0 {
                break;
            }
            if !s.item.is_empty() && s.item.item == cost.item {
                let take = s.item.count.min(remaining);
                s.item.count -= take;
                remaining -= take;
                if s.item.count <= 0 {
                    s.item = ItemStack::empty();
                }
            }
        }
    }
}

/// Add `item` to the player container, returning what did not fit.
fn give_to_player(player: &mut PlayerContainer, item: &mut ItemStack) -> ItemStack {
    for s in player.container.slots.iter_mut() {
        if item.count <= 0 {
            break;
        }
        if s.item.is_empty() {
            let take = item.count.min(item.max_stack_size());
            s.item = ItemStack {
                item: item.item.clone(),
                count: take,
                damage: item.damage,
                components: item.components.clone(),
            };
            item.count -= take;
        } else if s.item.item == item.item && s.item.count < s.max_stack_size() {
            let space = s.max_stack_size() - s.item.count;
            let take = item.count.min(space);
            s.item.count += take;
            item.count -= take;
        }
    }
    item.clone()
}

// ── Grindstone (MC GrindstoneScreen) ────────────────────────────────────────

/// Open grindstone state: 2 input slots + the computed output + XP refund.
pub struct GrindstoneState {
    pub slots: [ItemStack; 2],
    pub output: ItemStack,
    pub xp: i32,
    /// Non-zero while a result was just taken (so the caller can send the
    /// AddXp command once).
    pub xp_pending: i32,
}

impl Default for GrindstoneState {
    fn default() -> Self {
        Self {
            slots: [ItemStack::empty(), ItemStack::empty()],
            output: ItemStack::empty(),
            xp: 0,
            xp_pending: 0,
        }
    }
}

impl GrindstoneState {
    /// MC `GrindstoneMenu.createResult` — recompute the output + XP refund.
    pub fn recompute(&mut self, reg: &metavox_core::enchant::EnchantmentRegistry) {
        self.output = metavox_core::enchant::grindstone_result(reg, &self.slots[0], &self.slots[1]);
        let mut rng = metavox_core::enchant::JavaRandom::new(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as i64)
                .unwrap_or(0),
        );
        self.xp = metavox_core::enchant::grindstone_xp_refund(reg, &self.slots[0], &self.slots[1], &mut rng);
    }
}

/// Render the grindstone screen (MC `GrindstoneScreen`): 2 input slots + 1
/// output. Taking the output strips enchantments / merges items (MC
/// `GrindstoneMenu.createResult`) and pays the XP refund via the caller.
pub fn render_grindstone_screen(
    ctx: &egui::Context,
    state: &mut GrindstoneState,
    reg: &metavox_core::enchant::EnchantmentRegistry,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(39);
    slots.push(Slot::new().with_stack(state.slots[0].clone()));
    slots.push(Slot::new().with_stack(state.slots[1].clone()));
    slots.push(Slot::output().with_stack(state.output.clone()));
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 3;
    const HOTBAR_START: usize = 30;

    let action = container_frame(ctx, "Grindstone", 176.0, 166.0, gui, Some("container/grindstone"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `GrindstoneMenu`: inputs (49,19)/(49,40), result (129,34).
        render_slot(ui, &mut container, 0, px + 49.0, py + 19.0, item_registry, icons);
        render_slot(ui, &mut container, 1, px + 49.0, py + 40.0, item_registry, icons);
        render_slot(ui, &mut container, 2, px + 129.0, py + 34.0, item_registry, icons);
        ui.painter().text(
            egui::Pos2::new(px + 52.0, py + 18.0 + SLOT_SIZE / 2.0),
            egui::Align2::LEFT_CENTER,
            "→",
            egui::FontId::proportional(14.0),
            crate::inventory_ui::TEXT_DARK,
        );
        ui.painter().text(
            egui::Pos2::new(px + 8.0, py + 58.0),
            egui::Align2::LEFT_TOP,
            format!("XP: {}", state.xp),
            egui::FontId::proportional(10.0),
            crate::inventory_ui::TEXT_DARK,
        );
        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 84.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    // Sync inputs from the container; detect the output being taken.
    let input_changed = container.slots[0].item != state.slots[0]
        || container.slots[1].item != state.slots[1];
    let output_taken = !state.output.is_empty() && container.slots[2].item.is_empty();

    if input_changed {
        state.slots[0] = container.slots[0].item.clone();
        state.slots[1] = container.slots[1].item.clone();
        state.recompute(reg);
        state.xp_pending = 0;
        container.slots[2].item = state.output.clone();
    }
    if output_taken {
        // Consume 1 of each input (MC `GrindstoneMenu.removeItems`).
        for s in state.slots.iter_mut() {
            if !s.is_empty() {
                s.count -= 1;
                if s.count <= 0 {
                    *s = ItemStack::empty();
                }
            }
        }
        state.xp_pending = state.xp;
        state.recompute(reg);
        container.slots[2].item = state.output.clone();
    }

    // Player slots back.
    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }

    action
}

// ── Stonecutter (MC StonecutterScreen) ──────────────────────────────────────

/// Open stonecutter state: input slot, the matching recipe list and output.
pub struct StonecutterState {
    pub input: ItemStack,
    pub recipes: Vec<(String, ItemStack)>,
    pub selected: Option<usize>,
    pub output: ItemStack,
    /// Set when the output was taken this frame (consume the input).
    pub took_output: bool,
}

impl Default for StonecutterState {
    fn default() -> Self {
        Self {
            input: ItemStack::empty(),
            recipes: Vec::new(),
            selected: None,
            output: ItemStack::empty(),
            took_output: false,
        }
    }
}

impl StonecutterState {
    /// MC `StonecutterMenu.slotsChanged` — list `Stonecutting` recipes whose
    /// input matches the input slot.
    pub fn refresh_recipes(&mut self, manager: &metavox_core::recipe::RecipeManager, tags: &metavox_core::tags::TagRegistry) {
        self.recipes.clear();
        if self.input.is_empty() {
            self.output = ItemStack::empty();
            self.selected = None;
            return;
        }
        for (id, recipe) in &manager.recipes {
            if let metavox_core::recipe::Recipe::Stonecutting { input, result } = recipe {
                if input.test(&self.input, tags) {
                    self.recipes.push((id.clone(), result.clone()));
                }
            }
        }
        self.recipes.sort_by(|a, b| a.0.cmp(&b.0));
        if self.selected.is_none_or(|i| i >= self.recipes.len()) {
            self.selected = if self.recipes.is_empty() { None } else { Some(0) };
        }
        self.update_output();
    }

    pub fn update_output(&mut self) {
        self.output = self
            .selected
            .and_then(|i| self.recipes.get(i))
            .map(|(_, r)| r.clone())
            .unwrap_or_default();
    }
}

/// Render the stonecutter screen: input slot, scrollable recipe list,
/// output slot (MC `StonecutterScreen`).
pub fn render_stonecutter_screen(
    ctx: &egui::Context,
    state: &mut StonecutterState,
    manager: &metavox_core::recipe::RecipeManager,
    tags: &metavox_core::tags::TagRegistry,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(38);
    slots.push(Slot::new().with_stack(state.input.clone())); // 0 input
    slots.push(Slot::output().with_stack(state.output.clone())); // 1 output
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 2;
    const HOTBAR_START: usize = 29;
    let mut took_output = false;

    let action = container_frame(ctx, "Stonecutter", 176.0, 166.0, gui, Some("container/stonecutter"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `StonecutterMenu`: input (20,33), result (143,33).
        render_slot(ui, &mut container, 0, px + 20.0, py + 33.0, item_registry, icons);
        render_slot(ui, &mut container, 1, px + 143.0, py + 33.0, item_registry, icons);

        // Recipe list (MC's left list at 33,13).
        let list_rect = egui::Rect::from_min_size(
            egui::Pos2::new(px + 33.0, py + 13.0),
            egui::vec2(96.0, 58.0),
        );
        ui.painter().rect_filled(list_rect, 0.0, Color32::from_rgb(120, 120, 120));
        let mut y = list_rect.top() + 2.0;
        let mut clicked = None;
        for (i, (_id, result)) in state.recipes.iter().enumerate() {
            if y > list_rect.bottom() - 13.0 {
                break;
            }
            let row = egui::Rect::from_min_size(egui::Pos2::new(list_rect.left() + 2.0, y), egui::vec2(96.0, 12.0));
            let selected = state.selected == Some(i);
            let hovered = ui.rect_contains_pointer(row);
            if selected || hovered {
                ui.painter().rect_filled(row, 0.0, if selected { Color32::from_rgb(90, 120, 160) } else { Color32::from_rgba_premultiplied(255, 255, 255, 64) });
            }
            ui.painter().text(
                egui::Pos2::new(row.left(), row.top() + 1.0),
                egui::Align2::LEFT_TOP,
                format!("{}", result.item.path()),
                egui::FontId::proportional(8.0),
                crate::inventory_ui::TEXT_DARK,
            );
            if hovered && ui.input(|i| i.pointer.any_click()) {
                clicked = Some(i);
            }
            y += 13.0;
        }
        if let Some(i) = clicked {
            state.selected = Some(i);
            state.update_output();
            container.slots[1].item = state.output.clone();
        }
        if state.recipes.is_empty() && !state.input.is_empty() {
            ui.painter().text(
                egui::Pos2::new(list_rect.center().x, list_rect.center().y),
                egui::Align2::CENTER_CENTER,
                "No recipes",
                egui::FontId::proportional(9.0),
                crate::inventory_ui::TEXT_DARK,
            );
        }
        ui.painter().text(
            egui::Pos2::new(px + 140.0, py + 18.0 + SLOT_SIZE / 2.0),
            egui::Align2::LEFT_CENTER,
            "→",
            egui::FontId::proportional(14.0),
            crate::inventory_ui::TEXT_DARK,
        );
        render_slot(ui, &mut container, 1, px + 150.0, py + 18.0, item_registry, icons);

        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 84.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    // Input changed → refresh recipe list.
    if container.slots[0].item != state.input {
        state.input = container.slots[0].item.clone();
        state.refresh_recipes(manager, tags);
        container.slots[1].item = state.output.clone();
    }
    // Output taken → consume the input (MC `StonecutterMenu.removeItems`).
    if !state.output.is_empty() && container.slots[1].item.is_empty() {
        if !state.input.is_empty() {
            state.input.count -= 1;
            if state.input.count <= 0 {
                state.input = ItemStack::empty();
            }
            took_output = true;
        }
        container.slots[0].item = state.input.clone();
        state.refresh_recipes(manager, tags);
        container.slots[1].item = state.output.clone();
    }

    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }
    state.took_output = took_output;
    action
}

// ── Loom (MC LoomScreen) ────────────────────────────────────────────────────

/// MC banner pattern ids (subset of the vanilla banner patterns).
pub const LOOM_PATTERNS: &[&str] = &[
    "minecraft:base",
    "minecraft:square_bottom_left",
    "minecraft:square_bottom_right",
    "minecraft:square_top_left",
    "minecraft:square_top_right",
    "minecraft:stripe_bottom",
    "minecraft:stripe_top",
    "minecraft:stripe_left",
    "minecraft:stripe_right",
    "minecraft:stripe_center",
    "minecraft:stripe_middle",
    "minecraft:stripe_downright",
    "minecraft:stripe_downleft",
    "minecraft:small_stripes",
    "minecraft:cross",
    "minecraft:straight_cross",
    "minecraft:diagonal_left",
    "minecraft:diagonal_up_right",
    "minecraft:half_vertical",
    "minecraft:circle",
];

/// Open loom state: banner + dye + pattern item slots, the selected pattern
/// and the output banner. NOTE: the engine has no `BANNER_PATTERNS` item
/// component, so the pattern is tracked here (client-side) and the output
/// banner is dyed with `DyedColor` only.
pub struct LoomState {
    pub banner: ItemStack,
    pub dye: ItemStack,
    pub pattern: ItemStack,
    pub selected: Option<usize>,
    pub output: ItemStack,
    /// Non-empty when the output was taken this frame (consume inputs).
    pub took_output: bool,
}

impl Default for LoomState {
    fn default() -> Self {
        Self {
            banner: ItemStack::empty(),
            dye: ItemStack::empty(),
            pattern: ItemStack::empty(),
            selected: None,
            output: ItemStack::empty(),
            took_output: false,
        }
    }
}

/// Recompute the loom output: same banner type as the input, dyed with the
/// dye's color (MC applies the pattern via the BANNER_PATTERNS component,
/// which metavox-core does not model — see `LoomState`).
pub fn loom_recompute(state: &mut LoomState) {
    state.output = ItemStack::empty();
    if state.banner.is_empty() {
        return;
    }
    let mut out = state.banner.clone();
    out.count = 1;
    // MC `DyeItem` → `BannerItem.applyDye` sets the banner's DyedColor.
    let color = dye_color(&state.dye.item.0);
    if let Some(rgb) = color {
        out.components.set(
            metavox_core::component::ComponentType::DyedColor,
            metavox_core::component::ComponentValue::DyedColor(
                metavox_core::component::DyedColorComponent { rgb, show_in_tooltip: true },
            ),
        );
    }
    // Track the applied pattern on the output's custom name so the pattern
    // survives a save/close cycle (component-less approximation).
    if let Some(i) = state.selected {
        if let Some(pat) = LOOM_PATTERNS.get(i) {
            let base = out.item.path().strip_prefix("minecraft:").unwrap_or("banner");
            let pat_name = pat.strip_prefix("minecraft:").unwrap_or(pat);
            out.components.set(
                metavox_core::component::ComponentType::CustomName,
                metavox_core::component::ComponentValue::Str(format!("{base} ({pat_name})")),
            );
        }
    }
    state.output = out;
}

/// Dye item → RGB (MC dye colors).
fn dye_color(id: &str) -> Option<u32> {
    let name = id.strip_prefix("minecraft:")?.strip_suffix("_dye")?;
    let rgb = match name {
        "white" => 0xF9FFFE,
        "orange" => 0xF9801D,
        "magenta" => 0xC74EBD,
        "light_blue" => 0x3AB3DA,
        "yellow" => 0xFED83D,
        "lime" => 0x80C71F,
        "pink" => 0xF38BAA,
        "gray" => 0x474F52,
        "light_gray" => 0x9D9D97,
        "cyan" => 0x169C9C,
        "purple" => 0x8932B8,
        "blue" => 0x3C44AA,
        "brown" => 0x835432,
        "green" => 0x5E7C16,
        "red" => 0xB02E26,
        "black" => 0x1D1D21,
        _ => return None,
    };
    Some(rgb)
}

/// Render the loom screen (MC `LoomScreen`): banner/dye/pattern slots,
/// pattern grid, output slot, player inventory.
pub fn render_loom_screen(
    ctx: &egui::Context,
    state: &mut LoomState,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(38);
    slots.push(Slot::new().with_stack(state.banner.clone())); // 0 banner
    slots.push(Slot::new().with_stack(state.dye.clone()));    // 1 dye
    slots.push(Slot::new().with_stack(state.pattern.clone())); // 2 pattern
    slots.push(Slot::output().with_stack(state.output.clone())); // 3 output
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 4;
    const HOTBAR_START: usize = 31;
    let mut took_output = false;

    let action = container_frame(ctx, "Loom", 176.0, 166.0, gui, Some("container/loom"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `LoomMenu`: banner (13,26), dye (33,26), pattern (23,45),
        // result (143,57).
        render_slot(ui, &mut container, 0, px + 13.0, py + 26.0, item_registry, icons);
        render_slot(ui, &mut container, 1, px + 33.0, py + 26.0, item_registry, icons);
        render_slot(ui, &mut container, 2, px + 23.0, py + 45.0, item_registry, icons);
        render_slot(ui, &mut container, 3, px + 143.0, py + 57.0, item_registry, icons);

        // Pattern grid (MC's pattern list on the left at 13,13).
        let grid_x = px + 11.0;
        let grid_y = py + 13.0;
        let cols = 3usize;
        for (i, pat) in LOOM_PATTERNS.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let cell = egui::Rect::from_min_size(
                egui::Pos2::new(grid_x + col as f32 * 40.0, grid_y + row as f32 * 14.0),
                egui::vec2(38.0, 12.0),
            );
            let selected = state.selected == Some(i);
            let hovered = ui.rect_contains_pointer(cell);
            if selected || hovered {
                ui.painter().rect_filled(cell, 0.0, if selected { Color32::from_rgb(90, 120, 160) } else { Color32::from_rgba_premultiplied(255, 255, 255, 64) });
            }
            ui.painter().text(
                egui::Pos2::new(cell.left() + 2.0, cell.top() + 1.0),
                egui::Align2::LEFT_TOP,
                pat.strip_prefix("minecraft:").unwrap_or(pat),
                egui::FontId::proportional(7.0),
                crate::inventory_ui::TEXT_DARK,
            );
            if hovered && ui.input(|i| i.pointer.any_click()) {
                state.selected = Some(i);
                loom_recompute(state);
                container.slots[3].item = state.output.clone();
            }
        }

        // Player inventory.
        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 118.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    if container.slots[0].item != state.banner
        || container.slots[1].item != state.dye
        || container.slots[2].item != state.pattern
    {
        state.banner = container.slots[0].item.clone();
        state.dye = container.slots[1].item.clone();
        state.pattern = container.slots[2].item.clone();
        loom_recompute(state);
        container.slots[3].item = state.output.clone();
    }
    if !state.output.is_empty() && container.slots[3].item.is_empty() {
        // Consume 1 banner + 1 dye + 1 pattern item (MC `LoomMenu.removeItems`).
        for idx in [0usize, 1, 2] {
            let slot = &mut container.slots[idx];
            if !slot.item.is_empty() {
                slot.item.count -= 1;
                if slot.item.count <= 0 {
                    slot.item = ItemStack::empty();
                }
            }
        }
        took_output = true;
        state.banner = container.slots[0].item.clone();
        state.dye = container.slots[1].item.clone();
        state.pattern = container.slots[2].item.clone();
        loom_recompute(state);
        container.slots[3].item = state.output.clone();
    }
    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }
    state.took_output = took_output;
    action
}

// ── Enchanting table (MC EnchantmentScreen) ─────────────────────────────────

/// Open enchanting-table state: the item + lapis slots, the three computed
/// offers and the player's enchant seed (MC `player.getEnchantmentSeed()`).
pub struct EnchantState {
    pub item: ItemStack,
    pub lapis: ItemStack,
    pub offers: [metavox_core::enchant::EnchantOffer; 3],
    pub bookshelves: i32,
    pub seed: i64,
}

impl Default for EnchantState {
    fn default() -> Self {
        Self {
            item: ItemStack::empty(),
            lapis: ItemStack::empty(),
            offers: [
                metavox_core::enchant::EnchantOffer { cost: 0, enchantments: Vec::new(), clue: None },
                metavox_core::enchant::EnchantOffer { cost: 0, enchantments: Vec::new(), clue: None },
                metavox_core::enchant::EnchantOffer { cost: 0, enchantments: Vec::new(), clue: None },
            ],
            bookshelves: 0,
            seed: 0,
        }
    }
}

impl EnchantState {
    /// MC `EnchantmentMenu.slotsChanged` — recompute the three offers.
    pub fn recompute(
        &mut self,
        reg: &metavox_core::enchant::EnchantmentRegistry,
        tags: &metavox_core::tags::TagRegistry,
    ) {
        if self.item.is_empty() {
            for o in &mut self.offers {
                o.cost = 0;
                o.enchantments.clear();
                o.clue = None;
            }
            return;
        }
        self.offers = metavox_core::enchant::compute_table_offers(
            reg,
            tags,
            &self.item,
            self.bookshelves,
            self.seed,
        );
    }

    /// MC `EnchantmentMenu.clickMenuButton`: apply the slot's enchantments,
    /// consume lapis + levels, advance the seed. Returns the enchantment ids
    /// applied (for the tooltip).
    pub fn apply(&mut self, slot: usize) -> Vec<String> {
        let Some(offer) = self.offers.get(slot) else { return Vec::new() };
        if offer.cost <= 0 || offer.enchantments.is_empty() {
            return Vec::new();
        }
        let mut applied = Vec::new();
        for inst in &offer.enchantments {
            metavox_core::enchant::enchant_stack(&mut self.item, &inst.enchantment, inst.level);
            applied.push(inst.enchantment.clone());
        }
        // Lapis cost = slot + 1 (MC `EnchantmentMenu`: lapis count = i + 1).
        let lapis_cost = slot as i32 + 1;
        self.lapis.count -= lapis_cost;
        if self.lapis.count <= 0 {
            self.lapis = ItemStack::empty();
        }
        // MC `enchantmentSeed = random.nextInt()` after a successful enchant.
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        applied
    }
}

/// Render the enchanting table screen (MC `EnchantmentScreen`): item + lapis
/// slots, three enchant buttons with level costs and clues, player inventory.
pub fn render_enchant_screen(
    ctx: &egui::Context,
    state: &mut EnchantState,
    reg: &metavox_core::enchant::EnchantmentRegistry,
    tags: &metavox_core::tags::TagRegistry,
    player: &mut PlayerContainer,
    xp_level: i32,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(38);
    slots.push(Slot::new().with_stack(state.item.clone())); // 0 item
    slots.push(Slot::new().with_stack(state.lapis.clone())); // 1 lapis
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 2;
    const HOTBAR_START: usize = 29;
    let mut enchanted = false;
    let mut applied_any: Vec<String> = Vec::new();

    let action = container_frame(ctx, "Enchanting Table", 176.0, 166.0, gui, Some("container/enchanting_table"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `EnchantmentMenu`: item (15,47), lapis (35,47).
        render_slot(ui, &mut container, 0, px + 15.0, py + 47.0, item_registry, icons);
        render_slot(ui, &mut container, 1, px + 35.0, py + 47.0, item_registry, icons);
        ui.painter().text(
            egui::Pos2::new(px + 32.0, py + 18.0 + SLOT_SIZE / 2.0 + SLOT_SIZE),
            egui::Align2::LEFT_CENTER,
            "Lapis",
            egui::FontId::proportional(9.0),
            crate::inventory_ui::TEXT_DARK,
        );

        // Three enchant buttons (MC `EnchantmentScreen` slots).
        let offers = state.offers.clone();
        for (i, offer) in offers.iter().enumerate() {
            let btn = egui::Rect::from_min_size(
                egui::Pos2::new(px + 58.0, py + 18.0 + i as f32 * 24.0),
                egui::vec2(96.0, 22.0),
            );
            let lapis_cost = i as i32 + 1;
            let can = offer.cost > 0
                && !offer.enchantments.is_empty()
                && xp_level >= offer.cost
                && state.lapis.count >= lapis_cost;
            let hovered = ui.rect_contains_pointer(btn);
            ui.painter().rect_filled(
                btn,
                2.0,
                if can {
                    if hovered { Color32::from_rgb(110, 130, 170) } else { Color32::from_rgb(90, 110, 150) }
                } else {
                    Color32::from_rgb(70, 70, 70)
                },
            );
            let clue = offer
                .clue
                .as_ref()
                .map(|c| c.enchantment.strip_prefix("minecraft:").unwrap_or(&c.enchantment).to_string())
                .unwrap_or_else(|| "???".to_string());
            ui.painter().text(
                egui::Pos2::new(btn.left() + 4.0, btn.top() + 2.0),
                egui::Align2::LEFT_TOP,
                clue,
                egui::FontId::proportional(9.0),
                if offer.cost > 0 { Color32::WHITE } else { Color32::from_rgb(150, 150, 150) },
            );
            ui.painter().text(
                egui::Pos2::new(btn.right() - 4.0, btn.bottom() - 2.0),
                egui::Align2::RIGHT_BOTTOM,
                if offer.cost > 0 {
                    format!("{} Lv / {} Lapis", offer.cost, lapis_cost)
                } else {
                    String::new()
                },
                egui::FontId::proportional(8.0),
                Color32::from_rgb(180, 220, 255),
            );
            if can && hovered && ui.input(|i| i.pointer.any_click()) {
                applied_any = state.apply(i);
                enchanted = true;
                container.slots[0].item = state.item.clone();
                container.slots[1].item = state.lapis.clone();
            }
        }
        ui.painter().text(
            egui::Pos2::new(px + 58.0, py + 18.0 + 3.0 * 24.0 + 2.0),
            egui::Align2::LEFT_TOP,
            format!("Bookshelves: {}  XP: {}", state.bookshelves, xp_level),
            egui::FontId::proportional(9.0),
            crate::inventory_ui::TEXT_DARK,
        );

        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 84.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    if container.slots[0].item != state.item || container.slots[1].item != state.lapis {
        state.item = container.slots[0].item.clone();
        state.lapis = container.slots[1].item.clone();
        state.recompute(reg, tags);
        container.slots[0].item = state.item.clone();
        container.slots[1].item = state.lapis.clone();
    }
    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }
    let _ = enchanted;
    let _ = applied_any;
    action
}

// ── Brewing stand (MC BrewingStandScreen) ───────────────────────────────────

/// Open brewing-stand state: 3 bottle slots + ingredient + fuel (blaze
/// powder), the 400-tick brew progress and the active ingredient.
pub struct BrewingState {
    pub slots: [ItemStack; 5],
    /// Brew progress in ticks (MC `BrewingStandMenu` 400-tick cycle).
    pub progress: f32,
    /// The ingredient currently being brewed (consumed on completion).
    pub ingredient: ItemStack,
}

impl Default for BrewingState {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| ItemStack::empty()),
            progress: 0.0,
            ingredient: ItemStack::empty(),
        }
    }
}

/// Advance the brew cycle while the screen is open. Returns the brewed
/// potion ids that changed (for tooltips/sounds).
pub fn brew_tick(state: &mut BrewingState, dt_ticks: f32, brewing: &metavox_core::potion::PotionBrewing) -> bool {
    let ingredient = state.slots[3].clone();
    let fuel = state.slots[4].clone();
    let has_ingredient = !ingredient.is_empty() && brewing.is_ingredient(&ingredient.item.0);
    let has_bottles = (0..3).any(|i| {
        let b = &state.slots[i];
        if b.is_empty() {
            return false;
        }
        let potion = b
            .components
            .potion_contents()
            .and_then(|p| p.potion.clone());
        brewing.has_mix(&b.item.0, potion.as_deref(), &ingredient.item.0)
    });
    if !has_ingredient || !has_bottles {
        state.progress = 0.0;
        return false;
    }
    if fuel.is_empty() {
        // MC: no blaze powder → the stand does not brew.
        return false;
    }
    state.progress += dt_ticks;
    if state.progress >= 400.0 {
        state.progress = 0.0;
        // Brew every bottle (MC `BrewingStandBlockEntity.brew`).
        for i in 0..3 {
            let bottle = &state.slots[i];
            if bottle.is_empty() {
                continue;
            }
            let potion = bottle
                .components
                .potion_contents()
                .and_then(|p| p.potion.clone());
            if let Some(out) = brewing.brew(&bottle.item.0, potion.as_deref(), &ingredient.item.0) {
                let mut brewed = bottle.clone();
                brewed.item = ItemId::new(&out.item);
                if let Some(mut comp) = brewed.components.potion_contents().cloned() {
                    comp.potion = Some(out.potion.clone());
                    brewed.components.set(
                        metavox_core::component::ComponentType::PotionContents,
                        metavox_core::component::ComponentValue::PotionContents(comp),
                    );
                }
                state.slots[i] = brewed;
            }
        }
        // Consume one ingredient (MC `BrewingStandBlockEntity.brew` → `ingredient.shrink(1)`).
        state.slots[3].count -= 1;
        if state.slots[3].count <= 0 {
            state.slots[3] = ItemStack::empty();
        }
        state.ingredient = ItemStack::empty();
        // Blaze powder fuel: 1 unit per 20 brews (MC `fuel = fuel - 1` when
        // `fuel == 0` after 20 cycles — simplified: 1 per brew).
        state.slots[4].count -= 1;
        if state.slots[4].count <= 0 {
            state.slots[4] = ItemStack::empty();
        }
        return true;
    }
    state.ingredient = ingredient.clone();
    false
}

/// Render the brewing stand screen (MC `BrewingStandScreen`): 3 bottle
/// slots on top, ingredient + fuel below, brew progress arrow, player
/// inventory.
pub fn render_brewing_screen(
    ctx: &egui::Context,
    state: &mut BrewingState,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(41);
    for i in 0..5 {
        slots.push(Slot::new().with_stack(state.slots[i].clone()));
    }
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 5;
    const HOTBAR_START: usize = 32;

    let action = container_frame(ctx, "Brewing Stand", 176.0, 166.0, gui, Some("container/brewing_stand"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `BrewingStandMenu`: potions (56,51)/(79,58)/(102,51),
        // ingredient (79,17), fuel (17,17).
        for (i, (sx, sy)) in [(56.0, 51.0), (79.0, 58.0), (102.0, 51.0)].iter().enumerate() {
            render_slot(ui, &mut container, i, px + sx, py + sy, item_registry, icons);
        }
        render_slot(ui, &mut container, 3, px + 79.0, py + 17.0, item_registry, icons);
        render_slot(ui, &mut container, 4, px + 17.0, py + 17.0, item_registry, icons);
        // Progress arrow.
        let arrow = egui::Rect::from_min_size(
            egui::Pos2::new(px + 104.0, py + 18.0 + SLOT_SIZE),
            egui::vec2(20.0, 12.0),
        );
        ui.painter().rect_filled(arrow, 0.0, Color32::from_rgb(60, 60, 60));
        let fill = state.progress / 400.0 * 18.0;
        if fill > 0.0 {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(arrow.min + egui::vec2(1.0, 1.0), egui::vec2(fill, 10.0)),
                0.0,
                Color32::from_rgb(255, 200, 120),
            );
        }
        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 84.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    for i in 0..5 {
        state.slots[i] = container.slots[i].item.clone();
    }
    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }
    action
}

// ── Beacon (MC BeaconScreen) ────────────────────────────────────────────────

/// Open beacon state: the payment item slot, primary/secondary effect
/// selection and the pyramid tier (MC `BeaconScreen` tiers 1-4).
pub struct BeaconState {
    pub item: ItemStack,
    pub primary: Option<usize>,
    pub secondary: Option<usize>,
    pub tier: usize,
    /// Non-zero while an effect was just applied (cosmetic feedback).
    pub changed: bool,
}

impl Default for BeaconState {
    fn default() -> Self {
        Self {
            item: ItemStack::empty(),
            primary: None,
            secondary: None,
            tier: 1,
            changed: false,
        }
    }
}

/// Primary beacon effects (MC `BeaconBlockEntity.EFFECTS`).
pub const BEACON_PRIMARY_EFFECTS: &[&str] = &[
    "minecraft:speed",
    "minecraft:haste",
    "minecraft:resistance",
    "minecraft:jump_boost",
    "minecraft:strength",
];

/// Secondary beacon effects (MC `BeaconBlockEntity.EFFECTS` — regeneration
/// unlocks with a full pyramid).
pub const BEACON_SECONDARY_EFFECTS: &[&str] = &["minecraft:regeneration"];

/// Render the beacon screen (MC `BeaconScreen`): payment slot, primary and
/// secondary effect grids, tier indicator, player inventory.
pub fn render_beacon_screen(
    ctx: &egui::Context,
    state: &mut BeaconState,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(37);
    slots.push(Slot::new().with_stack(state.item.clone())); // 0 payment
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 1;
    const HOTBAR_START: usize = 28;
    let mut changed = false;

    let action = container_frame(ctx, "Beacon", 230.0, 219.0, gui, Some("container/beacon"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // Payment slot (MC `BeaconMenu` at 136,110).
        render_slot(ui, &mut container, 0, px + 136.0, py + 110.0, item_registry, icons);

        // Tier indicator (MC pyramid level 1-4).
        ui.painter().text(
            egui::Pos2::new(px + 8.0, py + 52.0),
            egui::Align2::LEFT_TOP,
            format!("Pyramid Tier: {}/4", state.tier),
            egui::FontId::proportional(10.0),
            crate::inventory_ui::TEXT_DARK,
        );
        for t in 0..4 {
            let cell = egui::Rect::from_min_size(
                egui::Pos2::new(px + 8.0 + t as f32 * 20.0, py + 64.0),
                egui::vec2(18.0, 18.0),
            );
            let active = t < state.tier;
            ui.painter().rect_filled(cell, 0.0, if active { Color32::from_rgb(90, 150, 90) } else { Color32::from_rgb(80, 80, 80) });
            if ui.rect_contains_pointer(cell) && ui.input(|i| i.pointer.any_click()) {
                state.tier = t + 1;
                changed = true;
            }
            if active {
                ui.painter().text(cell.center(), egui::Align2::CENTER_CENTER, "▮", egui::FontId::proportional(12.0), Color32::WHITE);
            }
        }

        // Primary effects.
        ui.painter().text(
            egui::Pos2::new(px + 96.0, py + 18.0),
            egui::Align2::LEFT_TOP,
            "Primary",
            egui::FontId::proportional(10.0),
            crate::inventory_ui::TEXT_DARK,
        );
        for (i, effect) in BEACON_PRIMARY_EFFECTS.iter().enumerate() {
            let cell = egui::Rect::from_min_size(
                egui::Pos2::new(px + 96.0, py + 30.0 + i as f32 * 16.0),
                egui::vec2(120.0, 14.0),
            );
            let selected = state.primary == Some(i);
            let hovered = ui.rect_contains_pointer(cell);
            if selected || hovered {
                ui.painter().rect_filled(cell, 0.0, if selected { Color32::from_rgb(90, 120, 160) } else { Color32::from_rgba_premultiplied(255, 255, 255, 64) });
            }
            ui.painter().text(
                egui::Pos2::new(cell.left() + 2.0, cell.top() + 1.0),
                egui::Align2::LEFT_TOP,
                effect.strip_prefix("minecraft:").unwrap_or(effect),
                egui::FontId::proportional(9.0),
                crate::inventory_ui::TEXT_DARK,
            );
            if hovered && ui.input(|i| i.pointer.any_click()) && !state.item.is_empty() {
                state.primary = Some(i);
                changed = true;
            }
        }
        // Secondary effects (MC: full pyramid required).
        ui.painter().text(
            egui::Pos2::new(px + 96.0, py + 114.0),
            egui::Align2::LEFT_TOP,
            "Secondary",
            egui::FontId::proportional(10.0),
            crate::inventory_ui::TEXT_DARK,
        );
        for (i, effect) in BEACON_SECONDARY_EFFECTS.iter().enumerate() {
            let cell = egui::Rect::from_min_size(
                egui::Pos2::new(px + 96.0, py + 126.0 + i as f32 * 16.0),
                egui::vec2(120.0, 14.0),
            );
            let unlocked = state.tier >= 4;
            let selected = state.secondary == Some(i);
            let hovered = ui.rect_contains_pointer(cell);
            if selected || hovered {
                ui.painter().rect_filled(cell, 0.0, if selected { Color32::from_rgb(90, 120, 160) } else { Color32::from_rgba_premultiplied(255, 255, 255, 64) });
            }
            ui.painter().text(
                egui::Pos2::new(cell.left() + 2.0, cell.top() + 1.0),
                egui::Align2::LEFT_TOP,
                effect.strip_prefix("minecraft:").unwrap_or(effect),
                egui::FontId::proportional(9.0),
                if unlocked { crate::inventory_ui::TEXT_DARK } else { Color32::from_rgb(120, 120, 120) },
            );
            if unlocked && hovered && ui.input(|i| i.pointer.any_click()) && !state.item.is_empty() {
                state.secondary = Some(i);
                changed = true;
            }
        }

        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 108.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    if container.slots[0].item != state.item {
        state.item = container.slots[0].item.clone();
        changed = true;
    }
    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }
    state.changed = changed;
    action
}

// ── Horse inventory (MC HorseInventoryScreen) ───────────────────────────────

/// Open horse inventory state: 17 slots (0 saddle, 1 chest/armor, 2-16
/// inventory), whether the horse has a chest, and the player inventory.
pub struct HorseUiState {
    pub slots: Vec<ItemStack>,
    pub has_chest: bool,
    pub player: PlayerContainer,
}

impl HorseUiState {
    pub fn new(slots: Vec<ItemStack>, has_chest: bool, inv: &metavox_entity::PlayerInventory) -> Self {
        let mut s = slots;
        s.resize(17, ItemStack::empty());
        let mut player = PlayerContainer::new();
        player.from_inventory(inv);
        HorseUiState { slots: s, has_chest, player }
    }
}

/// Render the horse inventory screen (MC `HorseInventoryScreen`): saddle +
/// chest/armor slots, the 15-slot horse inventory (locked without a chest),
/// player inventory.
pub fn render_horse_inventory_screen(
    ctx: &egui::Context,
    state: &mut HorseUiState,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    // 17 horse slots + 36 player slots.
    let mut slots: Vec<Slot> = Vec::with_capacity(53);
    for (i, s) in state.slots.iter().enumerate() {
        let mut slot = Slot::new().with_stack(s.clone());
        // The 15 inventory slots are locked until the horse has a chest
        // (MC `AbstractChestedHorse.getInventorySize`).
        if i >= 2 && !state.has_chest {
            slot = Slot::output();
        }
        slots.push(slot);
    }
    for i in 0..27 {
        slots.push(Slot::new().with_stack(state.player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(state.player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 17;
    const HOTBAR_START: usize = 44;

    let action = container_frame(ctx, "Horse", 176.0, 184.0, gui, Some("container/horse"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // Saddle (0) + chest/armor (1).
        render_slot(ui, &mut container, 0, px + 8.0, py + 18.0, item_registry, icons);
        render_slot(ui, &mut container, 1, px + 8.0, py + 18.0 + SLOT_SIZE, item_registry, icons);
        ui.painter().text(
            egui::Pos2::new(px + 8.0, py + 18.0 + 2.0 * SLOT_SIZE + 2.0),
            egui::Align2::LEFT_TOP,
            "Saddle / Chest",
            egui::FontId::proportional(9.0),
            crate::inventory_ui::TEXT_DARK,
        );
        // 15 inventory slots (3 rows of 5).
        let x0 = px + 44.0;
        for i in 0..15 {
            let col = i % 5;
            let row = i / 5;
            render_slot(
                ui,
                &mut container,
                2 + i,
                x0 + col as f32 * SLOT_SIZE,
                py + 18.0 + row as f32 * SLOT_SIZE,
                item_registry,
            icons,
            );
        }
        if !state.has_chest {
            ui.painter().text(
                egui::Pos2::new(x0 + 2.0, py + 18.0 + 3.0 * SLOT_SIZE),
                egui::Align2::LEFT_TOP,
                "Add a chest to store items",
                egui::FontId::proportional(8.0),
                Color32::from_rgb(120, 120, 120),
            );
        }
        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 92.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    for i in 0..17 {
        state.slots[i] = container.slots[i].item.clone();
    }
    for i in 0..27 {
        state.player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        state.player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }
    action
}

// ══════════════════════════════════════════════════════════════════════
// Phase 5.2 GUI batch — Creative, Anvil, Cartography, Smithing, Crafter,
// DataPacks, Confirm, Credits, Telemetry + narrator helper.
//
// Every render fn below returns a value the routing pass can feed straight
// into `screen`; the `route_*` helpers map container actions to screens so
// the game.rs match arms are one-liners.
// ══════════════════════════════════════════════════════════════════════

/// Map a container-screen action to the next screen: `Close` returns to
/// gameplay, everything else keeps the screen open. Shared by the creative,
/// anvil, cartography, smithing and crafter screens.
pub fn route_container_screen(action: InventoryAction) -> Option<AppScreen> {
    match action {
        InventoryAction::Close => Some(AppScreen::Playing),
        _ => None,
    }
}

/// Routing helper for the creative screen (alias of `route_container_screen`).
pub fn route_creative_screen(action: InventoryAction) -> Option<AppScreen> {
    route_container_screen(action)
}

/// Routing helper for the anvil screen.
pub fn route_anvil_screen(action: InventoryAction) -> Option<AppScreen> {
    route_container_screen(action)
}

/// Routing helper for the cartography table screen.
pub fn route_cartography_screen(action: InventoryAction) -> Option<AppScreen> {
    route_container_screen(action)
}

/// Routing helper for the smithing screen.
pub fn route_smithing_screen(action: InventoryAction) -> Option<AppScreen> {
    route_container_screen(action)
}

/// Routing helper for the crafter screen.
pub fn route_crafter_screen(action: InventoryAction) -> Option<AppScreen> {
    route_container_screen(action)
}

// ── Creative mode inventory (MC CreativeModeInventoryScreen) ───────────

/// MC `CreativeModeTabs` order (the client's creative tab strip).
pub const CREATIVE_TABS: [&str; 10] = [
    "Building Blocks",
    "Decoration",
    "Redstone",
    "Transportation",
    "Miscellaneous",
    "Food",
    "Tools",
    "Combat",
    "Ingredients",
    "Spawn Eggs",
];

/// Classify an item into a `CREATIVE_TABS` index using the same id
/// prefix/suffix heuristics MC's `CreativeModeTabs` builders use (the engine
/// has no item-tag driven tab registry, so keywords on the namespaced path
/// stand in for the vanilla `ItemTags`).
pub fn creative_tab(id: &ItemId, props: &metavox_core::item::ItemProperties) -> usize {
    let p = id.path();
    // Spawn Eggs (9): `minecraft:<mob>_spawn_egg`.
    if p.ends_with("_spawn_egg") {
        return 9;
    }
    // Food & Drinks (5).
    if props.is_food {
        return 5;
    }
    // Combat (7): armor + swords/ranged/misc weaponry.
    if props.armor_slot.is_some()
        || ["sword", "bow", "crossbow", "trident", "shield", "mace", "arrow", "wind_charge"]
            .iter()
            .any(|k| p.contains(k))
    {
        return 7;
    }
    // Tools & Utilities (6).
    if props.is_tool {
        return 6;
    }
    // Transportation (3).
    if ["minecart", "_rail", "boat", "saddle", "elytra", "horse_armor"]
        .iter()
        .any(|k| p.contains(k))
    {
        return 3;
    }
    // Redstone (2).
    if [
        "redstone", "piston", "observer", "repeater", "comparator", "lever",
        "_button", "pressure_plate", "torch", "_lamp", "hopper", "dispenser",
        "dropper", "note_block", "tnt", "tripwire", "daylight_detector",
        "target", "sculk_", "_bulb", "crafter",
    ]
    .iter()
    .any(|k| p.contains(k))
    {
        return 2;
    }
    // Ingredients (8): raw materials / components.
    if [
        "_ingot", "_nugget", "diamond", "emerald", "redstone", "lapis_lazuli",
        "quartz", "coal", "flint", "string", "feather", "leather", "slime_ball",
        "clay_ball", "brick", "nether_star", "blaze_rod", "blaze_powder",
        "ender_pearl", "ender_eye", "ghast_tear", "magma_cream", "gunpowder",
        "sugar", "bone", "egg", "paper", "book", "map", "arrow", "stick",
        "wheat", "seed", "berry", "apple", "potato", "carrot", "beetroot",
        "kelp", "sugar_cane", "bamboo", "honey", "nautilus", "heart_of_the_sea",
        "prismarine", "shard", "totem", "phantom_membrane", "chorus_fruit",
        "dragon_breath", "spider_eye", "rotten_flesh", "ender_pearl",
        "glowstone_dust", "amethyst_shard", "copper_ingot", "glass_bottle",
        "experience_bottle", "sherd", "pottery_sherd", "smithing_template",
        "netherite_scrap", "raw_",
    ]
    .iter()
    .any(|k| p.contains(k))
    {
        return 8;
    }
    // Decoration (1): block items that are primarily decorative.
    if props.block_id.is_some()
        && [
            "wool", "carpet", "glass", "terracotta", "concrete", "banner",
            "painting", "flower", "sapling", "_leaves", "_log", "_planks",
            "mushroom", "torch", "lantern", "chain", "candle", "bed", "_pot",
            "head", "skull", "vine", "moss", "cobweb", "ladder", "_frame",
            "_sign", "chest", "_door", "fence", "_wall", "_slab", "_stairs",
            "bookshelf", "bell", "bricks", "pumpkin", "melon", "cake",
            "snow", "ice", "clay", "amethyst", "glowstone", "sea_lantern",
            "sponge", "scaffolding", "hay", "dried_kelp", "target", "torch",
        ]
        .iter()
        .any(|k| p.contains(k))
    {
        return 1;
    }
    // Building Blocks (0): everything else block-like.
    if props.block_id.is_some() {
        return 0;
    }
    // Miscellaneous (4): remaining non-block items (music discs, written
    // books, buckets, minecarts-with-chests are elsewhere, etc.).
    4
}

/// Creative mode screen state (MC `CreativeModeInventoryScreen`).
pub struct CreativeState {
    /// Index into `CreativeTabs::visible_tabs()` (0 = building_blocks).
    pub tab: usize,
    /// Search filter (MC `SearchBox`, only active on the SEARCH tab).
    pub search: String,
    /// Scroll offset in [0, 1] (MC `scrollOffs`).
    pub scroll: f32,
}

impl Default for CreativeState {
    fn default() -> Self {
        CreativeState {
            tab: 0,
            search: String::new(),
            scroll: 0.0,
        }
    }
}

/// MC `CreativeModeInventoryScreen` layout constants.
const CREATIVE_W: f32 = 195.0;
const CREATIVE_H: f32 = 136.0;
const CREATIVE_ROWS: usize = 5;
const CREATIVE_COLS: usize = 9;
const TAB_W: f32 = 26.0;
const TAB_H: f32 = 32.0;
const SCROLLER_W: f32 = 12.0;
const SCROLLER_H: f32 = 15.0;
/// Standard ItemStack icon size in the GUI (MC `DEFAULT_ITEM_SIZE`).
const ICON: f32 = 16.0;

/// Render the creative mode inventory with the vanilla 1.21.11 layout:
/// 195×136 panel, a 26×32 tab strip (top/bottom row, right-aligned tabs),
/// the 5×9 item grid, scrollbar, and (on the search tab) the search box.
/// Item clicks give a full stack to the cursor; shift-click places into the
/// selected hotbar slot, matching `CreativeModeInventoryScreen.slotClicked`.
#[allow(clippy::too_many_arguments)]
pub fn render_creative_screen(
    ctx: &egui::Context,
    state: &mut CreativeState,
    player: &mut PlayerContainer,
    selected_hotbar: usize,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    tabs: &crate::creative_tabs::CreativeTabs,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut action = InventoryAction::None;
    let visible: Vec<&crate::creative_tabs::CreativeTabDef> = tabs.visible_tabs(false);
    let sel = visible.get(state.tab.min(visible.len() - 1)).copied();

    egui::CentralPanel::default()
        .frame(egui::Frame {
            fill: Color32::from_rgba_premultiplied(0, 0, 0, 160),
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            let left_pos = ((avail.x - CREATIVE_W) / 2.0).max(0.0);
            let top_pos = ((avail.y - CREATIVE_H) / 2.0).max(0.0);
            let bg_rect = egui::Rect::from_min_size(
                egui::pos2(left_pos, top_pos),
                egui::vec2(CREATIVE_W, CREATIVE_H),
            );

            // ── Background: per-tab `tab_<name>.png` (195×136 region) ──
            // egui-drawn MC-style bevel panel (no external texture).
            let _ = sel;
            crate::inventory_ui::draw_panel(ui, bg_rect);
            ui.painter().rect_filled(bg_rect, 0.0, Color32::from_rgba_premultiplied(0, 0, 0, 24));

            // ── Tab strip (26×32, 27px pitch, right-aligned columns) ──
            for (i, tab) in visible.iter().enumerate() {
                let x = if tab.aligned_right {
                    left_pos + CREATIVE_W - 27.0 * (7 - tab.column) as f32 + 1.0
                } else {
                    left_pos + 27.0 * tab.column as f32
                };
                let (y_draw, y_click) = match tab.row {
                    crate::creative_tabs::TabRow::Top => (top_pos - 28.0, top_pos - 32.0),
                    crate::creative_tabs::TabRow::Bottom => {
                        (top_pos + CREATIVE_H - 4.0, top_pos + CREATIVE_H)
                    }
                };
                let click_rect = egui::Rect::from_min_size(
                    egui::pos2(x, y_click),
                    egui::vec2(TAB_W, TAB_H),
                );
                let resp = ui.interact(
                    click_rect,
                    ui.id().with(("creative_tab", i)),
                    egui::Sense::click(),
                );
                let selected = state.tab == i;
                // Extended sprites: selected tab is drawn on top at the end
                // (MC renders the selected tab last); we draw after the loop.
                let sprite_state = if selected { "selected" } else { "unselected" };
                let sprite = format!(
                    "tabs/{}_{}_{}",
                    if tab.row == crate::creative_tabs::TabRow::Top { "top" } else { "bottom" },
                    sprite_state,
                    (tab.column + 1).min(7),
                );
                let draw_rect = egui::Rect::from_min_size(
                    egui::pos2(x, y_draw),
                    egui::vec2(TAB_W, TAB_H),
                );
                let _ = sprite;
                let fill = if selected {
                    Color32::from_rgb(170, 170, 170)
                } else if resp.hovered() {
                    Color32::from_rgb(150, 150, 150)
                } else {
                    Color32::from_rgb(120, 120, 120)
                };
                ui.painter().rect_filled(draw_rect, 2.0, fill);
                ui.painter().rect_stroke(draw_rect, 1.0, Stroke::new(1.0, Color32::from_rgb(90, 90, 90)));
                // Tab icon: 16×16 centered at (x+5, y+8 ±1).
                let icon_y = y_draw + 8.0
                    + if tab.row == crate::creative_tabs::TabRow::Top { 1.0 } else { -1.0 };
                let icon_rect = egui::Rect::from_min_size(
                    egui::pos2(x + 5.0, icon_y),
                    egui::vec2(ICON, ICON),
                );
                let tab_icon_ok = icons
                    .map(|ic| ic.draw(ui, &tab.icon, icon_rect))
                    .unwrap_or(false);
                if !tab_icon_ok {
                    // egui-drawn tab icon (colored block; textures are
                    // unreliable here, see issue note).
                    let color = crate::inventory_ui::item_color(&tab.icon);
                    ui.painter().rect_filled(icon_rect.shrink(4.0), 2.0, color);
                }
                if resp.hovered() && !selected {
                    if let Some(pos) = ui.ctx().pointer_latest_pos() {
                        crate::tooltip::draw_tooltip(
                            ui.ctx(),
                            &[crate::tooltip::TooltipLine {
                                text: tab.title.clone(),
                                color: Color32::WHITE,
                            }],
                            pos,
                        );
                    }
                }
                if resp.clicked() {
                    state.tab = i;
                    state.scroll = 0.0;
                    state.search.clear();
                }
            }

            // ── Search box (only on the SEARCH tab, MC 80×9 at 82,6) ──
            let is_search = matches!(
                sel.map(|t| t.kind),
                Some(crate::creative_tabs::TabKind::Search)
            );
            if is_search {
                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                        egui::pos2(left_pos + 82.0, top_pos + 6.0),
                        egui::vec2(80.0, 9.0),
                    )),
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.search)
                                .desired_width(80.0)
                                .font(egui::TextStyle::Monospace)
                                .text_color(Color32::WHITE),
                        );
                    },
                );
            }

            // ── Item list for the current tab ──
            // `items` = visible entry ids; `variants` runs parallel so the
            // search page (whose entries come from every tab) can still
            // build component stacks on click.
            let mut items: Vec<String> = Vec::new();
            let mut variants: Vec<Option<crate::creative_tabs::CreativeVariant>> = Vec::new();
            let mut inventory_tab = false;
            if let Some(tab) = sel {
                match tab.kind {
                    crate::creative_tabs::TabKind::Category => {
                        for e in &tab.items {
                            items.push(e.id.clone());
                            variants.push(e.variant.clone());
                        }
                    }
                    crate::creative_tabs::TabKind::Search => {
                        let entries = tabs.search_entries();
                        let q = state.search.trim().to_lowercase();
                        if q.is_empty() {
                            for e in &entries {
                                items.push(e.id.clone());
                                variants.push(e.variant.clone());
                            }
                        } else {
                            // MC `creativeNameSearch` (and `#`-prefixed tag
                            // search): matching is a substring of the display
                            // name / id, lower-cased.
                            let tag_mode = q.starts_with('#');
                            let qq = q.trim_start_matches('#');
                            for e in &entries {
                                let id = &e.id;
                                let path = id.trim_start_matches("minecraft:");
                                let hit = if tag_mode {
                                    path.contains(qq)
                                } else {
                                    let name = item_registry
                                        .get(&ItemId::new(id))
                                        .map(|p| p.name.to_lowercase())
                                        .unwrap_or_default();
                                    name.contains(qq) || path.contains(qq)
                                };
                                if hit {
                                    items.push(id.clone());
                                    variants.push(e.variant.clone());
                                }
                            }
                        }
                    }
                    crate::creative_tabs::TabKind::Inventory => {
                        inventory_tab = true;
                    }
                    crate::creative_tabs::TabKind::Hotbar => {}
                }
            }

            // ── INVENTORY tab: the survival layout rearranged inside the
            // creative panel (MC `CreativeModeInventoryScreen` slot layout:
            // armor 2×2, offhand, main 3×9, hotbar + the destroy slot). ──
            if inventory_tab {
                let mut mc_point_slot = |ui: &egui::Ui, idx: usize, x: f32, y: f32| {
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(left_pos + x, top_pos + y),
                        egui::vec2(ICON, ICON),
                    );
                    ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(139, 139, 139));
                    let resp = ui.interact(
                        rect,
                        ui.id().with(("inv_tab_slot", idx)),
                        egui::Sense::click(),
                    );
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, 0.0, SLOT_HOVER);
                    }
                    if let Some(s) = player.container.get_slot(idx) {
                        if !s.is_empty() {
                            let ok = icons.map(|ic| ic.draw(ui, &s.item.item.0, rect)).unwrap_or(false);
                            if !ok {
                                let color = crate::inventory_ui::item_color(&s.item.item.0);
                                ui.painter().rect_filled(rect.shrink(2.0), 2.0, color);
                            }
                            if s.item.count > 1 {
                                ui.painter().text(
                                    rect.max - egui::vec2(1.0, 1.0),
                                    egui::Align2::RIGHT_BOTTOM,
                                    format!("{}", s.item.count),
                                    egui::FontId::monospace(9.0),
                                    Color32::WHITE,
                                );
                            }
                        }
                    }
                    if resp.clicked() {
                        let button = if ui.input(|i| i.modifiers.shift) { 0 } else { 0 };
                        player.container.clicked(idx as i32, button, crate::container::ClickType::Pickup);
                    }
                };
                // Armor 2×2: (feet, legs) then (chest, head) — MC coords.
                let armor_xy = [(54.0, 6.0), (108.0, 6.0), (54.0, 33.0), (108.0, 33.0)];
                for (k, (ax, ay)) in armor_xy.iter().enumerate() {
                    // PlayerContainer armor 0=head..3=feet; MC creative shows
                    // feet top-left, head bottom-right.
                    let idx = PlayerContainer::ARMOR_START + (3 - k);
                    mc_point_slot(ui, idx, *ax, *ay);
                }
                // Offhand (45) at (35, 20).
                mc_point_slot(ui, PlayerContainer::OFFHAND_SLOT, 35.0, 20.0);
                // Main inventory 3×9 at (9+l*18, 54+k*18).
                for k in 0..3 {
                    for l in 0..9 {
                        let idx = PlayerContainer::INV_START + k * 9 + l;
                        mc_point_slot(ui, idx, 9.0 + l as f32 * 18.0, 54.0 + k as f32 * 18.0);
                    }
                }
                // Hotbar (9+k*18, 112).
                for l in 0..9 {
                    mc_point_slot(ui, PlayerContainer::HOTBAR_START + l, 9.0 + l as f32 * 18.0, 112.0);
                }
                // Destroy slot (173, 112) — MC `destroyItemSlot`: click
                // swallows the carried stack, shift+click clears the
                // inventory.
                {
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(left_pos + 173.0, top_pos + 112.0),
                        egui::vec2(ICON, ICON),
                    );
                    let resp = ui.interact(rect, ui.id().with("inv_tab_trash"), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, 0.0, SLOT_HOVER);
                    }
                    if resp.clicked() {
                        if ui.input(|i| i.modifiers.shift) {
                            for s in player.container.slots.iter_mut() {
                                s.item = metavox_core::item::ItemStack::empty();
                            }
                            player.container.carried = metavox_core::item::ItemStack::empty();
                        } else {
                            player.container.carried = metavox_core::item::ItemStack::empty();
                        }
                    }
                }
            }

            // ── Scroll math (MC `calculateRowCount` / `scrollTo`) ──
            let n = items.len();
            let can_scroll = n > CREATIVE_ROWS * CREATIVE_COLS;
            let row_count = (n.div_ceil(CREATIVE_COLS) as i32 - CREATIVE_ROWS as i32).max(0) as f32;
            if !can_scroll {
                state.scroll = 0.0;
            }
            let scroll = state.scroll.clamp(0.0, 1.0);
            let row_index = ((scroll * row_count).round() as usize).min((row_count as usize).max(0));
            // Items visible in the 5×9 window, MC slot index = row*9+col.
            let mut grid: Vec<Option<usize>> = Vec::with_capacity(45);
            for r in 0..CREATIVE_ROWS {
                for c in 0..CREATIVE_COLS {
                    let idx = (row_index + r) * CREATIVE_COLS + c;
                    grid.push(if idx < n { Some(idx) } else { None });
                }
            }

            // ── Scrollbar (MC `insideScrollbar`, 12×15 knob) ──
            if can_scroll {
                let track = egui::Rect::from_min_size(
                    egui::pos2(left_pos + 175.0, top_pos + 18.0),
                    egui::vec2(SCROLLER_W, 112.0),
                );
                let knob_y = top_pos + 18.0 + scroll * (112.0 - SCROLLER_H);
                let knob = egui::Rect::from_min_size(
                    egui::pos2(left_pos + 175.0, knob_y),
                    egui::vec2(SCROLLER_W, SCROLLER_H),
                );
                let resp = ui.interact(track, ui.id().with("creative_scroll"), egui::Sense::drag());
                let _sprite = if can_scroll { "creative/scroller" } else { "creative/scroller_disabled" };
                ui.painter().rect_filled(
                    knob,
                    0.0,
                    Color32::from_rgb(120, 120, 120),
                );
                // Drag or wheel.
                let mut new_scroll = state.scroll;
                if resp.dragged() {
                    let dy = resp.drag_delta().y;
                    new_scroll = state.scroll + dy / (112.0 - SCROLLER_H);
                }
                let wheel = ui.input(|i| i.raw_scroll_delta.y);
                if wheel != 0.0 {
                    // MC `subtractInputFromScroll`: -d3/rowCount per notch.
                    new_scroll = state.scroll - wheel / row_count;
                }
                state.scroll = new_scroll.clamp(0.0, 1.0);
            }

            // ── Item grid + hotbar row (MC coords 9+j*18 / 18+i*18, 9+k*18 / 112) ──
            // (skipped on the INVENTORY tab — its survival layout is drawn
            // above).
            if !inventory_tab {
            let slot = |ui: &egui::Ui, idx: usize, x: f32, y: f32, size: f32| {
                // No gray base: the per-tab creative background texture draws
                // the slot frames (legacy overlay removed).
                let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(size, size));
                ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(139, 139, 139));
                let resp = ui.interact(rect, ui.id().with(("creative_slot", idx)), egui::Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 0.0, SLOT_HOVER);
                }
                resp
            };
            for (i, entry) in grid.iter().enumerate() {
                if let Some(src) = entry {
                    let id = &items[*src];
                    let variant = variants.get(*src).cloned().flatten();
                    let col = i % CREATIVE_COLS;
                    let row = i / CREATIVE_COLS;
                    let rect = egui::Rect::from_min_size(
                        egui::pos2(left_pos + 9.0 + col as f32 * 18.0, top_pos + 18.0 + row as f32 * 18.0),
                        egui::vec2(ICON, ICON),
                    );
                    let resp = ui.interact(
                        rect,
                        ui.id().with(("creative_item", i)),
                        egui::Sense::click(),
                    );
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, 0.0, SLOT_HOVER);
                    }
                    // Potion-family entries tint the liquid (MC potion colors).
                    let potion = match &variant {
                        Some(crate::creative_tabs::CreativeVariant::Potion(p)) => {
                            crate::creative_tabs::potion_liquid_color(p)
                        }
                        _ => None,
                    };
                    let tint = potion.map(|rgb| {
                        Color32::from_rgb(
                            ((rgb >> 16) & 0xFF) as u8,
                            ((rgb >> 8) & 0xFF) as u8,
                            (rgb & 0xFF) as u8,
                        )
                    });
                    let icon_ok = icons
                        .map(|ic| match tint {
                            Some(t) => ic.draw_tinted(ui, id, rect, t),
                            None => ic.draw(ui, id, rect),
                        })
                        .unwrap_or(false);
                    if !icon_ok {
                        let color = crate::inventory_ui::item_color(id);
                        ui.painter().rect_filled(rect.shrink(2.0), 2.0, color);
                    }
                    let props = item_registry.get(&ItemId::new(id));
                    if resp.hovered() {
                        if let Some(pos) = ui.ctx().pointer_latest_pos() {
                            let name = props
                                .map(|p| p.name.clone())
                                .unwrap_or_else(|| item_icons_noop_humanize(id));
                            crate::tooltip::draw_tooltip(
                                ui.ctx(),
                                &[crate::tooltip::TooltipLine {
                                    text: name,
                                    color: Color32::WHITE,
                                }],
                                pos,
                            );
                        }
                    }
                    if resp.clicked() {
                        let shift = ui.input(|i| i.modifiers.shift);
                        if let Some(props) = props {
                            creative_give(
                                player,
                                &ItemId::new(id),
                                props,
                                shift,
                                selected_hotbar,
                                variant,
                            );
                        }
                    }
                } else {
                    let col = i % CREATIVE_COLS;
                    let row = i / CREATIVE_COLS;
                    slot(ui, i, left_pos + 9.0 + col as f32 * 18.0, top_pos + 18.0 + row as f32 * 18.0, ICON);
                }
            }

            // Hotbar row (MC y=112, slot x = 9+k*18).
            for k in 0..9 {
                let idx = PlayerContainer::HOTBAR_START + k;
                let rect = egui::Rect::from_min_size(
                    egui::pos2(left_pos + 9.0 + k as f32 * 18.0, top_pos + 112.0),
                    egui::vec2(ICON, ICON),
                );
                ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(139, 139, 139));
                let resp = ui.interact(rect, ui.id().with(("creative_hotbar", k)), egui::Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 0.0, SLOT_HOVER);
                }
                if let Some(s) = player.container.get_slot(idx) {
                    if !s.is_empty() {
                        let ok = icons.map(|ic| ic.draw(ui, &s.item.item.0, rect)).unwrap_or(false);
                        if !ok {
                            let color = crate::inventory_ui::item_color(&s.item.item.0);
                            ui.painter().rect_filled(rect.shrink(2.0), 2.0, color);
                        }
                        if s.item.count > 1 {
                            ui.painter().text(
                                rect.max - egui::vec2(1.0, 1.0),
                                egui::Align2::RIGHT_BOTTOM,
                                format!("{}", s.item.count),
                                egui::FontId::monospace(9.0),
                                Color32::WHITE,
                            );
                        }
                    }
                }
                if resp.clicked() {
                    // Left-click on the creative hotbar slot picks it up /
                    // places the carried stack (MC `doClick` PICKUP).
                    player.container.clicked(idx as i32, 0, crate::container::ClickType::Pickup);
                }
            }
            } // !inventory_tab (grid + hotbar)

            // Carried (cursor) stack renders in every tab.
            crate::inventory_ui::render_carried(ui, &player.container, icons);

            if esc_closes(ctx) {
                action = InventoryAction::Close;
            }
        });

    action
}

/// Title-case helper for items without registry metadata (display fallback).
fn item_icons_noop_humanize(id: &str) -> String {
    let path = id.trim_start_matches("minecraft:");
    path.split('_')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// MC `CreativeModeInventoryScreen` click-to-give: the item lands on the
/// cursor as a full stack (or replaces an existing cursor stack), and with
/// shift it is placed into the selected hotbar slot. Component variants
/// (potions, fireworks, stews, enchanted books, …) are applied like the
/// vanilla `generate*` helpers.
fn creative_give(
    player: &mut PlayerContainer,
    id: &ItemId,
    props: &metavox_core::item::ItemProperties,
    to_hotbar: bool,
    selected_hotbar: usize,
    variant: Option<crate::creative_tabs::CreativeVariant>,
) {
    use metavox_core::component::{
        ComponentType, ComponentValue, EnchantmentsComponent, FireworksComponent,
        PotionContentsComponent, SuspiciousStewEffect,
    };
    let mut stack = ItemStack::new(id.clone(), props.max_stack_size.max(1));
    if let Some(v) = variant {
        match v {
            crate::creative_tabs::CreativeVariant::Potion(p) => {
                stack.components.set(
                    ComponentType::PotionContents,
                    ComponentValue::PotionContents(PotionContentsComponent {
                        potion: Some(format!("minecraft:{p}")),
                        custom_color: None,
                        custom_effects: Vec::new(),
                    }),
                );
            }
            crate::creative_tabs::CreativeVariant::Firework(flight) => {
                stack.components.set(
                    ComponentType::Fireworks,
                    ComponentValue::Fireworks(FireworksComponent {
                        flight_duration: flight,
                        explosions: Vec::new(),
                    }),
                );
            }
            crate::creative_tabs::CreativeVariant::SuspiciousStew(flower) => {
                if let Some((effect, duration)) =
                    crate::creative_tabs::stew_effect_for(&flower)
                {
                    stack.components.set(
                        ComponentType::SuspiciousStewEffects,
                        ComponentValue::SuspiciousStewEffects(vec![SuspiciousStewEffect {
                            effect: effect.to_string(),
                            duration,
                        }]),
                    );
                }
            }
            crate::creative_tabs::CreativeVariant::EnchantedBook(name) => {
                let mut levels = std::collections::HashMap::new();
                levels.insert(
                    format!("minecraft:{name}"),
                    crate::creative_tabs::enchant_max_level(&name),
                );
                stack.components.set(
                    ComponentType::StoredEnchantments,
                    ComponentValue::StoredEnchantments(EnchantmentsComponent {
                        enchantments: levels,
                        show_in_tooltip: true,
                    }),
                );
            }
            crate::creative_tabs::CreativeVariant::Ominous(amp) => {
                stack.components.set(
                    ComponentType::OminousBottleAmplifier,
                    ComponentValue::OminousBottleAmplifier(amp),
                );
            }
            crate::creative_tabs::CreativeVariant::GoatHorn(inst) => {
                stack.components.set(
                    ComponentType::Instrument,
                    ComponentValue::Instrument(format!("minecraft:{inst}")),
                );
            }
            crate::creative_tabs::CreativeVariant::Painting(var) => {
                stack.components.set(
                    ComponentType::PaintingVariant,
                    ComponentValue::PaintingVariant(format!("minecraft:{var}")),
                );
            }
            crate::creative_tabs::CreativeVariant::Light(level) => {
                stack.components.set(
                    ComponentType::LightLevel,
                    ComponentValue::LightLevel(level),
                );
            }
            crate::creative_tabs::CreativeVariant::TestBlock(_)
            | crate::creative_tabs::CreativeVariant::OminousBanner => {}
        }
    }
    if to_hotbar {
        player.place_in_hotbar(selected_hotbar, stack);
    } else {
        player.container.carried = stack;
    }
}

// ── Anvil (MC AnvilScreen) ─────────────────────────────────────────────

/// Repair material for a tool/armor item (MC `#repairs_...` item tags).
fn anvil_repair_material(id: &ItemId, reg: &metavox_core::item::ItemRegistry) -> Option<String> {
    let p = id.path();
    // Tool tiers first (MC `ToolMaterial.repairItems`).
    if let Some(props) = reg.get(id) {
        if let Some(tier) = props.tier {
            let mat = match tier {
                metavox_core::item::ToolTier::Wood => "minecraft:oak_planks",
                metavox_core::item::ToolTier::Stone => "minecraft:cobblestone",
                metavox_core::item::ToolTier::Copper => "minecraft:copper_ingot",
                metavox_core::item::ToolTier::Iron => "minecraft:iron_ingot",
                metavox_core::item::ToolTier::Gold => "minecraft:gold_ingot",
                metavox_core::item::ToolTier::Diamond => "minecraft:diamond",
                metavox_core::item::ToolTier::Netherite => "minecraft:netherite_ingot",
            };
            return Some(mat.to_string());
        }
    }
    // Armor materials (no tier in the registry — MC `ArmorMaterials.repairIngredient`).
    if p.starts_with("netherite_") {
        Some("minecraft:netherite_ingot".into())
    } else if p.starts_with("diamond_") {
        Some("minecraft:diamond".into())
    } else if p.starts_with("golden_") {
        Some("minecraft:gold_ingot".into())
    } else if p.starts_with("iron_") || p.starts_with("chainmail_") {
        Some("minecraft:iron_ingot".into())
    } else if p.starts_with("leather_") {
        Some("minecraft:leather".into())
    } else {
        None
    }
}

/// The `RepairCost` component value (MC `DataComponents.REPAIR_COST`).
fn repair_cost_of(stack: &ItemStack) -> i32 {
    stack
        .components
        .get_int(metavox_core::component::ComponentType::RepairCost)
        .unwrap_or(0)
}

/// Open anvil state (MC `AnvilMenu`): 2 input slots, the rename text, the
/// computed output and level cost.
pub struct AnvilState {
    pub slots: [ItemStack; 2],
    pub name_input: String,
    pub cost: i32,
    pub output: ItemStack,
    /// Cost > 39 — MC shows "Too Expensive!" and empties the result.
    pub too_expensive: bool,
    /// Player's current XP level (display-only; set by the routing pass from
    /// `cached_snapshot.player_xp_level` — the actual XP spend is enforced
    /// by the server).
    pub player_xp_level: Option<i32>,
}

impl Default for AnvilState {
    fn default() -> Self {
        AnvilState {
            slots: [ItemStack::empty(), ItemStack::empty()],
            name_input: String::new(),
            cost: 0,
            output: ItemStack::empty(),
            too_expensive: false,
            player_xp_level: None,
        }
    }
}

impl AnvilState {
    /// MC `AnvilMenu.createResult` with the live item registry: rename
    /// (1 level), repair material (1 level per material, each restores
    /// max(1, maxDamage/4)), combining two identical items (durability +
    /// enchantment merge), plus the `RepairCost` penalties of both inputs.
    /// Costs above 39 show "Too Expensive!" (MC empties the result there).
    pub fn recompute_with(
        &mut self,
        reg: &metavox_core::enchant::EnchantmentRegistry,
        item_registry: &metavox_core::item::ItemRegistry,
    ) {
        use metavox_core::component::{ComponentType, ComponentValue};
        let left = self.slots[0].clone();
        let right = self.slots[1].clone();
        self.cost = 0;
        self.too_expensive = false;
        if left.is_empty() {
            self.output = ItemStack::empty();
            return;
        }
        let mut result = left.clone();
        result.count = 1;
        let mut cost = repair_cost_of(&left) + repair_cost_of(&right);

        let name = self.name_input.trim();
        let current = left
            .components
            .get_str(ComponentType::CustomName)
            .map(|s| s.to_string());
        if !name.is_empty() && current.as_deref() != Some(name) {
            result
                .components
                .set(ComponentType::CustomName, ComponentValue::Str(name.to_string()));
            cost += 1;
        }

        // Max durability: stack components win; otherwise the item registry
        // carries the engine's durability (MC reads the item's
        // `DataComponents.DURABILITY` — the engine stores it per item type).
        let max_damage = {
            let md = left.max_damage();
            if md > 0 {
                md
            } else {
                item_registry
                    .get(&left.item)
                    .map(|p| p.durability as i32)
                    .unwrap_or(0)
            }
        };
        if max_damage > 0 && !right.is_empty() {
            let is_material = anvil_repair_material(&left.item, item_registry)
                .as_deref()
                == Some(right.item.0.as_str());
            if is_material {
                let restored_per = (max_damage / 4).max(1);
                let damage = result.component_damage();
                if damage > 0 {
                    let use_count = ((damage + restored_per - 1) / restored_per).min(right.count);
                    if use_count > 0 {
                        result.set_damage((damage - use_count * restored_per).max(0));
                        cost += use_count;
                    }
                }
            } else if left.item == right.item {
                // MC `AnvilMenu` combine: damage = min(max, d1 + d2 + max/10).
                let maxd = max_damage;
                let new_damage =
                    (result.component_damage() + right.component_damage() + maxd / 10).min(maxd);
                result.set_damage(new_damage);
                cost += 1;
                let mut ench = metavox_core::enchant::get_enchantments_for_crafting(&result);
                let sac = metavox_core::enchant::get_enchantments_for_crafting(&right);
                for (id, lvl) in sac {
                    let max_lvl = reg.get(&id).map(|d| d.max_level).unwrap_or(lvl);
                    match ench.get(&id).copied() {
                        Some(t) if t < lvl => {
                            ench.insert(id.clone(), lvl.min(max_lvl));
                        }
                        Some(t) if t == lvl && lvl < max_lvl => {
                            ench.insert(id.clone(), lvl + 1);
                        }
                        None => {
                            ench.insert(id.clone(), lvl.min(max_lvl));
                        }
                        _ => {}
                    }
                    if let Some(def) = reg.get(&id) {
                        cost += def.anvil_cost * lvl;
                    }
                }
                metavox_core::enchant::set_enchantments(&mut result, ench);
            }
        }

        self.cost = cost;
        self.too_expensive = cost > 39;
        self.output = if self.too_expensive {
            ItemStack::empty()
        } else {
            result
        };
    }
}

/// Render the anvil screen (MC `AnvilScreen`): 2 input slots + output, the
/// rename text field, and the level-cost display ("Enchantment Cost" /
/// "Too Expensive!"). Taking the output consumes one of each input (MC
/// `AnvilMenu.removeItems`); the XP spend itself is enforced server-side.
pub fn render_anvil_screen(
    ctx: &egui::Context,
    state: &mut AnvilState,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    reg: &metavox_core::enchant::EnchantmentRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(39);
    slots.push(Slot::new().with_stack(state.slots[0].clone())); // 0 left
    slots.push(Slot::new().with_stack(state.slots[1].clone())); // 1 right
    slots.push(Slot::output().with_stack(state.output.clone())); // 2 output
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 3;
    const HOTBAR_START: usize = 30;

    let action = container_frame(ctx, "Anvil", 176.0, 166.0, gui, Some("container/anvil"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `AnvilMenu` ItemCombiner slots: (27,47)/(76,47)/result (134,47).
        render_slot(ui, &mut container, 0, px + 27.0, py + 47.0, item_registry, icons);
        render_slot(ui, &mut container, 1, px + 76.0, py + 47.0, item_registry, icons);
        ui.painter().text(
            egui::Pos2::new(px + 66.0, py + 18.0 + SLOT_SIZE / 2.0),
            egui::Align2::LEFT_CENTER,
            "→",
            egui::FontId::proportional(14.0),
            crate::inventory_ui::TEXT_DARK,
        );
        render_slot(ui, &mut container, 2, px + 98.0, py + 18.0, item_registry, icons);

        // Rename text field (MC `AnvilScreen` name box).
        ui.allocate_new_ui(
            egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                egui::pos2(px + 8.0, py + 40.0),
                egui::vec2(112.0, 16.0),
            )),
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.name_input)
                            .desired_width(112.0)
                            .hint_text("Rename item")
                            .font(egui::TextStyle::Monospace),
                    );
                });
            },
        );

        // Level cost display (MC `AnvilScreen` "Enchantment Cost").
        let (cost_text, color) = if state.too_expensive {
            ("Too Expensive!".to_string(), Color32::from_rgb(180, 60, 60))
        } else if state.cost > 0 {
            (
                format!("Enchantment Cost: {}", state.cost),
                Color32::from_rgb(120, 90, 40),
            )
        } else {
            ("Level Cost: 0".to_string(), crate::inventory_ui::TEXT_DARK)
        };
        ui.painter().text(
            egui::Pos2::new(px + 8.0, py + 60.0),
            egui::Align2::LEFT_TOP,
            cost_text,
            egui::FontId::proportional(10.0),
            color,
        );
        if let Some(lvl) = state.player_xp_level {
            ui.painter().text(
                egui::Pos2::new(px + 8.0, py + 72.0),
                egui::Align2::LEFT_TOP,
                format!("Your XP level: {}", lvl),
                egui::FontId::proportional(9.0),
                crate::inventory_ui::TEXT_DARK,
            );
        }

        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 84.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    // Sync inputs; recompute whenever they (or the name) change.
    let input_changed = container.slots[0].item != state.slots[0]
        || container.slots[1].item != state.slots[1];
    let output_taken = !state.output.is_empty() && container.slots[2].item.is_empty();
    if input_changed {
        state.slots[0] = container.slots[0].item.clone();
        state.slots[1] = container.slots[1].item.clone();
        state.recompute_with(reg, item_registry);
        container.slots[2].item = state.output.clone();
    } else if output_taken {
        // MC `AnvilMenu.removeItems`: consume one of each input.
        for s in state.slots.iter_mut() {
            if !s.is_empty() {
                s.count -= 1;
                if s.count <= 0 {
                    *s = ItemStack::empty();
                }
            }
        }
        container.slots[0].item = state.slots[0].clone();
        container.slots[1].item = state.slots[1].clone();
        state.recompute_with(reg, item_registry);
        container.slots[2].item = state.output.clone();
    }
    if !input_changed && !output_taken {
        // Name edits alone re-evaluate the cost (MC `AnvilScreen.onNameChanged`).
        state.recompute_with(reg, item_registry);
        container.slots[2].item = state.output.clone();
    }

    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }

    action
}

// ── Cartography table (MC CartographyTableScreen) ──────────────────────

/// Open cartography state: filled map + paper/glass pane in, map out.
pub struct MapState {
    pub slots: [ItemStack; 2],
    pub output: ItemStack,
    /// Preview scale of the output (server allocates the scaled data).
    pub output_scale: u8,
    /// Preview locked flag of the output (glass pane copy).
    pub output_locked: bool,
}

impl Default for MapState {
    fn default() -> Self {
        MapState {
            slots: [ItemStack::empty(), ItemStack::empty()],
            output: ItemStack::empty(),
            output_scale: 0,
            output_locked: false,
        }
    }
}

impl MapState {
    /// MC `CartographyTableMenu.createResult`: filled map + paper → zoomed
    /// copy (scale+1, capped at 4); filled map + glass pane → locked copy.
    /// The map data mutation itself (MC `MapItemSavedData.scaled` /
    /// `.locked`) happens server-side; the client shows the preview numbers.
    pub fn recompute(&mut self, maps: &[crate::server::maps::ClientMapData]) {
        let map = &self.slots[0];
        let mat = &self.slots[1];
        self.output = ItemStack::empty();
        self.output_scale = 0;
        self.output_locked = false;
        if map.is_empty() || mat.is_empty() || map.item.path() != "filled_map" {
            return;
        }
        let Some(map_id) = map.components.map_id() else { return };
        let Some(data) = maps.iter().find(|m| m.id == map_id) else {
            return;
        };
        let mat_path = mat.item.path();
        if mat_path == "paper" {
            if data.locked {
                // MC: locked maps cannot be extended.
                return;
            }
            self.output = map.clone();
            self.output_scale = (data.scale + 1).min(4);
        } else if mat_path.ends_with("glass_pane") {
            self.output = map.clone();
            self.output_locked = true;
            self.output_scale = data.scale;
        }
    }
}

/// Render the cartography table screen (MC `CartographyTableScreen`):
/// filled map + paper/glass pane in, map out. Taking the output consumes
/// only the paper/pane (the map stays — MC `CartographyTableMenu.removeItems`).
pub fn render_cartography_screen(
    ctx: &egui::Context,
    state: &mut MapState,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    maps: &[crate::server::maps::ClientMapData],
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(39);
    slots.push(Slot::new().with_stack(state.slots[0].clone())); // 0 map
    slots.push(Slot::new().with_stack(state.slots[1].clone())); // 1 paper/pane
    slots.push(Slot::output().with_stack(state.output.clone())); // 2 output
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 3;
    const HOTBAR_START: usize = 30;

    let action = container_frame(ctx, "Cartography Table", 176.0, 166.0, gui, Some("container/cartography_table"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `CartographyTableMenu`: map (15,15), paper (15,52), result (145,39).
        render_slot(ui, &mut container, 0, px + 15.0, py + 15.0, item_registry, icons);
        render_slot(ui, &mut container, 1, px + 15.0, py + 52.0, item_registry, icons);
        render_slot(ui, &mut container, 2, px + 145.0, py + 39.0, item_registry, icons);

        // Preview hint (MC shows the zoomed/locked map in the result slot).
        if !state.output.is_empty() {
            let hint = if state.output_locked {
                "Locked copy".to_string()
            } else {
                format!("Scale: {} (zoom out)", state.output_scale)
            };
            ui.painter().text(
                egui::Pos2::new(px + 98.0, py + 40.0),
                egui::Align2::LEFT_TOP,
                hint,
                egui::FontId::proportional(9.0),
                crate::inventory_ui::TEXT_DARK,
            );
        }

        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 84.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    let input_changed = container.slots[0].item != state.slots[0]
        || container.slots[1].item != state.slots[1];
    let output_taken = !state.output.is_empty() && container.slots[2].item.is_empty();
    if input_changed {
        state.slots[0] = container.slots[0].item.clone();
        state.slots[1] = container.slots[1].item.clone();
        state.recompute(maps);
        container.slots[2].item = state.output.clone();
    } else if output_taken {
        // Only the paper/pane is consumed; the map stays (MC removeItems).
        if !state.slots[1].is_empty() {
            state.slots[1].count -= 1;
            if state.slots[1].count <= 0 {
                state.slots[1] = ItemStack::empty();
            }
        }
        container.slots[1].item = state.slots[1].clone();
        state.recompute(maps);
        container.slots[2].item = state.output.clone();
    }

    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }

    action
}

// ── Smithing table (MC SmithingScreen) ─────────────────────────────────

/// Gems accepted for armor trims (MC `TrimMaterials` — the engine's trim
/// store is the `Trim` component; the actual armor rendering is a follow-up).
pub const TRIM_MATERIALS: &[&str] = &[
    "minecraft:diamond",
    "minecraft:emerald",
    "minecraft:redstone",
    "minecraft:lapis_lazuli",
    "minecraft:quartz",
    "minecraft:amethyst_shard",
    "minecraft:copper_ingot",
    "minecraft:gold_ingot",
    "minecraft:iron_ingot",
    "minecraft:netherite_ingot",
];

/// Open smithing state: template / base / addition in, result out.
pub struct SmithingState {
    pub slots: [ItemStack; 3],
    pub output: ItemStack,
}

impl Default for SmithingState {
    fn default() -> Self {
        SmithingState {
            slots: [ItemStack::empty(), ItemStack::empty(), ItemStack::empty()],
            output: ItemStack::empty(),
        }
    }
}

impl SmithingState {
    /// MC 1.21 smithing recipes, computed generically:
    /// - `UpgradeGearRecipe` (netherite_upgrade template): diamond armor/tool
    ///   + netherite ingot → the base with its `diamond_` prefix replaced by
    ///   `netherite_` (MC replaces the item, keeping components).
    /// - `SmithingTrimRecipe`: any template + armor + a `TRIM_MATERIALS` gem
    ///   → the base with a `Trim` component (material = gem, pattern =
    ///   template id).
    pub fn recompute(&mut self, reg: &metavox_core::item::ItemRegistry) {
        use metavox_core::component::{ComponentType, ComponentValue, TrimComponent};
        let template = &self.slots[0];
        let base = &self.slots[1];
        let addition = &self.slots[2];
        self.output = ItemStack::empty();
        if template.is_empty() || base.is_empty() || addition.is_empty() {
            return;
        }
        let tpl_path = template.item.path();
        if !tpl_path.contains("smithing_template") {
            return;
        }
        let base_path = base.item.path();
        let add_path = addition.item.path();

        // Netherite upgrade (MC `UpgradeGearRecipe`).
        if tpl_path == "netherite_upgrade_smithing_template"
            && base_path.starts_with("diamond_")
            && add_path == "netherite_ingot"
        {
            let new_id = format!("minecraft:netherite_{}", &base_path["diamond_".len()..]);
            if reg.get(&ItemId::new(&new_id)).is_some() {
                let mut out = base.clone();
                out.item = ItemId::new(&new_id);
                self.output = out;
                return;
            }
        }

        // Armor trim (MC `SmithingTrimRecipe`).
        let is_armor = [
            "_helmet", "_chestplate", "_leggings", "_boots",
        ]
        .iter()
        .any(|k| base_path.contains(k));
        if is_armor && TRIM_MATERIALS.contains(&addition.item.0.as_str()) {
            let mut out = base.clone();
            out.components.set(
                ComponentType::Trim,
                ComponentValue::Trim(TrimComponent {
                    material: addition.item.0.clone(),
                    pattern: template.item.0.clone(),
                    show_in_tooltip: true,
                }),
            );
            self.output = out;
        }
    }
}

/// Render the smithing table screen (MC `SmithingScreen`): template, base
/// and addition slots plus the result. Taking the result consumes all three
/// inputs (MC `SmithingMenu.removeItems`).
pub fn render_smithing_screen(
    ctx: &egui::Context,
    state: &mut SmithingState,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(40);
    slots.push(Slot::new().with_stack(state.slots[0].clone())); // 0 template
    slots.push(Slot::new().with_stack(state.slots[1].clone())); // 1 base
    slots.push(Slot::new().with_stack(state.slots[2].clone())); // 2 addition
    slots.push(Slot::output().with_stack(state.output.clone())); // 3 output
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 4;
    const HOTBAR_START: usize = 31;

    let action = container_frame(ctx, "Smithing Table", 176.0, 166.0, gui, Some("container/smithing_table"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `SmithingMenu` ItemCombiner slots: (8,48)/(26,48)/(44,48),
        // result (98,48).
        render_slot(ui, &mut container, 0, px + 8.0, py + 48.0, item_registry, icons);
        render_slot(ui, &mut container, 1, px + 26.0, py + 48.0, item_registry, icons);
        render_slot(ui, &mut container, 2, px + 44.0, py + 48.0, item_registry, icons);
        render_slot(ui, &mut container, 3, px + 98.0, py + 48.0, item_registry, icons);
        if container.slots[0].item.is_empty() {
            ui.painter().text(
                egui::Pos2::new(px + 8.0, py + 38.0),
                egui::Align2::LEFT_TOP,
                "No template",
                egui::FontId::proportional(8.0),
                Color32::from_rgb(120, 120, 120),
            );
        }
        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 84.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    let input_changed = container.slots[0].item != state.slots[0]
        || container.slots[1].item != state.slots[1]
        || container.slots[2].item != state.slots[2];
    let output_taken = !state.output.is_empty() && container.slots[3].item.is_empty();
    if input_changed {
        for i in 0..3 {
            state.slots[i] = container.slots[i].item.clone();
        }
        state.recompute(item_registry);
        container.slots[3].item = state.output.clone();
    } else if output_taken {
        // MC `SmithingMenu.removeItems`: all three inputs are consumed.
        for s in state.slots.iter_mut() {
            if !s.is_empty() {
                s.count -= 1;
                if s.count <= 0 {
                    *s = ItemStack::empty();
                }
            }
        }
        for i in 0..3 {
            container.slots[i].item = state.slots[i].clone();
        }
        state.recompute(item_registry);
        container.slots[3].item = state.output.clone();
    }

    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }

    action
}

// ── Crafter (MC CrafterScreen) ─────────────────────────────────────────

/// Open crafter state: the 9 grid slots + the computed preview (the server
/// `CrafterState` holds `triggered` / `crafting_ticks`; the result ejects on
/// a redstone pulse — MC `CrafterScreen` has no result slot).
pub struct CrafterUiState {
    pub slots: [ItemStack; 9],
    pub preview: ItemStack,
}

impl Default for CrafterUiState {
    fn default() -> Self {
        CrafterUiState {
            slots: std::array::from_fn(|_| ItemStack::empty()),
            preview: ItemStack::empty(),
        }
    }
}

impl CrafterUiState {
    /// Recompute the preview via the recipe manager (the same
    /// `find_crafting`/`assemble` path the crafting table uses).
    pub fn recompute(&mut self, recipes: &metavox_core::recipe::RecipeManager) {
        self.preview = recipes
            .find_crafting(&self.slots, 3, 3)
            .map(|r| recipes.assemble(r, &self.slots, 3))
            .unwrap_or_default();
    }
}

/// Render the crafter screen (MC `CrafterScreen`): 3×3 grid, a non-
/// interactive preview, and the "crafts on redstone pulse" note.
pub fn render_crafter_screen(
    ctx: &egui::Context,
    state: &mut CrafterUiState,
    player: &mut PlayerContainer,
    item_registry: &metavox_core::item::ItemRegistry,
    recipes: &metavox_core::recipe::RecipeManager,
    icons: Option<&crate::item_icons::ItemIcons>,
    gui: Option<&crate::gui_tex::GuiTex>,
) -> InventoryAction {
    let mut slots: Vec<Slot> = Vec::with_capacity(46);
    for i in 0..9 {
        slots.push(Slot::new().with_stack(state.slots[i].clone()));
    }
    for i in 0..27 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::INV_START + i].item.clone()));
    }
    for i in 0..9 {
        slots.push(Slot::new().with_stack(player.container.slots[PlayerContainer::HOTBAR_START + i].item.clone()));
    }
    let mut container = Container::new(slots);
    const INV_START: usize = 9;
    const HOTBAR_START: usize = 36;

    let action = container_frame(ctx, "Crafter", 176.0, 166.0, gui, Some("container/crafter"), |ui, origin| {
        let mut action = InventoryAction::None;
        let (px, py) = (origin.x, origin.y);
        // MC `CrafterMenu`: 3×3 grid at (29,17) 18px apart; result (134,35).
        for row in 0..3 {
            for col in 0..3 {
                render_slot(
                    ui,
                    &mut container,
                    row * 3 + col,
                    px + 29.0 + col as f32 * 18.0,
                    py + 17.0 + row as f32 * 18.0,
                    item_registry,
                    icons,
                );
            }
        }
        // Preview pane (MC `CrafterScreen` result slot at 134,35 — crafted
        // items eject on the redstone pulse; this is a read-only preview).
        let prev_rect = egui::Rect::from_min_size(
            egui::pos2(px + 134.0, py + 35.0),
            egui::vec2(SLOT_SIZE, SLOT_SIZE),
        );
        ui.painter().rect_filled(prev_rect, 0.0, Color32::from_rgb(139, 139, 139));
        if !state.preview.is_empty() {
            let color = crate::inventory_ui::item_color(&state.preview.item.0);
            ui.painter().rect_filled(prev_rect.shrink(2.0), 2.0, color);
        }
        ui.painter().text(
            egui::Pos2::new(px + 130.0, py + 46.0),
            egui::Align2::LEFT_TOP,
            "Preview",
            egui::FontId::proportional(8.0),
            crate::inventory_ui::TEXT_DARK,
        );
        ui.painter().text(
            egui::Pos2::new(px + 8.0, py + 76.0),
            egui::Align2::LEFT_TOP,
            "Crafts on redstone pulse",
            egui::FontId::proportional(9.0),
            crate::inventory_ui::TEXT_DARK,
        );

        render_player_slots(ui, &mut container, INV_START, HOTBAR_START, px + 8.0, py + 84.0, item_registry, icons);
        render_carried(ui, &container, icons);
        if esc_closes(ctx) {
            action = InventoryAction::Close;
        }
        action
    });

    let changed = (0..9).any(|i| container.slots[i].item != state.slots[i]);
    if changed {
        for i in 0..9 {
            state.slots[i] = container.slots[i].item.clone();
        }
        state.recompute(recipes);
    }
    for i in 0..27 {
        player.container.slots[PlayerContainer::INV_START + i].item = container.slots[INV_START + i].item.clone();
    }
    for i in 0..9 {
        player.container.slots[PlayerContainer::HOTBAR_START + i].item = container.slots[HOTBAR_START + i].item.clone();
    }

    action
}

// ── Data packs (MC DatapackLoadFailureScreen / datapack list) ──────────

/// Best-effort datapack list from `<world>/datapacks/*` on disk (MC lists
/// the enabled packs from `ServerPacksSource`; the engine's
/// `FunctionManager.datapacks` carries the server-side names).
pub fn datapacks_from_disk(world_dir: Option<&std::path::Path>) -> Vec<String> {
    let Some(dir) = world_dir else {
        return Vec::new();
    };
    let Ok(rd) = std::fs::read_dir(dir.join("datapacks")) else {
        return Vec::new();
    };
    let mut packs: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    packs.sort();
    packs
}

/// Render the data pack screen (MC `DatapackLoadFailureScreen` + the
/// datapack list): the enabled packs with a "Done" button. `packs` comes
/// from the routing pass (`FunctionManager.datapacks` or
/// `datapacks_from_disk`); an empty list shows the engine's empty state.
pub fn render_datapack_screen(
    ctx: &egui::Context,
    packs: &[String],
    prev: AppScreen,
) -> AppScreen {
    let mut out = AppScreen::DataPacks;
    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Data Packs").size(20.0).color(Color32::from_rgb(220, 220, 220)));
            });
            ui.add_space(12.0);
            let list_w = 320.0;
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::pos2((avail.x - list_w) / 2.0, 48.0),
                    egui::vec2(list_w, avail.y - 120.0),
                )),
                |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            if packs.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "No datapacks loaded.\n\nThe client has no datapack list yet — \
                                         pass the server FunctionManager.datapacks or \
                                         datapacks_from_disk().",
                                    )
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                                );
                            }
                            for p in packs {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("•").color(TEXT_MUTED));
                                    ui.label(RichText::new(p).size(13.0).color(TEXT_WHITE));
                                });
                            }
                        });
                },
            );
            let footer_y = avail.y - 28.0;
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::pos2((avail.x - BTN_WIDTH) / 2.0, footer_y),
                    egui::vec2(BTN_WIDTH, 24.0),
                )),
                |ui| {
                    ui.vertical_centered(|ui| {
                        if mc_button(ui, "Done", true).clicked() {
                            out = prev;
                        }
                    });
                },
            );
        });
    if esc_closes(ctx) {
        out = prev;
    }
    out
}

// ── Confirm dialog (MC ConfirmScreen) ──────────────────────────────────

// ── Sign edit (MC SignEditScreen / HangingSignEditScreen) ──────────────

/// Client state for the sign editor (MC `SignEditScreen`): the block being
/// edited, the 4 current lines and the original text (to detect edits —
/// Done with no changes skips the update packet).
pub struct SignEditState {
    pub pos: [i32; 3],
    pub lines: [String; 4],
    pub original: [String; 4],
}

impl SignEditState {
    pub fn new(pos: [i32; 3], lines: [String; 4]) -> Self {
        SignEditState {
            pos,
            original: lines.clone(),
            lines,
        }
    }

    /// Whether any line differs from the text the sign had when opened.
    pub fn changed(&self) -> bool {
        self.lines != self.original
    }
}

/// MC `SignEditScreen`: a 4-line text input over the sign block. Returns
/// `Some(AppScreen::Playing)` when Done or Cancel is pressed (the caller
/// sends `ServerCommand::SignUpdate` when `state.changed()`), `None` while
/// editing. The sign text is data-only — the board's rendered text pass is
/// a future mesher feature (see `synthetic_standing_sign_model`).
/// MC `CommandBlockEditScreen` — a single-line command input with
/// Done/Cancel (the conditional/auto toggles are stored server-side).
pub struct CommandBlockEditState {
    pub pos: [i32; 3],
    pub command: String,
    pub original: String,
}

impl CommandBlockEditState {
    pub fn new(pos: [i32; 3], command: String) -> Self {
        CommandBlockEditState {
            pos,
            original: command.clone(),
            command,
        }
    }

    pub fn changed(&self) -> bool {
        self.command != self.original
    }
}

pub fn render_command_block_edit_screen(
    ctx: &egui::Context,
    state: &mut CommandBlockEditState,
) -> Option<AppScreen> {
    let mut out = None;
    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.3);
                ui.label(RichText::new("Command Block").size(20.0).color(TEXT_WHITE));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Enter a command to run on redstone pulse")
                        .size(11.0)
                        .color(Color32::from_rgb(150, 150, 150)),
                );
                ui.add_space(12.0);
                let w = 420.0;
                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                        egui::pos2((ui.available_width() - w) / 2.0, ui.cursor().top()),
                        egui::vec2(w, 26.0),
                    )),
                    |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut state.command)
                                .font(egui::TextStyle::Monospace)
                                .desired_width(w),
                        );
                    },
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space((w - BTN_WIDTH) / 2.0);
                    if mc_button(ui, "Done", true).clicked() {
                        out = Some(AppScreen::Playing);
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_space((w - BTN_WIDTH) / 2.0);
                    if mc_button(ui, "Cancel", true).clicked() {
                        out = Some(AppScreen::Playing);
                    }
                });
            });
        });
    if esc_closes(ctx) {
        out = Some(AppScreen::Playing);
    }
    out
}

/// The action that closed the Structure edit screen (MC
/// `StructureBlockEditScreen` buttons). `Save`/`Load` map to
/// `ServerboundSetStructureBlockPacket` SAVE_AREA/LOAD_AREA; `Done` maps
/// to UPDATE_DATA (mode/name/offset/size/integrity persistence).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StructureEditAction {
    Save,
    Load,
    Done,
}

/// MC `StructureBlockEditScreen` (StructureBlockEditScreen.java:74-225):
/// mode buttons + name/offset/size/integrity inputs. `action` is set by the
/// Save/Load/Done buttons; the caller sends the matching
/// `ServerCommand`. `None` action = Cancel/Esc (nothing sent).
pub struct StructureEditState {
    pub pos: [i32; 3],
    /// `StructureMode` ordinal: 0=save, 1=load, 2=corner, 3=data.
    pub mode: u8,
    pub name: String,
    pub size: [i32; 3],
    pub offset: [i32; 3],
    pub integrity: f32,
    /// Numeric text buffers (parsed + clamped on action, MC
    /// `parseCoordinate` / `parseIntegrity`).
    size_x: String,
    size_y: String,
    size_z: String,
    offset_x: String,
    offset_y: String,
    offset_z: String,
    pub action: Option<StructureEditAction>,
}

impl StructureEditState {
    pub fn new(
        pos: [i32; 3],
        mode: u8,
        name: String,
        offset: [i32; 3],
        size: [i32; 3],
        integrity: f32,
    ) -> Self {
        StructureEditState {
            pos,
            mode,
            name,
            size,
            offset,
            integrity,
            size_x: size[0].to_string(),
            size_y: size[1].to_string(),
            size_z: size[2].to_string(),
            offset_x: offset[0].to_string(),
            offset_y: offset[1].to_string(),
            offset_z: offset[2].to_string(),
            action: None,
        }
    }
}

/// Parse an int text field — MC `parseCoordinate` (bad input → `default`),
/// then clamp to MC's `MAX_SIZE_PER_AXIS` / `MAX_OFFSET_PER_AXIS` ranges.
fn parse_clamped(text: &str, default: i32, min: i32, max: i32) -> i32 {
    text.trim().parse::<i32>().unwrap_or(default).clamp(min, max)
}

const STRUCTURE_MODES: [&str; 4] = ["Save", "Load", "Corner", "Data"];

/// Render the Structure block editor (MC `StructureBlockEditScreen`).
/// Returns `Some(AppScreen::Playing)` when any button or Esc closes the
/// screen (`state.action` tells the caller what to send), `None` while
/// editing.
pub fn render_structure_edit_screen(
    ctx: &egui::Context,
    state: &mut StructureEditState,
) -> Option<AppScreen> {
    let mut out = None;
    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.12);
                ui.label(RichText::new("Structure Block").size(20.0).color(TEXT_WHITE));
                ui.label(
                    RichText::new(format!("MODE: {}", STRUCTURE_MODES[state.mode as usize]))
                        .size(12.0)
                        .color(Color32::from_rgb(150, 150, 150)),
                );
                ui.add_space(8.0);
                let w = 420.0;
                // Mode buttons (MC `CycleButton` over `StructureMode`).
                ui.horizontal(|ui| {
                    ui.add_space((w - 4.0 * BTN_WIDTH - 3.0 * BTN_SPACING) / 2.0);
                    for (i, label) in STRUCTURE_MODES.iter().enumerate() {
                        if mc_button(ui, label, state.mode as usize != i).clicked() {
                            state.mode = i as u8;
                        }
                    }
                });
                ui.add_space(8.0);
                // Name (MC `nameEdit`, max 128 chars).
                ui.horizontal(|ui| {
                    ui.add_space((w - 300.0) / 2.0);
                    ui.label(RichText::new("Name").size(12.0).color(TEXT_MUTED));
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut state.name)
                            .desired_width(300.0)
                            .char_limit(128),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        state.action = Some(StructureEditAction::Done);
                        out = Some(AppScreen::Playing);
                    }
                });
                ui.add_space(6.0);
                if state.mode == 0 || state.mode == 1 {
                    // Position (offset) — MC `posXEdit/posYEdit/posZEdit`.
                    ui.label(RichText::new("Position").size(12.0).color(TEXT_MUTED));
                    ui.horizontal(|ui| {
                        ui.add_space((w - 3.0 * 80.0 - 2.0 * BTN_SPACING) / 2.0);
                        for text in [
                            &mut state.offset_x,
                            &mut state.offset_y,
                            &mut state.offset_z,
                        ] {
                            ui.add(
                                egui::TextEdit::singleline(text)
                                    .desired_width(80.0)
                                    .char_limit(15),
                            );
                        }
                    });
                    ui.add_space(4.0);
                    if state.mode == 0 {
                        // Size (MC `sizeXEdit/...` — SAVE mode only).
                        ui.label(RichText::new("Size").size(12.0).color(TEXT_MUTED));
                        ui.horizontal(|ui| {
                            ui.add_space((w - 3.0 * 80.0 - 2.0 * BTN_SPACING) / 2.0);
                            for text in [
                                &mut state.size_x,
                                &mut state.size_y,
                                &mut state.size_z,
                            ] {
                                ui.add(
                                    egui::TextEdit::singleline(text)
                                        .desired_width(80.0)
                                        .char_limit(15),
                                );
                            }
                        });
                        ui.add_space(6.0);
                        // Save (MC `saveButton`, visible in SAVE mode).
                        ui.horizontal(|ui| {
                            ui.add_space((w - BTN_WIDTH) / 2.0);
                            if mc_button(ui, "Save", true).clicked() {
                                state.action = Some(StructureEditAction::Save);
                                out = Some(AppScreen::Playing);
                            }
                        });
                    } else {
                        // Integrity (MC `integrityEdit` — LOAD mode only).
                        ui.label(RichText::new("Integrity").size(12.0).color(TEXT_MUTED));
                        ui.horizontal(|ui| {
                            ui.add_space((w - 200.0) / 2.0);
                            ui.add(egui::Slider::new(&mut state.integrity, 0.0..=1.0).text(""));
                        });
                        ui.add_space(6.0);
                        // Load (MC `loadButton`, visible in LOAD mode).
                        ui.horizontal(|ui| {
                            ui.add_space((w - BTN_WIDTH) / 2.0);
                            if mc_button(ui, "Load", true).clicked() {
                                state.action = Some(StructureEditAction::Load);
                                out = Some(AppScreen::Playing);
                            }
                        });
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space((w - 2.0 * BTN_WIDTH - BTN_SPACING) / 2.0);
                    if mc_button(ui, "Done", true).clicked() {
                        state.action = Some(StructureEditAction::Done);
                        out = Some(AppScreen::Playing);
                    }
                    if mc_button(ui, "Cancel", true).clicked() {
                        out = Some(AppScreen::Playing);
                    }
                });
            });
        });
    // Parse + clamp the numeric fields when leaving (MC `sendToServer`
    // parses the edits; bad input → 0, then the server clamps to the MC
    // ranges — the values shown next open are the stored ones).
    if out.is_some() {
        state.size = [
            parse_clamped(&state.size_x, 0, 0, 48),
            parse_clamped(&state.size_y, 0, 0, 48),
            parse_clamped(&state.size_z, 0, 0, 48),
        ];
        state.offset = [
            parse_clamped(&state.offset_x, 0, -48, 48),
            parse_clamped(&state.offset_y, 0, -48, 48),
            parse_clamped(&state.offset_z, 0, -48, 48),
        ];
    }
    if esc_closes(ctx) {
        out = Some(AppScreen::Playing);
    }
    out
}

/// MC `JigsawBlockEditScreen` (JigsawBlockEditScreen.java:21-120): pool,
/// name, target text fields + joint toggle + Done. `action` is set by Done
/// (→ `ServerCommand::JigsawUpdate`); Cancel/Esc send nothing.
pub struct JigsawEditState {
    pub pos: [i32; 3],
    pub name: String,
    pub target: String,
    pub pool: String,
    /// "rollable" | "aligned" (MC `JointType`).
    pub joint: String,
    pub action: Option<()>,
}

impl JigsawEditState {
    pub fn new(pos: [i32; 3], name: String, target: String, pool: String, joint: String) -> Self {
        JigsawEditState {
            pos,
            name,
            target,
            pool,
            joint,
            action: None,
        }
    }
}

/// Render the Jigsaw block editor (MC `JigsawBlockEditScreen`). Returns
/// `Some(AppScreen::Playing)` when Done/Cancel/Esc closes the screen
/// (`state.action` is set by Done), `None` while editing.
pub fn render_jigsaw_edit_screen(
    ctx: &egui::Context,
    state: &mut JigsawEditState,
) -> Option<AppScreen> {
    let mut out = None;
    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.12);
                ui.label(RichText::new("Jigsaw Block").size(20.0).color(TEXT_WHITE));
                ui.label(
                    RichText::new("Fields are stored for structure generation")
                        .size(11.0)
                        .color(Color32::from_rgb(150, 150, 150)),
                );
                ui.add_space(10.0);
                let w = 420.0;
                // MC `poolEdit` first, then name, then target.
                for (label, text) in [
                    ("Pool", &mut state.pool),
                    ("Name", &mut state.name),
                    ("Target", &mut state.target),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_space((w - 300.0) / 2.0);
                        ui.label(RichText::new(label).size(12.0).color(TEXT_MUTED));
                        ui.add(
                            egui::TextEdit::singleline(text)
                                .desired_width(300.0)
                                .char_limit(128),
                        );
                    });
                    ui.add_space(4.0);
                }
                ui.add_space(4.0);
                // Joint toggle (MC `CycleButton<JointType>`).
                ui.label(RichText::new("Joint").size(12.0).color(TEXT_MUTED));
                ui.horizontal(|ui| {
                    ui.add_space((w - 2.0 * BTN_WIDTH - BTN_SPACING) / 2.0);
                    if mc_button(ui, "Rollable", state.joint != "rollable").clicked() {
                        state.joint = "rollable".to_string();
                    }
                    if mc_button(ui, "Aligned", state.joint != "aligned").clicked() {
                        state.joint = "aligned".to_string();
                    }
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space((w - 2.0 * BTN_WIDTH - BTN_SPACING) / 2.0);
                    if mc_button(ui, "Done", true).clicked() {
                        state.action = Some(());
                        out = Some(AppScreen::Playing);
                    }
                    if mc_button(ui, "Cancel", true).clicked() {
                        out = Some(AppScreen::Playing);
                    }
                });
            });
        });
    if esc_closes(ctx) {
        out = Some(AppScreen::Playing);
    }
    out
}

pub fn render_sign_edit_screen(ctx: &egui::Context, state: &mut SignEditState) -> Option<AppScreen> {
    let mut out = None;
    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.18);
                ui.label(RichText::new("Edit Sign").size(20.0).color(TEXT_WHITE));
                ui.add_space(12.0);
                let w = 300.0;
                ui.allocate_new_ui(
                    egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                        egui::pos2((ui.available_width() - w) / 2.0, ui.cursor().top()),
                        egui::vec2(w, 26.0 * 4.0 + 8.0),
                    )),
                    |ui| {
                        for line in state.lines.iter_mut() {
                            ui.add(
                                egui::TextEdit::singleline(line)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(w),
                            );
                        }
                    },
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space((w - BTN_WIDTH) / 2.0);
                    if mc_button(ui, "Done", true).clicked() {
                        out = Some(AppScreen::Playing);
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_space((w - BTN_WIDTH) / 2.0);
                    if mc_button(ui, "Cancel", true).clicked() {
                        out = Some(AppScreen::Playing);
                    }
                });
            });
        });
    if esc_closes(ctx) {
        out = Some(AppScreen::Playing);
    }
    out
}

/// Generic confirm dialog (MC `ConfirmScreen`): a title, a message and
/// yes/no buttons. Returns `Some(true)` / `Some(false)` once a button (or
/// Esc) is clicked and `None` while open.
pub fn render_confirm_screen(
    ctx: &egui::Context,
    title: &str,
    message: &str,
    yes: &str,
    no: &str,
) -> Option<bool> {
    let mut result = None;
    egui::CentralPanel::default()
        .frame(Frame {
            fill: Color32::from_rgba_premultiplied(0, 0, 0, 180),
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            let panel_w = 300.0;
            let panel_h = 110.0;
            let px = (avail.x - panel_w) / 2.0;
            let py = (avail.y - panel_h) / 2.0;
            let rect = egui::Rect::from_min_size(egui::pos2(px, py), egui::vec2(panel_w, panel_h));
            ui.painter().rect_filled(rect, 3.0, BG_PANEL);
            ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, Color32::from_rgb(90, 90, 90)));
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::pos2(px + 12.0, py + 12.0),
                    egui::vec2(panel_w - 24.0, 26.0),
                )),
                |ui| {
                    ui.label(RichText::new(title).size(16.0).color(TEXT_WHITE).strong());
                },
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::pos2(px + 12.0, py + 42.0),
                    egui::vec2(panel_w - 24.0, 40.0),
                )),
                |ui| {
                    ui.label(RichText::new(message).size(12.0).color(TEXT_MUTED));
                },
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::pos2(px + 12.0, py + panel_h - 30.0),
                    egui::vec2(panel_w - 24.0, 20.0),
                )),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                        let w = (panel_w - 24.0 - 8.0) / 2.0;
                        let yes_r = small_button(ui, yes, true, w);
                        let no_r = small_button(ui, no, true, w);
                        if yes_r.clicked() {
                            result = Some(true);
                        }
                        if no_r.clicked() {
                            result = Some(false);
                        }
                    });
                },
            );
        });
    if result.is_none() && esc_closes(ctx) {
        result = Some(false);
    }
    result
}

// ── Telemetry (Options → Telemetry Data...) ────────────────────────────

/// Draw the telemetry event table (id, time, properties) — the content
/// shared by the Options sub-page and the standalone screen.
fn telemetry_event_table(ui: &mut egui::Ui, events: &[crate::telemetry::TelemetryEvent], width: f32) {
    let painter = ui.painter();
    let mut y = 0.0;
    painter.text(
        egui::pos2(0.0, y),
        egui::Align2::LEFT_TOP,
        "Recent telemetry events (recorded locally, never transmitted):",
        egui::FontId::proportional(11.0),
        TEXT_MUTED,
    );
    y += 16.0;
    if events.is_empty() {
        painter.text(
            egui::pos2(0.0, y),
            egui::Align2::LEFT_TOP,
            "No events recorded yet.",
            egui::FontId::proportional(11.0),
            TEXT_DIM,
        );
        return;
    }
    let mut shown = 0;
    for ev in events.iter().rev().take(20) {
        let props: Vec<String> = ev
            .properties
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let time = format_time(ev.time);
        painter.text(
            egui::pos2(0.0, y),
            egui::Align2::LEFT_TOP,
            format!("{}  {}", time, ev.id),
            egui::FontId::proportional(10.0),
            TEXT_WHITE,
        );
        painter.text(
            egui::pos2(12.0, y + 11.0),
            egui::Align2::LEFT_TOP,
            props.join(", "),
            egui::FontId::proportional(9.0),
            TEXT_DIM,
        );
        y += 26.0;
        shown += 1;
        if y > width * 2.0 {
            break;
        }
    }
    let _ = shown;
}

/// HH:MM:SS from a unix timestamp (the table's time column).
fn format_time(unix: u64) -> String {
    let secs = unix % 86400;
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
}

/// The Telemetry options sub-page (MC Options → Telemetry Data...):
/// the consent toggle (bound to `octx.telemetry_enabled`) and the recent
/// events table.
fn render_telemetry_page(ui: &mut egui::Ui, octx: &mut OptionsCtx, _opts: &mut crate::options::Options) {
    opt_row(ui, |ui| {
        opt_toggle(ui, "Telemetry Data", &mut octx.telemetry_enabled, OPT_BIG_W);
    });
    ui.add_space(8.0);
    telemetry_event_table(ui, &octx.telemetry_events, OPT_BIG_W);
}

/// Standalone telemetry screen (usable outside Options): consent toggle +
/// recent events table. Returns `true` when closed (Done / Esc).
pub fn render_telemetry_screen(
    ctx: &egui::Context,
    enabled: &mut bool,
    events: &[crate::telemetry::TelemetryEvent],
) -> bool {
    let mut closed = false;
    egui::CentralPanel::default()
        .frame(Frame {
            fill: BG_DARK,
            ..Default::default()
        })
        .show(ctx, |ui| {
            let avail = ui.available_size();
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("Telemetry Data")
                        .size(20.0)
                        .color(Color32::from_rgb(220, 220, 220)),
                );
            });
            ui.add_space(10.0);
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::pos2((avail.x - OPT_BIG_W) / 2.0, 44.0),
                    egui::vec2(OPT_BIG_W, OPT_H),
                )),
                |ui| {
                    mc_toggle(ui, "Telemetry Data", enabled);
                },
            );
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::pos2((avail.x - OPT_BIG_W) / 2.0, 76.0),
                    egui::vec2(OPT_BIG_W, avail.y - 120.0),
                )),
                |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            telemetry_event_table(ui, events, OPT_BIG_W);
                        });
                },
            );
            let footer_y = avail.y - 28.0;
            ui.allocate_new_ui(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::pos2((avail.x - BTN_WIDTH) / 2.0, footer_y),
                    egui::vec2(BTN_WIDTH, 24.0),
                )),
                |ui| {
                    ui.vertical_centered(|ui| {
                        if mc_button(ui, "Done", true).clicked() {
                            closed = true;
                        }
                    });
                },
            );
        });
    if esc_closes(ctx) {
        closed = true;
    }
    closed
}

// ── Visual narrator (MC `NarratorStatus` screen reader stand-in) ───────

/// Narrator popup state: the last spoken message and its remaining
/// display time (the follow-up pass feeds chat/system messages in).
pub struct NarratorState {
    pub text: String,
    pub remaining: f32,
}

impl Default for NarratorState {
    fn default() -> Self {
        NarratorState {
            text: String::new(),
            remaining: 0.0,
        }
    }
}

/// Visual narrator: while `text` is provided (or within 3 s of the last
/// message), draw a "🔊 Narrator: <message>" line at the top of the screen.
/// Call once per frame with the latest chat/system message when the
/// `NarratorStatus` mode narrates it (see `NarratorStatus::narrates_chat` /
/// `narrates_system`).
pub fn render_narrator(ctx: &egui::Context, state: &mut NarratorState, text: Option<&str>) {
    if let Some(t) = text {
        if !t.is_empty() {
            state.text = t.to_string();
            state.remaining = 3.0;
        }
    }
    if state.remaining <= 0.0 || state.text.is_empty() {
        return;
    }
    let dt = ctx.input(|i| i.stable_dt).min(0.1);
    state.remaining -= dt;
    let screen = ctx.screen_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("narrator"),
    ));
    let line = format!("🔊 Narrator: {}", state.text);
    let alpha = (state.remaining / 0.5).clamp(0.0, 1.0) * 0.85;
    let rect = egui::Rect::from_min_size(
        egui::pos2(screen.center().x - 180.0, screen.min.y + 6.0),
        egui::vec2(360.0, 22.0),
    );
    painter.rect_filled(
        rect,
        4.0,
        Color32::from_rgba_unmultiplied(20, 20, 24, (alpha * 255.0) as u8),
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        line,
        egui::FontId::proportional(13.0),
        Color32::from_rgba_unmultiplied(255, 255, 255, (alpha * 255.0) as u8),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_core::item::{ItemId, ItemRegistry};

    fn item_reg() -> ItemRegistry {
        ItemRegistry::new()
    }

    fn empty_enchant() -> metavox_core::enchant::EnchantmentRegistry {
        metavox_core::enchant::EnchantmentRegistry::empty()
    }

    #[test]
    fn creative_tab_classification() {
        let r = item_reg();
        let get = |id: &str| {
            let i = ItemId::new(id);
            (i.clone(), r.get(&i).expect("registered"))
        };
        let (stone, p) = get("minecraft:stone");
        assert_eq!(creative_tab(&stone, p), 0, "stone → Building Blocks");
        let (sword, p) = get("minecraft:diamond_sword");
        assert_eq!(creative_tab(&sword, p), 7, "diamond_sword → Combat");
        let (apple, p) = get("minecraft:apple");
        assert_eq!(creative_tab(&apple, p), 5, "apple → Food");
        let (stick, p) = get("minecraft:stick");
        assert_eq!(creative_tab(&stick, p), 8, "stick → Ingredients");
        let (egg, p) = get("minecraft:zombie_spawn_egg");
        assert_eq!(creative_tab(&egg, p), 9, "spawn egg → Spawn Eggs");
        let (minecart, p) = get("minecraft:minecart");
        assert_eq!(creative_tab(&minecart, p), 3, "minecart → Transportation");
    }

    #[test]
    fn anvil_rename_repair_and_combine() {
        let r = item_reg();
        let mut st = AnvilState::default();
        let mut sword = ItemStack::new(ItemId::new("minecraft:diamond_sword"), 1);
        sword.set_damage(500);
        st.slots[0] = sword.clone();
        st.name_input = "Excalibur".into();
        st.recompute_with(&empty_enchant(), &r);
        assert_eq!(st.cost, 1, "rename costs 1 level");
        assert!(!st.output.is_empty());
        assert_eq!(
            st.output
                .components
                .get_str(metavox_core::component::ComponentType::CustomName),
            Some("Excalibur")
        );

        // Repair: diamond repairs diamond tools (25% of max per unit).
        st.name_input.clear();
        st.slots[1] = ItemStack::new(ItemId::new("minecraft:diamond"), 4);
        st.recompute_with(&empty_enchant(), &r);
        let sword_max = r
            .get(&ItemId::new("minecraft:diamond_sword"))
            .map(|p| p.durability as i32)
            .unwrap_or(0);
        let restored = (sword_max / 4).max(1) * 4;
        assert_eq!(st.output.component_damage(), (500 - restored).max(0));
        // Two diamonds restore 500 damage (390 each) → 2 levels (MC charges
        // one level per repair material used).
        assert_eq!(st.cost, 2, "repair costs one level per material used");

        // Combine: two damaged identical swords merge durability + cost.
        let mut st2 = AnvilState::default();
        let mut a = ItemStack::new(ItemId::new("minecraft:diamond_sword"), 1);
        a.set_damage(100);
        let mut b = ItemStack::new(ItemId::new("minecraft:diamond_sword"), 1);
        b.set_damage(200);
        st2.slots[0] = a.clone();
        st2.slots[1] = b.clone();
        st2.recompute_with(&empty_enchant(), &r);
        let maxd = sword_max;
        assert_eq!(st2.output.component_damage(), (100 + 200 + maxd / 10).min(maxd));
        assert!(st2.cost >= 1);
    }

    #[test]
    fn cartography_paper_zooms_glass_locks() {
        use metavox_core::component::{ComponentType, ComponentValue};
        let r = item_reg();
        let map_data = crate::server::maps::ClientMapData {
            id: 7,
            scale: 1,
            locked: false,
            version: 0,
            colors_dirty: false,
            colors: Vec::new(),
            decorations_dirty: false,
            decorations: Vec::new(),
        };
        let mut filled = ItemStack::new(ItemId::new("minecraft:filled_map"), 1);
        filled
            .components
            .set(ComponentType::MapId, ComponentValue::MapId(7));

        let mut st = MapState::default();
        st.slots[0] = filled.clone();
        st.slots[1] = ItemStack::new(ItemId::new("minecraft:paper"), 1);
        st.recompute(&[map_data.clone()]);
        assert!(!st.output.is_empty());
        assert_eq!(st.output_scale, 2, "paper zooms out one scale");
        assert!(!st.output_locked);

        st.slots[1] = ItemStack::new(ItemId::new("minecraft:glass_pane"), 1);
        st.recompute(&[map_data]);
        assert!(!st.output.is_empty());
        assert!(st.output_locked, "glass pane locks the copy");
        assert_eq!(st.output_scale, 1);

        let _ = r;
    }

    #[test]
    fn smithing_upgrade_and_trim() {
        use metavox_core::component::{ComponentType, ComponentValue};
        let r = item_reg();

        // Netherite upgrade: diamond tool → netherite tool.
        let mut st = SmithingState::default();
        st.slots[0] = ItemStack::new(ItemId::new("minecraft:netherite_upgrade_smithing_template"), 1);
        st.slots[1] = ItemStack::new(ItemId::new("minecraft:diamond_sword"), 1);
        st.slots[2] = ItemStack::new(ItemId::new("minecraft:netherite_ingot"), 1);
        st.recompute(&r);
        assert_eq!(st.output.item, ItemId::new("minecraft:netherite_sword"));

        // Trim: template + armor + gem → Trim component.
        let mut st2 = SmithingState::default();
        st2.slots[0] = ItemStack::new(ItemId::new("minecraft:sentry_armor_trim_smithing_template"), 1);
        st2.slots[1] = ItemStack::new(ItemId::new("minecraft:diamond_helmet"), 1);
        st2.slots[2] = ItemStack::new(ItemId::new("minecraft:redstone"), 1);
        st2.recompute(&r);
        assert!(!st2.output.is_empty());
        match st2.output.components.get(ComponentType::Trim) {
            Some(ComponentValue::Trim(t)) => {
                assert_eq!(t.material, "minecraft:redstone");
                assert_eq!(t.pattern, "minecraft:sentry_armor_trim_smithing_template");
            }
            other => panic!("expected Trim component, got {:?}", other.map(|_| ())),
        }
    }

    #[test]
    fn crafter_preview_uses_recipe_manager() {
        use metavox_core::recipe::{Ingredient, Recipe, RecipeManager};
        let mut rm = RecipeManager::empty();
        rm.add(
            "test:stone_to_cobble",
            Recipe::Shaped {
                width: 1,
                height: 1,
                pattern: vec![Ingredient::Item(ItemId::new("minecraft:stone"))],
                result: ItemStack::new(ItemId::new("minecraft:cobblestone"), 1),
                group: String::new(),
            },
        );
        let mut st = CrafterUiState::default();
        st.slots[0] = ItemStack::new(ItemId::new("minecraft:stone"), 1);
        st.recompute(&rm);
        assert_eq!(st.preview.item, ItemId::new("minecraft:cobblestone"));
    }
}

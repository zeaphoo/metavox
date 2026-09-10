//! HUD overlay — mirrors MC's `Gui` class rendering.
//!
//! Renders crosshair, hotbar, health, hunger, armor, experience, and air
//! bubbles using egui's painter API.

use egui::{Color32, Painter, Pos2, Rect, Stroke};
use metavox_core::scoreboard::{BossBarColor, BossBarOverlay};

/// Player state needed by the HUD.
pub struct HudState<'a> {
    pub health: f32,
    pub max_health: f32,
    pub absorption: f32,
    pub food_level: i32,
    pub saturation: f32,
    pub armor: i32,
    pub level: i32,
    pub xp_progress: f32,
    pub air_supply: i32,
    pub max_air: i32,
    pub selected_hotbar: usize,
    pub hotbar_items: &'a [metavox_core::item::ItemStack],
    /// Remaining durability fraction (0..1) per hotbar slot; negative = not damageable.
    pub hotbar_durability: &'a [f32],
    /// MC `ItemCooldowns.getCooldownPercent` per hotbar slot (0 = ready).
    pub hotbar_cooldowns: &'a [f32],
    /// MC `Player.getAttackStrengthScale` (0..1) for the attack indicator.
    pub attack_strength: f32,
    /// Item icon atlas (MC item textures) — the HUD draws real icons like
    /// the inventory screens; `None` falls back to colored squares.
    pub icons: Option<&'a crate::item_icons::ItemIcons>,
    pub game_mode: u8,
    pub is_riding: bool,
    /// Active `/title` text (MC `TitleComponent` overlay).
    pub title_main: &'a str,
    pub title_sub: &'a str,
    /// Current fade alpha for the title (0..1).
    pub title_alpha: f32,
    /// Active raid boss bar (MC `ServerBossEvent` red NOTCHED_10 bar).
    pub raid_bar: Option<&'a crate::server::raid::RaidBarState>,
    /// Scoreboard sidebar (MC `Gui.renderScoreboardSidebar`): (header,
    /// (formatted name, formatted value, team color) rows, top-15 sorted).
    pub sidebar: Option<(String, Vec<(String, String, Option<String>)>)>,
    /// Custom bossbars (MC `BossHealthOverlay` events).
    pub bossbars: &'a [metavox_core::scoreboard::BossBar],
    /// Active subtitles (MC `Gui` subtitle list): (text, remaining seconds).
    pub subtitles: &'a [(String, f32)],
}

const SLOT_SIZE: f32 = 20.0;
const SLOT_SPACING: f32 = 0.0;
const HOTBAR_SLOTS: usize = 9;
const ICON_SIZE: f32 = 9.0;

/// Colors matching MC's palette.
const HOTBAR_BG: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 180);
const HOTBAR_BORDER: Color32 = Color32::from_rgb(255, 255, 255);
const SLOT_SELECTED_BORDER: Color32 = Color32::WHITE;
const HEALTH_FULL: Color32 = Color32::from_rgb(255, 0, 0);
const HEALTH_HALF: Color32 = Color32::from_rgb(200, 0, 0);
const HEALTH_BG: Color32 = Color32::from_rgb(40, 0, 0);
const HUNGER_FULL: Color32 = Color32::from_rgb(180, 120, 40);
const HUNGER_BG: Color32 = Color32::from_rgb(40, 20, 0);
const ARMOR_COLOR: Color32 = Color32::from_rgb(200, 200, 200);
const XP_GREEN: Color32 = Color32::from_rgb(128, 255, 32);
const XP_BAR_BG: Color32 = Color32::from_rgb(0, 0, 0);
const AIR_COLOR: Color32 = Color32::from_rgb(100, 180, 255);
const CROSSHAIR_COLOR: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 200);

/// Render the full HUD overlay.
pub fn render_hud(painter: &Painter, screen: Rect, state: &HudState) {
    let cx = screen.center().x;
    let bottom = screen.max.y;

    render_crosshair(painter, screen.center());

    let hotbar_y = bottom - 24.0;
    let hotbar_x = cx - (HOTBAR_SLOTS as f32 * SLOT_SIZE) / 2.0;

    render_hotbar(painter, hotbar_x, hotbar_y, state);

    let bars_y = hotbar_y - 12.0;
    render_health(painter, hotbar_x, bars_y, state);
    render_hunger(painter, hotbar_x, bars_y, state);
    render_armor(painter, hotbar_x, bars_y - 10.0, state);
    render_xp_bar(painter, hotbar_x, hotbar_y - 4.0, state);
    render_air(painter, hotbar_x, bars_y - 20.0, state);
    render_title(painter, screen, state);
    render_bossbars(painter, screen, state);
    render_sidebar(painter, screen, state);
    render_subtitles(painter, screen, state);
}

// ── Boss bars (MC `BossHealthOverlay`) ──────────────────────────────────────

/// Base colors of the boss bar sprites (boss_bar/<color>_progress.png).
const BOSS_BAR_COLORS: [Color32; 7] = [
    Color32::from_rgb(185, 0, 144),   // pink
    Color32::from_rgb(0, 143, 185),   // blue
    Color32::from_rgb(185, 42, 0),    // red
    Color32::from_rgb(22, 185, 0),    // green
    Color32::from_rgb(182, 185, 0),   // yellow
    Color32::from_rgb(97, 0, 185),    // purple
    Color32::from_rgb(185, 185, 185), // white
];

/// Progress-sprite horizontal runs: (x0, x1, brightness factor of the base
/// color) per row, from boss_bar/red_progress.png. Rows y0 and y4 (rounded
/// corners) are identical.
const BAR_PROGRESS_SHAPE: [&[(i32, i32, f32)]; 5] = [
    &[(1, 1, 0.243), (2, 3, 0.324), (4, 176, 0.400), (177, 178, 0.324), (179, 180, 0.243)],
    &[(0, 0, 0.243), (1, 1, 0.595), (2, 179, 1.276), (180, 180, 0.670), (181, 181, 0.243)],
    &[
        (0, 0, 0.243),
        (1, 1, 0.741),
        (2, 176, 1.000),
        (177, 177, 1.022),
        (178, 179, 0.935),
        (180, 180, 0.741),
        (181, 181, 0.243),
    ],
    &[(0, 0, 0.243), (1, 1, 0.622), (2, 179, 0.757), (180, 180, 0.595), (181, 181, 0.243)],
    &[(1, 1, 0.243), (2, 3, 0.324), (4, 176, 0.400), (177, 178, 0.324), (179, 180, 0.243)],
];

/// Background-sprite horizontal runs (boss_bar/<color>_background.png) —
/// the dark, empty bar rendered under the progress fill.
const BAR_BACKGROUND_SHAPE: [&[(i32, i32, f32)]; 5] = [
    &[(1, 180, 0.205)],
    &[
        (0, 0, 0.205),
        (1, 1, 0.470),
        (2, 2, 0.422),
        (3, 178, 0.395),
        (179, 179, 0.422),
        (180, 180, 0.470),
        (181, 181, 0.205),
    ],
    &[
        (0, 0, 0.205),
        (1, 1, 0.395),
        (2, 2, 0.346),
        (3, 178, 0.308),
        (179, 179, 0.346),
        (180, 180, 0.395),
        (181, 181, 0.205),
    ],
    &[
        (0, 0, 0.205),
        (1, 1, 0.470),
        (2, 2, 0.422),
        (3, 178, 0.395),
        (179, 179, 0.422),
        (180, 180, 0.470),
        (181, 181, 0.205),
    ],
    &[(1, 180, 0.205)],
];

const NOTCH_MAIN: Color32 = Color32::from_rgba_premultiplied(2, 2, 2, 128);
const NOTCH_AA: Color32 = Color32::from_rgba_premultiplied(2, 2, 2, 64);

fn boss_bar_color(c: BossBarColor) -> Color32 {
    BOSS_BAR_COLORS[c as usize]
}

/// Draw one 182-wide boss bar layer (background or progress) at (x, y),
/// scaled to `w` screen pixels like MC `blitSprite(..., w, 5, ...)`.
fn draw_bar_layer(painter: &Painter, x: f32, y: f32, w: f32, base: Color32, shape: &[&[(i32, i32, f32)]; 5]) {
    let scale = w / 182.0;
    for (row, runs) in shape.iter().enumerate() {
        for &(x0, x1, f) in runs.iter() {
            let a = x + x0 as f32 * scale;
            let b = x + (x1 as f32 + 1.0) * scale;
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(a, y + row as f32), Pos2::new(b, y + row as f32 + 1.0)),
                0.0,
                Color32::from_rgb(
                    (base.r() as f32 * f) as u8,
                    (base.g() as f32 * f) as u8,
                    (base.b() as f32 * f) as u8,
                ),
            );
        }
    }
}

/// Draw the notch overlay (boss_bar/notched_<n>_*.png) over the bar at
/// (x, y), scaled to `w`. Notch lines sit at floor(182*i/n); the exact
/// center notch (i = n/2 → 91) is two pixels wide, with anti-aliased
/// neighbors, matching the sprites.
fn draw_bar_notches(painter: &Painter, x: f32, y: f32, w: f32, n: i32) {
    let scale = w / 182.0;
    let px = |tx: i32, color: Color32| {
        let sx = x + tx as f32 * scale;
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(sx, y), Pos2::new(sx + scale, y + 5.0)),
            0.0,
            color,
        );
    };
    for i in 1..n {
        let pos = (182 * i) / n;
        if (182 * i) % n == 0 && pos == 91 {
            px(89, NOTCH_AA);
            px(90, NOTCH_MAIN);
            px(91, NOTCH_MAIN);
            px(92, NOTCH_AA);
        } else {
            px(pos - 1, NOTCH_AA);
            px(pos, NOTCH_MAIN);
            px(pos + 1, NOTCH_AA);
        }
    }
    // The overlay sprites also darken the bar's rounded edges.
    px(1, NOTCH_AA);
    px(180, NOTCH_AA);
}

/// MC `BossHealthOverlay.drawBar` — background + overlay, then the progress
/// fill (width `Mth.lerpDiscrete(progress, 0, 182)`) + overlay on top.
fn draw_bossbar(painter: &Painter, x: f32, y: f32, color: BossBarColor, overlay: BossBarOverlay, progress: f32) {
    let base = boss_bar_color(color);
    let notches = match overlay {
        BossBarOverlay::Progress => 0,
        BossBarOverlay::Notched6 => 6,
        BossBarOverlay::Notched10 => 10,
        BossBarOverlay::Notched12 => 12,
        BossBarOverlay::Notched20 => 20,
    };
    draw_bar_layer(painter, x, y, 182.0, base, &BAR_BACKGROUND_SHAPE);
    if notches > 0 {
        draw_bar_notches(painter, x, y, 182.0, notches);
    }
    let k = (progress.clamp(0.0, 1.0) * 182.0) as i32;
    if k > 0 {
        draw_bar_layer(painter, x, y, k as f32, base, &BAR_PROGRESS_SHAPE);
        if notches > 0 {
            draw_bar_notches(painter, x, y, k as f32, notches);
        }
    }
}

/// MC `BossHealthOverlay.render` — every custom bossbar stacked from y=12
/// with 19px spacing, stopping before the top third of the screen, name
/// centered just above each bar. The raid bar (a red NOTCHED_10
/// `ServerBossEvent` in MC) renders in the same list.
fn render_bossbars(painter: &Painter, screen: Rect, state: &HudState) {
    let w = screen.width();
    let limit = screen.height() / 3.0;
    let font = egui::FontId::proportional(10.0);
    let mut y = 12.0f32;
    for bar in state.bossbars.iter().filter(|b| b.visible) {
        if y >= limit {
            break;
        }
        draw_bossbar(painter, w / 2.0 - 91.0, y, bar.color, bar.overlay, bar.progress);
        let name_w = painter
            .layout_no_wrap(bar.name.clone(), font.clone(), Color32::WHITE)
            .rect
            .width();
        painter.text(
            Pos2::new(w / 2.0 - name_w / 2.0, y - 9.0),
            egui::Align2::LEFT_TOP,
            &bar.name,
            font.clone(),
            Color32::WHITE,
        );
        y += 19.0;
    }
    if let Some(raid) = state.raid_bar {
        if y < limit {
            draw_bossbar(painter, w / 2.0 - 91.0, y, BossBarColor::Red, BossBarOverlay::Notched10, raid.progress);
            let name_w = painter
                .layout_no_wrap(raid.name.clone(), font.clone(), Color32::WHITE)
                .rect
                .width();
            painter.text(
                Pos2::new(w / 2.0 - name_w / 2.0, y - 9.0),
                egui::Align2::LEFT_TOP,
                &raid.name,
                font,
                Color32::WHITE,
            );
        }
    }
}

// ── Chat formatting (MC `ChatFormatting`) ───────────────────────────────────

/// MC `ChatFormatting` named colors (16 team colors + reset).
pub fn chat_color(name: &str) -> Color32 {
    match name {
        "black" => Color32::from_rgb(0, 0, 0),
        "dark_blue" => Color32::from_rgb(0, 0, 170),
        "dark_green" => Color32::from_rgb(0, 170, 0),
        "dark_aqua" => Color32::from_rgb(0, 170, 170),
        "dark_red" => Color32::from_rgb(170, 0, 0),
        "dark_purple" => Color32::from_rgb(170, 0, 170),
        "gold" => Color32::from_rgb(255, 170, 0),
        "gray" => Color32::from_rgb(170, 170, 170),
        "dark_gray" => Color32::from_rgb(85, 85, 85),
        "blue" => Color32::from_rgb(85, 85, 255),
        "green" => Color32::from_rgb(85, 255, 85),
        "aqua" => Color32::from_rgb(85, 255, 255),
        "red" => Color32::from_rgb(255, 85, 85),
        "light_purple" => Color32::from_rgb(255, 85, 255),
        "yellow" => Color32::from_rgb(255, 255, 85),
        _ => Color32::from_rgb(255, 255, 255),
    }
}

/// MC `ChatFormatting.getByCode` — the legacy `§`-code palette (§0-§f).
fn section_code_color(code: char) -> Option<Color32> {
    Some(match code {
        '0' => Color32::from_rgb(0, 0, 0),
        '1' => Color32::from_rgb(0, 0, 170),
        '2' => Color32::from_rgb(0, 170, 0),
        '3' => Color32::from_rgb(0, 170, 170),
        '4' => Color32::from_rgb(170, 0, 0),
        '5' => Color32::from_rgb(170, 0, 170),
        '6' => Color32::from_rgb(255, 170, 0),
        '7' => Color32::from_rgb(170, 170, 170),
        '8' => Color32::from_rgb(85, 85, 85),
        '9' => Color32::from_rgb(85, 85, 255),
        'a' | 'A' => Color32::from_rgb(85, 255, 85),
        'b' | 'B' => Color32::from_rgb(85, 255, 255),
        'c' | 'C' => Color32::from_rgb(255, 85, 85),
        'd' | 'D' => Color32::from_rgb(255, 85, 255),
        'e' | 'E' => Color32::from_rgb(255, 255, 85),
        'f' | 'F' => Color32::from_rgb(255, 255, 255),
        _ => return None,
    })
}

/// Parse a legacy section-sign (`§`) formatted string into an egui
/// [`egui::text::LayoutJob`] — MC `ChatFormatting` §0-§f colors, §l bold,
/// §o italic, §n underline, §m strikethrough, §k obfuscated, §r reset.
///
/// Unknown codes are dropped (both the `§` and the following char), exactly
/// like MC's `StringDecomposer` which ignores unrecognized format chars.
pub fn mc_format_job(text: &str, font: egui::FontId) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    use egui::Stroke;

    let mut job = LayoutJob::default();
    let mut run = String::new();
    let mut color = Color32::WHITE;
    let mut strong = false;
    let mut italics = false;
    let mut underline = false;
    let mut strikethrough = false;
    let mut obfuscated = false;

    let mut flush = |run: &mut String,
                     job: &mut LayoutJob,
                     color: Color32,
                     strong: bool,
                     italics: bool,
                     underline: bool,
                     strikethrough: bool,
                     obfuscated: bool| {
        if run.is_empty() {
            return;
        }
        let text = std::mem::take(run);
        // §k obfuscated: replace every non-space glyph with a block, like
        // MC's random-glyph rendering (static approximation).
        let text = if obfuscated {
            text.chars()
                .map(|c| if c == ' ' { ' ' } else { '█' })
                .collect::<String>()
        } else {
            text
        };
        let underline = if underline { Stroke::new(1.0, color) } else { Stroke::NONE };
        let strikethrough = if strikethrough { Stroke::new(1.0, color) } else { Stroke::NONE };
        job.append(
            &text,
            0.0,
            TextFormat {
                // MC's bold is a thicker glyph; egui has no fake-bold, so
                // §l is approximated with the bright color (like egui's own
                // `RichText::strong`).
                color,
                italics,
                underline,
                strikethrough,
                // §l approximates bold via a larger weight by reusing the
                // strong text color; keep the flag for future font support.
                font_id: font.clone(),
                ..Default::default()
            },
        );
        let _ = strong;
    };

    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            let Some(code) = chars.next() else {
                run.push(c);
                break;
            };
            // A color code replaces the current format state (MC
            // `ChatFormatting.getByCode` → `FORMAT.reset()` first).
            if let Some(c) = section_code_color(code) {
                flush(
                    &mut run, &mut job, color, strong, italics, underline, strikethrough, obfuscated,
                );
                color = c;
                strong = false;
                italics = false;
                underline = false;
                strikethrough = false;
                obfuscated = false;
                continue;
            }
            let (new_strong, new_italics, new_underline, new_strikethrough, new_obfuscated) =
                match code {
                    'l' | 'L' => (true, italics, underline, strikethrough, obfuscated),
                    'o' | 'O' => (strong, true, underline, strikethrough, obfuscated),
                    'n' | 'N' => (strong, italics, true, strikethrough, obfuscated),
                    'm' | 'M' => (strong, italics, underline, true, obfuscated),
                    'k' | 'K' => (strong, italics, underline, strikethrough, true),
                    'r' | 'R' => {
                        flush(
                            &mut run, &mut job, color, strong, italics, underline, strikethrough,
                            obfuscated,
                        );
                        color = Color32::WHITE;
                        (false, false, false, false, false)
                    }
                    _ => continue, // unknown code: drop both chars (MC behavior)
                };
            flush(
                &mut run, &mut job, color, strong, italics, underline, strikethrough, obfuscated,
            );
            strong = new_strong;
            italics = new_italics;
            underline = new_underline;
            strikethrough = new_strikethrough;
            obfuscated = new_obfuscated;
        } else {
            run.push(c);
        }
    }
    flush(&mut run, &mut job, color, strong, italics, underline, strikethrough, obfuscated);
    job
}

// ── Rich chat (MC `Style` + `ClickEvent` + `HoverEvent`) ────────────────────

/// One styled run of a tellraw component (MC `Style` fields subset).
#[derive(Clone, Debug, PartialEq)]
pub struct RichSegment {
    pub text: String,
    pub color: Option<Color32>,
    pub bold: bool,
    pub italic: bool,
    pub underlined: bool,
    pub strikethrough: bool,
    pub obfuscated: bool,
    /// (action, value) — MC `ClickEvent` (e.g. ("run_command", "/say hi")).
    pub click: Option<(String, String)>,
    /// Tooltip text — MC `HoverEvent` contents (plain-text extraction).
    pub hover: Option<String>,
}

/// Parse one tellraw JSON component tree (MC `Component` → `Style`) into
/// [`RichSegment`]s. Handles single-object components, arrays of components,
/// and nested `extra` lists. Unsupported fields (translate/selector/score)
/// degrade to their fallback text or nothing.
pub fn parse_rich_json(json: &serde_json::Value) -> Vec<RichSegment> {
    fn color_of(v: &serde_json::Value) -> Option<Color32> {
        let s = v.as_str()?;
        if let Some(hex) = s.strip_prefix('#') {
            if let Ok(rgb) = u32::from_str_radix(hex, 16) {
                return Some(Color32::from_rgb(
                    ((rgb >> 16) & 0xFF) as u8,
                    ((rgb >> 8) & 0xFF) as u8,
                    (rgb & 0xFF) as u8,
                ));
            }
        }
        Some(chat_color(s))
    }
    fn hover_text(v: &serde_json::Value) -> Option<String> {
        // MC `HoverEvent.Contents` — a string, a component, or a component
        // array; extract plain text.
        match v {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Object(o) => o
                .get("text")
                .and_then(|t| t.as_str())
                .map(|s| s.to_string()),
            serde_json::Value::Array(items) => {
                let parts: Vec<String> = items
                    .iter()
                    .filter_map(hover_text)
                    .collect();
                if parts.is_empty() {
                    None
                } else {
                    Some(parts.concat())
                }
            }
            _ => None,
        }
    }
    fn walk(v: &serde_json::Value, out: &mut Vec<RichSegment>) {
        let items: Vec<&serde_json::Value> = match v {
            serde_json::Value::Array(a) => a.iter().collect(),
            _ => vec![v],
        };
        for item in items {
            let serde_json::Value::Object(obj) = item else {
                // Bare string component (MC allows "plain text").
                if let Some(s) = item.as_str() {
                    if !s.is_empty() {
                        out.push(RichSegment {
                            text: s.to_string(),
                            color: None,
                            bold: false,
                            italic: false,
                            underlined: false,
                            strikethrough: false,
                            obfuscated: false,
                            click: None,
                            hover: None,
                        });
                    }
                }
                continue;
            };
            let text = obj
                .get("text")
                .and_then(|t| t.as_str())
                .unwrap_or("")
                .to_string();
            if text.is_empty() {
                // Components without text still carry `extra` children.
                if let Some(extra) = obj.get("extra") {
                    walk(extra, out);
                }
                continue;
            }
            let bool_of = |k: &str| {
                obj.get(k).and_then(|b| b.as_bool()).unwrap_or(false)
            };
            let mut seg = RichSegment {
                text,
                color: obj.get("color").and_then(color_of),
                bold: bool_of("bold"),
                italic: bool_of("italic"),
                underlined: bool_of("underlined"),
                strikethrough: bool_of("strikethrough"),
                obfuscated: bool_of("obfuscated"),
                click: None,
                hover: None,
            };
            if let Some(click) = obj.get("clickEvent").and_then(|c| c.as_object()) {
                if let (Some(action), Some(value)) = (
                    click.get("action").and_then(|a| a.as_str()),
                    click.get("value").and_then(|v| v.as_str()),
                ) {
                    seg.click = Some((action.to_string(), value.to_string()));
                }
            }
            if let Some(hover) = obj.get("hoverEvent").and_then(|h| h.as_object()) {
                if let Some(contents) = hover.get("contents").or_else(|| hover.get("value")) {
                    seg.hover = hover_text(contents);
                }
            }
            out.push(seg);
            if let Some(extra) = obj.get("extra") {
                walk(extra, out);
            }
        }
    }

    let mut out = Vec::new();
    walk(json, &mut out);
    out
}

/// Try to parse `msg` as tellraw JSON (starts with `{` or `[`). Returns the
/// rich segments when it parses, `None` for plain/§-coded text.
pub fn parse_rich_message(msg: &str) -> Option<Vec<RichSegment>> {
    let raw = msg.trim();
    if !(raw.starts_with('{') || raw.starts_with('[')) {
        return None;
    }
    let json: serde_json::Value = serde_json::from_str(raw).ok()?;
    Some(parse_rich_json(&json))
}

/// Render one chat log line: tellraw JSON components (clickable + hoverable)
/// when the message parses as JSON, otherwise the legacy §-code path. Click
/// events invoke `click(action, value)` — MC `ClickEvent` dispatch.
pub fn render_rich_chat(
    ui: &mut egui::Ui,
    msg: &str,
    font: egui::FontId,
    click: &mut dyn FnMut(&str, &str),
) {
    let Some(segments) = parse_rich_message(msg) else {
        ui.label(mc_format_job(msg, font));
        return;
    };
    for seg in &segments {
        // §k obfuscated: static block-glyph approximation (same as mc_format_job).
        let text = if seg.obfuscated {
            seg.text
                .chars()
                .map(|c| if c == ' ' { ' ' } else { '█' })
                .collect::<String>()
        } else {
            seg.text.clone()
        };
        let mut rt = egui::RichText::new(text).font(font.clone());
        if let Some(color) = seg.color {
            rt = rt.color(color);
        }
        if seg.bold {
            rt = rt.strong();
        }
        if seg.italic {
            rt = rt.italics();
        }
        // MC renders clickable text underlined in its own color; egui's
        // underline uses the text color, which matches closely enough.
        if seg.underlined || seg.click.is_some() {
            rt = rt.underline();
        }
        if seg.strikethrough {
            rt = rt.strikethrough();
        }
        let mut resp = ui.label(rt);
        if let Some(hover) = &seg.hover {
            resp = resp.on_hover_text(hover.clone());
        }
        if resp.clicked() {
            if let Some((action, value)) = &seg.click {
                click(action, value);
            }
        }
    }
}

// ── Subtitles (MC `Gui` subtitle rendering) ─────────────────────────────────

/// MC subtitle text for each engine [`metavox_audio::SoundEvent`] — the exact
/// strings from the reference client's `assets/minecraft/lang/en_us.json`
/// (`subtitles.*` keys). `None` for events MC has no subtitle for (UI clicks,
/// music).
pub fn sound_subtitle(ev: metavox_audio::SoundEvent) -> Option<&'static str> {
    use metavox_audio::SoundEvent::*;
    Some(match ev {
        BlockBreak => "Block broken",
        BlockPlace => "Block placed",
        BlockStep => "Footsteps",
        PlayerHurt => "Player hurts",
        PlayerDeath => "Player dies",
        EntityHurt => "Something hurts",
        EntityDeath => "Dying",
        AmbientRain => "Rain falls",
        Thunder => "Thunder roars",
        Explosion => "Explosion",
        Splash => "Splashing",
        BowShoot => "Arrow fired",
        Teleport => "Player teleports",
        RespawnAnchorCharge => "Respawn Anchor is charged",
        RespawnAnchorSetSpawn => "Respawn Anchor sets spawn",
        BellRing => "Bell rings",
        BellResonate => "Bell resonates",
        RaidHorn => "Ominous horn blares",
        BrushGeneric => "Brushing",
        BrushSand => "Brushing Sand",
        BrushGravel => "Brushing Gravel",
        DecoratedPotInsert => "Decorated Pot fills",
        DecoratedPotInsertFail => "Decorated Pot wobbles",
        CartographyTableTakeResult => "Map drawn",
        BookPut => "Book thumps",
        BookPageTurn => "Page rustles",
        UiClick | MusicGame | ItemUse => return None,
    })
}

/// MC `Gui.renderSubtitles`-equivalent: stacked lines bottom-center just above
/// the hotbar. Each entry is (text, remaining seconds of the 5.0s display);
/// the last half second fades out (MC `Subtitle` fade).
fn render_subtitles(painter: &Painter, screen: Rect, state: &HudState) {
    if state.subtitles.is_empty() {
        return;
    }
    let font = egui::FontId::proportional(14.0);
    let cx = screen.center().x;
    // Just above the hotbar (hotbar top = bottom - 24 - 20ish).
    let mut y = screen.max.y - 62.0;
    for (text, remaining) in state.subtitles.iter().rev() {
        let alpha = ((remaining / 0.5).clamp(0.0, 1.0) * 255.0) as u8;
        if alpha == 0 {
            continue;
        }
        let color = Color32::from_rgba_premultiplied(255, 255, 255, alpha);
        let shadow = Color32::from_rgba_premultiplied(0, 0, 0, alpha);
        // MC's shadowed font: offset black copy behind the white text.
        painter.text(
            Pos2::new(cx + 1.0, y + 1.0),
            egui::Align2::CENTER_CENTER,
            text,
            font.clone(),
            shadow,
        );
        painter.text(
            Pos2::new(cx, y),
            egui::Align2::CENTER_CENTER,
            text,
            font.clone(),
            color,
        );
        y -= 16.0;
    }
}

// ── Player list (MC `Gui.renderPlayerList`) ─────────────────────────────────

/// One row of the player list overlay (MC `PlayerListEntry` subset).
#[derive(Clone, Debug)]
pub struct PlayerListEntry {
    /// Display name (may carry `§` codes).
    pub name: String,
    /// Latency in ms (MC `latency` field, 0 in single-player).
    pub ping: i32,
    /// Team color name (MC `PlayerTeam.getColor().getName()`), None = no team.
    pub team_color: Option<String>,
}

/// Render the Tab player list overlay — MC `Gui.renderPlayerList` shows a
/// dark centered panel with the header "Player List (<n>)" plus one row per
/// player (name colored by team, ping on the right).
pub fn render_player_list(ctx: &egui::Context, entries: &[PlayerListEntry]) {
    use egui::{Align2, Pos2, Rect};
    let screen = ctx.screen_rect();
    let n = entries.len();
    let header = format!("Player List ({})", n);

    let row_h = 12.0;
    let pad = 8.0;
    let panel_w = 180.0;
    let panel_h = pad * 2.0 + 14.0 + row_h * n.max(1) as f32 + 4.0;

    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("player_list")));
    let rect = Rect::from_center_size(screen.center(), egui::vec2(panel_w, panel_h));
    painter.rect_filled(rect, 0.0, Color32::from_rgba_premultiplied(0, 0, 0, 200));

    painter.text(
        Pos2::new(rect.center().x, rect.top() + pad),
        Align2::CENTER_TOP,
        header,
        egui::FontId::proportional(12.0),
        Color32::WHITE,
    );
    for (i, e) in entries.iter().enumerate() {
        let y = rect.top() + pad + 16.0 + i as f32 * row_h;
        let name_color = e.team_color.as_deref().map(chat_color).unwrap_or(Color32::WHITE);
        painter.text(
            Pos2::new(rect.left() + pad, y),
            Align2::LEFT_TOP,
            e.name.clone(),
            egui::FontId::proportional(10.0),
            name_color,
        );
        painter.text(
            Pos2::new(rect.right() - pad, y),
            Align2::RIGHT_TOP,
            format!("{}ms", e.ping),
            egui::FontId::proportional(10.0),
            Color32::WHITE,
        );
    }
    // Empty-list hint (MC shows just the header in single-player).
    if entries.is_empty() {
        painter.text(
            Pos2::new(rect.center().x, rect.top() + pad + 16.0),
            Align2::CENTER_TOP,
            "No players",
            egui::FontId::proportional(10.0),
            Color32::from_rgb(170, 170, 170),
        );
    }
}

// ── Scoreboard sidebar (MC `Gui.displayScoreboardSidebar`) ──────────────────

/// MC `displayScoreboardSidebar`: right-aligned score list with a centered
/// header, black 0.3/0.4-alpha backdrops, 9px rows anchored at
/// `guiHeight/2 + count*9/3`.
fn render_sidebar(painter: &Painter, screen: Rect, state: &HudState) {
    let Some((header, rows)) = &state.sidebar else { return };
    let l = rows.len();
    let font = egui::FontId::proportional(10.0);
    let measure = |s: &str| painter.layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE).rect.width();

    let header_w = measure(header);
    let colon_w = measure(": ");
    let mut j = header_w;
    let mut widths = Vec::with_capacity(l);
    for (name, value, _) in rows {
        let nw = measure(name);
        let vw = measure(value);
        widths.push((nw, vw));
        j = j.max(nw + if vw > 0.0 { colon_w + vw } else { 0.0 });
    }

    let j1 = screen.height() / 2.0 + (l as f32 * 9.0) / 3.0;
    let k1 = screen.width() - j - 3.0;
    let l1 = screen.width() - 3.0 + 2.0;
    let k2 = j1 - l as f32 * 9.0;
    let l2 = k1 - 2.0;
    let bg_body = Color32::from_rgba_unmultiplied(0, 0, 0, 77);
    let bg_header = Color32::from_rgba_unmultiplied(0, 0, 0, 102);

    // Header backdrop then body backdrop (MC `fill` order).
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(l2, k2 - 10.0), Pos2::new(l1, k2 - 1.0)),
        0.0,
        bg_header,
    );
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(k1 - 2.0, k2 - 1.0), Pos2::new(l1, j1)),
        0.0,
        bg_body,
    );
    let i3 = k1 + j / 2.0 - header_w / 2.0;
    painter.text(Pos2::new(i3, k2 - 9.0), egui::Align2::LEFT_TOP, header, font.clone(), Color32::WHITE);

    for (idx, ((name, value, color), (_, vw))) in rows.iter().zip(widths).enumerate() {
        let k3 = j1 - (l - idx) as f32 * 9.0;
        let name_color = color.as_deref().map(chat_color).unwrap_or(Color32::WHITE);
        painter.text(Pos2::new(k1, k3), egui::Align2::LEFT_TOP, name, font.clone(), name_color);
        if vw > 0.0 {
            painter.text(Pos2::new(l1 - vw, k3), egui::Align2::LEFT_TOP, value, font.clone(), Color32::WHITE);
        }
    }
}

/// MC `Gui.renderTitle`: main title at ~1/3 screen height, subtitle just
/// below it, both fading with the same alpha.
fn render_title(painter: &Painter, screen: Rect, state: &HudState) {
    if state.title_main.is_empty() && state.title_sub.is_empty() {
        return;
    }
    let alpha = (state.title_alpha.clamp(0.0, 1.0) * 255.0) as u8;
    let cx = screen.center().x;
    let title_y = screen.min.y + screen.height() / 3.0;

    let draw = |text: &str, y: f32, size: f32| {
        let font = egui::FontId::proportional(size);
        // Drop shadow like MC's shadowed font.
        painter.text(
            Pos2::new(cx + 2.0, y + 2.0),
            egui::Align2::CENTER_CENTER,
            text,
            font.clone(),
            Color32::from_rgba_premultiplied(0, 0, 0, alpha),
        );
        painter.text(
            Pos2::new(cx, y),
            egui::Align2::CENTER_CENTER,
            text,
            font,
            Color32::from_rgba_premultiplied(255, 255, 255, alpha),
        );
    };

    if !state.title_main.is_empty() {
        draw(state.title_main, title_y, 32.0);
    }
    if !state.title_sub.is_empty() {
        let sub_y = if state.title_main.is_empty() { title_y } else { title_y + 32.0 };
        draw(state.title_sub, sub_y, 18.0);
    }
}

fn render_crosshair(painter: &Painter, center: Pos2) {
    let size = 8.0;
    let stroke = Stroke::new(2.0f32, CROSSHAIR_COLOR);
    painter.line_segment([center - egui::vec2(size, 0.0), center + egui::vec2(size, 0.0)], stroke);
    painter.line_segment([center - egui::vec2(0.0, size), center + egui::vec2(0.0, size)], stroke);
}

fn render_hotbar(painter: &Painter, x: f32, y: f32, state: &HudState) {
    let total_w = HOTBAR_SLOTS as f32 * SLOT_SIZE;

    // Background
    let bg_rect = Rect::from_min_size(
        Pos2::new(x - 2.0, y - 2.0),
        egui::vec2(total_w + 4.0, SLOT_SIZE + 4.0),
    );
    painter.rect_filled(bg_rect, 0.0, HOTBAR_BG);

    // Slots
    for i in 0..HOTBAR_SLOTS {
        let sx = x + i as f32 * SLOT_SIZE;
        let slot_rect = Rect::from_min_size(Pos2::new(sx, y), egui::vec2(SLOT_SIZE, SLOT_SIZE));

        // Slot border
        let border_color = if i == state.selected_hotbar {
            SLOT_SELECTED_BORDER
        } else {
            Color32::from_rgb(80, 80, 80)
        };
        painter.rect_stroke(slot_rect, 0.0, Stroke::new(1.0, border_color));

        // Item representation (real icon when the atlas is available)
        if let Some(item) = state.hotbar_items.get(i) {
            if !item.is_empty() {
                let dur = state.hotbar_durability.get(i).copied().unwrap_or(-1.0);
                render_item_icon(painter, slot_rect, item, dur, state.icons);
                // MC `GuiGraphics.renderItemCooldown`: translucent band over
                // the bottom `16 * percent` of the slot (0x7FFFFFFF).
                let cd = state.hotbar_cooldowns.get(i).copied().unwrap_or(0.0);
                if cd > 0.0 {
                    let top = slot_rect.top() + (16.0 * (1.0 - cd)).floor();
                    let bottom = (top + (16.0 * cd).ceil()).min(slot_rect.bottom());
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(slot_rect.left(), top),
                            Pos2::new(slot_rect.right(), bottom),
                        ),
                        0.0,
                        Color32::from_rgba_unmultiplied(255, 255, 255, 127),
                    );
                }
            }
        }

        // MC `HotbarRenderer`: creative mode shows the 1-9 key hints above
        // each slot.
        if state.game_mode == 1 {
            painter.text(
                Pos2::new(slot_rect.center().x, slot_rect.top() - 1.0),
                egui::Align2::CENTER_BOTTOM,
                format!("{}", i + 1),
                egui::FontId::monospace(8.0),
                Color32::WHITE,
            );
        }
    }

    // MC `Gui.renderItemHotbar` attack indicator: an 18×18 background beside
    // the hotbar with a bottom-up progress bar of `attackStrength * 19`.
    let strength = state.attack_strength.clamp(0.0, 1.0);
    if strength < 1.0 {
        let ix = x + total_w + 6.0;
        let iy = y - 2.0;
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(ix, iy), egui::vec2(18.0, 18.0)),
            0.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, 160),
        );
        let h = (strength * 19.0).min(18.0);
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(ix, iy + 18.0 - h), egui::vec2(18.0, h)),
            0.0,
            Color32::WHITE,
        );
    }
}

/// Render a hotbar item icon: the real vanilla texture when the item atlas
/// is available (matching the inventory screens), else a colored square.
fn render_item_icon(
    painter: &Painter,
    rect: Rect,
    item: &metavox_core::item::ItemStack,
    durability: f32,
    icons: Option<&crate::item_icons::ItemIcons>,
) {
    let inset = rect.shrink(3.0);
    let fallback = match (icons, icons.and_then(|ic| ic.icon_uv(&item.item.0)), icons.and_then(|ic| ic.texture_id())) {
        (Some(_), Some(uv), Some(tex)) => {
            painter.image(
                tex,
                inset,
                Rect::from_min_max(
                    egui::pos2(uv[0], uv[1]),
                    egui::pos2(uv[2], uv[3]),
                ),
                Color32::WHITE,
            );
            false
        }
        _ => true,
    };
    if fallback {
        let color = item_color(&item.item.0);
        painter.rect_filled(inset, 2.0, color);
    }

    // Count text (bottom-right) if > 1
    if item.count > 1 {
        painter.text(
            Pos2::new(rect.max.x - 2.0, rect.max.y - 2.0),
            egui::Align2::RIGHT_BOTTOM,
            format!("{}", item.count),
            egui::FontId::monospace(10.0),
            Color32::WHITE,
        );
    }

    // MC-style durability bar (green → red) for damageable items.
    if durability >= 0.0 {
        let frac = durability.clamp(0.0, 1.0);
        let bar_w = rect.width() - 4.0;
        let bar_rect = Rect::from_min_size(
            Pos2::new(rect.min.x + 2.0, rect.max.y - 4.0),
            egui::vec2(bar_w, 2.0),
        );
        painter.rect_filled(bar_rect, 0.0, Color32::BLACK);
        let r = (255.0 * (1.0 - frac)) as u8;
        let g = (255.0 * frac) as u8;
        let fill = Rect::from_min_size(bar_rect.min, egui::vec2(bar_w * frac, 2.0));
        painter.rect_filled(fill, 0.0, Color32::from_rgb(r, g, 0));
    }
}

/// Deterministic color from item ID for placeholder rendering.
fn item_color(id: &str) -> Color32 {
    let mut hash: u32 = 0;
    for b in id.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(b as u32);
    }
    let r = ((hash >> 16) & 0xFF) as u8;
    let g = ((hash >> 8) & 0xFF) as u8;
    let b = (hash & 0xFF) as u8;
    // Ensure minimum brightness
    Color32::from_rgb(r.max(60), g.max(60), b.max(60))
}

fn render_health(painter: &Painter, x: f32, y: f32, state: &HudState) {
    if state.game_mode == 3 {
        return; // Spectator
    }

    let hearts = (state.max_health / 2.0).ceil() as usize;
    for i in 0..hearts {
        let hx = x + i as f32 * (ICON_SIZE + 1.0);
        let heart_rect = Rect::from_min_size(Pos2::new(hx, y), egui::vec2(ICON_SIZE, ICON_SIZE));

        // Background
        painter.rect_filled(heart_rect, 1.0, HEALTH_BG);

        let hp_for_heart = state.health - i as f32 * 2.0;
        if hp_for_heart >= 2.0 {
            painter.rect_filled(heart_rect.shrink(1.0), 1.0, HEALTH_FULL);
        } else if hp_for_heart >= 1.0 {
            // Half heart
            let half = Rect::from_min_size(
                heart_rect.min + egui::vec2(1.0, 1.0),
                egui::vec2(ICON_SIZE / 2.0 - 1.0, ICON_SIZE - 2.0),
            );
            painter.rect_filled(half, 1.0, HEALTH_FULL);
        }
    }

    // Absorption hearts (yellow overlay)
    if state.absorption > 0.0 {
        let abs_hearts = (state.absorption / 2.0).ceil() as usize;
        for i in 0..abs_hearts {
            let idx = hearts + i;
            let hx = x + idx as f32 * (ICON_SIZE + 1.0);
            let heart_rect = Rect::from_min_size(Pos2::new(hx, y), egui::vec2(ICON_SIZE, ICON_SIZE));
            painter.rect_filled(heart_rect, 1.0, Color32::from_rgb(255, 200, 0));
        }
    }
}

fn render_hunger(painter: &Painter, hotbar_x: f32, y: f32, state: &HudState) {
    if state.game_mode == 3 {
        return;
    }

    // Hunger renders right-to-left from the right edge of the hotbar
    let total_w = HOTBAR_SLOTS as f32 * SLOT_SIZE;
    let right_x = hotbar_x + total_w;

    for i in 0..10 {
        let hx = right_x - (i + 1) as f32 * (ICON_SIZE + 1.0);
        let drum_rect = Rect::from_min_size(Pos2::new(hx, y), egui::vec2(ICON_SIZE, ICON_SIZE));

        painter.rect_filled(drum_rect, 1.0, HUNGER_BG);

        let food_for_drum = state.food_level - i * 2;
        if food_for_drum >= 2 {
            painter.rect_filled(drum_rect.shrink(1.0), 1.0, HUNGER_FULL);
        } else if food_for_drum >= 1 {
            let half = Rect::from_min_size(
                drum_rect.min + egui::vec2(ICON_SIZE / 2.0, 1.0),
                egui::vec2(ICON_SIZE / 2.0 - 1.0, ICON_SIZE - 2.0),
            );
            painter.rect_filled(half, 1.0, HUNGER_FULL);
        }
    }
}

fn render_armor(painter: &Painter, x: f32, y: f32, state: &HudState) {
    if state.armor <= 0 || state.game_mode == 3 {
        return;
    }

    for i in 0..10 {
        let ax = x + i as f32 * (ICON_SIZE + 1.0);
        let armor_rect = Rect::from_min_size(Pos2::new(ax, y), egui::vec2(ICON_SIZE, ICON_SIZE));

        let armor_for_icon = state.armor - i * 2;
        if armor_for_icon >= 2 {
            painter.rect_filled(armor_rect, 1.0, ARMOR_COLOR);
        } else if armor_for_icon >= 1 {
            let half = Rect::from_min_size(
                armor_rect.min + egui::vec2(1.0, 1.0),
                egui::vec2(ICON_SIZE / 2.0 - 1.0, ICON_SIZE - 2.0),
            );
            painter.rect_filled(half, 1.0, ARMOR_COLOR);
        }
    }
}

fn render_xp_bar(painter: &Painter, x: f32, y: f32, state: &HudState) {
    if state.game_mode == 3 {
        return;
    }

    let total_w = HOTBAR_SLOTS as f32 * SLOT_SIZE;
    let bar_h = 3.0;
    let bar_rect = Rect::from_min_size(Pos2::new(x, y), egui::vec2(total_w, bar_h));

    // Background
    painter.rect_filled(bar_rect, 0.0, XP_BAR_BG);

    // Fill
    let fill_w = total_w * state.xp_progress.clamp(0.0, 1.0);
    if fill_w > 0.0 {
        let fill_rect = Rect::from_min_size(bar_rect.min, egui::vec2(fill_w, bar_h));
        painter.rect_filled(fill_rect, 0.0, XP_GREEN);
    }

    // Level number (centered above bar)
    if state.level > 0 {
        painter.text(
            Pos2::new(x + total_w / 2.0, y - 4.0),
            egui::Align2::CENTER_BOTTOM,
            format!("{}", state.level),
            egui::FontId::monospace(10.0),
            XP_GREEN,
        );
    }
}

fn render_air(painter: &Painter, hotbar_x: f32, y: f32, state: &HudState) {
    if state.air_supply >= state.max_air {
        return;
    }

    let total_w = HOTBAR_SLOTS as f32 * SLOT_SIZE;
    let right_x = hotbar_x + total_w;
    let bubbles = ((state.air_supply as f32 / state.max_air as f32) * 10.0).ceil() as usize;

    for i in 0..bubbles {
        let bx = right_x - (i + 1) as f32 * (ICON_SIZE + 1.0);
        let bubble_rect = Rect::from_min_size(Pos2::new(bx, y), egui::vec2(ICON_SIZE, ICON_SIZE));
        painter.circle_filled(bubble_rect.center(), ICON_SIZE / 2.0 - 1.0, AIR_COLOR);
    }
}

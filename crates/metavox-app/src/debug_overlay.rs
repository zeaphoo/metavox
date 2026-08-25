//! F3 debug overlay — mirrors MC's `DebugScreenOverlay`.
//!
//! Renders semi-transparent debug info (FPS, position, chunk, biome, etc.)
//! overlaid on the game view.

use egui::{Color32, Painter, Pos2, Rect};

/// Debug information collected each frame.
pub struct DebugInfo {
    pub fps: u32,
    pub position: (f64, f64, f64),
    pub chunk_pos: (i32, i32),
    pub chunk_section: (i32, i32, i32),
    pub facing: &'static str,
    pub biome: String,
    pub loaded_chunks: usize,
    pub loaded_sections: usize,
    pub entity_count: usize,
    pub game_mode: String,
    pub day_time: f64,
    pub dimension: &'static str,
}

const TEXT_COLOR: Color32 = Color32::WHITE;
const BG_COLOR: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 120);
const FONT_SIZE: f32 = 11.0;
const LINE_HEIGHT: f32 = 13.0;

/// Render the debug overlay as semi-transparent text panels.
pub fn render_debug_overlay(painter: &Painter, screen: Rect, info: &DebugInfo) {
    let font = egui::FontId::monospace(FONT_SIZE);
    let x = 4.0;
    let mut y = 4.0;

    // Left panel lines
    let left_lines: Vec<String> = vec![
        format!("Metavox 0.1.0 (Rust/wgpu)"),
        format!("{} fps", info.fps),
        format!(
            "XYZ: {:.3} / {:.3} / {:.3}",
            info.position.0, info.position.1, info.position.2
        ),
        format!(
            "Chunk: {} {} [{} {}]",
            info.chunk_pos.0,
            info.chunk_pos.1,
            info.chunk_section.0,
            info.chunk_section.2
        ),
        format!("Facing: {}", info.facing),
        format!("Biome: {}", info.biome),
        format!("Dimension: {}", info.dimension),
        format!("Day time: {:.0}", info.day_time),
        format!("Game mode: {}", info.game_mode),
    ];

    // Right panel lines
    let right_lines: Vec<String> = vec![
        format!("Chunks: {} loaded", info.loaded_chunks),
        format!("Sections: {} meshed", info.loaded_sections),
        format!("Entities: {}", info.entity_count),
    ];

    // Draw left panel background
    let left_h = left_lines.len() as f32 * LINE_HEIGHT + 4.0;
    let left_w = 260.0;
    painter.rect_filled(
        Rect::from_min_size(Pos2::new(x - 2.0, y - 2.0), egui::vec2(left_w, left_h)),
        0.0,
        BG_COLOR,
    );

    for line in &left_lines {
        painter.text(Pos2::new(x, y), egui::Align2::LEFT_TOP, line, font.clone(), TEXT_COLOR);
        y += LINE_HEIGHT;
    }

    // Draw right panel
    let right_x = screen.max.x - 4.0;
    let mut ry = 4.0;
    let right_h = right_lines.len() as f32 * LINE_HEIGHT + 4.0;
    let right_w = 180.0;
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(right_x - right_w, ry - 2.0),
            egui::vec2(right_w + 2.0, right_h),
        ),
        0.0,
        BG_COLOR,
    );

    for line in &right_lines {
        painter.text(
            Pos2::new(right_x, ry),
            egui::Align2::RIGHT_TOP,
            line,
            font.clone(),
            TEXT_COLOR,
        );
        ry += LINE_HEIGHT;
    }
}

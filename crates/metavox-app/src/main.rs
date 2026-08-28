//! metavox-app: Entry point and game loop.
//!
//! Maps to `net.minecraft.client.main.Main` + `net.minecraft.client.Minecraft`.

mod advancement_ui;
mod anvil;
mod book_ui;
mod command;
mod container;
mod crafting_ui;
mod creative_tabs;
mod datafixer;
mod debug_overlay;
mod entity;
mod fast_hash;
mod furnace;
mod game;
mod gui_tex;
mod gamerules;
mod hud;
mod inventory_ui;
mod io_worker;
mod item_icons;
mod keybinds;
mod light_worker;
mod mesh_feeder;
mod mesh_worker;
mod nbt;
mod net;
mod occlusion;
mod options;
mod palette;
mod player_data;
mod recipe_book;
mod region;
mod server;
mod streamer;
mod telemetry;
mod tick_rate;
mod tooltip;
mod tutorial;
mod ui;
mod weather;
mod world;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("info".parse().unwrap())
                .add_directive("wgpu_core=warn".parse().unwrap())
                .add_directive("wgpu_hal=warn".parse().unwrap())
                .add_directive("naga=warn".parse().unwrap()),
        )
        .init();

    tracing::info!("metavox v{} starting up", env!("CARGO_PKG_VERSION"));

    game::run();
}

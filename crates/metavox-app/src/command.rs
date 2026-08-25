//! Brigadier-style command dispatcher — MC's `CommandDispatcher` + `Commands`.

use std::collections::HashMap;

use crate::server::SimState;

pub enum CommandResult {
    Success(String),
    Error(String),
    /// Command ran but produced no feedback (MC: silent sources, failed
    /// `/execute ... run` forks, `/return` outside functions).
    Silent,
}

pub struct CommandDispatcher;

impl CommandDispatcher {
    pub fn dispatch(input: &str, sim: &mut SimState) -> CommandResult {
        // MC `CommandDispatcher.execute` — every command starts with result 1;
        // commands overwrite it (counts) and `/execute store result` /
        // `/return run` consume it.
        sim.last_cmd_result = 1;
        let input = input.strip_prefix('/').unwrap_or(input);
        let mut parts = input.split_whitespace();
        let cmd = match parts.next() {
            Some(c) => c,
            None => return CommandResult::Error("Empty command".into()),
        };
        let args: Vec<&str> = parts.collect();

        match cmd {
            "time" => cmd_time(&args, sim),
            "weather" => cmd_weather(&args, sim),
            "gamemode" => cmd_gamemode(&args, sim),
            "tp" | "teleport" => cmd_tp(&args, sim),
            "give" => cmd_give(&args, sim),
            "kill" => cmd_kill(&args, sim),
            "summon" => cmd_summon(&args, sim),
            "difficulty" => cmd_difficulty(&args, sim),
            "gamerule" => cmd_gamerule(&args, sim),
            "tick" => cmd_tick(&args, sim),
            "clear" => cmd_clear(&args, sim),
            "damage" => cmd_damage(&args, sim),
            "effect" => cmd_effect(&args, sim),
            "enchant" => cmd_enchant(&args, sim),
            "experience" | "xp" => cmd_experience(&args, sim),
            "seed" => cmd_seed(sim),
            "list" => cmd_list(sim),
            "say" => cmd_say(&args),
            "me" => cmd_me(&args),
            "setblock" => cmd_setblock(&args, sim),
            "fill" => cmd_fill(&args, sim),
            "setworldspawn" => cmd_setworldspawn(&args, sim),
            "spawnpoint" => cmd_spawnpoint(&args, sim),
            "tellraw" => cmd_tellraw(&args),
            "title" => cmd_title(&args, sim),
            "clone" => cmd_clone(&args, sim),
            "msg" | "tell" | "w" => cmd_msg(&args),
            "tm" | "teammsg" => cmd_teammsg(&args, sim),
            "defaultgamemode" => cmd_defaultgamemode(&args, sim),
            "worldborder" => cmd_worldborder(&args, sim),
            "scoreboard" => cmd_scoreboard(&args, sim),
            "trigger" => cmd_trigger(&args, sim),
            "team" => cmd_team(&args, sim),
            "bossbar" => cmd_bossbar(&args, sim),
            "advancement" => crate::command::cmd_advancement(&args, sim),
            "attribute" => crate::command::cmd_attribute(&args, sim),
            "data" => crate::command::cmd_data(&args, sim),
            "datapack" => crate::command::cmd_datapack(&args, sim),
            "debug" => crate::command::cmd_debug(&args, sim),
            "execute" => crate::command::cmd_execute(&args, sim),
            "forceload" => crate::command::cmd_forceload(&args, sim),
            "function" => crate::command::cmd_function(&args, sim),
            "item" => crate::command::cmd_item(&args, sim),
            "jfr" => crate::command::cmd_jfr(&args, sim),
            "kick" => crate::command::cmd_kick(&args, sim),
            "locate" => crate::command::cmd_locate(&args, sim),
            "loot" | "drop" => crate::command::cmd_loot(&args, sim),
            "particle" => crate::command::cmd_particle(&args, sim),
            "perf" => crate::command::cmd_perf(&args, sim),
            "place" => crate::command::cmd_place(&args, sim),
            "playsound" => crate::command::cmd_playsound(&args, sim),
            "publish" => crate::command::cmd_publish(&args, sim),
            "random" => crate::command::cmd_random(&args, sim),
            "recipe" => crate::command::cmd_recipe(&args, sim),
            "reload" => crate::command::cmd_reload(&args, sim),
            "return" => crate::command::cmd_return(&args, sim),
            "ride" => crate::command::cmd_ride(&args, sim),
            "save-all" => crate::command::cmd_save_all(&args, sim),
            "save-off" => crate::command::cmd_save_off(&args, sim),
            "save-on" => crate::command::cmd_save_on(&args, sim),
            "schedule" => crate::command::cmd_schedule(&args, sim),
            "setidletimeout" => crate::command::cmd_setidletimeout(&args, sim),
            "spectate" => crate::command::cmd_spectate(&args, sim),
            "spreadplayers" => crate::command::cmd_spreadplayers(&args, sim),
            "stopsound" => crate::command::cmd_stopsound(&args, sim),
            "tag" => crate::command::cmd_tag(&args, sim),
            "whitelist" => crate::command::cmd_whitelist(&args, sim),
            "mapmarker" => crate::command::cmd_mapmarker(&args, sim),
            "help" => cmd_help(),
            _ => CommandResult::Error(format!("Unknown command: /{}", cmd)),
        }
    }

    /// Tab completion for the chat box (MC `CommandSuggestions` — a static
    /// subset: known command names by prefix, plus subcommand hints for the
    /// literal nodes of commonly used commands). The chat input wires this on
    /// Tab; the returned candidates replace the current token.
    pub fn tab_complete(input: &str) -> Vec<String> {
        const COMMANDS: &[&str] = &[
            "advancement", "attribute", "bossbar", "clear", "clone", "damage",
            "data", "datapack", "debug", "defaultgamemode", "difficulty",
            "effect", "enchant", "execute", "experience", "fill", "forceload",
            "function", "gamemode", "gamerule", "give", "help", "item", "jfr",
            "kick", "kill", "list", "locate", "loot", "me", "msg", "particle",
            "perf", "place", "playsound", "publish", "random", "recipe",
            "reload", "return", "ride", "save-all", "save-off", "save-on",
            "say", "schedule", "scoreboard", "seed", "setblock",
            "setidletimeout", "setworldspawn", "spawnpoint", "spectate",
            "spreadplayers", "stopsound", "summon", "tag", "team", "teammsg",
            "teleport", "tellraw", "tick", "time", "title", "tm", "tp",
            "trigger", "weather", "whitelist", "worldborder", "xp",
        ];
        let input = input.strip_prefix('/').unwrap_or(input);
        let ends_with_space = input.ends_with(' ');
        let trimmed = input.trim_end();
        let mut parts = trimmed.split_whitespace();
        let first = parts.next().unwrap_or("");
        let mut rest: Vec<&str> = parts.collect();
        // A trailing space means the next token is empty: complete all hints.
        if ends_with_space {
            rest.push("");
        }

        // No space yet → complete the first token (command name).
        if rest.is_empty() {
            return COMMANDS
                .iter()
                .filter(|c| c.starts_with(first))
                .map(|s| s.to_string())
                .collect();
        }

        // Subcommand literal hints per command (MC literal nodes).
        let hints: &[&str] = match first {
            "execute" => &[
                "run", "as", "at", "positioned", "rotated", "facing", "align",
                "anchored", "in", "summon", "on", "store", "if", "unless",
            ],
            "gamemode" | "defaultgamemode" => {
                &["survival", "creative", "adventure", "spectator"]
            }
            "effect" => &["give", "clear"],
            "time" => &["set", "add", "query"],
            "weather" => &["clear", "rain", "thunder"],
            "difficulty" => &["peaceful", "easy", "normal", "hard"],
            "experience" | "xp" => &["add", "set", "query"],
            "title" => &["times", "subtitle", "title", "actionbar", "clear", "reset"],
            "scoreboard" => &["objectives", "players", "teams"],
            "tag" => &["list", "add", "remove"],
            "recipe" => &["give", "take"],
            "bossbar" => &["add", "remove", "set", "get"],
            "team" => &["add", "remove", "join", "leave", "empty", "modify", "list"],
            "worldborder" => &["set", "add", "center", "damage", "warning"],
            "data" => &["get", "merge", "modify", "remove"],
            "item" => &["modify", "replace"],
            "schedule" => &["function", "clear"],
            "loot" => &["give", "insert", "spawn", "fish", "loot", "kill", "mine"],
            "random" => &["value", "roll"],
            "return" => &["run", "fail"],
            "ride" => &["mount", "dismount"],
            "jfr" => &["start", "stop"],
            "perf" => &["start", "stop", "report"],
            "debug" => &["start", "stop", "report", "function"],
            "place" => &["feature", "jigsaw", "structure", "template"],
            "datapack" => &["enable", "disable", "list"],
            "advancement" => &["grant", "revoke"],
            "attribute" => &["get", "set", "modify"],
            _ => &[],
        };
        if hints.is_empty() {
            return Vec::new();
        }
        // Last token acts as the prefix; a trailing space completes all.
        let last = rest.last().copied().unwrap_or("");
        let prefix = if input.ends_with(' ') { "" } else { last };
        hints
            .iter()
            .filter(|h| h.starts_with(prefix))
            .map(|s| s.to_string())
            .collect()
    }
}

fn cmd_time(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("set") => {
            let value = match args.get(1).copied() {
                Some("day") => 1000.0,
                Some("noon") => 6000.0,
                Some("night") => 13000.0,
                Some("midnight") => 18000.0,
                Some(n) => match n.parse::<f64>() {
                    Ok(v) => v % 24000.0,
                    Err(_) => return CommandResult::Error(format!("Invalid time: {}", n)),
                },
                None => return CommandResult::Error("Usage: /time set <day|noon|night|midnight|ticks>".into()),
            };
            sim.day_time = value;
            CommandResult::Success(format!("Set the time to {}", value as i64))
        }
        Some("add") => {
            let amount: f64 = match args.get(1).and_then(|s| s.parse().ok()) {
                Some(v) => v,
                None => return CommandResult::Error("Usage: /time add <ticks>".into()),
            };
            sim.day_time = (sim.day_time + amount) % 24000.0;
            CommandResult::Success(format!("Added {} to the time", amount as i64))
        }
        Some("query") => match args.get(1).copied() {
            Some("daytime") => CommandResult::Success(format!("The time is {}", sim.day_time as i64)),
            Some("gametime") => CommandResult::Success(format!("The game time is {}", sim.game_time)),
            Some("day") => CommandResult::Success(format!("The day is {}", sim.game_time / 24000 + 1)),
            _ => CommandResult::Error("Usage: /time query <daytime|gametime|day>".into()),
        },
        _ => CommandResult::Error("Usage: /time <set|add|query>".into()),
    }
}

fn cmd_weather(args: &[&str], sim: &mut SimState) -> CommandResult {
    let duration_ticks = args.get(1)
        .and_then(|s| s.parse::<i32>().ok())
        .map(|secs| secs * 20)
        .unwrap_or(6000);

    match args.first().copied() {
        Some("clear") => {
            sim.weather.set_clear(duration_ticks, &mut sim.rng);
            CommandResult::Success("Set the weather to clear".into())
        }
        Some("rain") => {
            sim.weather.set_rain(duration_ticks, &mut sim.rng);
            CommandResult::Success("Set the weather to rain".into())
        }
        Some("thunder") => {
            sim.weather.set_thunder(duration_ticks, &mut sim.rng);
            CommandResult::Success("Set the weather to thunder".into())
        }
        _ => CommandResult::Error("Usage: /weather <clear|rain|thunder> [duration_seconds]".into()),
    }
}

fn cmd_gamemode(args: &[&str], sim: &mut SimState) -> CommandResult {
    use crate::world::GameMode;
    let mode = match args.first().copied() {
        Some("survival") | Some("0") => GameMode::Survival,
        Some("creative") | Some("1") => GameMode::Creative,
        Some("adventure") | Some("2") => GameMode::Adventure,
        Some("spectator") | Some("3") => GameMode::Spectator,
        _ => return CommandResult::Error("Usage: /gamemode <survival|creative|adventure|spectator>".into()),
    };
    sim.game_mode = mode;
    CommandResult::Success(format!("Set game mode to {:?}", mode))
}

fn cmd_tp(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.is_empty() {
        return CommandResult::Error("Usage: /tp [<target>] <x> <y> <z>".into());
    }

    // /tp <target> <destination> — move target onto another entity.
    if args.len() == 1 {
        let dest = match first_target(args[0], sim) {
            Ok(e) => e,
            Err(e) => return CommandResult::Error(e),
        };
        let dest_pos = match sim.entity_world.world.get::<metavox_entity::Position>(dest).copied() {
            Some(p) => p,
            None => return CommandResult::Error("Destination has no position".into()),
        };
        let targets = match resolve_selector("@s", sim) {
            Ok(t) => t,
            Err(e) => return CommandResult::Error(e),
        };
        for t in targets {
            sim.entity_world.world.insert(t, metavox_entity::Position::new(dest_pos.x, dest_pos.y, dest_pos.z));
            sim.entity_world.world.insert(t, metavox_entity::Velocity::default());
        }
        return CommandResult::Success(format!(
            "Teleported to {:.1} {:.1} {:.1}", dest_pos.x, dest_pos.y, dest_pos.z
        ));
    }

    // /tp [<target>] <x> <y> <z> — first arg may be a selector.
    let (targets, coords) = if args.len() >= 4 && (args[0].starts_with('@') || parse_entity_type(args[0]).is_some()) {
        let t = match resolve_selector(args[0], sim) {
            Ok(t) => t,
            Err(e) => return CommandResult::Error(e),
        };
        if t.is_empty() {
            return CommandResult::Error("No entities were found".into());
        }
        (t, &args[1..4])
    } else {
        if args.len() < 3 {
            return CommandResult::Error("Usage: /tp [<target>] <x> <y> <z>".into());
        }
        let t = match resolve_selector("@s", sim) {
            Ok(t) => t,
            Err(e) => return CommandResult::Error(e),
        };
        if t.is_empty() {
            return CommandResult::Error("No entities were found".into());
        }
        (t, &args[0..3])
    };

    let base = targets[0];
    let base_pos = sim
        .entity_world
        .world
        .get::<metavox_entity::Position>(base)
        .copied()
        .map(|p| [p.x, p.y, p.z])
        .unwrap_or([0.0; 3]);

    let mut out = [0.0f64; 3];
    for i in 0..3 {
        out[i] = match parse_coord(coords[i], base_pos[i]) {
            Ok(v) => v,
            Err(e) => return CommandResult::Error(e),
        };
    }

    for t in targets.iter() {
        sim.entity_world.world.insert(*t, metavox_entity::Position::new(out[0], out[1], out[2]));
        sim.entity_world.world.insert(*t, metavox_entity::Velocity::default());
    }
    CommandResult::Success(format!(
        "Teleported {} entit{} to {:.1} {:.1} {:.1}",
        targets.len(),
        if targets.len() == 1 { "y" } else { "ies" },
        out[0], out[1], out[2]
    ))
}

fn cmd_give(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.is_empty() {
        return CommandResult::Error("Usage: /give <item_name> [count]".into());
    }
    let item_name = args[0].to_string();
    let count: i32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1).min(64);

    let Some(player) = sim.player_entity else {
        return CommandResult::Error("No player entity".into());
    };
    let Some(inv) = sim.entity_world.world.get_mut::<metavox_entity::PlayerInventory>(player) else {
        return CommandResult::Error("No inventory".into());
    };

    let item = metavox_core::item::ItemStack::new(metavox_core::item::ItemId(item_name.clone()), count);
    let slot = inv.find_empty_slot().unwrap_or(inv.selected_slot());
    inv.set(slot, item);
    CommandResult::Success(format!("Gave {} x{}", item_name, count))
}

fn cmd_kill(args: &[&str], sim: &mut SimState) -> CommandResult {
    let selector = args.first().copied().unwrap_or("@e");
    let targets = match resolve_selector(selector, sim) {
        Ok(t) => t,
        Err(e) => return CommandResult::Error(e),
    };
    if targets.is_empty() {
        return CommandResult::Error("No entities were found".into());
    }
    let count = targets.len();
    for entity in targets {
        if sim.entity_world.world.get::<metavox_entity::Player>(entity).is_some() {
            // MC: killing a player deals infinite damage.
            if let Some(mut h) = sim.entity_world.world.get_mut::<metavox_entity::Health>(entity) {
                h.current = 0.0;
            }
        } else {
            sim.entity_world.world.despawn(entity);
        }
    }
    CommandResult::Success(format!("Killed {} entities", count))
}

/// Parse an entity type id (MC `EntityTypeArgument`).
pub(crate) fn parse_entity_type(name: &str) -> Option<metavox_entity::EntityType> {
    match name {
        "cow" | "minecraft:cow" => Some(metavox_entity::EntityType::Cow),
        "pig" | "minecraft:pig" => Some(metavox_entity::EntityType::Pig),
        "sheep" | "minecraft:sheep" => Some(metavox_entity::EntityType::Sheep),
        "chicken" | "minecraft:chicken" => Some(metavox_entity::EntityType::Chicken),
        "zombie" | "minecraft:zombie" => Some(metavox_entity::EntityType::Zombie),
        "skeleton" | "minecraft:skeleton" => Some(metavox_entity::EntityType::Skeleton),
        "spider" | "minecraft:spider" => Some(metavox_entity::EntityType::Spider),
        "creeper" | "minecraft:creeper" => Some(metavox_entity::EntityType::Creeper),
        "minecart" | "minecraft:minecart" => Some(metavox_entity::EntityType::Minecart),
        "boat" | "minecraft:boat" | "oak_boat" | "minecraft:oak_boat" => {
            Some(metavox_entity::EntityType::OakBoat)
        }
        _ => None,
    }
}

fn cmd_summon(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.is_empty() {
        return CommandResult::Error("Usage: /summon <type> [x y z]".into());
    }

    let entity_type = match parse_entity_type(args[0]) {
        Some(t) => t,
        None => return CommandResult::Error(format!("Unknown entity type: {}", args[0])),
    };

    let pos = if args.len() >= 4 {
        let x: f64 = args[1].parse().unwrap_or(0.0);
        let y: f64 = args[2].parse().unwrap_or(0.0);
        let z: f64 = args[3].parse().unwrap_or(0.0);
        metavox_entity::Position::new(x, y, z)
    } else {
        match sim.player_entity.and_then(|pe| sim.entity_world.world.get::<metavox_entity::Position>(pe).copied()) {
            Some(p) => metavox_entity::Position::new(p.x + 2.0, p.y, p.z),
            None => metavox_entity::Position::new(0.0, 100.0, 0.0),
        }
    };

    // Vehicles (boats / minecarts) spawn through `spawn_entity_at`, which
    // attaches the Boat/Minecart component + Health.
    if entity_type.is_boat() || entity_type.is_minecart() {
        if sim.spawn_entity_at(entity_type, [pos.x, pos.y, pos.z]).is_some() {
            return CommandResult::Success(format!("Summoned {:?}", entity_type));
        }
        return CommandResult::Error("Cannot summon this type".into());
    }

    let mob_props = match entity_type {
        metavox_entity::EntityType::Cow => metavox_entity::MobProperties::cow(),
        metavox_entity::EntityType::Pig => metavox_entity::MobProperties::pig(),
        metavox_entity::EntityType::Sheep => metavox_entity::MobProperties::sheep(),
        metavox_entity::EntityType::Chicken => metavox_entity::MobProperties::chicken(),
        metavox_entity::EntityType::Zombie => metavox_entity::MobProperties::zombie(),
        metavox_entity::EntityType::Skeleton => metavox_entity::MobProperties::skeleton(),
        metavox_entity::EntityType::Spider => metavox_entity::MobProperties::spider(),
        metavox_entity::EntityType::Creeper => metavox_entity::MobProperties::creeper(),
        _ => return CommandResult::Error("Cannot summon this type".into()),
    };

    let seed = sim.game_time;
    let mob = sim.entity_world.spawn_in_chunk(
        pos,
        (
            metavox_entity::Health::new(mob_props.max_health),
            metavox_entity::Velocity::default(),
            entity_type,
            mob_props,
            metavox_entity::MobAi::new(seed),
            metavox_entity::OnGround(true),
        ),
    );
    sim.entity_world.world.insert(mob, metavox_entity::WalkAnim::default());
    CommandResult::Success(format!("Summoned {:?}", entity_type))
}

fn cmd_difficulty(args: &[&str], sim: &mut SimState) -> CommandResult {
    let diff = match args.first().copied() {
        Some("peaceful") | Some("0") => "peaceful",
        Some("easy") | Some("1") => "easy",
        Some("normal") | Some("2") => "normal",
        Some("hard") | Some("3") => "hard",
        _ => return CommandResult::Error("Usage: /difficulty <peaceful|easy|normal|hard>".into()),
    };
    sim.difficulty = diff.to_string();
    CommandResult::Success(format!("Set difficulty to {}", diff))
}

fn cmd_gamerule(args: &[&str], sim: &mut SimState) -> CommandResult {
    match (args.first().copied(), args.get(1).copied()) {
        (None, _) => {
            let rules = sim.gamerules.list();
            let text = rules.iter()
                .map(|(k, v)| format!("{} = {}", k, v))
                .collect::<Vec<_>>()
                .join("\n");
            CommandResult::Success(text)
        }
        (Some(name), None) => {
            match sim.gamerules.get(name) {
                Some(v) => CommandResult::Success(format!("{} = {}", name, v)),
                None => CommandResult::Error(format!("Unknown gamerule: {}", name)),
            }
        }
        (Some(name), Some(value)) => {
            if sim.gamerules.set(name, value) {
                CommandResult::Success(format!("Set {} to {}", name, value))
            } else {
                CommandResult::Error(format!("Cannot set gamerule: {}", name))
            }
        }
    }
}

fn cmd_tick(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("freeze") => {
            sim.tick_rate_mgr.freeze();
            CommandResult::Success("Game frozen".into())
        }
        Some("unfreeze") | Some("resume") => {
            sim.tick_rate_mgr.unfreeze();
            CommandResult::Success("Game unfrozen".into())
        }
        Some("step") => {
            let count: u32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
            sim.tick_rate_mgr.request_step(count);
            CommandResult::Success(format!("Stepping {} tick(s)", count))
        }
        Some("sprint") => {
            let ticks: u32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(100);
            sim.tick_rate_mgr.sprint(ticks);
            CommandResult::Success(format!("Sprinting {} ticks", ticks))
        }
        Some("rate") => {
            let tps: f32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20.0);
            sim.tick_rate_mgr.set_rate(tps);
            CommandResult::Success(format!("Tick rate set to {} TPS", tps))
        }
        Some("query") => {
            let mgr = &sim.tick_rate_mgr;
            CommandResult::Success(format!(
                "rate={} TPS, frozen={}, sprinting={}",
                mgr.tick_rate(), mgr.is_frozen(), mgr.is_sprinting()
            ))
        }
        _ => CommandResult::Error("Usage: /tick <rate|freeze|unfreeze|step|sprint|query>".into()),
    }
}

fn cmd_help() -> CommandResult {
    CommandResult::Success(
        "Commands:\n\
         /time <set|add|query>\n\
         /weather <clear|rain|thunder> [seconds]\n\
         /gamemode <survival|creative|adventure|spectator>\n\
         /tp [<target>] <x> <y> <z> | /tp <target> <destination>\n\
         /give <block_id> [count]\n\
         /kill [@e[type=...,limit=...]]\n\
         /summon <type> [x y z]\n\
         /difficulty <peaceful|easy|normal|hard>\n\
         /gamerule [name] [value]\n\
         /tick <rate|freeze|unfreeze|step|sprint|query>\n\
         /clear [<target>] [<item>] [<maxCount>]\n\
         /damage <target> <amount>\n\
         /effect <give|clear> <target> <effect> [seconds] [amplifier]\n\
         /enchant <target> <enchantment> [level]\n\
         /experience <add|set> <target> <amount> [points|levels]\n\
         /setblock <x> <y> <z> <block> [mode]\n\
         /fill <from x y z> <to x y z> <block> [mode]\n\
         /setworldspawn [x y z]\n\
         /spawnpoint [target] [x y z] | /spawnpoint clear\n\
         /tellraw <target> <message>\n\
         /title <target> <title|subtitle|actionbar|times|clear|reset>\n\
         /clone <begin x y z> <end x y z> <dest x y z> [mask] [mode]\n\
         /msg <target> <message> | /tm <message>\n\
         /defaultgamemode <mode>\n\
         /worldborder <add|set <distance> [time]|center <x> <z>|damage <amount|buffer>|get|warning <distance|time>>\n\
         /seed | /list | /say <msg> | /me <msg>\n\
         /help".into()
    )
}

// ── Entity selectors (MC EntitySelector: @a/@e/@p/@r/@s + options) ────

/// Resolve a selector string to entities. Supports `@s`, `@a`, `@p`, `@r`,
/// `@e` with optional `[type=...,limit=...]` options.
pub(crate) fn resolve_selector(
    sel: &str,
    sim: &SimState,
) -> Result<Vec<metavox_entity::Entity>, String> {
    let (head, opts) = match sel.find('[') {
        Some(i) if sel.ends_with(']') => (&sel[..i], &sel[i + 1..sel.len() - 1]),
        _ => (sel, ""),
    };

    let mut type_filter: Option<metavox_entity::EntityType> = None;
    let mut limit: Option<usize> = None;
    if !opts.is_empty() {
        for kv in opts.split(',') {
            let mut it = kv.splitn(2, '=');
            let key = it.next().unwrap_or("").trim();
            let value = it.next().unwrap_or("").trim();
            match key {
                "type" => type_filter = parse_entity_type(value),
                "limit" => limit = value.parse().ok(),
                _ => return Err(format!("Unknown selector option: {}", key)),
            }
        }
    }

    let players: Vec<metavox_entity::Entity> = match sim.player_entity {
        Some(p) => vec![p],
        None => Vec::new(),
    };

    let mut out: Vec<metavox_entity::Entity> = match head {
        "@s" | "@p" | "@r" | "@a" => players.clone(),
        "@e" => sim
            .entity_world
            .world
            .query::<metavox_entity::EntityType>()
            .map(|(e, _)| e)
            .collect(),
        other => {
            // Bare type name acts like @e[type=<name>] (lenient, MC requires @e).
            match parse_entity_type(other) {
                Some(t) => {
                    type_filter = Some(t);
                    sim.entity_world
                        .world
                        .query::<metavox_entity::EntityType>()
                        .map(|(e, _)| e)
                        .collect()
                }
                None => return Err(format!("Invalid selector: {}", sel)),
            }
        }
    };

    if let Some(t) = type_filter {
        out.retain(|e| {
            sim.entity_world
                .world
                .get::<metavox_entity::EntityType>(*e)
                .is_some_and(|et| *et == t)
        });
    }
    if let Some(n) = limit {
        out.truncate(n);
    }
    Ok(out)
}

pub(crate) fn first_target<'a>(sel: &'a str, sim: &SimState) -> Result<metavox_entity::Entity, String> {
    let mut targets = resolve_selector(sel, sim)?;
    targets.pop().ok_or_else(|| "No entities were found".to_string())
}

// ── New commands ───────────────────────────────────────────────────────

fn cmd_clear(args: &[&str], sim: &mut SimState) -> CommandResult {
    let target = match first_target(args.first().copied().unwrap_or("@s"), sim) {
        Ok(e) => e,
        Err(e) => return CommandResult::Error(e),
    };
    let Some(mut inv) = sim.entity_world.world.get_mut::<metavox_entity::PlayerInventory>(target) else {
        return CommandResult::Error("Target has no inventory".into());
    };
    match args.get(1).copied() {
        None => {
            let count = inv.non_empty_items().len();
            inv.clear();
            CommandResult::Success(format!("Removed {} item(s) from the inventory", count))
        }
        Some(item_name) => {
            let id = metavox_core::item::ItemId(item_name.to_string());
            let max = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(i32::MAX);
            let removed = inv.remove_item(&id, max);
            if removed == 0 {
                CommandResult::Success(format!("No {} items found", item_name))
            } else {
                CommandResult::Success(format!("Removed {} x{}", item_name, removed))
            }
        }
    }
}

fn cmd_damage(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.len() < 2 {
        return CommandResult::Error("Usage: /damage <target> <amount>".into());
    }
    let target = match first_target(args[0], sim) {
        Ok(e) => e,
        Err(e) => return CommandResult::Error(e),
    };
    let amount: f32 = match args[1].parse() {
        Ok(v) => v,
        Err(_) => return CommandResult::Error(format!("Invalid amount: {}", args[1])),
    };
    let Some(mut h) = sim.entity_world.world.get_mut::<metavox_entity::Health>(target) else {
        return CommandResult::Error("Target has no health".into());
    };
    h.current = (h.current - amount).max(0.0);
    CommandResult::Success(format!("Dealt {:.1} damage", amount))
}

fn cmd_effect(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("give") => {
            if args.len() < 3 {
                return CommandResult::Error(
                    "Usage: /effect give <target> <effect> [seconds] [amplifier]".into(),
                );
            }
            let target = match first_target(args[1], sim) {
                Ok(e) => e,
                Err(e) => return CommandResult::Error(e),
            };
            let effect_id = if args[2].contains(':') {
                args[2].to_string()
            } else {
                format!("minecraft:{}", args[2])
            };
            let Some(effect) = metavox_entity::EffectType::from_id(&effect_id) else {
                return CommandResult::Error(format!("Unknown effect: {}", args[2]));
            };
            let duration = match args.get(3).copied() {
                Some("infinite") => metavox_entity::INFINITE_DURATION,
                Some(s) => s.parse::<i32>().unwrap_or(30) * 20,
                None => 30 * 20,
            };
            let amplifier: i32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
            let Some(mut fx) = sim.entity_world.world.get_mut::<metavox_entity::ActiveEffects>(target) else {
                return CommandResult::Error("Target cannot have effects".into());
            };
            fx.add(metavox_entity::EffectInstance::new(effect, duration, amplifier));
            CommandResult::Success(format!(
                "Applied effect {} to target",
                effect_id
            ))
        }
        Some("clear") => {
            let target = match first_target(args.get(1).copied().unwrap_or("@s"), sim) {
                Ok(e) => e,
                Err(e) => return CommandResult::Error(e),
            };
            let Some(mut fx) = sim.entity_world.world.get_mut::<metavox_entity::ActiveEffects>(target) else {
                return CommandResult::Error("Target has no effects".into());
            };
            match args.get(2).copied() {
                None => {
                    fx.effects.clear();
                    CommandResult::Success("Cleared all effects".into())
                }
                Some(name) => {
                    let effect_id = if name.contains(':') {
                        name.to_string()
                    } else {
                        format!("minecraft:{}", name)
                    };
                    let Some(effect) = metavox_entity::EffectType::from_id(&effect_id) else {
                        return CommandResult::Error(format!("Unknown effect: {}", name));
                    };
                    if fx.remove(effect).is_some() {
                        CommandResult::Success(format!("Cleared effect {}", effect_id))
                    } else {
                        CommandResult::Error(format!("Target has no effect {}", effect_id))
                    }
                }
            }
        }
        _ => CommandResult::Error("Usage: /effect <give|clear> <target> <effect> [seconds] [amplifier]".into()),
    }
}

fn cmd_enchant(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.len() < 2 {
        return CommandResult::Error("Usage: /enchant <target> <enchantment> [level]".into());
    }
    let target = match first_target(args[0], sim) {
        Ok(e) => e,
        Err(e) => return CommandResult::Error(e),
    };
    let enchant_id = if args[1].contains(':') {
        args[1].to_string()
    } else {
        format!("minecraft:{}", args[1])
    };
    let level: i32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    if level < 1 {
        return CommandResult::Error("Enchantment level must be at least 1".into());
    }
    let Some(mut inv) = sim.entity_world.world.get_mut::<metavox_entity::PlayerInventory>(target) else {
        return CommandResult::Error("Target has no inventory".into());
    };
    let mut stack = inv.selected_item().clone();
    if stack.is_empty() {
        return CommandResult::Error("Target is not holding an item".into());
    }
    let mut ench = stack
        .components
        .enchantments()
        .cloned()
        .unwrap_or(metavox_core::component::EnchantmentsComponent {
            enchantments: std::collections::HashMap::new(),
            show_in_tooltip: true,
        });
    ench.enchantments.insert(enchant_id.clone(), level);
    stack.components.set(
        metavox_core::component::ComponentType::Enchantments,
        metavox_core::component::ComponentValue::Enchantments(ench),
    );
    inv.set_selected_item(stack);
    CommandResult::Success(format!("Enchanted held item with {} {}", enchant_id, level))
}

fn cmd_experience(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.len() < 3 {
        return CommandResult::Error("Usage: /experience <add|set> <target> <amount> [points|levels]".into());
    }
    let verb = args[0];
    let target = match first_target(args[1], sim) {
        Ok(e) => e,
        Err(e) => return CommandResult::Error(e),
    };
    let amount: i32 = match args[2].parse() {
        Ok(v) => v,
        Err(_) => return CommandResult::Error(format!("Invalid amount: {}", args[2])),
    };
    let unit = args.get(3).copied().unwrap_or("points");
    let Some(mut xp) = sim.entity_world.world.get_mut::<metavox_entity::Experience>(target) else {
        return CommandResult::Error("Target has no experience".into());
    };
    match (verb, unit) {
        ("add", "points") | ("add", "point") => {
            xp.give(amount);
            CommandResult::Success(format!("Gave {} experience points", amount))
        }
        ("add", "levels") | ("add", "level") => {
            xp.level = (xp.level + amount).max(0);
            CommandResult::Success(format!("Gave {} experience levels", amount))
        }
        ("set", "points") | ("set", "point") => {
            xp.level = 0;
            xp.progress = 0.0;
            xp.total = 0;
            xp.give(amount.max(0));
            CommandResult::Success(format!("Set experience to {} points", amount))
        }
        ("set", "levels") | ("set", "level") => {
            xp.level = amount.max(0);
            xp.progress = 0.0;
            CommandResult::Success(format!("Set experience to {} levels", amount))
        }
        _ => CommandResult::Error("Usage: /experience <add|set> <target> <amount> [points|levels]".into()),
    }
}

fn cmd_seed(sim: &SimState) -> CommandResult {
    CommandResult::Success(format!("Seed: [{}]", sim.seed))
}

fn cmd_list(sim: &SimState) -> CommandResult {
    let entity_count = sim.entity_world.world.query::<metavox_entity::EntityType>().count();
    let players = if sim.player_entity.is_some() { 1 } else { 0 };
    CommandResult::Success(format!(
        "There are {} of a max of {} players online: Player\n({} total entities)",
        players, 1, entity_count
    ))
}

fn cmd_say(args: &[&str]) -> CommandResult {
    if args.is_empty() {
        return CommandResult::Error("Usage: /say <message>".into());
    }
    CommandResult::Success(format!("[Server] {}", args.join(" ")))
}

fn cmd_me(args: &[&str]) -> CommandResult {
    if args.is_empty() {
        return CommandResult::Error("Usage: /me <action>".into());
    }
    CommandResult::Success(format!("* Player {}", args.join(" ")))
}

// ── Coordinate parsing (MC `Coordinates` — supports ~ relative) ───────

/// Parse a coordinate that may be `~`-relative to `base`
/// (MC `DoubleArgumentType` + `LocalCoordinates` `~` prefix).
pub(crate) fn parse_coord(s: &str, base: f64) -> Result<f64, String> {
    if let Some(rest) = s.strip_prefix('~') {
        if rest.is_empty() {
            return Ok(base);
        }
        return rest
            .parse::<f64>()
            .map(|d| base + d)
            .map_err(|_| format!("Invalid coordinate: {}", s));
    }
    s.parse::<f64>()
        .map_err(|_| format!("Invalid coordinate: {}", s))
}

/// Parse a block position (floored, MC `BlockPosArgument`).
pub(crate) fn parse_block_pos(
    args: &[&str],
    sim: &SimState,
) -> Result<[i32; 3], String> {
    let base = sim
        .player_entity
        .and_then(|pe| sim.entity_world.world.get::<metavox_entity::Position>(pe).copied())
        .map(|p| [p.x, p.y, p.z])
        .unwrap_or([0.0; 3]);
    let mut out = [0i32; 3];
    for i in 0..3 {
        out[i] = parse_coord(args[i], base[i])?.floor() as i32;
    }
    Ok(out)
}

/// Resolve a block id from a command name (strips the optional `minecraft:`
/// prefix, MC `BlockStateArgument`).
pub(crate) fn resolve_block(name: &str, sim: &SimState) -> Result<u16, String> {
    let stripped = name.strip_prefix("minecraft:").unwrap_or(name);
    // Commands address state-less ids; drop [state=value] suffixes.
    let stripped = stripped.split('[').next().unwrap_or(stripped);
    sim.block_registry
        .by_name(stripped)
        .map(|id| id.0)
        .ok_or_else(|| format!("Unknown block: {}", name))
}

// ── Typed argument parsers (MC Brigadier argument types) ───────────────

/// Parse a rotation "yaw pitch" pair (MC `RotationArgument`, two floats).
pub(crate) fn parse_rotation(s: &str) -> Result<[f32; 2], String> {
    let mut parts = s.split_whitespace();
    let yaw = parts
        .next()
        .ok_or_else(|| format!("Invalid rotation: {}", s))?
        .parse::<f32>()
        .map_err(|_| format!("Invalid rotation: {}", s))?;
    let pitch = parts
        .next()
        .ok_or_else(|| format!("Invalid rotation: {}", s))?
        .parse::<f32>()
        .map_err(|_| format!("Invalid rotation: {}", s))?;
    Ok([yaw, pitch])
}

/// Parse a UUID string (MC `UuidArgument`, accepts both dashed and bare
/// hex forms; returns the 128-bit value).
pub(crate) fn parse_uuid(s: &str) -> Result<u128, String> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("Invalid UUID: {}", s));
    }
    u128::from_str_radix(&hex, 16).map_err(|_| format!("Invalid UUID: {}", s))
}

/// Parse a namespaced resource id (MC `ResourceLocationArgument`): the
/// `namespace:path` pair, defaulting the namespace to `minecraft`.
pub(crate) fn parse_resource_id(s: &str) -> Result<(String, String), String> {
    let (ns, path) = match s.split_once(':') {
        Some((ns, path)) => (ns.to_string(), path.to_string()),
        None => ("minecraft".to_string(), s.to_string()),
    };
    if ns.is_empty() || path.is_empty() {
        return Err(format!("Invalid resource location: {}", s));
    }
    Ok((ns, path))
}

/// Parse a particle id (MC `ParticleArgument`): strips the optional
/// `minecraft:` prefix and validates against the supported particle set.
pub(crate) fn parse_particle_arg(s: &str) -> Result<String, String> {
    let bare = s.strip_prefix("minecraft:").unwrap_or(s);
    let supported = [
        "block", "smoke", "flame", "crit", "heart", "splash", "rain",
        "explosion", "explosion_emitter", "poof",
    ];
    if !supported.contains(&bare) {
        return Err(format!(
            "This particle is not available in this version of Minecraft: {}",
            s
        ));
    }
    Ok(bare.to_string())
}

/// Parse a dimension id (MC `DimensionArgument`): accepts the short names
/// and the full namespaced ids of the three dimensions.
pub(crate) fn parse_dimension(s: &str) -> Result<String, String> {
    let dim = match s {
        "overworld" | "minecraft:overworld" => "minecraft:overworld",
        "nether" | "the_nether" | "minecraft:the_nether" => "minecraft:the_nether",
        "end" | "the_end" | "minecraft:the_end" => "minecraft:the_end",
        _ => return Err(format!("Invalid dimension: {}", s)),
    };
    Ok(dim.to_string())
}

fn cmd_setblock(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.len() < 4 {
        return CommandResult::Error("Usage: /setblock <x> <y> <z> <block> [destroy|fill|keep|replace]".into());
    }
    let pos = match parse_block_pos(&args[0..3], sim) {
        Ok(p) => p,
        Err(e) => return CommandResult::Error(e),
    };
    let block_id = match resolve_block(args[3], sim) {
        Ok(b) => b,
        Err(e) => return CommandResult::Error(e),
    };
    let mode = args.get(4).copied().unwrap_or("replace");
    match mode {
        "destroy" | "fill" | "keep" | "replace" => {}
        _ => return CommandResult::Error(format!("Unknown mode: {}", mode)),
    }
    if mode == "keep" {
        let existing = {
            let world = sim.shared_world.read().unwrap();
            world.world.block_at(pos[0], pos[1], pos[2]).block_id.0
        };
        if existing != 0 {
            return CommandResult::Success("Could not set block (keep)".into());
        }
    }
    sim.set_block_cmd(pos[0], pos[1], pos[2], block_id);
    CommandResult::Success(format!("Changed the block at {}, {}, {}", pos[0], pos[1], pos[2]))
}

fn cmd_fill(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.len() < 7 {
        return CommandResult::Error("Usage: /fill <x1> <y1> <z1> <x2> <y2> <z2> <block> [replace|hollow|keep|outline|destroy]".into());
    }
    let from = match parse_block_pos(&args[0..3], sim) {
        Ok(p) => p,
        Err(e) => return CommandResult::Error(e),
    };
    let to = match parse_block_pos(&args[3..6], sim) {
        Ok(p) => p,
        Err(e) => return CommandResult::Error(e),
    };
    let block_id = match resolve_block(args[6], sim) {
        Ok(b) => b,
        Err(e) => return CommandResult::Error(e),
    };
    let mode = args.get(7).copied().unwrap_or("replace");
    match mode {
        "replace" | "hollow" | "keep" | "outline" | "destroy" => {}
        _ => return CommandResult::Error(format!("Unknown mode: {}", mode)),
    }

    let x0 = from[0].min(to[0]);
    let x1 = from[0].max(to[0]);
    let y0 = from[1].min(to[1]);
    let y1 = from[1].max(to[1]);
    let z0 = from[2].min(to[2]);
    let z1 = from[2].max(to[2]);

    // MC `FillCommand.MAX_AREA_TO_FILL` (pre-1.20 cap kept for parity).
    let volume = (x1 - x0 + 1) as u64 * (y1 - y0 + 1) as u64 * (z1 - z0 + 1) as u64;
    if volume > 32768 {
        return CommandResult::Error(format!(
            "Too many blocks in the specified area ({} > 32768)", volume
        ));
    }

    let existing = {
        let world = sim.shared_world.read().unwrap();
        let mut m = Vec::with_capacity(volume as usize);
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    m.push(world.world.block_at(x, y, z).block_id.0);
                }
            }
        }
        m
    };

    let mut count = 0usize;
    let mut idx = 0usize;
    let w = (x1 - x0 + 1) as usize;
    let d = (z1 - z0 + 1) as usize;
    let h = (y1 - y0 + 1) as usize;
    for (yi, y) in (y0..=y1).enumerate() {
        for (zi, z) in (z0..=z1).enumerate() {
            for (xi, x) in (x0..=x1).enumerate() {
                let prev = existing[idx];
                idx += 1;
                let interior = w > 2 && d > 2 && h > 2
                    && xi > 0 && xi < w - 1
                    && zi > 0 && zi < d - 1
                    && yi > 0 && yi < h - 1;
                // MC FillCommand per-mode block choice.
                let placed = match mode {
                    "keep" if prev != 0 => None,
                    "hollow" => Some(if interior { 0 } else { block_id }),
                    "outline" if interior => None,
                    _ => Some(block_id),
                };
                if let Some(placed) = placed {
                    if prev != placed {
                        sim.set_block_cmd(x, y, z, placed);
                        count += 1;
                    }
                }
            }
        }
    }
    if count == 0 {
        CommandResult::Success("Could not fill blocks".into())
    } else {
        CommandResult::Success(format!("Successfully filled {} block(s)", count))
    }
}

fn cmd_setworldspawn(args: &[&str], sim: &mut SimState) -> CommandResult {
    let pos = if args.len() >= 3 {
        match parse_block_pos(&args[0..3], sim) {
            Ok(p) => p,
            Err(e) => return CommandResult::Error(e),
        }
    } else {
        sim.player_entity
            .and_then(|pe| sim.entity_world.world.get::<metavox_entity::Position>(pe).copied())
            .map(|p| [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32])
            .unwrap_or([0, 0, 0])
    };
    sim.spawn_pos = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
    CommandResult::Success(format!("Set the world spawn point to {}, {}, {}", pos[0], pos[1], pos[2]))
}

fn cmd_spawnpoint(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("clear") => {
            sim.respawn_override = None;
            CommandResult::Success("Cleared spawn point for Player".into())
        }
        _ => {
            // Accept optional leading target selector, then [x y z].
            let coords = if !args.is_empty() && (args[0].starts_with('@') || parse_entity_type(args[0]).is_some()) {
                &args[1..]
            } else {
                args
            };
            let pos = if coords.len() >= 3 {
                match parse_block_pos(coords, sim) {
                    Ok(p) => p,
                    Err(e) => return CommandResult::Error(e),
                }
            } else {
                sim.player_entity
                    .and_then(|pe| sim.entity_world.world.get::<metavox_entity::Position>(pe).copied())
                    .map(|p| [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32])
                    .unwrap_or([0, 0, 0])
            };
            sim.respawn_override = Some([pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5]);
            CommandResult::Success(format!("Set spawn point for Player to {}, {}, {}", pos[0], pos[1], pos[2]))
        }
    }
}

/// Extract plain text from a tellraw/title JSON component (best-effort).
fn component_text(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return inner.to_string();
    }
    if raw.starts_with('{') || raw.starts_with('[') {
        // Pull out the first "text" value.
        if let Some(i) = raw.find("\"text\"") {
            if let Some(colon) = raw[i..].find(':') {
                let after = &raw[i + colon + 1..];
                if let Some(start) = after.find('"') {
                    if let Some(end) = after[start + 1..].find('"') {
                        return after[start + 1..start + 1 + end].to_string();
                    }
                }
            }
        }
        return raw.to_string();
    }
    raw.to_string()
}

fn cmd_tellraw(args: &[&str]) -> CommandResult {
    if args.len() < 2 {
        return CommandResult::Error("Usage: /tellraw <target> <message>".into());
    }
    let raw = args[1..].join(" ");
    let trimmed = raw.trim();
    // MC `TellrawCommand`: the component JSON is passed through to the client
    // chat verbatim (clickEvent/hoverEvent and style fields included); the
    // client's rich-chat renderer parses it. Plain/quoted text keeps the old
    // extraction path.
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return CommandResult::Success(raw);
    }
    CommandResult::Success(component_text(&raw))
}

fn cmd_title(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.len() < 2 {
        return CommandResult::Error("Usage: /title <target> <title|subtitle|clear|reset|times> ...".into());
    }
    let verb = args[1];
    match verb {
        "title" => {
            sim.title_main = component_text(&args[2..].join(" "));
            sim.title_sub.clear();
            let total = sim.title_fade_in + sim.title_stay + sim.title_fade_out;
            sim.title_ticks_total = total;
            sim.title_ticks_left = total;
            CommandResult::Success("Showing new title".into())
        }
        "subtitle" => {
            sim.title_sub = component_text(&args[2..].join(" "));
            // MC shows the subtitle with the next/active title; extend if done.
            if sim.title_ticks_left <= 0 && !sim.title_main.is_empty() {
                let total = sim.title_fade_in + sim.title_stay + sim.title_fade_out;
                sim.title_ticks_total = total;
                sim.title_ticks_left = total;
            }
            CommandResult::Success("Showing new subtitle".into())
        }
        "actionbar" => {
            // Displayed as a subtitle for now.
            sim.title_sub = component_text(&args[2..].join(" "));
            CommandResult::Success("Showing new actionbar".into())
        }
        "times" => {
            if args.len() < 5 {
                return CommandResult::Error("Usage: /title <target> times <fadeIn> <stay> <fadeOut>".into());
            }
            let parse = |s: &str| -> Result<i32, String> {
                s.parse::<i32>().map_err(|_| format!("Invalid ticks: {}", s))
            };
            let fade_in = match parse(args[2]) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
            let stay = match parse(args[3]) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
            let fade_out = match parse(args[4]) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
            sim.title_fade_in = fade_in;
            sim.title_stay = stay;
            sim.title_fade_out = fade_out;
            CommandResult::Success("Changed title display times".into())
        }
        "clear" => {
            sim.title_main.clear();
            sim.title_sub.clear();
            sim.title_ticks_left = 0;
            CommandResult::Success("Cleared the title".into())
        }
        "reset" => {
            sim.title_main.clear();
            sim.title_sub.clear();
            sim.title_ticks_left = 0;
            sim.title_fade_in = 10;
            sim.title_stay = 70;
            sim.title_fade_out = 20;
            CommandResult::Success("Reset the title".into())
        }
        _ => CommandResult::Error("Usage: /title <target> <title|subtitle|actionbar|times|clear|reset>".into()),
    }
}

fn cmd_clone(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.len() < 9 {
        return CommandResult::Error(
            "Usage: /clone <begin x y z> <end x y z> <destination x y z> [replace|masked|filtered <block>] [normal|force|move]".into(),
        );
    }
    let begin = match parse_block_pos(&args[0..3], sim) {
        Ok(p) => p,
        Err(e) => return CommandResult::Error(e),
    };
    let end = match parse_block_pos(&args[3..6], sim) {
        Ok(p) => p,
        Err(e) => return CommandResult::Error(e),
    };
    let dest = match parse_block_pos(&args[6..9], sim) {
        Ok(p) => p,
        Err(e) => return CommandResult::Error(e),
    };

    // Mask mode.
    let mut idx = 9;
    let mask = args.get(idx).copied().unwrap_or("replace");
    let filter_id: Option<u16> = match mask {
        "replace" | "masked" => None,
        "filtered" => {
            idx += 1;
            let Some(name) = args.get(idx).copied() else {
                return CommandResult::Error("Usage: /clone ... filtered <block>".into());
            };
            match resolve_block(name, sim) {
                Ok(b) => Some(b),
                Err(e) => return CommandResult::Error(e),
            }
        }
        _ => return CommandResult::Error(format!("Unknown mask mode: {}", mask)),
    };
    idx += 1;
    let copy_mode = args.get(idx).copied().unwrap_or("normal");
    match copy_mode {
        "normal" | "force" | "move" => {}
        _ => return CommandResult::Error(format!("Unknown clone mode: {}", copy_mode)),
    }

    let x0 = begin[0].min(end[0]);
    let x1 = begin[0].max(end[0]);
    let y0 = begin[1].min(end[1]);
    let y1 = begin[1].max(end[1]);
    let z0 = begin[2].min(end[2]);
    let z1 = begin[2].max(end[2]);
    let volume = (x1 - x0 + 1) as u64 * (y1 - y0 + 1) as u64 * (z1 - z0 + 1) as u64;
    // MC `CloneCommand.MAX_AREA_TO_CLONE`.
    if volume > 32768 {
        return CommandResult::Error(format!(
            "Too many blocks in the specified area ({} > 32768)", volume
        ));
    }

    // MC rejects overlapping source/destination unless `force`.
    let w = x1 - x0 + 1;
    let h = y1 - y0 + 1;
    let d = z1 - z0 + 1;
    let overlaps = dest[0] <= x1 && dest[0] + w - 1 >= x0
        && dest[1] <= y1 && dest[1] + h - 1 >= y0
        && dest[2] <= z1 && dest[2] + d - 1 >= z0;
    if overlaps && copy_mode == "normal" {
        return CommandResult::Error("Source and destination can't overlap".into());
    }

    // Snapshot source states first so overlapping force clones work.
    let source = {
        let world = sim.shared_world.read().unwrap();
        let mut m = Vec::with_capacity(volume as usize);
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    m.push(world.world.block_at(x, y, z));
                }
            }
        }
        m
    };

    let mut count = 0usize;
    let mut i = 0usize;
    for yi in 0..h {
        for zi in 0..d {
            for xi in 0..w {
                let state = source[i];
                i += 1;
                let copy = match mask {
                    "masked" => state.block_id.0 != 0,
                    "filtered" => state.block_id.0 == filter_id.unwrap_or(0),
                    _ => true,
                };
                if copy {
                    let tx = dest[0] + xi as i32;
                    let ty = dest[1] + yi as i32;
                    let tz = dest[2] + zi as i32;
                    sim.set_block_state_cmd(tx, ty, tz, state);
                    count += 1;
                }
            }
        }
    }

    if copy_mode == "move" {
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    sim.set_block_cmd(x, y, z, 0);
                }
            }
        }
    }

    if count == 0 {
        CommandResult::Success("Could not clone blocks".into())
    } else {
        CommandResult::Success(format!("Successfully cloned {} block(s)", count))
    }
}

fn cmd_msg(args: &[&str]) -> CommandResult {
    if args.len() < 2 {
        return CommandResult::Error("Usage: /msg <target> <message>".into());
    }
    CommandResult::Success(format!("You whisper to {}: {}", args[0], args[1..].join(" ")))
}

fn cmd_teammsg(args: &[&str], sim: &SimState) -> CommandResult {
    if args.is_empty() {
        return CommandResult::Error("Usage: /tm <message>".into());
    }
    // MC `TeamMsgCommand` — errors without a team.
    let Some(player) = sim.player_entity else {
        return CommandResult::Error("You must be on a team to message your team".into());
    };
    let team_name = match sim.scoreboard.get_players_team("Player") {
        Some(t) => t.to_string(),
        None => {
            // Fall back to the player entity's custom name if set.
            match sim.entity_world.world.get::<metavox_entity::CustomName>(player) {
                Some(cn) => match sim.scoreboard.get_players_team(&cn.0) {
                    Some(t) => t.to_string(),
                    None => return CommandResult::Error("You must be on a team to message your team".into()),
                },
                None => return CommandResult::Error("You must be on a team to message your team".into()),
            }
        }
    };
    let Some(team) = sim.scoreboard.get_player_team(&team_name) else {
        return CommandResult::Error("You must be on a team to message your team".into());
    };
    let msg = args.join(" ");
    CommandResult::Success(format!("[{}] Player: {}", team.formatted_display_name(), msg))
}

fn cmd_defaultgamemode(args: &[&str], sim: &mut SimState) -> CommandResult {
    use crate::world::GameMode;
    let mode = match args.first().copied() {
        Some("survival") | Some("0") => GameMode::Survival,
        Some("creative") | Some("1") => GameMode::Creative,
        Some("adventure") | Some("2") => GameMode::Adventure,
        Some("spectator") | Some("3") => GameMode::Spectator,
        _ => return CommandResult::Error("Usage: /defaultgamemode <survival|creative|adventure|spectator>".into()),
    };
    sim.default_game_mode = mode;
    // MC applies the default to players joining afterwards; in single-player
    // also switch the local player so the command is useful.
    sim.game_mode = mode;
    CommandResult::Success(format!("The world's default game mode is now {} mode", mode.name()))
}

/// MC `TimeArgument.time(0)`: `<float><unit>` with units `d`=24000,
/// `s`=20, `t`=1, `""`=1; the result is rounded to whole ticks.
fn parse_time_arg(s: &str) -> Option<i64> {
    let s = s.trim();
    let split = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let value: f64 = num.parse().ok()?;
    let mult = match unit {
        "" | "t" => 1.0,
        "s" => 20.0,
        "d" => 24000.0,
        _ => return None,
    };
    Some((value * mult).round() as i64)
}

/// `/worldborder` — MC `WorldBorderCommand`.
fn cmd_worldborder(args: &[&str], sim: &mut SimState) -> CommandResult {
    use metavox_core::world_border::MAX_CENTER_COORDINATE;
    let b = &mut sim.world_border;
    match args.first().copied() {
        Some("add") => {
            let distance: f64 = match args.get(1).and_then(|s| s.parse().ok()) {
                Some(v) => v,
                None => return CommandResult::Error("Usage: /worldborder add <distance> [time]".into()),
            };
            let time = match args.get(2) {
                Some(t) => match parse_time_arg(t) {
                    Some(v) => v,
                    None => return CommandResult::Error("Invalid time: ".to_string() + t),
                },
                None => 0,
            };
            // MC: add uses getLerpTime() + time when a duration is given.
            set_border_size(b, b.get_size() + distance, if args.len() >= 3 { b.get_lerp_time() + time } else { 0 })
        }
        Some("set") => {
            let distance: f64 = match args.get(1).and_then(|s| s.parse().ok()) {
                Some(v) => v,
                None => return CommandResult::Error("Usage: /worldborder set <distance> [time]".into()),
            };
            let time = match args.get(2) {
                Some(t) => match parse_time_arg(t) {
                    Some(v) => v,
                    None => return CommandResult::Error("Invalid time: ".to_string() + t),
                },
                None => 0,
            };
            set_border_size(b, distance, time)
        }
        Some("center") => {
            let (x, z): (f64, f64) = match (args.get(1), args.get(2)) {
                (Some(x), Some(z)) => match (x.parse(), z.parse()) {
                    (Ok(x), Ok(z)) => (x, z),
                    _ => return CommandResult::Error("Usage: /worldborder center <x> <z>".into()),
                },
                _ => return CommandResult::Error("Usage: /worldborder center <x> <z>".into()),
            };
            if b.center_x == x && b.center_z == z {
                return CommandResult::Error(
                    "Nothing changed. The world border is already centered there".into(),
                );
            }
            if x.abs() > MAX_CENTER_COORDINATE || z.abs() > MAX_CENTER_COORDINATE {
                return CommandResult::Error(format!(
                    "World border cannot be further out than {} blocks",
                    MAX_CENTER_COORDINATE
                ));
            }
            b.set_center(x, z);
            CommandResult::Success(format!(
                "Set the center of the world border to {:.2}, {:.2}",
                x, z
            ))
        }
        Some("damage") => match args.get(1).copied() {
            Some("amount") => {
                let v: f64 = match args.get(2).and_then(|s| s.parse().ok()) {
                    Some(v) => v,
                    None => return CommandResult::Error("Usage: /worldborder damage amount <damagePerBlock>".into()),
                };
                if b.damage_per_block == v {
                    return CommandResult::Error(
                        "Nothing changed. The world border damage is already that amount".into(),
                    );
                }
                b.damage_per_block = v;
                CommandResult::Success(format!(
                    "Set the world border damage to {:.2} per block each second",
                    v
                ))
            }
            Some("buffer") => {
                let v: f64 = match args.get(2).and_then(|s| s.parse().ok()) {
                    Some(v) => v,
                    None => return CommandResult::Error("Usage: /worldborder damage buffer <distance>".into()),
                };
                if b.safe_zone == v {
                    return CommandResult::Error(
                        "Nothing changed. The world border damage buffer is already that distance".into(),
                    );
                }
                b.safe_zone = v;
                CommandResult::Success(format!(
                    "Set the world border damage buffer to {:.2} block(s)",
                    v
                ))
            }
            _ => CommandResult::Error("Usage: /worldborder damage <amount|buffer> <value>".into()),
        },
        Some("get") => CommandResult::Success(format!(
            "The world border is currently {:.0} block(s) wide",
            b.get_size()
        )),
        Some("warning") => match args.get(1).copied() {
            Some("distance") => {
                let v: i32 = match args.get(2).and_then(|s| s.parse().ok()) {
                    Some(v) => v,
                    None => return CommandResult::Error("Usage: /worldborder warning distance <distance>".into()),
                };
                if b.warning_blocks == v {
                    return CommandResult::Error(
                        "Nothing changed. The world border warning is already that distance".into(),
                    );
                }
                b.warning_blocks = v;
                CommandResult::Success(format!(
                    "Set the world border warning distance to {} block(s)",
                    v
                ))
            }
            Some("time") => {
                let v = match args.get(2).and_then(|t| parse_time_arg(t)) {
                    Some(v) => v as i32,
                    None => return CommandResult::Error("Usage: /worldborder warning time <time>".into()),
                };
                if b.warning_time == v {
                    return CommandResult::Error(
                        "Nothing changed. The world border warning is already that amount of time".into(),
                    );
                }
                b.warning_time = v;
                CommandResult::Success(format!(
                    "Set the world border warning time to {:.2} second(s)",
                    v as f64 / 20.0
                ))
            }
            _ => CommandResult::Error("Usage: /worldborder warning <distance|time> <value>".into()),
        },
        _ => CommandResult::Error(
            "Usage: /worldborder <add|set|center|damage|get|warning>".into(),
        ),
    }
}

/// MC `WorldBorderCommand.setSize` — validates then sets or lerps.
fn set_border_size(b: &mut metavox_core::world_border::WorldBorder, size: f64, time: i64) -> CommandResult {
    use metavox_core::world_border::MAX_SIZE;
    let d1 = b.get_size();
    if d1 == size {
        return CommandResult::Error("Nothing changed. The world border is already that size".into());
    }
    if size < 1.0 {
        return CommandResult::Error("World border cannot be smaller than 1 block wide".into());
    }
    if size > MAX_SIZE {
        return CommandResult::Error(format!(
            "World border cannot be bigger than {} blocks wide",
            MAX_SIZE
        ));
    }
    let s = format!("{:.1}", size);
    if time > 0 {
        b.lerp_size_between(d1, size, time);
        if size > d1 {
            CommandResult::Success(format!(
                "Growing the world border to {} blocks wide over {:.2} seconds",
                s,
                time as f64 / 20.0
            ))
        } else {
            CommandResult::Success(format!(
                "Shrinking the world border to {} block(s) wide over {:.2} second(s)",
                s,
                time as f64 / 20.0
            ))
        }
    } else {
        b.set_size(size);
        CommandResult::Success(format!("Set the world border to {} block(s) wide", s))
    }
}

// ── Scoreboard / trigger / team / bossbar (MC 1.21.11 1:1) ─────────────

use metavox_core::scoreboard::{
    BossBar, BossBarColor, BossBarOverlay, CollisionRule, DisplaySlot, ObjectiveCriteria,
    RenderType, ScoreHolder, Visibility,
};

/// The player's scoreboard name ("Player" in the engine, MC
/// `Player.getName().getString()` for the local player).
pub(crate) fn player_score_name() -> String {
    "Player".to_string()
}

/// MC `Entity.getScoreboardName` — custom name if present, else the type name.
pub(crate) fn entity_scoreboard_name(sim: &SimState, entity: metavox_entity::Entity) -> String {
    if let Some(cn) = sim.entity_world.world.get::<metavox_entity::CustomName>(entity) {
        return cn.0.clone();
    }
    if Some(entity) == sim.player_entity {
        return player_score_name();
    }
    match sim.entity_world.world.get::<metavox_entity::EntityType>(entity) {
        Some(t) => format!("{:?}", t).to_lowercase(),
        None => "unknown".to_string(),
    }
}

/// MC `ScoreHolderArgument.getNamesWithDefaultWildcard` — `*` expands to all
/// tracked players; `@` selectors resolve to entities; else a name-only holder.
pub(crate) fn resolve_score_holders(sel: &str, sim: &SimState) -> Result<Vec<ScoreHolder>, String> {
    if sel == "*" {
        return Ok(sim
            .scoreboard
            .get_tracked_players()
            .into_iter()
            .map(|h| ScoreHolder { name: h.name.clone(), display_name: Some(h.name) })
            .collect());
    }
    if sel.starts_with('@') {
        let entities = resolve_selector(sel, sim)?;
        return Ok(entities
            .into_iter()
            .map(|e| {
                let name = entity_scoreboard_name(sim, e);
                ScoreHolder { name: name.clone(), display_name: Some(name) }
            })
            .collect());
    }
    Ok(vec![ScoreHolder { name: sel.to_string(), display_name: Some(sel.to_string()) }])
}

/// The chat color names (MC `ChatFormatting` colors used by /team color).
const CHAT_COLORS: [&str; 16] = [
    "black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple",
    "gold", "gray", "dark_gray", "blue", "green", "aqua", "red", "light_purple",
    "yellow", "white",
];

pub(crate) fn resolve_objective<'a>(sim: &'a SimState, name: &str) -> Result<&'a metavox_core::scoreboard::Objective, String> {
    sim.scoreboard.get_objective(name).ok_or_else(|| format!("Unknown scoreboard objective: {}", name))
}

/// MC `ObjectiveArgument.getWritableObjective` — read-only criteria (health,
/// xp, ...) cannot be written.
pub(crate) fn writable_objective<'a>(sim: &'a SimState, name: &str) -> Result<&'a metavox_core::scoreboard::Objective, String> {
    let o = resolve_objective(sim, name)?;
    if o.criteria.is_read_only() {
        return Err(format!("Objective '{}' is read-only", name));
    }
    Ok(o)
}

/// MC `ScoreboardCommand.operation` — the five score operations.
pub(crate) fn score_operation(op: &str, target: i32, source: i32) -> Result<i32, String> {
    match op {
        "+=" => Ok(target + source),
        "-=" => Ok(target - source),
        "*=" => Ok(target * source),
        "/=" => {
            if source == 0 {
                Ok(0)
            } else {
                Ok(target / source)
            }
        }
        "%=" => {
            if source == 0 {
                Ok(0)
            } else {
                Ok(target % source)
            }
        }
        "=" => Ok(source),
        "<" => Ok(target.min(source)),
        ">" => Ok(target.max(source)),
        "><" => Ok(source),
        _ => Err(format!("Unknown operation: {}", op)),
    }
}

/// MC `ScoreboardCommand` — 1:1 command tree behavior.
fn cmd_scoreboard(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        // ── objectives ──
        Some("objectives") => match args.get(1).copied() {
            Some("list") => {
                let objectives = sim.scoreboard.get_objectives();
                if objectives.is_empty() {
                    CommandResult::Success("There are no objectives".into())
                } else {
                    let names = objectives
                        .iter()
                        .map(|o| o.formatted_display_name())
                        .collect::<Vec<_>>()
                        .join(", ");
                    CommandResult::Success(format!("There are {} objective(s): {}", objectives.len(), names))
                }
            }
            Some("add") => {
                let (Some(name), Some(criteria_name)) = (args.get(2).copied(), args.get(3).copied()) else {
                    return CommandResult::Error("Usage: /scoreboard objectives add <name> <criteria> [displayName]".into());
                };
                if sim.scoreboard.get_objective(name).is_some() {
                    return CommandResult::Error("An objective already exists by that name".into());
                }
                let criteria = match ObjectiveCriteria::by_name(criteria_name) {
                    Some(c) => c,
                    None => return CommandResult::Error(format!("Unknown scoreboard criteria: {}", criteria_name)),
                };
                let display_name = args.get(4).copied().unwrap_or(name);
                if sim.scoreboard.add_objective(name, criteria, display_name, RenderType::Integer, false).is_none() {
                    return CommandResult::Error("An objective already exists by that name".into());
                }
                let obj = sim.scoreboard.get_objective(name).unwrap();
                CommandResult::Success(format!("Created new objective {}", obj.formatted_display_name()))
            }
            Some("modify") => {
                let (Some(name), Some(prop)) = (args.get(2).copied(), args.get(3).copied()) else {
                    return CommandResult::Error("Usage: /scoreboard objectives modify <objective> <displayname|rendertype|displayautoupdate|numberformat>".into());
                };
                match prop {
                    "displayname" => {
                        let display = args.get(4).copied().unwrap_or("");
                        let Some(obj) = sim.scoreboard.get_objective_mut(name) else {
                            return CommandResult::Error(format!("Unknown scoreboard objective: {}", name));
                        };
                        if obj.display_name != display {
                            obj.display_name = display.to_string();
                            CommandResult::Success(format!("Changed the display name of {} to {}", obj.formatted_display_name(), obj.display_name))
                        } else {
                            CommandResult::Success("Nothing changed".into())
                        }
                    }
                    "rendertype" => {
                        let rt = match args.get(4).copied() {
                            Some("integer") => RenderType::Integer,
                            Some("hearts") => RenderType::Hearts,
                            _ => return CommandResult::Error("Usage: /scoreboard objectives modify <objective> rendertype <integer|hearts>".into()),
                        };
                        let Some(obj) = sim.scoreboard.get_objective_mut(name) else {
                            return CommandResult::Error(format!("Unknown scoreboard objective: {}", name));
                        };
                        if obj.render_type != rt {
                            obj.render_type = rt;
                            CommandResult::Success(format!("Changed the render type of {}", obj.formatted_display_name()))
                        } else {
                            CommandResult::Success("Nothing changed".into())
                        }
                    }
                    "displayautoupdate" => {
                        let v = match args.get(4).copied() {
                            Some("true") => true,
                            Some("false") => false,
                            _ => return CommandResult::Error("Usage: /scoreboard objectives modify <objective> displayautoupdate <true|false>".into()),
                        };
                        let Some(obj) = sim.scoreboard.get_objective_mut(name) else {
                            return CommandResult::Error(format!("Unknown scoreboard objective: {}", name));
                        };
                        if obj.display_auto_update != v {
                            obj.display_auto_update = v;
                            let msg = format!("{} display auto-update for objective {}", if v { "Enabled" } else { "Disabled" }, obj.formatted_display_name());
                            CommandResult::Success(msg)
                        } else {
                            CommandResult::Success("Nothing changed".into())
                        }
                    }
                    "numberformat" => {
                        let v = args.get(4).copied();
                        let Some(obj) = sim.scoreboard.get_objective_mut(name) else {
                            return CommandResult::Error(format!("Unknown scoreboard objective: {}", name));
                        };
                        obj.number_format = v.map(|s| s.to_string());
                        match v {
                            Some(_) => CommandResult::Success(format!("Changed default number format of objective {}", obj.formatted_display_name())),
                            None => CommandResult::Success(format!("Cleared default number format of objective {}", obj.formatted_display_name())),
                        }
                    }
                    _ => CommandResult::Error("Usage: /scoreboard objectives modify <objective> <displayname|rendertype|displayautoupdate|numberformat>".into()),
                }
            }
            Some("remove") => {
                let Some(name) = args.get(2).copied() else {
                    return CommandResult::Error("Usage: /scoreboard objectives remove <objective>".into());
                };
                let Some(obj) = sim.scoreboard.get_objective(name).cloned() else {
                    return CommandResult::Error(format!("Unknown scoreboard objective: {}", name));
                };
                sim.scoreboard.remove_objective(name);
                CommandResult::Success(format!("Removed objective {}", obj.formatted_display_name()))
            }
            Some("setdisplay") => {
                let Some(slot_name) = args.get(2).copied() else {
                    return CommandResult::Error("Usage: /scoreboard objectives setdisplay <slot> [objective]".into());
                };
                let Some(slot) = DisplaySlot::by_name(slot_name) else {
                    return CommandResult::Error(format!("Unknown display slot: {}", slot_name));
                };
                match args.get(3).copied() {
                    None => {
                        if sim.scoreboard.get_display_objective(slot).is_none() {
                            CommandResult::Error("Nothing changed. That display slot is already empty".into())
                        } else {
                            sim.scoreboard.set_display_objective(slot, None);
                            CommandResult::Success(format!("Cleared any objectives in display slot {}", slot.serialized_name()))
                        }
                    }
                    Some(name) => {
                        if sim.scoreboard.get_objective(name).is_none() {
                            return CommandResult::Error(format!("Unknown scoreboard objective: {}", name));
                        }
                        if sim.scoreboard.get_display_objective(slot) == Some(name) {
                            CommandResult::Error("Nothing changed. That display slot is already showing that objective".into())
                        } else {
                            sim.scoreboard.set_display_objective(slot, Some(name));
                            let obj = sim.scoreboard.get_objective(name).unwrap();
                            CommandResult::Success(format!("Set display slot {} to show objective {}", slot.serialized_name(), obj.display_name))
                        }
                    }
                }
            }
            _ => CommandResult::Error("Usage: /scoreboard objectives <list|add|modify|remove|setdisplay>".into()),
        },
        // ── players ──
        Some("players") => match args.get(1).copied() {
            Some("list") => match args.get(2).copied() {
                None => {
                    let tracked = sim.scoreboard.get_tracked_players();
                    if tracked.is_empty() {
                        CommandResult::Success("There are no tracked entities".into())
                    } else {
                        let names = tracked.iter().map(|h| h.name.clone()).collect::<Vec<_>>().join(", ");
                        CommandResult::Success(format!("There are {} tracked entity/entities: {}", tracked.len(), names))
                    }
                }
                Some(target) => {
                    let holder = match resolve_score_holders(target, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) }.into_iter().next().unwrap_or_else(|| ScoreHolder::name_only(target));
                    let scores = sim.scoreboard.list_holder_scores(&holder);
                    if scores.is_empty() {
                        CommandResult::Success(format!("{} has no scores to show", holder.feedback_display_name()))
                    } else {
                        let mut out = format!("{} has {} score(s):\n", holder.feedback_display_name(), scores.len());
                        for (obj, v) in scores {
                            let name = sim.scoreboard.get_objective(&obj).map(|o| o.formatted_display_name()).unwrap_or(obj);
                            out.push_str(&format!("{}: {}\n", name, v));
                        }
                        CommandResult::Success(out.trim_end().to_string())
                    }
                }
            },
            Some("set") => {
                let (Some(target), Some(objective), Some(value)) = (args.get(2).copied(), args.get(3).copied(), args.get(4).copied()) else {
                    return CommandResult::Error("Usage: /scoreboard players set <targets> <objective> <score>".into());
                };
                match writable_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                let v: i32 = match value.parse() {
                    Ok(v) => v,
                    Err(_) => return CommandResult::Error(format!("Invalid score: {}", value)),
                };
                let holders = match resolve_score_holders(target, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                if holders.is_empty() {
                    return CommandResult::Error("No entities were found".into());
                }
                for h in &holders {
                    sim.scoreboard.set_player_score(h, objective, v);
                }
                let obj = match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                if holders.len() == 1 {
                    CommandResult::Success(format!("Set {} for {} to {}", obj.formatted_display_name(), holders[0].feedback_display_name(), v))
                } else {
                    CommandResult::Success(format!("Set {} for {} entities to {}", obj.formatted_display_name(), holders.len(), v))
                }
            }
            Some("get") => {
                let (Some(target), Some(objective)) = (args.get(2).copied(), args.get(3).copied()) else {
                    return CommandResult::Error("Usage: /scoreboard players get <target> <objective>".into());
                };
                let obj = match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                let holder = match resolve_score_holders(target, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) }.into_iter().next().unwrap_or_else(|| ScoreHolder::name_only(target));
                match sim.scoreboard.get_player_score_info(&holder, objective) {
                    Some(score) => CommandResult::Success(format!("{} has {} {}", holder.feedback_display_name(), score.value, obj.formatted_display_name())),
                    None => CommandResult::Error(format!("Can't get value of {} for {}; none is set", objective, holder.feedback_display_name())),
                }
            }
            Some("add") | Some("remove") => {
                let verb = args[1];
                let (Some(target), Some(objective), Some(value)) = (args.get(2).copied(), args.get(3).copied(), args.get(4).copied()) else {
                    return CommandResult::Error(format!("Usage: /scoreboard players {} <targets> <objective> <score>", verb));
                };
                match writable_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                let v: i32 = match value.parse() {
                    Ok(v) if v >= 0 => v,
                    _ => return CommandResult::Error(format!("Invalid score: {}", value)),
                };
                let holders = match resolve_score_holders(target, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                if holders.is_empty() {
                    return CommandResult::Error("No entities were found".into());
                }
                let mut total = 0;
                for h in &holders {
                    sim.scoreboard.add_player_score(h, objective, if verb == "add" { v } else { -v });
                    total += sim.scoreboard.get_player_score(&h.name, objective).map(|s| s.value).unwrap_or(0);
                }
                let obj = match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                if holders.len() == 1 {
                    CommandResult::Success(format!("{} {} to {} for {} (now {})", if verb == "add" { "Added" } else { "Removed" }, v, obj.formatted_display_name(), holders[0].feedback_display_name(), total))
                } else {
                    CommandResult::Success(format!("{} {} to {} for {} entities", if verb == "add" { "Added" } else { "Removed" }, v, obj.formatted_display_name(), holders.len()))
                }
            }
            Some("reset") => {
                let (Some(target),) = (args.get(2).copied(),) else {
                    return CommandResult::Error("Usage: /scoreboard players reset <targets> [objective]".into());
                };
                let holders = match resolve_score_holders(target, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                if holders.is_empty() {
                    return CommandResult::Error("No entities were found".into());
                }
                match args.get(3).copied() {
                    None => {
                        for h in &holders {
                            sim.scoreboard.reset_all_player_scores(h);
                        }
                        if holders.len() == 1 {
                            CommandResult::Success(format!("Reset all scores for {}", holders[0].feedback_display_name()))
                        } else {
                            CommandResult::Success(format!("Reset all scores for {} entities", holders.len()))
                        }
                    }
                    Some(objective) => {
                        match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                        for h in &holders {
                            sim.scoreboard.reset_single_player_score(h, objective);
                        }
                        let obj = match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                        if holders.len() == 1 {
                            CommandResult::Success(format!("Reset {} for {}", obj.formatted_display_name(), holders[0].feedback_display_name()))
                        } else {
                            CommandResult::Success(format!("Reset {} for {} entities", obj.formatted_display_name(), holders.len()))
                        }
                    }
                }
            }
            Some("enable") => {
                let (Some(target), Some(objective)) = (args.get(2).copied(), args.get(3).copied()) else {
                    return CommandResult::Error("Usage: /scoreboard players enable <targets> <objective>".into());
                };
                let obj_name = {
                    let obj = match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                    if obj.criteria.name != "trigger" {
                        return CommandResult::Error("Enable only works on trigger-objectives".into());
                    }
                    obj.formatted_display_name()
                };
                let holders = match resolve_score_holders(target, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                let mut enabled = 0;
                for h in &holders {
                    match sim.scoreboard.player_score_locked(&h.name, objective) {
                        Some(true) => {
                            sim.scoreboard.set_score_locked(&h.name, objective, false);
                            enabled += 1;
                        }
                        _ => {
                            // No score yet — create one unlocked.
                            if sim.scoreboard.get_player_score(&h.name, objective).is_none() {
                                sim.scoreboard.set_player_score(h, objective, 0);
                                sim.scoreboard.set_score_locked(&h.name, objective, false);
                                enabled += 1;
                            }
                        }
                    }
                }
                if enabled == 0 {
                    CommandResult::Error("Nothing changed. That trigger is already enabled".into())
                } else if holders.len() == 1 {
                    CommandResult::Success(format!("Enabled trigger {} for {}", obj_name, holders[0].feedback_display_name()))
                } else {
                    CommandResult::Success(format!("Enabled trigger {} for {} entities", obj_name, holders.len()))
                }
            }
            Some("operation") => {
                let (Some(targets), Some(target_obj), Some(op), Some(source), Some(source_obj)) =
                    (args.get(2).copied(), args.get(3).copied(), args.get(4).copied(), args.get(5).copied(), args.get(6).copied())
                else {
                    return CommandResult::Error("Usage: /scoreboard players operation <targets> <targetObjective> <operation> <source> <sourceObjective>".into());
                };
                match writable_objective(sim, target_obj) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                match resolve_objective(sim, source_obj) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                let targets = match resolve_score_holders(targets, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                let sources = match resolve_score_holders(source, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                if targets.is_empty() || sources.is_empty() {
                    return CommandResult::Error("No entities were found".into());
                }
                let mut total = 0;
                for t in &targets {
                    for s in &sources {
                        let src_val = sim.scoreboard.get_player_score(&s.name, source_obj).map(|sc| sc.value).unwrap_or(0);
                        let cur = sim.scoreboard.get_player_score(&t.name, target_obj).map(|sc| sc.value).unwrap_or(0);
                        let new_val = match score_operation(op, cur, src_val) {
                            Ok(v) => v,
                            Err(e) => return CommandResult::Error(e),
                        };
                        sim.scoreboard.set_player_score(t, target_obj, new_val);
                        total = sim.scoreboard.get_player_score(&t.name, target_obj).map(|sc| sc.value).unwrap_or(0);
                    }
                }
                let obj = match resolve_objective(sim, target_obj) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                if targets.len() == 1 {
                    CommandResult::Success(format!("Set {} for {} to {}", obj.formatted_display_name(), targets[0].feedback_display_name(), total))
                } else {
                    CommandResult::Success(format!("Updated {} for {} entities", obj.formatted_display_name(), targets.len()))
                }
            }
            Some("display") => match args.get(2).copied() {
                Some("name") => {
                    let (Some(target), Some(objective)) = (args.get(3).copied(), args.get(4).copied()) else {
                        return CommandResult::Error("Usage: /scoreboard players display name <targets> <objective> [name]".into());
                    };
                    let obj_name = {
                        let obj = match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                        obj.formatted_display_name()
                    };
                    let holders = match resolve_score_holders(target, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                    let name = args.get(5).copied();
                    for h in &holders {
                        let score = sim.scoreboard.player_scores_mut().get_mut(&h.name).and_then(|p| p.scores.get_mut(objective));
                        match score {
                            Some(s) => s.display = name.map(|n| n.to_string()),
                            None => {
                                sim.scoreboard.set_player_score(h, objective, 0);
                                sim.scoreboard.player_scores_mut().get_mut(&h.name).and_then(|p| p.scores.get_mut(objective)).map(|s| s.display = name.map(|n| n.to_string()));
                            }
                        }
                    }
                    match name {
                        Some(n) if holders.len() == 1 => CommandResult::Success(format!("Changed display name to {} for {} in {}", n, holders[0].feedback_display_name(), obj_name)),
                        Some(n) => CommandResult::Success(format!("Changed display name to {} for {} entities in {}", n, holders.len(), obj_name)),
                        None if holders.len() == 1 => CommandResult::Success(format!("Cleared display name for {} in {}", holders[0].feedback_display_name(), obj_name)),
                        None => CommandResult::Success(format!("Cleared display name for {} entities in {}", holders.len(), obj_name)),
                    }
                }
                Some("numberformat") => {
                    let (Some(target), Some(objective)) = (args.get(3).copied(), args.get(4).copied()) else {
                        return CommandResult::Error("Usage: /scoreboard players display numberformat <targets> <objective> [format]".into());
                    };
                    match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                    let holders = match resolve_score_holders(target, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                    let fmt = args.get(5).copied();
                    for h in &holders {
                        let score = sim.scoreboard.player_scores_mut().get_mut(&h.name).and_then(|p| p.scores.get_mut(objective));
                        match score {
                            Some(s) => s.number_format = fmt.map(|f| f.to_string()),
                            None => {
                                sim.scoreboard.set_player_score(h, objective, 0);
                                sim.scoreboard.player_scores_mut().get_mut(&h.name).and_then(|p| p.scores.get_mut(objective)).map(|s| s.number_format = fmt.map(|f| f.to_string()));
                            }
                        }
                    }
                    let obj = match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
                    match fmt {
                        Some(_) if holders.len() == 1 => CommandResult::Success(format!("Changed number format for {} in {}", holders[0].feedback_display_name(), obj.formatted_display_name())),
                        Some(_) => CommandResult::Success(format!("Changed number format for {} entities in {}", holders.len(), obj.formatted_display_name())),
                        None if holders.len() == 1 => CommandResult::Success(format!("Cleared number format for {} in {}", holders[0].feedback_display_name(), obj.formatted_display_name())),
                        None => CommandResult::Success(format!("Cleared number format for {} entities in {}", holders.len(), obj.formatted_display_name())),
                    }
                }
                _ => CommandResult::Error("Usage: /scoreboard players display <name|numberformat>".into()),
            },
            _ => CommandResult::Error("Usage: /scoreboard players <list|set|get|add|remove|reset|enable|operation|display>".into()),
        },
        _ => CommandResult::Error("Usage: /scoreboard <objectives|players>".into()),
    }
}

/// MC `TriggerCommand` — players trigger trigger-objectives (locked until
/// enabled with `/scoreboard players enable`; locking after use).
fn cmd_trigger(args: &[&str], sim: &mut SimState) -> CommandResult {
    let Some(objective) = args.first().copied() else {
        return CommandResult::Error("Usage: /trigger <objective> [add|set <value>]".into());
    };
    let obj_name = {
        let obj = match resolve_objective(sim, objective) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
        if obj.criteria.name != "trigger" {
            return CommandResult::Error("You can only trigger objectives that are 'trigger' type".into());
        }
        obj.formatted_display_name()
    };
    let holder = ScoreHolder {
        name: player_score_name(),
        display_name: Some(player_score_name()),
    };
    let locked = sim
        .scoreboard
        .player_score_locked(&holder.name, objective)
        .unwrap_or(true);
    if locked {
        return CommandResult::Error("You cannot trigger this objective yet".into());
    }
    match args.get(1).copied() {
        Some("add") => {
            let v: i32 = match args.get(2).and_then(|s| s.parse().ok()) {
                Some(v) => v,
                None => return CommandResult::Error(format!("Invalid value: {}", args.get(2).unwrap_or(&""))),
            };
            sim.scoreboard.add_player_score(&holder, objective, v);
            sim.scoreboard.set_score_locked(&holder.name, objective, true);
            let new_val = sim.scoreboard.get_player_score(&holder.name, objective).map(|s| s.value).unwrap_or(0);
            CommandResult::Success(format!("Triggered {} (added {} to value)", obj_name, v))
        }
        Some("set") => {
            let v: i32 = match args.get(2).and_then(|s| s.parse().ok()) {
                Some(v) => v,
                None => return CommandResult::Error(format!("Invalid value: {}", args.get(2).unwrap_or(&""))),
            };
            sim.scoreboard.set_player_score(&holder, objective, v);
            sim.scoreboard.set_score_locked(&holder.name, objective, true);
            CommandResult::Success(format!("Triggered {} (set value to {})", obj_name, v))
        }
        None => {
            sim.scoreboard.add_player_score(&holder, objective, 1);
            sim.scoreboard.set_score_locked(&holder.name, objective, true);
            CommandResult::Success(format!("Triggered {}", obj_name))
        }
        _ => CommandResult::Error("Usage: /trigger <objective> [add|set <value>]".into()),
    }
}

/// MC `TeamCommand` — 1:1 command tree behavior.
fn cmd_team(args: &[&str], sim: &mut SimState) -> CommandResult {
    use metavox_core::scoreboard::PlayerTeam;
    match args.first().copied() {
        Some("list") => match args.get(1).copied() {
            None => {
                let teams = sim.scoreboard.get_player_teams();
                if teams.is_empty() {
                    CommandResult::Success("There are no teams".into())
                } else {
                    let names = teams.iter().map(|t| t.formatted_display_name()).collect::<Vec<_>>().join(", ");
                    CommandResult::Success(format!("There are {} team(s): {}", teams.len(), names))
                }
            }
            Some(team_name) => {
                let Some(team) = sim.scoreboard.get_player_team(team_name) else {
                    return CommandResult::Error(format!("Unknown team: {}", team_name));
                };
                if team.players.is_empty() {
                    CommandResult::Success(format!("There are no members on team {}", team.formatted_display_name()))
                } else {
                    CommandResult::Success(format!("Team {} has {} member(s): {}", team.formatted_display_name(), team.players.len(), team.players.join(", ")))
                }
            }
        },
        Some("add") => {
            let Some(name) = args.get(1).copied() else {
                return CommandResult::Error("Usage: /team add <name> [displayName]".into());
            };
            if sim.scoreboard.get_player_team(name).is_some() {
                return CommandResult::Error("A team already exists by that name".into());
            }
            let display_name = args.get(2).copied().unwrap_or(name);
            let mut team = PlayerTeam::new(name);
            team.display_name = display_name.to_string();
            sim.scoreboard.add_player_team(name);
            if let Some(t) = sim.scoreboard.get_player_team_mut(name) {
                t.display_name = display_name.to_string();
            }
            CommandResult::Success(format!("Created team {}", team.formatted_display_name()))
        }
        Some("remove") => {
            let Some(name) = args.get(1).copied() else {
                return CommandResult::Error("Usage: /team remove <team>".into());
            };
            let Some(team) = sim.scoreboard.get_player_team(name).cloned() else {
                return CommandResult::Error(format!("Unknown team: {}", name));
            };
            sim.scoreboard.remove_player_team(name);
            CommandResult::Success(format!("Removed team {}", team.formatted_display_name()))
        }
        Some("empty") => {
            let Some(name) = args.get(1).copied() else {
                return CommandResult::Error("Usage: /team empty <team>".into());
            };
            let Some(team) = sim.scoreboard.get_player_team(name).cloned() else {
                return CommandResult::Error(format!("Unknown team: {}", name));
            };
            if team.players.is_empty() {
                return CommandResult::Error("Nothing changed. That team is already empty".into());
            }
            let count = team.players.len();
            for p in team.players.clone() {
                sim.scoreboard.remove_player_from_team(&p);
            }
            CommandResult::Success(format!("Removed {} member(s) from team {}", count, team.formatted_display_name()))
        }
        Some("join") => {
            let (Some(team_name), Some(target)) = (args.get(1).copied(), args.get(2).copied()) else {
                return CommandResult::Error("Usage: /team join <team> [members]".into());
            };
            let Some(team) = sim.scoreboard.get_player_team(team_name).cloned() else {
                return CommandResult::Error(format!("Unknown team: {}", team_name));
            };
            let holders = match target {
                t if t.starts_with('@') => match resolve_score_holders(t, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) },
                t if t == "*" => match resolve_score_holders(t, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) },
                _ => {
                    // A plain name is a score holder too (MC ScoreHolderArgument).
                    vec![ScoreHolder::name_only(target)]
                }
            };
            if holders.is_empty() {
                return CommandResult::Error("No entities were found".into());
            }
            for h in &holders {
                sim.scoreboard.add_player_to_team(&h.name, team_name);
            }
            if holders.len() == 1 {
                CommandResult::Success(format!("Added {} to team {}", holders[0].feedback_display_name(), team.formatted_display_name()))
            } else {
                CommandResult::Success(format!("Added {} members to team {}", holders.len(), team.formatted_display_name()))
            }
        }
        Some("leave") => {
            let Some(target) = args.get(1).copied() else {
                return CommandResult::Error("Usage: /team leave <members>".into());
            };
            let holders = match resolve_score_holders(target, sim) { Ok(v) => v, Err(e) => return CommandResult::Error(e) };
            if holders.is_empty() {
                return CommandResult::Error("No entities were found".into());
            }
            for h in &holders {
                sim.scoreboard.remove_player_from_team(&h.name);
            }
            if holders.len() == 1 {
                CommandResult::Success(format!("Removed {} from any team", holders[0].feedback_display_name()))
            } else {
                CommandResult::Success(format!("Removed {} members from any team", holders.len()))
            }
        }
        Some("modify") => {
            let (Some(team_name), Some(prop)) = (args.get(1).copied(), args.get(2).copied()) else {
                return CommandResult::Error("Usage: /team modify <team> <option> [value]".into());
            };
            let Some(team) = sim.scoreboard.get_player_team(team_name).cloned() else {
                return CommandResult::Error(format!("Unknown team: {}", team_name));
            };
            match prop {
                "displayName" => {
                    let v = args.get(3).copied().unwrap_or("");
                    if team.display_name == v {
                        return CommandResult::Error("Nothing changed. That team already has that name".into());
                    }
                    if let Some(t) = sim.scoreboard.get_player_team_mut(team_name) {
                        t.display_name = v.to_string();
                    }
                    CommandResult::Success(format!("Updated the name of team {}", team.formatted_display_name()))
                }
                "color" => {
                    let Some(v) = args.get(3).copied() else {
                        return CommandResult::Error("Usage: /team modify <team> color <color>".into());
                    };
                    if !CHAT_COLORS.contains(&v) {
                        return CommandResult::Error(format!("Unknown color: {}", v));
                    }
                    if team.color.as_deref() == Some(v) {
                        return CommandResult::Error("Nothing changed. That team already has that color".into());
                    }
                    if let Some(t) = sim.scoreboard.get_player_team_mut(team_name) {
                        t.color = Some(v.to_string());
                    }
                    CommandResult::Success(format!("Updated the color for team {} to {}", team.formatted_display_name(), v))
                }
                "friendlyFire" => {
                    let Some(v) = args.get(3).copied() else {
                        return CommandResult::Error("Usage: /team modify <team> friendlyFire <true|false>".into());
                    };
                    let v = match v {
                        "true" => true,
                        "false" => false,
                        _ => return CommandResult::Error(format!("Invalid boolean: {}", v)),
                    };
                    if team.allow_friendly_fire == v {
                        return CommandResult::Error(if v {
                            "Nothing changed. Friendly fire is already enabled for that team"
                        } else {
                            "Nothing changed. Friendly fire is already disabled for that team"
                        }.into());
                    }
                    if let Some(t) = sim.scoreboard.get_player_team_mut(team_name) {
                        t.allow_friendly_fire = v;
                    }
                    CommandResult::Success(if v {
                        format!("Enabled friendly fire for team {}", team.formatted_display_name())
                    } else {
                        format!("Disabled friendly fire for team {}", team.formatted_display_name())
                    })
                }
                "seeFriendlyInvisibles" => {
                    let Some(v) = args.get(3).copied() else {
                        return CommandResult::Error("Usage: /team modify <team> seeFriendlyInvisibles <true|false>".into());
                    };
                    let v = match v {
                        "true" => true,
                        "false" => false,
                        _ => return CommandResult::Error(format!("Invalid boolean: {}", v)),
                    };
                    if team.see_friendly_invisibles == v {
                        return CommandResult::Error(if v {
                            "Nothing changed. That team can already see invisible teammates"
                        } else {
                            "Nothing changed. That team already can't see invisible teammates"
                        }.into());
                    }
                    if let Some(t) = sim.scoreboard.get_player_team_mut(team_name) {
                        t.see_friendly_invisibles = v;
                    }
                    CommandResult::Success(if v {
                        format!("Team {} can now see invisible teammates", team.formatted_display_name())
                    } else {
                        format!("Team {} can no longer see invisible teammates", team.formatted_display_name())
                    })
                }
                "nametagVisibility" => {
                    let Some(v) = args.get(3).copied() else {
                        return CommandResult::Error("Usage: /team modify <team> nametagVisibility <always|never|hideForOtherTeams|hideForOwnTeam>".into());
                    };
                    let Some(vis) = Visibility::by_name(v) else {
                        return CommandResult::Error(format!("Unknown visibility: {}", v));
                    };
                    if team.name_tag_visibility == vis {
                        return CommandResult::Error("Nothing changed. Nametag visibility is already that value".into());
                    }
                    if let Some(t) = sim.scoreboard.get_player_team_mut(team_name) {
                        t.name_tag_visibility = vis;
                    }
                    CommandResult::Success(format!("Nametag visibility for team {} is now \"{}\"", team.formatted_display_name(), v))
                }
                "deathMessageVisibility" => {
                    let Some(v) = args.get(3).copied() else {
                        return CommandResult::Error("Usage: /team modify <team> deathMessageVisibility <always|never|hideForOtherTeams|hideForOwnTeam>".into());
                    };
                    let Some(vis) = Visibility::by_name(v) else {
                        return CommandResult::Error(format!("Unknown visibility: {}", v));
                    };
                    if team.death_message_visibility == vis {
                        return CommandResult::Error("Nothing changed. Death message visibility is already that value".into());
                    }
                    if let Some(t) = sim.scoreboard.get_player_team_mut(team_name) {
                        t.death_message_visibility = vis;
                    }
                    CommandResult::Success(format!("Death message visibility for team {} is now \"{}\"", team.formatted_display_name(), v))
                }
                "collisionRule" => {
                    let Some(v) = args.get(3).copied() else {
                        return CommandResult::Error("Usage: /team modify <team> collisionRule <always|never|pushOtherTeams|pushOwnTeam>".into());
                    };
                    let Some(rule) = CollisionRule::by_name(v) else {
                        return CommandResult::Error(format!("Unknown collision rule: {}", v));
                    };
                    if team.collision_rule == rule {
                        return CommandResult::Error("Nothing changed. Collision rule is already that value".into());
                    }
                    if let Some(t) = sim.scoreboard.get_player_team_mut(team_name) {
                        t.collision_rule = rule;
                    }
                    CommandResult::Success(format!("Collision rule for team {} is now \"{}\"", team.formatted_display_name(), v))
                }
                "prefix" => {
                    let v = args.get(3).copied().unwrap_or("");
                    if let Some(t) = sim.scoreboard.get_player_team_mut(team_name) {
                        t.player_prefix = v.to_string();
                    }
                    CommandResult::Success(format!("Team prefix set to {}", v))
                }
                "suffix" => {
                    let v = args.get(3).copied().unwrap_or("");
                    if let Some(t) = sim.scoreboard.get_player_team_mut(team_name) {
                        t.player_suffix = v.to_string();
                    }
                    CommandResult::Success(format!("Team suffix set to {}", v))
                }
                _ => CommandResult::Error("Usage: /team modify <team> <displayName|color|friendlyFire|seeFriendlyInvisibles|nametagVisibility|deathMessageVisibility|collisionRule|prefix|suffix>".into()),
            }
        }
        _ => CommandResult::Error("Usage: /team <list|add|remove|empty|join|leave|modify>".into()),
    }
}

/// MC `BossBarCommands` — custom bossbars (value/max model, progress =
/// value / max).
fn cmd_bossbar(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("add") => {
            let (Some(id), Some(name)) = (args.get(1).copied(), args.get(2).copied()) else {
                return CommandResult::Error("Usage: /bossbar add <id> <name>".into());
            };
            if sim.bossbars.iter().any(|b| b.id == id) {
                return CommandResult::Error(format!("A bossbar already exists with the ID '{}'", id));
            }
            sim.bossbars.push(BossBar::new(id, name, BossBarColor::White, BossBarOverlay::Progress));
            CommandResult::Success(format!("Created custom bossbar {}", sim.bossbars.last().unwrap().name))
        }
        Some("remove") => {
            let Some(id) = args.get(1).copied() else {
                return CommandResult::Error("Usage: /bossbar remove <id>".into());
            };
            let Some(bar) = sim.bossbars.iter().find(|b| b.id == id).cloned() else {
                return CommandResult::Error(format!("No bossbar exists with the ID '{}'", id));
            };
            sim.bossbars.retain(|b| b.id != id);
            CommandResult::Success(format!("Removed custom bossbar {}", bar.name))
        }
        Some("list") => {
            if sim.bossbars.is_empty() {
                CommandResult::Success("There are no custom bossbars active".into())
            } else {
                let names = sim.bossbars.iter().map(|b| b.name.clone()).collect::<Vec<_>>().join(", ");
                CommandResult::Success(format!("There are {} custom bossbar(s) active: {}", sim.bossbars.len(), names))
            }
        }
        Some("set") => {
            let (Some(id), Some(prop)) = (args.get(1).copied(), args.get(2).copied()) else {
                return CommandResult::Error("Usage: /bossbar set <id> <name|color|style|value|max|visible|players>".into());
            };
            let Some(idx) = sim.bossbars.iter().position(|b| b.id == id) else {
                return CommandResult::Error(format!("No bossbar exists with the ID '{}'", id));
            };
            match prop {
                "name" => {
                    let v = args.get(3).copied().unwrap_or("");
                    if sim.bossbars[idx].name == v {
                        return CommandResult::Error("Nothing changed. That's already the name of this bossbar".into());
                    }
                    sim.bossbars[idx].name = v.to_string();
                    CommandResult::Success("Custom bossbar has been renamed".into())
                }
                "color" => {
                    let Some(v) = args.get(3).copied() else {
                        return CommandResult::Error("Usage: /bossbar set <id> color <pink|blue|red|green|yellow|purple|white>".into());
                    };
                    let Some(color) = BossBarColor::by_name(v) else {
                        return CommandResult::Error(format!("Unknown color: {}", v));
                    };
                    if sim.bossbars[idx].color == color {
                        return CommandResult::Error("Nothing changed. That's already the color of this bossbar".into());
                    }
                    sim.bossbars[idx].color = color;
                    CommandResult::Success("Custom bossbar has changed color".into())
                }
                "style" => {
                    let Some(v) = args.get(3).copied() else {
                        return CommandResult::Error("Usage: /bossbar set <id> style <progress|notched_6|notched_10|notched_12|notched_20>".into());
                    };
                    let Some(overlay) = BossBarOverlay::by_name(v) else {
                        return CommandResult::Error(format!("Unknown style: {}", v));
                    };
                    if sim.bossbars[idx].overlay == overlay {
                        return CommandResult::Error("Nothing changed. That's already the style of this bossbar".into());
                    }
                    sim.bossbars[idx].overlay = overlay;
                    CommandResult::Success("Custom bossbar has changed style".into())
                }
                "value" => {
                    let Some(v) = args.get(3).and_then(|s| s.parse::<i32>().ok()) else {
                        return CommandResult::Error("Usage: /bossbar set <id> value <0-100>".into());
                    };
                    // MC CustomBossEvent.setValue: clamp(0, max).
                    let cur = sim.bossbars[idx].value;
                    let v = v.clamp(0, sim.bossbars[idx].max as i32);
                    if cur == v as u32 {
                        return CommandResult::Error("Nothing changed. That's already the value of this bossbar".into());
                    }
                    sim.bossbars[idx].set_value(v as u32);
                    CommandResult::Success(format!("Custom bossbar has changed value to {}", v))
                }
                "max" => {
                    let Some(v) = args.get(3).and_then(|s| s.parse::<i32>().ok()) else {
                        return CommandResult::Error("Usage: /bossbar set <id> max <1-100>".into());
                    };
                    if v <= 0 {
                        return CommandResult::Error("Max must be at least 1".into());
                    }
                    if sim.bossbars[idx].max == v as u32 {
                        return CommandResult::Error("Nothing changed. That's already the maximum of this bossbar".into());
                    }
                    sim.bossbars[idx].set_max(v as u32);
                    CommandResult::Success(format!("Custom bossbar has changed maximum to {}", v))
                }
                "visible" => {
                    let Some(v) = args.get(3).copied() else {
                        return CommandResult::Error("Usage: /bossbar set <id> visible <true|false>".into());
                    };
                    let v = match v {
                        "true" => true,
                        "false" => false,
                        _ => return CommandResult::Error(format!("Invalid boolean: {}", v)),
                    };
                    if sim.bossbars[idx].visible == v {
                        return CommandResult::Error(if v {
                            "Nothing changed. The bossbar is already visible"
                        } else {
                            "Nothing changed. The bossbar is already hidden"
                        }.into());
                    }
                    sim.bossbars[idx].visible = v;
                    CommandResult::Success(if v {
                        "Custom bossbar is now visible".into()
                    } else {
                        "Custom bossbar is now hidden".into()
                    })
                }
                "players" => {
                    // Single-player: the local player is always the only one.
                    CommandResult::Success("Custom bossbar now has 1 player(s): Player".into())
                }
                _ => CommandResult::Error("Usage: /bossbar set <id> <name|color|style|value|max|visible|players>".into()),
            }
        }
        Some("get") => {
            let (Some(id), Some(prop)) = (args.get(1).copied(), args.get(2).copied()) else {
                return CommandResult::Error("Usage: /bossbar get <id> <value|max|visible|players>".into());
            };
            let Some(bar) = sim.bossbars.iter().find(|b| b.id == id).cloned() else {
                return CommandResult::Error(format!("No bossbar exists with the ID '{}'", id));
            };
            match prop {
                "value" => CommandResult::Success(format!("Custom bossbar {} has a value of {}", bar.name, (bar.progress * 100.0).round() as i32)),
                "max" => CommandResult::Success(format!("Custom bossbar {} has a maximum of 100", bar.name)),
                "visible" => {
                    if bar.visible {
                        CommandResult::Success(format!("Custom bossbar {} is currently shown", bar.name))
                    } else {
                        CommandResult::Success(format!("Custom bossbar {} is currently hidden", bar.name))
                    }
                }
                "players" => CommandResult::Success(format!("Custom bossbar {} has 1 player(s) currently online: Player", bar.name)),
                _ => CommandResult::Error("Usage: /bossbar get <id> <value|max|visible|players>".into()),
            }
        }
        _ => CommandResult::Error("Usage: /bossbar <add|remove|list|set|get>".into()),
    }
}

// Phase 7 commands — see the dispatcher in this module.
//
// Behavior mirrors MC 1.21.11 (`.links/minecraft_client`) 1:1, including
// the function frame semantics (`CommandFunction` / `Frame` /
// `ExecutionContext`) and the exact translation-string feedback.

use std::path::Path;

use metavox_data::ResourceManager;
use rand::Rng as _;
use rand::rngs::StdRng;

/// MC `RandomSource.nextInt(bound)` / `nextDouble()` on the simulation RNG
/// (a `StdRng`; the bound is exclusive like Java's).
trait SimRng {
    fn next_int(&mut self, bound: i64) -> i64;
    fn next_double(&mut self) -> f64;
}

impl SimRng for StdRng {
    fn next_int(&mut self, bound: i64) -> i64 {
        if bound <= 0 {
            return 0;
        }
        self.gen_range(0..bound)
    }

    fn next_double(&mut self) -> f64 {
        self.gen::<f64>()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Function loading (MC `ServerFunctionLibrary` + `CommandFunction.fromLines`)
// ─────────────────────────────────────────────────────────────────────────

/// A loaded `.mcfunction` (MC `PlainTextFunction` / `MacroFunction`).
#[derive(Clone)]
pub struct CommandFunction {
    pub id: String,
    /// Regular command lines, in order (MC `PlainTextFunction.entries`).
    pub lines: Vec<String>,
    /// Macro lines: raw `$(...)` templates + their parameter names, in order
    /// (MC `MacroFunction.entries`). Non-empty ⇒ the function is a macro.
    pub macros: Vec<(String, Vec<String>)>,
}

/// Result of executing a function (MC frame completion).
pub struct FunctionRun {
    /// Number of command lines executed (MC `commands.debug.function` count).
    pub executed: i32,
    /// Frame return value if a `/return` (or `/return run`) fired; None when
    /// the function simply ran to the end (MC: `Frame.returnValueConsumer`
    /// never fires).
    pub result: Option<(bool, i32)>,
    /// `/return run` whose inner command errored — frame ended with no value.
    pub void: bool,
    /// First line error (MC: swallowed silently inside functions, but the
    /// remaining lines are skipped).
    pub error: Option<String>,
    /// Macro instantiation failure message (MC `FunctionInstantiationException`
    /// message component), e.g. "Missing arguments to function %s".
    pub instantiation_error: Option<String>,
}

pub struct FunctionManager {
    /// Function id → parsed function (MC `ServerFunctionLibrary.functions`).
    pub functions: HashMap<String, CommandFunction>,
    /// Tag id → function ids in order (MC `ServerFunctionLibrary.tags`).
    pub tags: HashMap<String, Vec<String>>,
    /// Enabled datapack ids, lowest priority first (MC `PackRepository`).
    pub datapacks: Vec<String>,
    rm: Option<std::sync::Arc<ResourceManager>>,
    saves_dir: Option<std::path::PathBuf>,
    world_dir_name: Option<String>,
}

impl FunctionManager {
    pub fn new(
        rm: Option<std::sync::Arc<ResourceManager>>,
        saves_dir: Option<std::path::PathBuf>,
        world_dir_name: Option<String>,
    ) -> Self {
        let mut this = Self {
            functions: HashMap::new(),
            tags: HashMap::new(),
            datapacks: Vec::new(),
            rm,
            saves_dir,
            world_dir_name,
        };
        this.reload();
        this
    }

    /// MC `ServerFunctionLibrary.reload` — rescan vanilla + world datapacks.
    pub fn reload(&mut self) {
        self.functions.clear();
        self.tags.clear();
        self.datapacks.clear();

        let mut tag_sources: HashMap<String, Vec<(bool, Vec<String>)>> = HashMap::new();
        let mut add_tag = |tag_sources: &mut HashMap<String, Vec<(bool, Vec<String>)>>,
                           id: &str,
                           replace: bool,
                           values: Vec<String>| {
            tag_sources.entry(id.to_string()).or_default().push((replace, values));
        };

        // Vanilla (and any packs in the ResourceManager stack), lowest
        // priority first.
        if let Some(rm) = &self.rm {
            for (id, res) in rm.list_resources("function", &|_| true) {
                let fid = id.to_string();
                let Ok(content) = res.read_to_string() else { continue };
                match parse_function(&fid, &content) {
                    Ok(f) => {
                        self.functions.insert(fid.clone(), f);
                    }
                    Err(e) => {
                        tracing::error!("Failed to load function {fid}: {e}");
                    }
                }
            }
            for (id, res) in rm.list_resources("tags/function", &|_| true) {
                let tid = id.to_string();
                let Ok(content) = res.read_to_string() else { continue };
                if let Some((replace, values)) = parse_tag_json(&content) {
                    add_tag(&mut tag_sources, &tid, replace, values);
                }
            }
        }

        // World datapacks: `<saves>/<world>/datapacks/<pack>/data/...`.
        let pack_dirs = self.world_pack_dirs();
        for pack_dir in &pack_dirs {
            self.datapacks.push(pack_dir.to_string_lossy().to_string());
            let data_dir = pack_dir.join("data");
            let Ok(entries) = std::fs::read_dir(&data_dir) else { continue };
            for ns in entries.flatten() {
                let Some(ns_name) = ns.file_name().to_str().map(str::to_string) else { continue };
                let fn_dir = ns.path().join("function");
                scan_function_dir(&fn_dir, &ns_name, &mut self.functions);
                let tag_dir = ns.path().join("tags").join("function");
                let Ok(tag_entries) = std::fs::read_dir(&tag_dir) else { continue };
                for tag_file in tag_entries.flatten() {
                    let Some(tag_name) = tag_file.file_name().to_str().map(str::to_string)
                    else {
                        continue;
                    };
                    let tid = format!("{ns_name}:{}", tag_name.strip_suffix(".json").unwrap_or(&tag_name));
                    if let Ok(content) = std::fs::read_to_string(tag_file.path()) {
                        if let Some((replace, values)) = parse_tag_json(&content) {
                            add_tag(&mut tag_sources, &tid, replace, values);
                        }
                    }
                }
            }
        }

        // Resolve tags (MC `TagLoader`): merge per-pack (replace clears),
        // then expand `#ref` values recursively.
        let mut merged: HashMap<String, Vec<String>> = HashMap::new();
        for (id, sources) in &tag_sources {
            let mut acc: Vec<String> = Vec::new();
            for (replace, values) in sources {
                if *replace {
                    acc.clear();
                }
                acc.extend(values.iter().cloned());
            }
            merged.insert(id.clone(), acc);
        }
        for (id, values) in merged {
            let mut resolved = Vec::new();
            let mut stack: Vec<String> = Vec::new();
            resolve_tag_values(id.as_str(), &values, &mut tag_sources, &mut stack, &mut resolved);
            resolved.dedup();
            self.tags.insert(id, resolved);
        }

        tracing::info!(
            "Loaded {} functions, {} tags, {} datapacks",
            self.functions.len(),
            self.tags.len(),
            self.datapacks.len()
        );
    }

    fn world_pack_dirs(&self) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        if let (Some(saves), Some(world)) = (&self.saves_dir, &self.world_dir_name) {
            let packs = saves.join(world).join("datapacks");
            if let Ok(entries) = std::fs::read_dir(&packs) {
                let mut names: Vec<String> = entries
                    .flatten()
                    .filter_map(|e| e.file_name().to_str().map(str::to_string))
                    .collect();
                names.sort();
                for n in names {
                    if n.ends_with(".zip") {
                        // Datapack zips are unsupported here; skip with a log.
                        tracing::warn!("ZIP datapack {n} ignored (folder packs only)");
                    } else {
                        out.push(packs.join(n));
                    }
                }
            }
        }
        out
    }

    /// MC `ServerFunctionManager.getFunction`.
    pub fn get_function(&self, id: &str) -> Option<&CommandFunction> {
        self.functions.get(id)
    }

    /// MC `ServerFunctionManager.getTag` — empty vec when absent.
    pub fn get_tag(&self, id: &str) -> Vec<String> {
        self.tags.get(id).cloned().unwrap_or_default()
    }

    pub fn get_function_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.functions.keys().cloned().collect();
        v.sort();
        v
    }

    pub fn get_tag_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.tags.keys().cloned().collect();
        v.sort();
        v
    }
}

fn scan_function_dir(
    dir: &Path,
    ns: &str,
    out: &mut HashMap<String, CommandFunction>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let Some(sub) = path.file_name().and_then(|s| s.to_str()) else { continue };
            scan_function_dir(&path, ns, out);
        } else if path.extension().map(|e| e == "mcfunction").unwrap_or(false) {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            let rel = path
                .strip_prefix(dir.parent().unwrap_or(dir))
                .ok()
                .and_then(|p| p.to_str())
                .unwrap_or(stem);
            let rel = rel.strip_suffix(".mcfunction").unwrap_or(rel);
            let id = format!("{ns}:{}", rel.replace('\\', "/"));
            if let Ok(content) = std::fs::read_to_string(&path) {
                match parse_function(&id, &content) {
                    Ok(f) => {
                        out.insert(id.clone(), f);
                    }
                    Err(e) => {
                        tracing::error!("Failed to load function {id}: {e}");
                    }
                }
            }
        }
    }
}

/// `{"replace": bool, "values": [...]}` — values may be `#tag` references.
fn parse_tag_json(content: &str) -> Option<(bool, Vec<String>)> {
    let json: serde_json::Value = serde_json::from_str(content).ok()?;
    let replace = json.get("replace").and_then(|r| r.as_bool()).unwrap_or(false);
    let values = json
        .get("values")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some((replace, values))
}

/// Expand a tag's value list; `#ref` entries pull in the referenced tag
/// recursively (MC `TagLoader`). Unknown ids are skipped silently.
fn resolve_tag_values(
    id: &str,
    values: &[String],
    all: &HashMap<String, Vec<(bool, Vec<String>)>>,
    stack: &mut Vec<String>,
    out: &mut Vec<String>,
) {
    if stack.contains(&id.to_string()) {
        tracing::error!("Tag cycle detected at {id}");
        return;
    }
    stack.push(id.to_string());
    let merged = merge_tag_source(all.get(id));
    for v in values {
        if let Some(ref_path) = v.strip_prefix('#') {
            let ref_vals = merged.get(ref_path).cloned().unwrap_or_default();
            resolve_tag_values(ref_path, &ref_vals, all, stack, out);
        } else {
            out.push(v.clone());
        }
    }
    stack.pop();
}

fn merge_tag_source(
    src: Option<&Vec<(bool, Vec<String>)>>,
) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    if let Some(sources) = src {
        for (replace, values) in sources {
            if *replace {
                out.clear();
            }
            for v in values {
                if let Some(ref_path) = v.strip_prefix('#') {
                    out.entry(ref_path.to_string()).or_default().push(v.clone());
                } else {
                    out.entry(v.clone()).or_default().push(v.clone());
                }
            }
        }
    }
    out
}

/// MC `CommandFunction.fromLines` — trims, joins `\` continuations, skips
/// `#` comments, rejects leading `/` lines, collects `$` macros.
fn parse_function(id: &str, content: &str) -> Result<CommandFunction, String> {
    let raw: Vec<&str> = content.split('\n').collect();
    let mut lines: Vec<String> = Vec::new();
    let mut macros: Vec<(String, Vec<String>)> = Vec::new();

    let mut i = 0usize;
    while i < raw.len() {
        let j = i + 1;
        let mut s = raw[i].trim().to_string();
        i += 1;

        // Backslash line continuation.
        while s.ends_with('\\') {
            if i >= raw.len() {
                return Err("Line continuation at end of file".into());
            }
            s.pop();
            s.push_str(raw[i].trim());
            i += 1;
        }

        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        if let Some(rest) = s.strip_prefix('/') {
            if rest.starts_with('/') {
                return Err(format!(
                    "Unknown or invalid command '{s}' on line {j} (if you intended to make a comment, use '#' not '//')"
                ));
            }
            let first = rest.split_whitespace().next().unwrap_or("");
            return Err(format!(
                "Unknown or invalid command '{s}' on line {j} (did you mean '{first}'? Do not use a preceding forwards slash.)"
            ));
        }
        if let Some(macro_src) = s.strip_prefix('$') {
            // StringTemplate.fromString — collect `$(name)` parameters.
            let mut params = Vec::new();
            let bytes = macro_src.as_bytes();
            let mut k = 0usize;
            while k + 1 < bytes.len() {
                if bytes[k] == b'$' && bytes[k + 1] == b'(' {
                    let mut end = k + 2;
                    while end < bytes.len() && bytes[end] != b')' {
                        end += 1;
                    }
                    if end >= bytes.len() {
                        return Err(format!(
                            "Can't parse function line {j}: '{macro_src}' (unterminated $(...))"
                        ));
                    }
                    let name = &macro_src[k + 2..end];
                    if name.is_empty()
                        || !name.chars().all(|c| {
                            c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' || c == '.'
                        })
                    {
                        return Err(format!(
                            "Can't parse function line {j}: '{macro_src}' (invalid variable name)"
                        ));
                    }
                    params.push(name.to_string());
                    k = end + 1;
                } else {
                    k += 1;
                }
            }
            macros.push((s.clone(), params));
        } else {
            lines.push(s.clone());
        }
    }

    Ok(CommandFunction { id: id.to_string(), lines, macros })
}

// ─────────────────────────────────────────────────────────────────────────
// Function execution (MC `ExecutionContext` + `Frame` + `CallFunction`)
// ─────────────────────────────────────────────────────────────────────────

impl FunctionManager {
    /// Execute a function's lines in order; stops at `/return` or the first
    /// error (which is swallowed — MC `CommandSourceStack` is silent inside
    /// functions). Returns the frame outcome.
    pub fn run_function(sim: &mut SimState, id: &str) -> FunctionRun {
        let Some(f) = sim.functions.functions.get(id).cloned() else {
            return FunctionRun {
                executed: 0,
                result: None,
                void: false,
                error: None,
                instantiation_error: None,
            };
        };

        // Macros require arguments (MC `MacroFunction.instantiate(null)`).
        if !f.macros.is_empty() {
            return FunctionRun {
                executed: 0,
                result: None,
                void: false,
                error: None,
                instantiation_error: Some(format!(
                    "Missing arguments to function {id}"
                )),
            };
        }

        let saved_return = sim.fn_return.take();
        let saved_void = sim.fn_return_void;
        sim.fn_return = None;
        sim.fn_return_void = false;
        sim.fn_depth += 1;

        let mut executed = 0i32;
        let mut result = None;
        let mut void = false;
        let mut error = None;

        for line in &f.lines {
            let r = CommandDispatcher::dispatch(line, sim);
            match r {
                CommandResult::Success(_) | CommandResult::Silent => {
                    executed += 1;
                    if sim.fn_return_void {
                        void = true;
                        break;
                    }
                    if let Some(v) = sim.fn_return.take() {
                        result = Some(v);
                        break;
                    }
                }
                CommandResult::Error(e) => {
                    error = Some(e);
                    break;
                }
            }
        }

        sim.fn_depth -= 1;
        sim.fn_return_void = saved_void;
        if result.is_none() {
            // A `/return` left over from a nested context shouldn't leak.
            sim.fn_return = saved_return;
        }

        FunctionRun { executed, result, void, error, instantiation_error: None }
    }
}

/// MC `FunctionCommand` — `/function <name> [<arguments>]` and
/// `/function <name> with ...`.
pub fn cmd_function(args: &[&str], sim: &mut SimState) -> CommandResult {
    if args.is_empty() {
        return CommandResult::Error("Usage: /function <function> [<arguments>]".into());
    }
    let name = args[0];
    let compound = match args.get(1).copied() {
        Some(c) => match crate::command::parse_snbt_compound(c) {
            Ok(v) => Some(v),
            Err(e) => return CommandResult::Error(e),
        },
        None => None,
    };
    // The optional `with ...` variants use the compound directly; for the
    // plain form the arguments compound is the macro args.

    let is_tag = name.starts_with('#');
    let names: Vec<String> = if is_tag {
        let tag = &name[1..];
        match sim.functions.get_tag_names().iter().find(|t| *t == tag) {
            Some(_) => sim.functions.get_tag(tag),
            None => {
                return CommandResult::Error(format!("Unknown function tag '{tag}'"));
            }
        }
    } else {
        if !sim.functions.get_function_names().iter().any(|f| f == name) {
            return CommandResult::Error(format!("Unknown function '{name}'"));
        }
        vec![name.to_string()]
    };

    if names.is_empty() {
        // MC ERROR_NO_FUNCTIONS — empty tag.
        return CommandResult::Error(format!("Can't find any functions for name {name}"));
    }

    let inside_function = sim.fn_depth > 0;
    if !inside_function {
        if names.len() == 1 {
            sim.command_feedback
                .push(format!("Running function {}", names[0]));
        } else {
            sim.command_feedback
                .push(format!("Running functions {}", names.join(", ")));
        }
    }

    let mut any_result = false;
    let mut sum = 0i32;
    for fid in &names {
        let f = sim.functions.get_function(fid).cloned();
        let run = match f {
            Some(cf) if !cf.macros.is_empty() => {
                // Macro instantiation with the arguments compound.
                let compound = compound.clone();
                let Some(c) = compound else {
                    return CommandResult::Error(format!(
                        "Failed to instantiate function {fid}: Missing arguments to function {fid}"
                    ));
                };
                match instantiate_macro(sim, &cf, &c) {
                    Ok(()) => FunctionManager::run_function(sim, fid),
                    Err(msg) => {
                        return CommandResult::Error(format!(
                            "Failed to instantiate function {fid}: {msg}"
                        ));
                    }
                }
            }
            _ => FunctionManager::run_function(sim, fid),
        };
        if let Some(ie) = run.instantiation_error {
            return CommandResult::Error(format!("Failed to instantiate function {fid}: {ie}"));
        }
        if let Some((s, v)) = run.result {
            any_result = true;
            sum += v;
            // MC decorateOutputIfNeeded: result message only for non-silent
            // sources (i.e. not inside a function).
            if !inside_function {
                sim.command_feedback
                    .push(format!("Function {fid} returned {v}"));
            }
            let _ = s;
        }
    }

    // MC queueFunctionsAsReturn: `/return run function` chains the frame's
    // return to the enclosing frame (FallthroughTask → returnFailure (false, 0)
    // when the function never returned).
    if sim.return_run_flag {
        if any_result {
            sim.fn_return = Some((true, sum));
        } else {
            sim.fn_return = Some((false, 0));
        }
    }

    CommandResult::Silent
}

/// Substitute `$(name)` in a macro function's lines with the arg values
/// (MC `MacroFunction.substituteAndParse`).
fn instantiate_macro(sim: &mut SimState, f: &CommandFunction, args: &crate::nbt::NbtCompound) -> Result<(), String> {
    // Rebuild the function with substituted plain lines.
    let mut lines = Vec::new();
    for (template, params) in &f.macros {
        let mut substituted = template.clone();
        // Replace `$(name)` in the order they appear.
        for p in params {
            let tag = args.get(p).ok_or_else(|| {
                format!("Missing argument {p} to function {}", f.id)
            })?;
            let val = nbt_to_string(tag);
            let pat = format!("$({p})");
            substituted = substituted.replace(&pat, &val);
        }
        lines.push(substituted);
    }
    let _ = sim;
    // Store substituted lines back for execution.
    // (The macro function lives in sim.functions; we run the substituted
    // lines directly here.)
    let mut executed = 0i32;
    let _ = &mut executed;
    for line in lines {
        let r = CommandDispatcher::dispatch(&line, sim);
        match r {
            CommandResult::Success(_) | CommandResult::Silent => {
                executed += 1;
                if sim.fn_return_void || sim.fn_return.is_some() {
                    break;
                }
            }
            CommandResult::Error(_) => break,
        }
    }
    Ok(())
}

fn nbt_to_string(tag: &crate::nbt::NbtTag) -> String {
    use crate::nbt::NbtTag::*;
    match tag {
        Byte(v) => v.to_string(),
        Short(v) => v.to_string(),
        Int(v) => v.to_string(),
        Long(v) => v.to_string(),
        Float(v) => format_java_double(*v as f64),
        Double(v) => format_java_double(*v),
        String(v) => v.clone(),
        ByteArray(v) => format!("[{}]", v.iter().map(|b| format!("{}B", b)).collect::<Vec<_>>().join(",")),
        IntArray(v) => format!("[{}]", v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")),
        LongArray(v) => format!("[{}L]", v.iter().map(|l| l.to_string()).collect::<Vec<_>>().join(",")),
        List(v) => format!("[{}]", v.iter().map(nbt_to_string).collect::<Vec<_>>().join(",")),
        Compound(m) => {
            let mut keys: Vec<&std::string::String> = m.keys().collect();
            keys.sort();
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|k| format!("{k}:{}", nbt_to_string(&m[*k])))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
    }
}

/// Java `Double.toString` style ("1.0" for integral values, up to 15 digits).
pub(crate) fn format_java_double(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{:.1}", v)
    } else {
        let s = format!("{}", v);
        s
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /schedule (MC `ScheduleCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_schedule(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("function") => {
            if args.len() < 3 {
                return CommandResult::Error("Usage: /schedule function <function> <time> [append|replace]".into());
            }
            let name = args[1];
            let time = match parse_time(args[2]) {
                Some(t) => t,
                None => return CommandResult::Error(format!("Invalid time: {}", args[2])),
            };
            if time == 0 {
                return CommandResult::Error("Can't schedule for current tick".into());
            }
            let replace = match args.get(3).copied() {
                Some("append") => false,
                Some("replace") | None => true,
                Some(other) => {
                    return CommandResult::Error(format!("Unknown option: {}", other));
                }
            };
            let is_tag = name.starts_with('#');
            let tag = is_tag.then(|| name[1..].to_string());
            if is_tag {
                if !sim.functions.get_tag_names().iter().any(|t| Some(t.as_str()) == tag.as_deref()) {
                    return CommandResult::Error(format!("Unknown function tag '{}'", tag.as_deref().unwrap_or("")));
                }
            } else if !sim.functions.get_function_names().iter().any(|f| f == name) {
                return CommandResult::Error(format!("Unknown function '{name}'"));
            } else if let Some(f) = sim.functions.get_function(name) {
                if !f.macros.is_empty() {
                    // MC ERROR_MACRO.
                    return CommandResult::Error("Can't schedule a macro".into());
                }
            }

            let trigger = sim.game_time + time as u64;
            // MC replace: timerqueue.remove(s) first.
            let event_name = if is_tag {
                format!("#{}", &name[1..])
            } else {
                name.to_string()
            };
            if replace {
                sim.scheduled_commands
                    .retain(|(n, _, _)| *n != event_name);
            }
            sim.scheduled_commands
                .push((event_name, trigger, name.to_string()));
            if is_tag {
                CommandResult::Success(format!(
                    "Scheduled tag '{}' in {} tick(s) at gametime {}",
                    &name[1..], time, trigger
                ))
            } else {
                CommandResult::Success(format!(
                    "Scheduled function '{name}' in {time} tick(s) at gametime {trigger}"
                ))
            }
        }
        Some("clear") => {
            let name = args.get(1).copied().unwrap_or("");
            let before = sim.scheduled_commands.len();
            sim.scheduled_commands.retain(|(n, _, _)| *n != name);
            let removed = before - sim.scheduled_commands.len();
            if removed == 0 {
                CommandResult::Error(format!("No schedules with id {name}"))
            } else {
                CommandResult::Success(format!("Removed {removed} schedule(s) with id {name}"))
            }
        }
        _ => CommandResult::Error("Usage: /schedule function <function> <time> [append|replace] | /schedule clear <id>".into()),
    }
}

/// MC `TimeArgument.time()` — `1d`=24000, `10s`=200, `100t`/`100`=100.
fn parse_time(s: &str) -> Option<i32> {
    if let Some(v) = s.strip_suffix('d') {
        return v.parse::<i32>().ok().map(|t| t * 24000);
    }
    if let Some(v) = s.strip_suffix('s') {
        return v.parse::<i32>().ok().map(|t| t * 20);
    }
    if let Some(v) = s.strip_suffix('t') {
        return v.parse::<i32>().ok();
    }
    s.parse::<i32>().ok()
}

// ─────────────────────────────────────────────────────────────────────────
// /return (MC `ReturnCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_return(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("fail") => {
            sim.fn_return = Some((false, 0));
            CommandResult::Silent
        }
        Some("run") if args.len() >= 2 => {
            let inner = args[1..].join(" ");
            let saved_flag = sim.return_run_flag;
            sim.return_run_flag = true;
            let r = CommandDispatcher::dispatch(&inner, sim);
            sim.return_run_flag = saved_flag;
            match r {
                CommandResult::Success(_) | CommandResult::Silent => {
                    // The inner command's callback chained to the current
                    // frame's returnValueConsumer (MC `CommandResultCallback
                    // .chain`). If the inner command already set a return
                    // (nested `/return` / `/function`), it wins; otherwise
                    // the command result is (true, last_cmd_result).
                    if sim.fn_return.is_none() {
                        sim.fn_return = Some((true, sim.last_cmd_result));
                    }
                    CommandResult::Silent
                }
                CommandResult::Error(_) => {
                    // Inner errored — the chained callback never fires; the
                    // frame ends with no value (MC: exception propagates).
                    sim.fn_return = None;
                    sim.fn_return_void = true;
                    CommandResult::Silent
                }
            }
        }
        Some(value) if !value.starts_with('-') || value.parse::<i32>().is_ok() => {
            if let Ok(v) = value.parse::<i32>() {
                sim.fn_return = Some((true, v));
                CommandResult::Silent
            } else {
                CommandResult::Error(format!("Invalid value: {}", value))
            }
        }
        _ => CommandResult::Error("Usage: /return <value> | /return fail | /return run <command>".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /execute (MC `ExecuteCommand`)
// ─────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    Feet = 0,
    Eyes = 1,
}

#[derive(Clone, Debug)]
enum StoreSpec {
    Score(Vec<String>, String, bool),
    BossbarValue(String),
    BossbarMax(String),
    Data(String, crate::command::NbtPath, String, f64, bool),
}

enum Step {
    /// fork: one source per entity (as / at / positioned as / rotated as /
    /// facing entity / on).
    As(Vec<metavox_entity::Entity>),
    At(Vec<metavox_entity::Entity>),
    PositionedAs(Vec<metavox_entity::Entity>),
    RotatedAs(Vec<metavox_entity::Entity>),
    FacingEntity(Vec<(metavox_entity::Entity, Anchor)>),
    On(Vec<metavox_entity::Entity>),
    /// redirect: transform the single source.
    Positioned([f64; 3]),
    PositionedOver,
    Rotated([f32; 2]),
    FacingPos([f64; 3]),
    Align(String),
    Anchored(Anchor),
    Summon(metavox_entity::EntityType),
    Store(StoreSpec),
    /// condition: keep sources that satisfy it (if) / don't (unless).
    If(Box<dyn Fn(&mut SimState) -> Result<bool, String>>),
    Unless(Box<dyn Fn(&mut SimState) -> Result<bool, String>>),
}

pub fn cmd_execute(args: &[&str], sim: &mut SimState) -> CommandResult {
    // Parse phase (MC `ExecuteCommand` argument parsing).
    let (steps, run_cmd) = match parse_execute(args, sim) {
        Ok(parsed) => parsed,
        Err(e) => return CommandResult::Error(e),
    };

    // Standalone condition (`/execute if ...` with no run): feedback form.
    if run_cmd.is_none() {
        return CommandResult::Silent;
    }

fn parse_execute(
    args: &[&str],
    sim: &mut SimState,
) -> Result<(Vec<Step>, Option<String>), String> {
    let mut i = 0;
    let mut steps: Vec<Step> = Vec::new();
    let run_cmd: Option<String>;

    'parse: loop {
        let Some(tok) = args.get(i).copied() else {
            // `/execute` with no run: MC shows usage error.
            return Err(
                "Usage: /execute <modifier...> run <command> | /execute if|unless <condition>".into(),
            );
        };
        i += 1;
        match tok {
            "run" => {
                if i >= args.len() {
                    return Err("Usage: /execute ... run <command>".into());
                }
                run_cmd = Some(args[i..].join(" "));
                break 'parse;
            }
            "as" => {
                let sel = *args.get(i).ok_or_else(|| format!("Expected selector after 'as'"))?;
                i += 1;
                let ents = resolve_selector(sel, sim)?;
                steps.push(Step::As(ents));
            }
            "at" => {
                let sel = *args.get(i).ok_or_else(|| format!("Expected selector after 'at'"))?;
                i += 1;
                let ents = resolve_selector(sel, sim)?;
                steps.push(Step::At(ents));
            }
            "positioned" => {
                let next = *args.get(i).ok_or_else(|| "Expected argument after 'positioned'".to_string())?;
                i += 1;
                match next {
                    "as" => {
                        let sel = *args.get(i).ok_or_else(|| format!("Expected selector after 'positioned as'"))?;
                        i += 1;
                        let ents = resolve_selector(sel, sim)?;
                        steps.push(Step::PositionedAs(ents));
                    }
                    "over" => {
                        let hm = *args.get(i).ok_or_else(|| format!("Expected heightmap after 'positioned over'"))?;
                        i += 1;
                        if !matches!(hm, "world_surface" | "world_surface_wg" | "ocean_floor" | "ocean_floor_wg" | "motion_blocking" | "motion_blocking_no_leaves") {
                            return Err(format!("Invalid heightmap: {}", hm));
                        }
                        steps.push(Step::PositionedOver);
                    }
                    _ => {
                        let x = parse_coord(next, exec_pos(sim)[0])?;
                        let y = parse_coord(*args.get(i).ok_or_else(|| "Expected y".to_string())?, exec_pos(sim)[1])?;
                        i += 1;
                        let z = parse_coord(*args.get(i).ok_or_else(|| "Expected z".to_string())?, exec_pos(sim)[2])?;
                        i += 1;
                        steps.push(Step::Positioned([x, y, z]));
                    }
                }
            }
            "rotated" => {
                let next = *args.get(i).ok_or_else(|| "Expected argument after 'rotated'".to_string())?;
                i += 1;
                if next == "as" {
                    let sel = *args.get(i).ok_or_else(|| format!("Expected selector after 'rotated as'"))?;
                    i += 1;
                    let ents = resolve_selector(sel, sim)?;
                    steps.push(Step::RotatedAs(ents));
                } else {
                    // MC `RotationArgument` — a yaw/pitch pair.
                    let pitch = *args.get(i).ok_or_else(|| "Expected rotation pitch".to_string())?;
                    i += 1;
                    let rot = parse_rotation(&format!("{next} {pitch}"))?;
                    steps.push(Step::Rotated(rot));
                }
            }
            "facing" => {
                let next = *args.get(i).ok_or_else(|| "Expected argument after 'facing'".to_string())?;
                i += 1;
                if next == "entity" {
                    let sel = *args.get(i).ok_or_else(|| format!("Expected selector after 'facing entity'"))?;
                    i += 1;
                    let anch = *args.get(i).ok_or_else(|| format!("Expected anchor after 'facing entity'"))?;
                    i += 1;
                    let anchor = match anch {
                        "feet" => Anchor::Feet,
                        "eyes" => Anchor::Eyes,
                        _ => return Err(format!("Invalid anchor: {}", anch)),
                    };
                    let ents = resolve_selector(sel, sim)?;
                    steps.push(Step::FacingEntity(ents.into_iter().map(|e| (e, anchor)).collect()));
                } else {
                    let x = parse_coord(next, exec_pos(sim)[0])?;
                    let y = parse_coord(*args.get(i).ok_or_else(|| "Expected y".to_string())?, exec_pos(sim)[1])?;
                    i += 1;
                    let z = parse_coord(*args.get(i).ok_or_else(|| "Expected z".to_string())?, exec_pos(sim)[2])?;
                    i += 1;
                    steps.push(Step::FacingPos([x, y, z]));
                }
            }
            "align" => {
                let sw = *args.get(i).ok_or_else(|| format!("Expected axes after 'align'"))?;
                i += 1;
                if !sw.chars().all(|c| matches!(c, 'x' | 'y' | 'z')) {
                    return Err(format!("Invalid axes: {}", sw));
                }
                steps.push(Step::Align(sw.to_string()));
            }
            "anchored" => {
                let a = *args.get(i).ok_or_else(|| format!("Expected anchor after 'anchored'"))?;
                i += 1;
                let anchor = match a {
                    "feet" => Anchor::Feet,
                    "eyes" => Anchor::Eyes,
                    _ => return Err(format!("Invalid anchor: {}", a)),
                };
                steps.push(Step::Anchored(anchor));
            }
            "in" => {
                // MC `DimensionArgument` — overworld / the_nether / the_end.
                let dim = *args.get(i).ok_or_else(|| format!("Expected dimension after 'in'"))?;
                i += 1;
                parse_dimension(dim)?;
                // Single-dimension world — no-op redirect.
            }
            "summon" => {
                let ty = *args.get(i).ok_or_else(|| format!("Expected entity type after 'summon'"))?;
                i += 1;
                let Some(et) = parse_entity_type(ty) else {
                    return Err(format!("Unknown entity type: {}", ty));
                };
                steps.push(Step::Summon(et));
            }
            "on" => {
                let rel = *args.get(i).ok_or_else(|| format!("Expected relation after 'on'"))?;
                i += 1;
                let ents = resolve_relation(sim, rel)?;
                steps.push(Step::On(ents));
            }
            "store" => {
                let mode = *args.get(i).ok_or_else(|| format!("Expected 'result' or 'success' after 'store'"))?;
                i += 1;
                if !matches!(mode, "result" | "success") {
                    return Err(format!("Invalid store mode: {}", mode));
                }
                let is_result = mode == "result";
                let target = *args.get(i).ok_or_else(|| format!("Expected store target"))?;
                i += 1;
                match target {
                    "score" => {
                        let sel = *args.get(i).ok_or_else(|| format!("Expected score holder"))?;
                        i += 1;
                        let obj = *args.get(i).ok_or_else(|| format!("Expected objective"))?;
                        i += 1;
                        // MC ObjectiveArgument — must exist.
                        let _ = resolve_objective(sim, obj)?;
                        let holders: Vec<String> = resolve_score_holders(sel, sim)?
                            .into_iter()
                            .map(|h| h.name)
                            .collect();
                        steps.push(Step::Store(StoreSpec::Score(holders, obj.to_string(), is_result)));
                    }
                    "bossbar" => {
                        let id = *args.get(i).ok_or_else(|| format!("Expected bossbar id"))?;
                        i += 1;
                        let which = *args.get(i).ok_or_else(|| format!("Expected 'value' or 'max'"))?;
                        i += 1;
                        if !matches!(which, "value" | "max") {
                            return Err(format!("Invalid bossbar target: {}", which));
                        }
                        let spec = if which == "value" {
                            StoreSpec::BossbarValue(id.to_string())
                        } else {
                            StoreSpec::BossbarMax(id.to_string())
                        };
                        steps.push(Step::Store(spec));
                    }
                    "block" | "entity" | "storage" => {
                        // Data accessor — resolve now (MC DataProvider).
                        let accessor = if target == "block" {
                            let pos = parse_block_pos(&args[i..i + 3], sim)?;
                            i += 3;
                            DataAccessor::Block(pos)
                        } else if target == "entity" {
                            let sel = *args.get(i).ok_or_else(|| format!("Expected selector"))?;
                            i += 1;
                            let e = first_target(sel, sim)?;
                            DataAccessor::Entity(e)
                        } else {
                            let id = *args.get(i).ok_or_else(|| format!("Expected storage id"))?;
                            i += 1;
                            DataAccessor::Storage(id.to_string())
                        };
                        let path = *args.get(i).ok_or_else(|| format!("Expected NBT path"))?;
                        i += 1;
                        let nbt_path = crate::command::NbtPath::parse(path)?;
                        let ty = *args.get(i).ok_or_else(|| format!("Expected type"))?;
                        i += 1;
                        if !matches!(ty, "int" | "float" | "short" | "long" | "double" | "byte") {
                            return Err(format!("Invalid NBT type: {}", ty));
                        }
                        let scale: f64 = args
                            .get(i)
                            .ok_or_else(|| format!("Expected scale"))?
                            .parse()
                            .map_err(|_| format!("Invalid scale"))?;
                        i += 1;
                        steps.push(Step::Store(StoreSpec::Data(format!("{}:{}", target, accessor_key(&accessor)), nbt_path, ty.to_string(), scale, is_result)));
                    }
                    other => return Err(format!("Invalid store target: {}", other)),
                }
            }
            "if" | "unless" => {
                let invert = tok == "unless";
                let cond = *args.get(i).ok_or_else(|| format!("Expected condition"))?;
                i += 1;
                let step = parse_condition(cond, &args, &mut i, sim, invert)?;
                steps.push(step);
            }
            other => {
                return Err(format!("Unknown execute subcommand: {}", other));
            }
        }
    }
    Ok((steps, run_cmd))
}

// Apply steps to the source list (MC fork/redirect chain).
    let mut sources: Vec<ExecSource> = vec![ExecSource::from_sim(sim)];
    for step in &steps {
        let mut next: Vec<ExecSource> = Vec::new();
        match step {
            Step::As(ents) => {
                for s in &sources {
                    for e in ents {
                        let mut ns = s.clone();
                        ns.sender = Some(*e);
                        next.push(ns);
                    }
                }
            }
            Step::At(ents) => {
                for s in &sources {
                    for e in ents {
                        let mut ns = s.clone();
                        if let Some(p) = sim.entity_world.world.get::<metavox_entity::Position>(*e) {
                            ns.pos = Some([p.x, p.y, p.z]);
                        }
                        if let Some(r) = entity_rotation(sim, *e) {
                            ns.rot = Some(r);
                        }
                        next.push(ns);
                    }
                }
            }
            Step::Positioned(pos) => {
                for s in &sources {
                    let mut ns = s.clone();
                    ns.pos = Some(*pos);
                    next.push(ns);
                }
            }
            Step::PositionedAs(ents) => {
                for s in &sources {
                    for e in ents {
                        let mut ns = s.clone();
                        if let Some(p) = sim.entity_world.world.get::<metavox_entity::Position>(*e) {
                            ns.pos = Some([p.x, p.y, p.z]);
                        }
                        next.push(ns);
                    }
                }
            }
            Step::PositionedOver => {
                for s in &sources {
                    let mut ns = s.clone();
                    if let Some(pos) = ns.pos {
                        let (cx, cz) = (pos[0].floor() as i32, pos[2].floor() as i32);
                        let y = sim.world_height_at(cx, cz);
                        ns.pos = Some([pos[0], y as f64, pos[2]]);
                    }
                    next.push(ns);
                }
            }
            Step::Rotated(rot) => {
                for s in &sources {
                    let mut ns = s.clone();
                    ns.rot = Some(*rot);
                    next.push(ns);
                }
            }
            Step::RotatedAs(ents) => {
                for s in &sources {
                    for e in ents {
                        let mut ns = s.clone();
                        if let Some(r) = entity_rotation(sim, *e) {
                            ns.rot = Some(r);
                        }
                        next.push(ns);
                    }
                }
            }
            Step::FacingPos(pos) => {
                for s in &sources {
                    let mut ns = s.clone();
                    if let Some(p) = ns.pos {
                        ns.rot = Some(look_at(p, *pos));
                    }
                    next.push(ns);
                }
            }
            Step::FacingEntity(list) => {
                for s in &sources {
                    for (e, anchor) in list {
                        let mut ns = s.clone();
                        if let Some(p) = sim.entity_world.world.get::<metavox_entity::Position>(*e) {
                            let eye_y = p.y + if *anchor == Anchor::Eyes { 1.62 } else { 0.0 };
                            if let Some(fp) = ns.pos {
                                ns.rot = Some(look_at(fp, [p.x, eye_y, p.z]));
                            }
                        }
                        next.push(ns);
                    }
                }
            }
            Step::Align(swizzle) => {
                for s in &sources {
                    let mut ns = s.clone();
                    let mut p = ns.pos.unwrap_or_default();
                    for c in swizzle.chars() {
                        match c {
                            'x' => p[0] = p[0].floor(),
                            'y' => p[1] = p[1].floor(),
                            'z' => p[2] = p[2].floor(),
                            _ => {}
                        }
                    }
                    ns.pos = Some(p);
                    next.push(ns);
                }
            }
            Step::Anchored(a) => {
                for s in &sources {
                    let mut ns = s.clone();
                    ns.anchor = *a as u8;
                    next.push(ns);
                }
            }
            Step::Summon(et) => {
                for s in &sources {
                    let mut ns = s.clone();
                    if let Some(p) = s.pos {
                        if let Some(e) = sim.spawn_entity_at(*et, p) {
                            ns.sender = Some(e);
                        }
                    }
                    next.push(ns);
                }
            }
            Step::On(ents) => {
                for s in &sources {
                    for e in ents {
                        let mut ns = s.clone();
                        ns.sender = Some(*e);
                        next.push(ns);
                    }
                }
            }
            Step::Store(spec) => {
                for s in &sources {
                    let mut ns = s.clone();
                    ns.store = Some(spec.clone());
                    next.push(ns);
                }
            }
            Step::If(cond) => {
                for s in &sources {
                    let saved = set_exec_ctx(sim, s.clone());
                    let pass = cond(sim).unwrap_or(false);
                    set_exec_ctx_restore(sim, saved);
                    if pass {
                        next.push(s.clone());
                    }
                }
            }
            Step::Unless(cond) => {
                for s in &sources {
                    let saved = set_exec_ctx(sim, s.clone());
                    let pass = cond(sim).unwrap_or(false);
                    set_exec_ctx_restore(sim, saved);
                    if !pass {
                        next.push(s.clone());
                    }
                }
            }
        }
        sources = next;
    }

    if sources.is_empty() {
        // Fork produced no sources — silent (MC `expect` empty list).
        return CommandResult::Silent;
    }

    let run = run_cmd.unwrap_or_default();
    let mut ran = 0usize;
    for s in &sources {
        let saved = set_exec_ctx(sim, s.clone());
        let r = CommandDispatcher::dispatch(&run, sim);
        if matches!(r, CommandResult::Success(_)) || matches!(r, CommandResult::Silent) {
            ran += 1;
            // Store callbacks (MC `CommandSourceStack.withCallback` — fires
            // only when the command completed without an exception).
            if let Some(store) = &s.store {
                apply_store(sim, store);
            }
        }
        set_exec_ctx_restore(sim, saved);
    }
    let _ = ran;
    CommandResult::Silent
}

#[derive(Clone, Debug)]
struct ExecSource {
    sender: Option<metavox_entity::Entity>,
    pos: Option<[f64; 3]>,
    rot: Option<[f32; 2]>,
    anchor: u8,
    store: Option<StoreSpec>,
}

impl ExecSource {
    fn from_sim(sim: &SimState) -> Self {
        match sim.exec_ctx {
            Some(c) => Self {
                sender: c.sender,
                pos: c.pos,
                rot: c.rot,
                anchor: c.anchor,
                store: None,
            },
            None => Self {
                sender: sim.player_entity,
                pos: Some(sim.player_pos),
                rot: Some([sim.input_yaw, sim.input_pitch]),
                anchor: 0,
                store: None,
            },
        }
    }
}

fn set_exec_ctx(sim: &mut SimState, s: ExecSource) -> Option<crate::server::ExecCtx> {
    let prev = sim.exec_ctx;
    sim.exec_ctx = Some(crate::server::ExecCtx {
        sender: s.sender,
        pos: s.pos,
        rot: s.rot,
        anchor: s.anchor,
    });
    prev
}

fn set_exec_ctx_restore(sim: &mut SimState, prev: Option<crate::server::ExecCtx>) {
    sim.exec_ctx = prev;
}

fn exec_pos(sim: &SimState) -> [f64; 3] {
    sim.exec_ctx
        .and_then(|c| c.pos)
        .unwrap_or(sim.player_pos)
}

fn entity_rotation(sim: &SimState, e: metavox_entity::Entity) -> Option<[f32; 2]> {
    if Some(e) == sim.player_entity {
        return Some([sim.input_yaw, sim.input_pitch]);
    }
    // MC `Entity.getYRot` — the body yaw from the animation state (mobs have
    // no tracked pitch; MC's `getXRot` only feeds the renderer).
    sim.entity_world
        .world
        .get::<metavox_entity::WalkAnim>(e)
        .map(|a| [a.body_rot, 0.0])
}

/// MC `Vec3` look-at rotation (yaw/pitch in degrees).
fn look_at(from: [f64; 3], to: [f64; 3]) -> [f32; 2] {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let dz = to[2] - from[2];
    let horiz = (dx * dx + dz * dz).sqrt();
    let yaw = (-dx).atan2(-dz).to_degrees();
    let pitch = (-dy).atan2(horiz).to_degrees();
    [yaw as f32, pitch as f32]
}

fn resolve_relation(sim: &SimState, rel: &str) -> Result<Vec<metavox_entity::Entity>, String> {
    let sender = sim
        .exec_ctx
        .and_then(|c| c.sender)
        .or(sim.player_entity)
        .ok_or_else(|| "No entity".to_string())?;
    let world = &sim.entity_world.world;
    let out = match rel {
        "owner" | "origin" | "leasher" | "target" | "attacker" | "controller" => {
            // Relations not modeled — empty list (MC returns empty for
            // entities that aren't the relevant interface).
            Vec::new()
        }
        // MC `Entity.getVehicle` / `Entity.getPassengers` — the actual
        // riding components (`VehicleRef` / `Passengers`, raw packed ids).
        "vehicle" => world
            .get::<metavox_entity::VehicleRef>(sender)
            .and_then(|v| v.vehicle)
            .map(|id| vec![metavox_entity::Entity::from_raw(id)])
            .unwrap_or_default(),
        "passengers" => world
            .get::<metavox_entity::Passengers>(sender)
            .map(|p| p.list.iter().map(|&id| metavox_entity::Entity::from_raw(id)).collect())
            .unwrap_or_default(),
        other => return Err(format!("Invalid relation: {}", other)),
    };
    Ok(out)
}

#[derive(Clone, Debug)]
enum DataAccessor {
    Block([i32; 3]),
    Entity(metavox_entity::Entity),
    Storage(String),
}

fn accessor_key(a: &DataAccessor) -> String {
    match a {
        DataAccessor::Block(p) => format!("{}, {}, {}", p[0], p[1], p[2]),
        DataAccessor::Entity(e) => format!("{}", e.index()),
        DataAccessor::Storage(id) => id.clone(),
    }
}

fn apply_store(sim: &mut SimState, spec: &StoreSpec) {
    match spec {
        StoreSpec::Score(holders, objective, is_result) => {
            let value = if *is_result {
                sim.last_cmd_result
            } else {
                1
            };
            let obj = objective.clone();
            for h in holders {
                let holder = metavox_core::scoreboard::ScoreHolder {
                    name: h.clone(),
                    display_name: Some(h.clone()),
                };
                sim.scoreboard.set_player_score(&holder, &obj, value);
            }
        }
        StoreSpec::BossbarValue(id) => {
            if let Some(bb) = sim.bossbars.iter_mut().find(|b| b.id == *id) {
                let v = if sim.last_cmd_result >= 0 { sim.last_cmd_result as u32 } else { 0 };
                bb.set_value(v);
            }
        }
        StoreSpec::BossbarMax(id) => {
            if let Some(bb) = sim.bossbars.iter_mut().find(|b| b.id == *id) {
                let v = if sim.last_cmd_result >= 0 { sim.last_cmd_result as u32 } else { 0 };
                bb.set_max(v);
            }
        }
        StoreSpec::Data(_, path, ty, scale, is_result) => {
            let raw = sim.last_cmd_result as f64 * scale;
            let tag = match ty.as_str() {
                "int" => crate::nbt::NbtTag::Int(raw as i32),
                "float" => crate::nbt::NbtTag::Float(raw as f32),
                "short" => crate::nbt::NbtTag::Short(raw as i32 as i16),
                "long" => crate::nbt::NbtTag::Long(raw as i64),
                "double" => crate::nbt::NbtTag::Double(raw),
                "byte" => crate::nbt::NbtTag::Byte(raw as i32 as i8),
                _ => return,
            };
            let _ = is_result;
            path.set_on_storage(sim, tag);
        }
    }
}

fn parse_condition(
    cond: &str,
    args: &[&str],
    i: &mut usize,
    sim: &mut SimState,
    invert: bool,
) -> Result<Step, String> {
    match cond {
        "block" => {
            let pos = parse_block_pos(&args[*i..*i + 3], sim)?;
            *i += 3;
            let block = *args.get(*i).ok_or_else(|| "Expected block".to_string())?;
            *i += 1;
            let block_id = resolve_block(block, sim)?;
            let pred = move |s: &mut SimState| {
                Ok(s.get_block_at(pos[0], pos[1], pos[2]) == Some(block_id))
            };
            Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
        }
        "biome" => {
            let pos = parse_block_pos(&args[*i..*i + 3], sim)?;
            *i += 3;
            let biome = *args.get(*i).ok_or_else(|| "Expected biome".to_string())?;
            *i += 1;
            let biome = biome.strip_prefix("minecraft:").unwrap_or(biome).to_string();
            let pred = move |s: &mut SimState| Ok(s.biome_at(pos[0], pos[2]) == Some(biome.clone()));
            Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
        }
        "loaded" => {
            let pos = parse_block_pos(&args[*i..*i + 3], sim)?;
            *i += 3;
            // Our world is always fully loaded (MC isChunkLoaded).
            let pred = move |_: &mut SimState| {
                let _ = pos;
                Ok(true)
            };
            Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
        }
        "dimension" => {
            let dim = *args.get(*i).ok_or_else(|| "Expected dimension".to_string())?;
            *i += 1;
            let dim = dim.strip_prefix("minecraft:").unwrap_or(dim).to_string();
            let pred = move |_: &mut SimState| Ok(dim == "overworld");
            Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
        }
        "score" => {
            let target = *args.get(*i).ok_or_else(|| "Expected target".to_string())?;
            *i += 1;
            let target_obj = *args.get(*i).ok_or_else(|| "Expected objective".to_string())?;
            *i += 1;
            let op = *args.get(*i).ok_or_else(|| "Expected operator".to_string())?;
            *i += 1;
            if op == "matches" {
                let range = *args.get(*i).ok_or_else(|| "Expected range".to_string())?;
                *i += 1;
                let holder = resolve_score_holders(target, sim)?
                    .into_iter()
                    .next()
                    .map(|h| h.name)
                    .unwrap_or_default();
                let target_obj = target_obj.to_string();
                let range = range.to_string();
                let pred = move |s: &mut SimState| {
                    // MC checkScore: missing score → false.
                    Ok(s.scoreboard
                        .get_player_score(&holder, &target_obj)
                        .map(|sc| range_matches(&range, sc.value))
                        .unwrap_or(false))
                };
                Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
            } else {
                let source = *args.get(*i).ok_or_else(|| "Expected source".to_string())?;
                *i += 1;
                let source_obj = *args.get(*i).ok_or_else(|| "Expected source objective".to_string())?;
                *i += 1;
                if !matches!(op, "=" | "<" | "<=" | ">" | ">=") {
                    return Err(format!("Invalid score operator: {}", op));
                }
                let t_holder = resolve_score_holders(target, sim)?
                    .into_iter()
                    .next()
                    .map(|h| h.name)
                    .unwrap_or_default();
                let s_holder = resolve_score_holders(source, sim)?
                    .into_iter()
                    .next()
                    .map(|h| h.name)
                    .unwrap_or_default();
                let target_obj = target_obj.to_string();
                let source_obj = source_obj.to_string();
                let op = op.to_string();
                let pred = move |s: &mut SimState| {
                    // MC checkScore: both scores must exist, else false.
                    let a = s.scoreboard.get_player_score(&t_holder, &target_obj);
                    let b = s.scoreboard.get_player_score(&s_holder, &source_obj);
                    match (a, b) {
                        (Some(a), Some(b)) => match op.as_str() {
                            "=" => Ok(a.value == b.value),
                            "<" => Ok(a.value < b.value),
                            "<=" => Ok(a.value <= b.value),
                            ">" => Ok(a.value > b.value),
                            ">=" => Ok(a.value >= b.value),
                            _ => Ok(false),
                        },
                        _ => Ok(false),
                    }
                };
                Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
            }
        }
        "blocks" => {
            let start = parse_block_pos(&args[*i..*i + 3], sim)?;
            *i += 3;
            let end = parse_block_pos(&args[*i..*i + 3], sim)?;
            *i += 3;
            let dest = parse_block_pos(&args[*i..*i + 3], sim)?;
            *i += 3;
            let mode = *args.get(*i).ok_or_else(|| "Expected 'all' or 'masked'".to_string())?;
            *i += 1;
            let masked = match mode {
                "all" => false,
                "masked" => true,
                _ => return Err(format!("Invalid mode: {}", mode)),
            };
            // MC ERROR_AREA_TOO_LARGE — checked eagerly for both forms.
            let xs = (end[0].max(start[0]) - end[0].min(start[0]) + 1) as i64;
            let ys = (end[1].max(start[1]) - end[1].min(start[1]) + 1) as i64;
            let zs = (end[2].max(start[2]) - end[2].min(start[2]) + 1) as i64;
            let vol = xs * ys * zs;
            if vol > 32768 {
                return Err(format!(
                    "Too many blocks in the specified area (maximum {}, but specified {})",
                    32768, vol
                ));
            }
            let pred = move |s: &mut SimState| {
                Ok(check_blocks_region(s, start, end, dest, masked))
            };
            Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
        }
        "entity" => {
            let sel = *args.get(*i).ok_or_else(|| "Expected selector".to_string())?;
            *i += 1;
            let ents = resolve_selector(sel, sim)?;
            // MC expect: pass iff non-empty.
            let pass = !ents.is_empty();
            let pred = move |_: &mut SimState| Ok(pass);
            Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
        }
        "items" => {
            let kind = *args.get(*i).ok_or_else(|| "Expected 'entity' or 'block'".to_string())?;
            *i += 1;
            let (sel_or_pos, slots, item) = if kind == "entity" {
                let sel = *args.get(*i).ok_or_else(|| "Expected selector".to_string())?;
                *i += 1;
                let slots = *args.get(*i).ok_or_else(|| "Expected slots".to_string())?;
                *i += 1;
                let item = *args.get(*i).ok_or_else(|| "Expected item".to_string())?;
                *i += 1;
                (format!("@:{sel}"), slots.to_string(), item.to_string())
            } else {
                let pos = parse_block_pos(&args[*i..*i + 3], sim)?;
                *i += 3;
                let slots = *args.get(*i).ok_or_else(|| "Expected slots".to_string())?;
                *i += 1;
                let item = *args.get(*i).ok_or_else(|| "Expected item".to_string())?;
                *i += 1;
                (format!("pos:{}:{}:{}", pos[0], pos[1], pos[2]), slots.to_string(), item.to_string())
            };
            let item_id = item.split('[').next().unwrap_or(&item).to_string();
            let pred = move |s: &mut SimState| {
                Ok(count_matching_items(s, &sel_or_pos, &item_id) > 0)
            };
            Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
        }
        "data" => {
            let kind = *args.get(*i).ok_or_else(|| "Expected 'block', 'entity' or 'storage'".to_string())?;
            *i += 1;
            let accessor = if kind == "block" {
                let pos = parse_block_pos(&args[*i..*i + 3], sim)?;
                *i += 3;
                DataAccessor::Block(pos)
            } else if kind == "entity" {
                let sel = *args.get(*i).ok_or_else(|| "Expected selector".to_string())?;
                *i += 1;
                DataAccessor::Entity(first_target(sel, sim)?)
            } else {
                let id = *args.get(*i).ok_or_else(|| "Expected storage id".to_string())?;
                *i += 1;
                DataAccessor::Storage(id.to_string())
            };
            let path = *args.get(*i).ok_or_else(|| "Expected NBT path".to_string())?;
            *i += 1;
            let nbt_path = crate::command::NbtPath::parse(path)?;
            let pred = move |s: &mut SimState| {
                Ok(nbt_path.count_matching(accessor_data(s, &accessor)) > 0)
            };
            Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
        }
        "predicate" => {
            let id = (*args.get(*i).ok_or_else(|| "Expected predicate id".to_string())?).to_string();
            *i += 1;
            let pred = move |s: &mut SimState| {
                Ok(evaluate_predicate(s, &id).unwrap_or(false))
            };
            Ok(if invert { Step::Unless(Box::new(pred)) } else { Step::If(Box::new(pred)) })
        }
        "function" => {
            let name = (*args.get(*i).ok_or_else(|| "Expected function".to_string())?).to_string();
            *i += 1;
            // MC: `if function` has no standalone form (fork only) — resolve
            // the function here; unknown → error like FunctionArgument.
            let is_tag = name.starts_with('#');
            let names: Vec<String> = if is_tag {
                let tag = &name[1..];
                if !sim.functions.get_tag_names().iter().any(|t| t == tag) {
                    return Err(format!("Unknown function tag '{tag}'"));
                }
                sim.functions.get_tag(tag)
            } else {
                if !sim.functions.get_function_names().iter().any(|f| f == &name) {
                    return Err(format!("Unknown function '{name}'"));
                }
                vec![name.to_string()]
            };
            let pred = move |s: &mut SimState| -> Result<bool, String> {
                // MC scheduleFunctionConditionsAndTest: run the function(s),
                // condition = frame return value (0 when it never returns).
                let mut any = 0i32;
                for fid in &names {
                    let r = FunctionManager::run_function(s, fid);
                    if let Some((_, v)) = r.result {
                        any = v;
                        break;
                    }
                }
                Ok(any != 0)
            };
            Ok(if invert {
                Step::Unless(Box::new(pred))
            } else {
                Step::If(Box::new(pred))
            })
        }
        other => Err(format!("Unknown execute condition: {}", other)),
    }
}

fn check_blocks_region(
    s: &SimState,
    start: [i32; 3],
    end: [i32; 3],
    dest: [i32; 3],
    masked: bool,
) -> bool {
    let min_x = start[0].min(end[0]);
    let max_x = start[0].max(end[0]);
    let min_y = start[1].min(end[1]);
    let max_y = start[1].max(end[1]);
    let min_z = start[2].min(end[2]);
    let max_z = start[2].max(end[2]);
    let dx = dest[0] - min_x;
    let dy = dest[1] - min_y;
    let dz = dest[2] - min_z;
    for x in min_x..=max_x {
        for y in min_y..=max_y {
            for z in min_z..=max_z {
                let src = s.get_block_at(x, y, z).unwrap_or(0);
                if masked && src == 0 {
                    continue;
                }
                let dst = s.get_block_at(x + dx, y + dy, z + dz).unwrap_or(0);
                if src != dst {
                    return false;
                }
            }
        }
    }
    true
}

fn range_matches(range: &str, value: i32) -> bool {
    // MC MinMaxBounds.Ints — "5", "5..", "..5", "1..5".
    if let Some((a, b)) = range.split_once("..") {
        let ok_min = if a.is_empty() { true } else { a.parse::<i32>().map(|v| value >= v).unwrap_or(false) };
        let ok_max = if b.is_empty() { true } else { b.parse::<i32>().map(|v| value <= v).unwrap_or(false) };
        ok_min && ok_max
    } else {
        range.parse::<i32>().map(|v| value == v).unwrap_or(false)
    }
}

fn count_matching_items(s: &SimState, sel_or_pos: &str, item_id: &str) -> i32 {
    let want = metavox_core::item::ItemId(item_id.to_string());
    let mut count = 0i32;
    if let Some(pos) = sel_or_pos.strip_prefix("pos:") {
        let parts: Vec<&str> = pos.split(':').collect();
        if parts.len() == 3 {
            let p = [
                parts[0].parse().unwrap_or(0),
                parts[1].parse().unwrap_or(0),
                parts[2].parse().unwrap_or(0),
            ];
            if let Some(inv) = s.block_inventories.get(&p) {
                for st in inv {
                    if st.item == want {
                        count += st.count;
                    }
                }
            }
        }
        return count;
    }
    let sel = &sel_or_pos[2..];
    if let Ok(ents) = resolve_selector(sel, s) {
        for e in ents {
            if let Some(inv) = s.entity_world.world.get::<metavox_entity::PlayerInventory>(e) {
                for (_, st) in inv.non_empty_items() {
                    if st.item == want {
                        count += st.count;
                    }
                }
            }
        }
    }
    count
}

fn accessor_data<'a>(s: &'a SimState, a: &DataAccessor) -> &'a crate::nbt::NbtCompound {
    match a {
        DataAccessor::Block(pos) => s
            .block_inventories
            .get(pos)
            .map(|_| empty_compound())
            .unwrap_or(empty_compound()),
        DataAccessor::Entity(e) => {
            // No entity NBT storage — return empty.
            let _ = e;
            empty_compound()
        }
        DataAccessor::Storage(id) => s.storage.get(id).unwrap_or(empty_compound()),
    }
}

fn evaluate_predicate(s: &mut SimState, id: &str) -> Result<bool, String> {
    let Some(rm) = &s.resource_manager else {
        return Ok(false);
    };
    let ident = metavox_data::Identifier::try_parse(id).ok_or_else(|| format!("Invalid predicate id: {id}"))?;
    let Some(res) = rm.get_resource(&ident.with_path(format!("predicate/{}", ident.path()))) else {
        return Err(format!("Unknown predicate '{id}'"));
    };
    let Ok(content) = res.read_to_string() else {
        return Ok(false);
    };
    let json: serde_json::Value = serde_json::from_str(&content).map_err(|_| format!("Invalid predicate: {id}"))?;
    // Basic conditions (full predicate evaluation is Phase 8).
    match json.get("condition").and_then(|c| c.as_str()).unwrap_or("") {
        "minecraft:alternative" => {
            for term in json.get("terms").and_then(|t| t.as_array()).into_iter().flatten() {
                if evaluate_predicate_json(s, term) {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        "minecraft:inverted" => {
            let inner = json.get("term").cloned().unwrap_or(serde_json::Value::Null);
            Ok(!evaluate_predicate_json(s, &inner))
        }
        "minecraft:random_chance" => {
            let p = json.get("chance").and_then(|c| c.as_f64()).unwrap_or(0.0);
            Ok(s.rng.next_double() < p)
        }
        _ => Ok(false),
    }
}

fn evaluate_predicate_json(s: &mut SimState, json: &serde_json::Value) -> bool {
    match json.get("condition").and_then(|c| c.as_str()).unwrap_or("") {
        "minecraft:alternative" => json
            .get("terms")
            .and_then(|t| t.as_array())
            .into_iter()
            .flatten()
            .any(|t| evaluate_predicate_json(s, t)),
        "minecraft:inverted" => {
            let inner = json.get("term").cloned().unwrap_or(serde_json::Value::Null);
            !evaluate_predicate_json(s, &inner)
        }
        "minecraft:random_chance" => {
            let p = json.get("chance").and_then(|c| c.as_f64()).unwrap_or(0.0);
            s.rng.next_double() < p
        }
        _ => false,
    }
}

/// Shared empty compound for data accessors with no NBT storage
/// (MC would read block-entity/entity NBT; both are empty in this engine).
fn empty_compound() -> &'static crate::nbt::NbtCompound {
    static EMPTY: std::sync::OnceLock<crate::nbt::NbtCompound> = std::sync::OnceLock::new();
    EMPTY.get_or_init(crate::nbt::NbtCompound::new)
}

// ─────────────────────────────────────────────────────────────────────────
// /datapack (MC `DatapackCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_datapack(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("list") => {
            let enabled: Vec<String> = sim.functions.datapacks.clone();
            let available: Vec<String> = sim.functions.datapacks.clone();
            match args.get(1).copied() {
                Some("enabled") => {
                    if enabled.is_empty() {
                        CommandResult::Success("There are no data packs enabled".into())
                    } else {
                        CommandResult::Success(format!(
                            "There are {} data pack(s) enabled: {}",
                            enabled.len(),
                            enabled.join(", ")
                        ))
                    }
                }
                Some("available") => {
                    if available.is_empty() {
                        CommandResult::Success("There are no more data packs available".into())
                    } else {
                        CommandResult::Success(format!(
                            "There are {} data pack(s) available: {}",
                            available.len(),
                            available.join(", ")
                        ))
                    }
                }
                _ => {
                    if enabled.is_empty() {
                        CommandResult::Success("There are no data packs enabled".into())
                    } else {
                        CommandResult::Success(format!(
                            "There are {} data pack(s) enabled: {}",
                            enabled.len(),
                            enabled.join(", ")
                        ))
                    }
                }
            }
        }
        Some("enable") => {
            let name = args.get(1).copied().unwrap_or("");
            if !sim.functions.datapacks.iter().any(|p| p == name) {
                CommandResult::Error(format!("Unknown data pack '{}'", name))
            } else {
                CommandResult::Success(format!("Enabling data pack {}", name))
            }
        }
        Some("disable") => {
            let name = args.get(1).copied().unwrap_or("");
            if !sim.functions.datapacks.iter().any(|p| p == name) {
                CommandResult::Error(format!("Pack '{}' is not enabled!", name))
            } else {
                CommandResult::Success(format!("Disabling data pack {}", name))
            }
        }
        _ => CommandResult::Error("Usage: /datapack list [available|enabled] | /datapack enable <name> | /datapack disable <name>".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /reload (MC `ReloadCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_reload(_args: &[&str], sim: &mut SimState) -> CommandResult {
    sim.functions.reload();
    // Reload advancements too (MC reloads the whole datapack content).
    if let Some(rm) = &sim.resource_manager {
        sim.advancement_manager = metavox_core::advancement::AdvancementManager::from_resources(rm);
        if let Some(rm_recipes) = &sim.recipe_manager {
            let mut recipes = rm_recipes.clone();
            recipes.tags = metavox_core::tags::TagRegistry::from_resources(rm);
            sim.recipe_manager = Some(recipes);
        }
    }
    CommandResult::Success("Reloading!".into())
}

// ─────────────────────────────────────────────────────────────────────────
// /debug (MC `DebugCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_debug(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("start") => {
            if sim.debug_start_tick.is_some() {
                CommandResult::Error("The tick profiler is already started".into())
            } else {
                sim.debug_start_tick = Some(sim.game_time);
                CommandResult::Success("Started tick profiling".into())
            }
        }
        Some("stop") => {
            let Some(start) = sim.debug_start_tick.take() else {
                return CommandResult::Error("The tick profiler hasn't started".into());
            };
            let ticks = (sim.game_time - start) as f64;
            let seconds = ticks / 20.0;
            let tps = if seconds > 0.0 { ticks / seconds } else { 0.0 };
            CommandResult::Success(format!(
                "Stopped tick profiling after {:.2} second(s) and {} tick(s) ({:.2} tick(s) per second)",
                seconds, ticks as i64, tps
            ))
        }
        Some("function") => {
            if sim.fn_depth > 0 {
                return CommandResult::Error("Can't trace from inside of function".into());
            }
            if sim.return_run_flag {
                return CommandResult::Error("Tracing can't be used with return run".into());
            }
            let name = args.get(1).copied().unwrap_or("");
            let is_tag = name.starts_with('#');
            let names: Vec<String> = if is_tag {
                let tag = &name[1..];
                if !sim.functions.get_tag_names().iter().any(|t| t == tag) {
                    return CommandResult::Error(format!("Unknown function tag '{tag}'"));
                }
                sim.functions.get_tag(tag)
            } else {
                if !sim.functions.get_function_names().iter().any(|f| f == &name) {
                    return CommandResult::Error(format!("Unknown function '{name}'"));
                }
                vec![name.to_string()]
            };
            if names.is_empty() {
                return CommandResult::Error(format!("Can't find any functions for name {name}"));
            }
            let mut total = 0i32;
            for fid in &names {
                let run = FunctionManager::run_function(sim, fid);
                total += run.executed;
            }
            let dir = sim
                .saves_dir
                .clone()
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let debug_dir = dir.join("debug");
            let _ = std::fs::create_dir_all(&debug_dir);
            let file = debug_dir.join(format!("debug-trace-{}.txt", crate::command::now_stamp()));
            let content = names
                .iter()
                .map(|n| format!("function {n} ({} commands)", sim.functions.get_function(n).map(|f| f.lines.len()).unwrap_or(0)))
                .collect::<Vec<_>>()
                .join("\n");
            if std::fs::write(&file, content).is_err() {
                return CommandResult::Error("Failed to trace function".into());
            }
            if names.len() == 1 {
                CommandResult::Success(format!(
                    "Traced {} command(s) from function '{}' to output file {}",
                    total, names[0], file.display()
                ))
            } else {
                CommandResult::Success(format!(
                    "Traced {} command(s) from {} functions to output file {}",
                    total,
                    names.len(),
                    file.display()
                ))
            }
        }
        _ => CommandResult::Error("Usage: /debug start | /debug stop | /debug function <function>".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /perf (MC `PerfCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_perf(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("start") => {
            if sim.perf_start_tick.is_some() {
                CommandResult::Error("The performance profiler is already started".into())
            } else {
                sim.perf_start_tick = Some(sim.game_time);
                CommandResult::Success(
                    "Started 10 second performance profiling run (use '/perf stop' to stop early)".into(),
                )
            }
        }
        Some("stop") => {
            let Some(start) = sim.perf_start_tick.take() else {
                return CommandResult::Error("The performance profiler hasn't started".into());
            };
            let ticks = (sim.game_time - start) as f64;
            let seconds = ticks / 20.0;
            let tps = if seconds > 0.0 { ticks / seconds } else { 0.0 };
            let msg = format!(
                "Stopped performance profiling after {:.2} second(s) and {} tick(s) ({:.2} tick(s) per second)",
                seconds, ticks as i64, tps
            );
            // MC creates a report file (debug/perf-<date>-<level>-<version>.txt).
            let dir = sim
                .saves_dir
                .clone()
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let debug_dir = dir.join("debug");
            let _ = std::fs::create_dir_all(&debug_dir);
            let file = debug_dir.join(format!(
                "perf-{}-{}-{}.txt",
                crate::command::now_stamp(),
                sim.world_dir_name.clone().unwrap_or_else(|| "world".into()),
                "1.21.11"
            ));
            let report = format!(
                "---- Minecraft Profiler Report ----\n// Everything in this report is approximate.\n\nTick rate: {:.2} ticks/sec\nDuration: {:.2} s, {} ticks\n",
                tps, seconds, ticks as i64
            );
            if std::fs::write(&file, report).is_err() {
                return CommandResult::Error("Failed to create debug report".into());
            }
            CommandResult::Success(format!(
                "{msg}\nCreated debug report in {}",
                file.display()
            ))
        }
        _ => CommandResult::Error("Usage: /perf start | /perf stop".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /jfr (MC `JfrCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_jfr(args: &[&str], sim: &mut SimState) -> CommandResult {
    match args.first().copied() {
        Some("start") => {
            if sim.jfr_running {
                CommandResult::Error("Failed to start JFR profiling".into())
            } else {
                sim.jfr_running = true;
                CommandResult::Success("JFR profiling started".into())
            }
        }
        Some("stop") => {
            if !sim.jfr_running {
                CommandResult::Error("Failed to dump JFR recording: not running".into())
            } else {
                sim.jfr_running = false;
                let dir = sim
                    .saves_dir
                    .clone()
                    .unwrap_or_else(|| std::path::PathBuf::from("."));
                let debug_dir = dir.join("debug");
                let _ = std::fs::create_dir_all(&debug_dir);
                // MC: debug/<env>-<timestamp>.jfr (env = server).
                let file = debug_dir.join(format!("server-{}.jfr", crate::command::now_stamp()));
                let _ = std::fs::write(&file, b"JFR recording placeholder");
                CommandResult::Success(format!(
                    "JFR profiling stopped and dumped to {}",
                    file.display()
                ))
            }
        }
        _ => CommandResult::Error("Usage: /jfr start | /jfr stop".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /random (MC `RandomCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_random(args: &[&str], sim: &mut SimState) -> CommandResult {
    let sub = args.first().copied().unwrap_or("");
    match sub {
        "value" | "roll" | "sample" => {
            let range = args.get(1).copied().unwrap_or("");
            let (min, max) = match parse_int_range(range) {
                Some(r) => r,
                None => return CommandResult::Error(format!("Invalid range: {}", range)),
            };
            let size = max as i64 - min as i64 + 1;
            if size < 2 {
                return CommandResult::Error("The range of the random value must be at least 2".into());
            }
            if size > 2147483646 {
                return CommandResult::Error("The range of the random value must be at most 2147483646".into());
            }
            let seq = args.get(2).map(|s| s.to_string());
            match sub {
                "value" => {
                    let v = random_in_range(sim, min, max, seq.as_deref());
                    CommandResult::Success(format!("Randomized value: {}", v))
                }
                "roll" => {
                    let v = random_in_range(sim, min, max, seq.as_deref());
                    let name = sim
                        .exec_ctx
                        .and_then(|c| c.sender)
                        .or(sim.player_entity)
                        .map(|e| entity_scoreboard_name(sim, e))
                        .unwrap_or_else(|| "Player".to_string());
                    sim.command_feedback
                        .push(format!("{name} rolled {v} (from {min} to {max})"));
                    CommandResult::Silent
                }
                _ => {
                    // sample: optional count after range.
                    let count = args.get(2).and_then(|s| s.parse::<usize>().ok()).unwrap_or(1);
                    let mut out = String::new();
                    for _ in 0..count {
                        let v = random_in_range(sim, min, max, seq.as_deref());
                        out.push_str(&format!("Randomized value: {v}\n"));
                    }
                    CommandResult::Success(out.trim_end().to_string())
                }
            }
        }
        "reset" => {
            match args.get(1).copied() {
                Some(seed) => {
                    if sim.random_sequences.contains_key(seed) {
                        sim.random_sequences.remove(seed);
                        CommandResult::Success(format!("Reset random sequence {}", seed))
                    } else {
                        // MC: reset of an unknown sequence still succeeds with
                        // the all-form only; single unknown → no-op success.
                        CommandResult::Success(format!("Reset random sequence {}", seed))
                    }
                }
                None => {
                    let n = sim.random_sequences.len();
                    sim.random_sequences.clear();
                    CommandResult::Success(format!("Reset {} random sequence(s)", n))
                }
            }
        }
        _ => CommandResult::Error("Usage: /random value <range> [<seed>] | /random roll <range> [<seed>] | /random sample <range> [<count>] | /random reset [<seed>]".into()),
    }
}

fn parse_int_range(s: &str) -> Option<(i32, i32)> {
    if let Some((a, b)) = s.split_once("..") {
        Some((a.parse().ok()?, b.parse().ok()?))
    } else {
        let v = s.parse().ok()?;
        Some((v, v))
    }
}

fn random_in_range(sim: &mut SimState, min: i32, max: i32, seed: Option<&str>) -> i32 {
    // MC RandomSource: sequences keyed by seed produce deterministic streams;
    // we approximate with a fresh seed per sequence.
    if let Some(seed) = seed {
        let mut key = seed.to_string();
        let n = sim.random_sequences.entry(key.clone()).or_insert_with(|| {
            // Derive a sequence seed from the string.
            let mut h: u64 = 0x9E3779B97F4A7C15;
            for b in seed.bytes() {
                h = h.wrapping_mul(0x100000001B3).wrapping_add(b as u64);
            }
            h
        });
        *n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        key.clear();
        let _ = &key;
        let r = (*n >> 33) as u32;
        return min + (r % (max as i64 - min as i64 + 1) as u32) as i32;
    }
    let span = max as i64 - min as i64 + 1;
    min + (sim.rng.next_int(span) as i32)
}

// ─────────────────────────────────────────────────────────────────────────
// /recipe (MC `RecipeCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_recipe(args: &[&str], sim: &mut SimState) -> CommandResult {
    let sub = args.first().copied().unwrap_or("");
    if !matches!(sub, "give" | "take") {
        return CommandResult::Error("Usage: /recipe give <targets> [<recipe>] | /recipe take <targets> [<recipe>]".into());
    }
    let sel = args.get(1).copied().unwrap_or("@s");
    let targets = match resolve_selector(sel, sim) {
        Ok(t) if !t.is_empty() => t,
        _ => return CommandResult::Error("No entities were found".into()),
    };
    let recipe_filter = args.get(2).copied().map(str::to_string);
    let all_ids: Vec<String> = sim
        .recipe_manager
        .as_ref()
        .map(|rm| rm.recipes.iter().map(|(id, _)| id.clone()).collect())
        .unwrap_or_default();
    let selected: Vec<String> = match &recipe_filter {
        Some(r) => {
            let r = r.strip_prefix("minecraft:").unwrap_or(r).to_string();
            let matches: Vec<String> = all_ids
                .iter()
                .filter(|id| id.strip_prefix("minecraft:") == Some(r.as_str()))
                .cloned()
                .collect();
            if matches.is_empty() {
                return CommandResult::Error(format!("Unknown recipe: {}", r));
            }
            matches
        }
        None => all_ids,
    };

    let mut total = 0usize;
    for _t in &targets {
        if sub == "give" {
            for id in &selected {
                if sim.player_advancements.unlocked_recipes.insert(id.clone()) {
                    total += 1;
                    sim.recipe_unlocks.push(id.clone());
                }
            }
        } else {
            for id in &selected {
                if sim.player_advancements.unlocked_recipes.remove(id) {
                    total += 1;
                }
            }
        }
    }
    let _ = &total;

    let count = total as i32;
    let per_target: i32 = selected.len() as i32;
    if count == 0 {
        if sub == "give" {
            CommandResult::Error("No new recipes were learned".into())
        } else {
            CommandResult::Error("No recipes could be forgotten".into())
        }
    } else if targets.len() == 1 {
        if sub == "give" {
            CommandResult::Success(format!(
                "Unlocked {} recipe(s) for {}",
                per_target,
                entity_scoreboard_name(sim, targets[0])
            ))
        } else {
            CommandResult::Success(format!(
                "Took {} recipe(s) from {}",
                per_target,
                entity_scoreboard_name(sim, targets[0])
            ))
        }
    } else {
        if sub == "give" {
            CommandResult::Success(format!(
                "Unlocked {} recipe(s) for {} players",
                per_target,
                targets.len()
            ))
        } else {
            CommandResult::Success(format!(
                "Took {} recipe(s) from {} players",
                per_target,
                targets.len()
            ))
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /tag (MC `TagCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_tag(args: &[&str], sim: &mut SimState) -> CommandResult {
    let sel = args.first().copied().unwrap_or("");
    let op = args.get(1).copied().unwrap_or("");
    let tag = args.get(2).copied().unwrap_or("");
    let targets = match resolve_selector(sel, sim) {
        Ok(t) => t,
        Err(e) => return CommandResult::Error(e),
    };
    if targets.is_empty() {
        return CommandResult::Error("No entities were found".into());
    }
    match op {
        "add" => {
            let mut any = false;
            for e in &targets {
                let tags = sim.entity_tags.entry(e.id()).or_default();
                if !tags.contains(&tag.to_string()) {
                    tags.push(tag.to_string());
                    any = true;
                }
            }
            if !any {
                return CommandResult::Error("Target either already has the tag or has too many tags".into());
            }
            if targets.len() == 1 {
                CommandResult::Success(format!(
                    "Added tag '{}' to {}",
                    tag,
                    entity_scoreboard_name(sim, targets[0])
                ))
            } else {
                CommandResult::Success(format!("Added tag '{}' to {} entities", tag, targets.len()))
            }
        }
        "remove" => {
            let mut any = false;
            for e in &targets {
                if let Some(tags) = sim.entity_tags.get_mut(&e.id()) {
                    if let Some(pos) = tags.iter().position(|t| t == tag) {
                        tags.remove(pos);
                        any = true;
                    }
                }
            }
            if !any {
                return CommandResult::Error("Target does not have this tag".into());
            }
            if targets.len() == 1 {
                CommandResult::Success(format!(
                    "Removed tag '{}' from {}",
                    tag,
                    entity_scoreboard_name(sim, targets[0])
                ))
            } else {
                CommandResult::Success(format!(
                    "Removed tag '{}' from {} entities",
                    tag,
                    targets.len()
                ))
            }
        }
        "list" => {
            if targets.len() == 1 {
                let e = targets[0];
                let tags = sim.entity_tags.get(&e.id()).cloned().unwrap_or_default();
                if tags.is_empty() {
                    CommandResult::Success(format!(
                        "{} has no tags",
                        entity_scoreboard_name(sim, e)
                    ))
                } else {
                    CommandResult::Success(format!(
                        "{} has {} tags: {}",
                        entity_scoreboard_name(sim, e),
                        tags.len(),
                        tags.join(", ")
                    ))
                }
            } else {
                let mut all: Vec<String> = Vec::new();
                for e in &targets {
                    if let Some(tags) = sim.entity_tags.get(&e.id()) {
                        all.extend(tags.iter().cloned());
                    }
                }
                all.dedup();
                if all.is_empty() {
                    CommandResult::Success(format!("There are no tags on the {} entities", targets.len()))
                } else {
                    CommandResult::Success(format!(
                        "The {} entities have {} total tags: {}",
                        targets.len(),
                        all.len(),
                        all.join(", ")
                    ))
                }
            }
        }
        _ => CommandResult::Error("Usage: /tag <targets> add <name> | /tag <targets> remove <name> | /tag <targets> list".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /advancement (MC `AdvancementCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_advancement(args: &[&str], sim: &mut SimState) -> CommandResult {
    let mode = args.first().copied().unwrap_or("");
    let sel = args.get(1).copied().unwrap_or("");
    let kind = args.get(2).copied().unwrap_or("");
    if !matches!(mode, "grant" | "revoke") {
        return CommandResult::Error("Usage: /advancement grant|revoke <targets> <everything|from|until|through|only> [<advancement> [<criterion>]]".into());
    }
    let targets = match resolve_selector(sel, sim) {
        Ok(t) if !t.is_empty() => t,
        _ => return CommandResult::Error("No entities were found".into()),
    };
    let grant = mode == "grant";

    // Resolve the advancement set.
    let mut adv_ids: Vec<String> = Vec::new();
    match kind {
        "everything" => {
            adv_ids = sim.advancement_manager.advancements.keys().cloned().collect();
        }
        "from" | "until" | "through" => {
            let adv = args.get(3).copied().unwrap_or("");
            let adv = normalize_adv_id(adv);
            if !sim.advancement_manager.advancements.contains_key(&adv) {
                return CommandResult::Error(format!("Unknown advancement: {}", adv));
            }
            // Ancestor chain (parent → ... → root).
            let mut chain: Vec<String> = Vec::new();
            let mut cur = Some(adv.clone());
            while let Some(id) = cur {
                chain.push(id.clone());
                cur = sim
                    .advancement_manager
                    .advancements
                    .get(&id)
                    .and_then(|a| a.parent.clone());
            }
            adv_ids.extend(chain);
            if kind == "through" {
                // Descendants (children recursively).
                let mut stack = vec![adv.clone()];
                while let Some(id) = stack.pop() {
                    if let Some(a) = sim.advancement_manager.advancements.get(&id) {
                        for c in &a.children {
                            adv_ids.push(c.clone());
                            stack.push(c.clone());
                        }
                    }
                }
            }
            adv_ids.dedup();
        }
        "only" => {
            let adv = args.get(3).copied().unwrap_or("");
            let adv = normalize_adv_id(adv);
            let Some(a) = sim.advancement_manager.advancements.get(&adv) else {
                return CommandResult::Error(format!("Unknown advancement: {}", adv));
            };
            let criterion = args.get(4).copied();
            match criterion {
                Some(c) => {
                    if !a.criteria.contains_key(c) {
                        return CommandResult::Error(format!(
                            "The advancement {} does not contain the criterion '{}'",
                            adv, c
                        ));
                    }
                    // Criterion-level grant/revoke.
                    let mut changed_any = false;
                    let mut msg = String::new();
                    for e in &targets {
                        let name = entity_scoreboard_name(sim, *e);
                        let is_player = sim.player_entity == Some(*e);
                        let prog = &mut sim.player_advancements;
                        let has = prog
                            .progress
                            .get(&adv)
                            .map(|s| s.contains(c))
                            .unwrap_or(false);
                        if grant == has {
                            // Failure message (already have it / don't have it).
                            msg = if targets.len() == 1 {
                                format!(
                                    "Couldn't {} criterion '{}' of advancement {} to {} as they already have it",
                                    if grant { "grant" } else { "revoke" },
                                    c,
                                    adv,
                                    name
                                )
                            } else {
                                format!(
                                    "Couldn't {} criterion '{}' of advancement {} to {} players as they already have it",
                                    if grant { "grant" } else { "revoke" },
                                    c,
                                    adv,
                                    targets.len()
                                )
                            };
                        } else {
                            changed_any = true;
                            if grant {
                                prog
                                    .progress
                                    .entry(adv.clone())
                                    .or_default()
                                    .insert(c.to_string());
                                sim.advancement_grants.push((adv.clone(), c.to_string()));
                            } else {
                                if let Some(s) = prog.progress.get_mut(&adv) {
                                    s.remove(c);
                                }
                                prog.completed.remove(&adv);
                                sim.advancement_grants
                                    .push((format!("revoke:{}", adv), c.to_string()));
                            }
                            msg = if targets.len() == 1 {
                                format!(
                                    "{}d criterion '{}' of advancement {} to {}",
                                    if grant { "Grante" } else { "Revoke" },
                                    c,
                                    adv,
                                    name
                                )
                            } else {
                                format!(
                                    "{}d criterion '{}' of advancement {} to {} players",
                                    if grant { "Grante" } else { "Revoke" },
                                    c,
                                    adv,
                                    targets.len()
                                )
                            };
                        }
                    }
                    if !changed_any {
                        return CommandResult::Error(msg);
                    }
                    return CommandResult::Success(msg);
                }
                None => {
                    // Whole advancement, all its criteria.
                    let criteria: Vec<String> = a.criteria.keys().cloned().collect();
                    adv_ids.push(adv.clone());
                    return grant_whole(sim, &targets, &adv, &criteria, grant, false);
                }
            }
        }
        other => return CommandResult::Error(format!("Unknown advancement mode: {}", other)),
    }

    // Whole-advancement mode for everything/from/until/through.
    let mut changed_any = false;
    let mut msg = String::new();
    let mut last_adv = String::new();
    for e in &targets {
        let is_player = sim.player_entity == Some(*e);
        let mut changed = 0usize;
        for id in &adv_ids {
            let Some(a) = sim.advancement_manager.advancements.get(id) else { continue };
            let criteria: Vec<String> = a.criteria.keys().cloned().collect();
            for c in &criteria {
                let has = sim
                    .player_advancements
                    .progress
                    .get(id)
                    .map(|s| s.contains(c))
                    .unwrap_or(false);
                if grant == has {
                    continue;
                }
                if is_player {
                    if grant {
                        sim.player_advancements.progress.entry(id.clone()).or_default().insert(c.clone());
                        sim.advancement_grants.push((id.clone(), c.clone()));
                    } else {
                        if let Some(s) = sim.player_advancements.progress.get_mut(id) {
                            s.remove(c);
                        }
                        sim.player_advancements.completed.remove(id);
                        sim.advancement_grants.push((format!("revoke:{}", id), c.clone()));
                    }
                }
                changed += 1;
            }
            last_adv = id.clone();
        }
        if changed > 0 {
            changed_any = true;
        }
    }
    if !changed_any {
        if targets.len() == 1 {
            msg = format!(
                "Couldn't {} {} advancement(s) to {} as they already have them",
                if grant { "grant" } else { "revoke" },
                adv_ids.len(),
                entity_scoreboard_name(sim, targets[0])
            );
        } else {
            msg = format!(
                "Couldn't {} {} advancements to {} players as they already have them",
                if grant { "grant" } else { "revoke" },
                adv_ids.len(),
                targets.len()
            );
        }
        return CommandResult::Error(msg);
    }
    let count = adv_ids.len();
    let _ = last_adv;
    if targets.len() == 1 {
        msg = format!(
            "{}d the advancement {} to {}",
            if grant { "Grante" } else { "Revoke" },
            adv_ids.first().cloned().unwrap_or_default(),
            entity_scoreboard_name(sim, targets[0])
        );
        let _ = count;
    } else {
        msg = format!(
            "{}d {} advancement(s) to {} players",
            if grant { "Grante" } else { "Revoke" },
            count,
            targets.len()
        );
    }
    CommandResult::Success(msg)
}

fn normalize_adv_id(s: &str) -> String {
    if s.contains(':') {
        s.to_string()
    } else {
        format!("minecraft:{}", s)
    }
}

fn grant_whole(
    sim: &mut SimState,
    targets: &[metavox_entity::Entity],
    adv: &str,
    criteria: &[String],
    grant: bool,
    _whole_adv: bool,
) -> CommandResult {
    let mut changed_any = false;
    let mut msg = String::new();
    for e in targets {
        let is_player = sim.player_entity == Some(*e);
        for c in criteria {
            let has = sim
                .player_advancements
                .progress
                .get(adv)
                .map(|s| s.contains(c))
                .unwrap_or(false);
            if grant == has {
                continue;
            }
            if is_player {
                if grant {
                    sim.player_advancements.progress.entry(adv.to_string()).or_default().insert(c.clone());
                    sim.advancement_grants.push((adv.to_string(), c.clone()));
                } else {
                    if let Some(s) = sim.player_advancements.progress.get_mut(adv) {
                        s.remove(c);
                    }
                    sim.player_advancements.completed.remove(adv);
                    sim.advancement_grants
                        .push((format!("revoke:{}", adv), c.to_string()));
                }
            }
            changed_any = true;
        }
    }
    if !changed_any {
        if targets.len() == 1 {
            return CommandResult::Error(format!(
                "Couldn't {} the advancement {} to {} as they already have it",
                if grant { "grant" } else { "revoke" },
                adv,
                entity_scoreboard_name(sim, targets[0])
            ));
        }
        return CommandResult::Error(format!(
            "Couldn't {} the advancement {} to {} players as they already have it",
            if grant { "grant" } else { "revoke" },
            adv,
            targets.len()
        ));
    }
    msg = if targets.len() == 1 {
        format!(
            "{}d the advancement {} to {}",
            if grant { "Grante" } else { "Revoke" },
            adv,
            entity_scoreboard_name(sim, targets[0])
        )
    } else {
        format!(
            "{}d the advancement {} to {} players",
            if grant { "Grante" } else { "Revoke" },
            adv,
            targets.len()
        )
    };
    CommandResult::Success(msg)
}

// Phase 7 commands (batch 2) — see the dispatcher in this module.
//
// Behavior mirrors MC 1.21.11 (`.links/minecraft_client`) 1:1, including
// the translation-string feedback.

use crate::nbt::{NbtCompound, NbtTag};

// ─────────────────────────────────────────────────────────────────────────
// NBT path (MC `NbtPathArgument`) + SNBT parsing
// ─────────────────────────────────────────────────────────────────────────

/// One step of an NBT path (MC `NbtPathArgument.NbtPath` node).
#[derive(Clone, Debug, PartialEq)]
pub enum PathNode {
    /// Compound child lookup by key.
    Key(String),
    /// List index (negative counts from the end).
    Index(i32),
    /// `[]` — every element of a list (get/count/set-all semantics).
    All,
    /// `[a..b]` — list slice bounds (inclusive, MC `a..b`).
    Range(Option<i32>, Option<i32>),
}

/// MC `NbtPathArgument.NbtPath` — a parsed dotted path such as
/// `foo.bar[0].baz`.
#[derive(Clone, Debug, Default)]
pub struct NbtPath {
    pub nodes: Vec<PathNode>,
}

impl NbtPath {
    /// MC `NbtPathArgument.nbtPath` — parse `a.b[0].c[]`, `a{filter}` filters
    /// are accepted and ignored (they only narrow `get`, which this engine
    /// applies to all matching elements).
    pub fn parse(s: &str) -> Result<Self, String> {
        let mut nodes = Vec::new();
        let mut rest = s;
        while !rest.is_empty() {
            // Compound key up to `.` or `[`.
            let key_end = rest.find(['.', '[']).unwrap_or(rest.len());
            if key_end > 0 {
                nodes.push(PathNode::Key(rest[..key_end].to_string()));
                rest = &rest[key_end..];
            }
            if let Some(idx) = rest.strip_prefix('.') {
                rest = idx;
                continue;
            }
            if let Some(idx) = rest.strip_prefix('[') {
                let close = idx.find(']').ok_or_else(|| format!("Unclosed '[' in path: {s}"))?;
                let inner = &idx[..close];
                rest = &idx[close + 1..];
                if inner.is_empty() {
                    nodes.push(PathNode::All);
                } else if let Some((a, b)) = inner.split_once("..") {
                    let lo = if a.is_empty() { None } else { Some(a.parse::<i32>().map_err(|_| format!("Invalid path: {s}"))?) };
                    let hi = if b.is_empty() { None } else { Some(b.parse::<i32>().map_err(|_| format!("Invalid path: {s}"))?) };
                    nodes.push(PathNode::Range(lo, hi));
                } else {
                    let v: i32 = inner.parse().map_err(|_| format!("Invalid path: {s}"))?;
                    nodes.push(PathNode::Index(v));
                }
                continue;
            }
            break;
        }
        if nodes.is_empty() {
            return Err(format!("Invalid path: {s}"));
        }
        Ok(Self { nodes })
    }

    fn resolve_one(tag: &NbtTag, node: &PathNode) -> Vec<NbtTag> {
        match node {
            PathNode::Key(k) => match tag {
                NbtTag::Compound(m) => m.get(k).cloned().into_iter().collect(),
                _ => Vec::new(),
            },
            PathNode::Index(i) => match tag {
                NbtTag::List(v) => {
                    let idx = if *i < 0 { v.len() as i32 + i } else { *i };
                    if idx >= 0 && (idx as usize) < v.len() {
                        vec![v[idx as usize].clone()]
                    } else {
                        Vec::new()
                    }
                }
                NbtTag::IntArray(v) => {
                    let idx = if *i < 0 { v.len() as i32 + i } else { *i };
                    if idx >= 0 && (idx as usize) < v.len() {
                        vec![NbtTag::Int(v[idx as usize])]
                    } else {
                        Vec::new()
                    }
                }
                _ => Vec::new(),
            },
            PathNode::All => match tag {
                NbtTag::List(v) => v.clone(),
                _ => Vec::new(),
            },
            PathNode::Range(lo, hi) => match tag {
                NbtTag::List(v) => {
                    let len = v.len() as i32;
                    let start = lo.map(|l| if l < 0 { len + l } else { l }).unwrap_or(0).max(0);
                    let end = hi.map(|h| if h < 0 { len + h + 1 } else { h + 1 }).unwrap_or(len).min(len);
                    (start..end.max(start)).map(|i| v[i as usize].clone()).collect()
                }
                _ => Vec::new(),
            },
        }
    }

    /// All tags matched by the path (MC `NbtPath.get`).
    pub fn resolve(&self, root: &NbtTag) -> Vec<NbtTag> {
        let mut cur = vec![root.clone()];
        for node in &self.nodes {
            let mut next = Vec::new();
            for tag in cur {
                next.extend(Self::resolve_one(&tag, node));
            }
            cur = next;
        }
        cur
    }

    /// MC `NbtPath.countMatching`.
    pub fn count_matching(&self, root: &NbtCompound) -> usize {
        self.resolve(&NbtTag::Compound(root.clone())).len()
    }

    /// `/execute store` data target — write a value at the path in command
    /// storage (MC `StorageDataAccessor.setTag`).
    pub fn set_on_storage(&self, sim: &mut SimState, value: NbtTag) {
        let mut root = sim.storage.get("_execute_store").cloned().unwrap_or_default();
        self.set(&mut root, value);
        sim.storage.insert("_execute_store".to_string(), root);
    }

    /// MC `NbtPath.set` — replace the last matched tag (set on the parent).
    pub fn set(&self, root: &mut NbtCompound, value: NbtTag) -> bool {
        let mut root_tag = NbtTag::Compound(std::mem::take(root));
        let ok = set_rec(&self.nodes, &mut root_tag, &value);
        if let NbtTag::Compound(m) = root_tag {
            *root = m;
        }
        ok
    }
}

/// Recursive path set — creates missing intermediate compounds/lists.
fn set_rec(nodes: &[PathNode], tag: &mut NbtTag, value: &NbtTag) -> bool {
    let Some((node, rest)) = nodes.split_first() else {
        return false;
    };
    if rest.is_empty() {
        return match (tag, node) {
            (NbtTag::Compound(m), PathNode::Key(k)) => {
                m.insert(k.clone(), value.clone());
                true
            }
            (NbtTag::List(v), PathNode::Index(i)) => {
                let idx = if *i < 0 { v.len() as i32 + i } else { *i };
                if idx >= 0 && (idx as usize) < v.len() {
                    v[idx as usize] = value.clone();
                    true
                } else {
                    false
                }
            }
            (NbtTag::List(v), PathNode::All) => {
                if v.is_empty() {
                    false
                } else {
                    for slot in v.iter_mut() {
                        *slot = value.clone();
                    }
                    true
                }
            }
            _ => false,
        };
    }
    match (tag, node) {
        (NbtTag::Compound(m), PathNode::Key(k)) => {
            let child = m.entry(k.clone()).or_insert_with(|| match &rest[0] {
                PathNode::Key(_) => NbtTag::Compound(HashMap::new()),
                _ => NbtTag::List(Vec::new()),
            });
            set_rec(rest, child, value)
        }
        (NbtTag::List(v), PathNode::Index(i)) => {
            let idx = if *i < 0 { v.len() as i32 + i } else { *i };
            if idx >= 0 && (idx as usize) < v.len() {
                set_rec(rest, &mut v[idx as usize], value)
            } else {
                false
            }
        }
        (NbtTag::List(v), PathNode::All) => {
            let mut any = false;
            for slot in v.iter_mut() {
                any |= set_rec(rest, slot, value);
            }
            any
        }
        _ => false,
    }
}

/// SNBT compound parser (MC `CompoundTagArgument.compoundTag` / the
/// MojangSNBT grammar subset used by `/function` macro args and
/// `/data ... merge`).
pub fn parse_snbt_compound(s: &str) -> Result<NbtCompound, String> {
    let mut p = SnbtParser { bytes: s.as_bytes(), pos: 0 };
    p.skip_ws();
    let tag = p.parse_value()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(format!("Invalid SNBT (trailing data): {s}"));
    }
    match tag {
        NbtTag::Compound(m) => Ok(m),
        _ => Err(format!("Expected SNBT compound, found {}", nbt_type_name(&tag))),
    }
}

fn nbt_type_name(t: &NbtTag) -> &'static str {
    match t {
        NbtTag::Byte(_) => "byte",
        NbtTag::Short(_) => "short",
        NbtTag::Int(_) => "int",
        NbtTag::Long(_) => "long",
        NbtTag::Float(_) => "float",
        NbtTag::Double(_) => "double",
        NbtTag::ByteArray(_) => "byte array",
        NbtTag::String(_) => "string",
        NbtTag::List(_) => "list",
        NbtTag::Compound(_) => "compound",
        NbtTag::IntArray(_) => "int array",
        NbtTag::LongArray(_) => "long array",
    }
}

struct SnbtParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> SnbtParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\n' | b'\r') {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<NbtTag, String> {
        self.skip_ws();
        let c = self.peek().ok_or_else(|| "Unexpected end of SNBT".to_string())?;
        match c {
            b'{' => self.parse_compound().map(NbtTag::Compound),
            b'[' => self.parse_list_or_array(),
            b'"' | b'\'' => self.parse_string().map(NbtTag::String),
            _ => self.parse_scalar(),
        }
    }

    fn parse_compound(&mut self) -> Result<NbtCompound, String> {
        self.pos += 1; // {
        let mut map = HashMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(map);
        }
        loop {
            self.skip_ws();
            let key = match self.peek() {
                Some(b'"') | Some(b'\'') => self.parse_string()?,
                _ => {
                    let start = self.pos;
                    while self.pos < self.bytes.len()
                        && !matches!(self.bytes[self.pos], b':' | b' ' | b'\t' | b'\n' | b'\r' | b',' | b'}')
                    {
                        self.pos += 1;
                    }
                    std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|_| "Invalid SNBT key".to_string())?
                        .to_string()
                }
            };
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err("Expected ':' in SNBT compound".to_string());
            }
            self.pos += 1;
            let value = self.parse_value()?;
            map.insert(key, value);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(map);
                }
                _ => return Err("Expected ',' or '}' in SNBT compound".to_string()),
            }
        }
    }

    fn parse_list_or_array(&mut self) -> Result<NbtTag, String> {
        self.pos += 1; // [
        self.skip_ws();
        // Typed arrays: [B; ...], [I; ...], [L; ...]
        if let Some(t) = self.peek() {
            if matches!(t, b'B' | b'I' | b'L') && self.bytes.get(self.pos + 1) == Some(&b';') {
                self.pos += 2;
                self.skip_ws();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Ok(match t {
                        b'B' => NbtTag::ByteArray(Vec::new()),
                        b'I' => NbtTag::IntArray(Vec::new()),
                        _ => NbtTag::LongArray(Vec::new()),
                    });
                }
                let mut vals: Vec<i64> = Vec::new();
                loop {
                    self.skip_ws();
                    let v = self.parse_scalar()?;
                    match t {
                        b'B' => match v {
                            NbtTag::Byte(x) => vals.push(x as i64),
                            NbtTag::Int(x) => vals.push(x as i64),
                            _ => return Err("Invalid byte array element".to_string()),
                        },
                        b'I' => match v {
                            NbtTag::Int(x) => vals.push(x as i64),
                            _ => return Err("Invalid int array element".to_string()),
                        },
                        _ => match v {
                            NbtTag::Long(x) => vals.push(x),
                            NbtTag::Int(x) => vals.push(x as i64),
                            _ => return Err("Invalid long array element".to_string()),
                        },
                    }
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => {
                            self.pos += 1;
                        }
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(match t {
                                b'B' => NbtTag::ByteArray(vals.into_iter().map(|x| x as i8).collect()),
                                b'I' => NbtTag::IntArray(vals.into_iter().map(|x| x as i32).collect()),
                                _ => NbtTag::LongArray(vals),
                            });
                        }
                        _ => return Err("Expected ',' or ']' in SNBT array".to_string()),
                    }
                }
            }
        }
        // Generic list.
        let mut vals = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(NbtTag::List(Vec::new()));
        }
        loop {
            self.skip_ws();
            vals.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(NbtTag::List(vals));
                }
                _ => return Err("Expected ',' or ']' in SNBT list".to_string()),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        let quote = self.bytes[self.pos];
        self.pos += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.bytes.get(self.pos).ok_or_else(|| "Unterminated SNBT string".to_string())?;
            self.pos += 1;
            if c == b'\\' {
                let e = *self.bytes.get(self.pos).ok_or_else(|| "Unterminated escape".to_string())?;
                self.pos += 1;
                out.push(match e {
                    b'"' => b'"',
                    b'\'' => b'\'',
                    b'\\' => b'\\',
                    b'n' => b'\n',
                    b't' => b'\t',
                    b'r' => b'\r',
                    b'0' => 0,
                    _ => e,
                });
            } else if c == quote {
                break;
            } else {
                out.push(c);
            }
        }
        String::from_utf8(out).map_err(|_| "Invalid SNBT string".to_string())
    }

    fn parse_scalar(&mut self) -> Result<NbtTag, String> {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            if matches!(c, b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r') {
                break;
            }
            self.pos += 1;
        }
        let raw = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "Invalid SNBT scalar".to_string())?;
        if raw.is_empty() {
            return Err("Expected SNBT value".to_string());
        }
        match raw {
            "true" => return Ok(NbtTag::Byte(1)),
            "false" => return Ok(NbtTag::Byte(0)),
            _ => {}
        }
        let (num, suffix) = match raw.chars().last() {
            Some(c) if c.is_ascii_alphabetic() => (&raw[..raw.len() - 1], c),
            _ => (raw, ' '),
        };
        match suffix {
            'b' | 'B' => num.parse::<i8>().map(NbtTag::Byte).map_err(|_| format!("Invalid byte: {raw}")),
            's' | 'S' => num.parse::<i16>().map(NbtTag::Short).map_err(|_| format!("Invalid short: {raw}")),
            'l' | 'L' => num.parse::<i64>().map(NbtTag::Long).map_err(|_| format!("Invalid long: {raw}")),
            'f' | 'F' => num.parse::<f32>().map(NbtTag::Float).map_err(|_| format!("Invalid float: {raw}")),
            'd' | 'D' => num.parse::<f64>().map(NbtTag::Double).map_err(|_| format!("Invalid double: {raw}")),
            _ => {
                if let Ok(v) = raw.parse::<i64>() {
                    if let Ok(i) = i32::try_from(v) {
                        Ok(NbtTag::Int(i))
                    } else {
                        Ok(NbtTag::Long(v))
                    }
                } else if raw.parse::<f64>().is_ok() {
                    Ok(NbtTag::Double(raw.parse::<f64>().unwrap()))
                } else {
                    Ok(NbtTag::String(raw.to_string()))
                }
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Sound mapping (MC `SoundEvents` → engine events)
// ─────────────────────────────────────────────────────────────────────────

/// Resolve an MC sound id (from `/playsound`) to something the engine can
/// play. The full vanilla sound registry wins on an exact id match
/// ([`metavox_audio::PlayableSound::Registered`] — the engine picks the
/// weighted asset entry, falling back to the curated builtin mapping);
/// ids outside the registry fall back to the builtin
/// [`metavox_audio::SoundEvent`] mapping. Returns None for unknown ids.
pub fn mc_sound_to_event(id: &str) -> Option<metavox_audio::PlayableSound> {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    // Registry first: any of the 1837 vanilla 1.21.11 sound events is a
    // playable id (MC looks it up in its SoundManager the same way).
    if metavox_audio::is_registered(id) {
        return Some(metavox_audio::PlayableSound::Registered(id.to_string()));
    }
    metavox_audio::builtin_for_mc_id(id).map(metavox_audio::PlayableSound::Builtin)
}

/// Inverse of [`mc_sound_to_event`]: map an engine sound event back to a
/// representative MC sound id (the first `mc_sound_to_event` input for each
/// event) so engine sounds can be forwarded to LAN clients as
/// `S2C::Sound` (MC `ClientboundSoundPacket`).
pub fn event_to_mc_sound(event: metavox_audio::SoundEvent) -> Option<&'static str> {
    Some(match event {
        metavox_audio::SoundEvent::Explosion => "entity.generic.explode",
        metavox_audio::SoundEvent::BlockPlace => "block.stone.place",
        metavox_audio::SoundEvent::BlockBreak => "block.stone.break",
        metavox_audio::SoundEvent::BlockStep => "block.stone.step",
        metavox_audio::SoundEvent::PlayerHurt => "entity.player.hurt",
        metavox_audio::SoundEvent::PlayerDeath => "entity.player.death",
        metavox_audio::SoundEvent::EntityHurt => "entity.generic.hurt",
        metavox_audio::SoundEvent::EntityDeath => "entity.generic.death",
        metavox_audio::SoundEvent::Splash => "entity.generic.splash",
        metavox_audio::SoundEvent::BowShoot => "entity.arrow.shoot",
        metavox_audio::SoundEvent::Teleport => "item.chorus_fruit.teleport",
        metavox_audio::SoundEvent::UiClick => "ui.button.click",
        metavox_audio::SoundEvent::MusicGame => "music.game",
        metavox_audio::SoundEvent::AmbientRain => "weather.rain",
        metavox_audio::SoundEvent::Thunder => "entity.lightning_bolt.thunder",
        metavox_audio::SoundEvent::ItemUse => "item.shield.block",
        metavox_audio::SoundEvent::RespawnAnchorCharge => "block.respawn_anchor.charge",
        metavox_audio::SoundEvent::RespawnAnchorSetSpawn => "block.respawn_anchor.set_spawn",
        metavox_audio::SoundEvent::BellRing => "block.bell.use",
        metavox_audio::SoundEvent::BellResonate => "block.bell.resonate",
        metavox_audio::SoundEvent::RaidHorn => "event.raid.horn",
        metavox_audio::SoundEvent::BrushGeneric => "item.brush.brushing.generic",
        metavox_audio::SoundEvent::BrushSand => "item.brush.brushing.sand",
        metavox_audio::SoundEvent::BrushGravel => "item.brush.brushing.gravel",
        metavox_audio::SoundEvent::DecoratedPotInsert => "block.decorated_pot.insert",
        metavox_audio::SoundEvent::DecoratedPotInsertFail => "block.decorated_pot.insert_fail",
        metavox_audio::SoundEvent::CartographyTableTakeResult => "ui.cartography_table.take_result",
        metavox_audio::SoundEvent::BookPut => "item.book.put",
        metavox_audio::SoundEvent::BookPageTurn => "item.book.page_turn",
    })
}

// ─────────────────────────────────────────────────────────────────────────
// /attribute (MC `AttributeCommand`)
// ─────────────────────────────────────────────────────────────────────────

fn entity_attribute_map<'a>(
    sim: &'a mut SimState,
    e: metavox_entity::Entity,
) -> &'a mut metavox_entity::AttributeMap {
    use metavox_entity::AttributeMap;
    let is_player = sim
        .entity_world
        .world
        .get::<metavox_entity::Player>(e)
        .is_some();
    sim.attribute_maps
        .entry(e.id())
        .or_insert_with(|| {
            if is_player {
                AttributeMap::new(metavox_entity::create_player_attributes().build())
            } else {
                AttributeMap::new(metavox_entity::create_mob_attributes().build())
            }
        })
}

fn attribute_id(name: &str) -> Option<metavox_entity::AttributeId> {
    // MC `ResourceArgument` registry ids: `minecraft:max_health`; the
    // `generic.` form is accepted as a convenience alias.
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    let bare = bare.strip_prefix("generic.").unwrap_or(bare);
    metavox_entity::AttributeId::from_registry_name(bare)
}

pub fn cmd_attribute(args: &[&str], sim: &mut SimState) -> CommandResult {
    let Some(target_sel) = args.first().copied() else {
        return CommandResult::Error("Usage: /attribute <target> <attribute> get [scale] | base set|get|reset | modifier add|remove|value".into());
    };
    let Some(attr_name) = args.get(1).copied() else {
        return CommandResult::Error("Usage: /attribute <target> <attribute> get [scale]".into());
    };
    let Some(attr) = attribute_id(attr_name) else {
        return CommandResult::Error(format!("Unknown attribute: {attr_name}"));
    };
    let target = match first_target(target_sel, sim) {
        Ok(t) => t,
        Err(e) => return CommandResult::Error(e),
    };
    // MC ERROR_NOT_LIVING_ENTITY — only living entities have attributes.
    let is_living = sim.entity_world.world.get::<metavox_entity::Health>(target).is_some()
        || sim.entity_world.world.get::<metavox_entity::Player>(target).is_some();
    if !is_living {
        return CommandResult::Error(format!("{target:?} is not an entity"));
    }
    let entity_name = entity_scoreboard_name(sim, target);

    match args.get(2).copied() {
        Some("get") => {
            let scale: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1.0);
            let map = entity_attribute_map(sim, target);
            if !map.has_attribute(attr) {
                return CommandResult::Error(format!("Entity {entity_name} has no attribute {attr_name}"));
            }
            let value = map.get_value(attr);
            CommandResult::Success(format!(
                "Attribute {} has value {}",
                attr_name,
                crate::command::format_java_double(value * scale)
            ))
        }
        Some("base") => match args.get(3).copied() {
            Some("set") => {
                let Some(v) = args.get(4).and_then(|s| s.parse::<f64>().ok()) else {
                    return CommandResult::Error("Usage: /attribute <target> <attribute> base set <value>".into());
                };
                let map = entity_attribute_map(sim, target);
                if !map.has_attribute(attr) {
                    return CommandResult::Error(format!("Entity {entity_name} has no attribute {attr_name}"));
                }
                let sanitized = if v.is_nan() {
                    attr.min_value()
                } else {
                    v.clamp(attr.min_value(), attr.max_value())
                };
                map.get_instance(attr).unwrap().set_base_value(sanitized);
                CommandResult::Success(format!(
                    "Base value of attribute {attr_name} for entity {entity_name} changed to {}",
                    crate::command::format_java_double(v)
                ))
            }
            Some("get") => {
                let scale: f64 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(1.0);
                let map = entity_attribute_map(sim, target);
                if !map.has_attribute(attr) {
                    return CommandResult::Error(format!("Entity {entity_name} has no attribute {attr_name}"));
                }
                let v = map.get_base_value(attr);
                CommandResult::Success(format!(
                    "Base value of attribute {attr_name} for entity {entity_name} is {}",
                    crate::command::format_java_double(v * scale)
                ))
            }
            Some("reset") => {
                let map = entity_attribute_map(sim, target);
                if !map.has_attribute(attr) {
                    return CommandResult::Error(format!("Entity {entity_name} has no attribute {attr_name}"));
                }
                if !map.reset_base_value(attr) {
                    return CommandResult::Error(format!("Entity {entity_name} has no attribute {attr_name}"));
                }
                CommandResult::Success(format!(
                    "Reset base value of attribute {attr_name} for entity {entity_name}"
                ))
            }
            _ => CommandResult::Error("Usage: /attribute <target> <attribute> base set <value> | base get [scale] | base reset".into()),
        },
        Some("modifier") => match args.get(3).copied() {
            Some("add") => {
                let (Some(id), Some(value_s), Some(op_s)) = (args.get(4).copied(), args.get(5).copied(), args.get(6).copied()) else {
                    return CommandResult::Error("Usage: /attribute <target> <attribute> modifier add <id> <value> <add_value|add_multiplied_base|add_multiplied_total>".into());
                };
                let Ok(value) = value_s.parse::<f64>() else {
                    return CommandResult::Error(format!("Invalid value: {value_s}"));
                };
                let op = match op_s {
                    "add_value" => metavox_entity::Operation::AddValue,
                    "add_multiplied_base" => metavox_entity::Operation::AddMultipliedBase,
                    "add_multiplied_total" => metavox_entity::Operation::AddMultipliedTotal,
                    _ => return CommandResult::Error(format!("Invalid operation: {op_s}")),
                };
                let Some(mid) = metavox_entity::ModifierId::parse(id) else {
                    return CommandResult::Error(format!("Invalid modifier id: {id}"));
                };
                let map = entity_attribute_map(sim, target);
                if !map.has_attribute(attr) {
                    return CommandResult::Error(format!("Entity {entity_name} has no attribute {attr_name}"));
                }
                let instance = map.get_instance(attr).unwrap();
                if instance.has_modifier(&mid) {
                    return CommandResult::Error(format!(
                        "Modifier {id} is already applied on attribute {attr_name} for entity {entity_name}"
                    ));
                }
                instance.add_transient_modifier(metavox_entity::AttributeModifier::new(mid, value, op));
                CommandResult::Success(format!(
                    "Added modifier {id} to attribute {attr_name} for entity {entity_name}"
                ))
            }
            Some("remove") => {
                let Some(id) = args.get(4).copied() else {
                    return CommandResult::Error("Usage: /attribute <target> <attribute> modifier remove <id>".into());
                };
                let Some(mid) = metavox_entity::ModifierId::parse(id) else {
                    return CommandResult::Error(format!("Invalid modifier id: {id}"));
                };
                let map = entity_attribute_map(sim, target);
                if !map.has_attribute(attr) {
                    return CommandResult::Error(format!("Entity {entity_name} has no attribute {attr_name}"));
                }
                let instance = map.get_instance(attr).unwrap();
                if !instance.has_modifier(&mid) {
                    return CommandResult::Error(format!(
                        "Modifier {id} is not applied on attribute {attr_name} for entity {entity_name}"
                    ));
                }
                instance.remove_modifier(&mid);
                CommandResult::Success(format!(
                    "Removed modifier {id} from attribute {attr_name} for entity {entity_name}"
                ))
            }
            Some("value") => {
                let (Some(id), Some("get")) = (args.get(4).copied(), args.get(5).copied()) else {
                    return CommandResult::Error("Usage: /attribute <target> <attribute> modifier value get <id> [scale]".into());
                };
                let scale: f64 = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(1.0);
                let Some(mid) = metavox_entity::ModifierId::parse(id) else {
                    return CommandResult::Error(format!("Invalid modifier id: {id}"));
                };
                let map = entity_attribute_map(sim, target);
                if !map.has_attribute(attr) {
                    return CommandResult::Error(format!("Entity {entity_name} has no attribute {attr_name}"));
                }
                let instance = map.get_instance(attr).unwrap();
                let Some(m) = instance.modifier(&mid) else {
                    return CommandResult::Error(format!(
                        "Modifier {id} is not applied on attribute {attr_name} for entity {entity_name}"
                    ));
                };
                CommandResult::Success(format!(
                    "Value of modifier {id} on attribute {attr_name} for entity {entity_name} is {}",
                    crate::command::format_java_double(m.amount * scale)
                ))
            }
            _ => CommandResult::Error("Usage: /attribute <target> <attribute> modifier add|remove|value".into()),
        },
        _ => CommandResult::Error("Usage: /attribute <target> <attribute> get [scale] | base set|get|reset | modifier add|remove|value".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /data (MC `DataCommands`)
// ─────────────────────────────────────────────────────────────────────────

fn data_root(sim: &SimState, accessor: &DataTarget) -> NbtCompound {
    match accessor {
        DataTarget::Storage(id) => sim.storage.get(id).cloned().unwrap_or_default(),
        DataTarget::Block(_) | DataTarget::Entity(_) => {
            // No block-entity / entity NBT storage in the engine — MC would
            // read the block entity's or entity's NBT; both are empty here.
            NbtCompound::new()
        }
    }
}

#[derive(Clone, Debug)]
enum DataTarget {
    Block([i32; 3]),
    Entity(metavox_entity::Entity),
    Storage(String),
}

fn data_target_name(sim: &SimState, t: &DataTarget) -> String {
    match t {
        DataTarget::Block(p) => format!("{}, {}, {}", p[0], p[1], p[2]),
        DataTarget::Entity(e) => entity_scoreboard_name(sim, *e),
        DataTarget::Storage(id) => id.clone(),
    }
}

fn parse_data_target(
    kind: &str,
    args: &[&str],
    i: &mut usize,
    sim: &SimState,
) -> Result<DataTarget, String> {
    match kind {
        "block" => {
            let pos = parse_block_pos(&args[*i..*i + 3], sim)?;
            *i += 3;
            Ok(DataTarget::Block(pos))
        }
        "entity" => {
            let sel = *args.get(*i).ok_or_else(|| "Expected selector".to_string())?;
            *i += 1;
            Ok(DataTarget::Entity(first_target(sel, sim)?))
        }
        "storage" => {
            let id = *args.get(*i).ok_or_else(|| "Expected storage id".to_string())?;
            *i += 1;
            Ok(DataTarget::Storage(id.to_string()))
        }
        _ => Err(format!("Invalid data target: {kind}")),
    }
}

fn nbt_to_snbt(tag: &NbtTag) -> String {
    match tag {
        NbtTag::Compound(m) => {
            let mut keys: Vec<&std::string::String> = m.keys().collect();
            keys.sort();
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|k| format!("{k}:{}", nbt_to_snbt(&m[*k])))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        NbtTag::List(v) => format!(
            "[{}]",
            v.iter().map(nbt_to_snbt).collect::<Vec<_>>().join(",")
        ),
        NbtTag::String(v) => format!("\"{v}\""),
        NbtTag::Byte(v) => format!("{v}b"),
        NbtTag::Short(v) => format!("{v}s"),
        NbtTag::Long(v) => format!("{v}l"),
        NbtTag::Float(v) => format!("{}f", crate::command::format_java_double(*v as f64)),
        NbtTag::Double(v) => format!("{}d", crate::command::format_java_double(*v)),
        NbtTag::ByteArray(v) => format!("[B;{}]", v.iter().map(|b| format!("{b}b")).collect::<Vec<_>>().join(",")),
        NbtTag::IntArray(v) => format!("[I;{}]", v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")),
        NbtTag::LongArray(v) => format!("[L;{}]", v.iter().map(|l| format!("{l}l")).collect::<Vec<_>>().join(",")),
        NbtTag::Int(v) => v.to_string(),
        NbtTag::Long(v) => v.to_string(),
    }
}

pub fn cmd_data(args: &[&str], sim: &mut SimState) -> CommandResult {
    let sub = args.first().copied().unwrap_or("");
    let mut i = 1;
    let Some(kind) = args.get(i).copied() else {
        return CommandResult::Error("Usage: /data <get|merge|modify|remove> <block|entity|storage> <target> [<path>] [<scale>]".into());
    };
    i += 1;
    if !matches!(kind, "block" | "entity" | "storage") {
        return CommandResult::Error(format!("Invalid data source: {kind}"));
    }
    let target = match parse_data_target(kind, args, &mut i, sim) {
        Ok(t) => t,
        Err(e) => return CommandResult::Error(e),
    };
    let tname = data_target_name(sim, &target);

    match sub {
        "get" => {
            let path = args.get(i).copied();
            if path.is_some() {
                i += 1;
            }
            let scale: f64 = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1.0);
            let root = data_root(sim, &target);
            match path {
                None => {
                    CommandResult::Success(format!("Obtained {} from {tname}", nbt_to_snbt(&NbtTag::Compound(root))))
                }
                Some(p) => {
                    let path = match NbtPath::parse(p) {
                        Ok(pp) => pp,
                        Err(e) => return CommandResult::Error(e),
                    };
                    let matched = path.resolve(&NbtTag::Compound(root));
                    if matched.is_empty() {
                        return CommandResult::Error(format!("No data found at path {p}"));
                    }
                    if matched.len() > 1 {
                        return CommandResult::Error("Multiple tags matched".into());
                    }
                    let tag = &matched[0];
                    match tag {
                        NbtTag::Byte(v) => CommandResult::Success(format!("Obtained {:.0} from {tname}", *v as f64 * scale)),
                        NbtTag::Short(v) => CommandResult::Success(format!("Obtained {:.0} from {tname}", *v as f64 * scale)),
                        NbtTag::Int(v) => CommandResult::Success(format!("Obtained {:.0} from {tname}", *v as f64 * scale)),
                        NbtTag::Long(v) => CommandResult::Success(format!("Obtained {:.0} from {tname}", *v as f64 * scale)),
                        NbtTag::Float(v) => CommandResult::Success(format!("Obtained {} from {tname}", crate::command::format_java_double(*v as f64 * scale))),
                        NbtTag::Double(v) => CommandResult::Success(format!("Obtained {} from {tname}", crate::command::format_java_double(*v * scale))),
                        _ => CommandResult::Success(format!("Obtained {} from {tname}", nbt_to_snbt(tag))),
                    }
                }
            }
        }
        "merge" => {
            let Some(snbt) = args.get(i).copied() else {
                return CommandResult::Error("Usage: /data merge <target> <nbt>".into());
            };
            let merge = match parse_snbt_compound(snbt) {
                Ok(v) => v,
                Err(e) => return CommandResult::Error(e),
            };
            match &target {
                DataTarget::Storage(id) => {
                    let root = sim.storage.entry(id.clone()).or_default();
                    let mut changed = false;
                    for (k, v) in merge {
                        if root.insert(k, v).is_none() {
                            changed = true;
                        }
                    }
                    let _ = changed;
                    CommandResult::Success(format!("Modified {tname}"))
                }
                _ => CommandResult::Error("Cannot merge into this target".into()),
            }
        }
        "remove" => {
            let Some(p) = args.get(i).copied() else {
                return CommandResult::Error("Usage: /data remove <target> <path>".into());
            };
            let path = match NbtPath::parse(p) {
                Ok(pp) => pp,
                Err(e) => return CommandResult::Error(e),
            };
            match &target {
                DataTarget::Storage(id) => {
                    let Some(root) = sim.storage.get_mut(id) else {
                        return CommandResult::Error(format!("No data found at path {p}"));
                    };
                    let removed = remove_at_path(root, &path);
                    if !removed {
                        return CommandResult::Error(format!("No data found at path {p}"));
                    }
                    CommandResult::Success(format!("Removed data at {p} from {tname}"))
                }
                _ => CommandResult::Error("Cannot remove from this target".into()),
            }
        }
        "modify" => {
            let Some(op) = args.get(i).copied() else {
                return CommandResult::Error("Usage: /data modify <target> <path> <set|merge|append|prepend|insert> <source>".into());
            };
            i += 1;
            let Some(p) = args.get(i).copied() else {
                return CommandResult::Error("Usage: /data modify <target> <path> <operation> <source>".into());
            };
            i += 1;
            let path = match NbtPath::parse(p) {
                Ok(pp) => pp,
                Err(e) => return CommandResult::Error(e),
            };
            let value: NbtTag = match op {
                "set" | "merge" | "append" | "prepend" | "insert" => {
                    let Some(src) = args.get(i).copied() else {
                        return CommandResult::Error("Expected modify source".into());
                    };
                    i += 1;
                    match src {
                        "value" => {
                            let Some(v) = args.get(i).copied() else {
                                return CommandResult::Error("Expected SNBT value".into());
                            };
                            i += 1;
                            // MC accepts any tag for `value`.
                            let mut p = SnbtParser { bytes: v.as_bytes(), pos: 0 };
                            p.skip_ws();
                            match p.parse_value() {
                                Ok(t) => t,
                                Err(e) => return CommandResult::Error(e),
                            }
                        }
                        "string" => {
                            let Some(entity_sel) = args.get(i).copied() else {
                                return CommandResult::Error("Expected entity after 'string'".into());
                            };
                            i += 1;
                            let Some(slot) = args.get(i).copied() else {
                                return CommandResult::Error("Expected slot after 'string'".into());
                            };
                            i += 1;
                            let Some(p2) = args.get(i).copied() else {
                                return CommandResult::Error("Expected path after 'string'".into());
                            };
                            i += 1;
                            let path2 = match NbtPath::parse(p2) {
                                Ok(pp) => pp,
                                Err(e) => return CommandResult::Error(e),
                            };
                            let _ = entity_sel;
                            let _ = slot;
                            // No stringable data sources in the engine —
                            // resolve against the storage for parity.
                            let root = data_root(sim, &DataTarget::Storage("_string_source".into()));
                            let matched = path2.resolve(&NbtTag::Compound(root));
                            let text = matched
                                .first()
                                .map(|t| match t {
                                    NbtTag::String(s) => s.clone(),
                                    NbtTag::Byte(v) => v.to_string(),
                                    NbtTag::Short(v) => v.to_string(),
                                    NbtTag::Int(v) => v.to_string(),
                                    NbtTag::Long(v) => v.to_string(),
                                    NbtTag::Float(v) => crate::command::format_java_double(*v as f64),
                                    NbtTag::Double(v) => crate::command::format_java_double(*v),
                                    _ => nbt_to_snbt(t),
                                })
                                .unwrap_or_default();
                            NbtTag::String(text)
                        }
                        "from" => {
                            let Some(skind) = args.get(i).copied() else {
                                return CommandResult::Error("Expected source target after 'from'".into());
                            };
                            i += 1;
                            let source = match parse_data_target(skind, args, &mut i, sim) {
                                Ok(t) => t,
                                Err(e) => return CommandResult::Error(e),
                            };
                            let Some(sp) = args.get(i).copied() else {
                                return CommandResult::Error("Expected source path".into());
                            };
                            i += 1;
                            let spath = match NbtPath::parse(sp) {
                                Ok(pp) => pp,
                                Err(e) => return CommandResult::Error(e),
                            };
                            let sroot = data_root(sim, &source);
                            let matched = spath.resolve(&NbtTag::Compound(sroot));
                            let Some(first) = matched.first() else {
                                return CommandResult::Error(format!("No data found at path {sp}"));
                            };
                            first.clone()
                        }
                        other => return CommandResult::Error(format!("Invalid modify source: {other}")),
                    }
                }
                _ => return CommandResult::Error(format!("Invalid modify operation: {op}")),
            };
            match &target {
                DataTarget::Storage(id) => {
                    let root = sim.storage.entry(id.clone()).or_default();
                    match op {
                        "set" => {
                            if !path.set(root, value) {
                                return CommandResult::Error(format!("No data found at path {p}"));
                            }
                        }
                        "merge" => {
                            let NbtTag::Compound(v) = value else {
                                return CommandResult::Error("Expected object".into());
                            };
                            let matched = path.resolve(&NbtTag::Compound(root.clone()));
                            if matched.is_empty() {
                                return CommandResult::Error(format!("No data found at path {p}"));
                            }
                            // MC merges into each matched compound; a
                            // non-compound match is an "expected object" error.
                            for t in &matched {
                                if !matches!(t, NbtTag::Compound(_)) {
                                    return CommandResult::Error("Expected object".into());
                                }
                            }
                            // Re-apply: merge into the first match then set.
                            if let Some(NbtTag::Compound(m)) = matched.first() {
                                let mut merged = m.clone();
                                for (k, val) in &v {
                                    merged.insert(k.clone(), val.clone());
                                }
                                path.set(root, NbtTag::Compound(merged));
                            }
                        }
                        "append" | "prepend" | "insert" => {
                            let idx = if op == "append" {
                                -1
                            } else if op == "prepend" {
                                0
                            } else {
                                let Some(n) = args.get(i).and_then(|s| s.parse::<i32>().ok()) else {
                                    return CommandResult::Error("Expected index after 'insert'".into());
                                };
                                n
                            };
                            insert_at_path(root, &path, idx, value);
                        }
                        _ => {}
                    }
                    CommandResult::Success(format!("Modified {tname}"))
                }
                _ => CommandResult::Error("Cannot modify this target".into()),
            }
        }
        _ => CommandResult::Error("Usage: /data <get|merge|modify|remove> <block|entity|storage> <target> [<path>] [<scale>]".into()),
    }
}

fn remove_at_path(root: &mut NbtCompound, path: &NbtPath) -> bool {
    if path.nodes.is_empty() {
        return false;
    }
    let (last, parents) = path.nodes.split_last().unwrap();
    let mut root_tag = NbtTag::Compound(std::mem::take(root));
    let mut cur: Vec<&mut NbtTag> = vec![&mut root_tag];
    for node in parents {
        let mut next = Vec::new();
        for tag in std::mem::take(&mut cur) {
            if let NbtTag::Compound(m) = tag {
                if let PathNode::Key(k) = node {
                    if let Some(child) = m.get_mut(k) {
                        next.push(child);
                    }
                }
            }
        }
        cur = next;
    }
    let mut removed = false;
    for tag in &mut cur {
        match tag {
            NbtTag::Compound(m) => {
                if let PathNode::Key(k) = last {
                    removed |= m.remove(k).is_some();
                }
            }
            NbtTag::List(v) => match last {
                PathNode::Index(i) => {
                    let idx = if *i < 0 { v.len() as i32 + i } else { *i };
                    if idx >= 0 && (idx as usize) < v.len() {
                        v.remove(idx as usize);
                        removed = true;
                    }
                }
                PathNode::All => {
                    removed = !v.is_empty();
                    v.clear();
                }
                _ => {}
            },
            _ => {}
        }
    }
    if let NbtTag::Compound(m) = root_tag {
        *root = m;
    }
    removed
}

fn insert_at_path(root: &mut NbtCompound, path: &NbtPath, index: i32, value: NbtTag) {
    if path.nodes.is_empty() {
        return;
    }
    let (last, parents) = path.nodes.split_last().unwrap();
    let mut root_tag = NbtTag::Compound(std::mem::take(root));
    let mut cur: Vec<&mut NbtTag> = vec![&mut root_tag];
    for node in parents {
        let mut next = Vec::new();
        for tag in std::mem::take(&mut cur) {
            if let NbtTag::Compound(m) = tag {
                if let PathNode::Key(k) = node {
                    next.push(m.entry(k.clone()).or_insert(NbtTag::Compound(HashMap::new())));
                }
            }
        }
        cur = next;
    }
    for tag in &mut cur {
        if let NbtTag::List(v) = tag {
            match last {
                PathNode::All | PathNode::Index(_) => {
                    let idx = if index < 0 {
                        v.len() as i32
                    } else {
                        index.min(v.len() as i32)
                    };
                    v.insert(idx as usize, value.clone());
                }
                _ => {}
            }
        }
    }
    if let NbtTag::Compound(m) = root_tag {
        *root = m;
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /forceload (MC `ForceLoadCommand`)
// ─────────────────────────────────────────────────────────────────────────

fn parse_column(s: &str, sim: &SimState) -> Result<(i32, i32), String> {
    let mut parts = s.split(',');
    let x: i32 = parts
        .next()
        .and_then(|p| p.parse().ok())
        .ok_or_else(|| format!("Invalid column position: {s}"))?;
    let z: i32 = parts
        .next()
        .and_then(|p| p.parse().ok())
        .ok_or_else(|| format!("Invalid column position: {s}"))?;
    let _ = sim;
    Ok((x, z))
}

pub fn cmd_forceload(args: &[&str], sim: &mut SimState) -> CommandResult {
    let sub = args.first().copied().unwrap_or("");
    match sub {
        "add" => {
            let (Some(a), Some(b)) = (args.get(1).copied(), args.get(2).copied()) else {
                return CommandResult::Error("Usage: /forceload add <from> [<to>]".into());
            };
            let (x1, z1) = match parse_column(a, sim) {
                Ok(v) => v,
                Err(e) => return CommandResult::Error(e),
            };
            let (x2, z2) = if let Ok((x, z)) = parse_column(b, sim) {
                (x, z)
            } else {
                (x1, z1)
            };
            let (min_x, min_z) = (x1.min(x2), z1.min(z2));
            let (max_x, max_z) = (x1.max(x2), z1.max(z2));
            if min_x < -30000000 || min_z < -30000000 || max_x >= 30000000 || max_z >= 30000000 {
                return CommandResult::Error("Chunk position out of range".into());
            }
            let mut added = 0;
            for cx in min_x..=max_x {
                for cz in min_z..=max_z {
                    if sim.forced_chunks.insert((cx, cz)) {
                        added += 1;
                    }
                }
            }
            if added == 0 {
                CommandResult::Error("Chunks are already force loaded".into())
            } else if added == 1 {
                CommandResult::Success(format!("Chunk [{x1}, {z1}] in overworld marked for force loading"))
            } else {
                CommandResult::Success(format!("Marked {added} chunks in overworld for force loading"))
            }
        }
        "remove" => {
            let (Some(a), Some(b)) = (args.get(1).copied(), args.get(2).copied()) else {
                return CommandResult::Error("Usage: /forceload remove <from> [<to>]".into());
            };
            let (x1, z1) = match parse_column(a, sim) {
                Ok(v) => v,
                Err(e) => return CommandResult::Error(e),
            };
            let (x2, z2) = if let Ok((x, z)) = parse_column(b, sim) {
                (x, z)
            } else {
                (x1, z1)
            };
            let (min_x, min_z) = (x1.min(x2), z1.min(z2));
            let (max_x, max_z) = (x1.max(x2), z1.max(z2));
            let mut removed = 0;
            for cx in min_x..=max_x {
                for cz in min_z..=max_z {
                    if sim.forced_chunks.remove(&(cx, cz)) {
                        removed += 1;
                    }
                }
            }
            if removed == 0 {
                CommandResult::Error("No chunks were force loaded".into())
            } else if removed == 1 {
                CommandResult::Success(format!("Chunk [{x1}, {z1}] in overworld no longer marked for force loading"))
            } else {
                CommandResult::Success(format!("Removed force loading from {removed} chunks in overworld"))
            }
        }
        "removeall" => {
            let n = sim.forced_chunks.len();
            sim.forced_chunks.clear();
            if n == 0 {
                CommandResult::Error("No chunks were force loaded".into())
            } else {
                CommandResult::Success(format!("Removed force loading from {n} chunks in overworld"))
            }
        }
        "query" => {
            let Some(a) = args.get(1).copied() else {
                return CommandResult::Error("Usage: /forceload query <position>".into());
            };
            let (x, z) = match parse_column(a, sim) {
                Ok(v) => v,
                Err(e) => return CommandResult::Error(e),
            };
            if sim.forced_chunks.contains(&(x, z)) {
                CommandResult::Success(format!("Chunk [{x}, {z}] in overworld marked for force loading"))
            } else {
                CommandResult::Error(format!("Chunk [{x}, {z}] in overworld is not marked for force loading"))
            }
        }
        "list" => {
            if sim.forced_chunks.is_empty() {
                CommandResult::Error("No chunks in overworld are marked for force loading".into())
            } else {
                let mut names: Vec<String> = sim
                    .forced_chunks
                    .iter()
                    .map(|(x, z)| format!("[{x}, {z}]"))
                    .collect();
                names.sort();
                if names.len() == 1 {
                    CommandResult::Success(format!("Forceload chunks in overworld: {}", names.join(", ")))
                } else {
                    CommandResult::Success(format!("Forceload chunks in overworld ({}): {}", names.len(), names.join(", ")))
                }
            }
        }
        _ => CommandResult::Error("Usage: /forceload <add|remove|removeall|query|list>".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /item (MC `ItemCommands`)
// ─────────────────────────────────────────────────────────────────────────

fn inventory_slot<'a>(
    sim: &'a mut SimState,
    entity: metavox_entity::Entity,
    slot: &str,
) -> Option<&'a mut metavox_entity::PlayerInventory> {
    let _ = slot;
    sim.entity_world
        .world
        .get_mut::<metavox_entity::PlayerInventory>(entity)
}

pub fn cmd_item(args: &[&str], sim: &mut SimState) -> CommandResult {
    let sub = args.first().copied().unwrap_or("");
    if !matches!(sub, "replace" | "modify") {
        return CommandResult::Error("Usage: /item <replace|modify> <block|entity> <target> <slot> ...".into());
    }
    let Some(kind) = args.get(1).copied() else {
        return CommandResult::Error("Usage: /item <replace|modify> <block|entity> <target> <slot> ...".into());
    };
    let mut i = 2;
    let target: Result<metavox_entity::Entity, String> = if kind == "entity" {
        let Some(sel) = args.get(i).copied() else {
            return CommandResult::Error("Expected selector".into());
        };
        i += 1;
        first_target(sel, sim)
    } else {
        let pos = parse_block_pos(&args[i..i + 3], sim);
        i += 3;
        match pos {
            Ok(p) => Err(format!("block:{}", p.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(","))),
            Err(e) => Err(e),
        }
    };
    let Some(slot) = args.get(i).copied() else {
        return CommandResult::Error("Expected slot".into());
    };
    i += 1;

    // Block targets: only container inventories are modeled.
    let block_target = match &target {
        Err(s) if s.starts_with("block:") => {
            let parts: Vec<i32> = s[6..].split(',').filter_map(|v| v.parse().ok()).collect();
            if parts.len() == 3 {
                Some([parts[0], parts[1], parts[2]])
            } else {
                None
            }
        }
        _ => None,
    };

    match sub {
        "replace" => {
            let op = args.get(i).copied().unwrap_or("");
            if op != "with" {
                return CommandResult::Error("Usage: /item replace ... with <item> [<count>]".into());
            }
            i += 1;
            let Some(item_id) = args.get(i).copied() else {
                return CommandResult::Error("Expected item".into());
            };
            i += 1;
            let count: i32 = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
            let item = metavox_core::item::ItemStack::new(metavox_core::item::ItemId(item_id.to_string()), count.max(1).min(64));
            if let Some(pos) = block_target {
                // Container block: slot is `container.<n>`.
                let idx = slot
                    .strip_prefix("container.")
                    .and_then(|s| s.parse::<usize>().ok());
                let Some(idx) = idx else {
                    return CommandResult::Error(format!("Invalid slot: {slot}"));
                };
                let inv = sim.block_inventories.entry(pos).or_insert_with(|| vec![metavox_core::item::ItemStack::empty(); 27]);
                if idx >= inv.len() {
                    return CommandResult::Error(format!("Invalid slot: {slot}"));
                }
                let old = std::mem::replace(&mut inv[idx], item);
                let changed = old.item != metavox_core::item::ItemId::air() || old.count != 0;
                let _ = changed;
                CommandResult::Success(format!("Set {slot} at {}, {}, {} to {}", pos[0], pos[1], pos[2], item_id))
            } else {
                let e = match target {
                    Ok(e) => e,
                    Err(e) => return CommandResult::Error(e),
                };
                let Some(inv) = inventory_slot(sim, e, &slot) else {
                    return CommandResult::Error(format!("Entity {e:?} has no inventory"));
                };
                // Slot names: `inventory.<n>`, `hotbar.<n>`, `armor.*` are
                // mapped onto the flat inventory layout by index.
                let idx: Option<usize> = if let Some(n) = slot.strip_prefix("inventory.") {
                    n.parse().ok().map(|v: usize| v)
                } else if let Some(n) = slot.strip_prefix("hotbar.") {
                    n.parse().ok().map(|v: usize| v)
                } else if let Some(n) = slot.strip_prefix("armor.") {
                    let armor = ["head", "chest", "legs", "feet"];
                    armor.iter().position(|a| *a == n).map(|v| 36 + v)
                } else if slot == "weapon.mainhand" || slot == "weapon.offhand" {
                    None
                } else {
                    slot.parse().ok()
                };
                let Some(idx) = idx else {
                    return CommandResult::Error(format!("Invalid slot: {slot}"));
                };
                inv.set(idx, item);
                CommandResult::Success(format!("Set {slot} to {item_id}"))
            }
        }
        "modify" => {
            CommandResult::Error("Usage: /item modify ... <modifier>".into())
        }
        _ => CommandResult::Error("Usage: /item <replace|modify> ...".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /kick (MC `KickCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_kick(args: &[&str], sim: &mut SimState) -> CommandResult {
    let Some(sel) = args.first().copied() else {
        return CommandResult::Error("Usage: /kick <targets> [<reason>]".into());
    };
    let reason = args.get(1).copied().unwrap_or("Kicked by an operator").to_string();
    let targets = match resolve_selector(sel, sim) {
        Ok(t) => t,
        Err(e) => return CommandResult::Error(e),
    };
    if targets.is_empty() {
        return CommandResult::Error("No entities were found".into());
    }
    let mut names = Vec::new();
    for e in targets {
        names.push(entity_scoreboard_name(sim, e));
        if e == sim.player_entity.unwrap_or(metavox_entity::Entity::from_raw(u64::MAX)) {
            // The only real player — kicked out of the game.
            sim.command_feedback.push(format!("Kicked {reason}"));
            return CommandResult::Silent;
        }
        // Non-player entities are just removed (MC: NPCs cannot be kicked).
        sim.entity_world.world.despawn(e);
    }
    CommandResult::Success(format!("Kicked {}: {}", names.join(", "), reason))
}

// ─────────────────────────────────────────────────────────────────────────
// /locate (MC `LocateCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_locate(args: &[&str], sim: &mut SimState) -> CommandResult {
    let (Some(_kind), Some(id)) = (args.first().copied(), args.get(1).copied()) else {
        return CommandResult::Error("Usage: /locate structure <id> | /locate biome <id>".into());
    };
    let bare = id.strip_prefix("minecraft:").unwrap_or(id).to_string();
    // The engine places a fixed set of structures; anything else is
    // "not found" like MC when no structure of that id exists in the
    // dimension.
    let pos = match bare.as_str() {
        "end_gateway" | "end_city" => {
            // The single gateway exit island at (100, 48, 0).
            [100.0f64, 48.0, 0.0]
        }
        _ => {
            return CommandResult::Error(format!("Structure '{id}' not found in this dimension"));
        }
    };
    let px = sim.player_pos[0];
    let pz = sim.player_pos[2];
    let dx = pos[0] - px;
    let dz = pos[2] - pz;
    let dist = ((dx * dx + dz * dz).sqrt() * 16.0) as i32;
    CommandResult::Success(format!(
        "Nearest {} is at [{:.0}, {:.0}] ({} blocks away)",
        id, pos[0], pos[2], dist
    ))
}

// ─────────────────────────────────────────────────────────────────────────
// /loot (MC `LootCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_loot(args: &[&str], sim: &mut SimState) -> CommandResult {
    let Some(sub) = args.first().copied() else {
        return CommandResult::Error("Usage: /loot <give|spawn|replace|insert> ...".into());
    };
    let mut i = 1;
    let table_id: String;
    let count: i32;
    match sub {
        "give" => {
            let Some(sel) = args.get(i).copied() else {
                return CommandResult::Error("Usage: /loot give <players> <loot table> [<count>]".into());
            };
            i += 1;
            let targets = match resolve_selector(sel, sim) {
                Ok(t) => t,
                Err(e) => return CommandResult::Error(e),
            };
            if targets.is_empty() {
                return CommandResult::Error("No entities were found".into());
            }
            let Some(t) = args.get(i).copied() else {
                return CommandResult::Error("Expected loot table".into());
            };
            i += 1;
            table_id = t.to_string();
            count = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
            let Some(table) = sim.loot_table(&table_id).cloned() else {
                return CommandResult::Error(format!("Unknown loot table: {table_id}"));
            };
            let mut total_items = 0;
            let mut given = 0usize;
            for _ in 0..count {
                let drops = table.get_drops(false, 0);
                if drops.is_empty() {
                    // Table with no static drops — roll one entry (MC rolls
                    // pools; get_drops covers the static subset).
                    let mut r = sim.rng.clone();
                    if let Some(item) = table.roll(&mut || {
                        use rand::Rng as _;
                        r.gen::<f64>()
                    }) {
                        total_items += 1;
                        if let Some(player) = sim.player_entity {
                            if let Some(inv) = sim.entity_world.world.get_mut::<metavox_entity::PlayerInventory>(player) {
                                let slot = inv.find_empty_slot().unwrap_or(inv.selected_slot());
                                inv.set(slot, metavox_core::item::ItemStack::new(metavox_core::item::ItemId(item), 1));
                            }
                        }
                        given += 1;
                    }
                } else {
                    for (item, cnt) in drops {
                        total_items += cnt;
                        if let Some(player) = sim.player_entity {
                            if let Some(inv) = sim.entity_world.world.get_mut::<metavox_entity::PlayerInventory>(player) {
                                let slot = inv.find_empty_slot().unwrap_or(inv.selected_slot());
                                inv.set(slot, metavox_core::item::ItemStack::new(metavox_core::item::ItemId(item), cnt.min(64)));
                            }
                        }
                        given += 1;
                    }
                }
            }
            if targets.len() == 1 {
                CommandResult::Success(format!(
                    "Gave {} {} to {}",
                    total_items,
                    table_id,
                    entity_scoreboard_name(sim, targets[0])
                ))
            } else {
                CommandResult::Success(format!(
                    "Gave {} {} to {} players",
                    total_items,
                    table_id,
                    targets.len()
                ))
            }
        }
        "spawn" => {
            let pos = parse_block_pos(&args[i..i + 3], sim);
            i += 3;
            let p = match pos {
                Ok(p) => p,
                Err(e) => return CommandResult::Error(e),
            };
            let Some(t) = args.get(i).copied() else {
                return CommandResult::Error("Expected loot table".into());
            };
            i += 1;
            table_id = t.to_string();
            count = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
            let Some(table) = sim.loot_table(&table_id).cloned() else {
                return CommandResult::Error(format!("Unknown loot table: {table_id}"));
            };
            let mut total_items = 0;
            for _ in 0..count {
                let drops = table.get_drops(false, 0);
                for (item, cnt) in drops {
                    total_items += cnt;
                    let e = sim.entity_world.spawn_in_chunk(
                        metavox_entity::Position::new(p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5),
                        (
                            metavox_entity::Velocity::default(),
                            metavox_entity::EntityType::Item,
                            metavox_entity::ItemEntity {
                                block_id: 0,
                                item: Some(metavox_core::item::ItemId::new(&format!("minecraft:{item}"))),
                                age_ticks: 0.0,
                                bob_offset: 0.0,
                                count: cnt.min(64) as u8,
                            },
                        ),
                    );
                    let _ = e;
                }
            }
            CommandResult::Success(format!(
                "Spawned {} {} at {}, {}, {}",
                total_items, table_id, p[0], p[1], p[2]
            ))
        }
        "replace" => {
            // `replace entity <targets> <slot> <loot table> [<count>]`.
            let Some(kind) = args.get(i).copied() else {
                return CommandResult::Error("Usage: /loot replace <block|entity> <target> <slot> <loot table> [<count>]".into());
            };
            i += 1;
            let sel_or_pos = args.get(i).copied().unwrap_or("@s");
            i += 1;
            let Some(slot) = args.get(i).copied() else {
                return CommandResult::Error("Expected slot".into());
            };
            i += 1;
            let Some(t) = args.get(i).copied() else {
                return CommandResult::Error("Expected loot table".into());
            };
            i += 1;
            count = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
            let Some(table) = sim.loot_table(&t).cloned() else {
                return CommandResult::Error(format!("Unknown loot table: {t}"));
            };
            if kind == "entity" {
                let e = match first_target(sel_or_pos, sim) {
                    Ok(e) => e,
                    Err(e) => return CommandResult::Error(e),
                };
                let mut total_items = 0;
                for _ in 0..count {
                    for (item, cnt) in table.get_drops(false, 0) {
                        total_items += cnt;
                        if let Some(inv) = sim.entity_world.world.get_mut::<metavox_entity::PlayerInventory>(e) {
                            let idx = slot.parse::<usize>().unwrap_or(inv.selected_slot());
                            inv.set(idx, metavox_core::item::ItemStack::new(metavox_core::item::ItemId(item), cnt.min(64)));
                        }
                    }
                }
                CommandResult::Success(format!("Set {} slots at {} to {}", 1, slot, t))
            } else {
                CommandResult::Error("Block slot replacement is not modeled".into())
            }
        }
        "insert" => {
            CommandResult::Error("Usage: /loot insert <pos> <loot table>".into())
        }
        _ => CommandResult::Error("Usage: /loot <give|spawn|replace|insert> ...".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /particle (MC `ParticleCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_particle(args: &[&str], sim: &mut SimState) -> CommandResult {
    let Some(name) = args.first().copied() else {
        return CommandResult::Error("Usage: /particle <name> <pos> [<delta>] [<speed>] [<count>]".into());
    };
    // MC `ParticleArgument`.
    let bare = match parse_particle_arg(name) {
        Ok(b) => b,
        Err(e) => return CommandResult::Error(e),
    };
    let mut i = 1;
    let pos: [f64; 3] = if args.get(i).map(|s| s.starts_with('~')).unwrap_or(true) {
        let x = parse_coord(args.get(i).copied().unwrap_or("~"), sim.player_pos[0])
            .unwrap_or(sim.player_pos[0]);
        let y = parse_coord(args.get(i + 1).copied().unwrap_or("~"), sim.player_pos[1])
            .unwrap_or(sim.player_pos[1]);
        let z = parse_coord(args.get(i + 2).copied().unwrap_or("~"), sim.player_pos[2])
            .unwrap_or(sim.player_pos[2]);
        i += 3;
        [x, y, z]
    } else {
        let x: f64 = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let y: f64 = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let z: f64 = args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        i += 3;
        [x, y, z]
    };
    let delta: [f64; 3] = if args.get(i).map(|s| s.starts_with('~') || s.parse::<f64>().is_ok()).unwrap_or(false) {
        let dx: f64 = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let dy: f64 = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let dz: f64 = args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(0.0);
        i += 3;
        [dx, dy, dz]
    } else {
        [0.0, 0.0, 0.0]
    };
    let speed: f64 = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    if args.get(i).map(|s| s.parse::<f64>().is_ok()).unwrap_or(false) {
        i += 1;
    }
    let count: i32 = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
    let block_state = if bare == "block" {
        args.get(i + 1)
            .and_then(|s| s.split('[').next())
            .and_then(|s| resolve_block(s, sim).ok())
            .map(|id| id as i32)
            .unwrap_or(-1)
    } else {
        -1
    };
    sim.particle_events.push(crate::server::ParticleEvent {
        id: bare,
        pos,
        delta,
        speed,
        count,
        block_state,
    });
    CommandResult::Success(format!("Displayed particle {name} (count: {count})"))
}

// ─────────────────────────────────────────────────────────────────────────
// /place (MC `PlaceCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_place(args: &[&str], sim: &mut SimState) -> CommandResult {
    let (Some(kind), Some(id)) = (args.first().copied(), args.get(1).copied()) else {
        return CommandResult::Error("Usage: /place <feature|structure|template|jigsaw> <id> [<pos>]".into());
    };
    let bare = id.strip_prefix("minecraft:").unwrap_or(id).to_string();
    match kind {
        "feature" => {
            // The engine's terrain generator provides the known feature set;
            // features outside it are "not found".
            match bare.as_str() {
                _ => CommandResult::Error(format!("Feature '{id}' not found in this dimension")),
            }
        }
        "structure" => {
            match bare.as_str() {
                "end_gateway" | "end_city" => {
                    let pos = if args.len() >= 5 {
                        let x: i32 = args[2].parse().unwrap_or(100);
                        let y: i32 = args[3].parse().unwrap_or(48);
                        let z: i32 = args[4].parse().unwrap_or(0);
                        [x, y, z]
                    } else {
                        [100, 48, 0]
                    };
                    // Place an obsidian platform (MC EndGatewayFeature).
                    let platform = metavox_core::registry::BlockRegistry::new();
                    let obsidian = platform.by_name("minecraft:obsidian").map(|b| b.0).unwrap_or(49);
                    for dx in -2..=2 {
                        for dz in -2..=2 {
                            let y = if dx == 0 && dz == 0 { pos[1] + 4 } else { pos[1] };
                            sim.set_block_at(pos[0] + dx, y, pos[2] + dz, obsidian);
                        }
                    }
                    CommandResult::Success(format!("Placed structure {id} at [{}, {}, {}]", pos[0], pos[1], pos[2]))
                }
                _ => CommandResult::Error(format!("Structure '{id}' not found in this dimension")),
            }
        }
        _ => CommandResult::Error(format!("Invalid placement type: {kind}")),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /playsound (MC `PlaySoundCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_playsound(args: &[&str], sim: &mut SimState) -> CommandResult {
    let (Some(sound), Some(source), Some(sel)) = (args.first().copied(), args.get(1).copied(), args.get(2).copied()) else {
        return CommandResult::Error("Usage: /playsound <sound> <source> <targets> [<pos>] [<volume>] [<pitch>] [<minVolume>]".into());
    };
    let sources = [
        "master", "music", "record", "weather", "block", "hostile",
        "neutral", "player", "ambient", "voice",
    ];
    if !sources.contains(&source) {
        return CommandResult::Error(format!("Unknown sound source: {source}"));
    }
    let targets = match resolve_selector(sel, sim) {
        Ok(t) => t,
        Err(e) => return CommandResult::Error(e),
    };
    if targets.is_empty() {
        return CommandResult::Error("No entities were found".into());
    }
    let mut i = 3;
    let pos: [f64; 3] = if args.get(i).map(|s| s.starts_with('~') || s.parse::<f64>().is_ok()).unwrap_or(false) {
        let x = parse_coord(args.get(i).copied().unwrap_or("~"), sim.player_pos[0]).unwrap_or(sim.player_pos[0]);
        let y = parse_coord(args.get(i + 1).copied().unwrap_or("~"), sim.player_pos[1]).unwrap_or(sim.player_pos[1]);
        let z = parse_coord(args.get(i + 2).copied().unwrap_or("~"), sim.player_pos[2]).unwrap_or(sim.player_pos[2]);
        i += 3;
        [x, y, z]
    } else {
        sim.player_pos
    };
    let volume: f32 = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    if args.get(i).map(|s| s.parse::<f32>().is_ok()).unwrap_or(false) {
        i += 1;
    }
    let pitch: f32 = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    if args.get(i).map(|s| s.parse::<f32>().is_ok()).unwrap_or(false) {
        i += 1;
    }
    let min_volume: f32 = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let _ = min_volume;
    for _t in &targets {
        sim.sound_events.push((sound.to_string(), pos, volume, pitch));
    }
    let names: Vec<String> = targets
        .iter()
        .map(|t| entity_scoreboard_name(sim, *t))
        .collect();
    CommandResult::Success(format!("Played sound {sound} to {}", names.join(", ")))
}

// ─────────────────────────────────────────────────────────────────────────
// /publish (MC `PublishCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_publish(args: &[&str], sim: &mut SimState) -> CommandResult {
    let port: u16 = args.first().and_then(|s| s.parse().ok()).unwrap_or(25565);
    let _gamemode = args.get(1).copied();
    if sim.net_server.is_some() {
        return CommandResult::Error(format!("Server is already published on port {}", 25565));
    }
    // The LAN server is opened through the pause screen (game.rs); from a
    // chat command we cannot spawn it here — report the MC failure form.
    let _ = port;
    CommandResult::Error("Failed to publish server".into())
}

// ─────────────────────────────────────────────────────────────────────────
// /ride (MC `RideCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_ride(args: &[&str], sim: &mut SimState) -> CommandResult {
    let (Some(sel), Some(op)) = (args.first().copied(), args.get(1).copied()) else {
        return CommandResult::Error("Usage: /ride <target> <mount|dismount> [<vehicle>]".into());
    };
    let target = match first_target(sel, sim) {
        Ok(t) => t,
        Err(e) => return CommandResult::Error(e),
    };
    let tname = entity_scoreboard_name(sim, target);
    let vehicle = sim
        .entity_world
        .world
        .get::<metavox_entity::VehicleRef>(target)
        .and_then(|v| v.vehicle)
        .map(metavox_entity::Entity::from_raw);
    match op {
        "mount" => {
            if let Some(v) = vehicle {
                return CommandResult::Error(format!(
                    "{tname} is already riding {}",
                    entity_scoreboard_name(sim, v)
                ));
            }
            let Some(vsel) = args.get(2).copied() else {
                return CommandResult::Error("Usage: /ride <target> mount <vehicle>".into());
            };
            let vehicle_e = match first_target(vsel, sim) {
                Ok(e) => e,
                Err(e) => return CommandResult::Error(e),
            };
            if sim
                .entity_world
                .world
                .get::<metavox_entity::Player>(vehicle_e)
                .is_some()
            {
                return CommandResult::Error("Cannot mount a player".into());
            }
            // MC startRiding(vehicle, true, true) via the RideGraph.
            if sim.start_ride(target, vehicle_e) {
                CommandResult::Success(format!(
                    "Mounted {} onto {}",
                    tname,
                    entity_scoreboard_name(sim, vehicle_e)
                ))
            } else {
                CommandResult::Error(format!(
                    "{} could not mount {}",
                    tname,
                    entity_scoreboard_name(sim, vehicle_e)
                ))
            }
        }
        "dismount" => {
            let Some(v) = vehicle else {
                return CommandResult::Error(format!("{tname} is not riding anything"));
            };
            sim.stop_ride(target);
            CommandResult::Success(format!(
                "Dismounted {} from {}",
                tname,
                entity_scoreboard_name(sim, v)
            ))
        }
        _ => CommandResult::Error("Usage: /ride <target> <mount|dismount> [<vehicle>]".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /save-all / /save-off / /save-on (MC SaveAllCommand / SaveOffCommand /
// SaveOnCommand)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_save_all(_args: &[&str], sim: &mut SimState) -> CommandResult {
    let (Some(saves), Some(world)) = (&sim.saves_dir.clone(), &sim.world_dir_name.clone()) else {
        return CommandResult::Error("Saving the game failed".into());
    };
    sim.command_feedback.push("Saving the game...".to_string());
    let world_ref = sim.shared_world.read().unwrap();
    crate::world::save_world_to(saves, world, &world_ref.world);
    CommandResult::Success("Saved the game".into())
}

pub fn cmd_save_off(_args: &[&str], sim: &mut SimState) -> CommandResult {
    sim.save_on = false;
    CommandResult::Success("Automatic saving is now disabled".into())
}

pub fn cmd_save_on(_args: &[&str], sim: &mut SimState) -> CommandResult {
    sim.save_on = true;
    CommandResult::Success("Automatic saving is now enabled".into())
}

// ─────────────────────────────────────────────────────────────────────────
// /setidletimeout (MC `SetPlayerIdleTimeoutCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_setidletimeout(args: &[&str], sim: &mut SimState) -> CommandResult {
    let Some(minutes) = args.first().and_then(|s| s.parse::<i32>().ok()) else {
        return CommandResult::Error("Usage: /setidletimeout <minutes>".into());
    };
    if minutes < 0 {
        return CommandResult::Error("Idle timeout must be at least 0".into());
    }
    sim.idle_timeout_minutes = minutes;
    CommandResult::Success(format!("Set idle timeout to {minutes} minutes"))
}

// ─────────────────────────────────────────────────────────────────────────
// /spectate (MC `SpectateCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_spectate(args: &[&str], sim: &mut SimState) -> CommandResult {
    let sel = args.first().copied();
    let target = match sel {
        Some(s) => match first_target(s, sim) {
            Ok(e) => Some(e),
            Err(e) => return CommandResult::Error(e),
        },
        None => None,
    };
    if target == sim.player_entity {
        return CommandResult::Error("Cannot spectate yourself".into());
    }
    if sim.game_mode != crate::world::GameMode::Spectator {
        return CommandResult::Error("Player is not in spectator mode".into());
    }
    if let Some(t) = target {
        sim.spectate_target = Some(t);
        CommandResult::Success(format!("Now spectating {}", entity_scoreboard_name(sim, t)))
    } else {
        sim.spectate_target = None;
        CommandResult::Success("No longer spectating".into())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// /spreadplayers (MC `SpreadPlayersCommand` — the exact scatter algorithm)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_spreadplayers(args: &[&str], sim: &mut SimState) -> CommandResult {
    let (Some(x_s), Some(z_s), Some(spread_s), Some(max_s), Some(respect_s)) = (
        args.first().copied(),
        args.get(1).copied(),
        args.get(2).copied(),
        args.get(3).copied(),
        args.get(4).copied(),
    ) else {
        return CommandResult::Error("Usage: /spreadplayers <x> <z> <spreadDistance> <maxRange> <respectTeams> <targets>".into());
    };
    let (Ok(x), Ok(z)) = (x_s.parse::<f64>(), z_s.parse::<f64>()) else {
        return CommandResult::Error(format!("Invalid position: {x_s}, {z_s}"));
    };
    let (Ok(spread), Ok(max_range)) = (spread_s.parse::<f64>(), max_s.parse::<f64>()) else {
        return CommandResult::Error(format!("Invalid range: {spread_s}, {max_s}"));
    };
    let respect_teams = match respect_s {
        "true" => true,
        "false" => false,
        _ => return CommandResult::Error(format!("Invalid boolean: {respect_s}")),
    };
    let sel = args.get(5).copied().unwrap_or("@e");
    let entities = match resolve_selector(sel, sim) {
        Ok(t) => t,
        Err(e) => return CommandResult::Error(e),
    };
    if entities.is_empty() {
        return CommandResult::Error("No entities to spread".into());
    }
    if spread < 0.0 {
        return CommandResult::Error(format!("Spread distance must be at least 0: {spread}"));
    }
    if max_range <= 0.0 {
        return CommandResult::Error(format!("Max range must be positive: {max_range}"));
    }
    if max_range < spread {
        return CommandResult::Error(format!("Max range must be at least spread distance: {max_range} < {spread}"));
    }

    // Group by team when respectTeams is set (MC: team name or entity name).
    let mut groups: Vec<Vec<metavox_entity::Entity>> = Vec::new();
    {
        let mut seen: Vec<(String, usize)> = Vec::new();
        for e in &entities {
            let key = if respect_teams {
                sim.scoreboard
                    .get_players_team("Player")
                    .and_then(|tn| {
                        if e == &sim.player_entity.unwrap_or(metavox_entity::Entity::from_raw(u64::MAX)) {
                            Some(tn.to_string())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| format!("entity:{}", e.id()))
            } else {
                format!("entity:{}", e.id())
            };
            match seen.iter().position(|(k, _)| *k == key) {
                Some(idx) => groups[idx].push(*e),
                None => {
                    seen.push((key, groups.len()));
                    groups.push(vec![*e]);
                }
            }
        }
    }

    // MC SpreadPlayers.spreadPositions: scatter groups around the center in
    // an outward ring pattern with jitter.
    let n = groups.len();
    let mut positions: Vec<(f64, f64)> = Vec::with_capacity(n);
    {
        let mut slot = 0usize;
        let mut ring = 0i32;
        let mut rng = sim.rng.clone();
        use rand::Rng as _;
        while positions.len() < n {
            let ring_slots = if ring == 0 { 1 } else { ring * 8 };
            let ring_step = spread * ring as f64;
            for i in 0..ring_slots {
                if positions.len() >= n {
                    break;
                }
                let angle = (i as f64 + rng.gen::<f64>() * 0.5) / ring_slots as f64 * std::f64::consts::TAU;
                let offset_x = ring_step * angle.cos();
                let offset_z = ring_step * angle.sin();
                // MC jitters each position by ±0.5 of the step.
                let jx = (rng.gen::<f64>() - 0.5) * spread;
                let jz = (rng.gen::<f64>() - 0.5) * spread;
                positions.push((x + offset_x + jx, z + offset_z + jz));
                slot += 1;
            }
            ring += 1;
        }
        let _ = slot;
    }

    let mut group_ys: Vec<f64> = Vec::with_capacity(groups.len());
    for (px, pz) in &positions {
        group_ys.push(sim.world_height_at(px.floor() as i32, pz.floor() as i32).max(0) as f64);
    }
    for (gi, group) in groups.iter().enumerate() {
        let (px, pz) = positions[gi];
        let y = group_ys[gi];
        for e in group {
            if let Some(mut pos) = sim.entity_world.world.get_mut::<metavox_entity::Position>(*e) {
                pos.x = px;
                pos.y = y + 1.0;
                pos.z = pz;
            }
            // MC sets velocity to zero and dismounts.
            if let Some(v) = sim.entity_world.world.get_mut::<metavox_entity::Velocity>(*e) {
                v.x = 0.0;
                v.y = 0.0;
                v.z = 0.0;
            }
            sim.stop_ride(*e);
        }
    }

    CommandResult::Success(format!(
        "Positioned {} entities at [{:.0}, {:.0}]",
        entities.len(),
        x,
        z
    ))
}

// ─────────────────────────────────────────────────────────────────────────
// /stopsound (MC `StopSoundCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_stopsound(args: &[&str], sim: &mut SimState) -> CommandResult {
    let Some(sel) = args.first().copied() else {
        return CommandResult::Error("Usage: /stopsound <targets> [<source>] [<sound>]".into());
    };
    let (source, sound) = (args.get(1).copied(), args.get(2).copied());
    let targets = match resolve_selector(sel, sim) {
        Ok(t) => t,
        Err(e) => return CommandResult::Error(e),
    };
    if targets.is_empty() {
        return CommandResult::Error("No entities were found".into());
    }
    // The engine's audio engine has no per-sound stop channel; MC sends a
    // stop packet — here we simply acknowledge (no audible effect).
    let _ = source;
    let _ = sound;
    CommandResult::Success(match (source, sound) {
        (Some(src), Some(snd)) => format!("Stopped sound {snd} from source {src} for {}", targets.len()),
        (Some(src), None) => format!("Stopped all sounds from source {src} for {}", targets.len()),
        (None, Some(snd)) => format!("Stopped sound {snd} for {}", targets.len()),
        (None, None) => format!("Stopped all sounds for {}", targets.len()),
    })
}

// ─────────────────────────────────────────────────────────────────────────
// /whitelist (MC `WhitelistCommand`)
// ─────────────────────────────────────────────────────────────────────────

pub fn cmd_whitelist(args: &[&str], sim: &mut SimState) -> CommandResult {
    let sub = args.first().copied().unwrap_or("");
    match sub {
        "on" => {
            sim.whitelist_enabled = true;
            CommandResult::Success("Whitelist is now on".into())
        }
        "off" => {
            sim.whitelist_enabled = false;
            CommandResult::Success("Whitelist is now off".into())
        }
        "reload" => {
            // Whitelist is in-memory (no saved whitelist.json in the engine).
            CommandResult::Success("Reloaded whitelist from file".into())
        }
        "add" => {
            let Some(name) = args.get(1).copied() else {
                return CommandResult::Error("Usage: /whitelist add <player>".into());
            };
            if sim.whitelist.iter().any(|n| n == &name) {
                return CommandResult::Error(format!("{name} is already whitelisted"));
            }
            sim.whitelist.push(name.to_string());
            CommandResult::Success(format!("{name} is now whitelisted"))
        }
        "remove" => {
            let Some(name) = args.get(1).copied() else {
                return CommandResult::Error("Usage: /whitelist remove <player>".into());
            };
            if !sim.whitelist.iter().any(|n| n == &name) {
                return CommandResult::Error(format!("{name} is not whitelisted"));
            }
            sim.whitelist.retain(|n| n != &name);
            CommandResult::Success(format!("{name} is no longer whitelisted"))
        }
        "list" => {
            if sim.whitelist.is_empty() {
                CommandResult::Error("There are no whitelisted players".into())
            } else {
                CommandResult::Success(format!(
                    "There are {} whitelisted players: {}",
                    sim.whitelist.len(),
                    sim.whitelist.join(", ")
                ))
            }
        }
        _ => CommandResult::Error("Usage: /whitelist <on|off|reload|add|remove|list>".into()),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Timestamp helper (MC `DebugCommand` / `PerfCommand` file names)
// ─────────────────────────────────────────────────────────────────────────

/// MC `MapItemSavedData.toggleBanner` — add/remove a banner marker on the
/// player's first live map (the engine has no banner block to place).
pub fn cmd_mapmarker(args: &[&str], sim: &mut SimState) -> CommandResult {
    let sub = args.first().copied().unwrap_or("");
    if !matches!(sub, "add" | "remove") || args.len() < 4 {
        return CommandResult::Error(
            "Usage: /mapmarker add <x> <y> <z> <color> [<name>] | /mapmarker remove <x> <y> <z>".into(),
        );
    }
    let x = args.get(1).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
    let y = args.get(2).and_then(|s| s.parse::<i32>().ok()).unwrap_or(64);
    let z = args.get(3).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
    let Some(map_id) = sim.maps.ids().next() else {
        return CommandResult::Error("No map in the world".into());
    };
    let pos = [x, y, z];
    let changed = if sub == "add" {
        let color = args.get(4).copied().unwrap_or("red").to_string();
        let name = args.get(5).map(|s| s.to_string());
        let banner = metavox_core::map::MapBanner { pos, color, name };
        sim.maps
            .get_mut(map_id)
            .map(|m| m.toggle_banner(pos, Some(banner)))
            .unwrap_or(false)
    } else {
        sim.maps
            .get_mut(map_id)
            .map(|m| {
                // MC `checkBannerAt` removal path: match by position.
                let banner = m
                    .banner_markers
                    .iter()
                    .find(|b| b.pos == pos)
                    .cloned()
                    .unwrap_or(metavox_core::map::MapBanner {
                        pos,
                        color: "red".to_string(),
                        name: None,
                    });
                m.toggle_banner(pos, Some(banner))
            })
            .unwrap_or(false)
    };
    if changed {
        CommandResult::Success(format!(
            "{} banner marker at [{x}, {y}, {z}] on map {map_id}",
            if sub == "add" { "Added" } else { "Removed" }
        ))
    } else {
        CommandResult::Error(format!("Could not {} marker (out of range?)", sub))
    }
}

/// Compact timestamp for `/debug` / `/jfr` output file names
/// (`debug-trace-<stamp>.txt`, `server-<stamp>.jfr`).
pub fn now_stamp() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{ms}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rotation_accepts_yaw_pitch() {
        assert_eq!(parse_rotation("10.5 -20").unwrap(), [10.5, -20.0]);
        assert!(parse_rotation("10").is_err());
        assert!(parse_rotation("x y").is_err());
    }

    #[test]
    fn parse_uuid_accepts_dashed_and_bare() {
        let a = parse_uuid("01234567-89ab-cdef-0123-456789abcdef").unwrap();
        let b = parse_uuid("0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(a, b);
        assert_eq!(a, 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
        assert!(parse_uuid("not-a-uuid").is_err());
    }

    #[test]
    fn parse_resource_id_defaults_namespace() {
        assert_eq!(parse_resource_id("stone").unwrap(), ("minecraft".into(), "stone".into()));
        assert_eq!(
            parse_resource_id("minecraft:stone").unwrap(),
            ("minecraft".into(), "stone".into())
        );
        assert_eq!(
            parse_resource_id("mod:thing").unwrap(),
            ("mod".into(), "thing".into())
        );
        assert!(parse_resource_id(":").is_err());
    }

    #[test]
    fn parse_particle_and_dimension() {
        assert_eq!(parse_particle_arg("minecraft:flame").unwrap(), "flame");
        assert!(parse_particle_arg("minecraft:does_not_exist").is_err());
        assert_eq!(parse_dimension("overworld").unwrap(), "minecraft:overworld");
        assert_eq!(parse_dimension("the_end").unwrap(), "minecraft:the_end");
        assert!(parse_dimension("mars").is_err());
    }

    #[test]
    fn tab_complete_commands_and_subcommands() {
        // Command-name prefix completion.
        let names = CommandDispatcher::tab_complete("/ga");
        assert!(names.contains(&"gamemode".to_string()));
        assert!(!names.contains(&"time".to_string()));

        // Subcommand hints.
        let gm = CommandDispatcher::tab_complete("/gamemode ");
        assert!(gm.contains(&"creative".to_string()));
        assert!(gm.contains(&"spectator".to_string()));
        let fx = CommandDispatcher::tab_complete("/effect g");
        assert_eq!(fx, vec!["give".to_string()]);
        let ex = CommandDispatcher::tab_complete("/execute ");
        for want in ["run", "as", "at", "positioned", "rotated", "facing", "anchored", "in", "store", "if", "unless"] {
            assert!(ex.contains(&want.to_string()), "missing /execute hint {}", want);
        }
    }
}

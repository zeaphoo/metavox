//! Entity loot tables — mirrors MC `loot_table/entities/*.json` (1.21.11).
//!
//! The vanilla tables use `set_count` (uniform), `enchanted_count_increase`
//! (looting), `furnace_smelt` (on-fire → cooked) and conditions
//! (`killed_by_player`, `random_chance_with_enchanted_bonus`). These are
//! encoded directly as MC-accurate data below rather than parsed, but the
//! rolled results match the JSON tables.

use rand::Rng;

/// One droppable item stack range.
struct Drop {
    item: &'static str,
    /// Cooked variant when the mob died on fire (MC `furnace_smelt`).
    cooked: Option<&'static str>,
    min: i32,
    max: i32,
    /// Apply looting bonus (MC `enchanted_count_increase`).
    looting: bool,
    /// Only drops when killed by a player (MC `killed_by_player`).
    killed_by_player: bool,
    /// Base chance for this pool (MC `random_chance_with_enchanted_bonus`);
    /// `None` = always. Bonus adds 1% per looting level.
    chance: Option<f32>,
}

/// Roll the loot for a mob. Returns `(item_id, count)` stacks (count > 0).
///
/// `mob` is the entity name without namespace (e.g. `"zombie"`).
pub fn roll_entity_loot(
    mob: &str,
    killed_by_player: bool,
    on_fire: bool,
    looting: i32,
    rng: &mut impl Rng,
) -> Vec<(String, i32)> {
    let drops: &[Drop] = match mob {
        "zombie" => &[
            Drop { item: "minecraft:rotten_flesh", cooked: None, min: 0, max: 2, looting: true, killed_by_player: false, chance: None },
            Drop { item: "minecraft:iron_ingot", cooked: None, min: 1, max: 1, looting: false, killed_by_player: true, chance: Some(0.025) },
            Drop { item: "minecraft:carrot", cooked: None, min: 1, max: 1, looting: false, killed_by_player: true, chance: Some(0.025) },
            Drop { item: "minecraft:potato", cooked: None, min: 1, max: 1, looting: false, killed_by_player: true, chance: Some(0.025) },
        ],
        "skeleton" => &[
            Drop { item: "minecraft:arrow", cooked: None, min: 0, max: 2, looting: true, killed_by_player: false, chance: None },
            Drop { item: "minecraft:bone", cooked: None, min: 0, max: 2, looting: true, killed_by_player: false, chance: None },
        ],
        "creeper" => &[
            Drop { item: "minecraft:gunpowder", cooked: None, min: 0, max: 2, looting: true, killed_by_player: false, chance: None },
        ],
        "cow" => &[
            Drop { item: "minecraft:leather", cooked: None, min: 0, max: 2, looting: true, killed_by_player: false, chance: None },
            Drop { item: "minecraft:beef", cooked: Some("minecraft:cooked_beef"), min: 1, max: 3, looting: true, killed_by_player: false, chance: None },
        ],
        "pig" => &[
            Drop { item: "minecraft:porkchop", cooked: Some("minecraft:cooked_porkchop"), min: 1, max: 3, looting: true, killed_by_player: false, chance: None },
        ],
        "chicken" => &[
            Drop { item: "minecraft:feather", cooked: None, min: 0, max: 2, looting: true, killed_by_player: false, chance: None },
            Drop { item: "minecraft:chicken", cooked: Some("minecraft:cooked_chicken"), min: 1, max: 1, looting: true, killed_by_player: false, chance: None },
        ],
        "sheep" => &[
            Drop { item: "minecraft:mutton", cooked: Some("minecraft:cooked_mutton"), min: 1, max: 2, looting: true, killed_by_player: false, chance: None },
            Drop { item: "minecraft:white_wool", cooked: None, min: 1, max: 1, looting: false, killed_by_player: false, chance: None },
        ],
        "spider" => &[
            Drop { item: "minecraft:string", cooked: None, min: 0, max: 2, looting: true, killed_by_player: false, chance: None },
            Drop { item: "minecraft:spider_eye", cooked: None, min: 0, max: 1, looting: false, killed_by_player: true, chance: None },
        ],
        _ => return Vec::new(),
    };

    let mut out = Vec::new();
    for drop in drops {
        if drop.killed_by_player && !killed_by_player {
            continue;
        }
        // Rare-drop chance gate (MC random_chance_with_enchanted_bonus).
        if let Some(base) = drop.chance {
            let chance = base + 0.01 * looting as f32;
            if rng.gen::<f32>() >= chance {
                continue;
            }
        }
        let max = drop.max + if drop.looting { looting } else { 0 };
        if max < drop.min {
            continue;
        }
        let count = if max == drop.min {
            drop.min
        } else {
            rng.gen_range(drop.min..=max)
        };
        if count <= 0 {
            continue;
        }
        let item = if on_fire { drop.cooked.unwrap_or(drop.item) } else { drop.item };
        out.push((item.to_string(), count));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    #[test]
    fn cow_drops_leather_and_beef() {
        let mut rng = StdRng::seed_from_u64(1);
        let drops = roll_entity_loot("cow", true, false, 0, &mut rng);
        let items: Vec<&str> = drops.iter().map(|(i, _)| i.as_str()).collect();
        assert!(items.contains(&"minecraft:leather"));
        assert!(items.contains(&"minecraft:beef"));
    }

    #[test]
    fn cow_on_fire_drops_cooked_beef() {
        let mut rng = StdRng::seed_from_u64(2);
        let drops = roll_entity_loot("cow", true, true, 0, &mut rng);
        let items: Vec<&str> = drops.iter().map(|(i, _)| i.as_str()).collect();
        assert!(items.contains(&"minecraft:cooked_beef"));
        assert!(!items.contains(&"minecraft:beef"));
    }

    #[test]
    fn spider_eye_requires_player_kill() {
        let mut rng = StdRng::seed_from_u64(3);
        // Not killed by player: never drops spider eye.
        for _ in 0..50 {
            let drops = roll_entity_loot("spider", false, false, 0, &mut rng);
            assert!(!drops.iter().any(|(i, _)| i == "minecraft:spider_eye"));
        }
    }

    #[test]
    fn skeleton_drops_arrow_and_bone() {
        let mut rng = StdRng::seed_from_u64(4);
        let mut saw_arrow = false;
        let mut saw_bone = false;
        for _ in 0..100 {
            for (item, _) in roll_entity_loot("skeleton", true, false, 0, &mut rng) {
                if item == "minecraft:arrow" { saw_arrow = true; }
                if item == "minecraft:bone" { saw_bone = true; }
            }
        }
        assert!(saw_arrow && saw_bone);
    }

    #[test]
    fn unknown_mob_drops_nothing() {
        let mut rng = StdRng::seed_from_u64(5);
        assert!(roll_entity_loot("player", true, false, 0, &mut rng).is_empty());
    }
}

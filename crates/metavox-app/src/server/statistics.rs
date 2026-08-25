//! Statistics — 1:1 with MC `net/minecraft/stats/` (Stats.java, StatType,
//! StatFormatter, ServerStatsCounter) for 1.21.11.
//!
//! Nine stat types: `mined` (block ids), `crafted` / `used` / `broken` /
//! `picked_up` / `dropped` (item ids), `killed` / `killed_by` (entity type
//! ids), and `custom` (the CUSTOM_STAT registry from `Stats.java`, all 77
//! entries in static-init order with their formatters).

use std::collections::HashMap;

/// MC `StatFormatter` — how a stat value renders in the Stats screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StatFormatter {
    /// `NumberFormat.getIntegerInstance(Locale.US)` — grouped integer.
    Default,
    /// `DECIMAL_FORMAT.format(v * 0.1D)` — tenths as fixed 2-decimals.
    DivideByTen,
    /// cm → km/m/cm (`DISTANCE`).
    Distance,
    /// ticks → y/d/h/min/s (`TIME`).
    Time,
}

/// `DecimalFormat("########0.00", Locale.ROOT)` — at least one integer
/// digit, exactly two decimals, half-even rounding.
fn decimal_format(v: f64) -> String {
    format!("{:.2}", v)
}

/// Java `Double.toString`-style rendering (`"" + d0 + " s"` in StatFormatter
/// keeps the `.0` suffix for integral seconds).
fn java_double(v: f64) -> String {
    if v == v.trunc() {
        format!("{:.1}", v)
    } else {
        format!("{}", v)
    }
}

/// `NumberFormat.getIntegerInstance(Locale.US)` — thousands separators.
fn grouped_integer(v: i32) -> String {
    let neg = v < 0;
    let digits = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if neg {
        format!("-{}", out)
    } else {
        out
    }
}

/// MC `StatFormatter.DEFAULT`.
fn format_default(v: i32) -> String {
    grouped_integer(v)
}

/// MC `StatFormatter.DIVIDE_BY_TEN`.
fn format_divide_by_ten(v: i32) -> String {
    decimal_format(v as f64 * 0.1)
}

/// MC `StatFormatter.DISTANCE`.
fn format_distance(v: i32) -> String {
    let d0 = v as f64 / 100.0;
    let d1 = d0 / 1000.0;
    if d1 > 0.5 {
        format!("{} km", decimal_format(d1))
    } else if d0 > 0.5 {
        format!("{} m", decimal_format(d0))
    } else {
        format!("{} cm", v)
    }
}

/// MC `StatFormatter.TIME`.
fn format_time(v: i32) -> String {
    let d0 = v as f64 / 20.0;
    let d1 = d0 / 60.0;
    let d2 = d1 / 60.0;
    let d3 = d2 / 24.0;
    let d4 = d3 / 365.0;
    if d4 > 0.5 {
        format!("{} y", decimal_format(d4))
    } else if d3 > 0.5 {
        format!("{} d", decimal_format(d3))
    } else if d2 > 0.5 {
        format!("{} h", decimal_format(d2))
    } else if d1 > 0.5 {
        format!("{} min", decimal_format(d1))
    } else {
        format!("{} s", java_double(d0))
    }
}

impl StatFormatter {
    pub fn format(self, v: i32) -> String {
        match self {
            StatFormatter::Default => format_default(v),
            StatFormatter::DivideByTen => format_divide_by_ten(v),
            StatFormatter::Distance => format_distance(v),
            StatFormatter::Time => format_time(v),
        }
    }
}

/// The CUSTOM_STAT registry (Stats.java static init order, 1.21.11) — id +
/// formatter. All 77 entries; the Stats screen lists every one.
pub static CUSTOM_STATS: &[(StatFormatter, &str)] = &[
    (StatFormatter::Default, "leave_game"),
    (StatFormatter::Time, "play_time"),
    (StatFormatter::Time, "total_world_time"),
    (StatFormatter::Time, "time_since_death"),
    (StatFormatter::Time, "time_since_rest"),
    (StatFormatter::Time, "sneak_time"),
    (StatFormatter::Distance, "walk_one_cm"),
    (StatFormatter::Distance, "crouch_one_cm"),
    (StatFormatter::Distance, "sprint_one_cm"),
    (StatFormatter::Distance, "walk_on_water_one_cm"),
    (StatFormatter::Distance, "fall_one_cm"),
    (StatFormatter::Distance, "climb_one_cm"),
    (StatFormatter::Distance, "fly_one_cm"),
    (StatFormatter::Distance, "walk_under_water_one_cm"),
    (StatFormatter::Distance, "minecart_one_cm"),
    (StatFormatter::Distance, "boat_one_cm"),
    (StatFormatter::Distance, "pig_one_cm"),
    (StatFormatter::Distance, "happy_ghast_one_cm"),
    (StatFormatter::Distance, "horse_one_cm"),
    (StatFormatter::Distance, "aviate_one_cm"),
    (StatFormatter::Distance, "swim_one_cm"),
    (StatFormatter::Distance, "strider_one_cm"),
    (StatFormatter::Distance, "nautilus_one_cm"),
    (StatFormatter::Default, "jump"),
    (StatFormatter::Default, "drop"),
    (StatFormatter::DivideByTen, "damage_dealt"),
    (StatFormatter::DivideByTen, "damage_dealt_absorbed"),
    (StatFormatter::DivideByTen, "damage_dealt_resisted"),
    (StatFormatter::DivideByTen, "damage_taken"),
    (StatFormatter::DivideByTen, "damage_blocked_by_shield"),
    (StatFormatter::DivideByTen, "damage_absorbed"),
    (StatFormatter::DivideByTen, "damage_resisted"),
    (StatFormatter::Default, "deaths"),
    (StatFormatter::Default, "mob_kills"),
    (StatFormatter::Default, "animals_bred"),
    (StatFormatter::Default, "player_kills"),
    (StatFormatter::Default, "fish_caught"),
    (StatFormatter::Default, "talked_to_villager"),
    (StatFormatter::Default, "traded_with_villager"),
    (StatFormatter::Default, "eat_cake_slice"),
    (StatFormatter::Default, "fill_cauldron"),
    (StatFormatter::Default, "use_cauldron"),
    (StatFormatter::Default, "clean_armor"),
    (StatFormatter::Default, "clean_banner"),
    (StatFormatter::Default, "clean_shulker_box"),
    (StatFormatter::Default, "interact_with_brewingstand"),
    (StatFormatter::Default, "interact_with_beacon"),
    (StatFormatter::Default, "inspect_dropper"),
    (StatFormatter::Default, "inspect_hopper"),
    (StatFormatter::Default, "inspect_dispenser"),
    (StatFormatter::Default, "play_noteblock"),
    (StatFormatter::Default, "tune_noteblock"),
    (StatFormatter::Default, "pot_flower"),
    (StatFormatter::Default, "trigger_trapped_chest"),
    (StatFormatter::Default, "open_enderchest"),
    (StatFormatter::Default, "enchant_item"),
    (StatFormatter::Default, "play_record"),
    (StatFormatter::Default, "interact_with_furnace"),
    (StatFormatter::Default, "interact_with_crafting_table"),
    (StatFormatter::Default, "open_chest"),
    (StatFormatter::Default, "sleep_in_bed"),
    (StatFormatter::Default, "open_shulker_box"),
    (StatFormatter::Default, "open_barrel"),
    (StatFormatter::Default, "interact_with_blast_furnace"),
    (StatFormatter::Default, "interact_with_smoker"),
    (StatFormatter::Default, "interact_with_lectern"),
    (StatFormatter::Default, "interact_with_campfire"),
    (StatFormatter::Default, "interact_with_cartography_table"),
    (StatFormatter::Default, "interact_with_loom"),
    (StatFormatter::Default, "interact_with_stonecutter"),
    (StatFormatter::Default, "bell_ring"),
    (StatFormatter::Default, "raid_trigger"),
    (StatFormatter::Default, "raid_win"),
    (StatFormatter::Default, "interact_with_anvil"),
    (StatFormatter::Default, "interact_with_grindstone"),
    (StatFormatter::Default, "target_hit"),
    (StatFormatter::Default, "interact_with_smithing_table"),
];

/// The stat type registry names (MC `BuiltInRegistries.STAT_TYPE`).
pub const STAT_TYPES: [&str; 9] = [
    "mined", "crafted", "used", "broken", "picked_up", "dropped", "killed", "killed_by", "custom",
];

/// MC `ServerStatsCounter` — one value map per stat type.
pub struct StatsCounter {
    pub mined: HashMap<String, i32>,
    pub crafted: HashMap<String, i32>,
    pub used: HashMap<String, i32>,
    pub broken: HashMap<String, i32>,
    pub picked_up: HashMap<String, i32>,
    pub dropped: HashMap<String, i32>,
    pub killed: HashMap<String, i32>,
    pub killed_by: HashMap<String, i32>,
    pub custom: HashMap<String, i32>,
}

impl Default for StatsCounter {
    fn default() -> Self {
        Self::new()
    }
}

impl StatsCounter {
    pub fn new() -> Self {
        StatsCounter {
            mined: HashMap::new(),
            crafted: HashMap::new(),
            used: HashMap::new(),
            broken: HashMap::new(),
            picked_up: HashMap::new(),
            dropped: HashMap::new(),
            killed: HashMap::new(),
            killed_by: HashMap::new(),
            custom: HashMap::new(),
        }
    }

    /// MC `StatsCounter.increment(player, stat, i)`.
    pub fn award(&mut self, ty: &str, id: &str, amount: i32) {
        let map = self.map_mut(ty);
        if let Some(v) = map.get_mut(id) {
            *v = v.saturating_add(amount);
        } else {
            map.insert(id.to_string(), amount);
        }
    }

    /// MC `StatsCounter.getValue(stat)`.
    pub fn get(&self, ty: &str, id: &str) -> i32 {
        self.map(ty).get(id).copied().unwrap_or(0)
    }

    /// MC `StatsCounter.resetStat` / `reset(stat)` — set to 0.
    pub fn reset(&mut self, ty: &str, id: &str) {
        if let Some(v) = self.map_mut(ty).get_mut(id) {
            *v = 0;
        }
    }

    fn map(&self, ty: &str) -> &HashMap<String, i32> {
        match ty {
            "mined" => &self.mined,
            "crafted" => &self.crafted,
            "used" => &self.used,
            "broken" => &self.broken,
            "picked_up" => &self.picked_up,
            "dropped" => &self.dropped,
            "killed" => &self.killed,
            "killed_by" => &self.killed_by,
            _ => &self.custom,
        }
    }

    fn map_mut(&mut self, ty: &str) -> &mut HashMap<String, i32> {
        match ty {
            "mined" => &mut self.mined,
            "crafted" => &mut self.crafted,
            "used" => &mut self.used,
            "broken" => &mut self.broken,
            "picked_up" => &mut self.picked_up,
            "dropped" => &mut self.dropped,
            "killed" => &mut self.killed,
            "killed_by" => &mut self.killed_by,
            _ => &mut self.custom,
        }
    }

    /// The formatter registered for a custom stat id (MC
    /// `BuiltInRegistries.CUSTOM_STAT` entry's formatter).
    pub fn custom_formatter(id: &str) -> StatFormatter {
        CUSTOM_STATS
            .iter()
            .find(|(_, name)| *name == id)
            .map(|(f, _)| *f)
            .unwrap_or(StatFormatter::Default)
    }

    /// MC `StatFormatter.format(value)` for a stat.
    pub fn format(&self, ty: &str, id: &str) -> String {
        let v = self.get(ty, id);
        if ty == "custom" {
            Self::custom_formatter(id).format(v)
        } else {
            format_default(v)
        }
    }

    /// All tracked values as (type, id, value), sorted for the snapshot.
    pub fn snapshot(&self) -> Vec<(String, String, i32)> {
        let mut out: Vec<(String, String, i32)> = Vec::new();
        for ty in STAT_TYPES {
            for (id, v) in self.map(ty) {
                out.push((ty.to_string(), id.clone(), *v));
            }
        }
        out.sort();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_registry_matches_stats_java() {
        // Stats.java registers 77 custom stats (lines 23-99).
        assert_eq!(CUSTOM_STATS.len(), 77);
        assert_eq!(CUSTOM_STATS[0].1, "leave_game");
        assert_eq!(CUSTOM_STATS[76].1, "interact_with_smithing_table");
        assert_eq!(CUSTOM_STATS[1].0, StatFormatter::Time);
        assert_eq!(CUSTOM_STATS[25].0, StatFormatter::DivideByTen);
        assert_eq!(CUSTOM_STATS[6].0, StatFormatter::Distance);
    }

    #[test]
    fn formatter_matches_stat_formatter_java() {
        assert_eq!(format_default(1234), "1,234");
        assert_eq!(format_default(0), "0");
        assert_eq!(format_divide_by_ten(15), "1.50");
        assert_eq!(format_divide_by_ten(150), "15.00");
        assert_eq!(format_distance(100), "1.00 m");
        assert_eq!(format_distance(100000), "1.00 km");
        assert_eq!(format_distance(49), "49 cm");
        assert_eq!(format_distance(60), "0.60 m");
        assert_eq!(format_time(20), "1.0 s");
        assert_eq!(format_time(30), "1.5 s");
        assert_eq!(format_time(1200), "1.00 min");
        assert_eq!(format_time(72000), "1.00 h");
        assert_eq!(format_time(1728000), "1.00 d");
        assert_eq!(format_time(630720000), "1.00 y");
    }

    #[test]
    fn award_get_reset() {
        let mut s = StatsCounter::new();
        s.award("custom", "jump", 5);
        s.award("custom", "jump", 2);
        s.award("mined", "minecraft:stone", 3);
        assert_eq!(s.get("custom", "jump"), 7);
        assert_eq!(s.get("mined", "minecraft:stone"), 3);
        assert_eq!(s.get("custom", "deaths"), 0);
        s.reset("custom", "jump");
        assert_eq!(s.get("custom", "jump"), 0);
        assert_eq!(s.format("custom", "jump"), "0");
    }
}

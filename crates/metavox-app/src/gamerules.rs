//! MC's `GameRules` (1.21.11 names) — subset relevant to the integrated
//! server.

pub struct GameRules {
    /// MC `GameRules.SPAWN_MOBS` ("spawn_mobs").
    pub spawn_mobs: bool,
    /// MC `GameRules.SPAWN_MONSTERS` ("spawn_monsters") — gates MONSTER
    /// natural spawning and the custom spawner flag
    /// (`ServerLevel.isSpawningMonsters`).
    pub spawn_monsters: bool,
    pub do_daylight_cycle: bool,
    pub do_weather_cycle: bool,
    pub natural_regeneration: bool,
    pub random_tick_speed: u32,
    pub keep_inventory: bool,
    pub mob_griefing: bool,
    /// MC `GameRules.SPAWN_PATROLS` ("spawn_patrols").
    pub spawn_patrols: bool,
    /// MC `GameRules.SPAWN_PHANTOMS` ("spawn_phantoms").
    pub spawn_phantoms: bool,
    /// MC `GameRules.SPAWN_WANDERING_TRADERS` ("spawn_wandering_traders").
    pub spawn_wandering_traders: bool,
    /// MC `GameRules.RAIDS` ("raids") — gates raid creation and keeps raids
    /// ticking (`Raids.tick`: `!RAIDS → raid.stop()`).
    pub raids: bool,
    /// MC `FIRE_SPREAD_RADIUS_AROUND_PLAYER` (default 128, minimum -1).
    /// -1 = fire may spread anywhere; otherwise fire only spreads within this
    /// radius of a non-spectator player (`ServerLevel.canSpreadFireAround`).
    pub fire_spread_radius_around_player: i32,
    /// MC `MAX_SNOW_ACCUMULATION_HEIGHT` (default 8, 0 = no snow layers).
    /// `ServerLevel.tickPrecipitation` snow accumulation limit.
    pub max_snow_accumulation_height: i32,
    /// MC `PLAYERS_SLEEPING_PERCENTAGE` (default 100, min 0) — percentage of
    /// players that must be sleeping for the night to skip
    /// (`SleepStatus.areEnoughSleeping`).
    pub players_sleeping_percentage: i32,
    /// MC `ADVANCE_TIME` (default true) — advances the day time when enough
    /// players sleep (`ServerLevel.advanceTime`).
    pub advance_time: bool,
    /// MC `ADVANCE_WEATHER` (default true) — clears weather when enough
    /// players sleep (`ServerLevel.advanceWeather`).
    pub advance_weather: bool,
}

impl Default for GameRules {
    fn default() -> Self {
        Self {
            spawn_mobs: true,
            spawn_monsters: true,
            do_daylight_cycle: true,
            do_weather_cycle: true,
            natural_regeneration: true,
            random_tick_speed: 3,
            keep_inventory: false,
            mob_griefing: true,
            spawn_patrols: true,
            spawn_phantoms: true,
            spawn_wandering_traders: true,
            raids: true,
            fire_spread_radius_around_player: 128,
            max_snow_accumulation_height: 8,
            players_sleeping_percentage: 100,
            advance_time: true,
            advance_weather: true,
        }
    }
}

impl GameRules {
    pub fn get(&self, name: &str) -> Option<String> {
        match name {
            "spawnMobs" => Some(self.spawn_mobs.to_string()),
            "spawnMonsters" => Some(self.spawn_monsters.to_string()),
            "doDaylightCycle" => Some(self.do_daylight_cycle.to_string()),
            "doWeatherCycle" => Some(self.do_weather_cycle.to_string()),
            "naturalRegeneration" => Some(self.natural_regeneration.to_string()),
            "randomTickSpeed" => Some(self.random_tick_speed.to_string()),
            "keepInventory" => Some(self.keep_inventory.to_string()),
            "mobGriefing" => Some(self.mob_griefing.to_string()),
            "spawnPatrols" => Some(self.spawn_patrols.to_string()),
            "spawnPhantoms" => Some(self.spawn_phantoms.to_string()),
            "spawnWanderingTraders" => Some(self.spawn_wandering_traders.to_string()),
            "raids" => Some(self.raids.to_string()),
            "fireSpreadRadiusAroundPlayer" => Some(self.fire_spread_radius_around_player.to_string()),
            "maxSnowAccumulationHeight" => Some(self.max_snow_accumulation_height.to_string()),
            "playersSleepingPercentage" => Some(self.players_sleeping_percentage.to_string()),
            "advanceTime" => Some(self.advance_time.to_string()),
            "advanceWeather" => Some(self.advance_weather.to_string()),
            _ => None,
        }
    }

    pub fn set(&mut self, name: &str, value: &str) -> bool {
        match name {
            "spawnMobs" => { self.spawn_mobs = parse_bool(value); true }
            "spawnMonsters" => { self.spawn_monsters = parse_bool(value); true }
            "doDaylightCycle" => { self.do_daylight_cycle = parse_bool(value); true }
            "doWeatherCycle" => { self.do_weather_cycle = parse_bool(value); true }
            "naturalRegeneration" => { self.natural_regeneration = parse_bool(value); true }
            "randomTickSpeed" => {
                if let Ok(v) = value.parse::<u32>() { self.random_tick_speed = v; true } else { false }
            }
            "keepInventory" => { self.keep_inventory = parse_bool(value); true }
            "mobGriefing" => { self.mob_griefing = parse_bool(value); true }
            "spawnPatrols" => { self.spawn_patrols = parse_bool(value); true }
            "spawnPhantoms" => { self.spawn_phantoms = parse_bool(value); true }
            "spawnWanderingTraders" => { self.spawn_wandering_traders = parse_bool(value); true }
            "raids" => { self.raids = parse_bool(value); true }
            "fireSpreadRadiusAroundPlayer" => {
                if let Ok(v) = value.parse::<i32>() {
                    if v >= -1 { self.fire_spread_radius_around_player = v; true } else { false }
                } else { false }
            }
            "maxSnowAccumulationHeight" => {
                if let Ok(v) = value.parse::<i32>() { self.max_snow_accumulation_height = v; true } else { false }
            }
            "playersSleepingPercentage" => {
                if let Ok(v) = value.parse::<i32>() {
                    if v >= 0 { self.players_sleeping_percentage = v; true } else { false }
                } else { false }
            }
            "advanceTime" => { self.advance_time = parse_bool(value); true }
            "advanceWeather" => { self.advance_weather = parse_bool(value); true }
            _ => false,
        }
    }

    pub fn list(&self) -> Vec<(&'static str, String)> {
        vec![
            ("spawnMobs", self.spawn_mobs.to_string()),
            ("spawnMonsters", self.spawn_monsters.to_string()),
            ("doDaylightCycle", self.do_daylight_cycle.to_string()),
            ("doWeatherCycle", self.do_weather_cycle.to_string()),
            ("naturalRegeneration", self.natural_regeneration.to_string()),
            ("randomTickSpeed", self.random_tick_speed.to_string()),
            ("keepInventory", self.keep_inventory.to_string()),
            ("mobGriefing", self.mob_griefing.to_string()),
            ("spawnPatrols", self.spawn_patrols.to_string()),
            ("spawnPhantoms", self.spawn_phantoms.to_string()),
            ("spawnWanderingTraders", self.spawn_wandering_traders.to_string()),
            ("raids", self.raids.to_string()),
            ("fireSpreadRadiusAroundPlayer", self.fire_spread_radius_around_player.to_string()),
            ("maxSnowAccumulationHeight", self.max_snow_accumulation_height.to_string()),
            ("playersSleepingPercentage", self.players_sleeping_percentage.to_string()),
            ("advanceTime", self.advance_time.to_string()),
            ("advanceWeather", self.advance_weather.to_string()),
        ]
    }
}

fn parse_bool(s: &str) -> bool {
    matches!(s, "true" | "1" | "yes")
}

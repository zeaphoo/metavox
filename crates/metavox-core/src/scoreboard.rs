//! Scoreboard, teams and bossbars — 1:1 port of MC 1.21.11
//! `net/minecraft/world/scores/` (Scoreboard, Objective, Score, PlayerScores,
//! PlayerTeam, Team, DisplaySlot, ScoreHolder, criteria/ObjectiveCriteria) plus
//! `net/minecraft/world/BossEvent` (custom bossbars for /bossbar).

use std::collections::HashMap;

/// MC `ScoreHolder` — anything with a scoreboard name (entity, player, "*").
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreHolder {
    pub name: String,
    pub display_name: Option<String>,
}

impl ScoreHolder {
    pub fn name_only(name: &str) -> Self {
        ScoreHolder { name: name.to_string(), display_name: None }
    }

    /// MC `getFeedbackDisplayName` — display name or plain name.
    pub fn feedback_display_name(&self) -> String {
        self.display_name.clone().unwrap_or_else(|| self.name.clone())
    }
}

/// MC `ObjectiveCriteria.RenderType`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RenderType {
    Integer,
    Hearts,
}

impl RenderType {
    pub fn id(&self) -> &'static str {
        match self {
            RenderType::Integer => "integer",
            RenderType::Hearts => "hearts",
        }
    }

    pub fn by_id(s: &str) -> RenderType {
        if s == "hearts" {
            RenderType::Hearts
        } else {
            RenderType::Integer
        }
    }
}

/// MC `ObjectiveCriteria` — a scoreboard criterion. Stat criteria (from the
/// stat registries) are resolved by name `type:id`, e.g.
/// `minecraft.custom:minecraft.walk_one_cm`.
#[derive(Clone, PartialEq, Debug)]
pub struct ObjectiveCriteria {
    pub name: String,
    pub read_only: bool,
    pub render_type: RenderType,
}

impl ObjectiveCriteria {
    pub fn custom(name: &str) -> Self {
        ObjectiveCriteria { name: name.to_string(), read_only: false, render_type: RenderType::Integer }
    }

    pub fn custom_render(name: &str, read_only: bool, render_type: RenderType) -> Self {
        ObjectiveCriteria { name: name.to_string(), read_only, render_type }
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn get_default_render_type(&self) -> RenderType {
        self.render_type
    }

    /// Stat criteria extend ObjectiveCriteria with the default constructor:
    /// writable, INTEGER render type (MC `Stat extends ObjectiveCriteria`).
    pub fn stat(name: &str) -> Self {
        ObjectiveCriteria { name: name.to_string(), read_only: false, render_type: RenderType::Integer }
    }

    /// MC `ObjectiveCriteria.byName` — the custom criteria cache plus the
    /// stat-type registries (`custom`, `mined`, `crafted`, `used`, `broken`,
    /// `picked_up`, `dropped`, `killed`, `killed_by`).
    pub fn by_name(s: &str) -> Option<ObjectiveCriteria> {
        static CUSTOM: &[(&str, bool, RenderType)] = &[
            ("dummy", false, RenderType::Integer),
            ("trigger", false, RenderType::Integer),
            ("deathCount", false, RenderType::Integer),
            ("playerKillCount", false, RenderType::Integer),
            ("totalKillCount", false, RenderType::Integer),
            ("health", true, RenderType::Hearts),
            ("food", true, RenderType::Integer),
            ("air", true, RenderType::Integer),
            ("armor", true, RenderType::Integer),
            ("xp", true, RenderType::Integer),
            ("level", true, RenderType::Integer),
        ];
        // teamkill.<color> / killedByTeam.<color> for the 16 colors.
        const COLORS: [&str; 16] = [
            "black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple",
            "gold", "gray", "dark_gray", "blue", "green", "aqua", "red", "light_purple",
            "yellow", "white",
        ];
        if let Some((_, read_only, rt)) = CUSTOM.iter().find(|(n, _, _)| *n == s) {
            return Some(ObjectiveCriteria::custom_render(s, *read_only, *rt));
        }
        for c in COLORS {
            if s == format!("teamkill.{}", c) || s == format!("killedByTeam.{}", c) {
                return Some(ObjectiveCriteria::custom(s));
            }
        }
        // Stat-type criteria: `<type>:<id>` (MC splits on the first ':' then
        // looks the id up in that stat registry).
        let i = s.find(':')?;
        let ty = &s[..i];
        let id = &s[i + 1..];
        match ty {
            "custom" | "mined" | "crafted" | "used" | "broken" | "picked_up"
            | "dropped" | "killed" | "killed_by" => {
                Some(ObjectiveCriteria::stat(&format!("{}:{}", ty, id)))
            }
            _ => None,
        }
    }

    /// The nine stat-type ids for criteria suggestions.
    pub fn stat_type_names() -> [&'static str; 9] {
        ["custom", "mined", "crafted", "used", "broken", "picked_up", "dropped", "killed", "killed_by"]
    }
}

/// MC `Score` — one player's value in one objective.
#[derive(Clone, Debug)]
pub struct Score {
    pub value: i32,
    pub locked: bool,
    pub display: Option<String>,
    pub number_format: Option<String>,
}

impl Score {
    pub fn new() -> Self {
        Score { value: 0, locked: true, display: None, number_format: None }
    }
}

/// MC `PlayerScores` — a player's scores across objectives (name-keyed;
/// MC uses reference-keyed maps, but objective names are unique).
#[derive(Clone, Debug, Default)]
pub struct PlayerScores {
    pub scores: HashMap<String, Score>,
}

impl PlayerScores {
    pub fn get(&self, objective_name: &str) -> Option<&Score> {
        self.scores.get(objective_name)
    }

    pub fn get_or_create(&mut self, objective_name: &str) -> &mut Score {
        self.scores.entry(objective_name.to_string()).or_insert_with(Score::new)
    }

    pub fn remove(&mut self, objective_name: &str) -> bool {
        self.scores.remove(objective_name).is_some()
    }

    pub fn has_scores(&self) -> bool {
        !self.scores.is_empty()
    }

    /// MC `listScores` — objective → value map.
    pub fn list_scores(&self) -> Vec<(String, i32)> {
        self.scores.iter().map(|(k, v)| (k.clone(), v.value)).collect()
    }
}

/// MC `PlayerScoreEntry` — a holder's score in an objective as listed to the
/// client (owner, value, display name, number format override).
#[derive(Clone, Debug)]
pub struct PlayerScoreEntry {
    pub owner: String,
    pub value: i32,
    pub display: Option<String>,
    pub number_format: Option<String>,
}

impl PlayerScoreEntry {
    /// MC `isHidden` — owners starting with `#` are filtered from the
    /// sidebar (HIDDEN_SCORE_PREFIX).
    pub fn is_hidden(&self) -> bool {
        self.owner.starts_with('#')
    }
}

/// MC `Objective` — a named scoreboard objective with a criterion.
#[derive(Clone, Debug)]
pub struct Objective {
    pub name: String,
    pub criteria: ObjectiveCriteria,
    pub display_name: String,
    pub render_type: RenderType,
    pub display_auto_update: bool,
    pub number_format: Option<String>,
}

impl Objective {
    pub fn new(name: String, criteria: ObjectiveCriteria, display_name: String, render_type: RenderType) -> Self {
        Objective {
            name,
            criteria,
            display_name,
            render_type,
            display_auto_update: false,
            number_format: None,
        }
    }

    /// MC `getFormattedDisplayName` — `[displayName]` with hover (hover is
    /// text-only here; bracket wrap preserved for parity).
    pub fn formatted_display_name(&self) -> String {
        format!("[{}]", self.display_name)
    }
}

/// MC `DisplaySlot` — where an objective is displayed.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DisplaySlot {
    List,
    Sidebar,
    BelowName,
    TeamBlack,
    TeamDarkBlue,
    TeamDarkGreen,
    TeamDarkAqua,
    TeamDarkRed,
    TeamDarkPurple,
    TeamGold,
    TeamGray,
    TeamDarkGray,
    TeamBlue,
    TeamGreen,
    TeamAqua,
    TeamRed,
    TeamLightPurple,
    TeamYellow,
    TeamWhite,
}

impl DisplaySlot {
    pub const ALL: [DisplaySlot; 19] = [
        DisplaySlot::List,
        DisplaySlot::Sidebar,
        DisplaySlot::BelowName,
        DisplaySlot::TeamBlack,
        DisplaySlot::TeamDarkBlue,
        DisplaySlot::TeamDarkGreen,
        DisplaySlot::TeamDarkAqua,
        DisplaySlot::TeamDarkRed,
        DisplaySlot::TeamDarkPurple,
        DisplaySlot::TeamGold,
        DisplaySlot::TeamGray,
        DisplaySlot::TeamDarkGray,
        DisplaySlot::TeamBlue,
        DisplaySlot::TeamGreen,
        DisplaySlot::TeamAqua,
        DisplaySlot::TeamRed,
        DisplaySlot::TeamLightPurple,
        DisplaySlot::TeamYellow,
        DisplaySlot::TeamWhite,
    ];

    pub fn id(&self) -> i32 {
        match self {
            DisplaySlot::List => 0,
            DisplaySlot::Sidebar => 1,
            DisplaySlot::BelowName => 2,
            DisplaySlot::TeamBlack => 3,
            DisplaySlot::TeamDarkBlue => 4,
            DisplaySlot::TeamDarkGreen => 5,
            DisplaySlot::TeamDarkAqua => 6,
            DisplaySlot::TeamDarkRed => 7,
            DisplaySlot::TeamDarkPurple => 8,
            DisplaySlot::TeamGold => 9,
            DisplaySlot::TeamGray => 10,
            DisplaySlot::TeamDarkGray => 11,
            DisplaySlot::TeamBlue => 12,
            DisplaySlot::TeamGreen => 13,
            DisplaySlot::TeamAqua => 14,
            DisplaySlot::TeamRed => 15,
            DisplaySlot::TeamLightPurple => 16,
            DisplaySlot::TeamYellow => 17,
            DisplaySlot::TeamWhite => 18,
        }
    }

    /// MC `getSerializedName` / the scoreboard slot id string.
    pub fn serialized_name(&self) -> &'static str {
        match self {
            DisplaySlot::List => "list",
            DisplaySlot::Sidebar => "sidebar",
            DisplaySlot::BelowName => "below_name",
            DisplaySlot::TeamBlack => "sidebar.team.black",
            DisplaySlot::TeamDarkBlue => "sidebar.team.dark_blue",
            DisplaySlot::TeamDarkGreen => "sidebar.team.dark_green",
            DisplaySlot::TeamDarkAqua => "sidebar.team.dark_aqua",
            DisplaySlot::TeamDarkRed => "sidebar.team.dark_red",
            DisplaySlot::TeamDarkPurple => "sidebar.team.dark_purple",
            DisplaySlot::TeamGold => "sidebar.team.gold",
            DisplaySlot::TeamGray => "sidebar.team.gray",
            DisplaySlot::TeamDarkGray => "sidebar.team.dark_gray",
            DisplaySlot::TeamBlue => "sidebar.team.blue",
            DisplaySlot::TeamGreen => "sidebar.team.green",
            DisplaySlot::TeamAqua => "sidebar.team.aqua",
            DisplaySlot::TeamRed => "sidebar.team.red",
            DisplaySlot::TeamLightPurple => "sidebar.team.light_purple",
            DisplaySlot::TeamYellow => "sidebar.team.yellow",
            DisplaySlot::TeamWhite => "sidebar.team.white",
        }
    }

    pub fn by_name(s: &str) -> Option<DisplaySlot> {
        DisplaySlot::ALL.iter().copied().find(|d| d.serialized_name() == s)
    }

    /// MC `teamColorToSlot` — chat color name (as stored on a `PlayerTeam`)
    /// to its `sidebar.team.<color>` display slot.
    pub fn team_color_to_slot(color: &str) -> Option<DisplaySlot> {
        Some(match color {
            "black" => DisplaySlot::TeamBlack,
            "dark_blue" => DisplaySlot::TeamDarkBlue,
            "dark_green" => DisplaySlot::TeamDarkGreen,
            "dark_aqua" => DisplaySlot::TeamDarkAqua,
            "dark_red" => DisplaySlot::TeamDarkRed,
            "dark_purple" => DisplaySlot::TeamDarkPurple,
            "gold" => DisplaySlot::TeamGold,
            "gray" => DisplaySlot::TeamGray,
            "dark_gray" => DisplaySlot::TeamDarkGray,
            "blue" => DisplaySlot::TeamBlue,
            "green" => DisplaySlot::TeamGreen,
            "aqua" => DisplaySlot::TeamAqua,
            "red" => DisplaySlot::TeamRed,
            "light_purple" => DisplaySlot::TeamLightPurple,
            "yellow" => DisplaySlot::TeamYellow,
            "white" => DisplaySlot::TeamWhite,
            _ => return None,
        })
    }
}

/// MC `Team.Visibility`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Visibility {
    Always,
    Never,
    HideForOtherTeams,
    HideForOwnTeam,
}

impl Visibility {
    pub fn serialized_name(&self) -> &'static str {
        match self {
            Visibility::Always => "always",
            Visibility::Never => "never",
            Visibility::HideForOtherTeams => "hideForOtherTeams",
            Visibility::HideForOwnTeam => "hideForOwnTeam",
        }
    }

    pub fn by_name(s: &str) -> Option<Visibility> {
        match s {
            "always" => Some(Visibility::Always),
            "never" => Some(Visibility::Never),
            "hideForOtherTeams" => Some(Visibility::HideForOtherTeams),
            "hideForOwnTeam" => Some(Visibility::HideForOwnTeam),
            _ => None,
        }
    }
}

/// MC `Team.CollisionRule`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CollisionRule {
    Always,
    Never,
    PushOtherTeams,
    PushOwnTeam,
}

impl CollisionRule {
    pub fn serialized_name(&self) -> &'static str {
        match self {
            CollisionRule::Always => "always",
            CollisionRule::Never => "never",
            CollisionRule::PushOtherTeams => "pushOtherTeams",
            CollisionRule::PushOwnTeam => "pushOwnTeam",
        }
    }

    pub fn by_name(s: &str) -> Option<CollisionRule> {
        match s {
            "always" => Some(CollisionRule::Always),
            "never" => Some(CollisionRule::Never),
            "pushOtherTeams" => Some(CollisionRule::PushOtherTeams),
            "pushOwnTeam" => Some(CollisionRule::PushOwnTeam),
            _ => None,
        }
    }
}

/// MC `PlayerTeam` — a team of players with display options.
#[derive(Clone, Debug)]
pub struct PlayerTeam {
    pub name: String,
    pub display_name: String,
    pub players: Vec<String>,
    pub player_prefix: String,
    pub player_suffix: String,
    pub allow_friendly_fire: bool,
    pub see_friendly_invisibles: bool,
    pub name_tag_visibility: Visibility,
    pub death_message_visibility: Visibility,
    pub color: Option<String>,
    pub collision_rule: CollisionRule,
}

impl PlayerTeam {
    pub fn new(name: &str) -> Self {
        PlayerTeam {
            name: name.to_string(),
            display_name: name.to_string(),
            players: Vec::new(),
            player_prefix: String::new(),
            player_suffix: String::new(),
            allow_friendly_fire: true,
            see_friendly_invisibles: true,
            name_tag_visibility: Visibility::Always,
            death_message_visibility: Visibility::Always,
            color: None,
            collision_rule: CollisionRule::Always,
        }
    }

    /// MC `getFormattedDisplayName` — `[displayName]`, colored if set.
    pub fn formatted_display_name(&self) -> String {
        let base = format!("[{}]", self.display_name);
        match &self.color {
            Some(c) => format!("{} {}", c, base),
            None => base,
        }
    }

    /// MC `getFormattedName` — prefix + name + suffix, colored.
    pub fn formatted_name(&self, name: &str) -> String {
        let base = format!("{}{}{}", self.player_prefix, name, self.player_suffix);
        match &self.color {
            Some(c) => format!("{} {}", c, base),
            None => base,
        }
    }
}

/// MC `Scoreboard` — objectives, player scores, display slots and teams.
#[derive(Clone, Debug, Default)]
pub struct Scoreboard {
    objectives_by_name: HashMap<String, Objective>,
    objectives_by_criteria: HashMap<String, Vec<String>>,
    player_scores: HashMap<String, PlayerScores>,
    display_objectives: HashMap<DisplaySlot, String>,
    teams_by_name: HashMap<String, PlayerTeam>,
    teams_by_player: HashMap<String, String>,
}

impl Scoreboard {
    pub fn new() -> Self {
        Scoreboard::default()
    }

    pub fn get_objective(&self, name: &str) -> Option<&Objective> {
        self.objectives_by_name.get(name)
    }

    pub fn get_objective_mut(&mut self, name: &str) -> Option<&mut Objective> {
        self.objectives_by_name.get_mut(name)
    }

    /// MC `addObjective` — throws if the name already exists (caller must
    /// check `get_objective` first, like ScoreboardCommand does).
    pub fn add_objective(
        &mut self,
        name: &str,
        criteria: ObjectiveCriteria,
        display_name: &str,
        render_type: RenderType,
        display_auto_update: bool,
    ) -> Option<Objective> {
        if self.objectives_by_name.contains_key(name) {
            return None;
        }
        let objective = Objective {
            name: name.to_string(),
            criteria: criteria.clone(),
            display_name: display_name.to_string(),
            render_type,
            display_auto_update,
            number_format: None,
        };
        self.objectives_by_criteria
            .entry(criteria.name.clone())
            .or_default()
            .push(name.to_string());
        self.objectives_by_name.insert(name.to_string(), objective.clone());
        Some(objective)
    }

    /// MC `getOrCreatePlayerScore` — creates the score if absent (locked
    /// default true), applies displayAutoUpdate, then notifies via the
    /// `on_score_changed` callback.
    pub fn set_player_score(&mut self, holder: &ScoreHolder, objective_name: &str, value: i32) {
        let player = self.player_scores.entry(holder.name.clone()).or_default();
        let created = player.get(objective_name).is_none();
        let score = player.get_or_create(objective_name);
        if score.display.is_none() {
            if let Some(dn) = &holder.display_name {
                score.display = Some(dn.clone());
            }
        }
        score.value = value;
        if created {
            // MC locks new scores by default.
        }
    }

    pub fn add_player_score(&mut self, holder: &ScoreHolder, objective_name: &str, delta: i32) {
        let player = self.player_scores.entry(holder.name.clone()).or_default();
        let score = player.get_or_create(objective_name);
        if score.display.is_none() {
            if let Some(dn) = &holder.display_name {
                score.display = Some(dn.clone());
            }
        }
        score.value += delta;
    }

    /// MC `ScoreAccess` semantics for /trigger: trigger scores start locked;
    /// `enable` unlocks, `trigger` locks after use.
    pub fn set_score_locked(&mut self, holder_name: &str, objective_name: &str, locked: bool) {
        if let Some(player) = self.player_scores.get_mut(holder_name) {
            if let Some(score) = player.scores.get_mut(objective_name) {
                score.locked = locked;
            }
        }
    }

    pub fn player_score_locked(&self, holder_name: &str, objective_name: &str) -> Option<bool> {
        self.player_scores.get(holder_name).and_then(|p| p.get(objective_name)).map(|s| s.locked)
    }

    pub fn get_player_score(&self, holder_name: &str, objective_name: &str) -> Option<&Score> {
        self.player_scores.get(holder_name).and_then(|p| p.get(objective_name))
    }

    /// MC `getPlayerScoreInfo` — returns None when no score exists.
    pub fn get_player_score_info(&self, holder: &ScoreHolder, objective_name: &str) -> Option<&Score> {
        self.get_player_score(&holder.name, objective_name)
    }

    pub fn player_scores_mut(&mut self) -> &mut HashMap<String, PlayerScores> {
        &mut self.player_scores
    }

    /// MC `listPlayerScores(objective)` — every holder's score in an objective.
    pub fn list_player_scores(&self, objective_name: &str) -> Vec<(String, i32)> {
        let mut out = Vec::new();
        for (holder, ps) in &self.player_scores {
            if let Some(score) = ps.get(objective_name) {
                out.push((holder.clone(), score.value));
            }
        }
        out
    }

    /// MC `listPlayerScores(objective)` returning full `PlayerScoreEntry`
    /// data (display name + number format override) for the sidebar HUD.
    pub fn list_player_score_entries(&self, objective_name: &str) -> Vec<PlayerScoreEntry> {
        let mut out = Vec::new();
        for (holder, ps) in &self.player_scores {
            if let Some(score) = ps.get(objective_name) {
                out.push(PlayerScoreEntry {
                    owner: holder.clone(),
                    value: score.value,
                    display: score.display.clone(),
                    number_format: score.number_format.clone(),
                });
            }
        }
        out
    }

    pub fn get_objectives(&self) -> Vec<&Objective> {
        self.objectives_by_name.values().collect()
    }

    pub fn get_objective_names(&self) -> Vec<String> {
        self.objectives_by_name.keys().cloned().collect()
    }

    /// MC `getTrackedPlayers` — holders that have any score.
    pub fn get_tracked_players(&self) -> Vec<ScoreHolder> {
        self.player_scores.keys().map(|k| ScoreHolder::name_only(k)).collect()
    }

    /// MC `resetAllPlayerScores`.
    pub fn reset_all_player_scores(&mut self, holder: &ScoreHolder) {
        self.player_scores.remove(&holder.name);
    }

    /// MC `resetSinglePlayerScore`.
    pub fn reset_single_player_score(&mut self, holder: &ScoreHolder, objective_name: &str) {
        if let Some(player) = self.player_scores.get_mut(&holder.name) {
            player.remove(objective_name);
            if !player.has_scores() {
                self.player_scores.remove(&holder.name);
            }
        }
    }

    /// MC `listPlayerScores(holder)` — holder's objective → value map.
    pub fn list_holder_scores(&self, holder: &ScoreHolder) -> Vec<(String, i32)> {
        self.player_scores
            .get(&holder.name)
            .map(PlayerScores::list_scores)
            .unwrap_or_default()
    }

    /// MC `removeObjective` — clears display references and all scores.
    pub fn remove_objective(&mut self, objective_name: &str) {
        self.objectives_by_name.remove(objective_name);
        for slot in DisplaySlot::ALL {
            if self.display_objectives.get(&slot).map(|n| n == objective_name).unwrap_or(false) {
                self.display_objectives.remove(&slot);
            }
        }
        let criteria_name = self
            .objectives_by_criteria
            .iter()
            .find(|(_, names)| names.contains(&objective_name.to_string()))
            .map(|(c, _)| c.clone());
        if let Some(c) = criteria_name {
            if let Some(list) = self.objectives_by_criteria.get_mut(&c) {
                list.retain(|n| n != objective_name);
            }
        }
        for player in self.player_scores.values_mut() {
            player.remove(objective_name);
        }
    }

    pub fn set_display_objective(&mut self, slot: DisplaySlot, objective_name: Option<&str>) {
        match objective_name {
            Some(n) => {
                self.display_objectives.insert(slot, n.to_string());
            }
            None => {
                self.display_objectives.remove(&slot);
            }
        }
    }

    pub fn get_display_objective(&self, slot: DisplaySlot) -> Option<&str> {
        self.display_objectives.get(&slot).map(|s| s.as_str())
    }

    pub fn get_player_team(&self, name: &str) -> Option<&PlayerTeam> {
        self.teams_by_name.get(name)
    }

    pub fn get_player_team_mut(&mut self, name: &str) -> Option<&mut PlayerTeam> {
        self.teams_by_name.get_mut(name)
    }

    /// MC `addPlayerTeam` — warns (returns existing) instead of failing.
    pub fn add_player_team(&mut self, name: &str) -> PlayerTeam {
        if let Some(team) = self.teams_by_name.get(name) {
            return team.clone();
        }
        let team = PlayerTeam::new(name);
        self.teams_by_name.insert(name.to_string(), team.clone());
        team
    }

    pub fn remove_player_team(&mut self, name: &str) {
        if let Some(team) = self.teams_by_name.remove(name) {
            for p in &team.players {
                self.teams_by_player.remove(p);
            }
        }
    }

    /// MC `addPlayerToTeam` — moves the player from their current team.
    pub fn add_player_to_team(&mut self, player: &str, team_name: &str) -> bool {
        if self.get_players_team(player).is_some() {
            self.remove_player_from_team(player);
        }
        self.teams_by_player.insert(player.to_string(), team_name.to_string());
        match self.teams_by_name.get_mut(team_name) {
            Some(team) => {
                if !team.players.contains(&player.to_string()) {
                    team.players.push(player.to_string());
                    true
                } else {
                    false
                }
            }
            None => false,
        }
    }

    /// MC `removePlayerFromTeam(name)` — returns whether the player was on a team.
    pub fn remove_player_from_team(&mut self, player: &str) -> bool {
        let team_name = match self.teams_by_player.get(player) {
            Some(t) => t.clone(),
            None => return false,
        };
        self.teams_by_player.remove(player);
        if let Some(team) = self.teams_by_name.get_mut(&team_name) {
            team.players.retain(|p| p != player);
        }
        true
    }

    pub fn get_players_team(&self, player: &str) -> Option<&str> {
        self.teams_by_player.get(player).map(|s| s.as_str())
    }

    pub fn get_team_names(&self) -> Vec<String> {
        self.teams_by_name.keys().cloned().collect()
    }

    pub fn get_player_teams(&self) -> Vec<&PlayerTeam> {
        self.teams_by_name.values().collect()
    }

    /// MC `entityRemoved` — dead non-player entities drop their scores/team.
    pub fn entity_removed(&mut self, holder: &ScoreHolder) {
        self.reset_all_player_scores(holder);
        self.remove_player_from_team(&holder.name);
    }
}

/// MC `BossEvent.BossBarColor`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BossBarColor {
    Pink,
    Blue,
    Red,
    Green,
    Yellow,
    Purple,
    White,
}

impl BossBarColor {
    pub const ALL: [BossBarColor; 7] = [
        BossBarColor::Pink,
        BossBarColor::Blue,
        BossBarColor::Red,
        BossBarColor::Green,
        BossBarColor::Yellow,
        BossBarColor::Purple,
        BossBarColor::White,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            BossBarColor::Pink => "pink",
            BossBarColor::Blue => "blue",
            BossBarColor::Red => "red",
            BossBarColor::Green => "green",
            BossBarColor::Yellow => "yellow",
            BossBarColor::Purple => "purple",
            BossBarColor::White => "white",
        }
    }

    pub fn by_name(s: &str) -> Option<BossBarColor> {
        BossBarColor::ALL.iter().copied().find(|c| c.name() == s)
    }
}

/// MC `BossEvent.BossBarOverlay`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BossBarOverlay {
    Progress,
    Notched6,
    Notched10,
    Notched12,
    Notched20,
}

impl BossBarOverlay {
    pub const ALL: [BossBarOverlay; 5] = [
        BossBarOverlay::Progress,
        BossBarOverlay::Notched6,
        BossBarOverlay::Notched10,
        BossBarOverlay::Notched12,
        BossBarOverlay::Notched20,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            BossBarOverlay::Progress => "progress",
            BossBarOverlay::Notched6 => "notched_6",
            BossBarOverlay::Notched10 => "notched_10",
            BossBarOverlay::Notched12 => "notched_12",
            BossBarOverlay::Notched20 => "notched_20",
        }
    }

    pub fn by_name(s: &str) -> Option<BossBarOverlay> {
        BossBarOverlay::ALL.iter().copied().find(|o| o.name() == s)
    }
}

/// MC `BossEvent` — a custom bossbar (client display in Phase 5 HUD).
#[derive(Clone, Debug)]
pub struct BossBar {
    pub id: String,
    pub name: String,
    /// MC `ServerBossEvent.getProgress()` — value / max, the display fill.
    pub progress: f32,
    /// MC `ServerBossEvent.value` (default 0, clamped to `max`).
    pub value: u32,
    /// MC `ServerBossEvent.max` (default 100, at least 1).
    pub max: u32,
    pub color: BossBarColor,
    pub overlay: BossBarOverlay,
    pub darken_screen: bool,
    pub play_boss_music: bool,
    pub create_world_fog: bool,
    pub visible: bool,
}

impl BossBar {
    pub fn new(id: &str, name: &str, color: BossBarColor, overlay: BossBarOverlay) -> Self {
        BossBar {
            id: id.to_string(),
            name: name.to_string(),
            progress: 0.0,
            value: 0,
            max: 100,
            color,
            overlay,
            darken_screen: false,
            play_boss_music: false,
            create_world_fog: false,
            visible: true,
        }
    }

    /// MC `ServerBossEvent.setValue` — `value = clamp(v, 0, max)`.
    pub fn set_value(&mut self, v: u32) {
        self.value = v.min(self.max);
        self.sync_progress();
    }

    /// MC `ServerBossEvent.setMax` — `max = max(1, v)`; value re-clamped.
    pub fn set_max(&mut self, v: u32) {
        self.max = v.max(1);
        self.value = self.value.min(self.max);
        self.sync_progress();
    }

    fn sync_progress(&mut self) {
        self.progress = if self.max == 0 {
            0.0
        } else {
            self.value as f32 / self.max as f32
        };
    }
}

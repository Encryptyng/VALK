//! Minecraft 1.8.9 client scoreboard state and sidebar rendering.
//!
//! Mirrors `net.minecraft.scoreboard.Scoreboard`, `Score`, `ScorePlayerTeam`,
//! `GuiIngame.renderScoreboard`, and server packets `S3B`–`S3E`.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::component::{parse_legacy_codes, strip_formatting};
use crate::formatting::{ChatColor, StyledSpan};

/// Maximum number of entries displayed in the 1.8.9 sidebar (`GuiIngame.renderScoreboard`).
pub const MAX_SIDEBAR_ENTRIES: usize = 15;

/// Scoreboard display slots (`S3DPacketDisplayScoreboard`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum DisplaySlot {
    /// Slot 0 — Player list (Tab).
    List = 0,
    /// Slot 1 — Sidebar.
    Sidebar = 1,
    /// Slot 2 — Below player nameplates.
    BelowName = 2,
}

impl DisplaySlot {
    /// Converts a vanilla display slot byte (`0`, `1`, `2`) into a [`DisplaySlot`].
    pub const fn from_slot_id(slot: u8) -> Option<Self> {
        match slot {
            0 => Some(Self::List),
            1 => Some(Self::Sidebar),
            2 => Some(Self::BelowName),
            _ => None,
        }
    }

    /// Array index `0..=2` into [`Scoreboard::display_slots`].
    pub const fn as_index(self) -> usize {
        self as usize
    }
}

/// Objective render type (`IScoreObjectiveCriteria.EnumRenderType`, sent in `S3B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RenderType {
    /// Render scores as integers (`"integer"`).
    #[default]
    Integer,
    /// Render scores as hearts (`"hearts"`).
    Hearts,
}

impl RenderType {
    /// Parses the wire string from `S3BPacketScoreboardObjective` (`"integer"` or `"hearts"`).
    pub fn from_wire(s: &str) -> Self {
        if s.eq_ignore_ascii_case("hearts") {
            Self::Hearts
        } else {
            Self::Integer
        }
    }

    /// Canonical wire string.
    pub const fn as_wire(self) -> &'static str {
        match self {
            Self::Integer => "integer",
            Self::Hearts => "hearts",
        }
    }
}

/// A scoreboard objective (`ScoreObjective`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreObjective {
    pub name: String,
    pub display_name: String,
    pub render_type: RenderType,
}

/// Team nameplate visibility (`Team.EnumVisible`, sent in `S3E`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NameTagVisibility {
    #[default]
    Always,
    Never,
    HideForOtherTeams,
    HideForOwnTeam,
}

impl NameTagVisibility {
    /// Parses the wire string from `S3EPacketTeams`.
    pub fn from_wire(s: &str) -> Self {
        match s {
            "never" => Self::Never,
            "hideForOtherTeams" => Self::HideForOtherTeams,
            "hideForOwnTeam" => Self::HideForOwnTeam,
            _ => Self::Always,
        }
    }
}

/// Metadata fields shared by `S3E` team create (mode 0) and update (mode 2) packets.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TeamInfo {
    pub display_name: String,
    pub prefix: String,
    pub suffix: String,
    pub friendly_flags: u8,
    pub name_tag_visibility: NameTagVisibility,
    pub color: Option<ChatColor>,
}

impl TeamInfo {
    /// Converts a vanilla `S3EPacketTeams` color byte (`0..=15` -> `Some(color)`, `-1` -> `None`).
    pub const fn color_from_wire(code: i8) -> Option<ChatColor> {
        if code < 0 {
            None
        } else {
            ChatColor::from_index(code as u8)
        }
    }
}

/// A scoreboard team (`ScorePlayerTeam`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScoreTeam {
    pub name: String,
    pub display_name: String,
    pub prefix: String,
    pub suffix: String,
    pub friendly_flags: u8,
    pub name_tag_visibility: NameTagVisibility,
    pub color: Option<ChatColor>,
    pub members: HashSet<String>,
}

impl ScoreTeam {
    /// Whether friendly fire is allowed (`friendly_flags & 1 != 0`).
    pub const fn allow_friendly_fire(&self) -> bool {
        (self.friendly_flags & 1) != 0
    }

    /// Whether teammates can see friendly invisible players (`friendly_flags & 2 != 0`).
    pub const fn can_see_friendly_invisibles(&self) -> bool {
        (self.friendly_flags & 2) != 0
    }

    /// Formats a player/entry name exactly like `ScorePlayerTeam.formatString`:
    /// `prefix + name + suffix`.
    pub fn format_name(&self, name: &str) -> String {
        let mut out = String::with_capacity(self.prefix.len() + name.len() + self.suffix.len());
        out.push_str(&self.prefix);
        out.push_str(name);
        out.push_str(&self.suffix);
        out
    }
}

/// A single rendered row in the 1.8.9 sidebar scoreboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarEntry {
    /// Underlying score holder name (e.g. player username or Hypixel fake entry key).
    pub player_name: String,
    /// Team-formatted string (`prefix + player_name + suffix`) with `§` codes intact.
    pub raw_text: String,
    /// Styled spans parsed from `raw_text` using 1.8.9 legacy formatting rules.
    pub spans: Vec<StyledSpan>,
    /// Unformatted text with all `§` codes stripped.
    pub plain_text: String,
    /// Numeric score displayed on the right side in red.
    pub score: i32,
}

/// Snapshot of the currently active sidebar ready for HUD rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarView {
    /// Internal objective name.
    pub objective_name: String,
    /// Raw objective display title (may include `§` codes).
    pub raw_title: String,
    /// Parsed styled spans for the sidebar title.
    pub title_spans: Vec<StyledSpan>,
    /// Unformatted title text with all `§` codes stripped.
    pub plain_title: String,
    /// Up to 15 visible entries ordered top-to-bottom (highest score first).
    pub entries: Vec<SidebarEntry>,
}

/// Client-side 1.8.9 scoreboard state driven by packets `S3B`, `S3C`, `S3D`, and `S3E`.
#[derive(Debug, Clone, Default)]
pub struct Scoreboard {
    /// Registered objectives keyed by objective name.
    pub objectives: HashMap<String, ScoreObjective>,
    /// Scores keyed by `objective_name -> (entry_name -> score)`.
    pub scores: HashMap<String, HashMap<String, i32>>,
    /// Teams keyed by registered team name.
    pub teams: HashMap<String, ScoreTeam>,
    /// Active objective names for slots `0 = List`, `1 = Sidebar`, `2 = BelowName`.
    pub display_slots: [Option<String>; 3],
    /// Optional team-color sidebar slots (`3..=18`, indexed by `ChatColor::index()`).
    team_sidebar_slots: [Option<String>; 16],
    /// Reverse lookup `entry_name -> team_name` for O(1) team resolution.
    team_memberships: HashMap<String, String>,
    /// Monotonic mutation counter for O(1) HUD / sidebar cache invalidation.
    version: u64,
}

impl Scoreboard {
    /// Creates an empty scoreboard.
    pub fn new() -> Self {
        Self::default()
    }

    /// Monotonic mutation counter incremented whenever any objective, score, display slot, or team changes.
    #[inline]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Clears all objectives, scores, teams, and display slots.
    pub fn clear(&mut self) {
        self.objectives.clear();
        self.scores.clear();
        self.teams.clear();
        self.display_slots = [None, None, None];
        self.team_sidebar_slots = std::array::from_fn(|_| None);
        self.team_memberships.clear();
        self.version = self.version.wrapping_add(1);
    }

    // -------------------------------------------------------------------------
    // S3BPacketScoreboardObjective (mode 0 = create, 1 = remove, 2 = update)
    // -------------------------------------------------------------------------

    /// `S3B` mode 0: Creates (or replaces) a scoreboard objective.
    pub fn create_objective(
        &mut self,
        name: impl Into<String>,
        display_name: impl Into<String>,
        render_type: RenderType,
    ) {
        let name = name.into();
        self.objectives.insert(
            name.clone(),
            ScoreObjective {
                name,
                display_name: display_name.into(),
                render_type,
            },
        );
        self.version = self.version.wrapping_add(1);
    }

    /// `S3B` mode 1: Removes a scoreboard objective, its scores, and any display slot bindings.
    pub fn remove_objective(&mut self, name: &str) {
        self.objectives.remove(name);
        self.scores.remove(name);
        for slot in &mut self.display_slots {
            if slot.as_deref() == Some(name) {
                *slot = None;
            }
        }
        for slot in &mut self.team_sidebar_slots {
            if slot.as_deref() == Some(name) {
                *slot = None;
            }
        }
        self.version = self.version.wrapping_add(1);
    }

    /// `S3B` mode 2: Updates an existing objective's display name and render type.
    pub fn update_objective(
        &mut self,
        name: &str,
        display_name: impl Into<String>,
        render_type: RenderType,
    ) {
        if let Some(obj) = self.objectives.get_mut(name) {
            obj.display_name = display_name.into();
            obj.render_type = render_type;
            self.version = self.version.wrapping_add(1);
        }
    }

    /// Dispatches a raw `S3BPacketScoreboardObjective` packet by mode byte (`0`, `1`, `2`).
    pub fn handle_s3b_objective(
        &mut self,
        name: &str,
        mode: u8,
        display_name: Option<&str>,
        render_type: Option<RenderType>,
    ) {
        match mode {
            0 => self.create_objective(
                name,
                display_name.unwrap_or(""),
                render_type.unwrap_or_default(),
            ),
            1 => self.remove_objective(name),
            2 => self.update_objective(
                name,
                display_name.unwrap_or(""),
                render_type.unwrap_or_default(),
            ),
            _ => {}
        }
    }

    // -------------------------------------------------------------------------
    // S3CPacketUpdateScore (action 0 = change, 1 = remove)
    // -------------------------------------------------------------------------

    /// `S3C` action 0 (CHANGE): Inserts or updates `entry`'s score in `objective`.
    pub fn update_score(
        &mut self,
        entry: impl Into<String>,
        objective: impl Into<String>,
        value: i32,
    ) {
        self.scores
            .entry(objective.into())
            .or_default()
            .insert(entry.into(), value);
        self.version = self.version.wrapping_add(1);
    }

    /// `S3C` action 1 (REMOVE): Removes `entry`'s score from `objective`, or from ALL
    /// objectives if `objective` is `None` or `Some("")` (matching `NetHandlerPlayClient.handleUpdateScore`).
    pub fn remove_score(&mut self, entry: &str, objective: Option<&str>) {
        match objective {
            None | Some("") => {
                for obj_scores in self.scores.values_mut() {
                    obj_scores.remove(entry);
                }
            }
            Some(obj_name) => {
                if let Some(obj_scores) = self.scores.get_mut(obj_name) {
                    obj_scores.remove(entry);
                }
            }
        }
        self.version = self.version.wrapping_add(1);
    }

    /// Dispatches a raw `S3CPacketUpdateScore` packet (`action`: `0` = change, `1` = remove).
    pub fn handle_s3c_update_score(
        &mut self,
        entry: &str,
        action: u8,
        objective: &str,
        value: i32,
    ) {
        match action {
            0 => self.update_score(entry, objective, value),
            1 => {
                let obj = if objective.is_empty() {
                    None
                } else {
                    Some(objective)
                };
                self.remove_score(entry, obj);
            }
            _ => {}
        }
    }

    /// Returns `true` if `entry` has a recorded score in `objective`
    /// (matching `Scoreboard.entityHasObjective`).
    pub fn entity_has_objective(&self, entry: &str, objective: &str) -> bool {
        self.scores
            .get(objective)
            .is_some_and(|map| map.contains_key(entry))
    }

    /// Returns `entry`'s score in `objective`, if present
    /// (matching `Scoreboard.getValueFromObjective` lookup for `ChatComponentScore`).
    pub fn get_score(&self, entry: &str, objective: &str) -> Option<i32> {
        self.scores.get(objective)?.get(entry).copied()
    }

    /// Converts a vanilla 1.8.9 display slot ID (`0..=18`) to its canonical name
    /// (`"list"`, `"sidebar"`, `"belowName"`, `"sidebar.team.<color>"`),
    /// matching `Scoreboard.getObjectiveDisplaySlot`.
    pub fn display_slot_name(slot: u8) -> Option<String> {
        match slot {
            0 => Some("list".to_owned()),
            1 => Some("sidebar".to_owned()),
            2 => Some("belowName".to_owned()),
            3..=18 => ChatColor::from_index(slot - 3)
                .map(|c| format!("sidebar.team.{}", c.name())),
            _ => None,
        }
    }

    /// Parses a vanilla 1.8.9 display slot name (`"list"`, `"sidebar"`, `"belowName"`,
    /// `"sidebar.team.<color>"`) into its slot ID `0..=18`,
    /// matching `Scoreboard.getObjectiveDisplaySlotNumber`.
    pub fn display_slot_from_name(name: &str) -> Option<u8> {
        if name.eq_ignore_ascii_case("list") {
            Some(0)
        } else if name.eq_ignore_ascii_case("sidebar") {
            Some(1)
        } else if name.eq_ignore_ascii_case("belowName") {
            Some(2)
        } else if let Some(color_name) = name.strip_prefix("sidebar.team.") {
            ChatColor::from_name(color_name).map(|c| c.index() + 3)
        } else {
            None
        }
    }

    // -------------------------------------------------------------------------
    // S3DPacketDisplayScoreboard
    // -------------------------------------------------------------------------

    /// `S3D`: Binds an objective name to display slot `0` (List), `1` (Sidebar),
    /// `2` (BelowName), or `3..=18` (`sidebar.team.<color>`).
    ///
    /// Passing an empty `objective_name` clears the slot.
    pub fn set_display_slot(&mut self, slot: u8, objective_name: &str) {
        let value = if objective_name.is_empty() {
            None
        } else {
            Some(objective_name.to_owned())
        };

        match slot {
            0..=2 => {
                self.display_slots[slot as usize] = value;
                self.version = self.version.wrapping_add(1);
            }
            3..=18 => {
                self.team_sidebar_slots[(slot - 3) as usize] = value;
                self.version = self.version.wrapping_add(1);
            }
            _ => {}
        }
    }

    /// Returns the objective bound to the given standard [`DisplaySlot`], if present.
    pub fn objective_in_slot(&self, slot: DisplaySlot) -> Option<&ScoreObjective> {
        let name = self.display_slots[slot.as_index()].as_deref()?;
        self.objectives.get(name)
    }

    // -------------------------------------------------------------------------
    // S3EPacketTeams (mode 0..=4)
    // -------------------------------------------------------------------------

    /// `S3E` mode 0: Creates a team with metadata and initial member list.
    pub fn create_team<I, S>(&mut self, name: impl Into<String>, info: TeamInfo, players: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let name = name.into();
        // Clean up any pre-existing team with the same name so reverse memberships stay consistent.
        if self.teams.contains_key(&name) {
            self.remove_team(&name);
        }

        let team = ScoreTeam {
            name: name.clone(),
            display_name: info.display_name,
            prefix: info.prefix,
            suffix: info.suffix,
            friendly_flags: info.friendly_flags,
            name_tag_visibility: info.name_tag_visibility,
            color: info.color,
            members: HashSet::new(),
        };
        self.teams.insert(name.clone(), team);
        self.add_players_to_team(&name, players);
        self.version = self.version.wrapping_add(1);
    }

    /// `S3E` mode 1: Removes a team and clears all of its players' memberships.
    pub fn remove_team(&mut self, name: &str) {
        if let Some(team) = self.teams.remove(name) {
            for member in &team.members {
                if self.team_memberships.get(member).map(String::as_str) == Some(name) {
                    self.team_memberships.remove(member);
                }
            }
            self.version = self.version.wrapping_add(1);
        }
    }

    /// `S3E` mode 2: Updates a team's metadata without altering its member list.
    pub fn update_team(&mut self, name: &str, info: TeamInfo) {
        if let Some(team) = self.teams.get_mut(name) {
            team.display_name = info.display_name;
            team.prefix = info.prefix;
            team.suffix = info.suffix;
            team.friendly_flags = info.friendly_flags;
            team.name_tag_visibility = info.name_tag_visibility;
            team.color = info.color;
            self.version = self.version.wrapping_add(1);
        }
    }

    /// `S3E` mode 3: Adds players to `team_name`, moving them out of any previous team first.
    pub fn add_players_to_team<I, S>(&mut self, team_name: &str, players: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        if !self.teams.contains_key(team_name) {
            return;
        }

        for player in players {
            let player = player.into();
            if let Some(prev_team_name) = self.team_memberships.insert(player.clone(), team_name.to_owned()) {
                if prev_team_name != team_name {
                    if let Some(prev_team) = self.teams.get_mut(&prev_team_name) {
                        prev_team.members.remove(&player);
                    }
                }
            }
            if let Some(team) = self.teams.get_mut(team_name) {
                team.members.insert(player);
            }
        }
        self.version = self.version.wrapping_add(1);
    }

    /// `S3E` mode 4: Removes players from `team_name`.
    pub fn remove_players_from_team<'a, I>(&mut self, team_name: &str, players: I)
    where
        I: IntoIterator<Item = &'a str>,
    {
        let Some(team) = self.teams.get_mut(team_name) else {
            return;
        };

        for player in players {
            if team.members.remove(player) {
                if self.team_memberships.get(player).map(String::as_str) == Some(team_name) {
                    self.team_memberships.remove(player);
                }
            }
        }
        self.version = self.version.wrapping_add(1);
    }

    /// Dispatches a raw `S3EPacketTeams` packet by action byte (`0`..=`4`).
    pub fn handle_s3e_team(
        &mut self,
        name: &str,
        action: u8,
        info: Option<TeamInfo>,
        players: &[String],
    ) {
        match action {
            0 => self.create_team(name, info.unwrap_or_default(), players.iter().cloned()),
            1 => self.remove_team(name),
            2 => {
                if let Some(info) = info {
                    self.update_team(name, info);
                }
            }
            3 => self.add_players_to_team(name, players.iter().cloned()),
            4 => self.remove_players_from_team(name, players.iter().map(String::as_str)),
            _ => {}
        }
    }

    /// Returns the team that `player` currently belongs to, if any.
    pub fn get_player_team(&self, player: &str) -> Option<&ScoreTeam> {
        let team_name = self.team_memberships.get(player)?;
        self.teams.get(team_name)
    }

    /// Formats `player` with their team's `prefix + player + suffix` (or returns `player` as-is).
    pub fn format_player_name(&self, player: &str) -> String {
        match self.get_player_team(player) {
            Some(team) => team.format_name(player),
            None => player.to_owned(),
        }
    }

    /// Returns the `BELOW_NAME` scoreboard display line (`"<score> <objective_display>"`)
    /// matching vanilla 1.8.9 `RenderPlayer.renderOffsetLivingLabel` (`RenderPlayer.java:104-110`).
    pub fn below_name_text_for_player(&self, player: &str) -> Option<String> {
        let obj_name = self.display_slots[DisplaySlot::BelowName.as_index()].as_deref()?;
        let obj = self.objectives.get(obj_name)?;
        let score = self
            .scores
            .get(obj_name)
            .and_then(|m| m.get(player))
            .copied()
            .unwrap_or(0);
        Some(format!("{score} {}", obj.display_name))
    }

    /// Returns `true` if `viewer` may see `target`'s nametag according to `S3EPacketTeams`
    /// `NameTagVisibility` (`RendererLivingEntity.canRenderName`, `RendererLivingEntity.java:436-455`).
    pub fn can_viewer_see_nametag(&self, viewer: &str, target: &str) -> bool {
        let Some(target_team) = self.get_player_team(target) else {
            return true;
        };
        let viewer_team = self.get_player_team(viewer);
        let same_team = viewer_team.is_some_and(|vt| vt.name == target_team.name);
        match target_team.name_tag_visibility {
            NameTagVisibility::Always => true,
            NameTagVisibility::Never => false,
            NameTagVisibility::HideForOtherTeams => viewer_team.is_none() || same_team,
            NameTagVisibility::HideForOwnTeam => viewer_team.is_none() || !same_team,
        }
    }

    /// Returns `true` if `viewer` and `target` share a team with `canSeeFriendlyInvisibles` (`friendly_flags & 0x02`).
    pub fn can_viewer_see_invisible_teammate(&self, viewer: &str, target: &str) -> bool {
        let Some(target_team) = self.get_player_team(target) else {
            return false;
        };
        if (target_team.friendly_flags & 0x02) == 0 {
            return false;
        }
        self.get_player_team(viewer)
            .is_some_and(|vt| vt.name == target_team.name)
    }

    // -------------------------------------------------------------------------
    // Sidebar Rendering (GuiIngame.renderScoreboard)
    // -------------------------------------------------------------------------

    /// Renders the standard sidebar (display slot 1) into a [`SidebarView`].
    ///
    /// Matches vanilla 1.8.9 `GuiIngame.renderScoreboard`:
    /// - Filters out entries whose player name starts with `'#'`
    /// - Sorts descending by score (highest score at index 0 / top of sidebar),
    ///   breaking ties alphabetically ascending (case-insensitive), matching `Score.scoreComparator`
    /// - Truncates to the top 15 entries
    /// - Formats each entry as `team.prefix + player_name + team.suffix` and parses legacy `§` codes
    pub fn render_sidebar(&self) -> Option<SidebarView> {
        let objective_name = self.display_slots[DisplaySlot::Sidebar.as_index()].as_deref()?;
        self.render_objective_as_sidebar(objective_name)
    }

    /// Select the same objective as the HUD without building or sorting score rows.
    pub fn sidebar_title_for_player(&self, viewer_name: &str) -> Option<&str> {
        let name = self.sidebar_name_for_player(viewer_name)?;
        Some(&self.objectives.get(name)?.display_name)
    }

    fn sidebar_name_for_player(&self, viewer_name: &str) -> Option<&str> {
        self.get_player_team(viewer_name)
            .and_then(|t| t.color)
            .and_then(|c| self.team_sidebar_slots[c.index() as usize].as_deref())
            .filter(|name| self.objectives.contains_key(*name))
            .or_else(|| self.display_slots[DisplaySlot::Sidebar.as_index()].as_deref())
    }

    /// Fast HUD sidebar builder returning `(raw_title, Vec<"{raw_text}\t{score}">)` without
    /// allocating unused `StyledSpan` / `plain_text` buffers.
    pub fn render_sidebar_raw_for_player(&self, viewer_name: &str) -> Option<(String, Vec<String>)> {
        let obj_name = self.sidebar_name_for_player(viewer_name)?;
        let objective = self.objectives.get(obj_name)?;

        let mut rows: Vec<(&str, i32)> = self
            .scores
            .get(obj_name)
            .map(|map| {
                map.iter()
                    .filter(|(name, _)| !name.starts_with('#'))
                    .map(|(name, &score)| (name.as_str(), score))
                    .collect()
            })
            .unwrap_or_default();

        rows.sort_by(|(name_a, score_a), (name_b, score_b)| {
            score_b
                .cmp(score_a)
                .then_with(|| compare_ignore_ascii_case(name_a, name_b))
                .then_with(|| name_a.cmp(name_b))
        });
        rows.truncate(MAX_SIDEBAR_ENTRIES);

        let lines = rows
            .into_iter()
            .map(|(player_name, score)| {
                let mut line = match self.get_player_team(player_name) {
                    Some(team) => {
                        let mut s = String::with_capacity(
                            team.prefix.len() + player_name.len() + team.suffix.len() + 12,
                        );
                        s.push_str(&team.prefix);
                        s.push_str(player_name);
                        s.push_str(&team.suffix);
                        s
                    }
                    None => {
                        let mut s = String::with_capacity(player_name.len() + 12);
                        s.push_str(player_name);
                        s
                    }
                };
                use std::fmt::Write;
                let _ = write!(line, "\t{score}");
                line
            })
            .collect();

        Some((objective.display_name.clone(), lines))
    }

    /// Like [`render_sidebar`](Self::render_sidebar), but checks the player's team-color
    /// sidebar slot (`3 + team_color`) first before falling back to display slot 1,
    /// matching `GuiIngame.renderGameOverlay`.
    pub fn render_sidebar_for_player(&self, viewer_name: &str) -> Option<SidebarView> {
        if let Some(team) = self.get_player_team(viewer_name) {
            if let Some(color) = team.color {
                if let Some(obj_name) = self.team_sidebar_slots[color.index() as usize].as_deref() {
                    if let Some(view) = self.render_objective_as_sidebar(obj_name) {
                        return Some(view);
                    }
                }
            }
        }
        self.render_sidebar()
    }

    fn render_objective_as_sidebar(&self, objective_name: &str) -> Option<SidebarView> {
        let objective = self.objectives.get(objective_name)?;

        let mut rows: Vec<(&str, i32)> = self
            .scores
            .get(objective_name)
            .map(|map| {
                map.iter()
                    .filter(|(name, _)| !name.starts_with('#'))
                    .map(|(name, &score)| (name.as_str(), score))
                    .collect()
            })
            .unwrap_or_default();

        // Top-to-bottom order matching GuiIngame.renderScoreboard + Score.scoreComparator:
        // highest score first; ties break alphabetically ascending (case-insensitive).
        rows.sort_by(|(name_a, score_a), (name_b, score_b)| {
            score_b
                .cmp(score_a)
                .then_with(|| compare_ignore_ascii_case(name_a, name_b))
                .then_with(|| name_a.cmp(name_b))
        });
        rows.truncate(MAX_SIDEBAR_ENTRIES);

        let entries = rows
            .into_iter()
            .map(|(player_name, score)| {
                let raw_text = self.format_player_name(player_name);
                let spans = parse_legacy_codes(&raw_text);
                let plain_text = strip_formatting(&raw_text);
                SidebarEntry {
                    player_name: player_name.to_owned(),
                    raw_text,
                    spans,
                    plain_text,
                    score,
                }
            })
            .collect();

        let title_spans = parse_legacy_codes(&objective.display_name);
        let plain_title = strip_formatting(&objective.display_name);

        Some(SidebarView {
            objective_name: objective.name.clone(),
            raw_title: objective.display_name.clone(),
            title_spans,
            plain_title,
            entries,
        })
    }
}

fn compare_ignore_ascii_case(a: &str, b: &str) -> Ordering {
    let mut ca = a.chars().flat_map(char::to_lowercase);
    let mut cb = b.chars().flat_map(char::to_lowercase);
    loop {
        match (ca.next(), cb.next()) {
            (Some(x), Some(y)) => match x.cmp(&y) {
                Ordering::Equal => continue,
                ord => return ord,
            },
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
        }
    }
}

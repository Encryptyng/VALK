//! Spectator menu targets, team selection and fade timing.

use crate::session::GameSession;
use valkyria_protocol::ClientPacket;
use valkyria_ui::extra_menus::{SpectatorHudState, SpectatorMenuCategory, SpectatorMenuItem};

#[derive(Clone)]
enum Target {
    Player([u8; 16]),
    Team(String),
}

/// The view and its hotbar destinations change together. A slot never holds
/// both a player and a team after a category change.
#[derive(Default)]
pub(in crate::session) struct SpectatorMenu {
    pub(in crate::session) hud: SpectatorHudState,
    last_active_secs: f64,
    targets: [Option<Target>; 9],
}

impl SpectatorMenu {
    pub(in crate::session) fn interact(&mut self, now_secs: f64) {
        self.last_active_secs = now_secs;
        self.hud.alpha = 1.0;
    }

    pub(in crate::session) fn close(&mut self) {
        self.hud.close();
        self.targets = Default::default();
    }

    fn set_category(&mut self, category: SpectatorMenuCategory) {
        self.hud.category = category;
        self.hud.slots = Default::default();
        self.targets = Default::default();
        self.hud.slots[8] = Some(SpectatorMenuItem::close_menu());
    }

    fn add_target(&mut self, slot: usize, target: Target, name: String, enabled: bool) {
        let icon_color = match target {
            Target::Player(_) => [0.35, 0.72, 0.95, 1.0],
            Target::Team(_) => [0.95, 0.76, 0.22, 1.0],
        };
        self.hud.slots[slot] = Some(SpectatorMenuItem {
            name,
            icon_color,
            enabled,
            target_category: None,
            is_close: false,
        });
        self.targets[slot] = Some(target);
    }
}

impl GameSession {
    /// Exact vanilla 1.8.9 `GuiSpectator` root menu open (`BaseSpectatorGroup.java`, `TeleportToPlayer.java:68`, `TeleportToTeam.java:61`).
    pub(crate) fn open_spectator_root(&mut self) {
        self.spectator.hud.open_root();
        self.spectator.interact(self.elapsed_secs);
        self.spectator.targets = Default::default();
        let has_non_spec_player = self.tab_players.values().any(|tp| tp.gamemode != 3);
        let has_active_team = self.scoreboard.teams.values().any(|team| {
            team.members
                .iter()
                .any(|m| self.tab_players.values().any(|tp| tp.gamemode != 3 && tp.name == *m))
        });
        if let Some(item) = &mut self.spectator.hud.slots[0] {
            item.enabled = has_non_spec_player;
        }
        if let Some(item) = &mut self.spectator.hud.slots[1] {
            item.enabled = has_active_team;
        }
    }

    /// Updates `spectator.hud.alpha` using exact vanilla `GuiSpectator.func_175265_c()`
    /// (`GuiSpectator.java:34-44`: stays opaque for 3s, fades linearly over 2s, closes at 5s).
    pub(crate) fn tick_spectator_hud_fade(&mut self) {
        if !self.spectator.hud.open {
            return;
        }
        let rem = self.spectator.last_active_secs - self.elapsed_secs + 5.0;
        let alpha = ((rem as f32) / 2.0).clamp(0.0, 1.0);
        if alpha <= 0.0 {
            self.spectator.close();
        } else {
            self.spectator.hud.alpha = alpha;
        }
    }

    /// Populates the Spectator HUD with non-spectator players sorted by UUID
    /// (`TeleportToPlayer.java:22-39`), optionally filtered to a scoreboard team's members.
    pub(in crate::session) fn populate_spectator_players(&mut self, team_filter: Option<&str>) {
        let team_members = team_filter.and_then(|name| self.scoreboard.teams.get(name));
        let mut players: Vec<([u8; 16], String)> = self
            .tab_players
            .iter()
            .filter(|(_, tp)| tp.gamemode != 3 && team_members.is_none_or(|team| team.members.contains(&tp.name)))
            .map(|(&uuid, tp)| (uuid, tp.name.clone()))
            .collect();
        players.sort_by(|a, b| a.0.cmp(&b.0));

        self.spectator.set_category(SpectatorMenuCategory::TeleportToPlayer);
        for (i, (uuid, name)) in players.into_iter().take(7).enumerate() {
            self.spectator.add_target(i, Target::Player(uuid), name, true);
        }
    }

    /// Populates the Spectator HUD with scoreboard teams (`TeleportToTeam.java:26-131`).
    pub(in crate::session) fn populate_spectator_teams(&mut self) {
        let mut teams: Vec<(String, bool)> = self
            .scoreboard
            .teams
            .iter()
            .map(|(team_name, team)| {
                let has_online = team
                    .members
                    .iter()
                    .any(|m| self.tab_players.values().any(|tp| tp.gamemode != 3 && tp.name == *m));
                (team_name.clone(), has_online)
            })
            .collect();
        teams.sort_by(|a, b| a.0.cmp(&b.0));

        self.spectator.set_category(SpectatorMenuCategory::TeleportToTeam);
        for (i, (name, enabled)) in teams.into_iter().take(7).enumerate() {
            self.spectator.add_target(i, Target::Team(name.clone()), name, enabled);
        }
    }

    /// Activates slot `slot` (`0..=8`) in the open Spectator HUD (`SpectatorMenu.java:82-91`).
    pub(crate) fn activate_spectator_slot(&mut self, slot: u8) {
        if !self.spectator.hud.open {
            return;
        }
        self.spectator.interact(self.elapsed_secs);
        self.spectator.hud.select_slot(slot);
        let Some(item) = self.spectator.hud.selected_item().cloned() else {
            return;
        };
        if !item.enabled {
            return;
        }
        if item.is_close {
            self.spectator.close();
        } else if let Some(target_cat) = item.target_category {
            match target_cat {
                SpectatorMenuCategory::TeleportToPlayer => {
                    self.populate_spectator_players(None);
                }
                SpectatorMenuCategory::TeleportToTeam => {
                    self.populate_spectator_teams();
                }
                SpectatorMenuCategory::Root => {
                    self.open_spectator_root();
                }
            }
        } else {
            let index = usize::from(self.spectator.hud.selected_slot);
            match self.spectator.targets[index].clone() {
                Some(Target::Player(uuid)) => {
                    let _ = self.client.send(ClientPacket::Spectate(uuid));
                    self.spectator.close();
                }
                Some(Target::Team(name)) => self.populate_spectator_players(Some(&name)),
                None => {}
            }
        }
    }
}

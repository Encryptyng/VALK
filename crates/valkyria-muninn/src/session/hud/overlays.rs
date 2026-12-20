//! Title, action bar, tab list and achievement overlays.

use crate::session::GameSession;
use crate::session::render_items::{
    TAB_HEAD_ALEX_ICON_KEY, TAB_HEAD_STEVE_ICON_KEY, parse_uuid_str, tab_head_ui_icon_key,
};
use valkyria_assets::skins::is_slim_default_skin as is_slim_skin;
use valkyria_chat::DisplaySlot;
use valkyria_entities::EntityKind;
use valkyria_ui::achievements_and_stats::build_achievement_toast;
use valkyria_ui::extra_menus::build_spectator_hud;
use valkyria_ui::tab_and_overlays::{
    TabListState, TabPlayerEntry, TabPlayerHead, build_tab_list_overlay_with_heads, build_title_and_actionbar_ex,
    tab_head_should_flip,
};
use valkyria_ui::{ScaledResolution, ScreenDrawBatches, ScreenTexture};
use std::sync::Arc;

impl GameSession {
    /// Version-cached wrapper around [`Self::build_overlay_batches`] returning `(version, Arc)`
    /// for GPU-side zero-upload caching when ActionBar/Title/Held-Item text & alpha are steady.
    pub fn build_overlay_batches_cached(
        &self,
        resolution: ScaledResolution,
        tab_down: bool,
        in_water: bool,
        partial_ticks: f32,
    ) -> Option<(u64, Arc<ScreenDrawBatches>)> {
        // Dynamic animated/interactive overlays (Achievement toast, Spectator menu)
        // bypass steady-state caching and bump the version so GPU uploads fresh geometry.
        // TAB Player List IS cached via exact input hashing so holding TAB in 544-entity hubs
        // promotes directly to GPU `VkRetainedBuf` with zero CPU quad rebuilds!
        let toast_active = self.achievement_toast.is_visible_at(self.elapsed_secs);
        let spec_open = self.gamemode == 3 && self.spectator.hud.open;
        if toast_active || spec_open {
            let built = self.build_overlay_batches(resolution, tab_down, in_water, partial_ticks);
            let mut cache = self.caches.overlay_batches.borrow_mut();
            cache.key_hash = 0;
            cache.version = cache.version.wrapping_add(1).max(1);
            cache.batches = built.map(Arc::new);
            return cache.batches.as_ref().map(|b| (cache.version, Arc::clone(b)));
        }

        // Fast zero-alloc check: if no title, actionbar, held-item tooltip, or TAB list is visible, return None!
        let held_ticks = if self.gamemode == 3 {
            0
        } else {
            self.titles.held_item_ticks_left
        };
        let held_alpha = if held_ticks > 0 && !self.titles.held_item_name.is_empty() {
            valkyria_ui::tab_and_overlays::held_item_alpha_byte(held_ticks)
        } else {
            0
        };
        let action_alpha = if self.titles.action_bar_ticks_left > 0 && !self.titles.action_bar.is_empty() {
            let a =
                valkyria_ui::tab_and_overlays::action_bar_alpha_byte(self.titles.action_bar_ticks_left, partial_ticks);
            if a > 8 { a } else { 0 }
        } else {
            0
        };
        let title_alpha = if self.titles.title_ticks_left > 0
            && (!self.titles.title.is_empty() || !self.titles.subtitle.is_empty())
        {
            let a = valkyria_ui::tab_and_overlays::title_alpha_byte(
                self.titles.title_ticks_left,
                self.titles.fade_in,
                self.titles.stay,
                self.titles.fade_out,
                partial_ticks,
            );
            if a > 8 { a } else { 0 }
        } else {
            0
        };

        if !tab_down && held_alpha == 0 && action_alpha == 0 && title_alpha == 0 {
            let mut cache = self.caches.overlay_batches.borrow_mut();
            if cache.batches.is_some() {
                cache.key_hash = 0;
                cache.batches = None;
            }
            return None;
        }

        // Hash all visual inputs (text + exact alpha bytes + layout + TAB list state + obf_tick if `§k` present).
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix_u64 = |h: &mut u64, v: u64| {
            *h ^= v;
            *h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        let mix_bytes = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= u64::from(b);
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            mix_u64(h, 0xff);
        };
        mix_u64(&mut h, u64::from(resolution.display_width));
        mix_u64(&mut h, u64::from(resolution.display_height));
        mix_u64(&mut h, u64::from(resolution.scale_factor));
        mix_u64(&mut h, u64::from(valkyria_ui::quad::force_unicode_font()));
        mix_u64(&mut h, u64::from(self.gamemode == 0 || self.gamemode == 2));
        mix_u64(&mut h, u64::from(tab_down));
        mix_u64(&mut h, u64::from(held_alpha));
        if held_alpha > 0 {
            mix_bytes(&mut h, self.titles.held_item_name.as_bytes());
        }
        mix_u64(&mut h, u64::from(action_alpha));
        if action_alpha > 0 {
            mix_bytes(&mut h, self.titles.action_bar.as_bytes());
            if self.record_is_playing {
                mix_u64(&mut h, self.titles.action_bar_ticks_left as u64);
                mix_u64(&mut h, (partial_ticks.clamp(0.0, 1.0) * 20.0) as u64);
            }
        }
        mix_u64(&mut h, u64::from(title_alpha));
        if title_alpha > 0 {
            mix_bytes(&mut h, self.titles.title.as_bytes());
            mix_bytes(&mut h, self.titles.subtitle.as_bytes());
        }
        // Include `obf_tick` only when active overlay text actually uses `§k` obfuscation.
        let mut has_obf = (held_alpha > 0
            && (self.titles.held_item_name.contains("§k") || self.titles.held_item_name.contains("§K")))
            || (action_alpha > 0 && (self.titles.action_bar.contains("§k") || self.titles.action_bar.contains("§K")))
            || (title_alpha > 0
                && (self.titles.title.contains("§k")
                    || self.titles.title.contains("§K")
                    || self.titles.subtitle.contains("§k")
                    || self.titles.subtitle.contains("§K")));
        if tab_down {
            let list_obj = self.scoreboard.objective_in_slot(DisplaySlot::List);
            mix_u64(&mut h, u64::from(self.is_singleplayer));
            mix_u64(&mut h, u64::from(self.gamemode));
            mix_u64(&mut h, u64::from(self.self_skin_parts));
            mix_u64(&mut h, u64::from(self.self_slim_arms));
            mix_u64(&mut h, self.uploaded_ui_icon_keys.len() as u64);
            mix_u64(
                &mut h,
                u64::from(self.uploaded_ui_icon_keys.contains(&TAB_HEAD_STEVE_ICON_KEY)),
            );
            mix_u64(
                &mut h,
                u64::from(self.uploaded_ui_icon_keys.contains(&TAB_HEAD_ALEX_ICON_KEY)),
            );
            if let Some(ref hdr) = self.tab_header {
                mix_bytes(&mut h, hdr.as_bytes());
                if hdr.contains("§k") || hdr.contains("§K") {
                    has_obf = true;
                }
            }
            mix_u64(&mut h, 0xfe);
            if let Some(ref ftr) = self.tab_footer {
                mix_bytes(&mut h, ftr.as_bytes());
                if ftr.contains("§k") || ftr.contains("§K") {
                    has_obf = true;
                }
            }
            if let Some(obj) = list_obj {
                mix_bytes(&mut h, obj.name.as_bytes());
                mix_u64(&mut h, u64::from(obj.render_type == valkyria_chat::RenderType::Hearts));
            }
            let local_uuid = parse_uuid_str(&self.self_uuid);
            // Single O(N_entities) pass to collect remote player skin_parts (avoids O(N_tab * N_entities)!).
            let mut player_skin_parts: valkyria_world::FastHashMap<[u8; 16], u8> =
                valkyria_world::FastHashMap::default();
            for (_, e) in self.entities.iter() {
                if let EntityKind::Player { uuid, .. } = e.kind {
                    if let Some(parts) = self
                        .extended_entities
                        .state(e.id)
                        .and_then(|s| s.player())
                        .map(|pm| pm.skin_parts)
                    {
                        player_skin_parts.insert(uuid, parts);
                    }
                }
            }
            let mut tab_sum: u64 = 0;
            let mut tab_xor: u64 = 0;
            if self.tab_players.is_empty() {
                mix_bytes(&mut h, self.username.as_bytes());
                if let Some(u) = local_uuid {
                    mix_bytes(&mut h, &u);
                    mix_u64(
                        &mut h,
                        u64::from(self.uploaded_ui_icon_keys.contains(&tab_head_ui_icon_key(u))),
                    );
                }
            } else {
                mix_u64(&mut h, self.tab_players.len() as u64);
                for (&uuid, p) in &self.tab_players {
                    let mut eh: u64 = 0xcbf2_9ce4_8422_2325;
                    mix_bytes(&mut eh, &uuid);
                    mix_bytes(&mut eh, p.name.as_bytes());
                    if p.name.contains("§k") || p.name.contains("§K") {
                        has_obf = true;
                    }
                    if let Some(ref dn) = p.display_name {
                        mix_bytes(&mut eh, dn.as_bytes());
                        if dn.contains("§k") || dn.contains("§K") {
                            has_obf = true;
                        }
                    }
                    mix_u64(&mut eh, p.ping_ms as u64);
                    mix_u64(&mut eh, u64::from(p.gamemode));
                    if let Some(team) = self.scoreboard.get_player_team(&p.name) {
                        mix_bytes(&mut eh, team.name.as_bytes());
                        mix_bytes(&mut eh, team.prefix.as_bytes());
                        mix_bytes(&mut eh, team.suffix.as_bytes());
                        if team.prefix.contains("§k")
                            || team.prefix.contains("§K")
                            || team.suffix.contains("§k")
                            || team.suffix.contains("§K")
                        {
                            has_obf = true;
                        }
                    }
                    if let Some(obj) = list_obj {
                        mix_u64(
                            &mut eh,
                            self.scoreboard.get_score(&p.name, &obj.name).unwrap_or(0) as u64,
                        );
                    }
                    let sp = if Some(uuid) == local_uuid {
                        self.self_skin_parts
                    } else {
                        player_skin_parts.get(&uuid).copied().unwrap_or(0x7F)
                    };
                    let has_head = self.uploaded_ui_icon_keys.contains(&tab_head_ui_icon_key(uuid));
                    let slim = if Some(uuid) == local_uuid {
                        self.self_slim_arms
                    } else {
                        self.skin_cache
                            .get(uuid)
                            .map(|r| r.is_slim_alex)
                            .unwrap_or_else(|| is_slim_skin(uuid))
                    };
                    mix_u64(
                        &mut eh,
                        u64::from(sp) | (u64::from(has_head) << 8) | (u64::from(slim) << 9),
                    );
                    tab_sum = tab_sum.wrapping_add(eh);
                    tab_xor ^= eh.rotate_left(17);
                }
            }
            mix_u64(&mut h, tab_sum);
            mix_u64(&mut h, tab_xor);
        }
        if has_obf {
            mix_u64(&mut h, u64::from(valkyria_ui::quad::obfuscation_tick()));
        }
        if h == 0 {
            h = 1;
        }

        let mut cache = self.caches.overlay_batches.borrow_mut();
        if cache.key_hash == h {
            return cache.batches.as_ref().map(|b| (cache.version, Arc::clone(b)));
        }
        let built = self.build_overlay_batches(resolution, tab_down, in_water, partial_ticks);
        cache.key_hash = h;
        cache.version = cache.version.wrapping_add(1).max(1);
        cache.batches = built.map(Arc::new);
        cache.batches.as_ref().map(|b| (cache.version, Arc::clone(b)))
    }

    pub fn build_overlay_batches(
        &self,
        resolution: ScaledResolution,
        tab_down: bool,
        _in_water: bool,
        partial_ticks: f32,
    ) -> Option<ScreenDrawBatches> {
        let mut combined = ScreenDrawBatches::new();
        let mut any = false;

        // Exact vanilla `GuiIngame.java:165`: hide held-item name tooltip in Spectator mode (`gamemode == 3`).
        let titles_state = if self.gamemode == 3 {
            let mut t = self.titles.clone();
            t.held_item_ticks_left = 0;
            std::borrow::Cow::Owned(t)
        } else {
            std::borrow::Cow::Borrowed(&self.titles)
        };
        let titles = build_title_and_actionbar_ex(
            resolution,
            titles_state.as_ref(),
            partial_ticks,
            self.gamemode == 0 || self.gamemode == 2,
            self.record_is_playing,
        );
        if !titles.batches.is_empty() {
            for (tex, list) in titles.batches {
                let dst = combined.batch_mut(tex);
                let base = dst.vertices.len() as u32;
                dst.vertices.extend_from_slice(&list.vertices);
                dst.indices.extend(list.indices.into_iter().map(|i| i + base));
            }
            any = true;
        }

        if self.achievement_toast.is_visible_at(self.elapsed_secs) {
            let toast_batches = build_achievement_toast(
                resolution,
                &self.achievement_toast,
                self.elapsed_secs,
                &self.creative_state.icon_overrides,
            );
            if !toast_batches.batches.is_empty() {
                for (tex, list) in toast_batches.batches {
                    let dst = combined.batch_mut(tex);
                    let base = dst.vertices.len() as u32;
                    dst.vertices.extend_from_slice(&list.vertices);
                    dst.indices.extend(list.indices.into_iter().map(|i| i + base));
                }
                any = true;
            }
        }

        if tab_down {
            let list_obj = self
                .scoreboard
                .objective_in_slot(DisplaySlot::List)
                .map(|o| o.name.clone());
            let local_uuid = parse_uuid_str(&self.self_uuid);
            let mut entries_with_uuid: Vec<(Option<[u8; 16]>, TabPlayerEntry)> = self
                .tab_players
                .iter()
                .map(|(&uuid, raw_p)| {
                    let mut p = raw_p.clone();
                    if let Some(team) = self.scoreboard.get_player_team(&p.name) {
                        p.team_name = team.name.clone();
                        if p.display_name.is_none() {
                            let formatted = team.format_name(&p.name);
                            if formatted != p.name {
                                p.display_name = Some(formatted);
                            }
                        }
                    }
                    if let Some(ref obj_name) = list_obj {
                        p.score = Some(self.scoreboard.get_score(&p.name, obj_name).unwrap_or(0));
                    }
                    (Some(uuid), p)
                })
                .collect();
            if entries_with_uuid.is_empty() {
                entries_with_uuid.push((
                    local_uuid,
                    TabPlayerEntry {
                        name: self.username.clone(),
                        display_name: None,
                        ping_ms: 0,
                        gamemode: self.gamemode,
                        score: None,
                        team_name: String::new(),
                    },
                ));
            }
            // Exact vanilla `GuiIngame.java:244-252`: in singleplayer, hide Tab overlay when <= 1 player & no List objective!
            let show_tab = !self.is_singleplayer || entries_with_uuid.len() > 1 || list_obj.is_some();
            if show_tab {
                // Single O(N_entities) pass to map player UUID -> skin_parts (fixes O(N_tab * N_entities)!).
                let mut player_skin_parts: valkyria_world::FastHashMap<[u8; 16], u8> =
                    valkyria_world::FastHashMap::default();
                for (_, e) in self.entities.iter() {
                    if let EntityKind::Player { uuid, .. } = e.kind {
                        if let Some(parts) = self
                            .extended_entities
                            .state(e.id)
                            .and_then(|s| s.player())
                            .map(|pm| pm.skin_parts)
                        {
                            player_skin_parts.insert(uuid, parts);
                        }
                    }
                }
                let mut players = Vec::with_capacity(entries_with_uuid.len());
                let mut heads = Vec::with_capacity(entries_with_uuid.len());
                for (uuid_opt, entry) in entries_with_uuid {
                    let is_local_player = uuid_opt.is_some() && uuid_opt == local_uuid;
                    let skin_parts = if is_local_player {
                        self.self_skin_parts
                    } else if let Some(u) = uuid_opt {
                        player_skin_parts.get(&u).copied().unwrap_or(0x7F)
                    } else {
                        0x7F
                    };
                    let head_key_opt = uuid_opt
                        .map(tab_head_ui_icon_key)
                        .filter(|k| self.uploaded_ui_icon_keys.contains(k))
                        .or_else(|| {
                            let slim = if is_local_player {
                                self.self_slim_arms
                            } else if let Some(u) = uuid_opt {
                                self.skin_cache
                                    .get(u)
                                    .map(|r| r.is_slim_alex)
                                    .unwrap_or_else(|| is_slim_skin(u))
                            } else {
                                false
                            };
                            if slim && self.uploaded_ui_icon_keys.contains(&TAB_HEAD_ALEX_ICON_KEY) {
                                Some(TAB_HEAD_ALEX_ICON_KEY)
                            } else if self.uploaded_ui_icon_keys.contains(&TAB_HEAD_STEVE_ICON_KEY) {
                                Some(TAB_HEAD_STEVE_ICON_KEY)
                            } else {
                                None
                            }
                        });
                    let head = head_key_opt.map(|k| {
                        let show_hat = (skin_parts & 0x40) != 0;
                        let cape_enabled = (skin_parts & 0x01) != 0;
                        TabPlayerHead::new(ScreenTexture::DynamicUiIcon(k))
                            .with_hat(show_hat)
                            .with_flip(tab_head_should_flip(&entry.name, cape_enabled))
                    });
                    players.push(entry);
                    heads.push(head);
                }
                let tab_objective_is_hearts = list_obj
                    .as_ref()
                    .and_then(|name| self.scoreboard.objectives.get(name))
                    .is_some_and(|obj| obj.render_type == valkyria_chat::RenderType::Hearts);
                let tab_state = TabListState {
                    header: self.tab_header.clone(),
                    footer: self.tab_footer.clone(),
                    players,
                    tab_objective_is_hearts,
                };
                let tab_batches = build_tab_list_overlay_with_heads(resolution, &tab_state, &heads);
                if !tab_batches.batches.is_empty() {
                    for (tex, list) in tab_batches.batches {
                        let dst = combined.batch_mut(tex);
                        let base = dst.vertices.len() as u32;
                        dst.vertices.extend_from_slice(&list.vertices);
                        dst.indices.extend(list.indices.into_iter().map(|i| i + base));
                    }
                    any = true;
                }
            }
        }

        if self.gamemode == 3 && self.spectator.hud.open {
            let spec_batches = build_spectator_hud(resolution, &self.spectator.hud);
            if !spec_batches.batches.is_empty() {
                for (tex, list) in spec_batches.batches {
                    let dst = combined.batch_mut(tex);
                    let base = dst.vertices.len() as u32;
                    dst.vertices.extend_from_slice(&list.vertices);
                    dst.indices.extend(list.indices.into_iter().map(|i| i + base));
                }
                any = true;
            }
        }

        if any { Some(combined) } else { None }
    }
}

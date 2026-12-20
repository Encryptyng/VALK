//! Minecraft 1.8.9 `EntityPlayerSP` capabilities, potion effects, item-use
//! tracking, double-tap sprint/flight controls, and creative vertical flight.
//!
//! Derived directly from decompiled vanilla 1.8.9:
//! - `net.minecraft.entity.player.PlayerCapabilities`
//! - `net.minecraft.network.play.server.S39PacketPlayerAbilities`
//! - `net.minecraft.network.play.client.C13PacketPlayerAbilities`
//! - `net.minecraft.potion.Potion` & `net.minecraft.potion.PotionEffect`
//! - `net.minecraft.entity.player.EntityPlayer` (`setItemInUse`, `onUpdate`, `onLivingUpdate`, `moveEntityWithHeading`)
//! - `net.minecraft.item.ItemBow` (`onPlayerStoppedUsing`), `ItemFood`, `ItemPotion`, `ItemSword`
//! - `net.minecraft.client.entity.EntityPlayerSP` (`onLivingUpdate`)

use std::collections::BTreeMap;

use crate::{PlayerInput, PlayerPhysicsState};

/// Default creative/spectator flying speed (`PlayerCapabilities.flySpeed = 0.05F`).
pub const DEFAULT_FLY_SPEED: f32 = 0.05;
/// Default player walk speed (`PlayerCapabilities.walkSpeed = 0.1F`).
pub const DEFAULT_WALK_SPEED: f32 = 0.1;

/// `S39PacketPlayerAbilities` / `C13PacketPlayerAbilities` flag bit for invulnerability.
pub const ABILITY_FLAG_DISABLE_DAMAGE: u8 = 1 << 0;
/// `S39PacketPlayerAbilities` / `C13PacketPlayerAbilities` flag bit for active flight.
pub const ABILITY_FLAG_IS_FLYING: u8 = 1 << 1;
/// `S39PacketPlayerAbilities` / `C13PacketPlayerAbilities` flag bit for flight permission.
pub const ABILITY_FLAG_ALLOW_FLYING: u8 = 1 << 2;
/// `S39PacketPlayerAbilities` / `C13PacketPlayerAbilities` flag bit for creative mode.
pub const ABILITY_FLAG_IS_CREATIVE_MODE: u8 = 1 << 3;

/// Standard item-use duration for food and drinkable potions (`32` ticks = 1.6s).
pub const ITEM_USE_DURATION_CONSUME: u32 = 32;
/// Standard item-use duration for bows and sword blocking (`72000` ticks = 1h).
pub const ITEM_USE_DURATION_CONTINUOUS: u32 = 72_000;
/// Minimum bow pull velocity required by `ItemBow.onPlayerStoppedUsing` to spawn an arrow (`0.1`).
pub const MIN_BOW_FIRE_POWER: f32 = 0.1;

/// Double-tap detection window in ticks (`EntityPlayerSP.sprintToggleTimer` & `EntityPlayer.flyToggleTimer`).
pub const DOUBLE_TAP_WINDOW_TICKS: u32 = 7;

// ============================================================================
// 1. PlayerCapabilities (S39 / C13)
// ============================================================================

/// Exact 1.8.9 `net.minecraft.entity.player.PlayerCapabilities`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerCapabilities {
    /// Invulnerability flag (`disableDamage`, bit 0 of S39/C13 flags).
    pub disable_damage: bool,
    /// Currently flying (`isFlying`, bit 1 of S39/C13 flags).
    pub is_flying: bool,
    /// Allowed to toggle flight (`allowFlying`, bit 2 of S39/C13 flags).
    pub allow_flying: bool,
    /// Creative instant-build mode (`isCreativeMode`, bit 3 of S39/C13 flags).
    pub is_creative_mode: bool,
    /// Allowed to place/break blocks (`allowEdit`, defaults to `true` in vanilla).
    pub allow_edit: bool,
    /// Flying speed scalar (`flySpeed`, default `0.05F`).
    pub fly_speed: f32,
    /// Walking speed scalar (`walkSpeed`, default `0.1F`).
    pub walk_speed: f32,
}

impl Default for PlayerCapabilities {
    fn default() -> Self {
        Self {
            disable_damage: false,
            is_flying: false,
            allow_flying: false,
            is_creative_mode: false,
            allow_edit: true,
            fly_speed: DEFAULT_FLY_SPEED,
            walk_speed: DEFAULT_WALK_SPEED,
        }
    }
}

impl PlayerCapabilities {
    /// Constructs `PlayerCapabilities` from `S39PacketPlayerAbilities` wire fields.
    ///
    /// Flag bit layout (`S39PacketPlayerAbilities.readPacketData`):
    /// - bit 0 (`0x01`): `disable_damage` (invulnerable)
    /// - bit 1 (`0x02`): `is_flying`
    /// - bit 2 (`0x04`): `allow_flying`
    /// - bit 3 (`0x08`): `is_creative_mode`
    pub fn from_s39_flags(flags: u8, fly_speed: f32, walk_speed: f32) -> Self {
        Self {
            disable_damage: (flags & ABILITY_FLAG_DISABLE_DAMAGE) != 0,
            is_flying: (flags & ABILITY_FLAG_IS_FLYING) != 0,
            allow_flying: (flags & ABILITY_FLAG_ALLOW_FLYING) != 0,
            is_creative_mode: (flags & ABILITY_FLAG_IS_CREATIVE_MODE) != 0,
            allow_edit: true,
            fly_speed,
            walk_speed,
        }
    }

    /// Updates capabilities in-place from an incoming `S39PacketPlayerAbilities` packet
    /// (`NetHandlerPlayClient.handlePlayerAbilities`), preserving `allow_edit`.
    pub fn apply_s39_flags(&mut self, flags: u8, fly_speed: f32, walk_speed: f32) {
        self.disable_damage = (flags & ABILITY_FLAG_DISABLE_DAMAGE) != 0;
        self.is_flying = (flags & ABILITY_FLAG_IS_FLYING) != 0;
        self.allow_flying = (flags & ABILITY_FLAG_ALLOW_FLYING) != 0;
        self.is_creative_mode = (flags & ABILITY_FLAG_IS_CREATIVE_MODE) != 0;
        self.fly_speed = fly_speed;
        self.walk_speed = walk_speed;
    }

    /// Encodes the four boolean ability flags for `C13PacketPlayerAbilities.writePacketData`.
    pub fn to_c13_flags(&self) -> u8 {
        let mut flags: u8 = 0;
        if self.disable_damage {
            flags |= ABILITY_FLAG_DISABLE_DAMAGE;
        }
        if self.is_flying {
            flags |= ABILITY_FLAG_IS_FLYING;
        }
        if self.allow_flying {
            flags |= ABILITY_FLAG_ALLOW_FLYING;
        }
        if self.is_creative_mode {
            flags |= ABILITY_FLAG_IS_CREATIVE_MODE;
        }
        flags
    }

    /// Synchronizes flight capability fields into `PlayerPhysicsState`.
    /// Note: in vanilla 1.8.9, `S39PacketPlayerAbilities.walkSpeed` ONLY affects FOV
    /// (`EntityPlayerSP.getFovModifier`) — NEVER `getAIMoveSpeed()` (which comes from `S20 generic.movementSpeed`)!
    pub fn apply_to_physics(&self, phys: &mut PlayerPhysicsState) {
        phys.is_flying = self.is_flying;
        phys.allow_flying = self.allow_flying;
        phys.fly_speed = self.fly_speed;
    }
}

// ============================================================================
// 2. ActivePotionEffect & PotionEffects
// ============================================================================

/// An active status effect on an entity (`net.minecraft.potion.PotionEffect`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivePotionEffect {
    /// 1.8.9 numeric potion ID (`1..=23`).
    pub id: u8,
    /// Raw wire amplifier byte from `S1DPacketEntityEffect` (reinterpreted as signed `i8`
    /// via [`Self::signed_amplifier`], matching Java's signed `byte amplifier` where `0` =
    /// level I, `1` = level II, and `-6` (`250u8`) = level `-5`).
    pub amplifier: u8,
    /// Remaining duration in 50ms game ticks.
    pub duration_ticks: i32,
    /// Whether potion particles should be rendered.
    pub show_particles: bool,
    /// Vanilla 1.8.9 `PotionEffect.isPotionDurationMax` (`NetHandlerPlayClient.java:1150`):
    /// set to `true` when `S1DPacketEntityEffect` arrives with `duration == 32767` so the
    /// inventory HUD keeps displaying `"**:**"` even after `duration_ticks` counts down!
    pub is_duration_max: bool,
}

impl ActivePotionEffect {
    /// Creates a new active potion effect from a raw wire amplifier byte.
    pub const fn new(id: u8, amplifier: u8, duration_ticks: i32, show_particles: bool) -> Self {
        Self {
            id,
            amplifier,
            duration_ticks,
            show_particles,
            is_duration_max: duration_ticks >= 32767,
        }
    }

    /// Creates a new active potion effect from an exact signed 1.8.9 `S1DPacketEntityEffect`
    /// wire byte (`-128..=127`).
    #[inline]
    pub const fn from_wire(
        id: u8,
        amplifier: i8,
        duration_ticks: i32,
        show_particles: bool,
    ) -> Self {
        Self::new(id, amplifier as u8, duration_ticks, show_particles)
    }

    /// Returns the signed 1.8.9 amplifier (`-128..=127`), matching Java `byte` sign extension.
    #[inline]
    pub const fn signed_amplifier(&self) -> i8 {
        self.amplifier as i8
    }

    /// Returns the exact signed 1-based potion level `(amplifier as i8) as i32 + 1`.
    ///
    /// For example:
    /// - `amplifier = 0` -> `1` (level I)
    /// - `amplifier = 1` -> `2` (level II)
    /// - `amplifier = 255` (`-1i8`) -> `0`
    /// - `amplifier = 250` (`-6i8`) -> `-5` (anti-jump / negative speed modifier)
    #[inline]
    pub const fn level_signed(&self) -> i32 {
        (self.amplifier as i8) as i32 + 1
    }

    /// Returns the non-negative 1-based potion level (`level_signed().max(0) as u8`).
    #[inline]
    pub const fn level(&self) -> u8 {
        let lvl = self.level_signed();
        if lvl > 0 { lvl as u8 } else { 0 }
    }

    /// Merges an incoming effect of the same ID following exact 1.8.9 `PotionEffect.combine`
    /// using signed amplifier comparison.
    pub fn combine(&mut self, incoming: ActivePotionEffect) {
        let cur_amp = self.signed_amplifier();
        let inc_amp = incoming.signed_amplifier();
        if inc_amp > cur_amp {
            self.amplifier = incoming.amplifier;
            self.duration_ticks = incoming.duration_ticks;
            self.is_duration_max = incoming.is_duration_max;
        } else if inc_amp == cur_amp && self.duration_ticks < incoming.duration_ticks {
            self.duration_ticks = incoming.duration_ticks;
            self.is_duration_max = incoming.is_duration_max;
        }
        self.show_particles = incoming.show_particles;
    }
}

/// Active potion effect map for an entity (`EntityLivingBase.activePotionsMap`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PotionEffects {
    effects: BTreeMap<u8, ActivePotionEffect>,
}

impl PotionEffects {
    // Vanilla 1.8.9 `net.minecraft.potion.Potion` ID constants
    pub const MOVE_SPEED: u8 = 1;
    pub const MOVE_SLOWDOWN: u8 = 2;
    pub const DIG_SPEED: u8 = 3;
    pub const DIG_SLOWDOWN: u8 = 4;
    pub const DAMAGE_BOOST: u8 = 5;
    pub const HEAL: u8 = 6;
    pub const HARM: u8 = 7;
    pub const JUMP_BOOST: u8 = 8;
    pub const CONFUSION: u8 = 9;
    pub const REGENERATION: u8 = 10;
    pub const RESISTANCE: u8 = 11;
    pub const FIRE_RESISTANCE: u8 = 12;
    pub const WATER_BREATHING: u8 = 13;
    pub const INVISIBILITY: u8 = 14;
    pub const BLINDNESS: u8 = 15;
    pub const NIGHT_VISION: u8 = 16;
    pub const HUNGER: u8 = 17;
    pub const WEAKNESS: u8 = 18;
    pub const POISON: u8 = 19;
    pub const WITHER: u8 = 20;
    pub const HEALTH_BOOST: u8 = 21;
    pub const ABSORPTION: u8 = 22;
    pub const SATURATION: u8 = 23;

    /// Creates an empty potion effect collection.
    pub fn new() -> Self {
        Self {
            effects: BTreeMap::new(),
        }
    }

    /// Adds or combines a potion effect (`EntityLivingBase.addPotionEffect`).
    pub fn add_effect(&mut self, effect: ActivePotionEffect) {
        if let Some(existing) = self.effects.get_mut(&effect.id) {
            existing.combine(effect);
        } else {
            self.effects.insert(effect.id, effect);
        }
    }

    /// Removes an active potion effect by ID (`EntityLivingBase.removePotionEffect`).
    pub fn remove_effect(&mut self, id: u8) -> Option<ActivePotionEffect> {
        self.effects.remove(&id)
    }

    /// Clears all active potion effects.
    pub fn clear(&mut self) {
        self.effects.clear();
    }

    /// Returns the active effect for `id`, if present.
    pub fn get(&self, id: u8) -> Option<&ActivePotionEffect> {
        self.effects.get(&id)
    }

    /// Returns `true` if potion `id` is currently active.
    pub fn has_effect(&self, id: u8) -> bool {
        self.effects.contains_key(&id)
    }

    /// Returns `true` if no potion effects are active.
    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }

    /// Returns the number of active potion effects.
    pub fn len(&self) -> usize {
        self.effects.len()
    }

    /// Iterates over all active potion effects in ascending potion-ID order.
    pub fn iter(&self) -> impl Iterator<Item = &ActivePotionEffect> {
        self.effects.values()
    }

    /// Advances all active potion durations by one tick and removes expired effects
    /// (server-side `PotionEffect.onUpdate`).
    pub fn tick_all(&mut self) {
        self.effects.retain(|_, effect| {
            if effect.duration_ticks > 0 {
                effect.duration_ticks -= 1;
            }
            effect.duration_ticks > 0
        });
    }

    /// Client-side vanilla 1.8.9 `EntityLivingBase.updatePotionEffects` (`worldObj.isRemote == true`):
    /// decrements `duration_ticks` down to `0` (`0:00`) WITHOUT removing the effect until the server
    /// explicitly sends `S1EPacketRemoveEntityEffect` (prevents anti-cheat Speed/Fly flags under lag).
    pub fn tick_client(&mut self) {
        for effect in self.effects.values_mut() {
            if effect.duration_ticks > 0 {
                effect.duration_ticks -= 1;
            }
        }
    }

    /// Returns the 1-based potion level for `id` (`0` = absent, `1` = amplifier 0, `2` = amplifier 1, ...).
    #[inline]
    pub fn effect_level(&self, id: u8) -> u8 {
        self.effects
            .get(&id)
            .map(ActivePotionEffect::level)
            .unwrap_or(0)
    }

    /// Speed (`MOVE_SPEED`) level: `0` = none, `1` = Speed I, `2` = Speed II, ...
    #[inline]
    pub fn speed_level(&self) -> u8 {
        self.effect_level(Self::MOVE_SPEED)
    }

    /// Slowness (`MOVE_SLOWDOWN`) level: `0` = none, `1` = Slowness I, `2` = Slowness II, ...
    #[inline]
    pub fn slowness_level(&self) -> u8 {
        self.effect_level(Self::MOVE_SLOWDOWN)
    }

    /// Haste (`DIG_SPEED`) level: `0` = none, `1` = Haste I, `2` = Haste II, ...
    #[inline]
    pub fn haste_level(&self) -> u8 {
        self.effect_level(Self::DIG_SPEED)
    }

    /// Jump Boost (`JUMP_BOOST`) level: `0` = none, `1` = Jump Boost I, `2` = Jump Boost II, ...
    #[inline]
    pub fn jump_boost_level(&self) -> u8 {
        self.effect_level(Self::JUMP_BOOST)
    }

    /// Returns `true` if Blindness (`BLINDNESS`) is active.
    #[inline]
    pub fn has_blindness(&self) -> bool {
        self.has_effect(Self::BLINDNESS)
    }

    /// Returns `true` if Poison (`POISON`) is active.
    #[inline]
    pub fn has_poison(&self) -> bool {
        self.has_effect(Self::POISON)
    }

    /// Returns `true` if Wither (`WITHER`) is active.
    #[inline]
    pub fn has_wither(&self) -> bool {
        self.has_effect(Self::WITHER)
    }

    /// Returns the signed 1-based potion level for `id` (`0` = absent or amplifier `-1`,
    /// `1` = amplifier `0`, `-5` = amplifier `-6` / `250u8`, ...).
    #[inline]
    pub fn effect_level_signed(&self, id: u8) -> i32 {
        self.effects
            .get(&id)
            .map(ActivePotionEffect::level_signed)
            .unwrap_or(0)
    }

    /// Signed Speed (`MOVE_SPEED`) level: `0` = none, `1` = Speed I, `-5` = amplifier `-6`.
    #[inline]
    pub fn speed_level_signed(&self) -> i32 {
        self.effect_level_signed(Self::MOVE_SPEED)
    }

    /// Signed Slowness (`MOVE_SLOWDOWN`) level: `0` = none, `1` = Slowness I, `-1` = amplifier `-2`.
    #[inline]
    pub fn slowness_level_signed(&self) -> i32 {
        self.effect_level_signed(Self::MOVE_SLOWDOWN)
    }

    /// Signed Jump Boost (`JUMP_BOOST`) level: `0` = none, `1` = Jump Boost I, `-5` = amplifier `-6`.
    #[inline]
    pub fn jump_boost_level_signed(&self) -> i32 {
        self.effect_level_signed(Self::JUMP_BOOST)
    }

    /// Applies movement- and sprint-affecting potion states to `PlayerPhysicsState`.
    pub fn apply_to_physics(&self, phys: &mut PlayerPhysicsState) {
        phys.speed_potion_level = self.speed_level_signed();
        phys.slowness_potion_level = self.slowness_level_signed();
        phys.jump_boost_level = self.jump_boost_level_signed();
        phys.has_blindness = self.has_blindness();
    }
}

// ============================================================================
// 3. ItemUseKind, ItemUseEvent, ItemUseTracker
// ============================================================================

/// Active right-click item-use action (`net.minecraft.item.EnumAction`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ItemUseKind {
    #[default]
    None,
    EatFood,
    DrinkPotion,
    DrawBow,
    BlockSword,
}

impl ItemUseKind {
    /// Vanilla 1.8.9 `Item.getMaxItemUseDuration`:
    /// - `32` ticks for `ItemFood` and `ItemPotion`
    /// - `72000` ticks for `ItemBow` and `ItemSword`
    #[inline]
    pub const fn default_max_duration(self) -> u32 {
        match self {
            Self::None => 0,
            Self::EatFood | Self::DrinkPotion => ITEM_USE_DURATION_CONSUME,
            Self::DrawBow | Self::BlockSword => ITEM_USE_DURATION_CONTINUOUS,
        }
    }
}

/// Event emitted by [`ItemUseTracker::tick`] when an item-use action finishes or is released.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum ItemUseEvent {
    #[default]
    None,
    /// Food or potion reached `max_duration` (`32` ticks) and finished consuming.
    FinishedConsume,
    /// Bow was released with normalized draw power in `[0.0, 1.0]`.
    ReleasedBow { power: f32 },
    /// Sword blocking was released.
    ReleasedBlock,
}

/// Tracks continuous right-click item usage (`EntityPlayer.setItemInUse` / `onUpdate`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemUseTracker {
    pub kind: ItemUseKind,
    pub item_id: i16,
    pub ticks_used: u32,
    pub max_duration: u32,
}

impl Default for ItemUseTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ItemUseTracker {
    /// Creates an idle `ItemUseTracker`.
    pub const fn new() -> Self {
        Self {
            kind: ItemUseKind::None,
            item_id: -1,
            ticks_used: 0,
            max_duration: 0,
        }
    }

    /// Starts using an item with its vanilla 1.8.9 default max duration (`EntityPlayer.setItemInUse`).
    pub fn start_using(&mut self, kind: ItemUseKind, item_id: i16) {
        self.start_using_with_duration(kind, item_id, kind.default_max_duration());
    }

    /// Starts using an item with an explicit `max_duration` in ticks.
    pub fn start_using_with_duration(&mut self, kind: ItemUseKind, item_id: i16, max_duration: u32) {
        if kind == ItemUseKind::None || max_duration == 0 {
            self.clear();
            return;
        }
        self.kind = kind;
        self.item_id = item_id;
        self.ticks_used = 0;
        self.max_duration = max_duration;
    }

    /// Clears the active item-use state (`EntityPlayer.clearItemInUse`).
    pub fn clear(&mut self) {
        self.kind = ItemUseKind::None;
        self.item_id = -1;
        self.ticks_used = 0;
        self.max_duration = 0;
    }

    /// Returns `true` if any item is currently being used (`EntityPlayer.isUsingItem`).
    #[inline]
    pub const fn is_using(&self) -> bool {
        !matches!(self.kind, ItemUseKind::None)
    }

    /// Returns `true` if currently sword-blocking (`EntityPlayer.isBlocking`).
    #[inline]
    pub const fn is_blocking(&self) -> bool {
        matches!(self.kind, ItemUseKind::BlockSword)
    }

    /// Remaining use ticks (`EntityPlayer.itemInUseCount`).
    #[inline]
    pub const fn remaining_ticks(&self) -> u32 {
        self.max_duration.saturating_sub(self.ticks_used)
    }

    /// Clears active item use if the currently held item ID no longer matches (`EntityPlayer.onUpdate`).
    pub fn on_held_item_changed(&mut self, current_item_id: i16) {
        if self.is_using() && self.item_id != current_item_id {
            self.clear();
        }
    }

    /// Exact 1.8.9 bow draw curve from `ItemBow.onPlayerStoppedUsing`:
    ///
    /// ```text
    /// f = ticks_used / 20.0
    /// f = (f * f + f * 2.0) / 3.0
    /// f = min(f, 1.0)
    /// ```
    ///
    /// Note: vanilla `ItemBow.onPlayerStoppedUsing` discards shots with `f < 0.1`
    /// (fewer than 3 ticks drawn) and fires full-crit arrows at `f == 1.0` (>= 20 ticks).
    #[inline]
    pub fn bow_pull_velocity(ticks_used: u32) -> f32 {
        let f = (ticks_used as f32) / 20.0_f32;
        let f = (f * f + f * 2.0_f32) / 3.0_f32;
        f.min(1.0_f32)
    }

    /// Advances item-use state by one 50ms tick.
    ///
    /// - While `holding_rmb` is `true`, increments `ticks_used`; if `EatFood` or
    ///   `DrinkPotion` reaches `max_duration` (`32`), clears state and returns
    ///   [`ItemUseEvent::FinishedConsume`].
    /// - When `holding_rmb` becomes `false`, clears state and returns
    ///   [`ItemUseEvent::ReleasedBow`] for `DrawBow`, [`ItemUseEvent::ReleasedBlock`]
    ///   for `BlockSword`, or [`ItemUseEvent::None`] for interrupted consume items.
    pub fn tick(&mut self, holding_rmb: bool) -> ItemUseEvent {
        if self.kind == ItemUseKind::None {
            return ItemUseEvent::None;
        }

        if !holding_rmb {
            let event = match self.kind {
                ItemUseKind::DrawBow => ItemUseEvent::ReleasedBow {
                    power: Self::bow_pull_velocity(self.ticks_used),
                },
                ItemUseKind::BlockSword => ItemUseEvent::ReleasedBlock,
                ItemUseKind::EatFood | ItemUseKind::DrinkPotion | ItemUseKind::None => {
                    ItemUseEvent::None
                }
            };
            self.clear();
            return event;
        }

        self.ticks_used = self.ticks_used.saturating_add(1);
        if self.ticks_used >= self.max_duration {
            let event = match self.kind {
                ItemUseKind::EatFood | ItemUseKind::DrinkPotion => ItemUseEvent::FinishedConsume,
                ItemUseKind::DrawBow | ItemUseKind::BlockSword | ItemUseKind::None => {
                    ItemUseEvent::None
                }
            };
            self.clear();
            return event;
        }

        ItemUseEvent::None
    }
}

// ============================================================================
// 4. DoubleTapController (EntityPlayerSP.onLivingUpdate)
// ============================================================================

/// Exact 1.8.9 `EntityPlayerSP.onLivingUpdate` double-tap controller for:
/// - Double-tapping `W` within `7` ticks (`sprint_toggle_timer`) -> starts sprinting
/// - Double-tapping `Space` within `7` ticks (`fly_toggle_timer`) when
///   `capabilities.allow_flying` -> toggles `capabilities.is_flying` and signals
///   `C13PacketPlayerAbilities`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DoubleTapController {
    /// Remaining ticks in the double-tap `W` sprint window (`EntityPlayerSP.sprintToggleTimer`).
    pub sprint_toggle_timer: u32,
    /// Remaining ticks in the double-tap `Space` flight window (`EntityPlayer.flyToggleTimer`).
    pub fly_toggle_timer: u32,
    /// Previous tick's forward threshold state (`moveForward >= 0.8F`).
    pub prev_forward: bool,
    /// Previous tick's jump key state (`movementInput.jump`).
    pub prev_jump: bool,
    /// Previous tick's sneak key state (`movementInput.sneak`).
    pub prev_sneak: bool,
}

impl DoubleTapController {
    /// Creates a new `DoubleTapController` with all timers and edge states cleared.
    pub const fn new() -> Self {
        Self {
            sprint_toggle_timer: 0,
            fly_toggle_timer: 0,
            prev_forward: false,
            prev_jump: false,
            prev_sneak: false,
        }
    }

    /// Resets timers and previous-tick key states (e.g. on respawn or screen open).
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Processes only the double-tap `W` sprint logic from `EntityPlayerSP.onLivingUpdate`
    /// (lines 503-505, 543-584), including backward (`W+S`) cancellation, horizontal
    /// collision cancellation, and riding guard.
    ///
    /// Returns `true` if sprinting was newly activated on this tick.
    #[allow(clippy::too_many_arguments)]
    pub fn tick_sprint_double_tap_with_backward(
        &mut self,
        forward: bool,
        backward: bool,
        sneak: bool,
        sprint_key: bool,
        using_item: bool,
        is_riding: bool,
        allow_flying: bool,
        phys: &mut PlayerPhysicsState,
    ) -> bool {
        if self.sprint_toggle_timer > 0 {
            self.sprint_toggle_timer -= 1;
        }

        let prev_sneak = self.prev_sneak;
        let prev_forward = self.prev_forward;
        let riding = is_riding || phys.is_riding;

        // EntityPlayerSP lines 547-551: item use scales movement by 0.2 (< 0.8) and clears timer.
        if using_item && !riding {
            self.sprint_toggle_timer = 0;
        }

        // W+S cancel to moveForward == 0.0 (< 0.8); sneaking scales by 0.3 (< 0.8);
        // item use scales by 0.2 (< 0.8) ONLY when not riding (`EntityPlayerSP.java:547`).
        let effective_forward = forward && !backward;
        let forward_high = effective_forward && !sneak && (!using_item || riding);

        self.prev_sneak = sneak;
        self.prev_forward = forward_high;

        let has_enough_food = (phys.food_level as f32) > 6.0_f32 || allow_flying;
        let was_sprinting = phys.sprinting;

        // EntityPlayerSP lines 558-571
        if phys.on_ground
            && !prev_sneak
            && !prev_forward
            && forward_high
            && !phys.sprinting
            && has_enough_food
            && !using_item
            && !phys.has_blindness
        {
            if self.sprint_toggle_timer == 0 && !sprint_key {
                self.sprint_toggle_timer = DOUBLE_TAP_WINDOW_TICKS;
            } else {
                phys.set_sprinting(true);
            }
        }

        // EntityPlayerSP lines 573-580
        if !phys.sprinting
            && forward_high
            && has_enough_food
            && !using_item
            && !phys.has_blindness
            && sprint_key
        {
            phys.set_sprinting(true);
        }

        // EntityPlayerSP lines 582-584
        if phys.sprinting
            && (!forward_high || phys.is_collided_horizontally || !has_enough_food)
        {
            phys.set_sprinting(false);
        }

        !was_sprinting && phys.sprinting
    }

    /// Processes only the double-tap `W` sprint logic from `EntityPlayerSP.onLivingUpdate`
    /// (lines 503-505, 543-584).
    ///
    /// Returns `true` if sprinting was newly activated on this tick.
    pub fn tick_sprint_double_tap(
        &mut self,
        forward: bool,
        sneak: bool,
        sprint_key: bool,
        using_item: bool,
        allow_flying: bool,
        phys: &mut PlayerPhysicsState,
    ) -> bool {
        self.tick_sprint_double_tap_with_backward(
            forward,
            false,
            sneak,
            sprint_key,
            using_item,
            phys.is_riding,
            allow_flying,
            phys,
        )
    }

    /// Processes only the double-tap `Space` flight logic from `EntityPlayerSP.onLivingUpdate`
    /// (lines 586-601) and `EntityPlayer.onLivingUpdate` (lines 441-443), respecting `is_riding`.
    ///
    /// Returns `true` if `C13PacketPlayerAbilities` should be sent (`send_c13_abilities`).
    pub fn tick_fly_double_tap_with_riding(
        &mut self,
        jump: bool,
        is_spectator: bool,
        is_riding: bool,
        capabilities: &mut PlayerCapabilities,
    ) -> bool {
        let prev_jump = self.prev_jump;
        self.prev_jump = jump;

        let _ = is_riding;
        let mut send_c13_abilities = false;

        if capabilities.allow_flying {
            if is_spectator {
                if !capabilities.is_flying {
                    capabilities.is_flying = true;
                    send_c13_abilities = true;
                }
            } else if !prev_jump && jump {
                if self.fly_toggle_timer == 0 {
                    self.fly_toggle_timer = DOUBLE_TAP_WINDOW_TICKS;
                } else {
                    capabilities.is_flying = !capabilities.is_flying;
                    send_c13_abilities = true;
                    self.fly_toggle_timer = 0;
                }
            }
        }

        // EntityPlayer.onLivingUpdate runs via super.onLivingUpdate() after the jump check.
        if self.fly_toggle_timer > 0 {
            self.fly_toggle_timer -= 1;
        }

        send_c13_abilities
    }

    /// Processes only the double-tap `Space` flight logic from `EntityPlayerSP.onLivingUpdate`
    /// (lines 586-601) and `EntityPlayer.onLivingUpdate` (lines 441-443).
    ///
    /// Returns `true` if `C13PacketPlayerAbilities` should be sent (`send_c13_abilities`).
    pub fn tick_fly_double_tap(
        &mut self,
        jump: bool,
        is_spectator: bool,
        capabilities: &mut PlayerCapabilities,
    ) -> bool {
        self.tick_fly_double_tap_with_riding(jump, is_spectator, false, capabilities)
    }

    /// Advances both double-tap `W` (sprint) and double-tap `Space` (flight) by one tick,
    /// including `backward` (`W+S`) cancellation and `phys.is_riding` / horizontal collision guards.
    ///
    /// Returns `true` if `C13PacketPlayerAbilities` must be sent (`send_c13_abilities`).
    #[allow(clippy::too_many_arguments)]
    pub fn tick_with_backward(
        &mut self,
        forward: bool,
        backward: bool,
        jump: bool,
        sneak: bool,
        sprint_key: bool,
        using_item: bool,
        capabilities: &mut PlayerCapabilities,
        phys: &mut PlayerPhysicsState,
    ) -> bool {
        self.tick_sprint_double_tap_with_backward(
            forward,
            backward,
            sneak,
            sprint_key,
            using_item,
            phys.is_riding,
            capabilities.allow_flying,
            phys,
        );
        let send_c13 = self.tick_fly_double_tap_with_riding(
            jump,
            phys.is_spectator,
            phys.is_riding,
            capabilities,
        );
        phys.is_flying = capabilities.is_flying;
        phys.allow_flying = capabilities.allow_flying;
        phys.fly_speed = capabilities.fly_speed;
        send_c13
    }

    /// Advances both double-tap `W` (sprint) and double-tap `Space` (flight) from a full
    /// [`PlayerInput`] struct, respecting `W+S` backward cancellation and `phys.is_riding`.
    ///
    /// Returns `true` if `C13PacketPlayerAbilities` must be sent (`send_c13_abilities`).
    pub fn tick_input(
        &mut self,
        input: PlayerInput,
        capabilities: &mut PlayerCapabilities,
        phys: &mut PlayerPhysicsState,
    ) -> bool {
        self.tick_with_backward(
            input.forward,
            input.backward,
            input.jump,
            input.sneak,
            input.sprint,
            input.using_item,
            capabilities,
            phys,
        )
    }

    /// Advances both double-tap `W` (sprint) and double-tap `Space` (flight) by one tick,
    /// synchronizing `capabilities` into `phys`.
    ///
    /// Returns `true` if `C13PacketPlayerAbilities` must be sent (`send_c13_abilities`).
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        forward: bool,
        jump: bool,
        sneak: bool,
        sprint_key: bool,
        using_item: bool,
        capabilities: &mut PlayerCapabilities,
        phys: &mut PlayerPhysicsState,
    ) -> bool {
        self.tick_with_backward(
            forward,
            false,
            jump,
            sneak,
            sprint_key,
            using_item,
            capabilities,
            phys,
        )
    }

    /// Post-physics landing check (`EntityPlayerSP.onLivingUpdate` lines 640-643).
    ///
    /// When the player lands on solid ground outside spectator mode, clears `is_flying`
    /// on both `capabilities` and `phys` and returns `true` (`send_c13_abilities`).
    pub fn check_landing_disable_fly(
        capabilities: &mut PlayerCapabilities,
        phys: &mut PlayerPhysicsState,
    ) -> bool {
        if phys.on_ground && capabilities.is_flying && !phys.is_spectator {
            capabilities.is_flying = false;
            phys.is_flying = false;
            true
        } else {
            false
        }
    }
}

// ============================================================================
// 5. Creative / Flying Vertical Movement Step
// ============================================================================

/// Exact 1.8.9 creative/flying vertical velocity update combining:
/// - `EntityPlayerSP.onLivingUpdate` (lines 603-611):
///   `motion_y += (jump - sneak) * fly_speed * 3.0`
/// - `EntityPlayer.moveEntityWithHeading` (lines 1291-1295):
///   `motion_y *= 0.6`
#[cfg(test)]
#[inline]
fn step_creative_fly_y(
    phys: &mut PlayerPhysicsState,
    jump: bool,
    sneak: bool,
    fly_speed: f32,
) {
    if sneak {
        phys.motion_y -= (fly_speed * 3.0_f32) as f64;
    }
    if jump {
        phys.motion_y += (fly_speed * 3.0_f32) as f64;
    }
    phys.motion_y *= 0.6;
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn standing_player() -> PlayerPhysicsState {
        let mut p = PlayerPhysicsState::new(0.0, 64.0, 0.0, 0.0, 0.0);
        p.on_ground = true;
        p
    }

    // --- 1. PlayerCapabilities ---

    #[test]
    fn capabilities_defaults_match_vanilla_1_8_9() {
        let caps = PlayerCapabilities::default();
        assert!(!caps.disable_damage);
        assert!(!caps.is_flying);
        assert!(!caps.allow_flying);
        assert!(!caps.is_creative_mode);
        assert!(caps.allow_edit);
        assert_eq!(caps.fly_speed, 0.05_f32);
        assert_eq!(caps.walk_speed, 0.1_f32);
        assert_eq!(caps.to_c13_flags(), 0);
    }

    #[test]
    fn capabilities_s39_to_c13_roundtrip_all_bit_combinations() {
        for bits in 0u8..16u8 {
            let caps = PlayerCapabilities::from_s39_flags(bits, 0.075, 0.12);
            assert_eq!(caps.disable_damage, (bits & 0x01) != 0);
            assert_eq!(caps.is_flying, (bits & 0x02) != 0);
            assert_eq!(caps.allow_flying, (bits & 0x04) != 0);
            assert_eq!(caps.is_creative_mode, (bits & 0x08) != 0);
            assert!(caps.allow_edit);
            assert_eq!(caps.fly_speed, 0.075);
            assert_eq!(caps.walk_speed, 0.12);
            assert_eq!(caps.to_c13_flags(), bits);
        }
    }

    #[test]
    fn capabilities_apply_s39_preserves_allow_edit_and_syncs_physics() {
        let mut caps = PlayerCapabilities {
            allow_edit: false,
            ..Default::default()
        };
        // Creative flying flags: invulnerable (1) | flying (2) | allowFlying (4) | creative (8) = 0x0F
        caps.apply_s39_flags(0x0F, 0.1, 0.15);
        assert!(!caps.allow_edit);
        assert!(caps.disable_damage && caps.is_flying && caps.allow_flying && caps.is_creative_mode);

        let mut phys = standing_player();
        caps.apply_to_physics(&mut phys);
        assert!(phys.is_flying);
        assert!(phys.allow_flying);
        assert_eq!(phys.fly_speed, 0.1);
        // Vanilla 1.8.9: S39 walkSpeed drives FOV only, NOT `generic.movementSpeed` (`phys.walk_speed`).
        assert!((phys.walk_speed - crate::player::BASE_WALK_SPEED).abs() < 1e-12);
    }

    // --- 2. PotionEffects ---

    #[test]
    fn potion_id_constants_match_vanilla_1_8_9() {
        assert_eq!(PotionEffects::MOVE_SPEED, 1);
        assert_eq!(PotionEffects::MOVE_SLOWDOWN, 2);
        assert_eq!(PotionEffects::DIG_SPEED, 3);
        assert_eq!(PotionEffects::DIG_SLOWDOWN, 4);
        assert_eq!(PotionEffects::DAMAGE_BOOST, 5);
        assert_eq!(PotionEffects::HEAL, 6);
        assert_eq!(PotionEffects::HARM, 7);
        assert_eq!(PotionEffects::JUMP_BOOST, 8);
        assert_eq!(PotionEffects::CONFUSION, 9);
        assert_eq!(PotionEffects::REGENERATION, 10);
        assert_eq!(PotionEffects::RESISTANCE, 11);
        assert_eq!(PotionEffects::FIRE_RESISTANCE, 12);
        assert_eq!(PotionEffects::WATER_BREATHING, 13);
        assert_eq!(PotionEffects::INVISIBILITY, 14);
        assert_eq!(PotionEffects::BLINDNESS, 15);
        assert_eq!(PotionEffects::NIGHT_VISION, 16);
        assert_eq!(PotionEffects::HUNGER, 17);
        assert_eq!(PotionEffects::WEAKNESS, 18);
        assert_eq!(PotionEffects::POISON, 19);
        assert_eq!(PotionEffects::WITHER, 20);
        assert_eq!(PotionEffects::HEALTH_BOOST, 21);
        assert_eq!(PotionEffects::ABSORPTION, 22);
        assert_eq!(PotionEffects::SATURATION, 23);
    }

    #[test]
    fn potion_effects_add_combine_remove_and_tick_expiration() {
        let mut effects = PotionEffects::new();
        assert_eq!(effects.speed_level(), 0);
        assert!(!effects.has_blindness());
        assert!(!effects.has_poison());
        assert!(!effects.has_wither());

        // Speed I (amplifier 0) for 3 ticks
        effects.add_effect(ActivePotionEffect::new(PotionEffects::MOVE_SPEED, 0, 3, true));
        assert_eq!(effects.speed_level(), 1);

        // Same amplifier, longer duration -> extends duration
        effects.add_effect(ActivePotionEffect::new(PotionEffects::MOVE_SPEED, 0, 5, false));
        assert_eq!(effects.get(PotionEffects::MOVE_SPEED).unwrap().duration_ticks, 5);
        assert!(!effects.get(PotionEffects::MOVE_SPEED).unwrap().show_particles);

        // Higher amplifier (Speed II) -> replaces amplifier and duration
        effects.add_effect(ActivePotionEffect::new(PotionEffects::MOVE_SPEED, 1, 2, true));
        assert_eq!(effects.speed_level(), 2);
        assert_eq!(effects.get(PotionEffects::MOVE_SPEED).unwrap().duration_ticks, 2);

        // Lower amplifier (Speed I) -> does NOT downgrade existing Speed II
        effects.add_effect(ActivePotionEffect::new(PotionEffects::MOVE_SPEED, 0, 100, true));
        assert_eq!(effects.speed_level(), 2);
        assert_eq!(effects.get(PotionEffects::MOVE_SPEED).unwrap().duration_ticks, 2);

        // Add Poison and Wither
        effects.add_effect(ActivePotionEffect::new(PotionEffects::POISON, 0, 10, true));
        effects.add_effect(ActivePotionEffect::new(PotionEffects::WITHER, 0, 10, true));
        assert!(effects.has_poison());
        assert!(effects.has_wither());

        // Tick 1: Speed II goes 2 -> 1 (still active)
        effects.tick_all();
        assert_eq!(effects.speed_level(), 2);
        assert_eq!(effects.get(PotionEffects::MOVE_SPEED).unwrap().duration_ticks, 1);

        // Tick 2: Speed II goes 1 -> 0 (expires and is removed)
        effects.tick_all();
        assert_eq!(effects.speed_level(), 0);
        assert!(effects.has_poison());

        // Explicit removal
        effects.remove_effect(PotionEffects::POISON);
        assert!(!effects.has_poison());
        assert!(effects.has_wither());
    }

    #[test]
    fn potion_effects_apply_to_physics_updates_speed_jump_and_blindness() {
        let mut effects = PotionEffects::new();
        effects.add_effect(ActivePotionEffect::new(PotionEffects::MOVE_SPEED, 1, 200, true)); // Speed II
        effects.add_effect(ActivePotionEffect::new(PotionEffects::MOVE_SLOWDOWN, 0, 200, true)); // Slowness I
        effects.add_effect(ActivePotionEffect::new(PotionEffects::DIG_SPEED, 2, 200, true)); // Haste III
        effects.add_effect(ActivePotionEffect::new(PotionEffects::JUMP_BOOST, 1, 200, true)); // Jump Boost II
        effects.add_effect(ActivePotionEffect::new(PotionEffects::BLINDNESS, 0, 200, true));

        assert_eq!(effects.speed_level(), 2);
        assert_eq!(effects.slowness_level(), 1);
        assert_eq!(effects.haste_level(), 3);
        assert_eq!(effects.jump_boost_level(), 2);
        assert!(effects.has_blindness());

        let mut phys = standing_player();
        effects.apply_to_physics(&mut phys);
        assert_eq!(phys.speed_potion_level, 2);
        assert_eq!(phys.slowness_potion_level, 1);
        assert_eq!(phys.jump_boost_level, 2);
        assert!(phys.has_blindness);

        // Verify Jump Boost II adds +0.2 to jump motion_y (0.42F + 0.2F)
        phys.jump();
        let expected_jump = (0.42_f32 as f64) + (0.2_f32 as f64);
        assert!((phys.motion_y - expected_jump).abs() < 1e-9);

        // Removing effects clears them in physics too
        effects.clear();
        effects.apply_to_physics(&mut phys);
        assert_eq!(phys.speed_potion_level, 0);
        assert_eq!(phys.slowness_potion_level, 0);
        assert_eq!(phys.jump_boost_level, 0);
        assert!(!phys.has_blindness);
    }

    // --- 3. ItemUseTracker ---

    #[test]
    fn item_use_food_and_potion_finish_at_exact_32_ticks() {
        for (kind, item_id) in [(ItemUseKind::EatFood, 364), (ItemUseKind::DrinkPotion, 373)] {
            let mut tracker = ItemUseTracker::new();
            tracker.start_using(kind, item_id);
            assert!(tracker.is_using());
            assert_eq!(tracker.max_duration, 32);
            assert_eq!(tracker.remaining_ticks(), 32);

            for tick in 1..32 {
                assert_eq!(tracker.tick(true), ItemUseEvent::None);
                assert_eq!(tracker.ticks_used, tick);
                assert_eq!(tracker.remaining_ticks(), 32 - tick);
            }

            // Tick 32 finishes consumption and clears tracker
            assert_eq!(tracker.tick(true), ItemUseEvent::FinishedConsume);
            assert!(!tracker.is_using());
            assert_eq!(tracker.kind, ItemUseKind::None);
            assert_eq!(tracker.ticks_used, 0);
        }
    }

    #[test]
    fn item_use_food_released_early_cancels_without_finishing() {
        let mut tracker = ItemUseTracker::new();
        tracker.start_using(ItemUseKind::EatFood, 260);
        for _ in 0..10 {
            assert_eq!(tracker.tick(true), ItemUseEvent::None);
        }
        assert_eq!(tracker.tick(false), ItemUseEvent::None);
        assert!(!tracker.is_using());
    }

    #[test]
    fn bow_pull_velocity_matches_vanilla_item_bow_formula() {
        assert_eq!(ItemUseTracker::bow_pull_velocity(0), 0.0);

        // 1 tick: f = 0.05 -> (0.0025 + 0.1) / 3.0 = 0.034166668 (< 0.1)
        let v1 = ItemUseTracker::bow_pull_velocity(1);
        assert!((v1 - 0.034_166_668).abs() < 1e-6);
        assert!(v1 < MIN_BOW_FIRE_POWER);

        // 2 ticks: f = 0.1 -> (0.01 + 0.2) / 3.0 = 0.07 (< 0.1)
        let v2 = ItemUseTracker::bow_pull_velocity(2);
        assert!((v2 - 0.07).abs() < 1e-6);
        assert!(v2 < MIN_BOW_FIRE_POWER);

        // 3 ticks: f = 0.15 -> (0.0225 + 0.3) / 3.0 = 0.1075 (>= 0.1)
        let v3 = ItemUseTracker::bow_pull_velocity(3);
        assert!((v3 - 0.1075).abs() < 1e-6);
        assert!(v3 >= MIN_BOW_FIRE_POWER);

        // 10 ticks: f = 0.5 -> (0.25 + 1.0) / 3.0 = 0.41666666
        let v10 = ItemUseTracker::bow_pull_velocity(10);
        assert!((v10 - (1.25_f32 / 3.0_f32)).abs() < 1e-6);

        // 20 ticks (1.0s): full charge = 1.0
        assert_eq!(ItemUseTracker::bow_pull_velocity(20), 1.0);
        // >20 ticks clamped to 1.0
        assert_eq!(ItemUseTracker::bow_pull_velocity(60), 1.0);
    }

    #[test]
    fn item_use_bow_release_and_sword_block_release() {
        let mut tracker = ItemUseTracker::new();
        tracker.start_using(ItemUseKind::DrawBow, 261);
        assert_eq!(tracker.max_duration, 72_000);
        for _ in 0..20 {
            assert_eq!(tracker.tick(true), ItemUseEvent::None);
        }
        assert_eq!(
            tracker.tick(false),
            ItemUseEvent::ReleasedBow { power: 1.0 }
        );
        assert!(!tracker.is_using());

        tracker.start_using(ItemUseKind::BlockSword, 276);
        assert!(tracker.is_blocking());
        assert_eq!(tracker.max_duration, 72_000);
        assert_eq!(tracker.tick(true), ItemUseEvent::None);
        assert_eq!(tracker.tick(false), ItemUseEvent::ReleasedBlock);
        assert!(!tracker.is_blocking());

        // Switching hotbar slot clears active item use
        tracker.start_using(ItemUseKind::BlockSword, 276);
        tracker.on_held_item_changed(276);
        assert!(tracker.is_blocking());
        tracker.on_held_item_changed(1);
        assert!(!tracker.is_using());
    }

    // --- 4. DoubleTapController ---

    #[test]
    fn double_tap_w_within_7_ticks_triggers_sprint() {
        let mut ctrl = DoubleTapController::new();
        let mut caps = PlayerCapabilities::default();
        let mut phys = standing_player();

        // Tick 0: first W tap -> arms sprint_toggle_timer = 7, not yet sprinting
        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys);
        assert!(!phys.sprinting);
        assert_eq!(ctrl.sprint_toggle_timer, 7);

        // Tick 1: release W -> timer decrements 7 -> 6
        ctrl.tick(false, false, false, false, false, &mut caps, &mut phys);
        assert!(!phys.sprinting);
        assert_eq!(ctrl.sprint_toggle_timer, 6);

        // Tick 2: second W tap while timer (5) > 0 -> triggers sprint!
        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys);
        assert!(phys.sprinting);
        assert_eq!(phys.sprinting_ticks_left, 600);
    }

    #[test]
    fn double_tap_w_boundary_at_tick_6_succeeds_and_tick_7_expires() {
        // Succeeds on tick 6 (6 ticks after first tap)
        let mut ctrl = DoubleTapController::new();
        let mut caps = PlayerCapabilities::default();
        let mut phys = standing_player();

        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys); // tick 0: timer=7
        for _ in 0..5 {
            ctrl.tick(false, false, false, false, false, &mut caps, &mut phys); // ticks 1..5: timer=6..2
        }
        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys); // tick 6: timer decrements to 1 (>0) -> sprint!
        assert!(phys.sprinting);

        // Expires on tick 7 (7 ticks after first tap)
        let mut ctrl2 = DoubleTapController::new();
        let mut phys2 = standing_player();

        ctrl2.tick(true, false, false, false, false, &mut caps, &mut phys2); // tick 0: timer=7
        for _ in 0..6 {
            ctrl2.tick(false, false, false, false, false, &mut caps, &mut phys2); // ticks 1..6: timer=6..1
        }
        ctrl2.tick(true, false, false, false, false, &mut caps, &mut phys2); // tick 7: timer decrements to 0 -> re-arms to 7
        assert!(!phys2.sprinting);
        assert_eq!(ctrl2.sprint_toggle_timer, 7);
    }

    #[test]
    fn double_tap_w_blocked_by_blindness_low_food_or_item_use() {
        let mut caps = PlayerCapabilities::default();

        // Blindness blocks double-tap sprint
        let mut ctrl = DoubleTapController::new();
        let mut phys = standing_player();
        phys.has_blindness = true;
        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys);
        ctrl.tick(false, false, false, false, false, &mut caps, &mut phys);
        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys);
        assert!(!phys.sprinting);

        // Food <= 6 (without allow_flying) blocks double-tap sprint
        let mut ctrl = DoubleTapController::new();
        let mut phys = standing_player();
        phys.food_level = 6;
        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys);
        ctrl.tick(false, false, false, false, false, &mut caps, &mut phys);
        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys);
        assert!(!phys.sprinting);

        // Item use clears sprint_toggle_timer
        let mut ctrl = DoubleTapController::new();
        let mut phys = standing_player();
        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys);
        assert_eq!(ctrl.sprint_toggle_timer, 7);
        ctrl.tick(false, false, false, false, true, &mut caps, &mut phys);
        assert_eq!(ctrl.sprint_toggle_timer, 0);
        ctrl.tick(true, false, false, false, false, &mut caps, &mut phys);
        assert!(!phys.sprinting);
    }

    #[test]
    fn double_tap_space_toggles_flying_and_returns_send_c13() {
        let mut ctrl = DoubleTapController::new();
        let mut caps = PlayerCapabilities {
            allow_flying: true,
            ..Default::default()
        };
        let mut phys = standing_player();
        phys.on_ground = false;

        // First tap: arms timer (7 -> 6 at end of tick), does not send C13
        let send1 = ctrl.tick(false, true, false, false, false, &mut caps, &mut phys);
        assert!(!send1);
        assert!(!caps.is_flying);
        assert_eq!(ctrl.fly_toggle_timer, 6);

        // Release Space: timer 6 -> 5
        let send2 = ctrl.tick(false, false, false, false, false, &mut caps, &mut phys);
        assert!(!send2);
        assert_eq!(ctrl.fly_toggle_timer, 5);

        // Second tap within window: toggles is_flying = true and signals C13
        let send3 = ctrl.tick(false, true, false, false, false, &mut caps, &mut phys);
        assert!(send3);
        assert!(caps.is_flying);
        assert!(phys.is_flying);
        assert_eq!(ctrl.fly_toggle_timer, 0);

        // Release Space, then double-tap again to disable flying
        assert!(!ctrl.tick(false, false, false, false, false, &mut caps, &mut phys));
        assert!(!ctrl.tick(false, true, false, false, false, &mut caps, &mut phys));
        assert!(!ctrl.tick(false, false, false, false, false, &mut caps, &mut phys));
        let send_off = ctrl.tick(false, true, false, false, false, &mut caps, &mut phys);
        assert!(send_off);
        assert!(!caps.is_flying);
        assert!(!phys.is_flying);
    }

    #[test]
    fn double_tap_space_boundary_and_disallowed_flight() {
        // Without allow_flying, double-tap Space never toggles flying
        let mut ctrl = DoubleTapController::new();
        let mut caps = PlayerCapabilities::default();
        let mut phys = standing_player();
        assert!(!ctrl.tick(false, true, false, false, false, &mut caps, &mut phys));
        assert!(!ctrl.tick(false, false, false, false, false, &mut caps, &mut phys));
        assert!(!ctrl.tick(false, true, false, false, false, &mut caps, &mut phys));
        assert!(!caps.is_flying);

        // Succeeds on tick 6
        let mut ctrl6 = DoubleTapController::new();
        let mut caps6 = PlayerCapabilities {
            allow_flying: true,
            ..Default::default()
        };
        assert!(!ctrl6.tick_fly_double_tap(true, false, &mut caps6)); // tick 0: 7->6
        for _ in 0..5 {
            assert!(!ctrl6.tick_fly_double_tap(false, false, &mut caps6)); // ticks 1..5: 5..1
        }
        assert!(ctrl6.tick_fly_double_tap(true, false, &mut caps6)); // tick 6: timer==1 -> toggles!
        assert!(caps6.is_flying);

        // Fails on tick 7
        let mut ctrl7 = DoubleTapController::new();
        let mut caps7 = PlayerCapabilities {
            allow_flying: true,
            ..Default::default()
        };
        assert!(!ctrl7.tick_fly_double_tap(true, false, &mut caps7)); // tick 0: 7->6
        for _ in 0..6 {
            assert!(!ctrl7.tick_fly_double_tap(false, false, &mut caps7)); // ticks 1..6: 5..0
        }
        assert!(!ctrl7.tick_fly_double_tap(true, false, &mut caps7)); // tick 7: timer==0 -> re-arms!
        assert!(!caps7.is_flying);
        assert_eq!(ctrl7.fly_toggle_timer, 6);
    }

    #[test]
    fn spectator_forces_flying_and_landing_disables_non_spectator_flight() {
        let mut ctrl = DoubleTapController::new();
        let mut caps = PlayerCapabilities {
            allow_flying: true,
            is_flying: false,
            ..Default::default()
        };
        let mut phys = standing_player();
        phys.is_spectator = true;

        assert!(ctrl.tick(false, false, false, false, false, &mut caps, &mut phys));
        assert!(caps.is_flying);
        assert!(!DoubleTapController::check_landing_disable_fly(
            &mut caps, &mut phys
        ));
        assert!(caps.is_flying);

        // Non-spectator landing disables flight and signals C13
        phys.is_spectator = false;
        assert!(DoubleTapController::check_landing_disable_fly(
            &mut caps, &mut phys
        ));
        assert!(!caps.is_flying);
        assert!(!phys.is_flying);
    }

    // --- 5. step_creative_fly_y ---

    #[test]
    fn creative_fly_y_ascend_descend_cancel_and_drag() {
        let mut phys = standing_player();
        let fly_speed = DEFAULT_FLY_SPEED; // 0.05F -> fly_speed * 3.0F = 0.15F

        // Tick 1 ascending: (0 + 0.15F) * 0.6 = 0.09
        step_creative_fly_y(&mut phys, true, false, fly_speed);
        let expected_t1 = ((fly_speed * 3.0_f32) as f64) * 0.6;
        assert!((phys.motion_y - expected_t1).abs() < 1e-12);

        // Holding jump converges to terminal velocity (0.15 * 0.6) / (1 - 0.6) = 0.225
        for _ in 0..80 {
            step_creative_fly_y(&mut phys, true, false, fly_speed);
        }
        let terminal = ((fly_speed * 3.0_f32) as f64) * 0.6 / 0.4;
        assert!((phys.motion_y - terminal).abs() < 1e-9);

        // Releasing both decays by exact 0.6 factor each tick
        let before_decay = phys.motion_y;
        step_creative_fly_y(&mut phys, false, false, fly_speed);
        assert!((phys.motion_y - before_decay * 0.6).abs() < 1e-12);

        // Holding both jump and sneak cancels acceleration, leaving only 0.6 drag
        phys.motion_y = 0.0;
        step_creative_fly_y(&mut phys, true, true, fly_speed);
        assert_eq!(phys.motion_y, 0.0);

        // Descending is symmetric
        step_creative_fly_y(&mut phys, false, true, fly_speed);
        assert!((phys.motion_y + expected_t1).abs() < 1e-12);
    }

    // --- Wave 7 audit regression tests ---

    #[test]
    fn signed_potion_amplifiers_handle_negative_wire_bytes_exactly() {
        // [E-P0-1] -6i8 encoded as u8 = 250u8 -> signed_amplifier = -6, level_signed = -5
        let anti_jump = ActivePotionEffect::new(PotionEffects::JUMP_BOOST, (-6_i8) as u8, 200, true);
        assert_eq!(anti_jump.amplifier, 250);
        assert_eq!(anti_jump.signed_amplifier(), -6);
        assert_eq!(anti_jump.level_signed(), -5);
        assert_eq!(anti_jump.level(), 0);
        assert_eq!(
            anti_jump,
            ActivePotionEffect::from_wire(PotionEffects::JUMP_BOOST, -6, 200, true)
        );

        // Signed combine: amp 0 > amp -6, so -6 must NOT overwrite 0; -2 > -6 DOES overwrite -6
        let mut effects = PotionEffects::new();
        effects.add_effect(ActivePotionEffect::from_wire(PotionEffects::JUMP_BOOST, -6, 100, true));
        assert_eq!(effects.jump_boost_level_signed(), -5);
        effects.add_effect(ActivePotionEffect::from_wire(PotionEffects::JUMP_BOOST, -2, 80, true));
        assert_eq!(effects.jump_boost_level_signed(), -1);
        effects.add_effect(ActivePotionEffect::from_wire(PotionEffects::JUMP_BOOST, 0, 50, true));
        assert_eq!(effects.jump_boost_level_signed(), 1);
        effects.add_effect(ActivePotionEffect::from_wire(PotionEffects::JUMP_BOOST, -6, 999, true));
        assert_eq!(
            effects.jump_boost_level_signed(),
            1,
            "negative amplifier must not overwrite higher positive amplifier"
        );

        // Anti-jump Jump Boost -6 (level_signed = -5): jump motion_y = 0.42F + (-5)*0.1F = -0.08
        let mut phys = standing_player();
        effects.clear();
        effects.add_effect(ActivePotionEffect::from_wire(PotionEffects::JUMP_BOOST, -6, 200, true));
        effects.apply_to_physics(&mut phys);
        assert_eq!(phys.jump_boost_level, -5);
        phys.jump();
        let expected_anti_jump = (0.42_f32 as f64) + ((-5_f32) * 0.1_f32) as f64;
        assert!(
            (phys.motion_y - expected_anti_jump).abs() < 1e-12 && phys.motion_y < 0.0,
            "expected anti-jump motion_y ~= -0.08, got {}",
            phys.motion_y
        );

        // Speed -6 (level -5 -> 1.0 + 0.2*(-5) <= 0 clamped to 0.0) & Speed -2 (level -1 -> 0.8x)
        effects.clear();
        effects.add_effect(ActivePotionEffect::from_wire(PotionEffects::MOVE_SPEED, -6, 200, true));
        effects.apply_to_physics(&mut phys);
        assert_eq!(phys.ai_move_speed(), 0.0);

        effects.clear();
        effects.add_effect(ActivePotionEffect::from_wire(PotionEffects::MOVE_SPEED, -2, 200, true));
        effects.apply_to_physics(&mut phys);
        let expected_spd_neg = (phys.walk_speed * (1.0 - 0.20000000298023224)) as f32;
        assert!((phys.ai_move_speed() - expected_spd_neg).abs() < 1e-7);

        // Slowness 6 (level 7 -> 1.0 - 0.15*7 < 0 clamped to 0.0) & Slowness -2 (level -1 -> 1.15x)
        effects.clear();
        effects.add_effect(ActivePotionEffect::from_wire(PotionEffects::MOVE_SLOWDOWN, 6, 200, true));
        effects.apply_to_physics(&mut phys);
        assert_eq!(phys.ai_move_speed(), 0.0);

        effects.clear();
        effects.add_effect(ActivePotionEffect::from_wire(PotionEffects::MOVE_SLOWDOWN, -2, 200, true));
        effects.apply_to_physics(&mut phys);
        let expected_slow_neg = (phys.walk_speed * (1.0 + 0.15000000596046448)) as f32;
        assert!((phys.ai_move_speed() - expected_slow_neg).abs() < 1e-7);
    }

    #[test]
    fn double_tap_respects_w_s_cancellation_wall_collision_and_riding_guards() {
        // [E-P0-6] W + S + Ctrl must NOT activate sprint
        let mut ctrl = DoubleTapController::new();
        let mut caps = PlayerCapabilities {
            allow_flying: true,
            ..Default::default()
        };
        let mut phys = standing_player();

        let ws_ctrl = PlayerInput {
            forward: true,
            backward: true,
            sprint: true,
            ..Default::default()
        };
        ctrl.tick_input(ws_ctrl, &mut caps, &mut phys);
        assert!(!phys.sprinting, "W+S+Ctrl must cancel forward and not activate sprint");

        // Double-tap W while holding S must not arm or trigger sprint
        ctrl.tick_with_backward(true, true, false, false, false, false, &mut caps, &mut phys);
        assert_eq!(ctrl.sprint_toggle_timer, 0);
        ctrl.tick_with_backward(false, true, false, false, false, false, &mut caps, &mut phys);
        ctrl.tick_with_backward(true, true, false, false, false, false, &mut caps, &mut phys);
        assert!(!phys.sprinting);

        // Horizontal wall collision cancels active sprint on line 582, while still allowing
        // the double-tap sprint timer to arm on line 558 (EntityPlayerSP.java:558-584).
        phys.is_collided_horizontally = true;
        ctrl.tick(true, false, false, true, false, &mut caps, &mut phys);
        assert!(!phys.sprinting, "horizontal collision clears sprint on line 582");
        phys.is_collided_horizontally = false;
        ctrl.tick(true, false, false, true, false, &mut caps, &mut phys);
        assert!(phys.sprinting);
        phys.is_collided_horizontally = true;
        ctrl.tick(true, false, false, true, false, &mut caps, &mut phys);
        assert!(!phys.sprinting, "hitting a wall must clear active sprint");
        phys.is_collided_horizontally = false;

        // Vanilla 1.8.9 EntityPlayerSP.java:558-601 does NOT guard sprint or double-tap Space
        // flight toggle with !isRiding().
        phys.is_riding = true;
        assert!(!ctrl.tick(true, true, false, true, false, &mut caps, &mut phys));
        assert!(phys.sprinting, "vanilla 1.8.9 allows sprint flag while riding");
        assert!(!caps.is_flying);
        assert!(!ctrl.tick(true, false, false, true, false, &mut caps, &mut phys));
        assert!(ctrl.tick(true, true, false, true, false, &mut caps, &mut phys));
        assert!(caps.is_flying, "vanilla 1.8.9 allows double-tap Space flight toggle while riding");
        assert!(phys.is_flying);
    }

    #[test]
    fn pass4_potion_is_duration_max_persists_across_client_ticks() {
        let mut pots = PotionEffects::new();
        pots.add_effect(ActivePotionEffect::new(1, 0, 32767, true));
        assert!(pots.get(1).unwrap().is_duration_max);
        assert!(pots.get(1).unwrap().show_particles);
        for _ in 0..10 {
            pots.tick_client();
        }
        let eff = pots.get(1).unwrap();
        assert_eq!(eff.duration_ticks, 32757);
        assert!(eff.is_duration_max, "is_duration_max must stay true after ticking below 32767");
    }
}

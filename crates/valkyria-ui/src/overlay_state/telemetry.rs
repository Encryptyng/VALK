//! Display data supplied by the session each frame, independent of the stored profiles.
use super::COUNTER_LIMIT;
use std::collections::BTreeMap;

/// One armor piece summary for the `Armor Status` HUD widget.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmorPieceTelemetry {
    pub short_name: &'static str,
    pub durability_frac: f32, // 0.0..=1.0
    pub remaining: i32,
    pub max_durability: i32,
}

/// One active potion effect summary for the `Potion Effects` HUD widget.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PotionTelemetry {
    pub id: u8,
    pub name: String,
    pub amplifier: u8,
    pub duration_ticks: i32,
    pub color_rgb: [u8; 3],
}

/// Real-time gameplay state snapshot fed from `GameSession` into the overlay every frame.
#[derive(Clone, Debug, Default)]
pub struct OverlayTelemetry {
    pub extra_keys: [bool; 6],
    pub armor_icons: [Option<crate::screens::SlotItem>; 4],
    pub held_icon: Option<crate::screens::SlotItem>,
    pub held_id: i16,
    pub resource_counts: [u16; COUNTER_LIMIT],
    pub counter_ids: Vec<i16>,
    pub counter_icons: Vec<crate::screens::SlotItem>,
    pub counter_catalog_icons: BTreeMap<i16, crate::screens::SlotItem>,
    pub inventory: Vec<crate::screens::SlotItem>,
    pub inventory_revision: u64,
    pub fps: f32,
    pub sample_secs: [Option<f64>; 2],
    pub equipment_tick: Option<u64>,
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    pub yaw_deg: f32,
    pub ping_ms: i32,
    pub server_host: String,
    pub username: String,
    /// A skin already available in the UI texture cache.
    pub profile_skin: Option<u64>,
    pub zoom_held: bool,
    pub key_w: bool,
    pub key_a: bool,
    pub key_s: bool,
    pub key_d: bool,
    pub key_space: bool,
    pub key_lmb: bool,
    pub key_rmb: bool,
    pub sprinting_vanilla: bool,
    pub armor: [Option<ArmorPieceTelemetry>; 4],
    pub potions: Vec<PotionTelemetry>,
    pub last_reach_blocks: f32,
    pub last_reach_age_secs: f32,
    pub combo_count: u32,
    pub elapsed_secs: f64,
    pub local_hour: u8,
    pub local_min: u8,
    pub local_sec: u8,
    pub f3_debug_crosshair_active: bool,
}

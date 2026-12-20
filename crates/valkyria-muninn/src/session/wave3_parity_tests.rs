//! Session integration tests grouped by feature. All use the same offline session fixture.

mod chat_and_hud;
mod dragon;
mod entities;
mod integration;
mod packets;
mod player;
mod resources;
mod transitions;
mod window_transitions;
mod visuals;
mod windows;

use crate::item_icons::set_active_biome_colormaps;
use valkyria_assets::{BlockAtlas, RgbaTexture};
use valkyria_assets::block_icons::BlockIconAtlas;
use valkyria_assets::extra_textures::BiomeColormaps;
use valkyria_assets::skins::is_slim_default_skin as is_slim_skin;
use valkyria_chat::{
    ChatHistory, RenderType, TeamInfo, spans_to_legacy_formatted, spans_to_plain_text,
};
use valkyria_core::{BlockPos, ChunkPos, Face};
use valkyria_entities::{EntityHit, EntityKind};
use valkyria_entities::living_state::{ExtendedEntityMap, MetadataEntry, MetadataValue};
use valkyria_inventory::OpenContainer;
use valkyria_models::{EntityVertex, MobTextureKey, PlayerAnimState};
use valkyria_models::held_item_3d::BuiltInTileEntity;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};
use valkyria_physics::{PlayerInput, PlayerPhysicsState};
use valkyria_physics::player_sp::{ActivePotionEffect, PotionEffects};
use valkyria_physics::vehicles::{
    MinecartClientState, RailShape, RailWorld, VehicleKind,
};
use valkyria_protocol::{
    ClientPacket, EntityMetadataEntry, EntityMetadataValue, LoginInfo, ProtocolClient, ServerPacket,
};
use valkyria_render::{EntityBatchTexture, ExtraEntityTexture};
use valkyria_ui::ScaledResolution;
use valkyria_ui::book_and_tooltips::{BookJsonClick, BookScreenState, book_click_action_at};
use valkyria_ui::containers_ui::CreativeTab;
use valkyria_ui::extra_containers_ui::{HorseInventoryState, horse_origin};
use valkyria_ui::menus::{DeathAction, death_hardcore_action_at};
use valkyria_ui::tab_and_overlays::TabPlayerEntry;
use valkyria_ui::world_and_server_screens::ServerResourcePackMode;
use valkyria_world::{BlockHit, ClientWorld, blocks};
use valkyria_world::tile_entity_store::{TileEntityData, TileEntityStore};
use valkyria_world::wave6_mechanics::{is_name_tag_rainbow_sheep, is_name_tag_upside_down};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use super::caches::*;
use super::f3_snbt::*;
use super::inventory_screens::*;
use super::render_entities::*;
use super::render_items::*;
use super::render_objects::*;
use super::render_tile_entities::*;
use super::render_world_fx::*;
use super::tick_gameplay::*;

fn make_test_session() -> (
    GameSession,
    std::sync::mpsc::Sender<ServerPacket>,
    std::sync::mpsc::Receiver<ClientPacket>,
    Arc<std::sync::atomic::AtomicBool>,
) {
    let mut tiles = HashMap::new();
    tiles.insert(
        "__missing__".to_owned(),
        valkyria_assets::AtlasTile {
            u0: 0.0,
            v0: 0.0,
            u1: 1.0,
            v1: 1.0,
            tile_index: 0,
        },
    );
    let dummy_atlas = Arc::new(BlockAtlas {
        width: 16,
        height: 16,
        tile_size: 16,
        grid_cols: 1,
        rgba: vec![255u8; 16 * 16 * 4],
        tiles,
    });
    let dummy_icons = Arc::new(BlockIconAtlas {
        texture: RgbaTexture {
            width: 16,
            height: 16,
            rgba: vec![255u8; 16 * 16 * 4],
        },
        uvs: HashMap::new(),
        named_uvs: HashMap::new(),
    });
    let (client, s2c_tx, c2s_rx, connected) = ProtocolClient::in_memory_pair();
    let info = LoginInfo {
        uuid: "00000000-0000-3000-8000-000000000001".to_owned(),
        username: "TestPlayer".to_owned(),
    };
    let session = GameSession::connect_with_client(
        "127.0.0.1",
        25565,
        client,
        info,
        Arc::clone(&dummy_atlas),
        dummy_atlas,
        dummy_icons,
    )
    .expect("in-memory GameSession");
    (session, s2c_tx, c2s_rx, connected)
}

//! Fixed UI texture bindings. Keep the screen lookup and the Vulkan layout
//! synchronization list together, including the fallback and preloaded glyphs.
use super::GpuState;
use crate::gpu_buffers::TexBindGroup;
use valkyria_ui::ScreenTexture;

macro_rules! screen_textures {
    ($($field:ident $(=> $variant:ident)?),+ $(,)?) => {
        pub(super) struct UiTextures {
            $(pub(super) $field: TexBindGroup,)+
        }

        impl UiTextures {
            pub(super) fn bind_groups(&self) -> [wgpu::BindGroup; [$(stringify!($field)),+].len()] {
                [$(self.$field.bg.clone()),+]
            }
        }

        impl GpuState {
            pub(crate) fn screen_bind_group(&self, texture: ScreenTexture) -> &TexBindGroup {
                match texture {
                    $($(ScreenTexture::$variant => &self.ui_textures.$field,)?)+
                    ScreenTexture::FontUnicode04 | ScreenTexture::FontUnicodePage(0x04) => &self.ui_textures.unicode04,
                    ScreenTexture::FontUnicodePage(page) => self.unicode_page_cache.get(&page).unwrap_or(&self.ui_textures.missing),
                    ScreenTexture::DynamicUiIcon(key) => self.ui_icon_cache.get_bg(key).unwrap_or(&self.ui_textures.unknown_pack),
                }
            }
        }
    };
}

screen_textures! {
    solid => Solid,
    missing,
    entity_sign => EntitySign,
    font => FontAscii,
    unicode04,
    widgets => GuiWidgets,
    icons => GuiIcons,
    inventory => GuiInventory,
    generic_54 => GuiGeneric54,
    item_atlas => ItemAtlas,
    block_atlas => BlockAtlas,
    block_icon_atlas => BlockIconAtlas,
    options_bg => OptionsBackground,
    title_minecraft => TitleMinecraft,
    valk => ValkLogo,
    crafting_table => CraftingTable,
    furnace => Furnace,
    creative_items => CreativeItems,
    creative_search => CreativeSearch,
    creative_tabs => CreativeTabs,
    creative_inventory => CreativeInventory,
    anvil => Anvil,
    enchanting_table => EnchantingTable,
    brewing_stand => BrewingStand,
    dispenser => Dispenser,
    hopper => Hopper,
    villager => Villager,
    beacon => Beacon,
    horse => Horse,
    book => Book,
    achievement_bg => AchievementBackground,
    stats_icons => StatsIcons,
    resource_packs => ResourcePacks,
    server_selection => ServerSelection,
    unknown_server => UnknownServer,
    unknown_pack => UnknownPack,
    spectator_widgets => SpectatorWidgets,
    pumpkin_blur => PumpkinBlur,
    vignette => Vignette,
    underwater => Underwater,
    font_sga => FontSga,
}

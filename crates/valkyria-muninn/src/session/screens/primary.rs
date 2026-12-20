//! The primary in-game screen. A server window owns its slot data, so a stale
//! container cannot survive a change of screens. Prompts, editors and the mod
//! overlay have their own lifetimes and can cover the primary screen.

use valkyria_inventory::OpenContainer;

#[derive(Debug, Default)]
pub(crate) enum SessionScreen {
    #[default]
    None,
    ChatInput,
    PauseMenu,
    Inventory,
    Creative,
    Window(ServerWindow),
}

#[derive(Debug)]
pub(crate) struct ServerWindow {
    pub(in crate::session) kind: WindowKind,
    pub(in crate::session) container: OpenContainer,
    pub(in crate::session) horse_entity_id: Option<i32>,
    pub(super) book: super::enchanting_book::EnchantingBook,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WindowKind {
    Chest,
    Crafting,
    Furnace,
    Anvil,
    EnchantingTable,
    BrewingStand,
    Dispenser,
    Hopper,
    Beacon,
    Merchant,
    Horse,
}

impl WindowKind {
    /// S2D also carries custom server menus. Keep the existing chest fallback
    /// and accepted namespaced aliases for those servers.
    pub(in crate::session) fn from_type(window_type: &str) -> Self {
        if window_type.contains("crafting_table") {
            Self::Crafting
        } else if window_type.contains("furnace") {
            Self::Furnace
        } else if window_type.contains("anvil") {
            Self::Anvil
        } else if window_type.contains("enchanting_table") {
            Self::EnchantingTable
        } else if window_type.contains("brewing_stand") {
            Self::BrewingStand
        } else if window_type.contains("dispenser") || window_type.contains("dropper") {
            Self::Dispenser
        } else if window_type.contains("hopper") {
            Self::Hopper
        } else if window_type.contains("beacon") {
            Self::Beacon
        } else if window_type.contains("villager") {
            Self::Merchant
        } else if window_type.eq_ignore_ascii_case("EntityHorse") || window_type.contains("horse") {
            Self::Horse
        } else {
            Self::Chest
        }
    }

    /// S2D may report zero for fixed layouts. Horse and chest windows vary in size.
    pub(in crate::session) fn slot_count(self, reported: u8) -> usize {
        use valkyria_inventory::window;
        let canonical_type = match self {
            Self::Crafting => window::WINDOW_TYPE_CRAFTING_TABLE,
            Self::Furnace => window::WINDOW_TYPE_FURNACE,
            Self::Anvil => window::WINDOW_TYPE_ANVIL,
            Self::Merchant => window::WINDOW_TYPE_VILLAGER,
            Self::EnchantingTable => window::WINDOW_TYPE_ENCHANTING_TABLE,
            Self::BrewingStand => window::WINDOW_TYPE_BREWING_STAND,
            Self::Dispenser => window::WINDOW_TYPE_DISPENSER,
            Self::Hopper => window::WINDOW_TYPE_HOPPER,
            Self::Beacon => window::WINDOW_TYPE_BEACON,
            Self::Chest | Self::Horse => return reported as usize,
        };
        // Ask the inventory library for the default size even if a custom
        // server sends an alias or a non-standard slot count.
        window::effective_container_slots(canonical_type, 0)
    }
}

impl ServerWindow {
    pub(in crate::session) fn new(kind: WindowKind, container: OpenContainer, entity_id: Option<i32>) -> Self {
        Self {
            kind,
            container,
            horse_entity_id: if kind == WindowKind::Horse { entity_id } else { None },
            book: Default::default(),
        }
    }

    pub(in crate::session) fn book_pose(&self, partial_ticks: f32) -> Option<(f32, f32)> {
        (self.kind == WindowKind::EnchantingTable).then(|| self.book.pose(partial_ticks))
    }

    pub(in crate::session) fn chest_rows(&self) -> u8 {
        (self.container.slot_count / 9).clamp(1, 6) as u8
    }
}

impl SessionScreen {
    #[cfg(test)]
    pub(crate) fn from_container(container: OpenContainer) -> Self {
        Self::Window(ServerWindow::new(
            WindowKind::from_type(&container.window_type),
            container,
            None,
        ))
    }

    pub(in crate::session) fn is_open(&self) -> bool {
        !matches!(self, Self::None)
    }

    pub(in crate::session) fn is_player_inventory(&self) -> bool {
        matches!(self, Self::Inventory | Self::Creative)
    }

    pub(in crate::session) fn is_creative(&self) -> bool {
        matches!(self, Self::Creative)
    }

    pub(in crate::session) fn window(&self) -> Option<&ServerWindow> {
        match self {
            Self::Window(window) => Some(window),
            _ => None,
        }
    }

    pub(in crate::session) fn window_kind(&self) -> Option<WindowKind> {
        self.window().map(|window| window.kind)
    }

    pub(in crate::session) fn chest_rows(&self) -> Option<u8> {
        self.window()
            .filter(|w| w.kind == WindowKind::Chest)
            .map(ServerWindow::chest_rows)
    }

    /// Inventory and generic chest menus use the same keyboard and click path.
    pub(in crate::session) fn is_inventory_or_chest(&self) -> bool {
        matches!(self, Self::Inventory) || self.window_kind() == Some(WindowKind::Chest)
    }

    pub(in crate::session) fn is_workstation(&self) -> bool {
        self.window_kind().is_some_and(|kind| kind != WindowKind::Chest)
    }

    pub(in crate::session) fn container(&self) -> Option<&OpenContainer> {
        self.window().map(|window| &window.container)
    }

    pub(in crate::session) fn container_mut(&mut self) -> Option<&mut OpenContainer> {
        match self {
            Self::Window(window) => Some(&mut window.container),
            _ => None,
        }
    }

    /// Only player inventory and server windows have a C0D close packet.
    pub(in crate::session) fn window_id(&self) -> Option<u8> {
        match self {
            Self::Inventory | Self::Creative => Some(0),
            Self::Window(window) => Some(window.container.window_id),
            Self::None | Self::ChatInput | Self::PauseMenu => None,
        }
    }
}

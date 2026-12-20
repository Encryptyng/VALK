//! Built-in mods, default layout, search terms and category membership.
use super::OverlayRuntime;
use serde::{Deserialize, Serialize};

// The menu order is also the dense index used for hover transitions,
// switch animations and HUD measurements. Generate both from one list.
macro_rules! built_in_mods {
    ($($id:ident),+ $(,)?) => {
        /// Unique identifier for each built-in overlay mod.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum ModId {
            $($id),+
        }

        impl ModId {
            /// Ordered list of all built-in mods displayed in the Mods grid.
            pub const ALL: [ModId; [$(ModId::$id),+].len()] = [$(ModId::$id),+];

            // Category counts and labels read the same metadata on every frame.
            // Build the table at compile time in the enum's dense index order.
            #[inline]
            const fn entry(self) -> &'static Entry {
                static ENTRIES: [Entry; ModId::ALL.len()] = [$(ModId::$id.definition()),+];
                &ENTRIES[self as usize]
            }
        }
    };
}

built_in_mods! {
    Keystrokes,
    Cps,
    Fps,
    Coordinates,
    Ping,
    Clock,
    ToggleSprint,
    Crosshair,
    Zoom,
    Fullbright,
    Freelook,
    ArmorStatus,
    PotionEffects,
    ScoreboardTweaks,
    ReachCombo,
    ItemPhysics,
    OldAnimations,
    BlockHighlight,
    DamageTint,
    HurtCam,
    GlintCustomizer,
    LowFire,
    FovChanger,
    Particles,
    TimeChanger,
    WeatherChanger,
    ChatTweaks,
    ConfirmDisconnect,
    ScrollableTooltips,
    Exclusive,
    SkinLayers,
    WavyCapes,
    InventoryHud,
    PlayerPreview,
    GuiBlur,
    MotionBlur,
    Skybox,
    Viewmodel,
    ColorCorrection,
    Hotbar,
    CameraTweaks,
    Nametags,
    ItemCounter,
}

impl ModId {
    pub const fn meta(self) -> ModMeta {
        self.entry().meta
    }

    pub const fn is_visual(self)->bool{self.entry().visuals}

    pub const fn search_haystack(self) -> &'static str {
        self.entry().keywords
    }

    const fn definition(self) -> Entry {
        let defaults = ModMeta {
            id: self,
            name: "",
            desc: "",
            is_hud: false,
            cat_hud: false,
            cat_pvp: false,
            cat_qol: false,
            default_pos: [0., 0.],
            default_anchor: HudAnchor::TopLeft,
            default_enabled: false,
            blocked_suffix: None,
        };
        match self {
            Self::Keystrokes => Entry {
                keywords: "keystrokes wasd mouse buttons cps space press color scale background opacity shadow font chroma hud pvp",
                visuals: false,
                meta: ModMeta {
                    name: "Keystrokes",
                    desc: "Shows WASD, mouse buttons and space as you press them.",
                    is_hud: true,
                    cat_hud: true,
                    cat_pvp: true,
                    default_pos: [0.015, 0.34],
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::Cps => Entry {
                keywords: "cps clicks per second left right label scale background opacity shadow font chroma hud pvp",
                visuals: false,
                meta: ModMeta {
                    name: "CPS",
                    desc: "Clicks per second over the last second.",
                    is_hud: true,
                    cat_hud: true,
                    cat_pvp: true,
                    default_pos: [0.015, 0.25],
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::Fps => Entry {
                keywords: "fps frames per second label scale background opacity shadow font chroma hud",
                visuals: false,
                meta: ModMeta {
                    name: "FPS",
                    desc: "Frames rendered per second.",
                    is_hud: true,
                    cat_hud: true,
                    default_pos: [0.015, 0.03],
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::Coordinates => Entry {
                keywords: "coordinates coords xyz position facing decimals direction scale background opacity shadow font chroma hud qol",
                visuals: false,
                meta: ModMeta {
                    name: "Coordinates",
                    desc: "Your XYZ position and facing direction.",
                    is_hud: true,
                    cat_hud: true,
                    cat_qol: true,
                    default_pos: [0.015, 0.09],
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::Ping => Entry {
                keywords: "ping latency ms server label scale background opacity shadow font chroma hud",
                visuals: false,
                meta: ModMeta {
                    name: "Ping",
                    desc: "Round-trip latency to the server.",
                    is_hud: true,
                    cat_hud: true,
                    default_pos: [0.015, 0.155],
                    ..defaults
                },
            },
            Self::Clock => Entry {
                keywords: "clock time 24h 12h seconds scale background opacity shadow font chroma hud qol",
                visuals: false,
                meta: ModMeta {
                    name: "Clock",
                    desc: "Real-world local time.",
                    is_hud: true,
                    cat_hud: true,
                    cat_qol: true,
                    default_pos: [0.91, 0.03],
                    default_anchor: HudAnchor::TopRight,
                    ..defaults
                },
            },
            Self::ToggleSprint => Entry {
                keywords: "toggle sprint ctrl sprinting status text scale background opacity shadow font chroma qol pvp",
                visuals: false,
                meta: ModMeta {
                    name: "Toggle Sprint",
                    desc: "Tap Left Ctrl once to keep sprinting.",
                    is_hud: true,
                    cat_pvp: true,
                    cat_qol: true,
                    default_pos: [0.015, 0.205],
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::Crosshair => Entry {
                keywords: "crosshair reticle plus dot circle size center gap color chroma pvp",
                visuals: true,
                meta: ModMeta {
                    name: "Crosshair",
                    desc: "Custom crosshair shape, size, gap and color.",
                    cat_pvp: true,
                    default_pos: [0.5, 0.5],
                    default_anchor: HudAnchor::Center,
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::Zoom => Entry {
                keywords: "zoom optifine fov smooth amount factor hold c qol",
                visuals: false,
                meta: ModMeta {
                    name: "Zoom",
                    desc: "Hold C to zoom in smoothly with slower aim.",
                    cat_qol: true,
                    default_pos: [0.5, 0.5],
                    default_anchor: HudAnchor::Center,
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::Fullbright => Entry {
                keywords: "fullbright gamma brightness night vision cave dark qol",
                visuals: true,
                meta: ModMeta {
                    name: "Fullbright",
                    desc: "Maximum lightmap brightness everywhere.",
                    cat_qol: true,
                    default_pos: [0.5, 0.5],
                    default_anchor: HudAnchor::Center,
                    ..defaults
                },
            },
            Self::Freelook => Entry {
                keywords: "freelook perspective 360 camera look around alt hypixel blocked qol",
                visuals: false,
                meta: ModMeta {
                    name: "Freelook",
                    desc: "Hold Alt to look around without turning. Blocked on hypixel.net.",
                    cat_qol: true,
                    default_pos: [0.5, 0.5],
                    default_anchor: HudAnchor::Center,
                    blocked_suffix: Some("hypixel.net"),
                    ..defaults
                },
            },
            Self::ArmorStatus => Entry {
                keywords: "armor status durability helmet chestplate leggings boots percentage bar hud pvp",
                visuals: false,
                meta: ModMeta {
                    name: "Armor Status",
                    desc: "Shows equipped armor durability with low-durability warning colors.",
                    is_hud: true,
                    cat_hud: true,
                    cat_pvp: true,
                    default_pos: [0.88, 0.72],
                    default_anchor: HudAnchor::BottomRight,
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::PotionEffects => Entry {
                keywords: "potion effects buffs timers duration speed strength regen hud pvp",
                visuals: false,
                meta: ModMeta {
                    name: "Potion Effects",
                    desc: "Active potion buffs and remaining timers on screen.",
                    is_hud: true,
                    cat_hud: true,
                    cat_pvp: true,
                    default_pos: [0.85, 0.03],
                    default_anchor: HudAnchor::TopRight,
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::ScoreboardTweaks => Entry {
                keywords: "scoreboard sidebar red numbers hide clean hypixel hud pvp qol",
                visuals: false,
                meta: ModMeta {
                    name: "Scoreboard",
                    desc: "Clean up server sidebars by hiding red numbers or toggling visibility.",
                    cat_hud: true,
                    cat_pvp: true,
                    cat_qol: true,
                    default_pos: [0.9, 0.5],
                    default_anchor: HudAnchor::MiddleRight,
                    default_enabled: true,
                    ..defaults
                },
            },
            Self::ReachCombo => Entry {
                keywords: "reach combo hits distance blocks counter hud pvp",
                visuals: false,
                meta: ModMeta {
                    name: "Reach & Combo",
                    desc: "Displays your last hit reach in blocks and live combo streak.",
                    is_hud: true,
                    cat_hud: true,
                    cat_pvp: true,
                    default_pos: [0.015, 0.54],
                    ..defaults
                },
            },
            Self::ItemPhysics => Entry {
                keywords: "item physics itemphysic lite drop spin rotation bounce water ground visual qol",
                visuals: true,
                meta: ModMeta {
                    name: "Item Physics",
                    desc: "Dropped items spin in flight and settle on the ground.",
                    cat_qol: true,
                    ..defaults
                },
            },
            Self::OldAnimations => Entry {
                keywords: "old animations 1.7 sword blockhit fishing rod bow eat drink visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Old Animations",
                    desc: "Classic first-person swings and item poses.",
                    cat_pvp: true,
                    ..defaults
                },
            },
            Self::BlockHighlight => Entry {
                keywords: "block highlight selection outline border fill color visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Block Highlight",
                    desc: "Customize the outline and fill of the targeted block.",
                    ..defaults
                },
            },
            Self::DamageTint => Entry {
                keywords: "damage tint hurt flash color hit red visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Damage Tint",
                    desc: "Color and strength of the hit flash on players and mobs.",
                    cat_pvp: true,
                    ..defaults
                },
            },
            Self::HurtCam => Entry {
                keywords: "hurt cam shake tilt camera roll damage visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Hurt Cam",
                    desc: "Adjust the camera roll when you take damage.",
                    cat_pvp: true,
                    ..defaults
                },
            },
            Self::GlintCustomizer => Entry {
                keywords: "glint customizer enchantment shine armor color speed visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Glint Customizer",
                    desc: "Change the glow of enchanted items and armor.",
                    ..defaults
                },
            },
            Self::LowFire => Entry {
                keywords: "low fire fire flames overlay visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Low Fire",
                    desc: "Lower the flames when you are burning.",
                    cat_pvp: true,
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::FovChanger => Entry {
                keywords: "fov changer field of view sprint bow speed visuals",
                visuals: true,
                meta: ModMeta {
                    name: "FOV Changer",
                    desc: "Control zoom changes from movement, effects and drawing a bow.",
                    cat_pvp: true,
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::Particles => Entry {
                keywords: "particle customizer particle effects crit size color visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Particle Customizer",
                    desc: "Adjust particle density, scale and tint.",
                    cat_pvp: true,
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::TimeChanger => Entry {
                keywords: "time changer time day night sunset sky visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Time Changer",
                    desc: "Lock the local sky to a time of day.",
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::WeatherChanger => Entry {
                keywords: "weather changer weather rain snow clear visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Weather Changer",
                    desc: "Select clear skies, rain or snow in the Overworld.",
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::ChatTweaks => Entry {
                keywords: "chat tweaks chat tweaks timestamp repeat qol",
                visuals: false,
                meta: ModMeta {
                    name: "Chat Tweaks",
                    desc: "Timestamp messages and group identical consecutive lines.",
                    cat_qol: true,
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::ConfirmDisconnect => Entry {
                keywords: "confirm disconnect confirm disconnect quit leave qol",
                visuals: false,
                meta: ModMeta {
                    name: "Confirm Disconnect",
                    desc: "Ask before leaving a world from the pause menu.",
                    cat_qol: true,
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::ScrollableTooltips => Entry {
                keywords: "scrollable tooltips scroll lore tooltip inventory qol",
                visuals: false,
                meta: ModMeta {
                    name: "Scrollable Tooltips",
                    desc: "Scroll through long item descriptions with the mouse wheel.",
                    cat_qol: true,
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::Exclusive => Entry {
                keywords: "exclusive fullscreen borderless window f11 qol",
                visuals: false,
                meta: ModMeta {
                    name: "Exclusive Fullscreen",
                    desc: "Request exclusive display access on F11. Off uses a borderless window.",
                    cat_qol: true,
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::SkinLayers => Entry {
                keywords: "3d skin layers extrude outer jacket sleeves pants hat voxel cosmetics",
                visuals: true,
                meta: ModMeta {
                    name: "3D Skin Layers",
                    desc: "Give the outer pixels of player skins real depth.",
                    ..defaults
                },
            },
            Self::WavyCapes => Entry {
                keywords: "wavy wavey capes cloth wind animation physics cosmetics",
                visuals: true,
                meta: ModMeta {
                    name: "Wavy Capes",
                    desc: "Bend capes with movement and wind. Use F5 to see your cape.",
                    ..defaults
                },
            },
            Self::InventoryHud => Entry {
                keywords: "inventory hud backpack slots",
                visuals: false,
                meta: ModMeta {
                    name: "Inventory HUD",
                    desc: "Preview your inventory slots.",
                    is_hud: true,
                    cat_hud: true,
                    cat_pvp: true,
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::PlayerPreview => Entry {
                keywords: "player preview player model preview skin hud",
                visuals: false,
                meta: ModMeta {
                    name: "Player Preview",
                    desc: "Show your skin, armor and held item on the HUD.",
                    is_hud: true,
                    cat_hud: true,
                    default_pos: [0.02, 0.30],
                    ..defaults
                },
            },
            Self::GuiBlur => Entry {
                keywords: "gui blur gui blur menu background visuals",
                visuals: true,
                meta: ModMeta {
                    name: "GUI Blur",
                    desc: "Blur the world behind menus. Disabled with shader packs.",
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::MotionBlur => Entry {
                keywords: "motion blur phosphor trails directional camera visuals",
                visuals: true,
                meta: ModMeta {
                    name: "Motion Blur",
                    desc: "Frame trails or directional blur. Disabled with shaders or Weak GPU mode.",
                    default_pos: [0.02, 0.65],
                    ..defaults
                },
            },
            Self::Skybox => Entry {
                keywords: "custom skybox sky png jpg jpeg jfif webp bmp gif tga panorama stars clouds",
                visuals: true,
                meta: ModMeta {
                    name: "Custom Skybox",
                    desc: "Import a 360° sky from PNG, JPG, WebP, BMP, GIF or TGA.",
                    ..defaults
                },
            },
            Self::Viewmodel => Entry {
                keywords: "viewmodel hand item rotation position scale",
                visuals: true,
                meta: ModMeta {
                    name: "Viewmodel",
                    desc: "Adjust your first-person hand and held item.",
                    cat_pvp: true,
                    ..defaults
                },
            },
            Self::ColorCorrection => Entry {
                keywords: "color correction contrast temperature saturation colors",
                visuals: true,
                meta: ModMeta {
                    name: "Color Correction",
                    desc: "Grade the world before the HUD. Disabled with shader packs.",
                    ..defaults
                },
            },
            Self::Hotbar => Entry {
                keywords: "custom hotbar slots inventory selector",
                visuals: true,
                meta: ModMeta {
                    name: "Custom Hotbar",
                    desc: "Style the hotbar and animate slot selection.",
                    cat_pvp: true,
                    ..defaults
                },
            },
            Self::CameraTweaks => Entry {
                keywords: "camera tweaks f5 third person shoulder view",
                visuals: true,
                meta: ModMeta {
                    name: "Camera Tweaks",
                    desc: "Adjust F5 distance and shoulder position with collision checks.",
                    cat_qol: true,
                    ..defaults
                },
            },
            Self::Nametags => Entry {
                keywords: "custom nametags names tags background font players",
                visuals: true,
                meta: ModMeta {
                    name: "Custom Nametags",
                    desc: "Change label size, lettering and background.",
                    cat_pvp: true,
                    ..defaults
                },
            },
            Self::ItemCounter => Entry {
                keywords: "custom item counter inventory resources wool bedwars skywars iron gold diamond emerald arrows pearls blocks",
                visuals: false,
                meta: ModMeta {
                    name: "Item Counter",
                    desc: "Track items in your inventory and hotbar.",
                    is_hud: true,
                    cat_hud: true,
                    cat_pvp: true,
                    default_pos: [1., 1.],
                    default_anchor: HudAnchor::BottomRight,
                    ..defaults
                },
            },
        }
    }
}

struct Entry {
    meta: ModMeta,
    keywords: &'static str,
    visuals: bool,
}

/// Static metadata for a built-in mod.
#[derive(Clone, Copy, Debug)]
pub struct ModMeta {
    pub id: ModId,
    pub name: &'static str,
    pub desc: &'static str,
    pub is_hud: bool,
    pub cat_hud: bool,
    pub cat_pvp: bool,
    pub cat_qol: bool,
    pub default_pos: [f32; 2],
    pub default_anchor: HudAnchor,
    pub default_enabled: bool,
    /// If set, this mod is automatically locked/blocked whenever connected to a host
    /// matching this domain suffix (e.g. `"hypixel.net"`).
    pub blocked_suffix: Option<&'static str>,
}

/// Filter category tabs on the Mods page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModCategory {
    All,
    Favorites,
    Enabled,
    Hud,
    Pvp,
    Visuals,
    Qol,
}

impl ModCategory {
    pub const ALL: [ModCategory; 7] = [
        ModCategory::All,
        ModCategory::Favorites,
        ModCategory::Enabled,
        ModCategory::Hud,
        ModCategory::Pvp,
        ModCategory::Visuals,
        ModCategory::Qol,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            ModCategory::All => "All mods",
            ModCategory::Favorites => "Favorites",
            ModCategory::Enabled => "Enabled",
            ModCategory::Hud => "HUD",
            ModCategory::Pvp => "PvP",
            ModCategory::Visuals => "Visuals",
            ModCategory::Qol => "Quality of Life",
        }
    }

    pub fn matches(self, id: ModId, rt: &OverlayRuntime, host: &str) -> bool {
        if !rt.library().includes(id) {return false;}
        let entry = id.entry();
        let m = entry.meta;
        match self {
            ModCategory::All => true,
            ModCategory::Favorites => rt.store.prefs.favorites.contains(&id),
            ModCategory::Enabled => rt.is_mod_active(id, host),
            ModCategory::Hud => m.cat_hud,
            ModCategory::Pvp => m.cat_pvp,
            ModCategory::Visuals => entry.visuals,
            ModCategory::Qol => m.cat_qol,
        }
    }
}

/// Anchor corner/edge used to keep HUD layouts consistent across 720p/1080p/1440p/4K resizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HudAnchor {
    #[default]
    TopLeft,
    TopRight,
    MiddleRight,
    BottomLeft,
    BottomRight,
    Center,
}

// Older stores put the retired screenshots ID in several different collections.
// Drop only that key and keep rejecting other unknown IDs so future stores are safe.
pub(super) fn read_mod_map<'de,D,V>(deserializer:D) -> Result<std::collections::BTreeMap<ModId,V>,D::Error>
where D:serde::Deserializer<'de>, V:Deserialize<'de> {
    let entries=std::collections::BTreeMap::<String,V>::deserialize(deserializer)?;
    entries.into_iter().filter(|(k,_)| k!="screenshots").map(|(key,value)| {
        let id=ModId::deserialize(serde::de::value::StringDeserializer::<D::Error>::new(key))?;
        Ok((id,value))
    }).collect()
}

pub(super) fn read_mod_set<'de,D:serde::Deserializer<'de>>(deserializer:D)
    -> Result<std::collections::BTreeSet<ModId>,D::Error> {
    Vec::<String>::deserialize(deserializer)?.into_iter().filter(|k| k!="screenshots")
        .map(|key|ModId::deserialize(serde::de::value::StringDeserializer::<D::Error>::new(key))).collect()
}

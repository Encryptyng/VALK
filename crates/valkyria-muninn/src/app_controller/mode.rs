//! Screen state and the session carried between pages.

use crate::app_menus::{existing_save_folder_names, serialize_customize_world_json, serialize_flat_world_preset};
use crate::session::GameSession;
use valkyria_ui::extra_menus::{
    ChatOptionControl, ChatOptionsState, CustomizeWorldState, FlatWorldState, RenameWorldState, SkinCustomizationState,
};
use valkyria_ui::menus::{OptionsControl, ShareToLanState};
use valkyria_ui::resource_pack_and_lang_screens::{LanguageScreenState, ResourcePacksScreenState, YesNoDialogState};
use valkyria_ui::settings_screens::{SoundCategory, VideoOption};
use valkyria_ui::shader_screens::{ShaderOptionsScreenState, ShadersScreenState};
use valkyria_ui::world_and_server_screens::{
    AddServerState, ConnectingState, CreateWorldState, DirectConnectState, DisconnectedState, SelectWorldState,
    ServerResourcePackMode,
};
use std::path::PathBuf;

/// Active slider or scrollbar drag-lock across settings and world-creation screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActiveDragControl {
    OptionsSlider(OptionsControl),
    VideoSlider(VideoOption),
    SoundSlider(SoundCategory),
    ControlsSensitivity,
    ControlsScrollbar { grab_offset_y: i32 },
    ChatSlider(ChatOptionControl),
    CustomizeSeaLevel,
    FlatWorldScrollbar { grab_offset_y: i32 },
}

/// Persistent Create New World data preserved across `CreateFlatWorld` & `CustomizeWorld` sub-screens.
#[derive(Clone, Debug)]
pub(crate) struct CreateWorldBundle {
    pub(crate) state: CreateWorldState,
    pub(crate) flat_state: FlatWorldState,
    pub(crate) customize_state: CustomizeWorldState,
    pub(crate) flat_preset: String,
    pub(crate) customize_json: String,
    /// Cached snapshot of `saves/` folder names so `update_create_world` never scans the
    /// filesystem every frame (eliminates 15+ ms/frame stall on the Create New World screen).
    pub(crate) existing_folders: Vec<String>,
}

impl CreateWorldBundle {
    pub(crate) fn new(mut state: CreateWorldState) -> Self {
        let existing_folders = existing_save_folder_names();
        let refs: Vec<&str> = existing_folders.iter().map(String::as_str).collect();
        state.recalc_save_dir_name(&refs);
        let flat_state = FlatWorldState::default();
        let flat_preset = serialize_flat_world_preset(&flat_state);
        let customize_state = CustomizeWorldState::new();
        let customize_json = serialize_customize_world_json(&customize_state);
        Self {
            state,
            flat_state,
            customize_state,
            flat_preset,
            customize_json,
            existing_folders,
        }
    }
}

pub(crate) enum AppMode {
    MainMenu,
    SelectWorld(SelectWorldState),
    ConfirmDeleteWorld {
        dialog: YesNoDialogState,
        world_dir: PathBuf,
    },
    CreateWorld(CreateWorldBundle),
    RenameWorld {
        state: RenameWorldState,
        world_dir: PathBuf,
    },
    CreateFlatWorld {
        state: FlatWorldState,
        return_create: CreateWorldBundle,
    },
    CustomizeWorld {
        state: CustomizeWorldState,
        return_create: CreateWorldBundle,
    },
    Multiplayer,
    ConfirmDeleteServer {
        dialog: YesNoDialogState,
        server_index: usize,
    },
    AddServer {
        state: AddServerState,
        edit_index: Option<usize>,
    },
    DirectConnect(DirectConnectState),
    Connecting {
        state: ConnectingState,
        host: String,
        port: u16,
        is_singleplayer: bool,
        server_resource_pack_mode: ServerResourcePackMode,
        server_list_index: Option<usize>,
        rx: std::sync::mpsc::Receiver<
            Result<(valkyria_protocol::ProtocolClient, valkyria_protocol::LoginInfo), String>,
        >,
    },
    Disconnected {
        state: DisconnectedState,
        from_singleplayer: bool,
    },
    ShareToLan {
        state: ShareToLanState,
        return_session: Box<GameSession>,
    },
    SkinCustomization {
        state: SkinCustomizationState,
        return_session: Option<Box<GameSession>>,
    },
    ChatOptions {
        state: ChatOptionsState,
        return_session: Option<Box<GameSession>>,
    },
    Options {
        return_session: Option<Box<GameSession>>,
    },
    VideoSettings {
        return_session: Option<Box<GameSession>>,
    },
    Shaders {
        state: ShadersScreenState,
        return_session: Option<Box<GameSession>>,
    },
    ShaderOptions {
        state: ShaderOptionsScreenState,
        return_session: Option<Box<GameSession>>,
    },
    Controls {
        return_session: Option<Box<GameSession>>,
    },
    Sounds {
        return_session: Option<Box<GameSession>>,
    },
    ResourcePacks {
        state: ResourcePacksScreenState,
        return_session: Option<Box<GameSession>>,
    },
    Language {
        state: LanguageScreenState,
        return_session: Option<Box<GameSession>>,
        return_to_main_menu: bool,
    },
    InGame(Box<GameSession>),
}

impl AppMode {
    // All settings pages that can be opened both from the title and from a running game.
    fn optional_session(&mut self) -> Option<&mut Option<Box<GameSession>>> {
        match self {
            Self::SkinCustomization { return_session, .. }
            | Self::ChatOptions { return_session, .. }
            | Self::Options { return_session }
            | Self::VideoSettings { return_session }
            | Self::Shaders { return_session, .. }
            | Self::ShaderOptions { return_session, .. }
            | Self::Controls { return_session }
            | Self::Sounds { return_session }
            | Self::ResourcePacks { return_session, .. }
            | Self::Language { return_session, .. } => Some(return_session),
            _ => None,
        }
    }

    pub(crate) fn take_settings_session(&mut self) -> Option<Box<GameSession>> {
        self.optional_session().expect("expected a settings page").take()
    }

    pub(super) fn background_session(&mut self) -> Option<&mut GameSession> {
        match self {
            Self::ShareToLan { return_session, .. } => Some(return_session),
            _ => self.optional_session()?.as_deref_mut(),
        }
    }

    pub(crate) fn live_session(&mut self) -> Option<&mut GameSession> {
        match self {
            Self::InGame(session) => Some(session),
            _ => self.background_session(),
        }
    }

    pub(super) fn after_disconnect(reason: Option<String>, from_singleplayer: bool) -> Self {
        let Some(reason) = reason else { return Self::MainMenu };
        let mut state = DisconnectedState::connection_lost(reason);
        if from_singleplayer {
            state.button_label = "Back to title screen".to_owned();
        }
        Self::Disconnected {
            state,
            from_singleplayer,
        }
    }
}

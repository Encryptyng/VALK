//! Launcher/client protocol. Only the game process receives the selected Vulkan ID.
pub const LIST_ARG: &str = "--list-gpus";
pub const DEVICE_ENV: &str = "VALK_VULKAN_GPU";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Adapter {
    pub id: String,
    pub name: String,
    pub integrated: bool,
}

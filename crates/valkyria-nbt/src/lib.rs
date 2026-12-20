//! Minecraft 1.8.9 binary NBT reader/writer, `ItemStack` wire codec, and item registry.

pub mod combat_and_enchants;
pub mod commands_and_loot;
pub mod item;
pub mod item_registry;
pub mod nbt;
pub mod snbt;

pub use item::{Enchantment, ItemStack, enchantment_name, read_item_stack, write_item_stack};
pub use item_registry::{
    is_armor, is_axe, is_bow, is_food, is_hoe, is_pickaxe, is_shovel, is_sword, is_tool,
    item_name, max_stack_size,
};
pub use nbt::{
    MAX_NBT_DEPTH, MAX_NETWORK_NBT_BYTES, NbtCompound, NbtError, NbtTag, TagType, read_gzip_nbt,
    read_named_root_nbt, read_optional_nbt, read_root_nbt, write_gzip_nbt, write_named_root_nbt,
    write_optional_nbt, write_root_nbt,
};

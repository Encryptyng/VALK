//! Authentication, session models, and protocol encryption for Minecraft 1.8.9.
//!
//! Matches the vanilla 1.8.9 client (`CryptManager`, `NetHandlerLoginClient`,
//! `NetworkManager`, and `EntityPlayer.getOfflineUUID`) byte-for-byte.

pub mod crypto;
pub mod error;
pub mod live_oauth;
pub mod session;

pub use crypto::{
    AesCfb8Decryptor, AesCfb8Encryptor, AesCfb8Stream, SHARED_SECRET_LEN, format_minecraft_sha1,
    minecraft_sha1_digest, minecraft_sha1_hex,
};
pub use error::AuthError;
pub use session::{AccountSession, offline_uuid, strip_uuid_dashes};

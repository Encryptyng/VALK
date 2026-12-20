use thiserror::Error;

/// Errors returned by authentication, session, and encryption helpers.
#[derive(Debug, Error)]
pub enum AuthError {
    /// AES-128 requires an exact 16-byte shared secret.
    #[error("invalid AES-128 shared secret length: expected {expected} bytes, got {actual}")]
    InvalidKeyLength { expected: usize, actual: usize },

    /// Online-only operation (such as Mojang sessionserver join) attempted on an offline session.
    #[error("cannot perform online authentication with an offline account session")]
    OfflineSessionNotAllowed,

    /// An online session is missing its Minecraft access token.
    #[error("account session is missing an access token")]
    MissingAccessToken,

    /// A UUID string could not be normalized to a 32-hex-digit UUID.
    #[error("invalid UUID string: {0}")]
    InvalidUuid(String),

    /// Xbox Live or XSTS response did not contain a `uhs` user hash claim.
    #[error("Xbox authentication response did not contain a user hash (uhs)")]
    MissingUserHash,

    /// XSTS authorization rejected the account with a known or unknown `XErr` code.
    #[error("XSTS authorization failed (XErr {code}): {message}")]
    XstsError { code: u64, message: String },

    /// JSON serialization or deserialization failure.
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

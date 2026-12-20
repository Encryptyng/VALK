//! Account session representation, vanilla 1.8.9 offline UUID v3 generation,
//! and HTTP-client-agnostic request/response models for the Microsoft -> Xbox Live ->
//! XSTS -> Minecraft Services -> Mojang SessionServer authentication flow.

use serde::{Deserialize, Serialize};

use crate::error::AuthError;

/// Endpoint constants for the Microsoft OAuth Device Code -> Xbox Live -> XSTS ->
/// Minecraft Services -> Mojang SessionServer Join pipeline.
pub mod endpoints {
    /// Microsoft OAuth 2.0 device authorization endpoint (consumers tenant).
    pub const MS_DEVICE_CODE_URL: &str =
        "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";

    /// Microsoft OAuth 2.0 browser authorization endpoint (consumers tenant, PKCE).
    pub const MS_AUTHORIZE_URL: &str =
        "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";

    /// Microsoft OAuth 2.0 token polling and refresh endpoint (consumers tenant).
    pub const MS_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";

    /// Microsoft Live Connect OAuth 2.0 device authorization endpoint (no Azure approval needed).
    pub const LIVE_DEVICE_CODE_URL: &str = "https://login.live.com/oauth20_connect.srf";

    /// Microsoft Live Connect OAuth 2.0 token polling and refresh endpoint.
    pub const LIVE_TOKEN_URL: &str = "https://login.live.com/oauth20_token.srf";

    /// Official public Microsoft Live Connect client ID for Minecraft Xbox Live device-code login.
    pub const LIVE_MINECRAFT_CLIENT_ID: &str = "00000000441cc96b";

    /// Microsoft Live Connect Xbox Live sign-in scope (`MBI_SSL`).
    pub const LIVE_XBOX_SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";

    /// Default OAuth scope required for Xbox Live sign-in with refresh tokens.
    pub const MS_OAUTH_SCOPE: &str = "XboxLive.signin offline_access";

    /// OAuth 2.0 grant type for polling a device code.
    pub const MS_DEVICE_CODE_GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:device_code";

    /// OAuth 2.0 grant type for refreshing an existing access token.
    pub const MS_REFRESH_TOKEN_GRANT_TYPE: &str = "refresh_token";

    /// Xbox Live user authentication endpoint.
    pub const XBL_AUTHENTICATE_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";

    /// Xbox Live relying party URI used during XBL authentication.
    pub const XBL_RELYING_PARTY: &str = "http://auth.xboxlive.com";

    /// Xbox Live site name for RPS authentication.
    pub const XBL_SITE_NAME: &str = "user.auth.xboxlive.com";

    /// XSTS token authorization endpoint.
    pub const XSTS_AUTHORIZE_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";

    /// Relying party URI for Minecraft Services XSTS authorization.
    pub const MINECRAFT_RELYING_PARTY: &str = "rp://api.minecraftservices.com/";

    /// Minecraft Services Xbox login endpoint.
    pub const MC_LOGIN_WITH_XBOX_URL: &str =
        "https://api.minecraftservices.com/authentication/login_with_xbox";

    /// Minecraft Services game ownership / entitlements check endpoint.
    pub const MC_ENTITLEMENTS_URL: &str = "https://api.minecraftservices.com/entitlements/mcstore";

    /// Minecraft Services player profile endpoint (returns player UUID and username).
    pub const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";

    /// Mojang SessionServer join endpoint invoked during the 1.8.9 encryption handshake.
    pub const MOJANG_SESSION_JOIN_URL: &str =
        "https://sessionserver.mojang.com/session/minecraft/join";
}

/// Authenticated (online) or offline Minecraft account session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSession {
    /// Player username (IGN).
    pub username: String,
    /// Canonical hyphenated lowercase UUID (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`).
    pub uuid: String,
    /// Minecraft Services JWT access token for online sessions (`None` when offline).
    pub access_token: Option<String>,
    /// `true` for Microsoft/Mojang authenticated online accounts, `false` for offline accounts.
    pub is_online: bool,
}

impl AccountSession {
    /// Creates an offline account session using vanilla Minecraft 1.8.9's deterministic
    /// UUID v3 algorithm (`EntityPlayer.getOfflineUUID`):
    /// `UUID.nameUUIDFromBytes(("OfflinePlayer:" + username).getBytes(UTF_8))`.
    pub fn offline(username: &str) -> Self {
        Self {
            username: username.to_owned(),
            uuid: offline_uuid(username),
            access_token: None,
            is_online: false,
        }
    }

    /// Creates an online account session, normalizing `uuid` to canonical hyphenated lowercase form.
    pub fn online(
        username: impl Into<String>,
        uuid: &str,
        access_token: impl Into<String>,
    ) -> Result<Self, AuthError> {
        Ok(Self {
            username: username.into(),
            uuid: format_canonical_uuid(uuid)?,
            access_token: Some(access_token.into()),
            is_online: true,
        })
    }

    /// Returns the session's UUID stripped of hyphens (32 lowercase hex chars), as required
    /// by Mojang's `selectedProfile` field in `/session/minecraft/join`.
    pub fn uuid_without_dashes(&self) -> Result<String, AuthError> {
        strip_uuid_dashes(&self.uuid)
    }

    /// Builds a [`SessionJoinRequest`] for the Mojang SessionServer `/session/minecraft/join`
    /// call made during `NetHandlerLoginClient.handleEncryptionRequest`.
    pub fn build_session_join_request(
        &self,
        server_hash: impl Into<String>,
    ) -> Result<SessionJoinRequest, AuthError> {
        SessionJoinRequest::from_session(self, server_hash)
    }
}

/// Computes the exact vanilla Minecraft 1.8.9 offline UUID v3 for `username`.
///
/// Matches `EntityPlayer.getOfflineUUID(String)` in decompiled 1.8.9:
/// ```java
/// UUID.nameUUIDFromBytes(("OfflinePlayer:" + username).getBytes(Charsets.UTF_8))
/// ```
pub fn offline_uuid(username: &str) -> String {
    let mut input = Vec::with_capacity("OfflinePlayer:".len() + username.len());
    input.extend_from_slice(b"OfflinePlayer:");
    input.extend_from_slice(username.as_bytes());

    let mut bytes = md5_digest(&input);

    // Match java.util.UUID.nameUUIDFromBytes:
    // version 3 (MD5 name-based) in byte 6 high nibble, IETF RFC 4122 variant (10xx) in byte 8.
    bytes[6] = (bytes[6] & 0x0F) | 0x30;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;

    format_uuid_bytes(&bytes)
}

/// Strips hyphens from a UUID string and validates that it consists of 32 hexadecimal characters,
/// returning lowercase undashed hex.
pub fn strip_uuid_dashes(uuid: &str) -> Result<String, AuthError> {
    let stripped: String = uuid.chars().filter(|&c| c != '-').collect();
    if stripped.len() != 32 || !stripped.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AuthError::InvalidUuid(uuid.to_owned()));
    }
    Ok(stripped.to_ascii_lowercase())
}

/// Normalizes either a dashed or undashed UUID string into canonical lowercase hyphenated form
/// (`8-4-4-4-12`).
pub fn format_canonical_uuid(uuid: &str) -> Result<String, AuthError> {
    let hex = strip_uuid_dashes(uuid)?;
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

fn format_uuid_bytes(bytes: &[u8; 16]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

// ============================================================================
// Step 1: Microsoft OAuth 2.0 Device Code Flow
// ============================================================================

/// Form parameters for requesting a Microsoft OAuth 2.0 device code at
/// [`endpoints::MS_DEVICE_CODE_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCodeRequest {
    pub client_id: String,
    pub scope: String,
}

impl DeviceCodeRequest {
    /// Creates a device code request using the standard Xbox Live sign-in scope.
    pub fn new(client_id: impl Into<String>) -> Self {
        Self {
            client_id: client_id.into(),
            scope: endpoints::MS_OAUTH_SCOPE.to_owned(),
        }
    }

    /// Returns key-value pairs suitable for `application/x-www-form-urlencoded` POST bodies.
    pub fn form_params(&self) -> [(&'static str, &str); 2] {
        [("client_id", &self.client_id), ("scope", &self.scope)]
    }
}

/// Response from [`endpoints::MS_DEVICE_CODE_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCodeResponse {
    pub user_code: String,
    pub device_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
    #[serde(default)]
    pub message: Option<String>,
}

/// Form parameters for polling [`endpoints::MS_TOKEN_URL`] with a device code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceTokenPollRequest {
    pub grant_type: String,
    pub client_id: String,
    pub device_code: String,
}

impl DeviceTokenPollRequest {
    /// Creates a token poll request for the given Azure client ID and device code.
    pub fn new(client_id: impl Into<String>, device_code: impl Into<String>) -> Self {
        Self {
            grant_type: endpoints::MS_DEVICE_CODE_GRANT_TYPE.to_owned(),
            client_id: client_id.into(),
            device_code: device_code.into(),
        }
    }

    /// Returns key-value pairs suitable for `application/x-www-form-urlencoded` POST bodies.
    pub fn form_params(&self) -> [(&'static str, &str); 3] {
        [
            ("grant_type", &self.grant_type),
            ("client_id", &self.client_id),
            ("device_code", &self.device_code),
        ]
    }
}

/// Form parameters for refreshing a Microsoft OAuth token at [`endpoints::MS_TOKEN_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshTokenRequest {
    pub grant_type: String,
    pub client_id: String,
    pub refresh_token: String,
    pub scope: String,
}

impl RefreshTokenRequest {
    /// Creates a refresh token request using the standard Xbox Live sign-in scope.
    pub fn new(client_id: impl Into<String>, refresh_token: impl Into<String>) -> Self {
        Self {
            grant_type: endpoints::MS_REFRESH_TOKEN_GRANT_TYPE.to_owned(),
            client_id: client_id.into(),
            refresh_token: refresh_token.into(),
            scope: endpoints::MS_OAUTH_SCOPE.to_owned(),
        }
    }

    /// Returns key-value pairs suitable for `application/x-www-form-urlencoded` POST bodies.
    pub fn form_params(&self) -> [(&'static str, &str); 4] {
        [
            ("grant_type", &self.grant_type),
            ("client_id", &self.client_id),
            ("refresh_token", &self.refresh_token),
            ("scope", &self.scope),
        ]
    }
}

/// Successful token response from [`endpoints::MS_TOKEN_URL`] or [`endpoints::LIVE_TOKEN_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MicrosoftTokenResponse {
    #[serde(default)]
    pub token_type: String,
    #[serde(default)]
    pub scope: String,
    pub expires_in: u64,
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

/// Error payload returned by [`endpoints::MS_TOKEN_URL`] while polling or on failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MicrosoftOAuthErrorResponse {
    pub error: String,
    #[serde(default)]
    pub error_description: Option<String>,
}

impl MicrosoftOAuthErrorResponse {
    /// Returns `true` if the user has not finished authorizing the device code yet.
    pub fn is_pending(&self) -> bool {
        self.error == "authorization_pending"
    }

    /// Returns `true` if Microsoft asked the caller to increase the polling interval.
    pub fn is_slow_down(&self) -> bool {
        self.error == "slow_down"
    }

    /// Returns `true` if the device code has expired.
    pub fn is_expired(&self) -> bool {
        self.error == "expired_token"
    }

    /// Returns `true` if the user explicitly declined authorization.
    pub fn is_declined(&self) -> bool {
        self.error == "authorization_declined"
    }
}

// ============================================================================
// Step 2: Xbox Live (XBL) Authentication
// ============================================================================

/// Inner properties of an [`XboxLiveAuthRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XboxLiveAuthProperties {
    #[serde(rename = "AuthMethod")]
    pub auth_method: String,
    #[serde(rename = "SiteName")]
    pub site_name: String,
    #[serde(rename = "RpsTicket")]
    pub rps_ticket: String,
}

/// JSON request body for `POST` [`endpoints::XBL_AUTHENTICATE_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XboxLiveAuthRequest {
    #[serde(rename = "Properties")]
    pub properties: XboxLiveAuthProperties,
    #[serde(rename = "RelyingParty")]
    pub relying_party: String,
    #[serde(rename = "TokenType")]
    pub token_type: String,
}

impl XboxLiveAuthRequest {
    /// Builds an Xbox Live RPS authentication request with an explicit `RpsTicket` string
    /// (e.g. `"t=<live_token>"` for Live Connect or `"d=<azure_token>"` for Azure AD v2).
    pub fn with_rps_ticket(rps_ticket: impl Into<String>) -> Self {
        Self {
            properties: XboxLiveAuthProperties {
                auth_method: "RPS".to_owned(),
                site_name: endpoints::XBL_SITE_NAME.to_owned(),
                rps_ticket: rps_ticket.into(),
            },
            relying_party: endpoints::XBL_RELYING_PARTY.to_owned(),
            token_type: "JWT".to_owned(),
        }
    }

    /// Builds an Xbox Live RPS authentication request from a Microsoft OAuth access token.
    ///
    /// Automatically prepends `"d="` if the token does not already begin with `"d="` or `"t="`.
    pub fn new(ms_access_token: &str) -> Self {
        let rps_ticket = if ms_access_token.starts_with("d=") || ms_access_token.starts_with("t=") {
            ms_access_token.to_owned()
        } else {
            format!("d={ms_access_token}")
        };
        Self::with_rps_ticket(rps_ticket)
    }
}

/// Single `xui` claim object containing the Xbox user hash (`uhs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XboxUserClaim {
    pub uhs: String,
}

/// `DisplayClaims` block in Xbox Live and XSTS responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XboxDisplayClaims {
    pub xui: Vec<XboxUserClaim>,
}

/// Shared JSON response format returned by both [`endpoints::XBL_AUTHENTICATE_URL`]
/// and [`endpoints::XSTS_AUTHORIZE_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XboxAuthResponse {
    #[serde(rename = "IssueInstant")]
    pub issue_instant: String,
    #[serde(rename = "NotAfter")]
    pub not_after: String,
    #[serde(rename = "Token")]
    pub token: String,
    #[serde(rename = "DisplayClaims")]
    pub display_claims: XboxDisplayClaims,
}

impl XboxAuthResponse {
    /// Extracts the first Xbox user hash (`uhs`) from `DisplayClaims.xui`.
    pub fn user_hash(&self) -> Result<&str, AuthError> {
        self.display_claims
            .xui
            .first()
            .map(|c| c.uhs.as_str())
            .ok_or(AuthError::MissingUserHash)
    }
}

// ============================================================================
// Step 3: XSTS Token Authorization
// ============================================================================

/// Inner properties of an [`XstsAuthRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XstsAuthProperties {
    #[serde(rename = "SandboxId")]
    pub sandbox_id: String,
    #[serde(rename = "UserTokens")]
    pub user_tokens: Vec<String>,
}

/// JSON request body for `POST` [`endpoints::XSTS_AUTHORIZE_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XstsAuthRequest {
    #[serde(rename = "Properties")]
    pub properties: XstsAuthProperties,
    #[serde(rename = "RelyingParty")]
    pub relying_party: String,
    #[serde(rename = "TokenType")]
    pub token_type: String,
}

impl XstsAuthRequest {
    /// Creates an XSTS authorization request targeting Minecraft Services.
    pub fn new(xbl_token: impl Into<String>) -> Self {
        Self {
            properties: XstsAuthProperties {
                sandbox_id: "RETAIL".to_owned(),
                user_tokens: vec![xbl_token.into()],
            },
            relying_party: endpoints::MINECRAFT_RELYING_PARTY.to_owned(),
            token_type: "JWT".to_owned(),
        }
    }
}

/// Known XSTS `XErr` codes returned on HTTP 401 responses.
pub mod xsts_errors {
    /// The Microsoft account does not have an Xbox account yet.
    pub const NO_XBOX_ACCOUNT: u64 = 2_148_916_233;
    /// Xbox Live is unavailable or banned in the user's region.
    pub const XBOX_UNAVAILABLE_IN_COUNTRY: u64 = 2_148_916_235;
    /// Adult verification required (South Korea).
    pub const ADULT_VERIFICATION_REQUIRED_1: u64 = 2_148_916_236;
    /// Adult verification required (South Korea).
    pub const ADULT_VERIFICATION_REQUIRED_2: u64 = 2_148_916_237;
    /// Account belongs to a minor and must be added to a Microsoft Family group.
    pub const CHILD_ACCOUNT: u64 = 2_148_916_238;
}

/// Error JSON payload returned by [`endpoints::XSTS_AUTHORIZE_URL`] on authorization failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XstsErrorResponse {
    #[serde(rename = "Identity", default)]
    pub identity: String,
    #[serde(rename = "XErr")]
    pub xerr: u64,
    #[serde(rename = "Message", default)]
    pub message: String,
    #[serde(rename = "Redirect", default)]
    pub redirect: String,
}

impl XstsErrorResponse {
    /// Converts this XSTS error payload into a descriptive [`AuthError::XstsError`].
    pub fn into_error(self) -> AuthError {
        let explanation = match self.xerr {
            xsts_errors::NO_XBOX_ACCOUNT => {
                "Account does not have an Xbox profile; sign in on xbox.com first"
            }
            xsts_errors::XBOX_UNAVAILABLE_IN_COUNTRY => {
                "Xbox Live is not available in this account's country or region"
            }
            xsts_errors::ADULT_VERIFICATION_REQUIRED_1
            | xsts_errors::ADULT_VERIFICATION_REQUIRED_2 => {
                "Account requires adult verification on Xbox Live"
            }
            xsts_errors::CHILD_ACCOUNT => {
                "Child account must be added to a Microsoft Family group by an adult"
            }
            _ => {
                if self.message.is_empty() {
                    "Unknown XSTS authorization error"
                } else {
                    self.message.as_str()
                }
            }
        };

        AuthError::XstsError {
            code: self.xerr,
            message: explanation.to_owned(),
        }
    }
}

// ============================================================================
// Step 4: Minecraft Services Authentication & Profile
// ============================================================================

/// JSON request body for `POST` [`endpoints::MC_LOGIN_WITH_XBOX_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinecraftXboxLoginRequest {
    #[serde(rename = "identityToken")]
    pub identity_token: String,
}

impl MinecraftXboxLoginRequest {
    /// Builds a Minecraft Services login request from the Xbox user hash (`uhs`) and XSTS token.
    pub fn new(user_hash: &str, xsts_token: &str) -> Self {
        Self {
            identity_token: format!("XBL3.0 x={user_hash};{xsts_token}"),
        }
    }

    /// Builds a Minecraft Services login request directly from an XSTS [`XboxAuthResponse`].
    pub fn from_xsts_response(xsts: &XboxAuthResponse) -> Result<Self, AuthError> {
        let uhs = xsts.user_hash()?;
        Ok(Self::new(uhs, &xsts.token))
    }
}

/// JSON response from `POST` [`endpoints::MC_LOGIN_WITH_XBOX_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinecraftXboxLoginResponse {
    /// Internal account UUID/subject (not the player's in-game username).
    pub username: String,
    #[serde(default)]
    pub roles: Vec<String>,
    pub access_token: String,
    pub token_type: String,
    pub expires_in: u64,
}

/// Skin entry in a [`MinecraftProfileResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinecraftSkin {
    pub id: String,
    pub state: String,
    pub url: String,
    #[serde(default)]
    pub variant: String,
}

/// Cape entry in a [`MinecraftProfileResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinecraftCape {
    pub id: String,
    pub state: String,
    pub url: String,
    #[serde(default)]
    pub alias: String,
}

/// JSON response from `GET` [`endpoints::MC_PROFILE_URL`] (with `Authorization: Bearer <token>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinecraftProfileResponse {
    /// Undashed 32-char lowercase UUID returned by Minecraft Services.
    pub id: String,
    /// Player's in-game Minecraft username.
    pub name: String,
    #[serde(default)]
    pub skins: Vec<MinecraftSkin>,
    #[serde(default)]
    pub capes: Vec<MinecraftCape>,
}

impl MinecraftProfileResponse {
    /// Converts this profile and a Minecraft access token into an online [`AccountSession`].
    pub fn into_session(self, access_token: impl Into<String>) -> Result<AccountSession, AuthError> {
        AccountSession::online(self.name, &self.id, access_token)
    }
}

// ============================================================================
// Step 5: Mojang SessionServer Join
// ============================================================================

/// JSON request body for `POST` [`endpoints::MOJANG_SESSION_JOIN_URL`].
///
/// Sent by the client in response to `S01PacketEncryptionRequest` before sending
/// `C01PacketEncryptionResponse`. A successful join returns HTTP 204 No Content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionJoinRequest {
    #[serde(rename = "accessToken")]
    pub access_token: String,
    /// Player UUID **without** hyphens (32 lowercase hex characters).
    #[serde(rename = "selectedProfile")]
    pub selected_profile: String,
    /// Server hash computed by [`crate::crypto::minecraft_sha1_hex`].
    #[serde(rename = "serverId")]
    pub server_id: String,
}

impl SessionJoinRequest {
    /// Creates a [`SessionJoinRequest`] directly from raw fields, stripping any dashes from
    /// `selected_profile`.
    pub fn new(
        access_token: impl Into<String>,
        selected_profile: &str,
        server_id: impl Into<String>,
    ) -> Result<Self, AuthError> {
        Ok(Self {
            access_token: access_token.into(),
            selected_profile: strip_uuid_dashes(selected_profile)?,
            server_id: server_id.into(),
        })
    }

    /// Creates a [`SessionJoinRequest`] from an online [`AccountSession`] and a server hash.
    pub fn from_session(
        session: &AccountSession,
        server_hash: impl Into<String>,
    ) -> Result<Self, AuthError> {
        if !session.is_online {
            return Err(AuthError::OfflineSessionNotAllowed);
        }
        let token = session
            .access_token
            .as_deref()
            .filter(|t| !t.is_empty())
            .ok_or(AuthError::MissingAccessToken)?;

        Self::new(token, &session.uuid, server_hash)
    }
}

// ============================================================================
// RFC 1321 MD5 (used solely for vanilla Minecraft UUID v3 offline UUIDs)
// ============================================================================

fn md5_digest(input: &[u8]) -> [u8; 16] {
    #[rustfmt::skip]
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22,  7, 12, 17, 22,  7, 12, 17, 22,  7, 12, 17, 22,
        5,  9, 14, 20,  5,  9, 14, 20,  5,  9, 14, 20,  5,  9, 14, 20,
        4, 11, 16, 23,  4, 11, 16, 23,  4, 11, 16, 23,  4, 11, 16, 23,
        6, 10, 15, 21,  6, 10, 15, 21,  6, 10, 15, 21,  6, 10, 15, 21,
    ];

    #[rustfmt::skip]
    const K: [u32; 64] = [
        0xd76a_a478, 0xe8c7_b756, 0x2420_70db, 0xc1bd_ceee,
        0xf57c_0faf, 0x4787_c62a, 0xa830_4613, 0xfd46_9501,
        0x6980_98d8, 0x8b44_f7af, 0xffff_5bb1, 0x895c_d7be,
        0x6b90_1122, 0xfd98_7193, 0xa679_438e, 0x49b4_0821,
        0xf61e_2562, 0xc040_b340, 0x265e_5a51, 0xe9b6_c7aa,
        0xd62f_105d, 0x0244_1453, 0xd8a1_e681, 0xe7d3_fbc8,
        0x21e1_cde6, 0xc337_07d6, 0xf4d5_0d87, 0x455a_14ed,
        0xa9e3_e905, 0xfcef_a3f8, 0x676f_02d9, 0x8d2a_4c8a,
        0xfffa_3942, 0x8771_f681, 0x6d9d_6122, 0xfde5_380c,
        0xa4be_ea44, 0x4bde_cfa9, 0xf6bb_4b60, 0xbebf_bc70,
        0x289b_7ec6, 0xeaa1_27fa, 0xd4ef_3085, 0x0488_1d05,
        0xd9d4_d039, 0xe6db_99e5, 0x1fa2_7cf8, 0xc4ac_5665,
        0xf429_2244, 0x432a_ff97, 0xab94_23a7, 0xfc93_a039,
        0x655b_59c3, 0x8f0c_cc92, 0xffef_f47d, 0x8584_5dd1,
        0x6fa8_7e4f, 0xfe2c_e6e0, 0xa301_4314, 0x4e08_11a1,
        0xf753_7e82, 0xbd3a_f235, 0x2ad7_d2bb, 0xeb86_d391,
    ];

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(input.len() + 72);
    padded.extend_from_slice(input);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x6745_2301;
    let mut b0: u32 = 0xefcd_ab89;
    let mut c0: u32 = 0x98ba_dcfe;
    let mut d0: u32 = 0x1032_5476;

    for chunk in padded.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, word) in m.iter_mut().enumerate() {
            let off = i * 4;
            *word = u32::from_le_bytes([chunk[off], chunk[off + 1], chunk[off + 2], chunk[off + 3]]);
        }

        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);

        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };

            let temp = f
                .wrapping_add(a)
                .wrapping_add(K[i])
                .wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(temp.rotate_left(SHIFTS[i]));
        }

        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes_to_hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn rfc1321_md5_test_vectors() {
        assert_eq!(bytes_to_hex(&md5_digest(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(bytes_to_hex(&md5_digest(b"a")), "0cc175b9c0f1b6a831c399e269772661");
        assert_eq!(bytes_to_hex(&md5_digest(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            bytes_to_hex(&md5_digest(b"message digest")),
            "f96b697d7cb7938d525a2f31aaf161d0"
        );
        assert_eq!(
            bytes_to_hex(&md5_digest(b"abcdefghijklmnopqrstuvwxyz")),
            "c3fcd3d76192e4007dfb496cca67e13b"
        );
        assert_eq!(
            bytes_to_hex(&md5_digest(
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
            )),
            "d174ab98d277d9f5a5611c2c9f419d9f"
        );
        assert_eq!(
            bytes_to_hex(&md5_digest(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            )),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn offline_uuid_matches_vanilla_1_8_9() {
        // Verified against Java's UUID.nameUUIDFromBytes(("OfflinePlayer:" + name).getBytes(UTF_8))
        let notch = AccountSession::offline("Notch");
        assert_eq!(notch.username, "Notch");
        assert_eq!(notch.uuid, "b50ad385-829d-3141-a216-7e7d7539ba7f");
        assert_eq!(notch.access_token, None);
        assert!(!notch.is_online);

        let steve = AccountSession::offline("Steve");
        assert_eq!(steve.uuid, "5627dd98-e6be-3c21-b8a8-e92344183641");

        // Check UUID v3 version ('3') and RFC 4122 variant ('8', '9', 'a', or 'b')
        for name in ["Player", "jeb_", "Herobrine", "Test_User_123"] {
            let uuid = offline_uuid(name);
            assert_eq!(uuid.len(), 36);
            assert_eq!(&uuid[14..15], "3", "version nibble must be 3 for {name}");
            assert!(
                matches!(&uuid[19..20], "8" | "9" | "a" | "b"),
                "variant nibble must be 8/9/a/b for {name}, got {}",
                &uuid[19..20]
            );
        }
    }

    #[test]
    fn auth_pipeline_request_response_serialization() {
        // Step 1: Device code
        let dc_req = DeviceCodeRequest::new("test-client-id");
        assert_eq!(
            dc_req.form_params(),
            [
                ("client_id", "test-client-id"),
                ("scope", "XboxLive.signin offline_access")
            ]
        );

        let poll_req = DeviceTokenPollRequest::new("test-client-id", "dev-code-123");
        assert_eq!(
            poll_req.form_params()[0],
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")
        );

        // Step 2: Xbox Live
        let xbl_req = XboxLiveAuthRequest::new("ms_token_abc");
        let xbl_json: serde_json::Value = serde_json::to_value(&xbl_req).unwrap();
        assert_eq!(xbl_json["Properties"]["AuthMethod"], "RPS");
        assert_eq!(xbl_json["Properties"]["SiteName"], "user.auth.xboxlive.com");
        assert_eq!(xbl_json["Properties"]["RpsTicket"], "d=ms_token_abc");
        assert_eq!(xbl_json["RelyingParty"], "http://auth.xboxlive.com");
        assert_eq!(xbl_json["TokenType"], "JWT");

        let xbl_resp: XboxAuthResponse = serde_json::from_str(
            r#"{
                "IssueInstant": "2026-01-01T00:00:00Z",
                "NotAfter": "2026-01-02T00:00:00Z",
                "Token": "xbl_jwt_token",
                "DisplayClaims": { "xui": [{ "uhs": "1234567890" }] }
            }"#,
        )
        .unwrap();
        assert_eq!(xbl_resp.user_hash().unwrap(), "1234567890");

        // Step 3: XSTS
        let xsts_req = XstsAuthRequest::new(&xbl_resp.token);
        let xsts_json: serde_json::Value = serde_json::to_value(&xsts_req).unwrap();
        assert_eq!(xsts_json["Properties"]["SandboxId"], "RETAIL");
        assert_eq!(xsts_json["Properties"]["UserTokens"][0], "xbl_jwt_token");
        assert_eq!(xsts_json["RelyingParty"], "rp://api.minecraftservices.com/");

        // Step 4: Minecraft Services login + profile
        let mc_req = MinecraftXboxLoginRequest::from_xsts_response(&xbl_resp).unwrap();
        let mc_json: serde_json::Value = serde_json::to_value(&mc_req).unwrap();
        assert_eq!(mc_json["identityToken"], "XBL3.0 x=1234567890;xbl_jwt_token");

        let profile: MinecraftProfileResponse = serde_json::from_str(
            r#"{
                "id": "069a79f444e94726a5befca90e38aaf5",
                "name": "Notch",
                "skins": [],
                "capes": []
            }"#,
        )
        .unwrap();
        let session = profile.into_session("mc_jwt_secret").unwrap();
        assert_eq!(session.username, "Notch");
        assert_eq!(session.uuid, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
        assert_eq!(session.access_token.as_deref(), Some("mc_jwt_secret"));
        assert!(session.is_online);

        // Step 5: Mojang SessionServer Join
        let join_req = session
            .build_session_join_request("-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1")
            .unwrap();
        let join_json: serde_json::Value = serde_json::to_value(&join_req).unwrap();
        assert_eq!(join_json["accessToken"], "mc_jwt_secret");
        assert_eq!(
            join_json["selectedProfile"],
            "069a79f444e94726a5befca90e38aaf5"
        );
        assert_eq!(
            join_json["serverId"],
            "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"
        );

        // Offline sessions must not produce a SessionServer join request
        let offline = AccountSession::offline("Notch");
        assert!(matches!(
            offline.build_session_join_request("abc"),
            Err(AuthError::OfflineSessionNotAllowed)
        ));
    }

    #[test]
    fn xsts_error_mapping() {
        let err_resp: XstsErrorResponse = serde_json::from_str(
            r#"{
                "Identity": "0",
                "XErr": 2148916233,
                "Message": "",
                "Redirect": "https://start.ui.xboxlive.com/CreateAccount"
            }"#,
        )
        .unwrap();
        let err = err_resp.into_error();
        assert!(matches!(
            err,
            AuthError::XstsError {
                code: 2_148_916_233,
                ..
            }
        ));
    }
}

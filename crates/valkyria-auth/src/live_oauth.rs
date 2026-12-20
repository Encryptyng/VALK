//! Complete online authentication pipeline for Minecraft 1.8.9:
//! Microsoft OAuth 2.0 Device Code -> Xbox Live (XBL) -> XSTS ->
//! Minecraft Services -> Mojang SessionServer Join, plus encrypted multi-account
//! disk caching (`AccountStore` -> `.local/auth_cache.json`).
//!
//! This module is intentionally HTTP-client-agnostic via [`HttpTransport`] and uses
//! only `std` plus existing `valkyria-auth` dependencies (`aes`, `cfb8`, `cipher`,
//! `sha1`, `serde`, `serde_json`, `thiserror`). Lightweight out-of-the-box transports
//! ([`PowerShellHttpTransport`] on Windows and [`CurlHttpTransport`] cross-platform)
//! are also provided so the full online flow can run without adding heavy HTTP crates.

use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aes::Aes128;
use cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, consts::U1, inout::InOutBuf};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use thiserror::Error;

use crate::crypto::minecraft_sha1_hex;
use crate::error::AuthError;
pub use crate::session::{
    AccountSession, DeviceCodeRequest, DeviceCodeResponse, DeviceTokenPollRequest,
    MicrosoftOAuthErrorResponse, MicrosoftTokenResponse, MinecraftCape, MinecraftProfileResponse,
    MinecraftSkin, MinecraftXboxLoginRequest, MinecraftXboxLoginResponse, RefreshTokenRequest,
    SessionJoinRequest, XboxAuthResponse, XboxDisplayClaims, XboxLiveAuthProperties,
    XboxLiveAuthRequest, XboxUserClaim, XstsAuthProperties, XstsAuthRequest, XstsErrorResponse,
    endpoints, format_canonical_uuid, strip_uuid_dashes, xsts_errors,
};

/// Default relative path for the encrypted on-disk account cache.
pub const DEFAULT_AUTH_CACHE_PATH: &str = ".local/auth_cache.json";

/// Default token expiry leeway in seconds (5 minutes) used to proactively refresh
/// Minecraft access tokens before they expire mid-session.
pub const DEFAULT_EXPIRY_LEEWAY_SECS: u64 = 300;

/// Default HTTP timeout in seconds for the built-in shell HTTP transports.
pub const DEFAULT_HTTP_TIMEOUT_SECS: u64 = 30;

/// Computes the Mojang 1.8.9 signed two's-complement SHA-1 server hash hex string
/// (`CryptManager.getServerIdHash`) used as `serverId` in `/session/minecraft/join`.
///
/// Alias for [`crate::crypto::minecraft_sha1_hex`].
fn mojang_sha1_hex(server_id: &str, shared_secret: &[u8], public_key_der: &[u8]) -> String {
    minecraft_sha1_hex(server_id, shared_secret, public_key_der)
}

// ============================================================================
// Errors
// ============================================================================

/// Categorized XSTS `XErr` rejection reasons returned by Xbox Live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum XstsErrorKind {
    /// `XErr 2148916233`: Microsoft account does not have an Xbox profile yet.
    NoXboxAccount,
    /// `XErr 2148916235`: Xbox Live is unavailable or banned in the account's region.
    XboxUnavailableInCountry,
    /// `XErr 2148916236` / `2148916237`: Account requires adult verification (South Korea).
    AdultVerificationRequired,
    /// `XErr 2148916238`: Child account that must be added to a Microsoft Family group.
    ChildAccount,
    /// Any other unrecognized XSTS `XErr` code.
    Unknown(u64),
}

/// Structured XSTS authorization rejection parsed from Xbox Live's 401 JSON body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XstsRejection {
    pub code: u64,
    pub kind: XstsErrorKind,
    pub message: String,
    pub redirect: Option<String>,
}

impl XstsRejection {
    /// Converts this structured rejection into the crate-level [`AuthError::XstsError`].
    pub fn into_auth_error(self) -> AuthError {
        AuthError::XstsError {
            code: self.code,
            message: self.message,
        }
    }
}

/// Errors returned by the live Microsoft -> Xbox Live -> XSTS -> Minecraft Services
/// authentication pipeline, Mojang sessionserver join client, and encrypted [`AccountStore`].
#[derive(Debug, Error)]
pub enum LiveAuthError {
    /// Underlying HTTP transport or OS command failure.
    #[error("HTTP transport error: {0}")]
    Transport(String),

    /// An endpoint returned an unexpected non-2xx HTTP status code.
    #[error("unexpected HTTP {status} from {url}: {body}")]
    HttpStatus {
        status: u16,
        url: String,
        body: String,
    },

    /// Microsoft OAuth 2.0 returned an error response.
    #[error("Microsoft OAuth error '{error}': {}", description.as_deref().unwrap_or("no details"))]
    OAuth {
        error: String,
        description: Option<String>,
    },

    /// The OAuth 2.0 device code expired before the user completed sign-in.
    #[error("Microsoft OAuth device code expired before authorization completed")]
    DeviceCodeExpired,

    /// The user explicitly declined the OAuth 2.0 device code prompt.
    #[error("user declined Microsoft OAuth device authorization")]
    AuthorizationDeclined,

    /// XSTS authorization rejected the Xbox Live token.
    #[error("XSTS authorization failed (XErr {}): {}", .0.code, .0.message)]
    Xsts(XstsRejection),

    /// Xbox Live or XSTS response did not include a `DisplayClaims.xui[0].uhs` claim.
    #[error("Xbox response missing user hash (uhs) claim")]
    MissingUserHash,

    /// Xbox Live or XSTS response contained an empty token.
    #[error("Xbox response contained an empty token")]
    EmptyXboxToken,

    /// Minecraft Services returned HTTP 404 for `/minecraft/profile`.
    #[error("this Microsoft account does not own a Minecraft: Java Edition profile")]
    NoMinecraftProfile,

    /// Mojang SessionServer rejected `/session/minecraft/join` (expected HTTP 204).
    #[error("Mojang sessionserver rejected join request (HTTP {status}): {body}")]
    SessionJoinRejected { status: u16, body: String },

    /// UUID validation or normalization failed.
    #[error("invalid UUID: {0}")]
    InvalidUuid(String),

    /// Attempted to refresh an account that has no stored Microsoft refresh token.
    #[error("account has no stored Microsoft refresh token")]
    MissingRefreshToken,

    /// Account lookup or switch target was not found in [`AccountStore`].
    #[error("account not found in store: {0}")]
    AccountNotFound(String),

    /// Encrypted account cache decryption, authentication (MAC), or format error.
    #[error("encrypted account cache error: {0}")]
    CacheCrypto(String),

    /// Core [`AuthError`] propagated from `valkyria-auth`.
    #[error(transparent)]
    Core(#[from] AuthError),

    /// JSON serialization or deserialization failure.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// Filesystem I/O failure while reading or writing the account cache.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

// ============================================================================
// HTTP Transport Abstraction & Pure-Std Encoding Helpers
// ============================================================================

/// HTTP request method supported by the authentication pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpMethod {
    Get,
    Post,
}

impl HttpMethod {
    /// Returns the uppercase HTTP verb string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
        }
    }
}

/// Transport-agnostic HTTP request built by this module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

impl HttpRequest {
    /// Creates an HTTP `GET` request.
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Get,
            url: url.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    /// Creates an HTTP `POST` request with an `application/json` body.
    pub fn post_json<T: Serialize>(
        url: impl Into<String>,
        payload: &T,
    ) -> Result<Self, LiveAuthError> {
        let bytes = serde_json::to_vec(payload)?;
        Ok(Self {
            method: HttpMethod::Post,
            url: url.into(),
            headers: vec![
                ("Content-Type".to_owned(), "application/json".to_owned()),
                ("Accept".to_owned(), "application/json".to_owned()),
            ],
            body: Some(bytes),
        })
    }

    /// Creates an HTTP `POST` request with an `application/x-www-form-urlencoded` body.
    pub fn post_form(url: impl Into<String>, params: &[(&str, &str)]) -> Self {
        let encoded = encode_form_urlencoded(params);
        Self {
            method: HttpMethod::Post,
            url: url.into(),
            headers: vec![
                (
                    "Content-Type".to_owned(),
                    "application/x-www-form-urlencoded".to_owned(),
                ),
                ("Accept".to_owned(), "application/json".to_owned()),
            ],
            body: Some(encoded.into_bytes()),
        }
    }

    /// Appends or replaces an HTTP header (case-insensitive key match).
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        let name = name.into();
        let value = value.into();
        if let Some((_, existing)) = self
            .headers
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case(&name))
        {
            *existing = value;
        } else {
            self.headers.push((name, value));
        }
        self
    }

    /// Attaches an `Authorization: Bearer <token>` header.
    pub fn with_bearer_token(self, token: &str) -> Self {
        self.with_header("Authorization", format!("Bearer {token}"))
    }

    /// Returns the request body interpreted as UTF-8, if present and valid.
    pub fn body_str(&self) -> Option<&str> {
        self.body.as_deref().and_then(|b| std::str::from_utf8(b).ok())
    }

    /// Looks up a header value case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Transport-agnostic HTTP response consumed by parsers in this module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// Creates an [`HttpResponse`] from a status code and UTF-8 body string.
    pub fn from_text(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into().into_bytes(),
        }
    }

    /// Creates an empty [`HttpResponse`] (for example HTTP `204 No Content`).
    pub fn empty(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// Returns `true` for 2xx HTTP status codes.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Returns the response body decoded lossily as UTF-8.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// Parses the response body as JSON into `T`.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, LiveAuthError> {
        Ok(serde_json::from_slice(&self.body)?)
    }
}

/// Pluggable synchronous HTTP transport used by [`LiveAuthClient`] and [`SessionServerClient`].
///
/// Implement this trait to plug in `reqwest`, `ureq`, custom TLS sockets, or mock transports
/// for unit tests.
pub trait HttpTransport {
    /// Executes an HTTP(S) request and returns the raw status code, headers, and body bytes.
    ///
    /// Implementations MUST return `Ok(HttpResponse)` even for non-2xx HTTP statuses (400, 401,
    /// 404, etc.) so the auth pipeline can inspect OAuth and XSTS error JSON bodies.
    fn execute(&self, request: &HttpRequest) -> Result<HttpResponse, LiveAuthError>;
}

impl<T: HttpTransport + ?Sized> HttpTransport for &T {
    fn execute(&self, request: &HttpRequest) -> Result<HttpResponse, LiveAuthError> {
        (**self).execute(request)
    }
}

impl<T: HttpTransport + ?Sized> HttpTransport for Box<T> {
    fn execute(&self, request: &HttpRequest) -> Result<HttpResponse, LiveAuthError> {
        (**self).execute(request)
    }
}

/// Encodes key-value pairs as `application/x-www-form-urlencoded` per WHATWG URL Standard.
fn encode_form_urlencoded(params: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (idx, (k, v)) in params.iter().enumerate() {
        if idx > 0 {
            out.push('&');
        }
        percent_encode_form_component(k, &mut out);
        out.push('=');
        percent_encode_form_component(v, &mut out);
    }
    out
}

fn percent_encode_form_component(input: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => {
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0x0F) as usize] as char);
            }
        }
    }
}

// ============================================================================
// Built-In Lightweight Transports (Windows PowerShell/.NET & Cross-Platform curl)
// ============================================================================

/// Lightweight Windows HTTPS transport backed by PowerShell + .NET `System.Net.Http.HttpClient`
/// (which uses Windows Schannel TLS 1.2/1.3 and system root certificates).
///
/// Request metadata, headers, and bodies are passed via stdin JSON rather than command-line
/// arguments so OAuth tokens are never exposed in process argument lists.
#[derive(Debug, Clone)]
pub struct PowerShellHttpTransport {
    pub timeout_secs: u64,
}

impl Default for PowerShellHttpTransport {
    fn default() -> Self {
        Self {
            timeout_secs: DEFAULT_HTTP_TIMEOUT_SECS,
        }
    }
}

impl PowerShellHttpTransport {
    /// Creates a PowerShell/.NET transport with a custom request timeout in seconds.
    pub fn new(timeout_secs: u64) -> Self {
        Self { timeout_secs }
    }
}

#[derive(Serialize)]
struct PsBridgeRequest<'a> {
    method: &'a str,
    url: &'a str,
    headers: &'a [(String, String)],
    body_b64: Option<String>,
    timeout_secs: u64,
}

#[derive(Deserialize)]
struct PsBridgeResponse {
    status: u16,
    #[serde(default)]
    headers: Vec<(String, String)>,
    body_b64: String,
}

impl HttpTransport for PowerShellHttpTransport {
    fn execute(&self, request: &HttpRequest) -> Result<HttpResponse, LiveAuthError> {
        let bridge_req = PsBridgeRequest {
            method: request.method.as_str(),
            url: &request.url,
            headers: &request.headers,
            body_b64: request.body.as_deref().map(base64_encode),
            timeout_secs: self.timeout_secs.max(1),
        };
        let stdin_json = serde_json::to_vec(&bridge_req)?;

        // Uses .NET HttpClient via stdin JSON and emits ASCII JSON on stdout.
        // Preserves full response bodies for 400/401/404 and handles 204 No Content.
        const PS_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
[System.Net.ServicePointManager]::SecurityProtocol = [System.Net.SecurityProtocolType]::Tls12 -bor 3072
$raw = [Console]::In.ReadToEnd()
$req = ConvertFrom-Json -InputObject $raw
$handler = New-Object System.Net.Http.HttpClientHandler
$client = New-Object System.Net.Http.HttpClient($handler)
$client.Timeout = [TimeSpan]::FromSeconds([double]$req.timeout_secs)
try {
    $method = New-Object System.Net.Http.HttpMethod($req.method)
    $msg = New-Object System.Net.Http.HttpRequestMessage($method, $req.url)
    $contentType = $null
    foreach ($h in $req.headers) {
        $k = [string]$h[0]
        $v = [string]$h[1]
        if ($k.Equals('Content-Type', [System.StringComparison]::OrdinalIgnoreCase)) {
            $contentType = $v
        } else {
            [void]$msg.Headers.TryAddWithoutValidation($k, $v)
        }
    }
    if ($null -ne $req.body_b64) {
        $bytes = [Convert]::FromBase64String([string]$req.body_b64)
        $content = New-Object System.Net.Http.ByteArrayContent(,$bytes)
        if ($null -ne $contentType) {
            $content.Headers.TryAddWithoutValidation('Content-Type', $contentType) | Out-Null
        }
        $msg.Content = $content
    }
    $resp = $client.SendAsync($msg).GetAwaiter().GetResult()
    $respBytes = $resp.Content.ReadAsByteArrayAsync().GetAwaiter().GetResult()
    $hdrs = @()
    foreach ($h in $resp.Headers) {
        $hdrs += ,@([string]$h.Key, ([string]::Join(', ', $h.Value)))
    }
    foreach ($h in $resp.Content.Headers) {
        $hdrs += ,@([string]$h.Key, ([string]::Join(', ', $h.Value)))
    }
    $out = [PSCustomObject]@{
        status = [int]$resp.StatusCode
        headers = $hdrs
        body_b64 = [Convert]::ToBase64String($respBytes)
    }
    [Console]::Out.Write(($out | ConvertTo-Json -Compress -Depth 5))
} finally {
    $client.Dispose()
}
"#;

        let mut child = Command::new("powershell.exe")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                PS_SCRIPT,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| LiveAuthError::Transport(format!("failed to spawn powershell.exe: {e}")))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(&stdin_json).map_err(|e| {
                LiveAuthError::Transport(format!("failed writing request to powershell stdin: {e}"))
            })?;
        }

        let output = child.wait_with_output().map_err(|e| {
            LiveAuthError::Transport(format!("failed waiting on powershell.exe: {e}"))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(LiveAuthError::Transport(format!(
                "powershell HTTP bridge exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }

        let parsed: PsBridgeResponse = serde_json::from_slice(&output.stdout).map_err(|e| {
            LiveAuthError::Transport(format!(
                "invalid JSON from powershell HTTP bridge: {e} (stdout: {})",
                String::from_utf8_lossy(&output.stdout).trim()
            ))
        })?;

        let body = base64_decode(&parsed.body_b64).map_err(|e| {
            LiveAuthError::Transport(format!("invalid base64 body from powershell bridge: {e}"))
        })?;

        Ok(HttpResponse {
            status: parsed.status,
            headers: parsed.headers,
            body,
        })
    }
}

/// Lightweight cross-platform HTTPS transport backed by the system `curl` executable
/// (built into Windows 10/11+, macOS, and most Linux distributions).
#[derive(Debug, Clone)]
pub struct CurlHttpTransport {
    pub curl_binary: String,
    pub timeout_secs: u64,
}

impl Default for CurlHttpTransport {
    fn default() -> Self {
        Self {
            curl_binary: if cfg!(windows) {
                "curl.exe".to_owned()
            } else {
                "curl".to_owned()
            },
            timeout_secs: DEFAULT_HTTP_TIMEOUT_SECS,
        }
    }
}

impl CurlHttpTransport {
    /// Creates a `curl` transport with a custom timeout in seconds.
    pub fn new(timeout_secs: u64) -> Self {
        Self {
            timeout_secs,
            ..Self::default()
        }
    }
}

impl HttpTransport for CurlHttpTransport {
    fn execute(&self, request: &HttpRequest) -> Result<HttpResponse, LiveAuthError> {
        const STATUS_SENTINEL: &str = "\n__VALKYRIA_HTTP_STATUS__:";

        let mut cmd = Command::new(&self.curl_binary);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd.args([
            "--disable",
            "--silent",
            "--show-error",
            "--max-time",
            &self.timeout_secs.max(1).to_string(),
            "--request",
            request.method.as_str(),
            "--write-out",
            &format!("{STATUS_SENTINEL}%{{http_code}}"),
        ]);

        for (k, v) in &request.headers {
            cmd.arg("--header").arg(format!("{k}: {v}"));
        }

        if request.body.is_some() {
            cmd.args(["--data-binary", "@-"]);
        }

        cmd.arg(&request.url)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            LiveAuthError::Transport(format!("failed to spawn {}: {e}", self.curl_binary))
        })?;

        if let Some(body) = &request.body
            && let Some(mut stdin) = child.stdin.take()
        {
            stdin.write_all(body).map_err(|e| {
                LiveAuthError::Transport(format!("failed writing body to curl stdin: {e}"))
            })?;
        }

        let output = child
            .wait_with_output()
            .map_err(|e| LiveAuthError::Transport(format!("failed waiting on curl: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(LiveAuthError::Transport(format!(
                "curl exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }

        let sentinel = STATUS_SENTINEL.as_bytes();
        let pos = output
            .stdout
            .windows(sentinel.len())
            .rposition(|w| w == sentinel)
            .ok_or_else(|| {
                LiveAuthError::Transport("curl output missing HTTP status sentinel".to_owned())
            })?;

        let body = output.stdout[..pos].to_vec();
        let status_bytes = &output.stdout[pos + sentinel.len()..];
        let status_str = std::str::from_utf8(status_bytes)
            .map_err(|_| LiveAuthError::Transport("non-UTF8 HTTP status from curl".to_owned()))?
            .trim();
        let status: u16 = status_str.parse().map_err(|_| {
            LiveAuthError::Transport(format!("invalid HTTP status from curl: '{status_str}'"))
        })?;

        Ok(HttpResponse {
            status,
            headers: Vec::new(),
            body,
        })
    }
}

/// Platform default transport: [`PowerShellHttpTransport`] on Windows, [`CurlHttpTransport`] elsewhere.
#[derive(Debug, Clone)]
pub enum SystemHttpTransport {
    PowerShell(PowerShellHttpTransport),
    Curl(CurlHttpTransport),
}

impl Default for SystemHttpTransport {
    fn default() -> Self {
        if cfg!(windows) {
            Self::PowerShell(PowerShellHttpTransport::default())
        } else {
            Self::Curl(CurlHttpTransport::default())
        }
    }
}

impl HttpTransport for SystemHttpTransport {
    fn execute(&self, request: &HttpRequest) -> Result<HttpResponse, LiveAuthError> {
        match self {
            Self::PowerShell(t) => t.execute(request),
            Self::Curl(t) => t.execute(request),
        }
    }
}

// ============================================================================
// Step 1: Microsoft OAuth 2.0 Device Code Flow (Builders & Parsers)
// ============================================================================

/// Outcome of a single device-code token poll against [`endpoints::MS_TOKEN_URL`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceTokenPollOutcome {
    /// User has not yet finished signing in (`authorization_pending`).
    Pending,
    /// Server requested increasing the poll interval by +5 seconds (`slow_down`).
    SlowDown,
    /// User authorized the device and Microsoft returned tokens.
    Authorized(MicrosoftTokenResponse),
}

/// Builds the HTTP `POST` request for [`endpoints::MS_DEVICE_CODE_URL`].
fn build_device_code_http_request(client_id: &str, scope: Option<&str>) -> HttpRequest {
    let mut req = DeviceCodeRequest::new(client_id);
    if let Some(custom_scope) = scope {
        req.scope = custom_scope.to_owned();
    }
    HttpRequest::post_form(endpoints::MS_DEVICE_CODE_URL, &req.form_params())
}

/// Parses an HTTP response from [`endpoints::MS_DEVICE_CODE_URL`] into [`DeviceCodeResponse`].
fn parse_device_code_response(
    response: &HttpResponse,
) -> Result<DeviceCodeResponse, LiveAuthError> {
    if response.is_success() {
        return response.json();
    }

    if let Ok(oauth_err) = response.json::<MicrosoftOAuthErrorResponse>() {
        return Err(LiveAuthError::OAuth {
            error: oauth_err.error,
            description: oauth_err.error_description,
        });
    }

    Err(LiveAuthError::HttpStatus {
        status: response.status,
        url: endpoints::MS_DEVICE_CODE_URL.to_owned(),
        body: response.text(),
    })
}

/// Builds the HTTP `POST` request for polling [`endpoints::MS_TOKEN_URL`] with a device code.
fn build_token_poll_http_request(client_id: &str, device_code: &str) -> HttpRequest {
    let req = DeviceTokenPollRequest::new(client_id, device_code);
    HttpRequest::post_form(endpoints::MS_TOKEN_URL, &req.form_params())
}

/// Parses a single device-code poll response from [`endpoints::MS_TOKEN_URL`].
fn parse_token_poll_response(
    response: &HttpResponse,
) -> Result<DeviceTokenPollOutcome, LiveAuthError> {
    if response.is_success() {
        let token: MicrosoftTokenResponse = response.json()?;
        return Ok(DeviceTokenPollOutcome::Authorized(token));
    }

    if let Ok(oauth_err) = response.json::<MicrosoftOAuthErrorResponse>() {
        if oauth_err.is_pending() {
            return Ok(DeviceTokenPollOutcome::Pending);
        }
        if oauth_err.is_slow_down() {
            return Ok(DeviceTokenPollOutcome::SlowDown);
        }
        if oauth_err.is_expired() {
            return Err(LiveAuthError::DeviceCodeExpired);
        }
        if oauth_err.is_declined() {
            return Err(LiveAuthError::AuthorizationDeclined);
        }
        return Err(LiveAuthError::OAuth {
            error: oauth_err.error,
            description: oauth_err.error_description,
        });
    }

    Err(LiveAuthError::HttpStatus {
        status: response.status,
        url: endpoints::MS_TOKEN_URL.to_owned(),
        body: response.text(),
    })
}

/// Builds the HTTP `POST` request for refreshing a Microsoft token at [`endpoints::MS_TOKEN_URL`].
fn build_refresh_token_http_request(
    client_id: &str,
    refresh_token: &str,
    scope: Option<&str>,
) -> HttpRequest {
    let mut req = RefreshTokenRequest::new(client_id, refresh_token);
    if let Some(custom_scope) = scope {
        req.scope = custom_scope.to_owned();
    }
    HttpRequest::post_form(endpoints::MS_TOKEN_URL, &req.form_params())
}

/// Parses a refresh-token exchange response from [`endpoints::MS_TOKEN_URL`].
fn parse_refresh_token_response(
    response: &HttpResponse,
) -> Result<MicrosoftTokenResponse, LiveAuthError> {
    if response.is_success() {
        return response.json();
    }

    if let Ok(oauth_err) = response.json::<MicrosoftOAuthErrorResponse>() {
        return Err(LiveAuthError::OAuth {
            error: oauth_err.error,
            description: oauth_err.error_description,
        });
    }

    Err(LiveAuthError::HttpStatus {
        status: response.status,
        url: endpoints::MS_TOKEN_URL.to_owned(),
        body: response.text(),
    })
}

// ============================================================================
// Step 2: Xbox Live (XBL) -> XSTS -> Minecraft Services (Builders & Parsers)
// ============================================================================

/// Validated Xbox Live or XSTS token together with its extracted `uhs` user hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XboxToken {
    pub token: String,
    pub user_hash: String,
    pub issue_instant: String,
    pub not_after: String,
}

impl XboxToken {
    /// Extracts a validated [`XboxToken`] from a raw [`XboxAuthResponse`].
    pub fn from_response(resp: XboxAuthResponse) -> Result<Self, LiveAuthError> {
        if resp.token.is_empty() {
            return Err(LiveAuthError::EmptyXboxToken);
        }
        let user_hash = resp
            .user_hash()
            .map_err(|_| LiveAuthError::MissingUserHash)?
            .to_owned();
        if user_hash.is_empty() {
            return Err(LiveAuthError::MissingUserHash);
        }
        Ok(Self {
            token: resp.token,
            user_hash,
            issue_instant: resp.issue_instant,
            not_after: resp.not_after,
        })
    }
}

/// Builds the HTTP `POST` request for [`endpoints::XBL_AUTHENTICATE_URL`].
fn build_xbl_http_request(ms_access_token: &str) -> Result<HttpRequest, LiveAuthError> {
    let payload = XboxLiveAuthRequest::new(ms_access_token);
    HttpRequest::post_json(endpoints::XBL_AUTHENTICATE_URL, &payload)
}

/// Parses the HTTP response from [`endpoints::XBL_AUTHENTICATE_URL`].
fn parse_xbl_response(response: &HttpResponse) -> Result<XboxToken, LiveAuthError> {
    if !response.is_success() {
        return Err(LiveAuthError::HttpStatus {
            status: response.status,
            url: endpoints::XBL_AUTHENTICATE_URL.to_owned(),
            body: response.text(),
        });
    }
    let parsed: XboxAuthResponse = response.json()?;
    XboxToken::from_response(parsed)
}

/// Builds the HTTP `POST` request for [`endpoints::XSTS_AUTHORIZE_URL`].
fn build_xsts_http_request(xbl_token: &str) -> Result<HttpRequest, LiveAuthError> {
    let payload = XstsAuthRequest::new(xbl_token);
    HttpRequest::post_json(endpoints::XSTS_AUTHORIZE_URL, &payload)
}

/// Classifies an [`XstsErrorResponse`] into a strongly typed [`XstsRejection`],
/// including `2148916233` (no Xbox account) and `2148916238` (child account).
fn classify_xsts_error(err: &XstsErrorResponse) -> XstsRejection {
    let (kind, default_msg) = match err.xerr {
        xsts_errors::NO_XBOX_ACCOUNT => (
            XstsErrorKind::NoXboxAccount,
            "Account does not have an Xbox profile; sign in on xbox.com first",
        ),
        xsts_errors::XBOX_UNAVAILABLE_IN_COUNTRY => (
            XstsErrorKind::XboxUnavailableInCountry,
            "Xbox Live is unavailable or restricted in this account's country or region",
        ),
        xsts_errors::ADULT_VERIFICATION_REQUIRED_1 | xsts_errors::ADULT_VERIFICATION_REQUIRED_2 => (
            XstsErrorKind::AdultVerificationRequired,
            "Account requires adult verification on Xbox Live",
        ),
        xsts_errors::CHILD_ACCOUNT => (
            XstsErrorKind::ChildAccount,
            "Child account (under 18) must be added to a Microsoft Family group by an adult",
        ),
        code => (
            XstsErrorKind::Unknown(code),
            if err.message.is_empty() {
                "Unknown XSTS authorization error"
            } else {
                err.message.as_str()
            },
        ),
    };

    let redirect = if err.redirect.is_empty() {
        None
    } else {
        Some(err.redirect.clone())
    };

    XstsRejection {
        code: err.xerr,
        kind,
        message: default_msg.to_owned(),
        redirect,
    }
}

/// Parses the HTTP response from [`endpoints::XSTS_AUTHORIZE_URL`], mapping HTTP 401
/// `XErr` JSON payloads to [`LiveAuthError::Xsts`].
fn parse_xsts_response(response: &HttpResponse) -> Result<XboxToken, LiveAuthError> {
    if response.is_success() {
        let parsed: XboxAuthResponse = response.json()?;
        return XboxToken::from_response(parsed);
    }

    if let Ok(xsts_err) = response.json::<XstsErrorResponse>() {
        return Err(LiveAuthError::Xsts(classify_xsts_error(&xsts_err)));
    }

    Err(LiveAuthError::HttpStatus {
        status: response.status,
        url: endpoints::XSTS_AUTHORIZE_URL.to_owned(),
        body: response.text(),
    })
}

/// Builds the HTTP `POST` request for [`endpoints::MC_LOGIN_WITH_XBOX_URL`].
fn build_mc_login_http_request(
    user_hash: &str,
    xsts_token: &str,
) -> Result<HttpRequest, LiveAuthError> {
    let payload = MinecraftXboxLoginRequest::new(user_hash, xsts_token);
    HttpRequest::post_json(endpoints::MC_LOGIN_WITH_XBOX_URL, &payload)
}

/// Parses the HTTP response from [`endpoints::MC_LOGIN_WITH_XBOX_URL`].
fn parse_mc_login_response(
    response: &HttpResponse,
) -> Result<MinecraftXboxLoginResponse, LiveAuthError> {
    if !response.is_success() {
        return Err(LiveAuthError::HttpStatus {
            status: response.status,
            url: endpoints::MC_LOGIN_WITH_XBOX_URL.to_owned(),
            body: response.text(),
        });
    }
    response.json()
}

/// Extracted Minecraft Java Edition profile details from [`endpoints::MC_PROFILE_URL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinecraftProfileInfo {
    /// Player's in-game username.
    pub username: String,
    /// Canonical hyphenated lowercase UUID (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`).
    pub uuid_dashed: String,
    /// Undashed 32-character lowercase UUID (used by Mojang `selectedProfile`).
    pub uuid_dashless: String,
    /// Active skin texture URL (or first skin URL if none is marked `ACTIVE`).
    pub skin_url: Option<String>,
    /// Active skin variant (`"CLASSIC"` or `"SLIM"`), if available.
    pub skin_variant: Option<String>,
    /// Active cape texture URL, if available.
    pub cape_url: Option<String>,
    /// Full deserialized profile payload.
    pub raw: MinecraftProfileResponse,
}

impl MinecraftProfileInfo {
    /// Extracts normalized UUIDs, active skin URL, and active cape URL from a raw profile response.
    pub fn from_response(raw: MinecraftProfileResponse) -> Result<Self, LiveAuthError> {
        let uuid_dashless = strip_uuid_dashes(&raw.id)
            .map_err(|_| LiveAuthError::InvalidUuid(raw.id.clone()))?;
        let uuid_dashed = format_canonical_uuid(&uuid_dashless)
            .map_err(|_| LiveAuthError::InvalidUuid(raw.id.clone()))?;

        let active_skin = raw
            .skins
            .iter()
            .find(|s| s.state.eq_ignore_ascii_case("ACTIVE"))
            .or_else(|| raw.skins.first());
        let skin_url = active_skin
            .map(|s| s.url.clone())
            .filter(|u| !u.is_empty());
        let skin_variant = active_skin
            .map(|s| s.variant.clone())
            .filter(|v| !v.is_empty());

        let active_cape = raw
            .capes
            .iter()
            .find(|c| c.state.eq_ignore_ascii_case("ACTIVE"))
            .or_else(|| raw.capes.first());
        let cape_url = active_cape
            .map(|c| c.url.clone())
            .filter(|u| !u.is_empty());

        Ok(Self {
            username: raw.name.clone(),
            uuid_dashed,
            uuid_dashless,
            skin_url,
            skin_variant,
            cape_url,
            raw,
        })
    }
}

/// Builds the HTTP `GET` request for [`endpoints::MC_PROFILE_URL`] with `Authorization: Bearer`.
fn build_mc_profile_http_request(mc_access_token: &str) -> HttpRequest {
    HttpRequest::get(endpoints::MC_PROFILE_URL)
        .with_header("Accept", "application/json")
        .with_bearer_token(mc_access_token)
}

/// Parses the HTTP response from [`endpoints::MC_PROFILE_URL`].
fn parse_mc_profile_response(
    response: &HttpResponse,
) -> Result<MinecraftProfileInfo, LiveAuthError> {
    if response.status == 404 {
        return Err(LiveAuthError::NoMinecraftProfile);
    }
    if !response.is_success() {
        return Err(LiveAuthError::HttpStatus {
            status: response.status,
            url: endpoints::MC_PROFILE_URL.to_owned(),
            body: response.text(),
        });
    }
    let raw: MinecraftProfileResponse = response.json()?;
    MinecraftProfileInfo::from_response(raw)
}

// ============================================================================
// Step 3: Mojang 1.8.9 SessionServer Join Request Builder & Client
// ============================================================================

/// Builds the exact Mojang 1.8.9 `/session/minecraft/join` payload:
/// `{"accessToken", "selectedProfile", "serverId"}` where `serverId` is computed via
/// [`mojang_sha1_hex`] and `selectedProfile` is normalized to 32 dashless lowercase hex chars.
fn build_join_server_payload(
    access_token: &str,
    profile_uuid: &str,
    server_id: &str,
    shared_secret: &[u8],
    public_key_der: &[u8],
) -> Result<SessionJoinRequest, LiveAuthError> {
    if access_token.is_empty() {
        return Err(LiveAuthError::Core(AuthError::MissingAccessToken));
    }
    let server_hash = mojang_sha1_hex(server_id, shared_secret, public_key_der);
    let req = SessionJoinRequest::new(access_token, profile_uuid, server_hash)?;
    Ok(req)
}

/// Builds the exact HTTP `POST https://sessionserver.mojang.com/session/minecraft/join` request.
pub fn build_join_server_http_request(
    payload: &SessionJoinRequest,
) -> Result<HttpRequest, LiveAuthError> {
    HttpRequest::post_json(endpoints::MOJANG_SESSION_JOIN_URL, payload)
}

/// Parses the HTTP response from [`endpoints::MOJANG_SESSION_JOIN_URL`].
///
/// Mojang returns HTTP `204 No Content` on success.
pub fn parse_join_server_response(response: &HttpResponse) -> Result<(), LiveAuthError> {
    if response.status == 204 || response.is_success() {
        Ok(())
    } else {
        Err(LiveAuthError::SessionJoinRejected {
            status: response.status,
            body: response.text(),
        })
    }
}

/// Dedicated Mojang 1.8.9 SessionServer join client.
#[derive(Debug, Clone)]
pub struct SessionServerClient<T: HttpTransport> {
    transport: T,
}

impl<T: HttpTransport> SessionServerClient<T> {
    /// Creates a new SessionServer client backed by `transport`.
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// Returns a shared reference to the underlying [`HttpTransport`].
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Executes `POST https://sessionserver.mojang.com/session/minecraft/join` for a
    /// [`MinecraftAccount`] and returns the exact [`SessionJoinRequest`] that was sent.
    pub fn join_server(
        &self,
        account: &MinecraftAccount,
        server_id: &str,
        shared_secret: &[u8],
        public_key_der: &[u8],
    ) -> Result<SessionJoinRequest, LiveAuthError> {
        let payload = build_join_server_payload(
            &account.access_token,
            &account.uuid,
            server_id,
            shared_secret,
            public_key_der,
        )?;
        let http_req = build_join_server_http_request(&payload)?;
        let http_resp = self.transport.execute(&http_req)?;
        parse_join_server_response(&http_resp)?;
        Ok(payload)
    }

    /// Executes `POST https://sessionserver.mojang.com/session/minecraft/join` for an online
    /// [`AccountSession`] and returns the exact [`SessionJoinRequest`] that was sent.
    pub fn join_server_with_session(
        &self,
        session: &AccountSession,
        server_id: &str,
        shared_secret: &[u8],
        public_key_der: &[u8],
    ) -> Result<SessionJoinRequest, LiveAuthError> {
        let server_hash = mojang_sha1_hex(server_id, shared_secret, public_key_der);
        let payload = session.build_session_join_request(server_hash)?;
        let http_req = build_join_server_http_request(&payload)?;
        let http_resp = self.transport.execute(&http_req)?;
        parse_join_server_response(&http_resp)?;
        Ok(payload)
    }
}

// ============================================================================
// High-Level End-to-End Authentication Pipeline Client
// ============================================================================

/// Which Microsoft OAuth2 backend issued an account's refresh token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuthFlowProvider {
    /// Built-in Microsoft Live Connect device-code flow (`login.live.com`, no Azure registration needed).
    #[default]
    LiveConnect,
    /// Custom Microsoft Entra / Azure AD v2.0 App Registration (`login.microsoftonline.com`).
    AzureV2 { client_id: String },
}

/// RFC 7636 PKCE (`S256`) verifier, challenge, and anti-CSRF `state` token for browser redirect OAuth2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

impl PkceChallenge {
    /// Generates a cryptographically strong-enough per-login PKCE verifier/challenge and CSRF state.
    pub fn generate() -> Self {
        let mut verifier_bytes = [0u8; 32];
        let mut state_bytes = [0u8; 16];
        fill_random_bytes(&mut verifier_bytes);
        fill_random_bytes(&mut state_bytes);
        let verifier = base64url_encode(&verifier_bytes);
        let state = base64url_encode(&state_bytes);
        Self::from_verifier_and_state(verifier, state)
    }

    /// Deterministically derives the `S256` challenge from an explicit verifier and state (RFC 7636).
    pub fn from_verifier_and_state(verifier: impl Into<String>, state: impl Into<String>) -> Self {
        let verifier = verifier.into();
        let state = state.into();
        let digest = sha256_digest(verifier.as_bytes());
        let challenge = base64url_encode(&digest);
        Self {
            verifier,
            challenge,
            state,
        }
    }

    /// Builds the Microsoft Entra v2.0 browser authorization URL for a `localhost` redirect URI.
    pub fn build_azure_authorize_url(
        &self,
        client_id: &str,
        redirect_uri: &str,
        scope: Option<&str>,
    ) -> String {
        let scope = scope.unwrap_or(endpoints::MS_OAUTH_SCOPE);
        let query = encode_form_urlencoded(&[
            ("client_id", client_id),
            ("response_type", "code"),
            ("redirect_uri", redirect_uri),
            ("response_mode", "query"),
            ("scope", scope),
            ("state", &self.state),
            ("code_challenge", &self.challenge),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ]);
        format!("{}?{query}", endpoints::MS_AUTHORIZE_URL)
    }
}

/// High-level client orchestrating the full Microsoft -> Xbox Live -> XSTS ->
/// Minecraft Services -> Mojang SessionServer authentication pipeline.
#[derive(Debug, Clone)]
pub struct LiveAuthClient<T: HttpTransport> {
    client_id: String,
    scope: String,
    use_live_connect: bool,
    transport: T,
}

impl<T: HttpTransport> LiveAuthClient<T> {
    /// Creates a new [`LiveAuthClient`] for the given Azure App Registration `client_id`.
    pub fn new(client_id: impl Into<String>, transport: T) -> Self {
        Self {
            client_id: client_id.into(),
            scope: endpoints::MS_OAUTH_SCOPE.to_owned(),
            use_live_connect: false,
            transport,
        }
    }

    /// Creates a zero-setup [`LiveAuthClient`] using Microsoft Live Connect (`login.live.com`)
    /// with the public Minecraft device-code client ID (`00000000441cc96b`).
    pub fn live_connect(transport: T) -> Self {
        Self {
            client_id: endpoints::LIVE_MINECRAFT_CLIENT_ID.to_owned(),
            scope: endpoints::LIVE_XBOX_SCOPE.to_owned(),
            use_live_connect: true,
            transport,
        }
    }

    /// Creates a [`LiveAuthClient`] matching the [`AuthFlowProvider`] stored on an existing
    /// [`MinecraftAccount`] so silent token refresh hits the exact OAuth2 backend that issued it.
    pub fn for_provider(provider: &AuthFlowProvider, transport: T) -> Self {
        match provider {
            AuthFlowProvider::LiveConnect => Self::live_connect(transport),
            AuthFlowProvider::AzureV2 { client_id } => Self::new(client_id.clone(), transport),
        }
    }

    /// Returns `true` if this client uses Microsoft Live Connect (`login.live.com`) endpoints.
    pub fn is_live_connect(&self) -> bool {
        self.use_live_connect
    }

    /// Overrides the OAuth2 scope (defaults to `"XboxLive.signin offline_access"` for Azure AD v2
    /// or `"service::user.auth.xboxlive.com::MBI_SSL"` for Live Connect).
    pub fn with_scope(mut self, scope: impl Into<String>) -> Self {
        self.scope = scope.into();
        self
    }

    /// Returns the configured OAuth2 client ID.
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Returns a shared reference to the underlying [`HttpTransport`].
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Step 1a: Requests a new Microsoft OAuth2 device code (`user_code`, `verification_uri`, etc.).
    /// Automatically targets `login.live.com/oauth20_connect.srf` when created via
    /// [`Self::live_connect`] or `login.microsoftonline.com/.../devicecode` for Azure AD v2.
    pub fn start_device_code_flow(&self) -> Result<DeviceCodeResponse, LiveAuthError> {
        let req = if self.use_live_connect {
            HttpRequest::post_form(
                endpoints::LIVE_DEVICE_CODE_URL,
                &[
                    ("client_id", self.client_id.as_str()),
                    ("scope", self.scope.as_str()),
                    ("response_type", "device_code"),
                ],
            )
        } else {
            build_device_code_http_request(&self.client_id, Some(&self.scope))
        };
        let resp = self.transport.execute(&req)?;
        parse_device_code_response(&resp)
    }

    /// Step 1b (non-blocking): Performs a single poll against Microsoft's token endpoint.
    pub fn poll_device_token_once(
        &self,
        device_code: &str,
    ) -> Result<DeviceTokenPollOutcome, LiveAuthError> {
        let req = if self.use_live_connect {
            HttpRequest::post_form(
                endpoints::LIVE_TOKEN_URL,
                &[
                    ("grant_type", endpoints::MS_DEVICE_CODE_GRANT_TYPE),
                    ("client_id", self.client_id.as_str()),
                    ("device_code", device_code),
                ],
            )
        } else {
            build_token_poll_http_request(&self.client_id, device_code)
        };
        let resp = self.transport.execute(&req)?;
        parse_token_poll_response(&resp)
    }

    /// Exchanges an authorization `code` captured on a local `http://127.0.0.1:<port>/callback`
    /// redirect (using PKCE `code_verifier`) for Microsoft OAuth2 tokens.
    pub fn exchange_azure_auth_code(
        &self,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<MicrosoftTokenResponse, LiveAuthError> {
        let req = HttpRequest::post_form(
            endpoints::MS_TOKEN_URL,
            &[
                ("client_id", self.client_id.as_str()),
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", redirect_uri),
                ("code_verifier", code_verifier),
                ("scope", self.scope.as_str()),
            ],
        );
        let resp = self.transport.execute(&req)?;
        parse_refresh_token_response(&resp)
    }

    /// Step 1b (blocking): Polls Microsoft's token endpoint until the user completes sign-in,
    /// declines, or the device code expires, honoring `interval` and `slow_down` backoff.
    pub fn poll_device_token_blocking<F>(
        &self,
        device: &DeviceCodeResponse,
        mut on_poll_attempt: F,
    ) -> Result<MicrosoftTokenResponse, LiveAuthError>
    where
        F: FnMut(u32),
    {
        let deadline = Instant::now() + Duration::from_secs(device.expires_in);
        let mut interval_secs = device.interval.max(1);
        let mut attempt = 0u32;

        loop {
            if Instant::now() >= deadline {
                return Err(LiveAuthError::DeviceCodeExpired);
            }
            attempt = attempt.saturating_add(1);
            on_poll_attempt(attempt);

            match self.poll_device_token_once(&device.device_code)? {
                DeviceTokenPollOutcome::Authorized(tokens) => return Ok(tokens),
                DeviceTokenPollOutcome::Pending => {}
                DeviceTokenPollOutcome::SlowDown => {
                    interval_secs = interval_secs.saturating_add(5);
                }
            }

            let now = Instant::now();
            if now >= deadline {
                return Err(LiveAuthError::DeviceCodeExpired);
            }
            let sleep_for = Duration::from_secs(interval_secs).min(deadline - now);
            thread::sleep(sleep_for);
        }
    }

    /// Step 1c: Exchanges a stored Microsoft `refresh_token` for fresh OAuth tokens.
    pub fn refresh_microsoft_token(
        &self,
        refresh_token: &str,
    ) -> Result<MicrosoftTokenResponse, LiveAuthError> {
        let req = if self.use_live_connect {
            HttpRequest::post_form(
                endpoints::LIVE_TOKEN_URL,
                &[
                    ("grant_type", endpoints::MS_REFRESH_TOKEN_GRANT_TYPE),
                    ("client_id", self.client_id.as_str()),
                    ("refresh_token", refresh_token),
                    ("scope", self.scope.as_str()),
                ],
            )
        } else {
            build_refresh_token_http_request(&self.client_id, refresh_token, Some(&self.scope))
        };
        let resp = self.transport.execute(&req)?;
        parse_refresh_token_response(&resp)
    }

    /// Step 2: Authenticates a Microsoft access token with Xbox Live (XBL).
    /// Automatically formats `RpsTicket` as `t=<token>` for Live Connect or `d=<token>` for Azure AD v2,
    /// retrying once with the alternate prefix if Xbox Live responds with HTTP 400/401.
    pub fn authenticate_xbl(&self, ms_access_token: &str) -> Result<XboxToken, LiveAuthError> {
        let has_prefix = ms_access_token.starts_with("d=") || ms_access_token.starts_with("t=");
        let primary = if has_prefix {
            ms_access_token.to_owned()
        } else if self.use_live_connect {
            format!("t={ms_access_token}")
        } else {
            format!("d={ms_access_token}")
        };
        let req = build_xbl_http_request(&primary)?;
        let resp = self.transport.execute(&req)?;
        match parse_xbl_response(&resp) {
            Ok(tok) => Ok(tok),
            Err(LiveAuthError::HttpStatus { status, .. })
                if !has_prefix && (status == 400 || status == 401) =>
            {
                let fallback = if self.use_live_connect {
                    format!("d={ms_access_token}")
                } else {
                    format!("t={ms_access_token}")
                };
                let req2 = build_xbl_http_request(&fallback)?;
                let resp2 = self.transport.execute(&req2)?;
                parse_xbl_response(&resp2)
            }
            Err(e) => Err(e),
        }
    }

    /// Step 3: Exchanges an Xbox Live token for an XSTS token scoped to Minecraft Services.
    pub fn authorize_xsts(&self, xbl_token: &str) -> Result<XboxToken, LiveAuthError> {
        let req = build_xsts_http_request(xbl_token)?;
        let resp = self.transport.execute(&req)?;
        parse_xsts_response(&resp)
    }

    /// Step 4a: Exchanges the XSTS token and `uhs` user hash for a Minecraft Services JWT.
    pub fn login_minecraft_with_xbox(
        &self,
        user_hash: &str,
        xsts_token: &str,
    ) -> Result<MinecraftXboxLoginResponse, LiveAuthError> {
        let req = build_mc_login_http_request(user_hash, xsts_token)?;
        let resp = self.transport.execute(&req)?;
        parse_mc_login_response(&resp)
    }

    /// Step 4b: Fetches the player's Minecraft Java Edition profile (username, UUID, skin URL).
    pub fn fetch_minecraft_profile(
        &self,
        mc_access_token: &str,
    ) -> Result<MinecraftProfileInfo, LiveAuthError> {
        let req = build_mc_profile_http_request(mc_access_token);
        let resp = self.transport.execute(&req)?;
        parse_mc_profile_response(&resp)
    }

    /// Runs Steps 2 -> 3 -> 4a -> 4b given Microsoft OAuth tokens and produces a complete
    /// [`MinecraftAccount`] stamped with `expires_at_unix = now_unix + mc_login.expires_in`.
    pub fn complete_minecraft_auth_at(
        &self,
        ms_tokens: &MicrosoftTokenResponse,
        now_unix: u64,
    ) -> Result<MinecraftAccount, LiveAuthError> {
        let xbl = self.authenticate_xbl(&ms_tokens.access_token)?;
        let xsts = self.authorize_xsts(&xbl.token)?;
        let mc_login = self.login_minecraft_with_xbox(&xsts.user_hash, &xsts.token)?;
        let profile = self.fetch_minecraft_profile(&mc_login.access_token)?;

        let provider = if self.use_live_connect {
            AuthFlowProvider::LiveConnect
        } else {
            AuthFlowProvider::AzureV2 {
                client_id: self.client_id.clone(),
            }
        };

        Ok(MinecraftAccount {
            username: profile.username,
            uuid: profile.uuid_dashed,
            access_token: mc_login.access_token,
            refresh_token: ms_tokens.refresh_token.clone(),
            expires_at_unix: now_unix.saturating_add(mc_login.expires_in),
            skin_url: profile.skin_url,
            skin_variant: profile.skin_variant,
            provider,
        })
    }

    /// Convenience wrapper around [`Self::complete_minecraft_auth_at`] using the current wall clock.
    pub fn complete_minecraft_auth(
        &self,
        ms_tokens: &MicrosoftTokenResponse,
    ) -> Result<MinecraftAccount, LiveAuthError> {
        self.complete_minecraft_auth_at(ms_tokens, current_unix_timestamp())
    }

    /// Refreshes an existing [`MinecraftAccount`] using its stored `refresh_token` and runs the
    /// full XBL -> XSTS -> Minecraft Services pipeline to issue a fresh Minecraft access token.
    pub fn refresh_account_at(
        &self,
        account: &MinecraftAccount,
        now_unix: u64,
    ) -> Result<MinecraftAccount, LiveAuthError> {
        let stored_refresh = account
            .refresh_token
            .as_deref()
            .filter(|t| !t.is_empty())
            .ok_or(LiveAuthError::MissingRefreshToken)?;

        let mut ms_tokens = self.refresh_microsoft_token(stored_refresh)?;
        // Microsoft may omit refresh_token when not rotating; preserve the existing one.
        if ms_tokens.refresh_token.is_none() {
            ms_tokens.refresh_token = Some(stored_refresh.to_owned());
        }
        self.complete_minecraft_auth_at(&ms_tokens, now_unix)
    }

    /// Ensures the active account in `store` has a valid, non-expired Minecraft access token
    /// at `now_unix`, automatically refreshing and updating `store` if expired.
    pub fn ensure_valid_active_account_at(
        &self,
        store: &mut AccountStore,
        now_unix: u64,
        leeway_secs: u64,
    ) -> Result<MinecraftAccount, LiveAuthError> {
        let current = store
            .active_account()
            .cloned()
            .ok_or_else(|| LiveAuthError::AccountNotFound("no active account".to_owned()))?;

        if !current.is_expired_at(now_unix, leeway_secs) {
            return Ok(current);
        }

        let refreshed = self.refresh_account_at(&current, now_unix)?;
        store.upsert_and_select(refreshed.clone())?;
        Ok(refreshed)
    }

    /// Step 5: Joins a Mojang-authenticated 1.8.9 server using this client's transport.
    pub fn join_server(
        &self,
        account: &MinecraftAccount,
        server_id: &str,
        shared_secret: &[u8],
        public_key_der: &[u8],
    ) -> Result<SessionJoinRequest, LiveAuthError> {
        SessionServerClient::new(&self.transport).join_server(
            account,
            server_id,
            shared_secret,
            public_key_der,
        )
    }
}

// ============================================================================
// Step 4: Encrypted Multi-Account Cache (`MinecraftAccount` & `AccountStore`)
// ============================================================================

/// Cached online Minecraft account credentials and profile metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinecraftAccount {
    /// Player's in-game username.
    pub username: String,
    /// Canonical hyphenated lowercase UUID (`8-4-4-4-12`).
    pub uuid: String,
    /// Minecraft Services JWT access token.
    pub access_token: String,
    /// Microsoft OAuth2 refresh token for silent re-authentication.
    #[serde(default)]
    pub refresh_token: Option<String>,
    /// Unix timestamp (seconds since 1970-01-01 UTC) when `access_token` expires.
    pub expires_at_unix: u64,
    /// Optional active skin texture URL.
    #[serde(default)]
    pub skin_url: Option<String>,
    /// Optional skin variant (`"CLASSIC"` or `"SLIM"`).
    #[serde(default)]
    pub skin_variant: Option<String>,
    /// Which Microsoft OAuth2 flow issued `refresh_token` (defaults to `LiveConnect` for legacy caches).
    #[serde(default)]
    pub provider: AuthFlowProvider,
}

impl MinecraftAccount {
    /// Returns the account's UUID stripped of hyphens (32 lowercase hex characters).
    pub fn uuid_dashless(&self) -> Result<String, LiveAuthError> {
        strip_uuid_dashes(&self.uuid).map_err(|_| LiveAuthError::InvalidUuid(self.uuid.clone()))
    }

    /// Returns `true` if `access_token` is expired (or within `leeway_secs` of expiring) at `now_unix`.
    pub fn is_expired_at(&self, now_unix: u64, leeway_secs: u64) -> bool {
        now_unix.saturating_add(leeway_secs) >= self.expires_at_unix
    }

    /// Returns `true` if `access_token` is expired or within [`DEFAULT_EXPIRY_LEEWAY_SECS`] of expiry.
    pub fn is_expired(&self) -> bool {
        self.is_expired_at(current_unix_timestamp(), DEFAULT_EXPIRY_LEEWAY_SECS)
    }

    /// Returns remaining valid seconds until expiry at `now_unix` (`0` if already expired).
    pub fn seconds_until_expiry(&self, now_unix: u64) -> u64 {
        self.expires_at_unix.saturating_sub(now_unix)
    }

    /// Converts this cached account into a core [`AccountSession`] for protocol login.
    pub fn to_account_session(&self) -> Result<AccountSession, LiveAuthError> {
        Ok(AccountSession::online(
            self.username.clone(),
            &self.uuid,
            self.access_token.clone(),
        )?)
    }
}

/// Multi-account store with active-account switching, automatic expiry checks,
/// and authenticated AES-128-CFB8 + HMAC-SHA1 encrypted disk persistence.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountStore {
    #[serde(default)]
    active_uuid: Option<String>,
    #[serde(default)]
    accounts: Vec<MinecraftAccount>,
}

/// On-disk JSON envelope stored at `.local/auth_cache.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct EncryptedCacheEnvelope {
    version: u32,
    cipher: String,
    salt_hex: String,
    iv_hex: String,
    ciphertext_b64: String,
    mac_hex: String,
}

const CACHE_FORMAT_VERSION: u32 = 1;
const CACHE_CIPHER_NAME: &str = "AES-128-CFB8+HMAC-SHA1";
const KDF_ITERATIONS: u32 = 10_000;

impl AccountStore {
    /// Creates an empty [`AccountStore`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns all cached accounts.
    pub fn accounts(&self) -> &[MinecraftAccount] {
        &self.accounts
    }

    /// Finds a cached account by canonical or dashless UUID (case-insensitive).
    pub fn account_by_uuid(&self, uuid: &str) -> Option<&MinecraftAccount> {
        let norm = format_canonical_uuid(uuid).ok()?;
        self.accounts.iter().find(|a| a.uuid == norm)
    }

    /// Returns the number of cached accounts.
    pub fn len(&self) -> usize {
        self.accounts.len()
    }

    /// Returns `true` if no accounts are stored.
    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty()
    }

    /// Returns the canonical UUID of the currently selected account, if any.
    pub fn active_uuid(&self) -> Option<&str> {
        self.active_uuid.as_deref()
    }

    /// Returns the currently selected account, if any.
    pub fn active_account(&self) -> Option<&MinecraftAccount> {
        let active = self.active_uuid.as_deref()?;
        self.accounts.iter().find(|a| a.uuid == active)
    }

    /// Returns a mutable reference to the currently selected account, if any.
    pub fn active_account_mut(&mut self) -> Option<&mut MinecraftAccount> {
        let active = self.active_uuid.as_deref()?;
        self.accounts.iter_mut().find(|a| a.uuid == active)
    }

    /// Returns the active account only if it is NOT expired at `now_unix` (with `leeway_secs`).
    pub fn active_valid_account_at(
        &self,
        now_unix: u64,
        leeway_secs: u64,
    ) -> Option<&MinecraftAccount> {
        self.active_account()
            .filter(|a| !a.is_expired_at(now_unix, leeway_secs))
    }

    /// Inserts or updates an account (matched by canonical UUID).
    /// If no account is currently active, the inserted account becomes active.
    pub fn upsert_account(&mut self, mut account: MinecraftAccount) -> Result<(), LiveAuthError> {
        account.uuid = format_canonical_uuid(&account.uuid)
            .map_err(|_| LiveAuthError::InvalidUuid(account.uuid.clone()))?;

        if let Some(existing) = self.accounts.iter_mut().find(|a| a.uuid == account.uuid) {
            *existing = account;
        } else {
            let uuid = account.uuid.clone();
            self.accounts.push(account);
            if self.active_uuid.is_none() {
                self.active_uuid = Some(uuid);
            }
        }
        Ok(())
    }

    /// Inserts or updates an account and makes it the active account.
    pub fn upsert_and_select(&mut self, account: MinecraftAccount) -> Result<(), LiveAuthError> {
        let canonical = format_canonical_uuid(&account.uuid)
            .map_err(|_| LiveAuthError::InvalidUuid(account.uuid.clone()))?;
        self.upsert_account(account)?;
        self.active_uuid = Some(canonical);
        Ok(())
    }

    /// Looks up an account by dashed UUID, dashless UUID, or case-insensitive username.
    pub fn find_account(&self, uuid_or_username: &str) -> Option<&MinecraftAccount> {
        let normalized_uuid = format_canonical_uuid(uuid_or_username).ok();
        self.accounts.iter().find(|a| {
            normalized_uuid.as_deref() == Some(a.uuid.as_str())
                || a.username.eq_ignore_ascii_case(uuid_or_username)
        })
    }

    /// Switches the active account by dashed UUID, dashless UUID, or case-insensitive username.
    pub fn switch_account(
        &mut self,
        uuid_or_username: &str,
    ) -> Result<&MinecraftAccount, LiveAuthError> {
        let target_uuid = self
            .find_account(uuid_or_username)
            .map(|a| a.uuid.clone())
            .ok_or_else(|| LiveAuthError::AccountNotFound(uuid_or_username.to_owned()))?;
        self.active_uuid = Some(target_uuid);
        Ok(self
            .active_account()
            .expect("target UUID was just verified present"))
    }

    /// Removes an account by dashed UUID, dashless UUID, or case-insensitive username.
    /// If the removed account was active, the first remaining account (if any) becomes active.
    pub fn remove_account(
        &mut self,
        uuid_or_username: &str,
    ) -> Result<MinecraftAccount, LiveAuthError> {
        let normalized_uuid = format_canonical_uuid(uuid_or_username).ok();
        let idx = self
            .accounts
            .iter()
            .position(|a| {
                normalized_uuid.as_deref() == Some(a.uuid.as_str())
                    || a.username.eq_ignore_ascii_case(uuid_or_username)
            })
            .ok_or_else(|| LiveAuthError::AccountNotFound(uuid_or_username.to_owned()))?;

        let removed = self.accounts.remove(idx);
        if self.active_uuid.as_deref() == Some(removed.uuid.as_str()) {
            self.active_uuid = self.accounts.first().map(|a| a.uuid.clone());
        }
        Ok(removed)
    }

    /// Encrypts this store into a JSON envelope string using `passphrase`.
    pub fn to_encrypted_json(&self, passphrase: &[u8]) -> Result<String, LiveAuthError> {
        if passphrase.is_empty() {
            return Err(LiveAuthError::CacheCrypto(
                "encryption passphrase must not be empty".to_owned(),
            ));
        }

        let plaintext = serde_json::to_vec(self)?;
        let salt = generate_entropy_16();
        let iv = generate_entropy_16();
        let (enc_key, mac_key) = derive_cache_keys(passphrase, &salt);

        let mut ciphertext = plaintext;
        let mut encryptor = cfb8::Encryptor::<Aes128>::new((&enc_key).into(), (&iv).into());
        let (blocks, _) = InOutBuf::from(&mut ciphertext[..]).into_chunks::<U1>();
        encryptor.encrypt_blocks_inout_mut(blocks);

        let mac = compute_envelope_mac(&mac_key, CACHE_FORMAT_VERSION, &salt, &iv, &ciphertext);

        let envelope = EncryptedCacheEnvelope {
            version: CACHE_FORMAT_VERSION,
            cipher: CACHE_CIPHER_NAME.to_owned(),
            salt_hex: hex_encode(&salt),
            iv_hex: hex_encode(&iv),
            ciphertext_b64: base64_encode(&ciphertext),
            mac_hex: hex_encode(&mac),
        };

        Ok(serde_json::to_string_pretty(&envelope)?)
    }

    /// Decrypts and authenticates an [`AccountStore`] from an encrypted JSON envelope string.
    pub fn from_encrypted_json(json_str: &str, passphrase: &[u8]) -> Result<Self, LiveAuthError> {
        if passphrase.is_empty() {
            return Err(LiveAuthError::CacheCrypto(
                "decryption passphrase must not be empty".to_owned(),
            ));
        }

        let envelope: EncryptedCacheEnvelope = serde_json::from_str(json_str)?;
        if envelope.version != CACHE_FORMAT_VERSION {
            return Err(LiveAuthError::CacheCrypto(format!(
                "unsupported auth cache version: {}",
                envelope.version
            )));
        }
        if envelope.cipher != CACHE_CIPHER_NAME {
            return Err(LiveAuthError::CacheCrypto(format!(
                "unsupported auth cache cipher: {}",
                envelope.cipher
            )));
        }

        let salt = hex_decode_exact::<16>(&envelope.salt_hex)
            .map_err(|e| LiveAuthError::CacheCrypto(format!("invalid salt_hex: {e}")))?;
        let iv = hex_decode_exact::<16>(&envelope.iv_hex)
            .map_err(|e| LiveAuthError::CacheCrypto(format!("invalid iv_hex: {e}")))?;
        let expected_mac = hex_decode_exact::<20>(&envelope.mac_hex)
            .map_err(|e| LiveAuthError::CacheCrypto(format!("invalid mac_hex: {e}")))?;
        let ciphertext = base64_decode(&envelope.ciphertext_b64)
            .map_err(|e| LiveAuthError::CacheCrypto(format!("invalid ciphertext_b64: {e}")))?;

        let (enc_key, mac_key) = derive_cache_keys(passphrase, &salt);
        let actual_mac = compute_envelope_mac(&mac_key, envelope.version, &salt, &iv, &ciphertext);

        if !constant_time_eq(&actual_mac, &expected_mac) {
            return Err(LiveAuthError::CacheCrypto(
                "MAC verification failed (wrong key or tampered cache file)".to_owned(),
            ));
        }

        let mut plaintext = ciphertext;
        let mut decryptor = cfb8::Decryptor::<Aes128>::new((&enc_key).into(), (&iv).into());
        let (blocks, _) = InOutBuf::from(&mut plaintext[..]).into_chunks::<U1>();
        decryptor.decrypt_blocks_inout_mut(blocks);

        let mut store: Self = serde_json::from_slice(&plaintext).map_err(|e| {
            LiveAuthError::CacheCrypto(format!("decrypted cache JSON is invalid: {e}"))
        })?;

        // Ensure active_uuid points to a valid stored account if accounts exist.
        if let Some(active) = &store.active_uuid
            && !store.accounts.iter().any(|a| &a.uuid == active)
        {
            store.active_uuid = store.accounts.first().map(|a| a.uuid.clone());
        }

        Ok(store)
    }

    /// Saves this store encrypted to `path` (creating parent directories such as `.local/`).
    pub fn save_encrypted(
        &self,
        path: impl AsRef<Path>,
        passphrase: &[u8],
    ) -> Result<(), LiveAuthError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let encoded = self.to_encrypted_json(passphrase)?;

        // Write to a sibling temporary file first to avoid truncating the cache on crashes.
        let tmp_path = temp_sibling_path(path);
        fs::write(&tmp_path, encoded.as_bytes())?;
        if fs::rename(&tmp_path, path).is_err() {
            // Windows does not overwrite existing files with std::fs::rename; fall back cleanly.
            let _ = fs::remove_file(path);
            if let Err(err) = fs::rename(&tmp_path, path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(LiveAuthError::Io(err));
            }
        }
        Ok(())
    }

    /// Loads an encrypted [`AccountStore`] from `path`.
    /// Returns an empty store if the file does not exist yet.
    pub fn load_encrypted_or_default(
        path: impl AsRef<Path>,
        passphrase: &[u8],
    ) -> Result<Self, LiveAuthError> {
        let path = path.as_ref();
        if !path.exists() {
            return Ok(Self::new());
        }
        Self::load_encrypted(path, passphrase)
    }

    /// Loads and decrypts an [`AccountStore`] from `path` (errors if the file is missing).
    pub fn load_encrypted(
        path: impl AsRef<Path>,
        passphrase: &[u8],
    ) -> Result<Self, LiveAuthError> {
        let contents = fs::read_to_string(path.as_ref())?;
        Self::from_encrypted_json(&contents, passphrase)
    }

    /// Saves this store to `.local/auth_cache.json` using [`default_machine_cache_key`].
    pub fn save_default(&self) -> Result<(), LiveAuthError> {
        self.save_encrypted(DEFAULT_AUTH_CACHE_PATH, &default_machine_cache_key())
    }

    /// Loads this store from `.local/auth_cache.json` using [`default_machine_cache_key`],
    /// returning an empty store if the file does not exist yet.
    pub fn load_default() -> Result<Self, LiveAuthError> {
        Self::load_encrypted_or_default(DEFAULT_AUTH_CACHE_PATH, &default_machine_cache_key())
    }
}

/// Derives a stable, machine-and-user-scoped local encryption key so cached tokens are never
/// written to disk in plaintext even when no explicit user passphrase is supplied.
pub fn default_machine_cache_key() -> Vec<u8> {
    // All v1 cache labels are part of the persisted format. Keep the original
    // values across crate renames so existing VALK installations can sign in.
    let mut hasher = Sha1::new();
    hasher.update(b"project-hilarious::auth-cache-machine-key-v1::");
    for var in ["USERNAME", "USER", "COMPUTERNAME", "HOSTNAME", "USERDOMAIN"] {
        hasher.update(var.as_bytes());
        hasher.update(b"=");
        if let Ok(val) = std::env::var(var) {
            hasher.update(val.as_bytes());
        }
        hasher.update(b";");
    }
    hasher.finalize().to_vec()
}

/// Returns the current Unix timestamp in whole seconds since 1970-01-01 UTC.
pub fn current_unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ============================================================================
// Pure-Std Mock Transport Helper (for unit & integration tests)
// ============================================================================

/// Scripted FIFO [`HttpTransport`] useful for testing the full auth pipeline offline.
#[derive(Debug, Default)]
pub struct MockHttpTransport {
    responses: Mutex<VecDeque<Result<HttpResponse, LiveAuthError>>>,
    recorded: Mutex<Vec<HttpRequest>>,
}

impl MockHttpTransport {
    /// Creates an empty mock transport.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueues an HTTP response to be returned by the next [`HttpTransport::execute`] call.
    pub fn push_response(&self, response: HttpResponse) {
        self.responses.lock().unwrap().push_back(Ok(response));
    }

    /// Enqueues a JSON HTTP response with the given status code.
    pub fn push_json_response<T: Serialize>(&self, status: u16, payload: &T) {
        let body = serde_json::to_vec(payload).expect("mock payload must serialize");
        self.push_response(HttpResponse {
            status,
            headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
            body,
        });
    }

    /// Enqueues a transport-level error.
    pub fn push_error(&self, err: LiveAuthError) {
        self.responses.lock().unwrap().push_back(Err(err));
    }

    /// Returns a snapshot of every [`HttpRequest`] recorded so far.
    pub fn recorded_requests(&self) -> Vec<HttpRequest> {
        self.recorded.lock().unwrap().clone()
    }
}

impl HttpTransport for MockHttpTransport {
    fn execute(&self, request: &HttpRequest) -> Result<HttpResponse, LiveAuthError> {
        self.recorded.lock().unwrap().push(request.clone());
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| {
                Err(LiveAuthError::Transport(format!(
                    "MockHttpTransport had no queued response for {} {}",
                    request.method.as_str(),
                    request.url
                )))
            })
    }
}

// ============================================================================
// Internal Crypto, Entropy, Hex & Base64 Primitives (Zero Extra Crates)
// ============================================================================

fn temp_sibling_path(path: &Path) -> PathBuf {
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let mut os = path.as_os_str().to_os_string();
    os.push(format!(".tmp.{pid}.{n}"));
    PathBuf::from(os)
}

fn generate_entropy_16() -> [u8; 16] {
    static ENTROPY_COUNTER: AtomicU64 = AtomicU64::new(1);
    let count = ENTROPY_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let stack_addr = (&count as *const u64) as usize;

    let mut hasher = Sha1::new();
    hasher.update(b"hilarious-auth-entropy-v1:");
    hasher.update(nanos.to_le_bytes());
    hasher.update(pid.to_le_bytes());
    hasher.update(count.to_le_bytes());
    hasher.update(stack_addr.to_le_bytes());
    let digest = hasher.finalize();

    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

/// Derives independent 16-byte AES-128 encryption key and 20-byte HMAC-SHA1 key
/// using iterated HMAC-SHA1 key stretching (PBKDF2-HMAC-SHA1 style).
fn derive_cache_keys(passphrase: &[u8], salt: &[u8; 16]) -> ([u8; 16], [u8; 20]) {
    let enc_block = pbkdf2_hmac_sha1_block(passphrase, salt, 1, KDF_ITERATIONS);
    let mac_block = pbkdf2_hmac_sha1_block(passphrase, salt, 2, KDF_ITERATIONS);

    let mut enc_key = [0u8; 16];
    enc_key.copy_from_slice(&enc_block[..16]);
    (enc_key, mac_block)
}

fn pbkdf2_hmac_sha1_block(
    passphrase: &[u8],
    salt: &[u8],
    block_index: u32,
    iterations: u32,
) -> [u8; 20] {
    let mut initial_msg = Vec::with_capacity(salt.len() + 4);
    initial_msg.extend_from_slice(salt);
    initial_msg.extend_from_slice(&block_index.to_be_bytes());

    let mut u = hmac_sha1(passphrase, &[&initial_msg]);
    let mut acc = u;
    for _ in 1..iterations {
        u = hmac_sha1(passphrase, &[&u]);
        for (a, b) in acc.iter_mut().zip(u.iter()) {
            *a ^= *b;
        }
    }
    acc
}

fn compute_envelope_mac(
    mac_key: &[u8; 20],
    version: u32,
    salt: &[u8; 16],
    iv: &[u8; 16],
    ciphertext: &[u8],
) -> [u8; 20] {
    let ver_bytes = version.to_be_bytes();
    hmac_sha1(
        mac_key,
        &[
            b"hilarious-auth-cache-mac-v1:",
            &ver_bytes,
            salt,
            iv,
            ciphertext,
        ],
    )
}

/// Standard RFC 2104 HMAC-SHA1 over multiple message chunks.
fn hmac_sha1(key: &[u8], chunks: &[&[u8]]) -> [u8; 20] {
    const BLOCK_SIZE: usize = 64;

    let mut key_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha1::digest(key);
        key_block[..20].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut inner = Sha1::new();
    inner.update(ipad);
    for chunk in chunks {
        inner.update(chunk);
    }
    let inner_digest = inner.finalize();

    let mut outer = Sha1::new();
    outer.update(opad);
    outer.update(inner_digest);
    outer.finalize().into()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

fn hex_decode_exact<const N: usize>(input: &str) -> Result<[u8; N], String> {
    if input.len() != N * 2 {
        return Err(format!(
            "expected {} hex chars, got {}",
            N * 2,
            input.len()
        ));
    }
    let mut out = [0u8; N];
    let bytes = input.as_bytes();
    for i in 0..N {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex byte 0x{b:02x}")),
    }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut chunks = input.chunks_exact(3);

    for chunk in &mut chunks {
        let n = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | (chunk[2] as u32);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(TABLE[(n & 0x3F) as usize] as char);
    }

    match chunks.remainder() {
        [a] => {
            let n = (*a as u32) << 16;
            out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
            out.push('=');
            out.push('=');
        }
        [a, b] => {
            let n = ((*a as u32) << 16) | ((*b as u32) << 8);
            out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
            out.push('=');
        }
        _ => {}
    }

    out
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if cleaned.len() % 4 != 0 {
        return Err(format!("invalid base64 length {}", cleaned.len()));
    }
    if cleaned.is_empty() {
        return Ok(Vec::new());
    }

    let mut out = Vec::with_capacity((cleaned.len() / 4) * 3);
    let total_chunks = cleaned.len() / 4;
    for (idx, chunk) in cleaned.chunks_exact(4).enumerate() {
        let is_last = idx + 1 == total_chunks;
        let a = base64_val(chunk[0])?;
        let b = base64_val(chunk[1])?;

        match (chunk[2], chunk[3]) {
            (b'=', b'=') if is_last => {
                out.push((a << 2) | (b >> 4));
            }
            (c_byte, b'=') if is_last => {
                let c = base64_val(c_byte)?;
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
            }
            (c_byte, d_byte) => {
                let c = base64_val(c_byte)?;
                let d = base64_val(d_byte)?;
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
                out.push((c << 6) | d);
            }
        }
    }

    Ok(out)
}

fn base64url_encode(input: &[u8]) -> String {
    base64_encode(input)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_owned()
}

fn fill_random_bytes(out: &mut [u8]) {
    static PKCE_NONCE: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut off = 0usize;
    while off < out.len() {
        let mut h = Sha1::new();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let ctr = PKCE_NONCE.fetch_add(1, Ordering::Relaxed);
        h.update(nanos.to_le_bytes());
        h.update(ctr.to_le_bytes());
        h.update(std::process::id().to_le_bytes());
        let addr = (out.as_ptr() as usize).to_le_bytes();
        h.update(addr);
        h.update((off as u64).to_le_bytes());
        let digest = h.finalize();
        let take = (out.len() - off).min(digest.len());
        out[off..off + take].copy_from_slice(&digest[..take]);
        off += take;
    }
}

/// Pure-Rust FIPS 180-4 / RFC 6234 SHA-256 digest (used for OAuth2 PKCE `S256` with zero extra crates).
fn sha256_digest(msg: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (msg.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((msg.len() + 9 + 63) & !63);
    padded.extend_from_slice(msg);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for block in padded.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn base64_val(b: u8) -> Result<u8, String> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(format!("invalid base64 character 0x{b:02x}")),
    }
}

// ============================================================================
// Comprehensive Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_account(username: &str, uuid: &str, expires_at_unix: u64) -> MinecraftAccount {
        MinecraftAccount {
            username: username.to_owned(),
            uuid: uuid.to_owned(),
            access_token: format!("mc_jwt_{username}"),
            refresh_token: Some(format!("ms_refresh_{username}")),
            expires_at_unix,
            skin_url: Some(format!(
                "http://textures.minecraft.net/texture/{username}_skin"
            )),
            skin_variant: Some("CLASSIC".to_owned()),
            provider: AuthFlowProvider::LiveConnect,
        }
    }

    #[test]
    fn device_code_request_and_response_parse() {
        let req = build_device_code_http_request("my-azure-client-id", None);
        assert_eq!(req.method, HttpMethod::Post);
        assert_eq!(req.url, endpoints::MS_DEVICE_CODE_URL);
        assert_eq!(
            req.header("Content-Type"),
            Some("application/x-www-form-urlencoded")
        );
        assert_eq!(
            req.body_str(),
            Some("client_id=my-azure-client-id&scope=XboxLive.signin+offline_access")
        );

        let resp = HttpResponse::from_text(
            200,
            r#"{
                "user_code": "ABCD-1234",
                "device_code": "DAQABAAEAAAD_device_secret",
                "verification_uri": "https://www.microsoft.com/link",
                "expires_in": 900,
                "interval": 5,
                "message": "To sign in, use a web browser to open the page https://www.microsoft.com/link and enter the code ABCD-1234."
            }"#,
        );
        let parsed = parse_device_code_response(&resp).unwrap();
        assert_eq!(parsed.user_code, "ABCD-1234");
        assert_eq!(parsed.verification_uri, "https://www.microsoft.com/link");
        assert_eq!(parsed.device_code, "DAQABAAEAAAD_device_secret");
        assert_eq!(parsed.interval, 5);
        assert_eq!(parsed.expires_in, 900);
        assert!(parsed.message.as_deref().unwrap().contains("ABCD-1234"));
    }

    #[test]
    fn token_poll_states_and_refresh_exchange() {
        let poll_req = build_token_poll_http_request("cid-1", "dev-code-xyz");
        assert_eq!(poll_req.url, endpoints::MS_TOKEN_URL);
        assert_eq!(
            poll_req.body_str(),
            Some(
                "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code&client_id=cid-1&device_code=dev-code-xyz"
            )
        );

        let pending = HttpResponse::from_text(
            400,
            r#"{"error":"authorization_pending","error_description":"AADSTS70016: Pending"}"#,
        );
        assert_eq!(
            parse_token_poll_response(&pending).unwrap(),
            DeviceTokenPollOutcome::Pending
        );

        let slow = HttpResponse::from_text(400, r#"{"error":"slow_down"}"#);
        assert_eq!(
            parse_token_poll_response(&slow).unwrap(),
            DeviceTokenPollOutcome::SlowDown
        );

        let expired = HttpResponse::from_text(400, r#"{"error":"expired_token"}"#);
        assert!(matches!(
            parse_token_poll_response(&expired),
            Err(LiveAuthError::DeviceCodeExpired)
        ));

        let declined = HttpResponse::from_text(400, r#"{"error":"authorization_declined"}"#);
        assert!(matches!(
            parse_token_poll_response(&declined),
            Err(LiveAuthError::AuthorizationDeclined)
        ));

        let ok = HttpResponse::from_text(
            200,
            r#"{
                "token_type": "Bearer",
                "scope": "XboxLive.signin offline_access",
                "expires_in": 3600,
                "access_token": "EwB4A8l6BAAU_ms_access",
                "refresh_token": "M.R3_BL2_ms_refresh"
            }"#,
        );
        match parse_token_poll_response(&ok).unwrap() {
            DeviceTokenPollOutcome::Authorized(tok) => {
                assert_eq!(tok.access_token, "EwB4A8l6BAAU_ms_access");
                assert_eq!(tok.refresh_token.as_deref(), Some("M.R3_BL2_ms_refresh"));
                assert_eq!(tok.expires_in, 3600);
            }
            other => panic!("expected Authorized, got {other:?}"),
        }

        // Refresh-token request & response
        let refresh_req = build_refresh_token_http_request("cid-1", "M.R3_BL2_ms_refresh", None);
        assert_eq!(refresh_req.url, endpoints::MS_TOKEN_URL);
        assert_eq!(
            refresh_req.body_str(),
            Some(
                "grant_type=refresh_token&client_id=cid-1&refresh_token=M.R3_BL2_ms_refresh&scope=XboxLive.signin+offline_access"
            )
        );
        let refreshed = parse_refresh_token_response(&ok).unwrap();
        assert_eq!(refreshed.access_token, "EwB4A8l6BAAU_ms_access");
    }

    #[test]
    fn xbl_xsts_mc_login_and_profile_payloads_and_parsers() {
        // 1. Xbox Live request + response
        let xbl_req = build_xbl_http_request("ms_access_123").unwrap();
        assert_eq!(xbl_req.url, endpoints::XBL_AUTHENTICATE_URL);
        assert_eq!(xbl_req.header("Content-Type"), Some("application/json"));
        let xbl_val: serde_json::Value = serde_json::from_slice(xbl_req.body.as_ref().unwrap()).unwrap();
        assert_eq!(xbl_val["Properties"]["AuthMethod"], "RPS");
        assert_eq!(xbl_val["Properties"]["SiteName"], "user.auth.xboxlive.com");
        assert_eq!(xbl_val["Properties"]["RpsTicket"], "d=ms_access_123");
        assert_eq!(xbl_val["RelyingParty"], "http://auth.xboxlive.com");
        assert_eq!(xbl_val["TokenType"], "JWT");

        let xbl_resp = HttpResponse::from_text(
            200,
            r#"{
                "IssueInstant": "2026-12-06T16:00:00Z",
                "NotAfter": "2026-12-07T16:00:00Z",
                "Token": "xbl_token_abc",
                "DisplayClaims": { "xui": [{ "uhs": "9876543210" }] }
            }"#,
        );
        let xbl = parse_xbl_response(&xbl_resp).unwrap();
        assert_eq!(xbl.token, "xbl_token_abc");
        assert_eq!(xbl.user_hash, "9876543210");

        // 2. XSTS request + response
        let xsts_req = build_xsts_http_request(&xbl.token).unwrap();
        assert_eq!(xsts_req.url, endpoints::XSTS_AUTHORIZE_URL);
        let xsts_val: serde_json::Value = serde_json::from_slice(xsts_req.body.as_ref().unwrap()).unwrap();
        assert_eq!(xsts_val["Properties"]["SandboxId"], "RETAIL");
        assert_eq!(xsts_val["Properties"]["UserTokens"][0], "xbl_token_abc");
        assert_eq!(xsts_val["RelyingParty"], "rp://api.minecraftservices.com/");
        assert_eq!(xsts_val["TokenType"], "JWT");

        let xsts_resp = HttpResponse::from_text(
            200,
            r#"{
                "IssueInstant": "2026-12-06T16:00:01Z",
                "NotAfter": "2026-12-07T04:00:01Z",
                "Token": "xsts_token_def",
                "DisplayClaims": { "xui": [{ "uhs": "9876543210" }] }
            }"#,
        );
        let xsts = parse_xsts_response(&xsts_resp).unwrap();
        assert_eq!(xsts.token, "xsts_token_def");
        assert_eq!(xsts.user_hash, "9876543210");

        // 3. Minecraft Services login_with_xbox
        let mc_req = build_mc_login_http_request(&xsts.user_hash, &xsts.token).unwrap();
        assert_eq!(mc_req.url, endpoints::MC_LOGIN_WITH_XBOX_URL);
        let mc_val: serde_json::Value = serde_json::from_slice(mc_req.body.as_ref().unwrap()).unwrap();
        assert_eq!(mc_val["identityToken"], "XBL3.0 x=9876543210;xsts_token_def");

        let mc_resp = HttpResponse::from_text(
            200,
            r#"{
                "username": "8f2a9c10-1234-4abc-9def-0123456789ab",
                "roles": [],
                "access_token": "eyJhbGciOiJSUzI1NiJ9.mc_jwt_token",
                "token_type": "Bearer",
                "expires_in": 86400
            }"#,
        );
        let mc_login = parse_mc_login_response(&mc_resp).unwrap();
        assert_eq!(mc_login.access_token, "eyJhbGciOiJSUzI1NiJ9.mc_jwt_token");
        assert_eq!(mc_login.expires_in, 86400);

        // 4. Minecraft Services profile (username, dashed + dashless UUID, active skin URL)
        let prof_req = build_mc_profile_http_request(&mc_login.access_token);
        assert_eq!(prof_req.method, HttpMethod::Get);
        assert_eq!(prof_req.url, endpoints::MC_PROFILE_URL);
        assert_eq!(
            prof_req.header("Authorization"),
            Some("Bearer eyJhbGciOiJSUzI1NiJ9.mc_jwt_token")
        );

        let prof_resp = HttpResponse::from_text(
            200,
            r#"{
                "id": "069a79f444e94726a5befca90e38aaf5",
                "name": "Notch",
                "skins": [
                    {
                        "id": "skin-old",
                        "state": "INACTIVE",
                        "url": "http://textures.minecraft.net/texture/old",
                        "variant": "SLIM"
                    },
                    {
                        "id": "skin-active",
                        "state": "ACTIVE",
                        "url": "http://textures.minecraft.net/texture/active_notch",
                        "variant": "CLASSIC"
                    }
                ],
                "capes": [
                    {
                        "id": "cape-1",
                        "state": "ACTIVE",
                        "url": "http://textures.minecraft.net/texture/minecon_cape",
                        "alias": "Minecon 2011"
                    }
                ]
            }"#,
        );
        let profile = parse_mc_profile_response(&prof_resp).unwrap();
        assert_eq!(profile.username, "Notch");
        assert_eq!(profile.uuid_dashless, "069a79f444e94726a5befca90e38aaf5");
        assert_eq!(profile.uuid_dashed, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
        assert_eq!(
            profile.skin_url.as_deref(),
            Some("http://textures.minecraft.net/texture/active_notch")
        );
        assert_eq!(profile.skin_variant.as_deref(), Some("CLASSIC"));
        assert_eq!(
            profile.cape_url.as_deref(),
            Some("http://textures.minecraft.net/texture/minecon_cape")
        );

        // 404 -> NoMinecraftProfile
        let not_owned = HttpResponse::from_text(404, r#"{"path":"/minecraft/profile","errorType":"NOT_FOUND"}"#);
        assert!(matches!(
            parse_mc_profile_response(&not_owned),
            Err(LiveAuthError::NoMinecraftProfile)
        ));
    }

    #[test]
    fn xsts_error_code_mapping_no_xbox_and_child_account() {
        let no_xbox_resp = HttpResponse::from_text(
            401,
            r#"{
                "Identity": "0",
                "XErr": 2148916233,
                "Message": "",
                "Redirect": "https://start.ui.xboxlive.com/CreateAccount"
            }"#,
        );
        match parse_xsts_response(&no_xbox_resp) {
            Err(LiveAuthError::Xsts(rej)) => {
                assert_eq!(rej.code, 2_148_916_233);
                assert_eq!(rej.kind, XstsErrorKind::NoXboxAccount);
                assert!(rej.message.to_lowercase().contains("xbox"));
                assert_eq!(
                    rej.redirect.as_deref(),
                    Some("https://start.ui.xboxlive.com/CreateAccount")
                );
            }
            other => panic!("expected Xsts NoXboxAccount error, got {other:?}"),
        }

        let child_resp = HttpResponse::from_text(
            401,
            r#"{
                "Identity": "0",
                "XErr": 2148916238,
                "Message": "",
                "Redirect": "https://start.ui.xboxlive.com/AddChildToFamily"
            }"#,
        );
        match parse_xsts_response(&child_resp) {
            Err(LiveAuthError::Xsts(rej)) => {
                assert_eq!(rej.code, 2_148_916_238);
                assert_eq!(rej.kind, XstsErrorKind::ChildAccount);
                assert!(rej.message.to_lowercase().contains("child"));
            }
            other => panic!("expected Xsts ChildAccount error, got {other:?}"),
        }

        let region_resp = HttpResponse::from_text(
            401,
            r#"{"Identity":"0","XErr":2148916235,"Message":"","Redirect":""}"#,
        );
        assert!(matches!(
            parse_xsts_response(&region_resp),
            Err(LiveAuthError::Xsts(XstsRejection {
                kind: XstsErrorKind::XboxUnavailableInCountry,
                ..
            }))
        ));

        let adult_resp = HttpResponse::from_text(
            401,
            r#"{"Identity":"0","XErr":2148916236,"Message":"","Redirect":""}"#,
        );
        assert!(matches!(
            parse_xsts_response(&adult_resp),
            Err(LiveAuthError::Xsts(XstsRejection {
                kind: XstsErrorKind::AdultVerificationRequired,
                ..
            }))
        ));
    }

    #[test]
    fn mojang_join_server_payload_uses_mojang_sha1_hex() {
        // Known wiki.vg negative two's-complement SHA-1 vector: "jeb_" + [] + []
        let payload = build_join_server_payload(
            "mc_jwt_secret",
            "069a79f4-44e9-4726-a5be-fca90e38aaf5",
            "jeb_",
            &[],
            &[],
        )
        .unwrap();

        assert_eq!(
            payload.server_id,
            "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"
        );
        assert_eq!(payload.selected_profile, "069a79f444e94726a5befca90e38aaf5");
        assert_eq!(payload.access_token, "mc_jwt_secret");

        // Also test with non-empty server_id + 16-byte shared_secret + DER public key
        let secret = [0x11u8; 16];
        let pubkey = b"MOCK_X509_SPKI_DER_BYTES";
        let expected_hash = mojang_sha1_hex("mc-server", &secret, pubkey);
        let payload2 = build_join_server_payload(
            "tok_2",
            "069A79F4-44E9-4726-A5BE-FCA90E38AAF5",
            "mc-server",
            &secret,
            pubkey,
        )
        .unwrap();
        let req = build_join_server_http_request(&payload2).unwrap();
        assert_eq!(req.method, HttpMethod::Post);
        assert_eq!(req.url, endpoints::MOJANG_SESSION_JOIN_URL);
        assert_eq!(req.header("Content-Type"), Some("application/json"));

        let json: serde_json::Value = serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
        assert_eq!(json["accessToken"], "tok_2");
        assert_eq!(json["selectedProfile"], "069a79f444e94726a5befca90e38aaf5");
        assert_eq!(json["serverId"], expected_hash);

        // Response handling: 204 succeeds, 403 fails
        assert!(parse_join_server_response(&HttpResponse::empty(204)).is_ok());
        assert!(matches!(
            parse_join_server_response(&HttpResponse::from_text(
                403,
                r#"{"error":"ForbiddenOperationException","errorMessage":"Invalid token"}"#
            )),
            Err(LiveAuthError::SessionJoinRejected { status: 403, .. })
        ));
    }

    #[test]
    fn end_to_end_pipeline_and_auto_refresh_with_mock_transport() {
        let mock = MockHttpTransport::new();

        // Queue full XBL -> XSTS -> MC Login -> MC Profile -> SessionServer Join sequence
        mock.push_response(HttpResponse::from_text(
            200,
            r#"{"IssueInstant":"t0","NotAfter":"t1","Token":"xbl_1","DisplayClaims":{"xui":[{"uhs":"uhs_1"}]}}"#,
        ));
        mock.push_response(HttpResponse::from_text(
            200,
            r#"{"IssueInstant":"t0","NotAfter":"t1","Token":"xsts_1","DisplayClaims":{"xui":[{"uhs":"uhs_1"}]}}"#,
        ));
        mock.push_response(HttpResponse::from_text(
            200,
            r#"{"username":"internal","roles":[],"access_token":"mc_tok_1","token_type":"Bearer","expires_in":3600}"#,
        ));
        mock.push_response(HttpResponse::from_text(
            200,
            r#"{"id":"853c80ef3c3749fdaa49938b674adae6","name":"jeb_","skins":[{"id":"s1","state":"ACTIVE","url":"http://textures.minecraft.net/texture/jeb","variant":"CLASSIC"}],"capes":[]}"#,
        ));
        mock.push_response(HttpResponse::empty(204));

        let client = LiveAuthClient::new("test-client-id", &mock);
        let ms_tokens = MicrosoftTokenResponse {
            token_type: "Bearer".to_owned(),
            scope: endpoints::MS_OAUTH_SCOPE.to_owned(),
            expires_in: 3600,
            access_token: "ms_tok_1".to_owned(),
            refresh_token: Some("ms_ref_1".to_owned()),
        };

        let account = client.complete_minecraft_auth_at(&ms_tokens, 1_700_000_000).unwrap();
        assert_eq!(account.username, "jeb_");
        assert_eq!(account.uuid, "853c80ef-3c37-49fd-aa49-938b674adae6");
        assert_eq!(account.access_token, "mc_tok_1");
        assert_eq!(account.refresh_token.as_deref(), Some("ms_ref_1"));
        assert_eq!(account.expires_at_unix, 1_700_003_600);
        assert_eq!(
            account.skin_url.as_deref(),
            Some("http://textures.minecraft.net/texture/jeb")
        );

        let join_sent = client
            .join_server(&account, "Notch", &[], &[])
            .unwrap();
        assert_eq!(join_sent.server_id, "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48");
        assert_eq!(join_sent.selected_profile, "853c80ef3c3749fdaa49938b674adae6");

        let recorded = mock.recorded_requests();
        assert_eq!(recorded.len(), 5);
        assert_eq!(recorded[0].url, endpoints::XBL_AUTHENTICATE_URL);
        assert_eq!(recorded[1].url, endpoints::XSTS_AUTHORIZE_URL);
        assert_eq!(recorded[2].url, endpoints::MC_LOGIN_WITH_XBOX_URL);
        assert_eq!(recorded[3].url, endpoints::MC_PROFILE_URL);
        assert_eq!(recorded[4].url, endpoints::MOJANG_SESSION_JOIN_URL);

        // Now test automatic expiry detection + transparent refresh via AccountStore
        let mut store = AccountStore::new();
        store.upsert_and_select(account).unwrap();

        // Still valid at t = 1_700_001_000 -> makes zero HTTP requests
        let cached = client
            .ensure_valid_active_account_at(&mut store, 1_700_001_000, 300)
            .unwrap();
        assert_eq!(cached.access_token, "mc_tok_1");
        assert_eq!(mock.recorded_requests().len(), 5);

        // Within 300s leeway at t = 1_700_003_400 -> triggers refresh token exchange + pipeline
        mock.push_response(HttpResponse::from_text(
            200,
            r#"{"token_type":"Bearer","scope":"XboxLive.signin offline_access","expires_in":3600,"access_token":"ms_tok_2"}"#,
        ));
        mock.push_response(HttpResponse::from_text(
            200,
            r#"{"IssueInstant":"t2","NotAfter":"t3","Token":"xbl_2","DisplayClaims":{"xui":[{"uhs":"uhs_2"}]}}"#,
        ));
        mock.push_response(HttpResponse::from_text(
            200,
            r#"{"IssueInstant":"t2","NotAfter":"t3","Token":"xsts_2","DisplayClaims":{"xui":[{"uhs":"uhs_2"}]}}"#,
        ));
        mock.push_response(HttpResponse::from_text(
            200,
            r#"{"username":"internal","roles":[],"access_token":"mc_tok_2","token_type":"Bearer","expires_in":86400}"#,
        ));
        mock.push_response(HttpResponse::from_text(
            200,
            r#"{"id":"853c80ef3c3749fdaa49938b674adae6","name":"jeb_","skins":[],"capes":[]}"#,
        ));

        let refreshed = client
            .ensure_valid_active_account_at(&mut store, 1_700_003_400, 300)
            .unwrap();
        assert_eq!(refreshed.access_token, "mc_tok_2");
        // Preserved original refresh token when Microsoft omitted it on refresh
        assert_eq!(refreshed.refresh_token.as_deref(), Some("ms_ref_1"));
        assert_eq!(refreshed.expires_at_unix, 1_700_089_800);
        assert_eq!(store.active_account().unwrap().access_token, "mc_tok_2");
    }

    #[test]
    fn encrypted_account_store_roundtrip_multi_account_switching_and_tamper_detection() {
        let mut store = AccountStore::new();
        let notch = sample_account("Notch", "069a79f444e94726a5befca90e38aaf5", 2_000_000_000);
        let jeb = sample_account("jeb_", "853c80ef-3c37-49fd-aa49-938b674adae6", 1_500_000_000);

        store.upsert_account(notch).unwrap();
        store.upsert_account(jeb).unwrap();
        assert_eq!(store.len(), 2);
        // First inserted account becomes active
        assert_eq!(store.active_account().unwrap().username, "Notch");
        assert_eq!(
            store.active_account().unwrap().uuid,
            "069a79f4-44e9-4726-a5be-fca90e38aaf5"
        );

        // Switch by case-insensitive username
        store.switch_account("JEB_").unwrap();
        assert_eq!(store.active_account().unwrap().username, "jeb_");
        assert!(store.active_account().unwrap().is_expired_at(1_600_000_000, 300));
        assert!(store.active_valid_account_at(1_600_000_000, 300).is_none());

        // Switch by dashless UUID
        store.switch_account("069a79f444e94726a5befca90e38aaf5").unwrap();
        assert_eq!(store.active_account().unwrap().username, "Notch");
        assert!(store.active_valid_account_at(1_600_000_000, 300).is_some());

        // Encrypted disk round-trip
        let tmp_dir = std::env::temp_dir().join(format!(
            "valkyria_auth_test_{}",
            std::process::id()
        ));
        let cache_path = tmp_dir.join(".local").join("auth_cache.json");
        let passphrase = b"super-secret-passphrase-for-test";

        store.save_encrypted(&cache_path, passphrase).unwrap();
        let raw_on_disk = fs::read_to_string(&cache_path).unwrap();

        // Sensitive tokens must NOT appear in plaintext on disk
        assert!(!raw_on_disk.contains("mc_jwt_Notch"));
        assert!(!raw_on_disk.contains("ms_refresh_Notch"));
        assert!(!raw_on_disk.contains("mc_jwt_jeb_"));
        assert!(raw_on_disk.contains("AES-128-CFB8+HMAC-SHA1"));

        // Decrypt with correct key
        let loaded = AccountStore::load_encrypted(&cache_path, passphrase).unwrap();
        assert_eq!(loaded, store);
        assert_eq!(loaded.active_account().unwrap().username, "Notch");

        // Wrong passphrase must fail MAC verification
        assert!(matches!(
            AccountStore::load_encrypted(&cache_path, b"wrong-passphrase"),
            Err(LiveAuthError::CacheCrypto(_))
        ));

        // Tampered ciphertext must fail MAC verification
        let mut tampered: serde_json::Value = serde_json::from_str(&raw_on_disk).unwrap();
        let orig_ct = tampered["ciphertext_b64"].as_str().unwrap().to_owned();
        let mut flipped = base64_decode(&orig_ct).unwrap();
        flipped[0] ^= 0xFF;
        tampered["ciphertext_b64"] = serde_json::Value::String(base64_encode(&flipped));
        let tampered_str = serde_json::to_string(&tampered).unwrap();
        assert!(matches!(
            AccountStore::from_encrypted_json(&tampered_str, passphrase),
            Err(LiveAuthError::CacheCrypto(_))
        ));

        // Removing active account automatically falls back to remaining account
        let mut mutable_loaded = loaded;
        let removed = mutable_loaded.remove_account("Notch").unwrap();
        assert_eq!(removed.username, "Notch");
        assert_eq!(mutable_loaded.len(), 1);
        assert_eq!(mutable_loaded.active_account().unwrap().username, "jeb_");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn hmac_sha1_rfc2202_test_vectors() {
        // RFC 2202 Test Case 1: key = 0x0b * 20, data = "Hi There"
        let mac1 = hmac_sha1(&[0x0b; 20], &[b"Hi There"]);
        assert_eq!(hex_encode(&mac1), "b617318655057264e28bc0b6fb378c8ef146be00");

        // RFC 2202 Test Case 2: key = "Jefe", data = "what do ya want for nothing?"
        let mac2 = hmac_sha1(b"Jefe", &[b"what do ya want for nothing?"]);
        assert_eq!(hex_encode(&mac2), "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79");
    }

    #[test]
    fn base64_rfc4648_test_vectors() {
        for (plain, b64) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(plain.as_bytes()), b64);
            assert_eq!(base64_decode(b64).unwrap(), plain.as_bytes());
        }
    }

    #[test]
    fn pkce_s256_matches_rfc7636_and_builds_authorize_url() {
        // RFC 7636 Appendix B test vector:
        let pkce = PkceChallenge::from_verifier_and_state(
            "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
            "csrf-state-123",
        );
        assert_eq!(pkce.challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");

        let url = pkce.build_azure_authorize_url("my-app-id", "http://127.0.0.1:43210/callback", None);
        assert!(url.starts_with(endpoints::MS_AUTHORIZE_URL));
        assert!(url.contains("client_id=my-app-id"));
        assert!(url.contains("code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("state=csrf-state-123"));
    }

    #[test]
    fn live_connect_flow_uses_live_endpoints_and_t_prefix_with_d_fallback() {
        let transport = MockHttpTransport::new();
        for resp in [
            // 1. Live device code start
            HttpResponse::from_text(
                200,
                r#"{"user_code":"ABCD1234","device_code":"dev-live-1","verification_uri":"https://www.microsoft.com/link","expires_in":900,"interval":5}"#,
            ),
            // 2. Poll pending -> Authorized
            HttpResponse::from_text(400, r#"{"error":"authorization_pending"}"#),
            HttpResponse::from_text(
                200,
                r#"{"token_type":"bearer","scope":"service::user.auth.xboxlive.com::MBI_SSL","expires_in":86400,"access_token":"EwB_live_tok","refresh_token":"M.C_live_ref"}"#,
            ),
            // 3. XBL rejects `t=` with 400 -> auto-fallback to `d=` succeeds
            HttpResponse::from_text(400, "bad ticket prefix"),
            HttpResponse::from_text(
                200,
                r#"{"IssueInstant":"2026-01-01T00:00:00Z","NotAfter":"2026-01-02T00:00:00Z","Token":"xbl-tok","DisplayClaims":{"xui":[{"uhs":"uhs-live"}]}}"#,
            ),
            // 4. XSTS
            HttpResponse::from_text(
                200,
                r#"{"IssueInstant":"2026-01-01T00:00:00Z","NotAfter":"2026-01-02T00:00:00Z","Token":"xsts-tok","DisplayClaims":{"xui":[{"uhs":"uhs-live"}]}}"#,
            ),
            // 5. MC Xbox login
            HttpResponse::from_text(
                200,
                r#"{"username":"x","access_token":"mc-jwt-live","token_type":"Bearer","expires_in":86400}"#,
            ),
            // 6. MC profile
            HttpResponse::from_text(
                200,
                r#"{"id":"069a79f444e94726a5befca90e38aaf5","name":"Notch","skins":[],"capes":[]}"#,
            ),
        ] {
            transport.push_response(resp);
        }

        let client = LiveAuthClient::live_connect(transport);
        let dc = client.start_device_code_flow().unwrap();
        assert_eq!(dc.user_code, "ABCD1234");
        assert_eq!(dc.verification_uri, "https://www.microsoft.com/link");
        assert!(matches!(
            client.poll_device_token_once(&dc.device_code).unwrap(),
            DeviceTokenPollOutcome::Pending
        ));
        let tokens = match client.poll_device_token_once(&dc.device_code).unwrap() {
            DeviceTokenPollOutcome::Authorized(t) => t,
            other => panic!("expected Authorized, got {other:?}"),
        };
        let acct = client.complete_minecraft_auth_at(&tokens, 1_700_000_000).unwrap();
        assert_eq!(acct.username, "Notch");
        assert_eq!(acct.provider, AuthFlowProvider::LiveConnect);

        let reqs = client.transport().recorded_requests();
        assert_eq!(reqs[0].url, endpoints::LIVE_DEVICE_CODE_URL);
        assert!(reqs[0].body_str().unwrap().contains("response_type=device_code"));
        assert_eq!(reqs[1].url, endpoints::LIVE_TOKEN_URL);
        assert!(reqs[3].body_str().unwrap().contains("\"RpsTicket\":\"t=EwB_live_tok\""));
        assert!(reqs[4].body_str().unwrap().contains("\"RpsTicket\":\"d=EwB_live_tok\""));
    }
}

//! HIL1 profile import/export and the URL-safe encoding also used for reticles.
use super::{OverlayProfile, OverlayRuntime};

impl OverlayRuntime {
    /// Encodes the active profile as a 1-click Discord/YouTube share code (`HIL1:...`).
    pub fn export_active_profile_share_code(&self) -> Result<String, String> {
        let json = serde_json::to_vec(self.store.profile()).map_err(|e| e.to_string())?;
        Ok(format!("HIL1:{}", encode_base64url(&json)))
    }

    /// Decodes a `HIL1:...` share code and imports it into the active profile.
    pub fn import_profile_share_code(&mut self, raw: &str, now_secs: f64) -> Result<(), String> {
        let trimmed = raw.trim();
        let payload = trimmed.strip_prefix("HIL1:").ok_or_else(|| "Share code must start with HIL1:".to_owned())?;
        if payload.len() > 256 * 1024 {
            return Err("Share code is too large".to_owned());
        }
        let bytes = decode_base64url(payload)?;
        let mut profile: OverlayProfile =
            serde_json::from_slice(&bytes).map_err(|e| format!("Invalid profile JSON: {e}"))?;
        profile.ensure_all_mods();
        profile.library = self.library().clone();
        *self.store.profile_mut() = profile;
        self.mark_changed(now_secs);
        Ok(())
    }
}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn encode_base64url(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 4).div_ceil(3));
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((n >> 18) & 63) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

pub fn decode_base64url(input: &str) -> Result<Vec<u8>, String> {
    let mut vals = Vec::with_capacity(input.len());
    for b in input.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return Err("Invalid character in share code".to_owned()),
        };
        vals.push(v as u32);
    }
    let mut out = Vec::with_capacity((vals.len() * 3) / 4);
    for chunk in vals.chunks(4) {
        if chunk.len() < 2 {
            return Err("Truncated share code".to_owned());
        }
        let n = (chunk[0] << 18)
            | (chunk[1] << 12)
            | (if chunk.len() > 2 { chunk[2] << 6 } else { 0 })
            | (if chunk.len() > 3 { chunk[3] } else { 0 });
        out.push(((n >> 16) & 0xff) as u8);
        if chunk.len() > 2 {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if chunk.len() > 3 {
            out.push((n & 0xff) as u8);
        }
    }
    Ok(out)
}

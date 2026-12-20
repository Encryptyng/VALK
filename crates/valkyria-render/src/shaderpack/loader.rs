//! Virtual filesystem loader for `.zip` and unpacked directory OptiFine / Iris shaderpacks,
//! plus parsers for `shaders.properties`, `block.properties`, `entity.properties`, `en_US.lang`,
//! and `<pack>.txt` option overrides.

use super::{ColortexFormat, ShaderProfile, block_class};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Parsed properties from `shaders/shaders.properties`.
#[derive(Clone, Debug, Default)]
pub struct ShadersProperties {
    pub profiles: Vec<(String, Vec<(String, String)>)>,
    pub program_enabled: HashMap<String, String>,
    pub colortex_scale: [Option<(f32, f32)>; super::MAX_COLORTEX],
    pub colortex_format: [Option<ColortexFormat>; super::MAX_COLORTEX],
    pub colortex_clear: [Option<bool>; super::MAX_COLORTEX],
    pub colortex_clear_color: [Option<[f32; 4]>; super::MAX_COLORTEX],
    pub program_scale: HashMap<String, (f32, f32)>,
    pub program_alpha_test: HashMap<String, f32>,
    pub program_blend_off: HashMap<String, u16>,
    pub shadow_enabled: Option<bool>,
    pub shadow_entities: Option<bool>,
    pub render_clouds: Option<bool>,
    pub render_sun: Option<bool>,
    pub render_moon: Option<bool>,
    pub shadow_map_resolution: Option<u32>,
    pub shadow_distance: Option<f32>,
    pub shadow_hw_filtering: Option<bool>,
    pub ambient_occlusion_level: Option<f32>,
    pub separate_ao: Option<bool>,
    pub old_lighting: Option<bool>,
    pub sun_path_rotation: Option<f32>,
    pub custom_noisetex_path: Option<String>,
    /// Stage-scoped custom textures (`texture.<stage>.<colortexN|gauxN>=<path>`):
    /// `(stage_group, colortex_idx, relative_path)` where `stage_group` is
    /// `0=shadow, 1=gbuffers, 2=deferred, 3=composite, 4=final`.
    pub stage_custom_textures: Vec<(u8, usize, String)>,
}

fn colortex_prop_index(buf_name: &str) -> Option<usize> {
    match buf_name.trim() {
        "gcolor" => Some(0),
        "gdepth" => Some(1),
        "gnormal" => Some(2),
        "composite" => Some(3),
        "gaux1" => Some(4),
        "gaux2" => Some(5),
        "gaux3" => Some(6),
        "gaux4" => Some(7),
        other => other
            .strip_prefix("colortex")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&i| i < super::MAX_COLORTEX),
    }
}

fn resolve_prop_f32(tok: &str, option_values: &HashMap<String, String>) -> Option<f32> {
    let t = tok.trim();
    let resolved = option_values.get(t).map(String::as_str).unwrap_or(t);
    resolved.trim_end_matches(['f', 'F']).parse::<f32>().ok()
}

/// In-memory virtual filesystem of a shaderpack's `shaders/` tree (normalized lowercase forward-slash keys).
pub struct VirtualShaderFs {
    files: HashMap<String, Vec<u8>>,
    ordered_paths: Vec<String>,
    content_hash: u64,
}

impl VirtualShaderFs {
    /// Opens a `.zip` shaderpack archive or unpacked shaderpack directory into memory.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut raw_entries: Vec<(String, Vec<u8>)> = Vec::new();
        if path.is_file() {
            let file = std::fs::File::open(path)
                .map_err(|e| format!("open shaderpack zip '{}': {e}", path.display()))?;
            let mut archive = zip::ZipArchive::new(file)
                .map_err(|e| format!("read shaderpack zip '{}': {e}", path.display()))?;
            for i in 0..archive.len() {
                let mut zf = archive
                    .by_index(i)
                    .map_err(|e| format!("zip entry {i}: {e}"))?;
                if zf.is_dir() {
                    continue;
                }
                let name = zf.name().map_err(|e| format!("zip entry {i} name: {e}"))?.replace('\\', "/");
                let mut buf = Vec::with_capacity(zf.size().min(16 * 1024 * 1024) as usize);
                zf.read_to_end(&mut buf)
                    .map_err(|e| format!("read zip entry '{name}': {e}"))?;
                raw_entries.push((name, buf));
            }
        } else if path.is_dir() {
            collect_dir_recursive(path, path, &mut raw_entries)?;
        } else {
            return Err(format!("shaderpack path '{}' does not exist", path.display()));
        }

        // Normalize root prefix: real OptiFine .zip downloads frequently wrap `shaders/` inside
        // a single top-level folder (e.g. `BSL_v8.2/shaders/gbuffers_terrain.vsh`).
        let mut files: HashMap<String, Vec<u8>> = HashMap::new();
        let mut ordered_paths: Vec<String> = Vec::new();
        for (raw_name, bytes) in raw_entries {
            let trimmed = raw_name.trim_start_matches('/');
            let lower = trimmed.to_ascii_lowercase();
            let rel = if let Some(rest) = lower.strip_prefix("shaders/") {
                rest.to_string()
            } else if let Some(pos) = lower.find("/shaders/") {
                lower[pos + "/shaders/".len()..].to_string()
            } else {
                continue;
            };
            if rel.is_empty() {
                continue;
            }
            if !files.contains_key(&rel) {
                ordered_paths.push(rel.clone());
            }
            files.insert(rel, bytes);
        }
        ordered_paths.sort();

        // Compute deterministic FNV-1a content hash for SPIR-V disk caching.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for p in &ordered_paths {
            for &b in p.as_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            if let Some(data) = files.get(p) {
                h ^= data.len() as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
                for &b in data {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }

        if files.is_empty() {
            return Err(format!(
                "shaderpack '{}' contains no shaders/ files",
                path.display()
            ));
        }
        Ok(Self {
            files,
            ordered_paths,
            content_hash: h,
        })
    }

    /// Returns the deterministic FNV-1a content hash of all `shaders/` files in this pack.
    pub fn content_hash(&self) -> u64 {
        self.content_hash
    }

    /// Lists all normalized paths relative to `shaders/`.
    pub fn paths(&self) -> &[String] {
        &self.ordered_paths
    }

    /// Reads raw bytes for a path relative to `shaders/` (case-insensitive).
    pub fn read_bytes(&self, rel: &str) -> Option<&[u8]> {
        let key = normalize_rel_path(rel);
        self.files.get(&key).map(|v| v.as_slice())
    }

    /// Reads a UTF-8 (lossy) text file relative to `shaders/`.
    pub fn read_text(&self, rel: &str) -> Option<String> {
        self.read_bytes(rel)
            .map(|b| String::from_utf8_lossy(b).into_owned())
    }

    /// Reads a dimension-aware text file (`world0/`, `world-1/`, `world1/`, then root fallback).
    pub fn read_dim_text(&self, dimension: i8, rel: &str) -> Option<String> {
        let dim_prefix = match dimension {
            -1 => "world-1",
            1 => "world1",
            _ => "world0",
        };
        let dim_path = format!("{dim_prefix}/{}", rel.trim_start_matches('/'));
        self.read_text(&dim_path).or_else(|| self.read_text(rel))
    }

    /// Reads a matching `(vsh, fsh)` pair for `stem` (e.g. `"gbuffers_terrain"`).
    pub fn read_program_pair(&self, dimension: i8, stem: &str) -> Option<(String, String)> {
        let vsh = self.read_dim_text(dimension, &format!("{stem}.vsh"))?;
        let fsh = self.read_dim_text(dimension, &format!("{stem}.fsh"))?;
        Some((vsh, fsh))
    }
}

fn collect_dir_recursive(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    let rd = std::fs::read_dir(dir)
        .map_err(|e| format!("read shaderpack dir '{}': {e}", dir.display()))?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_dir_recursive(root, &p, out)?;
        } else if p.is_file() {
            let rel = p
                .strip_prefix(root)
                .unwrap_or(&p)
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = std::fs::read(&p)
                .map_err(|e| format!("read shader file '{}': {e}", p.display()))?;
            out.push((rel, bytes));
        }
    }
    Ok(())
}

/// Normalizes a relative `shaders/` path (resolving `.` and `..`, lowercasing, stripping leading `/`).
pub fn normalize_rel_path(raw: &str) -> String {
    let replaced = raw.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in replaced.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/").to_ascii_lowercase()
}

/// Joins logical properties continuation lines (`\` at end of line) and strips `#` comments.
fn logical_property_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for raw in text.lines() {
        let trimmed = raw.trim();
        if cur.is_empty() && (trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//")) {
            continue;
        }
        if let Some(stripped) = trimmed.strip_suffix('\\') {
            cur.push_str(stripped.trim_end());
            cur.push(' ');
        } else {
            cur.push_str(trimmed);
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Parses `shaders/shaders.properties` with empty option overrides (default/standalone view).
pub fn parse_shaders_properties(vfs: &VirtualShaderFs) -> ShadersProperties {
    parse_shaders_properties_with_options(vfs, &HashMap::new())
}

/// Parses `shaders/shaders.properties` while evaluating `#if`/`#ifdef`/`#elif`/`#else`/`#endif`
/// blocks against active shader option values and built-in defines.
pub(super) fn parse_shaders_properties_with_options(
    vfs: &VirtualShaderFs,
    option_values: &HashMap<String, String>,
) -> ShadersProperties {
    let mut props = ShadersProperties::default();
    let Some(text) = vfs.read_text("shaders.properties") else {
        return props;
    };
    let filtered = super::preprocess::filter_properties_conditionals(&text, option_values);
    let mut raw_profiles: Vec<(String, Vec<String>)> = Vec::new();
    for line in logical_property_lines(&filtered) {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if let Some(pname) = key.strip_prefix("profile.") {
            raw_profiles.push((
                pname.to_string(),
                val.split_whitespace().map(|s| s.to_string()).collect(),
            ));
        } else if let Some(rest) = key.strip_prefix("program.")
            && let Some(stem) = rest.strip_suffix(".enabled")
        {
            props
                .program_enabled
                .insert(stem.trim().to_ascii_lowercase(), val.to_string());
        } else if let Some(buf_name) = key
            .strip_prefix("size.buffer.")
            .or_else(|| key.strip_prefix("scale."))
        {
            let mut toks = val.split_whitespace();
            if let Some(sx) = toks.next()
                && let Some(fx) = resolve_prop_f32(sx, option_values)
            {
                let fy = toks
                    .next()
                    .and_then(|sy| resolve_prop_f32(sy, option_values))
                    .unwrap_or(fx);
                let clamped = (fx.clamp(0.125, 1.0), fy.clamp(0.125, 1.0));
                if let Some(idx) = colortex_prop_index(buf_name) {
                    props.colortex_scale[idx] = Some(clamped);
                } else if key.starts_with("scale.") {
                    props
                        .program_scale
                        .insert(buf_name.trim().to_ascii_lowercase(), clamped);
                }
            }
        } else if let Some(stem) = key.strip_prefix("alphaTest.") {
            let vlow = val.trim().to_ascii_lowercase();
            let parsed = if vlow == "off" || vlow == "false" || vlow == "always" {
                Some(0.0f32)
            } else {
                val.split_whitespace()
                    .filter_map(|t| resolve_prop_f32(t, option_values))
                    .next()
            };
            if let Some(th) = parsed {
                props
                    .program_alpha_test
                    .insert(stem.trim().to_ascii_lowercase(), th.clamp(0.0, 1.0));
            }
        } else if let Some(rest) = key.strip_prefix("blend.")
            && let Some((stem, buf_name)) = rest.split_once('.')
            && let Some(idx) = colortex_prop_index(buf_name)
        {
            if val.trim().eq_ignore_ascii_case("off") {
                *props
                    .program_blend_off
                    .entry(stem.trim().to_ascii_lowercase())
                    .or_insert(0) |= 1u16 << idx;
            }
        } else if let Some(buf_name) = key.strip_prefix("format.")
            && let Some(idx) = colortex_prop_index(buf_name)
        {
            props.colortex_format[idx] = Some(ColortexFormat::from_optifine_name(val));
        } else if let Some(buf_name) = key.strip_prefix("clear.")
            && let Some(idx) = colortex_prop_index(buf_name)
        {
            props.colortex_clear[idx] = Some(val.eq_ignore_ascii_case("true"));
        } else if let Some((buf_name, prop_field)) = key.split_once('.')
            && let Some(idx) = colortex_prop_index(buf_name)
        {
            if prop_field.eq_ignore_ascii_case("format") {
                props.colortex_format[idx] = Some(ColortexFormat::from_optifine_name(val));
            } else if prop_field.eq_ignore_ascii_case("clear") {
                props.colortex_clear[idx] = Some(val.eq_ignore_ascii_case("true"));
            } else if prop_field.eq_ignore_ascii_case("clearColor") {
                let nums: Vec<f32> = val
                    .split(|c: char| c.is_ascii_whitespace() || c == ',')
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.trim_end_matches(['f', 'F']).parse::<f32>().ok())
                    .collect();
                match nums.as_slice() {
                    [a] => props.colortex_clear_color[idx] = Some([*a, *a, *a, *a]),
                    [r, g, b] => props.colortex_clear_color[idx] = Some([*r, *g, *b, 1.0]),
                    [r, g, b, a, ..] => props.colortex_clear_color[idx] = Some([*r, *g, *b, *a]),
                    _ => {}
                }
            }
        } else if key.eq_ignore_ascii_case("shadow.enabled")
            || key.eq_ignore_ascii_case("shadowMapEnabled")
        {
            props.shadow_enabled = Some(val.eq_ignore_ascii_case("true"));
        } else if key.eq_ignore_ascii_case("shadowEntities") {
            props.shadow_entities =
                Some(!val.eq_ignore_ascii_case("false") && !val.eq_ignore_ascii_case("off"));
        } else if key.eq_ignore_ascii_case("clouds") {
            props.render_clouds =
                Some(!val.eq_ignore_ascii_case("off") && !val.eq_ignore_ascii_case("false"));
        } else if key.eq_ignore_ascii_case("sun") {
            props.render_sun =
                Some(!val.eq_ignore_ascii_case("false") && !val.eq_ignore_ascii_case("off"));
        } else if key.eq_ignore_ascii_case("moon") {
            props.render_moon =
                Some(!val.eq_ignore_ascii_case("false") && !val.eq_ignore_ascii_case("off"));
        } else if key.eq_ignore_ascii_case("shadowMapResolution") {
            if let Ok(r) = val.parse::<u32>() {
                props.shadow_map_resolution = Some(r.clamp(256, 4096));
            }
        } else if key.eq_ignore_ascii_case("shadowDistance") {
            if let Ok(d) = val.trim_end_matches(['f', 'F']).parse::<f32>() {
                props.shadow_distance = Some(d.clamp(16.0, 512.0));
            }
        } else if key.eq_ignore_ascii_case("shadowHardwareFiltering")
            || key.eq_ignore_ascii_case("shadowHardwareFiltering0")
            || key.eq_ignore_ascii_case("shadowHardwareFiltering1")
        {
            props.shadow_hw_filtering = Some(val.eq_ignore_ascii_case("true"));
        } else if key.eq_ignore_ascii_case("ambientOcclusionLevel") {
            if let Ok(ao) = val.trim_end_matches(['f', 'F']).parse::<f32>() {
                props.ambient_occlusion_level = Some(ao.clamp(0.0, 1.0));
            }
        } else if key.eq_ignore_ascii_case("separateAo") {
            props.separate_ao = Some(val.eq_ignore_ascii_case("true"));
        } else if key.eq_ignore_ascii_case("oldLighting") {
            props.old_lighting = Some(val.eq_ignore_ascii_case("true"));
        } else if key.eq_ignore_ascii_case("sunPathRotation") {
            if let Ok(deg) = val.parse::<f32>() {
                props.sun_path_rotation = Some(deg);
            }
        } else if key.starts_with("texture.noise")
            || (key.starts_with("texture.") && key.contains("noisetex"))
        {
            props.custom_noisetex_path = Some(val.to_string());
        } else if let Some(rest) = key.strip_prefix("texture.")
            && let Some((stage_name, buf_name)) = rest.split_once('.')
            && let Some(ct_idx) = colortex_prop_index(buf_name)
        {
            let stage_group = match stage_name.trim().to_ascii_lowercase().as_str() {
                "shadow" | "shadowcomp" => Some(0u8),
                "gbuffers" => Some(1u8),
                "deferred" => Some(2u8),
                "composite" => Some(3u8),
                "final" => Some(4u8),
                _ => None,
            };
            if let Some(sg) = stage_group
                && !val.is_empty()
            {
                props
                    .stage_custom_textures
                    .retain(|&(g, c, _)| !(g == sg && c == ct_idx));
                props
                    .stage_custom_textures
                    .push((sg, ct_idx, val.to_string()));
            }
        }
    }

    // Resolve OptiFine profile inheritance (`profile.HIGH=profile.MEDIUM SHADOW_RES=2048`)
    let raw_map: HashMap<&str, &[String]> = raw_profiles
        .iter()
        .map(|(n, toks)| (n.as_str(), toks.as_slice()))
        .collect();
    fn expand_profile_tokens(
        toks: &[String],
        raw_map: &HashMap<&str, &[String]>,
        out: &mut Vec<(String, String)>,
        depth: usize,
    ) {
        if depth > 8 {
            return;
        }
        for tok in toks {
            if let Some(base_name) = tok.strip_prefix("profile.") {
                if let Some(&base_toks) = raw_map.get(base_name) {
                    expand_profile_tokens(base_toks, raw_map, out, depth + 1);
                }
            } else if let Some(stripped) = tok.strip_prefix('!') {
                out.retain(|(k, _)| k != stripped);
                out.push((stripped.to_string(), "false".to_string()));
            } else if let Some((ok, ov)) = tok.split_once('=') {
                out.retain(|(k, _)| k != ok);
                out.push((ok.to_string(), ov.to_string()));
            } else {
                out.retain(|(k, _)| k != tok);
                out.push((tok.to_string(), "true".to_string()));
            }
        }
    }
    for (pname, toks) in &raw_profiles {
        let mut overrides = Vec::new();
        expand_profile_tokens(toks, &raw_map, &mut overrides, 0);
        props.profiles.push((pname.clone(), overrides));
    }
    props
}

/// Parses `shaders/block.properties` into our 32-entry semantic `mc_Entity.x` lookup table.
pub fn parse_block_properties(vfs: &VirtualShaderFs) -> [i32; 32] {
    let mut table = block_class::VANILLA_DEFAULT_IDS;
    let Some(text) = vfs.read_text("block.properties") else {
        return table;
    };
    let mut assigned = [false; 32];
    for line in logical_property_lines(&text) {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let Some(id_str) = k.trim().strip_prefix("block.") else {
            continue;
        };
        let Ok(block_mc_id) = id_str.trim().parse::<i32>() else {
            continue;
        };
        for raw_tok in v.split_whitespace() {
            // Strip `minecraft:` namespace and `[state=val]` or `:meta` suffixes
            let clean = raw_tok
                .strip_prefix("minecraft:")
                .unwrap_or(raw_tok)
                .split([':', '['])
                .next()
                .unwrap_or("");
            if clean.is_empty() {
                continue;
            }
            // Support legacy 1.8.9 numeric block IDs (`block.10008=8 9`, `block.10018=18:0 161`)!
            if let Ok(num_id) = clean.parse::<u16>() {
                let cls_idx = block_class::from_block_id(num_id) as usize;
                if cls_idx > 0 && !assigned[cls_idx] {
                    table[cls_idx] = block_mc_id;
                    assigned[cls_idx] = true;
                }
                continue;
            }
            for (cls_idx, names) in block_class::CLASS_NAMES.iter().enumerate() {
                if !assigned[cls_idx] && names.iter().any(|&n| n.eq_ignore_ascii_case(clean)) {
                    table[cls_idx] = block_mc_id;
                    assigned[cls_idx] = true;
                }
            }
        }
    }
    table
}

/// Parses `shaders/entity.properties` into a `name -> entityId` lookup map.
pub fn parse_entity_properties(vfs: &VirtualShaderFs) -> HashMap<String, i32> {
    let mut map = HashMap::new();
    let Some(text) = vfs.read_text("entity.properties") else {
        return map;
    };
    for line in logical_property_lines(&text) {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let Some(id_str) = k.trim().strip_prefix("entity.") else {
            continue;
        };
        let Ok(eid) = id_str.trim().parse::<i32>() else {
            continue;
        };
        for tok in v.split_whitespace() {
            let clean = tok
                .strip_prefix("minecraft:")
                .unwrap_or(tok)
                .to_ascii_lowercase();
            map.insert(clean, eid);
        }
    }
    map
}

/// Parses `shaders/lang/en_US.lang` (`key=Display Label`).
pub fn parse_lang_file(vfs: &VirtualShaderFs) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(text) = vfs
        .read_text("lang/en_us.lang")
        .or_else(|| vfs.read_text("lang/en_gb.lang"))
    else {
        return map;
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

/// Builds user-facing [`ShaderProfile`] list from parsed `shaders.properties` + `en_US.lang`.
pub fn build_profiles(
    props: &ShadersProperties,
    lang: &HashMap<String, String>,
) -> Vec<ShaderProfile> {
    props
        .profiles
        .iter()
        .map(|(name, overrides)| {
            let display_name = lang
                .get(&format!("profile.{name}"))
                .cloned()
                .unwrap_or_else(|| name.clone());
            ShaderProfile {
                name: name.clone(),
                display_name,
                overrides: overrides.clone(),
            }
        })
        .collect()
}

/// Attempts to decode an optional custom `noisetex` PNG from the pack.
pub fn load_custom_noisetex(
    vfs: &VirtualShaderFs,
    props: &ShadersProperties,
) -> Option<(u32, u32, Vec<u8>)> {
    let candidates: Vec<String> = if let Some(ref p) = props.custom_noisetex_path {
        vec![p.clone(), "noisetex.png".to_string()]
    } else {
        vec![
            "noisetex.png".to_string(),
            "textures/noisetex.png".to_string(),
            "noise.png".to_string(),
        ]
    };
    for cand in candidates {
        if let Some(bytes) = vfs.read_bytes(&cand)
            && let Ok(img) = image::load_from_memory(bytes)
        {
            let rgba = img.to_rgba8();
            return Some((rgba.width(), rgba.height(), rgba.into_raw()));
        }
    }
    None
}

/// Decodes stage-scoped custom PNG textures (`texture.<stage>.<colortexN>=<path>`, e.g.
/// Complementary's `lib/textures/cloud-water.png`) into RGBA8 buffers, caching shared paths.
pub(super) fn load_stage_custom_textures(
    vfs: &VirtualShaderFs,
    props: &ShadersProperties,
) -> Vec<(u8, usize, u32, u32, Vec<u8>)> {
    if props.stage_custom_textures.is_empty() {
        return Vec::new();
    }
    let mut decoded_cache: HashMap<String, Option<(u32, u32, Vec<u8>)>> = HashMap::new();
    let mut out = Vec::with_capacity(props.stage_custom_textures.len());
    for (stage_group, ct_idx, raw_path) in &props.stage_custom_textures {
        let norm = normalize_rel_path(raw_path);
        let decoded = decoded_cache.entry(norm).or_insert_with(|| {
            let bytes = vfs.read_bytes(raw_path)?;
            let img = image::load_from_memory(bytes).ok()?;
            let rgba = img.to_rgba8();
            Some((rgba.width(), rgba.height(), rgba.into_raw()))
        });
        if let Some((w, h, rgba)) = decoded {
            out.push((*stage_group, *ct_idx, *w, *h, rgba.clone()));
        }
    }
    out
}

/// Computes the standard OptiFine/Iris option override file path (`<pack>.txt`).
pub fn override_txt_path(pack_path: &Path) -> PathBuf {
    let mut os = pack_path.as_os_str().to_os_string();
    os.push(".txt");
    PathBuf::from(os)
}

/// Loads persisted `<pack>.txt` option overrides (if present).
pub fn load_override_txt(pack_path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let txt_path = override_txt_path(pack_path);
    let Ok(content) = std::fs::read_to_string(&txt_path) else {
        return map;
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

/// Saves option overrides to `<pack>.txt` in standard OptiFine/Iris format.
pub fn save_override_txt(
    pack_path: &Path,
    overrides: &HashMap<String, String>,
) -> Result<(), String> {
    let txt_path = override_txt_path(pack_path);
    if overrides.is_empty() {
        if let Err(error) = std::fs::remove_file(&txt_path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(format!("clear shader options '{}': {error}", txt_path.display()));
        }
        return Ok(());
    }
    let mut pairs: Vec<(&String, &String)> = overrides.iter().collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = String::from("# Project Valkyria OptiFine/Iris Shaderpack Options\n");
    for (k, v) in pairs {
        out.push_str(k);
        out.push('=');
        out.push_str(v);
        out.push('\n');
    }
    valkyria_core::storage::atomic_write(&txt_path, out.as_bytes())
        .map_err(|e| format!("write shader options '{}': {e}", txt_path.display()))
}

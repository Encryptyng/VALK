//! Load local 360° panoramas outside the render loop. Profiles keep a filename, never a path.
use valkyria_assets::RgbaTexture;
use valkyria_ui::{
    customization::SkyAction,
    overlay_state::{ModId, OverlayRuntime},
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

type SkyResult = Result<(String, Arc<RgbaTexture>), String>;
#[derive(Default)]
pub(super) struct Panorama {
    pub texture: Option<Arc<RgbaTexture>>,
    pub enabled: bool,
    pub thumbnail: Option<(u64,u32,u32,Vec<u8>)>,
    pub celestial: bool,
    pub hide_clouds: bool,
    pub angle: f32,
    pub brightness: f32,
    selected: Option<String>,
    pending: Option<mpsc::Receiver<SkyResult>>,
}

// Keep the Windows picker, folder cycling and the decoder on the same allowlist.
const FORMATS: &[(&str, image::ImageFormat)] = &[
    ("png", image::ImageFormat::Png),
    ("jpg", image::ImageFormat::Jpeg),
    ("jpeg", image::ImageFormat::Jpeg),
    ("jfif", image::ImageFormat::Jpeg),
    ("webp", image::ImageFormat::WebP),
    ("bmp", image::ImageFormat::Bmp),
    ("gif", image::ImageFormat::Gif),
    ("tga", image::ImageFormat::Tga),
];

fn format_for(path: &Path) -> Option<image::ImageFormat> {
    let ext = path.extension()?.to_str()?;
    FORMATS.iter().find(|(name, _)| ext.eq_ignore_ascii_case(name)).map(|(_, f)| *f)
}

fn valid(name: &str) -> bool {
    !name.contains(['/', '\\', ':', '\0']) && format_for(Path::new(name)).is_some()
}

fn read(path: &Path) -> Result<Arc<RgbaTexture>, String> {
    let bad = || "Invalid image or larger than 8192 x 4096.".to_owned();
    let format = format_for(path).ok_or("Unsupported panorama format.")?;
    let mut reader = image::ImageReader::open(path).map_err(|_| "Cannot open panorama.")?;
    reader.set_format(format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits.clone());
    use image::ImageDecoder;
    let mut decoder = reader.into_decoder().map_err(|_| bad())?;
    // Account for the decoded buffer just as ImageReader::decode does.
    limits.reserve(decoder.total_bytes()).map_err(|_| bad())?;
    decoder.set_limits(limits).map_err(|_| bad())?;
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut image = image::DynamicImage::from_decoder(decoder).map_err(|_| bad())?;
    image.apply_orientation(orientation);
    let pixels = if image.width() > 4096 || image.height() > 2048 {
        image.thumbnail(4096, 2048).to_rgba8()
    } else {
        image.into_rgba8()
    };
    Ok(Arc::new(RgbaTexture {
        width: pixels.width(),
        height: pixels.height(),
        rgba: pixels.into_raw(),
    }))
}

fn twilight() -> Arc<RgbaTexture> {
    let (width, height) = (2048, 1024);
    let mut rgba = Vec::with_capacity(width * height * 4);
    let mut seed = 0x5ca1abu32;
    for y in 0..height {
        let v = y as f32 / height as f32;
        for x in 0..width {
            let a = x as f32 / width as f32 * std::f32::consts::TAU;
            let glow = (a - 2.8).cos().max(0.).powi(8);
            let band = (1. - (v - 0.51).abs() * 3.).max(0.).powi(2);
            let cloud = (0.5 + 0.25 * (a * 6. + v * 53.).cos() + 0.25 * (a * 17. - v * 98.).sin()).powi(3) * band;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let star = if seed % 1307 == 0 && v < 0.44 {
                (1. - v * 2.) * 210.
            } else {
                0.
            };
            let dust = (seed >> 30) as f32 * 0.5;
            let color = [
                14. + band * (137. + 147. * glow) - cloud * 62.,
                12. + band * (75. + 97. * glow) - cloud * 28.,
                42. + band * (146. - 23. * glow) - cloud * 13.,
            ];
            rgba.extend(color.map(|c| (c + star + dust) as u8));
            rgba.push(255);
        }
    }
    Arc::new(RgbaTexture {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

// Reticles and custom main menu backgrounds still use the PNG-only picker.
pub(crate) fn choose() -> Option<PathBuf> {
    pick("PNG image\0*.png\0\0")
}

fn choose_panorama() -> Option<PathBuf> {
    let masks = FORMATS.iter().map(|(ext, _)| format!("*.{ext}")).collect::<Vec<_>>().join(";");
    pick(&format!("Panorama images ({masks})\0{masks}\0\0"))
}

#[cfg(windows)]
fn pick(filter: &str) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut buf = vec![0u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: buf.len() as u32,
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_NOCHANGEDIR | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_EXPLORER,
        ..Default::default()
    };
    // SAFETY: both UTF-16 buffers outlive this synchronous call, with explicit buffer capacity.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let len = buf.iter().position(|&x| x == 0)?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len])))
}
#[cfg(not(windows))]
fn pick(_filter: &str) -> Option<PathBuf> {
    None
}

fn import(dir: &Path, path: &Path) -> SkyResult {
    let src = path
        .file_name()
        .and_then(|v| v.to_str())
        .filter(|s| valid(s))
        .ok_or("Choose PNG, JPG, WebP, BMP, GIF or TGA.")?;
    let image = read(path)?;
    if path.parent().and_then(|p| p.canonicalize().ok()) == dir.canonicalize().ok() {
        return Ok((src.into(), image));
    }
    let (stem, extension) = src.rsplit_once('.').ok_or("Missing file extension")?;
    let mut input = std::fs::File::open(path).map_err(|_| "Cannot reopen panorama")?;
    for i in 0..1000 {
        let name = if i == 0 {
            src.to_owned()
        } else {
            format!("{stem}-{i}.{extension}")
        };
        let target = dir.join(&name);
        let mut file = match std::fs::File::create_new(&target) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("Cannot write to skyboxes".into()),
        };
        if std::io::copy(&mut input, &mut file).is_err() {
            drop(file);
            let _ = std::fs::remove_file(target);
            return Err("Could not import panorama".into());
        }
        return Ok((name, image));
    }
    Err("Rename this image and try again".into())
}

fn load(mut name: String, action: Option<SkyAction>) -> SkyResult {
    let dir = &crate::paths().skyboxes;
    if action.is_some() {
        std::fs::create_dir_all(dir).map_err(|_| "Cannot open skyboxes folder")?;
    }
    match action {
        Some(SkyAction::Import) => return import(dir, &choose_panorama().ok_or("Import cancelled")?),
        Some(SkyAction::Next | SkyAction::Previous) => {
            let mut list = vec![String::new()];
            list.extend(
                std::fs::read_dir(dir)
                    .map_err(|_| "Cannot list panoramas")?
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|s| valid(s)),
            );
            list.sort();
            let index = list.iter().position(|x| *x == name).unwrap_or(0);
            let step = if action == Some(SkyAction::Next) {
                1
            } else {
                list.len() - 1
            };
            name = list.swap_remove((index + step) % list.len());
        }
        _ => {}
    }
    if name.is_empty() {
        return Ok((name, twilight()));
    }
    if !valid(&name) || !dir.join(&name).symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("Missing panorama. Use Import or Next.".into());
    }
    let tex = read(&dir.join(&name))?;
    Ok((name, tex))
}

impl Panorama {
    pub fn sync(&mut self, rt: &mut OverlayRuntime, time: f64) {
        let action = rt.sky_action.take();
        if action == Some(SkyAction::Folder) {
            let path = &crate::paths().skyboxes;
            let opened = std::fs::create_dir_all(path).and_then(|_| {
                let target = path.canonicalize()?;
                #[cfg(windows)]
                {
                    std::process::Command::new("explorer.exe").arg(target).spawn()
                }
                #[cfg(not(windows))]
                {
                    std::process::Command::new("xdg-open").arg(target).spawn()
                }
            });
            if opened.is_err() {
                rt.sky_status = "Unable to open skyboxes".into();
            }
            return;
        }
        let cfg = rt.store.profile().get(ModId::Skybox);
        let t = &cfg.custom;
        self.enabled = cfg.enabled;
        let show_settings = rt.is_open() && rt.active_mod_settings == Some(ModId::Skybox);
        if !cfg.enabled && !show_settings && action.is_none() && self.pending.is_none() {
            rt.sky_preview = None;
            if self.selected.is_some() {
                *self = Self::default();
                rt.sky_status.clear();
            }
            return;
        }
        self.celestial = t.celestial;
        self.hide_clouds = t.hide_clouds;
        self.angle = ((t.sky_angle.clamp(-180, 180) as f64 + time * t.sky_speed.clamp(-20, 20) as f64)
            .rem_euclid(360.) as f32)
            .to_radians();
        self.brightness = 1. + t.brightness.clamp(-90, 50) as f32 / 100.;
        let changed = self.selected.as_ref() != Some(&t.panorama);
        if changed || (action.is_some() && self.pending.is_none()) {
            if changed {
                self.texture = None;
                rt.sky_preview = None;
            }
            self.selected = Some(t.panorama.clone());
            let name = t.panorama.clone();
            let (tx, rx) = mpsc::channel();
            self.pending = Some(rx);
            rt.sky_status = "Loading panorama...".into();
            std::thread::spawn(move || {
                let _ = tx.send(load(name, action));
            });
        }
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Err("Sky import interrupted".into()),
            };
            self.pending = None;
            match result {
                Ok((name, texture)) => {
                    let c = rt.store.profile_mut().get_mut(ModId::Skybox);
                    if c.custom.panorama != name {
                        c.custom.panorama = name.clone();
                        rt.mark_changed(time);
                    }
                    self.selected = Some(name.clone());
                    let label = if name.is_empty() { "Twilight" } else { &name };
                    rt.sky_status = format!("{label}   {} x {}", texture.width, texture.height);
                    const KEY: u64 = 0x534b_5942_4f58_3432;
                    let mut pixels = Vec::with_capacity(512*256*4);
                    for y in 0..256 {
                        for x in 0..512 {
                            let i = ((y*texture.height/256)*texture.width + x*texture.width/512) as usize * 4;
                            pixels.extend_from_slice(&texture.rgba[i..i+4]);
                        }
                    }
                    self.thumbnail = Some((KEY,512,256,pixels));
                    rt.sky_preview = Some(KEY);
                    self.texture = Some(texture);
                }
                Err(message) => rt.sky_status = message,
            }
        }

    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_preserves_each_format_and_reloads_after_renaming() {
        let root = std::env::temp_dir().join(format!("skybox-formats-{}", std::process::id()));
        let folder = root.join("skyboxes");
        std::fs::create_dir_all(&folder).unwrap();
        for &(ext, format) in FORMATS {
            let ext = ext.to_ascii_uppercase();
            let src = root.join(format!("Cloud.day.{ext}"));
            let image = image::RgbImage::from_pixel(32, 16, image::Rgb([35, 83, 171]));
            image.save_with_format(&src, format).unwrap();
            let (name, sky) = import(&folder, &src).unwrap();
            let (duplicate, _) = import(&folder, &src).unwrap();
            assert_eq!(name, format!("Cloud.day.{ext}"));
            assert_eq!(duplicate, format!("Cloud.day-1.{ext}"));
            assert_eq!((sky.width, sky.height), (32, 16));
            assert_eq!(std::fs::read(&src).unwrap(), std::fs::read(folder.join(&duplicate)).unwrap());
            assert_eq!(read(&folder.join(&duplicate)).unwrap().rgba, sky.rgba);
        }
        let oversized = root.join("too-wide.bmp");
        image::RgbImage::new(8193, 1).save(&oversized).unwrap();
        assert!(import(&folder, &oversized).is_err());
        assert!(!folder.join("too-wide.bmp").exists());
        let broken = root.join("broken.jpg");
        std::fs::write(&broken, b"not an image").unwrap();
        assert!(import(&folder, &broken).is_err());
        assert!(!folder.join("broken.jpg").exists());
        for bad in ["../bad.jpg", r"folder\bad.webp", "name:stream.bmp", "bad.svg", "bad.exe", "no-extension"] {
            assert!(!valid(bad));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn png_import_is_local_and_never_overwrites() {
        let root = std::env::temp_dir().join(format!("panorama-test-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let folder = root.join("skyboxes");
        std::fs::create_dir_all(&folder).unwrap();
        let png = root.join("Clouds.png");
        image::RgbaImage::from_pixel(32,16,image::Rgba([5,12,25,255])).save(&png).unwrap();
        let (first, tex) = import(&folder,&png).unwrap();
        let (second, _) = import(&folder,&png).unwrap();
        assert_eq!((tex.width,tex.height), (32,16));
        assert_eq!(first, "Clouds.png");
        assert_eq!(second, "Clouds-1.png");
        assert_eq!(read(&folder.join(&first)).unwrap().rgba,tex.rgba);
        assert!(load("../other.png".into(),None).is_err());
        assert!(!valid(r"C:\path\image.png"));
        std::fs::remove_file(folder.join(first)).unwrap();
        std::fs::remove_file(folder.join(second)).unwrap();
        std::fs::remove_file(png).unwrap();
        std::fs::remove_dir(folder).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn sky_preview_loads_when_off_and_does_not_change_the_world() {
        let mut rt=OverlayRuntime::default();
        rt.open_menu();
        rt.active_mod_settings=Some(ModId::Skybox);
        let mut sky=Panorama::default();
        for _ in 0..500 {
            sky.sync(&mut rt,0.);
            if sky.texture.is_some(){break}
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let tex=sky.texture.as_ref().unwrap();
        assert!(!sky.enabled);
        assert_eq!(rt.sky_preview,sky.thumbnail.as_ref().map(|t|t.0));
        assert_eq!(tex.width,2*tex.height);
        if let Some(dir)=std::env::var_os("VALKYRIA_DUMP_OVERLAY_DIR") {
            image::save_buffer(PathBuf::from(dir).join("twilight.png"),&tex.rgba,tex.width,tex.height,image::ColorType::Rgba8).unwrap();
        }
        rt.store.profile_mut().get_mut(ModId::Skybox).enabled=true;
        sky.sync(&mut rt,1.);
        assert!(sky.enabled && sky.texture.is_some());
        rt.close();
        rt.store.profile_mut().get_mut(ModId::Skybox).enabled=false;
        sky.sync(&mut rt,2.);
        assert!(!sky.enabled && sky.texture.is_none());
    }
}

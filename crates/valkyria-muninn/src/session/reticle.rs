use valkyria_ui::overlay_state::{CrosshairStyle, ModId, OverlayRuntime, decode_base64url, encode_base64url};
use std::sync::mpsc::{self, Receiver};

#[derive(Default)]
pub(super) struct Reticle {
    pending: Option<(String, Receiver<Result<String, &'static str>>)>,
    loaded: String,
}

fn read(path: &std::path::Path) -> Result<String, &'static str> {
    let mut reader = image::ImageReader::open(path).map_err(|_| "Cannot open PNG")?;
    reader.set_format(image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| "Invalid PNG or larger than 4096 px")?;
    let pixels = image.resize(32, 32, image::imageops::FilterType::Nearest).to_rgba8();
    if pixels.pixels().all(|p| p[3] == 0) {
        return Err("The PNG is fully transparent");
    }
    let mut square = image::RgbaImage::new(32, 32);
    image::imageops::replace(
        &mut square,
        &pixels,
        ((32 - pixels.width()) / 2).into(),
        ((32 - pixels.height()) / 2).into(),
    );
    Ok(encode_base64url(square.as_raw()))
}

impl Reticle {
    pub fn sync(&mut self, rt: &mut OverlayRuntime, now: f64) -> Option<Vec<u8>> {
        if std::mem::take(&mut rt.studio.import_png) && self.pending.is_none() {
            let (tx, rx) = mpsc::channel();
            self.pending = Some((rt.store.active_profile.clone(), rx));
            std::thread::spawn(move || {
                let result = super::panorama::choose()
                    .ok_or("Import cancelled")
                    .and_then(|path| read(&path));
                let _ = tx.send(result);
            });
        }
        if let Some((profile, rx)) = &self.pending {
            let result = rx.try_recv();
            if !matches!(result, Err(mpsc::TryRecvError::Empty)) {
                if profile == &rt.store.active_profile {
                    match result.unwrap_or(Err("Import interrupted")) {
                        Ok(data) => {
                            let cfg = rt.store.profile_mut().get_mut(ModId::Crosshair);
                            cfg.reticle.png = data;
                            cfg.reticle.style = CrosshairStyle::Png;
                            rt.mark_changed(now);
                            rt.push_toast("PNG added to this profile", now);
                        }
                        Err(msg) => rt.push_toast(msg, now),
                    }
                }
                self.pending = None;
            }
        }
        let cfg = rt.store.profile().get(ModId::Crosshair);
        if cfg.reticle.style != CrosshairStyle::Png || self.loaded == cfg.reticle.png {
            return None;
        }
        let data = decode_base64url(&cfg.reticle.png).ok()?;
        if data.len() != 4096 {
            return None;
        }
        self.loaded.clone_from(&cfg.reticle.png);
        Some(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_png_fit_is_centered_and_uploaded_once() {
        let path = std::env::temp_dir().join(format!("reticle-{}-fit.png", std::process::id()));
        let mut image = image::RgbaImage::new(64, 32);
        image.save(&path).unwrap();
        assert!(read(&path).is_err());
        for pixel in image.pixels_mut() {
            *pixel = image::Rgba([1, 2, 3, 200]);
        }
        image.save(&path).unwrap();
        let png = read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let mut rt = OverlayRuntime::new(Default::default());
        let cfg = rt.store.profile_mut().get_mut(ModId::Crosshair);
        cfg.reticle.style = CrosshairStyle::Png;
        cfg.reticle.png = png;
        let mut reticle = Reticle::default();
        let data = reticle.sync(&mut rt, 0.).unwrap();
        assert_eq!(data.len(), 4096);
        assert!(data[..8 * 32 * 4].iter().all(|v| *v == 0));
        assert_eq!(&data[2048..2052], &[1, 2, 3, 200]);
        assert!(reticle.sync(&mut rt, 1.).is_none());
    }
}

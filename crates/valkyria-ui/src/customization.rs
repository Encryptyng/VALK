//! Settings shared between the native overlay and the session renderer.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Customization {
    pub offset: [i16; 3],
    pub rotation: [i16; 3],
    pub scale: i16,
    pub saturation: i16,
    pub contrast: i16,
    pub temperature: i16,
    pub distance: i16,
    pub shoulder: i16,
    pub elevation: i16,
    pub smooth: i16,
    pub panorama: String,
    pub sky_angle: i16,
    pub sky_speed: i16,
    pub brightness: i16,
    pub hide_clouds: bool,
    pub celestial: bool,
}

impl Customization {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjustment {
    Offset(usize),
    Rotation(usize),
    Scale,
    Saturation,
    Contrast,
    Temperature,
    Distance,
    Shoulder,
    Elevation,
    Smooth,
    SkyAngle,
    SkySpeed,
    Brightness,
}

impl Adjustment {
    pub fn value(self, c: &mut Customization) -> &mut i16 {
        match self {
            Self::Offset(i) => &mut c.offset[i],
            Self::Rotation(i) => &mut c.rotation[i],
            Self::Scale => &mut c.scale,
            Self::Saturation => &mut c.saturation,
            Self::Contrast => &mut c.contrast,
            Self::Temperature => &mut c.temperature,
            Self::Distance => &mut c.distance,
            Self::Shoulder => &mut c.shoulder,
            Self::Elevation => &mut c.elevation,
            Self::Smooth => &mut c.smooth,
            Self::SkyAngle => &mut c.sky_angle,
            Self::SkySpeed => &mut c.sky_speed,
            Self::Brightness => &mut c.brightness,
        }
    }

    pub fn range(self) -> (i16, i16) {
        match self {
            Self::Offset(_) => (-60, 60),
            Self::Rotation(_) => (-90, 90),
            Self::Scale => (-50, 60),
            Self::Saturation => (-10, 10),
            Self::Contrast | Self::Temperature => (-15, 15),
            Self::Distance => (-30, 40),
            Self::Shoulder | Self::Elevation => (-15, 15),
            Self::Smooth => (0, 30),
            Self::SkyAngle => (-180, 180),
            Self::SkySpeed => (-20, 20),
            Self::Brightness => (-90, 50),
        }
    }
    pub fn label(self, raw: i16) -> String {
        match self {
            Self::Scale | Self::Brightness => format!("{}%", 100 + raw),
            Self::Rotation(_) | Self::SkyAngle => format!("{raw}°"),
            Self::SkySpeed => format!("{raw}°/s"),
            Self::Distance => format!("{:.1}", 4. + raw as f32 / 10.),
            Self::Elevation | Self::Shoulder => format!("{:.1}", raw as f32 / 10.),
            Self::Smooth => format!("{} ms", raw * 10),
            Self::Contrast => format!("{}%", 100 + 5 * raw),
            Self::Saturation => format!("{}%", 100 + 10 * raw),
            Self::Temperature => format!("{:+}", raw * 5),
            Self::Offset(_) => format!("{raw:+}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkyAction {
    Previous,
    Next,
    Reload,
    Folder,
    Import,
}

use std::env;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Per-channel gain and gamma applied to every colour written to the keyboard,
/// so that LEDs with an uneven response show the colour that was picked.
/// The inverse is applied to colours read back, keeping the UI in "picked" terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorCorrection {
    pub red: u32,
    pub green: u32,
    pub blue: u32,
    pub gamma_red: u32,
    pub gamma_green: u32,
    pub gamma_blue: u32,
}

pub const GAIN_RANGE: (u32, u32) = (0, 200);
pub const GAMMA_RANGE: (u32, u32) = (50, 300);

impl Default for ColorCorrection {
    fn default() -> Self {
        Self {
            red: 100,
            green: 100,
            blue: 100,
            gamma_red: 100,
            gamma_green: 100,
            gamma_blue: 100,
        }
    }
}

impl ColorCorrection {
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }

    fn gains(&self) -> [f32; 3] {
        [self.red, self.green, self.blue].map(|gain| gain as f32 / 100.0)
    }

    fn exponents(&self) -> [f32; 3] {
        [self.gamma_red, self.gamma_green, self.gamma_blue]
            .map(|gamma| gamma.clamp(GAMMA_RANGE.0, GAMMA_RANGE.1) as f32 / 100.0)
    }

    pub fn apply(&self, rgb: [u8; 3]) -> [u8; 3] {
        let (gains, gammas) = (self.gains(), self.exponents());
        let mut out = rgb;
        for (index, value) in out.iter_mut().enumerate() {
            let linear = (f32::from(*value) / 255.0).powf(gammas[index]) * gains[index];
            *value = (linear.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        out
    }

    pub fn invert(&self, rgb: [u8; 3]) -> [u8; 3] {
        let (gains, gammas) = (self.gains(), self.exponents());
        let mut out = rgb;
        for (index, value) in out.iter_mut().enumerate() {
            *value = if gains[index] <= 0.0 {
                0
            } else {
                let linear = (f32::from(*value) / 255.0 / gains[index]).clamp(0.0, 1.0);
                (linear.powf(1.0 / gammas[index]) * 255.0).round() as u8
            };
        }
        out
    }

    fn path() -> Option<PathBuf> {
        let root = env::var_os("XDG_CONFIG_HOME")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|dir| PathBuf::from(dir).join(".config")))?;
        Some(root.join("mchose-hub/color-correction.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(bytes) = serde_json::to_vec(self) {
            let _ = fs::write(path, bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_identity() {
        let correction = ColorCorrection::default();
        for rgb in [[0, 0, 0], [233, 30, 99], [255, 255, 255]] {
            assert_eq!(correction.apply(rgb), rgb);
            assert_eq!(correction.invert(rgb), rgb);
        }
    }

    #[test]
    fn blue_gain_and_gamma_pull_pink_towards_red() {
        let correction = ColorCorrection {
            blue: 50,
            gamma_blue: 150,
            gamma_green: 150,
            ..Default::default()
        };
        let [r, g, b] = correction.apply([233, 30, 99]);
        assert!(r > 180 && g < 30 && b < 40, "{r} {g} {b}");
        let back = correction.invert([r, g, b]);
        assert!(back[0].abs_diff(233) <= 2 && back[2].abs_diff(99) <= 12, "{back:?}");
    }
}

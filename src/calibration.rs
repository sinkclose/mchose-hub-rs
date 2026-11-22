use crate::color::{ColorCorrection, GAIN_RANGE, GAMMA_RANGE};
use crate::device::ByLightingProfile;

/// Colour cast the user can see in a patch that should be neutral.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Red,
    Yellow,
    Green,
    Cyan,
    Blue,
    Magenta,
}

impl Tint {
    pub const ALL: [Self; 6] = [
        Self::Red,
        Self::Yellow,
        Self::Green,
        Self::Cyan,
        Self::Blue,
        Self::Magenta,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Red => "Красноватый",
            Self::Yellow => "Жёлтый",
            Self::Green => "Зеленоватый",
            Self::Cyan => "Голубой",
            Self::Blue => "Синеватый",
            Self::Magenta => "Пурпурный",
        }
    }

    pub fn swatch(self) -> [u8; 3] {
        match self {
            Self::Red => [0xF4, 0x43, 0x36],
            Self::Yellow => [0xFF, 0xEB, 0x3B],
            Self::Green => [0x4C, 0xAF, 0x50],
            Self::Cyan => [0x00, 0xBC, 0xD4],
            Self::Blue => [0x21, 0x96, 0xF3],
            Self::Magenta => [0x9C, 0x27, 0xB0],
        }
    }

    /// Channels that make up the cast: these are the ones to tone down.
    fn channels(self) -> [bool; 3] {
        match self {
            Self::Red => [true, false, false],
            Self::Yellow => [true, true, false],
            Self::Green => [false, true, false],
            Self::Cyan => [false, true, true],
            Self::Blue => [false, false, true],
            Self::Magenta => [true, false, true],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Full white fixes the gain of each channel.
    White,
    /// Mid grey fixes the response curve of each channel.
    Grey,
    /// A real colour to confirm the result.
    Check,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    Idle,
    Running,
    Failed,
}

pub const CHECK_COLOR: [u8; 3] = [0xE9, 0x1E, 0x63];

pub struct Calibration {
    pub stage: Stage,
    pub working: ColorCorrection,
    pub backup: Option<Box<ByLightingProfile>>,
    pub restore: Restore,
    pub accepted: bool,
    step: f32,
}

impl Calibration {
    pub fn new(start: ColorCorrection) -> Self {
        Self {
            stage: Stage::White,
            working: start,
            backup: None,
            restore: Restore::Idle,
            accepted: false,
            step: Self::first_step(Stage::White),
        }
    }

    fn first_step(stage: Stage) -> f32 {
        match stage {
            Stage::White => 20.0,
            Stage::Grey => 20.0,
            Stage::Check => 8.0,
        }
    }

    pub fn target(&self) -> [u8; 3] {
        match self.stage {
            Stage::White => [255; 3],
            Stage::Grey => [128; 3],
            Stage::Check => CHECK_COLOR,
        }
    }

    /// What is written to the keyboard for the current patch.
    pub fn sent(&self) -> [u8; 3] {
        self.working.apply(self.target())
    }

    pub fn tint(&mut self, tint: Tint) {
        let amount = self.step.round() as u32;
        let channels = tint.channels();
        let c = &mut self.working;
        let (gains, gammas) = (
            [&mut c.red, &mut c.green, &mut c.blue],
            [&mut c.gamma_red, &mut c.gamma_green, &mut c.gamma_blue],
        );
        match self.stage {
            Stage::White => {
                for (gain, on) in gains.into_iter().zip(channels) {
                    if on {
                        *gain = gain.saturating_sub(amount).max(GAIN_RANGE.0 + 5);
                    }
                }
            }
            Stage::Grey | Stage::Check => {
                for (gamma, on) in gammas.into_iter().zip(channels) {
                    if on {
                        *gamma = (*gamma + amount).min(GAMMA_RANGE.1);
                    }
                }
            }
        }
        self.step = (self.step * 0.75).max(3.0);
    }

    pub fn advance(&mut self) {
        self.stage = match self.stage {
            Stage::White => Stage::Grey,
            Stage::Grey | Stage::Check => Stage::Check,
        };
        self.step = Self::first_step(self.stage);
    }

    pub fn back_to_grey(&mut self) {
        self.stage = Stage::Grey;
        self.step = 8.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_cast_lowers_only_the_channels_that_cause_it() {
        let mut wizard = Calibration::new(ColorCorrection::default());
        wizard.tint(Tint::Blue);
        assert_eq!(wizard.working.red, 100);
        assert_eq!(wizard.working.blue, 80);
        wizard.tint(Tint::Magenta);
        assert_eq!((wizard.working.red, wizard.working.blue), (85, 65));
        assert_eq!(wizard.sent()[1], 255);
    }

    #[test]
    fn grey_cast_raises_gamma_and_steps_shrink() {
        let mut wizard = Calibration::new(ColorCorrection::default());
        wizard.advance();
        wizard.tint(Tint::Cyan);
        assert_eq!((wizard.working.gamma_green, wizard.working.gamma_blue), (120, 120));
        for _ in 0..20 {
            wizard.tint(Tint::Green);
        }
        assert!(wizard.working.gamma_green <= GAMMA_RANGE.1);
        assert_eq!(wizard.working.gamma_red, 100);
    }
}

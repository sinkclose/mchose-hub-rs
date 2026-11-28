//! High-level MCHOSE device: identity, info, profiles, lighting and per-key
//! RGB, implemented on top of the HID transports.

use std::sync::Arc;

use anyhow::{Context, Result};
use serde::Serialize;

use crate::protocol::{
    cmd, custom_area, Family, HidLink, BY_GET_KEY_COLORS, BY_GET_PALETTE, BY_GET_PERFORMANCE,
    BY_KEY_COLORS_LEN, BY_KEY_PLANE_LEN, BY_PALETTE_LEN, BY_PERFORMANCE_LEN, BY_SET_KEY_COLORS,
    BY_SET_PALETTE, BY_SET_PERFORMANCE,
};

#[derive(Debug, Clone, Serialize)]
pub struct DeviceIdentity {
    pub vid: u16,
    pub pid: u16,
    pub vid_hex: String,
    pub pid_hex: String,
    pub name: String,
    pub serial: Option<String>,
    pub path: String,
    pub usb_revision: Option<u16>,
}

pub fn usb_revision_label(revision: u16) -> String {
    let hex = format!("{revision:04x}");
    if hex.bytes().all(|byte| byte.is_ascii_digit()) {
        let major = hex[..2].trim_start_matches('0');
        format!("{}.{}", if major.is_empty() { "0" } else { major }, &hex[2..])
    } else {
        format!("0x{hex}")
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FirmwareInfo {
    pub fw: u16,
    pub rf_fw: u16,
    pub fw_label: String,
    pub rf_fw_label: String,
    pub raw: Vec<u8>,
}

impl FirmwareInfo {
    pub fn preset_version(&self) -> Option<u16> {
        // The reference formats the two firmware bytes in hex, then compares
        // the numeric prefix of that string against the decimal preset keys.
        format!("{:x}", self.fw)
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct BaseState {
    pub active_profile: u8,
    pub profile_length: u8,
    pub profile_order: Vec<u8>,
    pub max_profile_length: u8,
    pub battery: Option<u8>,
    pub charging: Option<bool>,
    pub connection: Option<String>,
    pub wheel_key_mode: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ZoneLight {
    pub zone: String,
    pub effect: u32,
    pub brightness: u32,
    pub speed: u32,
    pub direction: u32,
    pub color_index: u32,
    pub enabled: bool,
    pub color: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct LightingChange {
    pub zone: String,
    pub effect: u32,
    pub brightness: u32,
    pub speed: u32,
    #[serde(default)]
    pub direction: u32,
    #[serde(default)]
    pub color_index: u32,
    #[serde(default)]
    pub enabled: bool,
    pub color: String,
}

#[derive(Clone)]
pub struct Device {
    link: Arc<HidLink>,
    pub identity: DeviceIdentity,
    pub family: Family,
}

fn le16(bytes: &[u8], at: usize) -> u16 {
    let lo = bytes.get(at).copied().unwrap_or(0) as u16;
    let hi = bytes.get(at + 1).copied().unwrap_or(0) as u16;
    lo | (hi << 8)
}

fn hex_color(color: &str) -> (u8, u8, u8) {
    let s = color.trim().trim_start_matches('#');
    let expanded = if s.len() == 3 {
        s.chars().flat_map(|c| [c, c]).collect::<String>()
    } else {
        s.to_string()
    };
    if expanded.len() < 6 {
        return (255, 0, 0);
    }
    let r = u8::from_str_radix(&expanded[0..2], 16).unwrap_or(255);
    let g = u8::from_str_radix(&expanded[2..4], 16).unwrap_or(0);
    let b = u8::from_str_radix(&expanded[4..6], 16).unwrap_or(0);
    (r, g, b)
}

fn rgb_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn decode_json_bytes(bytes: &[u8]) -> Option<serde_json::Value> {
    let end = bytes
        .iter()
        .position(|b| *b == 0 || *b == 0xFF)
        .unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[..end]).to_string();
    serde_json::from_str(&text).ok()
}

pub const BY_LIGHT_EFFECTS: &[(u32, &str)] = &[
    (1, "Постоянный свет"),
    (2, "Дыхание"),
    (3, "Радуга"),
    (4, "Вспышки"),
    (5, "Дождь"),
    (7, "Волны от клавиш"),
    (8, "Звёзды"),
    (10, "Поток"),
    (11, "Прилив"),
    (12, "Свет и тень"),
    (13, "Синусоида"),
    (15, "Ветряная мельница"),
    (16, "Водопад"),
    (17, "Цветы"),
    (21, "Цвета отдельных клавиш"),
];

// G75 Pro's A8 key table in the WebHID bundle. Empty entries have no
// selectable key, but still occupy a slot in each RGB plane.
pub const BY_G75_KEYS: &[&str] = &[
    "Esc",
    "Backquote",
    "Tab",
    "Caps",
    "L Shift",
    "L Ctrl",
    "F1",
    "1",
    "Q",
    "A",
    "Z",
    "L Win",
    "F2",
    "2",
    "W",
    "S",
    "X",
    "L Alt",
    "F3",
    "3",
    "E",
    "D",
    "C",
    "",
    "F4",
    "4",
    "R",
    "F",
    "V",
    "",
    "F5",
    "5",
    "T",
    "G",
    "B",
    "Space",
    "F6",
    "6",
    "Y",
    "H",
    "N",
    "",
    "F7",
    "7",
    "U",
    "J",
    "M",
    "",
    "F8",
    "8",
    "I",
    "K",
    ",",
    "Fn",
    "F9",
    "9",
    "O",
    "L",
    ".",
    "R Ctrl",
    "F10",
    "0",
    "P",
    ";",
    "/",
    "",
    "F11",
    "-",
    "[",
    "'",
    "",
    "",
    "F12",
    "=",
    "]",
    "",
    "",
    "",
    "Ins",
    "Backspace",
    "\\",
    "Enter",
    "R Shift",
    "←",
    "",
    "",
    "",
    "",
    "↑",
    "↓",
    "Del",
    "Home",
    "PgUp",
    "PgDn",
    "End",
    "→",
];

// G75 Pro WebHID getPerformance/setPerformance fields.
const BY_POLLING_RATE: usize = 1;
const BY_LATENCY_SWITCH: usize = 3;
const BY_SLEEP_TIMER: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PollingRate {
    Hz250 = 1,
    Hz500 = 2,
    Hz1000 = 3,
}

impl PollingRate {
    pub const ALL: [Self; 3] = [Self::Hz250, Self::Hz500, Self::Hz1000];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hz250 => "250 Гц",
            Self::Hz500 => "500 Гц",
            Self::Hz1000 => "1000 Гц",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PerformanceSettings {
    pub polling_rate: Option<PollingRate>,
    pub ultra_low_latency: Option<bool>,
    pub sleep_timer: Option<SleepTimer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SleepTimer(u8);

impl SleepTimer {
    pub const MAX_STEPS: u32 = 40;

    pub fn from_steps(steps: u32) -> Option<Self> {
        (steps <= Self::MAX_STEPS).then(|| Self(steps as u8))
    }

    pub fn steps(self) -> u32 {
        self.0.into()
    }
}

impl PerformanceSettings {
    fn from_by_block(block: &[u8]) -> Self {
        Self {
            polling_rate: PollingRate::ALL
                .iter()
                .copied()
                .find(|rate| *rate as u8 == block[BY_POLLING_RATE]),
            ultra_low_latency: match block[BY_LATENCY_SWITCH] {
                0 => Some(true),
                2 => Some(false),
                _ => None,
            },
            sleep_timer: SleepTimer::from_steps(block[BY_SLEEP_TIMER].into()),
        }
    }

    fn patch_by_block(self, block: &mut [u8]) {
        if let Some(rate) = self.polling_rate {
            block[BY_POLLING_RATE] = rate as u8;
        }
        if let Some(enabled) = self.ultra_low_latency {
            block[BY_LATENCY_SWITCH] = if enabled { 0 } else { 2 };
        }
        if let Some(timer) = self.sleep_timer {
            block[BY_SLEEP_TIMER] = timer.0;
        }
    }

    fn matches(self, read_back: Self) -> bool {
        self.polling_rate.is_none_or(|value| read_back.polling_rate == Some(value))
            && self.ultra_low_latency.is_none_or(|value| read_back.ultra_low_latency == Some(value))
            && self.sleep_timer.is_none_or(|value| read_back.sleep_timer == Some(value))
    }
}

const BY_LIGHT_TYPE: usize = 9;
const BY_LIGHT_MODE: usize = 10;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ByLightingProfile {
    pub performance: Vec<u8>,
    pub palette: Vec<u8>,
    pub key_colors: Vec<u8>,
}

fn by_light_control_offset(effect: u32) -> Option<usize> {
    match effect {
        1..=5 | 7 | 8 | 10..=13 | 16 => Some(58 + (effect as usize - 1) * 2),
        _ => None,
    }
}

pub fn by_effect_has_color(effect: u32) -> bool {
    matches!(effect, 1 | 2 | 4 | 5 | 7 | 8 | 10..=13)
}

impl Device {
    pub fn open(
        path: &str,
        identity: DeviceIdentity,
        family: Family,
        by_wired: bool,
        log: Arc<std::sync::Mutex<std::collections::VecDeque<crate::protocol::FrameLog>>>,
    ) -> Result<Self> {
        let link =
            HidLink::open(path, family, by_wired, log).context("не удалось открыть hidraw")?;
        Ok(Self {
            link,
            identity,
            family,
        })
    }

    fn call(&self, command: u16, data: &[u8]) -> Result<Vec<u8>> {
        self.link.transact(command, 0, data)
    }

    pub fn is_alive(&self) -> bool {
        self.link.is_alive()
    }

    pub fn by_model(&self) -> Result<Option<&'static str>> {
        let response = self.call(crate::protocol::BY_GET_MODEL, &[])?;
        let code = response
            .get(..6)
            .context("короткий ответ о модели клавиатуры")?;
        // The M HUB WebHID bundle's getPassWord returns the keyboard's model code.
        Ok(match code {
            [3, 0, 0, 0, 0x02, 0x1c] => Some("MCHOSE G87"),
            [3, 0, 0, 0, 0x00, 0x77] => Some("MCHOSE K99"),
            [3, 0, 0, 0, 0x01, 0xdf] => Some("MCHOSE K99 V2"),
            [3, 0, 0, 0, 0x01, 0x32] => Some("MCHOSE G98"),
            [3, 0, 0, 0, 0x00, 0xd6] => Some("MCHOSE X75"),
            [3, 0, 0, 0, 0x01, 0xc6] => Some("MCHOSE X75 V2"),
            [3, 0, 0, 0, 0x01, 0x15] => Some("MCHOSE G75 Pro"),
            [3, 0, 0, 0, 0x01, 0xc7] => Some("MCHOSE KX75"),
            [3, 0, 0, 0, 0x01, 0x74] => Some("MCHOSE GX87"),
            [3, 0, 0, 0, 0x01, 0xed] => Some("MCHOSE GX87 V2"),
            [3, 0, 0, 0, 0x01, 0x35] => Some("MCHOSE K87"),
            [3, 0, 0, 0, 0x03, 0x35] => Some("MCHOSE G75 V2"),
            [10, 0, 0, 0, 0, 0x03] => Some("MCHOSE G98 Pro"),
            [10, 0, 0, 0, 0, 0x18] => Some("MCHOSE G98 V2"),
            [10, 0, 0, 0, 0, 0x2b] => Some("MCHOSE UT98"),
            [10, 0, 0, 0, 0, 0x01] => Some("MCHOSE Z75"),
            [10, 0, 0, 0, 0, 0x09] => Some("MCHOSE Z75S"),
            [10, 0, 0, 0, 0, 0x34] => Some("MCHOSE G87 V2"),
            _ => None,
        })
    }

    pub fn firmware(&self) -> Result<FirmwareInfo> {
        let (raw, fw, rf) = match self.family {
            Family::By => anyhow::bail!("версия прошивки недоступна через BY"),
            Family::Glw => {
                let raw = self.link.read(cmd::GET_INFO, 0, 56)?;
                (raw.clone(), le16(&raw, 0), le16(&raw, 2))
            }
            Family::Qhw => {
                let fw_raw = self.call(cmd::GET_VERSION, &[0])?;
                let rf_raw = self.call(cmd::GET_VERSION, &[1]).unwrap_or_default();
                let fw = le16(&fw_raw, 0);
                let rf = le16(&rf_raw, 0);
                (fw_raw, fw, rf)
            }
        };
        Ok(FirmwareInfo {
            fw,
            rf_fw: rf,
            fw_label: format!("v{fw:x}"),
            rf_fw_label: format!("v{rf:x}"),
            raw,
        })
    }

    /// 64-byte per-profile function block (GLW). Contains performance, battery
    /// and lighting bytes; patched and written back for lighting changes.
    pub fn func_config(&self, profile: u8) -> Result<Vec<u8>> {
        self.link
            .read(cmd::GET_FUNC_CONFIG, 64 * profile as u16, 64)
    }

    pub fn write_func_config(&self, profile: u8, data: &[u8]) -> Result<()> {
        self.link
            .write(cmd::SET_FUNC_CONFIG, 64 * profile as u16, data)
    }

    /// Profile layout. GLW: `getBase` (cmd 4); QHW: `getBaseInfo` (cmd 2304).
    pub fn base_state(&self, profile: u8) -> Result<BaseState> {
        match self.family {
            Family::By => {
                let battery = self.battery(profile).ok();
                Ok(BaseState {
                    battery: battery.map(|(level, _)| level),
                    charging: battery.map(|(_, charging)| charging),
                    connection: Some(if self.link.is_by_wired() {
                        "wired".into()
                    } else {
                        "wireless".into()
                    }),
                    ..BaseState::default()
                })
            }
            Family::Glw => {
                let bytes = self.link.read(cmd::GET_BASE, 0, 56)?;
                let mut state = BaseState::default();
                let order = &bytes[2..18];
                let mut sorted = order.to_vec();
                sorted.sort_unstable();
                let ordered = sorted.into_iter().eq(0..16);
                let position = bytes[0];
                let valid = position < 16 && (!ordered || bytes[1] <= 16);
                state.profile_length = match (valid, ordered) {
                    (true, true) => bytes[1],
                    (true, false) => 2,
                    _ => 1,
                };
                state.max_profile_length = if ordered && valid {
                    16
                } else {
                    state.profile_length
                };
                state.profile_order = if ordered {
                    order.to_vec()
                } else {
                    (0..state.profile_length).collect()
                };
                state.active_profile = match (valid, ordered) {
                    (true, true) => order[position as usize],
                    (true, false) => position,
                    _ => 0,
                };
                if let Ok(config) = self.func_config(state.active_profile) {
                    state.battery = Some(config[32] & 0x7F);
                    state.charging = Some(config[32] >> 7 & 1 == 1);
                }
                Ok(state)
            }
            Family::Qhw => {
                let bytes = self.call(cmd::GET_BASE_INFO, &[])?;
                let profile_info = [
                    bytes.get(14).copied().unwrap_or(0),
                    bytes.get(15).copied().unwrap_or(0),
                ];
                let mut order = Vec::new();
                for n in 0..4u8 {
                    order.push(profile_info[1] >> (2 * n) & 3);
                }
                let length = ((profile_info[0] >> 2) & 7).clamp(1, 4);
                let battery = self.battery(profile).ok();
                Ok(BaseState {
                    active_profile: profile_info[0] & 3,
                    profile_length: length,
                    profile_order: order.into_iter().take(length as usize).collect(),
                    max_profile_length: bytes.get(4).copied().unwrap_or(length),
                    battery: battery
                        .map(|(level, _)| level)
                        .or_else(|| bytes.get(12).copied()),
                    charging: battery
                        .map(|(_, charging)| charging)
                        .or_else(|| bytes.get(11).map(|&status| status == 1)),
                    connection: Some(match bytes.get(10).copied().unwrap_or(0) {
                        1 => "wired".into(),
                        2 => "wireless".into(),
                        _ => "unknown".into(),
                    }),
                    wheel_key_mode: None,
                })
            }
        }
    }

    pub fn battery(&self, profile: u8) -> Result<(u8, bool)> {
        match self.family {
            Family::By => {
                let data = self.call(crate::protocol::BY_GET_BATTERY, &[])?;
                let [level, status, ..] = data.as_slice() else {
                    anyhow::bail!("короткий ответ о заряде от BY");
                };
                anyhow::ensure!(*level <= 100, "некорректный заряд от BY");
                Ok((*level, status >> 4 == 1))
            }
            Family::Glw => {
                let config = self.func_config(profile)?;
                Ok((config[32] & 0x7F, config[32] >> 7 & 1 == 1))
            }
            Family::Qhw => {
                let bytes = self.call(cmd::GET_BATTERY, &[])?;
                Ok((
                    bytes.get(1).copied().unwrap_or(0),
                    bytes.first().copied().unwrap_or(0) == 1,
                ))
            }
        }
    }

    /// Read the profile-name JSON array from the 1024-byte custom area.
    pub fn profile_names(&self, profile: u8) -> Result<Vec<String>> {
        let bytes = self.read_custom(
            profile,
            custom_area::PROFILE_NAMES,
            custom_area::PROFILE_NAMES_LEN,
        )?;
        match decode_json_bytes(&bytes) {
            Some(serde_json::Value::Array(items)) => Ok(items
                .into_iter()
                .map(|v| v.as_str().unwrap_or_default().to_string())
                .collect()),
            _ => Ok(Vec::new()),
        }
    }

    pub fn set_profile_name(&self, profile: u8, index: usize, name: &str) -> Result<()> {
        let mut names = self.profile_names(profile)?;
        while names.len() <= index {
            names.push(String::new());
        }
        names[index] = name.to_string();
        let json = serde_json::to_string(&names)?;
        let len = json.len() + 1;
        if len > custom_area::PROFILE_NAMES_LEN {
            anyhow::bail!("имена профилей превышают доступный объём памяти");
        }
        let padded = ((len + 55) / 56) * 56;
        self.write_custom_json(
            profile,
            custom_area::PROFILE_NAMES,
            padded.min(custom_area::PROFILE_NAMES_LEN),
            &json,
        )
    }

    pub fn switch_profile(&self, profile: u8) -> Result<()> {
        match self.family {
            Family::By => anyhow::bail!("операция пока недоступна через BY"),
            Family::Glw => {
                self.call(cmd::SWITCH_PROFILE, &[profile])?;
                Ok(())
            }
            Family::Qhw => {
                self.call(cmd::SWITCH_PROFILE, &[profile])?;
                Ok(())
            }
        }
    }

    fn read_custom(&self, profile: u8, offset: u16, len: usize) -> Result<Vec<u8>> {
        let absolute = custom_area::BLOCK_SIZE * profile as u16 + offset;
        match self.family {
            Family::By => anyhow::bail!("операция пока недоступна через BY"),
            Family::Glw => self.link.read(cmd::GET_CUSTOM_DATA, absolute, len),
            // QHW carries the offset in the payload: [size, off_lo, off_hi].
            Family::Qhw => {
                let mut out = Vec::with_capacity(len);
                let mut cursor = 0usize;
                while cursor < len {
                    let size = (len - cursor).min(20);
                    let pos = absolute + cursor as u16;
                    let payload = [size as u8, pos as u8, (pos >> 8) as u8];
                    let chunk = self.call(cmd::GET_CUSTOM_DATA, &payload)?;
                    if chunk.is_empty() {
                        break;
                    }
                    let take = chunk.len().min(size);
                    out.extend_from_slice(&chunk[..take]);
                    if take < size {
                        break;
                    }
                    cursor += size;
                }
                out.resize(len, 0);
                Ok(out)
            }
        }
    }

    fn write_custom(&self, profile: u8, offset: u16, data: &[u8]) -> Result<()> {
        let absolute = custom_area::BLOCK_SIZE * profile as u16 + offset;
        match self.family {
            Family::By => anyhow::bail!("операция пока недоступна через BY"),
            Family::Glw => self.link.write(cmd::SET_CUSTOM_DATA, absolute, data),
            Family::Qhw => {
                let mut cursor = 0usize;
                while cursor < data.len() {
                    let size = (data.len() - cursor).min(18);
                    let pos = absolute + cursor as u16;
                    let mut payload = vec![pos as u8, (pos >> 8) as u8, size as u8];
                    payload.extend_from_slice(&data[cursor..cursor + size]);
                    self.call(cmd::SET_CUSTOM_DATA, &payload)?;
                    cursor += size;
                }
                Ok(())
            }
        }
    }

    fn write_custom_json(&self, profile: u8, offset: u16, len: usize, json: &str) -> Result<()> {
        let mut buf = vec![0xFFu8; len];
        for (i, b) in json.as_bytes().iter().take(len).enumerate() {
            buf[i] = *b;
        }
        self.write_custom(profile, offset, &buf)
    }

    fn selected_effect(&self, profile: u8, zone: &str) -> Option<u32> {
        let offset = match zone {
            "main" => custom_area::LIGHT_EFFECT_MAIN,
            "side" => custom_area::LIGHT_EFFECT_SIDE,
            _ => custom_area::LIGHT_EFFECT_SIDE2,
        };
        let bytes = self.read_custom(profile, offset, 56).ok()?;
        let value = decode_json_bytes(&bytes)?;
        let first = value.as_array()?.first()?.as_str()?.to_string();
        first.parse::<u32>().ok()
    }

    pub fn supports_by_lighting(&self) -> bool {
        self.family == Family::By && self.identity.name == "MCHOSE G75 Pro"
    }

    fn by_performance(&self) -> Result<Vec<u8>> {
        anyhow::ensure!(
            self.supports_by_lighting(),
            "неизвестная схема параметров BY"
        );
        let data = self.call(BY_GET_PERFORMANCE, &[])?;
        anyhow::ensure!(
            data.len() == BY_PERFORMANCE_LEN && data.ends_with(&[0x5a, 0xa5]),
            "неизвестный формат параметров BY"
        );
        Ok(data)
    }

    pub fn performance_and_lighting(&self) -> Result<(PerformanceSettings, Vec<ZoneLight>)> {
        let block = self.by_performance()?;
        let performance = PerformanceSettings::from_by_block(&block);
        let lighting = self
            .by_lighting_from_block(&block)
            .map(|zone| vec![zone])
            .unwrap_or_default();
        Ok((performance, lighting))
    }

    pub fn apply_performance(&self, change: PerformanceSettings) -> Result<PerformanceSettings> {
        let mut block = self.by_performance()?;
        let current = PerformanceSettings::from_by_block(&block);
        if change.matches(current) {
            return Ok(current);
        }
        change.patch_by_block(&mut block);
        self.link.write_by_block(BY_SET_PERFORMANCE, &block)?;
        let confirmed = PerformanceSettings::from_by_block(&self.by_performance()?);
        anyhow::ensure!(
            change.matches(confirmed),
            "клавиатура вернула другие значения после записи"
        );
        Ok(confirmed)
    }

    pub fn capture_by_profile(&self) -> Result<ByLightingProfile> {
        Ok(ByLightingProfile {
            performance: self.by_performance()?,
            palette: self.by_palette()?,
            key_colors: self.by_key_palette()?,
        })
    }

    pub fn apply_by_profile(&self, profile: &ByLightingProfile) -> Result<()> {
        anyhow::ensure!(
            profile.performance.len() == BY_PERFORMANCE_LEN
                && profile.performance.ends_with(&[0x5a, 0xa5])
                && profile.palette.len() == BY_PALETTE_LEN
                && profile.key_colors.len() == BY_KEY_COLORS_LEN,
            "неизвестный формат сохранённого профиля BY"
        );
        let current = self.capture_by_profile()?;
        let mut target = profile.clone();
        target.performance = current.performance.clone();
        target.performance[BY_LIGHT_TYPE..=BY_LIGHT_MODE]
            .copy_from_slice(&profile.performance[BY_LIGHT_TYPE..=BY_LIGHT_MODE]);
        for &(effect, _) in BY_LIGHT_EFFECTS {
            if let Some(offset) = by_light_control_offset(effect) {
                target.performance[offset..offset + 2]
                    .copy_from_slice(&profile.performance[offset..offset + 2]);
            }
        }

        if let Err(error) = self.write_by_profile_changes(&current, &target) {
            match self.write_by_profile_changes(&target, &current) {
                Ok(()) => Err(error.context("предыдущие настройки подсветки восстановлены")),
                Err(rollback) => Err(error.context(format!(
                    "не удалось вернуть предыдущую подсветку: {rollback:#}"
                ))),
            }
        } else {
            Ok(())
        }
    }

    fn write_by_profile_changes(
        &self,
        current: &ByLightingProfile,
        target: &ByLightingProfile,
    ) -> Result<()> {
        if target.palette != current.palette {
            self.write_by_palette(&target.palette)?;
        }
        if target.key_colors != current.key_colors {
            self.link
                .write_by_block(BY_SET_KEY_COLORS, &target.key_colors)?;
        }
        if target.performance != current.performance {
            self.link
                .write_by_block(BY_SET_PERFORMANCE, &target.performance)?;
        }
        Ok(())
    }

    fn by_palette(&self) -> Result<Vec<u8>> {
        let data = self.call(BY_GET_PALETTE, &[])?;
        anyhow::ensure!(
            data.len() == BY_PALETTE_LEN,
            "неизвестный формат палитры BY"
        );
        Ok(data)
    }

    fn write_by_palette(&self, palette: &[u8]) -> Result<()> {
        self.link.write_by_block(BY_SET_PALETTE, palette)?;
        // A successful USB transfer does not mean the firmware stored the palette.
        if self.link.is_by_wired() {
            anyhow::ensure!(
                self.by_palette()? == palette,
                "клавиатура не сохранила палитру подсветки"
            );
        }
        Ok(())
    }

    fn by_lighting(&self) -> Result<ZoneLight> {
        self.by_lighting_from_block(&self.by_performance()?)
    }

    fn by_lighting_from_block(&self, settings: &[u8]) -> Result<ZoneLight> {
        let mode = u32::from(settings[BY_LIGHT_MODE]);
        let effect = if mode == 0 { 1 } else { mode };
        let (brightness, packed) = by_light_control_offset(effect)
            .map(|offset| (settings[offset], settings[offset + 1]))
            .unwrap_or_default();
        let color = if by_effect_has_color(effect) {
            let palette = self.by_palette()?;
            let start = effect as usize * 21;
            rgb_hex(palette[start], palette[start + 1], palette[start + 2])
        } else {
            rgb_hex(0, 0, 0)
        };
        Ok(ZoneLight {
            zone: "main".into(),
            effect,
            brightness: u32::from(brightness),
            speed: u32::from(packed >> 4),
            direction: 0,
            color_index: if packed & 0x0f == 7 { 255 } else { 0 },
            enabled: mode != 0,
            color,
        })
    }

    fn apply_by_lighting(&self, change: &LightingChange) -> Result<()> {
        anyhow::ensure!(
            change.zone == "main"
                && BY_LIGHT_EFFECTS
                    .iter()
                    .any(|(effect, _)| *effect == change.effect),
            "эффект или зона подсветки BY не поддерживаются"
        );
        let current_settings = self.by_performance()?;
        let mut settings = current_settings.clone();
        let effect = if change.enabled { change.effect } else { 0 };
        let mut palette = None;
        settings[BY_LIGHT_TYPE] = u8::from(effect == 21);
        settings[BY_LIGHT_MODE] = effect as u8;

        if let Some(offset) = by_light_control_offset(effect) {
            settings[offset] = change.brightness.clamp(1, 9) as u8;
            if effect != 1 {
                settings[offset + 1] =
                    (settings[offset + 1] & 0x0f) | (change.speed.clamp(1, 4) as u8) << 4;
            }
            if by_effect_has_color(effect) {
                let multi = change.color_index == 255;
                settings[offset + 1] = (settings[offset + 1] & 0xf0) | if multi { 7 } else { 0 };
                if !multi {
                    let mut data = self.by_palette()?;
                    let start = effect as usize * 21;
                    let (r, g, b) = hex_color(&change.color);
                    if data[start..start + 3] != [r, g, b] {
                        data[start..start + 3].copy_from_slice(&[r, g, b]);
                        palette = Some(data);
                    }
                }
            }
        }

        if let Some(data) = palette {
            self.write_by_palette(&data)?;
        }
        if settings != current_settings {
            self.link.write_by_block(BY_SET_PERFORMANCE, &settings)?;
        }
        Ok(())
    }

    pub fn lighting(&self, profile: u8) -> Result<Vec<ZoneLight>> {
        match self.family {
            Family::By => Ok(vec![self.by_lighting()?]),
            Family::Glw => {
                let c = self.func_config(profile)?;
                let mut zones = Vec::new();
                for (zone, start) in [("main", 8), ("side", 24), ("side2", 44)] {
                    let flags = if zone == "main" { start + 4 } else { start + 3 };
                    if c.len() < flags + 5 {
                        continue;
                    }
                    zones.push(ZoneLight {
                        zone: zone.to_string(),
                        effect: c[start] as u32,
                        brightness: c[start + 1] as u32,
                        speed: 4u32.saturating_sub(c[start + 2] as u32),
                        direction: if zone == "main" {
                            c[start + 3] as u32
                        } else {
                            0
                        },
                        color_index: c[flags + 1] as u32,
                        enabled: c[flags] == 0,
                        color: rgb_hex(c[flags + 2], c[flags + 3], c[flags + 4]),
                    });
                }
                Ok(zones)
            }
            Family::Qhw => {
                let config = self.call(cmd::GET_PROFILE_CONFIG, &[profile])?;
                let effects = [
                    ("main", config.get(4).copied().unwrap_or(0) as u32),
                    ("side", config.get(5).copied().unwrap_or(0) as u32),
                    ("side2", config.get(6).copied().unwrap_or(0) as u32),
                ];
                let mut zones = Vec::new();
                for (band, (zone, effect)) in effects.iter().enumerate() {
                    let index = (profile & 31) as u8 | (((band as u8) + 1) << 5);
                    let params = self
                        .call(cmd::GET_LIGHT_PARAMS, &[index, *effect as u8, 1])
                        .unwrap_or_default();
                    if params.len() < 8 {
                        continue;
                    }
                    zones.push(ZoneLight {
                        zone: zone.to_string(),
                        effect: *effect,
                        brightness: params[1] as u32,
                        speed: params[2] as u32,
                        direction: params[4] as u32,
                        color_index: params[3] as u32,
                        enabled: params[0] == 1,
                        color: rgb_hex(params[5], params[6], params[7]),
                    });
                }
                Ok(zones)
            }
        }
    }

    pub fn apply_lighting(&self, profile: u8, change: &LightingChange) -> Result<()> {
        let (r, g, b) = hex_color(&change.color);
        match self.family {
            Family::By => self.apply_by_lighting(change),
            Family::Glw => {
                let mut config = self.func_config(profile)?;
                let start = match change.zone.as_str() {
                    "main" => 8,
                    "side" => 24,
                    "side2" => 44,
                    other => anyhow::bail!("неизвестная зона подсветки: {other}"),
                };
                let flags = if start == 8 { start + 4 } else { start + 3 };
                if config.len() < flags + 5 {
                    anyhow::bail!("профиль не поддерживает эту зону подсветки");
                }
                config[start] = change.effect as u8;
                config[start + 1] = change.brightness as u8;
                config[start + 2] = (4u32.saturating_sub(change.speed)) as u8;
                if start == 8 {
                    config[start + 3] = change.direction as u8;
                }
                config[flags] = u8::from(!change.enabled);
                config[flags + 1] = change.color_index as u8;
                config[flags + 2..flags + 5].copy_from_slice(&[r, g, b]);
                self.write_func_config(profile, &config)
            }
            Family::Qhw => {
                let band = match change.zone.as_str() {
                    "main" => 1u8,
                    "side" => 2,
                    "side2" => 3,
                    other => anyhow::bail!("неизвестная зона подсветки: {other}"),
                };
                let index = (profile & 31) | (band << 5);
                let payload = [
                    index,
                    change.effect as u8,
                    if change.enabled { 1 } else { 0 },
                    change.brightness as u8,
                    change.speed as u8,
                    change.color_index as u8,
                    change.direction as u8,
                    r,
                    g,
                    b,
                ];
                let answer = self.call(cmd::SET_LIGHT_PARAMS, &payload)?;
                if answer.first() != Some(&0) {
                    anyhow::bail!("устройство отклонило настройку подсветки");
                }
                Ok(())
            }
        }
    }

    pub fn selected_effect_for(&self, profile: u8, zone: &str) -> Option<u32> {
        self.selected_effect(profile, zone)
    }

    pub fn by_key_palette(&self) -> Result<Vec<u8>> {
        anyhow::ensure!(
            self.supports_by_lighting(),
            "неизвестная матрица подсветки BY"
        );
        let bytes = self.call(BY_GET_KEY_COLORS, &[])?;
        anyhow::ensure!(
            bytes.len() == BY_KEY_COLORS_LEN,
            "неизвестный формат цветов клавиш BY"
        );
        Ok(bytes)
    }

    pub fn key_colors(&self, layer: u8, count: usize) -> Result<Vec<String>> {
        let len = (count.min(128) * 3).min(512);
        let bytes = match self.family {
            Family::By => {
                anyhow::ensure!(layer == 0, "у подсветки BY один набор цветов клавиш");
                let palette = self.by_key_palette()?;
                return Ok((0..count.min(BY_KEY_PLANE_LEN))
                    .map(|index| {
                        rgb_hex(
                            palette[index],
                            palette[index + BY_KEY_PLANE_LEN],
                            palette[index + 2 * BY_KEY_PLANE_LEN],
                        )
                    })
                    .collect());
            }
            Family::Glw => self
                .link
                .read(cmd::GET_KEY_COLORS, layer as u16 * 512, len)?,
            Family::Qhw => self.call(
                cmd::GET_REALTIME_LIGHT,
                &[layer, (len & 0xff) as u8, (len >> 8) as u8],
            )?,
        };
        let mut colors = Vec::with_capacity(len / 3);
        for chunk in bytes.chunks(3) {
            if chunk.len() < 3 {
                break;
            }
            colors.push(rgb_hex(chunk[0], chunk[1], chunk[2]));
        }
        Ok(colors)
    }

    pub fn set_key_colors(&self, layer: u8, entries: &[(u32, String)]) -> Result<()> {
        if self.family == Family::By {
            anyhow::ensure!(layer == 0, "у подсветки BY один набор цветов клавиш");
            let mut palette = self.by_key_palette()?;
            for &(index, ref color) in entries {
                let index = usize::try_from(index)?;
                anyhow::ensure!(
                    BY_G75_KEYS.get(index).is_some_and(|name| !name.is_empty()),
                    "нет клавиши BY с индексом {index}"
                );
                let (r, g, b) = hex_color(color);
                palette[index] = r;
                palette[index + BY_KEY_PLANE_LEN] = g;
                palette[index + 2 * BY_KEY_PLANE_LEN] = b;
            }
            if entries.is_empty() {
                return Ok(());
            }
            let mut settings = self.by_performance()?;
            self.link.write_by_block(BY_SET_KEY_COLORS, &palette)?;
            if settings[BY_LIGHT_TYPE] != 1 || settings[BY_LIGHT_MODE] != 21 {
                settings[BY_LIGHT_TYPE] = 1;
                settings[BY_LIGHT_MODE] = 21;
                self.link.write_by_block(BY_SET_PERFORMANCE, &settings)?;
            }
            return Ok(());
        }

        // Group consecutive indices into single 56-byte writes.
        let mut sorted: Vec<(u32, (u8, u8, u8))> = entries
            .iter()
            .map(|(index, color)| (*index, hex_color(color)))
            .collect();
        sorted.sort_by_key(|(index, _)| *index);
        let mut cursor = 0usize;
        let base = layer as u16 * 512;
        while cursor < sorted.len() {
            let start = sorted[cursor].0;
            let mut bytes = Vec::new();
            let mut last = start;
            while cursor < sorted.len() && sorted[cursor].0 == last && bytes.len() + 3 <= 56 {
                let (_, (r, g, b)) = sorted[cursor];
                bytes.extend_from_slice(&[r, g, b]);
                last += 1;
                cursor += 1;
            }
            self.link
                .write(cmd::SET_KEY_COLORS, base + (start as u16 * 3), &bytes)?;
        }
        Ok(())
    }

    pub fn battery_level(&self, profile: u8) -> Option<u8> {
        self.battery(profile).ok().map(|(level, _)| level)
    }
}

impl std::fmt::Debug for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Device")
            .field("identity", &self.identity)
            .field("family", &self.family)
            .finish()
    }
}

#[cfg(test)]
mod performance_tests {
    use super::*;

    #[test]
    fn by_performance_patch_preserves_unrelated_settings() {
        let original = [0x55; BY_PERFORMANCE_LEN];
        let mut block = original;
        let requested = PerformanceSettings {
            polling_rate: Some(PollingRate::Hz500),
            ultra_low_latency: Some(true),
            ..Default::default()
        };
        requested.patch_by_block(&mut block);
        assert_eq!(block[BY_POLLING_RATE], 2);
        assert_eq!(block[BY_LATENCY_SWITCH], 0);
        assert_eq!(PerformanceSettings::from_by_block(&block), requested);
        for index in 0..original.len() {
            if !matches!(index, BY_POLLING_RATE | BY_LATENCY_SWITCH) {
                assert_eq!(block[index], original[index]);
            }
        }

        PerformanceSettings {
            polling_rate: None,
            ultra_low_latency: Some(false),
            ..Default::default()
        }
        .patch_by_block(&mut block);
        assert_eq!(block[BY_POLLING_RATE], 2);
        assert_eq!(block[BY_LATENCY_SWITCH], 2);
    }

    #[test]
    fn by_sleep_timer_changes_only_its_byte_and_requires_readback() {
        let original = [0x55; BY_PERFORMANCE_LEN];
        for steps in [0, 1, 12, 40] {
            let requested = PerformanceSettings {
                sleep_timer: SleepTimer::from_steps(steps),
                ..Default::default()
            };
            let mut block = original;
            assert!(!requested.matches(PerformanceSettings::from_by_block(&block)));
            requested.patch_by_block(&mut block);
            assert_eq!(block[24], steps as u8);
            assert!(requested.matches(PerformanceSettings::from_by_block(&block)));
            block[24] = original[24];
            assert_eq!(block, original);
        }
        assert!(SleepTimer::from_steps(41).is_none());
    }

    #[test]
    fn usb_revision_retains_the_decimal_minor_digits() {
        assert_eq!(usb_revision_label(0x0500), "5.00");
        assert_eq!(usb_revision_label(0x0012), "0.12");
        assert_eq!(usb_revision_label(0x3001), "30.01");
        assert_eq!(usb_revision_label(0x01af), "0x01af");
    }
}

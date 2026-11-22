//! Remote MCHOSE CDN configuration: model catalog, firmware metadata and
//! per-model keyboard presets, matched by USB identity (VID/PID) exactly like
//! the reference hub (`cardList.json`, `keyboardConfig.json`,
//! `keyboardPreset.json`, all `{"__compressBase64__": <zip with data.json>}`).

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const CDN: &str = "https://cdn.mchose.com.cn/configCenter";
const CACHE_TTL_SECS: u64 = 6 * 60 * 60;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    #[serde(rename = "vendorId")]
    pub vendor_id: String,
    #[serde(rename = "productId")]
    pub product_id: String,
    #[serde(default)]
    pub priority: Option<i32>,
    #[serde(rename = "usagePage", default)]
    pub usage_page: Option<String>,
    #[serde(default)]
    pub usage: Option<String>,
}

impl Identity {
    pub fn vid(&self) -> u16 {
        parse_hex(&self.vendor_id)
    }
    pub fn pid(&self) -> u16 {
        parse_hex(&self.product_id)
    }
}

fn parse_hex(s: &str) -> u16 {
    u16::from_str_radix(
        s.trim().trim_start_matches("0x").trim_start_matches("0X"),
        16,
    )
    .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorVariant {
    #[serde(rename = "className", default)]
    pub class_name: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(rename = "deviceImage", default)]
    pub device_image: Option<String>,
    #[serde(default)]
    pub theme: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebdriverEnum {
    #[serde(rename = "deviceType", default)]
    pub device_type: Option<i32>,
    #[serde(rename = "subType", default)]
    pub sub_type: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Model {
    #[serde(default)]
    pub desc: Option<String>,
    #[serde(default)]
    pub identities: Vec<Identity>,
    #[serde(rename = "colorList", default)]
    pub color_list: Vec<ColorVariant>,
    #[serde(rename = "glbModelPath", default)]
    pub glb_model_path: Option<String>,
    #[serde(rename = "webdriverEnum", default)]
    pub webdriver_enum: Option<WebdriverEnum>,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct CardListDoc {
    data: Vec<Model>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogStatus {
    pub source: String,
    pub fetched_at: u64,
    pub offline: bool,
    pub models: usize,
    pub presets: usize,
    pub firmware_entries: usize,
}

impl CatalogStatus {
    pub fn is_stale(&self) -> bool {
        now().saturating_sub(self.fetched_at) >= CACHE_TTL_SECS
    }
}

#[derive(Debug, Clone)]
pub struct Catalog {
    pub models: Vec<Model>,
    pub firmware: serde_json::Map<String, Value>,
    pub presets: serde_json::Map<String, Value>,
    pub fetched_at: u64,
    pub offline: bool,
    cache_dir: PathBuf,
}

fn cache_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_CACHE_HOME") {
        PathBuf::from(dir).join("mchose-hub")
    } else if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(".cache/mchose-hub")
    } else {
        PathBuf::from("/tmp/mchose-hub")
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn decode_doc(raw: &str) -> Result<String> {
    let value: Value = serde_json::from_str(raw).context("некорректный JSON конфигурации")?;
    let Some(b64) = value.get("__compressBase64__").and_then(|v| v.as_str()) else {
        return Ok(raw.to_string());
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .context("не удалось декодировать base64 конфигурации")?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).context("некорректный zip")?;
    let index = archive.index_for_name("data.json").unwrap_or(0);
    let mut file = archive.by_index(index).context("в архиве нет data.json")?;
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok(text)
}

fn fetch_text(url: &str) -> Result<String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .user_agent("mchose-hub-rs/0.1 (Linux)")
        .build();
    let response = agent
        .get(url)
        .call()
        .with_context(|| format!("CDN недоступен: {url}"))?;
    if response.status() != 200 {
        anyhow::bail!("CDN ответил {} для {url}", response.status());
    }
    response
        .into_string()
        .context("не удалось прочитать ответ CDN")
}

fn fetch_doc(dir: &PathBuf, name: &str) -> Result<String> {
    let url = format!("{CDN}/custom/{name}.json");
    let raw = fetch_text(&url)?;
    let text = decode_doc(&raw)?;
    let _ = std::fs::write(dir.join(format!("{name}.data.json")), &text);
    Ok(text)
}

impl Catalog {
    pub fn load_cached() -> Option<Self> {
        let dir = cache_dir();
        let models_raw = std::fs::read_to_string(dir.join("cardList.data.json")).ok()?;
        let firmware_raw = std::fs::read_to_string(dir.join("keyboardConfig.data.json")).ok()?;
        let presets_raw = std::fs::read_to_string(dir.join("keyboardPreset.data.json")).ok()?;
        let models: CardListDoc = serde_json::from_str(&models_raw).ok()?;
        let firmware: serde_json::Map<String, Value> = serde_json::from_str(&firmware_raw).ok()?;
        let presets: serde_json::Map<String, Value> = serde_json::from_str(&presets_raw).ok()?;
        let fetched_at = std::fs::metadata(dir.join("cardList.data.json"))
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Some(Self {
            models: models.data,
            firmware,
            presets,
            fetched_at,
            offline: true,
            cache_dir: dir,
        })
    }

    pub fn refresh(dir: &PathBuf) -> Result<Self> {
        std::fs::create_dir_all(dir).ok();
        let mut errors = Vec::new();
        let read = |name: &str, errors: &mut Vec<String>| match fetch_doc(dir, name) {
            Ok(text) => Some(text),
            Err(error) => {
                errors.push(format!("{name}: {error}"));
                std::fs::read_to_string(dir.join(format!("{name}.data.json"))).ok()
            }
        };
        let cards = read("cardList", &mut errors);
        let firmware = read("keyboardConfig", &mut errors);
        let presets = read("keyboardPreset", &mut errors);
        if cards.is_none() || firmware.is_none() || presets.is_none() {
            anyhow::bail!("не удалось загрузить конфигурации: {}", errors.join("; "));
        }
        let cards: CardListDoc = serde_json::from_str(&cards.unwrap())?;
        let firmware: serde_json::Map<String, Value> = serde_json::from_str(&firmware.unwrap())?;
        let presets: serde_json::Map<String, Value> = serde_json::from_str(&presets.unwrap())?;
        Ok(Self {
            models: cards.data,
            firmware,
            presets,
            fetched_at: now(),
            offline: !errors.is_empty(),
            cache_dir: dir.clone(),
        })
    }

    pub fn status(&self) -> CatalogStatus {
        CatalogStatus {
            source: format!("{CDN}/custom/*.json"),
            fetched_at: self.fetched_at,
            offline: self.offline,
            models: self.models.len(),
            presets: self.presets.len(),
            firmware_entries: self.firmware.len(),
        }
    }

    /// Match a USB identity against `cardList` identities, like the reference
    /// hub does when deciding which model/document to load.
    pub fn match_model(&self, vid: u16, pid: u16) -> Option<&Model> {
        self.models.iter().find(|model| {
            model
                .identities
                .iter()
                .any(|identity| identity.vid() == vid && identity.pid() == pid)
        })
    }

    pub fn model_name(model: &Model) -> String {
        if let Some(name) = &model.name {
            return name.clone();
        }
        if let Some(desc) = &model.desc {
            return desc
                .split(['（', '('])
                .next()
                .unwrap_or(desc)
                .trim()
                .to_string();
        }
        "MCHOSE".to_string()
    }

    pub fn firmware_entry(&self, vid: u16, pid: u16) -> Option<&Value> {
        self.firmware
            .get(&format!("0x{vid:04X}_0x{pid:04X}"))
            .or_else(|| {
                let needle = format!("0x{vid:04X}_0x{pid:04X}");
                self.firmware
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(&needle))
                    .map(|(_, value)| value)
            })
    }

    /// Preset URL keyed `0xVID_0xPID:<firmware>`, exactly as the reference
    /// chooses the default-key/preset document for a model.
    pub fn preset_url(
        &self,
        vid: u16,
        pid: u16,
        firmware: Option<u16>,
    ) -> Option<(String, String)> {
        let prefix = format!("0x{vid:04X}_0x{pid:04X}");
        let mut best: Option<(u32, String, String)> = None;
        for (key, value) in &self.presets {
            let Some(url) = value.as_str() else { continue };
            let Some((identity, fw)) = key.split_once(':') else {
                continue;
            };
            if !identity.eq_ignore_ascii_case(&prefix) {
                continue;
            }
            let Ok(fw_value) = fw.parse::<u32>() else {
                continue;
            };
            let score = match firmware {
                Some(actual) if fw_value == actual as u32 => u32::MAX,
                Some(actual) if fw_value <= actual as u32 => fw_value,
                Some(_) => continue,
                None => fw_value,
            };
            if best.as_ref().map(|(s, _, _)| score > *s).unwrap_or(true) {
                best = Some((score, key.clone(), url.to_string()));
            }
        }
        best.map(|(_, key, url)| (key, url))
    }

    pub fn fetch_preset(&self, key: &str, url: &str) -> Result<Value> {
        let safe: String = key
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let cache_path = self.cache_dir.join(format!("preset_{safe}.json"));
        if let Ok(text) = std::fs::read_to_string(&cache_path) {
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                return Ok(value);
            }
        }
        let text = fetch_text(url)?;
        let value: Value = serde_json::from_str(&text).context("некорректный JSON пресета")?;
        let _ = std::fs::write(cache_path, &text);
        Ok(value)
    }
}

pub fn cache_directory() -> PathBuf {
    cache_dir()
}

/// Compact per-key description derived from the remote preset.
#[derive(Debug, Clone, Serialize)]
pub struct PresetKey {
    pub index: u32,
    pub name: String,
    pub key_type: u32,
}

pub fn preset_keys(preset: &Value) -> Vec<PresetKey> {
    let mut out = Vec::new();
    let Some(layers) = preset.get("allDefaultKeys").and_then(|v| v.as_array()) else {
        return out;
    };
    let Some(layer) = layers.first().and_then(|v| v.as_array()) else {
        return out;
    };
    for key in layer {
        let index = key.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let name = key
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let key_type = key.get("type").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        out.push(PresetKey {
            index,
            name,
            key_type,
        });
    }
    out.sort_by_key(|k| k.index);
    out
}

pub fn model_supported_devices(catalog: &Catalog) -> HashMap<(u16, u16), String> {
    let mut map = HashMap::new();
    for model in &catalog.models {
        let name = Catalog::model_name(model);
        for identity in &model.identities {
            map.entry((identity.vid(), identity.pid()))
                .or_insert_with(|| name.clone());
        }
    }
    map
}

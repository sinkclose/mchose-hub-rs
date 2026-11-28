//! Background worker: owns the HID session and the CDN catalog so the UI
//! thread never blocks on USB or network I/O.

use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::by_profiles;
use crate::catalog::{self, Catalog, CatalogStatus, Model, PresetKey};
use crate::device::{
    BaseState, ByLightingProfile, Device, DeviceIdentity, FirmwareInfo, LightingChange, PerformanceSettings,
    ZoneLight, BY_G75_KEYS,
};
use crate::hid;
use crate::permissions::{self, PermissionReport};
use crate::protocol::{Family, FrameLog};
use crate::tray::{self, BatteryStatus, Shell};

const SYNC_INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone, Serialize)]
pub struct DeviceRow {
    pub vid: u16,
    pub pid: u16,
    pub vid_hex: String,
    pub pid_hex: String,
    pub name: String,
    pub node: String,
    pub accessible: bool,
    pub model_name: Option<String>,
    pub model_image: Option<String>,
    pub usage_page: Option<u16>,
    pub by_wired: bool,
}

#[derive(Clone, Serialize)]
pub struct StatusDto {
    pub devices: Vec<DeviceRow>,
    pub permission: PermissionReport,
    pub catalog: Option<CatalogStatus>,
}

#[derive(Clone)]
pub struct ProfilesDto {
    pub active: u8,
    pub length: u8,
    pub order: Vec<u8>,
    pub names: Vec<String>,
}

#[derive(Clone)]
pub struct ModelDto {
    pub name: String,
    pub desc: Option<String>,
    pub images: Vec<String>,
}

#[derive(Clone)]
pub struct Snapshot {
    pub identity: DeviceIdentity,
    pub family: Family,
    pub firmware: Option<FirmwareInfo>,
    pub base: Option<BaseState>,
    pub active: u8,
    pub profiles: ProfilesDto,
    pub by_profiles: Option<Vec<String>>,
    pub lighting: Vec<ZoneLight>,
    pub performance: Option<PerformanceSettings>,
    pub model: ModelDto,
    pub keys: Vec<PresetKey>,
    pub key_layers: usize,
    pub preset_key: Option<String>,
    pub preset_url: Option<String>,
    pub preset_cached: bool,
    pub feat_support: Option<Value>,
    pub precision: Option<Value>,
    pub switch_options: Option<Value>,
}

pub enum Job {
    Scan,
    Connect(String),
    RefreshCatalog,
    Sync,
    LoadImage(String),
    ReadKeys {
        layer: u8,
        count: usize,
    },
    ApplyLighting {
        profile: u8,
        change: LightingChange,
    },
    SetKeys {
        layer: u8,
        entries: Vec<(u32, String)>,
    },
    ApplyPerformance(PerformanceSettings),
    SwitchProfile(u8),
    RenameProfile {
        profile: u8,
        slot: usize,
        name: String,
    },
    SaveByProfile(String),
    ApplyByProfile(usize),
    CalibrationStart {
        color: String,
    },
    CalibrationShow(String),
    CalibrationRestore(Box<ByLightingProfile>),
    RenameByProfile {
        index: usize,
        name: String,
    },
    InstallRule {
        vid: u16,
        pid: u16,
        name: String,
    },
    ReadLog,
}

pub enum Evt {
    Status(StatusDto),
    Device(Box<Snapshot>),
    Disconnected,
    SyncDone,
    Lighting(Vec<ZoneLight>),
    Performance(PerformanceSettings),
    Keys(Vec<String>),
    CalibrationBackup(Box<ByLightingProfile>),
    CalibrationRestored(bool),
    Log(Vec<FrameLog>),
    Image { url: String, bytes: Vec<u8> },
    Catalog(CatalogStatus),
    Busy(bool),
    Toast(String),
    Error(String),
}

struct Session {
    device: Device,
    model: Option<Model>,
    preset: Option<Value>,
    preset_key: Option<String>,
    preset_url: Option<String>,
    active: u8,
}

struct Worker {
    shell: Arc<Shell>,
    tx: Sender<Evt>,
    tray: Sender<BatteryStatus>,
    catalog: Option<Catalog>,
    session: Option<Session>,
    log: Arc<Mutex<VecDeque<FrameLog>>>,
}

pub fn spawn(shell: Arc<Shell>) -> (Sender<Job>, Receiver<Evt>) {
    let (job_tx, job_rx) = channel::<Job>();
    let (evt_tx, evt_rx) = channel::<Evt>();
    let log = Arc::new(Mutex::new(VecDeque::new()));
    thread::Builder::new()
        .name("mchose-worker".into())
        .spawn(move || {
            let mut worker = Worker {
                tray: tray::spawn(shell.clone()),
                shell,
                tx: evt_tx,
                catalog: Catalog::load_cached(),
                session: None,
                log,
            };
            let mut next_sync = Instant::now() + SYNC_INTERVAL;
            loop {
                let remaining = next_sync.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    let job = if worker.session.is_some() {
                        Job::Sync
                    } else {
                        Job::Scan
                    };
                    worker.handle(job);
                    worker.shell.repaint();
                    next_sync = Instant::now() + SYNC_INTERVAL;
                }
                match job_rx.recv_timeout(next_sync.saturating_duration_since(Instant::now())) {
                    Ok(job) => {
                        let syncs =
                            matches!(job, Job::Sync | Job::Connect(_) | Job::RefreshCatalog);
                        worker.handle(job);
                        worker.shell.repaint();
                        if syncs {
                            next_sync = Instant::now() + SYNC_INTERVAL;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .expect("не удалось запустить рабочий поток");
    (job_tx, evt_rx)
}

fn fetch_image(url: &str) -> Option<Vec<u8>> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .user_agent("mchose-hub-rs/0.1 (Linux)")
        .build();
    let response = agent.get(url).call().ok()?;
    if response.status() != 200 {
        return None;
    }
    let mut bytes = Vec::new();
    use std::io::Read;
    response.into_reader().read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

impl Worker {
    fn error(&self, message: impl Into<String>) {
        let _ = self.tx.send(Evt::Error(message.into()));
    }

    fn toast(&self, message: impl Into<String>) {
        let _ = self.tx.send(Evt::Toast(message.into()));
    }

    fn handle(&mut self, job: Job) {
        let foreground = !matches!(
            job,
            Job::Scan | Job::Sync | Job::ReadLog | Job::LoadImage(_)
        );
        if foreground {
            let _ = self.tx.send(Evt::Busy(true));
            self.shell.repaint();
        }
        match job {
            Job::Scan => self.send_status(),
            Job::RefreshCatalog => {
                match Catalog::refresh(&catalog::cache_directory()) {
                    Ok(catalog) => {
                        let status = catalog.status();
                        self.catalog = Some(catalog);
                        let _ = self.tx.send(Evt::Catalog(status));
                        self.update_catalog_metadata();
                        self.sync();
                        self.toast("Каталог загружен");
                    }
                    Err(error) => self.error(format!("Каталог: {error}")),
                }
                self.send_status();
            }
            Job::Connect(node) => {
                let result = self.connect(&node);
                match result {
                    Ok(()) => {
                        self.send_status();
                        self.sync();
                    }
                    Err(error) => self.error(format!("{error:#}")),
                }
            }
            Job::Sync => {
                self.sync();
                let _ = self.tx.send(Evt::SyncDone);
            }
            Job::ReadKeys { layer, count } => {
                if let Some(session) = &self.session {
                    match session.device.key_colors(layer, count) {
                        Ok(colors) => {
                            let _ = self.tx.send(Evt::Keys(colors));
                        }
                        Err(error) => self.error(format!("Чтение цветов: {error:#}")),
                    }
                }
            }
            Job::ApplyLighting { profile, change } => {
                if let Some(session) = &self.session {
                    match session.device.apply_lighting(profile, &change) {
                        Ok(()) => {
                            if let Ok(lighting) = session.device.lighting(profile) {
                                let _ = self.tx.send(Evt::Lighting(lighting));
                            }
                            self.toast("Подсветка применена");
                        }
                        Err(error) => self.error(format!("Подсветка: {error:#}")),
                    }
                }
            }
            Job::SetKeys { layer, entries } => {
                if let Some(session) = &self.session {
                    match session.device.set_key_colors(layer, &entries) {
                        Ok(()) => {
                            if let Ok(colors) = session.device.key_colors(layer, 128) {
                                let _ = self.tx.send(Evt::Keys(colors));
                            }
                            if session.device.family == Family::By {
                                if let Ok(lighting) = session.device.lighting(0) {
                                    let _ = self.tx.send(Evt::Lighting(lighting));
                                }
                            }
                            self.toast(format!("Записано клавиш: {}", entries.len()));
                        }
                        Err(error) => self.error(format!("Цвета клавиш: {error:#}")),
                    }
                }
            }
            Job::ApplyPerformance(change) => {
                let result = self
                    .session
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("клавиатура отключена"))
                    .and_then(|session| session.device.apply_performance(change));
                match result {
                    Ok(performance) => {
                        let _ = self.tx.send(Evt::Performance(performance));
                        self.toast("Расширенные настройки сохранены");
                    }
                    Err(error) => self.error(format!("Расширенные настройки: {error:#}")),
                }
            }
            Job::SwitchProfile(index) => {
                if let Some(session) = &self.session {
                    match session.device.switch_profile(index) {
                        Ok(()) => {
                            thread::sleep(Duration::from_millis(150));
                            self.sync();
                            self.toast(format!("Активен профиль {}", index + 1));
                        }
                        Err(error) => self.error(format!("Профиль: {error:#}")),
                    }
                }
            }
            Job::RenameProfile {
                profile,
                slot,
                name,
            } => {
                if let Some(session) = &self.session {
                    match session.device.set_profile_name(profile, slot, &name) {
                        Ok(()) => {
                            self.toast("Имя профиля сохранено");
                            self.sync();
                        }
                        Err(error) => self.error(format!("Имя профиля: {error:#}")),
                    }
                }
            }
            Job::SaveByProfile(name) => {
                self.edit_by_profiles(
                    |device| by_profiles::save(name, device.capture_by_profile()?),
                    "Профиль сохранён",
                );
            }
            Job::RenameByProfile { index, name } => {
                self.edit_by_profiles(|_| by_profiles::rename(index, name), "Профиль переименован");
            }
            Job::ApplyByProfile(index) => {
                self.edit_by_profiles(
                    |device| {
                        let profiles = by_profiles::load()?;
                        let profile = profiles
                            .get(index)
                            .ok_or_else(|| anyhow::anyhow!("профиль не найден"))?;
                        device.apply_by_profile(&profile.lighting)
                    },
                    "Профиль применён",
                );
            }
            Job::CalibrationStart { color } => {
                let result = self.calibration_device().and_then(|device| {
                    let backup = device.capture_by_profile()?;
                    let _ = self.tx.send(Evt::CalibrationBackup(Box::new(backup)));
                    solid_color(device, &color)
                });
                if let Err(error) = result {
                    self.error(format!("Калибровка: {error:#}"));
                }
            }
            Job::CalibrationShow(color) => {
                let result = self
                    .calibration_device()
                    .and_then(|device| solid_color(device, &color));
                if let Err(error) = result {
                    self.error(format!("Калибровка: {error:#}"));
                }
            }
            Job::CalibrationRestore(profile) => {
                let result = self
                    .calibration_device()
                    .and_then(|device| device.apply_by_profile(&profile));
                let restored = result.is_ok();
                let _ = self.tx.send(Evt::CalibrationRestored(restored));
                match result {
                    Ok(()) => {
                        self.sync();
                        self.toast("Подсветка восстановлена");
                    }
                    Err(error) => self.error(format!("Не удалось вернуть подсветку: {error:#}")),
                }
            }
            Job::InstallRule { vid, pid, name } => {
                match permissions::install(vid, pid, &name) {
                    Ok(message) => self.toast(message),
                    Err(error) => self.error(format!("{error:#}")),
                }
                self.send_status();
            }
            Job::ReadLog => {
                let frames = self
                    .log
                    .lock()
                    .map(|log| log.iter().cloned().collect())
                    .unwrap_or_default();
                let _ = self.tx.send(Evt::Log(frames));
            }
            Job::LoadImage(url) => {
                let tx = self.tx.clone();
                let shell = self.shell.clone();
                thread::spawn(move || {
                    let bytes = fetch_image(&url).unwrap_or_default();
                    let _ = tx.send(Evt::Image { url, bytes });
                    shell.repaint();
                });
            }
        }
        if foreground {
            let _ = self.tx.send(Evt::Busy(false));
        }
    }

    fn calibration_device(&self) -> anyhow::Result<&Device> {
        self.session
            .as_ref()
            .map(|session| &session.device)
            .filter(|device| device.supports_by_lighting())
            .ok_or_else(|| anyhow::anyhow!("клавиатура BY отключена"))
    }

    fn edit_by_profiles(
        &mut self,
        operation: impl FnOnce(&Device) -> anyhow::Result<()>,
        success: &str,
    ) {
        let result = self
            .session
            .as_ref()
            .filter(|session| session.device.supports_by_lighting())
            .ok_or_else(|| anyhow::anyhow!("клавиатура BY отключена"))
            .and_then(|session| operation(&session.device));
        match result {
            Ok(()) => {
                self.sync();
                self.toast(success);
            }
            Err(error) => self.error(format!("Профиль BY: {error:#}")),
        }
    }

    fn send_status(&mut self) {
        let catalog = self.catalog.clone();
        let mut devices = Vec::new();
        for device in hid::enumerate() {
            if !device.is_control_candidate() {
                continue;
            }
            let model = catalog
                .as_ref()
                .and_then(|c| c.match_model(device.vid, device.pid));
            devices.push(DeviceRow {
                vid: device.vid,
                pid: device.pid,
                vid_hex: device.vendor_hex(),
                pid_hex: device.product_hex(),
                name: device.name.clone(),
                node: device.node.clone(),
                accessible: hid::can_open(&device.path),
                model_name: model.map(Catalog::model_name),
                model_image: model.and_then(|m| {
                    m.color_list
                        .first()
                        .and_then(|c| c.device_image.clone().or_else(|| c.image.clone()))
                }),
                usage_page: device.usage_page,
                by_wired: device.by_wired,
            });
        }
        let status = StatusDto {
            devices,
            permission: permissions::report(),
            catalog: catalog.map(|c| c.status()),
        };
        let _ = self.tx.send(Evt::Status(status));
    }

    fn connect(&mut self, node: &str) -> anyhow::Result<()> {
        let target = hid::enumerate()
            .into_iter()
            .find(|d| d.node == node && d.is_control_candidate())
            .ok_or_else(|| anyhow::anyhow!("hidraw {node} не найден"))?;
        if !hid::can_open(&target.path) {
            anyhow::bail!("нет доступа к {}", target.path);
        }
        let family = if target.is_by_receiver() || target.by_wired {
            Family::By
        } else {
            hid::probe_family(&target.path, self.log.clone())
                .ok_or_else(|| anyhow::anyhow!("устройство не ответило по протоколу GLW или QHW"))?
        };
        let identity = DeviceIdentity {
            vid: target.vid,
            pid: target.pid,
            vid_hex: target.vendor_hex(),
            pid_hex: target.product_hex(),
            name: target.name.clone(),
            serial: target.serial.clone(),
            path: target.path.clone(),
            usb_revision: target.usb_revision(),
        };
        let mut device = Device::open(
            &target.path,
            identity,
            family,
            target.by_wired,
            self.log.clone(),
        )?;
        if family == Family::By {
            if let Some(model) = device.by_model()? {
                device.identity.name = model.into();
            } else if target.by_wired {
                anyhow::bail!("неизвестная модель проводной клавиатуры BY");
            }
        }
        self.session = Some(Session {
            device,
            model: None,
            preset: None,
            preset_key: None,
            preset_url: None,
            active: 0,
        });
        self.update_catalog_metadata();
        Ok(())
    }

    fn update_catalog_metadata(&mut self) {
        let (Some(catalog), Some(session)) = (&self.catalog, &mut self.session) else {
            return;
        };
        let vid = session.device.identity.vid;
        let pid = session.device.identity.pid;
        if session.device.family == Family::By {
            session.model = catalog
                .models
                .iter()
                .find(|model| {
                    let name = Catalog::model_name(model);
                    let name = name.strip_prefix("MCHOSE ").unwrap_or(&name);
                    session.device.identity.name.strip_prefix("MCHOSE ") == Some(name)
                })
                .cloned();
            return;
        }
        session.model = catalog.match_model(vid, pid).cloned();
        let firmware = session
            .device
            .firmware()
            .ok()
            .and_then(|f| f.preset_version());
        if let Some((key, url)) = catalog.preset_url(vid, pid, firmware) {
            if session.preset.is_some()
                && session.preset_key.as_ref() == Some(&key)
                && session.preset_url.as_ref() == Some(&url)
            {
                return;
            }
            session.preset = catalog.fetch_preset(&key, &url).ok();
            session.preset_key = Some(key);
            session.preset_url = Some(url);
        }
    }

    fn sync(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        if !session.device.is_alive()
            || !std::path::Path::new(&session.device.identity.path).exists()
        {
            self.session = None;
            let _ = self.tray.send(BatteryStatus::default());
            let _ = self.tx.send(Evt::Disconnected);
            self.send_status();
            return;
        }
        let firmware = session.device.firmware().ok();
        let base = session.device.base_state(0).ok();
        if let Some(base) = &base {
            session.active = base.active_profile;
        }
        let active = session.active;
        let profiles = ProfilesDto {
            active,
            length: base.as_ref().map(|b| b.profile_length).unwrap_or(1),
            order: base
                .as_ref()
                .map(|b| b.profile_order.clone())
                .unwrap_or_default(),
            names: if session.device.family == Family::By {
                Vec::new()
            } else {
                session.device.profile_names(active).unwrap_or_default()
            },
        };
        let has_by_keys = session.device.supports_by_lighting();
        let (performance, lighting) = if has_by_keys {
            session
                .device
                .performance_and_lighting()
                .ok()
                .map(|(performance, lighting)| (Some(performance), lighting))
                .unwrap_or_default()
        } else {
            (None, session.device.lighting(active).unwrap_or_default())
        };
        let preset = session.preset.as_ref();
        let keys = if has_by_keys {
            BY_G75_KEYS
                .iter()
                .enumerate()
                .filter(|(_, name)| !name.is_empty())
                .map(|(index, name)| PresetKey {
                    index: index as u32,
                    name: (*name).into(),
                    key_type: 0,
                })
                .collect()
        } else {
            preset.map(catalog::preset_keys).unwrap_or_default()
        };
        let model = match &session.model {
            Some(model) => ModelDto {
                name: Catalog::model_name(model),
                desc: model.desc.clone(),
                images: model
                    .color_list
                    .iter()
                    .filter_map(|c| c.device_image.clone().or_else(|| c.image.clone()))
                    .collect(),
            },
            None => ModelDto {
                name: session.device.identity.name.clone(),
                desc: None,
                images: Vec::new(),
            },
        };
        let snapshot = Snapshot {
            identity: session.device.identity.clone(),
            family: session.device.family,
            firmware,
            base,
            active,
            profiles,
            by_profiles: has_by_keys.then(|| {
                by_profiles::load()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|profile| profile.name)
                    .collect()
            }),
            lighting,
            performance,
            model,
            keys,
            key_layers: if has_by_keys {
                1
            } else {
                preset
                    .and_then(|p| p.get("allDefaultKeys"))
                    .and_then(Value::as_array)
                    .map_or(0, |layers| layers.len().min(16))
            },
            preset_key: session.preset_key.clone(),
            preset_url: session.preset_url.clone(),
            preset_cached: preset.is_some(),
            feat_support: preset.and_then(|p| p.get("featSupport")).cloned(),
            precision: preset.and_then(|p| p.get("precision")).cloned(),
            switch_options: preset.and_then(|p| p.get("switchOptions")).cloned(),
        };
        let _ = self.tray.send(BatteryStatus {
            model: Some(snapshot.model.name.clone()),
            percent: snapshot
                .base
                .as_ref()
                .and_then(|base| base.battery)
                .filter(|level| *level <= 100),
            charging: snapshot
                .base
                .as_ref()
                .and_then(|base| base.charging)
                .unwrap_or(false),
        });
        let _ = self.tx.send(Evt::Device(Box::new(snapshot)));
    }
}

fn solid_color(device: &Device, color: &str) -> anyhow::Result<()> {
    let entries: Vec<_> = crate::device::BY_G75_KEYS
        .iter()
        .enumerate()
        .filter(|(_, name)| !name.is_empty())
        .map(|(index, _)| (index as u32, color.to_owned()))
        .collect();
    device.set_key_colors(0, &entries)
}

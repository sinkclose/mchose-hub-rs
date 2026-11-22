//! hidraw enumeration and access checks (no libusb/udev dependency).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, serde::Serialize)]
pub struct HidrawDevice {
    pub path: String,
    pub node: String,
    pub vid: u16,
    pub pid: u16,
    pub name: String,
    pub serial: Option<String>,
    pub usage_page: Option<u16>,
    pub usage: Option<u16>,
}

impl HidrawDevice {
    pub fn is_by_receiver(&self) -> bool {
        (self.vid, self.pid) == (0x41e4, 0x2001)
    }

    pub fn is_control_candidate(&self) -> bool {
        is_mchose_vendor(self.vid)
            && (!self.is_by_receiver() || (self.usage_page, self.usage) == (Some(0xff02), Some(2)))
    }

    pub fn vendor_hex(&self) -> String {
        format!("{:04x}", self.vid)
    }
    pub fn product_hex(&self) -> String {
        format!("{:04x}", self.pid)
    }
}

fn read_uevent(dir: &Path) -> Option<(u16, u16, String)> {
    let text = fs::read_to_string(dir.join("uevent")).ok()?;
    let mut vid = 0u16;
    let mut pid = 0u16;
    let mut name = String::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("HID_ID=") {
            let parts: Vec<&str> = rest.split(':').collect();
            if parts.len() == 3 {
                vid = u16::from_str_radix(parts[1].trim_start_matches('0'), 16).unwrap_or(0);
                pid = u16::from_str_radix(parts[2].trim_start_matches('0'), 16).unwrap_or(0);
            }
        } else if let Some(rest) = line.strip_prefix("HID_NAME=") {
            name = rest.to_string();
        }
    }
    Some((vid, pid, name))
}

fn read_uniq(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join("uevent")).ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix("HID_UNIQ=").map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
}

/// Minimal HID report-descriptor walker: returns the first Application
/// collection usage page/usage.
fn parse_usage(dir: &Path) -> (Option<u16>, Option<u16>) {
    let Ok(bytes) = fs::read(dir.join("report_descriptor")) else {
        return (None, None);
    };
    let mut i = 0usize;
    let mut usage_page: Option<u16> = None;
    let mut usage: Option<u16> = None;
    while i < bytes.len() {
        let prefix = bytes[i];
        if prefix == 0xFE {
            // long item
            if i + 2 >= bytes.len() {
                break;
            }
            let size = bytes[i + 1] as usize;
            i += 3 + size;
            continue;
        }
        let size = match prefix & 0x03 {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 4,
        };
        let item_type = (prefix >> 2) & 0x03;
        let tag = (prefix >> 4) & 0x0F;
        if i + 1 + size > bytes.len() {
            break;
        }
        let data = &bytes[i + 1..i + 1 + size];
        let value = |d: &[u8]| -> u32 {
            let mut v = 0u32;
            for (n, b) in d.iter().enumerate() {
                v |= (*b as u32) << (8 * n);
            }
            v
        };
        if item_type == 0 {
            // main item
            if tag == 0x0A {
                return (usage_page, usage);
            }
        } else if item_type == 1 {
            // global
            if tag == 0x00 {
                usage_page = Some(value(data) as u16);
            }
        } else if item_type == 2 && tag == 0x00 {
            usage = Some(value(data) as u16);
        }
        i += 1 + size;
    }
    (usage_page, usage)
}

pub fn enumerate() -> Vec<HidrawDevice> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/hidraw") else {
        return out;
    };
    for entry in entries.flatten() {
        let node = entry.file_name().to_string_lossy().to_string();
        let device_dir = entry.path().join("device");
        let Some((vid, pid, name)) = read_uevent(&device_dir) else {
            continue;
        };
        if vid == 0 || pid == 0 {
            continue;
        }
        let (usage_page, usage) = parse_usage(&device_dir);
        out.push(HidrawDevice {
            path: format!("/dev/{node}"),
            node: node.clone(),
            vid,
            pid,
            name,
            serial: read_uniq(&device_dir),
            usage_page,
            usage,
        });
    }
    out.sort_by_key(|d| (d.vid, d.pid, d.node.clone()));
    out
}

pub fn is_mchose_vendor(vid: u16) -> bool {
    vid == 0x41E4 || vid == 0x3837 || vid == 0x19F5
}

/// Returns true when the node can be opened read+write by this user.
pub fn can_open(path: &str) -> bool {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .is_ok()
}

pub fn device_path(node: &str) -> PathBuf {
    PathBuf::from(node)
}

/// Quick probe used to find the vendor control collection: send a GLW/QHW
/// `getInfo`/`getBaseInfo` and keep the interface that answers.
pub fn probe_family(
    path: &str,
    log: std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<crate::protocol::FrameLog>>>,
) -> Option<crate::protocol::Family> {
    for family in [crate::protocol::Family::Glw, crate::protocol::Family::Qhw] {
        let Ok(link) = crate::protocol::HidLink::open(path, family, log.clone()) else {
            continue;
        };
        let probe = match family {
            crate::protocol::Family::Glw => link.read(crate::protocol::cmd::GET_INFO, 0, 56),
            crate::protocol::Family::Qhw => {
                link.transact(crate::protocol::cmd::GET_BASE_INFO, 0, &[])
            }
            crate::protocol::Family::By => unreachable!("BY receiver is identified separately"),
        };
        if probe.map(|p| !p.is_empty()).unwrap_or(false) {
            return Some(family);
        }
    }
    None
}

pub fn read_file_head(path: &str, n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    if let Ok(mut f) = fs::File::open(path) {
        let mut buf = vec![0u8; n];
        if let Ok(read) = f.read(&mut buf) {
            out.extend_from_slice(&buf[..read]);
        }
    }
    out
}

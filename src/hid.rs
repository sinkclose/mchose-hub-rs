//! hidraw enumeration and access checks (no libusb/udev dependency).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::protocol::{BY_WIRED_REPORT_ID, BY_WIRED_REPORT_LEN};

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
    pub by_wired: bool,
}

impl HidrawDevice {
    pub fn usb_revision(&self) -> Option<u16> {
        let device = Path::new("/sys/class/hidraw").join(&self.node).join("device");
        let device = fs::canonicalize(device).ok()?;
        for parent in device.ancestors() {
            let Ok(vid) = fs::read_to_string(parent.join("idVendor")) else {
                continue;
            };
            let pid = fs::read_to_string(parent.join("idProduct")).ok()?;
            if u16::from_str_radix(vid.trim(), 16).ok()? != self.vid
                || u16::from_str_radix(pid.trim(), 16).ok()? != self.pid
            {
                return None;
            }
            let revision = fs::read_to_string(parent.join("bcdDevice")).ok()?;
            return u16::from_str_radix(revision.trim(), 16).ok();
        }
        None
    }

    pub fn is_by_receiver(&self) -> bool {
        (self.vid, self.pid) == (0x41e4, 0x2001)
    }

    pub fn is_control_candidate(&self) -> bool {
        self.by_wired
            || (is_mchose_vendor(self.vid)
                && (!self.is_by_receiver()
                    || (self.usage_page, self.usage) == (Some(0xff02), Some(2))))
    }

    pub fn vendor_hex(&self) -> String {
        format!("{:04x}", self.vid)
    }
    pub fn product_hex(&self) -> String {
        format!("{:04x}", self.pid)
    }
}

fn read_uevent(dir: &Path) -> Option<(u16, u16, u16, String)> {
    let text = fs::read_to_string(dir.join("uevent")).ok()?;
    let mut bus = 0u16;
    let mut vid = 0u16;
    let mut pid = 0u16;
    let mut name = String::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("HID_ID=") {
            let parts: Vec<&str> = rest.split(':').collect();
            if parts.len() == 3 {
                bus = u16::from_str_radix(parts[0], 16).ok()?;
                vid = u16::from_str_radix(parts[1], 16).ok()?;
                pid = u16::from_str_radix(parts[2], 16).ok()?;
            }
        } else if let Some(rest) = line.strip_prefix("HID_NAME=") {
            name = rest.to_string();
        }
    }
    Some((bus, vid, pid, name))
}

fn read_uniq(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join("uevent")).ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix("HID_UNIQ=").map(|s| s.to_string()))
        .filter(|s| !s.is_empty())
}

pub fn by_wired_usage_page(vid: u16, pid: u16) -> Option<u16> {
    match (vid, pid) {
        (0x258a, 0x010c) => Some(0xff00),
        (0x3554, 0xfa09) => Some(0xff04),
        _ => None,
    }
}

#[derive(Clone, Copy, Default)]
struct ReportGlobals {
    usage_page: Option<u16>,
    report_id: u32,
    report_size: u32,
    report_count: u32,
}

/// BY's vendor Feature report may follow keyboard and media collections.
fn parse_descriptor(bytes: &[u8], by_usage_page: Option<u16>) -> (Option<u16>, Option<u16>, bool) {
    let mut i = 0usize;
    let mut globals = ReportGlobals::default();
    let mut stack = Vec::new();
    let mut usage: Option<(u32, usize)> = None;
    let mut first_application = (None, None);
    let mut depth = 0usize;
    let mut by_collection = false;
    let mut feature_bits = 0u32;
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
        let mut data = [0; 4];
        data[..size].copy_from_slice(&bytes[i + 1..i + 1 + size]);
        let value = u32::from_le_bytes(data);
        match (item_type, tag) {
            (0, 0x0a) => {
                let page = usage
                    .filter(|&(_, size)| size == 4)
                    .map(|(usage, _)| (usage >> 16) as u16)
                    .or(globals.usage_page);
                if value == 1 && first_application.0.is_none() {
                    first_application = (page, usage.map(|(usage, _)| usage as u16));
                    if by_usage_page.is_none() {
                        break;
                    }
                }
                if depth == 0 {
                    by_collection = value == 1 && by_usage_page.is_some() && page == by_usage_page;
                }
                depth += 1;
            }
            (0, 0x0b) if by_collection && globals.report_id == u32::from(BY_WIRED_REPORT_ID) => {
                feature_bits = feature_bits
                    .saturating_add(globals.report_size.saturating_mul(globals.report_count));
            }
            (0, 0x0c) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    by_collection = false;
                }
            }
            (1, 0) => globals.usage_page = Some(value as u16),
            (1, 7) => globals.report_size = value,
            (1, 8) => globals.report_id = value,
            (1, 9) => globals.report_count = value,
            (1, 10) => stack.push(globals),
            (1, 11) => {
                if let Some(previous) = stack.pop() {
                    globals = previous;
                }
            }
            (2, 0) => usage = Some((value, size)),
            _ => {}
        }
        if item_type == 0 {
            usage = None;
        }
        i += 1 + size;
    }
    let by_wired = feature_bits == ((BY_WIRED_REPORT_LEN - 1) * 8) as u32;
    (first_application.0, first_application.1, by_wired)
}

pub fn enumerate() -> Vec<HidrawDevice> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/class/hidraw") else {
        return out;
    };
    for entry in entries.flatten() {
        let node = entry.file_name().to_string_lossy().to_string();
        let device_dir = entry.path().join("device");
        let Some((bus, vid, pid, name)) = read_uevent(&device_dir) else {
            continue;
        };
        if vid == 0 || pid == 0 {
            continue;
        }
        let by_usage_page = if bus == 3 {
            by_wired_usage_page(vid, pid)
        } else {
            None
        };
        let descriptor = fs::read(device_dir.join("report_descriptor")).unwrap_or_default();
        let (usage_page, usage, by_wired) = parse_descriptor(&descriptor, by_usage_page);
        out.push(HidrawDevice {
            path: format!("/dev/{node}"),
            node: node.clone(),
            vid,
            pid,
            name,
            serial: read_uniq(&device_dir),
            usage_page,
            usage,
            by_wired,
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
        let Ok(link) = crate::protocol::HidLink::open(path, family, false, log.clone()) else {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_feature_report_after_non_vendor_collections() {
        let wire = by_wired_usage_page(0x258a, 0x010c);
        let media = [0x05, 0x0c, 0x09, 1, 0xa1, 1, 0xc0];
        let feature = [
            0x06, 0x00, 0xff, 0x09, 1, 0xa1, 1, 0x85, 6, 0x75, 8, 0x96, 0x07, 0x02, 0xb1, 2, 0xc0,
        ];
        let descriptor = [media.as_slice(), feature.as_slice()].concat();
        assert_eq!(
            parse_descriptor(&descriptor, wire),
            (Some(12), Some(1), true)
        );
        assert_eq!(parse_descriptor(&media, wire), (Some(12), Some(1), false));
        assert!(!parse_descriptor(&descriptor, by_wired_usage_page(0x258a, 0x010d)).2);

        let mut short_feature = feature;
        short_feature[13] = 0; // report ID 6 can also carry a short feature report
        assert!(!parse_descriptor(&short_feature, wire).2);
    }

    #[test]
    fn keeps_by_receiver_usage() {
        let descriptor = [0x06, 0x02, 0xff, 0x09, 2, 0xa1, 1, 0xc0];
        assert_eq!(
            parse_descriptor(&descriptor, None),
            (Some(0xff02), Some(2), false)
        );
    }
}

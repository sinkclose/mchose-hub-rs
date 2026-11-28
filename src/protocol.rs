//! MCHOSE control protocol, ported from the official WebHID driver.
//!
//! The reference driver selects the protocol by device family:
//!
//! * **GLW** (`0x41E4…`, most `0x3837…` boards) — 64-byte vendor reports,
//!   report id 0, frame `[0x55, cmd, 0, xor, size, off_lo, off_hi, 0, data…]`
//!   and answers `[0xAA, cmd, 0, 0, size, off_lo, off_hi, 0, data…]`
//!   (reference: `CmdQueueItem` in `CZ_SHARED_DATA/main.*.js`).
//!
//! * **QHW** (`G98 V3`, `K87 V3`, …) — html report id 77 (0x4D), 7-byte
//!   header `[version=1, flags=3, len, cmd_lo, cmd_hi, biz=0, seq]`, data,
//!   then `xor(bytes[1..])` (reference: `QhwCmdQueueItem` / `Ge`).
//!
//! * **BY** — numbered input/output reports via the 2.4 GHz receiver, or
//!   USB control transfers using numbered feature reports when wired.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const GLW_FLAG_HOST: u8 = 0x55;
pub const GLW_FLAG_DEVICE: u8 = 0xAA;
pub const GLW_REPORT_LEN: usize = 64;
pub const GLW_HEADER_LEN: usize = 8;
pub const GLW_MAX_PAYLOAD: usize = GLW_REPORT_LEN - GLW_HEADER_LEN;

pub const QHW_REPORT_ID: u8 = 0x4D; // 77
pub const QHW_VERSION: u8 = 1;
pub const QHW_FLAGS: u8 = 3;
pub const QHW_HEADER_LEN: usize = 7;
pub const QHW_PACKET_LEN: usize = 31;
pub const QHW_MAX_PAYLOAD: usize = QHW_PACKET_LEN - QHW_HEADER_LEN - 1;
pub const QHW_BOOT_PACKET_LEN: usize = 63;

/// Command ids recovered from the reference SDK (`main.1bdf69….js`).
pub const BY_REPORT_ID: u8 = 0x13;
const BY_REPORT_LEN: usize = 20;
pub const BY_GET_MODEL: u16 = 0x05;
pub const BY_GET_BATTERY: u16 = 0x4a;
pub const BY_GET_PERFORMANCE: u16 = 0x44;
pub const BY_GET_PALETTE: u16 = 0x49;
pub const BY_SET_PERFORMANCE: u16 = 0x04;
pub const BY_SET_PALETTE: u16 = 0x09;
pub const BY_GET_KEY_COLORS: u16 = 0x42;
pub const BY_SET_KEY_COLORS: u16 = 0x02;
const BY_MAX_PAYLOAD: usize = 14;
pub const BY_WIRED_REPORT_ID: u8 = 0x06;
pub const BY_WIRED_REPORT_LEN: usize = 520; // includes the report ID
const BY_WIRED_HEADER_LEN: usize = 8;
pub const BY_PERFORMANCE_LEN: usize = 128;
pub const BY_PALETTE_LEN: usize = 490;
pub const BY_KEY_PLANE_LEN: usize = 126;
pub const BY_KEY_COLORS_LEN: usize = 3 * BY_KEY_PLANE_LEN;

pub mod cmd {
    // Shared / GLW
    pub const GET_INFO: u16 = 3;
    pub const GET_BASE: u16 = 4;
    pub const GET_FUNC_CONFIG: u16 = 5;
    pub const SET_FUNC_CONFIG: u16 = 6;
    pub const GET_KEY_MATRIX: u16 = 8;
    pub const GET_KEY_COLORS: u16 = 10;
    pub const SET_KEY_COLORS: u16 = 11;
    pub const SET_BASE: u16 = 14;
    pub const GET_TRIGGER: u16 = 160;
    pub const SET_TRIGGER: u16 = 161;
    pub const GET_REALTIME_LIGHT: u16 = 222;
    pub const GET_CUSTOM_DATA: u16 = 241;
    pub const SET_CUSTOM_DATA: u16 = 242;
    // QHW only
    pub const GET_LIGHT_PARAMS: u16 = 512; // 0x0200
    pub const SET_LIGHT_PARAMS: u16 = 771; // 0x0303
    pub const GET_KEY_CONFIGS: u16 = 514; // 0x0202
    pub const SET_KEY_CONFIGS: u16 = 776; // 0x0308
    pub const GET_PROFILE_CONFIG: u16 = 517; // 0x0205
    pub const SET_PROFILE_CONFIG: u16 = 779; // 0x030B
    pub const GET_BASE_INFO: u16 = 2304; // 0x0900
    pub const GET_VERSION: u16 = 2305; // 0x0901
    pub const GET_BATTERY: u16 = 2308; // 0x0904
    pub const SWITCH_PROFILE: u16 = 2310; // 0x0906
    pub const SET_PROFILE_INFO: u16 = 2321; // 0x0911
}

/// Custom (JSON) area offsets inside a 1024-byte profile block.
pub mod custom_area {
    pub const PROFILE_NAMES: u16 = 336;
    pub const PROFILE_NAMES_LEN: usize = 280;
    pub const LIGHT_EFFECT_MAIN: u16 = 840;
    pub const LIGHT_EFFECT_SIDE: u16 = 896;
    pub const LIGHT_EFFECT_SIDE2: u16 = 0;
    pub const BLOCK_SIZE: u16 = 1024;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Glw,
    Qhw,
    By,
}

impl Family {
    pub fn max_payload(self) -> usize {
        match self {
            Family::Glw => GLW_MAX_PAYLOAD,
            Family::Qhw => QHW_MAX_PAYLOAD,
            Family::By => 0,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Family::Glw => "GLW",
            Family::Qhw => "QHW",
            Family::By => "BY",
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FrameLog {
    pub at_ms: u128,
    pub dir: &'static str,
    pub command: u16,
    pub offset: u16,
    pub bytes: Vec<u8>,
}

/// Build a GLW host frame: 64 bytes, report id 0.
pub fn build_glw_frame(command: u16, offset: u16, data: &[u8]) -> [u8; GLW_REPORT_LEN] {
    let size = data.len().min(GLW_MAX_PAYLOAD);
    glw_frame(command, offset, size, &data[..size])
}

fn glw_frame(command: u16, offset: u16, size: usize, data: &[u8]) -> [u8; GLW_REPORT_LEN] {
    let mut f = [0u8; GLW_REPORT_LEN];
    f[0] = GLW_FLAG_HOST;
    f[1] = (command & 0xff) as u8;
    f[2] = 0;
    f[4] = size as u8;
    f[5] = (offset & 0xff) as u8;
    f[6] = (offset >> 8) as u8;
    f[7] = 0;
    f[GLW_HEADER_LEN..GLW_HEADER_LEN + data.len()].copy_from_slice(data);
    let mut checksum = 0u8;
    for b in &f[4..] {
        checksum ^= *b;
    }
    f[3] = checksum;
    f
}

/// Build a QHW report: report id 77 followed by header, data and checksum.
pub fn build_qhw_frame(command: u16, sequence: u8, data: &[u8]) -> Vec<u8> {
    let size = data.len().min(QHW_MAX_PAYLOAD);
    let mut payload = Vec::with_capacity(QHW_HEADER_LEN + size + 1);
    payload.push(QHW_VERSION);
    payload.push(QHW_FLAGS);
    payload.push(size as u8);
    payload.push((command & 0xff) as u8);
    payload.push((command >> 8) as u8);
    payload.push(0); // biz code
    payload.push(sequence);
    payload.extend_from_slice(&data[..size]);
    let mut checksum = 0u8;
    for b in &payload[1..] {
        checksum ^= *b;
    }
    let mut frame = Vec::with_capacity(payload.len() + 1);
    frame.push(QHW_REPORT_ID);
    frame.extend_from_slice(&payload);
    frame.push(checksum);
    frame
}

fn by_checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte))
}

fn build_by_request(command: u8) -> [u8; BY_REPORT_LEN] {
    let mut frame = [0; BY_REPORT_LEN];
    frame[..3].copy_from_slice(&[BY_REPORT_ID, command, 1]);
    frame[19] = by_checksum(&frame[..19]);
    frame
}

fn by_response(bytes: &[u8], command: u16) -> Option<&[u8; BY_REPORT_LEN]> {
    let frame: &[u8; BY_REPORT_LEN] = bytes.try_into().ok()?;
    (frame[0] == BY_REPORT_ID
        && u16::from(frame[1] & 0x7f) == command
        && (frame[19] == 0 || frame[19] == by_checksum(&frame[..19])))
    .then_some(frame)
}

#[derive(Default)]
struct ByResponse {
    total: Option<u8>,
    next: u8,
    data: Vec<u8>,
}

impl ByResponse {
    fn push(&mut self, frame: &[u8; BY_REPORT_LEN]) -> bool {
        let [total, index, size] = [frame[2], frame[3], frame[4]];
        if index != self.next
            || index >= total
            || self.total.is_some_and(|expected| total != expected)
            || !(1..=BY_MAX_PAYLOAD as u8).contains(&size)
            || (index + 1 < total && usize::from(size) != BY_MAX_PAYLOAD)
        {
            return false;
        }

        self.total = Some(total);
        self.data
            .extend_from_slice(&frame[5..5 + usize::from(size)]);
        self.next += 1;
        true
    }
}

fn build_by_write(
    command: u8,
    total: u8,
    index: u8,
    size: u8,
    payload: &[u8],
) -> [u8; BY_REPORT_LEN] {
    let mut frame = [0; BY_REPORT_LEN];
    frame[..5].copy_from_slice(&[BY_REPORT_ID, command, total, index, size]);
    frame[5..5 + payload.len()].copy_from_slice(payload);
    frame[19] = by_checksum(&frame[..19]);
    frame
}

type ByWiredReport = [u8; BY_WIRED_REPORT_LEN];

fn by_wired_frame(opcode: u8, selector: u8, size: u16) -> ByWiredReport {
    let [lo, hi] = size.to_le_bytes();
    let mut frame = [0; BY_WIRED_REPORT_LEN];
    let header = [BY_WIRED_REPORT_ID, opcode, selector, 0, 1, 0, lo, hi];
    frame[..BY_WIRED_HEADER_LEN].copy_from_slice(&header);
    frame
}

fn by_wired_request(command: u16) -> Option<(ByWiredReport, usize)> {
    let (opcode, selector, requested, payload) = match command {
        BY_GET_MODEL => (0x82, 1, 6, 6),
        BY_GET_BATTERY => (0x87, 0, 2, 2),
        BY_GET_PERFORMANCE => (0x84, 0, BY_PERFORMANCE_LEN, BY_PERFORMANCE_LEN),
        BY_GET_PALETTE => (0x8a, 0, 512, BY_PALETTE_LEN),
        BY_GET_KEY_COLORS => (0x86, 0, BY_KEY_COLORS_LEN, BY_KEY_COLORS_LEN),
        _ => return None,
    };
    Some((by_wired_frame(opcode, selector, requested as u16), payload))
}

fn by_wired_payload(bytes: &[u8], len: usize) -> Option<&[u8]> {
    // The WebHID reader skips two leading bytes, then a six-byte BY header.
    if bytes.first() != Some(&BY_WIRED_REPORT_ID) {
        return None;
    }
    bytes.get(BY_WIRED_HEADER_LEN..BY_WIRED_HEADER_LEN + len)
}

fn by_wired_write(command: u16, data: &[u8]) -> Option<ByWiredReport> {
    let (opcode, size, expected) = match command {
        BY_SET_PERFORMANCE => (0x04, BY_PERFORMANCE_LEN, BY_PERFORMANCE_LEN),
        // WebHID's uint8 serializer treats the "10" command string as decimal.
        BY_SET_PALETTE => (0x0a, 512, BY_PALETTE_LEN),
        BY_SET_KEY_COLORS => (0x06, 384, BY_KEY_COLORS_LEN),
        _ => return None,
    };
    if data.len() != expected {
        return None;
    }
    let mut frame = by_wired_frame(opcode, 0, size as u16);
    frame[BY_WIRED_HEADER_LEN..BY_WIRED_HEADER_LEN + data.len()].copy_from_slice(data);
    if command == BY_SET_PALETTE {
        let marker = BY_WIRED_HEADER_LEN + BY_PALETTE_LEN + 16;
        frame[marker..marker + 2].copy_from_slice(&[0x5a, 0xa5]);
    }
    Some(frame)
}

fn feature_ioctl(
    file: &std::fs::File,
    request: libc::Ioctl,
    report: &mut ByWiredReport,
) -> io::Result<usize> {
    loop {
        // The ioctl encodes exactly the length of this writable report buffer.
        let result = unsafe { libc::ioctl(file.as_raw_fd(), request, report.as_mut_ptr()) };
        if result >= 0 {
            return Ok(result as usize);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

const HIDIOCSFEATURE: libc::Ioctl = libc::_IOWR::<ByWiredReport>(b'H' as u32, 0x06);
const HIDIOCGFEATURE: libc::Ioctl = libc::_IOWR::<ByWiredReport>(b'H' as u32, 0x07);

/// Strip a leading hidraw report id byte when present.
pub fn normalize_report(buf: &[u8]) -> &[u8] {
    if buf.len() > 1 && ((buf[0] == 0x00 && buf[1] == GLW_FLAG_DEVICE) || buf[0] == QHW_REPORT_ID) {
        &buf[1..]
    } else {
        buf
    }
}

#[derive(Debug, Clone)]
pub struct Response {
    pub command: u16,
    pub offset: u16,
    pub payload: Vec<u8>,
}

fn parse_glw_answer(buf: &[u8], want_cmd: u16, want_offset: u16) -> Option<Response> {
    let b = normalize_report(buf);
    if b.len() < GLW_HEADER_LEN || b[0] != GLW_FLAG_DEVICE {
        return None;
    }
    let command = b[1] as u16;
    let size = b[4] as usize;
    let offset = b[5] as u16 | ((b[6] as u16) << 8);
    if command != want_cmd || offset != want_offset || GLW_HEADER_LEN + size > b.len() {
        return None;
    }
    Some(Response {
        command,
        offset,
        payload: b[GLW_HEADER_LEN..GLW_HEADER_LEN + size].to_vec(),
    })
}

fn parse_qhw_answer(buf: &[u8], want_cmd: u16) -> Option<Response> {
    let b = normalize_report(buf);
    if b.len() < QHW_HEADER_LEN + 1 || b[0] != QHW_VERSION {
        return None;
    }
    let size = b[2] as usize;
    let command = b[3] as u16 | ((b[4] as u16) << 8);
    if command != want_cmd || QHW_HEADER_LEN + size > b.len() {
        return None;
    }
    Some(Response {
        command,
        offset: 0,
        payload: b[QHW_HEADER_LEN..QHW_HEADER_LEN + size].to_vec(),
    })
}

pub struct HidLink {
    writer: Mutex<std::fs::File>,
    rx: Mutex<Receiver<Vec<u8>>>,
    alive: Arc<AtomicBool>,
    reader: Option<thread::JoinHandle<()>>,
    log: Arc<Mutex<VecDeque<FrameLog>>>,
    path: String,
    family: Family,
    by_wired: bool,
    sequence: Mutex<u8>,
}

impl HidLink {
    pub fn open(
        path: &str,
        family: Family,
        by_wired: bool,
        log: Arc<Mutex<VecDeque<FrameLog>>>,
    ) -> std::io::Result<Arc<Self>> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)?;
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let mut link = Self {
            writer: Mutex::new(file),
            rx: Mutex::new(rx),
            alive: Arc::new(AtomicBool::new(true)),
            reader: None,
            log,
            path: path.to_string(),
            family,
            by_wired,
            sequence: Mutex::new(0),
        };
        if by_wired {
            // This interface also carries key events, which feature I/O does not need.
            return Ok(Arc::new(link));
        }
        let mut reader = link.writer.get_mut().unwrap().try_clone()?;
        let reader_alive = link.alive.clone();
        let reader = thread::Builder::new()
            .name(format!("hid-read:{path}"))
            .spawn(move || {
                use std::io::Read;
                let mut buf = [0u8; 512];
                let mut poll_fd = libc::pollfd {
                    fd: reader.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                while reader_alive.load(Ordering::SeqCst) {
                    // The bounded wait lets Drop close a probe before opening the session.
                    let ready = unsafe { libc::poll(&mut poll_fd, 1, 100) };
                    if ready == 0 {
                        continue;
                    }
                    if ready < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
                    {
                        continue;
                    }
                    if ready < 0 || poll_fd.revents & libc::POLLIN == 0 {
                        break;
                    }
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if tx.send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
                reader_alive.store(false, Ordering::SeqCst);
            })?;
        link.reader = Some(reader);
        Ok(Arc::new(link))
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn family(&self) -> Family {
        self.family
    }

    pub fn is_by_wired(&self) -> bool {
        self.by_wired
    }

    pub fn is_alive(&self) -> bool {
        if self.by_wired {
            let file = self.writer.lock().unwrap();
            let mut fd = libc::pollfd {
                fd: file.as_raw_fd(),
                events: 0,
                revents: 0,
            };
            // hidraw reports disconnect as POLLHUP/POLLERR even with no requested events.
            return unsafe { libc::poll(&mut fd, 1, 0) } == 0;
        }
        self.alive.load(Ordering::SeqCst)
    }

    fn log(&self, dir: &'static str, command: u16, offset: u16, bytes: &[u8]) {
        if let Ok(mut log) = self.log.lock() {
            if log.len() >= 200 {
                log.pop_front();
            }
            log.push_back(FrameLog {
                at_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0),
                dir,
                command,
                offset,
                bytes: bytes.to_vec(),
            });
        }
    }

    fn write_frame(&self, frame: &[u8]) -> std::io::Result<()> {
        let mut w = self.writer.lock().unwrap();
        if matches!(self.family, Family::Glw) {
            // hidraw write requires report ID 0 before an unnumbered report.
            let mut report = [0; GLW_REPORT_LEN + 1];
            report[1..].copy_from_slice(frame);
            w.write_all(&report)?;
        } else {
            w.write_all(frame)?;
        }
        w.flush()?;
        Ok(())
    }

    fn next_sequence(&self) -> u8 {
        let mut seq = self.sequence.lock().unwrap();
        *seq = seq.wrapping_add(1);
        *seq
    }

    fn read_by_wired(&self, command: u16) -> anyhow::Result<Vec<u8>> {
        let (mut request, payload_len) = by_wired_request(command)
            .ok_or_else(|| anyhow::anyhow!("команда пока не поддерживается для BY"))?;
        let file = self.writer.lock().unwrap();
        self.log("tx", command, 0, &request);
        feature_ioctl(&file, HIDIOCSFEATURE, &mut request)
            .map_err(|e| anyhow::anyhow!("ошибка записи HID: {e}"))?;

        let mut response = [0; BY_WIRED_REPORT_LEN];
        response[0] = BY_WIRED_REPORT_ID;
        let len = feature_ioctl(&file, HIDIOCGFEATURE, &mut response)
            .map_err(|e| anyhow::anyhow!("ошибка чтения HID: {e}"))?;
        let bytes = &response[..len.min(response.len())];
        let payload = by_wired_payload(bytes, payload_len);
        let direction = if payload.is_some() { "rx" } else { "rx?" };
        self.log(direction, command, 0, bytes);
        payload
            .map(<[u8]>::to_vec)
            .ok_or_else(|| anyhow::anyhow!("некорректный ответ HID Feature Report"))
    }

    /// One request/response transaction with the reference retry policy.
    pub fn transact(&self, command: u16, offset: u16, data: &[u8]) -> anyhow::Result<Vec<u8>> {
        if !self.is_alive() {
            anyhow::bail!("устройство отключено");
        }
        let frame: Vec<u8> = match self.family {
            Family::Glw => build_glw_frame(command, offset, data).to_vec(),
            Family::Qhw => build_qhw_frame(command, self.next_sequence(), data),
            Family::By => {
                anyhow::ensure!(
                    matches!(
                        command,
                        BY_GET_MODEL
                            | BY_GET_BATTERY
                            | BY_GET_PERFORMANCE
                            | BY_GET_PALETTE
                            | BY_GET_KEY_COLORS
                    ) && offset == 0
                        && data.is_empty(),
                    "команда пока не поддерживается для BY"
                );
                if self.by_wired {
                    return self.read_by_wired(command);
                }
                build_by_request(command as u8).to_vec()
            }
        };
        self.exchange(command, offset, &frame)
    }

    pub fn write_by_block(&self, command: u16, data: &[u8]) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.family == Family::By
                && matches!(
                    command,
                    BY_SET_PERFORMANCE | BY_SET_PALETTE | BY_SET_KEY_COLORS
                ),
            "недопустимая команда записи BY"
        );
        if self.by_wired {
            let mut frame = by_wired_write(command, data)
                .ok_or_else(|| anyhow::anyhow!("недопустимый размер блока BY"))?;
            let file = self.writer.lock().unwrap();
            self.log("tx", command, 0, &frame);
            feature_ioctl(&file, HIDIOCSFEATURE, &mut frame)
                .map_err(|e| anyhow::anyhow!("ошибка записи HID: {e}"))?;
            thread::sleep(Duration::from_millis(50));
            return Ok(());
        }
        let mut palette = Vec::new();
        let data = if command == BY_SET_PALETTE {
            // The receiver's palette writer appends two 14-byte fragments.
            palette.extend_from_slice(data);
            palette.extend_from_slice(&[0; 16]);
            palette.extend_from_slice(&[0x5a, 0xa5]);
            palette.extend_from_slice(&[0; 10]);
            &palette
        } else {
            data
        };
        let count = u8::try_from(data.len().div_ceil(BY_MAX_PAYLOAD))?;
        anyhow::ensure!(count != 0, "пустой блок BY");
        for (index, payload) in data.chunks(BY_MAX_PAYLOAD).enumerate() {
            let size = match command {
                BY_SET_KEY_COLORS => BY_MAX_PAYLOAD,
                BY_SET_PALETTE if index + 1 == usize::from(count) => payload
                    .iter()
                    .rposition(|&byte| byte != 0)
                    .map_or(0, |last| last + 1),
                _ => payload.len(),
            };
            let frame = build_by_write(command as u8, count, index as u8, size as u8, payload);
            self.exchange(command, index as u16, &frame)?;
        }
        // The firmware acknowledges the last fragment before it is ready to
        // read back the new block or accept the next command.
        thread::sleep(Duration::from_millis(50));
        Ok(())
    }

    fn exchange(&self, command: u16, offset: u16, frame: &[u8]) -> anyhow::Result<Vec<u8>> {
        if !self.is_alive() {
            anyhow::bail!("устройство отключено");
        }
        let mut last_err = anyhow::anyhow!("нет ответа от устройства");
        for attempt in 0..3 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(25));
            }
            {
                let rx = self.rx.lock().unwrap();
                while rx.try_recv().is_ok() {}
            }
            self.log("tx", command, offset, frame);
            if let Err(e) = self.write_frame(frame) {
                last_err = anyhow::anyhow!("ошибка записи HID: {e}");
                continue;
            }
            let timeout = if self.family == Family::By
                && matches!(
                    command,
                    BY_GET_PERFORMANCE | BY_GET_PALETTE | BY_GET_KEY_COLORS
                ) {
                Duration::from_secs(2)
            } else {
                Duration::from_secs(1)
            };
            let deadline = Instant::now() + timeout;
            let mut by_read = ByResponse::default();
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    last_err = anyhow::anyhow!(
                        "таймаут ответа на команду 0x{command:04X} (offset {offset})"
                    );
                    break;
                }
                let received = {
                    let rx = self.rx.lock().unwrap();
                    rx.recv_timeout(remaining)
                };
                match received {
                    Ok(bytes) => {
                        let parsed = match self.family {
                            Family::Glw => {
                                parse_glw_answer(&bytes, command, offset).map(|r| r.payload)
                            }
                            Family::Qhw => parse_qhw_answer(&bytes, command).map(|r| r.payload),
                            Family::By => {
                                let Some(reply) = by_response(&bytes, command) else {
                                    self.log("rx?", command, offset, &bytes);
                                    continue;
                                };
                                let writing = matches!(
                                    command,
                                    BY_SET_PERFORMANCE | BY_SET_PALETTE | BY_SET_KEY_COLORS
                                );
                                if writing {
                                    (reply[2..4] == frame[2..4]).then(Vec::new)
                                } else if by_read.push(reply) {
                                    if by_read.total == Some(by_read.next) {
                                        Some(std::mem::take(&mut by_read.data))
                                    } else {
                                        self.log("rx", command, u16::from(reply[3]), &bytes);
                                        continue;
                                    }
                                } else {
                                    None
                                }
                            }
                        };
                        if let Some(resp) = parsed {
                            self.log("rx", command, offset, &bytes);
                            return Ok(resp);
                        }
                        self.log("rx?", command, offset, &bytes);
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        last_err = anyhow::anyhow!(
                            "таймаут ответа на команду 0x{command:04X} (offset {offset})"
                        );
                        break;
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        anyhow::bail!("HID-поток чтения остановлен");
                    }
                }
            }
        }
        Err(last_err)
    }

    /// Read `len` bytes from `offset`, chunked like `_simpleGetCommand`.
    pub fn read(&self, command: u16, offset: u16, len: usize) -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(
            self.family != Family::By,
            "блочные команды недоступны на BY"
        );
        let max = self.family.max_payload();
        let mut out = Vec::with_capacity(len);
        let mut cursor = 0usize;
        while cursor < len {
            let size = (len - cursor).min(max);
            let chunk_offset = offset + cursor as u16;
            let data = match self.family {
                Family::Glw => {
                    let frame = glw_frame(command, chunk_offset, size, &[]);
                    self.exchange(command, chunk_offset, &frame)?
                }
                Family::Qhw => self.transact(command, chunk_offset, &[size as u8])?,
                Family::By => unreachable!("BY does not support block reads"),
            };
            if data.is_empty() {
                anyhow::bail!("пустой ответ на чтение команды 0x{command:04X}");
            }
            let take = data.len().min(size);
            out.extend_from_slice(&data[..take]);
            if take < size {
                break;
            }
            cursor += size;
        }
        out.resize(len, 0);
        Ok(out)
    }

    /// Write bytes from `offset`, chunked like `_simpleFullSendCommand`.
    pub fn write(&self, command: u16, offset: u16, data: &[u8]) -> anyhow::Result<()> {
        if data.is_empty() {
            self.transact(command, offset, &[0])?;
            return Ok(());
        }
        anyhow::ensure!(
            self.family != Family::By,
            "блочные команды недоступны на BY"
        );
        let max = self.family.max_payload();
        let mut cursor = 0usize;
        while cursor < data.len() {
            let size = (data.len() - cursor).min(max);
            let end = cursor + size;
            let start = if matches!(self.family, Family::Glw) && cursor > 0 && size < max {
                end - max
            } else {
                cursor
            };
            self.transact(command, offset + start as u16, &data[start..end])?;
            cursor += size;
        }
        Ok(())
    }
}

impl Drop for HidLink {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glw_read_encodes_requested_size_in_header_only() {
        let frame = glw_frame(cmd::GET_INFO, 0x1234, 56, &[]);
        assert_eq!(
            &frame[..8],
            &[0x55, 3, 0, 56 ^ 0x34 ^ 0x12, 56, 0x34, 0x12, 0]
        );
        assert!(frame[8..].iter().all(|&byte| byte == 0));
    }
    #[test]
    fn by_matches_receiver_model_response_and_ignores_echo() {
        let request = build_by_request(BY_GET_MODEL as u8);
        assert_eq!(&request[..3], &[0x13, 0x05, 0x01]);
        assert_eq!(request[19], 0x19);
        assert!(!ByResponse::default().push(by_response(&request, BY_GET_MODEL).unwrap()));

        let mut reply = [
            0x13, 0x05, 0x01, 0x00, 0x0a, 0x03, 0, 0, 0, 0x01, 0x15, 1, 0, 0, 0, 0, 0, 0, 0, 0x3d,
        ];
        let mut response = ByResponse::default();
        assert!(response.push(by_response(&reply, BY_GET_MODEL).unwrap()));
        assert_eq!(response.data[..6], [3, 0, 0, 0, 1, 0x15]);
        assert!(by_response(&reply, BY_GET_BATTERY).is_none());
        reply[19] ^= 1;
        assert!(by_response(&reply, BY_GET_MODEL).is_none());
    }

    #[test]
    fn by_extracts_battery_payload() {
        let reply = [
            0x13, 0x4a, 0x01, 0x00, 0x02, 0x49, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xb9,
        ];
        let mut response = ByResponse::default();
        assert!(response.push(by_response(&reply, BY_GET_BATTERY).unwrap()));
        assert_eq!(response.data, [73, 0x10]);
    }

    #[test]
    fn by_response_requires_all_chunks_in_sequence() {
        let mut response = ByResponse::default();
        let first = build_by_write(0x44, 2, 0, 14, &[0x12; 14]);
        let last = build_by_write(0x44, 2, 1, 2, &[0x5a, 0xa5]);
        assert!(!response.push(&last));
        assert!(response.push(&first));
        assert!(!response.push(&first));
        assert!(response.push(&last));
        assert_eq!(response.total, Some(response.next));
        assert_eq!(&response.data[..14], &[0x12; 14]);
        assert_eq!(&response.data[14..], &[0x5a, 0xa5]);
    }

    #[test]
    fn by_wired_read_uses_feature_commands_and_strips_the_reply_header() {
        let (model, model_len) = by_wired_request(BY_GET_MODEL).unwrap();
        assert_eq!(&model[..8], &[6, 0x82, 1, 0, 1, 0, 6, 0]);
        assert_eq!(model.len(), 520);
        assert!(model[8..].iter().all(|&byte| byte == 0));
        let reply = [6, 0, 0x82, 1, 0, 1, 0, 0, 3, 0, 0, 0, 1, 0x15, 0xff];
        assert_eq!(by_wired_payload(&reply, model_len), Some(&reply[8..14]));
        assert!(by_wired_payload(&reply[..13], model_len).is_none());
        assert!(by_wired_payload(&reply[1..], model_len).is_none());

        let (palette, palette_len) = by_wired_request(BY_GET_PALETTE).unwrap();
        assert_eq!(&palette[..8], &[6, 0x8a, 0, 0, 1, 0, 0, 2]);
        assert_eq!(palette_len, 490);
        let (keys, keys_len) = by_wired_request(BY_GET_KEY_COLORS).unwrap();
        assert_eq!(&keys[..8], &[6, 0x86, 0, 0, 1, 0, 0x7a, 1]);
        assert_eq!(keys_len, 378);
    }

    #[test]
    fn by_wired_writes_pad_blocks_as_in_webhid() {
        let performance = [0x23; BY_PERFORMANCE_LEN];
        let report = by_wired_write(BY_SET_PERFORMANCE, &performance).unwrap();
        assert_eq!(&report[..8], &[6, 4, 0, 0, 1, 0, 128, 0]);
        assert_eq!(&report[8..136], &performance);
        assert!(report[136..].iter().all(|&byte| byte == 0));

        let palette = [0x34; BY_PALETTE_LEN];
        let report = by_wired_write(BY_SET_PALETTE, &palette).unwrap();
        assert_eq!(&report[..8], &[6, 10, 0, 0, 1, 0, 0, 2]);
        assert_eq!(&report[8..498], &palette);
        assert_eq!(&report[498..514], &[0; 16]);
        assert_eq!(&report[514..], &[0x5a, 0xa5, 0, 0, 0, 0]);

        let keys = [0x45; BY_KEY_COLORS_LEN];
        let report = by_wired_write(BY_SET_KEY_COLORS, &keys).unwrap();
        assert_eq!(&report[..8], &[6, 6, 0, 0, 1, 0, 128, 1]);
        assert_eq!(&report[8..386], &keys);
        assert!(report[386..].iter().all(|&byte| byte == 0));
        assert!(by_wired_write(BY_SET_KEY_COLORS, &keys[..377]).is_none());
    }
}

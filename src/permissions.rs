//! hidraw permission handling: detect unreadable devices, generate a udev
//! rule and install it through polkit (`pkexec`).

use std::io::Write;
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

use crate::hid;

pub fn rule_filename(vid: u16, pid: u16) -> String {
    format!("70-mchose-{vid:04x}-{pid:04x}.rules")
}

pub fn rule_path(vid: u16, pid: u16) -> String {
    format!("/etc/udev/rules.d/{}", rule_filename(vid, pid))
}

pub fn rule_text(vid: u16, pid: u16, name: &str) -> String {
    let name = name.replace(['\r', '\n'], " ");
    if hid::by_wired_usage_page(vid, pid).is_some() {
        return format!(
            "# MCHOSE Hub — {name}\n\
             SUBSYSTEM==\"hidraw\", ATTRS{{idVendor}}==\"{vid:04x}\", ATTRS{{idProduct}}==\"{pid:04x}\", IMPORT{{builtin}}=\"usb_id\"\n\
             SUBSYSTEM==\"hidraw\", ENV{{ID_USB_VENDOR_ID}}==\"{vid:04x}\", ENV{{ID_USB_MODEL_ID}}==\"{pid:04x}\", ATTRS{{bInterfaceSubClass}}==\"00\", TAG+=\"uaccess\"\n"
        );
    }
    format!(
        "# MCHOSE Hub — {name}\n\
         # Generated automatically for hidraw access.\n\
         KERNEL==\"hidraw*\", ATTRS{{idVendor}}==\"{vid:04x}\", ATTRS{{idProduct}}==\"{pid:04x}\", MODE=\"0660\", TAG+=\"uaccess\"\n\
         SUBSYSTEM==\"usb\", ATTR{{idVendor}}==\"{vid:04x}\", ATTR{{idProduct}}==\"{pid:04x}\", MODE=\"0660\", TAG+=\"uaccess\"\n"
    )
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PermissionDevice {
    pub vid: u16,
    pub pid: u16,
    pub name: String,
    pub node: String,
    pub accessible: bool,
    pub rule_installed: bool,
    pub rule_path: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PermissionReport {
    pub needs_action: bool,
    pub devices: Vec<PermissionDevice>,
    pub rule: Option<String>,
    pub rule_path: Option<String>,
    pub pkexec_available: bool,
}

pub fn report() -> PermissionReport {
    let devices: Vec<PermissionDevice> = hid::enumerate()
        .into_iter()
        .filter(hid::HidrawDevice::is_control_candidate)
        .map(|d| PermissionDevice {
            vid: d.vid,
            pid: d.pid,
            name: d.name.clone(),
            node: d.node.clone(),
            accessible: hid::can_open(&d.path),
            rule_installed: std::path::Path::new(&rule_path(d.vid, d.pid)).exists(),
            rule_path: rule_path(d.vid, d.pid),
        })
        .collect();

    let blocked = devices.iter().find(|d| !d.accessible);
    let rule = blocked.map(|d| rule_text(d.vid, d.pid, &d.name));
    let rule_path = blocked.map(|d| d.rule_path.clone());
    PermissionReport {
        needs_action: blocked.is_some(),
        devices,
        rule,
        rule_path,
        pkexec_available: which("pkexec"),
    }
}

fn which(binary: &str) -> bool {
    std::env::var("PATH")
        .map(|path| {
            path.split(':')
                .any(|dir| std::path::Path::new(dir).join(binary).exists())
        })
        .unwrap_or(false)
}

/// Install a generated rule with polkit. Runs only on an explicit UI action.
pub fn install(vid: u16, pid: u16, name: &str) -> Result<String> {
    if !which("pkexec") {
        anyhow::bail!(
            "pkexec не найден. Установите правило вручную:\n{}",
            rule_text(vid, pid, name)
        );
    }
    let rule = rule_text(vid, pid, name);
    let dest = rule_path(vid, pid);
    let script = r#"
        set -eu
        rule=$(mktemp /etc/udev/rules.d/.mchose-XXXXXX)
        trap 'rm -f "$rule"' EXIT
        cat > "$rule"
        test -s "$rule"
        chmod 0644 "$rule"
        mv -fT "$rule" "$1"
        udevadm control --reload-rules
        udevadm trigger --subsystem-match=hidraw
    "#;
    let mut child = Command::new("pkexec")
        .args(["sh", "-c", script, "mchose-udev", &dest])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("не удалось запустить pkexec")?;
    let wrote_rule = child.stdin.take().unwrap().write_all(rule.as_bytes());
    let output = child
        .wait_with_output()
        .context("не удалось дождаться pkexec")?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if !output.status.success() {
        anyhow::bail!(
            "установка правила не удалась (код {:?}): {} {}",
            output.status.code(),
            stdout.trim(),
            stderr.trim()
        );
    }
    wrote_rule.context("не удалось передать правило udev")?;
    Ok(format!(
        "Правило установлено: {dest}\nПереподключите клавиатуру или перезапустите сессию, если доступ не появился."
    ))
}

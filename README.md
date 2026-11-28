# mchose-hub-rs

MCHOSE's configuration tool is a WebHID page that only runs in Chromium and is
served from their CDN. This is a native Linux replacement written in Rust: it
talks to the keyboard over `/dev/hidraw*` directly, so there is no browser, no
WebHID flag and no root.

It reuses the same remote catalog as the web Hub (model list, firmware info,
per-model key presets) to recognise your keyboard by USB VID/PID, and keeps a
local cache so it still starts offline.

The interface is available in Russian and English. It follows your locale on
first start; the RU/EN button in the top bar switches it and the choice is
saved to `~/.config/mchose-hub/language`.

## What it does

- **Device**: detects connected MCHOSE keyboards, shows battery and charging
  state, and sets the polling rate (250 / 500 / 1000 Hz) on models that expose it.
- **Lighting**: per-zone effect, speed, brightness and colour, plus per-key
  colours picked on a layout view. Nothing is sent to the keyboard until you
  press apply.
- **Profiles**: switch between and rename the profiles stored on the keyboard.
- **Diagnostics**: hidraw access check and a log of HID frames in both directions.
- **Colour correction**: per-channel gain and gamma applied to everything written
  to the keyboard, with a guided "does this look right?" calibration for LEDs
  that render colours unevenly. Saved to `~/.config/mchose-hub/color-correction.json`.
- **Tray**: closing the window leaves the app in the StatusNotifier tray, with the
  battery level drawn on the icon and in the tooltip. If there is no tray host it
  exits instead of hiding with no way back.

The UI is hand-built on [egui](https://github.com/emilk/egui) following
Material 3 Expressive (colour roles, shape scale, spring motion), with light and
dark themes. Set `MCHOSE_REDUCED_MOTION=1` to disable interface motion; control
state and feedback remain visible without animations.

## Supported hardware

Three protocol families are implemented, named after the web Hub's code paths:
`BY`, `GLW` and `QHW`. The MCHOSE G75 Pro is the model the UI is shaped around:
its physical key layout is drawn only for that keyboard, other models get a
generic grid. Anything else the CDN catalog lists may connect, but not every
feature is guaranteed to work on it. Reports from other models are welcome;
the HID frame log on the Diagnostics page is the most useful thing to attach.

The G75 Pro supports both a direct USB data cable and the 2.4 GHz receiver.
Put the keyboard in wired mode and look for the `USB` entry on the Device
page. If the app is already connected to the receiver, rescan and select the
USB entry to switch without unplugging the receiver.

Under Device > Advanced settings, set the G75 Pro's wireless idle timer from
30 seconds to 20 minutes, or choose Never sleep. For BY keyboards the Device
page shows the USB descriptor revision when a firmware version is unavailable.
Over 2.4 GHz this is the receiver's revision, not the keyboard's firmware.

## Install

### Arch Linux

Every version bump in `Cargo.toml` pushed to `main` is built in an Arch container and
published as a [release](https://github.com/sinkclose/mchose-hub-rs/releases)
with the package and a `SHA256SUMS` file:

```sh
sudo pacman -U mchose-hub-rs-*.pkg.tar.zst
```

Or build it yourself: the PKGBUILD in `packaging/arch` builds straight from the checkout:

```sh
git clone https://github.com/sinkclose/mchose-hub-rs
cd mchose-hub-rs/packaging/arch
makepkg -si
```

This installs the binary, a desktop entry, an icon and a udev rule
(`70-mchose.rules`) that grants the active session access to MCHOSE hidraw
devices (`41e4`) and the wired BY control interfaces (`258a:010c`, `3554:fa09`).
Replug the keyboard once after installing.

### From source

Needs a recent stable Rust toolchain. Runtime libraries (X11/Wayland, GL,
xkbcommon) are loaded dynamically, so on a normal desktop there is nothing extra
to install, except a Noto Sans, DejaVu or Liberation font for text.

```sh
cargo build --release
./target/release/mchose-hub-rs
```

Without the udev rule the Device page lists the `hidraw` nodes it cannot open.
If `pkexec` is available the app can write a rule for that specific device to
`/etc/udev/rules.d/` for you; otherwise it shows the rule with a copy button so
you can install it by hand.

## Releases

`.github/workflows/release.yml` reads `version` from `Cargo.toml` when it changes on
`main`. If `v<version>` has no release yet, it builds the package with `makepkg`
(which runs the tests) and creates the release. To publish the current version
without a bump, or to dry-run the build, start the workflow by hand from the
Actions tab. `ci.yml` runs `cargo test` on every push and pull request.

## Translations

UI strings in the source are Russian and act as the lookup keys; English comes
from the table in `src/i18n.rs`, applied where text is drawn. Messages built at
runtime are translated by fragments. A test fails if any Russian string literal
in the sources has no English counterpart, and another renders every page in
English and checks that no Russian is left on screen, so adding a string means
adding its table entry.

## Development

```sh
cargo test
```

The tests cover protocol framing, colour correction, calibration logic and egui
layout/interaction (every page at several window widths in both themes, slider
and picker behaviour). They run headless and need no keyboard.

Layout of `src/`:

| File | Role |
| --- | --- |
| `protocol.rs`, `hid.rs` | frame encoding, hidraw enumeration and I/O |
| `device.rs`, `by_profiles.rs` | device state, lighting and performance blocks |
| `catalog.rs` | CDN catalog download, decoding and cache |
| `worker.rs` | background thread owning the device; UI talks to it over channels |
| `app.rs` | pages and application state |
| `theme.rs`, `widgets.rs` | Material 3 tokens, springs and components |
| `i18n.rs` | Russian/English switch and the translation table |
| `color.rs`, `calibration.rs` | colour correction and its wizard |
| `tray.rs`, `permissions.rs` | StatusNotifier item, udev rule installer |

## Disclaimer

Unofficial, not affiliated with or endorsed by MCHOSE. It writes settings to
your keyboard over a protocol that was worked out from the web Hub, not from
documentation. It only touches lighting, profile and performance settings, but
use it at your own risk.

## License

[MIT](LICENSE)

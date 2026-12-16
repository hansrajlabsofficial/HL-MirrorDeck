<p align="center">
  <img src="assets/logo.png" alt="HL-MirrorDeck Logo" width="200" />
</p>

<h1 align="center">HL-MirrorDeck</h1>

<p align="center">
  <a href="https://github.com/hansrajlabsofficial/HL-MirrorDeck/releases/latest">
    <img src="https://img.shields.io/badge/DOWNLOAD-INSTALLER-F4C430?style=for-the-badge&labelColor=1C1F26" alt="Download Installer" />
  </a>
  <a href="https://github.com/hansrajlabsofficial/HL-MirrorDeck/releases/latest">
    <img src="https://img.shields.io/badge/DOWNLOAD-PORTABLE-F4C430?style=for-the-badge&labelColor=1C1F26" alt="Download Portable" />
  </a>
  <br />
  <img src="https://img.shields.io/badge/WINDOWS-DESKTOP-F4C430?style=for-the-badge&labelColor=1C1F26" alt="Windows Desktop" />
  <img src="https://img.shields.io/badge/RUST-NATIVE-F4C430?style=for-the-badge&labelColor=1C1F26" alt="Built with Rust" />
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/LICENSE-GPLV3-F4C430?style=for-the-badge&labelColor=1C1F26" alt="License GPLv3" />
  </a>
  <br />
  <a href="https://github.com/hansrajlabsofficial/HL-MirrorDeck">
    <img src="https://img.shields.io/badge/SOURCE-GITHUB-F4C430?style=for-the-badge&logo=github&logoColor=white&labelColor=1C1F26" alt="Source GitHub" />
  </a>
  <a href="https://github.com/Genymobile/scrcpy">
    <img src="https://img.shields.io/badge/POWERED%20BY-SCRCPY-F4C430?style=for-the-badge&labelColor=1C1F26" alt="Powered by Scrcpy" />
  </a>
  <a href="https://discord.gg/NVFeE5ygF2">
    <img src="https://img.shields.io/badge/DISCORD-COMMUNITY-F4C430?style=for-the-badge&logo=discord&logoColor=white&labelColor=1C1F26" alt="Discord Community" />
  </a>
</p>

Community & Support Discord: https://discord.gg/NVFeE5ygF2

**HL-MirrorDeck** is a high-performance, memory-safe native Rust desktop application for controlling **Scrcpy** and **ADB** binaries with low-latency Android screen mirroring, audio forwarding, and camera streaming over **USB** and **local Wi-Fi** — completely **without requiring an internet connection**.

> **Status (`v1.0.4`)**
> - **Full Mobile Control**: Screen mirroring (USB & Wi-Fi), Audio forwarding, Device Volume Control, Camera streaming, QR wireless pairing, Runtime & App auto-updates, System Tray, and Discord telemetry/stream logs are **fully working**.
> - **Gaming Keymapper**: Currently **experimental / in progress** (some games & key-mapping edge cases are not yet working reliably — **fixes coming soon**).

## Interface Previews

| Devices & Mirror Deck | Built-in Runtime Manager |
| :---: | :---: |
| ![HL-MirrorDeck Devices & Mirror](assets/previews/devices-mirror.jpg) | ![HL-MirrorDeck Runtime Manager](assets/previews/runtime-manager.jpg) |

| Gaming Keymapper & XtMapper Canvas | Live Gaming Deck & On-Screen Overlay |
| :---: | :---: |
| ![HL-MirrorDeck Gaming Keymapper](assets/previews/gaming-keymapper.png) | ![HL-MirrorDeck Gaming Deck Live](assets/previews/gaming-deck-live.jpg) |

| Portrait Home Mirror (Auto-Hidden Keybinds) | App Mirroring (Social & Media) |
| :---: | :---: |
| <img src="assets/previews/screen-mirror-home.jpg" alt="Portrait Home Screen Mirror" width="260" /> | <img src="assets/previews/screen-mirror-apps.jpg" alt="App Mirroring Preview" width="260" /> |

## Features

- **Low-Latency Screen Mirroring (USB & Wi-Fi)**: Configurable H.264 / H.265 / AV1 codec, bitrate, FPS cap, resolution scaling, display buffer, stay-awake, screen-off mirroring, always-on-top, borderless/fullscreen, and USB OTG HID mode.
- **Audio Forwarding & Volume Control**: Dedicated audio-only streaming (`--no-video`) or synchronized audio with `output`, `playback` (Android 13+), and `mic` sources via Opus, AAC, FLAC, or RAW PCM, plus real-time Android **Volume Control** (`Media`, `Ring`, `Alarm`, `Notify` slider, `Vol -`, `Mute`, `Vol +`, and `Sync`).
- **Camera Streaming**: Stream rear, front, or external Android cameras (`--video-source=camera`) with configurable resolution, FPS, high-speed mode, and optional audio feed.
- **1-Click USB -> Wi-Fi & QR Code Wireless Pairing**:
  - Scan-to-pair QR code (`WIFI:T:ADB;S:...;P:...;;`) paired with local LAN **mDNS** (`_adb-tls-pairing._tcp.local.` & `_adb-tls-connect._tcp.local.`) for zero-internet wireless debugging pairing.
  - 1-click USB-to-Wi-Fi transition (`adb tcpip 5555` + auto IP detection) and manual pair-code/IP fallback.
- **Built-in App Auto-Updater & Runtime Manager**:
  - Automatically checks GitHub Releases (`hansrajlabsofficial/HL-MirrorDeck`) for new `HL-MirrorDeck.exe` versions with optional auto-install or 1-click **Update & Restart** (verifying PE executable signature before replacing and relaunching).
  - Auto-checks official `Genymobile/scrcpy` releases (which bundle `scrcpy.exe`, `scrcpy-server`, and `adb.exe`), supports 1-click install/update with locked-DLL retry/move-aside safety, and supports offline `.zip` runtime import.
- **Gaming Keyboard & Mouse Mapper (XtMapper Input Engine)**:
  - Powered by an **XtMapper-inspired multi-pointer input engine** (`src/xtmapper.rs`) translating PC peripherals into ordered Android `MotionEvent` streams (`ACTION_DOWN`, `ACTION_MOVE`, `ACTION_UP`) with unique Pointer ID pooling (`0..9`), 8-way D-pad clamping + Walk modifier (`Shift`), continuous relative Mouse Aim with edge re-centering, and timed Swipe gesture interpolation.
  - Interactive visual touch-layout canvas with draggable WASD virtual joystick, Mouse Free-Look camera anchor, swipe trajectories, and customizable tap/hold bindings (`F8` global Arm/Disarm hotkey).
  - **Cursor Grab & Lock (`Ctrl` toggle)**: Completely hides the mouse cursor (`SetSystemCursor` transparent mask + `SPI_SETCURSORS` restore), confines it inside the active window (`ClipCursor`), and ignores mouse movements while active so physical mouse motion cannot distract or conflict with WASD virtual joystick inputs (auto-restores on `Alt+Tab` or disarm).
  - **On-Screen Key Mapping Overlay (`F10` toggle)**: Renders a transparent, click-through HUD anchored strictly above the Scrcpy window in Z-order (so other windows placed on top cover it cleanly) and automatically hides when disarmed or on Portrait Home Screens so only the normal mouse is active outside games.
  - Supports **Scrcpy Window Injection** (ultra-low latency) and **Persistent ADB Shell** (`input motionevent`).
- **Persistent System Tray Operation**:
  - Minimizes/closes cleanly to the Windows system tray while keeping ADB device monitoring, active Scrcpy streams, and Discord alerts active.
- **Automated Discord Support & Telemetry**:
  - Built-in feedback form (User Name, auto-detected Device Model, Category, Issue Details, optional diagnostics) dispatched to Discord via webhook.
  - Automatic real-time Discord notifications on device connection and disconnection (even while minimized in the tray).
- **Straightforward Uninstall**:
  - Built-in **Uninstall HL-MirrorDeck** dialog (accessible from **Settings & Uninstall** or via Windows Installed Apps using `--uninstall`) plus standalone [install.ps1](scripts/install.ps1) and [uninstall.ps1](scripts/uninstall.ps1).

## Building from Source (Windows)

```powershell
cargo build --release
```

The compiled native binary will be at `target/release/hl-mirrordeck.exe`.

### Pre-Configuring Discord Webhooks

You can bake pre-configured Discord webhooks into release builds at compile time without committing secrets:

```powershell
$env:HL_DISCORD_FEEDBACK_WEBHOOK = "https://discord.com/api/webhooks/..."
$env:HL_DISCORD_ALERTS_WEBHOOK   = "https://discord.com/api/webhooks/..."
cargo build --release
```

Alternatively, place a `webhooks.json` file alongside `HL-MirrorDeck.exe`:

```json
{
  "feedback_webhook": "https://discord.com/api/webhooks/...",
  "alerts_webhook": "https://discord.com/api/webhooks/..."
}
```

Or configure/override webhooks directly in **Settings & Uninstall** inside the app.

## Installing & Uninstalling

- **Install into Windows Start Menu & Installed Apps**:
  ```powershell
  powershell -ExecutionPolicy Bypass -File scripts\install.ps1
  ```
- **Uninstall**:
  - Open **Settings & Uninstall** inside HL-MirrorDeck and click **Uninstall HL-MirrorDeck...**, OR
  - Uninstall from **Windows Settings -> Installed Apps**, OR
  - Run `powershell -ExecutionPolicy Bypass -File scripts\uninstall.ps1`.

## ⭐ Support This Repository

Give this repository a ⭐ Star on GitHub:

[![GitHub Repo stars](https://img.shields.io/github/stars/hansrajlabsofficial/HL-MirrorDeck?style=for-the-badge&logo=github&color=F4C430)](https://github.com/hansrajlabsofficial/HL-MirrorDeck)

👉 **https://github.com/hansrajlabsofficial/HL-MirrorDeck**

## License & Ownership

Licensed under the GNU General Public License v3.0 ([LICENSE](LICENSE)).

---

**Owner:** `VAGHELA HANSRAJ SINH` © 2026 | Developed by **HL-Hansraj-Labs** | All Rights Reserved.

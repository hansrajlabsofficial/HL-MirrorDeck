use crate::runtime::hidden_command;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
    pub model: String,
    pub manufacturer: String,
    pub android_version: String,
    pub resolution: (u32, u32),
    pub transport_id: String,
    pub is_wifi: bool,
}

impl AdbDevice {
    pub fn display_name(&self) -> String {
        let model_part = if !self.manufacturer.is_empty()
            && !self.model.is_empty()
            && !self
                .model
                .to_lowercase()
                .starts_with(&self.manufacturer.to_lowercase())
        {
            format!("{} {}", self.manufacturer, self.model)
        } else if !self.model.is_empty() {
            self.model.clone()
        } else {
            self.serial.clone()
        };
        model_part
    }

    pub fn transport_label(&self) -> &'static str {
        if self.is_wifi {
            "Wi-Fi"
        } else {
            "USB"
        }
    }

    pub fn is_online(&self) -> bool {
        self.state == "device"
    }
}

#[derive(Debug, Clone)]
pub enum AdbMonitorEvent {
    Snapshot(Vec<AdbDevice>),
    DeviceConnected(AdbDevice),
    DeviceDisconnected {
        device: AdbDevice,
        session_duration_secs: u64,
    },
}

#[derive(Debug, Clone)]
struct DeviceCacheEntry {
    device: AdbDevice,
    connected_at: Option<Instant>,
}

pub fn list_devices(adb_path: &Path) -> Result<Vec<AdbDevice>, String> {
    let output = hidden_command(adb_path)
        .args(["devices", "-l"])
        .output()
        .map_err(|e| format!("Failed to run adb: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("adb devices failed: {}", err.trim()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut devices = Vec::new();
    for line in stdout.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('*') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let serial = match parts.next() {
            Some(s) => s.to_string(),
            None => continue,
        };
        let state = match parts.next() {
            Some(s) => s.to_string(),
            None => continue,
        };

        let mut model = String::new();
        let mut transport_id = String::new();
        for kv in parts {
            if let Some(val) = kv.strip_prefix("model:") {
                model = val.replace('_', " ");
            } else if let Some(val) = kv.strip_prefix("transport_id:") {
                transport_id = val.to_string();
            }
        }

        let is_wifi = serial.contains(':') || serial.contains("_adb-tls-connect");
        devices.push(AdbDevice {
            serial,
            state,
            model,
            manufacturer: String::new(),
            android_version: String::new(),
            resolution: (1080, 2400),
            transport_id,
            is_wifi,
        });
    }

    Ok(devices)
}

pub fn enrich_device_details(adb_path: &Path, dev: &mut AdbDevice) {
    if !dev.is_online() {
        return;
    }
    if let Some(m) = adb_shell_trim(adb_path, &dev.serial, &["getprop", "ro.product.model"]) {
        if !m.is_empty() {
            dev.model = m;
        }
    }
    if let Some(mfg) =
        adb_shell_trim(adb_path, &dev.serial, &["getprop", "ro.product.manufacturer"])
    {
        dev.manufacturer = mfg;
    }
    if let Some(ver) =
        adb_shell_trim(adb_path, &dev.serial, &["getprop", "ro.build.version.release"])
    {
        dev.android_version = ver;
    }
    if let Some(wm) = adb_shell_trim(adb_path, &dev.serial, &["wm", "size"]) {
        if let Some(dims) = parse_wm_size(&wm) {
            dev.resolution = dims;
        }
    }
}

fn parse_wm_size(output: &str) -> Option<(u32, u32)> {
    // Prefer "Override size:" if present, else "Physical size:"
    let mut physical = None;
    for line in output.lines() {
        if let Some(rest) = line.split(':').nth(1) {
            let mut nums = rest.trim().split('x');
            if let (Some(w), Some(h)) = (nums.next(), nums.next()) {
                if let (Ok(w), Ok(h)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>()) {
                    if line.contains("Override") {
                        return Some((w, h));
                    }
                    physical = Some((w, h));
                }
            }
        }
    }
    physical
}

fn adb_shell_trim(adb_path: &Path, serial: &str, args: &[&str]) -> Option<String> {
    let mut cmd = hidden_command(adb_path);
    cmd.args(["-s", serial, "shell"]);
    cmd.args(args);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn pair_device(adb_path: &Path, ip_port: &str, pairing_code: &str) -> Result<String, String> {
    let output = hidden_command(adb_path)
        .args(["pair", ip_port.trim(), pairing_code.trim()])
        .output()
        .map_err(|e| format!("Failed to invoke adb pair: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined = if stderr.is_empty() {
        stdout
    } else if stdout.is_empty() {
        stderr
    } else {
        format!("{stdout}\n{stderr}")
    };

    if output.status.success() && combined.to_lowercase().contains("successfully paired") {
        Ok(combined)
    } else {
        Err(if combined.is_empty() {
            "ADB pairing failed".to_string()
        } else {
            combined
        })
    }
}

pub fn connect_device(adb_path: &Path, ip_port: &str) -> Result<String, String> {
    let output = hidden_command(adb_path)
        .args(["connect", ip_port.trim()])
        .output()
        .map_err(|e| format!("Failed to invoke adb connect: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let combined = if stderr.is_empty() { stdout } else { stderr };

    let lower = combined.to_lowercase();
    if output.status.success() && (lower.contains("connected to") || lower.contains("already connected")) {
        Ok(combined)
    } else {
        Err(if combined.is_empty() {
            "ADB connect failed".to_string()
        } else {
            combined
        })
    }
}

pub fn disconnect_device(adb_path: &Path, serial: &str) -> Result<String, String> {
    let output = hidden_command(adb_path)
        .args(["disconnect", serial])
        .output()
        .map_err(|e| format!("Failed to invoke adb disconnect: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if output.status.success() {
        Ok(stdout)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

pub fn kill_server(adb_path: &Path) -> Result<(), String> {
    let output = hidden_command(adb_path)
        .arg("kill-server")
        .output()
        .map_err(|e| format!("Failed to run adb kill-server: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// Switches a USB-connected Android device to local Wi-Fi ADB (`tcpip 5555`) with zero internet required.
pub fn switch_usb_to_wifi(adb_path: &Path, usb_serial: &str, port: u16) -> Result<String, String> {
    let ip = detect_device_wifi_ip(adb_path, usb_serial)
        .ok_or_else(|| "Could not detect device Wi-Fi IP. Ensure device is on the same Wi-Fi LAN.".to_string())?;

    let port_str = port.to_string();
    let tcpip_out = hidden_command(adb_path)
        .args(["-s", usb_serial, "tcpip", &port_str])
        .output()
        .map_err(|e| format!("Failed running adb tcpip: {e}"))?;

    if !tcpip_out.status.success() {
        return Err(format!(
            "adb tcpip failed: {}",
            String::from_utf8_lossy(&tcpip_out.stderr).trim()
        ));
    }

    std::thread::sleep(Duration::from_millis(900));
    let target = format!("{ip}:{port}");
    connect_device(adb_path, &target)
}

fn detect_device_wifi_ip(adb_path: &Path, serial: &str) -> Option<String> {
    if let Some(route) = adb_shell_trim(adb_path, serial, &["ip", "route"]) {
        for line in route.lines() {
            if line.contains("wlan") {
                let tokens: Vec<&str> = line.split_whitespace().collect();
                for w in tokens.windows(2) {
                    if w[0] == "src" && is_ipv4(w[1]) {
                        return Some(w[1].to_string());
                    }
                }
            }
        }
    }
    if let Some(addr) = adb_shell_trim(adb_path, serial, &["ip", "-f", "inet", "addr", "show", "wlan0"]) {
        for line in addr.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("inet ") {
                if let Some(ip) = rest.split('/').next() {
                    if is_ipv4(ip) {
                        return Some(ip.to_string());
                    }
                }
            }
        }
    }
    None
}

fn is_ipv4(s: &str) -> bool {
    s.parse::<std::net::Ipv4Addr>().is_ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeKey {
    Up,
    Down,
    Mute,
}

impl VolumeKey {
    fn keycode(self) -> &'static str {
        match self {
            Self::Up => "24",
            Self::Down => "25",
            Self::Mute => "164",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolumeState {
    pub stream: u32,
    pub current: u32,
    pub max: u32,
}

pub fn parse_media_session_volume(output: &str, stream: u32) -> Option<VolumeState> {
    // Matches Android `cmd media_session volume --stream 3 --get` output:
    // e.g., "volume is 10 in range [0..15]"
    for line in output.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(after_is) = lower.split("volume is ").nth(1) {
            let current = after_is
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u32>().ok())?;
            if let Some(range_part) = lower.split('[').nth(1) {
                if let Some(inner) = range_part.split(']').next() {
                    if let Some(max_str) = inner.split("..").nth(1) {
                        if let Ok(max) = max_str.trim().parse::<u32>() {
                            return Some(VolumeState {
                                stream,
                                current: current.min(max),
                                max: max.max(1),
                            });
                        }
                    }
                }
            }
            return Some(VolumeState {
                stream,
                current,
                max: 15,
            });
        }
    }
    None
}

pub fn get_device_volume(adb_path: &Path, serial: &str, stream: u32) -> Result<VolumeState, String> {
    let stream_str = stream.to_string();
    let out = hidden_command(adb_path)
        .args([
            "-s",
            serial,
            "shell",
            "cmd",
            "media_session",
            "volume",
            "--show",
            "--stream",
            &stream_str,
            "--get",
        ])
        .output()
        .map_err(|e| format!("Failed querying volume: {e}"))?;

    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    parse_media_session_volume(&text, stream)
        .ok_or_else(|| "Volume state unavailable on this Android version.".to_string())
}

pub fn set_device_volume(
    adb_path: &Path,
    serial: &str,
    stream: u32,
    level: u32,
) -> Result<VolumeState, String> {
    let stream_str = stream.to_string();
    let level_str = level.to_string();
    let out = hidden_command(adb_path)
        .args([
            "-s",
            serial,
            "shell",
            "cmd",
            "media_session",
            "volume",
            "--stream",
            &stream_str,
            "--set",
            &level_str,
        ])
        .output()
        .map_err(|e| format!("Failed setting volume: {e}"))?;

    if !out.status.success() {
        return Err(format!(
            "adb volume set failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }

    get_device_volume(adb_path, serial, stream).or(Ok(VolumeState {
        stream,
        current: level,
        max: 15,
    }))
}

pub fn send_volume_key(adb_path: &Path, serial: &str, key: VolumeKey) -> Result<(), String> {
    let out = hidden_command(adb_path)
        .args(["-s", serial, "shell", "input", "keyevent", key.keycode()])
        .output()
        .map_err(|e| format!("Failed sending volume keyevent: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Spawns a background ADB device watcher thread.
/// Emits snapshot updates plus Connect/Disconnect lifecycle events for UI and Discord alerts.
pub fn spawn_device_monitor(
    adb_slot: Arc<Mutex<Option<PathBuf>>>,
    tx: Sender<AdbMonitorEvent>,
) {
    std::thread::spawn(move || {
        let mut known: HashMap<String, DeviceCacheEntry> = HashMap::new();
        let mut initial_scan_done = false;

        loop {
            let adb_opt = adb_slot.lock().ok().and_then(|g| g.clone());
            if let Some(adb_path) = adb_opt {
                if let Ok(mut current_list) = list_devices(&adb_path) {
                    let mut current_map: HashMap<String, AdbDevice> = HashMap::new();

                    for dev in &mut current_list {
                        if let Some(prev) = known.get(&dev.serial) {
                            if prev.device.is_online() && dev.is_online() {
                                // Reuse cached hardware details
                                if !prev.device.model.is_empty() {
                                    dev.model = prev.device.model.clone();
                                }
                                dev.manufacturer = prev.device.manufacturer.clone();
                                dev.android_version = prev.device.android_version.clone();
                                dev.resolution = prev.device.resolution;
                            } else if dev.is_online() {
                                enrich_device_details(&adb_path, dev);
                            }
                        } else if dev.is_online() {
                            enrich_device_details(&adb_path, dev);
                        }
                        current_map.insert(dev.serial.clone(), dev.clone());
                    }

                    // Detect newly online devices
                    for (serial, dev) in &current_map {
                        let was_online = known
                            .get(serial)
                            .map(|e| e.device.is_online())
                            .unwrap_or(false);
                        if dev.is_online() && !was_online {
                            known.insert(
                                serial.clone(),
                                DeviceCacheEntry {
                                    device: dev.clone(),
                                    connected_at: Some(Instant::now()),
                                },
                            );
                            if initial_scan_done {
                                let _ = tx.send(AdbMonitorEvent::DeviceConnected(dev.clone()));
                            }
                        } else if !known.contains_key(serial) {
                            known.insert(
                                serial.clone(),
                                DeviceCacheEntry {
                                    device: dev.clone(),
                                    connected_at: None,
                                },
                            );
                        }
                    }

                    // Detect disconnected devices
                    let removed: Vec<String> = known
                        .keys()
                        .filter(|s| {
                            !current_map.contains_key(*s)
                                || (!current_map[*s].is_online() && known[*s].device.is_online())
                        })
                        .cloned()
                        .collect();

                    for serial in removed {
                        if let Some(entry) = known.remove(&serial) {
                            if entry.device.is_online() {
                                let duration_secs = entry
                                    .connected_at
                                    .map(|t| t.elapsed().as_secs())
                                    .unwrap_or(0);
                                let _ = tx.send(AdbMonitorEvent::DeviceDisconnected {
                                    device: entry.device,
                                    session_duration_secs: duration_secs,
                                });
                            }
                        }
                    }

                    initial_scan_done = true;
                    let _ = tx.send(AdbMonitorEvent::Snapshot(current_list));
                }
            } else {
                let _ = tx.send(AdbMonitorEvent::Snapshot(Vec::new()));
            }

            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{parse_media_session_volume, parse_wm_size};

    #[test]
    fn parses_physical_and_override_wm_size() {
        let raw = "Physical size: 1080x2400\nOverride size: 720x1600\n";
        assert_eq!(parse_wm_size(raw), Some((720, 1600)));
        assert_eq!(parse_wm_size("Physical size: 1440x3120\n"), Some((1440, 3120)));
    }

    #[test]
    fn parses_android_media_session_volume() {
        let raw = "[V] volume is 11 in range [0..15]\n";
        let state = parse_media_session_volume(raw, 3).expect("expected parsed volume");
        assert_eq!(state.stream, 3);
        assert_eq!(state.current, 11);
        assert_eq!(state.max, 15);
    }
}


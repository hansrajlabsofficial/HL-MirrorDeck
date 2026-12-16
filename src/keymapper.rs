use crate::config::AppPaths;
use crate::runtime::hidden_command;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum InjectionBackend {
    ScrcpyWindow,
    PersistentAdb,
}

impl InjectionBackend {
    pub fn label(&self) -> &'static str {
        match self {
            Self::ScrcpyWindow => "Scrcpy Window (Ultra-Low Latency)",
            Self::PersistentAdb => "Persistent ADB Shell (Direct Input)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WasdConfig {
    pub enabled: bool,
    pub center_x: f32,
    pub center_y: f32,
    pub radius: f32,
    pub key_up: String,
    pub key_down: String,
    pub key_left: String,
    pub key_right: String,
}

impl Default for WasdConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            center_x: 0.16,
            center_y: 0.72,
            radius: 0.09,
            key_up: "W".to_string(),
            key_down: "S".to_string(),
            key_left: "A".to_string(),
            key_right: "D".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AimLookConfig {
    pub enabled: bool,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub toggle_key: String,
    pub sensitivity: f32,
    pub fire_on_left_click: bool,
    pub fire_x: f32,
    pub fire_y: f32,
    pub ads_on_right_click: bool,
    pub ads_x: f32,
    pub ads_y: f32,
}

impl Default for AimLookConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            anchor_x: 0.68,
            anchor_y: 0.50,
            toggle_key: "Tab".to_string(),
            sensitivity: 1.2,
            fire_on_left_click: true,
            fire_x: 0.85,
            fire_y: 0.72,
            ads_on_right_click: true,
            ads_x: 0.91,
            ads_y: 0.48,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyBinding {
    pub id: u64,
    pub label: String,
    pub key: String,
    pub x: f32,
    pub y: f32,
    pub hold_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CursorGrabConfig {
    pub enabled: bool,
    pub toggle_key: String,
    pub ignore_mouse_movement: bool,
    pub confine_padding_px: i32,
}

impl Default for CursorGrabConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            toggle_key: "Ctrl".to_string(),
            ignore_mouse_movement: true,
            confine_padding_px: 4,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct KeymapProfile {
    pub name: String,
    pub landscape: bool,
    pub wasd: WasdConfig,
    pub aim_look: AimLookConfig,
    pub cursor_grab: CursorGrabConfig,
    pub bindings: Vec<KeyBinding>,
}

impl Default for KeymapProfile {
    fn default() -> Self {
        Self::fps_preset()
    }
}

impl KeymapProfile {
    pub fn fps_preset() -> Self {
        Self {
            name: "FPS / Battle Royale".to_string(),
            landscape: true,
            wasd: WasdConfig::default(),
            aim_look: AimLookConfig::default(),
            cursor_grab: CursorGrabConfig::default(),
            bindings: vec![
                KeyBinding { id: 1, label: "Jump".into(), key: "Space".into(), x: 0.92, y: 0.66, hold_mode: false },
                KeyBinding { id: 2, label: "Crouch".into(), key: "C".into(), x: 0.84, y: 0.88, hold_mode: false },
                KeyBinding { id: 3, label: "Prone".into(), key: "Z".into(), x: 0.92, y: 0.88, hold_mode: false },
                KeyBinding { id: 4, label: "Reload".into(), key: "R".into(), x: 0.77, y: 0.88, hold_mode: false },
                KeyBinding { id: 5, label: "Loot / Door".into(), key: "F".into(), x: 0.67, y: 0.56, hold_mode: false },
                KeyBinding { id: 6, label: "Weapon 1".into(), key: "1".into(), x: 0.43, y: 0.88, hold_mode: false },
                KeyBinding { id: 7, label: "Weapon 2".into(), key: "2".into(), x: 0.57, y: 0.88, hold_mode: false },
                KeyBinding { id: 8, label: "Heal / Med".into(), key: "4".into(), x: 0.31, y: 0.88, hold_mode: false },
                KeyBinding { id: 9, label: "Peek L".into(), key: "Q".into(), x: 0.14, y: 0.40, hold_mode: false },
                KeyBinding { id: 10, label: "Peek R".into(), key: "E".into(), x: 0.22, y: 0.40, hold_mode: false },
            ],
        }
    }

    pub fn moba_preset() -> Self {
        Self {
            name: "MOBA / Arena".to_string(),
            landscape: true,
            wasd: WasdConfig {
                enabled: true,
                center_x: 0.16,
                center_y: 0.74,
                radius: 0.10,
                ..WasdConfig::default()
            },
            aim_look: AimLookConfig {
                enabled: false,
                ..AimLookConfig::default()
            },
            cursor_grab: CursorGrabConfig::default(),
            bindings: vec![
                KeyBinding { id: 1, label: "Attack".into(), key: "Space".into(), x: 0.89, y: 0.81, hold_mode: true },
                KeyBinding { id: 2, label: "Skill 1".into(), key: "Q".into(), x: 0.76, y: 0.83, hold_mode: false },
                KeyBinding { id: 3, label: "Skill 2".into(), key: "W".into(), x: 0.81, y: 0.67, hold_mode: false },
                KeyBinding { id: 4, label: "Ultimate".into(), key: "E".into(), x: 0.90, y: 0.58, hold_mode: false },
                KeyBinding { id: 5, label: "Spell".into(), key: "F".into(), x: 0.69, y: 0.87, hold_mode: false },
                KeyBinding { id: 6, label: "Recall".into(), key: "B".into(), x: 0.58, y: 0.89, hold_mode: false },
            ],
        }
    }

    pub fn blank_preset() -> Self {
        Self {
            name: "Custom Profile".to_string(),
            landscape: true,
            wasd: WasdConfig::default(),
            aim_look: AimLookConfig {
                enabled: false,
                ..AimLookConfig::default()
            },
            cursor_grab: CursorGrabConfig::default(),
            bindings: Vec::new(),
        }
    }
}

pub fn load_profiles(paths: &AppPaths) -> Vec<KeymapProfile> {
    if let Ok(raw) = fs::read_to_string(&paths.profiles_file) {
        if let Ok(profiles) = serde_json::from_str::<Vec<KeymapProfile>>(&raw) {
            if !profiles.is_empty() {
                return profiles;
            }
        }
    }
    vec![
        KeymapProfile::fps_preset(),
        KeymapProfile::moba_preset(),
        KeymapProfile::blank_preset(),
    ]
}

pub fn save_profiles(paths: &AppPaths, profiles: &[KeymapProfile]) -> std::io::Result<()> {
    paths.ensure_dirs()?;
    let json = serde_json::to_string_pretty(profiles)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    fs::write(&paths.profiles_file, json)
}

#[derive(Debug, Clone, Default)]
pub struct KeymapperRuntimeState {
    pub armed: bool,
    pub aim_locked: bool,
    pub cursor_grabbed: bool,
    pub scrcpy_focused: bool,
    pub backend: Option<InjectionBackend>,
    pub last_action: String,
    pub events_dispatched: u64,
    pub pressed_keys: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct KeymapperSharedConfig {
    pub armed: bool,
    pub backend: InjectionBackend,
    pub profile: KeymapProfile,
    pub adb_path: Option<PathBuf>,
    pub target_serial: Option<String>,
    pub device_resolution: (u32, u32),
}

impl Default for KeymapperSharedConfig {
    fn default() -> Self {
        Self {
            armed: false,
            backend: InjectionBackend::ScrcpyWindow,
            profile: KeymapProfile::fps_preset(),
            adb_path: None,
            target_serial: None,
            device_resolution: (1080, 2400),
        }
    }
}

pub struct KeymapperEngine {
    pub shared: Arc<Mutex<KeymapperSharedConfig>>,
    pub state: Arc<Mutex<KeymapperRuntimeState>>,
    cursor_grab_requested: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
}

impl KeymapperEngine {
    pub fn start() -> Self {
        let shared = Arc::new(Mutex::new(KeymapperSharedConfig::default()));
        let state = Arc::new(Mutex::new(KeymapperRuntimeState {
            last_action: "Disarmed (Press F8 or toggle Arm to activate)".to_string(),
            ..Default::default()
        }));
        let cursor_grab_requested = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let s_cfg = shared.clone();
        let s_state = state.clone();
        let s_grab = cursor_grab_requested.clone();
        let s_stop = stop_flag.clone();
        std::thread::spawn(move || {
            run_keymapper_loop(s_cfg, s_state, s_grab, s_stop);
        });

        Self {
            shared,
            state,
            cursor_grab_requested,
            stop_flag,
        }
    }

    pub fn set_cursor_grab(&self, grab: bool) {
        self.cursor_grab_requested.store(grab, Ordering::Relaxed);
    }

    pub fn is_cursor_grabbed(&self) -> bool {
        self.cursor_grab_requested.load(Ordering::Relaxed)
    }

    pub fn update_config(
        &self,
        armed: bool,
        backend: InjectionBackend,
        profile: KeymapProfile,
        adb_path: Option<PathBuf>,
        target_serial: Option<String>,
        device_resolution: (u32, u32),
    ) {
        if let Ok(mut cfg) = self.shared.lock() {
            cfg.armed = armed;
            cfg.backend = backend;
            cfg.profile = profile;
            cfg.adb_path = adb_path;
            cfg.target_serial = target_serial;
            cfg.device_resolution = device_resolution;
        }
    }

    pub fn snapshot_state(&self) -> KeymapperRuntimeState {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn is_armed(&self) -> bool {
        self.shared.lock().map(|g| g.armed).unwrap_or(false)
    }

    pub fn set_armed(&self, armed: bool) {
        if let Ok(mut cfg) = self.shared.lock() {
            cfg.armed = armed;
        }
    }
}

impl Drop for KeymapperEngine {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

pub fn available_key_choices() -> &'static [&'static str] {
    &[
        "W", "A", "S", "D", "Q", "E", "R", "F", "C", "Z", "X", "V", "B", "G", "T",
        "Space", "Shift", "Ctrl", "Alt", "Tab", "Backquote", "F9",
        "1", "2", "3", "4", "5", "6",
        "Up", "Down", "Left", "Right",
        "MouseLeft", "MouseRight", "MouseMiddle",
    ]
}

pub fn cursor_grab_toggle_choices() -> &'static [&'static str] {
    &["Ctrl", "Alt", "Backquote", "Tab", "Shift", "F9"]
}

pub fn compute_clip_bounds(rect: (i32, i32, i32, i32), padding_px: i32) -> (i32, i32, i32, i32) {
    let (wx, wy, ww, wh) = rect;
    let max_pad = ((ww.min(wh)) / 4).max(0);
    let pad = padding_px.clamp(0, max_pad);
    (wx + pad, wy + pad, wx + ww - pad, wy + wh - pad)
}

#[cfg(windows)]
fn key_name_to_vk(name: &str) -> Option<i32> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let upper = name.trim().to_uppercase();
    if upper.len() == 1 {
        let ch = upper.chars().next()?;
        if ch.is_ascii_alphanumeric() {
            return Some(ch as i32);
        }
    }
    match upper.as_str() {
        "SPACE" => Some(VK_SPACE as i32),
        "SHIFT" => Some(VK_SHIFT as i32),
        "CTRL" => Some(VK_CONTROL as i32),
        "ALT" => Some(VK_MENU as i32),
        "TAB" => Some(VK_TAB as i32),
        "BACKQUOTE" | "`" | "~" => Some(VK_OEM_3 as i32),
        "ENTER" => Some(VK_RETURN as i32),
        "ESC" | "ESCAPE" => Some(VK_ESCAPE as i32),
        "UP" => Some(VK_UP as i32),
        "DOWN" => Some(VK_DOWN as i32),
        "LEFT" => Some(VK_LEFT as i32),
        "RIGHT" => Some(VK_RIGHT as i32),
        "F8" => Some(VK_F8 as i32),
        "F9" => Some(VK_F9 as i32),
        "MOUSELEFT" => Some(VK_LBUTTON as i32),
        "MOUSERIGHT" => Some(VK_RBUTTON as i32),
        "MOUSEMIDDLE" => Some(VK_MBUTTON as i32),
        _ => None,
    }
}

#[cfg(windows)]
fn is_vk_down(vk: i32) -> bool {
    unsafe { (windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

struct PersistentAdbPipe {
    serial: String,
    child: Child,
    stdin: ChildStdin,
}

impl PersistentAdbPipe {
    fn open(adb_path: &PathBuf, serial: &str) -> Option<Self> {
        let mut child = hidden_command(adb_path)
            .args(["-s", serial, "shell"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let stdin = child.stdin.take()?;
        Some(Self {
            serial: serial.to_string(),
            child,
            stdin,
        })
    }

    fn send_line(&mut self, cmd: &str) -> bool {
        if self.stdin.write_all(cmd.as_bytes()).is_err() {
            return false;
        }
        if self.stdin.write_all(b"\n").is_err() {
            return false;
        }
        self.stdin.flush().is_ok()
    }
}

impl Drop for PersistentAdbPipe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(windows)]
fn find_active_window_rect() -> Option<(bool, (i32, i32, i32, i32))> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetForegroundWindow, GetWindowTextW,
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len <= 0 {
            return None;
        }
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        let lower = title.to_lowercase();
        let is_scrcpy = title.starts_with("HL-MirrorDeck |") || lower.contains("scrcpy");
        let is_app_window = title == "HL-MirrorDeck";
        if !is_scrcpy && !is_app_window {
            return None;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(hwnd, &mut rect) == 0 {
            return None;
        }
        let mut tl = POINT {
            x: rect.left,
            y: rect.top,
        };
        let mut br = POINT {
            x: rect.right,
            y: rect.bottom,
        };
        if ClientToScreen(hwnd, &mut tl) == 0 || ClientToScreen(hwnd, &mut br) == 0 {
            return None;
        }
        let w = br.x - tl.x;
        let h = br.y - tl.y;
        if w < 100 || h < 100 {
            return None;
        }
        Some((is_scrcpy, (tl.x, tl.y, w, h)))
    }
}

#[cfg(windows)]
struct CursorClipGuard {
    active: bool,
    last_bounds: Option<(i32, i32, i32, i32)>,
}

#[cfg(windows)]
impl CursorClipGuard {
    fn new() -> Self {
        Self {
            active: false,
            last_bounds: None,
        }
    }

    fn set_clip(&mut self, bounds: Option<(i32, i32, i32, i32)>) {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::ClipCursor;

        match bounds {
            Some((left, top, right, bottom)) => {
                if self.last_bounds != Some((left, top, right, bottom)) {
                    let r = RECT {
                        left,
                        top,
                        right,
                        bottom,
                    };
                    unsafe {
                        ClipCursor(&r);
                    }
                    self.active = true;
                    self.last_bounds = Some((left, top, right, bottom));
                }
            }
            None => {
                if self.active || self.last_bounds.is_some() {
                    unsafe {
                        ClipCursor(std::ptr::null());
                    }
                    self.active = false;
                    self.last_bounds = None;
                }
            }
        }
    }
}

#[cfg(windows)]
impl Drop for CursorClipGuard {
    fn drop(&mut self) {
        self.set_clip(None);
    }
}

#[cfg(windows)]
fn send_mouse_event(x: i32, y: i32, flags: u32) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_VIRTUALDESK,
        MOUSEINPUT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);

        let abs_x = (((x - vx) as f64) * 65535.0 / (vw as f64)).round() as i32;
        let abs_y = (((y - vy) as f64) * 65535.0 / (vh as f64)).round() as i32;

        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: abs_x,
                    dy: abs_y,
                    mouseData: 0,
                    dwFlags: flags | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(windows)]
fn get_cursor_pos() -> (i32, i32) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

#[cfg(windows)]
fn run_keymapper_loop(
    shared: Arc<Mutex<KeymapperSharedConfig>>,
    state: Arc<Mutex<KeymapperRuntimeState>>,
    cursor_grab_requested: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, VK_F8,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

    let mut prev_f8 = false;
    let mut prev_toggle_aim = false;
    let mut prev_toggle_grab = false;
    let mut aim_locked = false;
    let mut prev_down: HashSet<String> = HashSet::new();
    let mut wasd_active = false;
    let mut last_wasd_pos: Option<(i32, i32)> = None;
    let mut aim_drag_pos: Option<(i32, i32)> = None;
    let mut last_cursor: Option<(i32, i32)> = None;
    let mut adb_pipe: Option<PersistentAdbPipe> = None;
    let mut active_holds: HashMap<u64, (i32, i32)> = HashMap::new();
    let mut last_adb_wasd_tick = Instant::now();
    let mut clip_guard = CursorClipGuard::new();

    while !stop_flag.load(Ordering::Relaxed) {
        let cfg = match shared.lock() {
            Ok(g) => g.clone(),
            Err(_) => break,
        };

        // Global F8 arm/disarm toggle
        let f8_down = is_vk_down(VK_F8 as i32);
        if f8_down && !prev_f8 {
            let new_armed = !cfg.armed;
            if let Ok(mut g) = shared.lock() {
                g.armed = new_armed;
            }
            if !new_armed {
                aim_locked = false;
                wasd_active = false;
                cursor_grab_requested.store(false, Ordering::Relaxed);
                clip_guard.set_clip(None);
            }
            if let Ok(mut st) = state.lock() {
                st.armed = new_armed;
                st.cursor_grabbed = false;
                st.last_action = if new_armed {
                    "Keymapper ARMED via F8".to_string()
                } else {
                    "Keymapper DISARMED via F8".to_string()
                };
            }
        }
        prev_f8 = f8_down;

        let active_window = find_active_window_rect();
        let scrcpy_rect = active_window
            .filter(|(is_scrcpy, _)| *is_scrcpy)
            .map(|(_, rect)| rect);
        let target_window_rect = active_window.map(|(_, rect)| rect);

        if !cfg.armed {
            adb_pipe = None;
            prev_down.clear();
            active_holds.clear();
            cursor_grab_requested.store(false, Ordering::Relaxed);
            clip_guard.set_clip(None);
            if let Ok(mut st) = state.lock() {
                st.armed = false;
                st.cursor_grabbed = false;
                st.scrcpy_focused = scrcpy_rect.is_some();
                st.backend = Some(cfg.backend);
                st.aim_locked = false;
            }
            std::thread::sleep(Duration::from_millis(25));
            continue;
        }

        // Check Cursor Grab & Lock toggle key (e.g., Ctrl)
        if cfg.profile.cursor_grab.enabled {
            if let Some(vk) = key_name_to_vk(&cfg.profile.cursor_grab.toggle_key) {
                let down = is_vk_down(vk);
                if down && !prev_toggle_grab && target_window_rect.is_some() {
                    let next_grab = !cursor_grab_requested.load(Ordering::Relaxed);
                    cursor_grab_requested.store(next_grab, Ordering::Relaxed);
                    if next_grab {
                        aim_locked = false;
                        aim_drag_pos = None;
                        last_cursor = None;
                    } else {
                        clip_guard.set_clip(None);
                    }
                    if let Ok(mut st) = state.lock() {
                        st.cursor_grabbed = next_grab;
                        st.aim_locked = aim_locked;
                        st.last_action = if next_grab {
                            format!(
                                "Cursor GRABBED & Locked ({})",
                                cfg.profile.cursor_grab.toggle_key
                            )
                        } else {
                            "Cursor UNLOCKED".to_string()
                        };
                    }
                }
                prev_toggle_grab = down;
            }
        } else if cursor_grab_requested.swap(false, Ordering::Relaxed) {
            clip_guard.set_clip(None);
        }

        // Auto-release cursor grab if target window loses focus (e.g., Alt+Tab)
        let mut cursor_grabbed =
            cfg.profile.cursor_grab.enabled && cursor_grab_requested.load(Ordering::Relaxed);
        if cursor_grabbed && target_window_rect.is_none() {
            cursor_grabbed = false;
            cursor_grab_requested.store(false, Ordering::Relaxed);
            clip_guard.set_clip(None);
            if let Ok(mut st) = state.lock() {
                st.last_action = "Cursor unlocked (window focus lost)".to_string();
            }
        }

        if let Ok(mut st) = state.lock() {
            st.armed = cfg.armed;
            st.scrcpy_focused = scrcpy_rect.is_some();
            st.backend = Some(cfg.backend);
            st.aim_locked = aim_locked;
            st.cursor_grabbed = cursor_grabbed;
        }

        // Confine cursor inside active window (or pin to WASD touch point to ignore mouse motion)
        if cursor_grabbed {
            if let Some(rect) = target_window_rect {
                if cfg.profile.cursor_grab.ignore_mouse_movement
                    && cfg.backend == InjectionBackend::ScrcpyWindow
                    && wasd_active
                {
                    if let Some((sx, sy)) = last_wasd_pos {
                        clip_guard.set_clip(Some((sx, sy, sx + 1, sy + 1)));
                    }
                } else {
                    let bounds = compute_clip_bounds(rect, cfg.profile.cursor_grab.confine_padding_px);
                    clip_guard.set_clip(Some(bounds));
                }
            }
        } else {
            clip_guard.set_clip(None);
        }

        // Check Aim-Lock toggle key (disabled while Cursor Grab is ignoring mouse movement)
        if cfg.profile.aim_look.enabled
            && !(cursor_grabbed && cfg.profile.cursor_grab.ignore_mouse_movement)
        {
            if let Some(vk) = key_name_to_vk(&cfg.profile.aim_look.toggle_key) {
                let down = is_vk_down(vk);
                if down && !prev_toggle_aim && (scrcpy_rect.is_some() || cfg.backend == InjectionBackend::PersistentAdb) {
                    aim_locked = !aim_locked;
                    aim_drag_pos = None;
                    last_cursor = None;
                    if let Ok(mut st) = state.lock() {
                        st.aim_locked = aim_locked;
                        st.last_action = if aim_locked {
                            "Aim-Look LOCKED".to_string()
                        } else {
                            "Aim-Look UNLOCKED".to_string()
                        };
                    }
                }
                prev_toggle_aim = down;
            }
        }

        // Only inject in ScrcpyWindow mode when Scrcpy window is focused
        if cfg.backend == InjectionBackend::ScrcpyWindow {
            adb_pipe = None;
            let Some((wx, wy, ww, wh)) = scrcpy_rect else {
                prev_down.clear();
                std::thread::sleep(Duration::from_millis(20));
                continue;
            };

            let to_screen = |nx: f32, ny: f32| -> (i32, i32) {
                let px = wx + (nx.clamp(0.02, 0.98) * ww as f32) as i32;
                let py = wy + (ny.clamp(0.02, 0.98) * wh as f32) as i32;
                (px, py)
            };

            let mut pressed_now = Vec::new();
            let mut dispatched_label: Option<String> = None;

            // 1. Tap / Action key bindings
            for b in &cfg.profile.bindings {
                if let Some(vk) = key_name_to_vk(&b.key) {
                    let is_down = is_vk_down(vk);
                    let id_key = format!("bind_{}", b.id);
                    if is_down {
                        pressed_now.push(b.key.clone());
                    }
                    let was_down = prev_down.contains(&id_key);
                    if is_down && !was_down {
                        prev_down.insert(id_key);
                        let (sx, sy) = to_screen(b.x, b.y);
                        let saved = get_cursor_pos();
                        if cursor_grabbed {
                            clip_guard.set_clip(None);
                        }
                        send_mouse_event(sx, sy, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTDOWN);
                        if !b.hold_mode {
                            std::thread::sleep(Duration::from_millis(12));
                            send_mouse_event(sx, sy, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTUP);
                            send_mouse_event(saved.0, saved.1, MOUSEEVENTF_MOVE);
                        } else {
                            active_holds.insert(b.id, (sx, sy));
                        }
                        if cursor_grabbed {
                            let bounds = compute_clip_bounds((wx, wy, ww, wh), cfg.profile.cursor_grab.confine_padding_px);
                            clip_guard.set_clip(Some(bounds));
                        }
                        dispatched_label = Some(format!("{} ({}) @ ({:.2}, {:.2})", b.label, b.key, b.x, b.y));
                    } else if !is_down && was_down {
                        prev_down.remove(&id_key);
                        if let Some((sx, sy)) = active_holds.remove(&b.id) {
                            send_mouse_event(sx, sy, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTUP);
                        }
                    }
                }
            }

            // 2. WASD Virtual Joystick
            if cfg.profile.wasd.enabled {
                let up = key_name_to_vk(&cfg.profile.wasd.key_up).map(is_vk_down).unwrap_or(false);
                let dn = key_name_to_vk(&cfg.profile.wasd.key_down).map(is_vk_down).unwrap_or(false);
                let lf = key_name_to_vk(&cfg.profile.wasd.key_left).map(is_vk_down).unwrap_or(false);
                let rt = key_name_to_vk(&cfg.profile.wasd.key_right).map(is_vk_down).unwrap_or(false);

                let mut dx = 0.0f32;
                let mut dy = 0.0f32;
                if up { dy -= 1.0; pressed_now.push(cfg.profile.wasd.key_up.clone()); }
                if dn { dy += 1.0; pressed_now.push(cfg.profile.wasd.key_down.clone()); }
                if lf { dx -= 1.0; pressed_now.push(cfg.profile.wasd.key_left.clone()); }
                if rt { dx += 1.0; pressed_now.push(cfg.profile.wasd.key_right.clone()); }

                if dx != 0.0 || dy != 0.0 {
                    let len = (dx * dx + dy * dy).sqrt();
                    dx /= len;
                    dy /= len;
                    let tx = cfg.profile.wasd.center_x + dx * cfg.profile.wasd.radius;
                    let ty = cfg.profile.wasd.center_y + dy * cfg.profile.wasd.radius;
                    let (sx, sy) = to_screen(tx, ty);

                    if !wasd_active {
                        let (cx, cy) = to_screen(cfg.profile.wasd.center_x, cfg.profile.wasd.center_y);
                        if cursor_grabbed && cfg.profile.cursor_grab.ignore_mouse_movement {
                            clip_guard.set_clip(Some((cx, cy, cx + 1, cy + 1)));
                            unsafe {
                                SetCursorPos(cx, cy);
                            }
                        }
                        send_mouse_event(cx, cy, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTDOWN);
                        std::thread::sleep(Duration::from_millis(6));
                        if cursor_grabbed && cfg.profile.cursor_grab.ignore_mouse_movement {
                            clip_guard.set_clip(Some((sx, sy, sx + 1, sy + 1)));
                            unsafe {
                                SetCursorPos(sx, sy);
                            }
                        }
                        send_mouse_event(sx, sy, MOUSEEVENTF_MOVE);
                        wasd_active = true;
                        last_wasd_pos = Some((sx, sy));
                        dispatched_label = Some("WASD Stick Active".to_string());
                    } else if last_wasd_pos != Some((sx, sy)) {
                        if cursor_grabbed && cfg.profile.cursor_grab.ignore_mouse_movement {
                            clip_guard.set_clip(Some((sx, sy, sx + 1, sy + 1)));
                            unsafe {
                                SetCursorPos(sx, sy);
                            }
                        }
                        send_mouse_event(sx, sy, MOUSEEVENTF_MOVE);
                        last_wasd_pos = Some((sx, sy));
                    } else if cursor_grabbed && cfg.profile.cursor_grab.ignore_mouse_movement {
                        let cur = get_cursor_pos();
                        if (cur.0 - sx).abs() > 1 || (cur.1 - sy).abs() > 1 {
                            unsafe {
                                SetCursorPos(sx, sy);
                            }
                            send_mouse_event(sx, sy, MOUSEEVENTF_MOVE);
                        }
                    }
                } else if wasd_active {
                    let (sx, sy) = last_wasd_pos.unwrap_or_else(|| {
                        to_screen(cfg.profile.wasd.center_x, cfg.profile.wasd.center_y)
                    });
                    send_mouse_event(sx, sy, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTUP);
                    wasd_active = false;
                    last_wasd_pos = None;
                    if cursor_grabbed {
                        let bounds = compute_clip_bounds((wx, wy, ww, wh), cfg.profile.cursor_grab.confine_padding_px);
                        clip_guard.set_clip(Some(bounds));
                    }
                }
            }

            // 3. Free-Look Aim & Mouse Fire/ADS when Aim-Look is locked (ignored when Cursor Grab ignores mouse movement)
            if aim_locked
                && !wasd_active
                && cfg.profile.aim_look.enabled
                && !(cursor_grabbed && cfg.profile.cursor_grab.ignore_mouse_movement)
            {
                let (anchor_px, anchor_py) =
                    to_screen(cfg.profile.aim_look.anchor_x, cfg.profile.aim_look.anchor_y);
                let cur = get_cursor_pos();
                if let Some((lx, ly)) = last_cursor {
                    let mdx = ((cur.0 - lx) as f32 * cfg.profile.aim_look.sensitivity) as i32;
                    let mdy = ((cur.1 - ly) as f32 * cfg.profile.aim_look.sensitivity) as i32;
                    if mdx != 0 || mdy != 0 {
                        let (ax, ay) = aim_drag_pos.unwrap_or((anchor_px, anchor_py));
                        let nx = (ax + mdx).clamp(wx + 20, wx + ww - 20);
                        let ny = (ay + mdy).clamp(wy + 20, wy + wh - 20);
                        if aim_drag_pos.is_none() {
                            send_mouse_event(anchor_px, anchor_py, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTDOWN);
                        }
                        send_mouse_event(nx, ny, MOUSEEVENTF_MOVE);
                        aim_drag_pos = Some((nx, ny));
                        // Re-center physical cursor smoothly if near edge
                        if (nx <= wx + 30) || (nx >= wx + ww - 30) || (ny <= wy + 30) || (ny >= wy + wh - 30) {
                            send_mouse_event(nx, ny, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTUP);
                            send_mouse_event(anchor_px, anchor_py, MOUSEEVENTF_MOVE);
                            aim_drag_pos = None;
                            last_cursor = Some((anchor_px, anchor_py));
                        } else {
                            last_cursor = Some(get_cursor_pos());
                        }
                    }
                } else {
                    send_mouse_event(anchor_px, anchor_py, MOUSEEVENTF_MOVE);
                    last_cursor = Some((anchor_px, anchor_py));
                }
            }

            if let Ok(mut st) = state.lock() {
                st.pressed_keys = pressed_now;
                if let Some(lbl) = dispatched_label {
                    st.last_action = lbl;
                    st.events_dispatched += 1;
                }
            }
        } else {
            // Persistent ADB Shell Backend
            let pipe_ready = match (&adb_pipe, &cfg.target_serial) {
                (Some(p), Some(serial)) => p.serial == *serial,
                _ => false,
            };
            if !pipe_ready {
                adb_pipe = None;
                if let (Some(adb), Some(serial)) = (&cfg.adb_path, &cfg.target_serial) {
                    adb_pipe = PersistentAdbPipe::open(adb, serial);
                }
            }

            if let Some(pipe) = adb_pipe.as_mut() {
                let (rw, rh) = if cfg.profile.landscape {
                    (
                        cfg.device_resolution.0.max(cfg.device_resolution.1),
                        cfg.device_resolution.0.min(cfg.device_resolution.1),
                    )
                } else {
                    (
                        cfg.device_resolution.0.min(cfg.device_resolution.1),
                        cfg.device_resolution.0.max(cfg.device_resolution.1),
                    )
                };

                let to_dev = |nx: f32, ny: f32| -> (i32, i32) {
                    (
                        (nx.clamp(0.01, 0.99) * rw as f32) as i32,
                        (ny.clamp(0.01, 0.99) * rh as f32) as i32,
                    )
                };

                let mut pressed_now = Vec::new();
                let mut dispatched_label: Option<String> = None;

                for b in &cfg.profile.bindings {
                    if let Some(vk) = key_name_to_vk(&b.key) {
                        let is_down = is_vk_down(vk);
                        let id_key = format!("adb_{}", b.id);
                        if is_down {
                            pressed_now.push(b.key.clone());
                        }
                        let was_down = prev_down.contains(&id_key);
                        if is_down && !was_down {
                            prev_down.insert(id_key);
                            let (dx, dy) = to_dev(b.x, b.y);
                            let cmd = if b.hold_mode {
                                format!("input motionevent DOWN {dx} {dy}")
                            } else {
                                format!("input tap {dx} {dy}")
                            };
                            let _ = pipe.send_line(&cmd);
                            dispatched_label = Some(format!("ADB {} ({}) @ {dx},{dy}", b.label, b.key));
                        } else if !is_down && was_down {
                            prev_down.remove(&id_key);
                            if b.hold_mode {
                                let (dx, dy) = to_dev(b.x, b.y);
                                let _ = pipe.send_line(&format!("input motionevent UP {dx} {dy}"));
                            }
                        }
                    }
                }

                if cfg.profile.wasd.enabled && last_adb_wasd_tick.elapsed() >= Duration::from_millis(32) {
                    last_adb_wasd_tick = Instant::now();
                    let up = key_name_to_vk(&cfg.profile.wasd.key_up).map(is_vk_down).unwrap_or(false);
                    let dn = key_name_to_vk(&cfg.profile.wasd.key_down).map(is_vk_down).unwrap_or(false);
                    let lf = key_name_to_vk(&cfg.profile.wasd.key_left).map(is_vk_down).unwrap_or(false);
                    let rt = key_name_to_vk(&cfg.profile.wasd.key_right).map(is_vk_down).unwrap_or(false);

                    let mut dx = 0.0f32;
                    let mut dy = 0.0f32;
                    if up { dy -= 1.0; pressed_now.push(cfg.profile.wasd.key_up.clone()); }
                    if dn { dy += 1.0; pressed_now.push(cfg.profile.wasd.key_down.clone()); }
                    if lf { dx -= 1.0; pressed_now.push(cfg.profile.wasd.key_left.clone()); }
                    if rt { dx += 1.0; pressed_now.push(cfg.profile.wasd.key_right.clone()); }

                    if dx != 0.0 || dy != 0.0 {
                        let len = (dx * dx + dy * dy).sqrt();
                        dx /= len;
                        dy /= len;
                        let tx = cfg.profile.wasd.center_x + dx * cfg.profile.wasd.radius;
                        let ty = cfg.profile.wasd.center_y + dy * cfg.profile.wasd.radius;
                        let (px, py) = to_dev(tx, ty);
                        if !wasd_active {
                            let (cx, cy) = to_dev(cfg.profile.wasd.center_x, cfg.profile.wasd.center_y);
                            let _ = pipe.send_line(&format!("input motionevent DOWN {cx} {cy}"));
                            let _ = pipe.send_line(&format!("input motionevent MOVE {px} {py}"));
                            wasd_active = true;
                            dispatched_label = Some("ADB WASD Stick Active".to_string());
                        } else {
                            let _ = pipe.send_line(&format!("input motionevent MOVE {px} {py}"));
                        }
                    } else if wasd_active {
                        let (cx, cy) = to_dev(cfg.profile.wasd.center_x, cfg.profile.wasd.center_y);
                        let _ = pipe.send_line(&format!("input motionevent UP {cx} {cy}"));
                        wasd_active = false;
                    }
                }

                if let Ok(mut st) = state.lock() {
                    st.pressed_keys = pressed_now;
                    if let Some(lbl) = dispatched_label {
                        st.last_action = lbl;
                        st.events_dispatched += 1;
                    }
                }
            }
        }

        std::thread::sleep(Duration::from_millis(8));
    }
}

#[cfg(not(windows))]
fn run_keymapper_loop(
    _shared: Arc<Mutex<KeymapperSharedConfig>>,
    _state: Arc<Mutex<KeymapperRuntimeState>>,
    _cursor_grab_requested: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
) {
    while !stop_flag.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_grab_defaults_use_ctrl_and_ignore_mouse() {
        let cfg = CursorGrabConfig::default();
        assert!(cfg.enabled);
        assert_eq!(cfg.toggle_key, "Ctrl");
        assert!(cfg.ignore_mouse_movement);
        assert_eq!(cfg.confine_padding_px, 4);
    }

    #[test]
    fn clip_bounds_clamp_safely() {
        assert_eq!(compute_clip_bounds((100, 200, 800, 600), 6), (106, 206, 894, 794));
        assert_eq!(compute_clip_bounds((0, 0, 20, 20), 50), (5, 5, 15, 15));
    }
}

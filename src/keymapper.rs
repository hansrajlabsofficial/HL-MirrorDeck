use crate::config::AppPaths;
use crate::runtime::hidden_command;
use crate::xtmapper::{
    AimInput, AndroidInputEvent, DiscreteBindingInput, DpadInput, SwipeBinding, XtMapperCore,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
    pub walk_modifier_key: String,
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
            walk_modifier_key: "Shift".to_string(),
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
    pub pan_radius_limit: f32,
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
            pan_radius_limit: 0.28,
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
    pub hide_cursor: bool,
    pub ignore_mouse_movement: bool,
    pub confine_padding_px: i32,
}

impl Default for CursorGrabConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            toggle_key: "Ctrl".to_string(),
            hide_cursor: true,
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
    pub swipes: Vec<SwipeBinding>,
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
            swipes: vec![SwipeBinding {
                id: 1,
                label: "Loot Scroll".into(),
                key: "V".into(),
                start_x: 0.66,
                start_y: 0.68,
                end_x: 0.66,
                end_y: 0.34,
                duration_ms: 140,
            }],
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
            swipes: Vec::new(),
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
            swipes: Vec::new(),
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
    pub last_android_event: String,
    pub events_dispatched: u64,
    pub pressed_keys: Vec<String>,
    pub active_pointers: Vec<(u8, String)>,
}

#[derive(Debug, Clone)]
pub struct KeymapperSharedConfig {
    pub armed: bool,
    pub auto_hide_portrait: bool,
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
            auto_hide_portrait: true,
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
            last_action: "XtMapper Ready (Press F8 or toggle Arm to activate)".to_string(),
            last_android_event: "Idle".to_string(),
            ..Default::default()
        }));
        let cursor_grab_requested = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let s_cfg = shared.clone();
        let s_state = state.clone();
        let s_grab = cursor_grab_requested.clone();
        let s_stop = stop_flag.clone();
        std::thread::Builder::new()
            .name("hl-xtmapper-loop".to_string())
            .spawn(move || {
                run_keymapper_loop(s_cfg, s_state, s_grab, s_stop);
            })
            .ok();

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
        auto_hide_portrait: bool,
        backend: InjectionBackend,
        profile: KeymapProfile,
        adb_path: Option<PathBuf>,
        target_serial: Option<String>,
        device_resolution: (u32, u32),
    ) {
        if let Ok(mut cfg) = self.shared.lock() {
            cfg.armed = armed;
            cfg.auto_hide_portrait = auto_hide_portrait;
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
struct CursorLockGuard {
    clip_active: bool,
    last_bounds: Option<(i32, i32, i32, i32)>,
    hidden: bool,
    blank_cursor: windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR,
}

#[cfg(windows)]
impl CursorLockGuard {
    fn new() -> Self {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateCursor, GetSystemMetrics, SM_CXCURSOR, SM_CYCURSOR,
        };

        // Ensure default system cursors are restored if a previous instance terminated unexpectedly.
        Self::restore_system_cursors();

        let blank_cursor = unsafe {
            let cx = GetSystemMetrics(SM_CXCURSOR).max(32);
            let cy = GetSystemMetrics(SM_CYCURSOR).max(32);
            let byte_len = (((cx + 7) / 8) * cy) as usize;
            let and_plane = vec![0xFFu8; byte_len];
            let xor_plane = vec![0x00u8; byte_len];
            CreateCursor(
                std::ptr::null_mut(),
                0,
                0,
                cx,
                cy,
                and_plane.as_ptr() as *const core::ffi::c_void,
                xor_plane.as_ptr() as *const core::ffi::c_void,
            )
        };

        Self {
            clip_active: false,
            last_bounds: None,
            hidden: false,
            blank_cursor,
        }
    }

    fn restore_system_cursors() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_SETCURSORS};
        unsafe {
            SystemParametersInfoW(SPI_SETCURSORS, 0, std::ptr::null_mut(), 0);
        }
    }

    fn set_hidden(&mut self, hide: bool) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CopyIcon, SetSystemCursor, OCR_APPSTARTING, OCR_CROSS, OCR_HAND, OCR_IBEAM, OCR_NO,
            OCR_NORMAL, OCR_SIZEALL, OCR_SIZENESW, OCR_SIZENS, OCR_SIZENWSE, OCR_SIZEWE, OCR_UP,
            OCR_WAIT,
        };

        if hide == self.hidden {
            return;
        }

        if hide {
            if !self.blank_cursor.is_null() {
                const CURSOR_IDS: &[u32] = &[
                    OCR_NORMAL,
                    OCR_IBEAM,
                    OCR_WAIT,
                    OCR_CROSS,
                    OCR_UP,
                    OCR_SIZENWSE,
                    OCR_SIZENESW,
                    OCR_SIZEWE,
                    OCR_SIZENS,
                    OCR_SIZEALL,
                    OCR_NO,
                    OCR_HAND,
                    OCR_APPSTARTING,
                ];
                unsafe {
                    for &cid in CURSOR_IDS {
                        let copy = CopyIcon(self.blank_cursor);
                        if !copy.is_null() {
                            SetSystemCursor(copy, cid);
                        }
                    }
                }
                self.hidden = true;
            }
        } else {
            Self::restore_system_cursors();
            self.hidden = false;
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
                    self.clip_active = true;
                    self.last_bounds = Some((left, top, right, bottom));
                }
            }
            None => {
                if self.clip_active || self.last_bounds.is_some() {
                    unsafe {
                        ClipCursor(std::ptr::null());
                    }
                    self.clip_active = false;
                    self.last_bounds = None;
                }
            }
        }
    }

    fn apply(&mut self, bounds: Option<(i32, i32, i32, i32)>, hide_cursor: bool) {
        self.set_clip(bounds);
        self.set_hidden(hide_cursor);
    }
}

#[cfg(windows)]
impl Drop for CursorLockGuard {
    fn drop(&mut self) {
        self.apply(None, false);
        if !self.blank_cursor.is_null() {
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyCursor(self.blank_cursor);
            }
        }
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
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, VK_F8, VK_RBUTTON,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

    let mut xtmapper = XtMapperCore::new();
    let mut prev_f8 = false;
    let mut prev_toggle_aim = false;
    let mut prev_toggle_grab = false;
    let mut aim_locked = false;
    let mut last_cursor: Option<(i32, i32)> = None;
    let mut adb_pipe: Option<PersistentAdbPipe> = None;
    let mut active_scrcpy_pointer: Option<u8> = None;
    let mut last_wasd_screen_pos: Option<(i32, i32)> = None;
    let mut cursor_guard = CursorLockGuard::new();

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
                last_cursor = None;
                active_scrcpy_pointer = None;
                last_wasd_screen_pos = None;
                cursor_grab_requested.store(false, Ordering::Relaxed);
                cursor_guard.apply(None, false);
                let _ = xtmapper.reset();
            }
            if let Ok(mut st) = state.lock() {
                st.armed = new_armed;
                st.cursor_grabbed = false;
                st.active_pointers.clear();
                st.last_action = if new_armed {
                    "XtMapper ARMED via F8".to_string()
                } else {
                    "XtMapper DISARMED via F8".to_string()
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
            active_scrcpy_pointer = None;
            last_wasd_screen_pos = None;
            cursor_grab_requested.store(false, Ordering::Relaxed);
            cursor_guard.apply(None, false);
            let _ = xtmapper.reset();
            if let Ok(mut st) = state.lock() {
                st.armed = false;
                st.cursor_grabbed = false;
                st.scrcpy_focused = scrcpy_rect.is_some();
                st.backend = Some(cfg.backend);
                st.aim_locked = false;
                st.active_pointers.clear();
            }
            std::thread::sleep(Duration::from_millis(25));
            continue;
        }

        // Cursor Grab & Lock toggle key (default: Ctrl)
        if cfg.profile.cursor_grab.enabled {
            if let Some(vk) = key_name_to_vk(&cfg.profile.cursor_grab.toggle_key) {
                let down = is_vk_down(vk);
                if down && !prev_toggle_grab && target_window_rect.is_some() {
                    let next_grab = !cursor_grab_requested.load(Ordering::Relaxed);
                    cursor_grab_requested.store(next_grab, Ordering::Relaxed);
                    if next_grab {
                        aim_locked = false;
                        last_cursor = None;
                    } else {
                        cursor_guard.apply(None, false);
                    }
                    if let Ok(mut st) = state.lock() {
                        st.cursor_grabbed = next_grab;
                        st.aim_locked = aim_locked;
                        st.last_action = if next_grab {
                            format!(
                                "Cursor HIDDEN & Locked ({})",
                                cfg.profile.cursor_grab.toggle_key
                            )
                        } else {
                            "Cursor UNLOCKED & Visible".to_string()
                        };
                    }
                }
                prev_toggle_grab = down;
            }
        } else if cursor_grab_requested.swap(false, Ordering::Relaxed) {
            cursor_guard.apply(None, false);
        }

        // Auto-release cursor grab & restore cursor visibility if target window loses focus
        let mut cursor_grabbed =
            cfg.profile.cursor_grab.enabled && cursor_grab_requested.load(Ordering::Relaxed);
        if cursor_grabbed && target_window_rect.is_none() {
            cursor_grabbed = false;
            cursor_grab_requested.store(false, Ordering::Relaxed);
            cursor_guard.apply(None, false);
            if let Ok(mut st) = state.lock() {
                st.last_action = "Cursor unlocked & restored (window focus lost)".to_string();
            }
        }

        // Aim-Look toggle key (suppressed if Cursor Grab ignores mouse movement)
        if cfg.profile.aim_look.enabled
            && !(cursor_grabbed && cfg.profile.cursor_grab.ignore_mouse_movement)
        {
            if let Some(vk) = key_name_to_vk(&cfg.profile.aim_look.toggle_key) {
                let down = is_vk_down(vk);
                if down
                    && !prev_toggle_aim
                    && (scrcpy_rect.is_some() || cfg.backend == InjectionBackend::PersistentAdb)
                {
                    aim_locked = !aim_locked;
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

        // If ScrcpyWindow backend is active and Scrcpy window isn't focused, reset pointers safely
        if cfg.backend == InjectionBackend::ScrcpyWindow && scrcpy_rect.is_none() {
            adb_pipe = None;
            let _ = xtmapper.reset();
            active_scrcpy_pointer = None;
            last_wasd_screen_pos = None;
            if let Ok(mut st) = state.lock() {
                st.armed = cfg.armed;
                st.scrcpy_focused = false;
                st.cursor_grabbed = cursor_grabbed;
                st.aim_locked = aim_locked;
                st.active_pointers.clear();
            }
            if cursor_grabbed {
                if let Some(rect) = target_window_rect {
                    let bounds = compute_clip_bounds(rect, cfg.profile.cursor_grab.confine_padding_px);
                    cursor_guard.apply(Some(bounds), true);
                }
            } else {
                cursor_guard.apply(None, false);
            }
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }

        // In Portrait mode (e.g. Android Home Screen / non-game apps) with a Landscape game profile,
        // automatically pause keymap injection and keep normal mouse cursor visible.
        if let Some((_, _, ww, wh)) = scrcpy_rect {
            if cfg.auto_hide_portrait && cfg.profile.landscape && ww < wh {
                let _ = xtmapper.reset();
                active_scrcpy_pointer = None;
                last_wasd_screen_pos = None;
                aim_locked = false;
                if cursor_grab_requested.swap(false, Ordering::Relaxed) {
                    cursor_grabbed = false;
                }
                cursor_guard.apply(None, false);
                if let Ok(mut st) = state.lock() {
                    st.armed = cfg.armed;
                    st.scrcpy_focused = true;
                    st.cursor_grabbed = false;
                    st.aim_locked = false;
                    st.active_pointers.clear();
                    st.last_action = "Portrait screen — normal mouse active".to_string();
                }
                std::thread::sleep(Duration::from_millis(25));
                continue;
            }
        }

        // Build PC Peripheral Snapshot -> XtMapperCore
        let mut pressed_now = Vec::new();
        let up = key_name_to_vk(&cfg.profile.wasd.key_up).map(is_vk_down).unwrap_or(false);
        let dn = key_name_to_vk(&cfg.profile.wasd.key_down).map(is_vk_down).unwrap_or(false);
        let lf = key_name_to_vk(&cfg.profile.wasd.key_left).map(is_vk_down).unwrap_or(false);
        let rt = key_name_to_vk(&cfg.profile.wasd.key_right).map(is_vk_down).unwrap_or(false);
        let walk_mod = key_name_to_vk(&cfg.profile.wasd.walk_modifier_key)
            .map(is_vk_down)
            .unwrap_or(false);
        if up { pressed_now.push(cfg.profile.wasd.key_up.clone()); }
        if dn { pressed_now.push(cfg.profile.wasd.key_down.clone()); }
        if lf { pressed_now.push(cfg.profile.wasd.key_left.clone()); }
        if rt { pressed_now.push(cfg.profile.wasd.key_right.clone()); }

        let dpad = DpadInput {
            enabled: cfg.profile.wasd.enabled,
            center_x: cfg.profile.wasd.center_x,
            center_y: cfg.profile.wasd.center_y,
            radius: cfg.profile.wasd.radius,
            up,
            down: dn,
            left: lf,
            right: rt,
            walk_modifier: walk_mod,
        };

        let bindings: Vec<DiscreteBindingInput> = cfg
            .profile
            .bindings
            .iter()
            .map(|b| {
                let is_down = key_name_to_vk(&b.key).map(is_vk_down).unwrap_or(false);
                if is_down {
                    pressed_now.push(b.key.clone());
                }
                DiscreteBindingInput {
                    id: b.id,
                    x: b.x,
                    y: b.y,
                    hold_mode: b.hold_mode,
                    pressed: is_down,
                }
            })
            .collect();

        let swipes: Vec<(SwipeBinding, bool)> = cfg
            .profile
            .swipes
            .iter()
            .map(|sw| {
                let is_down = key_name_to_vk(&sw.key).map(is_vk_down).unwrap_or(false);
                if is_down {
                    pressed_now.push(sw.key.clone());
                }
                (sw.clone(), is_down)
            })
            .collect();

        let ignore_mouse = cursor_grabbed && cfg.profile.cursor_grab.ignore_mouse_movement;
        let (delta_x, delta_y) = if aim_locked && !ignore_mouse {
            let cur = get_cursor_pos();
            let (norm_w, norm_h) = scrcpy_rect
                .map(|(_, _, w, h)| (w.max(1) as f32, h.max(1) as f32))
                .unwrap_or((1920.0, 1080.0));
            let res = if let Some((lx, ly)) = last_cursor {
                ((cur.0 - lx) as f32 / norm_w, (cur.1 - ly) as f32 / norm_h)
            } else {
                (0.0, 0.0)
            };
            last_cursor = Some(cur);
            res
        } else {
            last_cursor = None;
            (0.0, 0.0)
        };

        let aim = AimInput {
            enabled: cfg.profile.aim_look.enabled && !ignore_mouse,
            locked: aim_locked && !ignore_mouse,
            anchor_x: cfg.profile.aim_look.anchor_x,
            anchor_y: cfg.profile.aim_look.anchor_y,
            sensitivity: cfg.profile.aim_look.sensitivity,
            delta_x,
            delta_y,
            pan_radius_limit: cfg.profile.aim_look.pan_radius_limit,
        };

        let ads_pressed = aim_locked
            && !ignore_mouse
            && cfg.profile.aim_look.ads_on_right_click
            && is_vk_down(VK_RBUTTON as i32);

        // Translate PC inputs -> ordered AndroidInputEvent stream via XtMapperCore
        let android_events = xtmapper.step(
            &dpad,
            &aim,
            false,
            (cfg.profile.aim_look.fire_x, cfg.profile.aim_look.fire_y),
            ads_pressed,
            (cfg.profile.aim_look.ads_x, cfg.profile.aim_look.ads_y),
            &bindings,
            &swipes,
            0,
            (0.5, 0.5),
        );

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

        let mut last_event_str: Option<String> = None;

        if cfg.backend == InjectionBackend::ScrcpyWindow {
            adb_pipe = None;
            let (wx, wy, ww, wh) = scrcpy_rect.unwrap();
            let to_screen = |nx: f32, ny: f32| -> (i32, i32) {
                (
                    wx + (nx.clamp(0.02, 0.98) * ww as f32) as i32,
                    wy + (ny.clamp(0.02, 0.98) * wh as f32) as i32,
                )
            };

            let dpad_id = xtmapper.pool.get_id(&crate::xtmapper::PointerTag::Dpad);
            for ev in &android_events {
                last_event_str = Some(ev.format_for_hud(rw, rh));
                match *ev {
                    AndroidInputEvent::TouchDown { pointer_id, x, y } => {
                        let (sx, sy) = to_screen(x, y);
                        // Release any prior single-cursor hold cleanly if a higher-priority slot claims it
                        if let Some(prev_id) = active_scrcpy_pointer {
                            if prev_id != pointer_id {
                                send_mouse_event(sx, sy, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTUP);
                            }
                        }
                        if cursor_grabbed && ignore_mouse && Some(pointer_id) == dpad_id {
                            cursor_guard.apply(
                                Some((sx, sy, sx + 1, sy + 1)),
                                true,
                            );
                            unsafe {
                                SetCursorPos(sx, sy);
                            }
                            last_wasd_screen_pos = Some((sx, sy));
                        }
                        send_mouse_event(sx, sy, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTDOWN);
                        active_scrcpy_pointer = Some(pointer_id);
                    }
                    AndroidInputEvent::TouchMove { pointer_id, x, y } => {
                        if active_scrcpy_pointer == Some(pointer_id) || active_scrcpy_pointer.is_none() {
                            let (sx, sy) = to_screen(x, y);
                            if cursor_grabbed && ignore_mouse && Some(pointer_id) == dpad_id {
                                cursor_guard.apply(
                                    Some((sx, sy, sx + 1, sy + 1)),
                                    true,
                                );
                                unsafe {
                                    SetCursorPos(sx, sy);
                                }
                                last_wasd_screen_pos = Some((sx, sy));
                            }
                            send_mouse_event(sx, sy, MOUSEEVENTF_MOVE);
                            active_scrcpy_pointer = Some(pointer_id);
                        }
                    }
                    AndroidInputEvent::TouchUp { pointer_id, x, y } => {
                        if active_scrcpy_pointer == Some(pointer_id) {
                            let (sx, sy) = to_screen(x, y);
                            send_mouse_event(sx, sy, MOUSEEVENTF_MOVE | MOUSEEVENTF_LEFTUP);
                            active_scrcpy_pointer = None;
                            if Some(pointer_id) == dpad_id {
                                last_wasd_screen_pos = None;
                            }
                        }
                    }
                }
            }

            // Maintain cursor visibility hiding & grab protection while active
            if cursor_grabbed {
                if ignore_mouse && dpad_id.is_some() {
                    if let Some((sx, sy)) = last_wasd_screen_pos {
                        cursor_guard.apply(Some((sx, sy, sx + 1, sy + 1)), true);
                        let cur = get_cursor_pos();
                        if (cur.0 - sx).abs() > 1 || (cur.1 - sy).abs() > 1 {
                            unsafe {
                                SetCursorPos(sx, sy);
                            }
                            send_mouse_event(sx, sy, MOUSEEVENTF_MOVE);
                        }
                    }
                } else {
                    let bounds = compute_clip_bounds((wx, wy, ww, wh), cfg.profile.cursor_grab.confine_padding_px);
                    cursor_guard.apply(Some(bounds), true);
                }
            } else {
                cursor_guard.apply(None, false);
            }
        } else {
            // Persistent ADB Shell Backend: direct Android `input motionevent` translation
            if cursor_grabbed {
                if let Some(rect) = target_window_rect {
                    let bounds = compute_clip_bounds(rect, cfg.profile.cursor_grab.confine_padding_px);
                    cursor_guard.apply(Some(bounds), true);
                }
            } else {
                cursor_guard.apply(None, false);
            }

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
                let to_dev = |nx: f32, ny: f32| -> (i32, i32) {
                    (
                        (nx.clamp(0.01, 0.99) * rw as f32) as i32,
                        (ny.clamp(0.01, 0.99) * rh as f32) as i32,
                    )
                };

                for ev in &android_events {
                    last_event_str = Some(ev.format_for_hud(rw, rh));
                    let cmd = match *ev {
                        AndroidInputEvent::TouchDown { x, y, .. } => {
                            let (px, py) = to_dev(x, y);
                            format!("input motionevent DOWN {px} {py}")
                        }
                        AndroidInputEvent::TouchMove { x, y, .. } => {
                            let (px, py) = to_dev(x, y);
                            format!("input motionevent MOVE {px} {py}")
                        }
                        AndroidInputEvent::TouchUp { x, y, .. } => {
                            let (px, py) = to_dev(x, y);
                            format!("input motionevent UP {px} {py}")
                        }
                    };
                    let _ = pipe.send_line(&cmd);
                }
            }
        }

        if let Ok(mut st) = state.lock() {
            st.armed = cfg.armed;
            st.scrcpy_focused = scrcpy_rect.is_some();
            st.backend = Some(cfg.backend);
            st.aim_locked = aim_locked && !ignore_mouse;
            st.cursor_grabbed = cursor_grabbed;
            st.pressed_keys = pressed_now;
            st.active_pointers = xtmapper.pool.active_summary();
            if let Some(ev_str) = last_event_str {
                st.last_android_event = ev_str.clone();
                st.last_action = ev_str;
                st.events_dispatched += android_events.len() as u64;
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
    fn cursor_grab_defaults_use_ctrl_hide_and_ignore_mouse() {
        let cfg = CursorGrabConfig::default();
        assert!(cfg.enabled);
        assert_eq!(cfg.toggle_key, "Ctrl");
        assert!(cfg.hide_cursor);
        assert!(cfg.ignore_mouse_movement);
        assert_eq!(cfg.confine_padding_px, 4);
    }

    #[test]
    fn clip_bounds_clamp_safely() {
        assert_eq!(compute_clip_bounds((100, 200, 800, 600), 6), (106, 206, 894, 794));
        assert_eq!(compute_clip_bounds((0, 0, 20, 20), 50), (5, 5, 15, 15));
    }
}

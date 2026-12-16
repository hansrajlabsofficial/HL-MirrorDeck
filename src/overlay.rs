use crate::config::OverlaySettings;
use crate::keymapper::{KeymapProfile, KeymapperRuntimeState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
struct OverlaySnapshot {
    settings: OverlaySettings,
    profile: KeymapProfile,
    runtime: KeymapperRuntimeState,
}

pub struct KeymapOverlayManager {
    settings: Arc<Mutex<OverlaySettings>>,
    profile: Arc<Mutex<KeymapProfile>>,
    runtime_state: Arc<Mutex<KeymapperRuntimeState>>,
    stop_flag: Arc<AtomicBool>,
}

impl KeymapOverlayManager {
    pub fn start(
        initial_settings: OverlaySettings,
        initial_profile: KeymapProfile,
        runtime_state: Arc<Mutex<KeymapperRuntimeState>>,
    ) -> Self {
        let settings = Arc::new(Mutex::new(initial_settings));
        let profile = Arc::new(Mutex::new(initial_profile));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let s_opts = settings.clone();
        let s_prof = profile.clone();
        let s_state = runtime_state.clone();
        let s_stop = stop_flag.clone();

        let _ = std::thread::Builder::new()
            .name("hl-keymap-overlay".to_string())
            .spawn(move || {
                run_overlay_loop(s_opts, s_prof, s_state, s_stop);
            });

        Self {
            settings,
            profile,
            runtime_state,
            stop_flag,
        }
    }

    pub fn update(&self, new_settings: OverlaySettings, new_profile: KeymapProfile) {
        if let Ok(mut g) = self.settings.lock() {
            *g = new_settings;
        }
        if let Ok(mut p) = self.profile.lock() {
            *p = new_profile;
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.settings.lock().map(|g| g.enabled).unwrap_or(false)
    }

    #[allow(dead_code)]
    pub fn runtime_state(&self) -> KeymapperRuntimeState {
        self.runtime_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

impl Drop for KeymapOverlayManager {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

/// Computes the byte alpha (`0..=255`) from a normalized `0.15..=1.0` opacity value.
pub fn opacity_to_alpha_byte(opacity: f32) -> u8 {
    (opacity.clamp(0.15, 1.0) * 255.0).round() as u8
}

/// Determines whether the on-screen keymap overlay should currently be visible.
pub fn should_show_overlay(
    opts: &OverlaySettings,
    prof: &KeymapProfile,
    rt: &KeymapperRuntimeState,
    rect: (i32, i32, i32, i32),
    is_foreground: bool,
) -> bool {
    if !opts.enabled {
        return false;
    }
    if opts.only_when_armed && !rt.armed {
        return false;
    }
    if opts.auto_hide_portrait && prof.landscape && rect.2 < rect.3 {
        return false;
    }
    if opts.only_when_focused && !is_foreground {
        return false;
    }
    true
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F10};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    // Distinct near-black colorkey so normal black/dark text & strokes remain opaque.
    const TRANSPARENT_COLORKEY: COLORREF = 0x0003_0201; // RGB(1, 2, 3)

    const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    struct OverlayPaintData {
        snapshot: Mutex<Option<OverlaySnapshot>>,
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct ScrcpyWindowTarget {
        hwnd: HWND,
        rect: (i32, i32, i32, i32),
        is_foreground: bool,
    }

    unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        let lower = title.to_lowercase();
        let is_scrcpy = (title.starts_with("HL-MirrorDeck |") || lower.contains("scrcpy"))
            && title != "HL-MirrorDeck-Overlay";
        if !is_scrcpy {
            return 1;
        }

        let mut crect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(hwnd, &mut crect) == 0 {
            return 1;
        }
        let mut tl = POINT {
            x: crect.left,
            y: crect.top,
        };
        let mut br = POINT {
            x: crect.right,
            y: crect.bottom,
        };
        if ClientToScreen(hwnd, &mut tl) == 0 || ClientToScreen(hwnd, &mut br) == 0 {
            return 1;
        }
        let w = br.x - tl.x;
        let h = br.y - tl.y;
        if w < 120 || h < 120 {
            return 1;
        }

        let fg = GetForegroundWindow();
        let out = &mut *(lparam as *mut Option<ScrcpyWindowTarget>);
        let is_fg = fg == hwnd;
        // Prefer the foreground Scrcpy window if multiple exist
        if out.is_none() || is_fg {
            *out = Some(ScrcpyWindowTarget {
                hwnd,
                rect: (tl.x, tl.y, w, h),
                is_foreground: is_fg,
            });
            if is_fg {
                return 0;
            }
        }
        1
    }

    fn find_scrcpy_target() -> Option<ScrcpyWindowTarget> {
        let mut found: Option<ScrcpyWindowTarget> = None;
        unsafe {
            EnumWindows(
                Some(enum_windows_cb),
                (&mut found as *mut Option<ScrcpyWindowTarget>) as LPARAM,
            );
        }
        found
    }

    unsafe extern "system" fn overlay_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_NCCREATE => {
                let cs = &*(lparam as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const OverlayPaintData;
                let mut ps = std::mem::zeroed::<PAINTSTRUCT>();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !ptr.is_null() {
                    let data = &*ptr;
                    if let Ok(guard) = data.snapshot.lock() {
                        if let Some(snap) = guard.as_ref() {
                            paint_overlay(hwnd, hdc, snap);
                        }
                    }
                }
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn paint_overlay(hwnd: HWND, hdc: HDC, snap: &OverlaySnapshot) {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetClientRect(hwnd, &mut rc) == 0 {
            return;
        }
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);

        let mem_dc = CreateCompatibleDC(hdc);
        let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
        let old_bmp = SelectObject(mem_dc, mem_bmp);

        // Clear background with transparent colorkey
        let bg_brush = CreateSolidBrush(TRANSPARENT_COLORKEY);
        FillRect(mem_dc, &rc, bg_brush);
        DeleteObject(bg_brush);

        SetBkMode(mem_dc, TRANSPARENT as i32);

        let font_key = create_font(15, true);
        let font_label = create_font(12, false);
        let font_hud = create_font(13, true);

        let gold = rgb(244, 196, 48);
        let emerald = rgb(46, 204, 113);
        let white = rgb(245, 247, 252);
        let muted = rgb(190, 198, 214);
        let dark_badge = rgb(18, 22, 32);
        let active_badge = rgb(26, 72, 46);

        // 1. Optional compact HUD status banner at top-left
        if snap.settings.show_hud_banner {
            let status_text = format!(
                "HL-MirrorDeck | {} | {} | F10 Overlay",
                if snap.runtime.armed { "ARMED (F8)" } else { "Standby (F8)" },
                if snap.runtime.cursor_grabbed {
                    "Cursor Locked"
                } else if snap.runtime.aim_locked {
                    "Aim Locked"
                } else {
                    "Keymap HUD"
                }
            );
            let pill_w = (status_text.len() as i32 * 7 + 28).min(w - 20).max(180);
            let border_col = if snap.runtime.armed { emerald } else { gold };
            draw_round_pill(mem_dc, 12, 10, 12 + pill_w, 36, dark_badge, border_col);
            let old_f = SelectObject(mem_dc, font_hud);
            SetTextColor(mem_dc, if snap.runtime.armed { emerald } else { gold });
            draw_text_centered(mem_dc, &status_text, 12, 10, 12 + pill_w, 36);
            SelectObject(mem_dc, old_f);
        }

        // 2. WASD Virtual Joystick Ring
        if snap.profile.wasd.enabled {
            let cx = (snap.profile.wasd.center_x * w as f32) as i32;
            let cy = (snap.profile.wasd.center_y * h as f32) as i32;
            let r = ((snap.profile.wasd.radius * w as f32) as i32).clamp(32, 120);

            let up_on = is_pressed(&snap.runtime.pressed_keys, &snap.profile.wasd.key_up);
            let dn_on = is_pressed(&snap.runtime.pressed_keys, &snap.profile.wasd.key_down);
            let lf_on = is_pressed(&snap.runtime.pressed_keys, &snap.profile.wasd.key_left);
            let rt_on = is_pressed(&snap.runtime.pressed_keys, &snap.profile.wasd.key_right);
            let any_wasd = snap.settings.highlight_active && (up_on || dn_on || lf_on || rt_on);

            let ring_col = if any_wasd { emerald } else { gold };
            draw_circle_outline(mem_dc, cx, cy, r, dark_badge, ring_col, 2);

            // Inner stick nub (shifts toward pressed direction)
            let mut dx = 0;
            let mut dy = 0;
            if up_on { dy -= r / 2; }
            if dn_on { dy += r / 2; }
            if lf_on { dx -= r / 2; }
            if rt_on { dx += r / 2; }
            draw_circle_outline(mem_dc, cx + dx, cy + dy, 12, ring_col, white, 1);

            // Directional labels
            let old_f = SelectObject(mem_dc, font_label);
            let draw_dir = |key: &str, active: bool, x: i32, y: i32| {
                SetTextColor(mem_dc, if active && snap.settings.highlight_active { emerald } else { white });
                draw_text_centered(mem_dc, key, x - 16, y - 10, x + 16, y + 10);
            };
            draw_dir(&snap.profile.wasd.key_up, up_on, cx, cy - r + 14);
            draw_dir(&snap.profile.wasd.key_down, dn_on, cx, cy + r - 14);
            draw_dir(&snap.profile.wasd.key_left, lf_on, cx - r + 14, cy);
            draw_dir(&snap.profile.wasd.key_right, rt_on, cx + r - 14, cy);
            SelectObject(mem_dc, old_f);
        }

        // 3. Mouse Aim-Look Node
        if snap.profile.aim_look.enabled {
            let ax = (snap.profile.aim_look.anchor_x * w as f32) as i32;
            let ay = (snap.profile.aim_look.anchor_y * h as f32) as i32;
            let aim_col = if snap.runtime.aim_locked { emerald } else { gold };
            draw_circle_outline(mem_dc, ax, ay, 22, dark_badge, aim_col, 2);
            let old_f = SelectObject(mem_dc, font_label);
            SetTextColor(mem_dc, aim_col);
            draw_text_centered(
                mem_dc,
                &format!("AIM {}", snap.profile.aim_look.toggle_key),
                ax - 36,
                ay - 10,
                ax + 36,
                ay + 10,
            );
            SelectObject(mem_dc, old_f);
        }

        // 4. Key & Mouse Action Bindings
        for b in &snap.profile.bindings {
            let bx = (b.x * w as f32) as i32;
            let by = (b.y * h as f32) as i32;
            let pressed = snap.settings.highlight_active
                && is_pressed(&snap.runtime.pressed_keys, &b.key);
            let fill = if pressed { active_badge } else { dark_badge };
            let border = if pressed { emerald } else { gold };

            let radius = if b.key.len() > 2 { 22 } else { 18 };
            draw_circle_outline(mem_dc, bx, by, radius, fill, border, 2);

            let old_f = SelectObject(mem_dc, font_key);
            SetTextColor(mem_dc, if pressed { emerald } else { white });
            draw_text_centered(
                mem_dc,
                &short_key_label(&b.key),
                bx - radius,
                by - radius,
                bx + radius,
                by + radius,
            );
            SelectObject(mem_dc, old_f);

            if snap.settings.show_labels && !b.label.is_empty() {
                let old_lf = SelectObject(mem_dc, font_label);
                SetTextColor(mem_dc, muted);
                draw_text_centered(
                    mem_dc,
                    &b.label,
                    bx - 48,
                    by + radius + 2,
                    bx + 48,
                    by + radius + 18,
                );
                SelectObject(mem_dc, old_lf);
            }
        }

        BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);

        DeleteObject(font_key);
        DeleteObject(font_label);
        DeleteObject(font_hud);
        SelectObject(mem_dc, old_bmp);
        DeleteObject(mem_bmp);
        DeleteDC(mem_dc);
    }

    fn is_pressed(pressed_keys: &[String], key: &str) -> bool {
        pressed_keys.iter().any(|k| k.eq_ignore_ascii_case(key))
    }

    fn short_key_label(key: &str) -> String {
        match key {
            "Space" => "SPC".to_string(),
            "Shift" => "SHF".to_string(),
            "Backquote" => "`".to_string(),
            "MouseLeft" => "LMB".to_string(),
            "MouseRight" => "RMB".to_string(),
            "MouseMiddle" => "MMB".to_string(),
            other => other.to_string(),
        }
    }

    unsafe fn create_font(height: i32, bold: bool) -> HFONT {
        let face = to_wide("Segoe UI");
        CreateFontW(
            height,
            0,
            0,
            0,
            if bold { 700 } else { 500 },
            0,
            0,
            0,
            0,
            0,
            0,
            5, // CLEARTYPE_QUALITY
            0,
            face.as_ptr(),
        )
    }

    unsafe fn draw_circle_outline(
        hdc: HDC,
        cx: i32,
        cy: i32,
        r: i32,
        fill: COLORREF,
        stroke: COLORREF,
        width: i32,
    ) {
        let pen = CreatePen(PS_SOLID as i32, width, stroke);
        let brush = CreateSolidBrush(fill);
        let old_p = SelectObject(hdc, pen);
        let old_b = SelectObject(hdc, brush);
        Ellipse(hdc, cx - r, cy - r, cx + r, cy + r);
        SelectObject(hdc, old_p);
        SelectObject(hdc, old_b);
        DeleteObject(pen);
        DeleteObject(brush);
    }

    unsafe fn draw_round_pill(
        hdc: HDC,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        fill: COLORREF,
        stroke: COLORREF,
    ) {
        let pen = CreatePen(PS_SOLID as i32, 1, stroke);
        let brush = CreateSolidBrush(fill);
        let old_p = SelectObject(hdc, pen);
        let old_b = SelectObject(hdc, brush);
        RoundRect(hdc, left, top, right, bottom, 10, 10);
        SelectObject(hdc, old_p);
        SelectObject(hdc, old_b);
        DeleteObject(pen);
        DeleteObject(brush);
    }

    unsafe fn draw_text_centered(
        hdc: HDC,
        text: &str,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    ) {
        let mut r = RECT {
            left,
            top,
            right,
            bottom,
        };
        let wide = to_wide(text);
        DrawTextW(
            hdc,
            wide.as_ptr(),
            (wide.len() - 1) as i32,
            &mut r,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }

    pub fn run_overlay_loop(
        settings: Arc<Mutex<OverlaySettings>>,
        profile: Arc<Mutex<KeymapProfile>>,
        runtime_state: Arc<Mutex<KeymapperRuntimeState>>,
        stop_flag: Arc<AtomicBool>,
    ) {
        unsafe {
            let class_name = to_wide("HLMirrorDeckKeymapOverlayClass");
            let win_title = to_wide("HL-MirrorDeck-Overlay");

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(overlay_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: null_mut(),
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);

            let paint_data = Box::new(OverlayPaintData {
                snapshot: Mutex::new(None),
            });
            let paint_ptr = Box::into_raw(paint_data);

            let ex_style = WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE;

            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                win_title.as_ptr(),
                WS_POPUP,
                0,
                0,
                400,
                300,
                null_mut(),
                null_mut(),
                null_mut(),
                paint_ptr as *const c_void,
            );

            if hwnd.is_null() {
                drop(Box::from_raw(paint_ptr));
                return;
            }

            let mut last_alpha: u8 = 200;
            SetLayeredWindowAttributes(
                hwnd,
                TRANSPARENT_COLORKEY,
                last_alpha,
                LWA_COLORKEY | LWA_ALPHA,
            );

            let mut visible = false;
            let mut last_rect: Option<(i32, i32, i32, i32)> = None;
            let mut prev_f10 = false;
            let mut last_signature: String = String::new();

            while !stop_flag.load(Ordering::Relaxed) {
                let mut msg = std::mem::zeroed::<MSG>();
                while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                // Global F10 hotkey toggles on-screen keymap overlay visibility
                let f10_down = (GetAsyncKeyState(VK_F10 as i32) as u16 & 0x8000) != 0;
                if f10_down && !prev_f10 {
                    if let Ok(mut g) = settings.lock() {
                        g.enabled = !g.enabled;
                    }
                }
                prev_f10 = f10_down;

                let opts = settings.lock().map(|g| g.clone()).unwrap_or_default();
                let prof = profile.lock().map(|g| g.clone()).unwrap_or_default();
                let rt = runtime_state.lock().map(|g| g.clone()).unwrap_or_default();

                let target = if opts.enabled {
                    find_scrcpy_target()
                } else {
                    None
                };

                let show_target = target.filter(|t| {
                    should_show_overlay(&opts, &prof, &rt, t.rect, t.is_foreground)
                });

                if let Some(t) = show_target {
                    let rect = t.rect;
                    let alpha = opacity_to_alpha_byte(opts.opacity);
                    if alpha != last_alpha {
                        SetLayeredWindowAttributes(
                            hwnd,
                            TRANSPARENT_COLORKEY,
                            alpha,
                            LWA_COLORKEY | LWA_ALPHA,
                        );
                        last_alpha = alpha;
                    }

                    // Anchor overlay directly above scrcpy_hwnd in Z-order so any window
                    // placed on top of Scrcpy (e.g. browser/chat) naturally covers the overlay too.
                    let (insert_after, already_above) =
                        compute_overlay_insert_after(t.hwnd, hwnd);

                    let mut needs_repaint = false;
                    if !visible || last_rect != Some(rect) || !already_above {
                        SetWindowPos(
                            hwnd,
                            insert_after,
                            rect.0,
                            rect.1,
                            rect.2,
                            rect.3,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        last_rect = Some(rect);
                        visible = true;
                        needs_repaint = true;
                    }

                    let sig = format!(
                        "{}:{}:{}:{:?}:{:?}:{:?}:{}:{}",
                        prof.name,
                        rt.armed,
                        rt.aim_locked,
                        rt.cursor_grabbed,
                        rt.pressed_keys,
                        opts.show_labels,
                        opts.show_hud_banner,
                        opts.highlight_active
                    );
                    if sig != last_signature || needs_repaint {
                        if let Ok(mut g) = (*paint_ptr).snapshot.lock() {
                            *g = Some(OverlaySnapshot {
                                settings: opts,
                                profile: prof,
                                runtime: rt,
                            });
                        }
                        last_signature = sig;
                        InvalidateRect(hwnd, null(), 0);
                    }
                } else if visible {
                    ShowWindow(hwnd, SW_HIDE);
                    visible = false;
                    last_rect = None;
                }

                std::thread::sleep(Duration::from_millis(33));
            }

            DestroyWindow(hwnd);
            drop(Box::from_raw(paint_ptr));
        }
    }

    unsafe fn compute_overlay_insert_after(
        scrcpy_hwnd: HWND,
        overlay_hwnd: HWND,
    ) -> (HWND, bool) {
        let first_prev = GetWindow(scrcpy_hwnd, GW_HWNDPREV);
        let already_above = first_prev == overlay_hwnd;

        let mut prev = first_prev;
        while !prev.is_null() && prev == overlay_hwnd {
            prev = GetWindow(prev, GW_HWNDPREV);
        }

        let scrcpy_topmost =
            (GetWindowLongW(scrcpy_hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST as i32) != 0;

        let insert_after = if prev.is_null() {
            if scrcpy_topmost {
                HWND_TOPMOST
            } else {
                HWND_TOP
            }
        } else {
            let prev_topmost =
                (GetWindowLongW(prev, GWL_EXSTYLE) & WS_EX_TOPMOST as i32) != 0;
            if !scrcpy_topmost && prev_topmost {
                HWND_TOP
            } else {
                prev
            }
        };

        (insert_after, already_above)
    }
}

#[cfg(windows)]
use win_impl::run_overlay_loop;

#[cfg(not(windows))]
fn run_overlay_loop(
    _settings: Arc<Mutex<OverlaySettings>>,
    _profile: Arc<Mutex<KeymapProfile>>,
    _runtime_state: Arc<Mutex<KeymapperRuntimeState>>,
    stop_flag: Arc<AtomicBool>,
) {
    while !stop_flag.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::{opacity_to_alpha_byte, should_show_overlay};
    use crate::config::OverlaySettings;
    use crate::keymapper::{KeymapProfile, KeymapperRuntimeState};

    #[test]
    fn opacity_maps_to_valid_alpha_byte() {
        assert_eq!(opacity_to_alpha_byte(1.0), 255);
        assert_eq!(opacity_to_alpha_byte(0.0), 38); // clamped to 0.15 -> 38
        assert_eq!(opacity_to_alpha_byte(0.5), 128);
    }

    #[test]
    fn overlay_hides_when_disarmed_or_in_portrait_home_screen() {
        let opts = OverlaySettings::default();
        let prof = KeymapProfile::fps_preset(); // landscape = true
        let mut rt = KeymapperRuntimeState::default();

        // Disarmed -> hidden even in landscape
        assert!(!should_show_overlay(&opts, &prof, &rt, (0, 0, 1280, 720), true));

        // Armed + Portrait (Home screen) -> hidden automatically
        rt.armed = true;
        assert!(!should_show_overlay(&opts, &prof, &rt, (0, 0, 480, 960), true));

        // Armed + Landscape (In-game) -> visible
        assert!(should_show_overlay(&opts, &prof, &rt, (0, 0, 1280, 720), false));
    }
}

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    QuickMirror,
    StopAllStreams,
    Quit,
}

pub struct TrayManager {
    _tray_icon: TrayIcon,
    pub actions: Receiver<TrayAction>,
    stop_flag: Arc<AtomicBool>,
}

impl TrayManager {
    pub fn new(
        ctx: egui::Context,
        main_hwnd: Option<isize>,
        allow_quit_flag: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let icon_bytes = include_bytes!("../assets/tray_icon.png");
        let img = image::load_from_memory(icon_bytes)
            .map_err(|e| format!("Failed to decode tray icon: {e}"))?
            .into_rgba8();
        let (w, h) = img.dimensions();
        let icon = Icon::from_rgba(img.into_raw(), w, h)
            .map_err(|e| format!("Failed to create tray icon: {e}"))?;

        let show_item = MenuItem::new("Show HL-MirrorDeck", true, None);
        let mirror_item = MenuItem::new("Quick Mirror (Active Device)", true, None);
        let stop_item = MenuItem::new("Stop All Streams", true, None);
        let quit_item = MenuItem::new("Quit HL-MirrorDeck", true, None);

        let show_id = show_item.id().clone();
        let mirror_id = mirror_item.id().clone();
        let stop_id = stop_item.id().clone();
        let quit_id = quit_item.id().clone();

        let menu = Menu::new();
        let _ = menu.append(&show_item);
        let _ = menu.append(&mirror_item);
        let _ = menu.append(&stop_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&quit_item);

        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("HL-MirrorDeck — Running in Background")
            .with_icon(icon)
            .build()
            .map_err(|e| format!("Failed to build system tray icon: {e}"))?;

        // Raw non-blocking channel from synchronous Win32 tray callbacks -> async dispatcher thread.
        let (raw_tx, raw_rx) = mpsc::channel::<TrayAction>();
        let (action_tx, action_rx) = mpsc::channel::<TrayAction>();
        let stop_flag = Arc::new(AtomicBool::new(false));

        let raw_tx_menu = raw_tx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let id: &MenuId = event.id();
            if *id == show_id {
                let _ = raw_tx_menu.send(TrayAction::ShowWindow);
            } else if *id == mirror_id {
                let _ = raw_tx_menu.send(TrayAction::QuickMirror);
            } else if *id == stop_id {
                let _ = raw_tx_menu.send(TrayAction::StopAllStreams);
            } else if *id == quit_id {
                let _ = raw_tx_menu.send(TrayAction::Quit);
            }
        }));

        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    let _ = raw_tx.send(TrayAction::ShowWindow);
                }
                _ => {}
            }
        }));

        // Dedicated async dispatcher thread: wakes the main UI loop outside Win32 WndProc
        // so restoring from hidden/minimized tray state never blocks or hangs the UI thread.
        let stop_thread = stop_flag.clone();
        std::thread::Builder::new()
            .name("hl-tray-dispatcher".to_string())
            .spawn(move || {
                let mut last_show = Instant::now() - Duration::from_secs(1);

                while !stop_thread.load(Ordering::Relaxed) {
                    let action = match raw_rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(act) => act,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };

                    if action == TrayAction::ShowWindow {
                        if last_show.elapsed() < Duration::from_millis(150) {
                            continue;
                        }
                        last_show = Instant::now();
                    }

                    // Yield briefly so the Win32 shell context menu / tray WndProc completes cleanly.
                    std::thread::sleep(Duration::from_millis(15));

                    match action {
                        TrayAction::ShowWindow => {
                            let _ = action_tx.send(TrayAction::ShowWindow);
                            wake_window_async(main_hwnd, false);
                            ctx.request_repaint();
                        }
                        TrayAction::Quit => {
                            allow_quit_flag.store(true, Ordering::Relaxed);
                            let _ = action_tx.send(TrayAction::Quit);
                            wake_window_async(main_hwnd, true);
                            ctx.request_repaint();
                        }
                        other => {
                            let _ = action_tx.send(other);
                            ctx.request_repaint();
                        }
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn async tray dispatcher: {e}"))?;

        Ok(Self {
            _tray_icon: tray_icon,
            actions: action_rx,
            stop_flag,
        })
    }
}

impl Drop for TrayManager {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

#[cfg(windows)]
fn wake_window_async(main_hwnd: Option<isize>, post_close: bool) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PostMessageW, SetForegroundWindow, ShowWindowAsync, SW_RESTORE, SW_SHOWNOACTIVATE,
        WM_CLOSE,
    };

    let Some(raw) = main_hwnd else {
        return;
    };
    let hwnd = raw as HWND;
    unsafe {
        if post_close {
            ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE);
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        } else {
            // Asynchronous restore ensures WS_VISIBLE is set so WM_PAINT / RedrawRequested can fire.
            ShowWindowAsync(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(not(windows))]
fn wake_window_async(_main_hwnd: Option<isize>, _post_close: bool) {}

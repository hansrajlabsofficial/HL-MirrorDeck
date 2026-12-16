#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod app;
mod config;
mod discord;
mod keymapper;
mod overlay;
mod qr_pair;
mod runtime;
mod scrcpy;
mod tray;
mod uninstaller;
mod updater;
mod xtmapper;

use app::MirrorDeckApp;
use egui::IconData;

const SINGLE_INSTANCE_MUTEX_NAME: &str = "Local\\HL-MirrorDeck-SingleInstance-Mutex";

#[cfg(windows)]
struct SingleInstanceGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl SingleInstanceGuard {
    fn acquire(name: &str) -> Option<Self> {
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_ALREADY_EXISTS,
        };
        use windows_sys::Win32::System::Threading::CreateMutexW;

        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, wide.as_ptr());
            if handle.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(handle);
                return None;
            }
            Some(Self { handle })
        }
    }
}

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(not(windows))]
struct SingleInstanceGuard;

#[cfg(not(windows))]
impl SingleInstanceGuard {
    fn acquire(_name: &str) -> Option<Self> {
        Some(Self)
    }
}

fn load_window_icon() -> Option<IconData> {
    let bytes = include_bytes!("../assets/logo.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    // Enforce single-instance execution: terminate immediately if another instance holds the lock.
    let _instance_guard = match SingleInstanceGuard::acquire(SINGLE_INSTANCE_MUTEX_NAME) {
        Some(guard) => guard,
        None => std::process::exit(0),
    };

    let start_uninstall = std::env::args().any(|a| a == "--uninstall");

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("HL-MirrorDeck")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([920.0, 620.0]);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "HL-MirrorDeck",
        options,
        Box::new(move |cc| Ok(Box::new(MirrorDeckApp::new(cc, start_uninstall)))),
    )
}

#[cfg(test)]
mod tests {
    use super::SingleInstanceGuard;

    #[test]
    fn single_instance_mutex_blocks_second_acquire_until_dropped() {
        let name = format!("Local\\HL-MirrorDeck-Test-Mutex-{}", std::process::id());
        let first = SingleInstanceGuard::acquire(&name);
        assert!(first.is_some());
        let second = SingleInstanceGuard::acquire(&name);
        assert!(second.is_none());
        drop(first);
        let third = SingleInstanceGuard::acquire(&name);
        assert!(third.is_some());
    }
}

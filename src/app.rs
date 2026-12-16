use crate::adb::{self, AdbDevice, AdbMonitorEvent, VolumeKey, VolumeState};
use crate::config::{
    AppConfig, AppPaths, AudioCodec, AudioSource, CameraFacing, VideoCodec, WebhookSource,
    DISCORD_INVITE_URL, GITHUB_REPO_URL,
};
use crate::discord::{self, DiscordEvent, FeedbackReport};
use crate::keymapper::{
    available_key_choices, cursor_grab_toggle_choices, load_profiles, save_profiles,
    InjectionBackend, KeyBinding, KeymapProfile, KeymapperEngine,
};
use crate::overlay::KeymapOverlayManager;
use crate::xtmapper::SwipeBinding;
use crate::qr_pair::{QrPairEvent, QrPairSession};
use crate::runtime::{
    discover_binaries, download_and_install_release, fetch_latest_release, install_from_local_zip,
    is_newer_version, ReleaseInfo, RuntimeBinaries, RuntimeEvent,
};
use crate::scrcpy::{close_orphaned_mirrordeck_scrcpy_windows, ScrcpyManager, StreamMode};
use crate::tray::{TrayAction, TrayManager};
use crate::uninstaller::{
    is_registered_in_windows, launch_self_uninstall, register_windows_integration, UninstallOptions,
};
use crate::updater::{
    apply_staged_update_and_restart, current_app_version, download_app_update,
    fetch_latest_app_release, is_app_update_available, AppReleaseInfo, AppUpdateEvent,
};
use egui::{
    Align2, Color32, FontId, Frame, Margin, Pos2, RichText, Rounding, Sense, Stroke,
    TextureHandle, Vec2, ViewportCommand,
};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// HL-MirrorDeck Obsidian & Gold Palette
const BG_APP: Color32 = Color32::from_rgb(10, 11, 15);
const BG_SIDEBAR: Color32 = Color32::from_rgb(14, 16, 22);
const BG_CARD: Color32 = Color32::from_rgb(20, 23, 32);
const BG_ELEVATED: Color32 = Color32::from_rgb(28, 32, 44);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(46, 52, 68);
const GOLD_PRIMARY: Color32 = Color32::from_rgb(244, 196, 48);
const GOLD_MUTED: Color32 = Color32::from_rgb(194, 154, 52);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(240, 242, 247);
const TEXT_MUTED: Color32 = Color32::from_rgb(154, 162, 180);
const EMERALD: Color32 = Color32::from_rgb(46, 204, 113);
const CRIMSON: Color32 = Color32::from_rgb(231, 76, 60);
const AMBER: Color32 = Color32::from_rgb(243, 156, 18);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Mirror,
    QrPair,
    Keymapper,
    Runtime,
    Support,
    Settings,
}

#[derive(Debug, Clone)]
pub struct AlertRelayConfig {
    pub auto_alerts: bool,
    pub webhook_url: Option<String>,
}

enum DragTarget {
    None,
    WasdCenter,
    AimAnchor,
    Binding(u64),
}

pub struct MirrorDeckApp {
    paths: AppPaths,
    config: AppConfig,
    binaries: RuntimeBinaries,
    adb_slot: Arc<Mutex<Option<PathBuf>>>,
    alert_relay: Arc<Mutex<AlertRelayConfig>>,

    active_tab: NavTab,
    logo_texture: Option<TextureHandle>,
    qr_texture: Option<TextureHandle>,

    // Devices & ADB
    devices: Vec<AdbDevice>,
    selected_serial: Option<String>,
    adb_snapshot_rx: Receiver<Vec<AdbDevice>>,
    manual_ip_port: String,
    manual_pair_port: String,
    manual_pair_code: String,
    adb_action_status: Option<(String, bool)>,

    // Scrcpy sessions
    scrcpy_mgr: ScrcpyManager,
    selected_log_session: Option<u64>,

    // Device Volume Control
    volume_tx: Sender<Result<VolumeState, String>>,
    volume_rx: Receiver<Result<VolumeState, String>>,
    volume_stream: u32,
    volume_current: u32,
    volume_max: u32,
    volume_busy: bool,
    volume_synced_serial: Option<String>,

    // QR Pairing
    qr_session: Option<QrPairSession>,
    qr_status: String,
    qr_logs: VecDeque<String>,

    // Runtime Manager
    runtime_tx: Sender<RuntimeEvent>,
    runtime_rx: Receiver<RuntimeEvent>,
    latest_release: Option<ReleaseInfo>,
    runtime_checking: bool,
    runtime_installing: bool,
    runtime_progress: f32,
    runtime_stage: String,
    runtime_status: Option<(String, bool)>,
    local_zip_path: String,

    // HL-MirrorDeck Self-Updater
    app_update_tx: Sender<AppUpdateEvent>,
    app_update_rx: Receiver<AppUpdateEvent>,
    latest_app_release: Option<AppReleaseInfo>,
    app_update_checking: bool,
    app_update_installing: bool,
    app_update_progress: f32,
    app_update_stage: String,
    app_update_status: Option<(String, bool)>,

    // Keymapper
    keymapper: KeymapperEngine,
    overlay: KeymapOverlayManager,
    keymap_profiles: Vec<KeymapProfile>,
    selected_profile_idx: usize,
    keymap_backend: InjectionBackend,
    new_profile_name: String,
    new_bind_label: String,
    new_bind_key: String,
    new_bind_hold: bool,
    drag_target: DragTarget,

    // Discord Telemetry & Feedback
    discord_tx: Sender<DiscordEvent>,
    discord_rx: Receiver<DiscordEvent>,
    discord_logs: VecDeque<String>,
    fb_name: String,
    fb_device_model: String,
    fb_category: String,
    fb_details: String,
    fb_sending: bool,
    fb_result: Option<(String, bool)>,
    webhook_test_result: Option<(String, bool)>,

    // System Tray & Lifecycle
    tray: Option<TrayManager>,
    tray_error: Option<String>,
    allow_quit: Arc<AtomicBool>,
    hidden_in_tray: bool,
    last_background_poll: Instant,

    // Uninstall & Windows integration
    windows_registered: bool,
    show_uninstall_modal: bool,
    uninstall_remove_runtime: bool,
    uninstall_remove_config: bool,
    uninstall_remove_exe: bool,
    uninstall_status: Option<String>,
}

impl MirrorDeckApp {
    pub fn new(cc: &eframe::CreationContext<'_>, start_uninstall: bool) -> Self {
        apply_hl_theme(&cc.egui_ctx);

        let paths = AppPaths::resolve();
        let mut config = AppConfig::load(&paths);
        let binaries = discover_binaries(&paths);
        if !binaries.scrcpy_version.is_empty() {
            config.runtime.installed_scrcpy_version = binaries.scrcpy_version.clone();
        }
        if !binaries.adb_version.is_empty() {
            config.runtime.installed_adb_version = binaries.adb_version.clone();
        }
        let open_welcome_links = config.consume_first_launch_welcome(start_uninstall);
        let _ = config.save(&paths);

        if open_welcome_links {
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(450));
                open_external_url(DISCORD_INVITE_URL);
                open_external_url(GITHUB_REPO_URL);
            });
        }

        let logo_texture = load_logo_texture(&cc.egui_ctx);

        let adb_slot = Arc::new(Mutex::new(binaries.adb_path.clone()));
        let (initial_alert_url, _) = config.resolve_alerts_webhook();
        let alert_relay = Arc::new(Mutex::new(AlertRelayConfig {
            auto_alerts: config.discord.auto_device_alerts,
            webhook_url: initial_alert_url,
        }));

        let (discord_tx, discord_rx) = mpsc::channel();
        let (adb_raw_tx, adb_raw_rx) = mpsc::channel();
        let (snapshot_tx, snapshot_rx) = mpsc::channel();

        // Spawn ADB monitor
        adb::spawn_device_monitor(adb_slot.clone(), adb_raw_tx);

        // Background router: dispatches Discord Connect/Disconnect alerts immediately even when minimized to tray!
        let relay_ref = alert_relay.clone();
        let discord_bg_tx = discord_tx.clone();
        let ctx_bg = cc.egui_ctx.clone();
        std::thread::spawn(move || {
            while let Ok(evt) = adb_raw_rx.recv() {
                match evt {
                    AdbMonitorEvent::Snapshot(list) => {
                        let _ = snapshot_tx.send(list);
                        ctx_bg.request_repaint();
                    }
                    AdbMonitorEvent::DeviceConnected(dev) => {
                        if let Ok(cfg) = relay_ref.lock() {
                            if cfg.auto_alerts {
                                if let Some(url) = cfg.webhook_url.clone() {
                                    discord::send_device_alert_async(
                                        url,
                                        true,
                                        dev,
                                        0,
                                        discord_bg_tx.clone(),
                                    );
                                }
                            }
                        }
                        ctx_bg.request_repaint();
                    }
                    AdbMonitorEvent::DeviceDisconnected {
                        device,
                        session_duration_secs,
                    } => {
                        if let Ok(cfg) = relay_ref.lock() {
                            if cfg.auto_alerts {
                                if let Some(url) = cfg.webhook_url.clone() {
                                    discord::send_device_alert_async(
                                        url,
                                        false,
                                        device,
                                        session_duration_secs,
                                        discord_bg_tx.clone(),
                                    );
                                }
                            }
                        }
                        ctx_bg.request_repaint();
                    }
                }
            }
        });

        let (runtime_tx, runtime_rx) = mpsc::channel();
        let (app_update_tx, app_update_rx) = mpsc::channel();
        let (volume_tx, volume_rx) = mpsc::channel();

        // Auto-check runtime updates on startup if enabled
        let mut runtime_checking = false;
        if config.runtime.auto_check_updates {
            runtime_checking = true;
            let tx_check = runtime_tx.clone();
            std::thread::spawn(move || {
                let res = fetch_latest_release();
                let _ = tx_check.send(RuntimeEvent::CheckComplete(res));
            });
        }

        // Auto-check HL-MirrorDeck app updates on startup if enabled
        let mut app_update_checking = false;
        if config.runtime.auto_check_app_updates {
            app_update_checking = true;
            let tx_app = app_update_tx.clone();
            std::thread::spawn(move || {
                let res = fetch_latest_app_release();
                let _ = tx_app.send(AppUpdateEvent::CheckComplete(res));
            });
        }

        let keymap_profiles = load_profiles(&paths);
        let selected_profile_idx = keymap_profiles
            .iter()
            .position(|p| p.name == config.active_keymap_profile)
            .unwrap_or(0);
        let keymapper = KeymapperEngine::start();
        let initial_profile = keymap_profiles
            .get(selected_profile_idx)
            .cloned()
            .unwrap_or_default();
        let overlay = KeymapOverlayManager::start(
            config.overlay.clone(),
            initial_profile,
            keymapper.state.clone(),
        );

        let allow_quit = Arc::new(AtomicBool::new(false));
        let main_hwnd = extract_win32_hwnd(cc);
        let (tray, tray_error) = match TrayManager::new(
            cc.egui_ctx.clone(),
            main_hwnd,
            allow_quit.clone(),
        ) {
            Ok(t) => (Some(t), None),
            Err(e) => (None, Some(e)),
        };

        let fb_name = config.discord.default_reporter_name.clone();
        let start_minimized = config.tray.start_minimized && !start_uninstall;
        if start_minimized {
            cc.egui_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }

        Self {
            paths,
            config,
            binaries,
            adb_slot,
            alert_relay,
            active_tab: if start_uninstall {
                NavTab::Settings
            } else {
                NavTab::Mirror
            },
            logo_texture,
            qr_texture: None,
            devices: Vec::new(),
            selected_serial: None,
            adb_snapshot_rx: snapshot_rx,
            manual_ip_port: String::new(),
            manual_pair_port: String::new(),
            manual_pair_code: String::new(),
            adb_action_status: None,
            scrcpy_mgr: ScrcpyManager::default(),
            selected_log_session: None,
            volume_tx,
            volume_rx,
            volume_stream: 3,
            volume_current: 10,
            volume_max: 15,
            volume_busy: false,
            volume_synced_serial: None,
            qr_session: None,
            qr_status: "Click 'Generate QR Code' to start offline local Wi-Fi pairing.".to_string(),
            qr_logs: VecDeque::new(),
            runtime_tx,
            runtime_rx,
            latest_release: None,
            runtime_checking,
            runtime_installing: false,
            runtime_progress: 0.0,
            runtime_stage: String::new(),
            runtime_status: None,
            local_zip_path: String::new(),
            app_update_tx,
            app_update_rx,
            latest_app_release: None,
            app_update_checking,
            app_update_installing: false,
            app_update_progress: 0.0,
            app_update_stage: String::new(),
            app_update_status: None,
            keymapper,
            overlay,
            keymap_profiles,
            selected_profile_idx,
            keymap_backend: InjectionBackend::ScrcpyWindow,
            new_profile_name: String::new(),
            new_bind_label: "Action".to_string(),
            new_bind_key: "G".to_string(),
            new_bind_hold: false,
            drag_target: DragTarget::None,
            discord_tx,
            discord_rx,
            discord_logs: VecDeque::new(),
            fb_name,
            fb_device_model: String::new(),
            fb_category: "Bug Report".to_string(),
            fb_details: String::new(),
            fb_sending: false,
            fb_result: None,
            webhook_test_result: None,
            tray,
            tray_error,
            allow_quit,
            hidden_in_tray: start_minimized,
            last_background_poll: Instant::now(),
            windows_registered: is_registered_in_windows(),
            show_uninstall_modal: start_uninstall,
            uninstall_remove_runtime: true,
            uninstall_remove_config: true,
            uninstall_remove_exe: false,
            uninstall_status: None,
        }
    }

    fn sync_alert_relay(&self) {
        if let Ok(mut guard) = self.alert_relay.lock() {
            guard.auto_alerts = self.config.discord.auto_device_alerts;
            guard.webhook_url = self.config.resolve_alerts_webhook().0;
        }
    }

    fn selected_device(&self) -> Option<&AdbDevice> {
        let serial = self.selected_serial.as_deref()?;
        self.devices.iter().find(|d| d.serial == serial)
    }

    fn refresh_binaries_and_slot(&mut self) {
        self.binaries = discover_binaries(&self.paths);
        if let Ok(mut slot) = self.adb_slot.lock() {
            *slot = self.binaries.adb_path.clone();
        }
        if !self.binaries.scrcpy_version.is_empty() {
            self.config.runtime.installed_scrcpy_version = self.binaries.scrcpy_version.clone();
        }
        if !self.binaries.adb_version.is_empty() {
            self.config.runtime.installed_adb_version = self.binaries.adb_version.clone();
        }
        let _ = self.config.save(&self.paths);
    }

    fn sync_keymapper_engine(&self) {
        let profile = self
            .keymap_profiles
            .get(self.selected_profile_idx)
            .cloned()
            .unwrap_or_default();
        let res = self
            .selected_device()
            .map(|d| d.resolution)
            .unwrap_or((1080, 2400));
        self.keymapper.update_config(
            self.keymapper.is_armed(),
            self.config.overlay.auto_hide_portrait,
            self.keymap_backend,
            profile.clone(),
            self.binaries.adb_path.clone(),
            self.selected_serial.clone(),
            res,
        );
        self.overlay.update(self.config.overlay.clone(), profile);
    }

    fn launch_stream(&mut self, mode: StreamMode) {
        let Some(scrcpy) = self.binaries.scrcpy_path.clone() else {
            self.adb_action_status = Some((
                "Scrcpy binary not found. Open 'Runtime Manager' to install it with 1 click."
                    .to_string(),
                false,
            ));
            return;
        };
        let Some(dev) = self.selected_device().cloned() else {
            self.adb_action_status =
                Some(("Select an online Android device first.".to_string(), false));
            return;
        };
        if !dev.is_online() {
            self.adb_action_status = Some((
                format!(
                    "Device {} is currently '{}' (accept USB debugging prompt on phone).",
                    dev.serial, dev.state
                ),
                false,
            ));
            return;
        }

        match self.scrcpy_mgr.launch_session(
            &scrcpy,
            &dev.serial,
            &dev.display_name(),
            mode,
            &self.config.mirror,
            &self.config.audio,
            &self.config.camera,
        ) {
            Ok(id) => {
                self.selected_log_session = Some(id);
                self.adb_action_status = Some((
                    format!("Launched {} on {} (#{id}).", mode.label(), dev.display_name()),
                    true,
                ));
                if mode == StreamMode::GamingMirror {
                    self.keymapper.set_armed(true);
                    self.sync_keymapper_engine();
                }
            }
            Err(e) => {
                self.adb_action_status = Some((e, false));
            }
        }
    }

    fn start_qr_pairing(&mut self, ctx: &egui::Context) {
        let session = QrPairSession::start(self.binaries.adb_path.clone());
        let tex = ctx.load_texture(
            "hl_qr_pair",
            session.qr_image.clone(),
            egui::TextureOptions::NEAREST,
        );
        self.qr_texture = Some(tex);
        self.qr_status = "Waiting for phone to scan QR code...".to_string();
        self.qr_logs.clear();
        self.qr_logs
            .push_back(format!("Session {} started (offline local LAN mDNS).", session.service_name));
        self.qr_session = Some(session);
    }

    fn trigger_runtime_check(&mut self) {
        if self.runtime_checking || self.runtime_installing {
            return;
        }
        self.runtime_checking = true;
        self.runtime_status = None;
        let tx = self.runtime_tx.clone();
        std::thread::spawn(move || {
            let res = fetch_latest_release();
            let _ = tx.send(RuntimeEvent::CheckComplete(res));
        });
    }

    fn trigger_runtime_install(&mut self, release: ReleaseInfo) {
        if self.runtime_installing {
            return;
        }
        self.runtime_installing = true;
        self.runtime_progress = 0.02;
        self.runtime_stage = format!("Preparing {}...", release.asset_name);
        self.runtime_status = None;

        // Pause background ADB device polling and stop active streams so adb.exe/DLLs aren't locked
        self.scrcpy_mgr.stop_all();
        if let Ok(mut slot) = self.adb_slot.lock() {
            *slot = None;
        }

        let paths = self.paths.clone();
        let existing_adb = self.binaries.adb_path.clone();
        let tx = self.runtime_tx.clone();
        std::thread::spawn(move || {
            let res = download_and_install_release(&paths, &release, existing_adb.as_deref(), &tx);
            let _ = tx.send(RuntimeEvent::InstallComplete(res));
        });
    }

    fn trigger_app_update_check(&mut self) {
        if self.app_update_checking || self.app_update_installing {
            return;
        }
        self.app_update_checking = true;
        self.app_update_status = None;
        let tx = self.app_update_tx.clone();
        std::thread::spawn(move || {
            let res = fetch_latest_app_release();
            let _ = tx.send(AppUpdateEvent::CheckComplete(res));
        });
    }

    fn trigger_app_update_install(&mut self, release: AppReleaseInfo) {
        if self.app_update_installing {
            return;
        }
        self.app_update_installing = true;
        self.app_update_progress = 0.02;
        self.app_update_stage = format!("Preparing {}...", release.tag_name);
        self.app_update_status = None;
        let paths = self.paths.clone();
        let tx = self.app_update_tx.clone();
        std::thread::spawn(move || {
            let res = download_app_update(&paths, &release, &tx);
            let _ = tx.send(AppUpdateEvent::ReadyToApply(res));
        });
    }

    fn refresh_device_volume(&mut self) {
        let Some(adb) = self.binaries.adb_path.clone() else {
            return;
        };
        let Some(dev) = self.selected_device().filter(|d| d.is_online()) else {
            return;
        };
        let serial = dev.serial.clone();
        let stream = self.volume_stream;
        let tx = self.volume_tx.clone();
        self.volume_busy = true;
        std::thread::spawn(move || {
            let res = adb::get_device_volume(&adb, &serial, stream);
            let _ = tx.send(res);
        });
    }

    fn apply_device_volume(&mut self, level: u32) {
        let Some(adb) = self.binaries.adb_path.clone() else {
            return;
        };
        let Some(dev) = self.selected_device().filter(|d| d.is_online()) else {
            return;
        };
        let serial = dev.serial.clone();
        let stream = self.volume_stream;
        let tx = self.volume_tx.clone();
        self.volume_busy = true;
        std::thread::spawn(move || {
            let res = adb::set_device_volume(&adb, &serial, stream, level);
            let _ = tx.send(res);
        });
    }

    fn trigger_volume_key(&mut self, key: VolumeKey) {
        let Some(adb) = self.binaries.adb_path.clone() else {
            return;
        };
        let Some(dev) = self.selected_device().filter(|d| d.is_online()) else {
            return;
        };
        let serial = dev.serial.clone();
        let stream = self.volume_stream;
        let tx = self.volume_tx.clone();
        self.volume_busy = true;
        std::thread::spawn(move || {
            let res = adb::send_volume_key(&adb, &serial, key)
                .and_then(|_| adb::get_device_volume(&adb, &serial, stream));
            let _ = tx.send(res);
        });
    }

    fn poll_background_events(&mut self, ctx: &egui::Context) {
        // 1. Poll ADB device snapshots
        while let Ok(devs) = self.adb_snapshot_rx.try_recv() {
            self.devices = devs;
            if let Some(sel) = &self.selected_serial {
                if !self.devices.iter().any(|d| d.serial == *sel) {
                    self.selected_serial = None;
                }
            }
            if self.selected_serial.is_none() {
                if let Some(first) = self
                    .devices
                    .iter()
                    .find(|d| d.is_online())
                    .or_else(|| self.devices.first())
                {
                    self.selected_serial = Some(first.serial.clone());
                }
            }
            if self.fb_device_model.trim().is_empty() {
                if let Some(d) = self.selected_device() {
                    if !d.display_name().is_empty() {
                        self.fb_device_model = d.display_name();
                    }
                }
            }
            self.sync_keymapper_engine();
            let online_sel = self
                .selected_device()
                .filter(|d| d.is_online())
                .map(|d| d.serial.clone());
            if online_sel != self.volume_synced_serial {
                self.volume_synced_serial = online_sel.clone();
                if online_sel.is_some() {
                    self.refresh_device_volume();
                }
            }
        }

        // Poll async volume updates
        while let Ok(res) = self.volume_rx.try_recv() {
            self.volume_busy = false;
            if let Ok(state) = res {
                if state.stream == self.volume_stream {
                    self.volume_current = state.current;
                    self.volume_max = state.max.max(1);
                }
            }
        }

        // 2. Poll Scrcpy child processes, forward stream logs to Discord & sync F10 overlay hotkey
        if self.last_background_poll.elapsed() >= Duration::from_millis(250) {
            self.last_background_poll = Instant::now();
            self.scrcpy_mgr.poll_sessions();
            let ov_enabled = self.overlay.is_enabled();
            if self.config.overlay.enabled != ov_enabled {
                self.config.overlay.enabled = ov_enabled;
                let _ = self.config.save(&self.paths);
            }
        }
        let stream_events = self.scrcpy_mgr.drain_events();
        if !stream_events.is_empty() && self.config.discord.auto_stream_logs {
            if let Some(url) = self.config.resolve_alerts_webhook().0 {
                for ev in stream_events {
                    discord::send_stream_log_async(
                        url.clone(),
                        ev,
                        self.discord_tx.clone(),
                    );
                }
            }
        }

        // 3. Poll QR pairing events
        if let Some(sess) = &self.qr_session {
            while let Ok(evt) = sess.events.try_recv() {
                match evt {
                    QrPairEvent::Status(s) => {
                        self.qr_status = s.clone();
                        self.qr_logs.push_back(s);
                    }
                    QrPairEvent::Paired { ip_port } => {
                        self.qr_logs.push_back(format!("Paired OK: {ip_port}"));
                    }
                    QrPairEvent::Connected { ip_port } => {
                        self.qr_status = format!("Connected wirelessly to {ip_port}!");
                        self.qr_logs.push_back(format!("Connected OK: {ip_port}"));
                        self.selected_serial = Some(ip_port);
                    }
                    QrPairEvent::Error(e) => {
                        self.qr_status = e.clone();
                        self.qr_logs.push_back(format!("ERR: {e}"));
                    }
                }
                while self.qr_logs.len() > 80 {
                    self.qr_logs.pop_front();
                }
            }
        }

        // 4. Poll Runtime Manager events
        while let Ok(evt) = self.runtime_rx.try_recv() {
            match evt {
                RuntimeEvent::CheckComplete(res) => {
                    self.runtime_checking = false;
                    self.config.runtime.last_checked_iso =
                        chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
                    let _ = self.config.save(&self.paths);
                    match res {
                        Ok(rel) => {
                            let needs_update = self.binaries.scrcpy_path.is_none()
                                || is_newer_version(&self.binaries.scrcpy_version, &rel.version);
                            self.latest_release = Some(rel.clone());
                            if needs_update && self.config.runtime.auto_install_updates {
                                self.trigger_runtime_install(rel);
                            } else if needs_update {
                                self.runtime_status = Some((
                                    format!("Update available: Scrcpy v{}", rel.version),
                                    true,
                                ));
                            } else {
                                self.runtime_status = Some((
                                    format!("Runtime is up-to-date (v{}).", rel.version),
                                    true,
                                ));
                            }
                        }
                        Err(e) => {
                            self.runtime_status = Some((
                                format!("Update check skipped/offline: {e}"),
                                false,
                            ));
                        }
                    }
                }
                RuntimeEvent::Progress { stage, fraction } => {
                    self.runtime_stage = stage;
                    self.runtime_progress = fraction;
                }
                RuntimeEvent::InstallComplete(res) => {
                    self.runtime_installing = false;
                    match res {
                        Ok(bins) => {
                            self.binaries = bins;
                            self.refresh_binaries_and_slot();
                            self.runtime_progress = 1.0;
                            self.runtime_stage = "Runtime ready!".to_string();
                            self.runtime_status = Some((
                                format!(
                                    "Installed Scrcpy {} & ADB {} successfully.",
                                    self.binaries.scrcpy_version, self.binaries.adb_version
                                ),
                                true,
                            ));
                        }
                        Err(e) => {
                            self.refresh_binaries_and_slot();
                            self.runtime_status = Some((format!("Install failed: {e}"), false));
                        }
                    }
                }
            }
        }

        // 4b. Poll HL-MirrorDeck Self-Updater events
        while let Ok(evt) = self.app_update_rx.try_recv() {
            match evt {
                AppUpdateEvent::CheckComplete(res) => {
                    self.app_update_checking = false;
                    match res {
                        Ok(rel) => {
                            let outdated = is_app_update_available(&rel.version);
                            self.latest_app_release = Some(rel.clone());
                            if outdated && self.config.runtime.auto_install_app_updates {
                                self.trigger_app_update_install(rel);
                            } else if outdated {
                                self.app_update_status = Some((
                                    format!("New HL-MirrorDeck {} available!", rel.tag_name),
                                    true,
                                ));
                            } else {
                                self.app_update_status = Some((
                                    format!(
                                        "HL-MirrorDeck v{} is up-to-date.",
                                        current_app_version()
                                    ),
                                    true,
                                ));
                            }
                        }
                        Err(e) => {
                            self.app_update_status =
                                Some((format!("App update check skipped/offline: {e}"), false));
                        }
                    }
                }
                AppUpdateEvent::Progress { stage, fraction } => {
                    self.app_update_stage = stage;
                    self.app_update_progress = fraction;
                }
                AppUpdateEvent::ReadyToApply(res) => {
                    self.app_update_installing = false;
                    match res {
                        Ok(staged_exe) => {
                            self.scrcpy_mgr.stop_all();
                            if let Ok(mut slot) = self.adb_slot.lock() {
                                *slot = None;
                            }
                            if let Some(adb) = &self.binaries.adb_path {
                                let _ = adb::kill_server(adb);
                            }
                            match apply_staged_update_and_restart(&staged_exe) {
                                Ok(()) => {
                                    self.allow_quit.store(true, Ordering::Relaxed);
                                    ctx.send_viewport_cmd(ViewportCommand::Close);
                                }
                                Err(e) => {
                                    self.refresh_binaries_and_slot();
                                    self.app_update_status =
                                        Some((format!("Failed applying update: {e}"), false));
                                }
                            }
                        }
                        Err(e) => {
                            self.app_update_status =
                                Some((format!("App update download failed: {e}"), false));
                        }
                    }
                }
            }
        }

        // 5. Poll Discord events
        while let Ok(evt) = self.discord_rx.try_recv() {
            match evt {
                DiscordEvent::FeedbackSent(res) => {
                    self.fb_sending = false;
                    match res {
                        Ok(msg) => {
                            self.fb_result = Some((msg.clone(), true));
                            self.fb_details.clear();
                            self.push_discord_log(msg);
                        }
                        Err(e) => {
                            self.fb_result = Some((e.clone(), false));
                            self.push_discord_log(format!("Feedback error: {e}"));
                        }
                    }
                }
                DiscordEvent::TestSent(res) => {
                    self.webhook_test_result = Some(match res {
                        Ok(m) => (m, true),
                        Err(e) => (e, false),
                    });
                }
                DiscordEvent::AlertLogged { summary, ok } => {
                    let prefix = if ok { "[OK] " } else { "[WARN] " };
                    self.push_discord_log(format!("{prefix}{summary}"));
                }
            }
        }

        // 6. Poll System Tray actions
        let mut tray_actions = Vec::new();
        if let Some(tray) = &self.tray {
            while let Ok(act) = tray.actions.try_recv() {
                tray_actions.push(act);
            }
        }
        for act in tray_actions {
            match act {
                TrayAction::ShowWindow => {
                    self.hidden_in_tray = false;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                TrayAction::QuickMirror => {
                    self.launch_stream(StreamMode::ScreenMirror);
                }
                TrayAction::StopAllStreams => {
                    self.scrcpy_mgr.stop_all();
                }
                TrayAction::Quit => {
                    self.allow_quit.store(true, Ordering::Relaxed);
                    self.keymapper.set_armed(false);
                    self.scrcpy_mgr.stop_all();
                    close_orphaned_mirrordeck_scrcpy_windows();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }

        // 7. Handle Minimize-to-Tray & Close-to-Tray
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_quit.load(Ordering::Relaxed) {
            if self.config.tray.close_to_tray && self.tray.is_some() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                self.hidden_in_tray = true;
            } else {
                self.keymapper.set_armed(false);
                self.scrcpy_mgr.stop_all();
                close_orphaned_mirrordeck_scrcpy_windows();
            }
        }
        if self.config.tray.minimize_to_tray
            && !self.hidden_in_tray
            && self.tray.is_some()
            && ctx.input(|i| i.viewport().minimized == Some(true))
        {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.hidden_in_tray = true;
        }
    }

    fn push_discord_log(&mut self, msg: String) {
        if self.discord_logs.len() >= 100 {
            self.discord_logs.pop_front();
        }
        let ts = chrono::Local::now().format("%H:%M:%S");
        self.discord_logs.push_back(format!("[{ts}] {msg}"));
    }
}

impl eframe::App for MirrorDeckApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.keymapper.set_armed(false);
        self.scrcpy_mgr.stop_all();
        close_orphaned_mirrordeck_scrcpy_windows();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background_events(ctx);

        // Keep live UI responsive for device polling, keymapper HUD, and tray wakeup
        ctx.request_repaint_after(Duration::from_millis(250));

        // Left Sidebar
        egui::SidePanel::left("hl_sidebar")
            .exact_width(225.0)
            .frame(
                Frame::none()
                    .fill(BG_SIDEBAR)
                    .inner_margin(Margin::symmetric(14.0, 16.0))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    if let Some(tex) = &self.logo_texture {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(Vec2::new(136.0, 136.0))
                                .rounding(Rounding::same(14.0)),
                        );
                    } else {
                        ui.label(
                            RichText::new("HL-MirrorDeck")
                                .size(20.0)
                                .strong()
                                .color(GOLD_PRIMARY),
                        );
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("v{}  |  Rust Native", env!("CARGO_PKG_VERSION")))
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                    ui.label(
                        RichText::new("Developed by HL-Hansraj-Labs")
                            .size(10.0)
                            .color(GOLD_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.hyperlink_to(
                            RichText::new("Discord").size(11.0).color(GOLD_PRIMARY),
                            DISCORD_INVITE_URL,
                        );
                        ui.label(RichText::new("|").size(11.0).color(TEXT_MUTED));
                        ui.hyperlink_to(
                            RichText::new("GitHub Repo").size(11.0).color(GOLD_PRIMARY),
                            GITHUB_REPO_URL,
                        );
                    });
                });

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(10.0);

                let nav_items = [
                    (NavTab::Mirror, "Devices & Mirror"),
                    (NavTab::QrPair, "QR Wireless Pair"),
                    (NavTab::Keymapper, "Gaming Keymapper"),
                    (NavTab::Runtime, "Runtime Manager"),
                    (NavTab::Support, "Support & Feedback"),
                    (NavTab::Settings, "Settings & Uninstall"),
                ];

                for (tab, label) in nav_items {
                    let selected = self.active_tab == tab;
                    let fill = if selected {
                        Color32::from_rgb(42, 36, 18)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if selected {
                        Stroke::new(1.0_f32, GOLD_PRIMARY)
                    } else {
                        Stroke::NONE
                    };
                    let text_col = if selected { GOLD_PRIMARY } else { TEXT_PRIMARY };

                    let btn = egui::Button::new(RichText::new(label).size(13.5).color(text_col))
                        .fill(fill)
                        .stroke(stroke)
                        .rounding(Rounding::same(8.0))
                        .min_size(Vec2::new(ui.available_width(), 36.0));

                    if ui.add(btn).clicked() {
                        self.active_tab = tab;
                    }
                    ui.add_space(4.0);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(4.0);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Quit Completely").size(12.0).color(CRIMSON),
                            )
                            .fill(BG_CARD)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .min_size(Vec2::new(ui.available_width(), 30.0)),
                        )
                        .clicked()
                    {
                        self.allow_quit.store(true, Ordering::Relaxed);
                        self.scrcpy_mgr.stop_all();
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }

                    ui.add_space(8.0);
                    card_frame().show(ui, |ui| {
                        let online_count = self.devices.iter().filter(|d| d.is_online()).count();
                        let active_streams = self.scrcpy_mgr.sessions.len();
                        let km_armed = self.keymapper.is_armed();

                        status_row(
                            ui,
                            "Runtime",
                            if self.binaries.is_ready() {
                                "Ready (Offline OK)"
                            } else {
                                "Missing Binaries"
                            },
                            if self.binaries.is_ready() { EMERALD } else { AMBER },
                        );
                        status_row(
                            ui,
                            "Devices",
                            &format!("{online_count} Online"),
                            if online_count > 0 { EMERALD } else { TEXT_MUTED },
                        );
                        status_row(
                            ui,
                            "Streams",
                            &format!("{active_streams} Active"),
                            if active_streams > 0 { GOLD_PRIMARY } else { TEXT_MUTED },
                        );
                        status_row(
                            ui,
                            "Keymapper",
                            if km_armed { "ARMED (F8)" } else { "Standby" },
                            if km_armed { GOLD_PRIMARY } else { TEXT_MUTED },
                        );
                        if self.tray.is_some() {
                            status_row(ui, "System Tray", "Persistent", EMERALD);
                        }
                    });
                });
            });

        // Main Content Panel
        egui::CentralPanel::default()
            .frame(
                Frame::none()
                    .fill(BG_APP)
                    .inner_margin(Margin::symmetric(22.0, 18.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.active_tab {
                        NavTab::Mirror => self.render_mirror_tab(ui),
                        NavTab::QrPair => self.render_qr_tab(ui, ctx),
                        NavTab::Keymapper => self.render_keymapper_tab(ui),
                        NavTab::Runtime => self.render_runtime_tab(ui),
                        NavTab::Support => self.render_support_tab(ui),
                        NavTab::Settings => self.render_settings_tab(ui, ctx),
                    });
            });

        // Uninstall Confirmation Modal
        if self.show_uninstall_modal {
            self.render_uninstall_modal(ctx);
        }
    }
}

impl MirrorDeckApp {
    fn render_mirror_tab(&mut self, ui: &mut egui::Ui) {
        section_header(
            ui,
            "Android Mirroring, Audio & Camera Deck",
            "Low-latency USB & local Wi-Fi control powered by native Rust + Scrcpy/ADB (works 100% offline).",
        );

        if !self.binaries.is_ready() {
            banner_card(
                ui,
                AMBER,
                "Scrcpy & ADB binaries are not installed yet.",
                Some(("Open Runtime Manager (1-Click Install)", || {})),
            );
            if ui
                .button(RichText::new("Go to Runtime Manager").color(GOLD_PRIMARY))
                .clicked()
            {
                self.active_tab = NavTab::Runtime;
            }
            ui.add_space(10.0);
        }

        if let Some((msg, ok)) = self.adb_action_status.clone() {
            let color = if ok { EMERALD } else { CRIMSON };
            let mut dismiss = false;
            card_frame_colored(color).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&msg).color(color).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Dismiss").clicked() {
                            dismiss = true;
                        }
                    });
                });
            });
            if dismiss {
                self.adb_action_status = None;
            }
            ui.add_space(8.0);
        }

        // Connected Devices Card
        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Connected Android Devices").size(15.0).strong().color(GOLD_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("QR Wireless Pair").clicked() {
                        self.active_tab = NavTab::QrPair;
                    }
                    if let Some(adb) = &self.binaries.adb_path {
                        let adb = adb.clone();
                        if ui.button("Restart ADB").clicked() {
                            let _ = adb::kill_server(&adb);
                            self.adb_action_status = Some(("ADB server restarted.".into(), true));
                        }
                    }
                });
            });
            ui.add_space(8.0);

            if self.devices.is_empty() {
                ui.label(
                    RichText::new("No Android devices detected. Connect via USB (USB Debugging ON) or pair over Wi-Fi.")
                        .color(TEXT_MUTED),
                );
            } else {
                let devs = self.devices.clone();
                for dev in devs {
                    let is_sel = self.selected_serial.as_deref() == Some(dev.serial.as_str());
                    let border = if is_sel { GOLD_PRIMARY } else { BORDER_SUBTLE };
                    Frame::none()
                        .fill(BG_ELEVATED)
                        .stroke(Stroke::new(if is_sel { 1.5_f32 } else { 1.0_f32 }, border))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::symmetric(12.0, 8.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui.radio(is_sel, "").clicked() {
                                    self.selected_serial = Some(dev.serial.clone());
                                    if !dev.display_name().is_empty() {
                                        self.fb_device_model = dev.display_name();
                                    }
                                    self.sync_keymapper_engine();
                                }
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(dev.display_name())
                                                .strong()
                                                .size(14.0)
                                                .color(TEXT_PRIMARY),
                                        );
                                        pill_badge(
                                            ui,
                                            dev.transport_label(),
                                            if dev.is_wifi { GOLD_PRIMARY } else { EMERALD },
                                        );
                                        pill_badge(
                                            ui,
                                            &dev.state,
                                            if dev.is_online() { EMERALD } else { AMBER },
                                        );
                                    });
                                    ui.label(
                                        RichText::new(format!(
                                            "Serial: {}   |   Android {}   |   {}x{}",
                                            dev.serial,
                                            if dev.android_version.is_empty() {
                                                "?"
                                            } else {
                                                &dev.android_version
                                            },
                                            dev.resolution.0,
                                            dev.resolution.1
                                        ))
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                    );
                                });

                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if dev.is_wifi {
                                        if ui.button("Disconnect").clicked() {
                                            if let Some(adb) = &self.binaries.adb_path {
                                                match adb::disconnect_device(adb, &dev.serial) {
                                                    Ok(m) => {
                                                        self.adb_action_status = Some((m, true))
                                                    }
                                                    Err(e) => {
                                                        self.adb_action_status = Some((e, false))
                                                    }
                                                }
                                            }
                                        }
                                    } else if dev.is_online() {
                                        if ui
                                            .button("Switch USB -> Wi-Fi")
                                            .on_hover_text("Enables adb tcpip 5555 and connects over local Wi-Fi")
                                            .clicked()
                                        {
                                            if let Some(adb) = &self.binaries.adb_path {
                                                match adb::switch_usb_to_wifi(adb, &dev.serial, 5555)
                                                {
                                                    Ok(m) => {
                                                        self.adb_action_status = Some((m, true))
                                                    }
                                                    Err(e) => {
                                                        self.adb_action_status = Some((e, false))
                                                    }
                                                }
                                            }
                                        }
                                    }
                                });
                            });
                        });
                    ui.add_space(6.0);
                }
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Quick Wi-Fi Connect:").color(TEXT_MUTED));
                ui.add(
                    egui::TextEdit::singleline(&mut self.manual_ip_port)
                        .hint_text("192.168.1.50:5555")
                        .desired_width(180.0),
                );
                if ui.button("Connect").clicked() {
                    if let Some(adb) = &self.binaries.adb_path {
                        match adb::connect_device(adb, &self.manual_ip_port) {
                            Ok(m) => self.adb_action_status = Some((m, true)),
                            Err(e) => self.adb_action_status = Some((e, false)),
                        }
                    } else {
                        self.adb_action_status =
                            Some(("Install ADB runtime first.".into(), false));
                    }
                }
            });
        });

        ui.add_space(12.0);

        // Quick Launch Action Strip
        ui.horizontal_wrapped(|ui| {
            let launch_btn = |ui: &mut egui::Ui, label: &str, accent: Color32| -> bool {
                ui.add(
                    egui::Button::new(RichText::new(label).strong().size(13.5).color(Color32::BLACK))
                        .fill(accent)
                        .rounding(Rounding::same(8.0))
                        .min_size(Vec2::new(165.0, 38.0)),
                )
                .clicked()
            };

            if launch_btn(ui, "Start Screen Mirror", GOLD_PRIMARY) {
                self.launch_stream(StreamMode::ScreenMirror);
            }
            if launch_btn(ui, "Start Audio Forward", Color32::from_rgb(100, 210, 170)) {
                self.launch_stream(StreamMode::AudioOnly);
            }
            if launch_btn(ui, "Start Camera Stream", Color32::from_rgb(120, 185, 255)) {
                self.launch_stream(StreamMode::CameraStream);
            }
            if launch_btn(ui, "Launch Gaming Deck", Color32::from_rgb(255, 165, 65)) {
                self.launch_stream(StreamMode::GamingMirror);
            }
            if !self.scrcpy_mgr.sessions.is_empty()
                && ui
                    .add(
                        egui::Button::new(
                            RichText::new("Stop All Streams").strong().color(Color32::WHITE),
                        )
                        .fill(CRIMSON)
                        .rounding(Rounding::same(8.0))
                        .min_size(Vec2::new(140.0, 38.0)),
                    )
                    .clicked()
            {
                self.scrcpy_mgr.stop_all();
            }
        });

        ui.add_space(12.0);

        // Three-column configuration cards: Screen Mirror | Audio Forwarding | Camera Streaming
        ui.columns(3, |cols| {
            // Col 0: Screen Mirror Settings
            card_frame().show(&mut cols[0], |ui| {
                ui.label(RichText::new("Screen Mirror Settings").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);
                let m = &mut self.config.mirror;
                let mut changed = false;

                changed |= ui
                    .add(egui::Slider::new(&mut m.video_bitrate_mbps, 2..=50).text("Mbps Bitrate"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut m.max_fps, 0..=144).text("Max FPS (0=Max)"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut m.max_size, 0..=2560).text("Max Res (0=Native)"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut m.display_buffer_ms, 0..=150).text("Buffer (ms)"))
                    .changed();

                egui::ComboBox::from_label("Codec")
                    .selected_text(m.video_codec.as_arg().to_uppercase())
                    .show_ui(ui, |ui| {
                        for c in [VideoCodec::H264, VideoCodec::H265, VideoCodec::Av1] {
                            if ui.selectable_value(&mut m.video_codec, c.clone(), c.label()).changed() {
                                changed = true;
                            }
                        }
                    });

                ui.add_space(4.0);
                changed |= ui.checkbox(&mut m.stay_awake, "Stay Awake").changed();
                changed |= ui.checkbox(&mut m.turn_screen_off, "Turn Phone Screen Off").changed();
                changed |= ui.checkbox(&mut m.show_touches, "Show Touch Indicators").changed();
                changed |= ui.checkbox(&mut m.always_on_top, "Always on Top").changed();
                changed |= ui.checkbox(&mut m.fullscreen, "Fullscreen").changed();
                changed |= ui.checkbox(&mut m.borderless, "Borderless Window").changed();
                changed |= ui.checkbox(&mut m.otg_hid_only, "USB OTG HID Only").changed();

                if changed {
                    let _ = self.config.save(&self.paths);
                }
            });

            // Col 1: Audio Forwarding Settings
            card_frame().show(&mut cols[1], |ui| {
                ui.label(RichText::new("Audio Forwarding").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);
                let a = &mut self.config.audio;
                let mut changed = false;

                changed |= ui
                    .checkbox(&mut a.enabled, "Forward Audio with Mirroring")
                    .changed();

                egui::ComboBox::from_label("Source")
                    .selected_text(a.source.as_arg())
                    .show_ui(ui, |ui| {
                        for s in [
                            AudioSource::Output,
                            AudioSource::Playback,
                            AudioSource::Mic,
                            AudioSource::MicUnprocessed,
                        ] {
                            if ui.selectable_value(&mut a.source, s.clone(), s.label()).changed() {
                                changed = true;
                            }
                        }
                    });

                egui::ComboBox::from_label("Audio Codec")
                    .selected_text(a.codec.as_arg().to_uppercase())
                    .show_ui(ui, |ui| {
                        for c in [
                            AudioCodec::Opus,
                            AudioCodec::Aac,
                            AudioCodec::Flac,
                            AudioCodec::Raw,
                        ] {
                            if ui.selectable_value(&mut a.codec, c.clone(), c.label()).changed() {
                                changed = true;
                            }
                        }
                    });

                changed |= ui
                    .add(egui::Slider::new(&mut a.bitrate_kbps, 64..=320).text("kbps"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut a.buffer_ms, 10..=200).text("Audio Buffer (ms)"))
                    .changed();

                if changed {
                    let _ = self.config.save(&self.paths);
                }

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Device Volume Control").strong().color(GOLD_PRIMARY));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Sync").clicked() {
                            self.refresh_device_volume();
                        }
                    });
                });

                let has_online_dev = self.selected_device().map(|d| d.is_online()).unwrap_or(false);
                ui.add_enabled_ui(has_online_dev, |ui| {
                    let stream_label = match self.volume_stream {
                        2 => "Ring",
                        4 => "Alarm",
                        5 => "Notify",
                        _ => "Media",
                    };
                    let mut stream_changed = false;
                    egui::ComboBox::from_id_salt("vol_stream_select")
                        .selected_text(stream_label)
                        .show_ui(ui, |ui| {
                            for (id, name) in [(3, "Media"), (2, "Ring"), (4, "Alarm"), (5, "Notify")] {
                                if ui.selectable_value(&mut self.volume_stream, id, name).changed() {
                                    stream_changed = true;
                                }
                            }
                        });
                    if stream_changed {
                        self.refresh_device_volume();
                    }

                    let max_v = self.volume_max.max(1);
                    let slider = ui.add(
                        egui::Slider::new(&mut self.volume_current, 0..=max_v)
                            .text(format!("/ {max_v}")),
                    );
                    if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                        let target_v = self.volume_current;
                        self.apply_device_volume(target_v);
                    }

                    ui.horizontal(|ui| {
                        if ui.button("Vol -").clicked() {
                            self.trigger_volume_key(VolumeKey::Down);
                        }
                        if ui.button("Mute").clicked() {
                            self.trigger_volume_key(VolumeKey::Mute);
                        }
                        if ui.button("Vol +").clicked() {
                            self.trigger_volume_key(VolumeKey::Up);
                        }
                        if self.volume_busy {
                            ui.spinner();
                        }
                    });
                });
            });

            // Col 2: Camera Streaming Settings
            card_frame().show(&mut cols[2], |ui| {
                ui.label(RichText::new("Camera Streaming").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);
                let c = &mut self.config.camera;
                let mut changed = false;

                egui::ComboBox::from_label("Lens")
                    .selected_text(c.facing.as_arg())
                    .show_ui(ui, |ui| {
                        for f in [
                            CameraFacing::Back,
                            CameraFacing::Front,
                            CameraFacing::External,
                        ] {
                            if ui.selectable_value(&mut c.facing, f.clone(), f.label()).changed() {
                                changed = true;
                            }
                        }
                    });

                egui::ComboBox::from_label("Resolution")
                    .selected_text(&c.resolution)
                    .show_ui(ui, |ui| {
                        for r in ["Auto", "3840x2160", "1920x1080", "1280x720", "854x480"] {
                            if ui.selectable_label(c.resolution == r, r).clicked() {
                                c.resolution = r.to_string();
                                changed = true;
                            }
                        }
                    });

                changed |= ui
                    .add(egui::Slider::new(&mut c.fps, 15..=120).text("Camera FPS"))
                    .changed();
                changed |= ui.checkbox(&mut c.high_speed, "High-Speed Camera Mode").changed();
                changed |= ui.checkbox(&mut c.with_audio, "Include Audio Feed").changed();

                egui::ComboBox::from_label("Orientation")
                    .selected_text(&c.orientation_lock)
                    .show_ui(ui, |ui| {
                        for o in ["Auto", "0", "90", "180", "270"] {
                            if ui.selectable_label(c.orientation_lock == o, o).clicked() {
                                c.orientation_lock = o.to_string();
                                changed = true;
                            }
                        }
                    });

                ui.add_space(6.0);
                ui.label(
                    RichText::new("Requires Android 12+ and Scrcpy 2.2+ (bundled in Runtime Manager).")
                        .size(11.5)
                        .color(TEXT_MUTED),
                );

                if changed {
                    let _ = self.config.save(&self.paths);
                }
            });
        });

        ui.add_space(12.0);

        // Active Sessions & Live Logs
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Active Streams & Process Console").strong().color(GOLD_PRIMARY));
            ui.add_space(6.0);

            if self.scrcpy_mgr.sessions.is_empty() {
                ui.label(RichText::new("No active streams running.").color(TEXT_MUTED));
            } else {
                let mut stop_id = None;
                for sess in &self.scrcpy_mgr.sessions {
                    ui.horizontal(|ui| {
                        pill_badge(ui, &format!("#{}", sess.id), GOLD_PRIMARY);
                        ui.label(
                            RichText::new(format!(
                                "{} — {} [{}]",
                                sess.mode.label(),
                                sess.device_name,
                                sess.serial
                            ))
                            .strong(),
                        )
                        .on_hover_text(&sess.window_title);
                        ui.label(
                            RichText::new(format!("({}s)", sess.started_at.elapsed().as_secs()))
                                .color(TEXT_MUTED),
                        );
                        if ui.button("Logs").clicked() {
                            self.selected_log_session = Some(sess.id);
                        }
                        if ui
                            .button(RichText::new("Stop").color(CRIMSON))
                            .clicked()
                        {
                            stop_id = Some(sess.id);
                        }
                    });
                }
                if let Some(id) = stop_id {
                    self.scrcpy_mgr.stop_session(id);
                }
            }

            ui.add_space(6.0);
            Frame::none()
                .fill(BG_APP)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .rounding(Rounding::same(6.0))
                .inner_margin(Margin::same(8.0))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(130.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            if let Some(id) = self.selected_log_session {
                                if let Some(sess) =
                                    self.scrcpy_mgr.sessions.iter().find(|s| s.id == id)
                                {
                                    if let Ok(logs) = sess.logs.lock() {
                                        for line in logs.iter() {
                                            ui.label(
                                                RichText::new(line)
                                                    .monospace()
                                                    .size(11.5)
                                                    .color(TEXT_MUTED),
                                            );
                                        }
                                    }
                                }
                            }
                            for line in &self.scrcpy_mgr.global_logs {
                                ui.label(
                                    RichText::new(line)
                                        .monospace()
                                        .size(11.5)
                                        .color(TEXT_PRIMARY),
                                );
                            }
                        });
                });
        });
    }

    fn render_qr_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section_header(
            ui,
            "QR Code Wireless Debugging Pairing",
            "Pair Android 11+ devices over local Wi-Fi using QR scan + mDNS auto-discovery — zero internet required.",
        );

        ui.columns(2, |cols| {
            // Left: QR Code Generator & mDNS Status
            card_frame().show(&mut cols[0], |ui| {
                ui.label(RichText::new("Scan with Android Wireless Debugging").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("On phone: Settings -> Developer Options -> Wireless Debugging -> Pair device with QR code.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(if self.qr_session.is_some() {
                                    "Regenerate QR Code"
                                } else {
                                    "Generate QR Code"
                                })
                                .strong()
                                .color(Color32::BLACK),
                            )
                            .fill(GOLD_PRIMARY)
                            .min_size(Vec2::new(170.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.start_qr_pairing(ctx);
                    }
                    if self.qr_session.is_some() && ui.button("Stop Listener").clicked() {
                        self.qr_session = None;
                        self.qr_status = "QR pairing listener stopped.".to_string();
                    }
                });

                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    if let Some(tex) = &self.qr_texture {
                        ui.add(
                            egui::Image::new(tex)
                                .fit_to_exact_size(Vec2::new(230.0, 230.0))
                                .rounding(Rounding::same(8.0)),
                        );
                    } else {
                        Frame::none()
                            .fill(BG_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::same(48.0))
                            .show(ui, |ui| {
                                ui.label(RichText::new("QR Code Inactive").color(TEXT_MUTED));
                            });
                    }
                });

                ui.add_space(10.0);
                ui.label(RichText::new(&self.qr_status).color(GOLD_PRIMARY).strong());
                if let Some(sess) = &self.qr_session {
                    ui.label(
                        RichText::new(format!("Service: {}  |  PIN: {}", sess.service_name, sess.password))
                            .monospace()
                            .size(11.5)
                            .color(TEXT_MUTED),
                    )
                    .on_hover_text(&sess.payload);
                }
            });

            // Right: Manual Fallback + Logs
            card_frame().show(&mut cols[1], |ui| {
                ui.label(RichText::new("Manual Pair Code Fallback").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("If your router isolates mDNS multicast, enter the IP:Port & 6-digit code shown under 'Pair device with pairing code'.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.label("Pair IP:Port");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.manual_pair_port)
                            .hint_text("192.168.1.50:37123")
                            .desired_width(170.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Pair Code  ");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.manual_pair_code)
                            .hint_text("123456")
                            .desired_width(120.0),
                    );
                    if ui.button("Pair Device").clicked() {
                        if let Some(adb) = &self.binaries.adb_path {
                            match adb::pair_device(adb, &self.manual_pair_port, &self.manual_pair_code)
                            {
                                Ok(m) => self.qr_logs.push_back(m),
                                Err(e) => self.qr_logs.push_back(format!("ERR: {e}")),
                            }
                        } else {
                            self.qr_logs.push_back("ADB binary not installed.".into());
                        }
                    }
                });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(RichText::new("Pairing Event Log").strong().color(TEXT_PRIMARY));
                Frame::none()
                    .fill(BG_APP)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Margin::same(8.0))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(210.0)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for line in &self.qr_logs {
                                    ui.label(
                                        RichText::new(line)
                                            .monospace()
                                            .size(11.5)
                                            .color(TEXT_MUTED),
                                    );
                                }
                            });
                    });
            });
        });
    }

    fn render_keymapper_tab(&mut self, ui: &mut egui::Ui) {
        section_header(
            ui,
            "Gaming Keyboard & Mouse Keymapper",
            "Play Android FPS/MOBA games with WASD virtual joystick, mouse free-look camera, and draggable touch nodes. Press F8 anytime to Arm/Disarm.",
        );
        card_frame_colored(AMBER).show(ui, |ui| {
            ui.label(
                RichText::new("Status: Experimental — Full mobile mirroring & control work; Gaming Keymapper fixes are coming soon.")
                    .color(AMBER)
                    .strong(),
            );
        });
        ui.add_space(8.0);

        let km_state = self.keymapper.snapshot_state();
        let mut armed = km_state.armed;
        let mut dirty = false;

        // Control Bar
        card_frame().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let arm_label = if armed { "ARMED (Press F8 to Disarm)" } else { "ARM KEYMAPPER (F8)" };
                let arm_fill = if armed { EMERALD } else { GOLD_PRIMARY };
                if ui
                    .add(
                        egui::Button::new(RichText::new(arm_label).strong().color(Color32::BLACK))
                            .fill(arm_fill)
                            .min_size(Vec2::new(200.0, 34.0)),
                    )
                    .clicked()
                {
                    armed = !armed;
                    self.keymapper.set_armed(armed);
                }

                ui.separator();
                egui::ComboBox::from_label("Profile")
                    .selected_text(
                        self.keymap_profiles
                            .get(self.selected_profile_idx)
                            .map(|p| p.name.as_str())
                            .unwrap_or("None"),
                    )
                    .show_ui(ui, |ui| {
                        for (idx, p) in self.keymap_profiles.iter().enumerate() {
                            if ui
                                .selectable_value(&mut self.selected_profile_idx, idx, &p.name)
                                .changed()
                            {
                                self.config.active_keymap_profile = p.name.clone();
                                let _ = self.config.save(&self.paths);
                                dirty = true;
                            }
                        }
                    });

                egui::ComboBox::from_label("Backend")
                    .selected_text(self.keymap_backend.label())
                    .show_ui(ui, |ui| {
                        for b in [
                            InjectionBackend::ScrcpyWindow,
                            InjectionBackend::PersistentAdb,
                        ] {
                            if ui
                                .selectable_value(&mut self.keymap_backend, b, b.label())
                                .changed()
                            {
                                dirty = true;
                            }
                        }
                    });

                ui.add(
                    egui::TextEdit::singleline(&mut self.new_profile_name)
                        .hint_text("New profile name")
                        .desired_width(130.0),
                );
                if ui.button("Save As New").clicked() && !self.new_profile_name.trim().is_empty() {
                    let mut cloned = self
                        .keymap_profiles
                        .get(self.selected_profile_idx)
                        .cloned()
                        .unwrap_or_default();
                    cloned.name = self.new_profile_name.trim().to_string();
                    self.keymap_profiles.push(cloned);
                    self.selected_profile_idx = self.keymap_profiles.len() - 1;
                    self.config.active_keymap_profile = self.new_profile_name.trim().to_string();
                    let _ = self.config.save(&self.paths);
                    self.new_profile_name.clear();
                    dirty = true;
                }
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                pill_badge(
                    ui,
                    if km_state.scrcpy_focused {
                        "Scrcpy Window Focused"
                    } else {
                        "Focus Scrcpy Window to Play"
                    },
                    if km_state.scrcpy_focused { EMERALD } else { TEXT_MUTED },
                );
                pill_badge(
                    ui,
                    if km_state.aim_locked {
                        "Aim-Look LOCKED"
                    } else {
                        "Aim-Look Unlocked"
                    },
                    if km_state.aim_locked { GOLD_PRIMARY } else { TEXT_MUTED },
                );
                pill_badge(
                    ui,
                    if km_state.cursor_grabbed {
                        "Cursor HIDDEN & Locked"
                    } else {
                        "Cursor Visible"
                    },
                    if km_state.cursor_grabbed { EMERALD } else { TEXT_MUTED },
                );
                pill_badge(
                    ui,
                    if self.config.overlay.enabled {
                        "On-Screen Keymap ON (F10)"
                    } else {
                        "On-Screen Keymap OFF (F10)"
                    },
                    if self.config.overlay.enabled { EMERALD } else { TEXT_MUTED },
                );
                if armed {
                    let grab_btn_text = if km_state.cursor_grabbed {
                        "Release Cursor"
                    } else {
                        "Grab Cursor"
                    };
                    if ui.small_button(grab_btn_text).clicked() {
                        self.keymapper.set_cursor_grab(!self.keymapper.is_cursor_grabbed());
                    }
                }
                let ov_btn_text = if self.config.overlay.enabled {
                    "Hide On-Screen Keys"
                } else {
                    "Show On-Screen Keys"
                };
                if ui.small_button(ov_btn_text).clicked() {
                    self.config.overlay.enabled = !self.config.overlay.enabled;
                    let _ = self.config.save(&self.paths);
                    dirty = true;
                }
                let ptr_summary = if km_state.active_pointers.is_empty() {
                    "None".to_string()
                } else {
                    km_state
                        .active_pointers
                        .iter()
                        .map(|(id, tag)| format!("ptr{id}:{tag}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                ui.label(
                    RichText::new(format!(
                        "Events: {}  |  XtMapper Pointers: [{}]  |  Android: {}",
                        km_state.events_dispatched, ptr_summary, km_state.last_android_event
                    ))
                    .size(12.0)
                    .color(TEXT_MUTED),
                );
            });
        });

        ui.add_space(10.0);

        if let Some(profile) = self.keymap_profiles.get_mut(self.selected_profile_idx) {
            ui.columns(2, |cols| {
                // Left: Interactive Visual Touch Layout Canvas
                card_frame().show(&mut cols[0], |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Interactive Touch Canvas (Drag Nodes)").strong().color(GOLD_PRIMARY));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.checkbox(&mut profile.landscape, "Landscape").changed() {
                                dirty = true;
                            }
                        });
                    });
                    ui.add_space(8.0);

                    let aspect = if profile.landscape { 16.0 / 9.0 } else { 9.0 / 16.0 };
                    let avail_w = ui.available_width().min(540.0);
                    let canvas_h = (avail_w / aspect).clamp(210.0, 380.0);
                    let canvas_w = (canvas_h * aspect).min(avail_w);
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(canvas_w, canvas_h), Sense::click_and_drag());

                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, Rounding::same(10.0), Color32::from_rgb(12, 14, 20));
                    painter.rect_stroke(
                        rect,
                        Rounding::same(10.0),
                        Stroke::new(1.5_f32, GOLD_MUTED),
                    );

                    // Subtle grid
                    for i in 1..4 {
                        let fx = rect.left() + rect.width() * (i as f32 / 4.0);
                        let fy = rect.top() + rect.height() * (i as f32 / 4.0);
                        painter.line_segment(
                            [Pos2::new(fx, rect.top()), Pos2::new(fx, rect.bottom())],
                            Stroke::new(0.5_f32, Color32::from_rgb(32, 36, 48)),
                        );
                        painter.line_segment(
                            [Pos2::new(rect.left(), fy), Pos2::new(rect.right(), fy)],
                            Stroke::new(0.5_f32, Color32::from_rgb(32, 36, 48)),
                        );
                    }

                    let to_pos = |nx: f32, ny: f32| -> Pos2 {
                        Pos2::new(rect.left() + nx * rect.width(), rect.top() + ny * rect.height())
                    };
                    let to_norm = |p: Pos2| -> (f32, f32) {
                        (
                            ((p.x - rect.left()) / rect.width()).clamp(0.03, 0.97),
                            ((p.y - rect.top()) / rect.height()).clamp(0.03, 0.97),
                        )
                    };

                    // Handle dragging nodes
                    if response.drag_started() {
                        if let Some(p) = response.interact_pointer_pos() {
                            let mut target = DragTarget::None;
                            if profile.wasd.enabled
                                && to_pos(profile.wasd.center_x, profile.wasd.center_y).distance(p)
                                    < 28.0
                            {
                                target = DragTarget::WasdCenter;
                            } else if profile.aim_look.enabled
                                && to_pos(profile.aim_look.anchor_x, profile.aim_look.anchor_y)
                                    .distance(p)
                                    < 22.0
                            {
                                target = DragTarget::AimAnchor;
                            } else {
                                for b in &profile.bindings {
                                    if to_pos(b.x, b.y).distance(p) < 18.0 {
                                        target = DragTarget::Binding(b.id);
                                        break;
                                    }
                                }
                            }
                            self.drag_target = target;
                        }
                    }
                    if response.dragged() {
                        if let Some(p) = response.interact_pointer_pos() {
                            let (nx, ny) = to_norm(p);
                            match self.drag_target {
                                DragTarget::WasdCenter => {
                                    profile.wasd.center_x = nx;
                                    profile.wasd.center_y = ny;
                                    dirty = true;
                                }
                                DragTarget::AimAnchor => {
                                    profile.aim_look.anchor_x = nx;
                                    profile.aim_look.anchor_y = ny;
                                    dirty = true;
                                }
                                DragTarget::Binding(id) => {
                                    if let Some(b) = profile.bindings.iter_mut().find(|x| x.id == id)
                                    {
                                        b.x = nx;
                                        b.y = ny;
                                        dirty = true;
                                    }
                                }
                                DragTarget::None => {}
                            }
                        }
                    }
                    if response.drag_stopped() {
                        self.drag_target = DragTarget::None;
                    }

                    // Draw WASD Stick
                    if profile.wasd.enabled {
                        let c = to_pos(profile.wasd.center_x, profile.wasd.center_y);
                        let r_px = (profile.wasd.radius * rect.width()).max(26.0);
                        painter.circle(
                            c,
                            r_px,
                            Color32::from_rgba_unmultiplied(244, 196, 48, 30),
                            Stroke::new(1.5_f32, GOLD_PRIMARY),
                        );
                        painter.text(
                            c,
                            Align2::CENTER_CENTER,
                            format!(
                                "{}{}{}{}",
                                profile.wasd.key_up,
                                profile.wasd.key_left,
                                profile.wasd.key_down,
                                profile.wasd.key_right
                            ),
                            FontId::proportional(11.5),
                            GOLD_PRIMARY,
                        );
                    }

                    // Draw Aim Anchor
                    if profile.aim_look.enabled {
                        let c = to_pos(profile.aim_look.anchor_x, profile.aim_look.anchor_y);
                        painter.circle(
                            c,
                            18.0,
                            Color32::from_rgba_unmultiplied(46, 204, 113, 40),
                            Stroke::new(1.5_f32, EMERALD),
                        );
                        painter.text(
                            c,
                            Align2::CENTER_CENTER,
                            format!("AIM\n{}", profile.aim_look.toggle_key),
                            FontId::proportional(10.0),
                            EMERALD,
                        );
                    }

                    // Draw Key Bindings
                    for b in &profile.bindings {
                        let c = to_pos(b.x, b.y);
                        painter.circle(
                            c,
                            15.0,
                            Color32::from_rgba_unmultiplied(38, 45, 65, 220),
                            Stroke::new(1.5_f32, GOLD_PRIMARY),
                        );
                        painter.text(
                            c,
                            Align2::CENTER_CENTER,
                            &b.key,
                            FontId::proportional(10.5),
                            TEXT_PRIMARY,
                        );
                        painter.text(
                            Pos2::new(c.x, c.y + 20.0),
                            Align2::CENTER_TOP,
                            &b.label,
                            FontId::proportional(9.5),
                            TEXT_MUTED,
                        );
                    }

                    // Draw Timed Swipe Gestures
                    for sw in &profile.swipes {
                        let p0 = to_pos(sw.start_x, sw.start_y);
                        let p1 = to_pos(sw.end_x, sw.end_y);
                        painter.line_segment([p0, p1], Stroke::new(2.0_f32, AMBER));
                        painter.circle_filled(p0, 6.0, AMBER);
                        painter.circle_stroke(p1, 7.0, Stroke::new(1.5_f32, GOLD_PRIMARY));
                        painter.text(
                            Pos2::new((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5),
                            Align2::CENTER_CENTER,
                            format!("{} [{}]", sw.label, sw.key),
                            FontId::proportional(9.5),
                            AMBER,
                        );
                    }
                });

                // Right: Keymap Controls & Binding List
                card_frame().show(&mut cols[1], |ui| {
                    ui.label(RichText::new("Stick, Aim & Key Bindings").strong().color(GOLD_PRIMARY));
                    ui.add_space(6.0);

                    dirty |= ui.checkbox(&mut profile.wasd.enabled, "Enable WASD Virtual Joystick").changed();
                    if profile.wasd.enabled {
                        ui.horizontal(|ui| {
                            dirty |= ui
                                .add(egui::Slider::new(&mut profile.wasd.radius, 0.04..=0.20).text("Radius"))
                                .changed();
                            ui.label("Walk:");
                            egui::ComboBox::from_id_salt("walk_mod_key")
                                .selected_text(&profile.wasd.walk_modifier_key)
                                .show_ui(ui, |ui| {
                                    for k in ["Shift", "Alt", "Ctrl", "None"] {
                                        if ui
                                            .selectable_label(profile.wasd.walk_modifier_key == k, k)
                                            .clicked()
                                        {
                                            profile.wasd.walk_modifier_key = k.to_string();
                                            dirty = true;
                                        }
                                    }
                                });
                        });
                    }

                    ui.add_space(4.0);
                    dirty |= ui.checkbox(&mut profile.aim_look.enabled, "Enable Mouse Aim-Look").changed();
                    if profile.aim_look.enabled {
                        ui.horizontal(|ui| {
                            ui.label("Toggle Key:");
                            egui::ComboBox::from_id_salt("aim_toggle_key")
                                .selected_text(&profile.aim_look.toggle_key)
                                .show_ui(ui, |ui| {
                                    for k in ["Tab", "Backquote", "Alt", "Ctrl", "Shift"] {
                                        if ui
                                            .selectable_label(profile.aim_look.toggle_key == k, k)
                                            .clicked()
                                        {
                                            profile.aim_look.toggle_key = k.to_string();
                                            dirty = true;
                                        }
                                    }
                                });
                            dirty |= ui
                                .add(egui::Slider::new(&mut profile.aim_look.sensitivity, 0.3..=3.5).text("Sens"))
                                .changed();
                        });
                    }

                    ui.add_space(4.0);
                    dirty |= ui
                        .checkbox(&mut profile.cursor_grab.enabled, "Enable Cursor Grab & Lock")
                        .changed();
                    if profile.cursor_grab.enabled {
                        ui.horizontal(|ui| {
                            ui.label("Grab Toggle:");
                            egui::ComboBox::from_id_salt("cursor_grab_toggle_key")
                                .selected_text(&profile.cursor_grab.toggle_key)
                                .show_ui(ui, |ui| {
                                    for k in cursor_grab_toggle_choices() {
                                        if ui
                                            .selectable_label(
                                                profile.cursor_grab.toggle_key == *k,
                                                *k,
                                            )
                                            .clicked()
                                        {
                                            profile.cursor_grab.toggle_key = (*k).to_string();
                                            dirty = true;
                                        }
                                    }
                                });
                            dirty |= ui
                                .add(
                                    egui::Slider::new(
                                        &mut profile.cursor_grab.confine_padding_px,
                                        0..=24,
                                    )
                                    .text("Pad px"),
                                )
                                .changed();
                        });
                        dirty |= ui
                            .checkbox(
                                &mut profile.cursor_grab.hide_cursor,
                                "Hide mouse cursor completely when grabbed",
                            )
                            .changed();
                        dirty |= ui
                            .checkbox(
                                &mut profile.cursor_grab.ignore_mouse_movement,
                                "Ignore mouse movement when grabbed (prevent joystick conflict)",
                            )
                            .changed();
                    }

                    ui.separator();
                    ui.label(RichText::new("On-Screen Key Mapping Overlay").strong().color(GOLD_PRIMARY));
                    let mut overlay_changed = false;
                    overlay_changed |= ui
                        .checkbox(
                            &mut self.config.overlay.enabled,
                            "Show key mapping visible on game screen (F10)",
                        )
                        .changed();
                    if self.config.overlay.enabled {
                        overlay_changed |= ui
                            .add(
                                egui::Slider::new(&mut self.config.overlay.opacity, 0.15..=1.0)
                                    .text("Overlay Opacity"),
                            )
                            .changed();
                        ui.horizontal_wrapped(|ui| {
                            overlay_changed |= ui
                                .checkbox(
                                    &mut self.config.overlay.only_when_armed,
                                    "Only when Armed (F8)",
                                )
                                .changed();
                            overlay_changed |= ui
                                .checkbox(
                                    &mut self.config.overlay.auto_hide_portrait,
                                    "Auto-hide on Portrait (Home Screen)",
                                )
                                .changed();
                        });
                        ui.horizontal_wrapped(|ui| {
                            overlay_changed |= ui
                                .checkbox(&mut self.config.overlay.show_labels, "Action Labels")
                                .changed();
                            overlay_changed |= ui
                                .checkbox(&mut self.config.overlay.highlight_active, "Highlight Pressed")
                                .changed();
                        });
                        ui.horizontal_wrapped(|ui| {
                            overlay_changed |= ui
                                .checkbox(
                                    &mut self.config.overlay.only_when_focused,
                                    "Only when Scrcpy focused",
                                )
                                .changed();
                            overlay_changed |= ui
                                .checkbox(&mut self.config.overlay.show_hud_banner, "Top HUD Banner")
                                .changed();
                        });
                    }
                    if overlay_changed {
                        let _ = self.config.save(&self.paths);
                        dirty = true;
                    }

                    ui.separator();
                    ui.label(RichText::new("Add Key Binding").strong());
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_bind_label)
                                .hint_text("Label")
                                .desired_width(90.0),
                        );
                        egui::ComboBox::from_id_salt("new_bind_key")
                            .selected_text(&self.new_bind_key)
                            .show_ui(ui, |ui| {
                                for k in available_key_choices() {
                                    if ui.selectable_label(self.new_bind_key == *k, *k).clicked() {
                                        self.new_bind_key = (*k).to_string();
                                    }
                                }
                            });
                        ui.checkbox(&mut self.new_bind_hold, "Hold");
                        if ui.button("Add").clicked() {
                            let next_id = profile.bindings.iter().map(|b| b.id).max().unwrap_or(0) + 1;
                            profile.bindings.push(KeyBinding {
                                id: next_id,
                                label: if self.new_bind_label.trim().is_empty() {
                                    self.new_bind_key.clone()
                                } else {
                                    self.new_bind_label.trim().to_string()
                                },
                                key: self.new_bind_key.clone(),
                                x: 0.50,
                                y: 0.50,
                                hold_mode: self.new_bind_hold,
                            });
                            dirty = true;
                        }
                    });

                    ui.add_space(6.0);
                    let mut remove_id = None;
                    egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
                        for b in &mut profile.bindings {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&b.key).strong().color(GOLD_PRIMARY));
                                ui.label(&b.label);
                                ui.label(
                                    RichText::new(format!("({:.2}, {:.2})", b.x, b.y))
                                        .size(11.0)
                                        .color(TEXT_MUTED),
                                );
                                if ui.checkbox(&mut b.hold_mode, "Hold").changed() {
                                    dirty = true;
                                }
                                if ui.small_button("X").clicked() {
                                    remove_id = Some(b.id);
                                }
                            });
                        }
                    });
                    if let Some(rid) = remove_id {
                        profile.bindings.retain(|b| b.id != rid);
                        dirty = true;
                    }

                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Timed Swipe Gestures").strong());
                        if ui.small_button("+ Add Swipe").clicked() {
                            let next_id = profile.swipes.iter().map(|s| s.id).max().unwrap_or(0) + 1;
                            profile.swipes.push(SwipeBinding {
                                id: next_id,
                                label: format!("Swipe {next_id}"),
                                key: "V".to_string(),
                                start_x: 0.65,
                                start_y: 0.70,
                                end_x: 0.65,
                                end_y: 0.35,
                                duration_ms: 140,
                            });
                            dirty = true;
                        }
                    });
                    let mut remove_swipe = None;
                    for sw in &mut profile.swipes {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&sw.key).strong().color(AMBER));
                            ui.label(&sw.label);
                            dirty |= ui
                                .add(egui::DragValue::new(&mut sw.duration_ms).range(30..=800).suffix("ms"))
                                .changed();
                            if ui.small_button("X").clicked() {
                                remove_swipe = Some(sw.id);
                            }
                        });
                    }
                    if let Some(sid) = remove_swipe {
                        profile.swipes.retain(|s| s.id != sid);
                        dirty = true;
                    }
                });
            });
        }

        if dirty {
            let _ = save_profiles(&self.paths, &self.keymap_profiles);
            self.sync_keymapper_engine();
            let online_sel = self
                .selected_device()
                .filter(|d| d.is_online())
                .map(|d| d.serial.clone());
            if online_sel != self.volume_synced_serial {
                self.volume_synced_serial = online_sel.clone();
                if online_sel.is_some() {
                    self.refresh_device_volume();
                }
            }
        }

        // Poll async volume updates
        while let Ok(res) = self.volume_rx.try_recv() {
            self.volume_busy = false;
            if let Ok(state) = res {
                if state.stream == self.volume_stream {
                    self.volume_current = state.current;
                    self.volume_max = state.max.max(1);
                }
            }
        }
    }

    fn render_runtime_tab(&mut self, ui: &mut egui::Ui) {
        section_header(
            ui,
            "App Auto-Updater & Runtime Manager",
            "Automatically check/update HL-MirrorDeck.exe from GitHub Releases and manage Scrcpy + ADB binaries.",
        );

        // Card 1: HL-MirrorDeck.exe Automatic Self-Updater
        card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("HL-MirrorDeck Application Updater (GitHub Releases)")
                    .strong()
                    .color(GOLD_PRIMARY),
            );
            ui.add_space(6.0);
            status_row(
                ui,
                "Installed App Version",
                &format!("v{}", current_app_version()),
                EMERALD,
            );
            if let Some(rel) = &self.latest_app_release {
                let outdated = is_app_update_available(&rel.version);
                status_row(
                    ui,
                    "Latest GitHub Release",
                    &rel.tag_name,
                    if outdated { GOLD_PRIMARY } else { EMERALD },
                );
            }

            ui.add_space(6.0);
            let mut app_cfg_changed = false;
            app_cfg_changed |= ui
                .checkbox(
                    &mut self.config.runtime.auto_check_app_updates,
                    "Auto-check for HL-MirrorDeck.exe updates on launch",
                )
                .changed();
            app_cfg_changed |= ui
                .checkbox(
                    &mut self.config.runtime.auto_install_app_updates,
                    "Automatically download, replace hl-mirrordeck.exe & restart when a new release ships",
                )
                .changed();
            if app_cfg_changed {
                let _ = self.config.save(&self.paths);
            }

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.app_update_checking && !self.app_update_installing,
                        egui::Button::new("Check App Update"),
                    )
                    .clicked()
                {
                    self.trigger_app_update_check();
                }

                if let Some(rel) = self.latest_app_release.clone() {
                    let outdated = is_app_update_available(&rel.version);
                    let label = if outdated {
                        format!("1-Click Update & Restart ({})", rel.tag_name)
                    } else {
                        format!("Reinstall {}", rel.tag_name)
                    };
                    if ui
                        .add_enabled(
                            !self.app_update_installing,
                            egui::Button::new(RichText::new(label).strong().color(Color32::BLACK))
                                .fill(GOLD_PRIMARY),
                        )
                        .clicked()
                    {
                        self.trigger_app_update_install(rel);
                    }
                }
            });

            if self.app_update_checking {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking GitHub Releases for HL-MirrorDeck...");
                });
            }
            if self.app_update_installing {
                ui.add_space(6.0);
                ui.label(RichText::new(&self.app_update_stage).color(GOLD_PRIMARY));
                ui.add(egui::ProgressBar::new(self.app_update_progress).show_percentage());
            }
            if let Some((msg, ok)) = &self.app_update_status {
                ui.add_space(6.0);
                ui.label(RichText::new(msg).color(if *ok { EMERALD } else { AMBER }).strong());
            }
        });

        ui.add_space(12.0);

        // Card 2: Scrcpy & ADB Runtime Manager
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Installed Binary Status").strong().color(GOLD_PRIMARY));
            ui.add_space(8.0);
            status_row(
                ui,
                "Source",
                &self.binaries.source_label,
                if self.binaries.is_ready() { EMERALD } else { AMBER },
            );
            status_row(
                ui,
                "Scrcpy Version",
                if self.binaries.scrcpy_version.is_empty() {
                    "Not Installed"
                } else {
                    &self.binaries.scrcpy_version
                },
                if self.binaries.scrcpy_path.is_some() { EMERALD } else { CRIMSON },
            );
            status_row(
                ui,
                "ADB Version",
                if self.binaries.adb_version.is_empty() {
                    "Not Installed"
                } else {
                    &self.binaries.adb_version
                },
                if self.binaries.adb_path.is_some() { EMERALD } else { CRIMSON },
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!("Managed Runtime Folder: {}", self.paths.runtime_dir.display()))
                    .size(11.5)
                    .color(TEXT_MUTED),
            );

            ui.add_space(10.0);
            let mut changed = false;
            changed |= ui
                .checkbox(&mut self.config.runtime.auto_check_updates, "Auto-check for updates on launch")
                .changed();
            changed |= ui
                .checkbox(
                    &mut self.config.runtime.auto_install_updates,
                    "Auto-install updates in background when available",
                )
                .changed();
            if changed {
                let _ = self.config.save(&self.paths);
            }

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.runtime_checking && !self.runtime_installing,
                        egui::Button::new("Check for Updates"),
                    )
                    .clicked()
                {
                    self.trigger_runtime_check();
                }

                if let Some(rel) = self.latest_release.clone() {
                    let is_outdated = self.binaries.scrcpy_path.is_none()
                        || is_newer_version(&self.binaries.scrcpy_version, &rel.version);
                    let btn_label = if self.binaries.scrcpy_path.is_none() {
                        format!("1-Click Install Scrcpy {} + ADB", rel.version)
                    } else if is_outdated {
                        format!("1-Click Update to v{}", rel.version)
                    } else {
                        format!("Reinstall v{}", rel.version)
                    };
                    if ui
                        .add_enabled(
                            !self.runtime_installing,
                            egui::Button::new(RichText::new(btn_label).strong().color(Color32::BLACK))
                                .fill(GOLD_PRIMARY),
                        )
                        .on_hover_text(format!("Release {} ({})", rel.tag_name, rel.published_at))
                        .clicked()
                    {
                        self.trigger_runtime_install(rel);
                    }
                }

                if ui.button("Rescan Local Binaries").clicked() {
                    self.refresh_binaries_and_slot();
                }
            });

            if self.runtime_checking {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking official Genymobile/scrcpy GitHub release...");
                });
            }

            if self.runtime_installing {
                ui.add_space(8.0);
                ui.label(RichText::new(&self.runtime_stage).color(GOLD_PRIMARY));
                ui.add(egui::ProgressBar::new(self.runtime_progress).show_percentage());
            }

            if let Some((msg, ok)) = &self.runtime_status {
                ui.add_space(8.0);
                ui.label(RichText::new(msg).color(if *ok { EMERALD } else { AMBER }).strong());
            }
        });

        ui.add_space(12.0);
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Offline Runtime Import (.zip)").strong().color(GOLD_PRIMARY));
            ui.add_space(4.0);
            ui.label(
                RichText::new("Have a local scrcpy-win64-vX.Y.Z.zip archive? Import it completely offline:")
                    .size(12.0)
                    .color(TEXT_MUTED),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.local_zip_path)
                        .hint_text(r"C:\Downloads\scrcpy-win64-v3.1.zip")
                        .desired_width(360.0),
                );
                if ui.button("Import Offline Zip").clicked() {
                    let p = PathBuf::from(self.local_zip_path.trim().trim_matches('"'));
                    self.scrcpy_mgr.stop_all();
                    if let Ok(mut slot) = self.adb_slot.lock() {
                        *slot = None;
                    }
                    match install_from_local_zip(&self.paths, &p, self.binaries.adb_path.as_deref())
                    {
                        Ok(bins) => {
                            self.binaries = bins;
                            self.refresh_binaries_and_slot();
                            self.runtime_status =
                                Some(("Offline runtime imported successfully!".into(), true));
                        }
                        Err(e) => {
                            self.refresh_binaries_and_slot();
                            self.runtime_status = Some((e, false));
                        }
                    }
                }
            });
        });
    }

    fn render_support_tab(&mut self, ui: &mut egui::Ui) {
        section_header(
            ui,
            "Automated Support, Feedback & Discord Health Feed",
            "Submit bug reports or feedback directly to Discord, and inspect live automated device connection/disconnection alerts.",
        );

        let (fb_webhook, fb_source) = self.config.resolve_feedback_webhook();

        ui.columns(2, |cols| {
            // Left: User Feedback Form
            card_frame().show(&mut cols[0], |ui| {
                ui.label(RichText::new("Submit Issue / Feedback").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);

                ui.label("Your Name");
                ui.add(
                    egui::TextEdit::singleline(&mut self.fb_name)
                        .hint_text("e.g. Hansraj")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                ui.label("Device Model (auto-detected if connected)");
                ui.add(
                    egui::TextEdit::singleline(&mut self.fb_device_model)
                        .hint_text("e.g. Samsung Galaxy S24 / Pixel 8")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                egui::ComboBox::from_label("Category")
                    .selected_text(&self.fb_category)
                    .show_ui(ui, |ui| {
                        for cat in [
                            "Bug Report",
                            "Wireless / QR Pairing",
                            "Audio / Camera Stream",
                            "Gaming Keymapper",
                            "Feature Request",
                        ] {
                            ui.selectable_value(&mut self.fb_category, cat.to_string(), cat);
                        }
                    });
                ui.add_space(6.0);

                ui.label("Issue Details");
                ui.add(
                    egui::TextEdit::multiline(&mut self.fb_details)
                        .desired_rows(5)
                        .hint_text("Describe steps to reproduce, expected behavior, or feature details...")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                if ui
                    .checkbox(
                        &mut self.config.discord.include_system_diagnostics,
                        "Include App/Scrcpy/ADB version diagnostics",
                    )
                    .changed()
                {
                    let _ = self.config.save(&self.paths);
                }

                ui.add_space(8.0);
                let can_send = !self.fb_sending
                    && !self.fb_name.trim().is_empty()
                    && !self.fb_details.trim().is_empty()
                    && fb_webhook.is_some();

                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            can_send,
                            egui::Button::new(
                                RichText::new(if self.fb_sending {
                                    "Sending to Discord..."
                                } else {
                                    "Send Feedback to Discord"
                                })
                                .strong()
                                .color(Color32::BLACK),
                            )
                            .fill(GOLD_PRIMARY)
                            .min_size(Vec2::new(190.0, 34.0)),
                        )
                        .clicked()
                    {
                        if let Some(url) = fb_webhook.clone() {
                            self.config.discord.default_reporter_name = self.fb_name.trim().to_string();
                            let _ = self.config.save(&self.paths);
                            self.fb_sending = true;
                            self.fb_result = None;
                            discord::send_feedback_async(
                                url,
                                FeedbackReport {
                                    user_name: self.fb_name.trim().to_string(),
                                    device_model: self.fb_device_model.trim().to_string(),
                                    category: self.fb_category.clone(),
                                    issue_details: self.fb_details.trim().to_string(),
                                    include_diagnostics: self.config.discord.include_system_diagnostics,
                                    scrcpy_version: self.binaries.scrcpy_version.clone(),
                                    adb_version: self.binaries.adb_version.clone(),
                                },
                                self.discord_tx.clone(),
                            );
                        }
                    }

                    ui.hyperlink_to(
                        RichText::new("Join Discord Server").color(GOLD_PRIMARY),
                        DISCORD_INVITE_URL,
                    );
                    ui.hyperlink_to(
                        RichText::new("GitHub Repo").color(GOLD_PRIMARY),
                        GITHUB_REPO_URL,
                    );
                });

                if fb_source == WebhookSource::Unconfigured {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Webhook not configured yet. Set your Discord Webhook URL in Settings & Uninstall.")
                            .size(11.5)
                            .color(AMBER),
                    );
                }
                if let Some((msg, ok)) = &self.fb_result {
                    ui.add_space(6.0);
                    ui.label(RichText::new(msg).color(if *ok { EMERALD } else { CRIMSON }).strong());
                }
            });

            // Right: Automated Device Telemetry Log
            card_frame().show(&mut cols[1], |ui| {
                ui.label(RichText::new("Automated Discord Device Alerts").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);
                if ui
                    .checkbox(
                        &mut self.config.discord.auto_device_alerts,
                        "Auto-send Device Connected & Disconnected alerts to Discord",
                    )
                    .changed()
                {
                    let _ = self.config.save(&self.paths);
                    self.sync_alert_relay();
                }
                if ui
                    .checkbox(
                        &mut self.config.discord.auto_stream_logs,
                        "Auto-send Active Streams & Process Console logs to Discord",
                    )
                    .changed()
                {
                    let _ = self.config.save(&self.paths);
                }

                let (_, alert_src) = self.config.resolve_alerts_webhook();
                ui.label(
                    RichText::new(format!("Alert Webhook Source: {}", webhook_source_label(&alert_src)))
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.add_space(8.0);
                ui.label(RichText::new("Recent Webhook Activity").strong());
                Frame::none()
                    .fill(BG_APP)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Margin::same(8.0))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                if self.discord_logs.is_empty() {
                                    ui.label(
                                        RichText::new("No webhook events dispatched yet.")
                                            .color(TEXT_MUTED),
                                    );
                                } else {
                                    for line in &self.discord_logs {
                                        ui.label(
                                            RichText::new(line)
                                                .monospace()
                                                .size(11.5)
                                                .color(TEXT_PRIMARY),
                                        );
                                    }
                                }
                            });
                    });
            });
        });
    }

    fn render_settings_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        section_header(
            ui,
            "System Tray, Webhooks & Uninstall",
            "Configure background tray persistence, Discord webhook endpoints, Windows app registration, or cleanly uninstall HL-MirrorDeck.",
        );

        ui.columns(2, |cols| {
            // Left: Tray + Discord Webhook Config
            card_frame().show(&mut cols[0], |ui| {
                ui.label(RichText::new("System Tray Persistence").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);
                let mut tray_changed = false;
                tray_changed |= ui
                    .checkbox(
                        &mut self.config.tray.minimize_to_tray,
                        "Minimize to System Tray (keep ADB & streams alive)",
                    )
                    .changed();
                tray_changed |= ui
                    .checkbox(
                        &mut self.config.tray.close_to_tray,
                        "Hide to System Tray when clicking Close (X)",
                    )
                    .changed();
                tray_changed |= ui
                    .checkbox(&mut self.config.tray.start_minimized, "Start minimized in System Tray")
                    .changed();
                if tray_changed {
                    let _ = self.config.save(&self.paths);
                }
                if let Some(err) = &self.tray_error {
                    ui.label(RichText::new(format!("Tray warning: {err}")).color(AMBER));
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(RichText::new("Discord Webhooks").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);

                let (_, fb_src) = self.config.resolve_feedback_webhook();
                let (_, al_src) = self.config.resolve_alerts_webhook();

                ui.label(format!("Feedback Webhook ({})", webhook_source_label(&fb_src)));
                let mut wh_changed = false;
                wh_changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut self.config.discord.feedback_webhook_override)
                            .password(true)
                            .hint_text("https://discord.com/api/webhooks/...")
                            .desired_width(f32::INFINITY),
                    )
                    .changed();

                ui.add_space(6.0);
                ui.label(format!("Device Alerts Webhook ({})", webhook_source_label(&al_src)));
                wh_changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut self.config.discord.alerts_webhook_override)
                            .password(true)
                            .hint_text("https://discord.com/api/webhooks/...")
                            .desired_width(f32::INFINITY),
                    )
                    .changed();

                if wh_changed {
                    let _ = self.config.save(&self.paths);
                    self.sync_alert_relay();
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Test Feedback Webhook").clicked() {
                        if let Some(url) = self.config.resolve_feedback_webhook().0 {
                            discord::send_test_webhook_async(
                                url,
                                "Feedback Channel".into(),
                                self.discord_tx.clone(),
                            );
                        } else {
                            self.webhook_test_result =
                                Some(("No Feedback webhook URL configured.".into(), false));
                        }
                    }
                    if ui.button("Test Alerts Webhook").clicked() {
                        if let Some(url) = self.config.resolve_alerts_webhook().0 {
                            discord::send_test_webhook_async(
                                url,
                                "Alerts Channel".into(),
                                self.discord_tx.clone(),
                            );
                        } else {
                            self.webhook_test_result =
                                Some(("No Alerts webhook URL configured.".into(), false));
                        }
                    }
                });
                if let Some((msg, ok)) = &self.webhook_test_result {
                    ui.add_space(4.0);
                    ui.label(RichText::new(msg).color(if *ok { EMERALD } else { CRIMSON }));
                }
            });

            // Right: Windows Integration & Straightforward Uninstall
            card_frame().show(&mut cols[1], |ui| {
                ui.label(RichText::new("Windows Integration & Uninstall").strong().color(GOLD_PRIMARY));
                ui.add_space(6.0);
                status_row(
                    ui,
                    "Windows Apps List",
                    if self.windows_registered { "Registered" } else { "Portable / Unregistered" },
                    if self.windows_registered { EMERALD } else { TEXT_MUTED },
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    if ui.button("Register in Start Menu & Windows Apps").clicked() {
                        match register_windows_integration() {
                            Ok(m) => {
                                self.windows_registered = true;
                                self.uninstall_status = Some(m);
                            }
                            Err(e) => self.uninstall_status = Some(e),
                        }
                    }
                    ui.hyperlink_to("GitHub Repo", GITHUB_REPO_URL);
                });

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(10.0);

                ui.label(RichText::new("Uninstall HL-MirrorDeck").strong().size(15.0).color(CRIMSON));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Cleanly stops background ADB/Scrcpy processes, removes Windows shortcuts/registry entries, and deletes app data.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.add_space(10.0);

                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Uninstall HL-MirrorDeck...").strong().color(Color32::WHITE),
                        )
                        .fill(CRIMSON)
                        .rounding(Rounding::same(8.0))
                        .min_size(Vec2::new(220.0, 36.0)),
                    )
                    .clicked()
                {
                    self.show_uninstall_modal = true;
                }

                if let Some(msg) = &self.uninstall_status {
                    ui.add_space(8.0);
                    ui.label(RichText::new(msg).color(GOLD_PRIMARY));
                }

                ui.add_space(10.0);
                if ui.button("Hide Window to System Tray Now").clicked() && self.tray.is_some() {
                    self.hidden_in_tray = true;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(RichText::new("About & Ownership").strong().color(GOLD_PRIMARY));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Owner: VAGHELA HANSRAJ SINH  © 2026 | Developed by HL-Hansraj-Labs | All Rights Reserved.")
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.hyperlink_to(
                        RichText::new("Join Discord Community").size(11.5).color(GOLD_PRIMARY),
                        DISCORD_INVITE_URL,
                    );
                    ui.label(RichText::new("•").color(TEXT_MUTED));
                    ui.hyperlink_to(
                        RichText::new("HL-MirrorDeck GitHub Repo").size(11.5).color(GOLD_PRIMARY),
                        GITHUB_REPO_URL,
                    );
                });
            });
        });
    }

    fn render_uninstall_modal(&mut self, ctx: &egui::Context) {
        egui::Window::new("Uninstall HL-MirrorDeck")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(
                Frame::window(&ctx.style())
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.5_f32, CRIMSON))
                    .inner_margin(Margin::same(18.0)),
            )
            .show(ctx, |ui| {
                ui.set_min_width(400.0);
                ui.label(
                    RichText::new("Remove HL-MirrorDeck from this PC?")
                        .size(16.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("This will stop all active Scrcpy streams, shut down our ADB session, and clean up selected items:")
                        .color(TEXT_MUTED),
                );
                ui.add_space(8.0);

                ui.checkbox(
                    &mut self.uninstall_remove_runtime,
                    format!("Remove downloaded Scrcpy & ADB runtime ({})", self.paths.runtime_dir.display()),
                );
                ui.checkbox(
                    &mut self.uninstall_remove_config,
                    format!("Remove settings & gaming profiles ({})", self.paths.config_dir.display()),
                );
                ui.checkbox(
                    &mut self.uninstall_remove_exe,
                    "Also delete HL-MirrorDeck.exe after exit",
                );

                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Confirm & Uninstall").strong().color(Color32::WHITE),
                            )
                            .fill(CRIMSON)
                            .min_size(Vec2::new(165.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.scrcpy_mgr.stop_all();
                        if let Some(adb) = &self.binaries.adb_path {
                            let _ = adb::kill_server(adb);
                        }
                        match launch_self_uninstall(
                            &self.paths,
                            &UninstallOptions {
                                remove_runtime: self.uninstall_remove_runtime,
                                remove_config: self.uninstall_remove_config,
                                remove_executable: self.uninstall_remove_exe,
                            },
                        ) {
                            Ok(()) => {
                                self.allow_quit.store(true, Ordering::Relaxed);
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                            Err(e) => {
                                self.uninstall_status = Some(e);
                                self.show_uninstall_modal = false;
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_uninstall_modal = false;
                    }
                });
            });
    }
}

fn open_external_url(url: &str) {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let op: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
        let target: Vec<u16> = OsStr::new(url).encode_wide().chain(Some(0)).collect();
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

fn extract_win32_hwnd(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = cc.window_handle() {
            if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                return Some(win32.hwnd.get());
            }
        }
    }
    let _ = cc;
    None
}

fn webhook_source_label(src: &WebhookSource) -> &'static str {
    match src {
        WebhookSource::CustomOverride => "Custom Override",
        WebhookSource::BundledFile => "Pre-configured (webhooks.json)",
        WebhookSource::BuiltIn => "Pre-configured (Built-in)",
        WebhookSource::Unconfigured => "Not Configured",
    }
}

fn apply_hl_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_APP;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = BG_APP;
    visuals.faint_bg_color = BG_ELEVATED;
    visuals.selection.bg_fill = Color32::from_rgb(78, 63, 20);
    visuals.selection.stroke = Stroke::new(1.0_f32, GOLD_PRIMARY);
    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 43, 58);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, GOLD_PRIMARY);
    visuals.widgets.active.bg_fill = Color32::from_rgb(52, 44, 18);
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, GOLD_PRIMARY);
    ctx.set_visuals(visuals);
}

fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let bytes = include_bytes!("../assets/logo.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_img = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("hl_logo", color_img, egui::TextureOptions::LINEAR))
}

fn card_frame() -> Frame {
    Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(14.0))
}

fn card_frame_colored(border: Color32) -> Frame {
    Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.2_f32, border))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(12.0))
}

fn banner_card<F: FnOnce()>(ui: &mut egui::Ui, color: Color32, text: &str, _action: Option<(&str, F)>) {
    card_frame_colored(color).show(ui, |ui| {
        ui.label(RichText::new(text).color(color).strong());
    });
}

fn section_header(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).size(20.0).strong().color(TEXT_PRIMARY));
    ui.label(RichText::new(subtitle).size(12.5).color(TEXT_MUTED));
    ui.add_space(12.0);
}

fn status_row(ui: &mut egui::Ui, key: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{key}:")).size(12.0).color(TEXT_MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).size(12.0).strong().color(color));
        });
    });
}

fn pill_badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    Frame::none()
        .fill(Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            28,
        ))
        .stroke(Stroke::new(1.0_f32, color))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(color));
        });
}

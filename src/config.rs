use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Official project repository and community support URLs.
pub const GITHUB_REPO_URL: &str = "https://github.com/hansrajlabsofficial/HL-MirrorDeck";
pub const DISCORD_INVITE_URL: &str = "https://discord.gg/NVFeE5ygF2";

/// Optional build-time pre-configured Discord webhook URLs.
/// Set `HL_DISCORD_FEEDBACK_WEBHOOK` and `HL_DISCORD_ALERTS_WEBHOOK` during release builds
/// (or via GitHub Actions Secrets / an adjacent `webhooks.json`) so shipped binaries have
/// out-of-the-box Discord telemetry without exposing webhook secrets in git.
pub const BUILTIN_FEEDBACK_WEBHOOK: Option<&str> = option_env!("HL_DISCORD_FEEDBACK_WEBHOOK");
pub const BUILTIN_ALERTS_WEBHOOK: Option<&str> = option_env!("HL_DISCORD_ALERTS_WEBHOOK");

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub config_file: PathBuf,
    pub profiles_file: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Self {
        if let Some(proj) = ProjectDirs::from("com", "HansrajLabs", "HL-MirrorDeck") {
            let config_dir = proj.config_dir().to_path_buf();
            let runtime_dir = proj.data_local_dir().join("runtime");
            Self {
                config_file: config_dir.join("config.json"),
                profiles_file: config_dir.join("keymap_profiles.json"),
                config_dir,
                runtime_dir,
            }
        } else {
            let base = PathBuf::from(".");
            Self {
                config_dir: base.join("config"),
                runtime_dir: base.join("runtime"),
                config_file: base.join("config").join("config.json"),
                profiles_file: base.join("config").join("keymap_profiles.json"),
            }
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        fs::create_dir_all(&self.config_dir)?;
        fs::create_dir_all(&self.runtime_dir)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    H265,
    Av1,
}

impl VideoCodec {
    pub fn as_arg(&self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::H265 => "h265",
            Self::Av1 => "av1",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::H264 => "H.264 (Fastest / Low Latency)",
            Self::H265 => "H.265 / HEVC (High Efficiency)",
            Self::Av1 => "AV1 (Modern Devices)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum AudioSource {
    Output,
    Playback,
    Mic,
    MicUnprocessed,
}

impl AudioSource {
    pub fn as_arg(&self) -> &'static str {
        match self {
            Self::Output => "output",
            Self::Playback => "playback",
            Self::Mic => "mic",
            Self::MicUnprocessed => "mic-unprocessed",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Output => "Device Output (System + Apps)",
            Self::Playback => "Playback Capture (Android 13+)",
            Self::Mic => "Device Microphone",
            Self::MicUnprocessed => "Device Mic (Raw/Unprocessed)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum AudioCodec {
    Opus,
    Aac,
    Flac,
    Raw,
}

impl AudioCodec {
    pub fn as_arg(&self) -> &'static str {
        match self {
            Self::Opus => "opus",
            Self::Aac => "aac",
            Self::Flac => "flac",
            Self::Raw => "raw",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Opus => "Opus (Low Latency)",
            Self::Aac => "AAC",
            Self::Flac => "FLAC (Lossless)",
            Self::Raw => "RAW PCM (Zero Encode Delay)",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum CameraFacing {
    Back,
    Front,
    External,
}

impl CameraFacing {
    pub fn as_arg(&self) -> &'static str {
        match self {
            Self::Back => "back",
            Self::Front => "front",
            Self::External => "external",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Back => "Rear / Main Camera",
            Self::Front => "Front / Selfie Camera",
            Self::External => "External USB Camera",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MirrorSettings {
    pub video_bitrate_mbps: u32,
    pub max_size: u32,
    pub max_fps: u32,
    pub video_codec: VideoCodec,
    pub display_buffer_ms: u32,
    pub turn_screen_off: bool,
    pub stay_awake: bool,
    pub show_touches: bool,
    pub always_on_top: bool,
    pub fullscreen: bool,
    pub borderless: bool,
    pub otg_hid_only: bool,
    pub power_off_on_close: bool,
}

impl Default for MirrorSettings {
    fn default() -> Self {
        Self {
            video_bitrate_mbps: 12,
            max_size: 1920,
            max_fps: 90,
            video_codec: VideoCodec::H264,
            display_buffer_ms: 0,
            turn_screen_off: false,
            stay_awake: true,
            show_touches: false,
            always_on_top: false,
            fullscreen: false,
            borderless: false,
            otg_hid_only: false,
            power_off_on_close: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub enabled: bool,
    pub source: AudioSource,
    pub codec: AudioCodec,
    pub bitrate_kbps: u32,
    pub buffer_ms: u32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            source: AudioSource::Output,
            codec: AudioCodec::Opus,
            bitrate_kbps: 128,
            buffer_ms: 50,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraSettings {
    pub facing: CameraFacing,
    pub resolution: String,
    pub fps: u32,
    pub high_speed: bool,
    pub with_audio: bool,
    pub orientation_lock: String,
}

impl Default for CameraSettings {
    fn default() -> Self {
        Self {
            facing: CameraFacing::Back,
            resolution: "1920x1080".to_string(),
            fps: 60,
            high_speed: false,
            with_audio: true,
            orientation_lock: "Auto".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscordSettings {
    pub feedback_webhook_override: String,
    pub alerts_webhook_override: String,
    pub auto_device_alerts: bool,
    pub auto_stream_logs: bool,
    pub include_system_diagnostics: bool,
    pub default_reporter_name: String,
}

impl Default for DiscordSettings {
    fn default() -> Self {
        Self {
            feedback_webhook_override: String::new(),
            alerts_webhook_override: String::new(),
            auto_device_alerts: true,
            auto_stream_logs: true,
            include_system_diagnostics: true,
            default_reporter_name: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeSettings {
    pub auto_check_updates: bool,
    pub auto_install_updates: bool,
    pub auto_check_app_updates: bool,
    pub auto_install_app_updates: bool,
    pub installed_scrcpy_version: String,
    pub installed_adb_version: String,
    pub last_checked_iso: String,
}

impl Default for RuntimeSettings {
    fn default() -> Self {
        Self {
            auto_check_updates: true,
            auto_install_updates: false,
            auto_check_app_updates: true,
            auto_install_app_updates: false,
            installed_scrcpy_version: String::new(),
            installed_adb_version: String::new(),
            last_checked_iso: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TraySettings {
    pub minimize_to_tray: bool,
    pub close_to_tray: bool,
    pub start_minimized: bool,
}

impl Default for TraySettings {
    fn default() -> Self {
        Self {
            minimize_to_tray: true,
            close_to_tray: false,
            start_minimized: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    pub enabled: bool,
    pub only_when_armed: bool,
    pub auto_hide_portrait: bool,
    pub opacity: f32,
    pub show_labels: bool,
    pub highlight_active: bool,
    pub only_when_focused: bool,
    pub show_hud_banner: bool,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            only_when_armed: true,
            auto_hide_portrait: true,
            opacity: 0.80,
            show_labels: true,
            highlight_active: true,
            only_when_focused: false,
            show_hud_banner: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct BundledWebhooks {
    #[serde(default)]
    feedback_webhook: String,
    #[serde(default)]
    alerts_webhook: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub mirror: MirrorSettings,
    pub audio: AudioSettings,
    pub camera: CameraSettings,
    pub discord: DiscordSettings,
    pub runtime: RuntimeSettings,
    pub tray: TraySettings,
    pub overlay: OverlaySettings,
    pub active_keymap_profile: String,
    pub first_launch_links_opened: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mirror: MirrorSettings::default(),
            audio: AudioSettings::default(),
            camera: CameraSettings::default(),
            discord: DiscordSettings::default(),
            runtime: RuntimeSettings::default(),
            tray: TraySettings::default(),
            overlay: OverlaySettings::default(),
            active_keymap_profile: "FPS / Battle Royale".to_string(),
            first_launch_links_opened: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebhookSource {
    CustomOverride,
    BundledFile,
    BuiltIn,
    Unconfigured,
}

impl AppConfig {
    pub fn load(paths: &AppPaths) -> Self {
        let _ = paths.ensure_dirs();
        if let Ok(raw) = fs::read_to_string(&paths.config_file) {
            if let Ok(cfg) = serde_json::from_str::<AppConfig>(&raw) {
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self, paths: &AppPaths) -> std::io::Result<()> {
        paths.ensure_dirs()?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(&paths.config_file, json)
    }

    fn load_bundled_webhooks() -> Option<BundledWebhooks> {
        let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
        let candidate = exe_dir.join("webhooks.json");
        let raw = fs::read_to_string(candidate).ok()?;
        serde_json::from_str::<BundledWebhooks>(&raw).ok()
    }

    pub fn resolve_feedback_webhook(&self) -> (Option<String>, WebhookSource) {
        let custom = self.discord.feedback_webhook_override.trim();
        if !custom.is_empty() {
            return (Some(custom.to_string()), WebhookSource::CustomOverride);
        }
        if let Some(bundled) = Self::load_bundled_webhooks() {
            let u = bundled.feedback_webhook.trim();
            if !u.is_empty() {
                return (Some(u.to_string()), WebhookSource::BundledFile);
            }
        }
        if let Some(builtin) = BUILTIN_FEEDBACK_WEBHOOK {
            let u = builtin.trim();
            if !u.is_empty() {
                return (Some(u.to_string()), WebhookSource::BuiltIn);
            }
        }
        (None, WebhookSource::Unconfigured)
    }

    pub fn resolve_alerts_webhook(&self) -> (Option<String>, WebhookSource) {
        let custom = self.discord.alerts_webhook_override.trim();
        if !custom.is_empty() {
            return (Some(custom.to_string()), WebhookSource::CustomOverride);
        }
        if let Some(bundled) = Self::load_bundled_webhooks() {
            let u = bundled.alerts_webhook.trim();
            if !u.is_empty() {
                return (Some(u.to_string()), WebhookSource::BundledFile);
            }
        }
        if let Some(builtin) = BUILTIN_ALERTS_WEBHOOK {
            let u = builtin.trim();
            if !u.is_empty() {
                return (Some(u.to_string()), WebhookSource::BuiltIn);
            }
        }
        (None, WebhookSource::Unconfigured)
    }

    /// Marks first launch complete and returns true only on the initial launch.
    pub fn consume_first_launch_welcome(&mut self, is_uninstall_mode: bool) -> bool {
        if is_uninstall_mode || self.first_launch_links_opened {
            return false;
        }
        self.first_launch_links_opened = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::is_valid_discord_webhook_url;

    #[test]
    fn first_launch_welcome_fires_only_once_and_skips_uninstall() {
        let mut cfg = AppConfig::default();
        assert!(!cfg.consume_first_launch_welcome(true));
        assert!(!cfg.first_launch_links_opened);

        assert!(cfg.consume_first_launch_welcome(false));
        assert!(cfg.first_launch_links_opened);

        assert!(!cfg.consume_first_launch_welcome(false));
    }

    #[test]
    fn custom_webhook_takes_precedence() {
        let mut cfg = AppConfig::default();
        cfg.discord.feedback_webhook_override =
            "https://discord.com/api/webhooks/123/abc".to_string();
        let (url, src) = cfg.resolve_feedback_webhook();
        assert_eq!(
            url.as_deref(),
            Some("https://discord.com/api/webhooks/123/abc")
        );
        assert_eq!(src, WebhookSource::CustomOverride);
    }

    #[test]
    fn supports_ptb_and_canary_discord_webhooks() {
        assert!(is_valid_discord_webhook_url(
            "https://ptb.discord.com/api/webhooks/123456/testtoken"
        ));
        assert!(is_valid_discord_webhook_url(
            "https://canary.discord.com/api/webhooks/123456/testtoken"
        ));
        assert!(!is_valid_discord_webhook_url("https://example.com/hook"));
    }
}


use crate::config::AppPaths;
use crate::runtime::{hidden_command, is_newer_version};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

const APP_RELEASES_API: &str =
    "https://api.github.com/repos/hansrajlabsofficial/HL-MirrorDeck/releases/latest";

#[derive(Debug, Clone)]
pub struct AppReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub download_url: String,
    pub asset_name: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub enum AppUpdateEvent {
    CheckComplete(Result<AppReleaseInfo, String>),
    Progress { stage: String, fraction: f32 },
    ReadyToApply(Result<PathBuf, String>),
}

#[derive(Debug, Deserialize)]
struct GithubAppRelease {
    tag_name: String,
    assets: Vec<GithubAppAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAppAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

pub fn current_app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn is_app_update_available(remote_version: &str) -> bool {
    is_newer_version(current_app_version(), remote_version)
}

pub fn fetch_latest_app_release() -> Result<AppReleaseInfo, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("HL-MirrorDeck/1.0")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(APP_RELEASES_API)
        .send()
        .map_err(|e| format!("Network request failed (offline?): {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API returned status {}", resp.status()));
    }

    let release: GithubAppRelease = resp
        .json()
        .map_err(|e| format!("Failed parsing release JSON: {e}"))?;

    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
        .ok_or_else(|| "No Windows .exe asset found in latest HL-MirrorDeck release".to_string())?;

    let version = release.tag_name.trim_start_matches('v').to_string();
    Ok(AppReleaseInfo {
        tag_name: release.tag_name,
        version,
        download_url: asset.browser_download_url,
        asset_name: asset.name,
        size_bytes: asset.size,
    })
}

pub fn download_app_update(
    paths: &AppPaths,
    release: &AppReleaseInfo,
    tx: &Sender<AppUpdateEvent>,
) -> Result<PathBuf, String> {
    let update_dir = paths
        .runtime_dir
        .parent()
        .unwrap_or(&paths.runtime_dir)
        .join("updates");
    fs::create_dir_all(&update_dir)
        .map_err(|e| format!("Failed creating updates folder: {e}"))?;

    let _ = tx.send(AppUpdateEvent::Progress {
        stage: format!("Downloading HL-MirrorDeck {}...", release.tag_name),
        fraction: 0.05,
    });

    let client = reqwest::blocking::Client::builder()
        .user_agent("HL-MirrorDeck/1.0")
        .timeout(std::time::Duration::from_secs(180))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut resp = client
        .get(&release.download_url)
        .send()
        .map_err(|e| format!("Download failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Download returned HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(release.size_bytes.max(1));
    let staged_exe = update_dir.join("HL-MirrorDeck-update.exe");
    {
        let mut out =
            File::create(&staged_exe).map_err(|e| format!("Failed creating temp exe: {e}"))?;
        let mut buf = [0u8; 32 * 1024];
        let mut downloaded: u64 = 0;
        loop {
            let n = resp
                .read(&mut buf)
                .map_err(|e| format!("Download stream error: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])
                .map_err(|e| format!("Failed writing update binary: {e}"))?;
            downloaded += n as u64;
            let frac = 0.05 + 0.90 * ((downloaded as f32) / (total as f32)).min(1.0);
            let _ = tx.send(AppUpdateEvent::Progress {
                stage: format!(
                    "Downloading {} ({:.1} / {:.1} MB)...",
                    release.asset_name,
                    downloaded as f64 / 1_048_576.0,
                    total as f64 / 1_048_576.0
                ),
                fraction: frac,
            });
        }
    }

    if !verify_pe_header(&staged_exe) {
        let _ = fs::remove_file(&staged_exe);
        return Err("Downloaded file is not a valid Windows executable.".to_string());
    }

    let _ = tx.send(AppUpdateEvent::Progress {
        stage: "Update verified. Applying & restarting...".to_string(),
        fraction: 0.98,
    });

    Ok(staged_exe)
}

fn verify_pe_header(path: &PathBuf) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    f.read_exact(&mut magic).is_ok() && &magic == b"MZ"
}

/// Spawns a detached PowerShell script that waits for this process to exit,
/// replaces the running executable with `staged_exe`, and relaunches HL-MirrorDeck.exe.
pub fn apply_staged_update_and_restart(staged_exe: &PathBuf) -> Result<(), String> {
    #[cfg(windows)]
    {
        let current_exe = std::env::current_exe()
            .map_err(|e| format!("Cannot resolve current executable path: {e}"))?;
        let pid = std::process::id();
        let script = std::env::temp_dir().join(format!("hl_mirrordeck_selfupdate_{pid}.ps1"));

        let src_esc = staged_exe.to_string_lossy().replace('\'', "''");
        let dst_esc = current_exe.to_string_lossy().replace('\'', "''");

        let lines = [
            format!("$targetPid = {pid}"),
            "for ($i = 0; $i -lt 50; $i++) {".to_string(),
            "  if (-not (Get-Process -Id $targetPid -ErrorAction SilentlyContinue)) { break }".to_string(),
            "  Start-Sleep -Milliseconds 150".to_string(),
            "}".to_string(),
            "Start-Sleep -Milliseconds 250".to_string(),
            "for ($attempt = 0; $attempt -lt 10; $attempt++) {".to_string(),
            "  try {".to_string(),
            format!("    Move-Item -LiteralPath '{src_esc}' -Destination '{dst_esc}' -Force"),
            "    break".to_string(),
            "  } catch {".to_string(),
            "    Start-Sleep -Milliseconds 300".to_string(),
            "  }".to_string(),
            "}".to_string(),
            format!("Start-Process -FilePath '{dst_esc}'"),
            "Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue".to_string(),
        ];

        fs::write(&script, lines.join("\r\n"))
            .map_err(|e| format!("Failed creating self-update script: {e}"))?;

        hidden_command("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
                &script.to_string_lossy(),
            ])
            .spawn()
            .map_err(|e| format!("Failed launching self-updater: {e}"))?;

        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = staged_exe;
        Err("Self-update restart is currently implemented for Windows.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_update_version_check_compares_semver() {
        assert!(!is_app_update_available(current_app_version()));
        assert!(is_app_update_available("99.0.0"));
        assert!(!is_app_update_available("0.0.1"));
    }
}

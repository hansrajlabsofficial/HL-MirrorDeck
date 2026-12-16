use crate::config::AppPaths;
use serde::Deserialize;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Creates a `Command` configured not to pop up a console window on Windows.
pub fn hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeBinaries {
    pub adb_path: Option<PathBuf>,
    pub scrcpy_path: Option<PathBuf>,
    pub scrcpy_version: String,
    pub adb_version: String,
    pub source_label: String,
}

impl RuntimeBinaries {
    pub fn is_ready(&self) -> bool {
        self.adb_path.is_some() && self.scrcpy_path.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub download_url: String,
    pub asset_name: String,
    pub size_bytes: u64,
    pub published_at: String,
}

#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    CheckComplete(Result<ReleaseInfo, String>),
    Progress { stage: String, fraction: f32 },
    InstallComplete(Result<RuntimeBinaries, String>),
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    published_at: Option<String>,
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

/// Discovers `adb.exe` and `scrcpy.exe` locally (no internet required).
/// Search order:
/// 1. `%LOCALAPPDATA%\HL-MirrorDeck\runtime\`
/// 2. `<exe_dir>\runtime\`
/// 3. `<exe_dir>\`
/// 4. System `PATH`
pub fn discover_binaries(paths: &AppPaths) -> RuntimeBinaries {
    let mut candidates: Vec<(PathBuf, &str)> = Vec::new();
    candidates.push((paths.runtime_dir.clone(), "Managed Runtime"));

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push((dir.join("runtime"), "Bundled Runtime"));
            candidates.push((dir.to_path_buf(), "Portable App Dir"));
        }
    }

    let adb_name = if cfg!(windows) { "adb.exe" } else { "adb" };
    let scrcpy_name = if cfg!(windows) { "scrcpy.exe" } else { "scrcpy" };

    let mut adb_path = None;
    let mut scrcpy_path = None;
    let mut source_label = String::from("Not Installed");

    for (dir, label) in &candidates {
        let a = dir.join(adb_name);
        let s = dir.join(scrcpy_name);
        if adb_path.is_none() && a.is_file() {
            adb_path = Some(a);
            source_label = (*label).to_string();
        }
        if scrcpy_path.is_none() && s.is_file() {
            scrcpy_path = Some(s);
            if source_label == "Not Installed" {
                source_label = (*label).to_string();
            }
        }
        // Check nested scrcpy-win64-* directory if extracted nested
        if (adb_path.is_none() || scrcpy_path.is_none()) && dir.is_dir() {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let sub = entry.path();
                    if sub.is_dir() {
                        let sa = sub.join(adb_name);
                        let ss = sub.join(scrcpy_name);
                        if adb_path.is_none() && sa.is_file() {
                            adb_path = Some(sa);
                            source_label = (*label).to_string();
                        }
                        if scrcpy_path.is_none() && ss.is_file() {
                            scrcpy_path = Some(ss);
                            if source_label == "Not Installed" {
                                source_label = (*label).to_string();
                            }
                        }
                    }
                }
            }
        }
    }

    if adb_path.is_none() {
        if let Some(p) = find_on_path(adb_name) {
            adb_path = Some(p);
            if source_label == "Not Installed" {
                source_label = "System PATH".to_string();
            }
        }
    }
    if scrcpy_path.is_none() {
        if let Some(p) = find_on_path(scrcpy_name) {
            scrcpy_path = Some(p);
            if source_label == "Not Installed" {
                source_label = "System PATH".to_string();
            }
        }
    }

    let scrcpy_version = scrcpy_path
        .as_deref()
        .map(query_scrcpy_version)
        .unwrap_or_default();
    let adb_version = adb_path
        .as_deref()
        .map(query_adb_version)
        .unwrap_or_default();

    RuntimeBinaries {
        adb_path,
        scrcpy_path,
        scrcpy_version,
        adb_version,
        source_label,
    }
}

fn find_on_path(binary_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn query_scrcpy_version(scrcpy_path: &Path) -> String {
    let output = hidden_command(scrcpy_path).arg("--version").output();
    match output {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("scrcpy ") {
                    return rest.split_whitespace().next().unwrap_or(rest).to_string();
                }
            }
            text.lines().next().unwrap_or("Unknown").trim().to_string()
        }
        Err(_) => "Unknown".to_string(),
    }
}

pub fn query_adb_version(adb_path: &Path) -> String {
    let output = hidden_command(adb_path).arg("version").output();
    match output {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("Android Debug Bridge version ") {
                    return rest.trim().to_string();
                }
            }
            text.lines().next().unwrap_or("Unknown").trim().to_string()
        }
        Err(_) => "Unknown".to_string(),
    }
}

/// Checks if `remote_version` is newer than `local_version` (numeric semver comparison).
pub fn is_newer_version(local_version: &str, remote_version: &str) -> bool {
    let parse = |s: &str| -> Vec<u32> {
        s.trim()
            .trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<u32>().ok())
            .collect()
    };
    let l = parse(local_version);
    let r = parse(remote_version);
    if l.is_empty() {
        return !r.is_empty();
    }
    for i in 0..l.len().max(r.len()) {
        let lv = *l.get(i).unwrap_or(&0);
        let rv = *r.get(i).unwrap_or(&0);
        if rv > lv {
            return true;
        }
        if rv < lv {
            return false;
        }
    }
    false
}

/// Fetches the latest official Scrcpy release metadata (which bundles ADB + Scrcpy for Windows x64).
pub fn fetch_latest_release() -> Result<ReleaseInfo, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("HL-MirrorDeck/1.0")
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get("https://api.github.com/repos/Genymobile/scrcpy/releases/latest")
        .send()
        .map_err(|e| format!("Network request failed (offline?): {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API returned status {}", resp.status()));
    }

    let release: GithubRelease = resp
        .json()
        .map_err(|e| format!("Failed to parse GitHub release JSON: {e}"))?;

    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name.starts_with("scrcpy-win64-") && a.name.ends_with(".zip"))
        .ok_or_else(|| "No scrcpy-win64-*.zip asset found in latest release".to_string())?;

    let version = release.tag_name.trim_start_matches('v').to_string();
    Ok(ReleaseInfo {
        tag_name: release.tag_name,
        version,
        download_url: asset.browser_download_url,
        asset_name: asset.name,
        size_bytes: asset.size,
        published_at: release.published_at.unwrap_or_default(),
    })
}

/// Downloads and installs Scrcpy + ADB into `paths.runtime_dir` with progress reporting.
pub fn download_and_install_release(
    paths: &AppPaths,
    release: &ReleaseInfo,
    existing_adb: Option<&Path>,
    tx: &Sender<RuntimeEvent>,
) -> Result<RuntimeBinaries, String> {
    paths
        .ensure_dirs()
        .map_err(|e| format!("Failed to create runtime directory: {e}"))?;

    let _ = tx.send(RuntimeEvent::Progress {
        stage: format!("Downloading {}...", release.asset_name),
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
    let zip_path = paths.runtime_dir.join(&release.asset_name);
    {
        let mut out =
            File::create(&zip_path).map_err(|e| format!("Failed to create temp zip: {e}"))?;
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
                .map_err(|e| format!("Failed writing archive: {e}"))?;
            downloaded += n as u64;
            let frac = 0.05 + 0.70 * ((downloaded as f32) / (total as f32)).min(1.0);
            let _ = tx.send(RuntimeEvent::Progress {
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

    let _ = tx.send(RuntimeEvent::Progress {
        stage: "Stopping active ADB server before updating binaries...".to_string(),
        fraction: 0.80,
    });
    stop_adb_for_update(existing_adb, &paths.runtime_dir);

    let _ = tx.send(RuntimeEvent::Progress {
        stage: "Extracting Scrcpy & ADB binaries...".to_string(),
        fraction: 0.85,
    });

    extract_runtime_zip(&zip_path, &paths.runtime_dir)?;
    let _ = fs::remove_file(&zip_path);

    let _ = tx.send(RuntimeEvent::Progress {
        stage: "Verifying installed runtime...".to_string(),
        fraction: 0.96,
    });

    let binaries = discover_binaries(paths);
    if !binaries.is_ready() {
        return Err("Extraction succeeded, but adb.exe or scrcpy.exe was not found".to_string());
    }
    Ok(binaries)
}

/// Imports a local Scrcpy/ADB zip archive completely offline.
pub fn install_from_local_zip(
    paths: &AppPaths,
    zip_file: &Path,
    existing_adb: Option<&Path>,
) -> Result<RuntimeBinaries, String> {
    paths
        .ensure_dirs()
        .map_err(|e| format!("Failed to create runtime directory: {e}"))?;
    stop_adb_for_update(existing_adb, &paths.runtime_dir);
    extract_runtime_zip(zip_file, &paths.runtime_dir)?;
    let binaries = discover_binaries(paths);
    if !binaries.is_ready() {
        return Err("Archive did not contain both adb.exe and scrcpy.exe".to_string());
    }
    Ok(binaries)
}

fn stop_adb_for_update(existing_adb: Option<&Path>, runtime_dir: &Path) {
    if let Some(adb) = existing_adb {
        let _ = hidden_command(adb).arg("kill-server").output();
    }
    let local_adb = runtime_dir.join("adb.exe");
    if local_adb.is_file() {
        let _ = hidden_command(&local_adb).arg("kill-server").output();
    }
    #[cfg(windows)]
    {
        std::thread::sleep(std::time::Duration::from_millis(300));
        // Terminate any lingering adb.exe / scrcpy.exe processes locking AdbWinUsbApi.dll
        let _ = hidden_command("taskkill")
            .args(["/F", "/T", "/IM", "adb.exe", "/IM", "scrcpy.exe"])
            .output();
        std::thread::sleep(std::time::Duration::from_millis(450));
    }
}

fn extract_runtime_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = File::open(zip_path).map_err(|e| format!("Cannot open zip archive: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;

    let staging_dir = dest_dir
        .parent()
        .unwrap_or(dest_dir)
        .join("runtime_staging");
    let _ = fs::remove_dir_all(&staging_dir);
    fs::create_dir_all(&staging_dir)
        .map_err(|e| format!("Failed creating staging directory: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Zip read error: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        // Flatten top-level `scrcpy-win64-vX.Y.Z/` folder directly into `runtime/`
        let enclosed = match entry.enclosed_name() {
            Some(p) => p.to_path_buf(),
            None => continue,
        };
        let mut components = enclosed.components();
        let first = components.next();
        let rel_path: PathBuf = match first {
            Some(std::path::Component::Normal(_)) if enclosed.components().count() > 1 => {
                components.collect()
            }
            _ => enclosed.clone(),
        };
        if rel_path.as_os_str().is_empty() {
            continue;
        }
        let staged_file = staging_dir.join(&rel_path);
        if let Some(parent) = staged_file.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
        }
        let mut outfile = File::create(&staged_file)
            .map_err(|e| format!("Failed writing {}: {e}", staged_file.display()))?;
        io::copy(&mut entry, &mut outfile)
            .map_err(|e| format!("Failed extracting {}: {e}", staged_file.display()))?;
    }

    let copy_res = copy_dir_with_retry(&staging_dir, dest_dir);
    let _ = fs::remove_dir_all(&staging_dir);
    copy_res
}

fn copy_dir_with_retry(src_dir: &Path, dst_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dst_dir)
        .map_err(|e| format!("Failed creating {}: {e}", dst_dir.display()))?;

    let entries = fs::read_dir(src_dir)
        .map_err(|e| format!("Failed reading staging dir {}: {e}", src_dir.display()))?;

    for entry in entries.flatten() {
        let src_path = entry.path();
        let dst_path = dst_dir.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_with_retry(&src_path, &dst_path)?;
        } else {
            install_file_with_retry(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn install_file_with_retry(src: &Path, dst: &Path) -> Result<(), String> {
    let mut last_err = None;
    for attempt in 0..5 {
        match fs::copy(src, dst) {
            Ok(_) => return Ok(()),
            Err(e) => {
                // If an existing DLL is identical and locked by an external process, keep it safely
                if dst
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("dll"))
                    .unwrap_or(false)
                    && files_identical(src, dst)
                {
                    return Ok(());
                }
                last_err = Some(e);
                #[cfg(windows)]
                {
                    if attempt == 0 {
                        let _ = hidden_command("taskkill")
                            .args(["/F", "/T", "/IM", "adb.exe", "/IM", "scrcpy.exe"])
                            .output();
                    }
                    // On Windows, locked DLLs/EXEs can still be renamed aside before writing the new file.
                    if dst.exists() {
                        let backup = PathBuf::from(format!("{}.old", dst.display()));
                        let _ = fs::remove_file(&backup);
                        if fs::rename(dst, &backup).is_ok() {
                            if fs::copy(src, dst).is_ok() {
                                let _ = fs::remove_file(&backup);
                                return Ok(());
                            }
                        }
                    }
                }
                let _ = attempt;
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
    }
    Err(format!(
        "Failed writing {}: {}",
        dst.display(),
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown error".to_string())
    ))
}

fn files_identical(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    if ma.len() != mb.len() {
        return false;
    }
    match (fs::read(a), fs::read(b)) {
        (Ok(ba), Ok(bb)) => ba == bb,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::is_newer_version;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("2.7", "3.1"));
        assert!(is_newer_version("v3.0.1", "v3.1.0"));
        assert!(!is_newer_version("3.1", "3.1.0"));
        assert!(!is_newer_version("3.2", "3.1.9"));
        assert!(is_newer_version("", "3.1"));
    }
}


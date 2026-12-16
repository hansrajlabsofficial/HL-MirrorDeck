use crate::config::AppPaths;
use crate::runtime::hidden_command;
use std::fs;
use std::path::PathBuf;

#[cfg(windows)]
use winreg::enums::*;
#[cfg(windows)]
use winreg::RegKey;

const UNINSTALL_REG_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\HL-MirrorDeck";

pub fn is_registered_in_windows() -> bool {
    #[cfg(windows)]
    {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        hkcu.open_subkey(UNINSTALL_REG_SUBKEY).is_ok()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn register_windows_integration() -> Result<String, String> {
    #[cfg(windows)]
    {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("Cannot resolve current executable path: {e}"))?;
        let exe_str = exe_path.to_string_lossy().to_string();

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let (key, _) = hkcu
            .create_subkey(UNINSTALL_REG_SUBKEY)
            .map_err(|e| format!("Failed creating Windows Uninstall key: {e}"))?;

        let _ = key.set_value("DisplayName", &"HL-MirrorDeck");
        let _ = key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"));
        let _ = key.set_value("Publisher", &"HL-Hansraj-Labs");
        let _ = key.set_value("DisplayIcon", &exe_str);
        let _ = key.set_value("URLInfoAbout", &"https://github.com/hansrajlabsofficial/HL-MirrorDeck");
        let _ = key.set_value("UninstallString", &format!("\"{exe_str}\" --uninstall"));
        let _ = key.set_value("NoModify", &1u32);
        let _ = key.set_value("NoRepair", &1u32);

        // Create Start Menu shortcut via PowerShell WScript.Shell
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let start_menu_lnk = PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("HL-MirrorDeck.lnk");

            let escaped_lnk = start_menu_lnk.to_string_lossy().replace('\'', "''");
            let escaped_exe = exe_str.replace('\'', "''");
            let escaped_dir = exe_path
                .parent()
                .map(|p| p.to_string_lossy().replace('\'', "''"))
                .unwrap_or_default();

            let ps = format!(
                "$ws = New-Object -ComObject WScript.Shell; \
                 $s = $ws.CreateShortcut('{escaped_lnk}'); \
                 $s.TargetPath = '{escaped_exe}'; \
                 $s.WorkingDirectory = '{escaped_dir}'; \
                 $s.Description = 'HL-MirrorDeck - Rust Scrcpy & ADB Controller'; \
                 $s.Save()"
            );
            let _ = hidden_command("powershell")
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])
                .output();
        }

        Ok("Registered HL-MirrorDeck in Windows Installed Apps & Start Menu.".to_string())
    }
    #[cfg(not(windows))]
    {
        Err("Windows integration is only available on Windows.".to_string())
    }
}

pub fn remove_windows_integration() {
    #[cfg(windows)]
    {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let _ = hkcu.delete_subkey_all(UNINSTALL_REG_SUBKEY);

        if let Some(appdata) = std::env::var_os("APPDATA") {
            let lnk = PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("HL-MirrorDeck.lnk");
            let _ = fs::remove_file(lnk);
        }
        if let Some(userprofile) = std::env::var_os("USERPROFILE") {
            let desktop_lnk = PathBuf::from(userprofile)
                .join("Desktop")
                .join("HL-MirrorDeck.lnk");
            let _ = fs::remove_file(desktop_lnk);
        }
    }
}

pub struct UninstallOptions {
    pub remove_runtime: bool,
    pub remove_config: bool,
    pub remove_executable: bool,
}

/// Performs a clean uninstall:
/// 1. Removes Windows Uninstall registry entry & Start Menu/Desktop shortcuts.
/// 2. Spawns a detached PowerShell cleanup script that waits for this process to exit,
///    then removes selected runtime/config directories and optionally the executable.
pub fn launch_self_uninstall(paths: &AppPaths, opts: &UninstallOptions) -> Result<(), String> {
    remove_windows_integration();

    #[cfg(windows)]
    {
        let pid = std::process::id();
        let temp_script = std::env::temp_dir().join(format!("hl_mirrordeck_uninstall_{pid}.ps1"));
        let mut lines = vec![
            format!("$targetPid = {pid}"),
            "for ($i = 0; $i -lt 30; $i++) {".to_string(),
            "  if (-not (Get-Process -Id $targetPid -ErrorAction SilentlyContinue)) { break }".to_string(),
            "  Start-Sleep -Milliseconds 200".to_string(),
            "}".to_string(),
            "Start-Sleep -Milliseconds 300".to_string(),
        ];

        if opts.remove_runtime {
            if let Some(local_root) = paths.runtime_dir.parent() {
                let p = local_root.to_string_lossy().replace('\'', "''");
                lines.push(format!("Remove-Item -LiteralPath '{p}' -Recurse -Force -ErrorAction SilentlyContinue"));
            }
        }
        if opts.remove_config {
            let p = paths.config_dir.to_string_lossy().replace('\'', "''");
            lines.push(format!("Remove-Item -LiteralPath '{p}' -Recurse -Force -ErrorAction SilentlyContinue"));
        }
        if opts.remove_executable {
            if let Ok(exe) = std::env::current_exe() {
                let p = exe.to_string_lossy().replace('\'', "''");
                lines.push(format!("Remove-Item -LiteralPath '{p}' -Force -ErrorAction SilentlyContinue"));
            }
        }
        lines.push("Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue".to_string());

        fs::write(&temp_script, lines.join("\r\n"))
            .map_err(|e| format!("Failed creating cleanup script: {e}"))?;

        hidden_command("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
                &temp_script.to_string_lossy(),
            ])
            .spawn()
            .map_err(|e| format!("Failed starting cleanup process: {e}"))?;

        Ok(())
    }
    #[cfg(not(windows))]
    {
        if opts.remove_runtime {
            if let Some(p) = paths.runtime_dir.parent() {
                let _ = fs::remove_dir_all(p);
            }
        }
        if opts.remove_config {
            let _ = fs::remove_dir_all(&paths.config_dir);
        }
        Ok(())
    }
}

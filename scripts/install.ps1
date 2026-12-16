# HL-MirrorDeck Installer (Windows)
# Installs the release binary into %LOCALAPPDATA%\Programs\HL-MirrorDeck and registers Start Menu + Uninstall entry.

$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\HL-MirrorDeck"
$ExeSource = Join-Path $PSScriptRoot "..\target\release\hl-mirrordeck.exe"

if (-not (Test-Path $ExeSource)) {
    Write-Host "Building release binary first..." -ForegroundColor Yellow
    Push-Location (Join-Path $PSScriptRoot "..")
    cargo build --release
    Pop-Location
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$ExeDest = Join-Path $InstallDir "HL-MirrorDeck.exe"
Copy-Item -Path $ExeSource -Destination $ExeDest -Force

$WebhooksSource = Join-Path $PSScriptRoot "..\webhooks.json"
if (Test-Path $WebhooksSource) {
    Copy-Item -Path $WebhooksSource -Destination (Join-Path $InstallDir "webhooks.json") -Force
}

# Register in Windows Installed Apps (HKCU)
$RegPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\HL-MirrorDeck"
New-Item -Path $RegPath -Force | Out-Null
Set-ItemProperty -Path $RegPath -Name "DisplayName" -Value "HL-MirrorDeck"
Set-ItemProperty -Path $RegPath -Name "DisplayVersion" -Value "1.0.3"
Set-ItemProperty -Path $RegPath -Name "Publisher" -Value "HL-Hansraj-Labs"
Set-ItemProperty -Path $RegPath -Name "DisplayIcon" -Value $ExeDest
Set-ItemProperty -Path $RegPath -Name "UninstallString" -Value "`"$ExeDest`" --uninstall"
Set-ItemProperty -Path $RegPath -Name "NoModify" -Value 1 -Type DWord
Set-ItemProperty -Path $RegPath -Name "NoRepair" -Value 1 -Type DWord

# Create Start Menu Shortcut
$StartMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\HL-MirrorDeck.lnk"
$Wsh = New-Object -ComObject WScript.Shell
$Shortcut = $Wsh.CreateShortcut($StartMenu)
$Shortcut.TargetPath = $ExeDest
$Shortcut.WorkingDirectory = $InstallDir
$Shortcut.Description = "HL-MirrorDeck - Rust Scrcpy & ADB Controller"
$Shortcut.Save()

Write-Host "HL-MirrorDeck installed cleanly to $InstallDir" -ForegroundColor Green

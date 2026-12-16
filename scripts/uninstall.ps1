# HL-MirrorDeck Standalone Uninstaller (Windows)

$ErrorActionPreference = "SilentlyContinue"

Write-Host "Stopping HL-MirrorDeck, Scrcpy, and ADB processes..." -ForegroundColor Yellow
Get-Process -Name "hl-mirrordeck", "HL-MirrorDeck", "scrcpy" | Stop-Process -Force

$LocalRuntime = Join-Path $env:LOCALAPPDATA "HansrajLabs\HL-MirrorDeck"
$LocalAdb = Join-Path $LocalRuntime "runtime\adb.exe"
if (Test-Path $LocalAdb) {
    & $LocalAdb kill-server | Out-Null
    Start-Sleep -Milliseconds 300
}
Get-Process -Name "adb" | Stop-Process -Force

# Remove Windows Uninstall Entry & Shortcuts
Remove-Item -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\HL-MirrorDeck" -Recurse -Force
Remove-Item -Path (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\HL-MirrorDeck.lnk") -Force
Remove-Item -Path (Join-Path $env:USERPROFILE "Desktop\HL-MirrorDeck.lnk") -Force

# Remove App Directories
Remove-Item -Path (Join-Path $env:LOCALAPPDATA "Programs\HL-MirrorDeck") -Recurse -Force
Remove-Item -Path (Join-Path $env:LOCALAPPDATA "HansrajLabs\HL-MirrorDeck") -Recurse -Force
Remove-Item -Path (Join-Path $env:APPDATA "HansrajLabs\HL-MirrorDeck") -Recurse -Force

Write-Host "HL-MirrorDeck has been completely uninstalled." -ForegroundColor Green

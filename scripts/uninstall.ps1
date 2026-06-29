#!/usr/bin/env pwsh
# AIRunning v0.6 — Windows 卸载脚本

[CmdletBinding()]
param(
    [string]$InstallDir = "$env:LOCALAPPDATA\AIRunning",
    [switch]$Purge  # 删模型与日志
)

$ErrorActionPreference = "Stop"

function Write-Info($msg) { Write-Host "[air-uninstall] $msg" -ForegroundColor Cyan }
function Write-Warn($msg) { Write-Host "[air-uninstall] $msg" -ForegroundColor Yellow }

if (-not (Test-Path $InstallDir)) {
    Write-Warn "AIRunning not installed at $InstallDir"
    exit 0
}

Write-Info "Stopping AIRunning processes…"
Get-Process airunning-core -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process airunning-tauri -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process airunning-desktop -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue

# 移除 PATH
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath -like "*$InstallDir\bin*") {
    Write-Info "Removing $InstallDir\bin from user PATH…"
    $newPath = ($userPath -split ';' | Where-Object { $_ -ne "$InstallDir\bin" }) -join ';'
    [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
}

if ($Purge) {
    Write-Info "Purging $InstallDir (including models & logs)…"
    Remove-Item -Recurse -Force $InstallDir
} else {
    Write-Info "Keeping $InstallDir (use -Purge to remove everything)"
    Write-Info "Removing binaries only…"
    Remove-Item "$InstallDir\bin\*.exe" -ErrorAction SilentlyContinue
}

Write-Info "Done."

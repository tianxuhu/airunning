#!/usr/bin/env pwsh
# AIRunning v0.6 — Windows 安装脚本
#
# 用法：
#   iwr -useb https://airunning.app/install.ps1 | iex
#   .\install.ps1                    # 默认安装到 $env:LOCALAPPDATA\AIRunning
#   .\install.ps1 -InstallDir D:\tools\air  # 自定义路径
#   .\install.ps1 -WithDesktop       # 装桌面端（需要 Microsoft Edge WebView2）
#
# 行为：
#   1. 检测已有安装
#   2. 拉取 Python 3.11（若缺失）+ 装 inference_gateway 包
#   3. 装 airunning-core（cargo build --release）
#   4. 装 air CLI
#   5. 可选：装桌面端 airunning-desktop.exe
#   6. 注册 PATH

[CmdletBinding()]
param(
    [string]$InstallDir = "$env:LOCALAPPDATA\AIRunning",
    [switch]$WithDesktop,
    [switch]$NoBuild,
    [string]$PythonVersion = "3.11"
)

$ErrorActionPreference = "Stop"

function Write-Info($msg) { Write-Host "[air-install] $msg" -ForegroundColor Cyan }
function Write-Warn($msg) { Write-Host "[air-install] $msg" -ForegroundColor Yellow }
function Write-Err($msg)  { Write-Host "[air-install] $msg" -ForegroundColor Red }

if (Test-Path "$InstallDir\airunning.exe") {
    Write-Warn "AIRunning already installed at $InstallDir. Use uninstall.ps1 first to upgrade."
    $ans = Read-Host "Continue? (y/N)"
    if ($ans -ne "y") { exit 1 }
}

Write-Info "Install dir: $InstallDir"
Write-Info "Desktop client: $WithDesktop"

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
New-Item -ItemType Directory -Force -Path "$InstallDir\bin" | Out-Null
New-Item -ItemType Directory -Force -Path "$InstallDir\logs" | Out-Null
New-Item -ItemType Directory -Force -Path "$InstallDir\models" | Out-Null

# ---------- 检测 / 安装 uv ----------
function Get-Command-Path($name) {
    $cmd = Get-Command $name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

$uv = Get-Command-Path uv
if (-not $uv) {
    Write-Info "Installing uv (Python package manager)…"
    iwr -useb https://astral.sh/uv/install.ps1 | iex
    $uv = "$env:USERPROFILE\.local\bin\uv.exe"
}
if (-not (Test-Path $uv)) {
    Write-Err "uv not found after install; please install manually: https://docs.astral.sh/uv/"
    exit 1
}

# ---------- 装 Python venv ----------
Write-Info "Setting up Python $PythonVersion venv…"
& $uv python install $PythonVersion | Out-Null
& $uv venv "$InstallDir\venv" --python $PythonVersion

# ---------- 装 inference_gateway ----------
Write-Info "Installing inference_gateway…"
& $uv pip install --python "$InstallDir\venv\Scripts\python.exe" --reinstall "$PSScriptRoot\..\python\inference_gateway"

# ---------- 装 Rust 工具链（若缺失） ----------
$cargo = Get-Command-Path cargo
if (-not $cargo) {
    Write-Info "Installing Rust toolchain…"
    iwr -useb https://win.rustup.rs/x86_64 | iex
    $cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
}

# ---------- 构建 airunning-core ----------
if (-not $NoBuild) {
    Write-Info "Building airunning-core (release)…"
    & $cargo build --release --manifest-path "$PSScriptRoot\..\Cargo.toml" -p airunning-core
    if ($LASTEXITCODE -ne 0) {
        Write-Err "cargo build failed"
        exit $LASTEXITCODE
    }
    Copy-Item "$PSScriptRoot\..\target\release\airunning-core.exe" "$InstallDir\bin\airunning-core.exe" -Force
    Write-Info "Installed: $InstallDir\bin\airunning-core.exe"

    Write-Info "Building air CLI…"
    & $cargo build --release --manifest-path "$PSScriptRoot\..\Cargo.toml" -p air
    if ($LASTEXITCODE -ne 0) {
        Write-Err "air CLI build failed"
        exit $LASTEXITCODE
    }
    Copy-Item "$PSScriptRoot\..\target\release\air.exe" "$InstallDir\bin\air.exe" -Force
    Write-Info "Installed: $InstallDir\bin\air.exe"
} else {
    Write-Warn "Skipping build (--NoBuild); assuming binaries already exist"
}

# ---------- 可选：桌面端 ----------
if ($WithDesktop) {
    if (-not (Get-CommandPath "msbuild") -and -not ($env:WebView2LoaderPath -or (Test-Path "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"))) {
        Write-Warn "Microsoft Edge WebView2 not detected. Tauri requires it. Install from https://developer.microsoft.com/microsoft-edge/webview2/"
    }
    Write-Info "Building Tauri 2 desktop client…"
    & $cargo build --release --manifest-path "$PSScriptRoot\..\Cargo.toml" -p airunning-tauri
    if ($LASTEXITCODE -ne 0) {
        Write-Err "tauri build failed"
        exit $LASTEXITCODE
    }
    Copy-Item "$PSScriptRoot\..\target\release\airunning-tauri.exe" "$InstallDir\bin\airunning-desktop.exe" -Force
}

# ---------- 注册 PATH ----------
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath -notlike "*$InstallDir\bin*") {
    Write-Info "Adding $InstallDir\bin to user PATH…"
    [Environment]::SetEnvironmentVariable(
        "Path",
        "$userPath;$InstallDir\bin",
        "User"
    )
    $env:Path = "$env:Path;$InstallDir\bin"
}

# ---------- 写配置 ----------
@"
# AIRunning v0.6 install config
install_dir: $InstallDir
installed_at: $(Get-Date -Format "o")
version: 0.6.0
"@ | Out-File -Encoding utf8 "$InstallDir\install.yaml"

Write-Info "Done. Open a new terminal and try: air --version"
Write-Info "Start the service: air serve"
Write-Info "Pull a model: air pull qwen2.5:0.5b-instruct-q4_K_M"
if ($WithDesktop) {
    Write-Info "Launch desktop: $InstallDir\bin\airunning-desktop.exe"
}

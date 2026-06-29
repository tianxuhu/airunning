#!/usr/bin/env bash
# AIRunning v0.6 — Linux/macOS 安装脚本
#
# 用法：
#   curl -fsSL https://airunning.app/install.sh | bash
#   ./install.sh                            # 默认装到 $HOME/.local/share/airunning
#   PREFIX=/opt/air ./install.sh            # 自定义 PREFIX
#   ./install.sh --with-desktop             # 装桌面端
#   ./install.sh --no-build                 # 跳过 cargo build

set -euo pipefail

# ---------- 参数 ----------
PREFIX="${PREFIX:-$HOME/.local/share/airunning}"
WITH_DESKTOP=0
NO_BUILD=0
PY_VERSION="3.11"
for arg in "$@"; do
    case "$arg" in
        --with-desktop) WITH_DESKTOP=1 ;;
        --no-build) NO_BUILD=1 ;;
        --prefix=*) PREFIX="${arg#*=}" ;;
        --python=*) PY_VERSION="${arg#*=}" ;;
        -h|--help)
            echo "Usage: $0 [--with-desktop] [--no-build] [--prefix=PATH] [--python=3.11]"
            exit 0
            ;;
    esac
done

info() { printf '\033[36m[air-install]\033[0m %s\n' "$*"; }
warn() { printf '\033[33m[air-install]\033[0m %s\n' "$*"; }
err()  { printf '\033[31m[air-install]\033[0m %s\n' "$*"; }

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN_DIR="$PREFIX/bin"
LOG_DIR="$PREFIX/logs"
MODELS_DIR="$PREFIX/models"
VENV_DIR="$PREFIX/venv"

info "Install prefix: $PREFIX"
info "Desktop client: $WITH_DESKTOP"

mkdir -p "$BIN_DIR" "$LOG_DIR" "$MODELS_DIR"

# ---------- 检测 OS ----------
UNAME_S="$(uname -s)"
case "$UNAME_S" in
    Linux)  PLATFORM=linux ;;
    Darwin) PLATFORM=macos ;;
    *)      err "Unsupported OS: $UNAME_S"; exit 1 ;;
esac
info "Platform: $PLATFORM"

# ---------- 装 uv ----------
if ! command -v uv >/dev/null 2>&1; then
    info "Installing uv…"
    curl -LsSf https://astral.sh/uv/install.sh | sh
    export PATH="$HOME/.local/bin:$PATH"
fi
UV="$(command -v uv)"

# ---------- 装 Python + venv ----------
info "Setting up Python $PY_VERSION venv…"
"$UV" python install "$PY_VERSION"
"$UV" venv "$VENV_DIR" --python "$PY_VERSION"

# ---------- 装 inference_gateway ----------
info "Installing inference_gateway…"
"$UV" pip install --python "$VENV_DIR/bin/python" --reinstall "$REPO_ROOT/python/inference_gateway"

# ---------- 装 Rust 工具链（若缺失） ----------
if ! command -v cargo >/dev/null 2>&1; then
    info "Installing Rust toolchain…"
    curl -fsSL https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
    # shellcheck disable=SC1091
    source "$HOME/.cargo/env"
fi

# ---------- 构建 ----------
if [ "$NO_BUILD" -eq 0 ]; then
    info "Building airunning-core (release)…"
    cargo build --release --manifest-path "$REPO_ROOT/Cargo.toml" -p airunning-core
    cp "$REPO_ROOT/target/release/airunning-core" "$BIN_DIR/airunning-core"
    info "Built: $BIN_DIR/airunning-core"

    info "Building air CLI…"
    cargo build --release --manifest-path "$REPO_ROOT/Cargo.toml" -p air
    cp "$REPO_ROOT/target/release/air" "$BIN_DIR/air"
    info "Built: $BIN_DIR/air"
else
    warn "Skipping build (--no-build); assuming binaries already exist"
fi

# ---------- 桌面端 ----------
if [ "$WITH_DESKTOP" -eq 1 ]; then
    if [ "$PLATFORM" = "linux" ]; then
        # 需要 gtk3 / webkit2gtk-4.1 / libsoup
        for pkg in libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev; do
            if ! dpkg -l "$pkg" >/dev/null 2>&1; then
                warn "missing $pkg; install with: sudo apt install $pkg"
            fi
        done
    elif [ "$PLATFORM" = "macos" ]; then
        # macOS 自带 webkit
        :
    fi
    info "Building Tauri 2 desktop client…"
    cargo build --release --manifest-path "$REPO_ROOT/Cargo.toml" -p airunning-tauri
    cp "$REPO_ROOT/target/release/airunning-tauri" "$BIN_DIR/airunning-desktop"
fi

# ---------- 注册 PATH ----------
SHELL_RC=""
case "${SHELL:-/bin/bash}" in
    */zsh)  SHELL_RC="$HOME/.zshrc" ;;
    */bash) SHELL_RC="$HOME/.bashrc" ;;
    */fish) SHELL_RC="$HOME/.config/fish/config.fish" ;;
esac

if [ -n "$SHELL_RC" ] && ! grep -q "$BIN_DIR" "$SHELL_RC" 2>/dev/null; then
    info "Adding $BIN_DIR to PATH in $SHELL_RC"
    {
        echo ""
        echo "# AIRunning v0.6"
        echo "export PATH=\"$BIN_DIR:\$PATH\""
        echo "export AIRUNNING_HOME=\"$PREFIX\""
    } >> "$SHELL_RC"
fi

# systemd 用户服务（仅 Linux）
if [ "$PLATFORM" = "linux" ] && command -v systemctl >/dev/null 2>&1; then
    UNIT_DIR="$HOME/.config/systemd/user"
    mkdir -p "$UNIT_DIR"
    cat > "$UNIT_DIR/airunning.service" <<EOF
[Unit]
Description=AIRunning local LLM service
After=network.target

[Service]
Type=simple
ExecStart=$BIN_DIR/airunning-core
Restart=on-failure
RestartSec=5
Environment=AIRUNNING_HOME=$PREFIX

[Install]
WantedBy=default.target
EOF
    info "Installed systemd user service: $UNIT_DIR/airunning.service"
    info "Enable: systemctl --user enable --now airunning.service"
fi

# launchd plist（仅 macOS）
if [ "$PLATFORM" = "macos" ]; then
    PLIST_DIR="$HOME/Library/LaunchAgents"
    mkdir -p "$PLIST_DIR"
    cat > "$PLIST_DIR/com.airunning.core.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>com.airunning.core</string>
    <key>ProgramArguments</key>
    <array>
        <string>$BIN_DIR/airunning-core</string>
    </array>
    <key>RunAtLoad</key><true/>
    <key>KeepAlive</key><true/>
    <key>EnvironmentVariables</key>
    <dict><key>AIRUNNING_HOME</key><string>$PREFIX</string></dict>
</dict>
</plist>
EOF
    info "Installed launchd agent: $PLIST_DIR/com.airunning.core.plist"
    info "Enable: launchctl load $PLIST_DIR/com.airunning.core.plist"
fi

cat > "$PREFIX/install.yaml" <<EOF
install_dir: $PREFIX
platform: $PLATFORM
installed_at: $(date -u +%FT%TZ)
version: 0.6.0
EOF

info "Done."
info "Open a new shell, then: air --version"
info "Start service: air serve"
info "Pull a model: air pull qwen2.5:0.5b-instruct-q4_K_M"
if [ "$WITH_DESKTOP" -eq 1 ]; then
    info "Launch desktop: $BIN_DIR/airunning-desktop"
fi

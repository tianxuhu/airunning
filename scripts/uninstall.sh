#!/usr/bin/env bash
# AIRunning v0.6 — Linux/macOS 卸载脚本

set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local/share/airunning}"
PURGE=0
for arg in "$@"; do
    case "$arg" in
        --purge) PURGE=1 ;;
        --prefix=*) PREFIX="${arg#*=}" ;;
        -h|--help) echo "Usage: $0 [--purge] [--prefix=PATH]"; exit 0 ;;
    esac
done

info() { printf '\033[36m[air-uninstall]\033[0m %s\n' "$*"; }
warn() { printf '\033[33m[air-uninstall]\033[0m %s\n' "$*"; }

if [ ! -d "$PREFIX" ]; then
    warn "AIRunning not installed at $PREFIX"
    exit 0
fi

info "Stopping AIRunning processes…"
pkill -f airunning-core 2>/dev/null || true
pkill -f airunning-tauri 2>/dev/null || true
pkill -f airunning-desktop 2>/dev/null || true

# 移除 systemd unit
if [ "$(uname -s)" = "Linux" ] && [ -f "$HOME/.config/systemd/user/airunning.service" ]; then
    info "Disabling systemd unit…"
    systemctl --user disable --now airunning.service 2>/dev/null || true
    rm -f "$HOME/.config/systemd/user/airunning.service"
fi

# 移除 launchd plist
if [ "$(uname -s)" = "Darwin" ] && [ -f "$HOME/Library/LaunchAgents/com.airunning.core.plist" ]; then
    info "Unloading launchd agent…"
    launchctl unload "$HOME/Library/LaunchAgents/com.airunning.core.plist" 2>/dev/null || true
    rm -f "$HOME/Library/LaunchAgents/com.airunning.core.plist"
fi

# 移除 PATH（注释掉）
for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.config/fish/config.fish"; do
    if [ -f "$rc" ] && grep -q "$PREFIX/bin" "$rc"; then
        info "Removing PATH from $rc"
        sed -i.bak "/AIRunning v0.6/,/export PATH/d" "$rc"
    fi
done

if [ "$PURGE" -eq 1 ]; then
    info "Purging $PREFIX (including models & logs)…"
    rm -rf "$PREFIX"
else
    info "Keeping $PREFIX (use --purge to remove everything)"
    info "Removing binaries only…"
    rm -f "$PREFIX/bin/airunning-core" "$PREFIX/bin/air" "$PREFIX/bin/airunning-desktop" 2>/dev/null || true
fi

info "Done."

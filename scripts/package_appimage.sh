#!/usr/bin/env bash
# AIRunning v1.0 Linux AppImage 打包脚本
# 依赖：linuxdeploy（https://github.com/linuxdeploy/linuxdeploy）
# 用法：./scripts/package_appimage.sh 1.0.0 x86_64

set -euo pipefail

VERSION="${1:-1.0.0}"
ARCH="${2:-x86_64}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
DIST="$ROOT/dist"
APPDIR="$ROOT/AppDir"
BIN="$APPDIR/usr/bin"
SHARE="$APPDIR/usr/share/airunning"
WEB_INSTALL="$SHARE/web"
ETC_INSTALL="$SHARE/etc"

if [[ ! -f "$ROOT/target/release/airunning" ]]; then
  echo "ERROR: 请先 cargo build --release" >&2
  exit 1
fi

rm -rf "$APPDIR"
mkdir -p "$BIN" "$WEB_INSTALL" "$ETC_INSTALL"

cp "$ROOT/target/release/airunning" "$BIN/"
cp "$ROOT/target/release/air" "$BIN/"
cp -R "$ROOT/web/dist/"* "$WEB_INSTALL/"
cp "$ROOT/config.yaml" "$ETC_INSTALL/"

# Desktop entry
cat > "$APPDIR/airunning.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=AIRunning
GenericName=Local LLM Runtime
Exec=airunning %U
Icon=airunning
Categories=Development;Utility;
Terminal=false
Comment=Run LLMs locally
EOF

# AppRun
cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
exec "$(dirname "$(readlink -f "$0")")/usr/bin/airunning" "$@"
EOF
chmod +x "$APPDIR/AppRun"

# 图标（占位）
if [[ -f "$ROOT/scripts/icon.png" ]]; then
  cp "$ROOT/scripts/icon.png" "$APPDIR/airunning.png"
fi

# 打包
mkdir -p "$DIST"
APPIMAGE="$DIST/airunning-${VERSION}-${ARCH}.AppImage"

if command -v linuxdeploy >/dev/null 2>&1; then
  linuxdeploy --appdir "$APPDIR" --output appimage --output-file "$APPIMAGE"
else
  echo "WARN: linuxdeploy 未安装，仅打包 AppDir" >&2
fi

echo "✓ AppImage 已生成: $APPIMAGE"

#!/usr/bin/env bash
# AIRunning v1.0 macOS DMG 打包脚本
# 依赖：create-dmg（brew install create-dmg）
# 用法：./scripts/package_dmg.sh 1.0.0 x86_64

set -euo pipefail

VERSION="${1:-1.0.0}"
ARCH="${2:-x86_64}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
DIST="$ROOT/dist"
STAGE="$ROOT/stage-dmg"
APP="$STAGE/AIRunning.app"
CONTENTS="$APP/Contents"
MACOS="$CONTENTS/MacOS"
RESOURCES="$CONTENTS/Resources"

if [[ "$ARCH" != "x86_64" && "$ARCH" != "aarch64" ]]; then
  echo "ERROR: arch must be x86_64 or aarch64" >&2
  exit 1
fi

if [[ ! -f "$ROOT/target/release/airunning" ]]; then
  echo "ERROR: 请先 cargo build --release" >&2
  exit 1
fi
if [[ ! -f "$ROOT/target/release/air" ]]; then
  echo "ERROR: 请先 cargo build --release --bin air" >&2
  exit 1
fi
if [[ ! -d "$ROOT/web/dist" ]]; then
  echo "ERROR: 请先 (cd web && npm run build)" >&2
  exit 1
fi

rm -rf "$STAGE"
mkdir -p "$MACOS" "$RESOURCES/web" "$RESOURCES/etc"

cp "$ROOT/target/release/airunning" "$MACOS/"
cp "$ROOT/target/release/air" "$MACOS/"
cp -R "$ROOT/web/dist/"* "$RESOURCES/web/"
cp "$ROOT/config.yaml" "$RESOURCES/etc/"

# Info.plist
cat > "$CONTENTS/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>AIRunning</string>
  <key>CFBundleDisplayName</key><string>AIRunning</string>
  <key>CFBundleIdentifier</key><string>dev.airunning.app</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleExecutable</key><string>airunning</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

# DMG
mkdir -p "$DIST"
DMG="$DIST/airunning-${VERSION}-${ARCH}.dmg"

if command -v create-dmg >/dev/null 2>&1; then
  create-dmg \
    --volname "AIRunning ${VERSION}" \
    --volicon "$ROOT/scripts/icon.icns" \
    --window-pos 200 120 \
    --window-size 600 400 \
    --icon-size 100 \
    --icon "AIRunning.app" 175 190 \
    --hide-extension "AIRunning.app" \
    --app-drop-link 425 190 \
    "$DMG" \
    "$APP" 2>/dev/null || true
fi

if [[ ! -f "$DMG" ]]; then
  # 退回 hdiutil
  hdiutil create -volname "AIRunning ${VERSION}" -srcfolder "$APP" -ov -format UDZO "$DMG"
fi

echo "✓ DMG 已生成: $DMG"

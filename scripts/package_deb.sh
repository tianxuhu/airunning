#!/usr/bin/env bash
# AIRunning v1.0 Debian deb 打包脚本
# 依赖：dpkg-dev / fakeroot
# 用法：./scripts/package_deb.sh 1.0.0 amd64

set -euo pipefail

VERSION="${1:-1.0.0}"
ARCH="${2:-amd64}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
DIST="$ROOT/dist"
STAGE="$ROOT/stage-deb"
INSTALL="$STAGE/usr"
BIN="$INSTALL/bin"
SHARE="$INSTALL/share/airunning"
WEB_INSTALL="$SHARE/web"
ETC_INSTALL="$INSTALL/etc/airunning"

if [[ ! -f "$ROOT/target/release/airunning" ]]; then
  echo "ERROR: 请先 cargo build --release" >&2
  exit 1
fi

rm -rf "$STAGE"
mkdir -p "$BIN" "$WEB_INSTALL" "$ETC_INSTALL" "$STAGE/DEBIAN"

cp "$ROOT/target/release/airunning" "$BIN/"
cp "$ROOT/target/release/air" "$BIN/"
cp -R "$ROOT/web/dist/"* "$WEB_INSTALL/"
cp "$ROOT/config.yaml" "$ETC_INSTALL/config.yaml"

# control
mkdir -p "$STAGE/DEBIAN"
cat > "$STAGE/DEBIAN/control" <<EOF
Package: airunning
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Depends: libssl3, ca-certificates
Maintainer: AIRunning Team <[email protected]>
Description: Local LLM runtime with OpenAI/Ollama/Anthropic/Gemini API compatibility
 AIRunning is a self-hosted LLM server that exposes four major protocols
 (OpenAI, Ollama, Anthropic, Gemini) on a single port, with a Tauri desktop
 client, CLI, and web console.
EOF

# postinst: 注册 systemd user service
cat > "$STAGE/DEBIAN/postinst" <<'EOF'
#!/usr/bin/env bash
set -e
if command -v systemctl >/dev/null 2>&1; then
  mkdir -p ~/.config/systemd/user
  cat > ~/.config/systemd/user/airunning.service <<SVC
[Unit]
Description=AIRunning daemon
After=network.target

[Service]
ExecStart=/usr/bin/airunning
Restart=on-failure
RestartSec=5

[Install]
WantedBy=default.target
SVC
  systemctl --user daemon-reload
fi
exit 0
EOF
chmod 755 "$STAGE/DEBIAN/postinst"

# prerm
cat > "$STAGE/DEBIAN/prerm" <<'EOF'
#!/usr/bin/env bash
set -e
if command -v systemctl >/dev/null 2>&1; then
  systemctl --user stop airunning.service 2>/dev/null || true
  rm -f ~/.config/systemd/user/airunning.service
  systemctl --user daemon-reload
fi
exit 0
EOF
chmod 755 "$STAGE/DEBIAN/prerm"

mkdir -p "$DIST"
DEB="$DIST/airunning_${VERSION}_${ARCH}.deb"

fakeroot dpkg-deb --build "$STAGE" "$DEB"

echo "✓ deb 已生成: $DEB"

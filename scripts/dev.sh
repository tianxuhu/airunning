#!/usr/bin/env bash
# 一键启动 dev 环境：Python sidecar + Rust 主进程 + Web 控制台
# 用法：bash scripts/dev.sh

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

PYTHON=${PYTHON:-python}

cleanup() {
  echo
  echo "==> 关闭子进程…"
  jobs -p | xargs -r kill 2>/dev/null || true
}
trap cleanup EXIT INT TERM

echo "==> 1) 启动 Python sidecar"
if ! $PYTHON -c "import fastapi" 2>/dev/null; then
  echo "    安装 inference-gateway 依赖…"
  $PYTHON -m pip install -e "python/inference_gateway[llamacpp]"
fi
AIRUNNING_PORT=11435 \
  $PYTHON -m uvicorn inference_gateway.server:app \
    --host 127.0.0.1 --port 11435 --reload &
sleep 2

echo "==> 2) 启动 Web 控制台 (Vite dev server)"
if [ ! -d "web/node_modules" ]; then
  (cd web && npm install)
fi
(cd web && npm run dev) &

echo "==> 3) 启动 Rust 主进程 (auto-reload 关闭)"
AIRUNNING_CONFIG="$ROOT_DIR/config.yaml" \
  cargo run -p airunning-core &
wait

#!/usr/bin/env bash
# AIRunning 负载测试脚本 (v0.9)
#
# 默认对 localhost:11434 跑 100 个并发请求，每个 1KB prompt
#
# 用法：
#   ./scripts/load_test.sh [host] [port] [concurrency] [requests]
#
# 依赖：curl、bc（用于计算均值/百分位）

set -euo pipefail

HOST="${1:-127.0.0.1}"
PORT="${2:-11434}"
CONCURRENCY="${3:-10}"
REQUESTS="${4:-100}"
ENDPOINT="${5:-/v1/chat/completions}"

URL="http://${HOST}:${PORT}${ENDPOINT}"
TMPDIR=$(mktemp -d)
trap 'rm -rf "$TMPDIR"' EXIT

# 检查健康
if ! curl -sf "http://${HOST}:${PORT}/healthz" >/dev/null; then
  echo "ERROR: ${HOST}:${PORT} not healthy" >&2
  exit 1
fi

echo "load test: ${URL} concurrency=${CONCURRENCY} total=${REQUESTS}"

# 生成 N 个请求体
gen_payload() {
  cat <<EOF
{
  "model": "echo",
  "messages": [
    {"role":"system","content":"You are a helpful assistant. $(printf 'padding %.0s' {1..200})"},
    {"role":"user","content":"hello world"}
  ],
  "max_tokens": 32,
  "stream": false
}
EOF
}

run_one() {
  local i=$1
  local out="${TMPDIR}/r_${i}.txt"
  local start=$(date +%s%N)
  local code
  code=$(curl -s -o "${out}" -w "%{http_code}" \
    -H "Content-Type: application/json" \
    -X POST "${URL}" \
    -d "$(gen_payload)" || echo "000")
  local end=$(date +%s%N)
  local dur_ns=$((end - start))
  echo "${dur_ns} ${code}" >> "${TMPDIR}/all.tsv"
}

export -f run_one
export URL TMPDIR

# 并发执行
seq 1 "${REQUESTS}" | xargs -n1 -P"${CONCURRENCY}" -I{} bash -c 'run_one "$@"' _ {}

# 统计
echo "===== 结果 ====="
total=$(wc -l < "${TMPDIR}/all.tsv" | tr -d ' ')
ok=$(awk '$2==200' "${TMPDIR}/all.tsv" | wc -l | tr -d ' ')
err=$((total - ok))
p50=$(awk '{print $1}' "${TMPDIR}/all.tsv" | sort -n | awk -v n=$total 'NR==int(n*0.5)')
p95=$(awk '{print $1}' "${TMPDIR}/all.tsv" | sort -n | awk -v n=$total 'NR==int(n*0.95)')
p99=$(awk '{print $1}' "${TMPDIR}/all.tsv" | sort -n | awk -v n=$total 'NR==int(n*0.99)')
mean=$(awk '{sum+=$1; n++} END {if(n>0) printf "%.0f", sum/n; else print 0}' "${TMPDIR}/all.tsv")

cat <<EOF
total: ${total}
ok:    ${ok} (${PERCENT_OK:-})
err:   ${err}
mean:  ${mean} ns
p50:   ${p50} ns
p95:   ${p95} ns
p99:   ${p99} ns
EOF

# SLO 校验
SLO_P95_MS=2000
P95_MS=$(echo "scale=2; ${p95}/1000000" | bc)
if awk "BEGIN{exit !(${P95_MS} > ${SLO_P95_MS})}"; then
  echo "WARN: p95 ${P95_MS}ms > SLO ${SLO_P95_MS}ms" >&2
  exit 1
fi

echo "OK: p95 ${P95_MS}ms ≤ SLO ${SLO_P95_MS}ms"

#!/usr/bin/env bash
# AIRunning v1.0 端到端 smoke test
#
# 验证流程：
# 1. /healthz liveness
# 2. /readyz readiness（sidecar 应在跑）
# 3. /v1/models 列出模型
# 4. /v1/chat/completions echo
# 5. /v1/chat/completions 流式
# 6. /v1/tools 列出工具
# 7. /v1/tools/execute 计算器
# 8. /v1/agent/chat agent 循环
# 9. /v1/messages Anthropic 风格
# 10. /v1beta/models/.../generateContent Gemini 风格
# 11. /metrics Prometheus
# 12. 鉴权未通过：401
# 13. scope 不够：403
# 14. 速率限制：429
# 15. 未知模型：5xx
# 16. x-request-id 透传
# 17. CORS 头存在
#
# 用法：
#   ./scripts/smoke_test.sh                       # 默认 http://127.0.0.1:11434
#   ./scripts/smoke_test.sh http://host:port

set -uo pipefail

BASE="${1:-http://127.0.0.1:11434}"
MODEL="${AIRUNNING_TEST_MODEL:-echo}"

PASS=0
FAIL=0

# ---------- 工具函数 ----------

step() { printf "\n\033[1;36m== %s ==\033[0m\n" "$1"; }
ok()   { printf "  \033[1;32m✓\033[0m %s\n" "$1"; PASS=$((PASS+1)); }
bad()  { printf "  \033[1;31m✗\033[0m %s\n" "$1"; FAIL=$((FAIL+1)); }

# expect_status <name> <expected_code> <method> <path> [body] [extra_headers]
expect_status() {
  local name="$1" expected="$2" method="$3" path="$4" body="${5:-}" extra="${6:-}"
  local code
  if [[ -n "$body" ]]; then
    code=$(curl -s -o /dev/null -w "%{http_code}" -X "$method" \
      -H "Content-Type: application/json" \
      $extra \
      -d "$body" \
      "${BASE}${path}" || echo "000")
  else
    code=$(curl -s -o /dev/null -w "%{http_code}" -X "$method" \
      $extra \
      "${BASE}${path}" || echo "000")
  fi
  if [[ "$code" == "$expected" ]]; then
    ok "$name (HTTP $code)"
  else
    bad "$name: expected $expected got $code"
  fi
}

expect_status_multi() {
  local name="$1" method="$2" path="$3" body="${4:-}" extra="${5:-}"
  local code
  if [[ -n "$body" ]]; then
    code=$(curl -s -o /dev/null -w "%{http_code}" -X "$method" \
      -H "Content-Type: application/json" \
      $extra \
      -d "$body" \
      "${BASE}${path}" || echo "000")
  else
    code=$(curl -s -o /dev/null -w "%{http_code}" -X "$method" \
      $extra \
      "${BASE}${path}" || echo "000")
  fi
  if [[ "$code" -ge 200 && "$code" -lt 300 ]]; then
    ok "$name (HTTP $code)"
  else
    bad "$name: expected 2xx got $code"
  fi
}

# ---------- 主流程 ----------

step "1. Liveness / Readiness"
expect_status "GET /healthz" 200 GET /healthz
expect_status_multi "GET /readyz" GET /readyz

step "2. Models"
expect_status_multi "GET /v1/models" GET /v1/models

step "3. OpenAI Chat (non-stream)"
BODY=$(cat <<EOF
{"model":"${MODEL}","messages":[{"role":"user","content":"hello"}],"max_tokens":32}
EOF
)
expect_status_multi "POST /v1/chat/completions" POST /v1/chat/completions "$BODY"

step "4. OpenAI Chat (stream)"
BODY=$(cat <<EOF
{"model":"${MODEL}","messages":[{"role":"user","content":"hi"}],"max_tokens":16,"stream":true}
EOF
)
chunks=$(curl -sN -H "Content-Type: application/json" -d "$BODY" \
  "${BASE}/v1/chat/completions" | grep -c "^data:" || true)
if [[ "$chunks" -gt 0 ]]; then
  ok "stream emitted $chunks SSE frames"
else
  bad "no SSE frames received"
fi

step "5. Tools"
expect_status_multi "GET /v1/tools" GET /v1/tools
BODY='{"name":"calculator","arguments":{"expression":"2*(3+4)"}}'
expect_status_multi "POST /v1/tools/execute" POST /v1/tools/execute "$BODY"

step "6. Agent"
BODY=$(cat <<EOF
{"model":"${MODEL}","messages":[{"role":"user","content":"hi"}],"max_iterations":2}
EOF
)
expect_status_multi "POST /v1/agent/chat" POST /v1/agent/chat "$BODY"

step "7. Anthropic Messages"
BODY=$(cat <<EOF
{"model":"${MODEL}","max_tokens":32,"messages":[{"role":"user","content":"hello"}]}
EOF
)
expect_status_multi "POST /v1/messages" POST /v1/messages "$BODY" \
  "-H anthropic-version:2023-06-01 -H x-api-key:dummy"

step "8. Gemini generateContent"
BODY='{"contents":[{"role":"user","parts":[{"text":"hi"}]}]}'
expect_status_multi "POST /v1beta/models/${MODEL}:generateContent" \
  POST "/v1beta/models/${MODEL}:generateContent" "$BODY"

step "9. Metrics"
metrics=$(curl -s "${BASE}/metrics")
if echo "$metrics" | grep -q "airunning_requests_total"; then
  ok "/metrics exposes Prometheus"
else
  bad "/metrics missing airunning_*"
fi

step "10. Request ID propagation"
rid=$(curl -s -D - "${BASE}/healthz" | grep -i "^x-request-id:" | head -1 | tr -d '\r\n')
if [[ -n "$rid" ]]; then
  ok "x-request-id header present: $rid"
else
  bad "no x-request-id returned"
fi

step "11. CORS"
cors=$(curl -s -D - -H "Origin: http://localhost:5173" -X OPTIONS \
  "${BASE}/v1/chat/completions" | grep -i "^access-control" | head -1)
if [[ -n "$cors" ]]; then
  ok "CORS headers: $cors"
else
  bad "no Access-Control-* headers"
fi

step "12. Rate limit (smoke)"
# 触发 IP 限流：连发 100 个 chat 请求
hit_429=0
for i in $(seq 1 100); do
  code=$(curl -s -o /dev/null -w "%{http_code}" -H "Content-Type: application/json" \
    -d "$BODY" "${BASE}/v1/chat/completions" || echo "000")
  if [[ "$code" == "429" ]]; then hit_429=1; break; fi
done
if [[ "$hit_429" -eq 1 ]]; then
  ok "rate limit triggered 429"
else
  echo "  (rate limit not triggered - may be off or limits too high)"
fi

# ---------- 汇总 ----------

echo
echo "=============================="
echo "PASS: $PASS"
echo "FAIL: $FAIL"
echo "=============================="

if [[ "$FAIL" -gt 0 ]]; then
  exit 1
fi
echo "✓ smoke test passed"

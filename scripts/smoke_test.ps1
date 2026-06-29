#!/usr/bin/env bash
# Windows / PowerShell 冒烟测试。
# 用法：powershell -ExecutionPolicy Bypass -File scripts/smoke_test.ps1

$ErrorActionPreference = "Stop"

$ROOT = Split-Path -Parent $PSScriptRoot
Set-Location $ROOT

$HOST = $env:AIRUNNING_HOST
if (-not $HOST) { $HOST = "127.0.0.1" }
$PORT = $env:AIRUNNING_PORT
if (-not $PORT) { $PORT = 11434 }
$SIDECAR_PORT = $env:AIRUNNING_SIDECAR_PORT
if (-not $SIDECAR_PORT) { $SIDECAR_PORT = 11435 }

$PYTHON = $env:PYTHON
if (-not $PYTHON) { $PYTHON = "python" }

Write-Host "==> 1. Install inference-gateway"
& $PYTHON -m pip install -e "python\inference_gateway[llamacpp]" 2>&1 | Select-Object -Last 5

Write-Host "==> 2. Start Python sidecar (port $SIDECAR_PORT)"
$env:AIRUNNING_HOST = $HOST
$env:AIRUNNING_PORT = $SIDECAR_PORT
$sidecar = Start-Process -FilePath $PYTHON `
  -ArgumentList @("-m", "uvicorn", "inference_gateway.server:app", "--host", $HOST, "--port", "$SIDECAR_PORT") `
  -RedirectStandardOutput "sidecar.log" `
  -RedirectStandardError  "sidecar.err.log" `
  -PassThru -NoNewWindow

Start-Sleep -Seconds 2

Write-Host "==> 3. Wait for sidecar"
for ($i = 0; $i -lt 30; $i++) {
  try {
    Invoke-WebRequest -Uri "http://$($HOST):$($SIDECAR_PORT)/healthz" -UseBasicParsing -TimeoutSec 2 | Out-Null
    Write-Host "    sidecar is ready"
    break
  } catch {
    Start-Sleep -Seconds 1
  }
}

Write-Host "==> 4. Start Rust core (port $PORT)"
$env:AIRUNNING_CONFIG = Join-Path $ROOT "config.yaml"
$core = Start-Process -FilePath "cargo" `
  -ArgumentList @("run", "-p", "airunning-core", "--quiet") `
  -RedirectStandardOutput "core.log" `
  -RedirectStandardError  "core.err.log" `
  -PassThru -NoNewWindow

Start-Sleep -Seconds 3

Write-Host "==> 5. Test endpoints"
Write-Host "  [OpenAI]      " -NoNewline
try { (Invoke-WebRequest -Uri "http://$($HOST):$($PORT)/v1/chat/completions" -Method POST -ContentType "application/json" -Body '{"model":"echo","messages":[{"role":"user","content":"hi"}]}' -UseBasicParsing -TimeoutSec 5).Content | Select-Object -First 1 } catch { Write-Host "FAIL: $_" -ForegroundColor Red; return }
Write-Host "  [Ollama]      " -NoNewline
try { (Invoke-WebRequest -Uri "http://$($HOST):$($PORT)/api/chat" -Method POST -ContentType "application/json" -Body '{"model":"echo","messages":[{"role":"user","content":"hi"}]}' -UseBasicParsing -TimeoutSec 5).Content | Select-Object -First 1 } catch { Write-Host "FAIL: $_" -ForegroundColor Red; return }
Write-Host "  [Anthropic]   " -NoNewline
try { (Invoke-WebRequest -Uri "http://$($HOST):$($PORT)/v1/messages" -Method POST -ContentType "application/json" -Body '{"model":"echo","max_tokens":32,"messages":[{"role":"user","content":"hi"}]}' -UseBasicParsing -TimeoutSec 5).Content | Select-Object -First 1 } catch { Write-Host "FAIL: $_" -ForegroundColor Red; return }
Write-Host "  [Gemini]      " -NoNewline
try { (Invoke-WebRequest -Uri "http://$($HOST):$($PORT)/v1beta/models/echo/generateContent" -Method POST -ContentType "application/json" -Body '{"contents":[{"role":"user","parts":[{"text":"hi"}]}]}' -UseBasicParsing -TimeoutSec 5).Content | Select-Object -First 1 } catch { Write-Host "FAIL: $_" -ForegroundColor Red; return }

Write-Host "==> Cleanup"
Stop-Process -Id $core.Id, $sidecar.Id -Force -ErrorAction SilentlyContinue
Write-Host "==> Smoke test done."

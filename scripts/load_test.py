#!/usr/bin/env python3
"""跨平台负载测试脚本 (Windows / macOS / Linux) (v0.9)

与 load_test.sh 行为一致，但跨平台、易于 CI 集成。

用法：
    python scripts/load_test.py [host] [port] [concurrency] [requests] [endpoint]
"""
from __future__ import annotations

import argparse
import asyncio
import json
import statistics
import sys
import time

import httpx


async def worker(client: httpx.AsyncClient, url: str, payload: dict, n: int) -> tuple[int, int]:
    """执行 n 次请求，返回 (ok_count, total_count)。"""
    ok = 0
    for _ in range(n):
        try:
            r = await client.post(url, json=payload, timeout=30.0)
            if r.status_code == 200:
                ok += 1
        except Exception:
            pass
    return ok, n


async def run(
    host: str,
    port: int,
    concurrency: int,
    total: int,
    endpoint: str,
) -> None:
    base = f"http://{host}:{port}"
    url = f"{base}{endpoint}"

    async with httpx.AsyncClient() as client:
        # 健康检查
        r = await client.get(f"{base}/healthz", timeout=5.0)
        if r.status_code != 200:
            print(f"ERROR: {base}/healthz -> {r.status_code}", file=sys.stderr)
            sys.exit(1)

        payload = {
            "model": "echo",
            "messages": [
                {"role": "system", "content": "You are a helpful assistant."},
                {"role": "user", "content": "hello world"},
            ],
            "max_tokens": 32,
            "stream": False,
        }

        per_worker = total // concurrency
        remainder = total % concurrency
        print(
            f"load_test: {url} concurrency={concurrency} total={total}"
        )

        starts: list[float] = []
        ends: list[float] = []
        statuses: list[int] = []

        async def single():
            t0 = time.perf_counter()
            try:
                r = await client.post(url, json=payload, timeout=30.0)
                t1 = time.perf_counter()
                starts.append(t0)
                ends.append(t1)
                statuses.append(r.status_code)
            except Exception as e:
                t1 = time.perf_counter()
                starts.append(t0)
                ends.append(t1)
                statuses.append(0)

        tasks = [asyncio.create_task(single()) for _ in range(total)]
        t0_all = time.perf_counter()
        await asyncio.gather(*tasks)
        t1_all = time.perf_counter()

        durations_ms = [(e - s) * 1000 for s, e in zip(starts, ends)]
        durations_ms.sort()
        ok = sum(1 for s in statuses if 200 <= s < 300)

        def pct(p: float) -> float:
            if not durations_ms:
                return 0.0
            idx = int(len(durations_ms) * p)
            idx = max(0, min(len(durations_ms) - 1, idx))
            return durations_ms[idx]

        elapsed = t1_all - t0_all
        rps = total / elapsed if elapsed > 0 else 0

        print(json.dumps({
            "total": total,
            "ok": ok,
            "errors": total - ok,
            "rps": round(rps, 2),
            "elapsed_s": round(elapsed, 2),
            "p50_ms": round(pct(0.5), 2),
            "p95_ms": round(pct(0.95), 2),
            "p99_ms": round(pct(0.99), 2),
            "max_ms": round(max(durations_ms, default=0.0), 2),
        }, indent=2, ensure_ascii=False))


def main() -> None:
    ap = argparse.ArgumentParser(description="AIRunning load test")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=11434)
    ap.add_argument("-c", "--concurrency", type=int, default=10)
    ap.add_argument("-n", "--requests", type=int, default=100)
    ap.add_argument("--endpoint", default="/v1/chat/completions")
    args = ap.parse_args()
    asyncio.run(run(args.host, args.port, args.concurrency, args.requests, args.endpoint))


if __name__ == "__main__":
    main()

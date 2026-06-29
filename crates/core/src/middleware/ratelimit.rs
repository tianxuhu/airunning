//! 速率限制中间件（令牌桶算法）。
//!
//! v0.8 关键升级：
//! - **双维度限流**：per-IP（匿名/未授权请求）+ per-token（已鉴权请求）
//! - **令牌桶**：经典实现，capacity + refill_rate
//! - **定期回收**：后台任务扫描并清理长期不活跃的桶，防止内存泄漏
//! - **可关闭**：`server.rate_limit.enabled=false` 时完全跳过
//!
//! 设计取舍：
//! - 不引入额外 crate，自实现一个轻量令牌桶（< 100 行）
//! - 用 `dashmap` 做并发桶表，O(1) 查询/更新
//! - 用 `Instant` 单调时钟，避免系统时间回拨影响

use crate::config::RateLimitConfig;
use crate::error::AppError;
use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use dashmap::DashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::warn;

/// 单个令牌桶。
#[derive(Debug)]
struct Bucket {
    tokens: f64,
    last_refill: Instant,
}

impl Bucket {
    fn new(capacity: f64) -> Self {
        Self {
            tokens: capacity,
            last_refill: Instant::now(),
        }
    }

    /// 尝试消费 1 个令牌。成功返回 Ok(())，失败返回 Err(retry_after)。
    fn try_consume(&mut self, capacity: f64, refill_per_sec: f64) -> Result<(), Duration> {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        // 补充
        self.tokens = (self.tokens + elapsed * refill_per_sec).min(capacity);
        self.last_refill = now;

        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            Ok(())
        } else {
            // 计算还需多少秒才能凑齐 1 个 token
            let need = 1.0 - self.tokens;
            let retry = Duration::from_secs_f64(need / refill_per_sec);
            Err(retry)
        }
    }
}

/// 限流器主结构。
#[derive(Clone)]
pub struct RateLimiter {
    per_ip: Arc<DashMap<String, Bucket>>,
    per_token: Arc<DashMap<String, Bucket>>,
    cfg: RateLimitConfig,
}

impl RateLimiter {
    pub fn new(cfg: RateLimitConfig) -> Self {
        let me = Self {
            per_ip: Arc::new(DashMap::new()),
            per_token: Arc::new(DashMap::new()),
            cfg,
        };
        me.spawn_gc();
        me
    }

    /// 周期清理：每 60s 一次，把超过 10 分钟没访问的桶删掉。
    fn spawn_gc(&self) {
        let per_ip = self.per_ip.clone();
        let per_token = self.per_token.clone();
        let enabled = self.cfg.enabled;
        tokio::spawn(async move {
            if !enabled {
                return;
            }
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            tick.tick().await; // 跳过首次立即触发
            loop {
                tick.tick().await;
                let cutoff = Duration::from_secs(600);
                let now = Instant::now();
                per_ip.retain(|_, b| now.duration_since(b.last_refill) < cutoff);
                per_token.retain(|_, b| now.duration_since(b.last_refill) < cutoff);
            }
        });
    }

    /// 取出（或创建）某个 key 的桶并尝试消费。
    fn check(&self, key: &str, is_token: bool) -> Result<(), Duration> {
        let (map, capacity, rate) = if is_token {
            (
                &self.per_token,
                self.cfg.per_token_capacity,
                self.cfg.per_token_refill_per_sec,
            )
        } else {
            (
                &self.per_ip,
                self.cfg.per_ip_capacity,
                self.cfg.per_ip_refill_per_sec,
            )
        };

        let mut entry = map.entry(key.to_string()).or_insert_with(|| Bucket::new(capacity));
        let bucket = entry.value_mut();
        bucket.try_consume(capacity, rate)
    }
}

/// 提取客户端 IP（优先 x-forwarded-for，回落 peer addr）。
fn client_ip(req: &Request) -> String {
    if let Some(xff) = req
        .headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
    {
        if let Some(first) = xff.split(',').next() {
            return first.trim().to_string();
        }
    }
    if let Some(real) = req
        .headers()
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
    {
        return real.trim().to_string();
    }
    // axum::extract::ConnectInfo 不可用时回落
    "unknown".to_string()
}

/// 提取 token（可能为空）。
fn bearer_token(req: &Request) -> Option<String> {
    req.headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|s| s.to_string())
}

/// 限流中间件函数。
pub async fn rate_limit(
    State(state): State<Arc<crate::state::AppState>>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let cfg = &state.config.server.rate_limit;
    if !cfg.enabled {
        return Ok(next.run(req).await);
    }
    let limiter = state.rate_limiter.as_ref().ok_or_else(|| {
        AppError::Internal("rate limiter not initialized".into())
    })?;

    // 已鉴权 token 优先按 token 限流；匿名则按 IP
    let (key, is_token) = match bearer_token(&req) {
        Some(t) => (t, true),
        None => (client_ip(&req), false),
    };

    if let Err(retry) = limiter.check(&key, is_token) {
        warn!(%key, is_token, "rate limited");
        // 把 retry 写进 response header
        let retry_secs = retry.as_secs().max(1);
        let resp = AppError::RateLimited.into_response();
        let mut resp = resp;
        resp.headers_mut().insert(
            "retry-after",
            axum::http::HeaderValue::from_str(&retry_secs.to_string()).unwrap(),
        );
        return Ok(resp);
    }

    Ok(next.run(req).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_consumes_within_capacity() {
        let mut b = Bucket::new(5.0);
        for _ in 0..5 {
            assert!(b.try_consume(5.0, 1.0).is_ok());
        }
        // 桶空了
        assert!(b.try_consume(5.0, 1.0).is_err());
    }

    #[test]
    fn bucket_refills_over_time() {
        let mut b = Bucket::new(2.0);
        b.try_consume(2.0, 1.0).unwrap();
        b.try_consume(2.0, 1.0).unwrap();
        assert!(b.try_consume(2.0, 1.0).is_err());
        // 等 2 秒
        std::thread::sleep(Duration::from_millis(1100));
        assert!(b.try_consume(2.0, 1.0).is_ok());
    }

    #[test]
    fn limiter_per_ip_independent() {
        let l = RateLimiter::new(RateLimitConfig {
            enabled: true,
            per_ip_capacity: 2.0,
            per_ip_refill_per_sec: 0.1,
            per_token_capacity: 100.0,
            per_token_refill_per_sec: 10.0,
        });
        assert!(l.check("ip-a", false).is_ok());
        assert!(l.check("ip-a", false).is_ok());
        assert!(l.check("ip-a", false).is_err());
        // ip-b 独立
        assert!(l.check("ip-b", false).is_ok());
    }
}

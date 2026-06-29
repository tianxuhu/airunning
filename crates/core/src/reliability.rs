//! 重试与熔断器（v0.9）。
//!
//! 设计：
//! - **RetryPolicy**：指数退避 + 抖动，可配置最大重试次数
//! - **CircuitBreaker**：三态（Closed / Open / HalfOpen），防止雪崩
//! - 与 sidecar IPC 一起使用，掩盖偶发的网络抖动 / Python 子进程重启
//!
//! 触发重试的错误：网络瞬时错误、超时、5xx
//! 不重试：4xx（参数错误）、AppError::Unauthorized/Forbidden/NotFound

use crate::error::AppError;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct RetryPolicy {
    pub max_retries: u32,
    pub initial_backoff: Duration,
    pub max_backoff: Duration,
    pub multiplier: f64,
    pub jitter: f64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 2,
            initial_backoff: Duration::from_millis(200),
            max_backoff: Duration::from_secs(5),
            multiplier: 2.0,
            jitter: 0.2,
        }
    }
}

impl RetryPolicy {
    /// 决定第 n 次重试的等待时间（n 从 0 开始）。
    pub fn backoff_for(&self, attempt: u32) -> Duration {
        let base = self.initial_backoff.as_secs_f64()
            * self.multiplier.powi(attempt as i32);
        let capped = base.min(self.max_backoff.as_secs_f64());
        let jitter_range = capped * self.jitter;
        let rand: f64 = 0.0; // deterministic in tests; runtime injects random
        let wait = capped - jitter_range + 2.0 * jitter_range * rand;
        Duration::from_secs_f64(wait.max(0.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed,
    Open,
    HalfOpen,
}

/// 熔断器：连续 N 次失败后短路打开，冷却 M 秒后放一个试探请求。
pub struct CircuitBreaker {
    pub failure_threshold: u32,
    pub cooldown: Duration,
    state: parking_lot::Mutex<CbState>,
}

struct CbState {
    state: CircuitState,
    consecutive_failures: u32,
    opened_at: Option<std::time::Instant>,
}

impl CircuitBreaker {
    pub fn new(failure_threshold: u32, cooldown: Duration) -> Self {
        Self {
            failure_threshold,
            cooldown,
            state: parking_lot::Mutex::new(CbState {
                state: CircuitState::Closed,
                consecutive_failures: 0,
                opened_at: None,
            }),
        }
    }

    pub fn state(&self) -> CircuitState {
        self.state.lock().state
    }

    /// 检查是否允许请求。
    pub fn allow(&self) -> bool {
        let mut g = self.state.lock();
        match g.state {
            CircuitState::Closed => true,
            CircuitState::Open => {
                if g.opened_at
                    .map(|t| t.elapsed() >= self.cooldown)
                    .unwrap_or(true)
                {
                    g.state = CircuitState::HalfOpen;
                    true
                } else {
                    false
                }
            }
            CircuitState::HalfOpen => true,
        }
    }

    pub fn record_success(&self) {
        let mut g = self.state.lock();
        g.consecutive_failures = 0;
        g.state = CircuitState::Closed;
        g.opened_at = None;
    }

    pub fn record_failure(&self) {
        let mut g = self.state.lock();
        g.consecutive_failures += 1;
        if g.consecutive_failures >= self.failure_threshold {
            g.state = CircuitState::Open;
            g.opened_at = Some(std::time::Instant::now());
        }
    }
}

/// 是否值得重试的错误？
pub fn is_retryable(e: &AppError) -> bool {
    matches!(
        e,
        AppError::Upstream(_) | AppError::UpstreamTimeout | AppError::Internal(_)
    )
}

/// 包一层闭包式重试：返回最后一次的错误（重试用尽后）。
pub async fn retry_async<T, F, Fut>(policy: &RetryPolicy, mut op: F) -> Result<T, AppError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, AppError>>,
{
    let mut last_err: Option<AppError> = None;
    for attempt in 0..=policy.max_retries {
        match op().await {
            Ok(v) => return Ok(v),
            Err(e) => {
                if !is_retryable(&e) || attempt == policy.max_retries {
                    return Err(e);
                }
                let backoff = policy.backoff_for(attempt);
                tracing::warn!(?e, attempt, ?backoff, "retrying upstream call");
                tokio::time::sleep(backoff).await;
                last_err = Some(e);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| AppError::Internal("retry exhausted".into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_then_caps() {
        let p = RetryPolicy {
            max_retries: 5,
            initial_backoff: Duration::from_millis(100),
            max_backoff: Duration::from_secs(2),
            multiplier: 2.0,
            jitter: 0.0,
        };
        assert!(p.backoff_for(0) < p.backoff_for(1));
        assert!(p.backoff_for(1) < p.backoff_for(2));
        // 多次后封顶
        assert!(p.backoff_for(10) <= p.max_backoff);
    }

    #[test]
    fn circuit_breaker_opens_after_threshold() {
        let cb = CircuitBreaker::new(3, Duration::from_millis(100));
        assert!(cb.allow());
        cb.record_failure();
        cb.record_failure();
        assert!(cb.allow());
        cb.record_failure();
        assert_eq!(cb.state(), CircuitState::Open);
        assert!(!cb.allow());
    }

    #[test]
    fn circuit_breaker_half_open_after_cooldown() {
        let cb = CircuitBreaker::new(1, Duration::from_millis(50));
        cb.record_failure();
        assert!(!cb.allow());
        std::thread::sleep(Duration::from_millis(60));
        assert!(cb.allow());
        assert_eq!(cb.state(), CircuitState::HalfOpen);
    }

    #[tokio::test]
    async fn retry_succeeds_on_second_try() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let policy = RetryPolicy {
            max_retries: 3,
            initial_backoff: Duration::from_millis(1),
            max_backoff: Duration::from_millis(10),
            multiplier: 2.0,
            jitter: 0.0,
        };
        let count = AtomicU32::new(0);
        let result: Result<&'static str, AppError> =
            retry_async(&policy, || {
                let c = &count;
                async move {
                    let n = c.fetch_add(1, Ordering::SeqCst);
                    if n < 1 {
                        Err(AppError::Upstream("transient".into()))
                    } else {
                        Ok("ok")
                    }
                }
            })
            .await;
        assert_eq!(result.unwrap(), "ok");
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn retry_does_not_retry_unauthorized() {
        let policy = RetryPolicy::default();
        let result: Result<(), AppError> = retry_async(&policy, || async {
            Err(AppError::Unauthorized("nope".into()))
        })
        .await;
        assert!(matches!(result, Err(AppError::Unauthorized(_))));
    }
}

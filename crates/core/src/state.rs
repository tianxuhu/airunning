//! 进程内共享状态。

use crate::cache::{new_shared_cache, SharedCache};
use crate::config::AppConfig;
use crate::ipc::SidecarClient;
use crate::middleware::ratelimit::RateLimiter;
use crate::reliability::{CircuitBreaker, RetryPolicy};
use crate::tools::ToolRegistry;
use std::sync::Arc;
use std::time::Duration;

/// 通过 `axum::extract::State` 在所有 handler 间共享。
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<AppConfig>,
    pub sidecar: Arc<SidecarClient>,
    /// 内置工具注册表（v0.4 Agent 循环用）。
    pub tools: Arc<ToolRegistry>,
    /// 速率限制器（v0.8）。`None` 表示完全关闭。
    pub rate_limiter: Option<Arc<RateLimiter>>,
    /// Prompt LRU 缓存（v0.9）。
    pub cache: Option<SharedCache>,
    /// 与 sidecar 通信的重试策略。
    pub retry_policy: RetryPolicy,
    /// 与 sidecar 通信的熔断器。
    pub circuit_breaker: Arc<CircuitBreaker>,
    pub started_at: chrono::DateTime<chrono::Utc>,
}

impl AppState {
    pub fn new(config: AppConfig, sidecar: SidecarClient) -> Self {
        let rate_limiter = if config.server.rate_limit.enabled {
            Some(Arc::new(RateLimiter::new(
                config.server.rate_limit.clone(),
            )))
        } else {
            None
        };
        let cache = if config.runtime.cache_capacity_bytes > 0 {
            Some(new_shared_cache(
                std::num::NonZeroUsize::new(config.runtime.cache_capacity_bytes).unwrap(),
            ))
        } else {
            None
        };
        let circuit_breaker = Arc::new(CircuitBreaker::new(5, Duration::from_secs(30)));
        Self {
            config: Arc::new(config),
            sidecar: Arc::new(sidecar),
            tools: Arc::new(ToolRegistry::new()),
            rate_limiter,
            cache,
            retry_policy: RetryPolicy::default(),
            circuit_breaker,
            started_at: chrono::Utc::now(),
        }
    }
}

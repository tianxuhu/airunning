//! Prometheus 指标。

use prometheus::{
    register_int_counter, register_int_gauge, register_histogram, IntCounter, IntGauge, Histogram,
    Registry, TextEncoder, Encoder,
};
use std::sync::OnceLock;

static REGISTRY: OnceLock<Registry> = OnceLock::new();

pub struct Metrics {
    pub requests_total: IntCounter,
    pub active_requests: IntGauge,
    pub request_duration: Histogram,
    pub tokens_generated: IntCounter,
    pub model_loads: IntCounter,
}

static METRICS: OnceLock<Metrics> = OnceLock::new();

pub fn metrics() -> &'static Metrics {
    METRICS.get_or_init(|| {
        let registry = REGISTRY.get_or_init(Registry::new);

        let requests_total = register_int_counter!(
            "airunning_requests_total",
            "Total number of requests"
        )
        .unwrap();

        let active_requests = register_int_gauge!(
            "airunning_active_requests",
            "Number of currently active requests"
        )
        .unwrap();

        let request_duration = register_histogram!(
            "airunning_request_duration_seconds",
            "Request duration in seconds",
            vec![0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0]
        )
        .unwrap();

        let tokens_generated = register_int_counter!(
            "airunning_tokens_generated_total",
            "Total tokens generated"
        )
        .unwrap();

        let model_loads = register_int_counter!(
            "airunning_model_loads_total",
            "Total model loads"
        )
        .unwrap();

        registry.register(Box::new(requests_total.clone())).ok();
        registry.register(Box::new(active_requests.clone())).ok();
        registry.register(Box::new(request_duration.clone())).ok();
        registry.register(Box::new(tokens_generated.clone())).ok();
        registry.register(Box::new(model_loads.clone())).ok();

        Metrics {
            requests_total,
            active_requests,
            request_duration,
            tokens_generated,
            model_loads,
        }
    })
}

/// 渲染 `/metrics` 响应体。
pub fn render() -> Vec<u8> {
    let registry = REGISTRY.get_or_init(Registry::new);
    let encoder = TextEncoder::new();
    let mut buf = Vec::new();
    let mf = registry.gather();
    encoder.encode(&mf, &mut buf).unwrap_or_else(|e| {
        tracing::warn!("encode metrics failed: {e}");
    });
    buf
}

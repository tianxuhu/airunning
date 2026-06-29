//! 日志与指标初始化。
//!
//! v0.8 关键升级：
//! - 支持 `LOG_FORMAT=json` 输出结构化 JSON 日志
//! - 默认仍是 `compact` 人类可读格式
//! - 通过 `RUST_LOG` 或 `log_level` 字段控制级别

use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

/// 初始化 tracing。
///
/// - `level`     ：兜底 filter，例如 `info` / `airunning_core=debug,info`
/// - `json`      ：是否输出 JSON（true = 结构化；false = 人类可读）
pub fn init_with_format(level: &str, json: bool) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(level));

    if json {
        tracing_subscriber::registry()
            .with(filter)
            .with(
                fmt::layer()
                    .json()
                    .with_current_span(true)
                    .with_span_list(false)
                    .with_target(true)
                    .with_thread_ids(false)
                    .with_line_number(false)
                    .with_file(false),
            )
            .init();
    } else {
        tracing_subscriber::registry()
            .with(filter)
            .with(
                fmt::layer()
                    .with_target(true)
                    .with_thread_ids(false)
                    .with_line_number(false),
            )
            .init();
    }
}

/// 便捷入口：默认人类可读格式。
pub fn init(level: &str) {
    let json = std::env::var("AIRUNNING_LOG_FORMAT")
        .map(|v| v.eq_ignore_ascii_case("json"))
        .unwrap_or(false);
    init_with_format(level, json);
}

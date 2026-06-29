//! AIRunning 核心库。
//!
//! 模块组织：
//! - `config`    ：配置加载与默认值
//! - `error`     ：统一错误类型
//! - `telemetry` ：日志与指标
//! - `state`     ：进程内共享状态
//! - `sidecar`   ：Python 推理子进程管理
//! - `ipc`       ：与 sidecar 的 HTTP 客户端
//! - `auth`      ：API Key 鉴权
//! - `router`    ：axum 路由注册
//! - `server`    ：HTTP 服务启动
//! - `adapters`  ：OpenAI / Ollama / Anthropic / Gemini 协议适配

pub mod adapters;
pub mod agent;
pub mod auth;
pub mod cache;
pub mod config;
pub mod error;
pub mod ipc;
pub mod metrics;
pub mod middleware;
pub mod prewarm;
pub mod reliability;
pub mod router;
pub mod server;
pub mod sidecar;
pub mod state;
pub mod telemetry;
pub mod tools;

pub use config::AppConfig;
pub use error::{AppError, AppResult};

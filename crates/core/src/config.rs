//! 配置加载：使用 `config` crate 解析 YAML，提供默认值。

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub server: ServerConfig,
    pub runtime: RuntimeConfig,
    pub sidecar: SidecarConfig,
    pub storage: StorageConfig,
    #[serde(default)]
    pub mirrors: MirrorsConfig,
    #[serde(default = "default_log_level")]
    pub log_level: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub cors: Vec<String>,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub tls: TlsConfig,
    /// v0.8 引入：速率限制配置。
    #[serde(default = "default_rate_limit")]
    pub rate_limit: RateLimitConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateLimitConfig {
    /// 全局开关；false 时限流中间件直接放行。
    pub enabled: bool,
    /// 匿名（per-IP）令牌桶容量。
    pub per_ip_capacity: f64,
    /// 匿名令牌每秒补充速率。
    pub per_ip_refill_per_sec: f64,
    /// 已鉴权（per-token）令牌桶容量。
    pub per_token_capacity: f64,
    /// 已鉴权令牌每秒补充速率。
    pub per_token_refill_per_sec: f64,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        default_rate_limit()
    }
}

fn default_rate_limit() -> RateLimitConfig {
    // 保守默认：匿名 60 burst / 5 rps，鉴权 600 burst / 30 rps
    RateLimitConfig {
        enabled: true,
        per_ip_capacity: 60.0,
        per_ip_refill_per_sec: 5.0,
        per_token_capacity: 600.0,
        per_token_refill_per_sec: 30.0,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AuthConfig {
    pub enabled: bool,
    #[serde(default)]
    pub keys: Vec<ApiKeyEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyEntry {
    pub name: String,
    pub value: String,
    #[serde(default = "default_scopes")]
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TlsConfig {
    pub enabled: bool,
    #[serde(default)]
    pub cert: String,
    #[serde(default)]
    pub key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeConfig {
    pub default_model: String,
    pub max_concurrent_per_model: u32,
    pub model_idle_timeout: u64,
    pub backend: String,
    pub gpu_layers: i32,
    pub context_length: u32,
    /// v0.9：启动时预热的模型列表；留空表示不预热。
    #[serde(default)]
    pub prewarm_models: Vec<String>,
    /// v0.9：prompt LRU 缓存字节容量；0 = 关闭。
    #[serde(default = "default_cache_capacity")]
    pub cache_capacity_bytes: usize,
}

fn default_cache_capacity() -> usize {
    64 * 1024 * 1024 // 64 MiB
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SidecarConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub auto_start: bool,
    pub python_path: String,
    pub start_timeout: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageConfig {
    pub models_dir: String,
    pub cache_dir: String,
    pub log_dir: String,
    pub db_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MirrorsConfig {
    #[serde(default)]
    pub huggingface: String,
    #[serde(default)]
    pub hf_mirror: String,
    #[serde(default)]
    pub modelscope: String,
}

fn default_log_level() -> String {
    "info".to_string()
}

fn default_scopes() -> Vec<String> {
    vec!["*".to_string()]
}

impl AppConfig {
    /// 从指定 YAML 文件加载配置；解析失败时返回 anyhow::Error。
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path_ref = path.as_ref();
        let s = std::fs::read_to_string(path_ref)
            .with_context(|| format!("read config file: {}", path_ref.display()))?;
        let cfg: AppConfig = serde_yaml::from_str(&s)
            .with_context(|| format!("parse config file: {}", path_ref.display()))?;
        Ok(cfg)
    }

    /// 展开路径中的 `~` 为主目录。
    pub fn expand_paths(&mut self) {
        self.storage.models_dir = expand_tilde(&self.storage.models_dir);
        self.storage.cache_dir = expand_tilde(&self.storage.cache_dir);
        self.storage.log_dir = expand_tilde(&self.storage.log_dir);
        self.storage.db_path = expand_tilde(&self.storage.db_path);
    }

    /// sidecar 完整 URL。
    pub fn sidecar_url(&self) -> String {
        format!("http://{}:{}", self.sidecar.host, self.sidecar.port)
    }
}

fn expand_tilde(p: &str) -> String {
    if let Some(stripped) = p.strip_prefix("~/") {
        if let Some(home) = home_dir() {
            return home.join(stripped).to_string_lossy().to_string();
        }
    }
    p.to_string()
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var("USERPROFILE").ok().map(PathBuf::from)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("HOME").ok().map(PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
server:
  host: 127.0.0.1
  port: 11434
runtime:
  default_model: qwen2.5:0.5b-instruct-q4_K_M
  max_concurrent_per_model: 4
  model_idle_timeout: 300
  backend: auto
  gpu_layers: -1
  context_length: 4096
sidecar:
  enabled: true
  host: 127.0.0.1
  port: 11435
  auto_start: true
  python_path: python
  start_timeout: 60
storage:
  models_dir: ~/.airunning/models
  cache_dir: ~/.airunning/cache
  log_dir: ~/.airunning/logs
  db_path: ~/.airunning/airunning.db
log_level: info
"#;
    #[test]
    fn parse_minimal_config() {
        let cfg: AppConfig = serde_yaml::from_str(SAMPLE).expect("parse sample yaml");
        assert_eq!(cfg.server.host, "127.0.0.1");
        assert_eq!(cfg.server.port, 11434);
        assert_eq!(cfg.runtime.context_length, 4096);
        assert!(cfg.server.cors.is_empty());
        assert!(!cfg.server.auth.enabled);
        assert_eq!(cfg.sidecar_url(), "http://127.0.0.1:11435");
        // v0.8 默认 rate_limit 必须兜底
        assert!(cfg.server.rate_limit.enabled);
        assert_eq!(cfg.server.rate_limit.per_ip_capacity, 60.0);
        assert_eq!(cfg.server.rate_limit.per_token_refill_per_sec, 30.0);
    }

    #[test]
    fn expand_paths_with_tilde() {
        let mut cfg: AppConfig = serde_yaml::from_str(SAMPLE).unwrap();
        cfg.expand_paths();
        // tilde 必须被展开为绝对路径
        assert!(!cfg.storage.models_dir.starts_with("~"));
    }

    #[test]
    fn parse_rate_limit_override() {
        let yaml = r#"
server:
  host: 0.0.0.0
  port: 11434
  rate_limit:
    enabled: true
    per_ip_capacity: 10
    per_ip_refill_per_sec: 1
    per_token_capacity: 100
    per_token_refill_per_sec: 10
runtime:
  default_model: x
  max_concurrent_per_model: 1
  model_idle_timeout: 60
  backend: auto
  gpu_layers: -1
  context_length: 1024
sidecar:
  enabled: true
  host: 127.0.0.1
  port: 11435
  auto_start: true
  python_path: python
  start_timeout: 30
storage:
  models_dir: /tmp/m
  cache_dir: /tmp/c
  log_dir: /tmp/l
  db_path: /tmp/d
"#;
        let cfg: AppConfig = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(cfg.server.rate_limit.per_ip_capacity, 10.0);
        assert_eq!(cfg.server.rate_limit.per_token_capacity, 100.0);
    }
}

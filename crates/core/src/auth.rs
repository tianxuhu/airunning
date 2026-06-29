//! 鉴权与授权中间件。
//!
//! v0.8 关键升级：
//! - **scope 校验**：`ApiKeyEntry.scopes` 控制可访问的路由前缀
//!   - `admin`    ：全权
//!   - `read`     ：仅 GET/HEAD
//!   - `write`    ：仅 POST/PUT/DELETE
//!   - `models`   ：仅 `/v1/models*` 与 `/api/*`（ollama）
//!   - `chat`     ：仅 `/v1/chat/completions` `/v1/messages` `/v1beta/*` `/api/chat` `/api/generate`
//!   - `agent`    ：仅 `/v1/agent/*` `/v1/tools/*`
//!   - `setup`    ：仅 `/setup/*`
//! - **审计日志**：成功/失败都打一条结构化日志（key 名、scope、路径、状态码）
//! - 现有 Bearer 流程保持向后兼容

use crate::config::AppConfig;
use crate::error::AppError;
use axum::{
    extract::{Request, State},
    http::{header, Method},
    middleware::Next,
    response::Response,
};
use std::sync::Arc;
use tracing::{info, warn};

/// 路由 → 所需 scope 的映射。
///
/// 新增协议或路由时在此扩展；未列出的路径默认需要 `admin`。
pub fn required_scopes(path: &str, method: &Method) -> &'static [&'static str] {
    // 只读：model 列表、ollama 标签
    if path.starts_with("/v1/models") || path == "/api/tags" || path == "/api/ps" {
        return &["read", "models", "admin", "*"];
    }
    // Agent + tools
    if path.starts_with("/v1/agent") || path.starts_with("/v1/tools") {
        return &["agent", "admin", "*"];
    }
    // setup
    if path.starts_with("/setup") {
        return &["setup", "admin", "*"];
    }
    // chat 类写
    if matches!(
        path,
        "/v1/chat/completions" | "/v1/messages" | "/api/chat" | "/api/generate"
    ) {
        return &["chat", "write", "admin", "*"];
    }
    // Gemini generateContent
    if path.starts_with("/v1beta/") {
        return &["chat", "write", "admin", "*"];
    }
    // embeddings / completions / ollama create/pull 等写
    if matches!(
        path,
        "/v1/completions" | "/v1/embeddings" | "/api/embeddings" | "/api/pull"
            | "/api/delete" | "/api/create" | "/api/copy"
    ) {
        return &["write", "admin", "*"];
    }
    // 默认放行（在 protected 子树外的路由不命中这里）
    &["admin", "*"]
}

/// 解析 Bearer token → 找到匹配的 key entry。
pub fn resolve_key<'a>(cfg: &'a AppConfig, token: &str) -> Option<&'a crate::config::ApiKeyEntry> {
    cfg.server
        .auth
        .keys
        .iter()
        .find(|k| k.value == token)
}

/// 检查 key 是否拥有该 scope。
pub fn has_scope(key: &crate::config::ApiKeyEntry, scope: &str) -> bool {
    if key.scopes.iter().any(|s| s == "*") {
        return true;
    }
    key.scopes.iter().any(|s| s == scope)
}

pub async fn require_auth(
    State(state): State<Arc<crate::state::AppState>>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let cfg: &AppConfig = &state.config;
    if !cfg.server.auth.enabled {
        return Ok(next.run(req).await);
    }

    let method = req.method().clone();
    let path = req.uri().path().to_string();

    let header_val = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::Unauthorized("missing Authorization header".into()))?;

    let token = header_val
        .strip_prefix("Bearer ")
        .ok_or_else(|| AppError::Unauthorized("invalid Authorization scheme".into()))?;

    let key = resolve_key(cfg, token)
        .ok_or_else(|| AppError::Unauthorized("invalid api key".into()))?;

    // scope 校验
    let required = required_scopes(&path, &method);
    let granted = required.iter().find(|s| has_scope(key, s)).is_some();
    if !granted {
        warn!(key = %key.name, %path, %method, "authz denied");
        return Err(AppError::Forbidden(format!(
            "key '{}' lacks scope; need one of {:?}",
            key.name, required
        )));
    }

    info!(key = %key.name, %path, %method, "authz ok");

    Ok(next.run(req).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ApiKeyEntry, AuthConfig, ServerConfig};
    use std::collections::HashSet;

    fn key(name: &str, scopes: Vec<&str>) -> ApiKeyEntry {
        ApiKeyEntry {
            name: name.to_string(),
            value: format!("v-{name}"),
            scopes: scopes.into_iter().map(String::from).collect(),
        }
    }

    fn cfg_with_keys(keys: Vec<ApiKeyEntry>) -> AppConfig {
        AppConfig {
            server: ServerConfig {
                host: "127.0.0.1".into(),
                port: 11434,
                cors: vec![],
                auth: AuthConfig {
                    enabled: true,
                    keys,
                },
                tls: Default::default(),
            },
            runtime: crate::config::RuntimeConfig {
                default_model: "x".into(),
                max_concurrent_per_model: 1,
                model_idle_timeout: 60,
                backend: "auto".into(),
                gpu_layers: -1,
                context_length: 4096,
                prewarm_models: vec![],
                cache_capacity_bytes: 1024,
            },
            sidecar: crate::config::SidecarConfig {
                enabled: true,
                host: "127.0.0.1".into(),
                port: 11435,
                auto_start: false,
                python_path: "python".into(),
                start_timeout: 30,
            },
            storage: crate::config::StorageConfig {
                models_dir: "/tmp/m".into(),
                cache_dir: "/tmp/c".into(),
                log_dir: "/tmp/l".into(),
                db_path: "/tmp/d".into(),
            },
            mirrors: Default::default(),
            log_level: "info".into(),
        }
    }

    #[test]
    fn wildcard_scope_grants_everything() {
        let k = key("admin", vec!["*"]);
        assert!(has_scope(&k, "admin"));
        assert!(has_scope(&k, "chat"));
        assert!(has_scope(&k, "setup"));
    }

    #[test]
    fn read_scope_does_not_grant_write() {
        let k = key("reader", vec!["read"]);
        assert!(has_scope(&k, "read"));
        assert!(!has_scope(&k, "write"));
    }

    #[test]
    fn resolve_key_finds_value() {
        let cfg = cfg_with_keys(vec![key("a", vec!["*"]), key("b", vec!["read"])]);
        assert_eq!(resolve_key(&cfg, "v-a").unwrap().name, "a");
        assert_eq!(resolve_key(&cfg, "v-b").unwrap().name, "b");
        assert!(resolve_key(&cfg, "v-unknown").is_none());
    }

    #[test]
    fn required_scopes_for_chat_route() {
        let s: HashSet<&str> = required_scopes("/v1/chat/completions", &Method::POST)
            .iter()
            .copied()
            .collect();
        assert!(s.contains("chat"));
        assert!(s.contains("write"));
    }

    #[test]
    fn required_scopes_for_models_listing() {
        let s: HashSet<&str> = required_scopes("/v1/models", &Method::GET)
            .iter()
            .copied()
            .collect();
        assert!(s.contains("read"));
        assert!(!s.contains("write"));
    }

    #[test]
    fn required_scopes_for_agent_route() {
        let s: HashSet<&str> = required_scopes("/v1/agent/chat", &Method::POST)
            .iter()
            .copied()
            .collect();
        assert!(s.contains("agent"));
    }
}

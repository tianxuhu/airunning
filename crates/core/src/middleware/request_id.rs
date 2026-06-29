//! 请求 ID 中间件。
//!
//! v0.8 关键升级：
//! - 接收 `x-request-id`（若客户端提供），否则生成 UUID v4
//! - 注入 response header `x-request-id`
//! - 把 ID 通过 `tracing::Span` 传递，方便日志聚合

use axum::{
    extract::Request,
    http::{HeaderName, HeaderValue},
    middleware::Next,
    response::Response,
};
use tracing::Instrument;
use uuid::Uuid;

pub const X_REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

pub async fn request_id(req: Request, next: Next) -> Response {
    let id = req
        .headers()
        .get(&X_REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let id_for_span = id.clone();
    let span = tracing::info_span!(
        "http",
        request_id = %id_for_span,
        method = %method,
        path = %path,
    );

    let mut resp = async move { next.run(req).await }
        .instrument(span)
        .await;

    if let Ok(hv) = HeaderValue::from_str(&id) {
        resp.headers_mut().insert(X_REQUEST_ID.clone(), hv);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn generates_id_when_absent() {
        use axum::{
            body::Body,
            http::Request as HttpRequest,
            routing::get,
            Router,
        };
        async fn echo() -> &'static str {
            "ok"
        }
        let app = Router::new().route("/", get(echo)).layer(axum::middleware::from_fn(request_id));
        let resp = app
            .oneshot(HttpRequest::builder().body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(resp.headers().contains_key(X_REQUEST_ID.clone()));
    }
}

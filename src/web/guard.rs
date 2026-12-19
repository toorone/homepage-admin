//! Request guards.
//!
//! - [`host_guard`]: every request needs a `Host` in `ALLOWED_HOSTS`. This
//!   defeats DNS rebinding, where a hostile page reaches us under its own name.
//! - [`guard`]: non-GET requests need `HX-Request: true` and an origin that is
//!   in `ALLOWED_ORIGINS` or, when that is unset, whose host is in `ALLOWED_HOSTS`.

use super::AppState;
use axum::extract::{Request, State};
use axum::http::{header, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

fn refuse() -> Response {
    (StatusCode::FORBIDDEN, "cross-site request refused").into_response()
}

fn host_allowed(allowed: &[String], host: &str) -> bool {
    allowed.iter().any(|a| a.eq_ignore_ascii_case(host))
}

/// `scheme://host[:port]` of a URL, if it has one.
fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    if scheme.is_empty() || host.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host}"))
}

/// Forbid embedding in a frame, on every response.
pub async fn no_framing(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert(
        header::X_FRAME_OPTIONS,
        header::HeaderValue::from_static("DENY"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        header::HeaderValue::from_static("frame-ancestors 'none'"),
    );
    resp
}

pub async fn host_guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    // The container healthcheck connects by IP and has no allowed Host; /healthz
    // reveals nothing, so it alone is exempt.
    if req.uri().path() == "/healthz" && matches!(*req.method(), Method::GET | Method::HEAD) {
        return next.run(req).await;
    }
    // HTTP/2 carries the host as `:authority` (the URI's authority), not a Host header.
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .or_else(|| req.uri().authority().map(|a| a.as_str()));
    let ok = host.is_some_and(|h| host_allowed(&st.store.config().allowed_hosts, h));
    if !ok {
        return (StatusCode::FORBIDDEN, "host not allowed").into_response();
    }
    next.run(req).await
}

pub async fn guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if matches!(*req.method(), Method::GET | Method::HEAD) {
        return next.run(req).await;
    }
    let h = req.headers();
    let get = |k: header::HeaderName| h.get(k).and_then(|v| v.to_str().ok());
    if h.get("hx-request").and_then(|v| v.to_str().ok()) != Some("true") {
        return refuse();
    }
    let origin = get(header::ORIGIN)
        .filter(|o| *o != "null")
        .map(str::to_string)
        .or_else(|| get(header::REFERER).and_then(origin_of));
    let Some(origin) = origin else {
        return refuse();
    };
    let cfg = st.store.config();
    let ok = if cfg.allowed_origins.is_empty() {
        let host = origin.split_once("://").map(|(_, h)| h).unwrap_or("");
        let host = host.trim_end_matches('/');
        !host.is_empty() && host_allowed(&cfg.allowed_hosts, host)
    } else {
        let o = origin.trim_end_matches('/');
        cfg.allowed_origins
            .iter()
            .any(|a| a.trim_end_matches('/') == o)
    };
    if !ok {
        return refuse();
    }
    next.run(req).await
}

mod common;
use axum::http::StatusCode;
use common::*;

const SVC: &str = "- Media:\n    - S:\n        href: http://s\n";

fn hx(host: &'static str, origin: &'static str) -> Vec<(&'static str, &'static str)> {
    vec![("HX-Request", "true"), ("Host", host), ("Origin", origin)]
}

#[tokio::test]
async fn get_with_disallowed_host_is_refused() {
    let t = test_app(&[("services.yaml", SVC)], &[]);
    for uri in [
        "/services",
        "/history/services.yaml/x/diff",
        "/assets/htmx.min.js",
        "/no-such-page",
    ] {
        let (s, _, body) = request(&t.app, "GET", uri, &[("Host", "evil.example:3001")]).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{uri}");
        assert!(body.contains("host not allowed"), "{uri}: {body}");
    }
}

#[tokio::test]
async fn get_without_host_is_refused() {
    let t = test_app(&[("services.yaml", SVC)], &[]);
    let (s, _, _) = request(&t.app, "GET", "/services", &[]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn host_compare_is_case_insensitive() {
    let t = test_app(&[("services.yaml", SVC)], &[]);
    let (s, _, _) = request(&t.app, "GET", "/services", &[("Host", "TEST")]).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn host_port_mismatch_is_refused() {
    let t = test_app(&[("services.yaml", SVC)], &[]);
    let (s, _, _) = request(&t.app, "GET", "/services", &[("Host", "test:3001")]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn rebinding_post_is_refused() {
    // A rebound page: Host and Origin agree, but neither is ours.
    let t = test_app(&[("services.yaml", SVC)], &[]);
    let before = read(&t, "services.yaml");
    let (s, _, _) = post_raw(
        &t.app,
        "/groups/tab",
        &hx("evil.example:3001", "http://evil.example:3001"),
        &[("path", "0"), ("tab", "x")],
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn origin_host_must_be_allowed() {
    let t = test_app(&[], &[]);
    // Host is fine, Origin is a different host.
    let (s, _, _) = post_raw(
        &t.app,
        "/services/move",
        &hx("test", "http://evil.example"),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Origin port mismatch.
    let (s, _, _) = post_raw(
        &t.app,
        "/services/move",
        &hx("test", "http://test:3001"),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn origin_may_be_any_allowed_host() {
    let t = test_app(&[], &[("ALLOWED_HOSTS", "test, Admin.Lan")]);
    let (s, _, _) = post_raw(
        &t.app,
        "/services/move",
        &hx("test", "https://admin.lan"),
        &[],
    )
    .await;
    assert_ne!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn referer_only_is_accepted() {
    let t = test_app(&[], &[]);
    let (s, _, _) = post_raw(
        &t.app,
        "/services/move",
        &[
            ("HX-Request", "true"),
            ("Host", "test"),
            ("Referer", "http://test/services?x=1"),
        ],
        &[],
    )
    .await;
    assert_ne!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn neither_origin_nor_referer_is_refused() {
    let t = test_app(&[], &[]);
    let (s, _, _) = post_raw(
        &t.app,
        "/services/move",
        &[("HX-Request", "true"), ("Host", "test")],
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn put_and_delete_need_hx_request() {
    let t = test_app(&[], &[]);
    for m in ["PUT", "DELETE"] {
        let (s, _, _) = request(
            &t.app,
            m,
            "/services/move",
            &[("Host", "test"), ("Origin", "http://test")],
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{m}");
    }
}

#[tokio::test]
async fn allowed_origins_must_match_when_set() {
    let t = test_app(
        &[],
        &[
            ("ALLOWED_ORIGINS", "https://admin.example"),
            ("ALLOWED_HOSTS", "internal:3001"),
        ],
    );
    let (s, _, _) = post_raw(
        &t.app,
        "/services/move",
        &hx("internal:3001", "https://other.example"),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // An allowed host as origin is not enough once ALLOWED_ORIGINS is set.
    let (s, _, _) = post_raw(
        &t.app,
        "/services/move",
        &hx("internal:3001", "http://internal:3001"),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = post_raw(
        &t.app,
        "/services/move",
        &hx("internal:3001", "https://admin.example"),
        &[],
    )
    .await;
    assert_ne!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn every_response_forbids_framing() {
    let t = test_app(&[("services.yaml", SVC)], &[]);
    for (uri, host, want) in [
        ("/services", "test", StatusCode::OK),
        ("/assets/htmx.min.js", "test", StatusCode::OK),
        ("/no-such-page", "test", StatusCode::NOT_FOUND),
        ("/healthz", "test", StatusCode::OK),
        ("/services", "evil.example", StatusCode::FORBIDDEN),
    ] {
        let (s, h, _) = request(&t.app, "GET", uri, &[("Host", host)]).await;
        assert_eq!(s, want, "{uri}");
        assert_eq!(h.get("x-frame-options").unwrap(), "DENY", "{uri}");
        assert_eq!(
            h.get("content-security-policy").unwrap(),
            "frame-ancestors 'none'",
            "{uri}"
        );
    }
}

#[tokio::test]
async fn healthz_is_open_to_any_host_and_only_it() {
    let t = test_app(&[("services.yaml", SVC)], &[]);
    for host in ["127.0.0.1:3001", "evil.example"] {
        let (s, h, body) = request(&t.app, "GET", "/healthz", &[("Host", host)]).await;
        assert_eq!(s, StatusCode::OK, "{host}");
        assert_eq!(body, "ok");
        assert!(h["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/plain"));
    }
    let (s, _, _) = request(&t.app, "GET", "/healthz", &[]).await;
    assert_eq!(s, StatusCode::OK, "no Host header at all");
    // Everything else keeps the Host guard.
    for uri in ["/services", "/healthz/x", "/healthz?x=1/../services"] {
        let (s, _, body) = request(&t.app, "GET", uri, &[("Host", "127.0.0.1:3001")]).await;
        if uri.starts_with("/healthz?") {
            assert_eq!(s, StatusCode::OK, "query string does not change the path");
        } else {
            assert_eq!(s, StatusCode::FORBIDDEN, "{uri}");
            assert!(body.contains("host not allowed"));
        }
    }
    // Writes to it are not exempt and not routed.
    let (s, _, _) = request(&t.app, "POST", "/healthz", &[("Host", "evil.example")]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn absolute_uri_authority_stands_in_for_a_missing_host_header() {
    // HTTP/2 has no Host header; the host arrives as the URI authority.
    let t = test_app(&[("services.yaml", SVC)], &[]);
    let (s, _, _) = request(&t.app, "GET", "http://test/services", &[]).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = request(&t.app, "GET", "http://TEST/services", &[]).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, body) = request(&t.app, "GET", "http://evil.example/services", &[]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(body.contains("host not allowed"));
    let (s, _, _) = request(&t.app, "GET", "http://test:3001/services", &[]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

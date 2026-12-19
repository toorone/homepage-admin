mod common;
use axum::routing::get as route_get;
use axum::Router;
use common::*;
use homepage_admin::model::services::ServicesDoc;
use homepage_admin::web::discovered::Cache;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

const SERVICES: &str = "- Media:\n    - Sonarr:\n        href: http://sonarr.lan:8989\n";

/// A throwaway Homepage: serves `body` at /api/services and counts hits.
async fn fake(body: &'static str) -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    let app = Router::new().route(
        "/api/services",
        route_get(move || {
            h.fetch_add(1, Ordering::SeqCst);
            async move { body }
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (url, hits)
}

/// GET /services until `done(body)` holds (the discovered fetch runs in the
/// background), bounded to about 3 seconds.
async fn services_until(t: &TestApp, done: impl Fn(&str) -> bool) -> String {
    for _ in 0..60 {
        let (s, _, body) = get(&t.app, "/services").await;
        assert_eq!(s, 200);
        if done(&body) {
            return body;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("condition not met in time");
}

/// Wait until the fake Homepage has been hit at least `n` times and the
/// refresh that made the hit has had time to store its result.
async fn wait_hits(hits: &AtomicUsize, n: usize) {
    for _ in 0..60 {
        if hits.load(Ordering::SeqCst) >= n {
            tokio::time::sleep(Duration::from_millis(100)).await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("no request reached the fake Homepage");
}

const API: &str = r#"[{"name":"Media","services":[
  {"name":"Sonarr","href":"http://sonarr.lan:8989","icon":"sonarr.png"},
  {"name":"Portainer","href":"https://portainer.lan:9443/x","icon":"portainer.png"}],"groups":[]}]"#;

#[tokio::test]
async fn shows_only_services_not_in_file() {
    let (url, _) = fake(API).await;
    let t = test_app(&[("services.yaml", SERVICES)], &[("HOMEPAGE_URL", &url)]);
    let body = services_until(&t, |b| b.contains("Discovered by Homepage")).await;
    assert!(body.contains("Discovered by Homepage"), "{body}");
    assert!(body.contains("Portainer"));
    assert!(body.contains("portainer.lan:9443"));
    assert!(!body.contains("/x</span>"));
    let section = body.split("Discovered by Homepage").nth(1).unwrap();
    assert!(!section.contains("Sonarr"), "{section}");
}

#[tokio::test]
async fn discovered_unreachable_is_silent() {
    let t = test_app(
        &[("services.yaml", SERVICES)],
        &[("HOMEPAGE_URL", "http://127.0.0.1:9")],
    );
    let t0 = std::time::Instant::now();
    let (s, _, body) = get(&t.app, "/services").await;
    assert_eq!(s, 200);
    assert!(t0.elapsed() < Duration::from_secs(1), "page never waits");
    assert!(!body.contains("Discovered by Homepage"));
}

#[tokio::test]
async fn discovered_junk_is_silent() {
    for junk in ["<html>", "{\"a\":1}", "[1,2,\"x\"]", "[{\"name\":3}]"] {
        let (url, hits) = fake(junk).await;
        let t = test_app(&[("services.yaml", SERVICES)], &[("HOMEPAGE_URL", &url)]);
        get(&t.app, "/services").await;
        wait_hits(&hits, 1).await;
        let (s, _, body) = get(&t.app, "/services").await;
        assert_eq!(s, 200);
        assert!(!body.contains("Discovered by Homepage"), "{junk}");
    }
}

#[tokio::test]
async fn cached_for_a_minute() {
    let (url, hits) = fake(API).await;
    let t = test_app(&[("services.yaml", SERVICES)], &[("HOMEPAGE_URL", &url)]);
    get(&t.app, "/services").await;
    services_until(&t, |b| b.contains("Discovered by Homepage")).await;
    get(&t.app, "/services").await;
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn cache_refetches_after_ttl_and_caches_failures() {
    let (url, hits) = fake(API).await;
    let doc = ServicesDoc { groups: vec![] };
    let c = Cache::with_ttl(Some(url), Duration::from_millis(150));
    assert_eq!(c.get(&doc).await.len(), 2);
    assert_eq!(c.peek(&doc).len(), 2);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    tokio::time::sleep(Duration::from_millis(200)).await;
    c.get(&doc).await;
    assert_eq!(hits.load(Ordering::SeqCst), 2);

    let (junk, jh) = fake("<html>").await;
    let c = Cache::new(Some(junk));
    assert!(c.get(&doc).await.is_empty());
    assert!(c.get(&doc).await.is_empty());
    assert_eq!(jh.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn no_homepage_url_makes_no_request() {
    let doc = ServicesDoc { groups: vec![] };
    assert!(Cache::new(None).get(&doc).await.is_empty());
}

#[tokio::test]
async fn nested_groups_and_oversize_body() {
    let nested: &'static str = r#"[{"name":"A","services":[],"groups":[{"name":"B","services":[{"name":"Deep","href":"http://deep.lan"}],"groups":[]}]}]"#;
    let (url, _) = fake(nested).await;
    let doc = ServicesDoc { groups: vec![] };
    let got = Cache::new(Some(url)).get(&doc).await;
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].group.as_str(), got[0].name.as_str()), ("B", "Deep"));

    // Valid JSON with a real service, over the cap, sent with Content-Length.
    let pad = " ".repeat(3_000_000);
    let big: &'static str = Box::leak(format!("{PORTAINER}{pad}]").into_boxed_str());
    let (url, _) = fake(big).await;
    assert!(Cache::new(Some(url)).get(&doc).await.is_empty());
    // Control: the same body well under the cap is accepted.
    let small: &'static str =
        Box::leak(format!("{PORTAINER}{}]", " ".repeat(100_000)).into_boxed_str());
    let (url, _) = fake(small).await;
    assert_eq!(Cache::new(Some(url)).get(&doc).await.len(), 1);
}

#[tokio::test]
async fn read_only_rows_have_no_actions() {
    let (url, _) = fake(API).await;
    let t = test_app(&[("services.yaml", SERVICES)], &[("HOMEPAGE_URL", &url)]);
    let body = services_until(&t, |b| b.contains("class=\"found\"")).await;
    let section = body
        .split("<section class=\"found\"")
        .nth(1)
        .expect("section")
        .split("</section>")
        .next()
        .unwrap();
    assert!(!section.contains("hx-post"), "{section}");
    assert!(!section.contains("hx-get"));
    assert!(!section.contains("class=\"handle\""));
    assert!(!section.contains("class=\"items\""));
    // Outside .groups: the groups div closes before the section starts.
    let before = body.split("<section class=\"found\"").next().unwrap();
    assert!(before.trim_end().ends_with("</div>"));
}

#[tokio::test]
async fn values_are_escaped_and_mutations_reuse_cache() {
    let evil: &'static str = r#"[{"name":"<b>G</b>","services":[{"name":"<script>x</script>","href":"http://h.lan/\"onmouseover=1","icon":"\"><img src=x>"}]}]"#;
    let (url, hits) = fake(evil).await;
    let t = test_app(&[("services.yaml", SERVICES)], &[("HOMEPAGE_URL", &url)]);
    let body = services_until(&t, |b| b.contains("Discovered by Homepage")).await;
    assert!(!body.contains("<script>x"));
    assert!(!body.contains("<b>G</b>"));
    // A mutation re-renders the board from the cache without fetching.
    let h = hash(&t, "services.yaml");
    let hs = hash(&t, "settings.yaml");
    let (s, _, frag) = post(
        &t.app,
        "/groups/new",
        &[
            ("name", "Zed"),
            ("hash_services", &h),
            ("hash_settings", &hs),
            ("parent", ""),
        ],
    )
    .await;
    assert_eq!(s, 200, "{frag}");
    assert!(frag.contains("Discovered by Homepage"));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

const PORTAINER: &str =
    r#"[{"name":"Media","services":[{"name":"Portainer","href":"http://p.lan"}],"groups":[]}"#;

/// Valid JSON streamed chunked (no Content-Length): PORTAINER, `pad_kb` KB of
/// spaces in 64 KB chunks, then `]`.
async fn chunked(pad_chunks: usize) -> String {
    let app = Router::new().route(
        "/api/services",
        route_get(move || async move {
            let mut parts: Vec<&'static [u8]> = vec![PORTAINER.as_bytes()];
            parts.extend((0..pad_chunks).map(|_| &[b' '; 65536][..]));
            parts.push(b"]");
            axum::body::Body::from_stream(futures_util::stream::iter(
                parts
                    .into_iter()
                    .map(|c| Ok::<_, std::io::Error>(axum::body::Bytes::from_static(c))),
            ))
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    url
}

#[tokio::test]
async fn chunked_body_over_cap_without_content_length_is_dropped() {
    let doc = ServicesDoc { groups: vec![] };
    // Control: about 1 MB streamed is accepted, so the cap is what drops the big one.
    let got = Cache::new(Some(chunked(16).await)).get(&doc).await;
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].name, "Portainer");
    // About 3 MB streamed: valid JSON, but over the cap.
    assert!(Cache::new(Some(chunked(48).await))
        .get(&doc)
        .await
        .is_empty());
}

#[tokio::test]
async fn slow_server_gives_up_quickly() {
    let app = Router::new().route(
        "/api/services",
        route_get(|| async {
            tokio::time::sleep(Duration::from_secs(10)).await;
            "[]"
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let doc = ServicesDoc { groups: vec![] };
    let t0 = std::time::Instant::now();
    assert!(Cache::new(Some(url)).get(&doc).await.is_empty());
    assert!(t0.elapsed() < Duration::from_secs(3), "{:?}", t0.elapsed());
}

#[tokio::test]
async fn redirects_are_not_followed() {
    let (target, hits) = fake(API).await;
    let t2 = format!("{target}/api/services");
    let app = Router::new().route(
        "/api/services",
        route_get(move || {
            let t2 = t2.clone();
            async move { axum::response::Redirect::temporary(&t2) }
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let doc = ServicesDoc { groups: vec![] };
    assert!(Cache::new(Some(url)).get(&doc).await.is_empty());
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn services_page_does_not_wait_for_a_slow_homepage_and_refreshes_once() {
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    let app = Router::new().route(
        "/api/services",
        route_get(move || {
            h.fetch_add(1, Ordering::SeqCst);
            async move {
                tokio::time::sleep(Duration::from_millis(800)).await;
                API
            }
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let t = test_app(&[("services.yaml", SERVICES)], &[("HOMEPAGE_URL", &url)]);
    let t0 = std::time::Instant::now();
    for _ in 0..3 {
        let (s, _, body) = get(&t.app, "/services").await;
        assert_eq!(s, 200);
        assert!(!body.contains("Discovered by Homepage"));
    }
    assert!(
        t0.elapsed() < Duration::from_millis(600),
        "{:?}",
        t0.elapsed()
    );
    // Only one refresh was started for the three loads.
    services_until(&t, |b| b.contains("Discovered by Homepage")).await;
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn discovered_groups_carry_their_tab() {
    let api: &'static str = r#"[{"name":"Docker","services":[{"name":"Portainer","href":"http://p.lan/"}]},
      {"name":"Loose","services":[{"name":"Dozzle","href":"http://d.lan/"}]}]"#;
    let (url, _) = fake(api).await;
    let t = test_app(
        &[
            ("services.yaml", SERVICES),
            ("settings.yaml", "layout:\n  Docker:\n    tab: Ops\n"),
        ],
        &[("HOMEPAGE_URL", &url)],
    );
    let body = services_until(&t, |b| b.contains("class=\"found\"")).await;
    assert!(
        body.contains("class=\"found-group\" style=\"--cable: var(--c0)\" data-tab=\"Ops\""),
        "{body}"
    );
    assert!(body.contains("class=\"found-group\" style=\"--cable: var(--c1)\" data-tab=\"\""));
}

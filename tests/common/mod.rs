#![allow(dead_code)]
pub mod browser;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::Router;
use homepage_admin::config::AppConfig;
use homepage_admin::store::{ConfigFile, Store};
use homepage_admin::web::{self, AppState};
use http_body_util::BodyExt;
use std::collections::HashMap;
use std::sync::Arc;
use tower::ServiceExt;

pub struct TestApp {
    pub dir: tempfile::TempDir,
    pub app: Router,
    pub store: Arc<Store>,
}

pub fn test_app(files: &[(&str, &str)], env: &[(&str, &str)]) -> TestApp {
    let dir = tempfile::tempdir().unwrap();
    let cfg_dir = dir.path().join("config");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    for (name, content) in files {
        std::fs::write(cfg_dir.join(name), content).unwrap();
    }
    let mut map: HashMap<String, String> = HashMap::new();
    map.insert("CONFIG_DIR".into(), cfg_dir.to_string_lossy().into_owned());
    map.insert(
        "BACKUP_DIR".into(),
        dir.path().join("backups").to_string_lossy().into_owned(),
    );
    map.insert("ALLOWED_HOSTS".into(), "test".into());
    for (k, v) in env {
        map.insert((*k).into(), (*v).into());
    }
    let cfg = AppConfig::from_env_map(&map).unwrap();
    let store = Arc::new(Store::new(cfg));
    let app = web::app(AppState {
        store: store.clone(),
        discovered: Arc::new(homepage_admin::web::discovered::Cache::new(
            store
                .config()
                .homepage_api_url
                .clone()
                .or_else(|| store.config().homepage_url.clone()),
        )),
    });
    TestApp { dir, app, store }
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// A bodyless request with any method and exactly the given headers.
pub async fn request(
    app: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut b = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    send(app, b.body(Body::empty()).unwrap()).await
}

pub async fn get(app: &Router, uri: &str) -> (StatusCode, HeaderMap, String) {
    send(
        app,
        Request::builder()
            .uri(uri)
            .header("Host", "test")
            .body(Body::empty())
            .unwrap(),
    )
    .await
}

fn encode(form: &[(&str, &str)]) -> String {
    fn enc(s: &str) -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    }
    form.iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub async fn post_raw(
    app: &Router,
    uri: &str,
    headers: &[(&str, &str)],
    form: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut b = Request::builder()
        .method("POST")
        .uri(uri)
        .header("Content-Type", "application/x-www-form-urlencoded");
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    send(app, b.body(Body::from(encode(form))).unwrap()).await
}

pub async fn post(
    app: &Router,
    uri: &str,
    form: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    post_raw(
        app,
        uri,
        &[
            ("HX-Request", "true"),
            ("Host", "test"),
            ("Origin", "http://test"),
        ],
        form,
    )
    .await
}

fn file_of(name: &str) -> ConfigFile {
    ConfigFile::from_file_name(name).unwrap()
}

pub fn read(t: &TestApp, file: &str) -> String {
    t.store.load_raw(file_of(file)).unwrap().0
}

pub fn hash(t: &TestApp, file: &str) -> String {
    t.store.load_raw(file_of(file)).unwrap().1.to_string()
}

pub fn fixture(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/complex")
        .join(name);
    std::fs::read_to_string(p).unwrap()
}

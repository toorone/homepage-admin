mod common;
use common::*;
use homepage_admin::config::AppConfig;
use homepage_admin::update::{newer, parse_latest};
use std::collections::HashMap;

#[test]
fn newer_compares_semver() {
    assert!(newer("v2.11.0", "v2.10.0"));
    assert!(newer("v2.10.1", "v2.10.0"));
    assert!(newer("v3.0.0", "v2.10.0"));
    assert!(!newer("v2.10.0", "v2.10.0"));
    assert!(!newer("v2.9.10", "v2.10.0"));
    assert!(!newer("garbage", "v2.10.0"));
    assert!(!newer("v2.11", "v2.10.0"));
    assert!(!newer("v3.0.0-beta.1", "v2.10.0"));
    assert!(!newer("v2.11.0", "nope"));
}

#[test]
fn parses_github_release_body() {
    assert_eq!(
        parse_latest(r#"{"id":1,"tag_name":"v2.11.0","name":"x","draft":false}"#).as_deref(),
        Some("v2.11.0")
    );
    assert_eq!(parse_latest(r#"{"tag_name":"v3.0.0-rc.1"}"#), None);
    assert_eq!(parse_latest(r#"{"tag_name":"<b>"}"#), None);
    assert_eq!(parse_latest(r#"{"message":"rate limited"}"#), None);
    assert_eq!(parse_latest("not json"), None);
}

#[test]
fn update_check_env() {
    let cfg = |v: Option<&str>| {
        let mut m: HashMap<String, String> = HashMap::new();
        m.insert("ALLOWED_HOSTS".into(), "x".into());
        if let Some(v) = v {
            m.insert("UPDATE_CHECK".into(), v.into());
        }
        AppConfig::from_env_map(&m).unwrap().update_check
    };
    assert!(cfg(None));
    assert!(cfg(Some("true")));
    assert!(!cfg(Some("false")));
    assert!(!cfg(Some("0")));
    assert!(!cfg(Some("No")));
}

use homepage_admin::update::{notice_html, set_latest};
use tokio::sync::Mutex;

/// The tag is process-wide: tests that set it take this lock.
static TAG: Mutex<()> = Mutex::const_new(());

fn user_app() -> TestApp {
    let f = |n: &str| std::fs::read_to_string(format!("tests/fixtures/user/{n}")).unwrap();
    test_app(
        &[
            ("services.yaml", &f("services.yaml")),
            ("bookmarks.yaml", &f("bookmarks.yaml")),
            ("settings.yaml", &f("settings.yaml")),
        ],
        &[],
    )
}

#[tokio::test]
async fn tag_without_v_is_rejected() {
    assert!(!newer("2.11.0", "v2.10.0"));
    assert_eq!(parse_latest(r#"{"tag_name":"2.11.0"}"#), None);
    let _g = TAG.lock().await;
    set_latest(Some("2.11.0"));
    assert_eq!(notice_html(), "");
    set_latest(None);
}

#[tokio::test]
async fn banner_only_on_full_pages_and_only_when_newer() {
    let _g = TAG.lock().await;
    let t = user_app();
    set_latest(None);
    let (_, _, body) = get(&t.app, "/services").await;
    assert!(!body.contains("update-note"));

    set_latest(Some("v2.10.0"));
    let (_, _, body) = get(&t.app, "/settings").await;
    assert!(!body.contains("update-note"));
    assert!(!body.contains("Built for Homepage"));

    set_latest(Some("v2.11.0"));
    for page in ["/services", "/settings", "/history", "/bookmarks"] {
        let (_, _, body) = get(&t.app, page).await;
        assert_eq!(body.matches("update-note").count(), 1, "{page}");
        assert!(body.contains("Homepage v2.11.0 is out. This admin was built for v2.10.0: anything new it adds is kept as it is, but may not be editable here yet."), "{page}");
        assert!(body.contains("https://github.com/gethomepage/homepage/releases/tag/v2.11.0\" target=\"_blank\" rel=\"noopener\""));
        assert!(body.find("</header>").unwrap() < body.find("update-note").unwrap());
    }
    for frag in [
        "/services/board",
        "/services/edit?path=0.0",
        "/groups/settings?name=Core%20Network%20Services",
        "/bookmarks/board",
        "/tabs/new",
        "/widgets/add",
    ] {
        let (s, _, b) = get(&t.app, frag).await;
        assert!(!b.contains("update-note"), "{frag} ({s})");
    }
    let hb = hash(&t, "bookmarks.yaml");
    let hs = hash(&t, "settings.yaml");
    let (s, _, b) = post(
        &t.app,
        "/bookmarks/new",
        &[
            ("parent", "0"),
            ("name", "X"),
            ("hash_bookmarks", &hb),
            ("hash_settings", &hs),
        ],
    )
    .await;
    assert!(s.is_success(), "{s}: {b}");
    assert!(!b.contains("update-note"));
    set_latest(None);
}

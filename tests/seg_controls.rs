mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;

const SERVICES: &str = "- G:\n    - S:\n        href: http://s\n        showStats: true\n";
const SETTINGS: &str =
    "layout:\n  G:\n    style: row\n    header: false\n    initiallyCollapsed: true\n";
const DOCKER: &str =
    "secure:\n  host: dockerproxy\n  port: 443\n  protocol: https\n  swarm: true\n";

fn app() -> TestApp {
    test_app(
        &[
            ("services.yaml", SERVICES),
            ("settings.yaml", SETTINGS),
            ("docker.yaml", DOCKER),
        ],
        &[],
    )
}

fn pairs(form: &[(String, String)]) -> Vec<(&str, &str)> {
    form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
}

/// The `<input type=radio name=...>` tags of one group, as written.
fn radios<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
    let needle = format!("<input type=\"radio\" name=\"{name}\"");
    html.match_indices(&needle)
        .map(|(i, _)| &html[i..i + html[i..].find('>').unwrap()])
        .collect()
}

fn checked(html: &str, name: &str) -> Vec<String> {
    radios(html, name)
        .into_iter()
        .filter(|r| r.contains(" checked"))
        .map(|r| r.to_string())
        .collect()
}

fn values(html: &str, name: &str) -> Vec<String> {
    radios(html, name)
        .into_iter()
        .map(|r| {
            let s = r.split("value=\"").nth(1).unwrap();
            s[..s.find('"').unwrap()].to_string()
        })
        .collect()
}

#[tokio::test]
async fn group_panel_uses_segmented_choices() {
    let t = app();
    let (s, _, html) = get(&t.app, "/groups/settings?path=0").await;
    assert_eq!(s, StatusCode::OK);
    assert!(!html.contains("<select name=\"style\""), "{html}");
    assert!(!html.contains("<select name=\"header\""), "{html}");
    assert_eq!(values(&html, "style"), ["", "row", "column"]);
    assert_eq!(values(&html, "header"), ["", "true", "false"]);
    assert_eq!(values(&html, "initiallyCollapsed"), ["", "true", "false"]);
    for n in ["style", "header", "initiallyCollapsed"] {
        assert_eq!(checked(&html, n).len(), 1, "{n}");
    }
    assert!(checked(&html, "style")[0].contains("value=\"row\""));
    assert!(checked(&html, "header")[0].contains("value=\"false\""));
    assert!(html.contains("role=\"radiogroup\""));
    assert!(html.contains("Homepage default"));
}

#[tokio::test]
async fn group_panel_keeps_unknown_style() {
    let t = test_app(
        &[
            ("services.yaml", SERVICES),
            ("settings.yaml", "layout:\n  G:\n    style: grid\n"),
        ],
        &[],
    );
    let (_, _, html) = get(&t.app, "/groups/settings?path=0").await;
    assert_eq!(values(&html, "style"), ["", "row", "column", "grid"]);
    let c = checked(&html, "style");
    assert_eq!(c.len(), 1, "{c:?}");
    assert!(c[0].contains("value=\"grid\""));
}

#[tokio::test]
async fn segmented_choices_round_trip_unedited() {
    let t = app();
    for (page, post_to, file) in [
        (
            "/groups/settings?path=0",
            "/groups/settings",
            "settings.yaml",
        ),
        ("/services/edit?path=0.0", "/services/save", "services.yaml"),
        ("/docker/edit?name=secure", "/docker/edit", "docker.yaml"),
    ] {
        let before = (
            read(&t, "services.yaml"),
            read(&t, "settings.yaml"),
            read(&t, "docker.yaml"),
        );
        let (s, _, html) = get(&t.app, page).await;
        assert_eq!(s, StatusCode::OK, "{page}");
        let form = browser_form(&html);
        let (s, _, b) = post(&t.app, post_to, &pairs(&form)).await;
        assert_eq!(s, StatusCode::OK, "{page}: {b}");
        let after = (
            read(&t, "services.yaml"),
            read(&t, "settings.yaml"),
            read(&t, "docker.yaml"),
        );
        assert_eq!(before, after, "{page} changed {file}");
    }
}

#[tokio::test]
async fn service_and_docker_panels_are_segmented() {
    let t = app();
    let (_, _, html) = get(&t.app, "/services/edit?path=0.0").await;
    assert!(!html.contains("<select name=\"showStats\""));
    assert_eq!(values(&html, "showStats"), ["", "true", "false"]);
    assert!(checked(&html, "showStats")[0].contains("value=\"true\""));
    let (_, _, html) = get(&t.app, "/docker/edit?name=secure").await;
    assert!(!html.contains("<select name=\"protocol\""));
    assert!(!html.contains("<select name=\"swarm\""));
    assert_eq!(values(&html, "protocol"), ["", "http", "https"]);
    assert!(checked(&html, "protocol")[0].contains("value=\"https\""));
    assert!(checked(&html, "swarm")[0].contains("value=\"true\""));
}

#[tokio::test]
async fn settings_tri_and_short_choices_are_segmented() {
    let t = app();
    let (_, _, html) = get(&t.app, "/settings").await;
    assert_eq!(values(&html, "theme"), ["", "dark", "light"]);
    assert_eq!(values(&html, "fullWidth"), ["", "true", "false"]);
    assert_eq!(values(&html, "target"), ["", "_blank", "_self", "_top"]);
    assert!(!html.contains("<select name=\"theme\""));
    assert!(!html.contains("<select name=\"fullWidth\""));
    // long lists stay selects, with the styled class
    assert!(
        html.contains("<select class=\"select\" name=\"color\""),
        "{html}"
    );
    assert!(html.contains("<select class=\"select\" name=\"cardBlur\""));
}

#[tokio::test]
async fn settings_seg_keeps_unknown_value() {
    let t = test_app(
        &[("settings.yaml", "headerStyle: fancy\ntheme: dark\n")],
        &[],
    );
    let (_, _, html) = get(&t.app, "/settings").await;
    let c = checked(&html, "headerStyle");
    assert_eq!(c.len(), 1, "{c:?}");
    assert!(c[0].contains("value=\"fancy\""));
    let before = read(&t, "settings.yaml");
    let form = browser_form(&html);
    let (s, _, b) = post(&t.app, "/settings", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(read(&t, "settings.yaml"), before);
}

#[tokio::test]
async fn settings_seg_change_saves() {
    let t = test_app(&[("settings.yaml", "theme: dark\n")], &[]);
    let (_, _, html) = get(&t.app, "/settings").await;
    let mut form = browser_form(&html);
    form.iter_mut().find(|(k, _)| k == "theme").unwrap().1 = "light".into();
    let (s, _, b) = post(&t.app, "/settings", &pairs(&form)).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(read(&t, "settings.yaml").contains("theme: light"));
}

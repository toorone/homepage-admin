//! Golden test: opening an edit panel and saving it unedited, the way a
//! browser would, must not change the config.
mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;
use homepage_admin::yaml::{parse, Value};

fn user_fixture(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/user")
        .join(name);
    std::fs::read_to_string(p).unwrap()
}

/// `(path, name)` of every service in the (flat) fixture, and every group.
fn paths(v: &Value) -> (Vec<String>, Vec<String>) {
    let mut services = Vec::new();
    let mut groups = Vec::new();
    for (gi, g) in v.as_sequence().unwrap().iter().enumerate() {
        groups.push(gi.to_string());
        let (_, items) = g.as_mapping().unwrap().iter().next().unwrap();
        for (ii, _) in items.as_sequence().unwrap().iter().enumerate() {
            services.push(format!("{gi}.{ii}"));
        }
    }
    (services, groups)
}

async fn save_unedited(t: &TestApp, panel: &str, save: &str) {
    let (s, _, html) = get(&t.app, panel).await;
    assert_eq!(s, StatusCode::OK, "{panel}");
    let form = browser_form(&html);
    assert!(
        form.iter().any(|(k, _)| k == "hash_services"),
        "{panel}: no form found"
    );
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, h, body) = post(&t.app, save, &pairs).await;
    assert_eq!(
        s,
        StatusCode::OK,
        "{panel}: {body} {:?}",
        h.get("hx-trigger")
    );
}

#[tokio::test]
async fn unedited_panel_saves_change_nothing() {
    let services = user_fixture("services.yaml");
    let settings = user_fixture("settings.yaml");
    let t = test_app(
        &[("services.yaml", &services), ("settings.yaml", &settings)],
        &[],
    );
    let orig_services = parse(&services).unwrap();
    let orig_settings = parse(&settings).unwrap();
    let (svc_paths, group_paths) = paths(&orig_services);
    assert!(svc_paths.len() >= 10);

    // First save may normalise formatting; after that, bytes are fixed.
    let mut first: Option<String> = None;
    for p in &svc_paths {
        save_unedited(&t, &format!("/services/edit?path={p}"), "/services/save").await;
        let now = read(&t, "services.yaml");
        assert_eq!(
            parse(&now).unwrap(),
            orig_services,
            "values changed after saving {p}:\n{now}"
        );
        match &first {
            None => first = Some(now),
            Some(f) => assert_eq!(&now, f, "bytes changed after saving {p}"),
        }
    }
    // A second round over every panel changes nothing either.
    for p in &svc_paths {
        save_unedited(&t, &format!("/services/edit?path={p}"), "/services/save").await;
        assert_eq!(
            &read(&t, "services.yaml"),
            first.as_ref().unwrap(),
            "round 2, {p}"
        );
    }

    let mut first: Option<String> = None;
    for p in &group_paths {
        save_unedited(
            &t,
            &format!("/groups/settings?path={p}"),
            "/groups/settings",
        )
        .await;
        let now = read(&t, "settings.yaml");
        assert_eq!(
            parse(&now).unwrap(),
            orig_settings,
            "settings changed after saving group {p}:\n{now}"
        );
        match &first {
            None => first = Some(now),
            Some(f) => assert_eq!(&now, f, "settings bytes changed after group {p}"),
        }
    }
    assert_eq!(parse(&read(&t, "services.yaml")).unwrap(), orig_services);
}

#[test]
fn harness_reads_forms_like_a_browser() {
    let html = r#"<form><input type="hidden" name="a" value="x&amp;y">
<input type="text" name="b" value="l1
l2"><input type="password" name="c" value="zz"><input type="checkbox" name="d">
<textarea name="e">
one
two</textarea><select name="f"><option value="1">1</option><option value="2" selected>2</option></select>
<template><input name="g" value="no"></template><textarea readonly>shown only</textarea></form>"#;
    let f = browser_form(html);
    let want: Vec<(String, String)> = [
        ("a", "x&y"),
        ("b", "l1l2"),
        ("c", ""),
        ("e", "one\r\ntwo"),
        ("f", "2"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    assert_eq!(f, want);
}

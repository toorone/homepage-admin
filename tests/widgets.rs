mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;
use homepage_admin::model::widgets::{WidgetsDoc, KNOWN_KINDS};
use homepage_admin::yaml::parse;

fn user(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/user")
        .join(name);
    std::fs::read_to_string(p).unwrap()
}

fn app() -> TestApp {
    test_app(&[("widgets.yaml", &user("widgets.yaml"))], &[])
}

fn kinds_in_file(t: &TestApp) -> Vec<String> {
    WidgetsDoc::from_value(&parse(&read(t, "widgets.yaml")).unwrap())
        .unwrap()
        .items
        .into_iter()
        .map(|w| w.kind)
        .collect()
}

#[test]
fn widgets_round_trip_and_shape_errors() {
    for src in [
        user("widgets.yaml"),
        "- greeting:\n- logo: {}\n- datetime:\n    format:\n      timeStyle: short\n".to_string(),
        "- search:\n    provider: [google, duckduckgo]\n- search:\n    provider: bing\n"
            .to_string(),
        "".to_string(),
    ] {
        let v = parse(&src).unwrap();
        let doc = WidgetsDoc::from_value(&v).unwrap();
        let back = doc.to_value();
        let expect = if v.is_null() {
            homepage_admin::yaml::Value::Sequence(Vec::new())
        } else {
            v.clone()
        };
        assert_eq!(back, expect, "{src}");
    }
    for bad in [
        "resources: {}\n",
        "- resources: 3\n",
        "- a: {}\n  b: {}\n",
        "- [x]\n",
        "- 5: {}\n",
    ] {
        let e = WidgetsDoc::from_value(&parse(bad).unwrap()).unwrap_err();
        assert!(e.to_string().contains("widgets.yaml"), "{bad}: {e}");
    }
    let e =
        WidgetsDoc::from_value(&parse("- datetime: {}\n- resources: 3\n").unwrap()).unwrap_err();
    assert!(e.to_string().contains("entry 2"), "{e}");
}

#[test]
fn known_kinds_match_homepage_widget_mappings() {
    assert_eq!(KNOWN_KINDS.len(), 14);
    let mut sorted = KNOWN_KINDS;
    sorted.sort();
    assert_eq!(sorted, KNOWN_KINDS, "kept sorted");
}

#[tokio::test]
async fn list_shows_kinds_in_order() {
    let t = app();
    let (s, _, body) = get(&t.app, "/widgets").await;
    assert_eq!(s, StatusCode::OK);
    let pos = |k: &str| {
        body.find(&format!("<span class=\"name\">{k}</span>"))
            .unwrap()
    };
    assert!(pos("datetime") < pos("resources"));
    assert!(pos("resources") < pos("search"));
    assert!(pos("search") < pos("openmeteo"));
    assert!(body.contains("data-url-move=\"/widgets/move\""));
    assert!(body.contains(&format!(
        "data-hash-widgets=\"{}\"",
        hash(&t, "widgets.yaml")
    )));
    assert!(body.contains("<ul class=\"items\" data-parent=\"\">"));
    assert!(body.contains("data-path=\"3\""));
    assert!(!body.contains("data-url-reorder"));
    assert!(body.contains("aria-current=\"page\""));
    // Summary: up to three plain options, comma separated.
    assert!(
        body.contains("label: Home, latitude: 51.5072, longitude: -0.1276"),
        "{body}"
    );
    let (_, _, frag) = get(&t.app, "/widgets/list").await;
    assert!(frag.contains("id=\"board\""));
    assert!(!frag.contains("<html"));
    // Add form.
    let (s, _, add) = get(&t.app, "/widgets/add").await;
    assert_eq!(s, StatusCode::OK);
    for k in KNOWN_KINDS {
        assert!(
            add.contains(&format!(
                "role=\"option\" id=\"combo-kind-{}\" data-value=\"{k}\"",
                KNOWN_KINDS.iter().position(|x| *x == k).unwrap()
            )),
            "{k}"
        );
    }
    assert!(add.contains("hx-post=\"/widgets/new\""));
}

#[tokio::test]
async fn empty_and_missing_file_render_empty_state() {
    let t = test_app(&[], &[]);
    let (s, _, body) = get(&t.app, "/widgets").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("No info widgets yet"));
}

#[tokio::test]
async fn malformed_widgets_shows_error_page() {
    let bad = "resources: {}\n";
    let t = test_app(&[("widgets.yaml", bad)], &[]);
    let (s, _, body) = get(&t.app, "/widgets").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("href=\"/history/widgets.yaml\""));
    assert!(
        body.contains("href=\"/files/widgets.yaml\""),
        "raw editor link"
    );
    assert_eq!(read(&t, "widgets.yaml"), bad);
}

#[tokio::test]
async fn move_add_duplicate_delete() {
    let t = app();
    let h = hash(&t, "widgets.yaml");
    let (s, _, b) = post(
        &t.app,
        "/widgets/move",
        &[
            ("from", "3"),
            ("to_parent", ""),
            ("to_index", "0"),
            ("hash_widgets", &h),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        kinds_in_file(&t),
        ["openmeteo", "datetime", "resources", "search"]
    );

    let h = hash(&t, "widgets.yaml");
    let (s, _, _) = post(
        &t.app,
        "/widgets/new",
        &[("kind", " greeting "), ("hash_widgets", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(kinds_in_file(&t).last().unwrap(), "greeting");
    assert!(read(&t, "widgets.yaml")
        .trim_end()
        .ends_with("- greeting: {}"));

    let h = hash(&t, "widgets.yaml");
    let (s, _, _) = post(
        &t.app,
        "/widgets/duplicate",
        &[("index", "1"), ("hash_widgets", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        kinds_in_file(&t),
        [
            "openmeteo",
            "datetime",
            "datetime",
            "resources",
            "search",
            "greeting"
        ]
    );

    let h = hash(&t, "widgets.yaml");
    let (s, _, _) = post(
        &t.app,
        "/widgets/delete",
        &[("index", "0"), ("hash_widgets", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        kinds_in_file(&t),
        ["datetime", "datetime", "resources", "search", "greeting"]
    );

    // Bad input is rejected and changes nothing.
    let before = read(&t, "widgets.yaml");
    let h = hash(&t, "widgets.yaml");
    for (url, f) in [
        ("/widgets/delete", vec![("index", "99")]),
        ("/widgets/duplicate", vec![("index", "x")]),
        ("/widgets/move", vec![("from", "0"), ("to_index", "99")]),
        ("/widgets/new", vec![("kind", "  ")]),
    ] {
        let mut f = f;
        f.push(("hash_widgets", &h));
        let (s, _, _) = post(&t.app, url, &f).await;
        assert!(s.is_client_error(), "{url}: {s}");
    }
    assert_eq!(read(&t, "widgets.yaml"), before);
}

#[tokio::test]
async fn widget_secret_never_rendered() {
    let src = format!(
        "{}- openweathermap:\n    label: Home\n    apiKey: s3cr3t\n    units: metric\n- stocks:\n    provider: finnhub\n    watchlist:\n      - GME\n    token: s3cr3t\n",
        user("widgets.yaml")
    );
    let t = test_app(&[("widgets.yaml", &src)], &[]);
    let (_, _, list) = get(&t.app, "/widgets").await;
    assert!(!list.contains("s3cr3t"));
    assert!(list.contains("label: Home"));
    assert!(
        !list.contains("apiKey"),
        "secret keys are left out of the summary"
    );
    for i in [4, 5] {
        let (s, _, panel) = get(&t.app, &format!("/widgets/edit?index={i}")).await;
        assert_eq!(s, StatusCode::OK);
        assert!(!panel.contains("s3cr3t"), "panel {i}");
    }
    // A blank secret keeps the stored value, and editing another field works.
    let (_, _, panel) = get(&t.app, "/widgets/edit?index=4").await;
    let mut form = browser_form(&panel);
    for (k, v) in form.iter_mut() {
        if k == "f_units" && v == "metric" {
            *v = "imperial".into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, b) = post(&t.app, "/widgets/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(!b.contains("s3cr3t"));
    let out = read(&t, "widgets.yaml");
    assert!(out.contains("apiKey: s3cr3t"), "{out}");
    assert!(out.contains("units: imperial"), "{out}");
}

#[tokio::test]
async fn edit_changes_kind_and_options() {
    let t = app();
    let (_, _, panel) = get(&t.app, "/widgets/edit?index=2").await;
    let mut form = browser_form(&panel);
    for (k, v) in form.iter_mut() {
        if k == "kind" {
            *v = "greeting".into();
        }
    }
    // The form of the type it was opened as (resources) saves; "text" is a
    // new More field.
    form.push(("more_orig".into(), "".into()));
    form.push(("more_key".into(), "text".into()));
    form.push(("more_type".into(), "string".into()));
    form.push(("more_value".into(), "Hello".into()));
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, h, b) = post(&t.app, "/widgets/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(h
        .get("hx-trigger")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("closePanel"));
    assert_eq!(
        kinds_in_file(&t),
        ["datetime", "resources", "greeting", "openmeteo"]
    );
    assert!(read(&t, "widgets.yaml").contains("text: Hello"));
    // Empty kind is refused.
    let (_, _, panel) = get(&t.app, "/widgets/edit?index=0").await;
    let mut form = browser_form(&panel);
    for (k, v) in form.iter_mut() {
        if k == "kind" {
            v.clear();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/widgets/edit", &pairs).await;
    assert!(s.is_client_error());
}

#[tokio::test]
async fn golden_widgets_unedited_save() {
    let src = format!(
        "{}- greeting:\n- logo: {{}}\n- openweathermap:\n    apiKey: s3cr3t\n    label: X\n- stocks:\n    provider: finnhub\n    watchlist:\n      - GME\n      - AMC\n",
        user("widgets.yaml")
    );
    let t = test_app(&[("widgets.yaml", &src)], &[]);
    let orig = parse(&src).unwrap();
    let n = orig.as_sequence().unwrap().len();
    let mut first: Option<String> = None;
    for round in 0..2 {
        for i in 0..n {
            let (s, _, html) = get(&t.app, &format!("/widgets/edit?index={i}")).await;
            assert_eq!(s, StatusCode::OK);
            let form = browser_form(&html);
            assert!(form.iter().any(|(k, _)| k == "hash_widgets"));
            let pairs: Vec<(&str, &str)> =
                form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let (s, _, b) = post(&t.app, "/widgets/edit", &pairs).await;
            assert_eq!(s, StatusCode::OK, "{i}: {b}");
            let now = read(&t, "widgets.yaml");
            assert_eq!(parse(&now).unwrap(), orig, "widget {i}");
            match &first {
                None => first = Some(now),
                Some(f) => assert_eq!(&now, f, "bytes changed after widget {i} (round {round})"),
            }
        }
    }
}

#[tokio::test]
async fn stale_hash_is_409() {
    let t = app();
    let before = read(&t, "widgets.yaml");
    for (url, f) in [
        ("/widgets/move", vec![("from", "0"), ("to_index", "1")]),
        ("/widgets/new", vec![("kind", "greeting")]),
        ("/widgets/duplicate", vec![("index", "0")]),
        ("/widgets/delete", vec![("index", "0")]),
        ("/widgets/edit", vec![("index", "0"), ("kind", "x")]),
    ] {
        let mut f = f;
        f.push(("hash_widgets", "deadbeef"));
        let (s, _, _) = post(&t.app, url, &f).await;
        assert_eq!(s, StatusCode::CONFLICT, "{url}");
        let (s, _, _) = post(&t.app, url, &[]).await;
        assert!(s.is_client_error(), "{url} without a hash");
    }
    assert_eq!(read(&t, "widgets.yaml"), before);
}

#[tokio::test]
async fn nested_secret_never_rendered() {
    let src = "- weird:\n    label: L\n    options:\n      auth:\n        token: n3sted-s3cr3t\n- weird:\n    nest:\n      - password: l1st-s3cr3t\n";
    let t = test_app(&[("widgets.yaml", src)], &[]);
    let (_, _, list) = get(&t.app, "/widgets").await;
    assert!(!list.contains("n3sted-s3cr3t") && !list.contains("l1st-s3cr3t"));
    for i in [0, 1] {
        let (s, _, panel) = get(&t.app, &format!("/widgets/edit?index={i}")).await;
        assert_eq!(s, StatusCode::OK);
        assert!(
            !panel.contains("n3sted-s3cr3t") && !panel.contains("l1st-s3cr3t"),
            "panel {i}"
        );
    }
}

#[tokio::test]
async fn summary_skips_tagged_values_and_urls_with_credentials() {
    let src = "- weird:\n    a: !secret hidden-tagged\n    url: https://bob:hunter2@example.com/x\n    mail: me@example.com\n    site: https://example.com/@me\n    label: ok\n";
    let t = test_app(&[("widgets.yaml", src)], &[]);
    let (_, _, list) = get(&t.app, "/widgets").await;
    assert!(!list.contains("hidden-tagged"), "{list}");
    assert!(
        !list.contains("hunter2") && !list.contains("bob:"),
        "{list}"
    );
    assert!(list.contains("mail: me@example.com"), "{list}");
    assert!(list.contains("site: https://example.com/@me"), "{list}");
    assert!(list.contains("label: ok"), "{list}");
}

#[tokio::test]
async fn saving_with_no_widgets_file_creates_it() {
    let t = test_app(&[], &[]);
    let h = hash(&t, "widgets.yaml");
    let (s, _, b) = post(
        &t.app,
        "/widgets/new",
        &[("kind", "greeting"), ("hash_widgets", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(kinds_in_file(&t), ["greeting"]);
}

#[tokio::test]
async fn editing_a_missing_widget_is_404() {
    let t = app();
    let (s, _, _) = get(&t.app, "/widgets/edit?index=99").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

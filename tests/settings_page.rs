mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;
use homepage_admin::yaml::parse;

fn user(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/user")
        .join(name);
    std::fs::read_to_string(p).unwrap()
}

fn settings_src() -> String {
    format!(
        "{}providers:\n  openweathermap: abc123\n  finnhub: zzz999\nquicklaunch:\n  searchDescriptions: true\n  provider: duckduckgo\nheaderStyle: boxed\ncardBlur: xs\nmaxGroupColumns: 3\nlogpath: /tmp/logs\n",
        user("settings.yaml")
    )
}

fn app_with(settings: &str) -> TestApp {
    test_app(
        &[
            ("settings.yaml", settings),
            ("services.yaml", &user("services.yaml")),
        ],
        &[],
    )
}

fn app() -> TestApp {
    app_with(&settings_src())
}

async fn submit(t: &TestApp, edit: impl Fn(&mut Vec<(String, String)>)) -> StatusCode {
    let (s, _, html) = get(&t.app, "/settings").await;
    assert_eq!(s, StatusCode::OK);
    let mut form = browser_form(&html);
    assert!(form.iter().any(|(k, _)| k == "hash_settings"));
    edit(&mut form);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/settings", &pairs).await;
    s
}

fn set(form: &mut [(String, String)], k: &str, v: &str) {
    let e = form
        .iter_mut()
        .find(|(n, _)| n == k)
        .unwrap_or_else(|| panic!("no field {k}"));
    e.1 = v.to_string();
}

#[tokio::test]
async fn golden_settings_unedited_save() {
    let t = app();
    let services = read(&t, "services.yaml");
    let orig = parse(&read(&t, "settings.yaml")).unwrap();
    let mut first: Option<String> = None;
    for round in 0..2 {
        assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
        let now = read(&t, "settings.yaml");
        assert_eq!(parse(&now).unwrap(), orig, "round {round}");
        match &first {
            None => first = Some(now),
            Some(f) => assert_eq!(&now, f, "bytes changed in round {round}"),
        }
    }
    let now = read(&t, "settings.yaml");
    assert!(now.contains("ixlib=rb-4.0.3&auto=format&fit=crop&w=2070&q=80%20x"));
    assert_eq!(read(&t, "services.yaml"), services);
}

#[tokio::test]
async fn providers_always_masked() {
    let t = app();
    let (s, _, body) = get(&t.app, "/settings").await;
    assert_eq!(s, StatusCode::OK);
    assert!(!body.contains("abc123") && !body.contains("zzz999"));
    assert!(body.contains("finnhub"), "key names are shown");
    assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
    let after = read(&t, "settings.yaml");
    assert!(after.contains("abc123") && after.contains("zzz999"));
    // Replacing one value changes only that one.
    let code = submit(&t, |f| {
        let i = f
            .iter()
            .position(|(k, v)| k == "prov_key" && v == "finnhub")
            .unwrap();
        let j = f
            .iter()
            .enumerate()
            .filter(|(_, (k, _))| k == "prov_value")
            .nth(f.iter().take(i).filter(|(k, _)| k == "prov_key").count());
        let j = j.unwrap().0;
        f[j].1 = "newkey".into();
    })
    .await;
    assert_eq!(code, StatusCode::OK);
    let after = read(&t, "settings.yaml");
    assert!(after.contains("newkey") && after.contains("abc123") && !after.contains("zzz999"));
}

#[tokio::test]
async fn layout_not_editable_here() {
    let t = app();
    let (_, _, body) = get(&t.app, "/settings").await;
    assert!(!body.contains("name=\"layout"));
    assert!(!body.contains("Core Network Services"));
    assert!(body.contains("Group layout is edited from each group on the Services board."));
    let before = parse(&read(&t, "settings.yaml")).unwrap();
    let layout = before.as_mapping().unwrap().get("layout").unwrap().clone();
    let (s, _, html) = get(&t.app, "/settings").await;
    assert_eq!(s, StatusCode::OK);
    let mut form = browser_form(&html);
    form.push(("layout".into(), "evil".into()));
    form.push(("extra_orig".into(), "layout".into()));
    form.push(("extra_key".into(), "layout".into()));
    form.push(("extra_type".into(), "string".into()));
    form.push(("extra_value".into(), "evil".into()));
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, msg) = post(&t.app, "/settings", &pairs).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{msg}");
    assert!(msg.contains("own input"), "{msg}");
    let after = parse(&read(&t, "settings.yaml")).unwrap();
    assert_eq!(after.as_mapping().unwrap().get("layout").unwrap(), &layout);
    // The rename path is refused with 422 too; nothing is created.
    let before = read(&t, "settings.yaml");
    let (_, _, html) = get(&t.app, "/settings").await;
    let mut form = browser_form(&html);
    for (k, v) in [
        ("extra_orig", "layout"),
        ("extra_key", "foo"),
        ("extra_type", "keep"),
        ("extra_value", ""),
    ] {
        form.push((k.into(), v.into()));
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, msg) = post(&t.app, "/settings", &pairs).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{msg}");
    assert_eq!(read(&t, "settings.yaml"), before);
    assert!(!read(&t, "settings.yaml").contains("foo"));
}

#[tokio::test]
async fn extra_row_named_like_a_known_key_is_refused() {
    let t = app();
    let before = read(&t, "settings.yaml");
    for name in ["title", "theme"] {
        let (_, _, html) = get(&t.app, "/settings").await;
        let mut form = browser_form(&html);
        for (k, v) in [
            ("extra_orig", ""),
            ("extra_key", name),
            ("extra_type", "string"),
            ("extra_value", "x"),
        ] {
            form.push((k.into(), v.into()));
        }
        // Keep the row arrays aligned: existing rows carry their own orig.
        let n = form.iter().filter(|(k, _)| k == "extra_key").count();
        assert_eq!(form.iter().filter(|(k, _)| k == "extra_orig").count(), n);
        let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let (s, _, msg) = post(&t.app, "/settings", &pairs).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{name}: {msg}");
        assert_eq!(read(&t, "settings.yaml"), before);
    }
}

fn add_row(f: &mut Vec<(String, String)>, prefix: &str, key: &str, value: &str) {
    for (k, v) in [
        ("orig", ""),
        ("key", key),
        ("type", "string"),
        ("value", value),
    ] {
        f.push((format!("{prefix}_{k}"), v.into()));
    }
}

#[tokio::test]
async fn providers_env_and_nested_values_never_rendered() {
    let t = app_with(
        "title: x\nproviders:\n  owm: \"{{HOMEPAGE_VAR_OWM}}\"\n  longhorn:\n    url: http://lh\n    password: nestedsecret\n",
    );
    let (_, _, body) = get(&t.app, "/settings").await;
    assert!(!body.contains("HOMEPAGE_VAR_OWM") && !body.contains("nestedsecret"));
    assert!(!body.contains("http://lh"));
    let before = read(&t, "settings.yaml");
    assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), before);
}

#[tokio::test]
async fn null_providers_accepts_rows() {
    let t = app_with("title: x\nproviders:\nquicklaunch:\ntheme: dark\n");
    assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
    assert!(
        read(&t, "settings.yaml").contains("providers:"),
        "bare key survives"
    );
    assert_eq!(
        submit(&t, |f| {
            add_row(f, "prov", "finnhub", "zzz999");
            add_row(f, "ql", "provider", "google");
        })
        .await,
        StatusCode::OK
    );
    let src = read(&t, "settings.yaml");
    let v = parse(&src).unwrap();
    let m = v.as_mapping().unwrap();
    let keys: Vec<_> = m
        .iter()
        .map(|(k, _)| k.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        keys,
        ["title", "providers", "quicklaunch", "theme"],
        "{src}"
    );
    assert_eq!(
        m.get("providers")
            .unwrap()
            .as_mapping()
            .unwrap()
            .get("finnhub")
            .unwrap()
            .as_str(),
        Some("zzz999")
    );
    assert_eq!(
        m.get("quicklaunch")
            .unwrap()
            .as_mapping()
            .unwrap()
            .get("provider")
            .unwrap()
            .as_str(),
        Some("google")
    );
}

#[tokio::test]
async fn non_map_quicklaunch_is_kept() {
    let t = app_with("title: x\nquicklaunch: [a, b]\nproviders: oops\n");
    let (_, _, body) = get(&t.app, "/settings").await;
    assert!(body.contains("Kept as is."));
    assert!(body.contains("href=\"/files/settings.yaml\""));
    assert!(!body.contains("name=\"ql_key\"") && !body.contains("name=\"prov_key\""));
    let before = read(&t, "settings.yaml");
    assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
    // The emitter writes a flow list as a block list once; the bytes are then fixed.
    let restyled = "title: x\nquicklaunch:\n  - a\n  - b\nproviders: oops\n";
    assert_eq!(read(&t, "settings.yaml"), restyled);
    assert_eq!(parse(&before).unwrap(), parse(restyled).unwrap());
    assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), restyled);
    let before = read(&t, "settings.yaml");
    for prefix in ["ql", "prov"] {
        let code = submit(&t, |f| add_row(f, prefix, "a", "b")).await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY, "{prefix}");
        assert_eq!(read(&t, "settings.yaml"), before);
    }
}

#[tokio::test]
async fn golden_string_background_with_amp_and_percent() {
    let src = "title: x\nbackground: https://i.example/p?a=1&b=2%20c&q=80\ntheme: dark\n";
    let t = app_with(src);
    assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
    let first = read(&t, "settings.yaml");
    assert_eq!(first, src);
    assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), first);
}

#[tokio::test]
async fn string_background_filter_without_image_is_refused() {
    let t = app_with("title: x\nbackground: /images/a.png\n");
    let before = read(&t, "settings.yaml");
    let code = submit(&t, |f| {
        set(f, "bg_image", "");
        set(f, "bg_blur", "sm");
    })
    .await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&t, "settings.yaml"), before);
}

#[tokio::test]
async fn background_string_stays_string() {
    let t = app_with("title: x\nbackground: /images/a.png\n");
    assert_eq!(
        submit(&t, |f| set(f, "bg_image", "/images/b.png")).await,
        StatusCode::OK
    );
    let v = parse(&read(&t, "settings.yaml")).unwrap();
    assert_eq!(
        v.as_mapping().unwrap().get("background").unwrap().as_str(),
        Some("/images/b.png")
    );
    assert_eq!(
        submit(&t, |f| set(f, "bg_blur", "sm")).await,
        StatusCode::OK
    );
    let src = read(&t, "settings.yaml");
    let v = parse(&src).unwrap();
    let bg = v
        .as_mapping()
        .unwrap()
        .get("background")
        .unwrap()
        .as_mapping()
        .unwrap();
    let keys: Vec<_> = bg
        .iter()
        .map(|(k, _)| k.as_str().unwrap().to_string())
        .collect();
    assert_eq!(keys, ["image", "blur"], "{src}");
    assert_eq!(bg.get("image").unwrap().as_str(), Some("/images/b.png"));
    // A stored map stays a map and keeps unknown keys.
    let t = app_with("background:\n  image: /a.png\n  blur: sm\n  custom: keep\n");
    assert_eq!(
        submit(&t, |f| set(f, "bg_opacity", "40")).await,
        StatusCode::OK
    );
    let v = parse(&read(&t, "settings.yaml")).unwrap();
    let bg = v
        .as_mapping()
        .unwrap()
        .get("background")
        .unwrap()
        .as_mapping()
        .unwrap();
    assert_eq!(bg.get("custom").unwrap().as_str(), Some("keep"));
    assert_eq!(bg.get("opacity").unwrap(), &parse("40").unwrap());
    // Clearing the image of a stored string removes the key.
    let t = app_with("title: x\nbackground: /images/a.png\n");
    assert_eq!(submit(&t, |f| set(f, "bg_image", "")).await, StatusCode::OK);
    assert!(!read(&t, "settings.yaml").contains("background"));
}

#[tokio::test]
async fn choice_and_number_validation() {
    let t = app();
    let before = read(&t, "settings.yaml");
    assert_eq!(
        submit(&t, |f| set(f, "theme", "purple")).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        submit(&t, |f| set(f, "maxGroupColumns", "x")).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        submit(&t, |f| set(f, "hideErrors", "maybe")).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(read(&t, "settings.yaml"), before);
    assert_eq!(
        submit(&t, |f| set(f, "theme", "light")).await,
        StatusCode::OK
    );
    assert_eq!(
        submit(&t, |f| set(f, "maxGroupColumns", "4")).await,
        StatusCode::OK
    );
    assert_eq!(
        submit(&t, |f| set(f, "fullWidth", "true")).await,
        StatusCode::OK
    );
    let v = parse(&read(&t, "settings.yaml")).unwrap();
    let m = v.as_mapping().unwrap();
    assert_eq!(m.get("theme").unwrap().as_str(), Some("light"));
    assert_eq!(m.get("maxGroupColumns").unwrap(), &parse("4").unwrap());
    assert_eq!(m.get("fullWidth").unwrap(), &parse("true").unwrap());
}

#[tokio::test]
async fn unknown_stored_choice_is_kept_and_shown() {
    let t = app_with("title: x\ntheme: sepia\nheaderStyle: fancy\ncardBlur: \"\"\n");
    let (_, _, body) = get(&t.app, "/settings").await;
    assert!(body.contains("<input type=\"radio\" name=\"theme\" value=\"sepia\" checked>"));
    let before = read(&t, "settings.yaml");
    assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), before);
}

#[tokio::test]
async fn extras_shown_and_mismatched_rows_rejected() {
    let t = app();
    let (_, _, body) = get(&t.app, "/settings").await;
    assert!(body.contains("logpath") && body.contains("duckduckgo"));
    assert_eq!(
        submit(&t, |f| {
            f.push(("extra_orig".into(), String::new()));
            f.push(("extra_key".into(), "fiveColumnsX".into()));
            f.push(("extra_type".into(), "bool".into()));
            f.push(("extra_value".into(), "true".into()));
        })
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "mismatched row arrays are rejected"
    );
}

#[tokio::test]
async fn stale_hash_is_409() {
    let t = app();
    let before = read(&t, "settings.yaml");
    let (s, _, html) = get(&t.app, "/settings").await;
    assert_eq!(s, StatusCode::OK);
    let mut form = browser_form(&html);
    set(&mut form, "hash_settings", "stale");
    set(&mut form, "title", "changed");
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/settings", &pairs).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(read(&t, "settings.yaml"), before);
}

#[tokio::test]
async fn saved_response_is_fragment_with_toast() {
    let t = app();
    let (s, _, html) = get(&t.app, "/settings").await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains("data-hash-settings=\""));
    let form = browser_form(&html);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, h, body) = post(&t.app, "/settings", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!body.contains("<html"));
    assert!(body.contains("id=\"board\""));
    assert!(h
        .get("hx-trigger")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("Saved"));
}

async fn submit_body(
    t: &TestApp,
    edit: impl Fn(&mut Vec<(String, String)>),
) -> (StatusCode, String) {
    let (_, _, html) = get(&t.app, "/settings").await;
    let mut form = browser_form(&html);
    edit(&mut form);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, body) = post(&t.app, "/settings", &pairs).await;
    (s, body)
}

#[tokio::test]
async fn column_counts_and_percentages_are_whole_numbers() {
    let t = app_with("title: x\nbackground:\n  image: /a.png\n");
    let before = read(&t, "settings.yaml");
    for (field, label) in [
        ("maxGroupColumns", "Max group columns"),
        ("maxBookmarkGroupColumns", "Max bookmark group columns"),
        ("bg_saturate", "Saturate"),
        ("bg_brightness", "Brightness"),
        ("bg_opacity", "Opacity"),
    ] {
        for bad in ["-1", "2.5", "x", "+3", "1e2"] {
            let (s, body) = submit_body(&t, |f| set(f, field, bad)).await;
            assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{field}={bad}");
            assert!(
                body.contains(&format!("{label} must be a whole number, 0 or more.")),
                "{field}={bad}: {body}"
            );
        }
    }
    assert_eq!(read(&t, "settings.yaml"), before);
    for field in ["maxGroupColumns", "maxBookmarkGroupColumns", "bg_opacity"] {
        let (s, _) = submit_body(&t, |f| set(f, field, "0")).await;
        assert_eq!(s, StatusCode::OK, "{field}");
    }
    let v = parse(&read(&t, "settings.yaml")).unwrap();
    assert_eq!(v["maxGroupColumns"], parse("0").unwrap());
    assert_eq!(v["background"]["opacity"], parse("0").unwrap());
}

#[tokio::test]
async fn stored_decimal_column_count_survives_an_unedited_save() {
    let src = "title: x\nmaxGroupColumns: 2.5\ncardBlur: 5\n";
    let t = app_with(src);
    assert_eq!(submit(&t, |_| {}).await, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), src);
}

#[tokio::test]
async fn choice_selects_say_homepage_default() {
    let t = app();
    let (s, _, html) = get(&t.app, "/settings").await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains("<select class=\"select\""), "{html}");
    assert!(html.contains(">Homepage default</option>"), "{html}");
    assert!(!html.contains("Dashboard default"), "{html}");
}

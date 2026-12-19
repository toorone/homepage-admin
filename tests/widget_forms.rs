//! The widget editor shows a form with real controls for each of the 14 info
//! widgets Homepage knows (datetime, search, …): segmented choices, selects,
//! lists, secret fields, and "More fields" for every option the form doesn't
//! claim. Unknown kinds keep the generic field list.
mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;
use homepage_admin::yaml::{emit, parse, Value};

type Form = Vec<(String, String)>;

/// `src` in the store's canonical form, so an unedited save can be byte-identical.
fn canonical(src: &str) -> String {
    emit(&parse(src).unwrap())
}

fn app_with(src: &str) -> TestApp {
    test_app(&[("widgets.yaml", src)], &[])
}

async fn panel(t: &TestApp, i: usize) -> String {
    let (s, _, html) = get(&t.app, &format!("/widgets/edit?index={i}")).await;
    assert_eq!(s, StatusCode::OK, "{html}");
    html
}

/// Set the (first) posted field `name`, or add it.
fn set(form: &mut Form, name: &str, value: &str) {
    match form.iter_mut().find(|(k, _)| k == name) {
        Some((_, v)) => *v = value.to_string(),
        None => form.push((name.to_string(), value.to_string())),
    }
}

async fn save(t: &TestApp, form: &Form) -> (StatusCode, String) {
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, b) = post(&t.app, "/widgets/edit", &pairs).await;
    (s, b)
}

async fn save_ok(t: &TestApp, form: &Form) -> String {
    let (s, b) = save(t, form).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    read(t, "widgets.yaml")
}

/// The options of widget `i` in the saved file.
fn opts(t: &TestApp, i: usize) -> Value {
    let doc = parse(&read(t, "widgets.yaml")).unwrap();
    let item = doc.as_sequence().unwrap()[i].as_mapping().unwrap().clone();
    item.values().next().unwrap().clone()
}

#[tokio::test]
async fn datetime_form_shows_real_controls() {
    let t = app_with("- datetime:\n    text_size: xl\n    format:\n      dateStyle: short\n      timeStyle: short\n      hour12: true\n");
    let html = panel(&t, 0).await;
    assert!(
        html.contains(r#"<input type="radio" name="f_format__dateStyle" value="short" checked>"#),
        "{html}"
    );
    assert!(html.contains(
        r#"<input type="radio" name="f_format__hour12" value="true" checked><span>12-hour</span>"#
    ));
    assert!(html.contains(r#"<select name="f_text_size""#), "{html}");
    assert!(html.contains(r#"<option value="xl" selected>"#), "{html}");
    assert!(html.contains(r#"href="https://gethomepage.dev/widgets/info/datetime/""#));
    assert!(html.contains("Date &amp; time"));
    assert!(html.contains("<legend>Date style</legend>"));
    let textareas = regex::Regex::new(r"(?s)<textarea\b[^>]*>(.*?)</textarea>").unwrap();
    for c in textareas.captures_iter(&html) {
        assert!(!c[1].contains("dateStyle"), "{}", &c[0]);
    }
    // The legend of each section.
    assert!(html.contains("<h4>Format</h4>"));
}

#[tokio::test]
async fn editing_a_field_saves_it() {
    let src = canonical("- datetime:\n    text_size: xl\n    format:\n      dateStyle: short\n      timeStyle: short\n      hour12: true\n- greeting:\n    text: Hi\n");
    let t = app_with(&src);
    let mut form = browser_form(&panel(&t, 0).await);
    set(&mut form, "f_format__dateStyle", "long");
    let out = save_ok(&t, &form).await;
    assert_eq!(out, src.replace("dateStyle: short", "dateStyle: long"));
}

/// One of each of the 14 kinds, with realistic values, plus odd types: a
/// latitude as a string, a list of providers, `network: "true"`, `format:`
/// as a scalar, unknown stored choices, null parents, nested extras.
const ALL_KINDS: &str = r#"
- datetime:
    text_size: xl
    locale: en-GB
    format:
      dateStyle: short
      timeStyle: short
      hour12: true
      hourCycle: h23
- greeting:
    text_size: 2xl
    text: Hello there
- search:
    provider: duckduckgo
    target: _blank
    focus: true
    showSearchSuggestions: false
- logo:
    icon: https://example.com/logo.png
- openmeteo:
    label: Kyiv
    latitude: 50.449684
    longitude: 30.525026
    timezone: Europe/Kiev
    units: metric
    cache: 5
    format:
      maximumFractionDigits: 1
- openweathermap:
    label: Home
    latitude: 51.5
    longitude: -0.12
    units: imperial
    provider: openweathermap
    cache: 10
- weatherapi:
    label: Office
    latitude: 40.7
    longitude: -74
    units: metric
    provider: weatherapi
- resources:
    label: System
    expanded: true
    cpu: true
    memory: true
    cputemp: true
    uptime: true
    disk:
      - /
      - /mnt/data
    network: eth0
    tempmin: 0
    tempmax: 100
    units: metric
    refresh: 3000
    diskUnits: bbytes
- glances:
    url: http://glances.host:61208
    username: user
    version: 4
    label: MyMachine
    cpu: true
    mem: true
    cputemp: true
    uptime: true
    disk: /
    diskUnits: bytes
- stocks:
    provider: finnhub
    color: true
    cache: 1
    watchlist:
      - GME
      - AMC
      - NVDA
- kubernetes:
    cluster:
      show: true
      cpu: true
      memory: true
      showLabel: true
      label: cluster
    nodes:
      show: true
      cpu: true
      memory: true
      showLabel: true
- longhorn:
    expanded: true
    total: true
    labels: true
    nodes: true
    include:
      - node1
      - node2
- unifi_console:
    url: https://unifi.host:443
    site: Home
    username: user
- customapi:
    url: http://custom.api/v1
    label: Api
    icon: mdi-api
    href: http://custom.api
    method: GET
    refreshInterval: 10000
    headers:
      Accept: application/json
    mappings:
      - field: total
        label: Total
- openmeteo:
    latitude: "50.4"
    longitude: 30.5
    cache:
    units: kelvin
- search:
    provider:
      - brave
      - google
    focus: "yes"
- resources:
    network: "true"
    disk: "false"
- datetime:
    format: short
    text_size: 9xl
    locale: nl
- datetime:
    format:
      hour12: "on"
- glances:
    version: "4"
    disk:
      - /
      - /boot
- kubernetes:
    cluster:
    nodes: {}
- longhorn:
    include:
      - a
      - b: 1
- stocks:
    watchlist: GME
- logo:
    icon:
- openmeteo:
    latitude:
      - 1
      - 2
    units:
      - metric
"#;

#[tokio::test]
async fn unedited_widget_saves_are_identical() {
    let src = canonical(ALL_KINDS);
    let t = app_with(&src);
    let n = parse(&src).unwrap().as_sequence().unwrap().len();
    for i in 0..n {
        let html = panel(&t, i).await;
        assert!(html.contains("name=\"rendered_kind\""), "widget {i}");
        let out = save_ok(&t, &browser_form(&html)).await;
        assert_eq!(out, src, "widget {i} changed the file");
    }
    // Every known kind got its form, not the generic list.
    for i in 0..14 {
        let html = panel(&t, i).await;
        assert!(html.contains("name=\"f_"), "widget {i}");
        assert!(!html.contains("name=\"extra_orig\""), "widget {i}");
    }
}

#[tokio::test]
async fn widget_form_never_renders_secrets() {
    let src = canonical(
        "- openweathermap:\n    label: Home\n    apiKey: S3CR3T-apikey-1\n    token: S3CR3T-token-4\n- unifi_console:\n    url: https://u\n    password: S3CR3T-pass-2\n    key: S3CR3T-key-3\n",
    );
    let t = app_with(&src);
    for i in [0, 1] {
        let html = panel(&t, i).await;
        for s in [
            "S3CR3T-apikey-1",
            "S3CR3T-pass-2",
            "S3CR3T-key-3",
            "S3CR3T-token-4",
        ] {
            assert!(!html.contains(s), "widget {i} shows {s}");
        }
        assert!(html.contains("type=\"password\""), "widget {i}");
        assert!(html.contains("{{HOMEPAGE_VAR_NAME}}"), "widget {i}");
        // Blank keeps every stored secret.
        let out = save_ok(&t, &browser_form(&html)).await;
        assert_eq!(out, src, "widget {i}");
    }
    // A typed secret replaces the stored one; another field edits alongside.
    let mut form = browser_form(&panel(&t, 0).await);
    set(&mut form, "f_apiKey", "S3CR3T-apikey-new");
    set(&mut form, "f_label", "Away");
    let out = save_ok(&t, &form).await;
    assert!(out.contains("apiKey: S3CR3T-apikey-new"), "{out}");
    assert!(out.contains("token: S3CR3T-token-4"), "{out}");
    assert!(out.contains("label: Away"), "{out}");
    // The clear box removes it.
    let mut form = browser_form(&panel(&t, 1).await);
    set(&mut form, "clear_f_key", "on");
    let out = save_ok(&t, &form).await;
    assert!(!out.contains("S3CR3T-key-3"), "{out}");
    assert!(out.contains("password: S3CR3T-pass-2"), "{out}");
}

#[tokio::test]
async fn more_fields_hold_unknown_options() {
    let src = canonical(
        "- datetime:\n    format:\n      timeStyle: short\n      hourCycle: h23\n    custom: 1\n",
    );
    let t = app_with(&src);
    let html = panel(&t, 0).await;
    assert!(
        html.contains(r#"name="more_orig" value="format.hourCycle""#),
        "{html}"
    );
    assert!(
        html.contains(r#"name="more_orig" value="custom""#),
        "{html}"
    );
    assert!(html.contains("More fields"));
    let mut form = browser_form(&html);
    let at = form
        .iter()
        .position(|(k, v)| k == "more_orig" && v == "format.hourCycle")
        .unwrap();
    let val = at
        + form[at..]
            .iter()
            .position(|(k, _)| k == "more_value")
            .unwrap();
    form[val].1 = "h12".into();
    let out = save_ok(&t, &form).await;
    assert_eq!(out, src.replace("hourCycle: h23", "hourCycle: h12"));
    let o = opts(&t, 0);
    assert!(o.get("format.hourCycle").is_none());
    // A new More row for a schema parent's child goes inside the parent.
    let mut form = browser_form(&panel(&t, 0).await);
    for (k, v) in [
        ("more_orig", ""),
        ("more_key", "format.weekday"),
        ("more_type", "string"),
        ("more_value", "long"),
    ] {
        form.push((k.into(), v.into()));
    }
    save_ok(&t, &form).await;
    let o = opts(&t, 0);
    assert_eq!(o["format"]["weekday"].as_str(), Some("long"));
    // A More row may not shadow a field the form already has.
    let mut form = browser_form(&panel(&t, 0).await);
    for (k, v) in [
        ("more_orig", ""),
        ("more_key", "locale"),
        ("more_type", "string"),
        ("more_value", "de"),
    ] {
        form.push((k.into(), v.into()));
    }
    let before = read(&t, "widgets.yaml");
    let (s, _) = save(&t, &form).await;
    assert!(s.is_client_error(), "{s}");
    assert_eq!(read(&t, "widgets.yaml"), before);
}

#[tokio::test]
async fn list_field_round_trip() {
    let src =
        canonical("- stocks:\n    provider: finnhub\n    watchlist:\n      - GME\n      - AMC\n");
    let t = app_with(&src);
    let html = panel(&t, 0).await;
    assert!(
        html.contains(r#"name="f_watchlist" value="[&quot;GME&quot;,&quot;AMC&quot;]""#),
        "{html}"
    );
    let mut form = browser_form(&html);
    set(&mut form, "f_watchlist", r#"["GME","AMC","NVDA"]"#);
    save_ok(&t, &form).await;
    let o = opts(&t, 0);
    let items: Vec<_> = o["watchlist"]
        .as_sequence()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(items, ["GME", "AMC", "NVDA"]);
    // An empty list removes the option.
    let mut form = browser_form(&panel(&t, 0).await);
    set(&mut form, "f_watchlist", "[]");
    save_ok(&t, &form).await;
    assert!(opts(&t, 0).get("watchlist").is_none());
}

#[tokio::test]
async fn unknown_kind_keeps_generic_editor() {
    let src = canonical("- mywidget:\n    a: 1\n");
    let t = app_with(&src);
    let html = panel(&t, 0).await;
    assert!(html.contains(r#"name="extra_orig" value="a""#), "{html}");
    assert!(!html.contains("name=\"f_"));
    assert!(html.contains(r#"href="https://gethomepage.dev/configs/info-widgets/""#));
    let out = save_ok(&t, &browser_form(&html)).await;
    assert_eq!(out, src);
    let mut form = browser_form(&html);
    set(&mut form, "extra_value", "2");
    let out = save_ok(&t, &form).await;
    assert_eq!(out, src.replace("a: 1", "a: 2"));
}

#[tokio::test]
async fn stale_editor_is_refused() {
    let src = canonical("- datetime:\n    locale: nl\n");
    let t = app_with(&src);
    let mut form = browser_form(&panel(&t, 0).await);
    let changed = canonical("- datetime:\n    locale: de\n");
    std::fs::write(t.dir.path().join("config/widgets.yaml"), &changed).unwrap();
    set(&mut form, "f_locale", "fr");
    let (s, _) = save(&t, &form).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(read(&t, "widgets.yaml"), changed);
}

#[tokio::test]
async fn changing_the_kind_applies_the_rendered_form() {
    let src = canonical("- datetime:\n    locale: nl\n    text_size: xl\n");
    let t = app_with(&src);
    let mut form = browser_form(&panel(&t, 0).await);
    set(&mut form, "kind", "greeting");
    set(&mut form, "f_locale", "de");
    save_ok(&t, &form).await;
    let doc = parse(&read(&t, "widgets.yaml")).unwrap();
    let item = doc.as_sequence().unwrap()[0].as_mapping().unwrap();
    assert_eq!(item.keys().next().unwrap().as_str(), Some("greeting"));
    assert_eq!(opts(&t, 0)["locale"].as_str(), Some("de"));
    assert_eq!(opts(&t, 0)["text_size"].as_str(), Some("xl"));
}

#[tokio::test]
async fn locked_values_point_to_files() {
    let src = canonical("- datetime:\n    format: short\n");
    let t = app_with(&src);
    let html = panel(&t, 0).await;
    assert!(html.contains("Kept as is — edit it in Files."), "{html}");
    assert!(html.contains(r#"href="/files/widgets.yaml""#));
    assert!(!html.contains("name=\"f_format__dateStyle\""));
}

#[tokio::test]
async fn controls_follow_the_field_kind() {
    let src = canonical(ALL_KINDS);
    let t = app_with(&src);
    // Number: decimal keyboard. Icon: the icon preview.
    let html = panel(&t, 4).await;
    assert!(
        html.contains(r#"name="f_latitude" value="50.449684" inputmode="decimal""#),
        "{html}"
    );
    let html = panel(&t, 3).await;
    assert!(html.contains("data-icon-input"));
    assert!(html.contains("data-icon-preview"));
    // Toggle with Show/Hide labels; ChoiceNum as a segmented control.
    let html = panel(&t, 8).await;
    assert!(
        html.contains(r#"<input type="radio" name="f_cpu" value="true" checked><span>Show</span>"#),
        "{html}"
    );
    assert!(html.contains(r#"<input type="radio" name="f_version" value="4" checked>"#));
    assert!(html.contains("<span>Homepage default</span>"));
    // TextOrList: a list control.
    assert!(
        html.contains(r#"name="f_disk" value="[&quot;/&quot;]""#),
        "{html}"
    );
    // A stored list of providers shows as a list.
    let html = panel(&t, 15).await;
    assert!(
        html.contains(r#"name="f_provider" value="[&quot;brave&quot;,&quot;google&quot;]""#)
            && html.contains("Providers (switchable)"),
        "{html}"
    );
}

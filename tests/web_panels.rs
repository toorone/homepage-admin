mod common;
use axum::http::StatusCode;
use common::*;
use homepage_admin::model::layout::Layout;
use homepage_admin::yaml::Value;

fn complex() -> TestApp {
    test_app(
        &[
            ("services.yaml", &fixture("services.yaml")),
            ("settings.yaml", &fixture("settings.yaml")),
        ],
        &[],
    )
}

fn parse(s: &str) -> Value {
    homepage_admin::yaml::parse(s).unwrap()
}

async fn post_h(
    t: &TestApp,
    uri: &str,
    form: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, String) {
    let hs = hash(t, "services.yaml");
    let ht = hash(t, "settings.yaml");
    let mut f: Vec<(&str, &str)> = form.to_vec();
    f.push(("hash_services", &hs));
    f.push(("hash_settings", &ht));
    post(&t.app, uri, &f).await
}

/// The widget mapping of the first service of group Media.
fn sonarr_widget(t: &TestApp) -> homepage_admin::yaml::Mapping {
    let v = parse(&read(t, "services.yaml"));
    let media = v.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("Media")
        .unwrap();
    let sonarr = media.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("Sonarr")
        .unwrap();
    sonarr
        .as_mapping()
        .unwrap()
        .get("widget")
        .unwrap()
        .as_mapping()
        .unwrap()
        .clone()
}

fn keys(m: &homepage_admin::yaml::Mapping) -> Vec<String> {
    m.iter()
        .map(|(k, _)| k.as_str().unwrap().to_string())
        .collect()
}

const SONARR: [(&str, &str); 6] = [
    ("path", "0.0"),
    ("name", "Sonarr"),
    ("href", "http://sonarr.local:8989"),
    ("icon", "sonarr.png"),
    ("widget_type", "sonarr"),
    ("widget_url", "http://sonarr.local:8989"),
];

fn sonarr_form<'a>(extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut f: Vec<(&str, &str)> = SONARR.to_vec();
    f.extend_from_slice(extra);
    f
}

#[tokio::test]
async fn panel_never_contains_secret() {
    let t = complex();
    let (s, _, body) = get(&t.app, "/services/edit?path=0.0").await;
    assert_eq!(s, StatusCode::OK);
    assert!(!body.contains("s3cr3t"));
    assert!(body.contains("placeholder=\"unchanged\""));
}

#[tokio::test]
async fn env_placeholder_is_shown() {
    let t = complex();
    let (s, _, body) = get(&t.app, "/services/edit?path=1.0.0").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("{{HOMEPAGE_VAR_PIHOLE_KEY}}"));
    assert!(body.contains("from environment"));
}

#[tokio::test]
async fn secret_in_extra_rows_is_never_rendered() {
    let t = test_app(
        &[(
            "services.yaml",
            "- G:\n    - S:\n        apiKey: hunter2\n        extra:\n          password: hunter3\n        widget:\n          type: x\n          clientSecret: hunter4\n",
        )],
        &[],
    );
    let (s, _, body) = get(&t.app, "/services/edit?path=0.0").await;
    assert_eq!(s, StatusCode::OK);
    for leak in ["hunter2", "hunter3", "hunter4"] {
        assert!(!body.contains(leak), "{leak}");
    }
    // saving the rendered rows back unchanged keeps every secret
    let before = read(&t, "services.yaml");
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("widget_type", "x"),
            ("extra_key", "apiKey"),
            ("extra_type", "string"),
            ("extra_value", ""),
            ("extra_key", "extra"),
            ("extra_type", "keep"),
            ("extra_value", ""),
            ("wextra_key", "clientSecret"),
            ("wextra_type", "string"),
            ("wextra_value", ""),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(parse(&read(&t, "services.yaml")), parse(&before));
}

#[tokio::test]
async fn blank_secret_keeps_value() {
    let t = complex();
    let f = sonarr_form(&[
        ("widget_key", ""),
        ("wextra_key", "enableQueue"),
        ("wextra_type", "boolean"),
        ("wextra_value", "true"),
    ]);
    let (s, h, _) = post_h(&t, "/services/save", &f).await;
    assert_eq!(s, StatusCode::OK);
    let trig = h["hx-trigger"].to_str().unwrap();
    assert!(trig.contains("closePanel") && trig.contains("toast"));
    let w = sonarr_widget(&t);
    assert_eq!(w.get("key").unwrap().as_str(), Some("s3cr3t"));
    assert_eq!(keys(&w), ["type", "url", "key", "enableQueue"]);
    assert_eq!(w.get("enableQueue").unwrap(), &Value::Bool(true));
}

#[tokio::test]
async fn new_secret_value_is_set_in_place() {
    let t = complex();
    let f = sonarr_form(&[("widget_key", "n3w")]);
    let (s, _, _) = post_h(&t, "/services/save", &f).await;
    assert_eq!(s, StatusCode::OK);
    let w = sonarr_widget(&t);
    assert_eq!(w.get("key").unwrap().as_str(), Some("n3w"));
    assert_eq!(keys(&w), ["type", "url", "key"]);
}

#[tokio::test]
async fn clear_secret_removes_it() {
    let t = complex();
    let f = sonarr_form(&[
        ("widget_key", ""),
        ("clear_widget_key", "on"),
        ("wextra_key", "enableQueue"),
        ("wextra_type", "boolean"),
        ("wextra_value", "true"),
    ]);
    let (s, _, _) = post_h(&t, "/services/save", &f).await;
    assert_eq!(s, StatusCode::OK);
    let w = sonarr_widget(&t);
    assert!(w.get("key").is_none());
    assert_eq!(keys(&w), ["type", "url", "enableQueue"]);
}

#[tokio::test]
async fn kv_auto_types() {
    let t = complex();
    let f = sonarr_form(&[
        ("widget_key", ""),
        ("wextra_key", "port"),
        ("wextra_type", "auto"),
        ("wextra_value", "8080"),
        ("wextra_key", "code"),
        ("wextra_type", "auto"),
        ("wextra_value", "08"),
    ]);
    let (s, _, _) = post_h(&t, "/services/save", &f).await;
    assert_eq!(s, StatusCode::OK);
    let w = sonarr_widget(&t);
    assert_eq!(w.get("port").unwrap(), &Value::Number(8080.into()));
    assert_eq!(w.get("code").unwrap(), &Value::String("08".into()));
}

#[tokio::test]
async fn bad_list_snippet_is_422() {
    let t = complex();
    let before = read(&t, "services.yaml");
    let f = sonarr_form(&[
        ("extra_key", "fields"),
        ("extra_type", "list"),
        ("extra_value", "a: 1"),
    ]);
    let (s, h, body) = post_h(&t, "/services/save", &f).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("fields") && !body.contains("s3cr3t"));
    assert!(h["hx-trigger"].to_str().unwrap().contains("fields"));
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn duplicate_extra_key_is_422() {
    let t = complex();
    let before = read(&t, "services.yaml");
    let f = sonarr_form(&[
        ("extra_key", "a"),
        ("extra_type", "auto"),
        ("extra_value", "1"),
        ("extra_key", "a"),
        ("extra_type", "auto"),
        ("extra_value", "2"),
    ]);
    let (s, _, body) = post_h(&t, "/services/save", &f).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("duplicate field a"));
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn rename_to_sibling_name_is_422() {
    let t = complex();
    let before = read(&t, "services.yaml");
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[("path", "0.0"), ("name", "Plex: Movies")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn stale_hash_is_409() {
    let t = complex();
    let before = read(&t, "services.yaml");
    let (s, _, _) = post(
        &t.app,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "X"),
            ("hash_services", "bad"),
            ("hash_settings", "bad"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn empty_fields_remove_keys_and_widget() {
    let t = complex();
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "Sonarr"),
            ("href", ""),
            ("icon", " x.png "),
            ("showStats", "true"),
            ("clear_widget_key", "on"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let v = parse(&read(&t, "services.yaml"));
    let media = v.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("Media")
        .unwrap();
    let sonarr = media.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("Sonarr")
        .unwrap()
        .as_mapping()
        .unwrap();
    assert!(sonarr.get("href").is_none() && sonarr.get("widget").is_none());
    assert_eq!(sonarr.get("icon").unwrap().as_str(), Some("x.png"));
    assert_eq!(sonarr.get("showStats").unwrap(), &Value::Bool(true));
}

#[tokio::test]
async fn service_rename_works() {
    let t = complex();
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &sonarr_form(&[("widget_key", "")])
            .iter()
            .map(|&(k, v)| {
                if k == "name" {
                    (k, "Sonarr 4K")
                } else {
                    (k, v)
                }
            })
            .collect::<Vec<_>>(),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(read(&t, "services.yaml").contains("- Sonarr 4K:"));
}

#[tokio::test]
async fn group_settings_panel_and_top_level_only() {
    let t = complex();
    let (s, _, body) = get(&t.app, "/groups/settings?path=0").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("Media") && body.contains("Fun"));
    let (s, _, _) = get(&t.app, "/groups/settings?path=1.1").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = post_h(&t, "/groups/settings", &[("path", "1.0"), ("name", "N")]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn group_settings_writes_layout() {
    let t = complex();
    let (s, _, _) = post_h(
        &t,
        "/groups/settings",
        &[
            ("path", "0"),
            ("name", "Media"),
            ("style", "row"),
            ("columns", "4"),
            ("tab", "Fun"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let l = Layout::from_settings(&parse(&read(&t, "settings.yaml"))).unwrap();
    let m = l.get("Media").unwrap().as_mapping().unwrap();
    assert_eq!(keys(m), ["tab", "style", "columns"]);
    assert_eq!(m.get("columns").unwrap(), &Value::Number(4.into()));
    assert_eq!(m.get("style").unwrap().as_str(), Some("row"));
}

#[tokio::test]
async fn group_bad_columns_is_422() {
    let t = complex();
    let before = read(&t, "settings.yaml");
    let (s, _, _) = post_h(
        &t,
        "/groups/settings",
        &[("path", "0"), ("name", "Media"), ("columns", "four")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&t, "settings.yaml"), before);
}

#[tokio::test]
async fn group_rename_updates_both_files() {
    let t = complex();
    let (s, _, _) = post_h(
        &t,
        "/groups/settings",
        &[("path", "0"), ("name", "Movies"), ("tab", "Fun")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let v = parse(&read(&t, "services.yaml"));
    assert!(v.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("Movies")
        .is_some());
    let l = Layout::from_settings(&parse(&read(&t, "settings.yaml"))).unwrap();
    assert_eq!(l.names(), ["Infrastructure", "Gone", "Movies"]);
    assert_eq!(l.tab("Movies").as_deref(), Some("Fun"));
}

#[tokio::test]
async fn clearing_tab_keeps_order_of_other_layout_keys() {
    let t = test_app(
        &[
            ("services.yaml", "- A:\n    - S:\n"),
            (
                "settings.yaml",
                "layout:\n  A:\n    tab: T\n    style: row\n    columns: 2\n",
            ),
        ],
        &[],
    );
    let (s, _, _) = post_h(&t, "/groups/tab", &[("path", "0"), ("tab", "")]).await;
    assert_eq!(s, StatusCode::OK);
    let l = Layout::from_settings(&parse(&read(&t, "settings.yaml"))).unwrap();
    assert_eq!(
        keys(l.get("A").unwrap().as_mapping().unwrap()),
        ["style", "columns"]
    );
}

fn secret_app() -> TestApp {
    test_app(
        &[(
            "services.yaml",
            "- G:\n    - S:\n        href: http://a\n        apiKey: hunter2\n        fields:\n          password: p\n          other: 1\n        note: hi\n",
        )],
        &[],
    )
}

fn s_fields(t: &TestApp) -> homepage_admin::yaml::Mapping {
    let v = parse(&read(t, "services.yaml"));
    let g = v.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("G")
        .unwrap();
    g.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("S")
        .unwrap()
        .as_mapping()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn renaming_blank_secret_row_keeps_value() {
    let t = secret_app();
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("href", "http://a"),
            ("extra_orig", "apiKey"),
            ("extra_key", "apiToken"),
            ("extra_type", "string"),
            ("extra_value", ""),
            ("extra_orig", "fields"),
            ("extra_key", "fields"),
            ("extra_type", "keep"),
            ("extra_value", ""),
            ("extra_orig", "note"),
            ("extra_key", "note"),
            ("extra_type", "string"),
            ("extra_value", "hi"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let f = s_fields(&t);
    assert_eq!(f.get("apiToken").unwrap().as_str(), Some("hunter2"));
    assert!(f.get("apiKey").is_none());
    assert_eq!(keys(&f), ["href", "apiToken", "fields", "note"]);
}

#[tokio::test]
async fn renaming_keep_row_keeps_nested_list() {
    let t = secret_app();
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("href", "http://a"),
            ("extra_orig", "apiKey"),
            ("extra_key", "apiKey"),
            ("extra_type", "string"),
            ("extra_value", ""),
            ("extra_orig", "fields"),
            ("extra_key", "renamed"),
            ("extra_type", "keep"),
            ("extra_value", ""),
            ("extra_orig", "note"),
            ("extra_key", "note"),
            ("extra_type", "string"),
            ("extra_value", "hi"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let f = s_fields(&t);
    assert!(f.get("fields").is_none());
    let r = f.get("renamed").unwrap().as_mapping().unwrap();
    assert_eq!(r.get("password").unwrap().as_str(), Some("p"));
    assert_eq!(keys(&f), ["href", "apiKey", "renamed", "note"]);
}

#[tokio::test]
async fn renaming_normal_row_works_and_new_row_appends() {
    let t = secret_app();
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("href", "http://a"),
            ("extra_orig", "apiKey"),
            ("extra_key", "apiKey"),
            ("extra_type", "string"),
            ("extra_value", ""),
            ("extra_orig", "fields"),
            ("extra_key", "fields"),
            ("extra_type", "keep"),
            ("extra_value", ""),
            ("extra_orig", "note"),
            ("extra_key", "memo"),
            ("extra_type", "string"),
            ("extra_value", "yo"),
            ("extra_orig", ""),
            ("extra_key", "added"),
            ("extra_type", "auto"),
            ("extra_value", "5"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let f = s_fields(&t);
    assert_eq!(keys(&f), ["href", "apiKey", "fields", "memo", "added"]);
    assert_eq!(f.get("memo").unwrap().as_str(), Some("yo"));
    assert_eq!(f.get("added").unwrap(), &Value::Number(5.into()));
}

#[tokio::test]
async fn panel_save_of_null_service_writes_a_map() {
    let t = complex();
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[("path", "0.2"), ("name", "Empty Service")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let v = parse(&read(&t, "services.yaml"));
    let media = v.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("Media")
        .unwrap();
    let e = media.as_sequence().unwrap()[2]
        .as_mapping()
        .unwrap()
        .get("Empty Service")
        .unwrap();
    assert_eq!(e, &Value::Mapping(Default::default()));
}

const STRUCTURED: &str = "- G:\n    - S:\n        description: |\n          line one\n          line two\n        ping:\n          - 10.0.0.1\n          - host.lan\n        href:\n          url: http://x\n          key: hunter2\n";

fn s_value(t: &TestApp) -> homepage_admin::yaml::Mapping {
    let v = parse(&read(t, "services.yaml"));
    v.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("G")
        .unwrap()
        .as_sequence()
        .unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("S")
        .unwrap()
        .as_mapping()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn structured_known_fields_are_read_only_and_kept() {
    let t = test_app(&[("services.yaml", STRUCTURED)], &[]);
    let before = s_value(&t);
    let (_, _, html) = get(&t.app, "/services/edit?path=0.0").await;
    assert!(!html.contains("name=\"ping\""), "{html}");
    assert!(!html.contains("name=\"href\""), "{html}");
    assert!(html.contains("host.lan"));
    assert!(!html.contains("hunter2"), "secret inside a map leaked");
    assert!(html.contains("kept as is"));
    // A browser posts nothing for them; a stray value is ignored too.
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("description", "line one\r\nline two\r\n"),
            ("href", "- 10.0.0.1"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(s_value(&t), before);
}

#[tokio::test]
async fn multiline_text_uses_textarea_and_survives_crlf() {
    let t = test_app(&[("services.yaml", STRUCTURED)], &[]);
    let (_, _, html) = get(&t.app, "/services/edit?path=0.0").await;
    assert!(
        html.contains(
            "<textarea name=\"description\" rows=\"3\" >\nline one\nline two\n</textarea>"
        ),
        "{html}"
    );
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("description", "line one\r\nline two\r\n"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        s_value(&t).get("description").unwrap().as_str(),
        Some("line one\nline two\n")
    );
}

#[tokio::test]
async fn unknown_layout_style_survives_an_unedited_save() {
    let t = test_app(
        &[
            ("services.yaml", "- G:\n    - S:\n        href: http://s\n"),
            (
                "settings.yaml",
                "layout:\n  G:\n    style: grid\n    columns: 3\n",
            ),
        ],
        &[],
    );
    let (_, _, html) = get(&t.app, "/groups/settings?path=0").await;
    assert!(
        html.contains("<option value=\"grid\" selected>grid</option>"),
        "{html}"
    );
    let style_select = html
        .split("name=\"style\"")
        .nth(1)
        .and_then(|r| r.split("</select>").next())
        .unwrap();
    assert_eq!(
        style_select.matches(" selected").count(),
        1,
        "{style_select}"
    );
    let before = read(&t, "settings.yaml");
    let (s, _, _) = post_h(
        &t,
        "/groups/settings",
        &[
            ("path", "0"),
            ("name", "G"),
            ("style", "grid"),
            ("columns", "3"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), before);
    // Still only row/column may be chosen as a new value.
    let (s, _, _) = post_h(
        &t,
        "/groups/settings",
        &[
            ("path", "0"),
            ("name", "G"),
            ("style", "masonry"),
            ("columns", "3"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

/// Posts the panel at `edit_uri` back exactly as a browser would.
async fn unedited_post(t: &TestApp, edit_uri: &str, save_uri: &str) -> StatusCode {
    let (s, _, html) = get(&t.app, edit_uri).await;
    assert_eq!(s, StatusCode::OK);
    let form = common::browser::browser_form(&html);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    post(&t.app, save_uri, &pairs).await.0
}

#[tokio::test]
async fn unedited_save_keeps_floats_that_do_not_parse_back() {
    let src = "- G:\n    - S:\n        href: http://a\n        big: 1.0e+20\n        up: .inf\n        down: -.inf\n        tiny: 1.0e-7\n";
    let t = test_app(&[("services.yaml", src)], &[]);
    // The emitter spells floats its own way (`1e20`); nothing else changes, and the
    // second save is byte-identical to the first. Literal text, not a re-emit of the source.
    let want = "- G:\n    - S:\n        href: http://a\n        big: 1e20\n        up: .inf\n        down: -.inf\n        tiny: 1e-7\n";
    for _ in 0..2 {
        assert_eq!(
            unedited_post(&t, "/services/edit?path=0.0", "/services/save").await,
            StatusCode::OK
        );
        assert_eq!(read(&t, "services.yaml"), want);
    }
    assert_eq!(parse(&read(&t, "services.yaml")), parse(src));
}

#[tokio::test]
async fn editing_a_float_row_still_applies() {
    let src = "- G:\n    - S:\n        big: 1.0e+20\n";
    let t = test_app(&[("services.yaml", src)], &[]);
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("extra_orig", "big"),
            ("extra_key", "big"),
            ("extra_type", "number"),
            ("extra_value", "7.5"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(s_value(&t).get("big").unwrap(), &Value::Number(7.5.into()));
}

#[tokio::test]
async fn tagged_map_holding_a_secret_is_shown_as_a_kept_stub() {
    let src = "- G:\n    - S:\n        href: http://a\n        auth: !custom\n          password: hunter2\n";
    let t = test_app(&[("services.yaml", src)], &[]);
    let (s, _, html) = get(&t.app, "/services/edit?path=0.0").await;
    assert_eq!(s, StatusCode::OK);
    assert!(!html.contains("hunter2"), "{html}");
    assert!(html.contains("value=\"keep\""), "{html}");
}

#[tokio::test]
async fn swapping_two_row_names_keeps_each_value() {
    let t = test_app(
        &[(
            "services.yaml",
            "- G:\n    - S:\n        a: one\n        b: two\n",
        )],
        &[],
    );
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("extra_orig", "a"),
            ("extra_key", "b"),
            ("extra_type", "string"),
            ("extra_value", "one"),
            ("extra_orig", "b"),
            ("extra_key", "a"),
            ("extra_type", "string"),
            ("extra_value", "two"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let f = s_value(&t);
    assert_eq!(f.get("a").unwrap().as_str(), Some("two"));
    assert_eq!(f.get("b").unwrap().as_str(), Some("one"));
}

#[tokio::test]
async fn renaming_a_row_to_an_existing_key_is_422() {
    let src = "- G:\n    - S:\n        a: one\n        b: two\n";
    let t = test_app(&[("services.yaml", src)], &[]);
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("extra_orig", "a"),
            ("extra_key", "b"),
            ("extra_type", "string"),
            ("extra_value", "one"),
            ("extra_orig", "b"),
            ("extra_key", "b"),
            ("extra_type", "string"),
            ("extra_value", "two"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&t, "services.yaml"), src);
}

#[tokio::test]
async fn renaming_a_row_and_typing_a_new_value_applies_both() {
    let t = test_app(
        &[(
            "services.yaml",
            "- G:\n    - S:\n        a: one\n        z: last\n",
        )],
        &[],
    );
    let (s, _, _) = post_h(
        &t,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "S"),
            ("extra_orig", "a"),
            ("extra_key", "renamed"),
            ("extra_type", "string"),
            ("extra_value", "typed"),
            ("extra_orig", "z"),
            ("extra_key", "z"),
            ("extra_type", "string"),
            ("extra_value", "last"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let f = s_value(&t);
    assert_eq!(keys(&f), ["renamed", "z"]);
    assert_eq!(f.get("renamed").unwrap().as_str(), Some("typed"));
}

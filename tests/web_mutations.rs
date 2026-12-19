mod common;
use axum::http::StatusCode;
use common::*;
use homepage_admin::model::layout::Layout;
use homepage_admin::store::ConfigFile;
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

fn group_names(t: &TestApp) -> Vec<String> {
    let v = parse(&read(t, "services.yaml"));
    v.as_sequence()
        .unwrap()
        .iter()
        .map(|g| {
            g.as_mapping()
                .unwrap()
                .iter()
                .next()
                .unwrap()
                .0
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect()
}

fn layout(t: &TestApp) -> Layout {
    Layout::from_settings(&parse(&read(t, "settings.yaml"))).unwrap()
}

/// Post with the current hashes of both files appended.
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

#[tokio::test]
async fn move_service_across_groups_saves_and_backs_up() {
    let t = complex();
    let (s, h, body) = post_h(
        &t,
        "/services/move",
        &[("from", "0.0"), ("to_parent", "1"), ("to_index", "0")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(h["hx-trigger"].to_str().unwrap().contains("Saved"));
    let v = parse(&read(&t, "services.yaml"));
    let infra = v.as_sequence().unwrap()[1]
        .as_mapping()
        .unwrap()
        .get("Infrastructure")
        .unwrap();
    assert!(infra.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("Sonarr")
        .is_some());
    assert_eq!(t.store.list_backups(ConfigFile::Services).unwrap().len(), 2);
    assert!(body.contains(&format!(
        "data-hash-services=\"{}\"",
        hash(&t, "services.yaml")
    )));
}

#[tokio::test]
async fn reorder_groups_writes_both_files() {
    let t = complex();
    let (s, _, _) = post_h(
        &t,
        "/groups/reorder",
        &[
            ("order", "Empty Group"),
            ("order", "Media"),
            ("order", "Infrastructure"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(group_names(&t), ["Empty Group", "Media", "Infrastructure"]);
    assert_eq!(
        layout(&t).names(),
        ["Empty Group", "Media", "Infrastructure", "Gone"]
    );
}

#[tokio::test]
async fn stale_hash_is_409_and_file_unchanged() {
    let t = complex();
    let before = read(&t, "services.yaml");
    let (s, h, _) = post(
        &t.app,
        "/services/move",
        &[
            ("from", "0.0"),
            ("to_parent", "1"),
            ("to_index", "0"),
            ("hash_services", "deadbeef"),
            ("hash_settings", &hash(&t, "settings.yaml")),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert!(h["hx-trigger"]
        .to_str()
        .unwrap()
        .contains("\"reload\":true"));
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn stale_settings_hash_or_missing_hash_is_409() {
    let t = complex();
    let before = read(&t, "services.yaml");
    // services-only route, stale settings hash
    let (s, _, _) = post(
        &t.app,
        "/services/move",
        &[
            ("from", "0.0"),
            ("to_parent", "1"),
            ("to_index", "0"),
            ("hash_services", &hash(&t, "services.yaml")),
            ("hash_settings", "nope"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // missing hash fields
    let (s, _, _) = post(
        &t.app,
        "/services/move",
        &[("from", "0.0"), ("to_parent", "1"), ("to_index", "0")],
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn set_and_clear_tab() {
    let t = complex();
    let (s, _, _) = post_h(&t, "/groups/tab", &[("path", "0"), ("tab", "Ops")]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tab("Media").as_deref(), Some("Ops"));
    let (s, _, _) = post_h(&t, "/groups/tab", &[("path", "0"), ("tab", "")]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tab("Media"), None);
    assert!(!read(&t, "settings.yaml").contains("Fun"));
    // non top-level path is invalid
    let (s, _, _) = post_h(&t, "/groups/tab", &[("path", "1.0"), ("tab", "X")]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn delete_top_level_group_removes_layout_entry() {
    let t = complex();
    let (s, _, _) = post_h(&t, "/items/delete", &[("path", "1")]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!group_names(&t).contains(&"Infrastructure".to_string()));
    assert!(!layout(&t).names().contains(&"Infrastructure".to_string()));
}

#[tokio::test]
async fn delete_nested_service_touches_only_services() {
    let t = complex();
    let settings = read(&t, "settings.yaml");
    let (s, _, _) = post_h(&t, "/items/delete", &[("path", "0.1")]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(!read(&t, "services.yaml").contains("Plex"));
    assert_eq!(read(&t, "settings.yaml"), settings);
}

#[tokio::test]
async fn duplicate_name_is_422_and_unchanged() {
    let t = complex();
    let before = read(&t, "services.yaml");
    let (s, _, _) = post_h(&t, "/services/new", &[("parent", "0"), ("name", "Sonarr")]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn bad_path_is_422() {
    let t = complex();
    let (s, _, _) = post_h(&t, "/items/delete", &[("path", "x.y")]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn new_group_and_service_and_duplicate() {
    let t = complex();
    let (s, _, _) = post_h(&t, "/groups/new", &[("parent", ""), ("name", "Lab")]).await;
    assert_eq!(s, StatusCode::OK);
    let names = group_names(&t);
    assert_eq!(names.last().unwrap(), "Lab");
    let path = (names.len() - 1).to_string();
    let (s, _, _) = post_h(&t, "/services/new", &[("parent", &path), ("name", "X")]).await;
    assert_eq!(s, StatusCode::OK);
    assert!(read(&t, "services.yaml").contains("- X:"));
    let (s, _, _) = post_h(&t, "/services/duplicate", &[("path", "0.0")]).await;
    assert_eq!(s, StatusCode::OK);
    let v = parse(&read(&t, "services.yaml"));
    let media = v.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("Media")
        .unwrap();
    assert!(media.as_sequence().unwrap()[1]
        .as_mapping()
        .unwrap()
        .get("Sonarr (copy)")
        .is_some());
}

/// The raw value stored for service `name` in top-level group `group`.
fn service_value(t: &TestApp, group: &str, name: &str) -> Option<Value> {
    let v = parse(&read(t, "services.yaml"));
    v.as_sequence()?.iter().find_map(|g| {
        g.as_mapping()?
            .get(group)?
            .as_sequence()?
            .iter()
            .find_map(|i| i.as_mapping()?.get(name).cloned())
    })
}

#[tokio::test]
async fn new_service_is_written_as_empty_map() {
    let t = complex();
    let (s, _, _) = post_h(&t, "/services/new", &[("parent", "0"), ("name", "Fresh")]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        service_value(&t, "Media", "Fresh"),
        Some(Value::Mapping(Default::default()))
    );
    assert!(read(&t, "services.yaml").contains("- Fresh: {}"));
    // Untouched null entries stay null.
    assert_eq!(
        service_value(&t, "Media", "Empty Service"),
        Some(Value::Null)
    );
}

#[tokio::test]
async fn reorder_that_only_permutes_layout_keys_is_written() {
    let t = test_app(
        &[
            ("services.yaml", "- A:\n    - S1:\n        href: http://a\n- B:\n    - S2:\n        href: http://b\n"),
            ("settings.yaml", "layout:\n  A:\n    style: row\n  B:\n    style: row\n"),
        ],
        &[],
    );
    let (hs, ht) = (hash(&t, "services.yaml"), hash(&t, "settings.yaml"));
    let (s, _, body) = post(
        &t.app,
        "/groups/reorder",
        &[
            ("order", "B"),
            ("order", "A"),
            ("hash_services", &hs),
            ("hash_settings", &ht),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(layout(&t).names(), ["B", "A"]);
    let on_disk = read(&t, "settings.yaml");
    assert!(
        on_disk.find("B:").unwrap() < on_disk.find("A:").unwrap(),
        "{on_disk}"
    );
    let (_, _, board) = get(&t.app, "/services/board").await;
    assert!(
        board.find(">B<").unwrap() < board.find(">A<").unwrap(),
        "{board}"
    );
}

// ---- P1-L75: gaps in the mutation tests -------------------------------------

#[tokio::test]
async fn move_within_the_same_list_reorders() {
    let t = complex();
    let (s, _, b) = post_h(
        &t,
        "/services/move",
        &[("from", "0.0"), ("to_parent", "0"), ("to_index", "2")],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let v = parse(&read(&t, "services.yaml"));
    let media = v.as_sequence().unwrap()[0]
        .as_mapping()
        .unwrap()
        .get("Media")
        .unwrap()
        .as_sequence()
        .unwrap()
        .iter()
        .map(|i| {
            i.as_mapping()
                .unwrap()
                .iter()
                .next()
                .unwrap()
                .0
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect::<Vec<_>>();
    assert_eq!(media.len(), 3);
    assert_eq!(media[0], "Plex: Movies");
    assert!(media.contains(&"Sonarr".to_string()));
}

#[tokio::test]
async fn group_names_with_punctuation_and_unicode_round_trip() {
    for name in ["R&D <x> \"q\" #1: ok", "Café ☕ 日本", "a: b", "yes"] {
        let t = complex();
        let (s, _, b) = post_h(&t, "/groups/new", &[("parent", ""), ("name", name)]).await;
        assert_eq!(s, StatusCode::OK, "{name}: {b}");
        assert!(group_names(&t).contains(&name.to_string()), "{name}");
        // The board shows it escaped, and the group panel saves unedited without a change.
        let idx = group_names(&t).len() - 1;
        let before = (read(&t, "services.yaml"), read(&t, "settings.yaml"));
        let (s, _, html) = get(&t.app, &format!("/groups/settings?path={idx}")).await;
        assert_eq!(s, StatusCode::OK);
        let form = common::browser::browser_form(&html);
        let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let (s, _, _) = post(&t.app, "/groups/settings", &pairs).await;
        assert_eq!(s, StatusCode::OK, "{name}");
        assert_eq!(read(&t, "services.yaml"), before.0, "{name}");
        assert_eq!(read(&t, "settings.yaml"), before.1, "{name}");
        // Tab names too.
        let (s, _, _) = post_h(
            &t,
            "/groups/tab",
            &[("path", &idx.to_string()), ("tab", name)],
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{name}");
        assert_eq!(layout(&t).tab(name).as_deref(), Some(name));
    }
}

#[tokio::test]
async fn set_tab_leaves_services_bytes_and_other_settings_keys() {
    let t = complex();
    let services = read(&t, "services.yaml");
    let settings = read(&t, "settings.yaml");
    let (s, _, _) = post_h(&t, "/groups/tab", &[("path", "2"), ("tab", "New")]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "services.yaml"), services);
    let after = read(&t, "settings.yaml");
    let (before_top, _) = settings.split_once("layout:").unwrap();
    assert!(after.starts_with(before_top));
    assert_eq!(layout(&t).tab("Empty Group").as_deref(), Some("New"));
    assert_eq!(layout(&t).tab("Infrastructure").as_deref(), Some("Ops"));
}

#[tokio::test]
async fn empty_names_are_422_on_new_and_rename() {
    let t = complex();
    let before = (read(&t, "services.yaml"), read(&t, "settings.yaml"));
    for (uri, form) in [
        ("/groups/new", vec![("parent", ""), ("name", "")]),
        ("/groups/new", vec![("parent", ""), ("name", "   ")]),
        ("/services/new", vec![("parent", "0"), ("name", "")]),
    ] {
        let (s, _, _) = post_h(&t, uri, &form).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{uri} {form:?}");
    }
    let (_, _, html) = get(&t.app, "/groups/settings?path=0").await;
    let mut form = common::browser::browser_form(&html);
    for (k, v) in form.iter_mut() {
        if k == "name" {
            *v = "  ".into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/groups/settings", &pairs).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&t, "services.yaml"), before.0);
    assert_eq!(read(&t, "settings.yaml"), before.1);
}

#[tokio::test]
async fn stale_hash_on_tab_and_pair_routes_is_409() {
    let routes: Vec<(&str, Vec<(&str, &str)>)> = vec![
        ("/groups/tab", vec![("path", "0"), ("tab", "Zed")]),
        (
            "/groups/reorder",
            vec![
                ("order", "Empty Group"),
                ("order", "Media"),
                ("order", "Infrastructure"),
            ],
        ),
        ("/items/delete", vec![("path", "0")]),
        ("/groups/settings", vec![("path", "0"), ("name", "Renamed")]),
    ];
    for stale_services in [true, false] {
        let t = complex();
        let (hs, ht) = (hash(&t, "services.yaml"), hash(&t, "settings.yaml"));
        let before = (read(&t, "services.yaml"), read(&t, "settings.yaml"));
        for (uri, form) in &routes {
            let mut f = form.clone();
            if stale_services {
                f.push(("hash_services", "deadbeef"));
                f.push(("hash_settings", &ht));
            } else {
                f.push(("hash_services", &hs));
                f.push(("hash_settings", "deadbeef"));
            }
            let (s, _, _) = post(&t.app, uri, &f).await;
            assert_eq!(
                s,
                StatusCode::CONFLICT,
                "{uri} stale_services={stale_services}"
            );
        }
        assert_eq!(read(&t, "services.yaml"), before.0);
        assert_eq!(read(&t, "settings.yaml"), before.1);
    }
}

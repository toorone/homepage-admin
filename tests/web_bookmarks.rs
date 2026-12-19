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

fn app() -> TestApp {
    test_app(
        &[
            ("services.yaml", &user("services.yaml")),
            ("settings.yaml", &user("settings.yaml")),
            ("bookmarks.yaml", &user("bookmarks.yaml")),
        ],
        &[],
    )
}

fn hashes(t: &TestApp) -> (String, String) {
    (hash(t, "bookmarks.yaml"), hash(t, "settings.yaml"))
}

#[tokio::test]
async fn board_shows_groups_in_effective_order() {
    let t = app();
    let (s, _, body) = get(&t.app, "/bookmarks").await;
    assert_eq!(s, StatusCode::OK);
    let pos = |n: &str| body.find(&format!("data-name=\"{n}\"")).unwrap();
    // Settings layout lists groups in its own order; the rest follow in file order.
    let doc = parse(&user("bookmarks.yaml")).unwrap();
    assert_eq!(doc.as_sequence().unwrap().len(), 6);
    assert!(pos("Local Lan") < pos("Developer"));
    // A layout entry moves a group to the front.
    let t2 = test_app(
        &[
            ("settings.yaml", "layout:\n  Developer:\n    style: row\n"),
            ("bookmarks.yaml", &user("bookmarks.yaml")),
        ],
        &[],
    );
    let (_, _, b2) = get(&t2.app, "/bookmarks").await;
    let p2 = |n: &str| b2.find(&format!("data-name=\"{n}\"")).unwrap();
    assert!(p2("Developer") < p2("Local Lan"));
    assert!(body.contains("data-url-move=\"/bookmarks/move\""));
    assert!(body.contains("data-url-reorder=\"/bookmarks/groups/reorder\""));
    assert!(body.contains(&format!(
        "data-hash-bookmarks=\"{}\"",
        hash(&t, "bookmarks.yaml")
    )));
    assert!(body.contains("12 bookmarks in 6 groups"));
    // Tile fallback: abbr, then first letter.
    assert!(body.contains("<span class=\"initial\">GH</span>"));
    assert!(body.contains("<span class=\"initial\">R</span>"));
    let (_, _, frag) = get(&t.app, "/bookmarks/board").await;
    assert!(frag.starts_with("<div id=\"board\"") || frag.contains("id=\"board\""));
}

#[tokio::test]
async fn move_and_reorder_write_files() {
    let t = app();
    let (hb, hs) = hashes(&t);
    let settings_before = read(&t, "settings.yaml");
    let (s, _, _) = post(
        &t.app,
        "/bookmarks/move",
        &[
            ("from", "0.0"),
            ("to_parent", "1"),
            ("to_index", "0"),
            ("hash_bookmarks", &hb),
            ("hash_settings", &hs),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let doc = read(&t, "bookmarks.yaml");
    assert!(doc.find("Router").unwrap() < doc.find("Blog").unwrap());
    assert!(doc.find("Router").unwrap() > doc.find("Projects").unwrap());
    assert_eq!(read(&t, "settings.yaml"), settings_before);

    let (hb, hs) = hashes(&t);
    let order = [
        "Developer",
        "Local Lan",
        "Projects",
        "Cloud Hosting",
        "Social & News",
        "Video Entertainment",
    ];
    let mut form: Vec<(&str, &str)> = order.iter().map(|n| ("order", *n)).collect();
    form.push(("hash_bookmarks", &hb));
    form.push(("hash_settings", &hs));
    let (s, _, b) = post(&t.app, "/bookmarks/groups/reorder", &form).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let doc = read(&t, "bookmarks.yaml");
    assert!(doc.find("Developer").unwrap() < doc.find("Local Lan").unwrap());
    // No new top-level keys in settings.
    let before = parse(&settings_before).unwrap();
    let after = parse(&read(&t, "settings.yaml")).unwrap();
    let keys = |v: &homepage_admin::yaml::Value| {
        v.as_mapping()
            .unwrap()
            .keys()
            .map(|k| k.as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&before), keys(&after));
}

#[tokio::test]
async fn stale_hash_is_409_and_unchanged() {
    let t = app();
    let before = read(&t, "bookmarks.yaml");
    let hs = hash(&t, "settings.yaml");
    for (uri, form) in [
        (
            "/bookmarks/move",
            vec![("from", "0.0"), ("to_parent", "1"), ("to_index", "0")],
        ),
        ("/bookmarks/delete", vec![("path", "0.0")]),
        ("/bookmarks/new", vec![("parent", "0"), ("name", "X")]),
    ] {
        let mut f = form.clone();
        f.push(("hash_bookmarks", "deadbeef"));
        f.push(("hash_settings", &hs));
        let (s, _, _) = post(&t.app, uri, &f).await;
        assert_eq!(s, StatusCode::CONFLICT, "{uri}");
    }
    // Missing hashes count as stale.
    let (s, _, _) = post(&t.app, "/bookmarks/delete", &[("path", "0.0")]).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(read(&t, "bookmarks.yaml"), before);
}

#[tokio::test]
async fn edit_panel_and_save() {
    let t = app();
    let (s, _, html) = get(&t.app, "/bookmarks/edit?path=0.0").await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains("http://192.168.1.1/"));
    let mut form = browser_form(&html);
    for (k, v) in form.iter_mut() {
        if k == "href" {
            *v = "http://10.0.0.1/".into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, b) = post(&t.app, "/bookmarks/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let doc = read(&t, "bookmarks.yaml");
    assert!(doc.contains("http://10.0.0.1/") && !doc.contains("http://192.168.1.1/"));
    assert!(doc.contains("icon: router.png") && doc.contains("File storage"));
}

#[tokio::test]
async fn group_rename_and_new_delete_duplicate() {
    let t = app();
    let (hb, hs) = hashes(&t);
    let (s, _, _) = post(
        &t.app,
        "/bookmarks/new",
        &[
            ("parent", "0"),
            ("name", "Switch"),
            ("hash_bookmarks", &hb),
            ("hash_settings", &hs),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(read(&t, "bookmarks.yaml").contains("Switch"));
    let (hb, hs) = hashes(&t);
    let (s, _, _) = post(
        &t.app,
        "/bookmarks/groups/new",
        &[
            ("parent", ""),
            ("name", "Tools"),
            ("hash_bookmarks", &hb),
            ("hash_settings", &hs),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (hb, hs) = hashes(&t);
    let (s, _, _) = post(
        &t.app,
        "/bookmarks/duplicate",
        &[
            ("path", "0.0"),
            ("hash_bookmarks", &hb),
            ("hash_settings", &hs),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        read(&t, "bookmarks.yaml").contains("Router copy")
            || read(&t, "bookmarks.yaml").matches("Router").count() == 2
    );
    let (hb, hs) = hashes(&t);
    let (s, _, _) = post(
        &t.app,
        "/bookmarks/delete",
        &[
            ("path", "0"),
            ("hash_bookmarks", &hb),
            ("hash_settings", &hs),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(!read(&t, "bookmarks.yaml").contains("Local Lan"));

    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=0").await;
    let mut form = browser_form(&html);
    for (k, v) in form.iter_mut() {
        if k == "name" {
            *v = "Cloud".into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, b) = post(&t.app, "/bookmarks/groups/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(read(&t, "bookmarks.yaml").contains("- Cloud:"));
}

#[tokio::test]
async fn golden_bookmarks_unedited_save() {
    let t = app();
    let orig = parse(&user("bookmarks.yaml")).unwrap();
    let mut first: Option<String> = None;
    let mut panels: Vec<(String, &str)> = Vec::new();
    for (gi, g) in orig.as_sequence().unwrap().iter().enumerate() {
        panels.push((
            format!("/bookmarks/groups/edit?path={gi}"),
            "/bookmarks/groups/edit",
        ));
        let (_, items) = g.as_mapping().unwrap().iter().next().unwrap();
        for ii in 0..items.as_sequence().unwrap().len() {
            panels.push((format!("/bookmarks/edit?path={gi}.{ii}"), "/bookmarks/edit"));
        }
    }
    for round in 0..2 {
        for (panel, save) in &panels {
            let (s, _, html) = get(&t.app, panel).await;
            assert_eq!(s, StatusCode::OK, "{panel}");
            let form = browser_form(&html);
            assert!(form.iter().any(|(k, _)| k == "hash_bookmarks"), "{panel}");
            let pairs: Vec<(&str, &str)> =
                form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let (s, _, b) = post(&t.app, save, &pairs).await;
            assert_eq!(s, StatusCode::OK, "{panel}: {b}");
            let now = read(&t, "bookmarks.yaml");
            assert_eq!(parse(&now).unwrap(), orig, "{panel}");
            // The first bookmark save may normalise formatting; after that bytes are fixed.
            if first.is_none() && panel.contains("/bookmarks/edit") {
                first = Some(now);
            } else if let Some(f) = &first {
                assert_eq!(&now, f, "bytes changed after {panel} (round {round})");
            }
        }
    }
}

#[tokio::test]
async fn unusual_shapes_survive_edit() {
    let src = "- G:\n    - A:\n        abbr: AA\n    - B:\n        - href: http://b/\n        - href: http://second/\n    - C:\n";
    let t = test_app(&[("bookmarks.yaml", src)], &[]);
    for p in ["0.0", "0.1", "0.2"] {
        let (s, _, html) = get(&t.app, &format!("/bookmarks/edit?path={p}")).await;
        assert_eq!(s, StatusCode::OK);
        let form = browser_form(&html);
        let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let (s, _, b) = post(&t.app, "/bookmarks/edit", &pairs).await;
        assert_eq!(s, StatusCode::OK, "{b}");
    }
    // Unedited saves write the fixture as the emitter spells it (`C: null`), nothing else.
    let emitted = homepage_admin::yaml::emit(&parse(src).unwrap());
    assert_eq!(read(&t, "bookmarks.yaml"), emitted);
}

#[tokio::test]
async fn malformed_bookmarks_shows_error_page() {
    let bad = "Dev: []\n";
    let t = test_app(&[("bookmarks.yaml", bad)], &[]);
    let (s, _, body) = get(&t.app, "/bookmarks").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("href=\"/history/bookmarks.yaml\""));
    assert!(
        body.contains("href=\"/files/bookmarks.yaml\""),
        "raw editor link"
    );
    assert_eq!(read(&t, "bookmarks.yaml"), bad);
}

#[tokio::test]
async fn empty_config_renders_empty_state() {
    let t = test_app(&[], &[]);
    let (s, _, body) = get(&t.app, "/bookmarks").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("No bookmark groups yet"));
}

#[tokio::test]
async fn nav_marks_current_page() {
    let t = app();
    let (_, _, body) = get(&t.app, "/bookmarks").await;
    assert!(body.contains("href=\"/bookmarks\" aria-current=\"page\""));
    assert!(!body.contains("href=\"/services\" aria-current"));
    let (_, _, s) = get(&t.app, "/services").await;
    for l in [
        "/bookmarks",
        "/widgets",
        "/settings",
        "/docker",
        "/files",
        "/history",
    ] {
        assert!(s.contains(&format!("href=\"{l}\"")), "{l}");
    }
}

#[tokio::test]
async fn pinned_group_reorder_is_422() {
    let t = test_app(
        &[
            ("settings.yaml", "layout:\n  Developer: {}\n"),
            ("bookmarks.yaml", &user("bookmarks.yaml")),
        ],
        &[],
    );
    let (hb, hs) = hashes(&t);
    let (b0, s0) = (read(&t, "bookmarks.yaml"), read(&t, "settings.yaml"));
    // Effective order is Developer first; drag Local Lan above it.
    let order = [
        "Local Lan",
        "Developer",
        "Projects",
        "Cloud Hosting",
        "Social & News",
        "Video Entertainment",
    ];
    let mut form: Vec<(&str, &str)> = order.iter().map(|n| ("order", *n)).collect();
    form.push(("hash_bookmarks", &hb));
    form.push(("hash_settings", &hs));
    let (s, _, body) = post(&t.app, "/bookmarks/groups/reorder", &form).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body.contains("keeps its place"));
    assert_eq!(read(&t, "bookmarks.yaml"), b0);
    assert_eq!(read(&t, "settings.yaml"), s0);
}

#[tokio::test]
async fn realisable_reorder_renders_posted_order() {
    let t = app();
    let (hb, hs) = hashes(&t);
    let order = [
        "Video Entertainment",
        "Local Lan",
        "Projects",
        "Cloud Hosting",
        "Developer",
        "Social & News",
    ];
    let mut form: Vec<(&str, &str)> = order.iter().map(|n| ("order", *n)).collect();
    form.push(("hash_bookmarks", &hb));
    form.push(("hash_settings", &hs));
    let (s, _, body) = post(&t.app, "/bookmarks/groups/reorder", &form).await;
    assert_eq!(s, StatusCode::OK);
    // Exactly the six groups, in exactly the posted order.
    let shown: Vec<String> = body
        .split("data-name=\"")
        .skip(1)
        .map(|r| r[..r.find('"').unwrap()].replace("&amp;", "&"))
        .collect();
    assert_eq!(shown, order);
}

#[tokio::test]
async fn every_post_route_rejects_stale_hashes() {
    let routes: Vec<(&str, Vec<(&str, &str)>)> = vec![
        (
            "/bookmarks/move",
            vec![("from", "0.0"), ("to_parent", "1"), ("to_index", "0")],
        ),
        ("/bookmarks/groups/reorder", vec![("order", "Local Lan")]),
        ("/bookmarks/new", vec![("parent", "0"), ("name", "X")]),
        ("/bookmarks/groups/new", vec![("parent", ""), ("name", "X")]),
        ("/bookmarks/delete", vec![("path", "0.0")]),
        ("/bookmarks/duplicate", vec![("path", "0.0")]),
        ("/bookmarks/edit", vec![("path", "0.0"), ("name", "Router")]),
        (
            "/bookmarks/groups/edit",
            vec![("path", "0"), ("name", "Zed")],
        ),
    ];
    for stale_bookmarks in [true, false] {
        let t = app();
        let (hb, hs) = hashes(&t);
        let files = (read(&t, "bookmarks.yaml"), read(&t, "settings.yaml"));
        for (uri, form) in &routes {
            let mut f = form.clone();
            if stale_bookmarks {
                f.push(("hash_bookmarks", "deadbeef"));
                f.push(("hash_settings", &hs));
            } else {
                f.push(("hash_bookmarks", &hb));
                f.push(("hash_settings", "deadbeef"));
            }
            let (s, _, _) = post(&t.app, uri, &f).await;
            assert_eq!(
                s,
                StatusCode::CONFLICT,
                "{uri} stale_bookmarks={stale_bookmarks}"
            );
        }
        assert_eq!(read(&t, "bookmarks.yaml"), files.0);
        assert_eq!(read(&t, "settings.yaml"), files.1);
    }
}

#[tokio::test]
async fn bad_paths() {
    let t = app();
    let (s, _, _) = get(&t.app, "/bookmarks/edit?path=99.0").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _, _) = get(&t.app, "/bookmarks/edit?path=x").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (hb, hs) = hashes(&t);
    let (s, _, _) = post(
        &t.app,
        "/bookmarks/delete",
        &[
            ("path", "9"),
            ("hash_bookmarks", &hb),
            ("hash_settings", &hs),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[test]
fn host_of_takes_authority_first() {
    use homepage_admin::web::board::host_of;
    assert_eq!(host_of("http://h/a@b"), "h");
    assert_eq!(host_of("https://u:p@h:8080/x?y"), "h:8080");
    assert_eq!(host_of("http://192.168.1.1/"), "192.168.1.1");
}

#[tokio::test]
async fn group_panel_save_leaves_file_untouched_and_shapes_are_byte_stable() {
    let t = app();
    let before = read(&t, "bookmarks.yaml");
    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=0").await;
    assert!(html.contains("<span class=\"initial\">L</span>"));
    let form = browser_form(&html);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/bookmarks/groups/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "bookmarks.yaml"), before);

    let src = "- G:\n    - A:\n        abbr: AA\n    - B:\n        - href: http://b/\n        - href: http://second/\n    - C:\n";
    let t = test_app(&[("bookmarks.yaml", src)], &[]);
    let mut first: Option<String> = Some(homepage_admin::yaml::emit(&parse(src).unwrap()));
    for _ in 0..2 {
        for p in ["0.0", "0.1", "0.2"] {
            let (_, _, html) = get(&t.app, &format!("/bookmarks/edit?path={p}")).await;
            let form = browser_form(&html);
            let pairs: Vec<(&str, &str)> =
                form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let (s, _, _) = post(&t.app, "/bookmarks/edit", &pairs).await;
            assert_eq!(s, StatusCode::OK);
            let now = read(&t, "bookmarks.yaml");
            match &first {
                None => first = Some(now),
                Some(f) => assert_eq!(&now, f, "{p}"),
            }
        }
    }
}

#[tokio::test]
async fn padded_names_survive_unedited_save_but_changed_names_are_trimmed() {
    let src = "- \" Pad \":\n    - \" Item \":\n        - href: http://a/\n";
    let t = test_app(&[("bookmarks.yaml", src)], &[]);
    let before = read(&t, "bookmarks.yaml");
    let (_, _, html) = get(&t.app, "/bookmarks/edit?path=0.0").await;
    let form = browser_form(&html);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, b) = post(&t.app, "/bookmarks/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(read(&t, "bookmarks.yaml"), before);

    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=0").await;
    let form = browser_form(&html);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, b) = post(&t.app, "/bookmarks/groups/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(read(&t, "bookmarks.yaml"), before);

    // A changed name is still trimmed.
    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=0").await;
    let mut form = browser_form(&html);
    for (k, v) in form.iter_mut() {
        if k == "name" {
            *v = "  New  ".into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/bookmarks/groups/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    assert!(read(&t, "bookmarks.yaml").contains("- New:"));
}

#[tokio::test]
async fn reorder_without_layout_change_leaves_settings_history_alone() {
    use homepage_admin::store::ConfigFile;
    let t = app();
    let (hb, hs) = hashes(&t);
    let settings = read(&t, "settings.yaml");
    let order = [
        "Developer",
        "Local Lan",
        "Projects",
        "Cloud Hosting",
        "Social & News",
        "Video Entertainment",
    ];
    let mut form: Vec<(&str, &str)> = order.iter().map(|n| ("order", *n)).collect();
    form.push(("hash_bookmarks", &hb));
    form.push(("hash_settings", &hs));
    let (s, _, b) = post(&t.app, "/bookmarks/groups/reorder", &form).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(read(&t, "settings.yaml"), settings);
    assert!(t
        .store
        .list_backups(ConfigFile::Settings)
        .unwrap()
        .is_empty());
    assert!(!t
        .store
        .list_backups(ConfigFile::Bookmarks)
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn bookmark_reorder_permuting_layout_keys_is_written() {
    let t = test_app(
        &[
            ("bookmarks.yaml", "- A:\n    - X:\n        - href: http://x\n- B:\n    - Y:\n        - href: http://y\n"),
            ("settings.yaml", "layout:\n  A:\n    style: row\n  B:\n    style: row\n"),
        ],
        &[],
    );
    let (hb, hs) = hashes(&t);
    let form = [
        ("order", "B"),
        ("order", "A"),
        ("hash_bookmarks", hb.as_str()),
        ("hash_settings", hs.as_str()),
    ];
    let (s, _, body) = post(&t.app, "/bookmarks/groups/reorder", &form).await;
    assert_eq!(s, StatusCode::OK, "{body}");
    let on_disk = read(&t, "settings.yaml");
    assert!(
        on_disk.find("B:").unwrap() < on_disk.find("A:").unwrap(),
        "{on_disk}"
    );
    let bm = read(&t, "bookmarks.yaml");
    assert!(bm.find("- B:").unwrap() < bm.find("- A:").unwrap(), "{bm}");
}

#[tokio::test]
async fn bookmarks_tab_bar_contract() {
    let t = test_app(
        &[
            ("services.yaml", "- A:\n    - S1:\n- B:\n    - S2:\n"),
            (
                "settings.yaml",
                "layout:\n  A:\n    tab: t1\n  Gone:\n    tab: stale\n  B:\n    tab: t2\n  Books:\n    tab: bk\n",
            ),
            (
                "bookmarks.yaml",
                "- Books:\n    - X:\n        - href: http://x/\n- Other:\n    - Y:\n        - href: http://y/\n",
            ),
        ],
        &[],
    );
    let (_, _, body) = get(&t.app, "/bookmarks").await;
    assert!(body.contains("data-board=\"bookmarks\""));
    assert!(body.contains("data-url-tab=\"/bookmarks/groups/tab\""));
    assert!(body.contains("data-url-tab-reorder=\"/tabs/reorder\""));
    let start = body
        .find("<nav class=\"tabs\" aria-label=\"Dashboard tabs\">")
        .expect("bar");
    let bar = &body[start..start + body[start..].find("</nav>").unwrap()];
    assert!(bar.contains("class=\"all\" data-tab=\"\""));
    assert!(
        bar.contains("class=\"tab empty\" data-tab=\"t1\" title=\"Used on the Services board\"")
    );
    assert!(bar.contains(
        "class=\"tab empty\" data-tab=\"stale\" title=\"Not used by any group on this board\""
    ));
    assert!(bar.contains("class=\"tab\" data-tab=\"bk\""));
    assert!(bar.contains("hx-get=\"/tabs/new?board=bookmarks\""));
    assert!(bar.contains("/tabs/rename?board=bookmarks&amp;name=bk"));
    assert!(body.contains("data-name=\"Books\" data-tab=\"bk\""));
    assert!(body.contains("data-name=\"Other\" data-tab=\"\""));
    assert!(body.contains("<span class=\"tab-badge\">bk</span>"));
    assert!(body.contains("<span class=\"tab-badge every\">Every tab</span>"));
    assert!(!body.contains("id=\"tab-options\""));
    // No groups, no bar.
    let (_, _, empty) = get(&test_app(&[], &[]).app, "/bookmarks").await;
    assert!(!empty.contains("<nav class=\"tabs\""));
}

#[tokio::test]
async fn group_panel_change_touches_only_that_layout_key() {
    let t = app();
    let before = parse(&read(&t, "settings.yaml")).unwrap();
    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=3").await;
    let mut form = browser_form(&html);
    assert!(form.iter().any(|(k, v)| k == "name" && v == "Developer"));
    for (k, v) in form.iter_mut() {
        if k == "tab" {
            *v = "Docs".into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, b) = post(&t.app, "/bookmarks/groups/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let after = parse(&read(&t, "settings.yaml")).unwrap();
    let (b, a) = (before.as_mapping().unwrap(), after.as_mapping().unwrap());
    assert_eq!(a.len(), b.len());
    for (k, v) in b.iter() {
        if k.as_str() != Some("layout") {
            assert_eq!(a.get(k.as_str().unwrap()), Some(v), "{k:?}");
        }
    }
    let (bl, al) = (
        b.get("layout").unwrap().as_mapping().unwrap(),
        a.get("layout").unwrap().as_mapping().unwrap(),
    );
    assert_eq!(al.len(), bl.len() + 1);
    for (k, v) in bl.iter() {
        assert_eq!(al.get(k.as_str().unwrap()), Some(v), "{k:?}");
    }
    let dev = al.get("Developer").unwrap().as_mapping().unwrap();
    assert_eq!(dev.len(), 1);
    assert_eq!(dev.get("tab").unwrap().as_str(), Some("Docs"));
}

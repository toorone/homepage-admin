mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;
use homepage_admin::model::layout::Layout;
use homepage_admin::yaml::parse;

const SERVICES: &str = "- A:\n    - Svc A:\n        href: http://a/\n- B:\n    - Svc B:\n        href: http://b/\n- C:\n    - Svc C:\n        href: http://c/\n";
const BOOKMARKS: &str = "- A:\n    - Bm A:\n        - href: http://ba/\n- Z:\n    - Bm Z:\n        - href: http://bz/\n";
const SETTINGS: &str = "title: T\nlayout:\n  A:\n    tab: One\n  B:\n    style: row\n  C:\n    tab: Two\n    columns: 2\n";

fn app_with(settings: &str) -> TestApp {
    test_app(
        &[
            ("services.yaml", SERVICES),
            ("bookmarks.yaml", BOOKMARKS),
            ("settings.yaml", settings),
        ],
        &[],
    )
}

fn app() -> TestApp {
    app_with(SETTINGS)
}

fn layout(t: &TestApp) -> Layout {
    Layout::from_settings(&parse(&read(t, "settings.yaml")).unwrap()).unwrap()
}

async fn post_t(
    t: &TestApp,
    uri: &str,
    form: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, String) {
    let hs = hash(t, "settings.yaml");
    let mut f = form.to_vec();
    f.push(("hash_settings", &hs));
    post(&t.app, uri, &f).await
}

struct Files(String, String, String);
fn files(t: &TestApp) -> Files {
    Files(
        read(t, "services.yaml"),
        read(t, "bookmarks.yaml"),
        read(t, "settings.yaml"),
    )
}

#[tokio::test]
async fn new_tab_sets_tab_on_chosen_groups_and_touches_only_settings() {
    let t = app();
    let before = files(&t);
    let (s, h, body) = post_t(
        &t,
        "/tabs/new",
        &[
            ("board", "services"),
            ("name", "  Three "),
            ("groups", "B"),
            ("groups", "C"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(h.get("HX-Trigger").is_some());
    assert!(body.contains("id=\"board\""));
    let l = layout(&t);
    assert_eq!(l.tab("A").as_deref(), Some("One"));
    assert_eq!(l.tab("B").as_deref(), Some("Three"));
    assert_eq!(l.tab("C").as_deref(), Some("Three"));
    assert_eq!(l.names(), ["A", "B", "C"]);
    let b = l.get("B").unwrap().as_mapping().unwrap();
    assert_eq!(b.get("style").and_then(|v| v.as_str()), Some("row"));
    assert!(read(&t, "settings.yaml").starts_with("title: T\n"));
    assert_eq!(read(&t, "services.yaml"), before.0);
    assert_eq!(read(&t, "bookmarks.yaml"), before.1);
}

#[tokio::test]
async fn new_tab_on_bookmarks_board_uses_bookmark_groups_and_answers_with_that_board() {
    let t = app();
    let (s, _, body) = post_t(
        &t,
        "/tabs/new",
        &[("board", "bookmarks"), ("name", "Links"), ("groups", "Z")],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert!(body.contains("Bm Z"), "bookmarks board returned");
    assert!(!body.contains("Svc B"));
    let l = layout(&t);
    assert_eq!(l.tab("Z").as_deref(), Some("Links"));
    assert_eq!(l.names(), ["A", "B", "C", "Z"]);
    // B is a service group, not a bookmark group.
    let (s, _, _) = post_t(
        &t,
        "/tabs/new",
        &[("board", "bookmarks"), ("name", "X"), ("groups", "B")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn new_tab_refusals() {
    let t = app();
    let before = files(&t);
    for (form, want) in [
        (
            vec![("board", "services"), ("name", "X")],
            "Pick at least one group. Homepage only shows a tab that has a group on it.",
        ),
        (
            vec![("board", "services"), ("name", "  "), ("groups", "A")],
            "Give the tab a name.",
        ),
        (
            vec![("board", "services"), ("name", "one"), ("groups", "B")],
            "too close to the tab",
        ),
        (
            vec![("board", "services"), ("name", "X"), ("groups", "Nope")],
            "no group called",
        ),
        (
            vec![("board", "other"), ("name", "X"), ("groups", "A")],
            "There is no board called \u{201c}other\u{201d}. Reload and try again.",
        ),
        (
            vec![("name", "X"), ("groups", "A")],
            "There is no board called \u{201c}\u{201d}. Reload and try again.",
        ),
    ] {
        let (s, _, b) = post_t(&t, "/tabs/new", &form).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{form:?}");
        assert!(b.contains(want), "{form:?}: {b}");
    }
    assert_eq!(read(&t, "settings.yaml"), before.2);
}

#[tokio::test]
async fn exact_name_match_merges_instead_of_clashing() {
    let t = app();
    let (s, _, _) = post_t(
        &t,
        "/tabs/new",
        &[("board", "services"), ("name", "One"), ("groups", "B")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tab_users("One"), ["A", "B"]);
}

#[tokio::test]
async fn rename_tab_moves_every_user_and_validates() {
    let t = app();
    let before = files(&t);
    let (s, _, b) = post_t(
        &t,
        "/tabs/rename",
        &[("board", "services"), ("from", "Two"), ("to", "ONE")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("too close"), "{b}");
    for (from, to) in [("Nope", "X"), ("Two", "")] {
        let (s, _, _) = post_t(
            &t,
            "/tabs/rename",
            &[("board", "services"), ("from", from), ("to", to)],
        )
        .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{from}->{to}");
    }
    assert_eq!(read(&t, "settings.yaml"), before.2);
    // Renaming to a different case of itself is allowed.
    let (s, _, _) = post_t(
        &t,
        "/tabs/rename",
        &[("board", "bookmarks"), ("from", "Two"), ("to", "TWO")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tab("C").as_deref(), Some("TWO"));
    // Merge onto an existing tab (exact name).
    let (s, _, _) = post_t(
        &t,
        "/tabs/rename",
        &[("board", "services"), ("from", "TWO"), ("to", "One")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tabs(), ["One"]);
    assert_eq!(layout(&t).tab_users("One"), ["A", "C"]);
    assert_eq!(read(&t, "services.yaml"), before.0);
    assert_eq!(read(&t, "bookmarks.yaml"), before.1);
}

#[tokio::test]
async fn rename_to_same_name_writes_nothing() {
    let t = app();
    let before = files(&t);
    let (s, _, _) = post_t(
        &t,
        "/tabs/rename",
        &[("board", "services"), ("from", "One"), ("to", " One ")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), before.2);
}

#[tokio::test]
async fn delete_tab_keeps_groups_and_other_keys() {
    let t = app();
    let before = files(&t);
    let (s, _, _) = post_t(
        &t,
        "/tabs/delete",
        &[("board", "services"), ("name", "Two")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let l = layout(&t);
    assert_eq!(l.tabs(), ["One"]);
    assert_eq!(l.names(), ["A", "B", "C"]);
    let c = l.get("C").unwrap().as_mapping().unwrap();
    assert_eq!(c.get("columns").and_then(|v| v.as_i64()), Some(2));
    assert_eq!(read(&t, "services.yaml"), before.0);
    let (s, _, _) = post_t(
        &t,
        "/tabs/delete",
        &[("board", "services"), ("name", "Nope")],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn stale_tab_used_only_by_gone_group_can_be_deleted_and_renamed() {
    let t = app_with("layout:\n  Gone:\n    tab: Old\n  A:\n    tab: One\n");
    let (s, _, _) = post_t(
        &t,
        "/tabs/rename",
        &[("board", "bookmarks"), ("from", "Old"), ("to", "Older")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tab("Gone").as_deref(), Some("Older"));
    let (s, _, _) = post_t(
        &t,
        "/tabs/delete",
        &[("board", "services"), ("name", "Older")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tabs(), ["One"]);
}

#[tokio::test]
async fn reorder_tabs_keeps_untabbed_slots() {
    let t = app();
    let (s, _, b) = post_t(
        &t,
        "/tabs/reorder",
        &[("board", "services"), ("order", "Two"), ("order", "One")],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(layout(&t).names(), ["C", "B", "A"]);
    assert_eq!(layout(&t).tabs(), ["Two", "One"]);
    let before = files(&t);
    for order in [vec!["One"], vec!["One", "Two", "Three"], vec!["One", "One"]] {
        let mut f = vec![("board", "services")];
        f.extend(order.iter().map(|o| ("order", *o)));
        let (s, _, _) = post_t(&t, "/tabs/reorder", &f).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{order:?}");
    }
    assert_eq!(read(&t, "settings.yaml"), before.2);
}

#[tokio::test]
async fn every_tab_post_rejects_missing_and_stale_hash() {
    let t = app();
    let before = files(&t);
    // The real bookmarks hash, so the 409 below can only come from hash_settings.
    let hb = hash(&t, "bookmarks.yaml");
    let routes: Vec<(&str, Vec<(&str, &str)>)> = vec![
        (
            "/tabs/new",
            vec![("board", "services"), ("name", "X"), ("groups", "A")],
        ),
        (
            "/tabs/rename",
            vec![("board", "services"), ("from", "One"), ("to", "Uno")],
        ),
        ("/tabs/delete", vec![("board", "services"), ("name", "One")]),
        (
            "/tabs/reorder",
            vec![("board", "services"), ("order", "Two"), ("order", "One")],
        ),
        (
            "/bookmarks/groups/tab",
            vec![("path", "0"), ("tab", "Q"), ("hash_bookmarks", &hb)],
        ),
    ];
    for (uri, form) in &routes {
        let (s, _, _) = post(&t.app, uri, form).await;
        assert_eq!(s, StatusCode::CONFLICT, "{uri} missing");
        let mut f = form.clone();
        f.push(("hash_settings", "deadbeef"));
        let (s, _, _) = post(&t.app, uri, &f).await;
        assert_eq!(s, StatusCode::CONFLICT, "{uri} stale");
    }
    assert_eq!(read(&t, "settings.yaml"), before.2);
}

#[tokio::test]
async fn tab_names_with_special_characters_round_trip() {
    for name in [
        "R&D <x> \"q\" #1: ok",
        "Café ☕ 日本",
        "a: b",
        "- dash",
        "yes",
    ] {
        let t = app();
        let (s, _, b) = post_t(
            &t,
            "/tabs/new",
            &[("board", "services"), ("name", name), ("groups", "B")],
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{name}: {b}");
        let l = layout(&t);
        assert_eq!(l.tab("B").as_deref(), Some(name), "{name}");
        assert_eq!(l.tab("A").as_deref(), Some("One"));
        assert!(read(&t, "settings.yaml").starts_with("title: T\n"));
        // The rename panel prefills it escaped, and a no-change post round-trips.
        let (s, _, html) = get(
            &t.app,
            &format!(
                "/tabs/rename?board=services&name={}",
                name.bytes()
                    .map(|b| format!("%{b:02X}"))
                    .collect::<String>()
            ),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let form = browser_form(&html);
        let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let before = read(&t, "settings.yaml");
        let (s, _, _) = post(&t.app, "/tabs/rename", &pairs).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(read(&t, "settings.yaml"), before, "{name}");
    }
}

#[tokio::test]
async fn panels_render() {
    let t = app();
    let (s, _, html) = get(&t.app, "/tabs/new?board=bookmarks").await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains("hx-post=\"/tabs/new\""));
    assert!(html.contains("name=\"groups\" value=\"Z\""));
    assert!(!html.contains("value=\"B\""));
    assert!(html.contains("name=\"hash_settings\""));
    assert!(html.contains("name=\"board\" value=\"bookmarks\""));
    let (s, _, _) = get(&t.app, "/tabs/new?board=nope").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, html) = get(&t.app, "/tabs/rename?board=services&name=One").await;
    assert_eq!(s, StatusCode::OK);
    assert!(html.contains("name=\"from\" value=\"One\""));
    assert!(html.contains("name=\"to\" value=\"One\""));
    let (s, _, _) = get(&t.app, "/tabs/rename?board=services&name=Nope").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

// ---- /groups/tab and the services group panel ------------------------------

#[tokio::test]
async fn posting_the_current_tab_writes_nothing() {
    let t = app_with("layout:\n  A:\n    tab: 2\n  B:\n  C:\n");
    let before = files(&t);
    let hs = hash(&t, "services.yaml");
    for (path, tab) in [("0", "2"), ("1", ""), ("2", " ")] {
        let (s, _, _) = post_t(
            &t,
            "/groups/tab",
            &[("path", path), ("tab", tab), ("hash_services", &hs)],
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{path}");
        assert_eq!(read(&t, "settings.yaml"), before.2, "{path}");
    }
    assert_eq!(read(&t, "services.yaml"), before.0);
}

#[tokio::test]
async fn groups_tab_checks_name_and_keeps_other_keys() {
    let t = app();
    let hs = hash(&t, "services.yaml");
    let (s, _, b) = post_t(
        &t,
        "/groups/tab",
        &[("path", "1"), ("tab", "TWO"), ("hash_services", &hs)],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.contains("too close"), "{b}");
    let (s, _, _) = post_t(
        &t,
        "/groups/tab",
        &[("path", "1"), ("tab", "Two"), ("hash_services", &hs)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let l = layout(&t);
    assert_eq!(l.tab("B").as_deref(), Some("Two"));
    let b = l.get("B").unwrap().as_mapping().unwrap();
    assert_eq!(b.get("style").and_then(|v| v.as_str()), Some("row"));
}

#[tokio::test]
async fn group_panel_offers_tabs_and_keeps_integer_tab_on_unedited_save() {
    let t = app_with("title: T\nlayout:\n  A:\n    tab: 2\n    style: row\n  B:\n    tab: Two\n");
    let before = read(&t, "settings.yaml");
    let (_, _, html) = get(&t.app, "/groups/settings?path=0").await;
    // The tab is a pick list: every tab, each existing tab, or a new one.
    assert!(!html.contains("<datalist id=\"tab-options\">"));
    assert!(html.contains("<input type=\"radio\" name=\"tab\" value=\"\">"));
    assert!(html.contains("<input type=\"radio\" name=\"tab\" value=\"Two\">"));
    assert!(html.contains("<input type=\"radio\" name=\"tab\" value=\"2\" checked>"));
    assert!(html.contains("<input type=\"radio\" name=\"tab\" value=\"__new__\""));
    assert!(html.contains("name=\"tab_new\""));
    let form = browser_form(&html);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/groups/settings", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), before);
    // An edit to another field keeps `tab: 2` an integer.
    let mut form = form;
    for (k, v) in form.iter_mut() {
        if k == "columns" {
            *v = "3".into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/groups/settings", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    let after = read(&t, "settings.yaml");
    assert!(after.contains("tab: 2\n"), "{after}");
    assert!(!after.contains("tab: \"2\""));
    assert!(after.contains("columns: 3"));
}

#[tokio::test]
async fn group_panel_save_refuses_a_clashing_tab() {
    let t = app();
    let (_, _, html) = get(&t.app, "/groups/settings?path=1").await;
    let mut form = browser_form(&html);
    for (k, v) in form.iter_mut() {
        if k == "tab" {
            *v = "two".into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let before = read(&t, "settings.yaml");
    let (s, _, _) = post(&t.app, "/groups/settings", &pairs).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&t, "settings.yaml"), before);
}

// ---- bookmark groups ---------------------------------------------------------

#[tokio::test]
async fn bookmarks_group_tab_route_mirrors_services() {
    let t = app();
    let hb = hash(&t, "bookmarks.yaml");
    let before = files(&t);
    let (s, _, b) = post_t(
        &t,
        "/bookmarks/groups/tab",
        &[("path", "1"), ("tab", "Two"), ("hash_bookmarks", &hb)],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(b.contains("Bm Z"));
    assert_eq!(layout(&t).tab("Z").as_deref(), Some("Two"));
    assert_eq!(read(&t, "bookmarks.yaml"), before.1);
    assert_eq!(read(&t, "services.yaml"), before.0);
    // Same tab again: no write.
    let now = read(&t, "settings.yaml");
    let (s, _, _) = post_t(
        &t,
        "/bookmarks/groups/tab",
        &[("path", "1"), ("tab", "Two"), ("hash_bookmarks", &hb)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), now);
    // Clash, bad path.
    let (s, _, _) = post_t(
        &t,
        "/bookmarks/groups/tab",
        &[("path", "1"), ("tab", "one"), ("hash_bookmarks", &hb)],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _, _) = post_t(
        &t,
        "/bookmarks/groups/tab",
        &[("path", "9"), ("tab", "x"), ("hash_bookmarks", &hb)],
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // Clearing.
    let (s, _, _) = post_t(
        &t,
        "/bookmarks/groups/tab",
        &[("path", "1"), ("tab", ""), ("hash_bookmarks", &hb)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tab("Z"), None);
}

#[tokio::test]
async fn bookmark_group_panel_has_tab_field_and_hints() {
    let t = app();
    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=0").await;
    assert!(html.contains("<input type=\"radio\" name=\"tab\" value=\"One\" checked>"));
    assert!(html.contains("<input type=\"radio\" name=\"tab\" value=\"Two\">"));
    assert!(html.contains(
        "Giving a bookmark group a tab moves it up beside your service groups on the dashboard."
    ));
    assert!(html.contains("Shares its tab with the service group of the same name."));
    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=1").await;
    assert!(!html.contains("Shares its tab"));
    // Unedited save writes nothing.
    let before = files(&t);
    let form = browser_form(&html);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/bookmarks/groups/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "settings.yaml"), before.2);
    assert_eq!(read(&t, "bookmarks.yaml"), before.1);
}

async fn rename_bookmark_group(
    t: &TestApp,
    path: &str,
    new_name: &str,
    tab: Option<&str>,
) -> StatusCode {
    let (_, _, html) = get(&t.app, &format!("/bookmarks/groups/edit?path={path}")).await;
    let mut form = browser_form(&html);
    for (k, v) in form.iter_mut() {
        if k == "name" {
            *v = new_name.into();
        }
        if k == "tab" {
            if let Some(t) = tab {
                *v = t.into();
            }
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    post(&t.app, "/bookmarks/groups/edit", &pairs).await.0
}

#[tokio::test]
async fn renaming_a_bookmark_group_keeps_its_tab_and_place() {
    let t = test_app(
        &[
            ("services.yaml", SERVICES),
            ("bookmarks.yaml", BOOKMARKS),
            (
                "settings.yaml",
                "title: T\nlayout:\n  First:\n  Z:\n    tab: Links\n    columns: 2\n  Last:\n",
            ),
        ],
        &[],
    );
    assert_eq!(
        rename_bookmark_group(&t, "1", "Zed", None).await,
        StatusCode::OK
    );
    assert!(read(&t, "bookmarks.yaml").contains("- Zed:"));
    let l = layout(&t);
    assert_eq!(l.names(), ["First", "Zed", "Last"]);
    assert_eq!(l.tab("Zed").as_deref(), Some("Links"));
    assert!(read(&t, "settings.yaml").starts_with("title: T\n"));
    // Rename and tab change in one save.
    assert_eq!(
        rename_bookmark_group(&t, "1", "Zee", Some("Other")).await,
        StatusCode::OK
    );
    let l = layout(&t);
    assert_eq!(l.names(), ["First", "Zee", "Last"]);
    assert_eq!(l.tab("Zee").as_deref(), Some("Other"));
}

#[tokio::test]
async fn renaming_a_bookmark_group_that_shares_an_entry_copies_it() {
    let t = app();
    assert_eq!(
        rename_bookmark_group(&t, "0", "Alpha", None).await,
        StatusCode::OK
    );
    let l = layout(&t);
    // The service group A keeps its entry; the bookmark group gets a copy.
    assert_eq!(l.tab("A").as_deref(), Some("One"));
    assert_eq!(l.tab("Alpha").as_deref(), Some("One"));
    assert!(read(&t, "bookmarks.yaml").contains("- Alpha:"));
    assert!(read(&t, "services.yaml").contains("- A:"));
}

#[tokio::test]
async fn renaming_a_bookmark_group_without_an_entry_leaves_settings_alone() {
    let t = app();
    let before = read(&t, "settings.yaml");
    assert_eq!(
        rename_bookmark_group(&t, "1", "Zed", None).await,
        StatusCode::OK
    );
    assert_eq!(read(&t, "settings.yaml"), before);
    assert!(read(&t, "bookmarks.yaml").contains("- Zed:"));
}

#[tokio::test]
async fn renaming_a_bookmark_group_onto_a_service_group_keeps_that_groups_tab() {
    // Bookmark group Z has an entry and no tab; service group C has tab Two.
    let t = test_app(
        &[
            ("services.yaml", SERVICES),
            ("bookmarks.yaml", BOOKMARKS),
            (
                "settings.yaml",
                "layout:\n  Z:\n    columns: 3\n  C:\n    tab: Two\n",
            ),
        ],
        &[],
    );
    assert_eq!(
        rename_bookmark_group(&t, "1", "C", None).await,
        StatusCode::OK
    );
    let l = layout(&t);
    assert_eq!(l.tab("C").as_deref(), Some("Two"));
    assert!(l.get("Z").is_none(), "{:?}", l.names());
    assert_eq!(l.names(), ["C"]);
    // Same with no entry for the old name at all.
    let t = app();
    assert_eq!(
        rename_bookmark_group(&t, "1", "C", None).await,
        StatusCode::OK
    );
    assert_eq!(layout(&t).tab("C").as_deref(), Some("Two"));
    // And a bookmark group that has a tab does not move the service group.
    let t = test_app(
        &[
            ("services.yaml", SERVICES),
            ("bookmarks.yaml", BOOKMARKS),
            (
                "settings.yaml",
                "layout:\n  Z:\n    tab: Links\n  C:\n    tab: Two\n",
            ),
        ],
        &[],
    );
    assert_eq!(
        rename_bookmark_group(&t, "1", "C", None).await,
        StatusCode::OK
    );
    assert_eq!(layout(&t).tab("C").as_deref(), Some("Two"));
}

#[tokio::test]
async fn new_tab_panel_lists_groups_in_board_order_with_their_tab() {
    let t = app_with("layout:\n  C:\n    tab: Two\n");
    let (s, _, html) = get(&t.app, "/tabs/new?board=services").await;
    assert_eq!(s, StatusCode::OK);
    let pos = |g: &str| html.find(&format!("value=\"{g}\"")).unwrap();
    assert!(pos("C") < pos("A") && pos("A") < pos("B"), "{html}");
    assert!(html.contains("<span class=\"check-aside\">On Two</span>"));
    assert!(html.contains("<span class=\"check-aside\">Every tab</span>"));
}

#[tokio::test]
async fn first_layout_entry_for_a_bookmark_group_toasts_where_it_went() {
    let t = app();
    let hb = hash(&t, "bookmarks.yaml");
    // Z has no layout entry yet: the tab gives it one.
    let (s, h, _) = post_t(
        &t,
        "/bookmarks/groups/tab",
        &[("path", "1"), ("tab", "Two"), ("hash_bookmarks", &hb)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let trig = h.get("HX-Trigger").unwrap().to_str().unwrap();
    assert!(
        trig.contains("Moved beside your service groups on the dashboard, as Homepage does for bookmark groups with a tab."),
        "{trig}"
    );
    // A (already has an entry) and clearing the tab: plain Saved.
    for (path, tab) in [("0", "Three"), ("1", "")] {
        let (s, h, _) = post_t(
            &t,
            "/bookmarks/groups/tab",
            &[("path", path), ("tab", tab), ("hash_bookmarks", &hb)],
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let trig = h.get("HX-Trigger").unwrap().to_str().unwrap();
        assert!(trig.contains("\"msg\":\"Saved\""), "{trig}");
    }
}

// ---- entries shared by a service group and a bookmark group --------------------

const MEDIA_SERVICES: &str = "- Media:\n    - Plex:\n        href: http://plex/\n- Other:\n    - Svc:\n        href: http://o/\n";

fn shared_app(bookmarks: &str, settings: &str) -> TestApp {
    test_app(
        &[
            ("services.yaml", MEDIA_SERVICES),
            ("bookmarks.yaml", bookmarks),
            ("settings.yaml", settings),
        ],
        &[],
    )
}

/// Open the services group panel for `path`, change the given fields, and save.
async fn save_service_group(
    t: &TestApp,
    path: &str,
    changes: &[(&str, &str)],
) -> (StatusCode, String) {
    let (_, _, html) = get(&t.app, &format!("/groups/settings?path={path}")).await;
    let mut form = browser_form(&html);
    for (k, v) in form.iter_mut() {
        if let Some((_, nv)) = changes.iter().find(|(ck, _)| ck == k) {
            *v = (*nv).into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, body) = post(&t.app, "/groups/settings", &pairs).await;
    (s, body)
}

#[tokio::test]
async fn renaming_a_service_group_onto_a_bookmark_group_keeps_that_groups_entry() {
    let t = shared_app(
        "- Links:\n    - Bm:\n        - href: http://b/\n",
        "layout:\n  Media:\n    tab: One\n  Links:\n    tab: Two\n    style: row\n",
    );
    let (s, b) = save_service_group(&t, "0", &[("name", "Links")]).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(read(&t, "services.yaml").starts_with("- Links:\n"));
    assert_eq!(
        read(&t, "settings.yaml"),
        "layout:\n  Links:\n    tab: Two\n    style: row\n"
    );
    // A field edited in the same save lands on the kept entry; the rest stays.
    let t = shared_app(
        "- Links:\n    - Bm:\n        - href: http://b/\n",
        "layout:\n  Media:\n    tab: One\n  Links:\n    tab: Two\n    style: row\n",
    );
    let (s, b) = save_service_group(&t, "0", &[("name", "Links"), ("columns", "3")]).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        read(&t, "settings.yaml"),
        "layout:\n  Links:\n    tab: Two\n    style: row\n    columns: 3\n"
    );
}

#[tokio::test]
async fn renaming_a_service_group_leaves_a_bookmark_group_its_shared_entry() {
    let t = shared_app(
        "- Media:\n    - Bm:\n        - href: http://b/\n",
        "layout:\n  Media:\n    tab: One\n  Other:\n    style: row\n",
    );
    let (s, b) = save_service_group(&t, "0", &[("name", "Movies")]).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(read(&t, "services.yaml").starts_with("- Movies:\n"));
    // The bookmark group keeps Media; the service group gets a copy in its place.
    assert_eq!(
        read(&t, "settings.yaml"),
        "layout:\n  Media:\n    tab: One\n  Movies:\n    tab: One\n  Other:\n    style: row\n"
    );
}

#[tokio::test]
async fn renaming_a_service_group_onto_a_bookmark_group_it_shares_with_drops_nothing_shared() {
    // Old name shared with a bookmark group, new name a bookmark group with an entry.
    let t = shared_app(
        "- Media:\n    - Bm:\n        - href: http://b/\n- Links:\n    - Bl:\n        - href: http://l/\n",
        "layout:\n  Media:\n    tab: One\n  Links:\n    tab: Two\n",
    );
    let (s, b) = save_service_group(&t, "0", &[("name", "Links")]).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(
        read(&t, "settings.yaml"),
        "layout:\n  Media:\n    tab: One\n  Links:\n    tab: Two\n"
    );
}

#[tokio::test]
async fn renaming_a_service_group_fails_closed_when_bookmarks_yaml_is_unreadable() {
    let t = shared_app("- [broken\n", "layout:\n  Media:\n    tab: One\n");
    let before = files(&t);
    let (s, b) = save_service_group(&t, "0", &[("name", "Movies")]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        b,
        "Couldn't read bookmarks.yaml to check for a bookmark group with the same name. Fix bookmarks.yaml in Files, then try again."
    );
    assert_eq!(read(&t, "services.yaml"), before.0);
    assert_eq!(read(&t, "settings.yaml"), before.2);
    // No layout entry under either name: nothing to check, the rename goes ahead.
    let t = shared_app("- [broken\n", "layout:\n  Other:\n    tab: One\n");
    let (s, b) = save_service_group(&t, "0", &[("name", "Movies")]).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(read(&t, "services.yaml").starts_with("- Movies:\n"));
}

#[tokio::test]
async fn renaming_a_bookmark_group_explains_an_unreadable_services_yaml() {
    let t = test_app(
        &[
            ("services.yaml", "- [broken\n"),
            ("bookmarks.yaml", BOOKMARKS),
            ("settings.yaml", SETTINGS),
        ],
        &[],
    );
    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=0").await;
    let mut form = browser_form(&html);
    for (k, v) in form.iter_mut() {
        if k == "name" {
            *v = "Alpha".into();
        }
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let before = files(&t);
    let (s, _, b) = post(&t.app, "/bookmarks/groups/edit", &pairs).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        b,
        "Couldn't read services.yaml to check for a service group with the same name. Fix services.yaml in Files, then try again."
    );
    assert_eq!(read(&t, "bookmarks.yaml"), before.1);
    assert_eq!(read(&t, "settings.yaml"), before.2);
}

#[tokio::test]
async fn deleting_a_service_group_keeps_an_entry_a_bookmark_group_uses() {
    let t = shared_app(
        "- Media:\n    - Bm:\n        - href: http://b/\n",
        "layout:\n  Media:\n    tab: One\n  Other:\n    tab: Two\n",
    );
    let before = read(&t, "settings.yaml");
    let hs = hash(&t, "services.yaml");
    let (s, _, b) = post_t(
        &t,
        "/items/delete",
        &[("path", "0"), ("hash_services", &hs)],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(!read(&t, "services.yaml").contains("Media"));
    assert_eq!(read(&t, "settings.yaml"), before);
    // Not shared: the entry goes with the group.
    let hs = hash(&t, "services.yaml");
    let (s, _, _) = post_t(
        &t,
        "/items/delete",
        &[("path", "0"), ("hash_services", &hs)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        read(&t, "settings.yaml"),
        "layout:\n  Media:\n    tab: One\n"
    );
}

#[tokio::test]
async fn deleting_a_service_group_fails_closed_when_bookmarks_yaml_is_unreadable() {
    let t = shared_app("- [broken\n", "layout:\n  Media:\n    tab: One\n");
    let before = files(&t);
    let hs = hash(&t, "services.yaml");
    let (s, _, b) = post_t(
        &t,
        "/items/delete",
        &[("path", "0"), ("hash_services", &hs)],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(b.starts_with("Couldn't read bookmarks.yaml"), "{b}");
    assert_eq!(read(&t, "services.yaml"), before.0);
    assert_eq!(read(&t, "settings.yaml"), before.2);
    // A group with no layout entry deletes without the check.
    let hs = hash(&t, "services.yaml");
    let (s, _, _) = post_t(
        &t,
        "/items/delete",
        &[("path", "1"), ("hash_services", &hs)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn deleting_a_bookmark_group_keeps_an_entry_a_service_group_uses() {
    let t = app();
    let before = read(&t, "settings.yaml");
    let hb = hash(&t, "bookmarks.yaml");
    let (s, _, b) = post_t(
        &t,
        "/bookmarks/delete",
        &[("path", "0"), ("hash_bookmarks", &hb)],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(!read(&t, "bookmarks.yaml").contains("- A:"));
    assert_eq!(read(&t, "settings.yaml"), before);
}

#[tokio::test]
async fn new_tab_panel_on_bookmarks_notes_groups_shared_with_services() {
    let t = app();
    let (_, _, html) = get(&t.app, "/tabs/new?board=bookmarks").await;
    let note = "Shares its tab with the service group of the same name.";
    assert_eq!(html.matches(note).count(), 1, "{html}");
    let row_a = html
        .split("<li>")
        .find(|r| r.contains("value=\"A\""))
        .unwrap();
    assert!(row_a.contains(note), "{row_a}");
    let (_, _, html) = get(&t.app, "/tabs/new?board=services").await;
    assert!(!html.contains(note));
}

#[tokio::test]
async fn new_and_renamed_tabs_tell_the_page_to_stay_on_them() {
    let t = app();
    let (s, h, _) = post_t(
        &t,
        "/tabs/new",
        &[("board", "services"), ("name", " Three "), ("groups", "B")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let trig = h.get("HX-Trigger").unwrap().to_str().unwrap();
    let v: serde_json::Value = serde_json::from_str(trig).unwrap();
    assert_eq!(v["activeTab"], "Three", "{trig}");
    let (s, h, _) = post_t(
        &t,
        "/tabs/rename",
        &[("board", "bookmarks"), ("from", "One"), ("to", "Uno")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let trig = h.get("HX-Trigger").unwrap().to_str().unwrap();
    let v: serde_json::Value = serde_json::from_str(trig).unwrap();
    assert_eq!(v["activeTab"], "Uno", "{trig}");
    assert_eq!(v["toast"]["msg"], "Saved");
}

fn set_fields(form: &mut [(String, String)], tab: &str, tab_new: &str) {
    for (k, v) in form.iter_mut() {
        if k == "tab" {
            *v = tab.into();
        }
        if k == "tab_new" {
            *v = tab_new.into();
        }
    }
}

#[tokio::test]
async fn group_panel_lists_every_tab_checked_when_the_group_has_none() {
    let t = app_with("title: T\nlayout:\n  A:\n    style: row\n  B:\n    tab: Two\n");
    let (_, _, html) = get(&t.app, "/groups/settings?path=0").await;
    assert!(html.contains("<input type=\"radio\" name=\"tab\" value=\"\" checked>"));
    assert!(html.contains("<input type=\"radio\" name=\"tab\" value=\"Two\">"));
}

#[tokio::test]
async fn group_panel_new_tab_choice_creates_the_tab() {
    let t = app_with("title: T\nlayout:\n  A:\n    style: row\n  B:\n    tab: Two\n");
    let (_, _, html) = get(&t.app, "/groups/settings?path=0").await;
    let mut form = browser_form(&html);
    set_fields(&mut form, "__new__", "  Media ");
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/groups/settings", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tab("A").as_deref(), Some("Media"));
}

#[tokio::test]
async fn group_panel_new_tab_choice_without_a_name_is_refused() {
    let t = app_with("title: T\nlayout:\n  A:\n    style: row\n  B:\n    tab: Two\n");
    let before = read(&t, "settings.yaml");
    let (_, _, html) = get(&t.app, "/groups/settings?path=0").await;
    let mut form = browser_form(&html);
    set_fields(&mut form, "__new__", "  ");
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, body) = post(&t.app, "/groups/settings", &pairs).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("Type a name for the new tab"), "{body}");
    assert_eq!(read(&t, "settings.yaml"), before);
}

#[tokio::test]
async fn group_panel_new_tab_name_is_ignored_unless_new_is_picked() {
    let t = app_with("title: T\nlayout:\n  A:\n    style: row\n  B:\n    tab: Two\n");
    let (_, _, html) = get(&t.app, "/groups/settings?path=0").await;
    let mut form = browser_form(&html);
    set_fields(&mut form, "Two", "Leftover");
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/groups/settings", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(layout(&t).tab("A").as_deref(), Some("Two"));
}

#[tokio::test]
async fn bookmark_group_panel_offers_tab_choices_and_new_tab() {
    let t = app();
    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=0").await;
    assert!(!html.contains("<datalist id=\"tab-options\">"));
    assert!(html.contains("<input type=\"radio\" name=\"tab\" value=\"__new__\""));
    let mut form = browser_form(&html);
    set_fields(&mut form, "__new__", "Reading");
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/bookmarks/groups/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    let name = layout(&t).tabs();
    assert!(name.iter().any(|n| n == "Reading"), "{name:?}");
}

// Homepage shows a bookmark group with a layout entry among the service
// groups. Taking it off its tab must give it back to the bookmarks.

async fn bookmark_tab(t: &TestApp, path: &str, tab: &str) -> StatusCode {
    let hb = hash(t, "bookmarks.yaml");
    post_t(
        t,
        "/bookmarks/groups/tab",
        &[("path", path), ("tab", tab), ("hash_bookmarks", &hb)],
    )
    .await
    .0
}

#[tokio::test]
async fn bookmark_group_taken_off_its_tab_goes_back_to_the_bookmarks() {
    let t = app();
    let before = read(&t, "settings.yaml");
    assert_eq!(bookmark_tab(&t, "1", "One").await, StatusCode::OK);
    assert_eq!(layout(&t).tab("Z").as_deref(), Some("One"));
    assert_eq!(bookmark_tab(&t, "1", "").await, StatusCode::OK);
    assert!(layout(&t).get("Z").is_none(), "{:?}", layout(&t).names());
    assert_eq!(read(&t, "settings.yaml"), before);
}

#[tokio::test]
async fn bookmark_group_editor_taking_the_tab_off_drops_the_empty_entry() {
    let t = app_with("title: T\nlayout:\n  A:\n    tab: One\n  Z:\n    tab: One\n");
    let (_, _, html) = get(&t.app, "/bookmarks/groups/edit?path=1").await;
    let mut form = browser_form(&html);
    set_fields(&mut form, "", "");
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/bookmarks/groups/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    let l = layout(&t);
    assert!(l.get("Z").is_none(), "{:?}", l.names());
    assert_eq!(l.tab("A").as_deref(), Some("One"));
}

#[tokio::test]
async fn bookmark_group_with_other_layout_keys_keeps_them_off_its_tab() {
    let t = app_with("title: T\nlayout:\n  Z:\n    tab: One\n    columns: 3\n");
    assert_eq!(bookmark_tab(&t, "1", "").await, StatusCode::OK);
    let l = layout(&t);
    let z = l.get("Z").unwrap().as_mapping().unwrap();
    assert!(z.get("tab").is_none());
    assert_eq!(z.get("columns").and_then(|v| v.as_i64()), Some(3));
}

#[tokio::test]
async fn bookmark_group_sharing_a_service_groups_entry_keeps_it_off_its_tab() {
    // A is both a service group and a bookmark group: the entry orders the service group.
    let t = app();
    assert_eq!(bookmark_tab(&t, "0", "").await, StatusCode::OK);
    let l = layout(&t);
    assert!(l.get("A").is_some(), "{:?}", l.names());
    assert_eq!(l.tab("A"), None);
    assert_eq!(l.names(), ["A", "B", "C"]);
}

#[tokio::test]
async fn deleting_a_tab_gives_its_bookmark_groups_back_to_the_bookmarks() {
    let t =
        app_with("title: T\nlayout:\n  A:\n    tab: One\n  Z:\n    tab: One\n  B:\n    tab: Two\n");
    let (s, _, _) = post_t(
        &t,
        "/tabs/delete",
        &[("board", "bookmarks"), ("name", "One")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let l = layout(&t);
    // The service group keeps its (now empty) entry and its place; Z's goes.
    assert_eq!(l.names(), ["A", "B"]);
    assert_eq!(l.tab("A"), None);
}

#[tokio::test]
async fn deleting_a_tab_keeps_a_bookmark_entry_it_cannot_check() {
    // services.yaml unreadable: nothing is dropped, the tab still goes.
    let t = test_app(
        &[
            ("services.yaml", "- [broken\n"),
            ("bookmarks.yaml", BOOKMARKS),
            ("settings.yaml", "title: T\nlayout:\n  Z:\n    tab: One\n"),
        ],
        &[],
    );
    let (s, _, _) = post_t(
        &t,
        "/tabs/delete",
        &[("board", "bookmarks"), ("name", "One")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let l = layout(&t);
    assert_eq!(l.names(), ["Z"]);
    assert_eq!(l.tab("Z"), None);
}

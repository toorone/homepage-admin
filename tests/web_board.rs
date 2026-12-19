mod common;
use axum::http::StatusCode;
use common::*;

fn complex() -> TestApp {
    test_app(
        &[
            ("services.yaml", &fixture("services.yaml")),
            ("settings.yaml", &fixture("settings.yaml")),
        ],
        &[],
    )
}

#[tokio::test]
async fn board_lists_groups_in_effective_order_with_tabs() {
    let t = complex();
    let (s, _, body) = get(&t.app, "/services").await;
    assert_eq!(s, StatusCode::OK);
    let pos = |n: &str| body.find(&format!("data-name=\"{n}\"")).unwrap();
    assert!(pos("Infrastructure") < pos("Media") && pos("Media") < pos("Empty Group"));
    assert!(body.contains("data-tab=\"Ops\"") && body.contains("data-tab=\"Fun\""));
    assert!(body.contains(&format!(
        "data-hash-services=\"{}\"",
        hash(&t, "services.yaml")
    )));
}
#[tokio::test]
async fn names_are_html_escaped() {
    let t = test_app(
        &[("services.yaml", "- \"<b>x</b> & 🎬\":\n    - S:\n")],
        &[],
    );
    let (_, _, body) = get(&t.app, "/services").await;
    assert!(body.contains("&lt;b&gt;x&lt;/b&gt; &amp; 🎬") && !body.contains("<b>x</b>"));
}
#[tokio::test]
async fn board_never_contains_secret() {
    let (_, _, body) = get(&complex().app, "/services").await;
    assert!(!body.contains("s3cr3t"));
}
#[tokio::test]
async fn malformed_services_shows_error_page() {
    for bad in ["Media: []\n", "- [\n"] {
        let t = test_app(&[("services.yaml", bad)], &[]);
        let (s, _, body) = get(&t.app, "/services").await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("services.yaml") && body.contains("href=\"/history/services.yaml\""));
        assert!(
            body.contains("href=\"/files/services.yaml\""),
            "raw editor link"
        );
        assert_eq!(read(&t, "services.yaml"), bad);
    }
}
#[tokio::test]
async fn empty_config_dir_renders() {
    let (s, _, body) = get(&test_app(&[], &[]).app, "/services").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("No groups yet"));
}
#[tokio::test]
async fn write_guard() {
    let t = test_app(&[], &[]);
    assert_eq!(
        post_raw(
            &t.app,
            "/services/move",
            &[("Host", "test"), ("Origin", "http://test")],
            &[]
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        post_raw(
            &t.app,
            "/services/move",
            &[
                ("HX-Request", "true"),
                ("Host", "test"),
                ("Origin", "http://evil")
            ],
            &[]
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let t2 = test_app(
        &[],
        &[
            ("ALLOWED_ORIGINS", "https://admin.example"),
            ("ALLOWED_HOSTS", "internal:3001"),
        ],
    );
    assert_ne!(
        post_raw(
            &t2.app,
            "/services/move",
            &[
                ("HX-Request", "true"),
                ("Host", "internal:3001"),
                ("Origin", "https://admin.example")
            ],
            &[]
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}
#[tokio::test]
async fn assets_are_served() {
    let t = test_app(&[], &[]);
    let (s, h, _) = get(&t.app, "/assets/htmx.min.js").await;
    assert_eq!(s, StatusCode::OK);
    assert!(h["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/javascript"));
    assert_eq!(
        get(&t.app, "/assets/nope.js").await.0,
        StatusCode::NOT_FOUND
    );
}
#[tokio::test]
async fn stale_layout_tabs_are_listed_dimmed() {
    let t = test_app(
        &[
            ("services.yaml", "- Media:\n    - S:\n"),
            (
                "settings.yaml",
                "layout:\n  Media:\n    tab: Fun\n  Gone:\n    tab: Ghost\n",
            ),
        ],
        &[],
    );
    let (_, _, body) = get(&t.app, "/services").await;
    let bar = tab_bar(&body);
    assert!(bar.contains("class=\"tab\" data-tab=\"Fun\""), "{bar}");
    assert!(bar.contains(
        "class=\"tab empty\" data-tab=\"Ghost\" title=\"Not used by any group on this board\""
    ));
}

/// Services with an untabbed group, two tabs, a tab only a stale layout entry
/// uses, and a tab only a bookmark group uses.
const TAB_SERVICES: &str = "- A:\n    - S1:\n- B:\n    - S2:\n- C:\n    - S3:\n";
const TAB_SETTINGS: &str =
    "layout:\n  A:\n    tab: t1\n  Gone:\n    tab: stale\n  B:\n    tab: t2\n  Books:\n    tab: My Books\n";
const TAB_BOOKMARKS: &str = "- Books:\n    - X:\n        - href: http://x/\n";

fn tabbed() -> TestApp {
    test_app(
        &[
            ("services.yaml", TAB_SERVICES),
            ("settings.yaml", TAB_SETTINGS),
            ("bookmarks.yaml", TAB_BOOKMARKS),
        ],
        &[],
    )
}

fn tab_bar(body: &str) -> String {
    let start = body.find("<nav class=\"tabs\"").expect("tab bar");
    body[start..start + body[start..].find("</nav>").unwrap()].to_string()
}

fn unescape(s: &str) -> String {
    s.replace("&#34;", "\"")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

#[tokio::test]
async fn services_tab_bar_contract() {
    let t = tabbed();
    let (_, _, body) = get(&t.app, "/services").await;
    assert!(body.contains("data-board=\"services\""));
    assert!(body.contains("data-url-tab=\"/groups/tab\""));
    assert!(body.contains("data-url-tab-reorder=\"/tabs/reorder\""));
    let bar = tab_bar(&body);
    assert!(bar.starts_with("<nav class=\"tabs\" aria-label=\"Dashboard tabs\">"));
    assert!(bar.contains("class=\"all\" data-tab=\"\""));
    assert!(bar.contains(">All</button>"));
    // Homepage order (layout entry order), stale and other-board tabs included.
    let pos = |n: &str| bar.find(&format!("data-tab=\"{n}\"")).unwrap();
    assert!(pos("t1") < pos("stale") && pos("stale") < pos("t2") && pos("t2") < pos("My Books"));
    assert!(bar.contains("class=\"tab\" data-tab=\"t1\""));
    assert!(bar.contains("<span class=\"n\">1</span>"));
    assert!(bar.contains(
        "class=\"tab empty\" data-tab=\"stale\" title=\"Not used by any group on this board\""
    ));
    assert!(bar.contains(
        "class=\"tab empty\" data-tab=\"My Books\" title=\"Used on the Bookmarks board\""
    ));
    // Accessible names carry the count, singular and plural.
    assert!(bar.contains("aria-label=\"t1, 1 group\""), "{bar}");
    assert!(bar.contains("aria-label=\"stale, 0 groups\""), "{bar}");
    assert!(bar.contains("hx-get=\"/tabs/new?board=services\" hx-target=\"#panel\""));
    assert!(bar.contains(">New tab</span>"));
    let bar = unescape(&bar);
    assert!(bar.contains("<span class=\"tab-acts\" data-for=\"My Books\" hidden>"));
    assert!(bar.contains("hx-get=\"/tabs/rename?board=services&name=My%20Books\""));
    assert!(bar.contains("hx-post=\"/tabs/delete\""));
    assert!(
        bar.contains(r#"hx-vals="{"board":"services","name":"My Books"}""#),
        "{bar}"
    );
    assert!(bar.contains(
        "hx-confirm=\"Delete the tab \u{201c}t1\u{201d}? Its 1 group will show on every tab.\""
    ));
    assert!(
        bar.contains("<span>Rename tab</span></button>")
            && bar.contains("<span>Delete tab</span></button>")
    );
    assert!(!bar.contains("No tab"));
    assert!(!body.contains("id=\"tab-options\""));
    // Groups carry their tab and a badge.
    assert!(body.contains("data-name=\"A\" data-tab=\"t1\""));
    assert!(body.contains("data-name=\"C\" data-tab=\"\""));
    assert!(body.contains("<span class=\"tab-badge\">t1</span>"));
    assert!(body.contains("<span class=\"tab-badge every\">Every tab</span>"));
}

#[tokio::test]
async fn tab_names_are_escaped_in_the_bar() {
    let t = test_app(
        &[
            ("services.yaml", "- A:\n    - S:\n- B:\n    - S:\n"),
            (
                "settings.yaml",
                "layout:\n  A:\n    tab: \"<b>\\\"x&y\"\n  B:\n    tab: \"Café ☕ 日本\"\n",
            ),
        ],
        &[],
    );
    let (_, _, body) = get(&t.app, "/services").await;
    let bar = tab_bar(&body);
    assert!(!bar.contains("<b>"), "{bar}");
    let bar = unescape(&bar);
    assert!(
        bar.contains(r#"hx-vals="{"board":"services","name":"<b>\"x&y"}""#),
        "{bar}"
    );
    assert!(bar.contains("name=%3Cb%3E%22x%26y\""), "{bar}");
    // A unicode name is percent-encoded as UTF-8 in URLs and kept as is elsewhere.
    assert!(
        bar.contains("name=Caf%C3%A9%20%E2%98%95%20%E6%97%A5%E6%9C%AC\""),
        "{bar}"
    );
    assert!(
        bar.contains(r#"hx-vals="{"board":"services","name":"Café ☕ 日本"}""#),
        "{bar}"
    );
    assert!(
        bar.contains("aria-label=\"Café ☕ 日本, 1 group\""),
        "{bar}"
    );
}

#[tokio::test]
async fn bar_without_tabs_and_no_bar_without_groups() {
    let t = test_app(&[("services.yaml", "- A:\n    - S:\n")], &[]);
    let (_, _, body) = get(&t.app, "/services").await;
    let bar = tab_bar(&body);
    assert!(bar.contains(">All</button>") && bar.contains(">New tab</span>"));
    assert!(!bar.contains("class=\"tab\""));
    assert!(!body.contains("tab-badge"), "no badges when no tabs exist");
    let (_, _, body) = get(&test_app(&[], &[]).app, "/services").await;
    assert!(!body.contains("<nav class=\"tabs\""));
}
#[tokio::test]
async fn empty_item_lists_are_visible_drop_zones() {
    let t = test_app(&[], &[]);
    let (s, _, css) = get(&t.app, "/assets/app.css").await;
    assert_eq!(s, StatusCode::OK);
    // One rule styles both kinds of empty list as a dashed, 44px-tall drop zone.
    assert!(css.contains("ul.items:empty, ul.items:not(:has(> .item)) {\n  min-height: 44px;"));
    assert!(css.contains("border: 1.5px dashed var(--line-strong);"));
    assert!(css.contains(
        "ul.items:empty::before, ul.items:not(:has(> .item))::before { content: \"Drop services here\";"
    ));
    let (_, _, js) = get(&t.app, "/assets/app.js").await;
    assert!(js.contains("emptyInsertThreshold: 20"));
}

#[tokio::test]
async fn settings_with_bad_layout_shows_error_page_for_settings() {
    let t = test_app(
        &[
            (
                "services.yaml",
                "- Media:\n    - S:\n        href: http://s\n",
            ),
            ("settings.yaml", "layout: 5\n"),
        ],
        &[],
    );
    let (s, _, body) = get(&t.app, "/services").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("settings.yaml"), "{body}");
    assert!(body.contains("href=\"/files/settings.yaml\""));
    assert_eq!(read(&t, "settings.yaml"), "layout: 5\n");
}

#[tokio::test]
async fn non_utf8_yaml_shows_the_error_page_and_is_never_written() {
    let bad: &[u8] = b"- Media:\n    - S:\n        href: \xff\xfe\n";
    let pages = [
        ("services.yaml", "/services"),
        ("settings.yaml", "/services"),
        ("settings.yaml", "/settings"),
        ("bookmarks.yaml", "/bookmarks"),
        ("widgets.yaml", "/widgets"),
        ("docker.yaml", "/docker"),
    ];
    for (file, page) in pages {
        let t = test_app(
            &[
                (
                    "services.yaml",
                    "- Media:\n    - S:\n        href: http://s\n",
                ),
                ("settings.yaml", "title: x\n"),
                (
                    "bookmarks.yaml",
                    "- G:\n    - B:\n        - href: http://b\n",
                ),
                ("widgets.yaml", "- search:\n    provider: google\n"),
                ("docker.yaml", "local:\n  socket: /var/run/docker.sock\n"),
            ],
            &[],
        );
        let path = t.dir.path().join("config").join(file);
        std::fs::write(&path, bad).unwrap();
        let (s, _, body) = get(&t.app, page).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{file} on {page}");
        assert!(body.contains(file), "{file} on {page}");
        assert!(
            body.contains("valid UTF-8 text"),
            "{file} on {page}: {body}"
        );
        assert!(
            body.contains(&format!("href=\"/files/{file}\"")),
            "{file} on {page}"
        );
        // A write that needs the file is refused and the bytes are untouched.
        let write: Option<(&str, Vec<(&str, String)>)> = match file {
            "services.yaml" | "settings.yaml" => Some((
                "/groups/new",
                vec![
                    ("parent", String::new()),
                    ("name", "New".into()),
                    ("hash_services", hash(&t, "services.yaml")),
                    ("hash_settings", hash(&t, "settings.yaml")),
                ],
            )),
            "bookmarks.yaml" => Some((
                "/bookmarks/groups/new",
                vec![
                    ("parent", String::new()),
                    ("name", "New".into()),
                    ("hash_bookmarks", hash(&t, "bookmarks.yaml")),
                    ("hash_settings", hash(&t, "settings.yaml")),
                ],
            )),
            _ => None,
        };
        if let Some((uri, form)) = write {
            let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let (s, _, _) = post(&t.app, uri, &pairs).await;
            assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{file} on {page}");
        }
        assert_eq!(std::fs::read(&path).unwrap(), bad, "{file} on {page}");
    }
}

#[tokio::test]
async fn delete_confirm_counts_this_board_and_names_the_other() {
    let t = test_app(
        &[
            ("services.yaml", "- A:\n    - S:\n- B:\n    - S2:\n"),
            (
                "settings.yaml",
                "layout:\n  A:\n    tab: t\n  B:\n    tab: t\n  Gone:\n    tab: t\n  Books:\n    tab: t\n  Links:\n    tab: t\n",
            ),
            (
                "bookmarks.yaml",
                "- Books:\n    - X:\n        - href: http://x/\n- Links:\n    - Y:\n        - href: http://y/\n",
            ),
        ],
        &[],
    );
    let (_, _, body) = get(&t.app, "/services").await;
    let bar = unescape(&tab_bar(&body));
    // Two service groups; the stale entry is not counted; two more are bookmark groups.
    assert!(
        bar.contains("hx-confirm=\"Delete the tab \u{201c}t\u{201d}? Its 2 groups will show on every tab. 2 more on the Bookmarks board.\""),
        "{bar}"
    );
    assert!(bar.contains("aria-label=\"t, 2 groups\""));
    let (_, _, body) = get(&t.app, "/bookmarks").await;
    let bar = unescape(&tab_bar(&body));
    assert!(
        bar.contains("Its 2 groups will show on every tab. 2 more on the Services board.\""),
        "{bar}"
    );
}

#[tokio::test]
async fn other_boards_file_only_matters_for_the_tab_bar_and_may_be_unreadable() {
    // bookmarks.yaml is not valid for the model; the Services board still loads.
    let t = test_app(
        &[
            ("services.yaml", "- A:\n    - S:\n"),
            ("settings.yaml", "layout:\n  Books:\n    tab: bk\n"),
            ("bookmarks.yaml", "just: a map\n"),
        ],
        &[],
    );
    let (s, _, body) = get(&t.app, "/services").await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        tab_bar(&body).contains(
            "class=\"tab empty\" data-tab=\"bk\" title=\"No group on this board uses it\""
        ),
        "{}",
        tab_bar(&body)
    );
}

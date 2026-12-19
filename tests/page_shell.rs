//! Every page uses the shared page header; sub-pages lead back through a
//! breadcrumb, never a separate "Back" link.
mod common;
use axum::http::StatusCode;
use common::*;
use homepage_admin::store::ConfigFile;

const SERVICES: &str = "- Media:\n    - Plex:\n        href: http://a.local\n";

async fn app_with_backup() -> TestApp {
    let t = test_app(
        &[("services.yaml", SERVICES), ("custom.css", "body {}\n")],
        &[],
    );
    let f = ConfigFile::Services;
    let (_, h) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(f, &h, format!("{SERVICES}# two\n"), "Two")
        .await
        .unwrap();
    t
}

fn head_count(body: &str) -> usize {
    body.matches("<header class=\"page-head").count()
}

#[tokio::test]
async fn every_page_has_one_page_header_and_no_back_link() {
    let t = app_with_backup().await;
    let id = t.store.list_backups(ConfigFile::Services).unwrap()[0]
        .id
        .clone();
    let pages = [
        "/services".to_string(),
        "/bookmarks".to_string(),
        "/widgets".to_string(),
        "/settings".to_string(),
        "/docker".to_string(),
        "/files".to_string(),
        "/files/custom.css".to_string(),
        "/files/services.yaml".to_string(),
        "/history".to_string(),
        "/history/services.yaml".to_string(),
        "/history/widgets.yaml".to_string(),
        format!("/history/services.yaml/{id}"),
    ];
    for p in &pages {
        let (s, _, body) = get(&t.app, p).await;
        assert_eq!(s, StatusCode::OK, "{p}");
        assert_eq!(head_count(&body), 1, "{p}: {body}");
        assert!(!body.contains("class=\"back\""), "{p}");
        assert!(body.contains("<main class=\"shell\">"), "{p}");
    }
    // The error page for a malformed file uses the same header.
    let t = test_app(&[("bookmarks.yaml", "Media: []\n")], &[]);
    let (s, _, body) = get(&t.app, "/bookmarks").await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(head_count(&body), 1, "{body}");
    assert!(body.contains("<main class=\"shell\">"));
}

const DASHBOARD_LINK: &str = "<a class=\"btn btn-secondary dash-link\" href=\"http://127.0.0.1:9\"";

#[tokio::test]
async fn open_dashboard_is_in_the_top_bar_on_every_page() {
    let files = [
        ("services.yaml", SERVICES),
        ("custom.css", "body {}\n"),
        ("bookmarks.yaml", "Media: []\n"),
    ];
    let t = test_app(&files, &[("HOMEPAGE_URL", "http://127.0.0.1:9")]);
    for p in [
        "/services",
        "/bookmarks", // malformed: the error page
        "/widgets",
        "/settings",
        "/docker",
        "/files",
        "/files/custom.css",
        "/history",
        "/history/services.yaml",
    ] {
        let (_, _, body) = get(&t.app, p).await;
        assert_eq!(body.matches(DASHBOARD_LINK).count(), 1, "{p}: {body}");
        let bar_end = body.find("</header>").unwrap();
        assert!(
            body[..bar_end].contains(DASHBOARD_LINK),
            "{p}: in the top bar"
        );
    }
    // Without HOMEPAGE_URL there is no link anywhere.
    let t = test_app(&files, &[]);
    for p in ["/services", "/files", "/history"] {
        let (_, _, body) = get(&t.app, p).await;
        assert!(!body.contains("dash-link"), "{p}");
    }
}

#[tokio::test]
async fn sub_pages_have_breadcrumbs() {
    let t = app_with_backup().await;
    let id = t.store.list_backups(ConfigFile::Services).unwrap()[0]
        .id
        .clone();
    let (_, _, body) = get(&t.app, "/files/custom.css").await;
    assert!(body.contains("<nav class=\"crumbs\" aria-label=\"Breadcrumb\">"));
    assert!(body.contains("<a href=\"/files\">Files</a>"), "{body}");
    assert!(body.contains("<span aria-current=\"page\">custom.css</span>"));
    assert!(!body.contains("Back to files"));

    let (_, _, body) = get(&t.app, "/history/services.yaml").await;
    assert!(body.contains("<a href=\"/history\">History</a>"), "{body}");
    assert!(body.contains("<span aria-current=\"page\">services.yaml</span>"));
    assert!(!body.contains("All files"));

    let (_, _, body) = get(&t.app, &format!("/history/services.yaml/{id}")).await;
    assert!(body.contains("<a href=\"/history\">History</a>"), "{body}");
    assert!(body.contains("<a href=\"/history/services.yaml\">services.yaml</a>"));
    assert!(!body.contains("Back to services.yaml"));

    // Top-level pages have no breadcrumb.
    for p in ["/services", "/files", "/history", "/settings"] {
        let (_, _, body) = get(&t.app, p).await;
        assert!(!body.contains("class=\"crumbs\""), "{p}");
    }
}

#[tokio::test]
async fn top_bar_nav_items_carry_icons_and_labels() {
    let t = app_with_backup().await;
    let (_, _, body) = get(&t.app, "/services").await;
    for (href, label) in [
        ("/services", "Services"),
        ("/bookmarks", "Bookmarks"),
        ("/widgets", "Widgets"),
        ("/settings", "Settings"),
        ("/docker", "Docker"),
        ("/files", "Files"),
        ("/history", "History"),
    ] {
        let topnav = &body[body.find("<nav class=\"topnav\"").expect("nav")..];
        let start = topnav
            .find(&format!("<a href=\"{href}\""))
            .unwrap_or_else(|| panic!("{href}: {topnav}"));
        let item = &topnav[start..start + topnav[start..].find("</a>").unwrap()];
        assert!(item.contains(&format!("title=\"{label}\"")), "{item}");
        assert!(item.contains("<svg class=\"i\""), "{item}");
        assert!(
            item.contains(&format!("<span class=\"nav-label\">{label}</span>")),
            "{item}"
        );
    }
}

#[tokio::test]
async fn empty_lists_use_the_empty_state_card() {
    let t = test_app(&[], &[]);
    for p in [
        "/services",
        "/bookmarks",
        "/widgets",
        "/docker",
        "/history/services.yaml",
    ] {
        let (_, _, body) = get(&t.app, p).await;
        assert!(body.contains("class=\"card empty-card\""), "{p}: {body}");
        assert!(body.contains("class=\"empty-icon\""), "{p}");
    }
    // Each empty list offers its page's primary action inside the card.
    for (p, action) in [
        ("/services", "data-act=\"new-group\""),
        ("/bookmarks", "data-act=\"new-group\""),
        ("/widgets", "hx-get=\"/widgets/add\""),
        ("/docker", "hx-get=\"/docker/add\""),
    ] {
        let (_, _, body) = get(&t.app, p).await;
        let card = &body[body.find("class=\"card empty-card\"").unwrap()..];
        let card = &card[..card.find("</div>").unwrap()];
        assert!(
            card.contains(&format!("class=\"btn btn-primary\" {action}")),
            "{p}: {card}"
        );
    }
}

#[tokio::test]
async fn lists_use_the_list_card() {
    let t = app_with_backup().await;
    for p in ["/files", "/history", "/history/services.yaml"] {
        let (_, _, body) = get(&t.app, p).await;
        assert!(body.contains("class=\"card list-card"), "{p}: {body}");
    }
    let t = test_app(
        &[
            ("widgets.yaml", "- datetime:\n    text_size: xl\n"),
            ("docker.yaml", "local:\n  socket: /var/run/docker.sock\n"),
        ],
        &[],
    );
    for p in ["/widgets", "/docker"] {
        let (_, _, body) = get(&t.app, p).await;
        assert!(body.contains("class=\"card list-card"), "{p}: {body}");
    }
}

/// Every element with `hx-confirm` names the styled dialog's title and verb.
fn confirm_tags(body: &str) -> Vec<&str> {
    body.match_indices("hx-confirm=")
        .map(|(i, _)| {
            let start = body[..i].rfind('<').unwrap();
            let end = i + body[i..].find('>').unwrap();
            &body[start..=end]
        })
        .collect()
}

#[tokio::test]
async fn confirms_carry_dialog_title_and_verb() {
    let t = test_app(
        &[
            (
                "services.yaml",
                "- Media:\n    - Plex:\n        href: http://a.local\n    - Sub:\n        - Jelly:\n            href: http://j.local\n",
            ),
            ("settings.yaml", "layout:\n  Media:\n    tab: Main\n"),
            (
                "bookmarks.yaml",
                "- Dev:\n    - GitHub:\n        - href: https://github.com\n",
            ),
            ("widgets.yaml", "- datetime:\n    text_size: xl\n"),
            ("docker.yaml", "local:\n  socket: /var/run/docker.sock\n"),
        ],
        &[],
    );
    let f = ConfigFile::Services;
    let (raw, h) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(f, &h, format!("{raw}# two\n"), "Two")
        .await
        .unwrap();
    let id = t.store.list_backups(f).unwrap()[0].id.clone();
    let want = [
        ("/services", "Delete group?"),
        ("/services", "Delete service?"),
        ("/services", "Delete subgroup?"),
        ("/services", "Delete tab?"),
        ("/bookmarks", "Delete group?"),
        ("/bookmarks", "Delete bookmark?"),
        ("/widgets", "Delete widget?"),
        ("/docker", "Delete connection?"),
        ("/history/services.yaml", "Restore this version?"),
    ];
    for (p, title) in want {
        let (_, _, body) = get(&t.app, p).await;
        assert!(
            body.contains(&format!("data-confirm-title=\"{title}\"")),
            "{p}: {title}"
        );
    }
    // Delete bodies name the item; every delete answers with an Undo toast
    // (tests/web_undo.rs: every_delete_offers_undo_and_rerenders_its_board),
    // so every delete body says so, and no restore body does.
    const UNDO: &str = " You can undo it for a few seconds afterwards.";
    let bodies = [
        (
            "/services",
            "\u{201c}Media\u{201d} and its 2 services will be removed.",
        ),
        (
            "/services",
            "\u{201c}Plex\u{201d} will be removed from \u{201c}Media\u{201d}.",
        ),
        (
            "/services",
            "\u{201c}Sub\u{201d} and its 1 service will be removed.",
        ),
        (
            "/services",
            "\u{201c}Jelly\u{201d} will be removed from \u{201c}Sub\u{201d}.",
        ),
        (
            "/services",
            "The \u{201c}Main\u{201d} tab will be removed. Its 1 group will show on every tab.",
        ),
        (
            "/bookmarks",
            "\u{201c}Dev\u{201d} and its 1 bookmark will be removed.",
        ),
        (
            "/bookmarks",
            "\u{201c}GitHub\u{201d} will be removed from \u{201c}Dev\u{201d}.",
        ),
        (
            "/widgets",
            "The \u{201c}datetime\u{201d} widget will be removed.",
        ),
        (
            "/docker",
            "The \u{201c}local\u{201d} Docker connection will be removed.",
        ),
    ];
    for (p, text) in bodies {
        let (_, _, body) = get(&t.app, p).await;
        assert!(
            body.contains(&format!("data-confirm-body=\"{text}{UNDO}\"")),
            "{p}: {text}"
        );
    }
    let backup = format!("/history/services.yaml/{id}");
    for p in [
        "/services",
        "/bookmarks",
        "/widgets",
        "/docker",
        "/history/services.yaml",
        backup.as_str(),
    ] {
        let (_, _, body) = get(&t.app, p).await;
        let tags = confirm_tags(&body);
        assert!(!tags.is_empty(), "{p}");
        for tag in tags {
            assert!(tag.contains("data-confirm-title=\""), "{p}: {tag}");
            let verb = if tag.contains("Restore") {
                "Restore"
            } else {
                "Delete"
            };
            assert!(
                tag.contains(&format!("data-confirm-verb=\"{verb}\"")),
                "{p}: {tag}"
            );
            if verb == "Delete" {
                assert!(tag.contains("data-confirm-body=\""), "{p}: {tag}");
                assert!(tag.contains(&format!("{UNDO}\"")), "{p}: {tag}");
            } else {
                assert!(!tag.contains("undo it"), "{p}: {tag}");
            }
        }
        // The dialog itself is on every page.
        assert!(
            body.contains("id=\"confirm\" class=\"dialog-scrim\""),
            "{p}"
        );
        assert!(body.contains("role=\"alertdialog\" aria-modal=\"true\" aria-labelledby=\"confirm-title\" aria-describedby=\"confirm-body\""));
    }
}

#[tokio::test]
async fn settings_sections_are_cards_with_an_index() {
    let t = test_app(&[], &[]);
    let (_, _, body) = get(&t.app, "/settings").await;
    let nav = &body[body
        .find("<nav class=\"settings-index\" aria-label=\"Settings sections\">")
        .expect("index")..];
    let nav = &nav[..nav.find("</nav>").unwrap()];
    for (id, title) in [
        ("set-general", "General"),
        ("set-appearance", "Appearance"),
        ("set-quick-launch", "Quick launch"),
        ("set-other-settings", "Other settings"),
    ] {
        assert!(
            nav.contains(&format!("<a href=\"#{id}\">{title}</a>")),
            "{nav}"
        );
        assert!(
            body.contains(&format!(
                "<section class=\"card settings-section\" id=\"{id}\" tabindex=\"-1\" aria-labelledby=\"{id}-h\">"
            )),
            "{id}"
        );
        assert!(body.contains(&format!("<h2 id=\"{id}-h\">{title}</h2>")));
    }
    assert!(body.contains("class=\"settings-end\""));
    assert!(body.contains("class=\"form-actions save-card\""));
}

#[tokio::test]
async fn file_editor_is_a_card() {
    let t = test_app(&[("custom.css", "body {}\na {}\n")], &[]);
    let (_, _, body) = get(&t.app, "/files/custom.css").await;
    let ed = &body[body.find("id=\"editor\"").expect("editor")..];
    assert!(body.contains("class=\"card editor-card\""), "{body}");
    assert!(
        ed.contains("<span class=\"editor-name\">custom.css</span>"),
        "{ed}"
    );
    assert!(ed.contains("13 bytes"), "{ed}");
    assert!(ed.contains("2 lines"), "{ed}");
    assert!(ed.contains("class=\"editor-status\""), "{ed}");
    assert!(ed.contains("<footer class=\"editor-foot\">"), "{ed}");
    assert!(ed.contains("Save changes"));
}

#[tokio::test]
async fn every_full_page_shows_the_app_version_in_the_top_bar() {
    let t = app_with_backup().await;
    let want = format!(
        "<span class=\"brand-ver\" title=\"homepage-admin {v}\">v{v}</span>",
        v = env!("CARGO_PKG_VERSION")
    );
    for p in [
        "/services",
        "/bookmarks",
        "/widgets",
        "/settings",
        "/docker",
        "/files",
        "/history",
    ] {
        let (s, _, body) = get(&t.app, p).await;
        assert_eq!(s, StatusCode::OK, "{p}");
        assert!(body.contains(&want), "{p} lacks the version label");
    }
    let t = test_app(&[("bookmarks.yaml", "Media: []\n")], &[]);
    let (_, _, body) = get(&t.app, "/bookmarks").await;
    assert!(body.contains(&want), "error page lacks the version label");
}

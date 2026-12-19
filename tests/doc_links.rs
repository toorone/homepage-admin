mod common;
use axum::http::StatusCode;
use common::*;
use homepage_admin::model::service_widgets::SERVICE_WIDGETS;
use homepage_admin::web::docs;

fn user(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/user")
        .join(name);
    std::fs::read_to_string(p).unwrap()
}

fn app() -> TestApp {
    test_app(
        &[
            ("services.yaml", &fixture("services.yaml")),
            ("settings.yaml", &fixture("settings.yaml")),
            ("bookmarks.yaml", &user("bookmarks.yaml")),
            ("widgets.yaml", &user("widgets.yaml")),
            ("docker.yaml", "local:\n  socket: /var/run/docker.sock\n"),
            ("kubernetes.yaml", "mode: disable\n"),
            ("proxmox.yaml", "{}\n"),
            ("custom.css", "body {}\n"),
        ],
        &[],
    )
}

/// Every wanted link is present as a new-tab link with the safe `rel`.
fn has_link(body: &str, url: &str) -> bool {
    body.contains(&format!(
        "href=\"{url}\" target=\"_blank\" rel=\"noopener noreferrer\""
    ))
}

async fn page(t: &TestApp, uri: &str) -> String {
    let (st, _, body) = get(&t.app, uri).await;
    assert_eq!(st, StatusCode::OK, "{uri}");
    body
}

#[test]
fn service_widget_doc_urls() {
    assert_eq!(
        docs::service_widget("sonarr"),
        "https://gethomepage.dev/widgets/services/sonarr/"
    );
    assert_eq!(
        docs::service_widget("npm"),
        "https://gethomepage.dev/widgets/services/nginx-proxy-manager/"
    );
    assert_eq!(
        docs::service_widget("uptimekuma"),
        "https://gethomepage.dev/widgets/services/uptime-kuma/"
    );
    assert_eq!(
        docs::service_widget(""),
        "https://gethomepage.dev/widgets/services/"
    );
    assert_eq!(
        docs::service_widget("nope"),
        "https://gethomepage.dev/widgets/services/"
    );
}

#[test]
fn info_widget_doc_urls() {
    assert_eq!(
        docs::info_widget("datetime"),
        "https://gethomepage.dev/widgets/info/datetime/"
    );
    assert_eq!(
        docs::info_widget("unifi_console"),
        "https://gethomepage.dev/widgets/info/unifi_controller/"
    );
    assert_eq!(
        docs::info_widget("weatherapi"),
        "https://gethomepage.dev/configs/info-widgets/"
    );
    assert_eq!(
        docs::info_widget("custom"),
        "https://gethomepage.dev/configs/info-widgets/"
    );
}

#[test]
fn service_widget_list_is_complete_and_sorted() {
    assert!(SERVICE_WIDGETS.len() >= 160);
    assert!(SERVICE_WIDGETS.iter().any(|w| w.ty == "sonarr"));
    assert!(SERVICE_WIDGETS.windows(2).all(|p| p[0].ty < p[1].ty));
    assert!(SERVICE_WIDGETS
        .iter()
        .all(|w| !w.title.is_empty() && !w.doc.is_empty()));
}

#[tokio::test]
async fn pages_link_their_docs() {
    let t = app();
    for (uri, links) in [
        ("/services", vec!["/configs/services/"]),
        ("/bookmarks", vec!["/configs/bookmarks/"]),
        ("/widgets", vec!["/configs/info-widgets/"]),
        ("/docker", vec!["/configs/docker/"]),
        (
            "/settings",
            vec![
                "/configs/settings/#layout",
                "/configs/settings/#quick-launch",
                "/configs/settings/#providers",
                "/configs/settings/#title",
                "/configs/settings/#theme",
            ],
        ),
    ] {
        let body = page(&t, uri).await;
        for l in links {
            assert!(has_link(&body, &docs::url(l)), "{uri} {l}");
        }
    }
}

#[tokio::test]
async fn panels_link_their_docs() {
    let t = app();
    let body = page(&t, "/services/edit?path=0.0").await;
    assert!(has_link(&body, &docs::url("/configs/services/#services")));
    assert!(has_link(
        &body,
        "https://gethomepage.dev/widgets/services/sonarr/"
    ));
    assert!(body.contains("data-docs-widget"));
    assert!(has_link(
        &body,
        &docs::url("/configs/services/#docker-integration")
    ));
    assert!(has_link(&body, &docs::url("/configs/services/#ping")));
    assert!(has_link(
        &body,
        &docs::url("/configs/services/#site-monitor")
    ));

    let body = page(&t, "/groups/settings?path=0").await;
    assert!(has_link(&body, &docs::url("/configs/services/#groups")));
    assert!(has_link(&body, &docs::url("/configs/settings/#layout")));

    let body = page(&t, "/bookmarks/edit?path=0.0").await;
    assert!(has_link(&body, &docs::url("/configs/bookmarks/")));
    let body = page(&t, "/bookmarks/groups/edit?path=0").await;
    assert!(has_link(&body, &docs::url("/configs/bookmarks/")));

    let body = page(&t, "/widgets/add").await;
    assert!(has_link(&body, &docs::url("/configs/info-widgets/")));
    let body = page(&t, "/widgets/edit?index=0").await;
    assert!(body.contains("gethomepage.dev/"));
    assert!(body.contains("target=\"_blank\" rel=\"noopener noreferrer\""));
}

#[tokio::test]
async fn tab_picker_links_the_tabs_docs() {
    let t = app();
    let body = page(&t, "/groups/settings?path=0").await;
    assert!(has_link(&body, &docs::url("/configs/settings/#tabs")));
}

#[tokio::test]
async fn secret_fields_carry_the_variables_hint() {
    let t = app();
    let body = page(&t, "/services/edit?path=0.0").await;
    assert!(body.contains("/installation/docker/#using-environment-secrets"));
    assert!(body.contains("{{HOMEPAGE_VAR_NAME}}"));
}

#[tokio::test]
async fn file_editors_link_their_docs() {
    let t = app();
    for (file, path) in [
        ("kubernetes.yaml", "/configs/kubernetes/"),
        ("proxmox.yaml", "/configs/proxmox/"),
        ("custom.css", "/configs/custom-css-js/"),
        ("services.yaml", "/configs/services/"),
        ("bookmarks.yaml", "/configs/bookmarks/"),
        ("settings.yaml", "/configs/settings/"),
        ("widgets.yaml", "/configs/info-widgets/"),
        ("docker.yaml", "/configs/docker/"),
    ] {
        let body = page(&t, &format!("/files/{file}")).await;
        assert!(has_link(&body, &docs::url(path)), "{file}");
    }
}

#[tokio::test]
async fn docs_links_have_accessible_distinct_names() {
    let t = app();
    let body = page(&t, "/services/edit?path=0.0").await;
    assert!(body.contains("aria-label=\"Homepage docs: ping (opens in a new tab)\""));
    assert!(body.contains("title=\"Homepage docs: ping (opens in a new tab)\""));
    for text in ["Site monitor docs", "Ping docs", "Docker docs"] {
        assert_eq!(body.matches(&format!("<span>{text}</span>")).count(), 1);
    }
}

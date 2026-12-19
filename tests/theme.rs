//! The admin follows Homepage's own `theme` and `color` settings: they are
//! rendered on `<html>` of every full page, and changing either in Settings
//! re-themes the whole page.
mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;

const SERVICES: &str = "- Media:\n    - Plex:\n        href: http://a.local\n";
const TOGGLE: &str = "data-theme-toggle";

fn app_with(settings: Option<&str>) -> TestApp {
    let mut files = vec![("services.yaml", SERVICES)];
    if let Some(s) = settings {
        files.push(("settings.yaml", s));
    }
    test_app(&files, &[])
}

/// The opening `<html …>` tag of a page.
fn html_tag(body: &str) -> &str {
    let start = body.find("<html").expect("no <html>");
    let end = start + body[start..].find('>').unwrap();
    &body[start..=end]
}

async fn tag_of(settings: Option<&str>, page: &str) -> (String, String) {
    let t = app_with(settings);
    let (_, _, body) = get(&t.app, page).await;
    (html_tag(&body).to_string(), body)
}

#[tokio::test]
async fn set_theme_and_colour_are_on_html_and_lock_the_scheme() {
    let (tag, body) = tag_of(Some("theme: light\ncolor: emerald\n"), "/services").await;
    assert_eq!(
        tag,
        "<html lang=\"en\" data-theme=\"light\" data-palette=\"emerald\" data-theme-locked>"
    );
    assert!(!body.contains(TOGGLE), "no toggle when the theme is set");
    assert!(!body.contains("localStorage"), "no stored-scheme script");

    let (tag, _) = tag_of(Some("theme: dark\ncolor: rose\n"), "/widgets").await;
    assert_eq!(
        tag,
        "<html lang=\"en\" data-theme=\"dark\" data-palette=\"rose\" data-theme-locked>"
    );
}

#[tokio::test]
async fn unset_theme_defaults_to_dark_slate_with_a_toggle() {
    for settings in [None, Some(""), Some("title: Home\n")] {
        let (tag, body) = tag_of(settings, "/services").await;
        assert_eq!(
            tag, "<html lang=\"en\" data-theme=\"dark\" data-palette=\"slate\">",
            "{settings:?}"
        );
        assert_eq!(body.matches(TOGGLE).count(), 1, "{settings:?}");
        assert!(body.contains("aria-label=\"Switch to light theme\""));
        // The remembered choice is applied before the page paints.
        let head = &body[..body.find("</head>").unwrap()];
        assert!(head.contains("localStorage.getItem('hpa-theme')"));
    }
    // A colour without a theme keeps the toggle.
    let (tag, body) = tag_of(Some("color: teal\n"), "/settings").await;
    assert_eq!(
        tag,
        "<html lang=\"en\" data-theme=\"dark\" data-palette=\"teal\">"
    );
    assert!(body.contains(TOGGLE));
}

#[tokio::test]
async fn unknown_colour_falls_back_to_slate() {
    for c in ["blurple", "Emerald", "\"\"", "[a, b]"] {
        let (tag, _) = tag_of(Some(&format!("theme: dark\ncolor: {c}\n")), "/services").await;
        assert!(tag.contains("data-palette=\"slate\""), "{c}: {tag}");
    }
    // An odd theme value counts as unset.
    let (tag, body) = tag_of(Some("theme: blue\n"), "/services").await;
    assert!(tag.contains("data-theme=\"dark\""), "{tag}");
    assert!(!tag.contains("data-theme-locked"));
    assert!(body.contains(TOGGLE));
}

#[tokio::test]
async fn white_is_a_light_palette_in_either_scheme() {
    for settings in ["color: white\n", "theme: dark\ncolor: white\n"] {
        let (tag, body) = tag_of(Some(settings), "/services").await;
        assert_eq!(
            tag, "<html lang=\"en\" data-theme=\"light\" data-palette=\"white\" data-theme-locked>",
            "{settings}"
        );
        assert!(!body.contains(TOGGLE));
    }
}

#[tokio::test]
async fn unreadable_settings_use_the_defaults() {
    // Malformed YAML: pages that need settings show the error page, still themed.
    for page in ["/services", "/files", "/settings"] {
        let (tag, _) = tag_of(Some("theme: light\ncolor: [\n"), page).await;
        assert_eq!(
            tag, "<html lang=\"en\" data-theme=\"dark\" data-palette=\"slate\">",
            "{page}"
        );
    }
    // A map that is not a map.
    let (tag, _) = tag_of(Some("- theme: light\n"), "/files").await;
    assert!(tag.contains("data-theme=\"dark\" data-palette=\"slate\""));
}

#[tokio::test]
async fn every_full_page_carries_the_theme() {
    let t = app_with(Some("theme: light\ncolor: amber\n"));
    for p in [
        "/services",
        "/bookmarks",
        "/widgets",
        "/settings",
        "/docker",
        "/files",
        "/history",
        "/nope",
    ] {
        let (_, _, body) = get(&t.app, p).await;
        if body.contains("<html") {
            assert!(
                html_tag(&body).contains("data-theme=\"light\" data-palette=\"amber\""),
                "{p}"
            );
        } else {
            assert_eq!(p, "/nope");
        }
    }
}

async fn save_settings(t: &TestApp, edit: &[(&str, &str)]) -> (StatusCode, Option<String>) {
    let (_, _, html) = get(&t.app, "/settings").await;
    let mut form = browser_form(&html);
    for (k, v) in edit {
        let e = form
            .iter_mut()
            .find(|(n, _)| n == k)
            .unwrap_or_else(|| panic!("no field {k}"));
        e.1 = v.to_string();
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, h, _) = post(&t.app, "/settings", &pairs).await;
    (
        s,
        h.get("HX-Refresh").map(|v| v.to_str().unwrap().to_string()),
    )
}

#[tokio::test]
async fn changing_theme_or_colour_refreshes_the_whole_page() {
    let t = app_with(Some("title: Home\ntheme: dark\ncolor: slate\n"));
    let (s, r) = save_settings(&t, &[("theme", "light")]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r.as_deref(), Some("true"));
    assert!(read(&t, "settings.yaml").contains("theme: light"));

    let (s, r) = save_settings(&t, &[("color", "emerald")]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r.as_deref(), Some("true"));

    // Back to the dashboard default (removed) is a change too.
    let (_, r) = save_settings(&t, &[("color", "")]).await;
    assert_eq!(r.as_deref(), Some("true"));

    // Anything else: no refresh.
    let (s, r) = save_settings(&t, &[("title", "Lab")]).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r, None);
    let (_, r) = save_settings(&t, &[]).await;
    assert_eq!(r, None);
}

#[tokio::test]
async fn settings_no_longer_names_the_homepage_version() {
    let t = app_with(Some("title: Home\n"));
    let (_, _, body) = get(&t.app, "/settings").await;
    assert!(!body.contains("Built for Homepage"));
    assert!(body.contains("Changes go live on the next dashboard refresh."));
}

#[tokio::test]
async fn orange_is_a_palette_and_a_settings_choice() {
    let (tag, body) = tag_of(Some("theme: dark\ncolor: orange\n"), "/settings").await;
    assert!(tag.contains("data-palette=\"orange\""), "{tag}");
    // Offered as a normal choice (selected), not as an "extra" unknown value.
    assert_eq!(
        body.matches("<option value=\"orange\" selected>orange</option>")
            .count(),
        1
    );
    let (_, body) = tag_of(Some("theme: dark\n"), "/settings").await;
    assert!(body.contains("<option value=\"orange\">orange</option>"));
}

#[tokio::test]
async fn htmx_partials_skip_reading_settings_but_history_restores_do_not() {
    let t = app_with(Some("theme: light\ncolor: rose\n"));
    // An htmx partial never renders the shell, so the settings aren't read:
    // were a full page asked for that way, it shows the defaults.
    let (_, _, body) = request(
        &t.app,
        "GET",
        "/services",
        &[("Host", "test"), ("HX-Request", "true")],
    )
    .await;
    assert!(html_tag(&body).contains("data-theme=\"dark\" data-palette=\"slate\""));
    // htmx's history-restore miss asks for the full page: themed.
    let (_, _, body) = request(
        &t.app,
        "GET",
        "/services",
        &[
            ("Host", "test"),
            ("HX-Request", "true"),
            ("HX-History-Restore-Request", "true"),
        ],
    )
    .await;
    assert!(html_tag(&body).contains("data-theme=\"light\" data-palette=\"rose\""));
}

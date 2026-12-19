mod common;
use axum::http::StatusCode;
use common::*;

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
            ("widgets.yaml", &user("widgets.yaml")),
        ],
        &[],
    )
}

#[tokio::test]
async fn service_panel_has_a_type_combobox() {
    let t = app();
    let (s, _, body) = get(&t.app, "/services/edit?path=0.0").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("role=\"combobox\""));
    assert!(body.contains("name=\"widget_type\""));
    assert!(body.contains("aria-autocomplete=\"list\""));
    assert!(body.contains("aria-expanded=\"false\""));
    assert!(body.contains("data-value=\"sonarr\""));
    assert!(body.contains("data-doc=\"https://gethomepage.dev/widgets/services/sonarr/\""));
    // a renamed doc page
    assert!(body.contains("data-doc=\"https://gethomepage.dev/widgets/services/adguard-home/\""));
    assert!(body.matches("role=\"option\"").count() >= 164);
    assert!(!body.contains("<datalist"));
}

#[tokio::test]
async fn info_widget_panels_use_the_combobox() {
    let t = app();
    let (s, _, body) = get(&t.app, "/widgets/edit?index=0").await;
    assert_eq!(s, StatusCode::OK);
    assert!(body.contains("role=\"combobox\""));
    assert!(body.contains("name=\"kind\""));
    assert_eq!(body.matches("role=\"option\"").count(), 14);
    assert!(body.contains("data-doc=\"https://gethomepage.dev/widgets/info/datetime/\""));
    assert!(!body.contains("<datalist"));

    let (_, _, add) = get(&t.app, "/widgets/add").await;
    assert!(add.contains("role=\"combobox\""));
    assert_eq!(add.matches("role=\"option\"").count(), 14);
    assert!(!add.contains("<datalist"));
}

#[tokio::test]
async fn a_type_that_is_not_in_the_list_is_saved_as_typed() {
    let t = app();
    let hs = hash(&t, "services.yaml");
    let ht = hash(&t, "settings.yaml");
    let (s, _, _) = post(
        &t.app,
        "/services/save",
        &[
            ("path", "0.0"),
            ("name", "Sonarr"),
            ("widget_type", "notinthelist"),
            ("hash_services", &hs),
            ("hash_settings", &ht),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(read(&t, "services.yaml").contains("type: notinthelist"));
}

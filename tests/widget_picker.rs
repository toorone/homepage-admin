mod common;
use axum::http::StatusCode;
use common::*;
use homepage_admin::model::info_schema::INFO_KINDS;

fn app() -> TestApp {
    test_app(
        &[(
            "widgets.yaml",
            "- resources:\n    cpu: true\n- search:\n    provider: google\n",
        )],
        &[],
    )
}

#[tokio::test]
async fn add_panel_is_a_grid_of_kind_cards() {
    let t = app();
    let (s, _, body) = get(&t.app, "/widgets/add").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(body.matches("class=\"kind-card\"").count(), 14);
    let text = body
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&quot;", "\"")
        .replace("&amp;", "&");
    for k in INFO_KINDS.iter() {
        let name = k.name.replace('&', "&amp;");
        assert!(
            body.contains(&format!(
                "<button type=\"submit\" name=\"kind\" value=\"{}\" class=\"kind-card\" formnovalidate>",
                k.kind
            )),
            "{}",
            k.kind
        );
        assert!(body.contains(&format!("<strong>{name}</strong>")), "{name}");
        // Compare as text: the page escapes quotes and ampersands.
        assert!(text.contains(k.description), "{}", k.description);
    }
    assert!(body.contains("Date &amp; time"));
    assert!(body.contains("Shows the date and time in your format"));
    assert!(body.contains("Other type…"));
    assert!(body.contains("hx-post=\"/widgets/new\""));
    assert!(body.contains("gethomepage.dev/configs/info-widgets/"));
    assert!(!body.contains("<datalist"));
    // The combo for other types is still there, off until asked for.
    assert!(body.contains("role=\"combobox\""));
    assert!(body.contains("Add widget</button>"));
}

#[tokio::test]
async fn picking_a_card_adds_the_widget_and_opens_its_form() {
    let t = app();
    let h = hash(&t, "widgets.yaml");
    let (s, headers, _) = post(
        &t.app,
        "/widgets/new",
        &[("kind", "datetime"), ("hash_widgets", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(read(&t, "widgets.yaml")
        .trim_end()
        .ends_with("- datetime: {}"));
    let trig: serde_json::Value =
        serde_json::from_str(headers.get("HX-Trigger").unwrap().to_str().unwrap()).unwrap();
    assert_eq!(trig["openPanel"], "/widgets/edit?index=2");
    assert_eq!(trig["toast"]["kind"], "ok");
    assert_eq!(trig["toast"]["msg"], "Added widget “datetime”");
    assert!(trig.get("closePanel").is_none());
    // The URL it names opens the new widget's form.
    let (s, _, form) = get(&t.app, "/widgets/edit?index=2").await;
    assert_eq!(s, StatusCode::OK);
    assert!(form.contains("hx-post=\"/widgets/edit\""));
}

#[tokio::test]
async fn an_other_type_is_added_as_typed() {
    let t = app();
    let h = hash(&t, "widgets.yaml");
    let (s, headers, _) = post(
        &t.app,
        "/widgets/new",
        &[("kind", "madeup"), ("hash_widgets", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(read(&t, "widgets.yaml").contains("- madeup"));
    assert!(headers
        .get("HX-Trigger")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("\"openPanel\":\"/widgets/edit?index=2\""));
}

#[tokio::test]
async fn an_empty_kind_is_refused() {
    let t = app();
    let h = hash(&t, "widgets.yaml");
    let before = read(&t, "widgets.yaml");
    let (s, _, _) = post(
        &t.app,
        "/widgets/new",
        &[("kind", "  "), ("hash_widgets", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&t, "widgets.yaml"), before);
}

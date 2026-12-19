//! The field list ("Other fields", "More fields", "Other settings"): a type
//! toggle instead of a select, a switch for yes/no, sub-rows for flat lists
//! and maps, a YAML box for anything deeper. The posted fields are unchanged.
mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;
use homepage_admin::yaml::{parse, Value};

/// In the form the store writes, so an unedited save can be byte-identical.
/// An unknown kind, so the editor shows the field list for every option.
const SRC: &str = "- mywidget:\n    focus: true\n    tags:\n      - a\n      - b\n    ports:\n      - 1\n      - 2\n    format:\n      dateStyle: short\n      hour12: true\n      none: null\n    headers:\n      a:\n        b: 1\n    nothing: null\n    count: 5\n    label: \"{{HOMEPAGE_VAR_LABEL}}\"\n    text: Hello\n";

fn app() -> TestApp {
    test_app(&[("widgets.yaml", SRC)], &[])
}

async fn panel(t: &TestApp) -> String {
    let (s, _, html) = get(&t.app, "/widgets/edit?index=0").await;
    assert_eq!(s, StatusCode::OK, "{html}");
    html
}

/// The `.kv-row` that starts with the hidden `_orig` input for `key`.
fn row<'a>(html: &'a str, key: &str) -> &'a str {
    let start = html
        .find(&format!("name=\"extra_orig\" value=\"{key}\""))
        .unwrap_or_else(|| panic!("no row {key}"));
    let rest = &html[start..];
    let end = rest[1..]
        .find("name=\"extra_orig\"")
        .map(|i| i + 1)
        .unwrap_or(rest.len());
    &rest[..end]
}

fn no_templates(s: &str) -> String {
    regex::Regex::new(r"(?s)<template\b.*?</template>")
        .unwrap()
        .replace_all(s, "")
        .into_owned()
}

async fn save(t: &TestApp, form: &[(String, String)]) -> String {
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, b) = post(&t.app, "/widgets/edit", &pairs).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    read(t, "widgets.yaml")
}

#[tokio::test]
async fn kv_row_has_type_toggle_and_hidden_type() {
    let t = app();
    let html = panel(&t).await;
    let r = row(&html, "text");
    assert!(
        r.contains("<input type=\"hidden\" name=\"extra_type\" value=\"string\""),
        "{r}"
    );
    assert!(
        r.contains("role=\"radiogroup\" aria-label=\"Value type\""),
        "{r}"
    );
    assert!(
        r.contains("role=\"radio\" aria-checked=\"false\" data-type=\"number\""),
        "{r}"
    );
    assert!(
        r.contains("role=\"radio\" aria-checked=\"true\" data-type=\"string\""),
        "{r}"
    );
    for title in ["Auto", "Text", "Number", "Yes/No", "List", "Group"] {
        assert!(r.contains(&format!("title=\"{title}\"")), "{title}: {r}");
    }
    assert!(!r.contains("<select"), "{r}");
    // No select anywhere: the environment-variable row has the toggle too,
    // keeps its value, badge and hint, and posts the same fields.
    assert!(!html.contains("<select class=\"kv-type\""), "{html}");
    let env = row(&html, "label");
    assert!(
        env.contains("role=\"radiogroup\" aria-label=\"Value type\""),
        "{env}"
    );
    assert!(
        env.contains("name=\"extra_type\" value=\"string\""),
        "{env}"
    );
    assert!(env.contains(">{{HOMEPAGE_VAR_LABEL}}</textarea>"), "{env}");
    assert!(env.contains("from environment"), "{env}");
    // Value controls are named after their field.
    assert!(row(&html, "focus").contains("aria-label=\"Value of focus\""));
    assert!(row(&html, "tags").contains("aria-label=\"Item value in tags\""));
    // The service panel's widget settings use the same rows.
    let t = test_app(&[("services.yaml", &fixture("services.yaml"))], &[]);
    let (_, _, html) = get(&t.app, "/services/edit?path=0.0").await;
    assert!(
        html.contains("name=\"wextra_type\" value=\"boolean\""),
        "{html}"
    );
    assert!(
        html.contains("role=\"switch\" aria-checked=\"true\""),
        "{html}"
    );
    assert!(!html.contains("<select class=\"kv-type\""));
}

#[tokio::test]
async fn bool_row_renders_a_switch() {
    let t = app();
    let html = panel(&t).await;
    let r = row(&html, "focus");
    assert!(r.contains("role=\"switch\" aria-checked=\"true\""), "{r}");
    assert!(r.contains("name=\"extra_type\" value=\"boolean\""), "{r}");
    // The posted value stays in the (hidden) textarea.
    assert!(r.contains("name=\"extra_value\""), "{r}");
    assert!(r.contains(">true</textarea>"), "{r}");
}

#[tokio::test]
async fn map_of_scalars_renders_sub_rows() {
    let t = app();
    let html = panel(&t).await;
    let r = row(&html, "format");
    // Sub-rows outside the <template> used to add new ones.
    let shown = no_templates(r);
    assert_eq!(shown.matches("<div class=\"kv-sub\"").count(), 3, "{shown}");
    assert!(shown.contains("value=\"dateStyle\""), "{shown}");
    // A stored null is marked, so an empty item writes null back.
    assert_eq!(shown.matches("<div class=\"kv-sub\" data-null>").count(), 1);
    assert!(shown.contains("value=\"hour12\""), "{shown}");
    assert!(shown.contains("data-kind=\"map\""), "{shown}");
    let l = row(&html, "tags");
    let shown = no_templates(l);
    assert_eq!(shown.matches("<div class=\"kv-sub\"").count(), 2, "{shown}");
    assert!(shown.contains("data-kind=\"list\""), "{shown}");
    // Sub-row inputs carry no name: only the textarea is posted.
    assert!(!shown.contains("name=\"kv"), "{shown}");
}

#[tokio::test]
async fn deep_map_renders_yaml_box() {
    let t = app();
    let html = panel(&t).await;
    let r = row(&html, "headers");
    assert!(r.contains("kv-value code"), "{r}");
    assert!(r.contains("aria-label=\"YAML of headers\""), "{r}");
    assert!(!no_templates(r).contains("class=\"kv-sub\""), "{r}");
}

#[tokio::test]
async fn unedited_rich_rows_round_trip() {
    let t = app();
    let html = panel(&t).await;
    let form = browser_form(&html);
    let out = save(&t, &form).await;
    assert_eq!(out, SRC);
}

#[tokio::test]
async fn json_value_for_map_saves_typed() {
    let t = app();
    let html = panel(&t).await;
    let mut form = browser_form(&html);
    let mut it = form
        .iter_mut()
        .skip_while(|(k, v)| !(k == "extra_key" && v == "format"));
    it.next();
    for (k, v) in it {
        if k == "extra_value" {
            *v = "{\"dateStyle\":\"long\",\"hour12\":false,\"n\":3}".into();
            break;
        }
    }
    let out = save(&t, &form).await;
    let v = parse(&out).unwrap();
    let f = v[0]["mywidget"]["format"].as_mapping().unwrap().clone();
    assert_eq!(f.get("dateStyle"), Some(&Value::String("long".into())));
    assert_eq!(f.get("hour12"), Some(&Value::Bool(false)));
    assert_eq!(f.get("n").and_then(|n| n.as_i64()), Some(3));
    // Only that row changed.
    assert!(out.contains("tags:\n      - a\n      - b\n"), "{out}");
}

#[tokio::test]
async fn odd_numbers_keep_the_yaml_box() {
    for n in [
        "1.0e-7",
        "1.0e+20",
        ".inf",
        "-.inf",
        ".nan",
        "18446744073709551615",
    ] {
        let src = format!("- mywidget:\n    format:\n      threshold: {n}\n      label: x\n");
        let t = test_app(&[("widgets.yaml", &src)], &[]);
        let html = panel(&t).await;
        let r = row(&html, "format");
        assert!(r.contains("kv-value code"), "{n}: {r}");
        assert!(!no_templates(r).contains("<div class=\"kv-sub\""), "{n}");
        // Editing a sibling in the YAML box keeps the number a number.
        let mut form = browser_form(&html);
        for (k, v) in form.iter_mut() {
            if k == "extra_value" && v.contains("label: x") {
                *v = v.replace("label: x", "label: y");
            }
        }
        let out = save(&t, &form).await;
        let v = parse(&out).unwrap();
        let f = &v[0]["mywidget"]["format"];
        assert!(f["threshold"].is_number(), "{n}: {out}");
        assert_eq!(f["label"], Value::String("y".into()));
    }
    // Plain numbers still get sub-rows.
    let src = "- mywidget:\n    format:\n      a: 3\n      b: 0.5\n      c: -9007199254740992\n";
    let t = test_app(&[("widgets.yaml", src)], &[]);
    let html = panel(&t).await;
    assert_eq!(
        no_templates(row(&html, "format"))
            .matches("<div class=\"kv-sub\"")
            .count(),
        3
    );
}

#[tokio::test]
async fn secret_rows_use_the_toggle_and_stay_masked() {
    let src =
        "- mywidget:\n    password: S3CR3T-apikey-1\n    auth:\n      token: S3CR3T-apikey-2\n";
    let t = test_app(&[("widgets.yaml", src)], &[]);
    let html = panel(&t).await;
    assert!(!html.contains("S3CR3T"), "{html}");
    let r = row(&html, "password");
    assert!(
        r.contains("role=\"radiogroup\" aria-label=\"Value type\""),
        "{r}"
    );
    assert!(
        r.contains("type=\"password\" class=\"kv-value\" name=\"extra_value\" value=\"\""),
        "{r}"
    );
    assert!(!html.contains("<select"), "{html}");
    let k = row(&html, "auth");
    assert!(k.contains("name=\"extra_type\" value=\"keep\""), "{k}");
    // An unedited save keeps both secrets.
    let out = save(&t, &browser_form(&html)).await;
    assert_eq!(out, src);
}

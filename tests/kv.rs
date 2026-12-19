use homepage_admin::web::icons::preview_url;
use homepage_admin::{kv::*, secrets::*, yaml::Value};

#[test]
fn infer_rules() {
    assert_eq!(infer("8080"), Value::Number(8080.into()));
    assert_eq!(infer("-1.5"), Value::Number((-1.5f64).into()));
    for s in ["08", "True", "yes", "1.", "", "0x1F"] {
        assert_eq!(infer(s), Value::String(s.into()), "{s}");
    }
    assert_eq!(infer("false"), Value::Bool(false));
}

#[test]
fn typed_parsing() {
    assert_eq!(
        parse_typed(KvType::String, "true").unwrap(),
        Value::String("true".into())
    );
    assert!(parse_typed(KvType::Number, "x")
        .unwrap_err()
        .contains("number"));
    assert!(parse_typed(KvType::List, "[a, b]").unwrap().is_sequence());
    assert!(parse_typed(KvType::List, "a: 1").is_err());
    assert!(parse_typed(KvType::Map, "a: [").is_err());
    assert_eq!(type_of(&Value::Bool(false)), KvType::Boolean);
}

#[test]
fn secret_keys_and_placeholders() {
    for k in [
        "key",
        "password",
        "token",
        "apiKey",
        "api_key",
        "secret",
        "clientSecret",
        "accessToken",
        "authKey",
    ] {
        assert!(is_secret_key(k), "{k}");
    }
    for k in [
        "url",
        "type",
        "username",
        "fields",
        "enableQueue",
        "monkeys",
    ] {
        assert!(!is_secret_key(k), "{k}");
    }
    assert!(
        is_env_placeholder("{{HOMEPAGE_VAR_X}}")
            && is_env_placeholder("{{HOMEPAGE_FILE_X}}")
            && !is_env_placeholder("{{X}}")
    );
}

#[test]
fn icon_preview_urls() {
    assert_eq!(preview_url(""), None);
    assert_eq!(
        preview_url("https://x.test/a.png").as_deref(),
        Some("https://x.test/a.png")
    );
    assert_eq!(preview_url("/icons/a.png").as_deref(), Some("/icons/a.png"));
    assert_eq!(
        preview_url("mdi-home").as_deref(),
        Some("https://cdn.jsdelivr.net/npm/@mdi/svg@latest/svg/home.svg")
    );
    assert_eq!(
        preview_url("mdi-home-#ff00AA").as_deref(),
        Some("https://cdn.jsdelivr.net/npm/@mdi/svg@latest/svg/home.svg")
    );
    assert_eq!(
        preview_url("si-github.svg").as_deref(),
        Some("https://cdn.jsdelivr.net/npm/simple-icons@latest/icons/github.svg")
    );
    assert_eq!(
        preview_url("sh-plex").as_deref(),
        Some("https://cdn.jsdelivr.net/gh/selfhst/icons@main/png/plex.png")
    );
    assert_eq!(
        preview_url("sh-plex.svg").as_deref(),
        Some("https://cdn.jsdelivr.net/gh/selfhst/icons@main/svg/plex.svg")
    );
    assert_eq!(
        preview_url("sh-plex.webp").as_deref(),
        Some("https://cdn.jsdelivr.net/gh/selfhst/icons@main/webp/plex.webp")
    );
    assert_eq!(
        preview_url("sonarr.png").as_deref(),
        Some("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/sonarr.png")
    );
    assert_eq!(
        preview_url("sonarr").as_deref(),
        Some("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/sonarr.png")
    );
    assert_eq!(
        preview_url("sonarr.svg").as_deref(),
        Some("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/sonarr.svg")
    );
    assert_eq!(
        preview_url("sonarr.webp").as_deref(),
        Some("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/webp/sonarr.webp")
    );
}

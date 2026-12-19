use homepage_admin::config::AppConfig;
use std::collections::HashMap;

#[test]
fn defaults_match_spec() {
    let m: HashMap<_, _> = [("ALLOWED_HOSTS".to_string(), "admin.lan".to_string())].into();
    let c = AppConfig::from_env_map(&m).unwrap();
    assert_eq!(c.config_dir.to_str(), Some("/app/config"));
    assert_eq!(c.backup_dir.to_str(), Some("/app/config/.admin-backups"));
    assert_eq!(c.backup_keep, 50);
    assert_eq!(c.bind.to_string(), "0.0.0.0:3001");
    assert_eq!(c.owner, None);
    assert!(c.allowed_origins.is_empty());
}

#[test]
fn reads_overrides_and_rejects_half_owner() {
    let m: HashMap<_, _> = [
        ("CONFIG_DIR", "/c"),
        ("BACKUP_KEEP", "3"),
        ("PUID", "1000"),
        ("PGID", "1000"),
        ("ALLOWED_ORIGINS", "https://a.example, https://b.example"),
        ("ALLOWED_HOSTS", " admin.example.lan, ,192.168.1.20:3001 "),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    let c = AppConfig::from_env_map(&m).unwrap();
    assert_eq!(c.backup_dir.to_str(), Some("/c/.admin-backups"));
    assert_eq!(c.backup_keep, 3);
    assert_eq!(c.owner, Some((1000, 1000)));
    assert_eq!(
        c.allowed_origins,
        vec!["https://a.example", "https://b.example"]
    );
    assert_eq!(
        c.allowed_hosts,
        vec!["admin.example.lan", "192.168.1.20:3001"]
    );
    let half: HashMap<_, _> = [
        ("PUID".to_string(), "1".to_string()),
        ("ALLOWED_HOSTS".to_string(), "a".to_string()),
    ]
    .into();
    assert!(AppConfig::from_env_map(&half).is_err());
}

#[test]
fn allowed_hosts_is_required() {
    let e = AppConfig::from_env_map(&HashMap::new()).unwrap_err();
    assert_eq!(
        e,
        "ALLOWED_HOSTS is required, e.g. ALLOWED_HOSTS=admin.example.lan,192.168.1.20:3001"
    );
    for blank in ["", "  ", " , ,"] {
        let m: HashMap<_, _> = [("ALLOWED_HOSTS".to_string(), blank.to_string())].into();
        assert!(AppConfig::from_env_map(&m).is_err(), "{blank:?}");
    }
}

#[test]
fn homepage_api_url_is_optional_and_separate() {
    let base = |extra: &[(&str, &str)]| -> HashMap<String, String> {
        let mut m: HashMap<String, String> =
            [("ALLOWED_HOSTS".to_string(), "a".to_string())].into();
        for (k, v) in extra {
            m.insert(k.to_string(), v.to_string());
        }
        m
    };
    let c = AppConfig::from_env_map(&base(&[])).unwrap();
    assert_eq!(c.homepage_api_url, None);
    assert_eq!(c.homepage_url, None);
    let c = AppConfig::from_env_map(&base(&[
        ("HOMEPAGE_URL", "http://homepage.example.lan"),
        ("HOMEPAGE_API_URL", " http://homepage:3000 "),
    ]))
    .unwrap();
    assert_eq!(
        c.homepage_url.as_deref(),
        Some("http://homepage.example.lan")
    );
    assert_eq!(c.homepage_api_url.as_deref(), Some("http://homepage:3000"));
}

fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    let mut m: HashMap<String, String> = [("ALLOWED_HOSTS".to_string(), "a".to_string())].into();
    for (k, v) in pairs {
        m.insert(k.to_string(), v.to_string());
    }
    m
}

#[test]
fn backup_keep_must_be_at_least_one() {
    for bad in ["0", "-1", "x", "1.5"] {
        let e = AppConfig::from_env_map(&env(&[("BACKUP_KEEP", bad)])).unwrap_err();
        assert!(
            e.starts_with("BACKUP_KEEP must be a whole number, at least 1 (got "),
            "{bad}: {e}"
        );
    }
    let c = AppConfig::from_env_map(&env(&[("BACKUP_KEEP", "1")])).unwrap();
    assert_eq!(c.backup_keep, 1);
}

#[test]
fn backup_dir_must_not_be_or_contain_the_config_dir() {
    const MSG: &str = "BACKUP_DIR must not be the config folder or contain it.";
    for backup in ["/app/config", "/app/config/", "/app", "/"] {
        let e = AppConfig::from_env_map(&env(&[
            ("CONFIG_DIR", "/app/config"),
            ("BACKUP_DIR", backup),
        ]))
        .unwrap_err();
        assert_eq!(e, MSG, "{backup}");
    }
    // Default config dir with BACKUP_DIR set to it.
    let e = AppConfig::from_env_map(&env(&[("BACKUP_DIR", "/app/config")])).unwrap_err();
    assert_eq!(e, MSG);
    // Beside or below the config dir is fine.
    for backup in [
        "/app/config/.admin-backups",
        "/app/backups",
        "/app/config-backups",
        "/var/backups",
    ] {
        AppConfig::from_env_map(&env(&[
            ("CONFIG_DIR", "/app/config"),
            ("BACKUP_DIR", backup),
        ]))
        .unwrap_or_else(|e| panic!("{backup}: {e}"));
    }
}

#[test]
fn empty_homepage_api_url_falls_back_to_homepage_url() {
    let c = AppConfig::from_env_map(&env(&[
        ("HOMEPAGE_URL", "http://homepage.example.lan"),
        ("HOMEPAGE_API_URL", ""),
    ]))
    .unwrap();
    assert_eq!(c.homepage_api_url, None);
    // main.rs uses `homepage_api_url.or(homepage_url)`.
    let used = c
        .homepage_api_url
        .clone()
        .or_else(|| c.homepage_url.clone());
    assert_eq!(used.as_deref(), Some("http://homepage.example.lan"));
}

#[cfg(unix)]
#[test]
fn non_unicode_environment_entries_are_skipped() {
    use homepage_admin::config::env_map;
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let vars = vec![
        (OsString::from("ALLOWED_HOSTS"), OsString::from("a")),
        (OsString::from("JUNK"), OsString::from_vec(vec![0xff, 0xfe])),
        (OsString::from_vec(vec![0xff]), OsString::from("v")),
    ];
    let m = env_map(vars);
    assert_eq!(m.len(), 1);
    assert_eq!(m["ALLOWED_HOSTS"], "a");
}

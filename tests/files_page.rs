mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;
use homepage_admin::store::ConfigFile;

const SERVICES: &str = "- Media:\n    - Plex:\n        href: http://a.local\n        key: s3cr3t\n";

fn app() -> TestApp {
    test_app(
        &[
            ("services.yaml", SERVICES),
            ("settings.yaml", "title: Home\n"),
            ("custom.css", "body { color: red; }\n"),
        ],
        &[],
    )
}

fn backups(t: &TestApp, f: ConfigFile) -> usize {
    t.store.list_backups(f).unwrap().len()
}

#[tokio::test]
async fn index_lists_all_files() {
    let t = app();
    let (st, _, body) = get(&t.app, "/files").await;
    assert_eq!(st, StatusCode::OK);
    for f in ConfigFile::ALL {
        assert!(
            body.contains(&format!("/files/{}\"", f.file_name())),
            "{f:?}"
        );
    }
    assert!(body.contains("Styles added to your dashboard"));
    assert!(body.contains("Scripts added to your dashboard"));
    assert!(body.contains("Raw YAML"));
    assert!(body.contains("aria-current=\"page\""));
}

#[tokio::test]
async fn yaml_hidden_until_reveal() {
    let t = app();
    let (st, h, body) = get(&t.app, "/files/services.yaml").await;
    assert_eq!(st, StatusCode::OK);
    assert!(!body.contains("s3cr3t") && !body.contains("Plex"));
    assert!(body.contains("hx-get=\"/files/services.yaml/raw\""));
    assert!(body.contains("Show contents"));
    assert_eq!(h["cache-control"], "no-store");
    let (st, h, frag) = get(&t.app, "/files/services.yaml/raw").await;
    assert_eq!(st, StatusCode::OK);
    assert!(frag.contains("s3cr3t"));
    assert_eq!(h["cache-control"], "no-store");
    assert!(frag.contains("spellcheck=\"false\"") && frag.contains("data-code"));
}

#[tokio::test]
async fn raw_textarea_is_escaped() {
    let t = test_app(&[("custom.js", "</textarea><b>x</b> & \"q\"\n")], &[]);
    let (_, _, body) = get(&t.app, "/files/custom.js").await;
    assert!(!body.contains("<b>x</b>"), "{body}");
    assert!(body.contains("&lt;/textarea&gt;"));
    // and it submits back unchanged
    let form = browser_form(&body);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    post(&t.app, "/files/custom.js", &pairs).await;
    assert_eq!(read(&t, "custom.js"), "</textarea><b>x</b> & \"q\"\n");
}

#[tokio::test]
async fn css_editor_saves() {
    let t = app();
    let (_, _, page) = get(&t.app, "/files/custom.css").await;
    assert!(page.contains("body { color: red; }"), "css is not locked");
    let h = hash(&t, "custom.css");
    let before = backups(&t, ConfigFile::CustomCss);
    let (st, hd, body) = post(
        &t.app,
        "/files/custom.css",
        &[("hash", &h), ("content", "a {\r\n  color: blue;\r\n}")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(hd["hx-trigger"].to_str().unwrap().contains("Saved"));
    assert_eq!(read(&t, "custom.css"), "a {\n  color: blue;\n}\n");
    assert!(
        backups(&t, ConfigFile::CustomCss) > before,
        "a backup was made"
    );
    // the fragment comes back carrying the new hash
    assert!(body.contains(&hash(&t, "custom.css")));
}

#[tokio::test]
async fn stale_hash_is_409_nothing_written() {
    let t = app();
    let (st, _, _) = post(
        &t.app,
        "/files/custom.css",
        &[("hash", "deadbeef"), ("content", "x\n")],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(read(&t, "custom.css"), "body { color: red; }\n");
}

#[tokio::test]
async fn invalid_yaml_is_422_unchanged() {
    let t = app();
    let h = hash(&t, "services.yaml");
    let (st, hd, body) = post(
        &t.app,
        "/files/services.yaml",
        &[("hash", &h), ("content", "a: [\nkey: s3cr3t-leak")],
    )
    .await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    let toast = hd["hx-trigger"].to_str().unwrap().to_string();
    assert!(toast.contains("Not valid YAML: line "), "{toast}");
    assert!(toast.contains("column"), "{toast}");
    assert!(
        !toast.contains("s3cr3t") && !body.contains("s3cr3t"),
        "{toast} {body}"
    );
    assert!(!toast.contains("a: ["));
    assert_eq!(read(&t, "services.yaml"), SERVICES);
}

#[tokio::test]
async fn golden_raw_unedited_save() {
    for name in [
        "services.yaml",
        "settings.yaml",
        "bookmarks.yaml",
        "widgets.yaml",
    ] {
        let src = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/user")
                .join(name),
        )
        .unwrap();
        let t = test_app(&[(name, &src)], &[]);
        let f = ConfigFile::from_file_name(name).unwrap();
        let orig = read(&t, name);
        let (_, _, frag) = get(&t.app, &format!("/files/{name}/raw")).await;
        let form = browser_form(&frag);
        assert!(form.iter().any(|(k, _)| k == "hash"));
        let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let (st, _, _) = post(&t.app, &format!("/files/{name}"), &pairs).await;
        assert_eq!(st, StatusCode::OK, "{name}");
        assert_eq!(read(&t, name), orig, "{name} changed");
        assert_eq!(backups(&t, f), 0, "{name} made a backup");
    }
}

#[tokio::test]
async fn golden_edge_cases_unedited() {
    // leading blank line, no final newline, an empty file
    for (name, src) in [
        ("custom.css", "\n\nbody{}\n"),
        ("custom.js", "console.log(1)"),
        ("kubernetes.yaml", ""),
    ] {
        let t = test_app(&[(name, src)], &[]);
        let f = ConfigFile::from_file_name(name).unwrap();
        let (_, _, page) = get(&t.app, &format!("/files/{name}/raw")).await;
        let form = browser_form(&page);
        let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let (st, _, _) = post(&t.app, &format!("/files/{name}"), &pairs).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(read(&t, name), src, "{name}");
        assert_eq!(backups(&t, f), 0, "{name}");
    }
}

fn board_hash(html: &str, attr: &str) -> String {
    let marker = format!("{attr}=\"");
    let i = html.find(&marker).expect("board hash attribute") + marker.len();
    html[i..i + html[i..].find('"').unwrap()].to_string()
}

#[tokio::test]
async fn raw_save_invalidates_board_hash() {
    let t = app();
    // The hashes the board page itself carries, as a browser holds them.
    let (_, _, board) = get(&t.app, "/services").await;
    let old_s = board_hash(&board, "data-hash-services");
    let old_t = board_hash(&board, "data-hash-settings");
    assert_eq!(old_s, hash(&t, "services.yaml"));
    let (st, _, _) = post(
        &t.app,
        "/files/services.yaml",
        &[
            ("hash", &old_s),
            (
                "content",
                "- Media:\n    - Plex:\n        href: http://b.local\n",
            ),
        ],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let saved = read(&t, "services.yaml");
    let (st, _, _) = post(
        &t.app,
        "/services/move",
        &[
            ("from", "0.0"),
            ("to_parent", "0"),
            ("to_index", "0"),
            ("hash_services", &old_s),
            ("hash_settings", &old_t),
        ],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(read(&t, "services.yaml"), saved);
}

#[tokio::test]
async fn files_pages_are_not_cacheable() {
    let t = app();
    for uri in [
        "/files/custom.css",
        "/files/services.yaml",
        "/files/custom.css/raw",
        "/files/services.yaml/raw",
    ] {
        let (st, headers, _) = get(&t.app, uri).await;
        assert_eq!(st, StatusCode::OK, "{uri}");
        assert_eq!(headers["cache-control"], "no-store", "{uri}");
    }
}

#[tokio::test]
async fn unknown_file_404() {
    let t = app();
    for p in [
        "/files/passwd",
        "/files/..%2Fservices.yaml",
        "/files/passwd/raw",
        "/files/..%2Fservices.yaml/raw",
    ] {
        let (st, _, _) = get(&t.app, p).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{p}");
    }
    let (st, _, _) = post(&t.app, "/files/passwd", &[("hash", "x"), ("content", "y")]).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

async fn unedited(t: &TestApp, name: &str) -> StatusCode {
    let (_, _, frag) = get(&t.app, &format!("/files/{name}/raw")).await;
    let form = browser_form(&frag);
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    post(&t.app, &format!("/files/{name}"), &pairs).await.0
}

#[tokio::test]
async fn crlf_file_unedited_is_byte_identical() {
    for src in ["a {\r\n}\r\n", "a {\r\n  b: c;\n}\r\n", "a {\r\n}"] {
        let t = test_app(&[("custom.css", src)], &[]);
        assert_eq!(unedited(&t, "custom.css").await, StatusCode::OK);
        assert_eq!(read(&t, "custom.css"), src);
        assert_eq!(backups(&t, ConfigFile::CustomCss), 0, "{src:?}");
    }
}

#[tokio::test]
async fn crlf_file_edited_stays_crlf() {
    let t = test_app(&[("custom.css", "a {\r\n}\r\n")], &[]);
    let h = hash(&t, "custom.css");
    let (st, _, _) = post(
        &t.app,
        "/files/custom.css",
        &[("hash", &h), ("content", "a {\r\n  x: y;\r\n}\r\n")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(read(&t, "custom.css"), "a {\r\n  x: y;\r\n}\r\n");
    // a mixed file that is edited is written with LF
    let t = test_app(&[("custom.css", "a {\r\n}\n")], &[]);
    let h = hash(&t, "custom.css");
    post(
        &t.app,
        "/files/custom.css",
        &[("hash", &h), ("content", "b {\r\n}\r\n")],
    )
    .await;
    assert_eq!(read(&t, "custom.css"), "b {\n}\n");
}

#[tokio::test]
async fn golden_other_yaml_files() {
    let files = [
        (
            "docker.yaml",
            "my-docker:\n  socket: /var/run/docker.sock\nremote:\n  host: 192.168.1.5\n  port: 2375\n",
        ),
        (
            "kubernetes.yaml",
            "# kube\nmode: cluster\n",
        ),
        (
            "proxmox.yaml",
            "# proxmox hosts\npve:\n  url: https://pve.local:8006\n  token: root@pam!homepage # api token\n  secret: 1234-abcd\n",
        ),
        ("bookmarks.yaml", "# top
base: &base
  icon: x.png # trailing
other:
  <<: *base
  extra: 1
"),
    ];
    for (name, src) in files {
        let t = test_app(&[(name, src)], &[]);
        assert_eq!(unedited(&t, name).await, StatusCode::OK, "{name}");
        assert_eq!(read(&t, name), src, "{name}");
        let f = ConfigFile::from_file_name(name).unwrap();
        assert_eq!(backups(&t, f), 0, "{name}");
    }
}

#[tokio::test]
async fn write_guard_and_host_guard_cover_files() {
    let t = app();
    let h = hash(&t, "custom.css");
    let (st, _, _) = post_raw(
        &t.app,
        "/files/custom.css",
        &[("Host", "test"), ("Origin", "http://test")],
        &[("hash", &h), ("content", "x\n")],
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(read(&t, "custom.css"), "body { color: red; }\n");
    let (st, _, _) = request(&t.app, "GET", "/files", &[("Host", "evil.example:3001")]).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn non_utf8_file_is_read_only_and_never_rewritten() {
    let t = test_app(&[("custom.css", "")], &[]);
    let p = t.dir.path().join("config/custom.css");
    let bytes: &[u8] = b"/* caf\xe9 */\nbody{}\n";
    std::fs::write(&p, bytes).unwrap();
    let (s, _, page) = get(&t.app, "/files/custom.css").await;
    assert_eq!(s, StatusCode::OK);
    assert!(page.contains("isn&#39;t UTF-8 text") || page.contains("isn't UTF-8 text"));
    assert!(!page.contains("Save changes"));
    // The size shown would be of the lossy text, so none is shown.
    let head = &page[page.find("class=\"editor-meta\"").expect("meta")..];
    let head = &head[..head.find("</span>").unwrap()];
    assert!(!head.contains("byte") && !head.contains("line"), "{head}");
    assert!(head.contains("read only"), "{head}");
    // Posting is refused with 422, whatever the content.
    let h = hash(&t, "custom.css");
    for content in ["/* caf\u{fffd} */\nbody{}\n", "other\n"] {
        let (s, _, _) = post(
            &t.app,
            "/files/custom.css",
            &[("hash", &h), ("content", content)],
        )
        .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(std::fs::read(&p).unwrap(), bytes);
    assert!(t
        .store
        .list_backups(ConfigFile::CustomCss)
        .unwrap()
        .is_empty());
}

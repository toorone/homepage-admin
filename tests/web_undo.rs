mod common;
use axum::http::{HeaderMap, StatusCode};
use common::*;
use homepage_admin::store::{ConfigFile, Hash};

const SERVICES: &str = "- Media:\n    - Plex:\n        href: http://plex/\n    - Sub:\n        - Inner:\n            href: http://inner/\n- Dev:\n    - Git:\n        href: http://git/\n";
const BOOKMARKS: &str = "- Code:\n    - GitHub:\n        - href: https://github.com/\n- Other:\n    - Docs:\n        - href: https://docs/\n";
const SETTINGS: &str = "title: T\nlayout:\n  Media:\n    tab: Home\n  Dev:\n    tab: Work\n";
const WIDGETS: &str =
    "- search:\n    provider: google\n- datetime:\n    format:\n      timeStyle: short\n";
const DOCKER: &str =
    "local:\n  socket: /var/run/docker.sock\nremote:\n  host: 10.0.0.2\n  port: 2375\n";

fn q(s: &str) -> String {
    format!("\u{201c}{s}\u{201d}")
}

fn app() -> TestApp {
    test_app(
        &[
            ("services.yaml", SERVICES),
            ("bookmarks.yaml", BOOKMARKS),
            ("settings.yaml", SETTINGS),
            ("widgets.yaml", WIDGETS),
            ("docker.yaml", DOCKER),
        ],
        &[],
    )
}

/// The `toast` object of a response's HX-Trigger.
fn toast(h: &HeaderMap) -> serde_json::Value {
    let raw = h.get("HX-Trigger").expect("HX-Trigger").to_str().unwrap();
    let v: serde_json::Value = serde_json::from_str(raw).unwrap();
    v["toast"].clone()
}

async fn post_with(
    t: &TestApp,
    uri: &str,
    files: &[(&str, &str)],
    form: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let hashes: Vec<(String, String)> = files
        .iter()
        .map(|(file, field)| (field.to_string(), hash(t, file)))
        .collect();
    let mut f: Vec<(&str, &str)> = form.to_vec();
    for (k, v) in &hashes {
        f.push((k, v));
    }
    post(&t.app, uri, &f).await
}

const S: &[(&str, &str)] = &[
    ("services.yaml", "hash_services"),
    ("settings.yaml", "hash_settings"),
];
const B: &[(&str, &str)] = &[
    ("bookmarks.yaml", "hash_bookmarks"),
    ("settings.yaml", "hash_settings"),
];

async fn undo(t: &TestApp, change: &str, board: &str) -> (StatusCode, HeaderMap, String) {
    post(&t.app, "/undo", &[("change", change), ("board", board)]).await
}

#[tokio::test]
async fn delete_toast_offers_undo_and_undo_restores_exact_bytes() {
    let t = app();
    let (s, h, _) = post_with(&t, "/items/delete", S, &[("path", "0.0")]).await;
    assert_eq!(s, StatusCode::OK);
    let tt = toast(&h);
    assert_eq!(tt["kind"], "ok");
    assert_eq!(tt["msg"], format!("Deleted service {}", q("Plex")));
    assert_eq!(tt["board"], "services");
    let id = tt["undo"].as_str().expect("undo id").to_string();
    assert_eq!(t.store.changes()[0].id, id);
    assert_ne!(read(&t, "services.yaml"), SERVICES);
    let n = t.store.changes().len();

    let (s, h, body) = undo(&t, &id, "services").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(read(&t, "services.yaml"), SERVICES, "exact bytes back");
    assert!(body.contains("id=\"board\"") && body.contains("Plex"));
    let latest = &t.store.changes()[0];
    assert_eq!(
        t.store.changes().len(),
        n + 1,
        "one journal entry for the undo"
    );
    assert_eq!(
        latest.summary,
        format!("Undid: Deleted service {} from {}", q("Plex"), q("Media"))
    );
    let tt = toast(&h);
    assert_eq!(tt["kind"], "ok");
    assert!(
        tt.get("undo").is_none(),
        "an undo is not itself offered for undo"
    );
}

#[tokio::test]
async fn pair_delete_undo_restores_both_files_in_one_entry() {
    let t = app();
    // A top-level group with a layout entry: services and settings change together.
    let (s, h, _) = post_with(&t, "/items/delete", S, &[("path", "0")]).await;
    assert_eq!(s, StatusCode::OK);
    let id = toast(&h)["undo"].as_str().unwrap().to_string();
    assert_eq!(t.store.change(&id).unwrap().files.len(), 2);
    assert_ne!(read(&t, "settings.yaml"), SETTINGS);
    let n = t.store.changes().len();
    let (s, _, body) = undo(&t, &id, "services").await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(read(&t, "services.yaml"), SERVICES);
    assert_eq!(read(&t, "settings.yaml"), SETTINGS);
    assert_eq!(t.store.changes().len(), n + 1);
    let latest = &t.store.changes()[0];
    assert_eq!(latest.files.len(), 2);
    // The undo itself is a normal change: its backups hold what it replaced.
    for f in &latest.files {
        let b = f.backup.as_deref().expect("backed up");
        assert!(t.store.read_backup(f.file, b).unwrap().is_some());
    }
}

#[tokio::test]
async fn undo_after_a_later_edit_is_refused_and_changes_nothing() {
    let t = app();
    let (_, h, _) = post_with(&t, "/items/delete", S, &[("path", "0.0")]).await;
    let id = toast(&h)["undo"].as_str().unwrap().to_string();
    let (s, _, _) = post_with(&t, "/items/delete", S, &[("path", "1.0")]).await;
    assert_eq!(s, StatusCode::OK);
    let before = read(&t, "services.yaml");
    let settings = read(&t, "settings.yaml");
    let n = t.store.changes().len();
    let (s, h, body) = undo(&t, &id, "services").await;
    assert_eq!(s, StatusCode::CONFLICT);
    let msg =
        "Can't undo: services.yaml has changed since. Use History to restore an earlier version.";
    assert_eq!(body, msg);
    assert_eq!(toast(&h)["msg"], msg);
    assert_eq!(read(&t, "services.yaml"), before);
    assert_eq!(read(&t, "settings.yaml"), settings);
    assert_eq!(t.store.changes().len(), n, "no journal entry");
}

#[tokio::test]
async fn undo_twice_is_refused() {
    let t = app();
    let (_, h, _) = post_with(
        &t,
        "/widgets/delete",
        &[("widgets.yaml", "hash_widgets")],
        &[("index", "0")],
    )
    .await;
    let id = toast(&h)["undo"].as_str().unwrap().to_string();
    let (s, _, _) = undo(&t, &id, "widgets").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(read(&t, "widgets.yaml"), WIDGETS);
    let (s, _, _) = undo(&t, &id, "widgets").await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(read(&t, "widgets.yaml"), WIDGETS);
}

#[tokio::test]
async fn unknown_change_is_409() {
    let t = app();
    let (s, h, body) = undo(&t, "20990101T000000.000Z", "services").await;
    assert_eq!(s, StatusCode::CONFLICT);
    let msg = "Can't undo: this change is no longer in History.";
    assert_eq!(body, msg);
    assert_eq!(toast(&h)["kind"], "error");
    assert_eq!(toast(&h)["msg"], msg);
}

#[tokio::test]
async fn pruned_change_is_409() {
    // One backup kept: later saves prune the delete's backup and its entry.
    let t = test_app(
        &[("services.yaml", SERVICES), ("settings.yaml", SETTINGS)],
        &[("BACKUP_KEEP", "1")],
    );
    let (_, h, _) = post_with(&t, "/items/delete", S, &[("path", "0.0")]).await;
    let id = toast(&h)["undo"].as_str().unwrap().to_string();
    post_with(&t, "/items/delete", S, &[("path", "1.0")]).await;
    post_with(&t, "/items/delete", S, &[("path", "0.0")]).await;
    let before = read(&t, "services.yaml");
    let (s, _, body) = undo(&t, &id, "services").await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(body, "Can't undo: this change is no longer in History.");
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn pair_undo_refused_when_only_the_second_file_changed() {
    let t = app();
    let (_, h, _) = post_with(&t, "/items/delete", S, &[("path", "0")]).await;
    let id = toast(&h)["undo"].as_str().unwrap().to_string();
    let c = t.store.change(&id).unwrap();
    assert_eq!(c.files[0].file, ConfigFile::Services);
    assert_eq!(c.files[1].file, ConfigFile::Settings);
    // Edit settings.yaml only: delete the remaining tab.
    let (s, _, b) = post_with(
        &t,
        "/tabs/delete",
        &[("settings.yaml", "hash_settings")],
        &[("board", "services"), ("name", "Work")],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let services = read(&t, "services.yaml");
    let settings = read(&t, "settings.yaml");
    let n = t.store.changes().len();
    let (s, _, body) = undo(&t, &id, "services").await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(
        body,
        "Can't undo: settings.yaml has changed since. Use History to restore an earlier version."
    );
    assert_eq!(read(&t, "services.yaml"), services, "first file untouched");
    assert_eq!(read(&t, "settings.yaml"), settings);
    assert_eq!(t.store.changes().len(), n);
}

#[tokio::test]
async fn undo_needs_the_write_guard() {
    let t = app();
    let (_, h, _) = post_with(&t, "/items/delete", S, &[("path", "0.0")]).await;
    let id = toast(&h)["undo"].as_str().unwrap().to_string();
    let (s, _, _) = post_raw(
        &t.app,
        "/undo",
        &[("Host", "test")],
        &[("change", &id), ("board", "services")],
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_ne!(read(&t, "services.yaml"), SERVICES);
}

#[tokio::test]
async fn a_change_that_created_a_file_cannot_be_undone() {
    let t = test_app(&[], &[]);
    let id = t
        .store
        .save_raw(
            ConfigFile::Widgets,
            &Hash::absent(),
            WIDGETS.to_string(),
            "Added widget",
        )
        .await
        .unwrap()
        .expect("journalled");
    let c = t.store.change(&id).unwrap();
    assert_eq!(c.files.len(), 1);
    assert_eq!(c.files[0].backup, None);
    assert_eq!(c.files[0].after, Hash::of(WIDGETS.as_bytes()).to_string());
    let (s, _, body) = undo(&t, &id, "widgets").await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(
        body,
        "Can't undo: widgets.yaml didn't exist before this change. Use History to restore an earlier version."
    );
    assert_eq!(read(&t, "widgets.yaml"), WIDGETS);
}

#[tokio::test]
async fn other_pages_get_a_refresh() {
    let t = app();
    let (_, h, _) = post_with(&t, "/items/delete", S, &[("path", "0.0")]).await;
    let id = toast(&h)["undo"].as_str().unwrap().to_string();
    let (s, h, _) = undo(&t, &id, "").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h.get("HX-Refresh").unwrap(), "true");
    assert_eq!(read(&t, "services.yaml"), SERVICES);
}

#[tokio::test]
async fn every_delete_offers_undo_and_rerenders_its_board() {
    let t = app();
    // (uri, hash fields, form, board, toast, file, original bytes)
    type Case<'a> = (
        &'a str,
        Vec<(&'a str, &'a str)>,
        Vec<(&'a str, &'a str)>,
        &'a str,
        String,
        &'a str,
        &'a str,
    );
    let cases: Vec<Case> = vec![
        (
            "/items/delete",
            S.to_vec(),
            vec![("path", "0.1")],
            "services",
            format!("Deleted subgroup {}", q("Sub")),
            "services.yaml",
            SERVICES,
        ),
        (
            "/items/delete",
            S.to_vec(),
            vec![("path", "1")],
            "services",
            format!("Deleted group {}", q("Dev")),
            "services.yaml",
            SERVICES,
        ),
        (
            "/bookmarks/delete",
            B.to_vec(),
            vec![("path", "0.0")],
            "bookmarks",
            format!("Deleted bookmark {}", q("GitHub")),
            "bookmarks.yaml",
            BOOKMARKS,
        ),
        (
            "/bookmarks/delete",
            B.to_vec(),
            vec![("path", "1")],
            "bookmarks",
            format!("Deleted bookmark group {}", q("Other")),
            "bookmarks.yaml",
            BOOKMARKS,
        ),
        (
            "/widgets/delete",
            vec![("widgets.yaml", "hash_widgets")],
            vec![("index", "1")],
            "widgets",
            format!("Deleted widget {}", q("datetime")),
            "widgets.yaml",
            WIDGETS,
        ),
        (
            "/docker/delete",
            vec![("docker.yaml", "hash_docker")],
            vec![("name", "remote")],
            "docker",
            format!("Deleted docker connection {}", q("remote")),
            "docker.yaml",
            DOCKER,
        ),
        (
            "/tabs/delete",
            vec![("settings.yaml", "hash_settings")],
            vec![("board", "services"), ("name", "Work")],
            "services",
            format!("Deleted tab {}", q("Work")),
            "settings.yaml",
            SETTINGS,
        ),
        (
            "/tabs/delete",
            vec![("settings.yaml", "hash_settings")],
            vec![("board", "bookmarks"), ("name", "Home")],
            "bookmarks",
            format!("Deleted tab {}", q("Home")),
            "settings.yaml",
            SETTINGS,
        ),
    ];
    for (uri, files, form, board, msg, file, original) in cases {
        let (s, h, body) = post_with(&t, uri, &files, &form).await;
        assert_eq!(s, StatusCode::OK, "{uri}: {body}");
        let tt = toast(&h);
        assert_eq!(tt["msg"], msg, "{uri}");
        assert_eq!(tt["board"], board, "{uri}");
        let id = tt["undo"].as_str().expect("undo id").to_string();
        // The dialog promised this Undo.
        assert_eq!(
            homepage_admin::web::UNDO_NOTE,
            " You can undo it for a few seconds afterwards."
        );
        let (s, _, body) = undo(&t, &id, board).await;
        assert_eq!(s, StatusCode::OK, "{uri}: {body}");
        assert!(body.contains("id=\"board\""), "{uri}");
        assert_eq!(read(&t, file), original, "{uri}");
    }
}

#[tokio::test]
async fn delete_without_a_journal_entry_has_a_plain_toast() {
    let t = app();
    // A directory where the journal should be: it can't be written.
    std::fs::create_dir_all(t.store.config().backup_dir.join("changes.jsonl")).unwrap();
    let (s, h, _) = post_with(&t, "/items/delete", S, &[("path", "0.0")]).await;
    assert_eq!(s, StatusCode::OK);
    let tt = toast(&h);
    assert_eq!(tt["msg"], format!("Deleted service {}", q("Plex")));
    assert!(tt.get("undo").is_none());
    assert_ne!(
        read(&t, "services.yaml"),
        SERVICES,
        "the delete still happened"
    );
}

#[tokio::test]
async fn old_journal_lines_still_read() {
    let t = app();
    let dir = t.store.config().backup_dir.clone();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("changes.jsonl"),
        "{\"id\":\"20260101T000000.000Z\",\"at\":\"2026-01-01T00:00:00Z\",\"summary\":\"Old\",\"files\":[{\"file\":\"services.yaml\",\"backup\":\"20260101T000000.000Z\",\"after\":\"abc\"}]}\n",
    )
    .unwrap();
    let c = t.store.change("20260101T000000.000Z").expect("readable");
    assert_eq!(c.files[0].backup.as_deref(), Some("20260101T000000.000Z"));
}

#[tokio::test]
async fn undoing_a_tab_delete_activates_that_tab() {
    let t = app();
    let (s, h, _) = post_with(
        &t,
        "/tabs/delete",
        &[("settings.yaml", "hash_settings")],
        &[("board", "services"), ("name", "Work")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let id = toast(&h)["undo"].as_str().unwrap().to_string();
    let (s, h, _) = undo(&t, &id, "services").await;
    assert_eq!(s, StatusCode::OK);
    let raw = h.get("HX-Trigger").unwrap().to_str().unwrap();
    let v: serde_json::Value = serde_json::from_str(raw).unwrap();
    assert_eq!(v["activeTab"], "Work", "{raw}");
    // Any other undo leaves the tab alone.
    let (_, h, _) = post_with(&t, "/items/delete", S, &[("path", "0.0")]).await;
    let id = toast(&h)["undo"].as_str().unwrap().to_string();
    let (_, h, _) = undo(&t, &id, "services").await;
    let v: serde_json::Value =
        serde_json::from_str(h.get("HX-Trigger").unwrap().to_str().unwrap()).unwrap();
    assert!(v.get("activeTab").is_none());
}

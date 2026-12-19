mod common;
use axum::http::StatusCode;
use common::browser::browser_form;
use common::*;
use homepage_admin::config::AppConfig;
use homepage_admin::store::{ConfigFile, Hash, Store};
use homepage_admin::yaml::parse;
use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use tempfile::TempDir;

// ---- store level ----------------------------------------------------------------------

fn store(keep: usize) -> (TempDir, Store) {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("config");
    std::fs::create_dir_all(&dir).unwrap();
    let m: HashMap<String, String> = [
        ("CONFIG_DIR".to_string(), dir.to_str().unwrap().to_string()),
        (
            "BACKUP_DIR".to_string(),
            tmp.path().join("backups").to_str().unwrap().to_string(),
        ),
        ("BACKUP_KEEP".to_string(), keep.to_string()),
        ("ALLOWED_HOSTS".to_string(), "test".to_string()),
    ]
    .into();
    (tmp, Store::new(AppConfig::from_env_map(&m).unwrap()))
}

fn journal_path(s: &Store) -> PathBuf {
    s.config().backup_dir.join("changes.jsonl")
}

fn write(s: &Store, f: ConfigFile, text: &str) {
    std::fs::write(s.config().config_dir.join(f.file_name()), text).unwrap();
}

fn cur(s: &Store, f: ConfigFile) -> Hash {
    s.load_raw(f).unwrap().1
}

#[tokio::test]
async fn save_appends_one_entry() {
    let (_t, s) = store(5);
    let f = ConfigFile::Services;
    write(&s, f, "a: 1\n");
    let id = s
        .save_raw(f, &cur(&s, f), "a: 2\n".into(), "Edited thing")
        .await
        .unwrap()
        .expect("a change id");
    let all = s.changes();
    assert_eq!(all.len(), 1);
    let c = &all[0];
    assert_eq!(c.id, id);
    assert_eq!(c.summary, "Edited thing");
    assert!(c.at.ends_with('Z') && c.at.contains('T'), "{}", c.at);
    assert_eq!(c.files.len(), 1);
    assert_eq!(c.files[0].file, ConfigFile::Services);
    assert_eq!(c.files[0].after, Hash::of(b"a: 2\n").to_string());
    let b = c.files[0].backup.as_deref().unwrap();
    assert_eq!(
        s.read_backup(f, b).unwrap().as_deref(),
        Some("a: 1\n"),
        "the backup is the file as it was before"
    );
    assert_eq!(s.change(&id), Some(c.clone()));
    assert_eq!(s.change_for_backup(f, b), Some(c.clone()));
    assert_eq!(s.change("nope"), None);
    // On disk: one JSON line naming the file by its file name, mode 0600.
    let text = std::fs::read_to_string(journal_path(&s)).unwrap();
    assert_eq!(text.lines().count(), 1);
    assert!(text.contains("\"services.yaml\""), "{text}");
    let mode = std::fs::metadata(journal_path(&s))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[tokio::test]
async fn changes_are_newest_first_with_unique_ids() {
    let (_t, s) = store(10);
    let f = ConfigFile::Services;
    write(&s, f, "v: 0\n");
    for i in 1..=4 {
        s.save_raw(f, &cur(&s, f), format!("v: {i}\n"), &format!("Change {i}"))
            .await
            .unwrap();
    }
    let all = s.changes();
    let sums: Vec<&str> = all.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(sums, ["Change 4", "Change 3", "Change 2", "Change 1"]);
    let mut ids: Vec<&str> = all.iter().map(|c| c.id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4);
}

#[tokio::test]
async fn pair_save_is_one_entry_with_two_files() {
    let (_t, s) = store(5);
    write(&s, ConfigFile::Services, "- A: []\n");
    write(&s, ConfigFile::Settings, "title: x\n");
    let va = parse("- B: []\n").unwrap();
    let vb = parse("title: y\n").unwrap();
    let id = s
        .save_yaml_pair(
            (ConfigFile::Services, &cur(&s, ConfigFile::Services), &va),
            (ConfigFile::Settings, &cur(&s, ConfigFile::Settings), &vb),
            "Pair",
        )
        .await
        .unwrap()
        .unwrap();
    let all = s.changes();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, id);
    let files: Vec<ConfigFile> = all[0].files.iter().map(|f| f.file).collect();
    assert_eq!(files, [ConfigFile::Services, ConfigFile::Settings]);
    assert_eq!(
        all[0].files[1].after,
        cur(&s, ConfigFile::Settings).to_string()
    );
}

#[tokio::test]
async fn pair_save_with_one_unchanged_file_records_only_the_other() {
    let (_t, s) = store(5);
    write(&s, ConfigFile::Services, "- A: []\n");
    write(&s, ConfigFile::Settings, "title: x\n");
    let va = parse("- A: []\n").unwrap();
    let vb = parse("title: y\n").unwrap();
    s.save_yaml_pair(
        (ConfigFile::Services, &cur(&s, ConfigFile::Services), &va),
        (ConfigFile::Settings, &cur(&s, ConfigFile::Settings), &vb),
        "Pair",
    )
    .await
    .unwrap()
    .unwrap();
    let files: Vec<ConfigFile> = s.changes()[0].files.iter().map(|f| f.file).collect();
    assert_eq!(files, [ConfigFile::Settings]);
}

#[tokio::test]
async fn no_op_saves_append_nothing() {
    let (_t, s) = store(5);
    let f = ConfigFile::Services;
    write(&s, f, "a: 1\n");
    let r = s
        .save_raw(f, &cur(&s, f), "a: 1\n".into(), "Nothing")
        .await
        .unwrap();
    assert_eq!(r, None);
    let v = parse("a: 1\n").unwrap();
    assert_eq!(
        s.save_yaml(f, &cur(&s, f), &v, "Nothing").await.unwrap(),
        None
    );
    write(&s, ConfigFile::Settings, "t: 1\n");
    let vs = parse("t: 1\n").unwrap();
    let r = s
        .save_yaml_pair(
            (f, &cur(&s, f), &v),
            (ConfigFile::Settings, &cur(&s, ConfigFile::Settings), &vs),
            "Nothing",
        )
        .await
        .unwrap();
    assert_eq!(r, None);
    assert!(s.changes().is_empty());
    assert!(!journal_path(&s).exists());
}

#[tokio::test]
async fn pruned_backups_drop_their_entries() {
    let (_t, s) = store(2);
    let f = ConfigFile::Services;
    write(&s, f, "v: 0\n");
    for i in 1..=5 {
        s.save_raw(f, &cur(&s, f), format!("v: {i}\n"), &format!("Change {i}"))
            .await
            .unwrap();
    }
    // Two timestamped backups are kept, so only the last two changes can be gone back to.
    let sums: Vec<String> = s.changes().into_iter().map(|c| c.summary).collect();
    assert_eq!(sums, ["Change 5", "Change 4"]);
    let text = std::fs::read_to_string(journal_path(&s)).unwrap();
    assert!(text.lines().count() <= 3, "{text}");
    assert!(!text.contains("Change 1"), "{text}");
}

#[tokio::test]
async fn corrupt_lines_are_skipped() {
    let (_t, s) = store(5);
    let f = ConfigFile::Services;
    write(&s, f, "v: 0\n");
    s.save_raw(f, &cur(&s, f), "v: 1\n".into(), "First")
        .await
        .unwrap();
    let p = journal_path(&s);
    let mut text = std::fs::read_to_string(&p).unwrap();
    text.push_str("{not json\n\n{\"id\":\"x\"}\n");
    std::fs::write(&p, text).unwrap();
    let sums: Vec<String> = s.changes().into_iter().map(|c| c.summary).collect();
    assert_eq!(sums, ["First"]);
    s.save_raw(f, &cur(&s, f), "v: 2\n".into(), "Second")
        .await
        .unwrap()
        .unwrap();
    let sums: Vec<String> = s.changes().into_iter().map(|c| c.summary).collect();
    assert_eq!(sums, ["Second", "First"]);
    let mode = std::fs::metadata(&p).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "a rewritten journal stays private");
}

#[tokio::test]
async fn unwritable_journal_still_saves() {
    let (_t, s) = store(5);
    let f = ConfigFile::Services;
    write(&s, f, "v: 0\n");
    // A directory where the journal should be: neither readable nor writable as a
    // file, even for root (a read-only file would not stop root).
    std::fs::create_dir_all(journal_path(&s)).unwrap();
    let r = s
        .save_raw(f, &cur(&s, f), "v: 1\n".into(), "Edited")
        .await
        .unwrap();
    assert_eq!(r, None, "no entry, so no id");
    assert_eq!(s.load_raw(f).unwrap().0, "v: 1\n");
    assert!(s.changes().is_empty());
    assert_eq!(
        s.list_backups(f).unwrap().len(),
        2,
        "original plus one backup"
    );
}

#[tokio::test]
async fn missing_journal_reads_as_empty() {
    let (_t, s) = store(5);
    assert!(s.changes().is_empty());
}

#[tokio::test]
async fn names_with_quotes_and_unicode_round_trip() {
    let (_t, s) = store(5);
    let f = ConfigFile::Services;
    write(&s, f, "v: 0\n");
    let summary = "Deleted service \u{201c}Pl\"ex \\ \u{1f3ac} caf\u{e9}\u{201d} from \u{201c}M\u{201d}\nline";
    s.save_raw(f, &cur(&s, f), "v: 1\n".into(), summary)
        .await
        .unwrap();
    assert_eq!(s.changes()[0].summary, summary);
    assert_eq!(
        std::fs::read_to_string(journal_path(&s))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

// ---- handler summaries ------------------------------------------------------------------

fn q(s: &str) -> String {
    format!("\u{201c}{s}\u{201d}")
}

fn latest(t: &TestApp) -> String {
    t.store
        .changes()
        .first()
        .map(|c| c.summary.clone())
        .unwrap_or_default()
}

fn user(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/user")
            .join(name),
    )
    .unwrap()
}

const SERVICES: &str = "- Media:\n    - Plex:\n        href: http://plex/\n        widget:\n          type: plex\n          key: s3cr3t-plex-key\n    - Sub:\n        - Inner:\n            href: http://inner/\n- Dev:\n    - Git:\n        href: http://git/\n";
const BOOKMARKS: &str = "- Code:\n    - GitHub:\n        - href: https://github.com/\n- Other:\n    - Docs:\n        - href: https://docs/\n";
const SETTINGS: &str = "title: T\nlayout:\n  Media:\n    tab: Home\n  Dev:\n    tab: Work\n";
const WIDGETS: &str =
    "- search:\n    provider: google\n- datetime:\n    format:\n      timeStyle: short\n";
const DOCKER: &str =
    "local:\n  socket: /var/run/docker.sock\nremote:\n  host: 10.0.0.9\n  port: 2375\n";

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

async fn post_s(t: &TestApp, uri: &str, form: &[(&str, &str)]) {
    let hs = hash(t, "services.yaml");
    let ht = hash(t, "settings.yaml");
    let mut f = form.to_vec();
    f.push(("hash_services", &hs));
    f.push(("hash_settings", &ht));
    let (s, _, b) = post(&t.app, uri, &f).await;
    assert_eq!(s, StatusCode::OK, "{uri}: {b}");
}

async fn post_b(t: &TestApp, uri: &str, form: &[(&str, &str)]) {
    let hb = hash(t, "bookmarks.yaml");
    let ht = hash(t, "settings.yaml");
    let mut f = form.to_vec();
    f.push(("hash_bookmarks", &hb));
    f.push(("hash_settings", &ht));
    let (s, _, b) = post(&t.app, uri, &f).await;
    assert_eq!(s, StatusCode::OK, "{uri}: {b}");
}

async fn post_one(t: &TestApp, uri: &str, file: &str, field: &str, form: &[(&str, &str)]) {
    let h = hash(t, file);
    let mut f = form.to_vec();
    f.push((field, &h));
    let (s, _, b) = post(&t.app, uri, &f).await;
    assert_eq!(s, StatusCode::OK, "{uri}: {b}");
}

/// Load a panel and post its form back, with `edit` applied.
async fn panel_save(t: &TestApp, panel: &str, save: &str, edit: &[(&str, &str)]) {
    let (s, _, html) = get(&t.app, panel).await;
    assert_eq!(s, StatusCode::OK, "{panel}");
    let mut form = browser_form(&html);
    for (k, v) in edit {
        let e = form
            .iter_mut()
            .find(|(n, _)| n == k)
            .unwrap_or_else(|| panic!("no field {k} in {panel}"));
        e.1 = v.to_string();
    }
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, b) = post(&t.app, save, &pairs).await;
    assert_eq!(s, StatusCode::OK, "{save}: {b}");
}

#[tokio::test]
async fn service_board_summaries() {
    let t = app();
    post_s(&t, "/services/new", &[("parent", "0"), ("name", "Jelly")]).await;
    assert_eq!(
        latest(&t),
        format!("Added service {} to {}", q("Jelly"), q("Media"))
    );
    post_s(&t, "/groups/new", &[("parent", ""), ("name", "Games")]).await;
    assert_eq!(latest(&t), format!("Added group {}", q("Games")));
    post_s(&t, "/groups/new", &[("parent", "0"), ("name", "Nested")]).await;
    assert_eq!(
        latest(&t),
        format!("Added subgroup {} to {}", q("Nested"), q("Media"))
    );
    post_s(&t, "/services/duplicate", &[("path", "0.0")]).await;
    assert_eq!(latest(&t), format!("Duplicated service {}", q("Plex")));
    // Media: Plex, Plex (copy), Sub, Jelly, Nested. Move Plex to Dev.
    post_s(
        &t,
        "/services/move",
        &[("from", "0.0"), ("to_parent", "1"), ("to_index", "0")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!("Moved service {} to {}", q("Plex"), q("Dev"))
    );
    post_s(
        &t,
        "/groups/reorder",
        &[("order", "Dev"), ("order", "Media"), ("order", "Games")],
    )
    .await;
    assert_eq!(latest(&t), "Reordered groups");
    post_s(&t, "/groups/tab", &[("path", "2"), ("tab", "Home")]).await;
    assert_eq!(
        latest(&t),
        format!("Moved group {} to tab {}", q("Games"), q("Home"))
    );
    post_s(&t, "/groups/tab", &[("path", "2"), ("tab", "")]).await;
    assert_eq!(
        latest(&t),
        format!("Removed group {} from tab {}", q("Games"), q("Home"))
    );
}

#[tokio::test]
async fn service_delete_summaries() {
    let t = app();
    post_s(&t, "/items/delete", &[("path", "0.0")]).await;
    assert_eq!(
        latest(&t),
        format!("Deleted service {} from {}", q("Plex"), q("Media"))
    );
    post_s(&t, "/items/delete", &[("path", "0.0")]).await;
    assert_eq!(
        latest(&t),
        format!("Deleted subgroup {} from {}", q("Sub"), q("Media"))
    );
    post_s(&t, "/items/delete", &[("path", "1")]).await;
    assert_eq!(latest(&t), format!("Deleted group {}", q("Dev")));
    // The group delete also changed the layout: one change, two files.
    let files: Vec<ConfigFile> = t.store.changes()[0].files.iter().map(|f| f.file).collect();
    assert_eq!(files, [ConfigFile::Services, ConfigFile::Settings]);
}

#[tokio::test]
async fn service_panel_summaries() {
    let t = app();
    panel_save(
        &t,
        "/services/edit?path=0.0",
        "/services/save",
        &[("href", "http://plex2/")],
    )
    .await;
    assert_eq!(latest(&t), format!("Edited service {}", q("Plex")));
    panel_save(
        &t,
        "/services/edit?path=0.0",
        "/services/save",
        &[("name", "Plex 2")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!(
            "Edited service {} (renamed from {})",
            q("Plex 2"),
            q("Plex")
        )
    );
    panel_save(
        &t,
        "/groups/settings?path=0",
        "/groups/settings",
        &[("columns", "3")],
    )
    .await;
    assert_eq!(latest(&t), format!("Edited group {}", q("Media")));
    panel_save(
        &t,
        "/groups/settings?path=0",
        "/groups/settings",
        &[("name", "Films")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!("Renamed group {} to {}", q("Media"), q("Films"))
    );
}

#[tokio::test]
async fn bookmark_summaries() {
    let t = app();
    post_b(&t, "/bookmarks/new", &[("parent", "0"), ("name", "GitLab")]).await;
    assert_eq!(
        latest(&t),
        format!("Added bookmark {} to {}", q("GitLab"), q("Code"))
    );
    post_b(
        &t,
        "/bookmarks/groups/new",
        &[("parent", ""), ("name", "News")],
    )
    .await;
    assert_eq!(latest(&t), format!("Added bookmark group {}", q("News")));
    post_b(&t, "/bookmarks/duplicate", &[("path", "0.0")]).await;
    assert_eq!(latest(&t), format!("Duplicated bookmark {}", q("GitHub")));
    post_b(
        &t,
        "/bookmarks/move",
        &[("from", "0.0"), ("to_parent", "1"), ("to_index", "0")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!("Moved bookmark {} to {}", q("GitHub"), q("Other"))
    );
    post_b(
        &t,
        "/bookmarks/groups/reorder",
        &[("order", "Other"), ("order", "Code"), ("order", "News")],
    )
    .await;
    assert_eq!(latest(&t), "Reordered bookmark groups");
    // Other: GitHub, Docs. Delete Docs.
    post_b(&t, "/bookmarks/delete", &[("path", "0.1")]).await;
    assert_eq!(
        latest(&t),
        format!("Deleted bookmark {} from {}", q("Docs"), q("Other"))
    );
    post_b(&t, "/bookmarks/delete", &[("path", "2")]).await;
    assert_eq!(latest(&t), format!("Deleted bookmark group {}", q("News")));
    post_b(
        &t,
        "/bookmarks/groups/tab",
        &[("path", "0"), ("tab", "Home")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!("Moved bookmark group {} to tab {}", q("Other"), q("Home"))
    );
    post_b(&t, "/bookmarks/groups/tab", &[("path", "0"), ("tab", "")]).await;
    assert_eq!(
        latest(&t),
        format!(
            "Removed bookmark group {} from tab {}",
            q("Other"),
            q("Home")
        )
    );
    panel_save(
        &t,
        "/bookmarks/edit?path=0.0",
        "/bookmarks/edit",
        &[("href", "https://github.com/x")],
    )
    .await;
    assert_eq!(latest(&t), format!("Edited bookmark {}", q("GitHub")));
    panel_save(
        &t,
        "/bookmarks/edit?path=0.0",
        "/bookmarks/edit",
        &[("name", "Hub")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!(
            "Edited bookmark {} (renamed from {})",
            q("Hub"),
            q("GitHub")
        )
    );
    panel_save(
        &t,
        "/bookmarks/groups/edit?path=0",
        "/bookmarks/groups/edit",
        &[("name", "Elsewhere")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!(
            "Renamed bookmark group {} to {}",
            q("Other"),
            q("Elsewhere")
        )
    );
    panel_save(
        &t,
        "/bookmarks/groups/edit?path=0",
        "/bookmarks/groups/edit",
        &[("tab", "Home")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!("Edited bookmark group {}", q("Elsewhere"))
    );
}

#[tokio::test]
async fn tab_summaries() {
    let t = app();
    let tab = |uri: &'static str, f: Vec<(&'static str, &'static str)>| {
        let t = &t;
        async move { post_one(t, uri, "settings.yaml", "hash_settings", &f).await }
    };
    tab(
        "/tabs/new",
        vec![("board", "services"), ("name", "Play"), ("groups", "Dev")],
    )
    .await;
    assert_eq!(latest(&t), format!("Created tab {}", q("Play")));
    tab(
        "/tabs/rename",
        vec![("board", "services"), ("from", "Play"), ("to", "Fun")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!("Renamed tab {} to {}", q("Play"), q("Fun"))
    );
    tab(
        "/tabs/reorder",
        vec![("board", "services"), ("order", "Fun"), ("order", "Home")],
    )
    .await;
    assert_eq!(latest(&t), "Reordered tabs");
    tab("/tabs/delete", vec![("board", "services"), ("name", "Fun")]).await;
    assert_eq!(latest(&t), format!("Deleted tab {}", q("Fun")));
}

#[tokio::test]
async fn widget_summaries() {
    let t = app();
    let w = "widgets.yaml";
    let f = "hash_widgets";
    post_one(&t, "/widgets/new", w, f, &[("kind", "greeting")]).await;
    assert_eq!(latest(&t), format!("Added widget {}", q("greeting")));
    post_one(&t, "/widgets/duplicate", w, f, &[("index", "0")]).await;
    assert_eq!(latest(&t), format!("Duplicated widget {}", q("search")));
    post_one(
        &t,
        "/widgets/move",
        w,
        f,
        &[("from", "0"), ("to_index", "2")],
    )
    .await;
    assert_eq!(latest(&t), format!("Moved widget {}", q("search")));
    panel_save(&t, "/widgets/edit?index=0", "/widgets/edit", &[]).await;
    // An unedited save is not a change.
    assert_eq!(latest(&t), format!("Moved widget {}", q("search")));
    panel_save(
        &t,
        "/widgets/edit?index=0",
        "/widgets/edit",
        &[("kind", "openmeteo")],
    )
    .await;
    assert_eq!(latest(&t), format!("Edited widget {}", q("openmeteo")));
    post_one(&t, "/widgets/delete", w, f, &[("index", "1")]).await;
    assert_eq!(latest(&t), format!("Deleted widget {}", q("datetime")));
}

#[tokio::test]
async fn docker_summaries() {
    let t = app();
    let d = "docker.yaml";
    let f = "hash_docker";
    post_one(&t, "/docker/new", d, f, &[("name", "nas")]).await;
    assert_eq!(latest(&t), format!("Added docker connection {}", q("nas")));
    panel_save(
        &t,
        "/docker/edit?name=remote",
        "/docker/edit",
        &[("port", "2376")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!("Edited docker connection {}", q("remote"))
    );
    panel_save(
        &t,
        "/docker/edit?name=remote",
        "/docker/edit",
        &[("name", "far")],
    )
    .await;
    assert_eq!(
        latest(&t),
        format!(
            "Edited docker connection {} (renamed from {})",
            q("far"),
            q("remote")
        )
    );
    post_one(&t, "/docker/delete", d, f, &[("name", "far")]).await;
    assert_eq!(
        latest(&t),
        format!("Deleted docker connection {}", q("far"))
    );
}

#[tokio::test]
async fn settings_files_and_restore_summaries() {
    let t = app();
    // Settings
    let (_, _, html) = get(&t.app, "/settings").await;
    let mut form = browser_form(&html);
    form.iter_mut().find(|(k, _)| k == "title").unwrap().1 = "New title".into();
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let (s, _, _) = post(&t.app, "/settings", &pairs).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(latest(&t), "Edited settings");
    // Files
    let h = hash(&t, "docker.yaml");
    let (s, _, _) = post(
        &t.app,
        "/files/docker.yaml",
        &[("hash", &h), ("content", "local:\n  socket: /x.sock\n")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(latest(&t), "Edited docker.yaml in Files");
    // Restore to before a journalled change.
    post_s(&t, "/items/delete", &[("path", "0.0")]).await;
    let del = t.store.changes()[0].clone();
    let backup = del.files[0].backup.clone().unwrap();
    let h = hash(&t, "services.yaml");
    let (s, _, _) = post(
        &t.app,
        &format!("/history/services.yaml/{backup}/restore"),
        &[("hash", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        latest(&t),
        format!("Restored services.yaml to before: {}", del.summary)
    );
    assert_eq!(read(&t, "services.yaml"), SERVICES);
    // Restore the original backup.
    let h = hash(&t, "docker.yaml");
    let (s, _, _) = post(
        &t.app,
        "/history/docker.yaml/original/restore",
        &[("hash", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(latest(&t), "Restored docker.yaml to the original");
}

#[tokio::test]
async fn restore_of_unjournalled_backup_names_its_date() {
    let t = app();
    let h = hash(&t, "widgets.yaml");
    let (s, _, _) = post(
        &t.app,
        "/files/widgets.yaml",
        &[("hash", &h), ("content", "- search:\n    provider: bing\n")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Lose the journal: the backup is now older than the journal.
    std::fs::remove_file(t.store.config().backup_dir.join("changes.jsonl")).unwrap();
    let id = t
        .store
        .list_backups(ConfigFile::Widgets)
        .unwrap()
        .into_iter()
        .find(|b| !b.original)
        .unwrap()
        .id;
    let h = hash(&t, "widgets.yaml");
    let (s, _, _) = post(
        &t.app,
        &format!("/history/widgets.yaml/{id}/restore"),
        &[("hash", &h)],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // e.g. 20261218T143946.354Z -> 2026-12-18 14:39 UTC
    let want = format!(
        "Restored widgets.yaml to {}-{}-{} {}:{} UTC",
        &id[0..4],
        &id[4..6],
        &id[6..8],
        &id[9..11],
        &id[11..13]
    );
    assert_eq!(latest(&t), want);
}

#[tokio::test]
async fn no_field_values_in_the_journal() {
    let t = test_app(
        &[
            ("services.yaml", &user("services.yaml")),
            ("settings.yaml", &user("settings.yaml")),
            ("bookmarks.yaml", &user("bookmarks.yaml")),
            ("widgets.yaml", &user("widgets.yaml")),
        ],
        &[],
    );
    // Edit a service holding an API key, then delete it; edit settings and a file.
    panel_save(
        &t,
        "/services/edit?path=0.0",
        "/services/save",
        &[("description", "changed")],
    )
    .await;
    post_s(&t, "/items/delete", &[("path", "0.0")]).await;
    let (_, _, html) = get(&t.app, "/settings").await;
    let mut form = browser_form(&html);
    form.iter_mut().find(|(k, _)| k == "title").unwrap().1 = "Other".into();
    let pairs: Vec<(&str, &str)> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    post(&t.app, "/settings", &pairs).await;
    let h = hash(&t, "services.yaml");
    let content = read(&t, "services.yaml").replace("deadbeef", "deadbeef2");
    post(
        &t.app,
        "/files/services.yaml",
        &[("hash", &h), ("content", &content)],
    )
    .await;
    assert!(t.store.changes().len() >= 4);
    let text = std::fs::read_to_string(t.store.config().backup_dir.join("changes.jsonl")).unwrap();
    for secret in [
        "abc123secret",
        "deadbeef",
        "s3cr3t-token",
        "0123456789abcdef",
        "changed",
        "Other",
        "192.168",
        "http",
    ] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[tokio::test]
async fn created_file_is_recorded_and_survives_a_rewrite() {
    let (_t, s) = store(1);
    let w = ConfigFile::Widgets;
    let created = s
        .save_raw(w, &Hash::absent(), "- search: {}\n".into(), "Added widget")
        .await
        .unwrap()
        .expect("journalled");
    let c = s.change(&created).unwrap();
    assert_eq!(c.files[0].backup, None, "nothing to back up");
    assert_eq!(c.files[0].after, Hash::of(b"- search: {}\n").to_string());
    // With one backup kept, the third save prunes the first one's backup and
    // rewrites the journal; the created-file entry stays.
    let f = ConfigFile::Services;
    write(&s, f, "a: 1\n");
    for v in ["a: 2\n", "a: 3\n", "a: 4\n"] {
        s.save_raw(f, &cur(&s, f), v.into(), "Edit").await.unwrap();
    }
    assert!(s.change(&created).is_some());
    let text = std::fs::read_to_string(journal_path(&s)).unwrap();
    assert!(!text.contains("\"backup\":null"), "{text}");
}

#[tokio::test]
async fn first_journalled_change_that_only_created_a_file_makes_a_private_backup_dir() {
    let (t, s) = store(5);
    let f = ConfigFile::Services;
    // The file does not exist yet: the save creates it and makes no backup.
    let _t = t;
    s.save_raw(f, &cur(&s, f), "v: 1\n".into(), "Created")
        .await
        .unwrap();
    let dir = s.config().backup_dir.clone();
    assert!(journal_path(&s).exists(), "journalled");
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

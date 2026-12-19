mod common;
use axum::http::StatusCode;
use common::*;
use homepage_admin::store::{ConfigFile, Hash};

const V1: &str = "- Media:\n    - Old Name:\n        href: http://a.local\n";
const V2: &str = "- Media:\n    - Mid Name:\n        href: http://a.local\n";
const V3: &str =
    "- Media:\n    - New Name:\n        href: http://a.local\n        description: s3cr3t\n";

/// Starts with V1 on disk, saves V2 then V3: backups are `original`, plus two timestamped ones.
async fn app_with_history() -> TestApp {
    let t = test_app(&[("services.yaml", V1)], &[]);
    let f = ConfigFile::Services;
    let (_, h) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(f, &h, V2.to_string(), "Two")
        .await
        .unwrap();
    let (_, h2) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(f, &h2, V3.to_string(), "Three")
        .await
        .unwrap();
    t
}

fn ids(t: &TestApp) -> Vec<String> {
    t.store
        .list_backups(ConfigFile::Services)
        .unwrap()
        .into_iter()
        .map(|b| b.id)
        .collect()
}

#[tokio::test]
async fn lists_backups_newest_first() {
    let t = app_with_history().await;
    let (st, _, body) = get(&t.app, "/history/services.yaml").await;
    assert_eq!(st, StatusCode::OK);
    let mut last = 0;
    for id in ids(&t) {
        let pos = body
            .find(&format!("/history/services.yaml/{id}\""))
            .expect("id listed");
        assert!(pos >= last, "order differs from list_backups");
        last = pos;
    }
    assert!(body.contains("Before homepage-admin"));

    let (st, _, index) = get(&t.app, "/history").await;
    assert_eq!(st, StatusCode::OK);
    assert!(index.contains("/history/services.yaml"));
    assert!(index.contains("/history/custom.css"));
}

#[tokio::test]
async fn history_page_hides_content_until_reveal() {
    let t = app_with_history().await;
    let id = ids(&t)[0].clone();
    let (st, _, body) = get(&t.app, &format!("/history/services.yaml/{id}")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(!body.contains("s3cr3t"));
    assert!(!body.contains("Mid Name"));
    assert!(body.contains("Show secrets"));
    assert!(body.contains(&format!("hx-get=\"/history/services.yaml/{id}/diff\"")));
    // the current file holds s3cr3t; the page must not leak it either
    assert!(body.contains("hx-post=\"/history/services.yaml/") && body.contains("/restore\""));
}

#[tokio::test]
async fn diff_shows_changes() {
    let t = app_with_history().await;
    // newest backup holds V2; the current file is V3
    let id = ids(&t)[0].clone();
    let (st, _, body) = get(&t.app, &format!("/history/services.yaml/{id}/diff")).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        body.contains("class=\"del\"") && body.contains("Mid Name"),
        "{body}"
    );
    assert!(
        body.contains("class=\"add\"") && body.contains("New Name"),
        "{body}"
    );
    assert!(body.contains("s3cr3t"));
}

#[tokio::test]
async fn diff_escapes_file_content() {
    let t = test_app(
        &[(
            "services.yaml",
            "- A:\n    - '<script>x</script>':\n        href: http://a\n",
        )],
        &[],
    );
    let f = ConfigFile::Services;
    let (_, h) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(f, &h, V1.to_string(), "One")
        .await
        .unwrap();
    let id = ids(&t)[0].clone();
    let (_, _, body) = get(&t.app, &format!("/history/services.yaml/{id}/diff")).await;
    assert!(!body.contains("<script>"));
    assert!(body.contains("&lt;script&gt;"));
}

#[tokio::test]
async fn restore_replaces_file_and_backs_up() {
    let t = app_with_history().await;
    let id = ids(&t)[0].clone();
    let backup = t
        .store
        .read_backup(ConfigFile::Services, &id)
        .unwrap()
        .unwrap();
    let before = ids(&t).len();
    let h = hash(&t, "services.yaml");
    let (st, headers, _) = post(
        &t.app,
        &format!("/history/services.yaml/{id}/restore"),
        &[("hash", &h)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        headers.get("HX-Redirect").unwrap(),
        "/history/services.yaml"
    );
    assert_eq!(read(&t, "services.yaml"), backup);
    assert_eq!(ids(&t).len(), before + 1);
}

#[tokio::test]
async fn restore_with_stale_hash_is_409() {
    let t = app_with_history().await;
    let id = ids(&t)[0].clone();
    let before = read(&t, "services.yaml");
    let (st, _, _) = post(
        &t.app,
        &format!("/history/services.yaml/{id}/restore"),
        &[("hash", "deadbeef")],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(read(&t, "services.yaml"), before);
}

#[tokio::test]
async fn unknown_file_or_traversal_is_404() {
    let t = app_with_history().await;
    for uri in [
        "/history/passwd",
        "/history/services.yaml/..%2Fservices.yaml",
        "/history/services.yaml/nope",
    ] {
        let (st, _, _) = get(&t.app, uri).await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{uri}");
    }
    let (st, _, _) = get(&t.app, "/history/services.yaml/..%2Fservices.yaml/diff").await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _, _) = post(
        &t.app,
        "/history/services.yaml/nope/restore",
        &[("hash", "x")],
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

fn put_backup(t: &TestApp, file: &str, id: &str, bytes: &[u8]) {
    let dir = t.dir.path().join("backups").join(file);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{id}.bak")), bytes).unwrap();
}

#[tokio::test]
async fn restore_original_brings_back_the_first_version() {
    let t = app_with_history().await;
    let before = ids(&t).len();
    let (st, headers, _) = post(
        &t.app,
        "/history/services.yaml/original/restore",
        &[("hash", &hash(&t, "services.yaml"))],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        headers.get("HX-Redirect").unwrap(),
        "/history/services.yaml"
    );
    assert_eq!(read(&t, "services.yaml"), V1);
    assert_eq!(
        ids(&t).len(),
        before + 1,
        "restoring backs up what it replaced"
    );
}

#[tokio::test]
async fn restore_when_the_live_file_is_absent() {
    let t = test_app(&[], &[]);
    put_backup(&t, "services.yaml", "original", V1.as_bytes());
    let absent = Hash::absent().to_string();
    assert_eq!(hash(&t, "services.yaml"), absent);
    let (st, _, _) = post(
        &t.app,
        "/history/services.yaml/original/restore",
        &[("hash", &absent)],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(read(&t, "services.yaml"), V1);
}

#[tokio::test]
async fn restoring_invalid_yaml_or_non_utf8_is_422_and_changes_nothing() {
    let t = app_with_history().await;
    put_backup(&t, "services.yaml", "20200101T000000.000Z", b"- [\n");
    put_backup(&t, "services.yaml", "20200101T000001.000Z", b"a: \xff\n");
    let before = read(&t, "services.yaml");
    let count = ids(&t).len();
    for id in ["20200101T000000.000Z", "20200101T000001.000Z"] {
        let (st, _, _) = post(
            &t.app,
            &format!("/history/services.yaml/{id}/restore"),
            &[("hash", &hash(&t, "services.yaml"))],
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{id}");
        assert_eq!(read(&t, "services.yaml"), before, "{id}");
    }
    assert_eq!(ids(&t).len(), count, "no backup for a refused restore");
}

#[tokio::test]
async fn revealing_pages_are_not_cacheable() {
    let t = app_with_history().await;
    let id = ids(&t)[0].clone();
    for uri in [
        format!("/history/services.yaml/{id}"),
        format!("/history/services.yaml/{id}/diff"),
    ] {
        let (st, headers, _) = get(&t.app, &uri).await;
        assert_eq!(st, StatusCode::OK, "{uri}");
        assert_eq!(headers["cache-control"], "no-store", "{uri}");
    }
}

#[tokio::test]
async fn file_page_shows_summaries_times_and_restore_buttons() {
    let t = app_with_history().await;
    // A backup older than the journal has no summary.
    put_backup(&t, "services.yaml", "20200101T000000.000Z", V1.as_bytes());
    let (st, _, body) = get(&t.app, "/history/services.yaml").await;
    assert_eq!(st, StatusCode::OK);
    let all = ids(&t);
    // Newest first: Three, Two, the pre-journal backup, original.
    assert_eq!(all.len(), 4);
    assert_eq!(all[2], "20200101T000000.000Z");
    let three = body.find(">Three<").expect("summary Three");
    let two = body.find(">Two<").expect("summary Two");
    let change = body
        .find(">Change<")
        .expect("Change for an unjournalled backup");
    let orig = body.find("Before homepage-admin").unwrap();
    assert!(three < two && two < change && change < orig, "{body}");
    // Readable time, with the UTC text as the no-JS fallback.
    assert!(
        body.contains(
            "datetime=\"2020-01-01T00:00:00.000Z\" data-local>2020-01-01 00:00 UTC</time>"
        ),
        "{body}"
    );
    // One restore button per entry, posting the current hash.
    let h = hash(&t, "services.yaml");
    for id in &all {
        assert!(
            body.contains(&format!("hx-post=\"/history/services.yaml/{id}/restore\"")),
            "{id}"
        );
    }
    assert_eq!(body.matches("Restore to before this change").count(), 3);
    assert_eq!(body.matches(">Restore the original<").count(), 1);
    assert!(body.contains(
        "hx-confirm=\"Restore services.yaml to how it was before homepage-admin&#39;s first save? This undoes 3 changes to services.yaml. The current version is backed up first.\""
    ), "{body}");
    assert!(body.contains(&format!("name=\"hash\" value=\"{h}\"")));
    // The newest undoes nothing more; older ones say how many later changes go too.
    assert!(body.contains(
        "hx-confirm=\"Restore services.yaml to before this change? The current version is backed up first.\""
    ));
    assert!(body.contains(
        "hx-confirm=\"Restore services.yaml to before this change? This also undoes 1 later change to services.yaml. The current version is backed up first.\""
    ));
    assert!(body.contains(
        "hx-confirm=\"Restore services.yaml to before this change? This also undoes 2 later changes to services.yaml. The current version is backed up first.\""
    ));
    // Each entry's name still leads to its detail page.
    for id in &all {
        assert!(
            body.contains(&format!("href=\"/history/services.yaml/{id}\"")),
            "{id}"
        );
    }
}

#[tokio::test]
async fn backup_page_names_its_change() {
    let t = app_with_history().await;
    let id = ids(&t)[0].clone();
    let (_, _, body) = get(&t.app, &format!("/history/services.yaml/{id}")).await;
    assert!(body.contains("<h1>Three</h1>"), "{body}");
    assert!(body.contains("<time datetime=\""), "{body}");
    assert!(body.contains("Restore to before this change"));
}

#[tokio::test]
async fn summaries_are_escaped_on_the_history_page() {
    let t = test_app(&[("services.yaml", V1)], &[]);
    let f = ConfigFile::Services;
    let (_, h) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(
            f,
            &h,
            V2.to_string(),
            "Deleted service \u{201c}<b>x</b>\u{201d}",
        )
        .await
        .unwrap();
    let (_, _, body) = get(&t.app, "/history/services.yaml").await;
    assert!(!body.contains("<b>x</b>"));
    assert!(body.contains("&lt;b&gt;x&lt;/b&gt;"));
}

#[tokio::test]
async fn later_counts_skip_the_original() {
    // Two saves: two timestamped backups plus the original (a copy of the first).
    let t = app_with_history().await;
    let (_, _, body) = get(&t.app, "/history/services.yaml").await;
    assert!(body.contains("This also undoes 1 later change to services.yaml."));
    assert!(!body.contains("later changes"), "{body}");
    assert!(body.contains(
        "Restore services.yaml to how it was before homepage-admin&#39;s first save? This undoes 2 changes to services.yaml."
    ));
    // The original's own page says the same.
    let (_, _, page) = get(&t.app, "/history/services.yaml/original").await;
    assert!(page.contains(">Restore the original<"), "{page}");
    assert!(page.contains("This undoes 2 changes to services.yaml."));
}

#[tokio::test]
async fn original_confirm_is_singular_for_one_change() {
    let t = test_app(&[("services.yaml", V1)], &[]);
    let f = ConfigFile::Services;
    let (_, h) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(f, &h, V2.to_string(), "Two")
        .await
        .unwrap();
    let (_, _, body) = get(&t.app, "/history/services.yaml").await;
    assert!(
        body.contains("This undoes 1 change to services.yaml."),
        "{body}"
    );
}

#[tokio::test]
async fn restoring_a_version_that_matches_says_so() {
    let t = app_with_history().await;
    // Make the file match the newest backup again (V2), via a normal save.
    let f = ConfigFile::Services;
    let (_, h) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(f, &h, V2.to_string(), "Back")
        .await
        .unwrap();
    let id = ids(&t)
        .into_iter()
        .find(|i| i != "original" && t.store.read_backup(f, i).unwrap().as_deref() == Some(V2))
        .unwrap();
    let before = ids(&t).len();
    let n = t.store.changes().len();
    let (st, headers, _) = post(
        &t.app,
        &format!("/history/services.yaml/{id}/restore"),
        &[("hash", &hash(&t, "services.yaml"))],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(headers.get("HX-Redirect").is_none());
    assert_eq!(headers.get("HX-Reswap").unwrap(), "none");
    let trig: serde_json::Value =
        serde_json::from_str(headers.get("HX-Trigger").unwrap().to_str().unwrap()).unwrap();
    assert_eq!(trig["toast"]["kind"], "ok");
    assert_eq!(
        trig["toast"]["msg"],
        "services.yaml already matches this version."
    );
    assert_eq!(ids(&t).len(), before);
    assert_eq!(t.store.changes().len(), n);
}

#[tokio::test]
async fn matching_restore_with_a_stale_hash_is_still_409() {
    let t = app_with_history().await;
    let (st, _, _) = post(
        &t.app,
        "/history/services.yaml/original/restore",
        &[("hash", "deadbeef")],
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
}

// ---- Final fix wave ---------------------------------------------------------------------

const PAIR_SERVICES: &str = "- Media:\n    - Plex:\n        href: http://plex/\n- Dev:\n    - Git:\n        href: http://git/\n";
const PAIR_SETTINGS: &str = "title: T\nlayout:\n  Media:\n    tab: Home\n  Dev:\n    tab: Work\n";

const ALSO_NOTE: &str = "Also changed <a href=\"/history/settings.yaml\">settings.yaml</a>.";
const ALSO_NOTE_BACK: &str = "Also changed <a href=\"/history/services.yaml\">services.yaml</a>.";
const ALSO_CONFIRM: &str = " This change also edited settings.yaml: restore that file from its own History if you need it back too.";

async fn pair_app() -> TestApp {
    let t = test_app(
        &[
            ("services.yaml", PAIR_SERVICES),
            ("settings.yaml", PAIR_SETTINGS),
        ],
        &[],
    );
    let hs = hash(&t, "services.yaml");
    let hg = hash(&t, "settings.yaml");
    let (s, _, body) = post(
        &t.app,
        "/items/delete",
        &[
            ("path", "0"),
            ("hash_services", &hs),
            ("hash_settings", &hg),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    t
}

#[tokio::test]
async fn pair_change_notes_the_other_file_on_both_history_pages() {
    let t = pair_app().await;
    let (_, _, page) = get(&t.app, "/history/services.yaml").await;
    assert!(page.contains(ALSO_NOTE), "{page}");
    assert!(page.contains(ALSO_CONFIRM.trim_start()), "{page}");
    let (_, _, page) = get(&t.app, "/history/settings.yaml").await;
    assert!(page.contains(ALSO_NOTE_BACK), "{page}");
    assert!(
        page.contains("This change also edited services.yaml: restore that file"),
        "{page}"
    );
}

#[tokio::test]
async fn pair_change_notes_the_other_file_on_the_detail_page() {
    let t = pair_app().await;
    let id = t.store.changes()[0]
        .files
        .iter()
        .find(|f| f.file == ConfigFile::Services)
        .and_then(|f| f.backup.clone())
        .unwrap();
    let (_, _, page) = get(&t.app, &format!("/history/services.yaml/{id}")).await;
    assert!(page.contains(ALSO_NOTE), "{page}");
    assert!(page.contains(ALSO_CONFIRM.trim_start()), "{page}");
}

#[tokio::test]
async fn single_file_change_has_no_also_note() {
    let t = app_with_history().await;
    let (_, _, page) = get(&t.app, "/history/services.yaml").await;
    assert!(!page.contains("Also changed"), "{page}");
    assert!(!page.contains("also edited"), "{page}");
    let id = ids(&t)[0].clone();
    let (_, _, page) = get(&t.app, &format!("/history/services.yaml/{id}")).await;
    assert!(!page.contains("Also changed"), "{page}");
    assert!(!page.contains("also edited"), "{page}");
}

#[tokio::test]
async fn original_confirm_says_at_least_when_backups_were_pruned() {
    let t = test_app(&[("services.yaml", V1)], &[("BACKUP_KEEP", "2")]);
    let f = ConfigFile::Services;
    for (i, v) in [V2, V3, V1, V2].iter().enumerate() {
        let (_, h) = t.store.load_raw(f).unwrap();
        t.store
            .save_raw(f, &h, v.to_string(), &format!("S{i}"))
            .await
            .unwrap();
        // Distinct millisecond ids.
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let (_, _, body) = get(&t.app, "/history/services.yaml").await;
    assert!(
        body.contains("This undoes at least 2 changes to services.yaml."),
        "{body}"
    );
    let (_, _, page) = get(&t.app, "/history/services.yaml/original").await;
    assert!(page.contains("This undoes at least 2 changes"), "{page}");
}

#[tokio::test]
async fn identical_backup_says_so_in_a_styled_note() {
    let t = test_app(&[("services.yaml", V1)], &[]);
    let f = ConfigFile::Services;
    let (_, h) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(f, &h, V2.to_string(), "Two")
        .await
        .unwrap();
    let (_, h2) = t.store.load_raw(f).unwrap();
    t.store
        .save_raw(f, &h2, V1.to_string(), "Back")
        .await
        .unwrap();
    // The original backup is V1, which is the live file again.
    let mut found = false;
    for id in ids(&t) {
        let (_, _, frag) = get(&t.app, &format!("/history/services.yaml/{id}/diff")).await;
        if frag.contains("This backup is identical to the current file.") {
            assert!(frag.contains("<p class=\"diff-same\">"), "{frag}");
            found = true;
        }
    }
    assert!(found, "one backup matches the live file");
}

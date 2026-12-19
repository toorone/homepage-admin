use homepage_admin::config::AppConfig;
use homepage_admin::store::{AtomicWriter, ConfigFile, FileWriter, Hash, SaveError, Store};
use homepage_admin::yaml::{emit, parse, Value};
use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

fn cfg(tmp: &TempDir, keep: usize) -> AppConfig {
    let dir = tmp.path().join("config");
    std::fs::create_dir_all(&dir).unwrap();
    let m: HashMap<String, String> = [
        ("CONFIG_DIR".to_string(), dir.to_str().unwrap().to_string()),
        ("BACKUP_KEEP".to_string(), keep.to_string()),
        ("ALLOWED_HOSTS".to_string(), "test".to_string()),
    ]
    .into();
    AppConfig::from_env_map(&m).unwrap()
}

fn store(keep: usize) -> (TempDir, Store) {
    let tmp = TempDir::new().unwrap();
    let s = Store::new(cfg(&tmp, keep));
    (tmp, s)
}

fn path(s: &Store, f: ConfigFile) -> std::path::PathBuf {
    s.config().config_dir.join(f.file_name())
}

struct FailOn(&'static str);

impl FileWriter for FailOn {
    fn write(&self, p: &Path, bytes: &[u8], owner: Option<(u32, u32)>) -> io::Result<()> {
        if p.file_name().and_then(|n| n.to_str()) == Some(self.0) {
            return Err(io::Error::other("injected failure"));
        }
        AtomicWriter.write(p, bytes, owner)
    }
}

#[tokio::test]
async fn missing_file_loads_as_absent() {
    let (_t, s) = store(5);
    let (v, h) = s.load_yaml(ConfigFile::Services).unwrap();
    assert_eq!(v, Value::Null);
    assert_eq!(h, Hash::absent());
    assert_eq!(
        s.load_raw(ConfigFile::Services).unwrap(),
        (String::new(), Hash::absent())
    );
}

#[tokio::test]
async fn first_save_creates_file_no_backup() {
    let (_t, s) = store(5);
    let v = parse("- A:\n    - B:\n        href: http://x\n").unwrap();
    s.save_yaml(ConfigFile::Services, &Hash::absent(), &v, "test")
        .await
        .unwrap();
    let on_disk = std::fs::read(path(&s, ConfigFile::Services)).unwrap();
    assert_eq!(on_disk, emit(&v).as_bytes());
    assert!(s.list_backups(ConfigFile::Services).unwrap().is_empty());
}

#[tokio::test]
async fn stale_hash_conflicts_and_writes_nothing() {
    let (_t, s) = store(5);
    std::fs::write(path(&s, ConfigFile::Services), "a: 1\n").unwrap();
    let r = s
        .save_raw(
            ConfigFile::Services,
            &Hash::parse("deadbeef"),
            "a: 2\n".to_string(),
            "test",
        )
        .await;
    assert!(matches!(r, Err(SaveError::Conflict(ConfigFile::Services))));
    assert_eq!(
        std::fs::read_to_string(path(&s, ConfigFile::Services)).unwrap(),
        "a: 1\n"
    );
    assert!(s.list_backups(ConfigFile::Services).unwrap().is_empty());
}

#[tokio::test]
async fn invalid_yaml_is_rejected() {
    let (_t, s) = store(5);
    std::fs::write(path(&s, ConfigFile::Services), "a: 1\n").unwrap();
    let (_, h) = s.load_raw(ConfigFile::Services).unwrap();
    let r = s
        .save_raw(ConfigFile::Services, &h, "a: [".to_string(), "test")
        .await;
    assert!(matches!(r, Err(SaveError::Invalid(_))));
    assert_eq!(
        std::fs::read_to_string(path(&s, ConfigFile::Services)).unwrap(),
        "a: 1\n"
    );
    assert!(s.list_backups(ConfigFile::Services).unwrap().is_empty());
}

#[tokio::test]
async fn css_is_not_yaml_validated() {
    let (_t, s) = store(5);
    let r = s
        .save_raw(
            ConfigFile::CustomCss,
            &Hash::absent(),
            "a: [".to_string(),
            "test",
        )
        .await;
    assert!(r.is_ok());
}

#[tokio::test]
async fn backups_original_kept_and_pruned() {
    let (_t, s) = store(3);
    std::fs::write(path(&s, ConfigFile::Services), "v: 0\n").unwrap();
    let (_, mut h) = s.load_raw(ConfigFile::Services).unwrap();
    for i in 1..=5 {
        s.save_raw(ConfigFile::Services, &h, format!("v: {i}\n"), "test")
            .await
            .unwrap();
        h = s.load_raw(ConfigFile::Services).unwrap().1;
    }
    let list = s.list_backups(ConfigFile::Services).unwrap();
    assert_eq!(list.len(), 4);
    let last = list.last().unwrap();
    assert!(last.original);
    assert_eq!(
        s.read_backup(ConfigFile::Services, &last.id)
            .unwrap()
            .as_deref(),
        Some("v: 0\n")
    );
    assert!(list[..3].iter().all(|b| !b.original));
    assert_eq!(
        s.read_backup(ConfigFile::Services, &list[0].id)
            .unwrap()
            .as_deref(),
        Some("v: 4\n")
    );
    assert_eq!(
        s.read_backup(ConfigFile::Services, &list[2].id)
            .unwrap()
            .as_deref(),
        Some("v: 2\n")
    );
}

#[tokio::test]
async fn no_temp_files_left_behind() {
    let (_t, s) = store(5);
    std::fs::write(path(&s, ConfigFile::Services), "a: 1\n").unwrap();
    let (_, h) = s.load_raw(ConfigFile::Services).unwrap();
    s.save_raw(ConfigFile::Services, &h, "a: 2\n".to_string(), "test")
        .await
        .unwrap();
    let mut names: Vec<String> = std::fs::read_dir(&s.config().config_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![".admin-backups".to_string(), "services.yaml".to_string()]
    );
}

#[tokio::test]
async fn read_backup_rejects_traversal() {
    let (_t, s) = store(5);
    std::fs::write(path(&s, ConfigFile::Services), "a: 1\n").unwrap();
    assert_eq!(
        s.read_backup(ConfigFile::Services, "../services.yaml")
            .unwrap(),
        None
    );
    assert_eq!(
        s.read_backup(ConfigFile::Services, "20990101T000000.000Z")
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn pair_rolls_back_first_file_when_second_write_fails() {
    let tmp = TempDir::new().unwrap();
    let s = Store::with_writer(cfg(&tmp, 5), Arc::new(FailOn("settings.yaml")));
    std::fs::write(path(&s, ConfigFile::Services), "- A: []\n").unwrap();
    std::fs::write(path(&s, ConfigFile::Settings), "title: x\n").unwrap();
    let (_, hs) = s.load_raw(ConfigFile::Services).unwrap();
    let (_, ht) = s.load_raw(ConfigFile::Settings).unwrap();
    let new_services = parse("- B: []\n").unwrap();
    let new_settings = parse("title: y\n").unwrap();
    let r = s
        .save_yaml_pair(
            (ConfigFile::Services, &hs, &new_services),
            (ConfigFile::Settings, &ht, &new_settings),
            "test",
        )
        .await;
    assert!(matches!(r, Err(SaveError::Io(_))));
    assert_eq!(
        std::fs::read(path(&s, ConfigFile::Services)).unwrap(),
        b"- A: []\n"
    );
    assert_eq!(
        std::fs::read(path(&s, ConfigFile::Settings)).unwrap(),
        b"title: x\n"
    );
}

#[tokio::test]
async fn pair_checks_both_hashes_before_writing() {
    let (_t, s) = store(5);
    std::fs::write(path(&s, ConfigFile::Services), "- A: []\n").unwrap();
    std::fs::write(path(&s, ConfigFile::Settings), "title: x\n").unwrap();
    let (_, hs) = s.load_raw(ConfigFile::Services).unwrap();
    let stale = Hash::parse("deadbeef");
    let a = parse("- B: []\n").unwrap();
    let b = parse("title: y\n").unwrap();
    let r = s
        .save_yaml_pair(
            (ConfigFile::Services, &hs, &a),
            (ConfigFile::Settings, &stale, &b),
            "test",
        )
        .await;
    assert!(matches!(r, Err(SaveError::Conflict(ConfigFile::Settings))));
    assert_eq!(
        std::fs::read(path(&s, ConfigFile::Services)).unwrap(),
        b"- A: []\n"
    );
    assert!(s.list_backups(ConfigFile::Services).unwrap().is_empty());
}

fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[tokio::test]
async fn backups_are_private() {
    let (_t, s) = store(5);
    std::fs::write(path(&s, ConfigFile::Services), "v: 0\n").unwrap();
    let (_, h) = s.load_raw(ConfigFile::Services).unwrap();
    s.save_raw(ConfigFile::Services, &h, "v: 1\n".into(), "test")
        .await
        .unwrap();
    let root = s.config().backup_dir.clone();
    let dir = root.join("services.yaml");
    assert_eq!(mode(&root), 0o700, "backup dir");
    assert_eq!(mode(&dir), 0o700, "per-file backup dir");
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 2); // original.bak + one timestamped
    for f in files {
        assert_eq!(mode(&f), 0o600, "{}", f.display());
    }
}

#[tokio::test]
async fn save_keeps_existing_permission_bits() {
    use std::os::unix::fs::PermissionsExt;
    let (_t, s) = store(5);
    let p = path(&s, ConfigFile::Services);
    std::fs::write(&p, "v: 0\n").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
    let (_, h) = s.load_raw(ConfigFile::Services).unwrap();
    s.save_raw(ConfigFile::Services, &h, "v: 1\n".into(), "test")
        .await
        .unwrap();
    assert_eq!(mode(&p), 0o640);
}

#[tokio::test]
async fn new_file_gets_0644() {
    let (_t, s) = store(5);
    let p = path(&s, ConfigFile::Bookmarks);
    s.save_raw(
        ConfigFile::Bookmarks,
        &Hash::absent(),
        "[]\n".into(),
        "test",
    )
    .await
    .unwrap();
    assert_eq!(mode(&p), 0o644);
}

#[tokio::test]
async fn identical_save_writes_nothing_and_makes_no_backup() {
    let (_t, s) = store(5);
    let p = path(&s, ConfigFile::Services);
    std::fs::write(&p, "v: 0\n").unwrap();
    let mtime = std::fs::metadata(&p).unwrap().modified().unwrap();
    let (_, h) = s.load_raw(ConfigFile::Services).unwrap();
    let back = s
        .save_raw(ConfigFile::Services, &h, "v: 0\n".into(), "test")
        .await
        .unwrap();
    assert_eq!(back, None, "nothing written, nothing journalled");
    assert!(s.list_backups(ConfigFile::Services).unwrap().is_empty());
    assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(), mtime);
    // A stale hash still conflicts, even for identical bytes.
    let r = s
        .save_raw(
            ConfigFile::Services,
            &Hash::absent(),
            "v: 0\n".into(),
            "test",
        )
        .await;
    assert!(matches!(r, Err(SaveError::Conflict(_))));
}

#[tokio::test]
async fn pair_unchanged_file_is_not_rewritten_or_backed_up() {
    let (_t, s) = store(5);
    let pa = path(&s, ConfigFile::Services);
    let pb = path(&s, ConfigFile::Settings);
    std::fs::write(&pa, "- A: []\n").unwrap();
    std::fs::write(&pb, "title: x\n").unwrap();
    let mtime_b = std::fs::metadata(&pb).unwrap().modified().unwrap();
    let (_, ha) = s.load_raw(ConfigFile::Services).unwrap();
    let (_, hb) = s.load_raw(ConfigFile::Settings).unwrap();
    let new_a = parse("- B: []\n").unwrap();
    let same_b = parse("title: x\n").unwrap();
    s.save_yaml_pair(
        (ConfigFile::Services, &ha, &new_a),
        (ConfigFile::Settings, &hb, &same_b),
        "test",
    )
    .await
    .unwrap();
    assert_eq!(s.load_raw(ConfigFile::Settings).unwrap().1, hb);
    assert_ne!(s.load_raw(ConfigFile::Services).unwrap().1, ha);
    assert_eq!(std::fs::read(&pa).unwrap(), b"- B: []\n");
    // First backup of a file also keeps the "original" copy.
    assert_eq!(s.list_backups(ConfigFile::Services).unwrap().len(), 2);
    assert!(s.list_backups(ConfigFile::Settings).unwrap().is_empty());
    assert_eq!(std::fs::read(&pb).unwrap(), b"title: x\n");
    assert_eq!(std::fs::metadata(&pb).unwrap().modified().unwrap(), mtime_b);
}

#[tokio::test]
async fn pair_file_with_same_value_keeps_its_comments_and_history() {
    let (_t, s) = store(5);
    let pa = path(&s, ConfigFile::Services);
    let pb = path(&s, ConfigFile::Settings);
    std::fs::write(&pa, "- A: []\n").unwrap();
    std::fs::write(&pb, "# keep me\ntitle: x\n").unwrap();
    let (_, ha) = s.load_raw(ConfigFile::Services).unwrap();
    let (vb, hb) = s.load_yaml(ConfigFile::Settings).unwrap();
    let new_a = parse("- B: []\n").unwrap();
    s.save_yaml_pair(
        (ConfigFile::Services, &ha, &new_a),
        (ConfigFile::Settings, &hb, &vb),
        "test",
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read(&pb).unwrap(), b"# keep me\ntitle: x\n");
    assert!(s.list_backups(ConfigFile::Settings).unwrap().is_empty());
}

#[tokio::test]
async fn pair_key_permutation_is_a_change_and_is_written() {
    let (_t, s) = store(5);
    let pa = path(&s, ConfigFile::Services);
    let pb = path(&s, ConfigFile::Settings);
    std::fs::write(&pa, "- A: []\n").unwrap();
    std::fs::write(&pb, "layout:\n  A:\n    style: row\n  B:\n    style: row\n").unwrap();
    let (_, ha) = s.load_raw(ConfigFile::Services).unwrap();
    let (_, hb) = s.load_raw(ConfigFile::Settings).unwrap();
    let new_a = parse("- B: []\n").unwrap();
    let new_b = parse("layout:\n  B:\n    style: row\n  A:\n    style: row\n").unwrap();
    s.save_yaml_pair(
        (ConfigFile::Services, &ha, &new_a),
        (ConfigFile::Settings, &hb, &new_b),
        "test",
    )
    .await
    .unwrap();
    let on_disk = std::fs::read_to_string(&pb).unwrap();
    assert!(
        on_disk.find("B:").unwrap() < on_disk.find("A:").unwrap(),
        "{on_disk}"
    );
    assert!(!s.list_backups(ConfigFile::Settings).unwrap().is_empty());
}

#[tokio::test]
async fn pair_rolls_back_when_first_file_was_absent() {
    let tmp = TempDir::new().unwrap();
    let s = Store::with_writer(cfg(&tmp, 5), Arc::new(FailOn("settings.yaml")));
    std::fs::write(path(&s, ConfigFile::Settings), "title: x\n").unwrap();
    let (_, ht) = s.load_raw(ConfigFile::Settings).unwrap();
    let new_services = parse("- B: []\n").unwrap();
    let new_settings = parse("title: y\n").unwrap();
    let r = s
        .save_yaml_pair(
            (ConfigFile::Services, &Hash::absent(), &new_services),
            (ConfigFile::Settings, &ht, &new_settings),
            "test",
        )
        .await;
    assert!(matches!(r, Err(SaveError::Io(_))));
    assert!(
        !path(&s, ConfigFile::Services).exists(),
        "services.yaml must be removed again"
    );
    assert_eq!(
        std::fs::read(path(&s, ConfigFile::Settings)).unwrap(),
        b"title: x\n"
    );
}

#[test]
fn failed_write_leaves_no_temp_file() {
    let tmp = TempDir::new().unwrap();
    // The target is a directory, so the final rename fails after the temp file exists.
    let target = tmp.path().join("services.yaml");
    std::fs::create_dir(&target).unwrap();
    let r = AtomicWriter.write(&target, b"a: 1\n", None);
    assert!(r.is_err());
    let left: Vec<_> = std::fs::read_dir(tmp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["services.yaml".to_string()], "{left:?}");
}

#[tokio::test]
async fn prune_failure_does_not_fail_the_save() {
    let (_t, s) = store(1);
    let f = ConfigFile::Services;
    std::fs::write(path(&s, f), "a: 1\n").unwrap();
    // An old "backup" that cannot be removed with remove_file (it is a directory).
    let dir = s.config().backup_dir.join("services.yaml");
    std::fs::create_dir_all(dir.join("19990101T000000.000Z.bak")).unwrap();
    let (_, h) = s.load_raw(f).unwrap();
    s.save_raw(f, &h, "a: 2\n".to_string(), "test")
        .await
        .unwrap();
    let h2 = s.load_raw(f).unwrap().1;
    s.save_raw(f, &h2, "a: 3\n".to_string(), "test")
        .await
        .unwrap();
    assert_eq!(std::fs::read(path(&s, f)).unwrap(), b"a: 3\n");
    // The backup just taken exists.
    let newest = s.list_backups(f).unwrap();
    assert!(
        newest.iter().any(|b| !b.original && b.size > 0),
        "{newest:?}"
    );
}

#[tokio::test]
async fn non_utf8_yaml_is_a_load_error_and_is_never_overwritten() {
    let (_t, s) = store(5);
    let bytes = b"- Media:\n    - S:\n        href: \xff\xfe\n";
    std::fs::write(path(&s, ConfigFile::Services), bytes).unwrap();
    match s.load_yaml(ConfigFile::Services) {
        Err(homepage_admin::store::LoadError::Io(e)) => {
            assert_eq!(e.kind(), io::ErrorKind::InvalidData)
        }
        other => panic!("expected InvalidData, got {other:?}"),
    }
    // Raw loading (the Files page) still works, lossy.
    assert!(s.load_raw(ConfigFile::Services).is_ok());
    assert_eq!(
        std::fs::read(path(&s, ConfigFile::Services)).unwrap(),
        bytes
    );
}

#[tokio::test]
async fn non_utf8_backup_is_refused_by_the_strict_reader() {
    let (_t, s) = store(5);
    let f = ConfigFile::Services;
    let dir = s.config().backup_dir.join("services.yaml");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("original.bak"), b"a: \xff\n").unwrap();
    let e = s.read_backup_text(f, "original").unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
    // The lossy reader (diff view) still shows something.
    assert!(s.read_backup(f, "original").unwrap().is_some());
}

#[tokio::test]
async fn undo_rolls_back_the_first_file_when_the_second_write_fails() {
    let tmp = TempDir::new().unwrap();
    let c = cfg(&tmp, 5);
    let ok = Store::new(c.clone());
    std::fs::write(c.config_dir.join("services.yaml"), "a: 1\n").unwrap();
    std::fs::write(c.config_dir.join("settings.yaml"), "b: 1\n").unwrap();
    let hs = ok.load_raw(ConfigFile::Services).unwrap().1;
    let ht = ok.load_raw(ConfigFile::Settings).unwrap().1;
    let id = ok
        .save_yaml_pair(
            (ConfigFile::Services, &hs, &parse("a: 2\n").unwrap()),
            (ConfigFile::Settings, &ht, &parse("b: 2\n").unwrap()),
            "Pair",
        )
        .await
        .unwrap()
        .unwrap();
    let n = ok.changes().len();
    // Same directories, but writing settings.yaml fails.
    let failing = Store::with_writer(c.clone(), Arc::new(FailOn("settings.yaml")));
    let err = failing.undo(&id).await.unwrap_err();
    assert!(
        matches!(err, homepage_admin::store::UndoError::Io(_)),
        "{err:?}"
    );
    assert_eq!(
        std::fs::read_to_string(c.config_dir.join("services.yaml")).unwrap(),
        "a: 2\n",
        "first file back to its pre-undo bytes"
    );
    assert_eq!(
        std::fs::read_to_string(c.config_dir.join("settings.yaml")).unwrap(),
        "b: 2\n"
    );
    assert_eq!(ok.changes().len(), n, "no journal entry");
}

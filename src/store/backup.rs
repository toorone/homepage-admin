use super::ConfigFile;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use time::macros::format_description;
use time::OffsetDateTime;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BackupInfo {
    pub id: String,
    pub size: u64,
    pub original: bool,
}

pub const ORIGINAL: &str = "original";

pub fn is_valid_id(id: &str) -> bool {
    id == ORIGINAL
        || (!id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, 'T' | 'Z' | '.' | '-')))
}

fn dir_for(backup_dir: &Path, f: ConfigFile) -> PathBuf {
    backup_dir.join(f.file_name())
}

fn timestamp() -> String {
    let fmt =
        format_description!("[year][month][day]T[hour][minute][second].[subsecond digits:3]Z");
    OffsetDateTime::now_utc()
        .format(&fmt)
        .unwrap_or_else(|_| "00000000T000000.000Z".to_string())
}

/// Write a backup file readable only by its owner (backups may hold secrets).
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Store `old` as a backup of `f`: `original.bak` once, plus a timestamped copy. Prunes afterwards.
pub fn create(backup_dir: &Path, f: ConfigFile, old: &[u8], keep: usize) -> io::Result<String> {
    create_at(backup_dir, f, old, keep, &timestamp())
}

/// [`create`] with the timestamp given, so id collisions can be tested.
fn create_at(
    backup_dir: &Path,
    f: ConfigFile,
    old: &[u8],
    keep: usize,
    base: &str,
) -> io::Result<String> {
    let dir = dir_for(backup_dir, f);
    DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    let original = dir.join(format!("{ORIGINAL}.bak"));
    if !original.exists() {
        write_private(&original, old)?;
    }
    let mut id = base.to_string();
    let mut n = 2;
    while dir.join(format!("{id}.bak")).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    write_private(&dir.join(format!("{id}.bak")), old)?;
    // The backup is already safe on disk; failing to tidy old ones must not fail the save.
    if let Err(e) = prune(&dir, keep) {
        tracing::warn!(file = f.file_name(), error = %e, "could not prune old backups");
    }
    Ok(id)
}

fn prune(dir: &Path, keep: usize) -> io::Result<()> {
    let mut ids = ids_in(dir)?;
    ids.retain(|i| i != ORIGINAL);
    ids.sort_by(|a, b| b.cmp(a));
    for old in ids.into_iter().skip(keep) {
        fs::remove_file(dir.join(format!("{old}.bak")))?;
    }
    Ok(())
}

fn ids_in(dir: &Path) -> io::Result<Vec<String>> {
    let mut ids = Vec::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if let Some(id) = name.strip_suffix(".bak") {
            if is_valid_id(id) {
                ids.push(id.to_string());
            }
        }
    }
    Ok(ids)
}

/// Newest first, `original` last.
pub fn list(backup_dir: &Path, f: ConfigFile) -> io::Result<Vec<BackupInfo>> {
    let dir = dir_for(backup_dir, f);
    let mut ids = match ids_in(&dir) {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    ids.sort_by(|a, b| (a == ORIGINAL).cmp(&(b == ORIGINAL)).then_with(|| b.cmp(a)));
    ids.into_iter()
        .map(|id| {
            let size = fs::metadata(dir.join(format!("{id}.bak")))?.len();
            Ok(BackupInfo {
                original: id == ORIGINAL,
                id,
                size,
            })
        })
        .collect()
}

pub fn read_bytes(backup_dir: &Path, f: ConfigFile, id: &str) -> io::Result<Option<Vec<u8>>> {
    if !is_valid_id(id) {
        return Ok(None);
    }
    match fs::read(dir_for(backup_dir, f).join(format!("{id}.bak"))) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The backup as text for display; invalid UTF-8 shows as U+FFFD.
pub fn read(backup_dir: &Path, f: ConfigFile, id: &str) -> io::Result<Option<String>> {
    Ok(read_bytes(backup_dir, f, id)?.map(|b| String::from_utf8_lossy(&b).into_owned()))
}

/// The backup as text, or `InvalidData` when it is not valid UTF-8 (so it is never restored).
pub fn read_text(backup_dir: &Path, f: ConfigFile, id: &str) -> io::Result<Option<String>> {
    read_bytes(backup_dir, f, id)?
        .map(|b| {
            String::from_utf8(b).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "backup is not valid UTF-8 text")
            })
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_collision_gets_a_numeric_suffix() {
        let tmp = tempfile::tempdir().unwrap();
        let f = ConfigFile::Services;
        let base = "20260101T000000.000Z";
        let a = create_at(tmp.path(), f, b"one", 10, base).unwrap();
        let b = create_at(tmp.path(), f, b"two", 10, base).unwrap();
        let c = create_at(tmp.path(), f, b"three", 10, base).unwrap();
        assert_eq!((a.as_str(), b.as_str()), (base, "20260101T000000.000Z-2"));
        assert_eq!(c, "20260101T000000.000Z-3");
        let dir = tmp.path().join("services.yaml");
        assert_eq!(fs::read(dir.join(format!("{a}.bak"))).unwrap(), b"one");
        assert_eq!(fs::read(dir.join(format!("{b}.bak"))).unwrap(), b"two");
        assert_eq!(fs::read(dir.join(format!("{c}.bak"))).unwrap(), b"three");
    }
}

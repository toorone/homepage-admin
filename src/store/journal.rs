//! The change journal: one JSON line per save in `<backup dir>/changes.jsonl`,
//! saying what the save was and which backups it made. Journal problems never
//! fail a save; the caller logs them and moves on.

use super::{backup, ConfigFile};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use time::OffsetDateTime;

pub const FILE_NAME: &str = "changes.jsonl";

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Change {
    pub id: String,
    /// RFC 3339, UTC.
    pub at: String,
    pub summary: String,
    pub files: Vec<ChangeFile>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ChangeFile {
    #[serde(serialize_with = "file_ser", deserialize_with = "file_de")]
    pub file: ConfigFile,
    /// The backup this save made of the file as it was before; `None` when the
    /// save created the file (there was nothing to back up).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
    /// Hash of the content the save wrote.
    pub after: String,
}

fn file_ser<S: Serializer>(f: &ConfigFile, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(f.file_name())
}

fn file_de<'de, D: Deserializer<'de>>(d: D) -> Result<ConfigFile, D::Error> {
    let name = String::deserialize(d)?;
    ConfigFile::from_file_name(&name)
        .ok_or_else(|| serde::de::Error::custom(format!("unknown file {name:?}")))
}

pub fn path(backup_dir: &Path) -> PathBuf {
    backup_dir.join(FILE_NAME)
}

/// Every readable entry, oldest first. A missing journal is empty; bad lines are skipped.
pub fn read_all(backup_dir: &Path) -> io::Result<Vec<Change>> {
    Ok(read_counted(backup_dir)?.0)
}

/// The readable entries and how many non-blank lines could not be read.
fn read_counted(backup_dir: &Path) -> io::Result<(Vec<Change>, usize)> {
    let text = match fs::read(path(backup_dir)) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
        Err(e) => return Err(e),
    };
    let mut bad = 0;
    let entries = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| {
            let c = serde_json::from_str::<Change>(l).ok();
            if c.is_none() {
                bad += 1;
            }
            c
        })
        .collect();
    Ok((entries, bad))
}

/// A fresh id: the time, made unique against `taken`. Same characters as backup ids.
fn new_id(now: OffsetDateTime, taken: &[Change]) -> String {
    let fmt =
        format_description!("[year][month][day]T[hour][minute][second].[subsecond digits:3]Z");
    let base = now
        .format(&fmt)
        .unwrap_or_else(|_| "00000000T000000.000Z".to_string());
    let mut id = base.clone();
    let mut n = 2;
    while taken.iter().any(|c| c.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

fn backup_exists(backup_dir: &Path, f: &ChangeFile) -> bool {
    f.backup.as_deref().is_some_and(|b| {
        backup::is_valid_id(b)
            && backup_dir
                .join(f.file.file_name())
                .join(format!("{b}.bak"))
                .exists()
    })
}

/// Kept when a backup it made still exists, or when it made none at all (it only
/// created files: rare, and kept so undo can say why it can't be undone).
fn worth_keeping(backup_dir: &Path, c: &Change) -> bool {
    c.files.iter().all(|f| f.backup.is_none())
        || c.files.iter().any(|f| backup_exists(backup_dir, f))
}

fn line(c: &Change) -> io::Result<String> {
    let mut s = serde_json::to_string(c).map_err(io::Error::other)?;
    s.push('\n');
    Ok(s)
}

/// Record a change made of `files`, returning its id. Entries whose every backup
/// is gone, and unreadable lines, are dropped by rewriting the journal; otherwise
/// the entry is simply appended.
pub fn append(backup_dir: &Path, summary: &str, files: Vec<ChangeFile>) -> io::Result<String> {
    let (mut all, bad) = read_counted(backup_dir)?;
    let before = all.len();
    all.retain(|c| worth_keeping(backup_dir, c));
    let now = OffsetDateTime::now_utc();
    let change = Change {
        id: new_id(now, &all),
        at: now
            .format(&Rfc3339)
            .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string()),
        summary: summary.to_string(),
        files,
    };
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(backup_dir)?;
    if all.len() == before && bad == 0 {
        // Nothing to drop: a plain append.
        let mut f = OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(path(backup_dir))?;
        f.write_all(line(&change)?.as_bytes())?;
        f.sync_all()?;
    } else {
        all.push(change.clone());
        rewrite(backup_dir, &all)?;
    }
    Ok(change.id)
}

/// Replace the journal with `entries` (0600 temp file, then rename).
fn rewrite(backup_dir: &Path, entries: &[Change]) -> io::Result<()> {
    let target = path(backup_dir);
    let tmp = backup_dir.join(format!(".{FILE_NAME}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        for c in entries {
            f.write_all(line(c)?.as_bytes())?;
        }
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &target)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

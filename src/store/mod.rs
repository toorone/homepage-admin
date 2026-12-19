//! The one write path: hash check, validate, back up, atomic rename.

mod backup;
mod hash;
mod journal;
mod writer;

pub use backup::BackupInfo;
pub use hash::Hash;
pub use journal::{Change, ChangeFile};
pub use writer::{AtomicWriter, FileWriter};

use crate::config::AppConfig;
use crate::yaml::{self, Value};
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConfigFile {
    Services,
    Settings,
    Bookmarks,
    Widgets,
    Docker,
    Kubernetes,
    Proxmox,
    CustomCss,
    CustomJs,
}

impl ConfigFile {
    pub const ALL: [ConfigFile; 9] = [
        ConfigFile::Services,
        ConfigFile::Settings,
        ConfigFile::Bookmarks,
        ConfigFile::Widgets,
        ConfigFile::Docker,
        ConfigFile::Kubernetes,
        ConfigFile::Proxmox,
        ConfigFile::CustomCss,
        ConfigFile::CustomJs,
    ];

    pub fn file_name(&self) -> &'static str {
        match self {
            ConfigFile::Services => "services.yaml",
            ConfigFile::Settings => "settings.yaml",
            ConfigFile::Bookmarks => "bookmarks.yaml",
            ConfigFile::Widgets => "widgets.yaml",
            ConfigFile::Docker => "docker.yaml",
            ConfigFile::Kubernetes => "kubernetes.yaml",
            ConfigFile::Proxmox => "proxmox.yaml",
            ConfigFile::CustomCss => "custom.css",
            ConfigFile::CustomJs => "custom.js",
        }
    }

    pub fn is_yaml(&self) -> bool {
        !matches!(self, ConfigFile::CustomCss | ConfigFile::CustomJs)
    }

    pub fn from_file_name(name: &str) -> Option<ConfigFile> {
        ConfigFile::ALL.into_iter().find(|f| f.file_name() == name)
    }
}

#[derive(Debug)]
pub enum LoadError {
    Io(io::Error),
    Parse(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "could not read file: {e}"),
            LoadError::Parse(m) => write!(f, "could not parse YAML: {m}"),
        }
    }
}

impl std::error::Error for LoadError {}

#[derive(Debug)]
pub enum SaveError {
    Conflict(ConfigFile),
    Invalid(String),
    RoundTrip(ConfigFile),
    Io(io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::Conflict(c) => {
                write!(
                    f,
                    "{} changed on disk since it was loaded; reload and try again",
                    c.file_name()
                )
            }
            SaveError::Invalid(m) => write!(f, "invalid YAML: {m}"),
            SaveError::RoundTrip(c) => {
                write!(
                    f,
                    "refusing to write {}: the result would not read back identically",
                    c.file_name()
                )
            }
            SaveError::Io(e) => write!(f, "could not write file: {e}"),
        }
    }
}

impl std::error::Error for SaveError {}

/// Why a change could not be undone.
#[derive(Debug)]
pub enum UndoError {
    /// No journal entry with that id (never made, or pruned).
    NotFound,
    /// The change created this file; there is no earlier version to go back to.
    Created(ConfigFile),
    /// This file is no longer what the change wrote.
    Changed(ConfigFile),
    /// The backup the change made of this file has been pruned. Shown like
    /// `NotFound`: the change is no longer in History.
    BackupGone(ConfigFile),
    Io(io::Error),
}

impl fmt::Display for UndoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const TAIL: &str = "Use History to restore an earlier version.";
        match self {
            UndoError::NotFound | UndoError::BackupGone(_) => {
                write!(f, "Can't undo: this change is no longer in History.")
            }
            UndoError::Created(c) => write!(
                f,
                "Can't undo: {} didn't exist before this change. {TAIL}",
                c.file_name()
            ),
            UndoError::Changed(c) => {
                write!(f, "Can't undo: {} has changed since. {TAIL}", c.file_name())
            }
            UndoError::Io(e) => write!(f, "could not write file: {e}"),
        }
    }
}

impl std::error::Error for UndoError {}

impl From<io::Error> for UndoError {
    fn from(e: io::Error) -> Self {
        UndoError::Io(e)
    }
}

impl From<io::Error> for SaveError {
    fn from(e: io::Error) -> Self {
        SaveError::Io(e)
    }
}

pub struct Store {
    cfg: AppConfig,
    writer: Arc<dyn FileWriter>,
    lock: Mutex<()>,
}

/// A file as read from disk under the lock.
struct Current {
    bytes: Option<Vec<u8>>,
    hash: Hash,
}

impl Store {
    pub fn new(cfg: AppConfig) -> Store {
        Store::with_writer(cfg, Arc::new(AtomicWriter))
    }

    pub fn with_writer(cfg: AppConfig, writer: Arc<dyn FileWriter>) -> Store {
        Store {
            cfg,
            writer,
            lock: Mutex::new(()),
        }
    }

    pub fn config(&self) -> &AppConfig {
        &self.cfg
    }

    fn path(&self, f: ConfigFile) -> PathBuf {
        self.cfg.config_dir.join(f.file_name())
    }

    fn read_current(&self, f: ConfigFile) -> io::Result<Current> {
        match std::fs::read(self.path(f)) {
            Ok(b) => {
                let hash = Hash::of(&b);
                Ok(Current {
                    bytes: Some(b),
                    hash,
                })
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Current {
                bytes: None,
                hash: Hash::absent(),
            }),
            Err(e) => Err(e),
        }
    }

    pub fn load_raw(&self, f: ConfigFile) -> io::Result<(String, Hash)> {
        let cur = self.read_current(f)?;
        let text = cur
            .bytes
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        Ok((text, cur.hash))
    }

    /// False when the file exists but its bytes are not valid UTF-8.
    pub fn is_utf8(&self, f: ConfigFile) -> io::Result<bool> {
        let cur = self.read_current(f)?;
        Ok(cur
            .bytes
            .as_deref()
            .is_none_or(|b| std::str::from_utf8(b).is_ok()))
    }

    pub fn load_yaml(&self, f: ConfigFile) -> Result<(Value, Hash), LoadError> {
        let cur = self.read_current(f).map_err(LoadError::Io)?;
        // Never parse lossy text: saving it would write U+FFFD over the user's bytes.
        let text = match cur.bytes {
            None => String::new(),
            Some(b) => String::from_utf8(b).map_err(|_| {
                LoadError::Io(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "file is not valid UTF-8 text",
                ))
            })?,
        };
        let hash = cur.hash;
        let v = yaml::parse(&text).map_err(|e| LoadError::Parse(e.to_string()))?;
        Ok((v, hash))
    }

    /// Save `content` as `f` and journal it as `summary`. Returns the change id,
    /// or `None` when nothing was journalled (no change, or no journal entry made).
    pub async fn save_raw(
        &self,
        f: ConfigFile,
        expected: &Hash,
        content: String,
        summary: &str,
    ) -> Result<Option<String>, SaveError> {
        let _guard = self.lock.lock().await;
        let cur = self.read_current(f)?;
        check_hash(f, &cur, expected)?;
        if cur.bytes.as_deref() == Some(content.as_bytes()) {
            // Nothing would change: no backup, no write, no journal entry.
            return Ok(None);
        }
        validate(f, &content)?;
        let backup_id = self.backup_current(f, &cur)?;
        self.writer
            .write(&self.path(f), content.as_bytes(), self.cfg.owner)?;
        tracing::info!(
            file = f.file_name(),
            backup_id = backup_id.as_deref().unwrap_or("none"),
            "saved"
        );
        let files = vec![change_file(f, backup_id, content.as_bytes())];
        Ok(self.journal(summary, files))
    }

    pub async fn save_yaml(
        &self,
        f: ConfigFile,
        expected: &Hash,
        v: &Value,
        summary: &str,
    ) -> Result<Option<String>, SaveError> {
        let out = emit_checked(f, v)?;
        self.save_raw(f, expected, out, summary).await
    }

    /// Save two files together as one change. A file whose bytes would not change is skipped.
    pub async fn save_yaml_pair(
        &self,
        a: (ConfigFile, &Hash, &Value),
        b: (ConfigFile, &Hash, &Value),
        summary: &str,
    ) -> Result<Option<String>, SaveError> {
        let _guard = self.lock.lock().await;
        let cur_a = self.read_current(a.0)?;
        let cur_b = self.read_current(b.0)?;
        check_hash(a.0, &cur_a, a.1)?;
        check_hash(b.0, &cur_b, b.1)?;
        let out_a = emit_checked(a.0, a.2)?;
        let out_b = emit_checked(b.0, b.2)?;
        // A file whose bytes would not change is neither backed up nor written.
        let same_a = unchanged(&cur_a, &out_a);
        let same_b = unchanged(&cur_b, &out_b);
        let id_a = if same_a {
            None
        } else {
            self.backup_current(a.0, &cur_a)?
        };
        let id_b = if same_b {
            None
        } else {
            self.backup_current(b.0, &cur_b)?
        };

        if !same_a {
            self.writer
                .write(&self.path(a.0), out_a.as_bytes(), self.cfg.owner)?;
        }
        if !same_b {
            if let Err(e) = self
                .writer
                .write(&self.path(b.0), out_b.as_bytes(), self.cfg.owner)
            {
                if !same_a {
                    // Roll the first file back to what it was.
                    let rollback = match &cur_a.bytes {
                        Some(old) => self.writer.write(&self.path(a.0), old, self.cfg.owner),
                        None => std::fs::remove_file(self.path(a.0)),
                    };
                    if rollback.is_err() {
                        tracing::error!(
                            file = a.0.file_name(),
                            "rollback after failed pair write failed"
                        );
                    }
                }
                return Err(SaveError::Io(e));
            }
        }
        if !same_a {
            tracing::info!(
                file = a.0.file_name(),
                backup_id = id_a.as_deref().unwrap_or("none"),
                "saved"
            );
        }
        if !same_b {
            tracing::info!(
                file = b.0.file_name(),
                backup_id = id_b.as_deref().unwrap_or("none"),
                "saved"
            );
        }
        let mut files = Vec::new();
        if !same_a {
            files.push(change_file(a.0, id_a, out_a.as_bytes()));
        }
        if !same_b {
            files.push(change_file(b.0, id_b, out_b.as_bytes()));
        }
        Ok(self.journal(summary, files))
    }

    /// Undo change `id`: put every file it wrote back to its backup, but only when
    /// each file is still exactly what the change wrote. Journalled as one change,
    /// `Undid “<summary>”`. Returns the change undone and the undo's own change id.
    pub async fn undo(&self, id: &str) -> Result<(Change, Option<String>), UndoError> {
        let _guard = self.lock.lock().await;
        let change = self.change(id).ok_or(UndoError::NotFound)?;
        if let Some(cf) = change.files.iter().find(|cf| cf.backup.is_none()) {
            return Err(UndoError::Created(cf.file));
        }
        // Check everything before touching anything.
        let mut plan = Vec::new();
        for cf in &change.files {
            let cur = self.read_current(cf.file)?;
            if cur.hash.to_string() != cf.after {
                return Err(UndoError::Changed(cf.file));
            }
            let backup_id = cf.backup.as_deref().unwrap_or_default();
            let old = backup::read_bytes(&self.cfg.backup_dir, cf.file, backup_id)?
                .ok_or(UndoError::BackupGone(cf.file))?;
            plan.push((cf.file, cur, old));
        }
        let mut files = Vec::new();
        for (i, (f, cur, old)) in plan.iter().enumerate() {
            let made = self.backup_current(*f, cur).and_then(|b| {
                self.writer
                    .write(&self.path(*f), old, self.cfg.owner)
                    .map(|_| b)
            });
            match made {
                Ok(b) => {
                    tracing::info!(
                        file = f.file_name(),
                        backup_id = b.as_deref().unwrap_or("none"),
                        "undone"
                    );
                    files.push(change_file(*f, b, old));
                }
                Err(e) => {
                    // Put back the files already written, newest first.
                    for (f, cur, _) in plan[..i].iter().rev() {
                        let rollback = match &cur.bytes {
                            Some(b) => self.writer.write(&self.path(*f), b, self.cfg.owner),
                            None => std::fs::remove_file(self.path(*f)),
                        };
                        if rollback.is_err() {
                            tracing::error!(
                                file = f.file_name(),
                                "rollback after failed undo failed"
                            );
                        }
                    }
                    return Err(UndoError::Io(e));
                }
            }
        }
        let summary = format!("Undid: {}", change.summary);
        let new_id = self.journal(&summary, files);
        Ok((change, new_id))
    }

    /// Append a change to the journal. Caller holds the lock and has written the
    /// files. A journal failure is logged, never returned: the save already happened.
    fn journal(&self, summary: &str, files: Vec<ChangeFile>) -> Option<String> {
        if files.is_empty() {
            return None;
        }
        match journal::append(&self.cfg.backup_dir, summary, files) {
            Ok(id) => Some(id),
            Err(e) => {
                tracing::warn!(error = %e, "could not record the change in the journal");
                None
            }
        }
    }

    /// Every journalled change, newest first. Unreadable entries are skipped; a
    /// missing or unreadable journal is empty.
    pub fn changes(&self) -> Vec<Change> {
        let mut all = journal::read_all(&self.cfg.backup_dir).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not read the change journal");
            Vec::new()
        });
        all.reverse();
        all
    }

    pub fn change(&self, id: &str) -> Option<Change> {
        self.changes().into_iter().find(|c| c.id == id)
    }

    /// The change that made backup `id` of `f`, if it was journalled.
    pub fn change_for_backup(&self, f: ConfigFile, id: &str) -> Option<Change> {
        self.changes().into_iter().find(|c| {
            c.files
                .iter()
                .any(|cf| cf.file == f && cf.backup.as_deref() == Some(id))
        })
    }

    pub fn list_backups(&self, f: ConfigFile) -> io::Result<Vec<BackupInfo>> {
        backup::list(&self.cfg.backup_dir, f)
    }

    pub fn read_backup(&self, f: ConfigFile, id: &str) -> io::Result<Option<String>> {
        backup::read(&self.cfg.backup_dir, f, id)
    }

    /// Like [`Store::read_backup`], but `InvalidData` when the backup is not valid UTF-8.
    pub fn read_backup_text(&self, f: ConfigFile, id: &str) -> io::Result<Option<String>> {
        backup::read_text(&self.cfg.backup_dir, f, id)
    }

    /// Back up the current bytes (if the file exists). Caller holds the lock.
    fn backup_current(&self, f: ConfigFile, cur: &Current) -> io::Result<Option<String>> {
        match &cur.bytes {
            Some(old) => {
                backup::create(&self.cfg.backup_dir, f, old, self.cfg.backup_keep).map(Some)
            }
            None => Ok(None),
        }
    }
}

/// The journal record for one written file. A file that did not exist before has
/// no backup (`None`), so it can't be undone.
fn change_file(f: ConfigFile, backup: Option<String>, written: &[u8]) -> ChangeFile {
    ChangeFile {
        file: f,
        backup,
        after: Hash::of(written).to_string(),
    }
}

/// True when saving `out` would not change the file: identical bytes, or the
/// current text re-emits to exactly `out` (so comments and layout of an
/// untouched file are not lost). Compared as emitted text, which keeps key
/// order; never by `Value` equality, which ignores mapping order.
fn unchanged(cur: &Current, out: &str) -> bool {
    let Some(old) = cur.bytes.as_deref() else {
        return false;
    };
    if old == out.as_bytes() {
        return true;
    }
    std::str::from_utf8(old)
        .ok()
        .and_then(|t| yaml::parse(t).ok())
        .is_some_and(|p| yaml::emit(&p) == out)
}

fn check_hash(f: ConfigFile, cur: &Current, expected: &Hash) -> Result<(), SaveError> {
    if &cur.hash == expected {
        Ok(())
    } else {
        Err(SaveError::Conflict(f))
    }
}

fn validate(f: ConfigFile, content: &str) -> Result<(), SaveError> {
    if f.is_yaml() {
        yaml::parse(content).map_err(|e| SaveError::Invalid(e.to_string()))?;
    }
    Ok(())
}

/// Emit `v` and make sure it parses back to the same value.
fn emit_checked(f: ConfigFile, v: &Value) -> Result<String, SaveError> {
    let out = yaml::emit(v);
    match yaml::parse(&out) {
        Ok(back) if back == *v => Ok(out),
        _ => Err(SaveError::RoundTrip(f)),
    }
}

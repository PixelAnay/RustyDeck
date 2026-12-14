use std::collections::HashMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use toml_edit::DocumentMut;

use crate::{ConfigError, Migrations};

/// Content revision: FNV-1a 64 of the file bytes, as 16 hex digits.
pub fn revision_of(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `path` through a temp file in the same directory, fsync, then rename.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| ConfigError::io(dir, e))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| ConfigError::InvalidName(path.display().to_string()))?;
    let tmp = dir.join(format!(
        ".{name}.tmp-{}-{}",
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(ConfigError::io(path, e));
    }
    Ok(())
}

/// A loaded config file.
#[derive(Debug)]
pub struct Loaded {
    pub doc: DocumentMut,
    /// Revision of the text this document corresponds to (on disk, or the last good copy).
    pub revision: String,
    /// Schema the file was migrated from, when a migration ran during this load.
    pub migrated_from: Option<i64>,
    /// Set when the file on disk is bad and `doc` is the last good copy (or the default).
    pub error: Option<ConfigError>,
}

#[derive(Debug, Clone)]
struct Good {
    text: String,
    revision: String,
}

/// Reads, migrates and writes config files under one root directory.
#[derive(Debug)]
pub struct ConfigStore {
    root: PathBuf,
    good: Mutex<HashMap<String, Good>>,
}

fn parse(name: &str, text: &str) -> Result<DocumentMut, ConfigError> {
    text.parse::<DocumentMut>().map_err(|e| {
        let (line, column) = e.span().map_or((1, 1), |s| line_col(text, s.start));
        ConfigError::Parse {
            file: name.to_string(),
            line,
            column,
            message: e.message().to_string(),
        }
    })
}

fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let end = offset.min(text.len());
    let before = text.get(..end).unwrap_or("");
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, column)
}

impl ConfigStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            good: Mutex::new(HashMap::new()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Good>> {
        self.good.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Resolve a relative name such as `settings.toml` or `layouts/default.toml`.
    pub fn path_of(&self, name: &str) -> Result<PathBuf, ConfigError> {
        let rel = Path::new(name);
        let ok = !name.contains('\\')
            && rel.extension().is_some_and(|e| e == "toml")
            && rel.components().all(|c| matches!(c, Component::Normal(_)));
        if !ok {
            return Err(ConfigError::InvalidName(name.to_string()));
        }
        Ok(self.root.join(rel))
    }

    /// Strict load. A missing or bad file is an error and the cached last good copy is kept.
    pub fn load(&self, name: &str, migrations: &Migrations) -> Result<Loaded, ConfigError> {
        let path = self.path_of(name)?;
        let mut guard = self.lock();
        Self::load_locked(&mut guard, name, &path, migrations)
    }

    fn load_locked(
        good: &mut HashMap<String, Good>,
        name: &str,
        path: &Path,
        migrations: &Migrations,
    ) -> Result<Loaded, ConfigError> {
        let bytes = std::fs::read(path).map_err(|e| ConfigError::io(path, e))?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let mut doc = parse(name, &text)?;
        let migrated_from = migrations.apply(&mut doc, name)?;
        let (final_text, revision) = if let Some(from) = migrated_from {
            let backup = PathBuf::from(format!("{}.bak-v{from}", path.display()));
            if !backup.exists() {
                atomic_write(&backup, &bytes)?;
            }
            let migrated = doc.to_string();
            atomic_write(path, migrated.as_bytes())?;
            let rev = revision_of(migrated.as_bytes());
            (migrated, rev)
        } else {
            (text, revision_of(&bytes))
        };
        good.insert(
            name.to_string(),
            Good {
                text: final_text,
                revision: revision.clone(),
            },
        );
        Ok(Loaded {
            doc,
            revision,
            migrated_from,
            error: None,
        })
    }

    /// Load that never fails because of file content.
    ///
    /// * Missing file: `default_text` is written and returned.
    /// * Bad file with a cached good copy: the copy is returned with `error` set and the
    ///   file is left alone, so a half-finished hand edit is not destroyed.
    /// * Bad file with no cached copy (first load): the file is quarantined, `default_text`
    ///   is written and returned with `error` set.
    pub fn load_or_recover(
        &self,
        name: &str,
        migrations: &Migrations,
        default_text: &str,
    ) -> Result<Loaded, ConfigError> {
        let path = self.path_of(name)?;
        let mut guard = self.lock();
        match Self::load_locked(&mut guard, name, &path, migrations) {
            Ok(l) => Ok(l),
            Err(ConfigError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                Self::install_default(&mut guard, name, &path, migrations, default_text, None)
            }
            Err(err @ ConfigError::Io { .. }) => Err(err),
            Err(err) => {
                tracing::warn!("{err}");
                if let Some(g) = guard.get(name).cloned() {
                    let doc = parse(name, &g.text)?;
                    return Ok(Loaded {
                        doc,
                        revision: g.revision,
                        migrated_from: None,
                        error: Some(err),
                    });
                }
                let q = Self::quarantine_path(&path)?;
                tracing::warn!("quarantined bad config to {}", q.display());
                Self::install_default(&mut guard, name, &path, migrations, default_text, Some(err))
            }
        }
    }

    fn install_default(
        good: &mut HashMap<String, Good>,
        name: &str,
        path: &Path,
        migrations: &Migrations,
        default_text: &str,
        error: Option<ConfigError>,
    ) -> Result<Loaded, ConfigError> {
        let mut doc = parse(name, default_text)?;
        migrations.apply(&mut doc, name)?;
        let text = doc.to_string();
        atomic_write(path, text.as_bytes())?;
        let revision = revision_of(text.as_bytes());
        good.insert(
            name.to_string(),
            Good {
                text,
                revision: revision.clone(),
            },
        );
        Ok(Loaded {
            doc,
            revision,
            migrated_from: None,
            error,
        })
    }

    /// Last good copy held in memory, if any.
    pub fn last_good(&self, name: &str) -> Option<(String, String)> {
        self.lock()
            .get(name)
            .map(|g| (g.text.clone(), g.revision.clone()))
    }

    /// Move the file aside as `<file>.bad-<unix seconds>[-n]` and return the new path.
    pub fn quarantine(&self, name: &str) -> Result<PathBuf, ConfigError> {
        let path = self.path_of(name)?;
        let _guard = self.lock();
        Self::quarantine_path(&path)
    }

    fn quarantine_path(path: &Path) -> Result<PathBuf, ConfigError> {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut target = PathBuf::from(format!("{}.bad-{secs}", path.display()));
        let mut n = 1;
        while target.exists() {
            target = PathBuf::from(format!("{}.bad-{secs}-{n}", path.display()));
            n += 1;
        }
        std::fs::rename(path, &target).map_err(|e| ConfigError::io(path, e))?;
        Ok(target)
    }

    /// Compare-and-set save. `expected` is the revision the caller started from; `None`
    /// means the file must not exist yet. The text must parse and is migrated to the
    /// current schema before it is written. Returns the new revision.
    pub fn save(
        &self,
        name: &str,
        text: &str,
        expected: Option<&str>,
        migrations: &Migrations,
    ) -> Result<String, ConfigError> {
        let path = self.path_of(name)?;
        let mut doc = parse(name, text)?;
        migrations.apply(&mut doc, name)?;
        let out = doc.to_string();

        let mut guard = self.lock();
        let current = match std::fs::read(&path) {
            Ok(b) => Some(revision_of(&b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(ConfigError::io(&path, e)),
        };
        if current.as_deref() != expected {
            return Err(ConfigError::Conflict {
                file: name.to_string(),
                expected: expected.unwrap_or("(new file)").to_string(),
                current: current.unwrap_or_else(|| "(missing)".to_string()),
            });
        }
        atomic_write(&path, out.as_bytes())?;
        let revision = revision_of(out.as_bytes());
        guard.insert(
            name.to_string(),
            Good {
                text: out,
                revision: revision.clone(),
            },
        );
        Ok(revision)
    }

    /// Convenience over [`ConfigStore::save`] for an edited document.
    pub fn save_doc(
        &self,
        name: &str,
        doc: &DocumentMut,
        expected: Option<&str>,
        migrations: &Migrations,
    ) -> Result<String, ConfigError> {
        self.save(name, &doc.to_string(), expected, migrations)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::many_single_char_names, clippy::unnecessary_wraps)]
    use super::*;
    use toml_edit::value;

    fn up(doc: &mut DocumentMut) -> Result<(), String> {
        doc["gap"] = value(8);
        Ok(())
    }

    fn store() -> (tempfile::TempDir, ConfigStore) {
        let d = tempfile::tempdir().unwrap();
        let s = ConfigStore::new(d.path());
        (d, s)
    }

    #[test]
    fn revision_is_stable_and_content_based() {
        assert_eq!(revision_of(b"a"), revision_of(b"a"));
        assert_ne!(revision_of(b"a"), revision_of(b"b"));
        assert_eq!(revision_of(b"").len(), 16);
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temp() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub").join("a.toml");
        atomic_write(&p, b"one").unwrap();
        atomic_write(&p, b"two").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "two");
        let names: Vec<_> = std::fs::read_dir(p.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1);
    }

    #[test]
    fn atomic_write_failure_cleans_up() {
        let d = tempfile::tempdir().unwrap();
        // Target is a directory, so the rename fails.
        let p = d.path().join("dir.toml");
        std::fs::create_dir(&p).unwrap();
        assert!(atomic_write(&p, b"x").is_err());
        let leftovers = std::fs::read_dir(d.path()).unwrap().count();
        assert_eq!(leftovers, 1);
    }

    #[test]
    fn rejects_unsafe_names() {
        let (_d, s) = store();
        for n in [
            "../x.toml",
            "/abs.toml",
            "a\\b.toml",
            "x.txt",
            "a/../b.toml",
        ] {
            assert!(
                matches!(s.path_of(n), Err(ConfigError::InvalidName(_))),
                "{n}"
            );
        }
        assert!(s.path_of("layouts/default.toml").is_ok());
    }

    #[test]
    fn migration_on_load_writes_backup_and_new_file() {
        let (d, s) = store();
        let m = Migrations::new(vec![up]);
        std::fs::write(d.path().join("a.toml"), "schema = 1\n# hi\nx = 1\n").unwrap();
        let l = s.load("a.toml", &m).unwrap();
        assert_eq!(l.migrated_from, Some(1));
        let on_disk = std::fs::read_to_string(d.path().join("a.toml")).unwrap();
        assert!(on_disk.contains("schema = 2") && on_disk.contains("gap = 8"));
        assert!(on_disk.contains("# hi"));
        let bak = std::fs::read_to_string(d.path().join("a.toml.bak-v1")).unwrap();
        assert_eq!(bak, "schema = 1\n# hi\nx = 1\n");
        assert_eq!(l.revision, revision_of(on_disk.as_bytes()));
        // Second load does not migrate again.
        assert_eq!(s.load("a.toml", &m).unwrap().migrated_from, None);
    }

    #[test]
    fn parse_error_reports_line_and_column() {
        let (d, s) = store();
        std::fs::write(d.path().join("a.toml"), "schema = 1\nx = = 2\n").unwrap();
        match s.load("a.toml", &Migrations::default()) {
            Err(ConfigError::Parse { line, column, .. }) => {
                assert_eq!(line, 2);
                assert!(column >= 3);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn bad_edit_keeps_last_good() {
        let (d, s) = store();
        let m = Migrations::default();
        let p = d.path().join("a.toml");
        std::fs::write(&p, "schema = 1\nx = 1\n").unwrap();
        let first = s.load_or_recover("a.toml", &m, "schema = 1\n").unwrap();
        std::fs::write(&p, "schema = 1\nx = [\n").unwrap();
        let second = s.load_or_recover("a.toml", &m, "schema = 1\n").unwrap();
        assert!(matches!(second.error, Some(ConfigError::Parse { .. })));
        assert_eq!(second.revision, first.revision);
        assert_eq!(second.doc["x"].as_integer(), Some(1));
        // The bad file is left in place for the user to fix.
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "schema = 1\nx = [\n");
        assert!(s.last_good("a.toml").is_some());
    }

    #[test]
    fn bad_first_load_is_quarantined_and_default_written() {
        let (d, s) = store();
        let p = d.path().join("a.toml");
        std::fs::write(&p, "not toml ===").unwrap();
        let l = s
            .load_or_recover("a.toml", &Migrations::default(), "schema = 1\nok = true\n")
            .unwrap();
        assert!(l.error.is_some());
        assert_eq!(l.doc["ok"].as_bool(), Some(true));
        let bad: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("a.toml.bad-"))
            .collect();
        assert_eq!(bad.len(), 1);
        let kept = std::fs::read_to_string(d.path().join(&bad[0])).unwrap();
        assert_eq!(kept, "not toml ===");
        assert!(std::fs::read_to_string(&p).unwrap().contains("ok = true"));
    }

    #[test]
    fn missing_file_gets_default() {
        let (d, s) = store();
        let l = s
            .load_or_recover("layouts/x.toml", &Migrations::default(), "a = 1\n")
            .unwrap();
        assert!(l.error.is_none());
        assert!(d.path().join("layouts/x.toml").exists());
        assert_eq!(l.doc["schema"].as_integer(), Some(1));
    }

    #[test]
    fn schema_too_new_is_an_error_not_a_quarantine_of_good_data() {
        let (d, s) = store();
        let p = d.path().join("a.toml");
        std::fs::write(&p, "schema = 5\n").unwrap();
        assert!(matches!(
            s.load("a.toml", &Migrations::default()),
            Err(ConfigError::SchemaTooNew { .. })
        ));
        assert!(p.exists());
    }

    #[test]
    fn save_preserves_comments_and_checks_revision() {
        let (d, s) = store();
        let m = Migrations::default();
        let p = d.path().join("a.toml");
        std::fs::write(&p, "schema = 1\n# keep me\nx = 1\n").unwrap();
        let l = s.load("a.toml", &m).unwrap();
        let mut doc = l.doc;
        doc["x"] = value(2);
        let rev2 = s.save_doc("a.toml", &doc, Some(&l.revision), &m).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("# keep me") && text.contains("x = 2"));
        assert_eq!(rev2, revision_of(text.as_bytes()));
        assert_eq!(s.last_good("a.toml").unwrap().1, rev2);
    }

    #[test]
    fn stale_revision_conflicts() {
        let (d, s) = store();
        let m = Migrations::default();
        std::fs::write(d.path().join("a.toml"), "schema = 1\nx = 1\n").unwrap();
        let l = s.load("a.toml", &m).unwrap();
        s.save("a.toml", "schema = 1\nx = 2\n", Some(&l.revision), &m)
            .unwrap();
        let err = s
            .save("a.toml", "schema = 1\nx = 3\n", Some(&l.revision), &m)
            .unwrap_err();
        assert!(matches!(err, ConfigError::Conflict { .. }));
        assert!(std::fs::read_to_string(d.path().join("a.toml"))
            .unwrap()
            .contains("x = 2"));
    }

    #[test]
    fn external_edit_conflicts_with_editor_save() {
        let (d, s) = store();
        let m = Migrations::default();
        let p = d.path().join("a.toml");
        std::fs::write(&p, "schema = 1\n").unwrap();
        let l = s.load("a.toml", &m).unwrap();
        std::fs::write(&p, "schema = 1\nhand = true\n").unwrap();
        assert!(matches!(
            s.save("a.toml", "schema = 1\n", Some(&l.revision), &m),
            Err(ConfigError::Conflict { .. })
        ));
    }

    #[test]
    fn create_only_and_unparseable_save() {
        let (d, s) = store();
        let m = Migrations::default();
        s.save("n.toml", "schema = 1\n", None, &m).unwrap();
        assert!(matches!(
            s.save("n.toml", "schema = 1\n", None, &m),
            Err(ConfigError::Conflict { .. })
        ));
        let rev = revision_of(&std::fs::read(d.path().join("n.toml")).unwrap());
        assert!(matches!(
            s.save("n.toml", "x = =", Some(&rev), &m),
            Err(ConfigError::Parse { .. })
        ));
        assert_eq!(
            std::fs::read_to_string(d.path().join("n.toml")).unwrap(),
            "schema = 1\n"
        );
    }

    #[test]
    fn save_migrates_old_schema_text() {
        let (d, s) = store();
        let m = Migrations::new(vec![up]);
        s.save("n.toml", "schema = 1\n", None, &m).unwrap();
        let text = std::fs::read_to_string(d.path().join("n.toml")).unwrap();
        assert!(text.contains("schema = 2") && text.contains("gap = 8"));
    }
}

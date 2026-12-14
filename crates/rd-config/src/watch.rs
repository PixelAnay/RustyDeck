use std::path::{Path, PathBuf};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::ConfigError;

/// A config file changed on disk. Consumers debounce and reload through `ConfigStore`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeEvent {
    pub path: PathBuf,
}

/// Keeps a watch alive; dropping it stops the watch.
pub struct WatchHandle {
    _inner: Box<dyn Send>,
}

impl WatchHandle {
    pub fn new(inner: impl Send + 'static) -> Self {
        Self {
            _inner: Box::new(inner),
        }
    }
}

/// Small seam over the file watcher so the agent and tests can swap it.
pub trait ConfigWatcher {
    fn watch(
        &self,
        dir: &Path,
        on_change: Box<dyn Fn(ChangeEvent) + Send + Sync>,
    ) -> Result<WatchHandle, ConfigError>;
}

/// `notify`-backed watcher. Only `*.toml` files are reported; temp, backup and quarantine
/// files are ignored.
#[derive(Debug, Default, Clone, Copy)]
pub struct NotifyWatcher;

fn is_config_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "toml")
        && !path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'))
}

impl ConfigWatcher for NotifyWatcher {
    fn watch(
        &self,
        dir: &Path,
        on_change: Box<dyn Fn(ChangeEvent) + Send + Sync>,
    ) -> Result<WatchHandle, ConfigError> {
        let mut watcher: RecommendedWatcher =
            notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
                Ok(ev) => {
                    if matches!(
                        ev.kind,
                        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                    ) {
                        for path in ev.paths.into_iter().filter(|p| is_config_file(p)) {
                            on_change(ChangeEvent { path });
                        }
                    }
                }
                Err(e) => tracing::warn!("config watcher error: {e}"),
            })
            .map_err(|e| ConfigError::Watch(e.to_string()))?;
        watcher
            .watch(dir, RecursiveMode::Recursive)
            .map_err(|e| ConfigError::Watch(e.to_string()))?;
        Ok(WatchHandle::new(watcher))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn filter_accepts_toml_only() {
        assert!(is_config_file(Path::new("a/settings.toml")));
        assert!(!is_config_file(Path::new("a/.settings.toml.tmp-1-0")));
        assert!(!is_config_file(Path::new("a/settings.toml.bak-v1")));
        assert!(!is_config_file(Path::new("a/notes.txt")));
    }

    #[test]
    fn notify_reports_a_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let _h = NotifyWatcher
            .watch(
                dir.path(),
                Box::new(move |ev| {
                    if let Ok(tx) = tx.lock() {
                        let _ = tx.send(ev);
                    }
                }),
            )
            .unwrap();
        std::fs::write(dir.path().join("settings.toml"), "schema = 1\n").unwrap();
        let ev = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(ev.path.ends_with("settings.toml"));
    }
}

use std::path::{Path, PathBuf};

use crate::ConfigError;

/// Where `RustyDeck` keeps its files (BLUEPRINT 11.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigPaths {
    pub config: PathBuf,
    pub data: PathBuf,
}

impl ConfigPaths {
    /// Resolve the per-user directories for the current OS.
    pub fn resolve() -> Result<Self, ConfigError> {
        let (config_base, data_base) = (dirs::config_dir(), dirs::data_local_dir());
        let (config_base, data_base) =
            config_base.zip(data_base).ok_or(ConfigError::NoConfigDir)?;
        let name = if cfg!(any(windows, target_os = "macos")) {
            "RustyDeck"
        } else {
            "rustydeck"
        };
        Ok(Self {
            config: config_base.join(name),
            data: data_base.join(name),
        })
    }

    /// Use one root directory (portable mode, tests). Data goes under `<root>/data`.
    pub fn from_root(root: &Path) -> Self {
        Self {
            config: root.to_path_buf(),
            data: root.join("data"),
        }
    }

    pub fn settings(&self) -> PathBuf {
        self.config.join("settings.toml")
    }

    pub fn layout(&self, profile: &str) -> PathBuf {
        self.config.join("layouts").join(format!("{profile}.toml"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_root_layout() {
        let p = ConfigPaths::from_root(Path::new("/x"));
        assert_eq!(p.settings(), Path::new("/x/settings.toml"));
        assert_eq!(p.layout("default"), Path::new("/x/layouts/default.toml"));
        assert_eq!(p.data, Path::new("/x/data"));
    }

    #[test]
    fn resolve_ends_with_app_name() {
        if let Ok(p) = ConfigPaths::resolve() {
            let n = p.config.file_name().and_then(|s| s.to_str()).unwrap_or("");
            assert!(n.eq_ignore_ascii_case("rustydeck"));
        }
    }
}

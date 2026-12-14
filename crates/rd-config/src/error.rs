use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("i/o error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{file}: parse error at line {line}, column {column}: {message}")]
    Parse {
        file: String,
        line: usize,
        column: usize,
        message: String,
    },
    #[error("{file}: schema {found} is newer than supported {supported}")]
    SchemaTooNew {
        file: String,
        found: i64,
        supported: i64,
    },
    #[error("{file}: invalid `schema` value (must be a positive integer)")]
    BadSchema { file: String },
    #[error("{file}: migration to schema {to} failed: {message}")]
    Migration {
        file: String,
        to: i64,
        message: String,
    },
    #[error("{file}: revision conflict (expected {expected}, current {current})")]
    Conflict {
        file: String,
        expected: String,
        current: String,
    },
    #[error("invalid config file name: {0}")]
    InvalidName(String),
    #[error("could not resolve a config directory for this user")]
    NoConfigDir,
    #[error("watcher error: {0}")]
    Watch(String),
}

impl ConfigError {
    pub(crate) fn io(path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

use std::io;

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    /// The plugin or its manifest is wrong. The message is safe to show.
    #[error("{0}")]
    Invalid(String),
    #[error("plugin `{0}` is not installed")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Denied(String),
    #[error("{0}")]
    Failed(String),
    #[error("io: {0}")]
    Io(#[from] io::Error),
}

impl PluginError {
    pub fn invalid(m: impl Into<String>) -> Self {
        Self::Invalid(m.into())
    }

    pub fn failed(m: impl Into<String>) -> Self {
        Self::Failed(m.into())
    }
}

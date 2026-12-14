/// Failure of an integration call. The message is safe to show in the UI: it never contains secrets.
#[derive(Debug, thiserror::Error)]
pub enum IntegrationError {
    /// Host is not allowed by the host policy (SSRF guard or allow-list).
    #[error("host not allowed: {0}")]
    HostNotAllowed(String),
    #[error("invalid configuration: {0}")]
    Config(String),
    #[error("not configured: {0}")]
    NotConfigured(&'static str),
    #[error("network error: {0}")]
    Network(String),
    #[error("{0} timed out")]
    Timeout(&'static str),
    #[error("unexpected response: {0}")]
    Protocol(String),
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("response larger than {0} bytes")]
    TooLarge(usize),
    #[error("parse error: {0}")]
    Parse(String),
    #[error("secret store: {0}")]
    Secret(String),
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),
    #[error("{0}")]
    Failed(String),
}

impl IntegrationError {
    /// Error code for the action result (`not_available`, `invalid_args`, `failed`, `timeout`, `not_allowed`).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured(_) => "not_available",
            Self::InvalidArgs(_) | Self::Config(_) => "invalid_args",
            Self::Timeout(_) => "timeout",
            Self::HostNotAllowed(_) | Self::Auth(_) => "not_allowed",
            _ => "failed",
        }
    }
}

impl From<reqwest::Error> for IntegrationError {
    fn from(e: reqwest::Error) -> Self {
        // `without_url`: query strings can carry tokens.
        let e = e.without_url();
        if e.is_timeout() {
            Self::Timeout("request")
        } else {
            Self::Network(e.to_string())
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AdbError {
    #[error("adb i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("adb timed out: {0}")]
    Timeout(&'static str),
    /// The server answered `FAIL` with this message.
    #[error("adb refused: {0}")]
    Fail(String),
    #[error("adb protocol error: {0}")]
    Protocol(String),
    #[error("adb connection closed")]
    Disconnected,
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("could not start adb: {0}")]
    Spawn(String),
}

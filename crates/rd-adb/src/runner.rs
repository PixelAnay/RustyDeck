use std::ffi::OsStr;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use crate::AdbError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutput {
    /// `None` when the process was ended by a signal.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    /// Output beyond the cap was dropped.
    pub truncated: bool,
}

async fn read_limited<R: AsyncRead + Unpin>(mut r: R, cap: usize) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut truncated = false;
    loop {
        match r.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let room = cap.saturating_sub(out.len());
                if n > room {
                    truncated = true;
                }
                out.extend_from_slice(&chunk[..n.min(room)]);
            }
        }
    }
    (out, truncated)
}

/// Run `program args...` directly (never through a shell) with a timeout and an output cap
/// per stream. Output is decoded as UTF-8 (lossy). The child is killed on timeout.
pub async fn run_adb_exe<S: AsRef<OsStr>>(
    program: &Path,
    args: &[S],
    timeout: Duration,
    cap: usize,
) -> Result<RunOutput, AdbError> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd
        .spawn()
        .map_err(|e| AdbError::Spawn(format!("{}: {e}", program.display())))?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(AdbError::Spawn("no output pipes".into()));
    };
    let work = async {
        let ((so, to), (se, te)) = tokio::join!(read_limited(out, cap), read_limited(err, cap));
        let status = child.wait().await?;
        Ok::<_, std::io::Error>((status, so, se, to || te))
    };
    match tokio::time::timeout(timeout, work).await {
        Ok(Ok((status, so, se, truncated))) => Ok(RunOutput {
            code: status.code(),
            stdout: String::from_utf8_lossy(&so).into_owned(),
            stderr: String::from_utf8_lossy(&se).into_owned(),
            truncated,
        }),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => {
            // `work` borrowed the child; it is dropped now, kill_on_drop ends the process.
            Err(AdbError::Timeout("adb subprocess"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cargo() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO"))
    }

    #[tokio::test]
    async fn runs_and_captures() {
        let o = run_adb_exe(&cargo(), &["--version"], Duration::from_secs(60), 4096)
            .await
            .unwrap();
        assert_eq!(o.code, Some(0));
        assert!(o.stdout.starts_with("cargo"));
        assert!(!o.truncated);
    }

    #[tokio::test]
    async fn caps_output() {
        let o = run_adb_exe(&cargo(), &["--version"], Duration::from_secs(60), 5)
            .await
            .unwrap();
        assert_eq!(o.stdout.len(), 5);
        assert!(o.truncated);
    }

    #[tokio::test]
    async fn times_out() {
        let r = run_adb_exe(&cargo(), &["--version"], Duration::from_millis(1), 4096).await;
        assert!(matches!(r, Err(AdbError::Timeout(_))));
    }

    #[tokio::test]
    async fn missing_program_is_spawn_error() {
        let r = run_adb_exe(
            Path::new("definitely-not-adb-xyz"),
            &["a"],
            Duration::from_secs(5),
            10,
        )
        .await;
        assert!(matches!(r, Err(AdbError::Spawn(_))));
    }
}

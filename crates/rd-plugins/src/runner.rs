//! Subprocess runner for command providers: no shell, timeout, UTF-8 decoding, output cap. Also resolves a
//! plugin's `command` to a file.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use crate::error::PluginError;

#[derive(Debug, Clone)]
pub struct RunOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

/// Environment variables a plugin process may inherit. Settings and secrets never travel this way.
pub const ENV_ALLOW: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SystemRoot",
    "SYSTEMROOT",
    "windir",
    "USERPROFILE",
    "HOME",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
    "TMPDIR",
    "LANG",
    "USERNAME",
    "USER",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
];

/// Prepare a command with a clean environment and no console window.
pub fn base_command(program: &Path, args: &[String], cwd: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .kill_on_drop(true);
    for k in ENV_ALLOW {
        if let Ok(v) = std::env::var(k) {
            cmd.env(k, v);
        }
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

/// The file a manifest `command` points at: inside the plugin folder (with `.exe` on Windows), else next to the
/// agent executable (first-party helpers such as `rd-ai-provider`).
pub fn resolve_command(
    plugin_dir: &Path,
    command: &str,
    exe_dir: Option<&Path>,
) -> Result<PathBuf, PluginError> {
    let mut names = vec![command.to_string()];
    if cfg!(windows) && Path::new(command).extension().is_none() {
        names.push(format!("{command}.exe"));
    }
    for n in &names {
        let p = plugin_dir.join(n);
        if p.is_file() {
            return Ok(p);
        }
    }
    if !command.contains('/') {
        if let Some(d) = exe_dir {
            for n in &names {
                let p = d.join(n);
                if p.is_file() {
                    return Ok(p);
                }
            }
        }
    }
    Err(PluginError::failed(format!(
        "the program `{command}` was not found in the plugin"
    )))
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
                truncated |= n > room;
                out.extend_from_slice(&chunk[..n.min(room)]);
            }
        }
    }
    (out, truncated)
}

/// Run a program to completion. Killed on timeout.
pub async fn run(
    program: &Path,
    args: &[String],
    cwd: &Path,
    timeout: Duration,
    cap: usize,
) -> Result<RunOutput, PluginError> {
    let mut cmd = base_command(program, args, cwd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| PluginError::failed(format!("cannot start `{}`: {e}", program.display())))?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(PluginError::failed("no output pipes"));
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
        Ok(Err(e)) => Err(PluginError::Io(e)),
        Err(_) => Err(PluginError::failed("the program took too long")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cargo() -> PathBuf {
        PathBuf::from(env!("CARGO"))
    }

    #[tokio::test]
    async fn runs_caps_and_times_out() {
        let cwd = std::env::temp_dir();
        let o = run(
            &cargo(),
            &["--version".into()],
            &cwd,
            Duration::from_secs(60),
            4096,
        )
        .await
        .unwrap();
        assert_eq!(o.code, Some(0));
        assert!(o.stdout.starts_with("cargo"));
        let o = run(
            &cargo(),
            &["--version".into()],
            &cwd,
            Duration::from_secs(60),
            5,
        )
        .await
        .unwrap();
        assert!(o.truncated && o.stdout.len() == 5);
        assert!(run(
            &cargo(),
            &["--version".into()],
            &cwd,
            Duration::from_millis(1),
            10
        )
        .await
        .is_err());
    }

    #[test]
    fn command_is_resolved_inside_the_folder_only() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("tool.exe"), "x").unwrap();
        std::fs::write(d.path().join("tool"), "x").unwrap();
        assert!(resolve_command(d.path(), "tool", None).is_ok());
        assert!(resolve_command(d.path(), "nope", None).is_err());
        let e = tempfile::tempdir().unwrap();
        std::fs::write(e.path().join("helper"), "x").unwrap();
        std::fs::write(e.path().join("helper.exe"), "x").unwrap();
        assert!(resolve_command(d.path(), "helper", Some(e.path())).is_ok());
        assert!(resolve_command(d.path(), "sub/helper", Some(e.path())).is_err());
    }
}

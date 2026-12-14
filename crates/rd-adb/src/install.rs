//! `adb install` through the bounded subprocess runner. The program and its arguments are passed directly, never
//! through a shell, and the output is capped and decoded as UTF-8.

use std::path::Path;
use std::time::Duration;

use crate::{run_adb_exe, AdbError, RunOutput};

/// An install takes a few seconds on a modern phone and up to a minute on an old one.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(120);
const OUTPUT_CAP: usize = 16 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    /// adb could not be started, timed out or failed at the process level.
    #[error("{0}")]
    Adb(#[from] AdbError),
    /// adb ran and the phone or adb refused the install. `code` is a short stable reason such as
    /// `INSTALL_FAILED_VERSION_DOWNGRADE`, `unauthorized`, `offline` or `device_not_found`.
    #[error("the install was refused: {code}")]
    Rejected { code: String },
    /// adb ran and printed something this code does not recognise. `detail` is the first line, shortened.
    #[error("adb printed an unexpected answer: {detail}")]
    Unexpected { detail: String },
}

fn shorten(s: &str) -> String {
    s.chars().take(200).collect()
}

/// Reads what `adb install` printed. `Success` on stdout means installed. A `Failure [CODE]` line carries the
/// package manager's reason. `error: ...` lines come from adb itself.
pub fn parse_install_output(out: &RunOutput) -> Result<(), InstallError> {
    let both = format!("{}\n{}", out.stdout, out.stderr);
    if out.stdout.lines().any(|l| l.trim() == "Success") {
        return Ok(());
    }
    if let Some(at) = both.find("Failure [") {
        let rest = &both[at + "Failure [".len()..];
        let code: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !code.is_empty() {
            return Err(InstallError::Rejected { code });
        }
    }
    let lower = both.to_ascii_lowercase();
    for (needle, code) in [
        ("unauthorized", "unauthorized"),
        ("offline", "offline"),
        ("not found", "device_not_found"),
        ("no devices", "device_not_found"),
    ] {
        if lower.contains(needle) {
            return Err(InstallError::Rejected {
                code: code.to_owned(),
            });
        }
    }
    let first = both.lines().map(str::trim).find(|l| !l.is_empty());
    Err(InstallError::Unexpected {
        detail: shorten(first.unwrap_or("no output")),
    })
}

/// Install (or reinstall, keeping data) `apk` on `serial` with `adb -s <serial> install -r <apk>`.
///
/// `serial` and `apk` must not look like options, and `apk` must be an absolute path, so neither can change what
/// adb is asked to do.
pub async fn install_apk(adb: &Path, serial: &str, apk: &Path) -> Result<(), InstallError> {
    install_apk_with(adb, serial, apk, INSTALL_TIMEOUT).await
}

pub(crate) async fn install_apk_with(
    adb: &Path,
    serial: &str,
    apk: &Path,
    timeout: Duration,
) -> Result<(), InstallError> {
    if serial.is_empty() || serial.starts_with('-') {
        return Err(AdbError::InvalidArgument("serial".into()).into());
    }
    if !apk.is_absolute() {
        return Err(AdbError::InvalidArgument("apk path must be absolute".into()).into());
    }
    let args: [&std::ffi::OsStr; 5] = [
        "-s".as_ref(),
        serial.as_ref(),
        "install".as_ref(),
        "-r".as_ref(),
        apk.as_os_str(),
    ];
    let out = run_adb_exe(adb, &args, timeout, OUTPUT_CAP).await?;
    parse_install_output(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(stdout: &str, stderr: &str) -> RunOutput {
        RunOutput {
            code: Some(1),
            stdout: stdout.into(),
            stderr: stderr.into(),
            truncated: false,
        }
    }

    #[test]
    fn success_line_is_ok() {
        assert!(parse_install_output(&out("Performing Streamed Install\nSuccess\n", "")).is_ok());
    }

    #[test]
    fn failure_code_is_extracted() {
        let e = parse_install_output(&out(
            "",
            "adb: failed to install x.apk: Failure [INSTALL_FAILED_VERSION_DOWNGRADE]\n",
        ))
        .unwrap_err();
        assert!(
            matches!(e, InstallError::Rejected { ref code } if code == "INSTALL_FAILED_VERSION_DOWNGRADE"),
            "{e:?}"
        );
        let e = parse_install_output(&out(
            "Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]\n",
            "",
        ))
        .unwrap_err();
        assert!(
            matches!(e, InstallError::Rejected { ref code } if code == "INSTALL_FAILED_USER_RESTRICTED"),
            "{e:?}"
        );
    }

    #[test]
    fn adb_level_errors_map_to_short_codes() {
        for (text, want) in [
            ("error: device unauthorized.", "unauthorized"),
            ("error: device offline", "offline"),
            ("error: device 'X' not found", "device_not_found"),
        ] {
            let e = parse_install_output(&out("", text)).unwrap_err();
            assert!(
                matches!(e, InstallError::Rejected { ref code } if code == want),
                "{text}: {e:?}"
            );
        }
    }

    #[test]
    fn unknown_text_is_unexpected_and_shortened() {
        let long = "x".repeat(500);
        let e = parse_install_output(&out(&long, "")).unwrap_err();
        match e {
            InstallError::Unexpected { detail } => assert_eq!(detail.len(), 200),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            parse_install_output(&out("", "")),
            Err(InstallError::Unexpected { .. })
        ));
    }

    #[tokio::test]
    async fn refuses_option_like_serial_and_relative_apk() {
        let adb = Path::new("adb");
        let abs = std::env::temp_dir().join("a.apk");
        assert!(matches!(
            install_apk(adb, "-e", &abs).await,
            Err(InstallError::Adb(AdbError::InvalidArgument(_)))
        ));
        assert!(matches!(
            install_apk(adb, "PH1", Path::new("a.apk")).await,
            Err(InstallError::Adb(AdbError::InvalidArgument(_)))
        ));
    }

    #[tokio::test]
    async fn missing_adb_is_a_spawn_error() {
        let abs = std::env::temp_dir().join("a.apk");
        let e = install_apk_with(
            Path::new("definitely-not-adb-xyz"),
            "PH1",
            &abs,
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
        assert!(matches!(e, InstallError::Adb(AdbError::Spawn(_))), "{e:?}");
    }
}

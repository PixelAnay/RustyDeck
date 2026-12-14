//! Tray icon and its menu (BLUEPRINT 7.8, M4.10). The menu logic that does not touch the OS lives here and is
//! tested everywhere; the Windows tray itself is in `windows.rs`. Other systems have no tray (`--no-tray` is a no-op).

use std::path::Path;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::auth::LocalAuth;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::spawn;

/// Name of the autostart value (`HKCU\...\Run`).
pub const AUTOSTART_NAME: &str = "RustyDeck";

/// What the user picked in the tray menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    OpenEditor,
    OpenPanel,
    ToggleAutostart,
    CopyDiagnostics,
    Quit,
}

/// Everything the tray needs from the agent.
#[derive(Clone)]
pub struct TrayConfig {
    /// Loopback port of the local listener.
    pub port: u16,
    pub auth: Arc<LocalAuth>,
    /// The built editor is served at `/editor/`.
    pub has_editor: bool,
    /// Builds the redacted diagnostics text at click time.
    pub diagnostics: Arc<dyn Fn() -> String + Send + Sync>,
    /// Cancelled when the user picks Quit; the agent shuts down on it.
    pub quit: CancellationToken,
}

/// Link opened by "Open editor": the editor with the one-time token in the fragment (BLUEPRINT 10.3), or the panel
/// when no editor build is served.
pub fn editor_url(port: u16, token: &str, has_editor: bool) -> String {
    if has_editor {
        format!("http://127.0.0.1:{port}/editor/#t={token}")
    } else {
        panel_url(port)
    }
}

pub fn panel_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/panel/")
}

/// The command line stored for "Start with Windows": the quoted path of the executable and nothing else.
pub fn autostart_command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Replace secrets and personal paths in one log line: any run of 32 or more hex digits (tokens, keys, pins) and
/// the user's home directory.
pub fn redact(line: &str, home: Option<&str>) -> String {
    let mut out = String::with_capacity(line.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if run.len() >= 32 {
            out.push_str("***");
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in line.chars() {
        if c.is_ascii_hexdigit() {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    match home.filter(|h| h.len() > 3) {
        Some(h) => out.replace(h, "~"),
        None => out,
    }
}

/// Inputs of [`diagnostics_report`].
pub struct DiagnosticsInput<'a> {
    pub version: &'a str,
    pub demo: bool,
    pub uptime_secs: u64,
    pub sessions: usize,
    pub tasks: &'a [crate::supervisor::TaskHealth],
    pub logs: &'a [String],
    pub home: Option<&'a str>,
}

/// Plain-text report for bug reports. No token, no host name, no user path.
pub fn diagnostics_report(i: &DiagnosticsInput<'_>) -> String {
    use std::fmt::Write as _;
    let mut s = String::new();
    let _ = writeln!(s, "RustyDeck agent {}", i.version);
    let _ = writeln!(
        s,
        "os: {} {}   demo: {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        i.demo
    );
    let _ = writeln!(
        s,
        "uptime: {} s   connected panels: {}",
        i.uptime_secs, i.sessions
    );
    let _ = writeln!(s, "\ntasks:");
    for t in i.tasks {
        let err = t
            .last_error
            .as_deref()
            .map(|e| redact(e, i.home))
            .unwrap_or_default();
        let _ = writeln!(
            s,
            "  {} {:?} restarts={} {}",
            t.name, t.state, t.restarts, err
        );
    }
    let _ = writeln!(s, "\nrecent log:");
    for l in i.logs.iter().rev().take(60).rev() {
        let _ = writeln!(s, "  {}", redact(l, i.home));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::{TaskHealth, TaskState};

    #[test]
    fn editor_link_carries_the_token_in_the_fragment() {
        let t = "ab".repeat(32);
        let u = editor_url(47600, &t, true);
        assert_eq!(u, format!("http://127.0.0.1:47600/editor/#t={t}"));
        assert!(!u.contains('?'), "the fragment never reaches the server");
        assert_eq!(
            editor_url(47600, &t, false),
            "http://127.0.0.1:47600/panel/"
        );
        assert!(!editor_url(47600, &t, false).contains(&t));
    }

    #[test]
    fn autostart_value_is_one_quoted_path() {
        let c = autostart_command(Path::new(r"C:\Program Files\RustyDeck\rustydeck-agent.exe"));
        assert_eq!(c, r#""C:\Program Files\RustyDeck\rustydeck-agent.exe""#);
    }

    #[test]
    fn redact_hides_tokens_and_home() {
        let tok = "0123456789abcdef".repeat(4);
        let line = format!("opened http://x/#t={tok} from C:\\Users\\alice\\AppData");
        let r = redact(&line, Some("C:\\Users\\alice"));
        assert!(!r.contains(&tok) && !r.contains("alice"), "{r}");
        assert!(r.contains("#t=***") && r.contains("~\\AppData"), "{r}");
        // Short hex runs (ids, ports, versions) stay.
        assert_eq!(redact("rev deadbeef 47600", None), "rev deadbeef 47600");
    }

    #[test]
    fn report_has_no_secrets_and_lists_tasks() {
        let tok = "f".repeat(64);
        let tasks = [TaskHealth {
            name: "usb-devices".into(),
            state: TaskState::Backoff,
            restarts: 2,
            last_error: Some("adb missing".into()),
            started_at_ms: 0,
        }];
        let logs = vec![format!("token {tok}"), "fine".to_string()];
        let r = diagnostics_report(&DiagnosticsInput {
            version: "1.2.3",
            demo: false,
            uptime_secs: 61,
            sessions: 1,
            tasks: &tasks,
            logs: &logs,
            home: None,
        });
        assert!(r.contains("RustyDeck agent 1.2.3") && r.contains("usb-devices"));
        assert!(r.contains("adb missing") && r.contains("fine"));
        assert!(!r.contains(&tok));
    }
}

//! Finding the `adb` executable and keeping the adb server alive.

use std::ffi::OsString;
use std::future::Future;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::net::TcpStream;

use crate::{run_adb_exe, AdbError};

/// File name of the adb executable on this OS.
pub const ADB_EXE: &str = if cfg!(windows) { "adb.exe" } else { "adb" };

type VarFn = dyn Fn(&str) -> Option<OsString> + Send + Sync;

/// Where the lookup reads from. Tests replace it; [`locate_adb`] uses the real process.
pub struct LocateEnv {
    pub var: Box<VarFn>,
    /// Directory of the running executable.
    pub exe_dir: Option<PathBuf>,
}

impl LocateEnv {
    pub fn process() -> Self {
        Self {
            var: Box::new(|k| std::env::var_os(k)),
            exe_dir: std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf)),
        }
    }
}

/// `RUSTYDECK_ADB`, then `<ANDROID_HOME | ANDROID_SDK_ROOT>/platform-tools`, then next to the agent, then `PATH`.
/// Only existing files count. `None` when adb is not installed.
pub fn locate_adb_in(env: &LocateEnv) -> Option<PathBuf> {
    let from_env = (env.var)("RUSTYDECK_ADB")
        .map(PathBuf::from)
        .filter(|p| p.is_file());
    let from_sdk = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .filter_map(|k| (env.var)(k))
        .map(|root| PathBuf::from(root).join("platform-tools").join(ADB_EXE))
        .find(|p| p.is_file());
    let beside = env
        .exe_dir
        .as_ref()
        .map(|d| d.join(ADB_EXE))
        .filter(|p| p.is_file());
    let on_path = || {
        (env.var)("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|d| d.join(ADB_EXE))
                .find(|p| p.is_file())
        })
    };
    from_env.or(from_sdk).or(beside).or_else(on_path)
}

/// [`locate_adb_in`] on the real process environment.
pub fn locate_adb() -> Option<PathBuf> {
    locate_adb_in(&LocateEnv::process())
}

fn is_local(addr: &str) -> bool {
    addr.parse::<SocketAddr>()
        .is_ok_and(|a| a.ip().is_loopback())
}

/// What [`ServerGuard::ensure`] found or did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerStatus {
    /// The adb server answered; nothing was started.
    Running,
    /// The server refused connections, `adb start-server` ran and the server now answers.
    Started,
    /// The server is down and adb is not installed.
    Missing,
    /// The server is down, but `start-server` ran less than the minimum interval ago.
    Throttled,
    /// `start-server` ran (or could not run) and the server still does not answer.
    Failed(String),
}

type StartFuture = Pin<Box<dyn Future<Output = Result<(), AdbError>> + Send>>;
type StartFn = dyn Fn(PathBuf) -> StartFuture + Send + Sync;
type LocateFn = dyn Fn() -> Option<PathBuf> + Send + Sync;

/// Minimum time between two `adb start-server` runs.
pub const START_INTERVAL: Duration = Duration::from_secs(30);
const START_TIMEOUT: Duration = Duration::from_secs(20);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Starts the adb server when it is down (a reboot leaves none), at most once per interval.
pub struct ServerGuard {
    addr: String,
    interval: Duration,
    locate: Arc<LocateFn>,
    start: Arc<StartFn>,
    last_start: Mutex<Option<Instant>>,
}

/// `adb start-server` through the shared bounded runner (no shell, no console window).
async fn start_server_exe(adb: PathBuf) -> Result<(), AdbError> {
    let out = run_adb_exe(&adb, &["start-server"], START_TIMEOUT, 16 * 1024).await?;
    if out.code == Some(0) {
        Ok(())
    } else {
        let tail: String = out.stderr.trim().chars().take(200).collect();
        Err(AdbError::Fail(format!(
            "adb start-server exited with {:?}: {tail}",
            out.code
        )))
    }
}

impl ServerGuard {
    pub fn new(addr: impl Into<String>) -> Self {
        Self::with_hooks(
            addr,
            START_INTERVAL,
            Arc::new(locate_adb),
            Arc::new(|adb| Box::pin(start_server_exe(adb))),
        )
    }

    /// Replace the executable lookup and the start action (tests, and the interval).
    pub fn with_hooks(
        addr: impl Into<String>,
        interval: Duration,
        locate: Arc<LocateFn>,
        start: Arc<StartFn>,
    ) -> Self {
        Self {
            addr: addr.into(),
            interval,
            locate,
            start,
            last_start: Mutex::new(None),
        }
    }

    async fn probe(&self) -> Result<(), std::io::Error> {
        match tokio::time::timeout(PROBE_TIMEOUT, TcpStream::connect(&self.addr)).await {
            Ok(r) => r.map(drop),
            Err(_) => Err(std::io::ErrorKind::TimedOut.into()),
        }
    }

    /// Check the server and start it when the connection is refused. Anything other than a refusal (a timeout, an
    /// unparseable address) is left to the caller's own connect error.
    pub async fn ensure(&self) -> ServerStatus {
        match self.probe().await {
            Ok(()) => return ServerStatus::Running,
            Err(e) if e.kind() != std::io::ErrorKind::ConnectionRefused => {
                return ServerStatus::Running;
            }
            Err(_) => {}
        }
        // Never start a server for a non-local address.
        if !is_local(&self.addr) {
            return ServerStatus::Running;
        }
        let Some(adb) = (self.locate)() else {
            return ServerStatus::Missing;
        };
        {
            let mut last = self
                .last_start
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if last.is_some_and(|t| t.elapsed() < self.interval) {
                return ServerStatus::Throttled;
            }
            *last = Some(Instant::now());
        }
        tracing::info!("adb server is not running; starting it");
        if let Err(e) = (self.start)(adb).await {
            return ServerStatus::Failed(e.to_string());
        }
        match self.probe().await {
            Ok(()) => ServerStatus::Started,
            Err(e) => ServerStatus::Failed(format!("adb server does not answer: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;

    async fn free_addr() -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        l.local_addr().unwrap().to_string()
    }

    fn guard(addr: &str, interval: Duration, found: bool, starts: Arc<AtomicUsize>) -> ServerGuard {
        let a = addr.to_owned();
        ServerGuard::with_hooks(
            addr,
            interval,
            Arc::new(move || found.then(|| PathBuf::from("adb"))),
            Arc::new(move |_| {
                starts.fetch_add(1, Ordering::SeqCst);
                let a = a.clone();
                Box::pin(async move {
                    // The "adb server" starts listening and stays up for the test.
                    let l = TcpListener::bind(&a).await.map_err(AdbError::from)?;
                    tokio::spawn(async move {
                        loop {
                            let _ = l.accept().await;
                        }
                    });
                    Ok(())
                })
            }),
        )
    }

    #[tokio::test]
    async fn running_server_is_left_alone() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let starts = Arc::new(AtomicUsize::new(0));
        let g = guard(
            &l.local_addr().unwrap().to_string(),
            START_INTERVAL,
            true,
            starts.clone(),
        );
        assert_eq!(g.ensure().await, ServerStatus::Running);
        assert_eq!(starts.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn refused_then_started() {
        let addr = free_addr().await;
        let starts = Arc::new(AtomicUsize::new(0));
        let g = guard(&addr, START_INTERVAL, true, starts.clone());
        assert_eq!(g.ensure().await, ServerStatus::Started);
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        assert_eq!(g.ensure().await, ServerStatus::Running);
        assert_eq!(starts.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn adb_missing_starts_nothing() {
        let addr = free_addr().await;
        let starts = Arc::new(AtomicUsize::new(0));
        let g = guard(&addr, START_INTERVAL, false, starts.clone());
        assert_eq!(g.ensure().await, ServerStatus::Missing);
        assert_eq!(g.ensure().await, ServerStatus::Missing);
        assert_eq!(starts.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn start_attempts_are_rate_limited() {
        let addr = free_addr().await;
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        // A start that "succeeds" but leaves the server down.
        let g = ServerGuard::with_hooks(
            addr,
            Duration::from_secs(30),
            Arc::new(|| Some(PathBuf::from("adb"))),
            Arc::new(move |_| {
                c.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Ok(()) })
            }),
        );
        assert!(matches!(g.ensure().await, ServerStatus::Failed(_)));
        assert_eq!(g.ensure().await, ServerStatus::Throttled);
        assert_eq!(g.ensure().await, ServerStatus::Throttled);
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn start_may_run_again_after_the_interval() {
        let addr = free_addr().await;
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        let g = ServerGuard::with_hooks(
            addr,
            Duration::ZERO,
            Arc::new(|| Some(PathBuf::from("adb"))),
            Arc::new(move |_| {
                c.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Err(AdbError::Fail("boom".into())) })
            }),
        );
        assert!(matches!(g.ensure().await, ServerStatus::Failed(m) if m.contains("boom")));
        assert!(matches!(g.ensure().await, ServerStatus::Failed(_)));
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn only_loopback_servers_are_started() {
        assert!(is_local("127.0.0.1:5037"));
        assert!(is_local("[::1]:5037"));
        assert!(!is_local("192.0.2.1:5037"));
        assert!(!is_local("adb.example:5037"));
    }

    #[test]
    fn locate_order() {
        let dir = tempfile::tempdir().unwrap();
        let mk = |sub: &str| {
            let d = dir.path().join(sub);
            std::fs::create_dir_all(&d).unwrap();
            let f = d.join(ADB_EXE);
            std::fs::write(&f, b"x").unwrap();
            f
        };
        let explicit = mk("explicit");
        let sdk_exe = {
            let d = dir.path().join("sdk").join("platform-tools");
            std::fs::create_dir_all(&d).unwrap();
            let f = d.join(ADB_EXE);
            std::fs::write(&f, b"x").unwrap();
            f
        };
        let beside_dir = dir.path().join("beside");
        let beside = mk("beside");
        let path_dir = dir.path().join("onpath");
        let on_path = mk("onpath");
        let sdk_root = dir.path().join("sdk");

        let env = |vars: Vec<(&'static str, OsString)>, exe_dir: Option<PathBuf>| LocateEnv {
            var: Box::new(move |k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone())),
            exe_dir,
        };
        let path_var = std::env::join_paths([path_dir]).unwrap();
        let all = || {
            vec![
                ("RUSTYDECK_ADB", explicit.clone().into_os_string()),
                ("ANDROID_HOME", sdk_root.clone().into_os_string()),
                ("PATH", path_var.clone()),
            ]
        };
        assert_eq!(
            locate_adb_in(&env(all(), Some(beside_dir.clone()))),
            Some(explicit.clone())
        );
        let mut v = all();
        v.remove(0);
        assert_eq!(
            locate_adb_in(&env(v, Some(beside_dir.clone()))),
            Some(sdk_exe)
        );
        let v = vec![("PATH", path_var.clone())];
        assert_eq!(
            locate_adb_in(&env(v.clone(), Some(beside_dir))),
            Some(beside)
        );
        assert_eq!(locate_adb_in(&env(v.clone(), None)), Some(on_path));
        // Set but pointing nowhere: skipped, not trusted.
        let bad = vec![("RUSTYDECK_ADB", OsString::from("/no/such/adb"))];
        assert_eq!(locate_adb_in(&env(bad, None)), None);
    }
}

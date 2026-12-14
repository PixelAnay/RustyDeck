//! First-run helpers behind `/api/onboarding/*` (BLUEPRINT 14.3, TODO M4.9).
//!
//! Only the local listener has these routes (see `server::local_router_with_editor`), behind the session
//! cookie or bearer token, the Host pin and the Origin check. The browser sends a serial and nothing else: the
//! APK path comes from the agent's own start-up options, and the serial must belong to a phone that the device
//! loop currently lists as ready (`devices.usb`, state `device`). Installs are rate limited and run one at a time.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::future::BoxFuture;
use rd_adb::{AdbError, InstallError};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::server::AppState;
use crate::usb::DEVICES_TOPIC;

/// File name looked up next to the agent executable when `--apk` is not given.
pub const BUNDLED_APK: &str = "rustydeck.apk";
/// Install attempts allowed per [`WINDOW`].
const MAX_ATTEMPTS: usize = 5;
const WINDOW: Duration = Duration::from_secs(60);
const MAX_SERIAL_LEN: usize = 64;
/// The request body is `{"serial": "..."}`.
pub const MAX_BODY: usize = 1024;

/// Installs an APK on one phone. The real one runs `adb install`; tests replace it.
pub trait AppInstaller: Send + Sync {
    fn install<'a>(
        &'a self,
        serial: &'a str,
        apk: &'a Path,
    ) -> BoxFuture<'a, Result<(), InstallError>>;
}

/// Runs `adb -s <serial> install -r <apk>` through the shared bounded runner.
pub struct AdbExeInstaller {
    adb: PathBuf,
}

impl AdbExeInstaller {
    pub fn new(adb: impl Into<PathBuf>) -> Self {
        Self { adb: adb.into() }
    }

    /// `RUSTYDECK_ADB`, then `<ANDROID_HOME>/platform-tools`, then next to the agent, then `adb` on `PATH`.
    pub fn discover() -> Self {
        let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
        let from_env = std::env::var_os("RUSTYDECK_ADB")
            .map(PathBuf::from)
            .filter(|p| p.is_file());
        let from_sdk = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|root| PathBuf::from(root).join("platform-tools").join(exe))
            .find(|p| p.is_file());
        let beside = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(exe)))
            .filter(|p| p.is_file());
        Self::new(
            from_env
                .or(from_sdk)
                .or(beside)
                .unwrap_or_else(|| PathBuf::from(exe)),
        )
    }
}

impl AppInstaller for AdbExeInstaller {
    fn install<'a>(
        &'a self,
        serial: &'a str,
        apk: &'a Path,
    ) -> BoxFuture<'a, Result<(), InstallError>> {
        Box::pin(rd_adb::install_apk(&self.adb, serial, apk))
    }
}

/// At most [`MAX_ATTEMPTS`] attempts per [`WINDOW`]. The clock is a parameter so tests need no sleeping.
#[derive(Debug, Default)]
pub struct RateLimiter {
    hits: VecDeque<Instant>,
}

impl RateLimiter {
    /// `Ok` records the attempt. `Err` holds how long to wait.
    pub fn check(&mut self, now: Instant) -> Result<(), Duration> {
        while self
            .hits
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= WINDOW)
        {
            self.hits.pop_front();
        }
        if self.hits.len() >= MAX_ATTEMPTS {
            let oldest = self.hits.front().copied().unwrap_or(now);
            return Err(WINDOW.saturating_sub(now.saturating_duration_since(oldest)));
        }
        self.hits.push_back(now);
        Ok(())
    }
}

/// State of the onboarding endpoints. Kept in [`AppState`] behind an `Arc`.
pub struct Onboarding {
    installer: Arc<dyn AppInstaller>,
    /// From `--apk`. Falls back to `<exe dir>/rustydeck.apk`.
    apk: Option<PathBuf>,
    limiter: Mutex<RateLimiter>,
    /// One install at a time: a second request while one runs is refused, not queued.
    running: tokio::sync::Semaphore,
}

impl Onboarding {
    pub fn new(installer: Arc<dyn AppInstaller>, apk: Option<PathBuf>) -> Self {
        Self {
            installer,
            apk,
            limiter: Mutex::new(RateLimiter::default()),
            running: tokio::sync::Semaphore::new(1),
        }
    }

    /// The APK to install, when the file exists. The path is absolute so it can never read as an adb option.
    pub fn apk_path(&self) -> Option<PathBuf> {
        let candidate = self.apk.clone().or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join(BUNDLED_APK)))
        })?;
        let abs = std::path::absolute(candidate).ok()?;
        abs.is_file().then_some(abs)
    }
}

/// Why an onboarding request failed. The code is stable and the editor maps it to text and a next action.
#[derive(Debug, PartialEq, Eq)]
pub enum OnboardingError {
    Unavailable,
    BadRequest,
    InvalidSerial,
    UnknownDevice,
    DeviceNotReady(String),
    ApkMissing,
    AdbMissing,
    RateLimited(Duration),
    Busy,
    InstallFailed(String),
    AdbFailed,
    Timeout,
}

impl OnboardingError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "onboarding_unavailable",
            Self::BadRequest => "bad_request",
            Self::InvalidSerial => "invalid_serial",
            Self::UnknownDevice => "unknown_device",
            Self::DeviceNotReady(_) => "device_not_ready",
            Self::ApkMissing => "apk_missing",
            Self::AdbMissing => "adb_missing",
            Self::RateLimited(_) => "rate_limited",
            Self::Busy => "busy",
            Self::InstallFailed(_) => "install_failed",
            Self::AdbFailed => "adb_error",
            Self::Timeout => "install_timeout",
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            Self::Unavailable | Self::ApkMissing | Self::AdbMissing => {
                StatusCode::SERVICE_UNAVAILABLE
            }
            Self::BadRequest | Self::InvalidSerial => StatusCode::BAD_REQUEST,
            Self::UnknownDevice => StatusCode::NOT_FOUND,
            Self::DeviceNotReady(_) | Self::Busy => StatusCode::CONFLICT,
            Self::RateLimited(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::InstallFailed(_) | Self::AdbFailed => StatusCode::BAD_GATEWAY,
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
        }
    }

    /// Plain words for logs and for clients that show the text as is. No paths, no serials.
    pub fn message(&self) -> &'static str {
        match self {
            Self::Unavailable => "Setup helpers are not available in this run of the agent.",
            Self::BadRequest => "The request body must be {\"serial\": \"...\"}.",
            Self::InvalidSerial => "The phone serial has characters that adb never uses.",
            Self::UnknownDevice => "No phone with that serial is connected.",
            Self::DeviceNotReady(_) => "The phone is connected but not ready. Authorize USB debugging on it first.",
            Self::ApkMissing => "The app package was not found. Put rustydeck.apk next to the agent or start the agent with --apk <file>.",
            Self::AdbMissing => "adb was not found. Install Android platform-tools or set RUSTYDECK_ADB.",
            Self::RateLimited(_) => "Too many install attempts. Wait a minute and try again.",
            Self::Busy => "An install is already running.",
            Self::InstallFailed(_) => "The phone refused the install.",
            Self::AdbFailed => "adb failed while installing.",
            Self::Timeout => "The install took too long and was stopped.",
        }
    }
}

impl IntoResponse for OnboardingError {
    fn into_response(self) -> Response {
        let mut body = json!({ "error": self.code(), "message": self.message() });
        match &self {
            Self::DeviceNotReady(state) => body["state"] = Value::String(state.clone()),
            Self::InstallFailed(reason) => body["reason"] = Value::String(reason.clone()),
            Self::RateLimited(wait) => body["retryAfterSecs"] = json!(wait.as_secs().max(1)),
            _ => {}
        }
        let mut res = (self.status(), Json(body)).into_response();
        if let Self::RateLimited(wait) = &self {
            if let Ok(v) = HeaderValue::from_str(&wait.as_secs().max(1).to_string()) {
                res.headers_mut().insert(header::RETRY_AFTER, v);
            }
        }
        res
    }
}

#[derive(Deserialize)]
struct InstallBody {
    serial: String,
}

/// adb serials are letters, digits and `. _ - : @` (network devices look like `192.168.1.5:5555`).
fn valid_serial(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_SERIAL_LEN
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':' | b'@'))
}

/// The state the device loop last published for `serial`, or `None` when the phone is not listed.
fn tracked_state(st: &AppState, serial: &str) -> Option<String> {
    let (_, list) = st.hub.snapshot(DEVICES_TOPIC)?;
    list.as_array()?
        .iter()
        .find(|d| d.get("serial").and_then(Value::as_str) == Some(serial))
        .map(|d| {
            d.get("state")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_owned()
        })
}

fn map_install_error(e: &InstallError) -> OnboardingError {
    match e {
        InstallError::Rejected { code } => OnboardingError::InstallFailed(code.clone()),
        InstallError::Unexpected { .. } => OnboardingError::InstallFailed("unexpected".into()),
        InstallError::Adb(AdbError::Spawn(_)) => OnboardingError::AdbMissing,
        InstallError::Adb(AdbError::Timeout(_)) => OnboardingError::Timeout,
        InstallError::Adb(_) => OnboardingError::AdbFailed,
    }
}

/// `GET /api/onboarding/status`: whether the app package is there to install.
pub async fn status(State(st): State<AppState>) -> Response {
    let Some(ob) = st.onboarding.clone() else {
        return OnboardingError::Unavailable.into_response();
    };
    Json(json!({ "apkAvailable": ob.apk_path().is_some() })).into_response()
}

/// `POST /api/onboarding/install-app` with `{"serial": "<serial>"}`.
pub async fn install_app(State(st): State<AppState>, body: Bytes) -> Response {
    match run_install(&st, &body).await {
        Ok(serial_ok) => Json(json!({ "installed": true, "serial": serial_ok })).into_response(),
        Err(e) => {
            tracing::info!(code = e.code(), "app install request refused or failed");
            e.into_response()
        }
    }
}

async fn run_install(st: &AppState, body: &[u8]) -> Result<String, OnboardingError> {
    let ob = st.onboarding.clone().ok_or(OnboardingError::Unavailable)?;
    let InstallBody { serial } =
        serde_json::from_slice(body).map_err(|_| OnboardingError::BadRequest)?;
    if !valid_serial(&serial) {
        return Err(OnboardingError::InvalidSerial);
    }
    match tracked_state(st, &serial) {
        None => return Err(OnboardingError::UnknownDevice),
        Some(s) if s != "device" => return Err(OnboardingError::DeviceNotReady(s)),
        Some(_) => {}
    }
    let apk = ob.apk_path().ok_or(OnboardingError::ApkMissing)?;
    let permit = ob
        .running
        .try_acquire()
        .map_err(|_| OnboardingError::Busy)?;
    ob.limiter
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .check(Instant::now())
        .map_err(OnboardingError::RateLimited)?;
    let result = ob.installer.install(&serial, &apk).await;
    drop(permit);
    match result {
        Ok(()) => {
            tracing::info!("app installed on a phone");
            Ok(serial)
        }
        Err(e) => {
            tracing::warn!(error = %e, "app install failed");
            Err(map_install_error(&e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serial_rules() {
        assert!(valid_serial("ZY22ABCD"));
        assert!(valid_serial("192.168.1.5:5555"));
        assert!(valid_serial("emulator-5554"));
        assert!(!valid_serial(""));
        assert!(!valid_serial("-s"));
        assert!(!valid_serial("a b"));
        assert!(!valid_serial("a;b"));
        assert!(!valid_serial("a\"b"));
        assert!(!valid_serial(&"a".repeat(MAX_SERIAL_LEN + 1)));
    }

    #[test]
    fn limiter_allows_five_per_minute_then_waits() {
        let mut l = RateLimiter::default();
        let t0 = Instant::now();
        for i in 0..MAX_ATTEMPTS {
            assert!(l.check(t0 + Duration::from_secs(i as u64)).is_ok());
        }
        let wait = l.check(t0 + Duration::from_secs(10)).unwrap_err();
        assert_eq!(wait, Duration::from_secs(50));
        // The oldest attempt leaves the window after 60 s.
        assert!(l.check(t0 + Duration::from_secs(60)).is_ok());
    }

    #[test]
    fn errors_have_distinct_codes_and_no_em_dash() {
        let all = [
            OnboardingError::Unavailable,
            OnboardingError::BadRequest,
            OnboardingError::InvalidSerial,
            OnboardingError::UnknownDevice,
            OnboardingError::DeviceNotReady("unauthorized".into()),
            OnboardingError::ApkMissing,
            OnboardingError::AdbMissing,
            OnboardingError::RateLimited(Duration::from_secs(5)),
            OnboardingError::Busy,
            OnboardingError::InstallFailed("X".into()),
            OnboardingError::AdbFailed,
            OnboardingError::Timeout,
        ];
        let mut codes: Vec<_> = all.iter().map(OnboardingError::code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
        for e in &all {
            assert!(!e.message().contains('\u{2014}'));
        }
    }
}

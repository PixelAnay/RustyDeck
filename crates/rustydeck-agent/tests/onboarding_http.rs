//! M4.9: `POST /api/onboarding/install-app` and `GET /api/onboarding/status` on the loopback router, with the
//! device list coming from the real device loop running against a fake adb server.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use futures_util::future::BoxFuture;
use rd_adb::{AdbClient, AdbError, InstallError, QuirkTable, ServerGuard};
use rustydeck_agent::actions::{Actions, StubExecutor};
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::logging::LogRing;
use rustydeck_agent::onboarding::{AppInstaller, Onboarding};
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
use rustydeck_agent::usb::{DeviceContext, DeviceKeys, DEVICES_TOPIC};
use serde_json::{json, Value};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

mod usb_support;
use usb_support::FakeAdb;

const PORT: u16 = 47600;
const HOST: &str = "127.0.0.1:47600";
const TOKEN: &str = "test-token";
const FP: &str = "abababababababababababababababababababababababababababababababab";
const READY: &str = "PH1\tdevice usb:1 product:p model:Pixel_7 transport_id:1\n";
const UNAUTH: &str = "PH2\tunauthorized usb:2 transport_id:2\n";

#[derive(Clone)]
enum Outcome {
    Ok,
    Rejected(&'static str),
    NoAdb,
}

struct FakeInstaller {
    calls: Mutex<Vec<(String, PathBuf)>>,
    outcome: Mutex<Outcome>,
    entered: Notify,
    /// When set, `install` waits for this before it answers.
    gate: Option<Arc<Notify>>,
    started: AtomicBool,
}

impl FakeInstaller {
    fn new(outcome: Outcome, gate: Option<Arc<Notify>>) -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            outcome: Mutex::new(outcome),
            entered: Notify::new(),
            gate,
            started: AtomicBool::new(false),
        })
    }

    fn calls(&self) -> Vec<(String, PathBuf)> {
        self.calls.lock().unwrap().clone()
    }
}

impl AppInstaller for FakeInstaller {
    fn install<'a>(
        &'a self,
        serial: &'a str,
        apk: &'a Path,
    ) -> BoxFuture<'a, Result<(), InstallError>> {
        Box::pin(async move {
            self.calls
                .lock()
                .unwrap()
                .push((serial.to_owned(), apk.to_owned()));
            self.started.store(true, Ordering::SeqCst);
            self.entered.notify_one();
            if let Some(g) = &self.gate {
                g.notified().await;
            }
            let outcome = self.outcome.lock().unwrap().clone();
            match outcome {
                Outcome::Ok => Ok(()),
                Outcome::Rejected(code) => Err(InstallError::Rejected { code: code.into() }),
                Outcome::NoAdb => Err(InstallError::Adb(AdbError::Spawn("adb".into()))),
            }
        })
    }
}

struct Rig {
    app: Router,
    hub: Arc<Hub>,
    adb: FakeAdb,
    installer: Arc<FakeInstaller>,
    cancel: CancellationToken,
    task: tokio::task::JoinHandle<()>,
    apk: Option<PathBuf>,
    _dir: tempfile::TempDir,
}

async fn rig_with(list: &str, outcome: Outcome, gate: Option<Arc<Notify>>, with_apk: bool) -> Rig {
    let dir = tempfile::tempdir().expect("dir");
    let apk = with_apk.then(|| {
        let p = dir.path().join("rustydeck.apk");
        std::fs::write(&p, b"apk").expect("apk");
        p
    });
    let adb = FakeAdb::start(list).await;
    let hub = Arc::new(Hub::new());
    let ctx = DeviceContext {
        adb: AdbClient::new(adb.addr.clone()),
        server: Arc::new(ServerGuard::new(adb.addr.clone())),
        hub: hub.clone(),
        keys: Arc::new(DeviceKeys::new()),
        quirks: QuirkTable::builtin(),
        fingerprint: FP.into(),
        device_port: 47600,
        usb_port: 51234,
        recheck_every: Duration::from_millis(100),
    };
    let cancel = CancellationToken::new();
    let c = cancel.clone();
    let task = tokio::spawn(async move {
        let _ = rustydeck_agent::usb::devices_run(ctx, c).await;
    });
    let installer = FakeInstaller::new(outcome, gate);
    let state = AppState::new(
        hub.clone(),
        Supervisor::new(),
        Arc::new(LocalAuth::with_token(TOKEN.into())),
        LogRing::default(),
    )
    .with_actions(Arc::new(Actions::new(Arc::new(StubExecutor))))
    .with_onboarding(Arc::new(Onboarding::new(installer.clone(), apk.clone())));
    let app = server::local_router(state, std::env::temp_dir(), PORT);
    Rig {
        app,
        hub,
        adb,
        installer,
        cancel,
        task,
        apk,
        _dir: dir,
    }
}

async fn rig(list: &str) -> Rig {
    rig_with(list, Outcome::Ok, None, true).await
}

impl Rig {
    async fn listed(&self, serial: &str) {
        for _ in 0..100 {
            let found = self
                .hub
                .snapshot(DEVICES_TOPIC)
                .and_then(|(_, v)| v.as_array().cloned())
                .is_some_and(|a| a.iter().any(|d| d["serial"] == serial));
            if found {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{serial} never listed");
    }

    async fn stop(self) {
        self.cancel.cancel();
        let _ = self.task.await;
        let _ = &self.adb;
    }
}

fn request(
    method: Method,
    path: &str,
    body: Option<&Value>,
    tweak: impl FnOnce(axum::http::request::Builder) -> axum::http::request::Builder,
) -> Request<Body> {
    let b = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, HOST);
    let b = tweak(b);
    match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string())),
        None => b.body(Body::empty()),
    }
    .expect("request")
}

fn authed(b: axum::http::request::Builder) -> axum::http::request::Builder {
    b.header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, Value) {
    let res = app.clone().oneshot(req).await.expect("response");
    let status = res.status();
    let headers = res.headers().clone();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .expect("body");
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, value)
}

async fn install(app: &Router, serial: &str) -> (StatusCode, axum::http::HeaderMap, Value) {
    send(
        app,
        request(
            Method::POST,
            "/api/onboarding/install-app",
            Some(&json!({ "serial": serial })),
            authed,
        ),
    )
    .await
}

#[tokio::test]
async fn tracked_ready_serial_is_installed() {
    let r = rig(READY).await;
    r.listed("PH1").await;
    let (status, _, body) = install(&r.app, "PH1").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["installed"], true);
    assert_eq!(body["serial"], "PH1");
    let calls = r.installer.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "PH1");
    // The path comes from the agent's own setting, never from the request.
    assert_eq!(calls[0].1, r.apk.clone().unwrap());
    r.stop().await;
}

#[tokio::test]
async fn unauthorized_phone_is_refused_with_its_state() {
    let r = rig(UNAUTH).await;
    r.listed("PH2").await;
    let (status, _, body) = install(&r.app, "PH2").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"], "device_not_ready");
    assert_eq!(body["state"], "unauthorized");
    assert_eq!(r.installer.calls().len(), 0);
    r.stop().await;
}

#[tokio::test]
async fn unknown_and_malformed_serials_are_refused_before_adb() {
    let r = rig(READY).await;
    r.listed("PH1").await;
    let (s, _, b) = install(&r.app, "NOPE").await;
    assert_eq!(
        (s, b["error"].as_str()),
        (StatusCode::NOT_FOUND, Some("unknown_device"))
    );
    for bad in ["-e", "a b", "x;y", ""] {
        let (s, _, b) = install(&r.app, bad).await;
        assert_eq!(
            (s, b["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some("invalid_serial")),
            "{bad:?}"
        );
    }
    for raw in ["not json", "{}", "{\"serial\":5}"] {
        let req = request(Method::POST, "/api/onboarding/install-app", None, authed);
        let (parts, _) = req.into_parts();
        let req = Request::from_parts(parts, Body::from(raw));
        let (s, _, b) = send(&r.app, req).await;
        assert_eq!(
            (s, b["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some("bad_request")),
            "{raw}"
        );
    }
    assert_eq!(r.installer.calls().len(), 0);
    r.stop().await;
}

#[tokio::test]
async fn a_path_in_the_body_is_ignored() {
    let r = rig(READY).await;
    r.listed("PH1").await;
    let body = json!({ "serial": "PH1", "apk": "C:\\evil.apk", "path": "/tmp/x" });
    let (s, _, _) = send(
        &r.app,
        request(
            Method::POST,
            "/api/onboarding/install-app",
            Some(&body),
            authed,
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r.installer.calls()[0].1, r.apk.clone().unwrap());
    r.stop().await;
}

#[tokio::test]
async fn needs_auth_and_a_same_origin_request() {
    let r = rig(READY).await;
    r.listed("PH1").await;
    let body = json!({ "serial": "PH1" });
    let path = "/api/onboarding/install-app";

    let (s, _, _) = send(&r.app, request(Method::POST, path, Some(&body), |b| b)).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, _) = send(
        &r.app,
        request(Method::POST, path, Some(&body), |b| {
            b.header(header::AUTHORIZATION, "Bearer wrong")
        }),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, _) = send(
        &r.app,
        request(Method::GET, "/api/onboarding/status", None, |b| b),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (s, _, _) = send(
        &r.app,
        request(Method::POST, path, Some(&body), |b| {
            authed(b).header(header::ORIGIN, "http://evil.example")
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = send(
        &r.app,
        request(Method::POST, path, Some(&body), |b| {
            authed(b).header("sec-fetch-site", "cross-site")
        }),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // A foreign Host (DNS rebinding) is refused before auth.
    let req = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(header::HOST, "evil.example:47600")
        .header(header::AUTHORIZATION, format!("Bearer {TOKEN}"))
        .body(Body::from(body.to_string()))
        .unwrap();
    let (s, _, _) = send(&r.app, req).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    assert_eq!(
        r.installer.calls().len(),
        0,
        "nothing may reach the installer"
    );
    // The same request with a matching Origin works.
    let (s, _, _) = send(
        &r.app,
        request(Method::POST, path, Some(&body), |b| {
            authed(b).header(header::ORIGIN, format!("http://{HOST}"))
        }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    r.stop().await;
}

#[tokio::test]
async fn installer_failures_have_typed_errors() {
    let r = rig_with(
        READY,
        Outcome::Rejected("INSTALL_FAILED_VERSION_DOWNGRADE"),
        None,
        true,
    )
    .await;
    r.listed("PH1").await;
    let (s, _, b) = install(&r.app, "PH1").await;
    assert_eq!(s, StatusCode::BAD_GATEWAY);
    assert_eq!(b["error"], "install_failed");
    assert_eq!(b["reason"], "INSTALL_FAILED_VERSION_DOWNGRADE");
    r.stop().await;

    let r = rig_with(READY, Outcome::NoAdb, None, true).await;
    r.listed("PH1").await;
    let (s, _, b) = install(&r.app, "PH1").await;
    assert_eq!(
        (s, b["error"].as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("adb_missing"))
    );
    r.stop().await;
}

#[tokio::test]
async fn missing_apk_is_reported_by_status_and_install() {
    let r = rig_with(READY, Outcome::Ok, None, false).await;
    r.listed("PH1").await;
    let (s, _, b) = send(
        &r.app,
        request(Method::GET, "/api/onboarding/status", None, authed),
    )
    .await;
    assert_eq!(
        (s, b["apkAvailable"].clone()),
        (StatusCode::OK, json!(false))
    );
    let (s, _, b) = install(&r.app, "PH1").await;
    assert_eq!(
        (s, b["error"].as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("apk_missing"))
    );
    assert_eq!(r.installer.calls().len(), 0);
    r.stop().await;

    let r = rig(READY).await;
    let (_, _, b) = send(
        &r.app,
        request(Method::GET, "/api/onboarding/status", None, authed),
    )
    .await;
    assert_eq!(b["apkAvailable"], true);
    r.stop().await;
}

#[tokio::test]
async fn attempts_are_rate_limited() {
    let r = rig(READY).await;
    r.listed("PH1").await;
    for i in 0..5 {
        let (s, _, _) = install(&r.app, "PH1").await;
        assert_eq!(s, StatusCode::OK, "attempt {i}");
    }
    let (s, h, b) = install(&r.app, "PH1").await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(b["error"], "rate_limited");
    assert!(h.get(header::RETRY_AFTER).is_some());
    assert_eq!(r.installer.calls().len(), 5);
    r.stop().await;
}

#[tokio::test]
async fn only_one_install_runs_at_a_time() {
    let gate = Arc::new(Notify::new());
    let r = rig_with(READY, Outcome::Ok, Some(gate.clone()), true).await;
    r.listed("PH1").await;
    let app = r.app.clone();
    let first = tokio::spawn(async move { install(&app, "PH1").await });
    r.installer.entered.notified().await;
    let (s, _, b) = install(&r.app, "PH1").await;
    assert_eq!(
        (s, b["error"].as_str()),
        (StatusCode::CONFLICT, Some("busy"))
    );
    gate.notify_one();
    let (s, _, _) = first.await.unwrap();
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r.installer.calls().len(), 1);
    r.stop().await;
}

#[tokio::test]
async fn a_phone_that_disappears_is_unknown() {
    let r = rig(READY).await;
    r.listed("PH1").await;
    r.adb.set_devices("");
    for _ in 0..100 {
        let gone = r
            .hub
            .snapshot(DEVICES_TOPIC)
            .and_then(|(_, v)| v.as_array().map(Vec::is_empty))
            .unwrap_or(false);
        if gone {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let (s, _, b) = install(&r.app, "PH1").await;
    assert_eq!(
        (s, b["error"].as_str()),
        (StatusCode::NOT_FOUND, Some("unknown_device"))
    );
    r.stop().await;
}

#[tokio::test]
async fn without_onboarding_configured_the_routes_answer_503() {
    let state = AppState::new(
        Arc::new(Hub::new()),
        Supervisor::new(),
        Arc::new(LocalAuth::with_token(TOKEN.into())),
        LogRing::default(),
    );
    let app = server::local_router(state, std::env::temp_dir(), PORT);
    let (s, _, b) = install(&app, "PH1").await;
    assert_eq!(
        (s, b["error"].as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Some("onboarding_unavailable")
        )
    );
}

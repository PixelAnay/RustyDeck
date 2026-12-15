//! USB listener and adb device management (BLUEPRINT 8.2, 10.4; TODO M3.4, M3.5).
//!
//! * [`spawn`] binds `127.0.0.1:<port>` (HTTPS, self-signed leaf made once and kept in the config dir), serves
//!   [`usb_router`] (`/ws` and optionally `/asset/<id>`, device key required) and starts the supervised device loop that links phones.
//! * The phone reaches the listener through `adb reverse tcp:<device_port> tcp:<port>` and connects to
//!   `wss://127.0.0.1:<device_port>/ws`, pinning the leaf SHA-256 pushed by [`push_pin`].
//! * The device key travels in the [`KEY_HEADER`] header of the WebSocket upgrade (the native `AgentConnection`
//!   adds it to its `Request` from `PinStore.deviceKey()`); the page never sees it.

mod cert;
mod devices;
mod keys;
mod provision;
mod router;

use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::extract::ws::WebSocket;
use futures_util::future::BoxFuture;
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use rd_adb::{AdbClient, QuirkTable, ServerGuard, DEFAULT_ADB_ADDR};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

pub use cert::{crypto_provider, fingerprint_of, UsbIdentity};
pub use devices::{
    run as devices_run, DeviceContext, DevicesError, STATUS_TOPIC as USB_STATUS_TOPIC,
    TOPIC as DEVICES_TOPIC,
};
pub use keys::DeviceKeys;
pub use provision::{parse_key_reply, push_pin, read_device_key, ProvisionError, APP_PACKAGE};
pub use router::{usb_router, usb_router_full, usb_router_with_assets, KEY_HEADER};

use crate::hub::Hub;
use crate::supervisor::{RestartPolicy, Supervisor, TaskHandle};

/// Port the phone connects to on its own loopback (`Routes.USB_URL` in the Android app).
pub const DEFAULT_DEVICE_PORT: u16 = 47600;
const TLS_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CONNECTIONS: usize = 8;

/// Runs one accepted WebSocket until it ends. Build it from the panel session loop, for example
/// `Arc::new(move |socket| Box::pin(run_session(socket, state.clone())))`.
pub type SessionHandler = Arc<dyn Fn(WebSocket) -> BoxFuture<'static, ()> + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum UsbError {
    #[error("certificate: {0}")]
    Cert(String),
    #[error("io: {0}")]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone)]
pub struct UsbConfig {
    /// Where `usb-cert.pem` and `usb-key.pem` live.
    pub config_dir: PathBuf,
    /// Listener port on 127.0.0.1; 0 picks a free one.
    pub port: u16,
    /// Port the phone connects to (adb reverse remote side).
    pub device_port: u16,
    /// adb server address.
    pub adb_addr: String,
    pub quirks: QuirkTable,
    /// Artwork served at `GET /asset/<id>` (device key required). `None` serves no assets.
    pub assets: Option<Arc<crate::platform::AssetStore>>,
    /// Custom fonts served at `GET /asset/font/<id>` (device key required). `None` serves none.
    pub fonts: Option<Arc<crate::fonts::Fonts>>,
}

impl UsbConfig {
    pub fn new(config_dir: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
            port: 0,
            device_port: DEFAULT_DEVICE_PORT,
            adb_addr: DEFAULT_ADB_ADDR.to_owned(),
            quirks: QuirkTable::builtin(),
            assets: None,
            fonts: None,
        }
    }
}

/// Keeps the USB listener and device loop alive; dropping it stops both.
pub struct UsbHandle {
    port: u16,
    fingerprint: String,
    keys: Arc<DeviceKeys>,
    _tasks: [TaskHandle; 2],
}

impl UsbHandle {
    /// The listener's port on 127.0.0.1.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Lowercase hex SHA-256 of the leaf certificate.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn keys(&self) -> &Arc<DeviceKeys> {
        &self.keys
    }
}

/// Start the USB listener and the device loop under `supervisor`.
///
/// ```ignore
/// let usb = usb::spawn(&supervisor, hub.clone(), handler, UsbConfig::new(config_dir)).await?;
/// ```
///
/// `handler` runs each authenticated WebSocket (the same session loop the other listeners use). The returned
/// handle must be kept; the phone list is published on the hub topic [`DEVICES_TOPIC`] (`devices.usb`) as
/// `[{serial, model, state, linked, problem}]`. The adb server itself is reported on [`USB_STATUS_TOPIC`]
/// (`usb.status`, `{adb: "ok"|"starting"|"missing"|"error", detail}`); a down server is started with `adb start-server`
/// at most every 30 s. Fails only when the certificate or the port cannot be set up;
/// a missing adb is retried by the supervisor with backoff.
pub async fn spawn(
    supervisor: &Supervisor,
    hub: Arc<Hub>,
    handler: SessionHandler,
    cfg: UsbConfig,
) -> Result<UsbHandle, UsbError> {
    let identity = Arc::new(UsbIdentity::load_or_create(&cfg.config_dir)?);
    let tls = TlsAcceptor::from(identity.server_config()?);
    let first = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, cfg.port))).await?;
    let port = first.local_addr()?.port();
    let keys = Arc::new(DeviceKeys::new());
    let app = usb_router_full(keys.clone(), handler, cfg.assets.clone(), cfg.fonts.clone());

    let slot = Arc::new(Mutex::new(Some(first)));
    let listener_task = supervisor.spawn("usb-listener", RestartPolicy::default(), {
        let (app, tls) = (app.clone(), tls.clone());
        move |cancel| {
            let (app, tls, slot) = (app.clone(), tls.clone(), slot.clone());
            async move {
                let taken = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
                let listener = match taken {
                    Some(l) => l,
                    None => {
                        TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).await?
                    }
                };
                serve(listener, tls, app, cancel).await;
                Ok::<(), io::Error>(())
            }
        }
    });

    let ctx = DeviceContext {
        adb: AdbClient::new(cfg.adb_addr.clone()),
        server: Arc::new(ServerGuard::new(cfg.adb_addr.clone())),
        hub: hub.clone(),
        keys: keys.clone(),
        quirks: cfg.quirks.clone(),
        fingerprint: identity.fingerprint().to_owned(),
        device_port: cfg.device_port,
        usb_port: port,
        recheck_every: devices::RECHECK_EVERY,
    };
    hub.publish(DEVICES_TOPIC, serde_json::json!([]));
    hub.publish(
        USB_STATUS_TOPIC,
        serde_json::json!({ "adb": "starting", "detail": "" }),
    );
    let policy = RestartPolicy {
        initial: Duration::from_secs(2),
        max: Duration::from_secs(30),
        ..RestartPolicy::default()
    };
    let devices_task = supervisor.spawn("usb-devices", policy, move |cancel| {
        devices::run(ctx.clone(), cancel)
    });

    Ok(UsbHandle {
        port,
        fingerprint: identity.fingerprint().to_owned(),
        keys,
        _tasks: [listener_task, devices_task],
    })
}

/// Accept TLS connections until cancelled. Each connection is bounded by a handshake timeout and the number of
/// connections at once is capped.
async fn serve(
    listener: TcpListener,
    tls: TlsAcceptor,
    app: axum::Router,
    cancel: CancellationToken,
) {
    let permits = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let mut conns = tokio::task::JoinSet::new();
    loop {
        let accepted = tokio::select! {
            () = cancel.cancelled() => break,
            r = listener.accept() => r,
            Some(_) = conns.join_next(), if !conns.is_empty() => continue,
        };
        let (tcp, _) = match accepted {
            Ok(a) => a,
            Err(e) => {
                tracing::warn!("USB accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            tracing::debug!("USB connection refused: too many at once");
            continue;
        };
        let (tls, app, cancel) = (tls.clone(), app.clone(), cancel.clone());
        conns.spawn(async move {
            let _permit = permit;
            let Ok(Ok(stream)) = tokio::time::timeout(TLS_TIMEOUT, tls.accept(tcp)).await else {
                tracing::debug!("USB TLS handshake failed");
                return;
            };
            let conn = hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(stream), TowerToHyperService::new(app))
                .with_upgrades();
            tokio::select! {
                r = conn => {
                    if let Err(e) = r {
                        tracing::debug!("USB connection ended: {e}");
                    }
                }
                () = cancel.cancelled() => {}
            }
        });
    }
    conns.shutdown().await;
}

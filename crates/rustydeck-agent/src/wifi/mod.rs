//! The Wi-Fi listener, started and stopped at runtime (BLUEPRINT 8.1, 8.3; TODO M5.1).
//!
//! [`WifiService::enable`] binds `0.0.0.0:<port>` and serves the LAN router over TLS with the agent's certificate
//! (the fingerprint is the pin the phone stores). Turning it off drops the listener and closes every live LAN
//! session. The preference is saved in `devices.toml` so the listener comes back after a restart.

mod listener;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use axum::Router;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

use crate::pairing::{check_code, Pairing, PairingError};
use crate::supervisor::{RestartPolicy, Supervisor, TaskHandle};
use crate::usb::UsbIdentity;

pub use listener::{MAX_CONNECTIONS, MAX_PER_IP};

pub const DEFAULT_PORT: u16 = 47601;

#[derive(Debug, thiserror::Error)]
pub enum WifiError {
    #[error("Port {port} is already in use on this computer, or cannot be opened ({reason})")]
    Bind { port: u16, reason: String },
    #[error("the Wi-Fi listener is not set up yet")]
    NotReady,
    #[error("certificate: {0}")]
    Cert(String),
    #[error(transparent)]
    Pairing(#[from] PairingError),
}

/// The tasks that exist only while the listener is on. Dropping it stops them all.
struct Running {
    _listener: TaskHandle,
    _mdns: Option<TaskHandle>,
}

pub struct WifiService {
    pairing: Arc<Pairing>,
    identity: Arc<UsbIdentity>,
    supervisor: Supervisor,
    router: OnceLock<Router>,
    bind_ip: IpAddr,
    port: u16,
    /// Port of the running listener, 0 while it is off.
    bound: AtomicU16,
    running: tokio::sync::Mutex<Option<Running>>,
    /// Announce the listener with mDNS while it runs (never on a loopback-only listener).
    advertise: bool,
    last_error: Mutex<Option<String>>,
}

impl WifiService {
    pub fn new(
        pairing: Arc<Pairing>,
        identity: Arc<UsbIdentity>,
        supervisor: Supervisor,
        port: u16,
    ) -> Arc<Self> {
        Self::bound_to(
            pairing,
            identity,
            supervisor,
            IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            port,
        )
    }

    /// Like [`WifiService::new`] on a chosen address (tests use loopback and port 0).
    pub fn bound_to(
        pairing: Arc<Pairing>,
        identity: Arc<UsbIdentity>,
        supervisor: Supervisor,
        bind_ip: IpAddr,
        port: u16,
    ) -> Arc<Self> {
        Arc::new(Self {
            pairing,
            identity,
            supervisor,
            router: OnceLock::new(),
            bind_ip,
            port,
            bound: AtomicU16::new(0),
            running: tokio::sync::Mutex::new(None),
            advertise: !bind_ip.is_loopback(),
            last_error: Mutex::new(None),
        })
    }
    /// Give the service the router to serve. Called once, after the app state exists.
    pub fn set_router(&self, router: Router) {
        let _ = self.router.set(router);
    }

    pub fn is_running(&self) -> bool {
        self.bound.load(Ordering::Relaxed) != 0
    }

    pub fn port(&self) -> u16 {
        match self.bound.load(Ordering::Relaxed) {
            0 => self.port,
            p => p,
        }
    }

    /// Start or stop the listener and remember the choice for the next start.
    pub async fn enable(&self, on: bool) -> Result<(), WifiError> {
        self.apply(on).await?;
        self.pairing.update_wifi(|w| w.enabled = on)?;
        Ok(())
    }

    /// Start or stop the listener without changing the saved preference (`--lan`, startup).
    pub async fn apply(&self, on: bool) -> Result<(), WifiError> {
        let mut running = self.running.lock().await;
        let result = if on {
            self.start_locked(&mut running).await
        } else {
            if running.take().is_some() {
                self.bound.store(0, Ordering::Relaxed);
                tracing::info!("Wi-Fi listener stopped");
            }
            self.pairing.close_all_live();
            Ok(())
        };
        *self
            .last_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner) =
            result.as_ref().err().map(ToString::to_string);
        result
    }

    async fn start_locked(&self, running: &mut Option<Running>) -> Result<(), WifiError> {
        if running.is_some() {
            return Ok(());
        }
        let app = self.router.get().ok_or(WifiError::NotReady)?.clone();
        let tls = TlsAcceptor::from(
            self.identity
                .server_config()
                .map_err(|e| WifiError::Cert(e.to_string()))?,
        );
        let bound = TcpListener::bind(SocketAddr::new(self.bind_ip, self.port))
            .await
            .map_err(|e| WifiError::Bind {
                port: self.port,
                reason: e.to_string(),
            })?;
        let port = bound.local_addr().map_or(self.port, |a| a.port());
        self.pairing.hosts.set_port(port);
        let ip = self.bind_ip;
        let slot = Arc::new(Mutex::new(Some(bound)));
        let handle = self
            .supervisor
            .spawn("wifi-listener", RestartPolicy::default(), {
                move |cancel| {
                    let (app, tls, slot) = (app.clone(), tls.clone(), slot.clone());
                    async move {
                        let taken = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
                        let l = match taken {
                            Some(l) => l,
                            None => TcpListener::bind(SocketAddr::new(ip, port)).await?,
                        };
                        listener::serve(l, tls, app, cancel).await;
                        Ok::<(), std::io::Error>(())
                    }
                }
            });
        let mdns = self.advertise.then(|| {
            let record = crate::mdns::build_record(
                &crate::mdns::computer_name(),
                self.identity.fingerprint(),
                port,
            );
            self.supervisor
                .spawn("mdns-advertise", RestartPolicy::default(), move |cancel| {
                    crate::mdns::advertise(record.clone(), cancel)
                })
        });
        *running = Some(Running {
            _listener: handle,
            _mdns: mdns,
        });
        self.bound.store(port, Ordering::Relaxed);
        tracing::warn!(port, "Wi-Fi listener is on (HTTPS, paired devices only)");
        Ok(())
    }

    pub fn set_browser_panel(&self, on: bool) -> Result<(), WifiError> {
        self.pairing.update_wifi(|w| w.browser_panel = on)?;
        Ok(())
    }

    pub fn set_allowed_hosts(&self, hosts: Vec<String>) -> Result<(), WifiError> {
        self.pairing.update_wifi(|w| w.allowed_hosts = hosts)?;
        Ok(())
    }

    /// The `WifiStatus` JSON (see `pairing` docs).
    pub fn status(&self) -> Value {
        let prefs = self.pairing.wifi_prefs();
        json!({
            "enabled": prefs.enabled,
            "running": self.is_running(),
            "port": self.port(),
            "fingerprint": self.identity.fingerprint(),
            "checkCode": check_code(self.identity.fingerprint()),
            "browserPanel": prefs.browser_panel,
            "hosts": self.pairing.candidate_hosts(),
            "allowedHosts": prefs.allowed_hosts,
            "error": self.last_error.lock().unwrap_or_else(PoisonError::into_inner).clone(),
        })
    }
}

//! TLS accept loop of the Wi-Fi listener. Bounded in connections, per-address connections, handshake time and
//! header read time, so one LAN host cannot hold the listener (BLUEPRINT 8.1).

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::extract::connect_info::ConnectInfo;
use axum::Extension;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

use crate::pairing::codes::ip_key;

const TLS_TIMEOUT: Duration = Duration::from_secs(5);
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_CONNECTIONS: usize = 32;
pub const MAX_PER_IP: usize = 8;

#[derive(Default)]
struct PerIp(Mutex<HashMap<IpAddr, usize>>);

struct IpSlot {
    map: Arc<PerIp>,
    ip: IpAddr,
}

impl PerIp {
    fn take(self: &Arc<Self>, ip: IpAddr) -> Option<IpSlot> {
        let mut m = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let n = m.entry(ip).or_insert(0);
        if *n >= MAX_PER_IP {
            return None;
        }
        *n += 1;
        Some(IpSlot {
            map: Arc::clone(self),
            ip,
        })
    }
}

impl Drop for IpSlot {
    fn drop(&mut self) {
        let mut m = self.map.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = m.get_mut(&self.ip) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.ip);
            }
        }
    }
}

/// Accept until `cancel` fires; then every open connection is dropped.
pub async fn serve(
    listener: TcpListener,
    tls: TlsAcceptor,
    app: axum::Router,
    cancel: CancellationToken,
) {
    let permits = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let per_ip = Arc::new(PerIp::default());
    let mut conns = tokio::task::JoinSet::new();
    loop {
        let accepted = tokio::select! {
            () = cancel.cancelled() => break,
            r = listener.accept() => r,
            Some(_) = conns.join_next(), if !conns.is_empty() => continue,
        };
        let (tcp, peer): (_, SocketAddr) = match accepted {
            Ok(a) => a,
            Err(e) => {
                tracing::warn!("Wi-Fi accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let Ok(permit) = permits.clone().try_acquire_owned() else {
            tracing::debug!("Wi-Fi connection refused: too many at once");
            continue;
        };
        let Some(slot) = per_ip.take(ip_key(peer.ip())) else {
            tracing::debug!(%peer, "Wi-Fi connection refused: too many from one address");
            continue;
        };
        let (tls, cancel) = (tls.clone(), cancel.clone());
        let app = app.clone().layer(Extension(ConnectInfo(peer)));
        conns.spawn(async move {
            let (_permit, _slot) = (permit, slot);
            let Ok(Ok(stream)) = tokio::time::timeout(TLS_TIMEOUT, tls.accept(tcp)).await else {
                tracing::debug!(%peer, "Wi-Fi TLS handshake failed");
                return;
            };
            let conn = hyper::server::conn::http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(HEADER_TIMEOUT)
                .serve_connection(TokioIo::new(stream), TowerToHyperService::new(app))
                .with_upgrades();
            tokio::select! {
                r = conn => {
                    if let Err(e) = r {
                        tracing::debug!(%peer, "Wi-Fi connection ended: {e}");
                    }
                }
                () = cancel.cancelled() => {}
            }
        });
    }
    conns.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_address_cap_frees_slots_on_drop() {
        let m = Arc::new(PerIp::default());
        let ip: IpAddr = [10, 0, 0, 1].into();
        let slots: Vec<_> = (0..MAX_PER_IP).map(|_| m.take(ip).unwrap()).collect();
        assert!(m.take(ip).is_none());
        assert!(m.take([10, 0, 0, 2].into()).is_some());
        drop(slots);
        assert!(m.take(ip).is_some());
    }
}

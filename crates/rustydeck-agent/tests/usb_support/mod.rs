//! Shared test helpers for the USB tests: a small fake adb server and a pinning TLS client.
#![allow(dead_code, clippy::missing_panics_doc, clippy::format_collect)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use rustydeck_agent::usb::{crypto_provider, fingerprint_of, SessionHandler};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

pub const KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

#[derive(Default)]
struct State {
    list: String,
    rules: HashMap<String, Vec<(String, String)>>,
    log: Vec<String>,
    /// Text the key query prints.
    key_reply: String,
}

pub struct FakeAdb {
    pub addr: String,
    state: Arc<Mutex<State>>,
    tx: watch::Sender<String>,
}

fn frame(s: &str) -> Vec<u8> {
    let mut v = format!("{:04x}", s.len()).into_bytes();
    v.extend_from_slice(s.as_bytes());
    v
}

impl FakeAdb {
    pub async fn start(list: &str) -> Self {
        Self::start_on("127.0.0.1:0", list).await
    }

    /// Listen on a chosen address (a port that was free a moment ago), for the "adb server was down" cases.
    pub async fn start_on(bind: &str, list: &str) -> Self {
        let listener = TcpListener::bind(bind).await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let state = Arc::new(Mutex::new(State {
            list: list.to_string(),
            key_reply: format!("Row: 0 package=com.projectfuel.rustydeck, key={KEY}, pin=NULL\n"),
            ..State::default()
        }));
        let (tx, rx) = watch::channel(list.to_string());
        let st = state.clone();
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                tokio::spawn(handle(sock, st.clone(), rx.clone()));
            }
        });
        Self { addr, state, tx }
    }

    pub fn set_devices(&self, list: &str) {
        self.state.lock().unwrap().list = list.to_string();
        self.tx.send(list.to_string()).unwrap();
    }

    pub fn clear_rules(&self, serial: &str) {
        self.state.lock().unwrap().rules.remove(serial);
    }

    pub fn set_key_reply(&self, text: &str) {
        self.state.lock().unwrap().key_reply = text.to_string();
    }

    pub fn log(&self) -> Vec<String> {
        self.state.lock().unwrap().log.clone()
    }

    pub fn rules(&self, serial: &str) -> Vec<(String, String)> {
        self.state
            .lock()
            .unwrap()
            .rules
            .get(serial)
            .cloned()
            .unwrap_or_default()
    }
}

async fn read_request(sock: &mut TcpStream) -> Option<String> {
    let mut len = [0u8; 4];
    sock.read_exact(&mut len).await.ok()?;
    let n = usize::from_str_radix(std::str::from_utf8(&len).ok()?, 16).ok()?;
    let mut buf = vec![0u8; n];
    sock.read_exact(&mut buf).await.ok()?;
    String::from_utf8(buf).ok()
}

async fn handle(mut sock: TcpStream, st: Arc<Mutex<State>>, mut rx: watch::Receiver<String>) {
    let mut serial: Option<String> = None;
    while let Some(req) = read_request(&mut sock).await {
        st.lock().unwrap().log.push(req.clone());
        if req == "host:track-devices-l" {
            let _ = sock.write_all(b"OKAY").await;
            loop {
                let cur = rx.borrow_and_update().clone();
                if sock.write_all(&frame(&cur)).await.is_err() || rx.changed().await.is_err() {
                    return;
                }
            }
        } else if let Some(s) = req.strip_prefix("host:transport:") {
            serial = Some(s.to_string());
            let _ = sock.write_all(b"OKAY").await;
        } else if let Some(s) = serial.clone() {
            device_service(&mut sock, &st, &s, &req).await;
            return;
        } else {
            let _ = sock.write_all(b"FAIL0000").await;
            return;
        }
    }
}

async fn device_service(sock: &mut TcpStream, st: &Arc<Mutex<State>>, serial: &str, req: &str) {
    if req == "reverse:list-forward" {
        let rules = st
            .lock()
            .unwrap()
            .rules
            .get(serial)
            .cloned()
            .unwrap_or_default();
        let text: String = rules
            .iter()
            .map(|(r, l)| format!("(reverse) {r} {l}\n"))
            .collect();
        let _ = sock.write_all(b"OKAY").await;
        let _ = sock.write_all(&frame(&text)).await;
    } else if let Some(spec) = req.strip_prefix("reverse:forward:") {
        let (remote, local) = spec.split_once(';').unwrap();
        st.lock()
            .unwrap()
            .rules
            .entry(serial.into())
            .or_default()
            .push((remote.into(), local.into()));
        let _ = sock.write_all(b"OKAYOKAY").await;
    } else if let Some(remote) = req.strip_prefix("reverse:killforward:") {
        st.lock()
            .unwrap()
            .rules
            .entry(serial.into())
            .or_default()
            .retain(|(r, _)| r != remote);
        let _ = sock.write_all(b"OKAYOKAY").await;
    } else if let Some(cmd) = req.strip_prefix("shell:") {
        let _ = sock.write_all(b"OKAY").await;
        if cmd.contains("ro.build.version.sdk") {
            let _ = sock.write_all(b"30\n").await;
        } else if cmd.contains("'query'") {
            let reply = st.lock().unwrap().key_reply.clone();
            let _ = sock.write_all(reply.as_bytes()).await;
        }
    } else {
        let _ = sock.write_all(b"FAIL0000").await;
    }
}

/// Handler that answers every text message with `"echo:<text>"`.
pub fn echo_handler() -> SessionHandler {
    Arc::new(
        |mut socket: axum::extract::ws::WebSocket| -> BoxFuture<'static, ()> {
            Box::pin(async move {
                use axum::extract::ws::Message;
                while let Some(Ok(Message::Text(t))) = socket.recv().await {
                    if socket
                        .send(Message::text(format!("echo:{t}")))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            })
        },
    )
}

/// TLS client that accepts exactly one leaf certificate, by SHA-256 hex.
#[derive(Debug)]
struct PinVerifier(String);

impl ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if fingerprint_of(end_entity) == self.0 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("pin mismatch".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            m,
            c,
            d,
            &crypto_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            m,
            c,
            d,
            &crypto_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        crypto_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

pub fn pinned_client(pin: &str) -> Arc<ClientConfig> {
    let cfg = ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinVerifier(pin.to_string())))
        .with_no_client_auth();
    Arc::new(cfg)
}

//! A fake adb server for tests: speaks enough of the host protocol over a real TCP socket.
#![allow(clippy::format_collect)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

#[derive(Default)]
struct State {
    /// Device list text, as `host:devices-l` prints it.
    list: String,
    rules: HashMap<String, Vec<(String, String)>>,
    log: Vec<String>,
    /// When set, `reverse:list-forward` answers FAIL (old Android behaviour).
    list_faults: bool,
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

fn fail(msg: &str) -> Vec<u8> {
    let mut v = b"FAIL".to_vec();
    v.extend(frame(msg));
    v
}

impl FakeAdb {
    pub async fn start(list: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let state = Arc::new(Mutex::new(State {
            list: list.to_string(),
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

    pub fn set_list_faults(&self, on: bool) {
        self.state.lock().unwrap().list_faults = on;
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

    pub fn preload_rule(&self, serial: &str, remote: &str, local: &str) {
        self.state
            .lock()
            .unwrap()
            .rules
            .entry(serial.into())
            .or_default()
            .push((remote.into(), local.into()));
    }

    /// Requests that change reverse rules (not list/transport).
    pub fn change_requests(&self) -> usize {
        self.log()
            .iter()
            .filter(|l| l.starts_with("reverse:forward:") || l.starts_with("reverse:killforward:"))
            .count()
    }
}

fn device_state(list: &str, serial: &str) -> Option<String> {
    list.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        (it.next()? == serial).then(|| it.next().unwrap_or("").to_string())
    })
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
                if sock.write_all(&frame(&cur)).await.is_err() {
                    return;
                }
                if rx.changed().await.is_err() {
                    return;
                }
            }
        } else if req == "host:version" {
            let _ = sock.write_all(b"OKAY").await;
            let _ = sock.write_all(&frame("0029")).await;
        } else if req == "host:devices-l" {
            let list = st.lock().unwrap().list.clone();
            let _ = sock.write_all(b"OKAY").await;
            let _ = sock.write_all(&frame(&list)).await;
            return;
        } else if let Some(s) = req.strip_prefix("host:transport:") {
            let state = device_state(&st.lock().unwrap().list, s);
            let reply = match state.as_deref() {
                None => fail(&format!("device '{s}' not found")),
                Some("unauthorized") => fail("device unauthorized."),
                Some("offline") => fail("device offline"),
                Some(_) => b"OKAY".to_vec(),
            };
            let ok = reply.starts_with(b"OKAY");
            let _ = sock.write_all(&reply).await;
            if !ok {
                return;
            }
            serial = Some(s.to_string());
        } else if let Some(s) = serial.clone() {
            device_service(&mut sock, &st, &s, &req).await;
            return;
        } else {
            let _ = sock.write_all(&fail("unknown host service")).await;
            return;
        }
    }
}

async fn device_service(sock: &mut TcpStream, st: &Arc<Mutex<State>>, serial: &str, req: &str) {
    if req == "reverse:list-forward" {
        let (faults, rules) = {
            let g = st.lock().unwrap();
            (
                g.list_faults,
                g.rules.get(serial).cloned().unwrap_or_default(),
            )
        };
        if faults {
            let _ = sock.write_all(&fail("closed")).await;
            return;
        }
        let text: String = rules
            .iter()
            .map(|(r, l)| format!("(reverse) {r} {l}\n"))
            .collect();
        let _ = sock.write_all(b"OKAY").await;
        let _ = sock.write_all(&frame(&text)).await;
    } else if let Some(spec) = req.strip_prefix("reverse:forward:") {
        let Some((remote, local)) = spec.split_once(';') else {
            let _ = sock.write_all(&fail("bad spec")).await;
            return;
        };
        let reply = {
            let mut g = st.lock().unwrap();
            let rules = g.rules.entry(serial.into()).or_default();
            if rules.iter().any(|(r, _)| r == remote) {
                fail("cannot rebind existing socket")
            } else {
                rules.push((remote.into(), local.into()));
                b"OKAYOKAY".to_vec()
            }
        };
        let _ = sock.write_all(&reply).await;
    } else if let Some(remote) = req.strip_prefix("reverse:killforward:") {
        let reply = {
            let mut g = st.lock().unwrap();
            let rules = g.rules.entry(serial.into()).or_default();
            let before = rules.len();
            rules.retain(|(r, _)| r != remote);
            if rules.len() == before {
                fail("listener not found")
            } else {
                b"OKAYOKAY".to_vec()
            }
        };
        let _ = sock.write_all(&reply).await;
    } else if let Some(cmd) = req.strip_prefix("shell:") {
        let _ = sock.write_all(b"OKAY").await;
        if cmd.contains("ro.build.version.sdk") {
            let _ = sock.write_all(b"23\n").await;
        } else if cmd == "'big'" {
            let _ = sock.write_all(&vec![b'x'; 10_000]).await;
        } else {
            let _ = sock.write_all(format!("ran:{cmd}\n").as_bytes()).await;
        }
    } else {
        let _ = sock.write_all(&fail("unknown service")).await;
    }
}

//! Process provider host (BLUEPRINT 16.4): JSON-RPC 2.0 notifications, one JSON object per line, over stdio.
//!
//! Agent to plugin: `initialize`, `demand`, `act`, `shutdown`. Plugin to agent: `publish`, `unavailable`, `log`,
//! `result`, `notify`. Topic names from the plugin are local ids; the host adds the `plugin.<id>.` prefix and drops
//! anything the manifest did not declare.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::{mpsc, oneshot};

use crate::bus::{Bus, Notice};
use crate::error::PluginError;
use crate::runner::base_command;

/// Longest line the host accepts from a plugin.
pub const MAX_LINE: usize = 512 * 1024;
pub const ACT_TIMEOUT: Duration = Duration::from_secs(30);
const STOP_WAIT: Duration = Duration::from_secs(2);

type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

pub struct Spawn<'a> {
    pub plugin_id: &'a str,
    pub program: &'a Path,
    pub args: &'a [String],
    pub cwd: &'a Path,
    /// Local topic ids the plugin may publish.
    pub topics: BTreeSet<String>,
    /// `initialize` params: api, settings, secrets, locale.
    pub init: Value,
}

pub struct ProcessHost {
    plugin_id: String,
    tx: mpsc::Sender<String>,
    pending: Pending,
    next_id: AtomicU64,
    alive: Arc<AtomicBool>,
    child: tokio::sync::Mutex<Option<Child>>,
}

/// Read one line of at most `MAX_LINE` bytes. Returns `Ok(None)` at end of stream. A longer line is skipped.
async fn read_line<R: AsyncRead + Unpin>(
    r: &mut BufReader<R>,
    buf: &mut Vec<u8>,
) -> std::io::Result<Option<bool>> {
    buf.clear();
    let mut too_long = false;
    loop {
        let (done, used) = {
            let avail = r.fill_buf().await?;
            if avail.is_empty() {
                return Ok(if buf.is_empty() && !too_long {
                    None
                } else {
                    Some(!too_long)
                });
            }
            match avail.iter().position(|b| *b == b'\n') {
                Some(i) => {
                    if !too_long {
                        buf.extend_from_slice(&avail[..i]);
                    }
                    (true, i + 1)
                }
                None => {
                    if !too_long {
                        buf.extend_from_slice(avail);
                    }
                    (false, avail.len())
                }
            }
        };
        r.consume(used);
        if buf.len() > MAX_LINE {
            too_long = true;
            buf.clear();
        }
        if done {
            return Ok(Some(!too_long));
        }
    }
}

impl ProcessHost {
    /// Start the program and send `initialize`.
    pub async fn start(spec: Spawn<'_>, bus: Arc<dyn Bus>) -> Result<Arc<Self>, PluginError> {
        let mut cmd = base_command(spec.program, spec.args, spec.cwd);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| {
            PluginError::failed(format!("cannot start `{}`: {e}", spec.program.display()))
        })?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(PluginError::failed("no stdio pipes"));
        };
        let (tx, mut rx) = mpsc::channel::<String>(64);
        let alive = Arc::new(AtomicBool::new(true));
        let pending: Pending = Arc::default();
        let id = spec.plugin_id.to_string();

        // Writer: owns stdin; ends when every sender is gone or the pipe breaks.
        tokio::spawn(async move {
            while let Some(line) = rx.recv().await {
                if stdin.write_all(line.as_bytes()).await.is_err()
                    || stdin.write_all(b"\n").await.is_err()
                    || stdin.flush().await.is_err()
                {
                    break;
                }
            }
        });
        // Reader: dispatches plugin messages; marks the host dead at end of stream.
        {
            let (alive, pending, bus, id, topics) = (
                alive.clone(),
                pending.clone(),
                bus.clone(),
                id.clone(),
                spec.topics.clone(),
            );
            tokio::spawn(async move {
                let mut r = BufReader::new(stdout);
                let mut buf = Vec::new();
                loop {
                    match read_line(&mut r, &mut buf).await {
                        Ok(Some(true)) => dispatch(&buf, &id, &topics, &pending, bus.as_ref()),
                        Ok(Some(false)) => {
                            tracing::warn!(plugin = %id, "dropped a line over {MAX_LINE} bytes");
                        }
                        Ok(None) | Err(_) => break,
                    }
                }
                alive.store(false, Ordering::SeqCst);
                let mut p = pending.lock().unwrap_or_else(PoisonError::into_inner);
                for (_, s) in p.drain() {
                    let _ = s.send(Err("the plugin stopped".into()));
                }
            });
        }
        // Stderr: kept at debug level, never shown to the phone.
        {
            let id = id.clone();
            tokio::spawn(async move {
                let mut r = BufReader::new(stderr);
                let mut buf = Vec::new();
                while let Ok(Some(ok)) = read_line(&mut r, &mut buf).await {
                    if ok {
                        tracing::debug!(plugin = %id, "stderr: {}", String::from_utf8_lossy(&buf));
                    }
                }
            });
        }
        let host = Arc::new(Self {
            plugin_id: id,
            tx,
            pending,
            next_id: AtomicU64::new(1),
            alive,
            child: tokio::sync::Mutex::new(Some(child)),
        });
        host.notify("initialize", spec.init).await;
        Ok(host)
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub async fn notify(&self, method: &str, params: Value) {
        let line = json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string();
        if self.tx.send(line).await.is_err() {
            tracing::debug!(plugin = %self.plugin_id, method, "plugin input is closed");
        }
    }

    /// `every_ms` is `None` when nobody watches the topic any more.
    pub async fn demand(&self, topic: &str, every_ms: Option<u64>) {
        self.notify("demand", json!({"topic": topic, "every": every_ms}))
            .await;
    }

    /// Run an action and wait for its `result`.
    pub async fn act(&self, action: &str, args: Value) -> Result<Value, PluginError> {
        if !self.is_alive() {
            return Err(PluginError::failed("the plugin is not running"));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (s, r) = oneshot::channel();
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, s);
        self.notify("act", json!({"id": id, "action": action, "args": args}))
            .await;
        match tokio::time::timeout(ACT_TIMEOUT, r).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(m))) => Err(PluginError::Failed(m)),
            Ok(Err(_)) => Err(PluginError::failed("the plugin stopped")),
            Err(_) => {
                self.pending
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&id);
                Err(PluginError::failed("the plugin did not answer in time"))
            }
        }
    }

    /// Ask the plugin to stop, then end the process if it has not exited shortly after.
    pub async fn shutdown(&self) {
        self.notify("shutdown", Value::Null).await;
        let child = self.child.lock().await.take();
        if let Some(mut c) = child {
            if tokio::time::timeout(STOP_WAIT, c.wait()).await.is_err() {
                let _ = c.kill().await;
            }
        }
        self.alive.store(false, Ordering::SeqCst);
    }
}

fn dispatch(
    line: &[u8],
    plugin: &str,
    topics: &BTreeSet<String>,
    pending: &Pending,
    bus: &dyn Bus,
) {
    let Ok(msg) = serde_json::from_slice::<Value>(line) else {
        tracing::debug!(plugin, "ignored a line that is not JSON");
        return;
    };
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let text = |k: &str| {
        params
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let local = text("topic");
    match msg.get("method").and_then(Value::as_str) {
        Some("publish" | "unavailable") if !topics.contains(&local) => {
            tracing::warn!(plugin, topic = %local, "plugin used a topic it did not declare");
        }
        Some("publish") => {
            let value = params.get("value").cloned().unwrap_or(Value::Null);
            bus.publish(&format!("plugin.{plugin}.{local}"), value);
        }
        Some("unavailable") => {
            bus.unavailable(&format!("plugin.{plugin}.{local}"), &text("reason"));
        }
        Some("log") => {
            let m = text("message");
            match text("level").as_str() {
                "error" => tracing::error!(plugin, "{m}"),
                "warn" => tracing::warn!(plugin, "{m}"),
                _ => tracing::info!(plugin, "{m}"),
            }
        }
        Some("notify") => bus.notify(Notice {
            plugin: plugin.to_string(),
            title: text("title"),
            text: text("text"),
            level: text("level"),
        }),
        Some("result") => {
            let Some(id) = params.get("id").and_then(Value::as_u64) else {
                return;
            };
            let waiter = pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            if let Some(w) = waiter {
                let ok = params.get("ok").and_then(Value::as_bool).unwrap_or(false);
                let _ = w.send(if ok {
                    Ok(params.get("data").cloned().unwrap_or(Value::Null))
                } else {
                    Err(params
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("the action failed")
                        .to_string())
                });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::MemoryBus;

    #[tokio::test]
    async fn long_lines_are_skipped_and_the_next_line_reads() {
        let mut data = vec![b'x'; MAX_LINE + 10];
        data.push(b'\n');
        data.extend_from_slice(b"ok\n");
        let mut r = BufReader::new(&data[..]);
        let mut buf = Vec::new();
        assert_eq!(read_line(&mut r, &mut buf).await.unwrap(), Some(false));
        assert_eq!(read_line(&mut r, &mut buf).await.unwrap(), Some(true));
        assert_eq!(buf, b"ok");
        assert_eq!(read_line(&mut r, &mut buf).await.unwrap(), None);
    }

    #[test]
    fn publish_is_namespaced_and_undeclared_topics_dropped() {
        let bus = MemoryBus::default();
        let topics: BTreeSet<String> = ["state".to_string()].into();
        let pending: Pending = Arc::default();
        dispatch(
            br#"{"method":"publish","params":{"topic":"state","value":{"a":1}}}"#,
            "obs",
            &topics,
            &pending,
            &bus,
        );
        dispatch(
            br#"{"method":"publish","params":{"topic":"other","value":1}}"#,
            "obs",
            &topics,
            &pending,
            &bus,
        );
        dispatch(b"garbage", "obs", &topics, &pending, &bus);
        assert_eq!(bus.value("plugin.obs.state"), Some(json!({"a": 1})));
        assert_eq!(bus.value("plugin.obs.other"), None);
    }
}

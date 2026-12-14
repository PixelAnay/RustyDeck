//! Approval cards, backend side (BLUEPRINT 16.6, M9.8).
//!
//! A tool hook calls [`Approvals::request`] and waits. The pending list is published on the `approvals` topic.
//! The panel answers with the `approval.answer` action (normal requests) or `approval.answerHigh` (a dangerous
//! action id, so the agent demands a hold nonce first). A high-risk request cannot be allowed without the hold.
//! Timeouts deny. No panel connected means `ask`, so the tool falls back to its own prompt.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::oneshot;

use crate::bus::Bus;

pub const TOPIC: &str = "approvals";
pub const MAX_PENDING: usize = 20;
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
pub const ANSWER_ACTION: &str = "approval.answer";
pub const ANSWER_HIGH_ACTION: &str = "approval.answerHigh";
const MAX_TEXT: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskLevel {
    Normal,
    High,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Deny,
    /// No panel can answer; let the tool ask the user itself.
    Ask,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub decision: Decision,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub plugin: String,
    pub tool: String,
    pub title: String,
    /// Shown on the card only when `show_detail` is true (the user turned prompt text on).
    pub detail: Option<String>,
    pub show_detail: bool,
    pub risk: RiskLevel,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum AnswerError {
    #[error("this approval is not pending (it may have timed out)")]
    Unknown,
    #[error("this request is high risk and needs a hold to allow")]
    HoldRequired,
}

struct Entry {
    id: String,
    req: Request,
    created_ms: u64,
    expires_ms: u64,
    tx: Option<oneshot::Sender<Outcome>>,
}

#[derive(Default)]
struct State {
    pending: Vec<Entry>,
    seq: u64,
}

pub struct Approvals {
    bus: Arc<dyn Bus>,
    state: Mutex<State>,
    timeout: Mutex<Duration>,
    counter: AtomicU64,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn clip(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(MAX_TEXT)
        .collect()
}

/// Removes the entry when the waiting request is dropped (the hook disconnected).
struct Guard<'a> {
    owner: &'a Approvals,
    id: String,
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.owner.remove(&self.id);
    }
}

impl Approvals {
    pub fn new(bus: Arc<dyn Bus>) -> Arc<Self> {
        let a = Arc::new(Self {
            bus,
            state: Mutex::default(),
            timeout: Mutex::new(DEFAULT_TIMEOUT),
            counter: AtomicU64::new(1),
        });
        a.publish(&a.st());
        a
    }

    fn st(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_timeout(&self, d: Duration) {
        *self.timeout.lock().unwrap_or_else(PoisonError::into_inner) = d;
    }

    fn publish(&self, st: &State) {
        let pending: Vec<Value> = st
            .pending
            .iter()
            .map(|e| {
                let mut v = json!({
                    "id": e.id,
                    "plugin": e.req.plugin,
                    "tool": e.req.tool,
                    "title": e.req.title,
                    "risk": e.req.risk,
                    "holdRequired": e.req.risk == RiskLevel::High,
                    "createdAt": e.created_ms,
                    "expiresAt": e.expires_ms,
                });
                if e.req.show_detail {
                    if let Some(d) = &e.req.detail {
                        v["detail"] = json!(d);
                    }
                }
                v
            })
            .collect();
        self.bus
            .publish(TOPIC, json!({"seq": st.seq, "pending": pending}));
    }

    fn remove(&self, id: &str) {
        let mut st = self.st();
        let before = st.pending.len();
        st.pending.retain(|e| e.id != id);
        if st.pending.len() != before {
            st.seq += 1;
            self.publish(&st);
        }
    }

    pub fn pending_count(&self) -> usize {
        self.st().pending.len()
    }

    /// Ask the user and wait. Never returns `Allow` unless a panel answered it.
    pub async fn request(&self, mut req: Request) -> Outcome {
        if !self.bus.has_sessions() {
            return Outcome {
                decision: Decision::Ask,
                reason: "no panel is connected".into(),
            };
        }
        req.title = clip(&req.title);
        req.tool = clip(&req.tool);
        req.detail = req.detail.as_deref().map(clip);
        let timeout = *self.timeout.lock().unwrap_or_else(PoisonError::into_inner);
        let (tx, rx) = oneshot::channel();
        let id = format!(
            "ap{}-{:x}",
            self.counter.fetch_add(1, Ordering::SeqCst),
            now_ms()
        );
        {
            let mut st = self.st();
            if st.pending.len() >= MAX_PENDING {
                return Outcome {
                    decision: Decision::Deny,
                    reason: "too many pending approvals".into(),
                };
            }
            let now = now_ms();
            st.pending.push(Entry {
                id: id.clone(),
                req,
                created_ms: now,
                expires_ms: now + timeout.as_millis() as u64,
                tx: Some(tx),
            });
            st.seq += 1;
            self.publish(&st);
        }
        let _guard = Guard { owner: self, id };
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(o)) => o,
            Ok(Err(_)) => Outcome {
                decision: Decision::Deny,
                reason: "the request was cancelled".into(),
            },
            Err(_) => Outcome {
                decision: Decision::Deny,
                reason: "timed out".into(),
            },
        }
    }

    /// Answer a pending request. `held` is true only when the agent already checked a hold nonce.
    pub fn answer(&self, id: &str, allow: bool, held: bool) -> Result<(), AnswerError> {
        let mut st = self.st();
        let pos = st
            .pending
            .iter()
            .position(|e| e.id == id)
            .ok_or(AnswerError::Unknown)?;
        if allow && st.pending[pos].req.risk == RiskLevel::High && !held {
            return Err(AnswerError::HoldRequired);
        }
        let mut e = st.pending.remove(pos);
        st.seq += 1;
        self.publish(&st);
        drop(st);
        if let Some(tx) = e.tx.take() {
            let _ = tx.send(if allow {
                Outcome {
                    decision: Decision::Allow,
                    reason: "allowed on the panel".into(),
                }
            } else {
                Outcome {
                    decision: Decision::Deny,
                    reason: "denied on the panel".into(),
                }
            });
        }
        Ok(())
    }

    /// Deny everything pending (shutdown, plugin disabled).
    pub fn deny_all(&self) {
        let mut st = self.st();
        let all: Vec<Entry> = std::mem::take(&mut st.pending);
        st.seq += 1;
        self.publish(&st);
        drop(st);
        for mut e in all {
            if let Some(tx) = e.tx.take() {
                let _ = tx.send(Outcome {
                    decision: Decision::Deny,
                    reason: "cancelled".into(),
                });
            }
        }
    }
}

const HIGH_SHELL: &[&str] = &[
    "rm -rf",
    "rm -fr",
    "rm -r ",
    "rm --recursive",
    "del /s",
    "del /f",
    "rmdir /s",
    "rd /s",
    "remove-item",
    "format ",
    "mkfs",
    "dd if=",
    "git push --force",
    "git push -f",
    "git reset --hard",
    "git clean -f",
    "git branch -d",
    "sudo ",
    "chmod -r",
    "chown -r",
    "shutdown",
    "reboot",
    "drop table",
    "drop database",
    "truncate table",
    "diskpart",
    "reg delete",
    "taskkill",
    "kill -9",
    "| sh",
    "| bash",
    "| iex",
    "iex (",
    "invoke-expression",
    "curl ",
    "wget ",
    "invoke-webrequest",
    "npm publish",
    "cargo publish",
];

const SENSITIVE_PATHS: &[&str] = &[
    ".ssh",
    ".env",
    ".aws",
    ".bashrc",
    ".zshrc",
    ".gitconfig",
    "credentials",
    "id_rsa",
    ".npmrc",
    "settings.json",
    "hosts",
];

/// High risk when a shell command can destroy or send data, or a write touches credentials and shell setup.
pub fn classify(tool: &str, input: &Value) -> RiskLevel {
    let tool_l = tool.to_ascii_lowercase();
    let is_shell = matches!(
        tool_l.as_str(),
        "bash" | "shell" | "powershell" | "cmd" | "local_shell" | "exec_command"
    );
    if is_shell {
        let cmd = input
            .get("command")
            .map(|c| match c {
                Value::Array(a) => a
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
                v => v.as_str().unwrap_or_default().to_string(),
            })
            .unwrap_or_default()
            .to_ascii_lowercase();
        if HIGH_SHELL.iter().any(|p| cmd.contains(p)) {
            return RiskLevel::High;
        }
    }
    if matches!(
        tool_l.as_str(),
        "write" | "edit" | "multiedit" | "notebookedit" | "apply_patch"
    ) {
        let path = input
            .get("file_path")
            .or_else(|| input.get("path"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase()
            .replace('\\', "/");
        if SENSITIVE_PATHS.iter().any(|p| path.contains(p)) {
            return RiskLevel::High;
        }
    }
    RiskLevel::Normal
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::MemoryBus;

    fn req(risk: RiskLevel) -> Request {
        Request {
            plugin: "ai-claude-code".into(),
            tool: "Bash".into(),
            title: "Run a command".into(),
            detail: Some("ls -la".into()),
            risk,
            show_detail: false,
        }
    }

    fn first_id(bus: &MemoryBus) -> String {
        bus.value(TOPIC).unwrap()["pending"][0]["id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn wait_pending(a: &Approvals) {
        for _ in 0..200 {
            if a.pending_count() > 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("request never became pending");
    }

    #[tokio::test]
    async fn allow_flows_back_and_topic_clears() {
        let bus = Arc::new(MemoryBus::default());
        let a = Approvals::new(bus.clone());
        let a2 = a.clone();
        let t = tokio::spawn(async move { a2.request(req(RiskLevel::Normal)).await });
        wait_pending(&a).await;
        let id = first_id(&bus);
        // detail is hidden unless turned on
        assert!(bus.value(TOPIC).unwrap()["pending"][0]
            .get("detail")
            .is_none());
        a.answer(&id, true, false).unwrap();
        assert_eq!(t.await.unwrap().decision, Decision::Allow);
        assert_eq!(
            bus.value(TOPIC).unwrap()["pending"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
        assert_eq!(a.answer(&id, true, false), Err(AnswerError::Unknown));
    }

    #[tokio::test]
    async fn high_risk_needs_hold_but_deny_does_not() {
        let bus = Arc::new(MemoryBus::default());
        let a = Approvals::new(bus.clone());
        let a2 = a.clone();
        let t = tokio::spawn(async move {
            a2.request(Request {
                show_detail: true,
                ..req(RiskLevel::High)
            })
            .await
        });
        wait_pending(&a).await;
        let id = first_id(&bus);
        assert_eq!(
            bus.value(TOPIC).unwrap()["pending"][0]["holdRequired"],
            true
        );
        assert_eq!(bus.value(TOPIC).unwrap()["pending"][0]["detail"], "ls -la");
        assert_eq!(a.answer(&id, true, false), Err(AnswerError::HoldRequired));
        assert_eq!(a.pending_count(), 1);
        a.answer(&id, false, false).unwrap();
        assert_eq!(t.await.unwrap().decision, Decision::Deny);
    }

    #[tokio::test]
    async fn timeout_denies_and_clears() {
        let bus = Arc::new(MemoryBus::default());
        let a = Approvals::new(bus.clone());
        a.set_timeout(Duration::from_millis(50));
        let o = a.request(req(RiskLevel::Normal)).await;
        assert_eq!(o.decision, Decision::Deny);
        assert_eq!(o.reason, "timed out");
        assert_eq!(a.pending_count(), 0);
    }

    #[tokio::test]
    async fn no_panel_means_ask_and_dropped_request_is_removed() {
        let bus = Arc::new(MemoryBus::default());
        let a = Approvals::new(bus.clone());
        bus.set_sessions(false);
        assert_eq!(
            a.request(req(RiskLevel::Normal)).await.decision,
            Decision::Ask
        );
        bus.set_sessions(true);
        let a2 = a.clone();
        let t = tokio::spawn(async move { a2.request(req(RiskLevel::Normal)).await });
        wait_pending(&a).await;
        t.abort();
        let _ = t.await;
        assert_eq!(a.pending_count(), 0);
    }

    #[test]
    fn classifies_risky_commands_and_paths() {
        let bash = |c: &str| classify("Bash", &json!({"command": c}));
        assert_eq!(bash("ls -la"), RiskLevel::Normal);
        assert_eq!(bash("cargo test"), RiskLevel::Normal);
        assert_eq!(bash("rm -rf /tmp/x"), RiskLevel::High);
        assert_eq!(bash("git push --force origin main"), RiskLevel::High);
        assert_eq!(bash("Remove-Item -Recurse C:\\x"), RiskLevel::High);
        assert_eq!(
            classify("Write", &json!({"file_path": "C:\\Users\\a\\.ssh\\config"})),
            RiskLevel::High
        );
        assert_eq!(
            classify("Edit", &json!({"file_path": "src/main.rs"})),
            RiskLevel::Normal
        );
        assert_eq!(
            classify("Read", &json!({"file_path": ".env"})),
            RiskLevel::Normal
        );
    }
}

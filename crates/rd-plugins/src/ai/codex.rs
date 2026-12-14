//! `ai-codex`: sessions and rate limits read from the Codex CLI's local rollout logs
//! (`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`). The reader is tolerant: unknown lines and fields are skipped.
//!
//! Codex has no external approval hook, so this plugin has sessions and quota only (`hookStatus` says so).

use std::path::PathBuf;

use serde_json::{json, Value};

use super::{
    home_dir, jsonl_files, now_ms, parse_iso_ms, project_name, read_tail, setting_str, AiProvider,
};

pub const PLUGIN_ID: &str = "ai-codex";
const TAIL: u64 = 1024 * 1024;
const MAX_FILES: usize = 40;
const MAX_SESSIONS: usize = 8;

pub struct Codex {
    pub dir: PathBuf,
    pub active_secs: u64,
    pub now: Option<u64>,
}

impl Default for Codex {
    fn default() -> Self {
        Self {
            dir: home_dir().map(|h| h.join(".codex")).unwrap_or_default(),
            active_secs: 120,
            now: None,
        }
    }
}

struct Scan {
    id: String,
    project: String,
    model: Option<String>,
    status: &'static str,
    last_tool: Option<String>,
    updated_at: u64,
    total_tokens: Option<u64>,
    context_window: Option<u64>,
    rate_limits: Option<(u64, Value)>,
}

fn window(rl: &Value, key: &str, at: u64) -> Value {
    let Some(w) = rl.get(key).filter(|w| w.is_object()) else {
        return Value::Null;
    };
    let resets_at = w
        .get("resets_at")
        .and_then(Value::as_u64)
        .map(|s| s * 1000)
        .or_else(|| {
            w.get("resets_in_seconds")
                .and_then(Value::as_u64)
                .map(|s| at + s * 1000)
        });
    json!({
        "usedPercent": w.get("used_percent").and_then(Value::as_f64),
        "windowMinutes": w.get("window_minutes").and_then(Value::as_u64),
        "resetsAt": resets_at,
    })
}

impl Codex {
    fn now(&self) -> u64 {
        self.now.unwrap_or_else(now_ms)
    }

    fn sessions_dir(&self) -> PathBuf {
        self.dir.join("sessions")
    }

    fn scan(&self, path: &std::path::Path, mtime: u64) -> Option<Scan> {
        let text = read_tail(path, TAIL).ok()?;
        let mut s = Scan {
            id: path
                .file_stem()?
                .to_string_lossy()
                .trim_start_matches("rollout-")
                .to_string(),
            project: String::new(),
            model: None,
            status: "idle",
            last_tool: None,
            updated_at: mtime,
            total_tokens: None,
            context_window: None,
            rate_limits: None,
        };
        let mut last_event = "";
        for line in text.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
            let p = v.get("payload").unwrap_or(&Value::Null);
            let ts = v
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(parse_iso_ms)
                .unwrap_or(mtime);
            match kind {
                "session_meta" => {
                    if let Some(id) = p.get("id").and_then(Value::as_str) {
                        s.id = id.to_string();
                    }
                    if let Some(c) = p.get("cwd").and_then(Value::as_str) {
                        s.project = project_name(c);
                    }
                }
                "turn_context" => {
                    if let Some(m) = p.get("model").and_then(Value::as_str) {
                        s.model = Some(m.to_string());
                    }
                    if let Some(c) = p.get("cwd").and_then(Value::as_str) {
                        s.project = project_name(c);
                    }
                }
                "response_item" => match p.get("type").and_then(Value::as_str) {
                    Some("function_call") => {
                        s.last_tool = p.get("name").and_then(Value::as_str).map(str::to_string);
                        last_event = "tool";
                    }
                    Some("local_shell_call") => {
                        s.last_tool = Some("shell".into());
                        last_event = "tool";
                    }
                    Some("function_call_output") => last_event = "working",
                    _ => {}
                },
                "event_msg" => match p.get("type").and_then(Value::as_str) {
                    Some("task_started") => last_event = "working",
                    Some("task_complete" | "turn_aborted") => last_event = "waiting",
                    Some("token_count") => {
                        if let Some(info) = p.get("info").filter(|i| i.is_object()) {
                            s.total_tokens = info
                                .pointer("/total_token_usage/total_tokens")
                                .and_then(Value::as_u64)
                                .or(s.total_tokens);
                            s.context_window = info
                                .get("model_context_window")
                                .and_then(Value::as_u64)
                                .or(s.context_window);
                        }
                        if let Some(rl) = p.get("rate_limits").filter(|r| r.is_object()) {
                            s.rate_limits = Some((ts, rl.clone()));
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        let age_ms = self.now().saturating_sub(mtime);
        s.status = if age_ms > self.active_secs * 1000 {
            "idle"
        } else if last_event.is_empty() {
            "working"
        } else {
            match last_event {
                "waiting" => "waiting",
                "tool" => "tool",
                _ => "working",
            }
        };
        Some(s)
    }

    fn scans(&self) -> Result<Vec<Scan>, String> {
        if !self.sessions_dir().is_dir() {
            return Err("Codex data was not found on this computer".into());
        }
        let now = self.now();
        let day = 24 * 3600 * 1000;
        Ok(jsonl_files(&self.sessions_dir(), 4)
            .into_iter()
            .filter(|(_, t)| now.saturating_sub(*t) < day)
            .take(MAX_FILES)
            .filter_map(|(p, t)| self.scan(&p, t))
            .collect())
    }

    fn sessions(&self) -> Result<Value, String> {
        let mut list = self.scans()?;
        list.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
        list.truncate(MAX_SESSIONS);
        let active = list.iter().filter(|s| s.status != "idle").count();
        Ok(json!({
            "provider": "codex",
            "active": active,
            "sessions": list.iter().map(|s| json!({
                "id": s.id,
                "project": s.project,
                "model": s.model,
                "status": s.status,
                "lastTool": s.last_tool,
                "updatedAt": s.updated_at,
                "totalTokens": s.total_tokens,
                "contextWindow": s.context_window,
            })).collect::<Vec<_>>(),
        }))
    }

    /// The newest rate-limit report in any recent session.
    fn quota(&self) -> Result<Value, String> {
        let list = self.scans()?;
        let best = list
            .iter()
            .filter_map(|s| s.rate_limits.as_ref())
            .max_by_key(|(ts, _)| *ts);
        let Some((at, rl)) = best else {
            return Err("Codex has not reported its limits yet".into());
        };
        Ok(json!({
            "provider": "codex",
            "estimate": false,
            "reportedAt": at,
            "primary": window(rl, "primary", *at),
            "secondary": window(rl, "secondary", *at),
        }))
    }
}

impl AiProvider for Codex {
    fn configure(&mut self, init: &Value) {
        if let Some(d) = setting_str(init, "codexDir") {
            self.dir = PathBuf::from(d);
        }
    }

    fn snapshot(&mut self, topic: &str) -> Result<Value, String> {
        match topic {
            "sessions" => self.sessions(),
            "quota" => self.quota(),
            other => Err(format!("unknown topic {other}")),
        }
    }

    fn act(&mut self, action: &str, _args: &Value) -> Result<Value, String> {
        match action {
            "hookStatus" => Ok(
                json!({"supported": false, "installed": false, "reason": "Codex has no external approval hook"}),
            ),
            other => Err(format!("unknown action {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    const ROLLOUT: &str = include_str!("../../tests/fixtures/codex-rollout.jsonl");
    const NOW: u64 = 1_797_307_200_000; // 2026-12-15T04:00:00Z

    fn setup(age_ms: u64) -> (tempfile::TempDir, Codex) {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("sessions").join("2026").join("12").join("15");
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("rollout-2026-12-15T03-50-00-abc.jsonl");
        std::fs::write(&f, ROLLOUT).unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&f).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_millis(NOW - age_ms))
            .unwrap();
        let c = Codex {
            dir: t.path().to_path_buf(),
            active_secs: 120,
            now: Some(NOW),
        };
        (t, c)
    }

    #[test]
    fn sessions_from_fixture() {
        let (_t, mut c) = setup(20_000);
        let v = c.snapshot("sessions").unwrap();
        let s = &v["sessions"][0];
        assert_eq!(s["id"], "0199-codex-1");
        assert_eq!(s["project"], "rustydeck");
        assert_eq!(s["model"], "gpt-5-codex");
        assert_eq!(s["lastTool"], "shell");
        assert_eq!(s["status"], "waiting");
        assert_eq!(s["totalTokens"], 4200);
        assert_eq!(s["contextWindow"], 272_000);
    }

    #[test]
    fn stale_session_is_idle() {
        let (_t, mut c) = setup(10 * 60_000);
        assert_eq!(
            c.snapshot("sessions").unwrap()["sessions"][0]["status"],
            "idle"
        );
    }

    #[test]
    fn quota_uses_newest_report() {
        let (_t, mut c) = setup(20_000);
        let q = c.snapshot("quota").unwrap();
        assert_eq!(q["primary"]["usedPercent"], 12.5);
        assert_eq!(q["primary"]["windowMinutes"], 300);
        // reported at 03:58:00Z with 3600 s left
        assert_eq!(
            q["primary"]["resetsAt"],
            parse_iso_ms("2026-12-15T04:58:00.000Z").unwrap()
        );
        assert_eq!(q["secondary"]["usedPercent"], 40.0);
        assert_eq!(q["secondary"]["resetsAt"], 1_797_999_999_000u64);
    }

    #[test]
    fn missing_dir_and_missing_limits_are_unavailable() {
        let mut c = Codex {
            dir: PathBuf::from("Z:\\nope"),
            ..Codex::default()
        };
        assert!(c.snapshot("sessions").is_err());
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("sessions");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("rollout-x.jsonl"),
            "{\"type\":\"session_meta\",\"payload\":{\"id\":\"z\"}}\n",
        )
        .unwrap();
        let mut c = Codex {
            dir: t.path().to_path_buf(),
            now: Some(now_ms()),
            ..Codex::default()
        };
        assert!(c.snapshot("quota").unwrap_err().contains("not reported"));
        assert_eq!(
            c.act("hookStatus", &Value::Null).unwrap()["supported"],
            false
        );
    }
}

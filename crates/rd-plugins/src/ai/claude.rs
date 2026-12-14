//! `ai-claude-code`: sessions and a token estimate read from Claude Code's local logs
//! (`~/.claude/projects/<project>/<session>.jsonl`), plus the permission hook install and uninstall.
//!
//! Claude Code does not expose a quota locally. `quota` is what the logs show for the last window (5 hours by
//! default), and a percent only when the user sets a token limit.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use super::{
    home_dir, jsonl_files, mtime_ms, now_ms, parse_iso_ms, project_name, read_tail, setting_str,
    setting_u64, write_atomic, AiProvider,
};

pub const PLUGIN_ID: &str = "ai-claude-code";
/// Present in the command of every hook entry this plugin writes. Uninstall removes only entries with it.
pub const HOOK_MARKER: &str = "--rustydeck-hook";
const BACKUP_SUFFIX: &str = "rustydeck-backup";
const TAIL_SESSION: u64 = 512 * 1024;
const TAIL_QUOTA: u64 = 4 * 1024 * 1024;
const MAX_SESSIONS: usize = 8;
const MAX_FILES: usize = 60;

pub struct Claude {
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub port: u16,
    pub token_file: PathBuf,
    pub active_secs: u64,
    pub window_hours: u64,
    pub token_limit: u64,
    /// Fixed clock for tests.
    pub now: Option<u64>,
}

impl Default for Claude {
    fn default() -> Self {
        Self {
            dir: home_dir().map(|h| h.join(".claude")).unwrap_or_default(),
            exe: std::env::current_exe().unwrap_or_default(),
            port: 47600,
            token_file: PathBuf::new(),
            active_secs: 120,
            window_hours: 5,
            token_limit: 0,
            now: None,
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Tokens {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
}

impl Tokens {
    fn add(&mut self, u: &Value) {
        let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
        self.input += n("input_tokens");
        self.output += n("output_tokens");
        self.cache_read += n("cache_read_input_tokens");
        self.cache_write += n("cache_creation_input_tokens");
    }

    /// What counts against a usage limit: cache reads are cheap and left out.
    fn counted(self) -> u64 {
        self.input + self.output + self.cache_write
    }

    fn json(self) -> Value {
        json!({"input": self.input, "output": self.output, "cacheRead": self.cache_read, "cacheWrite": self.cache_write})
    }
}

struct SessionScan {
    id: String,
    project: String,
    model: Option<String>,
    status: &'static str,
    last_tool: Option<String>,
    updated_at: u64,
    messages: u64,
    tokens: Tokens,
}

fn content_items(msg: &Value) -> Vec<&Value> {
    msg.get("content")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default()
}

impl Claude {
    fn now(&self) -> u64 {
        self.now.unwrap_or_else(now_ms)
    }

    fn projects(&self) -> PathBuf {
        self.dir.join("projects")
    }

    pub fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    fn scan_session(&self, path: &Path, mtime: u64) -> Option<SessionScan> {
        let text = read_tail(path, TAIL_SESSION).ok()?;
        let mut s = SessionScan {
            id: path.file_stem()?.to_string_lossy().into_owned(),
            project: String::new(),
            model: None,
            status: "idle",
            last_tool: None,
            updated_at: mtime,
            messages: 0,
            tokens: Tokens::default(),
        };
        let mut usage: HashMap<String, Value> = HashMap::new();
        let mut open_tools: BTreeSet<String> = BTreeSet::new();
        let mut last_role = "";
        let mut last_stop: Option<String> = None;
        for line in text.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if let Some(c) = v.get("cwd").and_then(Value::as_str) {
                s.project = project_name(c);
            }
            if let Some(id) = v.get("sessionId").and_then(Value::as_str) {
                s.id = id.to_string();
            }
            let Some(msg) = v.get("message") else {
                continue;
            };
            let kind = v.get("type").and_then(Value::as_str).unwrap_or_default();
            match kind {
                "assistant" => {
                    s.messages += 1;
                    last_role = "assistant";
                    last_stop = msg
                        .get("stop_reason")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    if let Some(m) = msg.get("model").and_then(Value::as_str) {
                        s.model = Some(m.to_string());
                    }
                    let dedupe = format!(
                        "{}/{}",
                        msg.get("id").and_then(Value::as_str).unwrap_or_default(),
                        v.get("requestId")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                    );
                    if let Some(u) = msg.get("usage") {
                        // Streaming writes one message several times; the last copy has the final counts.
                        let key = if dedupe == "/" {
                            format!("n{}", usage.len())
                        } else {
                            dedupe
                        };
                        usage.insert(key, u.clone());
                    }
                    for c in content_items(msg) {
                        if c.get("type").and_then(Value::as_str) == Some("tool_use") {
                            s.last_tool = c.get("name").and_then(Value::as_str).map(str::to_string);
                            if let Some(id) = c.get("id").and_then(Value::as_str) {
                                open_tools.insert(id.to_string());
                            }
                        }
                    }
                }
                "user" => {
                    s.messages += 1;
                    last_role = "user";
                    for c in content_items(msg) {
                        if let Some(id) = c.get("tool_use_id").and_then(Value::as_str) {
                            open_tools.remove(id);
                        }
                    }
                }
                _ => {}
            }
        }
        for u in usage.values() {
            s.tokens.add(u);
        }
        let age_ms = self.now().saturating_sub(mtime);
        s.status = if age_ms > self.active_secs * 1000 {
            "idle"
        } else if !open_tools.is_empty() {
            "tool"
        } else if last_role == "assistant" && last_stop.as_deref() == Some("end_turn") {
            "waiting"
        } else {
            "working"
        };
        Some(s)
    }

    fn sessions(&self) -> Result<Value, String> {
        if !self.projects().is_dir() {
            return Err("Claude Code data was not found on this computer".into());
        }
        let now = self.now();
        let day = 24 * 3600 * 1000;
        let mut list: Vec<SessionScan> = jsonl_files(&self.projects(), 2)
            .into_iter()
            .filter(|(_, t)| now.saturating_sub(*t) < day)
            .take(MAX_FILES)
            .filter_map(|(p, t)| self.scan_session(&p, t))
            .collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
        list.truncate(MAX_SESSIONS);
        let active = list.iter().filter(|s| s.status != "idle").count();
        Ok(json!({
            "provider": "claude-code",
            "active": active,
            "sessions": list.iter().map(|s| json!({
                "id": s.id,
                "project": s.project,
                "model": s.model,
                "status": s.status,
                "lastTool": s.last_tool,
                "updatedAt": s.updated_at,
                "messages": s.messages,
                "tokens": s.tokens.json(),
            })).collect::<Vec<_>>(),
        }))
    }

    fn quota(&self) -> Result<Value, String> {
        if !self.projects().is_dir() {
            return Err("Claude Code data was not found on this computer".into());
        }
        let now = self.now();
        let window = self.window_hours * 3600 * 1000;
        let start = now.saturating_sub(window);
        let mut usage: HashMap<String, (u64, Value)> = HashMap::new();
        for (p, t) in jsonl_files(&self.projects(), 2) {
            if t < start {
                continue;
            }
            let Ok(text) = read_tail(&p, TAIL_QUOTA) else {
                continue;
            };
            for line in text.lines() {
                let Ok(v) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                if v.get("type").and_then(Value::as_str) != Some("assistant") {
                    continue;
                }
                let Some(ts) = v
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .and_then(parse_iso_ms)
                else {
                    continue;
                };
                if ts < start || ts > now + 60_000 {
                    continue;
                }
                let Some(msg) = v.get("message") else {
                    continue;
                };
                let Some(u) = msg.get("usage") else { continue };
                let key = format!(
                    "{}/{}",
                    msg.get("id").and_then(Value::as_str).unwrap_or_default(),
                    v.get("requestId")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                );
                let key = if key == "/" {
                    format!("n{}", usage.len())
                } else {
                    key
                };
                let ts = usage.get(&key).map_or(ts, |(old, _)| (*old).min(ts));
                usage.insert(key, (ts, u.clone()));
            }
        }
        let mut total = Tokens::default();
        let requests = usage.len() as u64;
        let first = usage.values().map(|(t, _)| *t).min();
        for (_, u) in usage.values() {
            total.add(u);
        }
        let counted = total.counted();
        let percent = (self.token_limit > 0)
            .then(|| ((counted as f64 / self.token_limit as f64) * 100.0).min(100.0));
        Ok(json!({
            "provider": "claude-code",
            "estimate": true,
            "windowHours": self.window_hours,
            "requests": requests,
            "tokens": total.json(),
            "counted": counted,
            "limit": (self.token_limit > 0).then_some(self.token_limit),
            "percent": percent,
            "resetsAt": first.map(|f| f + window),
        }))
    }

    /// Command string for the hook entry.
    pub fn hook_command(&self) -> String {
        let mut c = format!(
            "\"{}\" hook claude-code {HOOK_MARKER} --port {}",
            self.exe.display(),
            self.port
        );
        if !self.token_file.as_os_str().is_empty() {
            let _ = write!(c, " --token-file \"{}\"", self.token_file.display());
        }
        c
    }

    fn read_settings(&self) -> Result<Value, String> {
        match std::fs::read_to_string(self.settings_path()) {
            Ok(t) if t.trim().is_empty() => Ok(json!({})),
            Ok(t) => {
                let v: Value = serde_json::from_str(&t)
                    .map_err(|_| "Claude Code's settings.json is not valid JSON; fix it first (nothing was changed)".to_string())?;
                if v.is_object() {
                    Ok(v)
                } else {
                    Err("settings.json is not a JSON object".into())
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
            Err(e) => Err(format!("cannot read settings.json: {e}")),
        }
    }

    fn backup_path(&self) -> PathBuf {
        self.dir.join(format!("settings.json.{BACKUP_SUFFIX}"))
    }

    fn is_ours(entry: &Value) -> bool {
        entry
            .get("hooks")
            .and_then(Value::as_array)
            .is_some_and(|hs| {
                hs.iter().any(|h| {
                    h.get("command")
                        .and_then(Value::as_str)
                        .is_some_and(|c| c.contains(HOOK_MARKER))
                })
            })
    }

    pub fn hook_status(&self) -> Result<Value, String> {
        let s = self.read_settings()?;
        let installed = s
            .pointer("/hooks/PreToolUse")
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(Self::is_ours));
        Ok(json!({
            "supported": true,
            "installed": installed,
            "settingsPath": self.settings_path(),
            "backupExists": self.backup_path().is_file(),
        }))
    }

    /// Add the `PreToolUse` hook. The original `settings.json` is copied once to `settings.json.rustydeck-backup`.
    pub fn install_hook(&self) -> Result<Value, String> {
        let mut s = self.read_settings()?;
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        if self.settings_path().is_file() && !self.backup_path().exists() {
            std::fs::copy(self.settings_path(), self.backup_path())
                .map_err(|e| format!("cannot back up settings.json: {e}"))?;
        }
        let root = s
            .as_object_mut()
            .ok_or("settings.json is not a JSON object")?;
        let hooks = root
            .entry("hooks")
            .or_insert_with(|| Value::Object(Map::new()));
        let hooks = hooks
            .as_object_mut()
            .ok_or("settings.json `hooks` is not an object")?;
        let list = hooks.entry("PreToolUse").or_insert_with(|| json!([]));
        let list = list
            .as_array_mut()
            .ok_or("settings.json `hooks.PreToolUse` is not a list")?;
        list.retain(|e| !Self::is_ours(e));
        list.push(json!({
            "matcher": "*",
            "hooks": [{"type": "command", "command": self.hook_command(), "timeout": 120}],
        }));
        let text = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
        write_atomic(&self.settings_path(), &text)
            .map_err(|e| format!("cannot write settings.json: {e}"))?;
        self.hook_status()
    }

    /// Remove only the entries this plugin wrote. Other hooks stay as they are.
    pub fn uninstall_hook(&self) -> Result<Value, String> {
        if !self.settings_path().is_file() {
            return self.hook_status();
        }
        let mut s = self.read_settings()?;
        if let Some(list) = s
            .pointer_mut("/hooks/PreToolUse")
            .and_then(Value::as_array_mut)
        {
            list.retain(|e| !Self::is_ours(e));
            let empty = list.is_empty();
            if empty {
                if let Some(h) = s.get_mut("hooks").and_then(Value::as_object_mut) {
                    h.remove("PreToolUse");
                    if h.is_empty() {
                        if let Some(r) = s.as_object_mut() {
                            r.remove("hooks");
                        }
                    }
                }
            }
        }
        let text = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
        write_atomic(&self.settings_path(), &text)
            .map_err(|e| format!("cannot write settings.json: {e}"))?;
        self.hook_status()
    }
}

impl AiProvider for Claude {
    fn configure(&mut self, init: &Value) {
        if let Some(d) = setting_str(init, "claudeDir") {
            self.dir = PathBuf::from(d);
        }
        if let Some(p) = init.pointer("/host/port").and_then(Value::as_u64) {
            self.port = u16::try_from(p).unwrap_or(self.port);
        }
        if let Some(t) = init.pointer("/host/tokenFile").and_then(Value::as_str) {
            self.token_file = PathBuf::from(t);
        }
        self.token_limit = setting_u64(init, "tokenLimit").unwrap_or(0);
        if let Some(h) = setting_u64(init, "windowHours").filter(|h| (1..=168).contains(h)) {
            self.window_hours = h;
        }
        let _ = mtime_ms; // keeps the import used when tests are off
    }

    fn snapshot(&mut self, topic: &str) -> Result<Value, String> {
        match topic {
            "sessions" => self.sessions(),
            "quota" => self.quota(),
            "hook" => self.hook_status(),
            other => Err(format!("unknown topic {other}")),
        }
    }

    fn act(&mut self, action: &str, _args: &Value) -> Result<Value, String> {
        match action {
            "installHook" => self.install_hook(),
            "uninstallHook" => self.uninstall_hook(),
            "hookStatus" => self.hook_status(),
            other => Err(format!("unknown action {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    const SESSION: &str = include_str!("../../tests/fixtures/claude-session.jsonl");
    /// 2026-12-15T04:00:00Z
    const NOW: u64 = 1_797_307_200_000;

    fn setup() -> (tempfile::TempDir, Claude) {
        let t = tempfile::tempdir().unwrap();
        let proj = t.path().join("projects").join("-code-rustydeck");
        std::fs::create_dir_all(&proj).unwrap();
        let f = proj.join("abc123.jsonl");
        std::fs::write(&f, SESSION).unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&f).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_millis(NOW - 30_000))
            .unwrap();
        let c = Claude {
            dir: t.path().to_path_buf(),
            exe: PathBuf::from("C:\\x\\rd-ai-provider.exe"),
            now: Some(NOW),
            ..Claude::default()
        };
        (t, c)
    }

    #[test]
    fn sessions_from_fixture() {
        let (_t, mut c) = setup();
        let v = c.snapshot("sessions").unwrap();
        let s = &v["sessions"][0];
        assert_eq!(s["id"], "sess-1");
        assert_eq!(s["project"], "rustydeck");
        assert_eq!(s["model"], "claude-sonnet-4");
        assert_eq!(s["lastTool"], "Bash");
        // the Bash tool_use has no tool_result yet
        assert_eq!(s["status"], "tool");
        // duplicate streaming entries of one message count once: 100+50 and 10+5
        assert_eq!(s["tokens"]["input"], 110);
        assert_eq!(s["tokens"]["output"], 55);
        assert_eq!(v["active"], 1);
    }

    #[test]
    fn quota_counts_window_and_percent_only_with_limit() {
        let (_t, mut c) = setup();
        let q = c.snapshot("quota").unwrap();
        assert_eq!(q["requests"], 2);
        assert_eq!(q["counted"], 110 + 55 + 7);
        assert!(q["percent"].is_null() && q["limit"].is_null());
        c.token_limit = 1720;
        let q = c.snapshot("quota").unwrap();
        assert_eq!(q["percent"].as_f64().unwrap().round(), 10.0);
        // the first entry is 2026-12-15T03:00:05Z, so the window ends 5 h later
        assert_eq!(
            q["resetsAt"],
            parse_iso_ms("2026-12-15T08:00:05.000Z").unwrap()
        );
        // an old window sees nothing
        c.now = Some(NOW + 6 * 3_600_000);
        assert_eq!(c.snapshot("quota").unwrap()["requests"], 0);
    }

    #[test]
    fn missing_data_is_unavailable_not_zero() {
        let c = Claude {
            dir: PathBuf::from("Z:\\nope"),
            now: Some(NOW),
            ..Claude::default()
        };
        let mut c = c;
        assert!(c.snapshot("sessions").is_err());
        assert!(c.snapshot("quota").is_err());
    }

    #[test]
    fn hook_install_backs_up_is_idempotent_and_uninstall_keeps_other_hooks() {
        let t = tempfile::tempdir().unwrap();
        let mut c = Claude {
            dir: t.path().to_path_buf(),
            exe: PathBuf::from("C:\\x\\rd-ai-provider.exe"),
            ..Claude::default()
        };
        let original = json!({
            "model": "opus",
            "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "mine.sh"}]}], "Stop": []}
        });
        std::fs::write(c.settings_path(), original.to_string()).unwrap();
        c.install_hook().unwrap();
        let st = c.install_hook().unwrap();
        assert_eq!(st["installed"], true);
        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(c.settings_path()).unwrap()).unwrap();
        assert_eq!(now["model"], "opus");
        assert_eq!(
            now["hooks"]["PreToolUse"].as_array().unwrap().len(),
            2,
            "installing twice adds one entry"
        );
        let backup: Value =
            serde_json::from_str(&std::fs::read_to_string(c.backup_path()).unwrap()).unwrap();
        assert_eq!(backup, original);
        let st = c.act("uninstallHook", &Value::Null).unwrap();
        assert_eq!(st["installed"], false);
        let after: Value =
            serde_json::from_str(&std::fs::read_to_string(c.settings_path()).unwrap()).unwrap();
        assert_eq!(after, original);
    }

    #[test]
    fn invalid_settings_json_is_never_overwritten() {
        let t = tempfile::tempdir().unwrap();
        let c = Claude {
            dir: t.path().to_path_buf(),
            ..Claude::default()
        };
        std::fs::write(c.settings_path(), "{ not json").unwrap();
        assert!(c.install_hook().is_err());
        assert_eq!(
            std::fs::read_to_string(c.settings_path()).unwrap(),
            "{ not json"
        );
        assert!(!c.backup_path().exists());
    }

    #[test]
    fn uninstall_with_no_settings_file_is_fine_and_hook_command_has_marker() {
        let t = tempfile::tempdir().unwrap();
        let mut c = Claude {
            dir: t.path().to_path_buf(),
            port: 47690,
            token_file: PathBuf::from("C:\\t\\local-token"),
            ..Claude::default()
        };
        assert_eq!(c.uninstall_hook().unwrap()["installed"], false);
        assert!(!c.settings_path().exists());
        let cmd = c.hook_command();
        assert!(
            cmd.contains(HOOK_MARKER)
                && cmd.contains("--port 47690")
                && cmd.contains("local-token")
        );
        let _ = c.act("hookStatus", &Value::Null).unwrap();
    }
}

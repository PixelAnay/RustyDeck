//! First-party AI plugins (BLUEPRINT 16.6): `ai-claude-code` and `ai-codex`. Both are process providers served by
//! the `rd-ai-provider` helper, which speaks the JSON-RPC protocol of [`crate::process`] over stdio. Everything
//! here is plain std (no async), so the helper stays small.

pub mod claude;
pub mod codex;
pub mod hookcli;

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

pub const MIN_INTERVAL: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(50);

/// What a provider offers to the serve loop.
pub trait AiProvider {
    fn configure(&mut self, init: &Value);
    fn snapshot(&mut self, topic: &str) -> Result<Value, String>;
    fn act(&mut self, action: &str, args: &Value) -> Result<Value, String>;
}

struct Demand {
    every: Duration,
    next: Instant,
    last: Option<Value>,
}

fn send(out: &mut dyn Write, method: &str, params: &Value) -> std::io::Result<()> {
    let line = json!({"jsonrpc": "2.0", "method": method, "params": params});
    writeln!(out, "{line}")?;
    out.flush()
}

/// Serve the protocol until `shutdown` or end of input. Publishes only when a snapshot changed.
pub fn serve<R, W>(input: R, mut out: W, provider: &mut dyn AiProvider) -> std::io::Result<()>
where
    R: BufRead + Send + 'static,
    W: Write,
{
    let (tx, rx) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in input.lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let mut demand: BTreeMap<String, Demand> = BTreeMap::new();
    loop {
        match rx.recv_timeout(TICK) {
            Ok(msg) => {
                let params = msg.get("params").cloned().unwrap_or(Value::Null);
                match msg.get("method").and_then(Value::as_str) {
                    Some("initialize") => provider.configure(&params),
                    Some("demand") => {
                        let topic = params
                            .get("topic")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        match params.get("every").and_then(Value::as_u64) {
                            Some(ms) => {
                                let every = Duration::from_millis(ms).max(MIN_INTERVAL);
                                let keep = demand.remove(&topic).and_then(|d| d.last);
                                demand.insert(
                                    topic,
                                    Demand {
                                        every,
                                        next: Instant::now(),
                                        last: keep,
                                    },
                                );
                            }
                            None => {
                                demand.remove(&topic);
                            }
                        }
                    }
                    Some("act") => {
                        let id = params.get("id").cloned().unwrap_or(Value::Null);
                        let action = params
                            .get("action")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let args = params.get("args").cloned().unwrap_or(Value::Null);
                        let reply = match provider.act(action, &args) {
                            Ok(data) => json!({"id": id, "ok": true, "data": data}),
                            Err(e) => json!({"id": id, "ok": false, "error": e}),
                        };
                        send(&mut out, "result", &reply)?;
                    }
                    Some("shutdown") => return Ok(()),
                    _ => {}
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        let now = Instant::now();
        for (topic, d) in &mut demand {
            if d.next > now {
                continue;
            }
            d.next = now + d.every;
            match provider.snapshot(topic) {
                Ok(v) => {
                    if d.last.as_ref() != Some(&v) {
                        send(&mut out, "publish", &json!({"topic": topic, "value": v}))?;
                        d.last = Some(v);
                    }
                }
                Err(e) => {
                    d.last = None;
                    send(
                        &mut out,
                        "unavailable",
                        &json!({"topic": topic, "reason": e}),
                    )?;
                }
            }
        }
    }
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub fn mtime_ms(p: &Path) -> Option<u64> {
    fs::metadata(p)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

/// The last `max` bytes of a file as text, starting at a line boundary.
pub fn read_tail(path: &Path, max: u64) -> std::io::Result<String> {
    let mut f = fs::File::open(path)?;
    let len = f.metadata()?.len();
    let start = len.saturating_sub(max);
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::new();
    f.take(max).read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    if start > 0 {
        return Ok(text
            .split_once('\n')
            .map(|(_, rest)| rest.to_string())
            .unwrap_or_default());
    }
    Ok(text)
}

/// `2026-12-15T03:55:12.345Z` to Unix milliseconds. UTC only.
pub fn parse_iso_ms(s: &str) -> Option<u64> {
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(str::parse::<i64>);
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let time = time.trim_end_matches('Z');
    let time = time.split(['+', '-']).next()?;
    let (hms, frac) = time.split_once('.').unwrap_or((time, "0"));
    let mut t = hms.split(':').map(str::parse::<i64>);
    let (h, mi, sec) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    let ms: i64 = format!("{frac:0<3}")[..3].parse().ok()?;
    // days from civil (Howard Hinnant)
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let total = ((days * 24 + h) * 60 + mi) * 60 + sec;
    u64::try_from(total * 1000 + ms).ok()
}

pub fn project_name(cwd: &str) -> String {
    cwd.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// `*.jsonl` files below `dir` up to `depth` levels, newest first.
pub fn jsonl_files(dir: &Path, depth: u32) -> Vec<(PathBuf, u64)> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0u32)];
    while let Some((d, lvl)) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() && lvl < depth {
                stack.push((p, lvl + 1));
            } else if ft.is_file() && p.extension().is_some_and(|x| x == "jsonl") {
                if let Some(t) = mtime_ms(&p) {
                    out.push((p, t));
                }
            }
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.1));
    out
}

pub fn setting_str(init: &Value, key: &str) -> Option<String> {
    init.get("settings")?
        .get(key)?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn setting_u64(init: &Value, key: &str) -> Option<u64> {
    let v = init.get("settings")?.get(key)?;
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// Write a file by temp file and rename.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("rustydeck-tmp");
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_parse() {
        assert_eq!(parse_iso_ms("1970-01-01T00:00:01.5Z"), Some(1500));
        assert_eq!(
            parse_iso_ms("2026-12-15T04:00:00.000Z"),
            Some(1_797_307_200_000)
        );
        assert_eq!(parse_iso_ms("nonsense"), None);
    }

    #[test]
    fn project_names() {
        assert_eq!(project_name("C:\\Code\\RustyDeck"), "RustyDeck");
        assert_eq!(project_name("/home/a/proj/"), "proj");
    }

    struct Echo;
    impl AiProvider for Echo {
        fn configure(&mut self, _: &Value) {}
        fn snapshot(&mut self, topic: &str) -> Result<Value, String> {
            if topic == "bad" {
                Err("broken".into())
            } else {
                Ok(json!({"t": topic}))
            }
        }
        fn act(&mut self, action: &str, _: &Value) -> Result<Value, String> {
            if action == "ok" {
                Ok(json!(1))
            } else {
                Err("nope".into())
            }
        }
    }

    #[test]
    fn serve_publishes_once_answers_acts_and_stops() {
        let input = concat!(
            r#"{"method":"initialize","params":{}}"#,
            "\n",
            r#"{"method":"demand","params":{"topic":"sessions","every":2000}}"#,
            "\n",
            r#"{"method":"demand","params":{"topic":"bad","every":2000}}"#,
            "\n",
            r#"{"method":"act","params":{"id":7,"action":"ok","args":{}}}"#,
            "\n",
            r#"{"method":"act","params":{"id":8,"action":"x","args":{}}}"#,
            "\n",
        );
        // The reader ends at end of input, which ends the loop after the work above ran.
        let mut out = Vec::new();
        let reader = std::io::Cursor::new(input.as_bytes().to_vec());
        serve(reader, &mut out, &mut Echo).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains(r#""id":7"#) && text.contains(r#""ok":true"#));
        assert!(text.contains(r#""id":8"#) && text.contains(r#""error":"nope""#));
        assert!(text.contains(r#""method":"publish""#) && text.contains(r#""topic":"sessions""#));
        assert!(text.contains(r#""method":"unavailable""#) && text.contains("broken"));
    }
}

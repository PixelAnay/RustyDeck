//! Condition evaluation against [`Facts`].

use serde_json::Value;

use crate::model::{Cond, Op};

/// What the engine can see. The agent implements it over the hub and the clock.
pub trait Facts {
    /// Last value of a topic, if known.
    fn topic(&self, name: &str) -> Option<Value>;
    fn now_ms(&self) -> u64;
    /// Local time as minutes since midnight.
    fn local_minutes(&self) -> u16;
    /// Local weekday, 0 = Monday.
    fn local_weekday(&self) -> u8;
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn field(f: &dyn Facts, topic: &str, key: &str) -> Option<Value> {
    f.topic(topic)?.get(key).cloned().filter(|v| !v.is_null())
}

fn flag(f: &dyn Facts, topic: &str, key: &str) -> bool {
    field(f, topic, key)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn in_window(now: u16, from: u16, to: u16) -> bool {
    match from.cmp(&to) {
        std::cmp::Ordering::Equal => true,
        std::cmp::Ordering::Less => now >= from && now < to,
        std::cmp::Ordering::Greater => now >= from || now < to,
    }
}

/// True when `now` lies inside the optional hours window.
#[must_use]
pub fn hours_ok(hours: Option<(u16, u16)>, f: &dyn Facts) -> bool {
    hours.is_none_or(|(a, b)| in_window(f.local_minutes(), a, b))
}

fn compare(have: &Value, op: Op, want: &Value) -> bool {
    if let (Some(a), Some(b)) = (num(have), num(want)) {
        return match op {
            Op::Gt => a > b,
            Op::Ge => a >= b,
            Op::Lt => a < b,
            Op::Le => a <= b,
            Op::Eq => (a - b).abs() < f64::EPSILON,
            Op::Ne => (a - b).abs() >= f64::EPSILON,
        };
    }
    let (a, b) = (
        have.as_str()
            .map_or_else(|| have.to_string(), str::to_owned),
        want.as_str()
            .map_or_else(|| want.to_string(), str::to_owned),
    );
    match op {
        Op::Eq => a == b,
        Op::Ne => a != b,
        _ => false,
    }
}

/// Program names match without case and without a trailing .exe, so Chrome.exe and chrome are the same.
fn same_program(a: &str, b: &str) -> bool {
    let bare = |s: &str| {
        let s = s.trim().to_ascii_lowercase();
        s.strip_suffix(".exe")
            .map_or_else(|| s.clone(), str::to_owned)
    };
    bare(a) == bare(b)
}

/// Evaluate a condition. Unknown values make a leaf false, never true.
#[must_use]
pub fn eval(c: &Cond, f: &dyn Facts) -> bool {
    match c {
        Cond::All(v) => v.iter().all(|c| eval(c, f)),
        Cond::Any(v) => v.iter().any(|c| eval(c, f)),
        Cond::Not(c) => !eval(c, f),
        Cond::CpuAbove(t) => field(f, "sys.cpu", "usage")
            .and_then(|v| num(&v))
            .is_some_and(|v| v > *t),
        Cond::CpuTempAbove(t) => field(f, "sys.cpu", "tempC")
            .and_then(|v| num(&v))
            .is_some_and(|v| v > *t),
        Cond::MediaPlaying => {
            field(f, "media.now", "state").is_some_and(|v| v.as_str() == Some("playing"))
                || flag(f, "media.now", "playing")
        }
        Cond::AppInFront(a) => field(f, "app.front", "app")
            .is_some_and(|v| v.as_str().is_some_and(|v| same_program(v, a))),
        Cond::ProcessRunning(p) => field(f, "proc.list", "names")
            .and_then(|v| v.as_array().cloned())
            .is_some_and(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .any(|n| same_program(n, p))
            }),
        Cond::MicInUse => flag(f, "sys.privacy", "micInUse"),
        Cond::CameraInUse => flag(f, "sys.privacy", "cameraInUse"),
        Cond::IdleFor(s) => field(f, "input.idle", "seconds")
            .and_then(|v| num(&v))
            .is_some_and(|v| v >= *s as f64),
        Cond::TimeBetween(a, b) => in_window(f.local_minutes(), *a, *b),
        Cond::PushCompare { key, op, value } => {
            field(f, &format!("push.{key}"), "value").is_some_and(|v| compare(&v, *op, value))
        }
        Cond::PushStale { key, seconds } => {
            let updated = field(f, &format!("push.{key}"), "updatedMs").and_then(|v| v.as_u64());
            updated.is_none_or(|u| f.now_ms().saturating_sub(u) >= seconds.saturating_mul(1000))
        }
        Cond::PhoneBatteryBelow(t) => field(f, "phone.battery", "level")
            .and_then(|v| num(&v))
            .is_some_and(|v| v < *t),
        Cond::PhoneBatteryAbove(t) => field(f, "phone.battery", "level")
            .and_then(|v| num(&v))
            .is_some_and(|v| v > *t),
        Cond::SessionLocked => flag(f, "session.lock", "locked"),
        Cond::Plugin(t) => match f.topic(t) {
            Some(Value::Bool(b)) => b,
            Some(v) => v.get("active").and_then(Value::as_bool).unwrap_or(false),
            None => false,
        },
    }
}

#[cfg(test)]
mod program_tests {
    use super::same_program;

    #[test]
    fn programs_match_without_case_or_exe() {
        assert!(same_program("chrome", "Chrome.EXE"));
        assert!(same_program(" zoom.exe ", "zoom"));
        assert!(!same_program("chrome", "chromium"));
    }
}

//! Topics the rules engine and phone care read: `app.front`, `proc.list`, `input.idle`, `session.lock`, `pc.locked`
//! and `phone.battery` (BLUEPRINT 17.3, docs/topics-m7.md).
//!
//! Each source runs only while a client or an enabled rule watches its topic (see `demand.rs`). A value the OS
//! does not report is `null` or the topic is unavailable, never `0`. Process names are lowercase for the lists and
//! carry no `.exe`, which is what the rule conditions compare against.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

use super::pc::{blocking, blocking_sampler, PollSource, Reading, SamplerFn};
use crate::actions::{ActionError, ActionSpec, Risk};
use crate::hub::Hub;
use crate::source::{Source, SourceCtx, SourceError, TopicSpec};

pub const FRONT: &str = "app.front";
pub const PROCS: &str = "proc.list";
pub const IDLE: &str = "input.idle";
pub const LOCK: &str = "session.lock";
pub const PC_LOCKED: &str = "pc.locked";
pub const PHONE_BATTERY: &str = "phone.battery";
/// The action a phone (through its panel) calls to report its battery.
pub const PHONE_BATTERY_ACTION: &str = "phone.battery";

/// Most process names in `proc.list`.
const MAX_NAMES: usize = 2000;
const RETRY: Duration = Duration::from_secs(30);

/// `app.front` payload: the program of the window in front, `null` when no window has focus.
pub fn front_payload(app: Option<&str>, title: &str) -> Value {
    json!({
        "app": app.map(clean_name),
        "title": (app.is_some() && !title.is_empty()).then_some(title),
    })
}

/// Lowercase without `.exe`, the form both the lists and the rule conditions use.
fn clean_name(raw: &str) -> String {
    let lower = raw.trim().to_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

/// `proc.list` payload: every running program once, sorted. A busy machine has a few hundred.
pub fn procs_payload(raw: &[String]) -> Value {
    let names: BTreeSet<String> = raw
        .iter()
        .map(|n| clean_name(n))
        .filter(|n| !n.is_empty())
        .collect();
    let total = names.len();
    let names: Vec<String> = names.into_iter().take(MAX_NAMES).collect();
    json!({"names": names, "count": total})
}

/// `input.idle` payload.
pub fn idle_payload(seconds: u64) -> Value {
    json!({"seconds": seconds})
}

/// `session.lock` payload. `pc.locked` is the bare boolean.
pub fn lock_payload(locked: bool) -> Value {
    json!({"locked": locked})
}

/// `phone.battery` from the arguments of the report action: a whole `level` from 0 to 100 and an optional
/// `charging` flag. Anything else is refused.
pub fn battery_payload(args: &Value) -> Result<Value, String> {
    let level = args
        .get("level")
        .and_then(Value::as_u64)
        .filter(|l| *l <= 100)
        .ok_or("args.level must be a whole number from 0 to 100")?;
    let charging = match args.get("charging") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Err("args.charging must be true or false".into()),
    };
    Ok(json!({"level": level, "charging": charging}))
}

/// The code-registered action for the battery report.
pub fn phone_action_specs() -> Vec<ActionSpec> {
    vec![ActionSpec {
        id: PHONE_BATTERY_ACTION.into(),
        label: None,
        risk: Risk::Safe,
        kind: "phone".into(),
        enabled: None,
        max_per_sec: Some(2),
        options: Value::Null,
    }]
}

/// Run a `phone` action: publish what the phone reported.
pub fn run_phone_action(hub: &Hub, spec: &ActionSpec, args: &Value) -> Result<(), ActionError> {
    match spec.id.as_str() {
        PHONE_BATTERY_ACTION => {
            hub.publish(
                PHONE_BATTERY,
                battery_payload(args).map_err(ActionError::InvalidArgs)?,
            );
            Ok(())
        }
        other => Err(ActionError::NotAvailable(format!(
            "unknown phone action {other}"
        ))),
    }
}

// ---- Windows readings ---------------------------------------------------------------------------------------

#[cfg(windows)]
mod win {
    use super::{front_payload, idle_payload, Reading};
    use rd_platform_windows::{mixer::process_name, pcstate};

    pub fn front() -> Reading {
        let name = pcstate::foreground().map(|(pid, title)| (process_name(pid), title));
        match name {
            Some((Some(app), title)) => Reading::Value(front_payload(Some(&app), &title)),
            _ => Reading::Value(front_payload(None, "")),
        }
    }

    pub fn idle() -> Reading {
        pcstate::idle_seconds().map_or_else(
            || Reading::Failed("Windows gave no idle time".into()),
            |s| Reading::Value(idle_payload(s)),
        )
    }

    pub fn locked() -> Option<bool> {
        pcstate::session_locked()
    }
}

#[cfg(not(windows))]
mod win {
    use super::Reading;

    pub fn front() -> Reading {
        Reading::NotSupported
    }

    pub fn idle() -> Reading {
        Reading::NotSupported
    }

    pub fn locked() -> Option<bool> {
        None
    }
}

fn procs_sampler() -> SamplerFn {
    let sys = Arc::new(Mutex::new(System::new()));
    Box::new(move || {
        let sys = Arc::clone(&sys);
        Box::pin(async move {
            let read = blocking(move || {
                let mut s = sys.lock().unwrap_or_else(PoisonError::into_inner);
                s.refresh_processes_specifics(
                    ProcessesToUpdate::All,
                    true,
                    ProcessRefreshKind::nothing(),
                );
                let raw: Vec<String> = s
                    .processes()
                    .values()
                    .map(|p| p.name().to_string_lossy().into_owned())
                    .collect();
                procs_payload(&raw)
            })
            .await;
            read.map_or_else(
                || Reading::Failed("sampling task failed".into()),
                Reading::Value,
            )
        })
    })
}

/// `session.lock` and `pc.locked` come from one reading, so they are one source with two topics.
pub struct LockSource;

const LOCK_SPECS: [TopicSpec; 2] = [
    TopicSpec {
        name: LOCK,
        min_interval: Duration::from_secs(2),
    },
    TopicSpec {
        name: PC_LOCKED,
        min_interval: Duration::from_secs(2),
    },
];

impl Source for LockSource {
    fn id(&self) -> &'static str {
        "pc.lock"
    }

    fn topics(&self) -> &[TopicSpec] {
        &LOCK_SPECS
    }

    fn run(&self, ctx: SourceCtx) -> BoxFuture<'static, Result<(), SourceError>> {
        Box::pin(async move {
            loop {
                let state = blocking(win::locked).await.flatten();
                let wait = if let Some(locked) = state {
                    ctx.publish(LOCK, lock_payload(locked));
                    ctx.publish(PC_LOCKED, locked);
                    ctx.interval()
                } else {
                    let why = if cfg!(windows) {
                        "not_available"
                    } else {
                        "not_supported"
                    };
                    ctx.unavailable(LOCK, why);
                    ctx.unavailable(PC_LOCKED, why);
                    RETRY
                };
                if !ctx.sleep(wait).await {
                    return Ok(());
                }
            }
        })
    }
}

/// The sources of this module.
pub fn all() -> Vec<Arc<dyn Source>> {
    vec![
        Arc::new(PollSource::new("pc.front", FRONT, 10, || {
            blocking_sampler(win::front)
        })),
        Arc::new(PollSource::new("pc.proclist", PROCS, 20, procs_sampler)),
        Arc::new(PollSource::new("pc.idle", IDLE, 20, || {
            blocking_sampler(win::idle)
        })),
        Arc::new(LockSource),
    ]
}

/// Capability names with the reason when one is missing, for the editor badges.
pub fn capability_report() -> Vec<(&'static str, Result<(), String>)> {
    let win_only = |name: &'static str| -> (&'static str, Result<(), String>) {
        if cfg!(windows) {
            (name, Ok(()))
        } else {
            (name, Err("Only available on Windows for now.".into()))
        }
    };
    vec![
        ("proc.list", Ok(())),
        win_only("app.front"),
        win_only("input.idle"),
        win_only("session.lock"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::sync::CancellationToken;

    #[test]
    fn front_app_is_lowercase_without_exe_and_null_without_focus() {
        let p = front_payload(Some("Chrome.EXE"), "Inbox");
        assert_eq!(p["app"], "chrome");
        assert_eq!(p["title"], "Inbox");
        let none = front_payload(None, "ignored");
        assert_eq!(none["app"], Value::Null);
        assert_eq!(none["title"], Value::Null);
        assert_eq!(front_payload(Some("a"), "")["title"], Value::Null);
    }

    #[test]
    fn process_names_are_unique_sorted_and_clean() {
        let raw: Vec<String> = ["Zoom.exe", "chrome.exe", "Chrome.exe", "", "  ", "svchost"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let p = procs_payload(&raw);
        assert_eq!(p["names"], json!(["chrome", "svchost", "zoom"]));
        assert_eq!(p["count"], 3);
    }

    #[test]
    fn process_list_is_capped_but_counts_everything() {
        let raw: Vec<String> = (0..MAX_NAMES + 50).map(|i| format!("p{i:05}")).collect();
        let p = procs_payload(&raw);
        assert_eq!(p["names"].as_array().unwrap().len(), MAX_NAMES);
        assert_eq!(p["count"], MAX_NAMES + 50);
    }

    #[test]
    fn battery_report_validates_its_arguments() {
        let ok = battery_payload(&json!({"level": 42, "charging": true})).unwrap();
        assert_eq!(ok, json!({"level": 42, "charging": true}));
        assert_eq!(
            battery_payload(&json!({"level": 0})).unwrap(),
            json!({"level": 0, "charging": null})
        );
        for bad in [
            json!({}),
            json!({"level": 101}),
            json!({"level": -1}),
            json!({"level": 5.5}),
            json!({"level": "50"}),
            json!({"level": 50, "charging": "yes"}),
        ] {
            assert!(battery_payload(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn phone_battery_action_publishes_the_topic() {
        let hub = Hub::new();
        let spec = phone_action_specs().remove(0);
        run_phone_action(&hub, &spec, &json!({"level": 17})).unwrap();
        let (_, v) = hub.snapshot(PHONE_BATTERY).unwrap();
        assert_eq!(v["level"], 17);
        let err = run_phone_action(&hub, &spec, &json!({"level": 500})).unwrap_err();
        assert_eq!(err.code(), "invalid_args");
        assert_eq!(hub.snapshot(PHONE_BATTERY).unwrap().1["level"], 17);
    }

    #[test]
    fn sources_cover_the_topics_the_rules_read() {
        let mut names: Vec<_> = all()
            .iter()
            .flat_map(|s| s.topics().iter().map(|t| t.name))
            .collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "app.front",
                "input.idle",
                "pc.locked",
                "proc.list",
                "session.lock"
            ]
        );
    }

    #[tokio::test]
    async fn lock_source_publishes_both_topics_or_marks_them_unavailable() {
        let hub = Arc::new(Hub::new());
        let cancel = CancellationToken::new();
        let ctx = SourceCtx::new(hub.clone(), cancel.clone(), LOCK_SPECS.to_vec());
        let task = tokio::spawn(LockSource.run(ctx));
        tokio::time::sleep(Duration::from_millis(300)).await;
        cancel.cancel();
        task.await.unwrap().unwrap();
        if cfg!(windows) {
            // A real machine answers; a CI service session may not.
            let have = hub.snapshot(PC_LOCKED).is_some();
            assert_eq!(have, hub.snapshot(LOCK).is_some());
            if let Some((_, v)) = hub.snapshot(PC_LOCKED) {
                assert!(v.is_boolean());
            }
        } else {
            assert!(hub.snapshot(PC_LOCKED).is_none());
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_readings_do_not_panic() {
        assert!(matches!(
            win::front(),
            Reading::Value(_) | Reading::Failed(_)
        ));
        assert!(matches!(
            win::idle(),
            Reading::Value(_) | Reading::Failed(_)
        ));
        let _ = win::locked();
    }
}

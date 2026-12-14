//! Rule model and strict parsing of the `rules` config section (BLUEPRINT 17.3).

use std::fmt::Write as _;

use serde_json::{Map, Value};

pub const MAX_RULES: usize = 200;
pub const MAX_CONDITIONS: usize = 20;
pub const MAX_DEPTH: usize = 3;
pub const MAX_ACTIONS: usize = 10;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RuleError {
    #[error("`rules` must be an array of tables")]
    NotAnArray,
    #[error("too many rules (max {MAX_RULES})")]
    TooManyRules,
    #[error("rule #{index}: {message}")]
    Rule { index: usize, message: String },
    #[error("duplicate rule id `{0}`")]
    Duplicate(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Gt,
    Ge,
    Lt,
    Le,
    Eq,
    Ne,
}

impl Op {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            ">" | "gt" | "above" => Self::Gt,
            ">=" | "ge" => Self::Ge,
            "<" | "lt" | "below" => Self::Lt,
            "<=" | "le" => Self::Le,
            "==" | "=" | "eq" => Self::Eq,
            "!=" | "ne" => Self::Ne,
            _ => return None,
        })
    }

    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::Gt => "is above",
            Self::Ge => "is at least",
            Self::Lt => "is below",
            Self::Le => "is at most",
            Self::Eq => "is",
            Self::Ne => "is not",
        }
    }
}

/// A typed condition. Each variant reads fixed topics (see `docs/topics-m7.md`); an unknown value is never true.
#[derive(Debug, Clone, PartialEq)]
pub enum Cond {
    All(Vec<Cond>),
    Any(Vec<Cond>),
    Not(Box<Cond>),
    CpuAbove(f64),
    CpuTempAbove(f64),
    MediaPlaying,
    AppInFront(String),
    ProcessRunning(String),
    MicInUse,
    CameraInUse,
    IdleFor(u64),
    /// Local time window `from..to` in minutes since midnight; wraps over midnight when `from > to`.
    TimeBetween(u16, u16),
    PushCompare {
        key: String,
        op: Op,
        value: Value,
    },
    /// No update of `push.<key>` for this many seconds (or never received).
    PushStale {
        key: String,
        seconds: u64,
    },
    PhoneBatteryBelow(f64),
    PhoneBatteryAbove(f64),
    SessionLocked,
    /// Plugin-defined condition, `topic` is truthy (`plugin.<id>.<topic>` field `active`, or the value itself).
    Plugin(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    GotoPage {
        page: String,
        countdown: u32,
    },
    Notify(Map<String, Value>),
    SetPush {
        key: String,
        value: Value,
    },
    RunShortcut {
        id: String,
        undo_id: Option<String>,
    },
    NightMode {
        on: bool,
    },
    PluginAction {
        id: String,
        args: Value,
        undo_id: Option<String>,
    },
}

impl Action {
    /// The action that reverses this one when a `while_active` rule ends, if there is one.
    #[must_use]
    pub fn inverse(&self) -> Option<Self> {
        match self {
            Self::NightMode { on } => Some(Self::NightMode { on: !on }),
            Self::GotoPage { .. } => Some(Self::GotoPage {
                page: "back".into(),
                countdown: 0,
            }),
            Self::RunShortcut {
                undo_id: Some(id), ..
            } => Some(Self::RunShortcut {
                id: id.clone(),
                undo_id: None,
            }),
            Self::PluginAction {
                undo_id: Some(id),
                args,
                ..
            } => Some(Self::PluginAction {
                id: id.clone(),
                args: args.clone(),
                undo_id: None,
            }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub when: Cond,
    /// The condition must hold this many seconds before the rule fires.
    pub for_secs: u64,
    pub then: Vec<Action>,
    pub while_active: bool,
    pub cooldown_secs: u64,
    /// 0 = Monday .. 6 = Sunday. Empty = every day.
    pub days: Vec<u8>,
    pub hours: Option<(u16, u16)>,
    pub priority: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuleSet {
    pub rules: Vec<Rule>,
    /// Pause-all deadline in epoch milliseconds (`paused_until`).
    pub paused_until_ms: u64,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Push keys: `[a-z0-9._-]{1,64}` (BLUEPRINT 17.1).
#[must_use]
pub fn valid_push_key(k: &str) -> bool {
    !k.is_empty()
        && k.len() <= 64
        && k.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

fn s<'a>(o: &'a Map<String, Value>, k: &str) -> Result<&'a str, String> {
    let k = k
        .split('|')
        .find(|k| o.contains_key(*k))
        .unwrap_or_else(|| k.split('|').next().unwrap_or(k));
    o.get(k)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.len() <= 200)
        .ok_or_else(|| format!("`{k}` must be a non-empty text"))
}

fn n(o: &Map<String, Value>, k: &str) -> Result<f64, String> {
    let k = k
        .split('|')
        .find(|k| o.contains_key(*k))
        .unwrap_or_else(|| k.split('|').next().unwrap_or(k));
    o.get(k)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("`{k}` must be a number"))
}

#[allow(clippy::cast_sign_loss)] // range checked just below
fn u(o: &Map<String, Value>, k: &str) -> Result<u64, String> {
    let v = n(o, k)?;
    if (0.0..=31_536_000.0).contains(&v) {
        Ok(v as u64)
    } else {
        Err(format!("`{k}` must be between 0 and 31536000"))
    }
}

fn opt_u(o: &Map<String, Value>, k: &str) -> Result<u64, String> {
    if k.split('|').any(|k| o.contains_key(k)) {
        u(o, k)
    } else {
        Ok(0)
    }
}

/// `"HH:MM"` to minutes since midnight.
pub fn parse_hhmm(t: &str) -> Option<u16> {
    let (h, m) = t.split_once(':')?;
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

fn parse_cond(v: &Value, depth: usize, count: &mut usize) -> Result<Cond, String> {
    if depth > MAX_DEPTH {
        return Err(format!("conditions nest deeper than {MAX_DEPTH} levels"));
    }
    let o = v.as_object().ok_or("a condition must be a table")?;
    for (key, ctor) in [("all", 0), ("any", 1)] {
        if let Some(list) = o.get(key) {
            let list = list
                .as_array()
                .ok_or_else(|| format!("`{key}` must be a list"))?;
            if list.is_empty() {
                return Err(format!("`{key}` must not be empty"));
            }
            let items = list
                .iter()
                .map(|c| parse_cond(c, depth + 1, count))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(if ctor == 0 {
                Cond::All(items)
            } else {
                Cond::Any(items)
            });
        }
    }
    if let Some(inner) = o.get("not") {
        return Ok(Cond::Not(Box::new(parse_cond(inner, depth + 1, count)?)));
    }
    *count += 1;
    if *count > MAX_CONDITIONS {
        return Err(format!("more than {MAX_CONDITIONS} conditions in one rule"));
    }
    let ty = s(o, "type")?;
    Ok(match ty {
        "cpu_above" => Cond::CpuAbove(n(o, "value")?),
        "cpu_temp_above" => Cond::CpuTempAbove(n(o, "value")?),
        "media_playing" => Cond::MediaPlaying,
        "app_in_front" => Cond::AppInFront(s(o, "app|text")?.to_owned()),
        "process_running" => Cond::ProcessRunning(s(o, "name|text")?.to_owned()),
        "mic_in_use" => Cond::MicInUse,
        "camera_in_use" => Cond::CameraInUse,
        "idle_for" => Cond::IdleFor(if o.contains_key("seconds") {
            u(o, "seconds")?
        } else {
            u(o, "value")?.saturating_mul(60) // the editor stores minutes in `value`
        }),
        "time_between" => {
            let f = parse_hhmm(s(o, "from")?).ok_or("`from` must be HH:MM")?;
            let t = parse_hhmm(s(o, "to")?).ok_or("`to` must be HH:MM")?;
            Cond::TimeBetween(f, t)
        }
        "push_compare" => {
            let key = s(o, "key|text")?;
            if !valid_push_key(key) {
                return Err("`key` must match [a-z0-9._-]{1,64}".into());
            }
            let op = Op::parse(s(o, "op")?).ok_or("`op` must be one of > >= < <= == !=")?;
            let value = o
                .get("value")
                .or_else(|| o.get("compareTo"))
                .cloned()
                .ok_or("`value` is required")?;
            Cond::PushCompare {
                key: key.to_owned(),
                op,
                value,
            }
        }
        "push_stale" => {
            let key = s(o, "key|text")?;
            if !valid_push_key(key) {
                return Err("`key` must match [a-z0-9._-]{1,64}".into());
            }
            Cond::PushStale {
                key: key.to_owned(),
                seconds: u(o, "seconds|value")?,
            }
        }
        "phone_battery_below" => Cond::PhoneBatteryBelow(n(o, "value")?),
        "phone_battery_above" => Cond::PhoneBatteryAbove(n(o, "value")?),
        "session_locked" => Cond::SessionLocked,
        other if other.contains('.') && other.len() <= 100 => Cond::Plugin(other.to_owned()),
        other => return Err(format!("unknown condition type `{other}`")),
    })
}

fn parse_action(v: &Value) -> Result<Action, String> {
    let o = v.as_object().ok_or("an action must be a table")?;
    let ty = s(o, "type")?;
    let opt_s = |k: &str| {
        o.get(k)
            .and_then(Value::as_str)
            .filter(|x| !x.is_empty())
            .map(str::to_owned)
    };
    Ok(match ty {
        "goto_page" => Action::GotoPage {
            page: s(o, "page|text")?.to_owned(),
            countdown: u32::try_from(opt_u(o, "countdown|seconds")?.min(60)).unwrap_or(0),
        },
        "notify" => {
            let mut m = o.clone();
            m.remove("type");
            if !m.get("title").is_some_and(Value::is_string) {
                m.insert("title".into(), Value::String("RustyDeck".into()));
            }
            Action::Notify(m)
        }
        "set_push" => {
            let key = s(o, "key|text")?;
            if !valid_push_key(key) {
                return Err("`key` must match [a-z0-9._-]{1,64}".into());
            }
            let value = match o.get("value").ok_or("`value` is required")? {
                // The editor stores the value as text: "true" and "21.5" become a boolean and a number.
                Value::String(t) => serde_json::from_str::<Value>(t)
                    .ok()
                    .filter(|v| !v.is_object() && !v.is_array())
                    .unwrap_or_else(|| Value::String(t.clone())),
                v => v.clone(),
            };
            Action::SetPush {
                key: key.to_owned(),
                value,
            }
        }
        "run_shortcut" => {
            let id = s(o, "id|text")?;
            if !valid_id(id) {
                return Err("`id` is not a valid action id".into());
            }
            Action::RunShortcut {
                id: id.to_owned(),
                undo_id: opt_s("undo_id"),
            }
        }
        "night_mode" => Action::NightMode {
            on: o.get("on").and_then(Value::as_bool).unwrap_or(true),
        },
        "plugin_action" => {
            let id = s(o, "id|text")?;
            if !valid_id(id) {
                return Err("`id` is not a valid action id".into());
            }
            Action::PluginAction {
                id: id.to_owned(),
                args: o.get("args").cloned().unwrap_or(Value::Null),
                undo_id: opt_s("undo_id"),
            }
        }
        other => return Err(format!("unknown action type `{other}`")),
    })
}

fn parse_days(v: Option<&Value>) -> Result<Vec<u8>, String> {
    let Some(v) = v else { return Ok(Vec::new()) };
    let list = v.as_array().ok_or("`days` must be a list")?;
    list.iter()
        .map(|d| {
            let t = d.as_str().unwrap_or_default().to_ascii_lowercase();
            ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
                .iter()
                .position(|x| t.starts_with(x))
                .and_then(|p| u8::try_from(p).ok())
                .ok_or_else(|| "`days` entries must be mon..sun".to_string())
        })
        .collect()
}

fn parse_rule(v: &Value) -> Result<Rule, String> {
    let o = v.as_object().ok_or("a rule must be a table")?;
    let id = s(o, "id")?;
    if !valid_id(id) {
        return Err("`id` may use letters, digits, `.`, `_` and `-` only".into());
    }
    let mut count = 0;
    let when = match o.get("when").ok_or("`when` is required")? {
        // The editor writes a flat list joined by `mode` (all or any).
        Value::Array(list) => {
            if list.is_empty() {
                return Err("`when` must not be empty".into());
            }
            let items = list
                .iter()
                .map(|c| parse_cond(c, 2, &mut count))
                .collect::<Result<Vec<_>, _>>()?;
            match (items.len(), o.get("mode").and_then(Value::as_str)) {
                (1, _) => items.into_iter().next().unwrap_or(Cond::MicInUse),
                (_, Some("any")) => Cond::Any(items),
                _ => Cond::All(items),
            }
        }
        v => parse_cond(v, 1, &mut count)?,
    };
    let then = o
        .get("then")
        .and_then(Value::as_array)
        .ok_or("`then` must be a list of actions")?
        .iter()
        .map(parse_action)
        .collect::<Result<Vec<_>, _>>()?;
    if then.is_empty() || then.len() > MAX_ACTIONS {
        return Err(format!("`then` needs 1 to {MAX_ACTIONS} actions"));
    }
    let hours = match o.get("hours") {
        None => None,
        Some(h) => {
            let h = h
                .as_object()
                .ok_or("`hours` must be a table with from and to")?;
            Some((
                parse_hhmm(s(h, "from")?).ok_or("`hours.from` must be HH:MM")?,
                parse_hhmm(s(h, "to")?).ok_or("`hours.to` must be HH:MM")?,
            ))
        }
    };
    Ok(Rule {
        id: id.to_owned(),
        name: o
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .chars()
            .take(120)
            .collect(),
        enabled: o.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        when,
        for_secs: opt_u(o, "for|forSecs")?,
        then,
        while_active: o
            .get("while_active")
            .or_else(|| o.get("whileActive"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        cooldown_secs: opt_u(o, "cooldown|cooldownSecs")?,
        days: parse_days(o.get("days"))?,
        hours,
        priority: o.get("priority").and_then(Value::as_i64).unwrap_or(0),
    })
}

/// Strict parse of the `rules` section (`{"rules": [...], "paused_until": ms}`).
pub fn parse_rules(data: &Value) -> Result<RuleSet, RuleError> {
    let list = match data.get("rules") {
        None | Some(Value::Null) => &[][..],
        Some(Value::Array(a)) => a.as_slice(),
        Some(_) => return Err(RuleError::NotAnArray),
    };
    if list.len() > MAX_RULES {
        return Err(RuleError::TooManyRules);
    }
    let mut rules: Vec<Rule> = Vec::with_capacity(list.len());
    for (index, v) in list.iter().enumerate() {
        let r = parse_rule(v).map_err(|message| RuleError::Rule { index, message })?;
        if rules.iter().any(|x| x.id == r.id) {
            return Err(RuleError::Duplicate(r.id));
        }
        rules.push(r);
    }
    let paused_until_ms = data
        .get("paused_until")
        .or_else(|| data.get("pausedUntil"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Ok(RuleSet {
        rules,
        paused_until_ms,
    })
}

impl Cond {
    /// Topics this condition reads, for demand.
    pub fn topics(&self, out: &mut Vec<String>) {
        let mut add = |t: &str| {
            if !out.iter().any(|x| x == t) {
                out.push(t.to_owned());
            }
        };
        match self {
            Self::All(v) | Self::Any(v) => {
                let mut inner = Vec::new();
                for c in v {
                    c.topics(&mut inner);
                }
                for t in inner {
                    add(&t);
                }
            }
            Self::Not(c) => {
                let mut inner = Vec::new();
                c.topics(&mut inner);
                for t in inner {
                    add(&t);
                }
            }
            Self::CpuAbove(_) | Self::CpuTempAbove(_) => add("sys.cpu"),
            Self::MediaPlaying => add("media.now"),
            Self::AppInFront(_) => add("app.front"),
            Self::ProcessRunning(_) => add("proc.list"),
            Self::MicInUse | Self::CameraInUse => add("sys.privacy"),
            Self::IdleFor(_) => add("input.idle"),
            Self::PushCompare { key, .. } | Self::PushStale { key, .. } => {
                add(&format!("push.{key}"));
            }
            Self::PhoneBatteryBelow(_) | Self::PhoneBatteryAbove(_) => add("phone.battery"),
            Self::SessionLocked => add("session.lock"),
            Self::Plugin(t) => add(t),
            Self::TimeBetween(..) => {}
        }
    }

    /// Plain-language sentence part, for the editor and `rules.state`.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::All(v) => v
                .iter()
                .map(Self::describe)
                .collect::<Vec<_>>()
                .join(" and "),
            Self::Any(v) => format!(
                "({})",
                v.iter()
                    .map(Self::describe)
                    .collect::<Vec<_>>()
                    .join(" or ")
            ),
            Self::Not(c) => format!("not ({})", c.describe()),
            Self::CpuAbove(v) => format!("CPU is above {v} %"),
            Self::CpuTempAbove(v) => format!("CPU temperature is above {v} C"),
            Self::MediaPlaying => "media is playing".into(),
            Self::AppInFront(a) => format!("{a} is in front"),
            Self::ProcessRunning(p) => format!("{p} is running"),
            Self::MicInUse => "the microphone is in use".into(),
            Self::CameraInUse => "the camera is in use".into(),
            Self::IdleFor(s) => format!("the PC was idle for {s} s"),
            Self::TimeBetween(f, t) => format!(
                "the time is between {:02}:{:02} and {:02}:{:02}",
                f / 60,
                f % 60,
                t / 60,
                t % 60
            ),
            Self::PushCompare { key, op, value } => format!("{key} {} {value}", op.text()),
            Self::PushStale { key, seconds } => format!("{key} was not updated for {seconds} s"),
            Self::PhoneBatteryBelow(v) => format!("the phone battery is below {v} %"),
            Self::PhoneBatteryAbove(v) => format!("the phone battery is above {v} %"),
            Self::SessionLocked => "the PC is locked".into(),
            Self::Plugin(t) => format!("{t} is active"),
        }
    }
}

impl Rule {
    /// "When CPU is above 90 % for 15 s, run the actions."
    #[must_use]
    pub fn sentence(&self) -> String {
        let mut t = format!("When {}", self.when.describe());
        if self.for_secs > 0 {
            let _ = write!(t, " for {} s", self.for_secs);
        }
        let _ = write!(t, ", do {} action(s)", self.then.len());
        if self.while_active {
            t.push_str(" and undo them when it ends");
        }
        t
    }
}

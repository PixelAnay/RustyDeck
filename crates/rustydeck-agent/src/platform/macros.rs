//! Composite shortcut kinds (BLUEPRINT M6.3): `macro`, `cycle`, `toggle` and `number`.
//!
//! Like the simple kinds, everything that runs is written in the `actions` config file on the PC. The phone sends
//! the action id. The only value it may add is a boolean for `toggle` (`args.value`) and a number for `number`
//! (`args.value`); a number is clamped to the configured range and is only ever typed as digits.
//!
//! A step is one object with exactly one key:
//!
//! ```toml
//! { keys = "ctrl+shift+t" }
//! { text = "hello" }
//! { delay_ms = 250 }
//! { launch = { program = 'C:\Windows\System32\notepad.exe', args = [] } }
//! ```
//!
//! A group is one step or a list of steps.
//!
//! ```toml
//! [[actions]]  # runs the steps in order
//! id = "m.greet"
//! kind = "macro"
//! options = { steps = [{ keys = "win+d" }, { delay_ms = 200 }, { text = "hi" }] }
//!
//! [[actions]]  # each tap runs the next group, wrapping around
//! id = "c.scene"
//! kind = "cycle"
//! options = { steps = [{ keys = "f1" }, { keys = "f2" }, [{ keys = "f3" }, { text = "x" }]] }
//!
//! [[actions]]  # each tap flips between `on` and `off`; the phone may also send args.value
//! id = "t.zoom"
//! kind = "toggle"
//! options = { on = { keys = "alt+a" }, off = { keys = "alt+a" }, initial = false }
//!
//! [[actions]]  # types the number; "{value}" inside a text step is replaced
//! id = "n.fps"
//! kind = "number"
//! options = { min = 30, max = 240, step = 10, steps = [{ text = "{value}" }, { keys = "enter" }] }
//! ```

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use serde_json::{json, Value};

use super::shortcuts::{parse_chord, text_option, LaunchSpec, ShortcutExecutor, MAX_TEXT_CHARS};
use super::PlatformError;
use crate::actions::ActionError;

/// Most steps in one group.
pub const MAX_STEPS: usize = 16;
/// Most entries a `cycle` may have.
pub const MAX_CYCLE: usize = 32;
/// Longest sum of delays in one run. The action timeout is 5 s.
pub const MAX_TOTAL_DELAY: Duration = Duration::from_secs(3);
/// Kinds this module handles.
pub const KINDS: &[&str] = &["macro", "cycle", "toggle", "number"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Keys(Vec<u16>),
    Text(String),
    Launch(LaunchSpec),
    Delay(Duration),
}

fn invalid(m: impl Into<String>) -> ActionError {
    ActionError::InvalidArgs(m.into())
}

/// One step object.
pub fn parse_step(v: &Value) -> Result<Step, ActionError> {
    let obj = v
        .as_object()
        .filter(|o| o.len() == 1)
        .ok_or_else(|| invalid("a step must be one of keys, text, launch or delay_ms"))?;
    let (k, val) = obj.iter().next().ok_or_else(|| invalid("empty step"))?;
    match k.as_str() {
        "keys" => {
            let s = val.as_str().ok_or_else(|| invalid("keys must be text"))?;
            parse_chord(s).map(Step::Keys).map_err(invalid)
        }
        "text" => text_option(&json!({ "text": val })).map(|t| Step::Text(t.to_owned())),
        "launch" => LaunchSpec::from_options(val).map(Step::Launch),
        "delay_ms" => val
            .as_u64()
            .filter(|n| *n <= 3000)
            .map(|n| Step::Delay(Duration::from_millis(n)))
            .ok_or_else(|| invalid("delay_ms must be a whole number up to 3000")),
        other => Err(invalid(format!("unknown step `{other}`"))),
    }
}

/// One step or a list of steps. At least one step, at most [`MAX_STEPS`], total delay within [`MAX_TOTAL_DELAY`].
pub fn parse_group(v: &Value) -> Result<Vec<Step>, ActionError> {
    let steps = match v {
        Value::Array(a) => a.iter().map(parse_step).collect::<Result<Vec<_>, _>>()?,
        Value::Object(_) => vec![parse_step(v)?],
        _ => return Err(invalid("steps must be a step or a list of steps")),
    };
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(invalid(format!("a group needs 1 to {MAX_STEPS} steps")));
    }
    let delay: Duration = steps
        .iter()
        .filter_map(|s| {
            if let Step::Delay(d) = s {
                Some(*d)
            } else {
                None
            }
        })
        .sum();
    if delay > MAX_TOTAL_DELAY {
        return Err(invalid("the delays add up to more than 3 seconds"));
    }
    Ok(steps)
}

/// Replace `{value}` in text steps.
fn substitute(steps: &[Step], value: &str) -> Vec<Step> {
    steps
        .iter()
        .map(|s| match s {
            Step::Text(t) => Step::Text(t.replace("{value}", value)),
            other => other.clone(),
        })
        .collect()
}

/// A configured number input.
#[derive(Debug, Clone, PartialEq)]
pub struct NumberSpec {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub steps: Vec<Step>,
}

fn opt_f64(o: &Value, key: &str, default: f64) -> Result<f64, ActionError> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| invalid(format!("options.{key} must be a number"))),
    }
}

impl NumberSpec {
    pub fn from_options(o: &Value) -> Result<Self, ActionError> {
        let (min, max, step) = (
            opt_f64(o, "min", 0.0)?,
            opt_f64(o, "max", 100.0)?,
            opt_f64(o, "step", 1.0)?,
        );
        if min >= max || step <= 0.0 {
            return Err(invalid("number needs min < max and step > 0"));
        }
        let steps = parse_group(o.get("steps").unwrap_or(&Value::Null))?;
        Ok(Self {
            min,
            max,
            step,
            steps,
        })
    }

    /// Clamp to the range and snap to the step grid that starts at `min`.
    pub fn snap(&self, v: f64) -> f64 {
        let v = v.clamp(self.min, self.max);
        let n = ((v - self.min) / self.step).round();
        (self.min + n * self.step).min(self.max)
    }
}

/// `30`, `30.5`. At most three decimals, no exponent.
pub fn format_number(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

type Sink = Arc<dyn Fn(Value) + Send + Sync>;

/// Last known state of stateful actions, published as the `actions.state` topic.
#[derive(Default)]
pub struct ActionState {
    map: Mutex<BTreeMap<String, Value>>,
    sink: RwLock<Option<Sink>>,
}

impl ActionState {
    pub fn set_sink(&self, sink: Sink) {
        sink(self.snapshot());
        *self.sink.write().unwrap_or_else(PoisonError::into_inner) = Some(sink);
    }

    pub fn snapshot(&self) -> Value {
        let m = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        json!(*m)
    }

    pub fn get(&self, id: &str) -> Option<Value> {
        self.map
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    fn put(&self, id: &str, v: Value) {
        self.map
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_owned(), v);
        self.notify();
    }

    fn notify(&self) {
        if let Some(s) = self
            .sink
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            s(self.snapshot());
        }
    }
}

fn unsupported() -> ActionError {
    ActionError::NotAvailable("this is not supported on this system".into())
}

fn map_err(e: PlatformError) -> ActionError {
    match e {
        PlatformError::NotSupported => unsupported(),
        PlatformError::NotAvailable(m) => ActionError::NotAvailable(m),
        PlatformError::Os(m) => ActionError::Failed(m),
    }
}

impl ShortcutExecutor {
    /// Run steps in order. Stops at the first failure.
    pub(super) fn run_steps(&self, steps: &[Step]) -> Result<(), ActionError> {
        for step in steps {
            match step {
                Step::Delay(d) => std::thread::sleep(*d),
                Step::Keys(vks) => self
                    .input
                    .as_deref()
                    .ok_or_else(unsupported)?
                    .chord(vks)
                    .map_err(map_err)?,
                Step::Text(t) => {
                    if t.chars().count() > MAX_TEXT_CHARS {
                        return Err(invalid("the text is too long"));
                    }
                    self.input
                        .as_deref()
                        .ok_or_else(unsupported)?
                        .text(t)
                        .map_err(map_err)?;
                }
                Step::Launch(l) => {
                    let launcher = self.launcher.as_deref().ok_or_else(unsupported)?;
                    if !l.program.is_file() {
                        return Err(ActionError::NotAvailable(format!(
                            "program not found: {}",
                            l.program.display()
                        )));
                    }
                    launcher
                        .launch(&l.program, &l.args, l.cwd.as_deref())
                        .map_err(map_err)?;
                }
            }
        }
        Ok(())
    }

    /// Run a composite kind. `args` is what the phone sent.
    pub(super) fn run_composite(
        &self,
        id: &str,
        kind: &str,
        options: &Value,
        args: &Value,
    ) -> Result<(), ActionError> {
        match kind {
            "macro" => self.run_steps(&parse_group(options.get("steps").unwrap_or(&Value::Null))?),
            "cycle" => self.run_cycle(id, options),
            "toggle" => self.run_toggle(id, options, args),
            "number" => self.run_number(id, options, args),
            other => Err(ActionError::NotAvailable(format!(
                "`{other}` actions are not implemented yet"
            ))),
        }
    }

    fn run_cycle(&self, id: &str, options: &Value) -> Result<(), ActionError> {
        let list = options
            .get("steps")
            .and_then(Value::as_array)
            .filter(|a| (1..=MAX_CYCLE).contains(&a.len()))
            .ok_or_else(|| {
                invalid(format!(
                    "cycle needs options.steps with 1 to {MAX_CYCLE} entries"
                ))
            })?;
        let groups = list
            .iter()
            .map(parse_group)
            .collect::<Result<Vec<_>, _>>()?;
        let prev = self
            .state
            .get(id)
            .and_then(|v| v.get("index").and_then(Value::as_u64))
            .and_then(|i| usize::try_from(i).ok());
        let next = prev.map_or(0, |i| (i + 1) % groups.len());
        self.run_steps(&groups[next])?;
        self.state
            .put(id, json!({"index": next, "count": groups.len()}));
        Ok(())
    }

    fn run_toggle(&self, id: &str, options: &Value, args: &Value) -> Result<(), ActionError> {
        let on = parse_group(options.get("on").unwrap_or(&Value::Null))?;
        let off = parse_group(options.get("off").unwrap_or(&Value::Null))?;
        let initial = options
            .get("initial")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let now = self
            .state
            .get(id)
            .and_then(|v| v.get("on").and_then(Value::as_bool))
            .unwrap_or(initial);
        let target = match args.get("value") {
            None | Some(Value::Null) => !now,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(invalid("args.value must be true or false")),
        };
        if target == now && args.get("value").is_some() {
            // Already in that state; nothing to do, but make the state known to the panel.
            self.state.put(id, json!({"on": now}));
            return Ok(());
        }
        self.run_steps(if target { &on } else { &off })?;
        self.state.put(id, json!({"on": target}));
        Ok(())
    }

    fn run_number(&self, id: &str, options: &Value, args: &Value) -> Result<(), ActionError> {
        let spec = NumberSpec::from_options(options)?;
        let raw = args
            .get("value")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
            .ok_or_else(|| invalid("args.value must be a number"))?;
        let v = spec.snap(raw);
        self.run_steps(&substitute(&spec.steps, &format_number(v)))?;
        self.state.put(id, json!({"value": v}));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::shortcuts::{KeyInput, Launcher};
    use std::path::Path;

    #[derive(Default)]
    struct Fake {
        log: Mutex<Vec<String>>,
    }
    impl KeyInput for Fake {
        fn chord(&self, vks: &[u16]) -> Result<(), PlatformError> {
            self.log.lock().unwrap().push(format!("chord {vks:x?}"));
            Ok(())
        }
        fn text(&self, t: &str) -> Result<(), PlatformError> {
            self.log.lock().unwrap().push(format!("text {t}"));
            Ok(())
        }
    }
    impl Launcher for Fake {
        fn launch(&self, _: &Path, _: &[String], _: Option<&Path>) -> Result<u32, PlatformError> {
            Ok(1)
        }
    }

    fn ex() -> (ShortcutExecutor, Arc<Fake>) {
        let f = Arc::new(Fake::default());
        (ShortcutExecutor::new(Some(f.clone()), Some(f.clone())), f)
    }

    fn log(f: &Fake) -> Vec<String> {
        f.log.lock().unwrap().clone()
    }

    #[test]
    fn steps_validate() {
        assert!(parse_step(&json!({"keys": "ctrl+c"})).is_ok());
        assert!(parse_step(&json!({"keys": "ctrl+c", "text": "x"})).is_err());
        assert!(parse_step(&json!({"shell": "dir"})).is_err());
        assert!(parse_step(&json!({"delay_ms": 5000})).is_err());
        assert!(parse_step(&json!({"launch": {"program": "calc.exe"}})).is_err());
        assert!(parse_group(&json!([])).is_err());
        assert!(parse_group(&json!([{"delay_ms": 2000}, {"delay_ms": 2000}])).is_err());
        let many: Vec<Value> = (0..=MAX_STEPS).map(|_| json!({"keys": "a"})).collect();
        assert!(parse_group(&Value::Array(many)).is_err());
    }

    #[test]
    fn macro_runs_in_order() {
        let (e, f) = ex();
        let o = json!({"steps": [{"keys": "ctrl+a"}, {"delay_ms": 1}, {"text": "hi"}]});
        e.run_composite("m", "macro", &o, &Value::Null).unwrap();
        assert_eq!(log(&f), ["chord [11, 41]", "text hi"]);
    }

    #[test]
    fn cycle_advances_and_wraps() {
        let (e, f) = ex();
        let o = json!({"steps": [{"keys": "f1"}, [{"keys": "f2"}, {"text": "b"}], {"keys": "f3"}]});
        for _ in 0..4 {
            e.run_composite("c", "cycle", &o, &Value::Null).unwrap();
        }
        assert_eq!(
            log(&f),
            [
                "chord [70]",
                "chord [71]",
                "text b",
                "chord [72]",
                "chord [70]"
            ]
        );
        assert_eq!(e.state.get("c").unwrap(), json!({"index": 0, "count": 3}));
    }

    #[test]
    fn failed_step_does_not_advance_state() {
        let e = ShortcutExecutor::new(None, None);
        let o = json!({"steps": [{"keys": "f1"}]});
        assert!(e.run_composite("c", "cycle", &o, &Value::Null).is_err());
        assert!(e.state.get("c").is_none());
    }

    #[test]
    fn toggle_flips_and_accepts_an_explicit_value() {
        let (e, f) = ex();
        let o = json!({"on": {"text": "on"}, "off": {"text": "off"}});
        e.run_composite("t", "toggle", &o, &Value::Null).unwrap();
        e.run_composite("t", "toggle", &o, &Value::Null).unwrap();
        e.run_composite("t", "toggle", &o, &json!({"value": true}))
            .unwrap();
        e.run_composite("t", "toggle", &o, &json!({"value": true}))
            .unwrap();
        assert_eq!(log(&f), ["text on", "text off", "text on"]);
        assert_eq!(e.state.get("t").unwrap(), json!({"on": true}));
        let bad = e.run_composite("t", "toggle", &o, &json!({"value": "yes"}));
        assert_eq!(bad.unwrap_err().code(), "invalid_args");
    }

    #[test]
    fn number_clamps_snaps_and_substitutes() {
        let (e, f) = ex();
        let o = json!({"min": 30, "max": 240, "step": 10, "steps": [{"text": "fps {value}"}]});
        for v in [97.0, 5.0, 9999.0] {
            e.run_composite("n", "number", &o, &json!({"value": v}))
                .unwrap();
        }
        assert_eq!(log(&f), ["text fps 100", "text fps 30", "text fps 240"]);
        assert_eq!(e.state.get("n").unwrap(), json!({"value": 240.0}));
        let bad = e.run_composite("n", "number", &o, &json!({"value": "x"}));
        assert_eq!(bad.unwrap_err().code(), "invalid_args");
        let none = e.run_composite("n", "number", &o, &Value::Null);
        assert_eq!(none.unwrap_err().code(), "invalid_args");
    }

    #[test]
    fn number_formatting() {
        assert_eq!(format_number(30.0), "30");
        assert_eq!(format_number(0.5), "0.5");
        assert_eq!(format_number(1.0 / 3.0), "0.333");
    }

    #[test]
    fn state_sink_gets_updates() {
        let (e, _) = ex();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s2 = seen.clone();
        e.state
            .set_sink(Arc::new(move |v| s2.lock().unwrap().push(v)));
        let o = json!({"on": {"text": "a"}, "off": {"text": "b"}});
        e.run_composite("t", "toggle", &o, &Value::Null).unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            [json!({}), json!({"t": {"on": true}})]
        );
    }
}

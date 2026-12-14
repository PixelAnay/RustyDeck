//! Stateful evaluation: `for` durations, cooldowns, while-active undo and pause-all.

use std::collections::HashMap;

use serde::Serialize;

use crate::eval::{eval, hours_ok, Facts};
use crate::model::{Action, Cond, Rule, RuleSet};

/// Something the agent has to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    pub rule_id: String,
    /// True when these are the inverse actions of a `while_active` rule that ended.
    pub undo: bool,
    pub actions: Vec<Action>,
}

#[derive(Debug, Default, Clone)]
struct RuleState {
    holding_since: Option<u64>,
    active: bool,
    last_fired: Option<u64>,
}

/// Result of the Test button.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TestReport {
    pub would_fire: bool,
    pub conditions: Vec<Option<bool>>,
}

/// Public view of one rule, published on `rules.state`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RuleStatus {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub active: bool,
    /// The condition holds but `for` has not elapsed yet.
    pub pending: bool,
    pub last_fired_ms: Option<u64>,
    pub sentence: String,
}

#[derive(Default)]
pub struct Engine {
    set: RuleSet,
    state: HashMap<String, RuleState>,
}

impl Engine {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the rules. State of rules that keep their id survives; a rule that disappears while active with
    /// `while_active` has its undo returned.
    pub fn set_rules(&mut self, set: RuleSet) -> Vec<Effect> {
        let mut out = Vec::new();
        for old in &self.set.rules {
            let gone = !set.rules.iter().any(|r| r.id == old.id);
            if gone && old.while_active && self.state.get(&old.id).is_some_and(|s| s.active) {
                out.extend(undo_effect(old));
            }
        }
        self.state
            .retain(|id, _| set.rules.iter().any(|r| &r.id == id));
        self.set = set;
        out
    }

    pub fn rules(&self) -> &[Rule] {
        &self.set.rules
    }

    pub fn paused_until(&self) -> u64 {
        self.set.paused_until_ms
    }

    /// Pause every rule until `ms` (epoch ms). 0 resumes.
    pub fn pause_until(&mut self, ms: u64) {
        self.set.paused_until_ms = ms;
    }

    /// Topics all enabled rules read.
    pub fn topics(&self) -> Vec<String> {
        let mut v = Vec::new();
        for r in self.set.rules.iter().filter(|r| r.enabled) {
            r.when.topics(&mut v);
        }
        v
    }

    /// True when a timer is needed (some rule waits for `for`, `time_between`, staleness or hours).
    pub fn needs_timer(&self) -> bool {
        self.set.rules.iter().any(|r| r.enabled)
    }

    /// Evaluate all rules once. Rules run in descending priority, then file order.
    pub fn tick(&mut self, facts: &dyn Facts) -> Vec<Effect> {
        let now = facts.now_ms();
        let paused = now < self.set.paused_until_ms;
        let mut order: Vec<usize> = (0..self.set.rules.len()).collect();
        order.sort_by_key(|i| std::cmp::Reverse(self.set.rules[*i].priority));
        let mut out = Vec::new();
        for i in order {
            let r = &self.set.rules[i];
            let st = self.state.entry(r.id.clone()).or_default();
            let day_ok = r.days.is_empty() || r.days.contains(&facts.local_weekday());
            let holds =
                r.enabled && !paused && day_ok && hours_ok(r.hours, facts) && eval(&r.when, facts);
            if holds {
                let since = *st.holding_since.get_or_insert(now);
                let waited = now.saturating_sub(since) >= r.for_secs.saturating_mul(1000);
                let cooled = st
                    .last_fired
                    .is_none_or(|t| now.saturating_sub(t) >= r.cooldown_secs.saturating_mul(1000));
                if !st.active && waited && cooled {
                    st.active = true;
                    st.last_fired = Some(now);
                    out.push(Effect {
                        rule_id: r.id.clone(),
                        undo: false,
                        actions: r.then.clone(),
                    });
                }
            } else {
                st.holding_since = None;
                if st.active {
                    st.active = false;
                    if r.while_active {
                        out.extend(undo_effect(r));
                    }
                }
            }
        }
        out
    }

    /// What the rule would run now, without touching its state (the editor's Test button).
    pub fn test(&self, id: &str) -> Option<Effect> {
        self.set.rules.iter().find(|r| r.id == id).map(|r| Effect {
            rule_id: r.id.clone(),
            undo: false,
            actions: r.then.clone(),
        })
    }

    /// Per-condition check for the Test button: `None` when a topic the condition needs has no value yet.
    pub fn report(&self, id: &str, facts: &dyn Facts) -> Option<TestReport> {
        let r = self.set.rules.iter().find(|r| r.id == id)?;
        let parts: Vec<&Cond> = match &r.when {
            Cond::All(v) | Cond::Any(v) => v.iter().collect(),
            c => vec![c],
        };
        let conditions = parts
            .into_iter()
            .map(|c| {
                let mut topics = Vec::new();
                c.topics(&mut topics);
                let known = topics.iter().all(|t| facts.topic(t).is_some());
                known.then(|| eval(c, facts))
            })
            .collect();
        Some(TestReport {
            would_fire: eval(&r.when, facts),
            conditions,
        })
    }

    pub fn statuses(&self, now_ms: u64) -> Vec<RuleStatus> {
        let _ = now_ms;
        self.set
            .rules
            .iter()
            .map(|r| {
                let st = self.state.get(&r.id);
                RuleStatus {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    enabled: r.enabled,
                    active: st.is_some_and(|s| s.active),
                    pending: st.is_some_and(|s| s.holding_since.is_some() && !s.active),
                    last_fired_ms: st.and_then(|s| s.last_fired),
                    sentence: r.sentence(),
                }
            })
            .collect()
    }
}

fn undo_effect(r: &Rule) -> Option<Effect> {
    let actions: Vec<Action> = r.then.iter().filter_map(Action::inverse).collect();
    (!actions.is_empty()).then(|| Effect {
        rule_id: r.id.clone(),
        undo: true,
        actions,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use serde_json::{json, Value};

    use super::*;
    use crate::parse_rules;

    struct F {
        now: Cell<u64>,
        cpu: Cell<f64>,
        minutes: u16,
    }
    impl Facts for F {
        fn topic(&self, name: &str) -> Option<Value> {
            (name == "sys.cpu").then(|| json!({"usage": self.cpu.get()}))
        }
        fn now_ms(&self) -> u64 {
            self.now.get()
        }
        fn local_minutes(&self) -> u16 {
            self.minutes
        }
        fn local_weekday(&self) -> u8 {
            2
        }
    }

    fn facts() -> F {
        F {
            now: Cell::new(1_000_000),
            cpu: Cell::new(10.0),
            minutes: 23 * 60,
        }
    }

    fn rules(extra: &Value) -> Engine {
        let mut rule = json!({
            "id": "hot", "when": {"type": "cpu_above", "value": 90}, "for": 15,
            "then": [{"type": "night_mode", "on": true}, {"type": "notify", "title": "Hot"}],
            "while_active": true, "cooldown": 100
        });
        for (k, v) in extra.as_object().into_iter().flatten() {
            rule[k] = v.clone();
        }
        let mut e = Engine::new();
        e.set_rules(parse_rules(&json!({"rules": [rule]})).unwrap());
        e
    }

    #[test]
    fn fires_after_for_and_undoes_when_it_ends() {
        let f = facts();
        let mut e = rules(&json!({}));
        f.cpu.set(95.0);
        assert_eq!(e.tick(&f).len(), 0);
        f.now.set(f.now.get() + 14_000);
        assert_eq!(e.tick(&f).len(), 0);
        assert!(e.statuses(0)[0].pending);
        f.now.set(f.now.get() + 1_000);
        let fx = e.tick(&f);
        assert_eq!(fx.len(), 1);
        assert!(!fx[0].undo && fx[0].actions.len() == 2);
        assert_eq!(e.tick(&f).len(), 0, "fires once while active");
        f.cpu.set(10.0);
        let fx = e.tick(&f);
        assert_eq!(fx.len(), 1);
        assert!(fx[0].undo);
        assert_eq!(fx[0].actions, vec![Action::NightMode { on: false }]);
    }

    #[test]
    fn a_dip_resets_the_for_timer() {
        let f = facts();
        let mut e = rules(&json!({}));
        f.cpu.set(95.0);
        e.tick(&f);
        f.now.set(f.now.get() + 10_000);
        f.cpu.set(10.0);
        e.tick(&f);
        f.cpu.set(95.0);
        f.now.set(f.now.get() + 10_000);
        assert_eq!(e.tick(&f).len(), 0);
        f.now.set(f.now.get() + 15_000);
        assert_eq!(e.tick(&f).len(), 1);
    }

    #[test]
    fn cooldown_blocks_a_second_fire() {
        let f = facts();
        let mut e = rules(&json!({"for": 0, "while_active": false}));
        f.cpu.set(95.0);
        assert_eq!(e.tick(&f).len(), 1);
        f.cpu.set(10.0);
        assert_eq!(e.tick(&f).len(), 0);
        f.cpu.set(95.0);
        f.now.set(f.now.get() + 50_000);
        assert_eq!(e.tick(&f).len(), 0);
        f.now.set(f.now.get() + 60_000);
        assert_eq!(e.tick(&f).len(), 1);
    }

    #[test]
    fn pause_all_stops_firing_and_undoes_active_rules() {
        let f = facts();
        let mut e = rules(&json!({"for": 0}));
        f.cpu.set(95.0);
        assert_eq!(e.tick(&f).len(), 1);
        e.pause_until(f.now.get() + 3_600_000);
        let fx = e.tick(&f);
        assert!(fx.len() == 1 && fx[0].undo);
        assert_eq!(e.tick(&f).len(), 0);
        f.now.set(f.now.get() + 3_700_000);
        f.cpu.set(95.0);
        assert_eq!(e.tick(&f).len(), 1, "fires again after the pause ends");
    }

    #[test]
    fn hours_window_wraps_midnight() {
        let f = facts(); // 23:00
        let mut e = rules(&json!({"for": 0, "hours": {"from": "22:00", "to": "06:00"}}));
        f.cpu.set(95.0);
        assert_eq!(e.tick(&f).len(), 1);
        let mut e = rules(&json!({"for": 0, "hours": {"from": "06:00", "to": "12:00"}}));
        assert_eq!(e.tick(&f).len(), 0);
    }

    #[test]
    fn unknown_values_are_never_true() {
        let f = facts();
        let mut e = Engine::new();
        e.set_rules(
            parse_rules(&json!({"rules": [{
            "id": "m", "when": {"type": "mic_in_use"}, "then": [{"type": "night_mode"}]}]}))
            .unwrap(),
        );
        assert_eq!(e.tick(&f).len(), 0);
    }

    #[test]
    fn parses_the_editor_shape_and_reports() {
        let f = facts();
        let set = parse_rules(&json!({"pausedUntil": 5, "rules": [{
            "id": "ed", "name": "x", "enabled": true, "mode": "any", "forSecs": 3, "cooldownSecs": 9, "whileActive": true,
            "when": [{"type": "cpu_above", "value": 50}, {"type": "idle_for", "value": 10}, {"type": "mic_in_use"}],
            "then": [{"type": "goto_page", "text": "system", "seconds": 5}, {"type": "set_push", "text": "on_air", "value": "true"},
                     {"type": "notify", "text": "hi"}]}]})).unwrap();
        assert_eq!(set.paused_until_ms, 5);
        let r = &set.rules[0];
        assert_eq!((r.for_secs, r.cooldown_secs, r.while_active), (3, 9, true));
        assert_eq!(
            r.then[1],
            Action::SetPush {
                key: "on_air".into(),
                value: json!(true)
            }
        );
        assert!(matches!(r.when, Cond::Any(_)));
        let mut e = Engine::new();
        e.set_rules(set);
        f.cpu.set(60.0);
        let rep = e.report("ed", &f).unwrap();
        assert!(rep.would_fire);
        assert_eq!(rep.conditions, vec![Some(true), None, None]);
    }

    #[test]
    fn test_does_not_change_state() {
        let mut e = rules(&json!({}));
        assert_eq!(e.test("hot").unwrap().actions.len(), 2);
        assert!(!e.statuses(0)[0].active);
        assert!(e.test("nope").is_none());
        let _ = &mut e;
    }
}

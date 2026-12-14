//! The rules task: subscribes to the topics the rules read, re-evaluates on every change and once a second (for
//! `for` durations, hours windows and staleness), and runs the resulting effects through the action registry.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rd_rules::{Action, Effect, Facts};
use serde_json::Value;

use super::{lock, now_ms, Automation};
use crate::actions::{Actions, Caller};
use crate::hub::{Hub, Session};
use crate::supervisor::{RestartPolicy, Supervisor, TaskHandle};

/// Session id the rules engine uses for the action registry's rate limits.
pub const RULES_SESSION: u64 = u64::MAX - 1;

/// Facts read from the hub and the local clock.
pub struct HubFacts<'a> {
    hub: &'a Hub,
    now: u64,
    minutes: u16,
    weekday: u8,
}

impl<'a> HubFacts<'a> {
    pub fn new(hub: &'a Hub) -> Self {
        let local =
            time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
        Self {
            hub,
            now: now_ms(),
            minutes: u16::from(local.hour()) * 60 + u16::from(local.minute()),
            weekday: local.weekday().number_days_from_monday(),
        }
    }
}

impl Facts for HubFacts<'_> {
    fn topic(&self, name: &str) -> Option<Value> {
        self.hub.snapshot(name).map(|(_, v)| v)
    }
    fn now_ms(&self) -> u64 {
        self.now
    }
    fn local_minutes(&self) -> u16 {
        self.minutes
    }
    fn local_weekday(&self) -> u8 {
        self.weekday
    }
}

/// Start the rules task. Dropping the handle stops it.
pub fn spawn(auto: Arc<Automation>, hub: Arc<Hub>, supervisor: &Supervisor) -> TaskHandle {
    supervisor.spawn("rules", RestartPolicy::default(), move |cancel| {
        let (auto, hub) = (auto.clone(), hub.clone());
        async move {
            run(&auto, &hub, cancel).await;
            Ok::<(), Infallible>(())
        }
    })
}

async fn recv(session: Option<&Session>) {
    match session {
        Some(s) => {
            s.next().await;
        }
        None => std::future::pending::<()>().await,
    }
}

async fn run(auto: &Arc<Automation>, hub: &Arc<Hub>, cancel: tokio_util::sync::CancellationToken) {
    let mut session: Option<Session> = None;
    let mut subscribed: Vec<String> = Vec::new();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let wanted = lock(&auto.engine).topics();
        if wanted != subscribed {
            if wanted.is_empty() {
                session = None;
            } else {
                let s = session.get_or_insert_with(|| hub.open_session());
                for t in subscribed.iter().filter(|t| !wanted.contains(t)) {
                    s.unsubscribe(t);
                }
                for t in wanted.iter().filter(|t| !subscribed.contains(t)) {
                    s.subscribe(t, None);
                }
            }
            subscribed = wanted;
        }
        tokio::select! {
            () = cancel.cancelled() => return,
            _ = tick.tick() => {}
            () = auto.wake.notified() => {}
            () = recv(session.as_ref()) => {}
        }
        if let Some(s) = &session {
            while s.try_next().is_some() {}
        }
        step(auto, hub).await;
    }
}

/// One evaluation round: expire values, evaluate, run effects, save changed files.
pub async fn step(auto: &Arc<Automation>, hub: &Arc<Hub>) {
    let now = now_ms();
    auto.expire(now);
    let mut effects: Vec<Effect> = std::mem::take(&mut *lock(&auto.pending));
    {
        let facts = HubFacts::new(hub);
        effects.extend(lock(&auto.engine).tick(&facts));
    }
    for e in &effects {
        run_effect(auto, e, now).await;
    }
    auto.publish_rules_state();
    auto.flush();
}

/// Run one effect. Failures are logged and shown in `rules.state.errors`; they never stop the engine.
pub async fn run_effect(auto: &Automation, e: &Effect, now: u64) -> Vec<String> {
    let mut problems = Vec::new();
    for a in &e.actions {
        if let Err(m) = run_action(auto, &auto.actions, a, now).await {
            tracing::warn!(rule = %e.rule_id, undo = e.undo, error = %m, "rule action failed");
            problems.push(m);
        }
    }
    let mut errs = lock(&auto.errors);
    match problems.first() {
        Some(m) => {
            errs.insert(e.rule_id.clone(), m.clone());
        }
        None => {
            errs.remove(&e.rule_id);
        }
    }
    problems
}

async fn run_action(
    auto: &Automation,
    actions: &Actions,
    a: &Action,
    now: u64,
) -> Result<(), String> {
    match a {
        Action::Notify(m) => auto
            .notify(&Value::Object(m.clone()), now)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        Action::GotoPage { page, countdown } => auto
            .goto_page(page, *countdown, now)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        Action::SetPush { key, value } => auto
            .push_value(key, value.clone(), now)
            .map_err(|e| e.to_string()),
        Action::NightMode { on } => {
            auto.emit("night", &serde_json::json!({"on": on}), now);
            Ok(())
        }
        Action::RunShortcut { id, .. } => invoke(actions, id, &Value::Null).await,
        Action::PluginAction { id, args, .. } => invoke(actions, id, args).await,
    }
}

async fn invoke(actions: &Actions, id: &str, args: &Value) -> Result<(), String> {
    let caller = Caller {
        session: RULES_SESSION,
        trusted: true,
        // Rules never press a dangerous action: those need a hold on the panel.
        dangerous: false,
    };
    actions
        .invoke(caller, id, args, Instant::now())
        .await
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", e.code()))
}

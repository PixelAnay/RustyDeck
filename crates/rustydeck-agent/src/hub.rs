//! Topic registry and session fan-out (BLUEPRINT 7.3).
//!
//! The hub keeps, per topic, the last value and a revision. Publishing diffs the new value against the last one
//! (RFC 7386 merge patch). Equal values send nothing. Every session owns a bounded queue; a session that cannot keep
//! up has its queued data for the topic dropped and receives a fresh `snap` instead, so memory never grows.
//! Demand (who watches which topic and how fast) is tracked here and read by the source orchestrator.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rd_protocol::{diff, ServerMsg};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::{watch, Notify};

/// Default bound of one session's outbound queue.
pub const DEFAULT_QUEUE_CAP: usize = 64;

/// Demand for a topic: `None` = nobody watches, `Some(d)` = fastest requested interval (`ZERO` = no preference).
pub type Demand = Option<Duration>;

struct Topic {
    rev: u64,
    value: Option<Value>,
    unavailable: Option<String>,
    demand: watch::Sender<Demand>,
}

impl Topic {
    fn new() -> Self {
        let (demand, _) = watch::channel::<Demand>(None);
        Self {
            rev: 0,
            value: None,
            unavailable: None,
            demand,
        }
    }
}

struct SubState {
    /// Revision the client holds. 0 = the client needs a snap.
    held: u64,
    every: Duration,
}

struct SessionState {
    queue: VecDeque<ServerMsg>,
    /// Topics whose queued data was dropped because the queue was full; they get a snap once there is room.
    stale: BTreeSet<String>,
    subs: HashMap<String, SubState>,
    notify: Arc<Notify>,
}

fn data_topic(m: &ServerMsg) -> Option<&str> {
    match m {
        ServerMsg::Snap { topic, .. }
        | ServerMsg::Patch { topic, .. }
        | ServerMsg::Gone { topic, .. } => Some(topic),
        _ => None,
    }
}

impl SessionState {
    fn new() -> Self {
        Self {
            queue: VecDeque::new(),
            stale: BTreeSet::new(),
            subs: HashMap::new(),
            notify: Arc::new(Notify::new()),
        }
    }

    /// Replace everything queued for `topic` with one snap, or mark the topic stale when the queue has no room.
    fn queue_snap(&mut self, topic: &str, rev: u64, value: &Value, cap: usize) {
        self.queue.retain(|m| data_topic(m) != Some(topic));
        let held = if self.queue.len() < cap {
            self.queue.push_back(ServerMsg::Snap {
                topic: topic.to_owned(),
                rev,
                data: value.clone(),
            });
            self.stale.remove(topic);
            rev
        } else {
            self.stale.insert(topic.to_owned());
            0
        };
        if let Some(s) = self.subs.get_mut(topic) {
            s.held = held;
        }
    }

    fn deliver(
        &mut self,
        topic: &str,
        base: u64,
        rev: u64,
        patch: &Value,
        value: &Value,
        cap: usize,
    ) {
        let in_step = self
            .subs
            .get(topic)
            .is_some_and(|s| s.held != 0 && s.held == base);
        if self.subs.contains_key(topic) {
            if in_step && self.queue.len() < cap {
                self.queue.push_back(ServerMsg::Patch {
                    topic: topic.to_owned(),
                    base,
                    rev,
                    data: patch.clone(),
                });
                if let Some(s) = self.subs.get_mut(topic) {
                    s.held = rev;
                }
            } else {
                self.queue_snap(topic, rev, value, cap);
            }
            self.notify.notify_one();
        }
    }
}

struct Inner {
    topics: HashMap<String, Topic>,
    sessions: HashMap<u64, SessionState>,
}

/// Per-topic numbers for diagnostics.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicStat {
    pub topic: String,
    pub rev: u64,
    pub subscribers: usize,
    pub every_ms: Option<u64>,
    pub unavailable: Option<String>,
}

pub struct Hub {
    inner: Mutex<Inner>,
    next_id: AtomicU64,
    epoch: watch::Sender<u64>,
    cap: usize,
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

impl Hub {
    #[must_use]
    pub fn new() -> Self {
        Self::with_queue_cap(DEFAULT_QUEUE_CAP)
    }

    #[must_use]
    pub fn with_queue_cap(cap: usize) -> Self {
        Self {
            inner: Mutex::new(Inner {
                topics: HashMap::new(),
                sessions: HashMap::new(),
            }),
            next_id: AtomicU64::new(1),
            epoch: watch::channel(0).0,
            cap: cap.max(2),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn bump(&self) {
        self.epoch.send_modify(|e| *e = e.wrapping_add(1));
    }

    /// Store a new value. Equal values send nothing.
    pub fn publish(&self, topic: &str, value: Value) {
        let mut guard = self.lock();
        let Inner { topics, sessions } = &mut *guard;
        let t = topics.entry(topic.to_owned()).or_insert_with(Topic::new);
        let was_unavailable = t.unavailable.take().is_some();
        let (base, patch, changed) = match &t.value {
            None => (0, value.clone(), true),
            Some(old) => match diff(old, &value) {
                Some(p) => (t.rev, p, true),
                None if was_unavailable => (t.rev, Value::Null, false),
                None => return,
            },
        };
        if was_unavailable {
            // Subscribers were told `gone`; they need a snap whatever the value is.
            for s in sessions.values_mut() {
                if let Some(sub) = s.subs.get_mut(topic) {
                    sub.held = 0;
                }
            }
        }
        if changed {
            t.rev += 1;
            t.value = Some(value);
        }
        let rev = t.rev;
        let current = t.value.clone().unwrap_or(Value::Null);
        for s in sessions.values_mut() {
            s.deliver(topic, base, rev, &patch, &current, self.cap);
        }
    }

    /// Mark a topic as unavailable. Subscribers get a `gone`; the next publish brings them a fresh snap.
    pub fn set_unavailable(&self, topic: &str, reason: &str) {
        let mut guard = self.lock();
        let Inner { topics, sessions } = &mut *guard;
        let t = topics.entry(topic.to_owned()).or_insert_with(Topic::new);
        if t.unavailable.as_deref() == Some(reason) {
            return;
        }
        t.unavailable = Some(reason.to_owned());
        for s in sessions.values_mut() {
            if let Some(sub) = s.subs.get_mut(topic) {
                sub.held = 0;
                s.queue.retain(|m| data_topic(m) != Some(topic));
                s.stale.remove(topic);
                s.queue.push_back(ServerMsg::Gone {
                    topic: topic.to_owned(),
                    reason: reason.to_owned(),
                });
                s.notify.notify_one();
            }
        }
    }

    /// Current `(rev, value)` of a topic, if known.
    pub fn snapshot(&self, topic: &str) -> Option<(u64, Value)> {
        let g = self.lock();
        let t = g.topics.get(topic)?;
        Some((t.rev, t.value.clone()?))
    }

    /// Watch the demand of one topic (BLUEPRINT 7.3 `SourceCtx::demand`).
    pub fn demand(&self, topic: &str) -> watch::Receiver<Demand> {
        let mut g = self.lock();
        g.topics
            .entry(topic.to_owned())
            .or_insert_with(Topic::new)
            .demand
            .subscribe()
    }

    /// Fastest interval anyone asked for on `topic`.
    pub fn rate(&self, topic: &str) -> Demand {
        self.lock()
            .topics
            .get(topic)
            .and_then(|t| *t.demand.borrow())
    }

    pub fn is_demanded(&self, topic: &str) -> bool {
        self.rate(topic).is_some()
    }

    /// Bumps whenever a subscription or session appears or goes away.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.epoch.subscribe()
    }

    pub fn session_count(&self) -> usize {
        self.lock().sessions.len()
    }

    pub fn has_sessions(&self) -> bool {
        self.session_count() > 0
    }

    pub fn stats(&self) -> Vec<TopicStat> {
        let g = self.lock();
        let mut out: Vec<TopicStat> = g
            .topics
            .iter()
            .map(|(name, t)| TopicStat {
                topic: name.clone(),
                rev: t.rev,
                subscribers: g
                    .sessions
                    .values()
                    .filter(|s| s.subs.contains_key(name))
                    .count(),
                every_ms: (*t.demand.borrow()).map(|d| d.as_millis() as u64),
                unavailable: t.unavailable.clone(),
            })
            .collect();
        out.sort_by(|a, b| a.topic.cmp(&b.topic));
        out
    }

    /// Open a session with its own bounded queue.
    pub fn open_session(self: &Arc<Self>) -> Session {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let state = SessionState::new();
        let notify = Arc::clone(&state.notify);
        self.lock().sessions.insert(id, state);
        self.bump();
        Session {
            hub: Arc::clone(self),
            id,
            notify,
        }
    }

    fn recompute_demand(inner: &Inner, topic: &str) {
        let new: Demand = inner
            .sessions
            .values()
            .filter_map(|s| s.subs.get(topic))
            .map(|s| s.every)
            .min();
        if let Some(t) = inner.topics.get(topic) {
            t.demand.send_if_modified(|d| {
                if *d == new {
                    false
                } else {
                    *d = new;
                    true
                }
            });
        }
    }

    fn subscribe_topic(&self, id: u64, topic: &str, every: Option<u64>) {
        {
            let mut guard = self.lock();
            let Inner { topics, sessions } = &mut *guard;
            let t = topics.entry(topic.to_owned()).or_insert_with(Topic::new);
            let Some(s) = sessions.get_mut(&id) else {
                return;
            };
            s.subs.insert(
                topic.to_owned(),
                SubState {
                    held: 0,
                    every: Duration::from_millis(every.unwrap_or(0)),
                },
            );
            if let Some(reason) = &t.unavailable {
                s.queue.push_back(ServerMsg::Gone {
                    topic: topic.to_owned(),
                    reason: reason.clone(),
                });
            } else if let Some(v) = &t.value {
                s.queue_snap(topic, t.rev, v, self.cap);
            }
            s.notify.notify_one();
            Self::recompute_demand(&guard, topic);
        }
        self.bump();
    }

    fn unsubscribe_topic(&self, id: u64, topic: &str) {
        {
            let mut guard = self.lock();
            if let Some(s) = guard.sessions.get_mut(&id) {
                s.subs.remove(topic);
                s.stale.remove(topic);
                s.queue.retain(|m| data_topic(m) != Some(topic));
            }
            Self::recompute_demand(&guard, topic);
        }
        self.bump();
    }

    fn resync_topic(&self, id: u64, topic: &str) {
        let mut guard = self.lock();
        let Inner { topics, sessions } = &mut *guard;
        let Some(s) = sessions.get_mut(&id) else {
            return;
        };
        if !s.subs.contains_key(topic) {
            return;
        }
        if let Some(t) = topics.get(topic) {
            if let Some(v) = &t.value {
                s.queue_snap(topic, t.rev, v, self.cap);
                s.notify.notify_one();
            }
        }
    }

    fn enqueue(&self, id: u64, msg: ServerMsg) {
        if let Some(s) = self.lock().sessions.get_mut(&id) {
            s.queue.push_back(msg);
            s.notify.notify_one();
        }
    }

    fn pop(&self, id: u64) -> Option<ServerMsg> {
        let mut guard = self.lock();
        let Inner { topics, sessions } = &mut *guard;
        let s = sessions.get_mut(&id)?;
        if !s.stale.is_empty() && s.queue.len() < self.cap {
            for topic in std::mem::take(&mut s.stale) {
                if let Some(t) = topics.get(&topic) {
                    if let (true, Some(v)) = (s.subs.contains_key(&topic), &t.value) {
                        s.queue_snap(&topic, t.rev, v, self.cap);
                    }
                }
            }
        }
        s.queue.pop_front()
    }

    fn close_session(&self, id: u64) {
        {
            let mut guard = self.lock();
            let Some(s) = guard.sessions.remove(&id) else {
                return;
            };
            for topic in s.subs.keys() {
                Self::recompute_demand(&guard, topic);
            }
        }
        self.bump();
    }
}

/// One connected client. Dropping it removes its subscriptions and demand.
pub struct Session {
    hub: Arc<Hub>,
    id: u64,
    notify: Arc<Notify>,
}

impl Session {
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Subscribe (or change the rate). Queues the current value as a snap when there is one.
    pub fn subscribe(&self, topic: &str, every_ms: Option<u64>) {
        self.hub.subscribe_topic(self.id, topic, every_ms);
    }

    pub fn unsubscribe(&self, topic: &str) {
        self.hub.unsubscribe_topic(self.id, topic);
    }

    /// The client saw a revision gap: send a fresh snap.
    pub fn resync(&self, topic: &str) {
        self.hub.resync_topic(self.id, topic);
    }

    /// Queue a control message (welcome, res). Never dropped.
    pub fn enqueue(&self, msg: ServerMsg) {
        self.hub.enqueue(self.id, msg);
    }

    pub fn try_next(&self) -> Option<ServerMsg> {
        self.hub.pop(self.id)
    }

    /// Next outbound message. Cancel-safe.
    pub async fn next(&self) -> ServerMsg {
        loop {
            if let Some(m) = self.try_next() {
                return m;
            }
            self.notify.notified().await;
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.hub.close_session(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rd_protocol::apply;
    use serde_json::json;

    fn drain(s: &Session) -> Vec<ServerMsg> {
        std::iter::from_fn(|| s.try_next()).collect()
    }

    #[test]
    fn equal_value_sends_nothing_and_changes_send_patch() {
        let hub = Arc::new(Hub::new());
        let s = hub.open_session();
        s.subscribe("t", None);
        hub.publish("t", json!({"a": 1}));
        assert!(matches!(
            drain(&s).as_slice(),
            [ServerMsg::Snap { rev: 1, .. }]
        ));
        hub.publish("t", json!({"a": 1}));
        assert_eq!(drain(&s).len(), 0);
        hub.publish("t", json!({"a": 2}));
        let got = drain(&s);
        assert_eq!(
            got,
            vec![ServerMsg::Patch {
                topic: "t".into(),
                base: 1,
                rev: 2,
                data: json!({"a": 2})
            }]
        );
        assert_eq!(hub.snapshot("t").expect("snap").0, 2);
    }

    #[test]
    fn patch_sequence_reproduces_value() {
        let hub = Arc::new(Hub::new());
        let s = hub.open_session();
        hub.publish("t", json!({"n": 0, "list": [1], "keep": "x"}));
        s.subscribe("t", None);
        let mut mirror = Value::Null;
        let values = [
            json!({"n": 1, "list": [1, 2], "keep": "x"}),
            json!({"n": 2, "list": [1, 2], "extra": {"a": 1}}),
            json!({"n": 3, "extra": {"a": 2, "b": 3}}),
            json!({"n": 3, "extra": {"b": 3}}),
        ];
        for v in &values {
            hub.publish("t", v.clone());
        }
        let mut last_rev = 0;
        for m in drain(&s) {
            match m {
                ServerMsg::Snap { rev, data, .. } => {
                    mirror = data;
                    last_rev = rev;
                }
                ServerMsg::Patch {
                    base, rev, data, ..
                } => {
                    assert_eq!(base, last_rev);
                    apply(&mut mirror, &data);
                    last_rev = rev;
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(mirror, values[3]);
        assert_eq!(last_rev, 5);
    }

    #[test]
    fn slow_session_gets_snap_and_queue_stays_bounded() {
        let hub = Arc::new(Hub::with_queue_cap(3));
        let slow = hub.open_session();
        slow.subscribe("t", None);
        hub.publish("t", json!({"v": 0}));
        for i in 1..=50 {
            hub.publish("t", json!({"v": i}));
        }
        let got = drain(&slow);
        assert!(got.len() <= 3, "queue grew: {}", got.len());
        // The overflow replaced the old backlog with a snap; later patches build on it.
        let mut mirror = Value::Null;
        let mut held = 0;
        for (i, m) in got.iter().enumerate() {
            match m {
                ServerMsg::Snap { rev, data, .. } => {
                    assert_eq!(i, 0, "snap comes first");
                    (mirror, held) = (data.clone(), *rev);
                }
                ServerMsg::Patch {
                    base, rev, data, ..
                } => {
                    assert_eq!(*base, held);
                    apply(&mut mirror, data);
                    held = *rev;
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!((held, mirror), (51, json!({"v": 50})));
        // After catching up, patches flow again from the new base.
        hub.publish("t", json!({"v": 51}));
        assert!(matches!(
            drain(&slow).as_slice(),
            [ServerMsg::Patch {
                base: 51,
                rev: 52,
                ..
            }]
        ));
    }

    #[test]
    fn full_queue_of_other_topics_defers_snap_until_room() {
        let hub = Arc::new(Hub::with_queue_cap(2));
        let s = hub.open_session();
        s.subscribe("a", None);
        s.subscribe("b", None);
        hub.publish("a", json!(1));
        hub.publish("b", json!(1));
        hub.publish("a", json!(2));
        hub.publish("b", json!(2));
        let got = drain(&s);
        let mut seen: Vec<(String, u64)> = got
            .iter()
            .filter_map(|m| match m {
                ServerMsg::Snap { topic, rev, .. } => Some((topic.clone(), *rev)),
                _ => None,
            })
            .collect();
        seen.sort();
        assert_eq!(seen, vec![("a".to_owned(), 2), ("b".to_owned(), 2)]);
    }

    #[test]
    fn demand_follows_subscriptions_and_takes_fastest_rate() {
        let hub = Arc::new(Hub::new());
        let a = hub.open_session();
        let b = hub.open_session();
        assert!(!hub.is_demanded("t"));
        a.subscribe("t", Some(1000));
        assert_eq!(hub.rate("t"), Some(Duration::from_millis(1000)));
        b.subscribe("t", Some(250));
        assert_eq!(hub.rate("t"), Some(Duration::from_millis(250)));
        drop(b);
        assert_eq!(hub.rate("t"), Some(Duration::from_millis(1000)));
        a.unsubscribe("t");
        assert!(!hub.is_demanded("t"));
    }

    #[test]
    fn unavailable_topic_sends_gone_then_recovers_with_snap() {
        let hub = Arc::new(Hub::new());
        let s = hub.open_session();
        hub.set_unavailable("m", "not_supported");
        s.subscribe("m", None);
        assert!(matches!(drain(&s).as_slice(), [ServerMsg::Gone { .. }]));
        hub.publish("m", json!({"x": 1}));
        assert!(matches!(drain(&s).as_slice(), [ServerMsg::Snap { .. }]));
    }
}

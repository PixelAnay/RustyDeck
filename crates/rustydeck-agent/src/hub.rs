//! Topic registry: keeps the last value and revision per topic and broadcasts merge patches.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rd_protocol::diff;
use serde_json::Value;
use tokio::sync::broadcast;

#[derive(Debug, Clone)]
pub struct Update {
    pub topic: String,
    pub base: u64,
    pub rev: u64,
    pub patch: Value,
}

pub struct Hub {
    topics: Mutex<HashMap<String, (u64, Value)>>,
    tx: broadcast::Sender<Update>,
    sessions: AtomicUsize,
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}

impl Hub {
    #[must_use]
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(256);
        Self {
            topics: Mutex::new(HashMap::new()),
            tx,
            sessions: AtomicUsize::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, (u64, Value)>> {
        self.topics.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Store a new value. Equal values send nothing.
    pub fn publish(&self, topic: &str, value: Value) {
        let mut map = self.lock();
        match map.get_mut(topic) {
            Some((rev, old)) => {
                let Some(patch) = diff(old, &value) else {
                    return;
                };
                let base = *rev;
                *rev += 1;
                *old = value;
                let _ = self.tx.send(Update {
                    topic: topic.to_owned(),
                    base,
                    rev: *rev,
                    patch,
                });
            }
            None => {
                let _ = self.tx.send(Update {
                    topic: topic.to_owned(),
                    base: 0,
                    rev: 1,
                    patch: value.clone(),
                });
                map.insert(topic.to_owned(), (1, value));
            }
        }
    }

    /// Current `(rev, value)` of a topic, if known.
    pub fn snapshot(&self, topic: &str) -> Option<(u64, Value)> {
        self.lock().get(topic).cloned()
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Update> {
        self.tx.subscribe()
    }

    pub fn session_opened(&self) {
        self.sessions.fetch_add(1, Ordering::Relaxed);
    }

    pub fn session_closed(&self) {
        self.sessions.fetch_sub(1, Ordering::Relaxed);
    }

    /// Sources run only while at least one session is connected.
    pub fn has_sessions(&self) -> bool {
        self.sessions.load(Ordering::Relaxed) > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn equal_value_sends_nothing_and_changes_send_patch() {
        let hub = Hub::new();
        let mut rx = hub.subscribe();
        hub.publish("t", json!({"a": 1}));
        assert_eq!(rx.try_recv().expect("first").base, 0);
        hub.publish("t", json!({"a": 1}));
        assert!(rx.try_recv().is_err());
        hub.publish("t", json!({"a": 2}));
        let u = rx.try_recv().expect("update");
        assert_eq!((u.base, u.rev, u.patch), (1, 2, json!({"a": 2})));
        assert_eq!(hub.snapshot("t").expect("snap").0, 2);
    }
}

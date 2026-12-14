//! What the plugin runtime needs from the agent, as traits so the crate does not depend on the agent.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde_json::Value;
use tokio::sync::watch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub plugin: String,
    pub title: String,
    pub text: String,
    pub level: String,
}

/// The hub as seen by plugins.
pub trait Bus: Send + Sync + 'static {
    fn publish(&self, topic: &str, value: Value);
    fn unavailable(&self, topic: &str, reason: &str);
    /// Fastest rate anyone asked for, `None` when nobody watches the topic.
    fn rate(&self, topic: &str) -> Option<Duration>;
    fn watching(&self, topic: &str) -> bool;
    /// Fires when any demand or the session count changes.
    fn changes(&self) -> watch::Receiver<u64>;
    fn has_sessions(&self) -> bool;
    fn notify(&self, notice: Notice);
}

/// Secrets live outside the config and never go to the phone. The agent backs this with the OS keyring.
pub trait SecretStore: Send + Sync + 'static {
    fn get(&self, plugin: &str, key: &str) -> Option<String>;
    fn set(&self, plugin: &str, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, plugin: &str, key: &str) -> Result<(), String>;
}

#[derive(Default)]
pub struct MemorySecrets {
    map: Mutex<HashMap<(String, String), String>>,
}

impl SecretStore for MemorySecrets {
    fn get(&self, plugin: &str, key: &str) -> Option<String> {
        self.map
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(plugin.to_string(), key.to_string()))
            .cloned()
    }

    fn set(&self, plugin: &str, key: &str, value: &str) -> Result<(), String> {
        self.map
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((plugin.to_string(), key.to_string()), value.to_string());
        Ok(())
    }

    fn delete(&self, plugin: &str, key: &str) -> Result<(), String> {
        self.map
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&(plugin.to_string(), key.to_string()));
        Ok(())
    }
}

/// In-memory bus for tests and tools.
pub struct MemoryBus {
    pub values: Mutex<HashMap<String, Value>>,
    pub gone: Mutex<HashMap<String, String>>,
    pub notices: Mutex<Vec<Notice>>,
    demand: Mutex<HashMap<String, Duration>>,
    sessions: Mutex<bool>,
    tx: watch::Sender<u64>,
    watching: Mutex<HashSet<String>>,
}

impl Default for MemoryBus {
    fn default() -> Self {
        Self {
            values: Mutex::default(),
            gone: Mutex::default(),
            notices: Mutex::default(),
            demand: Mutex::default(),
            sessions: Mutex::new(true),
            tx: watch::channel(0).0,
            watching: Mutex::default(),
        }
    }
}

impl MemoryBus {
    fn bump(&self) {
        self.tx.send_modify(|n| *n += 1);
    }

    pub fn set_demand(&self, topic: &str, every: Option<Duration>) {
        let mut d = self.demand.lock().unwrap_or_else(PoisonError::into_inner);
        let mut w = self.watching.lock().unwrap_or_else(PoisonError::into_inner);
        match every {
            Some(e) => {
                d.insert(topic.to_string(), e);
                w.insert(topic.to_string());
            }
            None => {
                d.remove(topic);
                w.remove(topic);
            }
        }
        drop((d, w));
        self.bump();
    }

    pub fn set_sessions(&self, on: bool) {
        *self.sessions.lock().unwrap_or_else(PoisonError::into_inner) = on;
        self.bump();
    }

    pub fn value(&self, topic: &str) -> Option<Value> {
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(topic)
            .cloned()
    }
}

impl Bus for MemoryBus {
    fn publish(&self, topic: &str, value: Value) {
        self.gone
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(topic);
        self.values
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(topic.to_string(), value);
    }

    fn unavailable(&self, topic: &str, reason: &str) {
        self.gone
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(topic.to_string(), reason.to_string());
    }

    fn rate(&self, topic: &str) -> Option<Duration> {
        self.demand
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(topic)
            .copied()
    }

    fn watching(&self, topic: &str) -> bool {
        self.watching
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(topic)
    }

    fn changes(&self) -> watch::Receiver<u64> {
        self.tx.subscribe()
    }

    fn has_sessions(&self) -> bool {
        *self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn notify(&self, notice: Notice) {
        self.notices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(notice);
    }
}

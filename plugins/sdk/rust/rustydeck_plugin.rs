//! Minimal RustyDeck plugin SDK for Rust (process provider, JSON-RPC over stdio, one JSON object per line).
//! One file, depends on `serde_json` only. Copy it into your crate as `mod rustydeck_plugin;`.
//!
//! ```ignore
//! mod rustydeck_plugin;
//! use rustydeck_plugin::{run, Handler, Out};
//! use serde_json::{json, Value};
//!
//! struct Hello;
//! impl Handler for Hello {
//!     fn demand(&mut self, out: &mut Out, topic: &str, every_ms: Option<u64>) {
//!         if every_ms.is_some() { out.publish(topic, json!({"hello": "world"})); }
//!     }
//!     fn act(&mut self, _out: &mut Out, action: &str, _args: &Value) -> Result<Value, String> {
//!         Ok(json!({"done": action}))
//!     }
//! }
//! fn main() { run(&mut Hello); }
//! ```

use std::io::{BufRead, Write};

use serde_json::{json, Value};

/// Writes messages to the agent.
pub struct Out;

impl Out {
    fn send(&mut self, method: &str, params: &Value) {
        let mut o = std::io::stdout().lock();
        let _ = writeln!(
            o,
            "{}",
            json!({"jsonrpc": "2.0", "method": method, "params": params})
        );
        let _ = o.flush();
    }

    pub fn publish(&mut self, topic: &str, value: Value) {
        self.send("publish", &json!({"topic": topic, "value": value}));
    }

    pub fn unavailable(&mut self, topic: &str, reason: &str) {
        self.send("unavailable", &json!({"topic": topic, "reason": reason}));
    }

    pub fn log(&mut self, level: &str, message: &str) {
        self.send("log", &json!({"level": level, "message": message}));
    }

    pub fn notify(&mut self, title: &str, text: &str, level: &str) {
        self.send(
            "notify",
            &json!({"title": title, "text": text, "level": level}),
        );
    }
}

#[allow(unused_variables)]
pub trait Handler {
    /// `params` holds `api`, `settings`, `secrets`, `locale` and `host`.
    fn initialize(&mut self, out: &mut Out, params: &Value) {}
    /// `every_ms` is `None` when nobody watches the topic any more.
    fn demand(&mut self, out: &mut Out, topic: &str, every_ms: Option<u64>) {}
    fn act(&mut self, out: &mut Out, action: &str, args: &Value) -> Result<Value, String> {
        Err("this plugin has no actions".into())
    }
}

/// Read agent messages from stdin until `shutdown` or end of input.
pub fn run(h: &mut dyn Handler) {
    let mut out = Out;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        match msg.get("method").and_then(Value::as_str) {
            Some("initialize") => h.initialize(&mut out, &params),
            Some("demand") => {
                let topic = params
                    .get("topic")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                h.demand(&mut out, topic, params.get("every").and_then(Value::as_u64));
            }
            Some("act") => {
                let action = params
                    .get("action")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let args = params.get("args").cloned().unwrap_or(Value::Null);
                let reply = match h.act(&mut out, action, &args) {
                    Ok(data) => json!({"id": params["id"], "ok": true, "data": data}),
                    Err(e) => json!({"id": params["id"], "ok": false, "error": e}),
                };
                out.send("result", &reply);
            }
            Some("shutdown") => return,
            _ => {}
        }
    }
}

//! Wire protocol messages (BLUEPRINT section 9) and RFC 7386 merge patch helpers.
//!
//! Wire types derive `ts_rs::TS` (TypeScript) and `schemars::JsonSchema` (JSON Schema). ts-rs was
//! chosen over specta because it needs no runtime registry: each type yields its declaration through
//! `TS::decl()`, which `export` stitches into one file. 64-bit integers are annotated as `number`
//! because every value on the wire (revisions, request ids, milliseconds) stays below 2^53.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

pub mod export;

pub const PROTO: u32 = 1;

/// Maximum size of one WebSocket text frame in bytes (BLUEPRINT 9.1).
pub const MAX_FRAME: usize = 256 * 1024;

/// One topic in a `sub` message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, JsonSchema)]
pub struct TopicSub {
    pub topic: String,
    /// Minimum interval between updates in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "number | undefined", optional)]
    pub every: Option<u64>,
}

/// Screen description sent by the phone in `hello`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS, JsonSchema)]
#[ts(optional_fields)]
pub struct ScreenInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<String>,
}

/// Client description sent in `hello`. Every field is optional so older clients still parse.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS, JsonSchema)]
#[ts(optional_fields)]
pub struct ClientInfo {
    /// `android`, `browser` or `editor`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<ScreenInfo>,
}

/// Messages sent by the client (phone or browser).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum ClientMsg {
    Hello {
        proto: u32,
        #[serde(default)]
        client: ClientInfo,
        /// Last event sequence number the client saw, for replay.
        #[serde(default, rename = "lastEvt", skip_serializing_if = "Option::is_none")]
        #[ts(type = "number | undefined", optional)]
        last_evt: Option<u64>,
    },
    Sub {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(type = "number | undefined", optional)]
        req: Option<u64>,
        topics: Vec<TopicSub>,
    },
    Unsub {
        topics: Vec<String>,
    },
    Resync {
        topic: String,
    },
    Act {
        #[ts(type = "number")]
        req: u64,
        action: String,
        #[serde(default, skip_serializing_if = "Value::is_null")]
        #[ts(type = "unknown")]
        #[schemars(with = "serde_json::Value")]
        args: Value,
    },
    Ack {
        #[ts(type = "number")]
        seq: u64,
    },
    Bye {
        /// `revoked`, `shutdown` or `update`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(type = "string | undefined", optional)]
        reason: Option<String>,
    },
}

/// Messages sent by the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum ServerMsg {
    Welcome {
        proto: u32,
        agent: String,
        host: String,
        session: String,
        /// Server time in milliseconds since the Unix epoch.
        #[ts(type = "number")]
        time: u64,
        caps: Vec<String>,
    },
    Snap {
        topic: String,
        #[ts(type = "number")]
        rev: u64,
        #[ts(type = "unknown")]
        #[schemars(with = "serde_json::Value")]
        data: Value,
    },
    Patch {
        topic: String,
        #[ts(type = "number")]
        base: u64,
        #[ts(type = "number")]
        rev: u64,
        /// RFC 7386 merge patch.
        #[ts(type = "unknown")]
        #[schemars(with = "serde_json::Value")]
        data: Value,
    },
    Gone {
        topic: String,
        /// `not_supported`, `needs_setup`, `error` or `permission`.
        reason: String,
    },
    Res {
        #[ts(type = "number")]
        req: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(type = "ErrorBody | undefined", optional)]
        error: Option<ErrorBody>,
        /// Reply payload (for example the nonce of `hold.begin`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(type = "unknown", optional)]
        #[schemars(with = "Option<serde_json::Value>")]
        data: Option<Value>,
    },
    /// Event with a monotonically increasing sequence number.
    Evt {
        #[ts(type = "number")]
        seq: u64,
        /// `notify`, `page`, `approval`, `reset` and others.
        kind: String,
        #[serde(default, skip_serializing_if = "Value::is_null")]
        #[ts(type = "unknown")]
        #[schemars(with = "serde_json::Value")]
        data: Value,
    },
    Bye {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS, JsonSchema)]
pub struct ErrorBody {
    /// `not_available`, `not_allowed`, `invalid_args`, `failed` and others.
    pub code: String,
    pub message: String,
}

/// Compute an RFC 7386 merge patch turning `old` into `new`. Returns `None` when equal.
#[must_use]
pub fn diff(old: &Value, new: &Value) -> Option<Value> {
    if old == new {
        return None;
    }
    match (old, new) {
        (Value::Object(o), Value::Object(n)) => {
            let mut out = Map::new();
            for (k, nv) in n {
                match o.get(k) {
                    Some(ov) => {
                        if let Some(p) = diff(ov, nv) {
                            out.insert(k.clone(), p);
                        }
                    }
                    None => {
                        out.insert(k.clone(), nv.clone());
                    }
                }
            }
            for k in o.keys() {
                if !n.contains_key(k) {
                    out.insert(k.clone(), Value::Null);
                }
            }
            Some(Value::Object(out))
        }
        _ => Some(new.clone()),
    }
}

/// Apply an RFC 7386 merge patch in place.
pub fn apply(target: &mut Value, patch: &Value) {
    if let Value::Object(p) = patch {
        if !target.is_object() {
            *target = Value::Object(Map::new());
        }
        if let Value::Object(t) = target {
            for (k, v) in p {
                if v.is_null() {
                    t.remove(k);
                } else {
                    apply(t.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
        }
    } else {
        *target = patch.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn equal_values_produce_no_patch() {
        let v = json!({"a": 1, "b": [1, 2]});
        assert_eq!(diff(&v, &v), None);
    }

    #[test]
    fn patch_reproduces_value() {
        let old = json!({"usage": 12.5, "cores": [1, 2], "gone": 1, "n": {"x": 1, "y": 2}});
        let new = json!({"usage": 14.0, "cores": [1, 3], "n": {"x": 1, "y": 5}, "added": true});
        let p = diff(&old, &new).expect("differs");
        assert_eq!(p["gone"], Value::Null);
        assert!(p["n"].get("x").is_none());
        let mut t = old;
        apply(&mut t, &p);
        assert_eq!(t, new);
    }

    #[test]
    fn client_msgs_parse() {
        let m: ClientMsg = serde_json::from_str(
            r#"{"t":"sub","req":1,"topics":[{"topic":"sys.cpu","every":1000},{"topic":"layout"}]}"#,
        )
        .expect("parse");
        match m {
            ClientMsg::Sub { topics, .. } => assert_eq!(topics.len(), 2),
            _ => panic!("wrong variant"),
        }
        let m: ClientMsg =
            serde_json::from_str(r#"{"t":"act","req":17,"action":"media.playPause"}"#)
                .expect("parse");
        assert!(matches!(m, ClientMsg::Act { req: 17, .. }));
    }

    #[test]
    fn server_msgs_serialize_with_tag() {
        let s = serde_json::to_string(&ServerMsg::Snap {
            topic: "sys.cpu".into(),
            rev: 7,
            data: json!({"usage": 1}),
        })
        .expect("ser");
        assert_eq!(
            s,
            r#"{"t":"snap","topic":"sys.cpu","rev":7,"data":{"usage":1}}"#
        );
    }
}

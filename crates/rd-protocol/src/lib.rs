//! Wire protocol messages (BLUEPRINT section 9) and RFC 7386 merge patch helpers.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const PROTO: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicSub {
    pub topic: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u64>,
}

/// Messages sent by the client (phone or browser).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum ClientMsg {
    Hello {
        proto: u32,
        #[serde(default)]
        client: Value,
    },
    Sub {
        #[serde(default)]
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
        req: u64,
        action: String,
        #[serde(default)]
        args: Value,
    },
    Ack {
        seq: u64,
    },
    Bye {
        #[serde(default)]
        reason: Option<String>,
    },
}

/// Messages sent by the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum ServerMsg {
    Welcome {
        proto: u32,
        agent: String,
        host: String,
        session: String,
        time: u64,
        caps: Vec<String>,
    },
    Snap {
        topic: String,
        rev: u64,
        data: Value,
    },
    Patch {
        topic: String,
        base: u64,
        rev: u64,
        data: Value,
    },
    Gone {
        topic: String,
        reason: String,
    },
    Res {
        req: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<ErrorBody>,
        /// Reply payload (for example the nonce of `hold.begin`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<Value>,
    },
    Bye {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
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

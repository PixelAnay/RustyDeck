//! Fails when the committed generated files differ from what the Rust types produce.
//! Fix with `cargo run -p rd-protocol --bin export`.

use rd_protocol::export::{json_schema, typescript, SCHEMA_PATH, TS_PATH};
use std::path::Path;

fn committed(rel: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| {
            panic!("{rel} missing ({e}); run `cargo run -p rd-protocol --bin export`")
        })
        .replace("\r\n", "\n")
}

#[test]
fn typescript_is_current() {
    assert_eq!(
        committed(TS_PATH),
        typescript(),
        "stale {TS_PATH}: run `cargo run -p rd-protocol --bin export`"
    );
}

#[test]
fn json_schema_is_current() {
    assert_eq!(
        committed(SCHEMA_PATH),
        json_schema(),
        "stale {SCHEMA_PATH}: run `cargo run -p rd-protocol --bin export`"
    );
}

#[test]
fn json_schema_describes_every_message() {
    let v: serde_json::Value = serde_json::from_str(&json_schema()).expect("json");
    let text = v.to_string();
    for t in [
        "hello", "welcome", "snap", "patch", "gone", "evt", "resync", "ack", "unsub",
    ] {
        assert!(text.contains(&format!("\"{t}\"")), "schema lacks {t}");
    }
}

//! Golden-file tests: every wire message round-trips through its Rust type unchanged.

use rd_protocol::{ClientMsg, ServerMsg};
use serde_json::Value;
use std::path::PathBuf;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn files() -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(golden_dir())
        .expect("golden dir")
        .map(|e| {
            let p = e.expect("entry").path();
            (
                p.file_stem().expect("stem").to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).expect("read"),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn every_golden_file_round_trips() {
    let all = files();
    assert!(all.len() >= 17, "golden files missing");
    for (name, text) in all {
        let expected: Value = serde_json::from_str(&text).expect("golden is json");
        let actual = if name.starts_with("c_") {
            let m: ClientMsg =
                serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            serde_json::to_value(&m).expect("ser")
        } else if name.starts_with("s_") {
            let m: ServerMsg =
                serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            serde_json::to_value(&m).expect("ser")
        } else {
            panic!("golden file {name} must start with c_ or s_");
        };
        assert_eq!(actual, expected, "{name}");
    }
}

#[test]
fn every_message_type_has_a_golden_file() {
    let names: Vec<String> = files().into_iter().map(|(n, _)| n).collect();
    let tag_of = |text: &str| -> String {
        serde_json::from_str::<Value>(text).expect("json")["t"]
            .as_str()
            .expect("t")
            .to_string()
    };
    let mut client = Vec::new();
    let mut server = Vec::new();
    for (n, text) in files() {
        if n.starts_with("c_") {
            client.push(tag_of(&text));
        } else {
            server.push(tag_of(&text));
        }
    }
    for t in ["hello", "sub", "unsub", "resync", "act", "ack", "bye"] {
        assert!(
            client.iter().any(|x| x == t),
            "no client golden for {t} in {names:?}"
        );
    }
    for t in ["welcome", "snap", "patch", "gone", "res", "evt", "bye"] {
        assert!(
            server.iter().any(|x| x == t),
            "no server golden for {t} in {names:?}"
        );
    }
}

#[test]
fn unknown_type_and_missing_fields_are_rejected() {
    assert!(serde_json::from_str::<ClientMsg>(r#"{"t":"nope"}"#).is_err());
    assert!(serde_json::from_str::<ClientMsg>(r#"{"t":"act","action":"x"}"#).is_err());
    assert!(serde_json::from_str::<ServerMsg>(r#"{"t":"snap","topic":"a"}"#).is_err());
    assert!(serde_json::from_str::<ClientMsg>("[]").is_err());
}

#[test]
fn old_hello_with_free_form_client_still_parses() {
    let m: ClientMsg =
        serde_json::from_str(r#"{"t":"hello","proto":1,"client":{"kind":"browser","extra":1}}"#)
            .expect("parse");
    assert!(matches!(
        m,
        ClientMsg::Hello {
            proto: 1,
            last_evt: None,
            ..
        }
    ));
    let m: ClientMsg = serde_json::from_str(r#"{"t":"hello","proto":1}"#).expect("parse");
    assert!(matches!(m, ClientMsg::Hello { .. }));
}

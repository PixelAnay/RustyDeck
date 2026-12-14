use serde_json::json;

use crate::{parse_rules, RuleError};

fn base(when: &serde_json::Value) -> serde_json::Value {
    json!({"rules": [{"id": "r", "when": when, "then": [{"type": "night_mode"}]}]})
}

#[test]
fn parses_nested_conditions_and_describes() {
    let set = parse_rules(&base(&json!({"all": [
        {"type": "cpu_above", "value": 90},
        {"not": {"type": "media_playing"}},
        {"any": [{"type": "mic_in_use"}, {"type": "plugin_dummy.x"}]}
    ]})))
    .unwrap();
    let s = set.rules[0].sentence();
    assert!(s.starts_with("When CPU is above 90 %"), "{s}");
    let mut t = Vec::new();
    set.rules[0].when.topics(&mut t);
    assert_eq!(t, ["sys.cpu", "media.now", "sys.privacy", "plugin_dummy.x"]);
}

#[test]
fn rejects_too_deep_and_unknown() {
    let deep = json!({"all": [{"all": [{"all": [{"all": [{"type": "mic_in_use"}]}]}]}]});
    assert!(matches!(
        parse_rules(&base(&deep)),
        Err(RuleError::Rule { .. })
    ));
    assert!(parse_rules(&base(&json!({"type": "bogus"}))).is_err());
    assert!(parse_rules(&base(
        &json!({"type": "push_compare", "key": "A B", "op": ">", "value": 1})
    ))
    .is_err());
}

#[test]
fn rejects_more_than_twenty_conditions() {
    let leaves: Vec<_> = (0..21).map(|_| json!({"type": "mic_in_use"})).collect();
    assert!(parse_rules(&base(&json!({"any": leaves}))).is_err());
}

#[test]
fn rejects_duplicate_ids_and_empty_then() {
    let mut v = base(&json!({"type": "mic_in_use"}));
    let r = v["rules"][0].clone();
    v["rules"].as_array_mut().unwrap().push(r);
    assert_eq!(parse_rules(&v), Err(RuleError::Duplicate("r".into())));
    let v = json!({"rules": [{"id": "r", "when": {"type": "mic_in_use"}, "then": []}]});
    assert!(parse_rules(&v).is_err());
}

#[test]
fn push_compare_numeric_and_text() {
    use crate::{eval, Facts};
    struct F;
    impl Facts for F {
        fn topic(&self, n: &str) -> Option<serde_json::Value> {
            (n == "push.temp").then(|| json!({"value": "21.5", "updatedMs": 1000}))
        }
        fn now_ms(&self) -> u64 {
            100_000
        }
        fn local_minutes(&self) -> u16 {
            0
        }
        fn local_weekday(&self) -> u8 {
            0
        }
    }
    let set = parse_rules(&base(
        &json!({"type": "push_compare", "key": "temp", "op": ">", "value": 20}),
    ))
    .unwrap();
    assert!(eval(&set.rules[0].when, &F));
    let set = parse_rules(&base(
        &json!({"type": "push_stale", "key": "temp", "seconds": 60}),
    ))
    .unwrap();
    assert!(eval(&set.rules[0].when, &F));
    let set = parse_rules(&base(
        &json!({"type": "push_stale", "key": "temp", "seconds": 600}),
    ))
    .unwrap();
    assert!(!eval(&set.rules[0].when, &F));
}

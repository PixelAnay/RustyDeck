//! The `phone` config section: phone care and kiosk settings for the Android shell (docs/topics-phone.md).
//!
//! The keys are the names of `CareSettings` in `web/packages/sdk/src/bridge.ts` (and `CareConfig` in `Care.kt`), plus
//! the three kiosk flags `startOnBoot`, `homeApp` and `pinned`. The ranges are the ones the shell clamps to, so a
//! saved file never holds a value the phone would silently change.

use serde_json::{Map, Value};

#[derive(Clone, Copy)]
enum Kind {
    Bool,
    /// Whole number in `lo..=hi`.
    Int(i64, i64),
    /// Number in `lo..=hi`.
    Float(f64, f64),
}

const KEYS: [(&str, Kind); 23] = [
    ("idleDimSec", Kind::Int(0, 86_400)),
    ("dimLevel", Kind::Int(1, 100)),
    ("nightLevel", Kind::Int(1, 100)),
    ("scheduleOn", Kind::Bool),
    ("nightStartMin", Kind::Int(0, 1439)),
    ("nightEndMin", Kind::Int(0, 1439)),
    ("lightNight", Kind::Bool),
    ("lightOnLux", Kind::Float(0.0, 10_000.0)),
    ("lightOffLux", Kind::Float(0.0, 10_000.0)),
    ("lockNight", Kind::Bool),
    ("aod", Kind::Bool),
    ("blackAtNight", Kind::Bool),
    ("burnIn", Kind::Bool),
    ("burnInPx", Kind::Int(1, 4)),
    ("burnInMinutes", Kind::Int(1, 60)),
    ("standby", Kind::Bool),
    ("standbyAfterSec", Kind::Int(10, 3600)),
    ("batteryReminder", Kind::Bool),
    ("batteryHoldMin", Kind::Int(1, 1440)),
    ("batteryRepeatHours", Kind::Int(1, 168)),
    ("startOnBoot", Kind::Bool),
    ("homeApp", Kind::Bool),
    ("pinned", Kind::Bool),
];

/// Check a `phone` section body: only known keys, the right type, inside the range. `schema` is allowed.
pub fn validate(data: &Value) -> Result<(), String> {
    let Some(o) = data.as_object() else {
        return Err("the body must be a JSON object".into());
    };
    for (key, value) in o {
        if key == "schema" {
            continue;
        }
        let Some((_, kind)) = KEYS.iter().find(|(k, _)| k == key) else {
            return Err(format!("unknown phone setting `{key}`"));
        };
        match *kind {
            Kind::Bool => {
                if !value.is_boolean() {
                    return Err(format!("`{key}` must be true or false"));
                }
            }
            Kind::Int(lo, hi) => {
                if !value.as_i64().is_some_and(|n| (lo..=hi).contains(&n)) {
                    return Err(format!("`{key}` must be a whole number from {lo} to {hi}"));
                }
            }
            Kind::Float(lo, hi) => {
                if !value
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && (lo..=hi).contains(&n))
                {
                    return Err(format!("`{key}` must be a number from {lo} to {hi}"));
                }
            }
        }
    }
    if let (Some(on), Some(off)) = (
        o.get("lightOnLux").and_then(Value::as_f64),
        o.get("lightOffLux").and_then(Value::as_f64),
    ) {
        if off <= on {
            return Err("`lightOffLux` must be higher than `lightOnLux`".into());
        }
    }
    Ok(())
}

/// Payload of the `phone.care` topic: the saved keys, without `schema`. Keys that were never saved are left out, so
/// the phone keeps its own defaults for them.
pub fn payload(section: &Value) -> Value {
    let mut out = Map::new();
    if let Some(o) = section.as_object() {
        for (key, _) in KEYS {
            if let Some(v) = o.get(key) {
                out.insert(key.to_string(), v.clone());
            }
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_values_inside_the_ranges() {
        assert!(validate(&json!({})).is_ok());
        assert!(validate(&json!({
            "schema": 1, "idleDimSec": 0, "dimLevel": 1, "nightLevel": 100, "scheduleOn": true,
            "nightStartMin": 1439, "nightEndMin": 0, "lightOnLux": 5, "lightOffLux": 20.5,
            "burnInPx": 4, "burnInMinutes": 60, "standbyAfterSec": 10, "batteryHoldMin": 1440,
            "batteryRepeatHours": 168, "startOnBoot": false, "homeApp": true, "pinned": false
        }))
        .is_ok());
    }

    #[test]
    fn rejects_bad_types_ranges_and_unknown_keys() {
        for bad in [
            json!([]),
            json!({"idleDimSec": -1}),
            json!({"idleDimSec": 86401}),
            json!({"idleDimSec": 1.5}),
            json!({"idleDimSec": "60"}),
            json!({"dimLevel": 0}),
            json!({"nightLevel": 101}),
            json!({"nightStartMin": 1440}),
            json!({"nightEndMin": -5}),
            json!({"burnInPx": 5}),
            json!({"burnInMinutes": 0}),
            json!({"standbyAfterSec": 9}),
            json!({"batteryHoldMin": 1441}),
            json!({"batteryRepeatHours": 0}),
            json!({"lightOnLux": -1}),
            json!({"lightOffLux": 10001}),
            json!({"lightOnLux": 20, "lightOffLux": 20}),
            json!({"scheduleOn": 1}),
            json!({"pinned": "yes"}),
            json!({"colour": 1}),
        ] {
            assert!(validate(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn payload_keeps_only_known_saved_keys() {
        let p = payload(&json!({"schema": 1, "dimLevel": 20, "pinned": true, "stray": 1}));
        assert_eq!(p, json!({"dimLevel": 20, "pinned": true}));
        assert_eq!(payload(&json!({"schema": 1})), json!({}));
    }

    use crate::actions::{self, Actions};
    use crate::config_api::{ApiError, ConfigApi, Section};
    use crate::hub::Hub;
    use std::sync::Arc;

    fn open(dir: &std::path::Path) -> (Arc<ConfigApi>, Arc<Hub>) {
        let hub = Arc::new(Hub::new());
        let actions = Arc::new(Actions::new(Arc::new(actions::StubExecutor)));
        let api = ConfigApi::open(dir, hub.clone(), actions).expect("open");
        (api, hub)
    }

    #[test]
    fn topic_is_published_at_startup_and_on_every_save() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, hub) = open(dir.path());
        let (rev0, p) = hub.snapshot("phone.care").expect("published at startup");
        assert_eq!(p, json!({}));
        let s = Section::parse("phone").expect("s");
        let cur = api.get(&s).expect("get");
        let saved = api
            .put(
                &s,
                &cur.revision,
                &json!({"schema": 1, "idleDimSec": 300, "pinned": true}),
            )
            .expect("put");
        let (rev1, p) = hub.snapshot("phone.care").expect("topic");
        assert!(rev1 > rev0);
        assert_eq!(p, json!({"idleDimSec": 300, "pinned": true}));
        assert!(dir.path().join("phone.toml").is_file());
        // A stale revision is a conflict that carries the current copy, and publishes nothing.
        assert!(matches!(
            api.put(&s, &cur.revision, &json!({"dimLevel": 9})),
            Err(ApiError::Conflict(_))
        ));
        api.put(
            &s,
            &saved.revision,
            &json!({"idleDimSec": 300, "dimLevel": 9, "pinned": true}),
        )
        .expect("put");
        let (_, p) = hub.snapshot("phone.care").expect("topic");
        assert_eq!(p, json!({"idleDimSec": 300, "dimLevel": 9, "pinned": true}));
    }

    #[test]
    fn startup_publishes_the_saved_file() {
        let dir = tempfile::tempdir().expect("dir");
        std::fs::write(
            dir.path().join("phone.toml"),
            "schema = 1\nstandby = true\nstandbyAfterSec = 90\n",
        )
        .expect("write");
        let (_api, hub) = open(dir.path());
        let (_, p) = hub.snapshot("phone.care").expect("topic");
        assert_eq!(p, json!({"standby": true, "standbyAfterSec": 90}));
    }

    #[test]
    fn invalid_values_are_rejected_and_not_published() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, hub) = open(dir.path());
        let s = Section::parse("phone").expect("s");
        let cur = api.get(&s).expect("get");
        for bad in [
            json!({"dimLevel": 0}),
            json!({"pinned": "yes"}),
            json!({"nope": 1}),
        ] {
            assert!(
                matches!(api.put(&s, &cur.revision, &bad), Err(ApiError::Invalid(_))),
                "{bad}"
            );
        }
        let (_, p) = hub.snapshot("phone.care").expect("topic");
        assert_eq!(p, json!({}));
        assert_eq!(api.get(&s).expect("get").revision, cur.revision);
    }
}

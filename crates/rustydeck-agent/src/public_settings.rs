//! Checks for the public appearance hints in `settings.toml` (`accent`, `brightness`; docs/topics-appearance.md).

use serde_json::Value;

/// `accent` is `#rrggbb`; `brightness` is a whole number from 0 to 100. Both are optional. Other keys are not
/// checked here.
pub fn validate(data: &Value) -> Result<(), String> {
    if let Some(a) = data.get("accent") {
        let ok = a.as_str().is_some_and(|s| {
            s.len() == 7 && s.starts_with('#') && s.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
        });
        if !ok {
            return Err("`accent` must be a color like #1a2b3c".into());
        }
    }
    if let Some(b) = data.get("brightness") {
        let ok = b.as_i64().is_some_and(|n| (0..=100).contains(&n));
        if !ok {
            return Err("`brightness` must be a whole number from 0 to 100".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accent_and_brightness_are_checked() {
        assert!(validate(&json!({})).is_ok());
        assert!(validate(&json!({"accent": "#1A2b3c", "brightness": 0})).is_ok());
        assert!(validate(&json!({"brightness": 100})).is_ok());
        for bad in [
            json!({"accent": "red"}),
            json!({"accent": "#12345"}),
            json!({"accent": "#1234567"}),
            json!({"accent": "#12345g"}),
            json!({"accent": 5}),
            json!({"brightness": 101}),
            json!({"brightness": -1}),
            json!({"brightness": 50.5}),
            json!({"brightness": "50"}),
        ] {
            assert!(validate(&bad).is_err(), "{bad}");
        }
    }
}

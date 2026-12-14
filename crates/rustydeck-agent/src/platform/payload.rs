//! Pure mapping from platform readings to the topic payloads of `web/packages/sdk/src/topics.ts`.

use serde_json::{json, Value};

use super::{MediaSnapshot, MediaState, VolumeSnapshot};

/// Position of the session at `now_unix_ms`. While playing the reported position keeps moving; it never passes the
/// duration. `None` when the app gives no usable position or duration.
pub fn position_now(s: &MediaSnapshot, now_unix_ms: u64) -> Option<u64> {
    let pos = s.position_ms?;
    let dur = s.duration_ms.filter(|d| *d > 0)?;
    let moved = if s.state == Some(MediaState::Playing) {
        now_unix_ms.saturating_sub(s.sampled_unix_ms)
    } else {
        0
    };
    Some(pos.saturating_add(moved).min(dur))
}

/// `media.now` payload. Missing values are `null`. `artwork_id` is the id in the asset store.
pub fn media_payload(s: &MediaSnapshot, now_unix_ms: u64, artwork_id: Option<&str>) -> Value {
    if !s.active {
        return json!({
            "active": false, "state": "none", "playing": false,
            "title": null, "artist": null, "album": null, "app": null,
            "positionMs": null, "durationMs": null, "artwork": null,
        });
    }
    json!({
        "active": true,
        "state": s.state.map_or("unknown", MediaState::as_str),
        "playing": s.state == Some(MediaState::Playing),
        "title": s.title,
        "artist": s.artist,
        "album": s.album,
        "app": s.app,
        "positionMs": position_now(s, now_unix_ms),
        "durationMs": s.duration_ms.filter(|d| *d > 0),
        "artwork": artwork_id,
    })
}

/// 0.0 to 1.0 to a whole percent from 0 to 100. NaN is 0.
pub fn percent(level: f32) -> u8 {
    if level.is_nan() {
        return 0;
    }
    #[allow(clippy::cast_sign_loss)] // clamped to 0.0..=100.0
    let p = (level.clamp(0.0, 1.0) * 100.0).round() as u8;
    p
}

/// Panel percent (any number) to a level from 0.0 to 1.0.
pub fn level_from_percent(p: f64) -> f32 {
    if p.is_nan() {
        return 0.0;
    }
    (p.clamp(0.0, 100.0) / 100.0) as f32
}

/// `audio.master` payload: `volume` is a percent from 0 to 100.
pub fn volume_payload(v: VolumeSnapshot) -> Value {
    json!({ "volume": percent(v.level), "muted": v.muted })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(state: MediaState) -> MediaSnapshot {
        MediaSnapshot {
            active: true,
            title: Some("T".into()),
            state: Some(state),
            position_ms: Some(1000),
            duration_ms: Some(10_000),
            sampled_unix_ms: 100,
            ..MediaSnapshot::default()
        }
    }

    #[test]
    fn state_names_and_playing_flag() {
        let p = media_payload(&snap(MediaState::Paused), 600, None);
        assert_eq!(p["state"], "paused");
        assert_eq!(p["playing"], false);
        assert_eq!(p["positionMs"], 1000);
        let p = media_payload(&snap(MediaState::Playing), 600, Some("art-1"));
        assert_eq!(p["state"], "playing");
        assert_eq!(p["playing"], true);
        assert_eq!(p["positionMs"], 1500);
        assert_eq!(p["artwork"], "art-1");
        assert_eq!(p["artist"], Value::Null);
    }

    #[test]
    fn unknown_position_is_null_not_zero() {
        let mut s = snap(MediaState::Playing);
        s.duration_ms = Some(0);
        let p = media_payload(&s, 200, None);
        assert_eq!(p["positionMs"], Value::Null);
        assert_eq!(p["durationMs"], Value::Null);
        s.duration_ms = Some(10_000);
        s.position_ms = None;
        assert_eq!(media_payload(&s, 200, None)["positionMs"], Value::Null);
    }

    #[test]
    fn position_stops_at_duration() {
        assert_eq!(
            position_now(&snap(MediaState::Playing), 1_000_000),
            Some(10_000)
        );
    }

    #[test]
    fn no_session_payload() {
        let p = media_payload(&MediaSnapshot::default(), 0, None);
        assert_eq!(p["active"], false);
        assert_eq!(p["state"], "none");
        assert_eq!(p["title"], Value::Null);
    }

    #[test]
    fn volume_percent_is_clamped_and_rounded() {
        assert_eq!(percent(0.456), 46);
        assert_eq!(percent(7.0), 100);
        assert_eq!(percent(-1.0), 0);
        assert_eq!(percent(f32::NAN), 0);
        assert!((level_from_percent(150.0) - 1.0).abs() < f32::EPSILON);
        assert!(level_from_percent(-5.0).abs() < f32::EPSILON);
        assert!((level_from_percent(40.0) - 0.4).abs() < 1e-6);
        let p = volume_payload(VolumeSnapshot {
            level: 0.4,
            muted: true,
        });
        assert_eq!(p["volume"], 40);
        assert_eq!(p["muted"], true);
    }
}

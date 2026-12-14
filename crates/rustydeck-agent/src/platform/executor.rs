//! Routes the built-in media and volume action ids, and the `launch`, `keys` and `text` kinds, to the platform
//! adapters.
//!
//! The phone sends only an id and small typed args. The ids are fixed here; they work without an `actions.toml`
//! entry (`builtin_spec`), and a config entry with the same id and kind `media`, `audio` or `platform` is routed
//! the same way.

use std::sync::Arc;

use serde_json::Value;

use super::payload::level_from_percent;
use super::shortcuts::{self, ShortcutExecutor};
use super::{MediaCmd, Platform, PlatformError};
use crate::actions::{ActionError, ActionSpec, BoxFuture, Executor, Risk, StubExecutor};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlatformAction {
    Media(MediaCmd),
    SetVolume(f32),
    /// `None` toggles.
    Mute(Option<bool>),
}

const BUILTIN: &[&str] = &[
    "media.play_pause",
    "media.playPause",
    "media.play",
    "media.pause",
    "media.next",
    "media.prev",
    "media.seek",
    "audio.master.set",
    "audio.master.mute",
];

/// The registry entry used for a built-in id that the config does not define.
pub fn builtin_spec(id: &str) -> Option<ActionSpec> {
    let id = BUILTIN.iter().find(|b| **b == id)?;
    Some(ActionSpec {
        id: (*id).to_string(),
        label: None,
        risk: Risk::Safe,
        kind: "platform".into(),
        enabled: None,
        // A volume slider sends many updates while it is dragged.
        max_per_sec: (*id == "audio.master.set").then_some(20),
        options: Value::Null,
    })
}

fn number(args: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| args.get(*k).and_then(Value::as_f64))
        .filter(|n| n.is_finite())
}

/// `None` when `id` is not a platform action. `Some(Err)` when the args are wrong.
pub fn parse_action(id: &str, args: &Value) -> Option<Result<PlatformAction, ActionError>> {
    use PlatformAction::{Media, Mute, SetVolume};
    let invalid = |m: &str| ActionError::InvalidArgs(m.into());
    Some(match id {
        "media.play_pause" | "media.playPause" => Ok(Media(MediaCmd::PlayPause)),
        "media.play" => Ok(Media(MediaCmd::Play)),
        "media.pause" => Ok(Media(MediaCmd::Pause)),
        "media.next" => Ok(Media(MediaCmd::Next)),
        "media.prev" => Ok(Media(MediaCmd::Previous)),
        "media.seek" => number(args, &["positionMs", "value"])
            .filter(|n| *n >= 0.0)
            .map(|n| {
                #[allow(clippy::cast_sign_loss)] // filtered to n >= 0.0 above
                let ms = n as u64;
                Media(MediaCmd::SeekMs(ms))
            })
            .ok_or_else(|| invalid("args.positionMs must be a number of milliseconds")),
        "audio.master.set" => number(args, &["value", "volume"])
            .map(|n| SetVolume(level_from_percent(n)))
            .ok_or_else(|| invalid("args.value must be a percent from 0 to 100")),
        "audio.master.mute" => match args.get("value") {
            None | Some(Value::Null) => Ok(Mute(None)),
            Some(Value::Bool(b)) => Ok(Mute(Some(*b))),
            Some(_) => Err(invalid("args.value must be true or false")),
        },
        _ => return None,
    })
}

fn map_err(e: PlatformError) -> ActionError {
    match e {
        PlatformError::NotSupported => {
            ActionError::NotAvailable("this is not supported on this system".into())
        }
        PlatformError::NotAvailable(m) => ActionError::NotAvailable(m),
        PlatformError::Os(m) => ActionError::Failed(m),
    }
}

/// Executor that runs media and volume actions on the platform adapters and hands every other kind to the stub.
pub struct PlatformExecutor {
    platform: Platform,
    shortcuts: ShortcutExecutor,
    fallback: StubExecutor,
}

impl PlatformExecutor {
    pub fn new(platform: Platform) -> Self {
        Self {
            shortcuts: ShortcutExecutor::new(platform.launcher.clone(), platform.input.clone()),
            platform,
            fallback: StubExecutor,
        }
    }

    fn run(&self, action: PlatformAction) -> Result<(), ActionError> {
        match action {
            PlatformAction::Media(cmd) => self
                .platform
                .media
                .as_ref()
                .ok_or_else(|| map_err(PlatformError::NotSupported))?
                .command(cmd)
                .map_err(map_err),
            PlatformAction::SetVolume(level) => self
                .volume()?
                .set_level(level.clamp(0.0, 1.0))
                .map_err(map_err),
            PlatformAction::Mute(Some(m)) => self.volume()?.set_muted(m).map_err(map_err),
            PlatformAction::Mute(None) => {
                let v = self.volume()?;
                let now = v.get().map_err(map_err)?;
                v.set_muted(!now.muted).map_err(map_err)
            }
        }
    }

    fn volume(&self) -> Result<&dyn super::MasterVolume, ActionError> {
        self.platform
            .volume
            .as_deref()
            .ok_or_else(|| map_err(PlatformError::NotSupported))
    }
}

impl Executor for PlatformExecutor {
    fn execute<'a>(
        &'a self,
        spec: &'a ActionSpec,
        args: &'a Value,
    ) -> BoxFuture<'a, Result<(), ActionError>> {
        if shortcuts::handles(&spec.kind) {
            return Box::pin(self.shortcuts.run(spec));
        }
        let routed = matches!(spec.kind.as_str(), "platform" | "media" | "audio")
            .then(|| parse_action(&spec.id, args))
            .flatten();
        match routed {
            None => self.fallback.execute(spec, args),
            Some(Err(e)) => Box::pin(async move { Err(e) }),
            Some(Ok(action)) => {
                // The adapters block on OS calls.
                let this = Self {
                    platform: self.platform.clone(),
                    shortcuts: self.shortcuts.clone(),
                    fallback: StubExecutor,
                };
                let this = Arc::new(this);
                Box::pin(async move {
                    tokio::task::spawn_blocking(move || this.run(action))
                        .await
                        .map_err(|e| ActionError::Failed(e.to_string()))?
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::platform::{
        MasterVolume, MediaCallback, MediaControl, VolumeCallback, VolumeSnapshot, WatchGuard,
    };

    #[derive(Default)]
    struct Fake {
        log: Mutex<Vec<String>>,
        muted: Mutex<bool>,
    }

    impl MediaControl for Fake {
        fn command(&self, cmd: MediaCmd) -> Result<(), PlatformError> {
            self.log.lock().unwrap().push(format!("{cmd:?}"));
            Ok(())
        }
        fn watch(&self, _: usize, _: MediaCallback) -> Result<WatchGuard, PlatformError> {
            Err(PlatformError::NotSupported)
        }
    }

    impl MasterVolume for Fake {
        fn get(&self) -> Result<VolumeSnapshot, PlatformError> {
            Ok(VolumeSnapshot {
                level: 0.5,
                muted: *self.muted.lock().unwrap(),
            })
        }
        fn set_level(&self, level: f32) -> Result<(), PlatformError> {
            self.log.lock().unwrap().push(format!("level {level:.2}"));
            Ok(())
        }
        fn set_muted(&self, m: bool) -> Result<(), PlatformError> {
            self.log.lock().unwrap().push(format!("mute {m}"));
            *self.muted.lock().unwrap() = m;
            Ok(())
        }
        fn watch(&self, _: VolumeCallback) -> Result<WatchGuard, PlatformError> {
            Err(PlatformError::NotSupported)
        }
    }

    async fn call(ex: &PlatformExecutor, id: &str, args: Value) -> Result<(), ActionError> {
        let spec = builtin_spec(id).expect("builtin");
        ex.execute(&spec, &args).await
    }

    #[tokio::test]
    async fn ids_reach_the_platform() {
        let fake = Arc::new(Fake::default());
        let ex = PlatformExecutor::new(Platform::new(Some(fake.clone()), Some(fake.clone())));
        call(&ex, "media.playPause", Value::Null).await.unwrap();
        call(&ex, "media.play_pause", Value::Null).await.unwrap();
        call(&ex, "media.next", Value::Null).await.unwrap();
        call(&ex, "media.prev", Value::Null).await.unwrap();
        call(&ex, "media.seek", json!({"positionMs": 1500}))
            .await
            .unwrap();
        call(&ex, "audio.master.set", json!({"value": 150}))
            .await
            .unwrap();
        call(&ex, "audio.master.mute", json!({"value": true}))
            .await
            .unwrap();
        call(&ex, "audio.master.mute", Value::Null).await.unwrap();
        assert_eq!(
            *fake.log.lock().unwrap(),
            [
                "PlayPause",
                "PlayPause",
                "Next",
                "Previous",
                "SeekMs(1500)",
                "level 1.00",
                "mute true",
                "mute false"
            ]
        );
    }

    #[tokio::test]
    async fn bad_args_and_missing_adapters() {
        let ex = PlatformExecutor::new(Platform::none());
        let e = call(&ex, "audio.master.set", json!({"value": "loud"}))
            .await
            .unwrap_err();
        assert_eq!(e.code(), "invalid_args");
        let e = call(&ex, "audio.master.set", json!({"value": 10}))
            .await
            .unwrap_err();
        assert_eq!(e.code(), "not_available");
        let e = call(&ex, "media.next", Value::Null).await.unwrap_err();
        assert_eq!(e.code(), "not_available");
        let e = call(&ex, "media.seek", json!({"positionMs": -3}))
            .await
            .unwrap_err();
        assert_eq!(e.code(), "invalid_args");
    }

    #[test]
    fn routing_table() {
        assert!(parse_action("launch.thing", &Value::Null).is_none());
        assert!(builtin_spec("launch.thing").is_none());
        assert_eq!(builtin_spec("audio.master.set").unwrap().rate_limit(), 20);
        assert_eq!(
            parse_action("media.prev", &Value::Null).unwrap().unwrap(),
            PlatformAction::Media(MediaCmd::Previous)
        );
        assert_eq!(
            parse_action("audio.master.mute", &json!({"value": false}))
                .unwrap()
                .unwrap(),
            PlatformAction::Mute(Some(false))
        );
    }
}

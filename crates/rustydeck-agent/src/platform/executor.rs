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

#[derive(Debug, Clone, PartialEq)]
pub enum PlatformAction {
    Media(MediaCmd),
    SetVolume(f32),
    /// `None` toggles.
    Mute(Option<bool>),
    /// Per-app volume. The id comes from the `audio.devices` topic.
    SessionLevel(String, f32),
    SessionMute(String, Option<bool>),
    DeviceLevel(String, f32),
    DeviceMute(String, Option<bool>),
    /// Make a device the default for its kind.
    DefaultDevice(String),
    /// The default input device.
    MicLevel(f32),
    MicMute(Option<bool>),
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
    "audio.session.set",
    "audio.session.mute",
    "audio.device.set",
    "audio.device.mute",
    "audio.default.set",
    "mic.set",
    "mic.mute",
];

/// Ids whose argument is a slider that sends many updates while it is dragged.
const SLIDERS: &[&str] = &[
    "audio.master.set",
    "audio.session.set",
    "audio.device.set",
    "mic.set",
];

/// The registry entry used for a built-in id that the config does not define.
pub fn builtin_spec(id: &str) -> Option<ActionSpec> {
    let id = BUILTIN.iter().find(|b| **b == id)?;
    Some(ActionSpec {
        id: (*id).to_string(),
        label: None,
        // Changing the default device moves all sound; the panel may ask for a tap.
        risk: if *id == "audio.default.set" {
            Risk::Confirm
        } else {
            Risk::Safe
        },
        kind: "platform".into(),
        enabled: None,
        max_per_sec: SLIDERS.contains(id).then_some(20),
        options: Value::Null,
    })
}

/// A device or session id the phone read from the `audio.devices` topic.
fn target_id(args: &Value) -> Result<String, ActionError> {
    args.get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 512 && !s.contains(char::from(0)))
        .map(str::to_owned)
        .ok_or_else(|| ActionError::InvalidArgs("args.id must be an id from audio.devices".into()))
}

fn percent_arg(args: &Value) -> Result<f32, ActionError> {
    number(args, &["value", "volume"])
        .map(level_from_percent)
        .ok_or_else(|| {
            ActionError::InvalidArgs("args.value must be a percent from 0 to 100".into())
        })
}

fn mute_arg(args: &Value) -> Result<Option<bool>, ActionError> {
    match args.get("value") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(ActionError::InvalidArgs(
            "args.value must be true or false".into(),
        )),
    }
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
        "audio.session.set" => target_id(args)
            .and_then(|id| percent_arg(args).map(|l| PlatformAction::SessionLevel(id, l))),
        "audio.session.mute" => target_id(args)
            .and_then(|id| mute_arg(args).map(|m| PlatformAction::SessionMute(id, m))),
        "audio.device.set" => target_id(args)
            .and_then(|id| percent_arg(args).map(|l| PlatformAction::DeviceLevel(id, l))),
        "audio.device.mute" => {
            target_id(args).and_then(|id| mute_arg(args).map(|m| PlatformAction::DeviceMute(id, m)))
        }
        "audio.default.set" => target_id(args).map(PlatformAction::DefaultDevice),
        "mic.set" => percent_arg(args).map(PlatformAction::MicLevel),
        "mic.mute" => mute_arg(args).map(PlatformAction::MicMute),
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
    /// Publish the state of `cycle`, `toggle` and `number` actions as the `actions.state` topic.
    #[must_use]
    pub fn with_hub(self, hub: Arc<crate::hub::Hub>) -> Self {
        self.shortcuts.state.set_sink(Arc::new(move |v| {
            hub.publish("actions.state", v);
        }));
        self
    }

    pub fn new(platform: Platform) -> Self {
        Self {
            shortcuts: ShortcutExecutor::new(platform.launcher.clone(), platform.input.clone()),
            platform,
            fallback: StubExecutor,
        }
    }

    fn mixer(&self) -> Result<&dyn super::mixer::Mixer, ActionError> {
        self.platform
            .mixer
            .as_deref()
            .ok_or_else(|| map_err(PlatformError::NotSupported))
    }

    /// Current mute state of a session or device, for a toggle.
    fn muted_now(&self, id: &str, session: bool) -> Result<bool, ActionError> {
        let snap = self.mixer()?.snapshot().map_err(map_err)?;
        let found = if session {
            snap.sessions.iter().find(|s| s.id == id).map(|s| s.muted)
        } else {
            snap.devices
                .iter()
                .find(|d| d.id == id)
                .and_then(|d| d.muted)
        };
        found.ok_or_else(|| ActionError::NotAvailable("that item is not available".into()))
    }

    fn mic_id(&self) -> Result<String, ActionError> {
        let snap = self.mixer()?.snapshot().map_err(map_err)?;
        snap.default_mic()
            .map(|d| d.id.clone())
            .ok_or_else(|| ActionError::NotAvailable("no microphone found".into()))
    }

    #[allow(clippy::too_many_lines)] // one arm per action id
    fn run(&self, action: PlatformAction) -> Result<(), ActionError> {
        match action {
            PlatformAction::SessionLevel(id, l) => self
                .mixer()?
                .set_session_level(&id, l.clamp(0.0, 1.0))
                .map_err(map_err),
            PlatformAction::SessionMute(id, m) => {
                let m = match m {
                    Some(m) => m,
                    None => !self.muted_now(&id, true)?,
                };
                self.mixer()?.set_session_muted(&id, m).map_err(map_err)
            }
            PlatformAction::DeviceLevel(id, l) => self
                .mixer()?
                .set_device_level(&id, l.clamp(0.0, 1.0))
                .map_err(map_err),
            PlatformAction::DeviceMute(id, m) => {
                let m = match m {
                    Some(m) => m,
                    None => !self.muted_now(&id, false)?,
                };
                self.mixer()?.set_device_muted(&id, m).map_err(map_err)
            }
            PlatformAction::DefaultDevice(id) => {
                self.mixer()?.set_default_device(&id).map_err(map_err)
            }
            PlatformAction::MicLevel(l) => {
                let id = self.mic_id()?;
                self.mixer()?
                    .set_device_level(&id, l.clamp(0.0, 1.0))
                    .map_err(map_err)
            }
            PlatformAction::MicMute(m) => {
                let id = self.mic_id()?;
                let m = match m {
                    Some(m) => m,
                    None => !self.muted_now(&id, false)?,
                };
                self.mixer()?.set_device_muted(&id, m).map_err(map_err)
            }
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
            return Box::pin(self.shortcuts.run_with(spec, args));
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

#[cfg(test)]
mod mixer_tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::platform::mixer::{DeviceSnapshot, Mixer, MixerSnapshot, SessionSnapshot};

    #[derive(Default)]
    struct FakeMixer {
        log: Mutex<Vec<String>>,
    }

    impl Mixer for FakeMixer {
        fn snapshot(&self) -> Result<MixerSnapshot, PlatformError> {
            Ok(MixerSnapshot {
                devices: vec![
                    DeviceSnapshot {
                        id: "mic1".into(),
                        name: "Mic".into(),
                        capture: true,
                        is_default: true,
                        level: Some(0.5),
                        muted: Some(true),
                    },
                    DeviceSnapshot {
                        id: "out1".into(),
                        name: "Speakers".into(),
                        capture: false,
                        is_default: true,
                        level: Some(0.5),
                        muted: Some(false),
                    },
                ],
                sessions: vec![SessionSnapshot {
                    id: "s1".into(),
                    name: "app".into(),
                    pid: 4,
                    level: 1.0,
                    muted: false,
                    peak: None,
                    active: true,
                    system: false,
                }],
            })
        }
        fn set_session_level(&self, id: &str, l: f32) -> Result<(), PlatformError> {
            self.log
                .lock()
                .unwrap()
                .push(format!("session {id} {l:.2}"));
            Ok(())
        }
        fn set_session_muted(&self, id: &str, m: bool) -> Result<(), PlatformError> {
            self.log
                .lock()
                .unwrap()
                .push(format!("session {id} mute {m}"));
            Ok(())
        }
        fn set_device_level(&self, id: &str, l: f32) -> Result<(), PlatformError> {
            self.log.lock().unwrap().push(format!("device {id} {l:.2}"));
            Ok(())
        }
        fn set_device_muted(&self, id: &str, m: bool) -> Result<(), PlatformError> {
            self.log
                .lock()
                .unwrap()
                .push(format!("device {id} mute {m}"));
            Ok(())
        }
        fn set_default_device(&self, id: &str) -> Result<(), PlatformError> {
            self.log.lock().unwrap().push(format!("default {id}"));
            Ok(())
        }
    }

    async fn call(ex: &PlatformExecutor, id: &str, args: Value) -> Result<(), ActionError> {
        let spec = builtin_spec(id).expect("builtin");
        ex.execute(&spec, &args).await
    }

    #[tokio::test]
    async fn mixer_ids_reach_the_adapter() {
        let fake = Arc::new(FakeMixer::default());
        let ex = PlatformExecutor::new(Platform::none().with_mixer(Some(fake.clone())));
        call(&ex, "audio.session.set", json!({"id": "s1", "value": 30}))
            .await
            .unwrap();
        call(&ex, "audio.session.mute", json!({"id": "s1"}))
            .await
            .unwrap();
        call(&ex, "audio.device.set", json!({"id": "out1", "value": 200}))
            .await
            .unwrap();
        call(
            &ex,
            "audio.device.mute",
            json!({"id": "out1", "value": true}),
        )
        .await
        .unwrap();
        call(&ex, "audio.default.set", json!({"id": "out1"}))
            .await
            .unwrap();
        call(&ex, "mic.set", json!({"value": 75})).await.unwrap();
        call(&ex, "mic.mute", Value::Null).await.unwrap();
        assert_eq!(
            *fake.log.lock().unwrap(),
            [
                "session s1 0.30",
                "session s1 mute true",
                "device out1 1.00",
                "device out1 mute true",
                "default out1",
                "device mic1 0.75",
                "device mic1 mute false",
            ]
        );
    }

    #[tokio::test]
    async fn mixer_args_are_validated() {
        let fake = Arc::new(FakeMixer::default());
        let ex = PlatformExecutor::new(Platform::none().with_mixer(Some(fake)));
        for (id, args) in [
            ("audio.session.set", json!({"value": 30})),
            ("audio.session.set", json!({"id": "", "value": 30})),
            ("audio.session.set", json!({"id": "s1", "value": "loud"})),
            ("audio.device.mute", json!({"id": "x", "value": "yes"})),
            ("audio.default.set", json!({"id": 7})),
            ("mic.set", Value::Null),
        ] {
            let e = call(&ex, id, args).await.unwrap_err();
            assert_eq!(e.code(), "invalid_args", "{id}");
        }
        let none = PlatformExecutor::new(Platform::none());
        let e = call(&none, "mic.mute", Value::Null).await.unwrap_err();
        assert_eq!(e.code(), "not_available");
    }

    #[test]
    fn default_device_asks_for_a_tap_and_sliders_are_rate_limited() {
        assert_eq!(
            builtin_spec("audio.default.set").unwrap().risk,
            Risk::Confirm
        );
        assert_eq!(builtin_spec("mic.set").unwrap().rate_limit(), 20);
        assert_eq!(builtin_spec("audio.session.mute").unwrap().risk, Risk::Safe);
    }
}

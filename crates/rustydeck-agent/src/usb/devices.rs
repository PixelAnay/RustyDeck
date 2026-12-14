//! Supervised device loop: follows `host:track-devices-l`, runs the key exchange and the `adb reverse` rule for each
//! authorized phone and publishes the list on the `devices.usb` topic (BLUEPRINT 8.2).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use rd_adb::{
    AdbClient, AdbError, Device, DeviceEvent, DeviceState, QuirkTable, ServerGuard, ServerStatus,
};
use serde_json::json;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::keys::DeviceKeys;
use super::provision::{push_pin, read_device_key, ProvisionError};
use crate::hub::Hub;

/// Hub topic with the list of USB devices.
pub const TOPIC: &str = "devices.usb";
/// Hub topic with the state of the adb server itself: `{adb: "ok"|"starting"|"missing"|"error", detail}`.
pub const STATUS_TOPIC: &str = "usb.status";
/// While the adb server is down, it is probed this often.
pub const SERVER_RETRY: Duration = Duration::from_secs(2);
/// Devices that are ready but not linked (app missing, key not readable) are retried this often.
pub const RECHECK_EVERY: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum DevicesError {
    #[error("adb: {0}")]
    Adb(#[from] AdbError),
    #[error("the adb event reader stopped")]
    ReaderStopped,
}

/// What the loop needs. Cheap to clone for each supervisor restart.
#[derive(Clone)]
pub struct DeviceContext {
    pub adb: AdbClient,
    /// Starts the adb server when it is not running.
    pub server: Arc<ServerGuard>,
    pub hub: Arc<Hub>,
    pub keys: Arc<DeviceKeys>,
    pub quirks: QuirkTable,
    /// Fingerprint pushed to phones.
    pub fingerprint: String,
    /// Port the phone connects to (`tcp:<device_port>` on the phone).
    pub device_port: u16,
    /// Port of the USB listener on this computer.
    pub usb_port: u16,
    /// How often unlinked phones are retried and linked phones are re-verified.
    pub recheck_every: Duration,
}

struct Entry {
    device: Device,
    /// Key read, pin pushed and reverse rule in place.
    linked: bool,
    /// Short reason code while not linked.
    problem: Option<&'static str>,
}

struct Table {
    entries: BTreeMap<String, Entry>,
}

fn state_name(s: &DeviceState) -> String {
    match s {
        DeviceState::Device => "device".into(),
        DeviceState::Offline => "offline".into(),
        DeviceState::Unauthorized => "unauthorized".into(),
        DeviceState::Authorizing => "authorizing".into(),
        DeviceState::Connecting => "connecting".into(),
        DeviceState::Recovery => "recovery".into(),
        DeviceState::Bootloader => "bootloader".into(),
        DeviceState::Unknown(o) => o.clone(),
    }
}

fn problem_code(e: &ProvisionError) -> &'static str {
    match e {
        ProvisionError::NotInstalled => "app_missing",
        ProvisionError::WrongPackage | ProvisionError::BadReply | ProvisionError::BadPin => {
            "bad_reply"
        }
        ProvisionError::Adb(_) => "adb_error",
    }
}

impl Table {
    fn publish(&self, hub: &Hub) {
        let list: Vec<_> = self
            .entries
            .values()
            .map(|e| {
                json!({
                    "serial": e.device.serial,
                    "model": e.device.model,
                    "state": state_name(&e.device.state),
                    "linked": e.linked,
                    "problem": e.problem,
                })
            })
            .collect();
        hub.publish(TOPIC, json!(list));
    }
}

/// Key exchange, pin push and reverse rule for one ready device.
async fn provision(ctx: &DeviceContext, device: &Device) -> Result<(), ProvisionError> {
    let serial = &device.serial;
    let sdk = ctx.adb.sdk_level(serial).await.unwrap_or_else(|e| {
        tracing::debug!("cannot read the SDK level of a phone: {e}");
        None
    });
    let quirks = ctx.quirks.lookup(device.model.as_deref(), sdk);
    let key = read_device_key(&ctx.adb, serial).await?;
    push_pin(&ctx.adb, serial, &ctx.fingerprint).await?;
    ctx.adb
        .reverse_reconcile(
            serial,
            &format!("tcp:{}", ctx.device_port),
            &format!("tcp:{}", ctx.usb_port),
            quirks,
        )
        .await?;
    // Trust the key only once the whole link is in place.
    if !ctx.keys.trust(serial, &key) {
        return Err(ProvisionError::BadReply);
    }
    Ok(())
}

impl Table {
    async fn link(&mut self, ctx: &DeviceContext, serial: &str) {
        let Some(device) = self.entries.get(serial).map(|e| e.device.clone()) else {
            return;
        };
        let result = provision(ctx, &device).await;
        let Some(entry) = self.entries.get_mut(serial) else {
            return;
        };
        match result {
            Ok(()) => {
                tracing::info!(model = ?device.model, "USB phone linked");
                entry.linked = true;
                entry.problem = None;
            }
            Err(e) => {
                tracing::info!("USB phone not linked: {e}");
                ctx.keys.revoke(serial);
                entry.linked = false;
                entry.problem = Some(problem_code(&e));
            }
        }
    }

    async fn apply(&mut self, ctx: &DeviceContext, ev: DeviceEvent) {
        match ev {
            DeviceEvent::Removed(d) => {
                ctx.keys.revoke(&d.serial);
                self.entries.remove(&d.serial);
            }
            DeviceEvent::Added(d) | DeviceEvent::StateChanged { device: d, .. } => {
                let serial = d.serial.clone();
                let ready = d.state.is_ready();
                self.entries.insert(
                    serial.clone(),
                    Entry {
                        device: d,
                        linked: false,
                        problem: None,
                    },
                );
                if ready {
                    self.link(ctx, &serial).await;
                } else {
                    ctx.keys.revoke(&serial);
                }
            }
        }
    }

    /// Re-check the reverse rule of linked phones. A rule can vanish while the phone stays connected (an adb
    /// server restart, db reverse --remove). The reconcile is idempotent: it changes nothing when the rule exists.
    async fn verify_linked(&mut self, ctx: &DeviceContext) {
        let linked: Vec<Device> = self
            .entries
            .values()
            .filter(|e| e.device.state.is_ready() && e.linked)
            .map(|e| e.device.clone())
            .collect();
        for device in linked {
            let sdk = ctx.adb.sdk_level(&device.serial).await.unwrap_or(None);
            let quirks = ctx.quirks.lookup(device.model.as_deref(), sdk);
            let outcome = ctx
                .adb
                .reverse_reconcile(
                    &device.serial,
                    &format!("tcp:{}", ctx.device_port),
                    &format!("tcp:{}", ctx.usb_port),
                    quirks,
                )
                .await;
            match outcome {
                Ok(o) if o.added || !o.removed.is_empty() => {
                    tracing::info!(model = ?device.model, "USB reverse rule restored");
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::info!("USB phone lost its reverse rule: {e}");
                    ctx.keys.revoke(&device.serial);
                    if let Some(entry) = self.entries.get_mut(&device.serial) {
                        entry.linked = false;
                        entry.problem = Some("adb_error");
                    }
                }
            }
        }
    }
    async fn retry_unlinked(&mut self, ctx: &DeviceContext) -> bool {
        let todo: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, e)| e.device.state.is_ready() && !e.linked)
            .map(|(s, _)| s.clone())
            .collect();
        for s in &todo {
            self.link(ctx, s).await;
        }
        !todo.is_empty()
    }
}

/// Run until `cancel` fires or adb fails. The caller (supervisor) restarts it with backoff. A restart re-announces
/// every device, which re-runs the exchange: all steps are idempotent.
pub async fn run(ctx: DeviceContext, cancel: CancellationToken) -> Result<(), DevicesError> {
    if !wait_for_server(&ctx, &cancel).await {
        return Ok(());
    }
    let mut tracker = ctx.adb.track_devices().await?;
    // The tracker is read from its own task: a frame cut in half by a timeout would corrupt the stream.
    let (tx, mut rx) = mpsc::channel::<Result<Vec<DeviceEvent>, AdbError>>(8);
    let reader = tokio::spawn(async move {
        loop {
            let r = tracker.next_events().await;
            let stop = r.is_err();
            if tx.send(r).await.is_err() || stop {
                return;
            }
        }
    });
    let _abort = AbortOnDrop(reader);
    let mut table = Table {
        entries: BTreeMap::new(),
    };
    let mut retry = tokio::time::interval(ctx.recheck_every);
    retry.tick().await;
    let result = loop {
        tokio::select! {
            () = cancel.cancelled() => break Ok(()),
            _ = retry.tick() => {
                table.verify_linked(&ctx).await;
                if table.retry_unlinked(&ctx).await { table.publish(&ctx.hub); }
            }
            msg = rx.recv() => match msg {
                None => break Err(DevicesError::ReaderStopped),
                Some(Err(e)) => break Err(e.into()),
                Some(Ok(events)) => {
                    for ev in events { table.apply(&ctx, ev).await; }
                    table.publish(&ctx.hub);
                }
            }
        }
    };
    for e in table.entries.keys() {
        ctx.keys.revoke(e);
    }
    ctx.hub.publish(TOPIC, json!([]));
    result
}

fn publish_status(hub: &Hub, adb: &str, detail: &str) {
    hub.publish(STATUS_TOPIC, json!({ "adb": adb, "detail": detail }));
}

/// Make sure an adb server answers, starting one when needed. Returns false when cancelled. A missing adb is not an
/// error for the supervisor: the loop waits and looks again, so installing adb needs no restart.
async fn wait_for_server(ctx: &DeviceContext, cancel: &CancellationToken) -> bool {
    let mut warned = false;
    loop {
        let (adb, detail, wait) = match ctx.server.ensure().await {
            ServerStatus::Running => ("ok", String::new(), None),
            ServerStatus::Started => {
                tracing::info!("adb server started");
                ("ok", String::new(), None)
            }
            ServerStatus::Throttled => (
                "starting",
                "Waiting to start adb again.".into(),
                Some(SERVER_RETRY),
            ),
            ServerStatus::Missing => {
                if !std::mem::replace(&mut warned, true) {
                    tracing::warn!(
                        "adb was not found; USB phones cannot be used until it is installed"
                    );
                }
                (
                    "missing",
                    "adb was not found. Install Android platform-tools or set RUSTYDECK_ADB."
                        .into(),
                    Some(ctx.recheck_every),
                )
            }
            ServerStatus::Failed(why) => {
                tracing::info!("could not start the adb server: {why}");
                ("error", why, Some(SERVER_RETRY))
            }
        };
        publish_status(&ctx.hub, adb, &detail);
        let Some(wait) = wait else { return true };
        tokio::select! {
            () = cancel.cancelled() => return false,
            () = tokio::time::sleep(wait) => {}
        }
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

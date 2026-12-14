//! Device loop against a fake adb server: key exchange, pin push, reverse rule, topic, cleanup.

use std::sync::Arc;
use std::time::Duration;

use rd_adb::{AdbClient, QuirkTable};
use rustydeck_agent::hub::Hub;
use rustydeck_agent::usb::{DeviceContext, DeviceKeys, DEVICES_TOPIC};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

mod usb_support;
use usb_support::{FakeAdb, KEY};

const FP: &str = "abababababababababababababababababababababababababababababababab";

struct Rig {
    adb: FakeAdb,
    hub: Arc<Hub>,
    keys: Arc<DeviceKeys>,
    cancel: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

async fn rig(list: &str) -> Rig {
    let adb = FakeAdb::start(list).await;
    let hub = Arc::new(Hub::new());
    let keys = Arc::new(DeviceKeys::new());
    let ctx = DeviceContext {
        adb: AdbClient::new(adb.addr.clone()),
        hub: hub.clone(),
        keys: keys.clone(),
        quirks: QuirkTable::builtin(),
        fingerprint: FP.into(),
        device_port: 47600,
        usb_port: 51234,
        recheck_every: Duration::from_millis(100),
    };
    let cancel = CancellationToken::new();
    let c = cancel.clone();
    let task = tokio::spawn(async move {
        let _ = rustydeck_agent::usb::devices_run(ctx, c).await;
    });
    Rig {
        adb,
        hub,
        keys,
        cancel,
        task,
    }
}

async fn eventually(mut f: impl FnMut() -> bool) {
    for _ in 0..100 {
        if f() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("condition not reached");
}

fn devices(hub: &Hub) -> Vec<Value> {
    hub.snapshot(DEVICES_TOPIC)
        .and_then(|(_, v)| v.as_array().cloned())
        .unwrap_or_default()
}

#[tokio::test]
async fn ready_device_gets_key_pin_and_reverse() {
    let r = rig("PH1\tdevice usb:1 product:p model:Pixel_7 transport_id:1\n").await;
    eventually(|| r.keys.verify(KEY)).await;
    assert_eq!(
        r.adb.rules("PH1"),
        vec![("tcp:47600".to_string(), "tcp:51234".to_string())]
    );
    let log = r.adb.log().join("\n");
    assert!(log.contains("content"), "{log}");
    assert!(log.contains(&format!("pin:s:{FP}")), "{log}");
    eventually(|| devices(&r.hub).first().is_some_and(|d| d["linked"] == true)).await;
    let d = &devices(&r.hub)[0];
    assert_eq!(d["serial"], "PH1");
    assert_eq!(d["model"], "Pixel_7");
    assert_eq!(d["state"], "device");

    // Removal clears the key and the list.
    r.adb.set_devices("");
    eventually(|| !r.keys.verify(KEY)).await;
    eventually(|| devices(&r.hub).is_empty()).await;
    r.cancel.cancel();
    r.task.await.unwrap();
}

#[tokio::test]
async fn unauthorized_device_is_listed_but_not_linked() {
    let r = rig("PH2\tunauthorized usb:1 transport_id:2\n").await;
    eventually(|| !devices(&r.hub).is_empty()).await;
    let d = &devices(&r.hub)[0];
    assert_eq!(d["state"], "unauthorized");
    assert_eq!(d["linked"], false);
    assert!(r.keys.is_empty());
    assert_eq!(r.adb.rules("PH2").len(), 0);

    // It becomes ready later: now it links.
    r.adb.set_devices("PH2\tdevice usb:1 transport_id:2\n");
    eventually(|| r.keys.verify(KEY)).await;
    r.cancel.cancel();
}

#[tokio::test]
async fn missing_app_is_reported_and_no_key_trusted() {
    let r = rig("").await;
    r.adb.set_key_reply("No result found.\n");
    r.adb.set_devices("PH3\tdevice usb:1 transport_id:3\n");
    eventually(|| {
        devices(&r.hub)
            .first()
            .is_some_and(|d| d["problem"] == "app_missing")
    })
    .await;
    assert!(!r.keys.verify(KEY));
    r.cancel.cancel();
}

#[tokio::test]
async fn reverse_list_is_consulted_without_quirk() {
    // The fake reports SDK 30: no quirk applies, so rules are listed first (quirk cases live in rd-adb).
    let r = rig("PH4\tdevice usb:1 transport_id:4\n").await;
    eventually(|| r.keys.verify(KEY)).await;
    assert!(r.adb.log().iter().any(|l| l == "reverse:list-forward"));
    r.cancel.cancel();
}

#[tokio::test]
async fn deleted_reverse_rule_is_restored_while_the_phone_stays_connected() {
    let r = rig("PH5\tdevice usb:1 product:p model:Moto transport_id:5\n").await;
    eventually(|| r.keys.verify(KEY)).await;
    eventually(|| r.adb.rules("PH5").len() == 1).await;

    r.adb.clear_rules("PH5");
    eventually(|| r.adb.rules("PH5").len() == 1).await;
    assert_eq!(
        r.adb.rules("PH5"),
        vec![("tcp:47600".to_string(), "tcp:51234".to_string())]
    );
    assert!(r.keys.verify(KEY), "the key stays trusted");
    r.cancel.cancel();
}

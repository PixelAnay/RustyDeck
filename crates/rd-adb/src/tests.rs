#![allow(clippy::assert_is_empty)]
use std::time::Duration;

use crate::fake::FakeAdb;
use crate::*;

const T: Duration = Duration::from_secs(5);

async fn next(t: &mut DeviceTracker) -> Vec<DeviceEvent> {
    tokio::time::timeout(T, t.next_events())
        .await
        .expect("timed out waiting for frame")
        .unwrap()
}

#[tokio::test]
async fn version_and_device_list() {
    let fake = FakeAdb::start("S1 device model:Pixel_6 transport_id:1\n").await;
    let c = AdbClient::new(&fake.addr);
    assert_eq!(c.version().await.unwrap(), 0x29);
    let d = c.devices().await.unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].model.as_deref(), Some("Pixel_6"));
}

#[tokio::test]
async fn tracker_sees_add_remove_and_states() {
    let fake = FakeAdb::start("").await;
    let mut t = AdbClient::new(&fake.addr).track_devices().await.unwrap();
    assert!(next(&mut t).await.is_empty());

    fake.set_devices("S1 unauthorized transport_id:1\n");
    let ev = next(&mut t).await;
    assert!(matches!(&ev[..], [DeviceEvent::Added(d)] if d.state == DeviceState::Unauthorized));

    fake.set_devices("S1 device model:Pixel_6 transport_id:1\nS2 offline\n");
    let ev = next(&mut t).await;
    assert_eq!(ev.len(), 2);
    assert!(
        matches!(&ev[0], DeviceEvent::StateChanged { device, previous }
        if device.serial == "S1" && device.state.is_ready() && *previous == DeviceState::Unauthorized)
    );
    assert!(
        matches!(&ev[1], DeviceEvent::Added(d) if d.serial == "S2" && d.state == DeviceState::Offline)
    );
    assert_eq!(t.devices().len(), 2);

    fake.set_devices("S2 device\n");
    let ev = next(&mut t).await;
    assert_eq!(ev.len(), 2);
    assert!(matches!(&ev[0], DeviceEvent::Removed(d) if d.serial == "S1"));
    assert!(matches!(&ev[1], DeviceEvent::StateChanged { device, .. } if device.serial == "S2"));

    fake.set_devices("");
    let ev = next(&mut t).await;
    assert!(matches!(&ev[..], [DeviceEvent::Removed(d)] if d.serial == "S2"));
}

#[tokio::test]
async fn tracker_reports_disconnect() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        let mut b = [0u8; 64];
        let _ = s.read(&mut b).await;
        s.write_all(b"OKAY0008S1 offl\n").await.unwrap();
    });
    let mut t = AdbClient::new(addr).track_devices().await.unwrap();
    assert_eq!(next(&mut t).await.len(), 1);
    let r = tokio::time::timeout(T, t.next_events()).await.unwrap();
    assert!(matches!(r, Err(AdbError::Disconnected)));
}

#[tokio::test]
async fn offline_and_unauthorized_devices_refuse_commands() {
    let fake = FakeAdb::start("A unauthorized\nB offline\nC device\n").await;
    let c = AdbClient::new(&fake.addr);
    for s in ["A", "B", "missing"] {
        assert!(
            matches!(c.reverse_list(s).await, Err(AdbError::Fail(_))),
            "{s}"
        );
    }
    let e = c.reverse_list("A").await.unwrap_err();
    assert!(e.to_string().contains("unauthorized"));
    assert!(c.reverse_list("C").await.unwrap().is_empty());
    assert!(matches!(
        c.reverse_list("bad serial").await,
        Err(AdbError::InvalidArgument(_))
    ));
}

#[tokio::test]
async fn reconcile_is_idempotent() {
    let fake = FakeAdb::start("S1 device\n").await;
    let c = AdbClient::new(&fake.addr);
    let q = Quirks::default();

    let o = c
        .reverse_reconcile("S1", "tcp:47600", "tcp:5000", q)
        .await
        .unwrap();
    assert!(o.added && o.removed.is_empty());
    assert_eq!(
        fake.rules("S1"),
        vec![("tcp:47600".into(), "tcp:5000".into())]
    );
    assert_eq!(fake.change_requests(), 1);

    let o = c
        .reverse_reconcile("S1", "tcp:47600", "tcp:5000", q)
        .await
        .unwrap();
    assert_eq!(o, ReconcileOutcome::default());
    assert_eq!(
        fake.change_requests(),
        1,
        "no change commands when in place"
    );
    assert_eq!(fake.rules("S1").len(), 1);
}

#[tokio::test]
async fn reconcile_replaces_stale_rule_and_keeps_others() {
    let fake = FakeAdb::start("S1 device\n").await;
    fake.preload_rule("S1", "tcp:47600", "tcp:4000");
    fake.preload_rule("S1", "tcp:9999", "tcp:1");
    let c = AdbClient::new(&fake.addr);

    let o = c
        .reverse_reconcile("S1", "tcp:47600", "tcp:5000", Quirks::default())
        .await
        .unwrap();
    assert!(o.added);
    assert_eq!(o.removed.len(), 1);
    assert_eq!(o.removed[0].local, "tcp:4000");
    let mut rules = fake.rules("S1");
    rules.sort();
    assert_eq!(
        rules,
        vec![
            ("tcp:47600".to_string(), "tcp:5000".to_string()),
            ("tcp:9999".to_string(), "tcp:1".to_string())
        ]
    );
}

#[tokio::test]
async fn reconcile_on_device_with_broken_list_uses_quirk() {
    let fake = FakeAdb::start("S1 device\n").await;
    fake.set_list_faults(true);
    let c = AdbClient::new(&fake.addr);
    assert!(c.reverse_list("S1").await.is_err());

    let q = QuirkTable::builtin().lookup(Some("Old"), Some(22));
    assert!(q.reverse_list_broken);
    for _ in 0..2 {
        let o = c
            .reverse_reconcile("S1", "tcp:47600", "tcp:5000", q)
            .await
            .unwrap();
        assert!(o.added);
        assert_eq!(
            fake.rules("S1"),
            vec![("tcp:47600".into(), "tcp:5000".into())]
        );
    }
}

#[tokio::test]
async fn reconcile_fails_on_unauthorized_device() {
    let fake = FakeAdb::start("S1 unauthorized\n").await;
    let c = AdbClient::new(&fake.addr);
    let r = c
        .reverse_reconcile("S1", "tcp:47600", "tcp:5000", Quirks::default())
        .await;
    assert!(matches!(r, Err(AdbError::Fail(_))));
    assert_eq!(fake.change_requests(), 0);
}

#[tokio::test]
async fn reverse_add_rejects_injection() {
    let fake = FakeAdb::start("S1 device\n").await;
    let c = AdbClient::new(&fake.addr);
    let r = c.reverse_add("S1", "tcp:1;tcp:2", "tcp:3").await;
    assert!(matches!(r, Err(AdbError::InvalidArgument(_))));
    assert!(fake.log().is_empty());
}

#[tokio::test]
async fn shell_quotes_and_caps() {
    let fake = FakeAdb::start("S1 device\n").await;
    let c = AdbClient::new(&fake.addr);
    let o = c.shell("S1", &["echo", "it's"], T, 1024).await.unwrap();
    assert_eq!(o.text.trim(), "ran:'echo' 'it'\\''s'");
    assert!(!o.truncated);

    let o = c.shell("S1", &["big"], T, 100).await.unwrap();
    assert_eq!(o.text.len(), 100);
    assert!(o.truncated);

    assert!(matches!(
        c.shell("S1", &[], T, 10).await,
        Err(AdbError::InvalidArgument(_))
    ));
    assert_eq!(c.sdk_level("S1").await.unwrap(), Some(23));
}

#[tokio::test]
async fn connect_failure_is_an_error() {
    let c = AdbClient::new("127.0.0.1:1").with_timeout(Duration::from_secs(2));
    assert!(c.devices().await.is_err());
}

use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use crate::device::{parse_device_list, Device, DeviceTracker};
use crate::quirks::Quirks;
use crate::wire;
use crate::AdbError;

pub const DEFAULT_ADB_ADDR: &str = "127.0.0.1:5037";

/// One `reverse` rule: connections the device makes to `remote` reach `local` on the PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReverseRule {
    pub remote: String,
    pub local: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReconcileOutcome {
    /// The wanted rule was added by this call (false when it already existed).
    pub added: bool,
    /// Stale rules on our remote endpoint that were removed.
    pub removed: Vec<ReverseRule>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutput {
    /// Combined stdout and stderr (the adb shell v1 service has no exit code).
    pub text: String,
    pub truncated: bool,
}

/// Client for the adb server's host protocol. Cheap to clone; every call opens its own
/// connection, as the protocol expects.
#[derive(Debug, Clone)]
pub struct AdbClient {
    addr: String,
    timeout: Duration,
}

/// Quote one argument for the device's `sh`.
fn sh_quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', "'\\''"))
}

fn parse_reverse_list(text: &str) -> Vec<ReverseRule> {
    text.lines()
        .filter_map(|l| {
            let t: Vec<_> = l.split_whitespace().collect();
            match t.as_slice() {
                [.., remote, local] => Some(ReverseRule {
                    remote: (*remote).to_string(),
                    local: (*local).to_string(),
                }),
                _ => None,
            }
        })
        .collect()
}

fn check_endpoint(s: &str) -> Result<(), AdbError> {
    let ok = !s.is_empty()
        && s.contains(':')
        && !s.contains(';')
        && s.bytes().all(|b| b.is_ascii_graphic());
    if ok {
        Ok(())
    } else {
        Err(AdbError::InvalidArgument(format!("bad endpoint {s:?}")))
    }
}

impl Default for AdbClient {
    fn default() -> Self {
        Self::new(DEFAULT_ADB_ADDR)
    }
}

impl AdbClient {
    pub fn new(addr: impl Into<String>) -> Self {
        Self {
            addr: addr.into(),
            timeout: Duration::from_secs(5),
        }
    }

    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    async fn within<T>(
        &self,
        what: &'static str,
        f: impl std::future::Future<Output = Result<T, AdbError>>,
    ) -> Result<T, AdbError> {
        tokio::time::timeout(self.timeout, f)
            .await
            .map_err(|_| AdbError::Timeout(what))?
    }

    async fn connect(&self) -> Result<TcpStream, AdbError> {
        let s = self
            .within("connect", async {
                TcpStream::connect(&self.addr).await.map_err(AdbError::from)
            })
            .await?;
        s.set_nodelay(true)?;
        Ok(s)
    }

    /// Open a connection and start `service` (a host service such as `host:devices-l`).
    async fn open(&self, service: &str) -> Result<TcpStream, AdbError> {
        let mut s = self.connect().await?;
        self.within("request", async {
            wire::send_request(&mut s, service).await?;
            wire::read_status(&mut s).await
        })
        .await?;
        Ok(s)
    }

    /// Open a connection bound to `serial` and start a device `service` on it.
    async fn open_device(&self, serial: &str, service: &str) -> Result<TcpStream, AdbError> {
        if serial.is_empty() || serial.contains(char::is_whitespace) || serial.contains(':') {
            return Err(AdbError::InvalidArgument(format!("bad serial {serial:?}")));
        }
        let mut s = self.open(&format!("host:transport:{serial}")).await?;
        self.within("request", async {
            wire::send_request(&mut s, service).await?;
            wire::read_status(&mut s).await
        })
        .await?;
        Ok(s)
    }

    pub async fn version(&self) -> Result<u32, AdbError> {
        let mut s = self.open("host:version").await?;
        let p = self.within("read", wire::read_payload(&mut s)).await?;
        u32::from_str_radix(String::from_utf8_lossy(&p).trim(), 16)
            .map_err(|_| AdbError::Protocol("bad version".into()))
    }

    pub async fn devices(&self) -> Result<Vec<Device>, AdbError> {
        let mut s = self.open("host:devices-l").await?;
        let p = self.within("read", wire::read_payload(&mut s)).await?;
        Ok(parse_device_list(&String::from_utf8_lossy(&p)))
    }

    /// Start `host:track-devices-l`.
    pub async fn track_devices(&self) -> Result<DeviceTracker, AdbError> {
        let s = self.open("host:track-devices-l").await?;
        Ok(DeviceTracker::new(s))
    }

    pub async fn reverse_list(&self, serial: &str) -> Result<Vec<ReverseRule>, AdbError> {
        let mut s = self.open_device(serial, "reverse:list-forward").await?;
        let p = self.within("read", wire::read_payload(&mut s)).await?;
        Ok(parse_reverse_list(&String::from_utf8_lossy(&p)))
    }

    pub async fn reverse_add(
        &self,
        serial: &str,
        remote: &str,
        local: &str,
    ) -> Result<(), AdbError> {
        check_endpoint(remote)?;
        check_endpoint(local)?;
        let mut s = self
            .open_device(serial, &format!("reverse:forward:{remote};{local}"))
            .await?;
        self.within(
            "reverse add",
            wire::read_optional_status(&mut s, Duration::from_millis(300)),
        )
        .await
    }

    pub async fn reverse_remove(&self, serial: &str, remote: &str) -> Result<(), AdbError> {
        check_endpoint(remote)?;
        let mut s = self
            .open_device(serial, &format!("reverse:killforward:{remote}"))
            .await?;
        self.within(
            "reverse remove",
            wire::read_optional_status(&mut s, Duration::from_millis(300)),
        )
        .await
    }

    /// Make exactly one rule `remote -> local` exist on our `remote` endpoint. Idempotent:
    /// calling it again with the rule in place sends no change commands.
    pub async fn reverse_reconcile(
        &self,
        serial: &str,
        remote: &str,
        local: &str,
        quirks: Quirks,
    ) -> Result<ReconcileOutcome, AdbError> {
        let mut out = ReconcileOutcome::default();
        if quirks.reverse_list_broken {
            // Cannot trust the list: clear our endpoint (a miss is fine) and add.
            if let Err(e) = self.reverse_remove(serial, remote).await {
                tracing::debug!("reverse remove before add failed (ignored): {e}");
            }
            self.reverse_add(serial, remote, local).await?;
            out.added = true;
            return Ok(out);
        }
        let rules = self.reverse_list(serial).await?;
        let mut present = false;
        let mut stale = Vec::new();
        for r in rules.into_iter().filter(|r| r.remote == remote) {
            if r.local == local && !present {
                present = true;
            } else {
                stale.push(r);
            }
        }
        if !stale.is_empty() {
            self.reverse_remove(serial, remote).await?;
            out.removed = stale;
            present = false;
        } else if quirks.reverse_kill_before_add && !present {
            if let Err(e) = self.reverse_remove(serial, remote).await {
                tracing::debug!("reverse remove before add failed (ignored): {e}");
            }
        }
        if !present {
            self.reverse_add(serial, remote, local).await?;
            out.added = true;
        }
        Ok(out)
    }

    /// Run a command on the device. Arguments are quoted for the device `sh`; nothing runs
    /// on the host. Output is capped at `cap` bytes and the whole call at `timeout`.
    pub async fn shell(
        &self,
        serial: &str,
        args: &[&str],
        timeout: Duration,
        cap: usize,
    ) -> Result<ShellOutput, AdbError> {
        if args.is_empty() || args.iter().any(|a| a.contains('\0')) {
            return Err(AdbError::InvalidArgument(
                "empty command or NUL byte".into(),
            ));
        }
        let cmd = args
            .iter()
            .map(|a| sh_quote(a))
            .collect::<Vec<_>>()
            .join(" ");
        let work = async {
            let mut s = self.open_device(serial, &format!("shell:{cmd}")).await?;
            let (bytes, truncated) = wire::read_capped(&mut s, cap).await?;
            let _ = s.shutdown().await;
            Ok::<_, AdbError>(ShellOutput {
                text: String::from_utf8_lossy(&bytes).into_owned(),
                truncated,
            })
        };
        tokio::time::timeout(timeout, work)
            .await
            .map_err(|_| AdbError::Timeout("shell"))?
    }

    /// Android SDK level of the device (`ro.build.version.sdk`), if it answers.
    pub async fn sdk_level(&self, serial: &str) -> Result<Option<u32>, AdbError> {
        let o = self
            .shell(
                serial,
                &["getprop", "ro.build.version.sdk"],
                Duration::from_secs(5),
                64,
            )
            .await?;
        Ok(o.text.trim().parse().ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(sh_quote("a b"), "'a b'");
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
        assert_eq!(sh_quote("$(rm -rf /);x"), "'$(rm -rf /);x'");
    }

    #[test]
    fn reverse_list_parsing() {
        let r = parse_reverse_list("(reverse) tcp:47600 tcp:51234\nUsbFfs tcp:1 tcp:2\n\nbad\n");
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].remote, "tcp:47600");
        assert_eq!(r[0].local, "tcp:51234");
    }

    #[test]
    fn endpoint_validation() {
        assert!(check_endpoint("tcp:1").is_ok());
        for bad in ["", "tcp1", "tcp:1;tcp:2", "tcp:1 x", "tcp:\n"] {
            assert!(check_endpoint(bad).is_err(), "{bad:?}");
        }
    }
}

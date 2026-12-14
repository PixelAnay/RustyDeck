//! Own addresses and the Host header guard for the Wi-Fi listener (BLUEPRINT 8.6, 10.2).
//!
//! DNS rebinding makes a browser send a request to our IP with `Host: attacker.example`. The Wi-Fi listener
//! therefore only answers when `Host` is one of this computer's addresses, `localhost`, the computer name (also as
//! `<name>.local`) or a name the user added to `allowedHosts`.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Source of the computer's own addresses; replaced in tests.
pub type AddressSource = Arc<dyn Fn() -> Vec<IpAddr> + Send + Sync>;

/// A refresh on an unknown Host happens at most this often.
const REFRESH_EVERY: Duration = Duration::from_secs(10);

const IGNORED_INTERFACES: [&str; 6] =
    ["vethernet", "docker", "veth", "br-", "vmware", "virtualbox"];

/// Addresses a phone could use to reach this computer: IPv4 only, no loopback, link-local, multicast or
/// unspecified. Private LAN addresses come first, then the rest (Tailscale `100.64.0.0/10`, public).
pub fn usable_hosts(all: &[IpAddr]) -> Vec<IpAddr> {
    let mut v: Vec<Ipv4Addr> = all
        .iter()
        .filter_map(|a| match a {
            IpAddr::V4(v4)
                if !(v4.is_loopback()
                    || v4.is_link_local()
                    || v4.is_multicast()
                    || v4.is_unspecified()
                    || v4.is_broadcast()) =>
            {
                Some(*v4)
            }
            _ => None,
        })
        .collect();
    v.sort_by_key(|a| (!a.is_private(), *a));
    v.dedup();
    v.into_iter().map(IpAddr::V4).collect()
}

/// The addresses of this computer's network interfaces.
pub fn interface_addresses() -> Vec<IpAddr> {
    let nets = sysinfo::Networks::new_with_refreshed_list();
    let mut out = Vec::new();
    for (name, data) in &nets {
        let lower = name.to_ascii_lowercase();
        if IGNORED_INTERFACES.iter().any(|p| lower.starts_with(p)) {
            continue;
        }
        out.extend(data.ip_networks().iter().map(|n| n.addr));
    }
    out
}

/// Split a `Host` header into host and port. Accepts `name:port`, `1.2.3.4:port` and `[::1]:port`.
fn split_host(h: &str) -> Option<(&str, u16)> {
    let (host, port) = if let Some(rest) = h.strip_prefix('[') {
        let (addr, tail) = rest.split_once(']')?;
        (addr, tail.strip_prefix(':')?)
    } else {
        h.rsplit_once(':')?
    };
    if host.is_empty() {
        return None;
    }
    Some((host, port.parse().ok()?))
}

/// True for a name that may be put in `allowedHosts`: letters, digits, dots and dashes.
pub fn valid_host_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

struct Inner {
    ips: HashSet<IpAddr>,
    names: HashSet<String>,
    refreshed: Instant,
}

pub struct HostGuard {
    port: AtomicU16,
    source: AddressSource,
    inner: Mutex<Inner>,
}

impl HostGuard {
    pub fn new(source: AddressSource, port: u16, names: &[String]) -> Self {
        let mut set: HashSet<String> = ["localhost".to_owned()].into();
        if let Some(n) = std::env::var("COMPUTERNAME")
            .ok()
            .or_else(|| std::env::var("HOSTNAME").ok())
            .filter(|n| valid_host_name(n))
        {
            let n = n.to_ascii_lowercase();
            set.insert(format!("{n}.local"));
            set.insert(n);
        }
        set.extend(names.iter().map(|n| n.to_ascii_lowercase()));
        let ips = source().into_iter().collect();
        Self {
            port: AtomicU16::new(port),
            source,
            inner: Mutex::new(Inner {
                ips,
                names: set,
                refreshed: Instant::now(),
            }),
        }
    }

    pub fn set_port(&self, port: u16) {
        self.port.store(port, Ordering::Relaxed);
    }

    pub fn port(&self) -> u16 {
        self.port.load(Ordering::Relaxed)
    }

    pub fn set_extra_names(&self, names: &[String]) {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        g.names.extend(names.iter().map(|n| n.to_ascii_lowercase()));
    }

    /// Re-read the interface addresses now (an address changed, or pairing starts).
    pub fn refresh(&self) {
        let ips: HashSet<IpAddr> = (self.source)().into_iter().collect();
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        g.ips = ips;
        g.refreshed = Instant::now();
    }

    /// Is `host_header` (`name:port`) one of ours?
    pub fn allows(&self, host_header: &str) -> bool {
        let Some((host, port)) = split_host(host_header) else {
            return false;
        };
        if port != self.port() {
            return false;
        }
        let host = host.to_ascii_lowercase();
        if let Ok(ip) = host.parse::<IpAddr>() {
            return self.knows_ip(ip);
        }
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .names
            .contains(&host)
    }

    fn knows_ip(&self, ip: IpAddr) -> bool {
        {
            let g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            if ip.is_loopback() || g.ips.contains(&ip) {
                return true;
            }
            if g.refreshed.elapsed() < REFRESH_EVERY {
                return false;
            }
        }
        // An address we have not seen: the network may have changed. Bounded to one refresh per interval.
        self.refresh();
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .ips
            .contains(&ip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ips(list: &[&str]) -> Vec<IpAddr> {
        list.iter().map(|s| s.parse().unwrap()).collect()
    }

    #[test]
    fn usable_hosts_filters_and_orders() {
        let all = ips(&[
            "127.0.0.1",
            "169.254.3.4",
            "100.101.102.103",
            "192.168.1.5",
            "::1",
            "fe80::1",
            "10.0.0.2",
            "0.0.0.0",
            "192.168.1.5",
        ]);
        let got: Vec<String> = usable_hosts(&all).iter().map(ToString::to_string).collect();
        assert_eq!(got, ["10.0.0.2", "192.168.1.5", "100.101.102.103"]);
    }

    #[test]
    fn host_header_parsing() {
        assert_eq!(split_host("1.2.3.4:47601"), Some(("1.2.3.4", 47601)));
        assert_eq!(split_host("[::1]:9"), Some(("::1", 9)));
        assert_eq!(split_host("pc.local:1"), Some(("pc.local", 1)));
        assert_eq!(split_host("pc.local"), None);
        assert_eq!(split_host(":80"), None);
        assert_eq!(split_host("a:notaport"), None);
    }

    #[test]
    fn guard_accepts_own_addresses_and_names_only() {
        let src: AddressSource = Arc::new(|| ips(&["192.168.1.5"]));
        let g = HostGuard::new(src, 47601, &["Deck.Example".to_owned()]);
        assert!(g.allows("192.168.1.5:47601"));
        assert!(g.allows("localhost:47601"));
        assert!(g.allows("LOCALHOST:47601"));
        assert!(g.allows("deck.example:47601"));
        assert!(!g.allows("192.168.1.5:47600"), "wrong port");
        assert!(!g.allows("192.168.1.5"), "no port");
        assert!(!g.allows("evil.example:47601"));
        assert!(!g.allows("192.168.1.99:47601"));
        g.set_port(5);
        assert!(g.allows("192.168.1.5:5"));
    }

    #[test]
    fn unknown_address_triggers_a_refresh_at_most_once_per_interval() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let c = calls.clone();
        let src: AddressSource = Arc::new(move || {
            c.fetch_add(1, Ordering::Relaxed);
            ips(&["192.168.1.5"])
        });
        let g = HostGuard::new(src, 1, &[]);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        for _ in 0..5 {
            assert!(!g.allows("192.168.1.99:1"));
        }
        assert_eq!(calls.load(Ordering::Relaxed), 1, "within the interval");
    }
}

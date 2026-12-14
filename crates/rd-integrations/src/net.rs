//! Host policy (allow-list and SSRF guard) and a size-capped HTTP helper (BLUEPRINT 7.6).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use reqwest::{Method, Url};

use crate::IntegrationError;

pub const DEFAULT_MAX_BODY: usize = 4 * 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: u8 = 3;

/// Which hosts an integration may contact.
///
/// * `allowed_hosts` empty: any public host. Non-empty: only these names (exact or subdomain).
/// * `allow_private`: the integration is explicitly local (Home Assistant, a LAN broker, OBS).
///   Loopback, private and link-local addresses are blocked unless this is set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostPolicy {
    pub allow_private: bool,
    pub allowed_hosts: Vec<String>,
}

impl HostPolicy {
    /// Public internet only (feeds, calendars).
    #[must_use]
    pub fn public() -> Self {
        Self::default()
    }

    /// Local network integration (Home Assistant, MQTT broker, OBS).
    #[must_use]
    pub fn local() -> Self {
        Self {
            allow_private: true,
            allowed_hosts: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_allowed(mut self, hosts: impl IntoIterator<Item = String>) -> Self {
        self.allowed_hosts = hosts.into_iter().map(|h| h.to_ascii_lowercase()).collect();
        self
    }

    fn name_allowed(&self, host: &str) -> bool {
        if self.allowed_hosts.is_empty() {
            return true;
        }
        let host = host.to_ascii_lowercase();
        self.allowed_hosts
            .iter()
            .any(|a| host == *a || host.ends_with(&format!(".{a}")))
    }

    /// Check a host name or literal IP without resolving it.
    pub fn check_host_literal(&self, host: &str) -> Result<Option<IpAddr>, IntegrationError> {
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        if !self.name_allowed(bare) {
            return Err(IntegrationError::HostNotAllowed(bare.to_owned()));
        }
        if let Ok(ip) = bare.parse::<IpAddr>() {
            if !self.allow_private && is_non_public(ip) {
                return Err(IntegrationError::HostNotAllowed(bare.to_owned()));
            }
            return Ok(Some(ip));
        }
        if !self.allow_private && is_local_name(bare) {
            return Err(IntegrationError::HostNotAllowed(bare.to_owned()));
        }
        Ok(None)
    }

    /// Check a host and resolve it. Every resolved address must pass (DNS rebinding guard).
    pub async fn resolve(
        &self,
        host: &str,
        port: u16,
    ) -> Result<Vec<SocketAddr>, IntegrationError> {
        if let Some(ip) = self.check_host_literal(host)? {
            return Ok(vec![SocketAddr::new(ip, port)]);
        }
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((bare, port))
            .await
            .map_err(|e| IntegrationError::Network(format!("resolve {bare}: {e}")))?
            .collect();
        if addrs.is_empty() {
            return Err(IntegrationError::Network(format!(
                "resolve {bare}: no address"
            )));
        }
        if !self.allow_private && addrs.iter().any(|a| is_non_public(a.ip())) {
            return Err(IntegrationError::HostNotAllowed(bare.to_owned()));
        }
        Ok(addrs)
    }

    /// Parse and check a URL (scheme, host, resolved addresses).
    pub async fn check_url(&self, url: &str) -> Result<(Url, Vec<SocketAddr>), IntegrationError> {
        let parsed =
            Url::parse(url).map_err(|e| IntegrationError::Config(format!("bad url: {e}")))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(IntegrationError::Config(
                "only http and https urls are allowed".into(),
            ));
        }
        let host = parsed
            .host_str()
            .ok_or_else(|| IntegrationError::Config("url has no host".into()))?
            .to_owned();
        let port = parsed.port_or_known_default().unwrap_or(443);
        let addrs = self.resolve(&host, port).await?;
        Ok((parsed, addrs))
    }
}

fn is_local_name(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == "localhost"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".internal")
        || !h.contains('.')
}

/// Loopback, private, link-local, unspecified, multicast, CGNAT, unique-local, and IPv4-mapped forms of those.
#[must_use]
pub fn is_non_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => non_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return non_public_v4(v4);
            }
            non_public_v6(v6)
        }
    }
}

fn non_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || (o[0] == 100 && (64..128).contains(&o[1]))
        || o[0] == 0
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
}

fn non_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00
        || (s[0] & 0xffc0) == 0xfe80
}

/// One HTTP request. `bearer` is sent as `Authorization: Bearer` and never logged.
#[derive(Debug, Clone)]
pub struct HttpRequest<'a> {
    pub method: Method,
    pub url: &'a str,
    pub bearer: Option<&'a str>,
    pub json: Option<&'a serde_json::Value>,
    pub max_body: usize,
    /// Follow up to this many redirects (each re-checked against the policy). 0 for pinned hosts.
    pub redirects: u8,
}

impl<'a> HttpRequest<'a> {
    #[must_use]
    pub fn get(url: &'a str) -> Self {
        Self {
            method: Method::GET,
            url,
            bearer: None,
            json: None,
            max_body: DEFAULT_MAX_BODY,
            redirects: MAX_REDIRECTS,
        }
    }
}

#[derive(Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub retry_after: Option<Duration>,
}

/// Send a request under a host policy. The connection is pinned to the addresses that passed the check.
pub async fn send(
    policy: &HostPolicy,
    req: &HttpRequest<'_>,
) -> Result<HttpResponse, IntegrationError> {
    let mut url = req.url.to_owned();
    let mut left = req.redirects;
    let first_host = Url::parse(req.url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned));
    loop {
        let (parsed, addrs) = policy.check_url(&url).await?;
        let mut builder = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TOTAL_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("RustyDeck");
        if let Some(host) = parsed.host_str() {
            if host.parse::<IpAddr>().is_err() && !host.starts_with('[') {
                builder = builder.resolve_to_addrs(host, &addrs);
            }
        }
        let client = builder.build()?;
        let mut rb = client.request(req.method.clone(), parsed.clone());
        if let (Some(t), true) = (
            req.bearer,
            parsed.host_str().map(str::to_owned) == first_host,
        ) {
            rb = rb.bearer_auth(t);
        }
        if let Some(j) = req.json {
            rb = rb.json(j);
        }
        let mut resp = rb.send().await?;
        let status = resp.status();
        if status.is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            if left == 0 {
                return Err(IntegrationError::Protocol("redirect not followed".into()));
            }
            let loc =
                loc.ok_or_else(|| IntegrationError::Protocol("redirect without location".into()))?;
            let next = parsed
                .join(&loc)
                .map_err(|e| IntegrationError::Protocol(format!("bad redirect: {e}")))?;
            // The bearer token is only sent while the host is the original one (see above).
            url = next.to_string();
            left -= 1;
            continue;
        }
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs);
        let mut body = Vec::new();
        while let Some(chunk) = resp.chunk().await? {
            if body.len() + chunk.len() > req.max_body {
                return Err(IntegrationError::TooLarge(req.max_body));
            }
            body.extend_from_slice(&chunk);
        }
        return Ok(HttpResponse {
            status: status.as_u16(),
            body,
            retry_after,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_ranges_by_default() {
        let p = HostPolicy::public();
        for h in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.0.5",
            "172.16.0.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "[::1]",
            "localhost",
            "printer.local",
            "intranet",
        ] {
            assert!(p.check_host_literal(h).is_err(), "{h} must be blocked");
        }
        for h in ["8.8.8.8", "1.1.1.1", "2606:4700::1111", "example.com"] {
            assert!(p.check_host_literal(h).is_ok(), "{h} must pass");
        }
    }

    #[test]
    fn local_policy_allows_private() {
        let p = HostPolicy::local();
        assert!(p.check_host_literal("192.168.1.10").is_ok());
        assert!(p.check_host_literal("homeassistant.local").is_ok());
    }

    #[test]
    fn allow_list_matches_exact_and_subdomain() {
        let p = HostPolicy::public().with_allowed(["example.com".to_owned()]);
        assert!(p.check_host_literal("example.com").is_ok());
        assert!(p.check_host_literal("feeds.Example.com").is_ok());
        assert!(p.check_host_literal("badexample.com").is_err());
        assert!(p.check_host_literal("8.8.8.8").is_err());
    }

    #[tokio::test]
    async fn rejects_bad_schemes_and_private_urls() {
        let p = HostPolicy::public();
        assert!(p.check_url("file:///etc/passwd").await.is_err());
        assert!(p.check_url("http://127.0.0.1:8080/x").await.is_err());
        assert!(p.check_url("http://[::ffff:192.168.1.1]/x").await.is_err());
        assert!(p.check_url("nonsense").await.is_err());
    }
}

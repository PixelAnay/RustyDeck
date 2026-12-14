//! Declarative provider (BLUEPRINT 16.1): the agent polls a JSON API from a manifest, maps fields, publishes.
//! HTTP goes through [`HttpClient`] (timeouts, body cap, no redirects). Hosts must be in `permissions.network`.
//! Secrets are filled in here and never leave the agent.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::error::PluginError;
use crate::jsonpath;
use crate::manifest::{ActionDef, Manifest, TopicDef};

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub const MAX_BODY: usize = 4 * 1024 * 1024;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub retry_after: Option<Duration>,
}

/// The shared HTTP client. Errors must not contain the URL (it may carry a secret).
pub trait HttpClient: Send + Sync + 'static {
    fn send(&self, req: HttpRequest) -> BoxFut<'_, Result<HttpResponse, PluginError>>;
}

/// `ureq` over rustls: 10 s connect, 30 s total, no redirects, 4 MB body cap.
#[derive(Debug, Default)]
pub struct UreqClient;

impl HttpClient for UreqClient {
    fn send(&self, req: HttpRequest) -> BoxFut<'_, Result<HttpResponse, PluginError>> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || blocking_send(&req))
                .await
                .map_err(|e| PluginError::failed(format!("http task: {e}")))?
        })
    }
}

fn blocking_send(req: &HttpRequest) -> Result<HttpResponse, PluginError> {
    use std::io::Read;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout(TOTAL_TIMEOUT)
        .redirects(0)
        .build();
    let mut r = agent.request(&req.method, &req.url);
    for (k, v) in &req.headers {
        r = r.set(k, v);
    }
    let res = match &req.body {
        Some(b) => r.send_string(b),
        None => r.call(),
    };
    let res = match res {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(t)) => {
            // Only the kind: the message may contain the URL.
            return Err(PluginError::failed(format!(
                "network error ({:?})",
                t.kind()
            )));
        }
    };
    let status = res.status();
    let retry_after = res
        .header("Retry-After")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    let mut body = Vec::new();
    res.into_reader()
        .take(MAX_BODY as u64 + 1)
        .read_to_end(&mut body)
        .map_err(|e| PluginError::failed(format!("reading the response: {e}")))?;
    if body.len() > MAX_BODY {
        return Err(PluginError::failed("the response is larger than 4 MB"));
    }
    Ok(HttpResponse {
        status,
        body,
        retry_after,
    })
}

/// `host[:port]` of an http(s) URL, without userinfo. `None` when it is not an http(s) URL.
pub fn url_authority(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let auth = &rest[..end];
    if auth.is_empty() || auth.contains('@') {
        return None;
    }
    Some(auth.to_ascii_lowercase())
}

fn split_port(auth: &str) -> (&str, Option<&str>) {
    match auth.rsplit_once(':') {
        Some((h, p)) if p.bytes().all(|c| c.is_ascii_digit()) => (h, Some(p)),
        _ => (auth, None),
    }
}

pub fn is_loopback(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "[::1]") || host.starts_with("127.")
}

/// Allow-list check. An entry without a port allows any port of that host; `*.example.com` allows sub-domains.
pub fn host_allowed(allow: &[String], authority: &str) -> bool {
    let auth = authority.to_ascii_lowercase();
    let (host, port) = split_port(&auth);
    allow.iter().any(|entry| {
        let entry = entry.to_ascii_lowercase();
        let (eh, ep) = split_port(&entry);
        let host_ok = match eh.strip_prefix("*.") {
            Some(suffix) => {
                host.len() > suffix.len()
                    && host.ends_with(suffix)
                    && host[..host.len() - suffix.len()].ends_with('.')
            }
            None => eh == host,
        };
        host_ok && ep.is_none_or(|p| Some(p) == port)
    })
}

/// Percent-encode everything except unreserved characters.
fn encode(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Values a template can use.
#[derive(Default, Clone)]
pub struct Vars {
    pub settings: BTreeMap<String, String>,
    pub secrets: BTreeMap<String, String>,
}

impl std::fmt::Debug for Vars {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vars")
            .field("settings", &self.settings.keys().collect::<Vec<_>>())
            .field("secrets", &"***")
            .finish()
    }
}

/// Replace `{setting.x}` and `{secret.x}`. In a URL, values are percent-encoded. Unknown names are an error.
pub fn render(template: &str, vars: &Vars, url_mode: bool) -> Result<String, PluginError> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let j = tail
            .find('}')
            .ok_or_else(|| PluginError::invalid("a placeholder is not closed"))?;
        let name = &tail[..j];
        let value = if let Some(k) = name.strip_prefix("setting.") {
            vars.settings.get(k)
        } else if let Some(k) = name.strip_prefix("secret.") {
            vars.secrets.get(k)
        } else {
            None
        }
        .ok_or_else(|| PluginError::failed(format!("`{name}` is not set")))?;
        if url_mode {
            out.push_str(&encode(value));
        } else {
            out.push_str(value);
        }
        rest = &tail[j + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Runs a plugin's declarative topics and actions.
pub struct Declarative<'a> {
    pub manifest: &'a Manifest,
    pub client: &'a dyn HttpClient,
}

impl Declarative<'_> {
    fn build(
        &self,
        method: Option<&str>,
        url_t: &str,
        headers: &BTreeMap<String, String>,
        body_t: Option<&str>,
        vars: &Vars,
    ) -> Result<HttpRequest, PluginError> {
        let url = render(url_t, vars, true)?;
        let auth = url_authority(&url)
            .ok_or_else(|| PluginError::failed("the url is not valid after filling in settings"))?;
        if !host_allowed(&self.manifest.permissions.network, &auth) {
            return Err(PluginError::Denied(format!(
                "`{auth}` is not in permissions.network"
            )));
        }
        let (host, _) = split_port(&auth);
        if url.starts_with("http://") && !is_loopback(host) {
            return Err(PluginError::Denied(
                "plain http is only allowed for this computer".into(),
            ));
        }
        let mut hs = Vec::new();
        for (k, v) in headers {
            hs.push((k.clone(), render(v, vars, false)?));
        }
        let body = body_t.map(|b| render(b, vars, false)).transpose()?;
        Ok(HttpRequest {
            method: method.unwrap_or("GET").to_string(),
            url,
            headers: hs,
            body,
        })
    }

    /// Fetch and map one topic.
    pub async fn poll(&self, topic: &TopicDef, vars: &Vars) -> Result<Value, PluginError> {
        let url = topic.url.as_deref().unwrap_or_default();
        let req = self.build(topic.method.as_deref(), url, &topic.headers, None, vars)?;
        let res = self.client.send(req).await?;
        if !(200..300).contains(&res.status) {
            return Err(PluginError::failed(format!(
                "the server answered {}",
                res.status
            )));
        }
        let json: Value = serde_json::from_slice(&res.body)
            .map_err(|_| PluginError::failed("the response is not JSON"))?;
        map_value(&json, &topic.map)
    }

    pub async fn act(&self, action: &ActionDef, vars: &Vars) -> Result<(), PluginError> {
        let url = action.url.as_deref().unwrap_or_default();
        let req = self.build(
            action.method.as_deref(),
            url,
            &BTreeMap::new(),
            action.body.as_deref(),
            vars,
        )?;
        let res = self.client.send(req).await?;
        if (200..300).contains(&res.status) {
            Ok(())
        } else {
            Err(PluginError::failed(format!(
                "the server answered {}",
                res.status
            )))
        }
    }
}

/// Apply a field -> path map. Fields whose path finds nothing are `null` (unknown), never `0`.
pub fn map_value(json: &Value, map: &BTreeMap<String, String>) -> Result<Value, PluginError> {
    let mut out = Map::new();
    for (field, path) in map {
        let segs = jsonpath::parse(path).map_err(PluginError::invalid)?;
        out.insert(
            field.clone(),
            jsonpath::eval(json, &segs).unwrap_or(Value::Null),
        );
    }
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;
    use serde_json::json;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<HttpRequest>>,
        status: u16,
        body: String,
    }

    impl HttpClient for Fake {
        fn send(&self, req: HttpRequest) -> BoxFut<'_, Result<HttpResponse, PluginError>> {
            self.seen.lock().unwrap().push(req);
            let r = HttpResponse {
                status: self.status,
                body: self.body.clone().into_bytes(),
                retry_after: None,
            };
            Box::pin(async move { Ok(r) })
        }
    }

    fn manifest() -> Manifest {
        let t = r#"
id = "demo"
name = "Demo"
version = "1.0.0"
api = 1
[provider]
kind = "declarative"
[[provider.topics]]
id = "weather"
url = "https://api.example.com/v1/now?key={secret.key}&city={setting.city}"
every = 60
[provider.topics.headers]
Authorization = "Bearer {secret.key}"
[provider.topics.map]
temp = "$.main.temp"
wind = "$.wind.speed"
[permissions]
network = ["api.example.com"]
"#;
        Manifest::parse(t).unwrap()
    }

    fn vars() -> Vars {
        let mut v = Vars::default();
        v.secrets.insert("key".into(), "s3 cret&".into());
        v.settings.insert("city".into(), "Zürich".into());
        v
    }

    #[tokio::test]
    async fn polls_maps_and_injects_secret() {
        let m = manifest();
        let c = Fake {
            seen: Mutex::default(),
            status: 200,
            body: r#"{"main":{"temp":21.5}}"#.into(),
        };
        let d = Declarative {
            manifest: &m,
            client: &c,
        };
        let topic = &m.provider.as_ref().unwrap().topics[0];
        let v = d.poll(topic, &vars()).await.unwrap();
        assert_eq!(v, json!({"temp": 21.5, "wind": null}));
        let seen = c.seen.lock().unwrap();
        assert_eq!(
            seen[0].url,
            "https://api.example.com/v1/now?key=s3%20cret%26&city=Z%C3%BCrich"
        );
        assert_eq!(seen[0].headers[0].1, "Bearer s3 cret&");
    }

    #[tokio::test]
    async fn non_2xx_and_missing_secret_fail_without_leaking() {
        let m = manifest();
        let c = Fake {
            seen: Mutex::default(),
            status: 503,
            body: String::new(),
        };
        let d = Declarative {
            manifest: &m,
            client: &c,
        };
        let topic = &m.provider.as_ref().unwrap().topics[0];
        let e = d.poll(topic, &vars()).await.unwrap_err().to_string();
        assert!(e.contains("503") && !e.contains("cret"));
        let e = d
            .poll(topic, &Vars::default())
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("secret.key"));
    }

    #[test]
    fn allow_list_rules() {
        let a = |s: &str| vec![s.to_string()];
        assert!(host_allowed(&a("api.example.com"), "api.example.com:8443"));
        assert!(!host_allowed(
            &a("api.example.com:443"),
            "api.example.com:8443"
        ));
        assert!(host_allowed(&a("*.example.com"), "x.example.com"));
        assert!(!host_allowed(&a("*.example.com"), "example.com"));
        assert!(!host_allowed(&a("*.example.com"), "evilexample.com"));
        assert_eq!(url_authority("https://user@evil.com/"), None);
        assert_eq!(url_authority("ftp://x"), None);
    }

    #[tokio::test]
    async fn setting_cannot_redirect_the_host() {
        let t = manifest().permissions.network.clone();
        assert_eq!(t, vec!["api.example.com".to_string()]);
        // A setting inside the path is percent-encoded, so `@` or `/` cannot change the authority.
        let mut v = vars();
        v.settings.insert("city".into(), "@evil.com/".into());
        let m = manifest();
        let c = Fake {
            seen: Mutex::default(),
            status: 200,
            body: "{}".into(),
        };
        let d = Declarative {
            manifest: &m,
            client: &c,
        };
        d.poll(&m.provider.as_ref().unwrap().topics[0], &v)
            .await
            .unwrap();
        assert!(c.seen.lock().unwrap()[0]
            .url
            .starts_with("https://api.example.com/"));
    }
}

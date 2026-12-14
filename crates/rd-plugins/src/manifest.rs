//! `plugin.toml` (BLUEPRINT 16.2): parsing and validation.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::PluginError;

/// The only plugin API version this agent speaks.
pub const API_VERSION: u32 = 1;
pub const MANIFEST_FILE: &str = "plugin.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Declarative,
    Command,
    Process,
}

impl Kind {
    /// Command and process providers run code with the user's rights.
    pub fn runs_code(self) -> bool {
        matches!(self, Self::Command | Self::Process)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    #[default]
    Safe,
    Confirm,
    Dangerous,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub provider: Option<Provider>,
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub widgets: Vec<WidgetEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provider {
    pub kind: Kind,
    /// Process and command providers: program inside the plugin folder (or next to the agent for first-party ones).
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub topics: Vec<TopicDef>,
    #[serde(default)]
    pub actions: Vec<ActionDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TopicDef {
    pub id: String,
    #[serde(default)]
    pub schema: Option<String>,
    /// Declarative: URL template. Command: unused.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// Declarative and command: poll interval in seconds (minimum 5).
    #[serde(default)]
    pub every: Option<u64>,
    /// Declarative: output field -> JSON path (`$.a.b[0]`) into the response.
    #[serde(default)]
    pub map: BTreeMap<String, String>,
    /// Command: arguments for this topic (replaces `provider.args`).
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ActionDef {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub risk: Risk,
    #[serde(default)]
    pub args: Option<String>,
    /// Declarative: the HTTP call this action makes.
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Setting {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub default: Option<toml::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Permissions {
    /// `host` or `host:port`. Enforced for declarative providers, shown for the others.
    #[serde(default)]
    pub network: Vec<String>,
    #[serde(default)]
    pub reads: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetEntry {
    #[serde(rename = "type")]
    pub kind: String,
    pub manifest: String,
    pub entry: String,
}

pub const SETTING_KINDS: &[&str] = &["text", "number", "bool", "secret", "choice"];
pub const MIN_POLL_SECS: u64 = 5;

fn bad(msg: impl Into<String>) -> PluginError {
    PluginError::Invalid(msg.into())
}

/// Ids are lowercase words joined by `-` (they become part of topic names).
pub fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    (2..=40).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && !id.ends_with('-')
        && !id.contains("--")
}

/// Topic and action ids: letters, digits, `-`, `_`, `.` and `:`-free.
pub fn valid_local_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.')
}

/// A relative path that stays inside the plugin folder.
pub fn safe_relative(p: &str) -> bool {
    if p.is_empty() || p.contains('\\') || p.starts_with('/') || p.contains(':') {
        return false;
    }
    p.split('/').all(|part| !part.is_empty() && part != "..")
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, PluginError> {
        let m: Manifest = toml::from_str(text).map_err(|e| bad(format!("plugin.toml: {e}")))?;
        m.validate()?;
        Ok(m)
    }

    pub fn kind(&self) -> Option<Kind> {
        self.provider.as_ref().map(|p| p.kind)
    }

    pub fn runs_code(&self) -> bool {
        self.kind().is_some_and(Kind::runs_code)
    }

    /// Hub topic name of one of this plugin's topics.
    pub fn topic_name(&self, topic: &str) -> String {
        format!("plugin.{}.{}", self.id, topic)
    }

    /// Action id as registered in the agent: `plugin.<id>.<action>`.
    pub fn action_name(&self, action: &str) -> String {
        format!("plugin.{}.{}", self.id, action)
    }

    fn validate(&self) -> Result<(), PluginError> {
        if !valid_id(&self.id) {
            return Err(bad(
                "id must be 2 to 40 lowercase letters, digits or `-`, starting with a letter",
            ));
        }
        if self.name.trim().is_empty() || self.name.len() > 80 {
            return Err(bad("name is required (80 characters at most)"));
        }
        if !valid_version(&self.version) {
            return Err(bad("version must look like 1.2.3"));
        }
        if self.api != API_VERSION {
            return Err(bad(format!(
                "api {} is not supported (this agent speaks api {API_VERSION})",
                self.api
            )));
        }
        if self.description.len() > 500 {
            return Err(bad("description is longer than 500 characters"));
        }
        let mut keys = BTreeSet::new();
        for s in &self.settings {
            if !valid_local_id(&s.key) {
                return Err(bad(format!("setting key `{}` is not valid", s.key)));
            }
            if !SETTING_KINDS.contains(&s.kind.as_str()) {
                return Err(bad(format!(
                    "setting `{}` has unknown type `{}`",
                    s.key, s.kind
                )));
            }
            if s.kind == "secret" && s.default.is_some() {
                return Err(bad(format!(
                    "secret setting `{}` cannot have a default",
                    s.key
                )));
            }
            if !keys.insert(&s.key) {
                return Err(bad(format!("setting `{}` is listed twice", s.key)));
            }
        }
        for n in &self.permissions.network {
            if !valid_network_entry(n) {
                return Err(bad(format!(
                    "permissions.network entry `{n}` must be host or host:port"
                )));
            }
        }
        for r in &self.permissions.reads {
            if r.is_empty()
                || r.starts_with("plugin.") && !r.starts_with(&format!("plugin.{}.", self.id))
            {
                return Err(bad(format!("permissions.reads entry `{r}` is not valid")));
            }
        }
        for w in &self.widgets {
            if !safe_relative(&w.manifest) || !safe_relative(&w.entry) {
                return Err(bad("widget paths must stay inside the plugin folder"));
            }
        }
        if let Some(p) = &self.provider {
            self.validate_provider(p)?;
        }
        Ok(())
    }

    fn validate_provider(&self, p: &Provider) -> Result<(), PluginError> {
        match p.kind {
            Kind::Process | Kind::Command => {
                let c = p
                    .command
                    .as_deref()
                    .ok_or_else(|| bad("provider.command is required"))?;
                if !safe_relative(c) {
                    return Err(bad(
                        "provider.command must be a file name inside the plugin folder",
                    ));
                }
            }
            Kind::Declarative => {
                if p.command.is_some() {
                    return Err(bad("a declarative provider has no command"));
                }
            }
        }
        let mut seen = BTreeSet::new();
        for t in &p.topics {
            if !valid_local_id(&t.id) || !seen.insert(&t.id) {
                return Err(bad(format!("topic id `{}` is not valid or repeated", t.id)));
            }
            if let Some(s) = &t.schema {
                if !safe_relative(s) {
                    return Err(bad("schema paths must stay inside the plugin folder"));
                }
            }
            if let Some(e) = t.every {
                if e < MIN_POLL_SECS {
                    return Err(bad(format!(
                        "topic `{}`: every must be at least {MIN_POLL_SECS} seconds",
                        t.id
                    )));
                }
            }
            if p.kind == Kind::Declarative {
                let url = t
                    .url
                    .as_deref()
                    .ok_or_else(|| bad(format!("topic `{}` needs a url", t.id)))?;
                self.check_declared_url(url)?;
                if t.map.is_empty() {
                    return Err(bad(format!("topic `{}` needs a map", t.id)));
                }
                for path in t.map.values() {
                    crate::jsonpath::parse(path)
                        .map_err(|e| bad(format!("topic `{}` map: {e}", t.id)))?;
                }
                check_method(t.method.as_deref())?;
            }
            if p.kind == Kind::Command && t.every.is_none() {
                return Err(bad(format!("command topic `{}` needs `every`", t.id)));
            }
        }
        let mut seen = BTreeSet::new();
        for a in &p.actions {
            if !valid_local_id(&a.id) || !seen.insert(&a.id) {
                return Err(bad(format!(
                    "action id `{}` is not valid or repeated",
                    a.id
                )));
            }
            if p.kind == Kind::Declarative {
                let url = a
                    .url
                    .as_deref()
                    .ok_or_else(|| bad(format!("action `{}` needs a url", a.id)))?;
                self.check_declared_url(url)?;
                check_method(a.method.as_deref())?;
            }
        }
        if p.kind == Kind::Declarative
            && !p.actions.is_empty()
            && self.permissions.network.is_empty()
        {
            return Err(bad("declarative providers must list permissions.network"));
        }
        Ok(())
    }

    /// The host part of a declared URL (before templating) must be in `permissions.network`.
    fn check_declared_url(&self, url: &str) -> Result<(), PluginError> {
        let host = crate::declarative::url_authority(url)
            .ok_or_else(|| bad(format!("url `{url}` is not valid")))?;
        if host.contains('{') {
            return Err(bad("the host part of a url cannot use placeholders"));
        }
        if !crate::declarative::host_allowed(&self.permissions.network, &host) {
            return Err(bad(format!(
                "url host `{host}` is not listed in permissions.network"
            )));
        }
        Ok(())
    }
}

fn check_method(m: Option<&str>) -> Result<(), PluginError> {
    match m.unwrap_or("GET") {
        "GET" | "POST" | "PUT" | "DELETE" | "PATCH" => Ok(()),
        other => Err(bad(format!("method `{other}` is not supported"))),
    }
}

fn valid_version(v: &str) -> bool {
    let core = v.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
}

fn valid_network_entry(n: &str) -> bool {
    let (host, port) = match n.rsplit_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (n, None),
    };
    !host.is_empty()
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-' || c == b'*')
        && port.is_none_or(|p| p.parse::<u16>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const GOOD: &str = r#"
id = "demo"
name = "Demo"
version = "1.0.0"
api = 1
[provider]
kind = "declarative"
[[provider.topics]]
id = "weather"
url = "https://api.example.com/v1/now?key={secret.key}"
every = 60
[provider.topics.map]
temp = "$.main.temp"
[permissions]
network = ["api.example.com"]
[[settings]]
key = "key"
type = "secret"
label = "Key"
"#;

    #[test]
    fn good_manifest_parses() {
        let m = Manifest::parse(GOOD).unwrap();
        assert_eq!(m.topic_name("weather"), "plugin.demo.weather");
        assert!(!m.runs_code());
    }

    #[test]
    fn rejects_bad_ids_versions_and_api() {
        for (from, to) in [
            ("id = \"demo\"", "id = \"Demo!\""),
            ("version = \"1.0.0\"", "version = \"one\""),
            ("api = 1", "api = 2"),
            ("every = 60", "every = 1"),
        ] {
            let t = GOOD.replace(from, to);
            assert!(Manifest::parse(&t).is_err(), "{to}");
        }
    }

    #[test]
    fn url_host_must_be_allowed() {
        let t = GOOD.replace(
            "network = [\"api.example.com\"]",
            "network = [\"other.example.com\"]",
        );
        assert!(Manifest::parse(&t).is_err());
    }

    #[test]
    fn process_command_must_stay_inside_folder() {
        let t = "id=\"p1\"\nname=\"P\"\nversion=\"1.0.0\"\napi=1\n[provider]\nkind=\"process\"\ncommand=\"../evil\"\n";
        assert!(Manifest::parse(t).is_err());
        assert!(Manifest::parse(&t.replace("../evil", "bin/run")).is_ok());
    }

    #[test]
    fn secret_setting_cannot_have_default() {
        let t = GOOD.replace("label = \"Key\"", "label = \"Key\"\ndefault = \"x\"");
        assert!(Manifest::parse(&t).is_err());
    }
}

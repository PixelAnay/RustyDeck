//! Config sections behind `/api/config/<section>` (BLUEPRINT 11, 14.1).
//!
//! The wire format is JSON, the files are TOML. A save merges the JSON into the existing TOML document, so comments
//! and formatting of untouched values survive (arrays of tables are merged by position). Writes are compare-and-set
//! on the file revision and atomic (`rd-config`).

use std::path::Path;
use std::sync::Arc;

use rd_config::{ConfigError, ConfigStore, Migrations};
use serde::Serialize;
use serde_json::{json, Map, Number, Value};
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value as TomlValue};

use crate::actions::{self, Actions};
use crate::hub::Hub;
use crate::sources::default_layout;

/// `devices.toml` is not here on purpose: it holds token hashes and belongs to the pairing store (`/api/devices`).
const FIXED: [&str; 8] = [
    "settings",
    "actions",
    "rules",
    "integrations",
    "appearance",
    "themes",
    "weather",
    "phone",
];
const PUBLIC_SETTINGS: [&str; 6] = [
    "units",
    "clock24h",
    "language",
    "theme",
    "accent",
    "brightness",
];

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("invalid section `{0}`")]
    InvalidSection(String),
    #[error("unknown section `{0}`")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("revision conflict")]
    Conflict(Box<Versioned>),
    #[error(transparent)]
    Config(#[from] ConfigError),
}

/// Contents of a section plus the revision they came from.
#[derive(Debug, Clone, Serialize)]
pub struct Versioned {
    pub revision: String,
    pub data: Value,
    /// Set when the file on disk does not parse; `data` is then the last good copy.
    #[serde(rename = "parseError", skip_serializing_if = "Option::is_none")]
    pub parse_error: Option<String>,
}

/// A validated section name: a fixed file or `layouts/<profile>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Section {
    Fixed(&'static str),
    Layout(String),
}

impl Section {
    /// Segments are `[a-z0-9_-]+` separated by `/`; nothing else gets near the file system.
    pub fn parse(raw: &str) -> Result<Self, ApiError> {
        let bad = || ApiError::InvalidSection(raw.chars().take(64).collect());
        let parts: Vec<&str> = raw.split('/').collect();
        let clean = parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 64
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        });
        if !clean {
            return Err(bad());
        }
        match parts.as_slice() {
            [one] => FIXED
                .iter()
                .find(|f| **f == *one)
                .copied()
                .map(Self::Fixed)
                .ok_or_else(bad),
            ["layouts", profile] => Ok(Self::Layout((*profile).to_string())),
            _ => Err(bad()),
        }
    }

    pub fn file(&self) -> String {
        match self {
            Self::Fixed(n) => format!("{n}.toml"),
            Self::Layout(p) => format!("layouts/{p}.toml"),
        }
    }

    fn is_default_layout(&self) -> bool {
        matches!(self, Self::Layout(p) if p == "default")
    }
}

fn default_text(section: &Section) -> String {
    match section {
        Section::Fixed("settings") => "schema = 1\n\
            # \"metric\" or \"imperial\"\n\
            units = \"metric\"\n\
            clock24h = true\n\
            language = \"en\"\n"
            .to_string(),
        Section::Fixed("actions") => "schema = 1\n\
            # Actions the panel may run, by id. The phone sends the id only.\n\
            # risk: safe | confirm | dangerous (dangerous needs enabled = true and a hold on the panel)\n\
            \n\
            [[actions]]\n\
            id = \"media.playPause\"\n\
            label = \"Play/Pause\"\n\
            kind = \"media\"\n\
            risk = \"safe\"\n\
            \n\
            [[actions]]\n\
            id = \"media.next\"\n\
            label = \"Next\"\n\
            kind = \"media\"\n\
            risk = \"safe\"\n"
            .to_string(),
        Section::Fixed("themes") => "schema = 1\nthemes = []\n".to_string(),
        Section::Fixed(_) => "schema = 1\n".to_string(),
        Section::Layout(_) => {
            let mut v = default_layout();
            if let Some(o) = v.as_object_mut() {
                o.remove("version");
                o.insert("schema".into(), json!(1));
            }
            let mut doc = DocumentMut::new();
            if let Ok(Item::Table(t)) = json_to_item(&v) {
                *doc.as_table_mut() = t;
            }
            format!("# RustyDeck layout. Edit here or in the editor; comments are kept.\n{doc}")
        }
    }
}

/// Ranges the panel clamps to; a file outside them is a mistake worth reporting on save.
const APPEARANCE_RANGES: [(&str, f64, f64); 5] = [
    ("scale", 50.0, 200.0),
    ("radius", 0.0, 32.0),
    ("gap", 0.0, 32.0),
    ("padding", 0.0, 32.0),
    ("border", 0.0, 4.0),
];
/// Whole-number percentages of the per widget look keys.
const APPEARANCE_PERCENTS: [(&str, i64, i64); 2] = [("opacity", 20, 100), ("valueScale", 50, 200)];

/// `#rrggbb` only: a hash and six hex digits, either case.
fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// The per widget look keys: accent, background, text, opacity, align, titles, valueScale.
fn check_look(what: &str, o: &serde_json::Map<String, Value>) -> Result<(), String> {
    for key in ["accent", "text"] {
        if let Some(v) = o.get(key) {
            if !v.as_str().is_some_and(is_hex_color) {
                return Err(format!(
                    "`{what}.{key}` must be a color written as #rrggbb, for example #e0763a"
                ));
            }
        }
    }
    if let Some(v) = o.get("background") {
        if !v
            .as_str()
            .is_some_and(|s| s == "transparent" || is_hex_color(s))
        {
            return Err(format!(
                "`{what}.background` must be a color written as #rrggbb, or the word transparent"
            ));
        }
    }
    for (key, lo, hi) in APPEARANCE_PERCENTS {
        if let Some(v) = o.get(key) {
            if !v.as_i64().is_some_and(|n| n >= lo && n <= hi) {
                return Err(format!(
                    "`{what}.{key}` must be a whole number from {lo} to {hi}"
                ));
            }
        }
    }
    if let Some(v) = o.get("align") {
        if !v
            .as_str()
            .is_some_and(|s| matches!(s, "start" | "center" | "end"))
        {
            return Err(format!(
                "`{what}.align` must be one of start, center or end"
            ));
        }
    }
    if o.get("titles").is_some_and(|v| !v.is_boolean()) {
        return Err(format!("`{what}.titles` must be true or false"));
    }
    Ok(())
}
const MAX_OVERRIDES: usize = 500;
const MAX_CSS: usize = 64 * 1024;
const MAX_THEMES: usize = 50;

fn check_overrides(what: &str, v: &Value) -> Result<(), String> {
    let o = v
        .as_object()
        .ok_or_else(|| format!("`{what}` must be a table"))?;
    if let Some(font) = o.get("font") {
        if !font
            .as_str()
            .is_some_and(|f| !f.is_empty() && f.chars().count() <= 64)
        {
            return Err(format!(
                "`{what}.font` must be a font id of 1 to 64 characters"
            ));
        }
    }
    for (key, lo, hi) in APPEARANCE_RANGES {
        if let Some(n) = o.get(key) {
            let ok = n.as_f64().is_some_and(|n| n >= lo && n <= hi);
            if !ok {
                return Err(format!("`{what}.{key}` must be a number from {lo} to {hi}"));
            }
        }
    }
    if o.get("surface").is_some_and(|s| !s.is_object()) {
        return Err(format!("`{what}.surface` must be a table"));
    }
    check_look(what, o)
}

/// The `appearance` section: a profile table and per page and per widget override tables.
fn validate_appearance(data: &Value) -> Result<(), String> {
    if let Some(p) = data.get("profile") {
        check_overrides("profile", p)?;
    }
    for group in ["pages", "widgets"] {
        let Some(g) = data.get(group) else { continue };
        let g = g
            .as_object()
            .ok_or_else(|| format!("`{group}` must be a table"))?;
        if g.len() > MAX_OVERRIDES {
            return Err(format!("`{group}` has more than {MAX_OVERRIDES} entries"));
        }
        for (k, v) in g {
            check_overrides(&format!("{group}.{k}"), v)?;
        }
    }
    Ok(())
}

/// The `themes` section: a list of named themes with tokens and custom CSS.
fn validate_themes(data: &Value) -> Result<(), String> {
    let Some(list) = data.get("themes") else {
        return Ok(());
    };
    let list = list.as_array().ok_or("`themes` must be a list of tables")?;
    if list.len() > MAX_THEMES {
        return Err(format!("at most {MAX_THEMES} themes"));
    }
    let mut seen = std::collections::HashSet::new();
    for t in list {
        let name = t
            .get("name")
            .and_then(Value::as_str)
            .filter(|n| {
                (1..=32).contains(&n.len())
                    && n.as_bytes()[0].is_ascii_alphanumeric()
                    && n.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            })
            .ok_or("every theme needs a `name` of lower case letters, digits, dash or underscore (1 to 32)")?;
        if !seen.insert(name.to_owned()) {
            return Err(format!("duplicate theme `{name}`"));
        }
        if t.get("tokens").is_some_and(|x| !x.is_object()) {
            return Err(format!("`{name}.tokens` must be a table"));
        }
        if let Some(css) = t.get("css") {
            if css.as_str().is_none_or(|c| c.len() > MAX_CSS) {
                return Err(format!("`{name}.css` must be text of at most 64 KB"));
            }
        }
    }
    Ok(())
}

/// Called with the `rules` section whenever it loads or changes.
pub type RulesHook = Box<dyn Fn(&Value) + Send + Sync>;

pub struct ConfigApi {
    store: ConfigStore,
    migrations: Migrations,
    hub: Arc<Hub>,
    actions: Arc<Actions>,
    /// Receives the `rules` section when it loads or is saved (`automation::Automation::set_rules`).
    rules_hook: std::sync::OnceLock<RulesHook>,
    /// Receives the `integrations` section when it loads or is saved (`integrations::Integrations::apply`).
    integrations_hook: std::sync::OnceLock<RulesHook>,
    /// Receives the `weather` section when it loads or is saved (`weather::Weather::apply`).
    weather_hook: std::sync::OnceLock<RulesHook>,
    /// Custom fonts, listed in the `appearance` topic.
    fonts: std::sync::OnceLock<Arc<crate::fonts::Fonts>>,
}

/// Payload of the `appearance` topic (docs/topics-appearance.md): the `appearance` section, the theme list of the
/// `themes` section and the stored fonts with the route that serves each one.
pub fn appearance_payload(
    appearance: &Value,
    themes: &Value,
    fonts: &[crate::fonts::FontInfo],
) -> Value {
    json!({
        "appearance": appearance,
        "themes": themes.get("themes").filter(|t| t.is_array()).cloned().unwrap_or_else(|| json!([])),
        "fonts": fonts
            .iter()
            .map(|f| json!({"id": f.id, "family": f.family, "url": format!("/asset/font/{}", f.id)}))
            .collect::<Vec<_>>(),
    })
}

impl ConfigApi {
    /// Open the config directory, create missing default files, and publish the live topics and registry.
    pub fn open(root: &Path, hub: Arc<Hub>, actions: Arc<Actions>) -> Result<Arc<Self>, ApiError> {
        let api = Arc::new(Self {
            store: ConfigStore::new(root),
            migrations: Migrations::default(),
            hub,
            actions,
            rules_hook: std::sync::OnceLock::new(),
            integrations_hook: std::sync::OnceLock::new(),
            weather_hook: std::sync::OnceLock::new(),
            fonts: std::sync::OnceLock::new(),
        });
        let mut all: Vec<Section> = FIXED.iter().copied().map(Section::Fixed).collect();
        all.push(Section::Layout("default".into()));
        for s in all {
            let v = api.get(&s)?;
            if let Some(e) = &v.parse_error {
                tracing::warn!(section = ?s, error = %e, "config file is invalid; using the last good copy");
            }
            api.apply(&s, &v.data);
        }
        Ok(api)
    }

    /// Add the font store: its uploads and deletes now republish the `appearance` topic, which is also published
    /// now with the font list.
    pub fn set_fonts(self: &Arc<Self>, fonts: Arc<crate::fonts::Fonts>) {
        let weak = Arc::downgrade(self);
        fonts.set_on_change(Box::new(move || {
            if let Some(api) = weak.upgrade() {
                api.publish_appearance();
            }
        }));
        let _ = self.fonts.set(fonts);
        self.publish_appearance();
    }

    /// Publish the `appearance` topic from the files on disk and the font list.
    fn publish_appearance(&self) {
        let read = |name: &'static str| match self.get(&Section::Fixed(name)) {
            Ok(v) => Some(v.data),
            Err(e) => {
                tracing::warn!(section = name, error = %e, "cannot read the section for the appearance topic");
                None
            }
        };
        let (Some(appearance), Some(themes)) = (read("appearance"), read("themes")) else {
            return;
        };
        let fonts = self.fonts.get().map(|f| f.list()).unwrap_or_default();
        self.hub.publish(
            "appearance",
            appearance_payload(&appearance, &themes, &fonts),
        );
    }

    /// Register the rules consumer and feed it the current `rules` section at once.
    pub fn set_rules_hook(&self, hook: RulesHook) {
        if self.rules_hook.set(hook).is_ok() {
            match self.get(&Section::Fixed("rules")) {
                Ok(v) => {
                    if let Some(h) = self.rules_hook.get() {
                        h(&v.data);
                    }
                }
                Err(e) => tracing::warn!(error = %e, "cannot read the rules file"),
            }
        }
    }

    /// Register the weather consumer and feed it the current `weather` section at once.
    pub fn set_weather_hook(&self, hook: RulesHook) {
        if self.weather_hook.set(hook).is_ok() {
            match self.get(&Section::Fixed("weather")) {
                Ok(v) => {
                    if let Some(h) = self.weather_hook.get() {
                        h(&v.data);
                    }
                }
                Err(e) => tracing::warn!(error = %e, "cannot read the weather section"),
            }
        }
    }

    /// Register the integrations consumer and feed it the current `integrations` section at once.
    pub fn set_integrations_hook(&self, hook: RulesHook) {
        if self.integrations_hook.set(hook).is_ok() {
            match self.get(&Section::Fixed("integrations")) {
                Ok(v) => {
                    if let Some(h) = self.integrations_hook.get() {
                        h(&v.data);
                    }
                }
                Err(e) => tracing::warn!(error = %e, "cannot read the integrations file"),
            }
        }
    }

    fn load(&self, section: &Section) -> Result<Versioned, ApiError> {
        let name = section.file();
        let loaded = match section {
            Section::Layout(_) if !section.is_default_layout() => {
                match self.store.load(&name, &self.migrations) {
                    Ok(l) => l,
                    Err(ConfigError::Io { source, .. })
                        if source.kind() == std::io::ErrorKind::NotFound =>
                    {
                        return Err(ApiError::NotFound(name));
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            _ => self
                .store
                .load_or_recover(&name, &self.migrations, &default_text(section))?,
        };
        Ok(Versioned {
            revision: loaded.revision,
            data: item_to_json(&Item::Table(loaded.doc.as_table().clone())),
            parse_error: loaded.error.map(|e| e.to_string()),
        })
    }

    pub fn get(&self, section: &Section) -> Result<Versioned, ApiError> {
        self.load(section)
    }

    /// Compare-and-set save. On a revision mismatch the error carries the current copy.
    pub fn put(
        &self,
        section: &Section,
        expected: &str,
        data: &Value,
    ) -> Result<Versioned, ApiError> {
        let Value::Object(body) = data else {
            return Err(ApiError::Invalid("the body must be a JSON object".into()));
        };
        if matches!(section, Section::Fixed("rules")) {
            rd_rules::parse_rules(data).map_err(|e| ApiError::Invalid(e.to_string()))?;
        }
        match section {
            Section::Fixed("appearance") => validate_appearance(data).map_err(ApiError::Invalid)?,
            Section::Fixed("themes") => validate_themes(data).map_err(ApiError::Invalid)?,
            Section::Fixed("phone") => {
                crate::phone_config::validate(data).map_err(ApiError::Invalid)?;
            }
            Section::Fixed("settings") => {
                crate::public_settings::validate(data).map_err(ApiError::Invalid)?;
            }
            _ => {}
        }
        if matches!(section, Section::Fixed("weather")) {
            crate::weather::validate(data).map_err(ApiError::Invalid)?;
        }
        if matches!(section, Section::Fixed("integrations")) {
            crate::integrations::validate(data).map_err(ApiError::Invalid)?;
        }
        if matches!(section, Section::Fixed("actions")) {
            actions::parse_registry(data).map_err(|e| ApiError::Invalid(e.to_string()))?;
        }
        let name = section.file();
        let current = self.load(section)?;
        if current.revision != expected {
            return Err(ApiError::Conflict(Box::new(current)));
        }
        let loaded = self.store.load(&name, &self.migrations)?;
        let mut doc = loaded.doc;
        merge_table(doc.as_table_mut(), body)?;
        match self
            .store
            .save_doc(&name, &doc, Some(expected), &self.migrations)
        {
            Ok(_) => {}
            Err(ConfigError::Conflict { .. }) => {
                let now = self.load(section)?;
                return Err(ApiError::Conflict(Box::new(now)));
            }
            Err(e) => return Err(e.into()),
        }
        let saved = self.load(section)?;
        self.apply(section, &saved.data);
        Ok(saved)
    }

    /// Push a changed section to whoever uses it right now.
    fn apply(&self, section: &Section, data: &Value) {
        match section {
            Section::Layout(_) if section.is_default_layout() => {
                self.hub.publish("layout", data.clone());
            }
            Section::Fixed("settings") => {
                let public: Map<String, Value> = PUBLIC_SETTINGS
                    .iter()
                    .filter_map(|k| data.get(k).map(|v| ((*k).to_string(), v.clone())))
                    .collect();
                self.hub.publish("settings.public", Value::Object(public));
            }
            Section::Fixed("appearance" | "themes") => self.publish_appearance(),
            Section::Fixed("phone") => self
                .hub
                .publish("phone.care", crate::phone_config::payload(data)),
            Section::Fixed("rules") => {
                if let Some(hook) = self.rules_hook.get() {
                    hook(data);
                }
            }
            Section::Fixed("weather") => {
                if let Some(hook) = self.weather_hook.get() {
                    hook(data);
                }
            }
            Section::Fixed("integrations") => {
                if let Some(hook) = self.integrations_hook.get() {
                    hook(data);
                }
            }
            Section::Fixed("actions") => match actions::parse_registry(data) {
                Ok(specs) => self.actions.set_registry(specs),
                Err(e) => tracing::warn!(error = %e, "actions file is invalid; registry unchanged"),
            },
            _ => {}
        }
    }
}

// ---- TOML <-> JSON ----

pub fn item_to_json(item: &Item) -> Value {
    match item {
        Item::None => Value::Null,
        Item::Value(v) => value_to_json(v),
        Item::Table(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_string(), item_to_json(v)))
                .collect(),
        ),
        Item::ArrayOfTables(a) => Value::Array(
            a.iter()
                .map(|t| item_to_json(&Item::Table(t.clone())))
                .collect(),
        ),
    }
}

fn value_to_json(v: &TomlValue) -> Value {
    match v {
        TomlValue::String(s) => Value::String(s.value().clone()),
        TomlValue::Integer(i) => Value::Number((*i.value()).into()),
        TomlValue::Float(f) => Number::from_f64(*f.value()).map_or(Value::Null, Value::Number),
        TomlValue::Boolean(b) => Value::Bool(*b.value()),
        TomlValue::Datetime(d) => Value::String(d.value().to_string()),
        TomlValue::Array(a) => Value::Array(a.iter().map(value_to_json).collect()),
        TomlValue::InlineTable(t) => Value::Object(
            t.iter()
                .map(|(k, v)| (k.to_string(), value_to_json(v)))
                .collect(),
        ),
    }
}

fn json_to_value(v: &Value) -> Result<TomlValue, ApiError> {
    Ok(match v {
        Value::Null => {
            return Err(ApiError::Invalid(
                "null cannot be stored in a TOML file; leave the key out".into(),
            ))
        }
        Value::Bool(b) => TomlValue::from(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                TomlValue::from(i)
            } else if n.is_u64() {
                return Err(ApiError::Invalid("integer is too large".into()));
            } else {
                TomlValue::from(n.as_f64().unwrap_or_default())
            }
        }
        Value::String(s) => TomlValue::from(s.as_str()),
        Value::Array(a) => {
            let mut arr = Array::new();
            for x in a {
                arr.push(json_to_value(x)?);
            }
            TomlValue::Array(arr)
        }
        Value::Object(o) => {
            let mut t = InlineTable::new();
            for (k, x) in o {
                if !x.is_null() {
                    t.insert(k, json_to_value(x)?);
                }
            }
            TomlValue::InlineTable(t)
        }
    })
}

fn json_to_table(o: &Map<String, Value>) -> Result<Table, ApiError> {
    let mut t = Table::new();
    for (k, x) in o {
        if !x.is_null() {
            t.insert(k, json_to_item(x)?);
        }
    }
    Ok(t)
}

fn is_table_array(a: &[Value]) -> bool {
    !a.is_empty() && a.iter().all(Value::is_object)
}

fn json_to_item(v: &Value) -> Result<Item, ApiError> {
    match v {
        Value::Object(o) => Ok(Item::Table(json_to_table(o)?)),
        Value::Array(a) if is_table_array(a) => {
            let mut aot = ArrayOfTables::new();
            for x in a {
                if let Value::Object(o) = x {
                    aot.push(json_to_table(o)?);
                }
            }
            Ok(Item::ArrayOfTables(aot))
        }
        other => Ok(Item::Value(json_to_value(other)?)),
    }
}

/// Make `table` hold `new`, touching as little as possible. Equal subtrees are left byte for byte; a changed scalar
/// keeps its surrounding whitespace and comment.
fn merge_table(table: &mut Table, new: &Map<String, Value>) -> Result<(), ApiError> {
    let gone: Vec<String> = table
        .iter()
        .map(|(k, _)| k.to_string())
        .filter(|k| new.get(k).is_none_or(Value::is_null) && k != "schema")
        .collect();
    for k in gone {
        table.remove(&k);
    }
    for (k, nv) in new {
        if nv.is_null() {
            continue;
        }
        match table.get_mut(k) {
            Some(old) => merge_item(old, nv)?,
            None => {
                table.insert(k, json_to_item(nv)?);
            }
        }
    }
    Ok(())
}

fn merge_item(old: &mut Item, new: &Value) -> Result<(), ApiError> {
    if item_to_json(old) == *new {
        return Ok(());
    }
    match (&mut *old, new) {
        (Item::Table(t), Value::Object(o)) => merge_table(t, o),
        (Item::ArrayOfTables(aot), Value::Array(a)) if is_table_array(a) => {
            while aot.len() > a.len() {
                aot.remove(aot.len() - 1);
            }
            for (i, x) in a.iter().enumerate() {
                let Value::Object(o) = x else { continue };
                match aot.get_mut(i) {
                    Some(t) => merge_table(t, o)?,
                    None => aot.push(json_to_table(o)?),
                }
            }
            Ok(())
        }
        (Item::Value(ov), n)
            if !n.is_object() && !n.as_array().is_some_and(|a| is_table_array(a)) =>
        {
            let mut nv = json_to_value(n)?;
            *nv.decor_mut() = ov.decor().clone();
            *ov = nv;
            Ok(())
        }
        _ => {
            *old = json_to_item(new)?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn api(dir: &Path) -> (Arc<ConfigApi>, Arc<Hub>) {
        let hub = Arc::new(Hub::new());
        let actions = Arc::new(Actions::new(Arc::new(actions::StubExecutor)));
        let api = ConfigApi::open(dir, hub.clone(), actions).expect("open");
        (api, hub)
    }

    #[test]
    fn section_names_are_strict() {
        for ok in [
            "settings",
            "actions",
            "appearance",
            "themes",
            "layouts/default",
            "layouts/my-tablet_2",
        ] {
            assert!(Section::parse(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "..",
            "../settings",
            "layouts/../settings",
            "layouts/",
            "/settings",
            "Settings",
            "settings.toml",
            "settings/x",
            "layouts/a/b",
            "layouts\\default",
            "unknown",
            "layouts/%2e%2e",
            "C:/x",
        ] {
            assert!(Section::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn first_run_creates_defaults_and_publishes() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, hub) = api(dir.path());
        let layout = api
            .get(&Section::parse("layouts/default").expect("s"))
            .expect("get");
        assert_eq!(layout.data["schema"], 1);
        let kinds: Vec<&str> = layout.data["pages"][0]["widgets"]
            .as_array()
            .expect("widgets")
            .iter()
            .filter_map(|w| w["type"].as_str())
            .collect();
        assert_eq!(
            kinds,
            [
                "clock",
                "metric",
                "metric",
                "now-playing",
                "metric",
                "volume",
                "action-grid"
            ]
        );
        assert!(dir.path().join("layouts/default.toml").exists());
        assert!(dir.path().join("settings.toml").exists());
        let (_, published) = hub.snapshot("layout").expect("layout topic");
        assert_eq!(published, layout.data);
        let (_, s) = hub.snapshot("settings.public").expect("settings topic");
        assert_eq!(s["units"], "metric");
        assert!(api.actions.len() >= 2);
    }

    #[test]
    fn put_keeps_comments_and_checks_revision() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, hub) = api(dir.path());
        let s = Section::parse("settings").expect("s");
        let cur = api.get(&s).expect("get");
        let mut data = cur.data.clone();
        data["units"] = json!("imperial");
        let saved = api.put(&s, &cur.revision, &data).expect("put");
        assert_ne!(saved.revision, cur.revision);
        assert_eq!(saved.data["units"], "imperial");
        let text = std::fs::read_to_string(dir.path().join("settings.toml")).expect("read");
        assert!(text.contains("# \"metric\" or \"imperial\""), "{text}");
        let (_, s_pub) = hub.snapshot("settings.public").expect("topic");
        assert_eq!(s_pub["units"], "imperial");
        // Stale revision.
        match api.put(&s, &cur.revision, &data) {
            Err(ApiError::Conflict(c)) => assert_eq!(c.revision, saved.revision),
            other => panic!("expected conflict, got {other:?}"),
        }
    }

    #[test]
    fn appearance_and_themes_round_trip_with_revisions() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, _hub) = api(dir.path());
        let a = Section::parse("appearance").expect("s");
        let cur = api.get(&a).expect("get");
        assert_eq!(cur.data["schema"], 1);
        let data = json!({"schema": 1, "profile": {"font": "mono", "scale": 120, "radius": 8},
            "pages": {"home": {"gap": 4}}, "widgets": {"home/clock": {"border": 2}}});
        let saved = api.put(&a, &cur.revision, &data).expect("put");
        assert_eq!(saved.data["profile"]["scale"], 120);
        assert_eq!(saved.data["widgets"]["home/clock"]["border"], 2);
        assert!(matches!(
            api.put(&a, &cur.revision, &data),
            Err(ApiError::Conflict(_))
        ));

        let t = Section::parse("themes").expect("s");
        let cur = api.get(&t).expect("get");
        let data = json!({"schema": 1, "themes": [
            {"name": "night-owl", "tokens": {"accent": "#ff8800"}, "css": ".a { color: red }"},
            {"name": "plain", "tokens": {}, "css": ""}]});
        let saved = api.put(&t, &cur.revision, &data).expect("put");
        assert_eq!(saved.data["themes"][0]["name"], "night-owl");
        assert_eq!(saved.data["themes"].as_array().expect("list").len(), 2);
        // A file edited by hand is read back as saved.
        assert!(dir.path().join("themes.toml").is_file());
        assert!(dir.path().join("appearance.toml").is_file());
    }

    #[test]
    fn appearance_topic_follows_sections_and_fonts() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, hub) = api(dir.path());
        let fonts = Arc::new(crate::fonts::Fonts::open(&dir.path().join("fonts")).expect("fonts"));
        api.set_fonts(fonts.clone());
        let (rev0, p) = hub.snapshot("appearance").expect("published at startup");
        assert_eq!(p["themes"], json!([]));
        assert_eq!(p["fonts"], json!([]));
        assert_eq!(p["appearance"]["schema"], 1);

        let a = Section::parse("appearance").expect("s");
        let cur = api.get(&a).expect("get");
        let data = json!({"schema": 1, "profile": {"scale": 120}});
        api.put(&a, &cur.revision, &data).expect("put");
        let (rev1, p) = hub.snapshot("appearance").expect("topic");
        assert!(rev1 > rev0);
        assert_eq!(p["appearance"]["profile"]["scale"], 120);

        let t = Section::parse("themes").expect("s");
        let cur = api.get(&t).expect("get");
        let data =
            json!({"schema": 1, "themes": [{"name": "night", "tokens": {"accent": "#f80"}}]});
        api.put(&t, &cur.revision, &data).expect("put");
        let (rev2, p) = hub.snapshot("appearance").expect("topic");
        assert!(rev2 > rev1);
        assert_eq!(p["themes"][0]["name"], "night");

        let mut woff = b"wOF2".to_vec();
        woff.extend_from_slice(&[0; 32]);
        fonts.put("Fira Sans", &woff).expect("upload");
        let (rev3, p) = hub.snapshot("appearance").expect("topic");
        assert!(rev3 > rev2);
        assert_eq!(
            p["fonts"][0],
            json!({"id": "fira-sans", "family": "Fira Sans", "url": "/asset/font/fira-sans"})
        );
        fonts.delete("fira-sans").expect("delete");
        let (rev4, p) = hub.snapshot("appearance").expect("topic");
        assert!(rev4 > rev3);
        assert_eq!(p["fonts"], json!([]));
    }

    #[test]
    fn settings_public_is_published_from_the_saved_file_at_startup() {
        let dir = tempfile::tempdir().expect("dir");
        std::fs::write(
            dir.path().join("settings.toml"),
            "schema = 1\nunits = \"imperial\"\nclock24h = false\nsecret = \"x\"\n",
        )
        .expect("write");
        let (_api, hub) = api(dir.path());
        let (_, s) = hub.snapshot("settings.public").expect("topic");
        assert_eq!(s["units"], "imperial");
        assert_eq!(s["clock24h"], false);
        assert!(s.get("secret").is_none());
    }

    #[test]
    fn accent_and_brightness_are_validated_and_published() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, hub) = api(dir.path());
        let s = Section::parse("settings").expect("s");
        let rev = api.get(&s).expect("get").revision;
        for bad in [
            json!({"accent": "orange"}),
            json!({"brightness": 101}),
            json!({"brightness": "bright"}),
        ] {
            assert!(
                matches!(api.put(&s, &rev, &bad), Err(ApiError::Invalid(_))),
                "{bad}"
            );
        }
        let mut data = api.get(&s).expect("get").data;
        data["accent"] = json!("#ff8800");
        data["brightness"] = json!(40);
        api.put(&s, &rev, &data).expect("put");
        let (_, p) = hub.snapshot("settings.public").expect("topic");
        assert_eq!(p["accent"], "#ff8800");
        assert_eq!(p["brightness"], 40);
    }

    #[test]
    fn widget_look_keys_are_validated() {
        let ok = json!({
            "profile": {"accent": "#E0763A", "text": "#101010", "background": "transparent", "opacity": 20, "align": "end", "titles": false, "valueScale": 200},
            "pages": {"home": {"background": "#00ff7f", "opacity": 100, "valueScale": 50, "align": "center", "titles": true}},
            "widgets": {"home/cpu": {"accent": "#abcdef", "align": "start"}}
        });
        assert_eq!(validate_appearance(&ok), Ok(()));
        for (bad, key) in [
            (json!({"accent": "red"}), "accent"),
            (json!({"accent": "#fff"}), "accent"),
            (json!({"accent": "#12345g"}), "accent"),
            (json!({"accent": "transparent"}), "accent"),
            (json!({"accent": 5}), "accent"),
            (json!({"text": "#1234567"}), "text"),
            (json!({"text": "transparent"}), "text"),
            (json!({"background": "none"}), "background"),
            (json!({"background": "#12"}), "background"),
            (json!({"opacity": 19}), "opacity"),
            (json!({"opacity": 101}), "opacity"),
            (json!({"opacity": 50.5}), "opacity"),
            (json!({"opacity": "50"}), "opacity"),
            (json!({"valueScale": 49}), "valueScale"),
            (json!({"valueScale": 201}), "valueScale"),
            (json!({"align": "left"}), "align"),
            (json!({"align": 1}), "align"),
            (json!({"titles": "yes"}), "titles"),
        ] {
            for data in [
                json!({"profile": bad.clone()}),
                json!({"pages": {"p": bad.clone()}}),
                json!({"widgets": {"p/w": bad.clone()}}),
            ] {
                let err = validate_appearance(&data).expect_err(&format!("{data}"));
                assert!(err.contains(&format!(".{key}`")), "{err}");
            }
        }
        let err = validate_appearance(&json!({"widgets": {"p/w": {"opacity": 5}}})).expect_err("e");
        assert_eq!(
            err,
            "`widgets.p/w.opacity` must be a whole number from 20 to 100"
        );
    }

    #[test]
    fn appearance_and_themes_reject_bad_data() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, _hub) = api(dir.path());
        let a = Section::parse("appearance").expect("s");
        let rev = api.get(&a).expect("get").revision;
        for bad in [
            json!({"profile": {"scale": 500}}),
            json!({"profile": {"radius": -1}}),
            json!({"profile": {"font": ""}}),
            json!({"profile": "x"}),
            json!({"pages": {"home": {"border": 9}}}),
            json!({"widgets": []}),
        ] {
            assert!(
                matches!(api.put(&a, &rev, &bad), Err(ApiError::Invalid(_))),
                "{bad}"
            );
        }
        let t = Section::parse("themes").expect("s");
        let rev = api.get(&t).expect("get").revision;
        let big = "x".repeat(70_000);
        for bad in [
            json!({"themes": [{"name": "Bad Name"}]}),
            json!({"themes": [{"name": "../x"}]}),
            json!({"themes": [{"name": "a"}, {"name": "a"}]}),
            json!({"themes": [{"name": "a", "css": big}]}),
            json!({"themes": [{"name": "a", "tokens": "x"}]}),
            json!({"themes": {"name": "a"}}),
        ] {
            assert!(
                matches!(api.put(&t, &rev, &bad), Err(ApiError::Invalid(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn layout_put_updates_the_layout_topic() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, hub) = api(dir.path());
        let s = Section::parse("layouts/default").expect("s");
        let cur = api.get(&s).expect("get");
        let mut data = cur.data.clone();
        data["pages"][0]["title"] = json!("Desk");
        data["pages"][0]["widgets"].as_array_mut().expect("w").pop();
        let saved = api.put(&s, &cur.revision, &data).expect("put");
        assert_eq!(saved.data, data);
        let (_, p) = hub.snapshot("layout").expect("topic");
        assert_eq!(p["pages"][0]["title"], "Desk");
        assert_eq!(p["pages"][0]["widgets"].as_array().expect("w").len(), 6);
    }

    #[test]
    fn invalid_actions_and_null_are_rejected_and_unknown_layout_is_404() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, _hub) = api(dir.path());
        let a = Section::parse("actions").expect("s");
        let cur = api.get(&a).expect("get");
        let bad = json!({"schema": 1, "actions": [{"id": "x y"}]});
        assert!(matches!(
            api.put(&a, &cur.revision, &bad),
            Err(ApiError::Invalid(_))
        ));
        assert!(matches!(
            api.put(&a, &cur.revision, &json!([1])),
            Err(ApiError::Invalid(_))
        ));
        let other = Section::parse("layouts/kitchen").expect("s");
        assert!(matches!(api.get(&other), Err(ApiError::NotFound(_))));
    }

    #[test]
    fn actions_put_reloads_registry() {
        let dir = tempfile::tempdir().expect("dir");
        let (api, _hub) = api(dir.path());
        let a = Section::parse("actions").expect("s");
        let cur = api.get(&a).expect("get");
        let data = json!({"schema": 1, "actions": [{"id": "only.one", "kind": "test"}]});
        api.put(&a, &cur.revision, &data).expect("put");
        assert_eq!(api.actions.len(), 1);
    }
}

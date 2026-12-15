//! Calendar from ICS feeds or files (M10.5): agenda for the next days and "next up".
//!
//! Recurrence expansion lives in [`crate::rrule`]. This module parses `VEVENT`s (folded lines, `TZID`,
//! all-day dates, `EXDATE`, `RDATE`, `RECURRENCE-ID` overrides, `STATUS:CANCELLED`) and turns them into
//! instances inside a time window. Calendar URLs are secrets (a Google "secret address" is a password):
//! they are read from the keyring under `integrations.calendar.url.<id>`, never from the config file.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use chrono::{
    DateTime, Duration, LocalResult, NaiveDate, NaiveDateTime, SecondsFormat, TimeZone, Utc,
};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::net::{self, HostPolicy, HttpRequest};
use crate::rrule::{parse_ics_datetime, RRule};
use crate::secrets::{keys, SecretStore};
use crate::IntegrationError;

pub const TOPIC_AGENDA: &str = "calendar.agenda";
/// Calendars change slowly: the topic is rebuilt at this rate at most.
pub const MIN_INTERVAL: StdDuration = StdDuration::from_secs(30);

const MAX_ICS_BYTES: usize = 4 * 1024 * 1024;
const MAX_EVENTS: usize = 5_000;
const MAX_PER_EVENT: usize = 400;
const MAX_TOPIC_EVENTS: usize = 100;
const MIN_REFRESH_SECS: u64 = 60;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarSource {
    /// Letters, digits, `-` and `_`. Names the keyring entry that holds the URL.
    pub id: String,
    pub name: String,
    pub color: String,
    /// A local `.ics` file. When set, the URL in the keyring is not used.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarConfig {
    pub enabled: bool,
    pub days_ahead: u32,
    /// IANA name such as `Europe/Berlin`. Empty means this computer's time zone.
    pub timezone: String,
    pub refresh_secs: u64,
    /// Only these hosts may be contacted. Empty means any public host.
    pub allowed_hosts: Vec<String>,
    /// Allow calendar servers on the local network (Nextcloud, Radicale).
    pub allow_private_hosts: bool,
    pub sources: Vec<CalendarSource>,
}

impl Default for CalendarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            days_ahead: 7,
            timezone: String::new(),
            refresh_secs: 900,
            allowed_hosts: Vec::new(),
            allow_private_hosts: false,
            sources: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------- time zones

/// Zone of a parsed date-time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Utc,
    Named(Tz),
    /// No zone given: the display zone applies.
    Floating,
}

/// The zone the agenda is shown in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Local,
    Named(Tz),
}

fn resolve_in<T: TimeZone>(tz: &T, n: NaiveDateTime) -> Option<DateTime<Utc>> {
    match tz.from_local_datetime(&n) {
        LocalResult::Single(d) => Some(d.with_timezone(&Utc)),
        LocalResult::Ambiguous(first, _) => Some(first.with_timezone(&Utc)),
        // Wall time skipped by a DST jump: 02:30 becomes 03:30.
        LocalResult::None => tz
            .from_local_datetime(&(n + Duration::hours(1)))
            .earliest()
            .map(|d| d.with_timezone(&Utc)),
    }
}

impl Display {
    pub fn parse(name: &str) -> Result<Self, IntegrationError> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(Self::Local);
        }
        name.parse::<Tz>()
            .map(Self::Named)
            .map_err(|_| IntegrationError::Config(format!("unknown time zone {name}")))
    }

    fn naive(self, utc: DateTime<Utc>) -> NaiveDateTime {
        match self {
            Self::Local => utc.with_timezone(&chrono::Local).naive_local(),
            Self::Named(tz) => utc.with_timezone(&tz).naive_local(),
        }
    }

    fn resolve(self, n: NaiveDateTime) -> Option<DateTime<Utc>> {
        match self {
            Self::Local => resolve_in(&chrono::Local, n),
            Self::Named(tz) => resolve_in(&tz, n),
        }
    }
}

impl Zone {
    fn resolve(self, n: NaiveDateTime, display: Display) -> Option<DateTime<Utc>> {
        match self {
            Self::Utc => Some(Utc.from_utc_datetime(&n)),
            Self::Named(tz) => resolve_in(&tz, n),
            Self::Floating => display.resolve(n),
        }
    }

    fn wall(self, utc: DateTime<Utc>, display: Display) -> NaiveDateTime {
        match self {
            Self::Utc => utc.naive_utc(),
            Self::Named(tz) => utc.with_timezone(&tz).naive_local(),
            Self::Floating => display.naive(utc),
        }
    }
}

// ---------------------------------------------------------------- parsing

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub wall: NaiveDateTime,
    pub zone: Zone,
    pub date_only: bool,
}

#[derive(Debug, Clone)]
pub struct Event {
    pub uid: String,
    pub summary: String,
    pub location: Option<String>,
    /// The `URL` property, kept only when it is an http(s) link.
    pub url: Option<String>,
    pub start: Stamp,
    pub end: Option<Stamp>,
    pub duration: Option<Duration>,
    pub rrule: Option<RRule>,
    pub exdates: Vec<Stamp>,
    pub rdates: Vec<Stamp>,
    pub recurrence_id: Option<Stamp>,
    pub cancelled: bool,
}

#[derive(Debug, Default)]
pub struct ParsedCalendar {
    pub events: Vec<Event>,
    /// Events dropped because their recurrence rule is not supported or malformed.
    pub skipped: usize,
}

struct Prop {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Prop {
    fn param(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = raw.strip_prefix([' ', '\t']) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(raw.to_owned());
    }
    lines
}

fn parse_prop(line: &str) -> Option<Prop> {
    let mut in_quote = false;
    let colon = line.char_indices().find_map(|(i, c)| {
        if c == '"' {
            in_quote = !in_quote;
        }
        (c == ':' && !in_quote).then_some(i)
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts: Vec<String> = Vec::new();
    let (mut cur, mut q) = (String::new(), false);
    for c in head.chars() {
        match c {
            '"' => q = !q,
            ';' if !q => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    parts.push(cur);
    let name = parts.remove(0).to_ascii_uppercase();
    let params = parts
        .iter()
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_ascii_uppercase(), v.to_owned()))
        .collect();
    Some(Prop {
        name,
        params,
        value: value.to_owned(),
    })
}

fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n' | 'N') => out.push(' '),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

fn stamp_of(p: &Prop) -> Option<Stamp> {
    let (wall, utc, date_only) = parse_ics_datetime(&p.value)?;
    let zone = if utc {
        Zone::Utc
    } else if date_only {
        Zone::Floating
    } else {
        p.param("TZID")
            .and_then(|t| t.trim_start_matches('/').parse::<Tz>().ok())
            .map_or(Zone::Floating, Zone::Named)
    };
    Some(Stamp {
        wall,
        zone,
        date_only,
    })
}

/// `P1W`, `P2D`, `PT1H30M`, `-PT15M`. Months and years are not valid in a DURATION.
fn parse_duration(s: &str) -> Option<Duration> {
    let s = s.trim();
    let (neg, s) = s.strip_prefix('-').map_or((false, s), |r| (true, r));
    let s = s.strip_prefix('+').unwrap_or(s).strip_prefix('P')?;
    let (mut total, mut num, mut in_time) = (0i64, String::new(), false);
    for c in s.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' => num.push(c),
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += n * match (c, in_time) {
                    ('W', _) => 7 * 86_400,
                    ('D', _) => 86_400,
                    ('H', true) => 3_600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
            }
            _ => return None,
        }
    }
    num.is_empty()
        .then(|| Duration::seconds(if neg { -total } else { total }))
}

/// Parse an ICS document. Malformed events are skipped, never fatal.
pub fn parse_ics(text: &str) -> ParsedCalendar {
    let mut out = ParsedCalendar::default();
    let mut cur: Option<Vec<Prop>> = None;
    let mut alarm_depth = 0u32;
    for line in unfold(text) {
        let Some(p) = parse_prop(&line) else { continue };
        match (p.name.as_str(), p.value.as_str()) {
            ("BEGIN", "VEVENT") => cur = Some(Vec::new()),
            ("BEGIN", "VALARM") if cur.is_some() => alarm_depth += 1,
            ("END", "VALARM") => alarm_depth = alarm_depth.saturating_sub(1),
            ("END", "VEVENT") => {
                if let Some(props) = cur.take() {
                    match event_from(&props) {
                        Ok(Some(e)) => {
                            if out.events.len() < MAX_EVENTS {
                                out.events.push(e);
                            }
                        }
                        Ok(None) => {}
                        Err(()) => out.skipped += 1,
                    }
                }
            }
            _ => {
                if alarm_depth == 0 {
                    if let Some(props) = cur.as_mut() {
                        props.push(p);
                    }
                }
            }
        }
    }
    out
}

/// `Ok(None)`: not an event we can show (no start). `Err`: unsupported recurrence.
fn is_http_url(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    (l.starts_with("http://") || l.starts_with("https://"))
        && u.len() <= 2048
        && !u.bytes().any(|b| b.is_ascii_control() || b == b' ')
}

fn event_from(props: &[Prop]) -> Result<Option<Event>, ()> {
    let find = |n: &str| props.iter().find(|p| p.name == n);
    let Some(start) = find("DTSTART").and_then(stamp_of) else {
        return Ok(None);
    };
    let rrule = match find("RRULE") {
        Some(p) => Some(RRule::parse(&p.value).map_err(|e| {
            tracing::debug!(error = %e, "skipping event with unsupported recurrence");
        })?),
        None => None,
    };
    let stamps = |name: &str| -> Vec<Stamp> {
        props
            .iter()
            .filter(|p| p.name == name)
            .flat_map(|p| {
                p.value.split(',').filter_map(|v| {
                    stamp_of(&Prop {
                        name: p.name.clone(),
                        params: p.params.clone(),
                        value: v.to_owned(),
                    })
                })
            })
            .collect()
    };
    Ok(Some(Event {
        uid: find("UID").map(|p| p.value.clone()).unwrap_or_default(),
        summary: find("SUMMARY")
            .map(|p| unescape(&p.value))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "(no title)".into()),
        location: find("LOCATION")
            .map(|p| unescape(&p.value))
            .filter(|s| !s.is_empty()),
        url: find("URL")
            .map(|p| p.value.trim().to_owned())
            .filter(|u| is_http_url(u)),
        end: find("DTEND").and_then(stamp_of),
        duration: find("DURATION").and_then(|p| parse_duration(&p.value)),
        exdates: stamps("EXDATE"),
        rdates: stamps("RDATE"),
        recurrence_id: find("RECURRENCE-ID").and_then(stamp_of),
        cancelled: find("STATUS").is_some_and(|p| p.value.eq_ignore_ascii_case("CANCELLED")),
        rrule,
        start,
    }))
}

// ---------------------------------------------------------------- expansion

/// One event occurrence as the panel sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Instance {
    pub uid: String,
    pub title: String,
    pub location: Option<String>,
    /// http(s) link of the event. The agent keeps it internal; the phone only sees an item id.
    pub url: Option<String>,
    pub calendar: String,
    pub all_day: bool,
    /// Timed: RFC 3339 UTC (`2026-01-05T08:00:00Z`). All-day: the date (`2026-01-05`).
    pub start: String,
    /// Timed: RFC 3339 UTC. All-day: the first day after the event (exclusive).
    pub end: String,
}

#[derive(Debug, Clone)]
struct Occ {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    /// Local date of the start (display zone for timed events, the date itself for all-day).
    date: NaiveDate,
    instance: Instance,
}

fn occurrences_of(
    ev: &Event,
    calendar: &str,
    ws: DateTime<Utc>,
    we: DateTime<Utc>,
    display: Display,
    overridden: &HashSet<(String, i64)>,
) -> Vec<Occ> {
    let all_day = ev.start.date_only;
    let zone = ev.start.zone;
    let Some(base_utc) = zone.resolve(ev.start.wall, display) else {
        return vec![];
    };
    // Length: whole days for all-day events, an exact duration otherwise.
    let len_days = if all_day {
        ev.end
            .as_ref()
            .map(|e| (e.wall.date() - ev.start.wall.date()).num_days())
            .or_else(|| ev.duration.map(|d| d.num_days()))
            .unwrap_or(1)
            .max(1)
    } else {
        0
    };
    let len = if all_day {
        Duration::days(len_days)
    } else if let Some(e) = &ev.end {
        e.zone
            .resolve(e.wall, display)
            .map_or_else(Duration::zero, |u| (u - base_utc).max(Duration::zero()))
    } else {
        ev.duration
            .unwrap_or_else(Duration::zero)
            .max(Duration::zero())
    };

    let exdates: HashSet<i64> = ev
        .exdates
        .iter()
        .filter_map(|s| s.zone.resolve(s.wall, display).map(|u| u.timestamp()))
        .collect();

    let mut starts: Vec<DateTime<Utc>> = Vec::new();
    match &ev.rrule {
        None => starts.push(base_utc),
        Some(rule) => {
            let from = zone.wall(ws - len, display) - Duration::days(1);
            let to = zone.wall(we, display) + Duration::days(1);
            let until = rule.until.map(|u| {
                if u.date_only {
                    u.at + Duration::hours(23) + Duration::minutes(59) + Duration::seconds(59)
                } else if u.utc {
                    zone.wall(Utc.from_utc_datetime(&u.at), display)
                } else {
                    u.at
                }
            });
            for wall in rule.occurrences(ev.start.wall, from, to, until, MAX_PER_EVENT) {
                if let Some(u) = zone.resolve(wall, display) {
                    starts.push(u);
                }
            }
        }
    }
    for r in &ev.rdates {
        if let Some(u) = r.zone.resolve(r.wall, display) {
            starts.push(u);
        }
    }

    let mut out = Vec::new();
    for start in starts {
        if exdates.contains(&start.timestamp())
            || overridden.contains(&(ev.uid.clone(), start.timestamp()))
        {
            continue;
        }
        let end = if all_day {
            let w = zone.wall(start, display);
            zone.resolve(w + Duration::days(len_days), display)
                .unwrap_or(start + len)
        } else {
            start + len
        };
        // Overlap with [ws, we). A zero-length event counts when it starts inside.
        let overlaps = start < we && (end > ws || (end == start && start >= ws));
        if !overlaps {
            continue;
        }
        let (date, s, e) = if all_day {
            let d = zone.wall(start, display).date();
            let end_d = d + Duration::days(len_days);
            (
                d,
                d.format("%Y-%m-%d").to_string(),
                end_d.format("%Y-%m-%d").to_string(),
            )
        } else {
            (
                display.naive(start).date(),
                start.to_rfc3339_opts(SecondsFormat::Secs, true),
                end.to_rfc3339_opts(SecondsFormat::Secs, true),
            )
        };
        out.push(Occ {
            start,
            end,
            date,
            instance: Instance {
                uid: ev.uid.clone(),
                title: ev.summary.clone(),
                location: ev.location.clone(),
                url: ev.url.clone(),
                calendar: calendar.to_owned(),
                all_day,
                start: s,
                end: e,
            },
        });
    }
    out
}

/// All instances overlapping `[ws, we)`, sorted by start (all-day first on a day).
fn expand(
    events: &[(String, Event)],
    ws: DateTime<Utc>,
    we: DateTime<Utc>,
    display: Display,
) -> Vec<Occ> {
    let mut overridden: HashSet<(String, i64)> = HashSet::new();
    for (_, e) in events {
        if let (Some(rid), false) = (&e.recurrence_id, e.uid.is_empty()) {
            if let Some(u) = rid.zone.resolve(rid.wall, display) {
                overridden.insert((e.uid.clone(), u.timestamp()));
            }
        }
    }
    let mut out: Vec<Occ> = events
        .iter()
        .filter(|(_, e)| !e.cancelled)
        .flat_map(|(cal, e)| {
            // An override is a plain event: the master skips the instance it replaces.
            let none = HashSet::new();
            let skip = if e.recurrence_id.is_some() {
                &none
            } else {
                &overridden
            };
            occurrences_of(e, cal, ws, we, display, skip)
        })
        .collect();
    out.sort_by(|a, b| {
        (a.date, !a.instance.all_day, a.start, &a.instance.title).cmp(&(
            b.date,
            !b.instance.all_day,
            b.start,
            &b.instance.title,
        ))
    });
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Day {
    /// `YYYY-MM-DD` in the display zone.
    pub date: String,
    pub events: Vec<Instance>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CalendarTopic {
    pub ok: bool,
    pub error: Option<String>,
    pub days: Vec<Day>,
    /// First timed event that has not ended yet. The panel derives "in 25 min" from `start` itself.
    pub next_up: Option<Instance>,
}

/// Build the agenda from parsed events. `now` is a parameter so tests control time.
#[must_use]
pub fn build_agenda(
    events: &[(String, Event)],
    now: DateTime<Utc>,
    days_ahead: u32,
    display: Display,
) -> CalendarTopic {
    let today = display.naive(now).date();
    let first = today.and_time(chrono::NaiveTime::MIN);
    let ws = display.resolve(first).unwrap_or(now - Duration::hours(12));
    let we = display
        .resolve(first + Duration::days(i64::from(days_ahead.max(1))))
        .unwrap_or(now + Duration::days(i64::from(days_ahead.max(1))));
    let occs = expand(events, ws, we, display);

    let next_up = occs
        .iter()
        .filter(|o| !o.instance.all_day && o.end > now && o.start < we)
        .min_by_key(|o| o.start)
        .map(|o| o.instance.clone());

    let mut by_day: BTreeMap<NaiveDate, Vec<Instance>> = BTreeMap::new();
    for o in occs.into_iter().take(MAX_TOPIC_EVENTS) {
        // Events that started earlier and still run are listed on today.
        let day = o.date.max(today);
        by_day.entry(day).or_default().push(o.instance);
    }
    CalendarTopic {
        ok: true,
        error: None,
        days: by_day
            .into_iter()
            .map(|(d, events)| Day {
                date: d.format("%Y-%m-%d").to_string(),
                events,
            })
            .collect(),
        next_up,
    }
}

// ---------------------------------------------------------------- client

struct Cached {
    events: Vec<Event>,
    fetched: Option<Instant>,
}

pub struct CalendarClient {
    cfg: CalendarConfig,
    display: Display,
    policy: HostPolicy,
    secrets: Arc<dyn SecretStore>,
    cache: Mutex<HashMap<String, Cached>>,
}

/// `webcal://` is `https://` with another name.
fn normalize_url(u: &str) -> String {
    let u = u.trim();
    match u.get(..9) {
        Some(p) if p.eq_ignore_ascii_case("webcal://") => format!("https://{}", &u[9..]),
        _ => u.to_owned(),
    }
}

fn valid_source_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl CalendarClient {
    pub fn new(
        mut cfg: CalendarConfig,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, IntegrationError> {
        let display = Display::parse(&cfg.timezone)?;
        if let Some(s) = cfg.sources.iter().find(|s| !valid_source_id(&s.id)) {
            return Err(IntegrationError::Config(format!(
                "bad calendar id: {:?}",
                s.id
            )));
        }
        cfg.refresh_secs = cfg.refresh_secs.max(MIN_REFRESH_SECS);
        cfg.days_ahead = cfg.days_ahead.clamp(1, 60);
        let policy = HostPolicy {
            allow_private: cfg.allow_private_hosts,
            allowed_hosts: Vec::new(),
        }
        .with_allowed(cfg.allowed_hosts.clone());
        Ok(Self {
            cfg,
            display,
            policy,
            secrets,
            cache: Mutex::default(),
        })
    }

    #[cfg(test)]
    fn with_policy(mut self, p: HostPolicy) -> Self {
        self.policy = p;
        self
    }

    #[cfg(test)]
    fn force_refresh(&self) {
        for c in self.cache.lock().unwrap().values_mut() {
            c.fetched = None;
        }
    }

    async fn load(&self, src: &CalendarSource) -> Result<ParsedCalendar, IntegrationError> {
        let body = if src.path.is_empty() {
            let url = self
                .secrets
                .get(&format!("{}{}", keys::CALENDAR_URL_PREFIX, src.id))?
                .filter(|u| !u.trim().is_empty())
                .ok_or(IntegrationError::NotConfigured("calendar URL"))?;
            let url = normalize_url(&url);
            let req = HttpRequest {
                max_body: MAX_ICS_BYTES,
                ..HttpRequest::get(&url)
            };
            let resp = net::send(&self.policy, &req).await?;
            if resp.status != 200 {
                return Err(IntegrationError::Failed(format!(
                    "calendar server answered HTTP {}",
                    resp.status
                )));
            }
            resp.body
        } else {
            let path = src.path.clone();
            tokio::task::spawn_blocking(move || {
                let meta = std::fs::metadata(&path)
                    .map_err(|e| IntegrationError::Failed(format!("{path}: {e}")))?;
                if meta.len() > MAX_ICS_BYTES as u64 {
                    return Err(IntegrationError::TooLarge(MAX_ICS_BYTES));
                }
                std::fs::read(&path).map_err(|e| IntegrationError::Failed(format!("{path}: {e}")))
            })
            .await
            .map_err(|e| IntegrationError::Failed(e.to_string()))??
        };
        Ok(parse_ics(&String::from_utf8_lossy(&body)))
    }

    /// [`Self::poll`] for the present moment.
    pub async fn poll_now(&self) -> CalendarTopic {
        self.poll(Utc::now()).await
    }

    /// Refresh stale sources (keeping the last good events on failure) and build the agenda.
    pub async fn poll(&self, now: DateTime<Utc>) -> CalendarTopic {
        let mut errors = Vec::new();
        for src in &self.cfg.sources {
            let stale = {
                let cache = self
                    .cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                cache
                    .get(&src.id)
                    .and_then(|c| c.fetched)
                    .is_none_or(|t| t.elapsed() >= StdDuration::from_secs(self.cfg.refresh_secs))
            };
            if !stale {
                continue;
            }
            let result = self.load(src).await;
            let mut cache = self
                .cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = cache.entry(src.id.clone()).or_insert(Cached {
                events: Vec::new(),
                fetched: None,
            });
            entry.fetched = Some(Instant::now());
            match result {
                Ok(p) => {
                    if p.skipped > 0 {
                        errors.push(format!(
                            "{}: {} event(s) use an unsupported repeat rule",
                            label(src),
                            p.skipped
                        ));
                    }
                    entry.events = p.events;
                }
                Err(e) => {
                    tracing::warn!(calendar = %src.id, error = %e, "calendar refresh failed");
                    errors.push(format!("{}: {e}", label(src)));
                }
            }
        }
        let events: Vec<(String, Event)> = {
            let cache = self
                .cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.cfg
                .sources
                .iter()
                .filter_map(|s| cache.get(&s.id).map(|c| (s, c)))
                .flat_map(|(s, c)| c.events.iter().map(|e| (label(s).to_owned(), e.clone())))
                .collect()
        };
        let mut topic = build_agenda(&events, now, self.cfg.days_ahead, self.display);
        if !errors.is_empty() {
            topic.ok = !events.is_empty();
            topic.error = Some(errors.join("; "));
        }
        topic
    }
}

fn label(s: &CalendarSource) -> &str {
    if s.name.is_empty() {
        &s.id
    } else {
        &s.name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::MemoryStore;
    use axum::{http::StatusCode, routing::get, Router};
    use std::sync::atomic::{AtomicBool, Ordering};

    const UTC: Display = Display::Named(Tz::UTC);

    fn utc(y: i32, m: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap()
    }

    fn events(ics: &str) -> Vec<(String, Event)> {
        let p = parse_ics(ics);
        assert_eq!(p.skipped, 0);
        p.events
            .into_iter()
            .map(|e| ("cal".to_owned(), e))
            .collect()
    }

    fn wrap(body: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{body}END:VCALENDAR\r\n")
    }

    #[test]
    fn parses_folding_escapes_and_alarms() {
        let ics = wrap(
            "BEGIN:VEVENT\r\nUID:a1\r\nDTSTART:20250106T090000Z\r\nDTEND:20250106T100000Z\r\n\
             SUMMARY:Team sync\\, weekly \\n\r\n  with notes\r\nLOCATION:Room 4\\;B\r\n\
             BEGIN:VALARM\r\nTRIGGER:-PT15M\r\nSUMMARY:alarm text\r\nEND:VALARM\r\nEND:VEVENT\r\n",
        );
        let p = parse_ics(&ics);
        assert_eq!(p.events.len(), 1);
        let e = &p.events[0];
        assert_eq!(e.summary, "Team sync, weekly   with notes");
        assert_eq!(e.location.as_deref(), Some("Room 4;B"));
        assert_eq!(e.start.zone, Zone::Utc);
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(parse_duration("P1W"), Some(Duration::days(7)));
        assert_eq!(parse_duration("P1DT2H"), Some(Duration::hours(26)));
        assert_eq!(parse_duration("-PT15M"), Some(Duration::minutes(-15)));
        assert_eq!(parse_duration("P1M"), None);
        assert_eq!(parse_duration("PT"), Some(Duration::zero()));
        assert_eq!(parse_duration("garbage"), None);
    }

    #[test]
    fn duration_property_sets_the_end() {
        let ev = events(&wrap(
            "BEGIN:VEVENT\r\nUID:d\r\nDTSTART:20250106T090000Z\r\nDURATION:PT45M\r\nSUMMARY:Short\r\nEND:VEVENT\r\n",
        ));
        let o = expand(&ev, utc(2025, 1, 6, 0, 0), utc(2025, 1, 7, 0, 0), UTC);
        assert_eq!(o[0].instance.end, "2025-01-06T09:45:00Z");
    }

    #[test]
    fn all_day_events_use_dates() {
        let ev = events(&wrap(
            "BEGIN:VEVENT\r\nUID:h\r\nDTSTART;VALUE=DATE:20250110\r\nDTEND;VALUE=DATE:20250112\r\nSUMMARY:Holiday\r\nEND:VEVENT\r\n",
        ));
        let t = build_agenda(&ev, utc(2025, 1, 11, 12, 0), 3, UTC);
        // Started yesterday, still running: shown on today.
        assert_eq!(t.days.len(), 1);
        assert_eq!(t.days[0].date, "2025-01-11");
        let i = &t.days[0].events[0];
        assert!(i.all_day);
        assert_eq!(
            (i.start.as_str(), i.end.as_str()),
            ("2025-01-10", "2025-01-12")
        );
        assert!(t.next_up.is_none(), "all-day events are never next up");
    }

    #[test]
    fn weekly_event_keeps_local_time_across_dst() {
        // Berlin switches to summer time on 2025-03-30: 09:00 stays 09:00 local, 08:00Z becomes 07:00Z.
        let ev = events(&wrap(
            "BEGIN:VEVENT\r\nUID:w\r\nDTSTART;TZID=Europe/Berlin:20250324T090000\r\nDTEND;TZID=Europe/Berlin:20250324T093000\r\n\
             RRULE:FREQ=WEEKLY;COUNT=3\r\nSUMMARY:Standup\r\nEND:VEVENT\r\n",
        ));
        let o = expand(&ev, utc(2025, 3, 1, 0, 0), utc(2025, 5, 1, 0, 0), UTC);
        let starts: Vec<&str> = o.iter().map(|o| o.instance.start.as_str()).collect();
        assert_eq!(
            starts,
            [
                "2025-03-24T08:00:00Z",
                "2025-03-31T07:00:00Z",
                "2025-04-07T07:00:00Z"
            ]
        );
        assert_eq!(o[1].instance.end, "2025-03-31T07:30:00Z");
    }

    #[test]
    fn nonexistent_wall_time_moves_forward() {
        let n = NaiveDate::from_ymd_opt(2025, 3, 30)
            .unwrap()
            .and_hms_opt(2, 30, 0)
            .unwrap();
        let berlin: Tz = "Europe/Berlin".parse().unwrap();
        assert_eq!(resolve_in(&berlin, n), Some(utc(2025, 3, 30, 1, 30)));
    }

    #[test]
    fn exdate_override_and_cancellation() {
        let ev = events(&wrap(
            "BEGIN:VEVENT\r\nUID:r\r\nDTSTART:20250106T090000Z\r\nDTEND:20250106T100000Z\r\nRRULE:FREQ=DAILY;COUNT=5\r\n\
             EXDATE:20250107T090000Z\r\nSUMMARY:Daily\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:r\r\nRECURRENCE-ID:20250108T090000Z\r\nDTSTART:20250108T140000Z\r\nDTEND:20250108T150000Z\r\nSUMMARY:Daily (moved)\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:r\r\nRECURRENCE-ID:20250109T090000Z\r\nDTSTART:20250109T090000Z\r\nSTATUS:CANCELLED\r\nSUMMARY:Daily\r\nEND:VEVENT\r\n",
        ));
        let o = expand(&ev, utc(2025, 1, 1, 0, 0), utc(2025, 2, 1, 0, 0), UTC);
        let got: Vec<(&str, &str)> = o
            .iter()
            .map(|o| (o.instance.start.as_str(), o.instance.title.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("2025-01-06T09:00:00Z", "Daily"),
                ("2025-01-08T14:00:00Z", "Daily (moved)"),
                ("2025-01-10T09:00:00Z", "Daily"),
            ]
        );
    }

    #[test]
    fn until_in_utc_is_converted_to_the_event_zone() {
        // Weekly 09:00 Berlin, UNTIL 08:00Z on the second Monday: includes that day (09:00 CET = 08:00Z).
        let ev = events(&wrap(
            "BEGIN:VEVENT\r\nUID:u\r\nDTSTART;TZID=Europe/Berlin:20250106T090000\r\nRRULE:FREQ=WEEKLY;UNTIL=20250113T080000Z\r\nSUMMARY:U\r\nEND:VEVENT\r\n",
        ));
        let o = expand(&ev, utc(2025, 1, 1, 0, 0), utc(2025, 3, 1, 0, 0), UTC);
        assert_eq!(o.len(), 2);
    }

    #[test]
    fn long_running_event_overlapping_window_start_is_found() {
        let ev = events(&wrap(
            "BEGIN:VEVENT\r\nUID:l\r\nDTSTART:20250101T000000Z\r\nDURATION:P3D\r\nRRULE:FREQ=MONTHLY;COUNT=3\r\nSUMMARY:Conf\r\nEND:VEVENT\r\n",
        ));
        let o = expand(&ev, utc(2025, 2, 2, 0, 0), utc(2025, 2, 10, 0, 0), UTC);
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].instance.start, "2025-02-01T00:00:00Z");
    }

    #[test]
    fn agenda_groups_days_and_picks_next_up() {
        let ev = events(&wrap(
            "BEGIN:VEVENT\r\nUID:1\r\nDTSTART:20250106T080000Z\r\nDTEND:20250106T090000Z\r\nSUMMARY:Early\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:2\r\nDTSTART:20250106T150000Z\r\nDTEND:20250106T160000Z\r\nSUMMARY:Later\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:3\r\nDTSTART:20250108T100000Z\r\nDTEND:20250108T110000Z\r\nSUMMARY:Wed\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:4\r\nDTSTART;VALUE=DATE:20250106\r\nSUMMARY:Birthday\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:5\r\nDTSTART:20250301T100000Z\r\nSUMMARY:Far away\r\nEND:VEVENT\r\n",
        ));
        let t = build_agenda(&ev, utc(2025, 1, 6, 12, 0), 7, UTC);
        assert_eq!(t.days.len(), 2);
        assert_eq!(t.days[0].date, "2025-01-06");
        let titles: Vec<&str> = t.days[0].events.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Birthday", "Early", "Later"],
            "all-day first, then by time"
        );
        assert_eq!(t.next_up.unwrap().title, "Later");
        assert_eq!(t.days[1].date, "2025-01-08");
    }

    #[test]
    fn unsupported_rules_are_counted_not_fatal() {
        let p = parse_ics(&wrap(
            "BEGIN:VEVENT\r\nUID:x\r\nDTSTART:20250106T090000Z\r\nRRULE:FREQ=YEARLY;BYWEEKNO=20\r\nSUMMARY:X\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:y\r\nDTSTART:20250106T090000Z\r\nSUMMARY:Y\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:z\r\nSUMMARY:no start\r\nEND:VEVENT\r\n",
        ));
        assert_eq!(p.skipped, 1);
        assert_eq!(p.events.len(), 1);
    }

    #[test]
    fn webcal_scheme_and_source_ids() {
        assert_eq!(
            normalize_url(" WEBCAL://x.example/a.ics "),
            "https://x.example/a.ics"
        );
        assert_eq!(normalize_url("https://x"), "https://x");
        assert!(valid_source_id("work_1"));
        assert!(!valid_source_id("../x"));
        assert!(!valid_source_id(""));
    }

    #[test]
    fn config_validation() {
        let s: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());
        let bad_tz = CalendarConfig {
            timezone: "Mars/Base".into(),
            ..CalendarConfig::default()
        };
        assert!(CalendarClient::new(bad_tz, s.clone()).is_err());
        let bad_id = CalendarConfig {
            sources: vec![CalendarSource {
                id: "a b".into(),
                ..CalendarSource::default()
            }],
            ..CalendarConfig::default()
        };
        assert!(CalendarClient::new(bad_id, s).is_err());
    }

    const SAMPLE: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:m\r\nDTSTART:20250106T150000Z\r\nDTEND:20250106T160000Z\r\nSUMMARY:Mock\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[tokio::test]
    async fn fetches_caches_and_survives_a_failing_server() {
        let up = Arc::new(AtomicBool::new(true));
        let up2 = up.clone();
        let app = Router::new().route(
            "/cal.ics",
            get(move || {
                let up = up2.clone();
                async move {
                    if up.load(Ordering::SeqCst) {
                        Ok(SAMPLE)
                    } else {
                        Err(StatusCode::INTERNAL_SERVER_ERROR)
                    }
                }
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });

        let store = Arc::new(MemoryStore::default());
        store
            .set(
                &format!("{}main", keys::CALENDAR_URL_PREFIX),
                &format!("http://{addr}/cal.ics"),
            )
            .unwrap();
        let cfg = CalendarConfig {
            enabled: true,
            timezone: "UTC".into(),
            sources: vec![CalendarSource {
                id: "main".into(),
                name: "Main".into(),
                ..CalendarSource::default()
            }],
            ..CalendarConfig::default()
        };
        let now = utc(2025, 1, 6, 12, 0);

        // The default public policy refuses a loopback server.
        let blocked = CalendarClient::new(cfg.clone(), store.clone()).unwrap();
        let t = blocked.poll(now).await;
        assert!(!t.ok);
        assert!(t.error.unwrap().contains("not allowed"));

        let c = CalendarClient::new(cfg, store)
            .unwrap()
            .with_policy(HostPolicy::local());
        let t = c.poll(now).await;
        assert!(t.ok, "{:?}", t.error);
        assert_eq!(t.next_up.as_ref().unwrap().title, "Mock");
        assert_eq!(t.next_up.unwrap().calendar, "Main");

        up.store(false, Ordering::SeqCst);
        c.force_refresh();
        let t = c.poll(now).await;
        assert!(t.ok, "last good events are kept");
        assert!(t.error.unwrap().contains("500"));
        assert_eq!(t.days[0].events.len(), 1);
    }

    #[tokio::test]
    async fn reads_a_local_file() {
        let dir = std::env::temp_dir().join(format!("rd-cal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.ics");
        std::fs::write(&file, SAMPLE).unwrap();
        let cfg = CalendarConfig {
            timezone: "UTC".into(),
            sources: vec![CalendarSource {
                id: "f".into(),
                path: file.to_string_lossy().into_owned(),
                ..CalendarSource::default()
            }],
            ..CalendarConfig::default()
        };
        let c = CalendarClient::new(cfg, Arc::new(MemoryStore::default())).unwrap();
        let t = c.poll(utc(2025, 1, 6, 12, 0)).await;
        assert!(t.ok, "{:?}", t.error);
        assert_eq!(t.days.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

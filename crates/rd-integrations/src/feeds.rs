//! RSS and Atom feeds (M10.6) and OPML import.
//!
//! Feeds are public data fetched through the SSRF-guarded HTTP helper with a size cap. XML is parsed
//! with `quick-xml`, which does not expand entity declarations, so DTD tricks have no effect. Item text
//! is reduced to plain text and only `http` and `https` links are kept: the panel binds both as text.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat, Utc};
use futures_util::future::join_all;
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use serde::{Deserialize, Serialize};

use crate::net::{self, HostPolicy, HttpRequest};
use crate::IntegrationError;

pub const TOPIC_ITEMS: &str = "feeds.items";
pub const MIN_INTERVAL: Duration = Duration::from_secs(60);

const MAX_FEED_BYTES: usize = 2 * 1024 * 1024;
const MAX_ITEMS_PER_FEED: usize = 50;
const MAX_FEEDS: usize = 30;
const MAX_TITLE: usize = 200;
const MAX_SUMMARY: usize = 280;
const MIN_REFRESH_SECS: u64 = 300;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedSource {
    /// Letters, digits, `-` and `_`.
    pub id: String,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedsConfig {
    pub enabled: bool,
    pub feeds: Vec<FeedSource>,
    /// Items in the topic, newest first.
    pub max_items: usize,
    pub refresh_secs: u64,
    pub allowed_hosts: Vec<String>,
    pub allow_private_hosts: bool,
}

impl Default for FeedsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            feeds: Vec::new(),
            max_items: 30,
            refresh_secs: 900,
            allowed_hosts: Vec::new(),
            allow_private_hosts: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedItem {
    pub feed: String,
    pub title: String,
    pub link: Option<String>,
    /// RFC 3339 UTC, when the feed gave a date we could read.
    pub published: Option<String>,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedStatus {
    pub id: String,
    pub title: String,
    pub ok: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FeedsTopic {
    pub ok: bool,
    pub error: Option<String>,
    pub feeds: Vec<FeedStatus>,
    pub items: Vec<FeedItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedFeed {
    pub title: Option<String>,
    pub items: Vec<FeedItem>,
}

// ---------------------------------------------------------------- text helpers

/// Remove tags, decode the few entities that survive XML decoding, collapse whitespace, cut to `max` chars.
fn plain_text(s: &str, max: usize) -> String {
    let mut out = String::with_capacity(s.len().min(max * 2));
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > max {
        let cut: String = collapsed.chars().take(max.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    } else {
        collapsed
    }
}

fn safe_link(s: &str) -> Option<String> {
    let t = s.trim();
    let lower = t.get(..8).unwrap_or(t).to_ascii_lowercase();
    ((lower.starts_with("http://") || lower.starts_with("https://"))
        && t.len() <= 2048
        && !t.contains(char::is_whitespace))
    .then(|| t.to_owned())
}

fn parse_date(s: &str) -> Option<String> {
    let s = s.trim();
    let d = DateTime::parse_from_rfc3339(s)
        .or_else(|_| DateTime::parse_from_rfc2822(s))
        .ok()?;
    Some(
        d.with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Secs, true),
    )
}

fn local_name(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.rsplit(':').next().unwrap_or("").to_ascii_lowercase()
}

fn attr(e: &BytesStart<'_>, key: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| local_name(a.key.as_ref()) == key)
        .map(|a| String::from_utf8_lossy(&a.value).into_owned())
}

#[derive(Default)]
struct ItemBuilder {
    title: String,
    link: Option<String>,
    atom_link: Option<String>,
    date: Option<String>,
    updated: Option<String>,
    summary: String,
    content: String,
}

// ---------------------------------------------------------------- feed parsing

/// Parse RSS 2.0, RSS 1.0 (RDF) or Atom. `feed_id` is copied into each item.
pub fn parse_feed(xml: &str, feed_id: &str) -> Result<ParsedFeed, IntegrationError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().check_end_names = false;
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut item: Option<ItemBuilder> = None;
    let mut out = ParsedFeed::default();
    let mut root_seen = false;

    loop {
        match reader.read_event() {
            Err(e) => {
                // Keep what was read before the error when it is a truncated feed.
                if root_seen && !out.items.is_empty() {
                    break;
                }
                return Err(IntegrationError::Parse(format!("feed xml: {e}")));
            }
            Ok(Event::Eof) => break,
            Ok(Event::Start(e)) => {
                let name = local_name(e.name().as_ref());
                if !root_seen {
                    if !matches!(name.as_str(), "rss" | "feed" | "rdf") {
                        return Err(IntegrationError::Parse("not an RSS or Atom feed".into()));
                    }
                    root_seen = true;
                }
                if matches!(name.as_str(), "item" | "entry") {
                    item = Some(ItemBuilder::default());
                }
                if name == "link" {
                    if let Some(it) = item.as_mut() {
                        let rel = attr(&e, "rel");
                        if let (Some(h), true) = (
                            attr(&e, "href"),
                            rel.as_deref().is_none_or(|r| r == "alternate"),
                        ) {
                            it.atom_link.get_or_insert(h);
                        }
                    }
                }
                text.clear();
                stack.push(name);
            }
            Ok(Event::Empty(e)) => {
                let name = local_name(e.name().as_ref());
                if !root_seen {
                    return Err(IntegrationError::Parse("not an RSS or Atom feed".into()));
                }
                if name == "link" {
                    if let Some(it) = item.as_mut() {
                        let rel = attr(&e, "rel");
                        if let (Some(h), true) = (
                            attr(&e, "href"),
                            rel.as_deref().is_none_or(|r| r == "alternate"),
                        ) {
                            it.atom_link.get_or_insert(h);
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                let s = t.unescape().map_or_else(
                    |_| String::from_utf8_lossy(&t).into_owned(),
                    std::borrow::Cow::into_owned,
                );
                if text.len() < 64 * 1024 {
                    text.push_str(&s);
                }
            }
            Ok(Event::CData(c)) => {
                if text.len() < 64 * 1024 {
                    text.push_str(&String::from_utf8_lossy(&c.into_inner()));
                }
            }
            Ok(Event::End(e)) => {
                let name = local_name(e.name().as_ref());
                let value = std::mem::take(&mut text);
                let parent = stack
                    .len()
                    .checked_sub(2)
                    .and_then(|i| stack.get(i))
                    .cloned()
                    .unwrap_or_default();
                stack.pop();
                match (&mut item, name.as_str()) {
                    (Some(it), "item" | "entry") => {
                        let done = std::mem::take(it);
                        item = None;
                        if out.items.len() < MAX_ITEMS_PER_FEED {
                            let body = if done.summary.is_empty() {
                                &done.content
                            } else {
                                &done.summary
                            };
                            let summary = plain_text(body, MAX_SUMMARY);
                            out.items.push(FeedItem {
                                feed: feed_id.to_owned(),
                                title: {
                                    let t = plain_text(&done.title, MAX_TITLE);
                                    if t.is_empty() {
                                        "(untitled)".into()
                                    } else {
                                        t
                                    }
                                },
                                link: done
                                    .link
                                    .as_deref()
                                    .or(done.atom_link.as_deref())
                                    .and_then(safe_link),
                                published: done
                                    .date
                                    .as_deref()
                                    .or(done.updated.as_deref())
                                    .and_then(parse_date),
                                summary: (!summary.is_empty()).then_some(summary),
                            });
                        }
                    }
                    (Some(it), "title") if parent == "item" || parent == "entry" => {
                        it.title = value
                    }
                    (Some(it), "link") if parent == "item" => {
                        if !value.trim().is_empty() {
                            it.link = Some(value);
                        }
                    }
                    (Some(it), "pubdate" | "published" | "date") => it.date = Some(value),
                    (Some(it), "updated") => it.updated = Some(value),
                    (Some(it), "description" | "summary") => it.summary = value,
                    (Some(it), "encoded" | "content") => it.content = value,
                    (None, "title")
                        if out.title.is_none() && matches!(parent.as_str(), "channel" | "feed") =>
                    {
                        let t = plain_text(&value, MAX_TITLE);
                        if !t.is_empty() {
                            out.title = Some(t);
                        }
                    }
                    _ => {}
                }
            }
            Ok(_) => {}
        }
    }
    if !root_seen {
        return Err(IntegrationError::Parse("not an RSS or Atom feed".into()));
    }
    Ok(out)
}

// ---------------------------------------------------------------- OPML

/// Feeds listed in an OPML file (`<outline xmlUrl="...">`, nested folders allowed).
/// Entries with a non-http(s) URL are dropped. Ids are generated from the position.
pub fn import_opml(xml: &str) -> Result<Vec<FeedSource>, IntegrationError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().check_end_names = false;
    let mut out: Vec<FeedSource> = Vec::new();
    let mut saw_opml = false;
    loop {
        match reader.read_event() {
            Err(e) => return Err(IntegrationError::Parse(format!("opml xml: {e}"))),
            Ok(Event::Eof) => break,
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let name = local_name(e.name().as_ref());
                if name == "opml" {
                    saw_opml = true;
                } else if name == "outline" {
                    let url = attr(&e, "xmlurl").and_then(|u| safe_link(&u));
                    if let Some(url) = url {
                        if out.len() < MAX_FEEDS && !out.iter().any(|f| f.url == url) {
                            let title = attr(&e, "title")
                                .or_else(|| attr(&e, "text"))
                                .unwrap_or_default();
                            out.push(FeedSource {
                                id: format!("feed{}", out.len() + 1),
                                title: plain_text(&title, MAX_TITLE),
                                url,
                            });
                        }
                    }
                }
            }
            Ok(_) => {}
        }
    }
    if !saw_opml {
        return Err(IntegrationError::Parse("not an OPML file".into()));
    }
    Ok(out)
}

// ---------------------------------------------------------------- client

struct Cached {
    title: Option<String>,
    items: Vec<FeedItem>,
    error: Option<String>,
    next_fetch: Option<Instant>,
}

pub struct FeedsClient {
    cfg: FeedsConfig,
    policy: HostPolicy,
    cache: Mutex<HashMap<String, Cached>>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

impl FeedsClient {
    pub fn new(mut cfg: FeedsConfig) -> Result<Self, IntegrationError> {
        if cfg.feeds.len() > MAX_FEEDS {
            return Err(IntegrationError::Config(format!(
                "at most {MAX_FEEDS} feeds"
            )));
        }
        if let Some(f) = cfg
            .feeds
            .iter()
            .find(|f| !valid_id(&f.id) || safe_link(&f.url).is_none())
        {
            return Err(IntegrationError::Config(format!(
                "bad feed entry: {:?}",
                f.id
            )));
        }
        cfg.refresh_secs = cfg.refresh_secs.max(MIN_REFRESH_SECS);
        cfg.max_items = cfg.max_items.clamp(1, 200);
        let policy = HostPolicy {
            allow_private: cfg.allow_private_hosts,
            allowed_hosts: Vec::new(),
        }
        .with_allowed(cfg.allowed_hosts.clone());
        Ok(Self {
            cfg,
            policy,
            cache: Mutex::default(),
        })
    }

    #[cfg(test)]
    fn with_policy(mut self, p: HostPolicy) -> Self {
        self.policy = p;
        self
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Cached>> {
        self.cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    async fn fetch_one(
        &self,
        f: &FeedSource,
    ) -> (Result<ParsedFeed, IntegrationError>, Option<Duration>) {
        let req = HttpRequest {
            max_body: MAX_FEED_BYTES,
            ..HttpRequest::get(&f.url)
        };
        match net::send(&self.policy, &req).await {
            Ok(r) if r.status == 200 => {
                (parse_feed(&String::from_utf8_lossy(&r.body), &f.id), None)
            }
            Ok(r) => (
                Err(IntegrationError::Failed(format!(
                    "server answered HTTP {}",
                    r.status
                ))),
                r.retry_after,
            ),
            Err(e) => (Err(e), None),
        }
    }

    /// Refresh feeds whose time has come (honoring `Retry-After`), keep the last good items on failure.
    pub async fn poll(&self) -> FeedsTopic {
        let due: Vec<&FeedSource> = {
            let cache = self.lock();
            self.cfg
                .feeds
                .iter()
                .filter(|f| {
                    cache
                        .get(&f.id)
                        .and_then(|c| c.next_fetch)
                        .is_none_or(|t| Instant::now() >= t)
                })
                .collect()
        };
        let results = join_all(due.iter().map(|f| self.fetch_one(f))).await;
        {
            let mut cache = self.lock();
            for (f, (res, retry)) in due.iter().zip(results) {
                let entry = cache.entry(f.id.clone()).or_insert(Cached {
                    title: None,
                    items: Vec::new(),
                    error: None,
                    next_fetch: None,
                });
                let base = Duration::from_secs(self.cfg.refresh_secs);
                entry.next_fetch = Some(
                    Instant::now()
                        + retry.map_or(base, |r| r.max(base).min(Duration::from_hours(24))),
                );
                match res {
                    Ok(p) => {
                        entry.title = p.title;
                        entry.items = p.items;
                        entry.error = None;
                    }
                    Err(e) => {
                        tracing::warn!(feed = %f.id, error = %e, "feed refresh failed");
                        entry.error = Some(e.to_string());
                    }
                }
            }
        }
        self.topic()
    }

    fn topic(&self) -> FeedsTopic {
        let cache = self.lock();
        let mut feeds = Vec::new();
        let mut items: Vec<FeedItem> = Vec::new();
        for f in &self.cfg.feeds {
            let c = cache.get(&f.id);
            feeds.push(FeedStatus {
                id: f.id.clone(),
                title: if !f.title.is_empty() {
                    f.title.clone()
                } else {
                    c.and_then(|c| c.title.clone())
                        .unwrap_or_else(|| f.id.clone())
                },
                ok: c.is_some_and(|c| c.error.is_none()),
                error: c.and_then(|c| c.error.clone()),
            });
            if let Some(c) = c {
                items.extend(c.items.iter().cloned());
            }
        }
        // RFC 3339 UTC strings sort chronologically. Undated items go last, in feed order.
        items.sort_by(|a, b| match (&a.published, &b.published) {
            (Some(x), Some(y)) => y.cmp(x),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
        items.truncate(self.cfg.max_items);
        let failed = feeds.iter().filter(|f| !f.ok).count();
        FeedsTopic {
            ok: failed < feeds.len() || feeds.is_empty(),
            error: (failed > 0).then(|| format!("{failed} feed(s) failed")),
            feeds,
            items,
        }
    }
}

/// Convenience for the agent: `Arc` so a source and an action can share one client.
pub type SharedFeeds = Arc<FeedsClient>;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::StatusCode, routing::get, Router};

    const RSS: &str = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:content="http://purl.org/rss/1.0/modules/content/">
 <channel><title>Example &amp; Co</title><link>https://example.com</link>
  <item><title>First post</title><link>https://example.com/1</link>
   <pubDate>Mon, 06 Jan 2025 09:00:00 +0100</pubDate>
   <description><![CDATA[<p>Hello <b>world</b>&nbsp;again</p>]]></description></item>
  <item><title><![CDATA[Second]]></title><link>javascript:alert(1)</link>
   <dc:date>2025-01-07T10:00:00Z</dc:date><description>Plain &lt;i&gt;text&lt;/i&gt;</description></item>
  <item><title>No date</title><link>https://example.com/3</link></item>
 </channel></rss>"#;

    const ATOM: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Atom Blog</title>
 <entry><title>Entry one</title><link rel="self" href="https://x.test/self"/><link rel="alternate" href="https://x.test/1"/>
  <updated>2025-01-05T08:30:00+02:00</updated><summary>Short summary</summary></entry>
 <entry><title>Entry two</title><link href="https://x.test/2"/><published>2025-01-04T00:00:00Z</published>
  <content type="html">&lt;p&gt;Body text&lt;/p&gt;</content></entry></feed>"#;

    #[test]
    fn parses_rss() {
        let f = parse_feed(RSS, "a").unwrap();
        assert_eq!(f.title.as_deref(), Some("Example & Co"));
        assert_eq!(f.items.len(), 3);
        assert_eq!(f.items[0].title, "First post");
        assert_eq!(f.items[0].link.as_deref(), Some("https://example.com/1"));
        assert_eq!(
            f.items[0].published.as_deref(),
            Some("2025-01-06T08:00:00Z")
        );
        assert_eq!(f.items[0].summary.as_deref(), Some("Hello world again"));
        assert_eq!(f.items[1].link, None, "javascript: links are dropped");
        assert_eq!(
            f.items[1].published.as_deref(),
            Some("2025-01-07T10:00:00Z")
        );
        assert_eq!(f.items[1].summary.as_deref(), Some("Plain text"));
        assert_eq!(f.items[2].published, None);
        assert_eq!(f.items[0].feed, "a");
    }

    #[test]
    fn parses_atom() {
        let f = parse_feed(ATOM, "b").unwrap();
        assert_eq!(f.title.as_deref(), Some("Atom Blog"));
        assert_eq!(f.items.len(), 2);
        assert_eq!(f.items[0].link.as_deref(), Some("https://x.test/1"));
        assert_eq!(
            f.items[0].published.as_deref(),
            Some("2025-01-05T06:30:00Z")
        );
        assert_eq!(f.items[1].link.as_deref(), Some("https://x.test/2"));
        assert_eq!(f.items[1].summary.as_deref(), Some("Body text"));
    }

    #[test]
    fn rejects_non_feeds_and_survives_entities() {
        assert!(parse_feed("<html><body>hi</body></html>", "x").is_err());
        assert!(parse_feed("not xml at all", "x").is_err());
        // A DTD with entity declarations is not expanded.
        let evil = r#"<!DOCTYPE rss [<!ENTITY a "AAAA">]><rss><channel><item><title>&a;</title></item></channel></rss>"#;
        let f = parse_feed(evil, "x").unwrap();
        assert!(!f.items[0].title.contains("AAAA"));
    }

    #[test]
    fn truncated_feed_keeps_complete_items() {
        let cut = &RSS[..RSS.find("<item><title><![CDATA[Second").unwrap()];
        let f = parse_feed(&format!("{cut}<item><title>half"), "x").unwrap();
        assert_eq!(f.items.len(), 1);
    }

    #[test]
    fn plain_text_and_links() {
        assert_eq!(plain_text("<p>a</p><p>b   c</p>", 50), "a b c");
        assert_eq!(plain_text(&"x".repeat(500), 10).chars().count(), 10);
        assert!(safe_link("https://a.b/c").is_some());
        assert!(safe_link("HTTP://a.b").is_some());
        assert!(safe_link("data:text/html,x").is_none());
        assert!(safe_link("https://a b").is_none());
        assert!(safe_link("").is_none());
    }

    #[test]
    fn imports_opml() {
        let opml = r#"<opml version="2.0"><head/><body>
          <outline text="News"><outline type="rss" text="A" title="Feed A" xmlUrl="https://a.test/rss"/>
          <outline type="rss" text="B" xmlUrl="https://b.test/atom"/></outline>
          <outline type="rss" text="Dup" xmlUrl="https://a.test/rss"/>
          <outline type="rss" text="Bad" xmlUrl="file:///etc/passwd"/>
          <outline text="Folder only"/></body></opml>"#;
        let f = import_opml(opml).unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(
            (f[0].id.as_str(), f[0].title.as_str(), f[0].url.as_str()),
            ("feed1", "Feed A", "https://a.test/rss")
        );
        assert_eq!(f[1].title, "B");
        assert!(import_opml("<rss/>").is_err());
        // Ids from OPML pass the config validation.
        assert!(FeedsClient::new(FeedsConfig {
            feeds: f,
            ..FeedsConfig::default()
        })
        .is_ok());
    }

    #[test]
    fn config_validation() {
        let bad = |url: &str, id: &str| {
            FeedsClient::new(FeedsConfig {
                feeds: vec![FeedSource {
                    id: id.into(),
                    title: String::new(),
                    url: url.into(),
                }],
                ..FeedsConfig::default()
            })
            .is_err()
        };
        assert!(bad("ftp://x/y", "a"));
        assert!(bad("https://x/y", "a b"));
        assert!(!bad("https://x/y", "a"));
    }

    #[tokio::test]
    async fn polls_merges_sorts_and_keeps_last_good() {
        let app = Router::new()
            .route("/rss", get(|| async { RSS }))
            .route("/atom", get(|| async { ATOM }))
            .route("/down", get(|| async { StatusCode::SERVICE_UNAVAILABLE }));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });

        let feed = |id: &str, path: &str| FeedSource {
            id: id.into(),
            title: String::new(),
            url: format!("http://{addr}{path}"),
        };
        let cfg = FeedsConfig {
            feeds: vec![feed("r", "/rss"), feed("a", "/atom"), feed("d", "/down")],
            max_items: 4,
            ..FeedsConfig::default()
        };

        // Public policy refuses the loopback server.
        let blocked = FeedsClient::new(cfg.clone()).unwrap();
        let t = blocked.poll().await;
        assert!(!t.ok);
        assert!(t.feeds.iter().all(|f| !f.ok));

        let c = FeedsClient::new(cfg)
            .unwrap()
            .with_policy(HostPolicy::local());
        let t = c.poll().await;
        assert!(t.ok);
        assert_eq!(t.error.as_deref(), Some("1 feed(s) failed"));
        assert_eq!(t.items.len(), 4);
        let titles: Vec<&str> = t.items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles, ["Second", "First post", "Entry one", "Entry two"]);
        assert_eq!(t.feeds[0].title, "Example & Co");
        assert!(t.feeds[2].error.as_ref().unwrap().contains("503"));

        // A second poll before the refresh time does not fetch again and keeps the data.
        let again = c.poll().await;
        assert_eq!(again, t);
    }
}

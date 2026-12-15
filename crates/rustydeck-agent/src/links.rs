//! Links of integration items (`link.open`, docs/topics-m10.md).
//!
//! The phone never sends a URL. Before an integration payload is published, [`prepare`] gives every item a stable
//! `id`, moves its URL into a private table (`url` and `link` are removed from the payload) and marks the item
//! `linked: true`. The `link.open` action then looks the id up in the table of the last published payload of that
//! topic, accepts only `http` and `https`, and opens it on the PC through [`LinkOpener`].

use std::collections::HashMap;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const ACTION_OPEN: &str = "link.open";
/// The topics whose items can be opened.
pub const TOPICS: [&str; 3] = ["github.state", "feeds.items", "calendar.agenda"];
const MAX_URL: usize = 2048;

/// Item id to URL for one topic, from its last published payload.
pub type LinkTable = HashMap<String, String>;

/// Opens a link on this PC. The default uses the OS shell; tests record the calls.
pub trait LinkOpener: Send + Sync {
    fn open(&self, url: &str) -> Result<(), String>;
}

/// The default browser. Windows: `ShellExecuteW` with the URL as the file argument. Elsewhere: `xdg-open` or `open`
/// started without a shell, the URL as one argument.
pub struct SystemOpener;

impl LinkOpener for SystemOpener {
    fn open(&self, url: &str) -> Result<(), String> {
        if !is_http_url(url) {
            return Err("only http and https links can be opened".into());
        }
        #[cfg(windows)]
        {
            rd_platform_windows::shell::open_url(url).map_err(|e| e.to_string())
        }
        #[cfg(not(windows))]
        {
            let program = if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            };
            std::process::Command::new(program)
                .arg(url)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("cannot start {program}: {e}"))
        }
    }
}

/// `http://` or `https://`, a host, no spaces or control characters, bounded length.
pub fn is_http_url(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    let rest = l
        .strip_prefix("https://")
        .or_else(|| l.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty() && !r.starts_with(['/', '?', '#']))
        && u.len() <= MAX_URL
        && !u.bytes().any(|b| b.is_ascii_control() || b == b' ')
}

fn short_hash(parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p.as_bytes());
        h.update([0]);
    }
    h.finalize()[..6].iter().fold(String::new(), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// Take the URL out of one item object, give it an id and say whether it can be opened.
fn take(item: &mut Value, url_key: &str, id: String, table: &mut LinkTable) {
    let Some(obj) = item.as_object_mut() else {
        return;
    };
    let url = match obj.remove(url_key) {
        Some(Value::String(s)) if is_http_url(&s) => Some(s),
        _ => None,
    };
    // Never leave a URL under the other usual key either.
    obj.remove("url");
    obj.remove("link");
    obj.insert("linked".into(), Value::Bool(url.is_some()));
    if let Some(u) = url {
        table.entry(id.clone()).or_insert(u);
    }
    obj.insert("id".into(), Value::String(id));
}

fn each(payload: &mut Value, key: &str, mut f: impl FnMut(&mut Value)) {
    if let Some(list) = payload.get_mut(key).and_then(Value::as_array_mut) {
        list.iter_mut().for_each(&mut f);
    }
}

/// Rewrite `payload` for the phone and return the private link table. Other topics are left alone.
pub fn prepare(topic: &str, payload: &mut Value) -> LinkTable {
    let mut table = LinkTable::new();
    match topic {
        "github.state" => {
            for key in ["review_requests", "my_prs"] {
                each(payload, key, |i| {
                    let id = format!(
                        "pr:{}#{}",
                        text(i, "repo"),
                        i["number"].as_u64().unwrap_or(0)
                    );
                    take(i, "url", id, &mut table);
                });
            }
            each(payload, "ci", |i| {
                let id = format!(
                    "ci:{}:{}:{}",
                    text(i, "repo"),
                    text(i, "workflow"),
                    text(i, "branch")
                );
                take(i, "url", id, &mut table);
            });
        }
        "feeds.items" => each(payload, "items", |i| {
            let id = format!(
                "item:{}",
                short_hash(&[text(i, "feed"), text(i, "link"), text(i, "title")])
            );
            take(i, "link", id, &mut table);
        }),
        "calendar.agenda" => {
            let mut event = |e: &mut Value| {
                let id = format!(
                    "ev:{}",
                    short_hash(&[text(e, "calendar"), text(e, "uid"), text(e, "start")])
                );
                // An event without a URL property may still carry a link as its location.
                if e.get("url").is_none_or(Value::is_null) && is_http_url(text(e, "location")) {
                    let loc = e["location"].clone();
                    e["url"] = loc;
                }
                take(e, "url", id, &mut table);
            };
            if let Some(days) = payload.get_mut("days").and_then(Value::as_array_mut) {
                for d in days {
                    each(d, "events", &mut event);
                }
            }
            if let Some(n) = payload.get_mut("next_up").filter(|n| n.is_object()) {
                event(n);
            }
        }
        _ => {}
    }
    table
}

/// Validate `link.open` arguments and find the URL in the table of the last payload.
pub fn resolve<S: std::hash::BuildHasher>(
    args: &Value,
    tables: &HashMap<String, LinkTable, S>,
) -> Result<String, crate::actions::ActionError> {
    use crate::actions::ActionError::{InvalidArgs, NotAvailable};
    let topic = args
        .get("topic")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !TOPICS.contains(&topic) {
        return Err(InvalidArgs(format!(
            "args.topic must be one of {}",
            TOPICS.join(", ")
        )));
    }
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 300)
        .ok_or_else(|| InvalidArgs("args.id must be an item id".into()))?;
    let table = tables
        .get(topic)
        .ok_or_else(|| NotAvailable(format!("{topic} has not been published yet")))?;
    let url = table
        .get(id)
        .ok_or_else(|| InvalidArgs("that item has no link (it may have left the list)".into()))?;
    // The table only ever holds checked URLs; check again at the point of use.
    if !is_http_url(url) {
        return Err(InvalidArgs(
            "only http and https links can be opened".into(),
        ));
    }
    Ok(url.clone())
}

pub fn action_spec() -> crate::actions::ActionSpec {
    crate::actions::ActionSpec {
        id: ACTION_OPEN.into(),
        label: None,
        // `confirm` is the lowest risk the registry allows for a visible side effect on the PC (a window opens),
        // the same floor as launching a program. The URL never comes from the phone, and the rate limit is 4 per s.
        risk: crate::actions::Risk::Confirm,
        kind: "link".into(),
        enabled: None,
        max_per_sec: Some(4),
        options: json!(null),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_urls_pass() {
        assert!(is_http_url("https://github.com/o/r/pull/1"));
        assert!(is_http_url("HTTP://example.com"));
        for bad in [
            "javascript:alert(1)",
            "file:///C:/Windows/win.ini",
            "ftp://x/y",
            "https://",
            "https:///x",
            "https://a b",
            "https://a\r\nb",
            "calc.exe",
            "",
        ] {
            assert!(!is_http_url(bad), "{bad}");
        }
        assert!(!is_http_url(&format!("https://x/{}", "a".repeat(2100))));
    }

    #[test]
    fn resolve_accepts_only_published_web_ids() {
        let mut tables = HashMap::new();
        let mut gh = LinkTable::new();
        gh.insert("pr:o/r#1".into(), "https://github.com/o/r/pull/1".into());
        // Even a poisoned table cannot make a non-web URL open.
        gh.insert("pr:o/r#2".into(), "file:///C:/Windows/win.ini".into());
        tables.insert("github.state".to_owned(), gh);
        let ok = resolve(&json!({"topic": "github.state", "id": "pr:o/r#1"}), &tables);
        assert_eq!(ok.unwrap(), "https://github.com/o/r/pull/1");
        for args in [
            json!({"topic": "github.state", "id": "pr:o/r#2"}),
            json!({"topic": "github.state", "id": "pr:o/r#3"}),
            json!({"topic": "github.state", "id": "https://evil.example"}),
            json!({"topic": "github.state"}),
            json!({"topic": "sys.cpu", "id": "pr:o/r#1"}),
            json!({"id": "pr:o/r#1"}),
            json!({"topic": "github.state", "id": 5}),
        ] {
            assert!(resolve(&args, &tables).is_err(), "{args}");
        }
        let none = resolve(&json!({"topic": "feeds.items", "id": "x"}), &tables);
        assert!(matches!(
            none,
            Err(crate::actions::ActionError::NotAvailable(_))
        ));
    }

    #[test]
    fn github_urls_move_into_the_table() {
        let mut p = json!({"ok": true, "review_requests": [
            {"repo": "o/r", "number": 42, "title": "t", "url": "https://github.com/o/r/pull/42"},
            {"repo": "o/r", "number": 43, "title": "bad", "url": "javascript:alert(1)"}],
            "ci": [{"repo": "o/r", "workflow": "CI", "branch": "main", "url": "https://github.com/o/r/actions/runs/1"}]});
        let t = prepare("github.state", &mut p);
        assert_eq!(t["pr:o/r#42"], "https://github.com/o/r/pull/42");
        assert_eq!(t["ci:o/r:CI:main"], "https://github.com/o/r/actions/runs/1");
        assert!(!t.contains_key("pr:o/r#43"));
        assert_eq!(p["review_requests"][0]["id"], "pr:o/r#42");
        assert_eq!(p["review_requests"][0]["linked"], true);
        assert_eq!(p["review_requests"][1]["linked"], false);
        assert!(!p.to_string().contains("http"), "{p}");
    }

    #[test]
    fn feed_ids_are_stable_and_links_are_removed() {
        let item = json!({"feed": "f", "title": "T", "link": "https://example.com/1"});
        let mut a = json!({"items": [item.clone()]});
        let mut b = json!({"items": [item]});
        let ta = prepare("feeds.items", &mut a);
        let tb = prepare("feeds.items", &mut b);
        assert_eq!(a["items"][0]["id"], b["items"][0]["id"]);
        assert_eq!(ta, tb);
        assert!(a["items"][0].get("link").is_none());
    }

    #[test]
    fn calendar_uses_the_url_or_a_web_location() {
        let mut p = json!({"days": [{"date": "2026-01-06", "events": [
            {"uid": "a", "calendar": "W", "start": "s", "location": "https://meet.example.com/x", "url": null},
            {"uid": "b", "calendar": "W", "start": "s", "location": "Room 4", "url": null}]}],
            "next_up": {"uid": "a", "calendar": "W", "start": "s", "location": "https://meet.example.com/x", "url": null}});
        let t = prepare("calendar.agenda", &mut p);
        assert_eq!(t.len(), 1);
        assert_eq!(p["days"][0]["events"][0]["linked"], true);
        assert_eq!(p["days"][0]["events"][1]["linked"], false);
        assert_eq!(p["next_up"]["id"], p["days"][0]["events"][0]["id"]);
    }
}

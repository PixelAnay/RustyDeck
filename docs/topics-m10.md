# M10 integration topics and actions

Payloads published by the `rd-integrations` crate (`crates/rd-integrations`). Field names are `snake_case`.
The hub diffs each value and sends merge patches, so payloads hold no timestamps or counters that change on every poll.
All strings from outside (titles, names, payloads) are untrusted: bind them as text only.

Every integration is off until configured (`integrations.toml`, `enabled = true`). Secrets live in the OS keyring
under the keys listed below and are never part of any payload. When a poll fails the payload keeps `ok: false` and an
`error` string the panel can show. Unknown values are `null`, never `0`.

| Topic | Min interval | Module | Demand source |
|---|---|---|---|
| `ha.entities` | 2 s | `ha` | widgets using Home Assistant |
| `mqtt.values` | event (push) | `mqtt` | widgets using MQTT |
| `obs.state` | 1 s | `obs` | widgets using OBS |
| `github.state` | 60 s | `github` | widgets using GitHub |
| `calendar.agenda` | 30 s | `calendar` | agenda and next-up widgets |
| `feeds.items` | 60 s (feeds refresh every 15 min or more) | `feeds` | feed widgets |

## `ha.entities`

```json
{
  "ok": true,
  "error": null,
  "entities": [
    { "id": "light.desk", "name": "Desk lamp", "domain": "light", "state": "on", "on": true,
      "unit": null, "device_class": null, "can_toggle": true },
    { "id": "sensor.room_temp", "name": "Room", "domain": "sensor", "state": "21.5", "on": null,
      "unit": "°C", "device_class": "temperature", "can_toggle": false }
  ]
}
```

- Only entity ids listed in `home_assistant.entities` appear, in that order. A listed entity Home Assistant does not
  know has `state: "unavailable"`.
- `on` is `true` or `false` for on/off style states (`on`, `off`, `open`, `closed`, `locked`, `unlocked`, `playing`,
  `paused` ...), otherwise `null`.
- Keyring: `integrations.ha.token` (long-lived access token). Config: `home_assistant.base_url`, `home_assistant.entities`.

Action `ha.toggle` (risk `system`): `{ "entity_id": "light.desk", "mode": "toggle" }`. `mode` is `toggle`, `on` or `off`
(default `toggle`). The id must be in the configured list. The agent picks the service from the domain; scenes, scripts
and buttons only run (`on`), locks need an explicit `on` (lock) or `off` (unlock), other domains return `invalid_args`.

## `mqtt.values`

```json
{ "connected": true, "error": null, "values": { "sensors/temp": "21.5", "home/door": "open" } }
```

- Last payload per topic that matches a configured `mqtt.subscribe` filter. Payloads are lossy UTF-8, cut at 512 bytes.
  At most 200 topics are tracked.
- Keyring: `integrations.mqtt.password`. Config: `mqtt.host`, `port`, `tls`, `client_id`, `username`, `subscribe`, `publishes`.

Action `mqtt.publish` (risk `system`): `{ "id": "lamp" }`. `id` names an entry of `mqtt.publishes`
(`{ id, label, topic, payload, retain }`); the topic and payload are defined on the PC. Unknown id: `invalid_args`.
No connection: `not_available`. The publish list is also what the editor shows as buttons.

## `obs.state`

```json
{ "connected": true, "error": null, "scenes": ["Game", "Chat"], "current_scene": "Game",
  "recording": true, "record_paused": false, "streaming": false }
```

- When OBS is not running: `connected: false`, `error` set, `scenes: []`, other fields `null`.
- Scenes are in dock order. Keyring: `integrations.obs.password` (only when OBS has authentication on).
  Config: `obs.host` (default `127.0.0.1`), `obs.port` (default 4455).

Actions: `obs.setScene` `{ "scene": "Chat" }` (risk `safe`; the scene must be in the last `scenes` list),
`obs.record` `{ "mode": "toggle" | "start" | "stop" }` (risk `system`), `obs.stream` `{ "mode": ... }` (risk `system`,
because starting goes live; the panel should ask for a confirm).

## `github.state`

```json
{
  "ok": true, "error": null,
  "review_requests": [ { "repo": "o/r", "number": 42, "title": "Fix it", "author": "ann",
                         "url": "https://github.com/o/r/pull/42", "draft": false, "updated": "2026-01-02T03:04:05Z" } ],
  "my_prs": [],
  "ci": [ { "repo": "o/r", "workflow": "CI", "branch": "main", "state": "failing",
            "url": "https://github.com/o/r/actions/runs/1", "created": "2026-01-02T03:04:05Z" } ]
}
```

- `ci[].state` is `running`, `passing`, `failing`, `cancelled` or `unknown`. One entry per workflow and branch (the newest
  run), for the repositories in `github.repos`.
- `ok` is true when at least one query worked; `error` lists the parts that failed ("gh is not logged in: run `gh auth login`").
- Read-only: no actions. Needs the `gh` CLI (`github.gh_path` overrides the path). No keyring entry: `gh` holds the login.
- Open links through the agent's open-link action by URL id, never as a raw `href` from the panel.

## `calendar.agenda`

```json
{
  "ok": true, "error": null,
  "days": [ { "date": "2026-01-06", "events": [
    { "uid": "a1", "title": "Standup", "location": "Room 4", "calendar": "Work", "all_day": false,
      "start": "2026-01-06T08:00:00Z", "end": "2026-01-06T08:30:00Z" },
    { "uid": "h1", "title": "Holiday", "location": null, "calendar": "Home", "all_day": true,
      "start": "2026-01-10", "end": "2026-01-12" } ] } ],
  "next_up": { "uid": "a1", "title": "Standup", "location": "Room 4", "calendar": "Work", "all_day": false,
               "start": "2026-01-06T08:00:00Z", "end": "2026-01-06T08:30:00Z" }
}
```

- `days` start at today (in `calendar.timezone`, default the PC zone) and cover `days_ahead` days (1 to 60, default 7).
  Only days with events appear. Within a day: all-day events first, then by start time.
- Timed `start` and `end` are RFC 3339 UTC: convert to the display zone in the panel. All-day `start` is a date and
  `end` is the first day after the event (exclusive). An event that started earlier and still runs is listed on today.
- `next_up` is the first timed event that has not ended. It does not carry "minutes left": compute it from `start` in the
  panel so the topic does not change every minute.
- Recurring events are expanded (RFC 5545 `RRULE`, `EXDATE`, `RDATE`, `RECURRENCE-ID` overrides, `STATUS:CANCELLED`).
  Events with an unsupported rule (`BYWEEKNO`, `SECONDLY`) are skipped and counted in `error`.
- At most 100 events per payload. Sources refresh every `refresh_secs` (minimum 60, default 900) and keep the last good
  data when a download fails.
- Keyring: `integrations.calendar.url.<source id>` holds each calendar URL (a `webcal://` link works). A source with
  `path` set reads a local `.ics` file instead. Config: `calendar.sources` (`{ id, name, color, path }`),
  `days_ahead`, `timezone`, `allowed_hosts`, `allow_private_hosts`.

## `feeds.items`

```json
{
  "ok": true, "error": null,
  "feeds": [ { "id": "feed1", "title": "Example", "ok": true, "error": null } ],
  "items": [ { "feed": "feed1", "title": "First post", "link": "https://example.com/1",
               "published": "2026-01-06T08:00:00Z", "summary": "Hello world again" } ]
}
```

- Items from all feeds, newest first, at most `feeds.max_items` (default 30). Undated items go last.
- `link` is only ever `http(s)`; `summary` is plain text cut at 280 characters; `published` is RFC 3339 UTC or `null`.
- A failing feed keeps its last good items and shows `ok: false` in `feeds`. A `Retry-After` from the server is honored.
- OPML import: `rd_integrations::feeds::import_opml(xml)` returns `[ { id, title, url } ]` ready to store in `feeds.feeds`
  (the editor calls it on a file the user picks; entries with non-http(s) URLs are dropped).

## Config summary (`integrations.toml`)

```toml
[home_assistant]
enabled = true
base_url = "http://homeassistant.local:8123"
entities = ["light.desk", "sensor.room_temp"]

[mqtt]
enabled = true
host = "192.168.1.5"
subscribe = ["sensors/#"]
[[mqtt.publishes]]
id = "lamp"
label = "Lamp"
topic = "cmd/lamp"
payload = "ON"

[obs]
enabled = true

[github]
enabled = true
repos = ["PixelAnay/RustyDeck"]

[calendar]
enabled = true
timezone = "Europe/Berlin"
[[calendar.sources]]
id = "work"
name = "Work"

[feeds]
enabled = true
[[feeds.feeds]]
id = "blog"
url = "https://example.com/feed.xml"
```

## Host rules (SSRF guard)

| Integration | Hosts it may contact |
|---|---|
| Home Assistant | only the host in `base_url` (private addresses allowed), no redirects |
| MQTT | only `mqtt.host` (private addresses allowed) |
| OBS | only `obs.host` (private addresses allowed) |
| GitHub | none (the `gh` program connects) |
| Calendar, Feeds | public hosts only, optionally narrowed by `allowed_hosts`. Loopback, private, link-local, CGNAT and unique-local addresses (also IPv4-mapped) are refused unless `allow_private_hosts = true`. At most 3 redirects, each checked again |

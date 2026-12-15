# Weather topics (Open-Meteo)

Source: `crates/rustydeck-agent/src/weather.rs`. No API key. Off until you turn it on.

## Config section `weather`

File `weather.toml`, read and written through `/api/config/weather` like the other sections.

```toml
schema = 1
enabled = true

[place]
name = "Oslo"
lat = 59.91
lon = 10.75
```

| Key | Rule |
|---|---|
| `enabled` | bool, default `false` |
| `place.name` | 1 to 80 characters. Shown as the widget label |
| `place.lat` | number from -90 to 90 |
| `place.lon` | number from -180 to 180 |

A save that breaks a rule is refused with 400 and a sentence. `enabled = true` without a place is allowed and counts as not set up. The settings apply at once, with no restart.

## Topics

Both are published only while a panel shows a weather or forecast widget, fetched at once and then every 10 minutes (one request answers both topics). While off or with no place, the topics are `gone` with reason `needs_setup`. In `--demo` they carry fake data and no request is made. If the first fetch fails the reason is `offline`; the agent retries after 60 seconds, or after the server's `Retry-After` (up to 1 hour). After a failure that follows a good fetch, the last value stays and `weather.now.stale` is `true`.

### `weather.now`

```json
{"tempC": 18.5, "condition": "partly", "place": "Oslo", "highC": 21.0, "lowC": 12.3, "stale": false, "asOf": 1710068400000}
```

`condition` is `clear`, `partly`, `cloudy` or `rain`, or `null` for a code with no icon. WMO fog and snow codes map to `cloudy`. Unknown numbers are `null`. `highC` and `lowC` are today's. `asOf` is unix milliseconds.

### `weather.forecast`

```json
{"place": "Oslo", "days": [{"at": 1710068400000, "highC": 21.0, "lowC": 12.3, "condition": "partly"}]}
```

Up to 7 days. `at` is noon at the place, in unix milliseconds.

## `GET /api/weather/search?q=<text>`

Local listener only, with the local session or bearer token. `q` is 2 to 80 plain characters (400 otherwise). At most 10 searches per 10 seconds (429). Answers a list of up to 8 places, or `[]`:

```json
[{"name": "Oslo", "region": "Oslo", "country": "Norway", "lat": 59.91, "lon": 10.75}]
```

`region` and `country` are `null` when unknown. 502 means Open-Meteo could not be reached. Search works while weather is off: it is something you start, and the typed text is the only thing sent.

## Network

Only `api.open-meteo.com` (forecast) and `geocoding-api.open-meteo.com` (search), through the shared HTTP helper (host allow-list, public addresses only, 256 KB body cap, no redirects). See PRIVACY.md.

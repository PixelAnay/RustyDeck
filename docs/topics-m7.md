# Automation: topics and REST (M7.1 to M7.3)

For the panel, editor and widget work. Source: `crates/rustydeck-agent/src/automation/`, `crates/rd-rules/`.

## Hub topics

All topics are JSON merge-patch topics like any other. Arrays are replaced whole.

### `push.<key>` (key: `[a-z0-9._-]{1,64}`, max 500 keys)
```json
{ "value": 21.5, "title": "Living room", "sub": "humidity 40 %", "unit": "C", "icon": "thermo",
  "level": "info|ok|warn|error|crit", "progress": 0-100, "items": [ ... up to 50 ],
  "updatedMs": 1700000000000, "expiresMs": 1700000060000 }
```
- Only `value` and `updatedMs` always exist. `value` may be a number, bool, text, list or object (4 KB).
- When `ttl` runs out the topic becomes `{value: null, expired: true, updatedMs}`. After `DELETE` it becomes
  `{value: null, deleted: true, updatedMs}`. Treat `value: null` as "no value".
- Saved in `state/push.json`, restored on start.

### `events`
`{ "seq": 41, "items": [ {"seq": 41, "kind": "notify|page|refresh|night", "data": {...}, "ts": ms} ] }`
Ring of the last 50 events. A client keeps the highest `seq` it handled and processes only newer items, so a
reconnect or a coalesced patch never replays old toasts. (The wire `evt` message is not used: events ride on this
topic so every session, USB or Wi-Fi, gets them through the normal snapshot and patch path.)

| kind | data |
|---|---|
| `notify` | `{title, text, level, sound, vibrate, seconds, wake, inbox, page?}` (normalised, see below) |
| `page` | `{page: "<id>|next|prev|back", countdown: seconds}` (`back` = return to the page shown before) |
| `refresh` | `null` (reload the layout and data) |
| `night` | `{on: bool}` (a rule switched night mode) |

### `notify`
Same shape as `events` but only `kind: "notify"` items (last 20). Subscribe to this one for toasts.

### `inbox`
`{ "count": n, "items": [ {"id": "n41", "ts": ms, "title", "text", "level", "sound", "vibrate", "seconds", "wake", "page?"} ] }`
Newest first, max 100, saved in `state/inbox.json`. A notification with `inbox: false` skips it.

### `rules.state`
```json
{ "paused": false, "pausedUntil": null | ms,
  "rules": [ {"id", "name", "enabled", "active", "pending", "lastFiredMs", "sentence"} ],
  "errors": { "<ruleId>": "last action failure" } }
```
`pending` = the condition holds but `for` has not elapsed. `sentence` is a plain English fallback.

## Notification body (`POST /api/notify`, `notify` rule action)
`{ title (required, 120), text (500), level, sound, vibrate, seconds (1-120, default 5), wake, page, inbox }`
- `sound`: `ding|chime|pop|alert|soft|none` or `upload:<id>`.
- `vibrate`: `none|short|long|double|sos` or a list of up to 10 durations (0-2000 ms).
- Unknown fields are dropped; anything invalid is a 400 with `{error}`.

## REST

Webhook calls. Loopback: `/api/...`. Wi-Fi: `/hook/...` (same paths after the prefix). Body max 16 KB. Every
reply is `{ok: true}` (notify and goto add `seq`) or `{error}`.

| Call | Body |
|---|---|
| `POST /api/push/<key>` | plain text or number (`21.5`, `on`), or JSON `{value, title, sub, unit, icon, level, progress, items, ttl}` |
| `DELETE /api/push/<key>` | none; 404 when the key is unknown |
| `POST /api/notify` | notification body |
| `POST /api/goto/<page\|next\|prev>` | none |
| `POST /api/refresh` | none |

Auth:
- Loopback: open to local programs by default (BLUEPRINT 10.3). With `requireKey` it needs the webhook key
  (`Authorization: Bearer wh_...`) or the local session or local token.
- Wi-Fi `/hook/*`: does not exist (404) until `lanEnabled` is on, then needs the webhook key. 30 requests per second,
  10 bad keys lock it for 60 s (429). Wi-Fi listener itself must be on.

Editor calls (loopback, local session or token required):

| Call | Body and reply |
|---|---|
| `GET /api/webhooks` | `{requireKey, keySet, lanEnabled, values: [{key, value, updatedAt, updatedMs, title?, ...}]}` newest first. Never contains the key |
| `PUT /api/webhooks` | `{lanEnabled?, requireKey?}`; replies like GET |
| `POST /api/webhooks/key` | creates or replaces the key; replies `{key: "wh_..."}` once. Only a SHA-256 hash is stored |
| `GET /api/inbox` | same as the `inbox` topic |
| `POST /api/inbox/dismiss` | `{id}`; 404 for an unknown id |
| `POST /api/inbox/clear` | none |
| `POST /api/rules/pause` | `{minutes}`; `0` resumes. Held in memory (a restart resumes rules), also shown in `rules.state` |
| `POST /api/rules/<id>/test` | `{run?: bool}` -> `{wouldFire, conditions: [bool\|null], ran, errors}`. `null` = a topic the condition needs has no value yet. `run: true` also runs the rule's actions once (a real run) |

Rules file: `GET/PUT /api/config/rules` (If-Match as for every section). A PUT with an invalid rule is a 400 with the
reason; a file edited by hand that does not parse keeps the previous rules running.
- TOML cannot store `null`: omit `pausedUntil` instead of sending `null`.

## Rules file (`rules.toml`)

Accepted spellings (the editor's camelCase and the plain snake_case):
```toml
schema = 1
paused_until = 0                  # or pausedUntil, epoch ms

[[rules]]
id = "cpu-hot"                    # letters, digits . _ -
name = "CPU hot"
enabled = true
mode = "all"                      # all | any: how a `when` list is joined
for = 15                          # or forSecs: the condition must hold this long
cooldown = 300                    # or cooldownSecs: min time between fires
while_active = true               # or whileActive: undo when the condition ends
priority = 0                      # higher runs first
days = ["mon", "tue"]             # optional
hours = { from = "22:00", to = "06:00" }   # optional, wraps midnight, local time

[[rules.when]]                    # flat list joined by `mode`; or `when = { all = [...] }`, any, not (depth 3)
type = "cpu_above"
value = 90

[[rules.then]]
type = "goto_page"
page = "system"                   # editor spelling: text = "system", seconds = 5 (countdown)
```
Max 200 rules, 20 conditions per rule, 10 actions per rule.

### Conditions and the topics they read
Unknown or missing values are never true.

| type | fields | reads |
|---|---|---|
| `cpu_above` | `value` % | `sys.cpu.usage` |
| `cpu_temp_above` | `value` C | `sys.cpu.tempC` |
| `media_playing` | | `media.now.state == "playing"` or `.playing` |
| `app_in_front` | `app` or `text` | `app.front.app` (case-insensitive) |
| `process_running` | `name` or `text` | `proc.list.names` (list) |
| `mic_in_use`, `camera_in_use` | | `sys.privacy.micInUse`, `.cameraInUse` |
| `idle_for` | `seconds`, or `value` in minutes | `input.idle.seconds` |
| `time_between` | `from`, `to` (HH:MM, local) | clock |
| `push_compare` | `key`/`text`, `op` (`gt ge lt le eq ne` or `> >= < <= == !=`), `value`/`compareTo` | `push.<key>.value` (numbers compare numerically, even as text) |
| `push_stale` | `key`/`text`, `seconds`/`value` | `push.<key>.updatedMs`; true when never received |
| `phone_battery_below/above` | `value` % | `phone.battery.level` |
| `session_locked` | | `session.lock.locked` |
| `<plugin>.<name>` (contains a dot) | | topic of that name: a bool, or an object with `active: bool` |

Topics `app.front`, `proc.list`, `input.idle`, `phone.battery` and `session.lock` are the names the rules read. A
source that publishes them must use these shapes. `sys.privacy` carries `micInUse` and `cameraInUse`.

### Actions
| type | fields | undo (when `while_active`) |
|---|---|---|
| `goto_page` | `page`/`text`, `countdown`/`seconds` (0-60) | `goto page "back"` |
| `notify` | `title` (default "RustyDeck"), `text`, `level`, `sound`, `vibrate`, `seconds`, `wake`, `page` | none |
| `set_push` | `key`/`text`, `value` (text "true" or "21.5" becomes a bool or number) | none |
| `run_shortcut` | `id`/`text` (an action id from `actions.toml`), `undo_id` | runs `undo_id` |
| `night_mode` | `on` (default true) | `night_mode` with `on` flipped |
| `plugin_action` | `id`, `args`, `undo_id` | runs `undo_id` |

`run_shortcut` and `plugin_action` go through the action registry like a phone tap, with the registry's limits.
Rules never run `dangerous` actions (they need a hold on the panel).

### Evaluation
Event driven: the rules task subscribes to the topics the enabled rules read (so sources run only while a rule needs
them) and evaluates on every change and once a second (for `for`, hours, staleness). A rule fires once when the
condition has held for `for` seconds and the cooldown has passed, then stays active until the condition ends.
Pause all stops firing and undoes active `while_active` rules.

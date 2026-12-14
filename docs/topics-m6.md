# M6 topics and actions (agent side)

Contract for web workers. All topics are demand-driven: the source runs only while a panel subscribes. A value the OS
does not report is `null`, never `0`. A topic the machine cannot provide is marked unavailable with a reason
(`not_supported` or `not_available`).

Percent values are whole numbers from 0 to 100.

## Topics

### `audio.devices` (every 500 ms at the fastest)

```json
{
  "outputs":  [{"id": "...", "name": "Speakers", "default": true,  "volume": 50, "muted": false}],
  "inputs":   [{"id": "...", "name": "Mic",      "default": true,  "volume": 80, "muted": null}],
  "sessions": [{"id": "s1f2e...", "name": "chrome", "pid": 4120, "volume": 100, "muted": false,
                "peak": 35, "active": true, "system": false}]
}
```

- `sessions` are the apps on the default output device. `peak` is the live output level in steps of 5, `null` if the
  app reports none. `active` is false for an app that is open but silent. `system` marks "System sounds".
- A session `id` is an opaque hash, stable while the session lives. A device `id` is the Windows endpoint id.
- Widgets `audio-mixer`, `app-volume`, `device-volume`, `audio-outputs`, `audio-inputs` read this topic.

### `audio.mic`

```json
{"available": true, "id": "...", "name": "Microphone Array", "volume": 100, "muted": true}
```

With no input device: `{"available": false, "id": null, "name": null, "volume": null, "muted": null}`.
Widget `microphone`.

### `sys.procs` (2 s)

```json
{"count": 312,
 "byCpu": [{"name": "game", "cpu": 21.4, "memBytes": 1234567, "count": 1}],
 "byMem": [{"name": "chrome", "cpu": 3.0, "memBytes": 987654321, "count": 14}]}
```

`cpu` is percent of the whole machine, grouped by program name. The first reading has `cpu: null` and an empty
`byCpu`. At most 8 rows per list. Widget `processes` (and the compact `topprocs` preset).

### `sys.gpu` (2 s)

```json
{"vendor": "nvidia",
 "adapters": [{"name": "NVIDIA GeForce RTX 3070", "load": 37, "vramUsedBytes": 1073741824,
               "vramTotalBytes": 8589934592, "tempC": 52, "powerW": null, "clockMhz": 1500, "fanPct": null}]}
```

NVIDIA only (through `nvidia-smi`). Without it the topic is unavailable with `not_supported`; the `caps` details
explain why. Widget `gpu`.

### `sys.privacy` (2 s)

```json
{"micInUse": false, "cameraInUse": true, "micApps": [], "cameraApps": ["Zoom"]}
```

`micInUse` and `cameraInUse` are `null` when Windows gives no answer. Widget `on-air`.

### `sys.apps` (2 s)

```json
{"foreground": {"name": "chrome", "title": "Inbox"},
 "windows": [{"name": "chrome", "title": "Inbox", "pid": 4120}]}
```

Up to 24 visible top-level windows. `foreground` is `null` when none. Widget `pc-apps`.

### `sys.power` (5 s)

```json
{"onAc": true, "hasBattery": false, "batteryPercent": null, "charging": null, "batterySaver": false,
 "secondsLeft": null}
```

Widget `power`. Idle time and session lock are not reported yet.

### `actions.state`

State of `cycle`, `toggle` and `number` actions, keyed by action id. Only actions that have run appear.

```json
{"t.zoom": {"on": true}, "c.scene": {"index": 2, "count": 3}, "n.fps": {"value": 120}}
```

Before the first run a widget shows its configured default. State resets when the agent restarts.

### `caps`

```json
{"caps": ["media.control", "audio.master", "audio.perApp", "audio.devices", "audio.mic",
          "input.keys", "input.text", "launch.program", "sys.procs", "sys.gpu.nvidia", "sys.privacy",
          "sys.apps", "sys.power"],
 "details": {"audio.perApp": {"available": true, "reason": null},
             "sys.gpu.nvidia": {"available": false, "reason": "Needs an NVIDIA graphics card ..."}}}
```

`details` (real mode only) lists every optional capability with a plain-language `reason` when it is missing. The
editor shows a badge from `available` and the reason as its explanation. `caps` holds only the available names.

## Actions

The phone sends `act` with an action id and `args`. Arguments name something the agent published (an id from
`audio.devices`) or are one typed number or boolean. They are never a command, path or URL. Ids that are not in the
live list are rejected with `not_available`.

### Built-in (no `actions.toml` entry needed)

| Id | Args | Risk |
|---|---|---|
| `audio.session.set` | `{id, value: 0-100}` | safe, 20/s |
| `audio.session.mute` | `{id, value?: bool}` (toggles without `value`) | safe |
| `audio.device.set` | `{id, value: 0-100}` | safe, 20/s |
| `audio.device.mute` | `{id, value?: bool}` | safe |
| `audio.default.set` | `{id}` (all three roles of that device's kind) | confirm |
| `mic.set` | `{value: 0-100}` (default input) | safe, 20/s |
| `mic.mute` | `{value?: bool}` | safe |

`audio.default.set` uses the undocumented `IPolicyConfig` interface, as the Sound control panel does. It has not been
exercised against a real switch yet.

### Shortcut kinds (defined in `actions.toml`, risk at least `confirm`)

`launch`, `keys` and `text` as before. New: `macro`, `cycle`, `toggle`, `number`. A step is one object
`{keys}`, `{text}`, `{delay_ms}` (up to 3000, total up to 3 s) or `{launch: {program, args, cwd}}`; a group is a step
or a list of up to 16 steps. Full examples are in the header of `crates/rustydeck-agent/src/platform/macros.rs`.

| Kind | Options | Phone args |
|---|---|---|
| `macro` | `steps` (a group) | none |
| `cycle` | `steps` (1 to 32 groups); each tap runs the next, wrapping | none |
| `toggle` | `on`, `off` (groups), `initial` (bool) | `value?: bool` sets a state instead of flipping |
| `number` | `min`, `max`, `step`, `steps` (`{value}` in a text step is replaced) | `value: number`, clamped and snapped to the step grid |

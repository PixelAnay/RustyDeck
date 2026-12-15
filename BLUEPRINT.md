# RustyDeck blueprint

The complete technical plan for RustyDeck: what we build, how it is structured, how the parts talk, how it stays secure
and light, which features of the original PhoneBox we carry over, and the ordered TODO list.

Read `AGENTS.md` first for working rules and current status. Read `DESIGN.md` before any UI work.

Research inputs (read-only): `.research/features.md` (full inventory of the original), `.research/architecture.md`
(how the original works), `.research/lessons.md` (its problems and recommendations). Paths like `A/Program.cs` in
those notes point into `phonebox-main/`.

Contents:
1. Vision
2. Goals and non-goals
3. Principles
4. Glossary
5. System overview
6. Repository layout
7. Desktop agent
8. Connections and transports
9. Wire protocol
10. Security model
11. Configuration and storage
12. Panel app
13. Widget system and customization
14. Editor app
15. Android app
16. Plugins
17. Automation: push, notifications, rules
18. Quality: testing, performance, CI, release, i18n, docs
19. Feature parity with PhoneBox
20. TODO list
21. Decision log
22. Risks and open questions

---

## 1. Vision

An old phone on the desk shows what matters about your computer and lets you control it with a touch. RustyDeck does
this with less memory, less battery and less setup than anything else, and lets users change anything: layouts,
themes, widgets and data sources, using plain files and plugins.

What "better than PhoneBox" means, concretely:

| Area | PhoneBox today (from research) | RustyDeck target |
|---|---|---|
| Agent runtime | .NET 10 self-contained, ~50 background services, full state rebuilt every second | Single Rust binary, demand-driven sources, changes pushed only when they happen |
| Stream | SSE with a full state snapshot every second to every client | WebSocket with per-topic subscriptions and JSON merge patches |
| Panel start | ~8.7 MB of JS and 70 locale scripts parsed at every cold start | Small core bundle, widgets lazy-loaded per page, one language file loaded on demand |
| Editor | One 644 KB HTML file, Save + Restart, no undo, canvas not keyboard-operable | Svelte app, instant apply, undo/redo, keyboard canvas, one search |
| Onboarding | None; defaults look broken until configured | First-run flow; default pages that need no setup |
| Widgets | 163 hand-built types, metadata in 3 places | One manifest per widget; shared presets replace near-duplicate widgets |
| Secrets | Plaintext in `config.json` | OS keyring with a 0600-file fallback |
| Plugins | Half built (agent side only) | Sandboxed widget plugins and provider plugins from the start |
| Auth | Hand-kept route allow-lists per port | One router per listener, auth by construction |
| Updates | SHA-256 from the same release | Signed manifests (minisign) with an embedded public key |

## 2. Goals and non-goals

### Goals
- G1. Feature parity with PhoneBox for the features most people use (tiers in section 19), then the long tail as plugins.
- G2. Agent: small binary, low idle memory and CPU, no runtime to install. Budgets in section 18.2.
- G3. Panel: no wasted frames, fast cold start on Android 7 era phones, works on Android 5+ with an updated WebView.
- G4. Setup in under five minutes for a USB phone, with no manual config editing.
- G5. Customization at every level: tokens, themes, fonts, custom CSS, layouts, widget options, custom HTML widgets,
  widget plugins, data provider plugins, webhooks, rules.
- G6. Secure by default: nothing reachable from the network until the user turns it on; pinned TLS; per-device keys.
- G7. Private: no telemetry, no accounts, every outbound connection documented.
- G8. Maintainable by a small team: typed boundaries, generated types, tests on every layer.

### Non-goals (for v1)
- An iOS app. The browser panel covers iPhones and iPads (Safari, home screen web app). An iOS shell may come later.
- A cloud service, account system or remote access relay. Tailscale or the user's own VPN covers remote use.
- Root-only phone features.
- Compatibility with PhoneBox configs or pairings. A one-time importer for PhoneBox layouts is a P2 item.
- An app store release. GitHub releases first; F-Droid is an open question (section 22).

## 3. Principles

1. **Demand-driven.** Nothing runs unless something on a screen needs it.
2. **Push changes, not state.** Send a value only when it changed, only to clients that asked for it.
3. **Typed edges.** Every boundary (wire protocol, config, widget manifest, bridge, plugin API) has one schema that
   generates the types on both sides.
4. **Structural security.** What a listener exposes follows from how its router is built, not from a list kept by hand.
5. **Small core, big edge.** The core does system data, media, actions, layout and connections well. Integrations live
   in plugins that can break without breaking the core.
6. **Honest UI.** Unknown is not zero. Stale data says it is stale. Missing setup says what is missing.
7. **Files the user can read.** Config, layouts, themes and plugins are plain files with comments and a schema.
8. **One way to do a thing.** One HTTP client, one subprocess runner, one scheduler, one widget API.

## 4. Glossary

| Term | Meaning |
|---|---|
| **Agent** | The Rust program on the computer. Collects data, runs actions, serves the editor and the panel. |
| **Panel** | The full-screen UI on the phone (or a browser) that shows pages of widgets. |
| **Editor** | The browser app on the computer where the user builds pages and changes settings. |
| **Shell** | The Kotlin Android app that hosts the panel in a WebView and owns the connection. |
| **Client** | Anything connected to the agent over the wire protocol: a shell, a browser panel, the editor preview. |
| **Device** | A paired client with its own identity and key (a phone, a browser). |
| **Page** | One screen of the panel: a grid with widgets. |
| **Widget** | A unit on a page with a type, a position, a size and options. |
| **Topic** | A named stream of data from the agent, for example `sys.cpu` or `media.now`. |
| **Source** | Agent code that produces one or more topics (a sensor, an integration). |
| **Action** | A named operation the agent can run on request, for example `media.playPause` or `shortcut.run`. |
| **Provider** | A plugin that adds sources and actions to the agent. |
| **Capability** | Something the agent can do on this OS and machine, reported to the UI (for example `audio.perApp`). |

## 5. System overview

```
                     Computer                                              Phone
+---------------------------------------------------------+       +-----------------------------+
|  rustydeck-agent (one process)                          |       |  RustyDeck app (Kotlin)     |
|                                                         |       |                             |
|  Sources ----> Hub (topics, demand, diff) ----+         |  USB  |  Transport (OkHttp WS,      |
|  (sensors,     ^                              |         | adb   |   pinned TLS, failover)     |
|   media,       | demand                       v         |reverse|        |  WebMessagePort    |
|   providers)   |                     Session manager <==========+=======>|                    |
|                |                     (one per client)   | Wi-Fi |  WebView: panel app         |
|  Actions <-----+---------------------  act requests     |  TLS  |  (Svelte, widgets)          |
|  (keys, media, shortcuts, providers)                    |       |  Bridge (battery, screen,   |
|                                                         |       |   haptics, sensors)         |
|  Config store (TOML) + Keyring                          |       +-----------------------------+
|  Rules engine, Push store                               |
|  Listeners: local HTTP | USB TLS | Wi-Fi TLS            |       +-----------------------------+
|  Tray icon                                              |       |  Any browser (browser panel)|
+------------------------+--------------------------------+       |  same panel app, cookie key |
                         | 127.0.0.1                              +-----------------------------+
                 +-------+--------+
                 | Browser: editor |  (Svelte app with live preview iframe of the panel)
                 +----------------+
```

Data flow for one value:
1. The panel shows a CPU tile. It subscribes to `sys.cpu` with `every: 1000`.
2. The hub marks `sys.cpu` as demanded. The system source starts sampling at 1 Hz.
3. Each sample goes to the hub. The hub compares it with the last value per topic, builds a merge patch, and sends it
   to every session subscribed to `sys.cpu`.
4. The shell receives the frame and passes it to the WebView through a message port. The panel store applies the patch.
   Only the CPU tile re-renders.
5. When no client shows a CPU widget any more, the demand drops to zero and the source stops.

## 6. Repository layout

```
C:\Code\PhoneBox\
  AGENTS.md  BLUEPRINT.md  DESIGN.md  README.md  LICENSE  PRIVACY.md  SECURITY.md  CHANGELOG.md
  Cargo.toml                      workspace, shared lints and profile (LTO, strip, panic=abort in release)
  rust-toolchain.toml             pinned stable toolchain
  crates/
    rustydeck-agent/              binary: startup, wiring, CLI, tray
    rd-core/                      shared types: TopicId, ActionId, Capability, errors, clock trait
    rd-protocol/                  wire messages (serde), TS type export, JSON Schema export
    rd-hub/                       topic registry, demand tracking, diffing, sessions, supervisor
    rd-config/                    config schema, TOML load/save, migrations, file watcher, keyring
    rd-server/                    axum routers per listener, auth layers, static file serving
    rd-net/                       TLS (rustls, rcgen), pairing, mDNS, adb supervisor
    rd-util/                      HTTP client, subprocess runner, backoff, rate limiter, caches
    rd-sources-system/            CPU, memory, disks, network, GPU, temps, processes, ping, batteries
    rd-sources-media/             media sessions, artwork, volume, audio devices
    rd-actions/                   action registry, shortcuts, macros, key and text input, launch
    rd-rules/                     rules engine
    rd-push/                      webhook values, notifications, event ring
    rd-plugins/                   plugin store, manifests, provider host (http, command, process)
    rd-update/                    update check, signature verification, self-replace
    rd-platform/                  per-OS adapters behind traits (windows/, linux/, macos/)
  web/
    package.json  pnpm-workspace.yaml  tsconfig.base.json
    packages/
      protocol/                   generated TS types from rd-protocol (do not edit)
      sdk/                        widget SDK: ctx API, manifest types, bridge.ts, i18n, formatting
      ui/                         tokens, themes, Svelte components (DESIGN.md section 9)
      widgets/                    built-in widgets, one folder each: manifest.json, Widget.svelte, i18n/
    apps/
      panel/                      the phone/browser panel (Vite, Chromium 80 target)
      editor/                     the settings and layout editor (Vite, modern target)
  android/
    app/                          Kotlin shell
  plugins/                        first-party plugins (each its own folder, same format as user plugins)
  themes/                         built-in theme token files
  templates/                      page templates (TOML)
  tools/                          dev scripts, syntax gate, contrast check, bridge check, perf scripts
  docs/
    adr/                          architecture decision records (one file per decision)
    PROTOCOL.md  CONFIG.md  WIDGET-SDK.md  PLUGINS.md  THEMES.md  GUIDE.md  DEVELOPMENT.md
  .research/                      research notes (read-only)
  phonebox-main/                  original repo (read-only, in .gitignore)
```

Crate dependency rule: `rustydeck-agent` depends on everything. Library crates depend only on `rd-core`, `rd-util`,
`rd-protocol` and `rd-platform`, never on each other sideways, except `rd-server` which depends on `rd-hub` and
`rd-config`. This keeps compile times low and makes each crate testable alone.

## 7. Desktop agent

### 7.1 Process model
- One process, one tokio multi-thread runtime with 2 worker threads (enough for I/O work; keeps memory low).
- Blocking OS calls (COM, IOKit, sysinfo refresh) run on `spawn_blocking` or a dedicated thread per adapter.
- The tray runs on the main thread (OS requirement on Windows and macOS). The tokio runtime runs on its own threads.
- Single instance: a named lock (Windows named mutex, a lock file on Unix). A second launch opens the editor in the
  browser and exits.
- CLI: `rustydeck-agent [--demo] [--config <dir>] [--port <n>] [--no-tray] [--headless] [--open]`.
  `--headless` binds nothing but loopback and prints a one-time editor link (for servers and containers).

### 7.2 Crates and responsibilities

| Crate | Owns | Key dependencies (verify versions when adding) |
|---|---|---|
| `rustydeck-agent` | `main`, CLI (`clap`), wiring, tray (`tray-icon`, `muda`), startup errors shown to the user | all crates |
| `rd-core` | IDs, `Capability`, `Value` types, `Clock` trait, error enums | `serde`, `thiserror` |
| `rd-protocol` | Every wire message as a Rust type; exports TS types and JSON Schema | `serde`, `ts-rs` or `specta`, `schemars` |
| `rd-hub` | Topic registry, demand counting, last values, diffing (`json-patch` merge), session fan-out, supervisor | `tokio`, `serde_json` |
| `rd-config` | Config types, TOML read/write (`toml_edit` keeps comments), migrations, file watch (`notify`), secrets (`keyring`) | `toml_edit`, `notify`, `keyring`, `directories` |
| `rd-server` | `axum` routers: local, usb, lan-device, lan-browser; WebSocket endpoint; static assets (embedded with `rust-embed`) | `axum`, `tower-http` |
| `rd-net` | TLS server config (`rustls`, `tokio-rustls`), cert generation (`rcgen`), pairing, mDNS (`mdns-sd`), adb supervisor | `rustls`, `rcgen`, `mdns-sd` |
| `rd-util` | Shared HTTP client (`reqwest` with rustls), subprocess runner, backoff, token bucket, on-disk cache | `reqwest`, `tokio` |
| `rd-sources-system` | System metrics | `sysinfo`, `nvml-wrapper` (NVIDIA, loaded at runtime), `surge-ping` or raw ICMP |
| `rd-sources-media` | Now playing, artwork, master volume, audio devices | via `rd-platform` |
| `rd-actions` | Action registry and executors, shortcuts, macros | `enigo` or platform input via `rd-platform` |
| `rd-rules` | Rule model, evaluation, actions | `rd-hub` types only through `rd-core` |
| `rd-push` | Webhook values, notifications, event ring with sequence numbers | |
| `rd-plugins` | Plugin manifests, install, approval, provider host | `zip`, `jsonpath-rust` or similar |
| `rd-update` | Release check, `minisign-verify`, `self-replace`, APK hand-off | `minisign-verify`, `self-replace` |
| `rd-platform` | OS adapters | `windows` (Win32/WinRT), `zbus` (Linux D-Bus), `objc2` family (macOS) |

### 7.3 Runtime: supervisor, sources, demand

**Supervisor.** Every long-running task is registered with the supervisor (`rd-hub::supervisor`). It gets a name, a
restart policy (exponential backoff 1 s to 5 min with jitter), a cancellation token, and a health record (last error,
restarts). The health list is visible in the editor under Settings > Diagnostics. A panic in a task restarts that task
only.

**Source trait.**

```rust
#[async_trait::async_trait]
pub trait Source: Send + Sync + 'static {
    /// Stable id, for logs and diagnostics.
    fn id(&self) -> &'static str;
    /// Topics this source can publish, with their schema id.
    fn topics(&self) -> &[TopicSpec];
    /// Runs while at least one of its topics is demanded. Returns when `ctx.cancelled()`.
    async fn run(&self, ctx: SourceCtx) -> Result<(), SourceError>;
}

pub struct SourceCtx { /* handle to the hub */ }
impl SourceCtx {
    /// Current demand per topic: None = nobody watching, Some(interval) = fastest requested rate.
    pub fn demand(&self, topic: TopicId) -> tokio::sync::watch::Receiver<Option<Duration>>;
    /// Publish a full value; the hub diffs it against the last value.
    pub fn publish(&self, topic: TopicId, value: impl Serialize);
    /// Mark a topic as unavailable with a reason the UI can show.
    pub fn unavailable(&self, topic: TopicId, reason: Unavailable);
    pub fn cancelled(&self) -> CancellationToken;
}
```

- The hub starts a source when the first of its topics gets demand and cancels it a grace period (10 s) after the last
  demand goes away. The grace period avoids churn when the user swipes between pages.
- The demanded rate is the fastest `every` asked by any client, clamped to the topic's minimum interval.
- Exception: **base system metrics** (`sys.cpu`, `sys.mem`, `sys.net`) sample at 1 Hz while any client is connected,
  into a 300-sample ring, so charts have history when a page opens. This is cheap (one `sysinfo` refresh).
- Event sources (media sessions, file watchers, D-Bus signals) do not poll at all. They publish when the OS tells them.

**Hub.** Keeps per topic: last value (`serde_json::Value`), revision number, subscriber set. On publish:
1. If the value equals the last value, drop it (no frame).
2. Otherwise compute an RFC 7386 merge patch against the last value, bump the revision, store the new value.
3. Send `patch` to each subscribed session whose last-seen revision is the previous one; send `snap` to any session
   that is behind (just subscribed or resynced).
4. Sessions are throttled per topic to their requested `every`, coalescing patches in between.

**Sessions.** One per connected client. Holds: device id, subscriptions, outbound queue (bounded; if full, the session
drops queued patches for a topic and sends a fresh `snap` instead, so slow clients never grow memory).

### 7.4 Topics (v1 core)

| Topic | Producer | Kind | Notes |
|---|---|---|---|
| `sys.cpu` | system | sampled | usage %, per-core, frequency, temperature (when known), history ring |
| `sys.mem` | system | sampled | RAM used/total, swap, history |
| `sys.net` | system | sampled | down/up bytes per second per interface and total, history |
| `sys.disk` | system | sampled (30 s) | per-volume used/total, read/write rates (where available) |
| `sys.gpu` | system | demand | per-adapter load, VRAM, temperature, power, clocks, fan |
| `sys.procs` | system | demand (2 s) | top processes by CPU and memory, grouped by app |
| `sys.ping` | system | demand (5 s) | target, latency, average, loss |
| `sys.power` | system | event + sampled | battery (laptops), AC state, idle seconds, session locked |
| `sys.batteries` | system | demand (60 s) | peripheral batteries (P2) |
| `sys.privacy` | system | event | mic in use, camera in use |
| `media.now` | media | event | app, title, artist, album, art id, playing, position, duration, can seek |
| `audio.master` | media | event | volume, muted, can control |
| `audio.devices` | media | demand | outputs, inputs, defaults, per-app sessions (P1 Windows, P2 others) |
| `push.<key>` | push | event | webhook values |
| `events` | push | event | notifications, page switches, refresh, approvals (with `seq`) |
| `layout` | config | event | this device's pages, appearance and theme |
| `settings.public` | config | event | non-secret settings the panel needs (units, clock format, language) |
| `caps` | agent | event | capability list of this machine |
| `rules.state` | rules | event | which rules are active, paused state |
| `agent.status` | agent | event | version, update available, health summary |
| `plugin.<id>.<topic>` | providers | per provider | plugin topics, namespaced |

Topic schemas live in `rd-protocol` and are exported to `web/packages/protocol`.

### 7.5 Actions

```rust
#[async_trait::async_trait]
pub trait ActionHandler: Send + Sync + 'static {
    fn spec(&self) -> &ActionSpec;          // id, args schema, required capability, risk level
    async fn run(&self, req: ActionRequest) -> Result<ActionResult, ActionError>;
}
```

- The registry maps `ActionId` to handlers. Core ids: `media.playPause`, `media.next`, `media.prev`, `media.seek`,
  `media.selectSource`, `audio.setVolume`, `audio.toggleMute`, `audio.setDeviceVolume`, `audio.setAppVolume`,
  `audio.setDefault`, `shortcut.run`, `page.goto` (local to the panel but loggable), `approval.answer`,
  `push.dismiss`, `rules.pause`, `system.lock`, `system.displayOff`, `system.power` (guarded).
- The phone sends an action id and typed args. It never sends a command line, path or URL. A `shortcut.run` names a
  shortcut id defined on the PC; the PC holds what it does.
- Every action has a **risk level**: `safe` (media, volume), `input` (keys, text), `system` (lock, launch apps),
  `dangerous` (power off, kill process, run task). `dangerous` actions are off until the user enables them per
  widget, and need a hold-to-confirm on the panel; the agent checks a single-use nonce issued when the hold starts.
- Rate limits per device: 20 actions per second overall, 4 per second for `shortcut.run` with a value (sliders).
- Results are typed: `ok`, or an error with `code` (`not_available`, `not_allowed`, `invalid_args`, `failed`,
  `timeout`) and a human message.

**Shortcuts** (user-defined on the PC): `{ id, label, icon, color, kind, ... }` where `kind` is one of
`launch` (program or URL with args and working dir), `keys` (chord), `text` (type text), `macro` (steps), `cycle`
(steps through a list), `wake` (Wake-on-LAN), `toggle` (on/off with state from a push key or a capability).
Macro steps: `keys`, `text`, `wait`, `launch`, `shortcut`, `page`, `clipboard.set`, `clipboard.paste`, `if` (on a
push value or a capability), with a 50-step and 60-second cap. Shortcuts may take a number (`min`, `max`, `step`)
substituted as `{value}` into arguments, validated on the PC.

### 7.6 Shared infrastructure (`rd-util`)
- **HTTP client.** One `reqwest::Client` with rustls, 10 s connect / 30 s total timeouts, 4 MB default body cap,
  redirect limit 3 (none for pinned hosts), honors `Retry-After`, per-host backoff, on-disk last-good cache for
  public feeds. SSRF guard for user-entered URLs: block loopback, link-local and private ranges unless the integration
  is explicitly local (Home Assistant, printers), covering IPv4, IPv6 and IPv4-mapped IPv6.
- **Subprocess runner.** `run(cmd, args, Options { timeout, max_output, env, cwd })`: never through a shell, kills the
  whole process tree on timeout (Windows job object, Unix process group), decodes output as UTF-8 with lossy
  fallback, captures stderr for diagnostics. Long-lived helpers use `spawn_helper` with restart policy.
- **Scheduler helpers.** `every(interval, jitter)` tied to demand; no ad-hoc sleep loops.
- **Clock trait** for testable time.

### 7.7 Platform adapters (`rd-platform`)

Each adapter is a trait with one implementation per OS, chosen at compile time with `cfg`. Missing support returns
`Unavailable::NotSupported` and is reported as a capability, so the UI can hide or explain it.

| Trait | Windows | Linux | macOS |
|---|---|---|---|
| `SystemExtra` (temps, GPU, power) | PDH, D3DKMT, NVML; CPU temperature through LibreHardwareMonitor HTTP if the user runs it (opt-in) | hwmon, RAPL, amdgpu/i915 sysfs, NVML | SMC via IOKit, IOAccelerator |
| `MediaSessions` | WinRT `GlobalSystemMediaTransportControlsSessionManager` (event-driven) | MPRIS over D-Bus with `zbus` (signals, no `playerctl` polling) | MediaRemote through a small long-lived helper (risk, section 22) with `nowplaying-cli` fallback |
| `Volume` | Core Audio `IAudioEndpointVolume` | PipeWire/Pulse via `libpulse` bindings or `wpctl` helper | CoreAudio |
| `AudioMixer` (per-app, devices) | Core Audio sessions, `IPolicyConfig` for defaults | Pulse/PipeWire | not supported in v1 |
| `Input` (keys, text, mouse) | `SendInput` | X11 XTest; Wayland through `ydotool`/portal (capability flagged) | CGEvent (needs Accessibility permission) |
| `Launcher` | `ShellExecuteW` | `xdg-open`, `.desktop` files | `open` / NSWorkspace |
| `Session` (lock, idle, display off) | `LockWorkStation`, idle via `GetLastInputInfo`, WTS session events | logind via D-Bus | IOKit idle, `pmset` |
| `Privacy` (mic/camera in use) | CapabilityAccessManager registry | PipeWire/Pulse source outputs, `/proc` video devices | AVFoundation helper |
| `Tray` | `tray-icon` | none by default (optional AppIndicator later) | `tray-icon` menu bar |
| `Autostart` | Startup shortcut or `HKCU\...\Run` | systemd user unit | LaunchAgent |
| `Notifications` (PC to panel, P2) | UserNotificationListener (needs packaged app, risk) | D-Bus notification monitor | not supported |

### 7.8 Tray and agent UI
- Tray menu: status line (phones connected), **Open editor**, **Pair a phone**, **Pause panels** (night), **Start at
  login** (check), **Quit**. Double-click opens the editor.
- The editor URL carries a one-time local token in the fragment (section 10.3).
- If startup fails (port taken, config unreadable), the agent shows a native message box with the cause and the fix,
  and writes the same text to the log. Never a silent exit.

### 7.9 Logging and diagnostics
- `tracing` with a rolling file appender (`agent.log`, 5 files x 2 MB) and a 500-line in-memory ring for the editor.
- Secrets are wrapped in a `Secret<T>` type whose `Debug` and `Display` print `***`.
- Settings > Diagnostics: versions, OS, connected devices and their transport, supervisor health, recent errors,
  capability list, and a **Copy diagnostics** button that produces a redacted report for bug reports.

### 7.10 Demo mode
`--demo` replaces every source with a simulated one (sine-wave CPU, a fake media session, sample push values,
sample AI sessions) and disables all real actions (they return `ok` and log). Used for UI development, Playwright
tests, screenshots and a public static demo.

## 8. Connections and transports

### 8.1 Listeners

| Listener | Bind | Protocol | Who | Auth | Default |
|---|---|---|---|---|---|
| **Local** | `127.0.0.1:47600` | HTTP | Editor, local scripts, webhooks from this PC | Host/Origin check + local session (section 10.3) | On |
| **USB** | `127.0.0.1:<random>` | HTTPS (pinned) | Phones over `adb reverse` | Per-device key from USB key exchange | On when adb is present |
| **Wi-Fi** | `0.0.0.0:47601` (and `[::]`) | HTTPS (pinned for devices) | Paired phones, browser panels, remote webhooks | Device token, browser cookie, or webhook key | Off |

Ports are configurable. Defaults avoid PhoneBox's 8765/8766 so both can run during migration.

Each listener gets its own `axum::Router` built in `rd-server`. The Wi-Fi listener hosts three routers with separate
auth layers: `device` (phones), `browser` (browser panels), `webhook` (push API). A route only exists on a listener if
it is added to that listener's router in code. The editor API exists only on the local router.

### 8.2 USB link
1. **adb supervisor** (`rd-net::adb`): finds `adb` (config path, PATH, platform-tools in common locations), starts the
   server if needed, and opens a `host:track-devices` connection on `127.0.0.1:5037`. It speaks the adb host protocol
   directly over TCP for device tracking (no polling, no subprocess per check) and uses the subprocess runner only for
   commands that need it (`install`).
2. On a new authorized device: check that the RustyDeck app is installed (`pm path`), run the **key exchange**, then
   set `reverse tcp:47600 tcp:<usbPort>`. Reverse rules are reconciled idempotently: the supervisor lists, removes
   stale rules for our port, adds ours. Per-device quirk flags (for example Android 5/6 `reverse --list` faults) live
   in one table.
3. **Key exchange** (same idea as PhoneBox, proven): the app exposes a ContentProvider readable only with the
   `android.permission.DUMP` permission, which only the adb shell has. The agent verifies the provider belongs to our
   package, reads the app's device key through `adb shell content query`, and writes back the agent's certificate
   fingerprint with `content insert`. The phone now pins the agent's certificate and the agent knows the device key.
4. The phone connects to `wss://127.0.0.1:47600/ws`, which adb forwards to the agent's USB listener.
5. Wake and screen: the supervisor can wake the screen (`input keyevent WAKEUP`) when the PC wakes, if the user enabled
   "Follow the computer".

Why TLS on USB: any app on the phone can reach the phone's own loopback port. TLS plus a key that only adb can read
means only our app can use the tunnel.

### 8.3 Wi-Fi pairing
1. User clicks **Pair a phone over Wi-Fi** in the editor. If Wi-Fi is off, the same click turns it on (no restart: the
   listener starts at runtime).
2. The agent creates a one-time code (128-bit, 5 minutes, 10 attempts) and shows a QR code with
   `rustydeck://pair?v=1&name=<pc>&fp=<sha256>&port=47601&hosts=<ip,ip>&code=<code>` plus a copyable link.
3. The phone scans (or pastes), connects with the fingerprint pinned, shows a **check code** (first 8 hex characters
   of the fingerprint, as `AB12 CD34`) that the editor also shows. The user confirms they match.
4. The phone sends `POST /pair/claim { code, deviceName, deviceKeyPub }`. The agent stores the device and returns a
   **per-device token**. Each device can be renamed, blocked or revoked alone (PhoneBox used one shared token).

### 8.4 Discovery and failover
- The agent advertises `_rustydeck._tcp` over mDNS with its fingerprint (`mdns-sd`), only while Wi-Fi is on. The phone
  uses Android `NsdManager` to find paired PCs when their address changes. A /24 scan is a fallback, off by default.
- The shell keeps an ordered list of routes per PC: USB first, then known Wi-Fi addresses, then mDNS results, then
  Tailscale addresses. It reconnects with exponential backoff (1 s to 60 s, jitter) and re-prefers USB every 60 s when
  on Wi-Fi.
- While the PC is unreachable the shell stops reconnect attempts after a long backoff, keeps the last values on screen
  (marked stale), and can send Wake-on-LAN if the user enabled it.

### 8.5 Tailscale and remote
No Tailscale-specific code. The agent lists Tailscale addresses (100.64.0.0/10 interfaces) among its hosts so pairing
links include them. Docs explain `tailscale serve` for the browser panel. The local listener must never be proxied
to the network; the docs say so in bold.

### 8.6 Browser panel
- Off by default. When on, `https://<pc>:47601/panel/` serves the panel app.
- Pairing: the editor shows a short one-time code (`ABCD-EFGH`, 5 minutes). The browser posts it with a name, the agent
  sets a `__Host-rd-browser` cookie (HttpOnly, Secure, SameSite=Strict) holding a random key; only its SHA-256 is stored.
- The browser connects to the WebSocket with the cookie. Host header must be one of the agent's own addresses or
  configured names (DNS rebinding guard); Origin must match.
- Browser panels get a reduced capability set: no trackpad, no text input, no dangerous actions unless allowed per
  browser.
- The panel adds a web app manifest and uses the Screen Wake Lock API where available.

### 8.7 Multiple computers and phones
- A phone can pair with several PCs. The shell stores each PC (name, fingerprint, routes, token, color) and shows a
  switcher in the panel overview. One PC is active at a time.
- A PC can serve several devices. Each device has its own pages, home page, theme and care settings, or shares a
  layout profile with other devices ("Same as Kitchen tablet").

## 9. Wire protocol

Full spec goes in `docs/PROTOCOL.md`, generated in part from `rd-protocol`. This section is the design.

### 9.1 Transport
- WebSocket at `/ws` on each listener (subprotocol `rustydeck.v1`). Text frames with JSON. Max frame 256 KB.
- The agent sends WebSocket pings every 15 s. A client that hears nothing for 40 s reconnects.
- Binary assets (artwork, icons, fonts, wallpapers, plugin bundles) are plain HTTPS `GET` requests on the same
  listener: `/asset/art/<id>`, `/asset/icon/<id>`, `/asset/font/<id>`, `/asset/plugin/<id>/<version>/<file>`.
  Content-addressed ids so they cache forever.

### 9.2 Envelope

Every message is an object with a type field `t`. Client to agent messages may carry `req` (request id) and get a
`res` with the same `req`.

| `t` | Direction | Purpose |
|---|---|---|
| `hello` | C to A | First message: protocol version, client kind, app version, device info, locale, last event seq |
| `welcome` | A to C | Agent version, session id, capabilities, server time, accepted protocol |
| `sub` | C to A | Subscribe to topics with optional `every` (ms) |
| `unsub` | C to A | Unsubscribe |
| `snap` | A to C | Full value of a topic with revision |
| `patch` | A to C | RFC 7386 merge patch from `base` revision to `rev` |
| `gone` | A to C | Topic unavailable, with reason (`not_supported`, `needs_setup`, `error`, `permission`) |
| `resync` | C to A | Ask for a fresh `snap` (revision gap detected) |
| `act` | C to A | Run an action |
| `res` | A to C | Result of `act` or of any request |
| `evt` | A to C | Event with monotonically increasing `seq` (notifications, page switch, approval) |
| `ack` | C to A | Acknowledge events up to `seq` (so the agent can drop them) |
| `bye` | both | Clean close with reason (`revoked`, `shutdown`, `update`) |

### 9.3 Examples

```json
{"t":"hello","proto":1,"client":{"kind":"android","app":"0.1.0","webview":"120.0.6099","device":"d_7f2c",
 "locale":"en-US","screen":{"w":1520,"h":720,"dpr":2,"orientation":"landscape"}},"lastEvt":40}

{"t":"welcome","proto":1,"agent":"0.1.0","host":"DESKTOP-7","session":"s_91ab","time":1767000000000,
 "caps":["media.control","audio.master","audio.perApp","input.keys","sys.gpu.nvidia"]}

{"t":"sub","req":1,"topics":[{"topic":"sys.cpu","every":1000},{"topic":"media.now"},{"topic":"layout"}]}

{"t":"snap","topic":"sys.cpu","rev":7,"data":{"usage":12.5,"cores":[10,15,9,16],"tempC":48,"history":[11,13,12]}}

{"t":"patch","topic":"sys.cpu","base":7,"rev":8,"data":{"usage":14.0,"cores":[12,18,9,17]}}

{"t":"act","req":17,"action":"media.playPause"}
{"t":"res","req":17,"ok":true}

{"t":"act","req":18,"action":"shortcut.run","args":{"id":"sc_mic_gain","value":40}}
{"t":"res","req":18,"ok":false,"error":{"code":"not_available","message":"No microphone found."}}

{"t":"evt","seq":41,"kind":"notify","data":{"title":"Deploy","text":"Production is live","level":"ok","sound":"ding"}}
```

Rules:
- Arrays in merge patches are replaced whole. Topics with long arrays (history, process lists) keep arrays short or
  use an `append` style field (`"historyAppend":[14.0]`) defined in the topic schema.
- A patch whose `base` does not match the client's revision makes the client send `resync`.
- Events missed while disconnected are replayed from a ring of the last 100 on `hello.lastEvt`. If the ring no longer
  has them, the agent sends `evt` kind `reset` and the client reloads state.
- `proto` versioning: the agent accepts the current and previous version. Additive fields do not bump the version.

### 9.4 HTTP API (outside the socket)

| Route | Listener | Purpose |
|---|---|---|
| `GET /` | local | Editor app |
| `GET /panel/*` | local, wifi-browser | Panel app (local is for the editor preview and a PC-side panel) |
| `GET /ws` | all | WebSocket |
| `GET /asset/*` | all (scoped) | Artwork, icons, fonts, plugin files |
| `GET/PUT /api/config/...` | local | Editor reads and writes config sections (with revision preconditions) |
| `POST /api/pair/*` | local (start), wifi (claim) | Pairing |
| `GET/POST /api/devices/*` | local | List, rename, block, revoke devices |
| `POST /api/push/<key>`, `DELETE /api/push/<key>` | local, wifi-webhook | Webhook values |
| `POST /api/notify` | local, wifi-webhook | Notifications |
| `POST /api/goto/<page>` | local, wifi-webhook | Switch pages |
| `POST /api/run/<shortcut>` | local, wifi-webhook (opt-in) | Run a shortcut from scripts |
| `POST /api/hooks/<provider>/*` | local | AI tool hooks (provider plugins) |
| `GET /api/diagnostics` | local | Redacted diagnostics |
| `GET /app/apk` | usb, wifi-device | Phone app update download |

The editor uses REST for config (simple, cacheable, easy to test) and the WebSocket for live data and preview.
An OpenAPI document is generated from the routes (`utoipa`) into `docs/api/openapi.json`.

## 10. Security model

### 10.1 Trust boundaries
- **Trusted:** the logged-in user and programs running as that user on the PC.
- **Untrusted:** other devices on the network, web pages open in the user's browser (CSRF, DNS rebinding), other apps
  on the phone, plugins until approved, content from integrations (titles, messages, HTML).

### 10.2 Controls

| Threat | Control |
|---|---|
| Network attacker reaches the agent | Wi-Fi listener off by default; when on, only pinned TLS with per-device tokens; editor API never on Wi-Fi |
| Web page in the browser calls the local API (CSRF) | Origin and Sec-Fetch-Site checks; local session cookie SameSite=Strict; state-changing requests need the session |
| DNS rebinding to 127.0.0.1 | Host header must be `127.0.0.1:<port>` or `localhost:<port>` on the local listener |
| Other phone apps use the USB tunnel | TLS + device key readable only through adb (DUMP-guarded provider) |
| Stolen phone | Revoke the device in the editor; tokens are per device |
| Phone asks the PC to run arbitrary commands | Phone sends action ids only; shortcuts defined on the PC; dangerous actions opt-in + hold nonce |
| Malicious integration content (XSS) | Svelte text bindings only; Custom HTML and plugin widgets in sandboxed iframes with CSP `default-src 'none'` |
| SSRF through user URLs | Shared HTTP client guard (section 7.6) |
| Secrets leak | Keyring storage; `Secret<T>` redaction in logs; secrets never in topics, never sent to clients; editor shows "Set" and allows replace or clear only |
| Tampered update | Release manifest signed with minisign; public key embedded in the binary; verify before replace |
| Plugin abuse | Install off by default, review screen with plain-language permissions, hash pinned on approval, changes need re-approval |

### 10.3 Local session (editor)
- On start, the agent creates a random local token, held in memory and in a 0600 file `local-token` (for scripts).
- Tray and CLI open `http://127.0.0.1:47600/#t=<token>`. The editor posts the token once to `/api/session`, which sets
  an HttpOnly, SameSite=Strict cookie, then removes the fragment from the URL.
- Read-only GETs of the editor shell are open on loopback; every `/api` call needs the session cookie or
  `Authorization: Bearer <local-token>`. Webhook routes on loopback (`/api/push`, `/api/notify`, `/api/goto`) are
  keyless by default (local programs are trusted) with a setting to require the webhook key.

### 10.4 TLS
- Agent certificate: ECDSA P-256, self-signed, generated with `rcgen` on first run, private key in the keyring (or a
  0600 file). Fingerprint = SHA-256 of the DER, used as the PC identity.
- Rotation: **Rotate certificate** in the editor re-pins all devices over USB automatically; Wi-Fi-only devices need to
  pair again (the editor says so before rotating).
- Phones pin the leaf fingerprint. No hostname verification (the pin is stronger and addresses change).

### 10.5 Privacy rules
- No telemetry, analytics, crash upload or accounts.
- Every outbound connection is listed in `PRIVACY.md` with what is sent, when, and how to turn it off.
- Default outbound connections in v1: update check (GitHub, daily, can be turned off), weather (Open-Meteo, only while a
  weather widget is on a page), ping target (only while a ping widget or rule needs it).

## 11. Configuration and storage

### 11.1 Locations (via `directories`)
| OS | Config | Data (logs, cache, updates) |
|---|---|---|
| Windows | `%APPDATA%\RustyDeck\` | `%LOCALAPPDATA%\RustyDeck\` |
| Linux | `$XDG_CONFIG_HOME/rustydeck/` | `$XDG_DATA_HOME/rustydeck/` |
| macOS | `~/Library/Application Support/RustyDeck/` | `~/Library/Application Support/RustyDeck/data/` |

### 11.2 Files

```
config/
  settings.toml        general settings (units, language, ports, Wi-Fi on/off, update policy)
  devices.toml         paired devices (no secrets: names, ids, layout profile, care settings)
  layouts/
    <profile>.toml     pages and widgets for one layout profile ("default", "kitchen-tablet")
  actions.toml         shortcuts and macros
  rules.toml           rules
  integrations.toml    non-secret integration settings (addresses, options)
  themes/<name>.toml   user themes (tokens) + optional <name>.css
  fonts/               user fonts
  plugins/<id>/        installed plugins
  state/               agent-managed state (push values, event ring, approvals); not for hand editing
  local-token          0600, local API token for scripts
secrets                in the OS keyring, service "RustyDeck"; fallback: config/secrets.toml with 0600
```

Why several files: a user can share a layout or a theme by copying one file, and a broken rule file does not take the
layouts down. Why TOML: comments, readable by hand, a mature Rust crate (`toml_edit`) that keeps comments and
formatting on save.

### 11.3 Layout format

```toml
schema = 1
home = "home"

[appearance]          # profile-wide; pages and widgets can override
theme = "graphite"
font = "plex-sans"
radius = 10
gap = 8

[[pages]]
id = "home"
title = "Home"

  [[pages.widgets]]
  id = "w1"
  type = "clock"
  at = [0, 0, 6, 4]         # x, y, w, h on the 12 x 6 landscape grid
  portrait = [0, 0, 6, 4]   # optional; auto-packed when missing
  [pages.widgets.options]
  seconds = false
  showDate = true

  [[pages.widgets]]
  id = "w2"
  type = "metric"
  at = [6, 0, 3, 2]
  [pages.widgets.options]
  metric = "sys.cpu.usage"
  style = "tile"            # tile | gauge | chart
```

### 11.4 Rules for config handling
- Every file has `schema = <n>`. `rd-config` runs ordered migrations on load and writes a backup
  (`<file>.bak-v<n>`) before the first migrated save.
- Writes are atomic (write temp, fsync, rename). Each file has a revision (hash of contents). Editor writes carry the
  revision they started from; a mismatch returns `409` and the editor reloads that section.
- The agent watches the config dir. Hand edits apply within a second; a file that fails to parse keeps the last good
  version in memory, and the editor shows the parse error with line and column.
- JSON Schema for every file is generated from Rust types (`schemars`) into `docs/schema/`, so editors like VS Code
  can validate and autocomplete hand edits (via the Even Better TOML extension's schema support).
- Defaults that need nothing: the first-run layout uses only widgets that work without setup (clock, CPU, memory,
  network, now playing, volume). Weather appears only after the user picks a place.

## 12. Panel app

### 12.1 Structure (`web/apps/panel`)
```
src/
  main.ts              boot: pick transport adapter, load theme + language, mount
  transport/
    android.ts         WebMessagePort from the shell (fallback: window callback via evaluateJavascript)
    browser.ts         direct WebSocket with cookie
    preview.ts         postMessage from the editor (config overrides) + local WebSocket for live data
    demo.ts            simulated data for the static demo and tests
  store/
    topics.ts          topic store: apply snap/patch, revision checks, per-topic Svelte stores
    layout.ts          current device layout, page index, orientation
    events.ts          event queue: toasts, approvals, page switches
  shell/               page view, swipe, overview, dots, toasts, approval cards, offline banner, night screen
  grid/                grid math shared with the editor (landscape, portrait, auto-pack)
```

### 12.2 Rendering and battery rules
- Subscriptions follow visibility: the panel subscribes to the topics needed by the current page and its neighbors
  (for smooth swipes), and unsubscribes from the rest after the grace period. The overview screen subscribes to nothing
  live.
- Each widget is a lazy chunk (`import()` per widget type). A page loads only its widget chunks.
- Svelte updates only the DOM nodes bound to changed values. No full layout rebuild on config changes: the layout store
  diffs pages and widgets and mounts, moves or destroys only what changed.
- The clock widget schedules its next update at the next whole second (or minute when seconds are hidden), not on a
  fixed interval.
- When the shell reports the screen off or the app paused, the panel unsubscribes from all live topics except `events`.
- No CSS animations that run continuously. No `backdrop-filter` in built-in themes. Charts draw on a single `<canvas>`
  per widget, redrawn only when data changes.

### 12.3 Compatibility
- Build target `chrome80` (Vite `build.target`, esbuild lowers newer syntax). A CI gate parses the output with a
  Chromium-80-level parser (`es-check` or an acorn config) and fails on newer syntax.
- Needed APIs checked at boot: `ResizeObserver`, `Intl.PluralRules`, `Intl.DateTimeFormat`. Container queries are not
  assumed (Chromium 105+); widgets size with CSS variables set from the measured cell size.
- If boot fails, the shell shows a native error screen with the WebView version and the minimum needed, plus a
  button to open the WebView's store page.

### 12.4 Panel shell features
- Page navigation: swipe, dots (tap opens overview), volume keys (shell), long-press empty space for overview,
  idle return to home page (per page override), page switches from rules and webhooks with a short countdown card
  (Stay / Go now).
- Overview: page thumbnails (rendered labels, not screenshots), PC switcher, quick settings (brightness, night now,
  orientation lock).
- Toasts and notification inbox; approval cards for AI tools (section 16.6).
- Offline banner and stale marking (DESIGN.md section 10).
- Night screen and burn-in shift (DESIGN.md section 12, section 15.5 here).

## 13. Widget system and customization

### 13.1 Manifest (one per widget, the single source of truth)

```json
{
  "type": "metric",
  "version": 1,
  "name": "widget.metric.name",
  "description": "widget.metric.desc",
  "category": "computer",
  "keywords": ["cpu", "ram", "gpu", "temperature", "network"],
  "size": { "default": [3, 2], "min": [2, 1], "max": [12, 6] },
  "needs": { "topics": ["$options.metric"], "capabilities": [], "setup": null, "internet": false },
  "platforms": ["windows", "linux", "macos"],
  "options": [
    { "key": "metric", "type": "select", "label": "widget.metric.opt.metric", "default": "sys.cpu.usage",
      "choices": "$metrics", "basic": true },
    { "key": "style", "type": "segmented", "label": "widget.metric.opt.style", "default": "tile",
      "choices": ["tile", "gauge", "chart"], "basic": true },
    { "key": "warnAt", "type": "number", "label": "widget.metric.opt.warnAt", "unit": "$metricUnit",
      "default": null, "advanced": true }
  ],
  "presets": [
    { "id": "cpu-gauge", "name": "widget.metric.preset.cpuGauge", "options": { "metric": "sys.cpu.usage", "style": "gauge" } }
  ]
}
```

- The editor builds the catalog, search, inspector forms and size rules from manifests.
- The agent validates layouts against manifests (types, option schemas, sizes) on save.
- `needs` drives the "needs setup" state, catalog badges ("Needs an account", "Windows only"), and the topics the panel
  subscribes to.
- **Presets** let one widget cover what PhoneBox did with many near-identical widgets (section 19).

### 13.2 Widget SDK (`web/packages/sdk`)

```ts
export interface WidgetContext<O> {
  options: Readable<O>;                         // current options (reactive)
  size: Readable<{ w: number; h: number; cellPx: number; orientation: 'landscape' | 'portrait' }>;
  topic<T>(id: TopicId, every?: number): Readable<TopicState<T>>;  // { status, value, updatedAt, reason }
  act(action: ActionId, args?: unknown): Promise<ActionResult>;
  t(key: string, vars?: Record<string, unknown>): string;
  fmt: Formatters;                              // number, bytes, percent, temperature, duration, date, relative
  bridge: PhoneBridge | null;                   // null in browser panel and preview
  openSetup(target: string): void;              // opens the editor on a setup card (from the panel: shows a hint)
  attention(on: boolean): void;                 // asks Smart Stack / page dots to surface this widget
}
```

- A built-in widget is a Svelte component that receives `ctx` as a prop. It never imports panel internals.
- `TopicState.status` is one of `loading`, `live`, `stale`, `unavailable`, `error`; the shared `WidgetFrame` component
  renders the non-live states (DESIGN.md section 10) so each widget only draws the live state.

### 13.3 Built-in widget set structure
Widgets are grouped and shared where PhoneBox duplicated:
- **metric** (tile, gauge, chart) covers PhoneBox `stat`, `gauge`, `chart`.
- **action-grid** covers `shortcuts`, `app-dock`, `hotkeys`, `macro-pad`, `project-launcher`, `snippets`,
  `script-pad`, `focus-profile`, `meeting-controls`, `meeting-profile`, `discord-controls` as presets with different
  defaults and filters.
- **audio** widgets share one mixer model: `audio-mixer`, `app-volume`, `device-volume`, `audio-outputs`,
  `audio-inputs`, `microphone`.
- **timer** covers `timer`, `stopwatch`, `countdown`, `meeting-timer` as modes.

### 13.4 Grid
- Landscape 12 x 6, portrait 6 x 12. A widget has `at` (landscape) and optional `portrait`. Missing portrait positions
  are auto-packed in reading order.
- Per-widget `show = "both" | "landscape" | "portrait"`.
- Tablets may use 18 x 8 / 8 x 18 by profile setting.
- **Smart Stack** (`stack`) holds up to 12 widgets in one slot, rotates on an interval or by swipe, and can surface a
  card that calls `attention(true)`.

### 13.5 Customization levels
From simplest to most powerful:
1. **Options** per widget (generated forms).
2. **Appearance** at profile, page and widget level: font, size scale (50 to 200 %), radius, gap, padding, border,
   surface (card, flat, borderless), each with "Inherit".
3. **Themes**: token files (`themes/<name>.toml`) the user can copy and edit in the editor's theme screen or by hand.
4. **Fonts**: upload TTF, OTF or WOFF2 (4 MB cap); the agent serves it to panels.
5. **Custom CSS** per theme (`themes/<name>.css`), loaded after the built-in CSS, with documented stable class names
   and CSS variables. Panel CSP limits `url()` loads to the agent's own assets so CSS cannot leak data.
6. **Custom HTML widget**: sandboxed iframe with the `rustydeck` postMessage API (subscribe to allowed topics, run
   allowed actions, receive options). For quick personal widgets without packaging.
7. **Widget plugins** and **provider plugins** (section 16).
8. **Webhooks and rules** (section 17).
9. **Files**: everything above is plain files with a schema, so power users can script their setup.

## 14. Editor app

### 14.1 Structure (`web/apps/editor`)
- Svelte 5, modern browser target (the editor runs on the PC's browser).
- Routes: `/pages`, `/connections`, `/actions`, `/rules`, `/integrations`, `/appearance`, `/plugins`, `/settings`,
  `/diagnostics`, `/onboarding`.
- Data: REST for config sections with revisions; one WebSocket for live status (devices, capabilities, health) and
  for the preview's live data.

### 14.2 Behavior
- **Instant apply.** Layout and appearance edits are debounced (300 ms) and written; connected panels update live.
  Every applied change is an undo step (gesture-level: one drag is one step). Undo and Redo apply too. The last 20
  saved versions of each layout file are kept in `state/history/` for **Restore**.
- **Canvas.** Drag from the catalog onto the canvas, drag to move, handles to resize, drop on another widget to swap.
  Collision rules shared with the panel (`grid/` package). Keyboard: arrows, Shift+arrows, Delete, Ctrl+D, Enter to
  open the inspector.
- **Live preview.** The canvas is the real panel app in an iframe at the selected device's size, fed overrides through
  `postMessage` (the pattern PhoneBox proved). Device picker switches the preview between paired devices.
- **One search** (`/`): widgets, settings, pages, actions, with word-AND matching, accent folding, and both the UI
  language and English.
- **Needs badges** in the catalog from manifests. Placing a widget that needs setup opens its setup card inline.
- **Generated forms** for widget options, integration settings and plugin settings, from schemas.

### 14.3 Onboarding (first run)
Shown until a device has connected once (the agent persists that fact).
1. **Connect a phone.** USB: live checklist (adb found, phone authorized, app installed, link up) with a fix for each
   failed step and an **Install the app** button. Wi-Fi: one button that turns Wi-Fi on and shows the pairing QR.
   Browser: a code for any browser.
2. **Pick a look.** Three starter layouts that need no setup, plus "Start empty".
3. **Where are you?** Optional city search for weather and sun times (skip keeps weather widgets off).
4. **Done.** The phone shows the layout. A short list of next steps (add a widget, set up media, set up AI tools).

### 14.4 Settings areas
Connections (USB, Wi-Fi, browser panel, devices), Display and care (per device), Actions (shortcuts, macros),
Rules, Integrations (built-in and plugin), Appearance (themes, fonts), Plugins, Updates, Privacy (list of outbound
connections and toggles), Diagnostics, Advanced (raw file view with schema validation).

## 15. Android app

### 15.1 Build
- Kotlin, single module `app`, `minSdk 21`, `targetSdk` = latest stable, `compileSdk` = latest stable.
- Dependencies: `androidx.webkit` (WebMessagePort, asset loader, feature checks), OkHttp 4.x (WebSocket, TLS; supports
  API 21). No AppCompat, no Compose, no coroutines library unless a real need appears (plain threads and executors are
  enough for this shell). Target APK size under 4 MB.
- Package id: `com.projectfuel.rustydeck` (confirmed by the owner; permanent after the first public APK).

### 15.2 Classes

| Area | Classes | Responsibility |
|---|---|---|
| Activity | `PanelActivity` | Hosts the WebView, immersive mode, orientation, keep-screen-on, lifecycle to JS |
| WebView | `PanelWebView`, `AssetRouter` | `WebViewAssetLoader` for bundled panel files; `/agent/asset/*` requests proxied natively with the pin; everything else blocked |
| Transport | `AgentConnection`, `RouteSelector`, `Pinning` | OkHttp WebSocket per active PC, route list and failover, backoff, leaf-pin TrustManager |
| Relay | `JsRelay` | Passes frames to the page through a `WebMessagePort` (androidx.webkit, feature-checked), fallback `evaluateJavascript` |
| Pairing | `PairingStore`, `PairLink`, `QrScanActivity`, `UsbKeyProvider` | Stored PCs (EncryptedSharedPreferences on API 23+, plain private prefs below), link parsing, QR scan via the system camera intent or a minimal scanner, DUMP-guarded provider |
| Bridge | `PanelBridge` | `@JavascriptInterface` methods, each checking a per-launch key; grouped by domain (display, device, haptics, media, apps) |
| Display | `DisplayController`, `NightController`, `BurnInShift` | Brightness, dim, night, standby, light sensor, proximity wake |
| Kiosk | `KioskController` | Screen pinning, optional home-launcher alias, start on boot when home |
| Update | `AppUpdater` | Download APK from the agent, verify hash, hand to `PackageInstaller` |
| Discovery | `NsdDiscovery` | mDNS lookup for paired PCs |
| Health | `RendererGuard`, `SafeGraphics` | `onRenderProcessGone` recovery, software rendering after repeated GPU crashes |

### 15.3 Bridge definition
`web/packages/sdk/src/bridge.ts` is the single definition of bridge methods and callbacks. `tools/check-bridge` parses
the Kotlin `@JavascriptInterface` methods and fails CI if they differ. v1 methods:
`battery()`, `haptic(kind)`, `setBrightness(level)`, `setKeepOn(on)`, `setOrientation(mode)`, `setNight(on)`,
`setPinned(on)`, `setHomeApp(on)`, `setVolumeKeysPaging(on)`, `sensors(subscribe)`, `deviceInfo()`, `pcs()`,
`selectPc(id)`, `pairFromLink(link)`, `startQrScan()`, `wakePc(id)`, `updateApp()`, `openSystemSettings(kind)`.
Callbacks to JS: `onLifecycle(state)`, `onKey(key)`, `onBack()`, `onSensor(kind, value)`, `onUpdate(state)`.

### 15.4 Old Android handling
- Every API above 21 guarded; lint `NewApi` fatal.
- WebView creation wrapped (some Android 5.1 builds throw). Missing or outdated WebView: native screen explaining it.
- `WebMessagePort` needs a WebView feature; fallback path tested in CI on an API 21/24 emulator.

### 15.5 Phone care (shell + panel)
- Keep screen on while the panel is in front (`FLAG_KEEP_SCREEN_ON`).
- Dim after idle (per device), night schedule, night when the room is dark (light sensor), night when the PC is locked
  or unreachable, wave to wake (proximity), always-on clock mode.
- Standby: release the screen when USB power is cut or the agent is gone for N seconds; wake on agent event.
- Burn-in shift of 1 to 4 px every few minutes for OLED and LCD.
- Battery care: reminders when the phone sits at 100 % on USB; rules can switch a smart plug (via a provider) to keep
  50 to 80 %.

## 16. Plugins

### 16.1 Kinds

| Kind | Runs where | Written in | Isolation | Use |
|---|---|---|---|---|
| **Widget plugin** | Panel, in a sandboxed iframe | HTML, CSS, JS (no build needed) | Opaque origin, CSP `default-src 'none'`, message API only | New visuals over existing topics |
| **Declarative provider** | Agent | A manifest (no code) | Agent executes it: HTTP host allow-list, rate limits, secrets injected by the agent | Poll a JSON API and map fields to a topic; publish actions as HTTP calls |
| **Command provider** | Agent | Any program printing JSON | Subprocess runner with timeout and output cap; runs as the user | Wrap a CLI (`gh`, `docker`, custom scripts) |
| **Process provider** | Agent | Any language, JSON-RPC 2.0 over stdio | Separate process, started on demand, killed when not demanded; runs as the user | Stateful integrations (OBS, Discord, AI tool readers, MQTT) |
| **Built-in provider** | Agent | Rust, compiled in behind a cargo feature | In process | Core integrations we maintain |

Honest note for users and docs: command and process providers run with the user's rights. The review screen says so
in plain words. Only widget plugins and declarative providers are sandboxed.

### 16.2 Manifest (`plugin.toml`)

```toml
id = "obs"
name = "OBS Studio"
version = "1.0.0"
api = 1
author = "RustyDeck"
license = "MIT"
description = "Scenes, recording and streaming controls for OBS Studio."

[provider]
kind = "process"
command = "obs-provider"            # resolved inside the plugin folder
platforms = ["windows", "linux", "macos"]

[[provider.topics]]
id = "state"                         # becomes plugin.obs.state
schema = "schemas/state.json"

[[provider.actions]]
id = "setScene"
risk = "system"
args = "schemas/set-scene.json"

[[settings]]
key = "url"
type = "text"
label = "Address"
default = "ws://127.0.0.1:4455"
[[settings]]
key = "password"
type = "secret"
label = "Password"

[permissions]
network = ["127.0.0.1:4455"]         # shown to the user; enforced for declarative providers
reads = []                           # core topics a widget plugin may read, e.g. ["media.now"]

[[widgets]]
type = "obs-scenes"
manifest = "widgets/obs-scenes/manifest.json"
entry = "widgets/obs-scenes/index.html"
```

### 16.3 Lifecycle
- Install from a folder or a `.zip` (size and file count caps, zip-slip and symlink checks) into
  `plugins/.staging/`, validate, then show a review screen: what it reads, what it can do, which hosts it contacts,
  whether it runs code on the PC. Installed disabled. Enable records the content hash.
- Hash mismatch on load (files changed) disables the plugin until re-approved. Updates show a diff of permissions.
- Provider processes start when one of their topics is demanded or an action is called, and stop after the grace
  period. They get settings and secrets over stdio at start, never through environment variables.

### 16.4 Process provider protocol (JSON-RPC 2.0, one JSON object per line)
- Agent to plugin: `initialize { api, settings, secrets, locale }`, `demand { topic, every | null }`,
  `act { id, action, args }`, `shutdown`.
- Plugin to agent: `publish { topic, value }`, `unavailable { topic, reason }`, `log { level, message }`,
  `result { id, ok, error? }`, `notify { title, text, level }`.
- A tiny SDK for Rust, Python and Node (`plugins/sdk-*`) wraps this.

### 16.5 Widget plugin API (inside the iframe)
`rustydeck.on('topic', id, cb)`, `rustydeck.options()`, `rustydeck.act(id, args)` (only declared actions),
`rustydeck.t(key)`, `rustydeck.size()`, `rustydeck.attention(on)`. Messages are size-capped (16 KB) and rate-limited
(20 per second). The Custom HTML widget uses the same API.

### 16.6 First-party plugins (in `plugins/`)
Planned, in order: `ai-claude-code`, `ai-codex` (sessions, quotas, approvals), `home-assistant`, `mqtt`, `obs`,
`github`, `calendar-ics`, `feeds`, `spotify`, `docker`. More in section 19.

AI approvals flow (Claude Code example): the plugin installs a hook in the tool's settings (with backup and an
uninstall button), the hook calls `POST /api/hooks/ai-claude-code/permission` on the local listener and waits; the agent
emits an `approval` event to panels; the user taps Allow or Deny (high-risk requests need a hold); the agent answers
the hook. Timeouts deny by default. Prompt text is shown only if the user turns it on.

## 17. Automation: push, notifications, rules

### 17.1 Push values (webhooks)
- `POST /api/push/<key>` with a plain body (`21.5`) or JSON
  `{ value, title, sub, unit, icon, level, progress, items, ttl }`. Stored in `state/push.json`, max 500 keys,
  keys `[a-z0-9._-]{1,64}`. Each key is a topic `push.<key>`.
- `POST /api/notify { title, text, level, sound, vibrate, seconds, wake, page }` emits an event.
- `POST /api/goto/<page|next|prev>`, `POST /api/refresh`.
- Remote use goes through the Wi-Fi webhook router with a webhook key (separate from device tokens).
- The editor's Webhooks screen shows copy-paste examples for curl, PowerShell and Home Assistant, and the values
  received so far.

### 17.2 Notifications
- Toasts with level color and icon, inbox widget, sounds (5 built-in tones + uploads), vibration patterns, optional
  screen wake.

### 17.3 Rules engine (`rd-rules`)
- Model: `when` (conditions, nested `all` / `any` / `not`, depth 3, 20 conditions max), `for` (lasts N seconds),
  `then` (actions), `while_active` (undo when the condition ends), `cooldown`, `days`, `hours`, `priority`.
- Conditions are typed enums, each bound to topics: `cpu_above`, `cpu_temp_above`, `media_playing`,
  `app_in_front`, `process_running`, `mic_in_use`, `camera_in_use`, `idle_for`, `time_between`, `push_compare`,
  `push_stale`, `phone_battery_below/above`, `session_locked`, plus plugin-defined conditions (for example
  `ai.session_waiting`, `github.ci_failed`, `calendar.event_soon`).
- Actions: `goto_page` (with countdown), `notify`, `set_push`, `run_shortcut`, `night_mode`, `plugin_action`.
- Evaluation is event-driven: a rule subscribes to the topics its conditions need (demand like any client), and
  re-evaluates when one changes; a 1 s timer handles `for` durations.
- Each rule shows a plain-language sentence in the editor ("When CPU is above 90 % for 15 s, show page System").
  A **Test** button simulates it. **Pause all for 1 hour** in the panel overview.

## 18. Quality: testing, performance, CI, release, i18n, docs

### 18.1 Testing

| Layer | Tool | What |
|---|---|---|
| Rust units | `cargo test`, `insta` snapshots | Hub diffing, config migrations, protocol serde, rules, parsers with recorded fixtures |
| Rust integration | `tokio::test` + real axum server on random ports | Auth per listener (every route on every listener: allowed or 401/404), WebSocket flows, pairing |
| Platform adapters | Per-OS CI jobs | Smoke tests that adapters return plausible values or `NotSupported` |
| Web units | Vitest | Store patching, grid math, formatters, i18n |
| Web components | Vitest + `@testing-library/svelte` | Widget states (loading, live, stale, needs setup, error) |
| E2E | Playwright against `rustydeck-agent --demo` | Editor flows (onboarding, add widget, undo, rules), panel rendering, contrast, keyboard |
| Panel compatibility | Syntax gate + Android emulator API 24 in CI | Panel boots and renders the home page in an old WebView |
| Android units | JUnit + Robolectric | Pair link parsing, route selection, pinning, bridge key checks, update state |
| Security | Integration tests + `cargo audit` + `cargo deny` | Route exposure table, dependency advisories, licenses |

### 18.2 Performance and battery budgets
These are targets. Each must be measured with the script in `tools/perf/` and the result recorded in
`docs/PERFORMANCE.md` before a release. Unmeasured numbers are reported as "not measured".

| Metric | Target |
|---|---|
| Agent binary size (release, stripped) | 15 MB or less per platform |
| Agent memory, no clients | 20 MB RSS or less |
| Agent memory, one panel on the home page | 35 MB RSS or less |
| Agent CPU, no clients | 0.1 % of one core or less (average over 5 min) |
| Agent CPU, one panel on the home page | 1 % of one core or less |
| Wire traffic, home page | 1 KB/s or less on average |
| Panel core JS (gzip) | 120 KB or less, plus widget chunks |
| Panel CSS (gzip) | 20 KB or less |
| Panel cold start to first page (Android 7 mid-range phone) | 1.5 s or less |
| Panel idle frames (nothing changing) | 0 per second |
| APK size | 4 MB or less |

### 18.3 CI (GitHub Actions)
- `rust`: fmt, clippy, test on Windows, Linux, macOS; `cargo deny`; release build size check.
- `web`: install, check (svelte-check, eslint, syntax gate), Vitest, build, bundle size check, Playwright with the demo
  agent, contrast check over theme tokens.
- `android`: lint, unit tests, assemble; emulator smoke test on API 24 (weekly and on release branches).
- `bridge`: Kotlin vs `bridge.ts` method check.
- All actions pinned by commit SHA. Dependabot or Renovate for Cargo, npm, Gradle and actions.

### 18.4 Release and packaging
- Version from one place: the workspace `Cargo.toml` version; a script writes it into `package.json` files and
  Gradle (`versionName`, `versionCode` derived).
- Artifacts per release: agent for `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`,
  `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`; Windows installer; Linux `.tar.gz`
  (keeps the exec bit) and later `.deb`; macOS `.dmg`; Android APK; `SHA256SUMS`; `SHA256SUMS.minisig`.
- Candidate tool: `cargo-dist` for building and installers (evaluate in M11; fall back to a custom workflow).
- Windows code signing: apply to SignPath Foundation (free for open source) as PhoneBox did. macOS: notarization needs
  an Apple Developer account (cost decision for the owner). APK: release key from CI secrets; the build fails if it is
  missing (no silent debug-key fallback).
- Install paths: Windows installer per user, no admin. Linux `curl | sh` script that verifies checksums and signature,
  plus a systemd user unit. macOS dmg with a menu bar app.

### 18.5 Updates
- Agent checks GitHub releases daily (opt-out). It downloads `SHA256SUMS` and its `.minisig`, verifies the signature
  with the embedded public key, then downloads and verifies the platform archive, then swaps itself with
  `self-replace` and restarts. Never automatic without the user's setting.
- Phone app: USB phones update through `adb install -r` (with signature match check first). Wi-Fi phones download the
  APK from the agent (`/app/apk`) and use `PackageInstaller`.
- Agent and app tolerate one protocol version apart, so updating one side first does not break the panel.

### 18.6 Internationalization
- English source strings in `i18n/en.json` per package with keys and a short context note per key.
- One language file loaded at boot (JSON, lazy). Plurals via `Intl.PluralRules`. Dates and numbers via `Intl`.
- RTL via logical CSS properties and `dir` on the root.
- CI checks: every key used exists in `en.json`; missing translations fall back to English and are counted.
- Languages beyond English come from contributors; no machine translation committed without review.

### 18.7 Documentation
- User: `README.md`, `docs/GUIDE.md` (setup, editor, widgets, actions, rules, care), `docs/THEMES.md`,
  `PRIVACY.md`, `SECURITY.md`.
- Developer: `docs/DEVELOPMENT.md`, `docs/PROTOCOL.md`, `docs/CONFIG.md` + generated schemas, `docs/WIDGET-SDK.md`,
  `docs/PLUGINS.md`, `docs/adr/`.
- Docs ship with the feature, in the same change.

## 19. Feature parity with PhoneBox

Tier legend:
- **P0** MVP (first usable build, milestones M1 to M4)
- **P1** v1.0
- **P2** v1.x
- **P3** later
- **PL1 / PL2 / PL3** first-party plugin, at the same horizon as P1 / P2 / P3
- **=X** covered by built-in widget or preset X
- **N** not planned (reason given)

Details of every original widget (what it shows, sources, limits) are in `.research/features.md` section 1.

### 19.1 Widgets (all 163 PhoneBox widget types)

**System monitoring**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `stat` | P0 | =metric (tile) |
| `gauge` | P0 | =metric (gauge) |
| `chart` | P0 | =metric (chart, multi-series) |
| `meters` | P0 | `meters` (RAM, swap, VRAM, disks, uptime) |
| `gpu` | P1 | `gpu` |
| `topprocs` | P1 | `processes` (compact preset) |
| `processes` | P1 | `processes` (end process is a dangerous action, opt-in) |
| `batteries` | P2 | `peripheral-batteries` |
| `onair` | P1 | `on-air` |
| `computer-time` | P2 | `app-time` |
| `volume` | P0 | `volume` |
| `command` | P1 | =command provider + `value` widget |
| `chargecare` | P2 | `battery-care` |
| `battery` | P1 | `phone-battery` |

**AI coding**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `quotas` | PL1 | `ai-quotas` (Claude Code, Codex first) |
| `codexbar` | PL2 | =ai-quotas with a CodexBar provider |
| `quotaring` | PL1 | =ai-quotas (ring preset) |
| `sessions` | PL1 | `ai-sessions` |
| `llama-swap` | PL3 | `llama-swap` plugin |
| `hermes-office` | N | Niche tool; possible community plugin |
| `pet` | PL3 | `pet` plugin with user sprite folders |

**Media**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `media` | P0 | `now-playing` |
| `lyrics` | PL2 | `lyrics` plugin (LRCLIB) |
| `spectrum` | P3 | `spectrum` (audio capture is heavy; demand-driven) |
| `media-remote` | P1 | =now-playing (remote preset with source picker) |
| `media-sources` | P1 | =now-playing (source list preset) |
| `media-seek` | P1 | =now-playing (seek bar option) |
| `media-modes` | P1 | =now-playing (shuffle/repeat option) |
| `media-sleep` | P2 | `sleep-timer` |
| `media-queue` | PL2 | `spotify` plugin |
| `media-favorites` | PL2 | `spotify` plugin |
| `spotify-library` | PL2 | `spotify` plugin |
| `playlists` | PL2 | `spotify` plugin |
| `plex-queue` | PL3 | `plex` plugin |
| `plex-playlists` | PL3 | `plex` plugin |
| `phone-queue` | P3 | Phone media session queue (needs notification access) |
| `radio` | P2 | `radio` |
| `soundboard` | P2 | `soundboard` |
| `pc-listen` | P3 | PC audio to phone |
| `equalizer` | PL3 | Linux PipeWire plugin |
| `jellyfin` | PL2 | `jellyfin` plugin |

**Control Deck and actions**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `shortcuts` | P0 | `action-grid` |
| `button` | P0 | =action-grid (single large key preset) |
| `trackpad` | P2 | `trackpad` (separate low-latency socket channel) |
| `dictate` | P3 | `dictation` |
| `app-console` | P3 | `app-console` (Windows) |
| `clipboard` | P2 | `clipboard-history` (opt-in recording) |
| `apps` | P1 | `pc-apps` |
| `steam-library` | PL2 | `game-library` plugin |
| `audio-mixer` | P1 | `audio-mixer` (Windows P1, Linux P2) |
| `app-volume` | P1 | =audio-mixer (single app preset) |
| `device-volume` | P1 | =audio-mixer (single device preset) |
| `audio-balance` | P3 | =audio-mixer option |
| `audio-meter` | P2 | `audio-levels` |
| `panic-mute` | P1 | =action-grid built-in action `audio.muteAll` |
| `mics-camera-off` | P2 | =action-grid built-in action |
| `microphone` | P1 | `microphone` |
| `audio-inputs` | P1 | =audio-mixer (inputs preset) |
| `audio-outputs` | P1 | =audio-mixer (outputs preset) |
| `push-to-talk` | P2 | `push-to-talk` (lease-based) |
| `audio-profiles` | P2 | `audio-profiles` |
| `audio-ducking` | P3 | rule action |
| `audio-routing` | P3 | `audio-routing` |
| `external-mixer` | PL3 | `voicemeeter` plugin |
| `brightness` | P2 | `display-brightness` (DDC/CI) |
| `power-plans` | P3 | `power-plans` (Windows) |
| `desktops` | P3 | `virtual-desktops` (Windows) |
| `system-keys` | P1 | =action-grid built-in actions (lock, displays off) |
| `power-controls` | P1 | `power` (dangerous, hold to confirm, opt-in) |
| `display-profiles` | P3 | plugin |
| `window-layouts` | P3 | plugin |
| `app-dock` | P1 | =action-grid (apps preset) |
| `hotkeys` | P1 | =action-grid (keys preset) |
| `macro-pad` | P1 | =action-grid (macros preset) |
| `project-launcher` | P1 | =action-grid (folders preset) |
| `snippets` | P1 | =action-grid (text preset) |
| `presentation` | P2 | `presentation-remote` |
| `script-pad` | P1 | =action-grid (scripts preset; output stays on PC) |
| `focus-profile` | P2 | =action-grid (macros preset) |
| `meeting-controls` | P2 | =action-grid (meeting preset) |
| `meeting-profile` | P2 | =action-grid (macros preset) |
| `meeting-status` | P2 | =on-air |
| `meeting-timer` | P1 | =timer (meeting mode) |
| `discord-controls` | PL2 | `discord` plugin |
| `services` | P3 | plugin (Windows services) |
| `midi-pad` | PL3 | `midi` plugin |
| `osc-pad` | PL3 | `osc` plugin |
| `obs` | PL1 | `obs` plugin |
| `obs-scenes` | PL1 | `obs` plugin |
| `obs-sources` | PL2 | `obs` plugin |
| `obs-recording` | PL1 | `obs` plugin |
| `obs-replay` | PL2 | `obs` plugin |
| `obs-mixer` | PL2 | `obs` plugin |
| `obs-transition` | PL2 | `obs` plugin |
| `obs-camera` | PL2 | `obs` plugin |

**Productivity and everyday**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `note` | P0 | `note` (editable from the panel) |
| `checklist` | P1 | `checklist` |
| `counter` | P2 | `counter` |
| `agenda` | PL1 | `calendar-ics` plugin |
| `nextup` | PL1 | `calendar-ics` plugin |
| `pomodoro` | P1 | `pomodoro` |
| `focushistory` | P2 | =pomodoro (history view) |
| `timer` | P1 | `timer` |
| `stopwatch` | P1 | =timer (stopwatch mode) |
| `alarm` | P2 | `phone-alarm` |
| `water-intake` | N | Out of scope for a desk panel; community plugin |
| `breathe` | P3 | `breathe` |
| `quote` | P2 | `quote` |
| `photos` | P2 | `photo-frame` (folder); Immich as plugin PL3 |
| `phoneapps` | P2 | `phone-apps` |
| `pcswitch` | P1 | `computers` |
| `rules` | P1 | `rules` |

**Time and weather**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `clock` | P0 | `clock` |
| `analog` | P1 | `analog-clock` |
| `wordclock` | P2 | `word-clock` |
| `worldclock` | P1 | `world-clock` |
| `calendar` | P1 | `month` |
| `progress` | P2 | `time-progress` |
| `countdown` | P1 | =timer (countdown mode) |
| `prayer-times` | PL2 | `prayer-times` plugin |
| `weather` | P0 | `weather` (Open-Meteo, after the user picks a place) |
| `forecast` | P1 | `forecast` |
| `sun` | P2 | `sun-moon` |
| `moon` | P2 | =sun-moon |
| `air` | P2 | `air-quality` |

**Integrations, home automation, web data**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `ha` | PL1 | `home-assistant` plugin |
| `hadash` | PL2 | `home-assistant` plugin (dashboard frame) |
| `ha-voice` | PL3 | `home-assistant` plugin (voice) |
| `mqtt` | PL1 | `mqtt` plugin |
| `push` | P0 | `value` (pushed value: text, number, gauge, list) |
| `inbox` | P0 | `inbox` |
| `websites` | P2 | `website-status` |
| `mail` | PL2 | `imap` plugin |
| `trello` | PL3 | `trello` plugin |
| `camera` | PL3 | `camera` plugin (ffmpeg) |
| `image` | P1 | `image` (URL snapshot) |
| `feeds` | PL1 | `feeds` plugin |
| `hackernews` | PL2 | =feeds preset or declarative provider |
| `exchange` | PL2 | declarative provider example (Frankfurter) |
| `crypto` | PL2 | declarative provider example (CoinGecko) |
| `stocks` | PL3 | plugin |
| `guba` | N | China-specific forum feed; community plugin |

**Printers**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `bambu` | PL2 | `bambu` plugin |
| `klipper` | PL2 | `klipper` plugin (declarative provider) |
| `octoprint` | PL2 | `octoprint` plugin (declarative provider) |

**Developer tools**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `github` | PL1 | `github` plugin (via `gh` command provider) |
| `github-stars` | PL2 | `github` plugin |
| `gitea` | PL3 | `gitea` plugin |
| `docker` | PL2 | `docker` plugin (control opt-in) |
| `task-runner` | P2 | `tasks` (output on PC only) |
| `dev-servers` | P2 | =tasks (long-running mode) |
| `workflow-runner` | PL2 | `github` plugin |

**Social**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `discord` | PL2 | `discord` plugin (voice controls first) |
| `discord-bar` | PL2 | `discord` plugin |
| `discord-chat` | PL3 | `discord` plugin |
| `discord-pings` | PL3 | `discord` plugin |
| `steam` | PL3 | `steam` plugin |
| `steam-activity` | PL3 | `steam` plugin |
| `slack` | PL2 | `slack` plugin |

**Custom and layout**

| PhoneBox id | Tier | RustyDeck |
|---|---|---|
| `html` | P1 | `custom-html` (sandboxed) |
| `label` | P0 | `title` |
| `stack` | P1 | `stack` (Smart Stack) |
| `pagebuttons` | P1 | `page-buttons` |

### 19.2 Templates
Ship at P0: **Home** (clock, now playing, CPU, memory, network), **System** (charts, meters), **Controls** (action grid,
volume, now playing), **Clock** (big clock, world clocks).
Ship at P1: Processes, Music, Focus (pomodoro, note, clock), Dashboard, Feeds (push values, inbox), Planner
(with calendar plugin), Automation (rules, on-air, push values), Audio deck, Nightstand, Daily, AI (with AI plugins),
Work (AI sessions + GitHub plugin).
Ship at P2 or with their plugins: Music visualizer, World, Ambient, Markets, Calm, Weekend, Deep work, Streaming deck,
Meeting deck, Development deck, Music deck, Computer controls, Apps, Status, Second brain.
Not planned: Hermes, CodexBar (covered by AI).

### 19.3 Platform and system features

| Feature | Tier | Notes |
|---|---|---|
| USB connection via adb reverse with keyed TLS | P0 | Section 8.2 |
| Wi-Fi pairing with QR and check code | P1 | Per-device tokens (improvement) |
| mDNS discovery | P1 | Improvement over subnet scan |
| Automatic USB / Wi-Fi failover | P1 | |
| Tailscale addresses in pairing | P1 | |
| Browser panel with one-time code and cookie | P1 | |
| PC-side panel window (`/panel` on loopback) | P1 | |
| Multiple PCs per phone, switcher | P1 | |
| Multiple phones per PC, per-device layouts | P1 | Layout profiles shared or per device |
| Wake-on-LAN from the phone | P2 | |
| Wi-Fi ADB pairing and remembered phones | P2 | |
| Phone app install and update over USB | P1 | |
| Phone app update over Wi-Fi | P1 | |
| Agent self-update with signature check | P1 | |
| Tray (Windows, macOS) and start at login | P0 Windows, P1 macOS | |
| Linux systemd user service | P1 | |
| Headless mode (servers, containers) | P2 | |
| Onboarding | P0 | Improvement |
| Undo/redo, keyboard canvas, instant apply | P0 | Improvement |
| Live preview per device | P0 | |
| Page export and import (file) | P1 | |
| PhoneBox layout importer | P2 | One-way, best effort |
| Appearance at three levels, presets | P1 | |
| Themes as token files + custom CSS | P1 | |
| Custom fonts | P1 | |
| Wallpaper and page photo backgrounds | P2 | |
| Night mode, schedule, light sensor, AOD clock | P1 | |
| Burn-in shift (OLED and LCD) | P1 | |
| Standby when USB power or agent is gone | P1 | |
| Follow PC lock and sleep | P2 | |
| Kiosk: screen pinning, home launcher, start on boot | P1 | |
| Volume keys flip pages | P1 | |
| Auto page rotation | P2 | |
| Popup pages | P3 | From PhoneBox roadmap |
| Page change animations | N | MOTION 1; swipe only |
| Webhooks and push values | P0 | |
| Notifications with sounds and vibration | P1 | |
| Rules engine | P1 | Typed, event-driven |
| AI approvals (Allow / Deny) from the phone | PL1 | Claude Code, Codex first |
| Reply to Claude Code from the phone | PL2 | Off by default |
| Phone bridge to macOS (clipboard, notifications) | P3 | |
| Phone mic as PC mic, PC audio to phone | P3 | |
| PC notifications to the panel | P3 | |
| Feed proxy when the phone has no internet | P2 | Through the agent, fixed allow-list |
| Plugin system (widget, declarative, command, process) | P1 | PhoneBox had stage 1 only |
| Languages beyond English | P2 | Contributor-driven |
| Diagnostics and "Copy diagnostics" | P1 | Improvement |
| Demo mode and public demo | P0 (demo mode), P1 (public demo) | |
| iOS app | N for v1 | Browser panel instead |

## 20. TODO list

Rules: work top to bottom inside a milestone. Each item lists what "done" means. Tick the box and add a handover log
entry in `AGENTS.md` when an item is done. Items marked (learn) include a short explanation session with the owner.

### M0. Foundations
- [x] M0.1 (learn) Install and verify toolchain on Windows: rustup (stable), Visual Studio Build Tools (C++ workload),
      Git, Node.js LTS, pnpm, VS Code with rust-analyzer and Svelte extensions. Done: `rustc -V`, `cargo -V`,
      `node -v`, `pnpm -v` print versions.
- [x] M0.2 (learn) `git init`, `.gitignore` (target, node_modules, phonebox-main, .env), `LICENSE` (MIT, decided),
      first commit with the three planning docs and `.research/`.
- [x] M0.3 (learn) Cargo workspace with `rustydeck-agent` printing its version; `rust-toolchain.toml`; release profile
      (LTO, strip, `panic = "abort"`, `codegen-units = 1`). Done: `cargo run -p rustydeck-agent` works.
- [x] M0.4 (learn) Workspace lints (clippy pedantic subset), `rustfmt.toml`. Done: `cargo clippy` clean.
- [x] M0.5 (learn) pnpm workspace in `web/` with `packages/ui`, `packages/sdk`, `apps/panel`, `apps/editor`
      (Svelte 5 + Vite + TS strict). Done: both apps run with `pnpm dev`.
- [x] M0.6 Spike: build the panel with `target: chrome80` and run it in an Android emulator with an old WebView
      (API 24 image). Done: a Svelte component with reactive state renders. If Svelte 5 output fails, record the
      finding and decide (Svelte 4 or SolidJS) with the owner.
- [x] M0.7 Syntax-level gate script (`tools/syntax-gate`) wired into `pnpm check`.
- [x] M0.8 GitHub Actions: rust (fmt, clippy, test on 3 OSes), web (check, test, build). Done: green on a PR.
- [x] M0.9 `docs/adr/0001-stack.md` summarizing section 21 decisions D-001 to D-010.

### M1. Agent core
- [x] M1.1 (learn) `rd-core` types: `TopicId`, `ActionId`, `Capability`, error enums, `Clock`.
- [x] M1.2 (learn) `rd-protocol`: all section 9 messages as serde types, round-trip tests, TS export into
      `web/packages/protocol`, JSON Schema export.
- [x] M1.3 (learn) `rd-hub`: topic registry, last value, merge-patch diffing, revisions, sessions with bounded queues.
      Tests: equal values send nothing; patch sequence reproduces the value; slow session gets a snap.
- [x] M1.4 Supervisor with restart policy and health records. Test: a panicking task restarts with backoff.
- [x] M1.5 Demand tracking with grace period and per-topic rate. Test: source starts on first sub, stops 10 s after last.
- [x] M1.6 (learn) `rd-server`: local router, `/ws` endpoint, hello/welcome/sub/snap/patch flow. Integration test
      with a WebSocket client.
- [x] M1.7 `rd-sources-system`: `sys.cpu`, `sys.mem`, `sys.net`, `sys.disk` with `sysinfo`, history rings.
- [x] M1.8 Demo mode sources for all P0 topics.
- [x] M1.9 `rd-config`: settings and layout files, TOML load/save with `toml_edit`, schema version, atomic writes,
      file watcher, revision checks. Tests for migrations and bad files.
- [x] M1.10 Local session token and editor auth (section 10.3). Tests: no cookie gives 401; wrong Origin gives 403;
      wrong Host gives 403.
- [x] M1.11 Logging with rolling files and `Secret<T>`. Diagnostics endpoint (basic).
- [x] M1.12 Measure agent idle memory and CPU on Windows; record in `docs/PERFORMANCE.md`.

### M2. Panel core
- [x] M2.1 (learn) `packages/ui` tokens and themes (Graphite, Paper, Black) from DESIGN.md; contrast check script.
- [x] M2.2 Bundle IBM Plex Sans and Mono subsets; Phosphor icon sprite with the first icons.
- [x] M2.3 (learn) `packages/sdk`: `WidgetContext`, `TopicState`, formatters, i18n with lazy JSON.
- [x] M2.4 Panel topic store applying snap and patch with revision checks and resync. Unit tests.
- [x] M2.5 Transport adapters: browser (WebSocket) and demo. Preview adapter stub.
- [x] M2.6 Grid package (landscape, portrait auto-pack, collisions), shared with the editor. Unit tests.
- [x] M2.7 Page view, swipe, dots, overview, idle return home.
- [x] M2.8 `WidgetFrame` with all states (DESIGN.md section 10).
- [x] M2.9 P0 widgets: `clock`, `metric` (tile, gauge, chart), `meters`, `now-playing`, `volume`, `action-grid`,
      `note`, `value`, `inbox`, `title`, `weather`. Each with tests for its states.
- [x] M2.10 Lazy widget chunks per page; visibility-driven subscriptions.
- [x] M2.11 Offline banner and stale marking.
- [x] M2.12 Bundle size check in CI; measure cold start in the emulator. (size check done; emulator cold start still to measure with M3.9/M3.10)
- [x] M2.13 antislop Delivery Gate for the panel.

### M3. Android shell and USB
- [x] M3.1 (learn) Android project: single Activity, WebView with `WebViewAssetLoader` serving the built panel.
- [x] M3.2 OkHttp WebSocket with leaf-pin TrustManager; `JsRelay` via WebMessagePort with fallback.
- [x] M3.3 `UsbKeyProvider` (DUMP-guarded), device key generation, pin storage.
- [x] M3.4 Agent `rd-net::adb`: track-devices over the adb host protocol, key exchange, reverse reconcile, quirk table.
      Tests with a fake adb server.
- [x] M3.5 Agent USB listener (TLS with rcgen cert, device key auth). Route exposure tests.
- [x] M3.6 Bridge v1 methods and `tools/check-bridge`.
- [x] M3.7 Keep screen on, immersive mode, orientation, volume keys paging.
- [x] M3.8 Renderer crash recovery and safe graphics fallback.
- [x] M3.9 Emulator smoke test (API 24) in CI.
- [x] M3.10 End-to-end on the owner's phone: plug in, panel shows live CPU. Measure APK size.

### M4. Editor v1 and onboarding
- [x] M4.1 (learn) Editor shell: routes, theme following the system, local session bootstrap.
- [x] M4.2 Config REST endpoints with revisions; editor data layer.
- [x] M4.3 Canvas with drag, resize, swap, keyboard operations; shared grid package.
- [x] M4.4 Live preview iframe with postMessage overrides and live data.
- [x] M4.5 Widget catalog from manifests with one search, categories and needs badges.
- [x] M4.6 Inspector with generated option forms (basic and advanced).
- [x] M4.7 Instant apply, undo/redo, version history and restore.
- [x] M4.8 Pages list: add from template, rename, reorder, hide, delete with undo.
- [x] M4.9 Onboarding flow (section 14.3) with live USB checklist and app install over adb.
- [x] M4.10 Tray icon on Windows with menu (section 7.8); startup error dialog.
- [x] M4.11 P0 templates.
- [x] M4.12 Playwright tests for onboarding, add widget, undo, keyboard canvas. antislop Delivery Gate.
- [x] M4.13 **MVP release (0.1.0)**: Windows agent + APK, USB only, P0 widgets. Owner tests on real hardware.

### M5. Connections
- [x] M5.1 Wi-Fi listener started at runtime, device router, per-device tokens.
- [x] M5.2 Pairing: QR, link, check code, claim; phone QR scan and paste.
- [x] M5.3 Devices screen: rename, block, revoke, per-device layout profile.
- [ ] M5.4 mDNS advertise and NsdManager discovery; route selection and failover in the shell.
- [x] M5.5 Browser panel: code pairing, cookie, Host checks, reduced capabilities, web app manifest, wake lock.
- [x] M5.6 Multiple PCs in the shell, switcher in the overview.
- [x] M5.7 Certificate rotation with USB re-pin.
- [x] M5.8 Route exposure test table covering every route on every listener.

### M6. Actions and media
- [x] M6.1 Action registry, risk levels, rate limits, hold nonce for dangerous actions.
- [x] M6.2 Windows media sessions (event-driven) and artwork assets; master volume.
- [x] M6.3 Shortcuts: launch, keys, text, macro, cycle, toggle, number input; editor screen with Test button.
- [x] M6.4 Windows audio mixer: devices, per-app sessions, defaults; `audio-mixer`, `microphone` widgets.
- [-] M6.5 Linux media (MPRIS via zbus) and volume; macOS media and volume. Ignored: owner chose Windows only for now.
- [-] M6.6 Linux and macOS input adapters with capability flags (X11, Wayland, Accessibility). Ignored: owner chose Windows only for now.
- [x] M6.7 `processes`, `gpu`, `on-air`, `pc-apps`, `power` widgets.
- [x] M6.8 Capability reporting in the editor (badges, explanations).
  - Agent side done for M6.3 (macro, cycle, toggle, number; launch/keys/text existed), M6.4 (mixer, udio.devices, udio.mic, actions), M6.7 (sys.procs, sys.gpu, sys.privacy, sys.apps, sys.power) and M6.8 (caps.details). Topics and payloads: docs/topics-m6.md. Not done: editor screens, widgets, Test button, Linux/macOS.

### M7. Automation
- [x] M7.1 Push store, webhook routes (local and Wi-Fi webhook router), `value` and `inbox` complete.
- [x] M7.2 Notifications: toasts, sounds, vibration, wake.
- [x] M7.3 Rules engine: model, event-driven evaluation, actions, cooldowns, while-active undo.
- [x] M7.4 Rules editor with plain-language sentences, Test, examples; `rules` widget; pause all.
- [x] M7.5 Webhooks screen with examples and received values.
- Note (backend of M7.1 to M7.3 built, not ticked until the web side lands): push store, `/api` and `/hook` webhook
  routes, `push.<key>`, `events`, `notify`, `inbox` and `rules.state` topics, and the `rd-rules` engine exist. Shapes
  in `docs/topics-m7.md`. Security decision: the Wi-Fi listener gets `/hook/*`, off by default, webhook-key auth
  (SECURITY.md).

### M8. Phone care
- [x] M8.1 Idle dim, night schedule, light sensor night, PC-locked night, AOD clock.
- [x] M8.2 Burn-in shift, Black theme for night.
- [x] M8.3 Standby when USB power or agent is gone; wake on agent event.
- [x] M8.4 Kiosk: screen pinning, home launcher alias, start on boot.
- [x] M8.5 Battery care reminders.
- [ ] M8.6 Overnight soak test (8 h) with memory and battery measurement; record results.

### M9. Plugins and AI
- [x] M9.1 Plugin store: install from folder or zip, validation, review screen, approval hash, enable and disable.
- [x] M9.2 Widget plugin sandbox in the panel (iframe, CSP, message API); `custom-html` widget on the same API.
- [x] M9.3 Declarative provider (HTTP poll, JSON mapping, host allow-list, secrets injection).
- [x] M9.4 Command provider and process provider host (JSON-RPC over stdio, demand-driven start and stop).
- [x] M9.5 Plugin SDKs (Rust, Python, Node) and `docs/PLUGINS.md` with an example plugin.
- [x] M9.6 `ai-claude-code` plugin: sessions, quota, hook install and uninstall, approvals.
- [x] M9.7 `ai-codex` plugin.
- [x] M9.8 Approval cards on the panel with high-risk hold; timeouts.
- [x] M9.9 AI and Work templates.
- Note: the plugin docs exist: `docs/PLUGINS.md` (author guide) and `docs/topics-m9.md` (REST, topics, actions, error codes).

### M10. Integrations wave 1
- [x] M10.1 `home-assistant` (entities, toggles).
- [x] M10.2 `mqtt`.
- [x] M10.3 `obs` (scenes, recording, stream).
- [x] M10.4 `github` (reviews, own PRs, CI) through `gh`.
- [x] M10.5 `calendar-ics` (agenda, next up) with a tested RRULE library.
- [x] M10.6 `feeds` (RSS/Atom, OPML import).
- [x] M10.7 P1 built-in widgets not yet done: `checklist`, `pomodoro`, `timer`, `analog-clock`, `world-clock`, `month`,
      `forecast`, `image`, `stack`, `page-buttons`, `computers`, `phone-battery`.
- [x] M10.8 Appearance at three levels, theme editor, custom CSS, custom fonts.
- [x] M10.9 P1 templates.

> Note (worker wD): the rd-integrations crate implements M10.1 to M10.6 (clients, topic payloads and action entry points, tested with mock servers). Agent-side wiring (Source and action registration, config loading) is still to do. Payloads: docs/topics-m10.md.

### M11. Release 1.0
- [ ] M11.1 Release pipeline: Windows and Android, checksums, minisign signature, provenance attestation.
- [ ] M11.2 Agent self-update with signature verification; phone app update over Wi-Fi.
- [ ] M11.3 Installers: Windows per-user installer. (Linux and macOS installers ignored for now.)
- [ ] M11.4 Code signing applications (SignPath for Windows; macOS notarization ignored for now).
- [ ] M11.5 `PRIVACY.md`, `SECURITY.md`, `docs/GUIDE.md` complete; public demo on GitHub Pages.
- [ ] M11.6 Performance budgets measured on Windows and the phone and recorded.
- [ ] M11.7 Security review pass (route table, plugin sandbox, pairing) by a fresh agent with no prior context.
- [ ] M11.8 **Release 1.0.0.**

### M12. After 1.0 (P2, PL2, then P3, PL3)
- [ ] M12.1 P2 built-in widgets and features from section 19 (sleep timer, radio, soundboard, clipboard history,
      trackpad, brightness, presentation remote, tasks, website status, sun and moon, air quality, photo frame,
      wallpaper, auto rotation, Wi-Fi ADB, headless mode, feed proxy, follow PC lock).
- [ ] M12.2 PL2 plugins (Spotify, Discord voice, Docker, Jellyfin, Slack, printers, IMAP, prayer times, lyrics,
      game library, declarative examples for exchange rates and crypto).
- [ ] M12.3 PhoneBox layout importer.
- [ ] M12.4 Translations program.
- [ ] M12.5 P3 and PL3 items, ordered by user demand.

## 21. Decision log

Each decision gets an ADR file in `docs/adr/` when implementation starts. Format: id, decision, reason, date of
change if revised.

| Id | Decision | Reason |
|---|---|---|
| D-001 | Agent in Rust | Small single binary, no runtime install, low memory, strong safety, good async and OS crates |
| D-002 | Editor served by the agent to the user's browser; no desktop window framework | Zero extra memory; PhoneBox proved the browser editor works |
| D-003 | Panel in Svelte 5 + TypeScript, built to Chromium 80 | Small output and fine-grained updates; one codebase for phone, browser panel and preview; target matches PhoneBox's proven floor. Verified by spike M0.6 |
| D-004 | Phone app is a thin Kotlin shell around a WebView | Unlimited customization through web widgets and plugins; one widget codebase; native only where needed |
| D-005 | WebSocket with topic subscriptions and JSON merge patches | Two-way on one connection, no polling, only changed values sent; replaces SSE full snapshots |
| D-006 | Native shell owns the connection and passes frames to the page through WebMessagePort | Keeps TLS pinning native and the WebView off the network, as PhoneBox did, without per-frame `evaluateJavascript` cost |
| D-007 | USB key exchange through a DUMP-guarded ContentProvider over adb | Proven in PhoneBox; only adb can read the key, so other phone apps cannot use the tunnel |
| D-008 | One router per listener with its own auth layer | Exposure follows from code structure, not hand-kept allow-lists |
| D-009 | TOML config split into several files, secrets in the OS keyring | Readable, commentable, shareable files; no plaintext secrets |
| D-010 | Small core plus plugins (widget, declarative, command, process, built-in) | Integrations churn; plugins isolate breakage and let users extend without Rust |
| D-011 | Demand-driven sources, except base system metrics at 1 Hz while any client is connected | Saves CPU and battery; charts still have history when a page opens |
| D-012 | Presets over near-duplicate widgets (metric, action-grid, audio-mixer, timer) | 163 types become about 60 built-ins plus plugins, with the same coverage |
| D-013 | Instant apply with undo and history instead of Save + Restart | Fewer steps, no lost work, matches how people expect editors to behave |
| D-014 | Default ports 47600 (local) and 47601 (Wi-Fi) | Avoids clashing with PhoneBox's 8765/8766 during migration |
| D-015 | No iOS app in v1; browser panel covers iOS | Focus; PhoneBox's iOS app stayed experimental |
| D-016 | Signed release manifests with minisign | SHA-256 from the same release does not detect a tampered release |
| D-017 | MIT license | Owner decision; same as PhoneBox, simple for contributors |
| D-018 | Android package id `com.projectfuel.rustydeck` | Owner decision; permanent once published |
| D-019 | macOS deferred: Windows first, then Linux, macOS later | Owner decision; macOS-only TODO items (adapters, menu bar, dmg, notarization) wait until after Windows and Linux work |
| D-020 | Action risk levels are `safe`, `confirm`, `dangerous`; dangerous needs a hold nonce (single use, 500 ms to 30 s) | Simpler than the four levels first drafted; the hold is enforced by the agent, not the phone |
| D-021 | `--lan` opens a separate browser listener (port 47601) serving `/panel` and `/ws` only; `act` is refused there until pairing (M5) | Each listener has its own router; no `/api` is reachable from the network |
| D-022 | USB listener authenticates the device key in the `X-RustyDeck-Key` header at the WebSocket upgrade, not in `hello` | The session loop reads `hello` itself; checking at upgrade rejects bad callers before any session exists |
| D-023 | Log files rotate daily and keep 5 files | tracing-appender cannot rotate by size; revisit if size caps matter |
| D-024 | Linux and macOS work is ignored for now: M6.5, M6.6 are marked [-], and M11.1, M11.3, M11.4, M11.6 cover Windows and Android only | Owner decision. Revisit after 1.0 |
| D-025 | Editor uses dotted lines for every border and divider (`--line`, `--line-soft`), square corners everywhere (radius tokens are 0, switches are square), no card boxes, and a Layout screen that fills the viewport with internally scrolling zones | Owner direction: minimal, modern, clean. The panel is unchanged. Found while doing it: visually hidden text inside a scrolling zone escaped its clip because the zone was not positioned, which made the Layout page 3400 px tall. Zones are now `position: relative` |
| D-026 | Artwork (/asset/<id>) is served on the Wi-Fi listener to paired devices and the paired browser cookie, read only | Phones on Wi-Fi had no album art. The route sits behind the same device_auth_read layer as fonts, ids come only from the agent's in-memory asset store (rt- + hex, no path input), 2 MB cap, image sniffing, 
osniff. Security decision; row added to SECURITY.md |
| D-027 | link.open action (risk confirm) opens item links on the PC; integration payloads carry an item id and linked, never a URL | The phone must not send or hold URLs. The agent keeps url/link of GitHub, feed and calendar items in a private id-to-URL table built from its last published payload, accepts only http(s), and opens it with ShellExecute (Windows) or xdg-open/open without a shell. confirm is the registry floor for a visible side effect (same as launch). Security decision |

## 22. Risks and open questions

| Risk or question | Impact | Plan |
|---|---|---|
| Svelte 5 runtime on Chromium 80 WebViews | Panel may not boot on old phones | Spike M0.6 before building widgets; fallback Svelte 4 or SolidJS |
| `WebMessagePort` availability on old WebViews | Slower relay path | Feature check plus `evaluateJavascript` fallback, both tested |
| macOS media info needs private MediaRemote access | Now playing may break on macOS updates | Small helper process isolated behind the adapter; `nowplaying-cli` fallback; mark capability |
| Windows CPU temperature needs a kernel driver | No CPU temperature on Windows without LibreHardwareMonitor | Opt-in LHM bridge as PhoneBox did; show "Not available" honestly otherwise |
| Wayland input injection | Keys and text may not work on some Linux desktops | Capability flag, `ydotool` or portal path, clear message |
| adb host protocol details across versions | USB tracking bugs | Fake adb server in tests; fall back to `adb track-devices` subprocess |
| Code signing costs (macOS notarization) | Gatekeeper warnings on macOS | Owner decision in M11.4 |
| APK signing key is permanent | Losing it blocks updates for every user | Generate in M4.13, back it up offline; package id is `com.projectfuel.rustydeck` (decided) |
| macOS support | Later than Windows and Linux | Owner decision: macOS work (adapters, dmg, notarization) is deferred; keep code compiling on macOS in CI |
| F-Droid distribution | Reach, trust | Open question after 1.0 |
| Name "RustyDeck" is a working name | Rename cost grows over time | Keep the name in a few constants and docs; revisit before 1.0 |

---
Note (release worker, M5.7 and M11.1 to M11.6; checkboxes not changed): done in code or docs but unverified on GitHub
or hardware. Choices that differ from the text above:
- 18.5 update flow: the agent verifies a signed `latest.json` (minisign, prehashed) that carries the exe SHA-256, then the
  exe's own `.minisig`, instead of `SHA256SUMS.minisig`. Rationale: one small signed file, no archive handling. The
  update is opt-in and manual (`rustydeck-agent --update`) for now, not a daily check. It swaps the agent exe only.
- Swap is rename-then-copy at startup (`rd-update`), not `self-replace`. Windows only.
- 10.4 rotation: `crates/rustydeck-agent/src/rotate.rs`; no wire change; see `docs/certificate-rotation.md`. Editor route and
  live listener restart are not wired.
- Installer: Inno Setup (`tools/installer/rustydeck.iss`), not WiX. Signing plan: `docs/SIGNING.md`. Pages demo:
  `.github/workflows/pages-demo.yml` (manual).


# AGENTS.md

Read this file first. It is the handover document for every agent (human or AI) that works on RustyDeck.
It tells you what the project is, where everything lives, how to work, and what state the work is in.

---

## 1. What RustyDeck is

RustyDeck turns an old Android phone (or any browser) into a desk panel for a computer: live PC stats, media,
touch controls, AI coding session status, notifications and automation. It is a ground-up rewrite of
[PhoneBox](phonebox-main/README.md) with the goals:

- Lighter and faster than the original on both the PC and the phone.
- Easier to set up and use (onboarding, sane defaults, one clear editor).
- Open to customization without limits (themes, layouts, widgets and data providers as plain files and plugins).

The project name **RustyDeck** is a working name. Do not create logos or icons for it without asking the owner.

## 2. Documents and their roles

| File | Role | When to read |
|---|---|---|
| `AGENTS.md` (this file) | Rules for working, current status, handover log | Always, first |
| `BLUEPRINT.md` | The full technical plan: architecture, modules, protocol, security, feature parity, TODO list | Before any implementation work |
| `DESIGN.md` | Visual and interaction direction: tokens, type, layout, components, motion, states | Before any UI work |
| `.research/features.md` | Exhaustive inventory of the original PhoneBox features (163 widgets, 34 templates) | When implementing a feature, to match behavior |
| `.research/architecture.md` | How the original works internally, with file paths into `phonebox-main/` | When you need to see how the original solved something |
| `.research/lessons.md` | Known problems, recurring bug categories and ranked recommendations from the original | Before designing a subsystem |
| `phonebox-main/` | Read-only copy of the original repo (MIT). Reference only | When the research notes are not enough |

Rules for these documents:
- `BLUEPRINT.md` is the source of truth for technical decisions. If you change a decision, update the blueprint in the
  same change and add a line to the decision log (`BLUEPRINT.md` section 21).
- `DESIGN.md` is the source of truth for visual decisions. Same rule.
- Never edit anything inside `phonebox-main/`. Never copy large blocks of its code. Its license is MIT, so small,
  attributed adaptations are allowed, but the rewrite should be our own design.

## 3. Working with the owner (autonomous mode)

The owner wants the software built, not a Rust or Svelte course. This replaces the earlier teaching mode.

- **Just do the work.** Do not wait for approval between steps. Work through the TODO list in order and keep going.
- **No tutorials.** Do not explain basics or stop for learning sessions. Items marked (learn) in the blueprint are
  treated as normal items.
- **Still ask first** only for things that are risky or hard to undo: a security-model change, a stack change,
  destructive operations (deleting data, force push, history rewrite), publishing or releasing, spending money, and
  installing system-wide software. Record every other decision in the decision log and continue.
- **Parallelize.** Use subagents for independent work (separate crates, web vs Rust, tests vs docs) that does not
  touch the same files.
- **Short reports.** After each item or batch, say what changed, what was verified and what is next. No filler.
- Keep the owner able to run everything locally on Windows (their machine). Linux and macOS support come through CI.
## 4. Tech stack (summary; details in BLUEPRINT.md)

| Part | Tech |
|---|---|
| Desktop agent | Rust (stable), tokio, axum, rustls, sysinfo, per-OS crates (`windows`, `zbus`, `objc2`) |
| Tray | `tray-icon` + `muda` (Windows, macOS). Linux: no tray by default, browser only |
| Panel (phone UI) and editor | TypeScript (strict), Svelte 5, Vite, pnpm workspace |
| Phone app | Kotlin, single Activity, Android WebView, OkHttp for the WebSocket, minSdk 21 |
| Wire protocol | WebSocket, JSON messages with topic subscriptions and JSON merge patches |
| Config | TOML files in the user config dir, secrets in the OS keyring |

## 5. Repository layout

Target layout (created during milestone M0; see BLUEPRINT.md section 6 for the full tree):

```
C:\Code\PhoneBox\
  AGENTS.md  BLUEPRINT.md  DESIGN.md  README.md  LICENSE
  Cargo.toml               Rust workspace
  crates/                  Rust crates (agent and libraries)
  web/                     pnpm workspace: sdk, ui, widgets, panel app, editor app
  android/                 Kotlin phone app
  plugins/                 first-party plugins
  tools/                   dev scripts, demo data, checks
  docs/                    user and developer docs, ADRs
  .research/               research notes about the original (read-only input)
  phonebox-main/           original repo (read-only reference, git-ignored)
```

## 6. Commands

These become valid as the milestones land. Keep this table current when you add or change a command.

| Task | Command | Where |
|---|---|---|
| Build the agent | `cargo build -p rustydeck-agent` | repo root |
| Run the agent with fake data | `cargo run -p rustydeck-agent -- --demo` | repo root |
| Rust tests | `cargo test --workspace` | repo root |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all --check` | repo root |
| Install web deps | `pnpm install` | `web/` |
| Panel dev server | `pnpm --filter panel dev` | `web/` |
| Editor dev server | `pnpm --filter editor dev` | `web/` |
| Web tests | `pnpm test` (Vitest) and `pnpm e2e` (Playwright) | `web/` |
| Web checks | `pnpm check` (svelte-check, eslint, syntax-level gate) | `web/` |
| Android debug build | `./gradlew assembleDebug` | `android/` |
| Android tests | `./gradlew testDebugUnitTest lintDebug` | `android/` |

Status: none of these exist yet. Milestone M0 creates them.

## 7. Engineering rules

### General
- Follow the blueprint. If the blueprint is silent, follow the idiomatic practice of the stack and record the choice.
- No unrequested features or refactors. Parity work follows the tiers in BLUEPRINT.md section 19.
- Keep changes small and reviewable. One TODO item per change where possible.
- Every new outbound network connection must be listed in `PRIVACY.md` in the same change, and must be opt-in if it
  sends user data.
- No telemetry, analytics or accounts. Ever.

### Rust
- Library crates use `thiserror` for errors; only the binary uses `anyhow`. No `unwrap()` or `expect()` outside tests
  and startup code that cannot recover.
- No empty error handling. Log with `tracing` at the right level and keep the last good value.
- All long-running work is a supervised task (see BLUEPRINT.md section 7.3). No fire-and-forget `tokio::spawn`
  without a handle owned by the supervisor.
- Subprocesses only through the shared runner (timeout, UTF-8 decoding, output cap, no shell). Never build a shell
  command string from user input.
- HTTP only through the shared client (rustls, timeouts, Retry-After, size caps).
- Per-OS code lives in `cfg`-gated modules behind a trait. Never sprinkle `cfg` checks through shared logic.
- A sensor or data source runs only while at least one panel shows a widget that needs it (demand-driven).
- Unknown values are `None`, never `0`.

### Web (panel and editor)
- TypeScript strict mode. No `any` without a comment explaining why.
- Panel output must run on Chromium 80 WebViews. The `pnpm check` syntax gate enforces it. Do not raise the target
  without updating the blueprint.
- Widgets get data only through the SDK context (`ctx`). No widget imports app internals.
- No infinite CSS or JS animations in the panel. Nothing redraws when nothing changed.
- Use `textContent` or Svelte text bindings for any data from outside. Never `{@html}` with untrusted data.
- All UI strings go through the i18n function. English is the source language.

### Android
- The WebView never talks to the network for agent data. Native code owns the connection and the TLS pin.
- Every `@JavascriptInterface` method must exist in the bridge definition (`web/packages/sdk/src/bridge.ts`); the
  check script enforces it.
- Guard every API above 21 with `Build.VERSION.SDK_INT`. Lint `NewApi` is fatal.

### UI work
- Read `DESIGN.md` for direction, then apply the **antislop** rules (mode: **during**, chosen by the owner).
- Run the antislop Delivery Gate before declaring UI work done, and report it with evidence.
- No em dash characters in any UI text. Plain, specific wording.

### Security
- Each listener (local, USB, Wi-Fi, browser) has its own router and its own auth layer. Adding a route to a
  non-local listener is a security decision: note it in the change description.
- The phone sends action IDs, never commands, paths or URLs.
- Secrets never go to the phone and never appear in logs.

## 8. Definition of done (per TODO item)

1. The code builds and the relevant tests pass (`cargo test`, `pnpm test`, Gradle tests as applicable).
2. Lints pass (clippy, fmt, svelte-check, eslint, Android lint).
3. New behavior has a test that asserts it (unit, snapshot or e2e).
4. Docs touched by the change are updated (blueprint, design, PRIVACY.md, command table above).
5. For UI: antislop Delivery Gate passed and reported.
6. The TODO checkbox in `BLUEPRINT.md` section 20 is ticked and the handover log below has an entry.
7. The result is reported to the owner with what was verified.

## 9. How to pick up work

1. Read this file, then the current milestone in `BLUEPRINT.md` section 20.
2. Read the latest entries in the handover log below.
3. Pick the first unchecked item of the current milestone, unless the owner says otherwise. Then continue to the next one.
4. Before you stop (or if you must stop suddenly), write a handover log entry: what you did, what is half done,
   what the next step is, and anything surprising.

## 10. Current status

- **Phase:** MVP features built and verified on one real phone (USB and Wi-Fi). Next: polish, 0.1.0 release decision, then M6 onward.
- **Current milestone:** M0 (Foundations).
- **Next step:** owner decides on publishing 0.1.0 (M4.13); then M6 (actions, audio mixer), M7 (automation), M8 (phone care).
- **Decided:** MIT license; Android package id `com.projectfuel.rustydeck`; macOS deferred (Windows first, then
  Linux). See BLUEPRINT.md D-017 to D-019.
- **Open questions for the owner:** none yet. Record them here when they appear.

## 11. Handover log

Newest first. One entry per working session. Keep entries short.


### Session 5: layout page fixes
- Removed the "Widgets on this page" list from the Layout page's left zone (WidgetList.svelte, widget-list.ts, unused lw.* strings). Widgets are picked on the canvas; the inspector on the right is the one place to edit them.
- Look tab: the editor saves per-widget looks and the browser panel applies them (checked on a throwaway agent with a copy of the owner's config). The phone did not, because the installed APK (14:28) was built before the per-widget look panel code (15:25): the APK bundles its own copy of the panel. Rebuilt the debug APK; it must be installed on the phone. Run update-local.ps1 without -SkipAndroid after any panel change.
- Verified: editor pnpm test (428), pnpm check, Playwright e2e (62, one worker, GPU off), assembleDebug.
### Session 4: swarm build of M5.7 to M10
- Published pre-release v0.1.0 on GitHub at the owner's request (zip, agent exe, debug-signed APK, SHA256SUMS; unsigned). M4.13 ticked.`n- Eight parallel workers built: shortcuts, audio mixer and system sources (M6), rules, webhooks, notifications (M7), phone care and mDNS polish (M8), plugins and AI providers (M9), integrations (M10), editor screens and templates, panel widgets, release tooling and docs.
- Several workers died of network or throttle errors; their on-disk work was audited and finished by follow-up workers. Run at most 3 or 4 workers at once.
- All checks green on one pass: cargo test --workspace, clippy -D warnings, fmt, pnpm -r test (editor 352, panel 462), pnpm -r check, bridge check (31 methods), Android assembleDebug/testDebugUnitTest/lintDebug, editor Playwright e2e (33, headless, GPU off). One editor onboarding test failed once when run in parallel with Rust tests and passed alone (timing, watch it).
- Ticked in section 20: M5.7, M6.3 to M6.4, M6.7 to M6.8, M7.1 to M7.5, M8.1 to M8.5, M9.1 to M9.4, M9.6 to M9.9, M10.1 to M10.9. Ticked means built and tested with mocks or fixtures. Nothing from this session has run on a real phone or against real services (HA, MQTT, OBS, GitHub, calendars, feeds), a real audio mixer set call, or the live agent.
- Not done: M4.13 and M11.8 (publishing, owner OK), M5.4 (phone discovery on hardware), M6.5/M6.6 (Linux/macOS, deferred), M8.6 (8 h soak), M9.5 (docs/PLUGINS.md pending), M11.1 to M11.7 (never run on GitHub, no signing key), M12.
- Known gaps: forecast widget reads weather.forecast (not published); GitHub/feed widgets show no links; uploaded notification sounds need a Wi-Fi asset route; installed copy at %LOCALAPPDATA%\Programs\RustyDeck is still the old build until update-local.ps1 is run.
- Next: owner hardware check (phone care, notifications, mixer), M11.7 fresh-agent security review, then publish decision.
### Session 3 (continued): Wi-Fi pairing verified on a real phone
- Verified on a moto g54 (Android 15): pairing by deep link with the confirmation dialog, device token sealed in the
  Keystore, USB to Wi-Fi failover after unplugging, the agent reports the device online. Owner confirmed it works.
- Bug found only on hardware: the Keystore refuses a caller-provided GCM IV, so every pairing failed with `STORAGE`
  (shown as "check free storage", which was misleading). Fixed in Sealer.kt (431d1e1). JVM tests cannot see this class
  of bug: Keystore code needs an instrumented or on-device test.
- The agent starts adb itself (verified after a reboot) and advertises over mDNS while Wi-Fi is on (phone-side
  discovery not verified).
- Two Windows crashes (bugcheck 0x10E, NVIDIA driver) happened while headless Chrome ran with the GPU on: browser
  tests now use `--disable-gpu`. A worker script once switched the live Wi-Fi listener on: tests must never call the
  live agent (rules in section 7 of this file).
- Left for the owner to decide: 5 orphan "moto g54 5G" entries in Devices from the failed attempts (revoke in the editor).
- Open: no logo or icons (the tray icon is a placeholder, the web manifest has none); route display in the panel needs
  a bridge method; Wi-Fi asset route for artwork; M5.4 (phone discovers the PC through mDNS) and M5.7 (certificate
  rotation) are not done; the 0.1.0 release is packaged locally but not published.
### Session 3 (continued): first real-phone run, GitHub, spikes
- Repo is public at github.com/PixelAnay/RustyDeck. `.research/` and `phonebox-main/` are git-ignored and were
  purged from history before the first push (backup bundle outside the repo).
- M0.6 done: panel needs WebView 80+ (see docs/spikes/m0.6-webview.md); stock API 24 WebView 53 fails on `?.`.
- M3.9 smoke script passes locally on an API 24 emulator (tools/emu/smoke.ps1); the CI workflow never ran.
- M3.10 mostly done on a moto g54 (Android 15, WebView 158): agent in real mode linked the phone over USB, one
  session, real media/volume/CPU on screen, a media.playPause tap reached the PC. Cold start 936 ms.
  Fixed: a deleted `adb reverse` rule was never restored while linked (now re-verified each 15 s, tested).
  Unplug/replug re-linked by itself (agent log + live data after rotation). APK: debug 2.09 MB, release 371 KB. M3.10 done; the 8 h soak is M8.6.
- Known defects: panel grid fills about two thirds of the portrait width and the Volume widget is clipped; agent
  working set reached 34.7 MB in real mode with a session (budget 35 MB); wire traffic 1.65 KB/s on four sys.*
  topics (budget 1 KB/s for the home page, not measured).
- Never point tests, scripts or workers at the owner's live agent (127.0.0.1:47600, `%APPDATA%\RustyDeck`). Use mocks, or a throwaway agent with `--demo --no-tray --config <temp> --port 47690-47699`. A script once switched the live Wi-Fi listener on, which opened 0.0.0.0:47601 to the LAN.
- Browser tests and screenshots must run with the GPU off (`--disable-gpu --disable-gpu-compositing`), one worker, browser closed afterwards. The owner's NVIDIA driver crashed Windows twice (bugcheck 0x10E, VIDEO_MEMORY_MANAGEMENT_INTERNAL) while headless Chrome was running with the GPU on.
- Windows: set `JAVA_HOME` and `ANDROID_HOME` before `gradlew`; pin adb commands with `-s <serial>` when
  more than one device or emulator is attached.
### Session 3: takeover, parallel build of M0 to M3 (agent side)
- Owner switched the project to autonomous mode (section 3) and took over from an earlier session whose commits
  (Rust workspace, panel, Android scaffold) were not in the log.
- Done and committed: Rust workspace (rd-protocol, rd-config, rd-adb, rustydeck-agent), hub with patches and
  revisions, supervisor, demand tracking, system and demo sources, local auth (token, Origin, Host), logging,
  config REST API, action registry, USB TLS listener with device-key auth, editor shell, Android shell
  (pinned OkHttp socket, JsRelay, UsbKeyProvider, Bridge v1, renderer recovery), CI workflows, ADRs, docs.
- Verified: cargo test --workspace (about 115 tests), clippy -D warnings, fmt, editor tests, Android
  ssembleDebug testDebugUnitTest lintDebug, and a live agent smoke run (health, 401 without auth, layout JSON).
- NOT verified: anything on a real phone or emulator (TLS pin, USB key provider, adb against a real server),
  and the GitHub workflows have never run.
- Environment: JDK 17 at %USERPROFILE%\tools\jdk17, Gradle 9.9.4 at %USERPROFILE%\tools\gradle-9.9.4. For
  Android builds set JAVA_HOME to the JDK and ANDROID_HOME=%LOCALAPPDATA%\Android\Sdk.
- Agent defaults: local 127.0.0.1:47600, LAN --lan 47601, USB random port behind db reverse.
- Next: panel work (M2) lands, then M1.1/M1.2 (rd-core, TS export), M1.12, M0.6/M0.7, M3.9/M3.10, M4.3 onward.
### Session 2: M0.1 toolchain
- Checked tools. Already present: rustup/rustc/cargo 1.99.1 (host x86_64-pc-windows-msvc), Visual Studio Community 2026
  with MSVC 14.51 and x64 linker, Git 2.50.1, Node v22.23.4, VS Code 1.149.1.
- Installed with owner OK: VS Code extensions rust-lang.rust-analyzer and svelte.svelte-vscode.
- pnpm 12.29.0 already resolves from %APPDATA%\npm. `corepack enable` fails without admin rights (writes to
  Program Files); not needed.
- M0.1 done and ticked. Nothing scaffolded yet, no git repo yet.
- Next: M0.2. Plan to use parallel subagents later (Rust workspace M0.3/M0.4 and web workspace M0.5 touch separate folders).
### Session 1: planning
- Studied the original repo through three research passes (`.research/features.md`, `architecture.md`, `lessons.md`).
- Chose the stack: Rust agent, Svelte/TypeScript panel and editor, Kotlin WebView shell, WebSocket protocol.
- Owner choices: antislop mode "during", name RustyDeck, calm instrument-panel feel, dark default on the phone,
  editor follows the system theme.
- Wrote `AGENTS.md`, `DESIGN.md`, `BLUEPRINT.md`.
- Owner then decided: MIT license, package id `com.projectfuel.rustydeck`, macOS later.
- Nothing installed or scaffolded yet. No git repo yet.
- Next: M0.1 toolchain setup with the owner.

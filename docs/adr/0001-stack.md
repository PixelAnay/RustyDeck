# ADR 0001: Core stack and architecture

Status: accepted. Covers decisions D-001 to D-010 from BLUEPRINT.md section 21.

## Context
RustyDeck replaces PhoneBox (C# agent, mixed web UI, Android app). The goals are a lighter and faster agent and phone
app, simpler setup, and unlimited customization through plain files and plugins. The phone may be old (Android 5+,
WebView as old as Chromium 80), so the panel must stay small and cheap.

## Decision
| Id | Decision |
|---|---|
| D-001 | The desktop agent is written in Rust. |
| D-002 | The editor is served by the agent to the user's browser. There is no desktop window framework. |
| D-003 | The panel is Svelte 5 and TypeScript, built for Chromium 80. A syntax gate enforces the target. |
| D-004 | The phone app is a thin Kotlin shell around a WebView. |
| D-005 | The wire protocol is a WebSocket with topic subscriptions and JSON merge patches. |
| D-006 | The native shell owns the connection and passes frames to the page through WebMessagePort. |
| D-007 | USB key exchange goes through a DUMP-guarded ContentProvider read over adb. |
| D-008 | Each listener has its own router and its own auth layer. |
| D-009 | Config is TOML split into several files. Secrets live in the OS keyring. |
| D-010 | A small core plus plugins (widget, declarative, command, process, built-in). |

## Consequences
- One small binary with no runtime to install, and low idle memory. Per-OS code needs `cfg`-gated modules.
- No desktop UI framework to maintain. The editor needs a browser and the agent must serve it.
- One widget codebase for the phone, the browser panel and the editor preview. The old-WebView floor limits which
  web features widgets can use.
- Only changed values cross the wire. The protocol is two-way on one connection, so it needs versioning.
- TLS pinning stays in native code and the WebView never touches the network for agent data.
- Route exposure follows from code structure. Adding a route to a non-local listener is a reviewed security decision.
- Integrations can break without breaking the core, at the cost of a plugin API that must stay stable.

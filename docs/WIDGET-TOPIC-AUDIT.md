# Widget topic and action audit

Method: a throwaway agent in real mode (`rustydeck-agent --no-tray --config <temp> --port 47692`, not `--demo`) on the
owner's Windows PC, a Node script on its local WebSocket subscribed to every topic the panel uses, waited 8 s and
recorded the snapshots. Actions were probed with arguments that cannot change anything (wrong value types, unknown
ids) to see whether the id exists and is validated. The live agent was not touched.

Not covered: anything that needs a real service (Home Assistant, MQTT, OBS, GitHub, calendars, feeds) or a phone.
Those topics were checked for the unconfigured state only.

## Topics

"Shape" compares the payload with the SDK types in `web/packages/sdk/src/topics.ts` and `topics-ext.ts`.

| Topic | Widgets | Published | Shape matches | Notes |
|---|---|---|---|---|
| `layout` | all | yes | yes | |
| `settings.public` | appearance shell | yes (from the saved file at startup, bumps on save) | yes | `units`, `clock24h`, `language` (+ `theme` when set). See `topics-appearance.md` |
| `appearance` | appearance shell | **yes, new** | yes | Was never published. See `topics-appearance.md` |
| `caps`, `agent.status` | editor, shell | yes | yes | |
| `sys.cpu` | metric, meters | yes, patches every second | yes | `tempC` is always `null` on Windows: no temperature source exists, so the "CPU temperature" metric always shows No data |
| `sys.mem` | metric, meters | yes | yes | |
| `sys.net` | metric, net, meters | yes | yes | |
| `sys.disk` | metric (editor offers none) | yes | n/a | No widget reads it yet |
| `media.now` | now-playing | yes | yes | Extra fields `app`, `state`, `artwork`. Artwork URL `/asset/<id>` is not served on the Wi-Fi listener (see gaps) |
| `audio.master` | volume | yes | yes | |
| `audio.devices` | audio-mixer | yes | yes | |
| `audio.mic` | microphone | yes | yes | |
| `sys.procs` | processes | yes | yes | `byCpu` is empty in the first snapshot (CPU needs two readings) and fills on the next patch |
| `sys.gpu` | gpu | yes (NVIDIA only) | yes | Other vendors: topic unavailable `not_supported` |
| `sys.privacy` | on-air | yes | yes | |
| `sys.apps` | pc-apps | yes | yes | |
| `sys.power` | power | yes | yes | |
| `rules.state` | rules | yes | yes | |
| `approvals` | approvals, overlay | yes | yes | |
| `inbox` | inbox | yes | yes | |
| `events`, `notify` | shell overlays | yes | yes | |
| `pc.locked` | shell | yes (`false`) | yes | |
| `push.<key>` | value | only after the first push to that key | yes | Before the first push the topic does not exist and the widget stays in its loading state. Web side: show "waiting for a value" after a short time |
| `weather.now`, `weather.forecast` | weather, forecast | **no provider** | n/a | Real mode never published them (only `--demo` did), so both widgets loaded forever. They are now `gone needs_setup`. A real provider (Open-Meteo, place picker, PRIVACY.md entry) is still to build |
| `ha.entities`, `mqtt.values`, `obs.state`, `github.state`, `calendar.agenda`, `feeds.items` | integration widgets | `gone not_configured` until configured | shapes follow `docs/topics-m10.md` (snake_case); the panel types use the same names | Not run against real services |

## Actions

| Action | Widgets | Exists | Notes |
|---|---|---|---|
| `media.playPause`, `media.next`, `media.prev` | now-playing, action-grid | yes | Built in, so they work even when missing from `actions.toml` |
| `audio.master.set`, `audio.master.mute` | volume | yes | Arguments validated (`value` 0 to 100) |
| `audio.default.set`, `audio.session.set`, `audio.session.mute` | audio-mixer | yes | Unknown ids answer `not_available` |
| `mic.set`, `mic.mute` | microphone | yes | |
| `hold.begin`, `approval.answer`, `approval.answerHigh` | approvals, hold buttons | yes | `approval.answerHigh` answers `hold_required` without a nonce, as designed |
| `ha.toggle`, `mqtt.publish`, `obs.setScene`, `obs.record`, `obs.stream` | integration widgets | only once the integration is configured | Before that the agent answers `unknown_action`. The widgets already show their setup state from the `not_configured` topic, so this is only visible if a button is pressed anyway |

## Fixed on the agent side

- Sources no longer count a normal stop as a crash (see `supervisor.rs`, `demand.rs`). This was the
  "task ended, restarting ... returned without being asked to stop" noise for `pc.apps`, `pc.gpu`, `audio`,
  `pc.privacy` and `system.base`.
- `appearance` topic added and published at startup and on change (appearance, themes, font upload or delete).
- Font route served on the Wi-Fi listener for paired devices.
- Weather topics report `needs_setup` instead of silence.

## Gaps left

Agent side:
- No weather provider.
- No CPU temperature on Windows.
- Artwork (`/asset/<id>`) is not served on the Wi-Fi listener. Adding it is a security-model change (SECURITY.md route table), so it needs the owner's decision.
- Integration actions are unknown until configured; the error text could say "set up the integration first".

Web side (for the panel worker):
- `value` widget: no timeout from loading to an empty state for a `push.<key>` that was never pushed.
- Confirm `shell/appearance.ts` accepts `appearance.appearance.schema` (it is part of the payload) and an empty `themes` list. It reads the same payload shape the agent now publishes.
- Not-configured integration widgets and weather/forecast should show the "needs setup" state for `gone needs_setup` and `gone not_configured` (the SDK already maps both).

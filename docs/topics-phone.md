# Phone care topic (agent side)

Contract for the panel in the Android shell. The `phone.care` topic is published by the agent at startup from `phone.toml`
and again on every save. It is not demand-gated: it exists before anyone subscribes, so the first `sub` gets a `snap` at
once. Every listener (local, USB, Wi-Fi paired device, Wi-Fi browser) serves it like any other topic. The panel keeps it
subscribed while the screen is paused.

## Config section `phone`

`/api/config/phone` (TOML file `phone.toml`, `schema = 1`, `If-Match` revisions like every section). A save replaces the
table: send every key you want to keep. The agent refuses the whole save when one value is wrong (400, nothing is
written, nothing is published). Unknown keys are refused too.

Care keys are the names of `CareSettings` in `web/packages/sdk/src/bridge.ts`, and the limits are the ones `Care.kt` clamps to.

| Key | Type | Range | Phone default |
|---|---|---|---|
| `idleDimSec` | whole number | 0 to 86400 (0 = no idle dim) | 0 |
| `dimLevel` | whole number | 1 to 100 | 15 |
| `nightLevel` | whole number | 1 to 100 | 2 |
| `scheduleOn` | bool | | false |
| `nightStartMin`, `nightEndMin` | whole number, minutes since midnight | 0 to 1439 | 1320, 420 |
| `lightNight` | bool | | false |
| `lightOnLux`, `lightOffLux` | number | 0 to 10000, `lightOffLux` above `lightOnLux` | 5, 20 |
| `lockNight` | bool | | false |
| `aod` | bool | | false |
| `blackAtNight` | bool | | true |
| `burnIn` | bool | | false |
| `burnInPx` | whole number | 1 to 4 | 2 |
| `burnInMinutes` | whole number | 1 to 60 | 3 |
| `standby` | bool | | false |
| `standbyAfterSec` | whole number | 10 to 3600 | 60 |
| `batteryReminder` | bool | | false |
| `batteryHoldMin` | whole number | 1 to 1440 | 30 |
| `batteryRepeatHours` | whole number | 1 to 168 | 12 |

Kiosk flags (not part of `CareSettings`, they go to their own bridge methods):

| Key | Bridge method | Note |
|---|---|---|
| `startOnBoot` | `setStartOnBoot` | On Android 10 and later it works only while RustyDeck is the home app. |
| `homeApp` | `setHomeApp` | Android asks the owner which home app to use. |
| `pinned` | `setPinned` | Android asks for confirmation on the phone. |

## Topic `phone.care`

```json
{"idleDimSec": 300, "dimLevel": 20, "lockNight": true, "pinned": true}
```

- The payload is the saved keys from the table above, without `schema`. A key that was never saved is not in the payload,
  so the phone keeps its own default for it. A fresh install publishes `{}`.
- The panel (`web/apps/panel/src/shell/phone-care.ts`) runs only inside the Android shell. It waits 400 ms after a change,
  then calls `setCareSettings` with the care keys that differ from the last push, and `setStartOnBoot`, `setHomeApp` and
  `setPinned` for each kiosk flag that changed. A browser panel never subscribes.
- A value that did not change does not bump the revision. A removed key cannot be un-set on the phone; the editor always
  writes the keys it shows.
- An agent without this section publishes nothing and the panel does nothing.
- `pc.locked` is forwarded by `shell/live.ts` while `lockNight` is on. After the panel applies new care settings it tells
  the page (`onCare`), so turning `lockNight` on starts the forwarding without a reload.
- Source: `crates/rustydeck-agent/src/phone_config.rs` (checks and payload), `config_api.rs` (registration).

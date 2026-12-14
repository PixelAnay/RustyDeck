# Privacy

RustyDeck has no telemetry, no analytics and no accounts. It never sends your data to the project or to anyone else
without you turning a feature on.

## What stays on your machines
- Config is stored in files on your computer. Secrets go to the OS keyring.
- The agent shows data from your own computer on your own phone or browser.
- Secrets are never sent to the phone and never written to logs.

## Outbound connections
Every connection the agent or app makes to something other than your own devices is listed here. A connection that
sends user data must be opt-in. This list is updated in the same change that adds a connection.

| Connection | Destination | Data sent | Default | Added in |
|---|---|---|---|---|
| (none) | | | | |

## Inbound and local connections
| Listener | Reachable from | Notes |
|---|---|---|
| Local HTTP and WebSocket | This computer only (`127.0.0.1`) | Default. Also used through `adb reverse` for USB phones. |
| LAN (`--lan`) | Your network | Off by default. Opt-in flag in the current scaffold. |

The agent does not contact any server on its own today.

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
| Wi-Fi (HTTPS, port 47601) | Your local network | Off by default. Turned on in the editor or with `--lan`. Phones and browsers must pair first (one-time code, 5 minutes). Only paired devices get live data. |

The agent does not contact any server on its own today.

## Announcements on your local network

While the Wi-Fi listener is on, the agent announces itself with mDNS (service `_rustydeck._tcp`) so a paired phone can find it. The announcement contains your computer name, the listener port and the first 16 characters of the certificate fingerprint. It never contains a pairing code or a token. It stops when you turn Wi-Fi off. Nothing is sent outside your local network.

# Privacy

RustyDeck has no telemetry, no analytics, no crash upload and no accounts. It never sends your data to the project or
to anyone else without you turning a feature on or adding a source yourself.

## What stays on your machines
- Config is stored in files on your computer. Secrets go to the OS keyring or a file only you can read.
- The agent shows data from your own computer on your own phone or browser.
- Secrets are never sent to the phone and never written to logs. Integration tokens (Home Assistant, MQTT, GitHub and
  similar) are injected by the agent when it makes a request. The phone and the panel page never see them.

## Outbound connections
Every connection the agent or app makes to something other than your own devices is listed here. A connection that
sends user data is opt-in. This list is updated in the same change that adds a connection.

### Built in
| Connection | Destination | Data sent | Default | Added in |
|---|---|---|---|---|
| Update check and download | `github.com` and `objects.githubusercontent.com` (release files of `PixelAnay/RustyDeck`) | A normal HTTPS request: your IP address and the user agent `rustydeck-agent/<version>`. No identifier, no config, no PC data | **Off.** Happens only when you run `rustydeck-agent --update`. There is no background or daily check | M11.2 |

The update downloads `latest.json`, its `.minisig` signature, then the new `rustydeck-agent-windows-x64.exe` and its
signature. The agent checks the signature with a public key built into the program before it stages anything, and only
installs it the next time it starts. See [SECURITY.md](SECURITY.md).

### Sources you add yourself
These make no connection until you configure them. The destination is the address you type, so the data goes where you
point it. All of them run only while a widget or rule on a page needs them.

| Source | Destination | Data sent | Notes |
|---|---|---|---|
| Home Assistant | The URL you enter (usually your own network) | Your long-lived access token, and service calls you trigger | Entity states are read back and shown on the panel |
| MQTT | The broker you enter | Topics you subscribe or publish, and the credentials you enter | |
| OBS | The OBS WebSocket address you enter (usually `localhost`) | The OBS WebSocket password, and commands you trigger | |
| GitHub | `github.com`, through the `gh` program you already have installed | Whatever `gh` sends for the queries you configured | RustyDeck never sees your GitHub login. `gh` holds it |
| Calendar (ICS) | The calendar URL you enter | A plain GET of that URL | Secret ICS links are stored like other secrets |
| Feeds (RSS and Atom) | The feed URLs you enter | A plain GET of each URL | |
| Declarative plugins | Only the hosts the plugin lists under `permissions.network` and you approved | What the plugin declares, with secrets you gave it | A plugin that lists no hosts cannot make web requests. Changing the list needs your approval again |
| Weather (Open-Meteo) | `api.open-meteo.com` | The latitude and longitude of the place you picked, and the user agent `RustyDeck`. No name, no PC data. Open-Meteo sees your IP address, as any web server does | **Off.** Needs `enabled = true` and a place in the `weather` settings. Runs only while a weather widget is on a page, one request every 10 minutes |
| Weather place search (Open-Meteo) | `geocoding-api.open-meteo.com` | The text you type into the place search, and the user agent `RustyDeck` | Only when you run a search in the editor. Nothing is sent in the background |

Plugins that run a program (command or process providers) can do whatever the permissions you approved allow. Read the
review screen before approving. See [docs/PLUGINS.md](docs/PLUGINS.md) when it is present.

## Inbound and local connections
| Listener | Reachable from | Notes |
|---|---|---|
| Local HTTP and WebSocket | This computer only (`127.0.0.1`) | Default. Also used through `adb reverse` for USB phones. Local webhooks and scripts use this listener |
| USB TLS | This computer only, reached by the phone through `adb reverse` | Needs the phone's device key |
| Wi-Fi (HTTPS, port 47601) | Your local network | Off by default. Turned on in the editor or with `--lan`. Phones and browsers must pair first (one-time code, 5 minutes). Only paired devices get live data. Webhooks from other computers use this listener with a webhook key, once webhooks are enabled |

## Announcements on your local network

While the Wi-Fi listener is on, the agent announces itself with mDNS (service `_rustydeck._tcp`) so a paired phone can find it. The announcement contains your computer name, the listener port and the first 16 characters of the certificate fingerprint. It never contains a pairing code or a token. It stops when you turn Wi-Fi off. Nothing is sent outside your local network.

## Data on disk
| What | Where | Removed by |
|---|---|---|
| Settings, layouts, actions, paired devices (token hashes only) | `%APPDATA%\RustyDeck` | You. The uninstaller keeps this folder |
| Logs (5 daily files) | `%APPDATA%\RustyDeck\logs` | You |
| Certificate and key | `%APPDATA%\RustyDeck` (`usb-cert.pem`, `usb-key.pem`) | Rotating the certificate replaces them |
| A staged update | `%APPDATA%\RustyDeck\update` | Installed or deleted at the next start |

Logs hold no secrets, pairing codes or tokens.

## Phone care

Phone care features (idle dim, night schedule, burn-in shift, battery reminders) are built (M8, not yet verified on a phone). They read the phone's own light sensor and battery level on the phone, keep the result there, and add no outbound connection. Battery or sensor values are not sent to the PC unless a widget you add shows them.


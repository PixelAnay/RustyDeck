# Pairing and devices API

Fixed shapes for the editor Devices screen, the Android pairing UI and the browser panel. The source of truth in code
is the doc comment at the top of `crates/rustydeck-agent/src/pairing/mod.rs`; tests are in
`crates/rustydeck-agent/tests/pairing_http.rs` and `wifi_ws.rs`. All keys are camelCase; times are Unix milliseconds.

## Local router (editor)
Base `http://127.0.0.1:47600`. Every `/api/*` call needs the local session cookie or `Authorization: Bearer <local-token>`.
Errors are `{"error": "<message>"}`: 400 bad input, 404 unknown device, 409 port in use, 503 service missing.

| Request | Body | Reply |
|---|---|---|
| `GET /api/devices` | | `[Device]` |
| `POST /api/devices/{id}/rename` | `{"name": "Kitchen tablet"}` (1 to 40 characters) | `Device` |
| `POST /api/devices/{id}/block` | `{"blocked": true}` (optional, default `true`; `false` unblocks) | `Device` |
| `POST /api/devices/{id}/revoke` | | `204` |
| `POST /api/devices/{id}/layout` | `{"profile": "kitchen"}` or `{"profile": null}` (`[a-z0-9_-]{1,64}`) | `Device` |
| `POST /api/pairing/start` | `{"kind": "android"\|"browser"}` (optional, default `android`) | `PairingStart` |
| `GET /api/pairing/status` | | `PairingStatus` |
| `POST /api/pairing/cancel` | | `PairingStatus` |
| `GET /api/wifi` | | `WifiStatus` |
| `POST /api/wifi` | `{"enabled": bool, "browserPanel": bool, "allowedHosts": [string]}` (all optional) | `WifiStatus` |

`Device`
```json
{"id":"d_0a1b2c3d4e5f","name":"Pixel 7","kind":"android","created":1767000000000,"lastSeen":1767000100000,
 "blocked":false,"layoutProfile":null,"online":true,"info":{"model":"Pixel 7","os":"15","app":"0.1.0","locale":"en-US"}}
```
`lastSeen` is `null` until the first connection. The hub topic `devices.paired` holds the same array as
`GET /api/devices` and is republished on every change and on connect and disconnect (`online`).

`PairingStart` (starting also turns Wi-Fi on)
```json
{"kind":"android","code":"ABCD-EFGH","expiresAt":1767000300000,"expiresInSecs":300,"attempts":10,
 "checkCode":"AB12 CD34","fingerprint":"<64 hex>","port":47601,"hosts":["192.168.1.5"],"name":"MY-PC",
 "qr":"rustydeck://pair?v=1&name=MY-PC&fp=<64 hex>&port=47601&hosts=192.168.1.5&code=ABCDEFGH",
 "link":"<same as qr>","url":null}
```
For `browser`, `url` is `https://<first host>:47601/panel/` and the editor shows `code` for typing. Show `checkCode`
next to the phone's check code so the user can compare them. Starting a second pairing replaces the first.

`PairingStatus`
```json
{"active":true,"kind":"android","code":"ABCD-EFGH","expiresInSecs":212,"attemptsLeft":10,"expired":false,"result":null}
```
`result` is `null`, `{"state":"claimed","deviceId":"d_...","name":"Pixel 7"}`, `{"state":"cancelled"}` or
`{"state":"tooManyAttempts"}`. Poll this (or watch `devices.paired`) to close the dialog when the phone claims.

`WifiStatus`
```json
{"enabled":true,"running":true,"port":47601,"fingerprint":"<64 hex>","checkCode":"AB12 CD34","browserPanel":false,
 "hosts":["192.168.1.5"],"allowedHosts":[],"error":null}
```
`enabled` is the saved preference; `running` is the live listener. `error` holds the last start failure.

## Wi-Fi listener (phones and browsers)
Base `https://<pc>:47601`, certificate pinned by its SHA-256 (`pin`). `Host` must be one of the PC's addresses or names.

### `POST /pair/claim`
Request (max 4 KB):
```json
{"code":"ABCD-EFGH","deviceName":"Pixel 7","kind":"android","publicInfo":{"model":"Pixel 7","os":"15","app":"0.1.0","locale":"en-US"}}
```
`code` is case-insensitive and may contain a dash or spaces. `kind` is `android` (default) or `browser` and must match
the kind the editor started. Only `model`, `os`, `app`, `locale` of `publicInfo` are kept.

Reply for `android` (`200`, `Cache-Control: no-store`; the token is shown once):
```json
{"deviceId":"d_0a1b2c3d4e5f","token":"<64 hex>","pin":"<64 hex>","checkCode":"AB12 CD34","name":"MY-PC","port":47601,"hosts":["192.168.1.5"]}
```
Reply for `browser` (`200`) plus `Set-Cookie: __Host-rd-browser=<64 hex>; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=31536000`:
```json
{"deviceId":"d_0a1b2c3d4e5f","kind":"browser","name":"MY-PC","checkCode":"AB12 CD34"}
```
Errors: `{"error":{"code","message"}}`.

| Status | `code` | Meaning |
|---|---|---|
| 400 | `bad_request` | Malformed body, bad name or kind. The code is not used up. |
| 403 | `invalid_code` | Wrong, already used, burned (10 wrong guesses) or no pairing running. |
| 410 | `expired` | The 5 minutes ran out. |
| 429 | `locked` | This address guessed wrong 5 times. `Retry-After` seconds. |
| 429 | `rate_limited` | Too many requests. `Retry-After` seconds. |
| 503 | `unavailable` | Too many paired devices (limit 32) or the device file cannot be saved. |

### `GET /ws`
WebSocket (`rustydeck.v1`). Phones send `Authorization: Bearer <token>` on the upgrade. Browsers send the cookie; the
browser always adds `Origin`, which must equal the page's origin. No credential or a wrong one gives `401`. The agent
sends `{"t":"bye","reason":"revoked"}` and closes when the device is revoked or blocked, or Wi-Fi is turned off.
Browser sessions cannot run `dangerous` actions or start a hold for one (`not_allowed`).

Also on this listener: `GET /healthz`, and `GET /` plus `GET /panel/*` while `browserPanel` is on. Nothing else.

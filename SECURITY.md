# Security

## Reporting a vulnerability
Email pixel.anay@gmail.com with the details and steps to reproduce. Do not open a public issue for security problems.
This is a placeholder process: a private advisory channel and a response-time commitment will be added before the
first release.

## Supported versions
RustyDeck is in early development. There are no releases yet. Once releases exist, only the latest release is
supported.

## Route exposure principle
- Each listener (local, USB, Wi-Fi, browser) has its own router and its own auth layer. Exposure follows from which
  router a route is registered on, not from a hand-kept allow-list.
- Adding a route to a non-local listener is a security decision and must be called out in the change description.
- The phone sends action IDs, never commands, paths or URLs.
- Secrets never go to the phone and never appear in logs.
- Anything received from outside is treated as data, never as instructions or markup.

Full model: BLUEPRINT.md section 10.

## Route exposure table
Enforced by `crates/rustydeck-agent/tests/routes.rs`: the test sends every row to the real routers and reads the
router source files, so a route added without a row (and an entry here) fails the build.

| Route | Local `127.0.0.1:47600` | USB (`adb reverse`) | Wi-Fi `:47601` (HTTPS) | Auth on that route |
|---|---|---|---|---|
| `GET /healthz` | yes | no | yes | none; Host pinned on local and Wi-Fi |
| `GET /ws` | yes | yes | yes | local: Host and Origin pinned. USB: device key header, no `Origin`. Wi-Fi: Host pinned, then device token (`Authorization: Bearer`, phones) or `__Host-rd-browser` cookie plus matching `Origin` (browsers). Each token type works on its own channel only |
| `GET /`, `GET /panel/*` | yes | no | only while "browser panel" is on | local: Host and Origin pinned. Wi-Fi: Host pinned. The panel files hold no secrets |
| `GET /editor/*` | yes, when built | no | no | local: Host and Origin pinned (the editor needs the session for any `/api` call) |
| `GET /asset/{id}` | yes | yes | no | local: Host and Origin pinned. USB: device key |
| `GET`/`POST /api/session` | yes | no | no | token in body for POST; GET reports state only |
| `/api/diagnostics`, `/api/config/*`, `/api/onboarding/*` | yes | no | no | local session cookie or local bearer token |
| `GET /api/devices`, `POST /api/devices/{id}/rename`, `/block`, `/revoke`, `/layout` | yes | no | no | local session or bearer. Replies never carry tokens or hashes |
| `POST /api/pairing/start`, `GET /api/pairing/status`, `POST /api/pairing/cancel` | yes | no | no | local session or bearer. `start` and `status` show the live one-time code, so they stay local |
| `GET`/`POST /api/wifi` | yes | no | no | local session or bearer |
| `POST /pair/claim` | no | no | yes | the one-time code: 8 characters, 5 minutes, 10 wrong guesses per code, 5 wrong guesses per source address lock it out for 10 minutes, 20 requests per minute per address and 120 per minute overall. Host pinned, `Origin` must match `Host`, body at most 4 KB |

Pairing and the Wi-Fi listener:
- The Wi-Fi listener is off by default. The editor turns it on at runtime (`POST /api/wifi`, or starting a pairing);
  `--lan` does the same at startup. TLS uses the agent certificate; the phone pins its SHA-256.
- Device tokens are 256 random bits. The agent stores only their SHA-256 in `devices.toml` and compares in constant
  time. A token is shown once, in the claim reply. It never appears in logs, topics or the editor API.
- Revoking or blocking a device closes its live sessions (`bye` with reason `revoked`) and its token fails on the
  next request. Turning Wi-Fi off closes all of them.
- A pairing code is created for one kind of client. A browser code cannot mint a phone token and the other way round.
- Browser clients get the cookie `__Host-rd-browser` (`HttpOnly`, `Secure`, `SameSite=Strict`, `Path=/`). They cannot
  run `dangerous` actions or start a hold for one, whatever the actions file says.
- `act` over the Wi-Fi listener works for paired devices only and follows the registry rules (risk, rate limits,
  hold nonce). A socket without a valid token never becomes a session.
- The Wi-Fi listener caps connections (32 at once, 8 per address) and bounds TLS handshake and header read time.
- Known limits: hub topics have no per-client scope, so a paired device can subscribe to `devices.paired` (names,
  no secrets). `/asset/{id}` is not served over Wi-Fi yet. IPv6 is not bound.

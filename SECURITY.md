# Security

## Reporting a vulnerability
Email pixel.anay@gmail.com with the details and steps to reproduce. Do not open a public issue for security problems.
This is a placeholder process: a private advisory channel and a response-time commitment will be added before the
first release.

## Supported versions
RustyDeck is in early development. Only the latest release is supported.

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
| `GET /asset/{id}` | yes | yes | yes | local: Host and Origin pinned. USB: device key. Wi-Fi: paired device token or browser cookie, read only (same layer as the font route, no Origin needed for this GET). Ids come only from the agent's own in-memory asset store (`art-` plus hex), nothing is read from a path. 2 MB per asset, content type sniffed from the bytes (images, else `application/octet-stream`), `nosniff` (BLUEPRINT D-026) |
| `GET`/`POST /api/session` | yes | no | no | token in body for POST; GET reports state only |
| `/api/diagnostics`, `/api/config/*`, `/api/onboarding/*` | yes | no | no | local session cookie or local bearer token |
| `GET /api/devices`, `POST /api/devices/{id}/rename`, `/block`, `/revoke`, `/layout` | yes | no | no | local session or bearer. Replies never carry tokens or hashes |
| `POST /api/pairing/start`, `GET /api/pairing/status`, `POST /api/pairing/cancel` | yes | no | no | local session or bearer. `start` and `status` show the live one-time code, so they stay local |
| `GET`/`POST /api/wifi` | yes | no | no | local session or bearer |
| `POST /pair/claim` | no | no | yes | the one-time code: 8 characters, 5 minutes, 10 wrong guesses per code, 5 wrong guesses per source address lock it out for 10 minutes, 20 requests per minute per address and 120 per minute overall. Host pinned, `Origin` must match `Host`, body at most 4 KB |
| `POST /api/push/{key}`, `DELETE /api/push/{key}`, `POST /api/notify`, `POST /api/goto/{page}`, `POST /api/refresh` | yes | no | no | webhook calls. Open to local programs by default (BLUEPRINT 10.3; Host and Origin pinned, so a web page cannot send them); with `requireKey` they need the webhook key or the local session. Body at most 16 KB |
| `/hook/push/{key}`, `/hook/notify`, `/hook/goto/{page}`, `/hook/refresh` (same calls) | no | no | only while "remote webhooks" is on (default off, 404 otherwise) | webhook key in `Authorization: Bearer wh_...`: 32 random bytes, stored as a SHA-256 hash, compared in constant time, shown once, separate from device tokens and the local token. 30 requests per second, 10 bad keys lock the routes for 60 s. Host pinned, body at most 16 KB |
| `GET`/`PUT /api/webhooks`, `POST /api/webhooks/key`, `/api/inbox*`, `POST /api/rules/pause`, `POST /api/rules/{id}/test` | yes | no | no | local session or bearer. `webhooks/key` returns the new key once. `rules/{id}/test` with `run` runs the rule's actions |
| `/api/plugins*` (list, install from folder or zip, enable, disable, settings, secrets, run action), `GET /api/approvals` | yes | no | no | local session or bearer. Install reads a folder path the editor sends, so it stays local. Zip body at most 26 MB (500 files, 20 MB unpacked, no `..`, no symlinks). Secret routes are write-only. Refusals answer 422 with a sentence (403 stays for Host, Origin and session failures) |
| `POST /api/hooks/{plugin}/permission` | yes | no | no | local session or bearer (the hook program reads `local-token`). Waits for an answer on the panel, times out as deny. Body at most 64 KB |
| `GET /api/integrations`, `PUT`/`DELETE /api/integrations/secrets/{name}`, `POST /api/integrations/feeds/import-opml` | yes | no | no | local session or bearer. Secrets are write-only (the overview says only whether one is set); names are a fixed list plus `calendar.url.<source id>`. OPML body at most 1 MB |
| `GET /api/fonts`, `POST /api/fonts/{family}`, `POST /api/fonts/{id}/delete` | yes | no | no | local session or bearer. Upload at most 4 MB, 30 fonts, type decided by the file's first bytes (`ttf`, `otf`, `woff2`), id is a slug of the family so it never reaches a path |
| `GET /api/weather/search?q=` | yes | no | no | local session or bearer. Sends only the query text (2 to 80 plain characters) to `geocoding-api.open-meteo.com`. At most 10 searches per 10 seconds (429 after that), up to 8 results, upstream body capped at 256 KB. Not routed on the USB or Wi-Fi listeners |
| `GET /asset/font/{id}` | yes | yes | yes | local Host and Origin pinned, USB device key. Wi-Fi: paired device token or browser cookie, read only (a same-origin font fetch sends no Origin header, so that one GET accepts the cookie without it). Served with its own font type and `nosniff` |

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
- `link.open` (risk `confirm`, 4 per second) opens a link of a GitHub, feed or calendar item on the PC. The phone sends
  `{topic, id}` only. The agent looks the id up in its own table of the last payload it published for that topic
  (URLs are removed from the payload, items carry `id` and `linked`), accepts only `http` and `https`, and opens it
  with `ShellExecuteW` (Windows) or `xdg-open`/`open` with the URL as one argument, never through a shell (BLUEPRINT D-027).
- The Wi-Fi listener caps connections (32 at once, 8 per address) and bounds TLS handshake and header read time.
- Known limits: hub topics have no per-client scope, so a paired device can subscribe to `devices.paired` (names,
  no secrets). IPv6 is not bound.

## Release integrity and updates

What protects a download, from the build to your PC:

- **Checksums.** Every release has `SHA256SUMS.txt` for the zip, the APK, the installer and the bare agent exe.
- **Signatures.** Each of those files has a `.minisig` file made with the project's minisign key. Verify with
  `minisign -Vm <file> -P <public key>` (the public key is published in the release notes and in
  `crates/rd-update/src/lib.rs`, constant `PUBLIC_KEY`). Until the key is created the constant is a placeholder and the
  agent refuses every update.
- **Provenance.** Release files carry a GitHub build provenance attestation:
  `gh attestation verify <file> --repo PixelAnay/RustyDeck` proves the file was built by the release workflow from this
  repository.
- **Windows code signing.** Not in place yet. SmartScreen warns. Plan: [docs/SIGNING.md](docs/SIGNING.md).
- **The APK** is debug-signed until a permanent release key exists. It is a test build.
- **Self-update** (`rustydeck-agent --update`, never automatic): downloads `latest.json` and its signature, verifies
  the signature with the embedded public key, then downloads the new exe and checks its size, its SHA-256 from the
  signed manifest and its own signature. Only then is it staged. It is installed at the next start. Rules: `https`
  only, a downgrade or the same version is refused, a staged file that changed on disk is deleted, and nothing runs
  from a build with the placeholder key. The update replaces `rustydeck-agent.exe`. The old exe stays beside it as
  `rustydeck-agent.exe.old` until the next start. Panel and editor files are not changed by it.
- **Release workflow** creates a **draft** release only. A person checks it and publishes it.

## Certificate rotation

The agent has one TLS certificate (ECDSA P-256, self-signed). Phones pin its SHA-256 fingerprint. Rotation replaces the
certificate and key, then re-pins phones that are plugged in (`crates/rustydeck-agent/src/rotate.rs`). Details, and what
it means for the wire protocol: [docs/certificate-rotation.md](docs/certificate-rotation.md).

- USB phones are re-pinned over adb. A phone that is unplugged at that moment gets the new pin the next time it links.
- Phones paired over Wi-Fi hold the old pin and refuse the new certificate. They must pair again.
- Rotate when a computer or its config folder may have been copied or exposed.

## Webhooks, plugins and integrations

These add routes and code paths. The rules that apply to all of them:

- A route on a non-local listener is a security decision. It gets a row in the route table above in the same change,
  and `crates/rustydeck-agent/tests/routes.rs` fails the build without it.
- Webhook routes (`/api/push`, `/api/notify`, `/api/goto`, `/api/run`) are local by default. On the Wi-Fi listener
  they need the webhook key, which is separate from device tokens and browser cookies. Running a shortcut from
  a webhook (`/api/run`) is opt-in, and only by id.
- A plugin is data until you approve it. The review screen lists its permissions in plain language. Approval pins the
  hash of the plugin files. A change to the files or the permissions needs a new approval. Declarative providers can
  reach only hosts listed in `permissions.network`.
- Widget plugins run in a sandboxed iframe with a restrictive CSP and talk to the panel through a message API only.
- Integration secrets stay in the agent. Replies and topics to the phone never contain them.
- Text from feeds, calendars, web services and plugins is shown as text, never as markup.

## Phone care

Phone care (M8). Kiosk and screen-pinning features act only on the phone app itself. They add no agent route. If one ever needs a new route, it gets a row in the route table in the same change.


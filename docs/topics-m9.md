# Plugins and approvals: topics, actions and REST (M9)

For the editor, panel and widget work. Sources: `crates/rustydeck-agent/src/plugins_api.rs`,
`crates/rd-plugins/src/` (`manifest.rs`, `store.rs`, `manager.rs`, `approvals.rs`, `process.rs`) and
`crates/rustydeck-agent/src/actions.rs`. For writing a plugin see [PLUGINS.md](PLUGINS.md).

## Hub topics

### `plugin.<id>.<topic>`
One topic per `[[provider.topics]]` entry of an enabled plugin. The payload is whatever the plugin publishes. The
agent adds the prefix; a plugin cannot publish a topic its manifest did not declare.

- A plugin runs only while a panel subscribes to one of its topics (plus a 10 second grace period). Subscribing is
  what starts it.
- When the plugin stops, is disabled or fails, the topic is marked unavailable with a reason: `plugin stopped`,
  `the plugin stopped; restarting`, `the plugin cannot start`, or the error text of a failed poll or the plugin's own
  `unavailable` reason.
- There is no hub topic that lists plugins or reports their state. Use `GET /api/plugins` (below). The `running`
  list there names the plugins that are loaded.

Topics of the first-party plugins:

| Topic | Payload |
|---|---|
| `plugin.ai-claude-code.sessions` | `{provider, active, sessions: [{id, project, model, status, lastTool, updatedAt, messages, tokens}]}` |
| `plugin.ai-claude-code.quota` | `{provider, estimate: true, windowHours, requests, tokens, counted, limit, percent, resetsAt}` |
| `plugin.ai-claude-code.hook` | `{supported: true, installed, settingsPath, backupExists}` |
| `plugin.ai-codex.sessions` | `{provider, active, sessions: [{id, project, model, status, lastTool, updatedAt, totalTokens, contextWindow}]}` |
| `plugin.ai-codex.quota` | `{provider, estimate: false, reportedAt, primary, secondary}` (windows are `{usedPercent, windowMinutes, resetsAt}` or `null`) |

`status` is `idle`, `tool`, `waiting` or `working`. Unknown numbers are `null`, never `0`. Field details are in
PLUGINS.md section 10.

### `approvals`
Always present, even with no plugins. Published again on every change.

```json
{ "seq": 7,
  "pending": [
    { "id": "ap3-18f2a1b2c3d", "plugin": "ai-claude-code", "tool": "Bash",
      "title": "Claude Code wants to use Bash",
      "risk": "normal|high", "holdRequired": false,
      "createdAt": 1700000000000, "expiresAt": 1700000060000,
      "detail": "git status" } ] }
```

- `seq` increases by one each time the list changes (a request arrives, is answered, times out or is cancelled).
- `id` is `ap<counter>-<hex of the creation time in ms>`. Use it as given.
- `risk` is `high` when the agent's classifier flags the call (see PLUGINS.md section 10.3). `holdRequired` is `true`
  exactly when `risk` is `high`.
- `title` and `tool` are cleaned of control characters and cut to 300 characters.
- `detail` (the command or file path) exists only when the plugin's `showPrompt` setting is on. Do not assume it.
- `createdAt` and `expiresAt` are Unix milliseconds. The default timeout is 60 seconds.
- At most 20 requests can be pending. A 21st is denied at once with the reason `too many pending approvals`.

## Actions

Plugin actions are registered in the agent's action registry whenever the set of loaded plugins changes. Only
actions of enabled plugins exist. Run them over the WebSocket with `{"t": "act", "req": n, "action": "<id>", "args":
{...}}`. The reply is a `res` message: `{ok: true}` or `{ok: false, error: {code, message}}`.

### `plugin.<id>.<action>`
- Registered with the `label` and `risk` from the manifest (`safe`, `confirm` or `dangerous`) and a limit of 4 calls
  per second.
- A `dangerous` plugin action needs a hold (below), like any dangerous action.
- Arguments over 16 KB are refused (`invalid_args`).
- Over the WebSocket the `res` has no data. Only `POST /api/plugins/{id}/actions/{action}` returns the action's data.
- The plugin's own error text becomes the `message` of a `failed` error.
- The action executor times out after 5 seconds (`timeout`), even though a process provider is given 30 seconds.

### `approval.answer`
- Risk `safe`, 4 calls per second.
- Args: `{"id": "<approval id>", "decision": "allow" | "deny"}`.
- Answers a pending approval. For a `high` risk request, `deny` works but `allow` fails with `hold_required`.

### `approval.answerHigh`
- Risk `dangerous`, 4 calls per second. It is always enabled; the actions file cannot turn it off.
- Args: `{"id": "<approval id>", "decision": "allow" | "deny", "nonce": "<from hold.begin>"}`.
- The agent checks the hold first, then answers like `approval.answer` with the hold counted as given. It also works
  for normal requests.
- Only a caller that is allowed to run dangerous actions can use it. Otherwise: `not_allowed`
  (`this device is not allowed to run dangerous actions`). A comment in the source says browser panels cannot use it,
  so a high risk allow works only on a phone.

### `hold.begin`
Starts a hold on a dangerous action. Args: `{"action": "approval.answerHigh"}`. Reply `data`:

```json
{ "nonce": "<32 hex characters>", "minHoldMs": 500, "ttlMs": 30000 }
```

The panel keeps the user pressing for at least `minHoldMs`, then sends the action with `nonce` in `args`.

- The nonce is single use. It is spent whether or not the action accepts it.
- It is bound to the session and to the action id it was issued for.
- It is refused if used before `minHoldMs` (`the hold was too short`) or after `ttlMs` (`the hold expired`).
- `hold.begin` itself is limited to 2 calls per second per session, and 64 nonces can be outstanding.
- Asking a hold for an action that is not dangerous fails with `invalid_args` (`this action does not need a hold`).

### Limits that apply to every action
Checked in this order: the action exists, the caller is trusted, the action is enabled, rate limits (20 calls per
second for a whole session, then the per-action limit), the hold (dangerous only), then execution.

## Error codes

Wire codes of a failed `act` (`error.code`):

| Code | Meaning |
|---|---|
| `unknown_action` | No action with that id. For plugin actions this includes plugins that are not enabled. |
| `not_allowed` | The caller or action is not allowed: untrusted connection, action turned off, dangerous action on a device without that right, invalid or short or expired hold, or a plugin that is not enabled. |
| `rate_limited` | Per-session, per-action or `hold.begin` limit hit, or too many outstanding nonces. |
| `hold_required` | A dangerous action (or a high risk `allow` through `approval.answer`) came without a hold. |
| `invalid_args` | Missing or bad arguments: no `id`, `decision` not `allow` or `deny`, an unknown plugin action, arguments over 16 KB. |
| `not_available` | The plugins are not running, or the approval id is not pending (`this approval is not pending (it may have timed out)`), or the plugin is not installed. |
| `failed` | The plugin reported an error, a network or file error, a version conflict, or the plugin did not answer in 30 seconds. |
| `timeout` | The action took longer than 5 seconds. |

How plugin errors map to wire codes: invalid manifest or arguments to `invalid_args`, plugin not installed to
`not_available`, denied (not enabled, platform, plain http, host not allowed, command provider action) to
`not_allowed`, everything else to `failed`.

## REST

All routes are on the local listener only (`127.0.0.1`, under `/api`) and need the local session auth. They are not
on the USB or Wi-Fi listeners. Every error reply is `{"error": "<message>"}`.

If the plugin store could not be opened at start, every route returns 503 `plugins are not available`.

| Call | Body | Reply |
|---|---|---|
| `GET /api/plugins` | none | `{plugins: [Review], running: [id]}` |
| `POST /api/plugins/install` | `{path}` (a folder on this computer; JSON body up to 64 KB) | `InstallOutcome` |
| `POST /api/plugins/install-zip` | the zip bytes (up to 26 MB; the store also refuses zips over 25 MB) | `InstallOutcome` |
| `GET /api/plugins/{id}` | none | `{review, settings, secrets: [{key, set}], running}` |
| `DELETE /api/plugins/{id}` | none | 204. Deletes the files, state and secrets. |
| `POST /api/plugins/{id}/enable` | `{hash}` | the updated `Review` |
| `POST /api/plugins/{id}/disable` | none | 204 |
| `GET /api/plugins/{id}/settings` | none | `{settings: {key: value}}` (no secrets; defaults filled in) |
| `PUT /api/plugins/{id}/settings` | `{settings: {key: value}}` | `{settings}` after saving; the plugin restarts |
| `PUT /api/plugins/{id}/secrets/{key}` | `{value}` (1 to 4096 characters) | `{key, set: true}` |
| `DELETE /api/plugins/{id}/secrets/{key}` | none | 204 |
| `POST /api/plugins/{id}/actions/{action}` | optional JSON args | `{ok: true, data}` |
| `GET /api/approvals` | none | `{pending: <count>}` |
| `POST /api/hooks/{plugin}/permission` | `{tool, input?, session?}` (up to 64 KB) | `{decision, reason}` |

Secret reads do not exist: `GET` shows only whether a secret is set. `PUT` and `DELETE` for a key that is not a
`secret` setting of the plugin return 422 `that is not a secret setting of this plugin`.

### `Review`
`{id, name, version, author, license, description, kind, runsCode, warnings, hosts, reads, topics, actions, settings,
secrets, widgets, hash, enabled, approved, disabledReason}`

- `kind` is `declarative`, `command`, `process` or `null`.
- `topics` holds full topic names (`plugin.<id>.<topic>`). `actions` holds `{id, action, label, risk}` where `action`
  is the full action id (`plugin.<id>.<action>`).
- `settings` lists non-secret settings `{key, type, label, default}`. `secrets` lists secret keys only.
- `approved` is true only when the current files match the approved hash. `enabled` and `disabledReason` come from
  the saved state.

### `InstallOutcome`
`{id, updated, review, diff}`. `diff` is `{addedHosts, removedHosts, addedReads, addedActions, nowRunsCode}` and is
empty for a first install. A new install and an update are both left disabled and unapproved.

### Action run from the editor
`POST /api/plugins/{id}/actions/{action}` runs a plugin action and returns its data. It refuses `dangerous` actions
with 422 `dangerous actions need a hold on the phone`.
The plugin must be enabled (otherwise 422 with the message: plugin <id> is not enabled).

### The permission hook route
`POST /api/hooks/{plugin}/permission` is what the Claude Code hook calls. It does not return until a panel answers or
the timeout passes.

- 422 `this plugin is not enabled` if the plugin is not loaded.
- Reply `{decision: "allow" | "deny" | "ask", reason}`.
- `ask` with `no panel is connected` when no panel session is open. The hook then prints nothing and the tool asks in
  its own terminal.
- `deny` with `timed out` after the approval timeout (60 seconds), `too many pending approvals`, `cancelled` (the
  agent stopped) or `the request was cancelled`.
- `allow` or `deny` with `allowed on the panel` or `denied on the panel` after a panel answered.
- The card's title is `<label> wants to use <tool>`, where the label is `Claude Code` for `ai-claude-code`, `Codex`
  for `ai-codex` and the plugin id otherwise. The detail line is the first of `command`, `file_path`, `path`, `url` or
  `pattern` in `input`, and it is shown only when the plugin's `showPrompt` setting is on.
- This is a security-relevant route: it sits on the local listener only and needs the local token (the hook reads it
  from the `local-token` file).

## HTTP status codes

| Status | Cause |
|---|---|
| 200 | Success with a body. |
| 204 | Success without a body (uninstall, disable, secret delete). |
| 404 | The plugin is not installed (message: plugin <id> is not installed). |
| 409 | `enable` with a hash that no longer matches the files (`the plugin changed since it was reviewed; open the review again`). |
| 422 | Invalid manifest, files or arguments. Denied cases: the plugin is not enabled, the platform is not supported, a dangerous action from the editor, a bad secret key or value. |
| 500 | A plugin failed while running an action (including the plugin's own error text), or a file or keyring error. |
| 503 | Plugins are not available (the store could not be opened). |

Request bodies over the route's limit are refused by the server before the handler runs.

## Where this is tested

- `crates/rustydeck-agent/src/plugins_api.rs` (unit tests): the hub bus, notices to the inbox, the split of
  `approval.answer` and `approval.answerHigh` by risk.
- `crates/rd-plugins/src/approvals.rs` (unit tests): pending list, hold rule, timeout, cancel.
- `crates/rustydeck-agent/src/actions.rs` (unit tests): holds, nonces, rate limits.
- `crates/rd-plugins/tests/ai_plugins.rs`: the AI plugins end to end with fixture logs.

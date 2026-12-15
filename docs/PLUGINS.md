# Writing RustyDeck plugins

A plugin is a folder with a `plugin.toml` and, depending on its kind, a program. The agent loads it only after you
have reviewed and approved its exact files. This guide covers the manifest, installing, approval, the three provider
kinds, the SDKs, the example plugin and the two first-party AI plugins.

Source of truth: `crates/rd-plugins/` (store, manifest, providers, approvals) and
`crates/rustydeck-agent/src/plugins_api.rs` (REST routes and action routing). REST routes, topics and error codes are
listed in [topics-m9.md](topics-m9.md).

Not covered here: widget plugins. A manifest may list `[[widgets]]` and the store checks that the files exist, but the
panel sandbox for them is a separate milestone (M9.2).

## 1. Folder layout and manifest

```
my-plugin/
  plugin.toml
  my-program.exe      (command and process plugins)
```

`plugin.toml` fields:

| Field | Required | Rule |
|---|---|---|
| `id` | yes | 2 to 40 characters: lowercase letters, digits and `-`. Starts with a letter. No trailing `-`, no `--`. |
| `name` | yes | At most 80 characters. |
| `version` | yes | `major.minor.patch`, for example `1.0.0`. A `-` or `+` suffix is allowed. |
| `api` | yes | Must be `1`. Any other value is rejected. |
| `author`, `license` | no | Free text, shown in the review. |
| `description` | no | At most 500 characters. |
| `[provider]` | no | See sections 5 to 7. A plugin without a provider can still list widgets. |
| `[[settings]]` | no | See below. |
| `[permissions]` | no | `network` and `reads`, see section 4. |
| `[[widgets]]` | no | `type`, `manifest`, `entry`. Paths must stay inside the plugin folder and the files must exist. |

### Provider

```toml
[provider]
kind = "declarative"      # or "command" or "process"
command = "run.exe"       # command and process only
args = ["--flag"]         # command and process only
platforms = ["windows"]   # optional; empty means every platform

[[provider.topics]]
id = "greeting"           # letters, digits, - _ . ; at most 48 characters; unique
every = 10                # seconds, minimum 5

[[provider.actions]]
id = "go"                 # same id rules as topics
label = "Go"              # shown in the editor; defaults to the id
risk = "safe"             # safe (default), confirm or dangerous
```

- `command` must be a relative file name inside the plugin folder (no `..`, no backslash, no drive letter).
  `/` for sub-folders is fine.
- `platforms` uses `windows`, `linux` or `macos`. Enabling a plugin on a platform that is not listed is refused.
- A topic can also have `schema` (a relative path to a file in the plugin). An action can have `args` (also a
  relative path). The store checks that these files exist.

### Settings

```toml
[[settings]]
key = "city"
type = "text"             # text, number, bool, secret or choice
label = "City"
default = "Zurich"
```

- Keys follow the same id rules as topics. Keys must be unique.
- A `secret` setting cannot have a default. Secrets are stored in the OS keyring on Windows (on other platforms the agent keeps them in memory only, so they are lost on restart) and never appear in the
  review, in `GET /api/plugins/{id}/settings`, or on the phone.
- Saving settings checks the type: `number` needs a JSON number, `bool` a boolean, every other type a string of at
  most 2000 characters. Unknown keys and secret keys are refused.
- Changing settings restarts the plugin.

## 2. Install, review and approval

Installing never starts a plugin. The steps:

1. **Install** from a folder or a zip. The files are copied to a staging area, validated, then moved to
   `<config dir>/plugins/installed/<id>/`.
   - Folder: `POST /api/plugins/install` with `{"path": "C:\\path\\to\\my-plugin"}`. `plugin.toml` must be in that
     folder or in its only child folder.
   - Zip: `POST /api/plugins/install-zip` with the raw zip bytes as the body. Same layout rule. At most 25 MB.
   - Limits for both: 500 files, 20 MB in total, 10 MB per file. Links (symlinks) are refused. In a zip, entry names
     that escape the folder are refused.
2. **Review.** The install reply has a `review` with the name, author, kind, whether it runs code, warnings, hosts,
   reads, topics, actions with their risk, settings, secret keys and a `hash`. A command or process plugin shows
   this warning: it runs a program on your computer with your user rights, so enable it only if you trust the author.
   A declarative plugin shows that it only contacts the listed hosts.
3. **Approve and enable.** `POST /api/plugins/{id}/enable` with `{"hash": "<the hash you reviewed>"}`. The store
   hashes the folder again. If it differs from the hash you sent, the call fails with 409 and you must review again.
   If the plugin does not list this platform, the call fails with 422.

### The hash

The hash is SHA-256 over every file in the folder, sorted by relative path. For each file it covers the path, the
content length and the content. The approved hash is saved in `plugins/state.json`.

- On every load, the store hashes the files again. If they no longer match the approved hash, the plugin is turned
  off and the reason is `files changed since approval; review and enable again`.
- Installing a plugin with an id that already exists replaces the files, **clears the approval and turns the plugin
  off** (reason `updated: review and enable again`). The reply has `updated: true` and a `diff` of what the new
  version asks for: `addedHosts`, `removedHosts`, `addedReads`, `addedActions` and `nowRunsCode`.
- If `state.json` cannot be read, every plugin starts disabled.

Disable with `POST /api/plugins/{id}/disable`. Uninstall with `DELETE /api/plugins/{id}`, which also deletes the
plugin's secrets from the keyring.

## 3. When a plugin runs

Plugins are demand-driven. A plugin's task is loaded when it is enabled, but its program or polling only runs while a
connected panel watches one of its topics, or for a 10 second grace period after the last watcher or action.
Process providers are stopped after the grace period and started again on demand. When a plugin stops, its topics
are marked unavailable with the reason `plugin stopped`.

Topics are named `plugin.<id>.<topic>`. Actions are named `plugin.<id>.<action>` (see [topics-m9.md](topics-m9.md)).

## 4. Permissions

```toml
[permissions]
network = ["api.example.com", "*.example.org", "192.168.1.5:8080"]
reads = ["plugin.my-plugin.state"]
```

- `network`: `host` or `host:port`. A host without a port allows any port. `*.example.com` allows sub-domains but not
  `example.com` itself. Letters, digits, `.`, `-` and `*` only.
  - Enforced for declarative providers (every URL is checked, before and after placeholders are filled in).
  - For command and process providers it is shown in the review only. The program is not sandboxed.
- `reads`: topic names the plugin says it reads. Shown in the review. An entry that starts with `plugin.` must be one
  of the plugin's own topics.

## 5. Declarative provider (HTTP poll)

No code runs on your computer. The agent polls a JSON API and maps fields.

```toml
id = "weather"
name = "Weather"
version = "1.0.0"
api = 1

[provider]
kind = "declarative"

[[provider.topics]]
id = "now"
url = "https://api.example.com/v1/now?city={setting.city}"
method = "GET"            # GET (default), POST, PUT, DELETE or PATCH
every = 60
[provider.topics.headers]
Authorization = "Bearer {secret.apikey}"
[provider.topics.map]
temp = "$.main.temp"
wind = "$.wind.speed"

[[provider.actions]]
id = "refresh"
url = "https://api.example.com/v1/refresh"
method = "POST"
body = "{\"key\":\"{secret.apikey}\"}"

[permissions]
network = ["api.example.com"]

[[settings]]
key = "city"
type = "text"
label = "City"
default = "Zurich"

[[settings]]
key = "apikey"
type = "secret"
label = "API key"
```

Rules:

- A topic needs `url`, a non-empty `map` and an `every` of at least 5 seconds. If `every` is missing the agent
  polls every 60 seconds. The actual interval is never shorter than the rate a panel asks for.
- An action needs `url`. `method` and `body` are optional. A declarative action returns no data.
- A plugin with actions must list `permissions.network`.
- The host part of a URL must be in `permissions.network` and cannot contain placeholders.
- `http://` is allowed only for this computer (`localhost`, `127.*`, `[::1]`). Everything else needs `https://`.
- Placeholders: `{setting.<key>}` and `{secret.<key>}`. They work in the URL, header values and the action body. In
  a URL the value is percent-encoded, so a setting cannot change the host or path structure. In headers and bodies
  the value is inserted as is. A placeholder with no value fails the poll with `` `secret.key` is not set ``.
- `map` maps an output field to a JSON path in the response. Supported paths: `$`, `.key`, `["key"]` or `['key']`,
  and `[0]`. There are no wildcards or filters. A path that finds nothing gives `null` for that field, never `0`.
- The response must be JSON with a 2xx status. Other statuses fail with `the server answered <status>`.
- Limits: 10 s connect, 30 s total, no redirects, 4 MB response.
- Errors never include the URL, so a secret in a URL cannot leak into logs or topics.
- After a failed poll the topic is marked unavailable and the next try waits longer (the interval times 2 for each failure in a row, up to 5 minutes). A good poll resets this.
- Secrets are filled in by the agent. They never go to the phone.

Set a secret with `PUT /api/plugins/{id}/secrets/{key}` and body `{"value": "..."}` (1 to 4096 characters).

## 6. Command provider

The agent runs a program for each poll and publishes what it prints.

```toml
[provider]
kind = "command"
command = "hello.cmd"
platforms = ["windows"]

[[provider.topics]]
id = "greeting"
every = 10
args = ["--topic", "greeting"]   # optional; replaces provider.args for this topic
```

- Every topic needs `every` (5 seconds or more).
- The program must print one JSON value on stdout and exit with code 0. Any other exit code, output that is not
  JSON, or more than 256 KB of output makes the poll fail and the topic unavailable.
- Timeout: 10 seconds, then the program is killed.
- No shell is used. Arguments are passed as given.
- The program starts in the plugin folder. It sees only a short list of environment variables (`PATH`, `PATHEXT`,
  `SystemRoot`, `USERPROFILE`, `HOME`, `APPDATA`, `LOCALAPPDATA`, `TEMP`, `TMP`, `TMPDIR`, `LANG`, `USERNAME`, `USER`,
  `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `windir`). Settings and secrets are not passed to command providers.
- The program is looked up inside the plugin folder first. On Windows a name without an extension also tries `.exe`.
  If a name has no `/` and is not found there, the folder of the agent executable is tried (how first-party helpers
  are found).
- Command providers cannot run actions. A call to one fails with `this plugin cannot run actions`.

## 7. Process provider (JSON-RPC over stdio)

A long-running program that talks to the agent over stdin and stdout. Use it for push-style data and for actions.

```toml
[provider]
kind = "process"
command = "my-plugin.exe"
args = ["serve"]

[[provider.topics]]
id = "state"

[[provider.actions]]
id = "toggle"
label = "Toggle"
risk = "confirm"
```

Wire format: one JSON object per line (JSON-RPC 2.0 notifications, no replies). A line longer than 512 KB is dropped.
Anything the program writes to stderr goes to the agent's debug log and nowhere else.

Agent to plugin:

| `method` | `params` |
|---|---|
| `initialize` | `{api, settings, secrets, locale, host}`. `locale` is `"en"`. `host` is `{port, configDir, tokenFile}`: the agent's local port, its config folder and the path of the local token file. |
| `demand` | `{topic, every}`. `every` is the fastest rate in milliseconds that a panel asked for (0 when no rate was requested), or `null` when nobody watches the topic any more. |
| `act` | `{id, action, args}`. Reply with `result`. |
| `shutdown` | none. The program should exit. After 2 seconds the agent kills it. |

Plugin to agent:

| `method` | `params` |
|---|---|
| `publish` | `{topic, value}`. `topic` is the local id from the manifest. |
| `unavailable` | `{topic, reason}` |
| `log` | `{level, message}`. `error` and `warn` are kept at those levels, anything else is `info`. |
| `notify` | `{title, text, level}`. Goes to the toast and the inbox. |
| `result` | `{id, ok, data}` or `{id, ok: false, error}` for an `act`. |

Rules:

- A `publish` or `unavailable` for a topic the manifest did not declare is dropped and logged.
- An `act` times out after 30 seconds (`the plugin did not answer in time`). Action arguments over 16 KB are
  refused.
- If the program exits, its topics are marked unavailable (`the plugin stopped; restarting`) and the agent restarts
  it on demand, waiting 2, 4, 8 ... up to 60 seconds between tries.
- The program is stopped after the idle grace period when no topic is watched.
- Start only what you need in `demand`. Stop work when `every` is `null`.
- The environment is the same short list as for command providers. Settings and secrets arrive only through
  `initialize`.
- A process provider's program is not sandboxed. The review warns about this.

## 8. SDKs

Three single-file helpers in `plugins/sdk/`. They implement section 7 and nothing else. Each reads `settings`,
`secrets` and `host` from `initialize` and replies to `act` with `result` for you.

**Python** (3.8+), `plugins/sdk/python/rustydeck_plugin.py`:

```python
from rustydeck_plugin import Plugin
plugin = Plugin()

@plugin.on_demand
def demand(topic, every_ms):          # every_ms is None when nobody watches the topic
    if every_ms is not None:
        plugin.publish(topic, {"hello": "world"})

@plugin.on_act
def act(action, args):                # return data, or raise to report an error
    return {"done": action}

plugin.run()
```

Also available: `on_initialize`, `on_shutdown`, `unavailable(topic, reason)`, `log(message, level)` and
`notify(title, text, level)`.

**Node** (14+), `plugins/sdk/node/rustydeck-plugin.js`:

```js
const { Plugin } = require('./rustydeck-plugin');
const plugin = new Plugin();
plugin.onDemand((topic, everyMs) => { if (everyMs !== null) plugin.publish(topic, { hello: 'world' }); });
plugin.onAct(async (action, args) => ({ done: action }));   // return data, or throw to report an error
plugin.run();
```

Also available: `onInitialize`, `onShutdown`, `unavailable`, `log` and `notify`.

**Rust**, `plugins/sdk/rust/rustydeck_plugin.rs`: one file that needs only `serde_json`. Copy it into your crate as
`mod rustydeck_plugin;` and implement `Handler`:

```rust
mod rustydeck_plugin;
use rustydeck_plugin::{run, Handler, Out};
use serde_json::{json, Value};

struct Hello;
impl Handler for Hello {
    fn demand(&mut self, out: &mut Out, topic: &str, every_ms: Option<u64>) {
        if every_ms.is_some() { out.publish(topic, json!({"hello": "world"})); }
    }
    fn act(&mut self, _out: &mut Out, action: &str, _args: &Value) -> Result<Value, String> {
        Ok(json!({"done": action}))
    }
}
fn main() { run(&mut Hello); }
```

`Handler` also has `initialize`. `Out` has `publish`, `unavailable`, `log` and `notify`.

The manifest `command` must be a file in the plugin folder (or next to the agent), so a Python or Node plugin needs a small launcher in the folder, such as a `.cmd` file that starts the interpreter with your script. The SDK tests start the interpreter directly through the host, which a manifest cannot do.

The SDK round trips (publish, `act` echo, an `act` error, shutdown) are tested in
`crates/rd-plugins/tests/sdk_and_example.rs`. The Python and Node tests are skipped when the interpreter is not on
`PATH`.

## 9. The example plugin: `plugins/example-hello`

A command provider that prints one JSON object every 10 seconds. Copy the folder to start your own plugin.

`plugin.toml`:

```toml
id = "example-hello"
name = "Hello example"
version = "1.0.0"
api = 1
author = "RustyDeck"
license = "MIT"
description = "A command provider that prints one JSON object every 10 seconds. Copy it to start your own plugin."

[provider]
kind = "command"
command = "hello.cmd"
platforms = ["windows"]

[[provider.topics]]
id = "greeting"
every = 10
```

`hello.cmd` prints `{"greeting":"Hello from a plugin","from":"example-hello"}`. It is Windows only. The plugin
publishes it on `plugin.example-hello.greeting`. The Windows-only test `example_hello_publishes_a_greeting` in
`crates/rd-plugins/tests/sdk_and_example.rs` installs, enables and runs it.

## 10. First-party AI plugins

`ai-claude-code` and `ai-codex` are process providers. Both run `rd-ai-provider`, a helper built from
`crates/rd-plugins/src/bin/rd-ai-provider.rs`. Their manifests set `command = "rd-ai-provider"`, so the helper is
found next to the agent executable. They read local log files only and open no network connections
(`permissions.network = []`).

The helper publishes a topic only when its content changed, and never polls faster than every 2 seconds. A topic
is unavailable with a plain reason when the data folder is missing.

### 10.1 `ai-claude-code`

Topics:

- `sessions`: up to 8 sessions from log files changed in the last 24 hours.
  `{provider: "claude-code", active, sessions: [{id, project, model, status, lastTool, updatedAt, messages,
  tokens: {input, output, cacheRead, cacheWrite}}]}`. `status` is `idle` (no file change for 120 seconds), `tool`
  (a tool call is waiting for its result), `waiting` (the last message ended its turn) or `working`.
  Unavailable: `Claude Code data was not found on this computer`.
- `quota`: an estimate from the logs, not a figure Claude Code reports.
  `{provider, estimate: true, windowHours, requests, tokens, counted, limit, percent, resetsAt}`. `counted` is
  input plus output plus cache-write tokens. `limit` and `percent` are `null` unless you set `tokenLimit`.
- `hook`: the status object described below.

Settings: `claudeDir` (default: `.claude` in your home folder), `tokenLimit` (0 hides the percent), `windowHours`
(default 5; values outside 1 to 168 are ignored), `showPrompt` (default off).

Actions (all return the hook status):

| Action | Risk | What it does |
|---|---|---|
| `installHook` | confirm | Adds the approval hook to Claude Code's `settings.json`. |
| `uninstallHook` | confirm | Removes only the hook entries this plugin wrote. |
| `hookStatus` | safe | Reports the state. |

Hook status: `{supported: true, installed, settingsPath, backupExists}`.

**Hook install.** `installHook` edits `<claudeDir>/settings.json`:

- If the file is not valid JSON, or `hooks` or `hooks.PreToolUse` has the wrong type, the action fails and nothing
  is changed.
- The first time, the original file is copied to `settings.json.rustydeck-backup`. An existing backup is not
  overwritten.
- Any earlier entry of this plugin is removed, then one entry is added to `hooks.PreToolUse`:
  `{"matcher": "*", "hooks": [{"type": "command", "command": "...", "timeout": 120}]}`.
- The command is `"<path to rd-ai-provider>" hook claude-code --rustydeck-hook --port <agent port> --token-file
  "<local-token path>"`. The marker `--rustydeck-hook` is how the plugin finds its own entries.
- The file is written through a temporary file and a rename.

**Hook uninstall.** `uninstallHook` removes entries whose command contains `--rustydeck-hook`. Other hooks stay. If
that leaves `hooks.PreToolUse` empty it is removed, and an empty `hooks` object is removed too. It does not restore
the backup.

**How an approval runs.** Claude Code runs the hook before each tool call. The hook (`rd-ai-provider hook
claude-code`) reads Claude Code's JSON from stdin, reads the local token file, and posts
`{tool, input, session}` to `POST /api/hooks/ai-claude-code/permission` on `127.0.0.1`. It waits up to 125 seconds for
the answer. If the answer is `allow` or `deny`, it prints Claude Code's `PreToolUse` decision. In every other case it
prints nothing, so Claude Code asks in its own terminal as before:

- the agent is not running, the token file is missing or the connection fails,
- the agent answers with a status other than 200 (for example 422 when the plugin is not enabled),
- the answer is `ask` (no panel is connected),
- the hook input is for an event other than `PreToolUse`.

### 10.2 `ai-codex`

Topics:

- `sessions`: from `<codexDir>/sessions/**/rollout-*.jsonl` changed in the last 24 hours, at most 8.
  `{provider: "codex", active, sessions: [{id, project, model, status, lastTool, updatedAt, totalTokens,
  contextWindow}]}`.
- `quota`: `{provider: "codex", estimate: false, reportedAt, primary, secondary}` where each window is
  `{usedPercent, windowMinutes, resetsAt}` or `null`. Unavailable until Codex has written its limits:
  `Codex has not reported its limits yet`.

Setting: `codexDir` (default: `.codex` in your home folder).

Action: `hookStatus` (safe). It always returns `{supported: false, installed: false, reason: "Codex has no external
approval hook"}`. Codex approvals stay in the terminal. There is no `hook` topic and no install action.

### 10.3 Approvals on the panel

When the hook asks, the agent classifies the call, creates a pending approval and publishes it on the `approvals`
topic. The panel shows a card and answers with an action. Details, payload and rules are in
[topics-m9.md](topics-m9.md). In short:

- The card title is `<Claude Code> wants to use <tool>`. The command or file path is on the card only if the plugin's
  `showPrompt` setting is on.
- A **normal** request is answered with `approval.answer`.
- A **high** risk request needs a hold to allow. Allow goes through `approval.answerHigh` after `hold.begin`. Deny
  never needs a hold.
- A request that nobody answers within 60 seconds is denied (`timed out`).
- If no panel is connected, the agent answers `ask` at once.
- Stopping the agent denies everything pending (`cancelled`).

High risk is decided in the agent by `approvals::classify`, not by the plugin or the hook. It is high when:

- the tool is a shell tool (`Bash`, `shell`, `PowerShell`, `cmd`, `local_shell`, `exec_command`) and the command
  contains one of these (case-insensitive): `rm -rf`, `rm -fr`, `rm -r `, `rm --recursive`, `del /s`, `del /f`,
  `rmdir /s`, `rd /s`, `remove-item`, `format `, `mkfs`, `dd if=`, `git push --force`, `git push -f`,
  `git reset --hard`, `git clean -f`, `git branch -d`, `sudo `, `chmod -r`, `chown -r`, `shutdown`, `reboot`,
  `drop table`, `drop database`, `truncate table`, `diskpart`, `reg delete`, `taskkill`, `kill -9`, `| sh`,
  `| bash`, `| iex`, `iex (`, `invoke-expression`, `curl `, `wget `, `invoke-webrequest`, `npm publish`,
  `cargo publish`;
- or the tool is a write tool (`Write`, `Edit`, `MultiEdit`, `NotebookEdit`, `apply_patch`) and the path contains
  one of: `.ssh`, `.env`, `.aws`, `.bashrc`, `.zshrc`, `.gitconfig`, `credentials`, `id_rsa`, `.npmrc`,
  `settings.json`, `hosts`.

Everything else is normal.

## 11. Tests to read

- `crates/rd-plugins/src/manifest.rs` (unit tests): what a manifest may and may not contain.
- `crates/rd-plugins/src/store.rs` (unit tests): install, review, hash guard, update diff.
- `crates/rd-plugins/src/declarative.rs` (unit tests): secret injection, encoding, allow-list rules.
- `crates/rd-plugins/tests/sdk_and_example.rs`: SDKs and `example-hello`.
- `crates/rd-plugins/tests/ai_plugins.rs`: the AI plugins with fixture logs in `tests/fixtures/`.

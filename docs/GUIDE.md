# RustyDeck user guide (what works today)

RustyDeck is early. Windows is the only supported desktop. USB and Wi-Fi pairing have been tried on one real phone.
Sections marked *in progress* describe features that other parts of the project are still adding.

## Run the agent

```powershell
cargo run --release -p rustydeck-agent -- --demo
```

`--demo` feeds fake data. Leave it out to read real system stats, volume and media. Other options:

| Option | Meaning |
|---|---|
| `--no-tray` | Run without the tray icon (it prints the editor link instead) |
| `--port N` | Local port, default 47600 |
| `--lan` / `--lan-port N` | Also serve the panel to browsers on your Wi-Fi, default 47601 |
| `--config DIR` | Config folder, default is your user config folder |
| `--panel-dir`, `--editor-dir` | Built web apps, default: the `panel` and `editor` folders next to the exe, else `web/apps/*/dist` |
| `--update` | Check for a newer agent, download and verify it, then exit (see Updating) |

Build the web apps first (`pnpm install`, then `pnpm build` in `web/`), or the agent has nothing to serve.

## Open the editor

The agent listens on `127.0.0.1` only for the editor. The link carries a one-time token after the `#`, for example
`http://127.0.0.1:47600/#t=...`. Use the tray menu item **Open editor**, or copy the link the agent prints at start.
Opening `/` goes to the editor when it is built, otherwise to the panel at `/panel/`.

The token stays on your PC. The editor trades it for a session cookie. The LAN listener has no editor and no `/api`.

## The tray

Right-click the tray icon:

- **Open editor** and **Open panel** open your default browser.
- **Start with Windows** adds or removes a per-user entry (HKCU Run). No admin rights needed.
- **Copy diagnostics** puts version, ports and recent log lines on the clipboard. No secrets are included.
- **Quit** stops the agent.

The icon is a plain placeholder. If the agent cannot start (port in use, bad config), Windows shows an error dialog.

## Shortcut actions

Buttons in a layout call an action by id. What the action does lives in the `actions` file on the PC, never on the
phone:

- `launch`: starts one program from an absolute `.exe` path with a fixed argument list. No shell.
- `keys`: presses a chord such as `ctrl+shift+t` in the focused window.
- `text`: types a fixed text (500 characters at most).

Windows does not let a normal process type into an elevated window, so `keys` and `text` fail there.

## Phone over USB

1. On the phone, enable Developer options and USB debugging. Install the RustyDeck app.
2. Plug the phone in and accept the "Allow USB debugging" prompt.
3. Start the agent. You do not need to start adb yourself. If the adb server is not running (after a reboot, for example), the agent runs `adb start-server` and tries again. It does this at most once every 30 seconds.
4. The agent opens a TLS listener on a random port and runs `adb reverse` for the phone.
5. Open the app. It connects to the agent through the reversed port and pins the agent's certificate.

The agent finds adb in this order: the `RUSTYDECK_ADB` variable (a full path to the file), the `platform-tools` folder under `ANDROID_HOME` or `ANDROID_SDK_ROOT`, the folder of the agent itself, then `PATH`.

If adb cannot be found, USB stays off and the agent keeps looking every 15 seconds, so installing Android platform-tools needs no restart. The state is published on the `usb.status` topic as `{adb, detail}`, where `adb` is `ok`, `starting`, `missing` or `error`. `devices.usb` keeps its list shape. The agent logs the missing adb once, as a warning.

## Finding the computer on Wi-Fi

While the Wi-Fi listener is on (port 47601 by default), the agent announces itself on the local network as `_rustydeck._tcp` so the phone can list it without typing an address. The announcement uses the computer name and carries two values: `fp`, the first 16 hex characters of the certificate fingerprint, and `v=1`. It never contains the pairing code or a token. Pairing still needs the code and the phone checks the full fingerprint. Turning Wi-Fi off withdraws the announcement.

## Install and uninstall

- **Zip:** unpack `rustydeck-<version>-windows-x64.zip` anywhere and run `rustydeck-agent.exe`. Keep `panel\` and
  `editor\` next to it.
- **Installer** (when released): `rustydeck-<version>-setup.exe` installs for your user only, with no admin prompt. It
  adds a Start menu entry, and optional desktop and start-with-Windows choices. Uninstall from Windows Settings, Apps. It
  stops the agent and removes the program files. Your settings and paired devices stay in `%APPDATA%\RustyDeck`;
  delete that folder to remove them.
- Neither is code-signed yet, so SmartScreen shows "Windows protected your PC". Choose **More info**, then **Run anyway**,
  after you have checked the file against `SHA256SUMS.txt`.

## Updating

Updates never happen by themselves. To update the agent:

```powershell
rustydeck-agent.exe --update
```

It downloads the release list from GitHub, checks the signature with a key built into the program, downloads the new
agent, checks it again, and stages it. The new version starts the next time you start the agent. Only the agent exe is
replaced; if a release also changes the panel or editor, use the zip or the installer. This is the only connection the
agent makes by itself, and it is listed in [PRIVACY.md](../PRIVACY.md). A build without the project's public key
refuses all updates.

Developers who build from source can use `tools\release\update-local.ps1` to rebuild and reinstall into
`%LOCALAPPDATA%\Programs\RustyDeck`.

## Pairing a phone or browser over Wi-Fi

Turn Wi-Fi on in the editor (Devices) or start the agent with `--lan`. Start pairing in the editor: it shows a
one-time code that lasts 5 minutes. Enter it in the app or in the browser panel and compare the check code on both
screens. Paired devices get live data; revoke or block one in the editor and it is cut off at once. Browsers cannot run
`dangerous` actions. Details: [pairing-api.md](pairing-api.md).

### Rotating the certificate

If you think the agent's certificate key was exposed, rotate it. Phones on USB are re-pinned over adb by themselves.
Phones paired over Wi-Fi have to pair again. Status and protocol notes: [certificate-rotation.md](certificate-rotation.md).
The agent needs a restart after a rotation until live reload is added.

## Webhooks and scripts (*in progress*)

Programs on your PC can push values, send notifications and switch pages through local routes
(`/api/push/<key>`, `/api/notify`, `/api/goto/<page>`) on `127.0.0.1`. Other computers can use the same routes through
the Wi-Fi listener with a webhook key once you create one. A webhook can ask to run a shortcut by id only if you
allowed that. See SECURITY.md for the route rules.

## Rules (*in progress*)

Rules react to events (a value, a notification, a time) and run actions with cooldowns. The editor shows each rule as
a plain sentence and has a **Test** button and **Pause all**.

## Integrations (*in progress*)

Home Assistant, MQTT, OBS, GitHub (through the `gh` program), calendars (ICS links) and feeds (RSS and Atom). Each is
off until you add it, makes requests only while a widget or rule needs it, and keeps its secrets on the PC. The list of
destinations is in [PRIVACY.md](../PRIVACY.md).

## Plugins (*in progress*)

A plugin is a folder or zip with a manifest. Installing one shows a review screen with what it wants (network hosts,
files it reads, programs it runs) in plain language. Nothing runs until you approve, and a change to the plugin needs a
new approval. Widget plugins are sandboxed in the panel. Writing plugins: [PLUGINS.md](PLUGINS.md).

## Phone care (built, not yet verified on a phone)

Milestone M8 covers keeping an old phone healthy as a desk panel: dimming when idle, a night schedule, a burn-in
shift, standby when the cable or agent is gone, kiosk mode and battery care reminders. The editor screen for these settings is still to come. Every setting is stored on the phone or in your agent config, uses
only the phone's own sensors and battery level, and sends nothing off your devices.

## Demo without installing

The panel has a built-in demo mode: open the panel with `?demo` added to its address (for example
`http://127.0.0.1:47600/panel/?demo`). Everything shown is invented data. The project's GitHub Pages site (when
published) opens the same thing.

## Known limits

- Windows only. Linux comes later, macOS after that.
- Phone discovery through mDNS has not been checked on a phone, and the phone app does not yet offer a PC list.
- Updating replaces the agent exe only, and the agent does not check for updates in the background.
- Certificate rotation has no editor button yet.
- Idle wire traffic with four `sys.*` topics at 1 s is about 1.7 KB/s, above the 1 KB/s goal.
- Layouts are edited in the editor only; there is no cloud, account or telemetry.
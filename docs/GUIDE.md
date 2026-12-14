# RustyDeck user guide (what works today)

RustyDeck is early. Windows is the only supported desktop. Nothing here has been tested on a real phone yet.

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
| `--panel-dir`, `--editor-dir` | Built web apps, default `web/apps/panel/dist` and `web/apps/editor/dist` |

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
3. Check `adb devices` lists the phone as `device`.
4. Start the agent. It opens a TLS listener on a random port and runs `adb reverse` for the phone.
5. Open the app. It connects to the agent through the reversed port and pins the agent's certificate.

## Known limits

- Windows only. Linux comes later, macOS after that.
- No real-device test of the USB path, the TLS pin or the Android app yet.
- The Wi-Fi (`--lan`) listener serves the panel read-only. Actions are refused until pairing exists.
- Idle wire traffic with four `sys.*` topics at 1 s is about 1.7 KB/s, above the 1 KB/s goal.
- Layouts are edited in the editor only; there is no cloud, account or telemetry.

# RustyDeck

RustyDeck turns an old Android phone, or any browser, into a desk panel for your computer: live PC stats, media,
touch controls, AI coding session status, notifications and automation. It is a ground-up rewrite of PhoneBox with a
Rust agent, a Svelte panel and a thin Kotlin Android shell. The aim is lighter, easier to set up and open to
customization through plain files and plugins.

**Status: early development.** Nothing is released. A 0.1.0 Windows package can be built locally (see below). Most of the plan in
[BLUEPRINT.md](BLUEPRINT.md) is not built yet.

## Quick start (Windows)
Build the package, then run it. Needs Rust, Node 22, pnpm, JDK 17 and the Android SDK (or pass `-SkipAndroid`).

```powershell
.\tools\release\package.ps1
dist\rustydeck-0.1.0-windows-x64\rustydeck-agent.exe --demo
```

Open the tray icon menu and choose **Open editor**. The package also holds `rustydeck.apk`, a debug-signed test
build, and a `README.txt` with the USB steps. The exe is unsigned, so SmartScreen warns. Details:
[docs/RELEASING.md](docs/RELEASING.md), [docs/GUIDE.md](docs/GUIDE.md).
## Build and run
Requires Rust (stable), Node 22 and pnpm.

| Task | Command | Where |
|---|---|---|
| Build the agent | `cargo build -p rustydeck-agent` | repo root |
| Run the agent with demo data | `cargo run -p rustydeck-agent -- --demo` | repo root |
| Rust tests | `cargo test --workspace` | repo root |
| Rust lint | `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all --check` | repo root |
| Install web dependencies | `pnpm install` | `web/` |
| Panel dev server | `pnpm --filter panel dev` | `web/` |
| Web build | `pnpm build` | `web/` |
| Web checks | `pnpm check` (run `pnpm build` first) | `web/` |
| Web tests | `pnpm test` | `web/` |

The agent listens on `127.0.0.1:47600` by default. Options: `--port <n>`, `--lan` (Wi-Fi listener on 47601, pairing
required), `--update` (signed, manual self-update), `--panel-dir <path>` (default `web/apps/panel/dist`).

More: [docs/SIGNING.md](docs/SIGNING.md) (code signing plan), `tools/installer` (per-user installer),
`tools/release/update-local.ps1` (rebuild and reinstall on your own PC).

## Documents
[BLUEPRINT.md](BLUEPRINT.md) plan, [DESIGN.md](DESIGN.md) visual direction, [docs/adr](docs/adr) decisions,
[docs/PERFORMANCE.md](docs/PERFORMANCE.md) budgets, [PRIVACY.md](PRIVACY.md), [SECURITY.md](SECURITY.md).

## License
MIT. See [LICENSE](LICENSE).

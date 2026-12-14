# RustyDeck

RustyDeck turns an old Android phone, or any browser, into a desk panel for your computer: live PC stats, media,
touch controls, AI coding session status, notifications and automation. It is a ground-up rewrite of PhoneBox with a
Rust agent, a Svelte panel and a thin Kotlin Android shell. The aim is lighter, easier to set up and open to
customization through plain files and plugins.

**Status: early development.** Nothing is released. The agent serves demo data and a panel page. Most of the plan in
[BLUEPRINT.md](BLUEPRINT.md) is not built yet.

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

The agent listens on `127.0.0.1:7878` by default. Options: `--port <n>`, `--lan` (listen on all interfaces),
`--panel-dir <path>` (default `web/apps/panel/dist`).

The editor, Playwright tests and the Android build are not set up yet.

## Documents
[BLUEPRINT.md](BLUEPRINT.md) plan, [DESIGN.md](DESIGN.md) visual direction, [docs/adr](docs/adr) decisions,
[docs/PERFORMANCE.md](docs/PERFORMANCE.md) budgets, [PRIVACY.md](PRIVACY.md), [SECURITY.md](SECURITY.md).

## License
MIT. See [LICENSE](LICENSE).

// Release builds run without a console window; a terminal start re-attaches to its terminal below.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::Context;
use rustydeck_agent::actions::Actions;
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::config_api::ConfigApi;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::onboarding::{AdbExeInstaller, Onboarding};
use rustydeck_agent::pairing::{hosts, Pairing, PairingConfig};
use rustydeck_agent::platform::{Platform, PlatformExecutor};
use rustydeck_agent::selfupdate;
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
#[cfg(windows)]
use rustydeck_agent::tray;
use rustydeck_agent::usb::UsbIdentity;
use rustydeck_agent::wifi::{WifiService, DEFAULT_PORT as DEFAULT_LAN_PORT};
use rustydeck_agent::{demand, logging, sources};
use tokio_util::sync::CancellationToken;

/// Default per-user data directory (config, logs, `local-token`).
fn default_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("RustyDeck")
}

/// Loopback listener (panel, editor API). BLUEPRINT D-014.
const DEFAULT_PORT: u16 = 47600;

#[allow(clippy::struct_excessive_bools)] // independent command-line switches
struct Options {
    demo: bool,
    lan: bool,
    port: u16,
    lan_port: Option<u16>,
    panel: PathBuf,
    editor: Option<PathBuf>,
    /// App package the editor's setup flow installs on a phone. Default: `rustydeck.apk` next to the agent.
    apk: Option<PathBuf>,
    /// No tray icon and no error dialogs (servers, tests, measurements).
    no_tray: bool,
    /// `--update`: check, download and stage a signed update, then exit (opt-in, BLUEPRINT M11.2).
    update: bool,
    dir: PathBuf,
}

/// Where a built web app lives: next to the agent (<exe dir>/<name>, the release layout) when it is there,
/// otherwise the in-repo build output (web/apps/<name>/dist, development).
fn default_web_dir(name: &str) -> PathBuf {
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
    {
        if dir.join("index.html").is_file() {
            return dir;
        }
    }
    PathBuf::from(format!("web/apps/{name}/dist"))
}
/// The built editor sits next to the built panel: `web/apps/panel/dist` and `web/apps/editor/dist`.
fn default_editor_dir(panel: &Path) -> PathBuf {
    let app = if panel.file_name().is_some_and(|n| n == "dist") {
        panel.parent().and_then(Path::parent)
    } else {
        panel.parent()
    };
    match app {
        Some(apps) if panel.file_name().is_some_and(|n| n == "dist") => {
            apps.join("editor").join("dist")
        }
        Some(parent) => parent.join("editor"),
        None => PathBuf::from("web/apps/editor/dist"),
    }
}

fn parse_args() -> anyhow::Result<Option<Options>> {
    let mut o = Options {
        demo: false,
        lan: false,
        port: DEFAULT_PORT,
        lan_port: None,
        panel: default_web_dir("panel"),
        editor: None,
        apk: None,
        no_tray: false,
        update: false,
        dir: default_dir(),
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--version" | "-V" => {
                println!("rustydeck-agent {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--demo" => o.demo = true,
            "--lan" => o.lan = true,
            "--no-tray" => o.no_tray = true,
            "--update" => o.update = true,
            "--port" => o.port = args.next().context("--port needs a value")?.parse()?,
            "--lan-port" => {
                o.lan_port = Some(args.next().context("--lan-port needs a value")?.parse()?);
            }
            "--panel-dir" => {
                o.panel = PathBuf::from(args.next().context("--panel-dir needs a value")?);
            }
            "--editor-dir" => {
                o.editor = Some(PathBuf::from(
                    args.next().context("--editor-dir needs a value")?,
                ));
            }
            "--apk" => o.apk = Some(PathBuf::from(args.next().context("--apk needs a value")?)),
            "--config" => o.dir = PathBuf::from(args.next().context("--config needs a value")?),
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    Ok(Some(o))
}

async fn stopped(token: CancellationToken) {
    token.cancelled().await;
}

/// Tell the user why the agent did not start. On Windows this is a native message box (BLUEPRINT 7.8), so a
/// double-clicked agent never exits silently. `--no-tray` keeps it to stderr.
fn report_fatal(error: &anyhow::Error, dialog: bool) {
    let text = format!("{error:#}");
    eprintln!("rustydeck-agent could not start: {text}");
    #[cfg(windows)]
    if dialog {
        rd_platform_windows::shell::error_box(
            "RustyDeck could not start",
            &format!(
                "{text}\n\nThe log has the same text. Fix the cause and start RustyDeck again."
            ),
        );
    }
    #[cfg(not(windows))]
    let _ = dialog;
}

fn main() -> ExitCode {
    #[cfg(windows)]
    rd_platform_windows::console::attach_parent_console();
    let dialog = !std::env::args().any(|a| a == "--no-tray");
    let result = match parse_args() {
        Ok(None) => return ExitCode::SUCCESS,
        Ok(Some(opts)) if opts.update => selfupdate::run_cli(&opts.dir),
        Ok(Some(opts)) if selfupdate::apply_on_start(&opts.dir) => return ExitCode::SUCCESS,
        Ok(Some(opts)) => tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .context("start the async runtime")
            .and_then(|rt| rt.block_on(run(opts))),
        Err(e) => Err(e),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            report_fatal(&e, dialog);
            ExitCode::FAILURE
        }
    }
}

/// Start logging, then run the agent; a failure is logged before the file appender closes.
async fn run(opts: Options) -> anyhow::Result<()> {
    let log = match logging::init(Some(&opts.dir.join("logs"))) {
        Ok(l) => l,
        Err(e) => {
            // Keep running without a file; the console and the in-memory ring still work.
            let l = logging::init(None).context("start logging")?;
            tracing::warn!(error = %e, "file logging is off");
            l
        }
    };
    let result = serve(opts, log.ring.clone()).await;
    if let Err(e) = &result {
        tracing::error!("startup or shutdown failed: {e:#}");
    }
    result
}

#[allow(clippy::too_many_lines)] // linear startup sequence
async fn serve(opts: Options, ring: logging::LogRing) -> anyhow::Result<()> {
    let hub = Arc::new(Hub::new());
    let supervisor = Supervisor::new();
    let platform = Platform::for_mode(opts.demo);
    let assets = platform.assets.clone();
    let _controllers = sources::start_with(
        &supervisor,
        &hub,
        opts.demo,
        demand::DEFAULT_GRACE,
        &platform,
    );

    let auth = Arc::new(LocalAuth::generate().context("create the local session token")?);
    match auth.write_token_file(&opts.dir) {
        Ok(p) => tracing::info!(path = %p.display(), "local token file written"),
        Err(e) => tracing::warn!(error = %e, "cannot write the local token file"),
    }
    let plugin_cell = rustydeck_agent::plugins_api::Cell::default();
    let integ_cell = rustydeck_agent::integrations::Cell::default();
    let actions = Arc::new(Actions::new(Arc::new(
        rustydeck_agent::plugins_api::PluginExecutor::new(
            Arc::new(rustydeck_agent::integrations::IntegrationExecutor::new(
                Arc::new(PlatformExecutor::new(platform).with_hub(hub.clone())),
                integ_cell.clone(),
                hub.clone(),
            )),
            plugin_cell.clone(),
        ),
    )));
    let automation =
        rustydeck_agent::automation::Automation::open(&opts.dir, hub.clone(), actions.clone());
    let _rules_task =
        rustydeck_agent::automation::runtime::spawn(automation.clone(), hub.clone(), &supervisor);
    let plugins = rustydeck_agent::plugins_api::start(
        &plugin_cell,
        &opts.dir,
        hub.clone(),
        actions.clone(),
        &supervisor,
        opts.port,
        Some(automation.clone()),
    );
    let integrations = rustydeck_agent::integrations::start(
        &integ_cell,
        &hub,
        &supervisor,
        actions.clone(),
        rustydeck_agent::integrations::default_secrets(),
        demand::DEFAULT_GRACE,
    );
    // Real weather (Open-Meteo, opt-in through the `weather` config section). Demo mode keeps its fake topics.
    let weather = (!opts.demo).then(|| {
        rustydeck_agent::weather::start(
            &hub,
            &supervisor,
            Arc::new(rustydeck_agent::weather::WeatherClient::open_meteo()),
            demand::DEFAULT_GRACE,
        )
    });
    let fonts = match rustydeck_agent::fonts::Fonts::open(&opts.dir.join("fonts")) {
        Ok(f) => Some(Arc::new(f)),
        Err(e) => {
            tracing::warn!(error = %e, "custom fonts are unavailable");
            None
        }
    };
    let mut state = AppState::new(hub.clone(), supervisor.clone(), auth.clone(), ring)
        .with_automation(automation.clone())
        .with_integrations(integrations.integrations.clone())
        .with_demo(opts.demo)
        .with_assets(assets.clone())
        .with_actions(actions.clone())
        .with_onboarding(Arc::new(Onboarding::new(
            Arc::new(AdbExeInstaller::discover()),
            opts.apk.clone(),
        )));
    // Config files win over the built-in defaults published by `sources::start`.
    if let Some(p) = &plugins {
        state = state.with_plugins(p.manager.clone());
    }
    if let Some((w, _)) = &weather {
        state = state.with_weather(w.clone());
    }
    if let Some(f) = &fonts {
        state = state.with_fonts(f.clone());
    }
    match ConfigApi::open(&opts.dir, hub, actions) {
        Ok(cfg) => {
            let sink = automation.clone();
            cfg.set_rules_hook(Box::new(move |v| sink.set_rules(v)));
            let integ = integrations.integrations.clone();
            cfg.set_integrations_hook(Box::new(move |v| integ.apply(v)));
            if let Some((w, _)) = &weather {
                let w = w.clone();
                cfg.set_weather_hook(Box::new(move |v| w.apply(v)));
            }
            if let Some(f) = &fonts {
                cfg.set_fonts(f.clone());
            }
            state = state.with_config(cfg);
        }
        Err(e) => tracing::error!(error = %e, "config is unavailable; the editor cannot save"),
    }

    // One TLS identity for USB and Wi-Fi: its fingerprint is the pin phones store.
    let identity = Arc::new(
        UsbIdentity::load_or_create(&opts.dir).context("create or load the TLS certificate")?,
    );
    let lan_port = opts.lan_port.unwrap_or(DEFAULT_LAN_PORT);
    let pairing = Pairing::open(
        PairingConfig {
            dir: opts.dir.clone(),
            pc_name: state.host.clone(),
            fingerprint: identity.fingerprint().to_owned(),
            port: lan_port,
            addresses: Arc::new(hosts::interface_addresses),
        },
        state.hub.clone(),
    )
    .context("open the paired device list")?;
    let wifi = WifiService::new(pairing.clone(), identity, supervisor.clone(), lan_port);
    state = state.with_pairing(pairing.clone()).with_wifi(wifi.clone());
    wifi.set_router(server::lan_router(state.clone(), opts.panel.clone()));

    let local_addr = SocketAddr::from(([127, 0, 0, 1], opts.port));
    let local = tokio::net::TcpListener::bind(local_addr).await.with_context(|| {
        format!(
            "Port {} is already in use on this computer. Another RustyDeck may be running (check the tray). \
             Quit it, or start this one with --port <other number>",
            opts.port
        )
    })?;
    let editor_dir = opts
        .editor
        .clone()
        .unwrap_or_else(|| default_editor_dir(&opts.panel));
    let has_editor = editor_dir.join("index.html").is_file();
    if !has_editor {
        tracing::warn!(dir = %editor_dir.display(), "no built editor found; / opens the panel (use --editor-dir)");
    }
    let local_app = server::local_router_with_editor(
        state.clone(),
        opts.panel.clone(),
        Some(editor_dir),
        opts.port,
    );
    tracing::info!(
        "local listener on http://{local_addr} (demo: {})",
        opts.demo
    );
    // The one place the token is shown: the console, so the user can open the editor (never the log).
    println!(
        "Open the editor: http://{local_addr}/#t={}",
        auth.token().expose()
    );

    let usb_state = state.clone();
    // `--lan` starts the Wi-Fi listener now (and fails loudly when the port is taken); a saved "Wi-Fi on" from the
    // editor starts it too, but a problem there only warns.
    if opts.lan {
        wifi.apply(true)
            .await
            .context("start the Wi-Fi listener (try --lan-port)")?;
    } else if pairing.wifi_prefs().enabled {
        if let Err(e) = wifi.apply(true).await {
            tracing::warn!(error = %e, "the saved Wi-Fi listener could not start");
        }
    }

    let mut usb_cfg = rustydeck_agent::usb::UsbConfig::new(opts.dir.clone());
    usb_cfg.assets = Some(assets);
    usb_cfg.fonts = fonts;
    let _usb = match rustydeck_agent::usb::spawn(
        &supervisor,
        usb_state.hub.clone(),
        server::usb_session_handler(usb_state),
        usb_cfg,
    )
    .await
    {
        Ok(h) => {
            tracing::info!(port = h.port(), "usb listener is up");
            Some(h)
        }
        Err(e) => {
            tracing::error!(error = %e, "usb listener is unavailable");
            None
        }
    };

    // Cancelled by Ctrl+C or by Quit in the tray.
    let shutdown = CancellationToken::new();
    let _tray = start_tray(&opts, &supervisor, &state, &auth, has_editor, &shutdown);

    let local_srv = axum::serve(local, local_app).with_graceful_shutdown(stopped(shutdown.clone()));
    let ctrl_c = async {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => shutdown.cancel(),
            () = shutdown.cancelled() => {}
        }
    };
    let (a, ()) = tokio::join!(local_srv, ctrl_c);
    supervisor.shutdown().await;
    a?;
    Ok(())
}

/// Start the tray icon unless `--no-tray`. The returned handle keeps it alive.
#[cfg(windows)]
fn start_tray(
    opts: &Options,
    supervisor: &Supervisor,
    state: &AppState,
    auth: &Arc<LocalAuth>,
    has_editor: bool,
    shutdown: &CancellationToken,
) -> Option<rustydeck_agent::supervisor::TaskHandle> {
    if opts.no_tray {
        tracing::info!("tray is off (--no-tray)");
        return None;
    }
    let diag_state = state.clone();
    let demo = opts.demo;
    let cfg = tray::TrayConfig {
        port: opts.port,
        auth: auth.clone(),
        has_editor,
        diagnostics: Arc::new(move || {
            let tasks = diag_state.supervisor.health();
            let logs = diag_state.logs.lines();
            tray::diagnostics_report(&tray::DiagnosticsInput {
                version: env!("CARGO_PKG_VERSION"),
                demo,
                uptime_secs: diag_state.started.elapsed().as_secs(),
                sessions: diag_state.hub.session_count(),
                tasks: &tasks,
                logs: &logs,
                home: std::env::var("USERPROFILE").ok().as_deref(),
            })
        }),
        quit: shutdown.clone(),
    };
    Some(tray::spawn(supervisor, cfg))
}

/// Other systems have no tray yet (BLUEPRINT 7.7): the agent runs headless there.
#[cfg(not(windows))]
fn start_tray(
    _opts: &Options,
    _supervisor: &Supervisor,
    _state: &AppState,
    _auth: &Arc<LocalAuth>,
    _has_editor: bool,
    _shutdown: &CancellationToken,
) -> Option<rustydeck_agent::supervisor::TaskHandle> {
    None
}

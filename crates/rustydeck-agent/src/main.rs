use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use rustydeck_agent::actions::Actions;
use rustydeck_agent::auth::LocalAuth;
use rustydeck_agent::config_api::ConfigApi;
use rustydeck_agent::hub::Hub;
use rustydeck_agent::platform::{Platform, PlatformExecutor};
use rustydeck_agent::server::{self, AppState};
use rustydeck_agent::supervisor::Supervisor;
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
/// Wi-Fi browser listener, opt-in with `--lan`.
const DEFAULT_LAN_PORT: u16 = 47601;

struct Options {
    demo: bool,
    lan: bool,
    port: u16,
    lan_port: Option<u16>,
    panel: PathBuf,
    dir: PathBuf,
}

fn parse_args() -> anyhow::Result<Option<Options>> {
    let mut o = Options {
        demo: false,
        lan: false,
        port: DEFAULT_PORT,
        lan_port: None,
        panel: PathBuf::from("web/apps/panel/dist"),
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
            "--port" => o.port = args.next().context("--port needs a value")?.parse()?,
            "--lan-port" => {
                o.lan_port = Some(args.next().context("--lan-port needs a value")?.parse()?);
            }
            "--panel-dir" => {
                o.panel = PathBuf::from(args.next().context("--panel-dir needs a value")?);
            }
            "--config" => o.dir = PathBuf::from(args.next().context("--config needs a value")?),
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    Ok(Some(o))
}

async fn stopped(token: CancellationToken) {
    token.cancelled().await;
}

#[allow(clippy::too_many_lines)] // linear startup sequence
#[tokio::main(worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    let Some(opts) = parse_args()? else {
        return Ok(());
    };
    let log = match logging::init(Some(&opts.dir.join("logs"))) {
        Ok(l) => l,
        Err(e) => {
            // Keep running without a file; the console and the in-memory ring still work.
            let l = logging::init(None).context("start logging")?;
            tracing::warn!(error = %e, "file logging is off");
            l
        }
    };

    let hub = Arc::new(Hub::new());
    let supervisor = Supervisor::new();
    let platform = Platform::for_mode(opts.demo);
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
    let actions = Arc::new(Actions::new(Arc::new(PlatformExecutor::new(platform))));
    let mut state = AppState::new(
        hub.clone(),
        supervisor.clone(),
        auth.clone(),
        log.ring.clone(),
    )
    .with_demo(opts.demo)
    .with_actions(actions.clone());
    // Config files win over the built-in defaults published by `sources::start`.
    match ConfigApi::open(&opts.dir, hub, actions) {
        Ok(cfg) => state = state.with_config(cfg),
        Err(e) => tracing::error!(error = %e, "config is unavailable; the editor cannot save"),
    }

    let local_addr = SocketAddr::from(([127, 0, 0, 1], opts.port));
    let local = tokio::net::TcpListener::bind(local_addr)
        .await
        .with_context(|| format!("bind {local_addr}; is another agent running? try --port"))?;
    let local_app = server::local_router(state.clone(), opts.panel.clone(), opts.port);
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
    let lan = if opts.lan {
        let port = opts.lan_port.unwrap_or(DEFAULT_LAN_PORT);
        let addr = SocketAddr::from(([0, 0, 0, 0], port));
        let l = tokio::net::TcpListener::bind(addr)
            .await
            .with_context(|| format!("bind {addr}"))?;
        tracing::warn!("browser listener on http://{addr}: panel and /ws only, no /api");
        Some((l, server::lan_router(state, opts.panel)))
    } else {
        None
    };

    let usb_cfg = rustydeck_agent::usb::UsbConfig::new(opts.dir.clone());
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

    let shutdown = CancellationToken::new();
    let local_srv = axum::serve(local, local_app).with_graceful_shutdown(stopped(shutdown.clone()));
    let lan_srv = async {
        match lan {
            Some((l, app)) => {
                axum::serve(l, app)
                    .with_graceful_shutdown(stopped(shutdown.clone()))
                    .await
            }
            None => Ok(()),
        }
    };
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
        shutdown.cancel();
    };
    let (a, b, ()) = tokio::join!(local_srv, lan_srv, ctrl_c);
    supervisor.shutdown().await;
    a?;
    b?;
    Ok(())
}

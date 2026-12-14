use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use rustydeck_agent::{hub::Hub, server, sources};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().init();
    let mut demo = false;
    let mut lan = false;
    let mut port: u16 = 7878;
    let mut panel = PathBuf::from("web/apps/panel/dist");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--version" | "-V" => {
                println!("rustydeck-agent {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--demo" => demo = true,
            "--lan" => lan = true,
            "--port" => port = args.next().context("--port needs a value")?.parse()?,
            "--panel-dir" => {
                panel = PathBuf::from(args.next().context("--panel-dir needs a value")?);
            }
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    let hub = Arc::new(Hub::new());
    let src = tokio::spawn(sources::run(hub.clone(), demo));
    let ip = if lan { [0, 0, 0, 0] } else { [127, 0, 0, 1] };
    let addr = SocketAddr::from((ip, port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    tracing::info!("listening on http://{addr} (demo: {demo})");
    axum::serve(listener, server::router(hub, panel))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    src.abort();
    Ok(())
}

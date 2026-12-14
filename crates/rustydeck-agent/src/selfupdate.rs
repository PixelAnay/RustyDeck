//! Opt-in self-update glue (BLUEPRINT M11.2). The logic and the signature checks live in `rd-update`.
//!
//! * `rustydeck-agent --update` is the only thing that touches the network: it checks the signed manifest,
//!   downloads, verifies and stages a newer agent, and prints what it did. Nothing runs in the background.
//! * Every start calls [`apply_on_start`]: when a verified update is staged it is swapped in and the new exe is
//!   started in its place.

use std::path::Path;

use anyhow::Context;

/// Check, download and stage. Prints the outcome for the user.
pub fn run_cli(config_dir: &Path) -> anyhow::Result<()> {
    let fetcher = rd_update::UreqFetcher::new();
    let current = env!("CARGO_PKG_VERSION");
    let found = rd_update::check(
        &fetcher,
        rd_update::DEFAULT_MANIFEST_URL,
        rd_update::PUBLIC_KEY,
        current,
    )
    .context("check for updates")?;
    let Some(available) = found else {
        println!("RustyDeck {current} is up to date.");
        return Ok(());
    };
    rd_update::download_and_stage(&fetcher, rd_update::PUBLIC_KEY, &available, config_dir)
        .context("download the update")?;
    println!(
        "RustyDeck {} is downloaded and verified. It installs the next time the agent starts.",
        available.version
    );
    Ok(())
}

/// Swap in a staged update. Returns `true` when a new exe was started and this process should exit.
pub fn apply_on_start(config_dir: &Path) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    rd_update::cleanup_old(&exe);
    match rd_update::apply_pending(config_dir, &exe, env!("CARGO_PKG_VERSION")) {
        Ok(Some(path)) => match std::process::Command::new(path)
            .args(std::env::args_os().skip(1))
            .spawn()
        {
            Ok(_) => true,
            Err(e) => {
                tracing::error!("updated agent did not start: {e}");
                false
            }
        },
        Ok(None) => false,
        Err(e) => {
            tracing::warn!("could not install the staged update: {e}");
            false
        }
    }
}

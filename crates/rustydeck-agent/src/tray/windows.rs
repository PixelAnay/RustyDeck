//! The Windows tray: `tray-icon` on its own thread with a Win32 message loop, supervised by an async task.
//!
//! The thread creates the icon and menu (they belong to the thread that pumps messages), reports back through a
//! channel, then blocks in the message loop. The supervised task waits for the thread, stops it when the agent shuts
//! down, and fails (so the supervisor restarts it with backoff) when the loop ends for any other reason.

use std::time::Duration;

use rd_platform_windows::{autostart, clipboard, msgloop, shell};
use tokio::sync::oneshot;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, TrayIconBuilder, TrayIconEvent};

use super::{autostart_command, editor_url, panel_url, TrayCommand, TrayConfig, AUTOSTART_NAME};
use crate::supervisor::{RestartPolicy, Supervisor, TaskHandle};

/// Edge of the placeholder icon in pixels.
const ICON_SIZE: u32 = 32;

/// Plain solid square. A real icon needs the owner's decision (AGENTS.md: no logos without asking).
fn placeholder_rgba() -> Vec<u8> {
    let px = [0xB7, 0x41, 0x0E, 0xFF];
    px.iter()
        .copied()
        .cycle()
        .take((ICON_SIZE * ICON_SIZE * 4) as usize)
        .collect()
}

struct Ids {
    editor: MenuId,
    panel: MenuId,
    autostart: MenuId,
    diagnostics: MenuId,
    quit: MenuId,
}

impl Ids {
    fn command(&self, id: &MenuId) -> Option<TrayCommand> {
        if *id == self.editor {
            Some(TrayCommand::OpenEditor)
        } else if *id == self.panel {
            Some(TrayCommand::OpenPanel)
        } else if *id == self.autostart {
            Some(TrayCommand::ToggleAutostart)
        } else if *id == self.diagnostics {
            Some(TrayCommand::CopyDiagnostics)
        } else if *id == self.quit {
            Some(TrayCommand::Quit)
        } else {
            None
        }
    }
}

fn autostart_is_on() -> bool {
    match autostart::get(AUTOSTART_NAME) {
        Ok(v) => v.is_some(),
        Err(e) => {
            tracing::warn!(error = %e, "cannot read the autostart setting");
            false
        }
    }
}

/// Flip the autostart value and return the state that is now in effect.
fn toggle_autostart(currently_on: bool) -> bool {
    let result = if currently_on {
        autostart::set(AUTOSTART_NAME, None).map(|()| false)
    } else {
        std::env::current_exe()
            .map_err(|e| rd_platform_windows::Error::Os(e.to_string()))
            .and_then(|exe| autostart::set(AUTOSTART_NAME, Some(&autostart_command(&exe))))
            .map(|()| true)
    };
    match result {
        Ok(on) => on,
        Err(e) => {
            tracing::warn!(error = %e, "cannot change the autostart setting");
            autostart_is_on()
        }
    }
}

fn open(url: &str) {
    if let Err(e) = shell::open_url(url) {
        tracing::warn!(error = %e, "cannot open the browser");
    }
}

fn run_command(cmd: TrayCommand, cfg: &TrayConfig, autostart_item: &CheckMenuItem) {
    match cmd {
        TrayCommand::OpenEditor => open(&editor_url(
            cfg.port,
            cfg.auth.token().expose(),
            cfg.has_editor,
        )),
        TrayCommand::OpenPanel => open(&panel_url(cfg.port)),
        TrayCommand::ToggleAutostart => {
            let on = toggle_autostart(autostart_is_on());
            autostart_item.set_checked(on);
        }
        TrayCommand::CopyDiagnostics => {
            if let Err(e) = clipboard::set_text(&(cfg.diagnostics)()) {
                tracing::warn!(error = %e, "cannot copy diagnostics");
            }
        }
        TrayCommand::Quit => {
            tracing::info!("quit chosen in the tray");
            cfg.quit.cancel();
            // The supervised task stops the loop once it sees the cancellation.
        }
    }
}

/// Body of the tray thread. Sends the thread id (or the reason it could not start) through `ready`.
fn tray_thread(cfg: &TrayConfig, ready: oneshot::Sender<Result<u32, String>>) {
    msgloop::create_queue();
    let built = (|| -> Result<_, String> {
        let menu = Menu::new();
        let editor = MenuItem::new("Open editor", true, None);
        let panel = MenuItem::new("Open panel in browser", true, None);
        let autostart = CheckMenuItem::new("Start with Windows", true, autostart_is_on(), None);
        let diagnostics = MenuItem::new("Copy diagnostics", true, None);
        let quit = MenuItem::new("Quit", true, None);
        menu.append_items(&[
            &editor,
            &panel,
            &PredefinedMenuItem::separator(),
            &autostart,
            &diagnostics,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .map_err(|e| e.to_string())?;
        let icon =
            Icon::from_rgba(placeholder_rgba(), ICON_SIZE, ICON_SIZE).map_err(|e| e.to_string())?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("RustyDeck")
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;
        let ids = Ids {
            editor: editor.id().clone(),
            panel: panel.id().clone(),
            autostart: autostart.id().clone(),
            diagnostics: diagnostics.id().clone(),
            quit: quit.id().clone(),
        };
        Ok((tray, autostart, ids))
    })();
    let (tray, autostart_item, ids) = match built {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let _ = ready.send(Ok(msgloop::current_thread_id()));
    msgloop::run(|| {
        for ev in MenuEvent::receiver().try_iter() {
            if let Some(cmd) = ids.command(&ev.id) {
                run_command(cmd, cfg, &autostart_item);
            }
        }
        for ev in TrayIconEvent::receiver().try_iter() {
            if matches!(
                ev,
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            ) {
                run_command(TrayCommand::OpenEditor, cfg, &autostart_item);
            }
        }
    });
    drop(tray);
}

/// Start the tray under `supervisor`. Dropping the handle removes the icon.
pub fn spawn(supervisor: &Supervisor, cfg: TrayConfig) -> TaskHandle {
    let policy = RestartPolicy {
        initial: Duration::from_secs(5),
        max: Duration::from_secs(60),
        ..RestartPolicy::default()
    };
    supervisor.spawn("tray", policy, move |cancel| {
        let cfg = cfg.clone();
        async move {
            let (ready_tx, ready_rx) = oneshot::channel();
            let (done_tx, mut done_rx) = oneshot::channel::<()>();
            let thread_cfg = cfg.clone();
            std::thread::Builder::new()
                .name("tray".into())
                .spawn(move || {
                    tray_thread(&thread_cfg, ready_tx);
                    let _ = done_tx.send(());
                })
                .map_err(|e| format!("cannot start the tray thread: {e}"))?;
            let thread_id = ready_rx
                .await
                .map_err(|_| "the tray thread ended before it was ready".to_string())??;
            tracing::info!("tray icon is up");
            tokio::select! {
                () = cancel.cancelled() => {}
                () = cfg.quit.cancelled() => {}
                _ = &mut done_rx => {
                    return Err("the tray loop ended unexpectedly".to_string());
                }
            }
            if let Err(e) = msgloop::post_quit(thread_id) {
                tracing::warn!(error = %e, "cannot stop the tray loop");
            }
            let _ = done_rx.await;
            // Quit was chosen or the agent is stopping: wait for the supervisor to cancel us instead of restarting.
            cancel.cancelled().await;
            Ok::<(), String>(())
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::auth::LocalAuth;
    use crate::supervisor::TaskState;

    fn config(quit: CancellationToken) -> TrayConfig {
        TrayConfig {
            port: 1,
            auth: Arc::new(LocalAuth::with_token("t".into())),
            has_editor: true,
            diagnostics: Arc::new(String::new),
            quit,
        }
    }

    #[test]
    fn placeholder_icon_is_a_solid_square() {
        let px = placeholder_rgba();
        assert_eq!(px.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        assert!(px.chunks(4).all(|p| p == [0xB7, 0x41, 0x0E, 0xFF]));
    }

    /// Real OS: creates a tray icon, then stops it through the quit token and through supervisor shutdown.
    /// Run with `cargo test -p rustydeck-agent --lib -- --ignored real_tray`.
    #[tokio::test]
    #[ignore = "creates a real tray icon for a moment"]
    async fn real_tray_starts_and_stops_cleanly() {
        for use_quit in [true, false] {
            let sup = Supervisor::new();
            let quit = CancellationToken::new();
            let _h = spawn(&sup, config(quit.clone()));
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let h = sup.health();
            assert_eq!(h[0].name, "tray");
            assert_eq!(h[0].state, TaskState::Running, "{h:?}");
            assert_eq!(h[0].restarts, 0, "{h:?}");
            if use_quit {
                quit.cancel();
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            let started = Instant::now();
            sup.shutdown().await;
            assert!(started.elapsed() < Duration::from_secs(2));
        }
    }
}

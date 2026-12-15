//! Console handling for a GUI-subsystem build.
//!
//! The agent is built without a console window (`windows_subsystem = "windows"`), so double-clicking it or
//! starting it from a shortcut shows only the tray icon. When it is started from a terminal instead, this
//! attaches to that terminal so `--help` and error text still print there.
#![allow(unsafe_code)]

/// Attach to the parent process's console, if it has one. Does nothing (and fails quietly) when the agent
/// was started from Explorer, a shortcut or the Run key, which have no console.
pub fn attach_parent_console() {
    use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    // SAFETY: AttachConsole takes a process id constant and has no pointer arguments.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

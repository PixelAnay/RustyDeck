//! A plain Win32 message loop for the thread that owns the tray icon.
#![allow(unsafe_code)]

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW, TranslateMessage, MSG,
    PM_NOREMOVE, WM_QUIT,
};

use crate::Error;

/// Id of the calling thread, for [`post_quit`].
pub fn current_thread_id() -> u32 {
    // SAFETY: no arguments, no preconditions.
    unsafe { GetCurrentThreadId() }
}

/// Make this thread's message queue exist before another thread posts to it.
pub fn create_queue() {
    let mut msg = MSG::default();
    // SAFETY: `msg` is a valid out pointer; PM_NOREMOVE leaves the queue untouched and creates it.
    let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE) };
}

/// Ask the loop running on `thread_id` to return.
pub fn post_quit(thread_id: u32) -> Result<(), Error> {
    // SAFETY: posting a message to a thread id has no memory preconditions; it fails if the thread has no queue.
    unsafe { PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) }
        .map_err(|e| Error::Os(format!("cannot stop the tray loop: {e}")))
}

/// Block, dispatching messages, until `WM_QUIT`. `after_message` runs on this thread after every dispatched
/// message, which is where the tray drains its menu events. Sleeps in the kernel between messages: no timer.
pub fn run(mut after_message: impl FnMut()) {
    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a valid out pointer. GetMessageW returns 0 for WM_QUIT and -1 on error.
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 <= 0 {
            return;
        }
        // SAFETY: `msg` was filled in by GetMessageW just above.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        after_message();
    }
}

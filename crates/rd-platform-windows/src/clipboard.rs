//! Clipboard text (UTF-16) for the tray's "Copy diagnostics".
#![allow(unsafe_code)]

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

use crate::Error;

/// `CF_UNICODETEXT`.
const CF_UNICODETEXT: u32 = 13;

struct Open;

impl Open {
    fn new() -> Result<Self, Error> {
        // SAFETY: a null owner window attaches the clipboard to the current task, which is allowed.
        unsafe { OpenClipboard(None) }
            .map_err(|e| Error::Os(format!("cannot open the clipboard: {e}")))?;
        Ok(Self)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the clipboard was opened by `Open::new` on this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

pub fn set_text(text: &str) -> Result<(), Error> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let bytes = wide.len() * 2;
    let _clip = Open::new()?;
    // SAFETY: standard clipboard protocol. The block is allocated movable, locked only while we copy into it, and
    // ownership passes to the system when SetClipboardData succeeds; on failure it is freed here.
    unsafe {
        EmptyClipboard().map_err(|e| Error::Os(format!("cannot clear the clipboard: {e}")))?;
        let mem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes)
            .map_err(|e| Error::Os(format!("out of memory: {e}")))?;
        let dst = GlobalLock(mem).cast::<u16>();
        if dst.is_null() {
            let _ = GlobalFree(Some(mem));
            return Err(Error::Os("cannot lock clipboard memory".into()));
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
        let _ = GlobalUnlock(mem);
        if let Err(e) = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))) {
            let _ = GlobalFree(Some(mem));
            return Err(Error::Os(format!("cannot set the clipboard: {e}")));
        }
    }
    Ok(())
}

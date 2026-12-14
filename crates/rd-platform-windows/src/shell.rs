//! Shell helpers: open a URL in the default browser, show a native message box.
#![allow(unsafe_code)]

use windows::core::{w, HSTRING};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDOK, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, SW_SHOWNORMAL,
};

use crate::Error;

/// Only these schemes are handed to the shell. A file path or another scheme would run something other than a
/// browser page.
pub fn is_web_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Open `url` (http or https only) with the default browser through `ShellExecuteW`. The URL is passed as the
/// file argument of the `open` verb; no command line is built.
pub fn open_url(url: &str) -> Result<(), Error> {
    if !is_web_url(url) || url.contains('\0') {
        return Err(Error::NotAvailable(
            "only http and https links can be opened".into(),
        ));
    }
    let url = HSTRING::from(url);
    // SAFETY: all pointers come from live HSTRING or static wide strings that outlive the call; no window handle
    // and no parameters or working directory are passed.
    let code = unsafe { ShellExecuteW(None, w!("open"), &url, None, None, SW_SHOWNORMAL) };
    // Values above 32 mean success (documented return convention of ShellExecuteW).
    if code.0 as isize > 32 {
        Ok(())
    } else {
        Err(Error::Os(format!(
            "the shell could not open the link (code {})",
            code.0 as isize
        )))
    }
}

/// Show a modal error box and wait for OK. Used only for fatal startup failures, so a double-clicked agent never
/// exits without a word.
pub fn error_box(title: &str, text: &str) {
    let (title, text) = (HSTRING::from(title), HSTRING::from(text));
    // SAFETY: both strings are live HSTRINGs for the whole call; a null owner window is allowed.
    let r = unsafe { MessageBoxW(None, &text, &title, MB_OK | MB_ICONERROR | MB_SETFOREGROUND) };
    if r != IDOK {
        tracing::debug!("message box closed with {r:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_links_pass() {
        assert!(is_web_url("http://127.0.0.1:47600/editor/#t=abc"));
        assert!(is_web_url("https://example.com"));
        for bad in [
            "file:///C:/Windows/notepad.exe",
            "C:\\Windows\\notepad.exe",
            "cmd /c calc",
            "ms-settings:",
            "",
        ] {
            assert!(!is_web_url(bad), "{bad}");
            assert!(open_url(bad).is_err(), "{bad}");
        }
    }
}

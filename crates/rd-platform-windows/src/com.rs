//! COM initialisation shared by the adapters.

use std::sync::Once;

use windows::Win32::System::Com::CoIncrementMTAUsage;

/// Makes every thread of the process implicitly part of the multithreaded apartment. Without this, blocking on
/// `WinRT` async operations from a thread that never initialised COM can fail.
pub(crate) fn ensure_mta() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: CoIncrementMTAUsage has no preconditions; the returned cookie is intentionally leaked so the
        // MTA stays alive for the life of the process.
        #[allow(unsafe_code)]
        let cookie = unsafe { CoIncrementMTAUsage() };
        if let Err(e) = cookie {
            tracing::warn!(error = %e, "cannot join the multithreaded COM apartment");
        }
    });
}

pub(crate) fn os_err(e: &windows::core::Error) -> crate::Error {
    crate::Error::Os(e.to_string())
}

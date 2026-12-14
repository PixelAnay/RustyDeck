//! Local session for the editor and `/api` (BLUEPRINT 10.3).
//!
//! The agent creates a random token at start. The editor posts it once to `/api/session` and gets an `HttpOnly`,
//! `SameSite=Strict` cookie. Scripts may send `Authorization: Bearer <token>` instead.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::secret::Secret;

pub const COOKIE_NAME: &str = "rd_session";
/// Cookies kept at once; the oldest is forgotten first.
const MAX_SESSIONS: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("system random source failed: {0}")]
    Random(String),
    #[error("cannot write the token file: {0}")]
    Io(#[from] io::Error),
}

pub struct LocalAuth {
    token: Secret<String>,
    sessions: Mutex<Vec<String>>,
}

pub(crate) fn random_hex(bytes: usize) -> Result<String, AuthError> {
    use std::fmt::Write;
    let mut buf = vec![0_u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| AuthError::Random(e.to_string()))?;
    let mut out = String::with_capacity(bytes * 2);
    for b in buf {
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

/// Compare without stopping at the first difference.
pub(crate) fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

impl LocalAuth {
    /// New random 256-bit token.
    pub fn generate() -> Result<Self, AuthError> {
        Ok(Self::with_token(random_hex(32)?))
    }

    pub fn with_token(token: String) -> Self {
        Self {
            token: Secret::new(token),
            sessions: Mutex::new(Vec::new()),
        }
    }

    pub fn token(&self) -> &Secret<String> {
        &self.token
    }

    pub fn token_matches(&self, candidate: &str) -> bool {
        ct_eq(self.token.expose(), candidate)
    }

    /// Start a session: returns the cookie value.
    pub fn mint_session(&self) -> Result<String, AuthError> {
        let id = random_hex(24)?;
        let mut s = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        if s.len() >= MAX_SESSIONS {
            s.remove(0);
        }
        s.push(id.clone());
        Ok(id)
    }

    pub fn session_valid(&self, id: &str) -> bool {
        let s = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        let mut hit = false;
        for known in s.iter() {
            hit |= ct_eq(known, id);
        }
        hit
    }

    /// Cookie value from a `Cookie` header, if present.
    pub fn cookie_value(header: &str) -> Option<&str> {
        header.split(';').find_map(|part| {
            part.trim()
                .strip_prefix(COOKIE_NAME)
                .and_then(|r| r.strip_prefix('='))
        })
    }

    /// Write the token to `<dir>/local-token` for scripts. Readable by the owner only (0600 on Unix; on Windows
    /// the user profile directory is already private to the user).
    pub fn write_token_file(&self, dir: &Path) -> Result<PathBuf, AuthError> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("local-token");
        write_private(&path, self.token.expose())?;
        Ok(path)
    }
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(text.as_bytes())
}

#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_and_compare_exactly() {
        let a = LocalAuth::generate().expect("rng");
        let b = LocalAuth::generate().expect("rng");
        assert_eq!(a.token().expose().len(), 64);
        assert_ne!(a.token().expose(), b.token().expose());
        assert!(a.token_matches(a.token().expose()));
        assert!(!a.token_matches("nope"));
        assert!(!a.token_matches(""));
        assert_eq!(format!("{:?}", a.token()), "***");
    }

    #[test]
    fn sessions_are_bounded_and_checked() {
        let a = LocalAuth::with_token("t".into());
        let first = a.mint_session().expect("rng");
        assert!(a.session_valid(&first));
        assert!(!a.session_valid("other"));
        for _ in 0..MAX_SESSIONS {
            a.mint_session().expect("rng");
        }
        assert!(!a.session_valid(&first), "oldest session is forgotten");
    }

    #[test]
    fn parses_cookie_header() {
        assert_eq!(
            LocalAuth::cookie_value("a=1; rd_session=abc; b=2"),
            Some("abc")
        );
        assert_eq!(LocalAuth::cookie_value("rd_sessionx=abc"), None);
        assert_eq!(LocalAuth::cookie_value("a=1"), None);
    }

    #[test]
    fn token_file_is_written() {
        let dir = std::env::temp_dir().join(format!("rd-auth-test-{}", std::process::id()));
        let a = LocalAuth::with_token("abc".into());
        let p = a.write_token_file(&dir).expect("write");
        assert_eq!(std::fs::read_to_string(&p).expect("read"), "abc");
        let _ = std::fs::remove_dir_all(dir);
    }
}

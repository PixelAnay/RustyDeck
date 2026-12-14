//! One-time pairing codes with attempt limits, lockout and rate limiting (BLUEPRINT 8.3, 10.2).
//!
//! * One code is active at a time. It lives [`TTL`], takes [`MAX_ATTEMPTS`] wrong guesses and works once.
//! * Wrong guesses also count per source address: [`IP_FAIL_LIMIT`] of them inside [`IP_FAIL_WINDOW`] lock that
//!   address out for [`LOCKOUT`].
//! * Every claim request (right or wrong) counts against a per-address and a global rate limit.
//!
//! All functions take `now` so tests control the clock.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::time::{Duration, Instant};

use super::store::DeviceKind;
use crate::auth::ct_eq;

/// Characters a person can read out and type: no `0 O 1 I L`.
pub const ALPHABET: &[u8; 31] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
pub const CODE_LEN: usize = 8;
pub const TTL: Duration = Duration::from_secs(300);
pub const MAX_ATTEMPTS: u32 = 10;
pub const IP_FAIL_LIMIT: usize = 5;
pub const IP_FAIL_WINDOW: Duration = Duration::from_secs(600);
pub const LOCKOUT: Duration = Duration::from_secs(600);
pub const IP_RATE: usize = 20;
pub const GLOBAL_RATE: usize = 120;
pub const RATE_WINDOW: Duration = Duration::from_secs(60);
const MAX_TRACKED_IPS: usize = 1024;

/// A fresh code from the system random source (rejection sampling, no modulo bias).
pub fn generate_code() -> Result<String, getrandom::Error> {
    let mut out = String::with_capacity(CODE_LEN);
    let mut buf = [0_u8; 32];
    // 248 is the largest multiple of 31 below 256.
    while out.len() < CODE_LEN {
        getrandom::fill(&mut buf)?;
        for b in buf {
            if b < 248 && out.len() < CODE_LEN {
                out.push(char::from(ALPHABET[usize::from(b) % ALPHABET.len()]));
            }
        }
    }
    Ok(out)
}

/// `ABCD-EFGH` for display.
pub fn display_code(code: &str) -> String {
    let (a, b) = code.split_at(code.len().min(4));
    format!("{a}-{b}")
}

/// Uppercase and drop separators people type.
fn normalize(input: &str) -> String {
    input
        .chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimError {
    /// Wrong, already used, burned or no code at all. One answer for all of them.
    InvalidCode,
    Expired,
    /// This address guessed wrong too often.
    Locked {
        retry_after: Duration,
    },
    RateLimited {
        retry_after: Duration,
    },
}

/// What happened to the last pairing session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Claimed { device_id: String, name: String },
    Cancelled,
    TooManyAttempts,
}

#[derive(Debug, Clone)]
struct Active {
    code: String,
    kind: DeviceKind,
    expires: Instant,
    attempts_left: u32,
}

#[derive(Default)]
struct IpState {
    hits: VecDeque<Instant>,
    fails: VecDeque<Instant>,
    locked_until: Option<Instant>,
}

#[derive(Default)]
pub struct Codes {
    active: Option<Active>,
    outcome: Option<Outcome>,
    ips: HashMap<IpAddr, IpState>,
    global: VecDeque<Instant>,
}

/// Status for the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub active: bool,
    pub kind: Option<DeviceKind>,
    pub code: Option<String>,
    pub expires_in: Option<Duration>,
    pub attempts_left: Option<u32>,
    pub outcome: Option<Outcome>,
    /// The code ran out of time (set while `active` is false).
    pub expired: bool,
}

/// IPv4-mapped IPv6 becomes IPv4; other IPv6 addresses are grouped by /64 so one host cannot dodge the limits by
/// rotating addresses inside its prefix.
pub fn ip_key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => {
                let mut o = v6.octets();
                o[8..].fill(0);
                IpAddr::V6(o.into())
            }
        },
        v4 @ IpAddr::V4(_) => v4,
    }
}

fn prune(q: &mut VecDeque<Instant>, now: Instant, window: Duration) {
    while q
        .front()
        .is_some_and(|t| now.saturating_duration_since(*t) >= window)
    {
        q.pop_front();
    }
}

impl Codes {
    /// Make `code` the only active code. Replaces any earlier one.
    pub fn start(&mut self, code: String, kind: DeviceKind, now: Instant) {
        self.active = Some(Active {
            code,
            kind,
            expires: now + TTL,
            attempts_left: MAX_ATTEMPTS,
        });
        self.outcome = None;
    }

    pub fn cancel(&mut self) {
        if self.active.take().is_some() {
            self.outcome = Some(Outcome::Cancelled);
        }
    }

    pub fn set_claimed(&mut self, device_id: String, name: String) {
        self.outcome = Some(Outcome::Claimed { device_id, name });
    }

    pub fn status(&self, now: Instant) -> Status {
        let live = self.active.as_ref().filter(|a| now < a.expires);
        Status {
            active: live.is_some(),
            kind: self.active.as_ref().map(|a| a.kind),
            code: live.map(|a| display_code(&a.code)),
            expires_in: live.map(|a| a.expires.saturating_duration_since(now)),
            attempts_left: live.map(|a| a.attempts_left),
            outcome: self.outcome.clone(),
            expired: self.active.as_ref().is_some_and(|a| now >= a.expires),
        }
    }

    /// Check a claim. On success the code is used up.
    pub fn check(
        &mut self,
        ip: IpAddr,
        input: &str,
        kind: DeviceKind,
        now: Instant,
    ) -> Result<(), ClaimError> {
        let ip = ip_key(ip);
        self.gate(ip, now)?;
        let Some(active) = self.active.as_mut() else {
            self.fail(ip, now);
            return Err(ClaimError::InvalidCode);
        };
        if now >= active.expires {
            return Err(ClaimError::Expired);
        }
        let guess = normalize(input);
        // Compare in constant time; the kind and the attempt budget are checked in the same step.
        let code_ok = ct_eq(&guess, &active.code);
        if active.attempts_left == 0 || !code_ok || active.kind != kind {
            active.attempts_left = active.attempts_left.saturating_sub(1);
            if active.attempts_left == 0 {
                self.active = None;
                self.outcome = Some(Outcome::TooManyAttempts);
            }
            self.fail(ip, now);
            return Err(ClaimError::InvalidCode);
        }
        self.active = None;
        if let Some(s) = self.ips.get_mut(&ip) {
            s.fails.clear();
        }
        Ok(())
    }

    /// Lockout and rate limits. Counts this request.
    fn gate(&mut self, ip: IpAddr, now: Instant) -> Result<(), ClaimError> {
        if self.ips.len() >= MAX_TRACKED_IPS && !self.ips.contains_key(&ip) {
            self.ips.retain(|_, s| {
                prune(&mut s.hits, now, RATE_WINDOW);
                prune(&mut s.fails, now, IP_FAIL_WINDOW);
                s.locked_until.is_some_and(|t| t > now) || !s.hits.is_empty() || !s.fails.is_empty()
            });
            if self.ips.len() >= MAX_TRACKED_IPS {
                return Err(ClaimError::RateLimited {
                    retry_after: RATE_WINDOW,
                });
            }
        }
        let st = self.ips.entry(ip).or_default();
        if let Some(until) = st.locked_until {
            if until > now {
                return Err(ClaimError::Locked {
                    retry_after: until.saturating_duration_since(now),
                });
            }
            st.locked_until = None;
            st.fails.clear();
        }
        prune(&mut st.hits, now, RATE_WINDOW);
        prune(&mut self.global, now, RATE_WINDOW);
        if st.hits.len() >= IP_RATE || self.global.len() >= GLOBAL_RATE {
            return Err(ClaimError::RateLimited {
                retry_after: RATE_WINDOW,
            });
        }
        st.hits.push_back(now);
        self.global.push_back(now);
        Ok(())
    }

    fn fail(&mut self, ip: IpAddr, now: Instant) {
        let st = self.ips.entry(ip).or_default();
        prune(&mut st.fails, now, IP_FAIL_WINDOW);
        st.fails.push_back(now);
        if st.fails.len() >= IP_FAIL_LIMIT {
            st.locked_until = Some(now + LOCKOUT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: DeviceKind = DeviceKind::Android;

    fn ip(n: u8) -> IpAddr {
        IpAddr::from([192, 168, 1, n])
    }

    fn started(now: Instant) -> Codes {
        let mut c = Codes::default();
        c.start("ABCDEFGH".into(), A, now);
        c
    }

    #[test]
    fn generated_codes_use_the_alphabet_and_differ() {
        let a = generate_code().unwrap();
        assert_eq!(a.len(), CODE_LEN);
        assert!(a.bytes().all(|b| ALPHABET.contains(&b)));
        assert_ne!(a, generate_code().unwrap());
        assert_eq!(display_code("ABCDEFGH"), "ABCD-EFGH");
        for ch in ['0', 'O', '1', 'I', 'L'] {
            assert!(!ALPHABET.contains(&(ch as u8)));
        }
    }

    #[test]
    fn right_code_works_once_and_input_is_forgiving() {
        let now = Instant::now();
        let mut c = started(now);
        assert_eq!(c.check(ip(1), " abcd-efgh ", A, now), Ok(()));
        assert_eq!(
            c.check(ip(1), "ABCDEFGH", A, now),
            Err(ClaimError::InvalidCode)
        );
        assert!(!c.status(now).active);
    }

    #[test]
    fn wrong_kind_is_a_wrong_guess() {
        let now = Instant::now();
        let mut c = started(now);
        assert_eq!(
            c.check(ip(1), "ABCDEFGH", DeviceKind::Browser, now),
            Err(ClaimError::InvalidCode)
        );
        assert_eq!(c.status(now).attempts_left, Some(MAX_ATTEMPTS - 1));
    }

    #[test]
    fn expired_codes_are_reported_as_expired() {
        let now = Instant::now();
        let mut c = started(now);
        let later = now + TTL;
        assert_eq!(
            c.check(ip(1), "ABCDEFGH", A, later),
            Err(ClaimError::Expired)
        );
        let s = c.status(later);
        assert!(!s.active && s.expired);
        assert_eq!(c.status(now).expires_in, Some(TTL));
    }

    #[test]
    fn the_code_burns_after_ten_wrong_guesses_even_from_many_addresses() {
        let now = Instant::now();
        let mut c = started(now);
        for i in 0..10_u8 {
            // Two guesses per address stay under the per-address lockout.
            assert_eq!(
                c.check(ip(10 + i / 2), "AAAAAAAA", A, now),
                Err(ClaimError::InvalidCode)
            );
        }
        assert_eq!(c.status(now).outcome, Some(Outcome::TooManyAttempts));
        assert_eq!(
            c.check(ip(99), "ABCDEFGH", A, now),
            Err(ClaimError::InvalidCode)
        );
    }

    #[test]
    fn an_address_is_locked_out_after_five_wrong_guesses() {
        let now = Instant::now();
        let mut c = started(now);
        for _ in 0..IP_FAIL_LIMIT {
            assert_eq!(
                c.check(ip(7), "AAAAAAAA", A, now),
                Err(ClaimError::InvalidCode)
            );
        }
        // Even the right code is refused while locked.
        assert!(matches!(
            c.check(ip(7), "ABCDEFGH", A, now),
            Err(ClaimError::Locked { .. })
        ));
        // Other addresses are not affected.
        assert_eq!(c.check(ip(8), "ABCDEFGH", A, now), Ok(()));
        // The lockout ends.
        let mut c = started(now);
        for _ in 0..IP_FAIL_LIMIT {
            let _ = c.check(ip(7), "AAAAAAAA", A, now);
        }
        // The code is only valid for five minutes, so a new one is started when the lockout is over.
        c.start("ABCDEFGH".into(), A, now + LOCKOUT);
        assert_eq!(c.check(ip(7), "ABCDEFGH", A, now + LOCKOUT), Ok(()));
    }

    #[test]
    fn requests_are_rate_limited_per_address_and_globally() {
        let now = Instant::now();
        let mut c = started(now);
        for _ in 0..IP_RATE {
            let _ = c.check(ip(1), "ABCDEFGH", DeviceKind::Browser, now);
        }
        // The address is now locked (fails) or rate limited; either way the right claim is refused.
        assert!(c.check(ip(1), "ABCDEFGH", A, now).is_err());
        let mut c = Codes::default();
        for i in 0..GLOBAL_RATE {
            let _ = c.check(
                IpAddr::from([10, 0, (i / 250) as u8, (i % 250) as u8]),
                "x",
                A,
                now,
            );
        }
        assert!(matches!(
            c.check(ip(200), "x", A, now),
            Err(ClaimError::RateLimited { .. })
        ));
        assert_eq!(
            c.check(ip(200), "x", A, now + RATE_WINDOW),
            Err(ClaimError::InvalidCode)
        );
    }

    #[test]
    fn ipv6_addresses_share_limits_by_prefix() {
        let a: IpAddr = "2001:db8::1".parse().unwrap();
        let b: IpAddr = "2001:db8::ffff".parse().unwrap();
        assert_eq!(ip_key(a), ip_key(b));
        let mapped: IpAddr = "::ffff:192.168.1.5".parse().unwrap();
        assert_eq!(ip_key(mapped), ip(5));
    }

    #[test]
    fn starting_again_replaces_the_code_and_resets_attempts() {
        let now = Instant::now();
        let mut c = started(now);
        let _ = c.check(ip(1), "AAAAAAAA", A, now);
        c.start("ZZZZZZZZ".into(), A, now);
        assert_eq!(c.status(now).attempts_left, Some(MAX_ATTEMPTS));
        assert_eq!(
            c.check(ip(2), "ABCDEFGH", A, now),
            Err(ClaimError::InvalidCode)
        );
        assert_eq!(c.check(ip(2), "ZZZZZZZZ", A, now), Ok(()));
        c.start("YYYYYYYY".into(), A, now);
        c.cancel();
        assert_eq!(c.status(now).outcome, Some(Outcome::Cancelled));
    }
}

//! The UI's session (v2 spec §6, plan Task 3.2): the person at the machine signs in with a
//! one-time code the app minted in-process and printed or opened for them, and gets a cookie.
//!
//! - **The code** lives 60 seconds and works once: redeeming it — successfully or not — spends it.
//!   It never leaves the process except in the URL the app hands to the person's browser or window.
//! - **The cookie** (`lodestash_session`) is `HttpOnly` (no script reads it), `SameSite=Strict` (no
//!   other site's page sends it) and `Path=/`; it carries 244 random bits and is good until the app
//!   exits. It is never logged and never in a response body — only in the one `Set-Cookie`.
//! - **Comparisons are constant-time** in the secret's length, for codes, sessions and the bearer
//!   token alike: a probe learns nothing from how long a wrong guess took.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a minted code may be redeemed.
pub const CODE_LIFETIME: Duration = Duration::from_secs(60);
/// The session cookie's name.
pub const COOKIE: &str = "lodestash_session";
/// Live sessions kept at once; the oldest goes when a new one would exceed it.
const MAX_SESSIONS: usize = 32;

/// Codes waiting to be redeemed, and the sessions they became.
#[derive(Default)]
pub(crate) struct Sessions {
    codes: Mutex<Vec<(String, Instant)>>,
    live: Mutex<Vec<String>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Equal, in time that depends only on the lengths.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(diff) == 0
}

fn random_hex(uuids: usize) -> String {
    (0..uuids)
        .map(|_| uuid::Uuid::new_v4().simple().to_string())
        .collect()
}

impl Sessions {
    /// A fresh one-time code, redeemable for `ttl`.
    pub(crate) fn mint(&self, ttl: Duration) -> String {
        let code = random_hex(1);
        let now = Instant::now();
        let mut codes = lock(&self.codes);
        codes.retain(|(_, until)| *until > now);
        codes.push((code.clone(), now + ttl));
        code
    }

    /// Spend `code`: a new session id when it was live, `None` when it is unknown, already used
    /// or expired. A matching code is removed whatever its age — a code works once.
    pub(crate) fn redeem(&self, code: &str) -> Option<String> {
        let now = Instant::now();
        let live = {
            let mut codes = lock(&self.codes);
            let found = codes
                .iter()
                .position(|(c, _)| same(c.as_bytes(), code.as_bytes()));
            let live = found.map(|i| codes.remove(i).1 > now).unwrap_or(false);
            codes.retain(|(_, until)| *until > now);
            live
        };
        if !live {
            return None;
        }
        let session = random_hex(2);
        let mut sessions = lock(&self.live);
        if sessions.len() >= MAX_SESSIONS {
            sessions.remove(0);
        }
        sessions.push(session.clone());
        Some(session)
    }

    /// Is `session` one this server issued?
    pub(crate) fn knows(&self, session: &str) -> bool {
        // Every live session is compared, so the time does not say which one nearly matched.
        lock(&self.live)
            .iter()
            .fold(false, |hit, s| same(s.as_bytes(), session.as_bytes()) | hit)
    }
}

/// The `Set-Cookie` value for a new session.
pub(crate) fn set_cookie(session: &str) -> String {
    format!("{COOKIE}={session}; HttpOnly; SameSite=Strict; Path=/")
}

/// The session cookie a request carries, if any — every `Cookie` header, every pair.
pub(crate) fn cookie_of(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get_all(axum::http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_works_once_and_not_after_it_expires() {
        let s = Sessions::default();
        let code = s.mint(CODE_LIFETIME);
        let session = s.redeem(&code).expect("a fresh code");
        assert!(s.knows(&session));
        assert!(s.redeem(&code).is_none(), "a code works once");

        let stale = s.mint(Duration::ZERO);
        assert!(s.redeem(&stale).is_none(), "an expired code");
        assert!(s.redeem("not-a-code").is_none());
        assert!(!s.knows("not-a-session"));
        assert!(!s.knows(&code), "a code is not a session");
    }

    #[test]
    fn equality_is_by_value_and_length() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"abcd"));
        assert!(same(b"", b""));
    }

    #[test]
    fn the_cookie_is_found_among_others() {
        let mut h = axum::http::HeaderMap::new();
        h.append(axum::http::header::COOKIE, "a=1; b=2".parse().unwrap());
        assert_eq!(cookie_of(&h), None);
        h.append(
            axum::http::header::COOKIE,
            format!("x=y; {COOKIE}=s3cr3t").parse().unwrap(),
        );
        assert_eq!(cookie_of(&h).as_deref(), Some("s3cr3t"));
        assert_eq!(
            set_cookie("v"),
            "lodestash_session=v; HttpOnly; SameSite=Strict; Path=/"
        );
    }
}

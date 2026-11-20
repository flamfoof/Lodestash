//! The one gate every outbound HTTP request passes ([`begin`]) — the cloud tagger, Ollama, the
//! model downloads — so a process can be made provably offline.
//!
//! A test calls [`deny_all`] and afterwards asserts [`attempts`] is still zero: with the gate
//! shut no request is sent, and the count says none was even tried. "The host does not resolve"
//! proves neither. Process-wide on purpose: a lane that makes a request does so on its own
//! thread, long after the code that configured it returned.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static ATTEMPTS: AtomicU64 = AtomicU64::new(0);
static DENIED: AtomicBool = AtomicBool::new(false);

/// Refuse every outbound request in this process from now on. There is no way back: a process
/// that has promised to be offline stays offline.
pub fn deny_all() {
    DENIED.store(true, Ordering::SeqCst);
}

/// How many outbound requests this process has tried to make, refused ones included.
pub fn attempts() -> u64 {
    ATTEMPTS.load(Ordering::SeqCst)
}

/// Call before sending a request to `url`. `Err` when the process is offline — nothing may be
/// sent then.
pub fn begin(url: &str) -> Result<(), String> {
    ATTEMPTS.fetch_add(1, Ordering::SeqCst);
    if DENIED.load(Ordering::SeqCst) {
        let host = crate::endpoint::host_of(url).unwrap_or_default();
        tracing::warn!(%host, "an outbound request was refused: this process is offline");
        return Err(format!(
            "outbound requests are switched off in this process; nothing was sent to {host}"
        ));
    }
    Ok(())
}

//! Where a secret rests outside `config.json`: the cloud API key (AI-PIPELINE §5.1), the MCP
//! server's access token (UI-SPEC §11.5) and each agent destination's own token (ADR-0044,
//! [`SecretVault`]).
//!
//! The person's own profile keeps them in the OS credential store ([`OsCredential`]: Windows
//! Credential Manager via `keyring`, one entry per secret under the service `Lodestash`). Any other
//! profile — a test, the web gate, a fixture run — never touches that store: the config store keeps
//! its key in its own file, and the MCP token is held in memory ([`MemorySecret`]). A test hands in
//! a store of its own.

use std::sync::Mutex;

/// One secret's resting place. Every call is failure-tolerant: a locked or absent store never
/// breaks a load or a save — a load that fails holds nothing, and a write that fails says so.
pub trait SecretStore: Send + Sync {
    fn load(&self) -> Option<String>;
    /// Store the secret; `true` only when it was written.
    fn store(&self, secret: &str) -> bool;
    /// Remove the secret; `true` when the store holds none afterwards — the entry removed, or
    /// none there to remove. `false`: the store refused, so the secret is still there and the
    /// next [`Self::load`] reads it back. A caller that reports the secret gone on `false` is
    /// reporting something untrue (KANBAN R24).
    #[must_use = "a refused clear leaves the secret in the store"]
    fn clear(&self) -> bool;
}

/// An entry of the OS credential store. Only Windows has one wired: everywhere else nothing is
/// stored, and the caller falls back (the API key to the config file, the MCP token to memory).
pub(crate) struct OsCredential {
    #[cfg_attr(not(windows), allow(dead_code))]
    user: &'static str,
}

impl OsCredential {
    /// The cloud API key.
    pub(crate) const API_KEY: OsCredential = OsCredential { user: "api_key" };
    /// The MCP server's access token.
    pub(crate) const MCP_TOKEN: OsCredential = OsCredential {
        user: "mcp_http_token",
    };

    #[cfg(windows)]
    fn entry(&self) -> Option<keyring::Entry> {
        keyring::Entry::new("Lodestash", self.user).ok()
    }
}

/// Did deleting an OS credential leave none behind? An entry that was never there is as gone as
/// one just removed; anything else is the store refusing, logged here once for every caller
/// (`what` names the secret — never its value).
#[cfg(windows)]
fn deleted(result: keyring::Result<()>, what: &str) -> bool {
    match result {
        Ok(()) | Err(keyring::Error::NoEntry) => true,
        Err(e) => {
            tracing::error!(
                secret = what,
                error = %e,
                "the credential store refused to remove a secret; it is still stored"
            );
            false
        }
    }
}

#[cfg(windows)]
impl SecretStore for OsCredential {
    fn load(&self) -> Option<String> {
        self.entry().and_then(|e| e.get_password().ok())
    }

    fn store(&self, secret: &str) -> bool {
        self.entry().is_some_and(|e| e.set_password(secret).is_ok())
    }

    fn clear(&self) -> bool {
        // No entry can be named: none can be loaded either, so there is nothing left behind.
        self.entry()
            .is_none_or(|e| deleted(e.delete_credential(), self.user))
    }
}

#[cfg(not(windows))]
impl SecretStore for OsCredential {
    fn load(&self) -> Option<String> {
        None
    }

    fn store(&self, _: &str) -> bool {
        false // no OS store wired for this platform
    }

    fn clear(&self) -> bool {
        true // nothing is ever stored here
    }
}

/// Many secrets of one kind, each under a name — the agent destinations' own tokens (ADR-0044),
/// one per destination id. Failure-tolerant like [`SecretStore`].
pub trait SecretVault: Send + Sync {
    fn load(&self, name: &str) -> Option<String>;
    /// Store `secret` under `name`; `true` only when it was written.
    fn store(&self, name: &str, secret: &str) -> bool;
    /// Remove the secret under `name`. It answers nothing — `lodestash-api`'s tests implement
    /// this trait, so its shape changes with them — and a caller that must know reads back with
    /// [`Self::load`]. The OS vault logs a removal the store refused.
    fn clear(&self, name: &str);
}

/// The OS credential store's entries for agent destinations' tokens: one generic credential per
/// destination, user `mcp_destination_token.<id>` under the service `Lodestash` — so the target
/// name `keyring` gives it is `mcp_destination_token.<id>.Lodestash`. A destination id is
/// `[A-Za-z0-9_-]{1,32}` (`DestinationId`), so every such name starts with
/// [`DESTINATION_TOKEN_PREFIX`] and ends `.Lodestash`: what the uninstaller enumerates
/// (`crates/lodestash-desktop/nsis/hooks.nsh`, `CredEnumerateW` on the prefix).
pub(crate) struct OsVault {
    #[cfg_attr(not(windows), allow(dead_code))]
    service: String,
}

/// The user-name prefix of every agent destination token's credential (ADR-0044).
pub const DESTINATION_TOKEN_PREFIX: &str = "mcp_destination_token.";

impl OsVault {
    /// The app's own entries.
    pub(crate) fn destinations() -> Self {
        Self {
            service: "Lodestash".into(),
        }
    }

    /// Entries under another service — a test's own, which it removes, never the app's. Windows
    /// only, as its one caller is: the test of the name the Windows uninstaller enumerates.
    #[cfg(all(test, windows))]
    pub(crate) fn under(service: &str) -> Self {
        Self {
            service: service.into(),
        }
    }

    #[cfg(windows)]
    fn entry(&self, name: &str) -> Option<keyring::Entry> {
        keyring::Entry::new(&self.service, &format!("{DESTINATION_TOKEN_PREFIX}{name}")).ok()
    }
}

#[cfg(windows)]
impl SecretVault for OsVault {
    fn load(&self, name: &str) -> Option<String> {
        self.entry(name).and_then(|e| e.get_password().ok())
    }

    fn store(&self, name: &str, secret: &str) -> bool {
        self.entry(name)
            .is_some_and(|e| e.set_password(secret).is_ok())
    }

    fn clear(&self, name: &str) {
        if let Some(e) = self.entry(name) {
            deleted(e.delete_credential(), "mcp_destination_token");
        }
    }
}

#[cfg(not(windows))]
impl SecretVault for OsVault {
    fn load(&self, _: &str) -> Option<String> {
        None
    }

    fn store(&self, _: &str, _: &str) -> bool {
        false // no OS store wired for this platform
    }

    fn clear(&self, _: &str) {}
}

/// Named secrets held for as long as this process runs, and written nowhere.
#[derive(Default)]
pub struct MemoryVault(Mutex<std::collections::BTreeMap<String, String>>);

impl SecretVault for MemoryVault {
    fn load(&self, name: &str) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(name)
            .cloned()
    }

    fn store(&self, name: &str, secret: &str) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(name.to_string(), secret.to_string());
        true
    }

    fn clear(&self, name: &str) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(name);
    }
}

/// Are `a` and `b` the same secret? Every byte of the longer is read whatever they hold, so the
/// time taken says nothing about where they first differ.
pub fn same_secret(a: &[u8], b: &[u8]) -> bool {
    let mut diff = u8::from(a.len() != b.len());
    for i in 0..a.len().max(b.len()) {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
    }
    std::hint::black_box(diff) == 0
}

/// A secret held for as long as this process runs, and written nowhere.
#[derive(Default)]
pub struct MemorySecret(Mutex<Option<String>>);

impl SecretStore for MemorySecret {
    fn load(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn store(&self, secret: &str) -> bool {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = Some(secret.to_string());
        true
    }

    fn clear(&self) -> bool {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = None;
        true
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::deleted;

    /// What a delete in the OS credential store means to a caller (KANBAN R24): an entry that is
    /// gone — removed now, or never there — is cleared; a store that refuses is not, and a caller
    /// must not report the secret removed. No real store is touched: these are its answers.
    #[test]
    fn a_missing_entry_is_cleared_and_a_refused_delete_is_not() {
        assert!(deleted(Ok(()), "test"));
        assert!(deleted(Err(keyring::Error::NoEntry), "test"));
        let refused = keyring::Error::NoStorageAccess("the store is locked".into());
        assert!(!deleted(Err(refused), "test"));
        let failed = keyring::Error::PlatformFailure("the service is gone".into());
        assert!(!deleted(Err(failed), "test"));
    }
}

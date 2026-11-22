//! Where a secret rests outside `config.json`: the cloud API key (AI-PIPELINE §5.1) and the MCP
//! server's access token (UI-SPEC §11.5).
//!
//! The person's own profile keeps them in the OS credential store ([`OsCredential`]: Windows
//! Credential Manager via `keyring`, one entry per secret under the service `Lodestash`). Any other
//! profile — a test, the web gate, a fixture run — never touches that store: the config store keeps
//! its key in its own file, and the MCP token is held in memory ([`MemorySecret`]). A test hands in
//! a store of its own.

use std::sync::Mutex;

/// One secret's resting place. Every call is failure-tolerant: a locked or absent store never
/// breaks a load or a save, it just holds nothing.
pub trait SecretStore: Send + Sync {
    fn load(&self) -> Option<String>;
    /// Store the secret; `true` only when it was written.
    fn store(&self, secret: &str) -> bool;
    fn clear(&self);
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

#[cfg(windows)]
impl SecretStore for OsCredential {
    fn load(&self) -> Option<String> {
        self.entry().and_then(|e| e.get_password().ok())
    }

    fn store(&self, secret: &str) -> bool {
        self.entry().is_some_and(|e| e.set_password(secret).is_ok())
    }

    fn clear(&self) {
        if let Some(e) = self.entry() {
            let _ = e.delete_credential();
        }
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

    fn clear(&self) {}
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

    fn clear(&self) {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
}

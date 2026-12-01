//! The agent destinations' own access tokens (ADR-0044).
//!
//! **What one is.** A secret the person gives one MCP host, so that a request carrying it is known
//! to come from that destination — not from the host's own say-so, nor from the label the person
//! typed. The `--http` server admits a host that presents it, as it admits one with the server's
//! access token, and forwards it to the app with every request; the app looks it up here and
//! answers that destination's byte consent alone (`egress::agent_may_receive_as`). A host with no
//! token of its own keeps using the server's: it is told apart from nobody and gets what every
//! destination allows, as before (ADR-0032).
//!
//! **Where it rests.** Like the server's own token: the person's own profile keeps each in the OS
//! credential store (`secrets::OsVault`, one entry per destination, named by its id), anything
//! else in memory for the run. It leaves the engine through `reveal_destination_token` (the
//! person's session) and the `--http` child's environment — never `config.json`, the Settings
//! answer, the status or a log line.
//!
//! **What binds it to its destination** is the destination's `own_token` flag in the config, which
//! only the token operations raise or clear. A stored token is loaded for a destination that has
//! the flag and for no other, and the entry of one that has not is cleared when it is first seen:
//! an id used again after its destination was removed never inherits the removed one's token, even
//! if clearing it then failed. A destination taken out of the list, or its flag cleared, has its
//! token forgotten and its entry cleared at once.

use std::collections::{BTreeMap, BTreeSet};

use lodestash_protocol::dto::AgentDestination;

use crate::secrets::{same_secret, SecretVault};

/// A fresh destination token: 244 random bits (two v4 UUIDs, as the server's token) as hex, behind
/// a prefix the log redaction recognises (`lodestash_log::redact`).
pub(crate) fn mint() -> String {
    format!(
        "lode-dst-{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// What the server accepts: 32+ visible ASCII characters and no `,` (the child's list separator).
fn usable(token: &str) -> bool {
    token.len() >= 32 && token.bytes().all(|b| b.is_ascii_graphic() && b != b',')
}

/// The destinations' tokens and where they rest.
pub(crate) struct DestinationTokens {
    vault: Box<dyn SecretVault>,
    /// The vault outlives the process (the OS credential store), as opposed to memory.
    durable: bool,
    /// Destination id → its token, for every destination that has one now.
    held: BTreeMap<String, String>,
    /// The ids whose stored entry has been looked at (loaded, or cleared as stale).
    seen: BTreeSet<String>,
    /// The ids the last config listed: one that leaves the list has its entry cleared.
    listed: BTreeSet<String>,
}

impl DestinationTokens {
    pub(crate) fn new(vault: Box<dyn SecretVault>, durable: bool) -> Self {
        Self {
            vault,
            durable,
            held: BTreeMap::new(),
            seen: BTreeSet::new(),
            listed: BTreeSet::new(),
        }
    }

    /// Follow the config's destination list: load the token of each destination flagged as having
    /// one (once), clear the entry of each that is not (once), and forget — and clear — the token
    /// of each that left the list or lost its flag.
    pub(crate) fn sync(&mut self, destinations: &[AgentDestination]) {
        let now: BTreeSet<String> = destinations.iter().map(|d| d.id.clone()).collect();
        for gone in self.listed.difference(&now) {
            self.held.remove(gone);
            self.vault.clear(gone);
        }
        for d in destinations {
            if d.own_token {
                if self.seen.insert(d.id.clone()) {
                    match self.vault.load(&d.id).filter(|t| usable(t)) {
                        Some(token) => {
                            self.held.insert(d.id.clone(), token);
                        }
                        None => tracing::warn!(
                            destination = %d.id,
                            "an agent destination's own token was not found where it is kept; \
                             its host is refused until the token is made again"
                        ),
                    }
                }
            } else {
                let had = self.held.remove(&d.id).is_some();
                if had || self.seen.insert(d.id.clone()) {
                    self.vault.clear(&d.id);
                }
            }
        }
        self.listed = now;
    }

    /// Does destination `id` have a token now?
    #[cfg(test)]
    pub(crate) fn has(&self, id: &str) -> bool {
        self.held.contains_key(id)
    }

    /// Destination `id`'s token, if it has one.
    pub(crate) fn token(&self, id: &str) -> Option<String> {
        self.held.get(id).cloned()
    }

    /// A new token for destination `id`, in place of any it had, wherever it was kept. When the
    /// vault will not take it, the old entry is cleared all the same — a replaced token left there
    /// would be loaded back, and accepted again, on the next start — and the new one is held for
    /// this run.
    pub(crate) fn replace(&mut self, id: &str) -> String {
        let token = mint();
        if !self.vault.store(id, &token) {
            self.vault.clear(id);
            if self.durable {
                tracing::warn!(
                    destination = %id,
                    "an agent destination's token is held for this run only: the credential store \
                     would not keep it"
                );
            }
        }
        self.seen.insert(id.to_string());
        self.held.insert(id.to_string(), token.clone());
        token
    }

    /// Which destination `presented` is the token of. Every held token is compared in full, in
    /// time that does not depend on where — or whether — one matches.
    pub(crate) fn identify(&self, presented: &[u8]) -> Option<String> {
        let mut found = None;
        for (id, token) in &self.held {
            if same_secret(token.as_bytes(), presented) && found.is_none() {
                found = Some(id.clone());
            }
        }
        found
    }

    /// Every token held, in a fixed order: what the `--http` child admits besides its own.
    pub(crate) fn all(&self) -> Vec<String> {
        let mut all: Vec<String> = self.held.values().cloned().collect();
        all.sort();
        all
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A vault a test can look into, standing for the OS store.
    #[derive(Clone, Default)]
    struct Vault(Arc<Mutex<BTreeMap<String, String>>>);

    impl SecretVault for Vault {
        fn load(&self, name: &str) -> Option<String> {
            self.0.lock().unwrap().get(name).cloned()
        }
        fn store(&self, name: &str, secret: &str) -> bool {
            self.0.lock().unwrap().insert(name.into(), secret.into());
            true
        }
        fn clear(&self, name: &str) {
            self.0.lock().unwrap().remove(name);
        }
    }

    fn dest(id: &str, own_token: bool) -> AgentDestination {
        AgentDestination {
            id: id.into(),
            name: String::new(),
            remote: false,
            visual_bytes: false,
            audio_bytes: false,
            carried_over: false,
            own_token,
        }
    }

    #[test]
    fn a_token_is_its_destinations_and_is_cleared_with_it() {
        let vault = Vault::default();
        let mut tokens = DestinationTokens::new(Box::new(vault.clone()), true);
        tokens.sync(&[dest("d1", false), dest("d2", false)]);
        let one = tokens.replace("d1");
        let two = tokens.replace("d2");
        assert!(one.starts_with("lode-dst-") && one.len() == 9 + 64, "{one}");
        assert_ne!(one, two);
        assert_eq!(tokens.identify(one.as_bytes()).as_deref(), Some("d1"));
        assert_eq!(tokens.identify(two.as_bytes()).as_deref(), Some("d2"));
        assert_eq!(tokens.identify(b"lode-dst-nope"), None);
        assert_eq!(
            tokens.identify(&one.as_bytes()[..40]),
            None,
            "a prefix is not it"
        );
        assert_eq!(tokens.identify(b""), None);
        assert_eq!(tokens.all().len(), 2);

        // d2 removed from the list: forgotten and gone from the store at once.
        tokens.sync(&[dest("d1", true)]);
        assert_eq!(tokens.identify(two.as_bytes()), None);
        assert!(
            vault.load("d2").is_none(),
            "the removed destination's entry"
        );
        assert_eq!(vault.load("d1").as_deref(), Some(one.as_str()));

        // d1's flag cleared (revoked): forgotten and cleared too.
        tokens.sync(&[dest("d1", false)]);
        assert!(!tokens.has("d1"));
        assert!(vault.load("d1").is_none());
        assert!(tokens.all().is_empty());
    }

    #[test]
    fn a_stored_token_is_loaded_only_for_a_destination_flagged_as_having_one() {
        let vault = Vault::default();
        vault.store("d1", &mint());
        let stale = mint();
        // An entry left behind by a removed destination whose id is in use again.
        vault.store("d2", &stale);
        let mut tokens = DestinationTokens::new(Box::new(vault.clone()), true);
        tokens.sync(&[dest("d1", true), dest("d2", false)]);
        assert!(tokens.has("d1"), "kept across a restart");
        assert!(!tokens.has("d2"));
        assert_eq!(tokens.identify(stale.as_bytes()), None);
        assert!(vault.load("d2").is_none(), "the stale entry is cleared");
        // A stored value the server would refuse is not a token.
        vault.store("d3", "short");
        tokens.sync(&[dest("d1", true), dest("d3", true)]);
        assert!(!tokens.has("d3"));
    }

    #[test]
    fn the_same_secret_is_compared_in_full() {
        assert!(same_secret(b"abc", b"abc"));
        assert!(!same_secret(b"abc", b"abd"));
        assert!(!same_secret(b"abc", b"abcd"));
        assert!(!same_secret(b"abcd", b"abc"));
        assert!(!same_secret(b"", b"a"));
        assert!(same_secret(b"", b""));
    }

    /// The real credential store, under a service of this test's own (never the app's
    /// `Lodestash`), removed again: the entry's target name is the one the uninstaller enumerates
    /// — `mcp_destination_token.<id>.<service>`.
    #[cfg(windows)]
    #[test]
    fn the_os_entry_is_named_as_the_uninstaller_finds_it() {
        use crate::secrets::{OsVault, DESTINATION_TOKEN_PREFIX};
        let service = format!("LodestashTest-r14-{}", std::process::id());
        let vault = OsVault::under(&service);
        let token = mint();
        assert!(vault.store("d7", &token), "the credential store took it");
        let target = format!("{DESTINATION_TOKEN_PREFIX}d7.{service}");
        let by_target = keyring::Entry::new_with_target(&target, &service, "ignored")
            .and_then(|e| e.get_password());
        vault.clear("d7");
        assert_eq!(by_target.ok().as_deref(), Some(token.as_str()), "{target}");
        assert!(vault.load("d7").is_none(), "cleared");
    }
}

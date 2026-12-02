//! Writing the `engine.json` handshake file (ENGINE-API §1): how a plugin finds the port and
//! token.
//!
//! What the file holds and where it is are `lodestash-protocol`'s ([`Handshake`],
//! [`handshake_file`]) — one statement of each for this writer and for `lodestash-mcp`, which
//! reads it. This module is the writer's half: this process's handshake, published and taken
//! away again.

use std::io;
use std::path::PathBuf;

use lodestash_protocol::{handshake_file, Handshake};

/// The handshake this process publishes for `port`: its own pid and binary, API `v1`. The
/// catalog is the caller's to name.
pub(crate) fn for_this_process(port: u16, token: impl Into<String>) -> Handshake {
    Handshake {
        version: 1,
        port,
        token: token.into(),
        pid: std::process::id(),
        api_version: "v1".into(),
        catalog_id: None,
        exe: std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().into_owned()),
    }
}

/// Write the handshake file ([`handshake_file`]), replacing any previous session's. Returns the
/// path written.
pub fn write_handshake(h: &Handshake) -> io::Result<PathBuf> {
    let path = handshake_file()
        .ok_or_else(|| io::Error::other("no platform data directory for the handshake file"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_handshake_to(h, &path)?;
    Ok(path)
}

pub(crate) fn write_handshake_to(h: &Handshake, path: &std::path::Path) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(h).map_err(io::Error::other)?;
    std::fs::write(path, json)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Remove this process's handshake file on clean shutdown (ENGINE-API §1), so no client is left
/// with a dead app's port and token. The app calls it as it exits.
///
/// Only a file that still names **this** process is removed: one that names another pid was
/// written by an app started since, and is that app's. A missing file is success. A crash runs
/// nothing, which is why a client also checks that `pid` is alive before it trusts the file.
pub fn remove_handshake() {
    if let Some(path) = handshake_file() {
        remove_handshake_at(&path);
    }
}

pub(crate) fn remove_handshake_at(path: &std::path::Path) {
    let ours = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Handshake>(&bytes).ok())
        .is_some_and(|h| h.pid == std::process::id());
    if ours {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshake_round_trips_through_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("engine.json");
        let h = for_this_process(51731, "b3f1");
        write_handshake_to(&h, &path).unwrap();

        let read: Handshake = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(read, h);
        assert_eq!(read.version, 1);
        assert_eq!(read.api_version, "v1");
        assert_eq!(read.pid, std::process::id());
    }

    /// A clean exit takes the handshake with it, so no client is left reading a dead app's port
    /// and token — but only this process's own file. One that names another pid belongs to an
    /// app started since, and is that app's to remove.
    #[test]
    fn a_clean_exit_removes_only_this_processs_own_handshake() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("engine.json");

        write_handshake_to(&for_this_process(51731, "ours"), &path).unwrap();
        remove_handshake_at(&path);
        assert!(!path.exists(), "our own handshake outlived a clean exit");

        let mut theirs = for_this_process(51732, "theirs");
        theirs.pid = std::process::id() + 1;
        write_handshake_to(&theirs, &path).unwrap();
        remove_handshake_at(&path);
        let left: Handshake = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(left, theirs, "another app's handshake was removed");

        // Nothing to remove, and a file that is not a handshake: both left as they are.
        std::fs::remove_file(&path).unwrap();
        remove_handshake_at(&path);
        std::fs::write(&path, b"not json").unwrap();
        remove_handshake_at(&path);
        assert_eq!(std::fs::read(&path).unwrap(), b"not json");
    }
}

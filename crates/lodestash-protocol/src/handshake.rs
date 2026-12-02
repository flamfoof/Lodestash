//! The `engine.json` handshake (ENGINE-API §1): how a client finds the app's port and token.
//!
//! Two things, each stated once for both ends: what the file holds ([`Handshake`]) and where it
//! is ([`handshake_file`]). The app (`lodestash-api`) writes it there and the MCP server
//! (`lodestash-mcp`) reads it there; a second copy of either rule would be a way for the two to
//! stop finding each other. Reading, writing and removing the file stay with them: this crate
//! names the path and never opens it.

use std::ffi::OsString;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Handshake {
    pub version: u32,
    pub port: u16,
    pub token: String,
    pub pid: u32,
    pub api_version: String,
    /// The catalog the app serving this port has open (M31). A headless server forwards only to an
    /// app with *its* catalog — otherwise a write lands in a different library than the one the
    /// agent just read. Absent from a file written before v1 plan S11, and then treated as a
    /// different catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    /// The binary serving this port (v2 spec §6): `lodestash-mcp` launches it again when the app
    /// is gone. Absent from a file written before v2 plan Task 3.5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
}

/// The handshake file to use instead of the platform one — a spawned-process test, the web gate,
/// and an app `lodestash-mcp` launched (it hands its own file over in this variable).
pub const HANDSHAKE_ENV: &str = "LODESTASH_ENGINE_JSON";

/// `%LOCALAPPDATA%\Lodestash\engine.json` / `~/Library/Application Support/Lodestash/engine.json`
/// / `~/.local/share/lodestash/engine.json` — `dirs` resolves all three roots. `None` when the
/// platform names no data directory.
pub fn platform_handshake_path() -> Option<PathBuf> {
    let dir = if cfg!(target_os = "macos") {
        dirs::data_dir()?
    } else {
        dirs::data_local_dir()?
    };
    let app = if cfg!(target_os = "linux") {
        "lodestash"
    } else {
        "Lodestash"
    };
    Some(dir.join(app).join("engine.json"))
}

/// The handshake file this process uses: the one `LODESTASH_ENGINE_JSON` names when it is set,
/// otherwise [`platform_handshake_path`].
pub fn handshake_file() -> Option<PathBuf> {
    handshake_file_from(std::env::var_os(HANDSHAKE_ENV))
}

/// [`handshake_file`] for a given value of the variable. Set but empty is not an override.
fn handshake_file_from(named: Option<OsString>) -> Option<PathBuf> {
    match named {
        Some(path) if !path.is_empty() => Some(PathBuf::from(path)),
        _ => platform_handshake_path(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `engine.json` under `Lodestash` (`lodestash` on Linux) in the platform data directory.
    #[test]
    fn the_platform_handshake_is_engine_json_in_the_apps_data_folder() {
        let p = platform_handshake_path().expect("a data directory");
        assert!(p.is_absolute(), "{}", p.display());
        assert!(p.ends_with("engine.json"), "{}", p.display());
        let folder = p.parent().unwrap().file_name().unwrap().to_string_lossy();
        assert!(folder.eq_ignore_ascii_case("lodestash"), "{}", p.display());
        assert_eq!(folder == "lodestash", cfg!(target_os = "linux"));
    }

    /// The variable wins when it names a file; unset or empty, the platform file is the one.
    /// (Checked on the value, not the process environment, which tests share.)
    #[test]
    fn the_variable_names_another_file_unless_it_is_empty() {
        let named = handshake_file_from(Some(OsString::from("t/engine.json")));
        assert_eq!(named, Some(PathBuf::from("t/engine.json")));
        assert_eq!(handshake_file_from(None), platform_handshake_path());
        assert_eq!(
            handshake_file_from(Some(OsString::new())),
            platform_handshake_path()
        );
    }
}

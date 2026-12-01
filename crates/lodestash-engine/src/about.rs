//! What the shell that started this engine knows about the app and nothing else does — the build
//! it is, where its log file went, the folder it was installed to — for Settings' ABOUT card
//! (UI-SPEC §11.8; release review M9). The operations are `ops/system.rs`' `app_info` and
//! `open_app_place`.

use std::path::PathBuf;
use std::sync::RwLock;

/// `THIRD-PARTY-NOTICES.txt`: installed beside the app's binary (`scripts/notices.mjs`; the
/// desktop README, "Install and uninstall").
pub const NOTICES_FILE: &str = "THIRD-PARTY-NOTICES.txt";

/// The licence Lodestash is released under — `Cargo.toml`'s, which `LICENSE` carries (ADR-0039).
pub const LICENSE: &str = env!("CARGO_PKG_LICENSE");

/// The project's repository — `Cargo.toml`'s; the release channel is its GitHub Releases
/// (ADR-0039).
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The user guide, as the repository's `main` shows it.
pub fn user_guide_url() -> String {
    format!("{REPOSITORY}/blob/main/docs/USER-GUIDE.md")
}

/// The release page: every release, its notes and its installer. Opened only when the person asks;
/// nothing checks it in the background (ADR-0039 point 4).
pub fn release_notes_url() -> String {
    format!("{REPOSITORY}/releases")
}

/// The shell's account of itself ([`crate::Engine::set_app_shell`]). An engine no shell started
/// (a test) knows none of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppShell {
    /// The commit the shell was built from (git's short hash).
    pub build: Option<String>,
    /// Where this process writes its log file; `None` when it keeps none.
    pub logs_dir: Option<PathBuf>,
    /// The folder the app's binary is in — where an installed release keeps its notices.
    pub install_dir: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub(crate) struct AboutState(RwLock<AppShell>);

impl AboutState {
    pub(crate) fn set(&self, shell: AppShell) {
        *self.0.write().unwrap_or_else(|p| p.into_inner()) = shell;
    }

    pub(crate) fn get(&self) -> AppShell {
        self.0.read().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_links_are_the_repositorys_own_pages() {
        assert_eq!(LICENSE, "MIT");
        assert!(
            REPOSITORY.starts_with("https://github.com/"),
            "{REPOSITORY}"
        );
        assert_eq!(
            user_guide_url(),
            format!("{REPOSITORY}/blob/main/docs/USER-GUIDE.md")
        );
        assert_eq!(release_notes_url(), format!("{REPOSITORY}/releases"));
        // Both pass the check `open_external` makes before the shell is called.
        for url in [user_guide_url(), release_notes_url()] {
            assert_eq!(crate::ops::external_url(&url).as_deref(), Ok(url.as_str()));
        }
    }
}

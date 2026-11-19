//! The desktop's own actions for the UI's operations (v2 spec §6 "System operations"):
//! `reveal_asset`, `open_asset` and `pick_folder` run here, in-process — the engine has no window
//! and no UI dependency, so the shell attaches them ([`attach`]).
//!
//! Reveal and open hand the path to the platform's file manager / default-application launcher as
//! one argument (no shell parses it); the folder dialog is `rfd`'s native one. The paths come from
//! the catalog by asset id — never from the request.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use lodestash_engine::ops::Desktop;
use lodestash_engine::Engine;

struct System;

fn run(cmd: &mut Command) -> Result<(), String> {
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

impl Desktop for System {
    fn reveal(&self, path: &Path) -> Result<(), String> {
        if cfg!(windows) {
            let mut arg = std::ffi::OsString::from("/select,");
            arg.push(path);
            run(Command::new("explorer").arg(arg))
        } else if cfg!(target_os = "macos") {
            run(Command::new("open").arg("-R").arg(path))
        } else {
            run(Command::new("xdg-open").arg(path.parent().unwrap_or(path)))
        }
    }

    fn open(&self, path: &Path) -> Result<(), String> {
        if cfg!(windows) {
            run(Command::new("explorer").arg(path))
        } else if cfg!(target_os = "macos") {
            run(Command::new("open").arg(path))
        } else {
            run(Command::new("xdg-open").arg(path))
        }
    }

    fn pick_folder(&self, title: &str) -> Result<Option<PathBuf>, String> {
        Ok(rfd::FileDialog::new().set_title(title).pick_folder())
    }
}

/// Give `engine` this desktop's actions.
pub fn attach(engine: &Engine) {
    engine.set_desktop(Arc::new(System));
}

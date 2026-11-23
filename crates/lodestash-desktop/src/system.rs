//! The desktop's own actions for the UI's operations (v2 spec §6 "System operations"):
//! `reveal_asset`, `open_asset`, `pick_folder` and `open_external` run here, in-process — the
//! engine has no window and no UI dependency, so the shell attaches them ([`attach`]).
//!
//! The paths come from the catalog by asset id — never from the request. Reveal and open hand a
//! path to the platform's file manager / default-application launcher; no shell parses it:
//!
//! - **Windows.** `explorer` splits its command line on commas, so a path passed the way
//!   `Command::arg` quotes it (only when it has spaces) would let a file named `a,b.png` make it act
//!   on `a` — or on whatever the text after a comma names. Explorer reads a double-quoted path as
//!   one path, commas and all, so the argument is written verbatim ([`explorer_arg`]) as
//!   `/select,"<path>"` or `"<path>"`. A Windows path cannot contain `"`, so the quotes cannot be
//!   broken out of; a path that has one anyway is refused.
//! - **macOS / Linux.** `open` / `xdg-open` take the path as one argv entry.
//!
//! A link (`open_external`) arrives already checked by the engine
//! (`lodestash_engine::ops::external_url`): `http`/`https`, a host, no credentials, and no
//! whitespace, quote or backslash. It is checked again here before it reaches a launcher, and is
//! always one argv entry — never a command line a shell reads.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use lodestash_engine::ops::Desktop;
use lodestash_engine::Engine;

struct System {
    /// The window the dialogs belong to; `None` for `--serve` / `--background`.
    window: Option<tauri::WebviewWindow>,
}

fn run(cmd: &mut Command) -> Result<(), String> {
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// `explorer`'s argument for `path`, written verbatim: `/select,"<path>"` to reveal it, `"<path>"`
/// to open it. `None` for a path that carries a `"` (no Windows path can) — it could close the
/// quotes and give explorer a second argument.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn explorer_arg(path: &Path, reveal: bool) -> Option<String> {
    let text = path.to_str()?;
    if text.contains('"') || text.is_empty() {
        return None;
    }
    Some(if reveal {
        format!("/select,\"{text}\"")
    } else {
        format!("\"{text}\"")
    })
}

#[cfg(windows)]
fn explorer(path: &Path, reveal: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let arg = explorer_arg(path, reveal)
        .ok_or_else(|| format!("{} cannot be handed to Explorer", path.display()))?;
    run(Command::new("explorer").raw_arg(arg))
}

#[cfg(not(windows))]
fn explorer(_: &Path, _: bool) -> Result<(), String> {
    Err("Explorer exists only on Windows".into())
}

impl Desktop for System {
    fn reveal(&self, path: &Path) -> Result<(), String> {
        if cfg!(windows) {
            explorer(path, true)
        } else if cfg!(target_os = "macos") {
            run(Command::new("open").arg("-R").arg(path))
        } else {
            run(Command::new("xdg-open").arg(path.parent().unwrap_or(path)))
        }
    }

    fn open(&self, path: &Path) -> Result<(), String> {
        if cfg!(windows) {
            explorer(path, false)
        } else if cfg!(target_os = "macos") {
            run(Command::new("open").arg(path))
        } else {
            run(Command::new("xdg-open").arg(path))
        }
    }

    fn pick_folder(&self, title: &str) -> Result<Option<PathBuf>, String> {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        // Owned by the window, so it opens over it and cannot be lost behind it.
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window);
        }
        Ok(dialog.pick_folder())
    }

    fn pick_file(&self, title: &str, extensions: &[String]) -> Result<Option<PathBuf>, String> {
        let mut dialog = rfd::FileDialog::new().set_title(title);
        if !extensions.is_empty() {
            dialog = dialog.add_filter("Files", extensions);
        }
        if let Some(window) = &self.window {
            dialog = dialog.set_parent(window);
        }
        Ok(dialog.pick_file())
    }

    fn open_url(&self, url: &str) -> Result<(), String> {
        let url = lodestash_engine::ops::external_url(url).map_err(|e| e.message)?;
        if cfg!(windows) {
            // The URL protocol handler, called directly: no shell, and (unlike `explorer`) no
            // splitting on commas. The URL has no space or quote, so it is passed as it is.
            run(Command::new("rundll32")
                .arg("url.dll,FileProtocolHandler")
                .arg(&url))
        } else if cfg!(target_os = "macos") {
            run(Command::new("open").arg(&url))
        } else {
            run(Command::new("xdg-open").arg(&url))
        }
    }
}

/// Give `engine` this desktop's actions; `window` is the dialogs' parent, and what is dragged
/// onto it is handed to the engine ([`hand_drops_to`]).
pub fn attach(engine: &Engine, window: Option<tauri::WebviewWindow>) {
    if let Some(window) = &window {
        hand_drops_to(engine, window);
    }
    engine.set_desktop(Arc::new(System { window }));
}

/// Drag-in (UI-SPEC §0.6): the window's own drag-and-drop events, handed to the engine — the
/// only way a dropped file's **path** reaches it. The page cannot do this: the window has no IPC
/// (ADR-0021), and a DOM drop gives a page a `File` with no path. The engine keeps the paths and
/// tells the UI session on its change feed; nothing is added until the person answers
/// (`answer_drop`), and nothing dropped is ever opened, moved or written to here.
fn hand_drops_to(engine: &Engine, window: &tauri::WebviewWindow) {
    let engine = engine.clone();
    window.on_window_event(move |event| {
        let tauri::WindowEvent::DragDrop(drag) = event else {
            return;
        };
        match drag {
            tauri::DragDropEvent::Enter { paths, .. } => engine.drag_over(!paths.is_empty()),
            tauri::DragDropEvent::Drop { paths, .. } => engine.take_drop(paths.clone()),
            tauri::DragDropEvent::Leave => engine.drag_over(false),
            // `Over` moves the pointer; nothing to say about it.
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A comma in a name stays inside the one quoted path — explorer would otherwise split there
    /// and act on another path.
    #[test]
    fn explorers_argument_is_one_quoted_path_whatever_the_name() {
        let p = Path::new(r"C:\Lib\rock, mossy\a,b c.png");
        assert_eq!(
            explorer_arg(p, true).as_deref(),
            Some(r#"/select,"C:\Lib\rock, mossy\a,b c.png""#)
        );
        assert_eq!(
            explorer_arg(p, false).as_deref(),
            Some(r#""C:\Lib\rock, mossy\a,b c.png""#)
        );
        assert_eq!(
            explorer_arg(Path::new(r#"C:\x" /select,"C:\y"#), true),
            None,
            "a quote could end the path"
        );
        assert_eq!(explorer_arg(Path::new(""), false), None);
    }
}

//! Which ONNX Runtime `ort` loads into this process, and when it may load one.
//!
//! `ort` is built with `load-dynamic`. The first time anything asks it for the runtime it reads
//! `ORT_DYLIB_PATH` **once** and keeps the answer for the life of the process; the library it
//! then opens is kept too. With the variable unset it tries `onnxruntime.dll` beside the
//! executable, then the bare name, which Windows resolves on its own search path — and on
//! Windows 11 that finds the OS's own `System32\onnxruntime.dll` (1.17 on the machine this was
//! written on), which `ort` refuses as too old and keeps all the same. A runtime the app installed
//! a minute later was never loaded until a restart (release-readiness review, M10).
//!
//! So `ort` is not asked until a runtime has been **chosen**: named by `ORT_DYLIB_PATH`, beside the
//! executable, or [`bind`]ed — which the app does as soon as it has installed one. Every loader
//! here asks [`ready`] first.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The runtime's file name, as `ort` looks for it.
#[cfg(target_os = "windows")]
pub const DLL_NAME: &str = "onnxruntime.dll";
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub const DLL_NAME: &str = "libonnxruntime.dylib";
#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios")))]
pub const DLL_NAME: &str = "libonnxruntime.so";

/// What a loader is told when no runtime has been chosen.
pub const NO_RUNTIME: &str =
    "no ONNX Runtime installed — install it in Settings, or point ORT_DYLIB_PATH at one";

/// The runtime this process gave `ort` through [`bind`], if any.
static BOUND: Mutex<Option<PathBuf>> = Mutex::new(None);

/// What [`bind`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    /// `ort` will load this runtime: nothing had asked it for one yet.
    Bound,
    /// This runtime was already bound.
    AlreadyBound,
    /// `ORT_DYLIB_PATH`, or a runtime beside the executable, is what `ort` loads in this process.
    /// It was left alone.
    ChosenElsewhere,
    /// Another runtime was bound earlier in this process; `ort` keeps the first, so this one is
    /// used from the next start.
    RestartNeeded(PathBuf),
}

/// Make `dll` the runtime `ort` loads in this process, if nothing has chosen one yet.
///
/// Sound at any time and from any thread: it sets no environment variable, only `ort`'s own
/// once-only path, and it does that only while no loader has been let through [`ready`] — so
/// `ort` has not read its path yet.
pub fn bind(dll: &Path) -> Binding {
    let mut bound = BOUND.lock().unwrap_or_else(|p| p.into_inner());
    let decision = decide(env_override(), beside_exe(), bound.as_deref(), dll);
    if decision == Binding::Bound {
        // Only the path is set; the environment builder is dropped uncommitted, and the first
        // session builds `ort`'s default environment as it always has.
        let _ = ort::init_from(dll.to_string_lossy());
        *bound = Some(dll.to_path_buf());
    }
    decision
}

/// The runtime [`bind`] gave `ort`, if any.
pub fn bound() -> Option<PathBuf> {
    BOUND.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

/// May `ort` be asked for the runtime now? `Err` ([`NO_RUNTIME`]) when nothing has chosen one —
/// asking then would bind `ort` to whatever the OS search path finds, for good.
pub fn ready() -> Result<(), String> {
    let bound = BOUND.lock().unwrap_or_else(|p| p.into_inner()).is_some();
    if bound || env_override() || beside_exe() {
        Ok(())
    } else {
        Err(NO_RUNTIME.into())
    }
}

/// [`bind`]'s decision, apart from the process's state. `ort`'s order: a path it was given, then
/// `ORT_DYLIB_PATH`, then beside the executable.
fn decide(env: bool, beside_exe: bool, bound: Option<&Path>, dll: &Path) -> Binding {
    match bound {
        Some(p) if p == dll => Binding::AlreadyBound,
        Some(p) => Binding::RestartNeeded(p.to_path_buf()),
        None if env || beside_exe => Binding::ChosenElsewhere,
        None => Binding::Bound,
    }
}

/// `ORT_DYLIB_PATH`, read as `ort` reads it: set, Unicode and not empty.
fn env_override() -> bool {
    std::env::var("ORT_DYLIB_PATH").is_ok_and(|s| !s.is_empty())
}

/// A runtime beside the executable, which `ort` prefers to the search path.
fn beside_exe() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(DLL_NAME)))
        .is_some_and(|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_runtime_bound_is_the_one_kept() {
        let a = Path::new("C:/data/Lodestash/runtime/onnxruntime.dll");
        let b = Path::new("D:/elsewhere/onnxruntime.dll");
        assert_eq!(decide(false, false, None, a), Binding::Bound);
        assert_eq!(decide(false, false, Some(a), a), Binding::AlreadyBound);
        assert_eq!(
            decide(false, false, Some(a), b),
            Binding::RestartNeeded(a.to_path_buf())
        );
    }

    /// `ORT_DYLIB_PATH` and a runtime beside the app are `ort`'s own choice: an install is not
    /// bound over them.
    #[test]
    fn an_override_or_a_runtime_beside_the_app_is_left_alone() {
        let a = Path::new("C:/data/Lodestash/runtime/onnxruntime.dll");
        assert_eq!(decide(true, false, None, a), Binding::ChosenElsewhere);
        assert_eq!(decide(false, true, None, a), Binding::ChosenElsewhere);
        // Once bound, the binding wins — `ort` already holds that path.
        assert_eq!(decide(true, true, Some(a), a), Binding::AlreadyBound);
    }
}

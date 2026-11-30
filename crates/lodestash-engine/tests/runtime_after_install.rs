//! R4 (release-readiness review, M10): an ONNX Runtime installed while the app runs is the one
//! `ort` loads, without a restart.
//!
//! A process of its own: `ort` takes its runtime's path once per process, so this binding must not
//! leak into other tests. Nothing is downloaded and nothing real is loaded — the "runtime" is a
//! stand-in file in a temp folder, and no session is built on it.

use lodestash_ai::runtime::{self, DLL_NAME};
use lodestash_engine::models;

#[test]
fn a_runtime_installed_while_the_app_runs_is_used_without_a_restart() {
    // The person's own start-up chose nothing: no override, no runtime beside the app. (One test
    // in this binary, run before any thread of its own, so the environment is still ours.)
    std::env::remove_var("ORT_DYLIB_PATH");
    let profile = tempfile::tempdir().expect("temp profile");
    let runtime_dir = profile.path().join("Lodestash").join("runtime");
    std::fs::create_dir_all(&runtime_dir).expect("runtime dir");

    // Before the install, `ort` may not be asked: it would bind to whatever the OS search path
    // finds (System32's own, older onnxruntime.dll on Windows 11) and keep it for good.
    assert_eq!(runtime::ready(), Err(runtime::NO_RUNTIME.to_string()));
    let before = models::installs();

    // The verified install has put the DLL in place (`install_runtime`, unit-tested with the
    // stand-in package in `models/tests.rs`); then the download job calls this.
    std::fs::write(runtime_dir.join(DLL_NAME), b"stand-in, never loaded").expect("dll");
    models::use_runtime_in(&runtime_dir).expect("the runtime is taken into use");

    assert_eq!(
        runtime::ready(),
        Ok(()),
        "AI can start now, in this process"
    );
    assert_eq!(runtime::bound(), Some(runtime_dir.join(DLL_NAME)));
    assert!(
        models::installs() > before,
        "the embedders' holders are told to try again"
    );

    // Installing it again (the download run twice) is the same runtime: fine.
    models::use_runtime_in(&runtime_dir).expect("the same runtime again");

    // A different runtime cannot replace the bound one in this process — and says so.
    let elsewhere = profile.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).expect("elsewhere");
    let refused = models::use_runtime_in(&elsewhere).expect_err("ort keeps its first runtime");
    assert!(refused.contains("restart Lodestash"), "{refused}");
    assert_eq!(runtime::bound(), Some(runtime_dir.join(DLL_NAME)));
}

fn main() {
    tauri_build::build();
    build_id();

    // Give **test** binaries the Common-Controls v6 manifest the app binary already gets.
    //
    // Tauri's window layer (tao/muda/rfd) imports comctl32 v6-only entry points —
    // `SetWindowSubclass`, `RemoveWindowSubclass`, `DefSubclassProc`, `TaskDialogIndirect`. The app
    // exe carries a manifest declaring that assembly, so the loader binds comctl32 v6. A `cargo
    // test` binary carries no manifest, binds the v5 comctl32 in system32, finds none of those
    // exports, and dies with STATUS_ENTRYPOINT_NOT_FOUND (0xc0000139) **before the first test
    // runs** — the whole binary, not just the test that reached the symbol.
    //
    // That is why this crate's most concurrent code (the writer thread and its extract queue) had
    // no unit tests: any test that kept those symbols reachable made the binary unloadable, which
    // reads as a broken test rather than a missing manifest.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' \
             name='Microsoft.Windows.Common-Controls' version='6.0.0.0' \
             processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}

/// `LODESTASH_BUILD` for Settings' ABOUT card (`boot::BUILD`): the environment's, when a release
/// pipeline sets one; otherwise git's short hash of `HEAD`; otherwise none (a source tarball, no
/// git) — the card then shows the version alone. Rebuilt when `HEAD` moves: the files git
/// changes for a checkout or a commit are watched, in this worktree and the shared repository.
fn build_id() {
    println!("cargo:rerun-if-env-changed=LODESTASH_BUILD");
    if let Some(id) = std::env::var("LODESTASH_BUILD")
        .ok()
        .filter(|v| !v.is_empty())
    {
        println!("cargo:rustc-env=LODESTASH_BUILD={id}");
        return;
    }
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let Some(hash) = git(&["rev-parse", "--short=7", "HEAD"]) else {
        return;
    };
    println!("cargo:rustc-env=LODESTASH_BUILD={hash}");
    // Only files that exist: cargo reruns a script on every build for a watched path that is not
    // there.
    let watch = |path: String| {
        if std::path::Path::new(&path).exists() {
            println!("cargo:rerun-if-changed={path}");
        }
    };
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        watch(format!("{dir}/HEAD"));
    }
    if let Some(common) = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"]) {
        if let Some(head) = git(&["symbolic-ref", "-q", "HEAD"]) {
            watch(format!("{common}/{head}"));
        }
        watch(format!("{common}/packed-refs"));
    }
}

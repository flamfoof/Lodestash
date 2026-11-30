# R1 — installer and identity: `bun run release` makes an installable, uninstallable Lodestash 1.0.0

> 2026-11-30 · board card **R1** (Release lane), from `main` at `13f8aef`. The
> [release-readiness review](../../reviews/2026-11-30-release-readiness.md)'s Batch 1: M2 (the
> installer), M3 (one version and the bundle's metadata), M4 (`LICENSE` and third-party notices),
> M5 (uninstall and what it leaves), S3 (the icon set) and S1's wiring (an optional sign command).
> Scope is [ADR-0039](../../decisions/ADR-0039-release-1-0-scope.md): Windows x64, MIT, 1.0.0,
> GitHub Releases, unsigned until a certificate exists. The owner was away and said to take the
> recommended option on any question: each choice is recorded below (*Choices*).

**Governing docs:** TECH-STACK §5 ("Packaging", "Versioning") and §6 (licensing); the desktop
README ("Running it", "Install and uninstall", "Icons"); HANDOFF §3. The as-built description
lives there, not here; this file records what was decided and why.

## As built

- **M2 — the installer.** `bun run release` (`scripts/release.mjs`) on Windows: version and tool
  checks → `web/` → `cargo about` and the notices → `cargo build --release -p lodestash-mcp`,
  staged as `crates/lodestash-desktop/release-stage/lodestash-mcp-<triple>.exe` → `tauri build`
  (`@tauri-apps/cli` 2.12.5, pinned in the root `package.json`, run from `node_modules`) with a
  release overlay of the config (`release-stage/tauri.release.conf.json`: `externalBin`, the two
  text files as `resources`, the sign command) → a portable zip by Windows' `tar.exe`.
  `tauri.conf.json`: `mainBinaryName: "lodestash-desktop"`, `targets: ["nsis"]`,
  `installMode: currentUser`, `installerHooks: nsis/hooks.nsh`, `licenseFile: ../../LICENSE`.
  Off Windows the script still builds the UI and both binaries (enough for `dev:release`), and
  `dev:release` now runs the binary the release built instead of `cargo run --release`, which
  would have compiled it again without the bundler's configuration.
- **M3 — one version.** `[workspace.package] version = "1.0.0"`; `tauri.conf.json` names none
  (Tauri reads Cargo's); `web/package.json` 1.0.0, and `release.mjs` refuses to build when it
  disagrees or when `tauri.conf.json` names any version (`versionProblems`). Bundle metadata:
  publisher, copyright, category, short and long description, homepage.
- **M4 — licences.** `LICENSE` (MIT, copyright 2026 flamfoof). `scripts/notices.mjs` writes
  `THIRD-PARTY-NOTICES.txt` (~0.45 MB): 439 third-party crates from `cargo about` 0.9.3 over the
  workspace for x86_64-pc-windows-msvc (allow-list `scripts/notices/about.toml`, `--fail`), Svelte
  and Vite's preload helper from `web/node_modules`, the three fonts' OFL texts, and
  `scripts/notices/downloads.txt` (ONNX Runtime 1.22.1, SigLIP 2, CLAP, with the revisions
  `models.rs` pins — a test holds them equal). Both files are installed beside the exe.
- **M5 — uninstall.** `crates/lodestash-desktop/nsis/hooks.nsh`: when Tauri's "Delete the
  application data" box is ticked (it starts unticked) and the uninstall is not an update's, it
  removes `%APPDATA%\Lodestash` and `%LOCALAPPDATA%\Lodestash` and deletes the two Credential
  Manager entries (`api_key.Lodestash`, `mcp_http_token.Lodestash`) with `CredDeleteW`. Install
  and uninstall also check that `lodestash-mcp.exe` is not running, with the template's own
  `CheckIfAppIsRunning`. Proven statically by `scripts/nsis-hooks.test.mjs`.
- **S3 — icons.** No master existed (the scaffold had a 4.9 KB placeholder; `docs/design/icons/logo.svg`
  is a 24 px stroke glyph). `icons/app-icon.svg` is a 1024 px drawing of the app's own lodestone
  (`web/src/ui/Wordmark.svelte`: the turned square, gold edge, tinted ground, bright core, glow) in
  the prototype's gold; `tauri icon` generated the set (ICO 16–256 in six sizes, PNGs, ICNS).
- **S1 — the wiring.** `LODESTASH_SIGN_COMMAND` → `bundle.windows.signCommand` in the overlay;
  unset, the build prints `UNSIGNED` and the committed config signs nothing.

## Choices (the owner away: the recommended option, each recorded)

1. **Tauri's bundler, NSIS only, per user** — the review's M2. No WiX (it needs admin rights and
   an MSI's upgrade codes), no cargo-dist. Tradeoff: the install folder is Tauri's default,
   `%LOCALAPPDATA%\Lodestash`, the same folder as the engine's cache; the bundler has no setting
   for it and a custom NSIS template would have to be maintained against every CLI bump. The
   uninstaller deletes its own files by name, so the cache is never touched unless asked.
2. **The portable zip is built** (cheap: one `tar.exe` call). It has no uninstaller and needs
   WebView2 already present; the desktop README says so.
3. **Staged files go in a release-time overlay**, not the committed `tauri.conf.json`:
   `tauri-build` checks every `externalBin` and resource on every compile, so committing them
   would break `cargo build`, `cargo test` and clippy on every fresh checkout and in CI.
4. **`@tauri-apps/cli` 2.12.5**: the newest release at least two weeks old (2.12.6 was 12 days old,
   2.13.0 two days). It builds the tauri 2.11.5 crate the lockfile has.
5. **cargo-about, JSON out, text assembled in Node** rather than a Handlebars template: one file,
   tested pure functions, and the same script appends the non-Rust parts. Plain text, so the About
   card (R3) can open it with the system's text viewer.
6. **The allow-list** is the review's (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, MPL-2.0) plus
   what the tree actually holds and is permissive: CC0-1.0 (notify), CDLA-Permissive-2.0
   (webpki-roots' certificate data), BSL-1.0 and Apache-2.0 WITH LLVM-exception (none in use yet,
   both permissive). The `ring` and `rustls` workarounds are cargo-about's own clarifications.
7. **Credentials are deleted with `CredDeleteW` through NSIS's System plugin**, not `cmdkey`: no
   console window, no output parsing, and the type (generic) is explicit. Their names are
   `keyring` 3's Windows target, `<user>.<service>`.
8. **The checkbox is Tauri's**, with its stock label "Delete the application data", rather than
   a custom language file (which would replace every installer string to change one).
9. **`lodestash-mcp` gets the template's running-app check** on install and uninstall, so an
   update never fails half-way on a file an MCP host holds open.
10. **CLAP's licence** (Apache-2.0, as `laion/clap-htsat-unfused` declares) was added to
    AI-MODELS-BY-GPU's audio line, so the notice's claim has a home.

## Not done

- **Install, launch and uninstall were not run** (hard rule: they write to the owner's profile).
  The clean-VM run is R7's. Checked instead: the generated `installer.nsi`, the installer's
  listing (`7z l`), the hook test, and the exe's version resource.
- **Signing with a real certificate** — none exists (ADR-0039). The wiring was run with a no-op
  sign command that records what Tauri asks it to sign: the staged `lodestash-mcp`, then
  `lodestash-desktop.exe` in place, the five NSIS plugin DLLs, the uninstaller and the installer.
  That run found the portable zip taking cargo's unsigned `lodestash-mcp.exe`; it now takes the
  staged, signed copy (`portableFiles`).
- **`lodestash-mcp.exe` carries no version resource** (only Tauri's main binary gets one). Not
  needed to run; a `winresource` build step would add it.
- **The NSIS installer itself and its plugins** (NSIS: zlib licence, nsis_tauri_utils: MIT/Apache)
  are not in the notices: they are the installer, not the installed app.
- **CI does not build the installer**; `bun run scripts:test` runs the new tests, and the one
  that reads the pinned CLI's template skips where the root `bun install` has not run.
- **The About card** (R3) reads the notices' path; how it finds it is in the desktop README.

## Gates

Run on 2026-11-30 in the R1 worktree, `CARGO_TARGET_DIR` of its own, Rust 1.96.0:

- `bun run release`: exit 0, three times (unsigned; with a no-op sign command; unsigned again
  after the zip fix). `Lodestash_1.0.0_x64-setup.exe` 12,348,638 bytes (11.8 MB);
  `Lodestash_1.0.0_x64_portable.zip` 16,977,242 bytes. `lodestash-desktop.exe` 36.8 MB (version
  resource 1.0.0, flamfoof), `lodestash-mcp.exe` 8.3 MB. makensis: no warnings.
- `cargo fmt --all --check`: clean.
- `cargo clippy --workspace --all-targets --all-features` with `RUSTFLAGS=-D warnings`: 0 warnings.
- `cargo test --workspace`: 1,097 passed, 0 failed, 25 ignored, in 67 test binaries.
- `bun run scripts:test`: 51 of 51 (21 new or changed: release, notices, NSIS hooks).
- `bun run web:check`: svelte-check 479 files, 0 errors, 0 warnings; styles, imports, icons and
  API types clean.
- `node scripts/check-docs.mjs`: 0 dead references (164 warnings, none in a doc this card touched).
- `node scripts/check-board.mjs`: 0 stale citations.

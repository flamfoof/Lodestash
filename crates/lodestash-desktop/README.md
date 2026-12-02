# lodestash-desktop

The app: a Tauri 2 shell that starts the engine, serves its loopback API and the web UI, and opens
a window onto them. The window is a **client of that server** — a browser of
`http://127.0.0.1:<port>` — and nothing else: there is no Tauri command, no custom scheme and
no IPC capability (v2 spec §8, ADR-0021; as built, the
[P5 plan](../../docs/superpowers/plans/2026-11-19-v2-p5-thin-shell.md)).

The UI lives in [`web/`](../../web); the operations it calls are `/v1`
([`docs/ENGINE-API.md`](../../docs/ENGINE-API.md)); the MCP server is a separate binary
([`crates/lodestash-mcp`](../lodestash-mcp/README.md)) that talks to the same server.

## Layout

```
crates/lodestash-desktop/
  src/lib.rs        run(): logging (the file, the panic record), the ONNX Runtime path, the mode
  src/window.rs     the window: single instance, the navigation rule, start-up, sign-in
  src/background.rs --background on the person's profile: a windowless loop holding the lock
  src/landing.rs    the URLs the window opens, the notices it shows, where it may go (no I/O)
  src/boot.rs       starting the engine and the server (all three modes); which profile this is
  src/headless.rs   --serve / --background
  src/devserver.rs  debug builds: the Vite dev server of web/
  src/system.rs     the engine's desktop seam: reveal, open, the folder dialog
  shell/            the shell's own page — what the window says while there is no UI
  tauri.conf.json   identifier, the shell page's CSP, the installer (no window is declared: it is built in code)
  nsis/hooks.nsh    the installer's hooks: the MCP server's running check, uninstall's data removal
  icons/            app-icon.svg, the master; the PNG/ICO/ICNS set generated from it ("Icons")
```

## How it runs

| | |
|---|---|
| *(no flag)* | **The window.** It opens at once on the shell's page ("Lodestash is starting"); the engine starts, the server binds, and the window signs in at `/session?code=<one-time code>` and lands on the UI. |
| `--serve` | Engine + server, **no window**. Prints one line, `http://127.0.0.1:<port>/session?code=…` — open it in a browser. Ends on Ctrl-C or when stdin closes. |
| `--background` | `--serve` without the line; what `lodestash-mcp` launches. Ends after 30 idle minutes. On the person's own profile it holds the single-instance lock with no window: opening Lodestash normally wakes it into its window (and then it ends when the window closes). |
| `--mcp` | Removed (ADR-0022): exits 2 with a pointer to `lodestash-mcp`. |

**When there is no UI to show**, the window says why instead of staying blank: the catalog is
being upgraded; another Lodestash holds the catalog (`catalog_locked` — nothing is bound, that
instance's `engine.json` is left alone); the start failed (the engine's own sentence and code); the
local server could not bind; this build has no web UI.

**One window.** A second launch focuses the first one's window and exits. While a
`--background` instance runs (an agent started it), a normal launch opens **its** window: the OS
hands the launch over (`tauri-plugin-single-instance`), and the background instance signs its new
window in with a code it mints itself and stops its idle exit
([ADR-0034](../../docs/decisions/ADR-0034-a-normal-launch-wakes-the-background-instance.md)). A second `--background` or
`--serve` launch never raises a window. A process pointed at another profile by an override
(below) is a different app: no single-instance, no remembered window geometry, its own webview
store — and its `--background` stays plain headless. (`LODESTASH_ENGINE_JSON` naming the
platform's own `engine.json` is not an override; `LODESTASH_INSTANCE_ID`, on a fully private
profile only, gives the background instance a lock of its own for tests.)

**Where the window may go.** Its own page and the one origin the shell opened. A link or script
that points anywhere else is refused, and `window.open` opens nothing. A capability the UI needs
from the desktop is an engine operation backed by `system.rs`, not an exception to this.

## Running it

Everything runs **from the repo root**; the root `package.json` is a task runner whose one
dependency is the Tauri CLI the release bundles with (pinned, `bun.lock`). **Bun** is the package
manager and script runner (`web/bun.lock` for the UI).

```sh
bun run setup         # once: bun install at the root (the Tauri CLI) and into web/

bun run dev           # cargo run -p lodestash-desktop — the debug window
bun run release       # THE release build: the installer and the portable zip (below)
bun run dev:release   # bun run release, then run the release app it built
bun run build         # build web/ (svelte-check first) into web/dist
bun run check         # the web gates (types, styles, imports, icons, generated API types)
bun run e2e           # the browser gate (web/e2e/gate.mjs)
```

**Debug builds** load the UI from the Vite dev server of `web/` (hot reload). The app starts it
itself, after its engine has a port, with `LODESTASH_ENGINE=http://127.0.0.1:<port>`; Vite proxies
`/v1` and `/session` there. The server's origin check is not relaxed for this — the proxy applies
the same rule and then presents the request as the engine's origin (`scripts/dev-proxy.mjs`). Only
a dev server **this app started** is used: if something is already on `:5180`, or Vite cannot
start, the window uses the built `web/dist` and the log says so (`bun run build` first, or the
window says the build has no interface).

**Release builds** embed `web/dist` at compile time — the app's files, not the specimen gallery
or the source maps — and a release compiled without it embeds
nothing and opens on "This build has no interface". So a release is built with one command,
`bun run release` ([`scripts/release.mjs`](../../scripts/release.mjs)), never with a bare
`cargo build --release`. On Windows (the 1.0 platform, ADR-0039) it:

1. refuses to start if the version disagrees (Cargo's `[workspace.package]` is the one source,
   `web/package.json` repeats it, `tauri.conf.json` names none), or the Tauri CLI or `cargo-about`
   is missing — it prints the install command;
2. builds `web/` (svelte-check first) and refuses to go on if `web/dist/index.html` is missing;
3. writes the third-party notices (`cargo about`, failing on a licence outside the allow-list —
   TECH-STACK §6);
4. builds `lodestash-mcp` and stages it for the bundler;
5. runs `tauri build`, which compiles `lodestash-desktop` and makes the installer;
6. zips the portable copy.

It needs, once: `bun run setup`, and
`cargo install cargo-about --locked --version 0.9.3 --features cli`. Tauri's CLI downloads NSIS
into its own tool cache the first time. What it produces, under `<target>/release/bundle/`:

| File | What |
|---|---|
| `nsis/Lodestash_<version>_x64-setup.exe` | the per-user installer (below) |
| `portable/Lodestash_<version>_x64_portable.zip` | a `Lodestash` folder with the same four files; no Start-menu entry, no uninstaller, and WebView2 must already be on the machine |

The two exes are also in `<target>/release`, side by side, which is where `lodestash-mcp` looks
for the app it launches. **Signing:** set `LODESTASH_SIGN_COMMAND` to a command line in which `%1`
is the file to sign (e.g. a `signtool sign … %1`), and Tauri runs it on both exes, the
installer's NSIS plugin DLLs, the uninstaller and the installer; the portable zip takes the same
signed copies. Unset — the default until a certificate exists (ADR-0039) —
nothing is signed, the build prints `UNSIGNED`, and Windows SmartScreen warns on the downloaded
installer. On macOS and Linux `bun run release` builds the UI and the two binaries only.

**Smoke-testing a release without installing it** (KANBAN R12): extract the portable zip into a
temp folder and run the app gate on its exe — `LS_APP_BIN=<that folder>\Lodestash\lodestash-desktop.exe
node web/e2e/gate.mjs --app`. The gate then runs that binary, its embedded UI (no
`LODESTASH_WEB_DIST`) and the `lodestash-mcp.exe` beside it, on the same temp profile as always,
and adds the release's own checks: ABOUT's version, build and notices, the log file inside the
profile, a windowed exe, and an MCP stdio session. Only `fixture-catalog` comes from the debug
build. Never start a release exe by hand without every override below: it would open the real
profile.

**A browser instead of the window** (the web gate does this):

```sh
cargo run -p lodestash-desktop -- --serve      # prints the sign-in URL
LODESTASH_ENGINE=http://127.0.0.1:<port> bun run web:dev   # optional: hot reload on :5180
```

## Install and uninstall

The installer is **per user**: no administrator prompt, installed by default to
`%LOCALAPPDATA%\Lodestash`, with a Start-menu entry and an Apps & features entry (publisher
`flamfoof`). That default is Tauri's (`$LOCALAPPDATA\<productName>`; the bundler has no setting
for it) and is also the folder the engine keeps its cache in (below); the uninstaller removes its
own files from it by name and never empties the folder unless asked to. It shows the MIT licence first. If WebView2 is missing (rare on Windows 11), it
downloads Microsoft's bootstrapper. Before replacing files it checks that neither the app nor
`lodestash-mcp.exe` is running, and offers to close either; an MCP host (Claude Code, Codex)
that had spawned `lodestash-mcp` starts it again on its next call.

What is installed, side by side in the install folder:

| File | |
|---|---|
| `lodestash-desktop.exe` | the app |
| `lodestash-mcp.exe` | the MCP server, for hosts to register ([its README](../lodestash-mcp/README.md)) |
| `LICENSE.txt` | Lodestash's MIT licence |
| `THIRD-PARTY-NOTICES.txt` | every third-party licence the app ships or fetches (TECH-STACK §6) |
| `uninstall.exe` | Tauri's uninstaller |

**The notices' path, for the app** (the About card, KANBAN R3): `THIRD-PARTY-NOTICES.txt` beside
the running exe — `std::env::current_exe()?.with_file_name("THIRD-PARTY-NOTICES.txt")`. Tauri's
`resource_dir()` is the same folder on Windows. The portable zip keeps the same layout; a
`cargo build` has no such file, so the card must say so rather than link a missing file.

**Uninstall** removes the program files, the shortcuts and the Apps & features entry. Its
confirm page has a box, **unticked by default**, "Delete the application data". Unticked, the
person's data stays, and a reinstall picks it up:

| Where | What |
|---|---|
| `%APPDATA%\Lodestash` | `catalog.db` and its backups (the person's tags, confirmations, collections), `config.json`, `models\` (~560 MB), `runtime\` (the ONNX Runtime) |
| `%LOCALAPPDATA%\Lodestash` | `thumbs\`, `workspace\` (files extracted from packs), `engine.json`, `logs\` (below) |
| Credential Manager | `api_key.Lodestash` (the cloud API key), `mcp_http_token.Lodestash` (the MCP HTTP token), `mcp_destination_token.<id>.Lodestash` (each agent destination's own token, ADR-0044) |
| `%APPDATA%\dev.flamfoof.lodestash`, `%LOCALAPPDATA%\dev.flamfoof.lodestash` | the window's remembered size and its WebView2 profile |

Ticked, all of it goes: Tauri's own step removes the two `dev.flamfoof.lodestash` folders, and
Lodestash's hook ([`nsis/hooks.nsh`](nsis/hooks.nsh)) removes the two `Lodestash` folders and
deletes the two named credentials, then lists the generic credentials whose target starts with
`mcp_destination_token.` (`CredEnumerateW`'s filter) and deletes each that also ends with
`.Lodestash` — the destinations' ids are the person's, so they cannot be named. An update's uninstall and a silent uninstall (`/S`) never remove
data. Files Lodestash copied into Unity projects belong to those projects and are never touched.
The hook's rules are checked against the engine's paths and credential names, and against the
pinned CLI's installer template, by `scripts/nsis-hooks.test.mjs`, which also builds the
enumeration with the release's NSIS and runs it against credentials of its own; the real install and uninstall
run on a clean VM is the owner's (KANBAN R7).

## Icons

`icons/app-icon.svg` is the master: the lodestone from the app's own wordmark
(`web/src/ui/Wordmark.svelte`) in the prototype's gold. The rest of `icons/` is generated from it
— never edit those files:

```sh
node node_modules/@tauri-apps/cli/tauri.js icon crates/lodestash-desktop/icons/app-icon.svg -o <scratch dir>
```

then copy `32x32.png`, `64x64.png`, `128x128.png`, `128x128@2x.png`, `icon.png`, `icon.ico`
(16–256 px) and `icon.icns` into `icons/`. The Store logos and the `android/` and `ios/` folders
it also writes are not used.

## Not your real library

These point the app at other locations — tests, the gate, a fixture catalog. Set all of them and
nothing of yours is read or written:

| Variable | Instead of |
|---|---|
| `LODESTASH_CATALOG` | the catalog file |
| `LODESTASH_CONFIG_DIR` | the config directory (its cloud key stays in its file, never the OS keychain; Delete uses a folder, never the recycle bin) |
| `LODESTASH_CACHE_DIR` | the preview cache and workspace (and, for the window, its webview store) |
| `LODESTASH_ENGINE_JSON` | the handshake file |
| `LODESTASH_WEB_DIST` | the UI's files (also: the debug window does not start Vite) |
| `LODESTASH_MODELS_DIR` | the AI models folder. Under any of the first three overrides there are **no** models unless this names some — the real profile's are never read |
| `LODESTASH_LOGS_DIR` | the log files' folder. Without it, an override keeps its logs in `<LODESTASH_CONFIG_DIR>/logs` (else `<LODESTASH_CACHE_DIR>/logs`), or — with only the catalog or the handshake overridden — keeps no file; never the real folder |

## Logs

A release build has no console, so every mode writes a file as well as stderr
([`crates/lodestash-log`](../lodestash-log/src/lib.rs); release review M8):

- **Where:** `%LOCALAPPDATA%\Lodestash\logs\` — `lodestash-app.<YYYY-MM-DD>.log` from this app,
  `lodestash-mcp.<YYYY-MM-DD>.log` from the MCP server. Settings → ABOUT shows the folder and
  opens it (`app_info`, `open_app_place`). Uninstall's *Delete the application data* removes it
  with the rest of `%LOCALAPPDATA%\Lodestash`.
- **How much:** a file a day per binary; at each start and each midnight the oldest past seven are
  removed. The day is UTC's — the file's date, its midnight and the times on its lines
  (`tracing-appender` rotates by UTC and has no local-time option; found by R12). `RUST_LOG` sets the level (default: every Lodestash crate at `info`, the rest at
  `warn`).
- **Never in it:** tokens (the handshake's, the MCP access token), API keys, the session cookie,
  the sign-in code. The code does not log them — `lodestash-api/tests/no_secret_in_logs.rs`
  checks every line at `trace`, and the file written beside it — and every line is scrubbed again
  on its way out (`lodestash_log::redact`).
- **A panic** is recorded before the process ends: its message, thread, `file:line:column` and a
  backtrace (frame addresses only in a release build, whose symbols are stripped). Each event is
  written straight to the file, unbuffered, so what came before a crash is there too.

## Tests

`cargo test -p lodestash-desktop` covers the pieces — URL construction, the navigation rule, the
notices, profiles, the flags, who a second launch is and what it does — and, through the real
binary on temp dirs, `--serve`, `--background` (launched by `lodestash-mcp`; and holding a sandbox
lock under its windowless loop, Windows), and the `--mcp` refusal. The tests that open a real
window are ignored by default (no display on CI):

```sh
cargo test -p lodestash-desktop --test window -- --ignored --test-threads=1
```

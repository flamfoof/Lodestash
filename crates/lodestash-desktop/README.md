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
  src/lib.rs        run(): tracing, the ONNX Runtime path, the mode
  src/window.rs     the window: single instance, the navigation rule, start-up, sign-in
  src/background.rs --background on the person's profile: a windowless loop holding the lock
  src/landing.rs    the URLs the window opens, the notices it shows, where it may go (no I/O)
  src/boot.rs       starting the engine and the server (all three modes); which profile this is
  src/headless.rs   --serve / --background
  src/devserver.rs  debug builds: the Vite dev server of web/
  src/system.rs     the engine's desktop seam: reveal, open, the folder dialog
  shell/            the shell's own page — what the window says while there is no UI
  tauri.conf.json   identifier, the shell page's CSP, bundle (no window is declared: it is built in code)
  icons/            app icon — placeholder, regenerate from docs/design/icons/logo.svg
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

Everything runs **from the repo root**; the root `package.json` is a task runner with no
dependencies of its own. **Bun** is the package manager and script runner (`web/bun.lock`). No
Tauri CLI is installed, deliberately.

```sh
bun run setup         # once: bun install into web/

bun run dev           # cargo run -p lodestash-desktop — the debug window
bun run release       # THE release build: web/, then lodestash-desktop + lodestash-mcp (--release)
bun run dev:release   # bun run release, then run the release app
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

**Release builds** embed `web/dist` at compile time, and a release compiled without it embeds
nothing and opens on "This build has no interface". So a release is built with one command,
`bun run release` ([`scripts/release.mjs`](../../scripts/release.mjs)), never with a bare
`cargo build --release`: it builds `web/` (svelte-check first), refuses to go on if
`web/dist/index.html` is missing, then runs
`cargo build --release -p lodestash-desktop -p lodestash-mcp` and prints the two binaries'
paths. They land side by side in `<target>/release`, which is where `lodestash-mcp` looks for the
app it launches. No Tauri CLI and no installer: the deliverables are those two files.

**A browser instead of the window** (the web gate does this):

```sh
cargo run -p lodestash-desktop -- --serve      # prints the sign-in URL
LODESTASH_ENGINE=http://127.0.0.1:<port> bun run web:dev   # optional: hot reload on :5180
```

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

## Tests

`cargo test -p lodestash-desktop` covers the pieces — URL construction, the navigation rule, the
notices, profiles, the flags, who a second launch is and what it does — and, through the real
binary on temp dirs, `--serve`, `--background` (launched by `lodestash-mcp`; and holding a sandbox
lock under its windowless loop, Windows), and the `--mcp` refusal. The tests that open a real
window are ignored by default (no display on CI):

```sh
cargo test -p lodestash-desktop --test window -- --ignored --test-threads=1
```

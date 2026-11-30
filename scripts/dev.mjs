/**
 * Run the desktop app from the repo root.
 *
 * `bun run dev` — the debug app. The window is a client of the app's own loopback server
 * (`crates/lodestash-desktop/README.md`), and a debug build starts the Vite dev server of `web/`
 * itself, after its engine has a port: only the app knows which engine the dev server must proxy
 * to (`crates/lodestash-desktop/src/devserver.rs`). So this starts no Vite — a server already on
 * :5180 would not be used by the app, which then falls back to the built `web/dist` and says so.
 *
 * `bun run dev:release` — `bun run release` first (`scripts/release.mjs`: `web/`, the release app
 * and `lodestash-mcp` and, on Windows, the installer; the app embeds `web/dist` at compile time,
 * `crates/lodestash-api/build.rs`), then runs the release app it built — the binary itself, not
 * `cargo run --release`, which would compile it again without the bundler's configuration. Nothing
 * listens on :5180.
 *
 * Spawn shapes: `shell: true` resolves to whatever shell *this* process was started from, which
 * hangs under Git Bash without ever launching anything — so Bun goes through `cmd.exe` on
 * Windows (in `release.mjs`), and cargo, a real exe everywhere, is spawned directly (which also
 * keeps Ctrl+C from landing on a `cmd.exe` that would stop to ask "Terminate batch job (Y/N)?").
 */
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { buildRelease } from "./release.mjs";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const release = process.argv.includes("--release");

/** The app's dev server is its grandchild (`cmd.exe` -> `bun` -> `node`): only a tree kill reaches it. */
function killTree(child) {
  if (!child.pid) return;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore" });
  } else {
    child.kill("SIGKILL");
  }
}

// The web build gates on svelte-check, so a type error fails here rather than shipping.
const built = release ? await buildRelease() : null;

const app = built
  ? spawn(built.binaries[0], [], { cwd: REPO, stdio: "inherit" })
  : spawn("cargo", ["run", "-p", "lodestash-desktop"], { cwd: REPO, stdio: "inherit" });

process.once("SIGINT", () => {
  killTree(app);
  process.exit(130);
});

const [code] = await once(app, "exit");
process.exit(code ?? 0);

/**
 * Run the desktop app from the repo root.
 *
 * `bun run dev` — the debug app. The window is a client of the app's own loopback server
 * (`crates/lodestash-desktop/README.md`), and a debug build starts the Vite dev server of `web/`
 * itself, after its engine has a port: only the app knows which engine the dev server must proxy
 * to (`crates/lodestash-desktop/src/devserver.rs`). So this starts no Vite — a server already on
 * :5180 would not be used by the app, which then falls back to the built `web/dist` and says so.
 *
 * `bun run dev:release` — builds `web/` first (the release app embeds `web/dist` at compile time,
 * `crates/lodestash-api/build.rs`), then runs the release app. Nothing listens on :5180.
 *
 * Spawn shapes: `shell: true` resolves to whatever shell *this* process was started from, which
 * hangs under Git Bash without ever launching anything — so Bun goes through `cmd.exe` on
 * Windows, and cargo, a real exe everywhere, is spawned directly (which also keeps Ctrl+C from
 * landing on a `cmd.exe` that would stop to ask "Terminate batch job (Y/N)?").
 */
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import path from "node:path";
import { fileURLToPath } from "node:url";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const WEB_DIR = path.join(REPO, "web");
const release = process.argv.includes("--release");

/** Bun is a shim rather than a plain exe on most Windows installs, so go through `cmd.exe`. */
const bun = (args, opts) =>
  process.platform === "win32"
    ? spawn("cmd.exe", ["/c", "bun", ...args], { cwd: WEB_DIR, ...opts })
    : spawn("bun", args, { cwd: WEB_DIR, ...opts });

/** The app's dev server is its grandchild (`cmd.exe` -> `bun` -> `node`): only a tree kill reaches it. */
function killTree(child) {
  if (!child.pid) return;
  if (process.platform === "win32") {
    spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore" });
  } else {
    child.kill("SIGKILL");
  }
}

if (release) {
  // `bun run build` gates on svelte-check, so a type error fails here rather than shipping.
  const build = bun(["run", "build"], { stdio: "inherit" });
  const [code] = await once(build, "exit");
  if (code !== 0) process.exit(code ?? 1);
}

const app = spawn("cargo", ["run", ...(release ? ["--release"] : []), "-p", "lodestash-desktop"], {
  cwd: REPO,
  stdio: "inherit",
});

process.once("SIGINT", () => {
  killTree(app);
  process.exit(130);
});

const [code] = await once(app, "exit");
process.exit(code ?? 0);

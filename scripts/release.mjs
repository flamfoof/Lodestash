/**
 * Build the release deliverables from the repo root: `bun run release`.
 *
 * Three things, in this order, or nothing:
 *
 * 1. `web/` — `bun run build` (svelte-check, then Vite) into `web/dist`. A release binary embeds
 *    `web/dist` at compile time (`crates/lodestash-api/build.rs`) and, when it is missing, embeds
 *    nothing and compiles anyway — the window then says "This build has no interface". So the UI is
 *    built first, and its `index.html` checked, before cargo runs.
 * 2. and 3. `cargo build --release -p lodestash-desktop -p lodestash-mcp` — the app and the MCP
 *    server, one cargo invocation, so they land side by side in `<target>/release` (where
 *    `lodestash-mcp` looks for the app it launches, `crates/lodestash-mcp/src/launch.rs`).
 *
 * No Tauri CLI and no installer: the deliverables are the two binaries. `bun run dev:release`
 * runs this, then the app.
 *
 * Spawn shapes as in `dev.mjs`: Bun through `cmd.exe` on Windows (a shim, not a plain exe), cargo
 * spawned directly.
 */
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const WEB_DIR = path.join(REPO, "web");
/** The binaries a release is: the app and the MCP server. */
export const PACKAGES = ["lodestash-desktop", "lodestash-mcp"];

/** The commands a release runs, in order — `{ cmd, args, cwd }`. Pure, so it can be tested. */
export function releaseSteps(platform = process.platform) {
  const bun = (args) =>
    platform === "win32"
      ? { cmd: "cmd.exe", args: ["/c", "bun", ...args], cwd: WEB_DIR }
      : { cmd: "bun", args, cwd: WEB_DIR };
  return [
    { ...bun(["run", "build"]), label: "web/ (svelte-check + vite build)" },
    {
      cmd: "cargo",
      args: ["build", "--release", ...PACKAGES.flatMap((p) => ["-p", p])],
      cwd: REPO,
      label: PACKAGES.join(" + "),
    },
  ];
}

/** Where a release's binaries land: `<target>/release/<name>[.exe]`. */
export function releaseBinaries(targetDir, platform = process.platform) {
  const exe = platform === "win32" ? ".exe" : "";
  return PACKAGES.map((p) => path.join(targetDir, "release", `${p}${exe}`));
}

/** Cargo's target directory as cargo resolves it (`CARGO_TARGET_DIR`, config, or `<repo>/target`). */
function targetDir() {
  const meta = spawnSync("cargo", ["metadata", "--format-version", "1", "--no-deps"], {
    cwd: REPO,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (meta.status !== 0) return path.join(REPO, "target");
  return JSON.parse(meta.stdout).target_directory;
}

async function run({ cmd, args, cwd, label }) {
  console.log(`\n[release] ${label}: ${cmd} ${args.join(" ")}`);
  const child = spawn(cmd, args, { cwd, stdio: "inherit" });
  const [code] = await once(child, "exit");
  if (code !== 0) {
    console.error(`[release] ${label} failed (exit ${code ?? "signal"})`);
    process.exit(code || 1);
  }
}

/** Build the web UI, then both binaries. Exits the process on the first failure. */
export async function buildRelease() {
  const [web, cargo] = releaseSteps();
  await run(web);
  const index = path.join(WEB_DIR, "dist", "index.html");
  if (!existsSync(index)) {
    console.error(`[release] ${index} is missing after the web build — refusing to build a binary with no interface`);
    process.exit(1);
  }
  await run(cargo);
  const binaries = releaseBinaries(targetDir());
  const missing = binaries.filter((b) => !existsSync(b));
  if (missing.length > 0) {
    console.error(`[release] cargo succeeded but these are missing: ${missing.join(", ")}`);
    process.exit(1);
  }
  console.log(`\n[release] built:\n${binaries.map((b) => `  ${b}`).join("\n")}`);
  return binaries;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  await buildRelease();
}

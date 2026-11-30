/**
 * Build the release from the repo root: `bun run release`.
 *
 * On Windows (the 1.0 platform, ADR-0039) it produces, under `<target>/release/bundle/`:
 *
 * - `nsis/Lodestash_<version>_x64-setup.exe` — a per-user NSIS installer (Tauri 2's bundler)
 *   holding `lodestash-desktop.exe`, `lodestash-mcp.exe` beside it, `LICENSE.txt` and
 *   `THIRD-PARTY-NOTICES.txt`; uninstall offers to remove the person's data (`nsis/hooks.nsh`);
 * - `portable/Lodestash_<version>_x64_portable.zip` — the same four files in a `Lodestash` folder.
 *
 * In this order, or nothing:
 *
 * 0. Checks before anything is built: one version (Cargo's `[workspace.package]` is the source;
 *    `web/package.json` must agree, `tauri.conf.json` names none so Tauri reads Cargo's), the
 *    Tauri CLI installed (`bun run setup`), cargo-about installed.
 * 1. `web/` — `bun run build` (svelte-check, then Vite) into `web/dist`. A release binary embeds
 *    `web/dist` at compile time (`crates/lodestash-api/build.rs`) and, when it is missing, embeds
 *    nothing and compiles anyway — the window then says "This build has no interface". So the UI
 *    is built first, and its `index.html` checked, before cargo runs.
 * 2. `cargo about` — the Rust crates' licences, failing on one outside the allow-list; then
 *    `THIRD-PARTY-NOTICES.txt` is assembled (`scripts/notices.mjs`).
 * 3. `cargo build --release -p lodestash-mcp`, then staged for the bundler as
 *    `crates/lodestash-desktop/release-stage/lodestash-mcp-<host triple>.exe` (`bundle.externalBin`).
 * 4. `tauri build` in `crates/lodestash-desktop` with a release overlay of the config
 *    (`release-stage/tauri.release.conf.json`: the sidecar, the two text files, and the sign
 *    command if any). It compiles `lodestash-desktop` (keeping that name: `mainBinaryName`, which
 *    is how `lodestash-mcp` finds the app — `crates/lodestash-mcp/src/launch.rs`) and builds the
 *    installer. The overlay is not in the committed config because `tauri-build` checks that every
 *    external binary and resource exists on every compile, and a plain `cargo build` has none.
 * 5. The portable zip, by Windows' own `tar.exe`.
 *
 * **Signing** (ADR-0039): `LODESTASH_SIGN_COMMAND`, when set, becomes Tauri's
 * `bundle.windows.signCommand` — a command line in which `%1` is the file to sign — and Tauri
 * runs it on both exes, the uninstaller and the installer. Unset, nothing is signed and the
 * build says so.
 *
 * Elsewhere (macOS, Linux: not a 1.0 platform) it builds the web UI and the two binaries side by
 * side in `<target>/release`, as before — enough for `bun run dev:release`.
 *
 * Spawn shapes as in `dev.mjs`: Bun through `cmd.exe` on Windows (a shim, not a plain exe), cargo
 * and node spawned directly.
 */
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { CARGO_ABOUT_INSTALL, NOTICES_FILE, aboutArgs, writeNotices } from "./notices.mjs";

export const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const WEB_DIR = path.join(REPO, "web");
export const DESKTOP_DIR = path.join(REPO, "crates", "lodestash-desktop");
/** What the bundler reads at release time (git-ignored): the staged sidecar, notices, overlay. */
export const STAGE_DIR = path.join(DESKTOP_DIR, "release-stage");
export const TAURI_CLI = path.join(REPO, "node_modules", "@tauri-apps", "cli", "tauri.js");
/** The binaries a release is: the app and the MCP server. */
export const PACKAGES = ["lodestash-desktop", "lodestash-mcp"];
/** The binary shipped beside the app, as `bundle.externalBin`. */
export const SIDECAR = "lodestash-mcp";
export const PRODUCT = "Lodestash";
/** The environment variable naming the sign command (S1's wiring, ADR-0039). */
export const SIGN_ENV = "LODESTASH_SIGN_COMMAND";
export const LICENSE_FILE = "LICENSE.txt";

/** The bundler's view of the staged files: paths relative to `tauri.conf.json`, `/`-separated. */
const STAGE_REL = "release-stage";

/** The release overlay written to `release-stage/tauri.release.conf.json`. Pure. */
export function bundleOverlay({ signCommand } = {}) {
  const overlay = {
    bundle: {
      externalBin: [`${STAGE_REL}/${SIDECAR}`],
      resources: {
        [`${STAGE_REL}/${LICENSE_FILE}`]: LICENSE_FILE,
        [`${STAGE_REL}/${NOTICES_FILE}`]: NOTICES_FILE,
      },
    },
  };
  if (signCommand) overlay.bundle.windows = { signCommand };
  return overlay;
}

/** The sign command from the environment, or `null`; blank counts as unset. */
export function signCommandFrom(env = process.env) {
  const value = (env[SIGN_ENV] ?? "").trim();
  return value === "" ? null : value;
}

/** Where `tauri build` looks for the sidecar: `release-stage/lodestash-mcp-<triple>.exe`. */
export function sidecarStagePath(triple, platform = process.platform) {
  return path.join(STAGE_DIR, `${SIDECAR}-${triple}${platform === "win32" ? ".exe" : ""}`);
}

/** The commands a release runs, in order — `{ cmd, args, cwd, label }`. Pure, so it can be tested. */
export function releaseSteps(platform = process.platform, { node = process.execPath } = {}) {
  const bun = (args) =>
    platform === "win32"
      ? { cmd: "cmd.exe", args: ["/c", "bun", ...args], cwd: WEB_DIR }
      : { cmd: "bun", args, cwd: WEB_DIR };
  const web = { ...bun(["run", "build"]), label: "web/ (svelte-check + vite build)" };
  if (platform !== "win32") {
    return [
      web,
      {
        cmd: "cargo",
        args: ["build", "--release", ...PACKAGES.flatMap((p) => ["-p", p])],
        cwd: REPO,
        label: PACKAGES.join(" + "),
      },
    ];
  }
  return [
    web,
    {
      cmd: "cargo",
      args: aboutArgs(path.join(STAGE_DIR, "about.json")),
      cwd: REPO,
      label: "third-party licences (cargo about)",
    },
    { cmd: "cargo", args: ["build", "--release", "-p", SIDECAR], cwd: REPO, label: SIDECAR },
    {
      cmd: node,
      args: [TAURI_CLI, "build", "--ci", "--config", path.join(STAGE_DIR, "tauri.release.conf.json")],
      cwd: DESKTOP_DIR,
      label: "lodestash-desktop + the NSIS installer (tauri build)",
    },
  ];
}

/** Where a release's binaries land: `<target>/release/<name>[.exe]`. */
export function releaseBinaries(targetDir, platform = process.platform) {
  const exe = platform === "win32" ? ".exe" : "";
  return PACKAGES.map((p) => path.join(targetDir, "release", `${p}${exe}`));
}

/** The Windows deliverables: the installer Tauri names, and the portable zip. */
export function releaseArtifacts(targetDir, version) {
  const bundle = path.join(targetDir, "release", "bundle");
  return {
    installer: path.join(bundle, "nsis", `${PRODUCT}_${version}_x64-setup.exe`),
    zip: path.join(bundle, "portable", `${PRODUCT}_${version}_x64_portable.zip`),
  };
}

/**
 * What the portable zip holds, under one `Lodestash/` folder: `[source, name]` pairs. The files
 * the installer took — Tauri signs the app in place in `<target>/release` but the MCP server as
 * the staged sidecar, so that copy, not cargo's, is the one that carries a signature.
 */
export function portableFiles(targetDir, triple) {
  const [app] = releaseBinaries(targetDir, "win32");
  return [
    [app, path.basename(app)],
    [sidecarStagePath(triple, "win32"), `${SIDECAR}.exe`],
    [path.join(STAGE_DIR, LICENSE_FILE), LICENSE_FILE],
    [path.join(STAGE_DIR, NOTICES_FILE), NOTICES_FILE],
  ];
}

/**
 * Every way the version can disagree. Cargo's `[workspace.package]` is the one source:
 * `tauri.conf.json` must not name its own (Tauri then reads Cargo's), and `web/package.json` must
 * say the same. Pure; an empty list is a pass.
 */
export function versionProblems({ cargo, web, tauri }) {
  const problems = [];
  if (!cargo) problems.push("Cargo has no version for lodestash-desktop");
  if (tauri !== undefined) {
    problems.push(`tauri.conf.json names version ${tauri}; remove it so Tauri takes Cargo's (${cargo})`);
  }
  if (web !== cargo) problems.push(`web/package.json says ${web}, Cargo says ${cargo}`);
  return problems;
}

/** `cargo metadata` once: the target directory, the app's version, the host triple. */
function cargoFacts() {
  const meta = spawnSync("cargo", ["metadata", "--format-version", "1", "--no-deps"], {
    cwd: REPO,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (meta.status !== 0) {
    console.error(`[release] cargo metadata failed:\n${meta.stderr}`);
    process.exit(1);
  }
  const parsed = JSON.parse(meta.stdout);
  const app = parsed.packages.find((p) => p.name === "lodestash-desktop");
  const rustc = spawnSync("rustc", ["-vV"], { cwd: REPO, encoding: "utf8" });
  const triple = /^host: (\S+)$/m.exec(rustc.stdout ?? "")?.[1];
  return { targetDir: parsed.target_directory, version: app?.version, triple };
}

const readJson = (file) => JSON.parse(readFileSync(file, "utf8"));

async function run({ cmd, args, cwd, label }) {
  console.log(`\n[release] ${label}: ${path.basename(cmd)} ${args.join(" ")}`);
  const child = spawn(cmd, args, { cwd, stdio: "inherit" });
  const [code] = await once(child, "exit");
  if (code !== 0) {
    console.error(`[release] ${label} failed (exit ${code ?? "signal"})`);
    process.exit(code || 1);
  }
}

function fail(message) {
  console.error(`[release] ${message}`);
  process.exit(1);
}

const mb = (file) => `${(statSync(file).size / (1024 * 1024)).toFixed(1)} MB`;

/** Windows' own bsdtar (System32), which writes zips; Git's GNU tar on PATH does not. */
function systemTar() {
  return path.join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");
}

/** Build the release. Exits the process on the first failure; returns what it built. */
export async function buildRelease() {
  const facts = cargoFacts();
  const steps = releaseSteps();

  if (process.platform !== "win32") {
    const [web, cargo] = steps;
    await run(web);
    checkWebDist();
    await run(cargo);
    const binaries = checkBinaries(releaseBinaries(facts.targetDir));
    console.log(`\n[release] built (no installer off Windows — ADR-0039):\n${binaries.map((b) => `  ${b}`).join("\n")}`);
    return { binaries };
  }

  // 0. Checks before anything is built.
  const problems = versionProblems({
    cargo: facts.version,
    web: readJson(path.join(WEB_DIR, "package.json")).version,
    tauri: readJson(path.join(DESKTOP_DIR, "tauri.conf.json")).version,
  });
  if (problems.length > 0) fail(`the version disagrees:\n  ${problems.join("\n  ")}`);
  if (!existsSync(TAURI_CLI)) fail(`the Tauri CLI is not installed (${TAURI_CLI}) — run \`bun run setup\``);
  if (spawnSync("cargo", ["about", "--version"], { encoding: "utf8" }).status !== 0) {
    fail(`cargo-about is not installed — run \`${CARGO_ABOUT_INSTALL}\``);
  }
  if (!facts.triple) fail("rustc -vV named no host triple");
  const signCommand = signCommandFrom();
  console.log(`[release] Lodestash ${facts.version}, ${facts.triple}, target ${facts.targetDir}`);
  console.log(
    signCommand
      ? `[release] signing with ${SIGN_ENV}: ${signCommand}`
      : `[release] UNSIGNED: ${SIGN_ENV} is not set, so neither exe nor the installer is signed (ADR-0039)`,
  );

  const [web, about, mcp, tauri] = steps;
  rmSync(STAGE_DIR, { recursive: true, force: true });
  mkdirSync(STAGE_DIR, { recursive: true });

  // 1. The UI.
  await run(web);
  checkWebDist();

  // 2. The notices.
  await run(about);
  copyFileSync(path.join(REPO, "LICENSE"), path.join(STAGE_DIR, LICENSE_FILE));
  writeNotices({
    aboutJson: path.join(STAGE_DIR, "about.json"),
    outFile: path.join(STAGE_DIR, NOTICES_FILE),
    version: facts.version,
  });
  console.log(`[release] ${NOTICES_FILE}: ${mb(path.join(STAGE_DIR, NOTICES_FILE))}`);

  // 3. The MCP server, staged as the bundler's sidecar.
  await run(mcp);
  const [, builtMcp] = releaseBinaries(facts.targetDir);
  if (!existsSync(builtMcp)) fail(`cargo succeeded but ${builtMcp} is missing`);
  copyFileSync(builtMcp, sidecarStagePath(facts.triple));

  // 4. The app and the installer.
  writeFileSync(
    path.join(STAGE_DIR, "tauri.release.conf.json"),
    `${JSON.stringify(bundleOverlay({ signCommand }), null, 2)}\n`,
  );
  await run(tauri);
  const binaries = checkBinaries(releaseBinaries(facts.targetDir));
  const { installer, zip } = releaseArtifacts(facts.targetDir, facts.version);
  if (!existsSync(installer)) fail(`tauri build succeeded but ${installer} is missing`);

  // 5. The portable zip.
  const portable = path.join(STAGE_DIR, "portable", PRODUCT);
  mkdirSync(portable, { recursive: true });
  for (const [from, name] of portableFiles(facts.targetDir, facts.triple)) {
    copyFileSync(from, path.join(portable, name));
  }
  mkdirSync(path.dirname(zip), { recursive: true });
  rmSync(zip, { force: true });
  await run({
    cmd: systemTar(),
    args: ["-a", "-c", "-f", zip, "-C", path.dirname(portable), PRODUCT],
    cwd: REPO,
    label: "the portable zip",
  });

  console.log(
    `\n[release] built Lodestash ${facts.version}${signCommand ? "" : " (unsigned)"}:\n` +
      `  ${installer}  ${mb(installer)}\n  ${zip}  ${mb(zip)}\n` +
      binaries.map((b) => `  ${b}  ${mb(b)}`).join("\n"),
  );
  return { binaries, installer, zip };
}

function checkWebDist() {
  const index = path.join(WEB_DIR, "dist", "index.html");
  if (!existsSync(index)) {
    fail(`${index} is missing after the web build — refusing to build a binary with no interface`);
  }
}

function checkBinaries(binaries) {
  const missing = binaries.filter((b) => !existsSync(b));
  if (missing.length > 0) fail(`the build succeeded but these are missing: ${missing.join(", ")}`);
  return binaries;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  await buildRelease();
}

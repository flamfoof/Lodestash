import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import {
  DESKTOP_DIR,
  LICENSE_FILE,
  PACKAGES,
  REPO,
  SIGN_ENV,
  STAGE_DIR,
  TAURI_CLI,
  WEB_DIR,
  bundleOverlay,
  portableFiles,
  releaseArtifacts,
  releaseBinaries,
  releaseSteps,
  sidecarStagePath,
  signCommandFrom,
  versionProblems,
} from "./release.mjs";
import { ABOUT_CONFIG, NOTICES_FILE } from "./notices.mjs";

const readJson = (file) => JSON.parse(readFileSync(file, "utf8"));
const tauriConf = () => readJson(path.join(DESKTOP_DIR, "tauri.conf.json"));

test("on Windows a release builds the UI, checks the licences, builds the MCP server, then tauri build", () => {
  const [web, about, mcp, tauri, ...rest] = releaseSteps("win32", { node: "node" });
  assert.deepEqual(rest, [], "four steps, nothing else");
  assert.deepEqual([web.cmd, web.args, web.cwd], ["cmd.exe", ["/c", "bun", "run", "build"], WEB_DIR]);

  assert.equal(about.cmd, "cargo");
  assert.deepEqual(about.args.slice(0, 2), ["about", "generate"]);
  assert.ok(about.args.includes("--fail"), "an unresolved licence fails the release");
  assert.equal(about.args[about.args.indexOf("-c") + 1], ABOUT_CONFIG);
  assert.equal(about.args[about.args.indexOf("-o") + 1], path.join(STAGE_DIR, "about.json"));

  assert.deepEqual([mcp.cmd, mcp.args, mcp.cwd], ["cargo", ["build", "--release", "-p", "lodestash-mcp"], REPO]);

  assert.equal(tauri.cmd, "node");
  assert.equal(tauri.cwd, DESKTOP_DIR, "tauri build runs beside tauri.conf.json");
  assert.deepEqual(tauri.args.slice(0, 2), [TAURI_CLI, "build"]);
  assert.equal(tauri.args[tauri.args.indexOf("--config") + 1], path.join(STAGE_DIR, "tauri.release.conf.json"));
});

test("elsewhere a release is the UI and both binaries in one cargo build, as before 1.0", () => {
  const [web, cargo, ...rest] = releaseSteps("linux");
  assert.deepEqual(rest, [], "two steps, nothing else");
  assert.deepEqual([web.cmd, web.args, web.cwd], ["bun", ["run", "build"], WEB_DIR]);
  assert.equal(cargo.cmd, "cargo");
  assert.equal(cargo.cwd, REPO);
  assert.deepEqual(cargo.args, ["build", "--release", "-p", "lodestash-desktop", "-p", "lodestash-mcp"]);
});

test("the binaries land side by side in <target>/release", () => {
  assert.deepEqual(PACKAGES, ["lodestash-desktop", "lodestash-mcp"]);
  const target = path.join("x", "target");
  assert.deepEqual(releaseBinaries(target, "win32"), [
    path.join(target, "release", "lodestash-desktop.exe"),
    path.join(target, "release", "lodestash-mcp.exe"),
  ]);
  assert.deepEqual(releaseBinaries(target, "linux"), [
    path.join(target, "release", "lodestash-desktop"),
    path.join(target, "release", "lodestash-mcp"),
  ]);
});

test("the MCP server is staged under the name tauri's externalBin resolves for the host triple", () => {
  const triple = "x86_64-pc-windows-msvc";
  assert.equal(sidecarStagePath(triple, "win32"), path.join(STAGE_DIR, `lodestash-mcp-${triple}.exe`));
  const overlay = bundleOverlay();
  // externalBin is relative to tauri.conf.json; the bundler appends -<triple>[.exe] itself.
  const [bin] = overlay.bundle.externalBin;
  assert.equal(path.join(DESKTOP_DIR, `${bin}-${triple}.exe`), sidecarStagePath(triple, "win32"));
});

test("the overlay ships LICENSE.txt and the notices beside the app, and nothing else", () => {
  const { resources, externalBin } = bundleOverlay().bundle;
  assert.deepEqual(externalBin, ["release-stage/lodestash-mcp"]);
  assert.deepEqual(resources, {
    [`release-stage/${LICENSE_FILE}`]: LICENSE_FILE,
    [`release-stage/${NOTICES_FILE}`]: NOTICES_FILE,
  });
  for (const from of Object.keys(resources)) {
    assert.equal(path.join(DESKTOP_DIR, from), path.join(STAGE_DIR, path.basename(from)), "staged by release.mjs");
  }
});

test("a sign command comes only from the environment, and unset signs nothing", () => {
  assert.equal(SIGN_ENV, "LODESTASH_SIGN_COMMAND");
  assert.equal(signCommandFrom({}), null);
  assert.equal(signCommandFrom({ [SIGN_ENV]: "   " }), null, "blank is unset");
  assert.equal(bundleOverlay({ signCommand: null }).bundle.windows, undefined);
  const cmd = 'signtool sign /fd SHA256 /a "%1"';
  assert.equal(signCommandFrom({ [SIGN_ENV]: ` ${cmd} ` }), cmd);
  assert.deepEqual(bundleOverlay({ signCommand: cmd }).bundle.windows, { signCommand: cmd });
  assert.equal(tauriConf().bundle.windows.signCommand, undefined, "the committed config signs nothing");
});

test("the deliverables are named after the product and the one version", () => {
  const target = path.join("x", "target");
  const { installer, zip } = releaseArtifacts(target, "1.0.0");
  assert.equal(installer, path.join(target, "release", "bundle", "nsis", "Lodestash_1.0.0_x64-setup.exe"));
  assert.equal(zip, path.join(target, "release", "bundle", "portable", "Lodestash_1.0.0_x64_portable.zip"));
  const triple = "x86_64-pc-windows-msvc";
  const files = portableFiles(target, triple);
  assert.deepEqual(
    files.map(([, name]) => name),
    ["lodestash-desktop.exe", "lodestash-mcp.exe", "LICENSE.txt", "THIRD-PARTY-NOTICES.txt"],
  );
  // The copies the installer took (and a sign command signed): the app in place, the MCP server staged.
  assert.equal(files[0][0], path.join(target, "release", "lodestash-desktop.exe"));
  assert.equal(files[1][0], sidecarStagePath(triple, "win32"));
});

test("one version: Cargo's, which tauri.conf.json leaves to Cargo and web/package.json repeats", () => {
  assert.deepEqual(versionProblems({ cargo: "1.0.0", web: "1.0.0", tauri: undefined }), []);
  assert.equal(versionProblems({ cargo: "1.0.0", web: "0.1.0", tauri: undefined }).length, 1);
  assert.equal(versionProblems({ cargo: "1.0.0", web: "1.0.0", tauri: "1.0.0" }).length, 1, "even an agreeing copy");
  assert.equal(versionProblems({ cargo: undefined, web: "1.0.0", tauri: undefined }).length, 2);

  const cargo = /\[workspace\.package\]\r?\nversion = "([^"]+)"/.exec(readFileSync(path.join(REPO, "Cargo.toml"), "utf8"))?.[1];
  assert.equal(cargo, "1.0.0", "ADR-0039: 1.0.0");
  assert.deepEqual(
    versionProblems({ cargo, web: readJson(path.join(WEB_DIR, "package.json")).version, tauri: tauriConf().version }),
    [],
  );
});

test("the bundle keeps the app's file name, which is how lodestash-mcp finds it", () => {
  const conf = tauriConf();
  assert.equal(conf.mainBinaryName, "lodestash-desktop");
  const launch = readFileSync(path.join(REPO, "crates", "lodestash-mcp", "src", "launch.rs"), "utf8");
  assert.ok(launch.includes(`"${conf.mainBinaryName}.exe"`), "launch.rs looks for lodestash-desktop.exe");
  const boot = readFileSync(path.join(DESKTOP_DIR, "src", "boot.rs"), "utf8");
  assert.ok(boot.includes(`"${PACKAGES[1]}.exe"`), "the app looks for lodestash-mcp.exe beside itself");
});

test("the bundle is a per-user NSIS installer with the publisher, the licence and the hooks", () => {
  const { bundle } = tauriConf();
  assert.deepEqual(bundle.targets, ["nsis"]);
  assert.equal(bundle.windows.nsis.installMode, "currentUser", "no admin rights");
  assert.equal(bundle.windows.nsis.installerHooks, "nsis/hooks.nsh");
  assert.equal(bundle.licenseFile, "../../LICENSE");
  for (const key of ["publisher", "copyright", "shortDescription", "homepage"]) {
    assert.ok(bundle[key], `bundle.${key}`);
  }
  assert.ok(bundle.icon.includes("icons/icon.ico"));
  assert.equal(bundle.externalBin, undefined, "staged files are the release overlay's: tauri-build checks them on every compile");
  assert.equal(bundle.resources, undefined);
});

test("the Tauri CLI is pinned to an exact version at the root", () => {
  const pkg = readJson(path.join(REPO, "package.json"));
  assert.match(pkg.devDependencies["@tauri-apps/cli"], /^\d+\.\d+\.\d+$/);
  assert.equal(TAURI_CLI, path.join(REPO, "node_modules", "@tauri-apps", "cli", "tauri.js"));
});

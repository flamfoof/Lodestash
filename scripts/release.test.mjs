import { test } from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { PACKAGES, REPO, WEB_DIR, releaseBinaries, releaseSteps } from "./release.mjs";

test("a release builds the web UI first, then the app and the MCP server in one cargo build", () => {
  const [web, cargo, ...rest] = releaseSteps("linux");
  assert.deepEqual(rest, [], "two steps, nothing else");
  assert.deepEqual([web.cmd, web.args, web.cwd], ["bun", ["run", "build"], WEB_DIR]);
  assert.equal(cargo.cmd, "cargo");
  assert.equal(cargo.cwd, REPO);
  assert.deepEqual(cargo.args, ["build", "--release", "-p", "lodestash-desktop", "-p", "lodestash-mcp"]);
});

test("on Windows Bun goes through cmd.exe; cargo does not", () => {
  const [web, cargo] = releaseSteps("win32");
  assert.deepEqual([web.cmd, web.args], ["cmd.exe", ["/c", "bun", "run", "build"]]);
  assert.equal(cargo.cmd, "cargo");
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

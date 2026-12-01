// The uninstaller's data rule, checked without running an installer (the clean-VM run is the
// owner's, KANBAN R7): `crates/lodestash-desktop/nsis/hooks.nsh` is read as text and held to the
// engine's own paths and credential names, and to the variables of the pinned Tauri CLI's
// installer template it is inserted into.
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { DESKTOP_DIR, REPO } from "./release.mjs";

const HOOKS = path.join(DESKTOP_DIR, "nsis", "hooks.nsh");
const ENGINE = path.join(REPO, "crates", "lodestash-engine", "src");

/** The hooks file as NSIS sees it: comments gone, `!define`s substituted, trimmed lines. */
function hooks() {
  const raw = readFileSync(HOOKS, "utf8").split(/\r?\n/);
  const defines = new Map();
  for (const line of raw) {
    const m = /^!define\s+(\w+)\s+(?:"([^"]*)"|(\S+))/.exec(line.trim());
    if (m) defines.set(m[1], m[2] ?? m[3]);
  }
  const subst = (line) => line.replace(/\$\{(\w+)\}/g, (all, name) => defines.get(name) ?? all);
  const lines = raw.map((l) => l.trim()).filter((l) => l !== "" && !l.startsWith(";"));
  return { defines, lines: lines.map(subst) };
}

/** The body of one `!macro NAME` … `!macroend`. */
function macro(lines, name) {
  const start = lines.indexOf(`!macro ${name}`);
  assert.notEqual(start, -1, `hooks.nsh defines ${name}`);
  const end = lines.indexOf("!macroend", start);
  return lines.slice(start + 1, end);
}

/** Lines that delete something, anywhere in the file. */
const destructive = (lines) => lines.filter((l) => /^(RmDir|Delete|DeleteRegKey|DeleteRegValue)\b|CredDeleteW/i.test(l));

test("the person's data goes only when they tick the box, and never on an update's uninstall", () => {
  const body = macro(hooks().lines, "NSIS_HOOK_POSTUNINSTALL");
  assert.equal(body[0], "${If} $DeleteAppDataCheckboxState = 1");
  assert.equal(body[1], "${AndIf} $UpdateMode <> 1");
  assert.equal(body.at(-1), "${EndIf}");
  assert.equal(body.filter((l) => l.startsWith("${If}")).length, 1, "one condition, no nested escape");
  assert.equal(body.filter((l) => l.startsWith("${OrIf}")).length, 0, "no way around the box");
  // Everything destructive in the file is inside that block.
  const all = destructive(hooks().lines);
  assert.deepEqual(all, destructive(body.slice(2, -1)));
});

test("it removes exactly Lodestash's two folders of the current user, and its two credentials", () => {
  const body = macro(hooks().lines, "NSIS_HOOK_POSTUNINSTALL");
  assert.ok(body.includes("SetShellVarContext current"), "the person's own APPDATA, not All Users'");
  assert.ok(
    body.indexOf("SetShellVarContext current") < body.findIndex((l) => l.startsWith("RmDir")),
    "the context is set before the first removal",
  );
  const removed = body.filter((l) => l.startsWith("RmDir"));
  assert.deepEqual(removed, ['RmDir /r "$APPDATA\\Lodestash"', 'RmDir /r "$LOCALAPPDATA\\Lodestash"']);

  const creds = body
    .filter((l) => l.includes("CredDeleteW"))
    .map((l) => /CredDeleteW\(w "([^"]+)", i (\d+), i 0\)/.exec(l));
  assert.ok(creds.every(Boolean), "each CredDeleteW call is well-formed");
  assert.deepEqual(creds.map((m) => m[2]), ["1", "1"], "CRED_TYPE_GENERIC, what `keyring` writes");
  assert.deepEqual(new Set(creds.map((m) => m[1])), new Set(engineCredentialTargets()));
});

test("the folders are the ones the engine writes", () => {
  // Roaming (dirs::data_dir / config_dir): the catalog, config.json, models, runtime.
  const paths = readFileSync(path.join(ENGINE, "paths.rs"), "utf8");
  assert.match(paths, /dirs::data_dir\(\)\?\.join\("Lodestash"\)\.join\("catalog\.db"\)/);
  assert.match(paths, /dirs::cache_dir\(\)\.map\(\|d\| d\.join\("Lodestash"\)\.join\("thumbs"\)\)/);
  assert.match(readFileSync(path.join(ENGINE, "config.rs"), "utf8"), /dirs::config_dir\(\)\?\.join\("Lodestash"\)/);
  const models = readFileSync(path.join(ENGINE, "models.rs"), "utf8");
  assert.match(models, /\.join\("Lodestash"\)\.join\("models"\)/);
  assert.match(models, /dirs::data_dir\(\)\?\.join\("Lodestash"\)\.join\("runtime"\)/);
  // Local: engine.json, and the log files (lodestash-log, release review M8).
  const handshake = readFileSync(path.join(REPO, "crates", "lodestash-api", "src", "handshake.rs"), "utf8");
  assert.match(handshake, /dirs::data_local_dir\(\)\?/);
  const logs = readFileSync(path.join(REPO, "crates", "lodestash-log", "src", "lib.rs"), "utf8");
  assert.match(logs, /dirs::data_local_dir\(\)/);
  assert.match(logs, /local_data\?\.join\("Lodestash"\)\.join\("logs"\)/);
  assert.equal(hooks().defines.get("LODESTASH_DATA_DIR"), "Lodestash");
});

/** `keyring`'s Windows target for each `OsCredential`: "<user>.<service>" (keyring 3, windows.rs). */
function engineCredentialTargets() {
  const secrets = readFileSync(path.join(ENGINE, "secrets.rs"), "utf8");
  const service = /keyring::Entry::new\("([^"]+)", self\.user\)/.exec(secrets)?.[1];
  assert.equal(service, "Lodestash", "secrets.rs names its service");
  const users = [...secrets.matchAll(/OsCredential\s*=\s*OsCredential\s*\{\s*user:\s*"([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(users.sort(), ["api_key", "mcp_http_token"]);
  const lock = readFileSync(path.join(REPO, "Cargo.lock"), "utf8");
  assert.match(lock, /name = "keyring"\r?\nversion = "3\./, "keyring 3's target format");
  return users.map((u) => `${u}.${service}`);
}

test("the MCP server's exe is checked for, as the app's is, before it is replaced or removed", () => {
  const { lines } = hooks();
  for (const name of ["NSIS_HOOK_PREINSTALL", "NSIS_HOOK_PREUNINSTALL"]) {
    assert.deepEqual(macro(lines, name), ['!insertmacro CheckIfAppIsRunning "$INSTDIR\\lodestash-mcp.exe" "Lodestash MCP server"']);
  }
});

test("the variables and macros it uses are the pinned Tauri CLI's", (t) => {
  const dir = path.join(REPO, "node_modules", "@tauri-apps", "cli-win32-x64-msvc");
  const binary = existsSync(dir) ? readdirSync(dir).find((f) => f.endsWith(".node")) : undefined;
  if (!binary) return t.skip("the Windows Tauri CLI is not installed (bun run setup)");
  const template = readFileSync(path.join(dir, binary)).toString("latin1");
  for (const needle of [
    "Var DeleteAppDataCheckboxState",
    "Var UpdateMode",
    "!macro CheckIfAppIsRunning executablePath productName",
    "!insertmacro NSIS_HOOK_POSTUNINSTALL",
    "!insertmacro NSIS_HOOK_PREUNINSTALL",
    "!insertmacro NSIS_HOOK_PREINSTALL",
    // The template's own box removes only the identifier's folders: why the hook exists.
    'RmDir /r "$APPDATA\\${BUNDLEID}"',
  ]) {
    assert.ok(template.includes(needle), `the template has ${needle}`);
  }
  // The checkbox starts unticked: created without BS_CHECKED / BM_SETCHECK.
  const show = template.slice(template.indexOf("Function un.ConfirmShow"), template.indexOf("Function un.ConfirmLeave"));
  assert.ok(show.length > 0 && !/BM_SETCHECK|BST_CHECKED/.test(show), "Delete the application data starts unticked");
});

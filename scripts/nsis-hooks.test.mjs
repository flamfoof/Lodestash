// The uninstaller's data rule, checked without running an installer (the clean-VM run is the
// owner's, KANBAN R7): `crates/lodestash-desktop/nsis/hooks.nsh` is read as text and held to the
// engine's own paths and credential names, and to the variables of the pinned Tauri CLI's
// installer template it is inserted into.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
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
  const start = lines.findIndex((l) => l === `!macro ${name}` || l.startsWith(`!macro ${name} `));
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
  // Everything destructive in the file is inside that block — or in the one helper macro, which is
  // inserted there and nowhere else.
  const { lines } = hooks();
  const helper = macro(lines, "LODESTASH_DELETE_CREDENTIALS");
  const outside = lines.filter((l) => !helper.includes(l));
  assert.deepEqual(destructive(outside), destructive(body.slice(2, -1)));
  const inserts = lines.filter((l) => l.startsWith("!insertmacro LODESTASH_DELETE_CREDENTIALS"));
  assert.equal(inserts.length, 1, "inserted once");
  assert.ok(body.slice(2, -1).includes(inserts[0]), "inside the box's block");
});

test("each agent destination's own token goes too: every credential the engine names that way, and no other (ADR-0044)", () => {
  const { lines } = hooks();
  const body = macro(lines, "NSIS_HOOK_POSTUNINSTALL");
  const insert = body.find((l) => l.startsWith("!insertmacro LODESTASH_DELETE_CREDENTIALS"));
  const [, prefix, suffix] = /^!insertmacro LODESTASH_DELETE_CREDENTIALS "([^"]+)" "([^"]+)"$/.exec(insert ?? "") ?? [];
  const secrets = readFileSync(path.join(ENGINE, "secrets.rs"), "utf8");
  const engine = /pub const DESTINATION_TOKEN_PREFIX: &str = "([^"]+)";/.exec(secrets)?.[1];
  assert.ok(engine, "secrets.rs names the prefix");
  assert.match(secrets, /keyring::Entry::new\(&self\.service, &format!\("\{DESTINATION_TOKEN_PREFIX\}\{name\}"\)\)/, "user = prefix + id");
  assert.match(secrets, /service: "Lodestash"\.into\(\)/, "under the app's service");
  // keyring 3's target "<user>.<service>": "<prefix><id>.Lodestash".
  assert.equal(prefix, engine);
  assert.equal(suffix, ".Lodestash");
  // The id has no "." (DestinationId: A-Z a-z 0-9 - _), so prefix…suffix names nothing else of the app's.
  const ops = readFileSync(path.join(REPO, "crates", "lodestash-protocol", "src", "ops.rs"), "utf8");
  assert.match(ops, /b\.is_ascii_alphanumeric\(\) \|\| b == b'-' \|\| b == b'_'/);
  // The helper lists by the prefix and deletes only a generic credential that also has the suffix.
  const helper = macro(lines, "LODESTASH_DELETE_CREDENTIALS");
  assert.ok(helper.some((l) => l.includes(`CredEnumerateW(w "\${PREFIX}*"`)), "listed by the prefix");
  const check = helper.findIndex((l) => l === '${If} $4 == "${SUFFIX}"');
  const del = helper.findIndex((l) => l.includes("CredDeleteW"));
  assert.ok(check !== -1 && check < del, "the suffix is checked before the delete");
  assert.match(helper[del], /CredDeleteW\(w r9, i 1, i 0\)/, "CRED_TYPE_GENERIC");
  assert.ok(helper.some((l) => l.includes("CredFree(p r2)")), "the list is freed");
  assert.equal(helper.filter((l) => /^Push \$\d$/.test(l)).length, 10);
  assert.equal(helper.filter((l) => /^Pop \$\d$/.test(l)).length, 10);
});

/** NSIS as the release bundles it (tauri's cache of it), or none. */
function makensis() {
  const local = process.env.LOCALAPPDATA;
  const exe = local ? path.join(local, "tauri", "NSIS", "makensis.exe") : "";
  return process.platform === "win32" && exe && existsSync(exe) ? exe : null;
}

/**
 * Credentials through PowerShell's own P/Invoke of advapi32: write each of `make` (target → a
 * secret), then answer which of `ask` exist. Only this test's own targets are ever named.
 */
function credentials({ make = [], ask = [], remove = [] }) {
  const ps = `
Add-Type -Namespace R14 -Name Cred -MemberDefinition @'
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
public struct CREDENTIAL { public int Flags; public int Type; public string TargetName; public string Comment; public long LastWritten; public int CredentialBlobSize; public System.IntPtr CredentialBlob; public int Persist; public int AttributeCount; public System.IntPtr Attributes; public string TargetAlias; public string UserName; }
[System.Runtime.InteropServices.DllImport("advapi32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)]
public static extern bool CredWriteW(ref CREDENTIAL c, int flags);
[System.Runtime.InteropServices.DllImport("advapi32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)]
public static extern bool CredReadW(string target, int type, int flags, out System.IntPtr c);
[System.Runtime.InteropServices.DllImport("advapi32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)]
public static extern bool CredDeleteW(string target, int type, int flags);
[System.Runtime.InteropServices.DllImport("advapi32.dll")]
public static extern void CredFree(System.IntPtr p);
'@
foreach ($t in @(${make.map((t) => `'${t}'`).join(",")})) {
  $b = [System.Text.Encoding]::Unicode.GetBytes('secret')
  $p = [System.Runtime.InteropServices.Marshal]::AllocHGlobal($b.Length)
  [System.Runtime.InteropServices.Marshal]::Copy($b, 0, $p, $b.Length)
  $c = New-Object R14.Cred+CREDENTIAL
  $c.Type = 1; $c.TargetName = $t; $c.CredentialBlobSize = $b.Length; $c.CredentialBlob = $p; $c.Persist = 2; $c.UserName = 'r14-test'
  if (-not [R14.Cred]::CredWriteW([ref]$c, 0)) { throw "CredWriteW $t" }
  [System.Runtime.InteropServices.Marshal]::FreeHGlobal($p)
}
foreach ($t in @(${remove.map((t) => `'${t}'`).join(",")})) { [void][R14.Cred]::CredDeleteW($t, 1, 0) }
foreach ($t in @(${ask.map((t) => `'${t}'`).join(",")})) {
  $out = [System.IntPtr]::Zero
  if ([R14.Cred]::CredReadW($t, 1, 0, [ref]$out)) { [R14.Cred]::CredFree($out); "present $t" } else { "absent $t" }
}
`;
  return execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", ps], { encoding: "utf8" })
    .split(/\r?\n/)
    .filter(Boolean);
}

test("built and run, the helper deletes exactly the credentials it names — on test credentials of its own", (t) => {
  const nsis = makensis();
  if (!nsis) return t.skip("no NSIS here (Windows, with tauri's NSIS cache)");
  const tag = `lodestash_r14_test_${process.pid}.`;
  const doomed = [`${tag}d1.LodestashTest`, `${tag}a-Z_9.LodestashTest`];
  const kept = [`${tag}d2.SomethingElse`, `other_${process.pid}.d3.LodestashTest`];
  const dir = mkdtempSync(path.join(os.tmpdir(), "lodestash-nsis-"));
  try {
    credentials({ make: [...doomed, ...kept] });
    const script = path.join(dir, "helper.nsi");
    writeFileSync(
      script,
      [
        "Unicode true",
        "RequestExecutionLevel user",
        "SilentInstall silent",
        `OutFile "${path.join(dir, "helper.exe")}"`,
        '!include "LogicLib.nsh"',
        `!include "${HOOKS}"`,
        "Section",
        `  !insertmacro LODESTASH_DELETE_CREDENTIALS "${tag}" ".LodestashTest"`,
        "SectionEnd",
      ].join("\r\n"),
    );
    execFileSync(nsis, ["/V2", script], { encoding: "utf8" });
    execFileSync(path.join(dir, "helper.exe"), ["/S"], { timeout: 20_000 });
    const after = credentials({ ask: [...doomed, ...kept] });
    assert.deepEqual(after, [...doomed.map((d) => `absent ${d}`), ...kept.map((k) => `present ${k}`)]);
  } finally {
    credentials({ remove: [...doomed, ...kept] });
    rmSync(dir, { recursive: true, force: true });
  }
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
  // Local: engine.json, and the log files (lodestash-log, release review M8). Where engine.json
  // is has one home, lodestash-protocol, for the app that writes it and the MCP server that reads
  // it (KANBAN R25): neither restates the rule, so neither can drift from it or from this hook.
  const handshake = readFileSync(path.join(REPO, "crates", "lodestash-protocol", "src", "handshake.rs"), "utf8");
  assert.match(handshake, /dirs::data_local_dir\(\)\?/);
  assert.match(handshake, /dir\.join\(app\)\.join\("engine\.json"\)/);
  for (const user of [["lodestash-api", "src", "handshake.rs"], ["lodestash-mcp", "src", "launch.rs"]]) {
    const source = readFileSync(path.join(REPO, "crates", ...user), "utf8");
    assert.doesNotMatch(source, /dirs::data(_local)?_dir/, `${user[0]} restates where engine.json is`);
  }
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

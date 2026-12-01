import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentDestination, AgentTool, McpServerStatus } from "../../api/generated";
import McpCard from "./McpCard.svelte";
import { agentToolLine, agentToolsCount, bytesSummary, destinationEdit, destinationTokenLine, mcpHostCommands, mcpLine, mcpPill, mcpPort, mcpTokenHome, readOnlyPreset, readOnlyToast, readOnlyUnavailable, vocabularyLine } from "./settings";

let app: ReturnType<typeof mount> | null = null;
let root: HTMLElement;

beforeEach(() => {
  root = document.createElement("div");
  document.body.appendChild(root);
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const LISTENING: McpServerStatus = { enabled: true, port: 4319, state: "listening", endpoint: "http://127.0.0.1:4319/mcp", error: null, token_kept: true };
const TOKEN = "lode-mcp-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

function render(props: Record<string, unknown> = {}) {
  const h = { ontoggle: vi.fn(), onport: vi.fn(), onreveal: vi.fn(), onhide: vi.fn(), oncopy: vi.fn(), oncopytoken: vi.fn(), onregenerate: vi.fn() };
  app = mount(McpCard, { target: root, props: { enabled: true, status: LISTENING, ...h, ...props } });
  flushSync();
  return h;
}

const card = () => root.querySelector<HTMLElement>('[data-settings="mcp"]')!;
const press = (label: string) => [...card().querySelectorAll<HTMLButtonElement>("button")].find((b) => b.getAttribute("aria-label") === label || b.textContent?.trim() === label)!.click();

describe("MCP card (UI-SPEC §11.5)", () => {
  it("the pill and the line say what the server is doing, in words and a glyph", () => {
    expect(mcpPill(LISTENING)).toEqual({ label: "● listening · 127.0.0.1:4319", tone: "on" });
    expect(mcpPill({ state: "off", port: 4319 })).toEqual({ label: "○ offline", tone: "off" });
    expect(mcpPill({ state: "failed", port: 4319 }).tone).toBe("danger");
    expect(mcpPill({ state: "starting", port: 5000 }).label).toBe("◌ starting · 127.0.0.1:5000");
    expect(mcpLine({ ...LISTENING, state: "failed", error: "it stopped (exit code: 1): address in use" })).toContain("address in use");
    expect(mcpLine({ ...LISTENING, state: "unavailable", error: "lodestash-mcp.exe is not installed beside the app" })).toContain("not installed");
    // It stopped by itself: the engine tries again after a wait, and the card says which try.
    const restarting = { ...LISTENING, state: "restarting" as const, error: "it stopped (exit code: 1): address in use", restart: { attempt: 2, max_attempts: 5, in_ms: 1500 } };
    expect(mcpPill(restarting)).toEqual({ label: "↻ restarting", tone: "warning" });
    expect(mcpLine(restarting)).toBe("Not running: it stopped (exit code: 1): address in use. Starting it again in 2 s (try 2 of 5)…");
    expect(mcpLine({ ...LISTENING, state: "starting", restart: { attempt: 3, max_attempts: 5, in_ms: null } })).toBe("Starting on port 4319… (try 3 of 5)");
    expect(mcpLine({ ...LISTENING, state: "starting" })).toBe("Starting on port 4319…");
    expect(mcpTokenHome(false)).toContain("this run only");
  });

  it("a port is a whole number from 1024 to 65535, as the engine says", () => {
    expect(mcpPort("4319")).toBe(4319);
    for (const bad of ["", "80", "0", "65536", "43.5", "abc"]) expect(mcpPort(bad)).toBeNull();
  });

  it("the host commands carry the endpoint and read the token from the environment, never the token", () => {
    const commands = mcpHostCommands(LISTENING.endpoint);
    expect(commands.map((c) => c.host)).toEqual(["Claude Code", "Codex"]);
    for (const { command } of commands) {
      expect(command).toContain("http://127.0.0.1:4319/mcp");
      expect(command).toContain("LODESTASH_MCP_TOKEN");
    }
  });

  it("the token is hidden until Show, and Copy and Regenerate are intents the screen carries out", () => {
    const h = render();
    expect(card().querySelector("[data-mcp-state]")!.textContent).toBe("● listening · 127.0.0.1:4319");
    expect(card().textContent).not.toContain("lode-mcp-");
    expect(card().textContent).toContain("credential store");
    press("Show");
    expect(h.onreveal).toHaveBeenCalled();
    press("Copy the MCP access token");
    expect(h.oncopytoken).toHaveBeenCalled();
    press("↻ Regenerate");
    expect(h.onregenerate).toHaveBeenCalled();
    press("Copy the MCP endpoint");
    expect(h.oncopy).toHaveBeenCalledWith("http://127.0.0.1:4319/mcp", "the MCP endpoint");
    // Nothing in the card registers a host: every command is only offered for copying.
    press("Copy the Codex command");
    expect(h.oncopy).toHaveBeenLastCalledWith(expect.stringContaining("codex mcp add"), "the Codex command");
  });

  it("a revealed token is shown, with Hide; the commands still never carry it", () => {
    const h = render({ token: TOKEN });
    expect(card().textContent).toContain(TOKEN);
    const commands = [...card().querySelectorAll<HTMLElement>(".value")].filter((v) => v.textContent?.includes("mcp add"));
    expect(commands).toHaveLength(2);
    for (const c of commands) expect(c.textContent).not.toContain(TOKEN);
    press("Hide");
    expect(h.onhide).toHaveBeenCalled();
  });

  it("switched off, it shows the switch and the port, and no endpoint or token; the switch and the port are intents", () => {
    const h = render({ enabled: false, status: { ...LISTENING, enabled: false, state: "off" } });
    expect(card().textContent).not.toContain("ACCESS TOKEN");
    expect(card().querySelector("[data-mcp-state]")!.textContent).toBe("○ offline");
    card().querySelector<HTMLButtonElement>('[aria-labelledby="set-mcp"]')!.click();
    expect(h.ontoggle).toHaveBeenCalledWith(true);
    const port = card().querySelector<HTMLInputElement>("input")!;
    port.value = "4320";
    port.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    card().querySelector("form")!.requestSubmit();
    expect(h.onport).toHaveBeenCalledWith(4320);
  });

  it("a refused port is said and not sent", () => {
    const h = render();
    const port = card().querySelector<HTMLInputElement>("input")!;
    port.value = "80";
    port.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    expect(card().textContent).toContain("Choose a port from 1024 to 65535");
    card().querySelector("form")!.requestSubmit();
    expect(h.onport).not.toHaveBeenCalled();
  });

  it("ALLOWED ACTIONS: one switch per tool as the engine lists them, shown with the server off, each an intent", () => {
    const tools: AgentTool[] = [
      { name: "get_server_info", summary: "What this server is.", effect: "read", enabled: true },
      { name: "export_asset", summary: "Copy assets to a folder.", effect: "gated", enabled: false },
    ];
    const h = { ontool: vi.fn() };
    render({ enabled: false, status: { ...LISTENING, enabled: false, state: "off" }, tools, ...h });
    const rows = [...card().querySelectorAll<HTMLButtonElement>("[data-mcp-tool]")];
    expect(rows.map((r) => [r.dataset.mcpTool, r.getAttribute("aria-checked")])).toEqual([
      ["get_server_info", "true"],
      ["export_asset", "false"],
    ]);
    expect(card().textContent).toContain("ALLOWED ACTIONS");
    expect(card().textContent).toContain("· 1 of 2 on");
    expect(card().textContent).toContain("Copy assets to a folder. · waits for your approval");
    rows[1].click();
    expect(h.ontool).toHaveBeenCalledWith("export_asset", true);
    rows[0].click();
    expect(h.ontool).toHaveBeenCalledWith("get_server_info", false);
  });

  it("a tool whose switch is being saved cannot be flipped again; before the list is read, it says so", () => {
    const tools: AgentTool[] = [{ name: "search_assets", summary: "Search.", effect: "read", enabled: true }];
    render({ tools, toolsBusy: ["search_assets"] });
    expect(card().querySelector<HTMLButtonElement>('[data-mcp-tool="search_assets"]')!.disabled).toBe(true);
    if (app) unmount(app);
    render({ tools: null });
    expect(card().textContent).toContain("Reading the tools");
    expect(agentToolLine({ summary: "Tag it.", effect: "write" })).toBe("Tag it. · changes the library");
    expect(agentToolsCount([])).toBe("· 0 of 0 on");
  });

  it("Read-only (R14): what writes is the catalog's effect; it switches those off, never a read on, and is inert once they are off", () => {
    const tools: AgentTool[] = [
      { name: "get_server_info", summary: "What this server is.", effect: "read", enabled: true },
      { name: "get_asset_preview", summary: "A preview.", effect: "read", enabled: false },
      { name: "tag_assets", summary: "Tag.", effect: "write", enabled: true },
      { name: "identify_asset", summary: "Appraise.", effect: "job", enabled: true },
      { name: "export_asset", summary: "Copy out.", effect: "gated", enabled: false },
    ];
    // The person had switched a read off: it stays off, and Undo gets exactly that list back.
    expect(readOnlyPreset(tools, ["get_asset_preview", "export_asset", "retired_tool"])).toEqual({
      disabled: ["get_asset_preview", "export_asset", "retired_tool", "tag_assets", "identify_asset"],
      before: ["get_asset_preview", "export_asset", "retired_tool"],
      switched: 2,
    });
    const after = tools.map((t) => ({ ...t, enabled: t.effect === "read" && t.enabled }));
    expect(readOnlyPreset(after, [])).toBeNull();
    expect(readOnlyUnavailable(after)).toBe("Every tool that changes the library is already off");
    expect(readOnlyUnavailable(tools)).toBeUndefined();
    expect(readOnlyToast(2)).toBe("Read-only — switched off 2 tools that change the library; reads stay as they were");

    const h = { onreadonly: vi.fn() };
    render({ tools, ...h });
    const preset = card().querySelector<HTMLButtonElement>("[data-mcp-readonly]")!;
    expect(preset.textContent?.trim()).toBe("◇ Read-only");
    preset.click();
    expect(h.onreadonly).toHaveBeenCalledTimes(1);
    if (app) unmount(app);
    render({ tools: after, ...h });
    const inert = card().querySelector<HTMLButtonElement>("[data-mcp-readonly]")!;
    expect(inert.getAttribute("aria-disabled")).toBe("true");
    expect(inert.title).toBe("Every tool that changes the library is already off");
    inert.click();
    expect(h.onreadonly).toHaveBeenCalledTimes(1);
  });

  it("a destination's own token (ADR-0043): none with + Own token, or dots until Show — the token only as the screen hands it over; each button an intent", () => {
    const h = { ondestinationtoken: vi.fn() };
    const OWN: AgentDestination = { ...CODEX_FOR_TOKEN, own_token: true };
    render({ destinations: [CODEX_FOR_TOKEN, { ...OWN, id: "d2", name: "Claude Code" }], released: [], bytesOn: false, ...h });
    const none = card().querySelector<HTMLElement>("[data-mcp-destination-token='d1']")!;
    expect(none.textContent).toContain("none — uses the server's token");
    expect(none.textContent).toContain(destinationTokenLine(false));
    // Live with the master switch off: a host's access can be taken away whatever its bytes.
    const create = none.querySelector<HTMLButtonElement>("[data-mcp-token-create]")!;
    expect(create.disabled).toBe(false);
    create.click();
    expect(h.ondestinationtoken).toHaveBeenLastCalledWith(CODEX_FOR_TOKEN, "create");
    const own = card().querySelector<HTMLElement>("[data-mcp-destination-token='d2']")!;
    expect(own.textContent).toContain("•".repeat(24));
    expect(own.textContent).not.toContain("lode-dst-");
    for (const [label, action] of [["Show", "reveal"], ["Copy the access token of Claude Code", "copy"], ["↻ Regenerate", "regenerate"], ["Revoke the access token of Claude Code", "revoke"]] as const) {
      [...own.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.getAttribute("aria-label") === label || b.textContent?.trim() === label)!.click();
      expect(h.ondestinationtoken).toHaveBeenLastCalledWith({ ...OWN, id: "d2", name: "Claude Code" }, action);
    }
    if (app) unmount(app);
    const shown = "lode-dst-" + "a".repeat(64);
    render({ destinations: [{ ...OWN, id: "d2" }], released: [], bytesOn: true, destinationTokens: { d2: shown }, ...h });
    expect(card().textContent).toContain(shown);
    press("Hide");
    expect(h.ondestinationtoken).toHaveBeenLastCalledWith({ ...OWN, id: "d2" }, "hide");
    // A blank destination not yet stored has no token row.
    if (app) unmount(app);
    render({ destinations: [], released: [], bytesOn: true });
    expect(card().querySelector("[data-mcp-destination-token]")).toBeNull();
  });

  const CODEX_FOR_TOKEN: AgentDestination = { id: "d1", name: "Codex", remote: false, visual_bytes: true, audio_bytes: false, carried_over: false, own_token: false };

  it("AGENT VOCABULARY comes after ALLOWED ACTIONS: one of three stops in the drawn order, says what it admits, and a pick is an intent (ENGINE-API §8.5)", () => {
    const h = { onpolicy: vi.fn() };
    render({ enabled: false, status: { ...LISTENING, enabled: false, state: "off" }, policy: "extend_with_approval", ...h });
    const group = card().querySelector<HTMLElement>("[data-mcp-vocabulary]")!;
    const tools = card().querySelector<HTMLElement>("[data-mcp-tools]")!;
    expect(tools.compareDocumentPosition(group) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(group.textContent).toContain("AGENT VOCABULARY");
    const segments = [...group.querySelectorAll<HTMLButtonElement>("button")];
    expect(segments.map((b) => [b.textContent?.trim(), b.getAttribute("aria-pressed")])).toEqual([
      ["Open", "false"],
      ["Extend with approval", "true"],
      ["Controlled", "false"],
    ]);
    expect(card().textContent).toContain(vocabularyLine("extend_with_approval"));
    segments[2].click();
    expect(h.onpolicy).toHaveBeenCalledWith("controlled");
    for (const p of ["open", "controlled", "extend_with_approval"] as const) expect(vocabularyLine(p)).not.toBe("");
    expect(vocabularyLine("open")).toContain("any in-schema tag");
    // Before the settings are read there is nothing to show.
    if (app) unmount(app);
    render({ policy: null });
    expect(card().querySelector("[data-mcp-vocabulary]")).toBeNull();
  });

  const CODEX: AgentDestination = { id: "d1", name: "Codex", remote: false, visual_bytes: true, audio_bytes: false, carried_over: false };
  const CARRIED: AgentDestination = { id: "carried-over", name: "", remote: false, visual_bytes: true, audio_bytes: true, carried_over: true };

  it("FILE BYTES TO AGENTS (ADR-0032): the master switch, then the destination and its two consents; the summary is the engine's answer, and each change is the whole list", () => {
    const h = { ondestinations: vi.fn(), onbytes: vi.fn() };
    render({ destinations: [CODEX], released: ["visual"], bytesOn: true, ...h });
    const bytes = card().querySelector<HTMLElement>("[data-mcp-destinations]")!;
    expect(card().querySelector<HTMLElement>("[data-mcp-tools]")!.compareDocumentPosition(bytes) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(bytes.textContent).toContain("FILE BYTES TO AGENTS");
    expect(bytes.querySelector("[data-mcp-released]")!.textContent).toBe("●Codex (local) may receive images.");
    expect(bytes.textContent).toContain("not a security boundary");
    expect(bytes.querySelector("[data-mcp-carried]")).toBeNull();
    bytes.querySelector<HTMLButtonElement>("[data-mcp-bytes]")!.click();
    expect(h.onbytes).toHaveBeenCalledWith(false);
    bytes.querySelector<HTMLButtonElement>("[data-mcp-destination='d1'] [data-mcp-audio]")!.click();
    expect(h.ondestinations).toHaveBeenLastCalledWith([{ ...CODEX, audio_bytes: true }]);
    press("☁ Remote");
    expect(h.ondestinations).toHaveBeenLastCalledWith([{ ...CODEX, remote: true, audio_bytes: false }]);
    bytes.querySelector<HTMLButtonElement>("[data-mcp-add-destination]")!.click();
    expect(h.ondestinations).toHaveBeenLastCalledWith([CODEX, { id: "", name: "", remote: false, visual_bytes: false, audio_bytes: false, carried_over: false }]);
    press("Remove the destination Codex");
    expect(h.ondestinations).toHaveBeenLastCalledWith([]);
  });

  it("marked remote, a destination keeps its images and its audio is locked off; the master off makes everything under it inert", () => {
    render({ destinations: [{ ...CODEX, remote: true }], released: ["visual"], bytesOn: true });
    const audio = card().querySelector<HTMLButtonElement>("[data-mcp-audio]")!;
    expect([audio.disabled, audio.getAttribute("aria-checked")]).toEqual([true, "false"]);
    expect(card().querySelector<HTMLButtonElement>("[data-mcp-visual]")!.getAttribute("aria-checked")).toBe("true");
    expect(card().textContent).toContain("Never sent to a destination you marked remote.");
    if (app) unmount(app);
    render({ destinations: [CODEX], released: [], bytesOn: false });
    expect(card().querySelector<HTMLButtonElement>("[data-mcp-visual]")!.disabled).toBe(true);
    expect(card().querySelector<HTMLInputElement>("[data-mcp-destination='d1'] input")!.disabled).toBe(true);
    expect(card().querySelector("[data-mcp-released]")!.textContent).toContain("metadata only");
    // The summary, from the engine's answer.
    expect(bytesSummary(["visual", "audio"], false, [CODEX])).toEqual({ text: "Agents get metadata only — never a preview or a file.", on: false });
    expect(bytesSummary(["visual"], true, [])).toMatchObject({ on: false });
    expect(bytesSummary(["visual", "audio"], true, [CARRIED]).text).toBe("An unnamed local host may receive images and audio.");
    expect(bytesSummary(["visual"], true, [{ ...CODEX, remote: true }]).text).toBe("Codex (remote) may receive images.");
    expect(bytesSummary(["audio"], true, [CODEX, CARRIED]).text).toBe("Every agent may receive audio.");
  });

  it("with no destination, one blank one is shown; changing it creates the first", () => {
    const h = { ondestinations: vi.fn() };
    render({ destinations: [], released: [], bytesOn: true, ...h });
    expect(card().querySelectorAll("[data-mcp-visual]")).toHaveLength(1);
    expect(card().querySelector("[data-mcp-add-destination]")).toBeNull();
    card().querySelector<HTMLButtonElement>("[data-mcp-visual]")!.click();
    expect(h.ondestinations).toHaveBeenLastCalledWith([{ id: "", name: "", remote: false, visual_bytes: true, audio_bytes: false, carried_over: false }]);
  });

  it("a carried-over destination shows its notice; Review → focuses its name, and leaving it unchanged keeps it as it is — answered", () => {
    const h = { ondestinations: vi.fn() };
    render({ destinations: [CARRIED], released: ["visual", "audio"], bytesOn: true, ...h });
    expect(card().querySelector("[data-mcp-carried]")!.textContent).toContain("Carried over");
    press("Review →");
    const name = card().querySelector<HTMLInputElement>("[data-mcp-destination='carried-over'] input")!;
    expect(document.activeElement).toBe(name);
    name.dispatchEvent(new FocusEvent("blur"));
    expect(h.ondestinations).toHaveBeenLastCalledWith([{ ...CARRIED, carried_over: false }]);
    // Changing it answers the notice too.
    expect(destinationEdit([CARRIED], 0, { name: "Codex" })).toEqual([{ ...CARRIED, name: "Codex", carried_over: false }]);
    if (app) unmount(app);
    render({ destinations: null });
    expect(card().querySelector("[data-mcp-destinations]")).toBeNull();
  });
});

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AgentDestination, AgentTool, McpServerStatus } from "../../api/generated";
import McpCard from "./McpCard.svelte";
import { agentToolLine, agentToolsCount, destinationEdit, destinationsReviewed, mcpHostCommands, mcpLine, mcpPill, mcpPort, mcpTokenHome, releasedLine, vocabularyLine } from "./settings";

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

  it("the vocabulary policy is one of three, says what it admits, and a pick is an intent (ENGINE-API §8.5)", () => {
    const h = { onpolicy: vi.fn() };
    render({ enabled: false, status: { ...LISTENING, enabled: false, state: "off" }, policy: "extend_with_approval", ...h });
    const group = card().querySelector<HTMLElement>("[data-mcp-vocabulary]")!;
    const segments = [...group.querySelectorAll<HTMLButtonElement>("button")];
    expect(segments.map((b) => [b.textContent?.trim(), b.getAttribute("aria-pressed")])).toEqual([
      ["Open", "false"],
      ["Controlled", "false"],
      ["Extend with approval", "true"],
    ]);
    expect(card().textContent).toContain(vocabularyLine("extend_with_approval"));
    segments[1].click();
    expect(h.onpolicy).toHaveBeenCalledWith("controlled");
    for (const p of ["open", "controlled", "extend_with_approval"] as const) expect(vocabularyLine(p)).not.toBe("");
    expect(vocabularyLine("open")).toContain("any");
    // Before the settings are read there is nothing to show.
    if (app) unmount(app);
    render({ policy: null });
    expect(card().querySelector("[data-mcp-vocabulary]")).toBeNull();
  });

  const CODEX: AgentDestination = { id: "d1", name: "Codex", remote: false, visual_bytes: true, audio_bytes: false, carried_over: false };
  const CARRIED: AgentDestination = { id: "carried-over", name: "", remote: false, visual_bytes: true, audio_bytes: true, carried_over: true };

  it("AGENT DESTINATIONS (ADR-0032): what agents receive is the engine's answer, and each change is the whole list", () => {
    const h = { ondestinations: vi.fn() };
    render({ destinations: [CODEX], released: ["visual"], bytesOn: true, ...h });
    expect(card().querySelector("[data-mcp-released]")!.textContent).toBe("Agents receive pictures, besides metadata and links.");
    expect(card().textContent).toContain("“Remote” is your label");
    expect(card().querySelector("[data-mcp-carried]")).toBeNull();
    card().querySelector<HTMLInputElement>("[data-mcp-destination='d1'] [data-mcp-audio]")!.click();
    expect(h.ondestinations).toHaveBeenLastCalledWith([{ ...CODEX, audio_bytes: true }]);
    card().querySelector<HTMLInputElement>("[data-mcp-destination='d1'] [data-mcp-remote]")!.click();
    expect(h.ondestinations).toHaveBeenLastCalledWith([{ ...CODEX, remote: true, audio_bytes: false }]);
    card().querySelector<HTMLButtonElement>("[data-mcp-add-destination]")!.click();
    expect(h.ondestinations).toHaveBeenLastCalledWith([CODEX, { id: "", name: "", remote: false, visual_bytes: false, audio_bytes: false, carried_over: false }]);
    press("Remove the destination Codex");
    expect(h.ondestinations).toHaveBeenLastCalledWith([]);
  });

  it("a remote destination's sound cannot be switched on, and nothing is released without the master switch or a destination", () => {
    render({ destinations: [{ ...CODEX, remote: true }], released: ["visual"], bytesOn: true });
    expect(card().querySelector<HTMLInputElement>("[data-mcp-audio]")!.disabled).toBe(true);
    expect(releasedLine(["visual", "audio"], false, 1)).toContain("is off");
    expect(releasedLine([], true, 0)).toContain("no destination");
    expect(releasedLine([], true, 2)).toContain("metadata and links only");
    expect(releasedLine(["visual", "audio"], true, 1)).toBe("Agents receive pictures and sound, besides metadata and links.");
  });

  it("a carried-over destination shows its notice until it is answered — Reviewed keeps it as it is", () => {
    const h = { ondestinations: vi.fn() };
    render({ destinations: [CARRIED], released: ["visual", "audio"], bytesOn: true, ...h });
    expect(card().querySelector("[data-mcp-carried]")!.textContent).toContain("Carried over — review");
    press("Reviewed");
    expect(h.ondestinations).toHaveBeenLastCalledWith([{ ...CARRIED, carried_over: false }]);
    // Changing it answers the notice too.
    expect(destinationEdit([CARRIED], 0, { name: "Codex" })).toEqual([{ ...CARRIED, name: "Codex", carried_over: false }]);
    expect(destinationsReviewed([CARRIED])[0].carried_over).toBe(false);
    if (app) unmount(app);
    render({ destinations: null });
    expect(card().querySelector("[data-mcp-destinations]")).toBeNull();
  });
});

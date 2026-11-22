import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { McpServerStatus } from "../../api/generated";
import McpCard from "./McpCard.svelte";
import { mcpHostCommands, mcpLine, mcpPill, mcpPort, mcpTokenHome } from "./settings";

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
});

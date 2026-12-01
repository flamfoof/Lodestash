import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "../api/generated";
import { keymap } from "../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../app/overlay";
import { ago, endpointLocality, excludesChip, mbToKb, settingsWrite } from "../features/settings/settings";
import SettingsScreen from "./SettingsScreen.svelte";

let app: ReturnType<typeof mount> | null = null;
let detach: () => void;
let root: HTMLElement;

beforeEach(() => {
  keymap.reset();
  detach = keymap.attach(window);
  root = document.createElement("div");
  document.body.appendChild(root);
  setAppRoot(root);
});
afterEach(() => {
  if (app) unmount(app);
  app = null;
  detach();
  setAppRoot(null);
  resetOverlays();
  document.body.innerHTML = "";
});

const SETTINGS: Settings = { auto_identify: false, auto_purge_preview_cache: false, cache_extracted: false, cap_kb: 10240, confirm_before_trash: true, l_kb: 4096, m_kb: 1024, xl_kb: 8192, mcp_disabled_tools: [], preview_cache_cap_gb: 6, preview_quality: "medium", skip_onboarding: true, watch_sources: false, api_base_url: "", api_key_configured: true, api_tagging_enabled: false, remote_image_bytes: false, mcp_bytes_enabled: false, agent_destinations: [] };
const SOURCES = [{ id: 1, name: "Synty", kind: "folder", state: "unavailable", root_path: "D:/Synty", asset_count: 3, watch_enabled: true }];

function render(props: Record<string, unknown> = {}) {
  const h = { onsettings: vi.fn(), ondownload: vi.fn(), onreclaim: vi.fn(), onundoimport: vi.fn(), onapprove: vi.fn(), ondeny: vi.fn(), onrelink: vi.fn(), onwatch: vi.fn(), ontest: vi.fn() };
  app = mount(SettingsScreen, {
    target: root,
    props: {
      sources: SOURCES,
      settings: SETTINGS,
      models: { device: "cpu", models_dir: null, models: [{ id: "clap", label: "Sound model", installed: false, size_mb: 600 }] },
      storage: { kept_folders: 1, packs: [], preview_cache_bytes: 1024, preview_cache_files: 2, reclaimable_bytes: 2048, reclaimable_files: 1, reclaimable_folders: 1 },
      requests: [{ job_id: "a1", kind: "export", label: "Export 2 assets to D:/Out", origin: "agent", state: "awaiting_approval", done: 0, total: 0, cancellable: false }],
      imports: [{ batch_id: "b1", dest: "Assets/Imported", file_count: 3, imported_at: Date.now() / 1000 - 120, project_id: 1, project_name: "MyRPG" }],
      ...h,
      ...props,
    },
  });
  flushSync();
  return h;
}

const screen = () => document.querySelector<HTMLElement>('[data-screen="settings"]')!;
const press = (el: ParentNode, label: string) => [...el.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.getAttribute("aria-label") === label || b.textContent?.trim() === label)!.click();
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"], [role="alertdialog"]');

describe("Settings", () => {
  it("each egress control is its own switch, off by default, and says what it lets leave (ADR-0020)", () => {
    const h = render();
    const cloud = screen().querySelector<HTMLElement>('[data-settings="cloud"]')!;
    expect(cloud.textContent).toContain("Audio never leaves");
    const images = cloud.querySelector<HTMLButtonElement>('[aria-labelledby="set-images"]')!;
    expect(images.getAttribute("aria-checked")).toBe("false");
    images.click();
    expect(h.onsettings).toHaveBeenCalledWith({ remote_image_bytes: true });
    // Bytes to agents: the MCP card's master switch (FILE BYTES TO AGENTS), no longer ENGINE BRIDGE's.
    expect(screen().querySelector('[data-settings="bridge"]')!.textContent).not.toContain("asset bytes");
    const bytes = screen().querySelector<HTMLButtonElement>('[data-settings="mcp"] [data-mcp-bytes]')!;
    expect(bytes.getAttribute("aria-checked")).toBe("false");
    bytes.click();
    expect(h.onsettings).toHaveBeenCalledWith({ mcp_bytes_enabled: true });
  });

  it("says where an endpoint is before Test sends anything there", () => {
    expect(endpointLocality("http://localhost:11434/v1")).toEqual({ local: true, host: "localhost" });
    expect(endpointLocality("http://127.1.2.3:8080")).toEqual({ local: true, host: "127.1.2.3" });
    expect(endpointLocality("http://[::1]:1/")).toEqual({ local: true, host: "::1" });
    expect(endpointLocality("https://api.example.com/v1")).toEqual({ local: false, host: "api.example.com" });
    expect(endpointLocality("not a url")).toEqual({ local: false, host: "not a url" });
    expect(endpointLocality("")).toBeNull();
  });

  it("a write carries everything read, the key only when typed, never the read-only flag", () => {
    expect(settingsWrite(SETTINGS, { confirm_before_trash: false })).not.toHaveProperty("api_key_configured");
    expect(settingsWrite(SETTINGS, { confirm_before_trash: false }).confirm_before_trash).toBe(false);
    expect([mbToKb("1.5"), mbToKb("x"), mbToKb("0")]).toEqual([1536, null, null]);
    expect(ago(1000, 1000 + 7200)).toBe("2 h ago");
  });

  it("a download is asked for by model; reclaiming and undoing a run ask first", () => {
    const h = render();
    press(screen(), "Download Sound model");
    expect(h.ondownload).toHaveBeenCalledWith(expect.objectContaining({ id: "clap" }));
    expect(screen().textContent).toContain("this profile has no models folder");
    press(screen(), "Reclaim…");
    flushSync();
    expect(dialog()!.textContent).toContain("reclaimed.log");
    press(dialog()!, "Reclaim");
    expect(h.onreclaim).toHaveBeenCalled();
    flushSync();
    press(screen(), "Undo the import of 3 files into MyRPG");
    flushSync();
    press(dialog()!, "Cancel");
    expect(h.onundoimport).not.toHaveBeenCalled();
  });

  it("STORAGE is two cards, each holding only its own controls (UI-SPEC §11.6)", () => {
    const onretarget = vi.fn();
    const h = render({ onretarget, storage: { kept_folders: 1, packs: [{ id: 7, name: "Old Pack", files: 4, keep_cached: true, archive_present: false, package_path: "D:/gone.unitypackage" }], preview_cache_bytes: 1024, preview_cache_files: 2, reclaimable_bytes: 2048, reclaimable_files: 1, reclaimable_folders: 1 } });
    const cache = screen().querySelector<HTMLElement>('[data-settings="storage"]')!;
    const workspace = screen().querySelector<HTMLElement>('[data-settings="workspace"]')!;
    const heading = (card: HTMLElement) => card.querySelector("h3")!.textContent;
    expect([heading(cache), heading(workspace)]).toEqual(["PREVIEW CACHE", "EXTRACTED PACKS — WORKSPACE"]);
    // PREVIEW CACHE: the cap slider, Auto-purge over cap, live usage, Clear preview cache.
    expect(cache.querySelector('[role="slider"], input[type="range"]')).not.toBeNull();
    expect(cache.querySelector('[aria-labelledby="set-purge"]')).not.toBeNull();
    expect(cache.textContent).toContain("1 KB used");
    expect(cache.textContent).toContain("Clear preview cache");
    expect(cache.querySelector('[aria-labelledby="set-keep"]')).toBeNull();
    expect(cache.textContent).not.toContain("Reclaim");
    // EXTRACTED PACKS — WORKSPACE: keep-cached, the unreferenced size with Reclaim…, the packs.
    expect(workspace.querySelector('[aria-labelledby="set-purge"]')).toBeNull();
    expect(workspace.textContent).not.toContain("Clear preview cache");
    expect(workspace.textContent).toContain("2 KB is not referenced by the catalog");
    expect(workspace.textContent).toContain("Old Pack");
    expect(workspace.textContent).toContain("archive missing — never reclaimed");
    // Its archive gone, the pack's row offers Retarget… (designs 6 §2), handing the app that pack.
    const retarget = workspace.querySelector<HTMLButtonElement>('button[aria-label="Retarget Old Pack"]')!;
    expect(retarget.textContent?.trim()).toBe("Retarget…");
    expect(cache.querySelector('button[aria-label^="Retarget"]')).toBeNull();
    retarget.click();
    expect(onretarget).toHaveBeenCalledWith(expect.objectContaining({ id: 7, name: "Old Pack" }));
    // The switches write what they wrote as one card: the card count stores nothing.
    workspace.querySelector<HTMLButtonElement>('[aria-labelledby="set-keep"]')!.click();
    cache.querySelector<HTMLButtonElement>('[aria-labelledby="set-purge"]')!.click();
    expect(h.onsettings.mock.calls).toEqual([[{ cache_extracted: true }], [{ auto_purge_preview_cache: true }]]);
  });

  it("a source whose scans skip anything says how many, in amber; one that skips nothing says exclusions", () => {
    expect(excludesChip({ excludes: 2 })).toEqual({ label: "2 excluded", caution: true });
    expect(excludesChip({ excludes: 0 })).toEqual({ label: "exclusions", caution: false });
    expect(excludesChip({})).toEqual({ label: "exclusions", caution: false });
    render({ sources: [{ ...SOURCES[0], state: "available", excludes: 3 }, { ...SOURCES[0], id: 2, name: "Humble", state: "available" }] });
    const chips = [...screen().querySelectorAll<HTMLButtonElement>('button[title="Per-source blacklist"]')];
    expect(chips.map((c) => [c.textContent?.trim(), c.classList.contains("caution")])).toEqual([
      ["3 excluded", true],
      ["exclusions", false],
    ]);
  });

  it("regenerating the MCP access token asks first, and Cancel keeps the token", () => {
    const onmcpregenerate = vi.fn();
    render({
      settings: { ...SETTINGS, mcp_http_enabled: true, mcp_http_port: 4319 },
      mcp: { enabled: true, port: 4319, state: "listening", endpoint: "http://127.0.0.1:4319/mcp", error: null, token_kept: true },
      onmcpregenerate,
    });
    const mcp = screen().querySelector<HTMLElement>('[data-settings="mcp"]')!;
    press(mcp, "↻ Regenerate");
    flushSync();
    expect(dialog()?.textContent).toContain("refused from now on");
    press(dialog()!, "Cancel");
    expect(onmcpregenerate).not.toHaveBeenCalled();
    flushSync();
    press(mcp, "↻ Regenerate");
    flushSync();
    press(dialog()!, "Regenerate");
    expect(onmcpregenerate).toHaveBeenCalledTimes(1);
  });

  it("a destination's own token (ADR-0043): made at once; replaced or taken away only after the person says yes", () => {
    const ondestinationtoken = vi.fn();
    const codex = { id: "d1", name: "Codex", remote: false, visual_bytes: true, audio_bytes: false, carried_over: false, own_token: false };
    const claude = { ...codex, id: "d2", name: "Claude Code", own_token: true };
    render({ settings: { ...SETTINGS, mcp_bytes_enabled: true, agent_destinations: [codex, claude] }, ondestinationtoken });
    const mcp = screen().querySelector<HTMLElement>('[data-settings="mcp"]')!;
    press(mcp, "Give Codex its own access token");
    expect(ondestinationtoken).toHaveBeenLastCalledWith(codex, "create");
    expect(dialog()).toBeNull();
    press(mcp, "Revoke the access token of Claude Code");
    flushSync();
    expect(dialog()?.textContent).toContain("Revoke Claude Code's token?");
    press(dialog()!, "Cancel");
    expect(ondestinationtoken).toHaveBeenCalledTimes(1);
    flushSync();
    press(mcp.querySelector("[data-mcp-destination-token='d2']")!, "↻ Regenerate");
    flushSync();
    expect(dialog()?.textContent).toContain("Other hosts are not affected");
    press(dialog()!, "Regenerate");
    expect(ondestinationtoken).toHaveBeenLastCalledWith(claude, "regenerate");
  });

  it("an agent's request waits for Approve or Deny; an unreachable source offers Relink", () => {
    const h = render();
    const requests = screen().querySelector<HTMLElement>('[data-settings="requests"]')!;
    expect(requests.textContent).toContain("Export 2 assets to D:/Out");
    press(requests, "Deny");
    expect(h.ondeny).toHaveBeenCalledWith(expect.objectContaining({ job_id: "a1" }));
    press(screen(), "Relink…");
    expect(h.onrelink).toHaveBeenCalledWith(expect.objectContaining({ id: 1 }));
  });

  it("Approve ignores a click in the first second after the window gains focus or becomes visible", () => {
    vi.useFakeTimers();
    try {
      const h = render();
      const requests = screen().querySelector<HTMLElement>('[data-settings="requests"]')!;
      window.dispatchEvent(new Event("focus"));
      press(requests, "Approve");
      expect(h.onapprove).not.toHaveBeenCalled();
      vi.advanceTimersByTime(1000);
      press(requests, "Approve");
      expect(h.onapprove).toHaveBeenCalledTimes(1);
      document.dispatchEvent(new Event("visibilitychange"));
      press(requests, "Approve");
      expect(h.onapprove).toHaveBeenCalledTimes(1);
      // Deny is never held back: saying no cannot be stolen into anything.
      press(requests, "Deny");
      expect(h.ondeny).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });
});

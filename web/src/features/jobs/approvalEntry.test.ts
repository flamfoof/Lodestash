// Where the approval prompt is opened from (UI-SPEC §11.6b, R9): the jobs dock's waiting row and
// Settings → AGENT REQUESTS each have Review…; and the Agent producer the writes are credited to
// is a setting in the MCP card (ENGINE-API §8.3), checked as the engine checks it.

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { JobRow, McpServerStatus, Settings } from "../../api/generated";
import { keymap } from "../../app/keymap.svelte";
import { resetOverlays, setAppRoot } from "../../app/overlay";
import SettingsScreen from "../../screens/SettingsScreen.svelte";
import McpCard from "../settings/McpCard.svelte";
import { producerLine, producerProblem } from "../settings/settings";
import JobsTray from "./JobsTray.svelte";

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

const WAITING: JobRow = { job_id: "w1", kind: "write_tags", label: "Write tags on 2 asset(s) as ai:codex@this-pc", origin: "agent", state: "awaiting_approval", done: 0, total: 0, cancellable: true };
const LISTENING: McpServerStatus = { enabled: true, port: 4319, state: "listening", endpoint: "http://127.0.0.1:4319/mcp", error: null, token_kept: true };

describe("Review… opens the approval prompt", () => {
  it("in the jobs dock, a waiting request has Review… where a running job has Stop", () => {
    const onreview = vi.fn();
    const onstop = vi.fn();
    const running: JobRow = { ...WAITING, job_id: "r1", kind: "identify", label: "Identify 3 assets", origin: "user", state: "running", total: 3 };
    app = mount(JobsTray, { target: root, props: { active: [WAITING, running], finished: [], onreview, onstop } });
    flushSync();
    const [waiting, run] = [...root.querySelectorAll<HTMLElement>("[data-job]")];
    expect(waiting.textContent).toContain("waiting for your approval");
    expect(waiting.querySelector('button[aria-label^="Stop"]')).toBeNull();
    waiting.querySelector<HTMLButtonElement>("[data-jobs-review]")!.click();
    expect(onreview).toHaveBeenCalledWith(WAITING);
    expect(run.querySelector("[data-jobs-review]")).toBeNull();
    run.querySelector<HTMLButtonElement>('button[aria-label^="Stop"]')!.click();
    expect(onstop).toHaveBeenCalledWith(running);
  });

  it("in Settings → AGENT REQUESTS, beside Deny and Approve", () => {
    const onreview = vi.fn();
    const settings = { auto_identify: false, auto_purge_preview_cache: false, cache_extracted: false, cap_kb: 10240, confirm_before_trash: true, l_kb: 4096, m_kb: 1024, xl_kb: 8192, mcp_disabled_tools: [], preview_cache_cap_gb: 6, preview_quality: "medium", skip_onboarding: true, watch_sources: false, api_base_url: "", api_key_configured: true, api_tagging_enabled: false, remote_image_bytes: false, mcp_bytes_enabled: false, agent_destinations: [] } as Settings;
    app = mount(SettingsScreen, { target: root, props: { sources: [], settings, requests: [WAITING], onreview, onapprove: vi.fn(), ondeny: vi.fn() } });
    flushSync();
    const requests = root.querySelector<HTMLElement>('[data-settings="requests"]')!;
    const labels = [...requests.querySelectorAll("button")].map((b) => b.textContent?.trim());
    expect(labels).toEqual(["Review…", "Deny", "Approve"]);
    requests.querySelector<HTMLButtonElement>("[data-requests-review]")!.click();
    expect(onreview).toHaveBeenCalledWith(WAITING);
  });
});

describe("Agent producer (MCP card, ENGINE-API §8.3)", () => {
  it("a producer is a plain name, and never one of the app's own taggers", () => {
    for (const ok of ["", "codex@this-pc", "claude.desktop", "host_1:4319"]) expect(producerProblem(ok)).toBeNull();
    for (const bad of ["codex on my pc", "codex/pc", "siglip-zeroshot", "Legacy-Agent", "ollama@localhost:11434", "x".repeat(65)]) expect(producerProblem(bad)).not.toBeNull();
    expect(producerLine("codex@this-pc")).toContain("ai:codex@this-pc");
    expect(producerLine("")).toContain("cannot write or review tags");
  });

  function card(producer: string | null) {
    const onproducer = vi.fn();
    app = mount(McpCard, { target: root, props: { enabled: true, status: LISTENING, policy: "extend_with_approval", producer, onproducer } });
    flushSync();
    return onproducer;
  }
  const field = () => root.querySelector<HTMLInputElement>("[data-mcp-producer-field]")!;
  const save = () => [...root.querySelectorAll<HTMLButtonElement>("[data-mcp-producer] button")].find((b) => b.textContent?.trim() === "Save")!;
  const type = (text: string) => {
    field().value = text;
    field().dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  };

  it("typed and saved, trimmed; a name the engine would refuse is said and not sent; blank clears it", () => {
    const onproducer = card("");
    const well = root.querySelector<HTMLElement>("[data-mcp-producer]")!;
    expect(well.textContent).toContain("Agent producer");
    expect(well.textContent).toContain("cannot write or review tags");
    expect(save().disabled).toBe(true);
    type("siglip-zeroshot");
    expect(well.textContent).toContain("Lodestash's own taggers");
    expect(save().disabled).toBe(true);
    type("  codex@this-pc ");
    expect(save().disabled).toBe(false);
    save().click();
    flushSync();
    expect(onproducer).toHaveBeenCalledWith("codex@this-pc");
  });

  it("the stored producer seeds the field; clearing it is a save of nothing", () => {
    const onproducer = card("codex@this-pc");
    expect(field().value).toBe("codex@this-pc");
    expect(root.querySelector("[data-mcp-producer]")!.textContent).toContain("credited to ai:codex@this-pc");
    type("");
    save().click();
    flushSync();
    expect(onproducer).toHaveBeenCalledWith("");
  });

  it("not drawn while the settings are read", () => {
    card(null);
    expect(root.querySelector("[data-mcp-producer]")).toBeNull();
  });
});

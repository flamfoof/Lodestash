import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { ApprovalPreview, JobRow } from "../../api/generated";
import { keymap } from "../../app/keymap.svelte";
import { FOCUS_GRACE_MS } from "../settings/focusGuard";
import { approvalNote, approvalTitle, assetMeta, chipText, moreLine, nextUnseen, othersLine, staleLine, vocabularyMeta, waitingOldestFirst } from "./approval";
import ApprovalDialog from "./ApprovalDialog.svelte";

let app: ReturnType<typeof mount> | null = null;
let detach: (() => void) | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  detach?.();
  detach = null;
  vi.restoreAllMocks();
  document.body.innerHTML = "";
});

/** What `approval_preview` answers for a two-asset `write_tags` (the contract state's sample). */
export const WRITE: ApprovalPreview = {
  job_id: "write_tags_1",
  kind: "write_tags",
  label: "Write tags on 2 asset(s) as ai:codex@this-pc",
  origin: "agent",
  asked_at_ms: 1,
  producer: "ai:codex@this-pc",
  assets_total: 2,
  vocabulary: [],
  files: null,
  assets: [
    {
      asset_id: 1,
      name: "Rock_Mossy_03",
      media_type: "model_3d",
      mode: "replace_producer",
      other_tags: 3,
      stale: false,
      description: { before: null, after: "A mossy boulder split down one side." },
      tags: [
        { namespace: "subject", value: "rock", source: "ai:codex@this-pc", change: "keep", reason: null },
        { namespace: "subject", value: "boulder", source: "ai:codex@this-pc", change: "add", reason: null },
        { namespace: "material", value: "moss", source: "ai:codex@this-pc", change: "add", reason: null },
        { namespace: "subject", value: "pebble", source: "ai:codex@this-pc", change: "remove", reason: null },
      ],
    },
    { asset_id: 2, name: "Beaver_LowPoly", media_type: "model_3d", mode: "append", other_tags: 0, stale: false, description: null, tags: [{ namespace: "style", value: "low poly", source: "ai:codex@this-pc", change: "add", reason: null }] },
  ],
};

function render(props: Record<string, unknown>) {
  detach = keymap.attach(window);
  const h = { onapprove: vi.fn(), ondeny: vi.fn(), onlater: vi.fn() };
  app = mount(ApprovalDialog, { target: document.body, props: { open: true, preview: WRITE, ...h, ...props } });
  flushSync();
  return h;
}

const panel = () => document.querySelector<HTMLElement>("[data-approval]");
const button = (attr: string) => document.querySelector<HTMLButtonElement>(`[${attr}]`)!;

describe("what the approval prompt says (approval.ts)", () => {
  it("a title and a reassurance per kind of request, never a confirmation", () => {
    expect(approvalTitle("write_tags")).toBe("An agent is asking to write tags");
    expect(approvalTitle("export")).toBe("An agent is asking to write files");
    expect(approvalTitle("import")).toBe("An agent is asking to write files");
    expect(approvalTitle("propose_vocabulary_changes")).toBe("An agent is asking to add words");
    for (const kind of ["write_tags", "review_tags"]) expect(approvalNote(kind)).toContain("never marks an asset as checked by you");
    expect(approvalNote("export")).toContain("only copied");
  });

  it("a change is said by its mark as well as its colour", () => {
    expect(chipText({ change: "add", namespace: "subject", value: "rock" })).toBe("+ subject:rock");
    expect(chipText({ change: "remove", namespace: "subject", value: "rock" })).toBe("− subject:rock");
    expect(chipText({ change: "keep", namespace: "subject", value: "rock" })).toBe("subject:rock");
  });

  it("an asset's line, the other sources, a stale asset and what the list leaves out", () => {
    expect(assetMeta({ name: "a", media_type: "model_3d", mode: "replace_producer" })).toBe("model_3d · replaces the agent's tags");
    expect(assetMeta({ name: "a", media_type: "image", mode: null })).toBe("image");
    expect(assetMeta({ name: null, media_type: null, mode: "append" })).toContain("approving will be refused");
    expect(othersLine(0)).toBeNull();
    expect(othersLine(1)).toBe("1 tag from another source stays as it is");
    expect(othersLine(3)).toBe("3 tags from other sources stay as they are");
    expect(staleLine(WRITE)).toBeNull();
    expect(staleLine({ assets: [{ ...WRITE.assets[0], stale: true }] })).toContain("approving will be refused");
    expect(moreLine({ assets: WRITE.assets, assets_total: 5 })).toBe("…and 3 more assets");
    expect(moreLine(WRITE)).toBeNull();
    expect(vocabularyMeta({ kind: "trait", term: "subject:tower", scope: null, teach: true, note: null, parent: null })).toBe("trait · every type · taught to identification");
    expect(vocabularyMeta({ kind: "category", term: "Ruins", scope: null, teach: false, note: "x", parent: "Kit / Nature" })).toBe("category · in Kit / Nature");
  });

  it("requests are taken oldest first, and one already shown or put off does not open the prompt again", () => {
    const job = (job_id: string, at: number, state = "awaiting_approval"): JobRow => ({ job_id, kind: "write_tags", label: job_id, origin: "agent", state, done: 0, total: 0, cancellable: true, started_at_ms: at });
    const active = [job("b", 20), job("r", 5, "running"), job("a", 10)];
    expect(waitingOldestFirst(active).map((j) => j.job_id)).toEqual(["a", "b"]);
    expect(nextUnseen(active, new Set())).toBe("a");
    expect(nextUnseen(active, new Set(["a"]))).toBe("b");
    expect(nextUnseen(active, new Set(["a", "b"]))).toBeNull();
  });
});

describe("the approval prompt (UI-SPEC §11.6b)", () => {
  it("shows per asset the agent's tags added, removed and kept, the caption, and the other sources it leaves", () => {
    render({});
    const p = panel()!;
    expect(p.textContent).toContain("An agent is asking to write tags");
    expect(p.textContent).toContain("ai:codex@this-pc");
    expect(p.textContent).toContain("never marks an asset as checked by you");
    const first = p.querySelector<HTMLElement>('[data-approval-asset="1"]')!;
    const chips = [...first.querySelectorAll<HTMLElement>("[data-change]")].map((c) => [c.dataset.change, c.textContent]);
    expect(chips).toEqual([
      ["keep", "subject:rock"],
      ["add", "+ subject:boulder"],
      ["add", "+ material:moss"],
      ["remove", "− subject:pebble"],
    ]);
    expect(first.querySelector("[data-approval-caption]")?.textContent).toContain("A mossy boulder split down one side.");
    expect(first.textContent).toContain("3 tags from other sources stay as they are");
    expect(first.textContent).toContain("replaces the agent's tags");
  });

  it("Approve ignores activation for a second after the prompt opens; Deny never waits", () => {
    let clock = 100_000;
    vi.spyOn(Date, "now").mockImplementation(() => clock);
    const h = render({});
    button("data-approval-approve").click();
    expect(h.onapprove).not.toHaveBeenCalled();
    clock += FOCUS_GRACE_MS - 1;
    button("data-approval-approve").click();
    expect(h.onapprove).not.toHaveBeenCalled();
    clock += 1;
    button("data-approval-approve").click();
    expect(h.onapprove).toHaveBeenCalledTimes(1);
    // The window gaining focus starts the wait again.
    window.dispatchEvent(new Event("focus"));
    button("data-approval-approve").click();
    expect(h.onapprove).toHaveBeenCalledTimes(1);
    button("data-approval-deny").click();
    expect(h.ondeny).toHaveBeenCalledTimes(1);
  });

  it("Approve waits for the preview: nothing is approved unseen", () => {
    let clock = 100_000;
    vi.spyOn(Date, "now").mockImplementation(() => clock);
    const h = render({ preview: null });
    clock += 5_000;
    expect(button("data-approval-approve").disabled).toBe(true);
    button("data-approval-approve").click();
    expect(h.onapprove).not.toHaveBeenCalled();
    expect(panel()?.textContent).toContain("Reading what it would change…");
  });

  it("a click on the scrim is not an answer; Later and Escape close it unanswered; focus starts on Later", () => {
    const h = render({});
    expect(document.activeElement).toBe(button("data-approval-later"));
    document.querySelector<HTMLElement>('[data-anchor="approval.scrim"]')!.click();
    flushSync();
    expect(panel()).not.toBeNull();
    expect(h.onlater).not.toHaveBeenCalled();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(h.onlater).toHaveBeenCalledTimes(1);
    expect(h.onapprove).not.toHaveBeenCalled();
    expect(h.ondeny).not.toHaveBeenCalled();
  });

  it("an export names where the files go; a stale asset is said before the list", () => {
    render({
      preview: {
        ...WRITE,
        kind: "export",
        label: "Export 1 asset(s) to D:/Out",
        producer: null,
        files: { action: "export", destination: "D:/Out", with_dependencies: true },
        assets_total: 1,
        assets: [{ asset_id: 1, name: "Rock_Mossy_03", media_type: "model_3d", mode: null, other_tags: 0, stale: true, description: null, tags: [] }],
      },
    });
    const p = panel()!;
    expect(p.textContent).toContain("An agent is asking to write files");
    expect(p.querySelector("[data-approval-files]")?.textContent).toContain("D:/Out");
    expect(p.textContent).toContain("only copied");
    expect(p.querySelector("[data-approval-stale]")?.textContent).toContain("approving will be refused");
  });
});

import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { JobRow } from "../../api/generated";
import { aggregate, exportLine, headline, isActive, jobMark, jobTone, originLabel, rowLine, stateLine, unseen } from "./jobs";
import JobsTray from "./JobsTray.svelte";

let app: ReturnType<typeof mount> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.innerHTML = "";
});

const job = (over: Partial<JobRow>): JobRow => ({ job_id: "j1", kind: "identify", label: "Identify 3 assets", origin: "user", state: "running", done: 1, total: 3, cancellable: true, ...over });

function render(props: { active?: JobRow[]; finished?: JobRow[]; stopping?: string[] }) {
  const onstop = vi.fn();
  const ondismiss = vi.fn();
  app = mount(JobsTray, { target: document.body, props: { active: [], finished: [], ...props, onstop, ondismiss } });
  flushSync();
  return { onstop, ondismiss };
}

const tray = () => document.querySelector<HTMLElement>("[data-jobs]");
const rows = () => [...document.querySelectorAll<HTMLElement>("[data-job]")];

describe("what a job says (jobs.ts)", () => {
  it("an export says what it wrote, and each kind of skip apart with its fix", () => {
    const r = { written: 4, in_pack: 0, unreachable: 0, dest_path: "D:/Out", dependencies_added: 0 };
    expect(exportLine(r)).toEqual({ line: "Exported 4 files to D:/Out", skipped: false });
    expect(exportLine({ ...r, written: 1, in_pack: 2 })).toEqual({ line: "Exported 1 file to D:/Out · skipped 2 still inside a pack — extract it first", skipped: true });
    expect(exportLine({ ...r, written: 0, unreachable: 1 }).line).toBe("Exported 0 files to D:/Out · skipped 1 could not be reached — is its drive connected?");
  });

  it("an export says how many it saved under a new name because the name was taken, without turning amber (R22)", () => {
    const r = { written: 4, in_pack: 0, unreachable: 0, dest_path: "D:/Out", dependencies_added: 0 };
    expect(exportLine({ ...r, renamed: 1 })).toEqual({ line: "Exported 4 files to D:/Out · 1 saved under a new name — its name was taken", skipped: false });
    expect(exportLine({ ...r, renamed: 3, in_pack: 1 })).toEqual({
      line: "Exported 4 files to D:/Out · 3 saved under new names — their names were taken · skipped 1 still inside a pack — extract it first",
      skipped: true,
    });
    expect(exportLine({ ...r, renamed: 0 }).line).toBe("Exported 4 files to D:/Out");
  });

  it("each state has its line", () => {
    expect(stateLine(job({}))).toBe("1 / 3");
    expect(stateLine(job({ total: 0, done: 0 }))).toBe("working…");
    expect(stateLine(job({ state: "queued" }))).toBe("queued");
    expect(stateLine(job({ state: "awaiting_approval" }))).toBe("waiting for your approval");
    expect(stateLine(job({ state: "done", changed: 3 }))).toBe("done · 3 changed");
    expect(stateLine(job({ state: "done", changed: null }))).toBe("done");
    expect(stateLine(job({ state: "cancelled" }))).toBe("stopped — 1 of 3 done; nothing is undone");
    expect(stateLine(job({ state: "cancelled", total: 0, done: 0 }))).toBe("stopped — nothing is undone");
    // An extraction measures bytes: its line says where the entries went, not how many (its label does).
    expect(stateLine(job({ kind: "unpack", state: "done", done: 8940, total: 8940, changed: 1 }))).toBe("in the workspace — the archive was only read");
    expect(stateLine(job({ kind: "unpack", state: "cancelled", done: 4000, total: 8940 }))).toBe("stopped — what was extracted stays; nothing is undone");
    expect(stateLine(job({ state: "error", error: "The pack could not be read." }))).toBe("The pack could not be read.");
    expect(stateLine(job({ state: "error", error: null }))).toBe("failed");
  });

  it("AI work is arcane, everything else gold; who asked is said in words", () => {
    expect([jobTone(job({})), jobTone(job({ kind: "appraise" })), jobTone(job({ kind: "export" })), jobTone(job({ kind: "unpack" }))]).toEqual(["arcane", "arcane", "gold", "gold"]);
    expect([originLabel(job({})), originLabel(job({ origin: "agent" })), originLabel(job({ origin: "plugin" }))]).toEqual(["you", "an agent", "plugin"]);
    expect(["running", "queued", "awaiting_approval", "done", "error", "cancelled"].map((state) => isActive({ state }))).toEqual([true, true, true, false, false, false]);
  });

  it("the aggregate counts only running jobs whose amount of work is known", () => {
    expect(aggregate([job({}), job({ job_id: "j2", done: 4, total: 10 }), job({ job_id: "j3", total: 0 }), job({ job_id: "j4", state: "queued", total: 9 })])).toEqual({ done: 5, total: 13 });
    expect(aggregate([job({ total: 0 })])).toBeNull();
    expect(headline([job({}), job({ state: "queued" })])).toBe("1 running · 1 waiting");
    expect(headline([])).toBe("none running");
    expect(rowLine(job({}))).toBe("you · 1 / 3");
    expect(rowLine(job({ state: "done", changed: 3 }))).toBe("done · 3 changed");
    expect([jobMark(job({})), jobMark(job({ state: "queued" })), jobMark(job({ state: "done" })), jobMark(job({ state: "cancelled" })), jobMark(job({ state: "error" }))].map((m) => m.glyph + " " + m.tone)).toEqual(["◌ arcane", "◌ arcane", "✓ success", "◼ warning", "✕ danger"]);
  });

  it("a finished job is news only if it ended after the tray was last dismissed, to the millisecond", () => {
    const recent = [
      job({ job_id: "new", state: "done", finished_at: 200, finished_at_ms: 200_000 }),
      job({ job_id: "old", state: "done", finished_at: 50, finished_at_ms: 50_000 }),
      job({ job_id: "undated", state: "done", finished_at: null, finished_at_ms: null }),
    ];
    expect(unseen({ recent }, 100_000).map((j) => j.job_id)).toEqual(["new"]);
  });

  it("two jobs of one second are told apart: the one after the moment is news, the one before is not", () => {
    const recent = [job({ job_id: "after", state: "done", finished_at: 100, finished_at_ms: 100_900 }), job({ job_id: "before", state: "done", finished_at: 100, finished_at_ms: 100_300 })];
    expect(unseen({ recent }, 100_700).map((j) => j.job_id)).toEqual(["after"]);
    expect(unseen({ recent }, 100_299).map((j) => j.job_id)).toEqual(["after", "before"]);
    expect(unseen({ recent }, 100_300).map((j) => j.job_id)).toEqual(["after"]); // a dismiss at that very moment put it away
  });
});

describe("JobsTray", () => {
  it("draws nothing while there is nothing to report", () => {
    render({});
    expect(tray()).toBeNull();
  });

  it("a measured job has a bar with its value; one whose work is not known has a spinner, never an empty bar", () => {
    render({ active: [job({}), job({ job_id: "j2", label: "Unpack Forest Pack", kind: "unpack", total: 0, done: 0 })] });
    const [measured, unknown] = rows();
    const bar = measured.querySelector('[role="progressbar"]')!;
    expect([bar.getAttribute("aria-valuenow"), bar.getAttribute("aria-valuemax"), bar.getAttribute("aria-valuetext")]).toEqual(["1", "3", "1 / 3"]);
    expect(unknown.querySelector('[role="progressbar"]')).toBeNull();
    expect(unknown.querySelector('[role="status"]')?.getAttribute("aria-label")).toBe("Unpack Forest Pack");
    expect(document.querySelector("[data-jobs-count]")?.textContent).toBe("2 running");
    // The head's meter is over the measured job alone.
    expect(tray()!.querySelector('[aria-label="All running jobs"]')?.getAttribute("aria-valuemax")).toBe("3");
  });

  it("Stop is offered where the job can be stopped, names the job, and asks for that job", () => {
    const { onstop } = render({ active: [job({}), job({ job_id: "j2", label: "Import 2 assets", kind: "import", cancellable: false })] });
    const stops = [...tray()!.querySelectorAll<HTMLButtonElement>("button")].filter((b) => b.textContent?.trim() === "Stop");
    expect(stops.map((b) => b.getAttribute("aria-label"))).toEqual(["Stop Identify 3 assets"]);
    stops[0].click();
    expect(onstop.mock.calls.map(([j]) => (j as JobRow).job_id)).toEqual(["j1"]);
  });

  it("a Stop already asked for cannot be asked for twice", () => {
    render({ active: [job({})], stopping: ["j1"] });
    expect(tray()!.querySelector<HTMLButtonElement>('button[aria-label^="Stop"]')!.disabled).toBe(true);
  });

  it("finished jobs say what they changed or why they failed, and dismiss is offered once nothing is running", () => {
    const { ondismiss } = render({ finished: [job({ state: "done", changed: 3, finished_at: 10 }), job({ job_id: "j2", state: "error", error: "No embedding model is loaded.", finished_at: 9 })] });
    expect(rows().map((r) => [r.dataset.state, r.textContent?.replace(/\s+/g, " ").trim()])).toEqual([
      ["done", "✓ Identify 3 assets done · 3 changed"],
      ["error", "✕ Identify 3 assets No embedding model is loaded."],
    ]);
    document.querySelector<HTMLButtonElement>("[data-jobs-dismiss]")!.click();
    expect(ondismiss).toHaveBeenCalledTimes(1);
  });

  it("dismiss is not offered while a job is still running", () => {
    render({ active: [job({})], finished: [job({ job_id: "j0", state: "done", finished_at: 10 })] });
    expect(document.querySelector("[data-jobs-dismiss]")).toBeNull();
  });
});

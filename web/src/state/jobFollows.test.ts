import { describe, expect, it, vi } from "vitest";
import type { JobRow } from "../api/generated";
import { JobFollows } from "./jobFollows.svelte";

const row = (job_id: string, state: string): JobRow => ({ job_id, kind: "sync", label: job_id, origin: "user", state, done: 0, total: 0, cancellable: false });

describe("the jobs whose end the window says (state/jobFollows)", () => {
  it("runs a follow once, when list_jobs shows its job ended — done, failed or stopped", () => {
    const follows = new JobFollows();
    const [a, b, c] = [vi.fn(), vi.fn(), vi.fn()];
    follows.follow("a", a);
    follows.follow("b", b);
    follows.follow("c", c);
    expect(follows.following).toBe(true);
    follows.observe({ active: [row("a", "running"), row("b", "queued")], recent: [] });
    expect([a, b, c].map((f) => f.mock.calls.length)).toEqual([0, 0, 0]);
    follows.observe({ active: [], recent: [row("a", "done"), row("b", "error"), row("c", "cancelled")] });
    expect([a.mock.calls[0][0].state, b.mock.calls[0][0].state, c.mock.calls[0][0].state]).toEqual(["done", "error", "cancelled"]);
    follows.observe({ active: [], recent: [row("a", "done")] });
    expect(a).toHaveBeenCalledTimes(1);
    expect(follows.following).toBe(false);
  });

  it("a job asked for again while it runs is followed once — the first callback stands", () => {
    const follows = new JobFollows();
    const [first, second] = [vi.fn(), vi.fn()];
    expect(follows.follow("s1", first)).toBe(true);
    expect(follows.follow("s1", second)).toBe(false);
    follows.observe({ active: [], recent: [row("s1", "done")] });
    expect([first.mock.calls.length, second.mock.calls.length]).toEqual([1, 0]);
  });

  it("a job not in the answer, or another's, changes nothing", () => {
    const follows = new JobFollows();
    const end = vi.fn();
    follows.follow("mine", end);
    follows.observe({ active: [], recent: [row("theirs", "done")] });
    expect(end).not.toHaveBeenCalled();
    expect(follows.following).toBe(true);
  });
});

// Jobs whose end the window has promised to say (UI-SPEC §18: a job's result is a second toast
// once it is done) — kept by the app, not by the screen that started them, so the result is still
// said after the person has left that screen (plan P7 Screens E, item 4).
//
// A store, nothing visual and no network: the window's one follower (`app/JobFollower.svelte`)
// reads `list_jobs` while anything is followed and hands each answer to `observe`. What a follow
// does at the end is its own callback — built from the app's services (the client, the toasts),
// never from a component that may have unmounted.

import type { JobRow, Jobs } from "../api/generated";

/** What a follow does once its job has ended (done, error or cancelled). */
export type JobEnd = (row: JobRow) => void;

const ENDED = new Set(["done", "error", "cancelled"]);

export class JobFollows {
  #open = $state<{ job: string; end: JobEnd }[]>([]);

  /** Whether anything is followed — the follower reads `list_jobs` only then. */
  get following(): boolean {
    return this.#open.length > 0;
  }

  /**
   * Say `end` when `job` ends. A job already followed is followed once (asking again while it runs
   * answers the same job): false then, and the first callback stands.
   */
  follow(job: string, end: JobEnd): boolean {
    if (this.#open.some((f) => f.job === job)) return false;
    this.#open = [...this.#open, { job, end }];
    return true;
  }

  /** One `list_jobs` answer: every followed job it shows ended is let go and its callback run. */
  observe(jobs: Pick<Jobs, "active" | "recent">): void {
    for (const row of [...jobs.active, ...jobs.recent]) {
      const mine = this.#open.find((f) => f.job === row.job_id);
      if (!mine || !ENDED.has(row.state)) continue;
      this.#open = this.#open.filter((f) => f !== mine);
      mine.end(row);
    }
  }
}

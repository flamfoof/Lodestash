// Which waiting agent request the approval prompt shows (UI-SPEC §11.6b; KANBAN R9). One prompt
// for the whole window, mounted beside the screens (`ApprovalFlow`): the jobs dock's **Review…**
// and Settings → AGENT REQUESTS' **Review…** ask it to show a request; a request that arrives
// opens it by itself (`ApprovalFlow`, oldest first).

class Approvals {
  /** The job the prompt shows; null when it is closed. */
  current = $state<string | null>(null);

  /** Show the prompt for this waiting job. */
  show(jobId: string): void {
    this.current = jobId;
  }

  close(): void {
    this.current = null;
  }
}

export const approvals = new Approvals();

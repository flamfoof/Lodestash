// The frame's resources and writes (plan P7 Screens A, item 0): what the shell around every
// screen reads and does — the jobs tray, the project switcher, the jobs an asset action starts,
// links that leave the app, the config notice's dismissal.

import type { Client } from "../api/client";
import type { OperationName, OpResult } from "../api/generated";
import { opMutation } from "./mutations";
import { opResource } from "./resources";

/**
 * What a finished job of operation `op` produced (`get_job_status`' `result`), typed as the catalog
 * declares it (`OpResult`) — null when the job carries none. The wire types `result` as `unknown`;
 * the operation that started the job decides its type, and this is the one place that says so.
 */
export async function jobResult<N extends OperationName>(client: Client, _op: N, job_id: string, signal: AbortSignal): Promise<OpResult<N> | null> {
  const result = (await client.call("get_job_status", { job_id }, { signal })).data.result;
  return result === undefined || result === null ? null : (result as OpResult<N>);
}

export function frameResources(client: Client) {
  return {
    /** The tray: re-read whenever the feed's `jobs_gen` moves. */
    jobs: () => opResource(client, "list_jobs", {}, ["jobs"]),
    /** The switcher's rows. A project's registration and its active flag are catalog state. */
    projects: () => opResource(client, "list_projects", {}, ["catalog"]),
    /**
     * What a waiting agent request would do (R9, `approval_preview`): re-read when the catalog
     * moves — the diff is against what is stored now — and when the jobs do (an answer ends it).
     */
    approvalPreview: (job_id: string) => opResource(client, "approval_preview", { job_id }, ["catalog", "jobs"]),
  };
}

export function frameMutations(client: Client) {
  const jobs = ["jobs"] as const;
  return {
    /** Only which project is active changes; the staging tray follows it. */
    activate: opMutation(client, "set_active_project", ["catalog"]),
    cancel: opMutation(client, "cancel_job", jobs),
    // Each answers a job, followed in the tray; what the job changes arrives by the change feed.
    identify: opMutation(client, "identify_asset", jobs),
    exportTo: opMutation(client, "export_asset", jobs),
    importTo: opMutation(client, "import_to_project", jobs),
    importStaged: opMutation(client, "import_staged", jobs),
    // The person's answer to a waiting agent request (UI-SPEC §11.6b): the job moves on or ends.
    approve: opMutation(client, "approve_job", jobs),
    deny: opMutation(client, "deny_job", jobs),
  };
}

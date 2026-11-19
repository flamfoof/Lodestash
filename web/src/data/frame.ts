// The frame's resources and writes (plan P7 Screens A, item 0): what the shell around every
// screen reads and does — the jobs tray, the project switcher, the jobs an asset action starts,
// links that leave the app, the config notice's dismissal.

import type { Client } from "../api/client";
import { opMutation } from "./mutations";
import { opResource } from "./resources";

export function frameResources(client: Client) {
  return {
    /** The tray: re-read whenever the feed's `jobs_gen` moves. */
    jobs: () => opResource(client, "list_jobs", {}, ["jobs"]),
    /** The switcher's rows. A project's registration and its active flag are catalog state. */
    projects: () => opResource(client, "list_projects", {}, ["catalog"]),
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
  };
}

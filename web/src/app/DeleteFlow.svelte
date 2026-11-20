<script lang="ts">
  import { ApiError } from "../api/client";
  import { libraryResources } from "../data/library";
  import { opMutation } from "../data/mutations";
  import type { AssetSummary } from "../features/asset/model";
  import DeleteDialog from "../features/trash/DeleteDialog.svelte";
  import { deletedToast, deleteReport, NO_PATH } from "../features/trash/trash";
  import type { Services } from "./services.svelte";

  /**
   * Delete, on the engine (ADR-0027; UI-SPEC §7): the one path a file takes to the Recycle Bin,
   * whoever asks — a Trash row's **Delete file…** or `Shift+Delete` on a selection. `ask(assets)`
   * opens the danger modal; nothing is sent until the person confirms it.
   *
   * - An asset the engine says has no file of its own (`delete_blocked`) is never asked about:
   *   alone, its reason is said in a toast; among others, it is reported as not deleted.
   * - The paths are read when the modal opens (`asset_detail.abs_path`) and those exact paths are
   *   what `delete_asset_files` is sent as `confirmed_paths` — the engine refuses the whole
   *   command if a file is elsewhere by then. An asset the app answers no path for is not sent.
   * - Every outcome is reported: a toast for what went, and the modal stays, listing each file
   *   that did not go with the engine's reason, until it is closed.
   */
  let { services }: { services: Services } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const reads = libraryResources(client);
  const remove = opMutation(client, "delete_asset_files", ["catalog"]);

  interface Asking {
    assets: readonly AssetSummary[];
    /** Assets that will not be sent, each with why. */
    unsent: { id: number; reason: string }[];
    /** Path by asset id, once read. */
    paths: Map<number, string> | undefined;
    failure: string | null;
    busy: boolean;
    result: string[];
  }
  let asking = $state.raw<Asking | null>(null);
  let names = new Map<number, string>();

  const nameOf = (id: number) => names.get(id) ?? `asset ${id}`;

  export function ask(targets: readonly AssetSummary[]): void {
    if (targets.length === 0 || asking?.busy) return;
    names = new Map(targets.map((a) => [a.id, a.name]));
    const free = targets.filter((a) => !a.delete_blocked);
    const blocked = targets.filter((a) => a.delete_blocked).map((a) => ({ id: a.id, reason: a.delete_blocked ?? "" }));
    if (free.length === 0) {
      const first = targets[0];
      toasts.show(targets.length === 1 ? `${first.name} cannot be deleted: ${first.delete_blocked}` : `None of these ${targets.length} assets can be deleted: ${first.delete_blocked}`, { tone: "warning" });
      return;
    }
    const mine: Asking = { assets: free, unsent: blocked, paths: undefined, failure: null, busy: false, result: [] };
    asking = mine;
    void locate(mine);
  }

  /** Read where each file is now: what the confirmation shows, and what the command will confirm. */
  async function locate(mine: Asking) {
    const found = await Promise.all(mine.assets.map((a) => cache.fetch(reads.detail(a.id))));
    if (asking !== mine) return; // answered for a dialog that has gone
    const failed = found.find((r) => r.data === undefined);
    if (failed) return void (asking = { ...mine, failure: failed.error?.message ?? "The app did not answer." });
    const paths = new Map<number, string>();
    const unsent = [...mine.unsent];
    found.forEach((r, i) => {
      const path = r.data?.abs_path;
      if (path) paths.set(mine.assets[i].id, path);
      else unsent.push({ id: mine.assets[i].id, reason: NO_PATH });
    });
    asking = paths.size === 0 ? { ...mine, unsent, failure: "No file could be located for what was selected." } : { ...mine, unsent, paths };
  }

  async function confirm() {
    const mine = asking;
    if (!mine?.paths || mine.busy) return;
    const asset_ids = [...mine.paths.keys()];
    const confirmed_paths = [...mine.paths.values()];
    asking = { ...mine, busy: true };
    try {
      const done = await mutations.run(remove, { asset_ids, confirmed_paths });
      const report = deleteReport(done.data.outcomes, nameOf, mine.unsent);
      if (report.deleted > 0) toasts.show(deletedToast(report.deleted, report.deleted === 1 ? nameOf(done.data.outcomes.find((o) => o.result === "deleted")!.asset_id) : undefined), { tone: "danger" });
      asking = report.kept.length > 0 ? { ...mine, busy: false, result: report.kept } : null;
    } catch (e) {
      // The whole command was refused (a file moved since it was confirmed, the engine is busy):
      // said in the dialog, where the person is looking. The paths are dropped — they are no
      // longer the ones to confirm — so Delete is not offered again on the same answer.
      if (!(e instanceof ApiError)) throw e;
      asking = { ...mine, busy: false, paths: undefined, failure: e.message };
    }
  }
</script>

<DeleteDialog
  open={asking !== null}
  names={asking?.assets.map((a) => a.name) ?? []}
  paths={asking?.paths ? [...asking.paths.values()] : undefined}
  failure={asking?.failure ?? null}
  busy={asking?.busy ?? false}
  result={asking?.result ?? []}
  onconfirm={confirm}
  oncancel={() => (asking = null)}
/>

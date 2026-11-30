<script lang="ts">
  import { ApiError } from "../api/client";
  import type { MatchCount } from "../api/generated";
  import { opMutation } from "../data/mutations";
  import { matchLine } from "../features/packages/packages";
  import { ConfirmDialog } from "../ui";
  import type { Services } from "./services.svelte";

  /**
   * **Retarget…** on the engine (UI-SPEC §11.6, §15): one flow wherever a pack's archive has gone —
   * its line in Packages and its row in Settings' EXTRACTED PACKS — WORKSPACE. `retarget(pack)`
   * asks the app for a file dialog (`pick_file`, `.unitypackage` only); where the app has none
   * (`503`) the refusal is said and nothing else happens. The chosen archive is counted
   * (`retarget_preview`) and nothing moves until the person has seen that count and said yes
   * (`retarget_package`). `busy` holds the ids of the packs with a request out.
   */
  let { services, busy = $bindable([]) }: { services: Services; busy?: number[] } = $props();

  // svelte-ignore state_referenced_locally
  const { client, mutations, toasts } = services;
  const write = opMutation(client, "retarget_package", ["catalog"]);

  type Pack = { id: number; name: string };
  /** A retarget awaiting the person's yes: the archive chosen and what it accounts for. */
  let asking = $state<{ pack: Pack; path: string; match: MatchCount } | null>(null);

  const signal = () => new AbortController().signal;

  /** Run a request for one pack: its controls wait, a refusal is said, the answer is returned. */
  async function forPack<T>(pack: Pack, work: () => Promise<T>): Promise<T | null> {
    busy = [...busy, pack.id];
    try {
      return await work();
    } catch (e) {
      if (!(e instanceof ApiError)) throw e;
      if (e.policy === "inline") toasts.error(e);
      return null;
    } finally {
      busy = busy.filter((id) => id !== pack.id);
    }
  }

  export async function retarget(pack: Pack): Promise<void> {
    let path: string | null | undefined;
    try {
      path = (await client.call("pick_file", { title: `Where is ${pack.name} now?`, extensions: ["unitypackage"] }, { signal: signal() })).data.path;
    } catch (e) {
      return services.report(e as ApiError);
    }
    if (!path) return; // cancelled
    const chosen = path;
    const preview = await forPack(pack, () => client.call("retarget_preview", { package_id: pack.id, path: chosen }, { signal: signal() }));
    if (preview) asking = { pack, path: chosen, match: preview.data };
  }

  async function apply() {
    const ask = asking;
    asking = null;
    if (!ask) return;
    if (await forPack(ask.pack, () => mutations.run(write, { package_id: ask.pack.id, path: ask.path }))) toasts.show(`${ask.pack.name} now points at ${ask.path}`);
  }
</script>

<ConfirmDialog
  open={asking !== null}
  title="Point the pack at this archive?"
  message={asking ? `${matchLine(asking.match.matched, asking.match.total)} in ${asking.path}. The count is evidence, not a verdict: a publisher's update can reshuffle them. Only where ${asking.pack.name}'s archive is changes — its assets, tags and extracted files stay as they are.` : ""}
  confirmLabel="Retarget"
  onconfirm={() => void apply()}
  oncancel={() => (asking = null)}
/>

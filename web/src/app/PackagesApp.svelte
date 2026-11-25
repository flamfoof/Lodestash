<script lang="ts">
  import { ApiError } from "../api/client";
  import type { MatchCount, PackageRow } from "../api/generated";
  import { libraryResources } from "../data/library";
  import { opMutation } from "../data/mutations";
  import { thresholdsOf, type AssetSummary } from "../features/asset/model";
  import { useResource } from "../data/query.svelte";
  import { opResource } from "../data/resources";
  import { matchLine } from "../features/packages/packages";
  import PackagesScreen from "../screens/PackagesScreen.svelte";
  import { ConfirmDialog } from "../ui";
  import type { Services } from "./services.svelte";

  /**
   * Packages on the engine (UI-SPEC §4, §15, §19): `package_overview`, and for the pack whose
   * stats are open `package_tree` and `package_details` (its tags, heaviest assets and exports,
   * the tiers from `get_settings`). **Add to Library** and **Keep cached** are
   * `set_package_pinned` / `set_package_keep_cached`; **Extract** is `unpack_package`, a job the
   * tray follows. **Retarget…** asks the app for a file dialog (`pick_file`, `.unitypackage`
   * only), counts how much of the pack the chosen archive accounts for (`retarget_preview`), and
   * moves nothing until the person has seen that count and said yes (`retarget_package`).
   */
  let {
    services,
    onbrowse,
    ontag,
    onasset,
    onunity,
    statsOf = null,
    onstatsopened,
  }: {
    services: Services;
    /** A pack whose stats were asked for from elsewhere (a pack-name link, Stats' pack line — UI-SPEC §15): opened once. */
    statsOf?: number | null;
    onstatsopened?: () => void;
    onbrowse: (pack: PackageRow) => void;
    /** TAGS IN THIS PACK: the Library on that pack, filtered to that tag. */
    ontag: (pack: PackageRow, tag: string) => void;
    /** HEAVIEST IN PACK: that asset, selected in the Library. */
    onasset: (pack: PackageRow, asset: AssetSummary) => void;
    onunity: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  const { client, cache, mutations, toasts } = services;
  const catalog = ["catalog"] as const;
  const writes = {
    pin: opMutation(client, "set_package_pinned", catalog),
    keep: opMutation(client, "set_package_keep_cached", catalog),
    extract: opMutation(client, "unpack_package", ["jobs", "catalog"]),
    retarget: opMutation(client, "retarget_package", catalog),
  };

  const overview = useResource(cache, () => opResource(client, "package_overview", {}, catalog));
  let statsId = $state<number | null>(null);
  $effect(() => {
    if (statsOf === null) return;
    statsId = statsOf;
    onstatsopened?.();
  });
  const tree = useResource(cache, () => (statsId === null ? null : opResource(client, "package_tree", { package_id: statsId }, catalog)));
  // `package_details` re-reads on a catalog change; the active project (its exported count) is config.
  const details = useResource(cache, () => (statsId === null ? null : opResource(client, "package_details", { package_id: statsId }, ["catalog", "config"])));
  const settings = useResource(cache, () => (statsId === null ? null : libraryResources(client).settings()));
  const stats = $derived(statsId === null ? null : (overview.data?.packages.find((p) => p.id === statsId) ?? null));
  let busy = $state<number[]>([]);
  /** A retarget awaiting the person's yes: the archive chosen and what it accounts for. */
  let asking = $state<{ pack: PackageRow; path: string; match: MatchCount } | null>(null);

  const signal = () => new AbortController().signal;

  /** Run a write for one pack: its controls wait, a refusal is said, the answer is returned. */
  async function forPack<T>(pack: PackageRow, work: () => Promise<T>): Promise<T | null> {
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

  async function pin(pack: PackageRow, pinned: boolean) {
    if (await forPack(pack, () => mutations.run(writes.pin, { package_id: pack.id, pinned }))) toasts.show(pinned ? `Added ${pack.name} to the library — its own entry under LIBRARIES` : `${pack.name} is no longer its own library entry`);
  }

  async function keep(pack: PackageRow, on: boolean) {
    if (await forPack(pack, () => mutations.run(writes.keep, { package_id: pack.id, keep: on }))) toasts.show(on ? `${pack.name}'s extracted files are kept` : `${pack.name}'s extracted files may be reclaimed`, { tone: on ? "gold" : "muted" });
  }

  async function extract(pack: PackageRow) {
    if (await forPack(pack, () => mutations.run(writes.extract, { package_id: pack.id }))) toasts.show(`Extracting ${pack.name} — it runs in the background`);
  }

  async function retarget(pack: PackageRow) {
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

  async function applyRetarget() {
    const ask = asking;
    asking = null;
    if (!ask) return;
    if (await forPack(ask.pack, () => mutations.run(writes.retarget, { package_id: ask.pack.id, path: ask.path }))) toasts.show(`${ask.pack.name} now points at ${ask.path}`);
  }
</script>

<PackagesScreen
  packages={overview.data?.packages ?? []}
  loading={overview.data === undefined && overview.error === null}
  failure={overview.data === undefined ? (overview.error?.message ?? null) : null}
  {stats}
  folders={tree.data?.folders ?? null}
  foldersError={tree.data === undefined ? (tree.error?.message ?? null) : null}
  details={details.data ?? null}
  detailsError={details.data === undefined ? (details.error?.message ?? null) : null}
  thresholds={settings.data ? thresholdsOf(settings.data) : null}
  {busy}
  onstats={(pack) => (statsId = pack.id)}
  onclosestats={() => (statsId = null)}
  onbrowse={(pack) => {
    statsId = null;
    onbrowse(pack);
  }}
  ontag={(pack, tag) => {
    statsId = null;
    ontag(pack, tag);
  }}
  onasset={(pack, asset) => {
    statsId = null;
    onasset(pack, asset);
  }}
  onpin={(pack, on) => void pin(pack, on)}
  onkeep={(pack, on) => void keep(pack, on)}
  onextract={(pack) => void extract(pack)}
  onretarget={(pack) => void retarget(pack)}
  {onunity}
  onretry={() => void overview.refetch()}
/>

<ConfirmDialog
  open={asking !== null}
  title="Point the pack at this archive?"
  message={asking ? `${matchLine(asking.match.matched, asking.match.total)} in ${asking.path}. The count is evidence, not a verdict: a publisher's update can reshuffle them. Only where ${asking.pack.name}'s archive is changes — its assets, tags and extracted files stay as they are.` : ""}
  confirmLabel="Retarget"
  onconfirm={() => void applyRetarget()}
  oncancel={() => (asking = null)}
/>

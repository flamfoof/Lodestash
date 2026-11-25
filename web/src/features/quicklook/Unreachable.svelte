<script lang="ts">
  import type { Unreachable } from "../../api/generated";
  import { Button, PathWell, StagePanel, Text } from "../../ui";
  import type { Locator } from "../relink/locate.svelte";
  import LocateSteps from "../relink/LocateSteps.svelte";
  import { ago } from "../settings/settings";

  /**
   * Quick Look's honest panel for an asset whose file cannot be reached (UI-SPEC §11.1, §14), as
   * the prototype draws it (contract state `quicklook+unreachable`): over the hatched stage, a
   * raised panel — *This file isn't reachable*, where the asset is and why, the DECLARED PATH in a
   * well with **⧉ Copy path**, then the way back and a line saying which is which.
   *
   * A **missing** file (a scan could not find it) is offered both: **⌕ Locate…** — the one-file
   * relink (`locator`: the file dialog or a typed path, the engine's verdict before anything is
   * written, **Relink** only on the same bytes) — and **Relink library…**, for when its whole
   * folder moved. An **unavailable library** is offered Relink library… alone: every file of it is
   * away, and one file cannot be relinked into a folder that is not there. Relink library… goes to
   * Settings → WATCHED SOURCES, the one place that commits a library relink. Nothing on disk moves.
   */
  let {
    name,
    assetId,
    pack = null,
    unreachable,
    locator = null,
    onrelinklibrary,
    oncopy,
  }: {
    /** The asset's name. */
    name: string;
    assetId: number;
    /** Its pack's name, said after its library's. */
    pack?: string | null;
    unreachable: Unreachable;
    /** The one-file relink's flow; null leaves ⌕ Locate… inert, saying so. */
    locator?: Locator | null;
    onrelinklibrary?: () => void;
    oncopy?: (path: string) => void;
  } = $props();

  const missing = $derived(unreachable.why === "missing");
  const where = $derived(pack ? `${unreachable.library} · ${pack}` : unreachable.library);
  // A scan does not record when it last saw a file, so a missing one states no time; a library's
  // folder does (`since`).
  const why = $derived(
    missing
      ? `${where} — not found where the library last saw it.`
      : `${where} — the library's folder cannot be reached${unreachable.since != null ? `, last there ${ago(unreachable.since)}` : ""}.`,
  );
  const target = $derived({ asset_id: assetId, name });
  const still = $derived(locator?.waiting?.asset_id === assetId ? locator.waiting : null);
  const stepping = $derived(locator !== null && (locator.typingFor === assetId || locator.judged?.asset_id === assetId || still !== null));
</script>

<StagePanel
  title="This file isn't reachable"
  role="group"
  aria-label="{name}'s file is not reachable"
  data-unreachable-panel={unreachable.why}
  data-anchor="quicklook.unreachable"
  panelAttrs={{ "data-anchor": "quicklook.unreachable.panel" }}
  titleAttrs={{ "data-anchor": "quicklook.unreachable.title" }}
>
  <Text variant="lead">{why}</Text>
  <PathWell label="DECLARED PATH" path={unreachable.path} pathAttrs={{ "data-unreachable-path": "", "data-anchor": "quicklook.unreachable.path" }}>
    {#snippet action()}<Button size="sm" onclick={() => oncopy?.(unreachable.path)}>⧉ Copy path</Button>{/snippet}
  </PathWell>
  <div class="actions">
    {#if missing}
      <span class="half">
        <Button
          size="block-md"
          variant="primary"
          disabled={locator?.busy}
          unavailable={locator ? undefined : "Locating a file is not available here"}
          onclick={() => void locator?.locate(target)}
          data-anchor="quicklook.locate">⌕ Locate…</Button
        >
      </span>
    {/if}
    <span class="half">
      <Button size="block-md" variant={missing ? "outline-gold" : "primary"} onclick={() => onrelinklibrary?.()} data-anchor={missing ? "quicklook.relink" : undefined}>Relink library…</Button>
    </span>
  </div>
  <Text variant="note">
    {#if missing}Locate… relinks this one file when its bytes match; Relink library… when the whole folder moved.{:else}Relink library… points the library at where its folder is now; nothing on disk moves.{/if}
  </Text>
  {#if missing && locator && stepping}
    <div class="steps">
      <LocateSteps
        {name}
        typing={locator.typingFor === assetId}
        verdict={locator.judged?.asset_id === assetId ? locator.judged.verdict : null}
        waiting={still?.message ?? null}
        busy={locator.busy}
        onpath={(path) => void locator?.judge(target, path)}
        onretry={() => still && void locator?.judge(target, still.path)}
        onrelink={(verdict) => void locator?.relink(target, verdict)}
        oncancel={() => locator?.reset()}
      />
    </div>
  {/if}
</StagePanel>

<style>
  /* Layout only, in the panel. */
  .actions {
    display: flex;
    gap: var(--space-8);
  }

  .half {
    display: flex;
    flex: 1;
    min-width: 0;
  }

  .steps {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }
</style>

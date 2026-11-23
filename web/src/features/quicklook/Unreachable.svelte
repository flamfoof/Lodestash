<script lang="ts">
  import type { Unreachable } from "../../api/generated";
  import { Button, Text } from "../../ui";
  import type { Locator } from "../relink/locate.svelte";
  import LocateSteps from "../relink/LocateSteps.svelte";
  import { ago } from "../settings/settings";

  /**
   * Quick Look's honest panel for an asset whose file cannot be reached (UI-SPEC §11.1, §14): *"This
   * file isn't reachable"*, its library and why — a scan could not find the file, or the library's
   * folder is away (and since when it was last there) — the declared path, and the way back:
   * **Locate…** for a missing file (the one-file relink, `locator`: the file dialog or a typed
   * path, the engine's verdict before anything is written, **Relink** only on the same bytes);
   * **Relink library…** for an unavailable library, which goes to Settings → WATCHED SOURCES, the
   * one place that commits a library relink; and **Copy path** for both. Nothing on disk moves.
   */
  let {
    name,
    assetId,
    unreachable,
    locator = null,
    onrelinklibrary,
    oncopy,
  }: {
    /** The asset's name. */
    name: string;
    assetId: number;
    unreachable: Unreachable;
    /** The one-file relink's flow; null offers no Locate… (a specimen). */
    locator?: Locator | null;
    onrelinklibrary?: () => void;
    oncopy?: (path: string) => void;
  } = $props();

  const missing = $derived(unreachable.why === "missing");
  const why = $derived(
    missing
      ? `In ${unreachable.library} — a scan could not find it where the catalog has it. Its tags, history and collections are all still here.`
      : `${unreachable.library}'s folder cannot be reached${unreachable.since != null ? ` — last there ${ago(unreachable.since)}` : ""}. Everything the catalog knows still reads.`,
  );
  const target = $derived({ asset_id: assetId, name });
  const mine = $derived(locator !== null);
  const still = $derived(locator?.waiting?.asset_id === assetId ? locator.waiting : null);
</script>

<div class="panel" role="group" aria-label="{name}'s file is not reachable" data-unreachable-panel={unreachable.why}>
  <span class="x" aria-hidden="true">✕</span>
  <Text variant="lead">This file isn't reachable</Text>
  <Text variant="note">{why}</Text>
  <span class="path"><Text variant="code" data-unreachable-path="">{unreachable.path}</Text></span>
  <div class="actions">
    {#if missing}
      {#if locator}<Button size="sm" variant="outline-gold" disabled={locator.busy} onclick={() => void locator?.locate(target)}>Locate…</Button>{/if}
    {:else}
      <Button size="sm" variant="outline-gold" onclick={() => onrelinklibrary?.()}>Relink library…</Button>
    {/if}
    <Button size="sm" onclick={() => oncopy?.(unreachable.path)}>Copy path</Button>
  </div>
  {#if missing && mine && locator}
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
</div>

<style>
  /* Layout only, in Quick Look's stage. */
  .panel {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-8);
    width: 100%;
    height: 100%;
    padding: var(--space-26);
    overflow-y: auto;
    text-align: left;
  }

  /* The card's plate, at the stage's size: shape and words, not colour alone. */
  .x {
    font-family: var(--ff-mono);
    font-size: var(--fs-28);
    line-height: 1;
    color: var(--ls-warning);
  }

  .path {
    max-width: 100%;
    overflow-wrap: anywhere;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-8);
  }

  .steps {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    width: 100%;
  }
</style>

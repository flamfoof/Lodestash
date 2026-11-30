<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * What a run is doing, a line per step as it comes — the staging tray's running state (UI-SPEC
   * §16.2: resolve → overwrite/skip note → missing-links warning → copying → done). Small mono
   * lines in the dim tone, each rising in as it is added; the block keeps room for three so the
   * dock does not jump as they arrive. A polite live region: a reader hears each line once.
   * `lineAttrs` reaches the first line (the contract gate marks it).
   */
  let {
    lines,
    lineAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    lines: readonly string[];
    lineAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<div class="log" role="log" aria-live="polite" {...rest}>
  {#each lines as line, i (i)}<div class="line" {...i === 0 ? lineAttrs : {}}>{line}</div>{/each}
</div>

<style>
  .log {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-height: var(--run-log-min-h);
    padding: var(--space-2) 0;
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .line {
    animation: rise var(--dur-200) ease;
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(var(--space-4));
    }
  }
</style>

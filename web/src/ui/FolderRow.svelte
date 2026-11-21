<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";

  /**
   * A folder on disk, as the Connect wizard shows one (UI-SPEC §17): its name over its path in
   * mono, on the recess colour, with what it was found to be at the end — a short `badge` over a
   * mono `meta` line.
   * - `choice` — one that can be picked: a button with a gold ▸, warming to gold under the pointer;
   *   the badge is verdant ("✓ Unity project").
   * - `off` — one that cannot: dimmed, on a fainter edge, disabled; the badge says why ("✕ not a
   *   project").
   * - `found` — the folder that was picked, said back: a green diamond, on a green hairline, not a
   *   control.
   * `markAttrs`, `nameAttrs`, `pathAttrs`, `badgeAttrs`, `metaAttrs` reach the parts (the contract
   * gate marks them).
   */
  let {
    name,
    path,
    badge,
    meta,
    kind = "choice",
    markAttrs = {},
    nameAttrs = {},
    pathAttrs = {},
    badgeAttrs = {},
    metaAttrs = {},
    ...rest
  }: HTMLButtonAttributes & {
    name: string;
    path: string;
    badge?: string;
    meta?: string;
    kind?: "choice" | "off" | "found";
    markAttrs?: Record<`data-${string}`, string | undefined>;
    nameAttrs?: Record<`data-${string}`, string | undefined>;
    pathAttrs?: Record<`data-${string}`, string | undefined>;
    badgeAttrs?: Record<`data-${string}`, string | undefined>;
    metaAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

{#snippet body()}
  {#if kind === "found"}
    <i class="gem" aria-hidden="true" {...markAttrs}></i>
  {:else}
    <span class="mark" aria-hidden="true" {...markAttrs}>▸</span>
  {/if}
  <span class="text">
    <span class="name"><span {...nameAttrs}>{name}</span></span>
    <span class="path" title={path} {...pathAttrs}>{path}</span>
  </span>
  {#if badge || meta}
    <span class="end">
      {#if badge}<span class="badge" {...badgeAttrs}>{badge}</span>{/if}
      {#if meta}<span class="meta" {...metaAttrs}>{meta}</span>{/if}
    </span>
  {/if}
{/snippet}

{#if kind === "found"}
  <div class="row found" {...rest as Record<string, unknown>}>{@render body()}</div>
{:else}
  <button type="button" class="row {kind}" disabled={kind === "off"} {...rest}>{@render body()}</button>
{/if}

<style>
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-12);
    width: 100%;
    padding: var(--space-10) var(--space-14);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
    text-align: left;
    transition: border-color var(--dur-120) ease;
  }

  .choice:hover:not(:disabled) {
    border-color: var(--ls-gold);
  }

  .off {
    border-color: var(--ls-overlay);
    cursor: not-allowed;
  }

  .found {
    gap: var(--space-10);
    border-color: var(--ls-success-a35);
  }

  .mark {
    flex: none;
    font-size: var(--fs-14);
    color: var(--ls-gold);
  }

  .gem {
    flex: none;
    width: var(--space-8);
    height: var(--space-8);
    border-radius: var(--r-2);
    background: var(--ls-success);
    transform: rotate(45deg);
  }

  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .name {
    font-size: var(--fs-13);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .off .name {
    color: var(--ls-text-dim);
  }

  .path {
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .end {
    display: flex;
    flex: none;
    flex-direction: column;
    align-items: flex-end;
  }

  .badge {
    font-size: var(--fs-11);
    font-weight: var(--fw-600);
    color: var(--ls-success);
  }

  .off .badge {
    color: var(--ls-text-dim);
  }

  .meta {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }
</style>

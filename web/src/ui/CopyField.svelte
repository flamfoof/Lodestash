<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * A value to take somewhere else, under its caps label: the MCP card's ENDPOINT (`arcane`) and
   * ACCESS TOKEN (`gold`) — one mono line in a sunken box, cut with an ellipsis (the whole value is
   * its tooltip), and its buttons (⧉ Copy, ↻ Regenerate) at the end. `wrap` lets a long value — a
   * host's command line — break instead. `attrs` reaches the parts by name.
   */
  let {
    label,
    value,
    tone = "arcane",
    wrap = false,
    actions,
    attrs = {},
  }: {
    label: string;
    value: string;
    tone?: "arcane" | "gold" | "plain";
    wrap?: boolean;
    actions?: Snippet;
    attrs?: Partial<Record<"field" | "label" | "box" | "value", string | undefined>>;
  } = $props();

  const uid = $props.id();
</script>

<div class="field" role="group" aria-labelledby="{uid}-l" data-anchor={attrs.field}>
  <div class="label" id="{uid}-l" data-anchor={attrs.label}>{label}</div>
  <div class="box" data-anchor={attrs.box}>
    <span class="value {tone}" class:wrap title={wrap ? undefined : value} data-anchor={attrs.value}>{value}</span>
    {#if actions}<span class="actions">{@render actions()}</span>{/if}
  </div>
</div>

<style>
  .label {
    margin-bottom: var(--space-4);
    font-size: var(--fs-9);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
  }

  .box {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-7) var(--space-11);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
  }

  .value {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: all;
  }

  .wrap {
    overflow-wrap: anywhere;
    white-space: normal;
  }

  .arcane {
    color: var(--ls-arcane-bright);
  }

  .gold {
    color: var(--ls-gold-bright);
  }

  .plain {
    color: var(--ls-text-muted);
  }

  .actions {
    display: flex;
    flex: none;
    gap: var(--space-6);
  }
</style>

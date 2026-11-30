<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * A raised line inside a section card (Stats, UI-SPEC §8.1), in two forms:
   * - `pick` — something to go and look at (a heaviest asset): `lead` (its tier), a bold name over
   *   a mono line, and a mono figure at the far end. The whole line is a button; its edge turns
   *   gold under the pointer.
   * - `note` — an observation with somewhere to go (an insight): a mark in the note's colour (the
   *   icon ladder's 16 rung, in a slot of its own — DESIGN-GUIDELINES §5), the sentence, and its one action as a link in that colour.
   * `attrs` reaches the parts by name (the contract gate marks them).
   */
  let {
    variant,
    title,
    detail,
    value,
    lead,
    icon,
    tone = "gold",
    action,
    onclick,
    attrs = {},
    children,
  }: {
    variant: "pick" | "note";
    /** `pick`: the name. */
    title?: string;
    /** `pick`: the mono line under it (absent: the name stands alone). */
    detail?: string;
    /** `pick`: the figure at the far end. */
    value?: string;
    lead?: Snippet;
    /** `note`: its mark. */
    icon?: IconName;
    tone?: "warning" | "gold" | "arcane" | "model";
    /** `note`: where it leads. */
    action?: { label: string; onclick: () => void };
    /** `pick`: the line was pressed. */
    onclick?: () => void;
    attrs?: Partial<Record<"row" | "title" | "detail" | "value" | "mark" | "text" | "action", string | undefined>>;
    /** `note`: the sentence. */
    children?: Snippet;
  } = $props();
</script>

{#if variant === "pick"}
  <button type="button" class="inset pick" {onclick} data-anchor={attrs.row}>
    {@render lead?.()}
    <span class="text">
      <span class="title" data-anchor={attrs.title}>{title}</span>
      {#if detail !== undefined}<span class="detail" data-anchor={attrs.detail}>{detail}</span>{/if}
    </span>
    <span class="value" data-anchor={attrs.value}>{value}</span>
  </button>
{:else}
  <div class="inset note {tone}" data-anchor={attrs.row}>
    <span class="mark" data-anchor={attrs.mark}>{#if icon}<Icon name={icon} size="16" />{/if}</span>
    <span class="sentence" data-anchor={attrs.text}>{@render children?.()}</span>
    {#if action}<button type="button" class="go" onclick={action.onclick} data-anchor={attrs.action}>{action.label}</button>{/if}
  </div>
{/if}

<style>
  /* No stated width: its column stretches it. A button with a percentage width counts for nothing
     when the browser sizes that column from its content, and the row's long lines must count. */
  .inset {
    display: flex;
    gap: var(--space-9);
    background: var(--ls-surface-raised);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
    text-align: left;
  }

  .pick {
    align-items: center;
    padding: var(--space-6) var(--space-10);
    transition: border-color var(--dur-120) ease;
  }

  .pick:hover {
    border-color: var(--ls-gold);
  }

  .text {
    display: block;
    flex: 1;
    min-width: 0;
  }

  .title,
  .detail {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .title {
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .detail {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .value {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
    white-space: nowrap;
  }

  .note {
    align-items: flex-start;
    padding: var(--space-8) var(--space-10);
    font-size: var(--fs-12);
    color: var(--ls-text);
  }

  .warning {
    --accent: var(--ls-warning);
  }

  .gold {
    --accent: var(--ls-gold);
  }

  .arcane {
    --accent: var(--ls-arcane);
  }
  .model {
    --accent: var(--ls-type-model);
  }

  .mark {
    display: flex;
    flex: none;
    color: var(--accent);
  }

  .sentence {
    flex: 1;
  }

  .go {
    flex: none;
    font-size: var(--fs-11);
    font-weight: var(--fw-600);
    color: var(--accent);
    white-space: nowrap;
  }

  .go:hover {
    color: var(--ls-gold-bright);
  }
</style>

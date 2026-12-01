<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A tag written **as stored** — `namespace:value`, in mono — as the tag editor draws it
   * (contract states `tags`, `tags+set`): `mine` the person's own (gold on a faint gold fill),
   * `ai` a model's (arcane outline), `imported` an importer's (slate outline), and `offer` a tag
   * the vocabulary offers to add (a dashed outline; a `<button>` when `onclick` is given). Who
   * wrote a tag is also said in words beside it — never by the colour alone.
   *
   * The approval prompt's diff (UI-SPEC §11.6b, R9; contract state `approval`): `add` a tag a
   * request would add (green hairline), `remove` one it would take off (red hairline, struck
   * through), `keep` one that is there before and after (slate) — the label carries `+` / `−`, so
   * the change is said in more than its colour.
   */
  let {
    label,
    tone = "mine",
    onclick,
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    label: string;
    tone?: "mine" | "ai" | "imported" | "offer" | "add" | "remove" | "keep";
    onclick?: (event: MouseEvent) => void;
  } = $props();
</script>

<svelte:element this={onclick ? "button" : "span"} type={onclick ? "button" : undefined} class="key {tone}" {onclick} {...rest}>{label}</svelte:element>

<style>
  .key {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    padding: var(--space-1) var(--space-9);
    border: 1px solid transparent;
    border-radius: var(--r-pill);
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    white-space: pre;
    transition:
      border-color var(--dur-120) ease,
      color var(--dur-120) ease;
  }

  .mine {
    color: var(--ls-gold);
    background: var(--ls-gold-a10);
    border-color: var(--ls-gold-a45);
  }

  .ai {
    color: var(--ls-arcane-bright);
    border-color: var(--ls-arcane-a40);
  }

  .imported {
    color: var(--ls-status-unidentified);
    border-color: var(--ls-border-strong);
  }

  .offer {
    color: var(--ls-text-muted);
    border: 1px dashed var(--ls-border-strong);
  }

  .add {
    color: var(--ls-success);
    border-color: var(--ls-success-a45);
  }

  .remove {
    color: var(--ls-danger);
    border-color: var(--ls-danger-a40);
    text-decoration: line-through;
  }

  .keep {
    color: var(--ls-text-muted);
    border-color: var(--ls-border-strong);
  }

  button.offer:hover:not([aria-disabled="true"]) {
    color: var(--ls-gold);
    border-color: var(--ls-gold);
  }
</style>

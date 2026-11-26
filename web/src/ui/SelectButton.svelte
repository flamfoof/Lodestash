<script lang="ts" generics="V extends string">
  import type { Snippet } from "svelte";

  /**
   * A choice drawn as the prototype draws one in a row of controls — a face that names what is
   * chosen, with ▾ — over a native `<select>` that takes the press and the keys (the OS draws the
   * open list, so it stays keyboard- and screen-reader-correct). The face is the drawing: `face`
   * may colour its parts (Mapping's library switcher: the name, `● active` in green); without it
   * the chosen option's label is shown.
   *
   * - `size="md"` — Mapping's library switcher (5/11 px, 12 px, the overlay fill on the stronger
   *   edge, a 6 px corner, its parts 8 px apart);
   * - `size="mono"` — a rule's match type (4/8 px, mono 11 px, muted, its parts 6 px apart);
   * - `size="sm"` — the pager's assets-per-page (the same box in the UI face: `100 per page ▾`).
   *
   * `faceAttrs` reaches the face (the contract measures it), `selectAttrs` the native select. The
   * keyboard's focus ring is drawn on the face.
   */
  let {
    options,
    value,
    onchange,
    label,
    size = "md",
    disabled = false,
    face,
    faceAttrs = {},
    selectAttrs = {},
  }: {
    options: readonly { value: V; label: string }[];
    value: V;
    onchange?: (value: V) => void;
    /** The select's accessible name. */
    label: string;
    size?: "md" | "mono" | "sm";
    disabled?: boolean;
    face?: Snippet;
    faceAttrs?: Record<string, string | undefined>;
    selectAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();

  const shown = $derived(options.find((o) => o.value === value)?.label ?? value);
</script>

<span class="select-button {size}" class:disabled {...faceAttrs}>
  {#if face}{@render face()}{:else}<span>{shown}</span>{/if}
  <span class="caret" aria-hidden="true">▾</span>
  <select aria-label={label} {value} {disabled} {...selectAttrs} onchange={(e) => onchange?.((e.currentTarget as HTMLSelectElement).value as V)}>
    {#each options as option (option.value)}
      <option value={option.value}>{option.label}</option>
    {/each}
  </select>
</span>

<style>
  .select-button {
    position: relative;
    display: inline-flex;
    flex: none;
    align-items: center;
    background: var(--ls-overlay);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-6);
    white-space: nowrap;
    cursor: pointer;
  }

  .select-button:hover:not(.disabled) {
    border-color: var(--ls-text-dim);
  }

  .select-button:has(select:focus-visible) {
    box-shadow: var(--ring-focus);
  }

  .md {
    gap: var(--space-8);
    padding: var(--space-5) var(--space-11);
    font-size: var(--fs-12);
    color: var(--ls-text);
  }

  .mono {
    gap: var(--space-6);
    padding: var(--space-4) var(--space-8);
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
  }

  .sm {
    gap: var(--space-6);
    padding: var(--space-4) var(--space-8);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
  }

  .disabled {
    opacity: var(--op-35);
    cursor: default;
  }

  .caret {
    font-size: var(--fs-9);
    color: var(--ls-text-dim);
  }

  /* The native control, over the whole face: it takes the press, the keys and the open list. */
  select {
    position: absolute;
    inset: 0;
    width: 100%;
    opacity: 0;
    cursor: inherit;
  }

  option {
    background: var(--ls-overlay);
    color: var(--ls-text);
  }
</style>

<script lang="ts" generics="V extends string">
  import type { HTMLSelectAttributes } from "svelte/elements";

  /**
   * A native `<select>` (the OS draws the open list, which keeps it keyboard- and screen-reader-
   * correct for free) in the prototype's toolbar styling. `label` is its accessible name; the
   * options' own text carries the visible context ("sort · default").
   * The prototype never styled its select's font, so it measures Arial there; the app's select
   * uses the UI font (docs/design/DEVIATIONS.md, `library.sort`).
   *
   * `unavailable` is why it cannot be changed now, drawn as `Button`'s is — struck through, at
   * 35 % (DESIGN-GUIDELINES: dimness alone never carries a state) — and, unlike `disabled`, kept in
   * the tab order with the reason as its tooltip (`aria-disabled`): it does not open and its keys
   * change nothing, so the choice shown stays the one kept.
   */
  let {
    options,
    value = $bindable(),
    onchange,
    label,
    unavailable,
    title,
    ...rest
  }: Omit<HTMLSelectAttributes, "onchange" | "value"> & {
    options: { value: V; label: string }[];
    value: V;
    onchange?: (value: V) => void;
    label: string;
    unavailable?: string;
  } = $props();

  const inert = $derived(unavailable !== undefined);

  /** While inert: the pointer does not open it, and no key but Tab moves or changes it. */
  function hold(event: Event) {
    if (!inert) return;
    if (event instanceof KeyboardEvent && event.key === "Tab") return;
    event.preventDefault();
  }
</script>

<select
  class="select"
  class:struck={inert}
  aria-label={label}
  aria-disabled={inert ? "true" : undefined}
  title={unavailable ?? title}
  bind:value
  onmousedown={hold}
  onkeydown={hold}
  onchange={() => onchange?.(value)}
  {...rest}
>
  {#each options as option (option.value)}
    <option value={option.value}>{option.label}</option>
  {/each}
</select>

<style>
  .select {
    flex-shrink: 0;
    padding: var(--space-4) var(--space-8);
    background: var(--ls-overlay);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-6);
    color: var(--ls-text-muted);
    font-size: var(--fs-11);
    /* The prototype's select is 24 px tall in the browser's default font; in the UI font the
       control's intrinsic height grows, so the box is pinned to the drawn one. */
    height: var(--space-24);
    line-height: normal;
    outline: none;
    cursor: pointer;
  }

  .select:hover {
    border-color: var(--ls-text-dim);
  }

  /* Inert, with a reason to read: marked by shape too, as the prototype draws the AI ranking's. */
  .select.struck {
    opacity: var(--op-35);
    text-decoration: line-through;
    cursor: default;
  }

  .select.struck:hover {
    border-color: var(--ls-border-strong);
  }

  option {
    background: var(--ls-overlay);
    color: var(--ls-text);
  }
</style>

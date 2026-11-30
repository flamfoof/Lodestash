<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import TypeMark, { type TypeTone } from "./TypeMark.svelte";

  /**
   * One entry of an archive in the pack browser's list (UI-SPEC §4; contract states `unity+pack…`):
   * a 28 px row — a 16 px tick (the Unity green when ticked), the type's diamond (an 8 px gap where
   * the entry has no type Lodestash catalogues), the name, `✓ extracted` in green where its bytes
   * are in the workspace already, `not importable` in amber where an ⇢ Add to project could not
   * carry it (a prefab, a script — the assets it uses were imported), then two right-aligned mono
   * columns (its size; a sound's length or a picture's dimensions).
   *
   * The tick is a native checkbox and the name a toggle button (`aria-pressed`: its preview is
   * shown) — a press anywhere else on the row is the name's. The row shown takes the rail's
   * selection: the overlay fill and the green left edge.
   * `attrs` reaches the parts by name (the contract gate marks them).
   */
  let {
    name,
    ticked = false,
    shown = false,
    kind = null,
    extracted = false,
    notImportable = false,
    size = "",
    third = "",
    ontick,
    onshow,
    attrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    name: string;
    ticked?: boolean;
    /** Its preview is the one in the pane. */
    shown?: boolean;
    kind?: { tone: TypeTone; label: string } | null;
    extracted?: boolean;
    /** The last ⇢ Add to project could not carry it (`EntriesImported.not_importable_guids`). */
    notImportable?: boolean;
    size?: string;
    third?: string;
    ontick?: (ticked: boolean) => void;
    onshow?: () => void;
    attrs?: Partial<Record<"tick" | "type" | "name" | "extracted" | "skipped" | "size" | "third", string | undefined>>;
  } = $props();
</script>

<!-- The row's own press is the pointer's shortcut to the name's button, which the keyboard has. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="row" class:shown onclick={() => onshow?.()} {...rest}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <span class="tick" class:on={ticked} title="Pick for Extract selected" data-anchor={attrs.tick} onclick={(e) => e.stopPropagation()}>
    <input type="checkbox" aria-label="Pick {name}" checked={ticked} onchange={(e) => ontick?.(e.currentTarget.checked)} />
    {#if ticked}<span class="check" aria-hidden="true"></span>{/if}
  </span>
  {#if kind}<TypeMark tone={kind.tone} label={kind.label} data-anchor={attrs.type} />{:else}<span class="untyped" aria-hidden="true" data-anchor={attrs.type}></span>{/if}
  <button
    type="button"
    class="name"
    aria-pressed={shown}
    onclick={(e) => {
      e.stopPropagation();
      onshow?.();
    }}
    data-anchor={attrs.name}>{name}</button
  >
  <span class="fill"></span>
  {#if extracted}<span class="extracted" data-anchor={attrs.extracted}>✓ extracted</span>{/if}
  {#if notImportable}<span class="skipped" title="⇢ Add to project brought the assets it uses, not it: Unity builds it from them" data-anchor={attrs.skipped}>not importable</span>{/if}
  <span class="figure size" data-anchor={attrs.size}>{size}</span>
  <span class="figure third" data-entry-third={third || undefined} data-anchor={attrs.third}>{third}</span>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-9);
    height: var(--pack-row-h);
    padding: 0 var(--space-20) 0 var(--space-24);
    border-left: var(--bw-2) solid transparent;
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
    cursor: pointer;
  }

  .row:hover {
    background: var(--ls-surface-raised);
  }

  .shown,
  .shown:hover {
    color: var(--ls-text);
    background: var(--ls-overlay);
    border-left-color: var(--ls-success);
  }

  .tick {
    position: relative;
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: var(--space-16);
    height: var(--space-16);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-4);
    color: var(--ls-on-success);
  }

  .tick.on {
    background: var(--ls-success);
    border-color: var(--ls-success);
  }

  .tick:has(input:focus-visible) {
    box-shadow: var(--ring-focus);
  }

  /* The real input covers the tick: it takes the click, the focus and the keyboard. */
  input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }

  .check {
    width: var(--space-4);
    height: var(--space-8);
    margin-top: calc(var(--space-2) * -1);
    border: solid currentColor;
    border-width: 0 var(--bw-2) var(--bw-2) 0;
    transform: rotate(45deg);
    pointer-events: none;
  }

  .untyped {
    flex: none;
    width: var(--space-8);
    height: var(--space-8);
  }

  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .fill {
    flex: 1;
  }

  .extracted,
  .skipped {
    font-size: var(--fs-10);
    color: var(--ls-success);
    white-space: nowrap;
  }

  .skipped {
    color: var(--ls-warning);
  }

  .figure {
    flex: none;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    text-align: right;
    white-space: nowrap;
  }

  .size {
    width: var(--pack-size-w);
  }

  .third {
    width: var(--pack-third-w);
  }
</style>

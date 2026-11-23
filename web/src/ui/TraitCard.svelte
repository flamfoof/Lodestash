<script lang="ts">
  import PillButton from "./PillButton.svelte";

  /**
   * One trait of the person's vocabulary (UI-SPEC §9.1): its chip in its own colour (glyph and
   * name), what it applies to, how many assets carry it, its usage note in quotes, then its
   * actions — **✦ teaching identifier / ⏸ paused** (a toggle), **⌕ find tagged**, **✎ style** (opens
   * the six colours and eight glyphs in place) and ✕ at the end. An `<article>` named by the
   * trait; every control is a button, a tab stop in reading order.
   *
   * `tint` is the trait's own colour from data, with its fill and edge; `palette` and `glyphs` are what ✎ style
   * offers. `attrs` reaches the parts by name (the contract gate marks them).
   */
  let {
    name,
    glyph,
    tint,
    scope,
    count,
    usage,
    teach,
    styleOpen = false,
    palette = [],
    glyphs = [],
    current = { color: null, glyph: null },
    busy = false,
    attrs = {},
    onteach,
    onfind,
    onstyle,
    oncolor,
    onglyph,
    ondelete,
    ...rest
  }: Record<`data-${string}`, string | number | undefined> & {
    name: string;
    glyph?: string | null;
    /** The trait's colour, its 15 % fill and its 30 % edge, as CSS. */
    tint: { fg: string; bg: string; bd: string };
    scope: string;
    count: string;
    usage?: string;
    teach: boolean;
    styleOpen?: boolean;
    palette?: readonly { value: string; css: string; label: string }[];
    glyphs?: readonly string[];
    current?: { color: string | null; glyph: string | null };
    busy?: boolean;
    attrs?: Partial<Record<"card" | "chip" | "scope" | "count" | "usage" | "teach" | "find" | "style" | "delete", string | undefined>>;
    onteach?: () => void;
    onfind?: () => void;
    onstyle?: () => void;
    oncolor?: (value: string) => void;
    onglyph?: (glyph: string) => void;
    ondelete?: () => void;
  } = $props();
</script>

<article class="trait" aria-label={name} style:--trait={tint.fg} style:--trait-bg={tint.bg} style:--trait-bd={tint.bd} data-anchor={attrs.card} {...rest}>
  <div class="top">
    <span class="chip" data-anchor={attrs.chip}>{#if glyph}<span aria-hidden="true">{glyph}</span>{/if}<span>{name}</span></span>
    <span class="scope" data-anchor={attrs.scope}>{scope}</span>
    <span class="count" data-anchor={attrs.count}>{count}</span>
  </div>
  {#if usage}<div class="usage">“<span data-anchor={attrs.usage}>{usage}</span>”</div>{/if}
  {#if styleOpen}
    <div class="style" role="group" aria-label="Style of {name}">
      <div class="style-row">
        <span class="style-label">COLOR</span>
        {#each palette as swatch (swatch.value)}
          <button type="button" class="swatch" class:chosen={current.color === swatch.value} style:--swatch={swatch.css} aria-label="Colour {swatch.label}" aria-pressed={current.color === swatch.value} disabled={busy} onclick={() => oncolor?.(swatch.value)}></button>
        {/each}
      </div>
      <div class="style-row">
        <span class="style-label">ICON</span>
        {#each glyphs as g (g)}
          <button type="button" class="glyph" class:chosen={current.glyph === g} aria-label="Icon {g}" aria-pressed={current.glyph === g} disabled={busy} onclick={() => onglyph?.(g)}>{g}</button>
        {/each}
      </div>
    </div>
  {/if}
  <div class="actions">
    <PillButton size="sm" tone={teach ? "arcane" : "dim"} pressed={teach} disabled={busy} aria-label="Teach the identifier {name}" onclick={() => onteach?.()} data-anchor={attrs.teach}>{teach ? "✦ teaching identifier" : "⏸ paused"}</PillButton>
    <PillButton size="sm" aria-label="Find assets tagged {name}" onclick={() => onfind?.()} data-anchor={attrs.find}>⌕ find tagged</PillButton>
    <PillButton size="sm" tone={styleOpen ? "on" : "off"} pressed={styleOpen} aria-label="Style of {name}" onclick={() => onstyle?.()} data-anchor={attrs.style}>✎ style {styleOpen ? "▾" : "▸"}</PillButton>
    <button type="button" class="delete" aria-label="Remove the trait {name}" title="Remove the trait — existing tags on assets are kept" disabled={busy} onclick={() => ondelete?.()} data-anchor={attrs.delete}>✕</button>
  </div>
</article>

<style>
  .trait {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    padding: var(--space-12) var(--space-14);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-10);
  }

  .top,
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-8);
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-5);
    padding: var(--space-2) var(--space-10);
    font-size: var(--fs-11);
    font-weight: var(--fw-600);
    color: var(--trait);
    background: var(--trait-bg);
    border: 1px solid var(--trait-bd);
    border-radius: var(--r-pill);
    white-space: nowrap;
  }

  .scope {
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .count {
    margin-left: auto;
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-muted);
    white-space: nowrap;
  }

  .usage {
    font-size: var(--fs-11);
    font-style: italic;
    color: var(--ls-text-muted);
  }

  .style {
    display: flex;
    flex-direction: column;
    gap: var(--space-7);
    padding: var(--space-8) var(--space-10);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
  }

  .style-row {
    display: flex;
    align-items: center;
    gap: var(--space-6);
  }

  .style-label {
    flex: none;
    width: var(--style-label-w);
    font-size: var(--fs-9);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
  }

  .swatch {
    width: var(--swatch-size);
    height: var(--swatch-size);
    background: var(--swatch);
    border: var(--bw-2) solid transparent;
    border-radius: var(--r-pill);
  }

  .swatch.chosen {
    border-color: var(--ls-text);
  }

  .glyph {
    display: flex;
    align-items: center;
    justify-content: center;
    width: var(--glyph-size);
    height: var(--glyph-size);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-4);
  }

  .glyph.chosen {
    color: var(--trait);
    border-color: var(--trait);
  }

  .swatch:hover:not(:disabled),
  .glyph:hover:not(:disabled) {
    border-color: var(--ls-gold);
  }

  .delete {
    margin-left: auto;
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .delete:hover:not(:disabled) {
    color: var(--ls-danger);
  }
</style>

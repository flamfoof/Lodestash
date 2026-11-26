<script lang="ts" module>
  import type { TypeTone } from "./TypeMark.svelte";

  export interface CollectionTile {
    /** The member's name: the tile's tooltip and accessible name. */
    label: string;
    tone: TypeTone;
    /** Its picture; without one (a sound, a model not yet traced) the tile holds its type's mark. */
    src?: string | null;
  }
</script>

<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import { typeIcon } from "./typeIcon";

  /**
   * A collection as a card (UI-SPEC §6): the gold collection mark, its name, how many assets it
   * holds, a strip of its first members — each tile edged in its type's colour — and the card's
   * actions (`actions`: Browse →, ✕).
   *
   * The name can be renamed in place when `onrename` is given: it is then a button (F2 or a click
   * starts the edit); the field takes its place with the name selected, Enter commits what was
   * typed, Escape or leaving the field puts the name back. The card keeps no name of its own —
   * the committed text is reported, and what is drawn is whatever `name` then becomes.
   * `markAttrs`, `nameAttrs`, `countAttrs`, `tilesAttrs`, `tileAttrs` reach the parts.
   */
  let {
    name,
    count,
    tiles = [],
    onrename,
    markAttrs = {},
    nameAttrs = {},
    countAttrs = {},
    tilesAttrs = {},
    tileAttrs = {},
    actions,
    note,
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    name: string;
    /** "3 assets". */
    count: string;
    tiles?: readonly CollectionTile[];
    /** Present when the name can be changed: called with the text committed (trimmed, changed). */
    onrename?: (name: string) => void;
    markAttrs?: Record<`data-${string}`, string | undefined>;
    nameAttrs?: Record<`data-${string}`, string | undefined>;
    countAttrs?: Record<`data-${string}`, string | undefined>;
    tilesAttrs?: Record<`data-${string}`, string | undefined>;
    /** Reaches the first tile. */
    tileAttrs?: Record<`data-${string}`, string | undefined>;
    actions?: Snippet;
    /** A line under the head — why a rename was refused. */
    note?: Snippet;
  } = $props();

  let editing = $state(false);
  let draft = $state("");
  let opener = $state<HTMLButtonElement>();

  function begin() {
    draft = name;
    editing = true;
  }

  /** `byKey`: Enter or Escape ended it, so focus goes back to the name; a blur went elsewhere. */
  function finish(commit: boolean, byKey = true) {
    if (!editing) return;
    editing = false;
    const next = draft.trim();
    if (commit && next && next !== name) onrename?.(next);
    if (byKey) void tick().then(() => opener?.focus());
  }

  function keys(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      finish(true);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation(); // the field's Escape, not the page's
      finish(false);
    }
  }

  const field = (el: HTMLInputElement) => {
    el.focus();
    el.select();
  };
</script>

<article class="card" aria-label={name} {...rest}>
  <header class="head">
    <span class="mark" {...markAttrs}><Icon name="nav-collections" size="13" box="9" /></span>
    {#if editing}
      <input class="edit" aria-label="Collection name" maxlength="80" data-anchor="collections.rename" bind:value={draft} onkeydown={keys} onblur={() => finish(false, false)} {@attach field} />
    {:else if onrename}
      <button type="button" class="name rename" title="Rename (F2)" bind:this={opener} onclick={begin} onkeydown={(e) => e.key === "F2" && begin()} {...nameAttrs}>{name}</button>
    {:else}
      <span class="name" title={name} {...nameAttrs}>{name}</span>
    {/if}
    <span class="count" {...countAttrs}>{count}</span>
  </header>
  {#if note}{@render note()}{/if}
  <ul class="tiles" aria-label="First assets in {name}" {...tilesAttrs}>
    {#each tiles as tile, i (i)}
      <li class="tile {tile.tone}" title={tile.label} {...i === 0 ? tileAttrs : {}}>
        {#if tile.src}
          <img src={tile.src} alt={tile.label} loading="lazy" />
        {:else}
          <Icon name={typeIcon(tile.tone)} size="14" label={tile.label} />
        {/if}
      </li>
    {/each}
  </ul>
  {#if actions}<footer class="actions">{@render actions()}</footer>{/if}
</article>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--space-10);
    min-width: 0;
    padding: var(--space-14);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-10);
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    min-width: 0;
  }

  .mark {
    display: flex;
    align-items: center;
    align-self: stretch;
    flex: none;
    color: var(--ls-gold);
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-13);
    font-weight: var(--fw-600);
    color: var(--ls-text);
    text-align: left;
  }

  .rename:hover {
    color: var(--ls-gold-bright);
  }

  /* The name being renamed (drawn 2026-11-25): the recess, the gold edge and the focus ring. */
  .edit {
    flex: 1;
    min-width: 0;
    padding: var(--space-2) var(--space-6);
    line-height: normal;
    box-shadow: var(--ring-focus);
    background: var(--ls-bg);
    border: 1px solid var(--ls-gold);
    border-radius: var(--r-4);
    font-size: var(--fs-13);
    font-weight: var(--fw-600);
    color: var(--ls-text);
    outline: none;
  }

  .count {
    flex: none;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    white-space: nowrap;
  }

  .tiles {
    display: flex;
    gap: var(--space-6);
    box-sizing: content-box;
    /* An empty collection keeps the strip's room, so every card is the same height. */
    min-height: calc(var(--collection-thumb) + var(--bw-2));
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .tile {
    display: flex;
    align-items: center;
    justify-content: center;
    box-sizing: content-box;
    flex: none;
    width: var(--collection-thumb);
    height: var(--collection-thumb);
    overflow: hidden;
    background: var(--ls-thumb);
    border: 1px solid var(--type);
    border-radius: var(--r-6);
    color: var(--type);
  }

  .tile img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .model {
    --type: var(--ls-type-model);
  }

  .sound {
    --type: var(--ls-type-sound);
  }

  .image {
    --type: var(--ls-type-image);
  }

  .texture {
    --type: var(--ls-type-texture);
  }

  .material {
    --type: var(--ls-type-material);
  }

  .sprite {
    --type: var(--ls-type-sprite);
  }

  .font {
    --type: var(--ls-type-font);
  }

  .actions {
    display: flex;
    gap: var(--space-8);
    margin-top: var(--space-2);
  }
</style>

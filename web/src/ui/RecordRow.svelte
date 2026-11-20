<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  import TypeMark, { type TypeTone } from "./TypeMark.svelte";

  /**
   * One row of a plain table of things (the Trash, UI-SPEC §7): the type diamond, a name in a
   * fixed column — muted, because what is listed here is out of the library — one mono line that
   * takes the room there is, then the row's own buttons. Rows stack edge to edge inside a
   * `RowFrame`, each on a faint rule.
   *
   * A list item, not a control: what can be done to the thing is the buttons in `actions`, each a
   * tab stop in reading order. `note` is a short line where a button is missing, saying why (its
   * full reason is the caller's tooltip on it).
   * `markAttrs`, `nameAttrs`, `metaAttrs` reach the parts (the contract gate marks them).
   */
  let {
    name,
    meta,
    tone,
    typeLabel,
    markAttrs = {},
    nameAttrs = {},
    metaAttrs = {},
    actions,
    ...rest
  }: HTMLAttributes<HTMLLIElement> & {
    name: string;
    meta: string;
    tone: TypeTone;
    /** The type in words, for the diamond ("Model"). */
    typeLabel?: string;
    markAttrs?: Record<`data-${string}`, string | undefined>;
    nameAttrs?: Record<`data-${string}`, string | undefined>;
    metaAttrs?: Record<`data-${string}`, string | undefined>;
    actions?: Snippet;
  } = $props();
</script>

<li class="record" {...rest}>
  <TypeMark {tone} label={typeLabel} {...markAttrs} />
  <span class="name" title={name} {...nameAttrs}>{name}</span>
  <span class="meta" title={meta} {...metaAttrs}>{meta}</span>
  {@render actions?.()}
</li>

<style>
  .record {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    box-sizing: content-box;
    height: var(--space-42);
    padding: 0 var(--space-14);
    background: var(--ls-surface);
    border-bottom: 1px solid var(--ls-surface-raised);
  }

  .name,
  .meta {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name {
    flex: none;
    width: var(--record-name-w);
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text-muted);
  }

  .meta {
    flex: 1;
    min-width: 0;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }
</style>

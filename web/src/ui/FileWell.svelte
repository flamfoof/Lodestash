<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * One file that needs something done about it, as a well (a missing file in Settings, contract
   * state `settings+missing`): a red ✕, its name in bold, its path in dim mono — cut with an
   * ellipsis, the whole path its tooltip — and `action` at the end (**Locate…**); whatever follows
   * from the action is drawn under that line, inside the well. `attrs` reaches the parts.
   */
  let {
    name,
    path,
    action,
    attrs = {},
    children,
    ...rest
  }: HTMLAttributes<HTMLLIElement> & {
    name: string;
    path: string;
    action?: Snippet;
    attrs?: Partial<Record<"name" | "path", string | undefined>>;
    children?: Snippet;
  } = $props();
</script>

<li class="well" {...rest}>
  <div class="head">
    <span class="x" aria-hidden="true">✕</span>
    <span class="name" data-anchor={attrs.name}>{name}</span>
    <span class="path" title={path} data-anchor={attrs.path}>{path}</span>
    {@render action?.()}
  </div>
  {@render children?.()}
</li>

<style>
  .well {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    padding: var(--space-8) var(--space-10);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
    list-style: none;
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-10);
  }

  .x {
    flex-shrink: 0;
    font-size: var(--fs-12);
    color: var(--ls-danger);
  }

  .name {
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
    white-space: nowrap;
  }

  .path {
    flex: 1;
    min-width: 0;
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>

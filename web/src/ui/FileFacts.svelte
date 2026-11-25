<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * What a pane says about the one file it shows, under its stage (the pack browser's entry pane,
   * contract states `unity+pack+model`…): the file's name (15 px, semibold — the pane's heading),
   * the folder it is in (mono, dim) and one line of facts (`kind · size · … · where its bytes
   * are`). Long names and paths break anywhere rather than widen the pane.
   * `attrs` reaches the parts by name (the contract gate marks them).
   */
  let {
    name,
    folder,
    line,
    attrs = {},
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    name: string;
    folder: string;
    line: string;
    attrs?: Partial<Record<"name" | "folder" | "line", string | undefined>>;
  } = $props();
</script>

<div {...rest}>
  <h3 class="name" data-anchor={attrs.name}>{name}</h3>
  <div class="folder"><span data-anchor={attrs.folder}>{folder}</span></div>
  <div class="line"><span data-anchor={attrs.line}>{line}</span></div>
</div>

<style>
  .name {
    margin: 0;
    font-size: var(--fs-15);
    font-weight: var(--fw-600);
    color: var(--ls-text);
    overflow-wrap: anywhere;
  }

  .folder {
    margin-top: var(--space-3);
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    overflow-wrap: anywhere;
  }

  .line {
    margin-top: var(--space-3);
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
  }
</style>

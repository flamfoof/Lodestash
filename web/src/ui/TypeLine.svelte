<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import TypeMark, { type TypeTone } from "./TypeMark.svelte";

  /**
   * One media type's line in a pack's CONTENTS (Pack stats, UI-SPEC §15): the type's diamond, its
   * name in a fixed column, then its figures dim (`3 · 6.8 MB · 2.3k tris`) — all in the 11 px mono
   * the prototype writes it in.
   */
  let { tone, label, line, ...rest }: HTMLAttributes<HTMLDivElement> & { tone: TypeTone; label: string; line: string } = $props();
</script>

<div class="type-line" {...rest}>
  <TypeMark {tone} {label} />
  <span class="label">{label}</span>
  <span class="figures">{line}</span>
</div>

<style>
  .type-line {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
  }

  .label {
    flex: none;
    width: var(--type-line-label-w);
    color: var(--ls-text);
  }

  .figures {
    min-width: 0;
    overflow: hidden;
    color: var(--ls-text-dim);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>

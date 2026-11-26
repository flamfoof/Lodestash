<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";
  import Icon from "./Icon.svelte";
  import IconButton from "./IconButton.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * The head of a dialog that draws its own (a `bare` Dialog — the Connect wizard, UI-SPEC §17):
   * the gold diamond, the title in the display face, a mono `note` beside it ("step 1 / 2 · pick
   * folder"), and the close button at the far end. The title is a heading with `titleId`, so the
   * dialog can be labelled by it. `markAttrs`, `titleAttrs`, `noteAttrs`, `closeAttrs` reach the
   * parts (the contract gate marks them).
   * `icon` replaces the diamond with what the dialog is about, in gold at the glyph's advance (Pack
   * stats' ▤); `size="lg"` is that dialog's head — the 18 px title, 2 px over the line under it.
   */
  let {
    title,
    titleId,
    icon,
    size = "md",
    note,
    onclose,
    markAttrs = {},
    titleAttrs = {},
    noteAttrs = {},
    closeAttrs = {},
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    title: string;
    titleId?: string;
    icon?: IconName;
    size?: "md" | "lg";
    note?: string;
    onclose?: () => void;
    markAttrs?: Record<`data-${string}`, string | undefined>;
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    noteAttrs?: Record<`data-${string}`, string | undefined>;
    closeAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();
</script>

<header class="head {size}" {...rest}>
  {#if icon}<span class="glyph" {...markAttrs}><Icon name={icon} size="14" box="11" bleed /></span>{:else}<i class="mark" aria-hidden="true" {...markAttrs}></i>{/if}
  <h2 class="title" id={titleId} {...titleAttrs}>{title}</h2>
  {#if note}<span class="note" {...noteAttrs}>{note}</span>{/if}
  {#if onclose}<span class="close"><IconButton icon="action-clear" label="Close" onclick={onclose} {...closeAttrs} /></span>{/if}
</header>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    margin-bottom: var(--space-4);
  }

  .lg {
    margin-bottom: var(--space-2);
  }

  .lg .title {
    font-size: var(--fs-18);
  }

  .glyph {
    display: flex;
    flex: none;
    color: var(--ls-gold);
  }

  .mark {
    flex: none;
    width: var(--space-10);
    height: var(--space-10);
    border-radius: var(--r-2);
    background: var(--ls-gold);
    transform: rotate(45deg);
  }

  .title {
    margin: 0;
    font-family: var(--ff-display);
    font-size: var(--fs-17);
    font-weight: var(--fw-700);
    letter-spacing: var(--track-0_5);
    color: var(--ls-text);
  }

  .note {
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .close {
    display: flex;
    margin-left: auto;
  }
</style>

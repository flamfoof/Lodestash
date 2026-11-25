<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * A panel opened under a settings row, inside its box (a source's MISSING FILES, contract state
   * `settings+missing`; the blacklist panel's form): edge to edge on the sunken fill under a
   * hairline, a small caps heading whose `note` continues it in regular weight, one `line` saying
   * what the panel is for, then its content. `headingAttrs` and `lineAttrs` reach the parts (the
   * contract gate marks them).
   */
  let {
    heading,
    note,
    line,
    headingAttrs = {},
    lineAttrs = {},
    children,
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    heading: string;
    note?: string;
    line?: string;
    headingAttrs?: Record<`data-${string}`, string | undefined>;
    lineAttrs?: Record<`data-${string}`, string | undefined>;
    children?: Snippet;
  } = $props();
</script>

<div class="panel" {...rest}>
  <h4 class="heading" {...headingAttrs}>{heading}{#if note}{" "}<span class="note">{note}</span>{/if}</h4>
  {#if line}<p class="line" {...lineAttrs}>{line}</p>{/if}
  {@render children?.()}
</div>

<style>
  .panel {
    padding: var(--space-11) var(--space-13);
    background: var(--ls-sunken);
    border-top: 1px solid var(--ls-border);
    /* The row's own corners, inside its hairline. */
    border-radius: 0 0 var(--r-6) var(--r-6);
    animation: rise var(--dur-150) ease;
  }

  .heading {
    margin: 0 0 var(--space-6);
    font-size: var(--fs-9);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
  }

  .note {
    font-weight: var(--fw-400);
  }

  .line {
    margin: 0 0 var(--space-9);
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
  }

  @keyframes rise {
    from {
      transform: translateY(var(--space-6));
      opacity: 0;
    }
  }
</style>

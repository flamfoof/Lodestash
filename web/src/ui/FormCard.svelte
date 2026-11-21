<script lang="ts">
  import type { Snippet } from "svelte";

  /**
   * A card holding a small form or a set of offers (Traits, UI-SPEC §9.1): a letter-spaced caps
   * heading, an optional muted line, then its controls. `stack` lays its parts out 10 px apart
   * (NEW TRAIT); otherwise the heading sits 4 px over the line and the line 10 px over the rest
   * (PROMOTE EXISTING TAGS). `tone="arcane"` is the identifier's colour: the edge and the heading.
   * A `<section>` named by its heading. `attrs` reaches the parts (the contract gate marks them).
   */
  let {
    heading,
    description,
    tone = "plain",
    stack = false,
    attrs = {},
    children,
  }: {
    heading: string;
    description?: string;
    tone?: "plain" | "arcane";
    stack?: boolean;
    attrs?: Partial<Record<"card" | "heading" | "line", string | undefined>>;
    children: Snippet;
  } = $props();

  const uid = $props.id();
</script>

<section class="form-card {tone}" class:stack aria-labelledby="{uid}-h" data-anchor={attrs.card}>
  <h3 id="{uid}-h" class="heading" data-anchor={attrs.heading}>{heading}</h3>
  {#if description}<p class="line" data-anchor={attrs.line}>{description}</p>{/if}
  {@render children()}
</section>

<style>
  .form-card {
    padding: var(--space-14) var(--space-16);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-10);
  }

  .arcane {
    border-color: var(--ls-arcane-a30);
  }

  .stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-10);
  }

  .heading {
    margin: 0 0 var(--space-4);
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1_2);
    color: var(--ls-text-dim);
  }

  .stack .heading {
    margin: 0;
  }

  .arcane .heading {
    color: var(--ls-arcane);
  }

  .line {
    margin: 0 0 var(--space-10);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
  }

  .stack .line {
    margin: 0;
  }
</style>

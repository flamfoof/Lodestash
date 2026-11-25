<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * The stage a pane previews one file on (the pack browser's entry pane, UI-SPEC §4; contract
   * states `unity+pack+model`, `+image`, `+sound`, `+nopreview`): 204 px inside a hairline, on the
   * prototype's radial fill under its faint grid. A picture is laid over it — `fit="cover"` for a
   * still that fills the stage (a model), `fit="contain"` for one shown whole over the transparency
   * checker (a texture) — else the children are centred in it (a sound's bars), or `reason` says in
   * the placeholder grey why there is nothing to draw.
   * The picture is decoration: the name under the stage is its text alternative.
   * `reasonAttrs` reaches the reason (the contract gate marks it).
   */
  let {
    src = null,
    fit = "cover",
    reason = null,
    reasonAttrs = {},
    children,
    ...rest
  }: HTMLAttributes<HTMLDivElement> & {
    src?: string | null;
    fit?: "cover" | "contain";
    reason?: string | null;
    reasonAttrs?: Record<`data-${string}`, string | undefined>;
    children?: Snippet;
  } = $props();
</script>

<div class="stage" {...rest}>
  <span class="grid" aria-hidden="true"></span>
  {#if src}
    {#if fit === "contain"}<span class="checker" aria-hidden="true"></span>{/if}
    <img class={fit} {src} alt="" decoding="async" draggable="false" />
  {/if}
  {@render children?.()}
  {#if reason}<div class="reason" {...reasonAttrs}>{reason}</div>{/if}
</div>

<style>
  .stage {
    position: relative;
    display: flex;
    flex-shrink: 0;
    align-items: center;
    justify-content: center;
    height: var(--pack-stage-h);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-8);
    background: var(--grad-stage);
    overflow: hidden;
  }

  .grid,
  .checker,
  img {
    position: absolute;
    inset: 0;
  }

  .grid {
    background-image: var(--grad-grid);
    background-size: var(--space-26) var(--space-26);
  }

  .checker {
    background-color: var(--ls-thumb);
    background-image: var(--grad-checker);
    background-size: var(--space-22) var(--space-22);
    background-position:
      0 0,
      0 var(--space-11),
      var(--space-11) calc(var(--space-11) * -1),
      calc(var(--space-11) * -1) 0;
  }

  img {
    width: 100%;
    height: 100%;
    image-rendering: pixelated;
  }

  .cover {
    object-fit: cover;
  }

  .contain {
    object-fit: contain;
  }

  .reason {
    position: relative;
    padding: 0 var(--space-22);
    font-size: var(--fs-11);
    color: var(--ls-text-placeholder);
    text-align: center;
  }
</style>

<script lang="ts">
  /**
   * The brand: the lodestone — a gold-edged diamond with a bright core and a soft glow — and
   * "LODESTASH" in Cinzel. `textAttrs` reaches the name (the contract measures it).
   */
  let {
    textAttrs = {},
    collapse,
    size = "bar",
    stoneAttrs = {},
  }: {
    /** `bar` — the app bar's; `lg` — the first-run panel's head (a larger stone, 24 px Cinzel). */
    size?: "bar" | "lg";
    stoneAttrs?: Record<string, string | undefined>;
    textAttrs?: Record<string, string | undefined>;
    /** In the app bar, keep only the stone below this rung (AppBar). */
    collapse?: "xl" | "lg" | "md";
  } = $props();
</script>

<div class="brand {size} {collapse ? `collapse-${collapse}` : ''}">
  <span class="stone" aria-hidden="true" {...stoneAttrs}><span class="core"></span></span>
  <span class="name" {...textAttrs}>LODESTASH</span>
</div>

<style>
  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    flex-shrink: 0;
  }

  .stone {
    display: flex;
    align-items: center;
    justify-content: center;
    width: var(--space-22);
    height: var(--space-22);
    border: var(--bw-2) solid var(--ls-gold);
    border-radius: var(--r-4);
    background: var(--ls-gold-a15);
    box-shadow: var(--glow-gold-8-a50);
    transform: rotate(45deg);
  }

  .core {
    width: var(--space-5);
    height: var(--space-5);
    border-radius: var(--r-pill);
    background: var(--ls-gold-bright);
  }

  @container appbar (width < 1000px) {
    .collapse-md .name {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }

  .name {
    font-family: var(--ff-display);
    font-size: var(--fs-16);
    font-weight: var(--fw-700);
    letter-spacing: var(--track-1);
    color: var(--ls-gold);
  }

  /* The first-run panel's head: a 22 px stone inside its 2 px edge, a 6 px core, 24 px type. */
  .lg {
    gap: var(--space-10);
  }

  .lg .stone {
    width: calc(var(--space-22) + 2 * var(--bw-2));
    height: calc(var(--space-22) + 2 * var(--bw-2));
    border-radius: var(--r-5);
    box-shadow: var(--glow-gold-10-a50);
  }

  .lg .core {
    width: var(--space-6);
    height: var(--space-6);
  }

  .lg .name {
    font-size: var(--fs-24);
  }
</style>

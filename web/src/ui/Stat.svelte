<script lang="ts">
  /**
   * A headline figure: the Stats screen's tile — the value large in mono (in the metric's colour),
   * its label, and a dim line of context. `size="sm"` is Pack stats' tile (UI-SPEC §15): 10/12 px of
   * padding, an 8 px corner, the value at 17 px, the label 10 px and dim.
   */
  let {
    value,
    label,
    sub,
    tone = "text",
    size = "md",
    attrs = {},
  }: {
    /** Reaches the parts by name (the contract gate marks them). */
    attrs?: Partial<Record<"tile" | "value" | "label" | "sub", string | undefined>>;
    value: string;
    label: string;
    sub?: string;
    size?: "md" | "sm";
    tone?: "text" | "gold" | "success" | "warning" | "danger" | "arcane" | "model" | "sound" | "image";
  } = $props();
</script>

<div class="stat {size}" data-anchor={attrs.tile}>
  <div class="value {tone}" data-anchor={attrs.value}>{value}</div>
  <div class="label" data-anchor={attrs.label}>{label}</div>
  {#if sub}<div class="sub" data-anchor={attrs.sub}>{sub}</div>{/if}
</div>

<style>
  .stat {
    padding: var(--space-14) var(--space-16);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-10);
  }

  .value {
    font-family: var(--ff-mono);
    font-size: var(--fs-22);
  }

  .label {
    margin-top: var(--space-2);
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .sm {
    padding: var(--space-10) var(--space-12);
    border-radius: var(--r-8);
  }

  .sm .value {
    font-size: var(--fs-17);
  }

  .sm .label {
    font-size: var(--fs-10);
    font-weight: var(--fw-400);
    color: var(--ls-text-dim);
  }

  .sub {
    margin-top: var(--space-1);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .text {
    color: var(--ls-text);
  }
  .gold {
    color: var(--ls-gold);
  }
  .success {
    color: var(--ls-success);
  }
  .warning {
    color: var(--ls-warning);
  }
  .danger {
    color: var(--ls-danger);
  }
  .arcane {
    color: var(--ls-arcane);
  }
  .model {
    color: var(--ls-type-model);
  }
  .sound {
    color: var(--ls-type-sound);
  }
  .image {
    color: var(--ls-type-image);
  }
</style>

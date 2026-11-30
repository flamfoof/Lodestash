<script lang="ts">
  import Slider from "./Slider.svelte";

  /**
   * A cap and what sits under it (DESIGN-GUIDELINES, the prototype's PREVIEW CACHE card): the cap's name
   * and its figure in bright gold mono, a gold slider that sets it, then a recessed bar of how full
   * it is against the cap — green, amber past 80 %, red over — with what is used and the headroom
   * under it in dim mono (the headroom in the bar's colour). The slider commits on release
   * (`oncommit`), not on every step; the figure follows the thumb while it moves.
   * `attrs` reaches the parts the contract gate marks: `label`, `value`, `slider`, `bar`, `used`, `free`.
   */
  let {
    label,
    value,
    min = 1,
    max = 16,
    unit,
    used,
    free,
    share,
    tone = "success",
    disabled = false,
    oncommit,
    attrs = {},
  }: {
    label: string;
    value: number;
    min?: number;
    max?: number;
    unit: string;
    /** What is used, in words ("3.0 MB used"). */
    used: string;
    /** The headroom, in words ("8.0 GB free", "over by 0.4 GB"). */
    free: string;
    /** How full, 0–1 of the cap. */
    share: number;
    tone?: "success" | "warning" | "danger";
    disabled?: boolean;
    oncommit?: (value: number) => void;
    attrs?: Partial<Record<"label" | "value" | "slider" | "bar" | "used" | "free", string>>;
  } = $props();

  let draft = $state(0);
  $effect.pre(() => {
    draft = value;
  });
  const pct = $derived(Math.round(Math.max(0, Math.min(1, share)) * 100));
  const mark = (part: keyof typeof attrs) => (attrs[part] ? { "data-anchor": attrs[part] } : {});
</script>

<div class="cap">
  <div class="head">
    <span class="label" {...mark("label")}>{label}</span>
    <span class="value" {...mark("value")}>{draft} {unit}</span>
  </div>
  <Slider bind:value={draft} {min} {max} step={1} {label} valueText="{draft} {unit}" {disabled} onchange={() => oncommit?.(draft)} {...mark("slider")} />
  <div class="bar" {...mark("bar")}><div class="fill {tone}" style:width="{pct}%"></div></div>
  <div class="foot">
    <span {...mark("used")}>{used}</span>
    <span class="free {tone}" {...mark("free")}>{free}</span>
  </div>
</div>

<style>
  .head {
    display: flex;
    align-items: baseline;
    gap: var(--space-8);
    margin-bottom: var(--space-6);
  }

  .label {
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .value {
    margin-left: auto;
    font-family: var(--ff-mono);
    font-size: var(--fs-12);
    color: var(--ls-gold-bright);
  }

  .bar {
    box-sizing: content-box;
    height: var(--space-6);
    margin-top: var(--space-10);
    overflow: hidden;
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-pill);
  }

  .fill {
    height: 100%;
    transition: width var(--dur-200) ease;
  }

  .foot {
    display: flex;
    justify-content: space-between;
    margin-top: var(--space-5);
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .fill.success {
    background: var(--ls-success);
  }

  .fill.warning {
    background: var(--ls-warning);
  }

  .fill.danger {
    background: var(--ls-danger);
  }

  .free.success {
    color: var(--ls-success);
  }

  .free.warning {
    color: var(--ls-warning);
  }

  .free.danger {
    color: var(--ls-danger);
  }
</style>

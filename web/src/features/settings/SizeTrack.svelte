<script lang="ts">
  import { BOUNDARIES, fieldMb, kbAt, moveBoundary, normalized, percentOf, segments, sizeLabel, STEP_KB, type Boundary, type Tiers } from "./sizeTrack";

  /**
   * FILE-SIZE LABELS as the prototype draws them (UI-SPEC §11.4): the S / M / L / XL thresholds as
   * three handles on one track over the tiers' coloured segments, the tier letters above it and each
   * threshold under its handle; `0 KB` and the editable cap at its ends; a field per threshold; the
   * legend's live ranges. The 128 KB step and gap are what a handle can be moved to, so they are seen
   * rather than corrected after the fact.
   *
   * A handle is a slider (← → by 128 KB, PageUp / PageDown by 1 MB, Home / End), and dragged by
   * the pointer; a field or the cap commits when it changes. It holds the thresholds only while a
   * handle is being dragged; `onchange` gets every committed value, already within the invariant.
   */
  let { tiers, disabled = false, onchange }: { tiers: Tiers; disabled?: boolean; onchange?: (next: Tiers) => void } = $props();

  /** The thresholds while a handle is dragged; otherwise what is stored. */
  let draft = $state<Tiers | null>(null);
  const shown = $derived(draft ?? normalized(tiers));
  const segs = $derived(segments(shown));
  let track = $state<HTMLElement>();

  const TONE = { S: "s", M: "m", L: "l", XL: "xl" } as const;
  const HANDLE: Record<Boundary, { label: string; tone: "m" | "l" | "xl" }> = {
    m: { label: "S → M", tone: "m" },
    l: { label: "M → L", tone: "l" },
    xl: { label: "L → XL", tone: "xl" },
  };

  const commit = (next: Tiers) => {
    const n = normalized(next);
    if (n.m !== tiers.m || n.l !== tiers.l || n.xl !== tiers.xl || n.cap !== tiers.cap) onchange?.(n);
  };

  function drag(which: Boundary, event: PointerEvent) {
    if (disabled || !track) return;
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    handle.focus();
    const cap = shown.cap;
    const at = (e: PointerEvent) => {
      const r = track!.getBoundingClientRect();
      draft = moveBoundary(draft ?? shown, which, kbAt((e.clientX - r.left) / r.width, cap));
    };
    at(event);
    const move = (e: PointerEvent) => at(e);
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", up);
      if (draft) commit(draft);
      draft = null;
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", up);
  }

  function key(which: Boundary, event: KeyboardEvent) {
    const now = shown[which];
    const to =
      event.key === "ArrowRight" || event.key === "ArrowUp"
        ? now + STEP_KB
        : event.key === "ArrowLeft" || event.key === "ArrowDown"
          ? now - STEP_KB
          : event.key === "PageUp"
            ? now + 1024
            : event.key === "PageDown"
              ? now - 1024
              : event.key === "Home"
                ? 0
                : event.key === "End"
                  ? shown.cap
                  : null;
    if (to === null) return;
    event.preventDefault();
    commit(moveBoundary(shown, which, to));
  }

  /** A typed MB, or null when it is not a number. */
  const typedKb = (value: string): number | null => {
    const n = Number(value.trim());
    return value.trim() !== "" && Number.isFinite(n) ? Math.round(n * 1024) : null;
  };
</script>

<div class="size-track" data-size-track>
  <div class="track" bind:this={track}>
    <div class="bar">
      {#each segs as seg (seg.tier)}
        <span class="seg {TONE[seg.tier]}" style:left="{percentOf(seg.from, shown.cap)}%" style:width="{percentOf(seg.to - seg.from, shown.cap)}%"></span>
      {/each}
    </div>
    {#each segs as seg (seg.tier)}
      <span class="tier {TONE[seg.tier]}" style:left="{percentOf(seg.from + (seg.to - seg.from) / 2, shown.cap)}%" aria-hidden="true">{seg.tier}</span>
    {/each}
    {#each BOUNDARIES as which (which)}
      <span
        class="handle {HANDLE[which].tone}"
        class:disabled
        style:left="{percentOf(shown[which], shown.cap)}%"
        role="slider"
        tabindex={disabled ? -1 : 0}
        aria-label="{HANDLE[which].label} threshold"
        aria-valuemin={STEP_KB}
        aria-valuemax={shown.cap}
        aria-valuenow={shown[which]}
        aria-valuetext={sizeLabel(shown[which])}
        aria-disabled={disabled || undefined}
        onpointerdown={(e) => drag(which, e)}
        onkeydown={(e) => !disabled && key(which, e)}
        data-size-handle={which}
      ></span>
      <span class="value {HANDLE[which].tone}" style:left="{percentOf(shown[which], shown.cap)}%" aria-hidden="true">{sizeLabel(shown[which])}</span>
    {/each}
  </div>
  <div class="ends">
    <span>0 KB</span>
    <label class="cap">
      cap
      <input type="number" min={fieldMb(shown.xl + STEP_KB)} max="10" step="0.5" value={fieldMb(shown.cap)} {disabled} onchange={(e) => {
        const kb = typedKb(e.currentTarget.value);
        if (kb !== null) commit({ ...shown, cap: kb });
        else e.currentTarget.value = fieldMb(shown.cap);
      }} data-size-cap />
      MB
    </label>
  </div>
  <div class="fields">
    {#each BOUNDARIES as which (which)}
      <label class="field">
        <span class="field-label {HANDLE[which].tone}">{HANDLE[which].label}</span>
        <span class="field-value">
          <input type="number" min="0" max="10" step="0.25" value={fieldMb(shown[which])} {disabled} onchange={(e) => {
            const kb = typedKb(e.currentTarget.value);
            if (kb !== null) commit(moveBoundary(shown, which, kb));
            else e.currentTarget.value = fieldMb(shown[which]);
          }} data-size-field={which} />
          <span class="unit">MB</span>
        </span>
      </label>
    {/each}
  </div>
  <div class="legend" aria-label="The tiers' ranges">
    {#each segs as seg (seg.tier)}
      <span class="chip" data-size-legend={seg.tier}>
        <span class="diamond {TONE[seg.tier]}" aria-hidden="true"></span>
        <b class={TONE[seg.tier]}>{seg.tier}</b>
        <span class="range">{seg.range}</span>
      </span>
    {/each}
  </div>
</div>

<style>
  .track {
    position: relative;
    height: var(--sizetrack-h);
    margin-top: var(--space-8);
    touch-action: none;
  }

  .bar {
    position: absolute;
    top: var(--space-20);
    right: 0;
    left: 0;
    height: var(--space-9);
    overflow: hidden;
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-pill);
  }

  .seg {
    position: absolute;
    top: 0;
    bottom: 0;
  }

  .seg.s {
    background: var(--ls-success-a18);
  }

  .seg.m {
    background: var(--ls-type-sound-a18);
  }

  .seg.l {
    background: var(--ls-warning-a18);
  }

  .seg.xl {
    background: var(--ls-danger-a18);
  }

  .tier,
  .handle,
  .value {
    position: absolute;
    transform: translateX(-50%);
  }

  .tier {
    top: 0;
    font-size: var(--fs-11);
    font-weight: var(--fw-700);
  }

  .s {
    color: var(--ls-success);
  }

  .m {
    color: var(--ls-type-sound);
  }

  .l {
    color: var(--ls-warning);
  }

  .xl {
    color: var(--ls-danger);
  }

  /* A handle: the light knob on its threshold's colour. */
  .handle {
    z-index: var(--z-raised);
    top: var(--space-15);
    width: var(--space-18);
    height: var(--space-18);
    background: var(--ls-text);
    border: var(--bw-2) solid currentColor;
    border-radius: var(--r-pill);
    box-shadow: var(--shadow-1-5-a50);
    cursor: ew-resize;
  }

  .handle.disabled {
    opacity: var(--op-35);
    cursor: default;
  }

  .value {
    top: var(--sizetrack-value-top);
    font-family: var(--ff-mono);
    font-size: var(--fs-9);
    white-space: nowrap;
  }

  .ends {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: var(--space-1);
    font-family: var(--ff-mono);
    font-size: var(--fs-9);
    color: var(--ls-text-dim);
  }

  .cap {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
  }

  .cap input {
    width: var(--sizetrack-cap-w);
    padding: var(--space-2) var(--space-5);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-4);
    color: var(--ls-text);
    font-family: var(--ff-mono);
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    text-align: right;
    outline: none;
  }

  .fields {
    display: flex;
    gap: var(--space-8);
    margin-top: var(--space-11);
  }

  .field {
    flex: 1;
    min-width: 0;
    padding: var(--space-6) var(--space-9);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
  }

  .field-label {
    display: block;
    margin-bottom: var(--space-3);
    font-size: var(--fs-9);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-0_5);
  }

  .field-value {
    display: flex;
    align-items: baseline;
    gap: var(--space-4);
  }

  .field-value input {
    width: 100%;
    min-width: 0;
    padding: 0;
    background: transparent;
    border: none;
    color: var(--ls-text);
    font-family: var(--ff-mono);
    font-size: var(--fs-13);
    font-weight: var(--fw-600);
    outline: none;
  }

  .unit {
    font-family: var(--ff-mono);
    font-size: var(--fs-9);
    color: var(--ls-text-dim);
  }

  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-6);
    margin-top: var(--space-11);
  }

  .chip {
    display: flex;
    align-items: center;
    gap: var(--space-6);
    padding: var(--space-3) var(--space-9);
    background: var(--ls-bg);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
    font-size: var(--fs-10);
  }

  .diamond {
    width: var(--space-7);
    height: var(--space-7);
    background: currentColor;
    border-radius: var(--r-2);
    transform: rotate(45deg);
  }

  .range {
    font-family: var(--ff-mono);
    color: var(--ls-text-muted);
  }
</style>

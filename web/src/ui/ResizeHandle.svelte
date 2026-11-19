<script lang="ts">
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * The draggable edge of a resizable pane (a window splitter: `role="separator"`, focusable, its
   * value the pane's width in px). It lies over the pane's own hairline and draws nothing at rest;
   * under the pointer, while dragged and when focused it shows a gold line.
   *
   * It keeps no width: it reports the width asked for (`onresize`) and its owner clamps, applies
   * and remembers it, handing the result back as `value`.
   * - drag — the pane follows the pointer (the pointer is captured, so it may leave the handle);
   * - ← / → — move the edge one `step` (`edge="left"`: ← widens, → narrows); Home / End go to the
   *   widest / narrowest;
   * - double-click, or Enter — `onreset`: back to the default.
   */
  let {
    value,
    min,
    max,
    step = 16,
    edge = "left",
    label,
    onresize,
    onreset,
    ...rest
  }: Omit<HTMLAttributes<HTMLDivElement>, "onresize"> & {
    /** The pane's width now, in px. */
    value: number;
    min: number;
    max: number;
    step?: number;
    /** Which edge of its pane the handle is: the side the pane grows towards. */
    edge?: "left" | "right";
    /** Accessible name: what is being resized. */
    label: string;
    onresize?: (width: number) => void;
    onreset?: () => void;
  } = $props();

  // A pane on the right grows as its left edge moves left.
  const grow = $derived(edge === "left" ? -1 : 1);
  let drag = $state<{ x: number; width: number } | null>(null);

  /** Keep the drag when the pointer leaves the handle. A pointer that cannot be captured still drags over it. */
  function capture(event: PointerEvent, on: boolean) {
    const el = event.currentTarget as HTMLElement;
    try {
      if (on) el.setPointerCapture(event.pointerId);
      else el.releasePointerCapture(event.pointerId);
    } catch {
      /* not an active pointer (a synthetic event): nothing to capture */
    }
  }

  function onpointerdown(event: PointerEvent) {
    if (event.button !== 0) return;
    drag = { x: event.clientX, width: value };
    capture(event, true);
    event.preventDefault(); // no text selection while dragging
  }

  function onpointermove(event: PointerEvent) {
    if (drag) onresize?.(drag.width + (event.clientX - drag.x) * grow);
  }

  function onpointerup(event: PointerEvent) {
    drag = null;
    capture(event, false);
  }

  function onkeydown(event: KeyboardEvent) {
    const next =
      event.key === "ArrowLeft" ? value - step * grow
      : event.key === "ArrowRight" ? value + step * grow
      : event.key === "Home" ? max
      : event.key === "End" ? min
      : null;
    if (next !== null) {
      event.preventDefault();
      onresize?.(next);
    } else if (event.key === "Enter") {
      event.preventDefault();
      onreset?.();
    }
  }
</script>

<!-- A focusable separator is the ARIA window-splitter widget: interactive by its role and value. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="handle {edge}"
  class:dragging={drag !== null}
  role="separator"
  aria-orientation="vertical"
  aria-label={label}
  aria-valuenow={Math.round(value)}
  aria-valuemin={min}
  aria-valuemax={max}
  tabindex="0"
  title="Drag to resize · double-click to reset"
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  onpointercancel={onpointerup}
  ondblclick={() => onreset?.()}
  {onkeydown}
  {...rest}
></div>

<style>
  .handle {
    position: absolute;
    top: 0;
    bottom: 0;
    z-index: var(--z-raised);
    width: var(--space-7);
    cursor: col-resize;
    touch-action: none;
    transition: background var(--dur-120) ease;
  }

  /* Centred on the pane's hairline. */
  .left {
    left: calc(var(--space-3) * -1);
  }

  .right {
    right: calc(var(--space-3) * -1);
  }

  .handle:hover,
  .handle.dragging {
    background: var(--ls-gold-a40);
  }
</style>

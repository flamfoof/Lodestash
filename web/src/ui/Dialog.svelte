<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { keymap, type KeyHandler } from "../app/keymap.svelte";
  import { overlayHost, pushModal } from "../app/overlay";
  import { focusables, restoreFocus, trapTab } from "./focus";
  import IconButton from "./IconButton.svelte";

  /**
   * The one modal (spec §9.2 rule 4). While open it:
   * - renders into the overlay host over a dimming, blurring scrim;
   * - makes the app root (and any dialog beneath it) `inert`;
   * - moves focus in — to the element marked `data-autofocus`, else the first focusable control
   *   after the title bar, else the panel — and keeps Tab and Shift+Tab cycling inside;
   * - pushes a blocking keymap scope, so Escape closes this dialog only and no global shortcut
   *   fires behind it;
   * - on close, returns focus to whatever had it when the dialog opened.
   * `dismissable={false}` keeps Escape and the scrim from closing it (a step that must be answered).
   *
   * `bare` is the dialog as a frame only — Quick Look: no title bar and no padding, the content
   * laid out edge to edge (`wide`: 780 px) and clipped to the rounded corners. The content brings
   * its own heading and close button; `title` is then the dialog's accessible name, and focus
   * starts on the panel itself unless something is marked `data-autofocus`.
   *
   * `head` replaces the title bar with the caller's own (a `DialogHead` — the Connect wizard's,
   * with its mark and step): it is handed the id its title must carry, so the dialog stays
   * labelled by it, and a `close` that does what the built-in ✕ does. `wizard` is that dialog's
   * size: 540 px of content inside 22 px of padding and the hairline (the prototype's box).
   * `frame` is the first-run panel's (UI-SPEC §1): 640 px, a gold hairline, the JRPG frame's
   * clipped corners (DESIGN-GUIDELINES §4) and 32 px of padding, over a lighter scrim.
   * `palette` is the command palette's (UI-SPEC §0.6): 540 px of content inside the hairline, hung
   * 90 px under the top of the window rather than centred, clipped to its corners, over the lighter
   * scrim — a bare frame, its height the content's. `ask` is a question over the app (the drop's
   * "Add to your library?"): 540 px of content inside 20 px of padding and the hairline, its title
   * row close over the line under it. `who` is what the dialog is about, in mono beside its title
   * ("Edit tags" · `Beaver_LowPoly`, or `3 assets`) — part of its accessible name.
   * `confirm` is a question with two answers (`ConfirmDialog`, contract state
   * `settings+models+ask`): 440 px of content inside 20 px of padding and the hairline, the title
   * close over the message, the answers 16 px under it. `closeButton={false}` leaves the ✕ out of
   * the title bar — Escape and the scrim still close it — for a dialog whose answers are its only
   * controls.
   * `stats` is Pack stats' (UI-SPEC §15, contract state `packstats`): 620 px of content inside 22 px
   * of padding and the hairline; its `description` is the mono line of facts under the title.
   *
   * `scrimCloses={false}` keeps a click on the scrim from closing a dialog Escape still closes
   * (the approval prompt, UI-SPEC §11.6b: no click-to-dismiss — a click that misses the panel is
   * not an answer). `tone="warning"` draws the panel's hairline in the warning colour (the same
   * prompt: something outside the app is asking).
   *
   * `keys` are bound in the dialog's own keymap scope for as long as it is open (Quick Look's
   * Space and ← →): a handler that returns `false` leaves the key to whatever has focus.
   * `scrimAttrs` and `panelAttrs` reach the scrim and the panel (the contract gate marks them).
   */
  let {
    open = $bindable(false),
    title,
    who,
    description,
    size = "sm",
    bare = false,
    dismissable = true,
    scrimCloses = true,
    tone,
    closeButton = true,
    keys = {},
    scrimAttrs = {},
    panelAttrs = {},
    titleAttrs = {},
    descAttrs = {},
    onclose,
    children,
    footer,
    head,
  }: {
    open?: boolean;
    title: string;
    /** What it is about, beside the title. */
    who?: string;
    description?: string;
    size?: "sm" | "md" | "wide" | "wizard" | "frame" | "palette" | "ask" | "confirm" | "stats";
    bare?: boolean;
    dismissable?: boolean;
    /** Whether a click on the scrim closes it (when `dismissable`); Escape is unaffected. */
    scrimCloses?: boolean;
    /** `warning`: the panel's hairline in the warning colour. */
    tone?: "warning";
    /** Whether the title bar carries the ✕ (a dismissable dialog's; Escape and the scrim close it either way). */
    closeButton?: boolean;
    keys?: Record<string, KeyHandler>;
    scrimAttrs?: Record<`data-${string}`, string | undefined>;
    panelAttrs?: Record<`data-${string}`, string | undefined>;
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    descAttrs?: Record<`data-${string}`, string | undefined>;
    onclose?: () => void;
    children?: Snippet;
    footer?: Snippet;
    head?: Snippet<[{ titleId: string; close: () => void }]>;
  } = $props();

  const uid = $props.id();

  function close() {
    if (!open) return;
    open = false;
    onclose?.();
  }

  function modal(layer: HTMLElement) {
    const opener = document.activeElement;
    overlayHost().appendChild(layer);
    const release = pushModal(layer);
    const scope = keymap.push("dialog");
    scope.bind("Escape", () => untrack(() => (dismissable ? close() : undefined)), { inInputs: true });
    // The combos are fixed when the dialog opens; each press runs the handler given at that moment.
    for (const combo of untrack(() => Object.keys(keys))) scope.bind(combo, (event) => untrack(() => keys[combo]?.(event)));

    const panel = layer.querySelector<HTMLElement>('[role="dialog"]')!;
    // A bare dialog has no body of its own: its content is the caller's, and focus starts on the panel.
    const body = untrack(() => bare) ? null : panel.querySelector<HTMLElement>(":scope > .body");
    const target =
      panel.querySelector<HTMLElement>("[data-autofocus]") ??
      (body ? focusables(body)[0] : undefined) ??
      panel;
    target.focus();

    return () => {
      scope.pop();
      release();
      layer.remove();
      restoreFocus(opener);
    };
  }
</script>

{#if open}
  <div class="layer" class:top={size === "palette"} {@attach modal}>
    <!-- The scrim is a pointer target only; Escape is its keyboard equivalent. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="scrim" class:frame={size === "frame"} class:light={size === "palette"} onclick={() => dismissable && scrimCloses && close()} {...scrimAttrs}></div>
    <div
      class="panel {size}"
      class:bare
      class:warning={tone === "warning"}
      role="dialog"
      aria-modal="true"
      aria-label={bare ? title : undefined}
      aria-labelledby={bare ? undefined : who ? `${uid}-title ${uid}-who` : `${uid}-title`}
      aria-describedby={description && !bare ? `${uid}-desc` : undefined}
      tabindex="-1"
      onkeydown={(e) => trapTab(e, e.currentTarget)}
      {...panelAttrs}
    >
      {#if bare}
        {@render children?.()}
      {:else}
        {#if head}
          {@render head({ titleId: `${uid}-title`, close })}
        {:else}
          <header class="head">
            <h2 id="{uid}-title" class="title" class:with-who={!!who} {...titleAttrs}>{title}</h2>
            {#if who}<span id="{uid}-who" class="who">{who}</span>{/if}
            {#if dismissable && closeButton}<IconButton icon="action-clear" label="Close" onclick={close} />{/if}
          </header>
        {/if}
        <div class="body">
          {#if description}<p id="{uid}-desc" class="desc" {...descAttrs}>{description}</p>{/if}
          {@render children?.()}
          {#if footer}<footer class="foot">{@render footer()}</footer>{/if}
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .layer {
    position: fixed;
    inset: 0;
    z-index: var(--z-dialog);
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .scrim {
    position: absolute;
    inset: 0;
    background: var(--ls-backdrop-a74);
    backdrop-filter: blur(var(--space-4));
  }

  .panel {
    position: relative;
    max-width: 92vw;
    max-height: 88vh;
    overflow-y: auto;
    padding: var(--space-20);
    background: var(--ls-surface-raised);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-12);
    box-shadow: var(--shadow-8-32-a60);
    animation: rise var(--dur-180) ease;
    user-select: text;
  }

  /* Focus on the panel itself means "in this dialog": the panel is the indicator, and it keeps its
     shadow instead of trading it for the ring a focused control draws. */
  .panel:focus-visible {
    box-shadow: var(--shadow-8-32-a60) !important;
  }

  .sm {
    width: var(--dialog-w-sm);
  }

  .md {
    width: var(--dialog-w-md);
    padding: var(--space-22);
  }

  .stats {
    box-sizing: content-box;
    width: var(--dialog-w-stats);
    max-width: 94vw;
    max-height: 86vh;
    padding: var(--space-22);
  }

  .stats .desc {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .wizard {
    box-sizing: content-box;
    width: var(--dialog-w-md);
    padding: var(--space-22);
  }

  /* The width is the content's: the hairline is outside it, as the prototype's panel measures. */
  .wide {
    box-sizing: content-box;
    width: var(--dialog-w-wide);
    max-width: 94vw;
  }

  .top {
    align-items: flex-start;
    padding-top: var(--space-90);
  }

  .scrim.light {
    background: var(--ls-backdrop-a60);
  }

  /* The width is the content's, inside the hairline (the prototype's 540 px panel). */
  .panel.palette {
    box-sizing: content-box;
    width: var(--dialog-w-md);
    max-height: none;
    box-shadow: var(--shadow-12-32-a55);
    animation-duration: var(--dur-150);
  }

  .ask {
    box-sizing: content-box;
    width: var(--dialog-w-md);
    max-height: none;
  }

  .ask .head {
    margin-bottom: var(--space-6);
  }

  .ask .foot {
    margin-top: var(--space-16);
  }

  /* The width is the content's, inside the hairline (the prototype's 440 px confirm). */
  .confirm {
    box-sizing: content-box;
    width: var(--dialog-w-confirm);
  }

  .confirm .head {
    margin-bottom: var(--space-6);
  }

  .confirm .desc {
    margin-bottom: var(--space-16);
  }

  .confirm .foot {
    margin-top: 0;
  }

  .scrim.frame {
    background: var(--ls-backdrop-a60);
    backdrop-filter: blur(var(--space-3));
  }

  /* The width is the content's, as the prototype's panel measures (640 px inside 32 px and the hairline). */
  .panel.frame {
    box-sizing: content-box;
    width: var(--dialog-w-frame);
    max-width: 90vw;
    padding: var(--space-32);
    border-color: var(--ls-gold);
    border-radius: 0;
    box-shadow: none; /* the clipped corners would cut a shadow off */
    clip-path: polygon(var(--space-16) 0, 100% 0, 100% calc(100% - var(--space-16)), calc(100% - var(--space-16)) 100%, 0 100%, 0 var(--space-16));
    animation-duration: var(--dur-300);
  }

  .panel.warning {
    border-color: var(--ls-warning-a45);
  }

  .bare {
    display: flex;
    padding: 0;
    overflow: hidden;
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    margin-bottom: var(--space-14);
  }

  .title {
    margin: 0 auto 0 0;
    font-family: var(--ff-display);
    font-size: var(--fs-17);
    font-weight: var(--fw-700);
    letter-spacing: var(--track-0_5);
    color: var(--ls-text);
  }

  .title.with-who {
    margin-right: 0;
    flex-shrink: 0;
  }

  .who {
    min-width: 0;
    margin-right: auto;
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .desc {
    margin: 0 0 var(--space-14);
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .foot {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-8);
    margin-top: var(--space-18);
  }

  @keyframes rise {
    from {
      transform: translateY(var(--space-6));
      opacity: 0;
    }
  }
</style>

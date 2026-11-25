<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  import { restoreFocus } from "./focus";
  import Icon, { type IconBox } from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * A dock pinned to the window's bottom-right corner, above the page and below every overlay:
   * the staging tray (DESIGN-GUIDELINES §7 "Staging tray"). A raised panel on a gold hairline with
   * a soft gold glow — an action surface, so gold, not the AI's arcane.
   *
   * Its head is a gold title (with the mark that stands for it), then `meta` — what the tray is
   * for and how much is in it — and `action`, a quiet control pushed to the far end. A landmark
   * (`<aside>`) named by its title, so it can be reached without walking the page.
   *
   * Not an overlay: it pushes no keymap scope and traps nothing, so the page's keys still act while
   * focus is on one of its buttons (and, as everywhere, not while it is in its text field). It
   * lives inside the app root, so an open modal makes it inert with the rest of the page. What it
   * shares with the overlays is where focus goes when you leave: **Escape** inside it hands focus
   * back to where it came from, and does not reach the page's own Escape; and when the tray goes
   * away with focus inside (its last pick unstaged), focus goes back there too instead of falling
   * to the document.
   *
   * `placement="inline"` is the same dock laid out by its owner instead of pinned to the corner,
   * and `tone="neutral"` draws it on the strong hairline with no glow: the jobs tray, which sits
   * at the main pane's other corner and is a report, not an action surface.
   */
  let {
    title,
    icon,
    iconBox,
    titleAttrs = {},
    placement = "corner",
    tone = "gold",
    meta,
    action,
    children,
    ...rest
  }: HTMLAttributes<HTMLElement> & {
    title: string;
    icon?: IconName;
    /** The width the icon takes: the advance of the glyph the prototype draws there. */
    iconBox?: IconBox;
    titleAttrs?: Record<`data-${string}`, string | undefined>;
    placement?: "corner" | "inline";
    tone?: "gold" | "neutral";
    meta?: Snippet;
    action?: Snippet;
    children: Snippet;
  } = $props();

  const uid = $props.id();

  /** Remember where focus was before it came in; give it back on Escape and on the way out. */
  function dock(tray: HTMLElement) {
    let came: Element | null = null;
    // Whether focus is in the tray. Not read from `document.activeElement` on the way out: by the
    // time this attachment is torn down the tray's nodes are already gone and focus with them.
    let inside = false;
    const onFocusIn = (e: FocusEvent) => {
      inside = true;
      const from = e.relatedTarget;
      if (from instanceof Element && !tray.contains(from)) came = from;
    };
    const onFocusOut = (e: FocusEvent) => {
      if (!(e.relatedTarget instanceof Node && tray.contains(e.relatedTarget))) inside = false;
    };
    // A focus that arrives with no `relatedTarget` (a click, a programmatic focus) came from what
    // the document had focused before it — recorded as the document's focus moves.
    const onDocFocusIn = (e: FocusEvent) => {
      if (e.target instanceof Element && !tray.contains(e.target)) came = e.target;
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || !came?.isConnected) return;
      e.preventDefault();
      restoreFocus(came);
    };
    tray.addEventListener("focusin", onFocusIn);
    tray.addEventListener("focusout", onFocusOut);
    tray.addEventListener("keydown", onKeyDown);
    document.addEventListener("focusin", onDocFocusIn);
    return () => {
      tray.removeEventListener("focusin", onFocusIn);
      tray.removeEventListener("focusout", onFocusOut);
      tray.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("focusin", onDocFocusIn);
      const lost = document.activeElement === null || document.activeElement === document.body;
      if (inside && (lost || tray.contains(document.activeElement))) restoreFocus(came);
    };
  }
</script>

<aside class="tray {placement} {tone}" aria-labelledby="{uid}-title" {...rest} {@attach dock}>
  <header class="head">
    <h2 id="{uid}-title" class="title" {...titleAttrs}>{#if icon}<Icon name={icon} size="12" box={iconBox} />{" "}{/if}{title}</h2>
    {@render meta?.()}
    {#if action}<span class="action">{@render action()}</span>{/if}
  </header>
  {@render children()}
</aside>

<style>
  .tray {
    z-index: var(--z-tray);
    box-sizing: content-box;
    width: var(--tray-w);
    padding: var(--space-12) var(--space-14);
    background: var(--ls-surface-raised);
    border: 1px solid var(--ls-gold);
    border-radius: var(--r-10);
    box-shadow: var(--shadow-8-24-a45), var(--glow-gold-16-a15);
    animation: rise var(--dur-200) ease;
  }

  .corner {
    position: fixed;
    right: var(--space-16);
    bottom: var(--space-16);
  }

  .neutral {
    border-color: var(--ls-border-strong);
    box-shadow: var(--shadow-8-24-a45);
  }

  .neutral .title {
    color: var(--ls-text);
  }

  /* The jobs tray's head sits 8 px over its meter (or its first row). */
  .neutral .head {
    margin-bottom: var(--space-8);
  }

  .head {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    margin-bottom: var(--space-10);
  }

  .title {
    flex: none;
    margin: 0;
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-gold);
    white-space: nowrap;
  }

  .action {
    display: flex;
    flex: none;
    margin-left: auto;
  }

  @keyframes rise {
    from {
      transform: translateY(var(--space-8));
      opacity: 0;
    }
  }
</style>

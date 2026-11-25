<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";

  /**
   * A fully rounded button (Traits, UI-SPEC §9.1): a choice among a few (the *applies to* scopes),
   * a toggle (✦ teaching / ⏸ paused, ✎ style), an action on a card (⌕ find tagged), an offer
   * (+ rock · 3). Tones:
   * - `off` — muted on the strong hairline; `on` — gold-bright on a gold hairline (the chosen one);
   * - `arcane` — the identifier's colour (teaching; a tag to promote); `dim` — paused;
   * - `quiet` / `caution` — a disclosure on the faint hairline, dim or amber (a source's exclusions);
   * - `missing` — amber on an amber hairline, filled faintly while pressed (a source's `N missing`).
   * Sizes: `sm` 10 px type (a card's actions), `md` 11 px (a choice), `lg` 11 px with more room (an
   * offer), `action` 11 px wide (a card's head action), `chip` 10 px with a gap (a disclosure), `path` 11 px mono (a folder preset — the Connect wizard's
   * destinations). `pressed` makes it a toggle (`aria-pressed`) — state is said, not only coloured.
   */
  let {
    tone = "off",
    size = "md",
    pressed,
    children,
    ...rest
  }: HTMLButtonAttributes & {
    tone?: "off" | "on" | "arcane" | "dim" | "quiet" | "caution" | "missing";
    size?: "sm" | "md" | "lg" | "action" | "chip" | "path";
    pressed?: boolean;
    children: Snippet;
  } = $props();
</script>

<button type="button" class="pill {tone} {size}" aria-pressed={pressed} {...rest}>{@render children()}</button>

<style>
  .pill {
    display: inline-flex;
    flex: none;
    align-items: center;
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-pill);
    color: var(--ls-text-muted);
    white-space: nowrap;
    transition:
      border-color var(--dur-120) ease,
      color var(--dur-120) ease;
  }

  .sm {
    padding: var(--space-2) var(--space-10);
    font-size: var(--fs-10);
  }

  .md {
    padding: var(--space-2) var(--space-10);
    font-size: var(--fs-11);
  }

  .lg {
    padding: var(--space-3) var(--space-12);
    font-size: var(--fs-11);
  }

  .action {
    padding: var(--space-2) var(--space-12);
    font-size: var(--fs-11);
  }

  .chip {
    gap: var(--space-5);
    padding: var(--space-3) var(--space-9);
    font-size: var(--fs-10);
  }

  .path {
    padding: var(--space-3) var(--space-11);
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
  }

  .quiet,
  .caution {
    color: var(--ls-text-dim);
    border-color: var(--ls-border);
  }

  .caution {
    color: var(--ls-warning);
  }

  .missing {
    color: var(--ls-warning);
    border-color: var(--ls-warning-a40);
  }

  .missing[aria-pressed="true"] {
    background: var(--ls-warning-a8);
  }

  .missing:hover:not(:disabled) {
    border-color: var(--ls-warning);
  }

  .off:hover:not(:disabled) {
    color: var(--ls-text);
    border-color: var(--ls-text-dim);
  }

  .on {
    color: var(--ls-gold-bright);
    border-color: var(--ls-gold-a55);
  }

  .arcane {
    color: var(--ls-arcane);
    border-color: var(--ls-arcane-a40);
  }

  .arcane:hover:not(:disabled) {
    border-color: var(--ls-arcane);
  }

  .dim {
    color: var(--ls-text-dim);
  }

  .dim:hover:not(:disabled) {
    border-color: var(--ls-arcane);
  }

  .pill:disabled {
    opacity: var(--op-35);
  }
</style>

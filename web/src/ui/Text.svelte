<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  /**
   * Running text at the sizes the prototype uses beside controls — so a feature never sets a font
   * or a colour itself:
   * - `label` — a result count beside a toolbar ("19 assets · all libraries"): 12 px, muted;
   * - `selection` — how many are picked, in the bulk bar ("3 selected"): 12 px, bright gold, bold;
   * - `hint` — a keyboard hint in a toolbar: 11 px, dim;
   * - `count` — how many, in mono figures beside a title ("3 assets"): 11 px, muted;
   * - `prefix` — what a field's value is appended to ("→ MyRPG /"): 11 px, muted, one line, cut
   *   with an ellipsis when the name is long;
   * - `note` — a line under a group ("quick-tag from your trait library"): 10 px, dim;
   * - `accent` — the same in gold, naming what gold marks (the review's "◆ keeper");
   * - `empty` — what a group says when it has nothing ("No traits yet — run Identify."): italic;
   * - `nothing` — the same for a list a search narrowed to nothing ("No traits match."): 11 px;
   * - `warning` — a note that asks for attention (missing links are skipped on export);
   * - `refusal` — why what was typed into the field above was not taken, in red: 11 px, a block;
   * - `caption` — a line laid over a picture, on a backdrop that keeps it legible ("low-res
   *   pre-render · orbit viewport in app"): 10 px, dim;
   * - `lead` — the sentence that opens a dialog's step ("Pick the project folder — …"): 12 px,
   *   muted, a block;
   * - `code` — a file name or path inside running text: mono, in the text colour, at its line's size;
   * - `state` / `state-on` — what a group of settings comes to, under it ("Agents get metadata
   *   only…"): 11 px, dim — arcane when it lets something happen.
   * - `secret` / `secret-none` — a token in a well, beside its buttons (an agent destination's own
   *   access token): 11 px mono, one line cut with an ellipsis — bright gold, or dim when there is
   *   none;
   * - `explain` / `explain-warning` — a sentence that explains what is beside it, or a verdict (Locate…'s
   *   note and the engine's answer): 11 px, a block, slate — amber when it refuses.
   * `center` centres a block variant in its container (a caption under a full-width button).
   * `wrap` lets a one-line variant wrap where its row runs out of room (the Library toolbar's hint
   * beside a wide inspector column).
   */
  let {
    variant = "label",
    center = false,
    wrap = false,
    children,
    ...rest
  }: HTMLAttributes<HTMLSpanElement> & {
    variant?: "explain" | "explain-warning" | "label" | "selection" | "hint" | "count" | "prefix" | "note" | "accent" | "empty" | "nothing" | "warning" | "refusal" | "caption" | "lead" | "code" | "state" | "state-on" | "secret" | "secret-none";
    center?: boolean;
    wrap?: boolean;
    children: Snippet;
  } = $props();
</script>

<span class="text {variant}" class:center class:wrap {...rest}>{@render children()}</span>

<style>
  .text.wrap {
    white-space: normal;
  }

  .label {
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .selection {
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
    color: var(--ls-gold-bright);
    white-space: nowrap;
  }

  .hint {
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    white-space: nowrap;
  }

  .count {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
    white-space: nowrap;
  }

  .prefix {
    max-width: var(--field-prefix-max-w);
    font-size: var(--fs-11);
    color: var(--ls-text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .note,
  .empty,
  .nothing,
  .warning {
    display: block;
  }

  .center {
    text-align: center;
  }

  .nothing {
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    font-style: italic;
  }

  .note {
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
  }

  .accent {
    font-size: var(--fs-10);
    color: var(--ls-gold);
  }

  .empty {
    font-size: var(--fs-12);
    color: var(--ls-text-dim);
    font-style: italic;
  }

  .warning {
    font-size: var(--fs-10);
    color: var(--ls-warning);
  }

  .refusal {
    display: block;
    font-size: var(--fs-11);
    color: var(--ls-danger);
  }

  .lead {
    display: block;
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .code {
    font-family: var(--ff-mono);
    color: var(--ls-text);
  }

  .state {
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .state-on {
    font-size: var(--fs-11);
    color: var(--ls-arcane);
  }

  .secret,
  .secret-none {
    display: block;
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-gold-bright);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .secret-none {
    color: var(--ls-text-dim);
  }

  .explain,
  .explain-warning {
    display: block;
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
  }

  .explain-warning {
    color: var(--ls-warning);
  }

  .caption {
    display: block;
    padding: var(--space-2) var(--space-8);
    border-radius: var(--r-4);
    background: var(--ls-bg-a70);
    font-size: var(--fs-10);
    color: var(--ls-text-dim);
    white-space: nowrap;
  }
</style>

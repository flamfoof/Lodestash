<script lang="ts" module>
  export type ButtonVariant =
    | "primary"
    | "secondary"
    | "ghost"
    | "danger"
    | "link"
    | "dashed"
    | "outline-gold"
    | "outline-arcane"
    | "arcane"
    | "quiet-gold"
    | "outline-success"
    | "gold-line"
    | "quiet-danger"
    | "favorite"
    | "success"
    | "success-line"
    | "quiet-arcane";
  export type ButtonSize = "xs" | "sm" | "md" | "lg" | "pill" | "block" | "block-sm" | "bar" | "row" | "line" | "tile" | "tile-wide" | "cta" | "slim" | "form" | "xl" | "hero" | "card" | "card-wide" | "action" | "step" | "dialog" | "block-xs" | "block-md" | "mini" | "strip" | "strip-sm" | "strip-wide" | "strip-cta" | "pager" | "block-lg" | "state" | "field" | "crumb" | "block-foot";
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLButtonAttributes } from "svelte/elements";
  import Icon, { type IconBox, type IconSize } from "./Icon.svelte";
  import type { IconName } from "./icons.generated";

  /**
   * The one button. Variants and sizes are the prototype's:
   * - `primary` — the gold gradient call to action ("+ Create", "Open library →");
   * - `secondary` — outlined, muted ("★ Favorites", "⚑ Filters", "+ stage");
   * - `ghost` — text only until hovered; `danger` — outlined red; `link` — inline text action;
   * - `dashed` — the dashed, full-width "+ Add source…" row at the foot of a rail;
   * - `outline-gold` / `outline-arcane` / `arcane` — the inspector's actions: ⟡ Stage (gold
   *   outline), ✦ Re-identify (arcane outline), ✦ Identify now (arcane fill);
   * - `quiet-gold` — an action in the bulk bar ("+ Add tag", "⟡ Stage all"): gold text on a faint
   *   gold hairline, regular weight — one of several in a row, none of them the call to action.
   * - `outline-success` — what brings something back ("↩ Restore"): green text on a green hairline.
   * - `gold-line` / `quiet-danger` — a card's own two actions: the one that opens it ("Browse →":
   *   gold, bold, on a faint gold hairline) and the quiet ✕ that turns red under the pointer.
   * `card` is the size of a button at the foot of a card (5/12 px, 12 px type, a 5 px corner) and
   * `card-wide` the same taking the row's remaining width, its label centred.
   * `bar` is the size of a button in that bar (2/10 px, the bar's 12 px type, a 4 px corner);
   * `row` the size of one at the end of a table row (2/12 px, 11 px type, a 4 px corner);
   * `line` the size of one at the end of a group's line (Packages: 2/10 px, 11 px type, 4 px);
   * `tile` / `tile-wide` the size of one at the foot of a tile (Unity Assets: 4/10 and 4/12 px, 11 px
   * type, a 5 px corner); `cta` a screen's one call to action in its head (8/16 px, 13 px, 7 px).
   * `success` is the green gradient call to action ("＋ Add Unity packages…"), `success-line` the
   * green-on-green-hairline action that opens something ("Open →").
   * `slim` (4/10 px, 11 px) and `form` (6/16 px, 13 px) are a form card's toggle and its submit
   * (Traits' ⚙ advanced and + Add trait), at the button's 6 px corner. `step` (8/14 px, 12 px) is a
   * wizard's way back ("← Back") beside its `block` call to action.
   * `mark` is a leading glyph drawn a step up from the label (the ＋ of a `cta`).
   * `md` is the toolbar size (5/11 px padding, 12 px type); `xs` the on-thumbnail size (2/8, 11 px);
   * `sm` the settings-row size (2/9, 10 px); `lg` the screen-header size (7/16, 13 px); `pill` the
   * rounded "⤢ full size" on a preview (4/12, 11 px); `block` / `block-sm` fill their column (8 px
   * and 7 px tall padding, 13 and 12 px type); `block-xs` the compare pane's Keep under a column
   * (6 px tall padding, 12 px type). `mini` is an action at the end of a row inside a dialog (the
   * tag editor's "✓ keep" and "+ all": 1/8 px, 11 px type in the regular weight, a 4 px corner).
   * `onMedia` puts the translucent backdrop behind it that keeps it legible over a thumbnail;
   * `accent` is what an asset's own action turns under the pointer (gold: stage; arcane: looking
   * closer) — on a thumbnail (gold unless said), and in a list row, where it is given without
   * `onMedia`. `favorite` is the ☆/★ pin of a list row: slate until `active`, then gold.
   * `active` is the gold "this is filtering the view" state: `true` is the Filters button with
   * filters set, `"pressed"` the brighter on-state of a toggle (★ Favorites on).
   * An icon replaces the prototype's leading Unicode glyph at the glyph's advance (`iconBox`).
   *
   * `unavailable` is why the button cannot act now: it is drawn inert **by shape as well as
   * strength** — struck through, at 35 % — as the prototype draws an action whose file cannot be
   * reached (DESIGN-GUIDELINES: colour or dimness alone never carries a state). Unlike `disabled`
   * it stays in the tab order with the reason as its tooltip and description (`aria-disabled`), so
   * the reason can be reached from the keyboard; a press does nothing. `block-md` is half of a
   * pair that fills a panel's width (8 px tall padding, 12 px type); `block-foot` a dialog's call to action
   * across its foot (Pack stats' Browse … in Library →: 9 px tall padding, 13 px type).
   *
   * The pack browser's strips (contract states `unity+pack…`): `strip` is the way back at the start
   * of a head strip ("← Libraries": 5/11 px, 12 px type), `strip-sm` an action at its end ("↻ Sync":
   * 5/11 px, 11 px), `strip-wide` the one that leads somewhere ("Browse in Library →", "▶ Extract
   * this file": 5/13 px, 11 px) and `strip-cta` the bar's call to action ("▶ Extract selected (N)":
   * the same box, its parts 8 px apart); `pager` is a page step ("← Prev": 4/11 px, 11 px);
   * `block-lg` the pane's one call to action across its width ("⇢ Add to project": 9/16 px, 13 px,
   * an 8 px corner). `state` is the one action of an empty state ("✦ Ask AI for »…«", "Open Settings":
   * 7/14 px, 12 px type, semibold whatever the variant).
   */
  let {
    variant = "secondary",
    size = "md",
    icon,
    iconSize = "12",
    iconBox,
    onMedia = false,
    accent,
    active = false,
    unavailable,
    type = "button",
    onclick,
    title,
    children,
    leading,
    trailing,
    mark,
    ...rest
  }: HTMLButtonAttributes & {
    variant?: ButtonVariant;
    size?: ButtonSize;
    icon?: IconName;
    iconSize?: IconSize;
    iconBox?: IconBox;
    onMedia?: boolean;
    accent?: "gold" | "arcane";
    active?: boolean | "pressed";
    /** Why it cannot act now: drawn struck through and dim, and a press does nothing. */
    unavailable?: string;
    children?: Snippet;
    /** Before the label, separated by the button's gap (the "+" of "+ Add source…"). */
    leading?: Snippet;
    /** After the label, separated by the button's gap (a count pill, a caret). */
    trailing?: Snippet;
    /** A leading glyph, a step larger than the label (the ＋ of a `cta`). Decorative. */
    mark?: string;
  } = $props();
</script>

<button
  {type}
  class="btn {variant} {size}"
  class:on-media={onMedia}
  class:accent={onMedia || accent !== undefined}
  class:arcane-accent={accent === "arcane"}
  class:active={!!active}
  class:pressed={active === "pressed"}
  class:struck={unavailable !== undefined}
  aria-disabled={unavailable !== undefined ? "true" : undefined}
  title={unavailable ?? title}
  onclick={(event) => (unavailable !== undefined ? event.preventDefault() : onclick?.(event))}
  {...rest}
>
  {#if mark}<span class="mark" aria-hidden="true">{mark}</span>{/if}
  {@render leading?.()}
  <span class="label">
    {#if icon}<Icon name={icon} size={iconSize} box={iconBox} />{" "}{/if}{@render children?.()}
  </span>
  {@render trailing?.()}
</button>

<style>
  .btn {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    white-space: nowrap;
    color: var(--ls-text-muted);
    border-radius: var(--r-6);
    transition:
      border-color var(--dur-120) ease,
      color var(--dur-120) ease,
      box-shadow var(--dur-120) ease;
  }

  .btn:disabled {
    opacity: var(--op-35);
  }

  /* Inert, with a reason to read: marked by shape too. */
  .btn.struck {
    opacity: var(--op-35);
    text-decoration: line-through;
    cursor: default;
  }

  /* ---- sizes ---- */
  .xs {
    padding: var(--space-2) var(--space-8);
    font-size: var(--fs-11);
    border-radius: var(--r-4);
  }

  .sm {
    padding: var(--space-2) var(--space-9);
    font-size: var(--fs-10);
    border-radius: var(--r-4);
    gap: var(--space-5);
  }

  .md {
    padding: var(--space-5) var(--space-11);
    font-size: var(--fs-12);
    gap: var(--space-6);
  }

  .lg {
    padding: var(--space-7) var(--space-16);
  }

  .card,
  .card-wide {
    padding: var(--space-5) var(--space-12);
    font-size: var(--fs-12);
    border-radius: var(--r-5);
  }

  .card-wide {
    flex: 1;
    justify-content: center;
    padding: var(--space-5) 0;
  }

  /* One of the decisions under something being reviewed ("Keep both", "Merge tags"). */
  .action {
    padding: var(--space-6) var(--space-14);
    font-size: var(--fs-12);
  }

  /* A screen's one call to action, in its head ("✦ Identify all"). */
  .hero {
    padding: var(--space-10) var(--space-20);
  }

  .arcane.hero {
    box-shadow: var(--glow-arcane-12-a25);
  }

  .arcane.hero:hover:not(:disabled) {
    box-shadow: var(--glow-arcane-18-a50);
  }

  /* The one action of a screen-sized empty state ("Browse Library →"). */
  .xl {
    padding: var(--space-8) var(--space-16);
  }

  .pill {
    padding: var(--space-4) var(--space-12);
    font-size: var(--fs-11);
    border-radius: var(--r-pill);
    gap: var(--space-6);
  }

  .block,
  .block-foot,
  .block-lg,
  .block-md,
  .block-sm,
  .block-xs {
    display: flex;
    justify-content: center;
    width: 100%;
    min-width: 0;
  }

  .bar {
    padding: var(--space-2) var(--space-10);
    font-size: var(--fs-12);
    border-radius: var(--r-4);
  }

  .row {
    padding: var(--space-2) var(--space-12);
    font-size: var(--fs-11);
    border-radius: var(--r-4);
  }

  .line {
    padding: var(--space-2) var(--space-10);
    font-size: var(--fs-11);
    border-radius: var(--r-4);
  }

  .tile {
    padding: var(--space-4) var(--space-10);
    font-size: var(--fs-11);
    border-radius: var(--r-5);
  }

  .tile-wide {
    padding: var(--space-4) var(--space-12);
    font-size: var(--fs-11);
    border-radius: var(--r-5);
  }

  .cta {
    gap: var(--space-8);
    padding: var(--space-8) var(--space-16);
    font-size: var(--fs-13);
    border-radius: var(--r-7);
  }

  .slim {
    padding: var(--space-4) var(--space-10);
    font-size: var(--fs-11);
  }

  .form {
    padding: var(--space-6) var(--space-16);
    font-size: var(--fs-13);
  }

  /* A question's answers, at the foot of a dialog ("Cancel", "Add 1 folder"). */
  .dialog {
    padding: var(--space-7) var(--space-14);
    font-size: var(--fs-12);
  }

  .mini {
    padding: var(--space-1) var(--space-8);
    font-size: var(--fs-11);
    font-weight: var(--fw-400);
    border-radius: var(--r-4);
  }

  /* A step back in a wizard, beside its full-width call to action ("← Back"). */
  .step {
    padding: var(--space-8) var(--space-14);
    font-size: var(--fs-12);
  }

  .strip {
    padding: var(--space-5) var(--space-11);
    font-size: var(--fs-12);
  }

  .strip-sm {
    padding: var(--space-5) var(--space-11);
    font-size: var(--fs-11);
  }

  .strip-wide,
  .strip-cta {
    padding: var(--space-5) var(--space-13);
    font-size: var(--fs-11);
  }

  .strip-cta {
    gap: var(--space-8);
  }

  .state {
    padding: var(--space-7) var(--space-14);
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
  }

  /* Beside a field it submits ("Check"): the field's own 5/10 px and 11 px type. */
  .field {
    padding: var(--space-5) var(--space-10);
    font-size: var(--fs-11);
    border-radius: var(--r-4);
  }

  .pager {
    padding: var(--space-4) var(--space-11);
    font-size: var(--fs-11);
  }

  /* At the head of a breadcrumb ("▤ Folders", the narrow Folders view's fold): 3/10 px, 12 px. */
  .crumb {
    gap: var(--space-6);
    padding: var(--space-3) var(--space-10);
    font-size: var(--fs-12);
  }

  /* Open, it is lit, not filtering: the faint fill. */
  .crumb.active {
    background: var(--ls-gold-a8);
  }

  .block-lg {
    gap: var(--space-8);
    padding: var(--space-9) var(--space-16);
    font-size: var(--fs-13);
    border-radius: var(--r-8);
  }

  .cta .mark {
    font-size: var(--fs-15);
  }

  /* A label longer than its column is cut, not spilled (a long project name in "Import all → …"). */
  .block .label,
  .block-foot .label,
  .block-lg .label,
  .block-md .label,
  .block-sm .label,
  .block-xs .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .block {
    padding: var(--space-8) 0;
    font-size: var(--fs-13);
  }

  /* A dialog's full-width call to action at its foot (Pack stats' Browse … in Library →). */
  .block-foot {
    padding: var(--space-9) 0;
    font-size: var(--fs-13);
  }

  .block-md {
    padding: var(--space-8) 0;
    font-size: var(--fs-12);
  }

  .block-sm {
    padding: var(--space-7) 0;
    font-size: var(--fs-12);
  }

  .block-xs {
    padding: var(--space-6) 0;
    font-size: var(--fs-12);
  }

  /* ---- variants ---- */
  .primary {
    background: var(--grad-gold);
    color: var(--ls-on-gold);
    font-weight: var(--fw-600);
  }

  .primary:hover:not(:disabled) {
    box-shadow: var(--glow-gold-14-a50);
  }

  .secondary {
    border: 1px solid var(--ls-border-strong);
  }

  .secondary:hover:not(:disabled) {
    border-color: var(--ls-text-dim);
    color: var(--ls-text);
  }

  .ghost:hover:not(:disabled) {
    color: var(--ls-text);
    background: var(--ls-surface-raised);
  }

  .danger {
    color: var(--ls-danger);
    border: 1px solid var(--ls-danger-a40);
  }

  /* A question's danger answer ("Remove models"): the outline, in the weight of an answer. */
  .danger.dialog {
    font-weight: var(--fw-600);
  }

  .danger:hover:not(:disabled) {
    border-color: var(--ls-danger);
    box-shadow: var(--glow-danger-10-a20);
  }

  .gold-line {
    color: var(--ls-gold);
    border: 1px solid var(--ls-gold-a40);
    font-weight: var(--fw-600);
  }

  .gold-line:hover:not(:disabled) {
    border-color: var(--ls-gold);
  }

  .quiet-danger {
    color: var(--ls-text-dim);
    border: 1px solid var(--ls-border-strong);
  }

  .quiet-danger:hover:not(:disabled) {
    color: var(--ls-danger);
    border-color: var(--ls-danger-a50);
  }

  .outline-success {
    color: var(--ls-success);
    border: 1px solid var(--ls-success-a40);
  }

  .outline-success:hover:not(:disabled) {
    border-color: var(--ls-success);
  }

  .link {
    padding: 0;
    color: var(--ls-gold);
    font-weight: var(--fw-600);
  }

  .link:hover:not(:disabled) {
    color: var(--ls-gold-bright);
  }

  .dashed {
    display: flex;
    width: 100%;
    gap: var(--space-8);
    padding: var(--space-6) var(--space-14);
    border: 1px dashed var(--ls-border-strong);
    color: var(--ls-text-dim);
    font-size: var(--fs-12);
  }

  .dashed:hover:not(:disabled) {
    color: var(--ls-gold);
    border-color: var(--ls-gold-a50);
  }

  .outline-gold {
    color: var(--ls-gold);
    border: 1px solid var(--ls-gold-a45);
    font-weight: var(--fw-600);
  }

  .outline-gold.mini {
    font-weight: var(--fw-400);
  }

  .outline-gold:hover:not(:disabled) {
    border-color: var(--ls-gold);
    box-shadow: var(--glow-gold-10-a25);
  }

  .quiet-gold {
    color: var(--ls-gold);
    border: 1px solid var(--ls-gold-a40);
  }

  .quiet-gold:hover:not(:disabled) {
    border-color: var(--ls-gold);
  }

  .outline-arcane {
    color: var(--ls-arcane);
    border: 1px solid var(--ls-arcane-a35);
  }

  .success {
    background: var(--grad-success);
    color: var(--ls-on-success);
    font-weight: var(--fw-700);
  }

  .success:hover:not(:disabled) {
    box-shadow: var(--glow-success-14-a50);
  }

  .success-line {
    color: var(--ls-success);
    border: 1px solid var(--ls-success-a40);
    font-weight: var(--fw-600);
  }

  .success-line:hover:not(:disabled) {
    border-color: var(--ls-success);
  }

  .outline-arcane:hover:not(:disabled) {
    border-color: var(--ls-arcane);
  }

  /* What a running pass offers (⏸ Pause, ▶ Resume): the bright arcane on a fainter hairline. */
  .quiet-arcane {
    color: var(--ls-arcane-bright);
    border: 1px solid var(--ls-arcane-a45);
  }

  .quiet-arcane:hover:not(:disabled) {
    border-color: var(--ls-arcane);
  }

  .arcane {
    color: var(--ls-arcane-bright);
    background: var(--ls-arcane-a14);
    border: 1px solid var(--ls-arcane);
    font-weight: var(--fw-600);
  }

  .arcane:hover:not(:disabled) {
    box-shadow: var(--glow-arcane-14-a40);
  }

  .on-media {
    background: var(--ls-bg-a78);
  }

  .pill.on-media {
    background: var(--ls-bg-a80);
    color: var(--ls-text);
  }

  .secondary.accent:hover:not(:disabled) {
    border-color: var(--ls-gold);
    color: var(--ls-gold-bright);
  }

  .secondary.accent.arcane-accent:hover:not(:disabled) {
    border-color: var(--ls-arcane);
    color: var(--ls-arcane-bright);
  }

  /* The ☆/★ pin in a list row: slate until it is set, the row's 12 px glyph. */
  .favorite {
    border: 1px solid var(--ls-border-strong);
    color: var(--ls-status-unidentified);
    font-size: var(--fs-12);
  }

  .favorite:hover:not(:disabled) {
    border-color: var(--ls-gold);
    color: var(--ls-gold-bright);
  }

  .active {
    border-color: var(--ls-gold-a45);
    color: var(--ls-gold);
    background: var(--ls-gold-a15);
  }

  .active:hover:not(:disabled),
  .active.pressed {
    border-color: var(--ls-gold);
    color: var(--ls-gold-bright);
  }

  /* An asset's own action that is on ("✓ staged"): the brighter text on a gold hairline, without
     the fill that says "this is filtering the view". On a thumbnail the backdrop stays. */
  .accent.active {
    background: transparent;
    border-color: var(--ls-gold-a50);
    color: var(--ls-gold-bright);
  }

  .on-media.active {
    background: var(--ls-bg-a78);
  }

  /* A pin that is set is gold and nothing else changes: the row keeps its hairline. */
  .favorite.active {
    background: transparent;
    border-color: var(--ls-border-strong);
    color: var(--ls-gold);
  }
</style>

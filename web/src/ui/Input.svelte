<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";

  /**
   * A single-line text field with its label. The label is visible unless `hideLabel` (then it is
   * still the accessible name). Sizes are the prototype's fields:
   * - `md` — a settings row's (5/10 px, 11 px type);
   * - `sm` — the search inside a popover (3/9 px, 10 px);
   * - `bar` — a field in a strip of actions, the bulk bar's tag name (3/9 px, 12 px, the stronger
   *   edge its neighbours have);
   * - `dense` — a short value beside its label, the staging tray's destination (4/8 px, 11 px).
   * - `head` — a field in a screen's head, beside its call to action (7/12 px, 12 px, the
   *   stronger edge, a 6 px corner): Collections' new-collection name; `aria-invalid` turns its
   *   edge red.
   * - `form` — a field in a dialog's form, the Connect wizard's destination (5/9 px, 11 px, the
   *   stronger edge, a 4 px corner).
   * - `dialog` — the field a dialog adds with, the tag editor's and Add to collection…'s (6/11 px,
   *   12 px, on the background's colour inside the stronger edge, a 6 px corner); `aria-invalid`
   *   turns its edge red (what was typed is refused, and the reason is under it).
   * - `row` — a field inside a setting's box, the MCP card's destination name (3/9 px, 11 px, the
   *   stronger edge, a gold edge while it has focus).
   * `sm`, `bar`, `dense`, `head` and `form` have a stated height: the prototype drew them as unstyled inputs, whose height
   * came from the browser's default font rather than from the type the app sets.
   * `fill` makes the field take its container's width (the container is the layout's to size).
   * `note` continues the label in the regular weight (CLOUD TAGGING's "MOST ASSETS PER RUN" · `0: no
   * cap`); `labelAttrs` reaches the label (the contract gate marks it).
   */
  let {
    label,
    hideLabel = false,
    value = $bindable(""),
    size = "md",
    mono = false,
    fill = false,
    recessed = false,
    note,
    labelAttrs = {},
    id,
    ...rest
  }: Omit<HTMLInputAttributes, "size"> & {
    label: string;
    hideLabel?: boolean;
    value?: string;
    /** `path` is a path typed where the app has no file dialog (Locate…): the `md` box at its font's own line height, the gold edge with focus. */
    /** `line` names a new thing at the end of a bar of small controls (Mapping's new library: 5/10 px, 11 px, the stronger edge, a 6 px corner, 180 px of text). */
    size?: "sm" | "md" | "bar" | "dense" | "head" | "form" | "row" | "dialog" | "path" | "line";
    mono?: boolean;
    fill?: boolean;
    /** On a card rather than a screen's head: the field is the recess colour (Traits' NEW TRAIT). */
    recessed?: boolean;
    /** After the label, in the regular weight. */
    note?: string;
    labelAttrs?: Record<`data-${string}`, string | undefined>;
  } = $props();

  const uid = $props.id();
  const inputId = $derived(id ?? `input-${uid}`);
</script>

<span class="field" class:fill>
  <label for={inputId} class:visually-hidden={hideLabel} {...labelAttrs}>{label}{#if note}{" "}<span class="note">{note}</span>{/if}</label>
  <input id={inputId} class="input {size}" class:mono class:recessed type="text" bind:value {...rest} />
</span>

<style>
  .field {
    display: inline-flex;
    flex-direction: column;
    gap: var(--space-4);
    min-width: 0;
  }

  .fill {
    display: flex;
    flex: 1;
  }

  .fill .input {
    width: 100%;
  }

  label {
    font-size: var(--fs-9);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
  }

  .note {
    font-weight: var(--fw-400);
  }

  .input {
    min-width: 0;
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-5);
    color: var(--ls-text);
    outline: none;
  }

  .md {
    padding: var(--space-5) var(--space-10);
    font-size: var(--fs-11);
  }

  .sm {
    height: var(--field-h-sm);
    padding: var(--space-3) var(--space-9);
    font-size: var(--fs-10);
  }

  .bar {
    height: var(--field-h-bar);
    padding: var(--space-3) var(--space-9);
    border-color: var(--ls-border-strong);
    border-radius: var(--r-4);
    font-size: var(--fs-12);
  }

  .dense {
    height: var(--field-h-dense);
    padding: var(--space-4) var(--space-8);
    border-color: var(--ls-border-strong);
    border-radius: var(--r-4);
    font-size: var(--fs-11);
  }

  .head {
    height: var(--field-h-head);
    padding: var(--space-7) var(--space-12);
    border-color: var(--ls-border-strong);
    border-radius: var(--r-6);
    font-size: var(--fs-12);
  }

  .form {
    height: var(--field-h-form);
    padding: var(--space-5) var(--space-9);
    border-color: var(--ls-border-strong);
    border-radius: var(--r-4);
    font-size: var(--fs-11);
  }

  .row {
    height: var(--field-h-sm);
    padding: var(--space-3) var(--space-9);
    border-color: var(--ls-border-strong);
    font-size: var(--fs-11);
  }

  .dialog {
    padding: var(--space-6) var(--space-11);
    background: var(--ls-bg);
    border-color: var(--ls-border-strong);
    border-radius: var(--r-6);
    font-size: var(--fs-12);
    /* The prototype styled this field's type but not its line: its height is the font's own. */
    line-height: normal;
  }

  .head[aria-invalid="true"],
  .form[aria-invalid="true"],
  .dialog[aria-invalid="true"] {
    border-color: var(--ls-danger);
  }

  .row:focus {
    border-color: var(--ls-gold);
  }

  .path {
    padding: var(--space-5) var(--space-10);
    font-size: var(--fs-11);
    line-height: normal;
  }

  .path:focus {
    border-color: var(--ls-gold);
  }

  .line {
    width: var(--mapping-new-w);
    padding: var(--space-5) var(--space-10);
    border-color: var(--ls-border-strong);
    border-radius: var(--r-6);
    font-size: var(--fs-11);
    line-height: normal;
  }

  .line[aria-invalid="true"] {
    border-color: var(--ls-danger);
  }

  .recessed {
    background: var(--ls-bg);
  }

  .mono {
    font-family: var(--ff-mono);
  }
</style>

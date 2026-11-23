<script lang="ts">
  import { tick } from "svelte";
  import { Dialog, Icon, Kbd, Spinner } from "../../ui";
  import { bestIndex, groupLabel, listFor, type PaletteCommand, type PaletteGroup } from "./palette";

  /**
   * The command palette (UI-SPEC §0.6), opened by Ctrl/Cmd-K. A modal (`Dialog`): its keymap
   * scope blocks every global key behind it, Escape or a click outside closes it, and focus goes
   * back where it was. One box, the combobox pattern: the field keeps focus, ↑ ↓ (and Page Up /
   * Page Down, Ctrl+Home / Ctrl+End) move through the results — `aria-activedescendant` names the active one —
   * Enter runs it. The cursor starts on the best match (`bestIndex`) and follows it as results
   * arrive, until the person moves it. A disabled command, listed only when typed for, says why
   * instead of running: struck through, its reason as its hint, and Enter on it puts the reason in
   * the status line in amber.
   *
   * Drawn as the prototype draws it (UI-SPEC §0.6): a 540 px panel hung 90 px under the top of the
   * window, the field with its `esc` cap, the groups as caps labels, a row per command (mark, label,
   * dim hint, key cap; the active one on the overlay fill with a gold left edge), and a status line
   * that says what the list is — or why the command did not run — beside the keys
   * (`↑ ↓ move · Enter runs · Esc closes`). Nothing found says so in the list itself.
   *
   * It owns the typed text and the cursor; what is listed is `commands` (the app's, from
   * `palette.ts`) and `assets` (the engine's name search for what was typed, which the app runs —
   * `onquery` says what to ask). Running a command closes the palette first, so a command that
   * opens a dialog of its own opens it over the app, not over this.
   */
  let {
    open = $bindable(false),
    commands,
    assets = [],
    searching = false,
    onquery,
  }: {
    open?: boolean;
    commands: readonly PaletteCommand[];
    /** The assets found for the typed text, as commands. */
    assets?: readonly PaletteCommand[];
    /** The asset search is on its way. */
    searching?: boolean;
    onquery?: (text: string) => void;
  } = $props();

  const uid = $props.id();
  let query = $state("");
  let active = $state(0);
  /** Why the active command cannot run, once Enter was pressed on it. */
  let refused = $state<string | null>(null);
  /** The person moved the cursor: arriving results no longer move it to the best match. */
  let moved = $state(false);

  const rows = $derived(listFor([...assets, ...commands], query));
  const groups = $derived.by(() => {
    const out: { group: PaletteGroup; rows: { command: PaletteCommand; index: number }[] }[] = [];
    rows.forEach((command, index) => {
      const last = out.at(-1);
      if (last?.group === command.group) last.rows.push({ command, index });
      else out.push({ group: command.group, rows: [{ command, index }] });
    });
    return out;
  });
  const optionId = (i: number) => `${uid}-o${i}`;
  /** The first key cap, the first disabled row and the first tag: what the contract gate measures. */
  const firstKey = $derived(rows.findIndex((c) => c.shortcut));
  const firstOff = $derived(rows.findIndex((c) => c.disabled));
  const firstTag = $derived(rows.findIndex((c) => c.group === "tags"));
  const firstHint = $derived(rows.findIndex((c) => !c.disabled && c.hint));
  const typedNow = $derived(query.trim());
  /** The status line: why the command did not run, or what the list is. */
  const status = $derived(
    refused ?? (typedNow === "" ? "Type to search assets, tags and commands" : rows.length === 0 && searching ? "Searching…" : `${rows.length} ${rows.length === 1 ? "result" : "results"} for »${typedNow}«`),
  );

  // A fresh palette every time it opens.
  $effect(() => {
    if (open) {
      query = "";
      active = 0;
      refused = null;
      moved = false;
    }
  });

  // The text changed: the cursor goes back to the best match, and the app asks for assets.
  function typed(text: string) {
    query = text;
    moved = false;
    refused = null;
    onquery?.(text.trim());
  }

  // The cursor on the best match while the person has not moved it; on a row that exists always.
  $effect(() => {
    if (!moved) active = bestIndex(rows, query);
    else if (active >= rows.length) active = Math.max(0, rows.length - 1);
  });

  $effect(() => {
    const id = optionId(active);
    void rows.length;
    // jsdom has no scrollIntoView.
    document.getElementById(id)?.scrollIntoView?.({ block: "nearest" });
  });

  function move(to: number) {
    if (rows.length === 0) return;
    active = (to + rows.length) % rows.length;
    moved = true;
    refused = null;
  }

  async function run(index: number) {
    const command = rows[index];
    if (!command) return;
    if (command.disabled) {
      active = index;
      moved = true;
      refused = command.disabled;
      return;
    }
    open = false;
    // The palette is gone (and focus back where it was) before the command acts.
    await tick();
    command.run();
  }

  function onkeydown(e: KeyboardEvent) {
    const page = 8;
    if (e.key === "ArrowDown") move(active + 1);
    else if (e.key === "ArrowUp") move(active - 1);
    else if (e.key === "PageDown") move(Math.min(active + page, rows.length - 1));
    else if (e.key === "PageUp") move(Math.max(active - page, 0));
    else if (e.key === "Home" && e.ctrlKey) move(0);
    else if (e.key === "End" && e.ctrlKey) move(rows.length - 1);
    else if (e.key === "Enter") void run(active);
    else return;
    e.preventDefault();
  }
</script>

<Dialog bind:open title="Command palette" bare size="palette" panelAttrs={{ "data-palette": "", "data-anchor": "palette" }} scrimAttrs={{ "data-anchor": "palette.scrim" }}>
  <div class="palette">
    <div class="field">
      <span class="glass"><Icon name="search" size="14" box="8" bleed /></span>
      <input
        data-autofocus
        data-anchor="palette.field"
        role="combobox"
        aria-expanded="true"
        aria-autocomplete="list"
        aria-controls="{uid}-list"
        aria-activedescendant={rows.length ? optionId(active) : undefined}
        aria-describedby="{uid}-said"
        aria-label="Search assets, tags and commands"
        placeholder="Search assets, tags and commands…"
        autocomplete="off"
        spellcheck="false"
        value={query}
        oninput={(e) => typed(e.currentTarget.value)}
        {onkeydown}
      />
      {#if searching}<Spinner label="Searching the library" size="12" />{/if}
      <Kbd cap dim data-anchor="palette.esc">esc</Kbd>
    </div>
    <div class="list" id="{uid}-list" role="listbox" aria-label="Results">
      {#if rows.length === 0 && typedNow !== "" && !searching}
        <p class="none" data-anchor="palette.none">Nothing matches <span class="typed">»{typedNow}«</span> — try an asset's name, a tag or a screen.</p>
      {/if}
      {#each groups as g, gi (g.group)}
        <div role="group" aria-labelledby="{uid}-g-{g.group}">
          <div class="head" role="presentation"><span id="{uid}-g-{g.group}" data-anchor={gi === 0 ? "palette.group" : undefined}>{groupLabel(g.group).toUpperCase()}</span></div>
          {#each g.rows as { command, index } (command.id)}
            {@const on = index === active}
            <!-- The field keeps focus (aria-activedescendant); a pointer picks an option directly. -->
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <div
              id={optionId(index)}
              class="row"
              class:active={on}
              class:disabled={!!command.disabled}
              role="option"
              tabindex="-1"
              aria-selected={on}
              aria-disabled={command.disabled ? "true" : undefined}
              title={command.disabled}
              data-command={command.id}
              data-anchor={on ? "palette.row.on" : index === 1 && active !== 1 ? "palette.row" : undefined}
              onmousemove={() => {
                if (active !== index) move(index);
              }}
              onclick={() => void run(index)}
            >
              <span class="mark">{#if command.icon}<Icon name={command.icon} size="12" />{/if}</span>
              <span class="label" data-anchor={index === firstOff ? "palette.row.off" : index === firstTag ? "palette.tag" : index === 1 ? "palette.row.label" : undefined}>{command.label}</span>
              <span class="hint" data-anchor={index === firstHint && command.group === "assets" ? "palette.row.hint" : undefined}>{command.disabled ?? command.hint ?? ""}</span>
              {#if command.shortcut}<Kbd cap data-anchor={index === firstKey ? "palette.key" : undefined}>{command.shortcut}</Kbd>{/if}
            </div>
          {/each}
        </div>
      {/each}
    </div>
    <div class="foot">
      <p class="said" class:refused id="{uid}-said" role="status"><span data-anchor={refused ? "palette.status.refused" : "palette.status"}>{status}</span></p>
      <span class="keys" data-anchor="palette.hint">↑ ↓ move · Enter runs · Esc closes</span>
    </div>
  </div>
</Dialog>

<style>
  .palette {
    display: flex;
    flex-direction: column;
    width: 100%;
  }

  .field {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    padding: var(--space-12) var(--space-16);
    border-bottom: 1px solid var(--ls-border);
  }

  .glass {
    display: flex;
    font-size: var(--fs-14);
    color: var(--ls-text-dim);
  }

  input {
    flex: 1;
    min-width: 0;
    padding: 0;
    font: inherit;
    font-size: var(--fs-14);
    line-height: var(--lh-body);
    color: var(--ls-text);
    background: none;
    border: none;
    outline: none;
  }

  input::placeholder {
    color: var(--ls-text-placeholder);
  }

  .list {
    box-sizing: content-box;
    max-height: var(--palette-list-h);
    padding: var(--space-4) 0 var(--space-8);
    overflow-y: auto;
  }

  .none {
    margin: 0;
    padding: var(--space-24) var(--space-16);
    font-size: var(--fs-12);
    color: var(--ls-text-dim);
    text-align: center;
  }

  .typed {
    color: var(--ls-text-muted);
  }

  .head {
    padding: var(--space-8) var(--space-16) var(--space-4);
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    letter-spacing: var(--track-1_2);
    color: var(--ls-text-dim);
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    padding: var(--space-6) var(--space-16) var(--space-6) var(--space-13);
    font-size: var(--fs-12);
    color: var(--ls-text);
    border-left: var(--bw-3) solid transparent;
    cursor: pointer;
  }

  .row:hover,
  .row.active {
    background: var(--ls-overlay);
  }

  .row.active {
    border-left-color: var(--ls-gold);
  }

  .row.disabled {
    color: var(--ls-text-dim);
    cursor: default;
  }

  .row.disabled .label {
    text-decoration: line-through;
  }

  .mark {
    display: inline-flex;
    flex-shrink: 0;
    justify-content: center;
    width: var(--space-16);
    color: var(--ls-text-muted);
  }

  .disabled .mark {
    color: var(--ls-text-dim);
  }

  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .hint {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .foot {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    padding: var(--space-8) var(--space-16);
    font-size: var(--fs-11);
    border-top: 1px solid var(--ls-border);
  }

  .said {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    color: var(--ls-text-dim);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .said.refused {
    color: var(--ls-warning);
  }

  .keys {
    color: var(--ls-text-dim);
    white-space: nowrap;
  }
</style>

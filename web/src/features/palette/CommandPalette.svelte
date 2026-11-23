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
   * instead of running.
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

<Dialog bind:open title="Command palette" bare size="md" panelAttrs={{ "data-palette": "" }}>
  <div class="palette">
    <div class="field">
      <Icon name="search" size="14" />
      <input
        data-autofocus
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
    </div>
    <div class="list" id="{uid}-list" role="listbox" aria-label="Results">
      {#each groups as g (g.group)}
        <div role="group" aria-labelledby="{uid}-g-{g.group}">
          <div class="head" id="{uid}-g-{g.group}" role="presentation">{groupLabel(g.group)}</div>
          {#each g.rows as { command, index } (command.id)}
            <!-- The field keeps focus (aria-activedescendant); a pointer picks an option directly. -->
            <!-- svelte-ignore a11y_click_events_have_key_events -->
            <div
              id={optionId(index)}
              class="row"
              class:active={index === active}
              class:disabled={!!command.disabled}
              role="option"
              tabindex="-1"
              aria-selected={index === active}
              aria-disabled={command.disabled ? "true" : undefined}
              title={command.disabled}
              data-command={command.id}
              onmousemove={() => {
                if (active !== index) move(index);
              }}
              onclick={() => void run(index)}
            >
              <span class="mark">{#if command.icon}<Icon name={command.icon} size="12" />{/if}</span>
              <span class="label">{command.label}</span>
              {#if command.disabled}
                <span class="hint">{command.disabled}</span>
              {:else if command.hint}
                <span class="hint">{command.hint}</span>
              {/if}
              {#if command.shortcut}<Kbd>{command.shortcut}</Kbd>{/if}
            </div>
          {/each}
        </div>
      {/each}
    </div>
    <p class="said" id="{uid}-said" role="status">
      {#if refused}{refused}{:else if rows.length === 0}{searching ? "Searching…" : "Nothing matches — try fewer letters."}{:else}↑ ↓ to move · Enter to run · Esc to close{/if}
    </p>
  </div>
</Dialog>

<style>
  .palette {
    display: flex;
    flex-direction: column;
    width: 100%;
    max-height: 70vh;
  }

  .field {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-12) var(--space-14);
    color: var(--ls-text-dim);
    border-bottom: 1px solid var(--ls-border);
  }

  input {
    flex: 1;
    min-width: 0;
    padding: 0;
    font: inherit;
    font-size: var(--fs-14);
    color: var(--ls-text);
    background: none;
    border: none;
    outline: none;
  }

  input::placeholder {
    color: var(--ls-text-placeholder);
  }

  .list {
    flex: 1;
    min-height: 0;
    padding: var(--space-4) var(--space-6);
    overflow-y: auto;
  }

  .head {
    padding: var(--space-8) var(--space-8) var(--space-4);
    font-size: var(--fs-10);
    font-weight: var(--fw-700);
    letter-spacing: var(--track-1);
    color: var(--ls-text-dim);
    text-transform: uppercase;
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-8);
    padding: var(--space-6) var(--space-8);
    font-size: var(--fs-13);
    color: var(--ls-text);
    border-left: var(--bw-2) solid transparent;
    border-radius: var(--r-6);
    cursor: pointer;
  }

  .row.active {
    background: var(--ls-overlay);
    border-left-color: var(--ls-gold);
  }

  .row.disabled {
    color: var(--ls-text-dim);
    cursor: default;
  }

  .mark {
    display: inline-flex;
    justify-content: center;
    width: var(--space-14);
    color: var(--ls-text-muted);
  }

  .label {
    flex: none;
    max-width: 60%;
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

  .said {
    margin: 0;
    padding: var(--space-8) var(--space-14);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    border-top: 1px solid var(--ls-border);
  }
</style>

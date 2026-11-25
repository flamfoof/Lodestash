<script lang="ts">
  import { Dialog, Switch, Wordmark } from "../../ui";
  import type { SourceLine } from "./onboarding";

  /**
   * The first-run panel (UI-SPEC §1), as the prototype draws it: a 640 px gold-framed panel with
   * clipped corners over the dimmed Library, the brand, then one of two steps.
   *
   * **Step 1 — "Point it at your hoard."** A row per source (the Unity cache found on disk, a
   * library there is, a folder chosen here and not scanned yet — that one with ✕), the actions
   * (**Open library →**, **⌕ Scan …**, **+ Add another folder…**, the cache caption), then what
   * the app adds to the prototype: where to type a folder when the app has no folder dialog, the
   * appraisal switch with what runs locally and that the cloud is off, **+ Connect a Unity
   * project…**, and **Skip setup** (the prototype's "Don't show this next time": dismissing it is
   * for good, so there is nothing left to tick).
   *
   * **Step 2 — the scan.** A gold bar over the sources finished (not files: a scan reports none
   * mid-crawl), a mono line per source, and once all ended the summary and its callout, with
   * **Open library →** and **Watch progress**.
   *
   * It holds nothing but the typed path; every choice is an intent for the caller.
   * `anchored` marks the parts the contract measures.
   */
  let {
    open,
    step = 1,
    rows,
    caption,
    scanLabel,
    canScan,
    typing = false,
    appraise,
    connect = true,
    scan = null,
    busy = false,
    anchored = false,
    onopen,
    onscan,
    onadd,
    onaddpath,
    onremove,
    onconnect,
    onskip,
    onappraise,
    onwatch,
  }: {
    open: boolean;
    step?: 1 | 2;
    rows: readonly SourceLine[];
    caption: string;
    scanLabel: string;
    canScan: boolean;
    /** The folder dialog is not available here: a field takes the folder's path instead. */
    typing?: boolean;
    /** The appraisal switch and its two lines; null draws none. */
    appraise: { on: boolean; models: string; cloud: string } | null;
    /** Whether **+ Connect a Unity project…** is offered. */
    connect?: boolean;
    /** Step 2: the title, how far (0–1), the log, and the summary once every scan ended. */
    scan?: { title: string; progress: number; lines: readonly string[]; summary: { line: string; callout: string; appraising: boolean } | null } | null;
    busy?: boolean;
    anchored?: boolean;
    onopen?: () => void;
    onscan?: () => void;
    onadd?: () => void;
    onaddpath?: (path: string) => void;
    onremove?: (path: string) => void;
    onconnect?: () => void;
    onskip?: () => void;
    onappraise?: (on: boolean) => void;
    onwatch?: () => void;
  } = $props();

  let draft = $state("");
  const a = (name: string) => (anchored ? name : undefined);
  const firstFolder = $derived(rows.findIndex((r) => r.tag === "folder"));
  const firstPending = $derived(rows.findIndex((r) => r.pending));

  /** The path field takes the focus as it opens (the person asked to add a folder: this is where). */
  function focusOnce(node: HTMLInputElement) {
    node.focus();
  }
  const dot = (row: SourceLine) => (row.tag === "auto-detected" ? "gold" : "violet");

  function addTyped() {
    const path = draft.trim();
    if (!path) return;
    onaddpath?.(path);
    draft = "";
  }
</script>

<Dialog
  {open}
  title={step === 1 ? "Point it at your hoard." : (scan?.title ?? "Scanning your libraries…")}
  size="frame"
  onclose={() => onskip?.()}
  scrimAttrs={{ "data-anchor": a("onboarding.scrim") }}
  panelAttrs={{ "data-anchor": a("onboarding"), "data-onboarding": String(step) }}
>
  {#snippet head({ titleId })}
    <div class="brand"><Wordmark size="lg" stoneAttrs={{ "data-anchor": a("onboarding.mark") }} textAttrs={{ "data-anchor": a("onboarding.wordmark") }} /></div>
    <h2 id={titleId} class="title" data-anchor={a("onboarding.title")}>{step === 1 ? "Point it at your hoard." : (scan?.title ?? "Scanning your libraries…")}</h2>
  {/snippet}

  {#if step === 1}
    <p class="lead" data-anchor={a("onboarding.lead")}>Lodestash indexes everything you own — packs, folders, loose files — so you can find the one asset you need. Nothing leaves this machine.</p>
    {#if rows.length > 0}
      <ul class="rows" aria-label="Sources">
        {#each rows as row, i (row.key)}
          {@const chosen = i === firstPending}
          <li class="row" data-anchor={chosen ? a("onboarding.source.pending") : i === 0 ? a("onboarding.source") : undefined} data-source={row.key}>
            <span class="dot {dot(row)}" aria-hidden="true"></span>
            <span class="what">
              <span class="name" data-anchor={i === 0 ? a("onboarding.source.name") : undefined}>{row.name}</span>
              <span class="path" data-anchor={i === 0 ? a("onboarding.source.path") : undefined}>{row.path}</span>
            </span>
            <span class="count" data-anchor={chosen ? a("onboarding.source.pending.count") : i === 0 ? a("onboarding.source.count") : undefined}>{row.count}</span>
            <span class="tag {row.tag === 'auto-detected' ? 'arcane' : 'slate'}" data-anchor={i === firstFolder ? a("onboarding.source.tag") : undefined}>{row.tag}</span>
            {#if row.pending}
              <button type="button" class="remove" title="Do not add this folder" aria-label="Do not add {row.path}" onclick={() => onremove?.(row.path)} data-anchor={chosen ? a("onboarding.source.remove") : undefined}>✕</button>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="none hint">No folder yet — add the one your assets are in. Nothing is copied or moved: Lodestash reads them where they are.</p>
    {/if}
    {#if typing}
      <div class="typed">
        <div class="hint" data-anchor={a("onboarding.typed.note")}>The folder dialog is not available here — type the folder's path.</div>
        <div class="line">
          <input
            class="field"
            type="text"
            aria-label="The folder's path"
            placeholder="an absolute path to a folder…"
            bind:value={draft}
            onkeydown={(e) => e.key === "Enter" && addTyped()}
            use:focusOnce
            data-autofocus=""
            data-onboarding-path=""
            data-anchor={a("onboarding.typed.field")}
          />
          <button type="button" class="btn neutral" disabled={draft.trim() === ""} onclick={addTyped} data-anchor={a("onboarding.typed.add")}>Add folder</button>
        </div>
      </div>
    {/if}
    <div class="actions">
      <button type="button" class="btn primary" disabled={busy} onclick={() => onopen?.()} data-anchor={a("onboarding.open")}>Open library →</button>
      <button type="button" class="btn arcane" disabled={busy || !canScan} onclick={() => onscan?.()} data-anchor={a("onboarding.scan")}>{scanLabel}</button>
      <button type="button" class="btn neutral" disabled={busy} onclick={() => onadd?.()} data-anchor={a("onboarding.add")}>+ Add another folder…</button>
      <span class="caption" data-anchor={a("onboarding.caption")}>{caption}</span>
    </div>
    {#if appraise || connect}
      <div class="extras" data-anchor={a("onboarding.extras")}>
        {#if appraise}
          <div class="appraise">
            <span id="onboarding-appraise" class="label" data-anchor={a("onboarding.appraise")}>Appraise new assets on this machine</span>
            <Switch checked={appraise.on} labelledby="onboarding-appraise" disabled={busy} onchange={(on) => onappraise?.(on)} data-anchor={a("onboarding.appraise.switch")} />
          </div>
          <div class="hint" data-anchor={a("onboarding.appraise.models")}>{appraise.models}</div>
          <div class="hint" data-anchor={a("onboarding.appraise.cloud")}>{appraise.cloud}</div>
        {/if}
        {#if connect}
          <div class="connect">
            <button type="button" class="btn neutral" disabled={busy} onclick={() => onconnect?.()} data-anchor={a("onboarding.connect")}>+ Connect a Unity project…</button>
            <div class="hint" data-anchor={a("onboarding.connect.note")}>Optional — where imports land. You can connect one later from the project chip.</div>
          </div>
        {/if}
      </div>
    {/if}
    <button type="button" class="skip" disabled={busy} onclick={() => onskip?.()} data-anchor={a("onboarding.skip")}>Skip setup — add folders later in Settings</button>
  {:else if scan}
    {@const firstDone = scan.lines.findIndex((l) => l.startsWith("✓"))}
    {@const firstRunning = scan.lines.findIndex((l) => l.startsWith("⟡"))}
    <p class="lead step2" data-anchor={a("onboarding.lead")}>Only new and changed files are scanned — the existing index is untouched. Non-content junk (scripts, DLLs, editor tools) is hidden automatically.</p>
    <div class="bar" role="progressbar" aria-label="Sources scanned" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(scan.progress * 100)} data-anchor={a("onboarding.bar")}>
      <div class="fill" style:width="{Math.round(scan.progress * 100)}%" data-anchor={a("onboarding.bar.fill")}></div>
    </div>
    <div class="log" aria-live="polite" data-onboarding-log="" data-anchor={a("onboarding.log")}>
      {#each scan.lines as line, i (i)}<div><span data-anchor={i === firstDone ? a("onboarding.log.done") : i === firstRunning ? a("onboarding.log.running") : undefined}>{line}</span></div>{/each}
      {#if scan.summary}<div><span data-anchor={a("onboarding.log.summary")}>{scan.summary.line}</span></div>{/if}
    </div>
    {#if scan.summary}
      <div class="callout" class:appraising={scan.summary.appraising} role="status" data-anchor={a("onboarding.callout")}>
        <span class="gem" aria-hidden="true" data-anchor={a("onboarding.callout.gem")}><span>?</span></span>
        <span class="msg" data-anchor={a("onboarding.callout.text")}>{scan.summary.callout}</span>
      </div>
      <div class="actions">
        <button type="button" class="btn primary" data-autofocus="" onclick={() => onopen?.()} data-anchor={a("onboarding.open")}>Open library →</button>
        <button type="button" class="btn arcane" onclick={() => onwatch?.()} data-anchor={a("onboarding.watch")}>Watch progress</button>
      </div>
    {/if}
  {/if}
</Dialog>

<style>
  .brand {
    margin-bottom: var(--space-6);
  }

  .title {
    margin: var(--space-14) 0 var(--space-4);
    font-size: var(--fs-15);
    font-weight: var(--fw-600);
    color: var(--ls-text);
  }

  .lead {
    margin: 0 0 var(--space-18);
    font-size: var(--fs-13);
    color: var(--ls-text-muted);
  }

  .lead.step2 {
    margin-bottom: var(--space-16);
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: var(--space-8);
    margin: 0 0 var(--space-16);
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    align-items: center;
    gap: var(--space-12);
    padding: var(--space-10) var(--space-14);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-6);
    animation: rise var(--dur-200) ease;
  }

  .dot {
    flex-shrink: 0;
    width: var(--space-10);
    height: var(--space-10);
    border-radius: var(--r-2);
    transform: rotate(45deg);
  }

  .dot.gold {
    background: var(--ls-gold);
  }

  .dot.violet {
    background: var(--ls-violet);
  }

  .what {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .name {
    font-size: var(--fs-13);
    font-weight: var(--fw-600);
  }

  .path {
    overflow: hidden;
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .count {
    font-family: var(--ff-mono);
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
    white-space: nowrap;
  }

  .tag {
    padding: 1px var(--space-8);
    font-size: var(--fs-11);
    border: 1px solid currentColor;
    border-radius: var(--r-pill);
    white-space: nowrap;
  }

  .tag.arcane {
    color: var(--ls-arcane);
  }

  .tag.slate {
    color: var(--ls-status-unidentified);
  }

  .remove {
    padding: 0 var(--space-4);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .remove:hover {
    color: var(--ls-text);
  }

  .none {
    margin: 0 0 var(--space-16);
  }

  /* A line of explanation in the panel: the path field's, the appraisal switch's, Connect's. */
  .hint {
    font-size: var(--fs-11);
    color: var(--ls-status-unidentified);
  }

  .typed {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin-bottom: var(--space-16);
    animation: rise var(--dur-200) ease;
  }

  .line,
  .appraise,
  .connect {
    display: flex;
    align-items: center;
    gap: var(--space-10);
  }

  .connect {
    flex-wrap: wrap;
  }

  /* The typed path: mono on the surface fill, the gold edge while it has the focus. */
  .field {
    flex: 1;
    min-width: 0;
    padding: var(--space-7) var(--space-11);
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    line-height: normal;
    color: var(--ls-text);
    background: var(--ls-surface);
    border: 1px solid var(--ls-border-strong);
    border-radius: var(--r-6);
  }

  .field:focus-visible {
    border-color: var(--ls-gold);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-10);
  }

  .btn {
    padding: var(--space-8) var(--space-14);
    font-size: var(--fs-13);
    border: 1px solid transparent;
    border-radius: var(--r-6);
    transition:
      box-shadow var(--dur-150) ease,
      border-color var(--dur-150) ease,
      color var(--dur-150) ease;
  }

  .btn:disabled {
    opacity: var(--op-35);
  }

  .primary {
    padding: var(--space-9) var(--space-18);
    font-weight: var(--fw-600);
    color: var(--ls-on-gold);
    background: var(--grad-gold);
    border: 0;
    box-shadow: var(--glow-gold-12-a35);
  }

  .primary:hover:not(:disabled) {
    box-shadow: var(--glow-gold-18-a60);
  }

  .arcane {
    font-weight: var(--fw-600);
    color: var(--ls-arcane-bright);
    border-color: var(--ls-arcane-a45);
  }

  .arcane:hover:not(:disabled) {
    border-color: var(--ls-arcane);
    box-shadow: var(--glow-arcane-10-a25);
  }

  .neutral {
    color: var(--ls-text-muted);
    border-color: var(--ls-border-strong);
  }

  .neutral:hover:not(:disabled) {
    color: var(--ls-text);
    border-color: var(--ls-text-dim);
  }

  .caption {
    margin-left: auto;
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .extras {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin-top: var(--space-18);
    padding-top: var(--space-14);
    border-top: 1px solid var(--ls-border);
  }

  .label {
    flex: 1;
    font-size: var(--fs-12);
    font-weight: var(--fw-600);
  }

  .connect {
    margin-top: var(--space-8);
  }

  .skip {
    display: inline-flex;
    margin-top: var(--space-18);
    font-size: var(--fs-12);
    color: var(--ls-text-muted);
  }

  .skip:hover:not(:disabled) {
    color: var(--ls-text);
  }

  .bar {
    /* 8 px of bar inside its hairline. */
    height: var(--space-10);
    margin-bottom: var(--space-14);
    overflow: hidden;
    background: var(--ls-overlay);
    border: 1px solid var(--ls-border);
    border-radius: var(--r-pill);
  }

  .fill {
    height: 100%;
    background: var(--grad-gold-bar);
    box-shadow: var(--glow-gold-8-a60);
    transition: width var(--dur-150) linear;
  }

  .log {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-height: calc(var(--space-22) * 3);
    margin-bottom: var(--space-16);
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-text-dim);
  }

  .callout {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    margin-bottom: var(--space-16);
    padding: var(--space-10) var(--space-14);
    font-size: var(--fs-12);
    background: var(--ls-warning-a8);
    border: 1px solid var(--ls-warning-a35);
    border-radius: var(--r-6);
  }

  .callout.appraising {
    background: var(--ls-arcane-a14);
    border-color: var(--ls-arcane-a45);
  }

  .gem {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    justify-content: center;
    box-sizing: content-box;
    width: var(--space-16);
    height: var(--space-16);
    border: var(--bw-1_5) solid var(--ls-status-unidentified);
    border-radius: var(--r-4);
    transform: rotate(45deg);
  }

  .gem span {
    font-size: var(--fs-10);
    font-weight: var(--fw-600);
    color: var(--ls-status-unidentified);
    transform: rotate(-45deg);
  }

  .msg {
    flex: 1;
  }

  @keyframes rise {
    from {
      transform: translateY(var(--space-6));
      opacity: 0;
    }
  }
</style>

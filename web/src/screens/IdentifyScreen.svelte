<script lang="ts">
  import type { ComponentProps } from "svelte";
  import type { IdentifyProgress, LibraryBacklog } from "../api/generated";
  import { backlogLines, identifyAllLabel, passProgress, progressLabel, runLine } from "../features/identify/identify";
  import { failedSummary } from "../features/identify/failures";
  import { Button, EmptyState, MeterRow, ProgressBar, ScreenHead, SectionHeading, Text } from "../ui";
  import LibraryScreen from "./LibraryScreen.svelte";

  /**
   * Identify — the appraisal workspace (UI-SPEC §3; ADR-0008: appraisal is a background job, so
   * this is a dashboard to walk away from, not a screen to sit on).
   *
   * - **The head**: what the backlog is, how many assets are still Unidentified, and **✦ Identify
   *   all**. While a pass runs it also carries the pass's bar and a row that says it is running in
   *   the background, with what can be done to it.
   * - **Where the backlog is**: one line per library that still holds some, each with its own
   *   **✦ Appraise** — a library is the unit people think in.
   * - **The session set**: the cards still Unidentified plus those identified since the screen
   *   opened, so a result does not vanish as it flips. They are the Library's cards — selection,
   *   the inspector (its ✦ Identify now), Quick Look, the keys — without the stage button:
   *   identification comes first.
   *
   * - **What appraisal gave up on**: when a stage has failed for some assets, a line says how
   *   many and in which stages, with **Retry failed**; each asset's own reasons are in its
   *   inspector.
   *
   * A control the engine cannot carry out yet is drawn disabled with its reason (`pause`,
   * `resume`, `stop`: each is `{ blocked }` while it cannot run). Nothing here decides that: the
   * owner derives it from what the engine offers.
   */
  let {
    progress,
    starting = false,
    paused = false,
    pause = {},
    resume = {},
    stop = {},
    onidentifyall,
    onappraise,
    onpause,
    onresume,
    onstop,
    onretryfailed,
    retrying = false,
    onbrowse,
    ...library
  }: Omit<ComponentProps<typeof LibraryScreen>, "head" | "nothing" | "screen" | "label" | "view" | "stageable"> & {
    /** `identify_progress`; undefined while it has not answered. */
    progress: IdentifyProgress | undefined;
    /** A pass was asked for and has not been acknowledged yet: the buttons wait. */
    starting?: boolean;
    /** The pass is paused (when the engine can say so). */
    paused?: boolean;
    pause?: { blocked?: string };
    resume?: { blocked?: string };
    stop?: { blocked?: string };
    onidentifyall?: () => void;
    onappraise?: (library: LibraryBacklog) => void;
    onpause?: () => void;
    onresume?: () => void;
    onstop?: () => void;
    /** Retry every failed stage (`retry_failed_stages`). */
    onretryfailed?: () => void;
    /** That retry has been asked for and not yet answered. */
    retrying?: boolean;
    /** The empty state's "Go to Library →". */
    onbrowse?: () => void;
  } = $props();

  const remaining = $derived(progress?.remaining ?? 0);
  const active = $derived(progress?.active ?? false);
  const bar = $derived(progress ? passProgress(progress) : null);
  const lines = $derived(backlogLines(progress?.libraries ?? []));
  /** Assets a stage failed on and will not try again by itself (ADR-0028); 0 where the engine does not say. */
  const failed = $derived(progress?.failed_assets ?? 0);
</script>

{#snippet head()}
  <ScreenHead
    title="Appraise the Backlog"
    subtitle="Fresh loot is Unidentified — no tags, no embeddings, invisible to AI search. Appraisal runs once per asset, locally."
    tone="arcane"
    stacked
    figure={{ value: remaining, unit: "unidentified", tone: "slate" }}
    data-anchor="screen.head"
    titleAttrs={{ "data-anchor": "screen.title" }}
    subtitleAttrs={{ "data-anchor": "screen.subtitle" }}
    figureAttrs={{ "data-anchor": "identify.count" }}
    unitAttrs={{ "data-anchor": "identify.count.unit" }}
  >
    {#snippet end()}
      {#if remaining > 0 || active}
        <Button variant="arcane" size="hero" disabled={active || starting || paused} onclick={() => onidentifyall?.()} data-anchor="identify.all">{identifyAllLabel(remaining, active || starting, paused)}</Button>
      {/if}
    {/snippet}
    {#snippet below()}
      <!-- The last pass's bar stays once it has ended (the engine keeps its counts until the next one). -->
      {#if progress && (active || paused || bar)}
        <div class="pass" data-identify-pass>
          {#if bar}
            <div class="bar"><ProgressBar value={bar.done} max={bar.total} label="Appraisal pass" valueText={progressLabel(progress)} tone="arcane" hideLabel /></div>
          {/if}
          <span class="progress" aria-live="polite" data-identify-progress data-anchor="identify.progress">{progressLabel(progress)}</span>
        </div>
      {/if}
      {#if progress && (active || paused)}
        <!-- The run's row (designs 2 §15): what the pass means, and what can be done to it. -->
        <div class="running" role="status" data-anchor="identify.run">
          <span class="run-line" data-anchor="identify.run.line">{runLine(paused)}</span>
          {#if paused}
            <Button size="line" variant="quiet-arcane" disabled={resume.blocked !== undefined} title={resume.blocked} onclick={() => onresume?.()} data-anchor="identify.run.resume">▶ Resume</Button>
          {:else}
            <Button size="line" variant="quiet-arcane" disabled={pause.blocked !== undefined} title={pause.blocked} onclick={() => onpause?.()}>⏸ Pause</Button>
          {/if}
          <Button size="line" disabled={stop.blocked !== undefined} title={stop.blocked} onclick={() => onstop?.()} data-anchor="identify.run.stop">Stop</Button>
        </div>
        {#if pause.blocked || stop.blocked}
          <!-- A disabled button's tooltip cannot be reached from the keyboard: the reasons are written out. -->
          <div class="reasons">
            {#if !paused && pause.blocked}<Text variant="note">{pause.blocked}</Text>{/if}
            {#if stop.blocked}<Text variant="note">{stop.blocked}</Text>{/if}
          </div>
        {/if}
      {/if}
      {#if failed > 0}
        <!-- What appraisal gave up on (ADR-0028): a band in the head, with Retry failed. -->
        <div class="failed" role="status" data-identify-failed data-anchor="identify.failed">
          <span class="mark" aria-hidden="true">!</span>
          <span class="failed-line" data-anchor="identify.failed.line">{failedSummary(failed, progress?.stage_failures ?? [])}{retrying ? " — retrying…" : ""}</span>
          {#if onretryfailed && !retrying}<button type="button" class="retry" onclick={onretryfailed} data-identify-retry data-anchor="identify.failed.retry">Retry failed</button>{/if}
        </div>
      {/if}
    {/snippet}
  </ScreenHead>
  {#if lines.length > 0}
    <section class="where" aria-label="Where the backlog is" data-identify-where data-anchor="identify.where">
      <SectionHeading text="WHERE THE BACKLOG IS" textAttrs={{ "data-anchor": "identify.where.heading" }} />
      <ul class="lines">
        {#each lines as line, i (line.id)}
          {@const first = (name: string) => (i === 0 ? name : undefined)}
          <MeterRow
            label={line.name}
            share={line.share}
            figure={String(line.remaining)}
            data-library={line.id}
            data-anchor={first("identify.where.line")}
            labelAttrs={{ "data-anchor": first("identify.where.name") }}
            trackAttrs={{ "data-anchor": first("identify.where.bar") }}
            figureAttrs={{ "data-anchor": first("identify.where.count") }}
          >
            {#snippet action()}
              <Button size="xs" variant="outline-arcane" disabled={active || starting} aria-label="Appraise {line.name}" onclick={() => onappraise?.(line)} data-anchor={first("identify.where.appraise")}>✦ Appraise</Button>
            {/snippet}
          </MeterRow>
        {/each}
      </ul>
    </section>
  {/if}
{/snippet}

{#snippet nothing()}
  <EmptyState variant="hero" tone="success" icon="status-identified" title="Backlog clear" line="Every asset is appraised and searchable.">
    {#snippet action()}
      <Button variant="primary" size="xl" onclick={() => onbrowse?.()}>Go to Library →</Button>
    {/snippet}
  </EmptyState>
{/snippet}

<LibraryScreen {...library} view={{ sort: "default", size: "cozy", layout: "grid", favoritesOnly: false }} {head} {nothing} stageable={false} screen="identify" label="Identify" />

<style>
  /* Layout only. */
  .pass {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    margin-top: var(--space-12);
  }

  .bar {
    flex: 1;
    min-width: 0;
  }

  .progress {
    font-family: var(--ff-mono);
    font-size: var(--fs-11);
    color: var(--ls-arcane);
    white-space: nowrap;
  }

  .running {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    margin-top: var(--space-10);
    font-size: var(--fs-12);
  }

  .run-line {
    flex: 1;
    min-width: 0;
    color: var(--ls-text-muted);
  }

  /* The band a failed stage leaves (the Library's nudge, in amber, inside the head). */
  .failed {
    display: flex;
    align-items: center;
    gap: var(--space-10);
    margin-top: var(--space-12);
    padding: var(--space-7) var(--space-12);
    background: var(--ls-warning-a7);
    border: 1px solid var(--ls-warning-a30);
    border-radius: var(--r-6);
    font-size: var(--fs-12);
  }

  .mark,
  .retry {
    color: var(--ls-warning);
    font-weight: var(--fw-600);
  }

  .failed-line {
    flex: 1;
    min-width: 0;
    color: var(--ls-text);
  }

  .retry {
    white-space: nowrap;
  }

  .retry:hover {
    color: var(--ls-gold-bright);
  }

  .reasons {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-4);
  }

  .where {
    flex-shrink: 0;
    padding: var(--space-12) var(--space-20);
    border-bottom: 1px solid var(--ls-border);
  }

  .lines {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    margin: 0;
    padding: 0;
    list-style: none;
  }
</style>

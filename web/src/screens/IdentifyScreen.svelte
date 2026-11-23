<script lang="ts">
  import type { ComponentProps } from "svelte";
  import type { IdentifyProgress, LibraryBacklog } from "../api/generated";
  import { backlogLines, identifyAllLabel, passProgress, progressLabel } from "../features/identify/identify";
  import { failedSummary } from "../features/identify/failures";
  import { Banner, Button, EmptyState, MeterRow, ProgressBar, ScreenHead, SectionHeading, Text } from "../ui";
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
        <Button variant="arcane" size="hero" disabled={active || starting} onclick={() => onidentifyall?.()} data-anchor="identify.all">{identifyAllLabel(remaining, active || starting)}</Button>
      {/if}
    {/snippet}
    {#snippet below()}
      {#if progress && (active || paused)}
        <div class="pass" data-identify-pass>
          {#if bar}
            <div class="bar"><ProgressBar value={bar.done} max={bar.total} label="Appraisal pass" valueText={progressLabel(progress)} tone="arcane" hideLabel /></div>
          {/if}
          <Text variant="count" aria-live="polite" data-identify-progress>{progressLabel(progress)}</Text>
        </div>
        <div class="running" role="status">
          <Text variant="label">
            {paused ? "Paused — nothing is lost; Resume continues where it stopped." : "Running in the background — you can browse, stage and import while it works."}
          </Text>
          {#if paused}
            <Button size="xs" variant="outline-arcane" disabled={resume.blocked !== undefined} title={resume.blocked} onclick={() => onresume?.()}>▶ Resume</Button>
          {:else}
            <Button size="xs" variant="outline-arcane" disabled={pause.blocked !== undefined} title={pause.blocked} onclick={() => onpause?.()}>⏸ Pause</Button>
          {/if}
          <Button size="xs" disabled={stop.blocked !== undefined} title={stop.blocked} onclick={() => onstop?.()}>Stop</Button>
        </div>
        {#if pause.blocked || stop.blocked}
          <!-- A disabled button's tooltip cannot be reached from the keyboard: the reasons are written out. -->
          <div class="reasons">
            {#if !paused && pause.blocked}<Text variant="note">{pause.blocked}</Text>{/if}
            {#if stop.blocked}<Text variant="note">{stop.blocked}</Text>{/if}
          </div>
        {/if}
      {/if}
    {/snippet}
  </ScreenHead>
  {#if failed > 0}
    <Banner tone="warning" mark="!" figure={failed} action={onretryfailed && !retrying ? { label: "Retry failed", onclick: onretryfailed } : undefined} actionAttrs={{ "data-identify-retry": "" }} data-identify-failed>
      {failedSummary(failed, progress?.stage_failures ?? [])}{retrying ? " Retrying…" : ""}
    </Banner>
  {/if}
  {#if lines.length > 0}
    <section class="where" aria-label="Where the backlog is" data-identify-where>
      <SectionHeading text="WHERE THE BACKLOG IS" />
      <ul class="lines">
        {#each lines as line (line.id)}
          <MeterRow label={line.name} share={line.share} figure={String(line.remaining)} data-library={line.id}>
            {#snippet action()}
              <Button size="xs" variant="outline-arcane" disabled={active || starting} aria-label="Appraise {line.name}" onclick={() => onappraise?.(line)}>✦ Appraise</Button>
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

  .running {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-8);
    margin-top: var(--space-8);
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

// First-run onboarding (UI-SPEC §1): what the panel says, from what the engine answers. No state
// here — `app/OnboardingFlow.svelte` holds the flow, `Onboarding.svelte` draws it.

import type { CacheCandidate, JobRow, LibraryCounts, ModelsStatus, Settings, SourceRow } from "../../api/generated";

/**
 * Whether the panel opens: the engine says it is not skipped (`skip_onboarding` false — an answer
 * that does not say is not "false") and the catalog has no library. Decided once, when both are
 * read: a library added later in the session does not close it, and one added in an earlier
 * session means it never opens again (UI-SPEC §1 "When it shows").
 */
export function offered(settings: Pick<Settings, "skip_onboarding"> | null | undefined, counts: Pick<LibraryCounts, "libraries"> | null | undefined): boolean | null {
  if (!settings || !counts) return null;
  return settings.skip_onboarding === false && counts.libraries.length === 0;
}

/** One row of step 1: a library, the Unity cache found on disk, or a folder chosen and not scanned. */
export interface SourceLine {
  key: string;
  name: string;
  path: string;
  /** "3 packs", "12 assets", "not scanned yet". */
  count: string;
  tag: "auto-detected" | "folder" | "library";
  /** A folder chosen in this panel and not scanned yet: the row offers ✕. */
  pending: boolean;
}

/** The last folder of a path: what a new library is called (the engine names it the same way). */
export function folderName(path: string): string {
  const parts = path.split(/[\\/]+/).filter(Boolean);
  return parts.at(-1) ?? path;
}

const plural = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;

/**
 * Step 1's rows, the Unity cache first (UI-SPEC §1: "listed first when present"): the cache roots
 * detected and not yet a library, the libraries there are, then the folders chosen here.
 */
export function sourceLines(sources: readonly SourceRow[], candidates: readonly CacheCandidate[], pending: readonly string[]): SourceLine[] {
  const cache = candidates.map((c) => ({ key: `cache:${c.path}`, name: "Unity Asset Store cache", path: c.path, count: plural(c.packs, "pack"), tag: "auto-detected" as const, pending: false }));
  const libraries = sources.map((s) => ({
    key: `source:${s.id}`,
    name: s.name,
    path: s.root_path,
    count: plural(s.asset_count, "asset"),
    tag: s.kind === "folder" ? ("folder" as const) : ("library" as const),
    pending: false,
  }));
  const chosen = pending.map((p) => ({ key: `pending:${p}`, name: folderName(p), path: p, count: "not scanned yet", tag: "folder" as const, pending: true }));
  return [...cache, ...libraries, ...chosen];
}

/** What ⌕ Scan reads: the folders chosen and the cache found — nothing to do is said so. */
export function scanLabel(pending: number, cache: number): string {
  const n = pending + cache;
  if (n === 0) return "⌕ Scan";
  return `⌕ Scan ${plural(n, "new source")}`;
}

/** The caption at the end of the actions: whether a Unity cache was found on this machine. */
export function cacheCaption(candidates: readonly CacheCandidate[] | null): string {
  if (candidates === null) return "Looking for the Unity cache…";
  return candidates.length > 0 ? "Unity cache auto-detected" : "No Unity cache found";
}

/** A folder chosen twice, or one already a library, is not added again (compared as the engine compares). */
export function alreadyListed(path: string, sources: readonly SourceRow[], pending: readonly string[]): boolean {
  const key = (p: string) => p.replace(/[\\/]+$/, "").replace(/\\/g, "/").toLowerCase();
  return [...sources.map((s) => s.root_path), ...pending].some((p) => key(p) === key(path));
}

/** The appraisal lines under the actions: what runs here, what the local models are, and the cloud. */
export function appraisalLines(settings: Pick<Settings, "auto_identify" | "api_tagging_enabled"> | null, models: ModelsStatus | null): { models: string; cloud: string } {
  const missing = models ? models.models.filter((m) => !m.installed) : [];
  const modelsLine =
    models === null
      ? "Reading the local models…"
      : models.models.length === 0 || models.models_dir === null
        ? "Local models are not kept on this profile — names, tags and files are searched as they are."
        : missing.length === 0
          ? "The local models are installed — search by meaning runs on this machine."
          : `${plural(missing.length, "local model")} not downloaded yet — Settings → Identify profile gets them; until then names and tags are searched.`;
  const cloud = settings?.api_tagging_enabled
    ? "Cloud tagging is on — it sends only what Settings allows, per kind of file."
    : "Cloud tagging is off — nothing leaves this machine unless you turn it on in Settings, per kind of file.";
  return { models: modelsLine, cloud };
}

/** One scan's line in step 2's log, as the job ended (or started). */
export function scanLine(row: Pick<JobRow, "label" | "state" | "error" | "changed">): string {
  switch (row.state) {
    case "done":
      return `✓ ${row.label} — ${plural(row.changed ?? 0, "asset")} indexed`;
    case "error":
      return `✕ ${row.label} — ${row.error ?? "the app did not say why"}`;
    case "cancelled":
      return `✕ ${row.label} — stopped`;
    default:
      return `⟡ ${row.label}…`;
  }
}

/** Step 2's last line, and the callout under it, once every scan has ended. */
export function scanSummary(total: number, libraries: number, autoIdentify: boolean): { line: string; callout: string; appraising: boolean } {
  const line = `✓ index up to date — ${plural(total, "content asset")} across ${plural(libraries, "library", "libraries")}`;
  if (total === 0) return { line, callout: "Nothing was indexed — the folders hold no asset Lodestash reads. Add another, or open the library.", appraising: false };
  return autoIdentify
    ? {
        line,
        callout: `✦ Appraisal has started. All ${plural(total, "asset")} begin Unidentified. They are being appraised in the background, whatever you are looking at first — search gets better as it goes, and you do not have to wait here.`,
        appraising: true,
      }
    : {
        line,
        callout: `All ${plural(total, "asset")} begin Unidentified. Appraisal on this machine is off — Identify appraises them when you ask.`,
        appraising: false,
      };
}

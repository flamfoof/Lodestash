// The Connect wizard's words and rules (UI-SPEC §17). Pure: the wizard draws these, the app owns
// the operations (`pick_folder`, `register_project`, `update_project`).

import type { ProjectInfo } from "../../api/generated";

/**
 * A folder the wizard can offer in step 1. No operation lists such folders or reads their
 * `ProjectSettings/ProjectVersion.txt` yet (plan P7 Screens C, "API gaps"): the app offers none,
 * and the gallery draws the prototype's. `unity_version` / `pipeline` are what the file says.
 */
export interface ProjectCandidate {
  name: string;
  path: string;
  /** It has `ProjectSettings/` — a Unity project. */
  unity: boolean;
  unity_version?: string | null;
  /** built_in | urp | hdrp, as `register_project` takes it. */
  pipeline?: string | null;
}

/** The destination presets the prototype offers, in its order; the first is the default. */
export const DESTINATIONS = ["Assets/Imported", "Assets/ThirdParty", "Assets/Art/External"] as const;

/**
 * The palette a new project's dot is drawn from, in turn (the prototype's: amber, red, coral,
 * lime) — the three it draws for the projects it starts with are not reused first.
 */
export const PROJECT_DOTS = ["var(--ls-warning)", "var(--ls-danger)", "var(--ls-project-coral)", "var(--ls-project-lime)"] as const;

/** The next project's dot: the palette in turn, by how many projects there are. */
export const nextDot = (projects: readonly unknown[]): string => PROJECT_DOTS[projects.length % PROJECT_DOTS.length];

/** "SpaceMiner" — the folder's last part, as the engine names a project it registers. */
export function folderName(path: string): string {
  const trimmed = path.replace(/[/\\]+$/, "");
  return trimmed.split(/[/\\]/).pop() || path;
}

/** "URP", "HDRP", "Built-in RP" — a pipeline as people say it; anything else as it came. */
export function pipelineLabel(pipeline: string | null | undefined): string | null {
  if (!pipeline) return null;
  return ({ built_in: "Built-in RP", urp: "URP", hdrp: "HDRP" } as Record<string, string>)[pipeline] ?? pipeline;
}

/** Step 1's right-hand badge and the mono line under it. */
export function candidateBadge(c: ProjectCandidate): { badge: string; meta: string } {
  if (!c.unity) return { badge: "✕ not a project", meta: "no ProjectSettings found" };
  const parts = [c.unity_version ? `Unity ${c.unity_version}` : null, pipelineLabel(c.pipeline)].filter(Boolean);
  return { badge: "✓ Unity project", meta: parts.join(" · ") };
}

/** What is said while nothing is known that only the editor (or its project files) can say. */
export const REPORTED_LATER = "reported when the editor connects";

/**
 * Step 1 when `project_candidates` lists nothing, and why: an engine that did not look (`searched:
 * false` — not the person's own profile, so their Unity Hub data and folders are not read), or one
 * that looked and found nothing. Browse is the way in either way.
 */
export function noCandidatesLine(searched: boolean): string {
  return searched
    ? "No Unity project was found in Unity Hub's list or beside your projects — browse to the project's folder."
    : "Lodestash does not look for Unity projects on this profile — browse to the project's folder.";
}

/**
 * Step 2's detail rows. The editor and pipeline are what the folder's own files say
 * (`ProjectVersion.txt`, the render-pipeline package in `Packages/manifest.json` — a hint: the
 * editor's own report wins); what nothing could read says so. The bridge row is the drawing's: a
 * project just connected has no plugin polling, so its imports are copied in by the app and Unity
 * imports them on next editor focus (UI-SPEC §16.3 Level 1, ADR-0036).
 */
export function detailRows(c: Pick<ProjectCandidate, "unity_version" | "pipeline">): [string, string][] {
  return [
    ["Editor", c.unity_version ? `Unity ${c.unity_version} — ProjectVersion.txt` : REPORTED_LATER],
    ["Render pipeline", pipelineLabel(c.pipeline) ?? REPORTED_LATER],
    ["Bridge", "imports on editor focus — no plugin"],
  ];
}

/**
 * The destination field as `update_project` takes it — a plain relative path under `Assets/` —
 * or why it cannot be one. "Assets/Imported" → "Imported"; slashes either way; no `..`.
 */
export function destSubfolder(typed: string): { ok: true; value: string } | { ok: false; why: string } {
  const parts = typed.trim().replace(/\\/g, "/").split("/").filter((p) => p !== "" && p !== ".");
  if (parts[0]?.toLowerCase() === "assets") parts.shift();
  if (parts.length === 0) return { ok: false, why: "Name a folder under Assets/ — exports land there" };
  if (parts.some((p) => p === "..")) return { ok: false, why: "The folder has to stay inside Assets/ — no “..”" };
  if (/^[a-z]:$/i.test(parts[0]) || typed.trim().startsWith("/")) return { ok: false, why: "A folder under Assets/, not a path on the disk" };
  return { ok: true, value: parts.join("/") };
}

/** The project already registered at `path`, if any (paths compared without case or slash style). */
export function alreadyConnected(projects: readonly ProjectInfo[], path: string): ProjectInfo | undefined {
  const key = (p: string) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  return projects.find((p) => key(p.project_path) === key(path));
}

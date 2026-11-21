// What the app cannot carry out yet — and says so (plan P6 Task 6.8: "do not fake it in the
// client"). Each entry disables one asset action everywhere it is offered, with the reason as its
// tooltip (`features/asset/actions.ts` `blockActions`). `main.ts` applies the list; the gallery's
// specimens stand in for every action and apply none.
//
// Two kinds of reason, kept apart because they are fixed in different places:
// - **the engine does not answer what the UI needs** — an API gap; the entry goes when it does;
// - **the UI for it is not rebuilt yet** — the operation exists, and what would show its result
//   (a picker, a panel, a wizard) is a later P7 task; the entry goes with that task.
//
// Controls that are not asset actions (the Connect wizard's candidate folders) state their reason
// here too, so the list of what is honestly disabled is in one file.

import { OPERATIONS } from "../api/generated";
import type { AssetActionId, Blocker } from "../features/asset/actions";

export const ACTION_GAPS: Partial<Record<AssetActionId, Blocker>> = {
  // The operations exist (`collection_add`, `tag_assets`, `find_similar`); their own surfaces do not.
  collect: () => "The collection picker is not rebuilt yet (v2 plan P7) — use the inspector's COLLECTIONS chips",
  "edit-tags": () => "The tag editor is not rebuilt yet (v2 plan P7) — use the bulk bar, or the inspector's quick-add chips",
  "find-similar": () => "The similar-assets panel is not rebuilt yet (v2 plan P7)",
};

/**
 * The Connect wizard's step 1 (UI-SPEC §17) lists the Unity projects near the person's others,
 * each with its editor and pipeline read from `ProjectSettings/ProjectVersion.txt`. No operation
 * finds such folders or reads that file (plan P7 Screens C, "API gaps"): the step offers none and
 * says this, and ⌕ Browse elsewhere… is the way in.
 */
export const CONNECT_CANDIDATES_GAP = "Lodestash cannot look for Unity projects on this machine yet — browse to the project's folder.";

/**
 * Whether the engine in this tree has an operation — read from the generated catalog, so a
 * control that waits for one switches on when `generated.ts` is regenerated with it, with no flag
 * to remember to flip. The name is the operation's in `lodestash-protocol`'s `operations!`.
 */
export const hasOperation = (name: string): boolean => Object.hasOwn(OPERATIONS, name);

/**
 * Operations the Rust side is adding (additions only) that screens already draw controls for.
 * Each control is disabled with its reason until its operation is in the catalog. **The names are
 * this side's expectation**: if the engine lands one under another name, that name goes here.
 */
export const PENDING = {
  identifyPause: { op: "pause_identify", why: "Pausing a pass is not available yet: the app has no operation for it — Stop ends the pass, and nothing already appraised is lost" },
  identifyResume: { op: "resume_identify", why: "Resuming a paused pass is not available yet: the app has no operation for it" },
  duplicateKeepBoth: { op: "dismiss_duplicate_group", why: "Keep both is not available yet: the app has nowhere to record that a group was reviewed, so it would come back on the next read" },
  // Called with `{package_id}` once it exists — that input is this side's expectation too.
  unitySyncPack: { op: "sync_package", why: "re-reading one pack's archive is not available yet: the app has no operation for it — Sync cache re-reads the Asset Store cache libraries" },
} as const;

/** Why a pending control cannot run in this build — undefined once its operation exists. */
export const pendingReason = (key: keyof typeof PENDING): string | undefined => (hasOperation(PENDING[key].op) ? undefined : PENDING[key].why);

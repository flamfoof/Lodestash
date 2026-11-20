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
// Controls that are not asset actions (the project switcher's Connect) state their reason here
// too, so the list of what is honestly disabled is in one file.

import type { AssetActionId, Blocker } from "../features/asset/actions";

export const ACTION_GAPS: Partial<Record<AssetActionId, Blocker>> = {
  // API gap: `import_to_project` and `import_staged` answer untyped JSON. That answer is where
  // "already in this project" and the render-pipeline warning arrive (ENGINE-API §5.4), and an
  // import whose assets are all present answers `job_id: null` — nothing starts. Unread, that
  // would be shown as an import under way.
  import: () => "Import is not available yet: the app's answer to an import (already in the project, pipeline warnings) is not typed, so the window could not tell you what it did",

  // The operations exist (`collection_add`, `tag_assets`, `find_similar`); their own surfaces do not.
  collect: () => "The collection picker is not rebuilt yet (v2 plan P7) — use the inspector's COLLECTIONS chips",
  "edit-tags": () => "The tag editor is not rebuilt yet (v2 plan P7) — use the bulk bar, or the inspector's quick-add chips",
  "find-similar": () => "The similar-assets panel is not rebuilt yet (v2 plan P7)",
};

/** The project switcher's **+ Connect Unity project…**: `register_project` exists; the wizard (UI-SPEC §17) does not. */
export const CONNECT_PROJECT_GAP = "The Connect wizard is not rebuilt yet (v2 plan P7)";

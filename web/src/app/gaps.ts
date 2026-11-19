// What the app cannot carry out yet — and says so (plan P6 Task 6.8: "do not fake it in the
// client"). Each entry disables one asset action everywhere it is offered, with the reason as its
// tooltip (`features/asset/actions.ts` `blockActions`). `main.ts` applies the list; the gallery's
// specimens stand in for every action and apply none.
//
// Two kinds of reason, kept apart because they are fixed in different places:
// - **the engine has no operation for it** — an API gap; the entry goes when the operation exists;
// - **the UI for it is not rebuilt yet** — the operation exists, and what would show its result
//   (the jobs tray, a picker, a panel) is a later P7 task; the entry goes with that task.

import type { ActionContext, AssetActionId, Blocker } from "../features/asset/actions";

const NO_JOBS = "runs as a job, and the jobs tray that would show its progress is not rebuilt yet (v2 plan P7)";

export const ACTION_GAPS: Partial<Record<AssetActionId, Blocker>> = {
  // API gap: `stage_asset` adds to the tray; nothing takes an asset out of it.
  stage: (ctx: ActionContext) => (ctx.targets.every((a) => a.staged) ? "Unstaging is not available yet: the app has no operation that takes an asset out of the tray" : undefined),

  // The operations exist (`import_to_project`, `import_staged`, `export_asset`, `identify_asset`);
  // each answers a job.
  import: () => `Import ${NO_JOBS}`,
  export: () => `Export ${NO_JOBS}`,
  identify: () => `Identify ${NO_JOBS}`,

  // The operations exist (`collection_add`, `tag_assets`, `find_similar`); their own surfaces do not.
  collect: () => "The collection picker is not rebuilt yet (v2 plan P7) — use the inspector's COLLECTIONS chips",
  "edit-tags": () => "The tag editor is not rebuilt yet (v2 plan P7) — use the bulk bar, or the inspector's quick-add chips",
  "find-similar": () => "The similar-assets panel is not rebuilt yet (v2 plan P7)",
};

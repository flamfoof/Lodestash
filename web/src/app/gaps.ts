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
// Controls that are not asset actions state their reason here too, so the list of what is honestly
// disabled is in one file.

import { OPERATIONS } from "../api/generated";
import type { AssetActionId, Blocker } from "../features/asset/actions";

export const ACTION_GAPS: Partial<Record<AssetActionId, Blocker>> = {
  // The operations exist (`collection_add`, `tag_assets`, `find_similar`); their own surfaces do not.
  collect: () => "The collection picker is not rebuilt yet (v2 plan P7) — use the inspector's COLLECTIONS chips",
  "edit-tags": () => "The tag editor is not rebuilt yet (v2 plan P7) — use the bulk bar, or the inspector's quick-add chips",
  "find-similar": () => "The similar-assets panel is not rebuilt yet (v2 plan P7)",
};

/**
 * Whether the engine in this tree has an operation — read from the generated catalog, so a
 * control that waits for one switches on when `generated.ts` is regenerated with it, with no flag
 * to remember to flip. The name is the operation's in `lodestash-protocol`'s `operations!`.
 */
export const hasOperation = (name: string): boolean => Object.hasOwn(OPERATIONS, name);

// No control waits for an operation today: ⏸ Pause / ▶ Resume (`pause_identify`,
// `resume_identify`) and Keep both (`dismiss_duplicate_group`) were the last, and have been live
// since P8 (plan P7 Screens E, item 3). A control drawn ahead of its operation disables itself on
// `hasOperation(<its name>)`, with its reason, and is listed here.

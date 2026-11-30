// The search box's state and what it asks (ADR-0029; UI-SPEC §0.1.2–3, §2 item 6). Pure, so a
// test can read every transition.
//
// Two modes, as the prototype draws them: **Tags** filters by substring on every keystroke; **AI**
// searches by meaning and runs only when asked — Enter in the box, or the "✦ Ask AI" action an
// empty Tags result offers. What was asked is kept (`asked`), so switching modes shows each mode's
// own result again without asking the engine twice; a query edited since makes the AI result stale
// and it is not shown.

import type { AssetPage, ModelsStatus } from "../../api/generated";
import type { SearchMode } from "../../app/shell";

export interface SearchState {
  mode: SearchMode;
  /** What is in the box. */
  query: string;
  /** The (trimmed) text AI search was last asked for; null when it has not been asked. */
  asked: string | null;
}

export const NO_SEARCH: SearchState = { mode: "tags", query: "", asked: null };

/**
 * What the Library shows for the search box:
 * - `tags` — the substring result for `text` ("" is the whole library);
 * - `ai` — the ranked result for `text`, asked for;
 * - `ai-waiting` — AI mode with text not asked yet: nothing runs until Enter;
 * - `ai-unavailable` — AI mode, and no model can answer: `why` says so, and nothing runs.
 */
export type SearchView =
  | { kind: "tags"; text: string }
  | { kind: "ai"; text: string }
  | { kind: "ai-waiting"; text: string }
  | { kind: "ai-unavailable"; text: string; why: string };

/**
 * Why AI search cannot run on this machine, or null when it can (or the app has not said yet —
 * then it is asked, and the engine's answer stands). Without a model the engine would answer a
 * name search under the AI label, so the app says why instead of asking.
 */
export function aiUnavailable(models: ModelsStatus | null | undefined): string | null {
  if (!models) return null;
  const has = (id: string) => models.models.some((m) => m.id === id && m.installed);
  if (!has("siglip") && !has("clap"))
    return "No search model is installed. SigLIP finds pictures and models by meaning, CLAP finds sounds — install one in Settings under Identify profile.";
  if (models.models.some((m) => m.id === "ort") && !has("ort")) return "The ONNX Runtime the search models run on is not installed — install it in Settings under Identify profile.";
  return null;
}

/** What `state` shows; `why` is `aiUnavailable`'s answer. */
export function searchView(state: SearchState, why: string | null): SearchView {
  const text = state.query.trim();
  if (state.mode === "tags" || !text) return { kind: "tags", text };
  if (why) return { kind: "ai-unavailable", text, why };
  return state.asked === text ? { kind: "ai", text } : { kind: "ai-waiting", text };
}

/** The box was typed in. An AI result belongs to the text it was asked for; other text drops it. */
export function typed(state: SearchState, query: string): SearchState {
  return { ...state, query, asked: state.asked === query.trim() ? state.asked : null };
}

/** The toggle was switched. Each mode's result stays: switching back shows it again. */
export const switched = (state: SearchState, mode: SearchMode): SearchState => ({ ...state, mode });

/** Ask AI for what is in the box — Enter in AI mode, or the escalation from an empty Tags result. */
export function askAi(state: SearchState): SearchState {
  const text = state.query.trim();
  return text ? { ...state, mode: "ai", asked: text } : state;
}

/**
 * Enter in the box. In AI mode it asks. In Tags mode it escalates only where the empty state
 * offers it — the substring result for this text answered and holds nothing (`tagsEmpty`);
 * elsewhere the filter has already run and Enter does nothing.
 */
export function entered(state: SearchState, tagsEmpty: boolean): SearchState {
  if (state.mode === "ai" || tagsEmpty) return askAi(state);
  return state;
}

/** Search for `text` by name — a tag chip, ⌕ find tagged, a Stats asset: the substring filter. */
export const searchFor = (text: string): SearchState => ({ mode: "tags", query: text, asked: null });

/**
 * The empty result's line while anything is still Unidentified, in the prototype's words (contract
 * state `library+nomatch`): an asset nobody has identified has no tags to match, and no embedding to
 * be near. Null when nothing is.
 */
export function stillUnidentified(count: number): string | null {
  if (count <= 0) return null;
  return count === 1 ? "1 asset is still Unidentified — it can’t be found yet." : `${count.toLocaleString("en-US")} assets are still Unidentified — they can’t be found yet.`;
}

/**
 * An AI result's match per asset id (IDENTIFICATION-AND-SEARCH §5B, ADR-0037) — each card's and
 * row's `✦ NN%`: its fused score as a share of the best result's, so the best reads 100%. Null
 * unless `page` is an AI ranking: AI was asked (`view`) and the engine answered `matches` (it
 * answers none for a Tags search, or for AI with no model, which ranks by name). An asset the
 * ranking did not place — found by its name alone — has no entry, and no chip.
 */
export function aiMatches(view: SearchView, page: { assets: readonly { id: number }[]; matches?: AssetPage["matches"] } | null | undefined): ReadonlyMap<number, number> | null {
  if (view.kind !== "ai" || !page?.matches) return null;
  const matches = page.matches;
  return new Map(page.assets.flatMap((a, i): [number, number][] => (typeof matches[i] === "number" ? [[a.id, matches[i]]] : [])));
}

/**
 * Why sort is inert while an AI result is shown (UI-SPEC §2 item 2): its order is the ranking, and
 * a re-sort would put the match chips out of order. The person's sort is kept for the next result.
 */
export const SORT_UNDER_AI = "AI results stay in ranked order — switch to Tags to sort";

/** The result head's label for an AI ranking (UI-SPEC §2 item 2): `✦ 4 ranked matches for "mossy rock"`. */
export function rankedLabel(count: number, text: string): string {
  return `✦ ${count.toLocaleString("en-US")} ranked ${count === 1 ? "match" : "matches"} for "${text}"`;
}

/** The `query`/`mode` the Library's query is built from for `view`; null asks nothing. */
export function queryOf(view: SearchView): { query: string; mode: SearchMode } | null {
  if (view.kind === "tags") return { query: view.text, mode: "tags" };
  if (view.kind === "ai") return { query: view.text, mode: "ai" };
  return null;
}

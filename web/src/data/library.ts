// The Library's resources and writes (spec §9.1 `data/`; plan P6 Task 6.8): which operation
// answers what the screen shows, what each depends on, and what each write invalidates. Screens
// declare their data with these — none of them names a path or builds a request.
//
// The query is the interesting one: `queryArgs` is the whole translation from the view's state
// (the search box, the type tabs, the sidebar facets, a pack link, ⚑, ★, the sort) to
// `query_assets`' input. It is pure, so a test can read what a filter puts on the wire.

import type { Answer, Client } from "../api/client";
import type { Closure, CollectionCard, LibraryCounts, LibraryFoldersArgs, QueryAssetsArgs } from "../api/generated";
import type { Category, SearchMode, StatusFacet } from "../app/shell";
import { asDetail, asSummary, type AssetDetail, type AssetSummary, type MediaType, type ProjectRef } from "../features/asset/model";
import type { LibraryFilters, TraitCount } from "../features/filters/filters";
import type { SortKey } from "../features/library/view";
import { opMutation } from "./mutations";
import type { ResourceSpec } from "./query.svelte";
import { opResource } from "./resources";

/** The type tabs as media types (FEATURES §0.2): a presentation grouping over the enum. */
export const CATEGORY_MEDIA: Record<Exclude<Category, "all">, readonly MediaType[]> = {
  model: ["model_3d"],
  material: ["material"],
  sound: ["audio"],
  image: ["image", "texture", "sprite"],
};

/** Everything that decides which assets the Library lists, and in what order. */
export interface LibraryQueryState {
  query: string;
  mode: SearchMode;
  category: Category;
  status: StatusFacet;
  /** "all", or a library's id. */
  library: string;
  /** The pack a link narrowed the library to; null for none. */
  packageId: number | null;
  /** The collection a card's Browse → narrowed the library to; absent or null for none. */
  collectionId?: number | null;
  filters: LibraryFilters;
  favoritesOnly: boolean;
  sort: SortKey;
  /**
   * The Folders view's folder: its library and path, and whether everything under it is asked
   * for (a search searches the subtree, DESIGN-GUIDELINES §7). It takes the library facet's place.
   */
  folder?: { libraryId: number; path: string; subtree: boolean } | null;
}

/**
 * `query_assets`' input for `state`, minus its page (`limit`, `cursor`). A constraint that is not
 * set is absent — the cursor carries a digest of exactly these fields, so "no filter" must be one
 * spelling.
 */
export function queryArgs(state: LibraryQueryState): QueryAssetsArgs {
  const args: QueryAssetsArgs = {};
  const text = state.query.trim();
  if (text) args.text = text;
  if (text && state.mode === "ai") args.mode = "ai";
  if (state.category !== "all") args.media_types = [...CATEGORY_MEDIA[state.category]];
  if (state.status !== "all") args.statuses = [state.status];
  if (state.library !== "all") {
    const id = Number(state.library);
    if (Number.isSafeInteger(id)) args.library_ids = [id];
  }
  if (state.folder) {
    args.library_ids = [state.folder.libraryId];
    args.folder = state.folder.path;
    if (state.folder.subtree) args.subtree = true;
  }
  if (state.packageId !== null) args.package_id = state.packageId;
  if (state.collectionId != null) args.collection_id = state.collectionId;
  const { traits, tris, sizes } = state.filters;
  if (traits.length) args.tags = [...traits];
  if (tris.length) args.tri_buckets = [...tris];
  // The tier letters are the UI's (S M L XL); the wire's are lower case.
  if (sizes.length) args.sizes = sizes.map((tier) => tier.toLowerCase());
  if (state.filters.failed) args.failed = true;
  if (state.favoritesOnly) args.favorites = true;
  if (state.sort !== "default") args.sort = state.sort;
  return args;
}

/** How many pages `total` assets make at `perPage` — never fewer than one. */
export const pageCount = (total: number, perPage: number): number => Math.max(1, Math.ceil(total / Math.max(1, perPage)));

/**
 * Where the pager is in one query's result. `query_assets` pages by keyset cursor — forward only —
 * so the cursors of the pages already seen are kept: `cursors[i]` opens page `i` (null opens the
 * first), and Prev is a step back along them. `key` names the query the cursors belong to; a
 * cursor issued for another query is refused by the engine, so a new query starts again.
 */
export interface PageState {
  key: string;
  cursors: readonly (string | null)[];
  index: number;
}

export const firstPage = (key: string): PageState => ({ key, cursors: [null], index: 0 });

/** The page state to use for `key`: the one held, or a fresh one when the query changed. */
export const pageFor = (held: PageState, key: string): PageState => (held.key === key ? held : firstPage(key));

/** One page on, opened by the `next` cursor the current page answered; unchanged on the last page. */
export function nextPage(at: PageState, next: string | null | undefined): PageState {
  if (!next) return at;
  return { key: at.key, cursors: [...at.cursors.slice(0, at.index + 1), next], index: at.index + 1 };
}

/** One page back; unchanged on the first. */
export const prevPage = (at: PageState): PageState => (at.index === 0 ? at : { ...at, index: at.index - 1 });

/** One page of the result, its assets narrowed (`asSummary`). */
export interface LibraryPage {
  assets: AssetSummary[];
  total: number;
  /** `total` is a lower bound: the engine stopped counting past it (ENGINE-API `query_assets`). */
  total_is_lower_bound: boolean;
  next_cursor: string | null;
  /**
   * An AI ranking's match per asset, in `assets`' order (ADR-0037; `features/library/search.ts`
   * `aiMatches`); null when the page is not one — a Tags result, or AI with no model.
   */
  matches: (number | null)[] | null;
}

/**
 * The pages a result makes, and whether that is a lower bound. With an exact total it is
 * `pageCount`. With a lower bound ("10,000+") there may be more pages than it makes, and the page
 * shown can be past them: never fewer than the pages walked, plus one while another follows.
 */
export function pagesOf(result: Pick<LibraryPage, "total" | "total_is_lower_bound" | "next_cursor"> | undefined, at: Pick<PageState, "index">, perPage: number): { pages: number; more: boolean } {
  const counted = pageCount(result?.total ?? 0, perPage);
  if (!result?.total_is_lower_bound) return { pages: counted, more: false };
  return { pages: Math.max(counted, at.index + 1 + (result.next_cursor ? 1 : 0)), more: true };
}

/** The staging tray, its assets narrowed. */
export interface Tray {
  assets: AssetSummary[];
  closure: Closure;
  project: ProjectRef | null;
}

/**
 * `spec` with its answer read through `read`. An answer `read` refuses (a vocabulary this build
 * does not know) fails the load like any other failure — on the resource, and reported — rather
 * than being drawn as something it is not.
 */
function through<A, B>(spec: ResourceSpec<A>, read: (data: A) => B): ResourceSpec<B> {
  return { key: spec.key, tags: spec.tags, load: (signal) => spec.load(signal).then((a): Answer<B> => ({ ...a, data: read(a.data) })) };
}

/** `library_counts`' tag facet as the ⚑ popover offers it: the tags in use, most used first. */
export const tagFacet = (counts: Pick<LibraryCounts, "tags"> | undefined): TraitCount[] => (counts?.tags ?? []).filter((t) => t.count > 0).map((t) => ({ name: t.key, count: t.count }));

/** The Library's reads. Size tiers come from the config, so the page depends on it too. */
export function libraryResources(client: Client) {
  return {
    counts: () => opResource(client, "library_counts", {}, ["catalog"]),
    /** The libraries as sources, with whether each one's folder can be reached (UI-SPEC §11.1). */
    sources: () => opResource(client, "list_sources", {}, ["catalog"]),
    /** The person's named collections — not the staging tray, which `list_collections` also lists. */
    collections: (): ResourceSpec<CollectionCard[]> => through(opResource(client, "list_collections", {}, ["catalog"]), (d) => d.collections.filter((c) => !c.is_staging)),
    page: (args: QueryAssetsArgs): ResourceSpec<LibraryPage> =>
      through(opResource(client, "query_assets", args, ["catalog", "config"]), (p) => ({ assets: p.assets.map(asSummary), total: p.total, total_is_lower_bound: p.total_is_lower_bound ?? false, next_cursor: p.next_cursor ?? null, matches: p.matches ?? null })),
    /** One page of one level of the Folders view's tree (`features/library/folders.ts` `levelArgs`). */
    folders: (args: LibraryFoldersArgs) => opResource(client, "library_folders", args, ["catalog", "config"]),
    detail: (id: number): ResourceSpec<AssetDetail> => through(opResource(client, "asset_detail", { id }, ["catalog"]), asDetail),
    /** The inspector's SIMILAR IN YOUR HOARD: the three nearest, each with its score (cosine). */
    nearest: (id: number): ResourceSpec<{ of: number; assets: AssetSummary[]; scores: number[]; embedded: boolean }> =>
      through(opResource(client, "similar_assets", { id, limit: 3 }, ["catalog"]), (s) => ({ of: id, assets: s.assets.map(asSummary), scores: s.scores ?? [], embedded: s.embedded })),
    /** Find similar: the asset's embedding neighbours, nearest first, and whether it has an embedding. */
    similar: (id: number): ResourceSpec<{ assets: AssetSummary[]; scores: number[]; embedded: boolean }> =>
      through(opResource(client, "similar_assets", { id, limit: 50 }, ["catalog"]), (s) => ({ assets: s.assets.map(asSummary), scores: s.scores ?? [], embedded: s.embedded })),
    /** The tags in use, by namespace and value, most used first — what the tag editor offers. */
    vocabulary: () => opResource(client, "list_tags", { limit: 500 }, ["catalog"]),
    tray: (): ResourceSpec<Tray> =>
      through(opResource(client, "staging_tray", {}, ["catalog"]), (t) => ({ assets: t.assets.map(asSummary), closure: t.closure, project: t.project ?? null })),
    traits: () => opResource(client, "list_traits", {}, ["catalog"]),
    /** The namespaces the person may write a tag in — the engine's one list (`get_vocabulary`). */
    writableNamespaces: (): ResourceSpec<string[]> =>
      through(opResource(client, "get_vocabulary", { limit: 1 }, ["catalog", "config"]), (v) => v.writable_namespaces.person),
    settings: () => opResource(client, "get_settings", {}, ["config"]),
    /** Which models are installed and what inference runs on (the top bar's chip). */
    models: () => opResource(client, "models_status", {}, ["config", "jobs"]),
    waveform: (id: number, bars: number) => opResource(client, "asset_waveform", { id, bars }, ["catalog"]),
  };
}

/** The Library's writes. Every one changes the catalog. */
export function libraryMutations(client: Client) {
  const catalog = ["catalog"] as const;
  return {
    favorite: opMutation(client, "set_favorite", catalog),
    /** The person's Confirm (DATA-MODEL §8): `confirmed`, or back to what was earned. Undoable. */
    confirm: opMutation(client, "set_confirmed", catalog),
    /** Remove (ADR-0027): out of the library, into the Trash, the file untouched. Undoable. */
    remove: opMutation(client, "trash_assets", catalog),
    restore: opMutation(client, "restore_assets", catalog),
    tag: opMutation(client, "tag_assets", catalog),
    untag: opMutation(client, "untag_assets", catalog),
    collect: opMutation(client, "collection_add", catalog),
    uncollect: opMutation(client, "collection_remove", catalog),
    /** A named collection; answers its id. Undoable. */
    createCollection: opMutation(client, "create_collection", catalog),
    /** Add the assets named to the active tray, in one write. */
    stage: opMutation(client, "stage_assets", catalog),
    /** Take the assets named out of the active tray; an empty list is refused (ADR-0024). */
    unstage: opMutation(client, "unstage_assets", catalog),
    /** Empty the active tray — its own operation, never "unstage nothing". */
    clearStage: opMutation(client, "clear_stage", catalog),
    project: opMutation(client, "update_project", catalog),
  };
}

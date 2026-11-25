// The tag editor's model (UI-SPEC §2.4a "Edit tags…"): what one asset, or a pick set, carries, and
// what the vocabulary offers to add. Pure, so a test reads every rule.
//
// A tag is a namespace and a value, and it is shown **as stored** — `free:rock`, `style:lowpoly` —
// because two tags of one value in two namespaces are two tags, and a chip that hid the namespace
// would make removing one look like removing both. Who wrote it (`source`) is kept apart: the
// person's own (`manual`), a model's (`ai:<producer>`, with its confidence), an importer's
// (`imported`). An edit here is always the person's: adding writes `manual`, keeping a model's tag
// writes it again as `manual` beside the model's, and removing takes it off from every source —
// the person says it is wrong (`untag_assets`).

import type { TagCount } from "../../api/generated";
import type { AssetSummary, AssetTag, TraitDef } from "../asset/model";

/** A tag as the engine stores it: `tag_assets`' `namespace` and `value`. */
export interface TagName {
  namespace: string;
  value: string;
}

/** The namespace a bare name is written in — `tag_assets`' own default. */
export const FREE = "free";

/**
 * The namespaces a person may write a tag in, as the engine answers them: `get_vocabulary`'s
 * `writable_namespaces.person` (the engine's `HUMAN_NAMESPACES` — every facet but `technical`,
 * which is measured, never typed). Null while that answer has not come: nothing is refused here
 * then, and the engine still refuses any other namespace.
 */
export type Writable = readonly string[] | null;

/** Why `tag` cannot be written by the person, or null when it can (or `writable` is not known yet). */
export function refusal(tag: TagName, writable: Writable): string | null {
  if (writable === null || writable.includes(tag.namespace)) return null;
  return `»${tag.namespace}« is not a namespace you can write in — ${writable.join(", ")}.`;
}

/** `free:rock`. */
export const tagKey = (t: TagName): string => `${t.namespace}:${t.value}`;

const NAMESPACE = /^([a-z][a-z0-9_-]{0,31}):(.+)$/i;

/**
 * What the person typed, as a tag: `ns:value` names its namespace (lower-cased); anything else is
 * a value in `free`. Null for nothing but spaces. The value's normal form is the engine's to decide.
 */
export function parseTag(text: string): TagName | null {
  const typed = text.trim();
  if (!typed) return null;
  const m = NAMESPACE.exec(typed);
  if (m && m[2].trim()) return { namespace: m[1].toLowerCase(), value: m[2].trim() };
  return { namespace: FREE, value: typed };
}

/** The tag a trait is written as: its own namespace (`free` when it names none) and its name. */
export const traitTag = (trait: Pick<TraitDef, "name" | "namespace">): TagName => ({ namespace: trait.namespace || FREE, value: trait.name });

/**
 * What the person typed into a tag field — the editor's, the bulk bar's — as the tag to write
 * (UI-SPEC §2 items 4, 4a): `ns:value` names its namespace; a bare name that is one of the
 * person's traits is written in that trait's namespace, as its `+ trait` chip writes it; any other
 * bare name goes in `free`. A trait in a namespace the person cannot write in, or a name two traits
 * share across namespaces, decides nothing — the name goes in `free`. Null for nothing but spaces.
 */
export function tagFor(text: string, traits: readonly Pick<TraitDef, "name" | "namespace">[], writable: Writable): TagName | null {
  const tag = parseTag(text);
  if (!tag) return null;
  const named = NAMESPACE.exec(text.trim());
  if (named && named[2].trim()) return tag;
  const wanted = tag.value.toLowerCase();
  const namespaces = new Set(
    traits
      .map(traitTag)
      .filter((t) => t.value.toLowerCase() === wanted && refusal(t, writable) === null)
      .map((t) => t.namespace),
  );
  return namespaces.size === 1 ? { namespace: [...namespaces][0], value: tag.value } : tag;
}

export type Provenance = "human" | "ai" | "imported";

const provenanceOf = (t: AssetTag): Provenance => (t.source.startsWith("ai") ? "ai" : t.source === "imported" ? "imported" : "human");

/** One tag across the assets being edited. */
export interface TagRow extends TagName {
  key: string;
  /** Every source that wrote it, on any of the assets. */
  sources: Provenance[];
  /** The highest confidence a model gave it; undefined when no model did. */
  confidence?: number;
  /** The assets carrying it, from any source. */
  on: number[];
  /** Of those, the ones where the person wrote it. */
  mine: number[];
}

/**
 * The union of the tags `targets` carry, one row per `namespace:value`, the most widely carried
 * first, then by key. A row knows which assets carry it and on which the person wrote it, so
 * "remove" and "keep as mine" act on exactly those.
 */
export function tagRows(targets: readonly AssetSummary[]): TagRow[] {
  const rows = new Map<string, TagRow>();
  for (const asset of targets) {
    for (const tag of asset.tags) {
      const key = tagKey(tag);
      const row = rows.get(key) ?? { namespace: tag.namespace, value: tag.value, key, sources: [], on: [], mine: [] };
      const from = provenanceOf(tag);
      if (!row.sources.includes(from)) row.sources.push(from);
      if (!row.on.includes(asset.id)) row.on.push(asset.id);
      if (from === "human" && !row.mine.includes(asset.id)) row.mine.push(asset.id);
      if (from === "ai" && tag.confidence != null) row.confidence = Math.max(row.confidence ?? 0, tag.confidence);
      rows.set(key, row);
    }
  }
  return [...rows.values()].sort((a, b) => b.on.length - a.on.length || a.key.localeCompare(b.key));
}

/** How a row's chip is drawn: the person's own wins, then a model's, then an importer's. */
export const rowProvenance = (row: TagRow): Provenance => (row.mine.length > 0 ? "human" : row.sources.includes("ai") ? "ai" : "imported");

/** A tag the vocabulary offers, with how many live assets carry it (0 for a trait not yet used). */
export interface Suggestion extends TagName {
  key: string;
  count: number;
  /** It is one of the person's traits (UI-SPEC §9.1). */
  trait: boolean;
}

/**
 * What the field offers for `text`: the person's traits first (those that apply to every target:
 * `applies`), then the tags in use, most used first — each once, leaving out what a target
 * already carries (`carried`: keys — its row is there, with **+ all** for a set). Typed
 * `ns:` narrows to that namespace; otherwise the value is matched, a value starting with the text
 * ahead of one only containing it. Nothing typed offers the head of the list. At most `limit`.
 * Only what `writable` lets the person write is offered.
 */
export function suggestions(
  text: string,
  vocabulary: readonly TagCount[],
  traits: readonly TraitDef[],
  carried: ReadonlySet<string>,
  writable: Writable,
  limit = 8,
  applies: (trait: TraitDef) => boolean = () => true,
): Suggestion[] {
  const seen = new Set<string>(carried);
  const all: Suggestion[] = [];
  const offer = (s: Omit<Suggestion, "key">) => {
    const key = tagKey(s);
    // Only what the person can write is offered: an importer's or a measured namespace is not.
    if (seen.has(key) || refusal(s, writable) !== null) return;
    seen.add(key);
    all.push({ ...s, key });
  };
  for (const t of traits) if (applies(t)) offer({ ...traitTag(t), count: t.count, trait: true });
  for (const t of vocabulary) offer({ namespace: t.namespace, value: t.value, count: t.count, trait: false });

  const typed = text.trim().toLowerCase();
  if (!typed) return all.slice(0, limit);
  // While typing, `style:` alone already names the namespace.
  const m = /^([a-z][a-z0-9_-]{0,31}):(.*)$/i.exec(typed);
  const ns = m ? m[1].toLowerCase() : null;
  const needle = m ? m[2].trim().toLowerCase() : typed;
  const rank = (s: Suggestion): number => {
    if (ns !== null && s.namespace.toLowerCase() !== ns) return -1;
    const value = s.value.toLowerCase();
    if (!needle) return 1;
    if (value.startsWith(needle)) return 0;
    return value.includes(needle) ? 1 : -1;
  };
  const ranked = all.map((s, i) => ({ s, i, r: rank(s) })).filter((x) => x.r >= 0);
  ranked.sort((a, b) => a.r - b.r || a.i - b.i);
  return ranked.slice(0, limit).map((x) => x.s);
}

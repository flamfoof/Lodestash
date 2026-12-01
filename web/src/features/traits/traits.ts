// The Traits screen's view model (UI-SPEC §9): the person's vocabulary as cards, the tags that could
// be promoted, and the mapping library's raw tags and category tree. Pure — the gallery's fixture
// and the engine's answers go through the same functions.

import type { CategoryRow, MappingApplied, RuleRow, TraitDef } from "../../api/generated";
import { traitColor } from "../asset/present";

/** The scopes NEW TRAIT offers, as `upsert_trait` takes them. */
export const SCOPES = ["any", "model", "sound", "image"] as const;
export type Scope = (typeof SCOPES)[number];

/** What a trait applies to, in words. The catalog also stores media types (`model_3d`, `audio`). */
export function scopeLabel(scope: string): string {
  const plain = ({ model_3d: "model", audio: "sound" } as Record<string, string>)[scope] ?? scope;
  return plain === "any" || plain === "" ? "any type" : `${plain}s only`;
}

/**
 * Apply's toast (UI-SPEC §9.2), from `apply_mapping`'s `MappingApplied`: what the run assigned,
 * the hand-set assignments it kept, what no rule matched — and, apart, the rules this build
 * skipped (a `regex` or `embedding_knn` rule), so a quiet result is not mistaken for "nothing
 * matched". `skipped` when any rule was.
 */
export function appliedLine(name: string, run: Pick<MappingApplied, "assigned" | "pinned_kept" | "unassigned" | "rules_applied" | "rules_skipped">): { line: string; skipped: boolean } {
  const assets = (n: number) => `${n.toLocaleString("en-US")} ${n === 1 ? "asset" : "assets"}`;
  const parts = [`assigned ${assets(run.assigned)}`, run.pinned_kept ? `${run.pinned_kept.toLocaleString("en-US")} hand-set kept` : "", run.unassigned ? `${run.unassigned.toLocaleString("en-US")} unmatched` : ""].filter(Boolean);
  const rules = `${run.rules_applied} ${run.rules_applied === 1 ? "rule" : "rules"}`;
  const skipped = run.rules_skipped ? ` · ${run.rules_skipped} ${run.rules_skipped === 1 ? "rule" : "rules"} skipped — regex and example rules do not run yet` : "";
  return { line: `Applied "${name}" (${rules}) — ${parts.join(" · ")}${skipped}`, skipped: run.rules_skipped > 0 };
}

/** UI-SPEC §9.1: a trait's name is lowercase, with dashes for spaces. */
export const normalizeName = (typed: string): string => typed.trim().toLowerCase().replace(/\s+/g, "-");

/** ✎ style's six colours (the prototype's) — stored as `#RRGGBB`, which the catalog accepts. */
export const PALETTE: readonly { value: string; css: string; label: string }[] = [
  { value: "#ffd98a", css: "var(--ls-gold-bright)", label: "gold" },
  { value: "#f2666e", css: "var(--ls-danger)", label: "red" },
  { value: "#5bd897", css: "var(--ls-success)", label: "green" },
  { value: "#49c9e0", css: "var(--ls-type-sound)", label: "cyan" },
  { value: "#a98bff", css: "var(--ls-violet)", label: "violet" },
  { value: "#ff9d6f", css: "var(--ls-project-coral)", label: "coral" },
];

/** ✎ style's eight glyphs (the prototype's). */
export const GLYPHS = ["❖", "★", "∞", "▦", "♪", "⬡", "✦", "⚑"] as const;

export interface Tint {
  fg: string;
  bg: string;
  bd: string;
}

/**
 * A trait's chip colours: its own colour, and the same at the 15 % fill and 30 % edge the
 * prototype derives ("26" and "4d" appended). A palette token's tints are tokens of their own when
 * the design has them; the default is gold-bright.
 */
export function traitTint(t: Pick<TraitDef, "color">): Tint {
  const color = t.color ?? "#ffd98a";
  if (/^#[0-9a-fA-F]{6}$/.test(color)) return { fg: color, bg: `${color}26`, bd: `${color}4d` };
  const css = traitColor(color);
  if (!css) return traitTint({ color: null });
  const mix = (pct: number) => `color-mix(in srgb, ${css} ${pct}%, transparent)`;
  return { fg: css, bg: `var(${color}-a15, ${mix(15)})`, bd: `var(${color}-a30, ${mix(30)})` };
}

/** A stored colour, normalised to how the palette names it (so the chosen swatch is marked). */
export const storedColor = (color: string | null | undefined): string | null => (color ? color.toLowerCase() : null);

export const taggedLabel = (n: number): string => `${n} tagged`;

export interface PromoteRow {
  tag: TraitDef;
  label: string;
}

/**
 * Tags in use that are not traits yet, most used first (`list_traits.tags`), as offers — the
 * person's own, or the identifier's that it used at least twice (UI-SPEC §9.1).
 */
export const promoteRows = (tags: readonly TraitDef[]): PromoteRow[] =>
  tags.filter((t) => t.count > 0 && ((t.manual_count ?? 0) > 0 || (t.ai_count ?? t.count) >= 2)).map((tag) => ({ tag, label: `+ ${tag.name} · ${tag.count}` }));

export interface RawTagRow {
  /** Unique per row: one word can sit in two namespaces (`color:red`, `free:red`) or be both a
   * trait and a tag, so the name alone is not a key. */
  key: string;
  name: string;
  count: number;
  isTrait: boolean;
  /** The category an `exact_tag` rule of the shown taxonomy maps it to; null when none does. */
  mappedTo: string | null;
}

/**
 * The pattern an `exact_tag` rule is written with. The engine matches it against the tag's stored
 * name, which carries its namespace (`free:rock` — `normalize_tag`), so a bare value typed or
 * dropped here would never match: it gets the namespace of the tag in use by that name (`free`
 * when none is). Another match type, or a pattern that names its namespace, is sent as typed.
 */
export function rulePattern(matchType: string, pattern: string, known: readonly Pick<TraitDef, "name" | "namespace">[]): string {
  const typed = pattern.trim();
  if (matchType !== "exact_tag" || typed.includes(":")) return typed;
  const ns = known.find((t) => t.name.toLowerCase() === typed.toLowerCase())?.namespace || "free";
  return `${ns}:${typed}`;
}

/** RAW TAGS: every tag in use, most used first, with where the taxonomy's exact-tag rules send it. */
export function rawTags(traits: readonly TraitDef[], tags: readonly TraitDef[], rules: readonly RuleRow[]): RawTagRow[] {
  const exact = new Map(rules.filter((r) => r.match_type === "exact_tag" && r.enabled).sort((a, b) => a.priority - b.priority).reverse().map((r) => [r.pattern.toLowerCase(), r.category_path]));
  // A rule names the tag as the engine stores it (`free:rock`); one written bare (`rock`) by an
  // older build never matched, so it does not count as mapping it.
  const mapped = (t: TraitDef) => exact.get(`${(t.namespace || "free").toLowerCase()}:${t.name.toLowerCase()}`) ?? null;
  return [...traits.map((t) => ({ t, isTrait: true })), ...tags.map((t) => ({ t, isTrait: false }))]
    .sort((a, b) => b.t.count - a.t.count || a.t.name.localeCompare(b.t.name))
    .map(({ t, isTrait }) => ({ key: `${isTrait ? "trait" : "tag"}|${(t.namespace || "free").toLowerCase()}:${t.name.toLowerCase()}`, name: t.name, count: t.count, isTrait, mappedTo: mapped(t) }));
}

export interface CategoryNode {
  category: CategoryRow;
  depth: number;
  rules: number;
}

/** The category tree in path order, each with its depth and how many rules assign to it. */
export function categoryTree(categories: readonly CategoryRow[], rules: readonly RuleRow[]): CategoryNode[] {
  // Depth first, each category under its parent, siblings in the order they were made (their ids)
  // — as the prototype draws the tree (designs 2 §14). A category whose parent is not listed is a root.
  const parentOf = (c: CategoryRow) => (c.path.includes("/") ? c.path.slice(0, c.path.lastIndexOf("/")) : null);
  const paths = new Set(categories.map((c) => c.path));
  const byId = [...categories].sort((a, b) => a.id - b.id);
  const out: CategoryNode[] = [];
  const walk = (parent: string | null) => {
    for (const category of byId.filter((c) => (paths.has(parentOf(c) ?? "") ? parentOf(c) : null) === parent)) {
      out.push({ category, depth: category.path.split("/").length - 1, rules: rules.filter((r) => r.category_id === category.id).length });
      walk(category.path);
    }
  };
  walk(null);
  return out;
}

/** The match types `add_rule` takes, in the order the form offers them. */
export const MATCH_TYPES = ["exact_tag", "alias", "media_type", "glob_path", "regex", "embedding_knn"] as const;

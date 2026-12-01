// IDENTIFY PROFILE's LOCAL MODELS (UI-SPEC §11.2): what a model's well says under its name. Pure.

import type { ModelRow } from "../../api/generated";

/**
 * "installed · about 412 MB", "not downloaded · about 163 MB" — and, while the library is re-done
 * for an installed model (KANBAN R15, ADR-0044: a model change or its first install), "installed ·
 * re-indexing 1,204 assets for this model · about 412 MB". A model that is not installed re-does
 * nothing, so it never says so.
 */
export function modelLine(model: Pick<ModelRow, "installed" | "size_mb" | "reindexing">): string {
  const state = model.installed ? "installed" : "not downloaded";
  const n = model.installed ? (model.reindexing ?? 0) : 0;
  const reindex = n > 0 ? ` · re-indexing ${n.toLocaleString("en-US")} ${n === 1 ? "asset" : "assets"} for this model` : "";
  return `${state}${reindex} · about ${model.size_mb} MB`;
}

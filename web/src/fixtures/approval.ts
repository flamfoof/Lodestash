// The approval prompt's sample (UI-SPEC §11.6b; R9; contract state `approval`): what
// `approval_preview` answers for the prototype's waiting `write_tags` — two models, the agent's
// tags kept, added and removed against what is stored, a caption, the other sources left.

import type { ApprovalPreview, JobRow } from "../api/generated";

export const APPROVAL_LABEL = "Write tags on 2 asset(s) as ai:codex@this-pc";

/** The waiting job, as `list_jobs` lists it. */
export const APPROVAL_JOB: JobRow = { job_id: "write_tags_1", kind: "write_tags", label: APPROVAL_LABEL, origin: "agent", state: "awaiting_approval", done: 0, total: 0, cancellable: true, started_at_ms: 1 };

export const APPROVAL_PREVIEW: ApprovalPreview = {
  job_id: "write_tags_1",
  kind: "write_tags",
  label: APPROVAL_LABEL,
  origin: "agent",
  asked_at_ms: 1,
  producer: "ai:codex@this-pc",
  assets_total: 2,
  vocabulary: [],
  files: null,
  assets: [
    {
      asset_id: 1,
      name: "Rock_Mossy_03",
      media_type: "model_3d",
      mode: "replace_producer",
      other_tags: 3,
      stale: false,
      description: { before: null, after: "A mossy boulder split down one side." },
      tags: [
        { namespace: "subject", value: "rock", source: "ai:codex@this-pc", change: "keep", reason: null },
        { namespace: "subject", value: "boulder", source: "ai:codex@this-pc", change: "add", reason: null },
        { namespace: "material", value: "moss", source: "ai:codex@this-pc", change: "add", reason: null },
        { namespace: "subject", value: "pebble", source: "ai:codex@this-pc", change: "remove", reason: null },
      ],
    },
    { asset_id: 2, name: "Beaver_LowPoly", media_type: "model_3d", mode: "append", other_tags: 0, stale: false, description: null, tags: [{ namespace: "style", value: "low poly", source: "ai:codex@this-pc", change: "add", reason: null }] },
  ],
};

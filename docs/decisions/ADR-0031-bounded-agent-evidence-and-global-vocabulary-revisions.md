# ADR-0031 — Bounded agent evidence and one revision for the whole vocabulary

- **Status:** accepted, implemented on v2 (branch `v2/mcp-analysis-port`, 2026-11-23)
- **Origin:** brought over from the v1 branch `mcp-asset-analysis`, where it was numbered
  **ADR-0021** (2026-09-15, commit `bf0c678`). That number is v2's
  [ADR-0021](ADR-0021-engine-owns-the-catalog-ui-is-a-web-client.md); the v1 file is unchanged on
  its branch.
- **Amends:** [ENGINE-API](../ENGINE-API.md) §8.2 and §8.5; complements
  [ADR-0020](ADR-0020-egress-is-a-parsed-endpoint-and-a-per-modality-consent.md).
- **Plan:** [MCP analysis port](../superpowers/plans/2026-11-23-v2-mcp-analysis-port.md)

## Context

An agent analysing assets needs to *see* them, and needs a token that says which vocabulary its
proposed tags were checked against. Both can be built too generously: a renderer that follows a
model's sidecar and texture paths reads files the catalog never vouched for, and a vocabulary
token that changes with every read filter or every tag written is useless to carry into a write.

## Decision

**Evidence is drawn from the asset's own bytes, and says what it is.** Model views use the bounded
in-memory loader (`mesh::load_untrusted`: FBX, OBJ, GLB; no `.mtl`, `.fbm`, texture or external
buffer opened; allocation and triangle bounds) and the CPU rasteriser. The views are geometry
only and the evidence says so (`geometry_only`); material slots are reported as references with
`used_for_render: false`, never as inputs that were drawn. Every advertised image is a cache file
its `url` serves byte for byte. Textured views wait for an explicit, bounded dependency resolver,
rather than inheriting the interactive loader's broad reads.

**One vocabulary revision** (`v2-…`) hashes every trait, every taxonomy with its categories,
aliases and rules, and the policy — independently of read filters, paging and tag usage — and is
validated in the same writer transaction as each guarded write, review and proposal. A filtered
read yields a usable write token; tagging assets never invalidates it.

**Annotation revisions include the primary file's catalogued identity**, so a result approved
against a file that a rescan has since changed — or an asset removed since — cannot commit.
Committed receipts still replay before any revision check.

## Consequences

- The cost accepted: a change in an unrelated modality or taxonomy refuses a pending write as
  `vocabulary_conflict`; the agent reads the vocabulary again and resubmits.
- Model views of a `.gltf` (external buffers) are not drawn; the evidence falls back to the
  preview picture and says why (`model_views_unavailable`).
- Changing what the annotation revision covers changes every revision value once; revisions are
  opaque, so a stale one is an ordinary `revision_conflict` and a fresh read fixes it.

## Verification

`crates/lodestash-core/src/catalog/tests_review.rs` (guarded writes, scoped and paused traits,
stable revision under usage, source identity), `crates/lodestash-api/tests/analysis.rs` (evidence
URLs serve the advertised bytes; denied before any read), `crates/lodestash-mcp/tests/analysis.rs`
(the real binary, stdio and `--http`, delivers the images and reads every write back).

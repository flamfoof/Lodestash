# v2 — MCP asset analysis, ported from the v1 branch

> 2026-11-23, branch `v2/mcp-analysis-port` off `rewrite/v2` (4391b68; 89da374 merged in before the
> final gates). The v1 branch `mcp-asset-analysis` (worktree `asset_viewer-mcp-analysis`, tip
> 3a91d29) carries six commits on v1 `main` that are in neither `main` nor `rewrite/v2`; they were
> written against v1's Tauri commands and in-process MCP server, so they are **re-implemented** on
> v2's architecture here, with their tests as the specification — not cherry-picked. That branch is
> read only (`git show` / `git log`) and unchanged.
>
> Governing docs: [`MCP-ASSET-ANALYSIS.md`](../../MCP-ASSET-ANALYSIS.md) (workflow),
> [`ENGINE-API.md`](../../ENGINE-API.md) §2 and §8 (wire), [`MCP-AND-ENGINES.md`](../../MCP-AND-ENGINES.md)
> §2 (transport), [`DATA-MODEL.md`](../../DATA-MODEL.md) §13 (M42), ADR-0021–0030, and the two ADRs
> this brings over: [ADR-0031](../../decisions/ADR-0031-bounded-agent-evidence-and-global-vocabulary-revisions.md)
> (was the branch's ADR-0021) and [ADR-0032](../../decisions/ADR-0032-agent-destination-consent.md)
> (was its ADR-0022).

## Goal

Port each v1 feature's behaviour and tests onto v2: every agent operation declared once in
`lodestash-protocol`'s `operations!` catalog (route derived, MCP tool in the standalone
`lodestash-mcp` with no per-tool code, engine-side logic, the fail-closed boundary of ADR-0024,
the per-tool switches, `Agent` vs `Ui` audiences); catalog changes as migration M42; agent review
never sets human confirmation; traits, taxonomy categories and namespaces kept distinct; new traits
and categories only through approval (ENGINE-API §8.5). `get_vocabulary` also says which namespaces
a person may write, and the web reads it instead of keeping a copy. Proven over the real
`lodestash-mcp` binary (stdio and `--http`) against the real `/v1` router on a temp catalog. No host
is registered and no host config touched.

## Per-commit verdicts

| v1 commit | What it did on v1 | Verdict on v2 |
|---|---|---|
| `cdb341d` asset evidence and vocabulary reads | `get_asset_evidence` (one cached preview, consent-aware manifest) and `get_vocabulary` (configured policy, revisioned pages) as Tauri/REST routes and in-process MCP tools; `mcp_vocabulary_policy` in the app config | **Ported, extended.** Both are catalog operations (`Agent`, `Read`), typed answers (`AssetEvidence`, `Vocabulary`). The evidence is the fuller one `bf0c678` grew to (model views, text). The policy is the engine config's `mcp_vocabulary_policy`, read through `AppConfig::vocabulary_policy` (an unknown word is `controlled` — fail closed), and a Settings field |
| `37f3ff5` reviewed AI tag decisions (catalog) | `Catalog::apply_tag_review`: exact AI associations accepted/rejected in one transaction, receipt, history; decisions kept in the `op_log` payload | **Ported; storage changed.** Same transaction rules (`tagbatch.rs`), but each decision is a `tag_review` row (**M42**) rather than a payload `get_asset` scanned `recent_ops(200)` for: the history tail is capped and pruned, and a per-asset read of 200 parsed payloads does not scale. Undo hides an undone review's decisions (join on `op_log.undone_at`) |
| `92fe080` review attributed AI tags | `review_tags` ↔ `POST /v1/tags/review`, gated, reviewer = configured producer | **Ported.** `review_tags` (`Agent`, `Gated`) in the catalog; checks in `ops/analysis.rs`; the gate's `Parked::TagReview` |
| `bf0c678` vocabulary authoring and bounded evidence (+ its ADR-0021) | `propose_vocabulary_changes`; `write_tags` held to the vocabulary; one vocabulary revision; annotation revision covers file identity; multi-view evidence with a restricted loader; text evidence; `JobTray.svelte` rows | **Ported**, ADR → **ADR-0031**. The restricted loader is v2's existing `mesh::load_untrusted` (stricter than v1's: no sidecar at all, GLB only from its own bytes, allocation and triangle bounds) behind a new `thumb::render_model_views_from_untrusted_bytes`. The v1 Svelte tray is **superseded**: v2's tray already shows a parked job's label and `detail` |
| `67b8519` destination consent and verified spawned workflows (+ its ADR-0022) | per-host destination/modality byte profile in Settings; a spawned-desktop workflow test with a stub writer; reviews compared against their committed revision | **Split.** *Destination consent:* **deferred** — needs an MCP-card design in the prototype first (ADR-0023) and flips a default, the owner's call; brought over as **ADR-0032, status proposed**; v2 keeps ADR-0020's one switch, honoured by evidence too. *Spawned workflow:* **superseded** by `crates/lodestash-mcp/tests/analysis.rs` — the real `lodestash-mcp` binary against the real `/v1` router and engine (no stub writer; identification is a stand-in model's tags written beforehand). *Post-review revision:* **ported** (`tag_review.reviewed_revision` is the revision after the review) |
| `3a91d29` approval and dispatch at the cancel boundary | `Job::resolve_approval` / `Job::start` compare-and-swap; cancel swaps only waiting states; `HANDOFF-MCP-CLAUDE.md` | **Ported — the race exists on v2.** v2's approve read the state then set it, its deny did the same, its workers set `running` unconditionally and `cancel` read-then-set: an approval racing a denial could run work under a `cancelled` label, and a cancel landing as a worker started could label a committed write `cancelled`. Now `resolve_approval`, `start` and `cancel` are one compare-and-swap each (`jobs.rs`), approve/deny decide under the gate's lock (`gate.rs`), and every gated worker (`write_tags`, the two new ones, export, import) claims its job before working. The v1 handoff file is **superseded** by this plan and [`HANDOFF.md`](../../HANDOFF.md) |

## Decisions

- **No per-tool code in the MCP server.** The one thing evidence needed that no relay rule gave —
  images in the tool result — is a rule on the answer's *shape*: a JSON answer's top-level
  `representations` image URLs are fetched from the app and appended as image blocks
  (`attach_images`, MCP-AND-ENGINES §2). Tradeoff accepted: a field name is a convention between
  the engine and the MCP server; it is documented in both docs and tested on both sides.
- **The advertised pixels are the delivered ones.** Each evidence image is a cache file named by
  the source's stamp and the view; its URL is `get_asset_preview` with view parameters, which serves
  that file. REST and MCP clients therefore see identical bytes (tested).
- **M42 is a table, and a table needs its own repair.** `EXPECTED_COLUMNS` re-adds a missing
  *column*; a whole table cannot be re-added by `ALTER TABLE`, so `EXPECTED_TABLES` lists M42's
  `tag_review` with its `CREATE … IF NOT EXISTS` step, which the writing open re-runs and a reader
  refuses (`SchemaIncomplete: table tag_review`). M42 adds no column, so `EXPECTED_COLUMNS` is
  unchanged.
- **Stable codes from core.** `CoreError::Coded { code, kind, message }` lets the catalog refuse with
  §8.5's codes (`vocabulary_conflict`, `vocabulary_term_unknown`, `vocabulary_policy_denied`,
  `protected_assignment`, `review_target_missing`); `core_err` answers them as they are, and the
  HTTP adapter maps each to its status.
- **`write_tags`'s vocabulary revision stays optional** (the lead's review, 2026-11-23: making it
  required broke `/v1`'s agent surface, and CLAUDE.md says a breaking change takes a new
  version). The terms are always held to the policy, at the request and in the writer's
  transaction; a revision sent is enforced (`vocabulary_conflict` when stale), an absent one skips
  only that check, a blank one is `invalid_argument`. A committed request still replays from its
  receipt whatever the vocabulary is now. *Compatibility audit:* no existing tool lost or renamed
  an input, gained a required one, or changed an answer's shape — `get_asset_preview` gained
  optional view fields, `get_asset(s)` gained `tag_reviews`, Settings gained an optional
  `mcp_vocabulary_policy`, all additive. Two behaviours did change: `write_tags` now applies the
  vocabulary policy (default `extend_with_approval` refuses a term that is no applicable trait),
  and every `annotation_revision` value changed once (it now covers the file's identity) — opaque
  tokens, so a client holding an old one gets an ordinary `revision_conflict` and reads again.
- **Agent ops are the UI's too.** The tag editor reads `get_vocabulary`'s
  `writable_namespaces.person` (an `Agent` operation the UI session may call), and
  `PERSON_NAMESPACES` is gone from `web/src/features/tags/tags.ts`.

## Tasks

- [x] Core: `catalog/vocabulary.rs` (policy, guard, revision, admissibility, proposals); review and
  guarded batches in `tagbatch.rs`; annotation revision covers the file's identity; M42 +
  `EXPECTED_TABLES`; reader delegations; `CoreError::Coded`. Tests: `tests_review.rs` (the v1
  branch's `a_review_keeps_…`, `vocabulary_aliases_do_not_merge_…`, `guarded_writes_recheck_…`,
  `guarded_authoring_refuses_an_asset_trashed_…`, `source_identity_changes_…`,
  `proposals_commit_together_…`, `conflicting_changes_roll_back_…`, plus protected/missing/doubled
  targets, undo/redo, policy), `tests_lifecycle.rs` (M42 after a backup; a v42 catalog without the
  table refused by a reader and repaired).
- [x] Protocol: `dto/analysis.rs`; four operations; `get_asset_preview` takes `PreviewArgs`;
  `Settings.mcp_vocabulary_policy`; schema and web types regenerated.
- [x] Engine: `ops/analysis.rs`, `ops/evidence.rs`, `write_tags` guarded, writer ops
  (`GuardedTagBatch`, `TagReview`, `VocabularyProposal`), `tag_reviews` in agent detail, job CAS,
  tool switch re-checked at run time. Tests: `jobs.rs`
  `approval_dispatch_and_cancel_each_claim_a_job_once`; `lodestash-api/tests/analysis.rs` (six).
- [x] MCP: `attach_images`; `tests/analysis.rs` over the built binary — stdio (look, vocabulary,
  propose → approve → replay, review → approve, write → approve, independent readback through a
  reader of the catalog file, REST parity for every read), `--http` (images, refusal envelope),
  and denied-without-bytes.
- [x] Web: `writableNamespaces` resource; `refusal`/`suggestions` take the list; tests.
- [x] Docs: ENGINE-API §2/§8, MCP-AND-ENGINES, MCP-ASSET-ANALYSIS, DATA-MODEL §13, ADR-0031/0032,
  KANBAN (V2-MCP; the v1 board's S12c pointer), HANDOFF.

## As built

Everything under *Tasks*; the contract as shipped is ENGINE-API §8.2's and §8.5's *As shipped on v2*
notes. The agent surface is now 31 tools.

**Codex `enabled_tools`** for the analysis workflow, to add by hand to the owner's
`~/.codex/config.toml` under the `lodestash` server (not done here):

```toml
enabled_tools = [
  "get_server_info", "list_libraries", "search_assets", "semantic_search", "list_assets",
  "get_assets", "get_asset", "get_asset_preview", "get_asset_evidence", "list_tags",
  "get_vocabulary", "identify_asset", "get_job_status", "cancel_job",
  "propose_vocabulary_changes", "review_tags", "write_tags",
]
```

The app side still needs `agent_producer_id` set (e.g. `codex@<machine>`), `mcp_bytes_enabled` on
for evidence images (since 2026-11-23 also an agent destination with Pictures consent — ADR-0032,
[byte consent plan](2026-11-23-v2-byte-consent.md)), and the vocabulary policy as wanted (default `extend_with_approval`); the
app's own ALLOWED ACTIONS switches stay authoritative.

**Gates** (2026-11-23, after merging `rewrite/v2` 89da374): `cargo test --workspace` 983 passed,
0 failed (24 ignored); `cargo clippy --workspace --tests -D warnings` and `cargo fmt --all --check`
clean; `protocol-schema --check` and `gen-api-types --check` current; `bun run web:check` 0 errors;
vitest 751 passed; `node web/e2e/gate.mjs --app` 525 checks, 0 failed; `check-docs` 0 dead,
`check-board` 0 stale. Again after the lead's review (`write_tags`' revision optional) and merging
`rewrite/v2` 9e188b0 (bug sweep 1 — its `tagFor`, the bulk bar and the inspector's quick-add now
take the engine's namespace list too): `cargo test --workspace` 986 passed, 0 failed (24
ignored); clippy, fmt, schema and types clean; `web:check` 0 errors; vitest 769 passed; the app
gate 526 checks, 0 failed; docs 0 dead, board 0 stale.

## Not done

- **Codex registration and the ten-model pilot** — the owner's, by MCP-ASSET-ANALYSIS's
  acceptance; no host was registered and no host config edited.
- **Destination/modality byte consent** — deferred, ADR-0032.
- **A Settings control for `mcp_vocabulary_policy`** — the field is in Settings and the API; the
  MCP card does not draw it (needs the prototype first).
- **Textured evidence views** — the bounded dependency resolver ADR-0031 names.
- **The v1 plan's remaining R2–R4** (stage failures in the authoring flow, textured dependencies,
  a live checklist) were open on the v1 branch and stay open; nothing of them was ported.

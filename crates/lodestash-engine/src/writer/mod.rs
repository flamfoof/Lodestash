//! The catalog write path: **one dedicated writer thread**, fed by a channel.
//!
//! `ARCHITECTURE.md` §5: "all writes funnel through one dedicated writer (a thread owning the
//! connection, fed by a channel)" (ADR-0002). This is that thread, owned by the engine (v2 spec
//! §4.1, ADR-0021): it opens — and migrates — the catalog, and nothing else in the process opens
//! it for writing. Reads use two long-lived read-only connections opened once the engine is
//! `ready` — the operations' (`Engine::with_reader`) and the read model's.
//!
//! Callers send an [`Op`] through a [`WriterHandle`] and block on its reply. The inbox is bounded
//! and the wait is too ([`INBOX_CAPACITY`], [`REPLY_TIMEOUT`]): a writer that cannot keep up
//! answers `busy` instead of hanging its callers. Every command runs under `catch_unwind`, so a
//! panic fails that command with `internal` and the thread keeps serving (review U9).
//!
//! **Reads do not come here.** The read model holds its own read-only connection
//! ([`crate::read_sql`]; WAL makes a reader and a writer concurrent), so browsing never waits
//! behind a write.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex};

use lodestash_core::catalog::{
    AppraiseFocus, Catalog, HistoryOrigin, PackageEntryRecord, TagBatch, TagBatchItem, TagMode,
};
use lodestash_core::types::{Exclude, ExcludeKind};
use lodestash_ingest::unitypackage::{
    extract_at_offsets_with_progress, read_manifest_with_progress, EntryLocator, ExtractedAsset,
};

use crate::appraise::{AppraisePlan, Models, Scope, Stage};
use crate::config_store::ConfigStore;
use crate::engine::EngineStatus;
use crate::jobs::{JobGuard, JobRegistry, Outcome};
use crate::types::PersistBatch;

mod identify;

/// One asset the write path needs to act on, resolved from the library while its lock is held so
/// the writer thread never reaches back into it.
#[derive(Debug, Clone)]
pub struct Target {
    pub asset_id: i64,
    /// Absolute path. **Authoritative** — never recomposed from `source_root + rel_path`, which is
    /// wrong for workspace-extracted assets and can name a real, unrelated file (`app.rs:2003`).
    pub abs_path: Option<PathBuf>,
    /// Source root + the path relative to it, for the blacklist entry Remove writes.
    pub source_root: Option<PathBuf>,
    pub rel_path: String,
}

/// What the writer was asked to do. One variant per user-facing action, so the thread — not the
/// caller — owns the order of operations for anything that touches more than one thing.
pub enum Op {
    SetFavorite {
        ids: Vec<i64>,
        on: bool,
    },
    /// Mark assets **confirmed** — the human's "I checked these tags" (DATA-MODEL §8,
    /// AI-PIPELINE §6). The one status a person sets: `promote_statuses` never writes or clears it,
    /// and un-confirming recomputes the status the ingest work actually earned rather than leaving
    /// the row stale. Matters most right after a bulk AI pass, which is exactly when "which of
    /// these did I actually look at" stops being answerable any other way.
    SetConfirmed {
        ids: Vec<i64>,
        on: bool,
    },
    /// The person's retry (ADR-0028): forget the stage failures of `ids` — `None` is every
    /// asset's — for one stage or all. Their queue flags were never cleared, so the next pass
    /// takes them up again; nothing is appraised here.
    RetryStageFailures {
        ids: Option<Vec<i64>>,
        stage: Option<lodestash_core::catalog::StageKey>,
    },
    /// Keep (or un-keep) duplicate member sets — *Keep both* (M36): a group's members, or a
    /// member's pair with its keeper. Each set is what a dismissal remembers; all of them are one
    /// op, undone together.
    SetDuplicateDismissed {
        kind: String,
        sets: Vec<Vec<i64>>,
        on: bool,
    },
    /// Mute or unmute one dependency edge — UI-SPEC §13.6's **⊘ Ignore link** / **↺ restore**.
    /// A muted edge keeps its row (an ignore has to survive the next dependency scan, which
    /// re-derives the harvest wholesale) and stops resolving to anything.
    SetLinkIgnored {
        edge_id: i64,
        ignored: bool,
    },
    /// Mark a pack's extracted bytes as worth keeping (M23, UI-SPEC §15). Not `pinned`, which
    /// already means "Add to Library" — see the migration.
    SetPackKeepCached {
        package_id: i64,
        keep: bool,
    },
    /// Point a pack at a different `.unitypackage` (UI-SPEC §15 Retarget…). Only the path moves:
    /// every asset, locator and extracted byte stays, because what the rows describe has not
    /// changed — only where the bytes can be re-read from.
    RetargetPackage {
        package_id: i64,
        new_path: String,
    },
    /// Re-derive every source's availability from disk (UI-SPEC §11.1, M18).
    ///
    /// It writes `import_source.state`, so it belongs on the writer thread rather than on a read
    /// connection — and it is a `stat` per source **root**, not per asset, so it stays cheap enough
    /// to run on open and after every scan.
    RefreshSourceHealth,
    /// Undo one **export** run (FEATURES §7.1): send the files it copied out to the recycle bin,
    /// then forget it.
    ///
    /// The only removal in the app that touches files the *user* chose the location of — so it is
    /// fenced to exactly the names the run recorded, under exactly the folder it recorded, never
    /// anywhere near a library root, and only for a file still exactly as the run wrote it
    /// (ADR-0046).
    UndoExportBatch {
        batch_id: String,
        /// The Unity Asset Store cache's roots: fenced like a library root (the catalog's are read
        /// on the writer, at the moment of the delete).
        cache_roots: Vec<PathBuf>,
        /// Where a removed copy goes — Delete's bin ([`crate::recycle`]), never `remove_file`.
        bin: std::sync::Arc<dyn crate::recycle::RecycleBin>,
    },
    /// Point a source at a new root (UI-SPEC §11.1). The drive came back under a different letter,
    /// the folder moved, the library was copied to a bigger disk.
    ///
    /// A rename, not a re-scan: `asset_file.rel_path` is relative, so every row keeps its identity,
    /// tags, stars and import history. Only `import_source.root_path` and the absolute
    /// `package.package_path` under it are rewritten.
    RelinkSource {
        source_id: i64,
        new_root: std::path::PathBuf,
    },
    /// Point one asset whose file is missing at the same file where it is now (UI-SPEC §11.1
    /// "Missing files"). The engine read the file; the catalog judges again here, in the write's
    /// own transaction, and writes only the same bytes (ADR-0025). Catalog-only: no file moves.
    RelinkAsset {
        asset_id: i64,
        place: lodestash_core::catalog::RelinkPlace,
    },
    /// A folder relink (UI-SPEC §11.1 "Missing files"): every asset at its place, in one
    /// transaction, each judged again as [`Op::RelinkAsset`] is; those that may not be written
    /// stay as they are. `changed` is the number relinked.
    RelinkFolder {
        places: Vec<(i64, lodestash_core::catalog::RelinkPlace)>,
    },
    /// Soft delete / restore. Catalog-only; the file on disk is never touched (DATA-MODEL §8).
    SetTrashed {
        ids: Vec<i64>,
        trashed: bool,
    },
    /// **Remove from library** — the safe removal. Soft-deletes the row *and* blacklists the
    /// asset in its source, so the next scan does not bring it back. No file is touched.
    RemoveFromLibrary {
        targets: Vec<Target>,
    },
    /// **Delete** (ADR-0027): the files to the recycle bin `bin` — never unlinked.
    DeleteFromDisk {
        targets: Vec<Target>,
        roots: Vec<PathBuf>,
        workspace: Option<PathBuf>,
        bin: std::sync::Arc<dyn crate::recycle::RecycleBin>,
    },
    /// Reclaim the workspace folders no live asset resolves through (UI-SPEC §11.4) — what it
    /// removed goes back on `outcome` ([`crate::storage::reclaim_workspace`]).
    ///
    /// On this thread because it deletes: "what is referenced" is read and acted on in one turn
    /// no extraction can interleave with, and an engine with no catalog has no writer to run it.
    ReclaimWorkspace {
        outcome: Sender<crate::storage::ReclaimOutcome>,
    },
    /// Record a finished crawl: upsert the source and reconcile its assets (INGESTION §1).
    ///
    /// The **crawl** does not happen here. It is a disk walk that can take minutes, and the writer
    /// is a shared resource every other action queues behind — so the caller walks the disk on its
    /// own thread and sends the finished records. This is only the part that must be serialised,
    /// because it is the part that writes.
    PersistScan {
        batches: Vec<PersistBatch>,
        /// `.unitypackage`s the crawl surfaced (browse persistence, INGESTION §2): upsert a
        /// `package` row + record the manifest locators so the pack is browsable and
        /// extractable without re-scanning the archive.
        packs: Vec<DiscoveredPack>,
    },
    /// [`Op::PersistScan`] for a caller that already holds the job the scan runs under
    /// (`add_source`, `rescan_source`): the writer opens no job of its own, so the crawl and its
    /// write are one record.
    PersistScanFor {
        batches: Vec<PersistBatch>,
        packs: Vec<DiscoveredPack>,
    },
    /// Import selected `.unitypackage`s as libraries (FEATURES §5.2): upsert the folder as one
    /// source, then per pack upsert the `package` row, record its manifest locators, mint the
    /// in-pack assets and pin it — one Library per pack, indexed in place, nothing copied.
    ImportPacks {
        /// The picked folder — one source row for every selected pack (idempotent by root).
        root: String,
        packs: Vec<ImportPack>,
    },
    /// Re-read one pack (UI-SPEC §4 Unity card **↻ Sync**): record the manifest `entries` its
    /// archive holds now, re-harvest what the pack says about itself, and mint the in-pack assets
    /// that are new. Read-only on the archive and on every original; nothing is removed — entries
    /// the archive no longer has are counted (`gone`), their assets left as they are.
    SyncPack {
        package_id: i64,
        entries: Vec<PackageEntryRecord>,
    },
    /// Trait-library authoring (UI-SPEC §9, B8a): create or promote a trait — an existing tag
    /// keeps its assignments and gains first-class status.
    UpsertTrait {
        namespace: String,
        value: String,
        scope: Option<String>,
        usage_note: Option<String>,
        teach: bool,
    },
    /// Demote a trait back to a plain tag; its assignments survive (never touches `asset_tag`).
    UnpromoteTrait {
        tag_id: i64,
    },
    /// Toggle a trait's teaching flag.
    SetTraitTeach {
        tag_id: i64,
        teach: bool,
    },
    /// Set a trait's chip style — colour (CSS token or hex) + optional icon id. `None` clears.
    SetTraitStyle {
        tag_id: i64,
        color: Option<String>,
        icon: Option<String>,
    },
    /// Pause/resume watching one source (UI-SPEC §11.1). Paused sources stay cataloged.
    SetSourceWatch {
        id: i64,
        watch: bool,
    },
    /// Create a named collection (UI-SPEC §6).
    CreateCollection {
        name: String,
    },
    /// Delete a collection; memberships cascade (UI-SPEC §6).
    DeleteCollection {
        id: i64,
    },
    /// Rename a collection (UI-SPEC §6). A staging tray is refused.
    RenameCollection {
        id: i64,
        name: String,
    },
    /// Pin/unpin a `.unitypackage` as a library (FEATURES §5.4) — pinned packs surface in the
    /// sidebar's LIBRARIES facet and get the "Add all to project" affordance.
    SetPackagePinned {
        id: i64,
        pinned: bool,
    },
    /// The per-source blacklist editor (UI-SPEC §11.1): add/remove one `{kind, value}`
    /// exclusion. `kind` is `folder` or `asset` (DATA-MODEL §10).
    AddSourceExclude {
        source_id: i64,
        kind: String,
        value: String,
    },
    RemoveSourceExclude {
        source_id: i64,
        kind: String,
        value: String,
    },
    /// The Mapping tab's taxonomy switcher / authoring (UI-SPEC §9.2).
    SetActiveTaxonomy {
        id: i64,
    },
    DeleteTaxonomy {
        id: i64,
    },
    /// Create an empty taxonomy (UI-SPEC §9.2); `activate` makes it the single active one.
    CreateTaxonomy {
        name: String,
        activate: bool,
    },
    /// Add a mapping rule to a taxonomy (UI-SPEC §9.2). `match_type` is one of
    /// `MAPPING_MATCH_TYPES`; `priority` lower wins.
    AddRule {
        taxonomy_id: i64,
        category_id: i64,
        match_type: String,
        pattern: String,
        priority: i64,
    },
    /// Delete a mapping rule (UI-SPEC §9.2 row delete).
    DeleteRule {
        rule_id: i64,
    },
    /// Add a category under a parent (or the root) with its materialized path.
    AddCategory {
        taxonomy_id: i64,
        parent_id: Option<i64>,
        pref_label: String,
        path: String,
    },
    /// Run the deterministic mapping engine over one taxonomy.
    ApplyMapping {
        taxonomy_id: i64,
    },
    /// ✦ Identify all — one bounded appraise pass (embeddings → tags → promote) on the
    /// persist thread, so the catalog stays single-writer. Manual, like the egui build's
    /// Identify button (AI-PIPELINE §2); auto-identify stays a config opt-in.
    IdentifyAll,
    /// The same pass under a job its caller registered (`identify_backlog`): the pass reports
    /// through it, so the work has one record and the request did not wait for it.
    IdentifyBacklog {
        job: Arc<crate::jobs::Job>,
    },
    RenameCategory {
        id: i64,
        label: String,
    },
    DeleteCategory {
        id: i64,
    },
    /// Manual appraise kick for one asset (per-card ✦, KANBAN B11b): flags the asset for
    /// re-embed + re-tag, then runs one bounded pass so it actually happens now.
    IdentifyOne {
        asset_id: i64,
    },
    /// Targeted appraise kick for an explicit set (ENGINE-API §2 `identify_asset`): flags
    /// each, then ONE bounded pass so a bulk agent call is a single pass, not N.
    IdentifyIds {
        asset_ids: Vec<i64>,
        /// The caller's job, when it registered one (an agent's `identify_asset`): the pass
        /// reports through it instead of opening its own, so the work has one record.
        job: Option<Arc<crate::jobs::Job>>,
    },
    /// Stage/unstage assets in the current staging tray — the active project's, or the
    /// project-less one when no editor is registered (ENGINE-API §6, UI-SPEC §16.2, M20).
    ///
    /// The writer resolves the tray so no plane touches the catalog itself (ADR-0002), and both
    /// planes now resolve the *same* tray: the shell used to keep an in-memory list beside this
    /// one and the two never agreed (ADR-0010). Takes many ids because the shell stages many —
    /// `⟡ Stage all` on the bulk bar is one gesture and should be one write.
    StageAssets {
        asset_ids: Vec<i64>,
    },
    UnstageAssets {
        asset_ids: Vec<i64>,
    },
    /// Empty the tray (UI-SPEC §16.2 `clear`).
    ClearStaged,
    /// Per-pack Extract (B2b slice): unpack the archive into the workspace, then reconcile
    /// the payloads into the catalog like a crawl. Explicit and on-demand (UI-SPEC §11.6) —
    /// browsing never unpacks; `lodestash://file` answers 503 until this runs.
    ExtractPackage {
        package_id: i64,
        /// The caller's job, when it registered one (an agent's `unpack_package`): both phases —
        /// analyse and extract — report through it, and it ends with the unpack's real outcome,
        /// not when the command is accepted.
        job: Option<Arc<crate::jobs::Job>>,
        /// Only these entries (UI-SPEC §0.2 surgical extraction), by GUID; `None` is the whole
        /// pack. A selection needs the pack's locators recorded, and never stamps the pack
        /// unpacked — it is not the whole of it.
        guids: Option<Vec<String>>,
    },
    /// Switch which registered Unity editor is active (ENGINE-API §5.1, UI-SPEC §16.1).
    SetActiveProject {
        project_id: i64,
    },
    /// Register or refresh an editor and make it active (ENGINE-API §5.1). Written here rather
    /// than through the engine's own connection, which is read-only (v1 plan S11).
    RegisterProject {
        project_path: String,
        unity_version: Option<String>,
        pipeline: Option<String>,
        /// `None` leaves the stored colour / subfolder, `""` clears it (as `SetProjectPrefs`).
        color: Option<String>,
        dest_subfolder: Option<String>,
    },
    /// Durable import records for an acked request (ENGINE-API §5.3); `changed` counts the rows
    /// recorded, not the ones the dup-guard caught. The assets in `replace` take over their
    /// existing record (an overwrite, or a copy that was gone — §5.4); those in `unstage` that are
    /// in the project afterwards leave its staging tray, in the same write (UI-SPEC §16.2: the
    /// completed import clears the tray).
    RecordImports {
        project_id: i64,
        specs: Vec<lodestash_core::catalog::ImportSpec>,
        batch_id: String,
        replace: Vec<i64>,
        unstage: Vec<i64>,
    },
    /// Export history for the files an export wrote (FEATURES §7.6).
    RecordExports {
        batch_id: String,
        dest_path: String,
        /// `(asset_id, file_name, what was written)` — the fingerprint undo judges (M44).
        files: Vec<(Option<i64>, String, Option<crate::written::Fingerprint>)>,
    },
    /// Undo one import batch (UI-SPEC §16.1): send the batch's copied files that are still as it
    /// wrote them to the recycle bin and forget their import_record rows — catalog assets are
    /// never touched (ADR-0046). Runs on this thread like every catalog write (ADR-0002).
    UndoImportBatch {
        batch_id: String,
        /// The Unity Asset Store cache's roots — see [`Op::UndoExportBatch`].
        cache_roots: Vec<PathBuf>,
        /// Where a removed copy goes — see [`Op::UndoExportBatch`].
        bin: std::sync::Arc<dyn crate::recycle::RecycleBin>,
    },

    /// Undo one logged mutation (UI-SPEC §2 Ctrl/Cmd-Z, DESIGN-GUIDELINES §7 L5).
    RevertOp {
        op_id: i64,
    },
    /// Redo one undone op (UI-SPEC §2 Shift-Z): applies the op's forward payload and consumes
    /// the log row — the inverse of [`Op::RevertOp`].
    RedoOp {
        op_id: i64,
    },
    /// A project's colour and destination subfolder (M33): `None` leaves a field, `""` clears it.
    SetProjectPrefs {
        project_id: i64,
        color: Option<String>,
        dest_subfolder: Option<String>,
    },
    /// Toggle one asset's membership in a collection (UI-SPEC §6, §13.5).
    CollectionAddAsset {
        collection_id: i64,
        asset_id: i64,
    },
    CollectionRemoveAsset {
        collection_id: i64,
        asset_id: i64,
    },
    /// Bulk-bar tag edit (KANBAN B9d): add/remove one `(namespace, value)` tag on many
    /// assets. Each asset gets its own undo-log entry snapshotted before the write, so
    /// `revert_op` restores the exact prior per-source tag set.
    BulkTag {
        asset_ids: Vec<i64>,
        namespace: String,
        value: String,
        on: bool,
    },
    /// One validated, attributed tag batch (v1 plan S04/S05) — an approved agent request or a
    /// legacy agent add/remove — applied atomically with its history and receipt.
    TagBatch {
        batch: lodestash_core::catalog::TagBatch,
    },
    /// An approved agent `write_tags` batch, checked against the vocabulary in its own
    /// transaction (ENGINE-API §8.5): the revision the agent read, under the policy in force now.
    GuardedTagBatch {
        batch: lodestash_core::catalog::TagBatch,
        guard: lodestash_core::catalog::VocabularyGuard,
    },
    /// An approved agent `review_tags` review (ENGINE-API §8.5), checked the same way.
    TagReview {
        batch: lodestash_core::catalog::TagReviewBatch,
        guard: lodestash_core::catalog::VocabularyGuard,
    },
    /// An approved `propose_vocabulary_changes` proposal, with its receipt digest.
    VocabularyProposal {
        proposal: lodestash_core::catalog::VocabularyProposal,
        policy: lodestash_core::catalog::VocabularyPolicy,
        digest: String,
    },
    /// Restore the damaged catalog from the backup named `file` beside it (DATA-MODEL §13,
    /// ADR-0041). Taken only while the engine reports `catalog_damaged` — the writer then has no
    /// catalog open — and refused otherwise.
    RestoreCatalogBackup {
        file: String,
    },
    /// A scripted command — how the tests reach the writer's supervision (review U9, findings 2,
    /// 7 and 11): it can say it started, open a tray job, commit a real row, hold the writer, and
    /// then succeed, fail or panic.
    #[cfg(test)]
    Probe(Probe),
    /// One working turn of the idle lane, now, without waiting for its tick.
    #[cfg(test)]
    IdleTurn,
}

/// What an [`Op::Probe`] does, in this order.
#[cfg(test)]
#[derive(Default)]
pub struct Probe {
    /// Signalled when the writer starts running the command.
    pub started: Option<Sender<()>>,
    /// Open an `import` tray job first, the way a scan does.
    pub job: bool,
    /// Star this asset — a committed write the read model's snapshot shows.
    pub favorite: Option<i64>,
    /// Then hold the writer this long.
    pub hold: std::time::Duration,
    pub end: ProbeEnd,
}

#[cfg(test)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ProbeEnd {
    #[default]
    Ok,
    Fail,
    Panic,
}

/// What a write did, in the terms the frontend reports to the user.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct WriteResult {
    /// Rows (or files) the operation actually changed.
    pub changed: usize,
    /// Files refused by the delete fence, or paths that no longer exist.
    pub refused: usize,
    /// Files that were meant to go but could not (permissions, in use).
    pub failed: usize,
    /// Files a batch undo left on disk, records and all, because they are originals: inside a
    /// library source root or the Unity Asset Store cache (the non-destructive invariant).
    pub kept: usize,
    /// Asset ids the appraise pass just promoted to `identified` — the Identify screen's
    /// session set (UI-SPEC §3). Empty for every non-appraise op.
    pub promoted: Vec<i64>,
    /// A Delete's answer per file: deleted, refused or failed, and why (ADR-0027).
    pub outcomes: Vec<FileOutcome>,
    /// The undo-log row this write recorded, when it recorded one — what `undo` names.
    pub op_id: Option<i64>,
    /// An operation's own counts, for the ones whose answer says more than `changed`
    /// (`apply_mapping`, `sync_package`). The operation types it; `None` for every other op.
    pub report: Option<serde_json::Value>,
}

pub struct Job {
    pub op: Op,
    pub reply: Sender<Result<WriteResult, WriteError>>,
    /// Who asked — decides how the shell hears about it (ADR-0016).
    pub origin: Origin,
    /// Whether the command is still wanted. The writer claims it before running it.
    pub(crate) claim: Arc<Claim>,
}

/// Where a queued command stands between its caller and the writer (review finding 2).
///
/// A caller that stops waiting has to be able to tell "it never ran" from "it is running", and a
/// command it was told never ran must then **not run** — "busy, try again" used to be said of a
/// Delete from disk that was merely queued, and the files went minutes later. Both sides race
/// for one atomic: the writer *starts* a command (`QUEUED → STARTED`) before running it, a caller
/// whose wait ran out *withdraws* it (`QUEUED → WITHDRAWN`). Exactly one of them wins.
#[derive(Default)]
pub(crate) struct Claim(std::sync::atomic::AtomicU8);

impl Claim {
    const QUEUED: u8 = 0;
    const STARTED: u8 = 1;
    const WITHDRAWN: u8 = 2;

    fn take(&self, to: u8) -> bool {
        self.0
            .compare_exchange(Self::QUEUED, to, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    /// The writer is about to run it. `false`: its caller withdrew it — do not run it.
    fn start(&self) -> bool {
        self.take(Self::STARTED)
    }

    /// The caller has stopped waiting. `false`: the writer already started it — it will finish.
    fn withdraw(&self) -> bool {
        self.take(Self::WITHDRAWN)
    }
}

/// What the writer thread's channel carries: an external op (with its reply), or a worker
/// reporting back so the catalog half runs on the writer thread (single-writer rule).
pub(crate) enum WriterMsg {
    Op(Job),
    /// A manifest worker finished reading the archive (surgical indexing, M14) — the writer
    /// records the locators + mints in-pack assets, then spawns the extract worker.
    ManifestDone {
        job_id: u64,
        package_id: i64,
        entries: Result<Vec<PackageEntryRecord>, String>,
        cancelled: bool,
        /// The caller's job the analyse phase ran under; the extract phase adopts it.
        carry: Option<Arc<crate::jobs::Job>>,
    },
    ExtractDone {
        job_id: u64,
        package_id: i64,
        outcome: Result<Vec<ExtractedAsset>, String>,
        cancelled: bool,
        /// A selection of the pack's entries: it never stamps the pack unpacked.
        partial: bool,
    },
    /// A background embed worker finished a slice. The writer only **persists** it — the encode
    /// happened off-thread, which is the point: a four-view render plus four SigLIP passes is
    /// ~17 s per 3D model, and doing that on the writer made every user write queue behind it
    /// (a `POST /v1/stage` went from 25 ms to ~18 s the moment an embedder actually loaded).
    /// `stage` is the embed stage it was a slice of — visual or audio.
    EmbeddingsDone {
        stage: Stage,
        model_id: String,
        done: Vec<crate::appraise::ComputedEmbedding>,
    },
    /// A background tag worker finished a slice — same split, same reason: a caption is a whole
    /// VLM inference (~13 s here) and the writer only persists the result. `stage` is the tag
    /// stage it was a slice of — the generic one or the audio one.
    TagsDone {
        stage: Stage,
        producers: crate::appraise::TagProducers,
        done: Vec<crate::appraise::ComputedTags>,
    },
    /// The idle lane re-read a pack's archive for its entries' `asset.meta`s and payload heads
    /// (M40's and M43's catch-up): each entry as it says it, or why the archive could not be read.
    EntryMetaRead {
        package_id: i64,
        read: Result<Vec<identify::EntryMeta>, String>,
    },
}

/// A `.unitypackage` a crawl surfaced, with its browse-time manifest locators
/// (INGESTION.md §2) — persisted as `package` + `package_entry` rows so the pack is
/// browsable and extractable without ever re-scanning the archive.
pub struct DiscoveredPack {
    /// The source root that contained the archive (matches a `PersistBatch.root`).
    pub root: String,
    pub abs_path: String,
    pub display_name: String,
    pub entries: Vec<PackageEntryRecord>,
}

/// One `.unitypackage` the user chose to import as a library (FEATURES §5.2). Carries the
/// browse-time manifest locators so the writer records + mints without re-inflating the archive
/// (the discovery scan already read it). `publisher`/`category` come from the dialog (publisher
/// = the containing folder; category = the auto-detected badge or the user's dropdown override).
/// Built server-side in `import_packages` — it never crosses the IPC boundary, so no `Deserialize`.
pub struct ImportPack {
    pub abs_path: String,
    pub name: String,
    pub publisher: Option<String>,
    pub category: Option<String>,
    pub entries: Vec<PackageEntryRecord>,
}

/// Record what a pack says about itself: its version and licence (INGESTION §2 "Harvest
/// license/attribution") and the render pipeline it targets (DATA-MODEL §12), which is what the
/// `pipeline_mismatch` import advisory compares against (ENGINE-API §5.4).
///
/// Best-effort throughout: a pack whose archive will not open still imports, it just records
/// less. Nothing here is a guess — an unknown licence or pipeline is left NULL rather than
/// defaulted, except the one default the origin genuinely licenses (below).
fn harvest_pack_metadata(
    catalog: &Catalog,
    package_id: i64,
    abs_path: &str,
    name: &str,
    publisher: Option<&str>,
    entries: &[PackageEntryRecord],
) {
    // Names first: the pack's own name and the pathnames its manifest already recorded. Free —
    // no archive read — and it is how a pack that ships a variant per pipeline says so.
    let mut pipelines = lodestash_ingest::pipeline::from_path(name);
    for e in entries {
        if let Some(p) = e.pathname.as_deref() {
            pipelines.extend(lodestash_ingest::pipeline::from_path(p));
        }
    }

    // The archive is reopened **only** when the manifest says there is something in it to read:
    // `read_package_meta` streams until it has found its candidates, so a pack declaring none
    // would cost a full inflate to learn nothing. (The desktop wants no pack icon, which is the
    // other thing that pass reads.)
    let declares_meta = entries.iter().any(|e| {
        e.pathname
            .as_deref()
            .is_some_and(lodestash_ingest::unitypackage::is_metadata_pathname)
    });
    let meta = declares_meta
        .then(|| {
            let manifest: Vec<lodestash_ingest::unitypackage::PackageEntry> = entries
                .iter()
                .map(|e| lodestash_ingest::unitypackage::PackageEntry {
                    guid: e.guid.clone(),
                    pathname: e.pathname.clone(),
                    asset_size: e.size_bytes.map(|n| n as u64),
                    ..Default::default()
                })
                .collect();
            lodestash_ingest::unitypackage::read_package_meta(Path::new(abs_path), &manifest)
                .map_err(|e| tracing::warn!(%e, pack = %name, "pack metadata harvest failed"))
                .ok()
        })
        .flatten();
    if let Some(m) = &meta {
        pipelines.extend(m.pipeline.iter().copied());
    }

    // A pack with a publisher came out of the Asset Store cache tree, which is enough to know its
    // licence. The pack's own statement wins; the EULA only fills a silence.
    let store_pack = publisher.is_some();
    let license = meta
        .as_ref()
        .and_then(|m| m.license.clone())
        .or_else(|| store_pack.then(|| "Unity Asset Store EULA".to_string()));
    let license_url = meta
        .as_ref()
        .and_then(|m| m.license_url.clone())
        .or_else(|| store_pack.then(|| "https://unity.com/legal/as-terms".to_string()));
    let version = meta.as_ref().and_then(|m| m.version.clone());
    if let Err(e) = catalog.set_package_metadata(
        package_id,
        version.as_deref(),
        license.as_deref(),
        publisher,
        license_url.as_deref(),
    ) {
        tracing::warn!(%e, pack = %name, "pack metadata write failed");
    }
    if let Err(e) =
        catalog.set_package_pipeline(package_id, lodestash_ingest::pipeline::resolve(&pipelines))
    {
        tracing::warn!(%e, pack = %name, "pack pipeline write failed");
    }
}

/// Classify the packs already in the catalog whose `pipeline` was never determined
/// (DATA-MODEL §12). The harvest runs at import, so without this every pack indexed before it
/// existed stays unknown for good — and an advisory that can never fire for the library you
/// already have is not an advisory.
///
/// Reads only names (the pack's own and its recorded `package_entry` pathnames), which are
/// already in the catalog, so this is a tokenise over strings rather than any archive work.
/// Returns how many packs it classified.
fn backfill_package_pipelines(catalog: &Catalog) -> usize {
    let rows = match catalog.packages_needing_pipeline() {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(%e, "pipeline backfill: query failed");
            return 0;
        }
    };
    let mut written = 0usize;
    let mut current: Option<(i64, std::collections::BTreeSet<&'static str>)> = None;
    let flush = |cur: Option<(i64, std::collections::BTreeSet<&'static str>)>| {
        let Some((id, seen)) = cur else { return 0 };
        let Some(p) = lodestash_ingest::pipeline::resolve(&seen) else {
            return 0;
        };
        match catalog.set_package_pipeline(id, Some(p)) {
            Ok(()) => 1,
            Err(e) => {
                tracing::warn!(%e, package_id = id, "pipeline backfill: write failed");
                0
            }
        }
    };
    for (id, name, pathname) in rows {
        if current.as_ref().map(|(c, _)| *c) != Some(id) {
            written += flush(current.take());
            current = Some((id, lodestash_ingest::pipeline::from_path(&name)));
        }
        if let (Some((_, seen)), Some(p)) = (current.as_mut(), pathname.as_deref()) {
            seen.extend(lodestash_ingest::pipeline::from_path(p));
        }
    }
    written += flush(current.take());
    if written > 0 {
        tracing::info!(packs = written, "render pipeline backfilled");
    }
    written
}

/// How a tray job ended, from what its work returned and the count the tray reports for it.
/// Run a kick under `job` and end the job as the pass really ended: `cancelled` when its Stop
/// reached the pass (v2 P8 Task 7) — the stages stopped at their next asset, and what they had
/// stored stays.
fn kick_under(
    catalog: &mut Catalog,
    ctx: &WriterCtx,
    plan: &AppraisePlan,
    job: JobGuard,
) -> Result<WriteResult, String> {
    let result = identify::kick(catalog, ctx, plan, job.job());
    let changed = result.as_ref().map(|r| r.changed).unwrap_or(0);
    let cancelled = job.job().is_cancelled();
    job.finish(ended(&result, changed, cancelled));
    result
}

fn ended(result: &Result<WriteResult, String>, changed: usize, cancelled: bool) -> Outcome {
    Outcome::of(
        result.as_ref().map(|_| changed).map_err(Clone::clone),
        cancelled,
    )
}

/// Holds an in-flight flag up for one off-writer slice and lowers it when dropped (review
/// finding 11). The embed and tag lanes each run one slice at a time behind such a flag, and
/// only the slice's result landing on the writer used to clear it — so a worker that panicked,
/// or a thread that never started, left the lane shut for the life of the process.
struct Inflight {
    flag: Arc<AtomicBool>,
    raised: bool,
}

impl Inflight {
    fn raise(flag: &Arc<AtomicBool>) -> Self {
        flag.store(true, Ordering::Relaxed);
        Self {
            flag: flag.clone(),
            raised: true,
        }
    }

    /// The slice's result is on its way to the writer, which lowers the flag when it lands.
    fn hand_over(mut self) {
        self.raised = false;
    }
}

impl Drop for Inflight {
    fn drop(&mut self) {
        if self.raised {
            self.flag.store(false, Ordering::Relaxed);
        }
    }
}

/// Run one off-writer slice on a thread of its own: `work` computes the message for the writer
/// (`None` when there is nothing to send). The flag stays up only if a message was handed over;
/// a panic in `work`, nothing to send, or a writer that has gone all lower it.
fn spawn_slice(
    slice: Inflight,
    tx: SyncSender<WriterMsg>,
    work: impl FnOnce() -> Option<WriterMsg> + Send + 'static,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        if work().is_some_and(|msg| tx.send(msg).is_ok()) {
            slice.hand_over();
        }
    })
}

/// A pack worker's promise to report back (review finding 11).
///
/// The report is the only thing that ends the worker's job and lets the one-at-a-time extract
/// queue move, so it is made whatever happens: by [`PackReport::manifest`] /
/// [`PackReport::extract`] when the work is done, and from `Drop` — as a failure — when the
/// worker unwinds or its thread never starts. With no writer left to hear it, the job is ended
/// here instead.
struct PackReport {
    tx: SyncSender<WriterMsg>,
    job: Option<JobGuard>,
    package_id: i64,
    analysing: bool,
    /// The job is a caller's, carried through both phases: the extract phase adopts it rather
    /// than opening its own.
    carried: bool,
    /// The extraction is a selection of the pack's entries, not the whole pack.
    partial: bool,
}

impl PackReport {
    fn new(tx: &SyncSender<WriterMsg>, job: JobGuard, package_id: i64, analysing: bool) -> Self {
        Self {
            tx: tx.clone(),
            job: Some(job),
            package_id,
            analysing,
            carried: false,
            partial: false,
        }
    }

    fn partial(mut self, partial: bool) -> Self {
        self.partial = partial;
        self
    }

    fn carrying(mut self, carried: bool) -> Self {
        self.carried = carried;
        self
    }

    fn manifest(mut self, entries: Result<Vec<PackageEntryRecord>, String>, cancelled: bool) {
        if let Some(job) = self.job.take() {
            let msg = WriterMsg::ManifestDone {
                job_id: job.id(),
                package_id: self.package_id,
                entries,
                cancelled,
                carry: self.carried.then(|| job.job().clone()),
            };
            if self.tx.send(msg).is_ok() {
                job.hand_over();
            }
        }
    }

    fn extract(mut self, outcome: Result<Vec<ExtractedAsset>, String>, cancelled: bool) {
        if let Some(job) = self.job.take() {
            let msg = WriterMsg::ExtractDone {
                job_id: job.id(),
                package_id: self.package_id,
                outcome,
                cancelled,
                partial: self.partial,
            };
            if self.tx.send(msg).is_ok() {
                job.hand_over();
            }
        }
    }
}

impl Drop for PackReport {
    fn drop(&mut self) {
        let Some(job) = self.job.take() else {
            return;
        };
        let why = "the worker stopped without reporting — it panicked or never started".to_string();
        let (job_id, package_id) = (job.id(), self.package_id);
        let msg = if self.analysing {
            WriterMsg::ManifestDone {
                job_id,
                package_id,
                entries: Err(why),
                cancelled: false,
                carry: None,
            }
        } else {
            WriterMsg::ExtractDone {
                job_id,
                package_id,
                outcome: Err(why),
                cancelled: false,
                partial: self.partial,
            }
        };
        // `try_send`: this can run on the writer thread itself (a worker that failed to spawn),
        // which must not block on its own full inbox. Unsent, `job` drops and ends itself.
        if self.tx.try_send(msg).is_ok() {
            job.hand_over();
        }
    }
}

use crate::changes::{mark_committed, Stamp};
pub use crate::changes::{ChangedEvent, Changes, Origin};

/// The writer's inbox depth (v2 spec §4.1). A full inbox answers [`WriteError::Busy`] at once
/// rather than queueing a caller behind work it cannot see.
pub const INBOX_CAPACITY: usize = 1024;

/// How long a caller waits for its reply. What it is told then depends on where its command is
/// ([`Claim`]): still queued, it is withdrawn and the caller told [`WriteError::Busy`]; already
/// running, it finishes on its own and the caller is told [`WriteError::StillRunning`].
pub const REPLY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// Why a write did not happen (v2 spec §4.4 kinds, where the writer itself knows them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    /// The command ran and refused — the message is the one the caller shows. Its finer kind
    /// (`not_found`, `invalid`) arrives when the commands carry typed errors (P3).
    Failed(String),
    /// The command was decided against a view of the catalog that no longer holds, so it was
    /// refused whole and changed nothing — Delete from disk naming a file its asset has since
    /// moved away from. The message says what moved; looking again and asking again is safe.
    Conflict(String),
    /// The command **did not run and will not**: the inbox was full, or it was still queued when
    /// its caller's wait ran out and was withdrawn. Nothing was written; asking again is safe.
    Busy,
    /// The command **is running** and its caller's wait ran out. It will finish and commit on its
    /// own, so asking again would do it twice. Its result shows when it lands.
    StillRunning,
    /// The command panicked. The writer caught it and kept serving; anything it had already
    /// committed stays committed, and the catalog generation says so.
    Internal(String),
    /// There is no writer to ask: the engine did not start, or it has stopped.
    Unavailable(String),
}

impl WriteError {
    /// The stable code the API maps (`lodestash_protocol::codes`); `failed` until commands are
    /// typed. Both "not run" and "still running" are `busy` — the kind an agent is told to
    /// expect — and the message, which the code leads, says which.
    pub fn code(&self) -> &'static str {
        match self {
            WriteError::Failed(_) => "failed",
            WriteError::Conflict(_) => lodestash_protocol::codes::CONFLICT,
            WriteError::Busy | WriteError::StillRunning => lodestash_protocol::codes::BUSY,
            WriteError::Internal(_) => lodestash_protocol::codes::INTERNAL,
            WriteError::Unavailable(_) => lodestash_protocol::codes::UNAVAILABLE,
        }
    }
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // Verbatim: the old shell showed these strings to the user, and still does.
            WriteError::Failed(m) | WriteError::Unavailable(m) | WriteError::Conflict(m) => {
                f.write_str(m)
            }
            WriteError::Busy => f.write_str(
                "busy: the catalog writer is occupied and this command was not run — nothing \
                 was written; try again",
            ),
            WriteError::StillRunning => f.write_str(
                "busy: the command is still running — it will finish on its own, so do not send \
                 it again; its result shows when it lands",
            ),
            WriteError::Internal(m) => write!(
                f,
                "internal: the write failed unexpectedly ({m}); the writer is still running"
            ),
        }
    }
}

impl std::error::Error for WriteError {}

/// Handle to the writer thread. Cloneable, `Send`, holds no connection of its own.
#[derive(Clone)]
pub struct WriterHandle {
    tx: Option<SyncSender<WriterMsg>>,
    /// What every write answers when there is no writer (`tx` is `None`).
    absent: Arc<str>,
    reply_timeout: std::time::Duration,
    /// Set when the engine is dropped; the loop sees it within one idle tick and exits, closing
    /// the catalog and releasing its lock.
    stop: Arc<AtomicBool>,
}

impl WriterHandle {
    /// A handle with no writer behind it: every write answers `unavailable` with `why`.
    pub(crate) fn absent(why: impl Into<String>) -> Self {
        Self {
            tx: None,
            absent: why.into().into(),
            reply_timeout: REPLY_TIMEOUT,
            stop: Arc::new(AtomicBool::new(true)),
        }
    }

    /// Is there a writer behind this handle? `false` for an engine that did not start — every
    /// write then answers `unavailable` (`get_server_info` reports `writer: none`).
    pub fn is_available(&self) -> bool {
        self.tx.is_some()
    }

    /// Run one command and wait for it, as the person at the machine.
    pub fn run(&self, op: Op) -> Result<WriteResult, WriteError> {
        self.run_as(op, Origin::User)
    }

    /// [`WriterHandle::run`] on someone else's behalf. The agent bridge says so, and the shell then
    /// shows a pending update rather than re-reading under the user (ADR-0016).
    pub fn run_as(&self, op: Op, origin: Origin) -> Result<WriteResult, WriteError> {
        let Some(tx) = &self.tx else {
            return Err(WriteError::Unavailable(self.absent.to_string()));
        };
        let (reply, wait) = mpsc::channel();
        let claim = Arc::new(Claim::default());
        let job = Job {
            op,
            reply,
            origin,
            claim: claim.clone(),
        };
        match tx.try_send(WriterMsg::Op(job)) {
            Ok(()) => {}
            // Never queued, so it will never run.
            Err(mpsc::TrySendError::Full(_)) => return Err(WriteError::Busy),
            Err(mpsc::TrySendError::Disconnected(_)) => {
                return Err(WriteError::Unavailable(
                    "the catalog writer has stopped".into(),
                ))
            }
        }
        match wait.recv_timeout(self.reply_timeout) {
            Ok(result) => result,
            // Still queued: withdrawn, so "it was not run" stays true.
            Err(mpsc::RecvTimeoutError::Timeout) if claim.withdraw() => Err(WriteError::Busy),
            // The writer has it. It may have answered in the instant the wait ran out.
            Err(mpsc::RecvTimeoutError::Timeout) => {
                wait.try_recv().unwrap_or(Err(WriteError::StillRunning))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(WriteError::Internal(
                "the writer dropped the command without answering".into(),
            )),
        }
    }

    /// The same writer, with a shorter wait — how a test reaches the timeout.
    #[cfg(test)]
    pub(crate) fn with_reply_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.reply_timeout = timeout;
        self
    }

    /// Ask the loop to exit. It finishes the command in hand first.
    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Everything the writer thread is started with — the engine's paths and shared state
/// ([`crate::EngineConfig`]); the thread reads nothing from process-wide locations itself.
pub(crate) struct WriterSetup {
    pub db_path: PathBuf,
    pub cache_dir: Option<PathBuf>,
    pub workspace_dir: Option<PathBuf>,
    /// The engine's one config store — every read here is of the current, in-memory config.
    pub config: Arc<ConfigStore>,
    /// The catalog's `.lock` file, held for the thread's life (v2 spec §4.2).
    pub lock: std::fs::File,
    pub status: Arc<crate::engine::StatusCell>,
    pub jobs: JobRegistry,
    /// Where passes get their embedders.
    pub models: Models,
    /// Raised while an appraise pass runs (B11d).
    pub pump: Arc<AtomicBool>,
    pub appraise: Arc<crate::throughput::IdentifyShared>,
    /// Where the user is looking (UI-SPEC §3). Shared rather than sent as an op: it changes on
    /// every scroll, and a browse must never queue behind a running appraise pass.
    pub focus: Arc<Mutex<AppraiseFocus>>,
}

/// What every command and helper on the writer thread reads besides the catalog.
pub(crate) struct WriterCtx {
    db_path: PathBuf,
    tx: SyncSender<WriterMsg>,
    jobs: JobRegistry,
    models: Models,
    appraise: Arc<crate::throughput::IdentifyShared>,
    focus: Arc<Mutex<AppraiseFocus>>,
    cache_dir: Option<PathBuf>,
    workspace_dir: Option<PathBuf>,
    config: Arc<ConfigStore>,
    /// A dependency harvest has not been followed by the library's graph reconcile yet
    /// ([`crate::appraise::drain_dependencies`]).
    graph_due: AtomicBool,
    /// The engine is stopping: a long off-writer read (an archive re-read) gives up.
    stop: Arc<AtomicBool>,
}

/// How a command on the writer thread refuses. Most say why in words ([`WriteError::Failed`],
/// until P3 types them all); the ones whose callers must tell the kinds apart name theirs.
enum Refusal {
    Failed(String),
    /// [`WriteError::Conflict`].
    Conflict(String),
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Refusal::Failed(why)
    }
}

/// Run one command under `catch_unwind` (v2 spec §4.1, review U9): a panic fails that command
/// with `internal` instead of ending the thread — and with it every write for the session.
fn supervised(f: impl FnOnce() -> Result<WriteResult, Refusal>) -> Result<WriteResult, WriteError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(Refusal::Failed(e))) => Err(WriteError::Failed(e)),
        Ok(Err(Refusal::Conflict(e))) => Err(WriteError::Conflict(e)),
        Err(payload) => {
            let msg = panic_text(payload.as_ref());
            tracing::error!(%msg, "a writer command panicked; the writer keeps serving");
            Err(WriteError::Internal(msg))
        }
    }
}

/// Background work on the writer thread (a worker's result landing, the idle pass) under the same
/// supervision. `None` means it panicked; that is logged and the loop carries on.
fn guarded<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => Some(v),
        Err(payload) => {
            let msg = panic_text(payload.as_ref());
            tracing::error!(what, %msg, "writer work panicked; the writer keeps serving");
            None
        }
    }
}

fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no message".into())
}

/// The writer's channel, plus the one message the idle probe may have taken out of it.
///
/// The probe used to be `rx.recv_timeout(ZERO).is_ok()`: a receive whose message was then dropped
/// on the floor. A dropped `Op` never runs and never replies — its caller got "writer thread
/// dropped the job" for a write whose only fault was arriving at the idle boundary.
struct Inbox {
    rx: mpsc::Receiver<WriterMsg>,
    held: Option<WriterMsg>,
}

impl Inbox {
    fn next(
        &mut self,
        timeout: std::time::Duration,
    ) -> Result<WriterMsg, std::sync::mpsc::RecvTimeoutError> {
        match self.held.take() {
            Some(msg) => Ok(msg),
            None => self.rx.recv_timeout(timeout),
        }
    }

    /// Is a message waiting? One found here is held for [`Inbox::next`], never discarded.
    fn waiting(&mut self) -> bool {
        if self.held.is_none() {
            self.held = self.rx.try_recv().ok();
        }
        self.held.is_some()
    }
}

/// Spawn the writer over `setup.db_path`. The connection is opened **on the thread that owns it**,
/// never handed across, because that is the whole point of the rule — and so is the migration:
/// the engine is the only code that opens the catalog for writing (v2 spec §4.2).
pub(crate) fn spawn(setup: WriterSetup) -> WriterHandle {
    let (tx, rx) = mpsc::sync_channel::<WriterMsg>(INBOX_CAPACITY);
    let stop = Arc::new(AtomicBool::new(false));
    let handle = WriterHandle {
        tx: Some(tx.clone()),
        absent: "".into(),
        reply_timeout: REPLY_TIMEOUT,
        stop: stop.clone(),
    };
    std::thread::Builder::new()
        .name("lodestash-writer".into())
        .spawn(move || writer_main(setup, tx, rx, stop))
        .expect("writer thread spawns");
    handle
}

/// Why the catalog did not open.
enum OpenFailure {
    /// The status the shell shows — never an empty library (v2 spec §1.5).
    Failed(EngineStatus),
    /// `PRAGMA quick_check` failed: what it said. Nothing migrated or wrote the file.
    Damaged(Vec<String>),
}

/// Open (create, migrate) the catalog, reporting `Migrating` while a migration runs — after
/// `PRAGMA quick_check` has passed (DATA-MODEL §13, ADR-0041): a damaged file is neither
/// migrated, nor backed up as if it were good, nor written.
fn open_catalog(path: &Path, status: &crate::engine::StatusCell) -> Result<Catalog, OpenFailure> {
    use lodestash_core::catalog::backup::{check_integrity, Integrity};
    match check_integrity(path) {
        Ok(Integrity::Ok) => {}
        Ok(Integrity::Damaged(problems)) => return Err(OpenFailure::Damaged(problems)),
        // Not the file's damage — a lock, a permission: the open below says what it is.
        Err(e) => tracing::warn!(%e, "the catalog's integrity check could not run"),
    }
    open_checked_catalog(path, status).map_err(OpenFailure::Failed)
}

fn open_checked_catalog(
    path: &Path,
    status: &crate::engine::StatusCell,
) -> Result<Catalog, EngineStatus> {
    use lodestash_core::error::CoreError;
    let too_new = |found: u32, supported: u32| EngineStatus::Failed {
        code: "schema_too_new".into(),
        message: format!(
            "this catalog was written by a newer Lodestash (schema {found}; this build reads up to \
             {supported}). Update the app — the catalog is left untouched."
        ),
    };
    if path.exists() {
        // A read-only peek at the version, so the status can say a migration is running.
        match Catalog::open_reader(path) {
            Err(CoreError::SchemaTooOld { found, supported }) => {
                status.set(EngineStatus::Migrating {
                    from: found,
                    to: supported,
                });
            }
            Err(CoreError::SchemaTooNew { found, supported }) => {
                return Err(too_new(found, supported));
            }
            // Current, or unreadable — the writing open below says what is wrong.
            _ => {}
        }
    }
    let open_failed = |why: CoreError| EngineStatus::Failed {
        code: "catalog_open_failed".into(),
        message: format!(
            "the catalog at {} could not be opened: {why}",
            path.display()
        ),
    };
    let catalog = Catalog::open(path).map_err(|e| match e {
        CoreError::SchemaTooNew { found, supported } => too_new(found, supported),
        other => open_failed(other),
    })?;
    // The media types every asset row names. Seeded here, once, rather than by the first scan:
    // importing packs into a catalog no folder had been scanned into answered "unknown
    // media_type code", because only the scan's persist seeded them.
    catalog.seed_media_types().map_err(open_failed)?;
    Ok(catalog)
}

/// No catalog to write to: answer every command with why, until the engine stops.
fn refuse_until_stopped(inbox: &mut Inbox, stop: &AtomicBool, why: &str) {
    while !stop.load(Ordering::Relaxed) {
        match inbox.next(std::time::Duration::from_millis(250)) {
            Ok(WriterMsg::Op(job)) => {
                let _ = job
                    .reply
                    .send(Err(WriteError::Unavailable(why.to_string())));
            }
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// Report `catalog_damaged`, with the newest backup that passes the check (or none). Answers the
/// sentence the status carries.
fn report_damage(path: &Path, status: &crate::engine::StatusCell, problems: Vec<String>) -> String {
    use lodestash_core::catalog::backup::{newest_good_backup, BackupKind};
    let backup = newest_good_backup(path).map(|b| crate::engine::BackupOffer {
        file: b.file_name(),
        kind: match b.kind {
            BackupKind::Daily => "daily",
            BackupKind::Migration(_) => "migration",
        },
        taken_at: b
            .taken_at
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    });
    let message = match &backup {
        Some(b) => format!(
            "The catalog at {} failed its integrity check, so it was not opened. The newest good \
             backup is {}; restoring it moves the damaged file aside (nothing is deleted), and \
             what changed since that backup is not in it.",
            path.display(),
            b.file
        ),
        None => format!(
            "The catalog at {} failed its integrity check, so it was not opened, and there is no \
             good backup beside it. Close Lodestash and keep a copy of the file before trying \
             anything on it.",
            path.display()
        ),
    };
    status.set_damaged(
        EngineStatus::Failed {
            code: "catalog_damaged".into(),
            message: message.clone(),
        },
        crate::engine::CatalogDamage { problems, backup },
    );
    message
}

/// The catalog is damaged: answer every command with why, except the person's restore. `true`
/// once a backup is in place (the caller opens it), `false` when the engine stops first.
///
/// A restore's status moves to `Starting` **before** its answer goes: the operation waits for
/// the engine to settle once it is answered, and a settled `catalog_damaged` still in the cell
/// would end that wait at once — the person's restore answered "damaged" although it worked
/// (KANBAN R16).
fn await_restore(
    inbox: &mut Inbox,
    stop: &AtomicBool,
    path: &Path,
    status: &crate::engine::StatusCell,
    why: &str,
) -> bool {
    while !stop.load(Ordering::Relaxed) {
        match inbox.next(std::time::Duration::from_millis(250)) {
            Ok(WriterMsg::Op(Job {
                op: Op::RestoreCatalogBackup { file },
                reply,
                claim,
                ..
            })) => {
                if !claim.start() {
                    continue;
                }
                match lodestash_core::catalog::backup::restore_backup(
                    path,
                    &file,
                    std::time::SystemTime::now(),
                ) {
                    Ok(restored) => {
                        // Nothing was served from the damaged file, but a snapshot an earlier
                        // engine in this process cached under this path must not outlive it.
                        lodestash_core::catalog::forget_resident_snapshots(path);
                        tracing::warn!(
                            from = %restored.from.display(),
                            aside = %restored.damaged_aside.display(),
                            "catalog restored from a backup"
                        );
                        status.clear_damage();
                        status.set(EngineStatus::Starting);
                        let _ = reply.send(Ok(WriteResult {
                            changed: 1,
                            ..Default::default()
                        }));
                        return true;
                    }
                    Err(e) => {
                        let _ = reply.send(Err(WriteError::Failed(e.to_string())));
                    }
                }
            }
            Ok(WriterMsg::Op(job)) => {
                let _ = job
                    .reply
                    .send(Err(WriteError::Unavailable(why.to_string())));
            }
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    false
}

fn writer_main(
    setup: WriterSetup,
    writer_tx: SyncSender<WriterMsg>,
    rx: mpsc::Receiver<WriterMsg>,
    stop: Arc<AtomicBool>,
) {
    // Declared first, so it drops last: the lock is released only once the connection is closed.
    let _lock = setup.lock;
    let mut inbox = Inbox { rx, held: None };
    // Opened once and held for the thread's life: reopening per job would be a new writer each
    // time, which is the thing the rule forbids.
    let mut catalog = loop {
        match open_catalog(&setup.db_path, &setup.status) {
            Ok(c) => break c,
            Err(OpenFailure::Damaged(problems)) => {
                // The person decides (ADR-0041): the engine offers the newest good backup and
                // waits; it never restores on its own, and never writes the damaged file.
                let why = report_damage(&setup.db_path, &setup.status, problems);
                tracing::error!(%why, "writer: the catalog failed its integrity check; waiting for a restore");
                if !await_restore(&mut inbox, &stop, &setup.db_path, &setup.status, &why) {
                    return;
                }
            }
            Err(OpenFailure::Failed(failed)) => {
                let why = match &failed {
                    EngineStatus::Failed { message, .. } => message.clone(),
                    _ => "the catalog could not be opened".to_string(),
                };
                tracing::error!(%why, "writer: catalog open failed; writes will be refused");
                setup.status.set(failed);
                refuse_until_stopped(&mut inbox, &stop, &why);
                return;
            }
        }
    };
    setup.status.set(EngineStatus::Ready);

    let ctx = WriterCtx {
        db_path: setup.db_path.clone(),
        tx: writer_tx,
        jobs: setup.jobs.clone(),
        models: setup.models.clone(),
        appraise: setup.appraise.clone(),
        focus: setup.focus.clone(),
        cache_dir: setup.cache_dir.clone(),
        workspace_dir: setup.workspace_dir.clone(),
        config: setup.config.clone(),
        graph_due: AtomicBool::new(false),
        stop: stop.clone(),
    };
    let pump = setup.pump;
    let jobs = &ctx.jobs;
    let changes = jobs.changes().clone();

    // One-shot chores before the loop. Packs indexed before the harvest existed have no pipeline,
    // and only the writer thread may fix that (single-writer rule)…
    let before = Stamp::of(&catalog);
    guarded("startup backfill", || backfill_package_pipelines(&catalog));
    // …and enforce the preview cap the settings screen has always shown and never applied
    // (UI-SPEC §11.4). Startup rather than per-write: the cache grows a thumbnail at a time and a
    // check on that path would stat the whole tree on every preview.
    let display = ctx.config.get();
    if let Some(thumbs) = ctx.cache_dir.as_deref() {
        guarded("preview cache sweep", || {
            // Identity before pressure. A stale-budget proxy, an orphan staging mesh and a
            // crash-leftover `.part` are dead the moment they become so, and the cap never reaches
            // them: 359 MB against an 8 GB cap means the purge below had never once run while
            // 145 MB of that was already garbage.
            crate::storage::sweep_dead_mesh_cache(
                thumbs,
                &display.preview_quality.proxy_budget().tag(),
            );
            if display.auto_purge_preview_cache {
                crate::storage::purge_previews_over_cap(
                    thumbs,
                    u64::from(display.preview_cache_cap_gb) * 1024 * 1024 * 1024,
                );
            }
        });
    }
    mark_committed(&changes, &catalog, before, Origin::Background);

    // The backlog lane (ADR-0008, ADR-0014): what this thread does with a quiet second. It
    // resolves the embedders here when the user has automatic identification on, and again only
    // when that switch or an install changes (`IdleLane::follow_settings`, KANBAN R18).
    let mut lane = identify::IdleLane::new(&ctx);
    // Test/CI escape hatch: the backlog lane is CPU-heavy (each model render is a decimate +
    // 4-view raster), and an e2e run that launches the app dozens of times would otherwise grind
    // the machine. LODESTASH_NO_PREVIEW_DRAIN=1 skips the lane and the source watch; the grid
    // then shows type marks for models without previews.
    let drain_enabled = std::env::var("LODESTASH_NO_PREVIEW_DRAIN").is_err();
    // UI-SPEC §5: ticked packs unpack **one at a time**. An ExtractPackage op that arrives while a
    // worker is running (or already queued) waits here; each op's reply resolves to the real
    // outcome when its reconcile runs.
    let mut extract_queue: VecDeque<Job> = VecDeque::new();
    // DATA-MODEL §6 watch: live notify over the watched source roots, debounced by the ingest
    // helper. A signal means "something changed, rescan when convenient" — the rescan is the
    // incremental crawl (needs_rehash skips unchanged files), so it is cheap. Skipped under the
    // e2e escape hatch like every other idle pass.
    let mut watch = if drain_enabled && display.watch_sources {
        rebuild_watch(&catalog)
    } else {
        None
    };
    // The setting the watch above was last armed (or disarmed) under. Settings changes apply
    // while the app runs (v2 spec §4.5); this one is noticed on the idle tick.
    let mut watching = display.watch_sources;
    // The watch was just (re)armed and the watched folders have not been looked at since: the
    // next idle tick rescans them once. A watcher only reports what happens after it is armed,
    // so anything that changed between a crawl's walk and that moment would otherwise wait for
    // an unrelated later change to be noticed.
    let mut catch_up_due = false;
    // When the last command arrived, and when the daily backup is next looked at.
    let mut last_command = std::time::Instant::now();
    let mut backups = DailyBackups::new();
    // The once-a-second chores of a quiet writer (M41's catch-up), which a brisk lane's short
    // ticks must not run twenty times a second.
    let mut last_chores = std::time::Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        // A quiet second, while someone is using the app; a short tick while nobody is and the
        // backlog lane hurries (ADR-0042, `crate::pace`).
        let wait = if drain_enabled && ctx.appraise.activity.pace() == crate::pace::Pace::Brisk {
            crate::pace::BRISK_TICK
        } else {
            std::time::Duration::from_secs(1)
        };
        match inbox.next(wait) {
            Ok(WriterMsg::Op(Job {
                op,
                reply,
                origin,
                claim,
            })) => {
                last_command = std::time::Instant::now();
                // Its caller stopped waiting while it was queued and was told it had not run
                // (`WriteError::Busy`). It must not run now — least of all a delete.
                if !claim.start() {
                    tracing::info!("skipped a command its caller withdrew while it was queued");
                    continue;
                }
                #[cfg(test)]
                if matches!(op, Op::IdleTurn) {
                    let before = Stamp::of(&catalog);
                    guarded("idle pass", || lane.work(&mut catalog, &ctx, &pump));
                    pump.store(false, Ordering::Relaxed);
                    mark_committed(&changes, &catalog, before, Origin::Background);
                    let _ = reply.send(Ok(WriteResult::default()));
                    continue;
                }
                if matches!(op, Op::ExtractPackage { .. }) {
                    // Extract answers **"accepted"**, not "finished" — the unpack runs for minutes
                    // on a multi-GB pack, and its progress, outcome and cancel button live in the
                    // job tray. Both branches reply at the same point on purpose: the reply used
                    // to be sent at spawn when the queue was empty but only at *start* when it
                    // wasn't, so one command meant two different things depending on queue depth.
                    if extract_queue.is_empty() && !jobs.has_active_extract() {
                        // This turn mints the pack's in-pack rows before any worker runs, so it
                        // is marked like any other: it never was, and when the extraction then
                        // failed nothing told the read model the rows existed.
                        let before = Stamp::of(&catalog);
                        let result = supervised(|| run(&mut catalog, op, origin, &ctx));
                        mark_committed(&changes, &catalog, before, origin);
                        let _ = reply.send(result);
                    } else {
                        // A pack is unpacking (or queued) — join the queue, and say so now rather
                        // than blocking the caller until this pack's turn.
                        let _ = reply.send(Ok(WriteResult::default()));
                        extract_queue.push_back(Job {
                            op,
                            reply,
                            origin,
                            claim,
                        });
                    }
                    continue;
                }
                // Only the appraise kicks are slow enough to count as "the pump is running" —
                // everything else is a quick write the frontend already waits on synchronously.
                let appraising = matches!(
                    op,
                    Op::IdentifyAll
                        | Op::IdentifyBacklog { .. }
                        | Op::IdentifyOne { .. }
                        | Op::IdentifyIds { .. }
                );
                if appraising {
                    pump.store(true, Ordering::Relaxed);
                }
                let source_set_changed = matches!(
                    op,
                    Op::PersistScan { .. } | Op::PersistScanFor { .. } | Op::SetSourceWatch { .. }
                );
                let before = Stamp::of(&catalog);
                let result = supervised(|| run(&mut catalog, op, origin, &ctx));
                if appraising {
                    pump.store(false, Ordering::Relaxed);
                }
                // Marked whenever SQLite's counters moved — also when the command then failed or
                // panicked. A command can commit and *then* fail (a scan whose packs step errors,
                // a selection that stops half-way), and marking only on success left the read
                // model serving the snapshot from before rows that are now in the catalog. The
                // mark says "the catalog changed", not "the command succeeded": the caller
                // learns that from the reply.
                mark_committed(&changes, &catalog, before, origin);
                // A source set (or its watch flags) changed — re-arm the watch so new roots are
                // covered and unwatched ones stop firing. **Before the caller is answered:** the
                // answer used to go first, and a file dropped into a library the moment its scan
                // was reported done fell between the answer and the watch — seen by neither, and
                // not indexed until something else in that folder changed.
                if source_set_changed {
                    watching = ctx.config.read(|c| c.watch_sources);
                    watch = if drain_enabled && watching {
                        rebuild_watch(&catalog)
                    } else {
                        None
                    };
                    catch_up_due = watch.is_some();
                }
                let _ = reply.send(result);
            }
            Ok(WriterMsg::ExtractDone {
                job_id,
                package_id,
                outcome,
                cancelled,
                partial,
            }) => {
                // The payloads landed on disk off-thread; materialize them here — the catalog
                // stays single-writer. Then the next queued pack gets its worker.
                let before = Stamp::of(&catalog);
                let result = guarded("extract materialize", || {
                    // A selection is not the whole pack: it must not be recorded as one.
                    materialize_extract(
                        &mut catalog,
                        &ctx,
                        package_id,
                        outcome,
                        cancelled || partial,
                    )
                })
                .unwrap_or_else(|| Err("materializing the pack's files panicked".into()));
                let changed = result.as_ref().map(|r| r.changed).unwrap_or(0);
                jobs.finish(job_id, ended(&result, changed, cancelled));
                start_next_extract(&mut catalog, &mut extract_queue, &ctx);
                // Background: the unpack was asked for minutes ago, and its outcome is in the
                // tray — not a reason to re-read the page under the user.
                mark_committed(&changes, &catalog, before, Origin::Background);
            }
            Ok(WriterMsg::EmbeddingsDone {
                stage,
                model_id,
                done,
            }) => {
                // Cheap: N `upsert_embedding` calls, no inference. Clearing `embedding_dirty`
                // here is what lets `promote_statuses` move the asset on, so the promote runs on
                // the next idle tick.
                let before = Stamp::of(&catalog);
                guarded("embeddings store", || {
                    crate::appraise::store_embeddings(&mut catalog, &model_id, &done)
                });
                lane.landed(stage);
                // By what was written, not by the count returned: a store that panicked after
                // its first rows returns nothing, and those rows are still in the catalog.
                mark_committed(&changes, &catalog, before, Origin::Background);
            }
            Ok(WriterMsg::EntryMetaRead { package_id, read }) => {
                // A pack's archive re-read for its entries' `.meta`s (M40's catch-up): the
                // values land on the entries the read confirms; the pack is stamped done.
                let before = Stamp::of(&catalog);
                guarded("entry meta store", || {
                    lane.entry_meta_landed(&mut catalog, package_id, read)
                });
                mark_committed(&changes, &catalog, before, Origin::Background);
            }
            Ok(WriterMsg::TagsDone {
                stage,
                producers,
                done,
            }) => {
                let before = Stamp::of(&catalog);
                let key = if stage == Stage::AudioTags {
                    lodestash_core::catalog::StageKey::AudioTags
                } else {
                    lodestash_core::catalog::StageKey::Tags
                };
                let n = guarded("tags store", || {
                    crate::appraise::store_tags(&mut catalog, key, &producers, &done)
                })
                .flatten()
                .unwrap_or(0);
                lane.landed(stage);
                if n > 0 {
                    tracing::info!(tags = n, producer = %producers.tagger.0, "idle tagging slice stored");
                }
                // An empty result still finishes its assets (the queue flag clears), so the
                // catalog changed even when no tag row did.
                mark_committed(&changes, &catalog, before, Origin::Background);
            }
            Ok(WriterMsg::ManifestDone {
                job_id,
                package_id,
                entries,
                cancelled,
                carry,
            }) => {
                // The archive's manifest is read; record the locators + mint the in-pack assets
                // (surgical indexing, M14), then spawn the extract worker over the locators. The
                // op's reply was "accepted"; this phase reports through the tray.
                // `spawned` = an extract worker is now running, so *its* `ExtractDone` drains the
                // queue. Anything else — an error, or a cancel that stops after the analyze phase
                // — has to settle here, or the queue behind it never moves again.
                let before = Stamp::of(&catalog);
                let mut spawned = false;
                let result: Result<WriteResult, String> = guarded("manifest record", || {
                    let entries = entries?;
                    let minted = mint_in_pack(&mut catalog, package_id, &entries)?;
                    // Cancelled during analyze: keep the locators that were read (a partial
                    // manifest is still progress and the next run resumes from it) but do
                    // **not** roll on into the extract phase — the user asked it to stop.
                    if cancelled {
                        return Ok(WriteResult {
                            changed: minted,
                            ..Default::default()
                        });
                    }
                    let pkg = catalog
                        .list_packages()
                        .map_err(|e| e.to_string())?
                        .into_iter()
                        .find(|p| p.id == package_id)
                        .ok_or_else(|| format!("package {package_id} not found"))?;
                    let workspace_dir = ctx
                        .workspace_dir
                        .clone()
                        .ok_or_else(|| "no workspace directory configured".to_string())?;
                    spawn_extract_worker(
                        &pkg,
                        &workspace_dir,
                        &entries,
                        &ctx.tx,
                        &ctx.jobs,
                        carry.clone(),
                        false,
                    )?;
                    spawned = true;
                    Ok(WriteResult {
                        changed: minted,
                        ..Default::default()
                    })
                })
                .unwrap_or_else(|| Err("recording the pack's manifest panicked".into()));
                let changed = result.as_ref().map(|r| r.changed).unwrap_or(0);
                // A carried job goes on into the extract phase, which now owns its end.
                if !(spawned && carry.is_some()) {
                    jobs.finish(job_id, ended(&result, changed, cancelled));
                }
                if !spawned {
                    start_next_extract(&mut catalog, &mut extract_queue, &ctx);
                }
                mark_committed(&changes, &catalog, before, Origin::Background);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Quiet for a second. The backlog lane works in short slices, and only when
                // nothing is queued — a long pass would make every write wait for it (measured: a
                // 5s slice pushed a tag-create past the UI's own timeouts). A 1s slice keeps op
                // latency near a second; the queues are durable, so they converge.
                //
                // And only one tick in `IDLE_DUTY_PERIOD` (ADR-0014). Measured on the reference
                // library: an idle app — window open, nothing asked of it — burned **0.57 cores
                // continuously** while every 1 s timeout started a 1 s slice. This is an asset
                // viewer; housekeeping does not get half the machine. Op latency is unaffected:
                // a skipped tick still waits on the channel, so a user write is picked up the
                // moment it arrives (the point of 147d4b5).
                //
                // While nobody has asked the app anything for `pace::QUIET_AFTER`, the tick is
                // `pace::BRISK_TICK` and the lane works every one (ADR-0042); the first request
                // puts it back on the duty cycle, and its slices give up at their next asset.
                //
                // First M41's catch-up — a schema step's, not the backlog lane's, so it runs
                // under the e2e escape hatch too: one bounded slice of name keys per quiet second
                // until none is missing (then one empty index probe). It changes no answer (the
                // reads take the Rust path until the keys are in), so it moves no generation.
                if !inbox.waiting() && last_chores.elapsed() >= std::time::Duration::from_secs(1) {
                    last_chores = std::time::Instant::now();
                    backfill_name_keys(&mut catalog);
                }
                // The daily copy (DATA-MODEL §13, ADR-0041): at most once a day, and only once
                // nothing has been asked of the writer for a while — it holds the writer for the
                // copy (about a quarter second per 100 MB, M12).
                if !inbox.waiting() && backups.due(last_command.elapsed()) {
                    guarded("daily backup", || backups.take(&catalog));
                }
                if !drain_enabled {
                    continue;
                }
                if inbox.waiting() {
                    continue; // an op is waiting — held, and run on the next turn
                }
                // The pass is marked once, after it, by what SQLite says it wrote — so a pass
                // that panics part-way still publishes the rows it had committed (it used to mark
                // only at the end of each branch, which a panic never reached).
                let before = Stamp::of(&catalog);
                // **Watch library folders** was switched in Settings. It used to be read once,
                // when this thread started, so switching it on did nothing until a restart (or a
                // scan, which happened to re-arm the watch). Switched on, the folders are also
                // looked at once: nobody was watching while it was off.
                let wanted = ctx.config.read(|c| c.watch_sources);
                let mut catch_up = std::mem::take(&mut catch_up_due) && watch.is_some();
                if wanted != watching {
                    watching = wanted;
                    watch = if wanted {
                        rebuild_watch(&catalog)
                    } else {
                        None
                    };
                    catch_up |= watch.is_some();
                }
                guarded("idle pass", || {
                    // Watch signal (debounced upstream): rescan every watched source with the
                    // incremental crawl. The writer is idle here by construction.
                    if let Some(w) = &watch {
                        if w.rx.recv_timeout(std::time::Duration::ZERO).is_ok() || catch_up {
                            rescan_watched(&mut catalog, &ctx);
                        }
                    }
                    lane.tick(&mut catalog, &ctx, &pump);
                });
                // A panic inside the pass may have left the flag up; the next pass resets it.
                pump.store(false, Ordering::Relaxed);
                mark_committed(&changes, &catalog, before, Origin::Background);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    tracing::debug!("writer: stopped, thread exiting");
}

/// How long the writer must have been asked nothing before it takes the daily backup.
const BACKUP_QUIET: std::time::Duration = std::time::Duration::from_secs(60);

/// How often a quiet writer looks at whether the daily backup is due — a folder listing, so not
/// every second.
const BACKUP_RECHECK: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// The daily backup's schedule on the writer thread (DATA-MODEL §13, ADR-0041).
struct DailyBackups {
    next_check: std::time::Instant,
}

impl DailyBackups {
    fn new() -> Self {
        Self {
            next_check: std::time::Instant::now(),
        }
    }

    /// Time to look: the writer has been quiet for [`BACKUP_QUIET`], and it has not looked in the
    /// last [`BACKUP_RECHECK`].
    fn due(&self, quiet_for: std::time::Duration) -> bool {
        quiet_for >= BACKUP_QUIET && std::time::Instant::now() >= self.next_check
    }

    /// Take today's copy if it is due. A failure is logged and tried again at the next look: it
    /// never stops the writer.
    fn take(&mut self, catalog: &Catalog) {
        self.next_check = std::time::Instant::now() + BACKUP_RECHECK;
        match catalog.take_daily_backup(std::time::SystemTime::now()) {
            Ok(_) => {}
            Err(e) => tracing::error!(%e, "the daily catalog backup failed; trying again later"),
        }
    }
}

/// How many assets one quiet second's backfill keys (M41). Measured at 100k assets: a slice of
/// 5,000 is ~30 ms of the writer, so the 100k catch up in twenty quiet seconds and a write never
/// waits behind one long.
const NAME_KEY_SLICE: usize = 5_000;

/// One slice of M41's name-key backfill ([`Catalog::backfill_name_keys`]). A failure is logged
/// and tried again next second: until the keys are in, the Library reads take the Rust path.
pub(crate) fn backfill_name_keys(catalog: &mut Catalog) {
    match catalog.backfill_name_keys(NAME_KEY_SLICE) {
        Ok(0) => {}
        Ok(n) => tracing::debug!(n, "stored the name keys of a slice of assets (M41)"),
        Err(e) => tracing::warn!(%e, "the name-key backfill failed; it is tried again"),
    }
}

/// (Re)build the notify watch over the catalog's watched source roots (DATA-MODEL §6). `None`
/// when nothing is watchable — watching is an optimisation, so a failure degrades to manual
/// rescan rather than an error the user has to dismiss.
fn rebuild_watch(catalog: &Catalog) -> Option<lodestash_ingest::watch::RootWatcher> {
    let roots: Vec<PathBuf> = catalog
        .source_infos()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.watch_enabled)
        .map(|i| PathBuf::from(i.root_path))
        .collect();
    if roots.is_empty() {
        return None;
    }
    lodestash_ingest::watch::watch_roots(&roots, std::time::Duration::from_secs(2))
}

/// One watch-driven rescan of every watched source: the incremental crawl (unchanged files skip
/// BLAKE3 via `needs_rehash`), then the standard persist on this thread's own connection.
/// Returns whether anything actually changed, so the UI only reloads when it did.
fn rescan_watched(catalog: &mut Catalog, ctx: &WriterCtx) -> bool {
    let cfg = ctx.config.get();
    let project = cfg.last_project_name.as_deref();
    let mut changed = false;
    let mut prefab_scopes = Vec::new();
    for info in catalog.source_infos().unwrap_or_default() {
        if !info.watch_enabled {
            continue;
        }
        let root = PathBuf::from(&info.root_path);
        prefab_scopes.push(crate::appraise::PrefabScope {
            root: root.clone(),
            absent_is_empty: false,
        });
        let excludes = project
            .map(|p| cfg.source_excludes(p, &root))
            .unwrap_or_default();
        match crate::persist::rescan_source(catalog, &info.root_path, &info.name, &excludes) {
            Ok(persisted) => changed |= persisted,
            Err(e) => tracing::warn!(%e, root = %info.root_path, "watch rescan failed"),
        }
    }
    // A prefab is not an asset, so the crawl above never sees one change — yet the watch fired.
    // Re-read the watched trees' prefab evidence; only files whose revision moved are parsed.
    if crate::appraise::refresh_prefab_evidence(catalog, &prefab_scopes, false) > 0 {
        changed = true;
    }
    changed
}

/// Start the next queued `ExtractPackage`, **skipping any that fail before spawning a worker**.
///
/// The queue is drained by whichever worker reports back (`ExtractDone` / a failed `ManifestDone`),
/// so exactly one thing must be true after this returns: either a worker is running, or the queue
/// is empty. An op that returns `Ok` spawned a worker and will report back. One that returns `Err`
/// — package row gone, no workspace configured, a pack with no extractable payloads — spawned
/// **nothing**, so it can never drain the queue itself.
///
/// Popping only once was a silent, session-long death: every pack behind the failed one sat in a
/// queue nobody would ever drain again, `extract_queue.is_empty()` stayed false from then on, and
/// every later extract request took the "join the queue" branch — no job in the tray, no error.
///
/// The caller was already told "accepted" when the op was queued, so a failure here has no channel
/// to travel back on. It is recorded as a **failed job** instead: the tray is where this feature
/// reports, and a pack that silently never unpacks is the exact failure this whole path exists to
/// stop being invisible.
fn start_next_extract(catalog: &mut Catalog, queue: &mut VecDeque<Job>, ctx: &WriterCtx) {
    // Each failure is recorded as a failed job, and the registry publishes that itself. Each start
    // runs under the same supervision as any command, so a panicking one is a failed job too.
    drain_to_first_spawn(queue, &ctx.jobs, |op| {
        // A queued unpack runs when its turn comes, whoever asked for it.
        supervised(|| run(catalog, op, Origin::Background, ctx))
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
}

/// The queue invariant itself, with the writer's dependencies handed in.
///
/// Split out to be testable without a writer thread: taking `start` as a closure lets a test drive
/// the rule directly. (It was first split out because, in the desktop crate, any test that reached
/// [`run`] linked Tauri's window layer and died at load; in the engine the whole writer is
/// testable — see `tests_engine.rs`.)
///
/// Returns how many ops failed to spawn — each is recorded as a failed job, because the caller was
/// already told "accepted" when it queued and has no other way to learn.
fn drain_to_first_spawn(
    queue: &mut VecDeque<Job>,
    jobs: &JobRegistry,
    mut start: impl FnMut(Op) -> Result<(), String>,
) -> usize {
    let mut failures = 0;
    while let Some(next) = queue.pop_front() {
        let carried = match &next.op {
            Op::ExtractPackage { job, .. } => job.clone(),
            _ => None,
        };
        match start(next.op) {
            Ok(()) => return failures, // a worker is running; its report drains the rest
            Err(e) => {
                failures += 1;
                match carried {
                    // The caller's own job says why — it is the record they are polling.
                    Some(job) => job.fail(e),
                    None => {
                        // The reason is the job's error; it stays in the label too, which is
                        // all the old tray draws.
                        let h =
                            jobs.start(format!("Extract failed — {e}"), "extract-failed", false);
                        h.job.fail(e);
                    }
                }
            }
        }
    }
    failures
}

fn run(
    catalog: &mut Catalog,
    op: Op,
    origin: Origin,
    ctx: &WriterCtx,
) -> Result<WriteResult, Refusal> {
    let jobs = &ctx.jobs;
    let done: Result<WriteResult, String> = match op {
        Op::SetFavorite { ids, on } => catalog
            .set_favorite(&ids, on)
            .map(|changed| WriteResult {
                changed,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        // The person's Confirm (DATA-MODEL §8): logged for undo with only the assets it changed;
        // the un-confirm branch recomputes each row's earned status from its own state.
        Op::SetConfirmed { ids, on } => catalog
            .set_confirmed_logged(&ids, on)
            .map(|(changed, op_id)| WriteResult {
                changed,
                op_id,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::RetryStageFailures { ids, stage } => catalog
            .retry_stage_failures(ids.as_deref(), stage)
            .map(|changed| WriteResult {
                changed,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::SetDuplicateDismissed { kind, sets, on } => catalog
            .set_duplicate_dismissals(&kind, &sets, on)
            .map(|(changed, op_id)| WriteResult {
                changed,
                op_id,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::SetLinkIgnored { edge_id, ignored } => {
            let r = if ignored {
                catalog.ignore_relationship(edge_id)
            } else {
                catalog.restore_relationship(edge_id)
            };
            r.map(|did| WriteResult {
                changed: did as usize,
                ..Default::default()
            })
            .map_err(|e| e.to_string())
        }

        Op::SetPackKeepCached { package_id, keep } => catalog
            .set_package_keep_cached(package_id, keep)
            .map(|()| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::RetargetPackage {
            package_id,
            new_path,
        } => catalog
            .retarget_package(package_id, &new_path)
            .map(|()| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        // `changed` is how many sources *moved* state, so a caller can tell "nothing to see" from
        // "a drive just came back" without diffing the whole list.
        Op::RefreshSourceHealth => catalog
            .refresh_source_health()
            .map(|moved| WriteResult {
                changed: moved.len(),
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        // `changed` is the number of packs re-anchored with the root. The asset count the panel
        // promised comes from `relink_preview`, which ran before the user committed.
        // Files first, record second. A record dropped before its files would leave copies on
        // disk that nothing can name again — the same ordering `undo_import_batch` uses.
        Op::UndoExportBatch {
            batch_id,
            cache_roots,
            bin,
        } => undo_export_batch(catalog, &batch_id, &cache_roots, bin.as_ref()),

        Op::RelinkSource {
            source_id,
            new_root,
        } => catalog
            .relink_source(source_id, &new_root)
            .map(|moved| WriteResult {
                changed: moved,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        // `changed` is 1, or 2 when an untouched duplicate's row was taken over. A judgement
        // that no longer writes — the path was taken, the asset restored — is a conflict.
        Op::RelinkAsset { asset_id, place } => match catalog.relink_asset(asset_id, &place) {
            Ok(j) if j.writes() => Ok(WriteResult {
                changed: if matches!(j, lodestash_core::catalog::RelinkJudgement::Absorbs { .. }) {
                    2
                } else {
                    1
                },
                ..Default::default()
            }),
            Ok(j) => Err(format!("it was not relinked: {j:?}")),
            Err(e) => Err(e.to_string()),
        },
        Op::RelinkFolder { places } => match catalog.relink_assets(&places) {
            Ok(judged) if judged.iter().any(|j| j.writes()) => Ok(WriteResult {
                changed: judged.iter().filter(|j| j.writes()).count(),
                ..Default::default()
            }),
            Ok(_) => Err("none of the folder's files may be relinked now".to_string()),
            Err(e) => Err(e.to_string()),
        },

        // Undo (UI-SPEC §2 / DESIGN-GUIDELINES §7 L5): apply the toggle and log it for Ctrl/Cmd-Z
        // in one transaction, recording only the ids whose state changed (review B13). Logging every
        // requested id made the undo of "trash {a, b}" restore an `a` that was already in the Trash.
        Op::SetTrashed { ids, trashed } => catalog
            .set_trashed_logged(&ids, trashed)
            .map(|(changed, op_id)| WriteResult {
                changed,
                op_id,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::RemoveFromLibrary { targets } => remove_from_library(catalog, ctx, targets),

        // The one command with a typed refusal so far: a conflict, when an asset has moved since
        // the delete was confirmed.
        Op::DeleteFromDisk {
            targets,
            roots,
            workspace,
            bin,
        } => return delete_from_disk(catalog, targets, &roots, workspace.as_deref(), &*bin),

        Op::ReclaimWorkspace { outcome } => {
            let done =
                crate::storage::reclaim_on_writer(catalog, ctx.workspace_dir.as_deref(), jobs)?;
            let changed = done.removed;
            // The caller is waiting on this op's reply; a receiver that has gone changes nothing.
            let _ = outcome.send(done);
            Ok(WriteResult {
                changed,
                ..Default::default()
            })
        }

        // A scan's rows are written through this thread's own connection, like every other
        // write (it used to open a second one — review R5).
        // Browse persistence (INGESTION §2): the crawl already captured each `.unitypackage`'s
        // manifest locators — upsert the `package` row + record them, so the pack appears on
        // Unity Assets and extracts surgically without re-reading the archive.
        op @ (Op::PersistScan { .. } | Op::PersistScanFor { .. }) => {
            // `PersistScanFor`'s caller holds the job the scan runs under; this opens none.
            let (batches, packs, own_job) = match op {
                Op::PersistScan { batches, packs } => (batches, packs, true),
                Op::PersistScanFor { batches, packs } => (batches, packs, false),
                _ => unreachable!("the arm matches only the two scan commands"),
            };
            let changed = batches.iter().map(|b| b.records.len()).sum();
            let label = batches
                .first()
                .map(|b| format!("Import {}", b.name))
                .unwrap_or_else(|| "Import".to_string());
            let job = own_job.then(|| jobs.open(label, "import", false).1);
            let result = (|| {
                crate::persist::persist_scan(catalog, &batches)?;
                for pack in packs {
                    let Some(source) = catalog
                        .source_info_by_root(&pack.root)
                        .map_err(|e| e.to_string())?
                    else {
                        continue;
                    };
                    let id = catalog
                        .upsert_package(source.id, &pack.abs_path, &pack.display_name, None, None)
                        .map_err(|e| e.to_string())?;
                    catalog
                        .record_package_entries(id, &pack.entries)
                        .map_err(|e| e.to_string())?;
                    harvest_pack_metadata(
                        catalog,
                        id,
                        &pack.abs_path,
                        &pack.display_name,
                        None,
                        &pack.entries,
                    );
                }
                // A rescan that found only a prefab edited changes no asset row, so nothing
                // queued would re-read it: re-read the scanned trees' prefab evidence here.
                let scopes: Vec<_> = batches
                    .iter()
                    .map(|b| crate::appraise::PrefabScope {
                        root: PathBuf::from(&b.root),
                        absent_is_empty: false,
                    })
                    .collect();
                crate::appraise::refresh_prefab_evidence(catalog, &scopes, false);
                Ok(WriteResult {
                    changed,
                    ..Default::default()
                })
            })();
            if let Some(job) = job {
                job.finish(ended(&result, changed, false));
            }
            result
        }

        // Import-packages dialog (FEATURES §5.2): the discovery scan already read each
        // archive's manifest, so this records + mints from those locators — no second inflate.
        // One `package` row per selected pack, pinned and in-pack minted: the Library and its
        // cards exist immediately; identify runs off the drains in the background.
        Op::ImportPacks { root, packs } => {
            let label = format!("Import {} packs", packs.len());
            let (_, job) = jobs.open(label, "import", false);
            let result = (|| {
                let name = crate::config::stem_name(std::path::Path::new(&root));
                let source_id = catalog
                    .upsert_import_source(&name, &root, "folder")
                    .map_err(|e| e.to_string())?;
                let mut inserted = 0usize;
                for pack in packs {
                    // The pack's own name. This passed the *folder's* name until 2026-11-19, so
                    // every pack imported from one folder was called after the folder.
                    let id = catalog
                        .upsert_package(
                            source_id,
                            &pack.abs_path,
                            &pack.name,
                            pack.publisher.as_deref(),
                            pack.category.as_deref(),
                        )
                        .map_err(|e| e.to_string())?;
                    catalog
                        .record_package_entries(id, &pack.entries)
                        .map_err(|e| e.to_string())?;
                    harvest_pack_metadata(
                        catalog,
                        id,
                        &pack.abs_path,
                        &pack.name,
                        pack.publisher.as_deref(),
                        &pack.entries,
                    );
                    inserted += mint_in_pack(catalog, id, &pack.entries)?;
                    catalog
                        .set_package_pinned(id, true)
                        .map_err(|e| e.to_string())?;
                }
                Ok(WriteResult {
                    changed: inserted,
                    ..Default::default()
                })
            })();
            let inserted = result.as_ref().map(|r| r.changed).unwrap_or(0);
            job.finish(ended(&result, inserted, false));
            result
        }

        Op::UpsertTrait {
            namespace,
            value,
            scope,
            usage_note,
            teach,
        } => catalog
            .upsert_trait(
                &namespace,
                &value,
                scope.as_deref(),
                usage_note.as_deref(),
                teach,
            )
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::UnpromoteTrait { tag_id } => catalog
            .unpromote_trait(tag_id)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::SetTraitTeach { tag_id, teach } => catalog
            .set_trait_teach(tag_id, teach)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::SetTraitStyle {
            tag_id,
            color,
            icon,
        } => catalog
            .set_trait_style(tag_id, color.as_deref(), icon.as_deref())
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::SetSourceWatch { id, watch } => catalog
            .set_source_watch(id, watch)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        // Log the create (id + name) after the row exists so undo can delete exactly the
        // collection this op created (UI-SPEC §2 / DESIGN-GUIDELINES §7 L5).
        Op::CreateCollection { name } => {
            let id = catalog
                .create_collection(&name)
                .map_err(|e| e.to_string())?;
            let op_id = catalog
                .record_collection_create_op(id, &name)
                .map_err(|e| e.to_string())?;
            Ok(WriteResult {
                changed: 1,
                op_id: Some(op_id),
                ..Default::default()
            })
        }

        Op::RenameCollection { id, name } => catalog
            .rename_collection(id, &name)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::DeleteCollection { id } => catalog
            .delete_collection(id)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::SetPackagePinned { id, pinned } => catalog
            .set_package_pinned(id, pinned)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::AddSourceExclude {
            source_id,
            kind,
            value,
        } => {
            catalog
                .add_source_exclude(source_id, &kind, &value)
                .map_err(|e| e.to_string())?;
            sync_source_exclude_to_config(catalog, ctx, source_id, &kind, &value, true)?;
            Ok(WriteResult {
                changed: 1,
                ..Default::default()
            })
        }

        Op::RemoveSourceExclude {
            source_id,
            kind,
            value,
        } => {
            let removed = catalog
                .remove_source_exclude(source_id, &kind, &value)
                .map_err(|e| e.to_string())?;
            sync_source_exclude_to_config(catalog, ctx, source_id, &kind, &value, false)?;
            Ok(WriteResult {
                changed: usize::from(removed),
                ..Default::default()
            })
        }

        Op::SetActiveTaxonomy { id } => catalog
            .set_active_taxonomy(id)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::AddRule {
            taxonomy_id,
            category_id,
            match_type,
            pattern,
            priority,
        } => catalog
            .add_rule(taxonomy_id, category_id, &match_type, &pattern, priority)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::DeleteRule { rule_id } => catalog
            .delete_rule(rule_id)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::CreateTaxonomy { name, activate } => catalog
            .create_taxonomy(&name, activate)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::DeleteTaxonomy { id } => catalog
            .delete_taxonomy(id)
            .map(|removed| WriteResult {
                changed: removed,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::AddCategory {
            taxonomy_id,
            parent_id,
            pref_label,
            path,
        } => catalog
            .add_category(taxonomy_id, parent_id, &pref_label, &path)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::ApplyMapping { taxonomy_id } => catalog
            .apply_mapping_counted(taxonomy_id)
            .map(|run| WriteResult {
                changed: run.assigned,
                report: Some(serde_json::json!({
                    "assigned": run.assigned,
                    "pinned_kept": run.pinned_kept,
                    "unassigned": run.unassigned,
                    "rules_applied": run.rules_applied,
                    "rules_skipped": run.rules_skipped,
                })),
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::SyncPack {
            package_id,
            entries,
        } => sync_pack(catalog, package_id, &entries),

        // The kicks. Each builds a plan and runs it inline, bounded so a long pass never holds
        // every other write; what is left stays queued for the next kick or the idle lane.
        Op::IdentifyAll => {
            // ✦ Identify all: the whole library.
            let (_, job) = jobs.open("Identify all".into(), "appraise", true);
            kick_under(catalog, ctx, &AppraisePlan::kick(Scope::All, origin), job)
        }

        Op::IdentifyBacklog { job } => {
            let (_, job) = jobs.adopt(job);
            kick_under(catalog, ctx, &AppraisePlan::kick(Scope::All, origin), job)
        }

        Op::IdentifyOne { asset_id } => {
            // Per-card ✦ (B11b): the asset is flagged, and the pass reconciles the whole backlog
            // — the card the user clicked is on screen, so the focus order puts it first.
            catalog
                .mark_for_identify(asset_id)
                .map_err(|e| e.to_string())?;
            let (_, job) = jobs.open(format!("Identify asset {asset_id}"), "appraise", true);
            kick_under(catalog, ctx, &AppraisePlan::kick(Scope::All, origin), job)
        }

        Op::IdentifyIds { asset_ids, job } => {
            // ENGINE-API §2 `identify_asset`: flag an explicit set, then ONE pass confined to it,
            // so a bulk agent call is a single reconcile of what it named — not N kicks, and not
            // the front of the library's queue.
            //
            // The caller's job is adopted first, so a refusal below ends it as failed with why.
            let (_, job) = match job {
                Some(job) => jobs.adopt(job),
                None => jobs.open(
                    crate::jobs::counted("Identify", asset_ids.len(), "asset"),
                    "appraise",
                    true,
                ),
            };
            if let Err(e) = asset_ids
                .iter()
                .try_for_each(|id| catalog.mark_for_identify(*id))
            {
                let why = e.to_string();
                job.finish(crate::jobs::Outcome::Failed(why.clone()));
                return Err(why.into());
            }
            let plan = AppraisePlan::kick(Scope::Assets(asset_ids), origin);
            kick_under(catalog, ctx, &plan, job)
        }

        // Staging no longer refuses without a registered editor. It used to answer *"no active
        // project registered — register one via the Connect wizard"*, which was a reasonable rule
        // for an agent and the wrong one for a person: the shell is where picks are collected, the
        // Unity plugin does not exist yet, and so that error was the answer for **every** user.
        // The shell dodged it by keeping its own in-memory list. One tray, created on demand, is
        // what removes the reason for the second one (M20, ADR-0010).
        Op::StageAssets { asset_ids } => {
            let tray = catalog
                .ensure_active_staging_tray()
                .map_err(|e| e.to_string())?;
            // What actually joined the tray: an asset already staged is not a change.
            let mut changed = 0;
            for id in asset_ids {
                changed += usize::from(
                    catalog
                        .collection_add_asset(tray, id)
                        .map_err(|e| e.to_string())?,
                );
            }
            Ok(WriteResult {
                changed,
                ..Default::default()
            })
        }

        Op::UnstageAssets { asset_ids } => {
            // No tray means nothing was staged, so there is nothing to remove — and creating one
            // in order to remove from it would be an odd way to spend a write.
            let Some(tray) = catalog
                .active_staging_tray_id()
                .map_err(|e| e.to_string())?
            else {
                return Ok(WriteResult::default());
            };
            // What actually left: an id that was not staged is not a change.
            let mut changed = 0;
            for id in asset_ids {
                changed += usize::from(
                    catalog
                        .collection_remove_asset(tray, id)
                        .map_err(|e| e.to_string())?,
                );
            }
            Ok(WriteResult {
                changed,
                ..Default::default()
            })
        }

        Op::ClearStaged => catalog
            .clear_staging_tray()
            .map(|changed| WriteResult {
                changed,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::ExtractPackage {
            package_id,
            job,
            guids,
        } => {
            // A caller's job that is refused before any worker owns it says why.
            let refuse = |why: String| {
                if let Some(job) = &job {
                    job.fail(why.clone());
                }
                Refusal::from(why)
            };
            // Per-pack Extract (M14 surgical flow, INGESTION §2): if the manifest locators
            // aren't recorded yet (no browse persistence for this pack), a manifest worker
            // reads the archive once (progress + cancel through the tray) and the writer
            // records the locators + **mints the in-pack assets** (surgical indexing) when it
            // reports back. The extract worker then pulls only the wanted payloads with one
            // gzip skip-scan (`extract_at_offsets`) and the writer **materializes** them
            // (fills `workspace_rel`) — the rows hydrate from the workspace and render from
            // cache.
            //
            // **This command answers as soon as a worker is spawned, not when the pack is
            // unpacked.** `WriterHandle::run` waits once and drops the receiver, so the
            // `reply.send` the workers make from `ExtractDone`/`ManifestDone` always lands on a
            // dead channel and is discarded. Outcome and progress reach the user through the **job
            // tray**, which is the right home for a multi-GB unpack — but the frontend's per-row
            // spinner clears early because of it, and the reply plumbing through the workers is
            // dead weight. Tracked on the board (extract lifecycle); do not read the worker's
            // `reply` argument as a promise to the caller.
            let pkg = catalog
                .list_packages()
                .map_err(|e| refuse(e.to_string()))?
                .into_iter()
                .find(|p| p.id == package_id)
                .ok_or_else(|| refuse(format!("package {package_id} not found")))?;
            let workspace_dir = ctx
                .workspace_dir
                .clone()
                .ok_or_else(|| refuse("no workspace directory configured".to_string()))?;
            let entries = catalog
                .list_package_entries(package_id)
                .map_err(|e| refuse(e.to_string()))?;
            if let Some(guids) = &guids {
                // A selection (UI-SPEC §0.2): only entries already recorded can be chosen.
                let wanted: std::collections::HashSet<&str> =
                    guids.iter().map(String::as_str).collect();
                let chosen: Vec<PackageEntryRecord> = entries
                    .into_iter()
                    .filter(|e| wanted.contains(e.guid.as_str()))
                    .collect();
                if chosen.is_empty() {
                    return Err(refuse(format!(
                        "none of those entries is recorded for {}",
                        pkg.name
                    )));
                }
                mint_in_pack(catalog, package_id, &chosen).map_err(&refuse)?;
                spawn_extract_worker(
                    &pkg,
                    &workspace_dir,
                    &chosen,
                    &ctx.tx,
                    jobs,
                    job.clone(),
                    true,
                )
                .map_err(refuse)?;
                return Ok(WriteResult::default());
            }
            if entries.is_empty() {
                // Phase 1: the manifest is unknown — read it on a worker (a big pack must
                // inflate its whole tar.gz; never on the writer thread). The kind is
                // "extract" so the one-at-a-time queue gates the whole flow.
                let carried = job.is_some();
                let (handles, job) = match job {
                    Some(job) => jobs.adopt(job),
                    None => jobs.open(format!("Analyze {}", pkg.name), "extract", true),
                };
                // Moved into the worker: it reports back when the work is done, and by itself —
                // as a failure — if the worker unwinds or the thread below never starts.
                let report_back = PackReport::new(&ctx.tx, job, package_id, true).carrying(carried);
                let wprogress = handles.progress.expect("manifest jobs carry progress");
                let wcancel = wprogress.clone();
                let wpath = PathBuf::from(&pkg.package_path);
                let wjobs = jobs.clone();
                let spawned = std::thread::Builder::new()
                    .name("manifest-worker".into())
                    .spawn(move || {
                        // Same guarantee as the extract worker: this report is the only thing that
                        // finishes the job and lets the queue move, so a panic must not eat it.
                        let work =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                                let report_cancel = wcancel.clone();
                                let report = move |done: u64, total: u64| {
                                    wprogress.done.store(done, Ordering::Relaxed);
                                    wprogress.total.store(total, Ordering::Relaxed);
                                    wjobs.progressed();
                                    !report_cancel.is_cancelled()
                                };
                                let read = read_manifest_with_progress(&wpath, &report)
                                    .map_err(|e| e.to_string())
                                    .map(|m| {
                                        m.iter()
                                            .map(|e| PackageEntryRecord {
                                                guid: e.guid.clone(),
                                                pathname: e.pathname.clone(),
                                                tar_offset: e.asset_offset.map(|o| o as i64),
                                                size_bytes: e.asset_size.map(|s| s as i64),
                                                color_space: e
                                                    .meta
                                                    .color_space
                                                    .map(|c| c.code().to_string()),
                                                measure: e.measure,
                                            })
                                            .collect::<Vec<_>>()
                                    });
                                let cancelled = wcancel.is_cancelled();
                                // `read_manifest_with_progress` reports a cancel as an **error**, not as a
                                // partial `Ok` (`read_manifest_with_progress_reports_and_cancels` asserts
                                // exactly that) — so a `!cancelled` guard on the empty case alone was dead
                                // code, and pressing Cancel during Analyze still surfaced a raw
                                // "extraction cancelled" string as a failed job. Swallow the error here:
                                // cancelling is a decision, not a fault.
                                let outcome = if cancelled {
                                    Ok(read.unwrap_or_default())
                                } else {
                                    read.and_then(|entries| {
                                        if entries.is_empty() {
                                            Err("the pack has no manifest entries".to_string())
                                        } else {
                                            Ok(entries)
                                        }
                                    })
                                };
                                (outcome, cancelled)
                            }));
                        let (outcome, cancelled) =
                            work.unwrap_or_else(|_| {
                                (
                                Err("the manifest worker panicked — the archive is likely corrupt"
                                    .to_string()),
                                false,
                            )
                            });
                        report_back.manifest(outcome, cancelled);
                    });
                // A thread that could not start drops the closure, and with it the report —
                // which has already told the writer this job failed.
                spawned.map_err(|e| format!("the manifest worker could not start: {e}"))?;
            } else {
                // Locators already recorded (browse persistence) — mint + extract right away.
                mint_in_pack(catalog, package_id, &entries).map_err(&refuse)?;
                spawn_extract_worker(
                    &pkg,
                    &workspace_dir,
                    &entries,
                    &ctx.tx,
                    jobs,
                    job.clone(),
                    false,
                )
                .map_err(refuse)?;
            }
            Ok(WriteResult {
                changed: 0, // queued — the tray reports the real changed count
                ..Default::default()
            })
        }
        Op::RenameCategory { id, label } => catalog
            .rename_category(id, &label)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::SetActiveProject { project_id } => catalog
            .set_active_project(project_id)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::RegisterProject {
            project_path,
            unity_version,
            pipeline,
            color,
            dest_subfolder,
        } => catalog
            .register_project_with(
                &project_path,
                unity_version.as_deref(),
                pipeline.as_deref(),
                color.as_deref(),
                dest_subfolder.as_deref(),
            )
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::RecordImports {
            project_id,
            specs,
            batch_id,
            replace,
            unstage,
        } => {
            let outcomes = catalog
                .record_imports_replacing(project_id, &specs, &batch_id, &replace)
                .map_err(|e| e.to_string())?;
            // Only what is in the project now leaves the tray: a pick the editor did not report
            // stays staged, so nothing the person chose silently disappears.
            if !unstage.is_empty() {
                if let Some(tray) = catalog
                    .staging_tray_id(project_id)
                    .map_err(|e| e.to_string())?
                {
                    let landed = catalog
                        .project_import_paths(&unstage, project_id)
                        .map_err(|e| e.to_string())?;
                    for (id, _) in landed {
                        catalog
                            .collection_remove_asset(tray, id)
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
            Ok(WriteResult {
                changed: outcomes
                    .iter()
                    .filter(|o| {
                        matches!(o, lodestash_core::catalog::ImportOutcome::Recorded { .. })
                    })
                    .count(),
                ..Default::default()
            })
        }

        Op::RecordExports {
            batch_id,
            dest_path,
            files,
        } => catalog
            .record_exports(&batch_id, &dest_path, &files)
            .map(|changed| WriteResult {
                changed,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        // Batch undo runs on this thread's connection, like every other write.
        Op::UndoImportBatch {
            batch_id,
            cache_roots,
            bin,
        } => undo_import_batch(catalog, &batch_id, &cache_roots, bin.as_ref()),

        Op::DeleteCategory { id } => catalog
            .delete_category(id)
            .map(|removed| WriteResult {
                changed: removed,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        // Undo: the writer thread is the one place a revert may run — it is a catalog mutation
        // and every catalog mutation belongs here, one order (ARCHITECTURE §5).
        Op::RevertOp { op_id } => catalog
            .revert_op(op_id)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::RedoOp { op_id } => catalog
            .redo_op(op_id)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::CollectionAddAsset {
            collection_id,
            asset_id,
        } => catalog
            .collection_add_asset(collection_id, asset_id)
            .map(|added| WriteResult {
                changed: usize::from(added),
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::SetProjectPrefs {
            project_id,
            color,
            dest_subfolder,
        } => catalog
            .set_project_prefs(project_id, color.as_deref(), dest_subfolder.as_deref())
            .map(|changed| WriteResult {
                changed: changed as usize,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        Op::CollectionRemoveAsset {
            collection_id,
            asset_id,
        } => catalog
            .collection_remove_asset(collection_id, asset_id)
            .map(|_| WriteResult {
                changed: 1,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        // Bulk-bar tag edit (KANBAN B9d). Tag writes replace per **source** (`set_tags`
        // re-writes everything that source contributed), so this adds/removes the tag under
        // the `manual` source — the established source for user-set tags (set_tags docs). Each
        // asset's prior `manual` set is snapshotted into its own undo-log entry first, which
        // is exactly the payload `revert_set_tags` restores on undo.
        Op::BulkTag {
            asset_ids,
            namespace,
            value,
            on,
        } => {
            // A person's edit (v1 plan S04). An add appends to their own tags; a removal is a
            // rejection of the term across every source — the bulk bar's and the inspector's
            // "remove" mean "this is wrong" — and its undo restores each source's row exactly.
            let tag = lodestash_core::catalog::TagAssignment {
                namespace,
                value,
                confidence: None,
            };
            let mode = if on {
                TagMode::Append
            } else {
                TagMode::RejectAllSources
            };
            let items = asset_ids
                .into_iter()
                .map(|asset_id| TagBatchItem {
                    asset_id,
                    source: "manual".to_string(),
                    model_id: None,
                    mode,
                    tags: vec![tag.clone()],
                    description: None,
                    expected_revision: None,
                })
                .collect();
            catalog
                .apply_tag_batch(&TagBatch {
                    items,
                    completes_queue: false,
                    history: Some(HistoryOrigin::User),
                    receipt: None,
                })
                .map(|out| WriteResult {
                    changed: out.changed_assets.len(),
                    op_id: out.op_id,
                    ..Default::default()
                })
                .map_err(|e| e.to_string())
        }
        Op::TagBatch { batch } => catalog
            .apply_tag_batch(&batch)
            .map(|out| WriteResult {
                changed: out.changed_assets.len(),
                op_id: out.op_id,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),
        Op::GuardedTagBatch { batch, guard } => catalog
            .apply_tag_batch_guarded(&batch, Some(&guard))
            .map(|out| WriteResult {
                changed: out.changed_assets.len(),
                op_id: out.op_id,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),
        Op::TagReview { batch, guard } => catalog
            .apply_tag_review_guarded(&batch, Some(&guard))
            .map(|out| WriteResult {
                changed: out.changed_assets.len(),
                op_id: out.op_id,
                ..Default::default()
            })
            .map_err(|e| e.to_string()),
        Op::VocabularyProposal {
            proposal,
            policy,
            digest,
        } => catalog
            .apply_vocabulary_proposal(&proposal, policy, &digest)
            .map(|result| WriteResult {
                changed: result["changes"].as_array().map_or(0, Vec::len),
                ..Default::default()
            })
            .map_err(|e| e.to_string()),

        // Taken while the catalog is damaged, before any catalog is open; an open catalog passed
        // the integrity check and is not restored over.
        Op::RestoreCatalogBackup { .. } => Err(
            "the catalog is not damaged, so there is nothing to restore — a backup is brought \
             in only when the integrity check fails at start"
                .to_string(),
        ),

        // Taken by the writer loop, which has the lane; never reaches here.
        #[cfg(test)]
        Op::IdleTurn => Ok(WriteResult::default()),

        #[cfg(test)]
        Op::Probe(p) => {
            if let Some(started) = &p.started {
                let _ = started.send(());
            }
            let job = p.job.then(|| jobs.open("Probe".into(), "import", false).1);
            let mut changed = 0;
            if let Some(id) = p.favorite {
                changed = catalog
                    .set_favorite(&[id], true)
                    .map_err(|e| e.to_string())?;
            }
            std::thread::sleep(p.hold);
            let result = match p.end {
                ProbeEnd::Ok => Ok(WriteResult {
                    changed,
                    ..Default::default()
                }),
                ProbeEnd::Fail => Err("the probe failed on purpose".to_string()),
                ProbeEnd::Panic => panic!("a command panicked on purpose"),
            };
            if let Some(job) = job {
                job.finish(ended(&result, changed, false));
            }
            result
        }
    };
    done.map_err(Refusal::Failed)
}

/// What an undo kept beyond the originals (ADR-0046): carried in [`WriteResult::report`], read
/// back into `UndoneBatch`. Each kept file keeps its record, so the run stays listed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UndoKept {
    /// Changed since Lodestash wrote it: edited, or another file now at that name.
    pub changed: usize,
    /// Recorded before M44, with nothing to tell whether it changed.
    pub unverified: usize,
    /// Its volume has no recycle bin, and nothing falls back to unlinking it.
    pub no_bin: usize,
}

impl UndoKept {
    fn report(self, out: &mut WriteResult) {
        out.report = serde_json::to_value(self).ok();
    }
}

/// What became of one recorded file an undo reached.
enum Removal {
    /// In the recycle bin.
    Removed,
    /// Already gone.
    Gone,
    /// Left where it is, with its record.
    Kept,
    /// Should have gone and could not (in use, no permission, unreadable).
    Failed,
}

/// Undo's one removal (ADR-0046): the file goes to `bin` — never `remove_file` — and only when it
/// is still exactly what Lodestash wrote there. A file that changed, a record from before M44 and
/// a volume with no recycle bin keep the file, counted in `kept`.
fn remove_if_unchanged(
    abs: &Path,
    recorded: Option<&crate::written::Fingerprint>,
    bin: &dyn crate::recycle::RecycleBin,
    kept: &mut UndoKept,
) -> Removal {
    use crate::recycle::RecycleError;
    use crate::written::Verdict;
    match crate::written::judge(abs, recorded) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Removal::Gone,
        Err(e) => {
            tracing::warn!(path = %abs.display(), %e, "undo could not read a file to judge it");
            Removal::Failed
        }
        Ok(Verdict::Unrecorded) => {
            tracing::info!(path = %abs.display(), "undo kept a file recorded before its fingerprint was");
            kept.unverified += 1;
            Removal::Kept
        }
        Ok(Verdict::Changed) => {
            tracing::info!(path = %abs.display(), "undo kept a file that changed since Lodestash wrote it");
            kept.changed += 1;
            Removal::Kept
        }
        Ok(Verdict::Unchanged) => match bin.recycle(abs) {
            Ok(()) => {
                tracing::info!(path = %abs.display(), "undo moved a copy to the recycle bin");
                Removal::Removed
            }
            Err(RecycleError::NoBin(why)) => {
                tracing::info!(path = %abs.display(), %why, "undo kept a copy: its volume has no recycle bin");
                kept.no_bin += 1;
                Removal::Kept
            }
            Err(RecycleError::Failed(why)) => {
                tracing::warn!(path = %abs.display(), %why, "undo could not move a copy to the recycle bin");
                Removal::Failed
            }
        },
    }
}

/// Undo what one export run wrote, then forget the run (FEATURES §7.1).
///
/// Every file here is one **this app created**, in a folder the user pointed it at, named in the
/// record the run wrote. That is a narrower promise than it sounds, so it is enforced rather than
/// assumed — five fences, each for a way this could reach a file it has no business touching:
///
/// - `file_name` must be a **bare name**: no separators, no `..`, no absolute path. A record with a
///   path in it could otherwise walk out of the destination folder.
/// - the resolved file must sit **directly inside** the recorded `dest_path`.
/// - the destination must still pass the export sandbox — re-checked **now**, not trusted from
///   export time, because a library source may have been added over that folder since — and the
///   file, **resolved**, must not lie inside a library root or the Unity Asset Store cache
///   (`sandbox::inside_any`): a folder link must not carry the removal into one. Such a file is
///   **kept**, its record too, so the run stays listed (V2-S1).
/// - only a regular file **still exactly as the run wrote it** — its recorded length and BLAKE3
///   (M44) — is removed, and it goes to the recycle bin `bin`, never unlinked (ADR-0046). One that
///   changed, one recorded before M44, and one on a volume with no recycle bin are kept with their
///   records and counted in the report ([`UndoKept`]).
/// - a missing file counts as already-undone rather than failed.
///
/// The originals are never in scope: an export copies, so undo removes copies. The library is not
/// touched, and no asset row changes — the non-destructive invariant covers this the same way it
/// covers everything else.
fn undo_export_batch(
    catalog: &mut Catalog,
    batch_id: &str,
    cache_roots: &[PathBuf],
    bin: &dyn crate::recycle::RecycleBin,
) -> Result<WriteResult, String> {
    let files = catalog
        .export_batch_written(batch_id)
        .map_err(|e| e.to_string())?;
    if files.is_empty() {
        return Err("that export is no longer in the history".into());
    }
    // The sandbox is only a fence while the roots are known. With none it admits every folder,
    // so a roots query that fails refuses the undo instead of running it unfenced.
    let roots = catalog.source_roots().map_err(|e| {
        format!("the library's source roots could not be read ({e}) — nothing was undone")
    })?;

    let originals = crate::sandbox::originals(roots.clone(), cache_roots);

    let mut removed = 0usize;
    let mut refused = 0usize;
    let mut failed = 0usize;
    let mut kept: Vec<(String, String)> = Vec::new();
    let mut originals_kept = 0usize;
    let mut also_kept = UndoKept::default();
    for file in &files {
        let (dest_path, file_name) = &file.place;
        let bare = Path::new(file_name);
        let named_once = bare.components().count() == 1
            && !file_name.contains('/')
            && !file_name.contains('\\')
            && bare
                .file_name()
                .map(|f| f == bare.as_os_str())
                .unwrap_or(false);
        if !named_once {
            refused += 1;
            continue;
        }
        // The sandbox as it stands *now*: a folder that was legal to export into may since have
        // been added as a library source, and deleting inside one is what the invariant forbids.
        let dest = match crate::sandbox::check_dest(dest_path, &roots) {
            Ok(dest) => dest,
            Err(crate::sandbox::SandboxError::InsideLibrary) => {
                kept.push(file.place.clone());
                originals_kept += 1;
                continue;
            }
            Err(_) => {
                refused += 1;
                continue;
            }
        };
        let abs = dest.join(bare);
        if !abs.starts_with(&dest) {
            refused += 1;
            continue;
        }
        // Resolved, so a link cannot carry the removal into a library root or the cache.
        let abs = match dest.canonicalize() {
            Ok(real) => real.join(bare),
            // The folder is gone, so the copy is: what undo wanted.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                removed += 1;
                continue;
            }
            Err(_) => {
                failed += 1;
                continue;
            }
        };
        if crate::sandbox::inside_any(&abs, &originals) {
            tracing::info!(path = %abs.display(), "export undo kept a file inside a library root or the Asset Store cache");
            kept.push(file.place.clone());
            originals_kept += 1;
            continue;
        }
        if std::fs::symlink_metadata(&abs).is_ok_and(|m| m.is_dir()) {
            refused += 1;
            continue;
        }
        match remove_if_unchanged(&abs, file.written.as_ref(), bin, &mut also_kept) {
            // Already gone is the outcome undo wanted, not an error.
            Removal::Removed | Removal::Gone => removed += 1,
            Removal::Kept => kept.push(file.place.clone()),
            Removal::Failed => failed += 1,
        }
    }

    // Forgotten only once the files are dealt with. A run left half-done keeps its record, so the
    // user can see it and try again rather than losing track of the copies still out there. A
    // kept file keeps its record: it is still there, and the run stays listed.
    if failed == 0 {
        catalog
            .forget_export_batch(batch_id, &kept)
            .map_err(|e| e.to_string())?;
    }
    let mut out = WriteResult {
        changed: removed,
        failed,
        refused,
        kept: originals_kept,
        ..Default::default()
    };
    also_kept.report(&mut out);
    Ok(out)
}

/// What batch undo — or an import's overwrite (ENGINE-API §5.4) — may do about one recorded
/// import file.
pub(crate) enum ProjectFile {
    /// Delete (or replace) this — it resolves inside the project.
    Delete(PathBuf),
    /// Already gone: nothing to delete, and not a failure.
    Gone,
    /// Not a path inside the project. Never touched.
    Refused,
}

/// Fence one import record to its project (review finding 3): `dest_path` must be a plain relative
/// path, and the folder it names must **resolve** inside `project_root`.
///
/// The old fence asked `Path::is_absolute`, which on Windows is false for a root-relative
/// (`\Users\x`) or drive-relative (`C:f`) path — and `Path::join` then discards the base, so the
/// delete landed wherever the record pointed. Resolving the parent also stops a link inside the
/// project from carrying the delete out of it.
pub(crate) fn project_file(project_root: &Path, dest_path: &str) -> ProjectFile {
    if !lodestash_core::types::is_plain_relative_path(dest_path) {
        return ProjectFile::Refused;
    }
    // Component by component: `project_root` is canonical, and on Windows a canonical (`\\?\`)
    // path does not treat `/` as a separator, so a plain `join("Assets/x.png")` would name a
    // file that cannot exist.
    let mut abs = project_root.to_path_buf();
    for part in dest_path.split(['/', '\\']) {
        abs.push(part);
    }
    let (Some(parent), Some(name)) = (abs.parent(), abs.file_name()) else {
        return ProjectFile::Refused;
    };
    if !abs.starts_with(project_root) {
        return ProjectFile::Refused;
    }
    match parent.canonicalize() {
        Ok(real_parent) if real_parent.starts_with(project_root) => {
            ProjectFile::Delete(real_parent.join(name))
        }
        Ok(_) => ProjectFile::Refused,
        // The folder it was copied into is gone, so the file is.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ProjectFile::Gone,
        Err(_) => ProjectFile::Refused,
    }
}

/// Undo one import batch (UI-SPEC §16.1; ENGINE-API §2 `undo_import`): send the files it copied
/// into the project to the recycle bin, then forget their records — catalog assets are never
/// touched. Each file is fenced three times: to the project ([`project_file`]); away from every
/// original — a file that resolves inside a library source root (one registered over the
/// project's own `Assets/`, say) or the Unity Asset Store cache is **kept**, with its `.meta` and
/// its record, and counted in `kept` (V2-S1; the fence overwrite holds to in `Engine::standing`);
/// and to what the import wrote — only a regular file with its recorded length and BLAKE3 (M44)
/// goes, to `bin`, never unlinked, its `.meta` after it (ADR-0046). A file the person changed, one
/// recorded before M44 and one on a volume with no recycle bin are kept, `.meta` and record with
/// them, and counted in the report ([`UndoKept`]). Roots that cannot be read refuse the whole
/// undo. Runs on the writer thread, over the writer's connection.
fn undo_import_batch(
    catalog: &Catalog,
    batch_id: &str,
    cache_roots: &[PathBuf],
    bin: &dyn crate::recycle::RecycleBin,
) -> Result<WriteResult, String> {
    // Through the writer's own connection: this used to open a raw one, without the catalog's
    // pragmas or busy timeout (review R5).
    let files = catalog
        .import_batch_written(batch_id)
        .map_err(|e| e.to_string())?;
    // Read now, on the writer: a library added over the project since the import counts. With no
    // roots the fence admits everything, so an unreadable list refuses the undo whole.
    let roots = catalog.source_roots().map_err(|e| {
        format!("the library's source roots could not be read ({e}) — nothing was undone")
    })?;
    let originals = crate::sandbox::originals(roots, cache_roots);

    // Deal with the copied files first, while the paths are still known — the records go only
    // after the files, and only when none is left behind. A missing file counts as refused
    // (already gone), an error as failed.
    let mut failed = 0usize;
    let mut refused = 0usize;
    // Files this undo removed — what `UndoneBatch.changed` says (designs 9 B2): it used to be the
    // records forgotten, which counts a file already gone twice and one removed in a half-finished
    // undo not at all.
    let mut removed = 0usize;
    let mut kept: Vec<(String, String)> = Vec::new();
    let mut originals_kept = 0usize;
    let mut also_kept = UndoKept::default();
    // Each project root resolved once. A root that does not resolve — the project moved, its
    // drive is unplugged — gives nothing to judge a path against: the undo is refused whole and
    // its records kept, rather than every file counted "already gone" and the batch forgotten.
    let mut roots: std::collections::HashMap<&str, PathBuf> = std::collections::HashMap::new();
    for file in &files {
        let project_path = file.place.0.as_str();
        if !roots.contains_key(project_path) {
            let real = Path::new(project_path).canonicalize().map_err(|e| {
                format!(
                    "the project folder {project_path} is not available ({e}) — nothing was undone"
                )
            })?;
            roots.insert(project_path, real);
        }
    }
    for file in &files {
        let (project_path, dest_path) = &file.place;
        match project_file(&roots[project_path.as_str()], dest_path) {
            ProjectFile::Refused => {
                tracing::warn!(%project_path, %dest_path, "import undo refused a path outside the project");
                refused += 1;
            }
            ProjectFile::Gone => refused += 1,
            // Already gone is nothing to keep: its record goes like any other.
            ProjectFile::Delete(abs)
                if std::fs::symlink_metadata(&abs)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                refused += 1
            }
            ProjectFile::Delete(abs) if crate::sandbox::inside_any(&abs, &originals) => {
                tracing::info!(path = %abs.display(), "import undo kept a file inside a library root or the Asset Store cache");
                kept.push(file.place.clone());
                originals_kept += 1;
            }
            ProjectFile::Delete(abs) => {
                match remove_if_unchanged(&abs, file.written.as_ref(), bin, &mut also_kept) {
                    Removal::Removed => {
                        removed += 1;
                        // Unity's import sidecar follows its file — leaving it would half-undo
                        // the import. To the same bin; one that will not go is only logged.
                        let meta = PathBuf::from(format!("{}.meta", abs.display()));
                        if std::fs::symlink_metadata(&meta).is_ok_and(|m| m.is_file()) {
                            if let Err(why) = bin.recycle(&meta) {
                                tracing::warn!(path = %meta.display(), ?why, "import undo left a .meta behind");
                            }
                        }
                    }
                    Removal::Gone => refused += 1,
                    Removal::Kept => kept.push(file.place.clone()),
                    Removal::Failed => failed += 1,
                }
            }
        }
    }

    // Forgotten only once the files are dealt with, like an export's: a batch left half-done
    // keeps its records, so it stays listed and can be undone again. A kept file keeps its record
    // too: its copy is still in the project, which the dup-guard must go on seeing.
    if failed == 0 {
        catalog
            .forget_import_batch(batch_id, &kept)
            .map_err(|e| e.to_string())?;
    }
    let mut out = WriteResult {
        changed: removed,
        failed,
        refused,
        kept: originals_kept,
        ..Default::default()
    };
    also_kept.report(&mut out);
    Ok(out)
}

/// Mint a pack's in-pack assets (M14 surgical indexing): classify the recorded locators by
/// extension and create an `asset` + `asset_file` per classifiable entry, `package_entry_id`
/// set, `workspace_rel` NULL — the bytes still live inside the archive, so identify/preview
/// pull them one at a time through the ladder and nothing is materialized yet.
fn mint_in_pack(
    catalog: &mut Catalog,
    package_id: i64,
    entries: &[PackageEntryRecord],
) -> Result<usize, String> {
    let classified = crate::persist::classify_in_pack_entries(entries);
    let stats = catalog
        .mint_in_pack_assets(package_id, &classified)
        .map_err(|e| e.to_string())?;
    Ok(stats.inserted)
}

/// [`Op::SyncPack`]: upsert the locators, re-harvest the pack's own statement, mint what is new.
fn sync_pack(
    catalog: &mut Catalog,
    package_id: i64,
    entries: &[PackageEntryRecord],
) -> Result<WriteResult, String> {
    let pkg = catalog
        .list_packages()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| p.id == package_id)
        .ok_or_else(|| format!("package {package_id} not found"))?;
    let now: std::collections::HashSet<&str> = entries.iter().map(|e| e.guid.as_str()).collect();
    let gone: Vec<String> = catalog
        .list_package_entries(package_id)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|e| !now.contains(e.guid.as_str()))
        .map(|e| e.guid)
        .collect();
    catalog
        .record_package_entries(package_id, entries)
        .map_err(|e| e.to_string())?;
    // An entry the archive no longer holds keeps its row, but not its locator: the old offset now
    // lands in some other entry's bytes, and an extraction through it would place them.
    catalog
        .clear_entry_locators(package_id, &gone)
        .map_err(|e| e.to_string())?;
    let gone = gone.len();
    harvest_pack_metadata(
        catalog,
        package_id,
        &pkg.package_path,
        &pkg.name,
        pkg.publisher.as_deref(),
        entries,
    );
    let added = mint_in_pack(catalog, package_id, entries)?;
    Ok(WriteResult {
        changed: added,
        // The operation's typed job result (`sync_package` → `PackSynced`, ENGINE-API §2).
        report: serde_json::to_value(lodestash_protocol::dto::PackSynced {
            entries: entries.len(),
            added,
            gone,
        })
        .ok(),
        ..Default::default()
    })
}

/// Spawn the extract worker for one pack (INGESTION §2 surgical extraction): pull **only** the
/// payloads whose locators are recorded, with one gzip skip-scan over the archive, into the
/// workspace. Progress + cooperative cancel ride the job tray; the writer materializes the
/// results when the worker reports back (WriterMsg::ExtractDone).
fn spawn_extract_worker(
    pkg: &lodestash_core::catalog::PackageListing,
    workspace_dir: &Path,
    entries: &[PackageEntryRecord],
    tx: &SyncSender<WriterMsg>,
    jobs: &JobRegistry,
    carry: Option<Arc<crate::jobs::Job>>,
    partial: bool,
) -> Result<(), String> {
    let wanted: Vec<EntryLocator> = entries
        .iter()
        .filter_map(|e| {
            Some(EntryLocator {
                guid: e.guid.clone(),
                pathname: e.pathname.clone(),
                offset: e.tar_offset? as u64,
                size: e.size_bytes? as u64,
            })
        })
        .collect();
    if wanted.is_empty() {
        return Err("the pack has no extractable payloads".to_string());
    }
    let (handles, job) = match carry {
        Some(job) => jobs.adopt(job),
        None => jobs.open(format!("Extract {}", pkg.name), "extract", true),
    };
    // Moved into the worker: it reports back when the work is done, and by itself — as a
    // failure — if the worker unwinds or the thread below never starts.
    let report_back = PackReport::new(tx, job, pkg.id, false).partial(partial);
    let wprogress = handles.progress.expect("extract jobs carry progress");
    let wcancel = wprogress.clone();
    let wpath = PathBuf::from(&pkg.package_path);
    let wworkspace = workspace_dir.to_path_buf();
    let wjobs = jobs.clone();
    std::thread::Builder::new()
        .name("extract-worker".into())
        .spawn(move || {
            // The report below is the **only** thing that runs `jobs.finish` and drains the
            // queue. A panic in the gzip/tar path (corrupt archive) would unwind a detached
            // thread, the report would never be made, `has_active_extract()` would stay true
            // forever, and every later extract would join a queue nobody drains — the same
            // session-long jam `start_next_extract` fixes for the error path, by a different road.
            let work = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let report_cancel = wcancel.clone();
                let report = move |done: u64, total: u64| {
                    wprogress.done.store(done, Ordering::Relaxed);
                    wprogress.total.store(total, Ordering::Relaxed);
                    wjobs.progressed();
                    !report_cancel.is_cancelled()
                };
                let placed = extract_at_offsets_with_progress(&wpath, &wworkspace, wanted, &report)
                    .map_err(|e| e.to_string());
                let cancelled = wcancel.is_cancelled();
                // "Extracted nothing" is a failure — unless the user cancelled before the first
                // payload landed, which is a cancel, not a fault, and must not surface as an error
                // toast for pressing Cancel.
                let outcome = placed.and_then(|a| {
                    if a.is_empty() && !cancelled {
                        Err("the pack extracted no assets".to_string())
                    } else {
                        Ok(a)
                    }
                });
                (outcome, cancelled)
            }));
            let (outcome, cancelled) = work.unwrap_or_else(|_| {
                (
                    Err("the extract worker panicked — the archive is likely corrupt".to_string()),
                    false,
                )
            });
            report_back.extract(outcome, cancelled);
        })
        // A thread that could not start drops the closure, and with it the report — which has
        // already told the writer this job failed.
        .map_err(|e| format!("the extract worker could not start: {e}"))?;
    Ok(())
}

/// Materialize an extract worker's payloads (M14): fill `workspace_rel` on the minted rows
/// whose `package_entry.pathname` matched, then record the unpack. The rows hydrate from the
/// workspace from here on (extracted → in-pack → on-disk ladder, DATA-MODEL §7).
fn materialize_extract(
    catalog: &mut Catalog,
    ctx: &WriterCtx,
    package_id: i64,
    outcome: Result<Vec<ExtractedAsset>, String>,
    cancelled: bool,
) -> Result<WriteResult, String> {
    let extracted = outcome?;
    // `workspace_rel` is **relative to the workspace dir** — that is what the column's own doc
    // promises and what `crawl_records_in_workspace` writes. This path stored the extractor's
    // absolute `workspace_path` verbatim, so the column held two different formats depending on
    // which pass wrote the row. It survived only because `Path::join` with an absolute path
    // *replaces* on Windows, making the wrong form accidentally resolve — until the cache dir
    // moves, at which point every extracted row points at a directory that no longer exists.
    let workspace = ctx.workspace_dir.clone();
    let pairs: Vec<(String, String)> = extracted
        .iter()
        .filter_map(|a| {
            let rel = workspace
                .as_deref()
                .and_then(|ws| a.workspace_path.strip_prefix(ws).ok())
                .unwrap_or(a.workspace_path.as_path());
            a.pathname
                .clone()
                .map(|p| (p, rel.to_string_lossy().replace('\\', "/")))
        })
        .collect();
    let matched = catalog
        .materialize_in_pack_assets(package_id, &pairs)
        .map_err(|e| e.to_string())?;
    let changed = matched.len();
    // Only a *finished* extraction may stamp the pack unpacked (HANDOFF §6): a cancelled one
    // still materializes its valid, resumable files, but `changed` is a truncated count and
    // recording it as the whole pack would make the catalog claim a full extraction.
    if !cancelled {
        catalog
            .mark_package_unpacked(package_id, changed)
            .map_err(|e| e.to_string())?;
    }
    // The extraction landed prefabs beside the assets, and they are evidence about those assets.
    if let Some(ws) = workspace {
        crate::appraise::refresh_prefab_evidence(
            catalog,
            &[crate::appraise::PrefabScope {
                root: ws,
                absent_is_empty: true,
            }],
            false,
        );
    }
    Ok(WriteResult {
        changed,
        ..Default::default()
    })
}

/// Soft-delete the rows **and** blacklist each asset in its source.
///
/// The blacklist is what makes this different from Trash: the crawl takes the per-source
/// `Exclude` list, so an excluded asset is never re-offered by a scan. Without it a "removed"
/// asset reappears the next time the user indexes that folder, which reads as the app ignoring
/// them.
///
/// The exclude goes where the Settings blacklist editor writes one ([`Op::AddSourceExclude`]): the
/// source's own list in the catalog, mirrored into the open project's config, which is what the
/// crawl is handed today. It used to require an open project and fail without one — after the
/// rows were already trashed, so the error path skipped the reload and the asset stayed on screen
/// (review S3). Without a project the catalog list is written and the mirror has nothing to do.
fn remove_from_library(
    catalog: &Catalog,
    ctx: &WriterCtx,
    targets: Vec<Target>,
) -> Result<WriteResult, String> {
    let ids: Vec<i64> = targets.iter().map(|t| t.asset_id).collect();
    // Retired, not merely trashed: removing is not undoable, so the undo of an earlier trash
    // must not bring the asset back either (DATA-MODEL §9).
    let changed = catalog.retire_assets(&ids).map_err(|e| e.to_string())?;

    // What the open project's config is handed: `(source root, exclusion)` per removed file.
    let mut mirror: Vec<(String, Exclude)> = Vec::new();
    for t in &targets {
        let Some(root) = t.source_root.as_deref() else {
            continue; // in-pack asset: no source-relative file for the crawler to skip
        };
        let Some(source) = catalog
            .source_info_by_root(&root.to_string_lossy())
            .map_err(|e| e.to_string())?
        else {
            continue;
        };
        // Anchored, so it names this one path. A bare `rock.png` — what a file at the source
        // root used to be written as — also matches every `rock.png` in every folder
        // (`Exclude::matches`), and the next scan dropped them all (review finding 5).
        let value = Exclude::anchored(&t.rel_path);
        catalog
            .add_source_exclude(source.id, "asset", &value)
            .map_err(|e| e.to_string())?;
        mirror.push((
            source.root_path,
            Exclude {
                kind: ExcludeKind::Asset,
                value,
            },
        ));
    }
    // One config write for the whole selection (it is a whole-file save and a round of change
    // observers each time), and none when no project is open to mirror into.
    if !mirror.is_empty() && ctx.config.read(|c| c.last_project_name.is_some()) {
        ctx.config
            .update(|config| {
                let Some(project) = config.last_project_name.clone() else {
                    return;
                };
                for (root, exclude) in &mirror {
                    config.add_source_exclude(&project, Path::new(root), exclude.clone());
                }
            })
            .map_err(|e| e.to_string())?;
    }
    tracing::info!(
        rows = changed,
        excluded = mirror.len(),
        "removed from library"
    );
    Ok(WriteResult {
        changed,
        ..Default::default()
    })
}

/// Mirror a blacklist edit into the app config the crawler actually reads (UI-SPEC §11.1).
/// `import_source.blacklist` is catalog storage; `crawl` is fed from
/// `AppConfig.source_excludes(project, root)` — write both, or the Settings editor changes
/// nothing and the next scan resurrects every "removed" asset. The config write is a
/// [`ConfigStore::update`], so it cannot interleave with the web-prefs or settings writes; the
/// writer holds no other lock here, so there is no lock-order cycle.
fn sync_source_exclude_to_config(
    catalog: &Catalog,
    ctx: &WriterCtx,
    source_id: i64,
    kind: &str,
    value: &str,
    add: bool,
) -> Result<(), String> {
    let Some(root) = catalog.source_root(source_id).map_err(|e| e.to_string())? else {
        return Err(format!("sync_source_exclude: no such source {source_id}"));
    };
    let exclude = Exclude {
        kind: match kind {
            "folder" => ExcludeKind::Folder,
            "asset" => ExcludeKind::Asset,
            other => return Err(format!("sync_source_exclude: bad kind {other:?}")),
        },
        value: value.to_string(),
    };
    ctx.config
        .update(|config| {
            let Some(project) = config.last_project_name.clone() else {
                return;
            };
            if add {
                config.add_source_exclude(&project, std::path::Path::new(&root), exclude);
            } else {
                config.remove_source_exclude(&project, std::path::Path::new(&root), &exclude);
            }
        })
        .map_err(|e| e.to_string())
}

/// May this target's file be deleted?
///
/// `false` for an **in-pack** asset — it has no file of its own, and its `abs_path` would be the
/// `.unitypackage` holding hundreds of other assets — and `false` for anything outside every
/// source root the user opened (or the workspace this app owns).
/// Why an asset inside a package is not deleted (ADR-0027). The UI's summaries carry the same
/// sentence (`AssetSummary.delete_blocked`).
pub(crate) const IN_PACKAGE: &str =
    "this asset lives inside a package and has no file of its own — Remove it instead";

fn deletable<'a>(
    t: &'a Target,
    roots: &[PathBuf],
    workspace: Option<&Path>,
) -> Result<&'a Path, String> {
    let Some(path) = t.abs_path.as_deref() else {
        return Err(IN_PACKAGE.into());
    };
    if workspace.is_some_and(|w| path.starts_with(w)) {
        return Err(IN_PACKAGE.into());
    }
    if !path.is_file() {
        return Err("the file is not there".into());
    }
    if !crate::thumbs::under_known_root(path, roots, None) {
        tracing::warn!(path = %path.display(), "refused to delete: outside every known root");
        return Err("the file is outside every library folder".into());
    }
    // The test above compares spellings, and a spelling can lie: a junction or symlink under a
    // library folder leads wherever it likes (review B15). So the same question is asked of
    // where the file and the folders **really** are. What cannot be resolved is not deleted.
    if !really_under_a_root(path, roots) {
        tracing::warn!(
            path = %path.display(),
            "refused to delete: the file is reached through a link that leaves its library folder"
        );
        return Err(
            "the file is reached through a link that leads outside its library folder".into(),
        );
    }
    Ok(path)
}

/// Is the file `path` names, with every link on the way resolved, inside one of `roots` with
/// its own links resolved? `false` when the file cannot be resolved; a root that cannot be is
/// no root.
fn really_under_a_root(path: &Path, roots: &[PathBuf]) -> bool {
    let Ok(real) = std::fs::canonicalize(path) else {
        return false;
    };
    roots
        .iter()
        .filter(|root| !root.as_os_str().is_empty())
        .filter_map(|root| std::fs::canonicalize(root).ok())
        .any(|root| real.starts_with(&root))
}

/// The file `asset_id` names **now**, composed the way the read model composes the paths it
/// hands out (`read_sql::rows`) — so the two are equal whenever nothing has moved.
/// `None`: no such asset, or one with no file of its own (in a pack, or extracted with no
/// workspace to resolve against).
fn current_path(
    catalog: &Catalog,
    asset_id: i64,
    workspace: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    use lodestash_core::catalog::FileLocation;
    let location = catalog.file_location(asset_id).map_err(|e| {
        format!("where asset {asset_id} is now could not be read ({e}) — nothing was deleted")
    })?;
    Ok(match location {
        Some(FileLocation::Source {
            root_path,
            rel_path,
        }) => Some(crate::paths::under(Path::new(&root_path), &rel_path)),
        Some(FileLocation::Workspace { workspace_rel }) => {
            workspace.map(|w| crate::paths::under(w, &workspace_rel))
        }
        Some(FileLocation::InPack) | None => None,
    })
}

/// Refuse the whole delete when any asset is no longer at the path that was confirmed.
///
/// The confirmation named files, and the caller resolved them from a read-model snapshot some
/// time before the writer reached the command. A rescan in between can move an asset's row
/// (DATA-MODEL §6) — and then the confirmed path names whatever sits there now, which the user
/// was never shown. Nothing is deleted on a mismatch, not even the targets that still match: the
/// selection the user agreed to is no longer the one on disk, so they look again.
fn confirm_unmoved(
    catalog: &Catalog,
    targets: &[Target],
    workspace: Option<&Path>,
) -> Result<(), Refusal> {
    for t in targets {
        // An in-pack target has no file to delete; `deletable` refuses it below.
        let Some(confirmed) = t.abs_path.as_deref() else {
            continue;
        };
        let now = current_path(catalog, t.asset_id, workspace)?;
        if now.as_deref() == Some(confirmed) {
            continue;
        }
        let now = match now {
            Some(path) => format!("it is at {} now", path.display()),
            None => "it has no file of its own in the catalog now".to_string(),
        };
        tracing::warn!(
            asset_id = t.asset_id,
            confirmed = %confirmed.display(),
            %now,
            "refused to delete: the asset moved after the delete was confirmed"
        );
        return Err(Refusal::Conflict(format!(
            "{} is no longer the file of the asset it was confirmed for ({now}) — the library \
             changed after you confirmed, so nothing was deleted. Check the selection and \
             delete again.",
            confirmed.display()
        )));
    }
    Ok(())
}

/// Delete files from disk, then record only what actually left.
///
/// Three guards, in this order:
/// 1. [`confirm_unmoved`]: every target's path is still the one its asset has in the catalog,
///    resolved on this thread in this turn. Otherwise the command is refused whole, as a conflict.
/// 2. `abs_path` is used as-is. Recomposing `source_root + rel_path` is wrong for extracted assets
///    and can name an unrelated real file — that is the primary protection.
/// 3. [`under_known_root`] bounds the blast radius if (2) is ever got wrong. It is fenced by
///    `only_paths_under_known_roots_may_be_deleted`, which is mutation-checked and must stay that way.
///    It compares spellings, so [`really_under_a_root`] asks again of the resolved paths (B15).
///
/// Trashing happens **after** the delete and only for files that succeeded: doing it first lets a
/// failed delete leave the catalog claiming a file is gone while it sits on disk.
/// **Delete** (ADR-0027): each file to the recycle bin `bin` names — never `remove_file` — with
/// DATA-MODEL §9's fences: every path is resolved again in this turn and a moved file refuses the
/// whole command (`confirm_unmoved`); only a file under a source root is touched; an asset inside
/// a package (in the archive, or its extracted copy in the workspace) has no file of its own and
/// is refused, as is a file on a volume with no recycle bin. The row changes only for a file that
/// actually left: retired (no undo reaches it) and marked file-deleted — out of the library and
/// out of the Trash, back when a scan finds its content at its path.
fn delete_from_disk(
    catalog: &Catalog,
    targets: Vec<Target>,
    roots: &[PathBuf],
    workspace: Option<&Path>,
    bin: &dyn crate::recycle::RecycleBin,
) -> Result<WriteResult, Refusal> {
    use crate::recycle::RecycleError;
    confirm_unmoved(catalog, &targets, workspace)?;
    let mut out = WriteResult::default();
    let mut deleted = Vec::new();
    for t in &targets {
        let path = match deletable(t, roots, workspace) {
            Ok(path) => path,
            Err(why) => {
                out.refused += 1;
                out.outcomes.push(FileOutcome::refused(t.asset_id, why));
                continue;
            }
        };
        match bin.recycle(path) {
            Ok(()) => {
                tracing::info!(path = %path.display(), "moved a file to the recycle bin");
                deleted.push(t.asset_id);
                out.outcomes.push(FileOutcome {
                    asset_id: t.asset_id,
                    result: "deleted",
                    reason: None,
                });
            }
            Err(RecycleError::NoBin(why)) => {
                out.refused += 1;
                out.outcomes.push(FileOutcome::refused(
                    t.asset_id,
                    format!(
                        "this volume has no recycle bin, so the file was left where it is ({why})"
                    ),
                ));
            }
            Err(RecycleError::Failed(why)) => {
                tracing::warn!(path = %path.display(), %why, "move to the recycle bin failed");
                out.failed += 1;
                out.outcomes.push(FileOutcome {
                    asset_id: t.asset_id,
                    result: "failed",
                    reason: Some(why),
                });
            }
        }
    }
    if !deleted.is_empty() {
        out.changed = catalog
            .retire_deleted_files(&deleted)
            .map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// What became of one file a Delete named.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FileOutcome {
    pub asset_id: i64,
    /// `deleted` | `refused` | `failed`.
    pub result: &'static str,
    pub reason: Option<String>,
}

impl FileOutcome {
    fn refused(asset_id: i64, why: impl Into<String>) -> Self {
        Self {
            asset_id,
            result: "refused",
            reason: Some(why.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The backfill exists because the harvest runs at import: 87 packs in the reference library
    /// were indexed before it and would have stayed pipeline-less for good, so the §5.4 advisory
    /// could never fire for the library the user already has.
    #[test]
    fn existing_packs_get_their_pipeline_backfilled() {
        let mut c = Catalog::open_in_memory().expect("open");
        let source_id = c.upsert_import_source("s", "/s", "folder").expect("source");
        let named = c
            .upsert_package(
                source_id,
                "/s/altos.unitypackage",
                "Altos ... for Unity URP",
                None,
                None,
            )
            .expect("pkg");
        let by_entries = c
            .upsert_package(
                source_id,
                "/s/artificer.unitypackage",
                "Artificer",
                None,
                None,
            )
            .expect("pkg");
        let quiet = c
            .upsert_package(source_id, "/s/audio.unitypackage", "Sound Pack", None, None)
            .expect("pkg");
        let settled = c
            .upsert_package(
                source_id,
                "/s/settled.unitypackage",
                "Already Known URP",
                None,
                None,
            )
            .expect("pkg");
        c.set_package_pipeline(settled, Some("hdrp")).expect("set");
        let entry = |p: &str| PackageEntryRecord {
            guid: format!("g{p}"),
            pathname: Some(p.to_string()),
            tar_offset: Some(0),
            size_bytes: Some(16),
            color_space: None,
            measure: Default::default(),
        };
        c.record_package_entries(
            by_entries,
            &[
                entry("Assets/Artificer/Other Bits/Artificer Double Sided HDRP.unitypackage"),
                entry("Assets/Artificer/Other Bits/Artificer Builtin Double Sided.unitypackage"),
            ],
        )
        .expect("entries");
        c.record_package_entries(quiet, &[entry("Assets/Sound Pack/Audio/Burp.wav")])
            .expect("entries");

        assert_eq!(
            backfill_package_pipelines(&c),
            2,
            "two packs name a pipeline"
        );
        let of = |id: i64| {
            c.list_packages()
                .unwrap()
                .into_iter()
                .find(|p| p.id == id)
                .unwrap()
                .pipeline
        };
        assert_eq!(
            of(named).as_deref(),
            Some("urp"),
            "the pack name alone names it"
        );
        assert_eq!(
            of(by_entries).as_deref(),
            Some("mixed"),
            "an HDRP variant beside a Built-in one is mixed"
        );
        assert_eq!(of(quiet), None, "a pack that names none stays unknown");
        assert_eq!(
            of(settled).as_deref(),
            Some("hdrp"),
            "a pack already classified is not revisited, even when its name says otherwise"
        );

        assert_eq!(
            backfill_package_pipelines(&c),
            0,
            "a second run has nothing left to classify"
        );
    }

    /// The desktop write path records what a pack says about itself. Before this, every pack the
    /// Tauri app imported recorded no licence and no pipeline at all: `read_package_meta` ran at
    /// discovery and everything but `version` was thrown away, and `set_package_metadata` was
    /// never called from this crate.
    ///
    /// Also pins the cost fence - a pack whose manifest declares no licence or UPM manifest must
    /// not reopen the archive, because `read_package_meta` streams until it finds candidates and
    /// would pay a full inflate to learn nothing. The archive path here does not exist, so a read
    /// attempt would surface as a missing licence rather than a hang.
    #[test]
    fn pack_metadata_is_harvested_on_import() {
        let c = Catalog::open_in_memory().expect("open");
        let source_id = c.upsert_import_source("s", "/s", "folder").expect("source");
        let entry = |p: &str| PackageEntryRecord {
            guid: format!("g{p}"),
            pathname: Some(p.to_string()),
            tar_offset: Some(0),
            size_bytes: Some(16),
            color_space: None,
            measure: Default::default(),
        };

        // A store-cache pack (it has a publisher) shipping a URP variant and a Built-in one.
        let id = c
            .upsert_package(
                source_id,
                "/s/variants.unitypackage",
                "Variants",
                Some("SICS Games"),
                None,
            )
            .expect("pkg");
        harvest_pack_metadata(
            &c,
            id,
            "/s/does-not-exist.unitypackage",
            "Variants",
            Some("SICS Games"),
            &[
                entry("Assets/Variants/Upgrade/URP_10+.unitypackage"),
                entry("Assets/Variants/Upgrade/Built_in.unitypackage"),
                entry("Assets/Variants/Models/Rock.fbx"),
            ],
        );

        // A folder pack with no publisher that names one pipeline and nothing else.
        let urp = c
            .upsert_package(source_id, "/s/urp.unitypackage", "ToonFX URP", None, None)
            .expect("pkg");
        harvest_pack_metadata(
            &c,
            urp,
            "/s/does-not-exist.unitypackage",
            "ToonFX URP",
            None,
            &[entry("Assets/ToonFX/Shaders/Toon.shadergraph")],
        );

        // A pack that names no pipeline at all.
        let quiet = c
            .upsert_package(source_id, "/s/quiet.unitypackage", "Sound Pack", None, None)
            .expect("pkg");
        harvest_pack_metadata(
            &c,
            quiet,
            "/s/does-not-exist.unitypackage",
            "Sound Pack",
            None,
            &[entry("Assets/Sound Pack/Audio/Burp.wav")],
        );

        let by_name = |n: &str| {
            c.list_packages()
                .unwrap()
                .into_iter()
                .find(|p| p.name == n)
                .unwrap()
        };
        assert_eq!(
            by_name("Variants").license.as_deref(),
            Some("Unity Asset Store EULA"),
            "a pack with a publisher came from the store cache, which licenses it"
        );
        assert_eq!(
            by_name("Variants").pipeline.as_deref(),
            Some("mixed"),
            "a variant per pipeline is exactly the mixed case"
        );
        assert_eq!(
            by_name("ToonFX URP").pipeline.as_deref(),
            Some("urp"),
            "the pack name alone names it"
        );
        assert_eq!(
            by_name("ToonFX URP").license,
            None,
            "no publisher means nothing is known about the licence - not a default"
        );
        assert_eq!(
            by_name("Sound Pack").pipeline,
            None,
            "a pack that names no pipeline stays unknown, so no mismatch is ever advised for it"
        );
    }

    /// Undoing an export (FEATURES §7.1) deletes files the user chose the location of, which makes
    /// it the most dangerous delete in the app. Mutation-checked on the four fences that keep it
    /// pointed at its own copies:
    ///
    /// a record whose `file_name` carries a path must be **refused**, not followed out of the
    /// destination; a destination that is now inside a library source root must be refused even
    /// though it was legal when the export ran (the sandbox is re-checked, not trusted); a file
    /// that is already gone counts as undone rather than failed; and the record survives a run that
    /// could not finish, so copies still on disk stay findable.
    #[test]
    fn undoing_an_export_deletes_its_own_copies_and_refuses_anything_else() {
        let dir = tempfile::tempdir().expect("tmp");
        let out = dir.path().join("out");
        let lib = dir.path().join("lib");
        std::fs::create_dir_all(&out).expect("mkdir out");
        std::fs::create_dir_all(&lib).expect("mkdir lib");
        std::fs::write(out.join("rock.fbx"), b"copy").expect("w");
        std::fs::write(out.join("gone.fbx"), b"copy").expect("w");
        // The file a traversal would reach if `file_name` were followed as a path.
        std::fs::write(dir.path().join("outside.txt"), b"do not touch").expect("w");
        std::fs::remove_file(out.join("gone.fbx")).expect("rm");

        let mut c = Catalog::open_in_memory().expect("open");
        let out_s = out.to_string_lossy().to_string();
        let copy = Some(crate::written::of_bytes(b"copy"));
        c.record_exports(
            "batch-1",
            &out_s,
            &[
                (None, "rock.fbx".to_string(), copy.clone()),
                (None, "gone.fbx".to_string(), copy.clone()),
                // A record that tries to climb out. Nothing writes one — this is the fence's job.
                (None, "../outside.txt".to_string(), copy.clone()),
            ],
        )
        .expect("record");
        let bin = crate::recycle::FolderBin(dir.path().join("bin"));

        let r = undo_export_batch(&mut c, "batch-1", &[], &bin).expect("undo");
        assert_eq!(
            r.changed, 2,
            "the real copy and the already-missing one both count as undone"
        );
        assert_eq!(
            r.refused, 1,
            "the traversing record was followed instead of refused"
        );
        assert_eq!(r.failed, 0);
        assert!(!out.join("rock.fbx").exists(), "the copy was not removed");
        assert_eq!(
            bin_names(&bin),
            ["rock.fbx"],
            "to the recycle bin, never unlinked"
        );
        assert!(
            dir.path().join("outside.txt").exists(),
            "undo escaped the destination folder"
        );
        assert!(
            c.recent_export_batches(10).expect("list").is_empty(),
            "a finished undo left its record behind"
        );

        // A destination that has since become a library source is kept outright, even though the
        // export into it was legal at the time. The sandbox protects the library, not the moment —
        // and the record stays, since the file does (V2-S1).
        c.upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .expect("src");
        std::fs::write(lib.join("inside.fbx"), b"library file").expect("w");
        c.record_exports(
            "batch-2",
            &lib.to_string_lossy(),
            &[(
                None,
                "inside.fbx".to_string(),
                Some(crate::written::of_bytes(b"library file")),
            )],
        )
        .expect("record");

        let r = undo_export_batch(&mut c, "batch-2", &[], &bin).expect("undo");
        assert_eq!(r.kept, 1, "undo deleted inside a library source root");
        assert_eq!((r.changed, r.refused, r.failed), (0, 0, 0));
        assert!(
            lib.join("inside.fbx").exists(),
            "the non-destructive invariant was broken by an undo"
        );
        assert_eq!(
            c.export_batch_files("batch-2").expect("history").len(),
            1,
            "a kept file lost its record"
        );

        // An unknown batch is an error, not a silent no-op that reads as success.
        assert!(undo_export_batch(&mut c, "no-such-batch", &[], &bin).is_err());
    }

    /// The export undo's originals fence is judged where the file **resolves** (V2-S1): a
    /// destination that is a link into a library root keeps its file, and so does one inside the
    /// Unity Asset Store cache, which no catalog root names.
    #[test]
    fn undoing_an_export_keeps_files_that_resolve_inside_a_library_or_the_cache() {
        let dir = tempfile::tempdir().expect("tmp");
        let lib = dir.path().join("lib");
        let cache = dir.path().join("cache");
        std::fs::create_dir_all(&lib).expect("mkdir lib");
        std::fs::create_dir_all(&cache).expect("mkdir cache");
        std::fs::write(lib.join("rock.fbx"), b"library file").expect("w");
        std::fs::write(cache.join("tree.fbx"), b"store file").expect("w");
        let link = dir.path().join("out-link");
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&lib)
                .output()
                .expect("mklink runs");
            assert!(made.status.success(), "junction: {made:?}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&lib, &link).expect("symlink");

        let mut c = Catalog::open_in_memory().expect("open");
        c.upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .expect("src");
        c.record_exports(
            "batch",
            &link.to_string_lossy(),
            &[(
                None,
                "rock.fbx".to_string(),
                Some(crate::written::of_bytes(b"library file")),
            )],
        )
        .expect("record");
        c.record_exports(
            "batch",
            &cache.to_string_lossy(),
            &[(
                None,
                "tree.fbx".to_string(),
                Some(crate::written::of_bytes(b"store file")),
            )],
        )
        .expect("record");
        let bin = crate::recycle::FolderBin(dir.path().join("bin"));

        let r =
            undo_export_batch(&mut c, "batch", std::slice::from_ref(&cache), &bin).expect("undo");
        assert_eq!((r.kept, r.changed, r.failed), (2, 0, 0), "{:?}", r.kept);
        assert_eq!(
            std::fs::read(lib.join("rock.fbx")).expect("r"),
            b"library file"
        );
        assert_eq!(
            std::fs::read(cache.join("tree.fbx")).expect("r"),
            b"store file"
        );
        assert_eq!(c.export_batch_files("batch").expect("history").len(), 2);
        assert!(bin_names(&bin).is_empty(), "nothing went to the bin");
    }

    /// The export undo's "never inside a library root" fence needs the roots. When they cannot
    /// be read, the undo refuses — it used to carry on with none, which is every folder allowed
    /// (review finding 1's audit).
    #[test]
    fn undoing_an_export_refuses_when_the_library_roots_cannot_be_read() {
        let dir = tempfile::tempdir().expect("tmp");
        let lib = dir.path().join("lib");
        std::fs::create_dir_all(&lib).expect("mkdir lib");
        std::fs::write(lib.join("inside.fbx"), b"library file").expect("w");
        let db = dir.path().join("catalog.db");
        let mut c = Catalog::open(&db).expect("open");
        c.upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .expect("src");
        c.record_exports(
            "batch",
            &lib.to_string_lossy(),
            &[(
                None,
                "inside.fbx".to_string(),
                Some(crate::written::of_bytes(b"library file")),
            )],
        )
        .expect("record");
        // The roots query now fails; the export history still reads.
        rusqlite::Connection::open(&db)
            .expect("raw")
            .execute_batch("ALTER TABLE import_source RENAME TO import_source_gone;")
            .expect("break the roots query");
        assert!(
            c.source_roots().is_err(),
            "the fixture must break the query"
        );

        let bin = crate::recycle::FolderBin(dir.path().join("bin"));
        assert!(
            undo_export_batch(&mut c, "batch", &[], &bin).is_err(),
            "the undo ran without knowing the library roots"
        );
        assert!(
            lib.join("inside.fbx").exists(),
            "a file inside a library root was deleted"
        );
        assert_eq!(
            c.export_batch_files("batch").expect("history").len(),
            1,
            "a refused undo keeps its record"
        );
    }

    /// A file catalog with one project registered at `project` and `dest_paths` recorded as the
    /// import batch `batch` — inserted raw, the way a build without the ack fence stored them,
    /// each with the fingerprint of what is at its path now (M44): as written, until a test
    /// changes it.
    fn import_batch(dir: &Path, project: &Path, dest_paths: &[&str]) -> Catalog {
        let db = dir.join("catalog.db");
        let mut c = Catalog::open(&db).expect("open");
        c.seed_media_types().expect("seed");
        let src = c
            .upsert_import_source("Lib", &dir.join("lib").to_string_lossy(), "folder")
            .expect("source");
        let records: Vec<lodestash_core::catalog::CrawlRecord> = (0..dest_paths.len())
            .map(|i| lodestash_core::catalog::CrawlRecord {
                rel_path: format!("a{i}.png"),
                name: format!("a{i}.png"),
                media_type: "image".into(),
                size_bytes: 1,
                mtime: 1,
                workspace_rel: None,
                content_hash: None,
            })
            .collect();
        c.record_crawl(src, None, &records).expect("crawl");
        let project_id = c
            .register_project(&project.to_string_lossy(), None, None)
            .expect("project");
        let raw = rusqlite::Connection::open(&db).expect("raw");
        let assets: Vec<i64> = raw
            .prepare("SELECT id FROM asset ORDER BY id")
            .expect("prep")
            .query_map([], |r| r.get(0))
            .expect("ids")
            .collect::<Result<_, _>>()
            .expect("id rows");
        for (asset_id, dest) in assets.iter().zip(dest_paths) {
            let written = crate::written::of_regular_file(&project.join(dest));
            raw.execute(
                "INSERT INTO import_record
                     (asset_id, project_id, dest_path, with_deps, imported_at, batch_id,
                      written_size, written_hash)
                     VALUES (?1, ?2, ?3, 1, 0, 'batch', ?4, ?5)",
                rusqlite::params![
                    asset_id,
                    project_id,
                    dest,
                    written.as_ref().map(|w| w.size as i64),
                    written.as_ref().map(|w| w.blake3.clone()),
                ],
            )
            .expect("import record");
        }
        c
    }

    /// What a test's folder bin holds, by original name (`FolderBin` prefixes a uuid), sorted.
    fn bin_names(bin: &crate::recycle::FolderBin) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&bin.0)
            .map(|d| {
                d.filter_map(|e| e.ok())
                    .map(|e| {
                        let n = e.file_name().to_string_lossy().into_owned();
                        n.split_once('-')
                            .map(|(_, rest)| rest.to_string())
                            .unwrap_or(n)
                    })
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    /// A bin that refuses one file name as failed (in use) and takes the rest into a folder.
    struct FailsOn(&'static str, crate::recycle::FolderBin);

    impl crate::recycle::RecycleBin for FailsOn {
        fn recycle(&self, path: &Path) -> Result<(), crate::recycle::RecycleError> {
            if path.file_name().is_some_and(|n| n == self.0) {
                return Err(crate::recycle::RecycleError::Failed("in use".into()));
            }
            self.1.recycle(path)
        }
    }

    /// `path` without its drive — `\Users\x\f` on Windows. `Path::is_absolute` is false for that
    /// there, yet `Path::join` lets it replace everything but the drive of what it is joined onto.
    fn root_relative(path: &Path) -> String {
        let s = path.to_string_lossy().into_owned();
        match s.split_once(':') {
            Some((_drive, rest)) if cfg!(windows) => rest.to_string(),
            _ => s,
        }
    }

    /// Batch undo deletes files, so every recorded path is fenced to the project (review finding
    /// 3). The old fence asked `Path::is_absolute`, which on Windows is false for a root-relative
    /// path — and the join then threw the project root away and deleted wherever it pointed.
    #[test]
    fn undoing_an_import_never_deletes_outside_the_project() {
        let dir = tempfile::tempdir().expect("tmp");
        let project = dir.path().join("proj");
        std::fs::create_dir_all(project.join("Assets")).expect("mkdir");
        std::fs::write(project.join("Assets").join("Good.png"), b"copy").expect("w");
        std::fs::write(project.join("Assets").join("Good.png.meta"), b"meta").expect("w");
        let outside = dir.path().join("outside.txt");
        std::fs::write(&outside, b"do not touch").expect("w");

        let rooted = root_relative(&outside);
        let c = import_batch(
            dir.path(),
            &project,
            &[
                "Assets/Good.png",
                &rooted,
                "../outside.txt",
                "Assets/../../outside.txt",
            ],
        );
        let bin = crate::recycle::FolderBin(dir.path().join("bin"));
        let r = undo_import_batch(&c, "batch", &[], &bin).expect("undo");
        assert!(
            outside.exists(),
            "undo deleted a file outside the project ({rooted:?})"
        );
        assert_eq!(r.refused, 3, "every path leaving the project is refused");
        assert_eq!(r.failed, 0);
        assert!(
            !project.join("Assets").join("Good.png").exists(),
            "the import's own copy was not deleted"
        );
        assert!(
            !project.join("Assets").join("Good.png.meta").exists(),
            "its Unity sidecar was left behind"
        );
        assert_eq!(
            bin_names(&bin),
            ["Good.png", "Good.png.meta"],
            "both to the recycle bin, never unlinked"
        );
        assert!(
            c.import_batch_files("batch").expect("records").is_empty(),
            "a finished undo left its records behind"
        );
        assert_eq!(
            r.changed, 1,
            "changed counts the file deleted, not the records forgotten"
        );
    }

    /// A link inside the project must not carry the delete out of it: the folder a recorded file
    /// sits in has to *resolve* inside the project root, not merely be spelled under it.
    #[test]
    fn undoing_an_import_does_not_follow_a_link_out_of_the_project() {
        let dir = tempfile::tempdir().expect("tmp");
        let project = dir.path().join("proj");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(project.join("Assets")).expect("mkdir");
        std::fs::create_dir_all(&elsewhere).expect("mkdir");
        std::fs::write(elsewhere.join("keep.txt"), b"not the project's").expect("w");
        let link = project.join("Assets").join("Linked");
        #[cfg(windows)]
        {
            // A junction: a directory link that needs no privilege to create.
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&elsewhere)
                .output()
                .expect("mklink runs");
            assert!(made.status.success(), "junction: {made:?}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&elsewhere, &link).expect("symlink");
        assert!(link.join("keep.txt").exists(), "the link resolves");

        let c = import_batch(dir.path(), &project, &["Assets/Linked/keep.txt"]);
        let bin = crate::recycle::FolderBin(dir.path().join("bin"));
        let r = undo_import_batch(&c, "batch", &[], &bin).expect("undo");
        assert!(
            elsewhere.join("keep.txt").exists(),
            "undo followed a link out of the project and deleted there"
        );
        assert_eq!((r.refused, r.failed), (1, 0));
    }

    /// The records go only once the files are dealt with. A batch with a file that could not be
    /// removed keeps its records, so it stays listed and can be undone again — they used to be
    /// forgotten whatever happened, which the comment above the loop said could not happen.
    #[test]
    fn an_import_undo_that_could_not_finish_keeps_its_records() {
        let dir = tempfile::tempdir().expect("tmp");
        let project = dir.path().join("proj");
        std::fs::create_dir_all(project.join("Assets")).expect("mkdir");
        // A copy the bin will not take (in use): it fails, and not as "missing".
        std::fs::write(project.join("Assets").join("Stuck.png"), b"copy").expect("w");
        std::fs::write(project.join("Assets").join("Good.png"), b"copy").expect("w");
        let c = import_batch(
            dir.path(),
            &project,
            &["Assets/Good.png", "Assets/Stuck.png"],
        );
        let bin = FailsOn(
            "Stuck.png",
            crate::recycle::FolderBin(dir.path().join("bin")),
        );

        let r = undo_import_batch(&c, "batch", &[], &bin).expect("undo");
        assert_eq!(r.failed, 1, "the stuck entry is reported as failed");
        assert!(project.join("Assets").join("Stuck.png").exists());
        assert!(!project.join("Assets").join("Good.png").exists());
        assert_eq!(
            r.changed, 1,
            "the file it did delete is counted, though nothing is forgotten while one is left"
        );
        assert_eq!(
            c.import_batch_files("batch").expect("records").len(),
            2,
            "a half-finished undo lost track of what it left on disk"
        );

        // And with the project folder gone entirely there is nothing to judge the paths against:
        // refused as a whole, records kept — not "already gone, forget it".
        std::fs::create_dir_all(dir.path().join("second")).expect("mkdir");
        let gone = import_batch(
            &dir.path().join("second"),
            &dir.path().join("no-such-project"),
            &["Assets/Good.png"],
        );
        assert!(undo_import_batch(&gone, "batch", &[], &bin).is_err());
        assert_eq!(gone.import_batch_files("batch").expect("records").len(), 1);
    }

    /// What undo's report said it kept beyond the originals (ADR-0046).
    fn also_kept(r: &WriteResult) -> UndoKept {
        r.report
            .clone()
            .and_then(|v| serde_json::from_value(v).ok())
            .expect("an undo reports what it kept")
    }

    /// R20 (ADR-0046): import undo removes a copy only while it is exactly what the import wrote,
    /// and then to the recycle bin with its `.meta`. A copy edited since (Unity rewrote a
    /// material), the person's own file now at that name, and a record from before M44 are kept —
    /// file, `.meta` and record — and said apart; a second undo keeps them again.
    #[test]
    fn import_undo_removes_only_unchanged_copies_to_the_bin_and_keeps_the_rest() {
        let dir = tempfile::tempdir().expect("tmp");
        let project = dir.path().join("proj");
        let assets = project.join("Assets").join("Lodestash");
        std::fs::create_dir_all(&assets).expect("mkdir");
        for name in ["Rock.fbx", "Moss.mat", "Theirs.png", "Old.png"] {
            std::fs::write(assets.join(name), b"as imported").expect("w");
            std::fs::write(assets.join(format!("{name}.meta")), b"guid: x").expect("w");
        }
        let c = import_batch(
            dir.path(),
            &project,
            &[
                "Assets/Lodestash/Rock.fbx",
                "Assets/Lodestash/Moss.mat",
                "Assets/Lodestash/Theirs.png",
                "Assets/Lodestash/Old.png",
            ],
        );
        // Edited in Unity since: the same name, other bytes.
        std::fs::write(assets.join("Moss.mat"), b"as imported, then tweaked").expect("w");
        // The copy deleted and the person's own file put at its name.
        std::fs::remove_file(assets.join("Theirs.png")).expect("rm");
        std::fs::write(assets.join("Theirs.png"), b"their own picture").expect("w");
        // Recorded before M44: no fingerprint.
        rusqlite::Connection::open(dir.path().join("catalog.db"))
            .expect("raw")
            .execute(
                "UPDATE import_record SET written_size = NULL, written_hash = NULL
                  WHERE dest_path = 'Assets/Lodestash/Old.png'",
                [],
            )
            .expect("an old record");
        let bin = crate::recycle::FolderBin(dir.path().join("bin"));

        let r = undo_import_batch(&c, "batch", &[], &bin).expect("undo");
        assert_eq!((r.changed, r.refused, r.failed, r.kept), (1, 0, 0, 0));
        assert_eq!(
            also_kept(&r),
            UndoKept {
                changed: 2,
                unverified: 1,
                no_bin: 0
            }
        );
        assert_eq!(bin_names(&bin), ["Rock.fbx", "Rock.fbx.meta"]);
        assert_eq!(
            std::fs::read(assets.join("Moss.mat")).expect("kept"),
            b"as imported, then tweaked"
        );
        assert_eq!(
            std::fs::read(assets.join("Theirs.png")).expect("kept"),
            b"their own picture"
        );
        assert_eq!(
            std::fs::read(assets.join("Old.png")).expect("kept"),
            b"as imported"
        );
        for name in ["Moss.mat", "Theirs.png", "Old.png"] {
            assert!(
                assets.join(format!("{name}.meta")).exists(),
                "{name}'s .meta follows its file's verdict: kept"
            );
        }
        let mut left: Vec<String> = c
            .import_batch_files("batch")
            .expect("records")
            .into_iter()
            .map(|(_, d)| d)
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "Assets/Lodestash/Moss.mat",
                "Assets/Lodestash/Old.png",
                "Assets/Lodestash/Theirs.png"
            ],
            "a kept file keeps its record: the run stays listed"
        );

        let again = undo_import_batch(&c, "batch", &[], &bin).expect("again");
        assert_eq!((again.changed, again.failed), (0, 0));
        assert_eq!(also_kept(&again).changed + also_kept(&again).unverified, 3);
        assert_eq!(bin_names(&bin).len(), 2, "nothing more went");
    }

    /// A volume with no recycle bin keeps the copy, `.meta` and record with it — nothing falls back
    /// to unlinking (ADR-0046, as Delete, ADR-0027).
    #[test]
    fn import_undo_keeps_a_copy_when_there_is_no_recycle_bin() {
        let dir = tempfile::tempdir().expect("tmp");
        let project = dir.path().join("proj");
        std::fs::create_dir_all(project.join("Assets")).expect("mkdir");
        std::fs::write(project.join("Assets").join("Rock.fbx"), b"copy").expect("w");
        std::fs::write(project.join("Assets").join("Rock.fbx.meta"), b"guid").expect("w");
        let c = import_batch(dir.path(), &project, &["Assets/Rock.fbx"]);

        let r = undo_import_batch(&c, "batch", &[], &crate::recycle::NoBin).expect("undo");
        assert_eq!((r.changed, r.failed), (0, 0));
        assert_eq!(also_kept(&r).no_bin, 1);
        assert!(project.join("Assets").join("Rock.fbx").exists());
        assert!(project.join("Assets").join("Rock.fbx.meta").exists());
        assert_eq!(c.import_batch_files("batch").expect("records").len(), 1);
    }

    /// R20 for an export (ADR-0046): the same four cases in a folder the person chose — and a
    /// volume with no recycle bin.
    #[test]
    fn export_undo_removes_only_unchanged_copies_to_the_bin_and_keeps_the_rest() {
        let dir = tempfile::tempdir().expect("tmp");
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).expect("mkdir");
        for name in ["rock.fbx", "moss.mat", "theirs.png", "old.png"] {
            std::fs::write(out.join(name), b"as exported").expect("w");
        }
        let fp = Some(crate::written::of_bytes(b"as exported"));
        let mut c = Catalog::open_in_memory().expect("open");
        c.record_exports(
            "batch",
            &out.to_string_lossy(),
            &[
                (None, "rock.fbx".to_string(), fp.clone()),
                (None, "moss.mat".to_string(), fp.clone()),
                (None, "theirs.png".to_string(), fp.clone()),
                (None, "old.png".to_string(), None),
            ],
        )
        .expect("record");
        std::fs::write(out.join("moss.mat"), b"as exported, then tweaked").expect("w");
        std::fs::remove_file(out.join("theirs.png")).expect("rm");
        std::fs::write(out.join("theirs.png"), b"their own").expect("w");
        let bin = crate::recycle::FolderBin(dir.path().join("bin"));

        let r = undo_export_batch(&mut c, "batch", &[], &bin).expect("undo");
        assert_eq!((r.changed, r.refused, r.failed, r.kept), (1, 0, 0, 0));
        assert_eq!(
            also_kept(&r),
            UndoKept {
                changed: 2,
                unverified: 1,
                no_bin: 0
            }
        );
        assert_eq!(bin_names(&bin), ["rock.fbx"]);
        assert_eq!(
            std::fs::read(out.join("moss.mat")).expect("kept"),
            b"as exported, then tweaked"
        );
        assert_eq!(
            std::fs::read(out.join("theirs.png")).expect("kept"),
            b"their own"
        );
        assert_eq!(
            std::fs::read(out.join("old.png")).expect("kept"),
            b"as exported"
        );
        assert_eq!(
            c.export_batch_files("batch").expect("history").len(),
            3,
            "the kept files keep their records"
        );

        // No recycle bin on the volume: kept, as Delete keeps it.
        std::fs::write(out.join("tree.fbx"), b"as exported").expect("w");
        c.record_exports(
            "batch-2",
            &out.to_string_lossy(),
            &[(None, "tree.fbx".to_string(), fp)],
        )
        .expect("record");
        let r = undo_export_batch(&mut c, "batch-2", &[], &crate::recycle::NoBin).expect("undo");
        assert_eq!((r.changed, also_kept(&r).no_bin), (0, 1));
        assert!(out.join("tree.fbx").exists());
        assert_eq!(c.export_batch_files("batch-2").expect("history").len(), 1);
    }

    /// `n` queued `ExtractPackage` jobs. The reply receivers come back with them: dropping one
    /// makes its `send` fail, which would quietly mask a regression.
    fn queued_extracts(
        n: i64,
    ) -> (
        VecDeque<Job>,
        Vec<mpsc::Receiver<Result<WriteResult, WriteError>>>,
    ) {
        let mut queue = VecDeque::new();
        let waits = (0..n)
            .map(|i| {
                let (reply, wait) = mpsc::channel();
                queue.push_back(Job {
                    op: Op::ExtractPackage {
                        package_id: 900 + i,
                        job: None,
                        guids: None,
                    },
                    reply,
                    origin: Origin::User,
                    claim: Default::default(),
                });
                wait
            })
            .collect();
        (queue, waits)
    }

    /// The extract queue must never strand the packs behind a failing one.
    ///
    /// `Op::ExtractPackage` can fail *before* spawning anything — package row gone, no workspace
    /// configured, a pack with no extractable payloads — and only a spawned worker reports back to
    /// drain the queue. Draining one entry per report therefore left every pack behind a failure
    /// queued with nothing coming: `extract_queue.is_empty()` stayed false for the rest of the
    /// session, so every later extract joined a queue nobody drained — no job, no error, and the
    /// feature silently dead until restart.
    #[test]
    fn a_failing_extract_never_strands_the_queue_behind_it() {
        let jobs = JobRegistry::default();
        let (mut queue, _waits) = queued_extracts(3);

        // Every op fails to spawn, so nothing will ever report back on their behalf.
        let failures =
            drain_to_first_spawn(&mut queue, &jobs, |_| Err("no such package".to_string()));

        assert_eq!(failures, 3);
        assert!(
            queue.is_empty(),
            "{} pack(s) left queued with no worker coming for them",
            queue.len()
        );
        // The caller was told "accepted" when it queued, so the tray is the only place a spawn
        // failure can still be seen. Silence here is the same bug wearing a different hat.
        let failed = jobs.snapshot().recent.iter().filter(|j| !j.ok).count();
        assert_eq!(failed, 3, "every spawn failure must reach the job tray");
    }

    /// The other half of the rule: draining stops at the first op that *does* spawn, because that
    /// worker owns draining the rest. Going past it would unpack two packs at once, which is what
    /// UI-SPEC §5's one-at-a-time queue exists to prevent.
    #[test]
    fn the_queue_stops_at_the_first_op_that_spawns() {
        let jobs = JobRegistry::default();
        let (mut queue, _waits) = queued_extracts(3);

        let mut seen = 0;
        let failures = drain_to_first_spawn(&mut queue, &jobs, |_| {
            seen += 1;
            if seen == 2 {
                Ok(())
            } else {
                Err("no such package".to_string())
            }
        });

        assert_eq!(failures, 1, "only the first op failed");
        assert_eq!(seen, 2, "it must stop the moment one spawns");
        assert_eq!(
            queue.len(),
            1,
            "the pack behind the running one stays queued"
        );
    }

    fn target(path: Option<&str>) -> Target {
        Target {
            asset_id: 1,
            abs_path: path.map(PathBuf::from),
            source_root: None,
            rel_path: "Assets/Rock.fbx".into(),
        }
    }

    /// The blast-radius guard, exercised through the code path a command actually takes rather
    /// than through `under_known_root` alone. A file outside every source root — and an in-pack
    /// asset, whose "path" is the archive holding hundreds of other assets — must be refused
    /// before `remove_file` is ever reached.
    ///
    /// `catalog` is `None` here on purpose: nothing should get far enough to need it.
    #[test]
    fn delete_refuses_paths_outside_every_known_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("library");
        std::fs::create_dir_all(&root).expect("mkdir");
        let outside = dir.path().join("elsewhere.fbx");
        std::fs::write(&outside, b"not yours").expect("write");

        let roots = vec![root];
        assert!(
            deletable(&target(outside.to_str()), &roots, None).is_err(),
            "a file outside every source root must be refused"
        );
        assert!(
            deletable(&target(None), &roots, None).is_err(),
            "an in-pack asset has no file of its own — deleting its archive would take every \
             other asset in that pack with it"
        );
        assert!(outside.exists(), "the file outside the root is still there");
    }

    /// Make `link` a directory that leads to `target`: a junction on Windows (no privilege
    /// needed, unlike a symlink there), a symlink elsewhere.
    fn link_dir(link: &Path, target: &Path) {
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .expect("run mklink");
            assert!(
                made.status.success(),
                "mklink /J failed: {}",
                String::from_utf8_lossy(&made.stderr)
            );
        }
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(target, link).expect("symlink");
    }

    /// Review B15. The fence compared spellings: `<library>/link/secret.fbx` *starts with* the
    /// library folder, so it passed — though `link` leads out of the library and the file it
    /// names is somewhere the person never added. The fence compares where things really are.
    #[test]
    fn delete_refuses_a_file_reached_through_a_link_that_leaves_the_library() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("library");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(&root).expect("library");
        std::fs::create_dir_all(&elsewhere).expect("elsewhere");
        let secret = elsewhere.join("secret.fbx");
        std::fs::write(&secret, b"not yours").expect("write");
        link_dir(&root.join("link"), &elsewhere);
        let through = root.join("link").join("secret.fbx");
        assert!(through.is_file(), "the link resolves");
        assert!(
            crate::thumbs::under_known_root(&through, std::slice::from_ref(&root), None),
            "by its spelling the path is under the library — that is the defect"
        );

        let named = target(through.to_str());
        let refused = deletable(&named, std::slice::from_ref(&root), None);

        assert!(
            refused.is_err(),
            "a file outside the library was deletable through a link inside it"
        );
        assert!(secret.exists());

        // A link that stays inside the library is still the library.
        let inner = root.join("real");
        std::fs::create_dir_all(&inner).expect("inner");
        std::fs::write(inner.join("rock.fbx"), b"mine").expect("write");
        link_dir(&root.join("alias"), &inner);
        let aliased = root.join("alias").join("rock.fbx");
        assert!(
            deletable(&target(aliased.to_str()), std::slice::from_ref(&root), None).is_ok(),
            "a link that stays inside the library is refused"
        );
        // And a library the person added *as* a link is the folder it leads to.
        link_dir(&dir.path().join("lib-link"), &root);
        let via = dir.path().join("lib-link");
        std::fs::write(root.join("top.fbx"), b"mine").expect("write");
        assert!(deletable(
            &target(via.join("top.fbx").to_str()),
            std::slice::from_ref(&via),
            None
        )
        .is_ok());
    }

    /// The other half: a file that *is* under a known root passes the fence. Without this the
    /// test above would still pass if the fence refused everything.
    #[test]
    fn delete_allows_a_file_under_a_source_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("library");
        std::fs::create_dir_all(&root).expect("mkdir");
        let inside = root.join("Rock.fbx");
        std::fs::write(&inside, b"mine").expect("write");

        assert!(
            deletable(&target(inside.to_str()), std::slice::from_ref(&root), None).is_ok(),
            "a file under a source root must pass the fence"
        );
    }

    /// The tray is its own domain: a job starting, moving or finishing publishes `jobs`, never
    /// `catalog` — the grid has no reason to re-read because a download began.
    #[test]
    fn the_job_registry_publishes_its_own_changes_and_only_those() {
        let jobs = JobRegistry::default();
        let h = jobs.start("Extract X".into(), "extract", true);
        let started = jobs.changes().take_pending();
        assert!(
            started.jobs && !started.catalog,
            "start is a jobs change: {started:?}"
        );
        jobs.progressed();
        jobs.finish(h.id, Outcome::Done { changed: 3 });
        let finished = jobs.changes().take_pending();
        assert!(finished.jobs && !finished.catalog, "{finished:?}");
        assert_eq!(
            finished.jobs_gen, 3,
            "start, progress and finish each count"
        );
        assert!(
            finished.origins.is_empty(),
            "a tray change has no catalog origin"
        );
    }

    /// A job opened through the registry ends whatever happens to the code that opened it
    /// (review finding 11): dropped without an outcome — a panic unwinding through it, an early
    /// `?` — it is finished as failed. It used to stay in the active list for the session, and
    /// one of kind `extract` made every later extraction queue behind a pack that would never
    /// finish.
    #[test]
    fn a_job_dropped_without_an_outcome_is_finished_as_failed() {
        let jobs = JobRegistry::default();
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let (_handles, _job) = jobs.open("Extract X".into(), "extract", true);
            assert!(jobs.has_active_extract());
            panic!("between open and finish");
        }));
        assert!(unwound.is_err());
        assert!(
            !jobs.has_active_extract(),
            "a panicked extract job still blocks the queue"
        );
        let tray = jobs.snapshot();
        assert!(tray.active.is_empty());
        assert!(
            !tray.recent[0].ok,
            "an unwound job was recorded as a success"
        );

        // Reported, it ends as reported — and only once.
        let (_, job) = jobs.open("Import".into(), "import", false);
        job.finish(Outcome::Done { changed: 7 });
        let tray = jobs.snapshot();
        assert_eq!(tray.recent.len(), 2);
        assert!(tray.recent[0].ok && tray.recent[0].changed == 7);
    }

    /// A pack worker that dies still reports back: the report is what ends its job and lets the
    /// one-at-a-time queue move. Dropped unsent — the worker unwound, or its thread never
    /// started — it tells the writer the job failed; with no writer left, it ends the job itself.
    #[test]
    fn a_pack_worker_that_dies_still_reports_back() {
        let jobs = JobRegistry::default();
        let (tx, rx) = mpsc::sync_channel(4);

        let (_, job) = jobs.open("Extract X".into(), "extract", true);
        let job_id = job.id();
        let report = PackReport::new(&tx, job, 7, false);
        let died = std::thread::spawn(move || {
            let _report = report;
            panic!("the archive is corrupt in a way nobody caught");
        })
        .join();
        assert!(died.is_err());
        match rx.try_recv() {
            Ok(WriterMsg::ExtractDone {
                job_id: reported,
                package_id: 7,
                outcome: Err(_),
                cancelled: false,
                partial: false,
            }) => assert_eq!(reported, job_id),
            _ => panic!("a dead extract worker reported nothing"),
        }
        assert!(
            jobs.has_active_extract(),
            "the writer ends the job when the report lands — not the worker"
        );

        // The analyse phase reports as a manifest failure.
        let (_, job) = jobs.open("Analyze Y".into(), "extract", true);
        drop(PackReport::new(&tx, job, 8, true));
        assert!(matches!(
            rx.try_recv(),
            Ok(WriterMsg::ManifestDone {
                package_id: 8,
                entries: Err(_),
                ..
            })
        ));

        // No writer left to hear it: the job is ended here, so nothing spins.
        let orphaned = JobRegistry::default();
        let (_, job) = orphaned.open("Extract Z".into(), "extract", true);
        let report = PackReport::new(&tx, job, 9, false);
        drop(rx);
        drop(report);
        assert!(!orphaned.has_active_extract());
        assert!(!orphaned.snapshot().recent[0].ok);
    }

    /// The watch rescan decides "did anything change?" by comparing what it crawls with what the
    /// catalog knows of the source (`known_sizes_for_source`), entry for entry. A file in the
    /// Trash is still on disk, so it is still crawled — and if the catalog side left it out, the
    /// two would never match and every rescan of a source with anything in the Trash would
    /// persist again, for ever. This drives the real rescan over a real folder: the consumer the
    /// core test `known_sizes_are_every_loose_file_of_the_source_trashed_or_not` exists for.
    #[test]
    fn a_watch_rescan_with_a_file_in_the_trash_is_not_a_change() {
        let dir = tempfile::tempdir().expect("tmp");
        let root = dir.path().join("lib");
        std::fs::create_dir_all(&root).expect("mkdir");
        std::fs::write(root.join("a.png"), b"aaaa").expect("write a");
        std::fs::write(root.join("b.png"), b"bbbbbb").expect("write b");
        let root_str = root.to_string_lossy().into_owned();

        let db = dir.path().join("catalog.db");
        let mut catalog = Catalog::open(&db).expect("open");
        catalog.seed_media_types().expect("seed");
        catalog
            .upsert_import_source("lib", &root_str, "folder")
            .expect("source");
        let (tx, _inbox) = mpsc::sync_channel(4);
        let ctx = WriterCtx {
            db_path: db.clone(),
            tx,
            jobs: JobRegistry::default(),
            models: Models::fixed(None, None),
            appraise: Default::default(),
            focus: Default::default(),
            cache_dir: None,
            workspace_dir: None,
            config: Arc::new(ConfigStore::in_memory()),
            graph_due: AtomicBool::new(false),
            stop: Arc::default(),
        };

        assert!(
            rescan_watched(&mut catalog, &ctx),
            "the first sight of the folder is a change"
        );
        assert!(
            !rescan_watched(&mut catalog, &ctx),
            "nothing moved, so nothing is persisted"
        );

        let source = catalog
            .source_info_by_root(&root_str)
            .expect("query")
            .expect("source");
        let rows = catalog.entries_for_source(source.id).expect("rows");
        assert_eq!(rows.len(), 2, "both files were indexed");
        let a = rows
            .iter()
            .find(|r| r.rel_path == "a.png")
            .expect("a.png")
            .asset_id;
        catalog.set_trashed(&[a], true).expect("trash a");
        for pass in 0..2 {
            assert!(
                !rescan_watched(&mut catalog, &ctx),
                "pass {pass}: a file in the Trash made an unchanged folder look changed"
            );
        }

        std::fs::write(root.join("b.png"), b"a different size now").expect("edit b");
        assert!(
            rescan_watched(&mut catalog, &ctx),
            "a real edit is still a change"
        );
        assert!(
            !rescan_watched(&mut catalog, &ctx),
            "and it is recorded once"
        );
    }

    /// ADR-0014: the backlog lane takes one quiet second in four — the backfills it gained with
    /// the plan (review B4) included. Three ticks leave a freshly scanned model unmeasured; the
    /// fourth measures it.
    #[test]
    fn the_idle_lane_works_one_tick_in_four() {
        let dir = tempfile::tempdir().expect("tmp");
        let root = dir.path().join("lib");
        std::fs::create_dir_all(&root).expect("mkdir");
        crate::appraise::testkit::write_obj(&root.join("crate.obj"));

        let db = dir.path().join("catalog.db");
        let mut catalog = Catalog::open(&db).expect("open");
        catalog.seed_media_types().expect("seed");
        let source = catalog
            .upsert_import_source("lib", &root.to_string_lossy(), "folder")
            .expect("source");
        catalog
            .record_crawl(
                source,
                None,
                &[lodestash_core::catalog::CrawlRecord {
                    rel_path: "crate.obj".into(),
                    name: "crate.obj".into(),
                    media_type: "model_3d".into(),
                    size_bytes: 1,
                    mtime: 1,
                    workspace_rel: None,
                    content_hash: None,
                }],
            )
            .expect("crawl");
        let (tx, _inbox) = mpsc::sync_channel(4);
        let ctx = WriterCtx {
            db_path: db.clone(),
            tx,
            jobs: JobRegistry::default(),
            models: Models::fixed(None, None),
            appraise: Default::default(),
            focus: Default::default(),
            cache_dir: Some(dir.path().join("cache")),
            workspace_dir: None,
            config: Arc::new(ConfigStore::in_memory()),
            graph_due: AtomicBool::new(false),
            stop: Arc::default(),
        };
        let mut lane = identify::IdleLane::new(&ctx);
        let pump = AtomicBool::new(false);
        let queued = |catalog: &Catalog| catalog.assets_needing_metrics(1).expect("queue").len();

        for tick in 1..identify::IDLE_DUTY_PERIOD {
            lane.tick(&mut catalog, &ctx, &pump);
            assert_eq!(
                queued(&catalog),
                1,
                "tick {tick} of four did the lane's work"
            );
        }
        lane.tick(&mut catalog, &ctx, &pump);
        assert_eq!(
            queued(&catalog),
            0,
            "the fourth tick did not measure the model"
        );
    }

    /// R4 (review M10): the idle lane resolved its embedders once, at the writer's start, so a
    /// model or runtime downloaded from Settings never reached auto-identify until a restart. It
    /// resolves a space that has none again after an install finishes — once, not every turn.
    #[test]
    fn the_idle_lane_picks_up_what_was_installed_while_it_ran() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = dir.path().join("catalog.db");
        let mut catalog = Catalog::open(&db).expect("open");
        catalog.seed_media_types().expect("seed");
        let resolves = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = |n: &Arc<std::sync::atomic::AtomicUsize>| {
            let n = n.clone();
            move || {
                n.fetch_add(1, Ordering::SeqCst);
                None
            }
        };
        let (tx, _inbox) = mpsc::sync_channel(4);
        let ctx = WriterCtx {
            db_path: db.clone(),
            tx,
            jobs: JobRegistry::default(),
            models: Models::resolving(counted(&resolves), counted(&resolves)),
            appraise: Default::default(),
            focus: Default::default(),
            cache_dir: Some(dir.path().join("cache")),
            workspace_dir: None,
            config: Arc::new(ConfigStore::in_memory()),
            graph_due: AtomicBool::new(false),
            stop: Arc::default(),
        };
        let mut lane = identify::IdleLane::new(&ctx);
        assert_eq!(resolves.load(Ordering::SeqCst), 2, "both spaces, at start");
        let pump = AtomicBool::new(false);
        // Other tests in this binary may finish an "install" too; what matters is that this one
        // is heard.
        lane.work(&mut catalog, &ctx, &pump);
        let before = resolves.load(Ordering::SeqCst);
        crate::models::installed_now();
        lane.work(&mut catalog, &ctx, &pump);
        assert!(
            resolves.load(Ordering::SeqCst) >= before + 2,
            "an install is not picked up by the lane"
        );
    }

    /// The embed and tag lanes run one slice at a time behind an in-flight flag that only the
    /// slice's result landing on the writer used to lower. A worker that panicked, had nothing
    /// to send, or found the writer gone must lower it too, or the lane never runs again.
    #[test]
    fn a_slice_that_never_reaches_the_writer_lowers_its_flag() {
        let flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(4);
        let up = || flag.load(Ordering::Relaxed);

        let panicked = spawn_slice(Inflight::raise(&flag), tx.clone(), || {
            panic!("the encoder blew up")
        })
        .join();
        assert!(panicked.is_err());
        assert!(!up(), "a panicked worker left its lane shut");

        spawn_slice(Inflight::raise(&flag), tx.clone(), || None)
            .join()
            .expect("join");
        assert!(!up(), "a slice with nothing to send left its lane shut");

        // Handed to the writer, the flag stays up: the writer lowers it when the result lands.
        let msg = || {
            Some(WriterMsg::EmbeddingsDone {
                stage: Stage::VisualEmbed,
                model_id: "m".into(),
                done: Vec::new(),
            })
        };
        spawn_slice(Inflight::raise(&flag), tx.clone(), msg)
            .join()
            .expect("join");
        assert!(up(), "the flag fell before the writer stored the slice");
        assert!(matches!(
            rx.try_recv(),
            Ok(WriterMsg::EmbeddingsDone { .. })
        ));

        drop(rx);
        spawn_slice(Inflight::raise(&flag), tx, msg)
            .join()
            .expect("join");
        assert!(
            !up(),
            "a slice sent to a writer that has gone left its lane shut"
        );
    }

    /// The idle probe used to *receive and discard* whatever it found, so a write arriving at that
    /// instant never ran and never replied. It is held now, delivered next, and delivered once.
    #[test]
    fn a_write_found_by_the_idle_probe_is_run_next_not_dropped() {
        let (tx, rx) = mpsc::channel();
        let mut inbox = Inbox { rx, held: None };
        let (reply, wait) = mpsc::channel();
        tx.send(WriterMsg::Op(Job {
            op: Op::ClearStaged,
            reply,
            origin: Origin::User,
            claim: Default::default(),
        }))
        .expect("send");
        assert!(inbox.waiting(), "the probe sees the queued write");
        assert!(
            inbox.waiting(),
            "probing again still holds exactly that one"
        );
        match inbox.next(std::time::Duration::ZERO) {
            Ok(WriterMsg::Op(job)) => job.reply.send(Ok(WriteResult::default())).expect("reply"),
            _ => panic!("the held write must come out next, ahead of any idle work"),
        }
        assert!(wait.recv().is_ok(), "its caller is answered");
        assert!(
            matches!(
                inbox.next(std::time::Duration::ZERO),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ),
            "and it is delivered once, not twice"
        );
    }
}

//! Approvals, the engine bridge, relink and retarget, and import / export history (UI-SPEC
//! §11.1, §11.6b, §11.7, §15, §16.1; v2 P7 API plan, slice 6c).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `bridge_status` — what an agent or the Unity plugin can reach.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BridgeStatus {
    /// The API is being served.
    pub live: bool,
    /// The loopback port it answers on (also in the handshake file); `null` when not served.
    pub port: Option<u16>,
    /// A bearer token exists for this session. The token itself is never in an answer.
    pub token_set: bool,
    /// Agent tools switched on, out of `tools_total`.
    pub tools_enabled: usize,
    pub tools_total: usize,
    /// An agent may receive asset bytes, not only metadata.
    pub bytes_released: bool,
    /// The producer agents write tags as; `null` when none is configured.
    pub agent_producer: Option<String>,
}

/// A folder to judge a relink against — `relink_preview`, `relink_source`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RelinkArgs {
    pub source_id: i64,
    /// The library's new folder: an absolute path to a folder that exists.
    pub path: String,
}

/// `missing_files` input: one library, and how many of its missing files to list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MissingFilesArgs {
    pub source_id: i64,
    /// How many to list, by path (default 50, maximum 500); `total` counts them all.
    pub limit: Option<usize>,
}

/// One asset of a library whose file a scan could not find (`asset_file.missing`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MissingFileRow {
    pub asset_id: i64,
    pub name: String,
    /// Where the catalog last had it, relative to the library's folder.
    pub rel_path: String,
    /// model_3d | texture | audio | image | sprite | material | font.
    pub media_type: String,
    pub size_bytes: Option<i64>,
}

/// `missing_files` — a library's assets whose files are missing, by path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MissingFiles {
    pub source_id: i64,
    /// Every missing file of the library, not only those listed.
    pub total: usize,
    pub files: Vec<MissingFileRow>,
}

/// A file — or the folder it is in now — to judge relinking one asset to:
/// `relink_asset_preview`, `relink_asset`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetRelinkArgs {
    pub asset_id: i64,
    /// An absolute path: the file, or a folder holding a file of the asset's file name.
    pub path: String,
}

/// What relinking one asset to a file would do, judged before anything is written. Identity
/// follows content (ADR-0025): only a file with the bytes the asset was catalogued with is the
/// same asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AssetRelinkVerdict {
    /// same | absorbs — `relink_asset` writes; or why it would not: different | unverified |
    /// held | outside | other_library | not_found | not_missing | in_pack | trashed |
    /// library_unavailable.
    pub verdict: String,
    /// `relink_asset` would write (`same`, `absorbs`).
    pub ok: bool,
    /// One sentence for the person: what would happen, or why not and what to do instead.
    pub message: String,
    /// The file judged — a folder resolves to the asset's file name in it; `null` when none.
    pub path: Option<String>,
    /// Its path inside the asset's library; `null` when it is not inside it.
    pub rel_path: Option<String>,
    /// The asset holding that path (`absorbs`: the untouched duplicate whose entry a relink
    /// removes; `held`: the asset that keeps it).
    pub other_id: Option<i64>,
    pub other_name: Option<String>,
}

/// A folder a library's missing files were in, and where it is now — `relink_folder_preview`,
/// `relink_folder` (UI-SPEC §11.1 "Missing files": a sub-folder moved by hand).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FolderRelinkArgs {
    pub source_id: i64,
    /// The folder the files were in, relative to the library's folder and `/`-separated, as
    /// `missing_files` lists their paths (`FantasyUIKit/Frames`). Every missing file under it, at
    /// any depth, is judged; `""` is the library's folder itself.
    pub from: String,
    /// Where that folder is now: an absolute path to a folder inside the same library. Each file
    /// is looked for at the same place under it (`from/deep/a.png` → `<path>/deep/a.png`).
    pub path: String,
}

/// Missing files a folder relink would leave missing, for one reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RelinkLeft {
    /// not_found (no file at its place in the folder) | different (other bytes) | held (its place
    /// is an asset with data of its own) | unverified (never read) | not_missing (its file is
    /// back where the catalog has it — a rescan clears the mark) | outside (its place leads out of
    /// the library).
    pub why: String,
    pub count: usize,
}

/// What relinking every missing file under a folder would do, judged before anything is written
/// — each file as `relink_asset_preview` judges one: only the bytes it was catalogued with are
/// the same asset (ADR-0025).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FolderRelinkVerdict {
    /// matched — `relink_folder` writes; or why it would write nothing: none (no file matched) |
    /// nothing_missing | outside | other_library | library_unavailable.
    pub verdict: String,
    /// `relink_folder` would write (`matched`: at least one file).
    pub ok: bool,
    /// One sentence for the person: how many would be relinked and how many would stay missing,
    /// or why none would and what to do instead.
    pub message: String,
    /// The folder judged, relative to the library's folder; `null` when it is not inside it.
    pub rel_path: Option<String>,
    /// Missing files under `from`.
    pub total: usize,
    /// Of them, those the folder holds with the bytes they were catalogued with — what
    /// `relink_folder` points at it, each keeping its identity.
    pub matched: usize,
    /// Of `matched`, those whose place an untouched duplicate holds; its entry is removed, as a
    /// single relink's take-over removes it.
    pub absorbs: usize,
    /// The rest, by reason — they stay missing, untouched.
    pub left: Vec<RelinkLeft>,
}

/// An archive to judge a retarget against — `retarget_preview`, `retarget_package`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RetargetArgs {
    pub package_id: i64,
    /// The pack's `.unitypackage` now: an absolute path to a file that exists.
    pub path: String,
}

/// How much of what the catalog holds the candidate accounts for. Reported, never a verdict.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MatchCount {
    /// Files (a relink) or entries by GUID (a retarget) the candidate has.
    pub matched: usize,
    /// How many the catalog holds.
    pub total: usize,
}

/// `recent_imports` / `recent_exports` input.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BatchesArgs {
    /// How many runs, newest first (default 4, maximum 50).
    pub limit: Option<usize>,
}

/// `recent_imports` input: [`BatchesArgs`] and a project to keep to.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportBatchesArgs {
    /// How many runs, newest first (default 4, maximum 50).
    pub limit: Option<usize>,
    /// Only this project's runs (the limit then counts them alone); omit for every project's.
    pub project_id: Option<i64>,
}

/// One import run into a project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportBatch {
    pub batch_id: String,
    pub project_id: i64,
    pub project_name: String,
    /// The in-project folder the files landed in, e.g. `Assets/Wildlife`; `""` when not known.
    pub dest: String,
    pub file_count: i64,
    /// Unix seconds.
    pub imported_at: i64,
}

/// `recent_imports`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportBatches {
    pub batches: Vec<ImportBatch>,
}

/// One export run to a folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExportBatch {
    pub batch_id: String,
    /// The folder the run wrote into.
    pub dest_path: String,
    /// Files written — what an undo would delete.
    pub files: i64,
    /// Unix seconds.
    pub exported_at: i64,
}

/// `recent_exports`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ExportBatches {
    pub batches: Vec<ExportBatch>,
}

/// One import or export run by id — `undo_import`, `undo_export`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BatchArgs {
    pub batch_id: String,
}

/// What an undo of a run did to the files it had copied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct UndoneBatch {
    /// Always `null`: undoing a run is not itself undoable.
    pub op_id: Option<i64>,
    /// Files this undo moved to the recycle bin from the project or the export folder — each
    /// still exactly as the run wrote it (ADR-0046). An export's file that was already gone counts
    /// here (gone is what undo wanted); an import's counts in `refused`. Records are not counted:
    /// a run whose files are dealt with is forgotten whole.
    pub changed: usize,
    pub gen: u64,
    /// Files left alone: no longer there, or outside the folder the run recorded.
    pub refused: usize,
    /// Files that should have gone and could not (in use, no permission).
    pub failed: usize,
    /// Files left on disk because they are originals — inside a library source root or the Unity
    /// Asset Store cache (the non-destructive invariant). Their records stay, so the run stays
    /// listed. Absent from an answer older than it: read as 0.
    #[serde(default)]
    pub kept: usize,
    /// Files left on disk because they changed since Lodestash wrote them — edited (in Unity,
    /// say), or another file now at that name (ADR-0046). Their records stay. Absent from an
    /// answer older than it: read as 0.
    #[serde(default)]
    pub kept_changed: usize,
    /// Files left on disk because they were recorded before this version kept what it wrote, so
    /// Lodestash cannot tell whether they changed (ADR-0046). Their records stay. Absent from an
    /// answer older than it: read as 0.
    #[serde(default)]
    pub kept_unverified: usize,
    /// Files left on disk because their drive has no recycle bin — undo never removes a file
    /// for good (ADR-0046, as Delete, ADR-0027). Their records stay. Absent from an answer older
    /// than it: read as 0.
    #[serde(default)]
    pub kept_no_bin: usize,
}

/// `approval_preview` (UI-SPEC §11.6b; ENGINE-API §2 "Server-side confirmation"): what a request
/// waiting on the person would do, worked out from the parked request against what the catalog
/// holds **now**. Reading it writes nothing, runs nothing and decides nothing — the job stays
/// `awaiting_approval` until `approve_job` or `deny_job`. Added 2026-12-01 (R9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalPreview {
    pub job_id: String,
    /// write_tags | review_tags | propose_vocabulary_changes | export | import.
    pub kind: String,
    /// The job's one-line summary (its jobs-tray label).
    pub label: String,
    /// Who asked: agent (what the gate parks is an agent's) | user | background.
    pub origin: String,
    /// When it was asked, Unix milliseconds.
    pub asked_at_ms: Option<i64>,
    /// What the change is credited to, as a source (`ai:<producer>`): the author of a tag write,
    /// the reviewer of a review, the proposer of vocabulary. `null` for an export or import.
    pub producer: Option<String>,
    /// Per asset, in the request's order: a tag write's or review's tag and caption changes; an
    /// export's or import's assets, with no tag changes. At most [`APPROVAL_PREVIEW_ASSETS`].
    pub assets: Vec<ApprovalAsset>,
    /// How many assets the request names; `assets` lists the first of them.
    pub assets_total: usize,
    /// A vocabulary proposal's changes, in its order; empty otherwise.
    pub vocabulary: Vec<ApprovalVocabularyChange>,
    /// Where an export's or import's files would go; `null` otherwise.
    pub files: Option<ApprovalFiles>,
}

/// Most assets an [`ApprovalPreview`] lists — a tag request's whole batch (ENGINE-API §8.3).
pub const APPROVAL_PREVIEW_ASSETS: usize = 100;

/// One asset of a waiting request, and what approving would do to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalAsset {
    pub asset_id: i64,
    /// Its name; `null` when the catalog no longer has it (approving would be refused).
    pub name: Option<String>,
    /// model_3d | texture | audio | image | sprite | material | font; `null` with `name`.
    pub media_type: Option<String>,
    /// A tag write's mode: append | replace_producer; `null` for any other request.
    pub mode: Option<String>,
    /// The associations it adds, removes or keeps — only of the source the request writes as (a
    /// write) or names (a review). Every other source's tags stay as they are: `other_tags`.
    pub tags: Vec<ApprovalTag>,
    /// The caption it would write, when that differs from the stored one; `null` when it leaves
    /// the caption as it is.
    pub description: Option<ApprovalDescription>,
    /// Tags other sources hold on the asset, which this request does not touch.
    pub other_tags: usize,
    /// The asset changed since the agent read it (its annotation revision moved): approving would
    /// be refused `revision_conflict` and write nothing.
    pub stale: bool,
}

/// One association a waiting request would change, or keep.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalTag {
    pub namespace: String,
    pub value: String,
    /// The association's source: the producer a write is credited to, or the one a review names.
    pub source: String,
    /// add (not there now) | remove (there now, gone after) | keep (there now and after: a write
    /// that repeats it, a review that accepts it).
    pub change: String,
    /// A review decision's reason; `null` for a write.
    pub reason: Option<String>,
}

/// A caption a waiting request would write.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalDescription {
    /// What is stored now; `null` when the asset has none.
    pub before: Option<String>,
    pub after: String,
}

/// One change a waiting vocabulary proposal asks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalVocabularyChange {
    /// trait | category.
    pub kind: String,
    /// A trait's `namespace:value`; a category's label.
    pub term: String,
    /// A trait's media type; `null` for every type, and for a category.
    pub scope: Option<String>,
    /// A trait taught to identification: later identify runs may propose it.
    pub teach: bool,
    /// A trait's usage note, or why a category is asked for.
    pub note: Option<String>,
    /// Where a category would go: its taxonomy's name, then its parent's path
    /// (`Starter / Nature/Rocks`); `null` for a trait.
    pub parent: Option<String>,
}

/// Where a waiting export or import would copy files to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ApprovalFiles {
    /// export | import.
    pub action: String,
    /// The export's folder, or the import's project and the folder in it.
    pub destination: String,
    /// Each asset's materials and textures come too.
    pub with_dependencies: bool,
}

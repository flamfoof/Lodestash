//! Catalog — SQLite-backed asset store.
//! Schema spec and invariants: docs/DATA-MODEL.md §2–10.
//!
//! Migration strategy: `PRAGMA user_version` tracks the schema version;
//! `apply_migrations` runs numbered SQL steps in order on first open.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use tracing::info;

use crate::error::{CoreError, Result};
use crate::fusion::rrf_fuse_scored;

/// One crawled file to persist — the crawl→catalog handoff (INGESTION.md §1).
#[derive(Debug, Clone)]
pub struct CrawlRecord {
    /// Path relative to the source root, `/`-separated for portability.
    pub rel_path: String,
    /// Display name (file stem).
    pub name: String,
    /// `media_type.code` (DATA-MODEL §2) — unclassified files are not persisted.
    pub media_type: String,
    pub size_bytes: i64,
    pub mtime: i64,
    /// For package-extracted files: path inside the extraction workspace (workspace-relative,
    /// `/`-separated). None for plain on-disk files.
    pub workspace_rel: Option<String>,
    /// BLAKE3 of the file contents — the exact-duplicate key (DATA-MODEL §6). `None` for
    /// package-extracted records (their files land in the workspace cache, not the source).
    pub content_hash: Option<String>,
}

/// A caller's classification of one in-pack manifest entry (DATA-MODEL §7 "In-pack assets", M14),
/// keyed by the entry's GUID. Core stays classification-free, exactly like [`CrawlRecord`]: the UI
/// runs `detect::by_extension` over each pathname and passes only the entries it could classify —
/// an unclassified entry is simply absent, so it never becomes a grid asset (the same invariant the
/// crawl enforces).
#[derive(Debug, Clone)]
pub struct InPackClass {
    /// Display name (file stem).
    pub name: String,
    /// `media_type.code`.
    pub media_type: String,
}

/// How many rows a package write (locators, in-pack asset mint) commits per transaction. Chunking
/// keeps a huge pack from holding the single write lock long enough to starve a concurrent
/// scan-persist ("database is locked").
const PKG_WRITE_CHUNK: usize = 500;

/// `record_crawl`'s per-file lookup: is this path already a row of this source? Runs once per
/// crawled file, so it must be an index search, not a walk of the source (M32, `idx_file_rel_path`).
/// One path's row. A path can hold a row whose file the person deleted (ADR-0027) beside the
/// asset a different file at that path became; the live one answers.
const CRAWL_LOOKUP_SQL: &str = "SELECT af.id, af.size_bytes, af.mtime, af.asset_id, a.content_hash,
            a.file_deleted_at IS NOT NULL
     FROM asset_file af JOIN asset a ON a.id = af.asset_id
     WHERE a.source_id = ?1 AND af.rel_path = ?2
     ORDER BY a.file_deleted_at IS NOT NULL, a.id DESC
     LIMIT 1";

/// [`CRAWL_LOOKUP_SQL`] before M33, when no row could be a deleted file — what a catalog a
/// migration test holds at an older version is crawled with.
const CRAWL_LOOKUP_SQL_PRE_33: &str = "SELECT af.id, af.size_bytes, af.mtime, af.asset_id,
            a.content_hash, 0
     FROM asset_file af JOIN asset a ON a.id = af.asset_id
     WHERE a.source_id = ?1 AND af.rel_path = ?2";

/// `materialize_in_pack_assets`' per-file update, keyed by the manifest path within one pack. Runs
/// once per extracted file (M32, `idx_pkgentry_path`).
const MATERIALIZE_SQL: &str = "UPDATE asset_file SET workspace_rel = ?3
     WHERE package_entry_id = (SELECT id FROM package_entry
         WHERE package_id = ?1 AND pathname = ?2)";

/// Where the catalog records an asset's own file ([`Catalog::file_location`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileLocation {
    /// A loose file of its source: `<root_path>/<rel_path>`.
    Source { root_path: String, rel_path: String },
    /// Extracted from a pack: `<workspace>/<workspace_rel>`.
    Workspace { workspace_rel: String },
    /// Inside a `.unitypackage` and nowhere else — the asset has no file of its own.
    InPack,
}

/// What `record_crawl` did with a batch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CrawlStats {
    pub inserted: usize,
    pub updated: usize,
    pub unchanged: usize,
    /// Deleted files found again at their own path with their content (ADR-0027): live again.
    pub revived: usize,
}

/// Catalog metadata for one `import_source` row — feeds the Settings Sources panel
/// (UI-SPEC §11.1) and the watcher (DATA-MODEL §6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    pub id: i64,
    pub name: String,
    pub root_path: String,
    pub kind: String,
    pub last_scanned_at: Option<i64>,
    pub watch_enabled: bool,
    pub asset_count: i64,
    /// `available` | `paused` | `unavailable` (M18). Derived by [`Catalog::refresh_source_health`],
    /// never authored by the user — `paused` is `watch_enabled` surfaced as a state.
    pub state: String,
    /// Unix seconds the root last resolved. Drives "unavailable since …" in the UI.
    pub last_seen_at: Option<i64>,
}

/// The answer to "what would relinking this source to that folder actually reach?" (UI-SPEC §11.1).
///
/// `total` counts the assets a relink can speak for — every one the source owns whose bytes are
/// expected under its root. Assets already extracted into the workspace cache are excluded from
/// both numbers, because moving the root does not move them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RelinkPreview {
    pub matched: i64,
    pub total: i64,
}

/// One export run, as the Recent-exports list reads it (FEATURES §7.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportBatch {
    pub batch_id: String,
    /// The folder the run wrote into. Absolute — an export goes wherever the user pointed it.
    pub dest_path: String,
    /// Files written, which is what undo would delete. Not the number of assets picked: a
    /// dependency closure turns one pick into several files.
    pub files: i64,
    pub exported_at: i64,
}

/// One import run into a registered project (UI-SPEC §16.1 Recent exports): every
/// `import_record` sharing a `batch_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportBatch {
    pub batch_id: String,
    pub project_id: i64,
    pub project_name: String,
    /// The first file's project-relative destination — the row reads its folder.
    pub sample_dest: Option<String>,
    pub file_count: i64,
    pub imported_at: i64,
}

/// What the `✓ in <project>` badge needs to know about one asset (DESIGN-GUIDELINES §7).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportState {
    /// Imported into the project that is active right now.
    pub in_active: bool,
    /// Imported here, but the source file has changed on disk since — the actionable state.
    pub stale: bool,
    /// How many *other* projects hold it. History, not a warning.
    pub others: i64,
}

/// Per-status asset counts (soft-deleted rows excluded). `unidentified` folds
/// `discovered|indexed` per DATA-MODEL §8.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatusCounts {
    pub unidentified: usize,
    pub identified: usize,
    pub confirmed: usize,
}

/// One asset awaiting an embedding (the embed worker's unit of work): the display text to
/// encode plus the pre-filter columns stored alongside its vector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbedJob {
    pub asset_id: i64,
    pub text: String,
    pub media_type_id: i64,
    pub source_id: i64,
}

/// One vector for [`Catalog::upsert_embeddings`].
#[derive(Debug, Clone, Copy)]
pub struct EmbeddingRow<'a> {
    pub asset_id: i64,
    /// `image`, `model_3d` or `audio`.
    pub modality: &'a str,
    pub media_type_id: Option<i64>,
    pub source_id: Option<i64>,
    pub vector: &'a [f32],
    /// The asset's zero-shot tags are scored off this vector (a picture's or a clip's; KANBAN R13,
    /// ADR-0043): when it replaces a different one — new bytes, or another model's — the tags read
    /// off the old one are stale, and the asset is queued for tags again.
    pub retags: bool,
}

/// A dirty asset the **vision** embedder can encode (SigLIP): a 2D image, or a 3D model that
/// gets multiview-rendered first. `media_code` tells the caller which path to take.
/// Where the job's bytes are, in the §7 precedence order — exactly one location applies:
/// `disk_path` for a true on-disk source file, `workspace_rel` for a package-extracted file (the
/// caller joins it onto the extraction workspace dir), or the in-pack locator
/// (`pack_path`+`pack_offset`+`pack_size`) for an asset whose bytes are still inside a
/// `.unitypackage` (DATA-MODEL §7 / M14) — the drain pulls that one payload into memory to identify
/// it without extracting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisualEmbedJob {
    pub asset_id: i64,
    pub disk_path: Option<String>,
    pub workspace_rel: Option<String>,
    pub media_type_id: i64,
    pub source_id: i64,
    /// `media_type.code` — `image`/`texture`/`sprite` decode directly, `model_3d` renders first.
    pub media_code: String,
    /// In-pack locator: absolute `.unitypackage` path holding this asset's payload.
    pub pack_path: Option<String>,
    pub pack_offset: Option<i64>,
    pub pack_size: Option<i64>,
    /// The file's extension (lowercased, no dot) — the decode-dispatch hint for an in-pack
    /// payload pulled into memory, where there is no path to read it from.
    pub ext: Option<String>,
    /// The library folder the asset belongs to (`import_source.root_path`). When the bytes cannot
    /// be read, whether this folder is there says which kind of failure it is.
    pub source_root: String,
    /// The asset's content stamp when the job was read — hash, size and mtime of its primary
    /// file. A result computed from this job is stored only while the asset still has it
    /// ([`Catalog::stamp_is_current`], review B7).
    pub stamp: String,
}

impl StatusCounts {
    pub fn total(&self) -> usize {
        self.unidentified + self.identified + self.confirmed
    }
}

/// One catalog row hydrated for the grid at startup (no disk access needed).
#[derive(Debug, Clone)]
pub struct HydratedAsset {
    /// `/`-separated path relative to the source root.
    pub rel_path: String,
    pub asset_id: i64,
    /// `media_type.code`.
    pub media_type: String,
    pub size_bytes: i64,
    pub mtime: i64,
    /// `asset.status` code.
    pub status: String,
    pub trashed: bool,
    /// 1..=5 stars; None = unrated (DATA-MODEL §12).
    pub rating: Option<u8>,
    pub metrics: AssetMetrics,
    /// BLAKE3 hash of the primary file; exact-dedup key (DATA-MODEL).
    pub content_hash: Option<String>,
}

/// Technical facets extracted from the file itself (DATA-MODEL §14). Every field is optional:
/// a facet may not apply to the media type, and extraction may fail on a file we still catalogue.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AssetMetrics {
    /// Triangles in a 3D model (all meshes, after triangulation).
    pub tri_count: Option<i64>,
    pub width_px: Option<i64>,
    pub height_px: Option<i64>,
    pub duration_ms: Option<i64>,
}

/// What one [`Catalog::apply_mapping_counted`] run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MappingRun {
    /// Assets a rule assigned a category to in this run.
    pub assigned: usize,
    /// Assets whose pinned (manual) assignment the run left alone.
    pub pinned_kept: usize,
    /// Live assets with no category in this taxonomy afterwards: no rule matched them.
    pub unassigned: usize,
    /// Enabled rules the run evaluated.
    pub rules_applied: usize,
    /// Enabled rules of a match type this build does not evaluate yet (`regex`, `embedding_knn`).
    pub rules_skipped: usize,
}

/// The measured facets M35 and M39 added (DATA-MODEL §14), kept apart from [`AssetMetrics`].
/// Each is `None` until measured, when it does not apply to the media type, and when the file
/// does not say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssetFacts {
    /// Distinct materials a 3D model's meshes use.
    pub material_count: Option<i64>,
    /// A sound's sample rate, in hertz.
    pub sample_rate_hz: Option<i64>,
    /// A sound's channel count: 1 mono, 2 stereo…
    pub channels: Option<i64>,
    /// How a picture stores a pixel: `rgba8`, `rgb8`, `l8`, `rgba16`, `rgb32f`… — or, for a
    /// DDS, its own format name (`bc7_unorm_srgb`).
    pub pixel_format: Option<String>,
    /// Distinct bones that skin a 3D model's meshes (`0`: not skinned). M39.
    pub bone_count: Option<i64>,
    /// How Unity samples a picture — `srgb` | `linear` — from the `.meta` beside its file; `None`
    /// with no `.meta`, or one that does not say. Never read from the pixels. M39.
    pub color_space: Option<String>,
}

/// The version of "measured" this build writes into `asset.metrics_version`. An asset measured
/// under an older one is measured again, lazily, by the idle lane
/// ([`Catalog::assets_needing_remeasure_within`]). Raise it when a facet is added, and say in
/// [`REMEASURE_MEDIA`] which media types the new facet applies to.
///
/// `1`: M35's material count, sample rate, channels and pixel format. `2`: M39's bones and
/// colour space.
pub const METRICS_VERSION: i64 = 2;

/// Per version, the media types a facet first measured at that version applies to — what the
/// re-measure queue lists an asset measured under an older version for. A sound measured at `1`
/// has nothing new at `2`, so it is not read again for it.
const REMEASURE_MEDIA: &[(i64, &str)] = &[
    (1, "'model_3d', 'audio', 'image', 'texture', 'sprite'"),
    (2, "'model_3d', 'image', 'texture', 'sprite'"),
];

impl AssetMetrics {
    fn from_row(row: &rusqlite::Row, first: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            tri_count: row.get(first)?,
            width_px: row.get(first + 1)?,
            height_px: row.get(first + 2)?,
            duration_ms: row.get(first + 3)?,
        })
    }
}

/// One asset as the agent-facing planes present it (ENGINE-API §3 `AssetSummary`, minus the
/// fields whose data doesn't exist yet — tags arrive with P4). Shared by REST and MCP so the two
/// can't describe an asset differently.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetSummaryRow {
    pub id: i64,
    pub uuid: String,
    /// The library (`import_source.id`) the asset belongs to.
    pub source_id: i64,
    pub name: String,
    /// `media_type.code`.
    pub media_type: String,
    /// Primary file's extension, lowercased (`fbx`, `png`, …).
    pub format: Option<String>,
    /// `asset.status` code.
    pub status: String,
    pub size_bytes: i64,
    pub package_id: Option<i64>,
    pub package_name: Option<String>,
    /// Absolute path of the primary file, or `None` for a package-extracted payload that only
    /// exists in the workspace (the caller joins `workspace_rel` onto its workspace dir).
    pub disk_path: Option<String>,
    pub workspace_rel: Option<String>,
    pub metrics: AssetMetrics,
    /// The facets M35 added — materials, sample rate, channels, pixel format.
    pub facts: AssetFacts,
    /// The asset's tags (ENGINE-API §3). Filled by [`Catalog::asset_summaries`] — an agent that
    /// has just written a tag has to be able to read it back, and this field answered `[]`
    /// unconditionally while the plane called that "interim, tagging is P4".
    pub tags: Vec<TagAssignment>,
}

/// An in-pack asset's place in its archive (ENGINE-API §8.2): the package file, the entry's guid —
/// which the tar header before the payload must name — the payload offset in the decompressed tar,
/// its size, and the primary file's extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InPackEntry {
    pub package_path: String,
    pub guid: String,
    pub offset: i64,
    pub size: i64,
    pub ext: String,
}

/// One asset's catalog identity for the UI join (grid read path).
#[derive(Debug, Clone)]
pub struct AssetIdentity {
    /// `/`-separated primary-file path relative to the source root.
    pub rel_path: String,
    pub asset_id: i64,
    /// `asset.status` code.
    pub status: String,
    pub trashed: bool,
    pub rating: Option<u8>,
    pub metrics: AssetMetrics,
    /// BLAKE3 hash of the primary file; exact-dedup key (DATA-MODEL).
    pub content_hash: Option<String>,
}

/// Which assets the appraisal queues should reach **first** (UI-SPEC §3).
///
/// Three tiers, in the order the spec names them: what is on screen right now, the rest of the
/// current filter, then everything else newest-first. Held in memory rather than written to a
/// column — it changes on every scroll, and a browse that dirties thousands of rows to record
/// where the eye is would be a write storm for a hint.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppraiseFocus {
    /// The page the user is looking at, in the order it is drawn.
    pub visible: Vec<i64>,
    /// The rest of the current filter, in the grid's own sort order. Capped by the caller.
    pub filtered: Vec<i64>,
}

impl AppraiseFocus {
    /// The `ORDER BY` the appraisal queues share, over an `asset` aliased `a` (or bare, when the
    /// query has no alias — pass `"id"`).
    ///
    /// Every queue orders by this one expression, which is the only reason "browsing re-orders the
    /// queue" is one change rather than eight: tags, embeddings, metrics, previews and dependency
    /// scans all have to move together, or an on-screen asset gets tagged and then waits behind
    /// 3,000 others for the embedding that would let it be promoted.
    ///
    /// The ids are `i64` read out of this same database and formatted by Rust, so they are inlined
    /// rather than bound — a bound list would need placeholders generated per call and threaded
    /// through eight different parameter tuples for no gain.
    ///
    /// With no focus it is `ORDER BY <col> DESC`: newest first, the spec's third tier, which is
    /// also what a user with no filter is most likely to want.
    fn order_by(&self, col: &str) -> String {
        let bucket = |ids: &[i64]| {
            ids.iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        match (self.visible.is_empty(), self.filtered.is_empty()) {
            (true, true) => format!("ORDER BY {col} DESC"),
            (false, true) => format!(
                "ORDER BY CASE WHEN {col} IN ({}) THEN 0 ELSE 1 END, {col} DESC",
                bucket(&self.visible)
            ),
            (true, false) => format!(
                "ORDER BY CASE WHEN {col} IN ({}) THEN 0 ELSE 1 END, {col} DESC",
                bucket(&self.filtered)
            ),
            (false, false) => format!(
                "ORDER BY CASE WHEN {col} IN ({}) THEN 0 WHEN {col} IN ({}) THEN 1 ELSE 2 END, {col} DESC",
                bucket(&self.visible),
                bucket(&self.filtered)
            ),
        }
    }
}

/// The fully-opened, migration-applied catalog database.
pub struct Catalog {
    pub(crate) conn: Connection,
    /// The database this catalog is, canonicalised — the key its resident vector snapshots are
    /// cached under (v1 plan S09). `None` for an in-memory catalog, which shares nothing with
    /// anyone and always builds its own.
    pub(crate) db_path: Option<std::path::PathBuf>,
    /// Appraisal queue order (UI-SPEC §3). Not persisted: it is where the user is looking, and
    /// that is only true for as long as they are looking there.
    appraise_focus: AppraiseFocus,
}

/// What an **Identify** kick may do to `embedding_dirty`, as one SQL fragment.
///
/// `embedding_dirty = 1` means *the vector is stale because the bytes changed*
/// ([`DATA-MODEL.md`](../../../docs/DATA-MODEL.md) §8) — and an asset only leaves `indexed` for
/// `identified` once it has an embedding with the flag **clear** plus a tag. Asking to re-identify
/// does not change any bytes, so raising the flag on an asset that already has a good vector
/// invalidates it for no reason, and nothing lowers it again until an embedder runs.
///
/// That is not hypothetical. On a machine where ONNX Runtime will not load (see `HANDOFF.md` §6),
/// a 200-asset agent-driven identify pass tagged 195 of them and promoted **none**: every one had
/// a usable embedding before the kick, the kick dirtied it, and no embedder existed to clean it —
/// so the flag stuck at 1 forever and the assets were *less* promotable after being identified
/// than before. The queue in [`Catalog::assets_needing_embedding`] still keys on the flag, so an
/// asset with **no** vector must still be flagged: that is exactly what this expression preserves.
const KEEP_GOOD_VECTOR: &str = "embedding_dirty = CASE
     WHEN EXISTS (SELECT 1 FROM asset_embedding e WHERE e.asset_id = asset.id)
             THEN embedding_dirty ELSE 1 END";

/// Which assets an appraisal pass may work on (v2 spec §4.6).
///
/// Every appraisal queue takes one, and so does the status reconcile — because one pass drains
/// all of them and a *scoped* kick must not drag the rest of the library through. Each queue
/// learned that separately, the expensive way: a kick on 64 images spent 20 minutes on unrelated
/// audio and previews while its own work took 342 ms.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AppraiseScope {
    /// The whole library.
    #[default]
    All,
    /// Exactly these assets. An empty list is **no** assets — never "everything".
    Assets(Vec<i64>),
    /// The assets of one `import_source`.
    Source(i64),
    /// The assets that came out of one `package`.
    Package(i64),
}

impl AppraiseScope {
    /// Does this scope name the whole library?
    pub fn is_all(&self) -> bool {
        matches!(self, Self::All)
    }

    /// Can no asset be in this scope? Only an explicit empty set is known to be empty without
    /// asking the catalog.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Assets(ids) if ids.is_empty())
    }

    /// The `AND …` clause that keeps a query inside this scope, over the `asset` table named
    /// `asset` (its alias, or `asset` itself). Empty for the whole library.
    ///
    /// Ids are inlined rather than bound: they are `i64`s the caller already holds, never user
    /// text, and a bound list would need placeholders generated per call.
    fn clause(&self, asset: &str) -> String {
        match self {
            Self::All => String::new(),
            Self::Assets(ids) if ids.is_empty() => "AND 0".to_string(),
            Self::Assets(ids) => format!(
                "AND {asset}.id IN ({})",
                ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
            ),
            Self::Source(id) => format!("AND {asset}.source_id = {id}"),
            Self::Package(id) => format!("AND {asset}.package_id = {id}"),
        }
    }
}

/// Every migration, in order: `(version, SQL)`. The runner applies each above the catalog's
/// `user_version` (DATA-MODEL §13); a gap in the numbers is harmless.
const MIGRATIONS: &[(u32, &str)] = &[
    (1, MIGRATION_01_BASE_SCHEMA),
    (2, MIGRATION_02_PACKAGES),
    (3, MIGRATION_03_PROJECTS_IMPORTS),
    (4, MIGRATION_04_RATING_PIPELINE),
    (5, MIGRATION_05_UI_SPEC_ALIGNMENT),
    (6, MIGRATION_06_PACKAGE_ENTRIES),
    (7, MIGRATION_07_PACKAGE_PINNED),
    (8, MIGRATION_08_EMBEDDINGS),
    (9, MIGRATION_09_ASSET_METRICS),
    (10, MIGRATION_10_DEPENDENCY_SCAN),
    (11, MIGRATION_11_TAGGING),
    (12, MIGRATION_12_FAVORITES),
    (13, MIGRATION_13_ONE_PACKAGE_PER_PATH),
    (14, MIGRATION_14_IN_PACK_ASSETS),
    (15, MIGRATION_15_VECTOR_PREVIEWS),
    (16, MIGRATION_16_OP_LOG),
    (17, MIGRATION_17_OP_LOG_REDO),
    (18, MIGRATION_18_SOURCE_STATE),
    (19, MIGRATION_19_EXPORT_HISTORY),
    (20, MIGRATION_20_UNPROJECTED_STAGING),
    (21, MIGRATION_21_STORE_PACK_LICENSE),
    (22, MIGRATION_22_DROP_BUILTIN_EDGES),
    (23, MIGRATION_23_KEEP_CACHED),
    (24, MIGRATION_24_REDIRTY_SWALLOWED_TAGS),
    (25, MIGRATION_25_FTS_OVER_A_VIEW),
    (26, MIGRATION_26_TAG_PROVENANCE),
    (27, MIGRATION_27_TAG_REQUEST_RECEIPTS),
    (28, MIGRATION_28_PREFAB_EVIDENCE),
    (29, MIGRATION_29_TEXTURE_ROLES),
    (30, MIGRATION_30_EMBEDDING_GENERATION),
    (31, MIGRATION_31_CATALOG_IDENTITY),
    (32, MIGRATION_32_LOOKUP_INDEXES),
    (33, MIGRATION_33_PROJECT_PREFS),
    (34, MIGRATION_34_STAGE_FAILURES),
    (35, MIGRATION_35_MORE_FACETS),
    (36, MIGRATION_36_DUPLICATE_DISMISSALS),
    (37, MIGRATION_37_NOTHING_TO_DRAW),
    (38, MIGRATION_38_EXACT_TAG_NAMESPACES),
    (39, MIGRATION_39_BONES_AND_COLOR_SPACE),
    (40, MIGRATION_40_ENTRY_COLOR_SPACE),
    (41, MIGRATION_41_NAME_KEY),
    (42, MIGRATION_42_TAG_REVIEWS),
    (43, MIGRATION_43_ENTRY_MEASURES),
    (44, MIGRATION_44_WRITTEN_FINGERPRINTS),
];

/// The data steps written in Rust, by version: each runs after its version's SQL, inside the same
/// transaction (so after the backup, and rolled back with the step). For a step that must agree
/// with a Rust rule exactly — SQL's `lower()` is ASCII only.
const DATA_STEPS: &[(u32, DataStep)] = &[(38, m38_exact_tag_namespaces)];

/// A migration's data step in Rust ([`DATA_STEPS`]).
type DataStep = fn(&Connection) -> Result<()>;

/// The schema version this build writes and reads: the last migration's number. A reader refuses
/// any other ([`Catalog::open_reader`]); a test pins it to the migration list.
pub const SCHEMA_VERSION: u32 = 44;

/// Columns a catalog at or past a version must have, as `(version, table, column, definition)`,
/// the definition exactly as that version's step declares it. `user_version` alone cannot prove a
/// step ran: the `exact_tag` step was briefly numbered 39 before it became M38, so a catalog that
/// reached v39 under that build never ran this build's M39. A writing open adds what is missing
/// ([`Catalog::repair_missing_columns`]); a reader refuses ([`CoreError::SchemaIncomplete`]).
/// Only a step that adds nullable columns belongs here — re-adding one changes no row.
const EXPECTED_COLUMNS: &[(u32, &str, &str, &str)] = &[
    (39, "asset", "bone_count", "INTEGER"),
    (
        39,
        "asset",
        "color_space",
        "TEXT CHECK (color_space IN ('srgb', 'linear'))",
    ),
    (
        40,
        "package_entry",
        "color_space",
        "TEXT CHECK (color_space IN ('srgb', 'linear'))",
    ),
    // Not nullable, but defaulted: re-adding it reads every pack as behind, which is what a
    // catalog that never ran M40 is — the background lane catches it up.
    (
        40,
        "package",
        "entry_meta_version",
        "INTEGER NOT NULL DEFAULT 0",
    ),
    // A re-added key is NULL everywhere, which is what a catalog that never ran M41 is — the
    // idle lane backfills it, and the reads take the Rust path until it has.
    (41, "asset", "name_key", "TEXT"),
    (43, "package_entry", "width_px", "INTEGER"),
    (43, "package_entry", "height_px", "INTEGER"),
    (43, "package_entry", "duration_ms", "INTEGER"),
    // A re-added fingerprint is NULL, which is what a record from before M44 is: kept by undo,
    // never replaced by an overwrite (ADR-0046).
    (44, "import_record", "written_size", "INTEGER"),
    (44, "import_record", "written_hash", "TEXT"),
    (44, "import_record", "meta_size", "INTEGER"),
    (44, "import_record", "meta_hash", "TEXT"),
    (44, "export_record", "written_size", "INTEGER"),
    (44, "export_record", "written_hash", "TEXT"),
];

/// Tables a catalog at or past a version must have, as `(version, table, that version's step)` —
/// [`EXPECTED_COLUMNS`]' twin for a step that adds a whole table, which `ALTER TABLE` cannot
/// re-add. A step listed here creates only what is missing (`IF NOT EXISTS`), so a writing open
/// runs it again to repair a catalog whose version says it ran ([`Catalog::repair_missing_columns`]);
/// a reader refuses ([`CoreError::SchemaIncomplete`]). Only a step that adds new tables (and their
/// indexes) and changes no row belongs here.
const EXPECTED_TABLES: &[(u32, &str, &str)] = &[(42, "tag_review", MIGRATION_42_TAG_REVIEWS)];

/// The [`EXPECTED_TABLES`] entries the catalog on `conn` should have, by its version, and lacks.
fn missing_tables(conn: &Connection) -> Result<Vec<&'static (u32, &'static str, &'static str)>> {
    let version: u32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|e| CoreError::Catalog(format!("user_version query: {e}")))?;
    let mut missing = Vec::new();
    for expected in EXPECTED_TABLES {
        let &(since, table, _) = expected;
        if since > version {
            continue;
        }
        let present: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
                params![table],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("schema check {table}: {e}")))?;
        if !present {
            missing.push(expected);
        }
    }
    Ok(missing)
}

/// What a catalog's version says it has and it lacks: [`missing_tables`] then
/// [`missing_columns`], each named `table` or `table.column`.
fn missing_schema(conn: &Connection) -> Result<Vec<String>> {
    let mut missing: Vec<String> = missing_tables(conn)?
        .iter()
        .map(|(_, table, _)| format!("table {table}"))
        .collect();
    missing.extend(
        missing_columns(conn)?
            .iter()
            .map(|(_, table, column, _)| format!("{table}.{column}")),
    );
    Ok(missing)
}

/// The [`EXPECTED_COLUMNS`] entries the catalog on `conn` should have, by its version, and lacks.
fn missing_columns(
    conn: &Connection,
) -> Result<Vec<&'static (u32, &'static str, &'static str, &'static str)>> {
    let version: u32 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|e| CoreError::Catalog(format!("user_version query: {e}")))?;
    let mut missing = Vec::new();
    for expected in EXPECTED_COLUMNS {
        let &(since, table, column, _) = expected;
        if since > version {
            continue;
        }
        let present: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
                params![table, column],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("schema check {table}.{column}: {e}")))?;
        if !present {
            missing.push(expected);
        }
    }
    Ok(missing)
}

/// How many v2-era `<catalog>.v<N>.bak` files (`N` > [`LAST_V1_SCHEMA`]) a migration leaves
/// beside the catalog. v1-era backups are not counted: they are never pruned.
const KEEP_BACKUPS: usize = 2;

/// The newest schema a v1 build (`main`) writes. A backup taken from this version or below is
/// the catalog as v1 last left it — the only real way back to v1, which opens a newer catalog for
/// writing without complaint — so [`prune_backups`] never removes one (DATA-MODEL §13).
const LAST_V1_SCHEMA: u32 = 31;

/// How old a `<catalog>.v<N>.bak.partial…` file must be before a later open sweeps it. A partial
/// that young may belong to another connection backing up right now.
const STALE_PARTIAL: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// The directory holding `path`. `Path::parent` answers `Some("")` — not `None` — for a bare file
/// name, and `""` cannot be listed, so a catalog named by a bare relative path failed to open.
fn folder_of(path: &Path) -> &Path {
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    }
}

/// Keep `just_written` and the newest other v2-era backups of `name` in `dir`, [`KEEP_BACKUPS`]
/// v2-era backups in all, and sweep partials an interrupted backup left behind. A v1-era backup
/// (schema ≤ [`LAST_V1_SCHEMA`]) is never pruned and does not count toward the rotation: two
/// interrupted upgrades or two later schema bumps used to delete `<catalog>.v31.bak`, the one way
/// back to v1.
///
/// "Newest" is by modification time, not by schema number: a catalog restored from an older copy
/// migrates again and writes a backup with a *lower* number than the ones already there, and
/// ranking by number deleted the file that had just been written. Housekeeping only — nothing
/// here can fail the open, so every failure is logged and skipped.
fn prune_backups(dir: &Path, name: &str, just_written: &Path) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::warn!(dir = %dir.display(), %e, "could not list the catalog's backups; none pruned");
            return;
        }
    };
    let prefix = format!("{name}.v");
    let mut others: Vec<(std::time::SystemTime, u32, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = file.strip_prefix(&prefix) else {
            continue;
        };
        let path = entry.path();
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        if let Some(version) = rest
            .strip_suffix(".bak")
            .and_then(|v| v.parse::<u32>().ok())
        {
            if version > LAST_V1_SCHEMA
                && Some(entry.file_name().as_os_str()) != just_written.file_name()
            {
                others.push((modified, version, path));
            }
        } else if rest.contains(".bak.partial")
            && modified.elapsed().is_ok_and(|age| age > STALE_PARTIAL)
        {
            if let Err(e) = std::fs::remove_file(&path) {
                tracing::warn!(path = %path.display(), %e, "a stale partial backup could not be removed");
            }
        }
    }
    // Newest first; two written in the same instant fall back to the higher schema number.
    others.sort_unstable_by_key(|(modified, version, _)| std::cmp::Reverse((*modified, *version)));
    // The backup just written takes one of the rotation's places only when it is in the rotation.
    let just_written_rotates = just_written
        .file_name()
        .and_then(|f| f.to_str())
        .and_then(|f| f.strip_prefix(&prefix))
        .and_then(|rest| rest.strip_suffix(".bak"))
        .and_then(|v| v.parse::<u32>().ok())
        .is_some_and(|v| v > LAST_V1_SCHEMA);
    let keep_others = KEEP_BACKUPS.saturating_sub(usize::from(just_written_rotates));
    for (_, _, old) in others.into_iter().skip(keep_others) {
        if let Err(e) = std::fs::remove_file(&old) {
            tracing::warn!(path = %old.display(), %e, "an old catalog backup could not be pruned");
        }
    }
}

impl Catalog {
    /// Open the catalog at `path`, creating it when missing, and migrate it to [`SCHEMA_VERSION`]
    /// (DATA-MODEL §13 "Lifecycle"). An existing catalog is copied to `<file>.v<from>.bak` before
    /// the first migration step touches it. A catalog a newer build wrote is refused with
    /// [`CoreError::SchemaTooNew`] and left exactly as it was.
    pub fn open(path: &Path) -> Result<Self> {
        let conn =
            Connection::open(path).map_err(|e| CoreError::Catalog(format!("open failed: {e}")))?;

        configure_connection(&conn)?;
        let mut catalog = Self {
            conn,
            db_path: Some(std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())),
            appraise_focus: AppraiseFocus::default(),
        };
        let from = catalog.schema_version()?;
        refuse_newer(from)?;
        if from < SCHEMA_VERSION {
            catalog.backup_before_migration(path, from)?;
        }
        catalog.apply_migrations()?;
        // Another build may have moved the file on while this one waited for the lock.
        refuse_newer(catalog.schema_version()?)?;
        Ok(catalog)
    }

    /// Copy a catalog at schema `from` to `<file>.v<from>.bak` before a migration changes it, and
    /// keep only the newest [`KEEP_BACKUPS`] v2-era ones and every v1-era one ([`prune_backups`]).
    /// `None` when there is nothing to keep: a new, empty file (`from == 0`), one already
    /// current, or one another connection has already begun migrating (that connection took the
    /// backup).
    ///
    /// `VACUUM INTO` reads one consistent snapshot even while another connection writes (WAL), and
    /// it writes a complete database, so a backup is either whole or absent: it goes to a temporary
    /// name first and is renamed into place. The temporary name is this connection's own — two
    /// connections opening one old catalog used to share it, and the second `VACUUM INTO` failed
    /// on the first's file. A snapshot that is no longer at `from` (the other connection got its
    /// first step in before this one's read) is discarded rather than filed under the old version.
    ///
    /// Failing to **take** the backup fails the open: the migration must not run without it.
    /// Failing to prune older ones does not.
    fn backup_before_migration(&self, path: &Path, from: u32) -> Result<Option<PathBuf>> {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        if from == 0 || from >= SCHEMA_VERSION {
            return Ok(None);
        }
        let name = path
            .file_name()
            .ok_or_else(|| CoreError::Catalog(format!("no file name in {}", path.display())))?
            .to_string_lossy()
            .into_owned();
        let dir = folder_of(path);
        let backup = dir.join(format!("{name}.v{from}.bak"));
        let partial = dir.join(format!(
            "{name}.v{from}.bak.partial-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        info!(from, backup = %backup.display(), "backing up the catalog before migrating it");
        let discard = |partial: &Path| {
            let _ = std::fs::remove_file(partial);
        };
        if let Err(e) = self
            .conn
            .execute("VACUUM INTO ?1", params![partial.to_string_lossy()])
        {
            discard(&partial);
            return Err(CoreError::Catalog(format!("backup before migration: {e}")));
        }
        let snapshot_version: Result<u32> =
            Connection::open_with_flags(&partial, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .and_then(|c| c.pragma_query_value(None, "user_version", |r| r.get(0)))
                .map_err(|e| CoreError::Catalog(format!("backup before migration: verify: {e}")));
        match snapshot_version {
            Ok(v) if v == from => {}
            Ok(_) => {
                discard(&partial);
                return Ok(None);
            }
            Err(e) => {
                discard(&partial);
                return Err(e);
            }
        }
        if let Err(e) = std::fs::rename(&partial, &backup) {
            discard(&partial);
            // A connection racing this one filed the same snapshot a moment ago: that one stands.
            if !backup.is_file() {
                return Err(e.into());
            }
        }
        prune_backups(dir, &name, &backup);
        Ok(Some(backup))
    }

    /// In-memory catalog (tests / CLI dry-run).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()
            .map_err(|e| CoreError::Catalog(format!("in-memory open failed: {e}")))?;
        configure_connection(&conn)?;
        let mut catalog = Self {
            conn,
            db_path: None,
            appraise_focus: AppraiseFocus::default(),
        };
        catalog.apply_migrations()?;
        Ok(catalog)
    }

    /// This catalog's identity (M31): random, minted when the schema reached v31, stable for the
    /// life of the file wherever it is moved.
    pub fn catalog_id(&self) -> Result<String> {
        self.conn
            .query_row(
                "SELECT value FROM catalog_meta WHERE key = 'catalog_id'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("catalog_id: {e}")))
    }

    pub fn schema_version(&self) -> Result<u32> {
        self.conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|e| CoreError::Catalog(format!("user_version query: {e}")))
    }

    /// Rows this connection has changed since it opened (SQLite's `total_changes`). The writer
    /// compares it across a turn to tell a committed write from a turn that changed nothing
    /// (ADR-0016).
    pub fn total_changes(&self) -> u64 {
        self.conn.total_changes()
    }

    /// SQLite's `PRAGMA data_version`: it changes when **another** connection commits to this
    /// file — never for this connection's own writes, which [`Self::total_changes`] counts. The
    /// writer reads both, so a turn that wrote through a second connection (a crawl's persist)
    /// is still seen as a change.
    pub fn data_version(&self) -> Result<i64> {
        self.conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("data_version: {e}")))
    }

    fn apply_migrations(&mut self) -> Result<()> {
        self.apply_migrations_up_to(u32::MAX)?;
        self.repair_missing_columns()
    }

    /// Add any [`EXPECTED_COLUMNS`] entry a catalog at or past its version lacks (DATA-MODEL §13
    /// "Lifecycle"). The version says the step ran; the columns say whether it was **this**
    /// build's step — a catalog that reached v39 under the build that numbered the `exact_tag`
    /// step 39 skipped both M38 and the bones-and-colour-space M39. Each fix only adds a nullable
    /// column, so no row changes and nothing needs a backup; a catalog that needs none takes no
    /// write lock. Under the write lock the check runs again, as a migration step's does.
    fn repair_missing_columns(&mut self) -> Result<()> {
        if missing_schema(&self.conn)?.is_empty() {
            return Ok(());
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| CoreError::Catalog(format!("schema repair begin: {e}")))?;
        for &(version, table, step) in missing_tables(&tx)? {
            tracing::warn!(
                version,
                table,
                "the catalog's version says this table exists and it does not — creating it"
            );
            tx.execute_batch(step)
                .map_err(|e| CoreError::Catalog(format!("schema repair {table}: {e}")))?;
        }
        for &(version, table, column, definition) in missing_columns(&tx)? {
            tracing::warn!(
                version,
                table,
                column,
                "the catalog's version says this column exists and it does not — adding it"
            );
            tx.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN {column} {definition};"
            ))
            .map_err(|e| CoreError::Catalog(format!("schema repair {table}.{column}: {e}")))?;
            if (table, column) == ("asset", "name_key") {
                tx.execute_batch(
                    "CREATE INDEX IF NOT EXISTS idx_asset_name_key ON asset(name_key);",
                )
                .map_err(|e| CoreError::Catalog(format!("schema repair name key index: {e}")))?;
            }
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("schema repair commit: {e}")))
    }

    /// Run pending migrations up to and including `max_version` (tests use this to
    /// build a fixture at an older schema, then re-run to exercise one migration's
    /// data steps). Each migration runs inside its own transaction (DATA-MODEL §13).
    ///
    /// Each step takes the write lock first (`BEGIN IMMEDIATE`) and reads `user_version` again
    /// under it: another connection — a second process opening the same file — may have applied
    /// the step while this one waited, and a step applied twice fails (`ALTER TABLE … ADD COLUMN`
    /// is not idempotent) or worse, applies its data step twice.
    ///
    /// A **new** file — version 0, nothing in it — is built in one transaction instead
    /// ([`Self::create_fresh`]): the steps are the same, and there is nothing for a step's own
    /// commit to keep safe.
    fn apply_migrations_up_to(&mut self, max_version: u32) -> Result<()> {
        if self.schema_version()? == 0 {
            self.create_fresh(max_version)?;
        }
        for &(version, sql) in MIGRATIONS {
            if version > max_version {
                break;
            }
            // Unlocked first look: an up-to-date catalog takes no write lock to open.
            if self.schema_version()? >= version {
                continue;
            }
            let tx = self
                .conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| CoreError::Catalog(format!("migration {version} begin: {e}")))?;
            let current: u32 = tx
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .map_err(|e| CoreError::Catalog(format!("migration {version} version: {e}")))?;
            if current >= version {
                continue; // applied by another connection while this one waited; rolls back
            }
            info!(version, "applying schema migration");
            tx.execute_batch(sql)
                .map_err(|e| CoreError::Catalog(format!("migration {version} failed: {e}")))?;
            for &(_, step) in DATA_STEPS.iter().filter(|(v, _)| *v == version) {
                step(&tx)?;
            }
            // PRAGMA user_version cannot be parameterised — format is safe (u32 literal).
            tx.execute_batch(&format!("PRAGMA user_version = {version};"))
                .map_err(|e| CoreError::Catalog(format!("set user_version: {e}")))?;
            tx.commit()
                .map_err(|e| CoreError::Catalog(format!("migration {version} commit: {e}")))?;
        }
        Ok(())
    }

    /// Build a new, empty catalog to `max_version` in **one** transaction (V2-Q1): every
    /// migration and data step in order, `user_version` set once, one commit. A step's own
    /// transaction protects the rows an existing catalog already holds; a new file holds none, and
    /// 43 write transactions to create one were what a fresh engine waited on before `Ready`. Under
    /// the write lock the file is looked at again: another connection may have begun building it
    /// (or it was never empty — a file at version 0 with tables in it), and then nothing is done
    /// here; the step-by-step loop that follows takes it from wherever it is.
    fn create_fresh(&mut self, max_version: u32) -> Result<()> {
        let fail = |what: &str, e: rusqlite::Error| {
            CoreError::Catalog(format!("creating the catalog: {what}: {e}"))
        };
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| fail("begin", e))?;
        let version: u32 = tx
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|e| fail("version", e))?;
        let objects: i64 = tx
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))
            .map_err(|e| fail("schema", e))?;
        if version != 0 || objects != 0 {
            return Ok(()); // not new after all; rolls back
        }
        let mut reached = 0;
        for &(version, sql) in MIGRATIONS.iter().take_while(|(v, _)| *v <= max_version) {
            tx.execute_batch(sql)
                .map_err(|e| CoreError::Catalog(format!("migration {version} failed: {e}")))?;
            for &(_, step) in DATA_STEPS.iter().filter(|(v, _)| *v == version) {
                step(&tx)?;
            }
            reached = version;
        }
        if reached == 0 {
            return Ok(());
        }
        info!(version = reached, "created a new catalog");
        // PRAGMA user_version cannot be parameterised — format is safe (u32 literal).
        tx.execute_batch(&format!("PRAGMA user_version = {reached};"))
            .map_err(|e| fail("set user_version", e))?;
        tx.commit().map_err(|e| fail("commit", e))
    }

    /// Seed the static `media_type` lookup rows (idempotent).
    pub fn seed_media_types(&self) -> Result<()> {
        const TYPES: &[(&str, &str)] = &[
            ("model_3d", "3D Model"),
            ("texture", "Texture"),
            ("audio", "Audio"),
            ("image", "Image"),
            ("sprite", "Sprite (Animated 2D)"),
            ("material", "Material"),
            ("font", "Font"),
        ];
        for (code, label) in TYPES {
            self.conn
                .execute(
                    "INSERT OR IGNORE INTO media_type (code, label) VALUES (?1, ?2)",
                    params![code, label],
                )
                .map_err(|e| CoreError::Catalog(format!("seed media_type: {e}")))?;
        }
        Ok(())
    }

    /// One-time M5 data step driven by the app after open: copy the interim config
    /// blacklists (`LibraryProject.blacklist`) into `import_source.blacklist`, matched
    /// by `root_path`. Only fills sources that have no catalog blacklist yet — the
    /// catalog column is authoritative afterwards (DATA-MODEL §13). Returns how many
    /// sources were updated.
    pub fn adopt_config_blacklists(&self, entries: &[(String, String)]) -> Result<usize> {
        let mut updated = 0;
        for (root_path, blacklist_json) in entries {
            updated += self
                .conn
                .execute(
                    "UPDATE import_source SET blacklist = ?2
                     WHERE root_path = ?1 AND blacklist IS NULL",
                    params![root_path, blacklist_json],
                )
                .map_err(|e| CoreError::Catalog(format!("adopt blacklist: {e}")))?;
        }
        Ok(updated)
    }

    /// Flag one live asset for re-identification — the per-card ✦ (KANBAN B11b). The next
    /// appraise pass that sees it (a kicked Identify pass, or auto-identify) re-embeds and
    /// re-tags it and promotes the result.
    pub fn mark_for_identify(&self, asset_id: i64) -> Result<()> {
        self.conn
            .execute(
                &format!(
                    "UPDATE asset SET {KEEP_GOOD_VECTOR}, tags_dirty = 1, updated_at = ?2
                     WHERE id = ?1 AND deleted_at IS NULL"
                ),
                params![asset_id, unix_now()],
            )
            .map_err(|e| CoreError::Catalog(format!("mark_for_identify: {e}")))?;
        Ok(())
    }

    /// Find-or-create an `import_source` by `root_path`; returns its id. The name is
    /// only set on insert (renames are a user action, not a scan side effect).
    pub fn upsert_import_source(&self, name: &str, root_path: &str, kind: &str) -> Result<i64> {
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM import_source WHERE root_path = ?1",
                params![root_path],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("source lookup: {e}")))?;
        if let Some(id) = existing {
            return Ok(id);
        }
        self.conn
            .execute(
                "INSERT INTO import_source (uuid, name, root_path, kind) VALUES (?1, ?2, ?3, ?4)",
                params![uuid::Uuid::new_v4().to_string(), name, root_path, kind],
            )
            .map_err(|e| CoreError::Catalog(format!("source insert: {e}")))?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Metadata for every `import_source` row, with a live asset count.
    pub fn source_infos(&self) -> Result<Vec<SourceInfo>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT s.id, s.name, s.root_path, s.kind, s.last_scanned_at, s.watch_enabled,
                        COUNT(a.id) AS asset_count, s.state, s.last_seen_at
                 FROM import_source s
                 LEFT JOIN asset a ON a.source_id = s.id AND a.deleted_at IS NULL
                 GROUP BY s.id, s.name, s.root_path, s.kind, s.last_scanned_at, s.watch_enabled,
                          s.state, s.last_seen_at
                 ORDER BY s.name",
            )
            .map_err(|e| CoreError::Catalog(format!("source infos prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(SourceInfo {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    root_path: r.get(2)?,
                    kind: r.get(3)?,
                    last_scanned_at: r.get(4)?,
                    watch_enabled: r.get::<_, i64>(5)? != 0,
                    asset_count: r.get::<_, i64>(6)?,
                    state: r.get(7)?,
                    last_seen_at: r.get(8)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("source infos query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("source infos row: {e}")))
    }

    /// Metadata for one source by its absolute root path, if it exists.
    pub fn source_info_by_root(&self, root_path: &str) -> Result<Option<SourceInfo>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT s.id, s.name, s.root_path, s.kind, s.last_scanned_at, s.watch_enabled,
                        COUNT(a.id) AS asset_count, s.state, s.last_seen_at
                 FROM import_source s
                 LEFT JOIN asset a ON a.source_id = s.id AND a.deleted_at IS NULL
                 WHERE s.root_path = ?1
                 GROUP BY s.id, s.name, s.root_path, s.kind, s.last_scanned_at, s.watch_enabled,
                          s.state, s.last_seen_at",
            )
            .map_err(|e| CoreError::Catalog(format!("source info prep: {e}")))?;
        let row = stmt
            .query_row(params![root_path], |r| {
                Ok(SourceInfo {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    root_path: r.get(2)?,
                    kind: r.get(3)?,
                    last_scanned_at: r.get(4)?,
                    watch_enabled: r.get::<_, i64>(5)? != 0,
                    asset_count: r.get::<_, i64>(6)?,
                    state: r.get(7)?,
                    last_seen_at: r.get(8)?,
                })
            })
            .optional()
            .map_err(|e| CoreError::Catalog(format!("source info row: {e}")))?;
        Ok(row)
    }

    /// Enable or disable filesystem watching for one source.
    pub fn set_source_watch(&self, source_id: i64, enabled: bool) -> Result<()> {
        self.conn
            .execute(
                "UPDATE import_source SET watch_enabled = ?2 WHERE id = ?1",
                params![source_id, enabled as i64],
            )
            .map_err(|e| CoreError::Catalog(format!("set source watch: {e}")))?;
        Ok(())
    }

    /// Find-or-create a `package` row by `package_path` — the archive on disk *is* the pack
    /// (M13), so the same file found again through a different source is the same row. The
    /// browse-only population of DATA-MODEL §7 (`asset_count`/`unpacked_at` stay NULL until
    /// ingest); a later sighting fills in a publisher/category the first one didn't know.
    pub fn upsert_package(
        &self,
        source_id: i64,
        package_path: &str,
        name: &str,
        publisher: Option<&str>,
        category: Option<&str>,
    ) -> Result<i64> {
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM package WHERE package_path = ?1",
                params![package_path],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("package lookup: {e}")))?;
        if let Some(id) = existing {
            self.conn
                .execute(
                    "UPDATE package SET publisher = COALESCE(publisher, ?2),
                                        category  = COALESCE(category, ?3)
                      WHERE id = ?1",
                    params![id, publisher, category],
                )
                .map_err(|e| CoreError::Catalog(format!("package fill: {e}")))?;
            return Ok(id);
        }
        self.conn
            .execute(
                "INSERT INTO package (uuid, source_id, package_path, name, publisher, category)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    uuid::Uuid::new_v4().to_string(),
                    source_id,
                    package_path,
                    name,
                    publisher,
                    category
                ],
            )
            .map_err(|e| CoreError::Catalog(format!("package insert: {e}")))?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The root path of the `import_source` a package belongs to — what the UI must track as a
    /// (pack-only) scan root for the package's in-pack assets to hydrate into the grid (M14).
    pub fn package_source_root(&self, package_id: i64) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT s.root_path FROM package p
                   JOIN import_source s ON s.id = p.source_id
                  WHERE p.id = ?1",
                params![package_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("package source root: {e}")))
    }

    /// Stamp a package as unpacked with its ingested asset count (DATA-MODEL §7).
    pub fn mark_package_unpacked(&self, package_id: i64, asset_count: usize) -> Result<()> {
        self.conn
            .execute(
                "UPDATE package SET asset_count = ?2, unpacked_at = ?3 WHERE id = ?1",
                params![package_id, asset_count as i64, unix_now()],
            )
            .map_err(|e| CoreError::Catalog(format!("package unpacked: {e}")))?;
        Ok(())
    }

    /// Persist one source's crawl into `asset` + `asset_file`, incrementally:
    /// new rel_path ⇒ insert (status `discovered`); same `(size, mtime)` ⇒ untouched;
    /// changed ⇒ update the file row and mark the asset dirty (DATA-MODEL §6).
    /// New assets get `package_id` when the batch came out of a package (DATA-MODEL §7).
    /// One transaction per call; also stamps `import_source.last_scanned_at`.
    pub fn record_crawl(
        &mut self,
        source_id: i64,
        package_id: Option<i64>,
        records: &[CrawlRecord],
    ) -> Result<CrawlStats> {
        let now = unix_now();
        let mut stats = CrawlStats::default();
        let version = self.schema_version()?;

        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("record_crawl begin: {e}")))?;
        {
            // media_type code → id, resolved once per batch.
            let mut type_ids: HashMap<String, i64> = HashMap::new();
            {
                let mut stmt = tx
                    .prepare("SELECT code, id FROM media_type")
                    .map_err(|e| CoreError::Catalog(format!("media_type prep: {e}")))?;
                let rows = stmt
                    .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                    .map_err(|e| CoreError::Catalog(format!("media_type query: {e}")))?;
                for row in rows {
                    let (code, id) =
                        row.map_err(|e| CoreError::Catalog(format!("media_type row: {e}")))?;
                    type_ids.insert(code, id);
                }
            }

            let lookup_sql = if version >= 33 {
                CRAWL_LOOKUP_SQL
            } else {
                CRAWL_LOOKUP_SQL_PRE_33
            };
            let mut lookup = tx
                .prepare(lookup_sql)
                .map_err(|e| CoreError::Catalog(format!("lookup prep: {e}")))?;

            for rec in records {
                let Some(&media_type_id) = type_ids.get(&rec.media_type) else {
                    return Err(CoreError::Catalog(format!(
                        "unknown media_type code '{}' (seed_media_types not run?)",
                        rec.media_type
                    )));
                };
                type Existing = (i64, Option<i64>, Option<i64>, i64, Option<String>, bool);
                let found: Option<Existing> = lookup
                    .query_row(params![source_id, rec.rel_path], |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    })
                    .optional()
                    .map_err(|e| CoreError::Catalog(format!("lookup: {e}")))?;
                // A deleted file at its own path again (ADR-0027): the same content — the hash
                // when the crawl read one, else the size-and-mtime gate the crawl itself trusts —
                // is that asset back from the recycle bin, live with what it had. Anything else
                // there is a new asset; the deleted row stays as it was.
                let existing = match found {
                    Some((file_id, size, mtime, asset_id, recorded, true)) => {
                        let same = match (&rec.content_hash, &recorded) {
                            (Some(new), Some(old)) => new == old,
                            _ => size == Some(rec.size_bytes) && mtime == Some(rec.mtime),
                        };
                        if same {
                            tx.execute(
                                "UPDATE asset SET deleted_at = NULL, file_deleted_at = NULL,
                                                  updated_at = ?2
                                 WHERE id = ?1",
                                params![asset_id, now],
                            )
                            .map_err(|e| CoreError::Catalog(format!("revive: {e}")))?;
                            tx.execute(
                                "UPDATE asset_file SET missing = 0 WHERE id = ?1",
                                params![file_id],
                            )
                            .map_err(|e| CoreError::Catalog(format!("revive file: {e}")))?;
                            if version >= 34 {
                                failures::forget_failures(&tx, asset_id)?;
                            }
                            stats.revived += 1;
                            Some((file_id, size, mtime, asset_id, recorded))
                        } else {
                            None
                        }
                    }
                    Some((file_id, size, mtime, asset_id, recorded, false)) => {
                        Some((file_id, size, mtime, asset_id, recorded))
                    }
                    None => None,
                };

                match existing {
                    None => {
                        tx.execute(
                            "INSERT INTO asset (uuid, source_id, media_type_id, name,
                                                package_id, status, created_at, updated_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, 'discovered', ?6, ?6)",
                            params![
                                uuid::Uuid::new_v4().to_string(),
                                source_id,
                                media_type_id,
                                rec.name,
                                package_id,
                                now
                            ],
                        )
                        .map_err(|e| CoreError::Catalog(format!("asset insert: {e}")))?;
                        let asset_id = tx.last_insert_rowid();
                        let ext = rec.rel_path.rsplit('.').next().map(str::to_lowercase);
                        tx.execute(
                            "INSERT INTO asset_file (asset_id, rel_path, ext, size_bytes, mtime,
                                                     workspace_rel)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                            params![
                                asset_id,
                                rec.rel_path,
                                ext,
                                rec.size_bytes,
                                rec.mtime,
                                rec.workspace_rel
                            ],
                        )
                        .map_err(|e| CoreError::Catalog(format!("asset_file insert: {e}")))?;
                        let file_id = tx.last_insert_rowid();
                        tx.execute(
                            "UPDATE asset SET primary_file_id = ?2, content_hash = ?3 WHERE id = ?1",
                            params![asset_id, file_id, rec.content_hash],
                        )
                        .map_err(|e| CoreError::Catalog(format!("primary_file: {e}")))?;
                        if version >= 41 {
                            set_name_key(&tx, asset_id, file_id, &rec.rel_path)?;
                        }
                        stats.inserted += 1;
                    }
                    // Unchanged: the `(size, mtime)` gate passes **and** nothing the crawl read
                    // says otherwise. A record that carries a hash different from the row's is
                    // a changed file even at the same size and mtime (§6.1: an in-place edit
                    // takes the new hash).
                    Some((_, Some(size), Some(mtime), asset_id, recorded))
                        if size == rec.size_bytes
                            && mtime == rec.mtime
                            && (rec.content_hash.is_none()
                                || recorded.is_none()
                                || recorded == rec.content_hash) =>
                    {
                        // A hash the crawl read for a row that never had one is filled in — the
                        // row can be matched by content from now on — and nothing is re-queued:
                        // the bytes are the ones already processed.
                        if recorded.is_none() && rec.content_hash.is_some() {
                            tx.execute(
                                "UPDATE asset SET content_hash = ?2 WHERE id = ?1",
                                params![asset_id, rec.content_hash],
                            )
                            .map_err(|e| CoreError::Catalog(format!("hash backfill: {e}")))?;
                        }
                        stats.unchanged += 1;
                    }
                    Some((file_id, _, _, asset_id, _)) => {
                        tx.execute(
                            "UPDATE asset_file SET size_bytes = ?2, mtime = ?3
                             WHERE id = ?1",
                            params![file_id, rec.size_bytes, rec.mtime],
                        )
                        .map_err(|e| CoreError::Catalog(format!("asset_file update: {e}")))?;
                        tx.execute(
                            // The bytes changed, so the extracted facets and the outbound
                            // dependency refs are stale too — and the primary content hash
                            // follows the new bytes (the crawl hashed the changed file).
                            "UPDATE asset SET updated_at = ?2, embedding_dirty = 1,
                                              metrics_dirty = 1, deps_dirty = 1,
                                              tags_dirty = 1, content_hash = ?3
                             WHERE id = ?1",
                            params![asset_id, now, rec.content_hash],
                        )
                        .map_err(|e| CoreError::Catalog(format!("asset touch: {e}")))?;
                        // New bytes are a new question: what a stage could not do with the old
                        // ones says nothing about these (ADR-0028).
                        if version >= 34 {
                            failures::forget_failures(&tx, asset_id)?;
                        }
                        stats.updated += 1;
                    }
                }
            }
        }
        tx.execute(
            "UPDATE import_source SET last_scanned_at = ?2 WHERE id = ?1",
            params![source_id, now],
        )
        .map_err(|e| CoreError::Catalog(format!("last_scanned_at: {e}")))?;
        // A crawl was recorded, so the library was reachable: what could not be reached in it
        // is tried again. (A file that is still gone is marked missing by the reconcile and
        // leaves the queues that way.)
        if version >= 34 {
            tx.execute(
                "DELETE FROM asset_stage_failure
                  WHERE kind = 'unreachable'
                    AND asset_id IN (SELECT id FROM asset WHERE source_id = ?1)",
                params![source_id],
            )
            .map_err(|e| CoreError::Catalog(format!("crawl clears unreachable: {e}")))?;
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("record_crawl commit: {e}")))?;
        Ok(stats)
    }

    /// Mint an `asset` + `asset_file` for each classified in-pack entry (DATA-MODEL §7
    /// "In-pack assets", M14). Reads the package's persisted `package_entry` locators and, for every
    /// entry whose GUID the caller classified, inserts an asset whose bytes stay **inside** the
    /// `.unitypackage`: `workspace_rel` is NULL and `package_entry_id` links the locator holding its
    /// `tar_offset`/`size_bytes`, so the embedding/tag/deps drains identify it in place by a surgical
    /// single-payload pull. Unclassified GUIDs (absent from `classified`) are skipped — that is the
    /// "unclassified files never reach the grid" invariant.
    ///
    /// Idempotent by `package_entry_id` (re-importing mints nothing twice). Freshly inserted rows
    /// carry the default dirty flags (`embedding_dirty`/`metrics_dirty`/`tags_dirty`/`deps_dirty` all
    /// DEFAULT 1), so identify picks them up with no extra flagging. The owning `source_id` is read
    /// from the `package` row — the pack already knows which library it belongs to.
    pub fn mint_in_pack_assets(
        &mut self,
        package_id: i64,
        classified: &HashMap<String, InPackClass>,
    ) -> Result<CrawlStats> {
        let now = unix_now();
        let mut stats = CrawlStats::default();

        let source_id: i64 = self
            .conn
            .query_row(
                "SELECT source_id FROM package WHERE id = ?1",
                params![package_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("mint source_id: {e}")))?;

        // A pack extracted *without ever being analyzed* carries its assets as workspace_rel rows
        // (via record_crawl) that don't link a package_entry — the per-locator idempotency probe
        // below can't see them and would mint in-pack duplicates. So an entry is skipped where
        // such an unlinked extracted row already stands for it (its pathname, or its GUID).
        // **Per entry, not per pack:** a guard on "any extracted row in the pack" also tripped on
        // the rows a *selective* extraction materializes in place (`materialize_in_pack_assets`),
        // and from then on nothing new in the pack was ever minted — not a second selected
        // entry, not a full extraction (which then stamped the pack unpacked over no rows), not a
        // Sync's new entries.

        // The persisted locators to mint from (id + guid + pathname + size), read before the
        // write borrow so the transaction can hold the only mutable borrow of the connection.
        let locators: Vec<(i64, String, Option<String>, Option<i64>)> = {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT id, guid, pathname, size_bytes FROM package_entry
                     WHERE package_id = ?1 ORDER BY id",
                )
                .map_err(|e| CoreError::Catalog(format!("mint locators prep: {e}")))?;
            let rows = stmt
                .query_map(params![package_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .map_err(|e| CoreError::Catalog(format!("mint locators query: {e}")))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| CoreError::Catalog(format!("mint locators row: {e}")))?
        };

        // media_type code → id — a read, resolved once before the write chunks below.
        let mut type_ids: HashMap<String, i64> = HashMap::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT code, id FROM media_type")
                .map_err(|e| CoreError::Catalog(format!("media_type prep: {e}")))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| CoreError::Catalog(format!("media_type query: {e}")))?;
            for row in rows {
                let (code, id) =
                    row.map_err(|e| CoreError::Catalog(format!("media_type row: {e}")))?;
                type_ids.insert(code, id);
            }
        }

        // Mint in chunks: a huge pack (tens of thousands of entries) must not hold the single write
        // lock long enough to starve a concurrent scan-persist ("database is locked").
        for batch in locators.chunks(PKG_WRITE_CHUNK) {
            let tx = self
                .conn
                .transaction()
                .map_err(|e| CoreError::Catalog(format!("mint_in_pack begin: {e}")))?;
            {
                let mut seen = tx
                    .prepare("SELECT 1 FROM asset_file WHERE package_entry_id = ?1")
                    .map_err(|e| CoreError::Catalog(format!("mint probe prep: {e}")))?;
                let mut unlinked = tx
                    .prepare(
                        "SELECT 1 FROM asset a JOIN asset_file af ON af.asset_id = a.id
                          WHERE a.package_id = ?1 AND af.package_entry_id IS NULL
                            AND af.workspace_rel IS NOT NULL
                            AND (af.rel_path = ?2 OR a.unity_guid = ?3)",
                    )
                    .map_err(|e| CoreError::Catalog(format!("mint unlinked prep: {e}")))?;

                for (entry_id, guid, pathname, size_bytes) in batch {
                    let Some(class) = classified.get(guid) else {
                        continue; // unclassified — never becomes a grid asset
                    };
                    let Some(&media_type_id) = type_ids.get(&class.media_type) else {
                        return Err(CoreError::Catalog(format!(
                            "unknown media_type code '{}' (seed_media_types not run?)",
                            class.media_type
                        )));
                    };
                    if seen
                        .exists(params![entry_id])
                        .map_err(|e| CoreError::Catalog(format!("mint probe: {e}")))?
                        || unlinked
                            .exists(params![package_id, pathname, guid])
                            .map_err(|e| CoreError::Catalog(format!("mint unlinked probe: {e}")))?
                    {
                        stats.unchanged += 1;
                        continue;
                    }
                    // In-pack files have no source-root path; the in-archive pathname is rel_path.
                    let rel_path = pathname.clone().unwrap_or_else(|| guid.clone());

                    // The manifest's GUID folder *is* the asset's Unity GUID. An extracted pack has
                    // no `.meta` beside its files, so this is the only place it is known — and a
                    // prefab inside the pack names its meshes by it (v1 plan S06).
                    tx.execute(
                        "INSERT INTO asset (uuid, source_id, media_type_id, name,
                                            package_id, status, created_at, updated_at, unity_guid)
                         VALUES (?1, ?2, ?3, ?4, ?5, 'discovered', ?6, ?6, ?7)",
                        params![
                            uuid::Uuid::new_v4().to_string(),
                            source_id,
                            media_type_id,
                            class.name,
                            package_id,
                            now,
                            guid
                        ],
                    )
                    .map_err(|e| CoreError::Catalog(format!("in-pack asset insert: {e}")))?;
                    let asset_id = tx.last_insert_rowid();
                    let ext = rel_path.rsplit('.').next().map(str::to_lowercase);
                    tx.execute(
                        "INSERT INTO asset_file (asset_id, rel_path, ext, size_bytes,
                                                 package_entry_id)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![asset_id, rel_path, ext, size_bytes, entry_id],
                    )
                    .map_err(|e| CoreError::Catalog(format!("in-pack asset_file insert: {e}")))?;
                    let file_id = tx.last_insert_rowid();
                    tx.execute(
                        "UPDATE asset SET primary_file_id = ?2 WHERE id = ?1",
                        params![asset_id, file_id],
                    )
                    .map_err(|e| CoreError::Catalog(format!("in-pack primary_file: {e}")))?;
                    set_name_key(&tx, asset_id, file_id, &rel_path)?;
                    stats.inserted += 1;
                }
            }
            tx.commit()
                .map_err(|e| CoreError::Catalog(format!("mint_in_pack commit: {e}")))?;
        }
        Ok(stats)
    }

    /// Extraction demoted to *materialize* (DATA-MODEL §7 "In-pack assets", M14 step 8). When a pack
    /// whose entries were already minted in-pack (`mint_in_pack_assets`) is extracted to disk, this
    /// fills `workspace_rel` on those **existing** rows instead of inserting a parallel set — so a
    /// materialized file resolves *extracted* (fast on-disk path) and stops shadowing itself.
    ///
    /// Each pair is `(pathname, workspace_rel)`, where `pathname` is the manifest path recorded on the
    /// `package_entry` (the mint's key) and `workspace_rel` locates the extracted file in the content-
    /// addressed workspace. Matches by `package_entry.pathname` within the pack. Returns the set of
    /// pathnames it actually materialized, so the caller can fall back to `record_crawl` for any file
    /// with no in-pack row (a pack extracted without ever being analyzed). Idempotent.
    pub fn materialize_in_pack_assets(
        &mut self,
        package_id: i64,
        pairs: &[(String, String)],
    ) -> Result<HashSet<String>> {
        let mut matched = HashSet::new();
        for batch in pairs.chunks(PKG_WRITE_CHUNK) {
            let tx = self
                .conn
                .transaction()
                .map_err(|e| CoreError::Catalog(format!("materialize begin: {e}")))?;
            {
                let mut stmt = tx
                    .prepare(MATERIALIZE_SQL)
                    .map_err(|e| CoreError::Catalog(format!("materialize prep: {e}")))?;
                for (pathname, workspace_rel) in batch {
                    let changed = stmt
                        .execute(params![package_id, pathname, workspace_rel])
                        .map_err(|e| CoreError::Catalog(format!("materialize update: {e}")))?;
                    if changed > 0 {
                        matched.insert(pathname.clone());
                    }
                }
            }
            tx.commit()
                .map_err(|e| CoreError::Catalog(format!("materialize commit: {e}")))?;
        }
        // The files can be read now. What the dependency scan could not see inside the archive —
        // a material's texture refs, for one — is queued for it again.
        self.conn
            .execute(
                "UPDATE asset SET deps_dirty = 1
                  WHERE package_id = ?1 AND deleted_at IS NULL
                    AND EXISTS (SELECT 1 FROM asset_file af
                                 WHERE af.id = asset.primary_file_id
                                   AND af.workspace_rel IS NOT NULL)",
                params![package_id],
            )
            .map_err(|e| CoreError::Catalog(format!("materialize re-queue deps: {e}")))?;
        // And what a stage could not do with a payload inside the archive (too large to pull,
        // no path to key a preview on) it may be able to do with the file.
        self.conn
            .execute(
                "DELETE FROM asset_stage_failure
                  WHERE asset_id IN (SELECT a.id FROM asset a
                                       JOIN asset_file af ON af.id = a.primary_file_id
                                      WHERE a.package_id = ?1 AND af.workspace_rel IS NOT NULL)",
                params![package_id],
            )
            .map_err(|e| CoreError::Catalog(format!("materialize clears failures: {e}")))?;
        Ok(matched)
    }

    /// Un-materialize a package (M14 §7, "unpin/evict clears `workspace_rel`"): revert its
    /// materialized in-pack rows to in-pack (clear `workspace_rel`; the `package_entry_id` locator
    /// stays, so bytes are still resolvable from the archive) and **return the workspace files that
    /// are safe to delete** — those no *other* live asset shares (the workspace is content-addressed,
    /// so a file two packs both extracted must survive). Called when a pack leaves the Library so its
    /// extracted bytes (potentially tens of GB) are reclaimed without stranding a shared payload.
    pub fn unmaterialize_package(&mut self, package_id: i64) -> Result<Vec<String>> {
        let files: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT DISTINCT af.workspace_rel
                     FROM asset a JOIN asset_file af ON af.asset_id = a.id
                     WHERE a.package_id = ?1 AND af.package_entry_id IS NOT NULL
                       AND af.workspace_rel IS NOT NULL
                       AND NOT EXISTS (
                         SELECT 1 FROM asset_file af2 JOIN asset a2 ON a2.id = af2.asset_id
                         WHERE af2.workspace_rel = af.workspace_rel
                           AND af2.id != af.id AND a2.deleted_at IS NULL
                           -- The sharer must be OUTSIDE this pack. Counting a sibling row in the
                           -- pack being unmaterialized meant two deduped assets each saw the other
                           -- as a live user, so neither path was returned — and the very next
                           -- statement cleared both `workspace_rel`s, leaking the bytes forever.
                           AND (a2.package_id IS NULL OR a2.package_id != ?1))",
                )
                .map_err(|e| CoreError::Catalog(format!("unmaterialize query prep: {e}")))?;
            let rows = stmt
                .query_map(params![package_id], |r| r.get::<_, String>(0))
                .map_err(|e| CoreError::Catalog(format!("unmaterialize query: {e}")))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| CoreError::Catalog(format!("unmaterialize row: {e}")))?
        };
        self.conn
            .execute(
                "UPDATE asset_file SET workspace_rel = NULL
                 WHERE package_entry_id IS NOT NULL
                   AND asset_id IN (SELECT id FROM asset WHERE package_id = ?1)",
                params![package_id],
            )
            .map_err(|e| CoreError::Catalog(format!("unmaterialize update: {e}")))?;
        Ok(files)
    }

    /// The read path for the grid: every asset under a source as
    /// `(rel_path of its primary file, asset id, status code, trashed)`. Trashed
    /// (soft-deleted) rows are included with the flag set so the UI can both hide
    /// them from the grid and list them on the Trash screen (DATA-MODEL §8).
    pub fn assets_for_source(&self, source_id: i64) -> Result<Vec<AssetIdentity>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT af.rel_path, a.id, a.status, a.deleted_at IS NOT NULL, a.rating,
                        a.tri_count, a.width_px, a.height_px, a.duration_ms, a.content_hash
                 FROM asset a JOIN asset_file af ON af.id = a.primary_file_id
                 WHERE a.source_id = ?1 AND a.file_deleted_at IS NULL",
            )
            .map_err(|e| CoreError::Catalog(format!("assets prep: {e}")))?;
        let rows = stmt
            .query_map(params![source_id], |r| {
                Ok(AssetIdentity {
                    rel_path: r.get(0)?,
                    asset_id: r.get(1)?,
                    status: r.get(2)?,
                    trashed: r.get(3)?,
                    rating: r.get(4)?,
                    metrics: AssetMetrics::from_row(r, 5)?,
                    content_hash: r.get(9)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("assets query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("assets row: {e}")))
    }

    /// Everything the UI needs to show a source's grid **without touching the disk**
    /// (startup hydrate). Excludes files flagged missing (not on disk last reconcile)
    /// and package-extracted assets (their payloads live in the workspace, not under
    /// the source root — they re-enter via extraction until cross-session rehydration
    /// stores the workspace path).
    pub fn entries_for_source(&self, source_id: i64) -> Result<Vec<HydratedAsset>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT af.rel_path, a.id, mt.code, af.size_bytes, af.mtime,
                        a.status, a.deleted_at IS NOT NULL, a.rating,
                        a.tri_count, a.width_px, a.height_px, a.duration_ms, a.content_hash
                 FROM asset a
                 JOIN asset_file af ON af.id = a.primary_file_id
                 JOIN media_type mt ON mt.id = a.media_type_id
                 WHERE a.source_id = ?1 AND af.missing = 0 AND a.package_id IS NULL
                   AND a.file_deleted_at IS NULL",
            )
            .map_err(|e| CoreError::Catalog(format!("hydrate prep: {e}")))?;
        let rows = stmt
            .query_map(params![source_id], |r| {
                Ok(HydratedAsset {
                    rel_path: r.get(0)?,
                    asset_id: r.get(1)?,
                    media_type: r.get(2)?,
                    size_bytes: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    mtime: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    status: r.get(5)?,
                    trashed: r.get(6)?,
                    rating: r.get(7)?,
                    metrics: AssetMetrics::from_row(r, 8)?,
                    content_hash: r.get(12)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("hydrate query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("hydrate row: {e}")))
    }

    /// Reconcile the `missing` flag for a source after a crawl: files in the catalog
    /// but absent from `present` are flagged missing (metadata preserved — the file
    /// may be on an unplugged drive); files that reappeared are unflagged. Package-
    /// extracted assets are exempt (never present in a folder crawl). Returns
    /// (newly missing, reappeared).
    pub fn reconcile_missing(
        &mut self,
        source_id: i64,
        present: &std::collections::HashSet<String>,
    ) -> Result<(usize, usize)> {
        let rows: Vec<(i64, String, bool)> = {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT af.id, af.rel_path, af.missing
                     FROM asset_file af JOIN asset a ON a.id = af.asset_id
                     WHERE a.source_id = ?1 AND a.package_id IS NULL",
                )
                .map_err(|e| CoreError::Catalog(format!("missing prep: {e}")))?;
            let mapped = stmt
                .query_map(params![source_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .map_err(|e| CoreError::Catalog(format!("missing query: {e}")))?;
            mapped
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| CoreError::Catalog(format!("missing row: {e}")))?
        };

        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("missing begin: {e}")))?;
        let (mut gone, mut back) = (0, 0);
        for (file_id, rel_path, missing) in rows {
            let on_disk = present.contains(&rel_path);
            if on_disk != missing {
                continue; // flag already correct
            }
            tx.execute(
                "UPDATE asset_file SET missing = ?2 WHERE id = ?1",
                params![file_id, !on_disk],
            )
            .map_err(|e| CoreError::Catalog(format!("missing update: {e}")))?;
            if on_disk {
                back += 1;
            } else {
                gone += 1;
            }
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("missing commit: {e}")))?;
        Ok((gone, back))
    }

    /// Set (or clear, with None) the 1–5 star rating on assets (DATA-MODEL §12).
    pub fn set_rating(&self, asset_ids: &[i64], rating: Option<u8>) -> Result<usize> {
        if asset_ids.is_empty() {
            return Ok(0);
        }
        let id_list = asset_ids
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        self.conn
            .execute(
                &format!("UPDATE asset SET rating = ?1 WHERE id IN ({id_list})"),
                params![rating],
            )
            .map_err(|e| CoreError::Catalog(format!("set_rating: {e}")))
    }

    /// Flag (or unflag) assets as favourites (§12). Catalog-only, like ratings and the Trash: the
    /// files on disk are never touched. Returns rows changed.
    pub fn set_favorite(&self, asset_ids: &[i64], favorite: bool) -> Result<usize> {
        if asset_ids.is_empty() {
            return Ok(0);
        }
        // asset_ids are i64s the caller already holds — safe to inline (rusqlite has no array binds).
        let id_list = asset_ids
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        self.conn
            .execute(
                &format!("UPDATE asset SET favorite = ?1 WHERE id IN ({id_list})"),
                params![favorite as i64],
            )
            .map_err(|e| CoreError::Catalog(format!("set_favorite: {e}")))
    }

    /// Every live favourite's id — read once per catalog sync, like the tag and edge sets, so the
    /// grid can mark and filter without a query per row.
    pub fn favorite_ids(&self) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM asset WHERE favorite = 1 AND deleted_at IS NULL")
            .map_err(|e| CoreError::Catalog(format!("favorites prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("favorites query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("favorites row: {e}")))
    }

    /// Move assets to / restore them from the Trash (catalog-only soft delete —
    /// files on disk are never touched; DATA-MODEL §8). Returns rows changed.
    pub fn set_trashed(&self, asset_ids: &[i64], trashed: bool) -> Result<usize> {
        if asset_ids.is_empty() {
            return Ok(0);
        }
        // Ids are i64s we produced — safe to inline (rusqlite has no array binds).
        let id_list = asset_ids
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let sql = if trashed {
            format!(
                "UPDATE asset SET deleted_at = {} WHERE id IN ({id_list}) AND deleted_at IS NULL",
                unix_now()
            )
        } else {
            // Only rows that are in the Trash: the count is what callers report and what undo
            // logs, and a row that was never trashed did not change.
            // A row whose file the person deleted is not in the Trash: only a scan that finds
            // its content again brings it back (ADR-0027).
            format!(
                "UPDATE asset SET deleted_at = NULL WHERE id IN ({id_list}) AND deleted_at IS NOT NULL
                   AND file_deleted_at IS NULL"
            )
        };
        self.conn
            .execute(&sql, [])
            .map_err(|e| CoreError::Catalog(format!("set_trashed: {e}")))
    }

    /// Per-status counts across the given sources (live rows only). Feeds the health
    /// meter and the sidebar STATUS facet (UI-SPEC §0.1/§0.2).
    pub fn status_counts_for_sources(&self, source_ids: &[i64]) -> Result<StatusCounts> {
        let mut counts = StatusCounts::default();
        if source_ids.is_empty() {
            return Ok(counts);
        }
        // source_ids are i64s we produced — safe to inline (rusqlite has no array binds).
        let id_list = source_ids
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "SELECT status, COUNT(*) FROM asset
             WHERE source_id IN ({id_list}) AND deleted_at IS NULL
             GROUP BY status"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("counts prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| CoreError::Catalog(format!("counts query: {e}")))?;
        for row in rows {
            let (status, n) = row.map_err(|e| CoreError::Catalog(format!("counts row: {e}")))?;
            let n = n as usize;
            match status.as_str() {
                "discovered" | "indexed" => counts.unidentified += n,
                "identified" => counts.identified += n,
                "confirmed" => counts.confirmed += n,
                other => {
                    return Err(CoreError::Catalog(format!(
                        "unknown asset status '{other}'"
                    )))
                }
            }
        }
        Ok(counts)
    }

    /// Reconcile every live asset's `status` with the ingest work actually done
    /// (DATA-MODEL §8): facets extracted ⇒ `indexed`; an embedding **and** at least one tag ⇒
    /// `identified`; a file whose bytes changed (so `embedding_dirty` is back on), or one that
    /// carries no tags, drops back to `indexed`. `confirmed` is human-set — never touched here.
    /// Idempotent; run it on the writer connection after the drains. Returns the number of
    /// status *writes* — a row promoted two steps in one pass counts twice.
    ///
    /// Requiring both halves is the spec's definition and the honest one: an embedding makes an
    /// asset *findable*, but nothing has been said about it until it is tagged. A meter counting
    /// embeddings alone reported a library as identified that no one could describe — which is
    /// exactly how this was noticed.
    ///
    /// An asset a stage failed on is never promoted on the strength of that stage: the embed
    /// stages record a failure and leave `embedding_dirty` raised (ADR-0028) — they used to store
    /// a zero vector, which read as `identified` here.
    pub fn promote_statuses(&self) -> Result<Vec<i64>> {
        self.promote_statuses_within(&AppraiseScope::All)
    }

    /// [`Self::promote_statuses`] over the assets in `scope` only: a pass asked about three
    /// assets reconciles — and reports as promoted — those three.
    pub fn promote_statuses_within(&self, scope: &AppraiseScope) -> Result<Vec<i64>> {
        let now = unix_now();
        let scope = scope.clause("asset");
        let mut changed = 0usize;
        for sql in [
            // Demote first: a stale embedding means the asset is no longer identified.
            "UPDATE asset SET status = 'indexed', updated_at = ?1
             WHERE deleted_at IS NULL AND status = 'identified' AND embedding_dirty = 1",
            "UPDATE asset SET status = 'indexed', updated_at = ?1
             WHERE deleted_at IS NULL AND status = 'discovered' AND metrics_dirty = 0",
            // An untagged asset is not identified, however well it embeds: nothing has been said
            // about it, so the Identify backlog must still contain it.
            "UPDATE asset SET status = 'indexed', updated_at = ?1
             WHERE deleted_at IS NULL AND status = 'identified'
               AND NOT EXISTS (SELECT 1 FROM asset_tag t WHERE t.asset_id = asset.id)",
        ] {
            changed += self
                .conn
                .execute(&format!("{sql} {scope}"), params![now])
                .map_err(|e| CoreError::Catalog(format!("promote_statuses: {e}")))?;
        }
        // Capture the promotion candidates first so the pass can hand the appraised set to the
        // Identify screen's session view (UI-SPEC §3) — the rows that just became identified.
        let promoted: Vec<i64> = {
            let mut stmt = self
                .conn
                .prepare(&format!(
                    "SELECT id FROM asset
                     WHERE deleted_at IS NULL AND status IN ('discovered', 'indexed')
                       AND embedding_dirty = 0
                       AND EXISTS (SELECT 1 FROM asset_embedding e WHERE e.asset_id = asset.id)
                       AND EXISTS (SELECT 1 FROM asset_tag t WHERE t.asset_id = asset.id)
                     {scope}"
                ))
                .map_err(|e| CoreError::Catalog(format!("promote candidates: {e}")))?;
            let ids = stmt
                .query_map([], |r| r.get(0))
                .map_err(|e| CoreError::Catalog(format!("promote candidates query: {e}")))?;
            ids.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| CoreError::Catalog(format!("promote candidates row: {e}")))?
        };
        changed += self
            .conn
            .execute(
                &format!(
                    "UPDATE asset SET status = 'identified', updated_at = ?1
                     WHERE deleted_at IS NULL AND status IN ('discovered', 'indexed')
                       AND embedding_dirty = 0
                       AND EXISTS (SELECT 1 FROM asset_embedding e WHERE e.asset_id = asset.id)
                       AND EXISTS (SELECT 1 FROM asset_tag t WHERE t.asset_id = asset.id)
                     {scope}"
                ),
                params![now],
            )
            .map_err(|e| CoreError::Catalog(format!("promote_statuses: {e}")))?;
        // Keep the old count contract for callers that only care about the delta.
        let _ = changed;
        Ok(promoted)
    }
}

/// One facet value on an asset (IDENTIFICATION-AND-SEARCH §2): `namespace` is the facet
/// (`subject|style|material|color|mood|usage|audio|technical|free`), `value` the term, and
/// `confidence` the model's self-estimate — `None` for user-set and file-derived tags, which are
/// exact rather than guessed.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TagAssignment {
    pub namespace: String,
    pub value: String,
    pub confidence: Option<f64>,
}

/// A teaching-vocabulary row (AI-PIPELINE §6): `(namespace, value, scope, usage_note)`.
pub type TeachRow = (String, String, Option<String>, Option<String>);

/// One row of the tagging **vocabulary** for the Traits screen (UI-SPEC §9, DATA-MODEL §20): a
/// `tag` with its usage count and its Trait-Library promotion fields. `manual_count`/`ai_count`
/// let the UI decide promote-eligibility (a manual tag, or an AI tag used ≥2×, that isn't a trait).
#[derive(Debug, Clone)]
pub struct VocabTrait {
    pub id: i64,
    pub namespace: String,
    pub value: String,
    pub usage_count: i64,
    pub manual_count: i64,
    pub ai_count: i64,
    pub is_trait: bool,
    pub scope: Option<String>,
    pub usage_note: Option<String>,
    pub teach: bool,
    pub color: Option<String>,
    pub icon: Option<String>,
}

impl TagAssignment {
    /// A tag with no confidence — manual or file-derived.
    pub fn exact(namespace: &str, value: &str) -> Self {
        Self {
            namespace: namespace.to_string(),
            value: value.to_string(),
            confidence: None,
        }
    }
}

/// Normalize a facet value into `(norm_name, display_name)`, or `None` when nothing survives.
///
/// `tag.norm_name` is UNIQUE **across the whole table**, so the namespace has to be part of it:
/// `metal` is a legitimate `material` *and* a legitimate `mood`, and without the prefix the second
/// one would silently attach to the first one's row. The display name stays unprefixed.
///
/// ponytail: lowercase, trim, collapse inner whitespace, and fold `_`/`.` to spaces. The spec also
/// asks for singularization and de-Booru'ing (AI-PIPELINE §6) — those belong with the mapping
/// library's alias table, where a user can see and correct them, not hardcoded here.
pub fn normalize_tag(namespace: &str, value: &str) -> Option<(String, String)> {
    let display: String = value
        .trim()
        .replace(['_', '.'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if display.is_empty() {
        return None;
    }
    let ns = namespace.trim().to_lowercase();
    let ns = if ns.is_empty() { "free" } else { ns.as_str() };
    Some((format!("{ns}:{}", display.to_lowercase()), display))
}

/// The mapping-rule `match_type` values (DATA-MODEL §4). `regex` and `embedding_knn` are defined in
/// the schema but not yet evaluated by [`Catalog::apply_mapping`] — it skips them with a warning.
pub const MAPPING_MATCH_TYPES: &[&str] = &[
    "exact_tag",
    "alias",
    "media_type",
    "glob_path",
    "regex",
    "embedding_knn",
];

/// One row of [`Catalog::list_rules`]: `(id, category_id, category_path, match_type, pattern,
/// priority, enabled)`.
pub type MappingRuleRow = (i64, i64, String, String, String, i64, bool);

/// Re-index one asset from the canonical `asset_search_text` view (M25). `asset_fts` keeps its own
/// copy of the text, so deleting the rowid removes exactly what was indexed — no caller has to
/// remember the old tag string, which external content demanded and where stale tokens came from.
fn refresh_fts(conn: &Connection, asset_id: i64) -> Result<()> {
    conn.execute("DELETE FROM asset_fts WHERE rowid = ?1", params![asset_id])
        .map_err(|e| CoreError::Catalog(format!("fts delete: {e}")))?;
    conn.execute(
        "INSERT INTO asset_fts(rowid, name, description, tags_concat)
         SELECT id, name, description, tags_concat FROM asset_search_text WHERE id = ?1",
        params![asset_id],
    )
    .map_err(|e| CoreError::Catalog(format!("fts insert: {e}")))?;
    Ok(())
}

/// Swap one absolute path's root prefix for another.
///
/// `None` when `path` does not sit under `old_root` — the caller then leaves the row alone rather
/// than inventing a location for it. Uses `strip_prefix` rather than string surgery so a root
/// stored `C:/cache` still matches a pack stored `C:\cache\x.unitypackage`: the separators differ,
/// the components do not.
fn reanchor(path: &Path, old_root: &Path, new_root: &Path) -> Option<PathBuf> {
    path.strip_prefix(old_root)
        .ok()
        .map(|rest| new_root.join(rest))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// A catalog written by a newer build is not this build's to open: its queries were written for
/// a shape this one has never seen, and migrating "down" is not a thing.
fn refuse_newer(found: u32) -> Result<()> {
    if found > SCHEMA_VERSION {
        return Err(CoreError::SchemaTooNew {
            found,
            supported: SCHEMA_VERSION,
        });
    }
    Ok(())
}

/// Keep `asset_id`'s stored name key (M41) in step with its primary file's path: called by every
/// writer that gives file `file_id` the path `rel_path`. A file that is not the asset's primary
/// changes nothing — the key is the primary file's.
pub(crate) fn set_name_key(
    conn: &Connection,
    asset_id: i64,
    file_id: i64,
    rel_path: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE asset SET name_key = ?3 WHERE id = ?1 AND primary_file_id = ?2",
        params![asset_id, file_id, name_key(rel_path)],
    )
    .map_err(|e| CoreError::Catalog(format!("name key of {asset_id}: {e}")))?;
    Ok(())
}

fn configure_connection(conn: &Connection) -> Result<()> {
    const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
    let pragma_err = |e: rusqlite::Error| CoreError::Catalog(format!("configure pragmas: {e}"));
    // Writers queue instead of erroring; chunked pack writes keep the wait short.
    conn.busy_timeout(BUSY_TIMEOUT).map_err(pragma_err)?;
    // Switching a new file to WAL needs an exclusive lock, and SQLite answers BUSY at once there
    // instead of waiting in the busy handler — so two connections opening one new file at the same
    // moment (two processes starting together) would fail one of them. Wait the same budget here.
    let deadline = std::time::Instant::now() + BUSY_TIMEOUT;
    loop {
        match conn.execute_batch("PRAGMA journal_mode=WAL;") {
            Ok(()) => break,
            Err(e) if crate::error::is_busy(&e) && std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => return Err(pragma_err(e)),
        }
    }
    conn.execute_batch(
        "PRAGMA synchronous=NORMAL;
         PRAGMA foreign_keys=ON;
         PRAGMA cache_size=-32768;  -- 32 MiB page cache
         PRAGMA temp_store=MEMORY;",
    )
    .map_err(pragma_err)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Migration SQL
// ---------------------------------------------------------------------------

/// M1 — core tables: sources, media types, assets, files, tags, collections, embeddings, FTS5.
/// Spec: DATA-MODEL.md §2 (base schema).
const MIGRATION_01_BASE_SCHEMA: &str = "
-- Sources / libraries
CREATE TABLE IF NOT EXISTS import_source (
    id              INTEGER PRIMARY KEY,
    uuid            TEXT    NOT NULL UNIQUE,
    name            TEXT    NOT NULL,
    root_path       TEXT    NOT NULL,
    kind            TEXT    NOT NULL,       -- 'folder'|'asset_store_library'|'unitypackage'|'bundle'|'unreal_pak'
    last_scanned_at INTEGER,
    watch_enabled   INTEGER NOT NULL DEFAULT 1
);

-- Media-type taxonomy (seeded at runtime via seed_media_types)
CREATE TABLE IF NOT EXISTS media_type (
    id    INTEGER PRIMARY KEY,
    code  TEXT NOT NULL UNIQUE,            -- model_3d|texture|audio|image|sprite|material|font
    label TEXT NOT NULL
);

-- Logical asset
CREATE TABLE IF NOT EXISTS asset (
    id               INTEGER PRIMARY KEY,
    uuid             TEXT    NOT NULL UNIQUE,
    source_id        INTEGER NOT NULL REFERENCES import_source(id),
    media_type_id    INTEGER NOT NULL REFERENCES media_type(id),
    name             TEXT    NOT NULL,
    description      TEXT,
    primary_file_id  INTEGER,
    content_hash     TEXT,                 -- BLAKE3 of primary file
    unity_guid       TEXT,                 -- from .meta
    is_content       INTEGER NOT NULL DEFAULT 1,
    content_kind     TEXT,                 -- 'model_3d'|'audio'|'image'|'material'|'prefab'|'script'|...
    status           TEXT    NOT NULL DEFAULT 'discovered',  -- discovered→indexed→identified→confirmed
    dominant_color   TEXT,
    variant_group_id INTEGER,
    embedding_dirty  INTEGER NOT NULL DEFAULT 1,
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL,
    deleted_at       INTEGER
);
CREATE INDEX IF NOT EXISTS idx_asset_source  ON asset(source_id);
CREATE INDEX IF NOT EXISTS idx_asset_media   ON asset(media_type_id);
CREATE INDEX IF NOT EXISTS idx_asset_hash    ON asset(content_hash);
CREATE INDEX IF NOT EXISTS idx_asset_dirty   ON asset(embedding_dirty) WHERE embedding_dirty=1;
CREATE INDEX IF NOT EXISTS idx_asset_content ON asset(is_content)      WHERE is_content=1;
CREATE INDEX IF NOT EXISTS idx_asset_status  ON asset(status);
CREATE INDEX IF NOT EXISTS idx_asset_variant ON asset(variant_group_id) WHERE variant_group_id IS NOT NULL;

-- Physical files (LODs, PBR maps, variants)
CREATE TABLE IF NOT EXISTS asset_file (
    id              INTEGER PRIMARY KEY,
    asset_id        INTEGER NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    rel_path        TEXT    NOT NULL,      -- relative to import_source.root_path
    role            TEXT,                  -- 'mesh'|'lod0'|'albedo'|'normal'|'variant'|'preview'
    ext             TEXT,
    size_bytes      INTEGER,
    mtime           INTEGER,
    content_hash    TEXT,
    perceptual_hash TEXT,
    missing         INTEGER NOT NULL DEFAULT 0,
    UNIQUE(asset_id, rel_path)
);
CREATE INDEX IF NOT EXISTS idx_file_hash  ON asset_file(content_hash);
CREATE INDEX IF NOT EXISTS idx_file_phash ON asset_file(perceptual_hash);
CREATE INDEX IF NOT EXISTS idx_file_asset ON asset_file(asset_id);

-- Tags (raw vocabulary)
CREATE TABLE IF NOT EXISTS tag (
    id        INTEGER PRIMARY KEY,
    name      TEXT NOT NULL,
    norm_name TEXT NOT NULL UNIQUE,        -- lowercased/trimmed
    namespace TEXT,                        -- subject|style|material|color|mood|usage|audio|technical|free
    color     TEXT,
    parent_id INTEGER REFERENCES tag(id)
);
CREATE TABLE IF NOT EXISTS asset_tag (
    asset_id   INTEGER NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    tag_id     INTEGER NOT NULL REFERENCES tag(id),
    source     TEXT    NOT NULL,           -- 'manual'|'ai'|'imported'
    confidence REAL,
    model_id   TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (asset_id, tag_id, source)
);
CREATE INDEX IF NOT EXISTS idx_assettag_tag ON asset_tag(tag_id);

-- Collections (+ staging shortlist reuses the is_staging=1 row)
CREATE TABLE IF NOT EXISTS collection (
    id         INTEGER PRIMARY KEY,
    uuid       TEXT    NOT NULL UNIQUE,
    name       TEXT    NOT NULL,
    parent_id  INTEGER REFERENCES collection(id),
    is_smart   INTEGER NOT NULL DEFAULT 0,
    is_staging INTEGER NOT NULL DEFAULT 0,
    query_json TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_collection_staging ON collection(is_staging) WHERE is_staging=1;
CREATE TABLE IF NOT EXISTS collection_asset (
    collection_id INTEGER NOT NULL REFERENCES collection(id) ON DELETE CASCADE,
    asset_id      INTEGER NOT NULL REFERENCES asset(id)      ON DELETE CASCADE,
    added_at      INTEGER NOT NULL,
    PRIMARY KEY (collection_id, asset_id)
);

-- Embeddings metadata
CREATE TABLE IF NOT EXISTS embedding_meta (
    asset_id   INTEGER NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    model_id   TEXT    NOT NULL,           -- 'siglip2-so400m'|'clap-htsat'|...
    modality   TEXT    NOT NULL,           -- 'image'|'audio'|'text'
    dim        INTEGER NOT NULL,
    version    INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (asset_id, model_id)
);

-- FTS5 (BM25) over name + description + denormalised tags
-- sqlite-vec (vec_asset) added in P3 when ort embeddings land.
CREATE VIRTUAL TABLE IF NOT EXISTS asset_fts USING fts5(
    name, description, tags_concat,
    content='asset', content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);

-- FTS5 sync triggers (keep asset_fts consistent with asset rows)
CREATE TRIGGER IF NOT EXISTS asset_fts_ai AFTER INSERT ON asset BEGIN
    INSERT INTO asset_fts(rowid, name, description, tags_concat)
    VALUES (new.id, new.name, new.description, '');
END;
CREATE TRIGGER IF NOT EXISTS asset_fts_ad AFTER DELETE ON asset BEGIN
    INSERT INTO asset_fts(asset_fts, rowid, name, description, tags_concat)
    VALUES ('delete', old.id, old.name, old.description, '');
END;
CREATE TRIGGER IF NOT EXISTS asset_fts_au AFTER UPDATE ON asset BEGIN
    INSERT INTO asset_fts(asset_fts, rowid, name, description, tags_concat)
    VALUES ('delete', old.id, old.name, old.description, '');
    INSERT INTO asset_fts(rowid, name, description, tags_concat)
    VALUES (new.id, new.name, new.description, '');
END;

-- Mapping library tables (DATA-MODEL.md §4)
CREATE TABLE IF NOT EXISTS taxonomy (
    id        INTEGER PRIMARY KEY,
    uuid      TEXT    NOT NULL UNIQUE,
    name      TEXT    NOT NULL,
    version   INTEGER NOT NULL DEFAULT 1,
    is_active INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS category (
    id          INTEGER PRIMARY KEY,
    taxonomy_id INTEGER NOT NULL REFERENCES taxonomy(id) ON DELETE CASCADE,
    parent_id   INTEGER REFERENCES category(id),
    pref_label  TEXT NOT NULL,
    path        TEXT NOT NULL,
    UNIQUE(taxonomy_id, path)
);
CREATE TABLE IF NOT EXISTS category_alias (
    id          INTEGER PRIMARY KEY,
    category_id INTEGER NOT NULL REFERENCES category(id) ON DELETE CASCADE,
    alias       TEXT NOT NULL,
    norm_alias  TEXT NOT NULL,
    UNIQUE(category_id, norm_alias)
);
CREATE TABLE IF NOT EXISTS mapping_rule (
    id             INTEGER PRIMARY KEY,
    taxonomy_id    INTEGER NOT NULL REFERENCES taxonomy(id)  ON DELETE CASCADE,
    category_id    INTEGER NOT NULL REFERENCES category(id)  ON DELETE CASCADE,
    match_type     TEXT    NOT NULL,  -- 'exact_tag'|'alias'|'regex'|'glob_path'|'media_type'|'embedding_knn'
    pattern        TEXT    NOT NULL,
    priority       INTEGER NOT NULL DEFAULT 100,
    min_confidence REAL    DEFAULT 0,
    enabled        INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS asset_category (
    asset_id    INTEGER NOT NULL REFERENCES asset(id)    ON DELETE CASCADE,
    category_id INTEGER NOT NULL REFERENCES category(id) ON DELETE CASCADE,
    taxonomy_id INTEGER NOT NULL REFERENCES taxonomy(id),
    assigned_by TEXT    NOT NULL,  -- 'rule'|'manual'|'override'
    rule_id     INTEGER REFERENCES mapping_rule(id),
    confidence  REAL,
    is_pinned   INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (asset_id, category_id, taxonomy_id)
);
";

/// M2 — packages (Unity Asset Store packs). Spec: DATA-MODEL.md §7.
/// Runs exactly once (user_version gate), so ALTER TABLE is safe without a guard.
const MIGRATION_02_PACKAGES: &str = "
CREATE TABLE IF NOT EXISTS package (
    id            INTEGER PRIMARY KEY,
    uuid          TEXT    NOT NULL UNIQUE,
    source_id     INTEGER NOT NULL REFERENCES import_source(id),
    publisher     TEXT,
    category      TEXT,
    name          TEXT    NOT NULL,
    version       TEXT,
    package_path  TEXT    NOT NULL,
    content_hash  TEXT,
    asset_count   INTEGER,
    unpacked_at   INTEGER,
    license       TEXT,
    attribution   TEXT,
    license_url   TEXT,
    UNIQUE(source_id, package_path)
);
CREATE INDEX IF NOT EXISTS idx_package_source ON package(source_id);
ALTER TABLE asset ADD COLUMN package_id INTEGER REFERENCES package(id);
CREATE INDEX IF NOT EXISTS idx_asset_package ON asset(package_id);
";

/// M3 — projects, import provenance, per-asset license overrides. Spec: DATA-MODEL.md §9.
const MIGRATION_03_PROJECTS_IMPORTS: &str = "
CREATE TABLE IF NOT EXISTS project (
    id            INTEGER PRIMARY KEY,
    uuid          TEXT    NOT NULL UNIQUE,
    name          TEXT    NOT NULL,
    project_path  TEXT    NOT NULL UNIQUE,
    unity_version TEXT,
    last_seen_at  INTEGER,
    is_active     INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_project_active ON project(is_active) WHERE is_active=1;

CREATE TABLE IF NOT EXISTS import_record (
    id                INTEGER PRIMARY KEY,
    asset_id          INTEGER NOT NULL REFERENCES asset(id)    ON DELETE CASCADE,
    project_id        INTEGER NOT NULL REFERENCES project(id)  ON DELETE CASCADE,
    source_package_id INTEGER REFERENCES package(id),
    dest_path         TEXT    NOT NULL,
    unity_guid        TEXT,
    with_deps         INTEGER NOT NULL DEFAULT 1,
    imported_at       INTEGER NOT NULL,
    UNIQUE(asset_id, project_id)
);
CREATE INDEX IF NOT EXISTS idx_import_project ON import_record(project_id);
CREATE INDEX IF NOT EXISTS idx_import_asset   ON import_record(asset_id);

-- Per-asset license override (falls back to package.license when NULL). DATA-MODEL.md §9.
ALTER TABLE asset ADD COLUMN license     TEXT;
ALTER TABLE asset ADD COLUMN attribution TEXT;
ALTER TABLE asset ADD COLUMN license_url TEXT;
";

/// M4 — user ratings + render-pipeline compatibility. Spec: DATA-MODEL.md §12.
const MIGRATION_04_RATING_PIPELINE: &str = "
ALTER TABLE asset   ADD COLUMN rating   INTEGER;  -- 1..5 stars; NULL = unrated
ALTER TABLE package ADD COLUMN pipeline TEXT;     -- 'built_in'|'urp'|'hdrp'|'mixed'; NULL = unknown
ALTER TABLE project ADD COLUMN pipeline TEXT;     -- registered editor's pipeline (register_project)
";

/// M5 — UI-SPEC alignment: per-project staging trays, import batches, trait columns
/// on `tag`, the `asset_relationship` graph (final form), and the per-source
/// blacklist. DDL + data steps verbatim from DATA-MODEL.md §13.
const MIGRATION_05_UI_SPEC_ALIGNMENT: &str = "
-- 1. Per-project staging trays (§9; UI-SPEC §16)
ALTER TABLE collection ADD COLUMN project_id INTEGER REFERENCES project(id) ON DELETE CASCADE;
DROP INDEX IF EXISTS idx_collection_staging;                       -- was: single shared tray
CREATE UNIQUE INDEX idx_collection_staging
  ON collection(project_id) WHERE is_staging=1;                    -- one tray per project

-- 2. Import batches (§9; UI-SPEC §16.1 'Recent exports' + batch undo)
ALTER TABLE import_record ADD COLUMN batch_id TEXT;
CREATE INDEX idx_import_batch ON import_record(batch_id);

-- 3. Trait Library (UI-SPEC §9)
ALTER TABLE tag ADD COLUMN is_trait   INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tag ADD COLUMN scope      TEXT;                        -- media_type; NULL = any
ALTER TABLE tag ADD COLUMN usage_note TEXT;                        -- fed to the identifier (AI-PIPELINE §6)
ALTER TABLE tag ADD COLUMN teach      INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tag ADD COLUMN icon       TEXT;

-- 4. Dependency graph (§10; UI-SPEC §13.6) — created directly in its final form
CREATE TABLE asset_relationship (
  id            INTEGER PRIMARY KEY,
  from_asset_id INTEGER NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
  to_asset_id   INTEGER REFERENCES asset(id) ON DELETE CASCADE,    -- NULL = unresolved reference
  kind          TEXT NOT NULL,
  source        TEXT NOT NULL DEFAULT 'unity_meta',
  confidence    REAL,
  declared_path TEXT,
  state         TEXT NOT NULL DEFAULT 'resolved',                  -- 'resolved'|'library'|'missing'
  UNIQUE(from_asset_id, to_asset_id, kind)
);
CREATE INDEX idx_rel_from ON asset_relationship(from_asset_id);
CREATE INDEX idx_rel_to   ON asset_relationship(to_asset_id);

-- 5. Per-source blacklist moves into the catalog (until M5 it lives in app config)
ALTER TABLE import_source ADD COLUMN blacklist TEXT;               -- JSON [{kind:'folder'|'asset', value}]

-- Data: the legacy shared tray is reassigned to the active project when one
-- exists, else deleted (collection_asset rows cascade).
UPDATE collection SET project_id = (SELECT id FROM project WHERE is_active=1)
 WHERE is_staging=1 AND project_id IS NULL
   AND EXISTS (SELECT 1 FROM project WHERE is_active=1);
DELETE FROM collection WHERE is_staging=1 AND project_id IS NULL;

-- Data: synthetic batch id per (project_id, imported_at) group so pre-M5 imports
-- appear as history rows and batch undo works on them.
UPDATE import_record SET batch_id = 'legacy-' || project_id || '-' || imported_at
 WHERE batch_id IS NULL;
";

/// M6 — extracted-pack persistence + surgical extraction (DATA-MODEL §13).
/// `asset_file.workspace_rel` locates a package-extracted file inside the content-addressed
/// workspace (workspace-relative, so the workspace can move). `package_entry` records every
/// payload's offset/size in the decompressed tar so selected assets can be re-extracted with
/// one skip-scan instead of a full unpack (INGESTION.md §2).
const MIGRATION_06_PACKAGE_ENTRIES: &str = "
ALTER TABLE asset_file ADD COLUMN workspace_rel TEXT;
CREATE TABLE IF NOT EXISTS package_entry (
    id          INTEGER PRIMARY KEY,
    package_id  INTEGER NOT NULL REFERENCES package(id) ON DELETE CASCADE,
    guid        TEXT    NOT NULL,
    pathname    TEXT,
    tar_offset  INTEGER,               -- payload offset in the decompressed tar
    size_bytes  INTEGER,
    UNIQUE(package_id, guid)
);
CREATE INDEX IF NOT EXISTS idx_pkgentry_pkg ON package_entry(package_id);
";

/// M7 — Unity Assets library pinning (DATA-MODEL §7, FEATURES.md §5.5): a pinned
/// package is promoted to a durable sidebar LIBRARIES row; its extracted entries
/// rehydrate regardless of the global "cache extracted packs" toggle.
const MIGRATION_07_PACKAGE_PINNED: &str = "
ALTER TABLE package ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
";

/// M8 — semantic embeddings (DATA-MODEL §2 vec_asset, §3 hybrid search). Interim store:
/// a plain BLOB table (dim × f32 little-endian) with brute-force cosine KNN in Rust
/// ([`crate::vector`]) behind the `VectorIndex` seam. The sqlite-vec `vec0` virtual table
/// is the same-file optimisation adopted behind that seam once brute force stops being
/// comfortable (~1M vectors). `media_type_id`/`source_id` are the pre-filter columns.
const MIGRATION_08_EMBEDDINGS: &str = "
CREATE TABLE IF NOT EXISTS asset_embedding (
    asset_id      INTEGER NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    model_id      TEXT    NOT NULL,
    modality      TEXT    NOT NULL,   -- image|audio|text (which encoder produced it)
    dim           INTEGER NOT NULL,
    media_type_id INTEGER,            -- pre-filter / shard column
    source_id     INTEGER,            -- pre-filter column
    embedding     BLOB    NOT NULL,   -- dim * f32, little-endian
    created_at    INTEGER NOT NULL,
    PRIMARY KEY (asset_id, model_id)
);
CREATE INDEX IF NOT EXISTS idx_embed_prefilter ON asset_embedding(media_type_id);
";

/// M9 — technical facets (DATA-MODEL §2 `asset`, §14): tri counts, pixel dimensions and audio
/// duration, extracted lazily by a dirty-flag drain like embeddings. Nullable because a facet only
/// applies to some media types, and because extraction can fail on a file we still want catalogued.
const MIGRATION_09_ASSET_METRICS: &str = "
ALTER TABLE asset ADD COLUMN tri_count     INTEGER;
ALTER TABLE asset ADD COLUMN width_px      INTEGER;
ALTER TABLE asset ADD COLUMN height_px     INTEGER;
ALTER TABLE asset ADD COLUMN duration_ms   INTEGER;
ALTER TABLE asset ADD COLUMN metrics_dirty INTEGER NOT NULL DEFAULT 1;
CREATE INDEX IF NOT EXISTS idx_asset_metrics_dirty ON asset(metrics_dirty) WHERE metrics_dirty=1;
";

/// One row of the inspector's LINKED FILES panel (UI-SPEC §13.6): an edge seen from the selected
/// asset. `asset_id`/`name`/`media_code` are `None` for an outbound edge whose target isn't in the
/// library — the `missing` case the panel calls out.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RelatedAsset {
    /// `asset_relationship.id` — what ⊘ Ignore link drops (UI-SPEC §13.6).
    pub edge_id: i64,
    /// True: the selected asset *uses* this one. False: this one uses the selected asset.
    pub outbound: bool,
    pub kind: String,
    pub state: String,
    /// What the parent declared — a GUID for Unity-harvested edges.
    pub declared_path: Option<String>,
    pub asset_id: Option<i64>,
    pub name: Option<String>,
    pub media_code: Option<String>,
    /// UI-SPEC §13.6's **✓ in pack** vs **⤷ in library**: does the other end live in the *same*
    /// package as the selected asset? `None` when the edge resolves to nothing (✕ missing).
    ///
    /// It is not decoration. A dependency inside the pack travels with it; one that resolves
    /// across packs is exactly what ENGINE-API §5.5 flags, because Unity reassigns GUIDs per
    /// import and the reference will not survive the trip.
    pub same_pack: Option<bool>,
    /// Where the edge was read from (`unity_meta`, `unity_prefab`, `fbx_binding`, …).
    pub source: String,
}

/// M10 — dependency-graph queue (§10). `deps_dirty` is the third drain flag, next to
/// `embedding_dirty` and `metrics_dirty`: set on insert and whenever a file's bytes change,
/// cleared once the asset's `.meta` GUID and outbound references have been harvested.
/// M12 — favourites (§12). A pin, not a rating: "I want to find this again" is a different
/// question from "how good is it", and collapsing the two would make a 5-star asset a favourite by
/// accident. Partial index because the interesting set is always the small one.
/// M13 — one `package` row per archive (DATA-MODEL §7). A pack is identified by the file on
/// disk, not by whichever source happened to find it: the same `.unitypackage` reachable from
/// both a folder source and the Asset Store cache source used to get two rows, so the Unity
/// Assets screen listed it twice and the pin, the asset count and the recorded locators landed
/// on different rows.
///
/// The merge keeps the row that carries data — extracted (`asset_count`), then pinned, then the
/// lowest id — and repoints the losers' assets and locators onto it. `package_entry` is
/// `INSERT OR IGNORE`d because both rows may have recorded the same GUID; a duplicate locator is
/// the same fact twice, not a conflict.
const MIGRATION_13_ONE_PACKAGE_PER_PATH: &str = "
CREATE TEMP TABLE pkg_survivor AS
SELECT package_path,
       (SELECT id FROM package p2 WHERE p2.package_path = p.package_path
         ORDER BY (p2.asset_count IS NOT NULL) DESC, p2.pinned DESC, p2.id ASC
         LIMIT 1) AS keep_id
  FROM package p GROUP BY package_path;

UPDATE asset SET package_id = (
    SELECT s.keep_id FROM pkg_survivor s JOIN package p ON p.package_path = s.package_path
     WHERE p.id = asset.package_id)
 WHERE package_id IS NOT NULL;

INSERT OR IGNORE INTO package_entry (package_id, guid, pathname, tar_offset, size_bytes)
SELECT s.keep_id, e.guid, e.pathname, e.tar_offset, e.size_bytes
  FROM package_entry e
  JOIN package p ON p.id = e.package_id
  JOIN pkg_survivor s ON s.package_path = p.package_path
 WHERE e.package_id <> s.keep_id;

DELETE FROM package WHERE id NOT IN (SELECT keep_id FROM pkg_survivor);
DROP TABLE pkg_survivor;

CREATE UNIQUE INDEX IF NOT EXISTS idx_package_path ON package(package_path);
";

/// M15 — vector previews (DESIGN-GUIDELINES §7). One traced-contour SVG per 3D asset, holding every
/// rendered viewpoint as its own `<g>`, replacing the per-size PNG set: the same artifact serves a
/// 32 px list row and a 780 px Quick Look, and thousands of small cache files become rows.
///
/// Its **own table**, so `SELECT` on `asset` never drags a blob. `source_key` is the mesh cache key
/// — `(path, size, mtime)` plus the proxy budget — so an edited file regenerates instead of serving
/// a preview of geometry that no longer exists.
///
/// The budget is in the key, so raising on-screen quality also invalidates: the metrics drain
/// generates at `config.preview_quality.proxy_budget()`, and a different budget is a different
/// `source_key`, which regenerates rather than serving a coarser preview than the user asked for.
const MIGRATION_15_VECTOR_PREVIEWS: &str = "
CREATE TABLE IF NOT EXISTS asset_preview (
  asset_id     INTEGER PRIMARY KEY REFERENCES asset(id) ON DELETE CASCADE,
  svg          BLOB    NOT NULL,
  view_count   INTEGER NOT NULL,
  source_key   TEXT    NOT NULL,
  generated_at TEXT    NOT NULL
);
";

/// M16 — undo op-log (UI-SPEC §2 "Ctrl/Cmd-Z" + DESIGN-GUIDELINES §7 "Trash & restore", L5).
/// A durable, append-only ledger of catalog mutations the UI can revert. Each row names the
/// operation and carries its pre-image (or the id needed to invert it) as JSON — see the
/// `revert_*` family on `Catalog`. `created_at` is unix seconds; `recent_ops`/`delete_ops`
/// manage the tail.
const MIGRATION_16_OP_LOG: &str = "
CREATE TABLE IF NOT EXISTS op_log (
  id           INTEGER PRIMARY KEY,
  op_kind      TEXT    NOT NULL,        -- 'set_tags' | 'set_trashed' | 'create_collection' | ...
  payload_json TEXT    NOT NULL,
  created_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_oplog_created ON op_log(created_at);
";

const MIGRATION_17_OP_LOG_REDO: &str = "
ALTER TABLE op_log ADD COLUMN forward_json TEXT;  -- the redo payload; NULL = payload_json IS the forward too
ALTER TABLE op_log ADD COLUMN undone_at INTEGER;  -- set on undo; redo applies the forward and clears it again
CREATE INDEX IF NOT EXISTS idx_oplog_undone ON op_log(undone_at);
";

/// M18 — source availability (DATA-MODEL §1, UI-SPEC §11.1).
///
/// A source root going away *after* indexing is the normal end state for an external drive or a
/// moved folder, and nothing in the schema could say so: `watch_enabled` is the user's intent, not
/// the disk's answer. `state` is **derived** — the open/scan health check writes it — and nothing
/// is ever deleted because a root went missing.
const MIGRATION_18_SOURCE_STATE: &str = "
ALTER TABLE import_source ADD COLUMN state TEXT NOT NULL DEFAULT 'available';  -- available|paused|unavailable
ALTER TABLE import_source ADD COLUMN last_seen_at INTEGER;                     -- unix seconds the root last resolved
";

/// M19 — export history (FEATURES §7.1 "Recent exports", §7.6).
///
/// A table of its own rather than a column on `import_record`, because the two are different acts
/// and the product keeps their verbs apart on purpose (UI-SPEC §16.2): **Import** puts files into a
/// registered project, **Export** copies them to a folder the user chose. `import_record` cannot
/// hold an export even if we wanted it to — its `project_id` is `NOT NULL` and its `dest_path` is
/// project-relative, so undo resolves it against the project root.
///
/// One row per **file written**, not per asset: undo has to delete exactly what was written, and a
/// dependency closure means one pick can produce several files. `asset_id` goes `NULL` rather than
/// cascading, so trashing an asset later does not quietly erase the record that it was exported —
/// history the user might still want to undo.
const MIGRATION_19_EXPORT_HISTORY: &str = "
CREATE TABLE IF NOT EXISTS export_record (
    id          INTEGER PRIMARY KEY,
    batch_id    TEXT    NOT NULL,           -- one export run
    asset_id    INTEGER REFERENCES asset(id) ON DELETE SET NULL,
    dest_path   TEXT    NOT NULL,           -- absolute folder the run wrote into
    file_name   TEXT    NOT NULL,           -- the file written inside it
    exported_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_export_batch ON export_record(batch_id);
";

/// M20 — one staging tray that belongs to no project yet (DATA-MODEL §9, UI-SPEC §16.2).
///
/// M5 made trays per-project and **deleted** the legacy shared one, on the reading that a
/// shortlist only means something once there is an editor to send it to. That was true of the
/// agent plane and false of the app: the desktop tray is the way a person collects picks, and
/// the Unity plugin does not exist yet, so *every* user is in the state M5 treated as impossible.
/// The shell kept its own in-memory list instead — two trays that never agreed, and picks that
/// did not survive a restart. See ADR-0010.
///
/// The index is what M5's could not express. `idx_collection_staging` is
/// `UNIQUE(project_id) WHERE is_staging=1`, and SQLite treats NULLs as distinct in a UNIQUE
/// index, so it constrains nothing for a project-less row — which is why M5 had to delete them
/// rather than rely on it. This one is over a constant, so it admits exactly one such row.
const MIGRATION_20_UNPROJECTED_STAGING: &str = "
CREATE UNIQUE INDEX IF NOT EXISTS idx_collection_staging_unprojected
  ON collection(is_staging) WHERE is_staging=1 AND project_id IS NULL;
";

/// M23 — per-pack workspace retention (UI-SPEC §15 / §4, INGESTION §2 "Workspace retention").
///
/// Deliberately **not** `package.pinned`, which already means "Add to Library" (M7): whether a
/// pack shows in the grid and whether its extracted bytes are worth hundreds of megabytes are
/// different questions, and one switch answering both would make freeing disk space cost you the
/// pack's visibility.
///
/// A pack that is *not* kept is still fully searchable, filterable and previewable — its payloads
/// resolve out of the archive by surgical pull instead of off disk, which is slower per open, not
/// absent.
const MIGRATION_23_KEEP_CACHED: &str = "
ALTER TABLE package ADD COLUMN keep_cached INTEGER NOT NULL DEFAULT 0;
";

/// M24 — put back the assets the broken API tagger swallowed (AI-PIPELINE §5).
///
/// `OpenAiTagger` never overrode `Tagger::caption`, and `compute_tags` passes `image: None` on
/// purpose because the caption phase is meant to carry the picture. So `try_tag` short-circuited on
/// the missing image, returned an empty result without making one HTTP request, and `store_tags`
/// wrote `set_tags(id, "ai", Some(model), &[])` — which clears `tags_dirty`. Switching on cloud
/// tagging therefore marked every asset *done, no tags* and drained the Identify backlog for good.
///
/// The empty write leaves **no trace of who did it**: an empty set writes no `asset_tag` row, so
/// there is no `model_id` to match on. The honest repair is every asset marked done that carries no
/// tags at all. That over-covers by the assets a local pass genuinely found nothing for — the right
/// way to be wrong here, since those cost one local pass to redo, while a swallowed asset is
/// invisible for ever.
///
/// Safe against the `asset_fts_au` trigger, which re-indexes with `tags_concat = ''`: every row
/// this touches has no tags, so `''` is already what the index holds.
const MIGRATION_24_REDIRTY_SWALLOWED_TAGS: &str = "
UPDATE asset SET tags_dirty = 1
 WHERE deleted_at IS NULL AND tags_dirty = 0
   AND NOT EXISTS (SELECT 1 FROM asset_tag t WHERE t.asset_id = asset.id);
";

/// M22 — drop edges that point at Unity's own built-in resource libraries.
///
/// A prefab painted with Unity's *default* material declares the built-in-resources GUID, and
/// nothing in any catalog will ever be that file — so the edge is `missing` for good. It made the
/// Inspector warn that "missing links are skipped on export" about a link that is not broken, and
/// offered a relink the user has nothing to point at. `deps::guid_in` now filters these at harvest;
/// this clears the ones already minted (one in the reference library).
///
/// Scoped to unresolved rows, so a real asset that somehow carries such a GUID is left alone.
const MIGRATION_22_DROP_BUILTIN_EDGES: &str = "
DELETE FROM asset_relationship
 WHERE to_asset_id IS NULL
   AND declared_path IN ('0000000000000000f000000000000000',
                         '0000000000000000e000000000000000',
                         '0000000000000000d000000000000000');
";

/// M21 — backfill the Asset Store EULA onto packs that came from the store cache.
///
/// The licence harvest (INGESTION.md §2) has always been able to state this: a pack with a
/// `publisher` was read out of the `<Publisher>/<Category>/` cache tree, and where the pack
/// itself says nothing, where it came from is the licence. Only the desktop write path never
/// called the setter, so 87 packs in the reference library recorded no licence at all — and a
/// re-harvest cannot reach them without re-inflating every archive to learn a fact the
/// `publisher` column already carries.
///
/// Guarded on `license IS NULL`, so a pack that stated its own licence keeps it, and the
/// migration is a no-op the second time.
const MIGRATION_21_STORE_PACK_LICENSE: &str = "
UPDATE package
   SET license     = 'Unity Asset Store EULA',
       license_url = 'https://unity.com/legal/as-terms'
 WHERE publisher IS NOT NULL AND license IS NULL;
";

const MIGRATION_12_FAVORITES: &str = "
ALTER TABLE asset ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS idx_asset_favorite ON asset(favorite) WHERE favorite=1;
";

/// M14 — in-pack assets (DATA-MODEL §7 \"In-pack assets\"). Links an `asset_file` to the
/// `package_entry` locator holding its `tar_offset`/`size_bytes`, so a file's bytes resolve
/// *extracted* (`workspace_rel`) → *in-pack* (`package_entry_id`) → *on-disk* (`rel_path`).
/// Importing a pack mints an in-pack asset per manifest entry; the embedding/tag/deps drains
/// identify it in place by surgically pulling one payload at a time, so a pack is a searchable
/// library without ever being unpacked. `materialized` is derived from the ladder, never stored.
const MIGRATION_14_IN_PACK_ASSETS: &str = "
ALTER TABLE asset_file ADD COLUMN package_entry_id INTEGER REFERENCES package_entry(id);
CREATE INDEX IF NOT EXISTS idx_file_pkgentry
  ON asset_file(package_entry_id) WHERE package_entry_id IS NOT NULL;
";

/// M38 — an `exact_tag` rule names the tag as the catalog stores it (v2 P7 API gaps 3;
/// DATA-MODEL §4, ENGINE-API §2 `add_rule`).
///
/// `apply_mapping` compares an `exact_tag` pattern with `tag.norm_name`, which carries its
/// namespace (`free:rock`, [`normalize_tag`]); the Mapping tab used to write the bare value
/// (`rock`), and such a rule never matched anything. Every `exact_tag` pattern is rewritten to
/// the form [`Catalog::add_rule`] now stores — [`exact_tag_pattern_in`], the same function, so the
/// migration and a rule written today cannot disagree: a namespaced pattern has both halves
/// normalised (`Material:Metal_Plate` → `material:metal plate`), and a bare one gets the
/// namespace of the tag stored under its value — the most used when several namespaces carry it,
/// then by name — or `free` when none does. A pattern that normalises to nothing is left as it
/// was. Only `mapping_rule.pattern` changes; no assignment is touched (the next Apply uses the new
/// form).
///
/// The step is Rust ([`m38_exact_tag_namespaces`], in [`DATA_STEPS`]), run inside the step's
/// transaction after the backup. It was SQL until review-fixes-1, and that SQL lowered ASCII
/// only, kept tabs and newlines, and skipped namespaced patterns; it had only ever run on test
/// catalogs, so the step was corrected in place rather than followed by another.
const MIGRATION_38_EXACT_TAG_NAMESPACES: &str = "";

/// M38's data step: every `exact_tag` pattern as [`exact_tag_pattern_in`] writes it.
fn m38_exact_tag_namespaces(conn: &Connection) -> Result<()> {
    let rules: Vec<(i64, String)> = {
        let mut stmt = conn
            .prepare("SELECT id, pattern FROM mapping_rule WHERE match_type = 'exact_tag'")
            .map_err(|e| CoreError::Catalog(format!("M38 rules: {e}")))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| CoreError::Catalog(format!("M38 rules: {e}")))?;
        rows.collect::<rusqlite::Result<_>>()
            .map_err(|e| CoreError::Catalog(format!("M38 rules: {e}")))?
    };
    for (id, pattern) in rules {
        let stored = match exact_tag_pattern_in(conn, &pattern) {
            Ok(stored) => stored,
            // Names no tag once normalised: left as it was, as before.
            Err(CoreError::Invalid(_)) => continue,
            Err(e) => return Err(e),
        };
        if stored != pattern {
            conn.execute(
                "UPDATE mapping_rule SET pattern = ?1 WHERE id = ?2",
                params![stored, id],
            )
            .map_err(|e| CoreError::Catalog(format!("M38 rule {id}: {e}")))?;
        }
    }
    Ok(())
}

/// [`Catalog::exact_tag_pattern`] on any connection — the one definition `add_rule` and M38 share.
fn exact_tag_pattern_in(conn: &Connection, pattern: &str) -> Result<String> {
    let refuse = || CoreError::Invalid(format!("the exact_tag pattern {pattern:?} names no tag"));
    if let Some((ns, value)) = pattern.split_once(':') {
        if ns.trim().is_empty() {
            return Err(refuse());
        }
        return normalize_tag(ns, value)
            .map(|(norm, _)| norm)
            .ok_or_else(refuse);
    }
    let (free, _) = normalize_tag("free", pattern).ok_or_else(refuse)?;
    let value = &free["free:".len()..];
    let ns: Option<String> = conn
        .query_row(
            "SELECT substr(t.norm_name, 1, instr(t.norm_name, ':') - 1) FROM tag t
              WHERE substr(t.norm_name, instr(t.norm_name, ':') + 1) = ?1
              ORDER BY (SELECT COUNT(*) FROM asset_tag at WHERE at.tag_id = t.id) DESC,
                       t.norm_name ASC
              LIMIT 1",
            params![value],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CoreError::Catalog(format!("exact_tag namespace: {e}")))?;
    Ok(match ns {
        Some(ns) if !ns.is_empty() => format!("{ns}:{value}"),
        _ => free,
    })
}

/// M37 — "nothing to draw" is not a failure (v2 P8; DATA-MODEL §8.1).
///
/// A model with no geometry — an animation clip, an empty file — was recorded as a `failed`
/// preview and visual-embed stage, and so counted, marked and offered for retry as though
/// something were broken. It gets a kind of its own, `nothing_to_draw`, which the counts leave
/// out. SQLite cannot widen a `CHECK`, so the table is rebuilt (same columns, same key, same
/// index). The data step moves the drawing stages' rows for that reason — both spellings: an
/// FBX with no mesh failed to *load* ("no triangle meshes in file", recorded `unreadable`), and
/// one that loaded and drew nothing was `failed` — and drops the metrics stage's row for the
/// same load error: a model with no triangles is a measurement, and is measured again.
const MIGRATION_37_NOTHING_TO_DRAW: &str = "
CREATE TABLE asset_stage_failure_m37 (
    asset_id  INTEGER NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    stage     TEXT NOT NULL CHECK (stage IN ('metrics', 'dependencies', 'preview', 'audio_embed',
                                             'audio_tags', 'visual_embed', 'tags')),
    kind      TEXT NOT NULL CHECK (kind IN ('unreachable', 'unreadable', 'failed',
                                            'nothing_to_draw')),
    reason    TEXT NOT NULL,
    attempts  INTEGER NOT NULL DEFAULT 1,
    failed_at INTEGER NOT NULL,
    PRIMARY KEY (asset_id, stage)
) WITHOUT ROWID;
INSERT INTO asset_stage_failure_m37 (asset_id, stage, kind, reason, attempts, failed_at)
SELECT asset_id, stage,
       CASE WHEN stage IN ('preview', 'visual_embed')
                 AND reason IN ('the model has no geometry to draw',
                                'the model could not be loaded: no triangle meshes in file')
            THEN 'nothing_to_draw' ELSE kind END,
       CASE WHEN stage IN ('preview', 'visual_embed')
                 AND reason = 'the model could not be loaded: no triangle meshes in file'
            THEN 'the model has no geometry to draw' ELSE reason END,
       attempts, failed_at
  FROM asset_stage_failure
 -- A model with no mesh is measured (no triangles), not unreadable: the row goes, its
 -- metrics flag is still raised, and the next pass measures it.
 WHERE NOT (stage = 'metrics'
            AND reason = 'the model could not be loaded: no triangle meshes in file');
DROP TABLE asset_stage_failure;
ALTER TABLE asset_stage_failure_m37 RENAME TO asset_stage_failure;
CREATE INDEX idx_stage_failure_stage ON asset_stage_failure(stage, asset_id);
";

/// M36 — duplicate groups the person kept (v2 P8 Task 8, *Keep both*; DATA-MODEL §5).
///
/// A dismissal is the group's **member set** — its asset ids, sorted, comma-joined — and its
/// kind. A group is recomputed on every read, so the set is what "the group the person looked
/// at" means: a copy joining it, or a member leaving, is another set, and is shown again. A new
/// table; no row changes.
const MIGRATION_36_DUPLICATE_DISMISSALS: &str = "
CREATE TABLE duplicate_dismissal (
    kind         TEXT NOT NULL CHECK (kind IN ('exact', 'near')),
    member_key   TEXT NOT NULL,
    dismissed_at INTEGER NOT NULL,
    PRIMARY KEY (kind, member_key)
) WITHOUT ROWID;
";

/// M41 — the Library's name key, stored (v2 P8 read model, step 8; DATA-MODEL §2).
///
/// `asset.name_key` is the name a Library row is ordered and searched by — its primary file's
/// stem, lowercased by Unicode's rules ([`name_key`]). SQLite's `lower()` folds ASCII only, so the
/// key is computed in Rust and written by every writer of a primary file's path (`record_crawl`,
/// `mint_in_pack_assets`, and `moves.rs`'s repoint and supersede). With it a Library page in name
/// order is read off `idx_asset_name_key` and costs its own size. `NULL` is "not keyed yet": a
/// column and an index only, so opening a large catalog does not wait on a pass over it — the
/// idle lane backfills a slice at a time ([`Catalog::backfill_name_keys`]), and the reads take
/// the Rust path until no library row is left without a key ([`Catalog::name_keys_complete`],
/// which the same index answers).
const MIGRATION_41_NAME_KEY: &str = "
ALTER TABLE asset ADD COLUMN name_key TEXT;
CREATE INDEX idx_asset_name_key ON asset(name_key);
";

/// M44 — what Lodestash wrote, so undo and Overwrite can tell its unchanged copy from a file the
/// person changed (KANBAN R20, ADR-0046; DATA-MODEL §9, §9.1, §13).
///
/// `written_size` / `written_hash` are the length and BLAKE3 (hex) of the file a Level 1 copy or
/// an export wrote, or of what was at `dest_path` when the plugin acked; `meta_size` / `meta_hash`
/// those of the `.meta` a Level 1 copy carried beside it (ADR-0040). `NULL` is not recorded: every
/// row from before this step, which undo keeps and Overwrite leaves, since nothing can show the
/// file is still Lodestash's own. Columns only: no row changes.
const MIGRATION_44_WRITTEN_FINGERPRINTS: &str = "
ALTER TABLE import_record ADD COLUMN written_size INTEGER;
ALTER TABLE import_record ADD COLUMN written_hash TEXT;
ALTER TABLE import_record ADD COLUMN meta_size    INTEGER;
ALTER TABLE import_record ADD COLUMN meta_hash    TEXT;
ALTER TABLE export_record ADD COLUMN written_size INTEGER;
ALTER TABLE export_record ADD COLUMN written_hash TEXT;
";

/// M43 — a pack entry's picture size and sound length, read off its own payload (v2 designs 8;
/// DATA-MODEL §7, §13).
///
/// `package_entry.width_px` / `height_px` / `duration_ms` are what the entry's payload header says
/// as the manifest read streams past it (`lodestash_ingest::entry_measure`): the pack browser's
/// third column for an entry no appraisal has measured. `NULL` is not measured — a format that
/// does not say up front, or a pack recorded before this build, which the idle lane re-reads
/// ([`ENTRY_META_VERSION`] 2). Columns only: no row changes.
const MIGRATION_43_ENTRY_MEASURES: &str = "
ALTER TABLE package_entry ADD COLUMN width_px    INTEGER;
ALTER TABLE package_entry ADD COLUMN height_px   INTEGER;
ALTER TABLE package_entry ADD COLUMN duration_ms INTEGER;
";

/// M42 — an agent's tag review decisions, kept (v2 MCP analysis port; DATA-MODEL §4, ENGINE-API
/// §8.5).
///
/// One row per decision of a `review_tags` review that committed: the association it named
/// (`namespace`, `value`, `source` — the reviewed producer, never the reviewer), `accept` or
/// `reject` and why, who reviewed (`ai:<configured producer>`), and the asset's annotation
/// revision **after** the review (`reviewed_revision`) — so `get_asset` can say whether a decision
/// still describes the asset's assignments. `op_id` is the review's `tag_batch` history row: a
/// review undone is not read back (and is again once redone); it is not a foreign key, because the
/// history's tail is pruned and the decision outlives it. A removed asset's decisions go with its
/// row. A new table; no row changes. A rejection is not a suppression rule: nothing reads this
/// table to stop identification proposing the term again.
const MIGRATION_42_TAG_REVIEWS: &str = "
CREATE TABLE IF NOT EXISTS tag_review (
    id                INTEGER PRIMARY KEY,
    op_id             INTEGER NOT NULL,
    asset_id          INTEGER NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    namespace         TEXT    NOT NULL,
    value             TEXT    NOT NULL,
    source            TEXT    NOT NULL,
    action            TEXT    NOT NULL CHECK (action IN ('accept', 'reject')),
    reason            TEXT    NOT NULL,
    reviewer          TEXT    NOT NULL,
    reviewed_revision TEXT    NOT NULL,
    created_at        INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tag_review_asset ON tag_review(asset_id, id);
";

/// M40 — a pack entry's import colour space (v2 P7 pack previews; DATA-MODEL §7, §14).
///
/// `package_entry.color_space` is what the entry's own `asset.meta` in the archive says
/// (`srgb` | `linear`, checked; `NULL` unknown or not a picture), kept when the manifest is read —
/// the read already holds each `.meta`, bounded. `package.entry_meta_version` says which build's
/// reading of those `.meta`s the pack's entries carry: `0` for every pack recorded before this,
/// which the idle lane re-reads, one archive at a time ([`ENTRY_META_VERSION`]). Columns only: no
/// row changes, so opening a large catalog does not wait on a pass over its archives.
const MIGRATION_40_ENTRY_COLOR_SPACE: &str = "
ALTER TABLE package_entry ADD COLUMN color_space TEXT CHECK (color_space IN ('srgb', 'linear'));
ALTER TABLE package ADD COLUMN entry_meta_version INTEGER NOT NULL DEFAULT 0;
";

/// The reading of a pack's archive this build records with its entries
/// (`package.entry_meta_version`). `1`: each picture entry's import colour space, off its
/// `asset.meta` (M40). `2`: each picture's size and sound's length, off its payload's header
/// (M43). A pack behind it is read again by the idle lane ([`Catalog::packages_behind_entry_meta`]).
pub const ENTRY_META_VERSION: i64 = 2;

/// M39 — two more measured facets (v2 P8; DATA-MODEL §14): a model's bones and a picture's
/// colour space.
///
/// Columns only, like M35: no row changes, so opening a large catalog does not wait on a pass over
/// it. Every row measured before keeps its `metrics_version` (`0` or `1`), which is now behind
/// [`METRICS_VERSION`]; the idle lane's re-measure queue reads the models and pictures among them
/// again, a batch at a time, after the metrics queue is empty — sounds have nothing new to measure
/// and are not listed. `color_space` is `srgb` | `linear`, checked; `NULL` is unknown.
const MIGRATION_39_BONES_AND_COLOR_SPACE: &str = "
ALTER TABLE asset ADD COLUMN bone_count  INTEGER;
ALTER TABLE asset ADD COLUMN color_space TEXT CHECK (color_space IN ('srgb', 'linear'));
";

/// M35 — four more measured facets (v2 P8 Task 6; DATA-MODEL §14).
///
/// Typed columns, so they can be filtered and sorted in SQL. `metrics_version` says which set of
/// facets an asset was measured for: every existing row keeps `0` — measured before these
/// existed — and is measured again **lazily, by the idle lane**, not here: this step adds columns
/// and changes no row, so opening a large catalog does not wait on a re-measure of it.
const MIGRATION_35_MORE_FACETS: &str = "
ALTER TABLE asset ADD COLUMN material_count  INTEGER;
ALTER TABLE asset ADD COLUMN sample_rate_hz  INTEGER;
ALTER TABLE asset ADD COLUMN channels        INTEGER;
ALTER TABLE asset ADD COLUMN pixel_format    TEXT;
ALTER TABLE asset ADD COLUMN metrics_version INTEGER NOT NULL DEFAULT 0;
";

/// M34 — per-stage failure state (v2 P8, review R8/B6/B9; DATA-MODEL §8.1, ADR-0028).
///
/// `asset_stage_failure` is where a stage that could not do its work for an asset says so. Until
/// it existed a stage had one way to stop being handed the same row: clear the row's queue flag —
/// which records unread work as done.
///
/// The data step undoes the most visible trace of that: an embedding stage that could not read a
/// file stored a **zero vector** and cleared `embedding_dirty`. A zero vector scores `0.0`
/// against every query, which outranks a real match that scores below zero (review B9), and it
/// made the asset promotable to `identified` on the strength of nothing. Those rows are deleted
/// and their assets re-queued; the stage reads them again and this time records why it cannot.
/// (`zeroblob(length(x))` is a blob of the same length, all zero bytes — and every f32 of a zero
/// vector is four zero bytes.)
const MIGRATION_34_STAGE_FAILURES: &str = "
CREATE TABLE asset_stage_failure (
    asset_id  INTEGER NOT NULL REFERENCES asset(id) ON DELETE CASCADE,
    stage     TEXT NOT NULL CHECK (stage IN ('metrics', 'dependencies', 'preview', 'audio_embed',
                                             'audio_tags', 'visual_embed', 'tags')),
    kind      TEXT NOT NULL CHECK (kind IN ('unreachable', 'unreadable', 'failed')),
    reason    TEXT NOT NULL,
    attempts  INTEGER NOT NULL DEFAULT 1,
    failed_at INTEGER NOT NULL,
    PRIMARY KEY (asset_id, stage)
) WITHOUT ROWID;
CREATE INDEX idx_stage_failure_stage ON asset_stage_failure(stage, asset_id);

UPDATE asset SET embedding_dirty = 1
 WHERE id IN (SELECT asset_id FROM asset_embedding
               WHERE length(embedding) > 0 AND embedding = zeroblob(length(embedding)));
DELETE FROM asset_embedding
 WHERE length(embedding) > 0 AND embedding = zeroblob(length(embedding));
";

/// M33 — the Library's operations (v2 plan P3 Task 3.6).
///
/// - What the person sets per project (UI-SPEC §16.1–§16.2): the project's colour (its dot in the
///   switcher and the staging tray) and the destination subfolder under `Assets/` its imports land
///   in. Both NULL until set: NULL colour is "the UI picks one", NULL subfolder the import default.
/// - `asset.file_deleted_at` (ADR-0027):
///   the person deleted the asset's file (to the recycle bin). The row is kept — out of the
///   library (`deleted_at` is set too) and **not** in the Trash — and a scan that finds the same
///   content at its path brings it back live ([`Catalog::record_crawl`]).
const MIGRATION_33_PROJECT_PREFS: &str = "
ALTER TABLE project ADD COLUMN color TEXT;
ALTER TABLE project ADD COLUMN dest_subfolder TEXT;
ALTER TABLE asset ADD COLUMN file_deleted_at INTEGER;
";

/// M32 — the two per-file lookups become index searches (v2 plan Task 1.4, review P1).
///
/// `record_crawl` looks every crawled path up in its source (`CRAWL_LOOKUP_SQL`). With no index
/// led by `rel_path`, SQLite walked the source's assets by `idx_asset_source` and probed each one,
/// so persisting a crawl was quadratic: 2,000 lookups over a 20k-asset replica took 4.5 s.
/// `materialize_in_pack_assets` finds each extracted file's entry by `(package_id, pathname)`
/// (`MATERIALIZE_SQL`) and walked the whole pack's manifest per file. Indexes only — no row changes.
const MIGRATION_32_LOOKUP_INDEXES: &str = "
CREATE INDEX IF NOT EXISTS idx_file_rel_path ON asset_file(rel_path);
CREATE INDEX IF NOT EXISTS idx_pkgentry_path ON package_entry(package_id, pathname);
";

/// M31 — the catalog's own identity (v1 plan S11, ENGINE-API §8.4).
///
/// Two processes can each hold a catalog and each be "Lodestash": a headless MCP server forwarding a
/// write has to know the app it reached has the same catalog open, and `get_server_info` reports it
/// so a client can tell two libraries apart. A path is not an identity — it changes when the file
/// moves and collides across machines — so the catalog carries a random id, minted once here.
const MIGRATION_31_CATALOG_IDENTITY: &str = "
CREATE TABLE catalog_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
INSERT INTO catalog_meta (key, value) VALUES ('catalog_id', lower(hex(randomblob(16))));
";

/// M30 — a durable per-model embedding generation (v1 plan S09).
///
/// A resident vector snapshot has to know when it is stale, and a GUI process cannot notify a
/// headless one: the fact has to live in the catalog. Every embedding write bumps its model's
/// generation inside the same transaction, so a reader that sees the rows also sees the number that
/// describes them. Existing models start at 1 — no vector is touched, and an empty cache on restart
/// is the correct starting state.
const MIGRATION_30_EMBEDDING_GENERATION: &str = "
CREATE TABLE embedding_generation (
    model_id   TEXT    PRIMARY KEY,
    generation INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
INSERT INTO embedding_generation (model_id, generation, updated_at)
SELECT model_id, 1, COALESCE(MAX(created_at), 0) FROM asset_embedding GROUP BY model_id;
";

/// M29 — the role a texture binding fills (v1 plan S07). `asset_relationship.role` holds the material
/// property a `uses_texture` edge was harvested from (`_MainTex`, `_BumpMap`…), so a preview paints
/// with the albedo instead of whichever texture has the lowest id. Every live material is queued for
/// one more dependency scan to fill it; until then, and for every edge without one, the texture's
/// file name decides (`material_inputs::albedo_rank`).
const MIGRATION_29_TEXTURE_ROLES: &str = "
ALTER TABLE asset_relationship ADD COLUMN role TEXT;
UPDATE asset SET deps_dirty = 1
 WHERE deleted_at IS NULL
   AND media_type_id IN (SELECT id FROM media_type WHERE code = 'material');
";

/// M28 — prefab evidence, per file and per renderer slot (v1 plan S06, ADR-0018).
///
/// `prefab_file` is one `.prefab` as last read: the scope it was walked under (a source root or the
/// package workspace), its path, and the size/mtime revision it was read at, so a walk re-parses
/// only what moved. `prefab_binding` is what it declares — one row per renderer slot, paired by the
/// renderer's own GameObject instead of by whole-file co-occurrence. The `unity_prefab` edges are
/// derived from these rows (`Catalog::reconcile_prefab_edges`).
///
/// The edges already recorded came from whole-file pairings that no row attributes to a prefab.
/// They become the evidence of the reserved scope `legacy`, so nothing is deleted before a reharvest
/// has replaced it: a source's legacy pairings are retired when a walk of that source completes,
/// and whatever is left when a walk of every scope does. The pairings no prefab repeats go then.
///
/// In-pack assets take the GUID their package manifest names — the folder a `.unitypackage` files
/// each asset under — because an extracted pack has no `.meta` to read it from. Materialized rows
/// are queued for the dependency scan the archive could not give them.
const MIGRATION_28_PREFAB_EVIDENCE: &str = "
CREATE TABLE prefab_file (
    id    INTEGER PRIMARY KEY,
    scope TEXT    NOT NULL,
    path  TEXT    NOT NULL,
    size  INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    UNIQUE(scope, path)
);
CREATE TABLE prefab_binding (
    prefab_id     INTEGER NOT NULL REFERENCES prefab_file(id) ON DELETE CASCADE,
    game_object   INTEGER NOT NULL,
    renderer      INTEGER NOT NULL,
    slot          INTEGER NOT NULL,
    mesh_guid     TEXT    NOT NULL,
    material_guid TEXT    NOT NULL,
    PRIMARY KEY (prefab_id, renderer, slot, mesh_guid)
);
CREATE INDEX idx_prefab_binding_pair ON prefab_binding(mesh_guid, material_guid);
INSERT INTO prefab_file (scope, path, size, mtime) VALUES ('legacy', 'legacy', 0, 0);
INSERT INTO prefab_binding (prefab_id, game_object, renderer, slot, mesh_guid, material_guid)
SELECT f.id, 0, 0, r.id, a.unity_guid, r.declared_path
  FROM asset_relationship r
  JOIN asset a       ON a.id = r.from_asset_id
  JOIN prefab_file f ON f.scope = 'legacy'
 WHERE r.source = 'unity_prefab' AND a.unity_guid IS NOT NULL AND r.declared_path IS NOT NULL;
UPDATE asset SET unity_guid = (SELECT pe.guid FROM asset_file af
                                 JOIN package_entry pe ON pe.id = af.package_entry_id
                                WHERE af.id = asset.primary_file_id)
 WHERE unity_guid IS NULL
   AND EXISTS (SELECT 1 FROM asset_file af
                WHERE af.id = asset.primary_file_id AND af.package_entry_id IS NOT NULL);
UPDATE asset SET deps_dirty = 1
 WHERE deleted_at IS NULL
   AND EXISTS (SELECT 1 FROM asset_file af
                WHERE af.id = asset.primary_file_id
                  AND af.package_entry_id IS NOT NULL AND af.workspace_rel IS NOT NULL);
";

/// M27 — durable receipts for agent tag requests (v1 plan S05, ENGINE-API §8.3).
///
/// One row per committed `write_tags` request: the id the caller chose, a digest of its validated
/// body, the history row it recorded and its terminal result. Written in the batch's own
/// transaction, so a receipt exists exactly when the write does. Deliberately not the undo log:
/// that tail is capped at 200 and a retry must still find its receipt after it has scrolled away.
/// Same id and body returns the recorded result; same id with a different body is a conflict.
const MIGRATION_27_TAG_REQUEST_RECEIPTS: &str = "
CREATE TABLE tag_request (
    request_id  TEXT PRIMARY KEY,
    body_digest TEXT NOT NULL,
    op_id       INTEGER,
    result_json TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);
";

/// M26 — who wrote an association, and whose history it is (v1 plan S04, ADR-0017).
///
/// `op_log.origin` partitions undo retention: the interactive tail (`user`, `agent`) and the
/// background lane each keep their own 200 rows, so a model's backlog can never push a person's
/// last edit out of reach. Every row already recorded was a person's action, hence the default.
///
/// AI associations are keyed per producer from here on (`ai:<producer>`). The bare `ai` rows before
/// this cannot be attributed: the local drain stored its zero-shot proposals under the VLM's model
/// id, and a cloud pass stored its local fallback under the cloud model's. So they become
/// `ai:legacy` — the recorded model id kept exactly as it was, the producer admitted unknown —
/// rather than receive a producer nobody can vouch for.
const MIGRATION_26_TAG_PROVENANCE: &str = "
ALTER TABLE op_log ADD COLUMN origin TEXT NOT NULL DEFAULT 'user';
UPDATE asset_tag SET source = 'ai:legacy' WHERE source = 'ai';
";

/// M25 — FTS over a canonical view, and only the searchable columns re-index (v1 plan S03).
///
/// M1 declared `asset` the external-content table of `asset_fts`, but `tags_concat` is not an
/// `asset` column. Ordinary MATCH still returned rowids, so nothing looked wrong — while reading the
/// indexed text back and FTS5's own `rebuild` both failed with "no such column: T.tags_concat". And
/// every UPDATE of `asset` — a status promotion, the four dirty flags, `updated_at` — rewrote the
/// row's index entry, because the trigger fired on any column.
///
/// The text now lives in one view, `asset_search_text` (deterministic: distinct tag names, sorted),
/// and `asset_fts` is a plain FTS5 table populated from it. A plain table keeps its own copy of the
/// text — a few MB at this scale — and that is the point: a re-index is "delete this rowid, insert
/// the view's row", so no writer has to remember the old tag string. External content demanded
/// exactly that, and forgetting it is how tokens got stranded (see M11). The asset trigger fires only
/// on `name`/`description`; tag writes re-index once per asset in Rust ([`refresh_fts`]); renaming a
/// tag re-indexes every asset carrying it. Derived state only — no source, tag or embedding row is
/// touched.
const MIGRATION_25_FTS_OVER_A_VIEW: &str = "
DROP TRIGGER IF EXISTS asset_fts_ai;
DROP TRIGGER IF EXISTS asset_fts_ad;
DROP TRIGGER IF EXISTS asset_fts_au;
DROP TABLE IF EXISTS asset_fts;

CREATE VIEW asset_search_text AS
SELECT a.id, a.name, a.description,
       COALESCE((SELECT group_concat(name, ' ' ORDER BY name)
                   FROM (SELECT DISTINCT t.name
                           FROM asset_tag at JOIN tag t ON t.id = at.tag_id
                          WHERE at.asset_id = a.id)), '') AS tags_concat
  FROM asset a;

CREATE VIRTUAL TABLE asset_fts USING fts5(
    name, description, tags_concat,
    tokenize='unicode61 remove_diacritics 2'
);
INSERT INTO asset_fts(rowid, name, description, tags_concat)
    SELECT id, name, description, tags_concat FROM asset_search_text;

CREATE TRIGGER asset_fts_ai AFTER INSERT ON asset BEGIN
    INSERT INTO asset_fts(rowid, name, description, tags_concat)
        SELECT id, name, description, tags_concat FROM asset_search_text WHERE id = new.id;
END;
CREATE TRIGGER asset_fts_au AFTER UPDATE OF name, description ON asset BEGIN
    DELETE FROM asset_fts WHERE rowid = old.id;
    INSERT INTO asset_fts(rowid, name, description, tags_concat)
        SELECT id, name, description, tags_concat FROM asset_search_text WHERE id = new.id;
END;
CREATE TRIGGER asset_fts_ad AFTER DELETE ON asset BEGIN
    DELETE FROM asset_fts WHERE rowid = old.id;
END;
CREATE TRIGGER tag_fts_rename AFTER UPDATE OF name ON tag BEGIN
    DELETE FROM asset_fts WHERE rowid IN (SELECT asset_id FROM asset_tag WHERE tag_id = new.id);
    INSERT INTO asset_fts(rowid, name, description, tags_concat)
        SELECT id, name, description, tags_concat FROM asset_search_text
         WHERE id IN (SELECT asset_id FROM asset_tag WHERE tag_id = new.id);
END;
";

/// M11 — tagging queue + working FTS tag column (§2 facets, IDENTIFICATION-AND-SEARCH §2).
/// `tags_dirty` is the fourth drain flag, beside `metrics_dirty`/`embedding_dirty`/`deps_dirty`.
///
/// The three FTS triggers are **replaced**, not added to: they wrote a literal `''` into
/// `tags_concat`, so a tag could never be searchable and — worse — an asset rename issued a
/// `delete` carrying `''` instead of the row's real tag text, which would leave stale tokens in the
/// index the moment tags existed. The subquery makes each trigger self-consistent.
const MIGRATION_11_TAGGING: &str = "
ALTER TABLE asset ADD COLUMN tags_dirty INTEGER NOT NULL DEFAULT 1;
CREATE INDEX IF NOT EXISTS idx_asset_tags_dirty ON asset(tags_dirty) WHERE tags_dirty=1;

DROP TRIGGER IF EXISTS asset_fts_ai;
DROP TRIGGER IF EXISTS asset_fts_ad;
DROP TRIGGER IF EXISTS asset_fts_au;
CREATE TRIGGER asset_fts_ai AFTER INSERT ON asset BEGIN
    INSERT INTO asset_fts(rowid, name, description, tags_concat)
    VALUES (new.id, new.name, new.description,
            (SELECT COALESCE(group_concat(t.name, ' '), '')
               FROM asset_tag at JOIN tag t ON t.id = at.tag_id
              WHERE at.asset_id = new.id));
END;
CREATE TRIGGER asset_fts_ad AFTER DELETE ON asset BEGIN
    INSERT INTO asset_fts(asset_fts, rowid, name, description, tags_concat)
    VALUES ('delete', old.id, old.name, old.description,
            (SELECT COALESCE(group_concat(t.name, ' '), '')
               FROM asset_tag at JOIN tag t ON t.id = at.tag_id
              WHERE at.asset_id = old.id));
END;
CREATE TRIGGER asset_fts_au AFTER UPDATE ON asset BEGIN
    INSERT INTO asset_fts(asset_fts, rowid, name, description, tags_concat)
    VALUES ('delete', old.id, old.name, old.description,
            (SELECT COALESCE(group_concat(t.name, ' '), '')
               FROM asset_tag at JOIN tag t ON t.id = at.tag_id
              WHERE at.asset_id = old.id));
    INSERT INTO asset_fts(rowid, name, description, tags_concat)
    VALUES (new.id, new.name, new.description,
            (SELECT COALESCE(group_concat(t.name, ' '), '')
               FROM asset_tag at JOIN tag t ON t.id = at.tag_id
              WHERE at.asset_id = new.id));
END;
";

const MIGRATION_10_DEPENDENCY_SCAN: &str = "
ALTER TABLE asset ADD COLUMN deps_dirty INTEGER NOT NULL DEFAULT 1;
CREATE INDEX IF NOT EXISTS idx_asset_deps_dirty ON asset(deps_dirty) WHERE deps_dirty=1;
CREATE INDEX IF NOT EXISTS idx_asset_unity_guid ON asset(unity_guid) WHERE unity_guid IS NOT NULL;
";

/// A package-extracted asset rehydrated from the catalog (UI "cache extracted packs" toggle).
#[derive(Debug, Clone)]
pub struct HydratedExtracted {
    pub package_name: String,
    /// Path inside the extraction workspace (workspace-relative).
    pub workspace_rel: String,
    /// The owning package's Add-to-Library pin (M7).
    pub pinned: bool,
    pub asset: HydratedAsset,
}

/// An in-pack asset rehydrated from the catalog (DATA-MODEL §7 / M14): its bytes are still inside
/// the `.unitypackage`, located by `pack_path` + `tar_offset` + `size` for on-demand pull.
#[derive(Debug, Clone)]
pub struct HydratedInPack {
    pub package_name: String,
    /// The owning package's Add-to-Library pin (M7) — a pinned pack rehydrates into the grid.
    pub pinned: bool,
    /// Absolute path to the `.unitypackage` holding this asset's payload.
    pub pack_path: String,
    pub tar_offset: i64,
    pub size: i64,
    pub asset: HydratedAsset,
}

/// One `package` row for the Unity Assets screen (DATA-MODEL §7).
#[derive(Debug, Clone, PartialEq)]
pub struct PackageListing {
    pub id: i64,
    pub name: String,
    pub publisher: Option<String>,
    pub category: Option<String>,
    pub package_path: String,
    pub asset_count: Option<i64>,
    pub unpacked_at: Option<i64>,
    pub pinned: bool,
    /// Harvested from the pack (DATA-MODEL §7). `None` = the pack didn't say.
    pub version: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub attribution: Option<String>,
    /// M23 — its extracted bytes are worth keeping. Not `pinned`; see the migration.
    pub keep_cached: bool,
    /// `built_in` | `urp` | `hdrp` | `mixed` (DATA-MODEL §12); `None` = not determined.
    pub pipeline: Option<String>,
}

/// A registered Unity editor (ENGINE-API §5.1 / DATA-MODEL §9). The plugin upserts its row on
/// panel open and heartbeats `last_seen_at`; exactly one row is `is_active` at a time.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ProjectRow {
    pub id: i64,
    pub name: String,
    pub project_path: String,
    pub unity_version: Option<String>,
    pub pipeline: Option<String>,
    pub is_active: bool,
    pub last_seen_at: Option<i64>,
    /// The person's colour for it (M33); `None` until set.
    pub color: Option<String>,
    /// Where under `Assets/` its imports land (M33); `None` is the import default.
    pub dest_subfolder: Option<String>,
}

/// One asset to record as imported into a project (the durable outcome of the ENGINE-API §5 flow).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportSpec {
    pub asset_id: i64,
    pub source_package_id: Option<i64>,
    /// In-project path, e.g. `Assets/Wildlife/Beaver.fbx`.
    pub dest_path: String,
    /// GUID Unity assigned; `None` until a plugin ack refines it (ENGINE-API §5.3).
    pub unity_guid: Option<String>,
    pub with_deps: bool,
    /// What Lodestash wrote at `dest_path` (M44): the Level 1 copy's bytes, or what was there when
    /// the plugin acked. `None` — a record from before M44 — is never removed by undo nor replaced
    /// by an overwrite: nothing can show the file is unchanged (ADR-0046).
    #[serde(default)]
    pub written: Option<Fingerprint>,
    /// The `.meta` Lodestash wrote beside it (M44, ADR-0040's carried `.meta`); `None` when it
    /// wrote none. Recorded, not judged: the `.meta` follows its file's verdict (ADR-0046).
    #[serde(default)]
    pub meta_written: Option<Fingerprint>,
}

/// What Lodestash wrote at a path (DATA-MODEL §9, M44; ADR-0046): its length and the BLAKE3 of its
/// bytes, hex — the catalog's content hash (§5). Undo removes, and an overwrite replaces, only a
/// file that still has both; anything else is a file the person changed, and is kept.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Fingerprint {
    pub size: u64,
    pub blake3: String,
}

impl Fingerprint {
    /// The fingerprint two nullable columns hold: both, or none.
    fn from_columns(size: Option<i64>, blake3: Option<String>) -> Option<Self> {
        match (size, blake3) {
            (Some(size), Some(blake3)) if size >= 0 => Some(Self {
                size: size as u64,
                blake3,
            }),
            _ => None,
        }
    }
}

/// One file an import or export run recorded, as undo reads it back: where (`place` is
/// `(project_path, dest_path)` for an import, `(dest_path, file_name)` for an export) and what was
/// written there (`None`: recorded before M44).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedFile {
    pub place: (String, String),
    pub written: Option<Fingerprint>,
}

/// What [`Catalog::record_imports`] did with one spec — the `UNIQUE(asset_id, project_id)`
/// dup-guard (DATA-MODEL §9) makes a re-import of the same asset into the same project
/// `AlreadyImported` instead of a second row.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportOutcome {
    Recorded { asset_id: i64, import_id: i64 },
    AlreadyImported { asset_id: i64 },
}

/// A pack holding extracted bytes in the workspace (M23) — the Settings storage list and the
/// input to the reclaim sweep.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct WorkspacePack {
    pub id: i64,
    pub name: String,
    /// The `.unitypackage` these bytes came out of. When it no longer resolves on disk, the
    /// extracted copy is the only one left and the sweep must never take it.
    pub package_path: String,
    pub keep_cached: bool,
    /// Workspace files this pack still resolves through.
    pub files: usize,
}

/// One pack in an import request whose render pipeline disagrees with the target project's
/// (ENGINE-API §5.4). Grouped per pack: the assets share one cause and one sentence.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PipelineAdvisory {
    pub package_id: i64,
    pub package: String,
    /// `built_in` | `urp` | `hdrp` — never `mixed`, which is not a mismatch.
    pub package_pipeline: String,
    pub project_pipeline: String,
    pub asset_ids: Vec<i64>,
}

/// One payload's location inside a `.unitypackage` (DATA-MODEL §13 M6; INGESTION §2
/// surgical extraction).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageEntryRecord {
    pub guid: String,
    pub pathname: Option<String>,
    pub tar_offset: Option<i64>,
    pub size_bytes: Option<i64>,
    /// The import colour space its `asset.meta` in the archive states for a picture — `srgb` |
    /// `linear`; `None` unknown, or not a picture (M40, DATA-MODEL §14).
    pub color_space: Option<String>,
    /// What its payload's header says of its size on screen (M43).
    pub measure: EntryMeasure,
}

/// What a pack entry's own payload says, read with the manifest (M43, DATA-MODEL §7): a picture's
/// width and height, a sound's length. `None` where the format does not say it up front, or it is
/// neither.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EntryMeasure {
    pub width_px: Option<i64>,
    pub height_px: Option<i64>,
    pub duration_ms: Option<i64>,
}

/// One entry as a re-read of its pack's archive says it (the idle lane's catch-up,
/// [`Catalog::set_entry_meta`]): where its payload is, its colour space and its measure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntryMetaRead {
    pub guid: String,
    pub tar_offset: Option<i64>,
    pub color_space: Option<String>,
    pub measure: EntryMeasure,
}

/// One recorded entry of a pack, with the catalog's live asset for it — the in-screen pack
/// browser's row (UI-SPEC §0.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageEntryRow {
    pub guid: String,
    pub pathname: Option<String>,
    pub size_bytes: Option<i64>,
    /// The live asset minted for it, or carrying its GUID; `None` for an entry Lodestash does
    /// not classify (a `.cs`, a `package.json`).
    pub asset_id: Option<i64>,
    /// That asset has a file in the workspace.
    pub extracted: bool,
    /// That asset's `media_type.code`; `None` with no asset.
    pub media_type: Option<String>,
    /// Its pixel size and length: its asset's, once appraisal measured them, else what its
    /// payload's header said (M43).
    pub width_px: Option<i64>,
    pub height_px: Option<i64>,
    pub duration_ms: Option<i64>,
    /// Its import colour space: its own `asset.meta`'s, else its asset's (M40).
    pub color_space: Option<String>,
}

/// `package_entry` rows of pack `?1` at or under folder `?2` (`?3` is its `LIKE` prefix): the
/// filter [`entry_folder_filter`] binds.
const ENTRY_FOLDER_WHERE: &str = "pe.package_id = ?1
      AND (?2 IS NULL OR pe.pathname = ?2 OR pe.pathname LIKE ?3 ESCAPE '\\')";

/// A folder filter as [`ENTRY_FOLDER_WHERE`] binds it: the folder (trimmed, no trailing `/`;
/// `None` for all) and its escaped `LIKE` prefix.
fn entry_folder_filter(folder: Option<&str>) -> (Option<String>, Option<String>) {
    let folder = folder
        .map(|f| f.trim().trim_end_matches('/').to_string())
        .filter(|f| !f.is_empty());
    let under = folder.as_ref().map(|f| {
        format!(
            "{}/%",
            f.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        )
    });
    (folder, under)
}

impl Catalog {
    /// A pack's recorded entries at or under `folder` (an `Assets/…` pathname prefix; `None`:
    /// all), in pathname order — `offset` skipped, then at most `limit` — with the count before
    /// either cut them. Each with its live asset, that asset's media type, and whether its bytes
    /// are in the workspace (`package_entries`, UI-SPEC §0.2).
    pub fn package_entry_rows(
        &self,
        package_id: i64,
        folder: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<PackageEntryRow>, usize)> {
        let (folder, under) = entry_folder_filter(folder);
        let total: i64 = self
            .conn
            .query_row(
                &format!("SELECT COUNT(*) FROM package_entry pe WHERE {ENTRY_FOLDER_WHERE}"),
                params![package_id, folder, under],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("pkg entry count: {e}")))?;
        let mut stmt = self
            .conn
            .prepare(&format!(
                "WITH e AS (
                    SELECT pe.guid, pe.pathname, pe.size_bytes, pe.color_space,
                           pe.width_px, pe.height_px, pe.duration_ms,
                           COALESCE(
                             (SELECT af.asset_id FROM asset_file af
                                JOIN asset a ON a.id = af.asset_id
                               WHERE af.package_entry_id = pe.id AND a.deleted_at IS NULL
                               LIMIT 1),
                             (SELECT a.id FROM asset a
                               WHERE a.package_id = pe.package_id AND a.unity_guid = pe.guid
                                 AND a.deleted_at IS NULL
                               LIMIT 1)) AS asset_id
                      FROM package_entry pe
                     WHERE {ENTRY_FOLDER_WHERE}
                     ORDER BY pe.pathname, pe.guid
                     LIMIT ?4 OFFSET ?5)
                 SELECT e.guid, e.pathname, e.size_bytes, e.asset_id,
                        EXISTS(SELECT 1 FROM asset_file af
                                WHERE af.asset_id = e.asset_id AND af.workspace_rel IS NOT NULL),
                        mt.code, COALESCE(a.width_px, e.width_px),
                        COALESCE(a.height_px, e.height_px),
                        COALESCE(a.duration_ms, e.duration_ms),
                        COALESCE(e.color_space, a.color_space)
                   FROM e
                   LEFT JOIN asset a       ON a.id = e.asset_id
                   LEFT JOIN media_type mt ON mt.id = a.media_type_id
                  ORDER BY e.pathname, e.guid"
            ))
            .map_err(|e| CoreError::Catalog(format!("pkg entry rows prep: {e}")))?;
        let rows = stmt
            .query_map(
                params![
                    package_id,
                    folder,
                    under,
                    limit.min(i64::MAX as usize) as i64,
                    offset.min(i64::MAX as usize) as i64
                ],
                |r| {
                    Ok(PackageEntryRow {
                        guid: r.get(0)?,
                        pathname: r.get(1)?,
                        size_bytes: r.get(2)?,
                        asset_id: r.get(3)?,
                        extracted: r.get(4)?,
                        media_type: r.get(5)?,
                        width_px: r.get(6)?,
                        height_px: r.get(7)?,
                        duration_ms: r.get(8)?,
                        color_space: r.get(9)?,
                    })
                },
            )
            .map_err(|e| CoreError::Catalog(format!("pkg entry rows query: {e}")))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("pkg entry rows row: {e}")))?;
        Ok((rows, total.max(0) as usize))
    }

    /// The pathnames of a pack's recorded entries at or under `folder` (as
    /// [`Self::package_entry_rows`] filters), unordered — what the entries' folder tree is built
    /// from. Entries the manifest did not name are left out.
    pub fn package_entry_pathnames(
        &self,
        package_id: i64,
        folder: Option<&str>,
    ) -> Result<Vec<String>> {
        let (folder, under) = entry_folder_filter(folder);
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT pe.pathname FROM package_entry pe
                  WHERE {ENTRY_FOLDER_WHERE} AND pe.pathname IS NOT NULL"
            ))
            .map_err(|e| CoreError::Catalog(format!("pkg entry paths prep: {e}")))?;
        let rows = stmt
            .query_map(params![package_id, folder, under], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("pkg entry paths query: {e}")))?
            .collect::<std::result::Result<Vec<String>, _>>()
            .map_err(|e| CoreError::Catalog(format!("pkg entry paths row: {e}")))?;
        Ok(rows)
    }

    /// Package-extracted assets of a source (the rows `entries_for_source` skips), with
    /// enough location info to rebuild grid entries from the workspace.
    pub fn extracted_entries_for_source(&self, source_id: i64) -> Result<Vec<HydratedExtracted>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT af.rel_path, a.id, mt.code, af.size_bytes, af.mtime,
                        a.status, a.deleted_at IS NOT NULL, a.rating,
                        p.name, af.workspace_rel, p.pinned,
                        a.tri_count, a.width_px, a.height_px, a.duration_ms, a.content_hash
                 FROM asset a
                 JOIN asset_file af ON af.id = a.primary_file_id
                 JOIN media_type mt ON mt.id = a.media_type_id
                 JOIN package p     ON p.id = a.package_id
                 WHERE a.source_id = ?1 AND af.missing = 0
                   AND a.package_id IS NOT NULL AND af.workspace_rel IS NOT NULL",
            )
            .map_err(|e| CoreError::Catalog(format!("extracted prep: {e}")))?;
        let rows = stmt
            .query_map(params![source_id], |r| {
                Ok(HydratedExtracted {
                    package_name: r.get(8)?,
                    workspace_rel: r.get(9)?,
                    pinned: r.get(10)?,
                    asset: HydratedAsset {
                        rel_path: r.get(0)?,
                        asset_id: r.get(1)?,
                        media_type: r.get(2)?,
                        size_bytes: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                        mtime: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                        status: r.get(5)?,
                        trashed: r.get(6)?,
                        rating: r.get(7)?,
                        metrics: AssetMetrics::from_row(r, 11)?,
                        content_hash: r.get(15)?,
                    },
                })
            })
            .map_err(|e| CoreError::Catalog(format!("extracted query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("extracted row: {e}")))
    }

    /// In-pack assets for a source's grid (DATA-MODEL §7 / M14): assets minted from a pack's
    /// manifest whose bytes are still **inside** the `.unitypackage` — `workspace_rel IS NULL` and
    /// a `package_entry_id` present. Carries the pack name + pin (for the sidebar library) and the
    /// locator (`pack_path`/`tar_offset`/`size`) the grid needs to pull a thumbnail or preview on
    /// demand. Complement of [`Self::extracted_entries_for_source`]; the caller gates on `pinned`.
    pub fn in_pack_entries_for_source(&self, source_id: i64) -> Result<Vec<HydratedInPack>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT af.rel_path, a.id, mt.code, af.size_bytes, af.mtime,
                        a.status, a.deleted_at IS NOT NULL, a.rating,
                        p.name, p.pinned, p.package_path, pe.tar_offset, pe.size_bytes,
                        a.tri_count, a.width_px, a.height_px, a.duration_ms, a.content_hash
                 FROM asset a
                 JOIN asset_file af   ON af.id = a.primary_file_id
                 JOIN media_type mt   ON mt.id = a.media_type_id
                 JOIN package p       ON p.id = a.package_id
                 JOIN package_entry pe ON pe.id = af.package_entry_id
                 WHERE a.source_id = ?1 AND af.missing = 0
                   AND af.workspace_rel IS NULL AND af.package_entry_id IS NOT NULL",
            )
            .map_err(|e| CoreError::Catalog(format!("in-pack hydrate prep: {e}")))?;
        let rows = stmt
            .query_map(params![source_id], |r| {
                Ok(HydratedInPack {
                    package_name: r.get(8)?,
                    pinned: r.get(9)?,
                    pack_path: r.get(10)?,
                    tar_offset: r.get::<_, Option<i64>>(11)?.unwrap_or(0),
                    size: r.get::<_, Option<i64>>(12)?.unwrap_or(0),
                    asset: HydratedAsset {
                        rel_path: r.get(0)?,
                        asset_id: r.get(1)?,
                        media_type: r.get(2)?,
                        size_bytes: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                        mtime: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                        status: r.get(5)?,
                        trashed: r.get(6)?,
                        rating: r.get(7)?,
                        metrics: AssetMetrics::from_row(r, 13)?,
                        content_hash: r.get(17)?,
                    },
                })
            })
            .map_err(|e| CoreError::Catalog(format!("in-pack hydrate query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("in-pack hydrate row: {e}")))
    }

    /// Upsert the payload locations of a package's manifest (browse pass) so selected
    /// assets can later be pulled with one skip-scan (surgical extraction).
    pub fn record_package_entries(
        &mut self,
        package_id: i64,
        entries: &[PackageEntryRecord],
    ) -> Result<()> {
        // Commit in chunks so a huge pack (tens of thousands of entries) never holds the single
        // write lock long enough to starve a concurrent scan-persist ("database is locked").
        for batch in entries.chunks(PKG_WRITE_CHUNK) {
            let tx = self
                .conn
                .transaction()
                .map_err(|e| CoreError::Catalog(format!("pkg entries begin: {e}")))?;
            for e in batch {
                tx.execute(
                    "INSERT INTO package_entry (package_id, guid, pathname, tar_offset, size_bytes,
                                                color_space, width_px, height_px, duration_ms)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                     ON CONFLICT(package_id, guid) DO UPDATE SET
                        pathname = excluded.pathname,
                        tar_offset = excluded.tar_offset,
                        size_bytes = excluded.size_bytes,
                        color_space = excluded.color_space,
                        width_px = excluded.width_px,
                        height_px = excluded.height_px,
                        duration_ms = excluded.duration_ms",
                    params![
                        package_id,
                        e.guid,
                        e.pathname,
                        e.tar_offset,
                        e.size_bytes,
                        e.color_space,
                        e.measure.width_px,
                        e.measure.height_px,
                        e.measure.duration_ms
                    ],
                )
                .map_err(|e2| CoreError::Catalog(format!("pkg entry upsert: {e2}")))?;
            }
            tx.commit()
                .map_err(|e| CoreError::Catalog(format!("pkg entries commit: {e}")))?;
        }
        // These entries are this build's reading of the archive: nothing to catch up.
        self.stamp_entry_meta(package_id)
    }

    /// Record that `package_id`'s entries carry this build's reading of their `asset.meta`s
    /// ([`ENTRY_META_VERSION`]) — the idle lane's catch-up skips it from now on.
    pub fn stamp_entry_meta(&self, package_id: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE package SET entry_meta_version = ?2 WHERE id = ?1",
                params![package_id, ENTRY_META_VERSION],
            )
            .map_err(|e| CoreError::Catalog(format!("stamp entry meta: {e}")))?;
        Ok(())
    }

    /// Packs whose entries were recorded before this build read their `asset.meta`s
    /// (`entry_meta_version` behind [`ENTRY_META_VERSION`]) and that have entries — the idle
    /// lane's catch-up queue (M40), oldest first: `(id, archive path)`, at most `limit`.
    pub fn packages_behind_entry_meta(&self, limit: usize) -> Result<Vec<(i64, String)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT p.id, p.package_path FROM package p
                  WHERE p.entry_meta_version < ?1
                    AND EXISTS (SELECT 1 FROM package_entry pe WHERE pe.package_id = p.id)
                  ORDER BY p.id LIMIT ?2",
            )
            .map_err(|e| CoreError::Catalog(format!("entry meta queue prep: {e}")))?;
        let rows = stmt
            .query_map(
                params![ENTRY_META_VERSION, limit.min(i64::MAX as usize) as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| CoreError::Catalog(format!("entry meta queue: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("entry meta queue row: {e}")))
    }

    /// Store what a re-read of a pack's archive said of each entry — its colour space and its
    /// measure — then stamp the pack ([`Self::stamp_entry_meta`]). Each entry lands only on the
    /// one recorded at that same offset: an archive replaced between the read and this write does
    /// not paint its values onto locators it no longer matches — those wait for the next Sync.
    /// Returns how many entries were written.
    pub fn set_entry_meta(&mut self, package_id: i64, read: &[EntryMetaRead]) -> Result<usize> {
        let mut changed = 0;
        for batch in read.chunks(PKG_WRITE_CHUNK) {
            let tx = self
                .conn
                .transaction()
                .map_err(|e| CoreError::Catalog(format!("entry colour begin: {e}")))?;
            for e in batch {
                changed += tx
                    .execute(
                        "UPDATE package_entry
                            SET color_space = ?4, width_px = ?5, height_px = ?6, duration_ms = ?7
                          WHERE package_id = ?1 AND guid = ?2 AND tar_offset IS ?3",
                        params![
                            package_id,
                            e.guid,
                            e.tar_offset,
                            e.color_space,
                            e.measure.width_px,
                            e.measure.height_px,
                            e.measure.duration_ms
                        ],
                    )
                    .map_err(|e| CoreError::Catalog(format!("entry colour: {e}")))?;
            }
            tx.commit()
                .map_err(|e| CoreError::Catalog(format!("entry colour commit: {e}")))?;
        }
        self.stamp_entry_meta(package_id)?;
        Ok(changed)
    }

    /// Forget where these entries' bytes were (`tar_offset`, `size_bytes` → `NULL`): a Sync found
    /// the archive no longer holds them. The entries, their assets and extracted bytes stay (a
    /// Sync removes nothing); what goes is a locator that now points into some other entry's
    /// bytes, so nothing can be extracted or previewed through it. Returns how many changed.
    pub fn clear_entry_locators(&mut self, package_id: i64, guids: &[String]) -> Result<usize> {
        let mut changed = 0;
        for batch in guids.chunks(PKG_WRITE_CHUNK) {
            let tx = self
                .conn
                .transaction()
                .map_err(|e| CoreError::Catalog(format!("clear locators begin: {e}")))?;
            for guid in batch {
                changed += tx
                    .execute(
                        "UPDATE package_entry SET tar_offset = NULL, size_bytes = NULL
                          WHERE package_id = ?1 AND guid = ?2
                            AND (tar_offset IS NOT NULL OR size_bytes IS NOT NULL)",
                        params![package_id, guid],
                    )
                    .map_err(|e| CoreError::Catalog(format!("clear locator: {e}")))?;
            }
            tx.commit()
                .map_err(|e| CoreError::Catalog(format!("clear locators commit: {e}")))?;
        }
        Ok(changed)
    }

    /// The manifest locators recorded for a package, in-archive path order — what the
    /// Unity Assets browse view lists so a pack indexed in an earlier session can still be
    /// surgically re-extracted without re-reading its manifest (FEATURES.md §5.4).
    pub fn list_package_entries(&self, package_id: i64) -> Result<Vec<PackageEntryRecord>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT guid, pathname, tar_offset, size_bytes, color_space, width_px, height_px,
                        duration_ms
                 FROM package_entry WHERE package_id = ?1 ORDER BY pathname, guid",
            )
            .map_err(|e| CoreError::Catalog(format!("pkg entry prep: {e}")))?;
        let rows = stmt
            .query_map(params![package_id], |r| {
                Ok(PackageEntryRecord {
                    guid: r.get(0)?,
                    pathname: r.get(1)?,
                    tar_offset: r.get(2)?,
                    size_bytes: r.get(3)?,
                    color_space: r.get(4)?,
                    measure: EntryMeasure {
                        width_px: r.get(5)?,
                        height_px: r.get(6)?,
                        duration_ms: r.get(7)?,
                    },
                })
            })
            .map_err(|e| CoreError::Catalog(format!("pkg entry query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("pkg entry row: {e}")))
    }

    /// One recorded entry of a pack by its GUID — its locator; `None` when the pack records no
    /// such entry.
    pub fn package_entry_locator(
        &self,
        package_id: i64,
        guid: &str,
    ) -> Result<Option<PackageEntryRecord>> {
        self.conn
            .query_row(
                "SELECT guid, pathname, tar_offset, size_bytes, color_space, width_px, height_px,
                        duration_ms
                   FROM package_entry WHERE package_id = ?1 AND guid = ?2",
                params![package_id, guid],
                |r| {
                    Ok(PackageEntryRecord {
                        guid: r.get(0)?,
                        pathname: r.get(1)?,
                        tar_offset: r.get(2)?,
                        size_bytes: r.get(3)?,
                        color_space: r.get(4)?,
                        measure: EntryMeasure {
                            width_px: r.get(5)?,
                            height_px: r.get(6)?,
                            duration_ms: r.get(7)?,
                        },
                    })
                },
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("pkg entry locator: {e}")))
    }

    /// Pin/unpin a package as a sidebar library (M7; FEATURES.md §5.5 Add to Library).
    pub fn set_package_pinned(&self, package_id: i64, pinned: bool) -> Result<()> {
        self.conn
            .execute(
                "UPDATE package SET pinned = ?2 WHERE id = ?1",
                params![package_id, pinned as i64],
            )
            .map_err(|e| CoreError::Catalog(format!("package pin: {e}")))?;
        Ok(())
    }

    /// Every `package` row, publisher-then-name ordered — the Unity Assets screen's
    /// listing (DATA-MODEL §7).
    pub fn list_packages(&self) -> Result<Vec<PackageListing>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, publisher, category, package_path,
                        asset_count, unpacked_at, pinned, version, license,
                        license_url, attribution, pipeline, keep_cached
                 FROM package ORDER BY publisher, name",
            )
            .map_err(|e| CoreError::Catalog(format!("pkg list prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(PackageListing {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    publisher: r.get(2)?,
                    category: r.get(3)?,
                    package_path: r.get(4)?,
                    asset_count: r.get(5)?,
                    unpacked_at: r.get(6)?,
                    pinned: r.get(7)?,
                    version: r.get(8)?,
                    license: r.get(9)?,
                    license_url: r.get(10)?,
                    attribution: r.get(11)?,
                    pipeline: r.get(12)?,
                    keep_cached: r.get::<_, i64>(13)? == 1,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("pkg list query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("pkg list row: {e}")))
    }

    /// Upsert an asset's embedding (M8; DATA-MODEL §3). Stores `vector` as little-endian
    /// f32 BLOB and clears `asset.embedding_dirty` in one transaction (index-sync rule).
    /// `media_type_id`/`source_id` are denormalised for KNN pre-filtering.
    /// Assets whose embedding is stale (`embedding_dirty=1`), with the display text to
    /// embed (name + description) and the pre-filter columns — the embed worker's queue.
    pub fn assets_needing_embedding(&self, limit: usize) -> Result<Vec<EmbedJob>> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT id, name, description, media_type_id, source_id
                 FROM asset
                 WHERE embedding_dirty = 1 AND deleted_at IS NULL
                 {order} LIMIT ?1",
                order = self.appraise_focus.order_by("id")
            ))
            .map_err(|e| CoreError::Catalog(format!("embed queue prep: {e}")))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                let name: String = r.get(1)?;
                let desc: Option<String> = r.get(2)?;
                let text = match desc {
                    Some(d) if !d.trim().is_empty() => format!("{name} {d}"),
                    _ => name,
                };
                Ok(EmbedJob {
                    asset_id: r.get(0)?,
                    text,
                    media_type_id: r.get(3)?,
                    source_id: r.get(4)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("embed queue query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("embed queue row: {e}")))
    }

    /// Dirty assets the vision tower can encode — 2D (`image`/`texture`/`sprite`), 3D
    /// (`model_3d`, multiview-rendered by the caller) and `material` (rendered as a shader ball,
    /// its albedo resolved by the caller from the dependency graph). Returns on-disk sources
    /// (`disk_path = root_path/rel_path`) *and* package-extracted files (`workspace_rel` set —
    /// the caller joins it onto the workspace dir). `missing` rows excluded.
    pub fn visual_assets_needing_embedding(&self, limit: usize) -> Result<Vec<VisualEmbedJob>> {
        self.visual_assets_needing_embedding_within(limit, &AppraiseScope::All)
    }

    /// The visual embed queue within `scope`.
    pub fn visual_assets_needing_embedding_within(
        &self,
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        self.stage_queue(StageKey::VisualEmbed, &[], limit, scope)
    }

    /// Dirty **audio** assets for the CLAP drain. Same shape and path rules as
    /// [`Self::visual_assets_needing_embedding`]; separate because audio is encoded by a
    /// different model into a different vector space.
    /// Audio assets awaiting **tags** (`tags_dirty`), for the CLAP zero-shot tagger (AI-PIPELINE §6,
    /// §110). Its own queue rather than a filter over `assets_needing_tags`, so the audio pass loops
    /// to completion instead of spinning on a batch of non-audio rows it can't clear.
    pub fn audio_assets_needing_tags(&self, limit: usize) -> Result<Vec<VisualEmbedJob>> {
        self.audio_assets_needing_tags_within(limit, &AppraiseScope::All)
    }

    /// The audio tag queue, optionally **restricted to an explicit set** — the sibling of
    /// [`Self::assets_needing_tags_within`], and it needs the same treatment for the same reason.
    ///
    /// `identify_asset(ids)` runs one appraise pass, and that pass drains audio too. Unscoped, a
    /// kick on 64 *images* pulled 48 unrelated audio clips through CLAP inference: measured
    /// 2026-09-03, the visual half of that pass took **328 ms** and the whole slice then ran
    /// **20 minutes**. Fixing the visual queue alone (c380ad2) left this one, which is the lesson —
    /// the scoping bug lived in two queues and only one was in front of me.
    pub fn audio_assets_needing_tags_within(
        &self,
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        self.stage_queue(StageKey::AudioTags, &[], limit, scope)
    }

    pub fn audio_assets_needing_embedding(&self, limit: usize) -> Result<Vec<VisualEmbedJob>> {
        self.audio_assets_needing_embedding_within(limit, &AppraiseScope::All)
    }

    /// The audio embed queue within `scope`.
    pub fn audio_assets_needing_embedding_within(
        &self,
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        self.stage_queue(StageKey::AudioEmbed, &[], limit, scope)
    }

    /// Assets whose technical facets need (re)extracting — any media type, since the extractor
    /// dispatches per type. Same path rules and job shape as the embedding queues (on-disk
    /// `disk_path`, or `workspace_rel` for package-extracted payloads); `missing` rows excluded.
    pub fn assets_needing_metrics(&self, limit: usize) -> Result<Vec<VisualEmbedJob>> {
        self.assets_needing_metrics_within(limit, &AppraiseScope::All)
    }

    /// The metrics queue within `scope`.
    pub fn assets_needing_metrics_within(
        &self,
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        self.stage_queue(StageKey::Metrics, &[], limit, scope)
    }

    /// Assets whose `.meta` GUID and outbound references still need harvesting (§10). Same path
    /// rules as the other queues; `missing` rows excluded. The scanner needs the on-disk path
    /// because the `.meta` lives *beside* the asset, not inside the catalog.
    pub fn assets_needing_dep_scan(&self, limit: usize) -> Result<Vec<VisualEmbedJob>> {
        self.assets_needing_dep_scan_within(limit, &AppraiseScope::All)
    }

    /// The dependency-scan queue within `scope`.
    pub fn assets_needing_dep_scan_within(
        &self,
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        self.stage_queue(StageKey::Dependencies, &[], limit, scope)
    }

    /// Record one asset's harvested `.meta` GUID plus the GUIDs it declares, and clear
    /// `deps_dirty` (§10). Edges land with `declared_path` = the referenced GUID and resolve
    /// against `asset.unity_guid`; a reference whose target isn't catalogued **yet** is kept
    /// with `to_asset_id NULL` / `state='missing'` and picked up later by
    /// [`Self::resolve_pending_relationships`] — a package extracted after its consumer is the
    /// normal case, not an error.
    ///
    /// The flag clears even when nothing was found (no `.meta`, no refs), so an asset without
    /// Unity bookkeeping isn't rescanned on every drain.
    pub fn record_dependencies(
        &mut self,
        asset_id: i64,
        guid: Option<&str>,
        kind: &str,
        ref_guids: &[String],
    ) -> Result<()> {
        let refs: Vec<(Option<String>, String)> =
            ref_guids.iter().map(|g| (None, g.clone())).collect();
        self.record_dependencies_with_roles(asset_id, guid, kind, &refs)
    }

    /// [`Self::record_dependencies`] for references that fill a named role — a material's texture
    /// bindings, each with its property (`_MainTex`, `_BumpMap`…; v1 plan S07, M29). A texture bound
    /// to several properties is still one edge, and it keeps the role a preview can paint with: refs
    /// are written albedo-first and each GUID once.
    pub fn record_dependencies_with_roles(
        &mut self,
        asset_id: i64,
        guid: Option<&str>,
        kind: &str,
        refs: &[(Option<String>, String)],
    ) -> Result<()> {
        let mut ordered: Vec<&(Option<String>, String)> = refs.iter().collect();
        ordered.sort_by_key(|(role, _)| albedo_rank(role.as_deref(), "").unwrap_or(u8::MAX));
        let mut seen = HashSet::new();
        ordered.retain(|(_, g)| seen.insert(g.as_str()));
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("deps begin: {e}")))?;
        if let Some(guid) = guid {
            tx.execute(
                "UPDATE asset SET unity_guid = ?2 WHERE id = ?1",
                params![asset_id, guid],
            )
            .map_err(|e| CoreError::Catalog(format!("deps guid: {e}")))?;
        }
        // Refs are re-derived from the file, so the old harvest is replaced wholesale. This is
        // also what keeps a rescan from duplicating `missing` edges: SQLite treats NULL
        // `to_asset_id`s as distinct, so UNIQUE can't dedupe them.
        // …except the ones the user muted (UI-SPEC §13.6 ⊘). Re-deriving from the file would
        // otherwise resurrect every ignored link the moment the asset's bytes changed, which is
        // the one thing "ignore" has to survive.
        tx.execute(
            "DELETE FROM asset_relationship
              WHERE from_asset_id = ?1 AND source = 'unity_meta' AND state <> 'ignored'",
            params![asset_id],
        )
        .map_err(|e| CoreError::Catalog(format!("deps clear edges: {e}")))?;
        for (role, reference) in ordered {
            // The `WHERE NOT EXISTS` is what keeps an ignored edge ignored: its `to_asset_id`
            // is NULL, and SQLite treats NULLs as distinct, so `ON CONFLICT` cannot dedupe it.
            tx.execute(
                "INSERT INTO asset_relationship
                    (from_asset_id, to_asset_id, kind, source, declared_path, state, role)
                 SELECT ?1,
                    (SELECT id FROM asset WHERE unity_guid = ?2 AND deleted_at IS NULL),
                    ?3, 'unity_meta', ?2,
                    CASE WHEN EXISTS (SELECT 1 FROM asset
                                       WHERE unity_guid = ?2 AND deleted_at IS NULL)
                         THEN 'resolved' ELSE 'missing' END,
                    ?4
                  WHERE NOT EXISTS (SELECT 1 FROM asset_relationship
                                     WHERE from_asset_id = ?1 AND declared_path = ?2
                                       AND state = 'ignored')
                 ON CONFLICT(from_asset_id, to_asset_id, kind) DO NOTHING",
                params![asset_id, reference, kind, role],
            )
            .map_err(|e| CoreError::Catalog(format!("deps edge: {e}")))?;
        }
        tx.execute(
            "UPDATE asset SET deps_dirty = 0 WHERE id = ?1",
            params![asset_id],
        )
        .map_err(|e| CoreError::Catalog(format!("deps clear: {e}")))?;
        tx.execute(
            "DELETE FROM asset_stage_failure WHERE asset_id = ?1 AND stage = 'dependencies'",
            params![asset_id],
        )
        .map_err(|e| CoreError::Catalog(format!("deps clear failure: {e}")))?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("deps commit: {e}")))
    }

    /// Models (`model_3d`) that carry **no** dependency edge at all — raw exports with no `.meta`,
    /// so no GUID and no meta/prefab edge — as `(asset_id, source_id, rel_path)`. These are the only
    /// candidates for the §10 step-2 naming heuristic: a model that already reaches a material/texture
    /// through a real edge is left alone. Pairs with [`Self::inference_textures`] +
    /// [`Self::insert_inferred_texture_edges`]; the name matching itself lives in the ingest layer.
    pub fn edgeless_models(&self) -> Result<Vec<(i64, i64, String)>> {
        self.asset_locations(
            &["model_3d"],
            "AND NOT EXISTS (SELECT 1 FROM asset_relationship r WHERE r.from_asset_id = a.id)",
        )
    }

    /// Catalogued textures/images/sprites as `(asset_id, source_id, rel_path)` — the pool the naming
    /// heuristic pairs an edge-less model against (same source + folder).
    pub fn inference_textures(&self) -> Result<Vec<(i64, i64, String)>> {
        self.asset_locations(&["texture", "image", "sprite"], "")
    }

    /// Shared `(id, source_id, rel_path)` query for the naming heuristic; `codes` filters media type,
    /// `extra` appends an optional predicate. Live rows with a present primary file only.
    fn asset_locations(&self, codes: &[&str], extra: &str) -> Result<Vec<(i64, i64, String)>> {
        let placeholders = vec!["?"; codes.len()].join(",");
        let sql = format!(
            "SELECT a.id, a.source_id, af.rel_path
               FROM asset a
               JOIN asset_file af ON af.id = a.primary_file_id AND af.missing = 0
               JOIN media_type mt ON mt.id = a.media_type_id
              WHERE mt.code IN ({placeholders}) AND a.deleted_at IS NULL {extra}"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("infer locations prep: {e}")))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(codes), |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(|e| CoreError::Catalog(format!("infer locations query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("infer locations rows: {e}")))
    }

    /// Insert `uses_texture` edges the naming heuristic resolved (DATA-MODEL §10 step 2):
    /// `(from_model_id, to_texture_id, texture_rel_path)`, each `source='inferred'`, `confidence
    /// 0.7`, `state='resolved'`. Idempotent — `ON CONFLICT(from,to,kind) DO NOTHING` — so a re-run
    /// adds nothing, and because inserting an edge makes the model non-edge-less it drops out of
    /// [`Self::edgeless_models`] next pass. Returns the count actually inserted.
    pub fn insert_inferred_texture_edges(&mut self, edges: &[(i64, i64, &str)]) -> Result<usize> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("infer edges begin: {e}")))?;
        let mut inserted = 0usize;
        for (from_id, to_id, declared) in edges {
            inserted += tx
                .execute(
                    "INSERT INTO asset_relationship
                        (from_asset_id, to_asset_id, kind, source, confidence, declared_path, state)
                     VALUES (?1, ?2, 'uses_texture', 'inferred', 0.7, ?3, 'resolved')
                     ON CONFLICT(from_asset_id, to_asset_id, kind) DO NOTHING",
                    params![from_id, to_id, declared],
                )
                .map_err(|e| CoreError::Catalog(format!("infer edge insert: {e}")))?;
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("infer edges commit: {e}")))?;
        Ok(inserted)
    }

    /// **Legacy primitive** — production tag writes go through [`Self::apply_tag_batch`], which is
    /// atomic with its history and validates its input. This one survives for fixtures.
    ///
    /// Write one asset's tags for a given `source` (`'ai'|'manual'|'imported'`), replacing
    /// whatever that source wrote before, and clear `tags_dirty` (IDENTIFICATION-AND-SEARCH §2).
    ///
    /// Replacing per *source* rather than wholesale is what keeps a re-run of the tagger from
    /// wiping the user's own tags — the two live side by side on the same asset, which is also why
    /// `asset_tag`'s primary key carries `source`.
    ///
    /// Values are normalized (see [`normalize_tag`]) and confidence is clamped to `[0,1]`; the
    /// caller is responsible for facet validation (unknown namespaces, per-facet caps) since that
    /// is model-shaped policy, not storage. The flag clears even when `tags` is empty — a model
    /// that found nothing must not be re-run forever.
    pub fn set_tags(
        &mut self,
        asset_id: i64,
        source: &str,
        model_id: Option<&str>,
        tags: &[TagAssignment],
    ) -> Result<usize> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("tags begin: {e}")))?;
        tx.execute(
            "UPDATE asset SET tags_dirty = 0 WHERE id = ?1",
            params![asset_id],
        )
        .map_err(|e| CoreError::Catalog(format!("tags clear flag: {e}")))?;
        tx.execute(
            "DELETE FROM asset_tag WHERE asset_id = ?1 AND source = ?2",
            params![asset_id, source],
        )
        .map_err(|e| CoreError::Catalog(format!("tags clear: {e}")))?;

        let now = unix_now();
        let mut written = 0usize;
        for t in tags {
            let Some((norm, display)) = normalize_tag(&t.namespace, &t.value) else {
                continue; // an empty or punctuation-only value is not a tag
            };
            tx.execute(
                "INSERT INTO tag (name, norm_name, namespace) VALUES (?1, ?2, ?3)
                 ON CONFLICT(norm_name) DO NOTHING",
                params![display, norm, t.namespace],
            )
            .map_err(|e| CoreError::Catalog(format!("tag upsert: {e}")))?;
            let tag_id: i64 = tx
                .query_row(
                    "SELECT id FROM tag WHERE norm_name = ?1",
                    params![norm],
                    |r| r.get(0),
                )
                .map_err(|e| CoreError::Catalog(format!("tag lookup: {e}")))?;
            tx.execute(
                "INSERT INTO asset_tag (asset_id, tag_id, source, confidence, model_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(asset_id, tag_id, source) DO UPDATE SET
                    confidence = excluded.confidence, model_id = excluded.model_id",
                params![
                    asset_id,
                    tag_id,
                    source,
                    t.confidence.map(|c| c.clamp(0.0, 1.0)),
                    model_id,
                    now
                ],
            )
            .map_err(|e| CoreError::Catalog(format!("asset_tag insert: {e}")))?;
            written += 1;
        }
        refresh_fts(&tx, asset_id)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("tags commit: {e}")))?;
        Ok(written)
    }

    /// Reject a single facet value on an asset (P4 accept/reject, DATA-MODEL §8): delete every
    /// `asset_tag` row for this (asset, tag) pair regardless of source — the user is saying the term
    /// is wrong, not that one model guessed it. Re-indexes FTS from the canonical view so the
    /// rejected term stops matching. The `tag` vocabulary row is left in place (other assets use it).
    /// Returns the number of rows removed.
    pub fn remove_asset_tag(
        &mut self,
        asset_id: i64,
        namespace: &str,
        value: &str,
    ) -> Result<usize> {
        let Some((norm, _)) = normalize_tag(namespace, value) else {
            return Ok(0); // an empty or punctuation-only value never became a tag
        };
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("reject begin: {e}")))?;
        let n = tx
            .execute(
                "DELETE FROM asset_tag
                  WHERE asset_id = ?1
                    AND tag_id = (SELECT id FROM tag WHERE norm_name = ?2)",
                params![asset_id, norm],
            )
            .map_err(|e| CoreError::Catalog(format!("reject delete: {e}")))?;
        refresh_fts(&tx, asset_id)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("reject commit: {e}")))?;
        Ok(n)
    }

    /// Add one tag to an asset without touching its other tags (the bulk-bar / inspector
    /// quick-add path, D9/G4). Unlike [`Self::set_tags`] — which replaces the whole per-source
    /// set — this appends: adding "shiny" must never delete the asset's other manual tags.
    /// Already-present tags are a no-op (ON CONFLICT DO NOTHING, confidence untouched).
    /// Returns the number of rows actually inserted. Re-indexes FTS like every tag write.
    pub fn add_asset_tag(
        &mut self,
        asset_id: i64,
        source: &str,
        namespace: &str,
        value: &str,
    ) -> Result<usize> {
        let Some((norm, display)) = normalize_tag(namespace, value) else {
            return Ok(0); // an empty or punctuation-only value never became a tag
        };
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("tag add begin: {e}")))?;
        tx.execute(
            "INSERT INTO tag (name, norm_name, namespace) VALUES (?1, ?2, ?3)
             ON CONFLICT(norm_name) DO NOTHING",
            params![display, norm, namespace],
        )
        .map_err(|e| CoreError::Catalog(format!("tag upsert: {e}")))?;
        let tag_id: i64 = tx
            .query_row(
                "SELECT id FROM tag WHERE norm_name = ?1",
                params![norm],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("tag lookup: {e}")))?;
        let written = tx
            .execute(
                "INSERT INTO asset_tag (asset_id, tag_id, source, confidence, model_id, created_at)
                 VALUES (?1, ?2, ?3, NULL, NULL, ?4)
                 ON CONFLICT(asset_id, tag_id, source) DO NOTHING",
                params![asset_id, tag_id, source, unix_now()],
            )
            .map_err(|e| CoreError::Catalog(format!("asset_tag insert: {e}")))?;
        refresh_fts(&tx, asset_id)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("tag add commit: {e}")))?;
        Ok(written)
    }

    /// Mark an asset **confirmed** (human-reviewed tags → trusted, DATA-MODEL §8), or clear that
    /// back to the status the ingest work actually earns. `confirmed` is the one status a human
    /// sets; `promote_statuses` never touches it, so un-confirming recomputes the earned status
    /// inline with the same predicate the reconcile uses (embedding **and** a tag ⇒ `identified`;
    /// facets ⇒ `indexed`) — otherwise the row would sit stale until the next drain.
    pub fn set_confirmed(&self, asset_id: i64, confirmed: bool) -> Result<()> {
        let now = unix_now();
        let sql = if confirmed {
            "UPDATE asset SET status = 'confirmed', updated_at = ?2
               WHERE id = ?1 AND deleted_at IS NULL"
        } else {
            "UPDATE asset SET status = CASE
                 WHEN embedding_dirty = 0
                      AND EXISTS (SELECT 1 FROM asset_embedding e WHERE e.asset_id = asset.id)
                      AND EXISTS (SELECT 1 FROM asset_tag t WHERE t.asset_id = asset.id)
                      THEN 'identified'
                 WHEN metrics_dirty = 0 THEN 'indexed'
                 ELSE 'discovered' END,
                 updated_at = ?2
               WHERE id = ?1 AND deleted_at IS NULL"
        };
        self.conn
            .execute(sql, params![asset_id, now])
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("set_confirmed: {e}")))
    }

    /// One asset's tags, newest source-agnostic view: `(namespace, value, source, confidence)`.
    pub fn tags_for_asset(&self, asset_id: i64) -> Result<Vec<TagAssignment>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT COALESCE(t.namespace, 'free'), t.name, at.confidence
                   FROM asset_tag at JOIN tag t ON t.id = at.tag_id
                  WHERE at.asset_id = ?1
                  ORDER BY t.namespace, t.name",
            )
            .map_err(|e| CoreError::Catalog(format!("tags read prep: {e}")))?;
        let rows = stmt
            .query_map(params![asset_id], |r| {
                Ok(TagAssignment {
                    namespace: r.get(0)?,
                    value: r.get(1)?,
                    confidence: r.get(2)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("tags read query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("tags read row: {e}")))
    }

    // ── Mapping library (DATA-MODEL §4) ─────────────────────────────────────────────────────────
    //
    // Raw `asset_tag`s are observations; `asset_category` is the canonical interpretation, produced
    // by applying a taxonomy's rules. The two are separate so a re-map is non-destructive — it never
    // touches the tags. `apply_mapping` is the engine; the rest is minimal authoring + read.

    // ── Projects & imports (ENGINE-API §5, DATA-MODEL §9) ────────────────────────────────────

    /// Upsert the registered Unity project (ENGINE-API §5.1) and make it the single active editor.
    /// Keyed on `project_path`, so a re-registration refreshes the heartbeat / version / pipeline
    /// rather than minting a second row. Ensures the project's empty staging tray exists (§9). The
    /// partial UNIQUE index `idx_project_active` allows only one `is_active=1`, so every other row is
    /// cleared first. Returns the project id.
    ///
    /// One transaction: a failure part-way (after "deactivate all", say) must not leave the catalog
    /// with no active project, or with a project that has no tray (review B13).
    pub fn register_project(
        &self,
        project_path: &str,
        unity_version: Option<&str>,
        pipeline: Option<&str>,
    ) -> Result<i64> {
        self.register_project_with(project_path, unity_version, pipeline, None, None)
    }

    /// [`Self::register_project`] that also sets the project's colour and destination subfolder
    /// (M33) in the same transaction — the Connect wizard's one write (UI-SPEC §17). As in
    /// [`Self::set_project_prefs`], `None` leaves a field, `""` clears it, and a bad value is
    /// refused before anything is written.
    pub fn register_project_with(
        &self,
        project_path: &str,
        unity_version: Option<&str>,
        pipeline: Option<&str>,
        color: Option<&str>,
        dest_subfolder: Option<&str>,
    ) -> Result<i64> {
        library_ui::check_project_prefs(color, dest_subfolder)?;
        let name = project_path
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(project_path)
            .to_string();
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("project begin: {e}")))?;
        tx.execute("UPDATE project SET is_active = 0", [])
            .map_err(|e| CoreError::Catalog(format!("project deactivate: {e}")))?;
        tx.execute(
            "INSERT INTO project
                     (uuid, name, project_path, unity_version, pipeline, last_seen_at, is_active)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
                 ON CONFLICT(project_path) DO UPDATE SET
                     name = excluded.name,
                     unity_version = excluded.unity_version,
                     pipeline = excluded.pipeline,
                     last_seen_at = excluded.last_seen_at,
                     is_active = 1",
            params![
                uuid::Uuid::new_v4().to_string(),
                name,
                project_path,
                unity_version,
                pipeline,
                unix_now(),
            ],
        )
        .map_err(|e| CoreError::Catalog(format!("project upsert: {e}")))?;
        let id: i64 = tx
            .query_row(
                "SELECT id FROM project WHERE project_path = ?1",
                params![project_path],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("project id: {e}")))?;
        // One staging tray per project (§9), created empty on first registration; the partial
        // UNIQUE index enforces uniqueness, the guard keeps a re-register from erroring.
        //
        // **Unless the project-less tray (M20) is holding picks** — then that tray *becomes* this
        // project's, keeping what the user collected before they had anywhere to send it. This is
        // the same move M5's data step made for the legacy shared tray, for the same reason: a
        // shortlist built by hand is the expensive thing on screen, and connecting an editor is
        // the moment it finally has a destination. Dropping it there would punish the user for
        // doing the two steps in the order the app encourages.
        let adopted = tx
            .execute(
                "UPDATE collection SET project_id = ?1
                  WHERE is_staging = 1 AND project_id IS NULL
                    AND EXISTS (SELECT 1 FROM collection_asset ca WHERE ca.collection_id = collection.id)
                    AND NOT EXISTS (SELECT 1 FROM collection WHERE is_staging = 1 AND project_id = ?1)",
                params![id],
            )
            .map_err(|e| CoreError::Catalog(format!("adopt staging tray: {e}")))?;
        if adopted == 0 {
            tx.execute(
                "INSERT INTO collection (uuid, name, is_staging, project_id)
                     SELECT ?1, 'Staging', 1, ?2
                     WHERE NOT EXISTS
                       (SELECT 1 FROM collection WHERE is_staging=1 AND project_id=?2)",
                params![uuid::Uuid::new_v4().to_string(), id],
            )
            .map_err(|e| CoreError::Catalog(format!("staging tray: {e}")))?;
        }
        let set = |v: Option<&str>| v.map(|s| (!s.is_empty()).then(|| s.to_string()));
        if let Some(color) = set(color) {
            tx.execute(
                "UPDATE project SET color = ?2 WHERE id = ?1",
                params![id, color],
            )
            .map_err(|e| CoreError::Catalog(format!("project color: {e}")))?;
        }
        if let Some(dest) = set(dest_subfolder) {
            tx.execute(
                "UPDATE project SET dest_subfolder = ?2 WHERE id = ?1",
                params![id, dest],
            )
            .map_err(|e| CoreError::Catalog(format!("project dest_subfolder: {e}")))?;
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("project commit: {e}")))?;
        Ok(id)
    }

    /// Registered editors, active first (ENGINE-API §5.1 `list_projects` / `GET /v1/projects`). The
    /// active one is the `is_active` row — a client reads "which is active" from this list rather
    /// than a separate call.
    pub fn list_projects(&self) -> Result<Vec<ProjectRow>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, project_path, unity_version, pipeline, is_active, last_seen_at,
                        color, dest_subfolder
                   FROM project
                  ORDER BY is_active DESC, last_seen_at DESC, name",
            )
            .map_err(|e| CoreError::Catalog(format!("projects prepare: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ProjectRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    project_path: r.get(2)?,
                    unity_version: r.get(3)?,
                    pipeline: r.get(4)?,
                    is_active: r.get::<_, i64>(5)? != 0,
                    last_seen_at: r.get(6)?,
                    color: r.get(7)?,
                    dest_subfolder: r.get(8)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("projects query: {e}")))?;
        rows.collect::<std::result::Result<_, _>>()
            .map_err(|e| CoreError::Catalog(format!("projects collect: {e}")))
    }

    /// A project's staging tray (`collection.is_staging`, one per project — created empty by
    /// [`Self::register_project`]). `None` when the project has no tray (never registered, or
    /// a pre-tray project). The staging ops (ENGINE-API §6) resolve through this.
    pub fn staging_tray_id(&self, project_id: i64) -> Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT id FROM collection WHERE is_staging = 1 AND project_id = ?1",
                params![project_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("staging tray lookup: {e}")))
    }

    /// **The** staging tray right now: the active project's, or the project-less one when no
    /// editor is registered (M20). Read-only — `None` means nothing has ever been staged, which
    /// is not the same as an error and must not create a row on a read path.
    ///
    /// This is the single resolver both planes use, and the reason they can no longer disagree:
    /// the shell used to keep its picks in an in-memory `Vec` while ENGINE-API §6 read the
    /// catalog, so `list_staged` and the tray on screen were two different answers to the same
    /// question (ADR-0010).
    pub fn active_staging_tray_id(&self) -> Result<Option<i64>> {
        match self.active_project_id()? {
            Some(p) => self.staging_tray_id(p),
            None => self
                .conn
                .query_row(
                    "SELECT id FROM collection WHERE is_staging = 1 AND project_id IS NULL",
                    [],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| CoreError::Catalog(format!("staging tray lookup: {e}"))),
        }
    }

    /// The same tray, created if it does not exist yet. **Write path only** — the writer thread
    /// owns every call (ARCHITECTURE §5), which is what keeps this from being a second writer.
    ///
    /// A project that predates its tray gets one here rather than erroring: `register_project`
    /// creates trays now, but a catalog written before it did would otherwise have a project you
    /// can never stage into.
    pub fn ensure_active_staging_tray(&self) -> Result<i64> {
        if let Some(id) = self.active_staging_tray_id()? {
            return Ok(id);
        }
        let project = self.active_project_id()?;
        self.conn
            .execute(
                "INSERT INTO collection (uuid, name, is_staging, project_id) VALUES (?1, 'Staging', 1, ?2)",
                params![uuid::Uuid::new_v4().to_string(), project],
            )
            .map_err(|e| CoreError::Catalog(format!("staging tray create: {e}")))?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Empty the current tray, answering how many picks were dropped (UI-SPEC §16.2 `clear`).
    pub fn clear_staging_tray(&self) -> Result<usize> {
        let Some(tray) = self.active_staging_tray_id()? else {
            return Ok(0);
        };
        self.conn
            .execute(
                "DELETE FROM collection_asset WHERE collection_id = ?1",
                params![tray],
            )
            .map_err(|e| CoreError::Catalog(format!("clear staging: {e}")))
    }

    /// The active project's id, if any (ENGINE-API §5.1 — `is_active` is a unique flag).
    pub fn active_project_id(&self) -> Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT id FROM project WHERE is_active = 1 LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("active project lookup: {e}")))
    }

    /// Switch which registered Unity editor is active (ENGINE-API §5.1, UI-SPEC §16.1). The
    /// partial unique index guarantees at most one active row — clear first, then set.
    pub fn set_active_project(&self, project_id: i64) -> Result<()> {
        // Looked up before anything is cleared: an unknown id used to deactivate every project
        // and then fail, leaving the catalog with no active project at all.
        let known: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM project WHERE id = ?1)",
                params![project_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("project lookup: {e}")))?;
        if !known {
            return Err(CoreError::NotFound(format!(
                "no project has id {project_id}"
            )));
        }
        self.conn
            .execute("UPDATE project SET is_active = 0", [])
            .map_err(|e| CoreError::Catalog(format!("project deactivate: {e}")))?;
        let n = self
            .conn
            .execute(
                "UPDATE project SET is_active = 1 WHERE id = ?1",
                params![project_id],
            )
            .map_err(|e| CoreError::Catalog(format!("project activate: {e}")))?;
        if n == 0 {
            return Err(CoreError::Catalog(format!(
                "no registered editor {project_id}"
            )));
        }
        Ok(())
    }

    /// Record what an export run wrote (FEATURES §7.6), so §7.1 can list it and undo it.
    ///
    /// One row per file, taken from what was **actually copied** rather than what was requested:
    /// an export skips in-pack and unreachable picks, and a cancelled run stops part-way. Undo
    /// deletes files, so a record of files that were never written would be a record that points
    /// undo at someone else's.
    ///
    /// Each file carries what was written (M44): undo removes only a file that still matches it.
    pub fn record_exports(
        &self,
        batch_id: &str,
        dest_path: &str,
        files: &[(Option<i64>, String, Option<Fingerprint>)],
    ) -> Result<usize> {
        let now = unix_now();
        let mut stmt = self
            .conn
            .prepare(
                "INSERT INTO export_record
                     (batch_id, asset_id, dest_path, file_name, exported_at, written_size, written_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )
            .map_err(|e| CoreError::Catalog(format!("export record prep: {e}")))?;
        let mut n = 0usize;
        for (asset_id, name, written) in files {
            stmt.execute(params![
                batch_id,
                asset_id,
                dest_path,
                name,
                now,
                written.as_ref().map(|w| w.size as i64),
                written.as_ref().map(|w| w.blake3.as_str()),
            ])
            .map_err(|e| CoreError::Catalog(format!("export record insert: {e}")))?;
            n += 1;
        }
        Ok(n)
    }

    /// The most recent export runs, newest first (FEATURES §7.1 shows four).
    pub fn recent_export_batches(&self, limit: usize) -> Result<Vec<ExportBatch>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT batch_id, dest_path, COUNT(*), MAX(exported_at)
                   FROM export_record
                  GROUP BY batch_id
                  ORDER BY MAX(exported_at) DESC, batch_id DESC
                  LIMIT ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("export list prep: {e}")))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(ExportBatch {
                    batch_id: r.get(0)?,
                    dest_path: r.get(1)?,
                    files: r.get(2)?,
                    exported_at: r.get(3)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("export list query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("export list row: {e}")))
    }

    /// The files one run wrote, as `(dest_path, file_name)` — what undo deletes.
    pub fn export_batch_files(&self, batch_id: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT dest_path, file_name FROM export_record WHERE batch_id = ?1")
            .map_err(|e| CoreError::Catalog(format!("export files prep: {e}")))?;
        let rows = stmt
            .query_map(params![batch_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| CoreError::Catalog(format!("export files query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("export files row: {e}")))
    }

    /// [`Self::export_batch_files`] with what each file was when written (M44) — what undo judges.
    pub fn export_batch_written(&self, batch_id: &str) -> Result<Vec<RecordedFile>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT dest_path, file_name, written_size, written_hash
                   FROM export_record WHERE batch_id = ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("export files prep: {e}")))?;
        let rows = stmt
            .query_map(params![batch_id], |r| {
                Ok(RecordedFile {
                    place: (r.get(0)?, r.get(1)?),
                    written: Fingerprint::from_columns(r.get(2)?, r.get(3)?),
                })
            })
            .map_err(|e| CoreError::Catalog(format!("export files query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("export files row: {e}")))
    }

    /// Drop a run from the history, except the records of the files in `keep` — `(dest_path,
    /// file_name)` as [`Self::export_batch_files`] gives them: copies undo left on disk because
    /// they now lie inside a library root. Called **after** its files are dealt with, never
    /// before: a record removed first would leave orphaned copies nothing can find again.
    pub fn forget_export_batch(&self, batch_id: &str, keep: &[(String, String)]) -> Result<usize> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, dest_path, file_name FROM export_record WHERE batch_id = ?1")
            .map_err(|e| CoreError::Catalog(format!("export forget prep: {e}")))?;
        let rows = stmt
            .query_map(params![batch_id], |r| {
                Ok((r.get::<_, i64>(0)?, (r.get(1)?, r.get(2)?)))
            })
            .map_err(|e| CoreError::Catalog(format!("export forget query: {e}")))?
            .collect::<std::result::Result<Vec<(i64, (String, String))>, _>>()
            .map_err(|e| CoreError::Catalog(format!("export forget row: {e}")))?;
        let doomed: Vec<i64> = rows
            .into_iter()
            .filter(|(_, file)| !keep.contains(file))
            .map(|(id, _)| id)
            .collect();
        self.conn
            .execute(
                "DELETE FROM export_record WHERE id IN (SELECT value FROM json_each(?1))",
                params![serde_json::to_string(&doomed).unwrap_or_else(|_| "[]".into())],
            )
            .map_err(|e| CoreError::Catalog(format!("export forget: {e}")))
    }

    /// The most recent import runs into a registered project, newest first (UI-SPEC §16.1) —
    /// into one project when `project_id` names it, so the limit counts that project's runs only.
    pub fn recent_import_batches(
        &self,
        limit: usize,
        project_id: Option<i64>,
    ) -> Result<Vec<ImportBatch>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT ir.batch_id, ir.project_id, p.name, COUNT(*), MAX(ir.imported_at),
                        (SELECT i2.dest_path FROM import_record i2
                          WHERE i2.batch_id = ir.batch_id ORDER BY i2.id LIMIT 1)
                   FROM import_record ir
                   JOIN project p ON p.id = ir.project_id
                  WHERE ir.batch_id IS NOT NULL
                    AND (?2 IS NULL OR ir.project_id = ?2)
                  GROUP BY ir.batch_id
                  ORDER BY MAX(ir.imported_at) DESC
                  LIMIT ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("import batches prep: {e}")))?;
        let rows = stmt
            .query_map(params![limit as i64, project_id], |r| {
                Ok(ImportBatch {
                    batch_id: r.get(0)?,
                    project_id: r.get(1)?,
                    project_name: r.get(2)?,
                    file_count: r.get(3)?,
                    imported_at: r.get(4)?,
                    sample_dest: r.get(5)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("import batches query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("import batches row: {e}")))
    }

    /// The files one import run copied, as `(project_path, project-relative dest_path)` — what
    /// undo deletes.
    pub fn import_batch_files(&self, batch_id: &str) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT p.project_path, ir.dest_path
                   FROM import_record ir
                   JOIN project p ON p.id = ir.project_id
                  WHERE ir.batch_id = ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("import files prep: {e}")))?;
        let rows = stmt
            .query_map(params![batch_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| CoreError::Catalog(format!("import files query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("import files row: {e}")))
    }

    /// [`Self::import_batch_files`] with what each file was when written (M44) — what undo judges.
    pub fn import_batch_written(&self, batch_id: &str) -> Result<Vec<RecordedFile>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT p.project_path, ir.dest_path, ir.written_size, ir.written_hash
                   FROM import_record ir
                   JOIN project p ON p.id = ir.project_id
                  WHERE ir.batch_id = ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("import files prep: {e}")))?;
        let rows = stmt
            .query_map(params![batch_id], |r| {
                Ok(RecordedFile {
                    place: (r.get(0)?, r.get(1)?),
                    written: Fingerprint::from_columns(r.get(2)?, r.get(3)?),
                })
            })
            .map_err(|e| CoreError::Catalog(format!("import files query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("import files row: {e}")))
    }

    /// Drop an import run's records, except those of the files in `keep` — `(project_path,
    /// dest_path)` as [`Self::import_batch_files`] gives them: copies undo left on disk because
    /// they are originals (inside a library root), so their records stay true and the run stays
    /// listed. Called **after** its files are dealt with, like [`Self::forget_export_batch`];
    /// catalog assets are never touched.
    pub fn forget_import_batch(&self, batch_id: &str, keep: &[(String, String)]) -> Result<usize> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT ir.id, p.project_path, ir.dest_path
                   FROM import_record ir
                   JOIN project p ON p.id = ir.project_id
                  WHERE ir.batch_id = ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("import forget prep: {e}")))?;
        let rows = stmt
            .query_map(params![batch_id], |r| {
                Ok((r.get::<_, i64>(0)?, (r.get(1)?, r.get(2)?)))
            })
            .map_err(|e| CoreError::Catalog(format!("import forget query: {e}")))?
            .collect::<std::result::Result<Vec<(i64, (String, String))>, _>>()
            .map_err(|e| CoreError::Catalog(format!("import forget row: {e}")))?;
        let doomed: Vec<i64> = rows
            .into_iter()
            .filter(|(_, file)| !keep.contains(file))
            .map(|(id, _)| id)
            .collect();
        self.conn
            .execute(
                "DELETE FROM import_record WHERE id IN (SELECT value FROM json_each(?1))",
                params![serde_json::to_string(&doomed).unwrap_or_else(|_| "[]".into())],
            )
            .map_err(|e| CoreError::Catalog(format!("import forget: {e}")))
    }

    /// Point the appraisal queues at what the user is looking at (UI-SPEC §3).
    ///
    /// Costs nothing until the next queue query: it replaces an in-memory list, writes no rows and
    /// touches no file, which is what makes it safe to call on every browse. The queues themselves
    /// are unchanged in every other respect — the same rows, the same budget, the same durability
    /// — only the order they are handed back in moves.
    ///
    /// Callers cap the lists. An unbounded focus would inline every id in the library into eight
    /// `ORDER BY` clauses, which turns a hint into the most expensive part of the query.
    pub fn set_appraise_focus(&mut self, focus: AppraiseFocus) {
        self.appraise_focus = focus;
    }

    /// Re-derive every source's availability from the disk (UI-SPEC §11.1, M18).
    ///
    /// One `is_dir` per source **root**, never per asset: a single missing file is a per-asset fact
    /// and must never mark a whole library unavailable. Roots that resolve stamp `last_seen_at`, so
    /// the UI can say *since when*; roots that do not keep the timestamp they had.
    ///
    /// Nothing is deleted, trashed or hidden by this — the catalog stays fully browsable while the
    /// files are away, which is the entire point of having an index. Callers run it off the UI
    /// thread: a slow network root can take seconds to answer, and a false "unavailable" flash on
    /// every open would be worse than the gap it closes.
    ///
    /// Returns the ids whose state actually changed, so a caller can decide whether to re-render.
    pub fn refresh_source_health(&self) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, root_path, state, watch_enabled FROM import_source")
            .map_err(|e| CoreError::Catalog(format!("source health prep: {e}")))?;
        let rows: Vec<(i64, String, String, bool)> = stmt
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0))
            })
            .map_err(|e| CoreError::Catalog(format!("source health query: {e}")))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("source health row: {e}")))?;

        let now = unix_now();
        let mut changed = Vec::new();
        for (id, root, was, watching) in rows {
            let present = std::path::Path::new(&root).is_dir();
            // A root that is not there outranks everything: that is the fact stopping files from
            // opening. `paused` is the user's own intent, and only means anything while the source
            // is actually reachable.
            let now_state = match (present, watching) {
                (false, _) => "unavailable",
                (true, false) => "paused",
                (true, true) => "available",
            };
            if present {
                self.conn
                    .execute(
                        "UPDATE import_source SET state = ?1, last_seen_at = ?2 WHERE id = ?3",
                        params![now_state, now, id],
                    )
                    .map_err(|e| CoreError::Catalog(format!("source health update: {e}")))?;
            } else {
                // Keep the timestamp it had — "unavailable since" is the last time it *was* there.
                self.conn
                    .execute(
                        "UPDATE import_source SET state = ?1 WHERE id = ?2",
                        params![now_state, id],
                    )
                    .map_err(|e| CoreError::Catalog(format!("source health update: {e}")))?;
            }
            if was != now_state {
                changed.push(id);
                // It was away and is back: what could not be reached in it is tried again.
                if present && was == "unavailable" {
                    self.clear_unreachable_failures(id)?;
                }
            }
        }
        Ok(changed)
    }

    /// What a relink would achieve, counted **before** it commits (UI-SPEC §11.1).
    ///
    /// A relink that would strand half the library is a thing you see first, so this walks every
    /// asset the source owns and asks whether its backing file resolves under the candidate root.
    /// Two location kinds resolve differently and both must be counted, or the number lies:
    ///
    /// - **loose files** — `<new_root>/<asset_file.rel_path>`, one `exists` each;
    /// - **in-pack assets** — the file that must be there is the `.unitypackage`, not the entry.
    ///   Its `package.package_path` is absolute, so it is re-anchored by swapping the old root
    ///   prefix. Existence is memoised per pack: 5,963 in-pack assets on this library reach ~50
    ///   distinct archives, and stat-ing each asset would turn a preview into a disk crawl.
    ///
    /// Assets already extracted into the workspace cache (`workspace_rel`) do not live under the
    /// root at all, so they are outside the count entirely — calling them "matched" would credit
    /// the new root with files it does not hold, and "unmatched" would threaten files that are
    /// perfectly reachable.
    ///
    /// Read-only, and slow by nature (one `exists` per loose file, on a drive that may be cold).
    /// Callers run it off the UI thread.
    pub fn relink_preview(&self, source_id: i64, new_root: &Path) -> Result<RelinkPreview> {
        let old_root: String = self
            .conn
            .query_row(
                "SELECT root_path FROM import_source WHERE id = ?1",
                params![source_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("relink source lookup: {e}")))?;
        let old_root = PathBuf::from(old_root);

        let mut stmt = self
            .conn
            .prepare(
                "SELECT af.rel_path, p.package_path
                   FROM asset a
                   JOIN asset_file af  ON af.id = a.primary_file_id
                   LEFT JOIN package p ON p.id = a.package_id
                                      AND af.package_entry_id IS NOT NULL
                  WHERE a.source_id = ?1
                    AND af.missing = 0
                    AND af.workspace_rel IS NULL",
            )
            .map_err(|e| CoreError::Catalog(format!("relink preview prep: {e}")))?;
        let rows: Vec<(String, Option<String>)> = stmt
            .query_map(params![source_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| CoreError::Catalog(format!("relink preview query: {e}")))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("relink preview row: {e}")))?;

        let mut packs: HashMap<String, bool> = HashMap::new();
        let mut matched = 0i64;
        let total = rows.len() as i64;
        for (rel_path, pack_path) in rows {
            let hit = match pack_path {
                Some(pack) => *packs.entry(pack.clone()).or_insert_with(|| {
                    reanchor(Path::new(&pack), &old_root, new_root).is_some_and(|p| p.exists())
                }),
                None => new_root.join(&rel_path).exists(),
            };
            if hit {
                matched += 1;
            }
        }
        Ok(RelinkPreview { matched, total })
    }

    /// Point a source at a new root (UI-SPEC §11.1). Returns the packs re-anchored with it.
    ///
    /// Only two things hold an absolute path: the source root, and every `package.package_path`
    /// underneath it. `asset_file.rel_path` is relative by definition (schema, M1) and is what makes
    /// a relink a rename rather than a re-scan — the identity, tags, stars and import history of
    /// every row survive it.
    ///
    /// A pack that does not sit under the declared old root is left exactly as it is rather than
    /// rewritten to a guess; it will read as unavailable, which is true, instead of pointing
    /// somewhere plausible and wrong.
    ///
    /// Nothing is deleted and no asset row is touched: this is the non-destructive answer to a
    /// moved drive, and the reason the catalog keeps browsing while the files are gone.
    pub fn relink_source(&self, source_id: i64, new_root: &Path) -> Result<usize> {
        let old_root: String = self
            .conn
            .query_row(
                "SELECT root_path FROM import_source WHERE id = ?1",
                params![source_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("relink source lookup: {e}")))?;
        let old_root = PathBuf::from(old_root);
        let new_str = new_root.to_string_lossy().into_owned();

        let mut stmt = self
            .conn
            .prepare("SELECT id, package_path FROM package WHERE source_id = ?1")
            .map_err(|e| CoreError::Catalog(format!("relink packs prep: {e}")))?;
        let packs: Vec<(i64, String)> = stmt
            .query_map(params![source_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| CoreError::Catalog(format!("relink packs query: {e}")))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("relink packs row: {e}")))?;

        let mut moved = 0usize;
        for (id, path) in packs {
            let Some(next) = reanchor(Path::new(&path), &old_root, new_root) else {
                continue;
            };
            self.conn
                .execute(
                    "UPDATE package SET package_path = ?2 WHERE id = ?1",
                    params![id, next.to_string_lossy()],
                )
                .map_err(|e| CoreError::Catalog(format!("relink pack update: {e}")))?;
            moved += 1;
        }

        // The new root is on disk right now — the user just picked it — so the source is available
        // again and `last_seen_at` is now. Leaving the old state would keep the banner up over
        // files that open.
        self.conn
            .execute(
                "UPDATE import_source
                    SET root_path = ?2, state = 'available', last_seen_at = ?3
                  WHERE id = ?1",
                params![source_id, new_str, unix_now()],
            )
            .map_err(|e| CoreError::Catalog(format!("relink source update: {e}")))?;
        Ok(moved)
    }

    /// The four import states the `✓ in <project>` badge distinguishes (DESIGN-GUIDELINES §7),
    /// for the whole library, in two queries.
    ///
    /// [`Self::already_imported`] answers the same question per asset and is the right shape for a
    /// dup-guard over a handful of picks; a grid of 8k cards asking it per row is 8k statements.
    ///
    /// - **in the active project** — a row in `import_record` joined to `project.is_active`;
    /// - **older copy** — that row's `imported_at` predates the file's `mtime`, i.e. the source has
    ///   changed on disk since it was imported. This is the only actionable state, so it must not
    ///   be inferred from anything softer than the two timestamps;
    /// - **in N others** — imported somewhere, but not here. History, not a warning;
    /// - **never** — absent from the map entirely, which is the common case and must cost nothing.
    ///
    /// No active project is not an error: it is a library with nothing to compare against, and the
    /// badge simply does not draw.
    pub fn import_states(&self) -> Result<std::collections::HashMap<i64, ImportState>> {
        let mut out: std::collections::HashMap<i64, ImportState> = std::collections::HashMap::new();

        let mut active = self
            .conn
            .prepare(
                "SELECT ir.asset_id,
                        MAX(CASE WHEN f.mtime IS NOT NULL AND f.mtime > ir.imported_at
                                 THEN 1 ELSE 0 END)
                 FROM import_record ir
                 JOIN project p ON p.id = ir.project_id AND p.is_active = 1
                 LEFT JOIN asset_file f ON f.asset_id = ir.asset_id
                 GROUP BY ir.asset_id",
            )
            .map_err(|e| CoreError::Catalog(format!("import states prep: {e}")))?;
        let rows = active
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? != 0)))
            .map_err(|e| CoreError::Catalog(format!("import states query: {e}")))?;
        for r in rows {
            let (id, stale) =
                r.map_err(|e| CoreError::Catalog(format!("import states row: {e}")))?;
            let e = out.entry(id).or_default();
            e.in_active = true;
            e.stale = stale;
        }

        let mut others = self
            .conn
            .prepare(
                "SELECT ir.asset_id, COUNT(DISTINCT ir.project_id)
                 FROM import_record ir
                 JOIN project p ON p.id = ir.project_id AND p.is_active = 0
                 GROUP BY ir.asset_id",
            )
            .map_err(|e| CoreError::Catalog(format!("import others prep: {e}")))?;
        let rows = others
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(|e| CoreError::Catalog(format!("import others query: {e}")))?;
        for r in rows {
            let (id, n) = r.map_err(|e| CoreError::Catalog(format!("import others row: {e}")))?;
            out.entry(id).or_default().others = n;
        }
        Ok(out)
    }

    /// Which of `asset_ids` already have an `import_record` for `project_id` (ENGINE-API §5.4
    /// dup-guard advisory). A caller warns "already imported — re-import?" before enqueuing.
    pub fn already_imported(&self, asset_ids: &[i64], project_id: i64) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT 1 FROM import_record WHERE asset_id = ?1 AND project_id = ?2")
            .map_err(|e| CoreError::Catalog(format!("advisory prepare: {e}")))?;
        let mut out = Vec::new();
        for &aid in asset_ids {
            if stmt
                .exists(params![aid, project_id])
                .map_err(|e| CoreError::Catalog(format!("advisory query: {e}")))?
            {
                out.push(aid);
            }
        }
        Ok(out)
    }

    /// The `import_record`s `project_id` holds for `asset_ids`, as `(asset_id, dest_path)` — the
    /// §5.4 dup-guard's raw material: whether each copy is still on disk is the engine's to ask.
    pub fn project_import_paths(
        &self,
        asset_ids: &[i64],
        project_id: i64,
    ) -> Result<Vec<(i64, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT dest_path FROM import_record WHERE asset_id = ?1 AND project_id = ?2")
            .map_err(|e| CoreError::Catalog(format!("import records prepare: {e}")))?;
        let mut out = Vec::new();
        for &aid in asset_ids {
            let dest: Option<String> = stmt
                .query_row(params![aid, project_id], |r| r.get(0))
                .optional()
                .map_err(|e| CoreError::Catalog(format!("import records query: {e}")))?;
            if let Some(dest) = dest {
                out.push((aid, dest));
            }
        }
        Ok(out)
    }

    /// [`Self::project_import_paths`] with what was written at each path (M44) — what an overwrite
    /// judges before it replaces a copy (ENGINE-API §5.4).
    pub fn project_import_written(
        &self,
        asset_ids: &[i64],
        project_id: i64,
    ) -> Result<Vec<(i64, String, Option<Fingerprint>)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT dest_path, written_size, written_hash FROM import_record
                  WHERE asset_id = ?1 AND project_id = ?2",
            )
            .map_err(|e| CoreError::Catalog(format!("import records prepare: {e}")))?;
        let mut out = Vec::new();
        for &aid in asset_ids {
            let row: Option<(String, Option<i64>, Option<String>)> = stmt
                .query_row(params![aid, project_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()
                .map_err(|e| CoreError::Catalog(format!("import records query: {e}")))?;
            if let Some((dest, size, hash)) = row {
                out.push((aid, dest, Fingerprint::from_columns(size, hash)));
            }
        }
        Ok(out)
    }

    /// Write the durable `import_record` per asset (ENGINE-API §5.3, the ack outcome). The
    /// `UNIQUE(asset_id, project_id)` dup-guard (DATA-MODEL §9) is enforced by `ON CONFLICT … DO
    /// NOTHING`: a second import of the same asset into the same project is reported
    /// [`ImportOutcome::AlreadyImported`], never a duplicate row. All rows in one call share
    /// `batch_id` so the run can be listed and undone (§9 batches).
    ///
    /// Every `dest_path` must be a plain project-relative path
    /// ([`crate::types::is_plain_relative_path`]): batch undo joins it onto the project root and
    /// **deletes** what it finds there, so a rooted, drive-relative or `..` path is refused here —
    /// the whole call, before anything is written — rather than stored for undo to trip over.
    pub fn record_imports(
        &self,
        project_id: i64,
        specs: &[ImportSpec],
        batch_id: &str,
    ) -> Result<Vec<ImportOutcome>> {
        self.record_imports_replacing(project_id, specs, batch_id, &[])
    }

    /// [`Self::record_imports`], except that the assets in `replace` take over their existing
    /// record — the new path, GUID, time and batch — instead of being caught by the dup-guard: an
    /// import that overwrote Lodestash's own copy, or re-imported one whose file was gone
    /// (ENGINE-API §5.4). Still one row per `(asset_id, project_id)`; the record leaves its old
    /// batch, so undoing that batch no longer touches the replaced file.
    pub fn record_imports_replacing(
        &self,
        project_id: i64,
        specs: &[ImportSpec],
        batch_id: &str,
        replace: &[i64],
    ) -> Result<Vec<ImportOutcome>> {
        if let Some(bad) = specs
            .iter()
            .find(|s| !crate::types::is_plain_relative_path(&s.dest_path))
        {
            return Err(CoreError::Invalid(format!(
                "dest_path {:?} for asset {} is not a path inside the project",
                bad.dest_path, bad.asset_id
            )));
        }
        let now = unix_now();
        let mut out = Vec::with_capacity(specs.len());
        for s in specs {
            let sql = if replace.contains(&s.asset_id) {
                "INSERT INTO import_record
                     (asset_id, project_id, source_package_id, dest_path, unity_guid,
                      with_deps, imported_at, batch_id,
                      written_size, written_hash, meta_size, meta_hash)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(asset_id, project_id) DO UPDATE SET
                     source_package_id = excluded.source_package_id,
                     dest_path = excluded.dest_path,
                     unity_guid = excluded.unity_guid,
                     with_deps = excluded.with_deps,
                     imported_at = excluded.imported_at,
                     batch_id = excluded.batch_id,
                     written_size = excluded.written_size,
                     written_hash = excluded.written_hash,
                     meta_size = excluded.meta_size,
                     meta_hash = excluded.meta_hash"
            } else {
                "INSERT INTO import_record
                     (asset_id, project_id, source_package_id, dest_path, unity_guid,
                      with_deps, imported_at, batch_id,
                      written_size, written_hash, meta_size, meta_hash)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(asset_id, project_id) DO NOTHING"
            };
            let changed = self
                .conn
                .execute(
                    sql,
                    params![
                        s.asset_id,
                        project_id,
                        s.source_package_id,
                        s.dest_path,
                        s.unity_guid,
                        s.with_deps as i64,
                        now,
                        batch_id,
                        s.written.as_ref().map(|w| w.size as i64),
                        s.written.as_ref().map(|w| w.blake3.as_str()),
                        s.meta_written.as_ref().map(|w| w.size as i64),
                        s.meta_written.as_ref().map(|w| w.blake3.as_str()),
                    ],
                )
                .map_err(|e| CoreError::Catalog(format!("import_record insert: {e}")))?;
            out.push(if changed == 1 {
                // An upsert that updated leaves `last_insert_rowid` alone: read the row's own id.
                let import_id = self
                    .conn
                    .query_row(
                        "SELECT id FROM import_record WHERE asset_id = ?1 AND project_id = ?2",
                        params![s.asset_id, project_id],
                        |r| r.get(0),
                    )
                    .map_err(|e| CoreError::Catalog(format!("import_record id: {e}")))?;
                ImportOutcome::Recorded {
                    asset_id: s.asset_id,
                    import_id,
                }
            } else {
                ImportOutcome::AlreadyImported {
                    asset_id: s.asset_id,
                }
            });
        }
        Ok(out)
    }

    /// Create a taxonomy (mapping library). `activate` makes it the single active one.
    pub fn create_taxonomy(&self, name: &str, activate: bool) -> Result<i64> {
        if activate {
            self.conn
                .execute("UPDATE taxonomy SET is_active = 0", [])
                .map_err(|e| CoreError::Catalog(format!("taxonomy deactivate: {e}")))?;
        }
        self.conn
            .execute(
                "INSERT INTO taxonomy (uuid, name, version, is_active) VALUES (?1, ?2, 1, ?3)",
                params![uuid::Uuid::new_v4().to_string(), name, activate as i64],
            )
            .map_err(|e| CoreError::Catalog(format!("taxonomy insert: {e}")))?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Create a curated starter mapping library (DATA-MODEL §4 "import a starter pack") and make it
    /// active. Categories + rules are shaped to the vocabulary the shipped taggers actually emit
    /// (usage/subject facet values, `media_type` codes), so a fresh library gets useful categories
    /// from one **Apply** with no authoring. Returns the new taxonomy id.
    ///
    /// Rules use `alias` (bare value, matches a tag in any namespace) for specifics at priority 100
    /// and `media_type` fallbacks at 200 — first-match-wins means a music clip lands in Audio/Music
    /// (alias) rather than the coarse Audio (media_type).
    pub fn create_starter_taxonomy(&mut self) -> Result<i64> {
        // (path, [rules as (match_type, pattern, priority)]). Categories are flat/prefixed paths.
        #[allow(clippy::type_complexity)]
        const PACK: &[(&str, &[(&str, &str, i64)])] = &[
            (
                "Characters",
                &[
                    ("alias", "character", 100),
                    ("alias", "creature", 100),
                    ("alias", "monster", 100),
                ],
            ),
            (
                "Environment",
                &[
                    ("alias", "environment", 100),
                    ("alias", "tree", 120),
                    ("alias", "terrain", 120),
                    ("alias", "building", 120),
                ],
            ),
            (
                "Props",
                &[
                    ("alias", "prop", 150),
                    ("alias", "barrel", 150),
                    ("alias", "crate", 150),
                    ("alias", "chest", 150),
                ],
            ),
            (
                "Weapons",
                &[
                    ("alias", "weapon", 100),
                    ("alias", "sword", 100),
                    ("alias", "gun", 100),
                ],
            ),
            (
                "Vehicles",
                &[("alias", "vehicle", 100), ("alias", "ship", 100)],
            ),
            (
                "UI",
                &[
                    ("alias", "ui", 100),
                    ("alias", "icon", 100),
                    ("alias", "button", 100),
                ],
            ),
            ("Audio/Music", &[("alias", "music", 100)]),
            (
                "Audio/SFX",
                &[("alias", "sfx", 100), ("alias", "sound effect", 100)],
            ),
            (
                "Audio/Ambience",
                &[("alias", "ambient", 100), ("alias", "ambience", 100)],
            ),
            ("Audio", &[("media_type", "audio", 200)]),
            ("Materials/Textures", &[("media_type", "texture", 200)]),
            ("Materials", &[("media_type", "material", 200)]),
        ];
        let tax = self.create_taxonomy("Starter", true)?;
        for (path, rules) in PACK {
            let label = path.rsplit('/').next().unwrap_or(path);
            let cat = self.add_category(tax, None, label, path)?;
            for (mt, pat, prio) in *rules {
                self.add_rule(tax, cat, mt, pat, *prio)?;
            }
        }
        Ok(tax)
    }

    /// The active taxonomy's id, if one is set — the taxonomy the apply pass and search pre-filter use.
    pub fn active_taxonomy(&self) -> Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT id FROM taxonomy WHERE is_active = 1 LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("active taxonomy: {e}")))
    }

    /// Add a category. `path` is the materialized "Environment/Foliage/Trees" (UNIQUE per taxonomy).
    pub fn add_category(
        &self,
        taxonomy_id: i64,
        parent_id: Option<i64>,
        pref_label: &str,
        path: &str,
    ) -> Result<i64> {
        self.conn
            .execute(
                "INSERT INTO category (taxonomy_id, parent_id, pref_label, path)
                 VALUES (?1, ?2, ?3, ?4)",
                params![taxonomy_id, parent_id, pref_label, path],
            )
            .map_err(|e| CoreError::Catalog(format!("category insert: {e}")))?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Add a mapping rule. `match_type` is one of [`MAPPING_MATCH_TYPES`]; `priority` lower wins.
    ///
    /// An `exact_tag` pattern is stored as [`Self::exact_tag_pattern`] writes it — the tag's
    /// stored name, namespace included — because that is what `apply_mapping` compares it with.
    pub fn add_rule(
        &self,
        taxonomy_id: i64,
        category_id: i64,
        match_type: &str,
        pattern: &str,
        priority: i64,
    ) -> Result<i64> {
        let pattern = if match_type == "exact_tag" {
            self.exact_tag_pattern(pattern)?
        } else {
            pattern.to_string()
        };
        self.conn
            .execute(
                "INSERT INTO mapping_rule (taxonomy_id, category_id, match_type, pattern, priority)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![taxonomy_id, category_id, match_type, pattern, priority],
            )
            .map_err(|e| CoreError::Catalog(format!("rule insert: {e}")))?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The stored form of an `exact_tag` pattern: `<namespace>:<value>` exactly as
    /// [`normalize_tag`] writes `tag.norm_name` (ENGINE-API §2 `add_rule`; DATA-MODEL §4).
    ///
    /// - `Material:Metal_Plate` → `material:metal plate` (both halves normalised).
    /// - A bare value takes the namespace of the tag stored under that value — the most used one
    ///   when several namespaces carry it (`alias` is the rule that matches every namespace), then
    ///   by name — and `free` when no tag carries it yet: `rock` → `free:rock`.
    ///
    /// M38 rewrites patterns stored before this with the same function
    /// ([`exact_tag_pattern_in`]). A pattern with nothing left once normalised is refused
    /// (`Invalid`).
    pub fn exact_tag_pattern(&self, pattern: &str) -> Result<String> {
        exact_tag_pattern_in(&self.conn, pattern)
    }

    /// A manual category assignment — pinned, so `apply_mapping` never clobbers it (DATA-MODEL §4
    /// step 3). Idempotent: re-pinning the same category is a no-op update.
    pub fn assign_category_manual(
        &self,
        asset_id: i64,
        category_id: i64,
        taxonomy_id: i64,
    ) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO asset_category
                    (asset_id, category_id, taxonomy_id, assigned_by, rule_id, confidence, is_pinned)
                 VALUES (?1, ?2, ?3, 'manual', NULL, NULL, 1)
                 ON CONFLICT(asset_id, category_id, taxonomy_id)
                 DO UPDATE SET assigned_by = 'manual', is_pinned = 1, rule_id = NULL",
                params![asset_id, category_id, taxonomy_id],
            )
            .map_err(|e| CoreError::Catalog(format!("manual assign: {e}")))?;
        Ok(())
    }

    /// Remove one asset↔category assignment (pinned or not).
    pub fn remove_category_assignment(
        &self,
        asset_id: i64,
        category_id: i64,
        taxonomy_id: i64,
    ) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM asset_category
                 WHERE asset_id = ?1 AND category_id = ?2 AND taxonomy_id = ?3",
                params![asset_id, category_id, taxonomy_id],
            )
            .map_err(|e| CoreError::Catalog(format!("remove assignment: {e}")))?;
        Ok(())
    }

    /// Bump the taxonomy version — the marker a re-map records (DATA-MODEL §4 step 4). `apply_mapping`
    /// regenerates the non-pinned rows regardless; this is the durable "the library changed" signal.
    pub fn bump_taxonomy_version(&self, taxonomy_id: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE taxonomy SET version = version + 1 WHERE id = ?1",
                params![taxonomy_id],
            )
            .map_err(|e| CoreError::Catalog(format!("version bump: {e}")))?;
        Ok(())
    }

    /// Categories an asset belongs to in a taxonomy: `(category_id, path, assigned_by, is_pinned)`.
    pub fn categories_of(
        &self,
        asset_id: i64,
        taxonomy_id: i64,
    ) -> Result<Vec<(i64, String, String, bool)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT c.id, c.path, ac.assigned_by, ac.is_pinned
                   FROM asset_category ac JOIN category c ON c.id = ac.category_id
                  WHERE ac.asset_id = ?1 AND ac.taxonomy_id = ?2
                  ORDER BY c.path",
            )
            .map_err(|e| CoreError::Catalog(format!("categories_of prep: {e}")))?;
        let rows = stmt
            .query_map(params![asset_id, taxonomy_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0))
            })
            .map_err(|e| CoreError::Catalog(format!("categories_of query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("categories_of row: {e}")))
    }

    /// Category paths assigned to each live asset in a taxonomy, as `asset_id → [path]` — the map
    /// the Library CATEGORY facet filters on (mirrors `all_asset_tags`).
    pub fn all_asset_categories(
        &self,
        taxonomy_id: i64,
    ) -> Result<std::collections::HashMap<i64, Vec<String>>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT ac.asset_id, c.path
                   FROM asset_category ac
                   JOIN category c ON c.id = ac.category_id
                   JOIN asset a    ON a.id = ac.asset_id AND a.deleted_at IS NULL
                  WHERE ac.taxonomy_id = ?1
                  ORDER BY ac.asset_id, c.path",
            )
            .map_err(|e| CoreError::Catalog(format!("all_asset_categories prep: {e}")))?;
        let rows = stmt
            .query_map(params![taxonomy_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| CoreError::Catalog(format!("all_asset_categories query: {e}")))?;
        let mut out: std::collections::HashMap<i64, Vec<String>> = std::collections::HashMap::new();
        for row in rows {
            let (id, path) =
                row.map_err(|e| CoreError::Catalog(format!("all_asset_categories row: {e}")))?;
            out.entry(id).or_default().push(path);
        }
        Ok(out)
    }

    /// A taxonomy's `(name, version)`, if it exists.
    pub fn taxonomy_meta(&self, taxonomy_id: i64) -> Result<Option<(String, i64)>> {
        self.conn
            .query_row(
                "SELECT name, version FROM taxonomy WHERE id = ?1",
                params![taxonomy_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("taxonomy_meta: {e}")))
    }

    /// Every category in a taxonomy: `(id, pref_label, path)`, ordered by path.
    pub fn list_categories(&self, taxonomy_id: i64) -> Result<Vec<(i64, String, String)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, pref_label, path FROM category
                  WHERE taxonomy_id = ?1 ORDER BY path",
            )
            .map_err(|e| CoreError::Catalog(format!("list_categories prep: {e}")))?;
        let rows = stmt
            .query_map(params![taxonomy_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(|e| CoreError::Catalog(format!("list_categories query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("list_categories row: {e}")))
    }

    /// Every rule in a taxonomy with its category's path, ordered as the apply engine runs them
    /// (`priority ASC, id`): `(id, category_id, category_path, match_type, pattern, priority, enabled)`.
    pub fn list_rules(&self, taxonomy_id: i64) -> Result<Vec<MappingRuleRow>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.id, r.category_id, c.path, r.match_type, r.pattern, r.priority, r.enabled
                   FROM mapping_rule r JOIN category c ON c.id = r.category_id
                  WHERE r.taxonomy_id = ?1
                  ORDER BY r.priority ASC, r.id",
            )
            .map_err(|e| CoreError::Catalog(format!("list_rules prep: {e}")))?;
        let rows = stmt
            .query_map(params![taxonomy_id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get::<_, i64>(6)? != 0,
                ))
            })
            .map_err(|e| CoreError::Catalog(format!("list_rules query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("list_rules row: {e}")))
    }

    /// Delete a mapping rule (and, via re-apply, the non-pinned rows it produced).
    ///
    /// The assignments the rule made go with it — `asset_category.rule_id` references the rule
    /// with no cascade, so a rule that had ever been applied could not be deleted at all (the
    /// delete failed on the foreign key). A **pinned** assignment is the person's and stays; it
    /// only stops naming the rule. All three steps or none.
    pub fn delete_rule(&self, rule_id: i64) -> Result<()> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("delete_rule begin: {e}")))?;
        tx.execute(
            "DELETE FROM asset_category WHERE rule_id = ?1 AND is_pinned = 0",
            params![rule_id],
        )
        .map_err(|e| CoreError::Catalog(format!("delete_rule assignments: {e}")))?;
        tx.execute(
            "UPDATE asset_category SET rule_id = NULL WHERE rule_id = ?1",
            params![rule_id],
        )
        .map_err(|e| CoreError::Catalog(format!("delete_rule pins: {e}")))?;
        tx.execute("DELETE FROM mapping_rule WHERE id = ?1", params![rule_id])
            .map_err(|e| CoreError::Catalog(format!("delete_rule: {e}")))?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("delete_rule commit: {e}")))
    }

    /// Apply a taxonomy's rules to the whole library (DATA-MODEL §4 step 2). Deterministic and
    /// non-destructive:
    /// - Non-pinned rule rows for the taxonomy are dropped and regenerated; **pinned rows survive**.
    /// - Rules run in `priority` order (lower first) then id; the **first** rule to match an asset
    ///   claims it (a `NOT EXISTS` guard on any existing assignment for the taxonomy), so priority is
    ///   the tie-break and the result never depends on rule insertion order or row iteration order.
    /// - Raw `asset_tag`s are untouched.
    ///
    /// ponytail: one winning category per (asset, taxonomy) — the deterministic core the P3 tests
    /// pin. Multi-category assignment and the `regex`/`embedding_knn` match types are deferred (the
    /// latter needs the embedder + seed vectors); unsupported types are skipped with a warning.
    pub fn apply_mapping(&mut self, taxonomy_id: i64) -> Result<usize> {
        self.apply_mapping_counted(taxonomy_id)
            .map(|run| run.assigned)
    }

    /// [`Self::apply_mapping`], answering what the run did — the Mapping tab's toast.
    pub fn apply_mapping_counted(&mut self, taxonomy_id: i64) -> Result<MappingRun> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("apply begin: {e}")))?;
        tx.execute(
            "DELETE FROM asset_category WHERE taxonomy_id = ?1 AND is_pinned = 0",
            params![taxonomy_id],
        )
        .map_err(|e| CoreError::Catalog(format!("apply clear: {e}")))?;

        let rules: Vec<(i64, i64, String, String)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT id, category_id, match_type, pattern FROM mapping_rule
                     WHERE taxonomy_id = ?1 AND enabled = 1
                     ORDER BY priority ASC, id ASC",
                )
                .map_err(|e| CoreError::Catalog(format!("apply rules prep: {e}")))?;
            let rows = stmt
                .query_map(params![taxonomy_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .map_err(|e| CoreError::Catalog(format!("apply rules query: {e}")))?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| CoreError::Catalog(format!("apply rules row: {e}")))?;
            rows
        };

        // Each rule: insert (asset, its category) for matching, not-yet-assigned, live assets. The
        // NOT EXISTS guard + priority ordering makes the lowest-priority matching rule the winner.
        const HEAD: &str = "INSERT OR IGNORE INTO asset_category
                (asset_id, category_id, taxonomy_id, assigned_by, rule_id, confidence, is_pinned)
             SELECT a.id, ?1, ?2, 'rule', ?3, NULL, 0 FROM asset a
             WHERE a.deleted_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM asset_category ac
                               WHERE ac.asset_id = a.id AND ac.taxonomy_id = ?2)
               AND ";
        let mut assigned = 0usize;
        let (mut rules_applied, mut rules_skipped) = (0usize, 0usize);
        for (rule_id, category_id, match_type, pattern) in rules {
            let cond = match match_type.as_str() {
                "media_type" => "a.media_type_id = (SELECT id FROM media_type WHERE code = ?4)",
                "exact_tag" => {
                    "EXISTS (SELECT 1 FROM asset_tag at JOIN tag t ON t.id = at.tag_id
                             WHERE at.asset_id = a.id AND t.norm_name = ?4)"
                }
                "alias" => {
                    "EXISTS (SELECT 1 FROM asset_tag at JOIN tag t ON t.id = at.tag_id
                             WHERE at.asset_id = a.id
                               AND (t.norm_name = ?4
                                    -- ESCAPE, because ?4 is the user's rule pattern: an alias
                                    -- literally named `low_poly` would otherwise have its `_` read
                                    -- as a wildcard and match unrelated tags.
                                    OR t.norm_name LIKE '%:' || ?5 ESCAPE '\\'))"
                }
                "glob_path" => {
                    "EXISTS (SELECT 1 FROM asset_file af
                             WHERE af.asset_id = a.id AND af.rel_path GLOB ?4)"
                }
                other => {
                    tracing::warn!(match_type = %other, "mapping: unsupported match_type skipped");
                    rules_skipped += 1;
                    continue;
                }
            };
            rules_applied += 1;
            // exact_tag/alias compare against the lowercased norm text; media_type/glob bind as-is.
            let bind = match match_type.as_str() {
                "exact_tag" | "alias" => pattern.to_lowercase(),
                _ => pattern.clone(),
            };
            // ?5 is the same pattern with LIKE metacharacters escaped, for the alias arm. Bound
            // unconditionally so every branch takes the same parameter list; only `alias` reads it.
            let like_escaped = bind
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let sql = format!("{HEAD}{cond}");
            // Only the alias arm references ?5, and SQLite rejects a parameter list longer than the
            // statement uses — so bind it per branch rather than unconditionally.
            let mut binds: Vec<&dyn rusqlite::ToSql> =
                vec![&category_id, &taxonomy_id, &rule_id, &bind];
            if match_type == "alias" {
                binds.push(&like_escaped);
            }
            let n = tx
                .execute(&sql, binds.as_slice())
                .map_err(|e| CoreError::Catalog(format!("apply rule {rule_id}: {e}")))?;
            assigned += n;
        }
        let pinned_kept: i64 = tx
            .query_row(
                "SELECT COUNT(DISTINCT asset_id) FROM asset_category
                  WHERE taxonomy_id = ?1 AND is_pinned = 1",
                params![taxonomy_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("apply pinned count: {e}")))?;
        let unassigned: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM asset a
                  WHERE a.deleted_at IS NULL
                    AND NOT EXISTS (SELECT 1 FROM asset_category ac
                                     WHERE ac.asset_id = a.id AND ac.taxonomy_id = ?1)",
                params![taxonomy_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("apply unassigned count: {e}")))?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("apply commit: {e}")))?;
        Ok(MappingRun {
            assigned,
            pinned_kept: pinned_kept.max(0) as usize,
            unassigned: unassigned.max(0) as usize,
            rules_applied,
            rules_skipped,
        })
    }

    /// Store a model-written caption as the asset's description (AI-PIPELINE section 6). The FTS
    /// update trigger re-indexes the row, so a caption is searchable the moment it lands.
    pub fn set_description(&self, asset_id: i64, description: Option<&str>) -> Result<()> {
        self.conn
            .execute(
                "UPDATE asset SET description = ?2, updated_at = ?3 WHERE id = ?1",
                params![asset_id, description, unix_now()],
            )
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("set_description: {e}")))
    }

    /// How many assets still await the generic tag stage — the job tray's total, so a run shows
    /// a real bar instead of a spinner, and the number a cloud cost estimate multiplies. The same
    /// queue [`Self::assets_needing_tags`] hands out: audio is the audio stage's, not counted here.
    pub fn count_needing_tags(&self) -> Result<i64> {
        self.conn
            .query_row(
                "SELECT COUNT(*) FROM asset a
                   JOIN asset_file af ON af.id = a.primary_file_id
                   JOIN media_type mt ON mt.id = a.media_type_id
                  WHERE a.tags_dirty = 1 AND a.deleted_at IS NULL AND af.missing = 0
                    AND mt.code <> 'audio'
                    AND NOT EXISTS (SELECT 1 FROM asset_stage_failure f
                                     WHERE f.asset_id = a.id AND f.stage = 'tags')",
                [],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("tag queue count: {e}")))
    }

    /// Re-flag assets for a scoped **Identify** pass (embedding + tags, AI-PIPELINE §2). Setting the
    /// dirty flags is all that is needed — the drains then re-embed and re-tag, and `drain_tags` only
    /// touches `source='ai'` rows, so a re-run never clobbers the user's own tags. `Full` re-does the
    /// whole live library; `Unidentified` re-does only assets that have **no tag at all** (never
    /// tagged, or the tagger produced nothing); `New` needs no flag — a never-processed asset is still
    /// dirty from its mint. Returns the number of rows flagged.
    pub fn flag_identify_all(&self) -> Result<usize> {
        self.conn
            .execute(
                &format!(
                    "UPDATE asset SET {KEEP_GOOD_VECTOR}, tags_dirty = 1 WHERE deleted_at IS NULL"
                ),
                [],
            )
            .map_err(|e| CoreError::Catalog(format!("flag identify all: {e}")))
    }

    pub fn flag_identify_untagged(&self) -> Result<usize> {
        self.conn
            .execute(
                &format!(
                    "UPDATE asset SET {KEEP_GOOD_VECTOR}, tags_dirty = 1
                     WHERE deleted_at IS NULL
                       AND NOT EXISTS (SELECT 1 FROM asset_tag t WHERE t.asset_id = asset.id)"
                ),
                [],
            )
            .map_err(|e| CoreError::Catalog(format!("flag identify untagged: {e}")))
    }

    /// Flag a specific set of assets (right-click "Identify selected").
    pub fn flag_identify_assets(&self, ids: &[i64]) -> Result<usize> {
        let mut n = 0;
        let tx_ids: Vec<String> = ids.iter().map(|i| i.to_string()).collect();
        // Chunked IN-lists keep the statement bounded for a huge multi-select.
        for chunk in tx_ids.chunks(500) {
            let placeholders = chunk.join(",");
            n += self
                .conn
                .execute(
                    &format!(
                        "UPDATE asset SET {KEEP_GOOD_VECTOR}, tags_dirty = 1
                         WHERE deleted_at IS NULL AND id IN ({placeholders})"
                    ),
                    [],
                )
                .map_err(|e| CoreError::Catalog(format!("flag identify assets: {e}")))?;
            // Asking for an asset again is asking every stage to try it again (ADR-0028). The
            // library-wide flag does not: it would re-run every broken file on each press.
            self.conn
                .execute(
                    &format!("DELETE FROM asset_stage_failure WHERE asset_id IN ({placeholders})"),
                    [],
                )
                .map_err(|e| CoreError::Catalog(format!("flag identify clears failures: {e}")))?;
        }
        Ok(n)
    }

    /// Store what a pack says about itself (DATA-MODEL §7): version, licence, attribution and a
    /// licence URL, harvested from its embedded manifest/licence files or defaulted by origin.
    ///
    /// Every field is "set only if we learned something": a later browse of a pack that states
    /// less must not erase what an earlier ingest found.
    pub fn set_package_metadata(
        &self,
        package_id: i64,
        version: Option<&str>,
        license: Option<&str>,
        attribution: Option<&str>,
        license_url: Option<&str>,
    ) -> Result<()> {
        self.conn
            .execute(
                "UPDATE package
                    SET version     = COALESCE(?2, version),
                        license     = COALESCE(?3, license),
                        attribution = COALESCE(?4, attribution),
                        license_url = COALESCE(?5, license_url)
                  WHERE id = ?1",
                params![package_id, version, license, attribution, license_url],
            )
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("set_package_metadata: {e}")))
    }

    /// Packs among `asset_ids` whose render pipeline disagrees with the target project's —
    /// the **`pipeline_mismatch`** import advisory (ENGINE-API §5.4). Grouped per pack, because
    /// that is the sentence a user gets told: "this pack targets Built-in; your project runs URP".
    ///
    /// Advisory, never an error, and deliberately silent in every case where the answer is not
    /// known to be a mismatch:
    /// - the project's pipeline is unknown (an older plugin registration did not report one),
    /// - the pack's is unknown (`pipeline::resolve` found nothing to go on), or
    /// - the pack is `mixed` — it ships a variant per pipeline, so whatever the project runs is
    ///   in there.
    ///
    /// Material *conversion* stays out of scope (DATA-MODEL §12): we warn, we don't rewrite.
    pub fn pipeline_mismatches(
        &self,
        asset_ids: &[i64],
        project_id: i64,
    ) -> Result<Vec<PipelineAdvisory>> {
        if asset_ids.is_empty() {
            return Ok(Vec::new());
        }
        let Some(project_pipeline): Option<String> = self
            .conn
            .query_row(
                "SELECT pipeline FROM project WHERE id = ?1",
                params![project_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("project pipeline: {e}")))?
            .flatten()
        else {
            return Ok(Vec::new());
        };
        let placeholders = vec!["?"; asset_ids.len()].join(",");
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT p.id, p.name, p.pipeline, a.id
                   FROM asset a
                   JOIN package p ON p.id = a.package_id
                  WHERE a.id IN ({placeholders})
                    AND p.pipeline IS NOT NULL
                    AND p.pipeline NOT IN ('mixed', ?{n})
                  ORDER BY p.id, a.id",
                n = asset_ids.len() + 1
            ))
            .map_err(|e| CoreError::Catalog(format!("pipeline advisory prep: {e}")))?;
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = asset_ids
            .iter()
            .map(|id| Box::new(*id) as Box<dyn rusqlite::ToSql>)
            .collect();
        args.push(Box::new(project_pipeline.clone()));
        let rows = stmt
            .query_map(rusqlite::params_from_iter(args.iter()), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| CoreError::Catalog(format!("pipeline advisory query: {e}")))?;
        let mut out: Vec<PipelineAdvisory> = Vec::new();
        for row in rows {
            let (pkg_id, name, pipeline, asset_id) =
                row.map_err(|e| CoreError::Catalog(format!("pipeline advisory row: {e}")))?;
            match out.last_mut() {
                Some(last) if last.package_id == pkg_id => last.asset_ids.push(asset_id),
                _ => out.push(PipelineAdvisory {
                    package_id: pkg_id,
                    package: name,
                    package_pipeline: pipeline,
                    project_pipeline: project_pipeline.clone(),
                    asset_ids: vec![asset_id],
                }),
            }
        }
        Ok(out)
    }

    /// Everything a pack whose `pipeline` is still unknown states about itself in *names*:
    /// one row per `(package_id, package name, entry pathname)`, with a NULL pathname for a pack
    /// whose manifest was never recorded. Feeds the backfill classifier
    /// (`lodestash_ingest::pipeline`) — the harvest only runs at import, so packs already in the
    /// catalog would otherwise stay unknown forever and never raise the §5.4 advisory.
    ///
    /// Scoped to `pipeline IS NULL`, so it shrinks as packs are classified; a pack that genuinely
    /// names no pipeline is re-examined each run, which is a tokenise over strings already in
    /// memory.
    pub fn packages_needing_pipeline(&self) -> Result<Vec<(i64, String, Option<String>)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT p.id, p.name, e.pathname
                   FROM package p
                   LEFT JOIN package_entry e ON e.package_id = p.id
                  WHERE p.pipeline IS NULL
                  ORDER BY p.id",
            )
            .map_err(|e| CoreError::Catalog(format!("pipeline backfill prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|e| CoreError::Catalog(format!("pipeline backfill query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("pipeline backfill row: {e}")))
    }

    /// Everything needed to pull an in-pack asset's bytes out of its archive:
    /// `(package_path, tar_offset, size_bytes, extension)` — the same locator the grid's
    /// thumbnail route uses (INGESTION §2 "Surgical pull").
    ///
    /// `None` unless the asset is genuinely still in the archive: a materialized one has a real
    /// file and an offset-less entry has nothing to seek to.
    pub fn in_pack_locator(&self, asset_id: i64) -> Result<Option<(String, i64, i64, String)>> {
        self.conn
            .query_row(
                "SELECT p.package_path, pe.tar_offset, pe.size_bytes, af.ext
                   FROM asset a
                   JOIN asset_file af    ON af.id = a.primary_file_id
                   JOIN package_entry pe ON pe.id = af.package_entry_id
                   JOIN package p        ON p.id = pe.package_id
                  WHERE a.id = ?1
                    AND af.workspace_rel IS NULL
                    AND pe.tar_offset IS NOT NULL
                    AND pe.size_bytes IS NOT NULL",
                params![asset_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    ))
                },
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("in_pack_locator: {e}")))
    }

    /// One in-pack asset's archive entry, with the guid its tar header must carry — what a verified
    /// pull needs ([`InPackEntry`], ENGINE-API §8.2). `None` for anything on disk or extracted.
    pub fn in_pack_entry(&self, asset_id: i64) -> Result<Option<InPackEntry>> {
        self.conn
            .query_row(
                "SELECT p.package_path, pe.guid, pe.tar_offset, pe.size_bytes, af.ext
                   FROM asset a
                   JOIN asset_file af    ON af.id = a.primary_file_id
                   JOIN package_entry pe ON pe.id = af.package_entry_id
                   JOIN package p        ON p.id = pe.package_id
                  WHERE a.id = ?1 AND a.deleted_at IS NULL
                    AND af.workspace_rel IS NULL
                    AND pe.tar_offset IS NOT NULL
                    AND pe.size_bytes IS NOT NULL",
                params![asset_id],
                |r| {
                    Ok(InPackEntry {
                        package_path: r.get(0)?,
                        guid: r.get(1)?,
                        offset: r.get(2)?,
                        size: r.get(3)?,
                        ext: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    })
                },
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("in_pack_entry: {e}")))
    }

    /// The archive entry a pack member came from, **extracted or not** — what a Level 1 import
    /// reads the member's `asset.meta` from, so its GUID travels with the copy (ADR-0040). The
    /// entry is the file's own locator, else the pack's entry under the asset's GUID (an
    /// extracted member's file may carry no locator). `None` for anything not from a pack, or an
    /// entry with nothing to seek to.
    pub fn pack_entry_locator(&self, asset_id: i64) -> Result<Option<InPackEntry>> {
        self.conn
            .query_row(
                "SELECT p.package_path, pe.guid, pe.tar_offset, pe.size_bytes, af.ext
                   FROM asset a
                   JOIN asset_file af    ON af.id = a.primary_file_id
                   JOIN package_entry pe ON pe.id = COALESCE(
                          af.package_entry_id,
                          (SELECT e.id FROM package_entry e
                            WHERE e.package_id = a.package_id AND e.guid = a.unity_guid))
                   JOIN package p        ON p.id = pe.package_id
                  WHERE a.id = ?1 AND a.deleted_at IS NULL
                    AND pe.tar_offset IS NOT NULL
                    AND pe.size_bytes IS NOT NULL",
                params![asset_id],
                |r| {
                    Ok(InPackEntry {
                        package_path: r.get(0)?,
                        guid: r.get(1)?,
                        offset: r.get(2)?,
                        size: r.get(3)?,
                        ext: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    })
                },
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("pack_entry_locator: {e}")))
    }

    /// Where an **in-pack** asset lives inside its archive: `(pathname, package_path)` —
    /// the `Assets/…` path the pack declared for it, and the `.unitypackage` holding it
    /// (UI-SPEC §13.9).
    ///
    /// `None` for anything on disk or in the workspace. That is the point of the row: an in-pack
    /// asset has no file to reveal in Explorer, so "where is this?" has no answer anywhere else —
    /// and on this library 5,963 of 7,691 assets are in that state.
    pub fn in_pack_location(&self, asset_id: i64) -> Result<Option<(String, String)>> {
        self.conn
            .query_row(
                "SELECT pe.pathname, p.package_path
                   FROM asset_file af
                   JOIN package_entry pe ON pe.id = af.package_entry_id
                   JOIN package p        ON p.id = pe.package_id
                   JOIN asset a          ON a.primary_file_id = af.id
                  WHERE a.id = ?1 AND af.workspace_rel IS NULL",
                params![asset_id],
                |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
            .map(|row| row.and_then(|(name, pack)| name.map(|n| (n, pack))))
            .map_err(|e| CoreError::Catalog(format!("in_pack_location: {e}")))
    }

    /// The licence that actually applies to an asset: its own override, else its pack's
    /// (DATA-MODEL §9). Returns `(license, license_url)`; `None` when neither states one.
    ///
    /// The two fall back **independently**: a pack states the EULA and its URL, an asset can
    /// override the licence without knowing a URL, and pairing that asset's licence with the
    /// pack's URL would cite the wrong document.
    pub fn effective_license(&self, asset_id: i64) -> Result<Option<(String, Option<String>)>> {
        self.conn
            .query_row(
                "SELECT COALESCE(a.license, p.license), COALESCE(a.license_url, p.license_url)
                   FROM asset a
                   LEFT JOIN package p ON p.id = a.package_id
                  WHERE a.id = ?1",
                params![asset_id],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                    ))
                },
            )
            .optional()
            .map(|row| row.and_then(|(lic, url)| lic.map(|l| (l, url))))
            .map_err(|e| CoreError::Catalog(format!("effective_license: {e}")))
    }

    /// Record which render pipeline a pack targets (DATA-MODEL §12), harvested from what the
    /// pack names — see `lodestash_ingest::pipeline`.
    ///
    /// Same "set only if we learned something" rule as [`Catalog::set_package_metadata`]: `None`
    /// means the harvest could not tell, which must not erase an answer an earlier pass found.
    pub fn set_package_pipeline(&self, package_id: i64, pipeline: Option<&str>) -> Result<()> {
        self.conn
            .execute(
                "UPDATE package SET pipeline = COALESCE(?2, pipeline) WHERE id = ?1",
                params![package_id, pipeline],
            )
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("set_package_pipeline: {e}")))
    }

    /// For every material that resolves a `uses_texture` edge, the **absolute path** of the
    /// texture to paint on its preview sphere (DATA-MODEL §10 → UI-SPEC §13.1).
    ///
    /// A material with several textures gets its lowest-id one: the albedo is what a shader ball
    /// should show, and in a Unity `.mat` the albedo binding is written before the normal and
    /// emissive maps, so insertion order is a better guess than any name heuristic.
    /// Package-extracted textures are skipped — they live in the workspace, not under a source
    /// root, and the caller would need the workspace path to resolve them.
    pub fn material_albedo_paths(&self) -> Result<std::collections::HashMap<i64, String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT r.from_asset_id, MIN(r.id), s.root_path || '/' || af.rel_path
                   FROM asset_relationship r
                   JOIN asset m          ON m.id = r.from_asset_id AND m.deleted_at IS NULL
                   JOIN asset t          ON t.id = r.to_asset_id   AND t.deleted_at IS NULL
                   JOIN asset_file af    ON af.id = t.primary_file_id AND af.missing = 0
                                        AND af.workspace_rel IS NULL
                   JOIN import_source s  ON s.id = t.source_id
                  WHERE r.kind = 'uses_texture' AND r.to_asset_id IS NOT NULL
                  GROUP BY r.from_asset_id",
            )
            .map_err(|e| CoreError::Catalog(format!("albedo prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(2)?)))
            .map_err(|e| CoreError::Catalog(format!("albedo query: {e}")))?;
        rows.collect::<std::result::Result<std::collections::HashMap<_, _>, _>>()
            .map_err(|e| CoreError::Catalog(format!("albedo row: {e}")))
    }

    /// Every live asset's tags in one query, keyed by asset id — what the grid needs to draw
    /// chips and filter on a trait without a query per row.
    ///
    /// ponytail: whole-library read, refreshed per catalog sync like the dependency edge sets. At
    /// ~10 tags per asset that is tens of thousands of small rows, which SQLite hands over in
    /// milliseconds; page it if a library ever makes that false.
    pub fn all_asset_tags(&self) -> Result<std::collections::HashMap<i64, Vec<TagAssignment>>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT at.asset_id, COALESCE(t.namespace, 'free'), t.name, at.confidence
                   FROM asset_tag at
                   JOIN tag t   ON t.id = at.tag_id
                   JOIN asset a ON a.id = at.asset_id AND a.deleted_at IS NULL
                  ORDER BY at.asset_id, t.namespace, t.name",
            )
            .map_err(|e| CoreError::Catalog(format!("all tags prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    TagAssignment {
                        namespace: r.get(1)?,
                        value: r.get(2)?,
                        confidence: r.get(3)?,
                    },
                ))
            })
            .map_err(|e| CoreError::Catalog(format!("all tags query: {e}")))?;
        let mut out: std::collections::HashMap<i64, Vec<TagAssignment>> =
            std::collections::HashMap::new();
        for row in rows {
            let (id, tag) = row.map_err(|e| CoreError::Catalog(format!("all tags row: {e}")))?;
            out.entry(id).or_default().push(tag);
        }
        Ok(out)
    }

    /// Tag vocabulary with usage counts, most-used first — the Filters TRAIT chips and the Traits
    /// screen. Returns `(namespace, value, asset count)`.
    pub fn tag_usage(&self, limit: usize) -> Result<Vec<(String, String, i64)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT COALESCE(t.namespace, 'free'), t.name, COUNT(DISTINCT at.asset_id) n
                   FROM tag t
                   JOIN asset_tag at ON at.tag_id = t.id
                   JOIN asset a      ON a.id = at.asset_id AND a.deleted_at IS NULL
                  GROUP BY t.id
                  ORDER BY n DESC, t.name
                  LIMIT ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("tag usage prep: {e}")))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map_err(|e| CoreError::Catalog(format!("tag usage query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("tag usage row: {e}")))
    }

    /// The whole tagging vocabulary for the Traits screen (UI-SPEC §9). Every `tag` with its live
    /// usage count and Trait-Library fields, traits first. A trait with no assignments yet (freshly
    /// created) still lists, so the LEFT JOINs keep it; deleted assets never count.
    ///
    /// **All three counts are per asset, and the split never exceeds the usage it splits.**
    /// `asset_tag` is keyed on `(asset_id, tag_id, source)`, so one asset can hold one tag from
    /// two provenances — set by hand, then proposed again by the AI. Summing rows made
    /// `manual + ai` exceed `usage_count` on exactly that asset. Manual wins the tie: a tag a
    /// person set is not an AI tag because the AI later agreed with them.
    pub fn list_vocabulary(&self) -> Result<Vec<VocabTrait>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT t.id, COALESCE(t.namespace, 'free'), t.name,
                        COUNT(DISTINCT CASE WHEN a.id IS NOT NULL THEN at.asset_id END) AS n,
                        COUNT(DISTINCT CASE WHEN at.source='manual' AND a.id IS NOT NULL
                                            THEN at.asset_id END),
                        COUNT(DISTINCT CASE WHEN (at.source = 'ai' OR at.source LIKE 'ai:%') AND a.id IS NOT NULL
                                             AND NOT EXISTS (SELECT 1 FROM asset_tag m
                                                              WHERE m.asset_id = at.asset_id
                                                                AND m.tag_id   = at.tag_id
                                                                AND m.source   = 'manual')
                                            THEN at.asset_id END),
                        t.is_trait, t.scope, t.usage_note, t.teach, t.color, t.icon
                   FROM tag t
                   LEFT JOIN asset_tag at ON at.tag_id = t.id
                   LEFT JOIN asset a      ON a.id = at.asset_id AND a.deleted_at IS NULL
                  GROUP BY t.id
                  ORDER BY t.is_trait DESC, n DESC, t.name",
            )
            .map_err(|e| CoreError::Catalog(format!("vocab prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(VocabTrait {
                    id: r.get(0)?,
                    namespace: r.get(1)?,
                    value: r.get(2)?,
                    usage_count: r.get(3)?,
                    manual_count: r.get(4)?,
                    ai_count: r.get(5)?,
                    is_trait: r.get::<_, i64>(6)? != 0,
                    scope: r.get(7)?,
                    usage_note: r.get(8)?,
                    teach: r.get::<_, i64>(9)? != 0,
                    color: r.get(10)?,
                    icon: r.get(11)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("vocab query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("vocab row: {e}")))
    }

    /// Teaching vocabulary fed to the identifier (AI-PIPELINE §6): the traits a user has marked
    /// `teach=1`, as `(namespace, value, scope, usage_note)`. `scope` is a `media_type` code or
    /// `None` for any modality; a paused trait (`teach=0`) is excluded but keeps its tags.
    pub fn teaching_traits(&self) -> Result<Vec<TeachRow>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT COALESCE(t.namespace, 'free'), t.name, t.scope, t.usage_note
                   FROM tag t
                  WHERE t.is_trait = 1 AND t.teach = 1
                  ORDER BY t.namespace, t.name",
            )
            .map_err(|e| CoreError::Catalog(format!("teach prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .map_err(|e| CoreError::Catalog(format!("teach query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("teach row: {e}")))
    }

    /// Create or promote a trait (UI-SPEC §9 NEW TRAIT + PROMOTE). Upserts the `tag` row by its
    /// namespaced `norm_name` and flags it a first-class trait; an existing tag (already in use on
    /// assets) keeps its assignments and simply gains trait status. Returns the tag id.
    pub fn upsert_trait(
        &self,
        namespace: &str,
        value: &str,
        scope: Option<&str>,
        usage_note: Option<&str>,
        teach: bool,
    ) -> Result<i64> {
        let Some((norm, display)) = normalize_tag(namespace, value) else {
            return Err(CoreError::Catalog("empty trait name".into()));
        };
        self.conn
            .execute(
                "INSERT INTO tag (name, norm_name, namespace, is_trait, scope, usage_note, teach)
                 VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6)
                 ON CONFLICT(norm_name) DO UPDATE SET
                    is_trait = 1, scope = ?4, usage_note = ?5, teach = ?6",
                params![display, norm, namespace, scope, usage_note, teach as i64],
            )
            .map_err(|e| CoreError::Catalog(format!("upsert_trait: {e}")))?;
        self.conn
            .query_row(
                "SELECT id FROM tag WHERE norm_name = ?1",
                params![norm],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("upsert_trait id: {e}")))
    }

    /// Demote a trait back to a plain tag (UI-SPEC §9 delete: *"existing tags on assets are kept"*).
    /// Clears every Trait-Library field but never touches `asset_tag`, so the vocabulary term and
    /// its assignments survive — only its first-class status and teaching are removed.
    pub fn unpromote_trait(&self, tag_id: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE tag SET is_trait = 0, teach = 0, scope = NULL, usage_note = NULL,
                                color = NULL, icon = NULL
                 WHERE id = ?1",
                params![tag_id],
            )
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("unpromote_trait: {e}")))
    }

    /// Toggle a trait's teaching flag (UI-SPEC §9 ✦ teaching / ⏸ paused).
    pub fn set_trait_teach(&self, tag_id: i64, teach: bool) -> Result<()> {
        self.conn
            .execute(
                "UPDATE tag SET teach = ?2 WHERE id = ?1 AND is_trait = 1",
                params![tag_id, teach as i64],
            )
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("set_trait_teach: {e}")))
    }

    /// Set a trait's chip style (UI-SPEC §9 ✎ style — 6-colour palette + glyph). `None` clears.
    pub fn set_trait_style(
        &self,
        tag_id: i64,
        color: Option<&str>,
        icon: Option<&str>,
    ) -> Result<()> {
        // `tag.color` is later interpolated into a CSS `var()` on the card — a hand-edited
        // payload could smuggle arbitrary CSS through it, so the server accepts only the six
        // palette tokens the UI offers (TraitsScreen's swatches) or a strict `#RRGGBB` hex
        // (the legacy egui build sends hex; it degrades to the default chip in the Svelte
        // render, where `var(#rrggbb)` is inert). Anything else is a reject, not a storage.
        const TRAIT_COLOR_TOKENS: &[&str] = &[
            "--ls-type-model",
            "--ls-type-sound",
            "--ls-type-image",
            "--ls-type-material",
            "--ls-type-sprite",
            "--ls-type-font",
        ];
        let valid = |c: &str| {
            TRAIT_COLOR_TOKENS.contains(&c)
                || (c.len() == 7
                    && c.starts_with('#')
                    && c[1..].chars().all(|ch| ch.is_ascii_hexdigit()))
        };
        if let Some(c) = color {
            if !valid(c) {
                return Err(CoreError::Catalog(format!(
                    "set_trait_style: unknown colour token {c:?} — the six-swatch palette or #RRGGBB is the contract"
                )));
            }
        }
        self.conn
            .execute(
                "UPDATE tag SET color = ?2, icon = ?3 WHERE id = ?1 AND is_trait = 1",
                params![tag_id, color, icon],
            )
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("set_trait_style: {e}")))
    }

    /// Assets still awaiting the **generic** tag stage (`tags_dirty`). Same job shape and path
    /// rules as the other queues.
    ///
    /// **Audio is not in it** (review B5). A clip's tags come from the audio stage
    /// ([`Self::audio_assets_needing_tags`]), and one flag serves both stages: while audio sat in
    /// this queue, whichever tagger ran first — one that reads file names, or a vision model that
    /// answers "nothing" for a sound — finished the clip, and the audio stage then found nothing
    /// queued. A clip no audio model has tagged stays queued until one does.
    pub fn assets_needing_tags(&self, limit: usize) -> Result<Vec<VisualEmbedJob>> {
        self.assets_needing_tags_within(limit, &AppraiseScope::All)
    }

    /// The generic tag queue within `scope`.
    ///
    /// `identify_asset(ids)` needs the scope. Without it the op flagged the requested assets and
    /// then ran a generic bounded pass, which takes the front of the *global* queue — 8,155 rows
    /// deep on the reference library, ordered by the appraise focus — so the three assets an agent
    /// asked about were nowhere near it and came back untouched while the call reported success.
    pub fn assets_needing_tags_within(
        &self,
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        self.stage_queue(StageKey::Tags, &[], limit, scope)
    }

    /// Both sides of an asset's dependency graph for the inspector's LINKED FILES panel
    /// (UI-SPEC §13.6): what it uses (outbound) and what uses it (inbound). Unresolved outbound
    /// refs are included — a link the library can't satisfy is exactly what the panel must show.
    pub fn related_assets(&self, asset_id: i64) -> Result<Vec<RelatedAsset>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT 1, r.kind, r.state, r.declared_path, t.id, t.name, mt.code, r.id,
                        CASE WHEN t.id IS NULL THEN NULL
                             WHEN t.package_id IS NOT NULL
                              AND t.package_id = (SELECT package_id FROM asset WHERE id = ?1)
                             THEN 1 ELSE 0 END, r.source
                   FROM asset_relationship r
                   LEFT JOIN asset t      ON t.id = r.to_asset_id AND t.deleted_at IS NULL
                   LEFT JOIN media_type mt ON mt.id = t.media_type_id
                  WHERE r.from_asset_id = ?1
                 UNION ALL
                 SELECT 0, r.kind, r.state, r.declared_path, f.id, f.name, mt.code, r.id,
                        CASE WHEN f.package_id IS NOT NULL
                              AND f.package_id = (SELECT package_id FROM asset WHERE id = ?1)
                             THEN 1 ELSE 0 END, r.source
                   FROM asset_relationship r
                   JOIN asset f           ON f.id = r.from_asset_id AND f.deleted_at IS NULL
                   LEFT JOIN media_type mt ON mt.id = f.media_type_id
                  WHERE r.to_asset_id = ?1
                  ORDER BY 1 DESC, 6",
            )
            .map_err(|e| CoreError::Catalog(format!("related prep: {e}")))?;
        let rows = stmt
            .query_map(params![asset_id], |r| {
                Ok(RelatedAsset {
                    outbound: r.get::<_, i64>(0)? == 1,
                    kind: r.get(1)?,
                    state: r.get(2)?,
                    declared_path: r.get(3)?,
                    asset_id: r.get(4)?,
                    name: r.get(5)?,
                    media_code: r.get(6)?,
                    edge_id: r.get(7)?,
                    same_pack: r.get::<_, Option<i64>>(8)?.map(|n| n == 1),
                    source: r.get(9)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("related query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("related row: {e}")))
    }

    /// Mark a pack's extracted bytes as worth keeping (M23). See the migration for why this is
    /// not `pinned`.
    pub fn set_package_keep_cached(&self, package_id: i64, keep: bool) -> Result<()> {
        self.conn
            .execute(
                "UPDATE package SET keep_cached = ?2 WHERE id = ?1",
                params![package_id, keep as i64],
            )
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("set_package_keep_cached: {e}")))
    }

    /// Every `workspace_rel` an asset row resolves through — the set the workspace sweep must
    /// not touch.
    ///
    /// **Trashed rows count.** A trashed asset is recoverable (DATA-MODEL §8), so its bytes are
    /// not garbage — and when the pack's archive has gone they are the only copy. (The query
    /// used to carry `deleted_at IS NULL`, which made the sweep delete exactly those.) Returned
    /// as the stored relative paths; the caller resolves them against its workspace dir.
    pub fn referenced_workspace_paths(&self) -> Result<std::collections::HashSet<String>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT af.workspace_rel
                   FROM asset_file af
                  WHERE af.workspace_rel IS NOT NULL",
            )
            .map_err(|e| CoreError::Catalog(format!("workspace refs prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| CoreError::Catalog(format!("workspace refs query: {e}")))?;
        rows.collect::<std::result::Result<std::collections::HashSet<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("workspace refs row: {e}")))
    }

    /// Packs holding extracted bytes, for the Settings storage list and the sweep: id, name,
    /// archive path, whether the user marked it kept, and how many workspace files it holds.
    ///
    /// Ordered by file count descending — "what is costing me the most" is the question this list
    /// exists to answer.
    pub fn workspace_packs(&self) -> Result<Vec<WorkspacePack>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT p.id, p.name, p.package_path, p.keep_cached, COUNT(af.id)
                   FROM package p
                   JOIN asset a       ON a.package_id = p.id AND a.deleted_at IS NULL
                   JOIN asset_file af ON af.asset_id = a.id AND af.workspace_rel IS NOT NULL
                  GROUP BY p.id
                  ORDER BY COUNT(af.id) DESC, p.name",
            )
            .map_err(|e| CoreError::Catalog(format!("workspace packs prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(WorkspacePack {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    package_path: r.get(2)?,
                    keep_cached: r.get::<_, i64>(3)? == 1,
                    files: r.get::<_, i64>(4)? as usize,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("workspace packs query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("workspace packs row: {e}")))
    }

    /// How many of a pack's recorded entries a candidate archive still accounts for, by GUID —
    /// the evidence behind §15's **Retarget…** (mirrors `relink_preview` for a moved source root).
    ///
    /// Returns `(matched, total)`. A low match is **not** an error: a publisher updating a pack
    /// legitimately reshuffles GUIDs, so the count is shown and the user decides.
    pub fn retarget_match(
        &self,
        package_id: i64,
        candidate_guids: &[String],
    ) -> Result<(usize, usize)> {
        let total: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM package_entry WHERE package_id = ?1",
                params![package_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("retarget total: {e}")))?;
        if total == 0 || candidate_guids.is_empty() {
            return Ok((0, total as usize));
        }
        let have: std::collections::HashSet<&str> =
            candidate_guids.iter().map(String::as_str).collect();
        let mut stmt = self
            .conn
            .prepare("SELECT guid FROM package_entry WHERE package_id = ?1")
            .map_err(|e| CoreError::Catalog(format!("retarget guids prep: {e}")))?;
        let rows = stmt
            .query_map(params![package_id], |r| r.get::<_, String>(0))
            .map_err(|e| CoreError::Catalog(format!("retarget guids query: {e}")))?;
        let mut matched = 0usize;
        for g in rows {
            let g = g.map_err(|e| CoreError::Catalog(format!("retarget guid row: {e}")))?;
            if have.contains(g.as_str()) {
                matched += 1;
            }
        }
        Ok((matched, total as usize))
    }

    /// Point a pack at a different archive on disk (§15 Retarget…). Only `package_path` moves —
    /// every asset, entry locator and extracted byte stays exactly where it is, because what the
    /// rows describe has not changed, only where the bytes can be re-read from.
    pub fn retarget_package(&self, package_id: i64, new_path: &str) -> Result<()> {
        self.conn
            .execute(
                "UPDATE package SET package_path = ?2 WHERE id = ?1",
                params![package_id, new_path],
            )
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("retarget_package: {e}")))
    }

    /// Mute a dependency edge — UI-SPEC §13.6's **⊘ Ignore link**.
    ///
    /// The row is kept, not deleted, for two reasons: a deleted edge is re-derived from the file
    /// on the next dependency scan (`record_dependencies` replaces a harvest wholesale), and the
    /// panel needs somewhere to offer **restore** — an ignore with no way back is a one-way door
    /// over a parse result the user may have misread. `to_asset_id` is cleared so a muted edge
    /// stops counting as a dependency anywhere else (export closure, the LINKS filter).
    pub fn ignore_relationship(&self, edge_id: i64) -> Result<bool> {
        self.conn
            .execute(
                "UPDATE asset_relationship SET state = 'ignored', to_asset_id = NULL
                  WHERE id = ?1 AND state <> 'ignored'",
                params![edge_id],
            )
            .map(|n| n > 0)
            .map_err(|e| CoreError::Catalog(format!("ignore_relationship: {e}")))
    }

    /// Undo an ⊘ Ignore. Back to `missing`, then the ordinary late-binding pass
    /// ([`Self::resolve_pending_relationships`]) re-resolves it if the target is catalogued —
    /// so restoring never has to guess what the edge pointed at.
    pub fn restore_relationship(&self, edge_id: i64) -> Result<bool> {
        let changed = self
            .conn
            .execute(
                "UPDATE asset_relationship SET state = 'missing'
                  WHERE id = ?1 AND state = 'ignored'",
                params![edge_id],
            )
            .map_err(|e| CoreError::Catalog(format!("restore_relationship: {e}")))?;
        if changed > 0 {
            self.resolve_pending_relationships()?;
        }
        Ok(changed > 0)
    }

    /// The two id sets behind the `has_dependencies` / `has_dependents` filter chips
    /// (DATA-MODEL §10): assets with at least one outbound edge, and assets something points at.
    /// Read once per catalog sync — cheaper than a per-row `EXISTS` while filtering the grid.
    pub fn assets_with_edges(&self) -> Result<(Vec<i64>, Vec<i64>)> {
        let collect = |sql: &str| -> Result<Vec<i64>> {
            let mut stmt = self
                .conn
                .prepare(sql)
                .map_err(|e| CoreError::Catalog(format!("edge set prep: {e}")))?;
            let rows = stmt
                .query_map([], |r| r.get(0))
                .map_err(|e| CoreError::Catalog(format!("edge set query: {e}")))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| CoreError::Catalog(format!("edge set row: {e}")))
        };
        let has_deps = collect(
            "SELECT DISTINCT from_asset_id FROM asset_relationship WHERE to_asset_id IS NOT NULL",
        )?;
        let has_dependents = collect(
            "SELECT DISTINCT to_asset_id FROM asset_relationship WHERE to_asset_id IS NOT NULL",
        )?;
        Ok((has_deps, has_dependents))
    }

    /// Every asset reachable from `seeds` over resolved dependency edges, seeds included
    /// (DATA-MODEL §10; ENGINE-API §4 "export with dependencies"). Unresolved (`missing`) edges
    /// point at nothing in the library, so they contribute nothing to a copy.
    ///
    /// The recursive `UNION` dedupes, which is also what terminates on a reference cycle
    /// (material ↔ material is legal in Unity).
    pub fn dependency_closure(&self, seeds: &[i64]) -> Result<Vec<i64>> {
        if seeds.is_empty() {
            return Ok(Vec::new());
        }
        // seeds are i64s the caller already holds — safe to inline (rusqlite has no array binds).
        let seed_list = seeds
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("),(");
        let sql = format!(
            "WITH RECURSIVE closure(id) AS (
                 VALUES ({seed_list})
                 UNION
                 SELECT r.to_asset_id FROM asset_relationship r
                   JOIN closure c ON r.from_asset_id = c.id
                  WHERE r.to_asset_id IS NOT NULL
             )
             SELECT c.id FROM closure c
               JOIN asset a ON a.id = c.id
              WHERE a.deleted_at IS NULL
              ORDER BY c.id"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("closure prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("closure query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("closure row: {e}")))
    }

    /// Late-bind the edges whose target has since been catalogued. One statement, run after every
    /// dependency drain — cheaper than re-parsing the referencing files, and the reason a
    /// `missing` edge is recorded rather than dropped. Returns how many edges resolved.
    pub fn resolve_pending_relationships(&self) -> Result<usize> {
        self.conn
            .execute(
                "UPDATE asset_relationship
                    SET to_asset_id = (SELECT id FROM asset
                                        WHERE unity_guid = asset_relationship.declared_path
                                          AND deleted_at IS NULL),
                        state = 'resolved'
                  WHERE to_asset_id IS NULL
                    AND state <> 'ignored'
                    AND EXISTS (SELECT 1 FROM asset
                                 WHERE unity_guid = asset_relationship.declared_path
                                   AND deleted_at IS NULL)",
                [],
            )
            .map_err(|e| CoreError::Catalog(format!("resolve pending: {e}")))
    }

    /// Store measured facets and clear the dirty flag. Every field `None` is a measurement too —
    /// a file with nothing to measure. A file that could **not** be measured is not stored here
    /// at all: its stage records a failure instead ([`Self::record_stage_failure`], ADR-0028).
    pub fn set_metrics(&self, asset_id: i64, m: AssetMetrics) -> Result<()> {
        self.set_measured(asset_id, m, &AssetFacts::default())
    }

    /// [`Self::set_metrics`] with the M35 facets: everything one measurement of the file found.
    /// Stamps the asset as measured under [`METRICS_VERSION`], so it is not measured again until
    /// its bytes change or a later build measures more.
    pub fn set_measured(&self, asset_id: i64, m: AssetMetrics, facts: &AssetFacts) -> Result<()> {
        self.conn
            .execute(
                "UPDATE asset SET tri_count = ?2, width_px = ?3, height_px = ?4,
                                  duration_ms = ?5, material_count = ?6, sample_rate_hz = ?7,
                                  channels = ?8, pixel_format = ?9,
                                  metrics_version = ?10, metrics_dirty = 0,
                                  bone_count = ?11, color_space = ?12
                 WHERE id = ?1",
                params![
                    asset_id,
                    m.tri_count,
                    m.width_px,
                    m.height_px,
                    m.duration_ms,
                    facts.material_count,
                    facts.sample_rate_hz,
                    facts.channels,
                    facts.pixel_format,
                    METRICS_VERSION,
                    facts.bone_count,
                    facts.color_space
                ],
            )
            .map_err(|e| CoreError::Catalog(format!("set_metrics: {e}")))?;
        self.clear_stage_failure(asset_id, StageKey::Metrics)?;
        Ok(())
    }

    /// Assets measured before this build's facets existed (`metrics_version` behind, flag
    /// clear), whose file is on this machine — the **re-measure** queue (M35).
    ///
    /// Apart from the metrics queue on purpose. That one is work owed: a kick runs it. This one
    /// is catching up after an upgrade, and only the idle lane drains it — pressing Identify
    /// must not spend its time re-reading a library that was already measured. Only the media
    /// types a newer facet applies to are listed ([`REMEASURE_MEDIA`]: a sound measured for M35
    /// is not read again for M39's bones and colour space), and never an asset still inside its
    /// package:
    /// pulling every payload out of every archive again to fill a stat is the cost review B3
    /// was about. Such an asset joins when its pack is extracted. A re-measure that fails is a
    /// `metrics` failure like any other, and leaves this queue the same way.
    pub fn assets_needing_remeasure_within(
        &self,
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        // Behind a version whose facets apply to its media type.
        let behind = REMEASURE_MEDIA
            .iter()
            .map(|(version, media)| {
                format!("(a.metrics_version < {version} AND mt.code IN ({media}))")
            })
            .collect::<Vec<_>>()
            .join(" OR ");
        self.queue(
            StageKey::Metrics,
            &format!(
                "a.metrics_dirty = 0 AND ({behind})
                 AND (af.package_entry_id IS NULL OR af.workspace_rel IS NOT NULL)"
            ),
            &[],
            limit,
            scope,
        )
    }

    /// Store the primary file's perceptual hash (dHash, DATA-MODEL §5) — the near-duplicate key.
    /// Hex-encoded 64 bits; `None` clears it (e.g. the file changed and re-decoding failed).
    pub fn set_perceptual_hash(&self, asset_id: i64, hash: Option<[u8; 8]>) -> Result<()> {
        let hex = hash.map(|h| h.iter().map(|b| format!("{b:02x}")).collect::<String>());
        self.conn
            .execute(
                "UPDATE asset_file SET perceptual_hash = ?2
                 WHERE id = (SELECT primary_file_id FROM asset WHERE id = ?1)",
                params![asset_id, hex],
            )
            .map_err(|e| CoreError::Catalog(format!("perceptual hash: {e}")))?;
        Ok(())
    }

    /// All perceptual hashes, keyed by asset id (DATA-MODEL §5) — the near-duplicate review reads
    /// these once per library load, like every other facet.
    pub fn perceptual_hashes(&self) -> Result<std::collections::HashMap<i64, [u8; 8]>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT a.id, af.perceptual_hash
                 FROM asset a JOIN asset_file af ON af.id = a.primary_file_id
                 WHERE af.perceptual_hash IS NOT NULL",
            )
            .map_err(|e| CoreError::Catalog(format!("phash prep: {e}")))?;
        let mapped = stmt
            .query_map([], |r| {
                let hex: String = r.get(1)?;
                Ok((r.get(0)?, parse_perceptual_hash(&hex)))
            })
            .map_err(|e| CoreError::Catalog(format!("phash query: {e}")))?;
        mapped
            .collect::<std::result::Result<_, _>>()
            .map_err(|e| CoreError::Catalog(format!("phash row: {e}")))
    }

    /// The catalog's last-known (size, mtime) per loose-file rel_path for one source root — the
    /// crawl's incremental diff (`crawler::needs_rehash`, DATA-MODEL §6). The writer uses this
    /// for watch-rescans and the desktop for re-adding a folder: unchanged files skip BLAKE3.
    ///
    /// Trashed files are included: they are on disk and in the catalog, and the watch rescan
    /// compares this map with the crawl to decide whether anything changed — leaving them out
    /// would make every rescan of a source with anything in the Trash look like a change. (A
    /// `status != 'trashed'` filter here never matched anything: trash is `deleted_at`.)
    pub fn known_sizes_for_source(
        &self,
        root: &str,
    ) -> Result<std::collections::HashMap<String, (u64, i64)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT af.rel_path, af.size_bytes, af.mtime
                 FROM asset_file af
                 JOIN asset a ON a.id = af.asset_id
                 JOIN import_source s ON s.id = a.source_id
                 WHERE s.root_path = ?1 AND a.package_id IS NULL",
            )
            .map_err(|e| CoreError::Catalog(format!("known sizes prep: {e}")))?;
        let mapped = stmt
            .query_map(params![root], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (r.get::<_, i64>(1)? as u64, r.get::<_, i64>(2)?),
                ))
            })
            .map_err(|e| CoreError::Catalog(format!("known sizes query: {e}")))?;
        mapped
            .collect::<std::result::Result<_, _>>()
            .map_err(|e| CoreError::Catalog(format!("known sizes row: {e}")))
    }

    /// Store an asset's traced vector preview (M15). `source_key` is the mesh cache key it was
    /// generated from, so a later scan can tell a stale preview from a current one without
    /// re-rendering. Replaces any existing row — one preview per asset, always the current one.
    pub fn set_vector_preview(
        &self,
        asset_id: i64,
        svg: &str,
        view_count: i64,
        source_key: &str,
    ) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO asset_preview (asset_id, svg, view_count, source_key, generated_at)
                 VALUES (?1, ?2, ?3, ?4, datetime('now'))
                 ON CONFLICT(asset_id) DO UPDATE SET
                     svg = excluded.svg,
                     view_count = excluded.view_count,
                     source_key = excluded.source_key,
                     generated_at = excluded.generated_at",
                params![asset_id, svg.as_bytes(), view_count, source_key],
            )
            .map_err(|e| CoreError::Catalog(format!("set_vector_preview: {e}")))?;
        self.clear_stage_failure(asset_id, StageKey::Preview)?;
        Ok(())
    }

    /// An asset's vector preview and the key it was generated from. `None` when there is none.
    pub fn vector_preview(&self, asset_id: i64) -> Result<Option<(String, String)>> {
        self.conn
            .query_row(
                "SELECT svg, source_key FROM asset_preview WHERE asset_id = ?1",
                params![asset_id],
                |r| {
                    let svg: Vec<u8> = r.get(0)?;
                    Ok((String::from_utf8_lossy(&svg).into_owned(), r.get(1)?))
                },
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("vector_preview: {e}")))
    }

    /// Whether `asset_id` already has a preview built from `source_key` — the skip check the drain
    /// runs before spending four CPU renders on a model nothing has changed about.
    pub fn has_current_preview(&self, asset_id: i64, source_key: &str) -> Result<bool> {
        Ok(self
            .vector_preview(asset_id)?
            .is_some_and(|(_, key)| key == source_key))
    }

    /// Models that have no stored vector preview yet.
    ///
    /// Preview generation used to ride inside the metrics drain, which visits only
    /// `metrics_dirty = 1` rows. That silently did nothing on any library indexed before previews
    /// existed: those assets were already metriced, so they were never revisited and never got a
    /// preview. This queue asks the question previews actually depend on — "is there a row in
    /// `asset_preview`?" — so a backlog drains once and stays drained.
    /// `attempted` is what this pass has already tried. A model whose preview generation *fails*
    /// writes no `asset_preview` row, so it stays in this queue; without the exclusion a drain
    /// would re-attempt the same broken batch on every iteration and never reach the models
    /// behind it. The caller adds every id it looks at, successful or not.
    ///
    /// It is a **set**, not the `a.id > cursor` this used to be: an id cursor only skips a failure
    /// while the queue is ordered by ascending id, and since D3b (UI-SPEC §3) the order is whatever
    /// the user is looking at. A cursor under a reordered queue silently returns nothing, which
    /// looks exactly like "the backlog is drained".
    ///
    /// **A model still inside its package is not in this queue** (review B3). Its bytes have no
    /// stable path to key a preview on, so the stage cannot give it one — and while it was listed
    /// here it never left: every pass pulled its payload out of the archive and then skipped it.
    /// It joins the queue when its pack is extracted and the file has a path of its own.
    pub fn assets_needing_preview(
        &self,
        attempted: &[i64],
        limit: usize,
    ) -> Result<Vec<VisualEmbedJob>> {
        self.assets_needing_preview_within(attempted, limit, &AppraiseScope::All)
    }

    /// The preview queue within `scope`.
    pub fn assets_needing_preview_within(
        &self,
        attempted: &[i64],
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        self.stage_queue(StageKey::Preview, attempted, limit, scope)
    }

    /// Every asset id carrying a stored preview.
    ///
    /// One query for the whole library rather than `vector_preview` per row: a grid deciding
    /// which cards can draw vector previews asks about thousands of assets at once, and the
    /// answer is a set of ids, not blobs — the blobs are fetched per card over `ls://`.
    pub fn assets_with_preview(&self) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT asset_id FROM asset_preview")
            .map_err(|e| CoreError::Catalog(format!("assets_with_preview: {e}")))?;
        let rows = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("assets_with_preview: {e}")))?;
        rows.collect::<std::result::Result<Vec<i64>, _>>()
            .map_err(|e| CoreError::Catalog(format!("assets_with_preview: {e}")))
    }

    /// Total bytes of stored previews — the catalog half of the footprint the Storage settings
    /// report, now that previews are rows rather than cache files.
    pub fn vector_preview_bytes(&self) -> Result<i64> {
        self.conn
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(svg)), 0) FROM asset_preview",
                [],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("vector_preview_bytes: {e}")))
    }

    /// Summaries for `ids`, in the order given (the agent planes rank first, then hydrate).
    /// Unknown or soft-deleted ids are dropped rather than erroring — a stale id from a client
    /// is a miss, not a fault.
    pub fn asset_summaries(&self, ids: &[i64]) -> Result<Vec<AssetSummaryRow>> {
        self.summaries_where(ids, "a.deleted_at IS NULL")
    }

    /// [`Self::asset_summaries`], removed assets (the Trash) included — what the UI's Trash screen
    /// and inspector read. A row whose file was deleted is in neither (ADR-0027).
    pub fn asset_summaries_with_trash(&self, ids: &[i64]) -> Result<Vec<AssetSummaryRow>> {
        self.summaries_where(ids, "a.file_deleted_at IS NULL")
    }

    fn summaries_where(&self, ids: &[i64], live: &str) -> Result<Vec<AssetSummaryRow>> {
        let mut found: HashMap<i64, AssetSummaryRow> = HashMap::new();
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT a.id, a.uuid, a.name, mt.code, af.ext, a.status,
                        COALESCE(af.size_bytes, 0),
                        a.package_id, p.name,
                        CASE WHEN af.workspace_rel IS NULL
                             THEN s.root_path || '/' || af.rel_path END,
                        af.workspace_rel,
                        a.tri_count, a.width_px, a.height_px, a.duration_ms, a.source_id,
                        a.material_count, a.sample_rate_hz, a.channels, a.pixel_format,
                        a.bone_count,
                        -- An extracted or in-pack picture has no `.meta` beside its file: its
                        -- colour space is its pack entry's, read off the archive (M40).
                        COALESCE(a.color_space,
                                 (SELECT pe.color_space FROM package_entry pe
                                   WHERE pe.id = af.package_entry_id),
                                 (SELECT pe.color_space FROM package_entry pe
                                   WHERE pe.package_id = a.package_id AND pe.guid = a.unity_guid))
                 FROM asset a

                 JOIN media_type mt    ON mt.id = a.media_type_id
                 JOIN import_source s  ON s.id = a.source_id
                 JOIN asset_file af    ON af.id = a.primary_file_id
                 LEFT JOIN package p   ON p.id = a.package_id
                 WHERE a.id = ?1 AND {live}"
            ))
            .map_err(|e| CoreError::Catalog(format!("summary prep: {e}")))?;
        for id in ids {
            let row = stmt
                .query_row(params![id], |r| {
                    Ok(AssetSummaryRow {
                        id: r.get(0)?,
                        uuid: r.get(1)?,
                        name: r.get(2)?,
                        media_type: r.get(3)?,
                        format: r.get(4)?,
                        status: r.get(5)?,
                        size_bytes: r.get(6)?,
                        package_id: r.get(7)?,
                        package_name: r.get(8)?,
                        disk_path: r.get(9)?,
                        workspace_rel: r.get(10)?,
                        metrics: AssetMetrics::from_row(r, 11)?,
                        facts: AssetFacts {
                            material_count: r.get(16)?,
                            sample_rate_hz: r.get(17)?,
                            channels: r.get(18)?,
                            pixel_format: r.get(19)?,
                            bone_count: r.get(20)?,
                            color_space: r.get(21)?,
                        },
                        tags: Vec::new(),
                        source_id: r.get(15)?,
                    })
                })
                .optional()
                .map_err(|e| CoreError::Catalog(format!("summary query: {e}")))?;
            if let Some(mut row) = row {
                // One small query per row rather than a join: `tags_for_asset` already
                // exists and the caller has just ranked these ids, so the set is a page,
                // not the library. Tag read failure is not summary failure.
                row.tags = self.tags_for_asset(row.id).unwrap_or_default();
                found.insert(row.id, row);
            }
        }
        Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
    }

    /// The most recently catalogued assets — what a search with no query returns, so a client
    /// that just connected sees something real instead of an empty list.
    pub fn recent_asset_ids(&self, limit: usize) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id FROM asset WHERE deleted_at IS NULL
                 ORDER BY updated_at DESC, id DESC LIMIT ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("recent prep: {e}")))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| r.get::<_, i64>(0))
            .map_err(|e| CoreError::Catalog(format!("recent query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("recent row: {e}")))
    }

    /// The asset's own embedding, if it has one: `(model_id, vector)`. "More like this" runs in
    /// whichever space the asset was encoded into — SigLIP for visuals, CLAP for audio — because
    /// the two are not comparable (IDENTIFICATION-AND-SEARCH §5.B). An asset with several rows
    /// yields the largest vector, which in practice is the visual one.
    pub fn embedding_of(&self, asset_id: i64) -> Result<Option<(String, Vec<f32>)>> {
        self.conn
            .query_row(
                "SELECT model_id, embedding FROM asset_embedding
                 WHERE asset_id = ?1 ORDER BY dim DESC LIMIT 1",
                params![asset_id],
                |r| {
                    let model_id: String = r.get(0)?;
                    let blob: Vec<u8> = r.get(1)?;
                    Ok((model_id, decode_vector(&blob)))
                },
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("embedding_of: {e}")))
    }

    /// The **current** vectors `model_id` holds for `ids`: those of assets whose `embedding_dirty`
    /// is clear — a vector the bytes have moved away from, or that is still to be made, is not
    /// returned, and neither is another model's. What a tag stage scores its zero-shot labels
    /// against instead of encoding the asset a second time (KANBAN R13, ADR-0043).
    pub fn current_vectors(&self, model_id: &str, ids: &[i64]) -> Result<HashMap<i64, Vec<f32>>> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT e.asset_id, e.embedding
                   FROM asset_embedding e
                   JOIN asset a ON a.id = e.asset_id
                  WHERE e.model_id = ?1 AND a.embedding_dirty = 0 AND e.asset_id IN ({list})"
            ))
            .map_err(|e| CoreError::Catalog(format!("current vectors prep: {e}")))?;
        let rows = stmt
            .query_map(params![model_id], |r| {
                let blob: Vec<u8> = r.get(1)?;
                Ok((r.get::<_, i64>(0)?, decode_vector(&blob)))
            })
            .map_err(|e| CoreError::Catalog(format!("current vectors: {e}")))?;
        rows.collect::<std::result::Result<HashMap<_, _>, _>>()
            .map_err(|e| CoreError::Catalog(format!("current vectors row: {e}")))
    }

    /// Where an asset's own file is recorded to be **now** — trashed or not, missing or not.
    /// `None` when there is no such asset.
    ///
    /// For the one caller that must not act on an older answer: Delete from disk resolves this on
    /// the writer, in the turn that deletes, and compares it with the path its caller confirmed
    /// (DATA-MODEL §9). The three cases are the ones the read model resolves a library row's
    /// path by (`lodestash_engine::read_sql::rows`), so the two agree whenever nothing has moved.
    pub fn file_location(&self, asset_id: i64) -> Result<Option<FileLocation>> {
        self.conn
            .query_row(
                "SELECT s.root_path, af.rel_path, af.workspace_rel, a.package_id IS NOT NULL
                   FROM asset a
                   JOIN import_source s ON s.id = a.source_id
                   JOIN asset_file af   ON af.id = a.primary_file_id
                  WHERE a.id = ?1",
                params![asset_id],
                |r| {
                    let (root_path, rel_path): (String, String) = (r.get(0)?, r.get(1)?);
                    let workspace_rel: Option<String> = r.get(2)?;
                    let packaged: bool = r.get(3)?;
                    Ok(match (packaged, workspace_rel) {
                        (false, _) => FileLocation::Source {
                            root_path,
                            rel_path,
                        },
                        (true, Some(workspace_rel)) => FileLocation::Workspace { workspace_rel },
                        (true, None) => FileLocation::InPack,
                    })
                },
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("file location: {e}")))
    }

    /// Every registered source root. The export sandbox refuses to write inside one — the
    /// library is read-only by invariant (README "non-destructive"), so a client must not be able
    /// to turn an export into a write into the user's own asset folders.
    pub fn source_roots(&self) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT root_path FROM import_source")
            .map_err(|e| CoreError::Catalog(format!("roots prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| CoreError::Catalog(format!("roots query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("roots row: {e}")))
    }

    /// Look up a `media_type.code`'s id (the pre-filter column the search paths take).
    pub fn media_type_id(&self, code: &str) -> Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT id FROM media_type WHERE code = ?1",
                params![code],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("media_type lookup: {e}")))
    }

    pub fn upsert_embedding(
        &mut self,
        asset_id: i64,
        model_id: &str,
        modality: &str,
        media_type_id: Option<i64>,
        source_id: Option<i64>,
        vector: &[f32],
    ) -> Result<()> {
        self.upsert_embeddings(
            model_id,
            &[EmbeddingRow {
                asset_id,
                modality,
                media_type_id,
                source_id,
                vector,
                retags: false,
            }],
        )
    }

    /// Store `rows` under `model_id` in **one** transaction: each asset's vector, its
    /// `embedding_dirty` cleared and its embed failure forgotten; the model's generation moves once.
    /// All or nothing — a failed row rolls the batch back, and every asset in it stays queued.
    ///
    /// One transaction per vector measured 0.12 ms each at 100k assets (KANBAN R10) — cheap, but
    /// a brisk idle slice stores 32 at a time, and every commit moved the generation the AI
    /// search's snapshot is keyed on.
    ///
    /// A row that [`EmbeddingRow::retags`] and replaces a different vector in its space — another
    /// vector of this model, or one of another model — raises the asset's `tags_dirty` in the same
    /// transaction: its zero-shot tags were read off the vector that is going (ADR-0043). A first
    /// vector, or the same one again, leaves the tags alone.
    ///
    /// **A vector of another model in the same space is replaced, not kept beside it** (KANBAN
    /// R15, ADR-0045): it is deleted in the same transaction, and its model's generation moves
    /// too, so no resident snapshot of the old model serves it. Until then it stays — "More like
    /// this" on an asset not yet re-done still runs in the old model's space — but nothing ever
    /// compares it with the new model's vectors: an AI search reads only its query model's.
    pub fn upsert_embeddings(&mut self, model_id: &str, rows: &[EmbeddingRow<'_>]) -> Result<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let now = unix_now();
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("embed begin: {e}")))?;
        // The other models whose vectors this write replaced: their generations move as well.
        let mut replaced_models = std::collections::BTreeSet::new();
        {
            // The space is the audio one or the visual one (`image`, `model_3d`).
            let mut replace = tx
                .prepare_cached(
                    "DELETE FROM asset_embedding
                      WHERE asset_id = ?1 AND model_id <> ?2
                        AND ((modality = 'audio') = (?3 = 'audio'))
                     RETURNING model_id",
                )
                .map_err(|e| CoreError::Catalog(format!("embed replace prep: {e}")))?;
            let mut upsert = tx
                .prepare_cached(
                    "INSERT INTO asset_embedding
                        (asset_id, model_id, modality, dim, media_type_id, source_id, embedding,
                         created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(asset_id, model_id) DO UPDATE SET
                        modality = excluded.modality, dim = excluded.dim,
                        media_type_id = excluded.media_type_id, source_id = excluded.source_id,
                        embedding = excluded.embedding, created_at = excluded.created_at",
                )
                .map_err(|e| CoreError::Catalog(format!("embed upsert prep: {e}")))?;
            let mut clean = tx
                .prepare_cached("UPDATE asset SET embedding_dirty = 0 WHERE id = ?1")
                .map_err(|e| CoreError::Catalog(format!("embed clear dirty prep: {e}")))?;
            let mut forget = tx
                .prepare_cached(
                    "DELETE FROM asset_stage_failure WHERE asset_id = ?1 AND stage = ?2",
                )
                .map_err(|e| CoreError::Catalog(format!("embed clear failure prep: {e}")))?;
            // Before the vector moves: the asset had one in this space, and it is not this one.
            let mut retag = tx
                .prepare_cached(
                    "UPDATE asset SET tags_dirty = 1
                      WHERE id = ?1 AND tags_dirty = 0
                        AND EXISTS (SELECT 1 FROM asset_embedding e
                                     WHERE e.asset_id = ?1 AND e.modality = ?2)
                        AND NOT EXISTS (SELECT 1 FROM asset_embedding e
                                         WHERE e.asset_id = ?1 AND e.model_id = ?3
                                           AND e.embedding = ?4)",
                )
                .map_err(|e| CoreError::Catalog(format!("embed retag prep: {e}")))?;
            for r in rows {
                let blob = encode_vector(r.vector);
                if r.retags {
                    retag
                        .execute(params![r.asset_id, r.modality, model_id, blob])
                        .map_err(|e| CoreError::Catalog(format!("embed retag: {e}")))?;
                }
                let gone = replace
                    .query_map(params![r.asset_id, model_id, r.modality], |row| {
                        row.get::<_, String>(0)
                    })
                    .map_err(|e| CoreError::Catalog(format!("embed replace: {e}")))?;
                for m in gone {
                    replaced_models
                        .insert(m.map_err(|e| CoreError::Catalog(format!("embed replace: {e}")))?);
                }
                upsert
                    .execute(params![
                        r.asset_id,
                        model_id,
                        r.modality,
                        r.vector.len() as i64,
                        r.media_type_id,
                        r.source_id,
                        blob,
                        now,
                    ])
                    .map_err(|e| CoreError::Catalog(format!("embed upsert: {e}")))?;
                clean
                    .execute(params![r.asset_id])
                    .map_err(|e| CoreError::Catalog(format!("embed clear dirty: {e}")))?;
                forget
                    .execute(params![
                        r.asset_id,
                        if r.modality == "audio" {
                            StageKey::AudioEmbed.as_str()
                        } else {
                            StageKey::VisualEmbed.as_str()
                        }
                    ])
                    .map_err(|e| CoreError::Catalog(format!("embed clear failure: {e}")))?;
            }
        }
        // The generation moves with the rows, inside this transaction: a reader that sees one
        // sees the other (v1 plan S09, M30). The models whose vectors were replaced move too.
        for m in std::iter::once(model_id).chain(replaced_models.iter().map(String::as_str)) {
            tx.execute(
                "INSERT INTO embedding_generation (model_id, generation, updated_at)
                      VALUES (?1, 1, ?2)
                 ON CONFLICT(model_id) DO UPDATE SET
                    generation = generation + 1, updated_at = excluded.updated_at",
                params![m, now],
            )
            .map_err(|e| CoreError::Catalog(format!("embed generation: {e}")))?;
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("embed commit: {e}")))?;
        Ok(())
    }

    /// Load candidate vectors for a model, optionally pre-filtered by media type (the
    /// KNN shard column). Soft-deleted assets are excluded. Feeds
    /// [`crate::vector::BruteForceIndex`] — the structural pre-filter of DATA-MODEL §3.
    pub fn embeddings_for_knn(
        &self,
        model_id: &str,
        media_type_id: Option<i64>,
    ) -> Result<Vec<(i64, Vec<f32>)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT e.asset_id, e.embedding
                 FROM asset_embedding e
                 JOIN asset a ON a.id = e.asset_id
                 WHERE e.model_id = ?1 AND a.deleted_at IS NULL
                   AND (?2 IS NULL OR e.media_type_id = ?2)",
            )
            .map_err(|e| CoreError::Catalog(format!("knn load prep: {e}")))?;
        let rows = stmt
            .query_map(params![model_id, media_type_id], |r| {
                let id: i64 = r.get(0)?;
                let blob: Vec<u8> = r.get(1)?;
                Ok((id, decode_vector(&blob)))
            })
            .map_err(|e| CoreError::Catalog(format!("knn load query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("knn load row: {e}")))
    }

    /// Search by Tags (IDENTIFICATION-AND-SEARCH §5.A): FTS5/BM25 over asset name +
    /// description + denormalised tags. Returns matching asset ids **most-relevant
    /// first**, capped at `limit`, soft-deleted rows excluded. An empty or
    /// punctuation-only query yields `None` (the caller shows the unfiltered set).
    ///
    /// The raw user text never reaches FTS5's MATCH grammar directly — [`fts_match_query`]
    /// tokenises it and prefix-quotes each term, so a stray `"`/`*`/`AND` can't error the
    /// query or change its meaning (typeahead-friendly: every term matches as a prefix).
    pub fn search_assets(&self, query: &str, limit: usize) -> Result<Option<Vec<i64>>> {
        let Some(match_expr) = fts_match_query(query) else {
            return Ok(None);
        };
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.rowid
                 FROM asset_fts f
                 JOIN asset a ON a.id = f.rowid
                 WHERE asset_fts MATCH ?1 AND a.deleted_at IS NULL
                 ORDER BY bm25(asset_fts) LIMIT ?2",
            )
            .map_err(|e| CoreError::Catalog(format!("search prep: {e}")))?;
        let rows = stmt
            .query_map(params![match_expr, limit as i64], |r| r.get::<_, i64>(0))
            .map_err(|e| CoreError::Catalog(format!("search query: {e}")))?;
        let ids = rows
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("search row: {e}")))?;
        Ok(Some(ids))
    }

    /// Hybrid search (IDENTIFICATION-AND-SEARCH §5.B, DATA-MODEL §3): run every retriever over
    /// the (media-type pre-filtered) set and fuse them with RRF.
    ///
    /// - **BM25** over `query` (skipped when the query is empty/punctuation-only).
    /// - **Vector KNN** once per entry in `spaces`, each `(model_id, query_vec)`.
    ///
    /// `spaces` is a list because the modalities live in **separate, non-comparable vector
    /// spaces** (§5.B "joint SigLIP/CLAP space"): SigLIP embeds visuals at 768-d, CLAP embeds
    /// audio at 512-d, and a query is embedded into each. Searching them independently and
    /// fusing on *rank* is precisely what RRF is for — raw scores across different models are
    /// meaningless to compare. An empty `spaces` degrades to pure structural (Search by Tags).
    ///
    /// Returns fused asset ids, most-relevant first, capped at `limit`. The caller supplies the
    /// query vectors (embedding is `lodestash-ai`'s job — keeps this crate model-free).
    /// ponytail: no cross-encoder rerank step yet (§5.B step 4, opt-in) — add it behind a flag
    /// if top-N precision needs it.
    pub fn hybrid_search(
        &self,
        query: &str,
        spaces: &[(&str, &[f32])],
        media_type_id: Option<i64>,
        limit: usize,
    ) -> Result<Vec<i64>> {
        let spaces: Vec<QuerySpace> = spaces.iter().copied().map(QuerySpace::from).collect();
        Ok(self
            .hybrid_search_scored(query, &spaces, media_type_id, limit)?
            .into_iter()
            .map(|(id, _)| id)
            .collect())
    }

    /// [`Self::hybrid_search`] with each id's fused RRF score beside it, best first — what an AI
    /// result's match is measured from (IDENTIFICATION-AND-SEARCH §5B, ADR-0037) — and each
    /// space held to its [`QuerySpace::floor`] (ADR-0038): a neighbour under it is not close and
    /// does not rank, so a space with nothing close says nothing, and a search no retriever
    /// answers is empty.
    pub fn hybrid_search_scored(
        &self,
        query: &str,
        spaces: &[QuerySpace],
        media_type_id: Option<i64>,
        limit: usize,
    ) -> Result<Vec<(i64, f64)>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        // Retrieve deeper than `limit` from each side so RRF has ranks to fuse; the fused
        // list is truncated to `limit` at the end.
        let depth = limit.saturating_mul(5).max(50);

        let mut rankings = Vec::with_capacity(spaces.len() + 1);
        rankings.push(self.search_assets(query, depth)?.unwrap_or_default());

        // One hard-filter set for both retrievers (v1 plan S09): BM25 ranks ids that are eligible
        // now, and the vector side scores only those, so neither spends its depth on a candidate the
        // other side has already excluded — and a trashed asset cannot reach the fused list.
        let eligible = self.eligible_for_search(media_type_id)?;
        rankings[0].retain(|id| eligible.contains(id));
        for space in spaces {
            // Resident per generation rather than rebuilt per query.
            let snapshot = self.embedding_snapshot(space.model_id)?;
            rankings.push(space.close(snapshot.index.knn_eligible(space.vector, depth, &eligible)));
        }

        // RRF fuses on rank, so an empty retriever simply contributes nothing (k≈60, §3).
        Ok(rrf_fuse_scored(&rankings, 60.0, limit))
    }
}

/// One vector space an AI search asks (IDENTIFICATION-AND-SEARCH §5B): the model whose embeddings
/// it ranks, the query embedded by that model, and the least cosine a neighbour must reach to
/// count as **close** (ADR-0038). `None` is no floor — every neighbour ranks — for a space whose
/// readings have not been measured; this crate knows no model, so the caller says it.
#[derive(Debug, Clone, Copy)]
pub struct QuerySpace<'a> {
    pub model_id: &'a str,
    pub vector: &'a [f32],
    pub floor: Option<f32>,
}

impl<'a> From<(&'a str, &'a [f32])> for QuerySpace<'a> {
    /// A space with no floor: every neighbour ranks.
    fn from((model_id, vector): (&'a str, &'a [f32])) -> Self {
        Self {
            model_id,
            vector,
            floor: None,
        }
    }
}

impl QuerySpace<'_> {
    /// The neighbours this space ranks, best first: those at or over its floor.
    pub fn close(&self, neighbours: Vec<(i64, f32)>) -> Vec<i64> {
        neighbours
            .into_iter()
            .filter(|&(_, cosine)| self.floor.map_or(true, |floor| cosine >= floor))
            .map(|(id, _)| id)
            .collect()
    }
}

/// Turn free user text into a safe FTS5 MATCH expression: split on non-alphanumerics,
/// prefix-quote each term (`"term"*`), AND them together. Quoting neutralises FTS5
/// operators/syntax in the term body; the trailing `*` makes each a prefix match so
/// typing "roc" already finds "rock". Returns `None` when nothing tokenisable remains.
/// Pack an f32 vector into little-endian bytes for BLOB storage (M8). `decode_vector`
/// is the exact inverse; trailing bytes that don't fill a full f32 are ignored (never
/// panics on a malformed BLOB).
fn encode_vector(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

fn decode_vector(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn fts_match_query(query: &str) -> Option<String> {
    let terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"*", t.to_lowercase()))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// The longest name a collection may have, in characters.
pub const COLLECTION_NAME_MAX: usize = 80;

/// One row of the Collections screen (DATA-MODEL §9): a pinned loadout and its live member
/// count. The staging tray (`is_staging = 1`) is the shortlist and never appears here.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CollectionRow {
    pub id: i64,
    pub name: String,
    pub asset_count: i64,
}

// ---------------------------------------------------------------------------
// Stats Tag Graph (UI-SPEC §8.2), LINKS edge set (DATA-MODEL §10), per-source
// blacklist (UI-SPEC §11.1 / DATA-MODEL §10), Mapping-tab authoring (UI-SPEC §9.2),
// undo op-log (UI-SPEC §2 / DESIGN-GUIDELINES §7, L5) and the collection membership
// toggle (UI-SPEC §6).
// ---------------------------------------------------------------------------

/// One node of the Stats Tag Graph (UI-SPEC §8.2): a tag with its usage count. The
/// force-directed canvas draws a gold node per entry, radius ∝ `usage_count`, labeled.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TagGraphNode {
    pub tag_id: i64,
    pub namespace: String,
    pub value: String,
    pub usage_count: i64,
}

/// One co-occurrence edge of the Stats Tag Graph (UI-SPEC §8.2): two tags that appear
/// together on at least one asset, `weight` = the number of assets bearing both.
/// `tag_a < tag_b` (by tag id), so each unordered pair appears exactly once.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TagGraphEdge {
    pub tag_a: i64,
    pub tag_b: i64,
    pub weight: i64,
}

/// The full Stats Tag Graph payload (UI-SPEC §8.2): tag nodes, tag↔tag co-occurrence
/// edges, and the header's `tags · links · assets` counts. `asset_count` is the number
/// of live assets carrying at least one tag (the identified library the canvas draws as
/// small asset nodes); `link_count` is the number of resolved `asset_relationship`
/// edges between live assets — the dashed arcane edges rendered on top.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TagGraph {
    pub nodes: Vec<TagGraphNode>,
    pub edges: Vec<TagGraphEdge>,
    pub asset_count: i64,
    pub link_count: i64,
}

/// One asset node of the Stats Tag Graph (UI-SPEC §8.2): a tagged live asset, its type and the
/// tags it carries ([`Catalog::tag_graph_assets`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TagGraphAsset {
    pub id: i64,
    pub name: String,
    pub media_type: String,
    pub tags: Vec<i64>,
}

/// One resolved asset→asset edge (DATA-MODEL §10) — the rows behind the ⚑ Filters LINKS
/// chips and the Stats Tag Graph's dashed arcane dependency arcs (UI-SPEC §8.2).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AssetEdge {
    pub from: i64,
    pub to: i64,
    pub kind: String,
    pub source: String,
}

/// One per-source blacklist entry (DATA-MODEL §10, UI-SPEC §11.1): `kind` is `folder`
/// (the crawler prunes that source-relative subtree) or `asset` (it drops that single
/// source-relative path / bare file name). Stored as JSON in `import_source.blacklist`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SourceExclude {
    pub kind: String,
    pub value: String,
}

/// The `import_source.blacklist` column as a decoded list — `None`/empty means no
/// exclusions (a fresh source has no blacklist at all).
fn source_excludes_in(conn: &Connection, source_id: i64) -> Result<Vec<SourceExclude>> {
    // `blacklist` starts NULL on a fresh source — read Option<String> and flatten, so both
    // "no row" and "NULL column" come back as an empty list.
    let raw: Option<Option<String>> = conn
        .query_row(
            "SELECT blacklist FROM import_source WHERE id = ?1",
            params![source_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| CoreError::Catalog(format!("source blacklist read: {e}")))?;
    match raw.flatten() {
        None => Ok(Vec::new()),
        Some(s) if s.trim().is_empty() => Ok(Vec::new()),
        Some(s) => serde_json::from_str(&s)
            .map_err(|e| CoreError::Catalog(format!("source blacklist parse: {e}"))),
    }
}

/// Persist a source's full exclusion list as the JSON column.
fn write_source_excludes(conn: &Connection, source_id: i64, list: &[SourceExclude]) -> Result<()> {
    let json = serde_json::to_string(list)?;
    conn.execute(
        "UPDATE import_source SET blacklist = ?2 WHERE id = ?1",
        params![source_id, json],
    )
    .map_err(|e| CoreError::Catalog(format!("source blacklist write: {e}")))?;
    // An UPDATE against a missing source_id touches zero rows — surface it as an error
    // instead of silently pretending the blacklist was written.
    let exists = conn
        .query_row(
            "SELECT 1 FROM import_source WHERE id = ?1",
            params![source_id],
            |_| Ok(()),
        )
        .optional()
        .map_err(|e| CoreError::Catalog(format!("source check: {e}")))?;
    if exists.is_none() {
        return Err(CoreError::NotFound(format!("no such source {source_id}")));
    }
    Ok(())
}

/// The absolute root of one source, for syncing a blacklist edit into the app config the
/// crawler actually honours. `None` when the source id doesn't exist.
fn source_root_in(conn: &Connection, source_id: i64) -> Result<Option<String>> {
    conn.query_row(
        "SELECT root_path FROM import_source WHERE id = ?1",
        params![source_id],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| CoreError::Catalog(format!("source root read: {e}")))
}

/// One row of the Mapping tab's taxonomy switcher (UI-SPEC §9.2): a mapping library, its
/// version (`v<version>` readout), and whether it is the active one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TaxonomyRow {
    pub id: i64,
    pub name: String,
    pub version: i64,
    pub is_active: bool,
}

/// One alias chip of a category's detail card (UI-SPEC §9.2 ALIASES).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CategoryAliasRow {
    pub id: i64,
    pub alias: String,
}

/// One undo-log row (UI-SPEC §2 "Ctrl/Cmd-Z" / DESIGN-GUIDELINES §7, L5): the op kind plus
/// the JSON payload — a pre-image or the id needed to invert — that the corresponding
/// revert consumes. Ordered by `id` (append order); the tail is managed by
/// [`Catalog::recent_ops`] / [`Catalog::delete_ops`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OpLogRow {
    pub id: i64,
    pub op_kind: String,
    pub payload_json: String,
    pub created_at: i64,
}

/// Append one operation to the undo log on `conn` — the writer's connection or a transaction on
/// it, so a mutation and its history commit together (v1 plan S04). `origin` partitions retention:
/// the interactive tail (`user`, `agent`) and the background lane each keep their 200 newest rows,
/// so a model working through the backlog can never push a person's last edit out of reach. New
/// work clears only its own partition's redo stack.
pub(crate) fn record_op_in(
    conn: &Connection,
    op_kind: &str,
    payload_json: &str,
    forward_json: Option<&str>,
    origin: &str,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO op_log (op_kind, payload_json, forward_json, created_at, origin)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![op_kind, payload_json, forward_json, unix_now(), origin],
    )
    .map_err(|e| CoreError::Catalog(format!("record_op: {e}")))?;
    let id = conn.last_insert_rowid();
    let background = origin == "background";
    conn.execute(
        "DELETE FROM op_log WHERE undone_at IS NOT NULL AND (origin = 'background') = ?1",
        params![background],
    )
    .map_err(|e| CoreError::Catalog(format!("record_op redo clear: {e}")))?;
    conn.execute(
        "DELETE FROM op_log WHERE (origin = 'background') = ?1 AND id NOT IN (
             SELECT id FROM op_log WHERE (origin = 'background') = ?1 ORDER BY id DESC LIMIT 200)",
        params![background],
    )
    .map_err(|e| CoreError::Catalog(format!("record_op cap: {e}")))?;
    Ok(id)
}

// ---------------------------------------------------------------------------------------------
// Domain modules, split out 2026-08-22 (see each file's header). Only whole `impl` blocks moved;
// the types they return stay here because more than one module uses them.
//
// The two large `impl Catalog` blocks above stay too: the 94 functions in the second do not fall
// into clean domains without a judgement pass over each one, and a bad split is worse than none.

pub mod backup;
mod browse;
mod collections;
mod confirm;
mod dismissals;
mod excludes;
mod failures;
mod graph;
mod library_ui;
/// A stored perceptual hash (16 hex digits) as its 8 bytes; a digit pair that does not parse reads
/// as 0, and a hash of the wrong length as all zeros.
pub(crate) fn parse_perceptual_hash(hex: &str) -> [u8; 8] {
    hex.as_bytes()
        .chunks_exact(2)
        .map(|c| {
            std::str::from_utf8(c)
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .unwrap_or(0)
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap_or([0u8; 8])
}

mod listing;
mod material_inputs;
mod moves;
mod oplog;
mod prefab;
mod reader;
mod relink;
mod requeue;
mod snapshots;
mod tagbatch;
mod taxonomy;
#[cfg(test)]
mod tests_backup;
#[cfg(test)]
mod tests_browse;
#[cfg(test)]
mod tests_catalog;
#[cfg(test)]
mod tests_failures;
#[cfg(test)]
mod tests_folders;
#[cfg(test)]
mod tests_lifecycle;
#[cfg(test)]
mod tests_mapping_rules;
#[cfg(test)]
mod tests_material_inputs;
#[cfg(test)]
mod tests_moves;
#[cfg(test)]
mod tests_name_key;
#[cfg(test)]
mod tests_one_encode;
#[cfg(test)]
mod tests_relink;
#[cfg(test)]
mod tests_requeue;
#[cfg(test)]
mod tests_review;
#[cfg(test)]
mod tests_slices;
#[cfg(test)]
mod tests_snapshots;
#[cfg(test)]
mod tests_tagbatch;
mod vocabulary;

pub use browse::{AssetScope, LibraryRow, TagState};
pub use dismissals::duplicate_member_key;
pub use failures::{FailureKind, StageFailure, StageKey};
pub use library_ui::check_project_prefs;
pub use library_ui::ImportRecordRow;
pub use listing::{
    name_key, FolderCount, FolderLevel, FolderRoot, FolderScope, LibraryRowFacts, LibraryTally,
    ListingFilter, ListingKey, ListingSort, PackTally, TextMatch, TypeTallies, TypeTally,
    BROWSE_PATH,
};
pub use material_inputs::{
    albedo_rank, MaterialInputSource, MaterialMapRow, MaterialSlot, ModelMaterialInputs,
};
pub use moves::{Reconciled, SUPERSEDED_DIR};
pub use prefab::{PrefabBindingRow, PrefabFileScan, LEGACY_PREFAB_SCOPE};
pub use reader::{CatalogReader, CatalogWriter};
pub use relink::{MissingFile, RelinkJudgement, RelinkPlace, RelinkSubject};
pub use requeue::{ModelSpace, Requeued, SpaceModel, ZeroShotOf, REQUEUE_WINDOW};
pub use snapshots::{
    clear_resident_snapshots, forget_resident_snapshots, resident_snapshot_count, snapshot_builds,
    stale_snapshot_serves, EmbeddingSnapshot, SNAPSHOT_REBUILD_EVERY,
};
pub use tagbatch::{
    agent_producer_problem, ai_source, assignment_problem, is_ai_source, source_problem,
    validate_assignments, AssetTagRow, HistoryOrigin, TagBatch, TagBatchItem, TagBatchOutcome,
    TagMode, TagReceipt, TagReceiptKey, TagReviewAction, TagReviewBatch, TagReviewDecision,
    TagReviewRecord, AI_NAMESPACES, HUMAN_NAMESPACES, LEGACY_AI_SOURCE, MAX_AGENT_PRODUCER_CHARS,
    MAX_AI_ASSIGNMENTS, MAX_AI_PER_NAMESPACE, MAX_BATCH_ASSETS, MAX_DESCRIPTION_CHARS,
    MAX_LABEL_CHARS, RESERVED_PRODUCERS, RESERVED_PRODUCER_PREFIXES,
};
pub use vocabulary::{VocabularyChange, VocabularyGuard, VocabularyPolicy, VocabularyProposal};

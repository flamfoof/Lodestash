//! The read-only catalog connection as a type (v2 spec §4.1, plan Task 1.3).

use super::*;

/// The connection that writes: the only one that migrates, and — by convention until the engine
/// owns it (v2 spec §4.1) — held by the one writer thread.
pub type CatalogWriter = Catalog;

/// A catalog connection that can only read — what the agent planes hold (v2 spec §4.1).
///
/// The file is opened `SQLITE_OPEN_READ_ONLY`, so a write would fail at run time anyway; this type
/// makes it fail at compile time. It exposes exactly the read methods listed in `reads!` below, by
/// explicit delegation — not `Deref<Target = Catalog>`, which would hand out every writing method
/// with it. A read the agent planes need and this list lacks is added to the list; a method that
/// writes never is.
///
/// A read compiles:
///
/// ```no_run
/// # fn f(r: &lodestash_core::catalog::CatalogReader) -> lodestash_core::error::Result<()> {
/// let packs = r.list_packages()?;
/// # let _ = packs; Ok(()) }
/// ```
///
/// A write does not:
///
/// ```compile_fail,E0599
/// # fn f(r: &lodestash_core::catalog::CatalogReader) -> lodestash_core::error::Result<()> {
/// r.set_favorite(&[1], true)?;
/// # Ok(()) }
/// ```
pub struct CatalogReader(Catalog);

/// Forward each listed method to the [`Catalog`] method of the same name and signature.
macro_rules! reads {
    ($( fn $name:ident(&self $(, $arg:ident: $ty:ty)* $(,)?) -> $ret:ty; )*) => {
        impl CatalogReader {
            $(
                #[doc = concat!("Read-only [`Catalog::", stringify!($name), "`].")]
                pub fn $name(&self $(, $arg: $ty)*) -> $ret {
                    self.0.$name($($arg),*)
                }
            )*
        }
    };
}

reads! {
    // Identity
    fn schema_version(&self) -> Result<u32>;
    fn catalog_id(&self) -> Result<String>;

    // One asset
    fn asset_summaries(&self, ids: &[i64]) -> Result<Vec<AssetSummaryRow>>;
    fn asset_summaries_with_trash(&self, ids: &[i64]) -> Result<Vec<AssetSummaryRow>>;
    fn asset_description(&self, asset_id: i64) -> Result<Option<String>>;
    fn asset_tag_rows(&self, asset_id: i64) -> Result<Vec<AssetTagRow>>;
    fn asset_tag_rows_written(&self, asset_id: i64) -> Result<Vec<(AssetTagRow, i64)>>;
    fn tags_for_asset(&self, asset_id: i64) -> Result<Vec<TagAssignment>>;
    fn annotation_revision(&self, asset_id: i64) -> Result<String>;
    fn analysis_revision(&self, asset_id: i64) -> Result<Option<String>>;
    fn dependency_closure(&self, seeds: &[i64]) -> Result<Vec<i64>>;
    fn stage_failures_of(&self, asset_id: i64) -> Result<Vec<StageFailure>>;
    fn list_stage_failures(
        &self,
        stage: Option<StageKey>,
        limit: usize,
    ) -> Result<Vec<(StageFailure, String)>>;
    fn stage_failure_counts(&self) -> Result<Vec<(String, String, i64)>>;
    fn failed_asset_count(&self) -> Result<i64>;
    fn stopped_asset_count(&self) -> Result<i64>;
    fn failed_asset_ids(&self) -> Result<Vec<i64>>;
    fn failed_stages_for(&self, ids: &[i64]) -> Result<std::collections::HashMap<i64, Vec<String>>>;
    fn duplicate_dismissals(&self) -> Result<Vec<(String, String)>>;
    fn embedding_of(&self, asset_id: i64) -> Result<Option<(String, Vec<f32>)>>;
    // A model change's re-index (KANBAN R15)
    fn requeued_for(&self, space: ModelSpace) -> Result<Option<String>>;
    fn reindexing(&self, space: ModelSpace) -> Result<Option<String>>;
    fn space_owed(&self, space: ModelSpace) -> Result<i64>;
    fn in_pack_entry(&self, asset_id: i64) -> Result<Option<InPackEntry>>;
    fn pack_entry_locator(&self, asset_id: i64) -> Result<Option<InPackEntry>>;
    fn in_pack_locator(&self, asset_id: i64) -> Result<Option<(String, i64, i64, String)>>;
    fn material_albedo_texture(&self, material_id: i64) -> Result<Option<i64>>;
    fn material_maps(&self, material_id: i64) -> Result<Vec<MaterialMapRow>>;
    fn model_slot_texture_paths(
        &self,
        asset_id: i64,
        workspace_dir: Option<&Path>,
    ) -> Result<std::collections::BTreeMap<u32, PathBuf>>;

    // Walks, samples and search
    fn recent_asset_ids(&self, limit: usize) -> Result<Vec<i64>>;
    fn max_asset_id(&self) -> Result<i64>;
    fn browse_asset_ids(
        &self,
        scope: &AssetScope,
        after: i64,
        upper: i64,
        limit: usize,
    ) -> Result<Vec<i64>>;
    fn sample_asset_ids(&self, scope: &AssetScope, limit: usize) -> Result<Vec<i64>>;
    fn recent_scoped_asset_ids(&self, scope: &AssetScope, limit: usize) -> Result<Vec<i64>>;
    fn search_assets_scoped(
        &self,
        query: &str,
        scope: &AssetScope,
        limit: usize,
    ) -> Result<Option<Vec<i64>>>;
    fn hybrid_search_scoped(
        &self,
        query: &str,
        spaces: &[(&str, &[f32])],
        scope: &AssetScope,
        limit: usize,
    ) -> Result<Vec<i64>>;
    fn hybrid_search_scoped_scored(
        &self,
        query: &str,
        spaces: &[QuerySpace<'_>],
        scope: &AssetScope,
        limit: usize,
    ) -> Result<Vec<(i64, f64)>>;
    fn embedding_snapshot(&self, model_id: &str) -> Result<std::sync::Arc<EmbeddingSnapshot>>;
    fn eligible_for_search(&self, media_type_id: Option<i64>) -> Result<HashSet<i64>>;
    fn media_type_id(&self, code: &str) -> Result<Option<i64>>;
    fn tag_usage(&self, limit: usize) -> Result<Vec<(String, String, i64)>>;
    fn teaching_traits(&self) -> Result<Vec<TeachRow>>;

    // Libraries and packages
    fn libraries_page(&self, after: i64, limit: usize) -> Result<Vec<LibraryRow>>;
    fn source_exists(&self, source_id: i64) -> Result<bool>;
    fn source_roots(&self) -> Result<Vec<String>>;
    fn package_source_id(&self, package_id: i64) -> Result<Option<i64>>;
    fn list_packages(&self) -> Result<Vec<PackageListing>>;
    fn list_package_entries(&self, package_id: i64) -> Result<Vec<PackageEntryRecord>>;
    fn package_entry_rows(
        &self,
        package_id: i64,
        folder: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<PackageEntryRow>, usize)>;
    fn package_entry_pathnames(&self, package_id: i64, folder: Option<&str>) -> Result<Vec<String>>;
    fn package_entry_locator(
        &self,
        package_id: i64,
        guid: &str,
    ) -> Result<Option<PackageEntryRecord>>;

    // Projects, staging and collections
    fn list_projects(&self) -> Result<Vec<ProjectRow>>;
    fn project_counts(&self) -> Result<HashMap<i64, (i64, i64)>>;
    fn active_staging_tray_id(&self) -> Result<Option<i64>>;
    fn already_imported(&self, asset_ids: &[i64], project_id: i64) -> Result<Vec<i64>>;
    fn project_import_paths(&self, asset_ids: &[i64], project_id: i64) -> Result<Vec<(i64, String)>>;
    fn project_import_written(
        &self,
        asset_ids: &[i64],
        project_id: i64,
    ) -> Result<Vec<(i64, String, Option<Fingerprint>)>>;
    fn pipeline_mismatches(
        &self,
        asset_ids: &[i64],
        project_id: i64,
    ) -> Result<Vec<PipelineAdvisory>>;
    fn list_collections(&self) -> Result<Vec<CollectionRow>>;
    fn collection_members(&self, id: i64) -> Result<Vec<i64>>;
    fn collections_of(&self, asset_id: i64) -> Result<Vec<i64>>;
    fn collection_name(&self, name: &str, except: Option<i64>) -> Result<String>;
    fn collection_is_staging(&self, id: i64) -> Result<Option<bool>>;
    fn pack_weights(&self, limit: usize) -> Result<Vec<(i64, String, i64, i64)>>;
    fn collection_id_by_name(&self, name: &str) -> Result<Option<i64>>;
    fn import_records_for(&self, asset_ids: &[i64]) -> Result<HashMap<i64, Vec<ImportRecordRow>>>;

    // Receipts of agent writes
    fn tag_request_receipt(&self, request_id: &str) -> Result<Option<TagReceipt>>;

    // The engine's read model (v2 plan Task 2.3): the whole-library snapshot and the screens it
    // answers.
    fn source_infos(&self) -> Result<Vec<SourceInfo>>;
    fn source_info_by_root(&self, root_path: &str) -> Result<Option<SourceInfo>>;
    fn entries_for_source(&self, source_id: i64) -> Result<Vec<HydratedAsset>>;
    fn in_pack_entries_for_source(&self, source_id: i64) -> Result<Vec<HydratedInPack>>;
    fn extracted_entries_for_source(&self, source_id: i64) -> Result<Vec<HydratedExtracted>>;
    fn perceptual_hashes(&self) -> Result<HashMap<i64, [u8; 8]>>;
    fn assets_with_preview(&self) -> Result<Vec<i64>>;
    fn favorite_ids(&self) -> Result<Vec<i64>>;
    fn all_asset_tags(&self) -> Result<HashMap<i64, Vec<TagAssignment>>>;
    fn import_states(&self) -> Result<HashMap<i64, ImportState>>;
    fn count_needing_tags(&self) -> Result<i64>;
    fn recent_export_batches(&self, limit: usize) -> Result<Vec<ExportBatch>>;
    fn recent_import_batches(&self, limit: usize, project_id: Option<i64>) -> Result<Vec<ImportBatch>>;
    fn relink_preview(&self, source_id: i64, new_root: &Path) -> Result<RelinkPreview>;
    fn missing_files(&self, source_id: i64, limit: usize) -> Result<(usize, Vec<MissingFile>)>;
    fn missing_file_counts(&self) -> Result<HashMap<i64, usize>>;
    fn missing_files_under(&self, source_id: i64, folder: &str) -> Result<Vec<MissingFile>>;
    fn relink_subject(&self, asset_id: i64) -> Result<Option<RelinkSubject>>;
    fn relink_judgement(&self, asset_id: i64, place: &RelinkPlace) -> Result<RelinkJudgement>;
    fn retarget_match(&self, package_id: i64, candidate_guids: &[String]) -> Result<(usize, usize)>;
    fn list_vocabulary(&self) -> Result<Vec<VocabTrait>>;
    fn list_rules(&self, taxonomy_id: i64) -> Result<Vec<MappingRuleRow>>;
    fn exact_tag_pattern(&self, pattern: &str) -> Result<String>;
    fn list_source_excludes(&self, source_id: i64) -> Result<Vec<SourceExclude>>;
    fn list_taxonomies(&self) -> Result<Vec<TaxonomyRow>>;
    fn list_categories(&self, taxonomy_id: i64) -> Result<Vec<(i64, String, String)>>;
    fn list_category_aliases(&self, category_id: i64) -> Result<Vec<CategoryAliasRow>>;
    fn active_taxonomy(&self) -> Result<Option<i64>>;
    fn taxonomy_meta(&self, taxonomy_id: i64) -> Result<Option<(String, i64)>>;
    fn vocabulary_revision(&self, policy: VocabularyPolicy) -> Result<String>;
    fn validate_vocabulary_assignments(
        &self,
        guard: &VocabularyGuard,
        tags: &[(i64, &str, &str)],
    ) -> Result<()>;
    fn validate_vocabulary_proposal(
        &self,
        proposal: &VocabularyProposal,
        policy: VocabularyPolicy,
    ) -> Result<()>;
    fn tag_reviews(&self, asset_id: i64) -> Result<Vec<TagReviewRecord>>;
    fn model_material_inputs(&self, model_id: i64) -> Result<ModelMaterialInputs>;
    fn recent_ops(&self, limit: usize) -> Result<Vec<OpLogRow>>;
    fn redo_candidates(&self, limit: usize) -> Result<Vec<OpLogRow>>;
    fn related_assets(&self, asset_id: i64) -> Result<Vec<RelatedAsset>>;
    fn tag_graph(&self) -> Result<TagGraph>;
    fn asset_edges(&self) -> Result<Vec<AssetEdge>>;
    fn tag_graph_assets(&self, limit: usize, per_asset: usize) -> Result<Vec<TagGraphAsset>>;
    fn effective_license(&self, asset_id: i64) -> Result<Option<(String, Option<String>)>>;
    fn in_pack_location(&self, asset_id: i64) -> Result<Option<(String, String)>>;
    fn model_albedo_texture(&self, asset_id: i64) -> Result<Option<i64>>;
    fn vector_preview(&self, asset_id: i64) -> Result<Option<(String, String)>>;
    fn referenced_workspace_paths(&self) -> Result<HashSet<String>>;
    fn workspace_packs(&self) -> Result<Vec<WorkspacePack>>;
    fn search_assets(&self, query: &str, limit: usize) -> Result<Option<Vec<i64>>>;
    fn hybrid_search(
        &self,
        query: &str,
        spaces: &[(&str, &[f32])],
        media_type_id: Option<i64>,
        limit: usize,
    ) -> Result<Vec<i64>>;
    fn hybrid_search_scored(
        &self,
        query: &str,
        spaces: &[QuerySpace<'_>],
        media_type_id: Option<i64>,
        limit: usize,
    ) -> Result<Vec<(i64, f64)>>;

    // The Library's reads as SQL (`listing.rs`, v2 P8): what replaces the snapshot.
    fn listing_keys(&self, filter: &ListingFilter) -> Result<Vec<ListingKey>>;
    fn listing_page(
        &self,
        filter: &ListingFilter,
        sort: ListingSort,
        after: Option<&(i64, String, i64)>,
        limit: usize,
    ) -> Result<Vec<(i64, String, i64)>>;
    fn listing_count(&self, filter: &ListingFilter, cap: Option<usize>) -> Result<usize>;
    fn library_folder_level(&self, filter: &ListingFilter, parent: &str) -> Result<FolderLevel>;
    fn library_folder_roots(&self, filter: &ListingFilter) -> Result<Vec<FolderRoot>>;
    fn name_keys_complete(&self) -> Result<bool>;
    fn library_rows(&self, ids: &[i64]) -> Result<Vec<LibraryRowFacts>>;
    fn library_tallies(&self) -> Result<Vec<LibraryTally>>;
    fn library_duplicate_members(&self) -> Result<Vec<(String, i64)>>;
    fn staged_library_ids(&self) -> Result<Vec<i64>>;
    fn media_type_codes(&self) -> Result<Vec<String>>;
    fn status_codes(&self) -> Result<Vec<String>>;
    fn library_live_count(&self) -> Result<usize>;
    fn library_pack_tallies(&self) -> Result<Vec<PackTally>>;
    fn library_pack_members(&self, package: i64) -> Result<Vec<(i64, String, i64)>>;
    fn library_pack_tag_counts(&self, package: i64) -> Result<Vec<(String, usize)>>;
    fn library_pack_imports(&self, package: i64) -> Result<(usize, usize)>;
    fn library_type_tallies(&self) -> Result<TypeTallies>;
    fn library_heaviest(&self, n: usize) -> Result<Vec<i64>>;
    fn library_perceptual_rows(&self) -> Result<Vec<(i64, String, [u8; 8])>>;
    fn library_loose_sizes(&self, source_id: i64) -> Result<Vec<(String, i64, i64)>>;
}

impl CatalogReader {
    /// Run `f` inside one read transaction, so every query it makes sees the same catalog — a
    /// page's keys and the summaries drawn for them cannot straddle a write. A call inside one
    /// already open joins it. `Err` only when the transaction could not begin; `f`'s own outcome
    /// is its return value.
    ///
    /// A guard ends the transaction, so a panic inside `f` ends it too. The engine keeps this
    /// connection behind a mutex that recovers from poisoning; a transaction left open there would
    /// make every later call join a stale snapshot — reads frozen, the WAL unable to checkpoint
    /// past it.
    pub fn consistent<T>(&self, f: impl FnOnce(&Self) -> T) -> Result<T> {
        self.0.read_txn(|_| Ok(f(self)))
    }
}

impl Catalog {
    /// Run `f` in one read transaction on this connection — joining the one already open, so a
    /// read that needs its parts consistent can run inside [`CatalogReader::consistent`] (or a
    /// writer's transaction) as well as on its own. Every read that wants a transaction of its
    /// own goes through here: a bare `BEGIN` inside an open transaction is refused by SQLite
    /// ("cannot start a transaction within a transaction"), which is how `similar_page` failed
    /// inside `consistent` (bug sweep 1, item 1). `Err` when the transaction could not begin, or
    /// `f`'s own error.
    pub(super) fn read_txn<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let conn = &self.conn;
        if !conn.is_autocommit() {
            return f(conn);
        }
        conn.execute_batch("BEGIN DEFERRED")
            .map_err(|e| CoreError::Catalog(format!("read transaction: {e}")))?;
        let _txn = ReadTxn(conn);
        f(conn)
    }
}

/// Ends the read transaction [`Catalog::read_txn`] began, however `f` left it — returned or
/// unwound. A read transaction has nothing to keep; ending it releases the snapshot it held.
struct ReadTxn<'c>(&'c Connection);

impl Drop for ReadTxn<'_> {
    fn drop(&mut self) {
        if !self.0.is_autocommit() {
            let _ = self.0.execute_batch("ROLLBACK");
        }
    }
}

impl Catalog {
    /// Open an existing catalog **read-only** — the agent planes' own connection (v1 plan S11).
    ///
    /// Schema setup belongs to the one writer (ADR-0002). [`Self::open`] migrates, so a headless
    /// MCP server that used it could upgrade the live catalog underneath a running app, from a
    /// process that owns none of the app's state. This connection cannot write at all — the file is
    /// opened with `SQLITE_OPEN_READ_ONLY`, and no pragma that changes the file is issued — and a
    /// catalog at any other schema version is refused with what to do
    /// ([`CoreError::SchemaTooOld`] / [`CoreError::SchemaTooNew`]), rather than read with queries
    /// written for a different shape.
    pub fn open_reader(path: &Path) -> Result<CatalogReader> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_URI,
        )
        .map_err(|e| CoreError::Catalog(format!("open failed: {e}")))?;
        // No `journal_mode`: the writer set WAL on the file, and changing it is a write. A reader
        // needs only its own cache, and to wait on the writer rather than error.
        conn.execute_batch(
            "PRAGMA foreign_keys=ON;
             PRAGMA cache_size=-32768;
             PRAGMA temp_store=MEMORY;
             PRAGMA busy_timeout=15000;",
        )
        .map_err(|e| CoreError::Catalog(format!("configure pragmas: {e}")))?;
        let catalog = Self {
            conn,
            db_path: Some(std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())),
            appraise_focus: AppraiseFocus::default(),
        };
        let found = catalog.schema_version()?;
        refuse_newer(found)?;
        if found < SCHEMA_VERSION {
            return Err(CoreError::SchemaTooOld {
                found,
                supported: SCHEMA_VERSION,
            });
        }
        let missing = missing_schema(&catalog.conn)?;
        if !missing.is_empty() {
            return Err(CoreError::SchemaIncomplete {
                version: found,
                missing: missing.join(", "),
            });
        }
        Ok(CatalogReader(catalog))
    }
}

#[cfg(test)]
impl CatalogReader {
    /// The raw connection, so a test can prove SQLite itself refuses a write through it.
    pub(super) fn conn(&self) -> &Connection {
        &self.0.conn
    }
}

impl CatalogReader {
    /// [`Catalog::bound_snapshot_rebuilds`] — a setting of this process's snapshot cache, not a
    /// write.
    pub fn bound_snapshot_rebuilds(&self, every: std::time::Duration) {
        self.0.bound_snapshot_rebuilds(every);
    }
}

/// The snapshot reads against a cache of the test's own (`SnapshotCache::private`, KANBAN R16).
#[cfg(test)]
impl CatalogReader {
    pub(super) fn embedding_snapshot_in(
        &self,
        cache: &super::snapshots::SnapshotCache,
        model_id: &str,
    ) -> Result<std::sync::Arc<EmbeddingSnapshot>> {
        self.0.embedding_snapshot_in(cache, model_id)
    }

    pub(super) fn bound_snapshot_rebuilds_in(
        &self,
        cache: &super::snapshots::SnapshotCache,
        every: std::time::Duration,
    ) {
        self.0.bound_snapshot_rebuilds_in(cache, every);
    }
}

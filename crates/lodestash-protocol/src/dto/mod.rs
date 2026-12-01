//! Request types — one per operation input, wire-compatible with v1's JSON.
//!
//! Field doc comments are the descriptions MCP hosts show for each tool argument; keep them
//! written for the agent reading them. Rules every type here follows (crate docs, "Wire rules"):
//!
//! - A field's name is its name on both planes. Where v1 REST spelled a field differently from the
//!   MCP tool, the type accepts both and sends the REST spelling (only `SearchArgs::query`).
//! - `None` serializes as `null`, and a `null` field reads as an absent one.
//! - A default lives in the type only when it is the field's meaning (`namespace` is `free`,
//!   `with_dependencies`); a limit's default and cap belong to the operation, because they come as a
//!   pair and differ per operation.

mod analysis;
mod bridge;
mod collections;
mod common;
mod discovery;
mod frame;
mod identify;
mod library;
mod mapping;
mod packages;
mod projects;
mod settings;
mod sources;
mod stats;
mod system;
mod tags;

pub use analysis::{
    AssetEvidence, EvidenceArgs, EvidenceDependency, EvidenceImage, EvidenceKind,
    EvidenceLimitation, EvidenceText, PreviewArgs, TagReviewAsset, TagReviewDecisionIn,
    TagReviewRequest, Vocabulary, VocabularyAlias, VocabularyArgs, VocabularyCategory,
    VocabularyChangeIn, VocabularyProposalRequest, VocabularyRule, VocabularyTrait,
    WritableNamespaces,
};
pub use bridge::{
    ApprovalAsset, ApprovalDescription, ApprovalFiles, ApprovalPreview, ApprovalTag,
    ApprovalVocabularyChange, AssetRelinkArgs, AssetRelinkVerdict, BatchArgs, BatchesArgs,
    BridgeStatus, ExportBatch, ExportBatches, FolderRelinkArgs, FolderRelinkVerdict, ImportBatch,
    ImportBatches, ImportBatchesArgs, MatchCount, MissingFileRow, MissingFiles, MissingFilesArgs,
    RelinkArgs, RelinkLeft, RetargetArgs, UndoneBatch, APPROVAL_PREVIEW_ASSETS,
};
pub use collections::{
    CollectionArgs, CollectionCard, CollectionCreated, CollectionList, CollectionThumb,
    CreateCollectionArgs, RenameCollectionArgs,
};
pub use common::{
    AssetArgs, CatalogBackup, DamagedCatalog, FileAnswer, JobArgs, NoInput, RestoreBackupArgs,
    SlotArgs, StatusReport,
};
pub use discovery::{GetAssetsArgs, ListAssetsArgs, ListLibrariesArgs, SearchArgs, SimilarArgs};
pub use frame::{
    JobRow, Jobs, OpenUrlArgs, ProjectArgs, UiFolder, UiGridSize, UiLayout, UiPrefs, UiPrefsPatch,
    UiSearchMode, UiSort, INSPECTOR_WIDTH_DEFAULT, INSPECTOR_WIDTH_MAX, INSPECTOR_WIDTH_MIN,
    PAGE_SIZE_DEFAULT, PAGE_SIZE_MAX, PAGE_SIZE_MIN,
};
pub use identify::{
    AppraiseFocusArgs, CloudEstimate, IdentifyBacklogArgs, IdentifyProgress, JobStatus,
    LibraryBacklog, RetryStagesArgs, SetConfirmedArgs, StageFailureCount, StageFailureInfo,
    StageFailureList, StageFailureRow, StageFailuresArgs,
};
pub use library::{
    AssetDetail, AssetIdsArgs, AssetLink, AssetPage, AssetStats, AssetSummary, AssetTag, Closure,
    CollectionAssetsArgs, DeleteAnswer, DeleteFilesArgs, Dependencies, Done, FileOutcome,
    FolderNode, History, HistoryArgs, HistoryEntry, ImportRecord, KeyCount, LibraryCount,
    LibraryCounts, LibraryFolders, LibraryFoldersArgs, LibraryRef, License, LinkArgs, MaterialMap,
    MaterialMaps, OpArgs, PackageRef, PickFolderArgs, PickedFolder, ProjectRef, QueryAssetsArgs,
    SetFavoriteArgs, SimilarAssets, SimilarAssetsArgs, StagingTray, TagAssetsArgs, TraitDef,
    Traits, Unreachable, UpdateProjectArgs, Waveform, WaveformArgs, WriteAnswer,
};
pub use mapping::{
    AddCategoryArgs, AddRuleArgs, CategoryArgs, CategoryRow, CreateTaxonomyArgs,
    RenameCategoryArgs, RuleArgs, RuleRow, TaxonomyArgs, TaxonomyDetail, TaxonomyList, TaxonomyRow,
    TraitArgs, UpdateTraitArgs, UpsertTraitArgs,
};
pub use packages::{ExportArgs, ExportJob, ExportResult, UnpackArgs};
pub use projects::{
    AckAsset, AckRequest, ExistingChoice, ImportAnswer, ImportBridge, ImportConflict,
    ImportQueueArgs, ImportRequest, ImportSkipped, ImportStagedArgs, ImportStarted,
    PipelineAdvisory, ProjectCandidates, ProjectFolder, ProjectFolderArgs, ProjectInfo,
    ProjectList, ProjectRegistered, RegisterProjectArgs, StageArgs,
};
pub use settings::{
    AgentDestination, AgentSettings, AgentTool, AgentToolEffect, AgentTools, AppearanceSettings,
    CloudSettings, DestinationArgs, IdentifySettings, LibrarySettings, McpRestart, McpServerState,
    McpServerStatus, McpToken, PreviewQuality, SetAgentToolArgs, Settings, StorageSettings,
    MCP_HTTP_PORT_DEFAULT,
};
pub use sources::{
    AddSourceArgs, CacheCandidate, CacheCandidates, DiscoverArgs, DiscoveredPackage,
    DiscoveredPackages, EntriesImported, ExtractEntriesArgs, ImportEntriesArgs, ImportPackagesArgs,
    ImportSelection, PackDirNode, PackEntries, PackEntriesArgs, PackEntry, PackEntryArgs,
    PackEntryDependencies, PackEntryHierarchy, PackEntryText, PackEntryWaveformArgs, PackSynced,
    PackTag, PackageArgs, PackageDetails, PackageKeepArgs, PackageOverview, PackagePinnedArgs,
    PackageRow, PackageTree, PickFileArgs, PickedFile, PrefabNode, SourceArgs, SourceExcludeArgs,
    SourceExcludeRow, SourceExcludes, SourceList, SourceRow, SourceWatchArgs,
};
pub use sources::{AnswerDropArgs, DropAnswer, DropState, DropVerdict, DroppedItem, DroppedSet};
pub use stats::{
    DependencyEdge, DuplicateGroup, DuplicateGroupArgs, DuplicateGroups, DuplicatesArgs,
    GraphAsset, LibraryStats, PackStat, TagGraph, TagLink, TagNode, TriangleLeader, TypeStat,
};
pub use system::{
    ApiPreset, ApiPresets, AppFolder, AppInfo, AppPlace, AppPlaceArgs, CacheCleared,
    DownloadModelArgs, ModelRow, ModelsStatus, Reclaimed, StorageUsage, TaggerTest, WorkspacePack,
};
pub use tags::{
    AddTagArgs, IdentifyArgs, MappingApplied, MappingArgs, TagBatchAsset, TagBatchRequest,
    TagCount, TagIn, TagList, TagsArgs,
};

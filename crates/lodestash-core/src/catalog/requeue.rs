//! A model change, or a first model install, re-does the library (KANBAN R15, ADR-0045).
//!
//! A vector is searchable only by the model that made it — the query is embedded by the
//! installed model and looked up by that model's id (IDENTIFICATION-AND-SEARCH §5B) — and a
//! zero-shot tag is that model's reading of the vector (ADR-0043). So when a space's model id
//! changes, every vector of the old one is unsearchable and every zero-shot tag of the old one is
//! stale; and when SigLIP is first installed over a library tagged by file name, its pictures have
//! never been looked at by the zero-shot. Until R15 both waited for the asset to be asked about
//! again (re-identify, new bytes).
//!
//! The re-queue raises the pipeline's own flags, nothing else: `embedding_dirty` for an asset
//! whose vector is missing or another model's, `tags_dirty` for an asset whose zero-shot tags are
//! not the current model's. The stages then do the work at the lane's pace (ADR-0042), in the
//! focus order (UI-SPEC §3), and the tag stage replaces only its own producers' tags (ADR-0017) —
//! a person's and an agent's are never read or written here.
//!
//! It walks the library **by id window** ([`REQUEUE_WINDOW`] ids a transaction), so no one
//! transaction holds the writer for long, and it records in `catalog_meta` which model a space was
//! last re-queued for, so it runs once per model, not once per start.

use super::*;

/// How many asset ids one re-queue transaction covers. A window is a rowid range of `asset`, read
/// with one primary-key probe into `asset_embedding` (or `asset_tag`) per row: measured at 100k
/// assets in IDENTIFICATION-AND-SEARCH §9 (R15's rows).
pub const REQUEUE_WINDOW: i64 = 5_000;

/// Set one `catalog_meta` value.
const PUT_META: &str = "INSERT INTO catalog_meta (key, value) VALUES (?1, ?2)
                        ON CONFLICT(key) DO UPDATE SET value = excluded.value";

/// An embedding space: the vectors one model writes and one query encoder reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelSpace {
    /// SigLIP's: pictures, models (their multiview) and materials (their shader ball).
    Visual,
    /// CLAP's: clips.
    Audio,
}

impl ModelSpace {
    pub const ALL: [ModelSpace; 2] = [ModelSpace::Visual, ModelSpace::Audio];

    pub fn as_str(self) -> &'static str {
        match self {
            ModelSpace::Visual => "visual",
            ModelSpace::Audio => "audio",
        }
    }

    /// The media whose vector is this space's — its embed stage's queue (`StageKey::pending`).
    fn vector_media(self) -> &'static str {
        match self {
            ModelSpace::Visual => "'image', 'texture', 'sprite', 'model_3d', 'material'",
            ModelSpace::Audio => "'audio'",
        }
    }

    /// The media whose zero-shot tags are read off this space's vector (ADR-0043): pictures, and
    /// clips. Never a model's or a material's — their vector is our own render.
    fn zero_shot_media(self) -> &'static str {
        match self {
            ModelSpace::Visual => "'image', 'texture', 'sprite'",
            ModelSpace::Audio => "'audio'",
        }
    }

    fn embed_stage(self) -> StageKey {
        match self {
            ModelSpace::Visual => StageKey::VisualEmbed,
            ModelSpace::Audio => StageKey::AudioEmbed,
        }
    }

    fn tag_stage(self) -> StageKey {
        match self {
            ModelSpace::Visual => StageKey::Tags,
            ModelSpace::Audio => StageKey::AudioTags,
        }
    }

    /// `catalog_meta`: the model this space was last re-queued for.
    fn requeued_key(self) -> String {
        format!("requeued:{}", self.as_str())
    }

    /// `catalog_meta`: the model a re-index of this space is under way for, while one is.
    fn reindex_key(self) -> String {
        format!("reindex:{}", self.as_str())
    }

    /// SQL over `asset a`, `media_type mt`, `asset_file af`: what this space's stages still owe
    /// — a vector queued and not failed, or (for its zero-shot media) tags queued and not failed.
    /// `which` picks the half: the embed queue or the tag queue. Each half reads its own partial
    /// index (`idx_asset_dirty`, `idx_asset_tags_dirty`).
    fn owed(self, which: StageKey) -> String {
        let (flag, media) = if which == self.embed_stage() {
            ("a.embedding_dirty", self.vector_media())
        } else {
            ("a.tags_dirty", self.zero_shot_media())
        };
        format!(
            "SELECT a.id FROM asset a
               JOIN media_type mt ON mt.id = a.media_type_id
               JOIN asset_file af ON af.id = a.primary_file_id
              WHERE {flag} = 1 AND a.deleted_at IS NULL AND af.missing = 0
                AND mt.code IN ({media})
                AND NOT EXISTS (SELECT 1 FROM asset_stage_failure f
                                 WHERE f.asset_id = a.id AND f.stage = '{stage}')",
            stage = which.as_str()
        )
    }
}

/// The zero-shot that reads a space's vectors: the association source its tags are stored under
/// (`ai:siglip-zeroshot`) and the model id it records on them.
#[derive(Debug, Clone, Copy)]
pub struct ZeroShotOf<'a> {
    pub source: &'a str,
    pub model_id: &'a str,
}

/// What a space is now: the model its embedder loads, and the zero-shot over it, if that runs.
#[derive(Debug, Clone, Copy)]
pub struct SpaceModel<'a> {
    pub space: ModelSpace,
    pub model_id: &'a str,
    pub zero_shot: Option<ZeroShotOf<'a>>,
}

/// What one window raised.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Requeued {
    /// Assets whose vector was missing or another model's: `embedding_dirty` raised.
    pub vectors: usize,
    /// Assets whose zero-shot tags were not the current model's: `tags_dirty` raised.
    pub tags: usize,
}

impl Requeued {
    pub fn any(&self) -> bool {
        self.vectors + self.tags > 0
    }
}

impl Catalog {
    fn meta(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value FROM catalog_meta WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("catalog_meta {key}: {e}")))
    }

    /// The model `space` was last re-queued for ([`Self::finish_requeue`]); `None` before the
    /// first. A space whose model is this one has nothing to re-queue.
    pub fn requeued_for(&self, space: ModelSpace) -> Result<Option<String>> {
        self.meta(&space.requeued_key())
    }

    /// The model a re-index of `space` is under way for, while one is: set by a re-queue window
    /// that raised anything ([`Self::requeue_window`]), cleared by [`Self::end_reindex_if_done`].
    pub fn reindexing(&self, space: ModelSpace) -> Result<Option<String>> {
        self.meta(&space.reindex_key())
    }

    /// The largest asset id there is (0 for none) — where a re-queue's walk ends. An asset added
    /// after the walk began is queued anyway: a new asset's flags start raised.
    pub fn last_asset_id(&self) -> Result<i64> {
        self.conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM asset", [], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("last asset id: {e}")))
    }

    /// Re-queue the assets with ids in `(after, through]` for `now`, in **one** short
    /// transaction. Trashed ones too: no queue reads them while they are out of the library, and
    /// one restored after the walk (which runs once per model) is then re-done like the rest.
    ///
    ///
    /// - **vectors** — an asset of the space's media whose `embedding_dirty` is clear and that has
    ///   no vector of `now.model_id` (none, or only another model's): `embedding_dirty` raised.
    ///   The old vector stays until the new one replaces it ([`Self::upsert_embeddings`]); a
    ///   search in the new model's space never reads it (IDENTIFICATION-AND-SEARCH §5B).
    /// - **tags** — with a zero-shot: an asset of its media whose `tags_dirty` is clear and that
    ///   has no tag row of the zero-shot's source under its current model id: `tags_dirty` raised.
    ///   That is a zero-shot tag of another model, or none at all (tagged by file name before the
    ///   model was installed — or the zero-shot found no label, which is why this runs once per
    ///   model and not on every start).
    ///
    /// A window that raised anything also marks a re-index of the space under way for
    /// `now.model_id`, in the same transaction ([`Self::reindexing`]) — so a walk that a restart
    /// cut short, and whose next run finds those assets already queued, still has its mark.
    ///
    /// Nothing else is written: no tag, no vector, no status, no `updated_at`.
    pub fn requeue_window(
        &mut self,
        now: &SpaceModel<'_>,
        after: i64,
        through: i64,
    ) -> Result<Requeued> {
        let space = now.space;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| CoreError::Catalog(format!("requeue begin: {e}")))?;
        let vectors = tx
            .execute(
                &format!(
                    "UPDATE asset SET embedding_dirty = 1
                      WHERE id > ?1 AND id <= ?2 AND embedding_dirty = 0
                        AND media_type_id IN (SELECT id FROM media_type
                                               WHERE code IN ({media}))
                        AND NOT EXISTS (SELECT 1 FROM asset_embedding e
                                         WHERE e.asset_id = asset.id AND e.model_id = ?3)",
                    media = space.vector_media()
                ),
                params![after, through, now.model_id],
            )
            .map_err(|e| CoreError::Catalog(format!("requeue vectors: {e}")))?;
        let tags = match now.zero_shot {
            Some(zs) => tx
                .execute(
                    &format!(
                        "UPDATE asset SET tags_dirty = 1
                          WHERE id > ?1 AND id <= ?2 AND tags_dirty = 0
                            AND media_type_id IN (SELECT id FROM media_type
                                                   WHERE code IN ({media}))
                            AND NOT EXISTS (SELECT 1 FROM asset_tag t
                                             WHERE t.asset_id = asset.id
                                               AND t.source = ?3 AND t.model_id = ?4)",
                        media = space.zero_shot_media()
                    ),
                    params![after, through, zs.source, zs.model_id],
                )
                .map_err(|e| CoreError::Catalog(format!("requeue tags: {e}")))?,
            None => 0,
        };
        if vectors + tags > 0 {
            tx.execute(PUT_META, params![space.reindex_key(), now.model_id])
                .map_err(|e| CoreError::Catalog(format!("reindex start: {e}")))?;
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("requeue commit: {e}")))?;
        Ok(Requeued { vectors, tags })
    }

    /// The walk over `space` is done for `model_id`: record it, so the next start does not walk
    /// again.
    pub fn finish_requeue(&mut self, space: ModelSpace, model_id: &str) -> Result<()> {
        self.conn
            .execute(PUT_META, params![space.requeued_key(), model_id])
            .map(|_| ())
            .map_err(|e| CoreError::Catalog(format!("requeue finish: {e}")))
    }

    /// How many assets `space`'s stages still owe something: a vector, or (pictures, clips) their
    /// zero-shot tags — queued, file present, and not failed at that stage. What Settings' model
    /// row says while a re-index is under way ("re-indexing N assets for this model").
    pub fn space_owed(&self, space: ModelSpace) -> Result<i64> {
        self.conn
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM ({} UNION {})",
                    space.owed(space.embed_stage()),
                    space.owed(space.tag_stage())
                ),
                [],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("space owed: {e}")))
    }

    /// The re-index of `space` is over once its stages owe nothing: the mark goes, and the model
    /// row stops saying it. `true` when it went. Nothing to end is `false`.
    pub fn end_reindex_if_done(&mut self, space: ModelSpace) -> Result<bool> {
        if self.reindexing(space)?.is_none() {
            return Ok(false);
        }
        let owed: bool = self
            .conn
            .query_row(
                &format!(
                    "SELECT EXISTS ({}) OR EXISTS ({})",
                    space.owed(space.embed_stage()),
                    space.owed(space.tag_stage())
                ),
                [],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("space owes: {e}")))?;
        if owed {
            return Ok(false);
        }
        self.conn
            .execute(
                "DELETE FROM catalog_meta WHERE key = ?1",
                params![space.reindex_key()],
            )
            .map_err(|e| CoreError::Catalog(format!("reindex end: {e}")))?;
        Ok(true)
    }
}

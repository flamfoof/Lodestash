//! Per-stage failure state (M34, DATA-MODEL §8.1, ADR-0028) and the appraisal queues that read it.
//!
//! An appraisal stage that could not do its work for an asset says so here — which stage, what
//! kind of failure, why, when, and how many times it has tried. The asset's queue flag **stays
//! raised** (the work is not done) and the asset is **left out of that stage's queue** (the work
//! is not retried on every pass). Both halves matter: clearing the flag is how unread files came
//! to be recorded as finished (review R8), and leaving a failing row in the queue is how one
//! broken file was re-read once per idle turn for ever (review B3).

use super::*;

/// A stage of appraisal that can fail for one asset. The names are the wire's and the table's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StageKey {
    Metrics,
    Dependencies,
    Preview,
    AudioEmbed,
    AudioTags,
    VisualEmbed,
    Tags,
}

impl StageKey {
    pub const ALL: [StageKey; 7] = [
        StageKey::Metrics,
        StageKey::Dependencies,
        StageKey::Preview,
        StageKey::AudioEmbed,
        StageKey::AudioTags,
        StageKey::VisualEmbed,
        StageKey::Tags,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            StageKey::Metrics => "metrics",
            StageKey::Dependencies => "dependencies",
            StageKey::Preview => "preview",
            StageKey::AudioEmbed => "audio_embed",
            StageKey::AudioTags => "audio_tags",
            StageKey::VisualEmbed => "visual_embed",
            StageKey::Tags => "tags",
        }
    }

    pub fn parse(name: &str) -> Option<StageKey> {
        Self::ALL.into_iter().find(|s| s.as_str() == name)
    }

    /// Which rows are this stage's work: its queue, before failures and scope are applied. Over
    /// `asset a`, `media_type mt`, `asset_file af` and (previews) `asset_preview ap`.
    fn pending(self) -> &'static str {
        match self {
            StageKey::Metrics => "a.metrics_dirty = 1",
            StageKey::Dependencies => "a.deps_dirty = 1",
            // A model still inside its package is not listed (review B3): its bytes have no
            // stable path to key a preview on. It joins when its pack is extracted.
            StageKey::Preview => {
                "mt.code = 'model_3d' AND ap.asset_id IS NULL
                 AND (af.package_entry_id IS NULL OR af.workspace_rel IS NOT NULL)"
            }
            StageKey::AudioEmbed => "a.embedding_dirty = 1 AND mt.code = 'audio'",
            // Its own queue, and the only one that holds audio (review B5).
            StageKey::AudioTags => "a.tags_dirty = 1 AND mt.code = 'audio'",
            StageKey::VisualEmbed => {
                "a.embedding_dirty = 1
                 AND mt.code IN ('image', 'texture', 'sprite', 'model_3d', 'material')"
            }
            StageKey::Tags => "a.tags_dirty = 1 AND mt.code <> 'audio'",
        }
    }

    /// The embed queues read every file of an asset; the others its primary file. Kept as it was.
    fn any_file(self) -> bool {
        matches!(self, StageKey::AudioEmbed | StageKey::VisualEmbed)
    }
}

/// Why a stage failed, as a class. The reason line says the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FailureKind {
    /// The bytes are not where the catalog says they are: the library folder is not there, the
    /// file is not there, the archive is not there. Cleared when the library is seen again.
    Unreachable,
    /// The bytes are there and could not be used: undecodable, unparseable, too large to pull
    /// out of their package.
    Unreadable,
    /// The stage's own machinery failed: a render produced nothing, a model answered an error.
    Failed,
    /// **Not an error** (M37): a model with no geometry — an animation clip, an empty file — has
    /// nothing for a drawing stage (preview, visual embed) to draw. Recorded so the stage does not
    /// ask again on every pass, and left out of every failure count, the card marker and the
    /// failed-assets filter: there is nothing for the person to fix.
    NothingToDraw,
}

impl FailureKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FailureKind::Unreachable => "unreachable",
            FailureKind::Unreadable => "unreadable",
            FailureKind::Failed => "failed",
            FailureKind::NothingToDraw => "nothing_to_draw",
        }
    }

    /// Is it something that went wrong — counted, marked and offered for retry?
    pub fn is_error(self) -> bool {
        !matches!(self, FailureKind::NothingToDraw)
    }
}

/// SQL over `asset_stage_failure f`: the rows that are errors ([`FailureKind::is_error`]).
pub(super) const IS_ERROR: &str = "f.kind <> 'nothing_to_draw'";

/// One recorded failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageFailure {
    pub asset_id: i64,
    /// [`StageKey::as_str`].
    pub stage: String,
    /// [`FailureKind::as_str`].
    pub kind: String,
    pub reason: String,
    /// How many times the stage has tried and failed since the row was last cleared.
    pub attempts: i64,
    /// Unix seconds of the last attempt.
    pub failed_at: i64,
}

/// An asset's **content stamp** as SQL over `asset a`: the content hash, size and mtime of its
/// primary file, as one string. Two reads that give the same stamp read the same bytes, as far
/// as the catalog knows — a crawl that sees a file change moves at least one of the three.
const STAMP_SQL: &str = "(SELECT COALESCE(a.content_hash, '') || ':' || COALESCE(pf.size_bytes, '')
                                 || ':' || COALESCE(pf.mtime, '')
                            FROM asset_file pf WHERE pf.id = a.primary_file_id)";

/// SQL over `asset a` and `media_type mt`: a picture or a clip whose vector its embed stage has
/// still to make — queued there, and not failed there. The media whose zero-shot tags are read off
/// their own vector (ADR-0043); a model's and a material's tags never are.
const VECTOR_TO_COME: &str = "a.embedding_dirty = 1
     AND mt.code IN ('image', 'texture', 'sprite', 'audio')
     AND NOT EXISTS (SELECT 1 FROM asset_stage_failure v
                      WHERE v.asset_id = a.id AND v.stage IN ('visual_embed', 'audio_embed'))";

/// The longest reason line kept. A decoder's error can carry a whole path twice.
const REASON_MAX: usize = 300;

/// `AND a.id NOT IN (…)` for the ids a pass has already looked at; empty for none.
fn skip_clause(skip: &[i64]) -> String {
    if skip.is_empty() {
        return String::new();
    }
    format!(
        "AND a.id NOT IN ({})",
        skip.iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// `SELECT {select}` over the assets an identification pass still has work for — live, their file
/// present, and queued for an embedding or for tags by a stage that has not failed on them —
/// narrowed by `clause` (`AND …` over `asset a`).
fn identify_pending_sql(select: &str, clause: &str) -> String {
    format!(
        "SELECT {select}
           FROM asset a
           JOIN media_type mt ON mt.id = a.media_type_id
           JOIN asset_file af ON af.id = a.primary_file_id
          WHERE a.deleted_at IS NULL AND af.missing = 0
            AND ((a.embedding_dirty = 1
                  AND mt.code IN ('image', 'texture', 'sprite', 'model_3d',
                                  'material', 'audio')
                  AND NOT EXISTS (SELECT 1 FROM asset_stage_failure f
                                   WHERE f.asset_id = a.id
                                     AND f.stage IN ('visual_embed', 'audio_embed')))
              OR (a.tags_dirty = 1
                  AND NOT EXISTS (SELECT 1 FROM asset_stage_failure f
                                   WHERE f.asset_id = a.id
                                     AND f.stage IN ('tags', 'audio_tags'))))
          {clause}"
    )
}

fn id_list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

impl Catalog {
    /// One stage's queue within `scope`: the rows whose flag is raised, that are live and not
    /// marked missing, and that the stage has **not** already failed on.
    ///
    /// Every appraisal queue is this one query. They were seven copies, and each learned its
    /// rules separately — scope (twice), the in-pack preview, and now failures.
    pub(super) fn stage_queue(
        &self,
        stage: StageKey,
        skip: &[i64],
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        self.queue(stage, stage.pending(), skip, limit, scope)
    }

    /// A tag stage's queue — [`StageKey::Tags`] or [`StageKey::AudioTags`] — without the pictures
    /// and clips whose vector is still to come: queued for their embed stage, which has not failed
    /// on them (KANBAN R13, ADR-0043). Their zero-shot tags are scored off that vector, so they
    /// wait for it rather than encode the asset a second time. What the tag stages read whenever a
    /// zero-shot tagger runs; with none, nothing waits, and [`Self::assets_needing_tags_within`]
    /// is the queue.
    pub fn tag_queue_after_vectors(
        &self,
        stage: StageKey,
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        debug_assert!(matches!(stage, StageKey::Tags | StageKey::AudioTags));
        let pending = format!("{} AND NOT ({VECTOR_TO_COME})", stage.pending());
        self.queue(stage, &pending, &[], limit, scope)
    }

    /// The rows `pending` selects that `stage` has not failed on, as jobs — [`Self::stage_queue`]
    /// for a stage's own queue, and the re-measure queue, which is the metrics stage's second.
    pub(super) fn queue(
        &self,
        stage: StageKey,
        pending: &str,
        skip: &[i64],
        limit: usize,
        scope: &AppraiseScope,
    ) -> Result<Vec<VisualEmbedJob>> {
        let what = stage.as_str();
        let sql = format!(
            "SELECT a.id,
                    CASE WHEN af.workspace_rel IS NULL AND af.package_entry_id IS NULL
                         THEN s.root_path || '/' || af.rel_path END,
                    af.workspace_rel, a.media_type_id, a.source_id, mt.code,
                    pk.package_path, pe.tar_offset, pe.size_bytes, af.ext, s.root_path,
                    {STAMP_SQL}
             FROM asset a
             JOIN media_type mt   ON mt.id = a.media_type_id
             JOIN import_source s ON s.id = a.source_id
             JOIN asset_file af   ON {file}
             LEFT JOIN package_entry pe ON pe.id = af.package_entry_id
             LEFT JOIN package pk       ON pk.id = pe.package_id
             LEFT JOIN asset_preview ap ON ap.asset_id = a.id
             WHERE a.deleted_at IS NULL
               AND af.missing = 0
               AND {pending}
               AND NOT EXISTS (SELECT 1 FROM asset_stage_failure f
                                WHERE f.asset_id = a.id AND f.stage = '{what}')
               {skip}
             {scope}
             {order} LIMIT ?1",
            file = if stage.any_file() {
                "af.asset_id = a.id"
            } else {
                "af.id = a.primary_file_id"
            },
            skip = skip_clause(skip),
            scope = scope.clause("a"),
            order = self.appraise_focus.order_by("a.id"),
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("{what} queue prep: {e}")))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(VisualEmbedJob {
                    asset_id: r.get(0)?,
                    disk_path: r.get(1)?,
                    workspace_rel: r.get(2)?,
                    media_type_id: r.get(3)?,
                    source_id: r.get(4)?,
                    media_code: r.get(5)?,
                    pack_path: r.get(6)?,
                    pack_offset: r.get(7)?,
                    pack_size: r.get(8)?,
                    ext: r.get(9)?,
                    source_root: r.get(10)?,
                    stamp: r.get::<_, Option<String>>(11)?.unwrap_or_default(),
                })
            })
            .map_err(|e| CoreError::Catalog(format!("{what} queue query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("{what} queue row: {e}")))
    }

    /// Is `asset_id` still live with the content `stamp` names ([`VisualEmbedJob::stamp`])?
    ///
    /// What a store phase asks before it writes a result that was computed away from the catalog
    /// (review B7): `false` when a scan has recorded other bytes for the file since the job was
    /// read, or the asset was removed or deleted — the result is about something that is no
    /// longer there, and writing it would also clear a flag the scan raised for the new bytes.
    pub fn stamp_is_current(&self, asset_id: i64, stamp: &str) -> Result<bool> {
        self.conn
            .query_row(
                &format!(
                    "SELECT EXISTS (SELECT 1 FROM asset a
                                     WHERE a.id = ?1 AND a.deleted_at IS NULL
                                       AND {STAMP_SQL} = ?2)"
                ),
                params![asset_id, stamp],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("content stamp: {e}")))
    }

    /// How many assets in `scope` an identification pass still has work for: live, their file
    /// present, and queued for an embedding or for tags by a stage that has not failed on them.
    /// What a pass's job counts down from (it used to report `total: 0` for its whole life).
    pub fn identify_pending_within(&self, scope: &AppraiseScope) -> Result<i64> {
        self.conn
            .query_row(
                &identify_pending_sql("COUNT(*)", &scope.clause("a")),
                [],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("identify pending: {e}")))
    }

    /// Which of `ids` an identification pass still has work for — [`Self::identify_pending_within`]
    /// over a handful of assets, by primary key. What a kick asks after each unit, so its job's
    /// `done` moves by what that unit finished instead of by a count of the whole backlog (58 ms a
    /// unit at 100k assets; KANBAN R10).
    pub fn identify_pending_among(&self, ids: &[i64]) -> Result<Vec<i64>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = identify_pending_sql("a.id", &format!("AND a.id IN ({})", id_list(ids)));
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| CoreError::Catalog(format!("identify pending among prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("identify pending among: {e}")))?;
        rows.collect::<std::result::Result<Vec<i64>, _>>()
            .map_err(|e| CoreError::Catalog(format!("identify pending among row: {e}")))
    }

    /// Record that `stage` failed for `asset_id` — or failed again. The asset's queue flag is not
    /// touched: the work is still owed, and [`Self::stage_queue`] leaves the asset out until the
    /// row is cleared.
    pub fn record_stage_failure(
        &self,
        asset_id: i64,
        stage: StageKey,
        kind: FailureKind,
        reason: &str,
    ) -> Result<()> {
        let reason: String = reason.trim().chars().take(REASON_MAX).collect();
        self.conn
            .execute(
                "INSERT INTO asset_stage_failure
                    (asset_id, stage, kind, reason, attempts, failed_at)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5)
                 ON CONFLICT(asset_id, stage) DO UPDATE SET
                    kind = excluded.kind, reason = excluded.reason,
                    attempts = attempts + 1, failed_at = excluded.failed_at",
                params![asset_id, stage.as_str(), kind.as_str(), reason, unix_now()],
            )
            .map_err(|e| CoreError::Catalog(format!("record stage failure: {e}")))?;
        Ok(())
    }

    /// Forget that `stage` failed for `asset_id`. `true` when there was something to forget.
    pub fn clear_stage_failure(&self, asset_id: i64, stage: StageKey) -> Result<bool> {
        self.conn
            .execute(
                "DELETE FROM asset_stage_failure WHERE asset_id = ?1 AND stage = ?2",
                params![asset_id, stage.as_str()],
            )
            .map(|n| n > 0)
            .map_err(|e| CoreError::Catalog(format!("clear stage failure: {e}")))
    }

    /// The failures recorded for one asset, in stage order.
    pub fn stage_failures_of(&self, asset_id: i64) -> Result<Vec<StageFailure>> {
        let mut all = self.stage_failure_rows("WHERE f.asset_id = ?1", params![asset_id])?;
        all.sort_by_key(|f| StageKey::ALL.iter().position(|s| s.as_str() == f.stage));
        Ok(all)
    }

    /// Failures of live assets, newest first, with each asset's name — `stage` narrows to one.
    /// Only errors: a model with nothing to draw is not listed.
    pub fn list_stage_failures(
        &self,
        stage: Option<StageKey>,
        limit: usize,
    ) -> Result<Vec<(StageFailure, String)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.asset_id, f.stage, f.kind, f.reason, f.attempts, f.failed_at, a.name
                   FROM asset_stage_failure f
                   JOIN asset a ON a.id = f.asset_id
                  WHERE a.deleted_at IS NULL AND (?1 IS NULL OR f.stage = ?1)
                    AND f.kind <> 'nothing_to_draw'
                  ORDER BY f.failed_at DESC, f.asset_id, f.stage
                  LIMIT ?2",
            )
            .map_err(|e| CoreError::Catalog(format!("stage failures prep: {e}")))?;
        let rows = stmt
            .query_map(params![stage.map(StageKey::as_str), limit as i64], |r| {
                Ok((failure_from(r)?, r.get(6)?))
            })
            .map_err(|e| CoreError::Catalog(format!("stage failures query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("stage failures row: {e}")))
    }

    /// How many live assets have a failure, per `(stage, kind)`.
    pub fn stage_failure_counts(&self) -> Result<Vec<(String, String, i64)>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT f.stage, f.kind, COUNT(*)
                   FROM asset_stage_failure f
                   JOIN asset a ON a.id = f.asset_id
                  WHERE a.deleted_at IS NULL AND f.kind <> 'nothing_to_draw'
                  GROUP BY f.stage, f.kind
                  ORDER BY f.stage, f.kind",
            )
            .map_err(|e| CoreError::Catalog(format!("stage failure counts prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|e| CoreError::Catalog(format!("stage failure counts query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("stage failure counts row: {e}")))
    }

    /// How many live assets have at least one failure — an error, not "nothing to draw".
    pub fn failed_asset_count(&self) -> Result<i64> {
        self.count_failed(IS_ERROR)
    }

    /// How many live assets a stage has stopped on for any reason — an error, or nothing to
    /// draw. What the Identify estimate leaves out of the work still to do.
    pub fn stopped_asset_count(&self) -> Result<i64> {
        self.count_failed("1")
    }

    fn count_failed(&self, which: &str) -> Result<i64> {
        self.conn
            .query_row(
                &format!(
                    "SELECT COUNT(DISTINCT f.asset_id)
                       FROM asset_stage_failure f
                       JOIN asset a ON a.id = f.asset_id
                      WHERE a.deleted_at IS NULL AND {which}"
                ),
                [],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("failed asset count: {e}")))
    }

    /// The live assets with at least one failure that is an error — the failed-assets filter.
    pub fn failed_asset_ids(&self) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT DISTINCT f.asset_id
                   FROM asset_stage_failure f
                   JOIN asset a ON a.id = f.asset_id
                  WHERE a.deleted_at IS NULL AND {IS_ERROR}"
            ))
            .map_err(|e| CoreError::Catalog(format!("failed asset ids: {e}")))?;
        let rows = stmt
            .query_map([], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("failed asset ids: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("failed asset ids: {e}")))
    }

    /// For each of `ids` that has any: the stages that failed on it with an error, in stage
    /// order — what a card marks (`AssetSummary.failed_stages`).
    pub fn failed_stages_for(
        &self,
        ids: &[i64],
    ) -> Result<std::collections::HashMap<i64, Vec<String>>> {
        let mut out: std::collections::HashMap<i64, Vec<String>> = Default::default();
        for chunk in ids.chunks(500) {
            let mut stmt = self
                .conn
                .prepare(&format!(
                    "SELECT f.asset_id, f.stage FROM asset_stage_failure f
                      WHERE f.asset_id IN ({}) AND {IS_ERROR}",
                    id_list(chunk)
                ))
                .map_err(|e| CoreError::Catalog(format!("failed stages: {e}")))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| CoreError::Catalog(format!("failed stages: {e}")))?;
            for row in rows {
                let (id, stage) =
                    row.map_err(|e| CoreError::Catalog(format!("failed stages: {e}")))?;
                out.entry(id).or_default().push(stage);
            }
        }
        for stages in out.values_mut() {
            stages.sort_by_key(|s| StageKey::ALL.iter().position(|k| k.as_str() == s));
        }
        Ok(out)
    }

    /// The person's retry: forget the failures of `ids` (`None`: of every asset), for one stage
    /// or all of them. The flags were never cleared, so the next pass takes the assets up again.
    /// Returns how many failure rows went. Retrying *every* asset leaves "nothing to draw" alone —
    /// it is not an error, and drawing an animation clip again finds nothing again; named
    /// assets are retried whole.
    pub fn retry_stage_failures(
        &self,
        ids: Option<&[i64]>,
        stage: Option<StageKey>,
    ) -> Result<usize> {
        let stage = stage.map(StageKey::as_str);
        let run = |only: &str| {
            self.conn
                .execute(
                    &format!(
                        "DELETE FROM asset_stage_failure
                          WHERE (?1 IS NULL OR stage = ?1) {only}"
                    ),
                    params![stage],
                )
                .map_err(|e| CoreError::Catalog(format!("retry stage failures: {e}")))
        };
        match ids {
            None => run("AND kind <> 'nothing_to_draw'"),
            Some(ids) => {
                let mut n = 0;
                // Chunked IN-lists keep the statement bounded for a huge selection.
                for chunk in ids.chunks(500) {
                    n += run(&format!("AND asset_id IN ({})", id_list(chunk)))?;
                }
                Ok(n)
            }
        }
    }

    /// A library was seen again: what could not be reached in it may be reachable now. Its
    /// `unreachable` failures go, and the next pass tries those assets once more.
    pub fn clear_unreachable_failures(&self, source_id: i64) -> Result<usize> {
        self.conn
            .execute(
                "DELETE FROM asset_stage_failure
                  WHERE kind = 'unreachable'
                    AND asset_id IN (SELECT id FROM asset WHERE source_id = ?1)",
                params![source_id],
            )
            .map_err(|e| CoreError::Catalog(format!("clear unreachable failures: {e}")))
    }

    fn stage_failure_rows(
        &self,
        filter: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<StageFailure>> {
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT f.asset_id, f.stage, f.kind, f.reason, f.attempts, f.failed_at
                   FROM asset_stage_failure f {filter}"
            ))
            .map_err(|e| CoreError::Catalog(format!("stage failure prep: {e}")))?;
        let rows = stmt
            .query_map(args, failure_from)
            .map_err(|e| CoreError::Catalog(format!("stage failure query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("stage failure row: {e}")))
    }
}

fn failure_from(r: &rusqlite::Row) -> rusqlite::Result<StageFailure> {
    Ok(StageFailure {
        asset_id: r.get(0)?,
        stage: r.get(1)?,
        kind: r.get(2)?,
        reason: r.get(3)?,
        attempts: r.get(4)?,
        failed_at: r.get(5)?,
    })
}

/// Forget every failure of `asset_id`, inside a transaction that is changing what the asset is.
pub(super) fn forget_failures(tx: &rusqlite::Transaction, asset_id: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM asset_stage_failure WHERE asset_id = ?1",
        params![asset_id],
    )
    .map_err(|e| CoreError::Catalog(format!("forget failures: {e}")))?;
    Ok(())
}

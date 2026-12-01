//! Resident embedding snapshots (v1 plan S09).
//!
//! A KNN query needs every vector of one model in memory. Loading them per query — which
//! `ServerState::similar` and `hybrid_search` both did — reads the whole embedding table and
//! rebuilds the index for every "more like this", and the desktop's own cache was dropped on each
//! library reload. So the vectors are loaded once per **generation** (M30) and shared for the life
//! of the process.
//!
//! Two rules make a resident copy safe:
//!
//! - **Staleness is a fact in the catalog, not an event.** The generation moves inside the
//!   embedding write's transaction, so a headless process sees a GUI process's write; no
//!   notification crosses process boundaries and none is needed.
//! - **Eligibility is not cached.** Trash, status, sources and tags change constantly and have
//!   nothing to do with the vectors; the caller passes the ids that are eligible *now*, and scoring
//!   happens over that set ([`crate::vector::BruteForceIndex::knn_eligible`]).
//!
//! **A bounded rebuild while appraisal writes (S9, M12).** Every embedding write moves the
//! generation, and an appraisal writes one slice after another — so every AI search during a first
//! appraisal rebuilt the snapshot: at 100k assets about [`snapshot_builds`]-per-query, each a read
//! of every vector of the model (IDENTIFICATION-AND-SEARCH §9 has the numbers). A catalog can
//! therefore bound how often a model's snapshot is rebuilt ([`Catalog::bound_snapshot_rebuilds`];
//! the engine's reader does, at [`crate::catalog::SNAPSHOT_REBUILD_EVERY`]): a snapshot younger
//! than the bound is served although the generation has moved, and the next query after the bound
//! rebuilds it. Its staleness is of the same class as the eligibility rule above, and safe for the
//! same reason: what can be stale is only the **vectors** — an asset embedded in the last few
//! seconds is not yet ranked, or is ranked by the vector it had — never **which assets may be
//! returned**, which is read fresh on every query. A quiet catalog's generation does not move, so
//! nothing is stale; without a bound (the default) every moved generation rebuilds at once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::*;
use crate::vector::BruteForceIndex;

/// One model's vectors as of one generation. Immutable: a new generation builds a new snapshot and
/// replaces the entry, so a query already holding this one keeps a consistent view.
pub struct EmbeddingSnapshot {
    pub model_id: String,
    pub generation: i64,
    pub index: BruteForceIndex,
}

impl EmbeddingSnapshot {
    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }
}

/// How many snapshots one process keeps. A visual and an audio model are the working set; a third
/// is a model being replaced. Beyond that the least recently used is dropped rather than holding
/// ~150 MiB per 50k x 768 model for a space nothing is querying.
const MAX_RESIDENT: usize = 3;

type Key = (String, String);

/// How often the engine's reader rebuilds one model's snapshot while its generation keeps moving
/// (S9): at most once per this, serving the last snapshot in between.
pub const SNAPSHOT_REBUILD_EVERY: Duration = Duration::from_secs(10);

struct Resident {
    snapshot: Arc<EmbeddingSnapshot>,
    /// Monotonic tick of the last read, for the eviction above.
    used: u64,
    /// When it was built, for the rebuild bound.
    built: Instant,
}

#[derive(Default)]
struct Cache {
    resident: HashMap<Key, Resident>,
    tick: u64,
    /// Per catalog file: rebuild a model's snapshot at most once per this ([`Catalog::bound_snapshot_rebuilds`]).
    bounds: HashMap<String, Duration>,
}

/// A set of resident snapshots. The process has one ([`cache`]), which every catalog handle
/// shares; a test that asserts *which* snapshot a query was served takes one of its own
/// ([`SnapshotCache::private`]), because the tests running beside it in the same process fill the
/// shared one and evict from it (KANBAN R16).
pub(crate) struct SnapshotCache(Mutex<Cache>);

impl SnapshotCache {
    /// A cache no other catalog handle uses.
    #[cfg(test)]
    pub(crate) fn private() -> Self {
        Self(Mutex::new(Cache::default()))
    }

    /// The cache, whoever held it last. A snapshot is built while this is held (so the waiters
    /// behind it find the fresh one), and it enters the cache only after it is whole: a build
    /// that panicked left the cache as it was. Panicking on the poison instead would fail every
    /// later semantic search in the process — the cache is shared — until a restart.
    fn lock(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Poison the cache's lock, as a panic while it was held would.
    #[cfg(test)]
    pub(crate) fn poison(&self) {
        let panicked = std::thread::scope(|s| {
            s.spawn(|| {
                let _held = self.0.lock().unwrap();
                panic!("a holder of the snapshot cache panics");
            })
            .join()
        });
        assert!(panicked.is_err() && self.0.is_poisoned());
    }
}

fn cache() -> &'static SnapshotCache {
    static CACHE: OnceLock<SnapshotCache> = OnceLock::new();
    CACHE.get_or_init(|| SnapshotCache(Mutex::new(Cache::default())))
}

/// Drop every resident snapshot — for a test that needs a cold process. Nothing in the app calls it.
pub fn clear_resident_snapshots() {
    cache().lock().resident.clear();
}

/// Drop the resident snapshots of the catalog at `path` — the file was replaced (a restore,
/// ADR-0041), so a generation number it held means nothing for the new one.
pub fn forget_resident_snapshots(path: &Path) {
    let db = std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned();
    cache().lock().resident.retain(|(k, _), _| *k != db);
}

/// How many snapshots are resident right now (tests, and the memory report).
pub fn resident_snapshot_count() -> usize {
    cache().lock().resident.len()
}

/// How many times a query was answered from a snapshot older than the generation, inside the
/// rebuild bound (S9) — the measurement's other counter.
pub fn stale_snapshot_serves() -> u64 {
    STALE.load(std::sync::atomic::Ordering::Relaxed)
}

static STALE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many snapshots this process has built from the catalog — every model, every catalog. A
/// measurement's counter (the scale rehearsal, M12): each build reads every vector of a model.
pub fn snapshot_builds() -> u64 {
    BUILDS.load(std::sync::atomic::Ordering::Relaxed)
}

static BUILDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Catalog {
    /// This model's embedding generation (M30). `0` when the model has never been written, which is
    /// a generation like any other — a snapshot of nothing is still a correct answer.
    pub fn embedding_generation(&self, model_id: &str) -> Result<i64> {
        self.conn
            .query_row(
                "SELECT generation FROM embedding_generation WHERE model_id = ?1",
                params![model_id],
                |r| r.get(0),
            )
            .optional()
            .map(|g| g.unwrap_or(0))
            .map_err(|e| CoreError::Catalog(format!("embedding generation: {e}")))
    }

    /// Rebuild a model's snapshot of this catalog at most once per `every` while its generation
    /// keeps moving, serving the last one in between (S9; the module's doc says why that is
    /// safe). Process-wide for this catalog file; `Duration::ZERO` — the default — rebuilds on
    /// every moved generation. An in-memory catalog caches nothing, so it has no bound.
    pub fn bound_snapshot_rebuilds(&self, every: Duration) {
        self.bound_snapshot_rebuilds_in(cache(), every);
    }

    /// [`Self::bound_snapshot_rebuilds`] in `cache`.
    pub(crate) fn bound_snapshot_rebuilds_in(&self, cache: &SnapshotCache, every: Duration) {
        if let Some(db) = self.db_path.as_ref() {
            let db = db.to_string_lossy().into_owned();
            let mut guard = cache.lock();
            if every.is_zero() {
                guard.bounds.remove(&db);
            } else {
                guard.bounds.insert(db, every);
            }
        }
    }

    /// The resident snapshot of `model_id`, built if this generation has not been loaded yet —
    /// or, under a rebuild bound ([`Self::bound_snapshot_rebuilds`]), the resident one while it is
    /// younger than the bound.
    ///
    /// The generation and the vectors are read in one transaction, so a write landing mid-load
    /// cannot produce a snapshot labelled with a generation it does not contain. Concurrent misses
    /// serialise on the cache and load once. An in-memory catalog shares nothing and always builds
    /// its own — two tests must never see each other's vectors.
    pub fn embedding_snapshot(&self, model_id: &str) -> Result<Arc<EmbeddingSnapshot>> {
        self.embedding_snapshot_in(cache(), model_id)
    }

    /// [`Self::embedding_snapshot`] out of `cache`.
    pub(crate) fn embedding_snapshot_in(
        &self,
        cache: &SnapshotCache,
        model_id: &str,
    ) -> Result<Arc<EmbeddingSnapshot>> {
        let Some(db) = self
            .db_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
        else {
            return Ok(Arc::new(self.build_snapshot(model_id)?));
        };
        let generation = self.embedding_generation(model_id)?;
        let mut guard = cache.lock();
        let bound = guard.bounds.get(&db).copied().unwrap_or(Duration::ZERO);
        let key: Key = (db, model_id.to_string());
        guard.tick += 1;
        let tick = guard.tick;
        if let Some(resident) = guard.resident.get_mut(&key) {
            if resident.snapshot.generation == generation {
                resident.used = tick;
                return Ok(resident.snapshot.clone());
            }
            if resident.built.elapsed() < bound {
                resident.used = tick;
                STALE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return Ok(resident.snapshot.clone());
            }
        }
        // Built while holding the cache: every waiter behind this one finds the fresh snapshot
        // rather than starting a second read of the same table.
        let snapshot = Arc::new(self.build_snapshot(model_id)?);
        guard.resident.insert(
            key,
            Resident {
                snapshot: snapshot.clone(),
                used: tick,
                built: Instant::now(),
            },
        );
        while guard.resident.len() > MAX_RESIDENT {
            let Some(oldest) = guard
                .resident
                .iter()
                .min_by_key(|(_, r)| r.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            guard.resident.remove(&oldest);
        }
        Ok(snapshot)
    }

    /// Read the generation and the vectors under one read transaction, so the pair is consistent —
    /// the caller's, when one is open ([`Self::read_txn`]).
    fn build_snapshot(&self, model_id: &str) -> Result<EmbeddingSnapshot> {
        let (generation, items) = self.read_txn(|tx| {
            let generation: i64 = tx
                .query_row(
                    "SELECT generation FROM embedding_generation WHERE model_id = ?1",
                    params![model_id],
                    |r| r.get(0),
                )
                .optional()
                .map(|g| g.unwrap_or(0))
                .map_err(|e| CoreError::Catalog(format!("snapshot generation: {e}")))?;
            let mut stmt = tx
                .prepare(
                    "SELECT e.asset_id, e.embedding
                       FROM asset_embedding e
                      WHERE e.model_id = ?1",
                )
                .map_err(|e| CoreError::Catalog(format!("snapshot prep: {e}")))?;
            let rows = stmt
                .query_map(params![model_id], |r| {
                    let id: i64 = r.get(0)?;
                    let blob: Vec<u8> = r.get(1)?;
                    Ok((id, decode_vector(&blob)))
                })
                .map_err(|e| CoreError::Catalog(format!("snapshot query: {e}")))?;
            let items = rows
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|e| CoreError::Catalog(format!("snapshot row: {e}")))?;
            Ok((generation, items))
        })?;
        BUILDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        tracing::debug!(
            model = %model_id,
            generation,
            vectors = items.len(),
            "embedding snapshot built"
        );
        Ok(EmbeddingSnapshot {
            model_id: model_id.to_string(),
            generation,
            index: BruteForceIndex::new(items),
        })
    }

    /// The assets a vector search may return right now: live, and of `media_type_id` when one is
    /// given. Deliberately not part of the snapshot — trash and facets move on their own clock.
    pub fn eligible_for_search(
        &self,
        media_type_id: Option<i64>,
    ) -> Result<std::collections::HashSet<i64>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id FROM asset
                  WHERE deleted_at IS NULL AND (?1 IS NULL OR media_type_id = ?1)",
            )
            .map_err(|e| CoreError::Catalog(format!("eligible prep: {e}")))?;
        let rows = stmt
            .query_map(params![media_type_id], |r| r.get(0))
            .map_err(|e| CoreError::Catalog(format!("eligible query: {e}")))?;
        rows.collect::<std::result::Result<std::collections::HashSet<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("eligible row: {e}")))
    }
}

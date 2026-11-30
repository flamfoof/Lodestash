//! One asset's file relinked by hand (UI-SPEC §11.1 "Missing files"; ENGINE-API §2
//! `relink_asset`): the person's answer to what a scan could not decide.
//!
//! A scan follows a file's bytes by itself (DATA-MODEL §6.1). What it leaves `missing` is what it
//! could not single out — byte-identical files moved together, a file whose new place became an
//! asset of its own, a file moved while nothing scanned. The person points the asset at a file;
//! **identity follows content** ([ADR-0025](../../../../docs/decisions/ADR-0025-identity-follows-content.md)),
//! so the file must hold exactly the bytes the asset was catalogued with. A different file is a
//! different asset and is refused; a path another asset holds is taken only from an untouched
//! duplicate — the same take-over a scan makes in step 6, chosen here by the person.
//!
//! Catalog-only: no file is read here (the engine hashes the candidate) and none is moved.

use super::moves::{people_touched, untouched};
use super::*;

/// One asset a scan could not find (`asset_file.missing = 1`): loose, live, in one library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingFile {
    pub asset_id: i64,
    pub name: String,
    /// Where the catalog last had it, relative to the library's root.
    pub rel_path: String,
    pub media_type: String,
    pub size_bytes: Option<i64>,
}

/// What a relink of one asset is judged on, from the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelinkSubject {
    pub asset_id: i64,
    pub name: String,
    pub source_id: i64,
    pub source_name: String,
    pub root_path: String,
    /// `available | paused | unavailable`.
    pub source_state: String,
    /// Its primary file's path, relative to the root.
    pub rel_path: String,
    /// A scan flagged the file missing.
    pub missing: bool,
    pub in_pack: bool,
    pub trashed: bool,
    /// The BLAKE3 the asset was catalogued with; `None` when never read.
    pub content_hash: Option<String>,
}

/// The file an asset would be pointed at: a path inside its library, and what the engine read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelinkPlace {
    /// Relative to the library's root, `/`-separated.
    pub rel_path: String,
    pub size_bytes: i64,
    pub mtime: i64,
    /// BLAKE3 of the file's bytes, as the crawler writes it.
    pub content_hash: String,
}

/// The catalog's half of a verdict (the engine checks the subject and the place first).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelinkJudgement {
    /// The same bytes, at a path no row holds: the asset moves there.
    Same,
    /// The same bytes, at a path an untouched duplicate of it holds: the asset moves there and the
    /// duplicate's row is removed (its machine-made data with it).
    Absorbs { asset_id: i64, name: String },
    /// Other bytes than the asset was catalogued with.
    Different,
    /// The asset was never read, so nothing can say the file is the same one.
    Unverified,
    /// Another asset holds the path and is not an untouched duplicate (it carries user data, is
    /// in the Trash or a pack, or holds other bytes).
    Held { asset_id: i64, name: String },
}

impl RelinkJudgement {
    /// Whether [`Catalog::relink_asset`] writes on this judgement.
    pub fn writes(&self) -> bool {
        matches!(self, Self::Same | Self::Absorbs { .. })
    }
}

impl Catalog {
    /// A library's missing files, by path: at most `limit`, and how many there are in all.
    pub fn missing_files(&self, source_id: i64, limit: usize) -> Result<(usize, Vec<MissingFile>)> {
        let err = |e: rusqlite::Error| CoreError::Catalog(format!("missing files: {e}"));
        const WHERE: &str = "a.source_id = ?1 AND a.package_id IS NULL AND a.deleted_at IS NULL
                             AND a.file_deleted_at IS NULL AND af.missing = 1";
        let total: i64 = self
            .conn
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM asset a JOIN asset_file af ON af.id = a.primary_file_id
                      WHERE {WHERE}"
                ),
                params![source_id],
                |r| r.get(0),
            )
            .map_err(err)?;
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT a.id, a.name, af.rel_path, mt.code, af.size_bytes
                   FROM asset a
                   JOIN asset_file af ON af.id = a.primary_file_id
                   JOIN media_type mt ON mt.id = a.media_type_id
                  WHERE {WHERE}
                  ORDER BY af.rel_path, a.id
                  LIMIT ?2"
            ))
            .map_err(err)?;
        let rows = stmt
            .query_map(params![source_id, limit as i64], |r| {
                Ok(MissingFile {
                    asset_id: r.get(0)?,
                    name: r.get(1)?,
                    rel_path: r.get(2)?,
                    media_type: r.get(3)?,
                    size_bytes: r.get(4)?,
                })
            })
            .map_err(err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(err)?;
        Ok((total.max(0) as usize, rows))
    }

    /// How many missing files each library has (libraries with none are absent).
    pub fn missing_file_counts(&self) -> Result<HashMap<i64, usize>> {
        let err = |e: rusqlite::Error| CoreError::Catalog(format!("missing counts: {e}"));
        let mut stmt = self
            .conn
            .prepare(
                "SELECT a.source_id, COUNT(*)
                   FROM asset a JOIN asset_file af ON af.id = a.primary_file_id
                  WHERE a.package_id IS NULL AND a.deleted_at IS NULL
                    AND a.file_deleted_at IS NULL AND af.missing = 1
                  GROUP BY a.source_id",
            )
            .map_err(err)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(err)?;
        rows.map(|r| r.map(|(s, n)| (s, n.max(0) as usize)))
            .collect::<std::result::Result<_, _>>()
            .map_err(err)
    }

    /// What a relink of `asset_id` is judged on; `None` for an unknown asset.
    pub fn relink_subject(&self, asset_id: i64) -> Result<Option<RelinkSubject>> {
        self.conn
            .query_row(
                "SELECT a.id, a.name, s.id, s.name, s.root_path, s.state, af.rel_path, af.missing,
                        a.package_id IS NOT NULL, a.deleted_at IS NOT NULL, a.content_hash
                   FROM asset a
                   JOIN asset_file af    ON af.id = a.primary_file_id
                   JOIN import_source s  ON s.id = a.source_id
                  WHERE a.id = ?1",
                params![asset_id],
                |r| {
                    Ok(RelinkSubject {
                        asset_id: r.get(0)?,
                        name: r.get(1)?,
                        source_id: r.get(2)?,
                        source_name: r.get(3)?,
                        root_path: r.get(4)?,
                        source_state: r.get(5)?,
                        rel_path: r.get(6)?,
                        missing: r.get(7)?,
                        in_pack: r.get(8)?,
                        trashed: r.get(9)?,
                        content_hash: r.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("relink subject: {e}")))
    }

    /// Judge pointing `asset_id` at `place` — the catalog's half: the bytes, and who holds the
    /// path. Read-only; [`Self::relink_asset`] judges again before it writes.
    pub fn relink_judgement(&self, asset_id: i64, place: &RelinkPlace) -> Result<RelinkJudgement> {
        judge(&self.conn, asset_id, place)
    }

    /// Point `asset_id` at `place` when [`Self::relink_judgement`] says it may, judged again in the
    /// same transaction as the write: the same asset, at the file the person chose — its id, tags,
    /// favourite, collections, import records and history stay with it (DATA-MODEL §6.1 "What
    /// follows the identity"). An absorbed duplicate's row is deleted, as a scan's take-over does.
    /// Returns the judgement; nothing is written unless it [`RelinkJudgement::writes`].
    pub fn relink_asset(&mut self, asset_id: i64, place: &RelinkPlace) -> Result<RelinkJudgement> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("relink begin: {e}")))?;
        let verdict = relink_in(&tx, asset_id, place)?;
        if verdict.writes() {
            tx.commit()
                .map_err(|e| CoreError::Catalog(format!("relink commit: {e}")))?;
        }
        Ok(verdict)
    }

    /// A library's missing files under one folder (`folder`, relative to its root, `/`-separated;
    /// `""` is the root), at any depth, by path — every one of them: what a folder relink judges.
    pub fn missing_files_under(&self, source_id: i64, folder: &str) -> Result<Vec<MissingFile>> {
        let prefix = if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        };
        let (_, all) = self.missing_files(source_id, i64::MAX as usize)?;
        Ok(all
            .into_iter()
            .filter(|m| m.rel_path.starts_with(&prefix))
            .collect())
    }

    /// Point each asset at its place — a folder relink (UI-SPEC §11.1 "Missing files"): **one
    /// transaction**, each judged again inside it exactly as [`Self::relink_asset`] judges one, and
    /// only those whose judgement [`RelinkJudgement::writes`] are written; the rest stay as they
    /// are. Nothing is written when none may be. The judgements, in `places`' order.
    pub fn relink_assets(&mut self, places: &[(i64, RelinkPlace)]) -> Result<Vec<RelinkJudgement>> {
        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Catalog(format!("relink begin: {e}")))?;
        let mut judged = Vec::with_capacity(places.len());
        for (asset_id, place) in places {
            judged.push(relink_in(&tx, *asset_id, place)?);
        }
        if judged.iter().any(RelinkJudgement::writes) {
            tx.commit()
                .map_err(|e| CoreError::Catalog(format!("relink commit: {e}")))?;
        }
        Ok(judged)
    }
}

/// Judge `asset_id` against `place` on `tx` and, when the judgement writes, write it there. The
/// caller commits.
fn relink_in(tx: &Connection, asset_id: i64, place: &RelinkPlace) -> Result<RelinkJudgement> {
    let verdict = judge(tx, asset_id, place)?;
    if !verdict.writes() {
        return Ok(verdict);
    }
    let now = unix_now();
    if let RelinkJudgement::Absorbs { asset_id: dup, .. } = &verdict {
        // A resident vector snapshot is keyed by its model's generation (as in a take-over).
        tx.execute(
            "UPDATE embedding_generation SET generation = generation + 1, updated_at = ?2
                  WHERE model_id IN (SELECT model_id FROM asset_embedding WHERE asset_id = ?1)",
            params![dup, now],
        )
        .map_err(|e| CoreError::Catalog(format!("relink generation: {e}")))?;
        tx.execute("DELETE FROM asset WHERE id = ?1", params![dup])
            .map_err(|e| CoreError::Catalog(format!("relink duplicate delete: {e}")))?;
    }
    let file_id: i64 = tx
        .query_row(
            "SELECT primary_file_id FROM asset WHERE id = ?1",
            params![asset_id],
            |r| r.get(0),
        )
        .map_err(|e| CoreError::Catalog(format!("relink file: {e}")))?;
    let file_name = place.rel_path.rsplit('/').next().unwrap_or(&place.rel_path);
    tx.execute(
        "UPDATE asset_file SET rel_path = ?2, ext = ?3, size_bytes = ?4, mtime = ?5, missing = 0
              WHERE id = ?1",
        params![
            file_id,
            place.rel_path,
            file_name
                .rsplit_once('.')
                .map(|(_, ext)| ext.to_lowercase()),
            place.size_bytes,
            place.mtime,
        ],
    )
    .map_err(|e| CoreError::Catalog(format!("relink file update: {e}")))?;
    // The name is the file's, as a scan's move makes it; the FTS trigger re-indexes on it.
    tx.execute(
        "UPDATE asset SET name = ?2, updated_at = ?3 WHERE id = ?1",
        params![asset_id, file_name, now],
    )
    .map_err(|e| CoreError::Catalog(format!("relink asset update: {e}")))?;
    set_name_key(tx, asset_id, file_id, &place.rel_path)?;
    // A stage that failed because the file could not be reached may try again.
    tx.execute(
        "DELETE FROM asset_stage_failure WHERE kind = 'unreachable' AND asset_id = ?1",
        params![asset_id],
    )
    .map_err(|e| CoreError::Catalog(format!("relink failures: {e}")))?;
    Ok(verdict)
}

/// The judgement, on `conn` (the writer's transaction, or a read).
fn judge(conn: &Connection, asset_id: i64, place: &RelinkPlace) -> Result<RelinkJudgement> {
    let err = |e: rusqlite::Error| CoreError::Catalog(format!("relink judge: {e}"));
    let (source_id, hash): (i64, Option<String>) = conn
        .query_row(
            "SELECT source_id, content_hash FROM asset WHERE id = ?1",
            params![asset_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(err)?;
    let Some(hash) = hash.filter(|h| !h.is_empty()) else {
        return Ok(RelinkJudgement::Unverified);
    };
    if hash != place.content_hash {
        return Ok(RelinkJudgement::Different);
    }
    // Who holds the path in this library (any row: a pack's or a trashed one holds it too).
    let holder: Option<(i64, String, bool, Option<String>)> = conn
        .query_row(
            "SELECT a.id, a.name, a.package_id IS NULL AND a.deleted_at IS NULL, a.content_hash
               FROM asset_file af JOIN asset a ON a.id = af.asset_id
              WHERE a.source_id = ?1 AND af.rel_path = ?2 AND a.id <> ?3
              ORDER BY a.id LIMIT 1",
            params![source_id, place.rel_path, asset_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(err)?;
    let Some((other, name, loose_and_live, other_hash)) = holder else {
        return Ok(RelinkJudgement::Same);
    };
    let duplicate = loose_and_live && other_hash.as_deref() == Some(hash.as_str());
    // History that cannot be read is not history that is not there: nothing is absorbed.
    if duplicate && untouched(conn, other)? && !people_touched(conn)?.contains(&other) {
        return Ok(RelinkJudgement::Absorbs {
            asset_id: other,
            name,
        });
    }
    Ok(RelinkJudgement::Held {
        asset_id: other,
        name,
    })
}

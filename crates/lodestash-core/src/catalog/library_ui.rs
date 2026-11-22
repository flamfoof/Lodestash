//! What the UI's Library screen reads and writes beyond the agent surface (v2 plan P3 Task 3.6):
//! where each asset was imported, which collections hold it, and the person's per-project
//! preferences (M33).

use super::*;

/// One `import_record` as the Library shows it: where, and whether the source has changed on disk
/// since (the `✓ older copy` badge, DESIGN-GUIDELINES §7).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ImportRecordRow {
    pub project_id: i64,
    pub dest_path: String,
    /// The asset's file is newer than the import: the copy in the project is older.
    pub changed_since: bool,
}

impl Catalog {
    /// Per project: how many live assets are in its staging tray, and how many live assets have
    /// been imported into it — `project id → (staged, imported)`. A project with neither is
    /// absent. What the project switcher shows beside each name.
    pub fn project_counts(&self) -> Result<HashMap<i64, (i64, i64)>> {
        let mut out: HashMap<i64, (i64, i64)> = HashMap::new();
        let mut count = |sql: &str, staged: bool| -> Result<()> {
            let mut stmt = self
                .conn
                .prepare(sql)
                .map_err(|e| CoreError::Catalog(format!("project counts prep: {e}")))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| CoreError::Catalog(format!("project counts query: {e}")))?;
            for row in rows {
                let (project, n) =
                    row.map_err(|e| CoreError::Catalog(format!("project counts row: {e}")))?;
                let entry = out.entry(project).or_default();
                if staged {
                    entry.0 = n;
                } else {
                    entry.1 = n;
                }
            }
            Ok(())
        };
        count(
            "SELECT c.project_id, COUNT(*)
               FROM collection c
               JOIN collection_asset ca ON ca.collection_id = c.id
               JOIN asset a ON a.id = ca.asset_id
              WHERE c.is_staging = 1 AND c.project_id IS NOT NULL AND a.deleted_at IS NULL
              GROUP BY c.project_id",
            true,
        )?;
        count(
            "SELECT ir.project_id, COUNT(DISTINCT ir.asset_id)
               FROM import_record ir
               JOIN asset a ON a.id = ir.asset_id
              WHERE a.deleted_at IS NULL
              GROUP BY ir.project_id",
            false,
        )?;
        Ok(out)
    }

    /// Every import record of `asset_ids`, by asset — one query for a page of them.
    pub fn import_records_for(
        &self,
        asset_ids: &[i64],
    ) -> Result<HashMap<i64, Vec<ImportRecordRow>>> {
        let mut out: HashMap<i64, Vec<ImportRecordRow>> = HashMap::new();
        if asset_ids.is_empty() {
            return Ok(out);
        }
        // Ids are i64s we produced — safe to inline (rusqlite has no array binds).
        let ids = asset_ids
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT ir.asset_id, ir.project_id, ir.dest_path,
                        EXISTS (SELECT 1 FROM asset_file f
                                 WHERE f.asset_id = ir.asset_id
                                   AND f.mtime IS NOT NULL AND f.mtime > ir.imported_at)
                   FROM import_record ir
                  WHERE ir.asset_id IN ({ids})
                  ORDER BY ir.asset_id, ir.project_id"
            ))
            .map_err(|e| CoreError::Catalog(format!("import records prep: {e}")))?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    ImportRecordRow {
                        project_id: r.get(1)?,
                        dest_path: r.get(2)?,
                        changed_since: r.get::<_, i64>(3)? != 0,
                    },
                ))
            })
            .map_err(|e| CoreError::Catalog(format!("import records query: {e}")))?;
        for row in rows {
            let (id, rec) =
                row.map_err(|e| CoreError::Catalog(format!("import records row: {e}")))?;
            out.entry(id).or_default().push(rec);
        }
        Ok(out)
    }

    /// The named collections `asset_id` is in (staging trays are not collections a person names).
    pub fn collections_of(&self, asset_id: i64) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT ca.collection_id FROM collection_asset ca
                   JOIN collection c ON c.id = ca.collection_id AND c.is_staging = 0
                  WHERE ca.asset_id = ?1
                  ORDER BY ca.collection_id",
            )
            .map_err(|e| CoreError::Catalog(format!("collections_of: {e}")))?;
        let rows = stmt
            .query_map(params![asset_id], |r| r.get::<_, i64>(0))
            .map_err(|e| CoreError::Catalog(format!("collections_of: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("collections_of: {e}")))
    }

    /// Set a project's colour and destination subfolder (M33). `None` leaves a field as it is; an
    /// empty string clears it. A subfolder must be a plain relative path — it is joined under the
    /// project's `Assets/`. `NotFound` for a project that is not registered.
    pub fn set_project_prefs(
        &self,
        project_id: i64,
        color: Option<&str>,
        dest_subfolder: Option<&str>,
    ) -> Result<bool> {
        check_project_prefs(color, dest_subfolder)?;
        let known: bool = self
            .conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM project WHERE id = ?1)",
                params![project_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("project lookup: {e}")))?;
        if !known {
            return Err(CoreError::NotFound(format!(
                "no project has id {project_id}"
            )));
        }
        let blank = |v: Option<&str>| v.map(|s| (!s.is_empty()).then(|| s.to_string()));
        let mut changed = 0;
        if let Some(color) = blank(color) {
            changed += self
                .conn
                .execute(
                    "UPDATE project SET color = ?2 WHERE id = ?1 AND color IS NOT ?2",
                    params![project_id, color],
                )
                .map_err(|e| CoreError::Catalog(format!("project color: {e}")))?;
        }
        if let Some(dest) = blank(dest_subfolder) {
            changed += self
                .conn
                .execute(
                    "UPDATE project SET dest_subfolder = ?2 WHERE id = ?1 AND dest_subfolder IS NOT ?2",
                    params![project_id, dest],
                )
                .map_err(|e| CoreError::Catalog(format!("project dest_subfolder: {e}")))?;
        }
        Ok(changed > 0)
    }
}

/// A project's colour and destination subfolder, as [`Catalog::set_project_prefs`] and
/// [`Catalog::register_project_with`] accept them: a subfolder is a plain relative path (it is
/// joined under `Assets/`), a colour is short and cannot break out of a CSS value. Empty is fine
/// (it clears).
pub fn check_project_prefs(color: Option<&str>, dest_subfolder: Option<&str>) -> Result<()> {
    if let Some(dest) = dest_subfolder.filter(|d| !d.is_empty()) {
        if !crate::types::is_plain_relative_path(dest) {
            return Err(CoreError::Invalid(format!(
                "dest_subfolder {dest:?} is not a plain relative path under Assets/"
            )));
        }
    }
    if let Some(color) = color.filter(|c| !c.is_empty()) {
        if color.len() > 64 || color.contains(['<', '>', ';', '"', '\'']) {
            return Err(CoreError::Invalid(format!(
                "color {color:?} is not a colour"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(path: &str, hash: Option<&str>, mtime: i64) -> CrawlRecord {
        CrawlRecord {
            rel_path: path.into(),
            name: path.into(),
            media_type: "image".into(),
            size_bytes: 10,
            mtime,
            workspace_rel: None,
            content_hash: hash.map(str::to_string),
        }
    }

    fn state(c: &Catalog, id: i64) -> (bool, bool) {
        c.conn
            .query_row(
                "SELECT deleted_at IS NOT NULL, file_deleted_at IS NOT NULL FROM asset WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    }

    fn rows_at(c: &Catalog, path: &str) -> i64 {
        c.conn
            .query_row(
                "SELECT COUNT(*) FROM asset_file WHERE rel_path = ?1",
                params![path],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// ADR-0027 in the catalog: a removed asset stays removed through a rescan, on its one row; a
    /// deleted one is in neither the library nor the Trash, cannot be restored, and comes back —
    /// the same row — when its content is at its path again; other content there is a new asset.
    #[test]
    fn remove_holds_through_a_scan_and_a_deleted_file_comes_back_by_content() {
        let mut c = Catalog::open_in_memory().unwrap();
        c.seed_media_types().unwrap();
        let src = c.upsert_import_source("L", "/l", "folder").unwrap();
        c.record_crawl(
            src,
            None,
            &[rec("a.png", Some("H1"), 1), rec("b.png", Some("H2"), 1)],
        )
        .unwrap();
        let ids = c.recent_asset_ids(10).unwrap();
        let rows = c.asset_summaries(&ids).unwrap();
        let id = |n: &str| rows.iter().find(|r| r.name == n).unwrap().id;
        let (a, b) = (id("a.png"), id("b.png"));

        // Remove b; the scan still finds its file.
        c.set_trashed_recorded(&[b], true).unwrap();
        c.record_crawl(
            src,
            None,
            &[rec("a.png", Some("H1"), 1), rec("b.png", Some("H2"), 1)],
        )
        .unwrap();
        assert_eq!(state(&c, b), (true, false), "still removed");
        assert_eq!(rows_at(&c, "b.png"), 1, "no second row for a removed path");

        // Delete a: out of the library and not in the Trash; Restore cannot bring it back.
        assert_eq!(c.retire_deleted_files(&[a]).unwrap(), 1);
        assert_eq!(state(&c, a), (true, true));
        assert_eq!(c.set_trashed_recorded(&[a], false).unwrap(), 0);
        assert_eq!(c.set_trashed(&[a], false).unwrap(), 0);
        let source = c.entries_for_source(src).unwrap();
        assert!(
            source.iter().all(|e| e.asset_id != a),
            "not listed, not in the Trash"
        );

        // A scan without the file changes nothing; with it back — the same content — it is live.
        c.record_crawl(src, None, &[rec("b.png", Some("H2"), 1)])
            .unwrap();
        assert_eq!(state(&c, a), (true, true));
        let stats = c
            .record_crawl(src, None, &[rec("a.png", Some("H1"), 1)])
            .unwrap();
        assert_eq!(stats.revived, 1);
        assert_eq!(state(&c, a), (false, false), "the same asset, live again");
        assert_eq!(rows_at(&c, "a.png"), 1);

        // Unhashed, the crawl's own size-and-mtime gate decides.
        c.retire_deleted_files(&[a]).unwrap();
        let stats = c.record_crawl(src, None, &[rec("a.png", None, 1)]).unwrap();
        assert_eq!((stats.revived, stats.inserted), (1, 0));

        // Different content at the path: a new asset; the deleted row stays as it was.
        c.retire_deleted_files(&[a]).unwrap();
        let stats = c
            .record_crawl(src, None, &[rec("a.png", Some("H9"), 2)])
            .unwrap();
        assert_eq!((stats.revived, stats.inserted), (0, 1));
        assert_eq!(state(&c, a), (true, true));
        assert_eq!(rows_at(&c, "a.png"), 2);
        // …and later scans keep the new asset, not the deleted row.
        let stats = c
            .record_crawl(src, None, &[rec("a.png", Some("H9"), 2)])
            .unwrap();
        assert_eq!((stats.unchanged, stats.inserted, stats.revived), (1, 0, 0));
    }

    #[test]
    fn project_prefs_set_clear_and_refuse() {
        let c = Catalog::open_in_memory().expect("catalog");
        c.seed_media_types().expect("seed");
        let p = c
            .register_project("C:/Games/Myth", Some("6000.0"), None)
            .expect("register");
        assert!(c
            .set_project_prefs(p, Some("#c08a3e"), Some("Art/Props"))
            .unwrap());
        let row = c
            .list_projects()
            .unwrap()
            .into_iter()
            .find(|r| r.id == p)
            .unwrap();
        assert_eq!(row.color.as_deref(), Some("#c08a3e"));
        assert_eq!(row.dest_subfolder.as_deref(), Some("Art/Props"));
        assert!(
            !c.set_project_prefs(p, Some("#c08a3e"), None).unwrap(),
            "unchanged"
        );
        assert!(c.set_project_prefs(p, Some(""), None).unwrap());
        let row = c
            .list_projects()
            .unwrap()
            .into_iter()
            .find(|r| r.id == p)
            .unwrap();
        assert_eq!(row.color, None);
        assert_eq!(row.dest_subfolder.as_deref(), Some("Art/Props"));
        for bad in ["../out", "C:/x", "/abs"] {
            assert!(c.set_project_prefs(p, None, Some(bad)).is_err(), "{bad}");
        }
        assert!(c.set_project_prefs(p + 99, Some("#fff"), None).is_err());
    }
}

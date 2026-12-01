//! The person's **Confirm** (DATA-MODEL §8): `confirmed` set or cleared over a set of assets, and
//! logged so Ctrl/Cmd-Z puts it back (DESIGN-GUIDELINES §7 lists confirm among the undoable
//! catalog mutations; KANBAN R8, 2026-12-01).
//!
//! Recorded as op kind `set_confirmed`, `{asset_ids, on}` — only the ids the write changed, as
//! [`Catalog::set_trashed_logged`] records only what it moved: an undo flips every id it holds, so
//! an asset that was confirmed already must not be "unconfirmed" by undoing a confirm that never
//! touched it. Undoing a confirm returns each asset to the status its appraisal earns *now* (the
//! un-confirm branch of [`Catalog::set_confirmed`]), not to a stored string: the derived statuses
//! may have moved on since. Confirming touches `status` alone — tags keep their sources, so the
//! provenance of what was checked is unchanged.

use super::*;

impl Catalog {
    /// Confirm (`on`) or un-confirm `asset_ids` and log it for undo, in one transaction. Answers
    /// how many changed and the op an undo names (`None` when nothing changed — nothing logged).
    /// An asset in the Trash, or one already in the state asked for, does not change.
    pub fn set_confirmed_logged(
        &self,
        asset_ids: &[i64],
        on: bool,
    ) -> Result<(usize, Option<i64>)> {
        if asset_ids.is_empty() {
            return Ok((0, None));
        }
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("confirm begin: {e}")))?;
        // Ids are i64s the caller parsed — safe to inline (rusqlite has no array binds).
        let id_list = asset_ids
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let state = if on {
            "status != 'confirmed'"
        } else {
            "status = 'confirmed'"
        };
        let changing: Vec<i64> = {
            let mut stmt = tx
                .prepare(&format!(
                    "SELECT id FROM asset WHERE id IN ({id_list}) AND deleted_at IS NULL AND {state}
                     ORDER BY id"
                ))
                .map_err(|e| CoreError::Catalog(format!("confirm scope prep: {e}")))?;
            let rows = stmt
                .query_map([], |r| r.get(0))
                .map_err(|e| CoreError::Catalog(format!("confirm scope: {e}")))?;
            rows.collect::<std::result::Result<_, _>>()
                .map_err(|e| CoreError::Catalog(format!("confirm scope row: {e}")))?
        };
        if changing.is_empty() {
            return Ok((0, None));
        }
        for id in &changing {
            self.set_confirmed(*id, on)?;
        }
        let payload = serde_json::json!({ "asset_ids": changing, "on": on }).to_string();
        let op = self.record_op("set_confirmed", &payload, None)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("confirm commit: {e}")))?;
        Ok((changing.len(), Some(op)))
    }

    /// Undo a `set_confirmed` op: the opposite direction on the ids it changed, and the op marked
    /// undone — both or neither.
    pub(super) fn revert_set_confirmed(&self, op_id: i64, payload: &str) -> Result<()> {
        let (ids, on) = confirm_payload(payload)?;
        self.apply_confirm_op(op_id, &ids, !on, false)
    }

    /// Redo a `set_confirmed` op: its own direction again, and the op re-armed.
    pub(super) fn redo_set_confirmed(&self, op_id: i64, payload: &str) -> Result<()> {
        let (ids, on) = confirm_payload(payload)?;
        self.apply_confirm_op(op_id, &ids, on, true)
    }

    fn apply_confirm_op(&self, op_id: i64, ids: &[i64], on: bool, redo: bool) -> Result<()> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("confirm op begin: {e}")))?;
        for id in ids {
            self.set_confirmed(*id, on)?;
        }
        if redo {
            self.mark_redone(op_id)?;
        } else {
            self.mark_undone(op_id)?;
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("confirm op commit: {e}")))
    }
}

fn confirm_payload(payload: &str) -> Result<(Vec<i64>, bool)> {
    let v: serde_json::Value = serde_json::from_str(payload)
        .map_err(|e| CoreError::Catalog(format!("set_confirmed payload: {e}")))?;
    let on = v["on"]
        .as_bool()
        .ok_or_else(|| CoreError::Catalog("set_confirmed op payload: missing on".into()))?;
    let ids = v["asset_ids"]
        .as_array()
        .ok_or_else(|| CoreError::Catalog("set_confirmed op payload: missing asset_ids".into()))?
        .iter()
        .filter_map(|x| x.as_i64())
        .collect();
    Ok((ids, on))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Catalog {
        let c = Catalog::open_in_memory().expect("open");
        c.conn
            .execute_batch(
                "INSERT INTO import_source (id, uuid, name, root_path, kind)
                     VALUES (1, 's1', 'Src', 'C:/lib', 'folder');
                 INSERT INTO media_type (id, code, label) VALUES (1, 'image', 'Image');
                 INSERT INTO asset (id, uuid, source_id, media_type_id, name, created_at, updated_at,
                                    metrics_dirty, status)
                     VALUES (1, 'a1', 1, 1, 'one',   0, 0, 0, 'indexed'),
                            (2, 'a2', 1, 1, 'two',   0, 0, 0, 'indexed'),
                            (3, 'a3', 1, 1, 'three', 0, 0, 0, 'confirmed'),
                            (4, 'a4', 1, 1, 'four',  0, 0, 0, 'indexed');
                 UPDATE asset SET deleted_at = 1 WHERE id = 4;",
            )
            .expect("fixture");
        c
    }

    fn status(c: &Catalog, id: i64) -> String {
        c.conn
            .query_row("SELECT status FROM asset WHERE id = ?1", [id], |r| r.get(0))
            .expect("status")
    }

    /// A confirm logs only what it changed — not the asset confirmed already, not one in the
    /// Trash — and undo, redo and undo again move exactly those.
    #[test]
    fn a_confirm_is_undone_and_redone_on_the_assets_it_changed() {
        let mut c = fixture();
        let (changed, op) = c
            .set_confirmed_logged(&[1, 2, 3, 4], true)
            .expect("confirm");
        assert_eq!(changed, 2, "3 was confirmed already and 4 is in the Trash");
        let op = op.expect("logged");
        assert_eq!(
            (status(&c, 1), status(&c, 2)),
            ("confirmed".into(), "confirmed".into())
        );
        assert_eq!(status(&c, 4), "indexed", "the Trash is not confirmed");

        c.revert_op(op).expect("undo");
        assert_eq!(
            status(&c, 1),
            "indexed",
            "undo returns what the appraisal earned"
        );
        assert_eq!(status(&c, 2), "indexed");
        assert_eq!(
            status(&c, 3),
            "confirmed",
            "an asset the confirm never touched stays"
        );

        c.redo_op(op).expect("redo");
        assert_eq!(
            (status(&c, 1), status(&c, 2)),
            ("confirmed".into(), "confirmed".into())
        );
        c.revert_op(op).expect("undo again");
        assert_eq!(status(&c, 1), "indexed");
    }

    /// Un-confirming is undone by confirming again; asking for a state already held logs nothing.
    #[test]
    fn an_unconfirm_is_undone_by_confirming_and_a_no_op_is_not_logged() {
        let mut c = fixture();
        assert_eq!(
            c.set_confirmed_logged(&[1], false).expect("noop"),
            (0, None)
        );
        assert_eq!(c.set_confirmed_logged(&[], true).expect("empty"), (0, None));

        let (changed, op) = c.set_confirmed_logged(&[3], false).expect("unconfirm");
        assert_eq!(changed, 1);
        assert_eq!(
            status(&c, 3),
            "indexed",
            "metrics done, no embedding or tag: indexed"
        );
        c.revert_op(op.expect("logged")).expect("undo");
        assert_eq!(status(&c, 3), "confirmed");
        let kinds: Vec<String> = c
            .recent_ops(10)
            .expect("ops")
            .into_iter()
            .map(|o| o.op_kind)
            .collect();
        assert!(
            kinds.is_empty(),
            "the undone op is the redo stack, not the undo button's"
        );
    }
}

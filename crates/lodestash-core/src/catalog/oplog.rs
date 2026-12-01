//! The undo/redo op log (DATA-MODEL §13).
//!
//! Split out of `catalog.rs` on 2026-08-22 — a **verbatim move of whole `impl` blocks**, no
//! behaviour change. That file had reached 10,312 lines behind eight `impl Catalog` blocks that
//! already marked these seams. Types, free helpers and constants deliberately stayed in `mod.rs`:
//! they are shared, and the first attempt at this split moved them with whichever block they
//! happened to sit under, which put `CollectionRow` at the bottom of the test module.
//!
//! Privacy still works — a child module can see its ancestors' private items, so `self.conn` and
//! the crate-private helpers resolve exactly as they did when this was one file.

use super::*;

impl Catalog {
    /// Append an operation to the undo log. `op_kind` names the mutation (`set_tags`,
    /// `set_trashed`, `create_collection`, …); `payload_json` carries whatever its revert
    /// needs (see the `revert_*` family and the `record_*_op` helpers). `forward_json` is the
    /// redo payload — `None` means the payload IS the forward too (the change-shaped ops).
    /// Recording a new op clears the redo stack: after new work, a redo would no longer land
    /// on the state it described. Returns the new op's id.
    pub fn record_op(
        &self,
        op_kind: &str,
        payload_json: &str,
        forward_json: Option<&str>,
    ) -> Result<i64> {
        record_op_in(&self.conn, op_kind, payload_json, forward_json, "user")
    }

    /// The newest undo-log rows, newest first, capped at `limit`. Undone ops are hidden — they
    /// are the redo stack, not the undo button's target.
    pub fn recent_ops(&self, limit: usize) -> Result<Vec<OpLogRow>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, op_kind, payload_json, created_at FROM op_log
                 WHERE undone_at IS NULL AND origin != 'background'
                 ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("recent_ops prep: {e}")))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(OpLogRow {
                    id: r.get(0)?,
                    op_kind: r.get(1)?,
                    payload_json: r.get(2)?,
                    created_at: r.get(3)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("recent_ops query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("recent_ops row: {e}")))
    }

    /// The redo stack, top first, capped at `limit`: the op undone **last** leads. Undo always
    /// takes the newest live op, so the undone ops are the newest ones and the one undone last
    /// has the lowest id — ascending id is the order they are redone in.
    pub fn redo_candidates(&self, limit: usize) -> Result<Vec<OpLogRow>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, op_kind, payload_json, created_at FROM op_log
                 WHERE undone_at IS NOT NULL AND origin != 'background'
                 ORDER BY id ASC LIMIT ?1",
            )
            .map_err(|e| CoreError::Catalog(format!("redo_candidates prep: {e}")))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(OpLogRow {
                    id: r.get(0)?,
                    op_kind: r.get(1)?,
                    payload_json: r.get(2)?,
                    created_at: r.get(3)?,
                })
            })
            .map_err(|e| CoreError::Catalog(format!("redo_candidates query: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("redo_candidates row: {e}")))
    }

    /// Delete undo-log rows by id — after a revert, or when the user clears history.
    /// Returns the number removed.
    pub fn delete_ops(&self, ids: &[i64]) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        // Ids are i64s we produced — safe to inline (rusqlite has no array binds).
        let id_list = ids
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!("DELETE FROM op_log WHERE id IN ({id_list})");
        self.conn
            .execute(&sql, [])
            .map_err(|e| CoreError::Catalog(format!("delete_ops: {e}")))
    }

    /// Record a trash/untrash op (the direction passed to [`Self::set_trashed`]) so the
    /// toggle can be reverted. Records `asset_ids` **as given** — the undo flips every one of
    /// them, so pass only ids the toggle changes, or use [`Self::set_trashed_recorded`], which
    /// works that out and applies the toggle in the same transaction.
    pub fn record_trash_op(&self, asset_ids: &[i64], trashed: bool) -> Result<i64> {
        let payload = serde_json::json!({
            "asset_ids": asset_ids,
            "trashed": trashed,
        })
        .to_string();
        self.record_op("set_trashed", &payload, None)
    }

    /// Move assets to or from the Trash **and** log the toggle for undo, in one transaction —
    /// recording only the ids whose state actually changed (review B13). Returns how many changed;
    /// a toggle that changes nothing logs nothing.
    ///
    /// The undo of a `set_trashed` op flips every id in its payload. [`Self::record_trash_op`]
    /// records the ids it is handed, so trashing `{a, b}` while `a` was already trashed logged
    /// both, and the undo restored `a` too — an asset that trash never moved. Prefer this over
    /// `set_trashed` + `record_trash_op`.
    pub fn set_trashed_recorded(&self, asset_ids: &[i64], trashed: bool) -> Result<usize> {
        self.set_trashed_logged(asset_ids, trashed)
            .map(|(changed, _)| changed)
    }

    /// [`Self::set_trashed_recorded`], also answering the op it logged — the id an undo names
    /// (`None` when nothing changed, so nothing was logged).
    pub fn set_trashed_logged(
        &self,
        asset_ids: &[i64],
        trashed: bool,
    ) -> Result<(usize, Option<i64>)> {
        if asset_ids.is_empty() {
            return Ok((0, None));
        }
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("trash begin: {e}")))?;
        // Ids are i64s we produced — safe to inline (rusqlite has no array binds).
        let id_list = asset_ids
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let state = if trashed {
            "IS NULL"
        } else {
            "IS NOT NULL AND file_deleted_at IS NULL"
        };
        let changing: Vec<i64> = {
            let mut stmt = tx
                .prepare(&format!(
                    "SELECT id FROM asset WHERE id IN ({id_list}) AND deleted_at {state} ORDER BY id"
                ))
                .map_err(|e| CoreError::Catalog(format!("trash scope prep: {e}")))?;
            let rows = stmt
                .query_map([], |r| r.get(0))
                .map_err(|e| CoreError::Catalog(format!("trash scope: {e}")))?;
            rows.collect::<std::result::Result<_, _>>()
                .map_err(|e| CoreError::Catalog(format!("trash scope row: {e}")))?
        };
        if changing.is_empty() {
            return Ok((0, None));
        }
        self.set_trashed(&changing, trashed)?;
        let op = self.record_trash_op(&changing, trashed)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("trash commit: {e}")))?;
        Ok((changing.len(), Some(op)))
    }

    /// Take assets out of the library **for good**: move them to the Trash and retire them from
    /// the undo history, in one transaction. Returns how many rows the trash changed.
    ///
    /// This is what **Delete from disk** (for the files that actually left) and **Remove from
    /// library** record. Neither is undoable, and an earlier logged trash or restore of the same
    /// asset must not become a way back: undoing "move to Trash" after the file was deleted
    /// un-trashed a row whose file no longer exists. So every `set_trashed` op — live or on the
    /// redo stack — forgets these ids, and an op left with nothing to flip is removed.
    pub fn retire_assets(&self, asset_ids: &[i64]) -> Result<usize> {
        self.retire(asset_ids, false)
    }

    /// The person deleted these assets' files (to the recycle bin, ADR-0027): retired as
    /// [`Self::retire_assets`] does, and marked `file_deleted_at` — out of the library and out of
    /// the Trash, kept so a scan that finds the same content at the path brings the asset back.
    /// Returns how many rows changed (an asset already in the Trash changes too: it leaves it).
    pub fn retire_deleted_files(&self, asset_ids: &[i64]) -> Result<usize> {
        self.retire(asset_ids, true)
    }

    fn retire(&self, asset_ids: &[i64], file_deleted: bool) -> Result<usize> {
        if asset_ids.is_empty() {
            return Ok(0);
        }
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("retire begin: {e}")))?;
        let mut changed = self.set_trashed(asset_ids, true)?;
        if file_deleted {
            let id_list = asset_ids
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            changed = tx
                .execute(
                    &format!(
                        "UPDATE asset SET file_deleted_at = ?1
                          WHERE id IN ({id_list}) AND file_deleted_at IS NULL"
                    ),
                    params![unix_now()],
                )
                .map_err(|e| CoreError::Catalog(format!("file deleted mark: {e}")))?;
        }
        let retired: std::collections::HashSet<i64> = asset_ids.iter().copied().collect();
        let ops: Vec<(i64, String)> = {
            let mut stmt = tx
                .prepare("SELECT id, payload_json FROM op_log WHERE op_kind = 'set_trashed'")
                .map_err(|e| CoreError::Catalog(format!("retire history prep: {e}")))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(|e| CoreError::Catalog(format!("retire history: {e}")))?;
            rows.collect::<std::result::Result<_, _>>()
                .map_err(|e| CoreError::Catalog(format!("retire history row: {e}")))?
        };
        for (op_id, payload) in ops {
            // A payload this build cannot read is left alone: its undo refuses on its own.
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&payload) else {
                continue;
            };
            let Some(ids) = v["asset_ids"].as_array() else {
                continue;
            };
            let kept: Vec<i64> = ids
                .iter()
                .filter_map(|x| x.as_i64())
                .filter(|id| !retired.contains(id))
                .collect();
            if kept.len() == ids.len() {
                continue;
            }
            if kept.is_empty() {
                tx.execute("DELETE FROM op_log WHERE id = ?1", params![op_id])
            } else {
                v["asset_ids"] = serde_json::json!(kept);
                tx.execute(
                    "UPDATE op_log SET payload_json = ?2 WHERE id = ?1",
                    params![op_id, v.to_string()],
                )
            }
            .map_err(|e| CoreError::Catalog(format!("retire history write: {e}")))?;
        }
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("retire commit: {e}")))?;
        Ok(changed)
    }

    /// Record a collection-create op (id + name) so the created collection can be deleted
    /// on undo. Call after [`Self::create_collection`] returns its id.
    pub fn record_collection_create_op(&self, collection_id: i64, name: &str) -> Result<i64> {
        let payload = serde_json::json!({
            "collection_id": collection_id,
            "name": name,
        })
        .to_string();
        self.record_op("create_collection", &payload, None)
    }

    /// Undo the operation recorded as `op_id`, then remove the op from the log (a
    /// reverted op is gone — re-undo would double-apply). Dispatches on `op_kind`:
    /// - `tag_batch` → puts back the recorded before-state of every association it touched, after
    ///   checking nothing has changed them since (a conflict is refused, not overwritten);
    /// - `set_trashed` → re-applies [`Self::set_trashed`] with the opposite direction (an
    ///   untrash is undone by trashing again and vice versa);
    /// - `create_collection` → deletes the created collection;
    /// - `dismiss_duplicate` → un-keeps (or keeps again) the duplicate group it named;
    /// - `set_confirmed` → the opposite direction on the assets it changed (`confirm.rs`);
    /// - `set_tags` / `bulk_tag` (recorded before M26) → refused, with the reason: they carry only an
    ///   inverse that could remove or re-attribute another source's tags.
    pub fn revert_op(&mut self, op_id: i64) -> Result<()> {
        let (kind, payload) = self.op_payload(op_id)?;
        match kind.as_str() {
            "tag_batch" => self.revert_tag_batch(op_id, &payload),
            "set_trashed" => self.revert_set_trashed(op_id),
            "create_collection" => self.revert_create_collection(op_id),
            "dismiss_duplicate" => self.revert_duplicate_dismissal(op_id, &payload),
            "set_confirmed" => self.revert_set_confirmed(op_id, &payload),
            "set_tags" | "bulk_tag" => Err(legacy_tag_replay(op_id)),
            other => Err(CoreError::Catalog(format!(
                "revert_op: no revert registered for op kind {other:?}"
            ))),
        }
    }

    /// Keep a reverted op for redo (UI-SPEC §2 Ctrl/Cmd-Z / Shift-Z): mark it undone instead of
    /// deleting, so [`Self::redo_op`] can apply the forward payload later. New work clears
    /// undone ops (see [`Self::record_op`]).
    pub(super) fn mark_undone(&self, op_id: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE op_log SET undone_at = ?2 WHERE id = ?1",
                params![op_id, unix_now()],
            )
            .map_err(|e| CoreError::Catalog(format!("mark_undone: {e}")))?;
        Ok(())
    }

    /// Put a redone op back on the undo stack. It is the last thing that happened, so it is what
    /// the next undo must revert: redo used to delete the row instead, and undo → redo → undo
    /// then reverted whatever the user had done *before* it (ADR-0006, amended 2026-11-17).
    pub(super) fn mark_redone(&self, op_id: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE op_log SET undone_at = NULL WHERE id = ?1",
                params![op_id],
            )
            .map_err(|e| CoreError::Catalog(format!("mark_redone: {e}")))?;
        Ok(())
    }

    /// Redo one undone op (Shift-Z): apply its forward payload — `forward_json` when the op
    /// recorded one, else the payload itself (the change-shaped ops) — then put the op back on
    /// the undo stack.
    pub fn redo_op(&mut self, op_id: i64) -> Result<()> {
        let undone: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM op_log WHERE id = ?1 AND undone_at IS NOT NULL",
                params![op_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("redo_op lookup: {e}")))?;
        if undone == 0 {
            return Err(CoreError::Catalog(format!(
                "redo_op: op {op_id} is not undone — nothing to redo"
            )));
        }
        let (kind, payload) = self.op_payload(op_id)?;
        let forward = self.op_forward(op_id)?.unwrap_or(payload);
        match kind.as_str() {
            "tag_batch" => self.redo_tag_batch(op_id, &forward),
            "set_trashed" => self.redo_set_trashed(op_id, &forward),
            "create_collection" => self.redo_create_collection(op_id, &forward),
            "dismiss_duplicate" => self.redo_duplicate_dismissal(op_id, &forward),
            "set_confirmed" => self.redo_set_confirmed(op_id, &forward),
            "set_tags" | "bulk_tag" => Err(legacy_tag_replay(op_id)),
            other => Err(CoreError::Catalog(format!(
                "redo_op: no redo registered for op kind {other:?}"
            ))),
        }
    }

    fn op_forward(&self, op_id: i64) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT forward_json FROM op_log WHERE id = ?1",
                params![op_id],
                |r| r.get(0),
            )
            .map_err(|e| CoreError::Catalog(format!("op_forward: {e}")))
    }

    /// Redo a `set_trashed` op: re-apply the recorded direction and re-arm the op — both or
    /// neither.
    pub fn redo_set_trashed(&self, op_id: i64, payload: &str) -> Result<()> {
        let v: serde_json::Value = serde_json::from_str(payload)
            .map_err(|e| CoreError::Catalog(format!("redo_set_trashed payload: {e}")))?;
        let trashed = v["trashed"]
            .as_bool()
            .ok_or_else(|| CoreError::Catalog("redo_set_trashed: missing trashed".into()))?;
        let ids: Vec<i64> = v["asset_ids"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .filter_map(|x| x.as_i64())
            .collect();
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("redo_set_trashed begin: {e}")))?;
        self.set_trashed(&ids, trashed)?;
        self.mark_redone(op_id)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("redo_set_trashed commit: {e}")))
    }

    /// Redo a `create_collection` op: re-create it, point the op at the new row (a re-created
    /// collection has a fresh id, and the next undo deletes by id), then re-arm the op.
    pub fn redo_create_collection(&self, op_id: i64, payload: &str) -> Result<()> {
        let v: serde_json::Value = serde_json::from_str(payload)
            .map_err(|e| CoreError::Catalog(format!("redo_create_collection payload: {e}")))?;
        let name = v["name"]
            .as_str()
            .ok_or_else(|| CoreError::Catalog("redo_create_collection: missing name".into()))?;
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("redo_create_collection begin: {e}")))?;
        let collection_id = self.create_collection(name)?;
        let payload = serde_json::json!({ "collection_id": collection_id, "name": name });
        tx.execute(
            "UPDATE op_log SET payload_json = ?2 WHERE id = ?1",
            params![op_id, payload.to_string()],
        )
        .map_err(|e| CoreError::Catalog(format!("redo_create_collection log: {e}")))?;
        self.mark_redone(op_id)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("redo_create_collection commit: {e}")))
    }

    /// Undo a `set_trashed` op: re-run [`Self::set_trashed`] with the opposite direction
    /// (an untrash is undone by trashing again and vice versa) and mark the op undone — both or
    /// neither. The ids are the ones the toggle changed, less any retired since
    /// ([`Self::retire_assets`]).
    pub fn revert_set_trashed(&self, op_id: i64) -> Result<()> {
        let (kind, payload) = self.op_payload(op_id)?;
        if kind != "set_trashed" {
            return Err(CoreError::Catalog(format!(
                "revert_set_trashed: op {op_id} is {kind:?}, not set_trashed"
            )));
        }
        let v: serde_json::Value = serde_json::from_str(&payload)?;
        let trashed = v["trashed"]
            .as_bool()
            .ok_or_else(|| CoreError::Catalog("set_trashed op payload: missing trashed".into()))?;
        let ids: Vec<i64> = v["asset_ids"]
            .as_array()
            .ok_or_else(|| CoreError::Catalog("set_trashed op payload: missing asset_ids".into()))?
            .iter()
            .filter_map(|x| x.as_i64())
            .collect();
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("revert_set_trashed begin: {e}")))?;
        self.set_trashed(&ids, !trashed)?;
        self.mark_undone(op_id)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("revert_set_trashed commit: {e}")))
    }

    /// Undo a `create_collection` op: delete the collection the op created (reuses
    /// [`Self::delete_collection`]), then mark it undone so Shift-Z can redo.
    pub fn revert_create_collection(&self, op_id: i64) -> Result<()> {
        let (kind, payload) = self.op_payload(op_id)?;
        if kind != "create_collection" {
            return Err(CoreError::Catalog(format!(
                "revert_create_collection: op {op_id} is {kind:?}, not create_collection"
            )));
        }
        let v: serde_json::Value = serde_json::from_str(&payload)?;
        let collection_id = v["collection_id"].as_i64().ok_or_else(|| {
            CoreError::Catalog("create_collection op payload: missing collection_id".into())
        })?;
        self.delete_collection(collection_id)?;
        self.mark_undone(op_id)?;
        Ok(())
    }

    /// Read one op's `(op_kind, payload_json)`.
    fn op_payload(&self, op_id: i64) -> Result<(String, String)> {
        self.conn
            .query_row(
                "SELECT op_kind, payload_json FROM op_log WHERE id = ?1",
                params![op_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| CoreError::Catalog(format!("op_payload: {e}")))?
            .ok_or_else(|| CoreError::NotFound(format!("no such op {op_id}")))
    }
}

/// The refusal a pre-M26 tag op gets instead of a replay. Those rows recorded only an inverse —
/// "remove this tag", "re-add it as manual" — which could delete another source's copy of the tag
/// or re-attribute a model's row to the person. Refusing, and saying so, is the honest answer.
fn legacy_tag_replay(op_id: i64) -> CoreError {
    CoreError::Catalog(format!(
        "op {op_id} was recorded before per-source tag history (M26); replaying it could remove \
         or re-attribute tags another source added, so its undo is disabled — edit the tags directly"
    ))
}

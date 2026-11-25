//! Duplicate groups the person kept — *Keep both* (v2 P8 Task 8; DATA-MODEL §5, M36).
//!
//! A dismissal is remembered by the group's **member set**: its asset ids, sorted. A group is
//! computed afresh on every read (by content hash, or by perceptual hash), so the set is the
//! only identity that says "the group the person looked at": a new copy joining, or a member
//! leaving, is a different set — a different group — and is shown again.

use super::*;

/// The member set of a group as a dismissal stores it: its asset ids, ascending, comma-joined.
pub fn duplicate_member_key(asset_ids: &[i64]) -> String {
    let mut ids = asset_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

fn known_kind(kind: &str) -> Result<()> {
    match kind {
        "exact" | "near" => Ok(()),
        other => Err(CoreError::Catalog(format!(
            "duplicate dismissal: unknown kind {other:?} — exact or near"
        ))),
    }
}

impl Catalog {
    /// Keep (`on`) or un-keep (`!on`) the duplicate group of `kind` whose members are
    /// `asset_ids`. One undo-log op (`dismiss_duplicate`), so the person's Undo reverses it.
    /// Answers how many dismissals changed (0 or 1) and the op recorded — none when nothing
    /// changed.
    pub fn set_duplicate_dismissed(
        &self,
        kind: &str,
        asset_ids: &[i64],
        on: bool,
    ) -> Result<(usize, Option<i64>)> {
        self.set_duplicate_dismissals(kind, &[asset_ids.to_vec()], on)
    }

    /// [`Self::set_duplicate_dismissed`] for several member sets at once — a group and the pairs
    /// its members were kept apart in (`restore_duplicate_group` un-keeps them together). One op
    /// for all of them, so one Undo reverses the lot; only the sets that changed are recorded.
    /// Answers how many dismissals changed and the op — none when nothing changed.
    pub fn set_duplicate_dismissals(
        &self,
        kind: &str,
        sets: &[Vec<i64>],
        on: bool,
    ) -> Result<(usize, Option<i64>)> {
        known_kind(kind)?;
        let keys: Vec<String> = sets.iter().map(|s| duplicate_member_key(s)).collect();
        if keys.is_empty() || keys.iter().any(|k| !k.contains(',')) {
            return Err(CoreError::Catalog(
                "duplicate dismissal: a group has at least two members".into(),
            ));
        }
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("duplicate dismissal begin: {e}")))?;
        let mut changed: Vec<String> = Vec::new();
        for key in keys {
            if !changed.contains(&key) && self.apply_duplicate_dismissal(kind, &key, on)? > 0 {
                changed.push(key);
            }
        }
        // One set keeps the payload every earlier op has, so both read back the same way.
        let payload = match changed.as_slice() {
            [] => None,
            [one] => Some(serde_json::json!({ "kind": kind, "member_key": one, "dismissed": on })),
            many => Some(serde_json::json!({ "kind": kind, "member_keys": many, "dismissed": on })),
        };
        let op = match payload {
            Some(p) => Some(self.record_op("dismiss_duplicate", &p.to_string(), None)?),
            None => None,
        };
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("duplicate dismissal commit: {e}")))?;
        Ok((changed.len(), op))
    }

    fn apply_duplicate_dismissal(&self, kind: &str, member_key: &str, on: bool) -> Result<usize> {
        let r = if on {
            self.conn.execute(
                "INSERT OR IGNORE INTO duplicate_dismissal (kind, member_key, dismissed_at)
                 VALUES (?1, ?2, ?3)",
                params![kind, member_key, unix_now()],
            )
        } else {
            self.conn.execute(
                "DELETE FROM duplicate_dismissal WHERE kind = ?1 AND member_key = ?2",
                params![kind, member_key],
            )
        };
        r.map_err(|e| CoreError::Catalog(format!("duplicate dismissal: {e}")))
    }

    /// Every dismissal: `(kind, member_key)`.
    pub fn duplicate_dismissals(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT kind, member_key FROM duplicate_dismissal")
            .map_err(|e| CoreError::Catalog(format!("duplicate dismissals: {e}")))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| CoreError::Catalog(format!("duplicate dismissals: {e}")))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Catalog(format!("duplicate dismissals: {e}")))
    }

    /// The op's `(kind, member keys, dismissed)` — one `member_key`, or several `member_keys`.
    fn dismissal_payload(payload: &str) -> Result<(String, Vec<String>, bool)> {
        let v: serde_json::Value = serde_json::from_str(payload)?;
        let kind = v["kind"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| CoreError::Catalog("dismiss_duplicate payload: no kind".into()))?;
        let keys: Vec<String> = match (v["member_key"].as_str(), v["member_keys"].as_array()) {
            (Some(one), _) => vec![one.to_string()],
            (None, Some(many)) => many
                .iter()
                .filter_map(|k| k.as_str().map(str::to_string))
                .collect(),
            (None, None) => Vec::new(),
        };
        if keys.is_empty() {
            return Err(CoreError::Catalog(
                "dismiss_duplicate payload: no member_key".into(),
            ));
        }
        let on = v["dismissed"]
            .as_bool()
            .ok_or_else(|| CoreError::Catalog("dismiss_duplicate payload: no dismissed".into()))?;
        Ok((kind, keys, on))
    }

    /// Undo a `dismiss_duplicate` op: the opposite of what it did, and the op marked undone —
    /// both or neither.
    pub(super) fn revert_duplicate_dismissal(&self, op_id: i64, payload: &str) -> Result<()> {
        let (kind, keys, on) = Self::dismissal_payload(payload)?;
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("revert dismissal begin: {e}")))?;
        for key in &keys {
            self.apply_duplicate_dismissal(&kind, key, !on)?;
        }
        self.mark_undone(op_id)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("revert dismissal commit: {e}")))
    }

    /// Redo a `dismiss_duplicate` op: what it did, again, and the op back on the undo stack.
    pub(super) fn redo_duplicate_dismissal(&self, op_id: i64, payload: &str) -> Result<()> {
        let (kind, keys, on) = Self::dismissal_payload(payload)?;
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| CoreError::Catalog(format!("redo dismissal begin: {e}")))?;
        for key in &keys {
            self.apply_duplicate_dismissal(&kind, key, on)?;
        }
        self.mark_redone(op_id)?;
        tx.commit()
            .map_err(|e| CoreError::Catalog(format!("redo dismissal commit: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> (tempfile::TempDir, Catalog) {
        let dir = tempfile::tempdir().expect("tmp");
        let cat = Catalog::open(&dir.path().join("c.db")).expect("open");
        (dir, cat)
    }

    #[test]
    fn a_dismissal_is_its_member_set_whatever_the_order() {
        assert_eq!(duplicate_member_key(&[9, 2, 5, 2]), "2,5,9");
        let (_d, cat) = catalog();
        let (n, op) = cat.set_duplicate_dismissed("exact", &[3, 1], true).unwrap();
        assert_eq!(n, 1);
        assert!(op.is_some());
        let (again, none) = cat.set_duplicate_dismissed("exact", &[1, 3], true).unwrap();
        assert_eq!(
            (again, none),
            (0, None),
            "keeping a kept group changes nothing"
        );
        assert_eq!(
            cat.duplicate_dismissals().unwrap(),
            vec![("exact".to_string(), "1,3".to_string())]
        );
        // The same members as a near group are a different group.
        cat.set_duplicate_dismissed("near", &[1, 3], true).unwrap();
        assert_eq!(cat.duplicate_dismissals().unwrap().len(), 2);
        assert!(cat.set_duplicate_dismissed("fuzzy", &[1, 3], true).is_err());
        assert!(cat.set_duplicate_dismissed("exact", &[1], true).is_err());
    }

    #[test]
    fn undo_and_redo_reverse_a_dismissal_and_restore_forgets_it() {
        let (_d, mut cat) = catalog();
        let (_, op) = cat.set_duplicate_dismissed("exact", &[1, 2], true).unwrap();
        let op = op.unwrap();
        cat.revert_op(op).unwrap();
        assert!(
            cat.duplicate_dismissals().unwrap().is_empty(),
            "undo un-keeps"
        );
        cat.redo_op(op).unwrap();
        assert_eq!(
            cat.duplicate_dismissals().unwrap().len(),
            1,
            "redo keeps again"
        );

        let (n, restore) = cat
            .set_duplicate_dismissed("exact", &[2, 1], false)
            .unwrap();
        assert_eq!(n, 1);
        assert!(cat.duplicate_dismissals().unwrap().is_empty());
        cat.revert_op(restore.unwrap()).unwrap();
        assert_eq!(
            cat.duplicate_dismissals().unwrap().len(),
            1,
            "undoing the restore keeps it again"
        );
    }

    #[test]
    fn several_sets_are_one_op_and_one_undo() {
        let (_d, mut cat) = catalog();
        cat.set_duplicate_dismissed("exact", &[1, 2], true).unwrap();
        cat.set_duplicate_dismissed("exact", &[1, 3], true).unwrap();
        // Un-keep the group [1, 2, 3] and its pairs: two of the three sets were kept.
        let (n, op) = cat
            .set_duplicate_dismissals("exact", &[vec![1, 2, 3], vec![1, 2], vec![1, 3]], false)
            .unwrap();
        assert_eq!(n, 2);
        assert!(cat.duplicate_dismissals().unwrap().is_empty());
        cat.revert_op(op.unwrap()).unwrap();
        assert_eq!(
            cat.duplicate_dismissals().unwrap().len(),
            2,
            "one Undo keeps both pairs again"
        );
        assert!(cat
            .set_duplicate_dismissals("exact", &[vec![1, 2], vec![4]], true)
            .is_err());
        assert!(cat.set_duplicate_dismissals("exact", &[], true).is_err());
    }
}

//! The vocabulary an agent writes against (ENGINE-API §8.5, ADR-0031).
//!
//! Three things are kept apart here, as MCP-ASSET-ANALYSIS "Vocabulary-guided review" requires: a
//! **trait** is a promoted `tag` row with a scope, usage guidance and a teaching flag; a
//! **category** is a node of a taxonomy (and creating one assigns nothing and adds no rule); a
//! **namespace** is part of the schema, and no proposal creates one.
//!
//! **One revision for the whole vocabulary.** [`Catalog::vocabulary_revision`] hashes every trait,
//! every taxonomy with its categories, aliases and rules, and the policy — never a read's filters,
//! page or the tags' usage counts — so a filtered read still yields a token a write can carry, and
//! tagging an asset never invalidates it. The cost (ADR-0031): a change in an unrelated modality or
//! taxonomy refuses a pending write as `vocabulary_conflict`; the agent reads again and resubmits.
//!
//! **Checked where it is written.** A guarded tag batch or review validates the revision and every
//! term inside its own transaction ([`validate_assignments_in`]), so nothing can change the
//! vocabulary between the check and the commit; a proposal is checked again in the transaction
//! that applies it, every change in turn.

use super::*;
use crate::error::ErrorKind;

/// How an agent's terms are admitted (ENGINE-API §8.5). The person's setting, never a request's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VocabularyPolicy {
    /// Any normalised in-schema value — except a term a trait scopes to another modality.
    Open,
    /// Only the canonical traits applicable to the asset's modality; no proposals.
    Controlled,
    /// Controlled, plus the proposal flow: a useful missing term is proposed, approved by the
    /// person, then used. The default for agent analysis.
    #[default]
    ExtendWithApproval,
}

impl VocabularyPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Controlled => "controlled",
            Self::ExtendWithApproval => "extend_with_approval",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "open" => Some(Self::Open),
            "controlled" => Some(Self::Controlled),
            "extend_with_approval" => Some(Self::ExtendWithApproval),
            _ => None,
        }
    }
}

/// What a guarded write is checked against: the policy in force when it is written, and — when
/// the writer carried one — the revision it read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VocabularyGuard {
    /// `Some`: the vocabulary must still be at it (`vocabulary_conflict` otherwise). `None`: a
    /// `write_tags` that carried no revision (it is recommended, not required — `/v1` only
    /// grows): its terms are checked against the vocabulary as it stands, and only the
    /// stale-revision protection is skipped.
    pub revision: Option<String>,
    pub policy: VocabularyPolicy,
}

/// One change a proposal asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum VocabularyChange {
    /// A trait: a new one, or a tag already in use promoted (it keeps its assignments). An
    /// existing trait is reused only as it is — its scope, guidance and teaching are never
    /// overwritten by a proposal.
    Trait {
        namespace: String,
        value: String,
        /// A `media_type` code, or `None` for every modality.
        scope: Option<String>,
        usage_note: Option<String>,
        /// Whether identification is taught the term (`false` by default; `true` is the person
        /// approving future candidate-vocabulary growth too).
        teach: bool,
    },
    /// A category under `parent_id` (or at the top) of an existing taxonomy; its path is the
    /// server's. A sibling of the same path is reused. Assigns nothing; adds no rule.
    Category {
        taxonomy_id: i64,
        parent_id: Option<i64>,
        label: String,
        reason: String,
    },
}

/// `propose_vocabulary_changes`, validated: 1 to [`MAX_BATCH_ASSETS`] changes against the revision
/// the agent read.
#[derive(Debug, Clone, PartialEq)]
pub struct VocabularyProposal {
    pub request_id: String,
    pub expected_revision: String,
    pub changes: Vec<VocabularyChange>,
}

fn conflict() -> CoreError {
    CoreError::coded(
        "vocabulary_conflict",
        ErrorKind::Conflict,
        "the vocabulary changed since it was read — read get_vocabulary again",
    )
}

fn db(context: &str) -> impl Fn(rusqlite::Error) -> CoreError + '_ {
    move |e| CoreError::Catalog(format!("{context}: {e}"))
}

/// The whole vocabulary's revision under `policy` ([module docs](self)).
pub(super) fn revision_in(conn: &Connection, policy: VocabularyPolicy) -> Result<String> {
    let mut hash = blake3::Hasher::new();
    hash.update(policy.as_str().as_bytes());
    for sql in [
        "SELECT json_array(id, norm_name, namespace, scope, usage_note, teach)
           FROM tag WHERE is_trait = 1 ORDER BY id",
        "SELECT json_array(id, name, version, is_active) FROM taxonomy ORDER BY id",
        "SELECT json_array(id, taxonomy_id, parent_id, pref_label, path) FROM category ORDER BY id",
        "SELECT json_array(id, category_id, alias) FROM category_alias ORDER BY id",
        "SELECT json_array(id, taxonomy_id, category_id, match_type, pattern, priority, enabled)
           FROM mapping_rule ORDER BY id",
    ] {
        let mut stmt = conn.prepare(sql).map_err(db("vocabulary revision prep"))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(db("vocabulary revision"))?;
        hash.update(b"\x1e");
        for row in rows {
            hash.update(row.map_err(db("vocabulary revision row"))?.as_bytes());
            hash.update(b"\n");
        }
    }
    Ok(format!("v2-{}", &hash.finalize().to_hex()[..32]))
}

/// Check, on `conn` (a writer's transaction), that the vocabulary is still at `guard`'s revision
/// (when it names one) and that every `(asset, namespace, value)` is admissible under its policy: under `open`, any
/// term not scoped by a trait to another modality; otherwise only a trait whose scope is the
/// asset's modality or none. A paused trait (`teach = 0`) is admissible — teaching is not
/// permission.
pub(super) fn validate_assignments_in<'a>(
    conn: &Connection,
    guard: &VocabularyGuard,
    tags: impl Iterator<Item = (i64, &'a str, &'a str)>,
) -> Result<()> {
    if let Some(revision) = &guard.revision {
        if *revision != revision_in(conn, guard.policy)? {
            return Err(conflict());
        }
    }
    for (asset, namespace, value) in tags {
        let Some((key, _)) = normalize_tag(namespace, value) else {
            return Err(CoreError::Invalid("an empty tag is not a term".into()));
        };
        let applicable: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM tag t
                                 JOIN asset a ON a.id = ?1
                                 JOIN media_type mt ON mt.id = a.media_type_id
                                WHERE t.norm_name = ?2 AND t.is_trait = 1
                                  AND (t.scope IS NULL OR t.scope = mt.code))",
                params![asset, key],
                |r| r.get(0),
            )
            .map_err(db("vocabulary term"))?;
        if applicable {
            continue;
        }
        let scoped_elsewhere: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM tag
                                WHERE norm_name = ?1 AND is_trait = 1 AND scope IS NOT NULL)",
                params![key],
                |r| r.get(0),
            )
            .map_err(db("vocabulary scope"))?;
        if guard.policy != VocabularyPolicy::Open || scoped_elsewhere {
            return Err(CoreError::coded(
                "vocabulary_term_unknown",
                ErrorKind::Invalid,
                format!(
                    "{key} is not a trait that applies to asset {asset} — propose it with \
                     propose_vocabulary_changes, or use one get_vocabulary lists"
                ),
            ));
        }
    }
    Ok(())
}

/// A stored trait as a proposal compares it: `(id, scope, usage_note, teach)`.
type StoredTrait = (i64, Option<String>, Option<String>, bool);

/// The trait stored under `key` (a normalised `namespace:value`); `None` when there is none (a
/// plain tag under that key is not a trait).
fn trait_by_key(conn: &Connection, key: &str) -> Result<Option<StoredTrait>> {
    conn.query_row(
        "SELECT id, scope, usage_note, teach FROM tag WHERE norm_name = ?1 AND is_trait = 1",
        params![key],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)),
    )
    .optional()
    .map_err(db("trait lookup"))
}

/// A category's label as the proposal will store it: whitespace collapsed.
fn tidy_label(label: &str) -> String {
    label.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Why `change` cannot be applied as it stands, checked against `conn`.
fn change_problem(conn: &Connection, change: &VocabularyChange) -> Result<Option<String>> {
    Ok(match change {
        VocabularyChange::Trait {
            namespace,
            value,
            scope,
            usage_note,
            teach,
        } => {
            // A proposed trait is a term a model would write: a model's namespace and label rules.
            if let Some(problem) =
                assignment_problem("ai:proposal", &TagAssignment::exact(namespace, value))
            {
                return Ok(Some(format!("trait {namespace}:{value}: {problem}")));
            }
            if let Some(scope) = scope {
                let known: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM media_type WHERE code = ?1)",
                        params![scope],
                        |r| r.get(0),
                    )
                    .map_err(db("trait scope"))?;
                if !known {
                    return Ok(Some(format!(
                        "trait {namespace}:{value}: scope {scope:?} is not a media type"
                    )));
                }
            }
            if usage_note
                .as_deref()
                .is_some_and(|n| n.chars().count() > MAX_DESCRIPTION_CHARS)
            {
                return Ok(Some(format!(
                    "trait {namespace}:{value}: a usage note is at most {MAX_DESCRIPTION_CHARS} \
                     characters"
                )));
            }
            let (key, _) = normalize_tag(namespace, value).expect("checked above");
            match trait_by_key(conn, &key)? {
                Some((_, s, n, t)) if s != *scope || n != *usage_note || t != *teach => {
                    Some(format!(
                        "{key} is already a trait with other scope, guidance or teaching — an \
                     existing trait's are never overwritten; propose it exactly as \
                     get_vocabulary lists it, or a different term"
                    ))
                }
                _ => None,
            }
        }
        VocabularyChange::Category {
            taxonomy_id,
            parent_id,
            label,
            reason,
        } => {
            let taxonomy: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM taxonomy WHERE id = ?1)",
                    params![taxonomy_id],
                    |r| r.get(0),
                )
                .map_err(db("taxonomy lookup"))?;
            if !taxonomy {
                return Ok(Some(format!("no taxonomy has id {taxonomy_id}")));
            }
            let label = tidy_label(label);
            if label.is_empty()
                || label.chars().count() > MAX_LABEL_CHARS
                || label.contains(['/', '\\'])
                || label.chars().any(char::is_control)
            {
                return Ok(Some(format!(
                    "category label {label:?}: 1 to {MAX_LABEL_CHARS} characters, no `/` or `\\` \
                     — nest it under a parent instead"
                )));
            }
            if reason.trim().is_empty() || reason.chars().count() > MAX_DESCRIPTION_CHARS {
                return Ok(Some(format!(
                    "category {label:?}: a reason of 1 to {MAX_DESCRIPTION_CHARS} characters is \
                     required"
                )));
            }
            if let Some(parent) = parent_id {
                let ours: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM category WHERE id = ?1 AND taxonomy_id = ?2)",
                        params![parent, taxonomy_id],
                        |r| r.get(0),
                    )
                    .map_err(db("category parent"))?;
                if !ours {
                    return Ok(Some(format!(
                        "category {label:?}: parent {parent} is not a category of taxonomy \
                         {taxonomy_id}"
                    )));
                }
            }
            None
        }
    })
}

/// Everything a proposal is refused for before anything is written.
fn proposal_problem(
    conn: &Connection,
    proposal: &VocabularyProposal,
    policy: VocabularyPolicy,
) -> Result<()> {
    if policy == VocabularyPolicy::Controlled {
        return Err(CoreError::coded(
            "vocabulary_policy_denied",
            ErrorKind::Invalid,
            "the vocabulary is controlled: an agent may not extend it (Settings decides the \
             policy)",
        ));
    }
    if proposal.changes.is_empty() || proposal.changes.len() > MAX_BATCH_ASSETS {
        return Err(CoreError::Invalid(format!(
            "{} changes; a proposal holds 1 to {MAX_BATCH_ASSETS}",
            proposal.changes.len()
        )));
    }
    if proposal.expected_revision != revision_in(conn, policy)? {
        return Err(conflict());
    }
    for change in &proposal.changes {
        if let Some(problem) = change_problem(conn, change)? {
            return Err(CoreError::Invalid(problem));
        }
    }
    Ok(())
}

impl Catalog {
    /// The whole vocabulary's revision under `policy` — what `get_vocabulary` reports and every
    /// guarded write is checked against.
    pub fn vocabulary_revision(&self, policy: VocabularyPolicy) -> Result<String> {
        revision_in(&self.conn, policy)
    }

    /// Check `tags` against `guard` as a guarded write would, outside any write — so a request
    /// can be refused before it is parked for approval, in the words the write would use.
    pub fn validate_vocabulary_assignments(
        &self,
        guard: &VocabularyGuard,
        tags: &[(i64, &str, &str)],
    ) -> Result<()> {
        validate_assignments_in(&self.conn, guard, tags.iter().copied())
    }

    /// Check a proposal as [`Self::apply_vocabulary_proposal`] will, without writing.
    pub fn validate_vocabulary_proposal(
        &self,
        proposal: &VocabularyProposal,
        policy: VocabularyPolicy,
    ) -> Result<()> {
        proposal_problem(&self.conn, proposal, policy)
    }

    /// Apply an approved proposal (ENGINE-API §8.5): every change, in order, in **one**
    /// transaction with its receipt — a change that conflicts with an earlier one in the same
    /// proposal refuses the whole of it. A replay of a committed `request_id` with the same
    /// `digest` answers its recorded result; with another digest it is `request_conflict`.
    ///
    /// The result names the real ids, created or reused, and the vocabulary's revision after.
    pub fn apply_vocabulary_proposal(
        &mut self,
        proposal: &VocabularyProposal,
        policy: VocabularyPolicy,
        digest: &str,
    ) -> Result<serde_json::Value> {
        let tx = self
            .conn
            .transaction()
            .map_err(db("vocabulary proposal begin"))?;
        let receipt: Option<(String, String)> = tx
            .query_row(
                "SELECT body_digest, result_json FROM tag_request WHERE request_id = ?1",
                params![proposal.request_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db("vocabulary proposal receipt"))?;
        if let Some((recorded, result)) = receipt {
            return if recorded == digest {
                Ok(serde_json::from_str(&result)?)
            } else {
                Err(CoreError::coded(
                    "request_conflict",
                    ErrorKind::Conflict,
                    format!(
                        "request {} was already used with a different body",
                        proposal.request_id
                    ),
                ))
            };
        }
        proposal_problem(&tx, proposal, policy)?;
        let mut results = Vec::with_capacity(proposal.changes.len());
        for change in &proposal.changes {
            // Checked again against what the earlier changes wrote: two incompatible changes in
            // one proposal cannot overwrite each other.
            if let Some(problem) = change_problem(&tx, change)? {
                return Err(CoreError::Invalid(problem));
            }
            match change {
                VocabularyChange::Trait {
                    namespace,
                    value,
                    scope,
                    usage_note,
                    teach,
                } => {
                    let ns = namespace.trim().to_lowercase();
                    let (key, display) = normalize_tag(&ns, value).expect("checked above");
                    let (id, reused) = match trait_by_key(&tx, &key)? {
                        Some((id, ..)) => (id, true),
                        None => {
                            tx.execute(
                                "INSERT INTO tag (name, norm_name, namespace, is_trait, scope,
                                                  usage_note, teach)
                                 VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6)
                                 ON CONFLICT(norm_name) DO UPDATE SET
                                    is_trait = 1, scope = ?4, usage_note = ?5, teach = ?6",
                                params![display, key, ns, scope, usage_note, *teach as i64],
                            )
                            .map_err(db("trait write"))?;
                            let id: i64 = tx
                                .query_row(
                                    "SELECT id FROM tag WHERE norm_name = ?1",
                                    params![key],
                                    |r| r.get(0),
                                )
                                .map_err(db("trait id"))?;
                            (id, false)
                        }
                    };
                    results.push(serde_json::json!({
                        "kind": "trait", "id": id, "reused": reused,
                        "namespace": ns, "value": display,
                    }));
                }
                VocabularyChange::Category {
                    taxonomy_id,
                    parent_id,
                    label,
                    ..
                } => {
                    let label = tidy_label(label);
                    let parent_path: Option<String> = match parent_id {
                        Some(parent) => Some(
                            tx.query_row(
                                "SELECT path FROM category WHERE id = ?1",
                                params![parent],
                                |r| r.get(0),
                            )
                            .map_err(db("category parent path"))?,
                        ),
                        None => None,
                    };
                    let path = match &parent_path {
                        Some(parent) => format!("{parent}/{label}"),
                        None => label.clone(),
                    };
                    // The same path, ignoring case, is the same category: reused, not doubled.
                    let existing: Option<i64> = tx
                        .query_row(
                            "SELECT id FROM category
                              WHERE taxonomy_id = ?1 AND lower(path) = lower(?2)",
                            params![taxonomy_id, path],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(db("category lookup"))?;
                    let (id, reused) = match existing {
                        Some(id) => (id, true),
                        None => {
                            tx.execute(
                                "INSERT INTO category (taxonomy_id, parent_id, pref_label, path)
                                 VALUES (?1, ?2, ?3, ?4)",
                                params![taxonomy_id, parent_id, label, path],
                            )
                            .map_err(db("category write"))?;
                            (tx.last_insert_rowid(), false)
                        }
                    };
                    results.push(serde_json::json!({
                        "kind": "category", "id": id, "reused": reused,
                        "taxonomy_id": taxonomy_id, "path": path,
                    }));
                }
            }
        }
        let result = serde_json::json!({
            "changes": results,
            "revision": revision_in(&tx, policy)?,
        });
        tx.execute(
            "INSERT INTO tag_request (request_id, body_digest, op_id, result_json, created_at)
             VALUES (?1, ?2, NULL, ?3, ?4)",
            params![proposal.request_id, digest, result.to_string(), unix_now()],
        )
        .map_err(db("vocabulary proposal receipt write"))?;
        tx.commit().map_err(db("vocabulary proposal commit"))?;
        Ok(result)
    }
}

//! Agent review and the vocabulary it writes against (ENGINE-API §8.5, ADR-0031, M42) — ported
//! from the v1 branch `mcp-asset-analysis` (37f3ff5, bf0c678, 67b8519), whose tests are the
//! specification.

use super::*;

const EXTEND: VocabularyPolicy = VocabularyPolicy::ExtendWithApproval;

fn catalog_with(names: &[(&str, &str)]) -> (Catalog, Vec<i64>) {
    let mut c = Catalog::open_in_memory().expect("open");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("source");
    let records: Vec<CrawlRecord> = names
        .iter()
        .map(|(rel, media)| CrawlRecord {
            workspace_rel: None,
            content_hash: None,
            rel_path: rel.to_string(),
            name: rel.to_string(),
            media_type: media.to_string(),
            size_bytes: 1,
            mtime: 1,
        })
        .collect();
    c.record_crawl(src, None, &records).expect("crawl");
    let ids = names
        .iter()
        .map(|(rel, _)| {
            c.conn
                .query_row("SELECT id FROM asset WHERE name = ?1", [rel], |r| r.get(0))
                .expect("id")
        })
        .collect();
    (c, ids)
}

fn ai(value: &str, confidence: f64) -> TagAssignment {
    TagAssignment {
        namespace: "subject".into(),
        value: value.into(),
        confidence: Some(confidence),
    }
}

fn item(asset_id: i64, source: &str, mode: TagMode, tags: Vec<TagAssignment>) -> TagBatchItem {
    TagBatchItem {
        asset_id,
        source: source.into(),
        model_id: None,
        mode,
        tags,
        description: None,
        expected_revision: None,
    }
}

fn batch(items: Vec<TagBatchItem>) -> TagBatch {
    TagBatch {
        items,
        completes_queue: false,
        history: Some(HistoryOrigin::Agent),
        receipt: None,
    }
}

/// `(source, label)` for one asset, sorted.
fn rows(c: &Catalog, asset: i64) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = c
        .asset_tag_rows(asset)
        .expect("rows")
        .into_iter()
        .map(|r| (r.source, r.value))
        .collect();
    rows.sort();
    rows
}

fn pair(source: &str, value: &str) -> (String, String) {
    (source.to_string(), value.to_string())
}

fn decision(
    asset_id: i64,
    revision: &str,
    value: &str,
    source: &str,
    action: TagReviewAction,
) -> TagReviewDecision {
    TagReviewDecision {
        asset_id,
        expected_revision: revision.to_string(),
        namespace: "subject".into(),
        value: value.into(),
        source: source.into(),
        action,
        reason: format!("{} {value}", action.as_str()),
    }
}

fn guard(c: &Catalog, policy: VocabularyPolicy) -> VocabularyGuard {
    VocabularyGuard {
        revision: Some(c.vocabulary_revision(policy).expect("revision")),
        policy,
    }
}

/// Acceptance keeps the association exactly (and is still a history event); rejection removes
/// only the named AI association — the person's copy of the same term stays — and is not
/// suppression: a later identification may propose it again, and that invalidates the old review.
#[test]
fn a_review_keeps_accepted_ai_tags_and_removes_only_the_named_ai_assignment() {
    let (mut c, ids) = catalog_with(&[("rock.png", "image")]);
    let id = ids[0];
    c.apply_tag_batch(&batch(vec![
        item(
            id,
            "manual",
            TagMode::Append,
            vec![TagAssignment::exact("subject", "moss")],
        ),
        item(
            id,
            "ai:vision",
            TagMode::Append,
            vec![ai("stone", 0.8), ai("moss", 0.7)],
        ),
    ]))
    .expect("seed");
    let revision = c.annotation_revision(id).expect("revision");

    let outcome = c
        .apply_tag_review(&TagReviewBatch {
            reviewer: "ai:codex".into(),
            decisions: vec![
                decision(id, &revision, "stone", "ai:vision", TagReviewAction::Accept),
                decision(id, &revision, "moss", "ai:vision", TagReviewAction::Reject),
            ],
            receipt: None,
        })
        .expect("review");
    assert_eq!(outcome.changed_assets, vec![id]);
    assert!(outcome.op_id.is_some(), "a review is a history event");
    assert_eq!(
        rows(&c, id),
        vec![pair("ai:vision", "stone"), pair("manual", "moss")],
        "the person's moss survives the model's moss being rejected"
    );
    let stone = c
        .asset_tag_rows(id)
        .unwrap()
        .into_iter()
        .find(|r| r.value == "stone")
        .unwrap();
    assert_eq!(
        stone.confidence,
        Some(0.8),
        "acceptance rewrites no provenance"
    );
    let status: String = c
        .conn
        .query_row("SELECT status FROM asset WHERE id = ?1", [id], |r| r.get(0))
        .expect("status");
    assert_ne!(status, "confirmed", "agent review never confirms an asset");

    // Read back: both decisions, newest first, with the revision the review left.
    let reviews = c.tag_reviews(id).expect("reviews");
    assert_eq!(reviews.len(), 2);
    let after = c.annotation_revision(id).unwrap();
    assert!(reviews.iter().all(|r| r.reviewed_revision == after));
    assert!(reviews.iter().all(|r| r.reviewer == "ai:codex"));
    assert!(reviews
        .iter()
        .any(|r| r.action == "reject" && r.value == "moss" && r.source == "ai:vision"));

    // A model proposes moss again: rejection was not suppression, and the old review is stale.
    c.apply_tag_batch(&batch(vec![item(
        id,
        "ai:vision",
        TagMode::ReplaceSource,
        vec![ai("stone", 0.9), ai("moss", 0.6)],
    )]))
    .expect("reidentify");
    assert!(rows(&c, id).contains(&pair("ai:vision", "moss")));
    let now = c.annotation_revision(id).unwrap();
    assert!(c
        .tag_reviews(id)
        .unwrap()
        .iter()
        .all(|r| r.reviewed_revision != now));
    let stale = TagReviewBatch {
        reviewer: "ai:codex".into(),
        decisions: vec![decision(
            id,
            &after,
            "moss",
            "ai:vision",
            TagReviewAction::Reject,
        )],
        receipt: None,
    };
    assert!(
        matches!(
            c.apply_tag_review(&stale),
            Err(CoreError::RevisionConflict { .. })
        ),
        "reidentification invalidates a pending review"
    );
}

/// Only AI associations are reviewable; a target that is not there fails the whole review; one
/// association reviewed twice is refused — and nothing is written by any of them.
#[test]
fn a_review_refuses_protected_missing_and_doubled_targets_whole() {
    let (mut c, ids) = catalog_with(&[("rock.png", "image")]);
    let id = ids[0];
    c.apply_tag_batch(&batch(vec![
        item(
            id,
            "manual",
            TagMode::Append,
            vec![TagAssignment::exact("subject", "rock")],
        ),
        item(id, "ai:vision", TagMode::Append, vec![ai("stone", 0.8)]),
    ]))
    .unwrap();
    let rev = c.annotation_revision(id).unwrap();
    let review = |decisions| TagReviewBatch {
        reviewer: "ai:codex".into(),
        decisions,
        receipt: None,
    };
    let protected = c
        .apply_tag_review(&review(vec![decision(
            id,
            &rev,
            "rock",
            "manual",
            TagReviewAction::Reject,
        )]))
        .unwrap_err();
    assert_eq!(
        protected.code(),
        Some("protected_assignment"),
        "{protected}"
    );
    let missing = c
        .apply_tag_review(&review(vec![
            decision(id, &rev, "stone", "ai:vision", TagReviewAction::Reject),
            decision(id, &rev, "lava", "ai:vision", TagReviewAction::Reject),
        ]))
        .unwrap_err();
    assert_eq!(missing.code(), Some("review_target_missing"), "{missing}");
    let doubled = c
        .apply_tag_review(&review(vec![
            decision(id, &rev, "stone", "ai:vision", TagReviewAction::Accept),
            decision(id, &rev, "Stone", "ai:vision", TagReviewAction::Reject),
        ]))
        .unwrap_err();
    assert!(matches!(doubled, CoreError::Invalid(_)), "{doubled}");
    assert_eq!(
        rows(&c, id),
        vec![pair("ai:vision", "stone"), pair("manual", "rock")]
    );
    assert!(c.tag_reviews(id).unwrap().is_empty());
}

/// Undoing a review puts the rejected association back and takes its decisions out of the
/// readback; redoing it brings both back.
#[test]
fn undoing_a_review_restores_the_association_and_hides_its_decisions() {
    let (mut c, ids) = catalog_with(&[("rock.png", "image")]);
    let id = ids[0];
    c.apply_tag_batch(&batch(vec![item(
        id,
        "ai:vision",
        TagMode::Append,
        vec![ai("stone", 0.8), ai("moss", 0.7)],
    )]))
    .unwrap();
    let rev = c.annotation_revision(id).unwrap();
    let op = c
        .apply_tag_review(&TagReviewBatch {
            reviewer: "ai:codex".into(),
            decisions: vec![decision(
                id,
                &rev,
                "moss",
                "ai:vision",
                TagReviewAction::Reject,
            )],
            receipt: None,
        })
        .unwrap()
        .op_id
        .unwrap();
    c.revert_op(op).expect("undo");
    assert!(rows(&c, id).contains(&pair("ai:vision", "moss")));
    assert!(c.tag_reviews(id).unwrap().is_empty());
    c.redo_op(op).expect("redo");
    assert!(!rows(&c, id).contains(&pair("ai:vision", "moss")));
    assert_eq!(c.tag_reviews(id).unwrap().len(), 1);
}

/// A guarded write: a term outside the controlled vocabulary refuses the whole batch; a paused
/// trait (`teach = false`) is still admissible; usage does not move the revision, a new trait
/// does; and `open` still honours a trait scoped to another modality.
#[test]
fn guarded_writes_recheck_scope_and_vocabulary_without_partial_changes() {
    let (mut c, ids) = catalog_with(&[("arch.fbx", "model_3d"), ("wall.png", "image")]);
    c.upsert_trait("subject", "arch", Some("model_3d"), None, false)
        .unwrap();
    let controlled = guard(&c, VocabularyPolicy::Controlled);
    let both = batch(vec![
        item(ids[0], "ai:test", TagMode::Append, vec![ai("arch", 0.8)]),
        item(ids[1], "ai:test", TagMode::Append, vec![ai("arch", 0.8)]),
    ]);
    let err = c
        .apply_tag_batch_guarded(&both, Some(&controlled))
        .unwrap_err();
    assert_eq!(err.code(), Some("vocabulary_term_unknown"), "{err}");
    assert!(
        c.asset_tag_rows(ids[0]).unwrap().is_empty(),
        "nothing partial"
    );

    let mut model_only = both.clone();
    model_only.items.truncate(1);
    c.apply_tag_batch_guarded(&model_only, Some(&controlled))
        .expect("a paused trait is admissible");
    assert_eq!(
        c.vocabulary_revision(VocabularyPolicy::Controlled).unwrap(),
        controlled.revision.clone().unwrap(),
        "usage counts do not invalidate the vocabulary"
    );
    c.upsert_trait("subject", "tower", None, None, false)
        .unwrap();
    let err = c
        .apply_tag_batch_guarded(&model_only, Some(&controlled))
        .unwrap_err();
    assert_eq!(err.code(), Some("vocabulary_conflict"), "{err}");

    let open = guard(&c, VocabularyPolicy::Open);
    let err = c.apply_tag_batch_guarded(&both, Some(&open)).unwrap_err();
    assert_eq!(
        err.code(),
        Some("vocabulary_term_unknown"),
        "open still honours a trait scoped to another modality"
    );
    let free = batch(vec![item(
        ids[1],
        "ai:test",
        TagMode::Append,
        vec![ai("brick", 0.8)],
    )]);
    c.apply_tag_batch_guarded(&free, Some(&open))
        .expect("open admits a new in-schema term");
    assert_ne!(
        c.vocabulary_revision(VocabularyPolicy::Open).unwrap(),
        c.vocabulary_revision(VocabularyPolicy::Controlled).unwrap(),
        "the policy is part of the revision"
    );
}

/// A guard with no revision (a `write_tags` that carried none): the vocabulary may have moved —
/// no conflict — but every term is still held to the policy as the vocabulary stands now.
#[test]
fn a_guard_without_a_revision_still_holds_terms_to_the_current_vocabulary() {
    let (mut c, ids) = catalog_with(&[("arch.fbx", "model_3d")]);
    let unpinned = VocabularyGuard {
        revision: None,
        policy: VocabularyPolicy::Controlled,
    };
    let arch = batch(vec![item(
        ids[0],
        "ai:test",
        TagMode::Append,
        vec![ai("arch", 0.8)],
    )]);
    let err = c
        .apply_tag_batch_guarded(&arch, Some(&unpinned))
        .unwrap_err();
    assert_eq!(err.code(), Some("vocabulary_term_unknown"), "{err}");
    assert!(c.asset_tag_rows(ids[0]).unwrap().is_empty());
    c.upsert_trait("subject", "arch", None, None, false)
        .unwrap();
    c.upsert_trait("subject", "unrelated", None, None, false)
        .unwrap();
    c.apply_tag_batch_guarded(&arch, Some(&unpinned))
        .expect("the vocabulary moved, and no revision was carried: no conflict");
    assert_eq!(c.asset_tag_rows(ids[0]).unwrap()[0].value, "arch");
}

/// An asset removed to the Trash after approval is not written by a guarded batch or review.
#[test]
fn guarded_authoring_refuses_an_asset_trashed_after_approval() {
    let (mut c, ids) = catalog_with(&[("arch.fbx", "model_3d")]);
    c.apply_tag_batch(&batch(vec![item(
        ids[0],
        "ai:vision",
        TagMode::Append,
        vec![ai("arch", 0.8)],
    )]))
    .unwrap();
    let rev = c.annotation_revision(ids[0]).unwrap();
    let open = guard(&c, VocabularyPolicy::Open);
    c.conn
        .execute("UPDATE asset SET deleted_at = 1 WHERE id = ?1", [ids[0]])
        .unwrap();
    let write = batch(vec![item(
        ids[0],
        "ai:test",
        TagMode::Append,
        vec![ai("stone", 0.8)],
    )]);
    assert!(c.apply_tag_batch_guarded(&write, Some(&open)).is_err());
    let review = TagReviewBatch {
        reviewer: "ai:codex".into(),
        decisions: vec![decision(
            ids[0],
            &rev,
            "arch",
            "ai:vision",
            TagReviewAction::Reject,
        )],
        receipt: None,
    };
    assert!(c.apply_tag_review_guarded(&review, Some(&open)).is_err());
    assert_eq!(rows(&c, ids[0]), vec![pair("ai:vision", "arch")]);
}

/// A rescan that changes the primary file changes the annotation revision, so a result approved
/// against the old file is refused.
#[test]
fn source_identity_changes_invalidate_pending_annotations() {
    let (mut c, ids) = catalog_with(&[("arch.fbx", "model_3d")]);
    let mut write = batch(vec![item(
        ids[0],
        "ai:test",
        TagMode::Append,
        vec![ai("arch", 0.8)],
    )]);
    write.items[0].expected_revision = Some(c.annotation_revision(ids[0]).unwrap());
    c.conn
        .execute(
            "UPDATE asset_file SET mtime = mtime + 1
              WHERE id = (SELECT primary_file_id FROM asset WHERE id = ?1)",
            [ids[0]],
        )
        .unwrap();
    let open = guard(&c, VocabularyPolicy::Open);
    assert!(matches!(
        c.apply_tag_batch_guarded(&write, Some(&open)),
        Err(CoreError::RevisionConflict { .. })
    ));
    assert!(c.asset_tag_rows(ids[0]).unwrap().is_empty());
}

/// A review's accepted terms are checked against the vocabulary; a rejection never is.
#[test]
fn a_guarded_review_checks_only_what_it_accepts() {
    let (mut c, ids) = catalog_with(&[("arch.fbx", "model_3d")]);
    c.apply_tag_batch(&batch(vec![item(
        ids[0],
        "ai:stub",
        TagMode::Append,
        vec![ai("tower", 0.8), ai("wrong", 0.4)],
    )]))
    .unwrap();
    let rev = c.annotation_revision(ids[0]).unwrap();
    let accept_unknown = TagReviewBatch {
        reviewer: "ai:codex".into(),
        decisions: vec![decision(
            ids[0],
            &rev,
            "tower",
            "ai:stub",
            TagReviewAction::Accept,
        )],
        receipt: None,
    };
    let err = c
        .apply_tag_review_guarded(&accept_unknown, Some(&guard(&c, EXTEND)))
        .unwrap_err();
    assert_eq!(err.code(), Some("vocabulary_term_unknown"), "{err}");
    let reject_unknown = TagReviewBatch {
        reviewer: "ai:codex".into(),
        decisions: vec![decision(
            ids[0],
            &rev,
            "wrong",
            "ai:stub",
            TagReviewAction::Reject,
        )],
        receipt: Some(TagReceiptKey {
            request_id: "r".into(),
            digest: "d".into(),
        }),
    };
    c.apply_tag_review_guarded(&reject_unknown, Some(&guard(&c, EXTEND)))
        .expect("rejecting an out-of-vocabulary term needs no trait");
    assert_eq!(
        c.tag_request_receipt("r").unwrap().unwrap().result["reviewed_decisions"],
        1
    );
}

fn proposal(id: &str, revision: String, changes: Vec<VocabularyChange>) -> VocabularyProposal {
    VocabularyProposal {
        request_id: id.into(),
        expected_revision: revision,
        changes,
    }
}

fn trait_change(
    value: &str,
    scope: Option<&str>,
    note: Option<&str>,
    teach: bool,
) -> VocabularyChange {
    VocabularyChange::Trait {
        namespace: "subject".into(),
        value: value.into(),
        scope: scope.map(str::to_string),
        usage_note: note.map(str::to_string),
        teach,
    }
}

/// A proposal's changes commit together and replay from their receipt; a later proposal cannot
/// overwrite an existing trait's guidance or teaching, and a bad change rolls back the good one.
#[test]
fn proposals_commit_together_replay_and_preserve_existing_guidance() {
    let (mut c, _) = catalog_with(&[]);
    let taxonomy = c.create_taxonomy("Game", true).unwrap();
    let first = proposal(
        "p1",
        c.vocabulary_revision(EXTEND).unwrap(),
        vec![
            trait_change("Arch", Some("model_3d"), Some("Curved doorway"), false),
            VocabularyChange::Category {
                taxonomy_id: taxonomy,
                parent_id: None,
                label: "Architecture".into(),
                reason: "Group structures".into(),
            },
        ],
    );
    let result = c
        .apply_vocabulary_proposal(&first, EXTEND, "digest")
        .unwrap();
    assert_eq!(result["changes"].as_array().unwrap().len(), 2);
    assert_eq!(result["changes"][0]["reused"], false);
    assert_ne!(result["revision"], first.expected_revision.as_str());
    assert_eq!(
        c.apply_vocabulary_proposal(&first, EXTEND, "digest")
            .unwrap(),
        result,
        "a replay answers the receipt"
    );
    let err = c
        .apply_vocabulary_proposal(&first, EXTEND, "other")
        .unwrap_err();
    assert_eq!(err.code(), Some("request_conflict"), "{err}");

    let bad = proposal(
        "p2",
        c.vocabulary_revision(EXTEND).unwrap(),
        vec![
            trait_change("New term", None, None, false),
            VocabularyChange::Category {
                taxonomy_id: taxonomy,
                parent_id: Some(999),
                label: "Broken".into(),
                reason: "Bad parent".into(),
            },
        ],
    );
    assert!(c.apply_vocabulary_proposal(&bad, EXTEND, "bad").is_err());
    assert!(!c
        .list_vocabulary()
        .unwrap()
        .iter()
        .any(|t| t.value == "New term"));
    assert!(c.tag_request_receipt("p2").unwrap().is_none());

    let overwrite = proposal(
        "p3",
        c.vocabulary_revision(EXTEND).unwrap(),
        vec![trait_change("arch", None, None, true)],
    );
    assert!(c
        .apply_vocabulary_proposal(&overwrite, EXTEND, "o")
        .is_err());
    let arch = c
        .list_vocabulary()
        .unwrap()
        .into_iter()
        .find(|t| t.value == "Arch")
        .unwrap();
    assert_eq!(arch.usage_note.as_deref(), Some("Curved doorway"));
    assert!(!arch.teach);
}

/// Two incompatible changes in one proposal refuse it whole — no trait, no receipt.
#[test]
fn conflicting_changes_roll_back_prior_steps_and_receipt() {
    let (mut c, _) = catalog_with(&[]);
    let before = c.vocabulary_revision(EXTEND).unwrap();
    let p = proposal(
        "rollback",
        before.clone(),
        vec![
            trait_change("tower", None, None, false),
            trait_change("TOWER", None, None, true),
        ],
    );
    assert!(c.apply_vocabulary_proposal(&p, EXTEND, "digest").is_err());
    assert_eq!(c.vocabulary_revision(EXTEND).unwrap(), before);
    assert!(c.tag_request_receipt("rollback").unwrap().is_none());
}

/// Under `controlled` an agent may not extend the vocabulary; a stale revision is a conflict.
#[test]
fn proposals_honour_the_policy_and_the_revision() {
    let (mut c, _) = catalog_with(&[]);
    let p = proposal(
        "p",
        c.vocabulary_revision(VocabularyPolicy::Controlled).unwrap(),
        vec![trait_change("tower", None, None, false)],
    );
    let err = c
        .apply_vocabulary_proposal(&p, VocabularyPolicy::Controlled, "d")
        .unwrap_err();
    assert_eq!(err.code(), Some("vocabulary_policy_denied"), "{err}");
    let stale = proposal("q", "v2-stale".into(), p.changes.clone());
    let err = c
        .apply_vocabulary_proposal(&stale, EXTEND, "d")
        .unwrap_err();
    assert_eq!(err.code(), Some("vocabulary_conflict"), "{err}");
    let schema = proposal(
        "s",
        c.vocabulary_revision(EXTEND).unwrap(),
        vec![VocabularyChange::Trait {
            namespace: "technical".into(),
            value: "lod".into(),
            scope: None,
            usage_note: None,
            teach: false,
        }],
    );
    assert!(
        matches!(
            c.apply_vocabulary_proposal(&schema, EXTEND, "d"),
            Err(CoreError::Invalid(_))
        ),
        "a proposal cannot open a namespace a model may not write"
    );
}

/// Traits, categories and aliases stay apart: a category alias is not a trait, a category is
/// reused by its path, a synonym proposed as a trait is not merged into another, and nothing
/// proposed assigns a category or adds a rule.
#[test]
fn vocabulary_aliases_do_not_merge_traits_or_change_pinned_categories() {
    let (mut c, ids) = catalog_with(&[("tower.obj", "model_3d")]);
    let game = c.create_taxonomy("Game", true).unwrap();
    let other = c.create_taxonomy("Other", false).unwrap();
    let root = c
        .add_category(game, None, "Buildings", "Buildings")
        .unwrap();
    let towers = c
        .add_category(game, Some(root), "Towers", "Buildings/Towers")
        .unwrap();
    c.add_category_alias(towers, "spire").unwrap();
    c.assign_category_manual(ids[0], towers, game).unwrap();
    let pinned = c.categories_of(ids[0], game).unwrap();
    let before = c.vocabulary_revision(EXTEND).unwrap();
    let err = c
        .validate_vocabulary_assignments(
            &VocabularyGuard {
                revision: Some(before.clone()),
                policy: EXTEND,
            },
            &[(ids[0], "subject", "spire")],
        )
        .unwrap_err();
    assert_eq!(
        err.code(),
        Some("vocabulary_term_unknown"),
        "a category alias is not a canonical trait"
    );
    let result = c
        .apply_vocabulary_proposal(
            &proposal(
                "taxonomy",
                before,
                vec![
                    VocabularyChange::Category {
                        taxonomy_id: game,
                        parent_id: Some(root),
                        label: "  TOWERS  ".into(),
                        reason: "Reuse the canonical category".into(),
                    },
                    trait_change("spire", Some("model_3d"), None, false),
                    trait_change("tower", Some("model_3d"), None, false),
                ],
            ),
            EXTEND,
            "digest",
        )
        .unwrap();
    assert_eq!(result["changes"][0]["id"], towers);
    assert_eq!(result["changes"][0]["reused"], true);
    assert_eq!(
        c.list_vocabulary()
            .unwrap()
            .iter()
            .filter(|t| t.is_trait)
            .count(),
        2,
        "synonyms are not merged"
    );
    assert_eq!(c.categories_of(ids[0], game).unwrap(), pinned);
    assert!(c.list_categories(other).unwrap().is_empty());
    assert!(c.list_rules(game).unwrap().is_empty());
    let after = c.vocabulary_revision(EXTEND).unwrap();
    c.validate_vocabulary_assignments(
        &VocabularyGuard {
            revision: Some(after.clone()),
            policy: EXTEND,
        },
        &[(ids[0], "subject", "spire")],
    )
    .expect("an approved trait is admissible");
    let cross = proposal(
        "cross",
        after.clone(),
        vec![VocabularyChange::Category {
            taxonomy_id: other,
            parent_id: Some(root),
            label: "New".into(),
            reason: "A parent from another taxonomy".into(),
        }],
    );
    assert!(c.apply_vocabulary_proposal(&cross, EXTEND, "x").is_err());
    assert_eq!(c.vocabulary_revision(EXTEND).unwrap(), after);
}

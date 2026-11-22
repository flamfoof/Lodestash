//! An `exact_tag` rule names the tag as the catalog stores it — `<namespace>:<value>` — whether
//! written now (`add_rule`) or before (M38). v2 P7 API gaps 3; ENGINE-API §2 `add_rule`.

use super::*;

/// A catalog with one asset per `(file, [(namespace, value)])`, tagged by hand.
fn tagged(files: &[(&str, &[(&str, &str)])]) -> (Catalog, Vec<i64>) {
    let mut c = Catalog::open_in_memory().expect("open");
    c.seed_media_types().expect("seed");
    let src = c
        .upsert_import_source("Lib", "C:/lib", "folder")
        .expect("src");
    let mut ids = Vec::new();
    for (i, (file, tags)) in files.iter().enumerate() {
        c.record_crawl(
            src,
            None,
            &[CrawlRecord {
                workspace_rel: None,
                content_hash: None,
                rel_path: (*file).to_string(),
                name: (*file).to_string(),
                media_type: "image".into(),
                size_bytes: 1,
                mtime: i as i64,
            }],
        )
        .expect("crawl");
        let id: i64 = c
            .conn
            .query_row(
                "SELECT a.id FROM asset a JOIN asset_file af ON af.id = a.primary_file_id
                  WHERE af.rel_path = ?1",
                params![file],
                |r| r.get(0),
            )
            .expect("asset");
        let tags: Vec<TagAssignment> = tags
            .iter()
            .map(|(ns, v)| TagAssignment::exact(ns, v))
            .collect();
        c.set_tags(id, "manual", None, &tags).expect("tags");
        ids.push(id);
    }
    (c, ids)
}

fn patterns(c: &Catalog, tax: i64) -> Vec<String> {
    c.list_rules(tax)
        .expect("rules")
        .into_iter()
        .map(|r| r.4)
        .collect()
}

#[test]
fn a_bare_exact_tag_pattern_takes_the_namespace_of_the_tag_it_names() {
    let (c, _) = tagged(&[
        ("a.png", &[("material", "metal"), ("free", "rock")]),
        ("b.png", &[("material", "metal"), ("mood", "metal")]),
        ("c.png", &[("mood", "metal")]),
        ("d.png", &[("material", "metal")]),
    ]);
    // A namespaced pattern is normalised as `normalize_tag` writes the stored name.
    assert_eq!(
        c.exact_tag_pattern(" Material:Metal_Plate ").unwrap(),
        "material:metal plate"
    );
    assert_eq!(c.exact_tag_pattern("rock").unwrap(), "free:rock");
    assert_eq!(c.exact_tag_pattern("ROCK").unwrap(), "free:rock");
    // `metal` is a material on three assets and a mood on two: the most used namespace wins.
    assert_eq!(c.exact_tag_pattern("metal").unwrap(), "material:metal");
    // No tag carries it yet: `free`, the namespace a tag without one is stored under.
    assert_eq!(c.exact_tag_pattern("Low_Poly").unwrap(), "free:low poly");
    for nothing in ["", "  ", "_", ":rock", "mood:", "mood: _ "] {
        let e = c.exact_tag_pattern(nothing).unwrap_err();
        assert_eq!(e.kind(), crate::error::ErrorKind::Invalid, "{nothing:?}");
    }
}

#[test]
fn a_bare_exact_tag_rule_written_now_matches() {
    let (mut c, ids) = tagged(&[("rock.png", &[("free", "rock")]), ("other.png", &[])]);
    let tax = c.create_taxonomy("Default", true).expect("tax");
    let cat = c.add_category(tax, None, "Nature", "Nature").expect("cat");
    c.add_rule(tax, cat, "exact_tag", "Rock", 100)
        .expect("rule");
    // Other match types are stored as given.
    c.add_rule(tax, cat, "alias", "Low_Poly", 100)
        .expect("alias");
    assert_eq!(patterns(&c, tax), ["free:rock", "Low_Poly"]);
    let run = c.apply_mapping_counted(tax).expect("apply");
    assert_eq!((run.assigned, run.unassigned), (1, 1));
    assert_eq!(c.categories_of(ids[0], tax).expect("cats")[0].1, "Nature");
}

/// M38 on a catalog holding rules written bare by an earlier build: each gets the namespace
/// `add_rule` would give it now, the other rules are untouched, and Apply then matches.
#[test]
fn m38_gives_bare_exact_tag_rules_their_namespace() {
    let (mut c, ids) = tagged(&[
        ("rock.png", &[("free", "rock")]),
        ("plate.png", &[("material", "metal plate")]),
        ("gloom.png", &[("mood", "dark"), ("color", "dark")]),
        ("gloom2.png", &[("mood", "dark")]),
    ]);
    let tax = c.create_taxonomy("Default", true).expect("tax");
    let cat = c.add_category(tax, None, "Stuff", "Stuff").expect("cat");
    // What an earlier build stored: the bare values, straight into the table.
    for (match_type, pattern) in [
        ("exact_tag", "rock"),
        ("exact_tag", " Metal_Plate "),
        ("exact_tag", "DARK"),
        ("exact_tag", "unheard"),
        ("exact_tag", "free:rock"),
        ("exact_tag", "_"),
        ("alias", "rock"),
        ("media_type", "image"),
    ] {
        c.conn
            .execute(
                "INSERT INTO mapping_rule (taxonomy_id, category_id, match_type, pattern, priority)
                 VALUES (?1, ?2, ?3, ?4, 100)",
                params![tax, cat, match_type, pattern],
            )
            .expect("an old rule");
    }
    assert_eq!(
        c.apply_mapping_counted(tax).expect("apply").assigned,
        4,
        "before: only the namespaced rule and the media_type rule match anything"
    );
    let before = c.list_rules(tax).expect("rules");

    // Rewound to the version before M38.
    c.conn
        .execute_batch("PRAGMA user_version = 37;")
        .expect("rewind");
    c.apply_migrations_up_to(38).expect("M38");

    assert_eq!(
        patterns(&c, tax),
        [
            "free:rock",
            "material:metal plate",
            "mood:dark",
            "free:unheard",
            "free:rock",
            "_",
            "rock",
            "image"
        ]
    );
    let after = c.list_rules(tax).expect("rules");
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(
            (b.0, b.1, &b.3, b.5, b.6),
            (a.0, a.1, &a.3, a.5, a.6),
            "only the pattern changes"
        );
    }
    // Now each bare rule matches the tag it named; the first rule (priority, then id) claims it.
    c.conn
        .execute(
            "UPDATE mapping_rule SET enabled = 0 WHERE match_type = 'media_type'",
            [],
        )
        .expect("drop the catch-all");
    let run = c.apply_mapping_counted(tax).expect("apply");
    assert_eq!(run.assigned, 4, "rock, the plate and both dark assets");
    for id in &ids {
        assert_eq!(c.categories_of(*id, tax).expect("cats").len(), 1);
    }
}

/// M38 stores exactly what `add_rule` would (review-fixes-1 #4): a namespaced pattern written
/// unnormalised, a value with tabs and newlines in it, and one in non-ASCII capitals all come out
/// as `exact_tag_pattern` writes them — the SQL step this replaced lowered ASCII only, kept tabs,
/// and skipped any pattern with a `:` — and then match the tags they name.
#[test]
fn m38_stores_each_exact_tag_pattern_as_add_rule_would() {
    let (mut c, ids) = tagged(&[
        ("plate.png", &[("material", "metal plate")]),
        ("iron.png", &[("free", "rusty old iron")]),
        ("eclat.png", &[("free", "Éclat Doré")]),
    ]);
    let tax = c.create_taxonomy("Default", true).expect("tax");
    let cat = c.add_category(tax, None, "Stuff", "Stuff").expect("cat");
    let old = [
        " Material:Metal_Plate ",
        "Rusty\tOld\nIron",
        "ÉCLAT  DORÉ",
        "mood:\t_",
    ];
    for pattern in old {
        c.conn
            .execute(
                "INSERT INTO mapping_rule (taxonomy_id, category_id, match_type, pattern, priority)
                 VALUES (?1, ?2, 'exact_tag', ?3, 100)",
                params![tax, cat, pattern],
            )
            .expect("an old rule");
    }
    assert_eq!(
        c.apply_mapping_counted(tax).expect("apply").assigned,
        0,
        "before: none of them matches"
    );

    c.conn
        .execute_batch("PRAGMA user_version = 37;")
        .expect("rewind");
    c.apply_migrations_up_to(38).expect("M38");

    let want: Vec<String> = old[..3]
        .iter()
        .map(|p| c.exact_tag_pattern(p).expect("add_rule's form"))
        .collect();
    assert_eq!(
        want,
        [
            "material:metal plate",
            "free:rusty old iron",
            "free:éclat doré"
        ]
    );
    let mut got = patterns(&c, tax);
    assert_eq!(
        got.pop().as_deref(),
        Some("mood:\t_"),
        "names no tag: left as it was"
    );
    assert_eq!(got, want);
    assert_eq!(c.apply_mapping_counted(tax).expect("apply").assigned, 3);
    for id in &ids {
        assert_eq!(c.categories_of(*id, tax).expect("cats").len(), 1);
    }
}

//! Duplicates and Stats (v2 P7 API plan, slice 4) through HTTP as the person, on a temp catalog.

mod common;

use axum::http::{Method, StatusCode};
use common::{send, sign_in, ui, Fixture, ORIGIN};
use lodestash_core::catalog::CrawlRecord;
use serde_json::{json, Value};

/// `(name, media type, size, content hash)`.
const FILES: &[(&str, &str, i64, &str)] = &[
    ("a.png", "image", 100, "H-small"),
    ("b.png", "image", 100, "H-small"),
    ("c.png", "image", 100, "H-small"),
    ("d.png", "image", 900, "H-big"),
    ("e.png", "image", 900, "H-big"),
    ("f.wav", "audio", 50, "H-f"),
    ("g.png", "image", 300, "H-g"),
    ("h.png", "image", 310, "H-h"),
    ("i.png", "image", 320, "H-i"),
];

struct St {
    f: Fixture,
    cookie: String,
}

impl St {
    async fn new() -> St {
        let f = Fixture::new(|cat, _| {
            let src = cat.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
            let records: Vec<CrawlRecord> = FILES
                .iter()
                .map(|(n, m, s, h)| CrawlRecord {
                    rel_path: (*n).into(),
                    name: (*n).into(),
                    media_type: (*m).into(),
                    size_bytes: *s,
                    mtime: 1,
                    workspace_rel: None,
                    content_hash: Some((*h).into()),
                })
                .collect();
            cat.record_crawl(src, None, &records).unwrap();
        });
        let cookie = sign_in(&f).await;
        St { f, cookie }
    }

    async fn get(&self, uri: &str) -> (StatusCode, Value) {
        send(self.f.app(), ui(Method::GET, uri, &self.cookie, None, None)).await
    }

    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        send(
            self.f.app(),
            ui(Method::POST, uri, &self.cookie, Some(ORIGIN), Some(body)),
        )
        .await
    }

    fn id(&self, name: &str) -> i64 {
        let cat = lodestash_core::catalog::Catalog::open_reader(&self.f.cfg.catalog).unwrap();
        let ids = cat.recent_asset_ids(100).unwrap();
        cat.asset_summaries_with_trash(&ids)
            .unwrap()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap()
            .id
    }

    fn sql(&self, batch: &str) {
        rusqlite::Connection::open(&self.f.cfg.catalog)
            .unwrap()
            .execute_batch(batch)
            .unwrap();
    }
}

fn names(group: &Value) -> Vec<&str> {
    group["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect()
}

/// Exact groups share a content hash; the group that frees the most comes first; the keeper is
/// the highest status, then the earliest; a removed member leaves its group.
#[tokio::test]
async fn exact_groups_have_a_keeper_and_lose_removed_members() {
    let s = St::new().await;
    let (st, d) = s.get("/v1/duplicates").await;
    assert_eq!(st, StatusCode::OK, "{d}");
    let groups = d["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2, "{d}");
    assert_eq!(
        names(&groups[0]),
        ["d.png", "e.png"],
        "900 bytes to free: first"
    );
    assert_eq!(names(&groups[1]), ["a.png", "b.png", "c.png"]);
    let big = &groups[0];
    assert_eq!(
        (
            big["key"].as_str(),
            big["kind"].as_str(),
            big["size_bytes"].as_i64()
        ),
        (Some("H-big"), Some("exact"), Some(900))
    );
    assert_eq!(big["keeper_id"], s.id("d.png"), "the earliest indexed");
    assert_eq!(big["reason"], "byte-identical · same pack");
    assert_eq!(
        big["assets"][0]["size_bytes"], 900,
        "members are full summaries"
    );
    assert_eq!(s.get("/v1/duplicates?kind=exact").await.1, d);

    // A confirmed member outranks an earlier one.
    s.post(
        "/v1/assets/confirm",
        json!({ "asset_ids": [s.id("c.png")], "on": true }),
    )
    .await;
    let (_, d) = s.get("/v1/duplicates").await;
    let small = &d["groups"][1];
    assert_eq!(small["keeper_id"], s.id("c.png"));
    assert_eq!(names(small), ["c.png", "a.png", "b.png"], "keeper first");

    // Removing one of a pair dissolves the group; the count on the badge agrees.
    s.post("/v1/assets/trash", json!({ "asset_ids": [s.id("e.png")] }))
        .await;
    let (_, d) = s.get("/v1/duplicates").await;
    assert_eq!(d["groups"].as_array().unwrap().len(), 1, "{d}");
    assert_eq!(s.get("/v1/library/counts").await.1["duplicate_groups"], 1);

    let (st, e) = s.get("/v1/duplicates?kind=fuzzy").await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_argument"))
    );
}

/// Near groups are pictures whose perceptual hashes are within six bits — different bytes.
#[tokio::test]
async fn near_groups_are_by_perceptual_hash() {
    let s = St::new().await;
    assert_eq!(
        s.get("/v1/duplicates?kind=near").await.1,
        json!({ "groups": [] }),
        "nothing is hashed yet"
    );
    s.sql(
        "UPDATE asset_file SET perceptual_hash = 'ff00ff00ff00ff00' WHERE rel_path = 'g.png';
         UPDATE asset_file SET perceptual_hash = 'ff00ff00ff00ff03' WHERE rel_path = 'h.png';
         UPDATE asset_file SET perceptual_hash = '00ff00ff00ff00ff' WHERE rel_path = 'i.png';",
    );
    let (st, d) = s.get("/v1/duplicates?kind=near").await;
    assert_eq!(st, StatusCode::OK, "{d}");
    let groups = d["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1, "{d}");
    assert_eq!(names(&groups[0]), ["g.png", "h.png"]);
    assert_eq!(groups[0]["kind"], "near");
    // Two bits of 64 apart: 96.875 % alike, said rounded down (IDENTIFICATION-AND-SEARCH §8).
    assert_eq!(groups[0]["similarity"], 96, "{d}");
    assert_eq!(
        groups[0]["reason"], "perceptual hash · 96% similar · same pack",
        "{d}"
    );
    let (_, exact) = s.get("/v1/duplicates").await;
    let exact = exact["groups"].as_array().unwrap();
    assert!(!exact.is_empty());
    assert!(
        exact.iter().all(|g| g["similarity"].is_null()),
        "an exact group has no percentage: {exact:?}"
    );
}

/// The overview's totals are the live library's: they add up, and a removed asset leaves them.
#[tokio::test]
async fn stats_totals_are_the_live_library() {
    let s = St::new().await;
    let (st, stats) = s.get("/v1/library/stats").await;
    assert_eq!(st, StatusCode::OK, "{stats}");
    let bytes: i64 = FILES.iter().map(|f| f.2).sum();
    assert_eq!(stats["total_assets"], 9);
    assert_eq!(stats["bytes_total"], bytes);
    assert_eq!(stats["libraries"], 1);
    assert_eq!(stats["duplicate_groups"], 2);
    assert_eq!(
        stats["identified"].as_u64().unwrap() + stats["unidentified"].as_u64().unwrap(),
        9
    );
    let by_type = stats["by_type"].as_array().unwrap();
    let of = |code: &str| by_type.iter().find(|t| t["media_type"] == code).unwrap();
    assert_eq!(
        (of("image")["count"].as_u64(), of("audio")["count"].as_u64()),
        (Some(8), Some(1))
    );
    assert_eq!(
        by_type
            .iter()
            .map(|t| t["bytes"].as_i64().unwrap())
            .sum::<i64>(),
        bytes,
        "the types add up to the total"
    );
    let heaviest: Vec<&str> = stats["heaviest"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(heaviest, ["d.png", "e.png", "i.png", "h.png", "g.png"]);
    assert_eq!(
        stats["by_pack"],
        json!([]),
        "no asset here came from a pack"
    );

    s.post("/v1/assets/trash", json!({ "asset_ids": [s.id("d.png")] }))
        .await;
    let (_, stats) = s.get("/v1/library/stats").await;
    assert_eq!(stats["total_assets"], 8);
    assert_eq!(stats["bytes_total"], bytes - 900);
    assert_eq!(stats["heaviest"][0]["name"], "e.png");
}

/// The model with the most triangles and its share of them (the insight "<model> alone is N% of
/// all triangles"), ties to the lower id; each heaviest asset's description beside it, trimmed and
/// cut to 160 characters; a removed model leaves the lead to the next.
#[tokio::test]
async fn the_model_with_the_most_triangles_and_the_heaviest_descriptions_are_answered() {
    let s = St::new().await;
    let (_, stats) = s.get("/v1/library/stats").await;
    assert_eq!(stats["most_triangles"], Value::Null, "no model, no lead");
    assert_eq!(
        stats["heaviest_descriptions"],
        json!([null, null, null, null, null])
    );

    let long = "x".repeat(200);
    s.sql(&format!(
        "UPDATE asset SET media_type_id = (SELECT id FROM media_type WHERE code = 'model_3d'),
                          tri_count = 300 WHERE name IN ('e.png', 'g.png');
         UPDATE asset SET media_type_id = (SELECT id FROM media_type WHERE code = 'model_3d'),
                          tri_count = 100 WHERE name = 'h.png';
         UPDATE asset SET description = '  a cut gem  ' WHERE name = 'e.png';
         UPDATE asset SET description = '{long}' WHERE name = 'd.png';
         UPDATE asset SET description = '   ' WHERE name = 'i.png';"
    ));
    let (st, stats) = s.get("/v1/library/stats").await;
    assert_eq!(st, StatusCode::OK, "{stats}");
    assert_eq!(stats["triangles_total"], 700);
    let lead = &stats["most_triangles"];
    assert_eq!(
        lead["asset"]["name"], "e.png",
        "a tie goes to the lower id: {lead}"
    );
    assert_eq!(lead["asset"]["id"], s.id("e.png"));
    assert_eq!(
        (lead["triangles"].as_i64(), lead["percent"].as_i64()),
        (Some(300), Some(43))
    );
    // heaviest: d, e, i, h, g — one description each, in that order.
    assert_eq!(
        stats["heaviest_descriptions"],
        json!(["x".repeat(160), "a cut gem", null, null, null])
    );

    s.post("/v1/assets/trash", json!({ "asset_ids": [s.id("e.png")] }))
        .await;
    let (_, stats) = s.get("/v1/library/stats").await;
    assert_eq!(stats["most_triangles"]["asset"]["name"], "g.png");
    assert_eq!(
        stats["most_triangles"]["percent"], 75,
        "300 of the 400 left"
    );
}

/// The graph's tags and counts are the vocabulary's; tags on one asset are linked; dependency
/// edges are the catalog's; untagged assets are counted, not drawn.
#[tokio::test]
async fn the_tag_graph_agrees_with_the_vocabulary() {
    let s = St::new().await;
    let (st, empty) = s.get("/v1/library/tag-graph").await;
    assert_eq!(st, StatusCode::OK, "{empty}");
    assert_eq!(empty["tags"], json!([]));
    assert_eq!(empty["unidentified"], 9);

    let (a, b, g) = (s.id("a.png"), s.id("b.png"), s.id("g.png"));
    s.post(
        "/v1/tags/assign",
        json!({ "asset_ids": [a, b, g], "value": "stone" }),
    )
    .await;
    s.post(
        "/v1/tags/assign",
        json!({ "asset_ids": [a, b], "value": "mossy" }),
    )
    .await;
    s.sql(&format!(
        "INSERT INTO asset_relationship (id, from_asset_id, to_asset_id, kind, source, state)
         VALUES (900, {a}, {g}, 'uses_texture', 'unity_meta', 'resolved');"
    ));

    let (_, graph) = s.get("/v1/library/tag-graph").await;
    let tags = graph["tags"].as_array().unwrap();
    let count = |value: &str| {
        tags.iter()
            .find(|t| t["value"] == value)
            .unwrap_or_else(|| panic!("no {value} in {graph}"))["count"]
            .as_i64()
            .unwrap()
    };
    assert_eq!((count("stone"), count("mossy")), (3, 2));
    let (_, listed) = s.f.get("/v1/tags").await;
    for t in listed["tags"].as_array().unwrap() {
        assert_eq!(
            count(t["value"].as_str().unwrap()),
            t["count"],
            "as list_tags counts it"
        );
    }
    assert_eq!(graph["links"].as_array().unwrap().len(), 1);
    assert_eq!(graph["links"][0]["weight"], 2, "two assets carry both");
    assert_eq!(graph["asset_count"], 3);
    assert_eq!(graph["unidentified"], 6);
    assert_eq!(
        graph["dependency_edges"],
        json!([{ "from": a, "to": g, "kind": "uses_texture" }])
    );
    assert_eq!(graph["link_count"], 1);
}

/// Disk weight by pack is by the pack's id: two packs that share a name are two rows, each with
/// its own id, count and bytes — heaviest first.
#[tokio::test]
async fn packs_that_share_a_name_are_weighed_apart() {
    let s = St::new().await;
    let (a, b, d) = (s.id("a.png"), s.id("b.png"), s.id("d.png"));
    s.sql(&format!(
        "INSERT INTO package (id, uuid, source_id, package_path, name) VALUES
             (10, 'p10', 1, 'G:/cache/A/Rocks.unitypackage', 'Rocks'),
             (11, 'p11', 1, 'G:/cache/B/Rocks.unitypackage', 'Rocks');
         UPDATE asset SET package_id = 10 WHERE id IN ({a}, {b});
         UPDATE asset SET package_id = 11 WHERE id = {d};"
    ));
    let (st, stats) = s.get("/v1/library/stats").await;
    assert_eq!(st, StatusCode::OK, "{stats}");
    assert_eq!(
        stats["by_pack"],
        json!([
            { "package_id": 11, "name": "Rocks", "count": 1, "bytes": 900 },
            { "package_id": 10, "name": "Rocks", "count": 2, "bytes": 200 },
        ])
    );

    // A removed asset leaves its pack's weight.
    s.post("/v1/assets/trash", json!({ "asset_ids": [b] }))
        .await;
    let (_, stats) = s.get("/v1/library/stats").await;
    assert_eq!(
        stats["by_pack"][1],
        json!({ "package_id": 10, "name": "Rocks", "count": 1, "bytes": 100 })
    );
}

fn group_names(d: &Value) -> Vec<Vec<&str>> {
    d["groups"].as_array().unwrap().iter().map(names).collect()
}

/// *Keep both* (v2 P8 Task 8): a kept group leaves the list, the badge and the Stats count; it
/// is listed with `dismissed=only` (and `include`), marked; restore — or the person's Undo —
/// brings it back. A group is remembered by its member set: a copy joining it is a new group,
/// shown again. A group that changed since it was shown is `409`.
#[tokio::test]
async fn a_duplicate_group_can_be_kept_and_un_kept() {
    let s = St::new().await;
    // c.png is in the Trash: the group the person sees is {a, b}.
    let c = s.id("c.png");
    s.post("/v1/assets/trash", json!({ "asset_ids": [c] }))
        .await;
    let (_, d) = s.get("/v1/duplicates").await;
    assert_eq!(
        group_names(&d),
        [vec!["d.png", "e.png"], vec!["a.png", "b.png"]]
    );
    assert_eq!(d["groups"][1]["dismissed"], false);

    // The web's shape: kind and key.
    let (st, kept) = s
        .post(
            "/v1/duplicates/dismiss",
            json!({ "kind": "exact", "key": "H-small" }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{kept}");
    assert_eq!(kept["changed"], 1);
    let op = kept["op_id"].as_i64().expect("an undoable op");
    assert_eq!(
        group_names(&s.get("/v1/duplicates").await.1),
        [vec!["d.png", "e.png"]]
    );
    assert_eq!(s.get("/v1/library/counts").await.1["duplicate_groups"], 1);
    assert_eq!(s.get("/v1/library/stats").await.1["duplicate_groups"], 1);
    let (_, only) = s.get("/v1/duplicates?dismissed=only").await;
    assert_eq!(group_names(&only), [vec!["a.png", "b.png"]]);
    assert_eq!(only["groups"][0]["dismissed"], true);
    let (_, all) = s.get("/v1/duplicates?dismissed=include").await;
    assert_eq!(all["groups"].as_array().unwrap().len(), 2);
    // Keeping it again changes nothing.
    let (_, again) = s
        .post(
            "/v1/duplicates/dismiss",
            json!({ "kind": "exact", "key": "H-small" }),
        )
        .await;
    assert_eq!(again["changed"], 0, "{again}");

    // Undo un-keeps; redo keeps again; restore un-keeps.
    let (st, u) = s.post("/v1/undo", json!({ "op_id": op })).await;
    assert_eq!(st, StatusCode::OK, "{u}");
    assert_eq!(
        s.get("/v1/duplicates").await.1["groups"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    s.post("/v1/redo", json!({ "op_id": op })).await;
    assert_eq!(s.get("/v1/library/counts").await.1["duplicate_groups"], 1);
    let (st, r) = s
        .post(
            "/v1/duplicates/restore",
            json!({ "kind": "exact", "key": "H-small" }),
        )
        .await;
    assert_eq!((st, &r["changed"]), (StatusCode::OK, &json!(1)), "{r}");
    assert_eq!(s.get("/v1/library/counts").await.1["duplicate_groups"], 2);

    // Kept again — then a third copy joins (c.png back from the Trash): a new group, shown.
    s.post(
        "/v1/duplicates/dismiss",
        json!({ "kind": "exact", "key": "H-small", "asset_ids": [s.id("b.png"), s.id("a.png")] }),
    )
    .await;
    assert_eq!(s.get("/v1/library/counts").await.1["duplicate_groups"], 1);
    s.post("/v1/assets/restore", json!({ "asset_ids": [c] }))
        .await;
    let (_, d) = s.get("/v1/duplicates").await;
    // A kept pair's set is its pair with the keeper (DATA-MODEL §5 "Keep one member"): the group
    // is shown again with the new copy beside the keeper alone — b.png was decided.
    assert_eq!(
        group_names(&d),
        [vec!["d.png", "e.png"], vec!["a.png", "c.png"]],
        "the group with a new copy is shown again, without the member already kept"
    );
    assert_eq!(s.get("/v1/library/counts").await.1["duplicate_groups"], 2);

    // Keep both on one member over REST (`member_id`): the pair; un-kept by its own restore.
    let (st, r) = s
        .post(
            "/v1/duplicates/dismiss",
            json!({ "kind": "exact", "key": "H-small", "asset_ids": [s.id("a.png"), c], "member_id": c }),
        )
        .await;
    assert_eq!((st, &r["changed"]), (StatusCode::OK, &json!(1)), "{r}");
    assert_eq!(s.get("/v1/library/counts").await.1["duplicate_groups"], 1);
    s.post(
        "/v1/duplicates/restore",
        json!({ "kind": "exact", "key": "H-small", "member_id": c }),
    )
    .await;
    assert_eq!(s.get("/v1/library/counts").await.1["duplicate_groups"], 2);

    // Stale: the members shown are not the group's now; a key that is no group.
    let before = s.get("/v1/duplicates?dismissed=include").await.1;
    let (st, e) = s
        .post(
            "/v1/duplicates/dismiss",
            json!({ "kind": "exact", "key": "H-small", "asset_ids": [s.id("a.png"), s.id("b.png")] }),
        )
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict")),
        "{e}"
    );
    let (st, _) = s
        .post(
            "/v1/duplicates/dismiss",
            json!({ "kind": "exact", "key": "H-nope" }),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) = s
        .post(
            "/v1/duplicates/dismiss",
            json!({ "kind": "fuzzy", "key": "H-small" }),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(
        s.get("/v1/duplicates?dismissed=include").await.1,
        before,
        "a refused request changed nothing"
    );
    let (st, _) = s.get("/v1/duplicates?dismissed=maybe").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

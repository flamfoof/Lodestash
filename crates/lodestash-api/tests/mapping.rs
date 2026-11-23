//! Traits and Mapping (v2 P7 API plan, slice 6a) through HTTP as the person, on a temp catalog.

mod common;

use axum::http::{Method, StatusCode};
use common::{rec, send, sign_in, ui, Fixture, ORIGIN};
use serde_json::{json, Value};

struct Map {
    f: Fixture,
    cookie: String,
}

impl Map {
    async fn new() -> Map {
        let f = Fixture::new(|cat, _| {
            let src = cat.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
            cat.record_crawl(
                src,
                None,
                &[
                    rec("oak.png", "image"),
                    rec("pine.png", "image"),
                    rec("drum.wav", "audio"),
                ],
            )
            .unwrap();
        });
        let cookie = sign_in(&f).await;
        Map { f, cookie }
    }

    async fn get(&self, uri: &str) -> (StatusCode, Value) {
        send(self.f.app(), ui(Method::GET, uri, &self.cookie, None, None)).await
    }

    async fn call(&self, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
        send(
            self.f.app(),
            ui(method, uri, &self.cookie, Some(ORIGIN), Some(body)),
        )
        .await
    }

    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::POST, uri, body).await
    }

    async fn ok(&self, method: Method, uri: &str, body: Value) -> Value {
        let (s, b) = self.call(method, uri, body).await;
        assert_eq!(s, StatusCode::OK, "{uri}: {b}");
        b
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

    async fn traits(&self) -> Value {
        let (s, t) = self.get("/v1/traits").await;
        assert_eq!(s, StatusCode::OK, "{t}");
        t
    }

    async fn taxonomy(&self, id: i64) -> Value {
        let (s, t) = self.get(&format!("/v1/taxonomies/{id}")).await;
        assert_eq!(s, StatusCode::OK, "{t}");
        t
    }

    async fn only_taxonomy(&self) -> i64 {
        let (_, list) = self.get("/v1/taxonomies").await;
        list["taxonomies"][0]["id"].as_i64().unwrap()
    }
}

fn code(v: &Value) -> Option<&str> {
    v["error"]["code"].as_str()
}

fn find<'a>(list: &'a Value, field: &str, want: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|r| r[field] == want)
        .unwrap_or_else(|| panic!("no {field}={want} in {list}"))
}

/// A tag in use is offered for promotion; promoted, it is a trait with its scope and note and
/// keeps its assignments; its teaching, colour and icon change one at a time; demoted, it is a
/// plain tag again and the assets still carry it.
#[tokio::test]
async fn a_tag_is_promoted_styled_and_demoted_without_losing_its_assignments() {
    let m = Map::new().await;
    m.ok(
        Method::POST,
        "/v1/tags/assign",
        json!({ "asset_ids": [m.id("oak.png"), m.id("pine.png")], "value": "bark" }),
    )
    .await;
    let v = m.traits().await;
    assert_eq!(v["traits"], json!([]));
    let bark = find(&v["tags"], "name", "bark");
    assert_eq!(
        (
            bark["count"].as_i64(),
            bark["manual_count"].as_i64(),
            bark["ai_count"].as_i64()
        ),
        (Some(2), Some(2), Some(0))
    );

    m.ok(
        Method::POST,
        "/v1/traits",
        json!({ "value": "bark", "scope": "image", "usage": "rough tree skin", "teach": true }),
    )
    .await;
    let v = m.traits().await;
    assert_eq!(v["tags"], json!([]), "it is a trait now, not a plain tag");
    let bark = find(&v["traits"], "name", "bark").clone();
    assert_eq!(
        (
            bark["scope"].as_str(),
            bark["usage"].as_str(),
            bark["teach"].as_bool(),
            bark["count"].as_i64()
        ),
        (Some("image"), Some("rough tree skin"), Some(true), Some(2))
    );
    let id = bark["id"].as_i64().unwrap();
    let trait_uri = format!("/v1/traits/{id}");
    let put = |body: Value| m.call(Method::PUT, &trait_uri, body);

    // One field at a time: what is not named stays.
    let (s, _) = put(json!({ "color": "--ls-type-model", "icon": "leaf" })).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = put(json!({ "teach": false })).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = put(json!({ "icon": "" })).await;
    assert_eq!(s, StatusCode::OK);
    let bark = find(&m.traits().await["traits"], "name", "bark").clone();
    assert_eq!(
        (
            bark["color"].as_str(),
            bark["icon"].as_str(),
            bark["teach"].as_bool()
        ),
        (Some("--ls-type-model"), None, Some(false)),
        "{bark}"
    );
    let (s, e) = put(json!({ "color": "red; background: url(x)" })).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
    );
    assert_eq!(
        find(&m.traits().await["traits"], "name", "bark")["color"],
        "--ls-type-model",
        "a refused colour changes nothing"
    );
    let (s, w) = put(json!({})).await;
    assert_eq!((s, w["changed"].as_u64()), (StatusCode::OK, Some(0)));

    let (s, e) = m
        .post("/v1/traits", json!({ "value": "moss", "scope": "plants" }))
        .await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
    );
    let (s, e) = m.post("/v1/traits", json!({ "value": "  " })).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
    );

    m.ok(Method::POST, &format!("/v1/traits/{id}/demote"), json!({}))
        .await;
    let v = m.traits().await;
    assert_eq!(v["traits"], json!([]));
    assert_eq!(
        find(&v["tags"], "name", "bark")["count"],
        2,
        "the assets keep the tag"
    );
    let (s, e) = m.post(&format!("/v1/traits/{id}/demote"), json!({})).await;
    assert_eq!(
        (s, code(&e)),
        (StatusCode::NOT_FOUND, Some("not_found")),
        "a plain tag is not a trait"
    );
    let (s, e) = m
        .call(Method::PUT, "/v1/traits/999", json!({ "teach": true }))
        .await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
}

/// A mapping library is created, given categories whose paths are composed from their parents,
/// and rules; applying it assigns assets; renaming a category moves the paths under it; deleting
/// one takes its subtree and rules.
#[tokio::test]
async fn a_mapping_library_is_authored_and_applied() {
    let m = Map::new().await;
    assert_eq!(m.get("/v1/taxonomies").await.1, json!({ "taxonomies": [] }));
    let (s, w) = m
        .post(
            "/v1/taxonomies",
            json!({ "name": " House style ", "activate": true }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let tax = m.only_taxonomy().await;
    let t = m.taxonomy(tax).await;
    assert_eq!(
        (
            t["taxonomy"]["name"].as_str(),
            t["taxonomy"]["is_active"].as_bool()
        ),
        (Some("House style"), Some(true))
    );
    let categories = format!("/v1/taxonomies/{tax}/categories");

    m.ok(Method::POST, &categories, json!({ "label": "Nature" }))
        .await;
    let nature = find(&m.taxonomy(tax).await["categories"], "path", "Nature")["id"]
        .as_i64()
        .unwrap();
    m.ok(
        Method::POST,
        &categories,
        json!({ "label": "Trees", "parent_id": nature }),
    )
    .await;
    m.ok(Method::POST, &categories, json!({ "label": "Sound" }))
        .await;
    let t = m.taxonomy(tax).await;
    let paths: Vec<&str> = t["categories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        ["Nature", "Nature/Trees", "Sound"],
        "composed, ordered by path"
    );
    let trees = find(&t["categories"], "path", "Nature/Trees")["id"]
        .as_i64()
        .unwrap();
    let sound = find(&t["categories"], "path", "Sound")["id"]
        .as_i64()
        .unwrap();

    for (body, status, want) in [
        (
            json!({ "label": "Trees", "parent_id": nature }),
            StatusCode::CONFLICT,
            "conflict",
        ),
        (
            json!({ "label": "a/b" }),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid",
        ),
        (
            json!({ "label": " " }),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid",
        ),
        (
            json!({ "label": "X", "parent_id": 999 }),
            StatusCode::NOT_FOUND,
            "not_found",
        ),
    ] {
        let (s, e) = m.post(&categories, body.clone()).await;
        assert_eq!((s, code(&e)), (status, Some(want)), "{body}");
    }

    let rules = format!("/v1/taxonomies/{tax}/rules");
    m.ok(
        Method::POST,
        &rules,
        json!({ "category_id": sound, "match_type": "media_type", "pattern": "audio", "priority": 200 }),
    )
    .await;
    m.ok(
        Method::POST,
        &rules,
        json!({ "category_id": trees, "match_type": "alias", "pattern": "bark" }),
    )
    .await;
    let t = m.taxonomy(tax).await;
    let listed: Vec<(&str, i64)> = t["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["category_path"].as_str().unwrap(),
                r["priority"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [("Nature/Trees", 100), ("Sound", 200)],
        "in the order they run"
    );
    for (body, status, want) in [
        (
            json!({ "category_id": trees, "match_type": "vibes", "pattern": "x" }),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid",
        ),
        (
            json!({ "category_id": trees, "match_type": "alias", "pattern": " " }),
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid",
        ),
        (
            json!({ "category_id": 999, "match_type": "alias", "pattern": "x" }),
            StatusCode::NOT_FOUND,
            "not_found",
        ),
    ] {
        let (s, e) = m.post(&rules, body.clone()).await;
        assert_eq!((s, code(&e)), (status, Some(want)), "{body}");
    }

    // Applied: the tagged asset and the sound land in their categories.
    m.ok(
        Method::POST,
        "/v1/tags/assign",
        json!({ "asset_ids": [m.id("oak.png")], "value": "bark" }),
    )
    .await;
    let (s, applied) = m
        .post("/v1/mapping/apply", json!({ "taxonomy_id": tax }))
        .await;
    assert_eq!(s, StatusCode::OK, "{applied}");
    assert_eq!(
        applied["changed"], 2,
        "oak by its tag, the drum by its type"
    );
    // The typed answer says what the run did: the toast's numbers.
    assert_eq!(
        (
            &applied["assigned"],
            &applied["unassigned"],
            &applied["pinned_kept"],
            &applied["rules_applied"],
            &applied["rules_skipped"],
        ),
        (&json!(2), &json!(1), &json!(0), &json!(2), &json!(0)),
        "pine matched nothing: {applied}"
    );
    assert!(applied["gen"].as_u64().unwrap() > 0, "{applied}");
    // A rule of a type this build does not evaluate is skipped, and said to be.
    let (s, w) = m
        .post(
            &rules,
            json!({ "category_id": trees, "match_type": "regex", "pattern": "^pine" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{w}");
    let (_, again) = m
        .post("/v1/mapping/apply", json!({ "taxonomy_id": tax }))
        .await;
    assert_eq!(
        (&again["assigned"], &again["rules_skipped"]),
        (&json!(2), &json!(1)),
        "{again}"
    );

    m.ok(
        Method::PUT,
        &format!("/v1/categories/{nature}"),
        json!({ "label": "Outdoors" }),
    )
    .await;
    let t = m.taxonomy(tax).await;
    let paths: Vec<&str> = t["categories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        ["Outdoors", "Outdoors/Trees", "Sound"],
        "the path under it followed"
    );
    assert_eq!(t["rules"][0]["category_path"], "Outdoors/Trees");
    let (s, e) = m
        .call(Method::PUT, "/v1/categories/999", json!({ "label": "X" }))
        .await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));

    // Deleting a rule, then a category with its subtree and the rules that pointed into it.
    let sound_rule = find(&t["rules"], "category_path", "Sound")["id"]
        .as_i64()
        .unwrap();
    m.ok(
        Method::DELETE,
        &format!("/v1/rules/{sound_rule}"),
        json!({}),
    )
    .await;
    let (s, e) = m
        .call(
            Method::DELETE,
            &format!("/v1/rules/{sound_rule}"),
            json!({}),
        )
        .await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
    m.ok(
        Method::DELETE,
        &format!("/v1/categories/{nature}"),
        json!({}),
    )
    .await;
    let t = m.taxonomy(tax).await;
    assert_eq!(t["categories"].as_array().unwrap().len(), 1, "{t}");
    assert_eq!(t["categories"][0]["path"], "Sound");
    assert_eq!(
        t["rules"],
        json!([]),
        "the rule into the deleted subtree went with it"
    );

    // A second library takes over as active; deleting one leaves the other.
    let (s, e) = m
        .post("/v1/taxonomies", json!({ "name": "house STYLE" }))
        .await;
    assert_eq!((s, code(&e)), (StatusCode::CONFLICT, Some("conflict")));
    m.ok(Method::POST, "/v1/taxonomies", json!({ "name": "Other" }))
        .await;
    let (_, list) = m.get("/v1/taxonomies").await;
    assert_eq!(
        list["taxonomies"][0]["name"], "House style",
        "the active one first"
    );
    let other = find(&list["taxonomies"], "name", "Other")["id"]
        .as_i64()
        .unwrap();
    m.ok(
        Method::POST,
        &format!("/v1/taxonomies/{other}/activate"),
        json!({}),
    )
    .await;
    let (_, list) = m.get("/v1/taxonomies").await;
    let active: Vec<&str> = list["taxonomies"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["is_active"] == true)
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(active, ["Other"]);
    m.ok(Method::DELETE, &format!("/v1/taxonomies/{tax}"), json!({}))
        .await;
    let (s, e) = m.get(&format!("/v1/taxonomies/{tax}")).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
    let (s, e) = m.post("/v1/taxonomies/999/activate", json!({})).await;
    assert_eq!((s, code(&e)), (StatusCode::NOT_FOUND, Some("not_found")));
    assert_eq!(
        m.get("/v1/taxonomies").await.1["taxonomies"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

//! `semantic_search` as a host meets it (ADR-0037): the built `lodestash-mcp`, over stdio and over
//! `--http`, forwarding to today's `/v1` router on a temp catalog. Each result carries its match —
//! its share of the best result's fused score — and both transports answer the same. The query
//! encoder is a stand-in and the vectors are written straight into the catalog: no model is loaded.

mod common;

use common::http_mcp::HttpMcp;
use common::{text_json, App, Mcp};
use serde_json::{json, Value};

#[test]
fn each_semantic_result_carries_its_match_over_both_transports() {
    let app = App::start_with(|cat, _, _| {
        let ids = cat.recent_asset_ids(10).unwrap();
        for row in cat.asset_summaries(&ids).unwrap() {
            let v = if row.name == "lichen_albedo.png" {
                [1.0, 0.0]
            } else {
                [0.6, 0.8]
            };
            cat.upsert_embedding(row.id, "m", "visual", None, Some(row.source_id), &v)
                .unwrap();
        }
    });
    app.state
        .0
        .set_query_embedder(Some(Box::new(|_| vec![("m".to_string(), vec![1.0, 0.0])])));
    app.publish();

    let mut stdio = Mcp::spawn(&app.handshake, &app.no_app());
    stdio.initialize();
    let http = HttpMcp::spawn(&app.handshake, &app.no_app(), Some(common::http_mcp::TOKEN))
        .unwrap_or_else(|_| panic!("the HTTP server did not print its endpoint"));
    http.request(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "semantic", "version": "0"}}),
    );

    let params = json!({"name": "semantic_search", "arguments": {"query": "green growth"}});
    let answers: Vec<Value> = [
        stdio.request("tools/call", params.clone()),
        http.request(7, "tools/call", params),
    ]
    .iter()
    .map(|reply| {
        assert!(reply["error"].is_null(), "{reply}");
        assert_ne!(reply["result"]["isError"], true, "{reply}");
        text_json(&reply["result"])
    })
    .collect();
    assert_eq!(answers[0], answers[1], "both transports answer the same");

    let results = answers[0]["results"].as_array().unwrap();
    let got: Vec<(&str, f64)> = results
        .iter()
        .map(|r| (r["name"].as_str().unwrap(), r["match"].as_f64().unwrap()))
        .collect();
    assert_eq!(got[0], ("lichen_albedo.png", 1.0), "{results:?}");
    assert_eq!(got[1].0, "mossy_wall.png");
    assert!((got[1].1 - 61.0 / 62.0).abs() < 1e-6, "{results:?}");
    assert!(stdio.close().success());
}

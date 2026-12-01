//! Agent byte consent through the real `lodestash-mcp` binary — stdio and `--http` — against the
//! real `/v1` router on a temp catalog (ADR-0032; ENGINE-API §8.2). The consent is enforced by
//! the app, so the MCP server needs no policy of its own: every byte path — a preview, evidence
//! images, a resource read — is refused without the modality's consent, naming what is missing,
//! and no tool can read or change the consent. Nothing here touches the user's catalog, config or
//! `engine.json`.

mod common;

use common::http_mcp::{HttpMcp, TOKEN};
use common::{App, Mcp};
use lodestash_core::catalog::CrawlRecord;
use lodestash_protocol::dto::AgentDestination;
use serde_json::{json, Value};

const SOUND: &[u8] = b"RIFF not really a sound";
const MODEL: &str = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";

/// The app with a picture (`app.asset`), a sound and a model; `(app, sound id, model id)`.
fn consent_app() -> (App, i64, i64) {
    let mut found = (0, 0);
    let app = App::start_with(|c, dir, src| {
        std::fs::write(dir.join("zap.wav"), SOUND).unwrap();
        std::fs::write(dir.join("tri.obj"), MODEL).unwrap();
        let rec = |name: &str, media: &str, size: usize| CrawlRecord {
            workspace_rel: None,
            content_hash: None,
            rel_path: name.into(),
            name: name.into(),
            media_type: media.into(),
            size_bytes: size as i64,
            mtime: 1,
        };
        c.record_crawl(
            src,
            None,
            &[
                rec("zap.wav", "audio", SOUND.len()),
                rec("tri.obj", "model_3d", MODEL.len()),
            ],
        )
        .unwrap();
        let recent = c.recent_asset_ids(20).unwrap();
        let rows = c.asset_summaries(&recent).unwrap();
        let id = |name: &str| rows.iter().find(|r| r.name == name).unwrap().id;
        found = (id("zap.wav"), id("tri.obj"));
    });
    app.publish();
    (app, found.0, found.1)
}

/// Set the person's consent as Settings would store it.
fn consent(app: &App, master: bool, list: Vec<AgentDestination>) {
    app.state
        .0
        .config_store()
        .update(|c| {
            c.mcp_bytes_enabled = master;
            c.agent_destinations = Some(list);
        })
        .unwrap();
}

fn destination(remote: bool, visual: bool, audio: bool) -> AgentDestination {
    AgentDestination {
        id: "host".into(),
        name: "Codex".into(),
        remote,
        visual_bytes: visual,
        audio_bytes: audio,
        carried_over: false,
        own_token: false,
    }
}

/// A tool result refused for consent: `isError`, `bytes_not_released`, naming `missing`.
fn assert_refused(result: &Value, missing: &str) {
    assert_eq!(result["isError"], true, "{result}");
    let error = &result["structuredContent"]["error"];
    assert_eq!(error["code"], "bytes_not_released", "{result}");
    assert_eq!(error["detail"]["missing_consent"], missing, "{result}");
    assert!(
        !result["content"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["type"] == "image"),
        "a refusal carries no image"
    );
}

fn has_image(result: &Value) -> bool {
    result["content"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["type"] == "image")
}

/// A resource read refused for consent: a JSON-RPC error whose data is the app's refusal.
fn assert_read_refused(reply: &Value, missing: &str) {
    let error = &reply["error"];
    assert!(error.is_object(), "{reply}");
    assert_eq!(
        error["data"]["error"]["detail"]["missing_consent"], missing,
        "{reply}"
    );
}

/// Over stdio: no consent, nothing; visual consent, pictures and evidence images but no sound; a
/// destination labelled remote, never sound. No tool reads or changes the consent.
#[test]
fn over_stdio_every_byte_path_follows_the_consent() {
    let (app, sound, model) = consent_app();
    let mut mcp = Mcp::spawn(&app.handshake, &app.no_app());
    mcp.initialize();
    let file = |id: i64| json!({"uri": format!("asset://{id}/file")});

    // A new install's consent: nothing at all.
    consent(&app, false, Vec::new());
    assert_refused(
        &mcp.call("get_asset_preview", json!({"id": app.asset})),
        "mcp_bytes_enabled",
    );
    let evidence = mcp.call("get_asset_evidence", json!({"id": model, "views": 2}));
    assert_eq!(
        evidence["structuredContent"]["status"], "denied",
        "{evidence}"
    );
    assert!(!has_image(&evidence));
    assert_read_refused(
        &mcp.request("resources/read", file(app.asset)),
        "mcp_bytes_enabled",
    );

    // Visual consent: pictures, evidence images — and no sound, by any path.
    consent(&app, true, vec![destination(false, true, false)]);
    assert!(has_image(
        &mcp.call("get_asset_preview", json!({"id": app.asset}))
    ));
    let evidence = mcp.call(
        "get_asset_evidence",
        json!({"id": model, "kind": "model_views", "views": 2, "max_dimension": 24}),
    );
    assert_eq!(evidence["isError"], false, "{evidence}");
    assert!(has_image(&evidence), "{evidence}");
    assert!(mcp.request("resources/read", file(app.asset))["result"].is_object());
    assert_refused(
        &mcp.call("get_asset_preview", json!({"id": sound})),
        "audio_bytes",
    );
    assert_read_refused(&mcp.request("resources/read", file(sound)), "audio_bytes");
    let evidence = mcp.call("get_asset_evidence", json!({"id": sound}));
    assert_eq!(evidence["structuredContent"]["status"], "denied");

    // Audio consent on a destination the person labelled remote: still no sound.
    consent(&app, true, vec![destination(true, true, true)]);
    assert_refused(
        &mcp.call("get_asset_preview", json!({"id": sound})),
        "remote_audio",
    );
    assert_read_refused(&mcp.request("resources/read", file(sound)), "remote_audio");
    // A local destination with audio consent: the sound's bytes, byte for byte.
    consent(&app, true, vec![destination(false, true, true)]);
    let read = mcp.request("resources/read", file(sound));
    use base64::Engine as _;
    assert_eq!(
        read["result"]["contents"][0]["blob"],
        base64::engine::general_purpose::STANDARD.encode(SOUND),
        "{read}"
    );

    // No tool reads or changes the consent: the settings operations are not tools.
    let listed = mcp.request("tools/list", json!({}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for op in ["get_settings", "update_settings"] {
        assert!(!names.contains(&op), "{op} is a tool");
    }
    let tried = mcp.request(
        "tools/call",
        json!({"name": "update_settings", "arguments": {"mcp_bytes_enabled": false}}),
    );
    assert!(
        tried["error"].is_object() || tried["result"]["isError"] == true,
        "{tried}"
    );
    assert!(
        app.state.0.config_store().get().mcp_bytes_enabled,
        "unchanged"
    );
    assert!(mcp.close().success());
}

/// Over `--http` the same: refused without consent, naming it; pictures with visual consent;
/// never sound to a destination labelled remote.
#[test]
fn over_http_every_byte_path_follows_the_consent() {
    let (app, sound, model) = consent_app();
    let http = HttpMcp::spawn(&app.handshake, &app.no_app(), Some(TOKEN))
        .unwrap_or_else(|_| panic!("the server did not print its endpoint"));
    let init = http.request(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "consent e2e", "version": "0"}}),
    );
    assert!(init["result"].is_object(), "{init}");
    let call = |id: i64, name: &str, args: Value| {
        http.request(id, "tools/call", json!({"name": name, "arguments": args}))["result"].clone()
    };
    let read = |id: i64, asset: i64| {
        http.request(
            id,
            "resources/read",
            json!({"uri": format!("asset://{asset}/file")}),
        )
    };

    consent(&app, false, Vec::new());
    assert_refused(
        &call(2, "get_asset_preview", json!({"id": app.asset})),
        "mcp_bytes_enabled",
    );
    assert_read_refused(&read(3, app.asset), "mcp_bytes_enabled");

    consent(&app, true, vec![destination(false, true, false)]);
    assert!(has_image(&call(
        4,
        "get_asset_preview",
        json!({"id": app.asset})
    )));
    let evidence = call(
        5,
        "get_asset_evidence",
        json!({"id": model, "kind": "model_views", "views": 2, "max_dimension": 24}),
    );
    assert!(has_image(&evidence), "{evidence}");
    assert_refused(
        &call(6, "get_asset_preview", json!({"id": sound})),
        "audio_bytes",
    );
    assert_read_refused(&read(7, sound), "audio_bytes");

    consent(&app, true, vec![destination(true, true, true)]);
    assert_refused(
        &call(8, "get_asset_preview", json!({"id": sound})),
        "remote_audio",
    );
    assert_read_refused(&read(9, sound), "remote_audio");
    assert!(http.close_and_time_exit().is_some());
}

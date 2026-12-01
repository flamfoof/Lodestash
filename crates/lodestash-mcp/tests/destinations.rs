//! A token per agent destination through the real `lodestash-mcp` binary — `--http` and stdio —
//! against the real `/v1` router on a temp catalog (ADR-0044). Over HTTP the server admits a host
//! holding its destination's own token as it admits one with the server's, and forwards it; over
//! stdio a host sets it in `LODESTASH_DESTINATION_TOKEN`. Either way the app tells that
//! destination apart and answers its consent alone; a host with the server's token alone still
//! gets what every destination allows. Nothing here touches the user's catalog, config,
//! `engine.json` or credential store.

mod common;

use common::http_mcp::{HttpMcp, TOKEN};
use common::{App, Mcp};
use lodestash_core::catalog::CrawlRecord;
use lodestash_protocol::dto::{AgentDestination, DestinationArgs};
use lodestash_protocol::{Caller, Operations};
use serde_json::{json, Value};

const SOUND: &[u8] = b"RIFF not really a sound";

/// The app with a sound besides its picture, and two hosts: Codex on this machine (pictures and
/// sound) and one the person marks remote (pictures). `(app, sound id)`.
fn two_hosts() -> (App, i64) {
    let mut sound = 0;
    let app = App::start_with(|c, dir, src| {
        std::fs::write(dir.join("zap.wav"), SOUND).unwrap();
        c.record_crawl(
            src,
            None,
            &[CrawlRecord {
                workspace_rel: None,
                content_hash: None,
                rel_path: "zap.wav".into(),
                name: "zap.wav".into(),
                media_type: "audio".into(),
                size_bytes: SOUND.len() as i64,
                mtime: 1,
            }],
        )
        .unwrap();
        let recent = c.recent_asset_ids(20).unwrap();
        let rows = c.asset_summaries(&recent).unwrap();
        sound = rows.iter().find(|r| r.name == "zap.wav").unwrap().id;
    });
    app.publish();
    let host = |id: &str, name: &str, remote: bool, audio: bool| AgentDestination {
        id: id.into(),
        name: name.into(),
        remote,
        visual_bytes: true,
        audio_bytes: audio,
        carried_over: false,
        own_token: false,
    };
    app.state
        .0
        .config_store()
        .update(|c| {
            c.mcp_bytes_enabled = true;
            c.agent_destinations = Some(vec![
                host("d1", "Codex", false, true),
                host("d2", "Cloud host", true, false),
            ]);
        })
        .unwrap();
    (app, sound)
}

/// The person makes destination `id` its own token and copies it.
fn own_token(app: &App, id: &str) -> String {
    let args = || DestinationArgs {
        destination_id: id.into(),
    };
    app.state
        .0
        .regenerate_destination_token(&Caller::Ui, args())
        .unwrap();
    app.state
        .0
        .reveal_destination_token(&Caller::Ui, args())
        .unwrap()
        .token
}

fn read_sound(sound: i64) -> Value {
    json!({"uri": format!("asset://{sound}/file")})
}

fn blob_is_the_sound(reply: &Value) -> bool {
    use base64::Engine as _;
    reply["result"]["contents"][0]["blob"]
        == base64::engine::general_purpose::STANDARD.encode(SOUND)
}

fn init() -> Value {
    json!({"protocolVersion": "2025-11-25", "capabilities": {},
           "clientInfo": {"name": "destinations e2e", "version": "0"}})
}

/// Over `--http`: the server's token gets no sound (a destination is marked remote); Codex's own
/// token gets the sound byte for byte and `get_server_info` names its destination; a token the
/// server was not given is `401` before anything reaches the app.
#[test]
fn over_http_a_destinations_own_token_gets_its_consent() {
    let (app, sound) = two_hosts();
    let codex = own_token(&app, "d1");
    let cloud = own_token(&app, "d2");
    let http = HttpMcp::spawn_admitting(
        &app.handshake,
        &app.no_app(),
        Some(TOKEN),
        Some(&format!("{codex},{cloud}")),
    )
    .unwrap_or_else(|_| panic!("the server did not print its endpoint"));

    assert!(http.request(1, "initialize", init())["result"].is_object());
    let shared = http.request(2, "resources/read", read_sound(sound));
    assert_eq!(
        shared["error"]["data"]["error"]["detail"]["missing_consent"], "remote_audio",
        "{shared}"
    );

    let (status, reply) = http.request_as(&codex, 3, "initialize", init());
    assert_eq!(status, 200, "{reply:?}");
    let (status, reply) = http.request_as(&codex, 4, "resources/read", read_sound(sound));
    assert_eq!(status, 200);
    let reply = reply.unwrap();
    assert!(blob_is_the_sound(&reply), "{reply}");
    let (_, info) = http.request_as(
        &codex,
        5,
        "tools/call",
        json!({"name": "get_server_info", "arguments": {}}),
    );
    let info = info.unwrap();
    assert_eq!(
        info["result"]["structuredContent"]["agent_destination"], "d1",
        "{info}"
    );
    let (_, info) = http.request_as(
        &cloud,
        6,
        "tools/call",
        json!({"name": "get_server_info", "arguments": {}}),
    );
    assert_eq!(
        info.unwrap()["result"]["structuredContent"]["agent_destination"],
        "d2"
    );
    let (_, refused) = http.request_as(&cloud, 7, "resources/read", read_sound(sound));
    assert_eq!(
        refused.unwrap()["error"]["data"]["error"]["detail"]["missing_consent"],
        "remote_audio",
        "the remote host's own consent: never sound"
    );

    let stranger = format!("lode-dst-{}", "0".repeat(64));
    let (status, _) = http.request_as(&stranger, 8, "initialize", init());
    assert_eq!(status, 401);

    // Taken away in the app while the server still admits it: the app refuses it, never reads
    // it as the shared token.
    app.state
        .0
        .revoke_destination_token(
            &Caller::Ui,
            DestinationArgs {
                destination_id: "d1".into(),
            },
        )
        .unwrap();
    let (_, gone) = http.request_as(&codex, 9, "resources/read", read_sound(sound));
    let gone = gone.unwrap();
    assert!(!blob_is_the_sound(&gone), "{gone}");
    assert!(
        gone.to_string().contains("unauthorized"),
        "refused as an unknown destination: {gone}"
    );
    assert!(http.close_and_time_exit().is_some());
}

/// Over stdio: a host configured with `LODESTASH_DESTINATION_TOKEN` is its destination on every
/// request; a host without it is the shared agent.
#[test]
fn over_stdio_the_hosts_destination_token_goes_with_every_request() {
    let (app, sound) = two_hosts();
    let codex = own_token(&app, "d1");

    let mut mcp = Mcp::spawn_with(
        &app.handshake,
        &app.no_app(),
        &[("LODESTASH_DESTINATION_TOKEN", &codex)],
    );
    mcp.initialize();
    let reply = mcp.request("resources/read", read_sound(sound));
    assert!(blob_is_the_sound(&reply), "{reply}");
    let info = mcp.call("get_server_info", json!({}));
    assert_eq!(info["structuredContent"]["agent_destination"], "d1");
    assert!(mcp.close().success());

    let mut shared = Mcp::spawn(&app.handshake, &app.no_app());
    shared.initialize();
    let reply = shared.request("resources/read", read_sound(sound));
    assert!(!blob_is_the_sound(&reply), "{reply}");
    let info = shared.call("get_server_info", json!({}));
    assert!(
        info["structuredContent"].get("agent_destination").is_none(),
        "{info}"
    );
    assert!(shared.close().success());
}

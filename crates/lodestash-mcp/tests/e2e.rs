//! End to end: the built MCP binary over stdio, forwarding to today's `/v1` server on a temp
//! catalog through a temp handshake file. The app's REST answer is the tool's answer (v2 spec §7).

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine as _;
use common::{
    gone_process, handshake_json_for, refused_port, text_json, write_handshake, App, Behaviour,
    Mcp, RawListener, FILE, PNG, STEP,
};
use serde_json::{json, Value};

fn connected() -> (App, Mcp) {
    let app = App::start();
    app.publish();
    let mut mcp = Mcp::spawn(&app.handshake, &app.no_app());
    mcp.initialize();
    (app, mcp)
}

/// The home directory, if `path` is inside it.
fn home_of(path: &Path) -> Option<String> {
    dirs::home_dir()
        .filter(|home| path.starts_with(home))
        .map(|home| home.display().to_string())
}

/// `path` as this server shows it to a model: `~` for the home directory.
fn without_home(path: &Path) -> String {
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

/// A JSON answer is the structured content, and the same JSON as text for hosts that read only
/// text.
fn body(result: &Value) -> &Value {
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(text_json(result), result["structuredContent"], "{result}");
    &result["structuredContent"]
}

#[test]
fn search_assets_returns_the_seeded_asset() {
    let (app, mut mcp) = connected();
    let result = mcp.call("search_assets", json!({"query": "mossy"}));
    // REST's container, not a bare array: `{results: [...]}`.
    let results = body(&result)["results"].as_array().expect("results");
    assert!(
        results
            .iter()
            .any(|a| a["id"] == app.asset && a["name"] == "mossy_wall.png"),
        "{result}"
    );
    assert!(mcp.close().success());
}

/// The same operation over REST, with the app's token: `(status, body)`.
fn rest(app: &App, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let req = ureq::request(method, &format!("http://127.0.0.1:{}{path}", app.port))
        .set("Authorization", &format!("Bearer {}", app.token));
    let res = match body {
        Some(b) => req.send_json(b.clone()),
        None => req.call(),
    };
    let res = match res {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(e) => panic!("{path}: {e}"),
    };
    let status = res.status();
    (status, res.into_json().unwrap_or(Value::Null))
}

/// KANBAN R21, ADR-0047: an agent's `add_tag` waits for the person, over MCP as over REST — the
/// same refusal while no producer is set, the same parked job, the same job read back on both
/// planes — and a separate `get_asset` sees the tag only once it is approved, as the configured
/// producer's. The write and the read are separate calls: what `get_asset` shows is what the
/// catalog holds, not an echo of the write's own answer.
#[test]
fn add_tag_parks_for_approval_and_a_separate_get_asset_sees_it_once_approved() {
    let (app, mut mcp) = connected();
    let engine = &app.state.0;
    // An upgraded config's policy (ADR-0033), and no producer yet.
    engine
        .config_store()
        .update(|c| {
            c.mcp_vocabulary_policy = "open".into();
            c.agent_producer_id = None;
        })
        .unwrap();
    let uri = format!("/v1/assets/{}/tags", app.asset);
    let ask = json!({"asset_id": app.asset, "value": "rusty"});
    let has_rusty = |mcp: &mut Mcp| {
        let asset = mcp.call("get_asset", json!({"id": app.asset}));
        body(&asset)["tags"]
            .as_array()
            .expect("tags")
            .iter()
            .any(|t| t["namespace"] == "free" && t["value"] == "rusty")
    };

    // No producer: refused alike on both planes, nothing parked.
    let refused = mcp.call("add_tag", ask.clone());
    assert_eq!(refused["isError"], true, "{refused}");
    let (s, over_rest) = rest(&app, "POST", &uri, Some(&json!({"value": "rusty"})));
    assert_eq!(
        (s, &over_rest),
        (409, &refused["structuredContent"]),
        "one refusal, two planes"
    );
    assert_eq!(over_rest["error"]["code"], "producer_not_configured");
    engine
        .config_store()
        .update(|c| c.agent_producer_id = Some("codex@test".into()))
        .unwrap();

    // Parked alike: a job awaiting approval, nothing written.
    let parked = body(&mcp.call("add_tag", ask.clone())).clone();
    let (s, via_rest) = rest(&app, "POST", &uri, Some(&json!({"value": "rusty"})));
    assert_eq!(s, 202, "{via_rest}");
    for job in [&parked, &via_rest] {
        assert_eq!(
            (&job["kind"], &job["state"]),
            (&json!("add_tag"), &json!("awaiting_approval")),
            "{job}"
        );
    }
    assert_eq!(parked["label"], via_rest["label"]);
    assert!(!has_rusty(&mut mcp), "written before the person approved");
    engine.deny_job(via_rest["job_id"].as_str().unwrap());

    // The same job, read on both planes.
    let id = parked["job_id"].as_str().unwrap();
    let job = body(&mcp.call("get_job_status", json!({"job_id": id}))).clone();
    let (s, job_rest) = rest(&app, "GET", &format!("/v1/jobs/{id}"), None);
    assert_eq!((s, &job_rest), (200, &job), "one job, two planes");

    // Approved: a separate read sees it, as the producer's.
    app.state.approve_job(id);
    let until = Instant::now() + STEP;
    loop {
        let job = body(&mcp.call("get_job_status", json!({"job_id": id}))).clone();
        if job["state"] == "done" {
            break;
        }
        assert!(
            matches!(job["state"].as_str(), Some("queued" | "running")),
            "{job}"
        );
        assert!(Instant::now() < until, "never ended: {job}");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(has_rusty(&mut mcp));
    let (_, detail) = rest(&app, "GET", &format!("/v1/assets/{}", app.asset), None);
    let sources: Vec<&Value> = detail["tag_provenance"]
        .as_array()
        .expect("provenance")
        .iter()
        .filter(|t| t["value"] == "rusty")
        .map(|t| &t["source"])
        .collect();
    assert_eq!(sources, vec!["ai:codex@test"], "{detail}");
}

/// A refusal from the app is a tool result with `isError` and the app's error envelope — a domain
/// failure the model can read, not a protocol error.
#[test]
fn a_refusal_from_the_app_is_an_error_result_with_its_envelope() {
    let (_app, mut mcp) = connected();
    let result = mcp.call("get_asset", json!({"id": 987654}));
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(result["structuredContent"]["error"]["code"], "not_found");
    assert!(result["structuredContent"]["error"]["message"].is_string());
    assert_eq!(text_json(&result), result["structuredContent"]);
}

/// Input the operation cannot take is refused before anything is sent — the handshake here points
/// at a port nothing listens on, and the answer is still `invalid`, not `app_unavailable`.
#[test]
fn input_the_operation_refuses_is_invalid_without_asking_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let handshake = dir.path().join("engine.json");
    write_handshake(&handshake, refused_port(), "t");
    let mut mcp = Mcp::spawn(&handshake, &dir.path().join("no-such-app.exe"));
    mcp.initialize();
    for (tool, args) in [
        ("get_asset", json!({})),
        ("get_asset", json!({"id": "seven"})),
        (
            "write_tags",
            json!({"request_id": "r", "assets": [], "extra": 1}),
        ),
    ] {
        let result = mcp.call(tool, args.clone());
        assert_eq!(result["isError"], true, "{tool} {args}: {result}");
        assert_eq!(
            result["structuredContent"]["error"]["code"], "invalid",
            "{tool} {args}: {result}"
        );
    }
}

/// No app answering and none to launch: `app_unavailable` as a tool result, within a second — not
/// a hang, and not a protocol error.
#[test]
fn a_stopped_app_with_nothing_to_launch_is_app_unavailable_within_a_second() {
    let dir = tempfile::tempdir().unwrap();
    let handshake = dir.path().join("engine.json");
    let app = dir.path().join("no-such-app.exe");
    let mut mcp = Mcp::spawn(&handshake, &app);
    mcp.initialize();

    // The app is gone but left its handshake behind; then, no handshake at all.
    write_handshake(&handshake, refused_port(), "t");
    for case in ["stale handshake", "no handshake"] {
        let start = Instant::now();
        let result = mcp.call("search_assets", json!({"query": "rock"}));
        let took = start.elapsed();
        assert_eq!(result["isError"], true, "{case}: {result}");
        let error = &result["structuredContent"]["error"];
        assert_eq!(error["code"], "app_unavailable", "{case}: {result}");
        assert!(
            error["message"].as_str().unwrap().contains("LODESTASH_APP"),
            "{case}: the message should say which binary it tried: {result}"
        );
        // The model reads this: the file is named without the home directory (and the OS user
        // name in it).
        assert_eq!(
            error["detail"]["handshake"],
            without_home(&handshake),
            "{case}"
        );
        if let Some(home) = home_of(&handshake) {
            for text in [&error["message"], &error["detail"]["handshake"]] {
                assert!(
                    !text.as_str().unwrap().contains(&home),
                    "{case}: the home directory is named: {text}"
                );
            }
        }
        assert!(took < Duration::from_secs(1), "{case}: took {took:?}");
        std::fs::remove_file(&handshake).ok();
    }
}

/// `get_asset_preview`'s REST answer is PNG bytes; the tool's answer is an MCP image block.
#[test]
fn a_preview_is_an_image_block() {
    let (app, mut mcp) = connected();
    let result = mcp.call("get_asset_preview", json!({"id": app.asset}));
    assert_eq!(result["isError"], false, "{result}");
    let image = &result["content"][0];
    assert_eq!(image["type"], "image", "{result}");
    assert_eq!(image["mimeType"], "image/png");
    assert_eq!(
        image["data"],
        base64::engine::general_purpose::STANDARD.encode(PNG)
    );
}

/// `get_server_info` is the app's answer plus what a host needs to debug its setup: this server's
/// version and the handshake file and port it used.
#[test]
fn server_info_names_this_server_and_the_app_it_reached() {
    let (app, mut mcp) = connected();
    let result = mcp.call("get_server_info", json!({}));
    let info = body(&result);
    assert_eq!(info["api"], "v1", "{info}");
    assert!(info["schema"].is_number(), "{info}");
    assert_eq!(info["mcp"]["version"], env!("CARGO_PKG_VERSION"), "{info}");
    assert_eq!(info["mcp"]["handshake"], without_home(&app.handshake));
    assert_eq!(info["mcp"]["port"], app.port);
}

/// `asset://{id}/file` reads the asset's bytes through the app's file route.
#[test]
fn the_asset_file_resource_reads_through_the_app() {
    let (app, mut mcp) = connected();
    let reply = mcp.request(
        "resources/read",
        json!({"uri": format!("asset://{}/file", app.asset)}),
    );
    let contents = &reply["result"]["contents"][0];
    assert_eq!(
        contents["blob"],
        base64::engine::general_purpose::STANDARD.encode(FILE),
        "{reply}"
    );
    assert_eq!(contents["uri"], format!("asset://{}/file", app.asset));

    let reply = mcp.request("resources/read", json!({"uri": "file:///etc/passwd"}));
    assert!(reply["error"].is_object(), "{reply}");
}

/// A handshake left behind by an app that is gone — its process no longer exists — is not an
/// address: whoever holds its port now is sent no request and no token, and is not even
/// connected to.
#[test]
fn a_handshake_whose_process_is_gone_is_sent_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let handshake = dir.path().join("engine.json");
    let squatter = RawListener::start(Behaviour::Answer(r#"{"results":[]}"#));
    let gone = gone_process();
    std::fs::write(
        &handshake,
        handshake_json_for(squatter.port, "the-session-token", gone.pid(), "v1"),
    )
    .unwrap();
    let mut mcp = Mcp::spawn(&handshake, &dir.path().join("no-such-app.exe"));
    mcp.initialize();

    let result = mcp.call("search_assets", json!({"query": "rock"}));
    assert_eq!(result["isError"], true, "{result}");
    let error = &result["structuredContent"]["error"];
    assert_eq!(error["code"], "app_unavailable", "{result}");
    assert_eq!(error["detail"]["sent"], false, "{result}");
    assert!(
        squatter.connections().is_empty(),
        "the port's new holder was contacted: {:?}",
        squatter.requests()
    );
}

/// Never retried (ADR-0022): the app takes the request and dies with it. Exactly one request
/// went out — for a read an HTTP client would happily repeat, and for a write — and the result
/// says it was sent, because a write may have been applied.
#[test]
fn a_request_the_app_drops_is_sent_once_and_reported_as_sent() {
    let dir = tempfile::tempdir().unwrap();
    let handshake = dir.path().join("engine.json");
    let app = RawListener::start(Behaviour::Drop);
    write_handshake(&handshake, app.port, "t");
    let mut mcp = Mcp::spawn(&handshake, &dir.path().join("no-such-app.exe"));
    mcp.initialize();

    for (tool, args) in [
        ("search_assets", json!({"query": "rock"})),
        ("add_tag", json!({"asset_id": 7, "value": "rusty"})),
    ] {
        let result = mcp.call(tool, args);
        assert_eq!(result["isError"], true, "{tool}: {result}");
        let error = &result["structuredContent"]["error"];
        assert_eq!(error["code"], "app_unavailable", "{tool}: {result}");
        assert_eq!(error["detail"]["sent"], true, "{tool}: {result}");
    }
    // A retry would follow its failure at once; give one time to show.
    std::thread::sleep(Duration::from_millis(400));
    let requests = app.requests();
    assert_eq!(requests.len(), 2, "one request per call: {requests:#?}");
    assert!(requests[0].starts_with("GET /v1/search?"), "{requests:#?}");
    assert!(
        requests[1].starts_with("POST /v1/assets/7/tags "),
        "{requests:#?}"
    );
}

/// A running app that serves another API version is refused, and the request — with the token —
/// stays here. (Launching would not help: that app is the one running.)
#[test]
fn a_running_app_of_another_api_version_is_refused_and_sent_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let handshake = dir.path().join("engine.json");
    let app = RawListener::start(Behaviour::Answer("{}"));
    std::fs::write(
        &handshake,
        handshake_json_for(app.port, "t", std::process::id(), "v2"),
    )
    .unwrap();
    let mut mcp = Mcp::spawn(&handshake, &dir.path().join("no-such-app.exe"));
    mcp.initialize();

    let result = mcp.call("search_assets", json!({"query": "rock"}));
    assert_eq!(result["isError"], true, "{result}");
    let error = &result["structuredContent"]["error"];
    assert_eq!(error["code"], "app_unavailable", "{result}");
    assert_eq!(error["detail"]["sent"], false, "{result}");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("v2") && message.contains("v1"),
        "{message}"
    );
    assert!(app.requests().is_empty(), "{:?}", app.requests());
}

/// The host closed stdin while a call was waiting on the app: the server leaves now, not when
/// that call's two-minute timeout runs out. Nobody is left to read the answer.
#[test]
fn the_server_leaves_when_the_host_closes_stdin_even_mid_call() {
    let dir = tempfile::tempdir().unwrap();
    let handshake = dir.path().join("engine.json");
    let app = RawListener::start(Behaviour::Hold(Duration::from_secs(60)));
    write_handshake(&handshake, app.port, "t");
    let mut mcp = Mcp::spawn(&handshake, &dir.path().join("no-such-app.exe"));
    mcp.initialize();

    mcp.start_call("search_assets", json!({"query": "rock"}));
    assert!(app.wait_for_request(STEP), "the call never reached the app");
    let log = mcp.stderr.clone();
    let left = mcp.close_and_time_exit(Duration::from_secs(3));
    assert!(
        left.is_some(),
        "still running 3 s after stdin closed, waiting on a call nobody will read; stderr:\n{}",
        log.lock().unwrap()
    );
}

/// What a model reads names the handshake file without the home directory — and so without the
/// OS user name. The file here is under the real home directory and does not exist; nothing is
/// read from or written to it.
#[test]
fn an_error_names_the_handshake_file_without_the_home_directory() {
    let home = dirs::home_dir().expect("a home directory");
    let dir = tempfile::tempdir().unwrap();
    let folder = ".lodestash-mcp-test-no-such-folder";
    let handshake = home.join(folder).join("engine.json");
    assert!(!handshake.exists());
    let mut mcp = Mcp::spawn(&handshake, &dir.path().join("no-such-app.exe"));
    mcp.initialize();

    let result = mcp.call("search_assets", json!({"query": "rock"}));
    let error = &result["structuredContent"]["error"];
    assert_eq!(error["code"], "app_unavailable", "{result}");
    assert_eq!(
        error["detail"]["handshake"],
        Path::new("~")
            .join(folder)
            .join("engine.json")
            .display()
            .to_string()
    );
    let home = home.display().to_string();
    for text in [&error["message"], &error["detail"]["handshake"]] {
        assert!(
            !text.as_str().unwrap().contains(&home),
            "the home directory is named: {text}"
        );
    }
    assert!(!handshake.parent().unwrap().exists(), "nothing was created");
}

/// `POST /v1/import` on the app, as a plain REST client sends it: the JSON `body` and the token.
fn rest_import(app: &App, body: Value) -> Value {
    let response = ureq::post(&format!("http://127.0.0.1:{}/v1/import", app.port))
        .set("Authorization", &format!("Bearer {}", app.token))
        .set("Content-Type", "application/json")
        .send_string(&body.to_string())
        .expect("the import is accepted");
    assert_eq!(response.status(), 202);
    serde_json::from_str(&response.into_string().unwrap()).unwrap()
}

/// `with_dependencies` left out means the same thing on both planes: bring the dependency
/// closure (ENGINE-API §5.2). REST alone used to read an absent field as `false`, so the same
/// import brought a model's textures through the MCP tool and left them behind over REST.
///
/// Four imports of the wall — the field absent and `false`, through the MCP tool and as a raw
/// REST body — are approved, and the queue says what each would import.
#[test]
fn an_import_brings_its_dependencies_by_default_on_both_planes() {
    let (app, mut mcp) = connected();
    let (project, _) = app
        .state
        .register_project("C:/dev/Game", None, None)
        .expect("an editor is registered");
    let wall = json!([app.asset]);

    let job = |parked: &Value| parked["job_id"].as_str().expect("a parked job").to_string();
    // No plugin polls yet: both planes say the import would be copied in by the app (Level 1,
    // ADR-0036) — one builder, the same body. These two are denied.
    let mcp_copy = body(&mcp.call("import_to_project", json!({ "asset_ids": wall }))).clone();
    let rest_copy = rest_import(&app, json!({ "asset_ids": wall }));
    assert_eq!(
        (&mcp_copy["bridge"], &rest_copy["bridge"]),
        (&json!("copy"), &json!("copy")),
        "{mcp_copy} / {rest_copy}"
    );
    app.state.0.deny_job(&job(&mcp_copy));
    app.state.0.deny_job(&job(&rest_copy));
    // The plugin's heartbeat: from here they are queued for it, and both planes say so.
    assert!(app
        .state
        .poll_import_queue(project)
        .expect("the queue")
        .is_empty());
    let mcp_default = job(body(
        &mcp.call("import_to_project", json!({ "asset_ids": wall })),
    ));
    let rest_default = job(&rest_import(&app, json!({ "asset_ids": wall })));
    let mcp_alone = job(body(&mcp.call(
        "import_to_project",
        json!({ "asset_ids": wall, "with_dependencies": false }),
    )));
    let rest_alone = job(&rest_import(
        &app,
        json!({ "asset_ids": wall, "with_dependencies": false }),
    ));
    for id in [&mcp_default, &rest_default, &mcp_alone, &rest_alone] {
        app.state.approve_job(id);
    }

    // The approved imports are queued for the plugin on worker threads; a poll hands each out once.
    let mut queued = std::collections::HashMap::new();
    let until = Instant::now() + STEP;
    while queued.len() < 4 {
        for request in app.state.poll_import_queue(project).expect("the queue") {
            let mut ids: Vec<i64> = request.assets.iter().map(|a| a.id).collect();
            ids.sort_unstable();
            queued.insert(request.job_id, ids);
        }
        assert!(Instant::now() < until, "only {queued:?} was queued");
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut with_texture = vec![app.asset, app.dependency];
    with_texture.sort_unstable();
    assert_eq!(queued[&mcp_default], with_texture, "MCP, field absent");
    assert_eq!(queued[&rest_default], with_texture, "REST, field absent");
    assert_eq!(queued[&mcp_alone], [app.asset], "MCP, false");
    assert_eq!(queued[&rest_alone], [app.asset], "REST, false");
}

/// `POST <path>` on the app as a plain REST client: the status and the JSON answer.
fn rest_post(app: &App, path: &str, body: Value) -> (u16, Value) {
    let response = ureq::post(&format!("http://127.0.0.1:{}{path}", app.port))
        .set("Authorization", &format!("Bearer {}", app.token))
        .set("Content-Type", "application/json")
        .send_string(&body.to_string())
        .expect("the request is answered");
    let status = response.status();
    (
        status,
        serde_json::from_str(&response.into_string().unwrap()).unwrap(),
    )
}

/// The dup-guard's choice (ENGINE-API §5.4) is one operation on both planes: once the wall is in
/// the project, `existing: "ask"` answers the same conflict through the MCP tool and as a raw REST
/// body — for `import_to_project` and for `import_staged` — and starts nothing on either; left
/// out, the choice is skip on both, and nothing is left to start.
#[test]
fn the_import_choice_answers_the_same_on_both_planes() {
    let (app, mut mcp) = connected();
    let (project, _) = app
        .state
        .register_project("C:/dev/Game", None, None)
        .expect("an editor is registered");
    // The plugin is polling (Level 2, ADR-0036).
    assert!(app
        .state
        .poll_import_queue(project)
        .expect("the queue")
        .is_empty());
    let wall = json!([app.asset]);
    let first = body(&mcp.call(
        "import_to_project",
        json!({ "asset_ids": wall, "with_dependencies": false }),
    ))["job_id"]
        .as_str()
        .expect("a parked job")
        .to_string();
    app.state.approve_job(&first);
    let until = Instant::now() + STEP;
    let request = loop {
        if let Some(r) = app
            .state
            .poll_import_queue(project)
            .expect("the queue")
            .pop()
        {
            break r;
        }
        assert!(Instant::now() < until, "never queued");
        std::thread::sleep(Duration::from_millis(10));
    };
    let (status, acked) = rest_post(
        &app,
        &format!("/v1/import-queue/{}/ack", request.request_id),
        json!({ "imported": [{ "asset_id": app.asset, "dest_path": "Assets/Lodestash/wall.png" }] }),
    );
    assert_eq!(status, 200, "{acked}");

    let conflict = json!({ "job_id": null, "existing": [app.asset], "new": [] });
    let ask = json!({ "asset_ids": wall, "with_dependencies": false, "existing": "ask" });
    assert_eq!(
        body(&mcp.call("import_to_project", ask.clone())),
        &conflict,
        "MCP"
    );
    assert_eq!(
        rest_post(&app, "/v1/import", ask),
        (200, conflict.clone()),
        "REST"
    );

    assert_eq!(
        body(&mcp.call("stage_asset", json!({ "asset_id": app.asset })))["changed"],
        1
    );
    let tray_ask = json!({ "existing": "ask" });
    assert_eq!(
        body(&mcp.call("import_staged", tray_ask.clone())),
        &conflict,
        "MCP, the tray"
    );
    assert_eq!(
        rest_post(&app, "/v1/stage/import", tray_ask),
        (200, conflict),
        "REST, the tray"
    );

    let nothing = json!({ "job_id": null, "imported_existing": [app.asset] });
    assert_eq!(
        body(&mcp.call("import_staged", json!({}))),
        &nothing,
        "MCP, skip"
    );
    assert_eq!(
        rest_post(&app, "/v1/stage/import", json!({})),
        (200, nothing),
        "REST, skip"
    );
}

/// A tool's description is a promise to the model. `get_asset_preview` answers the image and
/// nothing else (v2 spec §7: the app's REST answer is the tool's answer), so its description
/// must not promise a resource link beside it — and does say where the link is.
#[test]
fn the_preview_tool_describes_what_it_returns() {
    let (app, mut mcp) = connected();
    let listed = mcp.request("tools/list", json!({}));
    let description = listed["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .find(|t| t["name"] == "get_asset_preview")
        .expect("the preview tool")["description"]
        .as_str()
        .unwrap()
        .to_string();

    let result = mcp.call("get_asset_preview", json!({"id": app.asset}));
    let blocks = result["content"].as_array().expect("content");
    assert_eq!(blocks.len(), 1, "{result}");
    assert_eq!(blocks[0]["type"], "image");
    assert!(
        !description.contains("plus a resource link"),
        "the description promises a link the answer does not carry: {description}"
    );

    // The link it points to instead is really there.
    assert!(description.contains("file_resource_uri"), "{description}");
    let detail = mcp.call("get_asset", json!({"id": app.asset}));
    assert_eq!(
        body(&detail)["file_resource_uri"],
        format!("asset://{}/file", app.asset),
        "{detail}"
    );
}

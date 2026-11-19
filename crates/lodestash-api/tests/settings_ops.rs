//! Settings' own operations (v2 P7 API plan, slice 6b) through HTTP as the person. Every folder
//! is this test's temp dir; the one request that leaves the engine goes to a listener this test
//! opens on loopback. (The download that must not leave at all is `models_offline.rs`.)

mod common;

use std::io::{Read, Write};
use std::net::TcpListener;

use axum::http::{Method, StatusCode};
use common::{send, sign_in, ui, Fixture, ORIGIN};
use serde_json::{json, Value};

struct Set {
    f: Fixture,
    cookie: String,
}

impl Set {
    async fn new() -> Set {
        let f = Fixture::empty();
        let cookie = sign_in(&f).await;
        Set { f, cookie }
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
}

fn model<'a>(status: &'a Value, id: &str) -> &'a Value {
    status["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap()
}

/// A test engine has no models folder and reads nobody's. Given one, it reports what is in it,
/// and Remove takes the model folders and nothing beside them.
#[tokio::test]
async fn models_are_reported_from_the_engines_own_folder() {
    let s = Set::new().await;
    let (st, status) = s.get("/v1/models").await;
    assert_eq!(st, StatusCode::OK, "{status}");
    assert_eq!(status["device"], "cpu");
    assert_eq!(status["models_dir"], Value::Null, "not the owner's profile");
    for id in ["siglip", "clap", "ort"] {
        assert_eq!(model(&status, id)["installed"], false, "{id}");
    }
    let (st, e) = s
        .post("/v1/models/download", json!({ "model": "siglip" }))
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, Some("unavailable")),
        "nowhere to put it"
    );
    let (st, e) = s
        .post("/v1/models/download", json!({ "model": "ort" }))
        .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{e}");
    let (st, e) = s
        .post("/v1/models/download", json!({ "model": "gpt" }))
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"))
    );
    assert!(s.f.engine.jobs().list().is_empty(), "no job was started");

    let models = s.f.dir.path().join("models");
    s.f.engine.set_models_dir(models.clone());
    let siglip = models.join("siglip");
    std::fs::create_dir_all(&siglip).unwrap();
    for file in ["vision.onnx", "text.onnx", "tokenizer.json"] {
        std::fs::write(siglip.join(file), b"x").unwrap();
    }
    std::fs::write(models.join("notes.txt"), b"mine").unwrap();
    let (_, status) = s.get("/v1/models").await;
    assert_eq!(status["models_dir"], models.to_string_lossy().as_ref());
    assert_eq!(model(&status, "siglip")["installed"], true);
    assert_eq!(model(&status, "clap")["installed"], false);

    let (st, _) = s.post("/v1/models/remove", json!({})).await;
    assert_eq!(st, StatusCode::OK);
    assert!(!siglip.exists());
    assert!(
        models.join("notes.txt").exists(),
        "only the model folders go"
    );
    assert_eq!(
        model(&s.get("/v1/models").await.1, "siglip")["installed"],
        false
    );
}

/// Storage usage is a look; reclaim removes the workspace folders nothing references and says
/// what went; clearing the preview cache empties it.
#[tokio::test]
async fn storage_is_measured_then_reclaimed() {
    let s = Set::new().await;
    let orphan = s.f.cfg.workspace_dir.join("0123456789abcdef");
    std::fs::create_dir_all(&orphan).unwrap();
    std::fs::write(orphan.join("Rock.png"), vec![0u8; 2048]).unwrap();
    std::fs::create_dir_all(&s.f.cfg.cache_dir).unwrap();
    std::fs::write(s.f.cfg.cache_dir.join("thumb-1.png"), vec![0u8; 512]).unwrap();
    std::fs::write(s.f.cfg.cache_dir.join("thumb-2.png"), vec![0u8; 512]).unwrap();

    let (st, usage) = s.get("/v1/storage").await;
    assert_eq!(st, StatusCode::OK, "{usage}");
    assert_eq!(
        (
            usage["preview_cache_bytes"].as_u64(),
            usage["preview_cache_files"].as_u64()
        ),
        (Some(1024), Some(2))
    );
    assert_eq!(
        (
            usage["reclaimable_bytes"].as_u64(),
            usage["reclaimable_files"].as_u64(),
            usage["reclaimable_folders"].as_u64()
        ),
        (Some(2048), Some(1), Some(1))
    );
    assert_eq!(usage["packs"], json!([]));
    assert!(orphan.exists(), "measuring removes nothing");

    let (st, went) = s.post("/v1/storage/reclaim", json!({})).await;
    assert_eq!(st, StatusCode::OK, "{went}");
    assert_eq!(
        (went["removed"].as_u64(), went["freed_bytes"].as_u64()),
        (Some(1), Some(2048))
    );
    assert!(!orphan.exists());
    assert_eq!(s.get("/v1/storage").await.1["reclaimable_folders"], 0);

    let (st, cleared) = s.post("/v1/storage/clear-previews", json!({})).await;
    assert_eq!((st, cleared["removed"].as_u64()), (StatusCode::OK, Some(2)));
    assert_eq!(s.get("/v1/storage").await.1["preview_cache_files"], 0);
}

/// Answer one HTTP request on `listener` with `status` and `body`; the request's text.
fn answer_once(
    listener: TcpListener,
    status: &'static str,
    body: &'static str,
) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(4)))
            .unwrap();
        let mut request = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&request);
            if let Some(head_end) = text.find("\r\n\r\n") {
                let length = text[..head_end]
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                    })
                    .unwrap_or(0);
                if request.len() >= head_end + 4 + length {
                    break;
                }
            }
        }
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
        String::from_utf8_lossy(&request).into_owned()
    })
}

/// The presets are the list the budget guard reads. Test makes one call to the saved endpoint
/// and answers the model's raw reply — or the raw reason there is none; the key goes to the
/// endpoint and never into the answer.
#[tokio::test]
async fn the_test_action_answers_the_endpoints_own_words() {
    let s = Set::new().await;
    let (st, presets) = s.get("/v1/settings/api-presets").await;
    assert_eq!(st, StatusCode::OK, "{presets}");
    let first = &presets["presets"][0];
    assert_eq!(
        (first["label"].as_str(), first["free"].as_bool()),
        (Some("Local server"), Some(true))
    );
    assert!(presets["presets"].as_array().unwrap().len() > 2);

    let (st, t) = s.post("/v1/settings/test-tagger", json!({})).await;
    assert_eq!(st, StatusCode::OK, "{t}");
    assert_eq!(
        (
            t["ok"].as_bool(),
            t["endpoint"].as_str(),
            t["error"].as_str()
        ),
        (
            Some(false),
            None,
            Some("No API model set — fill in the model id first.")
        ),
        "nothing configured: no request"
    );

    let configure = |port: u16| {
        s.f.engine
            .config_store()
            .update(|c| {
                c.api_key = "sk-test-not-a-key".into();
                c.api_model = Some("vision-1".into());
                c.api_base_url = format!("http://127.0.0.1:{port}/v1");
            })
            .unwrap();
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    configure(listener.local_addr().unwrap().port());
    let server = answer_once(
        listener,
        "200 OK",
        r#"{"choices":[{"message":{"content":"{\"subject\":\"sample\"}"}}]}"#,
    );
    let (st, t) = s.post("/v1/settings/test-tagger", json!({})).await;
    assert_eq!(st, StatusCode::OK, "{t}");
    assert_eq!(t["ok"], true, "{t}");
    assert_eq!(
        t["reply"], r#"{"subject":"sample"}"#,
        "the raw text, unparsed"
    );
    assert!(
        !t.to_string().contains("sk-test"),
        "the key is never in an answer"
    );
    let request = server.join().unwrap();
    assert!(
        request.starts_with("POST /v1/chat/completions "),
        "{request}"
    );
    assert!(request
        .to_ascii_lowercase()
        .contains("authorization: bearer sk-test-not-a-key"));
    assert!(request.contains("vision-1"));

    // The endpoint refuses the key: its own words come back.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    configure(listener.local_addr().unwrap().port());
    let server = answer_once(
        listener,
        "401 Unauthorized",
        r#"{"error":{"message":"bad key"}}"#,
    );
    let (st, t) = s.post("/v1/settings/test-tagger", json!({})).await;
    assert_eq!(st, StatusCode::OK, "{t}");
    assert_eq!(t["ok"], false);
    assert_eq!(t["reply"], Value::Null);
    assert!(t["error"].as_str().unwrap().contains("401"), "{t}");
    server.join().unwrap();
}

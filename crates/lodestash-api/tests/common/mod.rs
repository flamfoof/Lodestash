//! Test support: an engine over a temp catalog, the router in front of it, and requests through
//! real HTTP semantics (`tower::ServiceExt::oneshot`). Nothing here touches the user's catalog,
//! config, keychain, caches or `engine.json`.
#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use lodestash_api::ServerState;
use lodestash_core::catalog::{Catalog, CrawlRecord};
use lodestash_engine::appraise::Models;
use lodestash_engine::{Engine, EngineConfig, EngineStatus};
use serde_json::Value;
use tower::ServiceExt;

pub const SETTLE: Duration = Duration::from_secs(5);
pub const PORT: u16 = 51731;
pub const HOST: &str = "127.0.0.1:51731";
pub const ORIGIN: &str = "http://127.0.0.1:51731";

pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub cfg: EngineConfig,
    pub engine: Engine,
    pub state: Arc<ServerState>,
}

impl Fixture {
    /// An engine over a catalog `seed` filled before it started — nothing on the idle lane the
    /// test did not ask for, no model loaded — and the API state serving it.
    pub fn new(seed: impl FnOnce(&mut Catalog, &Path)) -> Fixture {
        Self::with_config_file(None, seed)
    }

    /// [`Self::new`] over a `config.json` that is already there — `config`, as an older build
    /// wrote it — instead of a new install's.
    pub fn with_config_file(
        config: Option<Value>,
        seed: impl FnOnce(&mut Catalog, &Path),
    ) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let cfg = EngineConfig::under(dir.path());
        if let Some(config) = config {
            std::fs::create_dir_all(&cfg.config_dir).unwrap();
            std::fs::write(cfg.config_path(), serde_json::to_vec(&config).unwrap()).unwrap();
        }
        cfg.open_config()
            .update(|c| {
                c.auto_identify = false;
                c.watch_sources = false;
            })
            .unwrap();
        {
            let mut c = Catalog::open(&cfg.catalog).unwrap();
            c.seed_media_types().unwrap();
            seed(&mut c, dir.path());
        }
        let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        let state = Arc::new(ServerState::new(engine.clone()));
        state.bind_port(PORT);
        Fixture {
            dir,
            cfg,
            engine,
            state,
        }
    }

    pub fn empty() -> Fixture {
        Self::new(|_, _| {})
    }

    pub fn token(&self) -> String {
        self.state.token().to_string()
    }

    pub fn app(&self) -> Router {
        lodestash_api::router(self.state.clone())
    }

    /// Switch these agent tools off (and every other on).
    pub fn disable(&self, tools: &[&str]) {
        let off: Vec<String> = tools.iter().map(|t| t.to_string()).collect();
        self.engine
            .config_store()
            .update(|c| c.mcp_disabled_tools = off)
            .unwrap();
    }

    /// Switch every agent tool off but these.
    pub fn allow_only(&self, tools: &[&str]) {
        let off: Vec<&str> = lodestash_api::agent_tool_names()
            .filter(|t| !tools.contains(t))
            .collect();
        self.disable(&off);
    }

    /// The `open` vocabulary policy — an upgraded config's (ADR-0033) — for a test of something
    /// else that tags with `add_tag` ([`Self::agent_add_tag`]): a new config's
    /// `extend_with_approval` admits only traits.
    pub fn open_vocabulary(&self) {
        self.engine
            .config_store()
            .update(|c| c.mcp_vocabulary_policy = "open".into())
            .unwrap();
    }

    /// Release bytes to agents (`on`): the master switch and one local destination with visual
    /// and audio consent (ADR-0032). Off switches the master off and leaves the destinations.
    pub fn release_bytes(&self, on: bool) {
        self.engine
            .config_store()
            .update(|c| {
                c.mcp_bytes_enabled = on;
                if on {
                    c.agent_destinations = Some(vec![test_destination()]);
                }
            })
            .unwrap();
    }

    /// The agent destinations, as the person would set them in Settings.
    pub fn set_destinations(&self, list: Vec<lodestash_protocol::dto::AgentDestination>) {
        self.engine
            .config_store()
            .update(|c| {
                c.mcp_bytes_enabled = true;
                c.agent_destinations = Some(list);
            })
            .unwrap();
    }

    /// An agent's `add_tag` (`body`: `namespace?`, `value`) on `asset`, approved by the person:
    /// it parks on the gate (ADR-0047), is approved, and has been written when this returns — as
    /// `ai:codex@test` when no producer was set. Answers the finished job.
    pub async fn agent_add_tag(&self, asset: i64, body: Value) -> Value {
        if self
            .engine
            .config_store()
            .read(|c| c.agent_producer_id.is_none())
        {
            self.set_producer("codex@test");
        }
        let (s, parked) = self.post(&format!("/v1/assets/{asset}/tags"), body).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{parked}");
        assert_eq!(parked["state"], "awaiting_approval", "{parked}");
        let id = parked["job_id"].as_str().unwrap();
        self.engine.approve_job(id);
        let done = self.settle(id).await;
        assert_eq!(done["state"], "done", "{done}");
        done
    }

    pub fn set_producer(&self, producer: &str) {
        let producer = Some(producer.to_string());
        self.engine
            .config_store()
            .update(|c| c.agent_producer_id = producer)
            .unwrap();
    }

    pub async fn get(&self, uri: &str) -> (StatusCode, Value) {
        send(self.app(), get_req(uri, Some(&self.token()), None)).await
    }

    pub async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        send(self.app(), post_req(uri, Some(&self.token()), body)).await
    }

    /// Poll `job_id` until it leaves the waiting states.
    pub async fn settle(&self, job_id: &str) -> Value {
        let deadline = Instant::now() + SETTLE;
        loop {
            let job = self.engine.jobs().get(job_id).expect("job").to_wire();
            if !matches!(
                job["state"].as_str(),
                Some("awaiting_approval" | "queued" | "running")
            ) {
                return job;
            }
            assert!(Instant::now() < deadline, "job {job_id} never settled");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

pub fn rec(name: &str, media: &str) -> CrawlRecord {
    CrawlRecord {
        workspace_rel: None,
        content_hash: None,
        rel_path: name.into(),
        name: name.into(),
        media_type: media.into(),
        size_bytes: 1,
        mtime: 1,
    }
}

pub async fn send(app: Router, req: Request<Body>) -> (StatusCode, Value) {
    let res = app.oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

pub fn get_req(uri: &str, token: Option<&str>, origin: Option<&str>) -> Request<Body> {
    let mut b = Request::get(uri).header(header::HOST, HOST);
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    if let Some(o) = origin {
        b = b.header(header::ORIGIN, o);
    }
    b.body(Body::empty()).unwrap()
}

pub fn post_req(uri: &str, token: Option<&str>, body: Value) -> Request<Body> {
    let mut b = Request::post(uri)
        .header(header::HOST, HOST)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    b.body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap()
}

/// Sign in as the person: redeem a fresh code; the session cookie (`name=value`) the server set.
pub async fn sign_in(f: &Fixture) -> String {
    let code = f.state.mint_ui_code();
    let res = tower::ServiceExt::oneshot(
        f.app(),
        Request::get(format!("/session?code={code}"))
            .header(header::HOST, HOST)
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers()[header::LOCATION], "/");
    let set = res.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .to_string();
    let attributes: Vec<&str> = set.split("; ").skip(1).collect();
    assert_eq!(
        attributes,
        ["HttpOnly", "SameSite=Strict", "Path=/"],
        "{set}"
    );
    set.split("; ").next().unwrap().to_string()
}

/// A request as the UI makes it: the cookie, and an `Origin` when given.
pub fn ui(
    method: Method,
    uri: &str,
    cookie: &str,
    origin: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, HOST)
        .header(header::COOKIE, cookie);
    if let Some(o) = origin {
        b = b.header(header::ORIGIN, o);
    }
    match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    }
}

/// Write a `.unitypackage` at `path` holding `files` — `(guid, Assets/-relative pathname, bytes)`
/// each — in the archive's own layout (`<guid>/asset`, `<guid>/pathname`, gzip'd tar).
pub fn write_unitypackage(path: &Path, files: &[(&str, &str, &[u8])]) {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    let gz = flate2::write::GzEncoder::new(
        std::fs::File::create(path).unwrap(),
        flate2::Compression::default(),
    );
    let mut tar = tar::Builder::new(gz);
    for (guid, pathname, bytes) in files {
        for (name, body) in [
            (format!("{guid}/asset"), *bytes),
            (format!("{guid}/pathname"), pathname.as_bytes()),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_size(body.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            tar.append_data(&mut h, name, body).unwrap();
        }
    }
    tar.into_inner().unwrap().finish().unwrap();
}

/// One local destination with visual and audio consent — what a test that releases bytes means.
#[allow(dead_code)]
pub fn test_destination() -> lodestash_protocol::dto::AgentDestination {
    lodestash_protocol::dto::AgentDestination {
        id: "test".into(),
        name: "test host".into(),
        remote: false,
        visual_bytes: true,
        audio_bytes: true,
        carried_over: false,
        own_token: false,
    }
}

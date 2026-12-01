//! KANBAN R18: the cloud tag stage as a pass runs it (`tag_stage`), against a loopback stand-in
//! for an OpenAI-compatible endpoint — never a real one. What a failure leaves (AI-PIPELINE §5.1):
//! the asset queued with its failure recorded (ADR-0028), the rest of the queue untouched, no
//! file-name tags in a cloud model's place, and a throttle retried before it counts as a failure.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use lodestash_core::catalog::{Catalog, StageKey};

use super::tag::tag_stage;
use super::*;
use crate::config::AppConfig;
use crate::jobs::JobProgress;

/// A loopback endpoint that answers each `/chat/completions` request with the next canned
/// response (the last one again once they run out), and counts the requests it was sent. Also the
/// stand-in `ops::tests_agent_writes` bills against (ADR-0047).
pub(crate) struct Endpoint {
    pub(crate) url: String,
    requests: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Endpoint {
    pub(crate) fn answering(responses: &[&str]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        listener.set_nonblocking(true).expect("nonblocking");
        let url = format!("http://{}/v1", listener.local_addr().expect("addr"));
        let requests = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let responses: Vec<String> = responses.iter().map(|r| r.to_string()).collect();
        let (count, stopped) = (requests.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                let Ok((mut sock, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = sock.set_nonblocking(false);
                let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
                read_request(&mut sock);
                let n = count.fetch_add(1, Ordering::SeqCst);
                let answer = &responses[n.min(responses.len() - 1)];
                let _ = sock.write_all(answer.as_bytes());
                let _ = sock.flush();
            }
        });
        Self {
            url,
            requests,
            stop,
        }
    }

    pub(crate) fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Read one request whole — its headers, then `Content-Length` bytes of body — so the answer is
/// never written over a half-sent upload.
fn read_request(sock: &mut std::net::TcpStream) {
    let mut seen = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    let body_at = loop {
        match sock.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => seen.extend_from_slice(&buf[..n]),
        }
        if let Some(at) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&seen[..body_at]).to_ascii_lowercase();
    let length: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    while seen.len() < body_at + length {
        match sock.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => seen.extend_from_slice(&buf[..n]),
        }
    }
}

fn http(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// The key a wrong-key test configures. A provider may echo it in its error body; the recorded
/// reason must not carry it.
const WRONG_KEY: &str = "sk-wrong-key-r18";

fn unauthorized() -> String {
    http(
        "401 Unauthorized",
        "",
        &format!(r#"{{"error":{{"message":"Incorrect API key provided: {WRONG_KEY}"}}}}"#),
    )
}

pub(crate) fn tagged(subject: &str) -> String {
    let content = format!(r#"{{\"subject\":[\"{subject}\"]}}"#);
    http(
        "200 OK",
        "",
        &format!(r#"{{"choices":[{{"message":{{"content":"{content}"}}}}]}}"#),
    )
}

/// Cloud tagging configured at `url`, with no local VLM — 1.0's only shape (Settings offers no
/// Ollama model).
fn cloud_at(url: &str) -> AppConfig {
    AppConfig {
        api_tagging_enabled: true,
        api_key: WRONG_KEY.into(),
        api_model: Some("vision-1".into()),
        api_base_url: url.into(),
        tagger_model: None,
        ..AppConfig::default()
    }
}

/// A catalog holding `names` — real PNGs under a real source root — each queued for tags.
fn catalog_with_images(dir: &std::path::Path, names: &[&str]) -> (Catalog, Vec<i64>) {
    let mut cat = Catalog::open_in_memory().expect("open");
    cat.seed_media_types().expect("seed");
    let src = cat
        .upsert_import_source("Lib", dir.to_str().expect("utf-8 path"), "folder")
        .expect("source");
    let records: Vec<_> = names
        .iter()
        .map(|name| {
            image::RgbaImage::from_pixel(16, 16, image::Rgba([120, 110, 100, 255]))
                .save(dir.join(name))
                .expect("png");
            lodestash_core::catalog::CrawlRecord {
                workspace_rel: None,
                content_hash: None,
                rel_path: (*name).into(),
                name: (*name).into(),
                media_type: "image".into(),
                size_bytes: 16,
                mtime: 1,
            }
        })
        .collect();
    cat.record_crawl(src, None, &records).expect("crawl");
    let ids = cat
        .assets_needing_tags(16)
        .expect("queue")
        .into_iter()
        .map(|j| j.asset_id)
        .collect();
    (cat, ids)
}

/// One pass's tag stage under `config`, with no local embedder (so no zero-shot rides along) — the
/// person's pass, which may call the endpoint.
fn tag_pass(cat: &mut Catalog, config: &AppConfig, cache: &std::path::Path) -> JobProgress {
    tag_pass_as(cat, config, cache, true)
}

/// [`tag_pass`], as the person's own pass (`may_use_cloud`) or anyone else's.
fn tag_pass_as(
    cat: &mut Catalog,
    config: &AppConfig,
    cache: &std::path::Path,
    may_use_cloud: bool,
) -> JobProgress {
    let progress = JobProgress::default();
    let graph_due = AtomicBool::new(false);
    let env = Env {
        workspace_dir: None,
        cache_dir: Some(cache),
        config,
        embedder: None,
        audio_embedder: None,
        progress: &progress,
        graph_due: &graph_due,
        ctl: PassCtl::NONE,
    };
    tag_stage(cat, &Scope::All, &env, Budget::KICK, may_use_cloud);
    progress
}

/// ADR-0047: a pass that is not the person's own never calls the endpoint — not once, not with
/// a working one — and leaves the queue to the person's run, as the idle lane does; the person's
/// pass over the same queue still goes to the cloud.
#[test]
fn only_the_persons_pass_calls_the_endpoint() {
    let dir = tempfile::tempdir().expect("tmp");
    let cache = tempfile::tempdir().expect("cache");
    let (mut cat, ids) = catalog_with_images(dir.path(), &["a.png", "b.png"]);
    let endpoint = Endpoint::answering(&[&tagged("rock")]);
    let config = cloud_at(&endpoint.url);

    tag_pass_as(&mut cat, &config, cache.path(), false);
    assert_eq!(
        endpoint.requests(),
        0,
        "an agent's pass reached the endpoint"
    );
    assert_eq!(
        cat.count_needing_tags().expect("queue"),
        2,
        "the queue waits"
    );
    for &id in &ids {
        assert_eq!(cat.asset_tag_rows(id).expect("rows"), Vec::new());
    }

    tag_pass_as(&mut cat, &config, cache.path(), true);
    assert_eq!(
        endpoint.requests(),
        2,
        "the person's pass: one request an asset"
    );
    assert_eq!(cat.count_needing_tags().expect("queue"), 0);
}

/// The R17 bug: with no Ollama model, the fallback was the file-name tagger, so a wrong key
/// tagged the first asset by its name and — the endpoint now "dead" — every other asset of the run
/// too, without calling anyone and outside the per-run cap. Now the key costs one request: the
/// asset it was sent for records the failure, nothing is tagged, and the queue waits.
#[test]
fn a_wrong_key_leaves_the_queue_and_records_the_failure() {
    let dir = tempfile::tempdir().expect("tmp");
    let cache = tempfile::tempdir().expect("cache");
    let (mut cat, ids) = catalog_with_images(dir.path(), &["a.png", "b.png", "c.png"]);
    let endpoint = Endpoint::answering(&[&unauthorized()]);

    let progress = tag_pass(&mut cat, &cloud_at(&endpoint.url), cache.path());

    assert_eq!(
        endpoint.requests(),
        1,
        "a dead key is asked once a run, not once an asset"
    );
    for &id in &ids {
        assert_eq!(
            cat.asset_tag_rows(id).expect("rows"),
            Vec::new(),
            "asset {id} was tagged although no model looked at it"
        );
    }
    let failed: Vec<_> = ids
        .iter()
        .flat_map(|&id| cat.stage_failures_of(id).expect("failures"))
        .collect();
    assert_eq!(
        failed.len(),
        1,
        "one asset was sent, one failed: {failed:?}"
    );
    let failure = &failed[0];
    assert_eq!(
        (failure.stage.as_str(), failure.kind.as_str()),
        ("tags", "failed")
    );
    assert!(failure.reason.contains("401"), "{}", failure.reason);
    assert!(
        !failure.reason.contains(WRONG_KEY),
        "the key reached the recorded reason: {}",
        failure.reason
    );
    assert_eq!(progress.failed.load(Ordering::Relaxed), 1);
    assert_eq!(
        cat.count_needing_tags().expect("queue"),
        2,
        "the rest of the queue is untouched"
    );
    // The failed asset's flag was never cleared: the person's retry puts it back in the queue.
    cat.retry_stage_failures(None, Some(StageKey::Tags))
        .expect("retry");
    assert_eq!(cat.count_needing_tags().expect("queue"), 3);
}

/// A second run after a wrong key asks again — once — and still writes nothing: the failure is
/// per run, never a reason to finish the queue some other way.
#[test]
fn a_second_run_on_a_wrong_key_still_tags_nothing_by_name() {
    let dir = tempfile::tempdir().expect("tmp");
    let cache = tempfile::tempdir().expect("cache");
    let (mut cat, ids) = catalog_with_images(dir.path(), &["a.png", "b.png"]);
    let endpoint = Endpoint::answering(&[&unauthorized()]);
    let config = cloud_at(&endpoint.url);

    tag_pass(&mut cat, &config, cache.path());
    tag_pass(&mut cat, &config, cache.path());

    assert_eq!(endpoint.requests(), 2, "one request a run");
    let sources: Vec<String> = ids
        .iter()
        .flat_map(|&id| cat.asset_tag_rows(id).expect("rows"))
        .map(|r| r.source)
        .collect();
    assert!(sources.is_empty(), "tags written for failures: {sources:?}");
    assert_eq!(cat.count_needing_tags().expect("queue"), 0);
    assert_eq!(
        cat.stage_failure_counts().expect("counts"),
        vec![("tags".to_string(), "failed".to_string(), 2)],
        "both failures are tag-stage failures the person can see and retry"
    );
}

/// A throttle is retried as §5.1 says — after the server's `Retry-After` — and the answer that
/// follows is stored under the endpoint, with nothing recorded as failed.
#[test]
fn a_throttle_is_retried_and_the_answer_stored() {
    let dir = tempfile::tempdir().expect("tmp");
    let cache = tempfile::tempdir().expect("cache");
    let (mut cat, ids) = catalog_with_images(dir.path(), &["rock.png"]);
    let throttled = http(
        "429 Too Many Requests",
        "Retry-After: 0\r\n",
        r#"{"error":{"message":"slow down"}}"#,
    );
    let endpoint = Endpoint::answering(&[&throttled, &tagged("rock")]);

    let progress = tag_pass(&mut cat, &cloud_at(&endpoint.url), cache.path());

    assert_eq!(endpoint.requests(), 2, "the throttled call was asked again");
    let rows = cat.asset_tag_rows(ids[0]).expect("rows");
    assert!(
        rows.iter()
            .any(|r| r.source.starts_with("ai:openai-compatible@") && r.value == "rock"),
        "the endpoint's answer was not stored: {rows:?}"
    );
    assert!(
        rows.iter().all(|r| r.source != "ai:filename"),
        "file-name tags: {rows:?}"
    );
    assert_eq!(cat.stage_failures_of(ids[0]).expect("failures"), Vec::new());
    assert_eq!(progress.failed.load(Ordering::Relaxed), 0);
    assert_eq!(cat.count_needing_tags().expect("queue"), 0);
}

/// The fallback the endpoint gets is the local VLM, when one is configured — never the file-name
/// tagger (KANBAN R18; AI-PIPELINE §5.1). Built, not called: no Ollama is contacted here.
#[test]
fn only_a_configured_local_vlm_stands_in_for_the_endpoint() {
    assert!(local_fallback(&AppConfig::default(), &[]).is_none());
    let with_vlm = AppConfig {
        tagger_model: Some("qwen3:8b".into()),
        ..AppConfig::default()
    };
    let fallback = local_fallback(&with_vlm, &[]).expect("a configured VLM");
    assert!(
        fallback.producer_id().starts_with("ollama@"),
        "{}",
        fallback.producer_id()
    );
}

//! The scale rehearsal at 100,000 assets (release-readiness review M12; KANBAN R5): what a first
//! scan, a first appraisal and an AI search cost on a library that size, measured on a synthetic
//! file tree this test writes — never on a real profile.
//!
//! Ignored: it writes ~100k files (~0.9 GB) and runs about ten minutes in a release build. Run it
//! with
//!
//! ```text
//! cargo test -p lodestash-engine --release --test scale_rehearsal -- --ignored --nocapture
//! ```
//!
//! - `LODESTASH_BENCH_ASSETS` sets the number of files (default 100000): 70 % pictures (64×64
//!   PNG, each its own pattern), 20 % sounds (a quarter second of 22.05 kHz mono WAV), 10 % models
//!   (a jittered cube, 12 triangles, as OBJ).
//! - `LODESTASH_BENCH_DIR` is the folder the one temp dir is made in (default: the OS temp dir);
//!   everything — files, catalog, config, caches — is inside it and goes with it.
//! - `LODESTASH_BENCH_BUSY_SECS` is the idle lane's window while someone uses the app (default
//!   120), `LODESTASH_BENCH_IDLE_SECS` its window while nobody does (default 300; it ends early
//!   once the backlog is done, so a long one measures the whole first appraisal).
//!
//! The embedders are stand-ins: a 768-wide "visual" space (SigLIP's width, so the resident vector
//! snapshot is the size the review estimated) and a 512-wide "audio" one (CLAP's), each a few
//! microseconds a call. So the appraisal numbers are everything **but** model inference — the
//! decode, measure, draw, hash and write work a real pass also does; a real SigLIP adds its own
//! per-image time on top (AI-MODELS-BY-GPU).
//!
//! The phases: scan; one ✦ Identify kick; what one unit costs around its inference (KANBAN R10);
//! the idle lane with auto-identify on, first while someone uses the app and then while nobody
//! does (ADR-0042), with the app's answer times while it hurries; then every vector written but
//! the newest few thousand (the catalog a long-done appraisal leaves), and two more kicks with an AI search asked every 250 ms while each writes
//! vectors — once with the snapshot rebuild bound off and once with it on (S9) — the review's
//! hypothesis being that every embedding write makes the next AI search rebuild the index. Then a
//! steady AI search, first thumbnails, and what S2 costs: the integrity check and the daily copy.
//! Last, what a model change's re-queue costs (KANBAN R15): the walk over the library, window by
//! window, and the reads Settings and the lane make while the re-index lasts.
//! IDENTIFICATION-AND-SEARCH §9 records the numbers.

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use lodestash_ai::embedder::Embedder;
use lodestash_engine::appraise::Models;
use lodestash_engine::protocol::dto::{
    AddSourceArgs, AssetArgs, IdentifyBacklogArgs, JobArgs, NoInput, QueryAssetsArgs,
};
use lodestash_engine::protocol::{Caller, Operations};
use lodestash_engine::{Engine, EngineConfig, EngineStatus};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            let now = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout);
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = System.realloc(ptr, layout, new_size);
        if !p.is_null() {
            if new_size > layout.size() {
                let now = LIVE.fetch_add(new_size - layout.size(), Ordering::Relaxed)
                    + (new_size - layout.size());
                PEAK.fetch_max(now, Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// How many times the stand-in encoders ran (KANBAN R13): a picture through the visual tower, a
/// model's orbit view through it (a 256×256 render, `appraise::RENDER_SIZE`), a clip through the
/// audio tower. Divided by the vectors stored, they say how many passes through its model each
/// asset took — R10 found two per picture and per clip (the vector, then the zero-shot tags).
static PICTURE_ENCODES: AtomicUsize = AtomicUsize::new(0);
static VIEW_ENCODES: AtomicUsize = AtomicUsize::new(0);
static CLIP_ENCODES: AtomicUsize = AtomicUsize::new(0);

/// The encoder calls so far: pictures, model views, clips.
fn encodes() -> [usize; 3] {
    [&PICTURE_ENCODES, &VIEW_ENCODES, &CLIP_ENCODES].map(|c| c.load(Ordering::Relaxed))
}

/// The encoder calls since `before`, against the vectors stored between `then` and `now`.
fn encode_line(before: [usize; 3], then: Done, now: Done) -> String {
    let [p, v, c] = encodes();
    let (p, v, c) = (p - before[0], v - before[1], c - before[2]);
    let pictures = (now.picture_vectors - then.picture_vectors).max(0) as f64;
    let clips = (now.audio - then.audio).max(0) as f64;
    format!(
        "encoder calls: {p} pictures for {pictures:.0} picture vectors ({:.2} each) · {v} model views · {c} clips for {clips:.0} clip vectors ({:.2} each)",
        p as f64 / pictures.max(1.0),
        c as f64 / clips.max(1.0),
    )
}

fn mb(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// splitmix64 — deterministic per seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
    }
}

/// A stand-in joint-space model: text is feature-hashed into the space; a picture or a clip lands
/// on a point seeded by its content. Microseconds a call, so the pass measures everything else.
struct Standin {
    model: &'static str,
    dim: usize,
    audio: bool,
}

impl Standin {
    fn seeded(&self, seed: u64) -> Vec<f32> {
        let mut rng = Rng(seed);
        let mut v: Vec<f32> = (0..self.dim).map(|_| rng.unit()).collect();
        let norm = v
            .iter()
            .map(|x| x * x)
            .sum::<f32>()
            .sqrt()
            .max(f32::EPSILON);
        v.iter_mut().for_each(|x| *x /= norm);
        v
    }
}

impl Embedder for Standin {
    fn model_id(&self) -> &str {
        self.model
    }
    fn dim(&self) -> usize {
        self.dim
    }
    fn embed_text(&self, text: &str) -> Vec<f32> {
        let mut v = vec![0.0f32; self.dim];
        for token in text.split_whitespace() {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for b in token.to_lowercase().bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            v[(h % self.dim as u64) as usize] += if h & 1 == 0 { 1.0 } else { -1.0 };
        }
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            v.iter_mut().for_each(|x| *x /= norm);
        }
        v
    }
    fn embed_image(&self, img: &image::RgbaImage) -> Vec<f32> {
        let counter = if img.dimensions() == (256, 256) {
            &VIEW_ENCODES
        } else {
            &PICTURE_ENCODES
        };
        counter.fetch_add(1, Ordering::Relaxed);
        let seed = img.pixels().step_by(97).fold(0xA5A5_u64, |h, p| {
            h.rotate_left(7) ^ u64::from(u32::from_le_bytes(p.0))
        });
        self.seeded(seed)
    }
    fn supports_image(&self) -> bool {
        !self.audio
    }
    fn embed_audio(&self, mel: &[f32], frames: usize) -> Vec<f32> {
        CLIP_ENCODES.fetch_add(1, Ordering::Relaxed);
        let seed = mel.iter().step_by(31).fold(frames as u64, |h, x| {
            h.rotate_left(5) ^ u64::from(x.to_bits())
        });
        self.seeded(seed)
    }
    fn supports_audio(&self) -> bool {
        self.audio
    }
}

fn wav_bytes(rng: &mut Rng) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let pitch = 110.0 + (rng.next() % 2000) as f32;
    let samples: Vec<i16> = (0..RATE / 4)
        .map(|i| ((i as f32 * pitch * std::f32::consts::TAU / RATE as f32).sin() * 9_000.0) as i16)
        .collect();
    let data_len = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    bytes
}

fn obj_text(rng: &mut Rng) -> String {
    let mut s = String::new();
    for x in [0.0f32, 1.0] {
        for y in [0.0f32, 1.0] {
            for z in [0.0f32, 1.0] {
                let j = |r: &mut Rng| r.unit() * 0.2;
                s.push_str(&format!("v {} {} {}\n", x + j(rng), y + j(rng), z + j(rng)));
            }
        }
    }
    for f in [
        "1 2 4", "1 4 3", "5 7 8", "5 8 6", "1 5 6", "1 6 2", "3 4 8", "3 8 7", "1 3 7", "1 7 5",
        "2 6 8", "2 8 4",
    ] {
        s.push_str(&format!("f {f}\n"));
    }
    s
}

fn png(rng: &mut Rng) -> image::RgbaImage {
    let (a, b, c) = (rng.next() as u32, rng.next() as u32, rng.next() as u32);
    image::RgbaImage::from_fn(64, 64, |x, y| {
        let r = (x
            .wrapping_mul(a % 7 + 1)
            .wrapping_add(y.wrapping_mul(b % 5))
            & 0xFF) as u8;
        let g = (y.wrapping_mul(b % 9 + 1) ^ (c >> (x % 16))) as u8;
        let bl = ((x ^ y).wrapping_mul(c % 11 + 1)) as u8;
        image::Rgba([r, g, bl, 255])
    })
}

/// Write `n` files under `lib`, 500 a folder, on every core. Returns the bytes written.
fn write_tree(lib: &Path, n: usize) -> u64 {
    let threads = std::thread::available_parallelism().map_or(4, |p| p.get());
    let written = Arc::new(std::sync::atomic::AtomicU64::new(0));
    std::thread::scope(|s| {
        for t in 0..threads {
            let written = written.clone();
            s.spawn(move || {
                for i in (t..n).step_by(threads) {
                    let dir = lib.join(format!("set_{:04}", i / 500));
                    std::fs::create_dir_all(&dir).expect("dir");
                    let mut rng = Rng(i as u64 * 0x1234_5678 + 7);
                    let kind = i % 10;
                    let path: PathBuf;
                    if kind < 7 {
                        path = dir.join(format!("tex_{i:06}.png"));
                        png(&mut rng).save(&path).expect("png");
                    } else if kind < 9 {
                        path = dir.join(format!("sfx_{i:06}.wav"));
                        std::fs::write(&path, wav_bytes(&mut rng)).expect("wav");
                    } else {
                        path = dir.join(format!("prop_{i:06}.obj"));
                        std::fs::write(&path, obj_text(&mut rng)).expect("obj");
                    }
                    let len = std::fs::metadata(&path).map_or(0, |m| m.len());
                    written.fetch_add(len, Ordering::Relaxed);
                }
            });
        }
    });
    written.load(Ordering::Relaxed)
}

/// Wait for a job to end, at most `bound` — declared over the 5 s rule: a scan or a pass over
/// 100k files is the thing being measured, and runs for minutes by design.
fn wait_job(
    engine: &Engine,
    job_id: &str,
    bound: Duration,
) -> lodestash_engine::protocol::dto::JobStatus {
    let until = Instant::now() + bound;
    loop {
        let st = engine
            .get_job_status(
                &Caller::Ui,
                JobArgs {
                    job_id: job_id.into(),
                },
            )
            .expect("job status");
        if matches!(st.state.as_str(), "done" | "error" | "cancelled") {
            return st;
        }
        assert!(
            Instant::now() < until,
            "job {job_id} still {} after {bound:?}",
            st.state
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn pct(sorted: &[Duration], p: f64) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    sorted[((sorted.len() - 1) as f64 * p).round() as usize]
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn ai_query() -> QueryAssetsArgs {
    QueryAssetsArgs {
        text: Some("mossy stone wall".into()),
        mode: Some("ai".into()),
        ..Default::default()
    }
}

/// Counts read straight from the catalog file: what each appraisal stage has done so far.
#[derive(Debug, Clone, Copy, Default)]
struct Done {
    measured: i64,
    hashed: i64,
    previews: i64,
    visual: i64,
    /// The visual vectors of pictures, not of models.
    picture_vectors: i64,
    audio: i64,
    /// Pictures and models whose tag stage has run (`tags_dirty` cleared).
    tagged: i64,
    /// Sounds whose audio tag stage has run.
    audio_tagged: i64,
}

impl Done {
    fn of(catalog: &Path) -> Done {
        let raw = rusqlite::Connection::open(catalog).expect("raw");
        let n = |sql: &str| -> i64 { raw.query_row(sql, [], |r| r.get(0)).expect(sql) };
        Done {
            measured: n("SELECT COUNT(*) FROM asset WHERE metrics_dirty = 0"),
            hashed: n("SELECT COUNT(*) FROM asset_file WHERE perceptual_hash IS NOT NULL"),
            previews: n("SELECT COUNT(*) FROM asset_preview"),
            visual: n("SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'standin-visual-768'"),
            picture_vectors: n("SELECT COUNT(*) FROM asset_embedding
                  WHERE model_id = 'standin-visual-768' AND modality = 'image'"),
            audio: n("SELECT COUNT(*) FROM asset_embedding WHERE model_id = 'standin-audio-512'"),
            tagged: n(
                "SELECT COUNT(*) FROM asset a JOIN media_type m ON m.id = a.media_type_id
                        WHERE a.tags_dirty = 0 AND m.code <> 'audio'",
            ),
            audio_tagged: n(
                "SELECT COUNT(*) FROM asset a JOIN media_type m ON m.id = a.media_type_id
                              WHERE a.tags_dirty = 0 AND m.code = 'audio'",
            ),
        }
    }

    fn rates(self, before: Done, secs: f64) -> String {
        let r = |a: i64, b: i64| (a - b) as f64 / secs;
        format!(
            "measured {} ({:.1}/s) · perceptual hashes {} ({:.1}/s) · previews {} ({:.1}/s) · visual vectors {} ({:.1}/s) · audio vectors {} ({:.1}/s) · tagged {} ({:.1}/s) · sounds tagged {} ({:.1}/s)",
            self.measured - before.measured,
            r(self.measured, before.measured),
            self.hashed - before.hashed,
            r(self.hashed, before.hashed),
            self.previews - before.previews,
            r(self.previews, before.previews),
            self.visual - before.visual,
            r(self.visual, before.visual),
            self.audio - before.audio,
            r(self.audio, before.audio),
            self.tagged - before.tagged,
            r(self.tagged, before.tagged),
            self.audio_tagged - before.audio_tagged,
            r(self.audio_tagged, before.audio_tagged),
        )
    }
}

/// Assets some appraisal stage still has work for: unmeasured, without the vector their kind
/// takes, or without their tag stage's answer. Read straight from the catalog file. Zero is a
/// finished first appraisal — not "every asset identified": one no model proposed a tag for has
/// been looked at, and stays Unidentified (DATA-MODEL §8).
fn queued(catalog: &Path) -> i64 {
    let raw = rusqlite::Connection::open(catalog).expect("raw");
    raw.query_row(
        "SELECT COUNT(*) FROM asset a JOIN media_type m ON m.id = a.media_type_id
          WHERE a.deleted_at IS NULL
            AND (a.metrics_dirty = 1 OR a.tags_dirty = 1
                 OR (a.embedding_dirty = 1
                     AND m.code IN ('image', 'texture', 'sprite', 'model_3d', 'material', 'audio')))
            AND NOT EXISTS (SELECT 1 FROM asset_stage_failure f WHERE f.asset_id = a.id)",
        [],
        |r| r.get(0),
    )
    .expect("queued")
}

fn secs_env(name: &str, default: u64) -> Duration {
    Duration::from_secs(
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default),
    )
}

/// Wait until no engine holds the catalog: its writer's thread has ended and closed its
/// connection. At most ten seconds.
fn released(cfg: &EngineConfig) {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(cfg.lock_path())
            .expect("lock file");
        if lock.try_lock().is_ok() {
            return;
        }
        assert!(Instant::now() < until, "the writer never let go");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Start an engine, trying again while the previous one's writer still holds the catalog's lock
/// (it lets go as its thread ends, a moment after the handle is dropped).
fn start(cfg: &EngineConfig, models: &Models) -> (Engine, Duration) {
    for _ in 0..100 {
        let t = Instant::now();
        let e = Engine::start_with(cfg.clone(), models.clone());
        match e.wait_settled(lodestash_engine::START_UP_BOUND) {
            EngineStatus::Ready => return (e, t.elapsed()),
            EngineStatus::Failed { code, .. } if code == "catalog_locked" => {
                drop(e);
                std::thread::sleep(Duration::from_millis(100));
            }
            other => panic!("the engine did not start: {other:?}"),
        }
    }
    panic!("the catalog's lock was never released");
}

/// Give every asset still waiting for a vector one — all but the last `keep_visual` pictures and
/// models and `keep_audio` sounds — in one transaction, as a long-finished appraisal would have.
/// Run with no engine open.
fn pre_embed(catalog: &Path, keep_visual: usize, keep_audio: usize) -> (usize, usize) {
    let visual = Standin {
        model: "standin-visual-768",
        dim: 768,
        audio: false,
    };
    let audio = Standin {
        model: "standin-audio-512",
        dim: 512,
        audio: true,
    };
    let mut raw = rusqlite::Connection::open(catalog).expect("raw");
    let rows: Vec<(i64, i64, i64, String)> = {
        let mut stmt = raw
            .prepare(
                "SELECT a.id, a.media_type_id, a.source_id, m.code
                   FROM asset a JOIN media_type m ON m.id = a.media_type_id
                  WHERE a.embedding_dirty = 1 AND a.deleted_at IS NULL
                  ORDER BY a.id",
            )
            .expect("prep");
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .expect("rows");
        rows.map(|r| r.expect("row")).collect()
    };
    let (sounds, pictures): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.3 == "audio");
    let tx = raw.transaction().expect("tx");
    let put = |set: &[(i64, i64, i64, String)], keep: usize, e: &Standin, modality: &str| {
        let take = set.len().saturating_sub(keep);
        for (id, media, source, _) in &set[..take] {
            let v = e.seeded(*id as u64);
            let blob: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            tx.execute(
                "INSERT INTO asset_embedding
                    (asset_id, model_id, modality, dim, media_type_id, source_id, embedding, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
                rusqlite::params![id, e.model, modality, e.dim as i64, media, source, blob],
            )
            .expect("vector");
            tx.execute("UPDATE asset SET embedding_dirty = 0 WHERE id = ?1", [id])
                .expect("flag");
        }
        tx.execute(
            "INSERT INTO embedding_generation (model_id, generation, updated_at) VALUES (?1, 1, 0)
             ON CONFLICT(model_id) DO UPDATE SET generation = generation + 1",
            [e.model],
        )
        .expect("generation");
        take
    };
    let v = put(&pictures, keep_visual, &visual, "image");
    let a = put(&sounds, keep_audio, &audio, "audio");
    tx.commit().expect("commit");
    (v, a)
}

/// The median of five runs of `f`.
fn median_of_five(mut f: impl FnMut()) -> Duration {
    let mut runs: Vec<Duration> = (0..5)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .collect();
    runs.sort();
    runs[2]
}

/// What one unit of appraisal costs **around** its inference, on the full backlog (KANBAN R10):
/// the queue reads, a kick's progress count, the albedo lookup each visual batch makes, and the
/// store — one transaction per vector against one for many. Run with no engine open; it writes
/// `stores` vectors (the stand-in's), which the idle window then does not have to.
fn per_unit_costs(catalog: &Path, stores: usize) {
    let mut cat = lodestash_core::catalog::Catalog::open(catalog).expect("open");
    let all = lodestash_core::catalog::AppraiseScope::All;
    let q =
        |what: &str, d: Duration| println!("| per unit, full backlog | {what} | {:.2} ms |", ms(d));
    for n in [1usize, 8, 64] {
        q(
            &format!("visual queue, {n} rows"),
            median_of_five(|| {
                cat.visual_assets_needing_embedding_within(n, &all)
                    .expect("queue");
            }),
        );
    }
    q(
        "audio queue, 8 rows",
        median_of_five(|| {
            cat.audio_assets_needing_embedding_within(8, &all)
                .expect("queue");
        }),
    );
    q(
        "tag queue, 4 rows",
        median_of_five(|| {
            cat.assets_needing_tags_within(4, &all).expect("queue");
        }),
    );
    q(
        "audio tag queue, 4 rows",
        median_of_five(|| {
            cat.audio_assets_needing_tags_within(4, &all)
                .expect("queue");
        }),
    );
    // What the tag stages read while a zero-shot runs (KANBAN R13): the same queues, less what
    // still waits for its vector — on this backlog, nearly every picture and clip.
    for (what, stage) in [
        (
            "tag queue after vectors, 4 rows",
            lodestash_core::catalog::StageKey::Tags,
        ),
        (
            "audio tag queue after vectors, 4 rows",
            lodestash_core::catalog::StageKey::AudioTags,
        ),
    ] {
        q(
            what,
            median_of_five(|| {
                cat.tag_queue_after_vectors(stage, 4, &all).expect("queue");
            }),
        );
    }
    let ids: Vec<i64> = cat
        .assets_needing_tags_within(32, &all)
        .expect("queue")
        .iter()
        .map(|j| j.asset_id)
        .collect();
    q(
        "current vectors of a slice of 32 (none stored yet)",
        median_of_five(|| {
            cat.current_vectors("standin-visual-768", &ids)
                .expect("vectors");
        }),
    );
    q(
        "metrics queue, 8 rows",
        median_of_five(|| {
            cat.assets_needing_metrics(8).expect("queue");
        }),
    );
    q(
        "material albedo paths (every visual batch)",
        median_of_five(|| {
            cat.material_albedo_paths().expect("albedo");
        }),
    );
    q(
        "backlog count (a kick's progress, per unit)",
        median_of_five(|| {
            cat.identify_pending_within(&all).expect("pending");
        }),
    );
    // The store: `stores` vectors, one transaction each, as `store_embeddings` writes them.
    let jobs = cat
        .visual_assets_needing_embedding_within(stores, &all)
        .expect("queue");
    let visual = Standin {
        model: "standin-visual-768",
        dim: 768,
        audio: false,
    };
    let t = Instant::now();
    for j in &jobs {
        assert!(cat.stamp_is_current(j.asset_id, &j.stamp).expect("stamp"));
        cat.upsert_embedding(
            j.asset_id,
            visual.model,
            "image",
            Some(j.media_type_id),
            Some(j.source_id),
            &visual.seeded(j.asset_id as u64),
        )
        .expect("store");
    }
    println!(
        "| per unit, full backlog | store one vector (stamp check + its own transaction), {} vectors | {:.3} ms each |",
        jobs.len(),
        ms(t.elapsed()) / jobs.len().max(1) as f64
    );
}

/// Ask an AI search every 250 ms until `stop`; latency, snapshot builds, stale serves and the
/// heap's high-water.
fn sample(engine: Engine, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<Sampled> {
    std::thread::spawn(move || {
        let mut lat = Vec::new();
        let mut heap_peak = 0usize;
        let builds = lodestash_core::catalog::snapshot_builds();
        let stale = lodestash_core::catalog::stale_snapshot_serves();
        while !stop.load(Ordering::Relaxed) {
            let t = Instant::now();
            if engine.query_assets(&Caller::Ui, ai_query()).is_ok() {
                lat.push(t.elapsed());
            }
            heap_peak = heap_peak.max(LIVE.load(Ordering::Relaxed));
            std::thread::sleep(Duration::from_millis(250));
        }
        lat.sort();
        Sampled {
            lat,
            builds: lodestash_core::catalog::snapshot_builds() - builds,
            stale: lodestash_core::catalog::stale_snapshot_serves() - stale,
            heap_peak,
        }
    })
}

struct Sampled {
    lat: Vec<Duration>,
    builds: u64,
    stale: u64,
    heap_peak: usize,
}

/// One person's ✦ Identify kick, an AI search every 250 ms while it writes. `bound` is the
/// snapshot rebuild bound in force (S9 on: ten seconds; off: none).
fn kick_with_searches(engine: &Engine, cfg: &EngineConfig, bound: Duration, label: &str) {
    lodestash_core::catalog::Catalog::open_reader(&cfg.catalog)
        .expect("reader")
        .bound_snapshot_rebuilds(bound);
    let before = Done::of(&cfg.catalog);
    let stop = Arc::new(AtomicBool::new(false));
    PEAK.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
    let sampler = sample(engine.clone(), stop.clone());
    let t = Instant::now();
    let job = engine
        .identify_backlog(&Caller::Ui, IdentifyBacklogArgs { library_id: None })
        .expect("identify");
    let done = wait_job(engine, &job.job_id, Duration::from_secs(1800));
    let took = t.elapsed();
    stop.store(true, Ordering::Relaxed);
    let s = sampler.join().expect("sampler");
    assert_eq!(done.state, "done", "kick: {:?}", done.error);
    let after = Done::of(&cfg.catalog);
    println!(
        "| AI search during a kick, {label} | {:.0} s, {} visual + {} audio vectors written | {} queries | median {:.1} ms | p95 {:.1} ms | max {:.1} ms | {} snapshot builds, {} stale serves | heap high-water {:.0} MB |",
        took.as_secs_f64(),
        after.visual - before.visual,
        after.audio - before.audio,
        s.lat.len(),
        ms(pct(&s.lat, 0.5)),
        ms(pct(&s.lat, 0.95)),
        ms(pct(&s.lat, 1.0)),
        s.builds,
        s.stale,
        mb(PEAK.load(Ordering::Relaxed).max(s.heap_peak))
    );
}

#[test]
#[ignore = "a measurement: writes and appraises a 100k-file library"]
fn a_100k_library_scanned_appraised_and_searched() {
    let n: usize = std::env::var("LODESTASH_BENCH_ASSETS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100_000);
    let idle_window = secs_env("LODESTASH_BENCH_IDLE_SECS", 300);
    let busy_window = secs_env("LODESTASH_BENCH_BUSY_SECS", 120);
    let parent = std::env::var("LODESTASH_BENCH_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    std::fs::create_dir_all(&parent).expect("bench parent");
    let dir = tempfile::Builder::new()
        .prefix("lodestash-scale-")
        .tempdir_in(&parent)
        .expect("tmp");
    let lib = dir.path().join("lib");
    println!("rehearsal in {} ({n} files)", dir.path().display());

    let t = Instant::now();
    let bytes = write_tree(&lib, n);
    println!(
        "wrote {n} files, {:.0} MB, in {:.1} s",
        bytes as f64 / 1e6,
        t.elapsed().as_secs_f64()
    );

    let cfg = EngineConfig::under(dir.path());
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("config");
    let visual: Arc<dyn Embedder + Send + Sync> = Arc::new(Standin {
        model: "standin-visual-768",
        dim: 768,
        audio: false,
    });
    let audio: Arc<dyn Embedder + Send + Sync> = Arc::new(Standin {
        model: "standin-audio-512",
        dim: 512,
        audio: true,
    });
    let models = Models::fixed(Some(visual), Some(audio));
    let (engine, _) = start(&cfg, &models);
    let ui = Caller::Ui;

    // 1. Scan and index.
    let t = Instant::now();
    let job = engine
        .add_source(
            &ui,
            AddSourceArgs {
                path: lib.to_string_lossy().into_owned(),
            },
        )
        .expect("add source");
    let done = wait_job(&engine, &job.job_id, Duration::from_secs(3 * 3600));
    let scan = t.elapsed();
    assert_eq!(done.state, "done", "scan: {:?}", done.error);
    let counts = engine.library_counts(&ui, NoInput {}).expect("counts");
    println!(
        "\n| scan + index | {n} files | {:.1} s | {:.0} files/s |",
        scan.as_secs_f64(),
        n as f64 / scan.as_secs_f64()
    );
    println!(
        "after the scan: {} assets, types {}",
        counts.total,
        counts
            .media_types
            .iter()
            .map(|k| format!("{}={}", k.key, k.count))
            .collect::<Vec<_>>()
            .join(" ")
    );

    // 2. One ✦ Identify kick: each stage gets its 20 s (`Budget::KICK`).
    let before = Done::of(&cfg.catalog);
    let calls = encodes();
    let t = Instant::now();
    let job = engine
        .identify_backlog(&ui, IdentifyBacklogArgs { library_id: None })
        .expect("identify");
    let done = wait_job(&engine, &job.job_id, Duration::from_secs(1800));
    let took = t.elapsed().as_secs_f64();
    assert_eq!(done.state, "done", "kick: {:?}", done.error);
    let after = Done::of(&cfg.catalog);
    println!(
        "| one kick | {took:.0} s | {} | {} |",
        after.rates(before, took),
        encode_line(calls, before, after)
    );
    drop(engine);
    released(&cfg);
    per_unit_costs(&cfg.catalog, 500);

    // 3. The idle lane with auto-identify on — how onboarding leaves the app. First while someone
    // is using it (a request every second, as the window or an agent would make): the polite
    // pace, ADR-0014's duty cycle. Then nobody: the lane hurries once `pace::QUIET_AFTER` has
    // passed (ADR-0042), and runs until the backlog is done or the window ends.
    cfg.open_config()
        .update(|c| c.auto_identify = true)
        .expect("auto-identify on");
    let (engine, _) = start(&cfg, &models);
    let left = engine
        .identify_progress(&ui, NoInput {})
        .expect("progress")
        .remaining;
    let before = Done::of(&cfg.catalog);
    let (idle_before, idle_calls) = (before, encodes());
    let t = Instant::now();
    // Declared over the 5 s rule: the window is the measurement (default two minutes).
    let queued_at_start = queued(&cfg.catalog);
    while t.elapsed() < busy_window {
        engine.note_request("query_assets", false);
        std::thread::sleep(Duration::from_secs(1));
    }
    let secs = t.elapsed().as_secs_f64();
    let after = Done::of(&cfg.catalog);
    let progress = engine.identify_progress(&ui, NoInput {}).expect("progress");
    let per_s = (left.saturating_sub(progress.remaining)) as f64 / secs;
    println!(
        "| idle lane, someone using the app (polite) | {secs:.0} s | {} | unidentified {left} → {} ({:.2}/s; the rest at this rate: {:.1} h) | queued {queued_at_start} → {} |",
        after.rates(before, secs),
        progress.remaining,
        per_s,
        if per_s > 0.0 { progress.remaining as f64 / per_s / 3600.0 } else { f64::INFINITY },
        queued(&cfg.catalog),
    );

    // Nobody now. A write and a page read every ten seconds, made the way the engine's own
    // callers would without counting as anyone (so the lane keeps hurrying): how long the app
    // takes to answer while it does.
    let left = progress.remaining;
    let before = Done::of(&cfg.catalog);
    let t = Instant::now();
    let mut minute = 1;
    let (mut writes, mut reads) = (Vec::new(), Vec::new());
    let mut probe = 0;
    let mut last_probe = Instant::now();
    let mut remaining = left;
    let mut waiting = queued(&cfg.catalog);
    // Declared over the 5 s rule: the window is the measurement (default five minutes; set
    // LODESTASH_BENCH_IDLE_SECS to drain the whole backlog).
    while t.elapsed() < idle_window && waiting > 0 {
        std::thread::sleep(Duration::from_millis(500));
        if last_probe.elapsed() >= Duration::from_secs(10)
            && t.elapsed() > lodestash_engine::pace::QUIET_AFTER
        {
            last_probe = Instant::now();
            probe += 1;
            let w = Instant::now();
            engine
                .create_collection(
                    &ui,
                    lodestash_engine::protocol::dto::CreateCollectionArgs {
                        name: format!("probe {probe}"),
                    },
                )
                .expect("a write while the lane hurries");
            writes.push(w.elapsed());
            let r = Instant::now();
            engine
                .query_assets(
                    &ui,
                    QueryAssetsArgs {
                        limit: Some(100),
                        ..Default::default()
                    },
                )
                .expect("a page while the lane hurries");
            reads.push(r.elapsed());
        }
        remaining = engine
            .identify_progress(&ui, NoInput {})
            .expect("progress")
            .remaining;
        waiting = queued(&cfg.catalog);
        if t.elapsed() >= Duration::from_secs(60 * minute) {
            minute += 1;
            let now = Done::of(&cfg.catalog);
            println!(
                "  {:.0} min: unidentified {remaining}, queued {waiting} · {}",
                t.elapsed().as_secs_f64() / 60.0,
                now.rates(before, t.elapsed().as_secs_f64())
            );
        }
    }
    let secs = t.elapsed().as_secs_f64();
    let after = Done::of(&cfg.catalog);
    let per_s = (left.saturating_sub(remaining)) as f64 / secs;
    println!(
        "| idle lane, nobody using the app (brisk after {} s) | {secs:.0} s | {} | unidentified {left} → {remaining} ({:.2}/s; {}) | queued {waiting} | pace now {:?} |",
        lodestash_engine::pace::QUIET_AFTER.as_secs(),
        after.rates(before, secs),
        per_s,
        if waiting == 0 {
            format!("the whole backlog in {:.1} min", secs / 60.0)
        } else if per_s > 0.0 {
            format!("the rest at this rate: {:.1} h", remaining as f64 / per_s / 3600.0)
        } else {
            "no progress".to_string()
        },
        engine.activity().pace()
    );
    println!(
        "| the idle lane, both paces | {} | pictures and models tagged {}, sounds tagged {} |",
        encode_line(idle_calls, idle_before, after),
        after.tagged - idle_before.tagged,
        after.audio_tagged - idle_before.audio_tagged,
    );
    // The kick and the lane together. `per_unit_costs` stored its few hundred vectors without an
    // encoder, so a backlog the kick left them in reads slightly under the true calls per vector.
    println!(
        "| the whole first appraisal | {} |",
        encode_line([0; 3], Done::default(), after)
    );
    writes.sort();
    reads.sort();
    println!(
        "| while the lane hurries | a write (create_collection): median {:.1} ms, p95 {:.1} ms, max {:.1} ms | a page of 100: median {:.1} ms, p95 {:.1} ms, max {:.1} ms | {} samples |",
        ms(pct(&writes, 0.5)),
        ms(pct(&writes, 0.95)),
        ms(pct(&writes, 1.0)),
        ms(pct(&reads, 0.5)),
        ms(pct(&reads, 0.95)),
        ms(pct(&reads, 1.0)),
        writes.len()
    );
    // At rest, for comparison: someone asks (the lane backs off), then the same two.
    engine.note_request("query_assets", false);
    std::thread::sleep(Duration::from_secs(2));
    let (mut writes, mut reads) = (Vec::new(), Vec::new());
    for i in 0..5 {
        engine.note_request("create_collection", false);
        let w = Instant::now();
        engine
            .create_collection(
                &ui,
                lodestash_engine::protocol::dto::CreateCollectionArgs {
                    name: format!("rest {i}"),
                },
            )
            .expect("a write at rest");
        writes.push(w.elapsed());
        let r = Instant::now();
        engine
            .query_assets(
                &ui,
                QueryAssetsArgs {
                    limit: Some(100),
                    ..Default::default()
                },
            )
            .expect("a page at rest");
        reads.push(r.elapsed());
        std::thread::sleep(Duration::from_millis(700));
    }
    writes.sort();
    reads.sort();
    println!(
        "| someone using the app (polite) | a write: median {:.1} ms, max {:.1} ms | a page of 100: median {:.1} ms, max {:.1} ms |",
        ms(pct(&writes, 0.5)),
        ms(pct(&writes, 1.0)),
        ms(pct(&reads, 0.5)),
        ms(pct(&reads, 1.0)),
    );
    drop(engine);
    if waiting == 0 {
        // The whole first appraisal was the measurement: nothing is left for the phases below,
        // which need a backlog to write.
        println!("the backlog is done: the search, thumbnail and backup phases are skipped");
        return;
    }

    // 4. A library appraised but for its newest additions: every vector in place save 3,000
    // pictures' and 1,000 sounds' — the state in which an AI search's snapshot is ~100k vectors.
    released(&cfg);
    cfg.open_config()
        .update(|c| c.auto_identify = false)
        .expect("auto-identify off");
    let t = Instant::now();
    let (v, a) = pre_embed(&cfg.catalog, 3_000, 1_000);
    println!(
        "pre-embedded {v} visual and {a} audio vectors in {:.1} s",
        t.elapsed().as_secs_f64()
    );
    let (engine, started) = start(&cfg, &models);
    println!(
        "| engine start on the 100k catalog (integrity check included) | {:.0} ms |",
        ms(started)
    );
    let d = Done::of(&cfg.catalog);
    let t = Instant::now();
    engine.query_assets(&ui, ai_query()).expect("cold ai");
    println!(
        "| first AI search after start (builds both snapshots: {} + {} vectors) | {:.0} ms | heap now {:.0} MB |",
        d.visual,
        d.audio,
        ms(t.elapsed()),
        mb(LIVE.load(Ordering::Relaxed))
    );

    // 5. AI search while a kick writes vectors — without the rebuild bound, then with it.
    kick_with_searches(
        &engine,
        &cfg,
        Duration::ZERO,
        "S9 off (rebuild on every move)",
    );
    kick_with_searches(
        &engine,
        &cfg,
        lodestash_core::catalog::SNAPSHOT_REBUILD_EVERY,
        "S9 on (rebuild at most every 10 s)",
    );

    // 6. AI search at a steady state: the first rebuilds what moved, the rest reuse it.
    let builds_before = lodestash_core::catalog::snapshot_builds();
    std::thread::sleep(lodestash_core::catalog::SNAPSHOT_REBUILD_EVERY);
    let t = Instant::now();
    let first = engine.query_assets(&ui, ai_query()).expect("ai");
    let cold = t.elapsed();
    let mut warm = Vec::new();
    for _ in 0..9 {
        let t = Instant::now();
        engine.query_assets(&ui, ai_query()).expect("ai");
        warm.push(t.elapsed());
    }
    warm.sort();
    println!(
        "| AI search, steady | first {:.1} ms | median {:.1} ms | {} builds | {} matches on page 1 | heap now {:.0} MB |",
        ms(cold),
        ms(pct(&warm, 0.5)),
        lodestash_core::catalog::snapshot_builds() - builds_before,
        first.matches.as_ref().map_or(0, |m| m.len()),
        mb(LIVE.load(Ordering::Relaxed))
    );

    // 7. Thumbnails: the first request of each picture draws it.
    let mut ids = Vec::new();
    let mut cursor = None;
    while ids.len() < 2000 {
        let page = engine
            .query_assets(
                &ui,
                QueryAssetsArgs {
                    media_types: Some(vec!["texture".into(), "image".into()]),
                    limit: Some(500),
                    cursor,
                    ..Default::default()
                },
            )
            .expect("page");
        ids.extend(page.assets.iter().map(|a| a.id));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    let mut thumbs = Vec::new();
    let t = Instant::now();
    for id in &ids {
        let t = Instant::now();
        engine
            .asset_thumb(&ui, AssetArgs { id: *id })
            .expect("thumb");
        thumbs.push(t.elapsed());
    }
    let all = t.elapsed();
    thumbs.sort();
    println!(
        "| first thumbnail, pictures | {} | median {:.2} ms | p95 {:.2} ms | {:.0} thumbs/s |",
        ids.len(),
        ms(pct(&thumbs, 0.5)),
        ms(pct(&thumbs, 0.95)),
        ids.len() as f64 / all.as_secs_f64()
    );

    // 8. What S2 costs on this catalog: the integrity check on open and the daily copy.
    drop(engine);
    released(&cfg);
    let db = &cfg.catalog;
    let size = std::fs::metadata(db).map_or(0, |m| m.len());
    let t = Instant::now();
    let verdict = lodestash_core::catalog::backup::check_integrity(db).expect("check");
    let check = t.elapsed();
    // The engine's writer takes the day's copy itself once it has been quiet for a minute — the
    // idle window above is long enough — so the copy timed here is the next day's.
    let taken: Vec<String> = lodestash_core::catalog::backup::list_backups(db)
        .iter()
        .map(|b| b.file_name())
        .collect();
    println!("backups the engine took during the run: {taken:?}");
    let cat = lodestash_core::catalog::Catalog::open(db).expect("open");
    let t = Instant::now();
    let copy = cat
        .take_daily_backup(std::time::SystemTime::now() + Duration::from_secs(2 * 86_400))
        .expect("backup")
        .expect("due");
    let vacuum = t.elapsed();
    let all = lodestash_core::catalog::AppraiseScope::All;
    let mut q = Vec::new();
    let mut p = Vec::new();
    for _ in 0..5 {
        let t = Instant::now();
        cat.visual_assets_needing_embedding_within(1, &all)
            .expect("queue");
        q.push(t.elapsed());
        let t = Instant::now();
        cat.identify_pending_within(&all).expect("pending");
        p.push(t.elapsed());
    }
    q.sort();
    p.sort();
    println!(
        "| a kick's per-unit reads at this size | visual queue, 1 row: {:.1} ms | backlog count (progress): {:.1} ms |",
        ms(q[2]),
        ms(p[2])
    );
    println!(
        "| catalog | {:.0} MB | integrity check {:.0} ms ({verdict:?}) | daily backup {:.0} ms ({:.0} MB) |",
        size as f64 / 1e6,
        ms(check),
        ms(vacuum),
        std::fs::metadata(&copy).map_or(0, |m| m.len()) as f64 / 1e6
    );
    drop(cat);
    model_change(db);
}

/// Phase 9, KANBAN R15 (ADR-0045): the visual model changes. The writer walks the library a window of
/// ids at a time and raises the pipeline's flags on every asset whose vector, or picture whose
/// zero-shot tags, are not the new model's. Measured here window by window — the call the idle
/// lane makes once a working turn — on this catalog: nearly every vector the old stand-in's, and
/// every tag stage marked finished first, so the tag rule probes every picture. First the walk
/// that raises nothing (the same model: what the first start after this build costs a library
/// already current), then the one that raises everything, then the reads Settings and the lane
/// make while the re-index lasts.
fn model_change(db: &Path) {
    use lodestash_core::catalog::{
        Catalog, ModelSpace, Requeued, SpaceModel, ZeroShotOf, REQUEUE_WINDOW,
    };
    rusqlite::Connection::open(db)
        .expect("raw")
        .execute("UPDATE asset SET tags_dirty = 0", [])
        .expect("every tag stage finished");
    let mut cat = Catalog::open(db).expect("open");
    let last = cat.last_asset_id().expect("last");
    let walk = |cat: &mut Catalog, model: &str| -> (Duration, Vec<Duration>, Requeued) {
        let zero_shot = format!("{model}-zeroshot");
        let now = SpaceModel {
            space: ModelSpace::Visual,
            model_id: model,
            zero_shot: Some(ZeroShotOf {
                source: "ai:siglip-zeroshot",
                model_id: &zero_shot,
            }),
        };
        let (mut windows, mut raised) = (Vec::new(), Requeued::default());
        let t = Instant::now();
        let mut after = 0;
        while after < last {
            let through = (after + REQUEUE_WINDOW).min(last);
            let w = Instant::now();
            let r = cat.requeue_window(&now, after, through).expect("window");
            windows.push(w.elapsed());
            raised.vectors += r.vectors;
            raised.tags += r.tags;
            after = through;
        }
        let all = t.elapsed();
        windows.sort();
        (all, windows, raised)
    };
    for (label, model) in [
        ("nothing to raise (the same model)", "standin-visual-768"),
        ("a model change", "standin-visual-768-v2"),
    ] {
        let (all, windows, raised) = walk(&mut cat, model);
        println!(
            "| R15 re-queue, {label} | {} windows of {REQUEUE_WINDOW} ids | the walk {:.0} ms | a window: median {:.1} ms, max {:.1} ms | raised {} vectors, {} tags |",
            windows.len(),
            ms(all),
            ms(pct(&windows, 0.5)),
            ms(pct(&windows, 1.0)),
            raised.vectors,
            raised.tags
        );
    }
    let owed = median_of_five(|| {
        cat.space_owed(ModelSpace::Visual).expect("owed");
    });
    let end = median_of_five(|| {
        cat.end_reindex_if_done(ModelSpace::Visual).expect("end");
    });
    println!(
        "| R15 while the re-index lasts | Settings' count (space_owed: {}) median {:.1} ms | the lane's \"is it over?\" median {:.2} ms |",
        cat.space_owed(ModelSpace::Visual).expect("owed"),
        ms(owed),
        ms(end)
    );
}

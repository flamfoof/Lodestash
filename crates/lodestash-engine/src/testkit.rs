//! What the engine's tests share (KANBAN R24): the wait every test gives a job, an engine over a
//! seeded catalog, crawl records, and the whole-backlog kick as the product sends it. Each lived
//! as a copy in the test files that used it — eight of the wait, five of the engine, five of the
//! record. The appraisal tests' own stand-ins (embedders, small real files) are
//! [`crate::appraise::testkit`]'s.

use std::path::Path;
use std::time::Duration;

use lodestash_core::catalog::{Catalog, CrawlRecord};

use crate::appraise::Models;
use crate::jobs::JobState;
use crate::writer::{Op, WriteError, WriteResult};
use crate::{Engine, EngineConfig, EngineStatus, Origin};

/// How long a test waits for something the engine does on its own thread — a job's end, a
/// publication. Start-up has its own bound ([`crate::START_UP_BOUND`]).
pub(crate) const SETTLE: Duration = Duration::from_secs(5);

/// How long a test waits for a job that writes files into a project to end (a Level 1 import).
///
/// **Declared over the 5 s rule, and why.** Each file such a job writes is hashed, written to a
/// temp file, synced to disk and renamed, with its `.meta` the same way, after a scan of the
/// project's GUIDs and — for a pack member — a read of its archive. On the workstation a run of
/// four takes well under a second. On the shared Windows CI runner file-system work runs 6–31×
/// slower ([`crate::START_UP_BOUND`]'s measurement), and a healthy four-asset import was still
/// `running` at 0.5 after 5 s (CI run 46852793255, 2026-12-02). A healthy job returns as soon as
/// it ends, so the bound only decides how long a hung one waits.
pub(crate) const FILE_JOB_BOUND: Duration = Duration::from_secs(30);

/// An engine whose profile is `root`, over a catalog `seed` filled before it started, with
/// nothing on the idle lane the test did not ask for and no model loaded.
pub(crate) fn engine_over(root: &Path, seed: impl FnOnce(&mut Catalog)) -> (Engine, EngineConfig) {
    let cfg = EngineConfig::under(root);
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        seed(&mut c);
    }
    let engine = Engine::start_with(cfg.clone(), Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    (engine, cfg)
}

/// [`engine_over`] with the profile at `<root>/profile`, so the rest of `root` is the test's own:
/// its library folders, its Unity project, its destination.
pub(crate) fn engine_in_profile(
    root: &Path,
    seed: impl FnOnce(&mut Catalog),
) -> (Engine, EngineConfig) {
    engine_over(&root.join("profile"), seed)
}

/// A crawl record of the file at `rel_path`: named by its last segment, one byte, mtime 1, no
/// content hash.
pub(crate) fn rec(rel_path: &str, media: &str) -> CrawlRecord {
    CrawlRecord {
        workspace_rel: None,
        content_hash: None,
        rel_path: rel_path.into(),
        name: rel_path.rsplit('/').next().unwrap_or(rel_path).into(),
        media_type: media.into(),
        size_bytes: 1,
        mtime: 1,
    }
}

/// A crawl record of an image at `rel_path` holding `bytes`: their length, and their BLAKE3 as
/// the content hash — what a scan of that file records.
pub(crate) fn rec_of(rel_path: &str, bytes: &[u8]) -> CrawlRecord {
    CrawlRecord {
        size_bytes: bytes.len() as i64,
        content_hash: Some(blake3::hash(bytes).to_hex().to_string()),
        ..rec(rel_path, "image")
    }
}

/// ✦ Identify all, as `identify_backlog` sends it: a job, and one whole-backlog pass on the
/// writer reporting through it. Returns when the pass has ended.
pub(crate) fn identify_all(engine: &Engine) -> Result<WriteResult, WriteError> {
    let job = engine.jobs().create(
        "identify",
        "Identify the backlog".into(),
        Origin::User,
        JobState::Queued,
        true,
    );
    engine.writer().run(Op::IdentifyBacklog { job })
}

/// **Identify** on picked assets, as `identify_asset` sends it for a caller with no job of its
/// own: each asset flagged, then one pass confined to them.
pub(crate) fn identify(engine: &Engine, asset_ids: &[i64]) -> Result<WriteResult, WriteError> {
    engine.writer().run(Op::IdentifyIds {
        asset_ids: asset_ids.to_vec(),
        set: crate::writer::IdentifySet::Named,
        job: None,
    })
}

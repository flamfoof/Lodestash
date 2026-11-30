//! P7 API gaps 4: a pack's archive before extraction — an entry's dependencies off its own Unity
//! metadata, ⇢ Add to project through the ordinary import, a sound entry's waveform, an entry's
//! recorded size and length — and the Tag Graph's asset nodes. Every engine lives in a temp dir
//! with its own config; every archive is written there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lodestash_core::catalog::{
    AssetMetrics, Catalog, CrawlRecord, PackageEntryRecord, TagAssignment,
};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError, Caller, Operations};

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;

fn engine_over(root: &Path, seed: impl FnOnce(&mut Catalog)) -> (Engine, EngineConfig) {
    let cfg = EngineConfig::under(&root.join("profile"));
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

fn g(c: char) -> String {
    c.to_string().repeat(32)
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([90, 120, 60, 255]))
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode");
    out.into_inner()
}

/// A 16-bit mono PCM WAV of `secs` seconds at 8 kHz: a ramp that peaks in its second half.
fn wav(secs: f32) -> Vec<u8> {
    let rate = 8000u32;
    let n = (rate as f32 * secs) as u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + n * 2).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(n * 2).to_le_bytes());
    for i in 0..n {
        let v = ((i as f32 / n as f32) * 20000.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// The archive "Barrel": a prefab using a model and a material (and a script from outside the
/// pack); the model's `.meta` remaps a second material; both materials paint one texture (and
/// name a shader from outside); a sound, a picture nothing uses, a sound that is not one, and a
/// sound the catalog records far over the preview's bound.
struct Barrel {
    engine: Engine,
    package_id: i64,
    archive: PathBuf,
}

const PREFAB: char = '1';
const MODEL: char = '2';
const MAT: char = '3';
const TRIM: char = '4';
const TEX: char = '5';
const HIT: char = '6';
const UNUSED: char = '7';
const NOISE: char = '8';
const HUGE: char = '9';

fn barrel(root: &Path) -> Barrel {
    let archive = root.join("Barrel.unitypackage");
    let (script, shader) = (g('e'), g('f'));
    let prefab = format!(
        "--- !u!1 &1\nGameObject:\n  m_Name: Barrel\n--- !u!23 &2\nMeshRenderer:\n  m_Materials:\n  - {{fileID: 2100000, guid: {}, type: 2}}\n--- !u!33 &3\nMeshFilter:\n  m_Mesh: {{fileID: 4300000, guid: {},\n    type: 3}}\n--- !u!114 &4\nMonoBehaviour:\n  m_Script: {{fileID: 11500000, guid: {script}, type: 3}}\n",
        g(MAT),
        g(MODEL)
    );
    let model_meta = format!(
        "fileFormatVersion: 2\nguid: {}\nModelImporter:\n  externalObjects:\n  - first:\n      type: UnityEngine:Material\n    second: {{fileID: 2100000, guid: {}, type: 2}}\n",
        g(MODEL),
        g(TRIM)
    );
    let mat = |name: &str| {
        format!(
            "Material:\n  m_Name: {name}\n  m_Shader: {{fileID: 4800000, guid: {shader}, type: 3}}\n  m_SavedProperties:\n    m_TexEnvs:\n    - _BaseMap:\n        m_Texture: {{fileID: 2800000, guid: {}, type: 3}}\n",
            g(TEX)
        )
    };
    let (main_mat, trim_mat, tex, hit) = (mat("Barrel"), mat("Barrel_Trim"), png(8, 8), wav(0.5));
    let files: Vec<(String, &str, &[u8], Option<&str>)> = vec![
        (
            g(PREFAB),
            "Assets/Barrel/Barrel.prefab",
            prefab.as_bytes(),
            None,
        ),
        (
            g(MODEL),
            "Assets/Barrel/Barrel.fbx",
            b"Kaydara FBX",
            Some(&model_meta),
        ),
        (
            g(MAT),
            "Assets/Barrel/Barrel.mat",
            main_mat.as_bytes(),
            None,
        ),
        (
            g(TRIM),
            "Assets/Barrel/Barrel_Trim.mat",
            trim_mat.as_bytes(),
            None,
        ),
        (g(TEX), "Assets/Barrel/T_Barrel.png", &tex, None),
        (g(HIT), "Assets/Barrel/Hit.wav", &hit, None),
        (g(UNUSED), "Assets/Barrel/Unused.png", &tex, None),
        (g(NOISE), "Assets/Barrel/Noise.wav", b"RIFF....WAVE", None),
        (g(HUGE), "Assets/Barrel/Huge.wav", &hit, None),
    ];
    let refs: Vec<(&str, &str, &[u8], Option<&str>)> = files
        .iter()
        .map(|(g, p, b, m)| (g.as_str(), *p, *b, *m))
        .collect();
    lodestash_ingest::unitypackage::write_package_with_meta(&archive, &refs).expect("archive");
    let entries: Vec<PackageEntryRecord> = lodestash_ingest::unitypackage::read_manifest(&archive)
        .expect("manifest")
        .into_iter()
        .map(|e| PackageEntryRecord {
            size_bytes: if e.guid == g(HUGE) {
                Some(5 * 1024 * 1024 * 1024) // what a hostile manifest might say
            } else {
                e.asset_size.map(|s| s as i64)
            },
            guid: e.guid,
            pathname: e.pathname,
            tar_offset: e.asset_offset.map(|o| o as i64),
            color_space: None,
            measure: Default::default(),
        })
        .collect();
    let mut package_id = 0;
    let (engine, _) = engine_over(root, |c| {
        let src = c
            .upsert_import_source("Packs", &root.to_string_lossy(), "folder")
            .unwrap();
        package_id = c
            .upsert_package(src, &archive.to_string_lossy(), "Barrel", None, None)
            .unwrap();
        c.record_package_entries(package_id, &entries).unwrap();
    });
    Barrel {
        engine,
        package_id,
        archive,
    }
}

fn deps(b: &Barrel, guid: char) -> Result<PackEntryDependencies, ApiError> {
    Operations::package_entry_dependencies(
        &b.engine,
        &UI,
        PackEntryArgs {
            package_id: b.package_id,
            guid: g(guid),
        },
    )
}

fn paths(entries: &[PackEntry]) -> Vec<&str> {
    entries
        .iter()
        .map(|e| e.pathname.as_deref().unwrap_or(""))
        .collect()
}

#[test]
fn an_entrys_dependencies_are_read_off_the_archives_own_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let b = barrel(dir.path());
    let before = std::fs::read(&b.archive).unwrap();
    let prefab = deps(&b, PREFAB).expect("the prefab's closure");
    assert_eq!(
        paths(&prefab.entries),
        [
            "Assets/Barrel/Barrel.fbx",
            "Assets/Barrel/Barrel.mat",
            "Assets/Barrel/Barrel_Trim.mat",
            "Assets/Barrel/T_Barrel.png"
        ],
        "the mesh and its material, the model's remapped material (its .meta), their texture"
    );
    assert_eq!(
        prefab.outside, 2,
        "the script and the shader are not in the pack"
    );
    assert!(prefab.complete);
    assert_eq!(
        prefab.entries[0].media_type.as_deref(),
        Some("model_3d"),
        "each one as the browser lists it"
    );
    // Asked again: the same answer, from the cache.
    assert_eq!(deps(&b, PREFAB).unwrap(), prefab);

    let mat = deps(&b, MAT).unwrap();
    assert_eq!(paths(&mat.entries), ["Assets/Barrel/T_Barrel.png"]);
    let tex = deps(&b, TEX).unwrap();
    assert!(
        tex.entries.is_empty() && tex.complete,
        "a texture references nothing"
    );

    let stranger = deps(&b, 'c').expect_err("not an entry");
    assert_eq!(stranger.code, codes::NOT_FOUND);
    assert_eq!(
        std::fs::read(&b.archive).unwrap(),
        before,
        "the archive is only read"
    );
    let listed = Operations::package_entries(
        &b.engine,
        &UI,
        PackEntriesArgs {
            package_id: b.package_id,
            folder: None,
            limit: None,
            offset: None,
        },
    )
    .unwrap();
    assert!(
        listed
            .entries
            .iter()
            .all(|e| !e.extracted && e.asset_id.is_none()),
        "nothing extracted, nothing minted"
    );
}

#[test]
fn dependencies_from_an_archive_replaced_since_it_was_read_are_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let b = barrel(dir.path());
    std::fs::remove_file(&b.archive).unwrap();
    lodestash_ingest::unitypackage::write_package(
        &b.archive,
        &[(&g('a'), "Assets/Other/x.mat", b"Material:")],
    )
    .unwrap();
    assert_eq!(deps(&b, PREFAB).unwrap_err().code, codes::CONFLICT);
    std::fs::remove_file(&b.archive).unwrap();
    assert_eq!(deps(&b, PREFAB).unwrap_err().code, codes::CONFLICT);
}

/// A walk cancelled part-way is partial and says so — the pass it drained was never read — and is
/// never cached: the next ask walks the whole closure, rather than being served the partial one.
#[test]
fn a_cancelled_dependency_walk_is_incomplete_and_never_cached() {
    let dir = tempfile::tempdir().unwrap();
    let b = barrel(dir.path());
    let (pkg, entries) = b.engine.pack_with_entries(b.package_id).unwrap();
    let seeds = [g(PREFAB)];
    let cut = super::entries::walk(&b.archive, &entries, &seeds, &|| true).unwrap();
    assert!(!cut.complete && cut.cancelled, "{cut:?}");
    let cut = b
        .engine
        .closure_of(&pkg, &entries, &seeds, Some(&|| true))
        .unwrap();
    assert!(!cut.complete, "{cut:?}");
    let whole = deps(&b, PREFAB).unwrap();
    assert!(
        whole.complete,
        "the cancelled walk was served from the cache"
    );
    assert_eq!(whole.entries.len(), 4);
}

/// The pack browser's archive reads — a picture's preview, a sound's waveform, an entry's
/// dependencies — are heavy work like every other archive pull (ENGINE-API §8.2): with both
/// slots taken each answers `busy` at once instead of starting another inflate. Once the slots
/// are free, each is answered.
#[test]
fn the_pack_browsers_archive_reads_take_a_heavy_work_slot() {
    use std::sync::{Arc, Barrier};
    let dir = tempfile::tempdir().unwrap();
    let b = barrel(dir.path());
    let release = Arc::new(Barrier::new(3));
    let holders: Vec<_> = (0..2)
        .map(|_| {
            let (engine, gate) = (b.engine.clone(), release.clone());
            std::thread::spawn(move || {
                engine.heavy(move || {
                    gate.wait();
                    Ok(())
                })
            })
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(5);
    while b.engine.heavy_in_flight() < 2 {
        assert!(Instant::now() < deadline, "the holders never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    let preview = || {
        Operations::package_entry_preview(
            &b.engine,
            &UI,
            PackEntryArgs {
                package_id: b.package_id,
                guid: g(TEX),
            },
        )
    };
    assert_eq!(preview().unwrap_err().code, codes::BUSY);
    assert_eq!(wave(&b, HIT, Some(32)).unwrap_err().code, codes::BUSY);
    assert_eq!(deps(&b, PREFAB).unwrap_err().code, codes::BUSY);
    release.wait();
    for h in holders {
        h.join().unwrap().unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while b.engine.heavy_in_flight() > 0 {
        assert!(Instant::now() < deadline, "the holders never finished");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(preview().is_ok());
    assert!(wave(&b, HIT, Some(32)).is_ok());
    assert!(deps(&b, PREFAB).unwrap().complete);
}

fn wave(b: &Barrel, guid: char, bars: Option<usize>) -> Result<Waveform, ApiError> {
    Operations::package_entry_waveform(
        &b.engine,
        &UI,
        PackEntryWaveformArgs {
            package_id: b.package_id,
            guid: g(guid),
            bars,
        },
    )
}

#[test]
fn a_sound_entry_has_a_waveform_before_extraction_within_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let b = barrel(dir.path());
    let before = std::fs::read(&b.archive).unwrap();
    let w = wave(&b, HIT, Some(32)).expect("a waveform");
    assert_eq!(w.peaks.len(), 32);
    assert!((w.duration_s - 0.5).abs() < 0.01, "{}", w.duration_s);
    assert_eq!(
        w.peaks.iter().copied().fold(0.0f32, f32::max),
        1.0,
        "loudest is 1"
    );
    assert!(w.peaks[0] < w.peaks[31], "the ramp rises");
    assert_eq!(wave(&b, HIT, Some(32)).unwrap(), w, "again, from the cache");
    assert_eq!(wave(&b, HIT, None).unwrap().peaks.len(), 200);

    let code = |guid, bars| wave(&b, guid, bars).unwrap_err().code;
    assert_eq!(
        code(HUGE, None),
        codes::TOO_LARGE,
        "declared 5 GiB: never opened"
    );
    assert_eq!(code(NOISE, None), codes::INVALID, "not a sound inside");
    assert_eq!(
        code(TEX, None),
        codes::NOT_FOUND,
        "a picture has no waveform"
    );
    assert_eq!(code(HIT, Some(4)), "invalid_argument");
    assert_eq!(
        std::fs::read(&b.archive).unwrap(),
        before,
        "the archive is only read"
    );
}

fn audio(b: &Barrel, guid: char) -> Result<FileAnswer, ApiError> {
    Operations::package_entry_audio(
        &b.engine,
        &UI,
        PackEntryArgs {
            package_id: b.package_id,
            guid: g(guid),
        },
    )
}

/// A sound entry is played before extraction (the pack browser's ▶): its payload's own bytes,
/// verified against the archive and cached once, served as `audio/wav`; bounded as the waveform
/// is, a heavy-work read, and the archive only read — nothing extracted, nothing minted.
#[test]
fn a_sound_entry_is_played_from_the_archive_within_bounds() {
    use std::sync::{Arc, Barrier};
    let dir = tempfile::tempdir().unwrap();
    let b = barrel(dir.path());
    let before = std::fs::read(&b.archive).unwrap();

    // Both heavy slots taken: `busy` at once, and nothing cached on the way.
    let release = Arc::new(Barrier::new(3));
    let holders: Vec<_> = (0..2)
        .map(|_| {
            let (engine, gate) = (b.engine.clone(), release.clone());
            std::thread::spawn(move || {
                engine.heavy(move || {
                    gate.wait();
                    Ok(())
                })
            })
        })
        .collect();
    let deadline = Instant::now() + Duration::from_secs(5);
    while b.engine.heavy_in_flight() < 2 {
        assert!(Instant::now() < deadline, "the holders never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(audio(&b, HIT).unwrap_err().code, codes::BUSY);
    release.wait();
    for h in holders {
        h.join().unwrap().unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while b.engine.heavy_in_flight() > 0 {
        assert!(Instant::now() < deadline, "the holders never finished");
        std::thread::sleep(Duration::from_millis(5));
    }

    let a = audio(&b, HIT).expect("the sound's bytes");
    assert_eq!(a.content_type, "audio/wav");
    assert_eq!(
        std::fs::read(&a.path).unwrap(),
        wav(0.5),
        "the payload exactly"
    );
    assert!(
        !a.path.starts_with(dir.path().join("Barrel.unitypackage")),
        "served from the preview cache"
    );
    assert_eq!(audio(&b, HIT).unwrap(), a, "again, from the cache");

    let code = |guid| audio(&b, guid).unwrap_err().code;
    assert_eq!(code(HUGE), codes::TOO_LARGE, "declared 5 GiB: never opened");
    assert_eq!(code(TEX), codes::NOT_FOUND, "a picture is not played");
    assert_eq!(code('c'), codes::NOT_FOUND, "not an entry");
    assert_eq!(
        std::fs::read(&b.archive).unwrap(),
        before,
        "the archive is only read"
    );
    let listed = Operations::package_entries(
        &b.engine,
        &UI,
        PackEntriesArgs {
            package_id: b.package_id,
            folder: None,
            limit: None,
            offset: None,
        },
    )
    .unwrap();
    assert!(
        listed
            .entries
            .iter()
            .all(|e| !e.extracted && e.asset_id.is_none()),
        "nothing extracted, nothing minted"
    );

    // A replaced archive: the recorded locator is not confirmed, and nothing is served.
    std::fs::remove_file(&b.archive).unwrap();
    lodestash_ingest::unitypackage::write_package(
        &b.archive,
        &[(&g('a'), "Assets/Other/x.wav", &wav(0.2))],
    )
    .unwrap();
    assert_eq!(code(HIT), codes::CONFLICT);
}

fn register(engine: &Engine) -> i64 {
    engine
        .register_project(
            &UI,
            RegisterProjectArgs {
                project_path: "C:/dev/Game".into(),
                unity_version: Some("6000.0.23f1".into()),
                pipeline: None,
                dest_subfolder: None,
                color: None,
            },
        )
        .expect("registered")
        .project_id
}

fn add(b: &Barrel, guids: &[char], with_dependencies: bool) -> Result<JobStatus, ApiError> {
    Operations::import_package_entries(
        &b.engine,
        &UI,
        ImportEntriesArgs {
            package_id: b.package_id,
            guids: guids.iter().map(|c| g(*c)).collect(),
            with_dependencies,
            project_id: None,
            dest_subfolder: None,
        },
    )
}

fn ended(engine: &Engine, job_id: &str) -> JobStatus {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let job = Operations::get_job_status(
            engine,
            &UI,
            JobArgs {
                job_id: job_id.into(),
            },
        )
        .unwrap();
        if matches!(job.state.as_str(), "done" | "error" | "cancelled") {
            return job;
        }
        assert!(Instant::now() < deadline, "the job never ended: {job:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn add_to_project_extracts_the_closure_and_imports_it_through_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let b = barrel(dir.path());
    let before = std::fs::read(&b.archive).unwrap();
    // No project yet: refused before anything starts.
    assert_eq!(
        add(&b, &[PREFAB], true).unwrap_err().code,
        "project_not_registered"
    );
    let project_id = register(&b.engine);
    // The plugin is polling: the import goes to its queue (Level 2, ADR-0036).
    assert!(b.engine.poll_import_queue(project_id).unwrap().is_empty());
    assert_eq!(add(&b, &['c'], true).unwrap_err().code, codes::NOT_FOUND);
    assert_eq!(add(&b, &[], true).unwrap_err().code, "invalid_argument");

    let started = add(&b, &[PREFAB], true).expect("started");
    assert_eq!(started.kind, "add_to_project");
    let job = ended(&b.engine, &started.job_id);
    assert_eq!(job.state, "done", "{job:?}");
    let done: EntriesImported = serde_json::from_value(job.result.unwrap()).unwrap();
    assert_eq!(done.project_id, project_id);
    assert_eq!((done.entries, done.extracted, done.queued), (5, 4, 4));
    assert_eq!(
        done.not_importable,
        ["Assets/Barrel/Barrel.prefab"],
        "a prefab is not an asset the import carries"
    );
    assert_eq!(
        done.not_importable_guids,
        [g(PREFAB)],
        "the same entries by GUID, in the same order — what the pack browser marks its rows by"
    );
    assert_eq!((done.outside, done.complete), (2, true));
    let import_job = done.import_job_id.expect("an import job");

    // What the plugin is handed: the four assets, extracted (minted) from the archive.
    let queued = b.engine.poll_import_queue(project_id).unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].job_id, import_job);
    let mut names: Vec<&str> = queued[0].assets.iter().map(|a| a.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Barrel", "Barrel", "Barrel_Trim", "T_Barrel"]);
    let listed: HashMap<String, PackEntry> = Operations::package_entries(
        &b.engine,
        &UI,
        PackEntriesArgs {
            package_id: b.package_id,
            folder: None,
            limit: None,
            offset: None,
        },
    )
    .unwrap()
    .entries
    .into_iter()
    .map(|e| (e.guid.clone(), e))
    .collect();
    for c in [MODEL, MAT, TRIM, TEX] {
        assert!(listed[&g(c)].extracted, "{c} extracted");
    }
    assert!(
        !listed[&g(HIT)].extracted && !listed[&g(UNUSED)].extracted,
        "only the closure"
    );

    // The plugin acks: the import is recorded as any import is — and undoable as a batch.
    let request_id = queued[0].request_id.clone();
    let acks = queued[0]
        .assets
        .iter()
        .map(|a| AckAsset {
            asset_id: a.id,
            dest_path: format!("Assets/Lodestash/{}-{}", a.name, a.id),
            unity_guid: None,
        })
        .collect();
    b.engine.ack_import(&request_id, acks).expect("acked");
    assert_eq!(ended(&b.engine, &import_job).state, "done");
    let batches = Operations::recent_imports(
        &b.engine,
        &UI,
        ImportBatchesArgs {
            project_id: Some(project_id),
            limit: None,
        },
    )
    .unwrap();
    assert_eq!(batches.batches.len(), 1);

    // Again: everything is in the project already, nothing is extracted twice.
    let again = ended(&b.engine, &add(&b, &[PREFAB], true).unwrap().job_id);
    let again: EntriesImported = serde_json::from_value(again.result.unwrap()).unwrap();
    assert_eq!(
        (
            again.extracted,
            again.queued,
            again.already_imported,
            again.import_job_id
        ),
        (0, 0, 4, None)
    );
    assert_eq!(
        std::fs::read(&b.archive).unwrap(),
        before,
        "the archive is only read"
    );
}

/// ⇢ Add to project with no plugin polling (Level 1, ADR-0036): the closure extracted into the
/// workspace is copied from there into the project and recorded; the archive is only read. A
/// project inside the library's root (the barrel's library is the whole temp dir) is refused.
#[test]
fn add_to_project_without_a_plugin_copies_the_extracted_closure() {
    let dir = tempfile::tempdir().unwrap();
    let b = barrel(dir.path());
    let elsewhere = tempfile::tempdir().unwrap();
    let run = |project: &Path| {
        std::fs::create_dir_all(project.join("Assets")).unwrap();
        b.engine
            .register_project(
                &UI,
                RegisterProjectArgs {
                    project_path: project.to_string_lossy().into(),
                    unity_version: None,
                    pipeline: None,
                    dest_subfolder: Some("Barrel".into()),
                    color: None,
                },
            )
            .expect("registered");
        let added = ended(&b.engine, &add(&b, &[PREFAB], true).unwrap().job_id);
        let added: EntriesImported = serde_json::from_value(added.result.unwrap()).unwrap();
        ended(&b.engine, &added.import_job_id.expect("an import job"))
    };
    let inside = run(&dir.path().join("Game"));
    assert_eq!(inside.state, "error", "{inside:?}");
    assert!(inside.error.unwrap().contains("library"));
    assert!(!dir.path().join("Game/Assets/Barrel").exists());

    let job = run(elsewhere.path());
    assert_eq!(job.state, "done", "{job:?}");
    let result = job.result.unwrap();
    assert_eq!(
        (&result["recorded"], &result["bridge"]),
        (&4.into(), &"copy".into())
    );
    // The model's archive entry carries its `asset.meta`: it lands beside the copy (ADR-0040).
    assert_eq!(result["guids_kept"], 1, "{result}");
    let mut names: Vec<String> = std::fs::read_dir(elsewhere.path().join("Assets/Barrel"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "Barrel.fbx",
            "Barrel.fbx.meta",
            "Barrel.mat",
            "Barrel_Trim.mat",
            "T_Barrel.png"
        ]
    );
    assert_eq!(
        std::fs::read(elsewhere.path().join("Assets/Barrel/T_Barrel.png")).unwrap(),
        png(8, 8)
    );
}

#[test]
fn add_to_project_without_dependencies_and_with_nothing_importable() {
    let dir = tempfile::tempdir().unwrap();
    let b = barrel(dir.path());
    register(&b.engine);
    let alone = ended(&b.engine, &add(&b, &[MAT], false).unwrap().job_id);
    let alone: EntriesImported = serde_json::from_value(alone.result.unwrap()).unwrap();
    assert_eq!((alone.entries, alone.extracted, alone.queued), (1, 1, 1));
    let prefab = ended(&b.engine, &add(&b, &[PREFAB], false).unwrap().job_id);
    assert_eq!(prefab.state, "error");
    assert!(prefab.error.unwrap().contains("Barrel.prefab"));
}

/// An entry's pathname with its asset's width, height and length.
type Measured<'a> = (&'a str, Option<i64>, Option<i64>, Option<i64>);

#[test]
fn an_entry_says_its_assets_recorded_size_and_length() {
    let dir = tempfile::tempdir().unwrap();
    let mut package_id = 0;
    let (engine, _) = engine_over(dir.path(), |c| {
        let src = c
            .upsert_import_source("Packs", "C:/packs", "folder")
            .unwrap();
        package_id = c
            .upsert_package(src, "C:/packs/Rocks.unitypackage", "Rocks", None, None)
            .unwrap();
        let entry = |guid: char, path: &str| PackageEntryRecord {
            guid: g(guid),
            pathname: Some(path.into()),
            tar_offset: None,
            size_bytes: Some(10),
            color_space: None,
            measure: Default::default(),
        };
        c.record_package_entries(
            package_id,
            &[
                entry('1', "Assets/Rocks/T_Rock.png"),
                entry('2', "Assets/Rocks/Crack.wav"),
                entry('3', "Assets/Rocks/T_Moss.png"),
            ],
        )
        .unwrap();
        let rec = |rel: &str, name: &str, media: &str| CrawlRecord {
            workspace_rel: None,
            content_hash: None,
            rel_path: rel.into(),
            name: name.into(),
            media_type: media.into(),
            size_bytes: 10,
            mtime: 1,
        };
        c.record_crawl(
            src,
            Some(package_id),
            &[
                rec("Rocks/T_Rock.png", "T_Rock", "texture"),
                rec("Rocks/Crack.wav", "Crack", "audio"),
            ],
        )
        .unwrap();
        for a in c.assets_for_source(src).unwrap() {
            let (guid, m) = if a.rel_path.ends_with(".png") {
                ('1', (Some(2048), Some(1024), None))
            } else {
                ('2', (None, None, Some(161_000)))
            };
            c.record_dependencies(a.asset_id, Some(&g(guid)), "uses_texture", &[])
                .unwrap();
            c.set_metrics(
                a.asset_id,
                AssetMetrics {
                    tri_count: None,
                    width_px: m.0,
                    height_px: m.1,
                    duration_ms: m.2,
                },
            )
            .unwrap();
        }
    });
    let listed = Operations::package_entries(
        &engine,
        &UI,
        PackEntriesArgs {
            package_id,
            folder: None,
            limit: None,
            offset: None,
        },
    )
    .unwrap();
    let got: Vec<Measured> = listed
        .entries
        .iter()
        .map(|e| {
            (
                e.pathname.as_deref().unwrap(),
                e.width_px,
                e.height_px,
                e.duration_ms,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("Assets/Rocks/Crack.wav", None, None, Some(161_000)),
            ("Assets/Rocks/T_Moss.png", None, None, None),
            ("Assets/Rocks/T_Rock.png", Some(2048), Some(1024), None),
        ],
        "known from the asset once measured; nothing read for the rest"
    );
}

#[test]
fn the_tag_graph_places_each_asset_with_its_type_and_its_tags() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, cfg) = engine_over(dir.path(), |c| {
        let src = c.upsert_import_source("Lib", "C:/lib", "folder").unwrap();
        let rec = |name: &str, media: &str| CrawlRecord {
            workspace_rel: None,
            content_hash: None,
            rel_path: format!("{name}.bin"),
            name: name.into(),
            media_type: media.into(),
            size_bytes: 1,
            mtime: 1,
        };
        c.record_crawl(
            src,
            None,
            &[
                rec("Rock", "model_3d"),
                rec("Moss", "texture"),
                rec("Clang", "audio"),
                rec("Bare", "image"),
            ],
        )
        .unwrap();
        let ids: HashMap<String, i64> = c
            .assets_for_source(src)
            .unwrap()
            .into_iter()
            .map(|a| (a.rel_path.trim_end_matches(".bin").to_string(), a.asset_id))
            .collect();
        let tag = |c: &mut Catalog, name: &str, tags: &[(&str, &str)]| {
            let tags: Vec<TagAssignment> = tags
                .iter()
                .map(|(ns, v)| TagAssignment::exact(ns, v))
                .collect();
            c.set_tags(ids[name], "manual", None, &tags).unwrap();
        };
        tag(
            c,
            "Rock",
            &[("material", "stone"), ("free", "mossy"), ("free", "big")],
        );
        tag(c, "Moss", &[("free", "mossy"), ("material", "stone")]);
        tag(c, "Clang", &[("free", "metal")]);
    });
    let graph = Operations::tag_graph(&engine, &UI, NoInput {}).unwrap();
    let tag_id: HashMap<&str, i64> = graph
        .tags
        .iter()
        .map(|t| (t.value.as_str(), t.id))
        .collect();
    let got: Vec<(&str, &str, Vec<i64>)> = graph
        .assets
        .iter()
        .map(|a| (a.name.as_str(), a.media_type.as_str(), a.tags.clone()))
        .collect();
    let (stone, mossy, big, metal) = (
        tag_id["stone"],
        tag_id["mossy"],
        tag_id["big"],
        tag_id["metal"],
    );
    let mut stone_mossy = vec![stone, mossy];
    stone_mossy.sort(); // both used twice: by id
    let rock: Vec<i64> = stone_mossy.iter().copied().chain([big]).collect();
    assert_eq!(
        got,
        [
            ("Rock", "model_3d", rock),
            ("Moss", "texture", stone_mossy),
            ("Clang", "audio", vec![metal]),
        ],
        "most tags first; each asset's tags most used first; an untagged asset is no node"
    );
    assert_eq!(graph.asset_count, 3);

    // The bounds, as the catalog applies them.
    let reader = Catalog::open_reader(&cfg.catalog).unwrap();
    let capped = reader.tag_graph_assets(1, 1).unwrap();
    assert_eq!(capped.len(), 1);
    assert_eq!((capped[0].name.as_str(), capped[0].tags.len()), ("Rock", 1));
}

/// The archive "Steps": pictures and a sound, recorded but never minted or extracted.
fn steps(root: &Path, files: &[(char, &str)]) -> (Engine, i64, PathBuf) {
    let archive = root.join("Steps.unitypackage");
    write_steps(&archive, files);
    let entries = manifest(&archive);
    let mut package_id = 0;
    let (engine, _) = engine_over(root, |c| {
        let src = c
            .upsert_import_source("Packs", &root.to_string_lossy(), "folder")
            .unwrap();
        package_id = c
            .upsert_package(src, &archive.to_string_lossy(), "Steps", None, None)
            .unwrap();
        c.record_package_entries(package_id, &entries).unwrap();
    });
    (engine, package_id, archive)
}

fn write_steps(archive: &Path, files: &[(char, &str)]) {
    let _ = std::fs::remove_file(archive);
    let (pic, hit) = (png(4, 4), wav(0.25));
    let owned: Vec<(String, String, &[u8])> = files
        .iter()
        .map(|(c, name)| {
            let bytes: &[u8] = if name.ends_with(".wav") { &hit } else { &pic };
            (g(*c), format!("Assets/Steps/{name}"), bytes)
        })
        .collect();
    let refs: Vec<(&str, &str, &[u8])> = owned
        .iter()
        .map(|(g, p, b)| (g.as_str(), p.as_str(), *b))
        .collect();
    lodestash_ingest::unitypackage::write_package(archive, &refs).expect("archive");
}

fn manifest(archive: &Path) -> Vec<PackageEntryRecord> {
    lodestash_ingest::unitypackage::read_manifest(archive)
        .expect("manifest")
        .into_iter()
        .map(|e| PackageEntryRecord {
            guid: e.guid,
            pathname: e.pathname,
            tar_offset: e.asset_offset.map(|o| o as i64),
            size_bytes: e.asset_size.map(|s| s as i64),
            color_space: e.meta.color_space.map(|c| c.code().to_string()),
            measure: e.measure,
        })
        .collect()
}

fn listed(engine: &Engine, package_id: i64) -> HashMap<String, PackEntry> {
    Operations::package_entries(
        engine,
        &UI,
        PackEntriesArgs {
            package_id,
            folder: None,
            limit: None,
            offset: None,
        },
    )
    .unwrap()
    .entries
    .into_iter()
    .map(|e| (e.guid.clone(), e))
    .collect()
}

/// A selective extraction leaves the rest of the pack mintable: a second selection mints and
/// extracts its own entry, a full extraction then extracts what is left, and a Sync after the
/// publisher added a file mints it (review: a pack-wide "anything extracted?" guard stopped all
/// three). A Sync also forgets the locator of an entry the archive no longer holds — the old
/// offset now lands in another entry's bytes.
#[test]
fn a_selective_extraction_leaves_the_rest_of_the_pack_mintable() {
    let dir = tempfile::tempdir().unwrap();
    let files = [
        ('a', "A.png"),
        ('b', "B.png"),
        ('c', "C.png"),
        ('d', "Step.wav"),
    ];
    let (engine, id, archive) = steps(dir.path(), &files);
    let extract = |guids: &[char]| {
        let started = Operations::extract_package_entries(
            &engine,
            &UI,
            ExtractEntriesArgs {
                package_id: id,
                guids: guids.iter().map(|c| g(*c)).collect(),
            },
        )
        .expect("started");
        ended(&engine, &started.job_id)
    };
    assert_eq!(extract(&['a']).state, "done");
    let job = extract(&['b']);
    assert_eq!(job.state, "done", "{job:?}");
    let now = listed(&engine, id);
    assert!(now[&g('a')].extracted);
    assert!(
        now[&g('b')].asset_id.is_some() && now[&g('b')].extracted,
        "the second selection was minted and extracted: {:?}",
        now[&g('b')]
    );
    assert!(now[&g('c')].asset_id.is_none(), "nothing else selected");

    let full = Operations::unpack_package(&engine, &UI, UnpackArgs { package_id: id }).unwrap();
    let job = ended(&engine, &full.job_id);
    assert_eq!(job.state, "done", "{job:?}");
    let now = listed(&engine, id);
    for c in ['a', 'b', 'c', 'd'] {
        assert!(
            now[&g(c)].asset_id.is_some() && now[&g(c)].extracted,
            "{c} after the full extraction: {:?}",
            now[&g(c)]
        );
    }

    // The publisher re-exports: C is gone, E is new, everything else moves.
    write_steps(
        &archive,
        &[
            ('e', "E.png"),
            ('a', "A.png"),
            ('b', "B.png"),
            ('d', "Step.wav"),
        ],
    );
    let synced = Operations::sync_package(&engine, &UI, PackageArgs { package_id: id }).unwrap();
    let job = ended(&engine, &synced.job_id);
    assert_eq!(job.state, "done", "{job:?}");
    let said: PackSynced = serde_json::from_value(job.result.unwrap()).unwrap();
    assert_eq!((said.entries, said.added, said.gone), (4, 1, 1), "{said:?}");
    let reader =
        Catalog::open_reader(&EngineConfig::under(&dir.path().join("profile")).catalog).unwrap();
    let c = reader.package_entry_locator(id, &g('c')).unwrap().unwrap();
    assert_eq!(
        (c.tar_offset, c.size_bytes),
        (None, None),
        "a gone entry keeps its row, not its locator"
    );
    assert!(listed(&engine, id)[&g('e')].asset_id.is_some(), "E minted");
}

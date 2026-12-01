//! R22: Export to folder never replaces anything already in the folder
//! (`docs/superpowers/plans/2026-12-01-r22-export-no-overwrite.md`). A taken name gives the copy the
//! next free one, as a Level 1 import does; the history records the name actually used and what was
//! written there, so undo removes exactly that file, to the engine's recycle bin. Every engine lives
//! in a temp dir with its own config and a folder recycle bin (`EngineConfig::under`); every file
//! is written there.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lodestash_core::catalog::{Catalog, CrawlRecord};
use lodestash_protocol::dto::*;
use lodestash_protocol::{Caller, Operations};

use crate::appraise::Models;
use crate::{Engine, EngineConfig, EngineStatus};

const UI: Caller = Caller::Ui;
const SETTLE: Duration = Duration::from_secs(5);

fn rec(rel: &str, bytes: &[u8]) -> CrawlRecord {
    CrawlRecord {
        rel_path: rel.into(),
        name: rel.rsplit('/').next().unwrap().into(),
        media_type: "image".into(),
        size_bytes: bytes.len() as i64,
        mtime: 1,
        workspace_rel: None,
        content_hash: Some(blake3::hash(bytes).to_hex().to_string()),
    }
}

/// A library at `<root>/lib` holding `files` (relative path, bytes), cataloged; the engine and each
/// file's asset id, in the order given.
fn library(root: &Path, files: &[(&str, &[u8])]) -> (Engine, Vec<i64>) {
    let cfg = EngineConfig::under(&root.join("profile"));
    cfg.open_config()
        .update(|c| {
            c.auto_identify = false;
            c.watch_sources = false;
        })
        .expect("seed the config");
    let lib = root.join("lib");
    for (rel, bytes) in files {
        let at = lib.join(rel);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, bytes).unwrap();
    }
    let ids = {
        let mut c = Catalog::open(&cfg.catalog).expect("catalog");
        c.seed_media_types().expect("media types");
        let src = c
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        let records: Vec<CrawlRecord> = files.iter().map(|(r, b)| rec(r, b)).collect();
        c.record_crawl(src, None, &records).unwrap();
        let assets = c.assets_for_source(src).unwrap();
        files
            .iter()
            .map(|(rel, _)| {
                assets
                    .iter()
                    .find(|a| a.rel_path == *rel)
                    .expect("cataloged")
                    .asset_id
            })
            .collect()
    };
    let engine = Engine::start_with(cfg, Models::fixed(None, None));
    assert_eq!(
        engine.wait_settled(crate::START_UP_BOUND),
        EngineStatus::Ready
    );
    (engine, ids)
}

fn export(engine: &Engine, ids: &[i64], dest: &Path) -> crate::ops::ExportReport {
    engine
        .export_now(ExportArgs {
            asset_ids: ids.to_vec(),
            dest_path: dest.to_string_lossy().into(),
            with_dependencies: false,
        })
        .expect("export")
}

/// What is in `dir`, by name, sorted — temp files included, so one left behind shows.
fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// What the engine's folder recycle bin holds, by original name (`FolderBin` prefixes a uuid).
fn binned(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = listing(&root.join("profile").join("recycle-bin"))
        .into_iter()
        .map(|n| n.split_once('-').map(|(_, r)| r.to_string()).unwrap_or(n))
        .collect();
    names.sort();
    names
}

fn history(engine: &Engine) -> ExportBatches {
    Operations::recent_exports(engine, &UI, BatchesArgs { limit: Some(1) }).expect("the history")
}

fn undo_last_export(engine: &Engine) -> UndoneBatch {
    let batch_id = history(engine).batches[0].batch_id.clone();
    Operations::undo_export(engine, &UI, BatchArgs { batch_id }).expect("undo")
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A name already in the folder gives the copy the next free one; the file that was there keeps
/// its bytes, and no temp file is left behind.
#[test]
fn a_taken_name_gets_the_next_free_one_and_the_file_there_keeps_its_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ids) = library(dir.path(), &[("Rock.png", b"library rock")]);
    let dest = dir.path().join("out");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("Rock.png"), "my own rock").unwrap();

    let report = export(&engine, &ids, &dest);
    assert_eq!((report.written, report.renamed), (1, 1));
    assert_eq!(read(dest.join("Rock.png")), "my own rock");
    assert_eq!(read(dest.join("Rock 1.png")), "library rock");
    assert_eq!(
        listing(&dest),
        ["Rock 1.png", "Rock.png"],
        "no temp file left"
    );

    // The job's answer says it too (ENGINE-API §2 `ExportResult.renamed`).
    let said = report.to_json(false);
    let typed: ExportResult = serde_json::from_value(said).expect("the result's shape");
    assert_eq!(typed.renamed, 1);
}

/// Two picks asking for one name in one run get two names; both are recorded under the name each
/// was written to, so undo finds both.
#[test]
fn two_picks_with_one_name_in_one_run_get_distinct_names() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ids) = library(
        dir.path(),
        &[("a/Rock.png", b"rock a"), ("b/Rock.png", b"rock b")],
    );
    let dest = dir.path().join("out");

    let report = export(&engine, &ids, &dest);
    assert_eq!((report.written, report.renamed), (2, 1));
    assert_eq!(listing(&dest), ["Rock 1.png", "Rock.png"]);
    let mut got = vec![read(dest.join("Rock.png")), read(dest.join("Rock 1.png"))];
    got.sort();
    assert_eq!(
        got,
        ["rock a", "rock b"],
        "each pick's own bytes, neither lost"
    );

    let undone = undo_last_export(&engine);
    assert_eq!(undone.changed, 2);
    assert!(listing(&dest).is_empty());
    assert_eq!(binned(dir.path()), ["Rock 1.png", "Rock.png"]);
}

/// Undo removes exactly what the export wrote — under the names it actually used — to the recycle
/// bin; the person's file that took the name first stays where it is.
#[test]
fn undo_removes_only_what_the_export_wrote_to_the_bin() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ids) = library(
        dir.path(),
        &[("Rock.png", b"library rock"), ("Moss.png", b"library moss")],
    );
    let dest = dir.path().join("out");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("Rock.png"), "my own rock").unwrap();

    let report = export(&engine, &ids, &dest);
    assert_eq!((report.written, report.renamed), (2, 1));
    assert_eq!(history(&engine).batches[0].files, 2);

    let undone = undo_last_export(&engine);
    assert_eq!(
        (undone.changed, undone.kept_changed, undone.failed),
        (2, 0, 0)
    );
    assert_eq!(listing(&dest), ["Rock.png"]);
    assert_eq!(read(dest.join("Rock.png")), "my own rock");
    assert_eq!(binned(dir.path()), ["Moss.png", "Rock 1.png"]);
}

/// A link at the destination name — a hard link to a file elsewhere (whose bytes a write over it
/// would change), a directory link, and a file symlink where this system lets a test make one — is
/// never written through, nor replaced: the copy takes the next free name. Undo leaves the links.
#[test]
fn a_link_at_the_destination_name_is_never_written_through() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ids) = library(
        dir.path(),
        &[
            ("Rock.png", b"library rock"),
            ("Moss.png", b"library moss"),
            ("Leaf.png", b"library leaf"),
        ],
    );
    let elsewhere = dir.path().join("elsewhere");
    fs::create_dir_all(elsewhere.join("folder")).unwrap();
    fs::write(elsewhere.join("precious.png"), "precious").unwrap();
    fs::write(elsewhere.join("leaf.png"), "their leaf").unwrap();
    let dest = dir.path().join("out");
    fs::create_dir_all(&dest).unwrap();
    fs::hard_link(elsewhere.join("precious.png"), dest.join("Rock.png")).unwrap();
    dir_link(&dest.join("Moss.png"), &elsewhere.join("folder"));
    let symlinked = file_link(&dest.join("Leaf.png"), &elsewhere.join("leaf.png"));

    let report = export(&engine, &ids, &dest);
    assert_eq!(report.written, 3);
    assert_eq!(report.renamed, if symlinked { 3 } else { 2 });
    assert_eq!(read(elsewhere.join("precious.png")), "precious");
    assert_eq!(
        read(dest.join("Rock.png")),
        "precious",
        "the hard link stands"
    );
    assert!(listing(&elsewhere.join("folder")).is_empty());
    assert_eq!(read(elsewhere.join("leaf.png")), "their leaf");
    assert_eq!(read(dest.join("Rock 1.png")), "library rock");
    assert_eq!(read(dest.join("Moss 1.png")), "library moss");

    let undone = undo_last_export(&engine);
    assert_eq!(undone.changed, 3);
    let mut want = vec!["Moss 1.png", "Rock 1.png"];
    want.push(if symlinked { "Leaf 1.png" } else { "Leaf.png" });
    want.sort();
    assert_eq!(binned(dir.path()), want);
    assert_eq!(read(elsewhere.join("precious.png")), "precious");
    assert!(fs::symlink_metadata(dest.join("Moss.png")).is_ok());
}

/// An agent's export, once approved, follows the same rule: the next free name, the file there
/// untouched, and the count in the job's result.
#[test]
fn an_agents_export_takes_the_next_free_name_too() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ids) = library(dir.path(), &[("Rock.png", b"library rock")]);
    let dest = dir.path().join("out");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("Rock.png"), "my own rock").unwrap();

    let parked = Operations::export_asset(
        &engine,
        &Caller::Agent,
        ExportArgs {
            asset_ids: ids,
            dest_path: dest.to_string_lossy().into(),
            with_dependencies: false,
        },
    )
    .expect("parked");
    assert_eq!(parked.state, "awaiting_approval");
    engine.approve_job(&parked.job_id);
    let deadline = Instant::now() + SETTLE;
    let job = loop {
        let job = engine
            .jobs()
            .get(&parked.job_id)
            .expect("the job")
            .to_wire();
        if job["state"] == "done" || job["state"] == "error" {
            break job;
        }
        assert!(Instant::now() < deadline, "never settled: {job}");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["result"]["renamed"], 1);
    assert_eq!(job["result"]["written"], 1);
    assert_eq!(read(dest.join("Rock.png")), "my own rock");
    assert_eq!(read(dest.join("Rock 1.png")), "library rock");
}

/// A directory link at `link` to `target`: a junction on Windows, a symlink elsewhere.
fn dir_link(link: &Path, target: &Path) {
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("mklink runs");
        assert!(made.status.success(), "junction: {made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).expect("symlink");
}

/// A file symlink at `link` to `target`, where the system allows a test one (Windows asks for
/// Developer Mode or the privilege): whether it was made.
fn file_link(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(target, link);
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link);
    made.is_ok()
}

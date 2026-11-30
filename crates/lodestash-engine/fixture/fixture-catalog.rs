//! Build the **fixture catalog** the web gate runs the app on (v2 plan P6 Task 6.8).
//!
//! `cargo run -p lodestash-engine --bin fixture-catalog -- <dir>`
//!
//! `<dir>` must be empty or absent — this never opens a catalog that already exists, so it cannot
//! be pointed at a real one. It writes `<dir>/catalog.db`, `<dir>/config/config.json` and the
//! library folders, then prints one line of JSON: the environment `lodestash-desktop --serve`
//! needs to run on it (`LODESTASH_CATALOG`, `LODESTASH_CONFIG_DIR`, `LODESTASH_CACHE_DIR`,
//! `LODESTASH_ENGINE_JSON`, `LODESTASH_NO_PREVIEW_DRAIN`).
//!
//! **What is in it.** The 19 assets the design prototype draws — the same names, types, packs,
//! libraries, statuses, tags, sizes and metrics as `web/src/fixtures/library.ts`, which the
//! fixture gallery renders — so the app on real data can be measured against the same contract.
//! Also its two collections, three traits, the active project `MyRPG` with three imports, and one
//! exact-duplicate pair. Each pack's publisher is its library's name (the four the prototype's
//! Packages screen groups by); each has a real `.unitypackage` in its library folder — its assets'
//! bytes under their GUIDs and a `package.json` stating `1.<n>.0` — with its locators recorded and
//! the pack marked unpacked, so it reads as present and **↻ Sync** / Extract have an archive to
//! read. A ninth pack, `Stone Cliffs` (Synty), holds **no asset**: its archive is written and its
//! entries recorded, never extracted, so the pack browser can drive a real first extraction (it
//! mints that entry's asset — the 20th — so a run that does it measures the 19 first). The config
//! saves **no cloud endpoint**, so Settings' **Test** never leaves the machine.
//!
//! **`--loose-files`** adds a fifth library, `Loose files`, holding two assets that are files of
//! their own in a library folder (`Pebble_Loose.png`, `Chime_Loose.wav`) — the 19 are all inside
//! packs, and an asset inside a pack cannot be deleted (ADR-0027), so without these the app gate
//! has nothing to drive **Delete** on. They are opt-in so that the default fixture stays exactly
//! the 19 assets the contract measures: counts, facets and the first page are unchanged unless
//! the flag is given. With it, the printed JSON also carries `loose: [{id, name, path}]`, and a
//! deleted file lands in `<dir>/config/recycle-bin`.
//!
//! **`--missing-file`** adds a library, `Moved files`, holding one asset whose file a scan could
//! not find (`Ember.png`, flagged missing; its bytes now at `Moved/Ember.png`, other bytes at
//! `Ember_edited.png`) — so the app gate can drive a relink (UI-SPEC §11.1 "Missing files"). A
//! missing file is not drawn in the Library, so the 19 are unchanged; the printed JSON carries
//! `missing: {id, name, library, was, moved_to, edited}`.
//!
//! **`--duplicates`** adds the prototype's other packs' copies (`dupExtras`): another
//! `Sword_Iron_02` and `rock_pickup_01` (the same bytes), and `Grass_Ground_D` and
//! `grass_tile_02_old` (grass_tile_02's picture in other bytes, by perceptual hash) — so the
//! duplicate review holds the prototype's four groups, one of three members. They are assets
//! beyond the 19, so they are opt-in like the loose files; the printed JSON carries
//! `copies: [{id, name}]`.
//!
//! **`--lone-sound`** encodes `ambience_cave_loop` under a model of its own (`fixture-lone`), as
//! the first asset a newly installed model has re-encoded is while every other still carries the
//! old model's vector: Find similar ranks within one model's vectors, so it is encoded and nothing
//! is near it (UI-SPEC §2 item 8, *Nothing close in your hoard*; state `similar+none`). The 19 and
//! their statuses are unchanged, but the default fixture's sounds would lose a neighbour, so it is
//! opt-in; the printed JSON carries `lone: {id, name}`.
//!
//! **`--empty`** builds a first run instead: no library, no asset, no project, the first-run
//! panel left on (UI-SPEC §1), and `<dir>/first-library` holding two files for it to add. The
//! printed JSON carries `first_library`. It takes no other flag.
//!
//! **What is deliberately different from `library.ts`:**
//! - *Linked files.* A resolved link points at a catalogued asset, so only the prototype's
//!   cross-pack links (three) and its missing ones (seven) are here. Its in-pack materials and
//!   textures would be assets beyond the 19, and are left out.
//! - *Files.* Sizes and metrics are what the prototype states; the files themselves are tiny
//!   stand-ins (a flat-colour PNG, a short PCM WAV — also under the one `.ogg` name, no Vorbis
//!   encoder being in the tree — and placeholder bytes for a model). Nothing re-measures them:
//!   every backfill flag is cleared and the config turns auto-identify and watching off.
//! - *Thumbnails.* A model's stored preview is a flat tint, as the gallery's placeholder is.

use std::path::{Path, PathBuf};

// Some of it is only for the tests below and the engine's (`src/tests_read_sql.rs`).
#[allow(dead_code)]
mod catalog;
use catalog::*;

/// The environment `lodestash-desktop --serve` runs the fixture with.
fn env_for(root: &Path) -> serde_json::Value {
    let cfg = layout(root);
    let s = |p: PathBuf| p.to_string_lossy().into_owned();
    serde_json::json!({
        "LODESTASH_CATALOG": s(cfg.catalog),
        "LODESTASH_CONFIG_DIR": s(cfg.config_dir),
        "LODESTASH_CACHE_DIR": s(cfg.cache_dir),
        "LODESTASH_ENGINE_JSON": s(root.join("engine.json")),
        // The stand-in model files are not meshes: nothing should try to trace them.
        "LODESTASH_NO_PREVIEW_DRAIN": "1",
    })
}

const USAGE: &str = "usage: fixture-catalog <empty dir> [--loose-files] [--missing-file] [--duplicates] [--lone-sound] | <empty dir> --empty";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let (loose_files, missing_file, duplicates, lone_sound, empty) = (
        flag("--loose-files"),
        flag("--missing-file"),
        flag("--duplicates"),
        flag("--lone-sound"),
        flag("--empty"),
    );
    let dirs: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let unknown = args.iter().any(|a| {
        a.starts_with("--")
            && ![
                "--loose-files",
                "--missing-file",
                "--duplicates",
                "--lone-sound",
                "--empty",
            ]
            .contains(&a.as_str())
    });
    let [dir] = dirs[..] else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    if unknown || (empty && (loose_files || missing_file || duplicates || lone_sound)) {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    let root = PathBuf::from(dir);
    if empty {
        match build_empty(&root) {
            Ok((_, first)) => println!(
                "{}",
                serde_json::json!({
                    "assets": 0,
                    "env": env_for(&root),
                    "first_library": first.to_string_lossy(),
                })
            ),
            Err(e) => {
                eprintln!("fixture-catalog: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    match build_all(&root, loose_files, missing_file, duplicates, lone_sound) {
        Ok(built) => {
            let mut out = serde_json::json!({
                "assets": built.ids.len() + built.loose.len() + built.copies.len(),
                "env": env_for(&root),
            });
            if loose_files {
                out["loose"] = built
                    .loose
                    .iter()
                    .map(|(id, name, path)| {
                        serde_json::json!({ "id": id, "name": name, "path": path.to_string_lossy() })
                    })
                    .collect();
            }
            if duplicates {
                out["copies"] = built
                    .copies
                    .iter()
                    .map(|(id, name)| serde_json::json!({ "id": id, "name": name }))
                    .collect();
            }
            if lone_sound {
                out["lone"] =
                    serde_json::json!({ "id": built.ids[LONE_SOUND], "name": LONE_SOUND });
            }
            if let Some(m) = &built.missing {
                let s = |p: &Path| p.to_string_lossy().into_owned();
                out["missing"] = serde_json::json!({
                    "id": m.asset_id,
                    "name": m.name,
                    "library": s(&m.library),
                    "was": s(&m.was),
                    "moved_to": s(&m.moved_to),
                    "edited": s(&m.edited),
                });
            }
            println!("{out}");
        }
        Err(e) => {
            eprintln!("fixture-catalog: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use lodestash_engine::appraise::Models;
    use lodestash_engine::protocol::{dto, Caller, Operations};
    use lodestash_engine::{Engine, EngineStatus};

    use super::*;

    /// How many assets the library holds, as `library_counts` says.
    fn total(engine: &Engine) -> usize {
        engine
            .library_counts(&Caller::Ui, dto::NoInput {})
            .expect("counts")
            .total
    }

    /// The engine serves what the prototype draws, and an idle turn leaves it as built.
    #[test]
    fn the_engine_reads_the_prototypes_library_and_leaves_it_alone() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build(dir.path()).expect("build");
        assert_eq!(built.ids.len(), 19);

        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        let check = |when: &str| {
            let s = engine
                .library_counts(&Caller::Ui, dto::NoInput {})
                .expect("counts");
            assert_eq!(
                (s.total, s.unidentified, s.identified, s.confirmed),
                (19, 5, 9, 5),
                "{when}"
            );
            assert_eq!(s.duplicate_groups, 1, "{when}");
            let libraries: Vec<(String, usize)> = s
                .libraries
                .iter()
                .map(|l| (l.name.clone(), l.count))
                .collect();
            assert_eq!(
                libraries,
                // The engine lists libraries by name.
                [
                    ("Asset Store".to_string(), 8),
                    ("Human3".to_string(), 2),
                    ("Humble".to_string(), 6),
                    ("Synty".to_string(), 3)
                ],
                "{when}"
            );
        };
        check("as built");
        // The backfills find nothing to measure, trace or scan, and promote nothing. The idle
        // lane ticks on its own; 1.5 s (declared) is several of its turns.
        std::thread::sleep(Duration::from_millis(1500));
        check("after the idle lane has run");

        let cat =
            lodestash_core::catalog::Catalog::open_reader(&built.cfg.catalog).expect("reader");
        let beaver = built.ids["Beaver_LowPoly"];
        let row = &cat.asset_summaries_with_trash(&[beaver]).expect("summary")[0];
        assert_eq!(row.status, "confirmed");
        assert_eq!(row.size_bytes, mb(4.1));
        assert_eq!(row.metrics.tri_count, Some(1248));
        assert_eq!(cat.asset_tag_rows(beaver).expect("tags").len(), 4);
        // The stat block's other rows, served as the prototype draws them — the idle lane above
        // did not re-measure them from the placeholder files.
        let stats = |name: &str| {
            engine
                .asset_detail(
                    &Caller::Ui,
                    dto::AssetArgs {
                        id: built.ids[name],
                    },
                )
                .expect("detail")
                .summary
                .stats
        };
        let b = stats("Beaver_LowPoly");
        assert_eq!((b.materials, b.bones), (Some(2), Some(0)), "Rig: none");
        assert_eq!(stats("Rock_Mossy_03").bones, None, "no Rig row: unknown");
        let normal = stats("cliff_rock_normal");
        assert_eq!(
            (
                normal.pixel_format.as_deref(),
                normal.color_space.as_deref()
            ),
            (Some("rgb8"), Some("linear"))
        );
        assert_eq!(
            stats("bark_oak_albedo").color_space.as_deref(),
            Some("srgb")
        );
        assert_eq!(stats("rock_pickup_01").sample_rate_hz, Some(44_100));
        let cart = cat.related_assets(built.ids["Cart_Wooden"]).expect("links");
        assert_eq!(
            cart.iter()
                .filter(|l| l.outbound)
                .map(|l| l.state.as_str())
                .collect::<Vec<_>>()
                .len(),
            2
        );
        assert!(cart.iter().any(|l| l.state == "missing"));
        assert!(cart
            .iter()
            .any(|l| l.asset_id == Some(built.ids["bark_oak_albedo"])));
    }

    /// The packs group under their libraries' names as publishers, each has a real archive that
    /// Sync can re-read without adding or losing anything, and no cloud endpoint is saved — so
    /// the app gate can press **Test** knowing nothing leaves the machine.
    #[test]
    fn the_packs_have_publishers_and_archives_and_no_endpoint_is_saved() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build(dir.path()).expect("build");
        assert_eq!(
            built.cfg.open_config().read(|c| c.api_base_url.clone()),
            "",
            "Test has nowhere to send"
        );
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        let overview = engine
            .package_overview(&Caller::Ui, dto::NoInput {})
            .expect("overview");
        let mut publishers: Vec<&str> = overview
            .packages
            .iter()
            .map(|p| p.publisher.as_str())
            .collect();
        publishers.dedup();
        publishers.sort();
        publishers.dedup();
        assert_eq!(publishers, ["Asset Store", "Human3", "Humble", "Synty"]);
        assert_eq!(
            overview.packages.len(),
            PACKS.len() + 1,
            "and the sealed one"
        );
        for p in &overview.packages {
            assert!(p.archive_present, "{}: its archive is written", p.name);
            assert_eq!(
                p.extracted,
                p.name != SEALED_PACK.0,
                "{}: its assets are files already — but for the sealed pack's",
                p.name
            );
            assert!(p.version.as_deref().is_some_and(|v| v.starts_with("1.")));
        }
        assert_eq!(
            overview.packages.iter().map(|p| p.count).sum::<usize>(),
            19,
            "the archives add no assets"
        );

        // Sync re-reads one: its entries are the archive's, and nothing is added or lost.
        let forest = overview
            .packages
            .iter()
            .find(|p| p.name == "Forest Pack")
            .expect("forest");
        let archive = std::path::PathBuf::from(&forest.package_path);
        let before = std::fs::read(&archive).expect("archive");
        let job = engine
            .sync_package(
                &Caller::Ui,
                dto::PackageArgs {
                    package_id: forest.id,
                },
            )
            .expect("sync");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let done = loop {
            let j = engine.jobs().get(&job.job_id).expect("job").to_wire();
            if j["state"] != "running" && j["state"] != "queued" {
                break j;
            }
            assert!(std::time::Instant::now() < deadline, "sync did not end");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(done["state"], "done", "{done}");
        assert_eq!(done["result"]["added"], 0, "{done}");
        assert_eq!(done["result"]["gone"], 0, "{done}");
        assert_eq!(
            done["result"]["entries"].as_u64(),
            Some(forest.count as u64 + 1),
            "its assets and its package.json"
        );
        assert_eq!(std::fs::read(&archive).expect("archive"), before);
        assert_eq!(total(&engine), 19);
    }

    /// The sealed pack: its entries are recorded and none is extracted or an asset, so a pick of
    /// one is a real first extraction — the entry's asset is minted, its bytes land in the
    /// workspace, and the archive is only read. The 19 are as built until then.
    #[test]
    fn the_sealed_packs_first_extraction_is_real() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build(dir.path()).expect("build");
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        let sealed = engine
            .package_overview(&Caller::Ui, dto::NoInput {})
            .expect("overview")
            .packages
            .into_iter()
            .find(|p| p.name == SEALED_PACK.0)
            .expect("the sealed pack");
        assert_eq!((sealed.count, sealed.extracted), (0, false));
        assert_eq!(sealed.publisher, LIBRARIES[SEALED_PACK.1].0);
        let entries = |engine: &Engine| {
            engine
                .package_entries(
                    &Caller::Ui,
                    dto::PackEntriesArgs {
                        package_id: sealed.id,
                        folder: None,
                        limit: None,
                        offset: None,
                    },
                )
                .expect("entries")
        };
        let before = entries(&engine);
        assert_eq!(
            before.total,
            SEALED_ENTRIES.len() + 1,
            "and its package.json"
        );
        assert!(before
            .entries
            .iter()
            .all(|e| !e.extracted && e.asset_id.is_none()));
        let texture = before
            .entries
            .iter()
            .find(|e| e.pathname.as_deref() == Some("Assets/Stone Cliffs/T_Cliff_Albedo.png"))
            .expect("the texture entry");
        assert_eq!(texture.media_type.as_deref(), Some("image"));
        assert_eq!(total(&engine), 19);

        let archive = std::path::PathBuf::from(&sealed.package_path);
        let bytes = std::fs::read(&archive).expect("archive");
        let job = engine
            .extract_package_entries(
                &Caller::Ui,
                dto::ExtractEntriesArgs {
                    package_id: sealed.id,
                    guids: vec![texture.guid.clone()],
                },
            )
            .expect("extract");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let j = engine
                .get_job_status(
                    &Caller::Ui,
                    dto::JobArgs {
                        job_id: job.job_id.clone(),
                    },
                )
                .expect("job");
            if !matches!(j.state.as_str(), "queued" | "running") {
                assert_eq!(j.state, "done", "{j:?}");
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the extraction did not end"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        // The writer materializes after the worker reports: wait for the entry to say so.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let after = loop {
            let after = entries(&engine);
            let e = after
                .entries
                .iter()
                .find(|e| e.guid == texture.guid)
                .cloned();
            if e.as_ref().is_some_and(|e| e.extracted) {
                break e.expect("the entry");
            }
            assert!(
                std::time::Instant::now() < deadline,
                "never extracted: {e:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(after.asset_id.is_some(), "its asset was minted");
        assert_eq!(after.media_type.as_deref(), Some("image"));
        assert_eq!(
            std::fs::read(&archive).expect("archive"),
            bytes,
            "only read"
        );
        assert_eq!(
            entries(&engine)
                .entries
                .iter()
                .filter(|e| e.extracted)
                .count(),
            1,
            "only the one picked"
        );
    }

    /// `--missing-file`: the 19 as they were, and one asset whose file is missing — drawn as
    /// unreachable (`AssetSummary.unreachable`), listed by `missing_files`, judged and relinked to
    /// where its bytes went.
    #[test]
    fn with_a_missing_file_the_asset_is_relinked_to_its_bytes_and_the_19_are_unchanged() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build_with_extras(dir.path(), false, true).expect("build");
        let m = built.missing.as_ref().expect("the missing asset");
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        assert_eq!(total(&engine), 20, "a missing file is drawn, unreachable");
        let unreachable = |engine: &Engine| {
            engine
                .query_assets(
                    &Caller::Ui,
                    dto::QueryAssetsArgs {
                        limit: Some(100),
                        ..Default::default()
                    },
                )
                .expect("query")
                .assets
                .into_iter()
                .find(|a| a.id == m.asset_id)
                .expect("listed")
                .unreachable
        };
        let why = unreachable(&engine).expect("it says why");
        assert_eq!(
            (why.why.as_str(), why.library.as_str()),
            ("missing", "Moved files")
        );
        assert_eq!(std::path::PathBuf::from(&why.path), m.was);
        let sources = engine
            .list_sources(&Caller::Ui, dto::NoInput {})
            .expect("sources");
        let moved = sources
            .sources
            .iter()
            .find(|s| s.name == "Moved files")
            .expect("its library");
        assert_eq!(moved.missing, 1);
        let ask = |path: &Path| {
            engine
                .relink_asset_preview(
                    &Caller::Ui,
                    dto::AssetRelinkArgs {
                        asset_id: m.asset_id,
                        path: path.to_string_lossy().into_owned(),
                    },
                )
                .expect("verdict")
                .verdict
        };
        assert_eq!(ask(&m.edited), "different");
        assert_eq!(ask(m.moved_to.parent().unwrap()), "same");
        engine
            .relink_asset(
                &Caller::Ui,
                dto::AssetRelinkArgs {
                    asset_id: m.asset_id,
                    path: m.moved_to.to_string_lossy().into_owned(),
                },
            )
            .expect("relink");
        assert_eq!(total(&engine), 20, "the same asset");
        assert_eq!(unreachable(&engine), None, "reachable again");
        assert!(!m.was.exists() && m.moved_to.exists() && m.edited.exists());
    }

    /// `--empty`: a first run — no library, the panel on, and a folder to add.
    #[test]
    fn empty_is_a_first_run_with_a_folder_to_add() {
        let dir = tempfile::tempdir().expect("tmp");
        let (cfg, first) = build_empty(dir.path()).expect("build");
        let engine = Engine::start_with(cfg, Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        assert_eq!(total(&engine), 0);
        assert!(engine
            .list_sources(&Caller::Ui, dto::NoInput {})
            .expect("sources")
            .sources
            .is_empty());
        let settings = engine
            .get_settings(&Caller::Ui, dto::NoInput {})
            .expect("settings");
        assert!(!settings.library.skip_onboarding && !settings.identify.auto_identify);
        assert_eq!(std::fs::read_dir(&first).expect("folder").count(), 2);
        assert!(build_empty(dir.path()).is_err(), "never over a catalog");
    }

    /// `--loose-files`: two assets with files of their own, so Delete can be driven end to end
    /// — into the fixture's own folder bin, never the system's. The 19 are untouched by it.
    #[test]
    fn with_loose_files_delete_runs_end_to_end_into_the_fixtures_bin() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build_with(dir.path(), true).expect("build");
        assert_eq!((built.ids.len(), built.loose.len()), (19, 2));
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        {
            let s = engine
                .library_counts(&Caller::Ui, dto::NoInput {})
                .expect("counts");
            assert_eq!(s.total, 21);
            assert_eq!(
                s.duplicate_groups, 1,
                "the loose files are nobody's duplicate"
            );
        }

        let (id, _, path) = &built.loose[0];
        let detail = engine
            .asset_detail(&Caller::Ui, dto::AssetArgs { id: *id })
            .expect("detail");
        assert!(!detail.summary.in_pack);
        assert_eq!(detail.summary.delete_blocked, None, "Delete is offered");
        let shown = detail.abs_path.expect("a file of its own");
        assert_eq!(shown, path.to_string_lossy());

        let answer = engine
            .delete_asset_files(
                &Caller::Ui,
                dto::DeleteFilesArgs {
                    asset_ids: vec![*id],
                    confirmed_paths: vec![shown],
                },
            )
            .expect("delete");
        assert_eq!(answer.outcomes[0].result, "deleted", "{answer:?}");
        assert!(!path.exists(), "the file left its library folder");
        let bin = built.cfg.config_dir.join("recycle-bin");
        let binned = std::fs::read_dir(&bin).expect("the fixture's bin").count();
        assert_eq!(binned, 1, "it is in {}", bin.display());
        // A pack asset is still refused, with the reason.
        let beaver = built.ids["Beaver_LowPoly"];
        let packed = engine
            .asset_detail(&Caller::Ui, dto::AssetArgs { id: beaver })
            .expect("detail");
        assert!(packed.summary.delete_blocked.is_some());
    }

    /// The failed-assets filter always has one to find, and the project was set up in one write
    /// with its colour and destination; its import run is found by project.
    #[test]
    fn one_asset_has_a_failed_stage_and_the_project_is_set_up() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build(dir.path()).expect("build");
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        let failed = engine
            .query_assets(
                &Caller::Ui,
                dto::QueryAssetsArgs {
                    failed: Some(true),
                    ..Default::default()
                },
            )
            .expect("query");
        let names: Vec<&str> = failed.assets.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, [FAILED]);

        let projects = engine
            .list_projects(&Caller::Ui, dto::NoInput {})
            .expect("projects");
        let p = &projects.projects[0];
        assert_eq!(p.color.as_deref(), Some(PROJECT_COLOR));
        assert_eq!(p.dest_subfolder.as_deref(), Some(PROJECT_DEST));
        let runs = |project_id| {
            engine
                .recent_imports(
                    &Caller::Ui,
                    dto::ImportBatchesArgs {
                        limit: Some(50),
                        project_id: Some(project_id),
                    },
                )
                .expect("runs")
                .batches
                .len()
        };
        assert_eq!(runs(p.id), 1);
        assert_eq!(runs(p.id + 1000), 0);
    }

    /// `--duplicates`: the prototype's four groups, one of three members — and *Keep both* on
    /// one member of it keeps that member apart (the pair), lists the group without it, counts
    /// the group kept once no member is left beside the keeper, and one restore lists it whole.
    #[test]
    fn with_duplicates_the_queue_is_the_prototypes_and_a_member_is_kept_apart() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build_with_duplicates(dir.path()).expect("build");
        assert_eq!((built.ids.len(), built.copies.len()), (19, 4));
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        let ui = Caller::Ui;
        let groups = |kind: &str| {
            engine
                .duplicate_groups(
                    &ui,
                    dto::DuplicatesArgs {
                        kind: Some(kind.into()),
                        dismissed: None,
                    },
                )
                .expect("groups")
                .groups
        };
        let names = |g: &dto::DuplicateGroup| -> Vec<String> {
            g.assets.iter().map(|a| a.name.clone()).collect()
        };
        let exact = groups("exact");
        let keepers: Vec<String> = exact.iter().map(|g| names(g)[0].clone()).collect();
        assert_eq!(
            keepers,
            ["Sword_Iron_02", "Rock_Mossy_03", "rock_pickup_01"]
        );
        let near = groups("near");
        assert_eq!(near.len(), 1);
        let grass = &near[0];
        assert_eq!(
            names(grass)[0],
            "grass_tile_02",
            "the keeper is the identified original"
        );
        assert_eq!(grass.assets.len(), 3);
        let counts = || {
            engine
                .library_counts(&ui, dto::NoInput {})
                .expect("counts")
                .duplicate_groups
        };
        assert_eq!(counts(), 3, "the badge counts exact groups");
        let all = engine.library_counts(&ui, dto::NoInput {}).expect("counts");
        assert_eq!(
            (all.total, all.unidentified),
            (23, 6),
            "the copies are identified as the prototype's are, Grass_Ground_D not"
        );
        assert_eq!(
            names(grass)[1..],
            ["grass_tile_02_old", "Grass_Ground_D"],
            "the identified copy before the Unidentified one"
        );

        // Keep both on the second member: the pair is kept, the group is listed without it.
        let (first, second) = (grass.assets[1].id, grass.assets[2].id);
        let keep = |member: Option<i64>, ids: Vec<i64>, on: bool| {
            let args = dto::DuplicateGroupArgs {
                kind: "near".into(),
                key: grass.key.clone(),
                asset_ids: Some(ids),
                member_id: member,
            };
            if on {
                engine.dismiss_duplicate_group(&ui, args)
            } else {
                engine.restore_duplicate_group(&ui, args)
            }
        };
        let all: Vec<i64> = grass.assets.iter().map(|a| a.id).collect();
        let done = keep(Some(first), all.clone(), true).expect("keep one member");
        assert_eq!(done.changed, 1);
        let listed = groups("near");
        assert_eq!(listed.len(), 1);
        let ids: Vec<i64> = listed[0].assets.iter().map(|a| a.id).collect();
        assert_eq!(ids, [all[0], second], "listed without the member kept");
        assert!(!listed[0].dismissed);
        // The group as shown before the decision is not the group now: the members named are checked.
        assert_eq!(
            keep(Some(second), all.clone(), true)
                .expect_err("stale")
                .code,
            lodestash_protocol::codes::CONFLICT
        );
        assert_eq!(
            keep(Some(all[0]), ids.clone(), true)
                .expect_err("the keeper")
                .code,
            "invalid_argument"
        );
        // Undo brings the member back.
        engine
            .undo(
                &ui,
                dto::OpArgs {
                    op_id: done.op_id.expect("undoable"),
                },
            )
            .expect("undo");
        assert_eq!(groups("near")[0].assets.len(), 3);
        engine
            .redo(
                &ui,
                dto::OpArgs {
                    op_id: done.op_id.expect("undoable"),
                },
            )
            .expect("redo");
        // The last member kept: no member is left beside the keeper — the group is kept.
        keep(Some(second), ids, true).expect("keep the last");
        assert!(
            groups("near").is_empty(),
            "every member kept: the group is reviewed"
        );
        let kept = engine
            .duplicate_groups(
                &ui,
                dto::DuplicatesArgs {
                    kind: Some("near".into()),
                    dismissed: Some("only".into()),
                },
            )
            .expect("kept")
            .groups;
        assert_eq!(
            (kept.len(), kept[0].assets.len()),
            (1, 3),
            "a kept group is answered whole"
        );
        // One restore lists it whole again, and is one Undo.
        let back = keep(None, all.clone(), false).expect("restore");
        assert_eq!(back.changed, 2, "both pairs");
        assert_eq!(groups("near")[0].assets.len(), 3);

        // An exact pair: Keep both on its member is Keep both on the group.
        let sword = &exact[0];
        let sword_ids: Vec<i64> = sword.assets.iter().map(|a| a.id).collect();
        engine
            .dismiss_duplicate_group(
                &ui,
                dto::DuplicateGroupArgs {
                    kind: "exact".into(),
                    key: sword.key.clone(),
                    asset_ids: Some(sword_ids.clone()),
                    member_id: Some(sword_ids[1]),
                },
            )
            .expect("keep both");
        assert_eq!(counts(), 2, "the badge follows");
        assert_eq!(groups("exact").len(), 2);
    }

    /// `similar_assets` answers a score per neighbour, in their order — the inspector's match % —
    /// and none for an asset with no embedding.
    #[test]
    fn similar_assets_carries_a_score_per_neighbour() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build(dir.path()).expect("build");
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        let similar = |name: &str| {
            engine
                .similar_assets(
                    &Caller::Ui,
                    dto::SimilarAssetsArgs {
                        id: built.ids[name],
                        limit: Some(3),
                    },
                )
                .expect("similar")
        };
        let beaver = similar("Beaver_LowPoly");
        assert!(beaver.embedded);
        assert_eq!(beaver.assets.len(), 3);
        assert_eq!(beaver.scores.len(), beaver.assets.len());
        // The fixture's stand-in vectors are one vector: every neighbour is as close as can be.
        assert!(
            beaver.scores.iter().all(|s| (*s - 1.0).abs() < 1e-4),
            "{:?}",
            beaver.scores
        );
        let unencoded = similar(FAILED);
        assert!(!unencoded.embedded);
        assert!(unencoded.scores.is_empty());
    }

    /// `--lone-sound`: ambience_cave_loop is encoded and has nothing near it — no other asset
    /// shares its model — while Beaver_LowPoly keeps its neighbours, and it is not one of them.
    #[test]
    fn a_lone_sound_is_encoded_with_nothing_near() {
        let dir = tempfile::tempdir().expect("tmp");
        let built = build_all(dir.path(), false, false, false, true).expect("build");
        assert_eq!(built.ids.len(), 19);
        let engine = Engine::start_with(built.cfg.clone(), Models::fixed(None, None));
        assert_eq!(
            engine.wait_settled(lodestash_engine::START_UP_BOUND),
            EngineStatus::Ready
        );
        let similar = |name: &str| {
            engine
                .similar_assets(
                    &Caller::Ui,
                    dto::SimilarAssetsArgs {
                        id: built.ids[name],
                        limit: Some(50),
                    },
                )
                .expect("similar")
        };
        let lone = similar(LONE_SOUND);
        assert!(lone.embedded, "it is encoded");
        assert!(lone.assets.is_empty(), "{:?}", lone.assets);
        let beaver = similar("Beaver_LowPoly");
        assert!(!beaver.assets.is_empty());
        assert!(beaver.assets.iter().all(|a| a.name != LONE_SOUND));
    }

    /// It never writes into a folder that already has a catalog.
    #[test]
    fn a_folder_with_a_catalog_is_refused() {
        let dir = tempfile::tempdir().expect("tmp");
        build(dir.path()).expect("first build");
        assert!(build(dir.path()).is_err());
    }
}

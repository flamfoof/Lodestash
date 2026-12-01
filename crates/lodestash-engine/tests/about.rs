//! Settings' ABOUT card (UI-SPEC §11.8; release review M9): `app_info` says what the app is and
//! where its data is, from this process alone; `open_app_place` opens only the app's own places,
//! named — never a path from the request — and only what is there.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use lodestash_engine::appraise::Models;
use lodestash_engine::protocol::dto::{AppPlace, AppPlaceArgs, NoInput};
use lodestash_engine::protocol::{codes, Caller, Operations};
use lodestash_engine::{AppShell, Engine, EngineConfig, EngineStatus, START_UP_BOUND};

#[derive(Default)]
struct Opened(Mutex<Vec<PathBuf>>);

impl lodestash_engine::ops::Desktop for Opened {
    fn reveal(&self, _: &Path) -> Result<(), String> {
        Err("not this one".into())
    }
    fn open(&self, path: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
    fn pick_folder(&self, _: &str) -> Result<Option<PathBuf>, String> {
        Err("no dialogs".into())
    }
    fn pick_file(&self, _: &str, _: &[String]) -> Result<Option<PathBuf>, String> {
        Err("no dialogs".into())
    }
    fn open_url(&self, _: &str) -> Result<(), String> {
        Err("no browser".into())
    }
}

fn engine(root: &Path) -> Engine {
    let engine = Engine::start_with(EngineConfig::under(root), Models::fixed(None, None));
    assert_eq!(engine.wait_settled(START_UP_BOUND), EngineStatus::Ready);
    engine
}

#[test]
fn about_reads_this_process_and_knows_no_more_than_its_shell_said() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());

    // No shell: the version, API, schema, licence and links, the catalog and config folders —
    // and no build, no log folder, no notices.
    let info = engine.app_info(&Caller::Ui, NoInput {}).unwrap();
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(info.version, "1.0.0");
    assert_eq!(info.api, "v1");
    assert!(info.schema.is_some_and(|s| s > 0), "{:?}", info.schema);
    assert_eq!(info.license, "MIT");
    assert_eq!(info.build, None);
    assert!(!info.notices);
    assert!(info
        .user_guide_url
        .ends_with("/blob/main/docs/USER-GUIDE.md"));
    assert!(info.release_notes_url.ends_with("/releases"));
    let places: Vec<AppPlace> = info.folders.iter().map(|f| f.place).collect();
    assert_eq!(
        places,
        [
            AppPlace::Catalog,
            AppPlace::Config,
            AppPlace::Models,
            AppPlace::Logs
        ]
    );
    let folder = |info: &lodestash_engine::protocol::dto::AppInfo, place| {
        info.folders
            .iter()
            .find(|f| f.place == place)
            .cloned()
            .unwrap()
    };
    let catalog = folder(&info, AppPlace::Catalog);
    assert_eq!(
        catalog.path.as_deref(),
        Some(dir.path().to_string_lossy().as_ref())
    );
    assert!(catalog.exists);
    // A test engine is not the person's profile: it names no models folder of theirs.
    if std::env::var_os("LODESTASH_MODELS_DIR").is_none() {
        assert_eq!(folder(&info, AppPlace::Models).path, None);
    }
    let logs = folder(&info, AppPlace::Logs);
    assert_eq!((logs.path, logs.exists), (None, false));

    // The shell's account: its build, its log folder, the folder its binary is in.
    let install = dir.path().join("install");
    let log_dir = dir.path().join("logs");
    std::fs::create_dir_all(&install).unwrap();
    std::fs::create_dir_all(&log_dir).unwrap();
    std::fs::write(install.join("THIRD-PARTY-NOTICES.txt"), "notices").unwrap();
    engine.set_app_shell(AppShell {
        build: Some("436a024".into()),
        logs_dir: Some(log_dir.clone()),
        install_dir: Some(install.clone()),
    });
    let info = engine.app_info(&Caller::Ui, NoInput {}).unwrap();
    assert_eq!(info.build.as_deref(), Some("436a024"));
    assert!(info.notices);
    let logs = folder(&info, AppPlace::Logs);
    assert_eq!(
        logs.path.as_deref(),
        Some(log_dir.to_string_lossy().as_ref())
    );
    assert!(logs.exists);
}

#[test]
fn only_the_apps_own_places_that_exist_are_opened() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let open = |place| engine.open_app_place(&Caller::Ui, AppPlaceArgs { place });

    // No shell attached: nothing can be opened.
    let err = open(AppPlace::Catalog).unwrap_err();
    assert_eq!(err.code, codes::UNAVAILABLE, "{err}");

    let opened = Arc::new(Opened::default());
    engine.set_desktop(opened.clone());
    open(AppPlace::Catalog).unwrap();
    open(AppPlace::Config).unwrap();
    // A place this profile does not have, or that is not on disk: refused, nothing opened.
    for place in [AppPlace::Models, AppPlace::Logs, AppPlace::Notices] {
        let err = open(place).unwrap_err();
        assert_eq!(err.code, codes::NOT_FOUND, "{place:?}: {err}");
    }
    let install = dir.path().join("install");
    std::fs::create_dir_all(&install).unwrap();
    engine.set_app_shell(AppShell {
        build: None,
        logs_dir: Some(dir.path().join("no-logs-yet")),
        install_dir: Some(install.clone()),
    });
    assert_eq!(open(AppPlace::Logs).unwrap_err().code, codes::NOT_FOUND);
    assert_eq!(open(AppPlace::Notices).unwrap_err().code, codes::NOT_FOUND);
    std::fs::write(install.join("THIRD-PARTY-NOTICES.txt"), "notices").unwrap();
    open(AppPlace::Notices).unwrap();

    assert_eq!(
        *opened.0.lock().unwrap(),
        [
            dir.path().to_path_buf(),
            dir.path().join("config"),
            install.join("THIRD-PARTY-NOTICES.txt"),
        ]
    );
}

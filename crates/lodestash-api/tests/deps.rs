//! The HTTP crate is an adapter (v2 spec §3, plan Task 3.1): it depends on the engine and the
//! operation catalog, never on the catalog crate or SQLite itself. (The engine links them; that
//! is the engine's business.) Dev-dependencies — fixtures that seed a catalog file — are allowed.

use std::process::Command;

#[test]
fn the_api_names_no_catalog_or_sqlite_dependency_of_its_own() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let out = match Command::new(&cargo)
        .args([
            "tree",
            "--offline",
            "-e",
            "normal",
            "--depth",
            "1",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .args(["--manifest-path", manifest, "-p", "lodestash-api"])
        .output()
    {
        Ok(out) => out,
        Err(e) => {
            println!("skipped: cannot run `{cargo} tree` ({e})");
            return;
        }
    };
    assert!(
        out.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let tree = String::from_utf8(out.stdout).unwrap();
    let direct: Vec<&str> = tree
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    for wanted in ["lodestash-engine", "lodestash-protocol", "axum"] {
        assert!(direct.contains(&wanted), "{wanted} missing from:\n{tree}");
    }
    for bad in [
        "rusqlite",
        "lodestash-core",
        "lodestash-ingest",
        "lodestash-ai",
    ] {
        assert!(
            !direct.contains(&bad),
            "lodestash-api depends on {bad} directly:\n{tree}"
        );
    }
}

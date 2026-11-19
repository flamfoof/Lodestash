//! Write `crates/lodestash-protocol/protocol.schema.json` from the operation catalog, or with
//! `--check` fail (exit 1) when the file on disk is not what the catalog writes.
//!
//! `cargo run -p lodestash-protocol --bin protocol-schema [-- --check]`

use std::path::Path;

fn main() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("protocol.schema.json");
    let text = lodestash_protocol::export::schema_text();
    if std::env::args().any(|a| a == "--check") {
        let current = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if current != text {
            eprintln!(
                "stale: {} — run `cargo run -p lodestash-protocol --bin protocol-schema`",
                lodestash_protocol::export::SCHEMA_FILE
            );
            std::process::exit(1);
        }
        println!("ok: {}", lodestash_protocol::export::SCHEMA_FILE);
        return;
    }
    if let Err(e) = std::fs::write(&file, text) {
        eprintln!("could not write {}: {e}", file.display());
        std::process::exit(1);
    }
    println!("wrote {}", lodestash_protocol::export::SCHEMA_FILE);
}

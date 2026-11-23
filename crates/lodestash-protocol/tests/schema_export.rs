//! `protocol.schema.json` is what the catalog writes (plan Task 3.6): the web client's types are
//! generated from it, so a catalog change that is not exported fails here. Regenerate with
//! `cargo run -p lodestash-protocol --bin protocol-schema`.

use lodestash_protocol::export::{schema_document, schema_text};
use serde_json::Value;

#[test]
fn the_exported_schema_is_current() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("protocol.schema.json");
    let on_disk = std::fs::read_to_string(&file)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        on_disk == schema_text(),
        "protocol.schema.json is stale — run `cargo run -p lodestash-protocol --bin protocol-schema`"
    );
}

/// The same catalog writes the same bytes, every key sorted, and the shape the generator reads.
#[test]
fn the_export_is_deterministic_and_shaped_for_the_generator() {
    assert_eq!(schema_text(), schema_text());
    fn keys_sorted(v: &Value) -> bool {
        match v {
            Value::Object(m) => {
                let keys: Vec<&String> = m.keys().collect();
                keys.windows(2).all(|w| w[0] < w[1]) && m.values().all(keys_sorted)
            }
            Value::Array(items) => items.iter().all(keys_sorted),
            _ => true,
        }
    }
    let doc = schema_document();
    assert!(keys_sorted(&doc));
    let text = schema_text();
    let reparsed: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(reparsed, doc);
    let ops = doc["operations"].as_array().unwrap();
    assert_eq!(ops.len(), lodestash_protocol::OPERATIONS.len());
    for op in ops {
        for field in ["name", "method", "path", "audience", "effect", "summary"] {
            assert!(op[field].is_string(), "{field}: {op}");
        }
        assert!(op["bytes"].is_boolean());
        for side in ["input", "output"] {
            assert!(op[side].is_object(), "{}.{side}", op["name"]);
            // Local references only — the generator refuses anything else.
            let text = op[side].to_string();
            for (i, _) in text.match_indices("\"$ref\":\"") {
                assert!(
                    text[i + 8..].starts_with("#/$defs/"),
                    "{}.{side}: a non-local $ref",
                    op["name"]
                );
            }
        }
    }
}

//! `protocol.schema.json` — the catalog as one JSON document, from which the web client's types are
//! generated (`scripts/gen-api-types.mjs` → `web/src/api/generated.ts`; v2 spec §5, plan Task 3.6).
//!
//! ```text
//! { "$schema": "https://json-schema.org/draft/2020-12/schema",
//!   "title": "Lodestash protocol",
//!   "operations": [ { "name", "method", "path", "audience", "effect", "summary", "bytes",
//!                     "input": <root schema>, "output": <root schema>,
//!                     "result"?: <root schema> }, … ] }
//! ```
//!
//! `result` is present only on a `Job` operation whose finished job's `JobStatus.result` is typed
//! (`OpSpec::result_schema`).
//!
//! Operations in declaration order; each `input`/`output` is the root schema schemars writes (its
//! own `$defs`, local `$ref`s only). **Deterministic:** every object's keys are sorted, the text is
//! two-space indented with a final newline — the same catalog always writes the same bytes, so a
//! check can compare them. Written and checked by `cargo run -p lodestash-protocol --bin
//! protocol-schema [-- --check]`; `tests/schema_export.rs` fails while the file is stale.

use serde_json::{json, Map, Value};

use crate::ops::{Audience, Effect, OPERATIONS};

/// Where the export lives, relative to the repository root.
pub const SCHEMA_FILE: &str = "crates/lodestash-protocol/protocol.schema.json";

/// The catalog as the export's JSON value.
pub fn schema_document() -> Value {
    let operations: Vec<Value> = OPERATIONS
        .iter()
        .map(|op| {
            let mut entry = json!({
                "name": op.name,
                "method": op.method.as_str(),
                "path": op.path,
                "audience": match op.audience {
                    Audience::Agent => "agent",
                    Audience::Engine => "engine",
                    Audience::Ui => "ui",
                },
                "effect": match op.effect {
                    Effect::Read => "read",
                    Effect::Write => "write",
                    Effect::Job => "job",
                    Effect::Gated => "gated",
                },
                "summary": op.summary,
                "bytes": op.bytes,
                "input": serde_json::to_value((op.input_schema)()).unwrap_or(Value::Null),
                "output": serde_json::to_value((op.output_schema)()).unwrap_or(Value::Null),
            });
            // Only a job with a typed result says one: every other operation's entry is as before.
            if let Some(result) = op.result_schema {
                entry["result"] = serde_json::to_value(result()).unwrap_or(Value::Null);
            }
            entry
        })
        .collect();
    sorted(json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "Lodestash protocol",
        "operations": operations,
    }))
}

/// The export's text: sorted keys, two-space indent, final newline.
pub fn schema_text() -> String {
    let mut text = serde_json::to_string_pretty(&schema_document()).unwrap_or_default();
    text.push('\n');
    text
}

/// `v` with every object's keys in sorted order, whatever map the build's serde_json uses.
fn sorted(v: Value) -> Value {
    match v {
        Value::Object(fields) => {
            let mut keys: Vec<(String, Value)> = fields.into_iter().collect();
            keys.sort_by(|a, b| a.0.cmp(&b.0));
            let mut out = Map::new();
            for (k, v) in keys {
                out.insert(k, sorted(v));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        other => other,
    }
}

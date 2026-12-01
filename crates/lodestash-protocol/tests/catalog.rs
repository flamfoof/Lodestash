//! The catalog's own invariants — the properties every derived surface (routes, MCP tools, the
//! generic forwarder) relies on. Parity with today's router and today's MCP tools is proved in
//! `lodestash-api/tests` and `lodestash-mcp/tests`, against the real servers.

use std::collections::{BTreeSet, HashSet};

use lodestash_protocol::{find_op, Audience, Effect, HttpMethod, OPERATIONS};
use serde_json::Value;

fn schema(f: fn() -> schemars::Schema) -> Value {
    serde_json::to_value(f()).unwrap()
}

fn names(filter: impl Fn(&lodestash_protocol::OpSpec) -> bool) -> BTreeSet<&'static str> {
    OPERATIONS
        .iter()
        .filter(|o| filter(o))
        .map(|o| o.name)
        .collect()
}

#[test]
fn names_are_unique_and_every_address_is_distinct() {
    let mut seen_names = HashSet::new();
    let mut seen_addresses = HashSet::new();
    for op in OPERATIONS {
        assert!(seen_names.insert(op.name), "{} is declared twice", op.name);
        assert!(
            seen_addresses.insert((op.method, op.path)),
            "{} {} is declared twice",
            op.method.as_str(),
            op.path
        );
        assert!(op.path.starts_with("/v1/"), "{}: {}", op.name, op.path);
        assert!(!op.summary.trim().is_empty(), "{} has no summary", op.name);
    }
}

/// A summary is one line of prose: it is an MCP tool's description and the schema's. A string
/// continued without its `\` keeps the next line's newline and indentation, and that run of
/// spaces reaches every surface (`package_entry_audio`'s did, until 2026-11-30).
#[test]
fn no_summary_carries_a_newline_or_a_run_of_spaces() {
    for op in OPERATIONS {
        assert!(
            !op.summary.contains('\n') && !op.summary.contains("  "),
            "{}'s summary has a newline or a run of spaces — a line continued without its `\\`: \
             {:?}",
            op.name,
            op.summary
        );
    }
}

#[test]
fn find_op_finds_exactly_the_declared_operations() {
    for op in OPERATIONS {
        assert!(std::ptr::eq(find_op(op.name).unwrap(), op));
    }
    assert!(find_op("delete_everything").is_none());
}

/// The surface: the 31 agent tools, the three Unity-plugin routes, and the UI's own operations
/// (P3: the first, the status notice's dismissal).
#[test]
fn the_catalog_is_the_agent_surface_the_plugin_routes_and_the_uis_own() {
    assert_eq!(names(|o| o.audience == Audience::Agent).len(), 31);
    assert_eq!(
        names(|o| o.audience == Audience::Engine),
        BTreeSet::from([
            "asset_file",
            "asset_mesh",
            "asset_slot_texture",
            "asset_thumb",
            "get_status",
            "import_queue",
            "import_queue_ack"
        ])
    );
    assert_eq!(
        names(|o| o.audience == Audience::Ui),
        BTreeSet::from([
            "add_category",
            "add_rule",
            "add_source",
            "add_source_exclude",
            "answer_drop",
            "api_presets",
            "app_info",
            "approval_preview",
            "approve_job",
            "asset_detail",
            "asset_material_maps",
            "asset_waveform",
            "bridge_status",
            "clear_preview_cache",
            "clear_stage",
            "cloud_run_estimate",
            "collection_add",
            "collection_remove",
            "create_collection",
            "create_taxonomy",
            "delete_asset_files",
            "delete_category",
            "delete_collection",
            "delete_rule",
            "delete_taxonomy",
            "demote_trait",
            "deny_job",
            "discover_packages",
            "discovered_packages",
            "dismiss_config_recovered",
            "dismiss_duplicate_group",
            "download_model",
            "dropped_paths",
            "duplicate_groups",
            "extract_package_entries",
            "get_settings",
            "get_taxonomy",
            "get_ui_prefs",
            "identify_backlog",
            "identify_progress",
            "ignore_link",
            "import_package_entries",
            "import_packages",
            "inspect_project_folder",
            "library_counts",
            "library_folders",
            "library_stats",
            "list_agent_tools",
            "list_jobs",
            "list_source_excludes",
            "list_sources",
            "list_taxonomies",
            "list_traits",
            "mcp_server_status",
            "missing_files",
            "models_status",
            "open_app_place",
            "open_asset",
            "open_external",
            "package_details",
            "package_entries",
            "package_entry_audio",
            "package_entry_dependencies",
            "package_entry_hierarchy",
            "package_entry_mesh",
            "package_entry_preview",
            "package_entry_text",
            "package_entry_waveform",
            "package_overview",
            "package_tree",
            "pause_identify",
            "pick_file",
            "pick_folder",
            "project_candidates",
            "query_assets",
            "recent_exports",
            "recent_imports",
            "recent_ops",
            "reclaim_workspace",
            "redo",
            "refresh_source_health",
            "regenerate_destination_token",
            "regenerate_mcp_token",
            "relink_asset",
            "relink_asset_preview",
            "relink_folder",
            "relink_folder_preview",
            "relink_preview",
            "relink_source",
            "remove_models",
            "remove_source_exclude",
            "rename_category",
            "rename_collection",
            "rescan_source",
            "restore_assets",
            "restore_catalog_backup",
            "restore_duplicate_group",
            "restore_link",
            "resume_identify",
            "retarget_package",
            "retarget_preview",
            "retry_failed_stages",
            "reveal_asset",
            "reveal_destination_token",
            "reveal_mcp_token",
            "revoke_destination_token",
            "set_active_project",
            "set_active_taxonomy",
            "set_agent_tool",
            "set_appraise_focus",
            "set_confirmed",
            "set_favorite",
            "set_package_keep_cached",
            "set_package_pinned",
            "similar_assets",
            "stage_failures",
            "set_source_watch",
            "stage_assets",
            "staging_tray",
            "storage_usage",
            "sync_package",
            "sync_unity_cache",
            "tag_assets",
            "tag_graph",
            "test_tagger",
            "trash_assets",
            "undo",
            "undo_export",
            "undo_import",
            "unity_cache_candidates",
            "unstage_assets",
            "untag_assets",
            "update_project",
            "update_settings",
            "update_trait",
            "update_ui_prefs",
            "upsert_trait",
        ])
    );
    // The MCP server's switch and token are the person's alone (UI-SPEC §11.5): an agent holding
    // them could open a second door, or read the key to it.
    for name in [
        "mcp_server_status",
        "reveal_mcp_token",
        "regenerate_mcp_token",
        // A destination's own token (ADR-0044): the same second door, one per host.
        "reveal_destination_token",
        "regenerate_destination_token",
        "revoke_destination_token",
        // ALLOWED ACTIONS: an agent that could switch tools would set its own permissions.
        "list_agent_tools",
        "set_agent_tool",
        // What a waiting request would write is shown to the person deciding it (R9); an agent
        // reading it would learn nothing it did not send, but approving is not its business.
        "approval_preview",
    ] {
        assert_eq!(find_op(name).unwrap().audience, Audience::Ui, "{name}");
    }
    // Previewing a request decides nothing: it reads.
    assert_eq!(find_op("approval_preview").unwrap().effect, Effect::Read);
    // Delete is the person's alone (ADR-0027): never an agent or plugin operation.
    assert_eq!(
        find_op("delete_asset_files").unwrap().audience,
        Audience::Ui
    );
}

/// Exactly the operations today's server parks on the person's approval gate are `Gated`, and the
/// two that start a job without one are `Job`.
#[test]
fn effects_name_the_approval_gate_and_the_jobs() {
    assert_eq!(
        names(|o| o.effect == Effect::Gated),
        BTreeSet::from([
            "add_tag",
            "export_asset",
            "import_staged",
            "import_to_project",
            "propose_vocabulary_changes",
            "review_tags",
            "write_tags"
        ])
    );
    assert_eq!(
        names(|o| o.effect == Effect::Job),
        BTreeSet::from([
            "add_source",
            "answer_drop",
            "discover_packages",
            "download_model",
            "extract_package_entries",
            "identify_asset",
            "identify_backlog",
            "import_package_entries",
            "rescan_source",
            "sync_package",
            "sync_unity_cache",
            "unpack_package"
        ])
    );
    for op in OPERATIONS {
        if op.method == HttpMethod::Get {
            assert_eq!(
                op.effect,
                Effect::Read,
                "{} is a GET with side effects",
                op.name
            );
        }
    }
}

/// The operations whose answer is bytes are named by their output type, and they are exactly the
/// `/v1/assets/{id}/…` byte routes ENGINE-API §2 lists, and a pack archive entry's preview, mesh and
/// sound — all GETs, so an adapter never has a body to stream into.
#[test]
fn the_byte_answers_are_the_asset_byte_routes() {
    assert_eq!(
        names(|o| o.bytes),
        BTreeSet::from([
            "asset_file",
            "asset_mesh",
            "asset_slot_texture",
            "asset_thumb",
            "get_asset_preview",
            "package_entry_audio",
            "package_entry_mesh",
            "package_entry_preview"
        ])
    );
    for op in OPERATIONS.iter().filter(|o| o.bytes) {
        assert_eq!(op.method, HttpMethod::Get, "{}", op.name);
    }
}

/// A typed job result is said only by an operation that starts a job — and `sync_package`'s is
/// `PackSynced`, so the web's types carry `{entries, added, gone}`; `import_package_entries`' is
/// `EntriesImported`.
#[test]
fn only_a_job_says_a_typed_result() {
    assert_eq!(
        names(|o| o.result_schema.is_some()),
        BTreeSet::from(["import_package_entries", "sync_package"])
    );
    let add = find_op("import_package_entries").unwrap();
    let schema = serde_json::to_value((add.result_schema.unwrap())()).unwrap();
    assert_eq!(schema["title"], "EntriesImported");
    for op in OPERATIONS.iter().filter(|o| o.result_schema.is_some()) {
        assert_eq!(op.effect, Effect::Job, "{}", op.name);
    }
    let sync = find_op("sync_package").unwrap();
    let schema = serde_json::to_value((sync.result_schema.unwrap())()).unwrap();
    assert_eq!(schema["title"], "PackSynced");
    let mut required: Vec<&str> = schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    required.sort();
    assert_eq!(required, ["added", "entries", "gone"]);
}

/// Every `{name}` in a path is a required field of the operation's input, so binding the path can
/// always succeed for an input the schema accepts.
#[test]
fn every_path_parameter_is_a_required_input_field() {
    for op in OPERATIONS {
        let s = schema(op.input_schema);
        let required: BTreeSet<&str> = s["required"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for p in op.path_params() {
            assert!(
                s["properties"].get(p).is_some(),
                "{}: {{{p}}} is not an input field",
                op.name
            );
            assert!(required.contains(p), "{}: {{{p}}} is optional", op.name);
        }
    }
}

/// MCP requires an object input schema; the HTTP adapter assembles an object from path, query and
/// body. Every input is therefore an object.
#[test]
fn every_input_schema_is_an_object() {
    for op in OPERATIONS {
        assert_eq!(schema(op.input_schema)["type"], "object", "{}", op.name);
    }
}

/// A query string carries scalars and lists of scalars, nothing nested — so a GET's non-path
/// fields must be exactly that.
#[test]
fn query_operations_take_only_flat_inputs() {
    fn scalar(s: &Value) -> bool {
        let scalar_name = |t: &Value| {
            matches!(
                t.as_str(),
                Some("string" | "integer" | "number" | "boolean" | "null")
            )
        };
        match &s["type"] {
            Value::String(_) => scalar_name(&s["type"]),
            Value::Array(ts) => ts.iter().all(scalar_name),
            _ => false,
        }
    }
    fn flat(s: &Value) -> bool {
        let is_array = s["type"] == "array"
            || s["type"]
                .as_array()
                .is_some_and(|ts| ts.iter().any(|t| t == "array"));
        if is_array {
            scalar(&s["items"])
        } else {
            scalar(s)
        }
    }
    for op in OPERATIONS
        .iter()
        .filter(|o| matches!(o.method, HttpMethod::Get | HttpMethod::Delete))
    {
        let s = schema(op.input_schema);
        let params: BTreeSet<&str> = op.path_params().collect();
        for (field, prop) in s["properties"].as_object().into_iter().flatten() {
            if !params.contains(field.as_str()) {
                assert!(
                    flat(prop),
                    "{}.{field} cannot travel in a query: {prop}",
                    op.name
                );
            }
        }
    }
}

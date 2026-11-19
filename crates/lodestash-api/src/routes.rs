//! The router, derived from the operation catalog (v2 spec §5–§6, plan Task 3.1).
//!
//! There is no handler per operation. [`router`] registers every route `OPERATIONS` declares, and
//! one handler serves them all:
//!
//! 1. **Which operation.** The one declared for this method on the matched route — where two share
//!    a route (`GET /v1/search`), the one whose fixed query the request carries, read from the
//!    percent-decoded query, the last value of a repeated key winning ([`operation_for`]).
//! 2. **May this caller call it.** An agent calling an agent operation passes the per-tool
//!    allow-list (`403 tool_disabled`).
//! 3. **The input.** Path parameters, plus the query (GET, DELETE) or the JSON body (POST, PUT),
//!    assembled into one object. A query carries text, so each value is read as the type the
//!    operation's input schema gives its field: an `integer` field's value is a number, a
//!    `boolean`'s `true`/`false`, and an `array` field collects every value of its key — the
//!    schema is what tells `tags=a` (a one-element list) from `q=a` (a scalar). A field the schema
//!    does not name is passed as text, for the input type to accept or refuse.
//! 4. **Checked before the engine sees it.** The object is decoded into the operation's input
//!    type; a refusal is `400 invalid_argument` — the request is malformed. (`422 invalid` is the
//!    engine's: a well-formed request that breaks a rule.)
//! 5. **Run on the blocking pool.** The engine's work is synchronous — the writer, its readers, a
//!    preview render — and the server is one current-thread runtime, so every operation runs on a
//!    pool thread and a slow one never holds up `jobs/{id}` or `cancel`.
//! 6. **The answer.** JSON (`200`; `202` when a job or gated operation started a job), or the bytes
//!    of the file a byte operation names. An `ApiError` is the ENGINE-API §4 envelope with the
//!    status its code maps to ([`status_for`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::middleware::{from_fn_with_state, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{on, MethodFilter, MethodRouter};
use axum::{Json, Router};
use lodestash_protocol::dto::FileAnswer;
use lodestash_protocol::{
    codes, dispatch, ApiError, Audience, Caller, Effect, HttpMethod, OpSpec, OPERATIONS,
};
use serde_json::{json, Map, Value};

use crate::ServerState;

type Shared = Arc<ServerState>;

/// The largest request body any operation reads. `write_tags` holds itself to 1 MiB of its own
/// (ENGINE-API §8.3); this bound is the adapter's, so a body is never read without one.
pub const MAX_BODY: usize = 2 << 20;

/// The `/v1/` surface: every operation in the catalog, behind [`guard`]. There is no
/// unauthenticated route, not even `server-info` (a probe should not learn the schema version).
pub fn router(state: Shared) -> Router {
    // Route templates name their parameters after the input field they fill, so two routes can
    // name the same position differently (`/v1/assets/{id}/…`, `/v1/assets/{asset_id}/tags`) —
    // which axum refuses. Each is registered with positional names instead; the handler maps
    // them back to the operation's fields.
    let mut routes: BTreeMap<String, Vec<&'static OpSpec>> = BTreeMap::new();
    for op in OPERATIONS {
        routes
            .entry(positional(op.route_path()))
            .or_default()
            .push(op);
    }
    let mut router = Router::new();
    for (path, ops) in routes {
        let mut methods: MethodRouter<Shared> = MethodRouter::new();
        for method in [
            HttpMethod::Get,
            HttpMethod::Post,
            HttpMethod::Put,
            HttpMethod::Delete,
        ] {
            let candidates: Arc<[&'static OpSpec]> = ops
                .iter()
                .copied()
                .filter(|op| op.method == method)
                .collect();
            if candidates.is_empty() {
                continue;
            }
            let filter = match method {
                HttpMethod::Get => MethodFilter::GET,
                HttpMethod::Post => MethodFilter::POST,
                HttpMethod::Put => MethodFilter::PUT,
                HttpMethod::Delete => MethodFilter::DELETE,
            };
            methods = methods.merge(on(filter, move |State(st): State<Shared>, req: Request| {
                handle(st, candidates.clone(), req)
            }));
        }
        router = router.route(&path, methods);
    }
    router
        .layer(from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

/// `/v1/jobs/{job_id}` → `/v1/jobs/{p2}`: each parameter named by its position.
fn positional(route: &str) -> String {
    route
        .split('/')
        .enumerate()
        .map(|(i, seg)| {
            if seg.starts_with('{') && seg.ends_with('}') {
                format!("{{p{i}}}")
            } else {
                seg.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The catalog operation a request is, among the `candidates` declared for its method on the
/// route it matched: the one whose fixed query the request carries, else the plain one.
///
/// **One decision.** The allow-list and the dispatch both act on this answer, so `?mode=%61i` can
/// never run semantic search under `search_assets`'s permission — the query is decoded, and the
/// last value of a repeated key decides (ADR-0024).
pub fn operation_for(candidates: &[&'static OpSpec], uri: &Uri) -> Option<&'static OpSpec> {
    let mut sent: Option<Vec<(String, String)>> = None;
    let mut plain = None;
    for op in candidates {
        let Some(fixed) = op.fixed_query() else {
            plain = plain.or(Some(*op));
            continue;
        };
        let sent = sent.get_or_insert_with(|| query_pairs(uri));
        let selected = fixed.split('&').all(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            last(sent, key) == Some(value)
        });
        if selected {
            return Some(*op);
        }
    }
    plain
}

/// A request's query, decoded — percent-escapes, `+` and all — as pairs, repeated keys kept.
fn query_pairs(uri: &Uri) -> Vec<(String, String)> {
    Query::<Vec<(String, String)>>::try_from_uri(uri)
        .map(|Query(pairs)| pairs)
        .unwrap_or_default()
}

fn last<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// The one handler.
async fn handle(st: Shared, candidates: Arc<[&'static OpSpec]>, req: Request) -> Response {
    let (mut parts, body) = req.into_parts();
    let Some(op) = operation_for(&candidates, &parts.uri) else {
        return envelope(ApiError::new(codes::NOT_FOUND, "No such operation."));
    };
    let caller = parts
        .extensions
        .get::<Caller>()
        .copied()
        .unwrap_or(Caller::Agent);
    if let Some(refused) = refuse_caller(&st, &caller, op) {
        return envelope(refused);
    }
    let path: Vec<(String, String)> =
        match <Path<Vec<(String, String)>> as axum::extract::FromRequestParts<()>>::from_request_parts(
            &mut parts,
            &(),
        )
        .await
        {
            Ok(Path(params)) => params,
            // A route with no parameters has none to extract.
            Err(_) if op.path_params().next().is_none() => Vec::new(),
            Err(e) => return envelope(invalid_argument(format!("the path is malformed: {e}"))),
        };
    let input = match assemble(op, &candidates, &path, &parts.uri, &parts.headers, body).await {
        Ok(input) => input,
        Err(e) => return envelope(e),
    };
    let engine = st.engine().clone();
    let answer = tokio::task::spawn_blocking(move || dispatch(&engine, op.name, &caller, input))
        .await
        .unwrap_or_else(|e| {
            tracing::error!(%e, op = op.name, "an operation's worker failed");
            Err(ApiError::new(codes::INTERNAL, "The request worker failed."))
        });
    match answer {
        Ok(body) if op.bytes => file(body).await,
        Ok(body) => (success(op, &body), Json(body)).into_response(),
        Err(e) => envelope(e),
    }
}

/// Is `caller` refused `op` before anything is decoded? An agent may call an agent operation only
/// while its tool is switched on (UI-SPEC §11.5).
fn refuse_caller(st: &ServerState, caller: &Caller, op: &OpSpec) -> Option<ApiError> {
    let person = matches!(caller, Caller::Ui);
    if !person && op.audience == Audience::Agent && !st.allows(op.name) {
        return Some(
            ApiError::new(
                "tool_disabled",
                "This tool is disabled in Lodestash's MCP settings.",
            )
            .with_detail(json!("Enable it in Settings ▸ Model Context Protocol.")),
        );
    }
    None
}

/// `200`, or `202` when a job or gated operation answered with a job it started (`job_id`). A
/// gated operation that started none — a replayed `write_tags`, an import the dup-guard emptied —
/// answers `200`.
fn success(op: &OpSpec, body: &Value) -> StatusCode {
    let started = body.get("job_id").is_some_and(Value::is_string)
        && body.get("replayed") != Some(&Value::Bool(true));
    match op.effect {
        Effect::Job | Effect::Gated if started => StatusCode::ACCEPTED,
        _ => StatusCode::OK,
    }
}

/// The input object for `op`: path parameters, plus the query or the JSON body.
async fn assemble(
    op: &'static OpSpec,
    candidates: &[&'static OpSpec],
    path: &[(String, String)],
    uri: &Uri,
    headers: &HeaderMap,
    body: Body,
) -> Result<Value, ApiError> {
    let schema = serde_json::to_value((op.input_schema)()).unwrap_or(Value::Null);
    let mut input = match op.method {
        HttpMethod::Get | HttpMethod::Delete => {
            // A fixed query selects the operation; it is not input.
            let selectors: Vec<&str> = candidates
                .iter()
                .filter_map(|o| o.fixed_query())
                .flat_map(|q| q.split('&'))
                .map(|pair| pair.split_once('=').map_or(pair, |(k, _)| k))
                .collect();
            let mut fields = Map::new();
            let pairs = query_pairs(uri);
            for (key, raw) in &pairs {
                if selectors.contains(&key.as_str()) || fields.contains_key(key) {
                    continue;
                }
                let values: Vec<&str> = pairs
                    .iter()
                    .filter(|(k, _)| k == key)
                    .map(|(_, v)| v.as_str())
                    .collect();
                let field = FieldType::of(&schema, key);
                let value = if field.list {
                    Value::Array(
                        values
                            .iter()
                            .map(|v| field.read(key, v))
                            .collect::<Result<_, _>>()?,
                    )
                } else {
                    // The last value of a repeated key, as v1 read it.
                    field.read(key, values.last().copied().unwrap_or(raw))?
                };
                fields.insert(key.clone(), value);
            }
            fields
        }
        HttpMethod::Post | HttpMethod::Put => body_object(headers, body).await?,
    };
    // The path wins over anything the body says about the same field.
    for ((_, raw), field) in path.iter().zip(op.path_params()) {
        let value = FieldType::of(&schema, field).read(field, raw)?;
        input.insert(field.to_string(), value);
    }
    let input = Value::Object(input);
    // Decoded into the operation's input type now, so a malformed request is the adapter's
    // `400 invalid_argument`, not an error from inside the engine.
    (op.canonical_input)(&input).map_err(|e| invalid_argument(e.message))?;
    Ok(input)
}

/// A JSON body, as an object: absent is `{}`; anything but a JSON object is refused.
async fn body_object(headers: &HeaderMap, body: Body) -> Result<Map<String, Value>, ApiError> {
    let bytes: Bytes = axum::body::to_bytes(body, MAX_BODY).await.map_err(|_| {
        ApiError::new(
            "resource_too_large",
            format!("a request body holds at most {MAX_BODY} bytes"),
        )
    })?;
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Map::new());
    }
    let json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| {
            t.trim_start()
                .to_ascii_lowercase()
                .starts_with("application/json")
        });
    if !json {
        return Err(ApiError::new(
            "unsupported_media_type",
            "send the request body as application/json",
        ));
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(fields)) => Ok(fields),
        Ok(_) => Err(invalid_argument("the request body must be a JSON object")),
        Err(e) => Err(invalid_argument(format!(
            "the request body is not JSON: {e}"
        ))),
    }
}

/// What the input schema says one field is: a scalar type, or a list of one.
struct FieldType {
    list: bool,
    /// `integer`, `number`, `boolean` or `string` (anything else is read as text).
    scalar: String,
}

impl FieldType {
    fn of(schema: &Value, field: &str) -> Self {
        fn first_type(s: &Value) -> String {
            match &s["type"] {
                Value::String(t) => t.clone(),
                Value::Array(ts) => ts
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|t| *t != "null")
                    .unwrap_or("string")
                    .to_string(),
                _ => "string".into(),
            }
        }
        let prop = &schema["properties"][field];
        match first_type(prop).as_str() {
            "array" => Self {
                list: true,
                scalar: first_type(&prop["items"]),
            },
            other => Self {
                list: false,
                scalar: other.to_string(),
            },
        }
    }

    fn read(&self, key: &str, raw: &str) -> Result<Value, ApiError> {
        match self.scalar.as_str() {
            "integer" => raw
                .parse::<i64>()
                .map(Value::from)
                .or_else(|_| raw.parse::<u64>().map(Value::from))
                .map_err(|_| invalid_argument(format!("{key} must be a number, not {raw:?}"))),
            "number" => raw
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
                .ok_or_else(|| invalid_argument(format!("{key} must be a number, not {raw:?}"))),
            "boolean" => match raw {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                _ => Err(invalid_argument(format!(
                    "{key} must be true or false, not {raw:?}"
                ))),
            },
            _ => Ok(Value::String(raw.to_string())),
        }
    }
}

/// ENGINE-API §8.4 `invalid_argument`: the request is malformed.
fn invalid_argument(message: impl Into<String>) -> ApiError {
    ApiError::new("invalid_argument", message)
}

/// The file a byte operation named, as the body.
///
/// ponytail: reads the whole file; streaming, `Range` and `ETag` are v2 plan Task 3.4.
async fn file(answer: Value) -> Response {
    let Ok(answer) = serde_json::from_value::<FileAnswer>(answer) else {
        return envelope(ApiError::new(codes::INTERNAL, "The answer is not a file."));
    };
    match tokio::fs::read(&answer.path).await {
        Ok(bytes) => (
            [(header::CONTENT_TYPE, answer.content_type)],
            Body::from(bytes),
        )
            .into_response(),
        Err(_) => envelope(
            ApiError::new(codes::NOT_FOUND, "No such asset.").with_detail(json!(
                "The catalog may have moved on since the id was issued."
            )),
        ),
    }
}

/// The status an error code answers (ENGINE-API §4, §8.4). A code not listed is a server fault.
pub fn status_for(code: &str) -> StatusCode {
    match code {
        "invalid_argument"
        | "invalid_request"
        | "invalid_cursor"
        | "path_traversal"
        | "forbidden_destination"
        | "write_failed" => StatusCode::BAD_REQUEST,
        "unauthorized" => StatusCode::UNAUTHORIZED,
        codes::DENIED
        | "forbidden_origin"
        | "tool_disabled"
        | "bytes_not_released"
        | "producer_mismatch"
        | "evidence_denied" => StatusCode::FORBIDDEN,
        codes::NOT_FOUND | "asset_not_found" | "job_not_found" => StatusCode::NOT_FOUND,
        codes::CONFLICT
        | "request_conflict"
        | "revision_conflict"
        | "producer_not_configured"
        | "project_not_registered"
        | "editor_unavailable"
        | "source_changed"
        | "stage_failed" => StatusCode::CONFLICT,
        codes::TOO_LARGE | "resource_too_large" | "asset_too_large" => {
            StatusCode::PAYLOAD_TOO_LARGE
        }
        "unsupported_media_type" => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        codes::INVALID | "unsupported_evidence" => StatusCode::UNPROCESSABLE_ENTITY,
        codes::BUSY => StatusCode::TOO_MANY_REQUESTS,
        "ai_unavailable" => StatusCode::NOT_IMPLEMENTED,
        codes::UNAVAILABLE | "not_local" | "archive_missing" => StatusCode::SERVICE_UNAVAILABLE,
        "deadline_exceeded" => StatusCode::GATEWAY_TIMEOUT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// ENGINE-API §4: `{"error": {code, message, detail}}` with the status the code maps to. A v1
/// envelope always carried `detail`, often empty; it still does.
pub fn envelope(e: ApiError) -> Response {
    let status = status_for(&e.code);
    let detail = e.detail.unwrap_or_else(|| json!(""));
    (
        status,
        Json(json!({ "error": { "code": e.code, "message": e.message, "detail": detail } })),
    )
        .into_response()
}

// ---------------------------------------------------------------------------------------------
// Auth
// ---------------------------------------------------------------------------------------------

/// Token + loopback check on every request (ENGINE-API §1.4). Origin is checked *before* the
/// token: a cross-origin browser request is refused on its origin alone.
async fn guard(State(state): State<Shared>, mut req: Request, next: Next) -> Response {
    if !loopback_ok(req.headers()) {
        return envelope(ApiError::new(
            "forbidden_origin",
            "Requests must originate from loopback.",
        ));
    }
    let ok = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| t == state.token());
    if !ok {
        return envelope(
            ApiError::new("unauthorized", "Missing or invalid bearer token.")
                .with_detail(json!("Read the token from engine.json.")),
        );
    }
    req.extensions_mut().insert(Caller::Agent);
    next.run(req).await
}

/// `Host` must be loopback, and `Origin` — sent by browsers, absent from plugin calls — must be
/// loopback when present. That pair is what blocks DNS-rebinding.
fn loopback_ok(headers: &HeaderMap) -> bool {
    // ponytail: map_or, not is_none_or — the workspace MSRV is 1.80.
    let host_ok = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map_or(true, is_loopback_authority);
    let origin_ok = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map_or(true, |o| {
            o.strip_prefix("http://").is_some_and(is_loopback_authority)
        });
    host_ok && origin_ok
}

fn is_loopback_authority(authority: &str) -> bool {
    let host = authority.rsplit_once(':').map_or(authority, |(h, _)| h);
    host == "127.0.0.1" || host == "localhost" || host == "[::1]" || host == "::1"
}

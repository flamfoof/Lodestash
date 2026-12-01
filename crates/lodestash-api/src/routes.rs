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
//!    Then the engine hears that someone is using the app (`Engine::note_request`) — unless the
//!    client marked the read as one the change feed made it ask again (`x-lodestash-cause: feed`):
//!    the backlog lane's pace (KANBAN R10).
//! 5. **Run on the blocking pool.** The engine's work is synchronous — the writer, its readers, a
//!    preview render — and the server is one current-thread runtime, so every operation runs on a
//!    pool thread and a slow one never holds up `jobs/{id}` or `cancel`.
//! 6. **The answer.** JSON (`200`; `202` when a job or gated operation started a job), or the bytes
//!    of the file a byte operation names. Every JSON answer carries the catalog generation
//!    ([`GENERATION`]): the one a read reflects, or the one a write is in by. An `ApiError` is the ENGINE-API §4 envelope with the
//!    status its code maps to ([`status_for`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::middleware::from_fn_with_state;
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

/// The server: every operation in the catalog under `/v1`, behind the caller check
/// (`auth::authenticate`) — there is no unauthenticated operation, not even `server-info` —
/// `GET /session`, where the UI signs in, and everything else the app's own UI (`static_ui`).
/// Every request, all three, passes the `Host`/`Origin` checks first (`auth::request_checks`), and
/// counts as activity while it runs (`auth::activity`).
pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/session", axum::routing::get(crate::auth::exchange))
        .merge(operations().layer(from_fn_with_state(state.clone(), crate::auth::authenticate)))
        .fallback(fallback)
        .layer(from_fn_with_state(
            state.clone(),
            crate::auth::request_checks,
        ))
        .layer(from_fn_with_state(state.clone(), crate::auth::activity))
        .layer(axum::middleware::from_fn(read_body_first))
        .with_state(state)
}

/// Read a request's body before anything answers it (V2-S1) — when it declares a length no larger
/// than [`MAX_BODY`], the most any operation reads.
///
/// The caller check, the Host/Origin checks and the allow-list gate refuse before an operation
/// decodes a body. Answering with the body unread makes hyper close the connection with bytes still
/// arriving, and the kernel resets it: on macOS the client's next `setsockopt` then fails before it
/// reads the answer already in its buffer, and `lodestash-mcp` reported `app_unavailable` for what
/// was `403 tool_disabled`. Reading the body first — what a server does to keep a connection it
/// answered early (Go's `net/http` drains up to 256 KiB) — leaves nothing unread, so the
/// connection ends cleanly or is kept. Larger or unframed bodies pass through as before; every one
/// of those is refused by the operation's own bound anyway.
async fn read_body_first(req: Request, next: axum::middleware::Next) -> Response {
    let declared = req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());
    if !declared.is_some_and(|n| n > 0 && n <= MAX_BODY as u64) {
        return next.run(req).await;
    }
    let (parts, body) = req.into_parts();
    match axum::body::to_bytes(body, MAX_BODY).await {
        Ok(bytes) => {
            next.run(Request::from_parts(parts, Body::from(bytes)))
                .await
        }
        // The body did not arrive as declared: the caller went away, or sent a different length.
        Err(_) => envelope(invalid_argument("the request body could not be read")),
    }
}

/// A path no route has. Under `/v1` it is the envelope's `404` — but only to a caller that passed
/// the check, so a probe learns nothing from 404 vs 401. Anywhere else it is the UI's.
async fn fallback(State(st): State<Shared>, req: Request) -> Response {
    let path = req.uri().path();
    if path == "/v1" || path.starts_with("/v1/") {
        if let Err(refused) = crate::auth::caller_of(&st, req.method(), req.headers()) {
            return envelope(refused);
        }
        return envelope(ApiError::new(codes::NOT_FOUND, "No such route."));
    }
    crate::static_ui::serve(&st.ui(), req.method(), path)
}

/// One route per catalog address, and the change feed.
fn operations() -> Router<Shared> {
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
    // The change feed: the adapter's own route — a stream, not an operation's answer.
    router.route("/v1/events", axum::routing::get(crate::events::events))
}

/// The header every JSON answer carries (v2 spec §4.3): the catalog generation a read reflects,
/// or the generation a write is in by — so a write that answers something other than a
/// `WriteAnswer` still gives its caller a floor to re-read from.
pub const GENERATION: &str = "x-lodestash-gen";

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
    // Someone is using the app — unless the client says this read is one the change feed made it
    // ask again, or it is a heartbeat: the backlog lane slows for them (KANBAN R10).
    let feed = parts
        .headers
        .get(lodestash_engine::pace::FEED_CAUSE)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"feed"));
    engine.note_request(op.name, feed);
    // Taken before the read runs: every write committed by now is in what it reads (the writer
    // moves the generation after its commit and before it answers), so the read reflects at
    // least this generation.
    let before = (op.effect == Effect::Read).then(|| engine.catalog_generation());
    let worker = engine.clone();
    let answer = tokio::task::spawn_blocking(move || dispatch(&worker, op.name, &caller, input))
        .await
        .unwrap_or_else(|e| {
            tracing::error!(%e, op = op.name, "an operation's worker failed");
            Err(ApiError::new(codes::INTERNAL, "The request worker failed."))
        });
    match answer {
        Ok(body) if op.bytes => file(body, &parts.headers).await,
        Ok(body) => {
            // A write's is taken after it ran: the writer moves the generation after its commit
            // and before it answers, so the write is in every read at or past this generation —
            // the floor for a write whose body is not a `WriteAnswer` (`update_settings`,
            // `update_project`).
            let generation = before.unwrap_or_else(|| engine.catalog_generation());
            let mut res = (success(op, &body), Json(body)).into_response();
            res.headers_mut()
                .insert(GENERATION, axum::http::HeaderValue::from(generation));
            res
        }
        Err(e) => {
            // The operation and the code — never the request's headers, which carry credentials.
            tracing::debug!(op = op.name, code = %e.code, "operation refused");
            envelope(e)
        }
    }
}

/// Is `caller` refused `op` before anything is decoded? An agent may call an agent operation only
/// while its tool is switched on (UI-SPEC §11.5).
fn refuse_caller(st: &ServerState, caller: &Caller, op: &OpSpec) -> Option<ApiError> {
    let person = matches!(caller, Caller::Ui);
    // The UI's own operations are the person's: a bearer token is not the person.
    if !person && op.audience == Audience::Ui {
        return Some(ApiError::new(
            codes::DENIED,
            "This operation is the app's own; a bearer-token caller may not call it.",
        ));
    }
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

/// How much of a byte answer one read of the file takes.
const CHUNK: usize = 64 * 1024;

/// What a byte answer may do if it is opened as a page rather than drawn by one: nothing. An
/// asset's SVG or HTML would otherwise run as this origin, with the person's session.
pub const BYTES_CSP: &str = "default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'; \
                             media-src 'self'; sandbox";

/// The file a byte operation named, streamed (v2 plan Task 3.4).
///
/// - **Whole by default.** No `Range` (or one this server does not serve — several ranges, a
///   malformed one) is `200` with the whole file, streamed in [`CHUNK`]s: nothing is held in
///   memory, so a large file costs nothing extra.
/// - **One range.** `Range: bytes=a-b` (or `a-`, `-n`) is `206` with `Content-Range`; one that
///   starts past the end is `416` with `Content-Range: bytes */<len>`. `If-Range` that does not
///   match the `ETag` serves the whole file.
/// - **`ETag`** is the served file's stamp — its path, length and modification time — and
///   `If-None-Match` naming it is `304`. A generated file (thumbnail, mesh) is named for its
///   source's stamp, so a changed source is a new file and a new tag.
async fn file(answer: Value, request: &HeaderMap) -> Response {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};

    let Ok(answer) = serde_json::from_value::<FileAnswer>(answer) else {
        return envelope(ApiError::new(codes::INTERNAL, "The answer is not a file."));
    };
    let gone = || {
        envelope(
            ApiError::new(codes::NOT_FOUND, "No such asset.").with_detail(json!(
                "The catalog may have moved on since the id was issued."
            )),
        )
    };
    let Ok(mut f) = tokio::fs::File::open(&answer.path).await else {
        return gone();
    };
    let Ok(meta) = f.metadata().await else {
        return gone();
    };
    let len = meta.len();
    let etag = etag_of(&answer.path, &meta);
    let mut headers = HeaderMap::new();
    let mut put = |name: header::HeaderName, value: &str| {
        if let Ok(v) = axum::http::HeaderValue::from_str(value) {
            headers.insert(name, v);
        }
    };
    put(header::CONTENT_TYPE, &answer.content_type);
    put(header::ETAG, &etag);
    put(header::ACCEPT_RANGES, "bytes");
    put(header::CACHE_CONTROL, "private, no-cache");
    put(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    put(header::CONTENT_SECURITY_POLICY, BYTES_CSP);

    if names_tag(request.get(header::IF_NONE_MATCH), &etag) {
        return (StatusCode::NOT_MODIFIED, headers).into_response();
    }
    let range_applies = match request.get(header::IF_RANGE) {
        None => true,
        Some(v) => v.to_str().is_ok_and(|v| v.trim() == etag),
    };
    let range = request
        .get(header::RANGE)
        .filter(|_| range_applies)
        .and_then(|v| v.to_str().ok())
        .map_or(ByteRange::Whole, |r| ByteRange::parse(r, len));
    let (status, start, count) = match range {
        ByteRange::Whole => (StatusCode::OK, 0, len),
        ByteRange::Unsatisfiable => {
            headers.insert(
                header::CONTENT_RANGE,
                axum::http::HeaderValue::from_str(&format!("bytes */{len}")).expect("ascii header"),
            );
            return (StatusCode::RANGE_NOT_SATISFIABLE, headers).into_response();
        }
        ByteRange::Span(a, b) => {
            headers.insert(
                header::CONTENT_RANGE,
                axum::http::HeaderValue::from_str(&format!("bytes {a}-{b}/{len}"))
                    .expect("ascii header"),
            );
            (StatusCode::PARTIAL_CONTENT, a, b - a + 1)
        }
    };
    headers.insert(header::CONTENT_LENGTH, axum::http::HeaderValue::from(count));
    if start > 0 && f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return envelope(ApiError::new(
            codes::INTERNAL,
            "The file could not be read.",
        ));
    }
    let stream = futures_util::stream::unfold((f, count), |(mut f, left)| async move {
        if left == 0 {
            return None;
        }
        let mut buf = vec![0u8; CHUNK.min(usize::try_from(left).unwrap_or(CHUNK))];
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((
                    Ok::<_, std::io::Error>(Bytes::from(buf)),
                    (f, left - n as u64),
                ))
            }
            Err(e) => Some((Err(e), (f, 0))),
        }
    });
    (status, headers, Body::from_stream(stream)).into_response()
}

/// A strong tag for the served file: its path, length and modification time.
fn etag_of(path: &std::path::Path, meta: &std::fs::Metadata) -> String {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let stamp = format!("{}|{}|{mtime}", path.display(), meta.len());
    let mut h = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&stamp, &mut h);
    format!(
        "\"{:016x}-{:x}\"",
        std::hash::Hasher::finish(&h),
        meta.len()
    )
}

/// Does an `If-None-Match` name `etag` (or `*`)? A weak comparison, as RFC 9110 §13.1.2 asks.
fn names_tag(header: Option<&axum::http::HeaderValue>, etag: &str) -> bool {
    let Some(list) = header.and_then(|v| v.to_str().ok()) else {
        return false;
    };
    list.split(',')
        .map(|t| t.trim().trim_start_matches("W/"))
        .any(|t| t == "*" || t == etag)
}

/// What a `Range` header asks of a file of known length.
#[derive(Debug, PartialEq, Eq)]
pub enum ByteRange {
    /// No range this server serves — several, malformed, another unit: the whole file.
    Whole,
    /// Starts at or past the end: `416`.
    Unsatisfiable,
    /// Inclusive `(first, last)`, clamped to the file.
    Span(u64, u64),
}

impl ByteRange {
    pub fn parse(header: &str, len: u64) -> Self {
        let Some(spec) = header.trim().strip_prefix("bytes=") else {
            return Self::Whole;
        };
        if spec.contains(',') {
            return Self::Whole;
        }
        let Some((a, b)) = spec.trim().split_once('-') else {
            return Self::Whole;
        };
        let (a, b) = (a.trim(), b.trim());
        match (a.is_empty(), b.is_empty()) {
            // `-n`: the last n bytes.
            (true, false) => match b.parse::<u64>() {
                Ok(0) => Self::Unsatisfiable,
                Ok(_) if len == 0 => Self::Unsatisfiable,
                Ok(n) => Self::Span(len - n.min(len), len - 1),
                Err(_) => Self::Whole,
            },
            (false, _) => {
                let Ok(first) = a.parse::<u64>() else {
                    return Self::Whole;
                };
                let last = if b.is_empty() {
                    u64::MAX
                } else {
                    match b.parse::<u64>() {
                        Ok(last) if last >= first => last,
                        _ => return Self::Whole,
                    }
                };
                if first >= len {
                    Self::Unsatisfiable
                } else {
                    Self::Span(first, last.min(len - 1))
                }
            }
            (true, true) => Self::Whole,
        }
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
        | "review_target_missing"
        | "write_failed" => StatusCode::BAD_REQUEST,
        "unauthorized" => StatusCode::UNAUTHORIZED,
        "misdirected_request" => StatusCode::MISDIRECTED_REQUEST,
        codes::DENIED
        | "forbidden_origin"
        | "tool_disabled"
        | "bytes_not_released"
        | "producer_mismatch"
        | "protected_assignment"
        | "vocabulary_policy_denied"
        | "evidence_denied" => StatusCode::FORBIDDEN,
        codes::NOT_FOUND | "asset_not_found" | "job_not_found" => StatusCode::NOT_FOUND,
        codes::CONFLICT
        | "request_conflict"
        | "revision_conflict"
        | "vocabulary_conflict"
        | "producer_not_configured"
        | "project_not_registered"
        | "editor_unavailable"
        | "source_changed"
        | "stage_failed" => StatusCode::CONFLICT,
        codes::TOO_LARGE | "resource_too_large" | "asset_too_large" => {
            StatusCode::PAYLOAD_TOO_LARGE
        }
        "unsupported_media_type" => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        codes::INVALID | "unsupported_evidence" | "vocabulary_term_unknown" => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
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

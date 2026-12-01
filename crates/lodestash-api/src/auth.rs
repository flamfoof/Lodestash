//! Who is calling, and whether the request may be answered at all (v2 spec §6, plan Task 3.2,
//! ADR-0024: the boundary fails closed).
//!
//! **Every request** ([`request_checks`]):
//! - `Host` must name this server as a browser on this machine reaches it — `127.0.0.1:<port>`
//!   or `localhost:<port>` — or the answer is `421 misdirected_request`. A page on another site
//!   that rebinds its own name to 127.0.0.1 sends *its* name as the Host and is refused here (DNS
//!   rebinding). With no port bound yet, nothing is answered.
//! - An `Origin`, when one is sent, must be this server's own origin as the request addressed it
//!   (`http://<Host>`), or the answer is `403 forbidden_origin`.
//!
//! **Every `/v1` request** ([`authenticate`]), then:
//! - `Authorization: Bearer <engine.json token>` is an **agent** (`Caller::Agent`). A bearer that
//!   is not the token is `401`, whatever else the request carries. With it, an
//!   `X-Lodestash-Destination-Token` naming one agent destination's own token is that
//!   destination (`Caller::Destination`, ADR-0043); one that is not a token the engine holds now
//!   is `401` — never read as an agent nothing identifies.
//! - Otherwise the session cookie is **the person** (`Caller::Ui`).
//! - Otherwise `401 unauthorized`.
//! - A cookie-authenticated request that is not a GET or HEAD must carry an `Origin` (CSRF): a
//!   browser sends one on every such request a page of ours makes, so its absence is refused,
//!   `403 forbidden_origin`. (`SameSite=Strict` already keeps other sites' requests from carrying
//!   the cookie; this is the second lock.)
//!
//! `GET /session?code=` ([`exchange`]) is the one route without a caller: it is how the person
//! becomes one.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use lodestash_protocol::{ApiError, Caller};
use serde_json::json;

use crate::routes::envelope;
use crate::session::{cookie_of, set_cookie};
use crate::ServerState;

type Shared = Arc<ServerState>;

/// The authority the request addressed: the `Host` header, or an HTTP/2 request's `:authority`.
fn authority(req: &Request) -> Option<String> {
    req.headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or_else(|| req.uri().authority().map(|a| a.to_string()))
        .map(|a| a.to_ascii_lowercase())
}

/// `Host` names this server; any `Origin` is its own.
pub(crate) async fn request_checks(State(st): State<Shared>, req: Request, next: Next) -> Response {
    let host = authority(&req);
    let ours = st.port().is_some_and(|port| {
        host.as_deref()
            .is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"))
    });
    if !ours {
        return envelope(
            ApiError::new(
                "misdirected_request",
                "This server answers only requests addressed to it on this machine.",
            )
            .with_detail(json!("Use http://127.0.0.1:<port> from engine.json.")),
        );
    }
    if let Some(origin) = req.headers().get(header::ORIGIN) {
        let same = origin
            .to_str()
            .ok()
            .map(str::to_ascii_lowercase)
            .zip(host)
            .is_some_and(|(origin, host)| origin == format!("http://{host}"));
        if !same {
            return envelope(ApiError::new(
                "forbidden_origin",
                "Requests must come from this server's own origin.",
            ));
        }
    }
    next.run(req).await
}

/// The header an agent caller names its agent destination by, with that destination's own token
/// (ADR-0043): `lodestash-mcp` sends the token its host presented. Read only beside a valid
/// bearer token; the person's session ignores it.
pub(crate) const DESTINATION_TOKEN_HEADER: &str = "x-lodestash-destination-token";

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

/// Who is calling, or the refusal: the rules in the module docs.
pub(crate) fn caller_of(
    st: &ServerState,
    method: &Method,
    headers: &HeaderMap,
) -> Result<Caller, ApiError> {
    let unauthorized = || {
        ApiError::new("unauthorized", "Missing or invalid credentials.")
            .with_detail(json!("Send the bearer token from engine.json."))
    };
    let caller = match bearer(headers) {
        Some(token) if st.token_matches(token) => match headers.get(DESTINATION_TOKEN_HEADER) {
            None => Caller::Agent,
            // A destination's own token that is not one now (revoked, its destination removed)
            // is refused, never read as no token: its host must not fall back to the shared
            // consent.
            Some(presented) => match presented
                .to_str()
                .ok()
                .and_then(|t| st.engine().agent_destination(t))
            {
                Some(destination) => Caller::Destination(destination),
                None => {
                    return Err(ApiError::new(
                        "unauthorized",
                        "This agent destination's token is not one the app knows.",
                    )
                    .with_detail(json!(
                        "It was regenerated or taken away, or its destination removed, in \
                         Settings ▸ Model Context Protocol."
                    )))
                }
            },
        },
        Some(_) => return Err(unauthorized()),
        None => match cookie_of(headers) {
            Some(session) if st.sessions().knows(&session) => Caller::Ui,
            _ => return Err(unauthorized()),
        },
    };
    let safe = matches!(*method, Method::GET | Method::HEAD);
    if matches!(caller, Caller::Ui) && !safe && !headers.contains_key(header::ORIGIN) {
        return Err(ApiError::new(
            "forbidden_origin",
            "A request made with the session cookie must say which origin sent it.",
        ));
    }
    Ok(caller)
}

/// Establish the caller, or refuse.
pub(crate) async fn authenticate(
    State(st): State<Shared>,
    mut req: Request,
    next: Next,
) -> Response {
    match caller_of(&st, req.method(), req.headers()) {
        Ok(caller) => {
            req.extensions_mut().insert(caller);
            next.run(req).await
        }
        Err(refused) => envelope(refused),
    }
}

/// Count the request as activity for as long as its handler runs (`--background`'s idle exit).
pub(crate) async fn activity(State(st): State<Shared>, req: Request, next: Next) -> Response {
    let _busy = st.busy();
    next.run(req).await
}

/// `GET /session?code=` — spend a one-time code for the session cookie, then go to the UI.
pub(crate) async fn exchange(
    State(st): State<Shared>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(session) = query.get("code").and_then(|c| st.sessions().redeem(c)) else {
        return envelope(
            ApiError::new(
                "unauthorized",
                "This sign-in link is unknown, already used or expired.",
            )
            .with_detail(json!("Open Lodestash again for a new one.")),
        );
    };
    (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, "/".to_string()),
            (header::SET_COOKIE, set_cookie(&session)),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::REFERRER_POLICY, "no-referrer".to_string()),
        ],
    )
        .into_response()
}

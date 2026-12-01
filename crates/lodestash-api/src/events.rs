//! `GET /v1/events` — the change feed (v2 spec §6, plan Task 3.3; ADR-0016). A server-sent event
//! stream, the adapter's own route rather than a catalog operation: it is a stream, not an answer.
//!
//! - `status` — the engine's status (`GET /v1/status`'s body), first on connect and again
//!   whenever it changes.
//! - `changed` — `{catalog_gen, jobs_gen, config_gen, origins}` from the engine's change bus, at
//!   most one per publication window (250 ms). Generations and origins only: nothing in a payload
//!   names an operation, an asset or a setting, so one stream serves both callers and an agent
//!   learns nothing it could not learn by polling the reads it may make.
//! - `drop` — the app window's drag-in (UI-SPEC §0.6), `{over, id}`: whether files are being
//!   dragged over it, and the id of the drop waiting for an answer (`null`: none). **The UI
//!   session's only** — sent first on connect when either is set, then on every change — and never
//!   a path: the UI reads those with `dropped_paths`, which is its alone too.
//! - a `: heartbeat` comment every 15 s, so a dead connection is noticed.
//!
//! **A slow consumer is dropped, never buffered for.** Events reach the response through a small
//! bounded queue. When the queue is full — the client stopped reading, and whatever buffers sit
//! between (the socket's included) are full too — the feed stops: the queue is discarded, the
//! stream ends, and the client reconnects and re-reads what it shows. Nothing grows without bound
//! on its account.

use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::header;
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use lodestash_engine::{ChangeRecvError, ChangedEvent};
use serde_json::{json, Value};

use crate::ServerState;

/// How often the feed says it is alive.
pub const HEARTBEAT: Duration = Duration::from_secs(15);
/// Events one connection may have waiting; one more and it is dropped.
pub const QUEUE: usize = 16;
/// How often the engine's status is compared with the last one sent.
const STATUS_POLL: Duration = Duration::from_millis(250);

/// The feed's timing, settable so a test need not wait fifteen seconds for a heartbeat.
#[derive(Debug, Clone, Copy)]
pub struct EventTiming {
    pub heartbeat: Duration,
    pub queue: usize,
}

impl Default for EventTiming {
    fn default() -> Self {
        Self {
            heartbeat: HEARTBEAT,
            queue: QUEUE,
        }
    }
}

/// `drop`: whether a drag is over the window, and the pending drop's id — nothing else.
fn drop_event(s: &lodestash_engine::ops::DropSignal) -> Event {
    let data = json!({ "over": s.over, "id": s.pending });
    Event::default().event("drop").data(data.to_string())
}

/// `changed`: the generations and who moved them — nothing else.
fn changed(e: &ChangedEvent) -> Event {
    let data = json!({
        "catalog_gen": e.catalog_gen,
        "jobs_gen": e.jobs_gen,
        "config_gen": e.config_gen,
        "origins": e.origins,
    });
    Event::default().event("changed").data(data.to_string())
}

pub(crate) async fn events(
    State(st): State<Arc<ServerState>>,
    caller: Option<axum::Extension<lodestash_protocol::Caller>>,
) -> Response {
    // A caller this route was not told about is an agent: the redacted status (ADR-0024).
    let caller = caller.map_or(lodestash_protocol::Caller::Agent, |c| c.0);
    // The stream is activity for as long as it is open (`--background`'s idle exit).
    let busy = st.busy();
    let timing = st.event_timing();
    let engine = st.engine().clone();
    let mut bus = engine.subscribe();
    // The window's drag-in is the person's: an agent's stream never hears of it.
    let mut ui = matches!(caller, lodestash_protocol::Caller::Ui);
    let mut drops = engine.drop_signal();
    let (tx, rx) = tokio::sync::mpsc::channel::<Event>(timing.queue.max(1));
    let dropped = Arc::new(AtomicBool::new(false));
    let drop_flag = dropped.clone();
    tokio::spawn(async move {
        // A tick missed while this task could not run is skipped, never caught up in a burst:
        // after a stall (a loaded machine) a burst of heartbeats filled a reading client's queue
        // before it could drain, and dropped it as if it had stopped reading (KANBAN R16). One
        // heartbeat says "alive" as well as ten.
        let mut status = tokio::time::interval(STATUS_POLL);
        status.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let start = tokio::time::Instant::now() + timing.heartbeat;
        let mut heartbeat = tokio::time::interval_at(start, timing.heartbeat);
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last: Option<Value> = None;
        if ui {
            let now = *drops.borrow_and_update();
            if now != Default::default() && tx.try_send(drop_event(&now)).is_err() {
                drop_flag.store(true, Ordering::SeqCst);
                return;
            }
        }
        loop {
            let event = tokio::select! {
                // The client went away: stop listening.
                _ = tx.closed() => return,
                got = bus.recv() => match got {
                    Ok(e) => changed(&e),
                    // This connection fell a whole channel behind: it is not keeping up.
                    Err(ChangeRecvError::Lagged(_)) => break,
                    Err(ChangeRecvError::Closed) => return,
                },
                _ = status.tick() => {
                    let now = engine.status_for(&caller);
                    if last.as_ref() == Some(&now) {
                        continue;
                    }
                    let data = now.to_string();
                    last = Some(now);
                    Event::default().event("status").data(data)
                }
                changed = drops.changed(), if ui => match changed {
                    Ok(()) => drop_event(&drops.borrow_and_update()),
                    // The engine is gone: no more drops to say.
                    Err(_) => {
                        ui = false;
                        continue;
                    }
                },
                _ = heartbeat.tick() => Event::default().comment("heartbeat"),
            };
            if tx.try_send(event).is_err() {
                break;
            }
        }
        // Full, or fallen behind: the consumer is dropped, its queue with it.
        drop_flag.store(true, Ordering::SeqCst);
    });
    let stream =
        futures_util::stream::unfold((rx, dropped, busy), |(mut rx, dropped, busy)| async move {
            if dropped.load(Ordering::SeqCst) {
                return None;
            }
            let event = rx.recv().await?;
            if dropped.load(Ordering::SeqCst) {
                return None;
            }
            Some((Ok::<_, Infallible>(event), (rx, dropped, busy)))
        });
    ([(header::CACHE_CONTROL, "no-store")], Sse::new(stream)).into_response()
}

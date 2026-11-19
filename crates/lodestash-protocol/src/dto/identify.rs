//! The Identify screen (UI-SPEC §3; v2 P7 API plan, slice 3): the backlog as a job, its progress,
//! the person's confirmation, and what a cloud run would cost — and the typed [`JobStatus`] every
//! job operation answers.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One job (ENGINE-API §3 `Job`) — what `get_job_status`, `cancel_job` and the operations that
/// start a job answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct JobStatus {
    pub job_id: String,
    pub kind: String,
    /// awaiting_approval | queued | running | done | error | cancelled.
    pub state: String,
    /// One line saying what the job is.
    pub summary: String,
    /// 0–1; `0` while the amount of work is not known.
    pub progress: f32,
    /// What the job produced, once `done`; `null` before.
    pub result: Option<Value>,
    /// Why it failed — a string exactly when `state` is `error`.
    pub error: Option<String>,
    /// What an approval shows beyond the summary (`write_tags`: the diff).
    pub detail: Option<Value>,
}

/// `identify_backlog`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct IdentifyBacklogArgs {
    /// Only this library's unidentified assets (`library_counts` ids); absent: the whole backlog.
    pub library_id: Option<i64>,
}

/// One library's share of the backlog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LibraryBacklog {
    pub id: i64,
    pub name: String,
    /// Live assets still unidentified.
    pub remaining: usize,
}

/// `identify_progress`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct IdentifyProgress {
    /// An appraisal pass the person or an agent asked for is running now.
    pub active: bool,
    /// The running (or last) pass's counters; `total: 0` while it is not known.
    pub done: u64,
    pub total: u64,
    /// Assets the cloud tagger could not tag in that pass.
    pub failed: u64,
    /// Live assets still unidentified, in all.
    pub remaining: usize,
    /// The same, per library — every library, a cleared one with `0`.
    pub libraries: Vec<LibraryBacklog>,
}

/// `set_confirmed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SetConfirmedArgs {
    pub asset_ids: Vec<i64>,
    /// `true`: the person checked these. `false`: back to the status the appraisal earned.
    pub on: bool,
}

/// `cloud_run_estimate` — whether an Identify run would spend money, and on how much
/// (AI-PIPELINE §5.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CloudEstimate {
    /// Ask before running: cloud tagging is configured and its endpoint is not known to be free.
    /// `false`: the run is local, or free — the other fields are then `0` / `null`.
    pub confirm: bool,
    /// Assets waiting for tags.
    pub queued: usize,
    /// API calls the run would make: the queue, bounded by the per-run cap.
    pub calls: usize,
    /// The cap, not the queue, is what bounds this run.
    pub capped: bool,
    /// The endpoint that would be billed.
    pub endpoint: Option<String>,
    pub model: Option<String>,
}

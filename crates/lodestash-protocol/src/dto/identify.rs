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
    /// Live assets an appraisal stage has failed on and will not try again by itself
    /// (`stage_failures` lists them; `retry_failed_stages` retries). They are still in
    /// `remaining`. (Optional in the schema, as the next field is, so a shape built before they
    /// existed still fits; always sent.)
    #[serde(default)]
    pub failed_assets: usize,
    /// The same, per stage and kind of failure.
    #[serde(default)]
    pub stage_failures: Vec<StageFailureCount>,
    /// The person paused identification (`pause_identify`) in this session: no model stage
    /// starts until `resume_identify`. A restart is not paused. (Optional in the schema, as the
    /// next two are; always sent.)
    #[serde(default)]
    pub paused: bool,
    /// Assets appraised per minute, over recent unpaused work. `null` is **unknown**: there is
    /// no basis yet — fewer than three assets, or under ten seconds of work, in the last five
    /// minutes. Nothing is guessed.
    #[serde(default)]
    pub throughput_per_min: Option<f64>,
    /// How long what is left would take at that rate, in seconds; `null` whenever the rate is
    /// unknown. Failed assets are not counted as left: nothing retries them by itself.
    #[serde(default)]
    pub eta_seconds: Option<u64>,
}

/// One appraisal stage's failure for one asset (DATA-MODEL §8.1): the stage could not do its
/// work, said so, and wrote nothing else. The asset is out of that stage's queue until its file
/// changes, its library is seen again (`unreachable`), or the person retries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageFailureInfo {
    /// metrics | dependencies | preview | audio_embed | audio_tags | visual_embed | tags.
    pub stage: String,
    /// unreachable (the file, its library folder or its package is not there) | unreadable (it
    /// is there and could not be used) | failed (the stage itself produced nothing).
    pub kind: String,
    /// One line saying what happened.
    pub reason: String,
    /// How many times the stage has tried since the failure was last cleared.
    pub attempts: i64,
    /// When it last tried, Unix seconds.
    pub failed_at: i64,
}

/// How many live assets have a failure of one kind in one stage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageFailureCount {
    pub stage: String,
    pub kind: String,
    pub count: usize,
}

/// `stage_failures`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageFailuresArgs {
    /// Only this stage's failures (`StageFailureInfo.stage`); absent: every stage's.
    pub stage: Option<String>,
    /// Rows to return (default 200, maximum 1000).
    pub limit: Option<usize>,
}

/// One row of `stage_failures`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageFailureRow {
    pub asset_id: i64,
    /// The asset's name.
    pub name: String,
    #[serde(flatten)]
    pub failure: StageFailureInfo,
}

/// `stage_failures` — what appraisal has failed on, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageFailureList {
    /// Live assets with at least one failure — all of them, not only the rows returned.
    pub failed_assets: usize,
    /// Per stage and kind, over all of them.
    pub counts: Vec<StageFailureCount>,
    pub failures: Vec<StageFailureRow>,
}

/// `retry_failed_stages` — exactly one of `asset_ids` and `all` says which assets.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RetryStagesArgs {
    /// Retry these assets' failed stages.
    pub asset_ids: Option<Vec<i64>>,
    /// `true`: retry every asset's. Never implied — a request naming neither is refused.
    pub all: Option<bool>,
    /// Only this stage (`StageFailureInfo.stage`); absent: every failed stage of those assets.
    pub stage: Option<String>,
}

/// `set_confirmed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SetConfirmedArgs {
    pub asset_ids: Vec<i64>,
    /// `true`: the person checked these. `false`: back to the status the appraisal earned.
    pub on: bool,
}

/// `set_appraise_focus` (UI-SPEC §3): where the person is looking, so appraisal reaches it
/// first. Order only: every unidentified asset stays in the queue.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AppraiseFocusArgs {
    /// The assets on screen now, in the order they are drawn — appraised first. At most 500.
    #[serde(default)]
    pub visible: Vec<i64>,
    /// The rest of what the person is browsing (the page around the screen), in its own order —
    /// appraised next. At most 500. Both empty: newest first again.
    #[serde(default)]
    pub filtered: Vec<i64>,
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

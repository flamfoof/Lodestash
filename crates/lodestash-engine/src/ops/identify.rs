//! The Identify screen's operations (v2 P7 API plan, slice 3).
//!
//! Nothing here sends anything anywhere: the backlog kick runs the same appraisal plan every
//! other kick runs (ADR-0026), with the egress rules where they have always been decided
//! (`egress.rs`, ADR-0020); the estimate reads the config and counts a queue.

use lodestash_core::types::AssetStatus;
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use lodestash_core::catalog::{AppraiseFocus, CatalogReader, StageFailure, StageKey};

use super::{core_err, invalid};
use crate::jobs::{Job, JobState};
use crate::read_sql::{LibraryQuery, LibrarySort};
use crate::writer::Op;
use crate::{Engine, Origin};

/// The most ids one tier of the appraisal focus keeps (UI-SPEC §3: the list is inlined into every
/// queue query).
pub(crate) const FOCUS_CAP: usize = 500;

/// The label of the whole-backlog job — also how a second request finds the one already there.
const WHOLE_BACKLOG: &str = "Identify the backlog";

/// A new pass refused because the person paused identification (v2 P8 Task 7).
fn paused_refusal() -> ApiError {
    ApiError::new(
        codes::CONFLICT,
        "Identification is paused. Resume it to start a pass.",
    )
}

/// A job as its typed wire shape.
pub(crate) fn job_status(job: &Job) -> Result<JobStatus, ApiError> {
    serde_json::from_value(job.to_wire()).map_err(|e| {
        tracing::error!(%e, "a job does not fit its declared shape");
        ApiError::new(codes::INTERNAL, "The job could not be reported.")
    })
}

/// The unidentified live assets of one library (or of all), and how many there are — the
/// Library's own query (`read_sql`), so a count polled through a pass reads no snapshot.
fn backlog(
    cat: &CatalogReader,
    library_id: Option<i64>,
    limit: usize,
) -> Result<(Vec<i64>, usize), ApiError> {
    let page = crate::read_sql::query(
        cat,
        &LibraryQuery {
            statuses: vec![AssetStatus::Discovered, AssetStatus::Indexed],
            source_ids: library_id.into_iter().collect(),
            sort: LibrarySort::Default,
            limit,
            // The backlog is a count the Identify screen states: never a lower bound.
            exact_total: true,
            ..Default::default()
        },
        &Default::default(),
    )
    .map_err(core_err)?;
    Ok((page.ids, page.total))
}

/// A recorded failure as the wire says it.
pub(crate) fn failure_info(f: StageFailure) -> StageFailureInfo {
    StageFailureInfo {
        stage: f.stage,
        kind: f.kind,
        reason: f.reason,
        attempts: f.attempts,
        failed_at: f.failed_at,
    }
}

/// How many live assets have failed, and how, per stage.
fn failure_counts(cat: &CatalogReader) -> Result<(usize, Vec<StageFailureCount>), ApiError> {
    let assets = cat.failed_asset_count().map_err(core_err)?.max(0) as usize;
    let counts = cat
        .stage_failure_counts()
        .map_err(core_err)?
        .into_iter()
        .map(|(stage, kind, count)| StageFailureCount {
            stage,
            kind,
            count: count.max(0) as usize,
        })
        .collect();
    Ok((assets, counts))
}

/// The stage a request names, or `invalid` saying which names there are.
fn stage_named(name: Option<&str>) -> Result<Option<StageKey>, ApiError> {
    name.map(|name| {
        StageKey::parse(name).ok_or_else(|| {
            let known: Vec<&str> = StageKey::ALL.iter().map(|s| s.as_str()).collect();
            invalid(format!(
                "unknown stage {name:?} — one of {}",
                known.join(", ")
            ))
        })
    })
    .transpose()
}

impl Engine {
    /// `stage_failures` — what appraisal has failed on (DATA-MODEL §8.1).
    pub(crate) fn stage_failures(
        &self,
        args: StageFailuresArgs,
    ) -> Result<StageFailureList, ApiError> {
        let stage = stage_named(args.stage.as_deref())?;
        let limit = args.limit.unwrap_or(200).clamp(1, 1000);
        self.with_reader(|cat| {
            let (failed_assets, counts) = failure_counts(cat)?;
            let failures = cat
                .list_stage_failures(stage, limit)
                .map_err(core_err)?
                .into_iter()
                .map(|(f, name)| StageFailureRow {
                    asset_id: f.asset_id,
                    name,
                    failure: failure_info(f),
                })
                .collect();
            Ok(StageFailureList {
                failed_assets,
                counts,
                failures,
            })
        })
    }

    /// `retry_failed_stages` — the person's retry (ADR-0028). It only forgets the failures: the
    /// assets' queue flags were never cleared, so the next pass — a kick or the idle lane —
    /// takes them up again.
    ///
    /// Which assets is said outright: `asset_ids`, or `all: true`. A request naming neither (or
    /// both) is refused — an absent field never widens a write (ADR-0024).
    pub(crate) fn retry_failed_stages(
        &self,
        args: RetryStagesArgs,
    ) -> Result<WriteAnswer, ApiError> {
        let stage = stage_named(args.stage.as_deref())?;
        let ids = match (args.asset_ids, args.all.unwrap_or(false)) {
            (Some(ids), false) if !ids.is_empty() => Some(ids),
            (None, true) => None,
            (Some(_), true) => {
                return Err(invalid("name asset_ids or all: true, not both"));
            }
            _ => {
                return Err(invalid(
                    "say which assets to retry: asset_ids (not empty), or all: true",
                ));
            }
        };
        self.person(
            Op::RetryStageFailures { ids, stage },
            ("write_failed", "The retry was not recorded."),
        )
    }

    /// `identify_backlog` — one appraisal pass as a job. The whole backlog, or one library's.
    ///
    /// The pass is bounded (the writer never holds every other write for the length of a
    /// library), so the job ends when the pass does and says what it changed; what is left is
    /// `identify_progress.remaining`, and the next kick — or the idle lane — takes it.
    pub(crate) fn identify_backlog(
        &self,
        args: IdentifyBacklogArgs,
    ) -> Result<JobStatus, ApiError> {
        if self.identify_shared().is_paused() {
            return Err(paused_refusal());
        }
        self.start_backlog(args.library_id, false)
    }

    /// Start a backlog pass as a job. `fresh`: always a new job — resume's restart, which may
    /// arrive while the pass the pause cut short is still winding down, and queues behind it on
    /// the writer.
    fn start_backlog(&self, library_id: Option<i64>, fresh: bool) -> Result<JobStatus, ApiError> {
        let (label, asset_ids) = match library_id {
            None => (WHOLE_BACKLOG.to_string(), None),
            Some(id) => {
                let (name, ids) = self.with_library_reader(|cat| {
                    cat.consistent(|cat| {
                        let name = cat
                            .source_infos()
                            .map_err(core_err)?
                            .into_iter()
                            .find(|s| s.id == id)
                            .map(|s| s.name)
                            .ok_or_else(|| {
                                ApiError::new(codes::NOT_FOUND, format!("no library has id {id}"))
                            })?;
                        Ok((name, backlog(cat, Some(id), usize::MAX >> 1)?.0))
                    })
                    .map_err(core_err)?
                })?;
                (format!("Identify {name}"), Some(ids))
            }
        };
        // One job per piece of work: asking again while it waits or runs answers that job.
        if let Some(running) = self.jobs().list().into_iter().find(|j| {
            !fresh && j.kind == "identify" && j.label == label && !j.state().is_terminal()
        }) {
            return job_status(&running);
        }
        // Cancellable: its Stop ends the pass at the next asset (v2 P8 Task 7).
        let job = self
            .jobs()
            .create("identify", label, Origin::User, JobState::Queued, true);
        crate::throughput::lock(&self.identify_shared().backlog).running =
            Some((job.clone(), library_id));
        let (engine, carried) = (self.clone(), job.clone());
        // The pass is bounded but long; the caller polls the job rather than wait for it.
        std::thread::spawn(move || {
            let op = match asset_ids {
                None => Op::IdentifyBacklog {
                    job: carried.clone(),
                },
                // A library's backlog is a whole-library kick: it keeps the stage failures.
                Some(asset_ids) => Op::IdentifyIds {
                    asset_ids,
                    set: crate::writer::IdentifySet::Backlog,
                    job: Some(carried.clone()),
                },
            };
            if let Err(e) = engine.writer().run_as(op, Origin::User) {
                carried.fail(e.to_string());
            }
        });
        job_status(&job)
    }

    /// `pause_identify` — the person's pause, for this session (v2 P8 Task 7). No model stage
    /// starts while it holds; a running pass stops at its next asset; the idle lane measures and
    /// identifies nothing. A backlog pass it cuts short is remembered for `resume_identify`.
    /// Pausing twice is pausing once.
    pub(crate) fn pause_identify(&self) -> Result<IdentifyProgress, ApiError> {
        use std::sync::atomic::Ordering::Relaxed;
        let shared = self.identify_shared();
        if !shared.paused.swap(true, Relaxed) {
            // Time spent paused is not time identification took: the next rate needs a new basis.
            crate::throughput::lock(&shared.meter).reset();
            let mut backlog = crate::throughput::lock(&shared.backlog);
            if let Some((job, library)) = &backlog.running {
                if !job.state().is_terminal() {
                    backlog.interrupted = Some(*library);
                }
            }
            drop(backlog);
            self.jobs().progressed();
        }
        self.identify_progress()
    }

    /// `resume_identify` — lift the pause; a backlog pass it cut short starts again. Resuming
    /// what is not paused changes nothing.
    pub(crate) fn resume_identify(&self) -> Result<IdentifyProgress, ApiError> {
        use std::sync::atomic::Ordering::Relaxed;
        let shared = self.identify_shared();
        if shared.paused.swap(false, Relaxed) {
            crate::throughput::lock(&shared.meter).reset();
            let interrupted = crate::throughput::lock(&shared.backlog).interrupted.take();
            if let Some(library) = interrupted {
                self.start_backlog(library, true)?;
            }
            self.jobs().progressed();
        }
        self.identify_progress()
    }

    /// `identify_progress`.
    pub(crate) fn identify_progress(&self) -> Result<IdentifyProgress, ApiError> {
        use std::sync::atomic::Ordering::Relaxed;
        let (libraries, remaining) = self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let libraries = cat
                    .source_infos()
                    .map_err(core_err)?
                    .into_iter()
                    .map(|s| {
                        Ok(LibraryBacklog {
                            remaining: backlog(cat, Some(s.id), 1)?.1,
                            id: s.id,
                            name: s.name,
                        })
                    })
                    .collect::<Result<Vec<_>, ApiError>>()?;
                Ok((libraries, backlog(cat, None, 1)?.1))
            })
            .map_err(core_err)?
        })?;
        let shared = self.identify_shared();
        let p = &shared.progress;
        let (failed_assets, stage_failures) = self.with_reader(failure_counts)?;
        // Assets a stage has stopped on — failed, or with nothing to draw — are not work to do.
        let stopped = self
            .with_reader(|cat| cat.stopped_asset_count().map_err(core_err))?
            .max(0) as usize;
        let throughput_per_min =
            crate::throughput::lock(&shared.meter).per_minute(std::time::Instant::now());
        Ok(IdentifyProgress {
            paused: shared.is_paused(),
            throughput_per_min,
            // What a pass will take up: failed assets wait for the person, not for the rate.
            eta_seconds: crate::throughput::eta_seconds(
                remaining.saturating_sub(stopped),
                throughput_per_min,
            ),
            failed_assets,
            stage_failures,
            active: self.pump_active(),
            done: p.done.load(Relaxed),
            total: p.total.load(Relaxed),
            failed: p.failed.load(Relaxed),
            remaining,
            libraries,
        })
    }

    /// `set_confirmed` — the one status a person sets.
    pub(crate) fn confirm(&self, args: SetConfirmedArgs) -> Result<WriteAnswer, ApiError> {
        self.person(
            Op::SetConfirmed {
                ids: args.asset_ids,
                on: args.on,
            },
            ("write_failed", "The confirmation was not saved."),
        )
    }

    /// `set_appraise_focus` (UI-SPEC §3): the screen's assets, then the rest of what is browsed,
    /// go first in the next pass's queues. Shared state, never a writer command — browsing must
    /// not wait behind a running pass — and order only. Each tier is cut to [`FOCUS_CAP`]: the
    /// ids are inlined into every queue query, and a hint needs no more.
    pub(crate) fn appraise_focus(&self, args: AppraiseFocusArgs) -> Result<Done, ApiError> {
        let cap = |mut ids: Vec<i64>| {
            ids.truncate(FOCUS_CAP);
            ids
        };
        self.set_appraise_focus(AppraiseFocus {
            visible: cap(args.visible),
            filtered: cap(args.filtered),
        });
        Ok(Done {})
    }

    /// `cloud_run_estimate` (AI-PIPELINE §5.1): would an Identify run spend money, and on how
    /// many assets? An endpoint not known to be free counts as paid — the safe direction for a
    /// guard whose job is to ask before spending.
    pub(crate) fn cloud_estimate(&self) -> Result<CloudEstimate, ApiError> {
        let (configured, endpoint, model, cap) = self.config_store().read(|c| {
            (
                c.api_tagging_enabled && !c.api_key.trim().is_empty() && c.api_model.is_some(),
                c.api_base_url.clone(),
                c.api_model.clone(),
                c.api_max_per_run as usize,
            )
        });
        if !configured || lodestash_ai::openai::is_free_endpoint(&endpoint) {
            return Ok(CloudEstimate {
                confirm: false,
                queued: 0,
                calls: 0,
                capped: false,
                endpoint: None,
                model: None,
            });
        }
        // An error, never a zero: a queue that cannot be counted must not read as a free run.
        let queued = self.with_library_reader(|cat| {
            cat.count_needing_tags()
                .map(|n| n.max(0) as usize)
                .map_err(|e| {
                    ApiError::new(
                        codes::UNAVAILABLE,
                        format!("the tagging queue could not be counted: {e}"),
                    )
                })
        })?;
        // One call per asset, so the cap and the queue together are the ceiling.
        let capped = cap != 0 && queued > cap;
        Ok(CloudEstimate {
            confirm: true,
            queued,
            calls: if capped { cap } else { queued },
            capped,
            endpoint: Some(endpoint),
            model,
        })
    }
}

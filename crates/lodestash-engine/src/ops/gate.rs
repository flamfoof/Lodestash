//! The approval gate (ENGINE-API §2 "Server-side confirmation", MCP-AND-ENGINES §5): an agent's
//! side-effecting request is a job `awaiting_approval` and nothing happens until the person at the
//! machine approves it; a denial is final. The job is in the one registry, so the tray shows it;
//! the work it would do waits here, beside it, until then.
//!
//! The person's own request is not gated — confirming one's own click would be theatre — and runs
//! through the same code an approval runs, so what happens cannot differ between the two.

use std::path::PathBuf;
use std::sync::Arc;

use lodestash_protocol::dto::{ExportArgs, ImportRequest, TagBatchRequest};
use lodestash_protocol::Caller;
use serde_json::Value;

use super::{is_person, lock, origin_of};
use crate::jobs::{Job, JobState};
use crate::Engine;

/// What an approval sets going.
pub(crate) enum Parked {
    /// An export and its checked destination.
    Export(ExportArgs, PathBuf),
    /// An import (only the assets that were new when it was asked) and its target project.
    Import(ImportRequest, i64),
    /// A `write_tags` request and the digest its receipt is keyed by.
    TagBatch(TagBatchRequest, String),
}

impl Engine {
    /// Register a job for `parked` work: parked on the gate for an agent, run now for the person.
    pub(crate) fn gate(
        &self,
        caller: &Caller,
        kind: &str,
        label: String,
        detail: Option<Value>,
        parked: Parked,
    ) -> Arc<Job> {
        let state = if is_person(caller) {
            JobState::Queued
        } else {
            JobState::AwaitingApproval
        };
        let job = self
            .jobs()
            .create(kind, label, origin_of(caller), state, true);
        if let Some(detail) = detail {
            job.set_detail(detail);
        }
        if is_person(caller) {
            self.set_going(job.clone(), parked);
        } else {
            lock(&self.agents().gate).insert(job.id.clone(), parked);
        }
        job
    }

    /// The parked work of `job_id`, while it is still waiting.
    pub(crate) fn parked<T>(
        &self,
        f: impl FnOnce(&std::collections::HashMap<String, Parked>) -> T,
    ) -> T {
        f(&lock(&self.agents().gate))
    }

    /// The person approved: set the parked work going on a worker thread. Unknown or already
    /// decided job ids are a no-op.
    pub fn approve_job(&self, job_id: &str) {
        let Some(job) = self.jobs().get(job_id) else {
            return;
        };
        if job.state() != JobState::AwaitingApproval {
            return;
        }
        if let Some(parked) = lock(&self.agents().gate).remove(job_id) {
            self.set_going(job, parked);
        }
    }

    /// The person said no. The work is dropped and the job cancelled — for good.
    pub fn deny_job(&self, job_id: &str) {
        lock(&self.agents().gate).remove(job_id);
        if let Some(job) = self.jobs().get(job_id) {
            if job.state() == JobState::AwaitingApproval {
                job.set_state(JobState::Cancelled);
            }
        }
    }

    /// Set approved (or the person's own) work going.
    ///
    /// **What the caller is about to be told is true before this returns.** The job has left
    /// `awaiting_approval`, and an import is *in the plugin's queue*: both used to happen on the
    /// worker thread, after the answer had gone — so a plugin poll that followed an accepted
    /// import at once found nothing, and an approval could answer a job still "awaiting". An
    /// import's enqueue is one read and a push, so it runs here; the long work (a copy, a tag
    /// batch through the writer) goes to a worker.
    fn set_going(&self, job: Arc<Job>, parked: Parked) {
        if job.state() == JobState::AwaitingApproval {
            job.set_state(JobState::Queued);
        }
        let engine = self.clone();
        match parked {
            Parked::Import(req, project_id) => self.enqueue_import(job, req, project_id),
            Parked::Export(req, dest) => {
                std::thread::spawn(move || engine.run_export(job, req, dest));
            }
            Parked::TagBatch(req, digest) => {
                std::thread::spawn(move || engine.run_tag_batch(job, req, digest));
            }
        }
    }
}

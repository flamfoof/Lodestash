//! The cloud tag stage: one OpenAI-compatible request per asset, behind the egress gate, with
//! backoff, a per-run cap and — only when a local VLM is configured — a local fallback
//! (AI-PIPELINE §5.1). Without one, a failed asset stays queued and the pass stops.
use lodestash_core::catalog::{Catalog, StageKey};

use super::fault::{note, StageFault};
use super::plan::{PassCtl, Scope};
use super::resolve::resolve_job_path;
use super::tag::{
    picture_zero_shot, store_fresh_vectors, stored_picture_vectors, tag_batch, tag_preview_with,
    write_groups,
};

/// Tag dirty **visual** assets through an OpenAI-compatible cloud VLM (AI-PIPELINE §5). One call per
/// asset — a capable cloud model holds the schema, so no local caption pre-step. Single pass (no
/// weight-residency concern), over the generic tag queue — which never holds audio (review B5).
/// The queue advances without pretending: an asset with nothing to send — unreachable, or no
/// preview can be made of it — is recorded as failed (ADR-0028), where it used to be finished
/// with an empty tag set.
pub fn drain_api_tags(
    cat: &mut Catalog,
    // The consent this pass runs under. Taken from the caller rather than re-read here: the gate
    // below decides whether any bytes leave, and a pass must be judged by the settings it was
    // started with, not by whatever the file says by the time it reaches this line.
    cfg: &crate::config::AppConfig,
    tagger: &lodestash_ai::openai::OpenAiTagger,
    fallback: Option<&dyn lodestash_ai::tagger::Tagger>,
    zero_shot: Option<&lodestash_ai::image_tags::ImageZeroShot>,
    max_assets: u32,
    workspace_dir: Option<&std::path::Path>,
    cache_dir: Option<&std::path::Path>,
    progress: &crate::jobs::JobProgress,
    // Confined to the pass's scope, exactly as [`super::drain_tags`] is. Without it an
    // `identify_asset(ids)` routed to the cloud would take the front of the **global** queue
    // instead of the ids asked about — the same defect already fixed once on the local path, and
    // far more expensive here because every wrong asset is a paid API call.
    scope: &Scope,
    // Stop and Pause, asked before each asset (v2 P8 Task 7).
    ctl: &PassCtl<'_>,
) {
    use lodestash_ai::openai::ApiError;
    use lodestash_ai::tagger::{TagInput, Tagger};
    use std::sync::atomic::Ordering;
    const BATCH: usize = 16;
    const TAG_PX: u32 = 384;
    // Asked once, before a single preview is rendered or a request built (v1 plan S10): a remote
    // endpoint without consent for image bytes means this pass makes no outbound request at all,
    // rather than sending and reporting an error afterwards.
    let endpoint = tagger.base_url().to_string();
    if let Err(denied) = crate::egress::may_send(cfg, &endpoint, crate::egress::Modality::Image) {
        tracing::warn!(%denied, "cloud tagging pass refused before any request");
        return;
    }
    let model_id = tagger.model_id().to_string();
    // Each producer's tags go under its own source (v1 plan S04): the endpoint's, a local
    // fallback's, and the zero-shot pass's — never one merged under the endpoint's model.
    let api_source = lodestash_core::catalog::ai_source(&tagger.producer_id());
    let zs_source = zero_shot.map(|z| {
        (
            lodestash_core::catalog::ai_source(z.producer_id()),
            z.model_id().to_string(),
        )
    });
    // Budget guard (AI-PIPELINE §5.1): stop after `max_assets` API calls and leave the rest queued,
    // so a mis-scoped run on a paid endpoint can't run away. `0` = uncapped (a local/free endpoint).
    let mut tagged: u32 = 0;
    // Once a *hard* error proves the endpoint is unusable (bad key/quota/non-vision model), stop
    // hammering it for the rest of the pass — every remaining asset would fail the same way. Set
    // only when a local VLM fallback exists, which then tags the remainder; without one the pass
    // has already stopped at that asset (the error arm below).
    let mut api_dead = false;
    // The asset the last turn of the loop worked on.
    let mut last: Option<i64> = None;
    loop {
        if progress.is_cancelled() || ctl.stop() {
            return;
        }
        // A picture whose vector is still to come waits for it: its zero-shot tags are read off
        // it (ADR-0043).
        let jobs = tag_batch(cat, BATCH, scope, zero_shot.is_some());
        if jobs.is_empty() {
            break;
        }
        let vectors = zero_shot
            .map(|z| stored_picture_vectors(cat, z.base_model_id(), &jobs))
            .unwrap_or_default();
        for job in jobs {
            if progress.is_cancelled() || ctl.stop() {
                return;
            }
            // A unit of the last asset is stored (or recorded failed): count it. (The pass's last
            // asset is counted when the stage ends, `PassCtl::stage_done`.)
            ctl.unit_done(cat, last.as_slice());
            last = Some(job.asset_id);
            // Budget cap reached — stop and leave the remaining assets queued for the next run.
            if max_assets != 0 && tagged >= max_assets {
                tracing::info!(
                    max_assets,
                    "api tag budget cap reached; remaining assets stay queued"
                );
                return;
            }
            // A kind this endpoint cannot look at (audio never reaches here — it is not in this
            // queue): clear the flag with an empty set, as the local drain does, rather than
            // skipping — skipping would return the same batch forever.
            if !tagger.supports(&job.media_code) {
                if !write_groups(
                    cat,
                    job.asset_id,
                    vec![(api_source.clone(), Some(model_id.clone()), Vec::new())],
                ) {
                    return;
                }
                progress.done.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let resolved = match resolve_job_path(&job, workspace_dir) {
                Ok(resolved) => Some(resolved),
                Err(fault) => {
                    note(cat, job.asset_id, StageKey::Tags, &fault);
                    progress.failed.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };
            let path = resolved.as_ref().map(|(p, _)| p.clone());
            let name = path
                .as_deref()
                .filter(|_| resolved.as_ref().is_some_and(|(_, g)| g.is_none()))
                .and_then(|p| p.file_stem())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let slots = cat
                .model_slot_texture_paths(job.asset_id, workspace_dir)
                .unwrap_or_default();
            let Some(img) = path
                .as_deref()
                .zip(cache_dir)
                .and_then(|(p, cache)| tag_preview_with(p, cache, TAG_PX, &slots))
            else {
                // No preview to send, so no model looked at it: that is a failure to record,
                // not a result. It leaves the queue by the record, not by an empty tag set.
                note(
                    cat,
                    job.asset_id,
                    StageKey::Tags,
                    &StageFault::unreadable("no preview could be made of it to send"),
                );
                progress.failed.fetch_add(1, Ordering::Relaxed);
                continue;
            };
            let input = TagInput {
                media_code: &job.media_code,
                name: &name,
                image: Some(&img),
            };
            // The SigLIP zero-shot proposals: off the stored vector, or one encode kept as it.
            let (zs_tags, fresh) = zero_shot
                .map(|z| picture_zero_shot(z, &job, &vectors, path.as_deref()))
                .unwrap_or_default();

            // The endpoint already proved dead this pass: skip it and use the local model directly.
            // (`api_dead` is only ever set when a fallback exists — see the error arm.)
            if api_dead {
                // The dead endpoint wrote nothing: the fallback's tags go under the fallback's own
                // producer and model — never the failed remote model's.
                let mut groups = Vec::new();
                if let Some(fb) = fallback {
                    groups.push((
                        lodestash_core::catalog::ai_source(&fb.producer_id()),
                        Some(fb.model_id().to_string()),
                        lodestash_ai::tagger::validate(fb.tag(&input, None).tags),
                    ));
                }
                if let Some((src, zm)) = &zs_source {
                    groups.push((
                        src.clone(),
                        Some(zm.clone()),
                        lodestash_ai::tagger::validate(zs_tags),
                    ));
                }
                if let Some(v) = &fresh {
                    store_fresh_vectors(cat, &[(job.asset_id, v)]);
                }
                if !write_groups(cat, job.asset_id, groups) {
                    return;
                }
                progress.done.fetch_add(1, Ordering::Relaxed);
                continue;
            }

            tagged += 1; // one asset went to the API (Ok or fell back after a real attempt)
            let (source, model, tags) = match attempt_api_tag(tagger, &input, progress) {
                AttemptOutcome::Ok(tags) => (api_source.clone(), model_id.clone(), tags),
                AttemptOutcome::Cancelled => return,
                AttemptOutcome::Failed(err) => {
                    progress.failed.fetch_add(1, Ordering::Relaxed);
                    match fallback {
                        // Substitute the local model for this asset (AI-PIPELINE §5.1). A hard error
                        // also flips `api_dead` so we stop retrying a dead endpoint; a throttle does
                        // not — it may clear by the next asset.
                        Some(fb) if fb.supports(&job.media_code) => {
                            if matches!(err, ApiError::Hard(_)) {
                                tracing::warn!(%err, "api tagger failed hard; using local model for the rest of this run");
                                api_dead = true;
                            }
                            (
                                lodestash_core::catalog::ai_source(&fb.producer_id()),
                                fb.model_id().to_string(),
                                fb.tag(&input, None).tags,
                            )
                        }
                        // No local VLM to fall back to (KANBAN R18): write nothing — never
                        // file-name tags, never done-with-no-tags — and stop the pass, so a dead
                        // key costs one request, not the queue. A hard error is the asset's
                        // recorded failure (ADR-0028), which the person sees and retries; the
                        // rest of the queue is untouched. A throttle that outlasted its retries
                        // is not the asset's fault: no record, so the next run resumes here.
                        _ => {
                            if let ApiError::Hard(why) = &err {
                                note(
                                    cat,
                                    job.asset_id,
                                    StageKey::Tags,
                                    &StageFault::failed(cloud_failure(why, &cfg.api_key)),
                                );
                            }
                            tracing::warn!(%err, "api tagger failed and no local fallback; asset stays queued, stopping run");
                            return;
                        }
                    }
                }
            };
            // The SigLIP zero-shot proposals stay under their own producer.
            let mut groups = vec![(source, Some(model), lodestash_ai::tagger::validate(tags))];
            if let Some((src, zm)) = &zs_source {
                groups.push((
                    src.clone(),
                    Some(zm.clone()),
                    lodestash_ai::tagger::validate(zs_tags),
                ));
            }
            if let Some(v) = &fresh {
                store_fresh_vectors(cat, &[(job.asset_id, v)]);
            }
            if !write_groups(cat, job.asset_id, groups) {
                return;
            }
            progress.done.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The one line a failed endpoint call records against its asset (ADR-0028): what the endpoint
/// said, with the key cut out should a provider echo it back in its error body.
fn cloud_failure(why: &str, api_key: &str) -> String {
    let why = if api_key.is_empty() {
        why.to_string()
    } else {
        why.replace(api_key, "<the key>")
    };
    format!("the tagging endpoint failed: {why}")
}

/// Outcome of one asset's API tagging after backoff/retry.
enum AttemptOutcome {
    Ok(Vec<lodestash_core::catalog::TagAssignment>),
    /// The user cancelled during a backoff sleep — the caller must stop the drain.
    Cancelled,
    /// Exhausted retries (throttle) or a hard error — the caller decides fallback vs. leave-dirty.
    Failed(lodestash_ai::openai::ApiError),
}

/// One asset, with rate-limit backoff + resume (AI-PIPELINE §5.1). Retries only a `Throttled` call
/// (honouring `Retry-After`, else exponential backoff + jitter); a `Hard` error returns immediately.
/// Cancellation is polled during the sleep so a paused run stops promptly.
fn attempt_api_tag(
    tagger: &lodestash_ai::openai::OpenAiTagger,
    input: &lodestash_ai::tagger::TagInput<'_>,
    progress: &crate::jobs::JobProgress,
) -> AttemptOutcome {
    use lodestash_ai::openai::ApiError;
    const MAX_RETRIES: u32 = 4;
    let mut attempt: u32 = 0;
    loop {
        match tagger.try_tag(input) {
            Ok(res) => return AttemptOutcome::Ok(res.tags),
            Err(ApiError::Throttled { retry_after }) => {
                if attempt >= MAX_RETRIES {
                    return AttemptOutcome::Failed(ApiError::Throttled { retry_after });
                }
                // Server's Retry-After wins; otherwise 2s, 4s, 8s, 16s (capped 30s) + up-to-1s jitter.
                let base = retry_after.unwrap_or_else(|| {
                    let secs = (2u64 << attempt).min(30);
                    std::time::Duration::from_secs(secs)
                });
                let wait = base + std::time::Duration::from_millis(jitter_ms());
                if sleep_cancellable(wait, progress) {
                    return AttemptOutcome::Cancelled;
                }
                attempt += 1;
            }
            Err(hard) => return AttemptOutcome::Failed(hard),
        }
    }
}

/// Cheap jitter (0–999 ms) from the wall clock — avoids a `rand` dependency for backoff spread,
/// which only needs to be uncorrelated between callers, not cryptographic.
fn jitter_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 % 1000)
        .unwrap_or(0)
}

/// Sleep `dur`, waking every 250 ms to check for cancel. Returns `true` if cancelled mid-sleep.
fn sleep_cancellable(dur: std::time::Duration, progress: &crate::jobs::JobProgress) -> bool {
    let step = std::time::Duration::from_millis(250);
    let mut left = dur;
    while left > std::time::Duration::ZERO {
        if progress.is_cancelled() {
            return true;
        }
        let nap = left.min(step);
        std::thread::sleep(nap);
        left = left.saturating_sub(nap);
    }
    progress.is_cancelled()
}

//! What the engine and its writer share about identification besides the catalog: the running
//! pass's counters, whether the person has **paused** it, and how fast it has been going (v2 P8
//! Task 7; ENGINE-API §2 `pause_identify`, `identify_progress`).
//!
//! All of it is this process's memory. A restart is *not paused*, with nothing measured.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::jobs::{Job, JobProgress};

/// A lock on shared identify state; a poisoned one is still the state (none of it is left
/// half-written by a panic).
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// How fast identification has been going: assets that became `identified`, and when.
///
/// It answers a rate only when it has a **basis** — at least [`Self::MIN_ASSETS`] assets
/// identified across at least [`Self::MIN_SPAN`] of work, inside the last [`Self::WINDOW`].
/// Until then, and once what it saw is older than the window, the answer is `None`: unknown.
/// Nothing is extrapolated from one batch — a single pass promotes everything it did at once,
/// which says how many, and nothing about how long.
#[derive(Debug, Default)]
pub struct Throughput {
    /// `(when, how many became identified)`, oldest first.
    samples: VecDeque<(Instant, u64)>,
}

impl Throughput {
    pub const WINDOW: Duration = Duration::from_secs(5 * 60);
    pub const MIN_ASSETS: u64 = 3;
    pub const MIN_SPAN: Duration = Duration::from_secs(10);

    /// `n` assets became identified at `at`.
    pub fn record(&mut self, at: Instant, n: u64) {
        if n > 0 {
            self.samples.push_back((at, n));
        }
        self.forget_before(at);
    }

    /// Forget everything: the next rate needs a new basis. A pause does this — the time spent
    /// paused is not time identification took.
    pub fn reset(&mut self) {
        self.samples.clear();
    }

    fn forget_before(&mut self, now: Instant) {
        while let Some((at, _)) = self.samples.front() {
            if now.saturating_duration_since(*at) > Self::WINDOW {
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    /// Assets identified per minute as of `now`, or `None` while there is no basis for one.
    ///
    /// The first sample in the window marks where the clock starts and is not counted: what was
    /// identified *by* that moment took time nobody measured.
    pub fn per_minute(&mut self, now: Instant) -> Option<f64> {
        self.forget_before(now);
        let (first, _) = *self.samples.front()?;
        let (last, _) = *self.samples.back()?;
        let span = last.saturating_duration_since(first);
        let counted: u64 = self.samples.iter().skip(1).map(|(_, n)| n).sum();
        (counted >= Self::MIN_ASSETS && span >= Self::MIN_SPAN)
            .then(|| counted as f64 * 60.0 / span.as_secs_f64())
    }
}

/// How long `remaining` assets would take at `per_minute`, in whole seconds — `None` when the
/// rate is unknown, or is no rate at all.
pub fn eta_seconds(remaining: usize, per_minute: Option<f64>) -> Option<u64> {
    let rate = per_minute.filter(|r| r.is_finite() && *r > 0.0)?;
    Some((remaining as f64 * 60.0 / rate).ceil() as u64)
}

/// Which backlog pass a pause cut short, so that resume can start it again.
#[derive(Default)]
pub struct Backlog {
    /// The last backlog job started, and the library it was for (`None`: all).
    pub running: Option<(Arc<Job>, Option<i64>)>,
    /// A pause interrupted a backlog pass for this library (`None`: all); resume restarts it.
    pub interrupted: Option<Option<i64>>,
}

/// The identification state the engine and the writer thread share.
#[derive(Default)]
pub struct IdentifyShared {
    /// The running (or last) pass's counters — what the Identify screen polls (B11d).
    pub progress: JobProgress,
    /// The person paused identification. While it is up no model stage starts, a running one
    /// stops at its next asset, and the backfills (metrics, dependencies, previews) carry on:
    /// they are not identification.
    pub paused: AtomicBool,
    pub meter: Mutex<Throughput>,
    pub backlog: Mutex<Backlog>,
    /// When someone last asked the engine something: the backlog lane's pace (KANBAN R10,
    /// [`crate::pace`]).
    pub activity: crate::pace::Activity,
}

impl IdentifyShared {
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    /// `n` assets became identified just now.
    pub fn identified(&self, n: usize) {
        if n > 0 && !self.is_paused() {
            lock(&self.meter).record(Instant::now(), n as u64);
        }
    }
}

impl std::ops::Deref for IdentifyShared {
    type Target = JobProgress;

    fn deref(&self) -> &JobProgress {
        &self.progress
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// No rate from nothing, from one batch, from too few assets or from too short a span.
    #[test]
    fn there_is_no_rate_until_there_is_a_basis() {
        let t0 = Instant::now();
        let mut m = Throughput::default();
        assert_eq!(m.per_minute(t0), None, "nothing seen");
        m.record(t0, 64);
        assert_eq!(
            m.per_minute(t0 + secs(30)),
            None,
            "one batch says how many, not how long"
        );
        m.record(t0 + secs(4), 50);
        assert_eq!(m.per_minute(t0 + secs(4)), None, "four seconds is no basis");
        let mut few = Throughput::default();
        few.record(t0, 1);
        few.record(t0 + secs(60), 2);
        assert_eq!(
            few.per_minute(t0 + secs(60)),
            None,
            "two assets are no basis"
        );
        assert_eq!(eta_seconds(100, None), None, "so no estimate either");
    }

    #[test]
    fn with_a_basis_the_rate_is_what_was_identified_over_the_time_it_took() {
        let t0 = Instant::now();
        let mut m = Throughput::default();
        m.record(t0, 10); // where the clock starts; not counted
        m.record(t0 + secs(20), 4);
        m.record(t0 + secs(40), 4);
        // Eight assets in forty seconds.
        let rate = m.per_minute(t0 + secs(41)).expect("a basis");
        assert!((rate - 12.0).abs() < 1e-9, "{rate}");
        assert_eq!(eta_seconds(30, Some(rate)), Some(150));
        assert_eq!(eta_seconds(0, Some(rate)), Some(0));
        assert_eq!(eta_seconds(30, Some(0.0)), None);
        // Nothing is counted for a sample of nothing.
        m.record(t0 + secs(41), 0);
        assert!((m.per_minute(t0 + secs(41)).unwrap() - 12.0).abs() < 1e-9);
    }

    /// What it saw goes stale: after the window with nothing new, the rate is unknown again —
    /// and a reset (a pause) forgets at once.
    #[test]
    fn a_stale_or_reset_meter_is_unknown_again() {
        let t0 = Instant::now();
        let mut m = Throughput::default();
        m.record(t0, 5);
        m.record(t0 + secs(30), 5);
        assert!(m.per_minute(t0 + secs(31)).is_some());
        assert_eq!(
            m.per_minute(t0 + secs(30) + Throughput::WINDOW + secs(1)),
            None
        );
        m.record(t0, 5);
        m.record(t0 + secs(30), 5);
        m.reset();
        assert_eq!(m.per_minute(t0 + secs(31)), None);
    }

    #[test]
    fn a_paused_engine_measures_nothing() {
        let shared = IdentifyShared::default();
        shared.paused.store(true, Ordering::Relaxed);
        shared.identified(50);
        shared.paused.store(false, Ordering::Relaxed);
        assert_eq!(shared.meter.lock().unwrap().samples.len(), 0);
        shared.identified(50);
        assert_eq!(shared.meter.lock().unwrap().samples.len(), 1);
    }
}

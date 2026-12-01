//! How fast the backlog lane may go: politely while someone is using the app, briskly once nobody
//! has asked it anything for a while (KANBAN R10, [ADR-0042]).
//!
//! **Activity** is a request someone made: every `/v1` operation the adapter dispatches for the
//! person's window or an agent ([`Engine::note_request`](crate::Engine::note_request)) — except
//! the ones nobody made by hand: a read the UI re-asks because the change feed said the catalog
//! moved (it says so, [`FEED_CAUSE`]), the Library's appraisal focus (sent by itself after the
//! page settles, also after a refetch), and the Unity plugin's queue poll (its heartbeat). Those
//! would otherwise feed back: the lane writes, the feed tells the window, the window refetches,
//! the refetch counts as someone, and the lane slows down because it worked.
//!
//! [ADR-0042]: ../../../docs/decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How long nobody must have asked anything before the lane hurries. Long enough that reading an
/// inspector or listening to a clip is not "gone"; short enough that a library left open overnight
/// spends nearly all of the night working.
pub const QUIET_AFTER: Duration = Duration::from_secs(30);

/// The request header a client sets on a read it makes only because the change feed said the
/// catalog moved — not a person's: `x-lodestash-cause: feed` (ENGINE-API §1).
pub const FEED_CAUSE: &str = "x-lodestash-cause";

/// The operations that are never someone using the app, whoever sends them: the Library's focus
/// report (sent by the page itself after it settles — a refetch moves it too) and the Unity
/// plugin's poll (a heartbeat every few seconds while the editor is open).
pub const NOT_ACTIVITY: [&str; 2] = ["set_appraise_focus", "import_queue"];

/// The lane's pace at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// Someone asked something in the last [`QUIET_AFTER`]: one working turn in
    /// `IDLE_DUTY_PERIOD` quiet seconds, small slices (ADR-0014).
    Polite,
    /// Nobody has: a working turn every [`BRISK_TICK`], larger slices, and every slice gives up
    /// at its next asset once someone asks anything.
    Brisk,
}

/// How long the writer waits for a command before a brisk turn. Short: the turn itself is what
/// bounds the writer's time (a second at most, the idle budget), and between turns a landed slice
/// is stored and the next one sent.
pub const BRISK_TICK: Duration = Duration::from_millis(50);

/// When someone last asked the engine something. Lock-free: every request writes it.
#[derive(Debug)]
pub struct Activity {
    /// The clock's zero.
    epoch: Instant,
    /// Milliseconds after `epoch` of the last request, plus one; `0` = none since the start.
    last: AtomicU64,
    /// [`QUIET_AFTER`], in milliseconds — a test shortens it.
    quiet_after_ms: AtomicU64,
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            epoch: Instant::now(),
            last: AtomicU64::new(0),
            quiet_after_ms: AtomicU64::new(QUIET_AFTER.as_millis() as u64),
        }
    }
}

impl Activity {
    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    /// Someone asked something just now.
    pub fn note(&self) {
        self.last.fetch_max(self.now_ms() + 1, Ordering::Relaxed);
    }

    /// Has anyone asked anything at or after `t`?
    pub fn since(&self, t: Instant) -> bool {
        let last = self.last.load(Ordering::Relaxed);
        if last == 0 {
            return false;
        }
        let at = self.epoch + Duration::from_millis(last - 1);
        // Millisecond resolution: a request in the same millisecond as `t` counts.
        at + Duration::from_millis(1) > t
    }

    /// How long since anyone asked anything — since the engine started, when nobody has.
    pub fn quiet_for(&self) -> Duration {
        let now = self.now_ms();
        let last = self.last.load(Ordering::Relaxed);
        Duration::from_millis(now.saturating_sub(last.saturating_sub(1)))
    }

    /// The pace now.
    pub fn pace(&self) -> Pace {
        if self.quiet_for() >= self.quiet_after() {
            Pace::Brisk
        } else {
            Pace::Polite
        }
    }

    pub fn quiet_after(&self) -> Duration {
        Duration::from_millis(self.quiet_after_ms.load(Ordering::Relaxed))
    }

    /// Hurry after `d` of quiet instead of [`QUIET_AFTER`] — how a test reaches both paces.
    #[doc(hidden)]
    pub fn set_quiet_after(&self, d: Duration) {
        self.quiet_after_ms
            .store(d.as_millis() as u64, Ordering::Relaxed);
    }
}

/// Is a request for `op` someone using the app? `feed` is whether the client marked it as a
/// refetch the change feed caused ([`FEED_CAUSE`]).
pub fn is_activity(op: &str, feed: bool) -> bool {
    !feed && !NOT_ACTIVITY.contains(&op)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_until_asked_then_polite_until_quiet_again() {
        let a = Activity::default();
        a.set_quiet_after(Duration::ZERO);
        assert_eq!(a.pace(), Pace::Brisk, "nobody has asked anything");
        let before = Instant::now();
        assert!(!a.since(before));
        a.set_quiet_after(Duration::from_secs(60));
        a.note();
        assert!(a.since(before), "the request after `before` is seen");
        assert_eq!(a.pace(), Pace::Polite, "someone just asked");
        assert!(a.quiet_for() < Duration::from_secs(1));
        a.set_quiet_after(Duration::ZERO);
        assert_eq!(a.pace(), Pace::Brisk, "quiet for as long as asked");
    }

    #[test]
    fn a_refetch_the_feed_caused_and_the_heartbeats_are_nobody() {
        assert!(is_activity("query_assets", false));
        assert!(is_activity("asset_file", false));
        assert!(
            !is_activity("query_assets", true),
            "a refetch the feed caused"
        );
        assert!(!is_activity("set_appraise_focus", false));
        assert!(!is_activity("import_queue", false));
    }
}

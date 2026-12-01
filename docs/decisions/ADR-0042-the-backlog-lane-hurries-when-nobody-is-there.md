# ADR-0042 — The backlog lane hurries while nobody is using the app

- **Status:** accepted 2026-12-01 (owner away; the recommended option), card **R10** —
  [plan](../superpowers/plans/2026-12-01-r10-appraisal-pace.md)
- **Amends:** [ADR-0014](ADR-0014-the-backlog-lane-is-duty-cycled.md) (the duty cycle now holds
  only while someone is using the app); [`AI-PIPELINE.md`](../AI-PIPELINE.md) §2 and §2.2
- **Relates to:** [`IDENTIFICATION-AND-SEARCH.md`](../IDENTIFICATION-AND-SEARCH.md) §9 (R5's 100k
  rehearsal, which measured the problem); [`ENGINE-API.md`](../ENGINE-API.md) §1
  (`X-Lodestash-Cause: feed`); UI-SPEC §3 (the focus order, unchanged)

## Context

ADR-0014 made the background lane take one second in four, so an app showing a grid and asked for
nothing would not hold half a core. It did that **whether or not anyone was there**. R5's rehearsal
at 100,000 assets measured what that costs a first appraisal: the lane embeds ~1.5 vectors a second
per space and tags ~0.7 assets a second per modality, so the backlog takes **~19.5 hours**, almost
all of it spent waiting — the stand-in embedders take microseconds, and a slice of 8 vectors is
stored in about a millisecond.

The duty cycle's reason is the person: their machine, their clicks, the window staying quick. When
the person is not there, there is nothing for it to protect.

## Decision

**Two paces, chosen by whether anyone has asked the app anything in the last 30 s**
(`pace::QUIET_AFTER`):

- **Polite** — someone has. Exactly ADR-0014: one working turn in four quiet seconds, slices of 8
  vectors and 4 tag sets, each run to its end.
- **Brisk** — nobody has. The writer takes a turn whenever it has been asked nothing for 50 ms
  (`pace::BRISK_TICK`), the slices are 32, and **every brisk slice asks before each asset whether
  anyone has asked anything since it began**. The first request stops it at its next asset — what
  it finished is stored, the rest stays queued — and the next turn is polite.

**"Asked anything"** is a `/v1` operation the adapter dispatched for the window or an agent
(`Engine::note_request`, called by the router before dispatch), with three exceptions that nobody
makes by hand: a read the window makes only because a `changed` event said the catalog moved
(`X-Lodestash-Cause: feed`, set by the web UI's resource cache), the Library's focus report
(`set_appraise_focus`, sent by the page after it settles — a refetch moves it too), and the Unity
plugin's queue poll (`import_queue`, its heartbeat). Without the first two the lane would slow
itself: it writes, the feed tells the window, the window re-reads, the re-read counts as someone.

The order is untouched: every pass, of either pace, takes the focus first (UI-SPEC §3, R8).

## Consequences

- **A first appraisal at 100k with the stand-in embedders** (IDENTIFICATION-AND-SEARCH §9): the
  backlog a kick left, 99,712 assets, finished in 14.8 minutes — a fresh 100k about 16 — where
  the duty-cycled lane needed ~19.5 h; the polite pace measured unchanged. The target was under
  3 h. With real models the time is inference's: the brisk lane runs one worker per model stage,
  back to back, and adds no threads.
- **A write made while the lane hurries** (one that does not count as anyone, so it does not slow
  the lane — the worst case) took a median 47 ms, at most 915 ms; at rest 0.6 ms. A real request
  counts, so only the first after a quiet spell can meet a pass in progress.
- **While nobody uses the app it uses the machine.** Up to one core per model stage (four) plus the
  writer, and whatever threads ONNX Runtime gives a session. "Nobody" is the app's idea, not the
  operating system's: a person playing a game with Lodestash open and untouched gets the brisk lane.
  OS-level idleness was not used: it needs a platform API per OS, and the engine already knew who
  was asking.
- **The first request after a quiet spell** may still wait for the writer's current inline pass —
  at most the idle budget, one second, as before. A read never waits: reads use their own
  connections. Measured while the lane hurried: §9.
- **A model whose preview lands while it is on screen** makes the window load its thumbnail, and
  that request counts. It costs one polite turn per landing, not a loop; it is left as it is.
- **A client that does not mark its feed-driven refetches** keeps the lane polite while it is
  open. The web UI marks them; another client would have to.
- **Not a setting.** `QUIET_AFTER` and the slice sizes are constants, as `IDLE_DUTY_PERIOD` was. If
  real machines disagree, they become settings then.

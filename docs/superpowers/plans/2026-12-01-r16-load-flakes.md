# R16 — engine tests that fail under load

> 2026-12-01 · board card **R16** (Release lane; reported by [R14](2026-12-01-r14-agent-safety.md)
> and [R15](2026-12-01-r15-model-change.md), and earlier by [R9](2026-12-01-r9-approvals.md)). From
> `main` at `2b8ccd2`. Method as [V2-Q1](2026-11-30-v2-flakes.md) and
> [V2-Q2](2026-11-30-v2-robustness.md): each failure reproduced, its cause found and shown, then
> fixed and the rate measured again under the same load. No retry was added, and no bound was raised
> to make a failure go away. The owner was away and asked for the recommended option; the choices
> are under *Choices*.

**Governing docs:** [`ENGINE-API.md`](../../ENGINE-API.md) §2 (`restore_catalog_backup`), the change
feed's note under §2; [`DATA-MODEL.md`](../../DATA-MODEL.md) §13 (restore);
[ADR-0041](../../decisions/ADR-0041-daily-catalog-backups-and-an-integrity-check.md) (the restore),
[ADR-0042](../../decisions/ADR-0042-the-backlog-lane-hurries-when-nobody-is-there.md) (the paces);
[`IDENTIFICATION-AND-SEARCH.md`](../../IDENTIFICATION-AND-SEARCH.md) §9 (a clip's cost).

## How load was made

Windows workstation, 8 logical CPUs, debug test builds (`CARGO_PROFILE_*_DEBUG=0`), a target
directory of its own. The test binaries were run directly in loops, beside:

- **one suite**: copies of the engine and core test binaries run back to back, 8 threads each;
- **heavy**: the same at 16 threads, plus one or two other test loops at once;
- **burners**: twelve `node` busy loops that end on their own (5–7 minutes), beside one suite.

"Before" is `main`'s binary; "after" is this branch's. Where the two ran side by side in the same
minutes (an A/B), it says so.

## §1 `tests_integrity::a_restore_moves_the_damaged_file_aside…` — a product race

**Seen.** `assertion left == right failed: StatusReport { state: "failed", code:
Some("catalog_damaged"), … }` after 0.15 s — and once `state: "starting"` after 0.44 s.

**Found.** Not a file handle. The writer's `await_restore` **answered the restore before** it moved
the status off `catalog_damaged`: it sent `Ok` on the job's reply, returned, and only then did
`writer_main` clear the damage and set `Starting`. The operation (`restore_catalog_backup`)
receives the answer and calls `wait_settled` — and `Failed { catalog_damaged }` *is* settled, so the
wait ended at once, and the answer said the restore had failed although the backup was in place.
When the writer moved between `wait_settled` and `typed_status` the answer said `starting`. The
person's Restore button got the same wrong answer, until the change feed's next `status` event.
Shown: a 300 ms sleep injected after the reply fails the test on
every run.

**Fixed (product).** `await_restore` takes the status cell and sets `Starting` (and clears the
damage) **before** it answers; the open that follows takes it to `Ready` or a failure, which the
operation's 30 s wait (`RESTORE_SETTLE`) then sees. With the injected sleep the test passes.
ENGINE-API §2 now says the answer is the restored file's status.

| | before | after |
|---|---|---|
| alone, beside one heavy suite | 1 in 150 | 0 in 150 |
| A/B, the same minutes, heavy | **13 in 400** (12 `failed`, 1 `starting`) | **0 in 400** |

## §2 The audio embed slice — the log-mel multiplied zeros (`the_appraise_focus_puts_what_is_on_screen_first`, `an_idle_pass_…_fills_metrics_…`)

**Seen.** `timed out waiting for the first slice of clip vectors` (its declared 20 s), and in the
metrics test `timed out waiting for the clip's CLAP embedding` (4 s).

**Found.** The first slice the focus orders is the audio embed slice: eight clips, each decoded and
turned into a 10 s log-mel. Timed in a debug build: **0.62 s a clip**, of which the FFTs were
0.10 s — the rest was the mel filterbank, a dense 64 × 513 multiply per frame although each
triangular filter is zero outside a few dozen bins. So the slice was ~5 s of CPU on a quiet machine
(R13 measured 5.2 s and declared 20 s), and a loaded one stretched it past 20 s (the loop ran
~19 s a test).

**Fixed (product).** `melspec::mel_bands` keeps each filter as its first non-zero bin and its
weights; a frame's energy in a band sums those alone. The terms dropped are all `+ 0.0`, so the
output is the dense one **to the bit** — `the_banded_filterbank_gives_the_dense_spectrogram_exactly`
compares every `f32` against the dense loop for a tone, noise-like content, a clip shorter than a
hop and silence. A clip: **0.62 → 0.14 s** (debug). The focus test: **4.5 → 1.6 s**; the metrics
test 0.67 → 0.27 s. The 20 s declaration stays, its comment re-measured. IDENTIFICATION-AND-SEARCH
§9's release-build ~40 ms a clip is now an upper bound (not re-measured in release).

## §3 "The lane hurries" — a rate read as a deadline (`the_idle_lane_hurries…`, and R15's `a_reindex_hurries…`)

**Seen.** `timed out waiting for the brisk lane's vectors` (4 s), in both tests.

**Found.** The tests told a brisk lane from a polite one by "40 vectors within 4 s" — two brisk
slices. Traced: the first slice lands **1.7 s** after the pace changes on a quiet machine (the
writer is in the polite second it had already started, then the turn, then a slice of 32 at 10 ms a
picture), the second 0.4 s later; beside one suite 1.7–2.5 s. A heavier load pushed the two past
4 s. Nothing was wrong with the lane; the bound was the discriminator, and no bound separates
"CPU work stretched" from "a polite wait" under any load.

**Fixed (test).** Hurrying is told by what lands: (1) a single step of the count larger than a polite
slice (8) — a polite lane never stores more than 8 in a turn, and turns are 4 s apart — within a
declared 20 s; (2) the next such step within 10 s of it, where a polite lane needs four turns
(≥ 12 s) to store another 32. Checked: with the pace left polite the test fails, `timed out waiting
for a slice larger than a polite one`. The back-off half (≤ 32 in 0.5 s, ≤ 8 in 2 s) is unchanged:
upper bounds, which load only makes easier.

| `tests_appraise::` + `tests_requeue::` (10 tests), A/B, heavy | before | after |
|---|---|---|
| runs with a failure | **8 in 20** (focus 6, idle lane 5, re-index 1) | **0 in 20** |
| the focus test alone, heavy | 7 in 20 | (in the row above) |

## §4 `tests_snapshots::concurrent_misses_load_one_snapshot` (core) — a shared cache

**Seen.** `four concurrent misses built more than one snapshot`.

**Found.** The resident snapshot cache is process-wide and keeps three (`MAX_RESIDENT`, least
recently used out). A snapshot for one (database, model, generation) is built a second time only
when its entry is gone; in the core test binary nothing removes entries but eviction
(`clear_resident_snapshots` has no caller, `forget_resident_snapshots` is the engine's restore). So
while this test's four threads were still opening their handles, tests beside it inserted three
snapshots of their own and evicted its entry; the next thread correctly built another. Two more
tests had the same exposure: `a_snapshot_is_reused…` (`ptr_eq` across calls) and
`a_rebuild_bound_serves…`, which also raced the wall clock — a 400 ms bound across a vector write.

**Fixed (test seam).** `SnapshotCache` wraps the cache; the process has one (`cache()`), and
`Catalog::embedding_snapshot_in` / `bound_snapshot_rebuilds_in` take one explicitly —
`embedding_snapshot` and `bound_snapshot_rebuilds` are those over the process's, so the app's path
is the same code. A test that asserts *which* snapshot it was served takes
`SnapshotCache::private()` (test-only). The rebuild-bound test holds the bound at an hour while it
writes, then cuts it to 1 ms, which the snapshot is already older than: no race left.

| core `catalog::` at 16 threads, heavy | before | after |
|---|---|---|
| runs with a failure | 1 in 100 | 0 in 100 |

## §5 `events::a_client_that_stops_reading_is_disconnected` (api) — a heartbeat burst

**Seen** (main's binary, heavy): `a reading client was dropped`, 4 runs in 120 of the events binary.

**Found.** The feed's heartbeat and status poll were `tokio::time::interval`s with the default
`MissedTickBehavior::Burst`: ticks missed while the task could not run all fire at once when it
does. The test's runtime is one thread shared by the feed and the reader, at a 20 ms heartbeat and
a 4-event queue; a stall of ~100 ms left five heartbeats due, the burst filled the queue before the
reader ran, and the feed dropped a client that was reading. Shown: a 150 ms `std::thread::sleep`
between two reads fails it every time. The app has it too, at its own scale: a feed task kept from
running for sixteen heartbeats (four minutes) would burst sixteen and drop a client that reads.

**Fixed (product and test).** Both intervals `Skip` missed ticks: one heartbeat says "alive" as well
as ten. The test runs on the runtime's paused clock (`start_paused`; tokio's `test-util` feature for
`lodestash-api`'s tests — a feature, not a new crate), so scheduling cannot move it, and it now
stalls on purpose (`time::advance(200 ms)` mid-read): with `Burst` restored it fails 3 runs of 3,
with `Skip` it passes. ENGINE-API §2's feed note says so.

## §6 Found on the way: `events::creating_a_taxonomy_is_announced` (api)

**Seen** (with §5's change only, heavy): 2 runs in 100 — the event taken for the write was
`{"catalog_gen":0,"config_gen":1,"jobs_gen":0,"origins":[]}`.

**Found.** `settle()` swallowed `changed` events until the feed had been quiet for 600 ms, taking the
next one as the test's write. Opening the app publishes a `config_gen` change of its own; the
publisher starts with the first subscriber and a loaded machine delayed it past 600 ms, so it came
after the settle. A heuristic of quiet, not of identity.

**Fixed (test).** `next_change_past(catalog_gen, wait)` takes the first `changed` event whose
`catalog_gen` is past the engine's generation read just before the write; one carrying only what
was already there is skipped. "One write, one event" asks for no event past the write's. `settle()`
is gone. A/B, heavy, the events binary: main's 4 in 120 (all §5) → **0 in 120**.

## §7 Not reproduced: `ops::tests_level1::skip_and_overwrite_hold_to_what_is_there`

R14 saw it fail once on `main` (no message recorded). **0 failures** in 40 runs of the
`tests_level1` module at 16 threads beside one suite, and 0 in 80 beside one suite and twelve
burners. Nothing was changed. The places that could fail under load, read but not shown: the 5 s
`SETTLE` its jobs end within (a few file copies — milliseconds here), and a rename over a file the
test has just written while something else (an indexer, an antivirus scan) holds it without
`FILE_SHARE_DELETE` — that would end the job `error`, not hang it. If it recurs, its message says
which.

## Gates

(Windows, Rust 1.96.0 as pinned, a target directory of its own.) `cargo fmt --all --check` clean;
`cargo clippy --workspace --all-targets --all-features` with `RUSTFLAGS=-D warnings` clean.
`cargo test --workspace`, **5 runs back to back** on a quiet machine: each **1190 passed, 0 failed,
26 ignored** (76 test binaries, 95–106 s a run); then **3 more beside one suite** (the engine and
core binaries looping at 8 threads): the same, 0 failed. `node scripts/check-docs.mjs` — 154 docs,
0 dead references; `node scripts/check-board.mjs` — 0 stale citations. No conflict markers.

## Choices (the owner away: the recommended option each time)

1. **Fix the restore's order in the product, not the test's wait.** The test was right: the
   person's restore answered "damaged". Setting `Starting` before the answer makes every waiter
   see the open; no new wait or retry.
2. **Make the log-mel cheaper rather than raise the bound again.** The work was 5× what it needed
   and the output is identical; the slice is fast on any machine now, in the app too. Tradeoff: the
   band layout is a second representation of the filterbank (`mel_filterbank` stays the definition
   and its tests stay on it; the bands are derived from it).
3. **Test the pace by its slices, not by a deadline.** Slice size and spacing are what ADR-0042
   specifies; a deadline on CPU work can always be missed under some load. Tradeoff: the bounds
   left (20 s, 10 s) are declared waits for the first and next slice, not measures of speed.
4. **A private cache for the tests that need one, not a smaller key space or a bigger
   `MAX_RESIDENT`.** The app's cache stays one per process with its limit; only tests that assert
   identity opt out, through the same code path.
5. **Skip missed ticks in the feed.** Bursting heartbeats has no use; `Skip` changes nothing for a
   process that is not stalled. The status poll skips too (it sends only on a change).
6. **Paused time for the feed's timing test, and a stall it makes itself**, rather than a longer
   heartbeat or queue: the test then proves the product change instead of tolerating its absence.
7. **Generations, not quiet, to tell events apart** — the feed carries them for exactly that.
8. **No ADR.** No decision of record changed: the restore now does what ENGINE-API §2 says, the
   feed's heartbeat contract is unchanged (every 15 s while alive), and the spectrogram is the same.
9. **No change for §7** without a reproduction: a guess would be a blind fix.

## Not done

- `tests_level1::skip_and_overwrite_hold_to_what_is_there` not reproduced (§7).
- IDENTIFICATION-AND-SEARCH §9's per-clip cost is not re-measured in a release build.
- `events::a_settings_change_moves_the_config_generation` can pass on the opening's own
  `config_gen` event rather than its save's (`config_gen >= 1` either way); not a flake, a weak
  assertion — the engine exposes no config generation to compare with. Left.
- The FFT is now most of a clip's log-mel (0.10 of 0.14 s, debug); a real-input FFT would halve it.
  Not needed for any bound here.

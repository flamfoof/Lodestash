# v2 robustness — the design check's flakes, the Linux lock without a bus, the summaries' spaces

> 2026-11-30 · board card **V2-Q2** (from `main` at `d09a595`; `main` at `4ecd0d0` merged before
> the gates). Each cause was found and measured before anything was changed; no retry was added
> anywhere. The owner was away and asked for the recommended option; the choices are under
> *Choices*.

## §1 The design check (`scripts/design/extract-contract.mjs`)

Three independent flakes, one run of the extractor each.

### §1.1 A bundled face "failed to load"

**Seen.** CI run 46455818273: `bundled fonts: JetBrains Mono failed to load; 400 11px "JetBrains
Mono" is not available`, nine minutes in (the exception also ended the run); locally Cinzel, on a
loaded machine.

**Found.** Not a wait race. The check awaited `document.fonts.load` for each face and
`document.fonts.ready`; a face still loading is `loading`, never `error`. In Chromium a face
reaches `error` only when its one source is invalid after loading — a network error or a decode
error (`CSSFontFace::FontLoaded`, `RemoteFontFaceSource::NotifyFinished`; `font-display: block`
never enters the failure period). Measured with faults injected into the committed
`openPrototype`: an aborted fetch, a 404 and a truncated body each produce CI's message exactly;
a 6 s delay passes. So a font fetch from the second loopback server failed. It did not recur
locally in 945 launches (quiet, 16 busy threads, 4× and 30× CPU throttling, beside a cargo
build); the network-level reason on the runner is not known.

**Fixed.** The fetch is gone: the faces the prototype's Google Fonts link asks for are served as
`data:` URLs inside the routed stylesheet (`localFontCss`), the same bytes, so no request is made
(measured: 0 `.ttf` requests; a route aborting every `.ttf` never fires). The check
(`assertFontsLoaded`) now runs on each state's own screen, after its steps — the prototype boots
after `networkidle`, and a step can bring in text in a face nothing used before — and every face
of the three families must be `loaded`; a failure quotes what the page said about fonts. A page
that cannot open is now that state's failure, listed with the rest.

### §1.2 Counts that move between two runs (`vocabulary.json`)

**Seen.** Two `design:contract` runs on `d09a595` wrote different counts (`#6e7689` 13616, then
13608); CI run 46462305378 failed `stale: docs\design\vocabulary.json`.

**Found.** The prototype's own timers race the steps' wall-clock length. A `setTimeout` wrapper
in the page, read at the moment of measuring, found **13 of 119 states measured within 1.5 s of
one**: the watched-folder drop 9 s after the Library first opens (`favorites+compare`,
`duplicates+done`, `library+ai+nomodel`, `similar+nomodel`, `library+paged+last`, `jobs+done`), a
toast's 3.2 s dismissal (`staging`, `duplicates+three`, `duplicates+done`, `settings+models+none`,
`library+paged`, `library+paged+exact`), a scan's or a job's 6 s tick (`onboarding+done`,
`onboarding+done+off`, `jobs+done`). A run a second faster or slower captures a toast, two dropped
files or a finished job differently. The committed counts differ from a quiet run's exactly as
the two runs above did (`#4a5468` 225 against 220: one state more with the unidentified bars;
`jobs+done` with a second toast).

**Fixed.** The page runs on virtual time. `openPrototype` installs Playwright's clock at a fixed
start (2026-11-30 12:00 UTC); it runs while the page loads; once the first screen is drawn
(`booted`) `stopClock` pauses it ten minutes on, and from then only `settle` moves it:
`clock.runFor(ms)`, then the page let go quiet (MessageChannel round trips behind React's own
posted work), then finite CSS animations finished — they run on the document timeline, not the
clock, and a step must not act on a layout still rising (`scrollIntoView` landed 8 px short
before this). The states' nineteen fixed `waitForTimeout`s go through `settle`.
`LS_VIRTUAL_TIME=0` keeps the wall clock, to compare.

### §1.3 A value caught mid-animation (`opacity 0.778198`)

**Found.** Nothing stopped motion before measuring; `settle`'s 700 ms usually outlasted it.
Under 10× CPU throttling (`Emulation.setCPUThrottlingRate`, now `LS_CPU_THROTTLE`) four states
were measured with a finite animation running and two recorded opacities no state has
(`onboarding+done` 0.0721187, `library+paged+last` 0.709026 — an `lsRise` toast). Finishing in a
separate evaluate still let two states start a new one before the walk.

**Fixed.** Every finite CSS animation and transition is finished through the Web Animations API
(`finishMotionInPage`) **in the same synchronous in-page task** that walks the vocabulary and
measures the anchors (`snapshotInPage`) — nothing can run in between. Not an injected
`*{animation:none;transition:none}`: that also zeroes `animationDuration`/`transitionDuration`,
which the motion vocabulary is read from. Infinite animations stay (no measured state has one).

**Also.** `--check` now prints what moved (path, committed → measured) when a file is stale.

## §2 The Linux lock without a session bus (`crates/lodestash-desktop/src/background.rs`)

**Found** (designs 12 *Not done*, checked against `tauri-plugin-single-instance` 2.4.5 and zbus
5.19.0). The plugin takes its D-Bus name with `Builder::session().unwrap()`. zbus resolves the
address from `DBUS_SESSION_BUS_ADDRESS`, else `$XDG_RUNTIME_DIR/bus`; it errs — and the unwrap
panics — only on an address it cannot parse (an empty one is enough). With **no bus at all** the
address resolves, `build()` fails, and the plugin carries on **holding nothing**: `--background`
runs its windowless loop without the lock, a normal launch is not routed to it and meets it at
the catalog lock (the case ADR-0034 exists for). `holds_the_instance` checked only the display.

**Fixed.** `holds_the_instance(profile, var, session_bus)` also asks the bus on Linux — only with
a display, only on a profile that would hold the lock — through `session_bus_reachable`, the
plugin's own zbus call (`zbus::blocking::Connection::session()`); without it `--background` is the
plain headless process, as with no display. The window mode takes no lock there either (it would
panic the same way). The decision is tested at its seam: `lock_possible(linux, var, bus)` with the
bus injected — no bus, a bus, no display (never asked), not Linux (never asked), another profile
(never asked). zbus 5 becomes a Linux-only direct dependency (already in the tree through the
plugin; TECH-STACK).

## §3 Operation summaries with a run of spaces (`crates/lodestash-protocol/src/ops.rs`)

**Found.** `package_entry_audio`'s summary continued a string without its `\`, so the newline's
indentation became ten spaces in the MCP description and `protocol.schema.json`. The new test
found two more: `list_agent_tools` and `set_agent_tool`.

**Fixed.** All three; schema and `generated.ts` regenerated. `catalog.rs`
`no_summary_carries_a_newline_or_a_run_of_spaces` fails on any summary with a newline or two
spaces in a row (it failed on the old text first).

## Choices (the owner away: the recommended option each time)

1. **Remove the font fetch rather than wait or retry it.** The failure is a failed fetch; no wait
   cures that and a retry would hide it. Inline bytes make the fetch impossible and measure the
   same faces.
2. **Virtual time for the whole state, not a wait per racing state.** A wait can pin "after a
   timer" but never "before" it under load; stopping the clock fixes both, and every state
   reads the same on a quiet machine, a throttled one and in CI. The content measured is what a
   quiet wall-clock run captured: all 119 states identical (§Proof).
3. **Finish animations, don't disable them**, so the motion vocabulary keeps its durations; and in
   the measuring task itself.
4. **No tolerance in `--check`.** With the capture deterministic none is justified.
5. **The bus is asked, not predicted** from the environment: the plugin's own call, so the answer
   cannot drift from what the plugin will do. The cost is one connection at a Linux launch.
6. **The window mode also skips the lock without a bus** — the same panic site; it then behaves as
   the plugin already did with no bus (no lock).

## Proof

Per-state captures (vocabulary counts, element counts, every anchor) diffed state by state:

| Capture | Against | States differing |
|---|---|---|
| wall clock, quiet, run B | wall clock, quiet, run A | 0 / 119 |
| committed extractor (before this card), two runs | each other | 0 / 119 |
| virtual time, quiet | wall clock, quiet | 0 / 119 |
| virtual time, 4× CPU throttle, 4 browsers at once | virtual time, quiet | 0 / 119 |
| no motion finish, 10× throttle | — | 4 measured mid-animation, 2 stray opacities |
| motion finished in the measuring task, 10× throttle | — | 0 |

`bun run design:check` on the merged tree, three runs, each matching the committed
`contract.json` and `vocabulary.json` byte for byte (120 states, 1307 anchors): quiet (5 min 35 s
— 12 min on the wall clock before), at 4× CPU throttling (7 min 57 s), and beside a full `cargo
test --workspace` (5 min 40 s).

## Not done

- **Why the runner's font fetch failed** is not known — not reproduced in 945 launches; the fix
  makes it moot rather than explaining it.
- ~~**React still comes from unpkg** on every state (the prototype's runtime): a network dependency
  of the extractor this card did not remove.~~ *Removed 2026-12-01*, after a slow unpkg answer
  timed `settings+cloud` out in the pre-CI check: the runtime's three pinned scripts (React,
  ReactDOM, Babel — `runtimeScripts` reads them and their sha384 from `support.js`) are fetched at
  most once, kept in a disk cache, verified against the pin on every read, and served to the page
  by a route (`runtimeScript`, `scripts/design/lib/prototype.mjs`; `prototype.test.mjs`). A run
  asks unpkg three times at most, not three times a state.
- **The Linux paths are unrun here** (no Linux toolchain on this machine): the zbus call compiles
  only on Linux; CI's Ubuntu leg builds and tests it.
- **The plugin's other silent case** — a bus that refuses the name for another reason — still
  leaves `--background` without the lock, as before; it no longer panics.
- **The app gate** (`web/e2e/gate.mjs --app`) measures the real app on the wall clock; this card
  changed only the prototype side.

## Gates

On the merged tree (`main` at `4ecd0d0`), in a target directory of the worktree's own
(`G:/GameDev/lodestash-q2-target`, removed after), `RUSTFLAGS=-D warnings`. `cargo fmt --all
--check` clean; `cargo clippy --workspace --all-targets --all-features` clean; `cargo test
--workspace` 1094 passed, 0 failed, 25 ignored; `protocol-schema --check` matches.
`bun run design:tokens` 365 tokens, 0 problems; `bun run design:check` three runs green (above);
`bun run web:check` clean (479 files; generated types match); vitest 859 passed (76 files);
`bun run scripts:test` 33 passed; `node web/e2e/gate.mjs --gallery` 1604 checks, 0 failed.
`check-docs` 0 dead references; `check-board` 0 stale citations.

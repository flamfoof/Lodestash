# ADR-0034 — A normal launch wakes the background instance into its window

- **Status:** accepted, implemented on v2 (branch `v2/policy-handoff`, 2026-11-23)
- **Decided by:** the owner, 2026-11-23 — the independent review's option (c) (HANDOFF §6)
- **Amends:** [v2 spec](../superpowers/specs/2026-11-16-v2-architecture-design.md) §2 and §8
  (*As built*: "a normal launch … shows `catalog_locked`", the open P8 decision);
  [ENGINE-API](../ENGINE-API.md) §1
- **Plan:** [policy and handoff](../superpowers/plans/2026-11-23-v2-policy-handoff.md)

## Context

`lodestash-mcp` starts the app with `--background` when none answers. That instance owns the
catalog. A normal launch then met the catalog lock and showed `catalog_locked`: the person could
not open their library, and an agent's job waiting for their approval could never be approved
until the background instance idled out (30 minutes after its last request — which a polling
agent never lets happen). The obvious fix, letting the background instance hand the window a
session, cannot go through anything an agent can reach: a sign-in code minted on a bearer's
request would make the agent the person.

## Decision

**On the person's own profile, `--background` runs a windowless Tauri event loop that holds the
person's single-instance lock** (`crates/lodestash-desktop/src/background.rs`). A normal launch is
then a second instance of that lock: `tauri-plugin-single-instance` hands its arguments to the
background process over the OS's own channel (a window message on Windows, D-Bus on Linux) and
exits. The background instance, and only it,

1. opens its window on the shell's own page;
2. mints its own one-time sign-in code, in-process, for that window (`window::sign_in`) — the same
   path a normal window takes;
3. stops its idle exit: it is the person's app from then on, and ends when its window closes.

A second **headless** launch (`--background`, `--serve`) reaching an instance that holds the lock is
ignored — it raises no window over the person's work (`window::on_second_launch`).

**What wakes it is the OS single-instance channel only** — not the HTTP API, not anything an
agent's token can call, no MCP tool. Whoever can post that message can already start the app as
the person.

**Where it does not apply**, `--background` stays the plain headless process of `headless.rs`:
under any `LODESTASH_*` location override (a test, the web gate, a fixture run — another app, which
must never take the person's lock), on a Linux session with no display, where no window could
open, and on a Linux session whose session bus cannot be reached, where the lock (a D-Bus name)
cannot be held — the plugin would panic on an unusable bus address, or hold nothing (2026-11-30,
[V2-Q2](../superpowers/plans/2026-11-30-v2-robustness.md); the window mode takes no lock there
either). A private profile (config and handshake both overridden) may name a lock of its own with
`LODESTASH_INSTANCE_ID`, so a test can run this event loop and its lock without touching the
person's; it is never read on the person's profile.

Because `lodestash-mcp` always names the handshake it waits on, `LODESTASH_ENGINE_JSON` naming the
platform's own `engine.json` is no longer counted as an override (`boot::Profile::from_with`) —
otherwise the app an MCP host launched would never have been the person's app at all.

**Fallback not taken.** The review's alternative — the normal launch asks the background instance
(again over the single-instance channel) to drain and exit, then takes the lock, and
`lodestash-mcp` tells agents to resubmit with the same `request_id` on `job_not_found` — was not
needed: the windowless loop cost one module and no new dependency, and it loses no in-memory job.

## Consequences

- The background process now carries a Tauri runtime on the person's profile (no window, no
  taskbar entry; no Dock icon on macOS until woken).
- Closing the woken window ends the process like any window; an agent's next call launches a new
  background app.
- A `--serve` of the person's own profile takes no lock, so a normal launch beside it still meets
  `catalog_locked`; the notice says so.

## Verification

`crates/lodestash-desktop/src/window.rs` (`Launch`, `on_second_launch`),
`crates/lodestash-desktop/src/background.rs` (who holds the lock, the idle exit stopping once
woken), `crates/lodestash-desktop/src/boot.rs` (the platform handshake, `LODESTASH_INSTANCE_ID`),
and through the real binary `crates/lodestash-desktop/tests/serve.rs`
(`a_background_instance_holds_its_lock_and_a_second_background_launch_leaves_it_alone`, Windows,
on a sandbox lock). The wake itself opens a window, so it is not run by the suite.

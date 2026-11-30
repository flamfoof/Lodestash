# ADR-0039 — The 1.0 release: Windows x64, MIT, Level 1, unsigned until a certificate exists

- **Status:** accepted 2026-11-30 — the owner asked for the app to be developed fully for release and
  said to take the recommended option on any open question while away; these are the
  [release-readiness review](../reviews/2026-11-30-release-readiness.md)'s recommended answers (§5)
- **Supersedes:** [`MILESTONES.md`](../MILESTONES.md)' "v1 ships at M5" with the Unity plugin, and
  ROADMAP P5's plugin exit criterion, for 1.0
- **Relates to:** [ADR-0030](ADR-0030-the-onnx-runtime-comes-from-nuget.md) (the runtime is
  win-x64 only), [ADR-0036](ADR-0036-level-1-copies-into-the-project.md) (Level 1)

## Context

Every screen is built and measured, and CI is green on Windows, Ubuntu and macOS. What stands
between `main` and something a person installs is release work (the review's M2–M13), and that
work needs five decisions nobody had written down: licence, platforms, version, channel, signing.

## Decision

1. **Licence: MIT.** `Cargo.toml` has declared `license = "MIT"` throughout, and the repository is
   public; the release adds the `LICENSE` file that declaration promises, plus third-party notices.
2. **Platforms: Windows x64 only** for 1.0. The runtime download, the DLL path and the MCP token
   store are Windows-only today; macOS and Linux keep building in CI and are a later release.
3. **Version: 1.0.0**, one number for every crate, the web package and the installer.
4. **Channel: GitHub Releases** on the existing repository. Lodestash itself never checks for
   updates in the background (local-first); About links to the release page.
5. **Signing: unsigned until the owner has a certificate.** The release pipeline takes an optional
   sign command from the environment, so signing is a configuration change, not a code change. The
   user guide says how to get past SmartScreen for an unsigned build.
6. **Unity: Level 1 ships; the plugin (Level 2) is 1.1.** Level 1 must keep a copied prefab's and
   material's references (the review's M6) before 1.0.
7. **HANDOFF §6's open four**, decided as the review recommends (§5): one CPU model set, no browser
   origin allow-list for MCP over HTTP, claim MCP 2026-07-28 once `rmcp` validates its headers, no
   non-Windows credential store in 1.0, and ALLOWED ACTIONS' read-only preset later.

## Consequences

- Publishing the release, and anything that costs money (a certificate), stays the owner's act:
  agents build and verify the installer; nobody uploads it.
- An unsigned installer meets SmartScreen's warning; fine for the owner and friends, not for a wider
  audience. Changing that is one environment variable once a certificate exists.
- The licence choice is reversible only for future versions; it is recorded here so the owner can
  revisit it before the first publish.

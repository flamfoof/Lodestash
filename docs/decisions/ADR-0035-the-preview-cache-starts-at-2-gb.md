# ADR-0035 — The preview cache starts at 2 GB

- **Status:** accepted (owner decision 2026-11-29), implemented in `8288087`
- **Relates to:** [`UI-SPEC.md`](../UI-SPEC.md) §11.6 (PREVIEW CACHE, its cap slider and
  Auto-purge over cap); [`INGESTION.md`](../INGESTION.md) (the cache the cap governs)

## Context

The preview cache holds thumbnails, decimated meshes and viewer scratch, all regenerable from the
source asset. Its cap (`preview_cache_cap_gb`, 1–16 GB on the slider) defaulted to 8 GB, with
Auto-purge over cap on. The owner wants a small footprint on disk.

## Decision

A config that has never stored a cap gets **2 GB** (`default_preview_cache_cap_gb`). Every save
writes the whole config, so a profile that already has a cap keeps it; the default reaches only new
installs and configs written before the field existed.

## Consequences

- New installs use a quarter of the old disk budget for previews; past it, the oldest previews are
  purged at start-up and rebuilt on demand, so a large library re-renders thumbnails more often.
- The owner's existing profile keeps whatever cap it has; lowering it is a Settings slider move.
- Tested: `a_new_config_caps_previews_at_2_gb_and_a_saved_cap_is_kept`.

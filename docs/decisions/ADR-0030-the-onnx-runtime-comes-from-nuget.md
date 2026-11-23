# ADR-0030 — The ONNX Runtime comes from NuGet, pinned

- **Status:** accepted (owner decision 2026-11-23), implemented on branch `v2/p8-ort-nuget`
- **Relates to:** [ADR-0024](ADR-0024-the-boundary-fails-closed.md) (what cannot be verified is not
  acted on); [`AI-MODELS-BY-GPU.md`](../AI-MODELS-BY-GPU.md) "ONNX Runtime — from NuGet, pinned
  twice" (the pins and where each digest came from); [`TECH-STACK.md`](../TECH-STACK.md)
- **Plan:** [v2 P8, the engine half](../superpowers/plans/2026-11-19-v2-p8-integrity.md), "Needs
  the owner — where the ONNX Runtime comes from" and *As built*

## Context

The ONNX Runtime is a DLL the app loads into its own process, so whatever file is installed runs
as part of Lodestash. It used to be downloaded from a GitHub release URL with no integrity check.
On 2026-11-20 that URL answered `404`, so the download was already dead, and there was no
publisher digest to pin it to. P8 switched the download off rather than keep an unpinned download
of in-process code, and asked the owner where the runtime should come from. The options were
Microsoft's NuGet package, a copy shipped with the app, or manual install only.

## Decision

The runtime is downloaded from Microsoft's official NuGet package
`Microsoft.ML.OnnxRuntime` **1.22.1** (the 1.22 line the `ort` crate's API version requires), at
its immutable `api.nuget.org` flat-container URL, and is **pinned twice**:

- the package by the SHA-512 the registry's own catalog entry publishes, kept verbatim in the
  source; and
- each DLL taken from it (`runtimes/win-x64/native/onnxruntime.dll`,
  `onnxruntime_providers_shared.dll`) by its own SHA-256, matched by full path in the package.

Nothing is installed or renamed until every digest matches. Only win-x64 is pinned; other
platforms are refused with the manual-install steps until a row for them is added. A process on a
`LODESTASH_*` profile override never downloads it.

## Consequences

- Local AI can be set up from Settings again, with a verified runtime.
- **Cost accepted:** a ≈121 MB download for a ≈12 MB DLL — the package carries every platform.
- Updating the runtime is a code change: a new version, its SHA-512 copied from the registry, and
  the DLL digests recomputed — recorded where each came from, as the model pins are.
- A runtime already on disk is checked only when it is installed, not every time it loads; a
  hand-installed runtime that matches no pin is reported and left alone.

//! The local embedders — SigLIP for pixels, CLAP for audio — and the query side that embeds a
//! search text into every space the library was written in.
use std::sync::Arc;

use crate::models;
use crate::paths::*;

/// Load the SigLIP joint image↔text embedder if its artifacts (+ a matching ONNX Runtime,
/// discovered via `load-dynamic`) are present. Any failure is `None` — AI search falls back to
/// its stub, never crashes. On a stock machine with no model this returns `None` immediately.
pub fn resolve_embedder() -> Option<Arc<dyn lodestash_ai::embedder::Embedder + Send + Sync>> {
    let (vision, text, tok) = siglip_model_paths()?;
    match lodestash_ai::siglip::SiglipEmbedder::load(&vision, &text, &tok, SIGLIP_MODEL_ID) {
        Ok(e) => {
            tracing::info!("siglip embedder loaded — Search-with-AI (visual) is live");
            Some(Arc::new(e))
        }
        Err(e) => {
            tracing::info!(%e, "no local siglip model; Search-with-AI stays stubbed");
            None
        }
    }
}

/// Model id for the audio space. Kept distinct from the visual one so the two never mix in
/// `asset_embedding` — `embeddings_for_knn` shards on `model_id`.
pub const CLAP_MODEL_ID: &str = "clap-htsat-unfused";

/// Load the CLAP audio embedder if its artifacts are present, else `None` (audio simply gets no
/// vectors — visual search is unaffected). Mirrors `resolve_embedder`.
pub fn resolve_audio_embedder() -> Option<Arc<dyn lodestash_ai::embedder::Embedder + Send + Sync>> {
    let dir = models::clap_dir()?;
    let (a, t, k) = (
        dir.join("audio.onnx"),
        dir.join("text.onnx"),
        dir.join("tokenizer.json"),
    );
    if !(a.exists() && t.exists() && k.exists()) {
        return None;
    }
    match lodestash_ai::clap::ClapEmbedder::load(&a, &t, &k, CLAP_MODEL_ID) {
        Ok(e) => {
            tracing::info!("clap embedder loaded — audio is searchable");
            Some(Arc::new(e))
        }
        Err(e) => {
            tracing::info!(%e, "no local clap model; audio stays unsearchable");
            None
        }
    }
}

/// A text query embedded into every local space the library was written in: SigLIP's for pixels,
/// CLAP's for audio (IDENTIFICATION-AND-SEARCH §B "joint SigLIP/CLAP space", v1 plan S11).
///
/// Both search surfaces used to embed the query in SigLIP's space only, so audio — whose vectors
/// are CLAP's — could be found by name and never by description, while the MCP tool promised
/// "metallic clang". One function, so the grid and the agent planes cannot drift apart again.
/// Empty when neither model is installed; a space whose model is missing is simply absent.
///
/// Each embedder is resolved once and kept. A miss is retried as soon as this process finishes an
/// install ([`models::installs`]: a model or the runtime, downloaded from Settings), else after
/// [`EMBEDDER_RETRY`] — so what is installed while the app runs is searchable without a restart,
/// and a missing model does not cost a failed load on every query.
pub fn query_spaces(query: &str) -> Vec<(String, Vec<f32>)> {
    static VISUAL: EmbedderSlot = EmbedderSlot::new();
    static AUDIO: EmbedderSlot = EmbedderSlot::new();
    [
        VISUAL.get(resolve_embedder),
        AUDIO.get(resolve_audio_embedder),
    ]
    .into_iter()
    .flatten()
    .filter_map(|e| {
        let v = e.embed_text(query);
        // A stub embedder answers empty: it has no text space worth searching.
        (!v.is_empty()).then(|| (e.model_id().to_string(), v))
    })
    .collect()
}

/// The least cosine a SigLIP neighbour must reach to be **close** to a query (IDENTIFICATION-AND-
/// SEARCH §5B "or nothing", ADR-0038). Under it, a picture or model does not rank for the query.
///
/// From the one SigLIP measurement on file (`lodestash_ai::zeroshot`, 2026-08-30): a real Synty
/// atlas against the label vocabulary, each label embedded bare as a query is. Its correct labels
/// read **0.113, 0.097 and 0.079**; its wrong ones 0.052–0.079. So no absolute floor tells a weak
/// right match from a strong wrong one (0.079 is both), and the floor is set to cut neither: **under
/// every correct reading** by 0.009 — more than the 0.005 its closest facet's top three spanned —
/// and over the unrelated tail (six of its eleven wrong readings, 0.052–0.063). It drops what reads
/// as unrelated; it does not certify what remains.
pub const SIGLIP_NEAR_FLOOR: f32 = 0.07;

/// The floor an AI search holds `model_id`'s space to (ADR-0038): SigLIP's measured one, and none
/// for any other space — CLAP's cosines have never been measured here, so every sound neighbour
/// still ranks.
pub fn near_floor(model_id: &str) -> Option<f32> {
    (model_id == SIGLIP_MODEL_ID).then_some(SIGLIP_NEAR_FLOOR)
}

/// A query embedded into each space (`query_spaces`, `Engine::embed_query`) as the catalog's
/// search asks it: each space with its [`near_floor`]. One mapping for the Library's AI mode and
/// the agents' `semantic_search`, so the two find nothing close alike.
pub fn floored_spaces(
    spaces: &[(String, Vec<f32>)],
) -> Vec<lodestash_core::catalog::QuerySpace<'_>> {
    spaces
        .iter()
        .map(|(model_id, vector)| lodestash_core::catalog::QuerySpace {
            model_id,
            vector,
            floor: near_floor(model_id),
        })
        .collect()
}

/// How long a failed embedder resolve is remembered before [`query_spaces`] tries again.
pub const EMBEDDER_RETRY: std::time::Duration = std::time::Duration::from_secs(60);

/// An embedder a pass and its workers share.
pub type SharedEmbedder = Arc<dyn lodestash_ai::embedder::Embedder + Send + Sync>;

type Resolve = Arc<dyn Fn() -> Option<SharedEmbedder> + Send + Sync>;

/// Where the engine gets its embedders: the models installed on this machine
/// ([`Models::installed`]), or whatever a test hands it. Resolving loads the model, so callers
/// resolve once per pass (a kick) or once per run (the idle lane) and keep the result.
#[derive(Clone)]
pub struct Models {
    visual: Resolve,
    audio: Resolve,
}

impl Models {
    /// SigLIP and CLAP from the model directory, when their files and a runtime are there.
    pub fn installed() -> Self {
        Self {
            visual: Arc::new(resolve_embedder),
            audio: Arc::new(resolve_audio_embedder),
        }
    }

    /// These embedders, whatever is installed — `None` for a space with no model.
    pub fn fixed(visual: Option<SharedEmbedder>, audio: Option<SharedEmbedder>) -> Self {
        Self {
            visual: Arc::new(move || visual.clone()),
            audio: Arc::new(move || audio.clone()),
        }
    }

    /// Whatever these functions resolve, each time they are asked — a test's way to count loads.
    #[cfg(test)]
    pub(crate) fn resolving(
        visual: impl Fn() -> Option<SharedEmbedder> + Send + Sync + 'static,
        audio: impl Fn() -> Option<SharedEmbedder> + Send + Sync + 'static,
    ) -> Self {
        Self {
            visual: Arc::new(visual),
            audio: Arc::new(audio),
        }
    }

    /// The pixel space (images, models, materials).
    pub fn visual(&self) -> Option<SharedEmbedder> {
        (self.visual)()
    }

    /// The audio space.
    pub fn audio(&self) -> Option<SharedEmbedder> {
        (self.audio)()
    }
}

/// One embedder, and when and at which [`models::installs`] it was last tried.
struct EmbedderSlot(std::sync::Mutex<SlotState>);

struct SlotState {
    embedder: Option<SharedEmbedder>,
    tried: Option<(std::time::Instant, u64)>,
}

impl EmbedderSlot {
    const fn new() -> Self {
        Self(std::sync::Mutex::new(SlotState {
            embedder: None,
            tried: None,
        }))
    }

    /// The loaded embedder, resolving it on first use, once an install has finished since the last
    /// miss, or once a remembered miss has aged out. The lock is held across the load so
    /// concurrent first queries wait for one load, not start two.
    fn get(&self, resolve: fn() -> Option<SharedEmbedder>) -> Option<SharedEmbedder> {
        let mut slot = self.0.lock().unwrap_or_else(|p| p.into_inner());
        let installs = models::installs();
        let retry = slot
            .tried
            .is_none_or(|(at, seen)| seen != installs || at.elapsed() >= EMBEDDER_RETRY);
        if slot.embedder.is_none() && retry {
            slot.embedder = resolve();
            slot.tried = Some((std::time::Instant::now(), installs));
        }
        slot.embedder.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static RESOLVES: AtomicUsize = AtomicUsize::new(0);

    fn nothing_installed() -> Option<SharedEmbedder> {
        RESOLVES.fetch_add(1, Ordering::SeqCst);
        None
    }

    /// R4 (review M10): a miss is remembered — but not past an install. A runtime or a model
    /// downloaded from Settings is tried on the next query, not a minute later.
    #[test]
    fn a_remembered_miss_is_tried_again_once_something_is_installed() {
        let slot = EmbedderSlot::new();
        assert!(slot.get(nothing_installed).is_none());
        assert!(slot.get(nothing_installed).is_none());
        assert_eq!(RESOLVES.load(Ordering::SeqCst), 1, "a miss is remembered");
        // An install finishing in this process. (Binding a runtime is `tests/runtime_after_
        // install.rs`'s, in a process of its own: `ort`'s path is once per process.)
        models::installed_now();
        assert!(slot.get(nothing_installed).is_none());
        assert_eq!(
            RESOLVES.load(Ordering::SeqCst),
            2,
            "an install retries at once"
        );
    }
}

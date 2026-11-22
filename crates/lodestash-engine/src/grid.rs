//! Grid ordering rules shared by the reads (pure functions), split out of the egui `app.rs` (B1).
//! The snapshot's folder and sort helpers went with it (v2 P8); what is left is the one rule the
//! SQL reads still share.
use lodestash_core::types::MediaType;

/// Sort-by-Type ordering: **enum declaration order**, unclassified last.
///
/// Not alphabetical on the code string — that would put `audio` before `model_3d` and give the
/// two frontends different grids for the same query. This is the one home for that rule.
pub fn media_key(mt: Option<MediaType>) -> u8 {
    mt.map(|m| m as u8).unwrap_or(255)
}

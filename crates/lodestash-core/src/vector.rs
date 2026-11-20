//! Brute-force vector search primitives for hybrid search (DATA-MODEL §3, §2 vec_asset;
//! IDENTIFICATION-AND-SEARCH §5.B). Pure `std` — the embeddings themselves are produced
//! elsewhere (`lodestash-ai`); this is just the KNN retriever.
//!
//! ponytail: O(n·d) brute force, comfortably fast to ~100k vectors per DATA-MODEL §3.
//! The [`VectorIndex`] trait is the seam a disk-based ANN (LanceDB/HNSW) swaps in behind
//! past ~1M vectors; nothing above this module knows which index it's talking to.

/// Cosine similarity of two equal-length vectors, in `[-1.0, 1.0]`. Returns `0.0` on a
/// length mismatch or a zero-magnitude vector — never `NaN`/`inf`.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

/// The similarity of `candidate` to `query`, or `None` when `candidate` is not in the query's
/// space at all: another dimension, or no direction (all zeros — on either side).
///
/// A vector with no direction used to score `0.0`, which is a *rank*: above every real match
/// that scores below zero (review B9). Nothing writes one any more (ADR-0028), and one that is
/// met anyway is not a candidate.
pub fn similarity(query: &[f32], candidate: &[f32]) -> Option<f32> {
    let has_direction = |v: &[f32]| v.iter().any(|x| *x != 0.0);
    (query.len() == candidate.len() && has_direction(query) && has_direction(candidate))
        .then(|| cosine_similarity(query, candidate))
}

/// K-nearest-neighbour retrieval seam. Returns `(asset_id, similarity)` most-similar-first,
/// at most `k` items.
pub trait VectorIndex {
    fn knn(&self, query: &[f32], k: usize) -> Vec<(i64, f32)>;
}

/// In-memory brute-force [`VectorIndex`]: scores every candidate by [`cosine_similarity`].
/// Candidates are `(asset_id, embedding)` — typically the pre-filtered set loaded via
/// `Catalog::embeddings_for_knn`.
pub struct BruteForceIndex {
    items: Vec<(i64, Vec<f32>)>,
}

impl BruteForceIndex {
    pub fn new(items: Vec<(i64, Vec<f32>)>) -> Self {
        Self { items }
    }

    /// Nearest neighbours **among `eligible` only** — the filter is applied before scoring, not
    /// after (v1 plan S09).
    ///
    /// Post-filtering a top-K is how a trashed asset, or one the current facets exclude, silently
    /// costs a live asset its place in the results: the slot is spent on a candidate the caller
    /// then drops. Scoring only the eligible set cannot leak a stale candidate and is cheaper.
    pub fn knn_eligible(
        &self,
        query: &[f32],
        k: usize,
        eligible: &std::collections::HashSet<i64>,
    ) -> Vec<(i64, f32)> {
        if k == 0 {
            return Vec::new();
        }
        let mut scored: Vec<(i64, f32)> = self
            .items
            .iter()
            .filter(|(id, _)| eligible.contains(id))
            .filter_map(|(id, v)| Some((*id, similarity(query, v)?)))
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        scored.truncate(k);
        scored
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl VectorIndex for BruteForceIndex {
    fn knn(&self, query: &[f32], k: usize) -> Vec<(i64, f32)> {
        if k == 0 || self.items.is_empty() {
            return Vec::new();
        }
        // A candidate of another dimension, or with no direction, is not in this space: a real
        // pipeline never mixes dims per model, but a stale row must neither panic the search nor
        // take a place in it.
        let mut scored: Vec<(i64, f32)> = self
            .items
            .iter()
            .filter_map(|(id, v)| Some((*id, similarity(query, v)?)))
            .collect();
        // Similarity DESC, ties broken by ascending id for determinism.
        scored.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });
        scored.truncate(k);
        scored
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn cosine_edge_cases() {
        assert!(approx(cosine_similarity(&[1.0, 0.0], &[1.0, 0.0]), 1.0));
        assert!(approx(cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]), 0.0));
        assert!(approx(cosine_similarity(&[1.0, 0.0], &[-1.0, 0.0]), -1.0));
        assert_eq!(cosine_similarity(&[0.0, 0.0], &[1.0, 1.0]), 0.0, "zero mag");
        assert_eq!(cosine_similarity(&[1.0], &[1.0, 0.0]), 0.0, "len mismatch");
        // Magnitude-invariant.
        assert!(approx(cosine_similarity(&[2.0, 0.0], &[9.0, 0.0]), 1.0));
    }

    #[test]
    fn knn_orders_by_similarity() {
        let idx = BruteForceIndex::new(vec![
            (10, vec![1.0, 0.0]), // identical to query
            (20, vec![0.0, 1.0]), // orthogonal
            (30, vec![0.9, 0.1]), // close
        ]);
        let hits = idx.knn(&[1.0, 0.0], 2);
        assert_eq!(hits.len(), 2, "respects k");
        assert_eq!(hits[0].0, 10, "identical is closest");
        assert_eq!(hits[1].0, 30, "then the near one");
    }

    #[test]
    fn knn_tie_break_is_deterministic() {
        // Two identical vectors → equal score → ascending id wins.
        let idx = BruteForceIndex::new(vec![(50, vec![1.0, 0.0]), (40, vec![1.0, 0.0])]);
        assert_eq!(idx.knn(&[1.0, 0.0], 2), vec![(40, 1.0), (50, 1.0)]);
    }

    #[test]
    fn knn_empty_and_zero_k() {
        assert!(BruteForceIndex::new(vec![]).knn(&[1.0], 5).is_empty());
        let idx = BruteForceIndex::new(vec![(1, vec![1.0])]);
        assert!(idx.knn(&[1.0], 0).is_empty(), "k==0 → empty");
        assert!(!idx.is_empty() && idx.len() == 1);
    }

    #[test]
    fn knn_excludes_wrong_dimension_without_panic() {
        let idx = BruteForceIndex::new(vec![
            (1, vec![1.0, 0.0]),
            (2, vec![1.0, 0.0, 0.0]), // wrong dim: not in this space at all
        ]);
        assert_eq!(idx.knn(&[1.0, 0.0], 5), vec![(1, 1.0)]);
    }

    /// Review B9. A vector that says nothing — all zeros, what a stage that could not read a
    /// file used to store — scored `0.0` and so outranked every real match that scores below
    /// zero. It is not a match of anything and must not be a candidate.
    #[test]
    fn a_zero_vector_never_outranks_a_real_match_that_scores_below_zero() {
        let idx = BruteForceIndex::new(vec![
            (1, vec![0.0, 0.0]),   // unread file, as the stages used to store it
            (2, vec![-1.0, 0.2]),  // a real vector, pointing away from the query
            (3, vec![-0.5, -1.0]), // another
        ]);
        let query = [1.0, 0.0];
        let ids = |hits: Vec<(i64, f32)>| hits.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(idx.knn(&query, 3)), vec![3, 2]);
        let all: std::collections::HashSet<i64> = [1, 2, 3].into();
        assert_eq!(ids(idx.knn_eligible(&query, 3, &all)), vec![3, 2]);
        // And a query that says nothing matches nothing.
        assert!(idx.knn(&[0.0, 0.0], 3).is_empty());
    }
}

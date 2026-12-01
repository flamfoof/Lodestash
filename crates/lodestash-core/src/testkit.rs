//! What the catalog's tests share (KANBAN R24): the crawl record. Seven test files each wrote the
//! struct out under a `rec` of their own signature; the record is built here, once, and a file
//! whose tests vary one field says which with [`Record`].

use crate::catalog::CrawlRecord;

/// A crawl record of the file at `rel_path`: named by its last segment, one byte, mtime 1, no
/// content hash, nowhere in the workspace.
pub(crate) fn rec(rel_path: &str, media: &str) -> CrawlRecord {
    CrawlRecord {
        workspace_rel: None,
        content_hash: None,
        rel_path: rel_path.into(),
        name: rel_path.rsplit('/').next().unwrap_or(rel_path).into(),
        media_type: media.into(),
        size_bytes: 1,
        mtime: 1,
    }
}

/// The fields a test varies on a [`rec`].
pub(crate) trait Record {
    /// `size_bytes`.
    fn sized(self, bytes: i64) -> Self;
    /// `mtime`.
    fn at(self, mtime: i64) -> Self;
    /// `content_hash`; `None` is a file the crawl did not hash.
    fn hashed(self, hash: Option<&str>) -> Self;
}

impl Record for CrawlRecord {
    fn sized(mut self, bytes: i64) -> Self {
        self.size_bytes = bytes;
        self
    }

    fn at(mut self, mtime: i64) -> Self {
        self.mtime = mtime;
        self
    }

    fn hashed(mut self, hash: Option<&str>) -> Self {
        self.content_hash = hash.map(str::to_string);
        self
    }
}

//! What Lodestash wrote, and whether a file is still that (KANBAN R20,
//! [ADR-0046](../../../docs/decisions/ADR-0046-undo-and-overwrite-keep-what-you-changed.md)).
//!
//! Every file Lodestash writes into a project or an export folder is recorded with its length and
//! the BLAKE3 of its bytes ([`Fingerprint`], M44) — the hash the catalog already keeps for content
//! (DATA-MODEL §5). Undo removes, and an overwrite replaces, only a file that still has both; a
//! file the person edited, or their own file now at that name, is **changed** and kept. A record
//! from before M44 has no fingerprint: nothing can show its file is unchanged, so it is kept too.

use std::io::{self, Read};
use std::path::Path;

pub use lodestash_core::catalog::Fingerprint;

/// Whether the file at a recorded path is still what Lodestash wrote there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// A regular file with the recorded length and hash: Lodestash's own copy, untouched.
    Unchanged,
    /// Anything else — other bytes, another length, a link or a folder: the person's now.
    Changed,
    /// The record has no fingerprint (written before M44): it cannot be told, so it is kept.
    Unrecorded,
}

/// Judge the file at `path` against what was recorded there. The length is compared first, so a
/// file of another size is never read. A link is judged as itself, never followed: Lodestash
/// writes regular files only. An error reading it (gone, in use) is the caller's to say.
pub fn judge(path: &Path, recorded: Option<&Fingerprint>) -> io::Result<Verdict> {
    let Some(recorded) = recorded else {
        // Still asked of the disk, so a file already gone reads as gone, not as unrecorded.
        std::fs::symlink_metadata(path)?;
        return Ok(Verdict::Unrecorded);
    };
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() || meta.len() != recorded.size {
        return Ok(Verdict::Changed);
    }
    let now = of_file(path)?;
    Ok(if now == *recorded {
        Verdict::Unchanged
    } else {
        Verdict::Changed
    })
}

/// The fingerprint of the regular file at `path`, read whole (streamed). `None` for a link, a
/// folder or a file that cannot be read.
pub fn of_regular_file(path: &Path) -> Option<Fingerprint> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    of_file(path).ok()
}

fn of_file(path: &Path) -> io::Result<Fingerprint> {
    let mut reader = Hashing::new(std::fs::File::open(path)?);
    io::copy(&mut reader, &mut io::sink())?;
    Ok(reader.finish())
}

/// The fingerprint of `bytes` (a `.meta` held in memory).
pub fn of_bytes(bytes: &[u8]) -> Fingerprint {
    Fingerprint {
        size: bytes.len() as u64,
        blake3: blake3::hash(bytes).to_hex().to_string(),
    }
}

/// A reader that fingerprints what passes through it — so a copy is fingerprinted from the bytes
/// it wrote, without reading them twice.
pub struct Hashing<R> {
    inner: R,
    hasher: blake3::Hasher,
    size: u64,
}

impl<R: Read> Hashing<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            hasher: blake3::Hasher::new(),
            size: 0,
        }
    }

    /// What has been read so far.
    pub fn finish(&self) -> Fingerprint {
        Fingerprint {
            size: self.size,
            blake3: self.hasher.finalize().to_hex().to_string(),
        }
    }
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.hasher.update(&buf[..n]);
        self.size += n as u64;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_unchanged_only_with_its_length_and_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.mat");
        std::fs::write(&f, b"written").unwrap();
        let fp = of_regular_file(&f).expect("a regular file");
        assert_eq!(fp, of_bytes(b"written"), "read and in-memory agree");
        assert_eq!(
            fp.blake3,
            lodestash_ingest::crawler::hash_file(&f).unwrap(),
            "the catalog's own content hash"
        );
        assert_eq!(judge(&f, Some(&fp)).unwrap(), Verdict::Unchanged);
        std::fs::write(&f, b"Written").unwrap();
        assert_eq!(
            judge(&f, Some(&fp)).unwrap(),
            Verdict::Changed,
            "same length, other bytes"
        );
        std::fs::write(&f, b"written, then edited").unwrap();
        assert_eq!(judge(&f, Some(&fp)).unwrap(), Verdict::Changed);
        assert_eq!(judge(&f, None).unwrap(), Verdict::Unrecorded);
        std::fs::remove_file(&f).unwrap();
        assert_eq!(
            judge(&f, Some(&fp)).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(judge(&f, None).unwrap_err().kind(), io::ErrorKind::NotFound);
        std::fs::create_dir(&f).unwrap();
        assert_eq!(
            judge(&f, Some(&fp)).unwrap(),
            Verdict::Changed,
            "a folder now"
        );
        assert_eq!(of_regular_file(&f), None);
    }

    #[test]
    fn a_hashing_reader_fingerprints_what_passed_through() {
        let mut r = Hashing::new(&b"some bytes"[..]);
        let mut out = Vec::new();
        r.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"some bytes");
        assert_eq!(r.finish(), of_bytes(b"some bytes"));
    }
}

//! Where **Delete** sends a file: the operating system's recycle bin, never `remove_file`
//! (ADR-0027). A seam, so a test puts files in a folder of its own and **no test ever touches the
//! real recycle bin**.
//!
//! Which bin an engine uses is its config's ([`crate::EngineConfig::recycle`]): the app's own
//! locations get the system bin; a config laid out under a test's directory
//! ([`crate::EngineConfig::under`]), or one whose config dir was overridden
//! (`LODESTASH_CONFIG_DIR`), gets a folder bin beside it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Why one file did not go to the bin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecycleError {
    /// The volume has no recycle bin (a network share, some removable media). Refused: nothing
    /// falls back to unlinking the file.
    NoBin(String),
    /// The move failed — permissions, the file in use.
    Failed(String),
}

/// Moves a file to a recycle bin.
pub trait RecycleBin: Send + Sync {
    fn recycle(&self, path: &Path) -> Result<(), RecycleError>;
}

/// Which bin, as configuration: comparable and printable, unlike the bin itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recycle {
    /// The operating system's (the `trash` crate).
    System,
    /// A folder standing in for one — tests, and any engine whose config is not the app's own.
    Folder(PathBuf),
}

impl Recycle {
    pub fn bin(&self) -> Arc<dyn RecycleBin> {
        match self {
            // The engine's own unit tests never reach the real bin, whatever config they build.
            #[cfg(test)]
            Recycle::System => Arc::new(NoBin),
            #[cfg(not(test))]
            Recycle::System => Arc::new(SystemBin),
            Recycle::Folder(dir) => Arc::new(FolderBin(dir.clone())),
        }
    }
}

/// The operating system's recycle bin.
pub struct SystemBin;

impl RecycleBin for SystemBin {
    fn recycle(&self, path: &Path) -> Result<(), RecycleError> {
        trash::delete(path).map_err(|e| {
            let why = e.to_string();
            // `trash` reports a volume without a bin as an OS error it could not complete; on
            // every platform that failure leaves the file where it was, which is the guarantee.
            match e {
                trash::Error::Unknown { .. } | trash::Error::Os { .. } => RecycleError::Failed(why),
                _ => RecycleError::NoBin(why),
            }
        })
    }
}

/// A folder that plays the recycle bin: the file is moved into it under a unique name. What a test
/// inspects to see a deletion, and what a non-default engine uses.
pub struct FolderBin(pub PathBuf);

impl RecycleBin for FolderBin {
    fn recycle(&self, path: &Path) -> Result<(), RecycleError> {
        std::fs::create_dir_all(&self.0).map_err(|e| RecycleError::Failed(e.to_string()))?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".into());
        let dest = self
            .0
            .join(format!("{}-{name}", uuid::Uuid::new_v4().simple()));
        std::fs::rename(path, &dest).map_err(|e| RecycleError::Failed(e.to_string()))
    }
}

/// A bin that refuses everything as a volume without one — the refusal path, for tests.
pub struct NoBin;

impl RecycleBin for NoBin {
    fn recycle(&self, _: &Path) -> Result<(), RecycleError> {
        Err(RecycleError::NoBin("this volume has no recycle bin".into()))
    }
}

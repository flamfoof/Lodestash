//! Why a stage could not do its work for one asset (ADR-0028, DATA-MODEL §8.1).
//!
//! A stage that cannot read, decode or draw an asset returns a [`StageFault`], and the store
//! phase records it ([`note`]). Nothing is written in the result's place: no zero vector, no
//! empty tag set, no empty facets. What the catalog knew stays; the queue flag stays raised; the
//! asset leaves that stage's queue until something changes or the person retries.

use std::path::Path;

use lodestash_core::catalog::{Catalog, FailureKind, StageKey, VisualEmbedJob};

/// One stage's failure for one asset: its class, and one line saying what happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageFault {
    pub kind: FailureKind,
    pub reason: String,
}

impl StageFault {
    /// The bytes are not where the catalog says they are.
    pub fn unreachable(reason: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Unreachable,
            reason: reason.into(),
        }
    }

    /// The bytes are there and cannot be used.
    pub fn unreadable(reason: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Unreadable,
            reason: reason.into(),
        }
    }

    /// The stage's own machinery failed.
    pub fn failed(reason: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Failed,
            reason: reason.into(),
        }
    }

    /// Not an error: a model with no geometry (an animation clip, an empty file) has nothing for
    /// a drawing stage to draw (M37). Recorded so it is not asked again, and counted nowhere.
    pub fn nothing_to_draw() -> Self {
        Self {
            kind: FailureKind::NothingToDraw,
            reason: "the model has no geometry to draw".into(),
        }
    }
}

impl std::fmt::Display for StageFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind.as_str(), self.reason)
    }
}

/// Is the file a job names there to be read? `Err` says which kind of absence it is: a library
/// folder that is gone (a drive unplugged, a share offline) is not a file that is gone, and
/// neither is a file the system will not let us open.
pub fn check_file(job: &VisualEmbedJob, path: &Path) -> Result<(), StageFault> {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => Err(StageFault::unreadable(format!(
            "{} is not a file",
            path.display()
        ))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let root = Path::new(&job.source_root);
            // An extracted file lives in the workspace, not under the library folder.
            let in_library = job.disk_path.is_some();
            if in_library && !job.source_root.is_empty() && !root.is_dir() {
                Err(StageFault::unreachable(format!(
                    "the library folder {} is not there",
                    root.display()
                )))
            } else {
                Err(StageFault::unreachable(format!(
                    "{} is not there",
                    path.display()
                )))
            }
        }
        Err(e) => Err(StageFault::unreadable(format!(
            "{} could not be opened: {e}",
            path.display()
        ))),
    }
}

/// Record `fault` against `asset_id` for `stage`. A catalog that refuses the row is logged: the
/// asset then stays in the queue and is tried again, which is the old behaviour, not a new one.
pub fn note(cat: &Catalog, asset_id: i64, stage: StageKey, fault: &StageFault) {
    tracing::warn!(asset_id, stage = stage.as_str(), %fault, "stage failed; recorded");
    if let Err(e) = cat.record_stage_failure(asset_id, stage, fault.kind, &fault.reason) {
        tracing::warn!(%e, asset_id, "the stage failure could not be recorded");
    }
}

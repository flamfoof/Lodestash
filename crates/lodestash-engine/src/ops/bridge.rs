//! Approvals, the bridge, relink and retarget, and import / export history (v2 P7 API plan,
//! slice 6c) — `Ui` audience.
//!
//! **Approving is the person's alone.** The gate exists so that the person at the machine
//! confirms what something else asked for; a bearer holder that could approve would be approving
//! its own request. The router refuses a bearer caller every operation here before it runs.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError};

use super::{core_err, identify::job_status, job_not_found};
use crate::jobs::JobState;
use crate::writer::Op;
use crate::{Engine, Origin};

fn unprocessable(message: impl Into<String>) -> ApiError {
    ApiError::new(codes::INVALID, message)
}

/// How long `retarget_preview` waits for a candidate's manifest before answering `busy`. A
/// multi-GB `.unitypackage` is read end to end to list its entries; that is not a request
/// thread's work (v2 P8 Task 9).
pub(crate) const MANIFEST_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// How many finished manifest reads are kept.
const MANIFESTS_KEPT: usize = 8;

/// One candidate archive's manifest — its entries' GUIDs, or why it could not be read — read on
/// a worker and kept by the file's path, size and mtime, so a request that timed out finds it
/// done when it asks again, and a changed file is read afresh.
#[derive(Default)]
pub(crate) struct ManifestReads {
    slots: std::sync::Mutex<Vec<(ManifestKey, std::sync::Arc<ManifestSlot>)>>,
    /// What reads a manifest instead of the archive reader — a test's.
    read: std::sync::Mutex<Option<std::sync::Arc<ManifestFn>>>,
}

/// Reads one archive's entry GUIDs.
pub(crate) type ManifestFn = dyn Fn(&std::path::Path) -> Result<Vec<String>, String> + Send + Sync;

fn read_guids(path: &std::path::Path) -> Result<Vec<String>, String> {
    lodestash_ingest::unitypackage::read_manifest(path)
        .map(|entries| entries.into_iter().map(|e| e.guid).collect())
        .map_err(|e| e.to_string())
}

type ManifestKey = (PathBuf, u64, Option<std::time::SystemTime>);

#[derive(Default)]
struct ManifestSlot {
    done: std::sync::Mutex<Option<Result<Vec<String>, String>>>,
    ready: std::sync::Condvar,
}

impl ManifestReads {
    /// The manifest of `path`, waiting at most `wait`: `None` while it is still being read.
    fn guids(
        &self,
        path: &std::path::Path,
        wait: std::time::Duration,
    ) -> Option<Result<Vec<String>, String>> {
        let meta = std::fs::metadata(path).ok();
        let key: ManifestKey = (
            path.to_path_buf(),
            meta.as_ref().map(|m| m.len()).unwrap_or(0),
            meta.and_then(|m| m.modified().ok()),
        );
        let slot = {
            let mut slots = super::lock(&self.slots);
            match slots.iter().find(|(k, _)| *k == key) {
                Some((_, slot)) => slot.clone(),
                None => {
                    let slot = std::sync::Arc::new(ManifestSlot::default());
                    let (worker, file) = (slot.clone(), key.0.clone());
                    let read = super::lock(&self.read).clone();
                    std::thread::spawn(move || {
                        let read = match read {
                            Some(read) => read(&file),
                            None => read_guids(&file),
                        };
                        *super::lock(&worker.done) = Some(read);
                        worker.ready.notify_all();
                    });
                    slots.push((key, slot.clone()));
                    // The oldest go first; one still being read finishes for nobody.
                    let over = slots.len().saturating_sub(MANIFESTS_KEPT);
                    slots.drain(..over);
                    slot
                }
            }
        };
        let done = super::lock(&slot.done);
        let (done, _) = slot
            .ready
            .wait_timeout_while(done, wait, |d| d.is_none())
            .unwrap_or_else(|p| p.into_inner());
        done.clone()
    }
}

/// How many finished relink hashes are kept — enough for a folder relink's files (one path, two
/// numbers and a hash each), so a folder whose reading overran the deadline is answered from here
/// on the retry.
const RELINK_HASHES_KEPT: usize = 4096;

/// Reads one file's BLAKE3 instead of the crawler's — a test's.
pub(crate) type RelinkHashFn = dyn Fn(&std::path::Path) -> std::io::Result<String> + Send + Sync;

/// A file's identity for the relink hash cache: its path, length and modification time — a
/// file rewritten in place is read afresh.
type FileStamp = (PathBuf, u64, Option<std::time::SystemTime>);

/// The candidates `relink_asset_preview` has hashed (UI-SPEC §11.1 "Missing files"). The hash is
/// heavy work ([`Engine::heavy`]): a multi-GB file must not hold a request thread past the
/// deadline, so a hash that overruns publishes here when it finishes, and the retry — or the
/// `relink_asset` that follows the verdict — answers without reading the file again.
#[derive(Default)]
pub(crate) struct RelinkHashes {
    done: std::sync::Arc<std::sync::Mutex<Vec<(FileStamp, String)>>>,
    /// What hashes a candidate instead of the crawler — a test's.
    hash: std::sync::Mutex<Option<std::sync::Arc<RelinkHashFn>>>,
}

impl RelinkHashes {
    fn get(&self, key: &FileStamp) -> Option<String> {
        super::lock(&self.done)
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, h)| h.clone())
    }
}

fn stamp_of(path: &std::path::Path, meta: &std::fs::Metadata) -> FileStamp {
    (path.to_path_buf(), meta.len(), meta.modified().ok())
}

/// A path inside a library's folder as the catalog writes it: relative, `/`-separated.
fn rel_of(inside: &std::path::Path) -> String {
    inside
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// What a folder relink would leave missing, said in a few words: one reason alone needs no
/// count (`a different file`, `not in that folder`); several are counted (`1 a different file,
/// 2 not in that folder`).
fn left_line(left: &[(&str, usize)]) -> String {
    let said = |why: &str, n: usize| match (why, n) {
        ("different", 1) => "a different file",
        ("different", _) => "different files",
        ("not_found", _) => "not in that folder",
        ("held", 1) => "its place held by an asset with data of its own",
        ("held", _) => "their places held by assets with data of their own",
        ("unverified", _) => "never read (rescan the library instead)",
        ("not_missing", 1) => "back where the catalog has it (a rescan clears the mark)",
        ("not_missing", _) => "back where the catalog has them (a rescan clears the mark)",
        _ => "leading out of the library",
    };
    match left {
        [(why, n)] => said(why, *n).to_string(),
        _ => left
            .iter()
            .map(|&(why, n)| format!("{n} {}", said(why, n)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// The parent folder of an in-project path (`Assets/Wildlife/Beaver.fbx` → `Assets/Wildlife`).
fn dest_directory(dest_path: Option<&str>) -> String {
    let Some(p) = dest_path else {
        return String::new();
    };
    let p = p.trim_end_matches(['/', '\\']);
    match p.rfind(['/', '\\']) {
        Some(i) if i > 0 => p[..i].to_string(),
        _ => String::new(),
    }
}

impl Engine {
    /// The API adapter says which loopback port it bound (`bridge_status`).
    pub fn set_bridge_port(&self, port: u16) {
        self.agents()
            .bridge_port
            .store(u32::from(port), Ordering::Relaxed);
    }

    /// `approve_job` / `deny_job` — only a job that is waiting on the person.
    pub(crate) fn decide(&self, job_id: &str, approve: bool) -> Result<JobStatus, ApiError> {
        let job = self.jobs().get(job_id).ok_or_else(job_not_found)?;
        if job.state() != JobState::AwaitingApproval {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!(
                    "this job is not waiting for approval — it is {}",
                    job.state().as_str()
                ),
            ));
        }
        if approve {
            self.approve_job(job_id);
        } else {
            self.deny_job(job_id);
        }
        job_status(&job)
    }

    /// `bridge_status`.
    pub(crate) fn bridge_status(&self) -> BridgeStatus {
        let port = u16::try_from(self.agents().bridge_port.load(Ordering::Relaxed))
            .ok()
            .filter(|p| *p != 0);
        let total = crate::config::agent_tool_names().count();
        let (enabled, bytes_released, agent_producer) = self.config_store().read(|c| {
            (
                c.mcp_enabled_tools().map_or(total, |on| on.len()),
                !crate::egress::agent_release(c).is_empty(),
                c.agent_producer_id.clone(),
            )
        });
        BridgeStatus {
            live: port.is_some(),
            port,
            token_set: port.is_some(),
            tools_enabled: enabled,
            tools_total: total,
            bytes_released,
            agent_producer,
        }
    }

    /// `list_agent_tools` (UI-SPEC §11.5, ALLOWED ACTIONS): every agent tool in the catalog's
    /// order, each with the switch the gate reads.
    pub(crate) fn agent_tools(&self) -> AgentTools {
        let enabled = self.config_store().read(|c| c.mcp_enabled_tools());
        let tools = lodestash_protocol::OPERATIONS
            .iter()
            .filter(|op| op.audience == lodestash_protocol::Audience::Agent)
            .map(|op| AgentTool {
                name: op.name.to_string(),
                summary: op.summary.to_string(),
                effect: match op.effect {
                    lodestash_protocol::Effect::Read => AgentToolEffect::Read,
                    lodestash_protocol::Effect::Write => AgentToolEffect::Write,
                    lodestash_protocol::Effect::Job => AgentToolEffect::Job,
                    lodestash_protocol::Effect::Gated => AgentToolEffect::Gated,
                },
                enabled: enabled.as_ref().is_none_or(|on| on.contains(op.name)),
            })
            .collect();
        AgentTools { tools }
    }

    /// `set_agent_tool`: one switch, changed inside the config store's own update, so two
    /// switches flipped at once both land. Only a name the catalog lists as an agent tool —
    /// exactly as written — is a switch; anything else is `not_found` and nothing is saved.
    pub(crate) fn switch_agent_tool(&self, args: SetAgentToolArgs) -> Result<AgentTools, ApiError> {
        let Some(name) = crate::config::agent_tool_names().find(|t| *t == args.name) else {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("no agent tool is called {:?}", args.name),
            ));
        };
        self.config_store()
            .update(|c| {
                c.mcp_disabled_tools.retain(|t| t != name);
                if !args.enabled {
                    c.mcp_disabled_tools.push(name.to_string());
                }
            })
            .map_err(|e| {
                ApiError::new(
                    codes::UNAVAILABLE,
                    format!("the tool switch was not saved: {e}"),
                )
            })?;
        Ok(self.agent_tools())
    }

    /// An absolute folder that exists, or `422`.
    fn folder(path: &str) -> Result<PathBuf, ApiError> {
        let p = PathBuf::from(path);
        if path.trim().is_empty() || !p.is_absolute() || !p.is_dir() {
            return Err(unprocessable(format!(
                "{path:?} is not an absolute path to a folder"
            )));
        }
        Ok(p)
    }

    fn known_source(&self, id: i64) -> Result<(), ApiError> {
        self.source_infos()?
            .iter()
            .any(|s| s.id == id)
            .then_some(())
            .ok_or_else(|| ApiError::new(codes::NOT_FOUND, format!("no library has id {id}")))
    }

    /// `relink_preview` — how many of the library's files the folder has, by relative path.
    pub(crate) fn relink_preview(&self, args: RelinkArgs) -> Result<MatchCount, ApiError> {
        self.known_source(args.source_id)?;
        let root = Self::folder(&args.path)?;
        let p =
            self.with_reader(|cat| cat.relink_preview(args.source_id, &root).map_err(core_err))?;
        Ok(MatchCount {
            matched: p.matched.max(0) as usize,
            total: p.total.max(0) as usize,
        })
    }

    /// `relink_source` — the library's folder moved. A rename, not a rescan: every asset keeps
    /// its identity, tags and history.
    pub(crate) fn relink_source(&self, args: RelinkArgs) -> Result<WriteAnswer, ApiError> {
        self.known_source(args.source_id)?;
        let new_root = Self::folder(&args.path)?;
        let saved = self.person(
            Op::RelinkSource {
                source_id: args.source_id,
                new_root,
            },
            (codes::CONFLICT, "The library was not relinked."),
        )?;
        // Where it is now decides whether it is available.
        let refreshed = self.refresh_sources()?;
        Ok(WriteAnswer {
            gen: refreshed.gen,
            ..saved
        })
    }

    /// `missing_files` — a library's assets whose files a scan could not find, by path.
    pub(crate) fn missing_files(&self, args: MissingFilesArgs) -> Result<MissingFiles, ApiError> {
        self.known_source(args.source_id)?;
        let limit = args.limit.unwrap_or(50).clamp(1, 500);
        let (total, rows) =
            self.with_reader(|cat| cat.missing_files(args.source_id, limit).map_err(core_err))?;
        Ok(MissingFiles {
            source_id: args.source_id,
            total,
            files: rows
                .into_iter()
                .map(|m| MissingFileRow {
                    asset_id: m.asset_id,
                    name: m.name,
                    rel_path: m.rel_path,
                    media_type: m.media_type,
                    size_bytes: m.size_bytes,
                })
                .collect(),
        })
    }

    /// `relink_asset_preview` — the verdict, before anything is written.
    pub(crate) fn relink_asset_preview(
        &self,
        args: AssetRelinkArgs,
    ) -> Result<AssetRelinkVerdict, ApiError> {
        Ok(self.judge_relink(&args)?.0)
    }

    /// `relink_asset` — judged again, then written by the writer, which judges the catalog's half
    /// once more in its own transaction. A refusal writes nothing and is `409` with the reason.
    pub(crate) fn relink_asset(&self, args: AssetRelinkArgs) -> Result<WriteAnswer, ApiError> {
        let (verdict, place) = self.judge_relink(&args)?;
        let Some(place) = place.filter(|_| verdict.ok) else {
            return Err(ApiError::new(codes::CONFLICT, verdict.message));
        };
        self.person(
            Op::RelinkAsset {
                asset_id: args.asset_id,
                place,
            },
            (codes::CONFLICT, "The asset was not relinked."),
        )
    }

    /// Judge pointing one asset at a file (or the folder it is in now): the engine's half — the
    /// asset may be relinked at all, the place resolves inside its own library, the bytes are read
    /// — then the catalog's ([`lodestash_core::catalog::Catalog::relink_judgement`]). The place
    /// to write comes back only when the verdict is `ok`.
    fn judge_relink(
        &self,
        args: &AssetRelinkArgs,
    ) -> Result<
        (
            AssetRelinkVerdict,
            Option<lodestash_core::catalog::RelinkPlace>,
        ),
        ApiError,
    > {
        use lodestash_core::catalog::{RelinkJudgement, RelinkPlace};
        let subject = self
            .with_reader(|cat| cat.relink_subject(args.asset_id).map_err(core_err))?
            .ok_or_else(|| {
                ApiError::new(
                    codes::NOT_FOUND,
                    format!("no asset has id {}", args.asset_id),
                )
            })?;
        let chosen = PathBuf::from(args.path.trim());
        if args.path.trim().is_empty() || !chosen.is_absolute() {
            return Err(unprocessable(format!(
                "{:?} is not an absolute path",
                args.path
            )));
        }
        let name = &subject.name;
        let library = &subject.source_name;
        let no = |verdict: &str, message: String, path: Option<&std::path::Path>| {
            Ok((
                AssetRelinkVerdict {
                    verdict: verdict.into(),
                    ok: false,
                    message,
                    path: path.map(|p| p.to_string_lossy().into_owned()),
                    rel_path: None,
                    other_id: None,
                    other_name: None,
                },
                None,
            ))
        };
        if subject.trashed {
            return no(
                "trashed",
                format!("{name} is in the Trash — restore it first, then relink it."),
                None,
            );
        }
        if subject.in_pack {
            return no(
                "in_pack",
                format!("{name} is inside a pack and has no file of its own — if the pack's archive moved, Retarget… it in Packages."),
                None,
            );
        }
        let root = PathBuf::from(&subject.root_path);
        let real_root = match std::fs::canonicalize(&root) {
            Ok(r) if subject.source_state != "unavailable" && r.is_dir() => r,
            _ => {
                return no(
                    "library_unavailable",
                    format!("{library}'s folder cannot be reached — relink the library itself (Settings → Watched sources); every asset in it follows."),
                    None,
                )
            }
        };
        if crate::paths::under(&root, &subject.rel_path).is_file() {
            return no(
                "not_missing",
                format!("{name}'s file is where the catalog has it — nothing to relink. A rescan of {library} clears the missing mark."),
                None,
            );
        }
        let file_name = subject
            .rel_path
            .rsplit('/')
            .next()
            .unwrap_or(&subject.rel_path)
            .to_string();
        let candidate = if chosen.is_dir() {
            chosen.join(&file_name)
        } else {
            chosen.clone()
        };
        if !candidate.is_file() {
            let message = if chosen.is_dir() {
                format!("There is no {file_name} in that folder.")
            } else {
                "Nothing is at that path.".to_string()
            };
            return no("not_found", message, Some(&candidate));
        }
        let real = std::fs::canonicalize(&candidate)
            .map_err(|e| unprocessable(format!("{} cannot be read: {e}", candidate.display())))?;
        let Ok(inside) = real.strip_prefix(&real_root) else {
            let other = self
                .source_infos()?
                .into_iter()
                .filter(|s| s.id != subject.source_id)
                .find(|s| std::fs::canonicalize(&s.root_path).is_ok_and(|r| real.starts_with(r)));
            return match other {
                Some(o) => no(
                    "other_library",
                    format!("That file is in another library ({}) — a file is not moved between libraries; it is listed there as an asset of its own.", o.name),
                    Some(&candidate),
                ),
                None => no(
                    "outside",
                    format!("That file is outside {library}'s folder — Lodestash only points at files inside a library. Add its folder as a library, or relink the whole library if it moved."),
                    Some(&candidate),
                ),
            };
        };
        let rel_path = inside
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let meta = std::fs::metadata(&real)
            .map_err(|e| unprocessable(format!("{} cannot be read: {e}", candidate.display())))?;
        let content_hash = self.relink_hash(&real, &meta, &candidate)?;
        let place = RelinkPlace {
            rel_path: rel_path.clone(),
            size_bytes: meta.len() as i64,
            mtime: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
            content_hash,
        };
        let judged = self.with_reader(|cat| {
            cat.relink_judgement(args.asset_id, &place)
                .map_err(core_err)
        })?;
        let (verdict, message, other) = match &judged {
            RelinkJudgement::Same => (
                "same",
                format!("Same bytes as {name} was catalogued with — it will point at {rel_path}, keeping its tags, favourite, collections and history. Nothing on disk moves."),
                None,
            ),
            RelinkJudgement::Absorbs { asset_id, name: copy } => (
                "absorbs",
                format!("Same bytes — {rel_path} is listed as {copy}, a copy with nothing of yours on it: {name} takes its place and {copy}'s entry is removed. No file is touched."),
                Some((*asset_id, copy.clone())),
            ),
            RelinkJudgement::Different => (
                "different",
                format!("That file's content is not {name}'s — a different file is a different asset (identity follows content). A rescan lists it as an asset of its own."),
                None,
            ),
            RelinkJudgement::Unverified => (
                "unverified",
                format!("{name} was never read, so nothing can say that file is the same one — rescan {library} instead."),
                None,
            ),
            RelinkJudgement::Held { asset_id, name: holder } => (
                "held",
                format!("{rel_path} is already {holder} in the library, with its own tags or history — two assets are never merged."),
                Some((*asset_id, holder.clone())),
            ),
        };
        let ok = judged.writes();
        Ok((
            AssetRelinkVerdict {
                verdict: verdict.into(),
                ok,
                message,
                path: Some(candidate.to_string_lossy().into_owned()),
                rel_path: Some(rel_path),
                other_id: other.as_ref().map(|o| o.0),
                other_name: other.map(|o| o.1),
            },
            ok.then_some(place),
        ))
    }

    /// The BLAKE3 of a relink candidate (`real`, canonical), as the crawler writes it: from the
    /// cache when this file — by path, length and modification time — was hashed already;
    /// otherwise read as heavy work ([`Engine::heavy`]: a slot, `busy` when both are taken, and
    /// `deadline_exceeded` past the deadline while the read runs on and publishes for the retry).
    fn relink_hash(
        &self,
        real: &std::path::Path,
        meta: &std::fs::Metadata,
        shown: &std::path::Path,
    ) -> Result<String, ApiError> {
        let mut one = self.relink_hashes(vec![(
            real.to_path_buf(),
            meta.clone(),
            shown.to_path_buf(),
        )])?;
        Ok(one.remove(0))
    }

    /// [`Self::relink_hash`] for many files at once — a folder relink's: those not cached are read
    /// in **one** heavy job, each published to the cache as it is read, so a folder that overruns
    /// the deadline is finished by the job and a retry answers from the cache. `(real, metadata,
    /// shown)` per file; the hashes come back in that order.
    fn relink_hashes(
        &self,
        files: Vec<(PathBuf, std::fs::Metadata, PathBuf)>,
    ) -> Result<Vec<String>, ApiError> {
        let hashes = &self.agents().relink_hashes;
        let keys: Vec<FileStamp> = files.iter().map(|(r, m, _)| stamp_of(r, m)).collect();
        let cached: Vec<Option<String>> = keys.iter().map(|k| hashes.get(k)).collect();
        let todo: Vec<(FileStamp, String)> = keys
            .iter()
            .zip(&files)
            .zip(&cached)
            .filter(|(_, c)| c.is_none())
            .map(|((k, f), _)| (k.clone(), f.2.display().to_string()))
            .collect();
        let mut fresh: std::collections::HashMap<FileStamp, String> = if todo.is_empty() {
            Default::default()
        } else {
            let hash = super::lock(&hashes.hash).clone();
            let done = hashes.done.clone();
            self.heavy(move || {
                let mut read = std::collections::HashMap::new();
                for (key, shown) in todo {
                    let bytes = match &hash {
                        Some(hash) => hash(&key.0),
                        None => lodestash_ingest::crawler::hash_file(&key.0),
                    };
                    let h =
                        bytes.map_err(|e| unprocessable(format!("{shown} cannot be read: {e}")))?;
                    let mut done = super::lock(&done);
                    done.retain(|(k, _)| k != &key);
                    done.push((key.clone(), h.clone()));
                    let over = done.len().saturating_sub(RELINK_HASHES_KEPT);
                    done.drain(..over);
                    drop(done);
                    read.insert(key, h);
                }
                Ok(read)
            })?
        };
        Ok(keys
            .iter()
            .zip(cached)
            .map(|(k, c)| c.or_else(|| fresh.remove(k)).unwrap_or_default())
            .collect())
    }

    /// `relink_folder_preview` — the verdict on a folder, before anything is written.
    pub(crate) fn relink_folder_preview(
        &self,
        args: FolderRelinkArgs,
    ) -> Result<FolderRelinkVerdict, ApiError> {
        Ok(self.judge_folder(&args)?.0)
    }

    /// `relink_folder` — judged again, then written by the writer in one transaction, which
    /// judges each file's catalog half once more. Nothing matched is `409` with the reason, and
    /// writes nothing. `changed` is the number of assets relinked.
    pub(crate) fn relink_folder(&self, args: FolderRelinkArgs) -> Result<WriteAnswer, ApiError> {
        let (verdict, places) = self.judge_folder(&args)?;
        if !verdict.ok || places.is_empty() {
            return Err(ApiError::new(codes::CONFLICT, verdict.message));
        }
        self.person(
            Op::RelinkFolder { places },
            (codes::CONFLICT, "The folder's files were not relinked."),
        )
    }

    /// Judge a folder relink: the engine's half — the library is reachable, the folder is inside
    /// it, each missing file under `from` is looked for at the same place under it and read — then
    /// each file's catalog half ([`lodestash_core::catalog::Catalog::relink_judgement`]), exactly
    /// as one file's relink is judged. The places to write come back for the files that match.
    #[allow(clippy::type_complexity)]
    fn judge_folder(
        &self,
        args: &FolderRelinkArgs,
    ) -> Result<
        (
            FolderRelinkVerdict,
            Vec<(i64, lodestash_core::catalog::RelinkPlace)>,
        ),
        ApiError,
    > {
        use lodestash_core::catalog::{RelinkJudgement, RelinkPlace};
        let source = self
            .source_infos()?
            .into_iter()
            .find(|s| s.id == args.source_id)
            .ok_or_else(|| {
                ApiError::new(
                    codes::NOT_FOUND,
                    format!("no library has id {}", args.source_id),
                )
            })?;
        let from = args.from.trim().replace('\\', "/");
        let from = from.trim_matches('/').to_string();
        if from
            .split('/')
            .any(|part| part == ".." || part == "." || (part.is_empty() && !from.is_empty()))
        {
            return Err(unprocessable(format!(
                "{:?} is not a folder of the library, relative to its folder",
                args.from
            )));
        }
        let chosen = Self::folder(&args.path)?;
        let library = &source.name;
        let shown_from = if from.is_empty() {
            format!("{library}'s folder")
        } else {
            from.clone()
        };
        let verdict =
            |verdict: &str, message: String, rel_path: Option<String>| FolderRelinkVerdict {
                verdict: verdict.into(),
                ok: false,
                message,
                rel_path,
                total: 0,
                matched: 0,
                absorbs: 0,
                left: Vec::new(),
            };
        let root = PathBuf::from(&source.root_path);
        let real_root = match std::fs::canonicalize(&root) {
            Ok(r) if source.state != "unavailable" && r.is_dir() => r,
            _ => {
                return Ok((
                    verdict(
                        "library_unavailable",
                        format!("{library}'s folder cannot be reached — relink the library itself (Settings → Watched sources); every asset in it follows."),
                        None,
                    ),
                    Vec::new(),
                ))
            }
        };
        let missing = self.with_reader(|cat| {
            cat.missing_files_under(args.source_id, &from)
                .map_err(core_err)
        })?;
        if missing.is_empty() {
            return Ok((
                verdict(
                    "nothing_missing",
                    format!(
                        "No file of {library} under {shown_from} is missing — nothing to relink."
                    ),
                    None,
                ),
                Vec::new(),
            ));
        }
        let real_folder = std::fs::canonicalize(&chosen)
            .map_err(|e| unprocessable(format!("{} cannot be read: {e}", chosen.display())))?;
        let Ok(inside) = real_folder.strip_prefix(&real_root) else {
            let other = self
                .source_infos()?
                .into_iter()
                .filter(|s| s.id != args.source_id)
                .find(|s| {
                    std::fs::canonicalize(&s.root_path).is_ok_and(|r| real_folder.starts_with(r))
                });
            let total = missing.len();
            let (code, message) = match other {
                Some(o) => ("other_library", format!("That folder is in another library ({}) — files are not moved between libraries; its files are listed there as assets of their own.", o.name)),
                None => ("outside", format!("That folder is outside {library}'s folder — Lodestash only points at files inside a library. If the whole library moved, relink the library instead.")),
            };
            return Ok((
                FolderRelinkVerdict {
                    total,
                    ..verdict(code, message, None)
                },
                Vec::new(),
            ));
        };
        let rel_folder = rel_of(inside);

        // Each missing file at the same place under the chosen folder.
        let mut left: Vec<(&'static str, usize)> = Vec::new();
        let mut leave = |why: &'static str| match left.iter_mut().find(|(w, _)| *w == why) {
            Some((_, n)) => *n += 1,
            None => left.push((why, 1)),
        };
        let mut found: Vec<(i64, String, std::fs::Metadata)> = Vec::new();
        let mut files: Vec<(PathBuf, std::fs::Metadata, PathBuf)> = Vec::new();
        for m in &missing {
            if crate::paths::under(&root, &m.rel_path).is_file() {
                leave("not_missing");
                continue;
            }
            let rest = if from.is_empty() {
                m.rel_path.as_str()
            } else {
                &m.rel_path[from.len() + 1..]
            };
            let candidate = crate::paths::under(&real_folder, rest);
            let Ok(real) = std::fs::canonicalize(&candidate) else {
                leave("not_found");
                continue;
            };
            let Ok(meta) = std::fs::metadata(&real) else {
                leave("not_found");
                continue;
            };
            if !meta.is_file() {
                leave("not_found");
                continue;
            }
            let Ok(inside) = real.strip_prefix(&real_root) else {
                leave("outside");
                continue;
            };
            found.push((m.asset_id, rel_of(inside), meta.clone()));
            files.push((real, meta, candidate));
        }
        let hashes = self.relink_hashes(files)?;
        let places: Vec<(i64, RelinkPlace)> = found
            .into_iter()
            .zip(hashes)
            .map(|((id, rel_path, meta), content_hash)| {
                (
                    id,
                    RelinkPlace {
                        rel_path,
                        size_bytes: meta.len() as i64,
                        mtime: meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0),
                        content_hash,
                    },
                )
            })
            .collect();
        let judged = self.with_reader(|cat| {
            places
                .iter()
                .map(|(id, place)| cat.relink_judgement(*id, place).map_err(core_err))
                .collect::<Result<Vec<_>, _>>()
        })?;
        let mut absorbs = 0;
        let mut writes = Vec::new();
        for ((id, place), j) in places.into_iter().zip(&judged) {
            match j {
                RelinkJudgement::Same => writes.push((id, place)),
                RelinkJudgement::Absorbs { .. } => {
                    absorbs += 1;
                    writes.push((id, place));
                }
                RelinkJudgement::Different => leave("different"),
                RelinkJudgement::Unverified => leave("unverified"),
                RelinkJudgement::Held { .. } => leave("held"),
            }
        }
        // Said in one order, whatever order the files came in: the content first, then the place.
        const ORDER: [&str; 6] = [
            "different",
            "not_found",
            "held",
            "unverified",
            "not_missing",
            "outside",
        ];
        left.sort_by_key(|(why, _)| ORDER.iter().position(|o| o == why));
        let (total, matched) = (missing.len(), writes.len());
        let stay = left_line(&left);
        let files_word = |n: usize| if n == 1 { "file" } else { "files" };
        let message = if matched > 0 {
            let copies = match absorbs {
                0 => String::new(),
                1 => " One place is listed as a copy with nothing of yours on it; its entry is removed.".into(),
                n => format!(" {n} places are listed as copies with nothing of yours on them; their entries are removed."),
            };
            let rest = if stay.is_empty() {
                String::new()
            } else {
                format!(" {} would stay missing: {stay}.", total - matched)
            };
            format!(
                "{matched} of {total} missing {} under {shown_from} {} in {rel} with the bytes {} catalogued with — {} keeps its tags, favourite, collections and history.{rest}{copies} Nothing on disk moves.",
                files_word(total),
                if matched == 1 { "is" } else { "are" },
                if matched == 1 { "it was" } else { "they were" },
                if matched == 1 { "it" } else { "each" },
                rel = if rel_folder.is_empty() { format!("{library}'s folder") } else { rel_folder.clone() },
            )
        } else {
            format!(
                "None of the {total} missing {} under {shown_from} is in that folder with the bytes it was catalogued with: {stay}. A different file is a different asset — nothing would be relinked.",
                files_word(total)
            )
        };
        Ok((
            FolderRelinkVerdict {
                verdict: if matched > 0 { "matched" } else { "none" }.into(),
                ok: matched > 0,
                message,
                rel_path: Some(rel_folder),
                total,
                matched,
                absorbs,
                left: left
                    .into_iter()
                    .map(|(why, count)| RelinkLeft {
                        why: why.into(),
                        count,
                    })
                    .collect(),
            },
            writes,
        ))
    }

    #[cfg(test)]
    pub(crate) fn set_relink_hasher(&self, hash: std::sync::Arc<RelinkHashFn>) {
        *super::lock(&self.agents().relink_hashes.hash) = Some(hash);
    }

    /// An absolute path to a `.unitypackage` that exists, or `422`.
    fn archive(path: &str) -> Result<PathBuf, ApiError> {
        let p = PathBuf::from(path);
        if path.trim().is_empty() || !p.is_absolute() || !p.is_file() {
            return Err(unprocessable(format!(
                "{path:?} is not an absolute path to a file"
            )));
        }
        Ok(p)
    }

    fn known_package(&self, id: i64) -> Result<(), ApiError> {
        self.with_reader(|cat| cat.list_packages().map_err(core_err))?
            .iter()
            .any(|p| p.id == id)
            .then_some(())
            .ok_or_else(|| ApiError::new(codes::NOT_FOUND, format!("no package has id {id}")))
    }

    /// `retarget_preview` — how many of the pack's entries the candidate archive has, by GUID.
    /// A publisher's update reshuffles GUIDs legitimately, so this reports and the person decides.
    ///
    /// The archive is read on a worker, not on the request's thread: the request waits at most
    /// [`MANIFEST_WAIT`] and answers `busy` ("still reading — ask again") if the read is not
    /// done; the finished read is kept, so asking again answers at once.
    pub(crate) fn retarget_preview(&self, args: RetargetArgs) -> Result<MatchCount, ApiError> {
        self.known_package(args.package_id)?;
        let candidate = Self::archive(&args.path)?;
        let wait = *super::lock(&self.agents().manifest_wait);
        let guids = self
            .agents()
            .manifests
            .guids(&candidate, wait)
            .ok_or_else(|| {
                ApiError::new(
                    codes::BUSY,
                    format!("{} is still being read — ask again in a moment.", args.path),
                )
            })?
            .map_err(|e| {
                unprocessable(format!("{} could not be read as a package: {e}", args.path))
            })?;
        let (matched, total) = self.with_reader(|cat| {
            cat.retarget_match(args.package_id, &guids)
                .map_err(core_err)
        })?;
        Ok(MatchCount { matched, total })
    }

    #[cfg(test)]
    pub(crate) fn set_manifest_wait(&self, wait: std::time::Duration) {
        *super::lock(&self.agents().manifest_wait) = wait;
    }

    #[cfg(test)]
    pub(crate) fn set_manifest_reader(&self, read: std::sync::Arc<ManifestFn>) {
        *super::lock(&self.agents().manifests.read) = Some(read);
    }

    /// `retarget_package` — the pack's archive is somewhere else now. Only the path moves.
    pub(crate) fn retarget_package(&self, args: RetargetArgs) -> Result<WriteAnswer, ApiError> {
        self.known_package(args.package_id)?;
        Self::archive(&args.path)?;
        self.person(
            Op::RetargetPackage {
                package_id: args.package_id,
                new_path: args.path,
            },
            (codes::CONFLICT, "The package was not retargeted."),
        )
    }

    /// `recent_imports` — every project's runs, or one project's when `project_id` names it.
    pub(crate) fn import_runs(
        &self,
        limit: Option<usize>,
        project_id: Option<i64>,
    ) -> Result<ImportBatches, ApiError> {
        let limit = limit.unwrap_or(4).clamp(1, 50);
        let rows = self.with_reader(|cat| {
            cat.recent_import_batches(limit, project_id)
                .map_err(core_err)
        })?;
        Ok(ImportBatches {
            batches: rows
                .into_iter()
                .map(|b| ImportBatch {
                    dest: dest_directory(b.sample_dest.as_deref()),
                    batch_id: b.batch_id,
                    project_id: b.project_id,
                    project_name: b.project_name,
                    file_count: b.file_count,
                    imported_at: b.imported_at,
                })
                .collect(),
        })
    }

    /// `recent_exports`.
    pub(crate) fn recent_exports(&self, limit: Option<usize>) -> Result<ExportBatches, ApiError> {
        let limit = limit.unwrap_or(4).clamp(1, 50);
        let rows = self.with_reader(|cat| cat.recent_export_batches(limit).map_err(core_err))?;
        Ok(ExportBatches {
            batches: rows
                .into_iter()
                .map(|b| ExportBatch {
                    batch_id: b.batch_id,
                    dest_path: b.dest_path,
                    files: b.files,
                    exported_at: b.exported_at,
                })
                .collect(),
        })
    }

    /// `undo_import` / `undo_export` — send the files that run copied, still as it wrote them, to
    /// the recycle bin, and forget it (ADR-0046). The writer fences each to the names and the
    /// folder the run recorded; originals, and files the person changed, are never in scope.
    pub(crate) fn undo_batch(
        &self,
        batch_id: String,
        import: bool,
    ) -> Result<UndoneBatch, ApiError> {
        if batch_id.trim().is_empty() {
            return Err(unprocessable("batch_id must not be empty"));
        }
        let known = self.with_reader(|cat| {
            Ok(if import {
                cat.recent_import_batches(usize::MAX >> 1, None)
                    .map_err(core_err)?
                    .iter()
                    .any(|b| b.batch_id == batch_id)
            } else {
                cat.recent_export_batches(usize::MAX >> 1)
                    .map_err(core_err)?
                    .iter()
                    .any(|b| b.batch_id == batch_id)
            })
        })?;
        if !known {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("no such run {batch_id:?}"),
            ));
        }
        // The Asset Store cache is fenced like a library root; the writer reads the library roots
        // itself, at the moment it deletes.
        let cache_roots = self.unity_cache_roots();
        // Delete's bin (ADR-0027): a test's engine has a folder of its own, never the real one.
        let bin = self.recycle_bin();
        let op = if import {
            Op::UndoImportBatch {
                batch_id,
                cache_roots,
                bin,
            }
        } else {
            Op::UndoExportBatch {
                batch_id,
                cache_roots,
                bin,
            }
        };
        let r = self
            .writer()
            .run_as(op, Origin::User)
            .map_err(|e| super::write_err(e, (codes::CONFLICT, "The run was not undone.")))?;
        let also: crate::writer::UndoKept = r
            .report
            .clone()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        Ok(UndoneBatch {
            op_id: None,
            changed: r.changed,
            gen: self.catalog_generation(),
            refused: r.refused,
            failed: r.failed,
            kept: r.kept,
            kept_changed: also.changed,
            kept_unverified: also.unverified,
            kept_no_bin: also.no_bin,
        })
    }
}

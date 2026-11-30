//! A pack's archive entries before they are extracted, beyond the browser's list and picture
//! preview (P7 API gaps 4; UI-SPEC §0.2, ENGINE-API §2): a sound entry's waveform, an entry's
//! dependencies read off the archive's own Unity metadata, and **⇢ Add to project** — extract an
//! entry with its dependency closure and hand it to the ordinary import.
//!
//! **Read only, and bounded by this build.** Every archive read here — and the extraction
//! **⇢ Add to project** hands its closure to — goes through `lodestash_ingest::unitypackage`'s
//! verified readers: the archive's own tar header must confirm each catalogued locator
//! (`read_entry_payload`, `read_entry_texts`, and since the 2026-11-22 review the extraction's
//! skip-scan too, which used to trust the offset), and what a `.unitypackage` declares never sizes
//! a read. A request's read takes a heavy-work slot ([`Engine::heavy`]). A Sync clears the locator
//! of an entry the archive no longer holds, so a stale offset is not followed at all. The archive
//! and the Unity Asset Store cache are never written; the import's bytes come from the workspace,
//! where `extract_package_entries`' own path puts them.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use lodestash_core::catalog::{PackageEntryRecord, PackageListing};
use lodestash_ingest::unitypackage::{
    read_entry_payload, read_entry_texts, PayloadError, TextProbe, DEP_TEXT_CAP,
};
use lodestash_protocol::dto::*;
use lodestash_protocol::{codes, ApiError, Caller};
use serde::{Deserialize, Serialize};

use super::packages::{pack_entry, ENTRY_PREVIEW_MAX_BYTES};
use super::projects::{ImportError, ImportKickoff};
use super::{core_err, identify::job_status, origin_of};
use crate::jobs::{Job, JobState, Outcome};
use crate::Engine;

/// The longest sound `package_entry_waveform` decodes (15 minutes): game audio is effects and
/// loops, and the decode is streamed, so this bounds time, not memory.
const ENTRY_WAVE_MAX_SECONDS: u64 = 15 * 60;

/// How many entries a dependency walk reads the text of, in all.
const DEP_MAX_READS: usize = 512;
/// How many forward passes over the archive one walk makes (one per level of references: a
/// prefab, its materials, their textures is two).
const DEP_MAX_ROUNDS: usize = 8;
/// How many payload bytes one walk reads as text, in all.
pub(super) const DEP_MAX_TEXT_BYTES: u64 = 64 * 1024 * 1024;

/// A file of one of Unity's own YAML formats (a material, a prefab, an animator…) by its name —
/// the payloads whose GUID references a walk, or a Level 1 import's reference count, reads.
pub(super) fn is_unity_yaml(name: &str) -> bool {
    reads_of(Some(name)) == Reads::Payload
}

/// Unity's own YAML formats — the payloads whose references a walk reads.
const YAML_EXTENSIONS: &[&str] = &[
    "anim",
    "asset",
    "brush",
    "controller",
    "cubemap",
    "flare",
    "fontsettings",
    "guiskin",
    "lighting",
    "mask",
    "mat",
    "mixer",
    "overridecontroller",
    "physicmaterial",
    "physicsmaterial2d",
    "playable",
    "prefab",
    "preset",
    "rendertexture",
    "signal",
    "spriteatlas",
    "spriteatlasv2",
    "terrainlayer",
    "unity",
];

/// What a walk reads of one entry.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reads {
    /// Its payload: Unity YAML.
    Payload,
    /// Its `.meta`: a model's `externalObjects` remap its materials.
    Meta,
    /// Nothing: a texture or a sound references nothing.
    Nothing,
}

fn reads_of(pathname: Option<&str>) -> Reads {
    let Some(path) = pathname else {
        return Reads::Nothing;
    };
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if YAML_EXTENSIONS.contains(&ext.as_str()) {
        Reads::Payload
    } else if lodestash_ingest::detect::by_extension(Path::new(path))
        == Some(lodestash_core::types::MediaType::Model3d)
    {
        Reads::Meta
    } else {
        Reads::Nothing
    }
}

/// What a dependency walk found, beyond the entries it started from. Cached on disk as JSON.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct Closure {
    /// The pack's entries reached, the starting ones excluded.
    pub(super) reached: Vec<String>,
    pub(super) outside: usize,
    pub(super) complete: bool,
    /// The walk was stopped part-way (the job's cancel): never cached, so the next answer is a
    /// whole walk rather than this partial one served again.
    #[serde(skip)]
    pub(super) cancelled: bool,
}

/// The preview cache could not be written (`package_entry_audio`): our fault, not the archive's.
fn cache_err(e: std::io::Error) -> ApiError {
    tracing::warn!(%e, "a pack entry's audio could not be cached");
    ApiError::new(
        codes::INTERNAL,
        "the media cache could not be written or read",
    )
}

/// An archive read's refusal, as `package_entry_preview` says it.
pub(super) fn payload_err(e: PayloadError) -> ApiError {
    let code = match e {
        PayloadError::TooLarge { .. } => codes::TOO_LARGE,
        PayloadError::Io(_) => codes::UNAVAILABLE,
        PayloadError::ArchiveMissing(_) | PayloadError::SourceChanged(_) => codes::CONFLICT,
    };
    ApiError::new(code, e.to_string())
}

/// Follow the references of `seeds` through the pack's `entries`: a YAML payload's every GUID, a
/// model's `.meta` remaps. A GUID that names an entry is followed; one that does not is counted
/// as `outside`. Bounded by [`DEP_MAX_ROUNDS`] passes, [`DEP_MAX_READS`] entries and
/// [`DEP_MAX_TEXT_BYTES`] of text — reaching one, or an entry whose text could not be read, makes
/// the answer not `complete`.
pub(super) fn walk(
    archive: &Path,
    entries: &HashMap<String, PackageEntryRecord>,
    seeds: &[String],
    cancelled: &dyn Fn() -> bool,
) -> Result<Closure, ApiError> {
    let mut seen: HashSet<String> = seeds.iter().cloned().collect();
    let mut reached: Vec<String> = Vec::new();
    let mut outside: BTreeSet<String> = BTreeSet::new();
    let mut frontier: Vec<String> = seeds.to_vec();
    let (mut reads, mut text_bytes, mut complete) = (0usize, 0u64, true);
    for _ in 0..DEP_MAX_ROUNDS {
        let mut probes = Vec::new();
        for guid in frontier.drain(..) {
            let Some(rec) = entries.get(&guid) else {
                continue;
            };
            let kind = reads_of(rec.pathname.as_deref());
            if kind == Reads::Nothing {
                continue;
            }
            let (Some(offset), Some(size)) = (rec.tar_offset, rec.size_bytes) else {
                complete = false; // no locator: Sync the pack
                continue;
            };
            let (offset, size) = (offset.max(0) as u64, size.max(0) as u64);
            let payload = kind == Reads::Payload;
            if reads >= DEP_MAX_READS
                || (payload
                    && (size > DEP_TEXT_CAP
                        || text_bytes.saturating_add(size) > DEP_MAX_TEXT_BYTES))
            {
                complete = false;
                continue;
            }
            reads += 1;
            if payload {
                text_bytes += size;
            }
            probes.push(TextProbe {
                guid,
                offset,
                size,
                payload,
                meta: kind == Reads::Meta,
            });
        }
        if probes.is_empty() {
            break;
        }
        if cancelled() {
            // What was drained into this pass is unread: the answer is partial, and says so
            // (the post-loop check only sees what is still in `frontier`).
            return Ok(Closure {
                reached,
                outside: outside.len(),
                complete: false,
                cancelled: true,
            });
        }
        for text in read_entry_texts(archive, &probes).map_err(payload_err)? {
            complete &= !text.unread;
            for body in [text.payload, text.meta].into_iter().flatten() {
                for guid in lodestash_ingest::deps::referenced_guids(&body) {
                    if guid == text.guid {
                        continue;
                    }
                    if !entries.contains_key(&guid) {
                        outside.insert(guid);
                    } else if seen.insert(guid.clone()) {
                        reached.push(guid.clone());
                        frontier.push(guid);
                    }
                }
            }
        }
    }
    // References found on the last pass that were never read themselves.
    if frontier
        .iter()
        .any(|g| reads_of(entries.get(g).and_then(|e| e.pathname.as_deref())) != Reads::Nothing)
    {
        complete = false;
    }
    Ok(Closure {
        reached,
        outside: outside.len(),
        complete,
        cancelled: false,
    })
}

/// A cache file's name for something read out of one archive entry: keyed on the archive's path,
/// length and time and the entry's locator, so a replaced archive is read again.
pub(crate) fn entry_cache_key(
    pkg: &PackageListing,
    guid: &str,
    offset: u64,
    size: u64,
) -> Result<String, ApiError> {
    let stamp = std::fs::metadata(&pkg.package_path)
        .ok()
        .filter(|m| m.is_file())
        .ok_or_else(|| {
            ApiError::new(
                codes::CONFLICT,
                format!("{}'s archive is missing — Retarget… it first", pkg.name),
            )
        })?;
    let mut key = blake3::Hasher::new();
    key.update(pkg.package_path.as_bytes());
    key.update(guid.as_bytes());
    key.update(&offset.to_le_bytes());
    key.update(&size.to_le_bytes());
    key.update(&stamp.len().to_le_bytes());
    if let Ok(t) = stamp.modified().and_then(|t| {
        t.duration_since(std::time::UNIX_EPOCH)
            .map_err(std::io::Error::other)
    }) {
        key.update(&t.as_nanos().to_le_bytes());
    }
    Ok(key.finalize().to_hex()[..32].to_string())
}

impl Engine {
    /// The pack, and every entry its archive is recorded with, by GUID.
    pub(super) fn pack_with_entries(
        &self,
        package_id: i64,
    ) -> Result<(PackageListing, HashMap<String, PackageEntryRecord>), ApiError> {
        self.with_reader(|cat| {
            let pkg = cat
                .list_packages()
                .map_err(core_err)?
                .into_iter()
                .find(|p| p.id == package_id)
                .ok_or_else(|| {
                    ApiError::new(codes::NOT_FOUND, format!("no package has id {package_id}"))
                })?;
            let entries = cat
                .list_package_entries(package_id)
                .map_err(core_err)?
                .into_iter()
                .map(|e| (e.guid.clone(), e))
                .collect();
            Ok((pkg, entries))
        })
    }

    /// The pack's browser rows for `guids`, by GUID.
    fn entry_rows(
        &self,
        package_id: i64,
        guids: &HashSet<&str>,
    ) -> Result<HashMap<String, PackEntry>, ApiError> {
        let (rows, _) = self.with_reader(|cat| {
            cat.package_entry_rows(package_id, None, 0, i64::MAX as usize)
                .map_err(core_err)
        })?;
        Ok(rows
            .into_iter()
            .filter(|r| guids.contains(r.guid.as_str()))
            .map(|r| (r.guid.clone(), pack_entry(r)))
            .collect())
    }

    /// `package_entry_waveform` — a sound entry's peaks, decoded straight from the archive
    /// before it is extracted: the same `Waveform` an extracted sound answers. Bounded as the
    /// picture preview is — 32 MiB declared at most, refused before the archive is opened; the
    /// payload verified against its own tar header — and the decode streams, refusing a sound
    /// over 15 minutes. Cached in the preview cache under the archive's stamp.
    pub(crate) fn package_entry_waveform(
        &self,
        args: PackEntryWaveformArgs,
    ) -> Result<Waveform, ApiError> {
        let bars = args.bars.unwrap_or(200);
        if !(16..=2000).contains(&bars) {
            return Err(super::invalid(format!(
                "bars must be between 16 and 2000, not {bars}"
            )));
        }
        let (pkg, entries) = self.pack_with_entries(args.package_id)?;
        let entry = entries.get(&args.guid).ok_or_else(|| {
            ApiError::new(
                codes::NOT_FOUND,
                format!(
                    "{} is not a recorded entry of {} — Sync the pack first",
                    args.guid, pkg.name
                ),
            )
        })?;
        let pathname = entry.pathname.clone().unwrap_or_default();
        if lodestash_ingest::detect::by_extension(Path::new(&pathname))
            != Some(lodestash_core::types::MediaType::Audio)
        {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("{pathname:?} is not a sound — only a sound has a waveform"),
            ));
        }
        let (Some(offset), Some(size)) = (entry.tar_offset, entry.size_bytes) else {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!(
                    "{}'s record of {pathname:?} has no locator — Sync the pack first",
                    pkg.name
                ),
            ));
        };
        let (offset, size) = (offset.max(0) as u64, size.max(0) as u64);
        if size > ENTRY_PREVIEW_MAX_BYTES {
            return Err(ApiError::new(
                codes::TOO_LARGE,
                format!(
                    "{pathname:?} is {size} bytes; an entry is previewed up to {ENTRY_PREVIEW_MAX_BYTES}"
                ),
            ));
        }
        let key = entry_cache_key(&pkg, &entry.guid, offset, size)?;
        let dest = self
            .config()
            .cache_dir
            .join(format!("entry_wave_{key}_{bars}.json"));
        if let Some(cached) = std::fs::read(&dest)
            .ok()
            .and_then(|b| serde_json::from_slice::<Waveform>(&b).ok())
        {
            return Ok(cached);
        }
        // Archive work: under the heavy-work slots and deadline (ENGINE-API §8.2).
        let (archive, guid) = (pkg.package_path.clone(), entry.guid.clone());
        let meta = self.heavy(move || {
            let bytes = read_entry_payload(Path::new(&archive), &guid, offset, size)
                .map_err(payload_err)?;
            crate::audio::waveform_from_bytes(bytes, bars, ENTRY_WAVE_MAX_SECONDS).map_err(|why| {
                ApiError::new(
                    codes::INVALID,
                    format!("{pathname:?} could not be decoded as a sound: {why}"),
                )
            })
        })?;
        let wave = Waveform {
            peaks: meta.peaks,
            duration_s: meta.duration as f64,
        };
        if let Ok(json) = serde_json::to_vec(&wave) {
            let _ = std::fs::create_dir_all(&self.config().cache_dir);
            let _ = std::fs::write(&dest, json);
        }
        Ok(wave)
    }

    /// `package_entry_audio` — a sound entry's own bytes, read out of the archive before it is
    /// extracted, for the pack browser's ▶ (UI-only). Bounded as the waveform is: 32 MiB declared
    /// at most, refused before the archive is opened; the payload verified against its own tar
    /// header (`read_entry_payload`), under a heavy-work slot. The bytes land once in the preview
    /// cache under the archive's stamp — a gzip stream cannot seek, so the byte route serves that
    /// copy, with `Range`, as it serves any file. The archive is only read; nothing is extracted
    /// and the catalog is not written.
    pub(crate) fn package_entry_audio(&self, args: PackEntryArgs) -> Result<FileAnswer, ApiError> {
        let (pkg, entries) = self.pack_with_entries(args.package_id)?;
        let entry = entries.get(&args.guid).ok_or_else(|| {
            ApiError::new(
                codes::NOT_FOUND,
                format!(
                    "{} is not a recorded entry of {} — Sync the pack first",
                    args.guid, pkg.name
                ),
            )
        })?;
        let pathname = entry.pathname.clone().unwrap_or_default();
        let path = Path::new(&pathname);
        if lodestash_ingest::detect::by_extension(path)
            != Some(lodestash_core::types::MediaType::Audio)
        {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!("{pathname:?} is not a sound — only a sound is played"),
            ));
        }
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let (Some(offset), Some(size)) = (entry.tar_offset, entry.size_bytes) else {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!(
                    "{}'s record of {pathname:?} has no locator — Sync the pack first",
                    pkg.name
                ),
            ));
        };
        let (offset, size) = (offset.max(0) as u64, size.max(0) as u64);
        if size > ENTRY_PREVIEW_MAX_BYTES {
            return Err(ApiError::new(
                codes::TOO_LARGE,
                format!(
                    "{pathname:?} is {size} bytes; an entry is played from the archive up to {ENTRY_PREVIEW_MAX_BYTES}"
                ),
            ));
        }
        let key = entry_cache_key(&pkg, &entry.guid, offset, size)?;
        let dest = self
            .config()
            .cache_dir
            .join(format!("entry_audio_{key}.{ext}"));
        let content_type = crate::media::mime_for(&dest).to_string();
        if !dest.is_file() {
            let (archive, guid, out) = (pkg.package_path.clone(), entry.guid.clone(), dest.clone());
            self.heavy(move || {
                let bytes = read_entry_payload(Path::new(&archive), &guid, offset, size)
                    .map_err(payload_err)?;
                // Written beside, then renamed: a reader never sees half a file.
                let parent = out.parent().unwrap_or(Path::new("."));
                std::fs::create_dir_all(parent).map_err(cache_err)?;
                let part = out.with_extension(format!("{ext}.part"));
                std::fs::write(&part, &bytes).map_err(cache_err)?;
                std::fs::rename(&part, &out).map_err(cache_err)?;
                Ok(())
            })?;
        }
        Ok(FileAnswer {
            path: dest,
            content_type,
        })
    }

    /// The closure of `seeds` within the pack, cached per entry when one entry is asked about.
    ///
    /// `cancelled` is a job's cancel, and the walk runs on the job's thread. Without one the
    /// caller is a request, and the walk is archive work under the heavy-work slots and deadline
    /// ([`Engine::heavy`], ENGINE-API §8.2) — a cached answer takes no slot.
    pub(super) fn closure_of(
        &self,
        pkg: &PackageListing,
        entries: &HashMap<String, PackageEntryRecord>,
        seeds: &[String],
        cancelled: Option<&dyn Fn() -> bool>,
    ) -> Result<Closure, ApiError> {
        if !Path::new(&pkg.package_path).is_file() {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!("{}'s archive is missing — Retarget… it first", pkg.name),
            ));
        }
        let cache = match seeds {
            [one] => entries.get(one).map(|e| {
                let key = entry_cache_key(
                    pkg,
                    one,
                    e.tar_offset.unwrap_or(0).max(0) as u64,
                    e.size_bytes.unwrap_or(0).max(0) as u64,
                );
                key.map(|k| self.config().cache_dir.join(format!("entry_deps_{k}.json")))
            }),
            _ => None,
        }
        .transpose()?;
        if let Some(found) = cache
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Closure>(&b).ok())
            .filter(|c| c.reached.iter().all(|g| entries.contains_key(g)))
        {
            return Ok(found);
        }
        let found = match cancelled {
            Some(cancelled) => walk(Path::new(&pkg.package_path), entries, seeds, cancelled)?,
            None => {
                let archive = std::path::PathBuf::from(&pkg.package_path);
                let (entries, seeds) = (entries.clone(), seeds.to_vec());
                self.heavy(move || walk(&archive, &entries, &seeds, &|| false))?
            }
        };
        if let (Some(path), false, Ok(json)) = (cache, found.cancelled, serde_json::to_vec(&found))
        {
            let _ = std::fs::create_dir_all(&self.config().cache_dir);
            let _ = std::fs::write(path, json);
        }
        Ok(found)
    }

    /// `package_entry_dependencies` — what one entry needs from its own archive (the count beside
    /// **⇢ Add to project**), read off the archive's Unity metadata: the GUID references in a
    /// YAML payload (a material, a prefab, an animator) and in a model's `.meta`, followed through
    /// the pack. Bounded by the walk's limits ([`walk`]); the archive is only read.
    pub(crate) fn package_entry_dependencies(
        &self,
        args: PackEntryArgs,
    ) -> Result<PackEntryDependencies, ApiError> {
        let (pkg, entries) = self.pack_with_entries(args.package_id)?;
        if !entries.contains_key(&args.guid) {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!(
                    "{} is not a recorded entry of {} — Sync the pack first",
                    args.guid, pkg.name
                ),
            ));
        }
        let found = self.closure_of(&pkg, &entries, std::slice::from_ref(&args.guid), None)?;
        let wanted: HashSet<&str> = found.reached.iter().map(String::as_str).collect();
        let mut rows: Vec<PackEntry> = self
            .entry_rows(args.package_id, &wanted)?
            .into_values()
            .collect();
        rows.sort_by(|a, b| (&a.pathname, &a.guid).cmp(&(&b.pathname, &b.guid)));
        Ok(PackEntryDependencies {
            package_id: args.package_id,
            guid: args.guid,
            entries: rows,
            outside: found.outside,
            complete: found.complete,
        })
    }

    /// `import_package_entries` — **⇢ Add to project** from the pack browser, as a job (kind
    /// `add_to_project`). Checked before it starts: the pack, its archive, every GUID one of its
    /// recorded entries, and a project to import into. The job then walks the entries' dependency
    /// closure within the pack (when asked), **extracts** what of it is catalogued and not yet in
    /// the workspace — through `extract_package_entries`' own path, so the pack's one-at-a-time
    /// queue and its minting apply — and hands the assets to the ordinary import
    /// (`import_to_project`'s dup-guard, queue and ack; the ack writes the undo record). Its result
    /// is [`EntriesImported`]; the import's own job waits for the Unity plugin.
    pub(crate) fn import_entries(
        &self,
        caller: &Caller,
        args: ImportEntriesArgs,
    ) -> Result<JobStatus, ApiError> {
        if args.guids.is_empty() || args.guids.len() > 1000 {
            return Err(super::invalid("guids must name 1 to 1000 entries"));
        }
        let (pkg, entries) = self.pack_with_entries(args.package_id)?;
        if !Path::new(&pkg.package_path).is_file() {
            return Err(ApiError::new(
                codes::CONFLICT,
                format!("{}'s archive is missing — Retarget… it first", pkg.name),
            ));
        }
        if let Some(stranger) = args.guids.iter().find(|g| !entries.contains_key(*g)) {
            return Err(ApiError::new(
                codes::NOT_FOUND,
                format!(
                    "{stranger} is not a recorded entry of {} — Sync the pack first",
                    pkg.name
                ),
            ));
        }
        lodestash_core::catalog::check_project_prefs(None, args.dest_subfolder.as_deref())
            .map_err(|e| super::invalid(e.to_string()))?;
        let project = self.with_reader(|cat| {
            let projects = cat.list_projects().map_err(core_err)?;
            Ok(match args.project_id {
                Some(id) => Some(projects.into_iter().find(|p| p.id == id).ok_or_else(|| {
                    ApiError::new(codes::NOT_FOUND, format!("no project has id {id}"))
                })?),
                None => projects.into_iter().find(|p| p.is_active),
            })
        })?;
        let project = project.ok_or_else(|| ImportError::NoProject.into_api(""))?;
        let n = args.guids.len();
        let label = format!(
            "Add {} from {} to {}",
            entries_word(n),
            pkg.name,
            project.name
        );
        let job = self.jobs().create(
            "add_to_project",
            label,
            origin_of(caller),
            JobState::Queued,
            true,
        );
        let (engine, carried, caller) = (self.clone(), job.clone(), *caller);
        std::thread::spawn(move || {
            let (_, guard) = engine.jobs().adopt(carried.clone());
            let cancelled = || carried.is_cancelled();
            match engine.run_import_entries(&caller, &carried, &pkg, &entries, args, project.id) {
                Ok(done) => {
                    let queued = done.queued;
                    carried.set_result(serde_json::to_value(done).unwrap_or_default());
                    guard.finish(Outcome::of(Ok(queued), cancelled()));
                }
                Err(why) => guard.finish(Outcome::of(Err(why), cancelled())),
            }
        });
        job_status(&job)
    }

    fn run_import_entries(
        &self,
        caller: &Caller,
        job: &Arc<Job>,
        pkg: &PackageListing,
        entries: &HashMap<String, PackageEntryRecord>,
        args: ImportEntriesArgs,
        project_id: i64,
    ) -> Result<EntriesImported, String> {
        let cancelled = || job.is_cancelled();
        let mut all = args.guids.clone();
        let (mut outside, mut complete) = (0, true);
        if args.with_dependencies {
            let found = self
                .closure_of(pkg, entries, &args.guids, Some(&cancelled))
                .map_err(|e| e.message)?;
            for g in found.reached {
                if !all.contains(&g) {
                    all.push(g);
                }
            }
            (outside, complete) = (found.outside, found.complete);
        }
        if cancelled() {
            return Err("cancelled".into());
        }
        let wanted: HashSet<&str> = all.iter().map(String::as_str).collect();
        let rows = self.entry_rows(pkg.id, &wanted).map_err(|e| e.message)?;
        let named = |g: &str| {
            rows.get(g)
                .and_then(|r| r.pathname.clone())
                .unwrap_or_else(|| g.to_string())
        };
        let (importable, mut not_importable): (Vec<&String>, Vec<&String>) = all
            .iter()
            .partition(|g| rows.get(g.as_str()).is_some_and(|r| r.media_type.is_some()));
        let need: Vec<String> = importable
            .iter()
            .filter(|g| !rows.get(g.as_str()).is_some_and(|r| r.extracted))
            .map(|g| g.to_string())
            .collect();
        if importable.is_empty() {
            return Err(format!(
                "nothing in it is an asset Lodestash imports ({}) — a prefab or a script comes \
                 with the assets it uses",
                all.iter().map(|g| named(g)).collect::<Vec<_>>().join(", ")
            ));
        }
        let extracted = need.len();
        if !need.is_empty() {
            self.extract_and_wait(caller, pkg, need, job)?;
        }
        // Read again: extraction minted what had no asset.
        let rows = self.entry_rows(pkg.id, &wanted).map_err(|e| e.message)?;
        let mut asset_ids = Vec::new();
        for g in importable {
            match rows.get(g.as_str()).and_then(|r| r.asset_id) {
                Some(id) if !asset_ids.contains(&id) => asset_ids.push(id),
                Some(_) => {}
                None => not_importable.push(g),
            }
        }
        if asset_ids.is_empty() {
            return Err("the extraction left no asset to import".into());
        }
        let kickoff = self
            .import_as(
                caller,
                ImportRequest {
                    asset_ids: asset_ids.clone(),
                    project_id: Some(project_id),
                    dest_subfolder: args.dest_subfolder,
                    with_dependencies: args.with_dependencies,
                    existing: Default::default(),
                },
            )
            .map_err(|e| e.into_api("nothing to import").message)?;
        // The import's own dup-guard answer (ENGINE-API §5.4), not a second look at the records.
        let (import_job_id, already) = match kickoff {
            ImportKickoff::Started {
                job,
                skipped_existing,
                ..
            } => (Some(job.id.clone()), skipped_existing.len()),
            ImportKickoff::AllAlreadyImported {
                imported_existing, ..
            } => (None, imported_existing.len()),
            ImportKickoff::Conflict { existing, .. } => (None, existing.len()),
        };
        Ok(EntriesImported {
            project_id,
            entries: all.len(),
            extracted,
            queued: asset_ids.len().saturating_sub(already),
            already_imported: already,
            import_job_id,
            not_importable: not_importable.iter().map(|g| named(g)).collect(),
            not_importable_guids: not_importable.into_iter().cloned().collect(),
            outside,
            complete,
        })
    }

    /// Extract `guids` through `extract_package_entries`' path and wait for that job to end —
    /// passing a cancel of `outer` on to it.
    fn extract_and_wait(
        &self,
        caller: &Caller,
        pkg: &PackageListing,
        guids: Vec<String>,
        outer: &Arc<Job>,
    ) -> Result<(), String> {
        let n = guids.len();
        let started = self
            .unpack_entries(
                caller,
                pkg.id,
                Some(guids),
                format!("Extract {} from {}", entries_word(n), pkg.name),
            )
            .map_err(|e| e.message)?;
        let inner = self
            .jobs()
            .get(&started.job_id)
            .ok_or("the extraction's job is gone")?;
        while !inner.state().is_terminal() {
            if outer.is_cancelled() {
                inner.cancel();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        match inner.state() {
            JobState::Done => Ok(()),
            JobState::Cancelled => Err("the extraction was cancelled".into()),
            _ => Err(inner
                .error()
                .unwrap_or_else(|| "the extraction failed".into())),
        }
    }
}

/// `1 entry`, `3 entries`.
fn entries_word(n: usize) -> String {
    if n == 1 {
        "1 entry".into()
    } else {
        format!("{n} entries")
    }
}

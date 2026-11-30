//! Bytes: an asset's preview and its source file (ENGINE-API §2, §8.2), and the query encoder the
//! semantic search uses. One resolver per kind, so no delivery path has a policy of its own.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use lodestash_core::catalog::{CatalogReader, InPackEntry};
use lodestash_protocol::dto::FileAnswer;
use lodestash_protocol::{codes, ApiError, Caller};

use super::{core_err, discovery::source_path, refusal};
use crate::media::{self, MediaError};
use crate::Engine;

/// Heavy reads allowed at once — archive pulls, renders, a relink's file hash (ENGINE-API §8.2) —
/// and how long a caller waits for one.
pub const HEAVY_SLOTS: usize = 2;
pub const HEAVY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// Everything a preview renderer needs for one asset, resolved from the catalog so the renderer
/// needs no database access of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewSubject {
    pub media_type: String,
    /// The asset's own file, **verified to exist**. `None` for an asset still inside a pack.
    pub disk_path: Option<PathBuf>,
    /// `(package path, tar offset, byte size, extension)` for an in-pack asset — the locator a
    /// surgical pull needs (INGESTION §2).
    pub in_pack: Option<(String, i64, i64, String)>,
    /// For a material: the on-disk texture its shader ball wears (DATA-MODEL §10).
    pub albedo: Option<PathBuf>,
    /// For a material whose albedo is *also* still inside a pack: that texture's locator.
    pub albedo_in_pack: Option<(String, i64, i64, String)>,
    /// For a model: the texture each material slot is painted with (DATA-MODEL §10, v1 plan S08).
    pub slot_textures: std::collections::BTreeMap<u32, PathBuf>,
}

/// Resolves one asset to a cached preview PNG, generating it on a miss.
pub type PreviewFn = Box<dyn Fn(&PreviewSubject) -> Option<PathBuf> + Send + Sync>;

/// Pulls one in-pack payload into a readable file (ENGINE-API §8.2).
pub type PayloadFn = Box<dyn Fn(&InPackEntry) -> Result<PathBuf, ApiError> + Send + Sync>;

/// Encodes a natural-language query into every vector space the library has, as
/// `(model_id, vector)` pairs. Empty means semantic search is unavailable.
pub type QueryEmbedFn = Box<dyn Fn(&str) -> Vec<(String, Vec<f32>)> + Send + Sync>;

fn no_such_asset() -> ApiError {
    refusal(
        codes::NOT_FOUND,
        "No such asset.",
        "The catalog may have moved on since the id was issued.",
    )
}

fn not_local() -> ApiError {
    ApiError::new(
        "not_local",
        "the asset's file is not on this machine — its drive may be disconnected",
    )
}

/// What a media failure answers (the byte routes): nothing to show is `not_found` with the
/// reason, bytes out of reach are `not_local`, our own cache failing is `internal`.
fn media_err(e: MediaError) -> ApiError {
    match e {
        MediaError::NotLocal(_) => not_local(),
        MediaError::Io(why) => {
            tracing::warn!(why, "a byte route's cache failed");
            ApiError::new(
                codes::INTERNAL,
                "the media cache could not be written or read",
            )
        }
        MediaError::NotFound(why) | MediaError::Unsupported(why) | MediaError::Empty(why) => {
            refusal(codes::NOT_FOUND, "Nothing to show for this asset.", why)
        }
    }
}

fn file_answer(path: PathBuf, content_type: &str) -> FileAnswer {
    FileAnswer {
        path,
        content_type: content_type.into(),
    }
}

impl Engine {
    /// Render previews with `f` instead of the engine's own renderer — a test's fixture image.
    pub fn set_preview_renderer(&self, f: PreviewFn) {
        *self
            .agents()
            .preview
            .write()
            .unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(f));
    }

    /// Pull in-pack payloads with `f` instead of the engine's own verified pull.
    pub fn set_payload_resolver(&self, f: PayloadFn) {
        *self
            .agents()
            .payload
            .write()
            .unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(f));
    }

    /// Encode semantic-search queries with `f` (`None`: semantic search is unavailable).
    pub fn set_query_embedder(&self, f: Option<QueryEmbedFn>) {
        *self
            .agents()
            .query
            .write()
            .unwrap_or_else(|p| p.into_inner()) = f.map(Arc::new);
    }

    #[cfg(test)]
    pub(crate) fn set_heavy_deadline(&self, d: std::time::Duration) {
        *super::lock(&self.agents().heavy_deadline) = d;
    }

    /// `get_asset_preview`: the cached preview PNG, rendered on a miss. An agent needs the
    /// asset's modality released (ADR-0032); the person does not.
    pub(crate) fn preview_answer(&self, caller: &Caller, id: i64) -> Result<FileAnswer, ApiError> {
        self.agent_bytes_for(caller, id)?;
        let not_found = || {
            refusal(
                codes::NOT_FOUND,
                "No such asset.",
                "The catalog may have moved on since the id was issued.",
            )
        };
        let subject = self.preview_subject(id)?.ok_or_else(not_found)?;
        let custom = self
            .agents()
            .preview
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let path = match custom {
            Some(render) => render(&subject),
            None => self.render_preview(&subject),
        };
        path.filter(|p| p.is_file())
            .map(|path| FileAnswer {
                path,
                content_type: "image/png".into(),
            })
            .ok_or_else(not_found)
    }

    /// Resolve everything a preview needs for one asset. An **in-pack** asset has no file at its
    /// catalogued path and a **material** has no pixels of its own; both are described by the
    /// locators a renderer can pull. `None` for an asset that does not exist.
    pub fn preview_subject(&self, id: i64) -> Result<Option<PreviewSubject>, ApiError> {
        let workspace = self.config().workspace_dir.clone();
        self.with_reader(|cat| {
            let Some(row) = cat
                .asset_summaries(&[id])
                .map_err(core_err)?
                .into_iter()
                .next()
            else {
                return Ok(None);
            };
            // Only a path that is actually there: `disk_path` is synthesised for in-pack rows.
            let disk_path = source_path(&workspace, &row).filter(|p| p.is_file());
            let in_pack = match disk_path {
                None => cat.in_pack_locator(id).ok().flatten(),
                Some(_) => None,
            };
            let texture = if row.media_type == "material" {
                cat.material_albedo_texture(id).ok().flatten()
            } else {
                None
            };
            let albedo = texture
                .and_then(|tex| cat.asset_summaries(&[tex]).ok())
                .and_then(|rows| rows.into_iter().next())
                .and_then(|t| t.disk_path.map(PathBuf::from))
                .filter(|p| p.is_file());
            let albedo_in_pack = match (texture, &albedo) {
                (Some(tex), None) => cat.in_pack_locator(tex).ok().flatten(),
                _ => None,
            };
            let slot_textures = if row.media_type == "model_3d" {
                cat.model_slot_texture_paths(id, Some(&workspace))
                    .unwrap_or_default()
            } else {
                Default::default()
            };
            Ok(Some(PreviewSubject {
                media_type: row.media_type,
                disk_path,
                in_pack,
                albedo,
                albedo_in_pack,
                slot_textures,
            }))
        })
    }

    /// The engine's own preview renderer: the same deterministic cache key the grid's thumbnails
    /// use, so an agent and the person at the machine are shown the same picture.
    fn render_preview(&self, subject: &PreviewSubject) -> Option<PathBuf> {
        use lodestash_ingest::thumb::{generate, generate_material, meta_key, ThumbParams};
        let cache = self.config().cache_dir.as_path();
        let q = self.config_store().read(|c| c.preview_quality);
        let params = ThumbParams {
            width: q.thumb_px(),
            height: q.thumb_px(),
            proxy: q.proxy_budget(),
        };
        // A material wears a texture reached through the graph (DATA-MODEL §10): a shader ball,
        // keyed off whichever locator exists, its albedo pulled from the pack when it is there.
        if subject.media_type == "material" {
            let albedo = match (&subject.albedo, &subject.albedo_in_pack) {
                (Some(p), _) => Some(p.clone()),
                (None, Some((pack, offset, size, ext))) => {
                    crate::thumbs::ensure_in_pack_scratch(Some(cache), pack, *offset, *size, ext)
                        .map(|(p, _)| p)
                }
                _ => None,
            };
            let key = match (&subject.disk_path, &subject.in_pack) {
                (Some(p), _) => meta_key(p, std::fs::metadata(p).map(|m| m.len()).unwrap_or(0), 0),
                (None, Some((pack, offset, size, _))) => {
                    meta_key(std::path::Path::new(pack), *size as u64, *offset)
                }
                _ => return None,
            };
            // The texture is part of the picture, so it is part of the key.
            let key = match &albedo {
                Some(a) => format!("{key}-{}", meta_key(a, 0, 0)),
                None => format!("{key}-flat"),
            };
            return generate_material(cache, &key, params, albedo.as_deref()).ok();
        }
        // On disk: render from the file. Still in a pack: pull just this payload into the shared
        // in-pack scratch first (INGESTION §2 surgical pull).
        let owned;
        let src = match (&subject.disk_path, &subject.in_pack) {
            (Some(p), _) => p.as_path(),
            (None, Some((pack, offset, size, ext))) => {
                let (path, _) =
                    crate::thumbs::ensure_in_pack_scratch(Some(cache), pack, *offset, *size, ext)?;
                owned = path;
                owned.as_path()
            }
            _ => return None,
        };
        let key = meta_key(src, std::fs::metadata(src).map(|m| m.len()).unwrap_or(0), 0);
        if subject.media_type == "model_3d" {
            if let Ok(p) = lodestash_ingest::thumb::generate_model_textured(
                src,
                cache,
                &key,
                params,
                &subject.slot_textures,
            ) {
                return Some(p);
            }
        }
        generate(src, cache, &key, params).ok()
    }

    /// Where an asset's bytes can be read right now (ENGINE-API §8.2) — the one resolver behind
    /// the file route and MCP `asset://{id}/file` reads.
    ///
    /// Byte consent is checked first (for an agent, by the asset's modality — ADR-0032). A file on disk is served where it is; an
    /// in-pack asset is pulled — verified, capped, into a scratch file — without unpacking the
    /// package or changing the catalog. Anything else is `not_local`.
    pub(crate) fn resolve_file(&self, caller: &Caller, id: i64) -> Result<PathBuf, ApiError> {
        self.agent_bytes_for(caller, id)?;
        let row = self.asset_row(id)?.ok_or_else(|| {
            ApiError::new("asset_not_found", format!("no live asset has id {id}"))
        })?;
        if let Some(path) = source_path(&self.config().workspace_dir, &row).filter(|p| p.is_file())
        {
            return Ok(path);
        }
        let entry = self.with_reader(|cat| cat.in_pack_entry(id).map_err(core_err))?;
        let Some(entry) = entry else {
            return Err(not_local());
        };
        let engine = self.clone();
        self.heavy(move || engine.pull_in_pack(&entry))
    }

    /// Where an import reads an asset's bytes (UI-SPEC §16.3 Level 1, `file_copy.rs`): the file
    /// route's resolver — the bytes a plugin fetching `file_url` would be given — without the
    /// agent byte gate (the bytes go into the person's project, not to the caller; an agent's
    /// import was approved) and off the request path, so without the heavy-work slots. On disk
    /// where it is (its file, or its extracted copy in the workspace, as export resolves it), else
    /// its one payload pulled out of the pack — verified against the archive and capped, never an
    /// unpack and never a catalog write. Anything else is `not_local`.
    pub(crate) fn import_source(
        &self,
        row: &lodestash_core::catalog::AssetSummaryRow,
    ) -> Result<PathBuf, ApiError> {
        if let Some(path) = source_path(&self.config().workspace_dir, row).filter(|p| p.is_file()) {
            return Ok(path);
        }
        let entry = self.with_reader(|cat| cat.in_pack_entry(row.id).map_err(core_err))?;
        self.pull_in_pack(&entry.ok_or_else(not_local)?)
    }

    /// One in-pack payload as a readable file: the test's resolver when one is set, else the
    /// engine's verified pull.
    fn pull_in_pack(&self, entry: &InPackEntry) -> Result<PathBuf, ApiError> {
        let custom = self
            .agents()
            .payload
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        match custom {
            Some(pull) => pull(entry),
            None => pull_payload(&self.config().cache_dir, entry),
        }
    }

    /// Run archive work under the §8.2 bounds: at most [`HEAVY_SLOTS`] at once — a request
    /// beyond that is `busy` at once rather than queued behind work of unknown length — and an
    /// answer within the deadline, or `deadline_exceeded`.
    ///
    /// A job that overruns keeps its slot until it finishes, so the bound is honest about what is
    /// really running, and whatever it publishes (a scratch file) is there for the retry.
    pub(crate) fn heavy<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let slots = self.agents().heavy_in_flight.clone();
        // `fetch_update` is renamed `try_update` after the pinned 1.96.0; allowed until the pin moves
        // past the rename (the nightly CI leg flags it).
        #[allow(deprecated)]
        let claimed = slots
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                (n < HEAVY_SLOTS).then_some(n + 1)
            })
            .is_ok();
        if !claimed {
            return Err(ApiError::new(
                codes::BUSY,
                format!(
                    "{HEAVY_SLOTS} archive reads, renders or file hashes are already running — retry shortly"
                ),
            ));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = work();
            slots.fetch_sub(1, Ordering::SeqCst);
            let _ = tx.send(result);
        });
        let deadline = *super::lock(&self.agents().heavy_deadline);
        rx.recv_timeout(deadline).unwrap_or_else(|_| {
            Err(ApiError::new(
                "deadline_exceeded",
                "the work did not finish in time; it continues, and a retry may find it done",
            ))
        })
    }

    /// One asset's library row (`read_sql`) and what `look` reads beside it, on the Library's
    /// reader — `None` when `id` is not a library row. Only the lookup holds the reader; the
    /// file work that follows does not. `look` is handed the workspace extracted payloads live in.
    pub(crate) fn library_row<T>(
        &self,
        id: i64,
        look: impl FnOnce(&CatalogReader, &crate::read_sql::Row, &Path) -> Result<T, ApiError>,
    ) -> Result<Option<(crate::read_sql::Row, T)>, ApiError> {
        let workspace = self.config().workspace_dir.clone();
        self.with_library_reader(|cat| {
            cat.consistent(|cat| {
                let Some(row) =
                    crate::read_sql::row(cat, id, Some(&workspace)).map_err(core_err)?
                else {
                    return Ok(None);
                };
                let beside = look(cat, &row, &workspace)?;
                Ok(Some((row, beside)))
            })
            .map_err(core_err)?
        })
    }

    /// [`Self::library_row`] as a byte route serves it to `caller`. A Removed asset (the Trash) is
    /// no longer listed (ADR-0027), so to an agent it is not there at all — `None`, answered
    /// `not_found` like an id that never existed. The person's own Trash still draws it.
    fn byte_row<T>(
        &self,
        caller: &Caller,
        id: i64,
        look: impl FnOnce(&CatalogReader, &crate::read_sql::Row, &Path) -> Result<T, ApiError>,
    ) -> Result<Option<(crate::read_sql::Row, T)>, ApiError> {
        let person = super::is_person(caller);
        Ok(self
            .library_row(id, |cat, row, ws| {
                if row.facts.trashed && !person {
                    return Ok(None);
                }
                look(cat, row, ws).map(Some)
            })?
            .and_then(|(row, found)| found.map(|f| (row, f))))
    }

    /// `asset_thumb`: the grid's picture of one asset, generated into the cache on first request.
    /// A model's is its stored traced-contour preview (SVG) — a raster model thumbnail costs a
    /// full mesh parse, and a grid page would ask for a hundred; a sound's is its waveform PNG.
    pub(crate) fn thumb_answer(&self, caller: &Caller, id: i64) -> Result<FileAnswer, ApiError> {
        // A sound's thumb is its waveform: pixels drawn from audio answer for audio.
        self.agent_bytes_for(caller, id)?;
        let quality = self.config_store().read(|c| c.preview_quality);
        let found = self.byte_row(caller, id, |cat, row, ws| {
            let job = crate::read_sql::thumb_job(cat, row, Some(ws)).map_err(core_err)?;
            Ok((
                job,
                cat.vector_preview(id).ok().flatten().map(|(svg, _)| svg),
            ))
        })?;
        let Some((_, (job, svg))) = found else {
            return Err(no_such_asset());
        };
        let cache = self.config().cache_dir.clone();
        if job.media_type == "model_3d" {
            let svg = svg.ok_or_else(|| {
                refusal(
                    codes::NOT_FOUND,
                    "This model has no preview yet.",
                    "Previews are traced in the background; ask again later.",
                )
            })?;
            return media::preview_svg_file(id, &svg, &cache)
                .map(|path| file_answer(path, "image/svg+xml"))
                .map_err(media_err);
        }
        media::thumb_file(&job, &cache, quality)
            .map(|path| file_answer(path, "image/png"))
            .map_err(media_err)
    }

    /// `asset_mesh`: a model's geometry as `LSM1`, cached on the model's stamp; a material's is
    /// the shader ball. An in-pack model is parsed from its one pulled payload, never an unpack.
    pub(crate) fn mesh_answer(&self, caller: &Caller, id: i64) -> Result<FileAnswer, ApiError> {
        self.agent_bytes_for(caller, id)?;
        let found = self.byte_row(caller, id, |cat, row, ws| {
            crate::read_sql::thumb_job(cat, row, Some(ws)).map_err(core_err)
        })?;
        let Some((row, job)) = found else {
            return Err(no_such_asset());
        };
        let (path, job) = (row.path.clone(), Some(job));
        let cache = self.config().cache_dir.clone();
        const LSM: &str = "application/octet-stream";
        if row.media_type() == Some(lodestash_core::types::MediaType::Material) {
            return media::material_sphere_file(&cache)
                .map(|p| file_answer(p, LSM))
                .map_err(media_err);
        }
        let local = match path.filter(|p| p.is_file()) {
            Some(p) => Some(p),
            None => job
                .as_ref()
                .filter(|j| j.in_pack.is_some())
                .and_then(|j| media::in_pack_scratch(j, &cache)),
        };
        let Some(local) = local else {
            return Err(not_local());
        };
        media::mesh_file(&local, &cache)
            .map(|p| file_answer(p, LSM))
            .map_err(media_err)
    }

    /// `asset_slot_texture`: the PNG one material slot of a model is painted with.
    pub(crate) fn slot_texture_answer(
        &self,
        caller: &Caller,
        id: i64,
        slot: u32,
    ) -> Result<FileAnswer, ApiError> {
        self.agent_bytes_for(caller, id)?;
        let found = self.byte_row(caller, id, |cat, _, ws| {
            Ok(cat
                .model_slot_texture_paths(id, Some(ws))
                .unwrap_or_default())
        })?;
        let Some((row, slots)) = found else {
            return Err(no_such_asset());
        };
        let cache = self.config().cache_dir.clone();
        let Some(path) = row.path.filter(|p| p.is_file()) else {
            return Err(not_local());
        };
        media::slot_texture_file(&path, slot, &slots, &cache)
            .map(|p| file_answer(p, "image/png"))
            .map_err(media_err)
    }

    #[cfg(test)]
    pub(crate) fn heavy_in_flight(&self) -> usize {
        self.agents().heavy_in_flight.load(Ordering::SeqCst)
    }
}

/// The engine's own payload pull: verified against the archive, never an unpack, never a catalog
/// write (v1 plan S12b).
fn pull_payload(cache: &std::path::Path, entry: &InPackEntry) -> Result<PathBuf, ApiError> {
    use lodestash_ingest::unitypackage::PayloadError;
    crate::thumbs::materialize_in_pack_entry(cache, entry).map_err(|e| {
        let why = e.to_string();
        let code = match e {
            PayloadError::ArchiveMissing(_) => "archive_missing",
            PayloadError::SourceChanged(_) => "source_changed",
            PayloadError::TooLarge { .. } => "asset_too_large",
            PayloadError::Io(_) => "not_local",
        };
        ApiError::new(code, why)
    })
}

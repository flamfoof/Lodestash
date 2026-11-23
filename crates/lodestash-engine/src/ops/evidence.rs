//! What an agent can actually see of one asset (ENGINE-API §8.2, ADR-0031): `get_asset_evidence`,
//! and the view parameters of `get_asset_preview` that serve its images.
//!
//! **The advertised pixels are the delivered ones.** Every image the manifest lists is a file in
//! the preview cache, named by what it shows (the source file's stamp, the view, the set, the
//! size); its `url` is `get_asset_preview` with those parameters, which answers that same file —
//! rendering it on a miss exactly as the evidence call did. Over MCP the server fetches those
//! URLs and sends the images as image blocks (MCP-AND-ENGINES §2 "Images that come with an
//! answer"); over REST the client fetches them itself.
//!
//! **Bounded and honest.** A model is drawn from its own bytes only (`load_untrusted`: no
//! sidecar, texture or external buffer is opened), so its views are geometry and the manifest says
//! so; material slots are listed as references, never as inputs that were drawn. At most four
//! images and 4 MiB per call; the read and the render take a heavy-work slot (two at once, a
//! 30-second answer). An agent needs the asset's modality released (the person's byte consent,
//! ADR-0032): without it the manifest is `denied`, before anything is read or rendered, and its
//! limitation names the missing consent.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use lodestash_protocol::dto::{
    AssetEvidence, EvidenceArgs, EvidenceDependency, EvidenceImage, EvidenceKind,
    EvidenceLimitation, EvidenceText, FileAnswer, PreviewArgs,
};
use lodestash_protocol::{ApiError, Caller};

use super::{core_err, invalid};
use crate::Engine;

/// Images one evidence call delivers, at most, and their bytes in all (ENGINE-API §8.2).
pub const MAX_EVIDENCE_IMAGES: usize = 4;
pub const MAX_EVIDENCE_IMAGE_BYTES: usize = 4 << 20;
/// Text one evidence call returns, at most.
pub const MAX_EVIDENCE_TEXT: usize = 64 << 10;
/// The default and largest side of an evidence image.
const DIMENSION_DEFAULT: u32 = 512;
const DIMENSION_MAX: u32 = 1024;
/// File formats whose own text is evidence.
const TEXT_FORMATS: &[&str] = &[
    "txt", "json", "yaml", "yml", "mat", "prefab", "shader", "obj", "gltf", "mtl", "asset",
];

fn limitation(code: &str, message: impl Into<String>) -> EvidenceLimitation {
    EvidenceLimitation {
        code: code.into(),
        message: message.into(),
    }
}

fn unsupported(message: impl Into<String>) -> ApiError {
    ApiError::new("unsupported_evidence", message)
}

/// The kind a request names, checked; `None` is `default`.
fn kind_of(kind: Option<&str>, default: EvidenceKind) -> Result<EvidenceKind, ApiError> {
    match kind {
        None => Ok(default),
        Some(k) => EvidenceKind::parse(k).ok_or_else(|| {
            invalid(format!(
                "kind {k:?} is not auto, thumbnail, model_views or text"
            ))
        }),
    }
}

/// The request's size and view count, checked.
fn bounds(max_dimension: Option<u32>, views: Option<u32>) -> Result<(u32, u32), ApiError> {
    let side = max_dimension.unwrap_or(DIMENSION_DEFAULT);
    if !(1..=DIMENSION_MAX).contains(&side) {
        return Err(invalid(format!(
            "max_dimension {side} is not 1 to {DIMENSION_MAX}"
        )));
    }
    let views = views.unwrap_or(1);
    if !(1..=MAX_EVIDENCE_IMAGES as u32).contains(&views) {
        return Err(invalid(format!(
            "views {views} is not 1 to {MAX_EVIDENCE_IMAGES}"
        )));
    }
    Ok((side, views))
}

/// A cache key for what a source file is right now: its path, length and modification time.
fn stamp(path: &Path) -> Result<String, ApiError> {
    let meta = std::fs::metadata(path).map_err(|_| {
        ApiError::new(
            "not_local",
            "the asset's file is not on this machine — its drive may be disconnected",
        )
    })?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let text = format!("{}|{}|{mtime}", path.display(), meta.len());
    Ok(blake3::hash(text.as_bytes()).to_hex()[..24].to_string())
}

fn png_bytes(img: &image::DynamicImage) -> Result<Vec<u8>, ApiError> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| ApiError::new("job_failed", format!("the image was not encoded: {e}")))?;
    Ok(out.into_inner())
}

fn publish(dest: &Path, bytes: &[u8]) -> Result<(), ApiError> {
    crate::thumbs::publish(dest, bytes).map_err(|e| {
        tracing::warn!(%e, "the evidence cache could not be written");
        ApiError::new("internal", "the media cache could not be written")
    })
}

/// `(width, height)` of a PNG on disk, read from its header.
fn dimensions(path: &Path) -> Result<(u32, u32), ApiError> {
    image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| ApiError::new("internal", format!("the preview is unreadable: {e}")))?
        .into_dimensions()
        .map_err(|e| ApiError::new("internal", format!("the preview is unreadable: {e}")))
}

/// `src` fitted within `side` × `side` as a PNG in the cache — `src` itself when it already fits
/// and is a PNG. The decode is capped (64 MiB): a preview is ours, but the bound is cheap.
fn fitted(src: &Path, side: u32, cache: &Path) -> Result<PathBuf, ApiError> {
    let (w, h) = dimensions(src)?;
    let is_png = std::fs::File::open(src)
        .and_then(|mut f| {
            let mut sig = [0u8; 8];
            f.read_exact(&mut sig).map(|_| sig)
        })
        .is_ok_and(|sig| sig == *b"\x89PNG\r\n\x1a\n");
    if w <= side && h <= side && is_png {
        return Ok(src.to_path_buf());
    }
    let dest = cache
        .join("evidence")
        .join(format!("thumb-{}-{side}.png", stamp(src)?));
    if dest.is_file() {
        return Ok(dest);
    }
    let mut reader = image::ImageReader::open(src)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| ApiError::new("internal", format!("the preview is unreadable: {e}")))?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 << 20);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|e| ApiError::new("internal", format!("the preview is unreadable: {e}")))?;
    let img = if img.width() > side || img.height() > side {
        img.thumbnail(side, side)
    } else {
        img
    };
    publish(&dest, &png_bytes(&img)?)?;
    Ok(dest)
}

impl Engine {
    /// The model views of `source` — `views` of them at `side` px — as files in the cache,
    /// rendering the set on a miss. Every view of one set is one render: the evidence call and
    /// each `preview?view=` read the same files.
    fn model_view_files(
        &self,
        source: &Path,
        side: u32,
        views: u32,
    ) -> Result<Vec<PathBuf>, ApiError> {
        let cache = self.config().cache_dir.join("evidence");
        let key = stamp(source)?;
        let names: Vec<PathBuf> = (0..views)
            .map(|v| cache.join(format!("views-{key}-{side}-{v}of{views}.png")))
            .collect();
        if names.iter().all(|p| p.is_file()) {
            return Ok(names);
        }
        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !lodestash_ingest::mesh::untrusted_model_ext(&ext) {
            return Err(unsupported(format!(
                "a .{ext} model is not drawn as evidence: only FBX, OBJ and GLB are read from \
                 their own bytes alone"
            )));
        }
        let len = std::fs::metadata(source).map(|m| m.len()).unwrap_or(0);
        if len > lodestash_ingest::mesh::UNTRUSTED_MODEL_MAX_BYTES {
            return Err(ApiError::new(
                "asset_too_large",
                format!(
                    "the model is {len} bytes; evidence views are drawn from models up to {} \
                     bytes",
                    lodestash_ingest::mesh::UNTRUSTED_MODEL_MAX_BYTES
                ),
            ));
        }
        let proxy = self
            .config_store()
            .read(|c| c.preview_quality)
            .proxy_budget();
        let source = source.to_path_buf();
        let files = names.clone();
        self.heavy(move || {
            let bytes = std::fs::read(&source)
                .map_err(|_| ApiError::new("not_local", "the asset's file could not be read"))?;
            let images = lodestash_ingest::thumb::render_model_views_from_untrusted_bytes(
                &bytes,
                &ext,
                side,
                views as usize,
                proxy,
            )
            .map_err(|why| {
                if lodestash_ingest::mesh::is_too_many_tris(&why) {
                    ApiError::new("asset_too_large", why)
                } else {
                    unsupported(format!("the model could not be drawn: {why}"))
                }
            })?;
            for (img, dest) in images.into_iter().zip(&files) {
                publish(dest, &png_bytes(&image::DynamicImage::ImageRgba8(img))?)?;
            }
            Ok(())
        })?;
        Ok(names)
    }

    /// `get_asset_preview` with its view parameters: no parameter is the grid's preview as it
    /// always was; `max_dimension` fits it; `kind: model_views` with `view` of `views` is one of
    /// `get_asset_evidence`'s model views.
    pub(crate) fn preview_with(
        &self,
        caller: &Caller,
        args: PreviewArgs,
    ) -> Result<FileAnswer, ApiError> {
        let png = |path: PathBuf| FileAnswer {
            path,
            content_type: "image/png".into(),
        };
        match kind_of(args.kind.as_deref(), EvidenceKind::Thumbnail)? {
            EvidenceKind::Thumbnail | EvidenceKind::Auto => {
                if args.view.is_some() || args.views.is_some() {
                    return Err(invalid(
                        "view and views name a model view: kind=model_views",
                    ));
                }
                let preview = self.preview_answer(caller, args.id)?;
                match args.max_dimension {
                    None => Ok(preview),
                    Some(side) => {
                        let (side, _) = bounds(Some(side), None)?;
                        let cache = self.config().cache_dir.clone();
                        let path = preview.path;
                        self.heavy(move || fitted(&path, side, &cache)).map(png)
                    }
                }
            }
            EvidenceKind::ModelViews => {
                let (side, views) = bounds(args.max_dimension, args.views)?;
                let view = args.view.unwrap_or(0);
                if view >= views {
                    return Err(invalid(format!("view {view} is not one of {views}")));
                }
                let row = self.asset_row(args.id)?.ok_or_else(|| {
                    ApiError::new(
                        "asset_not_found",
                        format!("no live asset has id {}", args.id),
                    )
                })?;
                if row.media_type != "model_3d" {
                    return Err(unsupported(
                        "model views are drawn of a model_3d asset only",
                    ));
                }
                let source = self.resolve_file(caller, args.id)?;
                let files = self.model_view_files(&source, side, views)?;
                Ok(png(files[view as usize].clone()))
            }
            EvidenceKind::Text => Err(invalid(
                "a preview is a picture: read text with get_asset_evidence kind=text",
            )),
        }
    }

    /// `get_asset_evidence` (ENGINE-API §8.2).
    pub(crate) fn evidence(
        &self,
        caller: &Caller,
        args: EvidenceArgs,
    ) -> Result<AssetEvidence, ApiError> {
        let id = args.id;
        let kind = kind_of(args.kind.as_deref(), EvidenceKind::Auto)?;
        let (side, views) = bounds(args.max_dimension, args.views)?;
        let row = self.asset_row(id)?.ok_or_else(|| {
            ApiError::new("asset_not_found", format!("no live asset has id {id}"))
        })?;
        let model = row.media_type == "model_3d";
        if !model && (kind == EvidenceKind::ModelViews || views > 1) {
            return Err(unsupported(format!(
                "model views are drawn of a model_3d asset; this one is {}",
                row.media_type
            )));
        }
        let (analysis_revision, dependencies, alternatives) = self.with_reader(|cat| {
            let revision = cat.analysis_revision(id).map_err(core_err)?;
            let (deps, alternatives) = if model {
                let inputs = cat.model_material_inputs(id).map_err(core_err)?;
                let deps = inputs
                    .slots
                    .iter()
                    .take(32)
                    .map(|s| EvidenceDependency {
                        slot: s.slot,
                        material_id: s.material_id,
                        albedo_texture_id: s.albedo_texture_id,
                        used_for_render: false,
                    })
                    .collect::<Vec<_>>();
                (deps, inputs.slots.len().saturating_sub(32))
            } else {
                (Vec::new(), 0)
            };
            Ok((revision, deps, alternatives))
        })?;
        let mut manifest = AssetEvidence {
            asset_id: id,
            analysis_revision,
            media_type: row.media_type.clone(),
            status: "denied".into(),
            representations: Vec::new(),
            file_url: format!("/v1/assets/{id}/file"),
            file_resource_uri: format!("asset://{id}/file"),
            dependencies,
            dependencies_used: Vec::new(),
            limitations: Vec::new(),
            text: None,
        };
        if alternatives > 0 {
            manifest.limitations.push(limitation(
                "dependency_limit",
                format!("only the first 32 material slots are listed ({alternatives} more)"),
            ));
        }
        if let Err(refused) = self.agent_bytes(caller, &row.media_type) {
            manifest.limitations.push(limitation(
                "bytes_not_released",
                format!("{} — nothing was read or rendered", refused.message),
            ));
            return Ok(manifest);
        }

        let mut images: Vec<(EvidenceImage, PathBuf)> = Vec::new();
        if kind == EvidenceKind::Text {
            let path = self.resolve_file(caller, id)?;
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if TEXT_FORMATS.contains(&ext.as_str()) {
                manifest.text = Some(read_text(&path)?);
            } else {
                manifest.limitations.push(limitation(
                    "unsupported_evidence",
                    format!("a .{ext} file has no text representation"),
                ));
            }
        } else {
            let mut drew_views = false;
            if model && kind != EvidenceKind::Thumbnail {
                let source = self.resolve_file(caller, id)?;
                match self.model_view_files(&source, side, views) {
                    Ok(files) => {
                        drew_views = true;
                        for (v, path) in files.into_iter().enumerate() {
                            let (width, height) = dimensions(&path)?;
                            images.push((
                                EvidenceImage {
                                    kind: "model_views".into(),
                                    mime_type: "image/png".into(),
                                    url: format!(
                                        "/v1/assets/{id}/preview?kind=model_views&view={v}&\
                                         views={views}&max_dimension={side}"
                                    ),
                                    width,
                                    height,
                                    view: Some(v as u32),
                                },
                                path,
                            ));
                        }
                        manifest.limitations.push(limitation(
                            "geometry_only",
                            "the views are the model's geometry drawn from its own bytes, shaded \
                             in flat material colours: textures, shaders and animation are not \
                             drawn, and the material slots under dependencies were not used",
                        ));
                    }
                    Err(e)
                        if matches!(
                            e.code.as_str(),
                            "unsupported_evidence" | "asset_too_large"
                        ) =>
                    {
                        manifest
                            .limitations
                            .push(limitation("model_views_unavailable", e.message));
                    }
                    Err(e) => return Err(e),
                }
            }
            if !drew_views {
                match self.preview_with(
                    caller,
                    PreviewArgs {
                        id,
                        kind: Some("thumbnail".into()),
                        view: None,
                        views: None,
                        max_dimension: Some(side),
                    },
                ) {
                    Ok(file) => {
                        let (width, height) = dimensions(&file.path)?;
                        images.push((
                            EvidenceImage {
                                kind: "thumbnail".into(),
                                mime_type: "image/png".into(),
                                url: format!(
                                    "/v1/assets/{id}/preview?kind=thumbnail&max_dimension={side}"
                                ),
                                width,
                                height,
                                view: None,
                            },
                            file.path,
                        ));
                        if model {
                            manifest.limitations.push(limitation(
                                "preview_only",
                                "one 3/4 preview of the model, as the grid shows it",
                            ));
                        }
                        if row.media_type == "audio" {
                            manifest.limitations.push(limitation(
                                "waveform_only",
                                "a sound's picture is its waveform, which is not evidence for \
                                 what the sound is",
                            ));
                        }
                    }
                    Err(e) if e.code == lodestash_protocol::codes::NOT_FOUND => {
                        manifest
                            .limitations
                            .push(limitation("evidence_unavailable", e.message));
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        let total: u64 = images
            .iter()
            .map(|(_, p)| std::fs::metadata(p).map_or(0, |m| m.len()))
            .sum();
        if images.len() > MAX_EVIDENCE_IMAGES || total > MAX_EVIDENCE_IMAGE_BYTES as u64 {
            return Err(ApiError::new(
                "resource_too_large",
                format!(
                    "{} images, {total} bytes: one evidence call delivers at most \
                     {MAX_EVIDENCE_IMAGES} images and {MAX_EVIDENCE_IMAGE_BYTES} bytes — ask for \
                     fewer views or a smaller max_dimension",
                    images.len()
                ),
            ));
        }
        let available = !images.is_empty() || manifest.text.is_some();
        manifest.status = if !available {
            "unavailable"
        } else if model && kind == EvidenceKind::ModelViews && (images.len() as u32) < views {
            "partial"
        } else {
            "ready"
        }
        .into();
        if !available && manifest.limitations.is_empty() {
            manifest.limitations.push(limitation(
                "evidence_unavailable",
                "nothing viewable could be made of this asset",
            ));
        }
        // Asked again before anything is delivered: the read and the render take time, and a
        // revocation meanwhile withholds the text and the image links (ADR-0032).
        if let Err(refused) = self.agent_bytes(caller, &row.media_type) {
            manifest.status = "denied".into();
            manifest.text = None;
            manifest.representations.clear();
            manifest.limitations.push(limitation(
                "bytes_not_released",
                format!(
                    "{} — the consent changed while the evidence was made",
                    refused.message
                ),
            ));
            return Ok(manifest);
        }
        manifest.representations = images.into_iter().map(|(img, _)| img).collect();
        Ok(manifest)
    }
}

/// A text file's first [`MAX_EVIDENCE_TEXT`] bytes as UTF-8 (cut at a character boundary), and
/// whether that is all of it. Bytes that are not UTF-8 are `unsupported_evidence`.
fn read_text(path: &Path) -> Result<EvidenceText, ApiError> {
    let not_local = || ApiError::new("not_local", "the asset's file could not be read");
    let size = std::fs::metadata(path).map_err(|_| not_local())?.len();
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| not_local())?
        .take(MAX_EVIDENCE_TEXT as u64 + 4)
        .read_to_end(&mut bytes)
        .map_err(|_| not_local())?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(t) => t,
        // A cut through a character at the end is ours; anything else is not text.
        Err(e) if e.error_len().is_none() => {
            std::str::from_utf8(&bytes[..e.valid_up_to()]).expect("valid up to here")
        }
        Err(_) => return Err(unsupported("the file is not UTF-8 text")),
    };
    let mut end = text.len().min(MAX_EVIDENCE_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Ok(EvidenceText {
        content: text[..end].to_string(),
        truncated: size > end as u64,
        original_size_bytes: size,
    })
}

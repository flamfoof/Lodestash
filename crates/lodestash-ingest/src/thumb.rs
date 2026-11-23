//! Thumbnail generation and on-disk cache.
//! Cache key: `{content_hash}_{width}x{height}.png`
//! Spec: INGESTION.md §1 (thumbnailing), DATA-MODEL.md §6 (non-destructive).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageFormat};

/// Parameters for thumbnail generation.
#[derive(Debug, Clone, Copy)]
pub struct ThumbParams {
    pub width: u32,
    pub height: u32,
    /// Triangle budget for the low-poly proxy a **3D model** thumbnail renders from. Ignored by
    /// every other media type — and by the cache key, which only needs `WxH`, because a coarser
    /// proxy is identified inside the mesh cache instead (`decimate::Budget::tag`).
    pub proxy: crate::decimate::Budget,
}

impl Default for ThumbParams {
    fn default() -> Self {
        Self {
            width: 256,
            height: 256,
            proxy: crate::decimate::PREVIEW_BUDGET,
        }
    }
}

/// Derive the cache path for a thumbnail.
/// `cache_dir` is the app's thumbnail cache directory (e.g. `~/.lodestash/thumbs/`).
/// The proxy budget is part of the key, not just the pixel size: two callers can ask for the same
/// `WxH` at *different* mesh fidelities — the tagging preview renders 384px from the Low proxy while
/// `PreviewQuality::High`'s grid thumbnail renders 384px from the High one — and with `WxH` alone
/// whichever ran first silently served the other the wrong-fidelity render.
pub fn cache_path(cache_dir: &Path, content_hash: &str, params: ThumbParams) -> PathBuf {
    cache_dir.join(format!(
        "{}_{}x{}_{}.png",
        content_hash,
        params.width,
        params.height,
        params.proxy.tag()
    ))
}

/// Cache key for a file identified only by path metadata — same shape as a content hash.
/// ponytail: (path,size,mtime) key until the catalog wires content_hash into the UI;
/// an edited-in-place file with identical size+mtime serves a stale thumb, same as the crawler diff.
pub fn meta_key(path: &Path, size_bytes: u64, mtime: i64) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(path.to_string_lossy().as_bytes());
    hasher.update(&size_bytes.to_le_bytes());
    hasher.update(&mtime.to_le_bytes());
    hasher.finalize().to_hex()[..32].to_string()
}

/// Encode a PNG to a temp sibling and rename it into place.
///
/// The only validity check any reader makes is [`Path::exists`], so a half-written PNG is not a
/// transient glitch — it is served forever, and the next `generate` returns early rather than
/// repairing it. Two requests for the same asset are trivially concurrent (the grid card and the
/// inspector both `<img>` the same id), and both miss the `exists` check together.
///
/// The temp name carries the process id and a counter, because sharing one `.part` between
/// threads recreates the tear it exists to prevent.
fn save_atomic(img: &DynamicImage, dest: &Path) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let Some(name) = dest.file_name() else {
        return Err(std::io::Error::other(
            "thumbnail destination has no file name",
        ));
    };
    let tmp = dest.with_file_name(format!(
        "{}.{}-{}.part",
        name.to_string_lossy(),
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    img.save_with_format(&tmp, ImageFormat::Png)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    // Rename over an existing file is atomic on both platforms we ship; a racing writer producing
    // the same pixels means whichever lands last wins, which is the same picture.
    std::fs::rename(&tmp, dest).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// Generate a thumbnail from an image file and write it to the cache.
/// Returns the path of the written thumbnail.
/// Skips writing if the cache file already exists (content_hash guarantees freshness).
pub fn generate(
    source: &Path,
    cache_dir: &Path,
    content_hash: &str,
    params: ThumbParams,
) -> std::io::Result<PathBuf> {
    let dest = cache_path(cache_dir, content_hash, params);
    if dest.exists() {
        return Ok(dest);
    }

    std::fs::create_dir_all(cache_dir)?;

    // 3D models have no pixels to decode — render one hero view instead. Same cache key and
    // same output contract, so callers don't care which branch produced the PNG.
    let img = if is_model(source) {
        render_model_thumb(
            source,
            params.width.max(params.height),
            cache_dir,
            params.proxy,
        )?
    } else {
        crate::raster::decode(source)?
    };

    let thumb = resize_fit(&img, params.width, params.height);

    save_atomic(&thumb, &dest)?;

    Ok(dest)
}

/// A thumbnail of an image held in memory whose bytes nobody vouches for — an archive entry
/// previewed before extraction: decoded within [`ENTRY_PREVIEW_MAX_SIDE`] pixels a side and
/// [`ENTRY_PREVIEW_MAX_ALLOC`] bytes ([`crate::raster::decode_bytes_bounded`]), fit into `side`,
/// written to `dest` atomically. An existing `dest` is answered as it is.
pub fn generate_from_untrusted_bytes(
    bytes: &[u8],
    ext: Option<&str>,
    dest: &Path,
    side: u32,
) -> std::io::Result<PathBuf> {
    if dest.exists() {
        return Ok(dest.to_path_buf());
    }
    let img = crate::raster::decode_bytes_bounded(
        bytes,
        ext,
        ENTRY_PREVIEW_MAX_SIDE,
        ENTRY_PREVIEW_MAX_ALLOC,
    )?;
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    save_atomic(&resize_fit(&img, side, side), dest)?;
    Ok(dest.to_path_buf())
}

/// A thumbnail of a **model** held in memory whose bytes nobody vouches for — an archive entry
/// previewed before extraction — drawn the way an extracted model's thumbnail is
/// ([`render_model_thumb`]): collision hulls dropped, decimated to `proxy`, one 3/4 hero view on a
/// transparent background, fit into `side`, written to `dest` atomically. The parse is
/// [`crate::mesh::load_untrusted`]'s, with its bounds. An existing `dest` is answered as it is.
///
/// Errors are the loader's words (`mesh::is_no_meshes`, `mesh::is_too_many_tris` tell the
/// kinds apart) or the write's.
pub fn generate_model_from_untrusted_bytes(
    bytes: &[u8],
    ext: &str,
    dest: &Path,
    side: u32,
    proxy: crate::decimate::Budget,
) -> Result<PathBuf, String> {
    if dest.exists() {
        return Ok(dest.to_path_buf());
    }
    let mut meshes = crate::mesh::load_untrusted(bytes, ext)?;
    if meshes
        .iter()
        .any(|m| !crate::mesh::is_collision_hull(&m.name))
    {
        meshes.retain(|m| !crate::mesh::is_collision_hull(&m.name));
    }
    let proxy = crate::decimate::decimate_meshes(&meshes, proxy);
    let img = crate::render3d::render_views_on(
        &proxy,
        side.max(1),
        &crate::render3d::DEFAULT_VIEWS[..1],
        [0, 0, 0, 0],
    )
    .into_iter()
    .next()
    .ok_or_else(|| crate::mesh::NO_MESHES.to_string())?;
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let thumb = resize_fit(&DynamicImage::ImageRgba8(img), side, side);
    save_atomic(&thumb, dest).map_err(|e| e.to_string())?;
    Ok(dest.to_path_buf())
}

/// `count` (1 to 4) orbit views of a model **read from its bytes alone**, each `side` × `side` on
/// the encoder's light studio backdrop — an agent's evidence (ENGINE-API §8.2, ADR-0031). The
/// parse is [`crate::mesh::load_untrusted`]'s, with its bounds: no other file is opened (no
/// `.mtl`, `.fbm`, texture or external buffer), so the views are **geometry only** and the caller
/// says so. Collision hulls are dropped and the meshes decimated to `proxy`; the views are evenly
/// spread over [`crate::render3d::DEFAULT_VIEWS`].
pub fn render_model_views_from_untrusted_bytes(
    bytes: &[u8],
    ext: &str,
    side: u32,
    count: usize,
    proxy: crate::decimate::Budget,
) -> Result<Vec<image::RgbaImage>, String> {
    let all = crate::render3d::DEFAULT_VIEWS;
    let count = count.clamp(1, all.len());
    let mut meshes = crate::mesh::load_untrusted(bytes, ext)?;
    if meshes
        .iter()
        .any(|m| !crate::mesh::is_collision_hull(&m.name))
    {
        meshes.retain(|m| !crate::mesh::is_collision_hull(&m.name));
    }
    let proxy = crate::decimate::decimate_meshes(&meshes, proxy);
    let views: Vec<crate::render3d::View> =
        (0..count).map(|i| all[i * all.len() / count]).collect();
    let images = crate::render3d::render_views(&proxy, side.max(1), &views);
    if images.is_empty() {
        return Err(crate::mesh::NO_MESHES.to_string());
    }
    Ok(images)
}

/// The widest or tallest image [`generate_from_untrusted_bytes`] decodes.
pub const ENTRY_PREVIEW_MAX_SIDE: u32 = 8192;
/// The most memory its decode may allocate (an 8192² RGBA image is 256 MiB).
pub const ENTRY_PREVIEW_MAX_ALLOC: u64 = 256 * 1024 * 1024;

/// Enforce the preview-cache size cap by deleting the least-recently-touched thumbnails.
///
/// Planning is [`crate::workspace::plan_eviction`] — the same size-cap-then-age policy the
/// extraction workspace already uses, and already tested there; this only supplies the entries and
/// executes the result. Evicting is always safe: a missing thumbnail regenerates on next browse.
///
/// Returns `(bytes freed, files deleted)`. Only `.png` files are considered, so a stray file in the
/// cache dir is never deleted.
pub fn evict_cache(
    cache_dir: &Path,
    cap_bytes: u64,
    retention_days: u32,
    now: i64,
) -> (u64, usize) {
    let Ok(dir) = std::fs::read_dir(cache_dir) else {
        return (0, 0);
    };
    let mut sizes: std::collections::HashMap<String, u64> = std::collections::HashMap::new();
    let mut entries = Vec::new();
    for e in dir.flatten() {
        let path = e.path();
        if path.extension().and_then(|x| x.to_str()) != Some("png") {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        let touched = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        sizes.insert(name.clone(), meta.len());
        entries.push(crate::workspace::WorkspaceEntry {
            content_hash: name,
            size_bytes: meta.len(),
            last_touched: touched,
        });
    }
    let doomed = crate::workspace::plan_eviction(&entries, cap_bytes, retention_days, now);
    let mut freed = 0;
    let mut count = 0;
    for name in doomed {
        if std::fs::remove_file(cache_dir.join(&name)).is_ok() {
            freed += sizes.get(&name).copied().unwrap_or(0);
            count += 1;
        }
    }
    (freed, count)
}

/// Where a pack's own icon lives once harvested (`.icon.png` out of the `.unitypackage`).
/// Keyed by the package path, so two packs never collide and a re-harvest overwrites in place.
pub fn package_icon_path(cache_dir: &Path, package_path: &str) -> PathBuf {
    let key = blake3::hash(package_path.as_bytes()).to_hex();
    cache_dir.join(format!("pkgicon-{}.png", &key[..32]))
}

/// Store a harvested pack icon. Written verbatim — it is already a small PNG, and re-encoding it
/// would only lose fidelity for no gain.
pub fn write_package_icon(
    cache_dir: &Path,
    package_path: &str,
    png: &[u8],
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(cache_dir)?;
    let dest = package_icon_path(cache_dir, package_path);
    std::fs::write(&dest, png)?;
    Ok(dest)
}

/// Render (or serve from cache) a **material sphere** thumbnail: the material's albedo painted on
/// a ball (UI-SPEC §13.1). `albedo` is resolved by the caller from the dependency graph, so this
/// module still never touches the catalog.
///
/// Rendered on a **transparent** background for the same reason as model thumbnails: the grid card
/// shows through, and the studio backdrop that suits the encoder would be loud in a dark grid.
pub fn generate_material(
    cache_dir: &Path,
    key: &str,
    params: ThumbParams,
    albedo: Option<&Path>,
) -> std::io::Result<PathBuf> {
    let dest = cache_path(cache_dir, key, params);
    if dest.exists() {
        return Ok(dest);
    }
    std::fs::create_dir_all(cache_dir)?;
    // A texture we can't decode is not a failure: the ball still shows the material's colour.
    let tex = albedo
        .and_then(|p| crate::raster::decode(p).ok())
        .map(|img| {
            // Downscale first: a 4k atlas costs far more to sample per pixel than the preview is worth.
            img.thumbnail(512, 512).to_rgba8()
        });
    let size = params.width.max(params.height);
    let img =
        crate::material::render_sphere(tex.as_ref(), [210, 210, 210, 255], size, [0, 0, 0, 0])
            .ok_or_else(|| std::io::Error::other("material sphere render failed"))?;
    save_atomic(&DynamicImage::ImageRgba8(img), &dest)?;
    Ok(dest)
}

/// The sound token (`#49C9E0`), so a waveform thumb reads as audio at a glance the same way the
/// type diamond does (DESIGN-GUIDELINES §7).
pub const WAVEFORM_RGB: [u8; 3] = [0x49, 0xC9, 0xE0];

/// Bars a waveform thumbnail of `width` px draws (2 px bar + 2 px gap). Sparse on purpose: the
/// grid downscales these to ~100 px, where denser bars merge into one loud cyan block.
pub fn waveform_bars(width: u32) -> usize {
    (width as usize / 4).max(8)
}

/// Write a waveform thumbnail to the cache, calling `peaks` only on a cache miss — decoding the
/// audio is the expensive half. `peaks` yields per-bar magnitudes in `0.0..=1.0`
/// ([`waveform_bars`] of them); audio decoding lives with the player, so the caller supplies it.
pub fn generate_waveform(
    cache_dir: &Path,
    content_hash: &str,
    params: ThumbParams,
    peaks: impl FnOnce(usize) -> Result<Vec<f32>, String>,
) -> std::io::Result<PathBuf> {
    let dest = cache_path(cache_dir, content_hash, params);
    if dest.exists() {
        return Ok(dest);
    }
    std::fs::create_dir_all(cache_dir)?;
    let peaks = peaks(waveform_bars(params.width)).map_err(std::io::Error::other)?;
    save_atomic(&draw_waveform(&peaks, params.width, params.height), &dest)?;
    Ok(dest)
}

/// Draw peaks as a centre-mirrored bar waveform on a **transparent** background (same contract as
/// the 3D hero render: the dark grid card shows through). Silence still draws a 1 px centre line so
/// an empty clip looks like a clip, not a failed thumbnail.
pub fn draw_waveform(peaks: &[f32], width: u32, height: u32) -> DynamicImage {
    let (w, h) = (width.max(1), height.max(1));
    let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 0]));
    let [r, g, b] = WAVEFORM_RGB;
    let mid = (h - 1) as f32 / 2.0;
    let bars = peaks.len().max(1);
    for x in 0..w {
        // Bars are 2 px wide with a 2 px gap; skip the gap columns.
        if x % 4 >= 2 {
            continue;
        }
        let p = peaks[(x as usize * bars / w as usize).min(bars - 1)].clamp(0.0, 1.0);
        // 8% headroom so a full-scale clip doesn't run into the card edge.
        let half = (p * mid * 0.92).max(0.5);
        let (y0, y1) = (
            (mid - half).round() as u32,
            (mid + half).round().min((h - 1) as f32) as u32,
        );
        for y in y0..=y1 {
            img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }
    DynamicImage::ImageRgba8(img)
}

/// Preview render identity for textured model previews (v1 plan S08). A textured render is a
/// different picture from the untextured hero view that came before it, so it keys differently and
/// regenerates lazily instead of serving what is already cached. Bump when the render changes.
pub const TEXTURED_MODEL_RENDER: &str = "t1";

/// Past this many source triangles a textured preview is refused rather than rasterised: the caller
/// falls back to the decimated untextured proxy, which is the honest picture at that size. Full
/// geometry is deliberate — the simplifier averages UVs across each cluster, which smears a palette
/// atlas into colours that are in neither cell.
const TEXTURED_TRI_CAP: usize = 300_000;

/// The cache key of a textured model preview: the model's own key, the render version, and what is
/// painted on it — swap a slot's texture and the old picture must not be served.
pub fn textured_model_key(key: &str, slot_textures: &BTreeMap<u32, PathBuf>) -> String {
    let mut h = blake3::Hasher::new();
    for (slot, path) in slot_textures {
        h.update(&slot.to_le_bytes());
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        h.update(meta_key(path, size, 0).as_bytes());
    }
    format!(
        "{key}-{TEXTURED_MODEL_RENDER}-{}",
        &h.finalize().to_hex()[..16]
    )
}

/// Render (or serve from cache) a **textured** model preview (v1 plan S08): every material slot
/// painted with the model's own texture where it declares one, and with the catalog's resolved
/// albedo where it does not.
///
/// Errors — an unparseable model, or one past [`TEXTURED_TRI_CAP`] — are the caller's cue to fall
/// back to [`generate`], whose untextured render stays exactly as it was. Nothing here touches the
/// geometry cache the embedding pipeline reads.
pub fn generate_model_textured(
    source: &Path,
    cache_dir: &Path,
    key: &str,
    params: ThumbParams,
    slot_textures: &BTreeMap<u32, PathBuf>,
) -> std::io::Result<PathBuf> {
    let dest = cache_path(cache_dir, &textured_model_key(key, slot_textures), params);
    if dest.exists() {
        return Ok(dest);
    }
    std::fs::create_dir_all(cache_dir)?;
    let meshes = crate::mesh::load_textured_with(source, &BTreeMap::new(), slot_textures)
        .map_err(std::io::Error::other)?;
    // Collision hulls wrap the prop rather than being it — the same drop the proxy loader makes,
    // so a textured preview frames what the untextured one framed.
    let mut meshes: Vec<crate::mesh::MeshData> = meshes.into_iter().map(|(_, m)| m).collect();
    if meshes
        .iter()
        .any(|m| !crate::mesh::is_collision_hull(&m.name))
    {
        meshes.retain(|m| !crate::mesh::is_collision_hull(&m.name));
    }
    let tris: usize = meshes.iter().map(|m| m.indices.len() / 3).sum();
    if tris > TEXTURED_TRI_CAP {
        return Err(std::io::Error::other(format!(
            "{tris} triangles is past the textured preview cap"
        )));
    }
    if !meshes.iter().any(|m| m.albedo.is_some()) {
        return Err(std::io::Error::other("no slot of this model is painted"));
    }
    let size = params.width.max(params.height);
    let img = crate::render3d::render_views_on(
        &meshes,
        size.max(1),
        &crate::render3d::DEFAULT_VIEWS[..1],
        [0, 0, 0, 0],
    )
    .into_iter()
    .next()
    .ok_or_else(|| std::io::Error::other("model has no renderable geometry"))?;
    let thumb = resize_fit(&DynamicImage::ImageRgba8(img), params.width, params.height);
    save_atomic(&thumb, &dest)?;
    Ok(dest)
}

/// Formats the mesh loaders handle (`mesh::load_any`): FBX/OBJ via ufbx, glTF/GLB via
/// three-d-asset.
pub fn is_model(path: &Path) -> bool {
    crate::mesh::is_fbx_model(path)
        || crate::mesh::is_gltf_model(path)
        || path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("obj"))
}

/// Render a 3D model to a single 3/4 hero view on a **transparent** background, so the grid card
/// shows through. Reuses the same CPU rasteriser the embedding pipeline uses — no GPU context,
/// so this runs happily on the thumbnail worker threads.
fn render_model_thumb(
    source: &Path,
    size: u32,
    cache_dir: &Path,
    proxy: crate::decimate::Budget,
) -> std::io::Result<DynamicImage> {
    // Low-poly proxy through the parse-once cache: the metrics drain warms it on scan, so this
    // browse-time render skips the FBX parse (the spike) *and* rasterises a fraction of the
    // triangles. Untextured, which is exactly what the thumbnail renders.
    let meshes = crate::mesh::load_preview_cached(source, cache_dir, proxy)
        .map_err(std::io::Error::other)?;
    let views = crate::render3d::render_views_on(
        &meshes,
        size.max(1),
        &crate::render3d::DEFAULT_VIEWS[..1],
        [0, 0, 0, 0],
    );
    let img = views
        .into_iter()
        .next()
        .ok_or_else(|| std::io::Error::other("model has no renderable geometry"))?;
    Ok(DynamicImage::ImageRgba8(img))
}

/// Resize an image to fit within `max_w × max_h`, preserving aspect ratio.
/// Uses Lanczos3 for downscaling (best quality for asset previews).
fn resize_fit(img: &DynamicImage, max_w: u32, max_h: u32) -> DynamicImage {
    let (w, h) = (img.width(), img.height());
    if w <= max_w && h <= max_h {
        return img.clone();
    }
    img.resize(max_w, max_h, image::imageops::FilterType::Lanczos3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn make_test_png(path: &Path) {
        // 64×64 red square
        let img = DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(
            64,
            64,
            image::Rgba([255u8, 0, 0, 255]),
        ));
        img.save_with_format(path, ImageFormat::Png).unwrap();
    }

    #[test]
    fn generate_creates_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("test.png");
        make_test_png(&src);

        let cache_dir = dir.path().join("thumbs");
        let params = ThumbParams {
            width: 32,
            height: 32,
            ..Default::default()
        };
        let hash = "deadbeef";

        let dest = generate(&src, &cache_dir, hash, params).unwrap();
        assert!(dest.exists(), "thumbnail should be created");

        let thumb = image::open(&dest).unwrap();
        assert!(thumb.width() <= 32 && thumb.height() <= 32);
    }

    #[test]
    fn generate_skips_existing() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("test.png");
        make_test_png(&src);

        let cache_dir = dir.path().join("thumbs");
        let params = ThumbParams::default();
        let hash = "abc123";

        let dest1 = generate(&src, &cache_dir, hash, params).unwrap();
        let mtime1 = fs::metadata(&dest1).unwrap().modified().unwrap();

        // Sleep a tiny bit then regenerate — mtime should be identical (skipped)
        std::thread::sleep(std::time::Duration::from_millis(10));
        let dest2 = generate(&src, &cache_dir, hash, params).unwrap();
        let mtime2 = fs::metadata(&dest2).unwrap().modified().unwrap();

        assert_eq!(
            mtime1, mtime2,
            "existing thumbnail should not be regenerated"
        );
    }

    /// A model entry's bytes, drawn as an extracted model's thumbnail is: one hero view on a
    /// transparent background, fit into the side asked for; an existing picture is answered as it
    /// is; bytes with nothing to draw say so, and write nothing.
    #[test]
    fn a_model_held_in_memory_is_drawn_as_a_thumbnail() {
        let dir = tempfile::tempdir().unwrap();
        let obj = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n";
        let dest = dir.path().join("cache").join("entry.png");
        let budget = crate::decimate::PREVIEW_BUDGET;
        let out = generate_model_from_untrusted_bytes(obj, "obj", &dest, 128, budget).unwrap();
        assert_eq!(out, dest);
        let img = image::open(&dest).unwrap().to_rgba8();
        assert!(img.width() <= 128 && img.height() <= 128);
        let alpha: Vec<u8> = img.pixels().map(|p| p.0[3]).collect();
        assert!(alpha.contains(&0), "the background is transparent");
        assert!(alpha.iter().any(|&a| a > 0), "the model is drawn");
        let stamp = fs::metadata(&dest).unwrap().modified().unwrap();
        generate_model_from_untrusted_bytes(b"not a model", "obj", &dest, 128, budget).unwrap();
        assert_eq!(fs::metadata(&dest).unwrap().modified().unwrap(), stamp);

        let empty = dir.path().join("empty.png");
        let why = generate_model_from_untrusted_bytes(b"v 0 0 0\n", "obj", &empty, 128, budget)
            .unwrap_err();
        assert!(crate::mesh::is_no_meshes(&why), "{why}");
        assert!(!empty.exists());
    }

    /// A textured model preview paints the slot's texture, keys apart from the untextured render so
    /// the old picture is never served for the new one, and refuses a model nothing paints — which
    /// is the caller's cue to fall back (v1 plan S08).
    #[test]
    fn a_textured_model_preview_paints_its_slots_and_keys_apart() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("cache");
        let mut img = image::RgbaImage::new(1, 1);
        img.put_pixel(0, 0, image::Rgba([0, 0, 255, 255]));
        let texture = dir.path().join("blue.png");
        img.save(&texture).unwrap();
        // A quad facing the camera, with UVs, and no material of its own: the catalog paints it.
        std::fs::write(
            dir.path().join("quad.obj"),
            "v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\n\
             f 1/1 2/2 3/3\nf 1/1 3/3 4/4\n",
        )
        .unwrap();
        let source = dir.path().join("quad.obj");
        let params = ThumbParams {
            width: 64,
            height: 64,
            ..Default::default()
        };
        let slots: BTreeMap<u32, PathBuf> = [(0, texture.clone())].into_iter().collect();

        let png = generate_model_textured(&source, &cache, "k", params, &slots).expect("textured");
        let pixels = image::open(&png).unwrap().to_rgba8();
        let centre = pixels.get_pixel(pixels.width() / 2, pixels.height() / 2).0;
        assert!(
            centre[2] > centre[0] && centre[3] > 0,
            "the quad wears the blue texture, not a flat grey: {centre:?}"
        );

        // Its key is the textured one: the untextured render for the same asset is a second file.
        assert_ne!(png, cache_path(&cache, "k", params));
        assert!(png.to_string_lossy().contains(TEXTURED_MODEL_RENDER));
        // Swapping what is painted swaps the picture, not just the pixels behind one name.
        let other = dir.path().join("red.png");
        let mut red = image::RgbaImage::new(1, 1);
        red.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        red.save(&other).unwrap();
        let swapped: BTreeMap<u32, PathBuf> = [(0, other)].into_iter().collect();
        assert_ne!(
            png,
            generate_model_textured(&source, &cache, "k", params, &swapped).expect("swapped")
        );

        // Nothing to paint: an error the caller answers with the untextured render.
        assert!(
            generate_model_textured(&source, &cache, "k", params, &BTreeMap::new()).is_err(),
            "an unpainted model is not a textured preview"
        );
        assert!(
            generate(&source, &cache, "k", params).is_ok(),
            "the fallback still renders"
        );
    }

    #[test]
    fn cache_path_deterministic() {
        let p1 = cache_path(
            Path::new("/cache"),
            "abc",
            ThumbParams {
                width: 128,
                height: 128,
                ..Default::default()
            },
        );
        let p2 = cache_path(
            Path::new("/cache"),
            "abc",
            ThumbParams {
                width: 128,
                height: 128,
                ..Default::default()
            },
        );
        assert_eq!(p1, p2);
        assert!(p1.to_str().unwrap().contains("128x128"));
    }

    /// A waveform thumb must be transparent outside the wave, taller where the clip is louder,
    /// and still draw something for silence.
    #[test]
    fn waveform_thumb_is_transparent_and_amplitude_shaped() {
        let bars = waveform_bars(96);
        let loud: Vec<f32> = (0..bars)
            .map(|i| if i < bars / 2 { 0.9 } else { 0.05 })
            .collect();
        let img = draw_waveform(&loud, 96, 96).to_rgba8();
        assert_eq!(
            img.get_pixel(0, 0)[3],
            0,
            "corner transparent for the grid card"
        );
        let ink = |x: u32| (0..96).filter(|&y| img.get_pixel(x, y)[3] > 0).count();
        assert!(
            ink(0) > ink(90),
            "loud half must be taller than the quiet half"
        );
        assert_eq!(ink(2), 0, "columns 2-3 of every 4 are the bar gap");

        let silence = draw_waveform(&vec![0.0; bars], 96, 96).to_rgba8();
        assert!(
            silence.pixels().any(|p| p[3] > 0),
            "silence still draws a centre line"
        );
    }

    #[test]
    fn generate_waveform_caches_and_only_decodes_on_a_miss() {
        let dir = tempfile::tempdir().unwrap();
        let params = ThumbParams {
            width: 64,
            height: 64,
            ..Default::default()
        };
        let calls = std::cell::Cell::new(0);
        let peaks = |n: usize| {
            calls.set(calls.get() + 1);
            Ok(vec![0.7; n])
        };
        let a = generate_waveform(dir.path(), "wav1", params, peaks).unwrap();
        let b = generate_waveform(dir.path(), "wav1", params, |n| {
            calls.set(calls.get() + 1);
            Ok(vec![0.7; n])
        })
        .unwrap();
        assert_eq!(a, b);
        assert_eq!(calls.get(), 1, "cache hit must not decode the audio again");
        assert!(image::open(&a).unwrap().width() == 64);
    }

    /// A 3D model must thumbnail through the render path: real geometry drawn, and the corners
    /// left transparent so the dark grid card shows through.
    #[test]
    fn generates_a_thumbnail_for_a_3d_model() {
        let dir = std::env::temp_dir().join(format!("lodestash_thumb3d_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A wide, flat box as a handwritten OBJ (ufbx parses OBJ).
        let mut obj = String::new();
        for (dx, dy, dz) in [
            (-1.0f32, -0.3f32, -0.3f32),
            (1.0, -0.3, -0.3),
            (1.0, 0.3, -0.3),
            (-1.0, 0.3, -0.3),
            (-1.0, -0.3, 0.3),
            (1.0, -0.3, 0.3),
            (1.0, 0.3, 0.3),
            (-1.0, 0.3, 0.3),
        ] {
            obj.push_str(&format!("v {dx} {dy} {dz}\n"));
        }
        for f in [
            [1, 2, 3],
            [1, 3, 4],
            [6, 5, 8],
            [6, 8, 7],
            [5, 1, 4],
            [5, 4, 8],
            [2, 6, 7],
            [2, 7, 3],
            [4, 3, 7],
            [4, 7, 8],
            [5, 6, 2],
            [5, 2, 1],
        ] {
            obj.push_str(&format!("f {} {} {}\n", f[0], f[1], f[2]));
        }
        let src = dir.join("box.obj");
        std::fs::write(&src, obj).unwrap();

        let params = ThumbParams {
            width: 96,
            height: 96,
            ..Default::default()
        };
        let out = generate(&src, &dir, "hash3d", params).expect("generate 3d thumb");
        assert!(out.exists());
        let img = image::open(&out).expect("decode thumb").to_rgba8();
        assert!(img.width() <= 96 && img.height() <= 96);

        let opaque = img.pixels().filter(|p| p[3] > 0).count();
        assert!(
            opaque > 200,
            "expected rendered geometry, got {opaque} opaque px"
        );
        assert_eq!(
            img.get_pixel(0, 0)[3],
            0,
            "corner must stay transparent for the grid card"
        );

        // Regenerating is a cache hit (same path, no re-render).
        assert_eq!(generate(&src, &dir, "hash3d", params).unwrap(), out);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

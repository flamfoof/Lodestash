//! Technical-facet extraction: what a file measurably *is* (DATA-MODEL §14).
//!
//! Triangle counts and pixel dimensions only — audio duration needs a decoder, and the one this
//! workspace already has (`rodio`) lives with the player in `lodestash-ui`, so the UI fills that
//! field in. Everything here is read-only on the source file and returns `None` rather than an
//! error: a facet that can't be measured is simply unknown (§14).

use std::path::Path;

use lodestash_core::catalog::{AssetFacts, AssetMetrics};

/// Extract whatever facets `media_code` implies. Unknown/unsupported types yield an empty set,
/// which the caller still stores — clearing the dirty flag is the forward-progress rule (§14).
pub fn extract(path: &Path, media_code: &str, cache_dir: Option<&Path>) -> AssetMetrics {
    try_extract(path, media_code, cache_dir).unwrap_or_default()
}

/// [`extract`], telling a file that **could not be read as what it is** (`Err`, with why) from
/// one with nothing to measure (`Ok`, the facet unknown): a model whose parse fails is the first,
/// a model with no triangles — an animation clip — the second. A caller that records what it
/// measured needs the difference; storing "unknown" for a file it could not read is how a broken
/// file came to count as measured.
pub fn try_extract(
    path: &Path,
    media_code: &str,
    cache_dir: Option<&Path>,
) -> Result<AssetMetrics, String> {
    try_measure(path, media_code, cache_dir).map(|(metrics, _)| metrics)
}

/// [`try_extract`] with the M35 and M39 facets (DATA-MODEL §14) — everything one look at the file
/// gives: a model's material and bone counts from the parse that counts its triangles, a
/// picture's pixel format from the header its dimensions come from and its colour space from the
/// Unity `.meta` beside it. (A sound is measured where its decoder lives.)
pub fn try_measure(
    path: &Path,
    media_code: &str,
    cache_dir: Option<&Path>,
) -> Result<(AssetMetrics, AssetFacts), String> {
    match media_code {
        "model_3d" => {
            let meshes = match cache_dir {
                Some(dir) => crate::mesh::load_cached(path, dir),
                None => crate::mesh::load_any(path, &std::collections::BTreeMap::new()),
            };
            // A model with no mesh (an animation clip) is measured: it has no triangles.
            let meshes = match meshes {
                Err(e) if crate::mesh::is_no_meshes(&e) => Vec::new(),
                other => other.map_err(|e| format!("the model could not be loaded: {e}"))?,
            };
            let tris: usize = meshes.iter().map(|m| m.indices.len() / 3).sum();
            // The parse above wrote the counts beside the geometry it cached; a cache from before
            // a count existed costs one more parse, once.
            let counts = crate::mesh::model_counts(path, cache_dir).ok();
            Ok((
                AssetMetrics {
                    tri_count: (tris > 0).then_some(tris as i64),
                    ..Default::default()
                },
                AssetFacts {
                    material_count: counts.map(|c| c.materials as i64),
                    bone_count: counts.map(|c| c.bones as i64),
                    ..Default::default()
                },
            ))
        }
        "image" | "texture" | "sprite" => {
            let (w, h) =
                dimensions(path).ok_or_else(|| "the picture could not be decoded".to_string())?;
            Ok((
                AssetMetrics {
                    width_px: Some(w),
                    height_px: Some(h),
                    ..Default::default()
                },
                AssetFacts {
                    pixel_format: pixel_format(path),
                    color_space: color_space(path).map(|c| c.code().to_string()),
                    ..Default::default()
                },
            ))
        }
        _ => Ok(Default::default()),
    }
}

/// How Unity samples a texture: through the sRGB curve, or as linear data (a normal map, a mask).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorSpace {
    Srgb,
    Linear,
}

impl ColorSpace {
    /// The stored and wire value: `srgb` | `linear`.
    pub fn code(self) -> &'static str {
        match self {
            ColorSpace::Srgb => "srgb",
            ColorSpace::Linear => "linear",
        }
    }
}

/// Most of a `.meta` this reads. The import settings are at the top of the file; what grows a
/// texture's `.meta` past this is a sprite sheet's list of sprites, which comes after them. The
/// same bound the package reader puts on an `asset.meta` (INGESTION §2).
pub const META_READ_MAX: u64 = 64 * 1024;

/// The colour space Unity imports the picture at `path` in — read from the `.meta` sidecar Unity
/// writes beside it (`Rock.png` → `Rock.png.meta`), never from the pixels: a PNG's own `sRGB`
/// chunk or ICC profile says how it was authored, not how the engine samples it, and the same
/// file is imported linear as a mask and sRGB as an albedo. `None` when there is no sidecar (a
/// folder that is not a Unity project, an extracted or in-pack asset) or it does not say.
///
/// Read-only and bounded ([`META_READ_MAX`]); the sidecar is never written.
pub fn color_space(path: &Path) -> Option<ColorSpace> {
    use std::io::Read;
    let file = std::fs::File::open(crate::deps::meta_sidecar(path)).ok()?;
    let mut bytes = Vec::new();
    file.take(META_READ_MAX).read_to_end(&mut bytes).ok()?;
    meta_color_space(&String::from_utf8_lossy(&bytes))
}

/// [`color_space`] from a `.meta`'s text. A line scan of the importer's block, not a YAML parse:
/// the text may be cut at [`META_READ_MAX`], and Unity writes one setting per line.
///
/// - Only a picture importer's settings count: `TextureImporter`, or `IHVImageFormatImporter`
///   (a DDS, a KTX). Any other importer, or none, is `None`.
/// - `textureType: 1` — a normal map — is linear: Unity imports a normal map without the sRGB
///   curve and does not offer the switch.
/// - Otherwise `sRGBTexture: 1` is sRGB and `0` linear. A `.meta` older than that setting (Unity
///   5.4 and before) says `linearTexture: 1` for linear, `0` for sRGB; when both are there,
///   `sRGBTexture` is the one Unity reads.
pub fn meta_color_space(text: &str) -> Option<ColorSpace> {
    let mut in_importer = false;
    let mut texture_type: Option<i64> = None;
    let mut srgb: Option<i64> = None;
    let mut linear: Option<i64> = None;
    for line in text.lines() {
        let top_level = !line.starts_with([' ', '\t', '-']) && !line.trim().is_empty();
        if top_level {
            let key = line.split(':').next().unwrap_or("").trim();
            in_importer = matches!(key, "TextureImporter" | "IHVImageFormatImporter");
            continue;
        }
        if !in_importer {
            continue;
        }
        let Some((key, value)) = line.trim().split_once(':') else {
            continue;
        };
        let value = value.trim().parse::<i64>().ok();
        match key.trim() {
            "textureType" => texture_type = texture_type.or(value),
            "sRGBTexture" => srgb = srgb.or(value),
            "linearTexture" => linear = linear.or(value),
            _ => {}
        }
    }
    if texture_type == Some(1) {
        return Some(ColorSpace::Linear);
    }
    match (srgb, linear) {
        (Some(1), _) => Some(ColorSpace::Srgb),
        (Some(0), _) => Some(ColorSpace::Linear),
        (None, Some(1)) => Some(ColorSpace::Linear),
        (None, Some(0)) => Some(ColorSpace::Srgb),
        _ => None,
    }
}

/// How the picture at `path` stores a pixel, read from its header: `rgba8`, `rgb8`, `l8`, `la8`,
/// their 16-bit forms, `rgb32f` / `rgba32f` — or, for a DDS, the container's own format name in
/// lower case (`bc7_unorm_srgb`, `r8g8b8a8_unorm`), which is what tells a compressed texture from
/// a plain one. `None` when the header does not say in a way this build reads (a PSD, an
/// unrecognised file): unknown, never a guess.
pub fn pixel_format(path: &Path) -> Option<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("dds") => {
            let mut file = std::fs::File::open(path).ok()?;
            let dds = image_dds::ddsfile::Dds::read(&mut file).ok()?;
            let name = match (dds.get_dxgi_format(), dds.get_d3d_format()) {
                (Some(dxgi), _) => format!("{dxgi:?}"),
                (None, Some(d3d)) => format!("{d3d:?}"),
                (None, None) => return None,
            };
            Some(name.to_ascii_lowercase())
        }
        // The flattened composite is what is decoded; what the layers store is not read.
        Some("psd") => None,
        _ => {
            use image::{ColorType, ImageDecoder};
            let decoder = image::ImageReader::open(path)
                .ok()?
                .with_guessed_format()
                .ok()?
                .into_decoder()
                .ok()?;
            Some(
                match decoder.color_type() {
                    ColorType::L8 => "l8",
                    ColorType::La8 => "la8",
                    ColorType::Rgb8 => "rgb8",
                    ColorType::Rgba8 => "rgba8",
                    ColorType::L16 => "l16",
                    ColorType::La16 => "la16",
                    ColorType::Rgb16 => "rgb16",
                    ColorType::Rgba16 => "rgba16",
                    ColorType::Rgb32F => "rgb32f",
                    ColorType::Rgba32F => "rgba32f",
                    _ => return None,
                }
                .to_string(),
            )
        }
    }
}

/// Triangles across every mesh in the file. Needs a full parse — the same one the thumbnail and
/// multiview renders do, and there is no cheaper header answer for FBX/OBJ/glTF. Given a `cache_dir`
/// it parses through the shared parse-once mesh cache (`mesh::load_cached`), so this scan-time count
/// **warms** the cache that browse-time thumbnails then read — the parse happens once, not per
/// consumer (TECH-STACK §7).
pub fn triangle_count(path: &Path, cache_dir: Option<&Path>) -> Option<i64> {
    let meshes = match cache_dir {
        Some(dir) => crate::mesh::load_cached(path, dir).ok()?,
        None => crate::mesh::load_any(path, &std::collections::BTreeMap::new()).ok()?,
    };
    let tris: usize = meshes.iter().map(|m| m.indices.len() / 3).sum();
    (tris > 0).then_some(tris as i64)
}

/// Pixel dimensions. Tries the header-only path first (`image` reads a few bytes); DDS/PSD/TGA and
/// anything else exotic fall back to the shared decode seam, which costs a full decode.
///
/// Perceptual hash (dHash, DATA-MODEL §5): downscale to 9×8 grayscale and take the 64-bit
/// row-difference hash. Hamming distance ≤ ~6 bits = visually near-identical — the signal for
/// "same image, re-encoded / re-sized" that BLAKE3 (byte-exact) cannot see. Dependency-free: rides
/// the existing decode seam.
pub fn perceptual_hash(path: &Path) -> Option<[u8; 8]> {
    let img = crate::raster::decode(path).ok()?;
    let gray = img
        .grayscale()
        .resize_exact(9, 8, image::imageops::FilterType::Triangle);
    let luma = gray.to_luma8();
    let mut out = [0u8; 8];
    for row in 0..8 {
        let mut bits = 0u8;
        for col in 0..8 {
            let left = luma.get_pixel(col, row).0[0];
            let right = luma.get_pixel(col + 1, row).0[0];
            bits = (bits << 1) | u8::from(left > right);
        }
        out[row as usize] = bits;
    }
    Some(out)
}
pub fn dimensions(path: &Path) -> Option<(i64, i64)> {
    if let Ok((w, h)) = image::image_dimensions(path) {
        return Some((w as i64, h as i64));
    }
    let img = crate::raster::decode(path).ok()?;
    Some((img.width() as i64, img.height() as i64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    /// A deterministic gradient — the pattern (not solid colour) is what dHash keys on.
    fn gradient(w: u32, h: u32) -> RgbImage {
        let mut img = RgbImage::new(w, h);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = Rgb([(x * 7 + y * 3) as u8, (x * 5) as u8, (y * 11) as u8]);
        }
        img
    }

    fn hamming(a: [u8; 8], b: [u8; 8]) -> u32 {
        a.iter()
            .zip(b.iter())
            .map(|(x, y)| (x ^ y).count_ones())
            .sum()
    }

    #[test]
    fn perceptual_hash_is_stable_and_sensitive() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, img: &RgbImage| {
            let p = dir.path().join(name);
            img.save(&p).unwrap();
            p
        };

        // The same picture re-saved (a re-encode/re-size analog) is a near-dup: ≤ 6 bits.
        let a = write("a.png", &gradient(64, 64));
        let b = write("b.png", &gradient(63, 65)); // one-pixel re-size
        let c = write("c.png", &gradient(64, 64)); // byte-identical re-save
        let (ha, hb, hc) = (
            perceptual_hash(&a).unwrap(),
            perceptual_hash(&b).unwrap(),
            perceptual_hash(&c).unwrap(),
        );
        assert_eq!(ha, hc, "the same pixels must hash identically");
        assert!(
            hamming(ha, hb) <= 6,
            "a 1px re-size is a near-dup, got {}",
            hamming(ha, hb)
        );

        // A different picture is far: > 6 bits.
        let mut other = RgbImage::new(64, 64);
        for (x, y, p) in other.enumerate_pixels_mut() {
            *p = if (x / 4 + y / 4) % 2 == 0 {
                Rgb([200, 30, 30])
            } else {
                Rgb([20, 20, 180])
            };
        }
        let d = write("d.png", &other);
        let hd = perceptual_hash(&d).unwrap();
        assert!(
            hamming(ha, hd) > 6,
            "a checkerboard must not be a near-dup of a gradient, got {}",
            hamming(ha, hd)
        );
    }

    #[test]
    fn image_dimensions_come_from_the_header() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("wide.png");
        image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(
            40,
            10,
            image::Rgba([1u8, 2, 3, 255]),
        ))
        .save(&p)
        .unwrap();

        let m = extract(&p, "texture", None);
        assert_eq!((m.width_px, m.height_px), (Some(40), Some(10)));
        assert_eq!(m.tri_count, None, "a texture has no triangles");
    }

    /// The M35 facets come from the same look at the file: a picture's pixel format from its
    /// header, a model's material count from the parse that counts its triangles — kept beside
    /// the cached geometry, so a second ask parses nothing.
    #[test]
    fn a_picture_says_its_pixel_format_and_a_model_its_materials() {
        let dir = tempfile::tempdir().unwrap();
        let rgba = dir.path().join("rgba.png");
        image::RgbaImage::from_pixel(4, 2, image::Rgba([1, 2, 3, 255]))
            .save(&rgba)
            .unwrap();
        let grey = dir.path().join("grey.png");
        image::GrayImage::from_pixel(4, 2, image::Luma([9]))
            .save(&grey)
            .unwrap();
        let (m, f) = try_measure(&rgba, "texture", None).unwrap();
        assert_eq!(
            (m.width_px, f.pixel_format.as_deref()),
            (Some(4), Some("rgba8"))
        );
        assert_eq!(pixel_format(&grey).as_deref(), Some("l8"));
        assert_eq!(f.material_count, None, "a picture has no materials");
        std::fs::write(dir.path().join("x.png"), b"not a png").unwrap();
        assert_eq!(pixel_format(&dir.path().join("x.png")), None);

        // Two faces, two materials (OBJ `usemtl`), and one face with none.
        let obj = dir.path().join("two.obj");
        std::fs::write(
            &obj,
            "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\n\
             usemtl red\nf 1 2 3\nusemtl blue\nf 1 3 4\n",
        )
        .unwrap();
        let cache = dir.path().join("cache");
        let (m, f) = try_measure(&obj, "model_3d", Some(&cache)).unwrap();
        assert_eq!(m.tri_count, Some(2));
        assert_eq!(f.material_count, Some(2));
        // Kept beside the cached geometry: asked again with the file gone, it still answers.
        let kept = std::fs::read_dir(cache.join("mesh"))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".mats"))
            .count();
        assert_eq!(kept, 1);
        let plain = dir.path().join("plain.obj");
        std::fs::write(&plain, "v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n").unwrap();
        let (_, f) = try_measure(&plain, "model_3d", None).unwrap();
        assert_eq!(
            f.material_count,
            Some(0),
            "no material is none, not unknown"
        );
    }

    /// One triangle skinned by two clusters (Hips, Spine) of a three-bone skeleton — Head binds
    /// nothing. ASCII FBX 7.4, which `ufbx` reads like the binary form.
    const SKINNED_FBX: &str = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  {
	FBXHeaderVersion: 1003
	FBXVersion: 7400
}
Objects:  {
	Geometry: 100, "Geometry::Body", "Mesh" {
		Vertices: *9 {
			a: 0,0,0,1,0,0,0,1,0
		}
		PolygonVertexIndex: *3 {
			a: 0,1,-3
		}
		GeometryVersion: 124
	}
	Model: 200, "Model::Body", "Mesh" {
		Version: 232
	}
	Model: 300, "Model::Hips", "LimbNode" {
		Version: 232
	}
	Model: 301, "Model::Spine", "LimbNode" {
		Version: 232
	}
	Model: 302, "Model::Head", "LimbNode" {
		Version: 232
	}
	Deformer: 400, "Deformer::Skin", "Skin" {
		Version: 101
	}
	Deformer: 401, "SubDeformer::Hips", "Cluster" {
		Version: 100
		Indexes: *2 {
			a: 0,1
		}
		Weights: *2 {
			a: 1,1
		}
	}
	Deformer: 402, "SubDeformer::Spine", "Cluster" {
		Version: 100
		Indexes: *1 {
			a: 2
		}
		Weights: *1 {
			a: 1
		}
	}
}
Connections:  {
	C: "OO",200,0
	C: "OO",100,200
	C: "OO",300,0
	C: "OO",301,300
	C: "OO",302,301
	C: "OO",400,100
	C: "OO",401,400
	C: "OO",402,400
	C: "OO",300,401
	C: "OO",301,402
}
"#;

    /// M39: a skinned model's bones are the nodes its skin binds, counted in the parse that counts
    /// its triangles and kept beside the cached geometry like its materials; a model with no skin
    /// has `0`, and a picture none at all.
    #[test]
    fn a_skinned_model_says_its_bones() {
        let dir = tempfile::tempdir().unwrap();
        let fbx = dir.path().join("rig.fbx");
        std::fs::write(&fbx, SKINNED_FBX).unwrap();
        let cache = dir.path().join("cache");
        let (m, f) = try_measure(&fbx, "model_3d", Some(&cache)).unwrap();
        assert_eq!(m.tri_count, Some(1));
        assert_eq!(f.bone_count, Some(2), "Hips and Spine bind; Head does not");

        // Kept: asked again with the file gone, it still answers, from the kept count.
        let kept: Vec<String> = std::fs::read_dir(cache.join("mesh"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".bones"))
            .collect();
        assert_eq!(kept.len(), 1, "{kept:?}");
        let counts = crate::mesh::model_counts(&fbx, Some(&cache)).unwrap();
        assert_eq!((counts.bones, counts.materials), (2, 0));

        // A cache written before bones were counted (`.mats` only) parses once more, then keeps both.
        std::fs::remove_file(cache.join("mesh").join(&kept[0])).unwrap();
        assert_eq!(
            crate::mesh::model_counts(&fbx, Some(&cache)).unwrap().bones,
            2
        );
        assert!(cache.join("mesh").join(&kept[0]).exists());

        let plain = dir.path().join("plain.obj");
        std::fs::write(&plain, "v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n").unwrap();
        let (_, f) = try_measure(&plain, "model_3d", None).unwrap();
        assert_eq!(f.bone_count, Some(0), "not skinned is none, not unknown");

        let png = dir.path().join("p.png");
        image::RgbImage::from_pixel(2, 2, Rgb([1, 2, 3]))
            .save(&png)
            .unwrap();
        let (_, f) = try_measure(&png, "texture", None).unwrap();
        assert_eq!(f.bone_count, None, "a picture has no bones");
    }

    /// The colour space is the `.meta`'s, never the pixels': a picture with no sidecar is unknown,
    /// and the sidecar's importer settings are what decide — read, never written.
    #[test]
    fn a_pictures_color_space_is_its_meta_import_setting() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("albedo.png");
        image::RgbImage::from_pixel(2, 2, Rgb([200, 100, 50]))
            .save(&png)
            .unwrap();
        let (_, f) = try_measure(&png, "texture", None).unwrap();
        assert_eq!(f.color_space, None, "no .meta: unknown, not guessed");

        let meta = dir.path().join("albedo.png.meta");
        let modern = "fileFormatVersion: 2\nguid: 0123456789abcdef0123456789abcdef\n\
                      TextureImporter:\n  internalIDToNameTable: []\n  serializedVersion: 12\n  \
                      mipmaps:\n    mipMapMode: 0\n    enableMipMap: 1\n    sRGBTexture: 0\n    \
                      linearTexture: 0\n  textureType: 0\n";
        std::fs::write(&meta, modern).unwrap();
        let before = std::fs::read(&meta).unwrap();
        let (_, f) = try_measure(&png, "image", None).unwrap();
        assert_eq!(f.color_space.as_deref(), Some("linear"));
        assert_eq!(
            std::fs::read(&meta).unwrap(),
            before,
            "the .meta is never written"
        );

        std::fs::write(&meta, modern.replace("sRGBTexture: 0", "sRGBTexture: 1")).unwrap();
        assert_eq!(color_space(&png), Some(ColorSpace::Srgb));
        // A normal map is linear whatever the switch says: Unity does not offer it.
        let normal = modern
            .replace("sRGBTexture: 0", "sRGBTexture: 1")
            .replace("textureType: 0", "textureType: 1");
        assert_eq!(meta_color_space(&normal), Some(ColorSpace::Linear));
        // Before Unity 5.5: `linearTexture` alone.
        let old =
            "fileFormatVersion: 2\nguid: x\nTextureImporter:\n  mipmaps:\n    linearTexture: 1\n";
        assert_eq!(meta_color_space(old), Some(ColorSpace::Linear));
        assert_eq!(
            meta_color_space(&old.replace("linearTexture: 1", "linearTexture: 0")),
            Some(ColorSpace::Srgb)
        );
        // A DDS's importer says it the same way.
        assert_eq!(
            meta_color_space("guid: x\nIHVImageFormatImporter:\n  sRGBTexture: 1\n"),
            Some(ColorSpace::Srgb)
        );
        // Another importer's setting of the same name, or no setting, is not an answer.
        assert_eq!(
            meta_color_space("guid: x\nDefaultImporter:\n  sRGBTexture: 1\n"),
            None
        );
        assert_eq!(
            meta_color_space("guid: x\nTextureImporter:\n  mipmaps:\n"),
            None
        );
        assert_eq!(meta_color_space("not yaml at all \u{0} \u{1}"), None);

        // Bounded: a setting past META_READ_MAX is not read (a huge sprite list ahead of it).
        let padded = format!(
            "guid: x\nTextureImporter:\n  spriteSheet:\n{}  mipmaps:\n    sRGBTexture: 1\n",
            "    - name: s\n".repeat((META_READ_MAX as usize) / 12 + 1)
        );
        std::fs::write(&meta, padded).unwrap();
        assert_eq!(color_space(&png), None);
    }

    #[test]
    fn a_mesh_reports_its_triangles() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("tri.obj");
        // Two triangles sharing an edge (a quad, triangulated by hand).
        std::fs::write(&p, "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n").unwrap();
        assert_eq!(extract(&p, "model_3d", None).tri_count, Some(2));
    }

    #[test]
    fn an_unreadable_file_is_unknown_not_zero() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("broken.png");
        std::fs::write(&p, b"not a png").unwrap();
        assert_eq!(extract(&p, "image", None), AssetMetrics::default());
        assert_eq!(extract(&p, "audio", None), AssetMetrics::default());
    }
}

//! One decode seam for every raster source the app previews: standard formats via
//! `image`, BCn/DDS via `image_dds`, and flattened PSD via `psd`. Both the thumbnail
//! generator and the Quick Look viewer route through [`decode`] so format support
//! never diverges between them (INGESTION.md §3, TECH-STACK.md §1).
//!
//! A float picture — Radiance HDR, OpenEXR, a float TIFF — comes out of every entry point
//! tone-mapped to 8-bit sRGB ([`tone_map`]), since everything downstream (a thumbnail, a
//! preview, a perceptual hash, an embedding) is a display picture.

use std::io;
use std::path::Path;

use image::DynamicImage;

/// Decode any supported raster file into RGBA. Dispatch is by extension — the same
/// signal `detect::by_extension` classified the asset with.
pub fn decode(path: &Path) -> io::Result<DynamicImage> {
    let ext = path
        .extension()
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.to_str() {
        Some("dds") => decode_dds(path),
        Some("psd") => decode_psd_bytes(&std::fs::read(path)?),
        _ => image::open(path).map(displayable).map_err(invalid),
    }
}

/// Decode a raster from **bytes already in memory** — the in-pack identify path
/// (DATA-MODEL §7 / M14): a payload surgically pulled from a `.unitypackage` never
/// touches disk, so it can't go through [`decode`]. `ext` is the classifying extension
/// (lowercased, no dot) from the in-archive pathname; `None` falls through to content
/// sniffing. Shares the DDS/PSD decoders with [`decode`] so format support can't diverge.
pub fn decode_bytes(bytes: &[u8], ext: Option<&str>) -> io::Result<DynamicImage> {
    match ext {
        Some("dds") => decode_dds_bytes(bytes),
        Some("psd") => decode_psd_bytes(bytes),
        _ => image::load_from_memory(bytes)
            .map(displayable)
            .map_err(invalid),
    }
}

/// BCn/uncompressed DDS → RGBA (mip 0 only — previews never need the chain).
fn decode_dds(path: &Path) -> io::Result<DynamicImage> {
    let mut file = std::fs::File::open(path)?;
    let dds = image_dds::ddsfile::Dds::read(&mut file).map_err(invalid)?;
    let rgba = image_dds::image_from_dds(&dds, 0).map_err(invalid)?;
    Ok(DynamicImage::ImageRgba8(rgba))
}

fn decode_dds_bytes(bytes: &[u8]) -> io::Result<DynamicImage> {
    let dds = image_dds::ddsfile::Dds::read(&mut io::Cursor::new(bytes)).map_err(invalid)?;
    let rgba = image_dds::image_from_dds(&dds, 0).map_err(invalid)?;
    Ok(DynamicImage::ImageRgba8(rgba))
}

/// Flattened PSD composite → RGBA (per-layer access is a later viewer feature).
fn decode_psd_bytes(bytes: &[u8]) -> io::Result<DynamicImage> {
    let psd = psd::Psd::from_bytes(bytes).map_err(invalid)?;
    let buffer = image::RgbaImage::from_raw(psd.width(), psd.height(), psd.rgba())
        .ok_or_else(|| invalid("psd composite has wrong buffer size"))?;
    Ok(DynamicImage::ImageRgba8(buffer))
}

/// [`decode_bytes`] for bytes nobody vouches for — an archive entry previewed before it is
/// extracted (ENGINE-API §2 `package_entry_preview`): no side over `max_side` pixels and no
/// allocation over `max_alloc` bytes, checked **before** the pixels are allocated, so a header
/// that declares a vast image costs nothing. A DDS is checked against its header first; a PSD,
/// whose decoder takes no limits, is refused (`Unsupported`).
pub fn decode_bytes_bounded(
    bytes: &[u8],
    ext: Option<&str>,
    max_side: u32,
    max_alloc: u64,
) -> io::Result<DynamicImage> {
    match ext {
        Some("psd") => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a PSD is not previewed before it is extracted",
        )),
        Some("dds") => {
            let dds =
                image_dds::ddsfile::Dds::read(&mut io::Cursor::new(bytes)).map_err(invalid)?;
            let (w, h) = (dds.get_width(), dds.get_height());
            if w > max_side || h > max_side || u64::from(w) * u64::from(h) * 4 > max_alloc {
                return Err(invalid(format!("{w}×{h} is over the preview's bounds")));
            }
            let rgba = image_dds::image_from_dds(&dds, 0).map_err(invalid)?;
            Ok(DynamicImage::ImageRgba8(rgba))
        }
        _ => {
            let mut reader = image::ImageReader::new(io::Cursor::new(bytes))
                .with_guessed_format()
                .map_err(invalid)?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(max_side);
            limits.max_image_height = Some(max_side);
            limits.max_alloc = Some(max_alloc);
            reader.limits(limits);
            // The limits bound the float buffer; the 8-bit one the tone map adds is a quarter to a
            // third of it.
            reader.decode().map(displayable).map_err(invalid)
        }
    }
}

/// `img` as a display picture: a float one tone-mapped ([`tone_map`]), anything else as it is.
fn displayable(img: DynamicImage) -> DynamicImage {
    let (w, h) = (img.width(), img.height());
    match &img {
        DynamicImage::ImageRgb32F(f) => DynamicImage::ImageRgba8(tone_map(w, h, f.as_raw(), 3)),
        DynamicImage::ImageRgba32F(f) => DynamicImage::ImageRgba8(tone_map(w, h, f.as_raw(), 4)),
        _ => img,
    }
}

/// Scene-linear float samples (`channels` 3 or 4 per pixel, row-major) → 8-bit sRGB RGBA.
///
/// **Extended Reinhard** per channel, `c · (1 + c/W²) / (1 + c)` (Reinhard et al. 2002, eq. 4),
/// with the white point `W` the picture's brightest finite channel, never under 1. It takes no
/// exposure setting, is monotonic and never clips: `W` maps to exactly 1 and every brighter
/// highlight rolls off below it. A float picture whose values already lie in 0–1 — a mask or a
/// texture saved as EXR — has `W` = 1, where the curve is the identity, so it previews as itself.
/// ACES (the Narkowicz fit) was the alternative: a filmic contrast curve with a toe, but it needs
/// an exposure chosen for it and alters in-range data too, which a preview should not.
///
/// Then the sRGB transfer function, since the samples are linear. Negative and NaN read as 0, an
/// infinite one as the white point; alpha is clamped to 0–1, not tone-mapped.
pub fn tone_map(width: u32, height: u32, samples: &[f32], channels: usize) -> image::RgbaImage {
    let white = samples
        .chunks_exact(channels)
        .flat_map(|px| &px[..3])
        .copied()
        .filter(|c| c.is_finite())
        .fold(1.0f32, f32::max);
    let white2 = white * white;
    let curve = |c: f32| -> u8 {
        let c = if c.is_nan() || c <= 0.0 {
            0.0
        } else {
            c.min(white)
        };
        to_u8(srgb(c * (1.0 + c / white2) / (1.0 + c)))
    };
    let mut out = Vec::with_capacity(samples.len() / channels * 4);
    for px in samples.chunks_exact(channels) {
        out.extend([curve(px[0]), curve(px[1]), curve(px[2])]);
        let alpha = if channels == 4 { px[3] } else { 1.0 };
        out.push(to_u8(if alpha.is_nan() {
            0.0
        } else {
            alpha.clamp(0.0, 1.0)
        }));
    }
    image::RgbaImage::from_raw(width, height, out).expect("width × height RGBA samples")
}

/// The sRGB transfer function (IEC 61966-2-1), linear 0–1 → encoded 0–1.
fn srgb(linear: f32) -> f32 {
    if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn invalid(e: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Write a tiny uncompressed RGBA8 DDS with ddsfile, then decode it back through
    /// the public seam — covers the dds dispatch + container path end to end (BCn
    /// decompression itself is image_dds's tested domain; encoding would drag in the
    /// heavy `encode` feature just to build a fixture).
    #[test]
    fn dds_rgba8_round_trips_through_decode() {
        use image_dds::ddsfile::{Dds, DxgiFormat, NewDxgiParams};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tex.dds");

        let mut dds = Dds::new_dxgi(NewDxgiParams {
            height: 8,
            width: 8,
            depth: None,
            format: DxgiFormat::R8G8B8A8_UNorm,
            mipmap_levels: None,
            array_layers: None,
            caps2: None,
            is_cubemap: false,
            resource_dimension: image_dds::ddsfile::D3D10ResourceDimension::Texture2D,
            alpha_mode: image_dds::ddsfile::AlphaMode::Straight,
        })
        .unwrap();
        dds.data = [255u8, 0, 0, 255].repeat(8 * 8);
        let mut f = std::fs::File::create(&path).unwrap();
        dds.write(&mut f).unwrap();

        let img = decode(&path).expect("dds decodes");
        assert_eq!((img.width(), img.height()), (8, 8));
        assert_eq!(img.to_rgba8().get_pixel(4, 4).0, [255, 0, 0, 255]);
    }

    #[test]
    fn decode_bytes_decodes_in_memory_and_matches_disk() {
        // The in-pack identify path: a PNG that only ever exists as bytes decodes the same
        // as it would from disk, so identify never needs to touch the filesystem.
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(3, 3, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let img = decode_bytes(&png, Some("png")).expect("png bytes decode");
        assert_eq!((img.width(), img.height()), (3, 3));
        assert_eq!(img.to_rgba8().get_pixel(1, 1).0, [10, 20, 30, 255]);

        // Content sniffing when the extension is unknown/absent still finds PNG.
        assert!(decode_bytes(&png, None).is_ok());
        assert!(decode_bytes(b"garbage", Some("png")).is_err());
    }

    /// A float picture written in `format`, as bytes.
    fn float_file(img: DynamicImage, format: image::ImageFormat) -> Vec<u8> {
        let mut bytes = Vec::new();
        img.write_to(&mut io::Cursor::new(&mut bytes), format)
            .expect("encode");
        bytes
    }

    /// S4: a Radiance HDR — a skybox, typically — decodes, tone-mapped to 8-bit: black stays black,
    /// the brightest pixel is white, and nothing between clips (16× diffuse white is not 1.0).
    #[test]
    fn an_hdr_previews_tone_mapped() {
        let values = [0.0f32, 0.18, 1.0, 16.0];
        let hdr = image::Rgb32FImage::from_fn(4, 2, |x, _| {
            let v = values[x as usize];
            image::Rgb([v, v, v])
        });
        let bytes = float_file(DynamicImage::ImageRgb32F(hdr), image::ImageFormat::Hdr);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sky.hdr");
        std::fs::write(&path, &bytes).unwrap();

        for img in [
            decode(&path).expect("hdr decodes from disk"),
            decode_bytes(&bytes, Some("hdr")).expect("hdr decodes from bytes"),
            decode_bytes_bounded(&bytes, Some("hdr"), 64, 1 << 20).expect("within bounds"),
        ] {
            let rgba = img.as_rgba8().expect("8-bit RGBA, not float");
            let grey: Vec<u8> = (0..4).map(|x| rgba.get_pixel(x, 0).0[0]).collect();
            assert_eq!(grey[0], 0, "black stays black");
            assert_eq!(grey[3], 255, "the brightest pixel is white");
            assert!(
                grey[0] < grey[1] && grey[1] < grey[2] && grey[2] < grey[3],
                "the order of brightness is kept: {grey:?}"
            );
            assert!(grey[2] < 230, "diffuse white is not clipped: {grey:?}");
            assert_eq!(rgba.get_pixel(1, 1).0[3], 255, "opaque");
        }
        // The bounds hold for a float picture as for any other.
        assert!(decode_bytes_bounded(&bytes, Some("hdr"), 2, 1 << 20).is_err());
        assert!(decode_bytes_bounded(&bytes, Some("hdr"), 64, 16).is_err());
    }

    /// S4: an OpenEXR decodes, tone-mapped. Values already in 0–1 preview as themselves (only
    /// sRGB-encoded), alpha is kept, and NaN or infinite samples neither panic nor spread.
    #[test]
    fn an_exr_previews_tone_mapped_and_in_range_values_are_kept() {
        let exr = image::Rgba32FImage::from_fn(4, 4, |x, y| match (x, y) {
            (0, 0) => image::Rgba([f32::NAN, f32::INFINITY, -1.0, 1.0]),
            _ => image::Rgba([0.5, 0.0, 1.0, 0.5]),
        });
        let bytes = float_file(DynamicImage::ImageRgba32F(exr), image::ImageFormat::OpenExr);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mask.exr");
        std::fs::write(&path, &bytes).unwrap();

        for img in [
            decode(&path).expect("exr decodes from disk"),
            decode_bytes(&bytes, Some("exr")).expect("exr decodes from bytes"),
            decode_bytes_bounded(&bytes, Some("exr"), 64, 1 << 20).expect("within bounds"),
        ] {
            let rgba = img.as_rgba8().expect("8-bit RGBA, not float");
            // Linear 0.5 is sRGB 0.735: 188 of 255. Alpha is not tone-mapped.
            assert_eq!(rgba.get_pixel(2, 2).0, [188, 0, 255, 128]);
            assert_eq!(rgba.get_pixel(0, 0).0, [0, 255, 0, 255]);
        }
        assert!(decode_bytes_bounded(&bytes, Some("exr"), 2, 1 << 20).is_err());
    }

    #[test]
    fn unknown_extension_falls_through_to_image_and_errors_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not_an_image.xyz");
        std::fs::write(&path, b"garbage").unwrap();
        assert!(decode(&path).is_err());
        let png = dir.path().join("ok.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255]))
            .save(&png)
            .unwrap();
        assert_eq!(decode(&png).expect("png decodes").width(), 2);
    }
}

//! A pack entry's picture size or sound length, read off its own payload while the manifest pass
//! walks past it (M43; DATA-MODEL §7, UI-SPEC §4's pack browser).
//!
//! The manifest read decompresses every byte of a `.unitypackage` anyway — gzip cannot seek, so
//! the small `pathname` and `asset.meta` members are reached only by inflating the payloads in
//! front of them. While a payload streams past, its first bytes say what it is; for a picture or a
//! sound in a format that states its size up front, those bytes are read here instead of skipped.
//! Nothing is written anywhere, nothing is decoded, and what is held is bounded by this build
//! ([`HEAD_BYTES`], [`OGG_TAIL_BYTES`]), never by what the archive declares:
//!
//! - a picture's width and height from its header — PNG, GIF, PSD and DDS by their fixed headers;
//!   JPEG, BMP, WebP and TIFF through `image`'s header readers; TGA (which has no magic) by its
//!   18-byte header once the entry's pathname says `.tga`;
//! - a sound's length — WAV from its `fmt ` and `data` chunks, FLAC from `STREAMINFO`, Ogg Vorbis
//!   and Opus from the last page's granule position (the only payload read to its end, keeping its
//!   last [`OGG_TAIL_BYTES`]).
//!
//! Anything else — an MP3, a JPEG whose frame header is past the head, a model — measures nothing,
//! and the listing falls back to what appraisal records for the extracted asset.

use std::io::{self, Read};

use lodestash_core::catalog::EntryMeasure;

/// Most bytes of a payload's head held to read its header. A JPEG whose frame header sits behind
/// more metadata than this is not measured.
pub const HEAD_BYTES: usize = 64 * 1024;

/// The tail an Ogg stream keeps while it streams past: its last page header is in it.
pub const OGG_TAIL_BYTES: usize = 64 * 1024;

/// The 18-byte header a TGA starts with — kept for every payload, since only its pathname (often
/// later in the archive) says it is one.
pub type TgaHead = [u8; 18];

/// Largest side taken as a real picture's, and longest length as a real sound's: anything outside
/// is a header misread, not a measurement.
const MAX_SIDE: i64 = 1 << 16;
const MAX_DURATION_MS: i64 = 24 * 60 * 60 * 1000;

/// Read what `payload` says of its size, consuming at most [`HEAD_BYTES`] of it (an Ogg stream:
/// all of it, keeping only its tail). Returns the measure and the payload's first 18 bytes, for
/// [`tga_size`] once the pathname is known. An I/O error is the archive's, and is returned.
pub fn measure_payload<R: Read>(payload: &mut R) -> io::Result<(EntryMeasure, Option<TgaHead>)> {
    let mut head = Vec::new();
    payload
        .by_ref()
        .take(HEAD_BYTES as u64)
        .read_to_end(&mut head)?;
    let tga = head.get(..18).map(|h| {
        let mut out = [0u8; 18];
        out.copy_from_slice(h);
        out
    });
    let measure = if head.starts_with(b"OggS") {
        let mut tail = head.clone();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = payload.read(&mut buf)?;
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buf[..n]);
            if tail.len() > OGG_TAIL_BYTES * 2 {
                tail.drain(..tail.len() - OGG_TAIL_BYTES);
            }
        }
        EntryMeasure {
            duration_ms: ogg_duration_ms(&head, &tail),
            ..Default::default()
        }
    } else {
        measure_head(&head)
    };
    Ok((measure, tga))
}

/// What a payload's head alone says: a picture's size or a WAV / FLAC length.
pub fn measure_head(head: &[u8]) -> EntryMeasure {
    if let Some((w, h)) = picture_size(head) {
        return EntryMeasure {
            width_px: Some(w),
            height_px: Some(h),
            duration_ms: None,
        };
    }
    EntryMeasure {
        duration_ms: wav_duration_ms(head).or_else(|| flac_duration_ms(head)),
        ..Default::default()
    }
}

fn side(v: i64) -> Option<i64> {
    (1..=MAX_SIDE).contains(&v).then_some(v)
}

fn length(ms: i64) -> Option<i64> {
    (0..=MAX_DURATION_MS).contains(&ms).then_some(ms)
}

fn u16_le(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_le(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u32_be(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// A picture's width and height from its header, when `head` starts like one this reads.
pub fn picture_size(head: &[u8]) -> Option<(i64, i64)> {
    let (w, h) = if head.starts_with(b"\x89PNG\r\n\x1a\n") && head.get(12..16) == Some(b"IHDR") {
        // PNG: the IHDR chunk is always first.
        (u32_be(head, 16)?, u32_be(head, 20)?)
    } else if head.starts_with(b"GIF8") {
        (u32::from(u16_le(head, 6)?), u32::from(u16_le(head, 8)?))
    } else if head.starts_with(b"8BPS") {
        // PSD: height then width, big-endian, after the signature, version and reserved bytes.
        (u32_be(head, 18)?, u32_be(head, 14)?)
    } else if head.starts_with(b"DDS ") {
        (u32_le(head, 16)?, u32_le(head, 12)?)
    } else {
        let format = image::guess_format(head).ok()?;
        if !matches!(
            format,
            image::ImageFormat::Jpeg
                | image::ImageFormat::Bmp
                | image::ImageFormat::WebP
                | image::ImageFormat::Tiff
        ) {
            return None;
        }
        image::ImageReader::with_format(io::Cursor::new(head), format)
            .into_dimensions()
            .ok()?
    };
    Some((side(i64::from(w))?, side(i64::from(h))?))
}

/// A TGA's width and height from its 18-byte header — only for an entry whose pathname says
/// `.tga`, since the format has no magic number. Its image type must be one TGA defines.
pub fn tga_size(head: &TgaHead) -> Option<(i64, i64)> {
    if !matches!(head[2], 1 | 2 | 3 | 9 | 10 | 11) {
        return None;
    }
    let w = u16_le(head, 12)?;
    let h = u16_le(head, 14)?;
    Some((side(i64::from(w))?, side(i64::from(h))?))
}

/// A WAV's length: its `data` chunk's size over the `fmt ` chunk's byte rate, both within `head`.
pub fn wav_duration_ms(head: &[u8]) -> Option<i64> {
    if !(head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE")) {
        return None;
    }
    let (mut at, mut byte_rate) = (12usize, None);
    while at + 8 <= head.len() {
        let id = &head[at..at + 4];
        let size = u32_le(head, at + 4)? as usize;
        if id == b"fmt " {
            byte_rate = u32_le(head, at + 8 + 8).filter(|&r| r > 0);
        } else if id == b"data" {
            let rate = byte_rate?;
            return length((size as i64) * 1000 / i64::from(rate));
        }
        // Chunks are word-aligned: an odd size is followed by a pad byte.
        at = at.checked_add(8 + size + (size & 1))?;
    }
    None
}

/// A FLAC's length from its `STREAMINFO` block (always the first, right after `fLaC`).
pub fn flac_duration_ms(head: &[u8]) -> Option<i64> {
    if !head.starts_with(b"fLaC") || head.get(4).map(|b| b & 0x7F) != Some(0) {
        return None;
    }
    let b = head.get(18..26)?;
    let rate = (u32::from(b[0]) << 12) | (u32::from(b[1]) << 4) | (u32::from(b[2]) >> 4);
    let total =
        (u64::from(b[3] & 0x0F) << 32) | u64::from(u32::from_be_bytes([b[4], b[5], b[6], b[7]]));
    if rate == 0 || total == 0 {
        return None;
    }
    length((total * 1000 / u64::from(rate)) as i64)
}

/// An Ogg Vorbis or Opus stream's length: the last page's granule position over the sample rate
/// its first page states (Opus: always 48 kHz, less its pre-skip).
pub fn ogg_duration_ms(head: &[u8], tail: &[u8]) -> Option<i64> {
    // The first page's first packet: after the 27-byte page header and its segment table.
    let segments = usize::from(*head.get(26)?);
    let packet = head.get(27 + segments..)?;
    let (rate, skip) = if packet.starts_with(b"\x01vorbis") {
        (u64::from(u32_le(packet, 12)?), 0)
    } else if packet.starts_with(b"OpusHead") {
        (48_000, u64::from(u16_le(packet, 10)?))
    } else {
        return None;
    };
    if rate == 0 {
        return None;
    }
    // The last page that starts in the tail with a whole header and a set granule position.
    let granule = (0..tail.len().saturating_sub(27))
        .rev()
        .filter(|&i| &tail[i..i + 4] == b"OggS" && tail[i + 4] == 0)
        .find_map(|i| {
            let g = u64::from_le_bytes(tail[i + 6..i + 14].try_into().ok()?);
            (g != u64::MAX).then_some(g)
        })?;
    length((granule.saturating_sub(skip) * 1000 / rate) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbImage::new(w, h)
            .write_to(&mut io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    fn wav(rate: u32, channels: u16, samples: u32) -> Vec<u8> {
        let block = channels * 2;
        let data = samples * u32::from(block);
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        out.extend_from_slice(&block.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        // A chunk before `data` with an odd size: the pad byte must be skipped.
        out.extend_from_slice(b"LIST");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(b"abc\0");
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data.to_le_bytes());
        out.resize(out.len() + data as usize, 0);
        out
    }

    fn ogg_page(granule: u64, payload: &[u8]) -> Vec<u8> {
        let mut out = b"OggS\0\0".to_vec();
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&[0; 12]); // serial, sequence, checksum
        out.push(1);
        out.push(payload.len() as u8);
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn a_picture_says_its_size_from_its_header_alone() {
        let bytes = png(640, 360);
        let (m, _) = measure_payload(&mut bytes.as_slice()).unwrap();
        assert_eq!(
            (m.width_px, m.height_px, m.duration_ms),
            (Some(640), Some(360), None)
        );
        // The header alone is enough: the first 64 bytes of it say as much.
        assert_eq!(picture_size(&bytes[..64]), Some((640, 360)));

        let mut psd = b"8BPS\0\x01\0\0\0\0\0\0\0\x03".to_vec();
        psd.extend_from_slice(&512u32.to_be_bytes()); // height
        psd.extend_from_slice(&2048u32.to_be_bytes()); // width
        assert_eq!(picture_size(&psd), Some((2048, 512)));

        let mut dds = b"DDS ".to_vec();
        dds.extend_from_slice(&124u32.to_le_bytes());
        dds.extend_from_slice(&0u32.to_le_bytes());
        dds.extend_from_slice(&256u32.to_le_bytes()); // height
        dds.extend_from_slice(&1024u32.to_le_bytes()); // width
        assert_eq!(picture_size(&dds), Some((1024, 256)));
    }

    #[test]
    fn a_tga_is_measured_only_by_its_header_and_a_misread_is_not_a_size() {
        let mut head = [0u8; 18];
        head[2] = 2;
        head[12..14].copy_from_slice(&300u16.to_le_bytes());
        head[14..16].copy_from_slice(&200u16.to_le_bytes());
        assert_eq!(tga_size(&head), Some((300, 200)));
        head[2] = 7; // not a TGA image type
        assert_eq!(tga_size(&head), None);
        // A zero side is a misread.
        let mut psd = b"8BPS\0\x01\0\0\0\0\0\0\0\x03".to_vec();
        psd.extend_from_slice(&0u32.to_be_bytes());
        psd.extend_from_slice(&64u32.to_be_bytes());
        assert_eq!(picture_size(&psd), None);
    }

    #[test]
    fn a_wav_and_a_flac_say_their_length_from_their_header() {
        let bytes = wav(44_100, 2, 44_100 * 3 / 2);
        let (m, _) = measure_payload(&mut bytes.as_slice()).unwrap();
        assert_eq!((m.width_px, m.duration_ms), (None, Some(1500)));

        let mut flac = b"fLaC\0\0\0\x22".to_vec();
        let mut info = [0u8; 34];
        // 48 kHz, stereo, 16-bit, 96,000 samples: two seconds.
        let rate: u32 = 48_000;
        info[10] = (rate >> 12) as u8;
        info[11] = (rate >> 4) as u8;
        info[12] = ((rate & 0x0F) << 4) as u8 | (1 << 1);
        info[13] = 0xF0;
        info[14..18].copy_from_slice(&96_000u32.to_be_bytes());
        flac.extend_from_slice(&info);
        assert_eq!(flac_duration_ms(&flac), Some(2000));
    }

    #[test]
    fn an_ogg_stream_is_read_to_its_last_page() {
        let mut ident = b"\x01vorbis".to_vec();
        ident.extend_from_slice(&0u32.to_le_bytes());
        ident.push(2);
        ident.extend_from_slice(&22_050u32.to_le_bytes());
        let mut bytes = ogg_page(0, &ident);
        // Filler pages, then the last one at 3.5 s — far past the head.
        for i in 1..2000u64 {
            bytes.extend(ogg_page(i * 10, &[0u8; 100]));
        }
        bytes.extend(ogg_page(22_050 * 7 / 2, &[0u8; 10]));
        assert!(bytes.len() > HEAD_BYTES * 2);
        let (m, _) = measure_payload(&mut bytes.as_slice()).unwrap();
        assert_eq!(m.duration_ms, Some(3500));
    }

    #[test]
    fn anything_else_measures_nothing() {
        for bytes in [
            &b"Kaydara FBX Binary  \0"[..],
            b"ID3\x04\0\0\0\0\0\0",
            b"",
            b"RIFF",
        ] {
            let (m, _) = measure_payload(&mut &bytes[..]).unwrap();
            assert_eq!(m, EntryMeasure::default(), "{bytes:?}");
        }
    }
}

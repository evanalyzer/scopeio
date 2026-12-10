//! # jpeg
//!
//! Baseline and progressive 8-bit JPEG decoding via `zune-jpeg`, including
//! the abbreviated streams with shared tables used by TIFF (TIFF Technical
//! Note 2).
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-10-24
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

use std::borrow::Cow;

use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::{Error, Result};

/// How decoded colour components are returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Color {
    /// Convert YCbCr to RGB (JFIF, TIFF photometric YCbCr).
    YcbcrToRgb,
    /// Return the components as stored (TIFF photometric RGB or gray).
    AsStored,
}

/// Size of a decoded JPEG image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Info {
    pub width: usize,
    pub height: usize,
    pub components: usize,
}

/// Joins shared tables (a tables-only stream) and an abbreviated image stream.
fn with_tables<'a>(data: &'a [u8], tables: Option<&[u8]>) -> Cow<'a, [u8]> {
    match tables {
        Some(t) if t.len() > 4 && data.len() > 2 && data[..2] == [0xFF, 0xD8] => {
            // Tables without their EOI, image without its SOI.
            let t = if t.ends_with(&[0xFF, 0xD9]) { &t[..t.len() - 2] } else { t };
            let mut joined = Vec::with_capacity(t.len() + data.len() - 2);
            joined.extend_from_slice(t);
            joined.extend_from_slice(&data[2..]);
            Cow::Owned(joined)
        }
        _ => Cow::Borrowed(data),
    }
}

fn options(out: ColorSpace) -> DecoderOptions {
    DecoderOptions::new_fast().jpeg_set_out_colorspace(out).set_strict_mode(false)
}

/// Decodes a JPEG stream into `out`, interleaved, 8 bits per sample.
///
/// # Arguments
///
/// * `data` - JPEG stream, possibly abbreviated (without tables).
/// * `tables` - Shared tables-only stream, e.g. TIFF `JPEGTables`.
/// * `color` - Colour conversion to apply.
/// * `out` - Output buffer; the decoded image must fit.
///
/// # Returns
///
/// The size of the decoded image.
///
/// # Errors
///
/// Returns [`Error::Unsupported`] for precisions other than 8 bits and
/// [`Error::Corrupt`] for invalid streams or if `out` is too small.
pub(crate) fn decode(data: &[u8], tables: Option<&[u8]>, color: Color, out: &mut [u8]) -> Result<Info> {
    let max = out.len();
    decode_with(data, tables, color, max, |size| Ok(&mut out[..size]))
}

/// Like [`decode`], but decodes into a scratch buffer sized from the frame
/// header, so a small stream in a large (corrupt) chunk allocates little.
///
/// # Arguments
///
/// * `max` - Largest decoded size accepted, in bytes.
/// * `f` - Called with the decoded samples and their size.
///
/// # Errors
///
/// As [`decode`], with `max` in place of the output buffer size, or the
/// error of `f`.
pub(crate) fn decode_scratch<R>(data: &[u8], tables: Option<&[u8]>, color: Color, max: usize, f: impl FnOnce(&[u8], Info) -> Result<R>) -> Result<R> {
    let data = with_tables(data, tables);
    let (mut dec, info) = headers(&data, color)?;
    let size = output_size(&dec, max)?;
    crate::scratch::with(size, |buf| {
        dec.decode_into(buf).map_err(decode_error)?;
        f(buf, info)
    })
}

/// Decodes into the slice `out` returns for the decoded size.
fn decode_with<'o>(data: &[u8], tables: Option<&[u8]>, color: Color, max: usize, out: impl FnOnce(usize) -> Result<&'o mut [u8]>) -> Result<Info> {
    let data = with_tables(data, tables);
    let (mut dec, info) = headers(&data, color)?;
    let size = output_size(&dec, max)?;
    dec.decode_into(out(size)?).map_err(decode_error)?;
    Ok(info)
}

fn decode_error(e: zune_jpeg::errors::DecodeErrors) -> Error {
    let msg = e.to_string();
    if msg.contains("precision") { Error::UnsupportedVariant(format!("JPEG: {msg}")) } else { Error::Corrupt(format!("JPEG: {msg}")) }
}

/// Reads the headers and sets the output colour space.
fn headers(data: &[u8], color: Color) -> Result<(JpegDecoder<ZCursor<&[u8]>>, Info)> {
    let mut dec = JpegDecoder::new_with_options(ZCursor::new(data), options(ColorSpace::RGB));
    dec.decode_headers().map_err(decode_error)?;
    let info = dec.info().ok_or_else(|| Error::Corrupt("JPEG without frame header".into()))?;
    let components = info.components as usize;
    if components != 1 && components != 3 {
        return Err(Error::UnsupportedVariant(format!("JPEG with {components} components")));
    }
    let input = dec.input_colorspace().unwrap_or(ColorSpace::YCbCr);
    let space = match (components, color) {
        (1, _) => ColorSpace::Luma,
        // Requesting the input colour space disables conversion.
        (_, Color::AsStored) => input,
        (_, Color::YcbcrToRgb) => ColorSpace::RGB,
    };
    dec.set_options(options(space));
    Ok((dec, Info { width: info.width as usize, height: info.height as usize, components }))
}

/// Decoded size, at most `max` bytes.
fn output_size(dec: &JpegDecoder<ZCursor<&[u8]>>, max: usize) -> Result<usize> {
    let size = dec.output_buffer_size().ok_or_else(|| Error::Corrupt("JPEG without frame header".into()))?;
    if size > max {
        return Err(Error::Corrupt(format!("JPEG decodes to {size} bytes, expected at most {max}")));
    }
    Ok(size)
}

/// Pixel count from the first SOF marker of a JPEG stream; `None` without
/// one or above 2^26 pixels (associated images are small; larger sizes come
/// from corrupt files).
pub(crate) fn frame_pixels(b: &[u8]) -> Option<usize> {
    let mut pos = 2;
    while pos + 9 < b.len() {
        if b[pos] != 0xFF {
            pos += 1;
            continue;
        }
        let marker = b[pos + 1];
        let len = u16::from_be_bytes([b[pos + 2], b[pos + 3]]) as usize;
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let h = u16::from_be_bytes([b[pos + 5], b[pos + 6]]) as usize;
            let w = u16::from_be_bytes([b[pos + 7], b[pos + 8]]) as usize;
            return (w > 0 && h > 0 && w * h <= 1 << 26).then_some(w * h);
        }
        pos += 2 + len;
    }
    None
}

/// Decodes a complete JPEG stream (an associated image) to RGB or gray.
///
/// # Errors
///
/// Returns [`Error::Corrupt`] if `src` is not a JPEG of at most 2^26 pixels.
pub(crate) fn decode_image(src: &[u8]) -> Result<crate::reader::NativeImage> {
    let pixels = frame_pixels(src).ok_or_else(|| Error::Corrupt("associated image is not a JPEG".into()))?;
    let mut out = vec![0u8; pixels * 3];
    let info = decode(src, None, Color::YcbcrToRgb, &mut out)?;
    out.truncate(info.width * info.height * info.components);
    Ok(crate::reader::NativeImage {
        width: info.width as u64,
        height: info.height as u64,
        samples_per_pixel: info.components as u8,
        pixel_type: crate::PixelType::U8,
        data: out,
    })
}

// --- Tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_tables_and_abbreviated_stream() {
        let tables = [0xFF, 0xD8, 0xFF, 0xDB, 0x00, 0x02, 0xFF, 0xD9];
        let image = [0xFF, 0xD8, 0xFF, 0xDA, 0xFF, 0xD9];
        assert_eq!(&*with_tables(&image, Some(&tables)), &[0xFF, 0xD8, 0xFF, 0xDB, 0x00, 0x02, 0xFF, 0xDA, 0xFF, 0xD9]);
        assert_eq!(&*with_tables(&image, None), &image);
    }
}

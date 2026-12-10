//! # ext
//!
//! Shortcuts for common tasks on top of [`ImageReader`]: whole planes,
//! thumbnails and choosing a level by resolution.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-12-10
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

use crate::{
    AssociatedKind, Error, ImageBuf, ImageReader, Layout, PixelBuf, PixelSliceMut, PixelType, PixelViewMut, Plane, Region, RegionRequest, Result,
};

/// Most memory [`ImageReaderExt::thumbnail`] holds for pixels at once: one
/// band of rows of the level it reads plus the thumbnail itself, 256 MiB.
/// The size of the level does not count.
pub const THUMBNAIL_MAX_BYTES: u64 = 256 << 20;

/// Target size of one band [`ImageReaderExt::thumbnail`] reads: as many
/// rows as fit (at least one row, or one row of tiles on a tiled level).
const THUMBNAIL_BAND_BYTES: u64 = 32 << 20;

/// Relative tolerance when comparing pixel sizes, for floating-point noise.
const RESOLUTION_EPS: f64 = 1e-6;

/// Largest relative difference between the aspect ratio of a stored
/// thumbnail and level 0 for [`ImageReaderExt::thumbnail`] to use it.
const THUMBNAIL_ASPECT_TOLERANCE: f64 = 0.01;

/// Shortcuts for common reads, implemented for every [`ImageReader`]
/// (including `Arc<dyn ImageReader>`); import the trait to use them.
///
/// ```no_run
/// use scopeio::{ImageReaderExt, Plane};
///
/// let reader = scopeio::open("slide.svs")?;
/// let thumb = reader.thumbnail(0, 512)?; // longer side 512 px
/// let (level, scale) = reader.level_for_resolution(0, 1000.0)?; // 1 µm per pixel
/// let plane = reader.read_plane(0, level, Plane::new(0, 0, 0))?;
/// # Ok::<(), scopeio::Error>(())
/// ```
pub trait ImageReaderExt: ImageReader {
    /// Reads a whole plane of `level`: channel `plane.c` with its colour
    /// samples (alpha dropped, as in every default read), at `plane.z` and
    /// `plane.t`, with default output.
    ///
    /// The whole level is decoded into memory; pick a small level of large
    /// slides, e.g. with [`ImageReaderExt::level_for_resolution`].
    ///
    /// # Errors
    ///
    /// Same as [`ImageReader::read_region`].
    fn read_plane(&self, series: usize, level: usize, plane: Plane) -> Result<ImageBuf> {
        let l = self.series_meta(series)?.level(level)?;
        self.read_region(&RegionRequest::region(0, 0, l.size_x, l.size_y).series(series).level(level).at_plane(plane))
    }

    /// An overview image of `series` (all channels, z 0, t 0, default
    /// output) whose longer side is `max_side` pixels.
    ///
    /// Reads the smallest level whose longer side is at least `max_side`
    /// (level 0 if none is) and shrinks it with a box (area) filter. The
    /// level is read in bands of rows (one row of tiles, or about 32 MiB),
    /// each added to the filter and dropped, so memory stays at about one
    /// band plus the thumbnail however large the level is: a 20000 x 20000
    /// RGB image without a pyramid works too, only slower than a file with
    /// a small level. An image smaller than `max_side` is returned at
    /// level 0 as it is, never enlarged. The thumbnail stored in the file
    /// ([`AssociatedKind::Thumbnail`]) is used instead if the file has a
    /// single series and the stored image is at least `max_side` pixels on
    /// its longer side, with the same number of output channels and pixel
    /// type as the series and an aspect ratio (width / height) within 1 %
    /// of level 0's; a stored thumbnail that is cropped or padded, or
    /// shows only part of the slide, is ignored.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OutOfRange`] if `max_side` is 0, `series` does not
    /// exist, or one band plus the thumbnail would need more than
    /// [`THUMBNAIL_MAX_BYTES`] (e.g. tiles thousands of rows high on a
    /// very wide level, or a huge `max_side`); otherwise the errors of
    /// [`ImageReader::read_region`].
    fn thumbnail(&self, series: usize, max_side: u64) -> Result<ImageBuf> {
        thumbnail(self, series, max_side, THUMBNAIL_MAX_BYTES, THUMBNAIL_BAND_BYTES)
    }

    /// The level to read for a target pixel size of `nm_per_px`
    /// nanometres, and the scale factor still to apply to it.
    ///
    /// The level is the coarsest one whose pixels are not larger than the
    /// target, so reaching the target needs shrinking, not enlarging. The
    /// factor is level pixel size / target: multiply the level's width and
    /// height by it (1.0 if a level matches; below 1.0 shrink; above 1.0
    /// only if the target is finer than level 0). Uses the physical pixel
    /// width (`physical_size.x_nm`, else `y_nm`) and each level's
    /// `downsample`.
    ///
    /// ```no_run
    /// use scopeio::ImageReaderExt;
    ///
    /// let reader = scopeio::open("slide.svs")?; // 250 nm/px, levels 1x, 4x, 16x
    /// assert_eq!(reader.level_for_resolution(0, 1000.0)?, (1, 1.0));
    /// assert_eq!(reader.level_for_resolution(0, 2000.0)?, (1, 0.5));
    /// # Ok::<(), scopeio::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::MissingMetadata`] if the series has no physical
    /// pixel size, [`Error::OutOfRange`] if `series` does not exist, has no
    /// levels, or `nm_per_px` is not a positive number.
    fn level_for_resolution(&self, series: usize, nm_per_px: f64) -> Result<(usize, f64)> {
        if !(nm_per_px.is_finite() && nm_per_px > 0.0) {
            return Err(Error::OutOfRange(format!("target pixel size {nm_per_px} nm")));
        }
        let meta = self.series_meta(series)?;
        // Same error kind as `SeriesMeta::level` for a missing level.
        let Some(first) = meta.levels.first() else {
            return Err(Error::OutOfRange(format!("series {series} has no levels")));
        };
        let base = [meta.physical_size.x_nm, meta.physical_size.y_nm]
            .into_iter()
            .flatten()
            .find(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| Error::MissingMetadata(format!("series {series} has no physical pixel size")))?;
        let size = |downsample: f64| base * if downsample.is_finite() && downsample > 0.0 { downsample } else { 1.0 };
        let mut best = (0, size(first.downsample));
        for (i, level) in meta.levels.iter().enumerate().skip(1) {
            let px = size(level.downsample);
            if px <= nm_per_px * (1.0 + RESOLUTION_EPS) && px > best.1 {
                best = (i, px);
            }
        }
        let scale = best.1 / nm_per_px;
        // A matching level gives exactly 1.0, not 0.9999999.
        Ok((best.0, if (scale - 1.0).abs() < RESOLUTION_EPS { 1.0 } else { scale }))
    }
}

impl<R: ImageReader + ?Sized> ImageReaderExt for R {}

/// [`ImageReaderExt::thumbnail`] with the memory cap and the band size as
/// parameters.
fn thumbnail<R: ImageReader + ?Sized>(reader: &R, series: usize, max_side: u64, max_bytes: u64, band_bytes: u64) -> Result<ImageBuf> {
    if max_side == 0 {
        return Err(Error::OutOfRange("thumbnail size 0".into()));
    }
    let meta = reader.series_meta(series)?;
    let longer = |w: u64, h: u64| w.max(h);
    // The smallest level still at least `max_side`; level 0 if none is.
    // Only saves work: any level could be streamed through the filter.
    let level = meta
        .levels
        .iter()
        .enumerate()
        .filter(|(_, l)| longer(l.size_x, l.size_y) >= max_side)
        .min_by_key(|(_, l)| longer(l.size_x, l.size_y))
        .map_or(0, |(i, _)| i);
    let l = meta.level(level)?;
    let req = RegionRequest::region(0, 0, l.size_x, l.size_y).series(series).level(level);
    let shape = reader.output_shape(&req)?;
    // The stored thumbnail's size, channels and pixel type are only known
    // once it is decoded: backends report associated images by kind
    // alone, and adding a size query to every backend is out of scope
    // here. So the checks that need no decoding (one series, a stored
    // thumbnail exists) come first, and the rest follow the decode. A
    // stored thumbnail that cannot be decoded falls back to the pyramid.
    if reader.series_count() == 1
        && reader.associated_images().contains(&AssociatedKind::Thumbnail)
        && let Ok(stored) = reader.read_associated(&AssociatedKind::Thumbnail, &req.output)
        && longer(stored.width, stored.height) >= max_side
        && stored.channels == shape.channels
        && stored.data.pixel_type() == shape.pixel_type
        && same_aspect((stored.width, stored.height), (meta.levels[0].size_x, meta.levels[0].size_y))
    {
        return shrink(stored, max_side);
    }
    let (nw, nh) = target_size(shape.width, shape.height, max_side);
    let pixel = shape.channels as u128 * shape.pixel_type.bytes() as u128;
    let row = shape.width as u128 * pixel;
    let out = nw as u128 * nh as u128 * pixel;
    if (nw, nh) == (shape.width, shape.height) {
        // Nothing to shrink: the level is the thumbnail.
        if out > max_bytes as u128 {
            return Err(Error::OutOfRange(format!("thumbnail of {nw}x{nh} px ({out} bytes) needs more than {max_bytes}")));
        }
        return reader.read_region(&req);
    }
    let fit = (band_bytes as u128 / row.max(1)).max(1);
    let rows = match l.tile {
        // Whole rows of tiles, so no tile is decoded twice.
        Some((_, th)) if th > 0 => th as u128 * (fit / th as u128).max(1),
        _ => fit,
    }
    .min(shape.height as u128);
    if rows * row + out > max_bytes as u128 {
        return Err(Error::OutOfRange(format!(
            "thumbnail of level {level} ({}x{} px) needs {} bytes for a band of {rows} rows plus {out} for the output, more than {max_bytes}",
            l.size_x,
            l.size_y,
            rows * row
        )));
    }
    let g = Geometry {
        w: shape.width as usize,
        h: shape.height as usize,
        c: shape.channels as usize,
        layout: shape.layout,
        nw: nw as usize,
        nh: nh as usize,
    };
    let rows = rows as usize;
    let data = match shape.pixel_type {
        PixelType::U8 => PixelBuf::U8(stream(reader, &req, &g, rows)?),
        PixelType::I8 => PixelBuf::I8(stream(reader, &req, &g, rows)?),
        PixelType::U16 => PixelBuf::U16(stream(reader, &req, &g, rows)?),
        PixelType::I16 => PixelBuf::I16(stream(reader, &req, &g, rows)?),
        PixelType::U32 => PixelBuf::U32(stream(reader, &req, &g, rows)?),
        PixelType::I32 => PixelBuf::I32(stream(reader, &req, &g, rows)?),
        PixelType::F32 => PixelBuf::F32(stream(reader, &req, &g, rows)?),
        PixelType::F64 => PixelBuf::F64(stream(reader, &req, &g, rows)?),
    };
    Ok(ImageBuf { data, width: nw, height: nh, channels: shape.channels, layout: shape.layout, color_order: req.output.color_order })
}

/// Reads the region of `req` (the whole level) in bands of `band_rows`
/// rows into one reused buffer and box-filters it to the size of `g`.
fn stream<T, R>(reader: &R, req: &RegionRequest, g: &Geometry, band_rows: usize) -> Result<Vec<T>>
where
    T: Sample,
    R: ImageReader + ?Sized,
    for<'a> &'a mut [T]: Into<PixelSliceMut<'a>>,
{
    let mut band = alloc::<T>(g.w * band_rows * g.c)?;
    let mut filter = BoxFilter::new(g)?;
    let mut band_req = req.clone();
    let mut y = 0;
    while y < g.h {
        let rows = band_rows.min(g.h - y);
        let len = g.w * rows * g.c;
        band_req.region = Region::new(0, y as u64, g.w as u64, rows as u64);
        reader.read_region_into(&band_req, PixelViewMut::contiguous(&mut band[..len], g.w as u64, rows as u64, g.c as u32, g.layout))?;
        filter.push(&band[..len], rows);
        y += rows;
    }
    Ok(filter.finish())
}

/// A zeroed buffer of `len` samples, or an error if it cannot be allocated.
fn alloc<T: Sample>(len: usize) -> Result<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(len).map_err(|_| Error::OutOfRange(format!("buffer of {len} samples cannot be allocated")))?;
    v.resize(len, T::default());
    Ok(v)
}

/// Whether images of size `a` and `b` (width, height) have aspect ratios
/// within [`THUMBNAIL_ASPECT_TOLERANCE`] of each other.
fn same_aspect(a: (u64, u64), b: (u64, u64)) -> bool {
    if a.1 == 0 || b.1 == 0 {
        return false;
    }
    let ratio = |(w, h): (u64, u64)| w as f64 / h as f64;
    (ratio(a) / ratio(b) - 1.0).abs() <= THUMBNAIL_ASPECT_TOLERANCE
}

/// Width and height scaled so the longer side is `max_side`, rounded, at
/// least 1; unchanged if the longer side is not larger.
fn target_size(w: u64, h: u64, max_side: u64) -> (u64, u64) {
    let longer = w.max(h);
    if longer <= max_side {
        return (w, h);
    }
    let scale = |v: u64| ((v as u128 * max_side as u128 + longer as u128 / 2) / longer as u128).max(1) as u64;
    (scale(w), scale(h))
}

/// Shrinks `img` with a box filter so its longer side is `max_side`;
/// unchanged if it is not larger.
fn shrink(img: ImageBuf, max_side: u64) -> Result<ImageBuf> {
    let (nw, nh) = target_size(img.width, img.height, max_side);
    if (nw, nh) == (img.width, img.height) {
        return Ok(img);
    }
    let g =
        Geometry { w: img.width as usize, h: img.height as usize, c: img.channels as usize, layout: img.layout, nw: nw as usize, nh: nh as usize };
    // The whole image as one band.
    fn whole<T: Sample>(src: &[T], g: &Geometry) -> Result<Vec<T>> {
        let mut filter = BoxFilter::new(g)?;
        filter.push(src, g.h);
        Ok(filter.finish())
    }
    macro_rules! each {
        ($($variant:ident),*) => {
            match &img.data {
                $(PixelBuf::$variant(v) => PixelBuf::$variant(whole(v, &g)?),)*
            }
        };
    }
    let data = each!(U8, I8, U16, I16, U32, I32, F32, F64);
    Ok(ImageBuf { data, width: nw, height: nh, channels: img.channels, layout: img.layout, color_order: img.color_order })
}

/// Source and target size of a box filter.
struct Geometry {
    w: usize,
    h: usize,
    c: usize,
    layout: Layout,
    nw: usize,
    nh: usize,
}

impl Geometry {
    fn index(&self, w: usize, h: usize, x: usize, y: usize, k: usize) -> usize {
        match self.layout {
            Layout::Hwc => (y * w + x) * self.c + k,
            Layout::Chw => k * w * h + y * w + x,
        }
    }
}

/// A sample that can be averaged.
trait Sample: Copy + Default {
    fn to_f64(self) -> f64;
    fn from_f64(v: f64) -> Self;
}

macro_rules! sample {
    (int: $($t:ty),*; float: $($f:ty),*) => {
        $(impl Sample for $t {
            fn to_f64(self) -> f64 {
                self as f64
            }
            fn from_f64(v: f64) -> Self {
                // `as` saturates; the mean of in-range values is in range.
                v.round() as $t
            }
        })*
        $(impl Sample for $f {
            fn to_f64(self) -> f64 {
                self as f64
            }
            fn from_f64(v: f64) -> Self {
                v as $f
            }
        })*
    };
}

sample!(int: u8, i8, u16, i16, u32, i32; float: f32, f64);

/// Source rows `start..end` of output row `o` of `n`, for `len` source rows
/// (or columns). The blocks of all `o` split the source into contiguous
/// runs, each source row in exactly one; they differ in size by at most
/// one. Needs `n <= len`.
fn block(o: usize, n: usize, len: usize) -> (usize, usize) {
    (o * len / n, ((o + 1) * len / n).max(o * len / n + 1))
}

/// Box filter fed with source rows from top to bottom, in bands of any
/// height: each output pixel is the mean of its source block. Holds one
/// output row of f64 sums and the output, never the source. Sums are
/// added in the same order whatever the bands, so the result does not
/// depend on how the source is split.
struct BoxFilter<'g, T> {
    g: &'g Geometry,
    /// Source columns of each output column.
    cols: Vec<(usize, usize)>,
    /// Sums of the output row in progress, `nw * c`.
    acc: Vec<f64>,
    out: Vec<T>,
    /// Next source row.
    y: usize,
    /// Output row in progress and its source rows.
    oy: usize,
    rows: (usize, usize),
}

impl<'g, T: Sample> BoxFilter<'g, T> {
    /// Needs `nw <= w`, `nh <= h`.
    fn new(g: &'g Geometry) -> Result<Self> {
        Ok(Self {
            g,
            cols: (0..g.nw).map(|o| block(o, g.nw, g.w)).collect(),
            acc: vec![0.0; g.nw * g.c],
            out: alloc(g.nw * g.nh * g.c)?,
            y: 0,
            oy: 0,
            rows: block(0, g.nh, g.h),
        })
    }

    /// Adds the next `rows` source rows: `band` holds them, `w` wide, in
    /// the layout of the geometry.
    fn push(&mut self, band: &[T], rows: usize) {
        let g = self.g;
        for r in 0..rows {
            for (ox, &(x0, x1)) in self.cols.iter().enumerate() {
                for x in x0..x1 {
                    for k in 0..g.c {
                        self.acc[ox * g.c + k] += band[g.index(g.w, rows, x, r, k)].to_f64();
                    }
                }
            }
            self.y += 1;
            if self.y == self.rows.1 {
                self.emit();
            }
        }
    }

    /// Writes the means of the finished output row and starts the next.
    fn emit(&mut self) {
        let g = self.g;
        let (y0, y1) = self.rows;
        for (ox, &(x0, x1)) in self.cols.iter().enumerate() {
            let n = ((x1 - x0) * (y1 - y0)) as f64;
            for k in 0..g.c {
                self.out[g.index(g.nw, g.nh, ox, self.oy, k)] = T::from_f64(self.acc[ox * g.c + k] / n);
            }
        }
        self.acc.fill(0.0);
        self.oy += 1;
        if self.oy < g.nh {
            self.rows = block(self.oy, g.nh, g.h);
        }
    }

    /// The output, once all source rows were pushed.
    fn finish(self) -> Vec<T> {
        debug_assert_eq!(self.oy, self.g.nh, "box filter fed {} of {} rows", self.y, self.g.h);
        self.out
    }
}

// --- Tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::Sink;
    use crate::reader::{Backend, NativeImage, Reader};
    use crate::{ColorOrder, FormatId, FormatInfo, LevelMeta, OriginalMeta, SeriesMeta};
    use std::sync::atomic::{AtomicU64, Ordering};

    static FAKE_FORMAT: FormatInfo = FormatInfo::new(FormatId::Bmp, "fake", "1");

    /// In-memory backend: u8 pixels computed from their position, levels
    /// and channels given by the test.
    struct Fake {
        series: Vec<SeriesMeta>,
        /// Height of the tallest region read.
        max_rows: AtomicU64,
        /// Size of the stored thumbnail, if any.
        thumb: Option<(u64, u64)>,
    }

    /// Sample `s` of channel `c` at (`x`, `y`) of `level`.
    fn value(level: u64, c: u64, s: u64, x: u64, y: u64) -> u8 {
        ((x * 7 + y * 13 + c * 31 + s * 57 + level * 3) % 251) as u8
    }

    impl Backend for Fake {
        fn format(&self) -> &'static FormatInfo {
            &FAKE_FORMAT
        }

        fn series(&self) -> &[SeriesMeta] {
            &self.series
        }

        fn original_metadata(&self, _series: usize) -> Result<OriginalMeta> {
            Ok(OriginalMeta::default())
        }

        fn associated_images(&self) -> &[AssociatedKind] {
            if self.thumb.is_some() { &[AssociatedKind::Thumbnail] } else { &[] }
        }

        /// The stored thumbnail: pixels of "level 9", so they differ from
        /// any level read.
        fn read_associated_native(&self, kind: &AssociatedKind) -> Result<NativeImage> {
            let (Some((w, h)), AssociatedKind::Thumbnail) = (self.thumb, kind) else {
                return Err(Error::OutOfRange(format!("no associated image {kind:?}")));
            };
            let spp = self.series[0].samples_per_pixel;
            let data = (0..h).flat_map(|y| (0..w).flat_map(move |x| (0..spp as u64).map(move |s| value(9, 0, s, x, y)))).collect();
            Ok(NativeImage { width: w, height: h, samples_per_pixel: spp, pixel_type: crate::PixelType::U8, data })
        }

        fn read_native(&self, series: usize, level: usize, plane: Plane, region: Region, sink: &mut Sink) -> Result<()> {
            self.max_rows.fetch_max(region.height, Ordering::Relaxed);
            let spp = self.series[series].samples_per_pixel as u64;
            let mut row = Vec::with_capacity((region.width * spp) as usize);
            for r in 0..region.height {
                row.clear();
                for x in region.x..region.x + region.width {
                    row.extend((0..spp).map(|s| value(level as u64, plane.c as u64, s, x, region.y + r)));
                }
                sink.put(r as usize, 0, &row);
            }
            Ok(())
        }
    }

    /// Width, height and tile size of a level.
    type LevelSpec = (u64, u64, Option<(u32, u32)>);

    /// One u8 series with `size_c` channels of `spp` samples and the given
    /// levels; downsample from the widths.
    fn fake(levels: &[LevelSpec], size_c: u32, spp: u8) -> Reader<Fake> {
        let base = levels.first().map_or(1, |l| l.0) as f64;
        let levels = levels
            .iter()
            .map(|&(size_x, size_y, tile)| {
                let mut l = LevelMeta::default();
                (l.size_x, l.size_y, l.tile, l.downsample) = (size_x, size_y, tile, base / size_x as f64);
                l
            })
            .collect();
        let mut meta = SeriesMeta::default();
        (meta.size_c, meta.size_z, meta.size_t, meta.pixel_type, meta.samples_per_pixel, meta.levels) = (size_c, 1, 1, PixelType::U8, spp, levels);
        meta.physical_size.x_nm = Some(250.0);
        Reader(Fake { series: vec![meta], max_rows: AtomicU64::new(0), thumb: None })
    }

    /// The whole-image box filter `BoxFilter` replaced, as a reference:
    /// mean of each output pixel's source block.
    fn reference_box_filter<T: Sample>(src: &[T], g: &Geometry) -> Vec<T> {
        let cols: Vec<(usize, usize)> = (0..g.nw).map(|o| block(o, g.nw, g.w)).collect();
        let mut out = vec![T::default(); g.nw * g.nh * g.c];
        let mut acc = vec![0f64; g.nw * g.c];
        for oy in 0..g.nh {
            let (y0, y1) = block(oy, g.nh, g.h);
            acc.fill(0.0);
            for y in y0..y1 {
                for (ox, &(x0, x1)) in cols.iter().enumerate() {
                    for x in x0..x1 {
                        for k in 0..g.c {
                            acc[ox * g.c + k] += src[g.index(g.w, g.h, x, y, k)].to_f64();
                        }
                    }
                }
            }
            for (ox, &(x0, x1)) in cols.iter().enumerate() {
                let n = ((x1 - x0) * (y1 - y0)) as f64;
                for k in 0..g.c {
                    out[g.index(g.nw, g.nh, ox, oy, k)] = T::from_f64(acc[ox * g.c + k] / n);
                }
            }
        }
        out
    }

    /// `src` (whole image in the geometry's layout) fed to `BoxFilter` in
    /// bands of `band` rows.
    fn banded<T: Sample>(src: &[T], g: &Geometry, band: usize) -> Vec<T> {
        let mut filter = BoxFilter::new(g).unwrap();
        let mut y = 0;
        while y < g.h {
            let rows = band.min(g.h - y);
            // Copy the band out in the same layout, `rows` high.
            let part: Vec<T> = match g.layout {
                Layout::Hwc => src[y * g.w * g.c..(y + rows) * g.w * g.c].to_vec(),
                Layout::Chw => (0..g.c).flat_map(|k| src[k * g.w * g.h + y * g.w..][..rows * g.w].iter().copied()).collect(),
            };
            filter.push(&part, rows);
            y += rows;
        }
        filter.finish()
    }

    fn image(data: PixelBuf, width: u64, height: u64, channels: u32, layout: Layout) -> ImageBuf {
        ImageBuf { data, width, height, channels, layout, color_order: ColorOrder::Rgb }
    }

    #[test]
    fn box_filter_averages_blocks_in_both_layouts() {
        // 4 x 2 pixels, 2 channels: channel 0 = x + 10 y, channel 1 = 100.
        let hwc: Vec<u16> = (0..2).flat_map(|y| (0..4).flat_map(move |x| [x + 10 * y, 100])).collect();
        let small = shrink(image(PixelBuf::U16(hwc), 4, 2, 2, Layout::Hwc), 2).unwrap();
        assert_eq!((small.width, small.height), (2, 1));
        // Block x 0..2, y 0..2: (0 + 1 + 10 + 11) / 4 = 5.5 -> 6.
        assert_eq!(small.data.as_u16().unwrap(), [6, 100, 8, 100]);
        let chw: Vec<f32> =
            (0..2).flat_map(|k| (0..2).flat_map(move |y| (0..4).map(move |x| if k == 0 { (x + 10 * y) as f32 } else { 100.0 }))).collect();
        let small = shrink(image(PixelBuf::F32(chw), 4, 2, 2, Layout::Chw), 2).unwrap();
        assert_eq!(small.data.as_f32().unwrap(), [5.5, 7.5, 100.0, 100.0]);
    }

    #[test]
    fn shrink_keeps_aspect_and_never_enlarges() {
        let img = image(PixelBuf::U8(vec![7; 300 * 100]), 300, 100, 1, Layout::Hwc);
        let small = shrink(img.clone(), 30).unwrap();
        assert_eq!((small.width, small.height), (30, 10));
        assert!(small.data.as_u8().unwrap().iter().all(|&v| v == 7));
        assert_eq!(shrink(img.clone(), 300).unwrap(), img);
        assert_eq!(shrink(img.clone(), 1000).unwrap(), img);
        let thin = shrink(image(PixelBuf::U8(vec![0; 1000]), 1000, 1, 1, Layout::Hwc), 10).unwrap();
        assert_eq!((thin.width, thin.height), (10, 1));
    }

    #[test]
    fn thumbnail_cap_covers_band_and_output() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tiff/u8_le.tif");
        let Ok(reader) = crate::open(path) else { return };
        // 13 x 7 u8 in one band of 91 bytes, 4 x 2 output = 8 bytes.
        assert!(matches!(thumbnail(reader.as_ref(), 0, 4, 98, THUMBNAIL_BAND_BYTES), Err(Error::OutOfRange(_))));
        assert_eq!(thumbnail(reader.as_ref(), 0, 4, 99, THUMBNAIL_BAND_BYTES).unwrap().width, 4);
    }

    #[test]
    fn banded_box_filter_matches_whole_image_filter() {
        // 37 x 23 -> 10 x 6: neither size divides, blocks of 3 and 4.
        let (w, h, c) = (37, 23, 3);
        for layout in [Layout::Hwc, Layout::Chw] {
            let g = Geometry { w, h, c, layout, nw: 10, nh: 6 };
            let u8s: Vec<u8> = (0..w * h * c).map(|i| (i * 7919 % 251) as u8).collect();
            let f32s: Vec<f32> = (0..w * h * c).map(|i| (i * 7919 % 1009) as f32 / 7.0).collect();
            let (want_u8, want_f32) = (reference_box_filter(&u8s, &g), reference_box_filter(&f32s, &g));
            // Bands of 1, 4 (crossing block borders) and all rows.
            for band in [1, 4, 5, h] {
                assert_eq!(banded(&u8s, &g, band), want_u8, "{layout:?} band {band}");
                assert_eq!(banded(&f32s, &g, band), want_f32, "{layout:?} band {band}");
            }
        }
    }

    #[test]
    fn streamed_thumbnail_matches_whole_level_shrink() {
        // thumbnail() reads with default output (Hwc); Chw banding is
        // covered by banded_box_filter_matches_whole_image_filter.
        // 2 channels of RGB: 6 output channels, tiles 16 x 5.
        let r = fake(&[(101, 47, Some((16, 5)))], 2, 3);
        let want = shrink(r.read_region(&RegionRequest::region(0, 0, 101, 47)).unwrap(), 20).unwrap();
        assert_eq!((want.width, want.height, want.channels), (20, 9, 6));
        r.0.max_rows.store(0, Ordering::Relaxed);
        // Room for 7 rows of 101 x 6 bytes: one row of tiles (5) per band.
        assert_eq!(thumbnail(&r, 0, 20, u64::MAX, 7 * 101 * 6).unwrap(), want);
        assert_eq!(r.0.max_rows.load(Ordering::Relaxed), 5);
        // Less room than one row of tiles: still one row of tiles.
        r.0.max_rows.store(0, Ordering::Relaxed);
        assert_eq!(thumbnail(&r, 0, 20, u64::MAX, 1).unwrap(), want);
        assert_eq!(r.0.max_rows.load(Ordering::Relaxed), 5);
        // Untiled: as many rows as fit, here 3.
        let r = fake(&[(101, 47, None)], 1, 1);
        let want = shrink(r.read_region(&RegionRequest::region(0, 0, 101, 47)).unwrap(), 20).unwrap();
        r.0.max_rows.store(0, Ordering::Relaxed);
        assert_eq!(thumbnail(&r, 0, 20, u64::MAX, 3 * 101 + 50).unwrap(), want);
        assert_eq!(r.0.max_rows.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn level_above_the_old_cap_gets_a_thumbnail() {
        // 400 x 300 RGB = 360000 bytes, no pyramid. The old whole-level
        // read refused it with a cap of 100000; bands of 8 rows (9600
        // bytes) plus the 32 x 24 output fit.
        let r = fake(&[(400, 300, None)], 1, 3);
        let thumb = thumbnail(&r, 0, 32, 100_000, 8 * 400 * 3).unwrap();
        assert_eq!((thumb.width, thumb.height, thumb.channels), (32, 24, 3));
        assert_eq!(r.0.max_rows.load(Ordering::Relaxed), 8);
        // The cap still applies to band plus output.
        assert!(matches!(thumbnail(&r, 0, 32, 9600 + 32 * 24 * 3 - 1, 8 * 400 * 3), Err(Error::OutOfRange(_))));
        assert!(thumbnail(&r, 0, 32, 9600 + 32 * 24 * 3, 8 * 400 * 3).is_ok());
    }

    #[test]
    fn level_for_resolution_picks_coarsest_sufficient_level() {
        let r = fake(&[(1000, 800, None), (250, 200, None), (63, 50, None)], 1, 1);
        assert_eq!(r.level_for_resolution(0, 1000.0).unwrap(), (1, 1.0));
        assert_eq!(r.level_for_resolution(0, 2000.0).unwrap(), (1, 0.5));
        assert_eq!(r.level_for_resolution(0, 100.0).unwrap(), (0, 2.5));
    }

    #[test]
    fn level_for_resolution_fails_without_levels() {
        let r = fake(&[], 1, 1);
        let err = r.level_for_resolution(0, 1000.0).unwrap_err();
        assert!(matches!(&err, Error::OutOfRange(m) if m.contains("no levels")), "{err}");
    }

    #[test]
    fn stored_thumbnail_is_used_only_with_matching_aspect() {
        // Level 0 is 400 x 300 (4:3), no pyramid.
        let with_thumb = |thumb| {
            let mut r = fake(&[(400, 300, None)], 1, 3);
            r.0.thumb = Some(thumb);
            r
        };
        let plain = thumbnail(&fake(&[(400, 300, None)], 1, 3), 0, 64, u64::MAX, THUMBNAIL_BAND_BYTES).unwrap();
        for (thumb, used) in
            [((200, 150), true), ((200, 151), true), ((200, 149), true), ((200, 153), false), ((200, 100), false), ((300, 300), false)]
        {
            let r = with_thumb(thumb);
            let got = thumbnail(&r, 0, 64, u64::MAX, THUMBNAIL_BAND_BYTES).unwrap();
            let stored = r.read_associated(&AssociatedKind::Thumbnail, &Default::default()).unwrap();
            if used {
                assert_eq!(got, shrink(stored, 64).unwrap(), "{thumb:?} should be used");
            } else {
                assert_eq!(got, plain, "{thumb:?} should be ignored");
            }
        }
        assert!(same_aspect((400, 300), (4, 3)) && !same_aspect((1, 0), (1, 1)) && !same_aspect((1, 1), (1, 0)));
    }
}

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

use crate::{AssociatedKind, Error, ImageBuf, ImageReader, Layout, PixelBuf, Plane, RegionRequest, Result};

/// Largest level [`ImageReaderExt::thumbnail`] decodes: 256 MiB of output
/// samples.
pub const THUMBNAIL_MAX_BYTES: u64 = 256 << 20;

/// Relative tolerance when comparing pixel sizes, for floating-point noise.
const RESOLUTION_EPS: f64 = 1e-6;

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
    /// whole and shrinks it with a box (area) filter. An image smaller than
    /// `max_side` is returned at level 0 as it is, never enlarged. The
    /// thumbnail stored in the file ([`AssociatedKind::Thumbnail`]) is used
    /// instead if the file has a single series and the stored image is at
    /// least `max_side` pixels on its longer side, with the same number
    /// of output channels and pixel type as the series.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OutOfRange`] if `max_side` is 0, `series` does not
    /// exist, or the chosen level would decode to more than
    /// [`THUMBNAIL_MAX_BYTES`] (a file without a small enough pyramid
    /// level); otherwise the errors of [`ImageReader::read_region`].
    fn thumbnail(&self, series: usize, max_side: u64) -> Result<ImageBuf> {
        thumbnail(self, series, max_side, THUMBNAIL_MAX_BYTES)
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

/// [`ImageReaderExt::thumbnail`] with the memory cap as a parameter.
fn thumbnail<R: ImageReader + ?Sized>(reader: &R, series: usize, max_side: u64, max_bytes: u64) -> Result<ImageBuf> {
    if max_side == 0 {
        return Err(Error::OutOfRange("thumbnail size 0".into()));
    }
    let meta = reader.series_meta(series)?;
    let longer = |w: u64, h: u64| w.max(h);
    // The smallest level still at least `max_side`; level 0 if none is.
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
    // A stored thumbnail that cannot be decoded falls back to the pyramid.
    if reader.series_count() == 1
        && reader.associated_images().contains(&AssociatedKind::Thumbnail)
        && let Ok(stored) = reader.read_associated(&AssociatedKind::Thumbnail, &req.output)
        && longer(stored.width, stored.height) >= max_side
        && stored.channels == shape.channels
        && stored.data.pixel_type() == shape.pixel_type
    {
        return Ok(shrink(stored, max_side));
    }
    let bytes = shape.width as u128 * shape.height as u128 * shape.channels as u128 * shape.pixel_type.bytes() as u128;
    if bytes > max_bytes as u128 {
        return Err(Error::OutOfRange(format!(
            "thumbnail needs level {level} of {}x{} px ({bytes} bytes), more than {max_bytes}",
            l.size_x, l.size_y
        )));
    }
    Ok(shrink(reader.read_region(&req)?, max_side))
}

/// Shrinks `img` with a box filter so its longer side is `max_side`;
/// unchanged if it is not larger.
fn shrink(img: ImageBuf, max_side: u64) -> ImageBuf {
    let (w, h) = (img.width, img.height);
    let longer = w.max(h);
    if longer <= max_side {
        return img;
    }
    let scale = |v: u64| ((v as u128 * max_side as u128 + longer as u128 / 2) / longer as u128).max(1) as u64;
    let g = Geometry { w: w as usize, h: h as usize, c: img.channels as usize, layout: img.layout, nw: scale(w) as usize, nh: scale(h) as usize };
    macro_rules! each {
        ($($variant:ident),*) => {
            match &img.data {
                $(PixelBuf::$variant(v) => PixelBuf::$variant(box_filter(v, &g)),)*
            }
        };
    }
    let data = each!(U8, I8, U16, I16, U32, I32, F32, F64);
    ImageBuf { data, width: g.nw as u64, height: g.nh as u64, channels: img.channels, layout: img.layout, color_order: img.color_order }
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

/// Mean of each output pixel's source block. Source pixels are split into
/// `nw` x `nh` contiguous blocks, each pixel in exactly one; blocks differ
/// in size by at most one pixel per axis. Needs `nw <= w`, `nh <= h`.
fn box_filter<T: Sample>(src: &[T], g: &Geometry) -> Vec<T> {
    let block = |o: usize, n: usize, len: usize| (o * len / n, ((o + 1) * len / n).max(o * len / n + 1));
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

// --- Tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::Sink;
    use crate::reader::{Backend, Reader};
    use crate::{ColorOrder, FormatId, FormatInfo, LevelMeta, OriginalMeta, PixelType, Region, SeriesMeta};

    static FAKE_FORMAT: FormatInfo = FormatInfo::new(FormatId::Bmp, "fake", "1");

    /// In-memory backend: u8 pixels computed from their position, levels
    /// and channels given by the test.
    struct Fake {
        series: Vec<SeriesMeta>,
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

        fn read_native(&self, series: usize, level: usize, plane: Plane, region: Region, sink: &mut Sink) -> Result<()> {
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
        Reader(Fake { series: vec![meta] })
    }

    fn image(data: PixelBuf, width: u64, height: u64, channels: u32, layout: Layout) -> ImageBuf {
        ImageBuf { data, width, height, channels, layout, color_order: ColorOrder::Rgb }
    }

    #[test]
    fn box_filter_averages_blocks_in_both_layouts() {
        // 4 x 2 pixels, 2 channels: channel 0 = x + 10 y, channel 1 = 100.
        let hwc: Vec<u16> = (0..2).flat_map(|y| (0..4).flat_map(move |x| [x + 10 * y, 100])).collect();
        let small = shrink(image(PixelBuf::U16(hwc), 4, 2, 2, Layout::Hwc), 2);
        assert_eq!((small.width, small.height), (2, 1));
        // Block x 0..2, y 0..2: (0 + 1 + 10 + 11) / 4 = 5.5 -> 6.
        assert_eq!(small.data.as_u16().unwrap(), [6, 100, 8, 100]);
        let chw: Vec<f32> =
            (0..2).flat_map(|k| (0..2).flat_map(move |y| (0..4).map(move |x| if k == 0 { (x + 10 * y) as f32 } else { 100.0 }))).collect();
        let small = shrink(image(PixelBuf::F32(chw), 4, 2, 2, Layout::Chw), 2);
        assert_eq!(small.data.as_f32().unwrap(), [5.5, 7.5, 100.0, 100.0]);
    }

    #[test]
    fn shrink_keeps_aspect_and_never_enlarges() {
        let img = image(PixelBuf::U8(vec![7; 300 * 100]), 300, 100, 1, Layout::Hwc);
        let small = shrink(img.clone(), 30);
        assert_eq!((small.width, small.height), (30, 10));
        assert!(small.data.as_u8().unwrap().iter().all(|&v| v == 7));
        assert_eq!(shrink(img.clone(), 300), img);
        assert_eq!(shrink(img.clone(), 1000), img);
        let thin = shrink(image(PixelBuf::U8(vec![0; 1000]), 1000, 1, 1, Layout::Hwc), 10);
        assert_eq!((thin.width, thin.height), (10, 1));
    }

    #[test]
    fn thumbnail_refuses_levels_above_the_cap() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/tiff/u8_le.tif");
        let Ok(reader) = crate::open(path) else { return };
        // 13 x 7 u8 = 91 bytes.
        assert!(matches!(thumbnail(reader.as_ref(), 0, 4, 90), Err(Error::OutOfRange(_))));
        assert_eq!(thumbnail(reader.as_ref(), 0, 4, 91).unwrap().width, 4);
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
}

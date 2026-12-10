//! # region
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-10-24
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

use crate::LevelMeta;

/// Tolerance for floating-point noise when converting between levels, so
/// that e.g. 1000 / 2.0000000001 still rounds to 500, not 499 / 501.
const LEVEL_EPS: f64 = 1e-6;

/// Rectangular pixel region within one plane.
///
/// In a [`RegionRequest`](crate::RegionRequest), coordinates and size are
/// in pixels of the **requested level**, not of level 0: at a level with
/// downsample 4, `Region::new(0, 0, 256, 256)` covers 1024 x 1024 pixels of
/// level 0. (OpenSlide's `read_region` takes the origin in level-0
/// coordinates instead.) [`Region::from_level0`] and [`Region::to_level0`]
/// convert between the two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Region {
    pub x: u64,
    pub y: u64,
    pub width: u64,
    pub height: u64,
}

impl Region {
    /// Creates a region from its top-left corner and size.
    pub fn new(x: u64, y: u64, width: u64, height: u64) -> Self {
        Self { x, y, width, height }
    }

    /// Converts a region in level-0 pixels to pixels of `level`, using its
    /// [`downsample`](LevelMeta::downsample) and rounding outward, so the
    /// result covers the whole original area. Clipped to the level's size.
    ///
    /// ```
    /// # use scopeio::{LevelMeta, Region};
    /// # let mut level = LevelMeta::default();
    /// # (level.size_x, level.size_y, level.downsample) = (500, 400, 4.0);
    /// // `level` has downsample 4.
    /// assert_eq!(Region::from_level0(Region::new(10, 20, 100, 100), &level), Region::new(2, 5, 26, 25));
    /// ```
    ///
    /// A region entirely outside the level clips to zero width or height
    /// (its origin moves to the level's edge). [`ImageReader::read_region`]
    /// rejects such a region with [`Error::OutOfRange`], so check for it
    /// before reading:
    ///
    /// ```
    /// # use scopeio::{LevelMeta, Region};
    /// # let mut level = LevelMeta::default();
    /// # (level.size_x, level.size_y, level.downsample) = (500, 400, 4.0);
    /// // Level 0 is 2000 x 1600 pixels; this region lies beyond it.
    /// let r = Region::from_level0(Region::new(5000, 0, 100, 100), &level);
    /// if r.width == 0 || r.height == 0 {
    ///     // Nothing of the level to read.
    /// }
    /// assert_eq!(r, Region::new(500, 0, 0, 25));
    /// ```
    ///
    /// [`ImageReader::read_region`]: crate::ImageReader::read_region
    /// [`Error::OutOfRange`]: crate::Error::OutOfRange
    pub fn from_level0(region: Region, level: &LevelMeta) -> Region {
        let ds = factor(level);
        let (x0, x1) = outward(region.x, region.width, 1.0 / ds);
        let (y0, y1) = outward(region.y, region.height, 1.0 / ds);
        let (x0, y0) = (x0.min(level.size_x), y0.min(level.size_y));
        Region::new(x0, y0, x1.min(level.size_x) - x0, y1.min(level.size_y) - y0)
    }

    /// Converts a region in pixels of `level` to level-0 pixels, using its
    /// [`downsample`](LevelMeta::downsample) and rounding outward, so the
    /// result covers the whole original area.
    ///
    /// ```
    /// # use scopeio::{LevelMeta, Region};
    /// # let mut level = LevelMeta::default();
    /// # (level.size_x, level.size_y, level.downsample) = (500, 400, 4.0);
    /// // `level` has downsample 4.
    /// assert_eq!(Region::new(2, 5, 26, 25).to_level0(&level), Region::new(8, 20, 104, 100));
    /// ```
    pub fn to_level0(&self, level: &LevelMeta) -> Region {
        let ds = factor(level);
        let (x0, x1) = outward(self.x, self.width, ds);
        let (y0, y1) = outward(self.y, self.height, ds);
        Region::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// Returns `true` if the region is not empty and lies within an image
    /// of `width` x `height` pixels.
    pub fn fits(&self, width: u64, height: u64) -> bool {
        let fits = |pos: u64, len: u64, max: u64| len > 0 && pos.checked_add(len).is_some_and(|end| end <= max);
        fits(self.x, self.width, width) && fits(self.y, self.height, height)
    }
}

/// Downsample of `level`, 1.0 if it is not a positive finite number.
fn factor(level: &LevelMeta) -> f64 {
    if level.downsample.is_finite() && level.downsample > 0.0 { level.downsample } else { 1.0 }
}

/// Start and end of `pos..pos + len` scaled by `scale`, rounded outward.
fn outward(pos: u64, len: u64, scale: f64) -> (u64, u64) {
    let start = (pos as f64 * scale + LEVEL_EPS).floor();
    let end = ((pos as f64 + len as f64) * scale - LEVEL_EPS).ceil();
    // `as` saturates; end >= start since scale > 0.
    let (start, end) = (start.max(0.0) as u64, end.max(0.0) as u64);
    (start, end.max(start))
}

// --- Tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn level(size_x: u64, size_y: u64, downsample: f64) -> LevelMeta {
        let mut l = LevelMeta::default();
        (l.size_x, l.size_y, l.downsample) = (size_x, size_y, downsample);
        l
    }

    #[test]
    fn conversions_round_outward() {
        let l = level(500, 400, 4.0);
        // Level 0 x 10..110 -> 2.5..27.5 -> 2..28.
        assert_eq!(Region::from_level0(Region::new(10, 20, 100, 100), &l), Region::new(2, 5, 26, 25));
        assert_eq!(Region::new(2, 5, 26, 25).to_level0(&l), Region::new(8, 20, 104, 100));
        // Exact multiples stay exact despite floating-point noise.
        let noisy = level(500, 500, 1001.0 / 500.5);
        assert_eq!(Region::from_level0(Region::new(0, 0, 1000, 1000), &noisy), Region::new(0, 0, 500, 500));
        assert_eq!(Region::new(0, 0, 500, 500).to_level0(&noisy), Region::new(0, 0, 1000, 1000));
    }

    #[test]
    fn from_level0_clips_to_the_level() {
        let l = level(100, 50, 2.0);
        assert_eq!(Region::from_level0(Region::new(150, 90, 100, 100), &l), Region::new(75, 45, 25, 5));
        assert_eq!(Region::from_level0(Region::new(500, 500, 10, 10), &l), Region::new(100, 50, 0, 0));
        // An unusable downsample counts as 1.
        assert_eq!(Region::from_level0(Region::new(1, 2, 3, 4), &level(100, 100, 0.0)), Region::new(1, 2, 3, 4));
    }
}

//! # request
//!
//! Read requests and output specification.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-10-24
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

use crate::{Plane, Region};

/// Channels and samples a read returns.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum ChannelSelect {
    /// Every channel of the series, each with all its samples, stacked in
    /// channel order: an RGB image gives 3 output channels, a 4-channel
    /// fluorescence image 4. The default.
    #[default]
    All,
    /// One channel as stored: gray, or a colour image with all its samples.
    Channel(u32),
    /// One sample of a colour channel as a gray image (e.g. only green),
    /// sample 0 being red.
    Sample { channel: u32, sample: u8 },
    /// Several channels stacked into one multi-channel output, e.g. a CHW
    /// tensor [3, H, W] from c = 0, 1, 2. A colour channel contributes all
    /// its samples.
    Channels(Vec<u32>),
    /// Selected samples of one colour channel, one output channel each, in
    /// the given order (stored order: 0 red, 1 green, 2 blue, 3 alpha;
    /// `ColorOrder` does not apply). Each native tile is decoded once, e.g.
    /// `samples: vec![0, 2]` with `Layout::Chw` gives a [2, H, W] red and
    /// blue tensor. 1 to 4 samples.
    Samples { channel: u32, samples: Vec<u8> },
}

/// Memory layout of output buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Layout {
    /// Height x width x channels, interleaved (OpenCV, kornia-rs, image).
    #[default]
    Hwc,
    /// Channels x height x width, planar (torch, ndarray).
    Chw,
}

/// Order of colour samples in the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorOrder {
    #[default]
    Rgb,
    /// For OpenCV.
    Bgr,
}

/// Element type of the output.
///
/// The f32 types convert in the same pass as the read, so no native buffer
/// is allocated. Signed integers: `F32Normalized` and `F32SignificantBits`
/// divide by the positive maximum (int8 -128 -> -1.008, 127 -> 1.0);
/// `F32NormalizedShifted` shifts by the type's minimum first, like ImageJ
/// (int8 -128 -> 0.0, 127 -> 1.0).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub enum OutputType {
    /// The stored type, lossless.
    #[default]
    Native,
    /// The value as f32, not scaled.
    F32,
    /// The value divided by the maximum of the stored integer type (0..1
    /// for unsigned data); float data unchanged.
    F32Normalized,
    /// Linear rescale of [min, max] to 0..1, clamped.
    F32Range { min: f32, max: f32 },
    /// `value * scale + offset`, not clamped.
    F32Scaled { scale: f32, offset: f32 },
    /// The value divided by the maximum of the series' significant bits
    /// (`SeriesMeta::significant_bits`, else the type's bits): 12-bit data
    /// in u16 becomes 0..1. Float data unchanged.
    F32SignificantBits,
    /// `(value - type min) / (type max - type min)`: 0..1 for unsigned and
    /// signed integers alike. Float data unchanged.
    F32NormalizedShifted,
}

/// How output buffers are laid out and typed.
///
/// Set the fields directly or chain the setters:
///
/// ```
/// use scopeio::{Layout, OutputSpec, OutputType};
///
/// let spec = OutputSpec::default().chw().f32_normalized();
/// assert_eq!((spec.layout, spec.dtype), (Layout::Chw, OutputType::F32Normalized));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct OutputSpec {
    pub layout: Layout,
    pub color_order: ColorOrder,
    pub dtype: OutputType,
    /// Keep the alpha sample of RGBA images; dropped by default.
    pub keep_alpha: bool,
}

impl OutputSpec {
    /// Sets the memory layout.
    #[must_use]
    pub fn layout(mut self, layout: Layout) -> Self {
        self.layout = layout;
        self
    }

    /// Height x width x channels, interleaved ([`Layout::Hwc`], the default).
    #[must_use]
    pub fn hwc(self) -> Self {
        self.layout(Layout::Hwc)
    }

    /// Channels x height x width, planar ([`Layout::Chw`]).
    #[must_use]
    pub fn chw(self) -> Self {
        self.layout(Layout::Chw)
    }

    /// Sets the order of colour samples.
    #[must_use]
    pub fn color_order(mut self, color_order: ColorOrder) -> Self {
        self.color_order = color_order;
        self
    }

    /// Colour samples in B, G, R order, for OpenCV ([`ColorOrder::Bgr`]).
    #[must_use]
    pub fn bgr(self) -> Self {
        self.color_order(ColorOrder::Bgr)
    }

    /// Sets the element type.
    #[must_use]
    pub fn dtype(mut self, dtype: OutputType) -> Self {
        self.dtype = dtype;
        self
    }

    /// The value as f32, not scaled ([`OutputType::F32`]).
    #[must_use]
    pub fn f32(self) -> Self {
        self.dtype(OutputType::F32)
    }

    /// f32 divided by the maximum of the stored type
    /// ([`OutputType::F32Normalized`]).
    #[must_use]
    pub fn f32_normalized(self) -> Self {
        self.dtype(OutputType::F32Normalized)
    }

    /// Keeps (`true`) or drops (`false`, the default) the alpha sample of
    /// RGBA images.
    #[must_use]
    pub fn keep_alpha(mut self, keep: bool) -> Self {
        self.keep_alpha = keep;
        self
    }
}

/// Setters shared by [`RegionRequest`] and [`TileRequest`].
macro_rules! request_setters {
    () => {
        /// Sets the series index.
        #[must_use]
        pub fn series(mut self, series: usize) -> Self {
            self.series = series;
            self
        }

        /// Sets the resolution level (0 is full resolution). A region is
        /// in pixels of this level.
        #[must_use]
        pub fn level(mut self, level: usize) -> Self {
            self.level = level;
            self
        }

        /// Sets the z-slice.
        #[must_use]
        pub fn z(mut self, z: u32) -> Self {
            self.z = z;
            self
        }

        /// Sets the time point.
        #[must_use]
        pub fn t(mut self, t: u32) -> Self {
            self.t = t;
            self
        }

        /// Sets z and t from `plane`. Leaves the channel selection alone:
        /// `plane.c` is ignored, so the call order relative to
        /// [`all_channels`](Self::all_channels), [`channel`](Self::channel)
        /// and the like does not matter. Use [`at_plane`](Self::at_plane)
        /// to read channel `plane.c` alone.
        #[must_use]
        pub fn plane(mut self, plane: Plane) -> Self {
            (self.z, self.t) = (plane.z, plane.t);
            self
        }

        /// Sets z and t from `plane` and selects its channel `plane.c`
        /// alone ([`ChannelSelect::Channel`]), replacing any earlier channel
        /// selection: exactly the plane `plane` addresses.
        #[must_use]
        pub fn at_plane(mut self, plane: Plane) -> Self {
            (self.z, self.t, self.channels) = (plane.z, plane.t, ChannelSelect::Channel(plane.c));
            self
        }

        /// Selects one channel with all its samples
        /// ([`ChannelSelect::Channel`]).
        #[must_use]
        pub fn channel(mut self, c: u32) -> Self {
            self.channels = ChannelSelect::Channel(c);
            self
        }

        /// Stacks several channels in the given order
        /// ([`ChannelSelect::Channels`]).
        #[must_use]
        pub fn channels(mut self, channels: impl IntoIterator<Item = u32>) -> Self {
            self.channels = ChannelSelect::Channels(channels.into_iter().collect());
            self
        }

        /// Selects samples of one colour channel, in the given order (0 red,
        /// 1 green, 2 blue, 3 alpha; [`ChannelSelect::Samples`]).
        #[must_use]
        pub fn samples(mut self, channel: u32, samples: impl IntoIterator<Item = u8>) -> Self {
            self.channels = ChannelSelect::Samples { channel, samples: samples.into_iter().collect() };
            self
        }

        /// Selects every channel ([`ChannelSelect::All`], the default).
        #[must_use]
        pub fn all_channels(mut self) -> Self {
            self.channels = ChannelSelect::All;
            self
        }

        /// Replaces the whole output specification.
        #[must_use]
        pub fn output(mut self, output: OutputSpec) -> Self {
            self.output = output;
            self
        }

        /// See [`OutputSpec::layout`].
        #[must_use]
        pub fn layout(mut self, layout: Layout) -> Self {
            self.output = self.output.layout(layout);
            self
        }

        /// See [`OutputSpec::hwc`].
        #[must_use]
        pub fn hwc(self) -> Self {
            self.layout(Layout::Hwc)
        }

        /// See [`OutputSpec::chw`].
        #[must_use]
        pub fn chw(self) -> Self {
            self.layout(Layout::Chw)
        }

        /// See [`OutputSpec::color_order`].
        #[must_use]
        pub fn color_order(mut self, color_order: ColorOrder) -> Self {
            self.output = self.output.color_order(color_order);
            self
        }

        /// See [`OutputSpec::bgr`].
        #[must_use]
        pub fn bgr(self) -> Self {
            self.color_order(ColorOrder::Bgr)
        }

        /// See [`OutputSpec::dtype`].
        #[must_use]
        pub fn dtype(mut self, dtype: OutputType) -> Self {
            self.output = self.output.dtype(dtype);
            self
        }

        /// See [`OutputSpec::f32`].
        #[must_use]
        pub fn f32(self) -> Self {
            self.dtype(OutputType::F32)
        }

        /// See [`OutputSpec::f32_normalized`].
        #[must_use]
        pub fn f32_normalized(self) -> Self {
            self.dtype(OutputType::F32Normalized)
        }

        /// See [`OutputSpec::keep_alpha`].
        #[must_use]
        pub fn keep_alpha(mut self, keep: bool) -> Self {
            self.output = self.output.keep_alpha(keep);
            self
        }
    };
}

/// Request for one native tile.
///
/// A plane is addressed by `z`, `t` and the channel part of `channels`:
/// [`Plane`]`{ c, z, t }` corresponds to `z`, `t` and
/// [`ChannelSelect::Channel`]`(c)`, which [`at_plane`](Self::at_plane) sets in
/// one call ([`plane`](Self::plane) sets only z and t). Other selections read several channels (or samples) of the same z
/// and t.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TileRequest {
    pub series: usize,
    pub level: usize,
    pub z: u32,
    pub t: u32,
    pub channels: ChannelSelect,
    pub tile_x: u32,
    pub tile_y: u32,
    pub output: OutputSpec,
}

/// Request for any region of one plane.
///
/// `region` is in pixels of `level`, not of level 0.
///
/// A plane is addressed by `z`, `t` and the channel part of `channels`:
/// [`Plane`]`{ c, z, t }` corresponds to `z`, `t` and
/// [`ChannelSelect::Channel`]`(c)`, which [`at_plane`](Self::at_plane) sets in
/// one call ([`plane`](Self::plane) sets only z and t). Other selections read several channels (or samples) of the same z
/// and t.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RegionRequest {
    pub series: usize,
    pub level: usize,
    pub z: u32,
    pub t: u32,
    pub channels: ChannelSelect,
    /// Pixels of the requested `level`, not of level 0 (unlike OpenSlide);
    /// see [`Region::from_level0`].
    pub region: Region,
    pub output: OutputSpec,
}

impl RegionRequest {
    /// Request for `region` of all channels, z 0, t 0 at `level` of
    /// `series`, with default output.
    pub fn new(series: usize, level: usize, region: Region) -> Self {
        Self { series, level, region, ..Default::default() }
    }

    /// Request for the region at (`x`, `y`) of `width` x `height` pixels:
    /// series 0, level 0, z 0, t 0, all channels, default output. Chain the
    /// setters to change any of them.
    ///
    /// The region is in pixels of the level finally requested with
    /// [`level`](Self::level), not of level 0 (OpenSlide uses level-0
    /// coordinates for the origin); convert with [`Region::from_level0`].
    ///
    /// ```
    /// use scopeio::{ChannelSelect, Layout, RegionRequest};
    ///
    /// let req = RegionRequest::region(0, 0, 512, 512).level(1).channels([0, 1, 2]).chw().f32_normalized();
    /// assert_eq!(req.channels, ChannelSelect::Channels(vec![0, 1, 2]));
    /// assert_eq!(req.output.layout, Layout::Chw);
    /// ```
    pub fn region(x: u64, y: u64, width: u64, height: u64) -> Self {
        Self::new(0, 0, Region::new(x, y, width, height))
    }

    request_setters!();
}

impl TileRequest {
    /// Request for native tile (`tile_x`, `tile_y`): series 0, level 0,
    /// z 0, t 0, all channels, default output. Chain the setters to change
    /// any of them.
    pub fn tile(tile_x: u32, tile_y: u32) -> Self {
        Self { tile_x, tile_y, ..Default::default() }
    }

    request_setters!();
}

// --- Tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_matches_struct_literal() {
        let built = RegionRequest::region(1, 2, 3, 4).series(5).level(6).z(7).t(8).samples(0, [0, 2]).chw().bgr().f32().keep_alpha(true);
        let literal = RegionRequest {
            series: 5,
            level: 6,
            z: 7,
            t: 8,
            channels: ChannelSelect::Samples { channel: 0, samples: vec![0, 2] },
            region: Region::new(1, 2, 3, 4),
            output: OutputSpec { layout: Layout::Chw, color_order: ColorOrder::Bgr, dtype: OutputType::F32, keep_alpha: true },
        };
        assert_eq!(built, literal);
        assert_eq!(RegionRequest::region(1, 2, 3, 4), RegionRequest::new(0, 0, Region::new(1, 2, 3, 4)));
    }

    #[test]
    fn plane_sets_only_z_and_t_in_any_order() {
        let p = Plane::new(2, 3, 4);
        let before = RegionRequest::region(0, 0, 1, 1).all_channels().plane(p);
        let after = RegionRequest::region(0, 0, 1, 1).plane(p).all_channels();
        assert_eq!(before, after);
        assert_eq!((before.z, before.t, before.channels), (3, 4, ChannelSelect::All));
        let before = TileRequest::tile(1, 2).all_channels().plane(p).level(1);
        let after = TileRequest::tile(1, 2).plane(p).all_channels().level(1);
        assert_eq!(before, after);
        assert_eq!((after.tile_x, after.tile_y, after.level, after.z, after.t, after.channels), (1, 2, 1, 3, 4, ChannelSelect::All));
        // An earlier selection other than the default is kept too.
        assert_eq!(RegionRequest::region(0, 0, 1, 1).channels([0, 1]).plane(p).channels, ChannelSelect::Channels(vec![0, 1]));
    }

    #[test]
    fn at_plane_selects_one_channel_and_replaces_earlier_selection() {
        let p = Plane::new(2, 3, 4);
        let req = RegionRequest::region(0, 0, 1, 1).all_channels().at_plane(p);
        assert_eq!((req.z, req.t, req.channels), (3, 4, ChannelSelect::Channel(2)));
        let req = RegionRequest::region(0, 0, 1, 1).samples(0, [0, 2]).at_plane(p);
        assert_eq!(req.channels, ChannelSelect::Channel(2));
        let tile = TileRequest::tile(1, 2).channels([0, 1]).at_plane(p);
        assert_eq!((tile.z, tile.t, tile.channels), (3, 4, ChannelSelect::Channel(2)));
        // A later selection still wins over at_plane.
        assert_eq!(TileRequest::tile(1, 2).at_plane(p).all_channels().channels, ChannelSelect::All);
    }

    #[test]
    fn output_setters_chain() {
        let spec = OutputSpec::default().chw().f32_normalized();
        assert_eq!(spec, OutputSpec { layout: Layout::Chw, dtype: OutputType::F32Normalized, ..Default::default() });
        assert_eq!(spec.hwc().layout, Layout::Hwc);
        let req = RegionRequest::region(0, 0, 1, 1).output(spec).channel(1).dtype(OutputType::F32Range { min: 0.0, max: 1.0 });
        assert_eq!((req.output.layout, req.channels), (Layout::Chw, ChannelSelect::Channel(1)));
        assert_eq!(req.output.dtype, OutputType::F32Range { min: 0.0, max: 1.0 });
    }
}

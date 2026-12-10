//! # scopeio
//!
//! Fast, pure-Rust, clean-room reader for microscopy and whole-slide images.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-10-24
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.
//!
//! ## Data model
//! A file contains one or more **series** (scenes, positions, wells). Each
//! series has resolution **levels** (level 0 is full resolution) and
//! **planes** addressed by channel, z-slice and time point. A colour image
//! is one channel with 3 (or 4) samples per pixel. Label, macro and
//! thumbnail images are associated images, not series.
//!
//! ## Channels and samples
//! A **channel** is one logical image of a plane: a fluorophore, or one
//! RGB colour image. A **sample** is one component of a pixel in that
//! channel: R, G, B, A. [`SeriesMeta::size_c`] counts channels and
//! [`SeriesMeta::samples_per_pixel`] samples per pixel of each channel;
//! [`ImageBuf::channels`] is the number of output channels after the
//! selection, i.e. the C of `[H, W, C]` / `[C, H, W]`.
//!
//! | File | `size_c` | `samples_per_pixel` | [`ChannelSelect::All`] returns |
//! |---|---|---|---|
//! | RGB brightfield slide | 1 | 3 | 3 output channels: R, G, B |
//! | 4-channel fluorescence | 4 | 1 | 4 output channels, one per fluorophore |
//!
//! ```no_run
//! use scopeio::RegionRequest;
//!
//! // RGB brightfield slide: 1 channel x 3 samples.
//! let slide = scopeio::open("slide.svs")?;
//! let rgb = slide.read_region(&RegionRequest::region(0, 0, 512, 512))?; // [512, 512, 3]
//! // Red and blue samples of channel 0, from one decode: [2, 512, 512].
//! let red_blue = slide.read_region(&RegionRequest::region(0, 0, 512, 512).samples(0, [0, 2]).chw())?;
//!
//! // 4-channel fluorescence image: 4 channels x 1 sample.
//! let cells = scopeio::open("cells.ome.tif")?;
//! let all = cells.read_region(&RegionRequest::region(0, 0, 512, 512).chw())?; // [4, 512, 512]
//! let dapi = cells.read_region(&RegionRequest::region(0, 0, 512, 512).channel(0))?; // [512, 512, 1]
//! # Ok::<(), scopeio::Error>(())
//! ```
//!
//! Alpha is dropped unless [`OutputSpec::keep_alpha`] is set;
//! [`ColorOrder::Bgr`] reorders colour channels, while `samples` keeps the
//! stored order you give it.
//!
//! ## Ready-to-use output
//! Reads return native-endian, unpacked, correctly typed samples in the
//! requested [`Layout`] (Hwc or Chw), [`ColorOrder`] and [`OutputType`],
//! whatever the file stores. Buffers can be moved as they are into
//! kornia-rs, OpenCV, ndarray or tch:
//!
//! ```no_run
//! use scopeio::RegionRequest;
//!
//! let reader = scopeio::open("image.ome.tif")?;
//! let req = RegionRequest::region(0, 0, 512, 512).channels([0, 1, 2]).chw();
//! let img = reader.read_region(&req)?; // [3, 512, 512]
//! let data: Vec<u16> = img.into_vec()?;
//! # Ok::<(), scopeio::Error>(())
//! ```
//!
//! ## Index types
//! One scheme throughout the public API:
//!
//! | Type | Used for |
//! |---|---|
//! | `usize` | series and level indexes, counts and strides of memory |
//! | `u32` | channel, z and t ([`Plane`]), tile indexes, channel counts |
//! | `u64` | pixel coordinates and sizes ([`Region`], level sizes) |
//! | `u8` | samples of a pixel (at most 4) and significant bits |
//!
//! Native tile sizes ([`LevelMeta::tile`]) are `u32` as stored by the
//! formats; [`LevelMeta::tile_size`] returns them as `u64`.
//!
//! ## Units
//! All metadata uses fixed units: lengths and wavelengths in nanometres,
//! times in seconds. Field names carry the unit (`_nm`, `_s`).
//!
//! ## Threads
//! Handles are `Send + Sync` and stateless: share one `Arc<dyn ImageReader>`
//! between threads and read tiles in parallel. scopeio keeps no pixel cache
//! and starts no threads.

mod codecs;
mod errors;
mod ext;
mod formats;
mod io;
mod pixel;
mod reader;
mod scratch;
mod types;

pub use errors::{Error, Result};
pub use ext::{ImageReaderExt, THUMBNAIL_MAX_BYTES};
pub use formats::{open, open_with, probe, supported_formats};
pub use pixel::Pixel;
pub use reader::ImageReader;
pub use types::*;

/// The `ndarray` version [`ImageBuf::into_ndarray`] returns arrays of.
#[cfg(feature = "ndarray")]
pub use ndarray;

/// Compiles the README examples as doc tests. They use the optional
/// `ndarray` feature, so they run with it (`--all-features` in CI).
#[cfg(all(doctest, feature = "ndarray"))]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

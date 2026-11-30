//! # channel
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-10-24
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

use crate::{DetectorMeta, DichroicMeta, FilterMeta, LightSourceMeta};

/// Acquisition settings of one channel. Fields are `None` if unknown.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct ChannelMeta {
    pub name: Option<String>,
    /// Display colour as RGBA.
    pub color: Option<[u8; 4]>,
    pub excitation_wavelength_nm: Option<f64>,
    pub emission_wavelength_nm: Option<f64>,
    /// Fluorophore name, e.g. "DAPI".
    pub fluor: Option<String>,
    /// Contrast method, e.g. "Fluorescence", "Brightfield", "DIC".
    pub contrast_method: Option<String>,
    pub pinhole_size_nm: Option<f64>,
    /// Exposure time configured for this channel. Actual per-plane values
    /// are in [`PlaneMeta::exposure_s`](crate::PlaneMeta::exposure_s).
    pub exposure_s: Option<f64>,
    pub detector_gain: Option<f64>,
    /// Mass-to-charge ratio of the ions imaged in this channel (mass
    /// spectrometry imaging), in daltons per elementary charge.
    pub mz: Option<f64>,
    pub detector_offset: Option<f64>,
    /// Detector binning as (x, y).
    pub binning: Option<(u16, u16)>,
    /// Scan zoom of a confocal or other scanning acquisition.
    pub zoom: Option<f64>,
    pub detector: Option<DetectorMeta>,
    pub light_source: Option<LightSourceMeta>,
    /// Filters in the excitation path, in light-path order.
    pub excitation_filters: Vec<FilterMeta>,
    /// Filters in the emission path, in light-path order.
    pub emission_filters: Vec<FilterMeta>,
    pub dichroic: Option<DichroicMeta>,
    /// Display lookup table mapping sample values to 16-bit RGB, e.g. the
    /// gray or single-colour ramp of a palette TIFF. Present only if the
    /// pixel data are the unmapped values.
    pub lut: Option<Vec<[u16; 3]>>,
}

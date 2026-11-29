//! # plane_meta
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-10-24
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

use crate::Position;

/// Acquisition data of one plane. Fields are `None` if unknown.
///
/// Returned by [`ImageReader::plane_meta`](crate::ImageReader::plane_meta)
/// so readers can load it lazily.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub struct PlaneMeta {
    /// Time since the start of the acquisition.
    pub delta_t_s: Option<f64>,
    pub exposure_s: Option<f64>,
    pub position: Option<Position>,
}

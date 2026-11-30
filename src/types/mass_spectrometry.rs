//! # mass_spectrometry
//!
//! Mass spectrometry imaging settings of a series: secondary ion mass
//! spectrometry (SIMS, NanoSIMS), MALDI and laser ablation ICP-MS. The
//! mass-to-charge ratio of each image is `ChannelMeta::mz`.
//!
//! Provenance: own design, using the common terms of mass spectrometry
//! (m/z, ion polarity, primary ion beam). No GPL code consulted.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-30
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

/// Ionisation technique of a mass spectrometry image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MassSpectrometryTechnique {
    /// Secondary ion mass spectrometry: a focused primary ion beam
    /// sputters secondary ions from the specimen (e.g. CAMECA NanoSIMS,
    /// ToF-SIMS).
    Sims,
    /// Matrix-assisted laser desorption / ionisation.
    Maldi,
    /// Laser ablation with inductively coupled plasma ionisation.
    LaIcpMs,
}

/// Polarity of the detected ions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Polarity {
    Positive,
    Negative,
}

/// Mass spectrometry imaging settings of a series. Fields are `None` if
/// unknown or if their meaning in the file is not certain; the vendor
/// values stay in the original metadata.
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct MassSpectrometryMeta {
    pub technique: Option<MassSpectrometryTechnique>,
    /// Polarity of the detected (secondary) ions.
    pub polarity: Option<Polarity>,
    /// Primary ion species of a SIMS beam, e.g. `"Cs+"` or `"O-"`.
    pub primary_ion: Option<String>,
    /// Impact energy of the primary ions in electronvolts.
    pub primary_energy_ev: Option<f64>,
    /// Primary beam current on the specimen in nanoamperes.
    pub probe_current_na: Option<f64>,
    /// Mass analyser, e.g. `"magnetic sector"` or `"time of flight"`.
    pub analyzer: Option<String>,
}

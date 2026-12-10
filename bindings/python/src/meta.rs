//! # meta
//!
//! Read-only Python classes mirroring the scopeio metadata structs. Units
//! are those of the Rust API: lengths in nanometres, times in seconds.
//! Enums become lower-case strings, pixel types NumPy dtype names.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-30
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

use numpy::{IntoPyArray, PyArray2, ndarray::Array2};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyTuple};

/// Defines a frozen Python class with read-only attributes, `__repr__`
/// (unset fields left out) and `to_dict()`, plus optional extra methods.
macro_rules! record {
    (
        $(#[$m:meta])*
        $name:ident { $( $(#[$fm:meta])* $field:ident : $ty:ty ),* $(,)? }
        $( methods { $($methods:tt)* } )?
    ) => {
        $(#[$m])*
        #[pyclass(frozen, get_all, module = "scopeio")]
        pub struct $name { $( $(#[$fm])* pub $field: $ty, )* }

        #[pymethods]
        impl $name {
            fn __repr__(slf: &Bound<'_, Self>) -> PyResult<String> {
                record_repr(slf.as_any(), stringify!($name), &[$(stringify!($field)),*])
            }

            /// The fields as a dict; nested records become dicts too.
            fn to_dict<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyDict>> {
                record_dict(slf.as_any(), &[$(stringify!($field)),*])
            }

            $($($methods)*)?
        }
    };
}

/// `Name(field=value, ...)` with `None` and empty sequences left out.
fn record_repr(obj: &Bound<'_, PyAny>, name: &str, fields: &[&str]) -> PyResult<String> {
    let mut parts = Vec::new();
    for field in fields {
        let v = obj.getattr(*field)?;
        let empty = v.is_none() || v.cast::<PyTuple>().is_ok_and(|t| t.is_empty()) || v.cast::<PyList>().is_ok_and(|l| l.is_empty());
        if !empty {
            parts.push(format!("{field}={}", v.repr()?));
        }
    }
    Ok(format!("{name}({})", parts.join(", ")))
}

fn record_dict<'py>(obj: &Bound<'py, PyAny>, fields: &[&str]) -> PyResult<Bound<'py, PyDict>> {
    let dict = PyDict::new(obj.py());
    for field in fields {
        dict.set_item(*field, plain(obj.getattr(*field)?)?)?;
    }
    Ok(dict)
}

/// Nested records as dicts, record tuples as lists.
fn plain(v: Bound<'_, PyAny>) -> PyResult<Bound<'_, PyAny>> {
    let py = v.py();
    if let Ok(t) = v.cast::<PyTuple>() {
        // Tuples of records (channels, levels) become lists, empty ones
        // too; coordinate tuples (never empty) stay tuples.
        let items = t.iter().map(plain).collect::<PyResult<Vec<_>>>()?;
        let records = t.is_empty() || t.iter().any(|i| i.hasattr("to_dict").unwrap_or(false));
        return if records { Ok(PyList::new(py, items)?.into_any()) } else { Ok(PyTuple::new(py, items)?.into_any()) };
    }
    if let Ok(l) = v.cast::<PyList>() {
        return Ok(PyList::new(py, l.iter().map(plain).collect::<PyResult<Vec<_>>>()?)?.into_any());
    }
    if let Ok(d) = v.cast::<PyDict>() {
        let out = PyDict::new(py);
        for (k, val) in d.iter() {
            out.set_item(k, plain(val)?)?;
        }
        return Ok(out.into_any());
    }
    if v.hasattr("to_dict")? && v.get_type().module()?.to_str()? == "scopeio" {
        return v.call_method0("to_dict");
    }
    Ok(v)
}

/// NumPy dtype name of a pixel type.
pub(crate) fn dtype_name(t: scopeio::PixelType) -> &'static str {
    use scopeio::PixelType as P;
    match t {
        P::U8 => "uint8",
        P::I8 => "int8",
        P::U16 => "uint16",
        P::I16 => "int16",
        P::U32 => "uint32",
        P::I32 => "int32",
        P::F32 => "float32",
        P::F64 => "float64",
        _ => "unknown",
    }
}

fn opt<T, U>(v: &Option<T>, f: impl FnOnce(&T) -> PyResult<U>) -> PyResult<Option<U>> {
    v.as_ref().map(f).transpose()
}

fn tuple_of<T>(py: Python<'_>, items: &[T], f: impl Fn(&T) -> PyResult<Py<PyAny>>) -> PyResult<Py<PyTuple>> {
    let items = items.iter().map(f).collect::<PyResult<Vec<_>>>()?;
    Ok(PyTuple::new(py, items)?.unbind())
}

fn pair<T: Copy>(p: [T; 2]) -> (T, T) {
    (p[0], p[1])
}

// --- Records ----------------------------------------------------------------

record! {
    /// Identification of the reader that produced the data.
    FormatInfo {
        /// Format id, e.g. "OmeTiff" (as returned by `probe`).
        id: String,
        /// Human-readable format name.
        name: String,
        /// Version of the format reader; changes when its output changes.
        reader_version: String,
        /// Version of the scopeio library.
        crate_version: String,
        /// File extensions, lower case without the leading dot.
        extensions: Vec<String>,
        /// Fixed file names that identify the format.
        file_names: Vec<String>,
        /// The format is opened as a folder (OME-Zarr), not a file.
        opens_folder: bool,
    }
    methods {
        /// True if a file or folder named `name` may be of this format by
        /// its name (for file-dialog filters; `probe` decides by content).
        fn matches_name(&self, name: &str) -> bool {
            let lower = name.to_ascii_lowercase();
            self.file_names.iter().any(|n| n.eq_ignore_ascii_case(name))
                || self.extensions.iter().any(|e| lower.len() > e.len() && lower.ends_with(e.as_str()) && lower.as_bytes()[lower.len() - e.len() - 1] == b'.')
        }
    }
}

impl FormatInfo {
    pub(crate) fn new(py: Python<'_>, f: &scopeio::FormatInfo) -> PyResult<Py<Self>> {
        Py::new(
            py,
            Self {
                id: format!("{:?}", f.id),
                name: f.name.into(),
                reader_version: f.reader_version.into(),
                crate_version: f.crate_version.into(),
                extensions: f.extensions.iter().map(|s| s.to_string()).collect(),
                file_names: f.file_names.iter().map(|s| s.to_string()).collect(),
                opens_folder: f.opens_folder,
            },
        )
    }
}

record! {
    /// Physical size of one pixel (x, y) and the z-step in nanometres.
    PhysicalSize { x_nm: Option<f64>, y_nm: Option<f64>, z_nm: Option<f64> }
}

record! {
    /// Stage position in nanometres.
    Position { x_nm: Option<f64>, y_nm: Option<f64>, z_nm: Option<f64> }
}

fn position(py: Python<'_>, p: &scopeio::Position) -> PyResult<Py<Position>> {
    Py::new(py, Position { x_nm: p.x_nm, y_nm: p.y_nm, z_nm: p.z_nm })
}

record! {
    /// Dimensions and storage layout of one resolution level.
    LevelMeta {
        size_x: u64,
        size_y: u64,
        /// Native tile size (width, height); None if untiled.
        tile: Option<(u32, u32)>,
        /// Downsample factor relative to level 0 (1.0 for level 0).
        downsample: f64,
    }
    methods {
        /// Native tile size (width, height), the whole level if untiled.
        fn tile_size(&self) -> (u64, u64) {
            self.tile.map_or((self.size_x, self.size_y), |(w, h)| (w as u64, h as u64))
        }

        /// Number of tiles (across, down).
        fn tile_counts(&self) -> (u64, u64) {
            let (w, h) = self.tile_size();
            (self.size_x.div_ceil(w.max(1)), self.size_y.div_ceil(h.max(1)))
        }

        /// Converts a region in level-0 pixels to pixels of this level,
        /// rounding outward and clipping to the level: `(x, y, width,
        /// height)`. A region beyond the level has width or height 0.
        #[pyo3(name = "from_level0")]
        fn level0_to_level(&self, x: u64, y: u64, width: u64, height: u64) -> (u64, u64, u64, u64) {
            let r = scopeio::Region::from_level0(scopeio::Region::new(x, y, width, height), &self.to_rust());
            (r.x, r.y, r.width, r.height)
        }

        /// Converts a region in pixels of this level to level-0 pixels,
        /// rounding outward: `(x, y, width, height)`.
        fn to_level0(&self, x: u64, y: u64, width: u64, height: u64) -> (u64, u64, u64, u64) {
            let r = scopeio::Region::new(x, y, width, height).to_level0(&self.to_rust());
            (r.x, r.y, r.width, r.height)
        }
    }
}

impl LevelMeta {
    fn to_rust(&self) -> scopeio::LevelMeta {
        let mut l = scopeio::LevelMeta::default();
        (l.size_x, l.size_y, l.tile, l.downsample) = (self.size_x, self.size_y, self.tile, self.downsample);
        l
    }
}

record! {
    /// Microscope stand.
    MicroscopeMeta { manufacturer: Option<String>, model: Option<String>, serial_number: Option<String>, kind: Option<String> }
}

record! {
    /// Objective used for a series.
    ObjectiveMeta {
        manufacturer: Option<String>,
        model: Option<String>,
        magnification: Option<f64>,
        numerical_aperture: Option<f64>,
        immersion: Option<String>,
        correction: Option<String>,
        working_distance_nm: Option<f64>,
        refractive_index: Option<f64>,
    }
}

record! {
    /// Detector (camera, PMT, ...) of a channel.
    DetectorMeta { manufacturer: Option<String>, model: Option<String>, serial_number: Option<String>, kind: Option<String> }
}

record! {
    /// Light source of a channel.
    LightSourceMeta {
        manufacturer: Option<String>,
        model: Option<String>,
        serial_number: Option<String>,
        kind: Option<String>,
        subtype: Option<String>,
        laser_medium: Option<String>,
        wavelength_nm: Option<f64>,
        power_mw: Option<f64>,
        attenuation: Option<f64>,
    }
}

record! {
    /// Optical filter in the excitation or emission path.
    FilterMeta {
        manufacturer: Option<String>,
        model: Option<String>,
        kind: Option<String>,
        filter_wheel: Option<String>,
        cut_in_nm: Option<f64>,
        cut_out_nm: Option<f64>,
        transmittance: Option<f64>,
    }
}

record! {
    /// Dichroic mirror of a channel.
    DichroicMeta { manufacturer: Option<String>, model: Option<String> }
}

record! {
    /// Acquisition settings of one channel.
    ChannelMeta {
        name: Option<String>,
        /// Display colour as (r, g, b, a).
        color: Option<(u8, u8, u8, u8)>,
        excitation_wavelength_nm: Option<f64>,
        emission_wavelength_nm: Option<f64>,
        fluor: Option<String>,
        contrast_method: Option<String>,
        pinhole_size_nm: Option<f64>,
        exposure_s: Option<f64>,
        detector_gain: Option<f64>,
        mz: Option<f64>,
        detector_offset: Option<f64>,
        /// Detector binning as (x, y).
        binning: Option<(u16, u16)>,
        zoom: Option<f64>,
        detector: Option<Py<DetectorMeta>>,
        light_source: Option<Py<LightSourceMeta>>,
        excitation_filters: Py<PyTuple>,
        emission_filters: Py<PyTuple>,
        dichroic: Option<Py<DichroicMeta>>,
        /// Display lookup table as uint16 array of shape (n, 3), RGB.
        lut: Option<Py<PyArray2<u16>>>,
    }
}

record! {
    /// Conditions around the sample during acquisition.
    EnvironmentMeta { temperature_c: Option<f64>, co2_fraction: Option<f64>, humidity_fraction: Option<f64>, air_pressure_mbar: Option<f64> }
}

record! {
    /// Person who acquired or owns a series.
    ExperimenterMeta {
        first_name: Option<String>,
        last_name: Option<String>,
        email: Option<String>,
        institution: Option<String>,
        user_name: Option<String>,
    }
}

record! {
    /// Electron microscope settings.
    ElectronMicroscopyMeta {
        accelerating_voltage_v: Option<f64>,
        magnification: Option<f64>,
        camera_length_mm: Option<f64>,
        convergence_semi_angle_mrad: Option<f64>,
        /// "tem", "stem", "diffraction" or "sem".
        mode: Option<String>,
        spot_size: Option<u32>,
        defocus_nm: Option<f64>,
        electrons_per_count: Option<f64>,
        working_distance_mm: Option<f64>,
        probe_current_na: Option<f64>,
    }
}

record! {
    /// Mass spectrometry imaging settings.
    MassSpectrometryMeta {
        /// "sims", "maldi" or "la-icp-ms".
        technique: Option<String>,
        /// "positive" or "negative".
        polarity: Option<String>,
        primary_ion: Option<String>,
        primary_energy_ev: Option<f64>,
        probe_current_na: Option<f64>,
        analyzer: Option<String>,
    }
}

record! {
    /// One shape of a region of interest, in level-0 pixels. A plane
    /// coordinate of None applies to all values of that dimension.
    Shape {
        /// Dict with key "type" ("point", "line", "rectangle", "ellipse",
        /// "polygon", "polyline") and the coordinates.
        geometry: Py<PyDict>,
        label: Option<String>,
        c: Option<u32>,
        z: Option<u32>,
        t: Option<u32>,
    }
}

record! {
    /// Region of interest of one or more shapes.
    Roi { name: Option<String>, shapes: Py<PyTuple> }
}

record! {
    /// Core metadata of one series (lengths in nm, times in s).
    SeriesMeta {
        name: Option<String>,
        description: Option<String>,
        /// Acquisition start as ISO 8601 string.
        acquisition_date: Option<String>,
        /// Number of channels; a colour image is one channel.
        size_c: u32,
        size_z: u32,
        size_t: u32,
        /// NumPy dtype name of the stored samples, e.g. "uint16".
        pixel_type: String,
        /// Bits actually used per sample, e.g. 12 for 12-bit data in uint16.
        significant_bits: Option<u8>,
        /// Samples per pixel of every channel: 1 gray, 3 RGB, 4 RGBA.
        samples_per_pixel: u8,
        /// Resolution levels, level 0 (full resolution) first.
        levels: Py<PyTuple>,
        physical_size: Py<PhysicalSize>,
        time_increment_s: Option<f64>,
        /// One entry per channel.
        channels: Py<PyTuple>,
        objective: Option<Py<ObjectiveMeta>>,
        microscope: Option<Py<MicroscopeMeta>>,
        environment: Option<Py<EnvironmentMeta>>,
        experimenter: Option<Py<ExperimenterMeta>>,
        electron_microscopy: Option<Py<ElectronMicroscopyMeta>>,
        mass_spectrometry: Option<Py<MassSpectrometryMeta>>,
        project: Option<String>,
        dataset: Option<String>,
        stage_position: Option<Py<Position>>,
        rois: Py<PyTuple>,
    }
    methods {
        /// Width of level 0 in pixels.
        #[getter]
        fn width(&self, py: Python<'_>) -> PyResult<u64> {
            Ok(self.level0_size(py)?.0)
        }

        /// Height of level 0 in pixels.
        #[getter]
        fn height(&self, py: Python<'_>) -> PyResult<u64> {
            Ok(self.level0_size(py)?.1)
        }
    }
}

impl SeriesMeta {
    fn level0_size(&self, py: Python<'_>) -> PyResult<(u64, u64)> {
        let first = self.levels.bind(py).get_item(0)?;
        let level = first.cast::<LevelMeta>()?.get();
        Ok((level.size_x, level.size_y))
    }
}

record! {
    /// Acquisition data of one plane.
    PlaneMeta {
        /// Time since the start of the acquisition.
        delta_t_s: Option<f64>,
        exposure_s: Option<f64>,
        position: Option<Py<Position>>,
    }
}

record! {
    /// One imaged field of a well; row, col and field are 0-based.
    WellSample {
        row: u32,
        col: u32,
        field: u32,
        /// Index of the series holding this field's image.
        series: usize,
        position: Option<Py<Position>>,
    }
}

record! {
    /// Layout of a multi-well plate.
    PlateMeta { name: Option<String>, rows: u32, cols: u32, wells: Py<PyTuple> }
}

record! {
    /// Format-specific metadata not mapped to SeriesMeta.
    OriginalMeta {
        /// Key-value pairs in file order.
        pairs: Vec<(String, String)>,
        /// Embedded documents as (name, text), e.g. ("OME-XML", xml).
        documents: Vec<(String, String)>,
    }
}

// --- Conversions --------------------------------------------------------------

fn any<T: pyo3::PyClass>(v: Py<T>) -> Py<PyAny> {
    v.into_any()
}

fn filter(py: Python<'_>, f: &scopeio::FilterMeta) -> PyResult<Py<PyAny>> {
    Ok(any(Py::new(
        py,
        FilterMeta {
            manufacturer: f.manufacturer.clone(),
            model: f.model.clone(),
            kind: f.kind.clone(),
            filter_wheel: f.filter_wheel.clone(),
            cut_in_nm: f.cut_in_nm,
            cut_out_nm: f.cut_out_nm,
            transmittance: f.transmittance,
        },
    )?))
}

fn channel(py: Python<'_>, c: &scopeio::ChannelMeta) -> PyResult<Py<PyAny>> {
    let lut = opt(&c.lut, |lut| {
        let flat: Vec<u16> = lut.iter().flatten().copied().collect();
        let arr = Array2::from_shape_vec((lut.len(), 3), flat).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
        Ok(arr.into_pyarray(py).unbind())
    })?;
    Ok(any(Py::new(
        py,
        ChannelMeta {
            name: c.name.clone(),
            color: c.color.map(|[r, g, b, a]| (r, g, b, a)),
            excitation_wavelength_nm: c.excitation_wavelength_nm,
            emission_wavelength_nm: c.emission_wavelength_nm,
            fluor: c.fluor.clone(),
            contrast_method: c.contrast_method.clone(),
            pinhole_size_nm: c.pinhole_size_nm,
            exposure_s: c.exposure_s,
            detector_gain: c.detector_gain,
            mz: c.mz,
            detector_offset: c.detector_offset,
            binning: c.binning,
            zoom: c.zoom,
            detector: opt(&c.detector, |d| {
                Py::new(
                    py,
                    DetectorMeta {
                        manufacturer: d.manufacturer.clone(),
                        model: d.model.clone(),
                        serial_number: d.serial_number.clone(),
                        kind: d.kind.clone(),
                    },
                )
            })?,
            light_source: opt(&c.light_source, |l| {
                Py::new(
                    py,
                    LightSourceMeta {
                        manufacturer: l.manufacturer.clone(),
                        model: l.model.clone(),
                        serial_number: l.serial_number.clone(),
                        kind: l.kind.clone(),
                        subtype: l.subtype.clone(),
                        laser_medium: l.laser_medium.clone(),
                        wavelength_nm: l.wavelength_nm,
                        power_mw: l.power_mw,
                        attenuation: l.attenuation,
                    },
                )
            })?,
            excitation_filters: tuple_of(py, &c.excitation_filters, |f| filter(py, f))?,
            emission_filters: tuple_of(py, &c.emission_filters, |f| filter(py, f))?,
            dichroic: opt(&c.dichroic, |d| Py::new(py, DichroicMeta { manufacturer: d.manufacturer.clone(), model: d.model.clone() }))?,
            lut,
        },
    )?))
}

fn geometry(py: Python<'_>, g: &scopeio::Geometry) -> PyResult<Py<PyDict>> {
    use scopeio::Geometry as G;
    let d = PyDict::new(py);
    match g {
        G::Point(p) => {
            d.set_item("type", "point")?;
            d.set_item("point", pair(*p))?;
        }
        G::Line(a, b) => {
            d.set_item("type", "line")?;
            d.set_item("start", pair(*a))?;
            d.set_item("end", pair(*b))?;
        }
        G::Rectangle { x, y, width, height } => {
            d.set_item("type", "rectangle")?;
            d.set_item("x", x)?;
            d.set_item("y", y)?;
            d.set_item("width", width)?;
            d.set_item("height", height)?;
        }
        G::Ellipse { center, radius_x, radius_y } => {
            d.set_item("type", "ellipse")?;
            d.set_item("center", pair(*center))?;
            d.set_item("radius_x", radius_x)?;
            d.set_item("radius_y", radius_y)?;
        }
        G::Polygon(points) | G::Polyline(points) => {
            d.set_item("type", if matches!(g, G::Polygon(_)) { "polygon" } else { "polyline" })?;
            d.set_item("points", points.iter().map(|p| pair(*p)).collect::<Vec<_>>())?;
        }
        _ => d.set_item("type", "unknown")?,
    }
    Ok(d.unbind())
}

fn roi(py: Python<'_>, r: &scopeio::Roi) -> PyResult<Py<PyAny>> {
    let shapes = tuple_of(py, &r.shapes, |s| {
        Ok(any(Py::new(py, Shape { geometry: geometry(py, &s.geometry)?, label: s.label.clone(), c: s.c, z: s.z, t: s.t })?))
    })?;
    Ok(any(Py::new(py, Roi { name: r.name.clone(), shapes })?))
}

fn em_mode(m: scopeio::ElectronMicroscopyMode) -> String {
    use scopeio::ElectronMicroscopyMode as M;
    match m {
        M::Tem => "tem".into(),
        M::Stem => "stem".into(),
        M::Diffraction => "diffraction".into(),
        M::Sem => "sem".into(),
        other => format!("{other:?}").to_lowercase(),
    }
}

fn ms_technique(t: scopeio::MassSpectrometryTechnique) -> String {
    use scopeio::MassSpectrometryTechnique as T;
    match t {
        T::Sims => "sims".into(),
        T::Maldi => "maldi".into(),
        T::LaIcpMs => "la-icp-ms".into(),
        other => format!("{other:?}").to_lowercase(),
    }
}

fn polarity(p: scopeio::Polarity) -> String {
    use scopeio::Polarity as P;
    match p {
        P::Positive => "positive".into(),
        P::Negative => "negative".into(),
        other => format!("{other:?}").to_lowercase(),
    }
}

pub(crate) fn series(py: Python<'_>, s: &scopeio::SeriesMeta) -> PyResult<Py<SeriesMeta>> {
    let levels =
        tuple_of(py, &s.levels, |l| Ok(any(Py::new(py, LevelMeta { size_x: l.size_x, size_y: l.size_y, tile: l.tile, downsample: l.downsample })?)))?;
    let p = &s.physical_size;
    Py::new(
        py,
        SeriesMeta {
            name: s.name.clone(),
            description: s.description.clone(),
            acquisition_date: s.acquisition_date.clone(),
            size_c: s.size_c,
            size_z: s.size_z,
            size_t: s.size_t,
            pixel_type: dtype_name(s.pixel_type).into(),
            significant_bits: s.significant_bits,
            samples_per_pixel: s.samples_per_pixel,
            levels,
            physical_size: Py::new(py, PhysicalSize { x_nm: p.x_nm, y_nm: p.y_nm, z_nm: p.z_nm })?,
            time_increment_s: s.time_increment_s,
            channels: tuple_of(py, &s.channels, |c| channel(py, c))?,
            objective: opt(&s.objective, |o| {
                Py::new(
                    py,
                    ObjectiveMeta {
                        manufacturer: o.manufacturer.clone(),
                        model: o.model.clone(),
                        magnification: o.magnification,
                        numerical_aperture: o.numerical_aperture,
                        immersion: o.immersion.clone(),
                        correction: o.correction.clone(),
                        working_distance_nm: o.working_distance_nm,
                        refractive_index: o.refractive_index,
                    },
                )
            })?,
            microscope: opt(&s.microscope, |m| {
                Py::new(
                    py,
                    MicroscopeMeta {
                        manufacturer: m.manufacturer.clone(),
                        model: m.model.clone(),
                        serial_number: m.serial_number.clone(),
                        kind: m.kind.clone(),
                    },
                )
            })?,
            environment: opt(&s.environment, |e| {
                Py::new(
                    py,
                    EnvironmentMeta {
                        temperature_c: e.temperature_c,
                        co2_fraction: e.co2_fraction,
                        humidity_fraction: e.humidity_fraction,
                        air_pressure_mbar: e.air_pressure_mbar,
                    },
                )
            })?,
            experimenter: opt(&s.experimenter, |e| {
                Py::new(
                    py,
                    ExperimenterMeta {
                        first_name: e.first_name.clone(),
                        last_name: e.last_name.clone(),
                        email: e.email.clone(),
                        institution: e.institution.clone(),
                        user_name: e.user_name.clone(),
                    },
                )
            })?,
            electron_microscopy: opt(&s.electron_microscopy, |e| {
                Py::new(
                    py,
                    ElectronMicroscopyMeta {
                        accelerating_voltage_v: e.accelerating_voltage_v,
                        magnification: e.magnification,
                        camera_length_mm: e.camera_length_mm,
                        convergence_semi_angle_mrad: e.convergence_semi_angle_mrad,
                        mode: e.mode.map(em_mode),
                        spot_size: e.spot_size,
                        defocus_nm: e.defocus_nm,
                        electrons_per_count: e.electrons_per_count,
                        working_distance_mm: e.working_distance_mm,
                        probe_current_na: e.probe_current_na,
                    },
                )
            })?,
            mass_spectrometry: opt(&s.mass_spectrometry, |m| {
                Py::new(
                    py,
                    MassSpectrometryMeta {
                        technique: m.technique.map(ms_technique),
                        polarity: m.polarity.map(polarity),
                        primary_ion: m.primary_ion.clone(),
                        primary_energy_ev: m.primary_energy_ev,
                        probe_current_na: m.probe_current_na,
                        analyzer: m.analyzer.clone(),
                    },
                )
            })?,
            project: s.project.clone(),
            dataset: s.dataset.clone(),
            stage_position: opt(&s.stage_position, |p| position(py, p))?,
            rois: tuple_of(py, &s.rois, |r| roi(py, r))?,
        },
    )
}

pub(crate) fn plane(py: Python<'_>, p: &scopeio::PlaneMeta) -> PyResult<Py<PlaneMeta>> {
    Py::new(py, PlaneMeta { delta_t_s: p.delta_t_s, exposure_s: p.exposure_s, position: opt(&p.position, |p| position(py, p))? })
}

pub(crate) fn plate(py: Python<'_>, p: &scopeio::PlateMeta) -> PyResult<Py<PyAny>> {
    let wells = tuple_of(py, &p.wells, |w| {
        Ok(any(Py::new(
            py,
            WellSample { row: w.row, col: w.col, field: w.field, series: w.series, position: opt(&w.position, |p| position(py, p))? },
        )?))
    })?;
    Ok(any(Py::new(py, PlateMeta { name: p.name.clone(), rows: p.rows, cols: p.cols, wells })?))
}

pub(crate) fn original(py: Python<'_>, o: scopeio::OriginalMeta) -> PyResult<Py<OriginalMeta>> {
    Py::new(py, OriginalMeta { pairs: o.pairs, documents: o.documents })
}

pub(crate) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<FormatInfo>()?;
    m.add_class::<PhysicalSize>()?;
    m.add_class::<Position>()?;
    m.add_class::<LevelMeta>()?;
    m.add_class::<MicroscopeMeta>()?;
    m.add_class::<ObjectiveMeta>()?;
    m.add_class::<DetectorMeta>()?;
    m.add_class::<LightSourceMeta>()?;
    m.add_class::<FilterMeta>()?;
    m.add_class::<DichroicMeta>()?;
    m.add_class::<ChannelMeta>()?;
    m.add_class::<EnvironmentMeta>()?;
    m.add_class::<ExperimenterMeta>()?;
    m.add_class::<ElectronMicroscopyMeta>()?;
    m.add_class::<MassSpectrometryMeta>()?;
    m.add_class::<Shape>()?;
    m.add_class::<Roi>()?;
    m.add_class::<SeriesMeta>()?;
    m.add_class::<PlaneMeta>()?;
    m.add_class::<WellSample>()?;
    m.add_class::<PlateMeta>()?;
    m.add_class::<OriginalMeta>()?;
    Ok(())
}

//! # reader
//!
//! The Python `Reader` class: metadata access and reads into NumPy arrays.
//!
//! Reads release the GIL. Pixels are decoded straight into the NumPy
//! array's memory (a new array or the caller's `out`), so no buffer is
//! copied after decoding.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-30
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use numpy::ndarray::Array3;
use numpy::{Element, IntoPyArray, PyArray3, PyArrayMethods, PyUntypedArray, PyUntypedArrayMethods};
use pyo3::exceptions::{PyMemoryError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyBool, PyBytes, PyString, PyTuple};
use scopeio::{
    AssociatedKind, ChannelSelect, ColorOrder, ImageBuf, ImageReader, ImageReaderExt, Layout, OpenOptions, OutputShape, OutputSpec, OutputType,
    PixelBuf, PixelType, PixelViewMut, Plane, Region, RegionRequest, TileRequest,
};

use crate::meta::{self, FormatInfo};
use crate::{OutputMismatchError, UnsupportedVariantError, to_py_err};

/// Largest array a read allocates without `allow_large=True`: 2 GiB.
/// `read_region()` defaults to the rest of the level, tens of GB on level 0
/// of a slide; the zeroed array would be committed page by page while
/// decoding and the process killed instead of raising MemoryError.
pub(crate) const MAX_DEFAULT_BYTES: u64 = 2 << 30;

/// The limit in force: [`MAX_DEFAULT_BYTES`] unless a test lowered it.
static MAX_BYTES: AtomicU64 = AtomicU64::new(MAX_DEFAULT_BYTES);

/// Sets the limit of [`check_size`] and returns the previous one. For
/// tests only, so they can exceed it with a small sample file.
#[pyfunction]
pub(crate) fn _set_max_default_bytes(limit: u64) -> u64 {
    MAX_BYTES.swap(limit, Ordering::Relaxed)
}

/// Raises MemoryError if an array of `shape` is larger than the limit and
/// `allow_large` is not set.
fn check_size(shape: &OutputShape, allow_large: bool) -> PyResult<()> {
    let limit = MAX_BYTES.load(Ordering::Relaxed);
    let bytes = shape.width as u128 * shape.height as u128 * shape.channels as u128 * shape.pixel_type.bytes() as u128;
    if allow_large || bytes <= limit as u128 {
        return Ok(());
    }
    let [a, b, c] = shape.dims();
    Err(PyMemoryError::new_err(format!(
        "output of shape ({a}, {b}, {c}) {} needs {bytes} bytes ({:.1} GiB), more than the {limit} bytes allowed by default; \
         read a smaller region or level, or pass allow_large=True",
        meta::dtype_name(shape.pixel_type),
        bytes as f64 / (1u64 << 30) as f64,
    )))
}

/// An open image file. Create it with `scopeio.open(path)`.
///
/// Metadata is parsed at open; pixels are read on request. One reader can
/// be shared by many threads: reads release the GIL and run in parallel.
/// Use it as a context manager or call `close()` to release the file.
#[pyclass(frozen, module = "scopeio")]
pub struct Reader {
    inner: Mutex<Option<Arc<dyn ImageReader>>>,
    path: PathBuf,
    max_open_files: usize,
    format: Py<FormatInfo>,
    series: PyOnceLock<Py<PyTuple>>,
}

impl Reader {
    pub(crate) fn open(py: Python<'_>, path: PathBuf, max_open_files: usize) -> PyResult<Self> {
        let mut opts = OpenOptions::default();
        opts.max_open_files = max_open_files;
        let reader = py.detach(|| scopeio::open_with(&path, &opts)).map_err(to_py_err)?;
        let format = FormatInfo::new(py, reader.format())?;
        Ok(Self { inner: Mutex::new(Some(reader)), path, max_open_files, format, series: PyOnceLock::new() })
    }

    fn lock(&self) -> MutexGuard<'_, Option<Arc<dyn ImageReader>>> {
        // The guarded value is a plain Option; a panic elsewhere leaves it valid.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The open reader, or ValueError after `close()` (like Python files).
    fn get(&self) -> PyResult<Arc<dyn ImageReader>> {
        self.lock().clone().ok_or_else(|| PyValueError::new_err("I/O operation on closed reader"))
    }
}

#[pymethods]
impl Reader {
    #[new]
    #[pyo3(signature = (path, max_open_files = 64))]
    fn py_new(py: Python<'_>, path: PathBuf, max_open_files: usize) -> PyResult<Self> {
        Self::open(py, path, max_open_files)
    }

    /// Path the reader was opened with.
    #[getter]
    fn path(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }

    /// Format and reader version that produced the data.
    #[getter]
    fn format(&self, py: Python<'_>) -> Py<FormatInfo> {
        self.format.clone_ref(py)
    }

    /// Core metadata of every series, as a tuple of SeriesMeta.
    #[getter]
    fn series(&self, py: Python<'_>) -> PyResult<Py<PyTuple>> {
        let reader = self.get()?;
        self.series
            .get_or_try_init(py, || {
                let items = (0..reader.series_count())
                    .map(|i| Ok(meta::series(py, reader.series_meta(i).map_err(to_py_err)?)?.into_any()))
                    .collect::<PyResult<Vec<_>>>()?;
                Ok(PyTuple::new(py, items)?.unbind())
            })
            .map(|t| t.clone_ref(py))
    }

    /// Number of series (scenes, positions, wells).
    #[getter]
    fn series_count(&self) -> PyResult<usize> {
        Ok(self.get()?.series_count())
    }

    /// Plates of a plate screen, as a tuple of PlateMeta (empty otherwise).
    #[getter]
    fn plates(&self, py: Python<'_>) -> PyResult<Py<PyTuple>> {
        let reader = self.get()?;
        let items = reader.plates().iter().map(|p| meta::plate(py, p)).collect::<PyResult<Vec<_>>>()?;
        Ok(PyTuple::new(py, items)?.unbind())
    }

    /// Names of the associated images: "label", "macro", "thumbnail" or a
    /// format-specific name.
    #[getter]
    fn associated_images(&self) -> PyResult<Vec<String>> {
        Ok(self.get()?.associated_images().iter().map(associated_name).collect())
    }

    /// True after `close()`.
    #[getter]
    fn closed(&self) -> bool {
        self.lock().is_none()
    }

    /// Acquisition data of one plane: time stamp, exposure, stage position.
    #[pyo3(signature = (series = 0, *, c = 0, z = 0, t = 0))]
    fn plane_meta(&self, py: Python<'_>, series: usize, c: u32, z: u32, t: u32) -> PyResult<Py<meta::PlaneMeta>> {
        let reader = self.get()?;
        let p = py.detach(|| reader.plane_meta(series, Plane::new(c, z, t))).map_err(to_py_err)?;
        meta::plane(py, &p)
    }

    /// Format-specific metadata (key-value pairs and embedded documents).
    /// Parsed on every call, not cached.
    #[pyo3(signature = (series = 0))]
    fn original_metadata(&self, py: Python<'_>, series: usize) -> PyResult<Py<meta::OriginalMeta>> {
        let reader = self.get()?;
        let o = py.detach(|| reader.original_metadata(series)).map_err(to_py_err)?;
        meta::original(py, o)
    }

    /// Reads a region of one plane into a NumPy array of shape (H, W, C)
    /// for layout "hwc" or (C, H, W) for "chw".
    ///
    /// Width and height default to the rest of the level, so `read_region()`
    /// reads the whole plane. `channels` is a channel index or a list of
    /// them (default: every channel, each with its colour samples);
    /// `samples` picks samples (0 red, 1 green, 2 blue) of one colour
    /// channel (channel 0 unless `channels` names one). `dtype` is a
    /// conversion name, "native" (default), "normalized", "significant_bits"
    /// or "normalized_shifted", or a NumPy dtype: float32 or the image's own
    /// stored dtype (same as "native"); `value_range=(min, max)`
    /// or `scale=(scale, offset)` select a float32 rescale instead. `out`
    /// is a C-contiguous array of the output shape and dtype to fill.
    ///
    /// Raises MemoryError before allocating an array larger than
    /// `MAX_DEFAULT_BYTES` (2 GiB) unless `allow_large=True`; an `out` array
    /// is not checked. `MAX_DEFAULT_BYTES` is read-only (assigning to it
    /// changes nothing).
    #[pyo3(signature = (
        x = 0, y = 0, width = None, height = None, *, series = 0, level = 0, z = 0, t = 0, channels = None, samples = None,
        layout = "hwc", color_order = "rgb", dtype = None, value_range = None, scale = None, keep_alpha = false, out = None,
        allow_large = false
    ))]
    #[allow(clippy::too_many_arguments)]
    fn read_region<'py>(
        &self,
        py: Python<'py>,
        x: u64,
        y: u64,
        width: Option<u64>,
        height: Option<u64>,
        series: usize,
        level: usize,
        z: u32,
        t: u32,
        channels: Option<Bound<'py, PyAny>>,
        samples: Option<Bound<'py, PyAny>>,
        layout: &str,
        color_order: &str,
        dtype: Option<Bound<'_, PyAny>>,
        value_range: Option<(f32, f32)>,
        scale: Option<(f32, f32)>,
        keep_alpha: bool,
        out: Option<Bound<'py, PyUntypedArray>>,
        allow_large: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let reader = self.get()?;
        let dtype = parse_dtype(dtype.as_ref())?;
        let native = series_type(reader.as_ref(), series, dtype.as_ref())?;
        let output = output_spec(layout, color_order, dtype.as_ref(), native, value_range, scale, keep_alpha)?;
        let channels = channel_select(channels.as_ref(), samples.as_ref())?;
        let req = region_request(reader.as_ref(), [x, y], [width, height], series, level, z, t, channels, output)?;
        let shape = reader.output_shape(&req).map_err(to_py_err)?;
        fill(py, shape, out, allow_large, move |view| reader.read_region_into(&req, view))
    }

    /// Reads exactly one native tile (see `LevelMeta.tile_size()` and
    /// `tile_counts()`). Options as for `read_region`.
    #[pyo3(signature = (
        tile_x, tile_y, *, series = 0, level = 0, z = 0, t = 0, channels = None, samples = None,
        layout = "hwc", color_order = "rgb", dtype = None, value_range = None, scale = None, keep_alpha = false, out = None,
        allow_large = false
    ))]
    #[allow(clippy::too_many_arguments)]
    fn read_tile<'py>(
        &self,
        py: Python<'py>,
        tile_x: u32,
        tile_y: u32,
        series: usize,
        level: usize,
        z: u32,
        t: u32,
        channels: Option<Bound<'py, PyAny>>,
        samples: Option<Bound<'py, PyAny>>,
        layout: &str,
        color_order: &str,
        dtype: Option<Bound<'_, PyAny>>,
        value_range: Option<(f32, f32)>,
        scale: Option<(f32, f32)>,
        keep_alpha: bool,
        out: Option<Bound<'py, PyUntypedArray>>,
        allow_large: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let reader = self.get()?;
        let dtype = parse_dtype(dtype.as_ref())?;
        let native = series_type(reader.as_ref(), series, dtype.as_ref())?;
        let output = output_spec(layout, color_order, dtype.as_ref(), native, value_range, scale, keep_alpha)?;
        let channels = channel_select(channels.as_ref(), samples.as_ref())?;
        let rect = reader.series_meta(series).and_then(|s| s.level(level)?.tile_rect(tile_x, tile_y)).map_err(to_py_err)?;
        let region = RegionRequest { series, level, z, t, channels: channels.clone(), region: rect, output };
        let shape = reader.output_shape(&region).map_err(to_py_err)?;
        let req = TileRequest { series, level, z, t, channels, tile_x, tile_y, output };
        fill(py, shape, out, allow_large, move |view| reader.read_tile_into(&req, view))
    }

    /// Shape and dtype name of what `read_region` returns for the same
    /// arguments, e.g. to preallocate `out`. Raises MemoryError like
    /// `read_region` above `MAX_DEFAULT_BYTES` unless `allow_large=True`.
    #[pyo3(signature = (
        x = 0, y = 0, width = None, height = None, *, series = 0, level = 0, z = 0, t = 0, channels = None, samples = None,
        layout = "hwc", color_order = "rgb", dtype = None, value_range = None, scale = None, keep_alpha = false,
        allow_large = false
    ))]
    #[allow(clippy::too_many_arguments)]
    fn output_shape(
        &self,
        x: u64,
        y: u64,
        width: Option<u64>,
        height: Option<u64>,
        series: usize,
        level: usize,
        z: u32,
        t: u32,
        channels: Option<Bound<'_, PyAny>>,
        samples: Option<Bound<'_, PyAny>>,
        layout: &str,
        color_order: &str,
        dtype: Option<Bound<'_, PyAny>>,
        value_range: Option<(f32, f32)>,
        scale: Option<(f32, f32)>,
        keep_alpha: bool,
        allow_large: bool,
    ) -> PyResult<((usize, usize, usize), &'static str)> {
        let reader = self.get()?;
        let dtype = parse_dtype(dtype.as_ref())?;
        let native = series_type(reader.as_ref(), series, dtype.as_ref())?;
        let output = output_spec(layout, color_order, dtype.as_ref(), native, value_range, scale, keep_alpha)?;
        let channels = channel_select(channels.as_ref(), samples.as_ref())?;
        let req = region_request(reader.as_ref(), [x, y], [width, height], series, level, z, t, channels, output)?;
        let shape = reader.output_shape(&req).map_err(to_py_err)?;
        check_size(&shape, allow_large)?;
        let [a, b, c] = shape.dims();
        Ok(((a, b, c), meta::dtype_name(shape.pixel_type)))
    }

    /// Reads an associated image ("label", "macro", "thumbnail", or a name
    /// from `associated_images`). `dtype` as for `read_region`; a NumPy dtype
    /// that doesn't match the stored one is reported after reading.
    #[pyo3(signature = (name, *, layout = "hwc", color_order = "rgb", dtype = None, value_range = None, scale = None, keep_alpha = false))]
    #[allow(clippy::too_many_arguments)]
    fn read_associated<'py>(
        &self,
        py: Python<'py>,
        name: &str,
        layout: &str,
        color_order: &str,
        dtype: Option<Bound<'_, PyAny>>,
        value_range: Option<(f32, f32)>,
        scale: Option<(f32, f32)>,
        keep_alpha: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let reader = self.get()?;
        // The core API gives an associated image's pixel type only by
        // decoding it (`associated_images()` lists kinds, nothing more), so
        // a NumPy dtype other than float32 is checked after reading.
        let dtype = parse_dtype(dtype.as_ref())?;
        let output = output_spec(layout, color_order, dtype.as_ref(), None, value_range, scale, keep_alpha)?;
        let kind = reader
            .associated_images()
            .iter()
            .find(|k| associated_name(k).eq_ignore_ascii_case(name))
            .cloned()
            .unwrap_or_else(|| associated_kind(name));
        let img = py.detach(|| reader.read_associated(&kind, &output)).map_err(to_py_err)?;
        if let Some(DtypeArg::Numpy(name)) = &dtype
            && name != "float32"
            && name != meta::dtype_name(img.data.pixel_type())
        {
            return Err(dtype_error(name, img.data.pixel_type()));
        }
        image_to_array(py, img)
    }

    /// Reads a whole plane of a level: channel `c` with its colour samples
    /// (alpha dropped) at `z` and `t`, as an (H, W, C) array of the stored
    /// type. The whole level is decoded; pick a small level of a large slide,
    /// e.g. with `level_for_resolution`. Raises MemoryError above
    /// `MAX_DEFAULT_BYTES` unless `allow_large=True`; `MAX_DEFAULT_BYTES` is
    /// read-only (assigning to it changes nothing).
    #[pyo3(signature = (series = 0, level = 0, *, c = 0, z = 0, t = 0, allow_large = false))]
    #[allow(clippy::too_many_arguments)]
    fn read_plane<'py>(
        &self,
        py: Python<'py>,
        series: usize,
        level: usize,
        c: u32,
        z: u32,
        t: u32,
        allow_large: bool,
    ) -> PyResult<Bound<'py, PyAny>> {
        let reader = self.get()?;
        // The request ImageReaderExt::read_plane reads, sized before decoding.
        let l = reader.series_meta(series).and_then(|s| s.level(level)).map_err(to_py_err)?;
        let req = RegionRequest::region(0, 0, l.size_x, l.size_y).series(series).level(level).at_plane(Plane::new(c, z, t));
        check_size(&reader.output_shape(&req).map_err(to_py_err)?, allow_large)?;
        let img = py.detach(|| reader.read_plane(series, level, Plane::new(c, z, t))).map_err(to_py_err)?;
        image_to_array(py, img)
    }

    /// An overview image of a series (every channel, z 0, t 0) whose longer
    /// side is `max_side` pixels, as an (H, W, C) array of the stored type.
    ///
    /// Shrinks the smallest sufficient level with a box filter, reading it
    /// in bands, so memory stays small even without a pyramid. The stored
    /// thumbnail is used if it is large enough and has the image's aspect
    /// ratio. Smaller images are returned as they are, never enlarged.
    #[pyo3(signature = (max_side, *, series = 0))]
    fn thumbnail<'py>(&self, py: Python<'py>, max_side: u64, series: usize) -> PyResult<Bound<'py, PyAny>> {
        let reader = self.get()?;
        let img = py.detach(|| reader.thumbnail(series, max_side)).map_err(to_py_err)?;
        image_to_array(py, img)
    }

    /// The level to read for a target pixel size of `nm_per_px` nanometres,
    /// and the scale factor still to apply to it, as `(level, scale)`.
    ///
    /// The level is the coarsest one whose pixels are not larger than the
    /// target; multiply its width and height by `scale` (1.0 if a level
    /// matches, below 1.0 to shrink). Raises MissingMetadataError if the
    /// series has no physical pixel size.
    #[pyo3(signature = (nm_per_px, *, series = 0))]
    fn level_for_resolution(&self, nm_per_px: f64, series: usize) -> PyResult<(usize, f64)> {
        self.get()?.level_for_resolution(series, nm_per_px).map_err(to_py_err)
    }

    /// Releases the file. Further reads raise ValueError.
    fn close(&self) {
        self.lock().take();
    }

    fn __enter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    #[pyo3(signature = (*_args))]
    fn __exit__(&self, _args: &Bound<'_, PyTuple>) -> bool {
        self.close();
        false
    }

    /// Pickled readers reopen the file, e.g. in multiprocessing or dask
    /// workers.
    /// The path is passed as is (not as `path`'s lossy string), so non-UTF-8
    /// paths survive.
    /// A closed reader cannot be pickled (ValueError), as the copy would
    /// silently reopen the file.
    fn __reduce__<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, pyo3::types::PyType>, (PathBuf, usize))> {
        if self.closed() {
            return Err(PyValueError::new_err("cannot pickle a closed reader"));
        }
        Ok((py.get_type::<Reader>(), (self.path.clone(), self.max_open_files)))
    }

    fn __repr__(&self) -> String {
        let state = match self.series_count() {
            Ok(n) => format!("series={n}"),
            Err(_) => "closed".into(),
        };
        format!("<scopeio.Reader {:?} format={} {state}>", self.path(), self.format.get().id)
    }
}

// --- Argument parsing ---------------------------------------------------------

/// A `dtype=` argument, parsed before the image's pixel type is known.
enum DtypeArg {
    /// A conversion name ("native", "normalized", ...).
    Output(OutputType),
    /// A NumPy dtype by its name ("float32", "uint16", ...): float32 or
    /// the image's stored type.
    Numpy(String),
}

const CONVERSIONS: &str = "'native', 'normalized', 'significant_bits' or 'normalized_shifted'";

/// Parses `dtype=`: a conversion name (checked first, any case), else
/// whatever `numpy.dtype(...)` accepts, in native byte order.
fn parse_dtype(dtype: Option<&Bound<'_, PyAny>>) -> PyResult<Option<DtypeArg>> {
    let Some(d) = dtype else { return Ok(None) };
    if let Ok(s) = d.cast::<PyString>() {
        let output = match s.to_str()?.to_ascii_lowercase().as_str() {
            "native" => Some(OutputType::Native),
            "normalized" => Some(OutputType::F32Normalized),
            "significant_bits" => Some(OutputType::F32SignificantBits),
            "normalized_shifted" => Some(OutputType::F32NormalizedShifted),
            _ => None,
        };
        if let Some(o) = output {
            return Ok(Some(DtypeArg::Output(o)));
        }
    }
    let invalid = || {
        PyValueError::new_err(format!(
            "dtype must be one of {CONVERSIONS} or a NumPy dtype, not {}",
            d.repr().map_or_else(|_| "?".into(), |r| r.to_string())
        ))
    };
    let dt = d.py().import("numpy")?.call_method1("dtype", (d,)).map_err(|_| invalid())?;
    if !dt.getattr("isnative")?.extract::<bool>()? {
        return Err(PyValueError::new_err(format!("dtype {} is not in native byte order", dt.str()?)));
    }
    Ok(Some(DtypeArg::Numpy(dt.getattr("name")?.extract()?)))
}

/// Pixel type of `series`, needed only to resolve a NumPy dtype.
fn series_type(reader: &dyn ImageReader, series: usize, dtype: Option<&DtypeArg>) -> PyResult<Option<PixelType>> {
    match dtype {
        Some(DtypeArg::Numpy(_)) => Ok(Some(reader.series_meta(series).map_err(to_py_err)?.pixel_type)),
        _ => Ok(None),
    }
}

fn dtype_error(name: &str, native: PixelType) -> PyErr {
    PyValueError::new_err(format!(
        "dtype {name} is not possible for this image: use its stored dtype {} or float32, or a conversion: {CONVERSIONS}",
        meta::dtype_name(native)
    ))
}

/// Output options. `native` is the stored pixel type the NumPy dtype is
/// compared with; `None` accepts any (checked by the caller after reading).
fn output_spec(
    layout: &str,
    color_order: &str,
    dtype: Option<&DtypeArg>,
    native: Option<PixelType>,
    value_range: Option<(f32, f32)>,
    scale: Option<(f32, f32)>,
    keep_alpha: bool,
) -> PyResult<OutputSpec> {
    let layout = match layout.to_ascii_lowercase().as_str() {
        "hwc" => Layout::Hwc,
        "chw" => Layout::Chw,
        other => return Err(PyValueError::new_err(format!("layout must be 'hwc' or 'chw', not {other:?}"))),
    };
    let color_order = match color_order.to_ascii_lowercase().as_str() {
        "rgb" => ColorOrder::Rgb,
        "bgr" => ColorOrder::Bgr,
        other => return Err(PyValueError::new_err(format!("color_order must be 'rgb' or 'bgr', not {other:?}"))),
    };
    let dtype = match (dtype, value_range, scale) {
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) | (None, Some(_), Some(_)) => {
            return Err(PyValueError::new_err("pass only one of dtype, value_range and scale"));
        }
        (None, Some((min, max)), None) => OutputType::F32Range { min, max },
        (None, None, Some((scale, offset))) => OutputType::F32Scaled { scale, offset },
        (None, None, None) => OutputType::Native,
        (Some(DtypeArg::Output(o)), None, None) => *o,
        (Some(DtypeArg::Numpy(name)), None, None) => match native {
            _ if name == "float32" => OutputType::F32,
            Some(t) if meta::dtype_name(t) != name => return Err(dtype_error(name, t)),
            _ => OutputType::Native,
        },
    };
    Ok(OutputSpec { layout, color_order, dtype, keep_alpha })
}

/// An int or a sequence of ints.
enum OneOrMany<T> {
    One(T),
    Many(Vec<T>),
}

/// An int or a sequence of ints for `what` ("channels" or "samples"),
/// each an index of at most `T::MAX`. Python and NumPy integers (anything
/// with `__index__`) and sequences of them, e.g. lists or 1-D integer
/// arrays, are accepted.
///
/// # Errors
///
/// ValueError for a negative or too large index; TypeError for anything
/// else, including str and bytes.
fn one_or_many<T: TryFrom<u64> + Copy>(v: &Bound<'_, PyAny>, what: &str, max: u64) -> PyResult<OneOrMany<T>> {
    let not_ints = || PyTypeError::new_err(format!("{what} must be an int or a sequence of ints"));
    let not_bool = || PyTypeError::new_err(format!("{what} must be an int or a sequence of ints, not bool"));
    if v.is_instance_of::<PyString>() || v.is_instance_of::<PyBytes>() {
        return Err(not_ints());
    }
    if is_bool(v)? {
        return Err(not_bool());
    }
    if let Some(i) = as_index(v)? {
        return check_index(&i, what, max).map(OneOrMany::One);
    }
    // Sequences, not mappings (a dict would iterate over its keys).
    if !(v.hasattr("__len__")? && v.hasattr("__getitem__")?) || v.hasattr("keys")? {
        return Err(not_ints());
    }
    let mut items = Vec::new();
    for item in v.try_iter().map_err(|_| not_ints())? {
        let item = item?;
        if is_bool(&item)? {
            return Err(not_bool());
        }
        let i = as_index(&item)?.ok_or_else(not_ints)?;
        items.push(check_index(&i, what, max)?);
    }
    Ok(OneOrMany::Many(items))
}

/// True for a Python bool (an int subclass: `True` would pass as index one)
/// or a NumPy bool scalar, found by its type's module and name without
/// importing NumPy: `numpy.bool` (NumPy 2) or `numpy.bool_` (NumPy 1). The
/// items of a bool array are such scalars.
fn is_bool(v: &Bound<'_, PyAny>) -> PyResult<bool> {
    if v.is_instance_of::<PyBool>() {
        return Ok(true);
    }
    let ty = v.get_type();
    Ok(ty.module()?.to_str()? == "numpy" && matches!(ty.name()?.to_str()?, "bool" | "bool_"))
}

/// `operator.index(v)`, or `None` if `v` is not an integer (NumPy arrays
/// other than 0-d ones raise TypeError from `__index__`).
fn as_index<'py>(v: &Bound<'py, PyAny>) -> PyResult<Option<Bound<'py, PyAny>>> {
    if v.is_instance_of::<PyString>() || !v.hasattr("__index__")? {
        return Ok(None);
    }
    match v.call_method0("__index__") {
        Ok(i) => Ok(Some(i)),
        Err(e) if e.is_instance_of::<PyTypeError>(v.py()) => Ok(None),
        Err(e) => Err(e),
    }
}

/// An index of `what` (a Python int) in 0..=`max`.
fn check_index<T: TryFrom<u64>>(i: &Bound<'_, PyAny>, what: &str, max: u64) -> PyResult<T> {
    let noun = what.trim_end_matches('s');
    if i.lt(0)? {
        return Err(PyValueError::new_err(format!("{noun} indexes must be >= 0, got {i}")));
    }
    let too_large = || PyValueError::new_err(format!("{noun} indexes must be <= {max}, got {i}"));
    if i.gt(max)? {
        return Err(too_large());
    }
    T::try_from(i.extract::<u64>()?).map_err(|_| too_large())
}

fn channel_select(channels: Option<&Bound<'_, PyAny>>, samples: Option<&Bound<'_, PyAny>>) -> PyResult<ChannelSelect> {
    let channels = channels.filter(|c| !c.is_none()).map(|c| one_or_many::<u32>(c, "channels", u32::MAX as u64)).transpose()?;
    let samples = samples.filter(|s| !s.is_none()).map(|s| one_or_many::<u8>(s, "samples", u8::MAX as u64)).transpose()?;
    Ok(match (channels, samples) {
        (None, None) => ChannelSelect::All,
        (Some(OneOrMany::One(c)), None) => ChannelSelect::Channel(c),
        (Some(OneOrMany::Many(cs)), None) => ChannelSelect::Channels(cs),
        (Some(OneOrMany::Many(_)), Some(_)) => return Err(PyValueError::new_err("samples need a single channel")),
        (c, Some(s)) => {
            let channel = match c {
                Some(OneOrMany::One(c)) => c,
                _ => 0,
            };
            match s {
                OneOrMany::One(sample) => ChannelSelect::Sample { channel, sample },
                OneOrMany::Many(samples) => ChannelSelect::Samples { channel, samples },
            }
        }
    })
}

/// Region request with width and height defaulting to the rest of the level.
#[allow(clippy::too_many_arguments)]
fn region_request(
    reader: &dyn ImageReader,
    [x, y]: [u64; 2],
    [width, height]: [Option<u64>; 2],
    series: usize,
    level: usize,
    z: u32,
    t: u32,
    channels: ChannelSelect,
    output: OutputSpec,
) -> PyResult<RegionRequest> {
    let l = reader.series_meta(series).and_then(|s| s.level(level)).map_err(to_py_err)?;
    let width = width.unwrap_or(l.size_x.saturating_sub(x));
    let height = height.unwrap_or(l.size_y.saturating_sub(y));
    Ok(RegionRequest { series, level, z, t, channels, region: Region::new(x, y, width, height), output })
}

fn associated_name(kind: &AssociatedKind) -> String {
    match kind {
        AssociatedKind::Label => "label".into(),
        AssociatedKind::Macro => "macro".into(),
        AssociatedKind::Thumbnail => "thumbnail".into(),
        AssociatedKind::Other(name) => name.clone(),
        other => format!("{other:?}").to_lowercase(),
    }
}

fn associated_kind(name: &str) -> AssociatedKind {
    match name.to_ascii_lowercase().as_str() {
        "label" => AssociatedKind::Label,
        "macro" => AssociatedKind::Macro,
        "thumbnail" => AssociatedKind::Thumbnail,
        _ => AssociatedKind::Other(name.into()),
    }
}

// --- Output arrays ------------------------------------------------------------

/// Decodes with `read` into `out` or a new zeroed array of `shape`, with the
/// GIL released. A new array is size-checked first ([`check_size`]); the
/// caller's own `out` is not.
fn fill<'py, F>(
    py: Python<'py>,
    shape: OutputShape,
    out: Option<Bound<'py, PyUntypedArray>>,
    allow_large: bool,
    read: F,
) -> PyResult<Bound<'py, PyAny>>
where
    F: for<'a> FnOnce(PixelViewMut<'a>) -> scopeio::Result<()> + Send,
{
    if out.is_none() {
        check_size(&shape, allow_large)?;
    }
    fn typed<'py, T: Element + Send, F>(
        py: Python<'py>,
        shape: OutputShape,
        out: Option<Bound<'py, PyUntypedArray>>,
        read: F,
    ) -> PyResult<Bound<'py, PyAny>>
    where
        F: for<'a> FnOnce(PixelViewMut<'a>) -> scopeio::Result<()> + Send,
        for<'a> &'a mut [T]: Into<scopeio::PixelSliceMut<'a>>,
    {
        let dims = shape.dims();
        let arr = match out {
            Some(o) => checked_out::<T>(o, dims, shape.pixel_type)?,
            None => PyArray3::<T>::zeros(py, dims, false),
        };
        {
            let mut rw = arr.try_readwrite().map_err(|e| OutputMismatchError::new_err(format!("out is not writeable: {e}")))?;
            let data = rw.as_slice_mut().map_err(|_| OutputMismatchError::new_err("out must be C-contiguous"))?;
            let view = PixelViewMut::contiguous(data, shape.width, shape.height, shape.channels, shape.layout);
            py.detach(|| read(view)).map_err(to_py_err)?;
        }
        Ok(arr.into_any())
    }

    match shape.pixel_type {
        PixelType::U8 => typed::<u8, F>(py, shape, out, read),
        PixelType::I8 => typed::<i8, F>(py, shape, out, read),
        PixelType::U16 => typed::<u16, F>(py, shape, out, read),
        PixelType::I16 => typed::<i16, F>(py, shape, out, read),
        PixelType::U32 => typed::<u32, F>(py, shape, out, read),
        PixelType::I32 => typed::<i32, F>(py, shape, out, read),
        PixelType::F32 => typed::<f32, F>(py, shape, out, read),
        PixelType::F64 => typed::<f64, F>(py, shape, out, read),
        other => Err(UnsupportedVariantError::new_err(format!("pixel type {other:?}"))),
    }
}

fn checked_out<'py, T: Element>(out: Bound<'py, PyUntypedArray>, dims: [usize; 3], pixel_type: PixelType) -> PyResult<Bound<'py, PyArray3<T>>> {
    if out.shape() != dims {
        return Err(OutputMismatchError::new_err(format!("out has shape {:?}, expected {dims:?}", out.shape())));
    }
    let found = out.dtype().to_string();
    out.cast_into::<PyArray3<T>>()
        .map_err(|_| OutputMismatchError::new_err(format!("out has dtype {found}, expected {}", meta::dtype_name(pixel_type))))
}

/// Moves an owned image into a NumPy array without copying.
fn image_to_array(py: Python<'_>, img: ImageBuf) -> PyResult<Bound<'_, PyAny>> {
    fn arr<T: Element>(py: Python<'_>, dims: [usize; 3], v: Vec<T>) -> PyResult<Bound<'_, PyAny>> {
        let a = Array3::from_shape_vec(dims, v).map_err(|e| PyValueError::new_err(e.to_string()))?;
        Ok(a.into_pyarray(py).into_any())
    }
    let dims = img.shape();
    match img.data {
        PixelBuf::U8(v) => arr(py, dims, v),
        PixelBuf::I8(v) => arr(py, dims, v),
        PixelBuf::U16(v) => arr(py, dims, v),
        PixelBuf::I16(v) => arr(py, dims, v),
        PixelBuf::U32(v) => arr(py, dims, v),
        PixelBuf::I32(v) => arr(py, dims, v),
        PixelBuf::F32(v) => arr(py, dims, v),
        PixelBuf::F64(v) => arr(py, dims, v),
        other => Err(UnsupportedVariantError::new_err(format!("pixel type {:?}", other.pixel_type()))),
    }
}

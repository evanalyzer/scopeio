//! # scopeio Python bindings
//!
//! The `scopeio._scopeio` extension module: opens files with the Rust
//! reader and returns NumPy arrays and read-only metadata objects. The
//! Python package `scopeio` (python/scopeio) re-exports it.
//!
//! Reads release the GIL, so Python threads decode tiles in parallel on one
//! shared [`Reader`].
//!
//! The module is declared safe without the GIL (free-threaded CPython,
//! 3.14t): nothing relies on the GIL for exclusion. [`Reader`] is frozen
//! and keeps its state in a `Mutex` and a `PyOnceLock`, the size limit of
//! reads is an atomic, metadata records are frozen and immutable, and
//! rust-numpy guards its array borrow flags with a mutex, so two reads
//! into the same `out` array fail cleanly instead of racing. As with the
//! GIL (reads release it), Python code that touches an `out` array while a
//! read fills it races on that memory.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-30
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

mod meta;
mod reader;

use std::path::PathBuf;

use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;

use crate::reader::Reader;

create_exception!(scopeio, ScopeioError, PyException, "Base class of all scopeio errors (I/O errors are raised as OSError).");
create_exception!(scopeio, UnsupportedFormatError, ScopeioError, "No reader recognises the file.");
create_exception!(
    scopeio,
    UnsupportedVariantError,
    ScopeioError,
    "The format is recognised, but the file uses a feature this reader does not implement."
);
create_exception!(scopeio, CorruptFileError, ScopeioError, "The file content is invalid or truncated.");
create_exception!(scopeio, OutOfRangeError, ScopeioError, "A series, level, tile, region, plane, channel or sample index is out of range.");
create_exception!(
    scopeio,
    MissingMetadataError,
    ScopeioError,
    "The operation needs metadata the file does not record (e.g. the physical pixel size)."
);
create_exception!(scopeio, OutputMismatchError, ScopeioError, "An output array has the wrong dtype, shape or memory layout.");

/// Converts a scopeio error into the matching Python exception.
pub(crate) fn to_py_err(e: scopeio::Error) -> PyErr {
    use scopeio::Error;
    match e {
        // FileNotFoundError, PermissionError, ... as for Python's open().
        Error::Io(io) => io.into(),
        Error::UnsupportedFormat(m) => UnsupportedFormatError::new_err(m),
        Error::UnsupportedVariant(m) => UnsupportedVariantError::new_err(m),
        Error::Corrupt(m) => CorruptFileError::new_err(m),
        Error::OutOfRange(m) => OutOfRangeError::new_err(m),
        Error::TypeMismatch(m) => OutputMismatchError::new_err(m),
        Error::MissingMetadata(m) => MissingMetadataError::new_err(m),
        other => ScopeioError::new_err(other.to_string()),
    }
}

/// Opens an image file or folder (OME-Zarr) and returns a [`Reader`].
///
/// The format is detected from the content. `max_open_files` bounds the
/// file handles a multi-file format keeps open.
#[pyfunction]
#[pyo3(signature = (path, *, max_open_files = 64))]
fn open(py: Python<'_>, path: PathBuf, max_open_files: usize) -> PyResult<Reader> {
    Reader::open(py, path, max_open_files)
}

/// Detects the format of a file from its content: the format id (e.g.
/// `"OmeTiff"`), or `None` if no reader recognises it.
#[pyfunction]
fn probe(py: Python<'_>, path: PathBuf) -> PyResult<Option<String>> {
    let id = py.detach(|| scopeio::probe(&path)).map_err(to_py_err)?;
    Ok(id.map(|id| format!("{id:?}")))
}

/// Formats this build can read.
#[pyfunction]
fn supported_formats(py: Python<'_>) -> PyResult<Vec<Py<meta::FormatInfo>>> {
    scopeio::supported_formats().iter().map(|f| meta::FormatInfo::new(py, f)).collect()
}

#[pymodule(gil_used = false)]
fn _scopeio(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_function(wrap_pyfunction!(open, m)?)?;
    m.add_function(wrap_pyfunction!(probe, m)?)?;
    m.add_function(wrap_pyfunction!(supported_formats, m)?)?;
    m.add_function(wrap_pyfunction!(reader::_set_max_default_bytes, m)?)?;
    m.add("MAX_DEFAULT_BYTES", reader::MAX_DEFAULT_BYTES)?;
    m.add_class::<Reader>()?;
    meta::register(m)?;
    m.add("ScopeioError", py.get_type::<ScopeioError>())?;
    m.add("UnsupportedFormatError", py.get_type::<UnsupportedFormatError>())?;
    m.add("UnsupportedVariantError", py.get_type::<UnsupportedVariantError>())?;
    m.add("CorruptFileError", py.get_type::<CorruptFileError>())?;
    m.add("OutOfRangeError", py.get_type::<OutOfRangeError>())?;
    m.add("OutputMismatchError", py.get_type::<OutputMismatchError>())?;
    m.add("MissingMetadataError", py.get_type::<MissingMetadataError>())?;
    Ok(())
}

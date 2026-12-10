# Copyright 2026 Joachim Danmayr.
# Licensed under the PolyForm Noncommercial License 1.0.0.
# See LICENSE and NOTICE; commercial licenses on request.
"""Type stubs of the scopeio extension module."""

import os
from types import TracebackType
from typing import Any, Final, Literal, Sequence, SupportsIndex, final

import numpy as np
import numpy.typing as npt

__all__ = [
    "ChannelMeta",
    "CorruptFileError",
    "DetectorMeta",
    "DichroicMeta",
    "ElectronMicroscopyMeta",
    "EnvironmentMeta",
    "ExperimenterMeta",
    "FilterMeta",
    "FormatInfo",
    "LevelMeta",
    "MAX_DEFAULT_BYTES",
    "LightSourceMeta",
    "MassSpectrometryMeta",
    "MicroscopeMeta",
    "MissingMetadataError",
    "ObjectiveMeta",
    "OriginalMeta",
    "OutOfRangeError",
    "OutputMismatchError",
    "PhysicalSize",
    "PlaneMeta",
    "PlateMeta",
    "Position",
    "Reader",
    "Roi",
    "ScopeioError",
    "SeriesMeta",
    "Shape",
    "UnsupportedFormatError",
    "UnsupportedVariantError",
    "WellSample",
    "__version__",
    "open",
    "probe",
    "supported_formats",
]

__version__: str
MAX_DEFAULT_BYTES: Final[int]
"""Largest array a read allocates without allow_large=True (2 GiB).

Read-only: a copy of the limit, so assigning to it changes nothing. To read
more, pass allow_large=True or your own out= array.
"""

_Path = str | os.PathLike[str]
_Layout = Literal["hwc", "chw"]
_ColorOrder = Literal["rgb", "bgr"]
# A conversion name ("native", "normalized", "significant_bits",
# "normalized_shifted") or a NumPy dtype: float32 or the stored dtype.
_DType = str | npt.DTypeLike
# Channel or sample indexes: Python or NumPy ints, sequences or 1-D arrays of them.
_Indexes = SupportsIndex | Sequence[SupportsIndex] | npt.NDArray[np.integer[Any]]
_DTypeName = Literal["uint8", "int8", "uint16", "int16", "uint32", "int32", "float32", "float64"]

def open(path: _Path, *, max_open_files: int = 64) -> Reader:
    """Opens an image file or folder (OME-Zarr); the format is detected from the content."""

def probe(path: _Path) -> str | None:
    """Format id of a file (e.g. "OmeTiff"), or None if no reader recognises it."""

def supported_formats() -> list[FormatInfo]:
    """Formats this build can read."""

# --- Errors -------------------------------------------------------------------

class ScopeioError(Exception): ...
class UnsupportedFormatError(ScopeioError): ...
class UnsupportedVariantError(ScopeioError): ...
class CorruptFileError(ScopeioError): ...
class OutOfRangeError(ScopeioError): ...
class OutputMismatchError(ScopeioError): ...
class MissingMetadataError(ScopeioError): ...

# --- Reader -------------------------------------------------------------------

@final
class Reader:
    """An open image file. Reads release the GIL; share one reader between threads."""

    def __new__(cls, path: str | os.PathLike[str], max_open_files: int = 64) -> Reader: ...
    @property
    def path(self) -> str: ...
    @property
    def format(self) -> FormatInfo: ...
    @property
    def series(self) -> tuple[SeriesMeta, ...]: ...
    @property
    def series_count(self) -> int: ...
    @property
    def plates(self) -> tuple[PlateMeta, ...]: ...
    @property
    def associated_images(self) -> list[str]: ...
    @property
    def closed(self) -> bool: ...
    def plane_meta(self, series: int = 0, *, c: int = 0, z: int = 0, t: int = 0) -> PlaneMeta: ...
    def original_metadata(self, series: int = 0) -> OriginalMeta: ...
    def read_region(
        self,
        x: int = 0,
        y: int = 0,
        width: int | None = None,
        height: int | None = None,
        *,
        series: int = 0,
        level: int = 0,
        z: int = 0,
        t: int = 0,
        channels: _Indexes | None = None,
        samples: _Indexes | None = None,
        layout: _Layout = "hwc",
        color_order: _ColorOrder = "rgb",
        dtype: _DType | None = None,
        value_range: tuple[float, float] | None = None,
        scale: tuple[float, float] | None = None,
        keep_alpha: bool = False,
        out: npt.NDArray[Any] | None = None,
        allow_large: bool = False,
    ) -> npt.NDArray[Any]:
        """Reads a region into an array of shape (H, W, C) ("hwc") or (C, H, W) ("chw")."""

    def read_tile(
        self,
        tile_x: int,
        tile_y: int,
        *,
        series: int = 0,
        level: int = 0,
        z: int = 0,
        t: int = 0,
        channels: _Indexes | None = None,
        samples: _Indexes | None = None,
        layout: _Layout = "hwc",
        color_order: _ColorOrder = "rgb",
        dtype: _DType | None = None,
        value_range: tuple[float, float] | None = None,
        scale: tuple[float, float] | None = None,
        keep_alpha: bool = False,
        out: npt.NDArray[Any] | None = None,
        allow_large: bool = False,
    ) -> npt.NDArray[Any]:
        """Reads exactly one native tile."""

    def output_shape(
        self,
        x: int = 0,
        y: int = 0,
        width: int | None = None,
        height: int | None = None,
        *,
        series: int = 0,
        level: int = 0,
        z: int = 0,
        t: int = 0,
        channels: _Indexes | None = None,
        samples: _Indexes | None = None,
        layout: _Layout = "hwc",
        color_order: _ColorOrder = "rgb",
        dtype: _DType | None = None,
        value_range: tuple[float, float] | None = None,
        scale: tuple[float, float] | None = None,
        keep_alpha: bool = False,
        allow_large: bool = False,
    ) -> tuple[tuple[int, int, int], _DTypeName]:
        """Shape and dtype name of what read_region returns for the same arguments."""

    def read_associated(
        self,
        name: str,
        *,
        layout: _Layout = "hwc",
        color_order: _ColorOrder = "rgb",
        dtype: _DType | None = None,
        value_range: tuple[float, float] | None = None,
        scale: tuple[float, float] | None = None,
        keep_alpha: bool = False,
    ) -> npt.NDArray[Any]:
        """Reads an associated image ("label", "macro", "thumbnail", ...).

        A NumPy dtype that doesn't match the stored one is reported after reading.
        """

    def read_plane(
        self, series: int = 0, level: int = 0, *, c: int = 0, z: int = 0, t: int = 0, allow_large: bool = False
    ) -> npt.NDArray[Any]:
        """Reads a whole plane of a level (channel c with its colour samples) as (H, W, C)."""

    def thumbnail(self, max_side: int, *, series: int = 0) -> npt.NDArray[Any]:
        """Overview image (every channel, z 0, t 0) whose longer side is max_side pixels, as (H, W, C)."""

    def level_for_resolution(self, nm_per_px: float, *, series: int = 0) -> tuple[int, float]:
        """(level, scale): the coarsest level not coarser than nm_per_px and the factor still to apply."""

    def close(self) -> None: ...
    def __enter__(self) -> Reader: ...
    def __exit__(
        self, exc_type: type[BaseException] | None, exc: BaseException | None, tb: TracebackType | None
    ) -> bool: ...

# --- Metadata -------------------------------------------------------------------
# Read-only records; lengths in nanometres, times in seconds. Fields are None
# when the file does not record them.

class _Record:
    def to_dict(self) -> dict[str, Any]: ...

@final
class FormatInfo(_Record):
    id: str
    name: str
    reader_version: str
    crate_version: str
    extensions: list[str]
    file_names: list[str]
    opens_folder: bool
    def matches_name(self, name: str) -> bool: ...

@final
class PhysicalSize(_Record):
    x_nm: float | None
    y_nm: float | None
    z_nm: float | None

@final
class Position(_Record):
    x_nm: float | None
    y_nm: float | None
    z_nm: float | None

@final
class LevelMeta(_Record):
    size_x: int
    size_y: int
    tile: tuple[int, int] | None
    downsample: float
    def tile_size(self) -> tuple[int, int]: ...
    def tile_counts(self) -> tuple[int, int]: ...
    def from_level0(self, x: int, y: int, width: int, height: int) -> tuple[int, int, int, int]:
        """Level-0 region to this level's pixels (rounded outward, clipped to the level)."""
    def to_level0(self, x: int, y: int, width: int, height: int) -> tuple[int, int, int, int]:
        """Region in this level's pixels to level-0 pixels (rounded outward)."""

@final
class MicroscopeMeta(_Record):
    manufacturer: str | None
    model: str | None
    serial_number: str | None
    kind: str | None

@final
class ObjectiveMeta(_Record):
    manufacturer: str | None
    model: str | None
    magnification: float | None
    numerical_aperture: float | None
    immersion: str | None
    correction: str | None
    working_distance_nm: float | None
    refractive_index: float | None

@final
class DetectorMeta(_Record):
    manufacturer: str | None
    model: str | None
    serial_number: str | None
    kind: str | None

@final
class LightSourceMeta(_Record):
    manufacturer: str | None
    model: str | None
    serial_number: str | None
    kind: str | None
    subtype: str | None
    laser_medium: str | None
    wavelength_nm: float | None
    power_mw: float | None
    attenuation: float | None

@final
class FilterMeta(_Record):
    manufacturer: str | None
    model: str | None
    kind: str | None
    filter_wheel: str | None
    cut_in_nm: float | None
    cut_out_nm: float | None
    transmittance: float | None

@final
class DichroicMeta(_Record):
    manufacturer: str | None
    model: str | None

@final
class ChannelMeta(_Record):
    name: str | None
    color: tuple[int, int, int, int] | None
    excitation_wavelength_nm: float | None
    emission_wavelength_nm: float | None
    fluor: str | None
    contrast_method: str | None
    pinhole_size_nm: float | None
    exposure_s: float | None
    detector_gain: float | None
    mz: float | None
    detector_offset: float | None
    binning: tuple[int, int] | None
    zoom: float | None
    detector: DetectorMeta | None
    light_source: LightSourceMeta | None
    excitation_filters: tuple[FilterMeta, ...]
    emission_filters: tuple[FilterMeta, ...]
    dichroic: DichroicMeta | None
    lut: npt.NDArray[np.uint16] | None

@final
class EnvironmentMeta(_Record):
    temperature_c: float | None
    co2_fraction: float | None
    humidity_fraction: float | None
    air_pressure_mbar: float | None

@final
class ExperimenterMeta(_Record):
    first_name: str | None
    last_name: str | None
    email: str | None
    institution: str | None
    user_name: str | None

@final
class ElectronMicroscopyMeta(_Record):
    accelerating_voltage_v: float | None
    magnification: float | None
    camera_length_mm: float | None
    convergence_semi_angle_mrad: float | None
    mode: Literal["tem", "stem", "diffraction", "sem"] | None
    spot_size: int | None
    defocus_nm: float | None
    electrons_per_count: float | None
    working_distance_mm: float | None
    probe_current_na: float | None

@final
class MassSpectrometryMeta(_Record):
    technique: Literal["sims", "maldi", "la-icp-ms"] | None
    polarity: Literal["positive", "negative"] | None
    primary_ion: str | None
    primary_energy_ev: float | None
    probe_current_na: float | None
    analyzer: str | None

@final
class Shape(_Record):
    geometry: dict[str, Any]
    label: str | None
    c: int | None
    z: int | None
    t: int | None

@final
class Roi(_Record):
    name: str | None
    shapes: tuple[Shape, ...]

@final
class SeriesMeta(_Record):
    name: str | None
    description: str | None
    acquisition_date: str | None
    size_c: int
    size_z: int
    size_t: int
    pixel_type: _DTypeName
    significant_bits: int | None
    samples_per_pixel: int
    levels: tuple[LevelMeta, ...]
    physical_size: PhysicalSize
    time_increment_s: float | None
    channels: tuple[ChannelMeta, ...]
    objective: ObjectiveMeta | None
    microscope: MicroscopeMeta | None
    environment: EnvironmentMeta | None
    experimenter: ExperimenterMeta | None
    electron_microscopy: ElectronMicroscopyMeta | None
    mass_spectrometry: MassSpectrometryMeta | None
    project: str | None
    dataset: str | None
    stage_position: Position | None
    rois: tuple[Roi, ...]
    @property
    def width(self) -> int: ...
    @property
    def height(self) -> int: ...

@final
class PlaneMeta(_Record):
    delta_t_s: float | None
    exposure_s: float | None
    position: Position | None

@final
class WellSample(_Record):
    row: int
    col: int
    field: int
    series: int
    position: Position | None

@final
class PlateMeta(_Record):
    name: str | None
    rows: int
    cols: int
    wells: tuple[WellSample, ...]

@final
class OriginalMeta(_Record):
    pairs: list[tuple[str, str]]
    documents: list[tuple[str, str]]

# Copyright 2026 Joachim Danmayr.
# Licensed under the PolyForm Noncommercial License 1.0.0.
# See LICENSE and NOTICE; commercial licenses on request.
"""Fast, low-footprint reader for microscopy and whole-slide images.

>>> import scopeio
>>> with scopeio.open("slide.svs") as r:
...     s = r.series[0]
...     img = r.read_region(0, 0, 1024, 1024)   # numpy array (H, W, C)

Reads release the GIL: share one reader between threads to decode tiles in
parallel. Metadata uses fixed units: lengths in nanometres, times in seconds.
"""

from ._scopeio import (
    ChannelMeta,
    CorruptFileError,
    DetectorMeta,
    DichroicMeta,
    ElectronMicroscopyMeta,
    EnvironmentMeta,
    ExperimenterMeta,
    FilterMeta,
    FormatInfo,
    LevelMeta,
    MAX_DEFAULT_BYTES,
    LightSourceMeta,
    MassSpectrometryMeta,
    MicroscopeMeta,
    MissingMetadataError,
    ObjectiveMeta,
    OriginalMeta,
    OutOfRangeError,
    OutputMismatchError,
    PhysicalSize,
    PlaneMeta,
    PlateMeta,
    Position,
    Reader,
    Roi,
    ScopeioError,
    SeriesMeta,
    Shape,
    UnsupportedFormatError,
    UnsupportedVariantError,
    WellSample,
    __version__,
    open,
    probe,
    supported_formats,
)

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

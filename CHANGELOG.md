# Changelog

All notable changes to scopeio. Earlier history (TIFF core, OME-Zarr,
whole-slide, vendor and HCS formats up to Zeiss Xradia XRM) is in the git
log.

## Unreleased

### Added

- Python bindings (`bindings/python`, package `scopeio` on PyPI):
  - `open()`, `probe()`, `supported_formats()` and a `Reader` with
    `read_region`, `read_tile` and `read_associated` returning NumPy
    arrays: all layouts, colour orders, channel/sample selections and
    dtype conversions of the Rust API, and an optional `out=` buffer.
  - Every channel is read unless `channels` is given, like
    `ChannelSelect::All`. `channels=` and `samples=` take Python or NumPy
    ints, sequences or 1-D integer arrays; a negative or too large index
    raises `ValueError` naming it, and a bool (Python or NumPy) raises
    `TypeError`.
  - `dtype=` takes a conversion name (`"native"`, `"normalized"`,
    `"significant_bits"`, `"normalized_shifted"`) or a NumPy dtype:
    float32 or the image's stored dtype.
  - A read that would allocate more than `scopeio.MAX_DEFAULT_BYTES`
    (2 GiB) raises `MemoryError` before allocating unless
    `allow_large=True` is passed (`read_region()` defaults to the whole
    level, tens of GB on a slide); reads into `out=` are not checked.
    `MAX_DEFAULT_BYTES` is read-only.
  - The `ImageReaderExt` shortcuts `read_plane`, `thumbnail` and
    `level_for_resolution`, and `LevelMeta.from_level0` / `to_level0`.
  - Read-only metadata classes with `to_dict()`, and a `ScopeioError`
    exception hierarchy (with `MissingMetadataError`).
  - Reads release the GIL, so threads sharing one reader decode in
    parallel; the module also runs without the GIL on free-threaded
    CPython. Readers can be pickled (not once closed).
  - abi3 wheels (CPython 3.10+) for Linux x86_64/aarch64 (glibc and
    musl), macOS x86_64/arm64 and Windows x64, plus free-threaded CPython
    3.14t wheels for Linux x86_64/aarch64, macOS arm64 and Windows x64,
    are built in CI and published to PyPI with each release tag. The crate
    and the bindings share the version through `[workspace.package]`.

## 0.2.0 - 2026-12-10

### Breaking changes

- `ChannelSelect::default()` is now the new `ChannelSelect::All` (was
  `Channel(0)`), so `RegionRequest::new` and `RegionRequest::default()`
  read every channel of the series. For single-channel files nothing
  changes; for multichannel files set `channels = ChannelSelect::Channel(0)`
  to keep the old output.
- `open`, `open_with` and `probe` take `impl AsRef<Path>`, so
  `scopeio::open("image.ome.tif")` works. Calls that passed `&Path`,
  `&PathBuf` or `PathBuf` compile unchanged; `open(s.as_ref())` no longer
  infers its target type: drop the `.as_ref()`.
- `OpenOptions::mmap` is removed. Memory mapping was never implemented and
  setting it only made `open_with` fail with `UnsupportedVariant`; delete
  the assignment. It will return as an option once it works.

### Added

- `ChannelSelect::All`: every channel of the series, each with all its
  samples (an RGB image gives 3 output channels, a 4-channel fluorescence
  image 4). Same decoding path and output as `Channels(0..size_c)`.
- Builder-style requests: `RegionRequest::region(x, y, w, h)` and
  `TileRequest::tile(tx, ty)` with chained by-value setters (`series`,
  `level`, `z`, `t`, `plane`, `at_plane`, `channel`, `channels`, `samples`,
  `all_channels`, `output`, `layout`, `hwc`, `chw`, `color_order`, `bgr`,
  `dtype`, `f32`, `f32_normalized`, `keep_alpha`); the output setters also
  on `OutputSpec` (`OutputSpec::default().chw().f32_normalized()`). The
  public fields and `RegionRequest::new` are unchanged. `plane(p)` sets
  only z and t and leaves the channel selection alone, so
  `.all_channels().plane(p)` and `.plane(p).all_channels()` give the same
  request; `at_plane(p)` sets z and t and selects channel `p.c` alone,
  replacing any earlier selection. (Changed during this release cycle,
  where `plane` also selected `p.c`; not a change against 0.1.0.)
- `Region::from_level0(region, &LevelMeta)` and
  `Region::to_level0(&LevelMeta)` convert between level-0 pixels and
  pixels of a pyramid level, using `downsample` and rounding outward so
  the result covers the original. Documented that a request's region is
  in pixels of the requested level (OpenSlide uses level-0 coordinates),
  and that a level-0 region entirely outside the level clips to zero width
  or height, which `read_region` rejects (check `width == 0 || height == 0`).
- Crate docs: the index type scheme of the public API (`usize` series
  and levels, `u32` c / z / t and tiles, `u64` pixel coordinates, `u8`
  samples), and on `RegionRequest` / `TileRequest` how `Plane { c, z, t }`
  maps to `z`, `t` and `channels`. The API already followed the scheme;
  no type changed.
- `PixelBuf::as_u8()`, `as_i8()`, `as_u16()`, `as_i16()`, `as_u32()`,
  `as_i32()`, `as_f32()`, `as_f64()`: borrow the samples as the expected
  type (`None` for another type).
- Optional `ndarray` feature (off by default): `ImageBuf::into_ndarray::<T>()`
  returns an `ndarray::Array3<T>` of shape `[H, W, C]` or `[C, H, W]`
  (following `layout`) without copying; `scopeio::ndarray` re-exports the
  crate. New optional dependency `ndarray` 0.17 (MIT OR Apache-2.0).
- "Channels and samples" section in the README and crate docs: channel vs
  sample, `size_c` and `samples_per_pixel` for an RGB slide and a
  4-channel fluorescence image, and what `ChannelSelect::All` returns.
- `ImageReaderExt`, implemented for every `ImageReader`: `read_plane`
  (a whole plane of a level), `thumbnail` (the smallest sufficient level
  or the stored thumbnail, box-filtered to a given longer side) and
  `level_for_resolution` (the level for a target pixel size and the
  remaining scale factor;
  `OutOfRange` for a series without levels). `thumbnail` streams the
  level through the box filter in bands of rows (one row of tiles, or
  about 32 MiB), so memory is about one band plus the thumbnail whatever
  the level's size: a large image without a pyramid (e.g. a 20000 x 20000
  RGB TIFF) gets a thumbnail too. `THUMBNAIL_MAX_BYTES` (256 MiB) caps band
  plus thumbnail, no longer the whole level; the name stays. The stored
  thumbnail is used only if its aspect ratio is within 1 % of level 0's,
  so a cropped or padded one (or an overview of the whole glass slide)
  no longer replaces the image.
- `Error::MissingMetadata`, returned when an operation needs metadata the
  file lacks (the physical pixel size for `level_for_resolution`).
- The README examples are complete programs and compiled as doc tests
  (with the `ndarray` feature, as in `cargo test --all-features`).
- Mass spectrometry imaging settings: `SeriesMeta::mass_spectrometry` with
  the new `MassSpectrometryMeta` (technique, ion polarity, primary ion,
  primary energy, probe current, analyser), `MassSpectrometryTechnique`
  (SIMS, MALDI, LA-ICP-MS) and `Polarity`; `ChannelMeta::mz` holds the
  mass-to-charge ratio of a channel. Filled by the NanoSIMS reader:
  technique, m/z per channel, primary ion and its impact energy (the
  current unit and the ion polarity are not identified yet).
- CAMECA NanoSIMS reader (`nanosims`): `.im` image files (NanoSIMS 50 /
  50L, IMS), both byte orders, 16- and 32-bit counts; masses as channels
  (labels, `SE` detector, m/z), frames as time points, pixel size from the
  raster, dwell time as exposure, acquisition date, stage position and
  user; mass, trolley and counting time per channel in the original
  metadata. Clean-room from own analysis of sample files; checked against
  the `sims` Python package as a black box (new oracle
  `tests/scripts/oracle_sims.py`, samples via
  `tests/scripts/fetch_nanosims.py`). Fuzz target `nanosims`.

### Fixed

- TIFF-based readers (SVS, LSM, NDPI, QPTIFF, SCN, Philips, BIF, VSI
  thumbnail): an uncompressed label, macro or thumbnail whose size exceeds
  the bytes its strips or tiles store in the file is refused as `Corrupt`
  before its buffer is allocated. A fuzzed LSM file claiming a 143523882 x
  2 px thumbnail in 12 bytes decoded 861 MB of zeros for 5 s (over the
  fuzzer's 30 s limit under the sanitizer); it is now a regression input.
- `scopeio_info` example: multichannel files failed with `TypeMismatch`
  since `ChannelSelect::All` became the default; it sizes its buffer for
  one channel again.
- IN Cell reader, MetaXpress 6.7 `.xdce` files (IN Carta layout): channels
  were unnamed and are now named after their filters. The exposure is now
  read per image, and MetaXpress's `time="14" unit=".89"` as 14.89 ms (was
  14 ms). Pixel reading was already correct and is now tested plane by plane
  against the TIFF files of Zenodo record 24465906.

### Security

- **Upgrade from 0.1.0 if you open files from untrusted sources.** In
  0.1.0, a crafted file could crash the whole process with a stack
  overflow while its JSON metadata was parsed: OME-Zarr (`.zattrs`,
  `.zarray`, `zarr.json`), Micro-Manager, ScanImage and Panta Rhei files.
  A `"$serde_json::private::RawValue"` key bypassed serde_json's nesting
  limit (RUSTSEC-2026-0650). The abort cannot be caught with
  `catch_unwind`. 0.2.0 requires serde_json 1.0.157 (was any 1.x), which
  fixes it; with 0.1.0, `cargo update -p serde_json` to 1.0.157 or later
  closes the hole too. The other advisories of that serde_json release
  (RUSTSEC-2026-0649, RawValue from a Map; RUSTSEC-2026-0659, bool map
  keys) do not affect scopeio, which parses into `Value` only.

## 0.1.0 - 2026-11-29

### Changed

- **License:** scopeio is now licensed under the PolyForm Noncommercial
  License 1.0.0 (was AGPL-3.0-only with the EVAnalyzer exception, which is
  removed). Noncommercial use, including by universities and public research
  organizations, stays free; commercial use needs a commercial license from
  the copyright holder. Versions up to 0.0.0-alpha.7 remain available under
  AGPL. Contributor License Agreement version 2.0.
- hayro-jpeg2000 0.5 (built without default features, dropping the `image`
  and `moxcms` dependencies): large JPEG 2000 images decode about 14 %
  faster, Aperio 33003 tiles about 12 %. The decoder now converts YCbCr
  codestreams with subsampled chroma itself; the TIFF reader no longer
  converts those a second time.

### Added

- Electron microscope settings: `SeriesMeta::electron_microscopy` with the
  new `ElectronMicroscopyMeta` (accelerating voltage, nominal
  magnification, camera length, convergence semi-angle, mode, spot size,
  defocus, electrons per count, SEM working distance and probe current)
  and `ElectronMicroscopyMode` (TEM, STEM, diffraction, SEM); fields follow
  NeXus `NXem` and the HyperSpy conventions. Filled by the Panta Rhei and
  Gatan DM3 / DM4 readers (`Microscope Info`: voltage, nominal
  magnification, spot size; TEM imaging and SEM scanning modes, SEM working
  distance and probe current); other readers leave it empty for now.
- RosettaSciIO is a black-box oracle for Gatan DM3 / DM4 too (pixels and
  the `Microscope Info` tag values).
- CEOS Panta Rhei reader (`prz`): electron microscopy `.prz` files (ZIP of
  NumPy arrays with JSON metadata); stored, deflated and ZIP64 archives,
  2-D images and frame stacks, pixel size from the device calibration,
  acquisition time, exposure, stage position, microscope, camera and
  acquisition session; per-frame time, exposure and stage position as
  plane metadata. Checked against RosettaSciIO as a black box.
- Instrument, environment and owner metadata modelled on OME 2016-06:
  `SeriesMeta::{microscope, environment, experimenter, project, dataset}`;
  `ObjectiveMeta::{correction, working_distance_nm, refractive_index}`;
  `ChannelMeta::{zoom, detector, light_source, excitation_filters,
  emission_filters, dichroic}`, with the new `MicroscopeMeta`,
  `DetectorMeta`, `LightSourceMeta`, `FilterMeta`, `DichroicMeta`,
  `EnvironmentMeta` and `ExperimenterMeta`. Filled from OME-XML (OME-TIFF,
  companion and standalone OME-XML files); other readers leave them empty
  for now.
- Philips TIFF reader (`philips`): pyramid levels with the tile padding
  removed (true sizes from the pixel spacings), sparse tiles as white,
  label and macro from the XML JPEGs or TIFF directories, barcode, date and
  all XML attributes.
- ScanImage TIFF reader (`scanimage`): releases 3.x to 2023 (all five
  metadata layouts); channels, z and time from the acquisition settings,
  flyback frames skipped, stopped stacks keep their complete slices,
  multi-ROI pages as one series per region, pixel sizes, frame times.
- Bruker Prairie View reader (`prairie`): z series, timed and
  brightness-over-time sequences, single- and multi-page TIFF files,
  bidirectional z, pixel sizes, z step, frame times.
- Fuzz targets for the three readers; `tests/scripts/fetch_gin.py` for the
  CatalystNeuro optical physiology test files.

- Hamamatsu DCIMG reader (`dcimg`): version 7 and 0x1000000 files, frames
  as time points read straight from the file, frame time stamps, camera
  model / serial / sub-array, the ORCA-Flash4.0 stored pixels restored per
  frame.
- AmiraMesh / Avizo reader (`amira`): 2D / 3D lattice fields, BINARY
  (both byte orders) and ASCII data, HxZip and HxByteRLE, all integer and
  float types, vector components and label fields as channels, pixel size
  in the file's unit.
- AVI reader (`avi` feature): uncompressed (8-bit palette, 16/24/32-bit,
  `Y800` gray), MSRLE (RLE8 / RLE4 with delta frames) and Motion JPEG
  (also without Huffman tables) video streams; OpenDML files above 1 GB
  (`indx` / `ix##`, `RIFF AVIX`); `idx1` with relative or absolute
  offsets, or a scan of `movi`; dropped frames. Motion JPEG is lossy and
  not suited to quantitative intensity analysis. Inter-frame codecs are
  rejected with a hint to convert the file.
- Fuzz targets (`fuzz/`, cargo-fuzz) for the TIFF core, OME-TIFF, NDPI,
  ND2, CZI, VSI, LIF, Imaris / HDF5, DICOM, compound files (ZVI, OIB,
  Xradia), AVI and OME-Zarr, seeded from `tests/data` (`fuzz/seed.py`).
- Corrupt-input tests for TIFF, OME-TIFF, ND2, VSI, Operetta and OME-Zarr
  (multi-file datasets through `corrupt_tree_sweep`).
- CI (`.github/workflows/ci.yml`): format, clippy, tests, every feature on
  its own (cargo-hack), cargo-deny, a one-minute run of each fuzz target and
  line coverage.
- `extract_region` example: one region as an 8-bit PGM / PPM.
- Crate metadata (description, repository, keywords); the package ships the
  library, examples and licence files only.
- Keller Lab Block reader (`klb`): bzip2 / uncompressed blocks, all
  channels and time points of a file.
- NRRD reader (`nrrd`): attached and detached headers; raw, gzip, ASCII
  and hex encodings; axis roles from `kinds`.
- MetaXpress HTD reader (`metaxpress`), Yokogawa CV7000 / CV8000 reader
  (`cv7000`), Opera Flex (`flex`), Gatan DigitalMicrograph DM3 / DM4
  (`gatan`), Becker & Hickl SDT (`sdt`), IN Cell Analyzer (`incell`),
  Imspector OBF (`obf`) and ICS (`ics`) readers.

### Changed

- TIFF images can fill chunks that are not stored with a background
  value (`TiffImage::empty_fill`); slide associated images may be JPEG
  streams held in memory.
- Test harness: a divergence entry that only names ignored fields means
  "identical apart from these fields".
- Performance: SDT ZIP blocks are inflated per requested region and kept
  plane by plane (64 x 64 crop of a 2 GB block: 0.10 s / 49 MiB instead of
  0.99 s / 2 GiB; a full read 3.6 s instead of 17 s); compressed HDF5
  chunks of several z planes are cached when a plane's chunks of all
  channels fit in 64 MiB (BigDataViewer HisYFP-SPIM 10.6 s instead of
  78 s), uncompressed chunks are read one plane at a time (an Imaris file
  of 47 planes: 0.017 s instead of 0.042 s); short uncompressed rows (under
  8 KiB) of TIFF, LIF, ICS / NRRD / AmiraMesh and contiguous HDF5 data are
  read in 256 KiB bands instead of one system call per row (414 MB OME-TIFF:
  0.045 s instead of 0.078 s CPU; a 227 MB AmiraMesh tomogram 0.027 s instead
  of 0.075 s).

- The BMP reader's DIB header, colour table, bit mask and RLE code moved
  to a module shared with the AVI reader.
- One-plane MetaMorph TIFF files get their UIC1 calibration (pixel size).
- ICS samples are read by a strided reader shared with NRRD.
- `rustfmt.toml` (max width 150); the crate passes `cargo fmt --check` and
  `cargo clippy --all-features -- -D warnings`.

### Fixed

- Gatan DM3 / DM4: tag names and 8-bit strings that are not UTF-8 are read
  as Latin-1 (`Emission Current (µA)` came out as `Emission Current (�A)`).

Found by fuzzing; each returned an error before or now no longer panics,
aborts or allocates without bound:

- TIFF: `SamplesPerPixel` or `BitsPerSample` above 65535 wrapped to 0 and
  panicked (found by CI fuzzing in a SubIFD pyramid level); panic on an
  empty `BitsPerSample`; out-of-bounds copy when a level
  or plane IFD has a different pixel layout than its series (also NDPI,
  SVS and the other TIFF-based readers).
- TIFF: Deflate, LZW and PackBits chunks too small to decode to the rows
  requested fail before their buffer is allocated (a 428-byte file claiming
  a 13-megapixel-wide strip took 2.4 s per read).
- AVI: frames above 512 MiB (was 2 GiB) are rejected; RLE frames expand
  their palette without an allocation per pixel (a 1.5 KB file claiming an
  8 x 50-megapixel RLE frame took 9 s).
- NDPI: panic on adjacent or unordered restart-interval offsets, and an
  unchecked restart count from the JPEG header.
- HDF5 (Imaris, BigDataViewer): panic when the element size differs from
  the series pixel type; unbounded LZ4 block buffer; panic on a short last
  LZ4 block.
- OME-Zarr: division by zero for a shard shape of 0.
- DICOM: division by zero for an empty total matrix.
- CZI: overflow and multi-gigabyte allocations from corrupt C / Z / T
  coordinates.
- ND2: allocations from corrupt component counts and experiment loops.
- Micro-Manager: plane tables of corrupt index coordinates far beyond the
  stored images.

### Security

- Scratch buffers are capped at 2 GiB: a read that would need more (sizes
  from a corrupt header) fails with `Error::Corrupt` instead of exhausting
  memory.

- zstd 0.13.4 / zstd-safe 7.4.0 (RUSTSEC-2026-0391 and the zstd-safe
  buffer advisory) for the optional `zstd-c` feature.

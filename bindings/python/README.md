# scopeio for Python

Fast, low-footprint reader for microscopy and whole-slide images, written in
Rust: OME-TIFF, OME-Zarr, Zeiss CZI, Nikon ND2, Leica LIF, Olympus VSI,
Aperio SVS, Hamamatsu NDPI, 3DHistech MRXS, Imaris IMS and many more. No
Java and no C libraries. Pixels come back as NumPy arrays.

```bash
pip install scopeio
```

Prebuilt wheels are available for Linux (x86_64, aarch64, glibc and musl),
macOS (Intel and Apple Silicon) and Windows (x64), for CPython 3.10 and
later, and for free-threaded CPython 3.14t on Linux (x86_64, aarch64), macOS
(Apple Silicon) and Windows (x64). Other platforms build from the source
distribution, which needs a Rust toolchain.

**License:** [PolyForm Noncommercial 1.0.0](https://github.com/evanalyzer/scopeio/blob/main/LICENSE).
Free for research, teaching and other noncommercial use. Commercial use
needs a license from the copyright holder; see the
[license section](https://github.com/evanalyzer/scopeio#license).

## Usage

```python
import scopeio

with scopeio.open("slide.svs") as r:
    s = r.series[0]
    print(s.width, s.height, s.size_c, s.pixel_type, len(s.levels))
    print(s.physical_size.x_nm)              # pixel size in nanometres

    tile = r.read_region(1000, 2000, 512, 512)          # (512, 512, 3) uint8
    overview = r.read_region(level=len(s.levels) - 1)   # whole smallest level
    label = r.read_associated("label")
```

Opening reads metadata only; pixels are decoded per tile on request, so
gigapixel slides need little memory.

### Data model

A file holds one or more **series** (scenes, positions, wells). Each series
has resolution **levels** (level 0 is full resolution) and **planes**
addressed by channel `c`, z-slice `z` and time point `t`. An RGB image is one
channel with 3 samples per pixel. Label, macro and thumbnail images are
associated images, not series. Lengths are in nanometres and times in
seconds throughout.

### Reading pixels

`read_region(x=0, y=0, width=None, height=None, *, series=0, level=0, z=0,
t=0, channels=None, samples=None, layout="hwc", color_order="rgb",
dtype=None, value_range=None, scale=None, keep_alpha=False, out=None,
allow_large=False)`

Returns a 3-D array: `(H, W, C)` for `layout="hwc"`, `(C, H, W)` for
`layout="chw"`. Width and height default to the rest of the level, so
`read_region()` reads the whole plane. `C` is 1 for a single gray channel;
use `.squeeze()` for a 2-D array.

| Option | Values |
|---|---|
| `channels` | channel index or a list, e.g. `[0, 1, 2]` stacked into one array; default: every channel. NumPy integers and 1-D integer arrays work too |
| `samples` | sample (0 red, 1 green, 2 blue) or list of samples of one colour channel (channel 0 unless `channels` names one) |
| `layout` | `"hwc"` (OpenCV, scikit-image) or `"chw"` (PyTorch) |
| `color_order` | `"rgb"` or `"bgr"` (OpenCV) |
| `dtype` | a NumPy dtype: `np.float32` (also `"float32"`, `"f4"`) or the image's stored dtype (lossless, same as `"native"`); or a conversion: `"native"` (default), `"normalized"` (float32, value / type maximum), `"significant_bits"` (12-bit data in uint16 → 0..1), `"normalized_shifted"` (like ImageJ). Other dtypes raise `ValueError` |
| `value_range=(min, max)` | float32, linear rescale to 0..1, clamped |
| `scale=(scale, offset)` | float32, `value * scale + offset` |
| `out` | C-contiguous array to fill instead of allocating one; `output_shape()` gives its shape and dtype |
| `allow_large` | allow a new array larger than `scopeio.MAX_DEFAULT_BYTES` (2 GiB); see below |

Because width and height default to the rest of the level, `read_region()`
on level 0 of a whole-slide image would need tens of GB. A read that would
allocate more than `scopeio.MAX_DEFAULT_BYTES` (2 GiB) raises `MemoryError`
before allocating; read a smaller region or level, or pass
`allow_large=True`. `read_plane` and `output_shape` check the same way.
Reads into your own `out=` array are not checked. `MAX_DEFAULT_BYTES` is
read-only: it is a copy of the limit, so assigning to it changes nothing;
`allow_large=True` or an `out=` array are the way past it.

```python
# Three fluorescence channels as a normalized float32 CHW tensor for PyTorch.
x = r.read_region(channels=[0, 1, 2], layout="chw", dtype="normalized")
tensor = torch.from_numpy(x)

# BGR for OpenCV.
bgr = r.read_region(0, 0, 1024, 1024, color_order="bgr")

# Reuse one buffer for many reads.
shape, dtype = r.output_shape(0, 0, 512, 512)
buf = np.empty(shape, dtype)
for tx in range(8):
    r.read_region(tx * 512, 0, 512, 512, out=buf)
```

`read_tile(tile_x, tile_y, ...)` reads one native tile; the tile grid is
`s.levels[i].tile_size()` and `tile_counts()`.

Regions are in pixels of the requested level. `LevelMeta.from_level0(x, y,
w, h)` and `to_level0(...)` convert from and to level-0 pixels (the
coordinates OpenSlide uses), rounding outward.

### Planes, thumbnails and resolution

```python
thumb = r.thumbnail(512)                        # longer side 512 px, any slide size
level, scale = r.level_for_resolution(1000.0)   # level for 1 µm per pixel
plane = r.read_plane(level=level, c=0, z=0, t=0)
```

`thumbnail` shrinks the smallest sufficient level with a box filter, reading
it in bands, so a large image without a pyramid works too. It uses the stored
thumbnail if that is large enough and has the image's aspect ratio.
`level_for_resolution` returns the coarsest level whose pixels are not larger
than the target, and the factor still to apply; it raises
`MissingMetadataError` if the file has no physical pixel size.

### Parallel reads

Reads release the GIL, and a reader can be shared between threads. On
free-threaded CPython (3.14t) the module runs without the GIL, so the rest of
your Python code runs in parallel too. Don't touch an `out=` array from
another thread while a read fills it.

```python
from concurrent.futures import ThreadPoolExecutor

level = s.levels[0]
across, down = level.tile_counts()
with ThreadPoolExecutor(8) as pool:
    tiles = list(pool.map(lambda t: r.read_tile(*t), [(x, y) for y in range(down) for x in range(across)]))
```

Readers can be pickled (the copy reopens the file), so they also work with
`multiprocessing` and dask. A closed reader cannot be pickled (`ValueError`).

### Metadata

`r.series[i]` is a `SeriesMeta` with dimensions, `pixel_type` (a NumPy dtype
name), `levels`, `physical_size`, `channels` (names, colours, wavelengths,
detector, light source, filters), `objective`, `microscope`, `stage_position`,
`rois` and more. Fields are `None` when the file does not record them. Every
metadata object has `to_dict()`.

```python
r.plane_meta(0, c=1, z=4, t=0)    # time stamp, exposure, stage position
r.original_metadata(0).pairs      # vendor key-value pairs
r.plates                          # plate layout of high-content screens
scopeio.probe("file.czi")         # "Czi" or None
scopeio.supported_formats()       # formats with extensions, for file dialogs
```

### Errors

`FileNotFoundError` and other `OSError`s for I/O; otherwise subclasses of
`scopeio.ScopeioError`: `UnsupportedFormatError`, `UnsupportedVariantError`,
`CorruptFileError`, `OutOfRangeError`, `OutputMismatchError`,
`MissingMetadataError`.

The full format list, format notes and benchmarks are in the
[main README](https://github.com/evanalyzer/scopeio#readme).

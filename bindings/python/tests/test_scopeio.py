# Copyright 2026 Joachim Danmayr.
# Licensed under the PolyForm Noncommercial License 1.0.0.
# See LICENSE and NOTICE; commercial licenses on request.
"""Tests of the Python bindings against the committed samples in tests/data.

The checksums come from the truth files the Rust tests use, so the bindings
must return the same bytes as the Rust API.
"""

import csv
import os
import pickle
import subprocess
import sys
import sysconfig
import threading
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
import pytest

import scopeio

DATA = Path(__file__).resolve().parents[3] / "tests" / "data"

RUST_TYPES = {
    "U8": "uint8",
    "I8": "int8",
    "U16": "uint16",
    "I16": "int16",
    "U32": "uint32",
    "I32": "int32",
    "F32": "float32",
    "F64": "float64",
}


def truth(rel):
    with open(DATA / rel, newline="") as f:
        rows = (line for line in f if line.strip() and not line.startswith("#"))
        return list(csv.DictReader(rows, delimiter="\t"))


def crc(data):
    return f"{zlib.crc32(data) & 0xFFFFFFFF:08x}"


def decode_series(r, series, level=0):
    """All planes of a series as bytes, like decode_level in tests/common."""
    s = r.series[series]
    chunks = []
    for t in range(s.size_t):
        for z in range(s.size_z):
            img = r.read_region(series=series, level=level, z=z, t=t, channels=list(range(s.size_c)), keep_alpha=True)
            chunks.append(img.tobytes())
    return b"".join(chunks)


# --- Module -------------------------------------------------------------------


def test_version_and_formats():
    assert scopeio.__version__.count(".") >= 2
    formats = scopeio.supported_formats()
    ids = {f.id for f in formats}
    assert {"Tiff", "OmeTiff", "Svs", "OmeZarr"} <= ids
    tiff = next(f for f in formats if f.id == "OmeTiff")
    assert tiff.matches_name("cells.OME.TIF")
    assert not tiff.matches_name("cells.czi")
    zarr = next(f for f in formats if f.id == "OmeZarr")
    assert zarr.opens_folder


def test_probe():
    assert scopeio.probe(DATA / "svs" / "synthetic.svs") == "Svs"
    assert scopeio.probe(str(DATA / "tiff" / "truth.tsv")) is None


def test_open_errors(tmp_path):
    with pytest.raises(FileNotFoundError):
        scopeio.open(tmp_path / "missing.tif")
    with pytest.raises(scopeio.UnsupportedFormatError):
        scopeio.open(DATA / "tiff" / "truth.tsv")
    assert issubclass(scopeio.CorruptFileError, scopeio.ScopeioError)
    bad = tmp_path / "bad.tif"
    bad.write_bytes(b"II*\x00\xff\xff\xff\x7f")
    with pytest.raises(scopeio.ScopeioError):
        scopeio.open(bad)


# --- Pixels against the truth files ------------------------------------------------


@pytest.mark.parametrize("row", truth("tiff/truth.tsv"), ids=lambda row: f"{row['file']}:{row['series']}")
def test_tiff_truth(row):
    path = DATA / "tiff" / row["file"]
    if not path.exists():
        pytest.skip("sample not committed")
    series = int(row["series"])
    with scopeio.open(path) as r:
        s = r.series[series]
        assert s.samples_per_pixel * s.size_c == int(row["channels"])
        assert (s.size_z, s.size_t) == (int(row["size_z"]), int(row["size_t"]))
        assert s.pixel_type == RUST_TYPES[row["pixel_type"]]
        assert len(s.levels) == int(row["levels"])
        assert crc(decode_series(r, series)) == row["crc32"]


def test_svs_truth():
    with scopeio.open(DATA / "svs" / "synthetic.svs") as r:
        for row in truth("svs/truth.tsv"):
            name = row["image"]
            if name.startswith("level"):
                img = r.read_region(level=int(name[5:]))
            else:
                img = r.read_associated(name)
            assert crc(img.tobytes()) == row["crc32"], name


# --- Output options -------------------------------------------------------------


def test_shape_and_layouts():
    with scopeio.open(DATA / "tiff" / "same_rgb16_le_chunky.tif") as r:
        s = r.series[0]
        hwc = r.read_region()
        assert hwc.shape == (s.height, s.width, 3) and hwc.dtype == np.uint16
        assert hwc.flags["C_CONTIGUOUS"] and hwc.flags["WRITEABLE"]
        chw = r.read_region(layout="chw")
        np.testing.assert_array_equal(chw, hwc.transpose(2, 0, 1))
        bgr = r.read_region(color_order="BGR")
        np.testing.assert_array_equal(bgr, hwc[..., ::-1])
        green = r.read_region(samples=1)
        np.testing.assert_array_equal(green, hwc[..., 1:2])
        red_blue = r.read_region(samples=[0, 2], layout="chw")
        np.testing.assert_array_equal(red_blue, chw[[0, 2]])
        crop = r.read_region(3, 2, 5, 4)
        np.testing.assert_array_equal(crop, hwc[2:6, 3:8])
        assert r.output_shape(3, 2, 5, 4, layout="chw") == ((3, 4, 5), "uint16")


def test_channel_stacking():
    with scopeio.open(DATA / "tiff" / "gray3_planar.tif") as r:
        planes = [r.read_region(channels=c)[..., 0] for c in range(3)]
        stacked = r.read_region(channels=[2, 0, 1], layout="chw")
        np.testing.assert_array_equal(stacked, np.stack([planes[2], planes[0], planes[1]]))
        with pytest.raises(TypeError):
            r.read_region(channels="all")
        with pytest.raises(ValueError):
            r.read_region(channels=[0, 1], samples=0)


def test_index_errors():
    with scopeio.open(DATA / "tiff" / "gray3_planar.tif") as r:
        with pytest.raises(ValueError, match=r"channel indexes must be >= 0, got -1"):
            r.read_region(channels=-1)
        with pytest.raises(ValueError, match=r"channel indexes must be >= 0, got -2"):
            r.read_region(channels=[0, -2])
        with pytest.raises(ValueError, match=r"channel indexes must be <= 4294967295, got 4294967296"):
            r.read_region(channels=2**32)
        with pytest.raises(ValueError, match=r"sample indexes must be >= 0, got -1"):
            r.read_region(samples=-1)
        with pytest.raises(ValueError, match=r"sample indexes must be <= 255, got 256"):
            r.read_region(samples=[0, 256])
        for bad in ("0", b"\x00", 1.5, [0, "1"], [0.0], np.array([[0]]), np.array([0.5]), {0: 1}):
            with pytest.raises(TypeError, match="must be an int or a sequence of ints"):
                r.read_region(channels=bad)
        with pytest.raises(TypeError):
            r.read_region(samples="0")


def test_bool_indexes_rejected():
    bools = (True, False, np.True_, [0, True], np.array([True, False]))
    with scopeio.open(DATA / "tiff" / "same_rgb16_le_chunky.tif") as r:
        for b in bools:
            with pytest.raises(TypeError, match="channels must be an int or a sequence of ints, not bool"):
                r.read_region(channels=b)
            with pytest.raises(TypeError, match="samples must be an int or a sequence of ints, not bool"):
                r.read_region(samples=b)
        # Ordinary ints and integer arrays still work.
        np.testing.assert_array_equal(r.read_region(samples=np.array([0, 1])), r.read_region(samples=[0, 1]))
        assert r.read_region(channels=0).shape[-1] == 3


def test_numpy_indexes():
    with scopeio.open(DATA / "tiff" / "gray3_planar.tif") as r:
        np.testing.assert_array_equal(r.read_region(channels=np.int64(2)), r.read_region(channels=2))
        np.testing.assert_array_equal(r.read_region(channels=np.array([2, 0, 1])), r.read_region(channels=[2, 0, 1]))
        np.testing.assert_array_equal(r.read_region(channels=np.array(1)), r.read_region(channels=1))
        np.testing.assert_array_equal(r.read_region(channels=range(3)), r.read_region())
    with scopeio.open(DATA / "tiff" / "same_rgb16_le_chunky.tif") as r:
        np.testing.assert_array_equal(r.read_region(samples=np.array([0, 2])), r.read_region(samples=[0, 2]))
        np.testing.assert_array_equal(r.read_region(samples=np.uint8(1)), r.read_region(samples=1))


def test_default_reads_every_channel():
    with scopeio.open(DATA / "tiff" / "gray3_planar.tif") as r:
        planes = [r.read_region(channels=c)[..., 0] for c in range(3)]
        np.testing.assert_array_equal(r.read_region(), np.stack(planes, axis=-1))
        assert r.output_shape() == ((5, 8, 3), r.series[0].pixel_type)
        # Samples without a channel still pick from channel 0.
        np.testing.assert_array_equal(r.read_region(samples=0)[..., 0], planes[0])


def test_dtype_conversions():
    with scopeio.open(DATA / "tiff" / "same_rgb16_le_chunky.tif") as r:
        native = r.read_region().astype(np.float64)
        f32 = r.read_region(dtype="float32")
        assert f32.dtype == np.float32
        np.testing.assert_array_equal(f32, native)
        np.testing.assert_allclose(r.read_region(dtype="normalized"), native / 65535, rtol=1e-6)
        ranged = r.read_region(value_range=(1000, 2000))
        np.testing.assert_allclose(ranged, np.clip((native - 1000) / 1000, 0, 1), rtol=1e-5, atol=1e-6)
        scaled = r.read_region(scale=(0.5, 1.0))
        np.testing.assert_allclose(scaled, native * 0.5 + 1.0, rtol=1e-6)
        with pytest.raises(ValueError):
            r.read_region(dtype="float32", scale=(1.0, 0.0))
        with pytest.raises(ValueError):
            r.read_region(dtype="uint8")
        with pytest.raises(ValueError):
            r.read_region(layout="whc")


def test_numpy_dtypes():
    with scopeio.open(DATA / "tiff" / "same_rgb16_le_chunky.tif") as r:
        native = r.read_region()
        assert native.dtype == np.uint16
        f32 = native.astype(np.float32)
        for dt in (np.float32, np.dtype("float32"), "f4", "float32"):
            got = r.read_region(dtype=dt)
            assert got.dtype == np.float32
            np.testing.assert_array_equal(got, f32)
        for dt in (np.uint16, np.dtype("uint16"), "u2", "uint16"):
            got = r.read_region(dtype=dt)
            assert got.dtype == np.uint16
            np.testing.assert_array_equal(got, native)
        assert r.output_shape(dtype=np.float32)[1] == "float32"
        assert r.read_tile(0, 0, dtype=np.float32).dtype == np.float32
        for dt in (np.uint8, np.float64, "complex64"):
            with pytest.raises(ValueError, match=r"uint16 or float32.*normalized"):
                r.read_region(dtype=dt)
        with pytest.raises(ValueError, match="byte order"):
            r.read_region(dtype=">u2")
        for bad in ("bogus", 3.5):
            with pytest.raises(ValueError):
                r.read_region(dtype=bad)


def test_conversion_strings():
    with scopeio.open(DATA / "tiff" / "same_rgb16_le_chunky.tif") as r:
        native = r.read_region().astype(np.float64)
        assert r.read_region(dtype="native").dtype == np.uint16
        assert r.read_region(dtype="NATIVE").dtype == np.uint16
        np.testing.assert_allclose(r.read_region(dtype="normalized"), native / 65535, rtol=1e-6)
        for name in ("significant_bits", "normalized_shifted"):
            got = r.read_region(dtype=name)
            assert got.dtype == np.float32 and got.shape == native.shape


def test_associated_dtypes():
    with scopeio.open(DATA / "svs" / "synthetic.svs") as r:
        label = r.read_associated("label")
        assert r.read_associated("label", dtype=label.dtype).dtype == label.dtype
        assert r.read_associated("label", dtype=np.float32).dtype == np.float32
        with pytest.raises(ValueError, match="float32"):
            r.read_associated("label", dtype=np.int16)
        with pytest.raises(ValueError, match=str(label.dtype)):
            r.read_associated("label", dtype=np.float64)
        np.testing.assert_array_equal(r.read_associated("label", dtype=np.float32), label.astype(np.float32))


def test_out_buffer():
    with scopeio.open(DATA / "tiff" / "same_rgb16_le_chunky.tif") as r:
        shape, dtype = r.output_shape(0, 0, 8, 6)
        buf = np.full(shape, 7, dtype)
        result = r.read_region(0, 0, 8, 6, out=buf)
        assert result is buf
        np.testing.assert_array_equal(buf, r.read_region(0, 0, 8, 6))
        with pytest.raises(scopeio.OutputMismatchError, match="shape"):
            r.read_region(0, 0, 8, 6, out=np.empty((6, 8, 1), dtype))
        with pytest.raises(scopeio.OutputMismatchError, match="dtype"):
            r.read_region(0, 0, 8, 6, out=np.empty(shape, np.uint8))
        with pytest.raises(scopeio.OutputMismatchError, match="contiguous"):
            r.read_region(0, 0, 8, 6, out=np.empty((6, 16, 3), dtype)[:, ::2])
        readonly = np.empty(shape, dtype)
        readonly.flags.writeable = False
        with pytest.raises(scopeio.OutputMismatchError):
            r.read_region(0, 0, 8, 6, out=readonly)


def test_tiles_match_regions():
    with scopeio.open(DATA / "svs" / "synthetic.svs") as r:
        level = r.series[0].levels[0]
        tw, th = level.tile_size()
        across, down = level.tile_counts()
        assert (across, down) == (-(-level.size_x // tw), -(-level.size_y // th))
        full = r.read_region()
        for ty in range(down):
            for tx in range(across):
                tile = r.read_tile(tx, ty)
                np.testing.assert_array_equal(tile, full[ty * th : (ty + 1) * th, tx * tw : (tx + 1) * tw])
        with pytest.raises(scopeio.OutOfRangeError):
            r.read_tile(across, 0)


def test_out_of_range():
    with scopeio.open(DATA / "tiff" / "imagej_hyperstack.tif") as r:
        with pytest.raises(scopeio.OutOfRangeError):
            r.read_region(series=1)
        with pytest.raises(scopeio.OutOfRangeError):
            r.read_region(level=1)
        with pytest.raises(scopeio.OutOfRangeError):
            r.read_region(z=3)
        with pytest.raises(scopeio.OutOfRangeError):
            r.read_region(0, 0, 1000, 1)
        with pytest.raises(OverflowError):
            r.read_region(-1, 0)


@pytest.fixture
def small_limit():
    """Lowers the default size limit to 100 bytes for one test."""
    previous = scopeio._scopeio._set_max_default_bytes(100)
    yield
    scopeio._scopeio._set_max_default_bytes(previous)


def test_size_limit_default():
    assert scopeio.MAX_DEFAULT_BYTES == 2 << 30


def test_large_reads_raise_memory_error(small_limit):
    # same_rgb16_le_chunky.tif: 3 x uint16 per pixel, so 6 bytes per pixel.
    with scopeio.open(DATA / "tiff" / "same_rgb16_le_chunky.tif") as r:
        assert r.read_region(0, 0, 4, 4).nbytes == 96  # below the limit
        with pytest.raises(MemoryError, match=r"allow_large=True") as e:
            r.read_region()
        assert "uint16" in str(e.value)
        with pytest.raises(MemoryError):
            r.read_tile(0, 0)
        with pytest.raises(MemoryError):
            r.output_shape()
        with pytest.raises(MemoryError):
            r.read_plane()


def test_allow_large_and_out_bypass_the_limit(small_limit):
    with scopeio.open(DATA / "tiff" / "same_rgb16_le_chunky.tif") as r:
        full = r.read_region(allow_large=True)
        assert full.nbytes > 100
        shape, dtype = r.output_shape(allow_large=True)
        assert shape == full.shape
        buf = np.empty(shape, dtype)
        np.testing.assert_array_equal(r.read_region(out=buf), full)
        tile = r.read_tile(0, 0, allow_large=True)
        np.testing.assert_array_equal(r.read_tile(0, 0, out=np.empty_like(tile)), tile)
        np.testing.assert_array_equal(r.read_plane(allow_large=True), full)


# --- Planes, thumbnails, resolution ---------------------------------------------


def test_read_plane():
    with scopeio.open(DATA / "tiff" / "imagej_hyperstack.tif") as r:
        s = r.series[0]
        z, t = s.size_z - 1, s.size_t - 1
        np.testing.assert_array_equal(r.read_plane(c=1, z=z, t=t), r.read_region(channels=1, z=z, t=t))
        with pytest.raises(scopeio.OutOfRangeError):
            r.read_plane(c=s.size_c)


def test_thumbnail():
    with scopeio.open(DATA / "ome-tiff" / "pyramid_u16.ome.tif") as r:
        # Level 2 is 64 x 48: read as it is.
        np.testing.assert_array_equal(r.thumbnail(64), r.read_region(level=2))
        assert r.thumbnail(32).shape == (24, 32, 1)
        # Never enlarged.
        np.testing.assert_array_equal(r.thumbnail(1000), r.read_region())
        with pytest.raises(scopeio.OutOfRangeError):
            r.thumbnail(0)
    with scopeio.open(DATA / "svs" / "synthetic.svs") as r:
        thumb = r.thumbnail(20)
        assert thumb.shape == (12, 20, 3) and thumb.dtype == np.uint8


def test_level_for_resolution():
    with scopeio.open(DATA / "svs" / "synthetic.svs") as r:  # 250 nm/px, levels 1x and 2x
        assert r.level_for_resolution(250.0) == (0, 1.0)
        assert r.level_for_resolution(1000.0) == (1, 0.5)
        assert r.level_for_resolution(100.0) == (0, 2.5)
        with pytest.raises(scopeio.OutOfRangeError):
            r.level_for_resolution(0.0)
    with scopeio.open(DATA / "ome-tiff" / "pyramid_u16.ome.tif") as r:
        with pytest.raises(scopeio.MissingMetadataError):
            r.level_for_resolution(1000.0)
    assert issubclass(scopeio.MissingMetadataError, scopeio.ScopeioError)


def test_level0_conversion():
    with scopeio.open(DATA / "ome-tiff" / "pyramid_u16.ome.tif") as r:
        level = r.series[0].levels[2]  # downsample 4, 64 x 48
        assert level.from_level0(8, 20, 104, 100) == (2, 5, 26, 25)
        assert level.to_level0(2, 5, 26, 25) == (8, 20, 104, 100)
        x, y, w, h = level.from_level0(5000, 0, 100, 100)
        assert w == 0 or h == 0


# --- Threads, lifecycle, pickling ------------------------------------------------


def test_parallel_reads_match_sequential():
    with scopeio.open(DATA / "tiff" / "imagej_hyperstack.tif") as r:
        s = r.series[0]
        planes = [(c, z, t) for c in range(s.size_c) for z in range(s.size_z) for t in range(s.size_t)]
        expected = [r.read_region(channels=c, z=z, t=t) for c, z, t in planes]
        with ThreadPoolExecutor(8) as pool:
            for _ in range(20):
                got = list(pool.map(lambda p: r.read_region(channels=p[0], z=p[1], t=p[2]), planes))
                for a, b in zip(got, expected):
                    np.testing.assert_array_equal(a, b)


def test_parallel_tiles_match_sequential():
    # On free-threaded CPython (PYTHON_GIL=0 in CI) the reads truly overlap.
    with scopeio.open(DATA / "svs" / "synthetic.svs") as r:
        jobs = []
        for level, meta in enumerate(r.series[0].levels):
            across, down = meta.tile_counts()
            jobs += [(level, tx, ty) for ty in range(down) for tx in range(across)]
        expected = [r.read_tile(tx, ty, level=level) for level, tx, ty in jobs]
        threads = 8
        barrier = threading.Barrier(threads)

        def worker(offset):
            barrier.wait()
            # Each thread starts at another tile so reads of all tiles overlap.
            order = [(i + offset) % len(jobs) for i in range(len(jobs))]
            return {i: r.read_tile(jobs[i][1], jobs[i][2], level=jobs[i][0]) for i in order * 10}

        with ThreadPoolExecutor(threads) as pool:
            for got in pool.map(worker, range(threads)):
                for i, tile in got.items():
                    np.testing.assert_array_equal(tile, expected[i])


@pytest.mark.skipif(not sysconfig.get_config_var("Py_GIL_DISABLED"), reason="needs free-threaded CPython")
def test_free_threaded_build_keeps_the_gil_disabled():
    # Without PYTHON_GIL (which would force it off), importing a module not
    # declared GIL-free re-enables the GIL with a RuntimeWarning.
    env = {k: v for k, v in os.environ.items() if k != "PYTHON_GIL"}
    code = (
        "import sys, scopeio\n"
        "scopeio.open(sys.argv[1]).read_region()\n"
        "assert not sys._is_gil_enabled(), 'the GIL was enabled'\n"
    )
    subprocess.run([sys.executable, "-W", "error::RuntimeWarning", "-c", code, str(DATA / "svs" / "synthetic.svs")], env=env, check=True)


def test_close_and_context_manager():
    path = DATA / "tiff" / "two_series.tif"
    with scopeio.open(path) as r:
        assert not r.closed
        assert r.series_count == 2
    assert r.closed
    assert "closed" in repr(r)
    with pytest.raises(ValueError, match="closed"):
        r.read_region()
    r.close()  # idempotent
    r2 = scopeio.Reader(path)
    assert r2.series[1].samples_per_pixel == 3
    r2.close()


def test_pickle_reopens():
    r = scopeio.open(DATA / "tiff" / "two_series.tif", max_open_files=4)
    r2 = pickle.loads(pickle.dumps(r))
    assert r2 is not r and r2.path == r.path
    np.testing.assert_array_equal(r2.read_region(series=1), r.read_region(series=1))


def test_pickle_closed_reader_fails():
    r = scopeio.open(DATA / "tiff" / "two_series.tif")
    r.close()
    with pytest.raises(ValueError, match="cannot pickle a closed reader"):
        pickle.dumps(r)


# --- Metadata -------------------------------------------------------------------


def test_series_metadata():
    with scopeio.open(DATA / "tiff" / "imagej_hyperstack.tif") as r:
        assert r.format.id == "Tiff" or r.format.id.endswith("Tiff")
        assert r.format.crate_version == scopeio.__version__
        assert r.series is r.series  # cached
        s = r.series[0]
        assert (s.width, s.height, s.size_c, s.size_z, s.size_t) == (8, 6, 2, 3, 2)
        assert s.pixel_type == "uint16"
        assert np.dtype(s.pixel_type) == np.uint16
        assert s.physical_size.x_nm == pytest.approx(200.0)
        assert len(s.channels) == 2
        assert isinstance(s.levels, tuple) and s.levels[0].downsample == 1.0
        d = s.to_dict()
        assert d["size_z"] == 3 and isinstance(d["levels"], list) and isinstance(d["levels"][0], dict)
        assert d["physical_size"]["x_nm"] == pytest.approx(200.0)
        assert repr(s).startswith("SeriesMeta(") and "None" not in repr(s)
        with pytest.raises(AttributeError):
            s.size_c = 3
        p = r.plane_meta(0, c=1, z=2, t=1)
        assert isinstance(p, scopeio.PlaneMeta)
        with pytest.raises(scopeio.OutOfRangeError):
            r.plane_meta(0, c=2)
        o = r.original_metadata()
        assert isinstance(o.pairs, list) and all(isinstance(k, str) and isinstance(v, str) for k, v in o.pairs)
        assert r.plates == ()
        assert r.associated_images == []


def test_pyramid_levels():
    with scopeio.open(DATA / "ome-tiff" / "pyramid_u16.ome.tif") as r:
        levels = r.series[0].levels
        assert len(levels) > 1
        for i, level in enumerate(levels):
            img = r.read_region(level=i)
            assert img.shape == (level.size_y, level.size_x, 1)
            assert level.downsample >= 1.0

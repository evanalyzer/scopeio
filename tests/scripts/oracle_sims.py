#!/usr/bin/env python3
# Copyright 2026 Joachim Danmayr.
# Licensed under the PolyForm Noncommercial License 1.0.0.
# See LICENSE and NOTICE; commercial licenses on request.
"""Reference output of the `sims` Python package for CAMECA NanoSIMS / IMS
image files (.im).

Bio-Formats and bioformats-rs do not read the format, so `sims`
(https://github.com/zanpeeters/sims, Clear BSD) is the reference reader.
It is treated like Bio-Formats: a black box. It is installed only in
tests/tools/sims (not committed, never distributed), this script runs it
as a separate process through its documented public API (`sims.SIMS(path)`
with `.data` and `.header`, see its README), and only the results are
committed. Its source code is not read, not even to debug a mismatch:
scopeio's reader comes from own analysis of the sample files.

For each file this writes:

- one `sims` row into tests/expected/nanosims.tsv (replacing earlier
  `sims` rows), in the columns of tests/scripts/oracle.py, so
  `check_against_oracles("nanosims")` compares pixels, shape, type and
  pixel size. Frames are the T axis; the pixel size is the image raster
  divided by the width (sims reports the raster, not a pixel size);
- <dir>/<file name>.json with the header values compared in
  tests/nanosims.rs; <dir> is tests/expected/nanosims_sims for the
  committed synthetic files and the uncommitted
  tests/reference/nanosims_sims for all others (real samples, whose
  metadata stays out of the repository);
- CPU time and peak RAM of the read (this process, including the Python
  and NumPy start-up) into tests/expected/nanosims_sims_bench.md.

Setup (once; without ensurepip, use any pip with --python):

    python3 -m venv tests/tools/sims
    tests/tools/sims/bin/pip install sims==2.0.2

Usage: tests/tools/sims/bin/python -I tests/scripts/oracle_sims.py FILE...
"""

import csv
import datetime
import json
import platform
import resource
import subprocess
import sys
import time
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
EXPECTED = ROOT / "tests" / "expected"
FMT = "nanosims"
COLUMNS = ["file", "tool", "series", "status", "channels", "width", "height", "size_z", "size_t", "pixel_type", "phys_x_nm",
           "phys_y_nm", "crc32", "grid", "crop", "ours_series"]
DTYPES = {"uint8": "U8", "uint16": "U16", "uint32": "U32", "int16": "I16", "int32": "I32", "float32": "F32", "float64": "F64"}
# Header values compared with scopeio's metadata.
HEADER_KEYS = ["file version", "file type", "header size", "data included", "sample x", "sample y", "sample z", "analysis type",
               "user name", "date", "analysis duration", "frames", "masses", "label list", "analysis version", "polarity"]
PRIMARY_KEYS = ["source", "current start", "current end", "hv cesium", "E0P"]
IMAGE_KEYS = ["type", "width", "height", "bytes per pixel", "masses", "planes", "raster", "original filename"]


def load_grid():
    """`grid()` of tests/scripts/oracle.py (same block means as the Rust side)."""
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from oracle import grid
    return grid


def plain(v):
    """JSON-safe copy of NumPy scalars, tuples and dates."""
    import numpy as np
    if isinstance(v, dict):
        return {str(k): plain(x) for k, x in v.items()}
    if isinstance(v, (list, tuple)):
        return [plain(x) for x in v]
    if isinstance(v, np.generic):
        return plain(v.item())
    if isinstance(v, (datetime.date, datetime.time)):
        return v.isoformat()
    if isinstance(v, (str, int, float, bool)) or v is None:
        return v
    return repr(v)


def row_for(path, rel, grid, sims):
    import numpy as np
    s = sims.SIMS(str(path))
    h = s.header
    dump = {k: plain(h.get(k)) for k in HEADER_KEYS}
    image = h.get("Image", {})
    dump["Image"] = {k: plain(image.get(k)) for k in IMAGE_KEYS}
    dump["PrimaryBeam"] = {k: plain(h.get("PrimaryBeam", {}).get(k)) for k in PRIMARY_KEYS}
    dump["SecondaryBeam"] = {"E0W": plain(h.get("SecondaryBeam", {}).get("E0W"))}
    dump["MassTable"] = {lab: {k: plain(v) for k, v in m.items() if k in ("mass", "trolley index", "frame count time")}
                         for lab, m in h.get("MassTable", {}).items()}
    row = {c: "-" for c in COLUMNS}
    row.update(file=rel, tool="sims", series="0")
    data = getattr(s, "data", None)
    if data is None or not h.get("data included", True):
        row["status"] = "error: no image data"
        return row, dump
    arr = np.asarray(data)
    dims = tuple(data.dims)
    dump["dims"], dump["dtype"], dump["shape"] = list(dims), str(arr.dtype), list(arr.shape)
    # Bring to (frame, y, x, species): channels interleaved, then x, y, t.
    if dims == ("species", "frame", "y", "x"):
        arr = arr.transpose(1, 2, 3, 0)
    elif dims == ("species", "y", "x"):
        arr = arr.transpose(1, 2, 0)[None]
    elif dims == ("frame", "y", "x"):
        arr = arr[..., None]
    elif dims == ("y", "x"):
        arr = arr[None, ..., None]
    else:
        row["status"] = f"error: dims {dims} not compared"
        return row, dump
    ptype = DTYPES.get(arr.dtype.name)
    if ptype is None:
        row["status"] = f"error: dtype {arr.dtype} not compared"
        return row, dump
    frames, height, width, channels = arr.shape
    le = np.ascontiguousarray(arr).astype(arr.dtype.newbyteorder("<"), copy=False)
    pixels = le.tobytes()
    raster = image.get("raster")
    phys = f"{raster / width:.3f}" if raster else "-"
    row.update(status="ok", channels=str(channels), width=str(width), height=str(height), size_z="1", size_t=str(frames),
               pixel_type=ptype, phys_x_nm=phys, phys_y_nm=phys, crc32=f"{zlib.crc32(pixels):08x}",
               grid=grid(pixels, ptype, channels, width, height, frames))
    return row, dump


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    files = [Path(f) for f in sys.argv[1:]]
    grid = load_grid()
    t0, c0 = time.perf_counter(), time.process_time()
    from importlib.metadata import version
    import sims
    startup = (time.process_time() - c0, time.perf_counter() - t0)

    tsv = EXPECTED / f"{FMT}.tsv"
    kept = []
    if tsv.exists():
        with open(tsv, newline="") as f:
            kept = [r for r in csv.DictReader(f, delimiter="\t") if r["tool"] != "sims"]
    committed = ROOT / "tests" / "data"
    new, bench = [], []
    for path in files:
        rel = str(path.resolve().relative_to(ROOT))
        c, t = time.process_time(), time.perf_counter()
        try:
            row, dump = row_for(path, rel, grid, sims)
        except Exception as e:  # recorded like a failing reference reader
            msg = " ".join(f"{type(e).__name__}: {e}".split())[:200]
            row, dump = {**{k: "-" for k in COLUMNS}, "file": rel, "tool": "sims", "series": "0", "status": f"error: {msg}"}, {}
        bench.append((rel, path.stat().st_size, row["status"], time.process_time() - c, time.perf_counter() - t))
        new.append(row)
        out_dir = (EXPECTED if path.resolve().is_relative_to(committed) else ROOT / "tests" / "reference") / f"{FMT}_sims"
        out_dir.mkdir(parents=True, exist_ok=True)
        (out_dir / f"{path.name}.json").write_text(json.dumps(dump, indent=1, ensure_ascii=False, sort_keys=True) + "\n")
        print(rel, row["status"])
    peak_mib = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1024

    order = {}
    for r in kept + new:
        order.setdefault(r["file"], []).append(r)
    with open(tsv, "w", newline="") as f:
        w = csv.DictWriter(f, COLUMNS, delimiter="\t", lineterminator="\n", extrasaction="ignore")
        w.writeheader()
        for rs in order.values():
            w.writerows(rs)

    cpu_model = subprocess.run(["sh", "-c", "grep -m1 'model name' /proc/cpuinfo | cut -d: -f2"], capture_output=True,
                               text=True).stdout.strip()
    with open(EXPECTED / f"{FMT}_sims_bench.md", "w") as f:
        f.write(f"# {FMT}: sims read times\n\n")
        f.write(f"Generated {datetime.date.today()} by `tests/scripts/oracle_sims.py`.\n\n")
        f.write(f"- Machine: {cpu_model}, {platform.system()} {platform.release()}\n")
        f.write(f"- sims {version('sims')}, Python {platform.python_version()}\n")
        f.write(f"- One process for all files; importing sims took {startup[0]:.3f} s CPU / {startup[1]:.3f} s wall.\n")
        f.write(f"- Peak RAM of the whole process (Python, NumPy, all files): {peak_mib:.1f} MiB.\n\n")
        f.write("| File | Size | Status | CPU s | Wall s |\n|---|---:|---|---:|---:|\n")
        for rel, size, status, cpu, wall in bench:
            f.write(f"| {rel} | {size // 1024} KiB | {status[:60]} | {cpu:.3f} | {wall:.3f} |\n")
    print(f"wrote {tsv}, the metadata dumps and {FMT}_sims_bench.md")


if __name__ == "__main__":
    main()

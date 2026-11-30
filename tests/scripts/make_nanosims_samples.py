#!/usr/bin/env python3
# Copyright 2026 Joachim Danmayr.
# Licensed under the PolyForm Noncommercial License 1.0.0.
# See LICENSE and NOTICE; commercial licenses on request.
"""Writes small synthetic CAMECA NanoSIMS image files (.im).

Layout from own analysis of sample files (see PROVENANCE.md and
src/formats/nanosims.rs): int32 file version / file type / header size at
0 / 4 / 8, data-included flag at 16, sample x / y / z (µm) at 20 / 24 /
76, analysis type at 28, user name at 60, date `dd.mm.yy` at 92, time
`hh:mm` at 108, analysis duration at 140, frames at 144, mass count at
408, then 10 (version < 4108) or 60 pointers and one 192-byte record per
mass (trolley index +0, mass f64 +8, frame counting time f64 +32, label
+64). The header ends with the 84-byte image description (int32 84, int16
type, width, height, bytes per sample, masses, frames, int32 raster nm,
file name). Samples follow frame by frame, one plane per mass.

- be_v11.im: big endian, version 11, uint16, 3 masses (12C, SE at trolley
  8 with an empty label, 13C) x 2 frames of 7 x 5 (width 7, height 5:
  not square, so width and height cannot be swapped unnoticed).
- le_v4108.im: little endian, version 4108, uint32, 2 masses x 1 frame of
  4 x 6, values above 65535; with a beam block (Cs+, current 1234 then
  not measured, 8001 V source, sample at -8000 V: 16001 eV impact energy).
- aborted.im: like be_v11.im with 3 frames announced and 2 stored plus a
  partial third (an aborted acquisition): two frames are read.
- no_data.im: header only, data-included flag 0 (a grain-mode setup).

Also writes truth.tsv with the CRC-32 of the pixels in the layout of
tests/common/mod.rs `decode_level()` (channels interleaved, then x, y,
t; little endian). Output in tests/data/nanosims/ is committed.

Usage: python3 -I tests/scripts/make_nanosims_samples.py
"""

import struct
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "data" / "nanosims"


def header(e, version, w, h, nbytes, masses, frames, raster, data_included=True, analysis=b"IMAGE ACQUISITION", beam=None):
    """`masses`: list of (trolley, amu, frame time s, label); `beam`:
    (analysis version, source, current start, current end, caesium HV,
    E0P, E0W) for an `Anal_param_nano` block 20028 bytes before the end."""
    pointers = 60 if version >= 4108 else 10
    table = 408 + 4 + 4 * pointers
    size = table + 192 * len(masses) + 300 + 84  # a gap before the image description
    if beam:
        size = max(size, table + 192 * len(masses) + 20028)
    b = bytearray(size)
    if beam:
        at = size - 20028
        b[at:at + 15] = b"Anal_param_nano"
        av, source, c0, c1, hv, e0p, e0w = beam
        struct.pack_into(f"{e}i", b, at + 16, av)
        b[at + 288:at + 288 + len(source)] = source
        struct.pack_into(f"{e}2i", b, at + 296, c0, c1)
        struct.pack_into(f"{e}d", b, at + 472, e0p)
        struct.pack_into(f"{e}i", b, at + 516, hv)
        struct.pack_into(f"{e}d", b, at + 840, e0w)
    struct.pack_into(f"{e}5i", b, 0, version, 27, size, 0, 1 if data_included else 0)
    struct.pack_into(f"{e}2i", b, 20, -1234, 5678)
    b[28:28 + len(analysis)] = analysis
    b[60:60 + 9] = b"synthetic"
    struct.pack_into(f"{e}i", b, 76, 4100)
    b[92:100] = b"07.01.11"
    b[108:113] = b"20:06"
    struct.pack_into(f"{e}2i", b, 140, 1234, frames)
    struct.pack_into(f"{e}i", b, 408, len(masses))
    for k, (trolley, amu, t, label) in enumerate(masses):
        at = table + 192 * k
        struct.pack_into(f"{e}i", b, at, trolley)
        struct.pack_into(f"{e}d", b, at + 8, amu)
        struct.pack_into(f"{e}d", b, at + 32, t)
        b[at + 65:at + 65 + len(label)] = label
    o = size - 84
    struct.pack_into(f"{e}i6hi", b, o, 84, 1, w, h, nbytes, len(masses), frames, raster)
    b[o + 20:o + 20 + 9] = b"synthetic"
    return bytes(b)


def samples(e, w, h, nbytes, masses, frames, scale):
    """Stored bytes (frame, mass, y, x) and the canonical little-endian
    layout (frame, y, x, mass)."""
    code = "H" if nbytes == 2 else "I"
    value = lambda f, m, y, x: (f * 1000 + m * 100 + y * 10 + x) * scale
    stored = b"".join(struct.pack(f"{e}{w * h}{code}", *[value(f, m, y, x) for y in range(h) for x in range(w)])
                      for f in range(frames) for m in range(masses))
    canon = b"".join(struct.pack(f"<{code}", value(f, m, y, x))
                     for f in range(frames) for y in range(h) for x in range(w) for m in range(masses))
    return stored, canon


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    truth = []
    three = [(1, 12.0, 0.35, b"12C "), (8, 0.0, 0.35, b""), (2, 13.003, 0.35, b"13C ")]
    two = [(1, 24.0, 2.4, b"12C2 "), (5, 26.003, 2.4, b"12C 14N ")]

    stored, canon = samples(">", 7, 5, 2, 3, 2, 1)
    (OUT / "be_v11.im").write_bytes(header(">", 11, 7, 5, 2, three, 2, 3500) + stored)
    truth.append(("be_v11.im", canon))

    stored, canon = samples("<", 4, 6, 4, 2, 1, 70001)
    beam = (7, b"Cs+", 1234, 2**31 - 1, 8001, 8500.0, -8000.0)
    (OUT / "le_v4108.im").write_bytes(header("<", 4108, 4, 6, 4, two, 1, 2000, beam=beam) + stored)
    truth.append(("le_v4108.im", canon))

    stored, canon = samples(">", 7, 5, 2, 3, 2, 1)
    (OUT / "aborted.im").write_bytes(header(">", 11, 7, 5, 2, three, 3, 3500) + stored + bytes(7 * 5 * 2 * 2))
    truth.append(("aborted.im", canon))

    (OUT / "no_data.im").write_bytes(header("<", 4108, 256, 256, 4, two, 0, 0, data_included=False,
                                            analysis=b"GRAIN MODE - IMAGE"))

    with open(OUT / "truth.tsv", "w") as f:
        f.write("file\tcrc32\n")
        for name, canon in truth:
            f.write(f"{name}\t{zlib.crc32(canon):08x}\n")
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
# Copyright 2026 Joachim Danmayr.
# Licensed under the PolyForm Noncommercial License 1.0.0.
# See LICENSE and NOTICE; commercial licenses on request.
"""Downloads CAMECA NanoSIMS / IMS image samples (.im) into
tests/reference/nanosims/.

The files are the test data of the `sims` Python package
(https://github.com/zanpeeters/sims, folder tests/files). Only the data
files are fetched; the package source is never downloaded or read (it is
used as a black-box oracle only). The licence of the data files is not
stated separately, so they are downloaded, not committed.

Usage: python3 -I tests/scripts/fetch_nanosims.py [--large]
       --large also fetches the 26-63 MB samples
"""

import sys
import urllib.parse
import urllib.request
from pathlib import Path

RAW = "https://raw.githubusercontent.com/zanpeeters/sims/master/tests/files/"
OUT = Path(__file__).resolve().parent.parent / "reference" / "nanosims"
AGENT = {"User-Agent": "scopeio-tests"}

SMALL = [
    "OpenMIMS_doc_040702_06-05mos-03a.im",
    "OpenMIMS_doc_051117_05-32dRe-03b.im",
    "RTIimage.im",
    "grain mode cameca.im",
    "grain mode ciw.im",
    "grain mode cameca.png",
    "grain mode ciw.png",
    "image sun.im",
    "line scan beam control.im",
    "line scan beam control.png",
]
LARGE = ["first_test.im", "image limage.im", "image windows.im"]


def fetch(name):
    """Downloads one file unless present."""
    dest = OUT / name
    if dest.exists() and dest.stat().st_size > 0:
        print(f"ok   {name}", file=sys.stderr)
        return
    url = RAW + urllib.parse.quote(name)
    with urllib.request.urlopen(urllib.request.Request(url, headers=AGENT), timeout=300) as r:
        data = r.read()
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(dest.suffix + ".part")
    tmp.write_bytes(data)
    tmp.replace(dest)
    print(f"get  {name} ({len(data)} bytes)", file=sys.stderr)


def main():
    names = SMALL + (LARGE if "--large" in sys.argv[1:] else [])
    for n in names:
        fetch(n)


if __name__ == "__main__":
    main()

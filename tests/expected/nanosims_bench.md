# nanosims: CPU and RAM compared with the reference readers

Generated 2026-11-30 by `tests/scripts/oracle.py`.

- Machine: Intel(R) Core(TM) Ultra 9 185H, 22 threads, Linux 7.0.0-44-generic
- Bio-Formats 8.5.0 (bftools, Java 21.0.11), bioformats-rs 0.1.8
- Median of 3 runs, each a fresh process.
- scopeio: `scopeio_info --no-checksum` example, reads every plane of every series.
- CPU time and peak RAM via `tests/scripts/measure.rs` (wait4); its own footprint of about 2 MiB is included. Runs above 8192 MiB RSS are killed.
- Reference readers: convert the file to ICS, which also writes the pixels to disk. Bio-Formats times include JVM start-up.

| File | Size | Reader | Status | CPU s | Wall s | Peak RAM MiB |
|---|---:|---|---|---:|---:|---:|
| tests/reference/nanosims/OpenMIMS_doc_040702_06-05mos-03a.im | 2072 KiB | scopeio | ok | 0.004 | 0.005 | 5.8 |
| tests/reference/nanosims/OpenMIMS_doc_040702_06-05mos-03a.im | 2072 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.097 | 0.539 | 174.4 |
| tests/reference/nanosims/OpenMIMS_doc_040702_06-05mos-03a.im | 2072 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.006 | 0.007 | 14.4 |
| tests/reference/nanosims/OpenMIMS_doc_051117_05-32dRe-03b.im | 537 KiB | scopeio | ok | 0.002 | 0.003 | 5.5 |
| tests/reference/nanosims/OpenMIMS_doc_051117_05-32dRe-03b.im | 537 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.081 | 0.485 | 139.5 |
| tests/reference/nanosims/OpenMIMS_doc_051117_05-32dRe-03b.im | 537 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.003 | 0.004 | 12.7 |
| tests/reference/nanosims/RTIimage.im | 537 KiB | scopeio | ok | 0.001 | 0.002 | 5.8 |
| tests/reference/nanosims/RTIimage.im | 537 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.064 | 0.491 | 141.8 |
| tests/reference/nanosims/RTIimage.im | 537 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.003 | 0.004 | 12.9 |
| tests/reference/nanosims/first_test.im | 25626 KiB | scopeio | ok | 0.016 | 0.017 | 5.5 |
| tests/reference/nanosims/first_test.im | 25626 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.094 | 0.513 | 170.5 |
| tests/reference/nanosims/first_test.im | 25626 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.030 | 0.031 | 60.2 |
| tests/reference/nanosims/grain mode cameca.im | 27 KiB | scopeio | error: Error: UnsupportedVariant("NanoSIMS 'GRAIN MODE - IMA | 0.001 | 0.002 | 4.5 |
| tests/reference/nanosims/grain mode cameca.im | 27 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.023 | 0.479 | 108.3 |
| tests/reference/nanosims/grain mode cameca.im | 27 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.002 | 0.003 | 12.2 |
| tests/reference/nanosims/grain mode ciw.im | 27 KiB | scopeio | error: Error: UnsupportedVariant("NanoSIMS 'GRAIN MODE - IMA | 0.001 | 0.002 | 4.7 |
| tests/reference/nanosims/grain mode ciw.im | 27 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.026 | 0.481 | 108.2 |
| tests/reference/nanosims/grain mode ciw.im | 27 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.002 | 0.003 | 12.1 |
| tests/reference/nanosims/image limage.im | 30747 KiB | scopeio | ok | 0.006 | 0.007 | 5.6 |
| tests/reference/nanosims/image limage.im | 30747 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.078 | 0.508 | 170.6 |
| tests/reference/nanosims/image limage.im | 30747 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.036 | 0.037 | 70.2 |
| tests/reference/nanosims/image sun.im | 1562 KiB | scopeio | ok | 0.004 | 0.004 | 5.6 |
| tests/reference/nanosims/image sun.im | 1562 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.094 | 0.509 | 170.2 |
| tests/reference/nanosims/image sun.im | 1562 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.005 | 0.006 | 13.7 |
| tests/reference/nanosims/image windows.im | 61467 KiB | scopeio | ok | 0.010 | 0.011 | 5.7 |
| tests/reference/nanosims/image windows.im | 61467 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.080 | 0.510 | 171.2 |
| tests/reference/nanosims/image windows.im | 61467 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.070 | 0.072 | 130.2 |
| tests/reference/nanosims/line scan beam control.im | 27 KiB | scopeio | error: Error: UnsupportedVariant("NanoSIMS 'LINESCAN - BEAM  | 0.001 | 0.002 | 4.6 |
| tests/reference/nanosims/line scan beam control.im | 27 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.044 | 0.481 | 108.5 |
| tests/reference/nanosims/line scan beam control.im | 27 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.003 | 0.004 | 12.1 |
| tests/data/nanosims/aborted.im | 2 KiB | scopeio | ok | 0.001 | 0.002 | 5.3 |
| tests/data/nanosims/aborted.im | 2 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.032 | 0.479 | 106.6 |
| tests/data/nanosims/aborted.im | 2 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.002 | 0.004 | 12.1 |
| tests/data/nanosims/be_v11.im | 2 KiB | scopeio | ok | 0.000 | 0.001 | 5.4 |
| tests/data/nanosims/be_v11.im | 2 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.032 | 0.479 | 107.9 |
| tests/data/nanosims/be_v11.im | 2 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.002 | 0.003 | 12.0 |
| tests/data/nanosims/le_v4108.im | 2 KiB | scopeio | ok | 0.001 | 0.002 | 5.3 |
| tests/data/nanosims/le_v4108.im | 2 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.053 | 0.492 | 107.3 |
| tests/data/nanosims/le_v4108.im | 2 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.003 | 0.004 | 12.2 |
| tests/data/nanosims/no_data.im | 1 KiB | scopeio | error: Error: UnsupportedVariant("NanoSIMS 'GRAIN MODE - IMA | 0.001 | 0.002 | 4.7 |
| tests/data/nanosims/no_data.im | 1 KiB | bioformats | error: loci.formats.UnknownFormatException: Unknown file for | 1.077 | 0.480 | 106.3 |
| tests/data/nanosims/no_data.im | 1 KiB | bioformats-rs | error: Error opening <file>: IO error: stream did not contai | 0.002 | 0.003 | 12.2 |

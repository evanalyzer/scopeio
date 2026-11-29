//! # avi
//!
//! Fuzz target for the AVI reader: arbitrary bytes as an `.avi` file are
//! opened and read through the public API; nothing may panic.
//!
//! Run: `cargo +nightly fuzz run avi fuzz/corpus/avi` (seed the corpus
//! with `python3 -I fuzz/seed.py`).
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-04
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| scopeio_fuzz::file(data, "f.avi"));

//! # prz
//!
//! Fuzz target for the Panta Rhei reader: arbitrary bytes as a `.prz` file are
//! opened and read through the public API; nothing may panic.
//!
//! Run: `cargo +nightly fuzz run prz fuzz/corpus/prz` (seed the corpus
//! with `python3 -I fuzz/seed.py`).
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-24
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| scopeio_fuzz::file(data, "f.prz"));

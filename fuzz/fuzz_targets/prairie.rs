//! # prairie
//!
//! Fuzz target for the Prairie View reader: a folder tree (see `scopeio_fuzz::tree`)
//! whose `rec.xml` is
//! opened and read through the public API; nothing may panic.
//!
//! Run: `cargo +nightly fuzz run prairie fuzz/corpus/prairie` (seed the corpus
//! with `python3 -I fuzz/seed.py`).
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-10
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| scopeio_fuzz::tree_file(data, "rec", "rec.xml"));

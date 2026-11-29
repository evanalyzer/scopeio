//! # ome_tiff
//!
//! OME-TIFF reader tests against the reference readers.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-10-24
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

mod common;

#[test]
fn matches_reference_readers() {
    let failures = common::check_against_oracles("ome-tiff");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn corrupt_files_do_not_panic() {
    // Pixels, IFD chain and the OME-XML comment.
    common::corrupt_sweep(&common::root().join("tests/data/ome-tiff/pyramid_u16.ome.tif"), 37);
}

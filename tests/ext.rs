//! # ext
//!
//! Shortcuts of `ImageReaderExt`: whole planes, thumbnails and choosing a
//! level by resolution.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-12-10
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

mod common;

use std::sync::Arc;

use common::root;
use scopeio::{AssociatedKind, Error, ImageReader, ImageReaderExt, OutputSpec, Plane, RegionRequest};

fn open(rel: &str) -> Arc<dyn ImageReader> {
    scopeio::open(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn read_plane_reads_one_channel_of_a_whole_level() {
    let r = open("tests/data/vsi/synthetic.vsi");
    let plane = r.read_plane(0, 1, Plane::new(1, 0, 0)).unwrap();
    assert_eq!((plane.width, plane.height, plane.channels), (75, 50, 1));
    let region = r.read_region(&RegionRequest::region(0, 0, 75, 50).level(1).channel(1)).unwrap();
    assert_eq!(plane, region);
    assert!(matches!(r.read_plane(0, 1, Plane::new(2, 0, 0)), Err(Error::OutOfRange(_))));
    // A colour channel keeps its samples.
    let rgb = open("tests/data/svs/synthetic.svs").read_plane(0, 0, Plane::new(0, 0, 0)).unwrap();
    assert_eq!((rgb.width, rgb.height, rgb.channels), (40, 24, 3));
}

#[test]
fn thumbnail_shrinks_the_smallest_sufficient_level() {
    // Levels 256 x 192, 128 x 96, 64 x 48; no stored thumbnail.
    let r = open("tests/data/ome-tiff/pyramid_u16.ome.tif");
    let level = |l: usize| {
        let m = &r.series_meta(0).unwrap().levels[l];
        r.read_region(&RegionRequest::region(0, 0, m.size_x, m.size_y).level(l)).unwrap()
    };
    // A level of exactly that size is returned as it is.
    assert_eq!(r.thumbnail(0, 128).unwrap(), level(1));
    assert_eq!(r.thumbnail(0, 64).unwrap(), level(2));
    // Between levels: level 1, shrunk to 100 x 75.
    let t = r.thumbnail(0, 100).unwrap();
    assert_eq!((t.width, t.height, t.channels), (100, 75, 1));
    // Larger than the image: level 0, not enlarged.
    assert_eq!(r.thumbnail(0, 1000).unwrap(), level(0));
    assert!(matches!(r.thumbnail(0, 0), Err(Error::OutOfRange(_))));
    assert!(matches!(r.thumbnail(1, 64), Err(Error::OutOfRange(_))));
}

#[test]
fn thumbnail_uses_the_stored_thumbnail_only_if_large_enough() {
    let r = open("tests/data/svs/synthetic.svs");
    assert!(r.associated_images().contains(&AssociatedKind::Thumbnail));
    let stored = r.read_associated(&AssociatedKind::Thumbnail, &OutputSpec::default()).unwrap();
    let side = stored.width.max(stored.height);
    assert_eq!(r.thumbnail(0, side).unwrap(), stored);
    // Larger than the stored thumbnail: read from the pyramid.
    let levels = &r.series_meta(0).unwrap().levels;
    let from_level = r.thumbnail(0, side + 1).unwrap();
    assert!(levels.iter().any(|l| l.size_x.max(l.size_y) > side));
    assert_eq!(from_level.width.max(from_level.height), side + 1);
}

#[test]
fn level_for_resolution_picks_the_coarsest_level_not_coarser_than_the_target() {
    // 250 nm/px; levels 1x and 2x.
    let r = open("tests/data/svs/synthetic.svs");
    assert_eq!(r.series_meta(0).unwrap().physical_size.x_nm, Some(250.0));
    assert_eq!(r.level_for_resolution(0, 250.0).unwrap(), (0, 1.0));
    assert_eq!(r.level_for_resolution(0, 500.0).unwrap(), (1, 1.0));
    assert_eq!(r.level_for_resolution(0, 1000.0).unwrap(), (1, 0.5));
    let (level, scale) = r.level_for_resolution(0, 400.0).unwrap();
    assert_eq!(level, 0);
    assert!((scale - 0.625).abs() < 1e-12);
    // Finer than level 0: enlarge level 0.
    assert_eq!(r.level_for_resolution(0, 125.0).unwrap(), (0, 2.0));
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(r.level_for_resolution(0, bad), Err(Error::OutOfRange(_))), "{bad}");
    }
}

#[test]
fn level_for_resolution_needs_a_physical_size() {
    let r = open("tests/data/ome-tiff/pyramid_u16.ome.tif");
    assert_eq!(r.series_meta(0).unwrap().physical_size.x_nm, None);
    let err = r.level_for_resolution(0, 500.0).unwrap_err();
    assert!(matches!(err, Error::MissingMetadata(_)), "{err}");
    assert!(err.to_string().contains("no physical pixel size"), "{err}");
}

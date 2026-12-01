//! # incell
//!
//! IN Cell Analyzer reader tests against the reference readers and
//! synthetic acquisitions.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-04
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

mod common;

#[test]
fn matches_reference_readers() {
    let failures = common::check_against_oracles("incell");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

use common::{crc, decode_level, read_tsv, root};
use scopeio::{FormatId, Plane};

fn sample(name: &str) -> std::path::PathBuf {
    root().join("tests/data/incell").join(name)
}

#[test]
fn synthetic_acquisitions_match_truth() {
    for t in read_tsv(&sample("truth.tsv")) {
        let r = scopeio::open(&sample(&t["file"])).unwrap();
        assert_eq!(r.format().id, FormatId::InCell, "{}", t["file"]);
        let s: usize = t["series"].parse().unwrap();
        assert_eq!(crc(&decode_level(r.as_ref(), s, 0).unwrap().pixels), t["crc32"], "{} series {s}", t["file"]);
    }
}

#[test]
fn synthetic_metadata() {
    let r = scopeio::open(&sample("listed/plate.xdce")).unwrap();
    assert_eq!(r.series_count(), 4);
    let m = r.series_meta(3).unwrap();
    assert_eq!((m.size_c, m.size_z, m.size_t, m.name.as_deref()), (2, 2, 1, Some("well C04 field 2")));
    assert_eq!((m.physical_size.x_nm, m.physical_size.z_nm), (Some(325.0), Some(1500.0)));
    assert_eq!(
        (m.channels[1].name.as_deref(), m.channels[1].emission_wavelength_nm, m.channels[1].exposure_s),
        (Some("FITC_511"), Some(511.0), Some(0.2))
    );
    let plate = &r.plates()[0];
    assert_eq!((plate.rows, plate.cols, plate.wells.len()), (8, 12, 4));
    assert_eq!((plate.wells[2].row, plate.wells[2].col, plate.wells[2].field), (2, 3, 0));
    let p = r.plane_meta(0, Plane::new(1, 1, 0)).unwrap();
    assert_eq!((p.delta_t_s, p.position.and_then(|p| p.z_nm)), (Some(11.0), Some(101_500.0)));
    let r = scopeio::open(&sample("named/plate.xdce")).unwrap();
    assert_eq!((r.series_count(), r.series_meta(0).unwrap().size_c), (1, 2));
}

#[test]
fn corrupt_files_do_not_panic() {
    common::corrupt_sweep(&sample("listed/plate.xdce"), 97);
}

/// MetaXpress 6.7 acquisitions written in the IN Carta `.xdce` layout
/// (Zenodo 24465906, CC BY 4.0, Fabien Kuttler, EPFL; fetched with
/// `fetch_zenodo.py 24465906 <zip>` and unzipped). Neither reference reader
/// opens them, so every plane is compared with its listed TIFF file read
/// on its own.
const METAXPRESS: [&str; 5] = [
    "NoZslices/DemoPlate/DemoPlate.xdce",
    "ZslicesAndProjection/DemoPlate/DemoPlate.xdce",
    "ZslicesAndProjection/DemoPlate/DemoPlate_Projection/DemoPlate_Projection.xdce",
    "MixSingleSliceAndZslicesAndProjection/DemoPlate/DemoPlate.xdce",
    "MixSingleSliceAndZslicesAndProjection/DemoPlate/DemoPlate_Projection/DemoPlate_Projection.xdce",
];

/// `(row, col, field, wave, z, t, file name)` of every `Image` entry.
fn listed_images(xdce: &str) -> Vec<(u32, u32, u32, u32, u32, u32, String)> {
    let attr = |s: &str, key: &str| -> Option<String> {
        let at = s.find(&format!("{key}=\""))? + key.len() + 2;
        Some(s[at..at + s[at..].find('"')?].to_string())
    };
    let num = |s: &str, key: &str| attr(s, key).and_then(|v| v.parse().ok()).unwrap();
    xdce.split("<Image ")
        .skip(1)
        .map(|im| {
            let im = &im[..im.find("</Image>").unwrap()];
            let row = num(&im[im.find("<Row").unwrap()..], "number");
            let col = num(&im[im.find("<Column").unwrap()..], "number");
            let id = &im[im.find("<Identifier").unwrap()..];
            (row, col, num(id, "field_index"), num(id, "wave_index"), num(id, "z_index"), num(id, "time_index"), attr(im, "filename").unwrap())
        })
        .collect()
}

#[test]
fn metaxpress_xdce_planes_match_their_files() {
    let dir = root().join("tests/reference/zenodo-24465906");
    for name in METAXPRESS {
        let path = dir.join(name);
        if !path.exists() {
            continue;
        }
        let r = scopeio::open(&path).unwrap();
        assert_eq!(r.format().id, FormatId::InCell, "{name}");
        let xdce = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        let images = listed_images(&xdce);
        let mut series: Vec<(u32, u32, u32)> = images.iter().map(|i| (i.0, i.1, i.2)).collect();
        series.sort();
        series.dedup();
        assert_eq!(r.series_count(), series.len(), "{name}");
        let full = scopeio::Region::new(0, 0, 2048, 2048);
        for (row, col, field, wave, z, t, file) in &images {
            let s = series.binary_search(&(*row, *col, *field)).unwrap();
            let ours = common::read(r.as_ref(), s, 0, Plane::new(*wave, *z, *t), full).unwrap();
            let tiff = scopeio::open(&path.parent().unwrap().join(file)).unwrap();
            let want = common::read(tiff.as_ref(), 0, 0, Plane::new(0, 0, 0), full).unwrap();
            assert!(ours == want, "{name}: {file} as series {s} c {wave} z {z} t {t}");
        }
    }
}

#[test]
fn metaxpress_xdce_metadata() {
    let dir = root().join("tests/reference/zenodo-24465906");
    let path = dir.join(METAXPRESS[1]);
    if !path.exists() {
        return;
    }
    let r = scopeio::open(&path).unwrap();
    assert_eq!(r.series_count(), 24);
    let m = r.series_meta(0).unwrap();
    assert_eq!((m.size_c, m.size_z, m.size_t, m.name.as_deref()), (3, 4, 1, Some("well A01 field 1")));
    assert_eq!((m.physical_size.x_nm, m.physical_size.z_nm), (Some(341.4), Some(2000.0)));
    let names: Vec<_> = m.channels.iter().map(|c| c.name.as_deref().unwrap_or("")).collect();
    assert_eq!(names, ["DAPI", "FITC", "Cy5"]);
    let em: Vec<_> = m.channels.iter().map(|c| c.emission_wavelength_nm).collect();
    assert_eq!(em, [Some(452.0), Some(520.0), Some(692.0)]);
    let plate = &r.plates()[0];
    assert_eq!((plate.name.as_deref(), plate.rows, plate.cols, plate.wells.len()), (Some("DemoPlate"), 16, 24, 24));
    // "14" with unit ".89": 14.89 ms.
    let ex = m.channels[0].exposure_s.unwrap();
    assert!((ex - 0.01489).abs() < 1e-9, "{ex}");
}

//! # nanosims
//!
//! CAMECA NanoSIMS reader tests against the `sims` reference reader and
//! synthetic files.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-30
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

mod common;

use common::{crc, decode_level, read_tsv, root};
use scopeio::{Error, FormatId, MassSpectrometryTechnique, PixelType};
use serde_json::Value;

/// Pixels, shape, type and pixel size against `sims` (`sims` rows of
/// `tests/expected/nanosims.tsv`, real samples from
/// `tests/scripts/fetch_nanosims.py`; skipped when not downloaded).
#[test]
fn matches_reference_readers() {
    let failures = common::check_against_oracles("nanosims");
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

fn sample(name: &str) -> std::path::PathBuf {
    root().join("tests/data/nanosims").join(name)
}

#[test]
fn synthetic_samples_match_spec_truth() {
    for t in read_tsv(&sample("truth.tsv")) {
        let r = scopeio::open(&sample(&t["file"])).unwrap();
        assert_eq!(r.format().id, FormatId::Nanosims);
        assert_eq!(crc(&decode_level(r.as_ref(), 0, 0).unwrap().pixels), t["crc32"], "{}", t["file"]);
    }
}

#[test]
fn synthetic_metadata() {
    let r = scopeio::open(&sample("be_v11.im")).unwrap();
    let m = r.series_meta(0).unwrap().clone();
    assert_eq!((m.levels[0].size_x, m.levels[0].size_y), (7, 5));
    assert_eq!((m.size_c, m.size_z, m.size_t, m.pixel_type), (3, 1, 2, PixelType::U16));
    assert_eq!(m.physical_size.x_nm, Some(500.0));
    assert_eq!(m.physical_size.y_nm, Some(500.0));
    let names: Vec<_> = m.channels.iter().map(|c| c.name.as_deref()).collect();
    assert_eq!(names, [Some("12C"), Some("SE"), Some("13C")]);
    let mz: Vec<_> = m.channels.iter().map(|c| c.mz).collect();
    assert_eq!(mz, [Some(12.0), None, Some(13.003)], "no m/z for the SE detector");
    assert_eq!(m.mass_spectrometry.as_ref().and_then(|s| s.technique), Some(MassSpectrometryTechnique::Sims));
    assert_eq!(m.channels[0].exposure_s, Some(0.01), "dwell = 0.35 s / 35 pixels");
    assert_eq!(m.acquisition_date.as_deref(), Some("2011-01-07T20:06:00"));
    let stage = m.stage_position.unwrap();
    assert_eq!((stage.x_nm, stage.y_nm, stage.z_nm), (Some(-1_234_000.0), Some(5_678_000.0), Some(4_100_000.0)));
    assert_eq!(m.experimenter.and_then(|e| e.user_name).as_deref(), Some("synthetic"));
    assert_eq!(m.description.as_deref(), Some("IMAGE ACQUISITION"));
    let o = r.original_metadata(0).unwrap().pairs;
    let get = |k: &str| o.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!((get("Mass 3 (amu)"), get("Mass 2 trolley index"), get("File version")), (Some("13.003"), Some("8"), Some("11")));

    // No beam block in this file.
    let ms = m.mass_spectrometry.unwrap();
    assert_eq!((ms.primary_ion, ms.primary_energy_ev), (None, None));

    let lr = scopeio::open(&sample("le_v4108.im")).unwrap();
    let l = lr.series_meta(0).unwrap().clone();
    assert_eq!((l.levels[0].size_x, l.levels[0].size_y, l.size_c, l.pixel_type), (4, 6, 2, PixelType::U32));
    let ms = l.mass_spectrometry.clone().unwrap();
    assert_eq!((ms.primary_ion.as_deref(), ms.primary_energy_ev, ms.probe_current_na, ms.polarity), (Some("Cs+"), Some(16001.0), None, None));
    let o = lr.original_metadata(0).unwrap().pairs;
    let get = |k: &str| o.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!((get("Primary current start (raw)"), get("Primary current end (raw)")), (Some("1234"), Some("")), "i32::MAX = not measured");
    assert_eq!(l.channels[1].name.as_deref(), Some("12C 14N"));

    // An aborted acquisition keeps its complete frames.
    let a = scopeio::open(&sample("aborted.im")).unwrap().series_meta(0).unwrap().clone();
    assert_eq!(a.size_t, 2);
}

#[test]
fn header_only_files_are_unsupported_variants() {
    assert!(matches!(scopeio::open(&sample("no_data.im")), Err(Error::UnsupportedVariant(_))));
}

#[test]
fn corrupt_files_do_not_panic() {
    common::corrupt_sweep(&sample("be_v11.im"), 7);
    common::corrupt_sweep(&sample("le_v4108.im"), 7);
}

/// Metadata against `sims` (black box, `tests/scripts/oracle_sims.py`).
///
/// The dumps of the real samples stay uncommitted in
/// `tests/reference/nanosims_sims/` and are compared when present; `sims`
/// does not read the minimal synthetic files (it needs header blocks they
/// do not have).
#[test]
fn metadata_matches_sims() {
    let dir = root().join("tests/reference/nanosims_sims");
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    let mut compared = 0;
    for dump in entries.flatten().map(|e| e.path()) {
        let name = dump.file_stem().unwrap().to_string_lossy().into_owned();
        let path = root().join("tests/reference/nanosims").join(&name);
        if !path.exists() {
            continue;
        }
        let d: Value = serde_json::from_str(&std::fs::read_to_string(&dump).unwrap()).unwrap();
        if d.as_object().is_none_or(|o| o.is_empty()) {
            continue;
        }
        let r = match scopeio::open(&path) {
            Err(Error::UnsupportedVariant(_)) => {
                assert_eq!(d["data included"], false, "{name}: only header-only files are refused");
                continue;
            }
            r => r.unwrap(),
        };
        let m = r.series_meta(0).unwrap().clone();
        let o = r.original_metadata(0).unwrap().pairs;
        let get = |k: &str| o.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let int = |v: &Value| v.as_i64().unwrap().to_string();

        let labels: Vec<String> = d["label list"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        let names: Vec<String> = m.channels.iter().map(|c| c.name.clone().unwrap_or_default()).collect();
        assert_eq!(names, labels, "{name}: channel names");
        let image = &d["Image"];
        assert_eq!((m.levels[0].size_x, m.levels[0].size_y), (image["width"].as_u64().unwrap(), image["height"].as_u64().unwrap()), "{name}");
        assert_eq!((m.size_c as u64, m.size_t as u64), (image["masses"].as_u64().unwrap(), image["planes"].as_u64().unwrap()), "{name}");
        assert_eq!(get("Raster (nm)"), int(&image["raster"]), "{name}: raster");
        assert_eq!(get("Image type"), int(&image["type"]), "{name}: image type");
        assert_eq!(get("Image file name"), image["original filename"].as_str().unwrap(), "{name}");
        assert_eq!(m.acquisition_date.as_deref(), d["date"].as_str(), "{name}: date");
        assert_eq!(m.description.unwrap_or_default().to_lowercase(), d["analysis type"].as_str().unwrap(), "{name}: analysis type");
        assert_eq!(m.experimenter.and_then(|e| e.user_name).unwrap_or_default(), d["user name"].as_str().unwrap(), "{name}: user");
        let stage = m.stage_position.unwrap_or_default();
        let um = |v: Option<f64>| v.map_or(0, |v| (v / 1e3) as i64);
        assert_eq!(
            (um(stage.x_nm), um(stage.y_nm), um(stage.z_nm)),
            (d["sample x"].as_i64().unwrap(), d["sample y"].as_i64().unwrap(), d["sample z"].as_i64().unwrap()),
            "{name}: stage"
        );
        for (key, ours) in [
            ("file version", "File version"),
            ("file type", "File type"),
            ("analysis duration", "Analysis duration (s)"),
            ("frames", "Frames (analysis)"),
        ] {
            assert_eq!(get(ours), int(&d[key]), "{name}: {key}");
        }
        // Mass records by label (sims keys them by label; duplicates collapse).
        for (label, rec) in d["MassTable"].as_object().unwrap() {
            let k = labels.iter().position(|l| l == label).unwrap() + 1;
            assert_eq!(get(&format!("Mass {k} trolley index")), int(&rec["trolley index"]), "{name}: {label}");
            let close = |ours: String, theirs: &Value| (ours.parse::<f64>().unwrap() - theirs.as_f64().unwrap()).abs() < 1e-9;
            assert!(close(get(&format!("Mass {k} (amu)")), &rec["mass"]), "{name}: {label} mass");
            assert!(close(get(&format!("Mass {k} frame counting time (s)")), &rec["frame count time"]), "{name}: {label} time");
            let mass = rec["mass"].as_f64().unwrap();
            let mz = m.channels[k - 1].mz;
            assert!(if mass > 0.0 { mz.is_some_and(|v| (v - mass).abs() < 1e-9) } else { mz.is_none() }, "{name}: {label} m/z {mz:?}");
        }
        // Primary beam.
        let pb = &d["PrimaryBeam"];
        let ms = m.mass_spectrometry.clone().unwrap();
        assert_eq!(ms.primary_ion.as_deref(), pb["source"].as_str(), "{name}: source");
        assert_eq!(get("Analysis version"), int(&d["analysis version"]), "{name}: analysis version");
        for (key, ours) in [("current start", "Primary current start (raw)"), ("current end", "Primary current end (raw)")] {
            let theirs = pb[key].as_i64().filter(|c| *c != i32::MAX as i64).map(|c| c.to_string()).unwrap_or_default();
            assert_eq!(get(ours), theirs, "{name}: {key}");
        }
        let hv = pb["hv cesium"].as_i64().map(|v| v.to_string()).unwrap_or_default();
        assert_eq!(get("Cesium source HV (V)"), hv, "{name}: hv cesium");
        let close = |ours: String, theirs: &Value| (ours.parse::<f64>().unwrap() - theirs.as_f64().unwrap()).abs() < 1e-9;
        assert!(close(get("E0P (V)"), &pb["E0P"]), "{name}: E0P");
        assert!(close(get("E0W (V)"), &d["SecondaryBeam"]["E0W"]), "{name}: E0W");
        let energy = pb["hv cesium"].as_f64().map(|hv| hv - d["SecondaryBeam"]["E0W"].as_f64().unwrap());
        assert_eq!(ms.primary_energy_ev.map(|e| e.round()), energy.map(f64::round), "{name}: impact energy");
        compared += 1;
    }
    eprintln!("compared the metadata of {compared} files with sims");
}

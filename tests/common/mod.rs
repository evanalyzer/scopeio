//! # common
//!
//! Helpers shared by the format tests: loading reference results generated
//! by `tests/scripts/oracle.py` and comparing scopeio's output with them.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-10-24
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

#![allow(dead_code)]

pub mod crc32;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use scopeio::{ChannelSelect, ImageReader, OutputSpec, Plane, Region, RegionRequest};

/// Repository root.
pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Reads a tab-separated file with a header line into one map per row.
pub fn read_tsv(path: &Path) -> Vec<HashMap<String, String>> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
    let header: Vec<String> = lines.next().expect("header line").split('\t').map(String::from).collect();
    lines.map(|l| header.iter().cloned().zip(l.split('\t').map(String::from)).collect()).collect()
}

/// Pixel data of one series in the layout of the reference ICS output:
/// samples of all channels interleaved per pixel, then x, y, z, t.
pub struct Series {
    pub width: u64,
    pub height: u64,
    pub size_z: u32,
    pub size_t: u32,
    pub channels: usize,
    pub pixel_type: String,
    pub phys_x_nm: Option<f64>,
    pub phys_y_nm: Option<f64>,
    pub pixels: Vec<u8>,
}

/// Decodes every series of a file at full resolution.
#[allow(dead_code)]
pub fn decode(reader: &dyn ImageReader) -> scopeio::Result<Vec<Series>> {
    (0..reader.series_count()).map(|s| decode_level(reader, s, 0)).collect()
}

/// An opened file whose series are decoded on demand; only the last one is
/// kept, so large multi-series files fit in memory.
struct Lazy {
    reader: std::sync::Arc<dyn ImageReader>,
    last: Option<(usize, std::rc::Rc<Series>)>,
}

impl Lazy {
    fn len(&self) -> usize {
        self.reader.series_count()
    }

    fn get(&mut self, series: usize) -> scopeio::Result<std::rc::Rc<Series>> {
        if let Some((i, s)) = &self.last
            && *i == series
        {
            return Ok(s.clone());
        }
        self.last = None;
        let s = std::rc::Rc::new(decode_level(self.reader.as_ref(), series, 0)?);
        self.last = Some((series, s.clone()));
        Ok(s)
    }
}

/// All samples of all channels, alpha included, interleaved per pixel.
fn all_channels(size_c: u32) -> (ChannelSelect, OutputSpec) {
    (ChannelSelect::Channels((0..size_c).collect()), OutputSpec { keep_alpha: true, ..Default::default() })
}

/// Native bytes of channel `plane.c` (all samples, alpha kept) of `region`.
pub fn read(reader: &dyn ImageReader, series: usize, level: usize, plane: Plane, region: Region) -> scopeio::Result<Vec<u8>> {
    let req = RegionRequest {
        series,
        level,
        z: plane.z,
        t: plane.t,
        channels: ChannelSelect::Channel(plane.c),
        region,
        output: OutputSpec { keep_alpha: true, ..Default::default() },
    };
    Ok(reader.read_region(&req)?.as_bytes().to_vec())
}

/// Decodes `region` of one level of one series.
pub fn decode_region(reader: &dyn ImageReader, s: usize, level: usize, region: Region) -> scopeio::Result<Series> {
    let meta = reader.series_meta(s)?;
    let mut req = RegionRequest::new(s, level, region);
    (req.channels, req.output) = all_channels(meta.size_c);
    let mut pixels = Vec::new();
    for t in 0..meta.size_t {
        for z in 0..meta.size_z {
            (req.z, req.t) = (z, t);
            pixels.extend_from_slice(reader.read_region(&req)?.as_bytes());
        }
    }
    Ok(Series {
        width: region.width,
        height: region.height,
        size_z: meta.size_z,
        size_t: meta.size_t,
        channels: meta.samples_per_pixel as usize * meta.size_c as usize,
        pixel_type: format!("{:?}", meta.pixel_type),
        phys_x_nm: meta.physical_size.x_nm,
        phys_y_nm: meta.physical_size.y_nm,
        pixels,
    })
}

/// Decodes one resolution level of one series.
pub fn decode_level(reader: &dyn ImageReader, s: usize, level_index: usize) -> scopeio::Result<Series> {
    let meta = reader.series_meta(s)?;
    let level = &meta.levels[level_index];
    let mut req = RegionRequest::new(s, level_index, Region::new(0, 0, level.size_x, level.size_y));
    (req.channels, req.output) = all_channels(meta.size_c);
    let mut pixels = Vec::new();
    for t in 0..meta.size_t {
        for z in 0..meta.size_z {
            (req.z, req.t) = (z, t);
            pixels.extend_from_slice(reader.read_region(&req)?.as_bytes());
        }
    }
    Ok(Series {
        width: level.size_x,
        height: level.size_y,
        size_z: meta.size_z,
        size_t: meta.size_t,
        channels: meta.samples_per_pixel as usize * meta.size_c as usize,
        pixel_type: format!("{:?}", meta.pixel_type),
        phys_x_nm: meta.physical_size.x_nm,
        phys_y_nm: meta.physical_size.y_nm,
        pixels,
    })
}

/// Block means per channel as in `grid()` of `tests/scripts/oracle.py`.
pub fn grid(pixels: &[u8], pixel_type: &str, channels: usize, width: usize, height: usize) -> Vec<f64> {
    const GRID: usize = 8;
    const SAMPLES: usize = 64;
    let bytes = match pixel_type {
        "U8" | "I8" => 1,
        "U16" | "I16" => 2,
        "U32" | "I32" | "F32" => 4,
        _ => 8,
    };
    let value = |i: usize| -> f64 {
        let b = &pixels[i * bytes..(i + 1) * bytes];
        match pixel_type {
            "U8" => b[0] as f64,
            "I8" => b[0] as i8 as f64,
            "U16" => u16::from_ne_bytes([b[0], b[1]]) as f64,
            "I16" => i16::from_ne_bytes([b[0], b[1]]) as f64,
            "U32" => u32::from_ne_bytes(b.try_into().unwrap()) as f64,
            "I32" => i32::from_ne_bytes(b.try_into().unwrap()) as f64,
            "F32" => f32::from_ne_bytes(b.try_into().unwrap()) as f64,
            _ => f64::from_ne_bytes(b.try_into().unwrap()),
        }
    };
    let (sx, sy) = (width.div_ceil(SAMPLES), height.div_ceil(SAMPLES));
    let plane_len = width * height * channels;
    let planes = pixels.len() / bytes / plane_len.max(1);
    let mut sums = vec![0.0; channels * GRID * GRID];
    let mut counts = vec![0usize; channels * GRID * GRID];
    for p in 0..planes {
        for y in (0..height).step_by(sy) {
            let gy = y * GRID / height;
            for x in (0..width).step_by(sx) {
                let gx = x * GRID / width;
                let at = p * plane_len + (y * width + x) * channels;
                for c in 0..channels {
                    let i = (c * GRID + gy) * GRID + gx;
                    sums[i] += value(at + c);
                    counts[i] += 1;
                }
            }
        }
    }
    sums.iter().zip(&counts).map(|(s, &n)| if n > 0 { s / n as f64 } else { f64::NAN }).collect()
}

pub fn crc(data: &[u8]) -> String {
    let mut c = crc32::Crc32::new();
    c.update(data);
    format!("{:08x}", c.finish())
}

/// Differences between one decoded series and one reference row.
///
/// With `tolerance`, pixels are compared by block means instead of CRC-32.
fn compare(ours: &Series, r: &HashMap<String, String>, tolerance: Option<f64>) -> Vec<String> {
    let mut diffs = Vec::new();
    let mut field = |name: &str, ours: String| {
        if r[name] != ours {
            diffs.push(format!("{name}: ours {ours}, reference {}", r[name]));
        }
    };
    field("width", ours.width.to_string());
    field("height", ours.height.to_string());
    field("size_z", ours.size_z.to_string());
    field("size_t", ours.size_t.to_string());
    field("pixel_type", ours.pixel_type.clone());
    for (name, value) in [("phys_x_nm", ours.phys_x_nm), ("phys_y_nm", ours.phys_y_nm)] {
        if let (Ok(reference), Some(v)) = (r[name].parse::<f64>(), value) {
            if (reference - v).abs() > 1e-3 * reference.abs().max(1.0) {
                diffs.push(format!("{name}: ours {v}, reference {reference}"));
            }
        } else if r[name] != "-" && value.is_none() {
            diffs.push(format!("{name}: ours unknown, reference {}", r[name]));
        }
    }
    let ref_channels: usize = r["channels"].parse().unwrap_or(0);
    let pixels = if ours.channels == 1 && ref_channels == 3 {
        // Gray output against a reference that expanded a gray palette to RGB.
        ours.pixels.iter().flat_map(|&v| [v, v, v]).collect()
    } else {
        if ours.channels != ref_channels {
            diffs.push(format!("channels: ours {}, reference {ref_channels}", ours.channels));
        }
        ours.pixels.clone()
    };
    if let Some(tol) = tolerance {
        let channels = ref_channels.max(1);
        let ours_grid = grid(&pixels, &ours.pixel_type, channels, ours.width as usize, ours.height as usize);
        let ref_grid: Vec<f64> = r["grid"].split(',').map(|v| v.parse().unwrap_or(f64::NAN)).collect();
        let worst = ours_grid.iter().zip(&ref_grid).filter(|(a, b)| a.is_finite() && b.is_finite()).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        if ours_grid.len() != ref_grid.len() || worst > tol {
            diffs.push(format!("block means differ by up to {worst:.2}, tolerance {tol}"));
        }
        return diffs;
    }
    let ours_crc = crc(&pixels);
    if ours_crc != r["crc32"] {
        diffs.push(format!("crc32: ours {ours_crc}, reference {}", r["crc32"]));
    }
    diffs
}

/// Level `series - (count - 1)` of the last of `count` series, if it exists.
/// Series `series` of a reference that lists every pyramid level as a
/// series of its own (Bio-Formats' default), when `total` reference series
/// equal the levels of all our series.
fn flattened_level(path: &Path, total: usize, series: usize) -> Option<(Series, f64)> {
    let reader = scopeio::open(path).ok()?;
    let flat: Vec<(usize, usize)> =
        (0..reader.series_count()).flat_map(|s| (0..reader.series_meta(s).map(|m| m.levels.len()).unwrap_or(1)).map(move |l| (s, l))).collect();
    if flat.len() != total || flat.len() == reader.series_count() {
        return None;
    }
    let &(s, l) = flat.get(series)?;
    let f = downsample(reader.as_ref(), s, l);
    decode_level(reader.as_ref(), s, l).ok().map(|d| (d, f))
}

/// Downsample of `level`, 1 if unknown.
fn downsample(reader: &dyn ImageReader, series: usize, level: usize) -> f64 {
    reader.series_meta(series).ok().and_then(|m| m.levels.get(level).map(|l| l.downsample)).unwrap_or(1.0)
}

/// Compares a level (or a region of it): references give a level the pixel
/// size of level 0 or its own, the latter possibly from the level's own
/// rounded resolution (within 1 %).
fn compare_level(mut s: Series, r: &HashMap<String, String>, tolerance: Option<f64>, f: f64) -> Vec<String> {
    let first = compare(&s, r, tolerance);
    if f == 1.0 {
        return first;
    }
    let near = |ours: Option<f64>, key: &str| {
        let scaled = ours.map(|v| v * f);
        match (scaled, r[key].parse::<f64>()) {
            (Some(v), Ok(reference)) if (v - reference).abs() <= 0.01 * reference.abs() => Some(reference),
            _ => scaled,
        }
    };
    s.phys_x_nm = near(s.phys_x_nm, "phys_x_nm");
    s.phys_y_nm = near(s.phys_y_nm, "phys_y_nm");
    let scaled = compare(&s, r, tolerance);
    if scaled.len() < first.len() { scaled } else { first }
}

fn level_of_last_series(path: &Path, count: usize, series: usize) -> Option<Series> {
    let reader = scopeio::open(path).ok()?;
    let last = count.checked_sub(1)?;
    let level = series - last;
    if level >= reader.series_meta(last).ok()?.levels.len() {
        return None;
    }
    decode_level(reader.as_ref(), last, level).ok()
}

/// `diffs` without those of the `fields` a divergence row ignores: an
/// `ignore` column lists metadata fields known to differ (e.g. a
/// reference's wrong unit) while the pixels are still compared.
fn without_ignored(mut diffs: Vec<String>, fields: Option<&Vec<String>>) -> Vec<String> {
    if let Some(fields) = fields {
        diffs.retain(|d| !fields.iter().any(|f| d.split_once(':').is_some_and(|(name, _)| name == f)));
    }
    diffs
}

/// Compares scopeio with all reference rows of a format.
///
/// Reads `tests/expected/<format>.tsv` and `<format>_divergences.tsv`.
/// A (file, tool) pair listed as divergence without tolerance must differ
/// (unless it only names ignored fields: then the rest must match exactly);
/// with a tolerance, its block means must agree within it (lossy codecs).
/// Every other successful reference must match exactly. An optional
/// `ignore` column names metadata fields (e.g. `phys_x_nm,phys_y_nm`) not
/// compared for that (file, tool). A (file, `scopeio`)
/// entry marks a file scopeio cannot read yet. Missing external sample
/// files are skipped.
///
/// # Returns
///
/// One message per failure.
pub fn check_against_oracles(format: &str) -> Vec<String> {
    let expected = root().join("tests/expected");
    let rows = read_tsv(&expected.join(format!("{format}.tsv")));
    // Keyed by file, tool and series; an optional `series` column limits an
    // entry to one reference series.
    let divergence_rows = read_tsv(&expected.join(format!("{format}_divergences.tsv")));
    let divergences: HashMap<(String, String), Option<f64>> = divergence_rows
        .iter()
        .filter(|d| d.get("series").is_none_or(|s| s.is_empty() || s == "-"))
        .filter(|d| d.get("crop").is_none_or(|c| c.is_empty() || c == "-"))
        .map(|d| ((d["file"].clone(), d["tool"].clone()), d.get("tolerance").and_then(|t| t.parse().ok())))
        .collect();
    let series_divergences: HashMap<(String, String, String), Option<f64>> = divergence_rows
        .iter()
        .filter(|d| d.get("crop").is_none_or(|c| c.is_empty() || c == "-"))
        .filter_map(|d| {
            let s = d.get("series").filter(|s| !s.is_empty() && *s != "-")?;
            Some(((d["file"].clone(), d["tool"].clone(), s.clone()), d.get("tolerance").and_then(|t| t.parse().ok())))
        })
        .collect();
    // An optional `crop` column limits an entry to one cropped reference.
    let crop_divergences: HashMap<(String, String, String), Option<f64>> = divergence_rows
        .iter()
        .filter_map(|d| {
            let c = d.get("crop").filter(|c| !c.is_empty() && *c != "-")?;
            Some(((d["file"].clone(), d["tool"].clone(), c.clone()), d.get("tolerance").and_then(|t| t.parse().ok())))
        })
        .collect();

    let ignored: HashMap<(String, String), Vec<String>> = divergence_rows
        .iter()
        .filter_map(|d| {
            let fields = d.get("ignore").filter(|v| !v.is_empty() && *v != "-")?;
            Some(((d["file"].clone(), d["tool"].clone()), fields.split(',').map(|f| f.trim().to_string()).collect()))
        })
        .collect();
    // General (file, tool) entries that only name ignored fields.
    let ignore_only: std::collections::HashSet<(String, String)> = divergence_rows
        .iter()
        .filter(|d| d.get("ignore").is_some_and(|v| !v.is_empty() && v != "-"))
        .filter(|d| d.get("tolerance").is_none_or(|v| v.is_empty() || v == "-"))
        .filter(|d| d.get("series").is_none_or(|s| s.is_empty() || s == "-") && d.get("crop").is_none_or(|c| c.is_empty() || c == "-"))
        .map(|d| (d["file"].clone(), d["tool"].clone()))
        .collect();
    let mut failures = Vec::new();
    let mut decoded: HashMap<String, Result<Lazy, String>> = HashMap::new();
    let mut skipped = 0;
    for r in &rows {
        let path = root().join(&r["file"]);
        if !path.exists() {
            skipped += 1;
            continue;
        }
        let key = (r["file"].clone(), r["tool"].clone());
        let series_key = (r["file"].clone(), r["tool"].clone(), r["series"].clone());
        let crop_key = (r["file"].clone(), r["tool"].clone(), r.get("crop").cloned().unwrap_or_default());
        let specific = crop_divergences.get(&crop_key).or(series_divergences.get(&series_key));
        let entry = specific.or(divergences.get(&key));
        let tolerance = entry.copied().flatten();
        // Without tolerance an entry must differ, unless it is a general
        // entry that only names ignored fields: then the rest must match.
        let listed = entry.is_some() && tolerance.is_none() && (specific.is_some() || !ignore_only.contains(&key));
        // A (file, "scopeio") divergence marks files scopeio cannot read yet.
        let unsupported = divergences.contains_key(&(r["file"].clone(), "scopeio".to_string()));
        let cropped =
            r.get("crop").is_some_and(|c| c.as_str() != "-") || r.get("ours_series").is_some_and(|v| v.starts_with("assoc:") || v.contains('/'));
        if (r["status"] != "ok" || cropped) && !unsupported {
            if r["status"] != "ok" {
                continue;
            }
        } else {
            // Open files only when a row needs them; a file scopeio cannot
            // read fails to open or to decode its first series.
            let ours = decoded.entry(r["file"].clone()).or_insert_with(|| {
                let mut lazy = scopeio::open(&path).map(|reader| Lazy { reader, last: None }).map_err(|e| e.to_string())?;
                if lazy.len() > 0 {
                    lazy.get(0).map_err(|e| e.to_string())?;
                }
                Ok(lazy)
            });
            match (ours, unsupported) {
                (Ok(_), true) => {
                    failures.push(format!("{}: listed as unreadable by scopeio but opens now", r["file"]));
                    continue;
                }
                (Err(_), true) => continue,
                (Ok(_), false) => {}
                (Err(e), false) => {
                    failures.push(format!("{}: scopeio failed: {e}", r["file"]));
                    continue;
                }
            }
            if r["status"] != "ok" {
                continue;
            }
        }
        // Associated images: `assoc:<kind>`.
        if let Some(kind) = r.get("ours_series").and_then(|v| v.strip_prefix("assoc:")) {
            let kind = match kind {
                "label" => scopeio::AssociatedKind::Label,
                "macro" => scopeio::AssociatedKind::Macro,
                "thumbnail" => scopeio::AssociatedKind::Thumbnail,
                other => scopeio::AssociatedKind::Other(other.to_string()),
            };
            let spec = OutputSpec { keep_alpha: true, ..Default::default() };
            let diffs = match scopeio::open(&path).and_then(|reader| reader.read_associated(&kind, &spec)) {
                Ok(img) => {
                    let s = Series {
                        width: img.width,
                        height: img.height,
                        size_z: 1,
                        size_t: 1,
                        channels: img.channels as usize,
                        pixel_type: format!("{:?}", img.data.pixel_type()),
                        phys_x_nm: None,
                        phys_y_nm: None,
                        pixels: img.as_bytes().to_vec(),
                    };
                    // Associated images have no pixel size of their own.
                    let mut row = r.clone();
                    row.insert("phys_x_nm".into(), "-".into());
                    row.insert("phys_y_nm".into(), "-".into());
                    compare(&s, &row, tolerance)
                }
                Err(e) => vec![format!("associated {kind:?}: {e}")],
            };
            let diffs = without_ignored(diffs, ignored.get(&key));
            match (diffs.is_empty(), listed) {
                (false, false) => failures.push(format!("{} vs {} {kind:?}: {}", r["file"], r["tool"], diffs.join("; "))),
                (true, true) => failures.push(format!("{} vs {}: listed as divergence but matches now", r["file"], r["tool"])),
                _ => {}
            }
            continue;
        }
        // `ours_series` is a series index or `S/L` for level L of series S.
        let (series, level): (usize, usize) = match r.get("ours_series").map(String::as_str) {
            Some(v) if v.contains('/') => {
                let (s, l) = v.split_once('/').expect("S/L");
                (s.parse().expect("ours_series index"), l.parse().expect("ours_series level"))
            }
            Some(v) if v != "-" => (v.parse().expect("ours_series index"), 0),
            _ => (r["series"].parse().expect("series index"), 0),
        };
        // Cropped references compare the same region of the level.
        if let Some(crop) = r.get("crop").filter(|c| c.as_str() != "-") {
            let n: Vec<u64> = crop.split(',').map(|v| v.parse().expect("crop x,y,w,h")).collect();
            let region = Region::new(n[0], n[1], n[2], n[3]);
            let diffs = match scopeio::open(&path).and_then(|reader| decode_region(reader.as_ref(), series, level, region).map(|s| (s, reader))) {
                Ok((s, reader)) => compare_level(s, r, tolerance, downsample(reader.as_ref(), series, level)),
                Err(e) => vec![format!("crop {crop}: {e}")],
            };
            let diffs = without_ignored(diffs, ignored.get(&key));
            match (diffs.is_empty(), listed) {
                (false, false) => failures.push(format!("{} vs {} crop {crop}: {}", r["file"], r["tool"], diffs.join("; "))),
                (true, true) => failures.push(format!("{} vs {}: listed as divergence but matches now", r["file"], r["tool"])),
                _ => {}
            }
            continue;
        }
        if level > 0 {
            let diffs = match scopeio::open(&path).and_then(|reader| decode_level(reader.as_ref(), series, level).map(|s| (s, reader))) {
                Ok((s, reader)) => compare_level(s, r, tolerance, downsample(reader.as_ref(), series, level)),
                Err(e) => vec![format!("level {level}: {e}")],
            };
            let diffs = without_ignored(diffs, ignored.get(&key));
            match (diffs.is_empty(), listed) {
                (false, false) => failures.push(format!("{} vs {} level {level}: {}", r["file"], r["tool"], diffs.join("; "))),
                (true, true) => failures.push(format!("{} vs {}: listed as divergence but matches now", r["file"], r["tool"])),
                _ => {}
            }
            continue;
        }
        let ours = match decoded.get_mut(&r["file"]) {
            Some(Ok(lazy)) => lazy,
            _ => continue,
        };
        let total = rows.iter().filter(|o| o["file"] == r["file"] && o["tool"] == r["tool"] && o.get("crop").is_none_or(|c| c == "-")).count();
        let flat = flattened_level(&path, total, series);
        let count = ours.len();
        let own = |ours: &mut Lazy| match ours.get(series) {
            Ok(s) => compare(&s, r, tolerance),
            Err(e) => vec![format!("series {series}: {e}")],
        };
        let diffs = match flat.map(|(s, f)| compare_level(s, r, tolerance, f)).or_else(|| (series < count).then(|| own(ours))) {
            Some(d) => d,
            // Bio-Formats returns pyramid levels as extra series by default;
            // compare them with the levels of the last series instead.
            None => match level_of_last_series(&path, count, series) {
                Some(s) => compare(&s, r, tolerance),
                None => vec![format!("series {series} missing, ours has {count}")],
            },
        };
        let diffs = without_ignored(diffs, ignored.get(&key));
        match (diffs.is_empty(), listed) {
            (false, false) => failures.push(format!("{} vs {}: {}", r["file"], r["tool"], diffs.join("; "))),
            (true, true) => failures
                .push(format!("{} vs {}: listed as divergence but matches now; remove it from {format}_divergences.tsv", r["file"], r["tool"])),
            _ => {}
        }
    }
    if skipped > 0 {
        eprintln!("{format}: skipped {skipped} reference rows of files not present locally");
    }
    failures
}

/// Opens and decodes truncated and byte-flipped copies of `path`; any
/// panic fails the calling test. Errors are expected.
#[allow(dead_code)]
pub fn corrupt_sweep(path: &Path, step: usize) {
    let data = std::fs::read(path).unwrap();
    let dir = std::env::temp_dir().join(format!("scopeio-sweep-{}-{}", std::process::id(), path.file_name().unwrap().to_string_lossy()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join(path.file_name().unwrap());
    for d in mutations(&data, step) {
        std::fs::write(&target, &d).unwrap();
        exercise_corrupt(&target);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Like [`corrupt_sweep`] for multi-file datasets: the folder `dir` is
/// copied, the copy of `file` (relative to `dir`) is truncated or has one
/// byte flipped every `step` bytes, and the copy of `open` is opened.
pub fn corrupt_tree_sweep(dir: &Path, open: &str, file: &str, step: usize) {
    let tag = format!("{}-{}", dir.file_name().unwrap().to_string_lossy(), file.replace(['/', ' '], "_"));
    let copy = std::env::temp_dir().join(format!("scopeio-tree-sweep-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&copy);
    copy_tree(dir, &copy);
    let data = std::fs::read(dir.join(file)).unwrap();
    for d in mutations(&data, step) {
        std::fs::write(copy.join(file), &d).unwrap();
        exercise_corrupt(&copy.join(open));
    }
    let _ = std::fs::remove_dir_all(&copy);
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Every `step` bytes: alternately the data truncated there (at least 8
/// bytes kept) or with that byte flipped.
fn mutations(data: &[u8], step: usize) -> impl Iterator<Item = Vec<u8>> + '_ {
    (0..data.len()).step_by(step.max(1)).map(|at| {
        let mut d = data.to_vec();
        if at % 2 == 0 {
            d.truncate(at.max(8));
        } else {
            d[at] ^= 0xA5;
        }
        d
    })
}

/// Opens a corrupt file and decodes what is small enough; errors are
/// expected, panics fail the test.
fn exercise_corrupt(target: &Path) {
    if let Ok(r) = scopeio::open(target) {
        // Corrupt sizes can claim huge planes: decode only small ones,
        // so the sweep never exhausts memory.
        // Corrupt channel counts are capped too: planes are decoded one by
        // one, each from the whole interleaved strip.
        let small = |m: &scopeio::SeriesMeta, l: usize| {
            let lv = &m.levels[l];
            let planes = m.size_c as u128 * m.size_z as u128 * m.size_t as u128;
            planes <= 4096 && (lv.size_x as u128) * (lv.size_y as u128) * planes * m.samples_per_pixel as u128 * 8 < 64 << 20
        };
        let all_small = (0..r.series_count()).all(|s| r.series_meta(s).is_ok_and(|m| small(m, 0)));
        if all_small {
            let _ = decode(r.as_ref());
        }
        for s in 0..r.series_count() {
            if let Ok(m) = r.series_meta(s) {
                for l in 1..m.levels.len() {
                    if small(m, l) {
                        let _ = decode_level(r.as_ref(), s, l);
                    }
                }
            }
        }
        for kind in r.associated_images().to_vec() {
            // Associated images are decoded whole; skip implausible sizes.
            if all_small {
                let _ = r.read_associated(&kind, &Default::default());
            }
        }
    }
}

/// Decodes all series like [`decode`] unless a plane would exceed 64 MiB
/// (corrupt sizes), so robustness tests never exhaust memory.
#[allow(dead_code)]
pub fn decode_small(reader: &dyn ImageReader) {
    let small = (0..reader.series_count()).all(|s| {
        reader.series_meta(s).is_ok_and(|m| {
            m.levels.iter().all(|lv| {
                (lv.size_x as u128) * (lv.size_y as u128) * (m.size_c * m.size_z * m.size_t) as u128 * m.samples_per_pixel as u128 * 8 < 64 << 20
            })
        })
    });
    if small {
        let _ = decode(reader);
        for s in 0..reader.series_count() {
            for l in 1..reader.series_meta(s).map(|m| m.levels.len()).unwrap_or(1) {
                let _ = decode_level(reader, s, l);
            }
        }
    }
}

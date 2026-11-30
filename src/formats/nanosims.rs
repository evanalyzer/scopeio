//! # nanosims
//!
//! CAMECA NanoSIMS / IMS image (`.im`) reader: secondary ion count images
//! of several masses, acquired as a series of frames (successive scans).
//!
//! The file is a header followed by the raw counts. The header byte order
//! is the one in which the file type (int32 at byte 4) is a small number;
//! the samples use the same order. Fixed header fields (int32 unless
//! noted): 0 file version, 4 file type (27 image acquisition), 8 header
//! size, 12 sample type, 16 data included (0 for header-only files such
//! as grain-mode or line-scan setups), 20 / 24 / 76 sample stage x / y /
//! z (µm), 28 analysis type (char\[32\]), 60 user name (char\[16\]), 92
//! date `dd.mm.yy` (char\[16\]), 108 time `hh:mm` (char\[16\]), 124
//! original file name (char\[16\]), 140 analysis duration (s), 144 frames,
//! 408 mass count. A table of pointers follows (10 entries up to file
//! version 11, 60 from version 4108), then one 192-byte record per mass:
//! +0 trolley index, +8 mass (amu, f64), +32 counting time of one frame
//! (s, f64), +64 label (NUL padded). An empty label at trolley 8 is the
//! secondary electron detector (`SE`).
//!
//! The `Anal_param_nano` block (primary and secondary beam) starts 20028
//! bytes before the end of the header in every version, with its name:
//! +16 analysis version, +288 primary ion source (char\[8\], `Cs+`),
//! +296 / +300 Faraday cup current before / after the analysis (unit not
//! known; `i32::MAX` = not measured), +472 E0P (f64), +516 caesium source
//! voltage (V; absent in analysis version 1), +840 sample potential E0W
//! (V, f64). The impact energy of a caesium beam is source voltage minus
//! sample potential (16 keV). The polarity of the secondary ions and the
//! current unit are not identified (all samples are Cs+ / negative ions).
//!
//! The last 84 bytes of the header describe the image: int32 84, then
//! int16 type, width, height, bytes per sample (2 or 4, unsigned
//! counts), masses, frames, then int32 raster (field of view, nm) and the
//! file name (char\[64\]). The samples follow the header frame by frame,
//! each frame one `width x height` plane per mass in mass-table order,
//! rows top first. Frames are the T axis (successive scans, sputtering
//! deeper into the sample; the depth is not calibrated). Each channel's
//! m/z is its trolley mass (the magnetic sector separates by m/z). Pixels are
//! square, `raster / width` wide; the exposure of a channel is its dwell
//! time per pixel, `frame counting time / (width x height)`. A file
//! shorter than its frames (an aborted acquisition) keeps its complete
//! frames.
//!
//! Provenance: own reverse engineering of sample files (the test data of
//! the `sims` Python package, downloaded only), with the layout derived
//! from hex dumps, file-size arithmetic and isotope ratios; checked
//! against the `sims` package run as a black box (no source code read).
//! No GPL code consulted.
//!
//! **Author:** Joachim Danmayr
//! **Date:** 2026-11-30
//!
//! ## License
//! Copyright 2026 Joachim Danmayr.
//! Licensed under the **PolyForm Noncommercial License 1.0.0**.
//! See LICENSE and NOTICE; commercial licenses on request.

use std::fs::File;
use std::path::Path;

use super::strided::{Data, Strided};
use crate::io::read_exact_at;
use crate::pixel::Sink;
use crate::reader::Backend;
use crate::{
    ChannelMeta, Error, ExperimenterMeta, FormatId, FormatInfo, LevelMeta, MassSpectrometryMeta, MassSpectrometryTechnique, MicroscopeMeta,
    OriginalMeta, PhysicalSize, PixelType, Plane, Position, Region, Result, SeriesMeta,
};

pub(super) static FORMAT: FormatInfo = FormatInfo::new(FormatId::Nanosims, "CAMECA NanoSIMS", "1").extensions(&["im"]);

/// Bytes of the image description at the end of the header.
const IMAGE_HEADER: usize = 84;
/// Offset of the mass count; the pointer table and mass records follow.
const MASS_COUNT: usize = 408;
/// Bytes of one mass record.
const MASS_RECORD: usize = 192;
/// First file version with 60 (instead of 10) mass pointers.
const WIDE_POINTERS: i32 = 4108;
/// Smallest header: fixed fields, the mass count and the image description.
const MIN_HEADER: usize = MASS_COUNT + 4 + IMAGE_HEADER;
/// Largest header read.
const MAX_HEADER: usize = 1 << 20;
/// Trolley index of the secondary electron detector.
const SE_TROLLEY: i32 = 8;
/// Distance of the `Anal_param_nano` block (primary and secondary beam
/// settings) from the end of the header; the same in every file version.
const BEAM_FROM_END: usize = 20028;
/// Name at the start of that block.
const BEAM_NAME: &[u8] = b"Anal_param_nano";
/// Bytes of the block read.
const BEAM_LEN: usize = 848;
/// Current value meaning "not measured".
const NO_CURRENT: i32 = i32::MAX;

/// Primary and secondary beam settings of the `Anal_param_nano` block.
#[derive(Debug, Default)]
struct Beam {
    analysis_version: i32,
    source: String,
    /// Faraday cup current before and after the analysis (unit not known).
    current: [Option<i32>; 2],
    /// Caesium source high voltage (V).
    cesium_hv: Option<i32>,
    /// Primary column energy setting E0P (V).
    e0p: f64,
    /// Sample (immersion lens) potential E0W (V).
    e0w: f64,
}

impl Beam {
    /// The block `BEAM_FROM_END` bytes before the header end, if it carries
    /// its name and ends before the image description.
    fn read(h: &[u8], image: usize, little: bool) -> Option<Self> {
        let at = h.len().checked_sub(BEAM_FROM_END)?;
        if at + BEAM_LEN > image || h.get(at..at + BEAM_NAME.len())? != BEAM_NAME {
            return None;
        }
        let int = |o: usize| i32_at(h, at + o, little);
        let analysis_version = int(16);
        let current = [296, 300].map(|o| Some(int(o)).filter(|c| *c >= 0 && *c != NO_CURRENT));
        // Analysis version 1 has no source voltage there (garbage observed).
        let cesium_hv = Some(int(516)).filter(|v| analysis_version > 1 && (1..100_000).contains(v));
        Some(Beam {
            analysis_version,
            source: text(h, at + 288, 8),
            current,
            cesium_hv,
            e0p: f64_at(h, at + 472, little),
            e0w: f64_at(h, at + 840, little),
        })
    }

    /// Impact energy of a caesium beam: source voltage minus sample
    /// potential (8 kV - (-8 kV) = 16 keV on a NanoSIMS 50).
    fn impact_energy_ev(&self) -> Option<f64> {
        let hv = self.cesium_hv? as f64;
        (self.source.starts_with("Cs") && self.e0w.is_finite() && (-1e5..0.0).contains(&self.e0w)).then_some(hv - self.e0w)
    }
}

/// Byte order of `head` (`Some(true)` little endian) if its first words
/// are a plausible header: a positive version, a small file type and a
/// header size covering the fixed fields.
fn byte_order(head: &[u8]) -> Option<bool> {
    let word = |o: usize, little: bool| {
        let b: [u8; 4] = head.get(o..o + 4)?.try_into().ok()?;
        Some(if little { i32::from_le_bytes(b) } else { i32::from_be_bytes(b) })
    };
    [true, false].into_iter().find(|&little| {
        let (Some(version), Some(kind), Some(size)) = (word(0, little), word(4, little), word(8, little)) else { return false };
        (1..0x10000).contains(&version) && (1..1000).contains(&kind) && (MIN_HEADER as i32..MAX_HEADER as i32).contains(&size)
    })
}

/// Returns `true` for a CAMECA `.im` file: plausible first words and an
/// image description of 84 bytes at the end of the header.
pub(super) fn matches(path: &Path, head: &[u8]) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let Some(little) = (ext == "im").then(|| byte_order(head)).flatten() else { return false };
    let size = i32_at(head, 8, little) as u64;
    let mut b = [0u8; 4];
    File::open(path).is_ok_and(|f| read_exact_at(&f, &mut b, size - IMAGE_HEADER as u64).is_ok()) && i32_at(&b, 0, little) == IMAGE_HEADER as i32
}

fn i32_at(b: &[u8], o: usize, little: bool) -> i32 {
    let v: [u8; 4] = b[o..o + 4].try_into().expect("4 bytes");
    if little { i32::from_le_bytes(v) } else { i32::from_be_bytes(v) }
}

fn i16_at(b: &[u8], o: usize, little: bool) -> i16 {
    let v = [b[o], b[o + 1]];
    if little { i16::from_le_bytes(v) } else { i16::from_be_bytes(v) }
}

fn f64_at(b: &[u8], o: usize, little: bool) -> f64 {
    let v: [u8; 8] = b[o..o + 8].try_into().expect("8 bytes");
    if little { f64::from_le_bytes(v) } else { f64::from_be_bytes(v) }
}

/// NUL-terminated text of `b[o..o + len]`, leading NULs skipped, spaces trimmed.
fn text(b: &[u8], o: usize, len: usize) -> String {
    let field = &b[o..o + len];
    let start = field.iter().position(|&c| c != 0).unwrap_or(field.len());
    let field = &field[start..];
    let end = field.iter().position(|&c| c == 0).unwrap_or(field.len());
    // Latin-1: every byte is one character.
    field[..end].iter().map(|&c| c as char).collect::<String>().trim().to_string()
}

/// ISO 8601 date of `dd.mm.yy` and `hh:mm`; two-digit years below 70 are 20xx.
fn iso_date(date: &str, time: &str) -> Option<String> {
    let num = |s: &str| s.parse::<u32>().ok();
    let mut d = date.split('.');
    let (day, month, year) = (num(d.next()?)?, num(d.next()?)?, num(d.next()?)?);
    let year = match year {
        0..70 => 2000 + year,
        70..100 => 1900 + year,
        y => y,
    };
    if !(1..=31).contains(&day) || !(1..=12).contains(&month) {
        return None;
    }
    let mut t = time.split(':');
    let (hour, minute) = (t.next().and_then(num).unwrap_or(0), t.next().and_then(num).unwrap_or(0));
    (hour < 24 && minute < 60).then(|| format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:00"))
}

/// One record of the mass table.
#[derive(Debug, Clone)]
struct Mass {
    trolley: i32,
    amu: f64,
    /// Counting time of one frame (s).
    frame_time: f64,
    label: String,
}

/// CAMECA NanoSIMS image file.
#[derive(Debug)]
pub(super) struct Nanosims {
    samples: Strided,
    metas: [SeriesMeta; 1],
    original: OriginalMeta,
}

impl Nanosims {
    /// Opens a CAMECA `.im` file.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Corrupt`] for invalid headers or missing frames and
    /// [`Error::UnsupportedVariant`] for files without image data.
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut head = [0u8; 12];
        if len < MIN_HEADER as u64 {
            return Err(Error::Corrupt("NanoSIMS file too short".into()));
        }
        read_exact_at(&file, &mut head, 0)?;
        let little = byte_order(&head).ok_or_else(|| Error::Corrupt("not a CAMECA image file".into()))?;
        let header_len = i32_at(&head, 8, little) as usize;
        if header_len as u64 > len {
            return Err(Error::Corrupt("NanoSIMS header longer than the file".into()));
        }
        let mut h = vec![0u8; header_len];
        read_exact_at(&file, &mut h, 0)?;
        let int = |o: usize| i32_at(&h, o, little);
        let version = int(0);
        let image = header_len - IMAGE_HEADER;
        if int(image) != IMAGE_HEADER as i32 {
            return Err(Error::Corrupt("NanoSIMS image description missing".into()));
        }
        let short = |k: usize| i16_at(&h, image + 4 + 2 * k, little);
        let (image_type, width, height, bytes, masses, frames) = (short(0), short(1), short(2), short(3), short(4), short(5));
        let raster = int(image + 16);
        let analysis = text(&h, 28, 32);
        if int(16) == 0 || masses <= 0 || frames <= 0 {
            let what = if analysis.is_empty() { "file".to_string() } else { format!("'{analysis}' file") };
            return Err(Error::UnsupportedVariant(format!("NanoSIMS {what} without image data")));
        }
        if width <= 0 || height <= 0 {
            return Err(Error::Corrupt(format!("NanoSIMS image size {width} x {height}")));
        }
        let pixel_type = match bytes {
            2 => PixelType::U16,
            4 => PixelType::U32,
            b => return Err(Error::UnsupportedVariant(format!("NanoSIMS {b}-byte samples"))),
        };
        let (w, hgt, n_masses) = (width as u64, height as u64, masses as u64);
        let plane = w * hgt;
        let frame_bytes = plane * n_masses * bytes as u64;
        // Complete frames only; an aborted acquisition keeps its first ones.
        let stored = ((len - header_len as u64) / frame_bytes).min(frames as u64);
        if stored == 0 {
            return Err(Error::Corrupt("NanoSIMS file shorter than one frame".into()));
        }

        // Mass table: count, pointers, then one record per mass.
        let table = MASS_COUNT + 4 + 4 * if version >= WIDE_POINTERS { 60 } else { 10 };
        let listed = int(MASS_COUNT).clamp(0, masses as i32) as usize;
        let records: Vec<Mass> = (0..listed)
            .map(|k| table + k * MASS_RECORD)
            .take_while(|&at| at + MASS_RECORD <= image)
            .map(|at| Mass {
                trolley: int(at),
                amu: f64_at(&h, at + 8, little),
                frame_time: f64_at(&h, at + 32, little),
                label: text(&h, at + 64, 64),
            })
            .collect();
        let channels = (0..masses as usize)
            .map(|k| {
                let m = records.get(k);
                let name = m.and_then(|m| match (m.label.is_empty(), m.trolley) {
                    (false, _) => Some(m.label.clone()),
                    (true, SE_TROLLEY) => Some("SE".to_string()),
                    _ => None,
                });
                let dwell = m.map(|m| m.frame_time / plane as f64).filter(|t| t.is_finite() && *t > 0.0 && *t < 1e3);
                // The trolley mass is the m/z position of the magnetic sector; 0 for SE.
                let mz = m.map(|m| m.amu).filter(|v| v.is_finite() && *v > 0.0 && *v < 1e4);
                ChannelMeta { name, exposure_s: dwell, mz, ..Default::default() }
            })
            .collect();

        let beam = Beam::read(&h, image, little);
        let pixel_nm = (raster > 0).then(|| raster as f64 / w as f64);
        let (sx, sy, sz) = (int(20), int(24), int(76));
        let user = text(&h, 60, 16);
        let (date, time) = (text(&h, 92, 16), text(&h, 108, 16));
        let meta = SeriesMeta {
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()),
            description: (!analysis.is_empty()).then(|| analysis.clone()),
            acquisition_date: iso_date(&date, &time),
            size_c: masses as u32,
            size_z: 1,
            size_t: stored as u32,
            pixel_type,
            samples_per_pixel: 1,
            levels: vec![LevelMeta { size_x: w, size_y: hgt, tile: None, downsample: 1.0 }],
            physical_size: PhysicalSize { x_nm: pixel_nm, y_nm: pixel_nm, z_nm: None },
            channels,
            microscope: Some(MicroscopeMeta { manufacturer: Some("CAMECA".into()), ..Default::default() }),
            // CAMECA .im files come from SIMS instruments only; beam settings are not decoded yet.
            mass_spectrometry: Some(MassSpectrometryMeta {
                technique: Some(MassSpectrometryTechnique::Sims),
                primary_ion: beam.as_ref().map(|b| b.source.clone()).filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_graphic())),
                primary_energy_ev: beam.as_ref().and_then(Beam::impact_energy_ev),
                ..Default::default()
            }),
            experimenter: (!user.is_empty()).then(|| ExperimenterMeta { user_name: Some(user.clone()), ..Default::default() }),
            stage_position: (sx != 0 || sy != 0 || sz != 0).then_some(Position {
                x_nm: Some(sx as f64 * 1e3),
                y_nm: Some(sy as f64 * 1e3),
                z_nm: Some(sz as f64 * 1e3),
            }),
            ..Default::default()
        };

        let mut original = OriginalMeta::default();
        let mut pair = |k: &str, v: String| original.pairs.push((k.to_string(), v));
        pair("File version", version.to_string());
        pair("File type", int(4).to_string());
        pair("Analysis type", analysis);
        pair("User name", user);
        pair("Date", date);
        pair("Time", time);
        pair("Original file name", text(&h, 124, 16));
        pair("Sample x (um)", sx.to_string());
        pair("Sample y (um)", sy.to_string());
        pair("Sample z (um)", sz.to_string());
        pair("Analysis duration (s)", int(140).to_string());
        // The analysis count can differ from the stored frames (1 in a re-saved file of 30).
        pair("Frames (analysis)", int(144).to_string());
        pair("Frames", frames.to_string());
        pair("Image type", image_type.to_string());
        pair("Raster (nm)", raster.to_string());
        pair("Image file name", text(&h, image + 20, 64));
        if let Some(b) = &beam {
            pair("Analysis version", b.analysis_version.to_string());
            pair("Primary source", b.source.clone());
            for (key, c) in ["Primary current start (raw)", "Primary current end (raw)"].iter().zip(b.current) {
                pair(key, c.map(|c| c.to_string()).unwrap_or_default());
            }
            pair("Cesium source HV (V)", b.cesium_hv.map(|v| v.to_string()).unwrap_or_default());
            pair("E0P (V)", format!("{}", b.e0p));
            pair("E0W (V)", format!("{}", b.e0w));
        }
        for (k, m) in records.iter().enumerate() {
            let k = k + 1;
            pair(&format!("Mass {k} label"), m.label.clone());
            pair(&format!("Mass {k} (amu)"), format!("{}", m.amu));
            pair(&format!("Mass {k} trolley index"), m.trolley.to_string());
            pair(&format!("Mass {k} frame counting time (s)"), format!("{}", m.frame_time));
        }

        let samples = Strided {
            data: Data::File { file, offset: header_len as u64 },
            sx: 1,
            sy: w,
            sz: 0,
            c_axes: vec![(plane, n_masses)],
            t_axes: vec![(plane * n_masses, stored)],
            bytes: bytes as usize,
            little,
            flip_y: false,
            height: hgt,
            total: frame_bytes * stored,
            what: "NanoSIMS",
        };
        Ok(Nanosims { samples, metas: [meta], original })
    }
}

impl Backend for Nanosims {
    fn format(&self) -> &'static FormatInfo {
        &FORMAT
    }

    fn series(&self) -> &[SeriesMeta] {
        &self.metas
    }

    fn original_metadata(&self, _series: usize) -> Result<OriginalMeta> {
        Ok(self.original.clone())
    }

    fn read_native(&self, _series: usize, _level: usize, plane: Plane, region: Region, sink: &mut Sink) -> Result<()> {
        self.samples.read_plane(plane, region, sink)
    }
}

// --- Tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_both_byte_orders() {
        let mut h = [0u8; 12];
        for (i, v) in [11i32, 27, 27008].iter().enumerate() {
            h[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
        }
        assert_eq!(byte_order(&h), Some(false));
        for (i, v) in [4108i32, 27, 27400].iter().enumerate() {
            h[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
        }
        assert_eq!(byte_order(&h), Some(true));
        h[8..12].copy_from_slice(&10i32.to_le_bytes());
        assert_eq!(byte_order(&h), None);
    }

    #[test]
    fn parses_dates_and_labels() {
        assert_eq!(iso_date("07.01.11", "20:06").as_deref(), Some("2011-01-07T20:06:00"));
        assert_eq!(iso_date("02.07.98", "").as_deref(), Some("1998-07-02T00:00:00"));
        assert_eq!(iso_date("32.01.11", "20:06"), None);
        assert_eq!(text(b"\x0012C 14N \0\0junk", 0, 15), "12C 14N");
    }
}

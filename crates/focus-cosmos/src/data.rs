//! Decoder for the embedded catalogue container (`assets/cosmos/cosmos.fcos`, built by `tools/build_cosmos_data.py`).
//!
//! The bytes are `include_bytes!`-embedded, so they are trusted *content* but are still parsed defensively: every
//! length is bounds-checked, counts are capped, each section carries a CRC-32, floats must be finite and in range,
//! and strings must be printable UTF-8. A corrupt container yields [`DataError`], never a panic or an oversized
//! allocation. The decoder is also the entry point for any future runtime-supplied data (ADR-0014).

use std::fmt;

/// The embedded catalogue.
pub const EMBEDDED: &[u8] = include_bytes!("../../../assets/cosmos/cosmos.fcos");

const MAGIC: &[u8; 4] = b"FCOS";
const VERSION: u16 = 1;
/// Hard caps (a defence against a corrupt or hostile container; the real data is far below them).
pub const MAX_STARS: usize = 400_000;
const MAX_CONSTELLATIONS: usize = 128;
const MAX_STROKES: usize = 64;
const MAX_STROKE_POINTS: usize = 256;
const MAX_DSOS: usize = 20_000;
const MAX_NAMES: usize = 20_000;
const MAX_SECTIONS: usize = 16;
const STAR_RECORD: usize = 20;

/// Why a container was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataError {
    /// Wrong magic, version or table of contents.
    Header,
    /// A required section is absent.
    MissingSection(&'static str),
    /// A section failed its CRC-32.
    Checksum(&'static str),
    /// A length, count or offset points outside the data or over a cap.
    Bounds(&'static str),
    /// A value is not finite, is out of range, or a string is not printable UTF-8.
    Value(&'static str),
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header => write!(f, "bad catalogue header"),
            Self::MissingSection(s) => write!(f, "missing catalogue section {s}"),
            Self::Checksum(s) => write!(f, "checksum mismatch in section {s}"),
            Self::Bounds(s) => write!(f, "length out of bounds in section {s}"),
            Self::Value(s) => write!(f, "invalid value in section {s}"),
        }
    }
}

impl std::error::Error for DataError {}

/// One catalogue star.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Star {
    /// Right ascension, degrees (J2000), `0..360`.
    pub ra_deg: f32,
    /// Declination, degrees, `-90..=90`.
    pub dec_deg: f32,
    /// Distance in parsecs; `0.0` when the catalogue has none.
    pub dist_pc: f32,
    /// Apparent visual magnitude.
    pub mag: f32,
    /// B−V colour index, if known.
    pub bv: Option<f32>,
    /// Spectral class index into `OBAFGKM` (`7` = other/unknown).
    pub spect: u8,
}

impl Star {
    /// Whether the catalogue gave a distance.
    #[must_use]
    pub fn has_distance(&self) -> bool {
        self.dist_pc > 0.0
    }
}

/// One constellation: its name, label position and stick-figure strokes (RA/Dec degrees).
#[derive(Debug, Clone, PartialEq)]
pub struct Constellation {
    /// IAU three-letter abbreviation.
    pub abbr: String,
    /// English name.
    pub name: String,
    /// Label anchor `(ra, dec)` in degrees.
    pub label: (f32, f32),
    /// Polylines of `(ra, dec)` degrees.
    pub strokes: Vec<Vec<(f32, f32)>>,
}

/// Deep-sky object classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsoKind {
    /// Galaxy.
    Galaxy,
    /// Open cluster.
    OpenCluster,
    /// Globular cluster.
    Globular,
    /// Planetary nebula.
    Planetary,
    /// Emission / bright nebula or star-forming region.
    Nebula,
    /// Reflection nebula.
    Reflection,
    /// Supernova remnant.
    Remnant,
    /// Anything else.
    Other,
}

impl DsoKind {
    fn from_code(c: u8) -> Self {
        match c {
            0 => Self::Galaxy,
            1 => Self::OpenCluster,
            2 => Self::Globular,
            3 => Self::Planetary,
            4 => Self::Nebula,
            5 => Self::Reflection,
            6 => Self::Remnant,
            _ => Self::Other,
        }
    }

    /// Upper-case label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Galaxy => "GALAXY",
            Self::OpenCluster => "OPEN CLUSTER",
            Self::Globular => "GLOBULAR CLUSTER",
            Self::Planetary => "PLANETARY NEBULA",
            Self::Nebula => "NEBULA",
            Self::Reflection => "REFLECTION NEBULA",
            Self::Remnant => "SUPERNOVA REMNANT",
            Self::Other => "DEEP-SKY OBJECT",
        }
    }
}

/// A deep-sky object (direction only: the catalogue has no distance for it).
#[derive(Debug, Clone, PartialEq)]
pub struct Dso {
    /// Class.
    pub kind: DsoKind,
    /// Right ascension, degrees.
    pub ra_deg: f32,
    /// Declination, degrees.
    pub dec_deg: f32,
    /// Integrated magnitude.
    pub mag: f32,
    /// Major-axis size in arcminutes.
    pub size_arcmin: f32,
    /// Designation and common name, e.g. `M 31 Andromeda Galaxy`.
    pub label: String,
}

/// Everything decoded from the container.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catalog {
    /// Stars (positions in J2000 equatorial coordinates).
    pub stars: Vec<Star>,
    /// `(star index, name)` for named stars, sorted by index.
    pub star_names: Vec<(u32, String)>,
    /// Constellations.
    pub constellations: Vec<Constellation>,
    /// Deep-sky objects, brightest first.
    pub dsos: Vec<Dso>,
}

/// CRC-32 (IEEE, as `zlib.crc32`).
#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A bounds-checked little-endian cursor.
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    section: &'static str,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], DataError> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or(DataError::Bounds(self.section))?;
        let s = self
            .data
            .get(self.pos..end)
            .ok_or(DataError::Bounds(self.section))?;
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, DataError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, DataError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn i16(&mut self) -> Result<i16, DataError> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, DataError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn f32(&mut self, lo: f32, hi: f32) -> Result<f32, DataError> {
        let b = self.take(4)?;
        let v = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if v.is_finite() && (lo..=hi).contains(&v) {
            Ok(v)
        } else {
            Err(DataError::Value(self.section))
        }
    }
    fn string(&mut self, len: usize, cap: usize) -> Result<String, DataError> {
        if len > cap {
            return Err(DataError::Bounds(self.section));
        }
        let s = std::str::from_utf8(self.take(len)?).map_err(|_| DataError::Value(self.section))?;
        if s.chars().any(char::is_control) {
            return Err(DataError::Value(self.section));
        }
        Ok(s.to_owned())
    }
    fn count(&mut self, cap: usize) -> Result<usize, DataError> {
        let n = self.u32()? as usize;
        if n > cap {
            Err(DataError::Bounds(self.section))
        } else {
            Ok(n)
        }
    }
}

fn sections(data: &[u8]) -> Result<Vec<(&'static str, &[u8])>, DataError> {
    if data.len() < 8 || &data[..4] != MAGIC {
        return Err(DataError::Header);
    }
    if u16::from_le_bytes([data[4], data[5]]) != VERSION {
        return Err(DataError::Header);
    }
    let n = usize::from(u16::from_le_bytes([data[6], data[7]]));
    if n == 0 || n > MAX_SECTIONS {
        return Err(DataError::Header);
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let e = data
            .get(8 + 16 * i..8 + 16 * (i + 1))
            .ok_or(DataError::Header)?;
        let tag: &'static str = match &e[..4] {
            b"STAR" => "STAR",
            b"NAME" => "NAME",
            b"CONS" => "CONS",
            b"DSOB" => "DSOB",
            _ => continue, // unknown sections are skipped (forward compatibility)
        };
        let off = u32::from_le_bytes([e[4], e[5], e[6], e[7]]) as usize;
        let len = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
        let crc = u32::from_le_bytes([e[12], e[13], e[14], e[15]]);
        let end = off.checked_add(len).ok_or(DataError::Header)?;
        let payload = data.get(off..end).ok_or(DataError::Header)?;
        if crc32(payload) != crc {
            return Err(DataError::Checksum(tag));
        }
        out.push((tag, payload));
    }
    Ok(out)
}

fn find<'a>(secs: &[(&'static str, &'a [u8])], tag: &'static str) -> Result<&'a [u8], DataError> {
    secs.iter()
        .find(|(t, _)| *t == tag)
        .map(|(_, p)| *p)
        .ok_or(DataError::MissingSection(tag))
}

impl Catalog {
    /// Parses the container. Pure; allocation is bounded by the caps above.
    pub fn parse(data: &[u8]) -> Result<Self, DataError> {
        let secs = sections(data)?;
        Self {
            stars: parse_stars(find(&secs, "STAR")?)?,
            star_names: Vec::new(),
            constellations: parse_constellations(find(&secs, "CONS")?)?,
            dsos: parse_dsos(find(&secs, "DSOB")?)?,
        }
        .with_names(find(&secs, "NAME")?)
    }

    /// The embedded catalogue.
    pub fn embedded() -> Result<Self, DataError> {
        Self::parse(EMBEDDED)
    }

    fn with_names(mut self, payload: &[u8]) -> Result<Self, DataError> {
        let mut r = Reader {
            data: payload,
            pos: 0,
            section: "NAME",
        };
        let n = r.count(MAX_NAMES)?;
        let mut names = Vec::with_capacity(n);
        let mut last = None;
        for _ in 0..n {
            let idx = r.u32()?;
            if idx as usize >= self.stars.len() || last.is_some_and(|l| idx < l) {
                return Err(DataError::Value("NAME"));
            }
            last = Some(idx);
            let len = usize::from(r.u8()?);
            names.push((idx, r.string(len, 48)?));
        }
        self.star_names = names;
        Ok(self)
    }
}

fn parse_stars(p: &[u8]) -> Result<Vec<Star>, DataError> {
    let mut r = Reader {
        data: p,
        pos: 0,
        section: "STAR",
    };
    let n = r.count(MAX_STARS)?;
    if n.checked_mul(STAR_RECORD).map(|b| b + 4) != Some(p.len()) {
        return Err(DataError::Bounds("STAR"));
    }
    let mut stars = Vec::with_capacity(n);
    for _ in 0..n {
        let ra = r.f32(0.0, 360.0)?;
        let dec = r.f32(-90.0, 90.0)?;
        let dist = r.f32(0.0, 1.0e6)?;
        let mag = f32::from(r.i16()?) / 100.0;
        let ci = r.i16()?;
        let spect = r.u8()?;
        let _flags = r.u8()?;
        let _pad = r.u16()?;
        stars.push(Star {
            ra_deg: ra,
            dec_deg: dec,
            dist_pc: dist,
            mag,
            bv: (ci != i16::MIN).then(|| f32::from(ci) / 1000.0),
            spect: spect.min(7),
        });
    }
    Ok(stars)
}

fn parse_constellations(p: &[u8]) -> Result<Vec<Constellation>, DataError> {
    let mut r = Reader {
        data: p,
        pos: 0,
        section: "CONS",
    };
    let n = usize::from(r.u16()?);
    if n > MAX_CONSTELLATIONS {
        return Err(DataError::Bounds("CONS"));
    }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let abbr = r.string(3, 3)?.trim().to_owned();
        let len = usize::from(r.u8()?);
        let name = r.string(len, 48)?;
        let label = (r.f32(0.0, 360.0)?, r.f32(-90.0, 90.0)?);
        let strokes_n = usize::from(r.u16()?);
        if strokes_n > MAX_STROKES {
            return Err(DataError::Bounds("CONS"));
        }
        let mut strokes = Vec::with_capacity(strokes_n);
        for _ in 0..strokes_n {
            let pts = usize::from(r.u16()?);
            if pts > MAX_STROKE_POINTS {
                return Err(DataError::Bounds("CONS"));
            }
            let mut s = Vec::with_capacity(pts);
            for _ in 0..pts {
                s.push((r.f32(0.0, 360.0)?, r.f32(-90.0, 90.0)?));
            }
            strokes.push(s);
        }
        out.push(Constellation {
            abbr,
            name,
            label,
            strokes,
        });
    }
    Ok(out)
}

fn parse_dsos(p: &[u8]) -> Result<Vec<Dso>, DataError> {
    let mut r = Reader {
        data: p,
        pos: 0,
        section: "DSOB",
    };
    let n = r.count(MAX_DSOS)?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let kind = DsoKind::from_code(r.u8()?);
        let ra = r.f32(0.0, 360.0)?;
        let dec = r.f32(-90.0, 90.0)?;
        let mag = f32::from(r.i16()?) / 100.0;
        let size = f32::from(r.u16()?) / 10.0;
        let len = usize::from(r.u8()?);
        out.push(Dso {
            kind,
            ra_deg: ra,
            dec_deg: dec,
            mag,
            size_arcmin: size,
            label: r.string(len, 48)?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn embedded_catalogue_decodes_and_has_the_expected_shape() {
        let c = Catalog::embedded().expect("embedded data must parse");
        assert!(c.stars.len() > 40_000 && c.stars.len() < MAX_STARS);
        assert!(c.constellations.len() >= 87);
        assert!(c.dsos.len() > 500);
        // Sirius is the brightest night-sky star: magnitude about -1.46 at about 2.64 pc.
        let (idx, _) = c
            .star_names
            .iter()
            .find(|(_, n)| n == "Sirius")
            .expect("Sirius is named");
        let s = c.stars[*idx as usize];
        assert!((s.mag + 1.44).abs() < 0.1, "{}", s.mag);
        assert!((s.dist_pc - 2.64).abs() < 0.1, "{}", s.dist_pc);
        assert!((s.ra_deg - 101.29).abs() < 0.1 && (s.dec_deg + 16.72).abs() < 0.1);
        // Andromeda galaxy is in the DSO list by designation.
        assert!(c.dsos.iter().any(|d| d.label.starts_with("M 31")));
    }

    #[test]
    fn truncation_and_corruption_are_errors_not_panics() {
        for cut in [0, 3, 8, 20, EMBEDDED.len() / 2, EMBEDDED.len() - 1] {
            assert!(Catalog::parse(&EMBEDDED[..cut]).is_err(), "cut at {cut}");
        }
        // Flip one payload byte in each section: the CRC must catch it.
        for at in [200, EMBEDDED.len() / 3, EMBEDDED.len() - 10] {
            let mut bad = EMBEDDED.to_vec();
            bad[at] ^= 0xFF;
            assert!(Catalog::parse(&bad).is_err(), "flip at {at}");
        }
        assert_eq!(Catalog::parse(b"NOPE0000"), Err(DataError::Header));
    }

    #[test]
    fn hostile_counts_are_rejected_without_allocating() {
        // A STAR section claiming u32::MAX stars.
        let mut payload = u32::MAX.to_le_bytes().to_vec();
        payload.extend_from_slice(&[0; 20]);
        assert_eq!(parse_stars(&payload), Err(DataError::Bounds("STAR")));
        // Count within the cap but not matching the byte length.
        let mut payload = 5u32.to_le_bytes().to_vec();
        payload.extend_from_slice(&[0; 20]);
        assert_eq!(parse_stars(&payload), Err(DataError::Bounds("STAR")));
    }

    #[test]
    fn non_finite_and_out_of_range_floats_are_rejected() {
        let mut rec = 1u32.to_le_bytes().to_vec();
        rec.extend_from_slice(&f32::NAN.to_le_bytes());
        rec.extend_from_slice(&[0; 16]);
        assert_eq!(parse_stars(&rec), Err(DataError::Value("STAR")));
        let mut rec = 1u32.to_le_bytes().to_vec();
        rec.extend_from_slice(&0.0f32.to_le_bytes());
        rec.extend_from_slice(&120.0f32.to_le_bytes()); // dec out of range
        rec.extend_from_slice(&[0; 12]);
        assert_eq!(parse_stars(&rec), Err(DataError::Value("STAR")));
    }

    #[test]
    fn names_with_control_characters_are_rejected() {
        let mut r = Reader {
            data: b"ab\x1b[",
            pos: 0,
            section: "T",
        };
        assert_eq!(r.string(4, 8), Err(DataError::Value("T")));
    }
}

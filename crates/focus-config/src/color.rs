//! Colour value type with strict `#RRGGBB` parsing.

use std::fmt;

use serde::{Deserialize, Serialize};

/// An sRGB colour, serialised as `"#RRGGBB"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rgb {
    /// Red 0–255.
    pub r: u8,
    /// Green 0–255.
    pub g: u8,
    /// Blue 0–255.
    pub b: u8,
}

/// A malformed colour string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorError(String);

impl fmt::Display for ColorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid colour {:?}: expected \"#RRGGBB\"", self.0)
    }
}

impl std::error::Error for ColorError {}

impl Rgb {
    /// Creates a colour from components.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses `"#RRGGBB"` (case-insensitive). Anything else is rejected — no short forms, no names.
    ///
    /// # Errors
    /// Returns [`ColorError`] if the string is not exactly `#` followed by six hex digits.
    pub fn parse_hex(s: &str) -> Result<Self, ColorError> {
        let err = || ColorError(s.chars().take(16).collect());
        let digits = s.strip_prefix('#').ok_or_else(err)?;
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(err());
        }
        let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).map_err(|_| err());
        Ok(Self::new(byte(0)?, byte(2)?, byte(4)?))
    }

    /// Formats as upper-case `#RRGGBB`.
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Components as `0.0..=1.0` floats in the colour's own (gamma/sRGB-encoded) space.
    #[must_use]
    pub fn to_unit_rgb(self) -> [f32; 3] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
        ]
    }
}

impl TryFrom<String> for Rgb {
    type Error = ColorError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse_hex(&value)
    }
}

impl From<Rgb> for String {
    fn from(value: Rgb) -> Self {
        value.to_hex()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_colours_case_insensitively() {
        assert_eq!(Rgb::parse_hex("#080D10"), Ok(Rgb::new(8, 13, 16)));
        assert_eq!(Rgb::parse_hex("#d5f2d6"), Ok(Rgb::new(0xD5, 0xF2, 0xD6)));
    }

    #[test]
    fn rejects_malformed_colours() {
        for bad in [
            "",
            "#",
            "080D10",
            "#FFF",
            "#GGGGGG",
            "#1234567",
            "#12345",
            " #123456",
            "#12 456",
            "#ＡＢＣＤＥＦ",
            "red",
        ] {
            assert!(Rgb::parse_hex(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn hex_round_trips() {
        let c = Rgb::new(1, 2, 255);
        assert_eq!(Rgb::parse_hex(&c.to_hex()), Ok(c));
        assert_eq!(c.to_hex(), "#0102FF");
    }

    #[test]
    fn unit_conversion() {
        assert_eq!(Rgb::new(0, 255, 0).to_unit_rgb(), [0.0, 1.0, 0.0]);
    }
}

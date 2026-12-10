//! Static ASCII compositions embedded from `assets/ascii/`.

/// The "CHRONOS" wordmark in box-drawing letters (3 rows).
pub const CHRONOS: &str = include_str!("../../../assets/ascii/chronos_banner.txt");

/// Lines of [`CHRONOS`] without trailing newlines.
#[must_use]
pub fn chronos_lines() -> Vec<&'static str> {
    CHRONOS.lines().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_is_a_rectangle() {
        let lines = chronos_lines();
        assert_eq!(lines.len(), 3);
        let w = lines[0].chars().count();
        assert!(w > 10);
        assert!(
            lines.iter().all(|l| l.chars().count() == w),
            "ragged banner"
        );
    }
}

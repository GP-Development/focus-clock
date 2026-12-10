//! # focus-platform
//!
//! The only crate allowed to talk to the operating system directly (ARCHITECTURE.md §3).
//! Milestone 1 needs just two things, both implemented with safe `std` plus one tiny, widely used crate:
//!
//! * [`config_dir`]: where per-user data lives (validated, absolute).
//! * [`system_timezone_name`]: the OS's IANA zone name, for display only.
//!
//! Windows-specific APIs (power events, execution state, toasts…) are planned and will be added here
//! behind safe wrappers — see `docs/WINDOWS_INTEGRATION.md`.

use std::ffi::OsString;
use std::path::PathBuf;

/// Environment variable that overrides the config directory (must be an absolute path).
pub const CONFIG_DIR_ENV: &str = "FOCUS_CLOCK_CONFIG_DIR";

/// Operating systems with distinct directory conventions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// Windows (primary target): `%APPDATA%\FocusClock`.
    Windows,
    /// macOS (development convenience only).
    MacOs,
    /// Linux and other Unix (development convenience only): XDG.
    Unix,
}

impl Os {
    /// The OS this binary was compiled for.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Unix
        }
    }
}

/// The per-user configuration directory for the running OS, or `None` if it cannot be determined safely.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    resolve_config_dir(Os::current(), &|k| std::env::var_os(k))
}

/// Pure, testable resolution of the config directory.
///
/// Every candidate must be an **absolute** path; relative or empty values are ignored (they would make the
/// write location depend on the working directory, and could be planted by an attacker-controlled environment).
#[must_use]
pub fn resolve_config_dir(os: Os, env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |key: &str| -> Option<PathBuf> {
        let p = PathBuf::from(env(key)?);
        (!p.as_os_str().is_empty() && p.is_absolute()).then_some(p)
    };

    if let Some(over) = env(CONFIG_DIR_ENV) {
        let p = PathBuf::from(over);
        if !p.as_os_str().is_empty() && p.is_absolute() {
            return Some(p);
        }
        tracing::warn!("{CONFIG_DIR_ENV} ignored: it must be an absolute path");
    }

    match os {
        Os::Windows => absolute("APPDATA").map(|p| p.join("FocusClock")),
        Os::MacOs => absolute("HOME").map(|p| {
            p.join("Library")
                .join("Application Support")
                .join("FocusClock")
        }),
        Os::Unix => absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|p| p.join(".config")))
            .map(|p| p.join("focus-clock")),
    }
}

/// The OS's IANA time-zone name (e.g. `Europe/London`) if it can be determined and looks sane.
///
/// Used for display only; the clock itself follows the OS zone via jiff's `TimeZone::system()`.
#[must_use]
pub fn system_timezone_name() -> Option<String> {
    iana_time_zone::get_timezone()
        .ok()
        .filter(|n| is_plausible_zone_name(n))
}

/// Defence in depth: the name is shown in the UI, so accept only short IANA-looking identifiers.
fn is_plausible_zone_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn windows_uses_appdata() {
        let e = env(&[("APPDATA", "/Users/x/AppData/Roaming")]);
        assert_eq!(
            resolve_config_dir(Os::Windows, &e),
            Some(PathBuf::from("/Users/x/AppData/Roaming/FocusClock"))
        );
    }

    #[test]
    fn unix_prefers_xdg_then_home() {
        let both = env(&[("XDG_CONFIG_HOME", "/xdg"), ("HOME", "/home/u")]);
        assert_eq!(
            resolve_config_dir(Os::Unix, &both),
            Some(PathBuf::from("/xdg/focus-clock"))
        );
        let home = env(&[("HOME", "/home/u")]);
        assert_eq!(
            resolve_config_dir(Os::Unix, &home),
            Some(PathBuf::from("/home/u/.config/focus-clock"))
        );
    }

    #[test]
    fn macos_uses_application_support() {
        let e = env(&[("HOME", "/Users/u")]);
        assert_eq!(
            resolve_config_dir(Os::MacOs, &e),
            Some(PathBuf::from(
                "/Users/u/Library/Application Support/FocusClock"
            ))
        );
    }

    #[test]
    fn override_wins_when_absolute() {
        let e = env(&[(CONFIG_DIR_ENV, "/custom"), ("HOME", "/home/u")]);
        assert_eq!(
            resolve_config_dir(Os::Unix, &e),
            Some(PathBuf::from("/custom"))
        );
    }

    #[test]
    fn relative_and_empty_values_are_ignored() {
        let e = env(&[
            (CONFIG_DIR_ENV, "relative/dir"),
            ("XDG_CONFIG_HOME", "also/relative"),
            ("HOME", "/home/u"),
        ]);
        assert_eq!(
            resolve_config_dir(Os::Unix, &e),
            Some(PathBuf::from("/home/u/.config/focus-clock"))
        );
        let empty = env(&[(CONFIG_DIR_ENV, ""), ("APPDATA", "")]);
        assert_eq!(resolve_config_dir(Os::Windows, &empty), None);
    }

    #[test]
    fn nothing_set_means_none() {
        assert_eq!(resolve_config_dir(Os::Unix, &env(&[])), None);
        assert_eq!(resolve_config_dir(Os::Windows, &env(&[])), None);
    }

    #[test]
    fn zone_name_validation() {
        for ok in [
            "Europe/London",
            "America/Argentina/Buenos_Aires",
            "Etc/GMT+5",
            "UTC",
        ] {
            assert!(is_plausible_zone_name(ok), "{ok}");
        }
        for bad in [
            "",
            "a b",
            "x\ny",
            "../../etc",
            &"z".repeat(65),
            "Zone;rm",
            "Ünï",
        ] {
            // "../../etc" has dots, which IANA names never contain.
            assert!(!is_plausible_zone_name(bad), "{bad:?}");
        }
    }
}

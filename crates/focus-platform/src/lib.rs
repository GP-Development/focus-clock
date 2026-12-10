//! # focus-platform
//!
//! The only crate allowed to talk to the operating system directly (ARCHITECTURE.md §3).
//! Milestone 1 needs just one thing, implemented with safe `std` only:
//!
//! * [`config_dir`]: where per-user data lives (validated, absolute).
//!
//! The system time zone is read by `focus-core` through jiff (ADR-0005), not here.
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, String)]) -> impl Fn(&str) -> Option<OsString> + use<> {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
            .collect();
        move |k| map.get(k).cloned()
    }

    /// A path that is absolute on the OS running the tests. A Unix-style `/x`
    /// is not absolute on Windows (no drive), so prefix a drive there; the
    /// resolver under test is OS-parameterised, but `Path::is_absolute` is not.
    fn abs(path: &str) -> String {
        if cfg!(windows) {
            format!("C:{path}")
        } else {
            path.to_owned()
        }
    }

    #[test]
    fn windows_uses_appdata() {
        let e = env(&[("APPDATA", abs("/Users/x/AppData/Roaming"))]);
        assert_eq!(
            resolve_config_dir(Os::Windows, &e),
            Some(PathBuf::from(abs("/Users/x/AppData/Roaming/FocusClock")))
        );
    }

    #[test]
    fn unix_prefers_xdg_then_home() {
        let both = env(&[("XDG_CONFIG_HOME", abs("/xdg")), ("HOME", abs("/home/u"))]);
        assert_eq!(
            resolve_config_dir(Os::Unix, &both),
            Some(PathBuf::from(abs("/xdg/focus-clock")))
        );
        let home = env(&[("HOME", abs("/home/u"))]);
        assert_eq!(
            resolve_config_dir(Os::Unix, &home),
            Some(PathBuf::from(abs("/home/u/.config/focus-clock")))
        );
    }

    #[test]
    fn macos_uses_application_support() {
        let e = env(&[("HOME", abs("/Users/u"))]);
        assert_eq!(
            resolve_config_dir(Os::MacOs, &e),
            Some(PathBuf::from(abs(
                "/Users/u/Library/Application Support/FocusClock"
            )))
        );
    }

    #[test]
    fn override_wins_when_absolute() {
        let e = env(&[(CONFIG_DIR_ENV, abs("/custom")), ("HOME", abs("/home/u"))]);
        assert_eq!(
            resolve_config_dir(Os::Unix, &e),
            Some(PathBuf::from(abs("/custom")))
        );
    }

    #[test]
    fn relative_and_empty_values_are_ignored() {
        let e = env(&[
            (CONFIG_DIR_ENV, "relative/dir".to_owned()),
            ("XDG_CONFIG_HOME", "also/relative".to_owned()),
            ("HOME", abs("/home/u")),
        ]);
        assert_eq!(
            resolve_config_dir(Os::Unix, &e),
            Some(PathBuf::from(abs("/home/u/.config/focus-clock")))
        );
        let empty = env(&[(CONFIG_DIR_ENV, String::new()), ("APPDATA", String::new())]);
        assert_eq!(resolve_config_dir(Os::Windows, &empty), None);
    }

    #[test]
    fn nothing_set_means_none() {
        assert_eq!(resolve_config_dir(Os::Unix, &env(&[])), None);
        assert_eq!(resolve_config_dir(Os::Windows, &env(&[])), None);
    }
}

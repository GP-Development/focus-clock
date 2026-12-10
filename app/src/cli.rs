//! Minimal command-line parsing (no dependency needed for four flags).

/// What the user asked the executable to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Run the application; `fullscreen` overrides the saved preference for this run only.
    Run {
        /// `Some(true)` = `--fullscreen`, `Some(false)` = `--windowed`.
        fullscreen: Option<bool>,
    },
    /// Print usage and exit.
    Help,
    /// Print the version and exit.
    Version,
}

/// Usage text.
pub const USAGE: &str = "Focus Clock — GPU-accelerated instrument-style clock

USAGE:
    focus-clock [OPTIONS]

OPTIONS:
    --fullscreen    Start in borderless fullscreen (this run only)
    --windowed      Start in a normal window (this run only)
    -h, --help      Print this help
    -V, --version   Print the version

ENVIRONMENT:
    FOCUS_CLOCK_CONFIG_DIR   Absolute path of the configuration directory
    RUST_LOG                 Log filter, e.g. focus_clock=debug
    WGPU_BACKEND             dx12 | vulkan | gl
";

/// Parses arguments (excluding the program name).
///
/// # Errors
/// Returns a message for unknown or conflicting options.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Command, String> {
    let mut fullscreen = None;
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "--fullscreen" if fullscreen == Some(false) => {
                return Err("--fullscreen conflicts with --windowed".to_owned());
            }
            "--windowed" if fullscreen == Some(true) => {
                return Err("--windowed conflicts with --fullscreen".to_owned());
            }
            "--fullscreen" => fullscreen = Some(true),
            "--windowed" => fullscreen = Some(false),
            other => {
                return Err(format!(
                    "unknown option {:?}",
                    other.chars().take(40).collect::<String>()
                ));
            }
        }
    }
    Ok(Command::Run { fullscreen })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn defaults_and_flags() {
        assert_eq!(p(&[]), Ok(Command::Run { fullscreen: None }));
        assert_eq!(
            p(&["--windowed"]),
            Ok(Command::Run {
                fullscreen: Some(false)
            })
        );
        assert_eq!(
            p(&["--fullscreen"]),
            Ok(Command::Run {
                fullscreen: Some(true)
            })
        );
        assert_eq!(p(&["--help"]), Ok(Command::Help));
        assert_eq!(p(&["-V"]), Ok(Command::Version));
    }

    #[test]
    fn rejects_unknown_and_conflicting() {
        assert!(p(&["--nope"]).is_err());
        assert!(p(&["--windowed", "--fullscreen"]).is_err());
        assert!(p(&["--fullscreen", "--windowed"]).is_err());
    }

    #[test]
    fn long_garbage_is_truncated_in_errors() {
        let long = "x".repeat(10_000);
        assert!(p(&[long.as_str()]).unwrap_err().len() < 100);
    }
}

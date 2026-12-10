//! Loading and atomically saving `config.toml` in a per-user directory (ADR-0003).

use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::schema::{AppConfig, Correction};

/// File name of the configuration document.
pub const CONFIG_FILE: &str = "config.toml";
const TEMP_FILE: &str = "config.toml.tmp";
const CORRUPT_FILE: &str = "config.toml.corrupt";

/// Largest config file we will read (256 KiB). Real files are < 1 KiB.
pub const MAX_CONFIG_BYTES: u64 = 256 * 1024;

/// Errors from [`ConfigStore`].
#[derive(Debug)]
pub enum StoreError {
    /// The configured directory is not an absolute path.
    NotAbsolute(PathBuf),
    /// Filesystem failure.
    Io(io::Error),
    /// The config could not be serialised.
    Serialize(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAbsolute(p) => write!(f, "config directory must be absolute: {}", p.display()),
            Self::Io(e) => write!(f, "config I/O error: {e}"),
            Self::Serialize(e) => write!(f, "config serialisation error: {e}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// How a load went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadOutcome {
    /// File read and parsed (possibly with [`LoadReport::corrections`]).
    Loaded,
    /// No file yet: defaults in use.
    Missing,
    /// The file was unusable; defaults are in use and the file was set aside.
    Recovered {
        /// Why the file was rejected.
        reason: String,
        /// Where the bad file now lives, if it could be moved.
        quarantined_to: Option<PathBuf>,
    },
    /// The file exists but could not be read (permissions, I/O); defaults in use, file left untouched.
    Unreadable {
        /// The I/O error text.
        reason: String,
    },
}

/// Result of [`ConfigStore::load`]: always carries a usable, validated config.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadReport {
    /// The configuration to use.
    pub config: AppConfig,
    /// What happened.
    pub outcome: LoadOutcome,
    /// Values that were repaired.
    pub corrections: Vec<Correction>,
}

impl LoadReport {
    /// A short user-facing notice if something went wrong, else `None`.
    #[must_use]
    pub fn notice(&self) -> Option<String> {
        match &self.outcome {
            LoadOutcome::Recovered { reason, .. } => Some(format!(
                "Config was unreadable and has been reset ({reason}). The old file was kept as {CORRUPT_FILE}."
            )),
            LoadOutcome::Unreadable { reason } => Some(format!(
                "Config could not be read ({reason}); using defaults."
            )),
            _ if !self.corrections.is_empty() => Some(format!(
                "{} config value(s) were repaired.",
                self.corrections.len()
            )),
            _ => None,
        }
    }
}

/// Reads and writes the configuration in one directory.
#[derive(Debug, Clone)]
pub struct ConfigStore {
    dir: PathBuf,
}

impl ConfigStore {
    /// Creates a store rooted at `dir` (not created until the first save).
    ///
    /// # Errors
    /// [`StoreError::NotAbsolute`] if `dir` is relative — relative paths would make the write location depend
    /// on the process's working directory.
    pub fn new(dir: PathBuf) -> Result<Self, StoreError> {
        if !dir.is_absolute() {
            return Err(StoreError::NotAbsolute(dir));
        }
        Ok(Self { dir })
    }

    /// Full path of `config.toml`.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.dir.join(CONFIG_FILE)
    }

    /// Loads the configuration. Never fails: problems yield defaults plus an explanatory [`LoadOutcome`].
    #[must_use]
    pub fn load(&self) -> LoadReport {
        let path = self.path();
        let fallback = |outcome| LoadReport {
            config: AppConfig::default(),
            outcome,
            corrections: Vec::new(),
        };

        match fs::metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return fallback(LoadOutcome::Missing),
            Err(e) => {
                return fallback(LoadOutcome::Unreadable {
                    reason: e.to_string(),
                });
            }
            Ok(meta) if !meta.is_file() => {
                return fallback(LoadOutcome::Unreadable {
                    reason: "not a regular file".to_owned(),
                });
            }
            Ok(meta) if meta.len() > MAX_CONFIG_BYTES => {
                return self.recover(format!("file larger than {MAX_CONFIG_BYTES} bytes"));
            }
            Ok(_) => {}
        }

        // Read at most MAX+1 bytes so a file that grows between the check and the read cannot exhaust memory.
        let mut bytes = Vec::new();
        let read = fs::File::open(&path)
            .and_then(|f| f.take(MAX_CONFIG_BYTES + 1).read_to_end(&mut bytes));
        if let Err(e) = read {
            return fallback(LoadOutcome::Unreadable {
                reason: e.to_string(),
            });
        }
        if bytes.len() as u64 > MAX_CONFIG_BYTES {
            return self.recover(format!("file larger than {MAX_CONFIG_BYTES} bytes"));
        }
        let Ok(text) = String::from_utf8(bytes) else {
            return self.recover("not valid UTF-8".to_owned());
        };
        match AppConfig::from_toml_str(&text) {
            Ok((config, corrections)) => {
                for c in &corrections {
                    tracing::warn!("config: {}: {}", c.field, c.note);
                }
                LoadReport {
                    config,
                    outcome: LoadOutcome::Loaded,
                    corrections,
                }
            }
            Err(msg) => self.recover(format!(
                "invalid TOML: {}",
                msg.lines().next().unwrap_or("")
            )),
        }
    }

    /// Moves the bad file aside (replacing any previous quarantine) and reports defaults.
    fn recover(&self, reason: String) -> LoadReport {
        let corrupt = self.dir.join(CORRUPT_FILE);
        let quarantined_to = match fs::rename(self.path(), &corrupt) {
            Ok(()) => Some(corrupt),
            Err(e) => {
                tracing::warn!("could not quarantine bad config: {e}");
                None
            }
        };
        tracing::warn!("config unreadable ({reason}); using defaults");
        LoadReport {
            config: AppConfig::default(),
            outcome: LoadOutcome::Recovered {
                reason,
                quarantined_to,
            },
            corrections: Vec::new(),
        }
    }

    /// Atomically writes `config`: temp file in the same directory, fsync, rename over the target.
    ///
    /// # Errors
    /// [`StoreError::Io`] on filesystem failure, [`StoreError::Serialize`] if serialisation fails.
    pub fn save(&self, config: &AppConfig) -> Result<(), StoreError> {
        let text = config.to_toml_string().map_err(StoreError::Serialize)?;
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(TEMP_FILE);
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
        }
        fs::rename(&tmp, self.path()).inspect_err(|_| {
            // Best effort: do not leave a stale temp file behind on failure.
            let _ = fs::remove_file(&tmp);
        })?;
        Ok(())
    }

    /// The directory this store uses.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

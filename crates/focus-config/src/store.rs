//! Loading and atomically saving TOML documents (`config.toml`, `state.toml`) in a per-user directory
//! (ADR-0003; generalised to [`TomlStore`] in ADR-0006).

use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use crate::schema::{AppConfig, Correction};

/// File name of the configuration document.
pub const CONFIG_FILE: &str = "config.toml";

/// Largest config file we will read (256 KiB). Real files are < 1 KiB.
pub const MAX_CONFIG_BYTES: u64 = 256 * 1024;

/// A TOML document type that [`TomlStore`] can load and save.
///
/// Implementations must be **total and defensive**: `parse` receives untrusted text (already size-capped and valid
/// UTF-8) and must return only validated values.
pub trait Document: Sized + Default {
    /// File name inside the store directory (a fixed constant: file names are never user-controlled).
    const FILE: &'static str;
    /// Noun used in user-facing notices, e.g. `"Config"`.
    const LABEL: &'static str;
    /// Largest file that will be read, in bytes.
    const MAX_BYTES: u64;

    /// Leniently parses and validates `text`.
    ///
    /// # Errors
    /// The parser's message if the text is not syntactically valid.
    fn parse(text: &str) -> Result<(Self, Vec<Correction>), String>;

    /// Serialises to TOML text.
    ///
    /// # Errors
    /// The serialiser's message on failure.
    fn render(&self) -> Result<String, String>;
}

impl Document for AppConfig {
    const FILE: &'static str = CONFIG_FILE;
    const LABEL: &'static str = "Config";
    const MAX_BYTES: u64 = MAX_CONFIG_BYTES;

    fn parse(text: &str) -> Result<(Self, Vec<Correction>), String> {
        Self::from_toml_str(text)
    }

    fn render(&self) -> Result<String, String> {
        self.to_toml_string()
    }
}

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

/// Result of [`TomlStore::load`]: always carries a usable, validated document.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadReport<D = AppConfig> {
    /// The document to use.
    pub value: D,
    /// What happened.
    pub outcome: LoadOutcome,
    /// Values that were repaired.
    pub corrections: Vec<Correction>,
}

impl<D: Document> LoadReport<D> {
    /// A short user-facing notice if something went wrong, else `None`.
    #[must_use]
    pub fn notice(&self) -> Option<String> {
        let label = D::LABEL;
        match &self.outcome {
            LoadOutcome::Recovered { reason, .. } => Some(format!(
                "{label} was unreadable and has been reset ({reason}). The old file was kept as {}.corrupt.",
                D::FILE
            )),
            LoadOutcome::Unreadable { reason } => Some(format!(
                "{label} could not be read ({reason}); using defaults."
            )),
            _ if !self.corrections.is_empty() => Some(format!(
                "{} {} value(s) were repaired.",
                self.corrections.len(),
                label.to_lowercase()
            )),
            _ => None,
        }
    }
}

/// The store for `config.toml`.
pub type ConfigStore = TomlStore<AppConfig>;

/// Reads and writes one kind of [`Document`] in one directory.
#[derive(Debug, Clone)]
pub struct TomlStore<D> {
    dir: PathBuf,
    _doc: PhantomData<fn() -> D>,
}

impl<D: Document> TomlStore<D> {
    /// Creates a store rooted at `dir` (not created until the first save).
    ///
    /// # Errors
    /// [`StoreError::NotAbsolute`] if `dir` is relative — relative paths would make the write location depend
    /// on the process's working directory.
    pub fn new(dir: PathBuf) -> Result<Self, StoreError> {
        if !dir.is_absolute() {
            return Err(StoreError::NotAbsolute(dir));
        }
        Ok(Self {
            dir,
            _doc: PhantomData,
        })
    }

    /// Full path of the document file.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.dir.join(D::FILE)
    }

    fn temp_name() -> String {
        format!("{}.tmp", D::FILE)
    }

    fn corrupt_name() -> String {
        format!("{}.corrupt", D::FILE)
    }

    /// Loads the document. Never fails: problems yield defaults plus an explanatory [`LoadOutcome`].
    #[must_use]
    pub fn load(&self) -> LoadReport<D> {
        let path = self.path();
        let max = D::MAX_BYTES;
        let fallback = |outcome| LoadReport {
            value: D::default(),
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
            Ok(meta) if meta.len() > max => {
                return self.recover(format!("file larger than {max} bytes"));
            }
            Ok(_) => {}
        }

        // Read at most MAX+1 bytes so a file that grows between the check and the read cannot exhaust memory.
        let mut bytes = Vec::new();
        let read = fs::File::open(&path).and_then(|f| f.take(max + 1).read_to_end(&mut bytes));
        if let Err(e) = read {
            return fallback(LoadOutcome::Unreadable {
                reason: e.to_string(),
            });
        }
        if bytes.len() as u64 > max {
            return self.recover(format!("file larger than {max} bytes"));
        }
        let Ok(text) = String::from_utf8(bytes) else {
            return self.recover("not valid UTF-8".to_owned());
        };
        match D::parse(&text) {
            Ok((value, corrections)) => {
                for c in &corrections {
                    tracing::warn!("{}: {}: {}", D::FILE, c.field, c.note);
                }
                LoadReport {
                    value,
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
    fn recover(&self, reason: String) -> LoadReport<D> {
        let corrupt = self.dir.join(Self::corrupt_name());
        let quarantined_to = match fs::rename(self.path(), &corrupt) {
            Ok(()) => Some(corrupt),
            Err(e) => {
                tracing::warn!("could not quarantine bad {}: {e}", D::FILE);
                None
            }
        };
        tracing::warn!("{} unreadable ({reason}); using defaults", D::FILE);
        LoadReport {
            value: D::default(),
            outcome: LoadOutcome::Recovered {
                reason,
                quarantined_to,
            },
            corrections: Vec::new(),
        }
    }

    /// Atomically writes `doc`: temp file in the same directory, fsync, rename over the target.
    ///
    /// # Errors
    /// [`StoreError::Io`] on filesystem failure, [`StoreError::Serialize`] if serialisation fails.
    pub fn save(&self, doc: &D) -> Result<(), StoreError> {
        let text = doc.render().map_err(StoreError::Serialize)?;
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(Self::temp_name());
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

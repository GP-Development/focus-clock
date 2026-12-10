//! The theme catalogue: built-in themes plus user themes from `<config dir>/themes/*.toml` (M5, ADR-0010).
//!
//! User theme files are **untrusted input**. Controls, all tested:
//!
//! * only the fixed sub-directory `themes/` of the (absolute) config directory is read, never a user-supplied path;
//! * only file names of the shape `[A-Za-z0-9_-]{1,64}.toml` are considered; symlinks and anything that is not a
//!   regular file are skipped (`symlink_metadata`, so a link to `/dev/zero` or to another user's file is never opened);
//! * at most [`MAX_DIR_ENTRIES`] directory entries are examined and [`MAX_USER_THEMES`] files loaded (sorted by name,
//!   so the result is deterministic);
//! * each file is read through a hard cap of [`MAX_THEME_BYTES`] and must be valid UTF-8;
//! * parsing/validation is [`Theme::parse`]: strict identity + palette, contrast floor, clamped look values;
//! * a user theme can never replace a built-in or an earlier theme (ids are unique);
//! * the directory is never written to and never created.
//!
//! Hot reload is a cheap *poll*: [`ThemeCatalog::refresh`] stats the (≤ 32) files and rebuilds only when a name,
//! size or modification time changed. A file that used to load but now fails keeps its **last valid** theme.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::theme::Theme;

/// Sub-directory of the config directory that holds user themes.
pub const THEMES_DIR: &str = "themes";
/// Largest theme file read, in bytes. Real themes are < 1 KiB.
pub const MAX_THEME_BYTES: u64 = 16 * 1024;
/// Most user theme files loaded.
pub const MAX_USER_THEMES: usize = 32;
/// Most directory entries examined per scan (bounds the work if the folder is stuffed with files).
pub const MAX_DIR_ENTRIES: usize = 128;
/// Longest accepted file stem.
const MAX_STEM_BYTES: usize = 64;
/// Longest reason text kept in a notice.
const MAX_REASON_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp {
    name: String,
    len: u64,
    modified: Option<SystemTime>,
}

#[derive(Debug, Clone)]
struct Entry {
    theme: Theme,
    /// File name for user themes, `None` for built-ins.
    file: Option<String>,
}

/// Built-in and user themes, with change detection for hot reload.
#[derive(Debug, Clone)]
pub struct ThemeCatalog {
    dir: Option<PathBuf>,
    entries: Vec<Entry>,
    stamps: Vec<FileStamp>,
    notices: Vec<String>,
}

fn valid_file_name(name: &str) -> bool {
    name.strip_suffix(".toml").is_some_and(|stem| {
        !stem.is_empty()
            && stem.len() <= MAX_STEM_BYTES
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

/// Lists candidate theme files (cheap: metadata only). Never follows symlinks.
fn list_stamps(dir: &Path, notices: &mut Vec<String>) -> Vec<FileStamp> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut stamps = Vec::new();
    let mut examined = 0usize;
    let mut truncated = false;
    for entry in read.flatten() {
        examined += 1;
        if examined > MAX_DIR_ENTRIES {
            truncated = true;
            break;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !valid_file_name(&name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue; // symlinks, directories, devices, … are never opened
        }
        stamps.push(FileStamp {
            name,
            len: meta.len(),
            modified: meta.modified().ok(),
        });
    }
    stamps.sort_by(|a, b| a.name.cmp(&b.name));
    if truncated {
        notices.push(format!(
            "themes folder has more than {MAX_DIR_ENTRIES} entries; the rest were ignored."
        ));
    }
    if stamps.len() > MAX_USER_THEMES {
        notices.push(format!(
            "only the first {MAX_USER_THEMES} theme files are used."
        ));
        stamps.truncate(MAX_USER_THEMES);
    }
    stamps
}

/// Reads one theme file through the size cap.
fn read_theme_file(path: &Path) -> Result<(Theme, usize), String> {
    let mut file = fs::File::open(path).map_err(|e| e.kind().to_string())?;
    let meta = file.metadata().map_err(|e| e.kind().to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_owned());
    }
    let mut bytes = Vec::new();
    // Read at most cap + 1 bytes so an oversize (or endless) file never lands in memory.
    (&mut file)
        .take(MAX_THEME_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.kind().to_string())?;
    if bytes.len() as u64 > MAX_THEME_BYTES {
        return Err(format!("larger than {} KiB", MAX_THEME_BYTES / 1024));
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| "not valid UTF-8".to_owned())?;
    let (theme, repairs) = Theme::parse(text)?;
    Ok((theme, repairs.len()))
}

fn short(reason: &str) -> String {
    reason.chars().take(MAX_REASON_CHARS).collect()
}

impl ThemeCatalog {
    /// A catalogue with only the built-in themes (no user directory).
    #[must_use]
    pub fn builtin_only() -> Self {
        Self {
            dir: None,
            entries: Theme::builtins()
                .into_iter()
                .map(|theme| Entry { theme, file: None })
                .collect(),
            stamps: Vec::new(),
            notices: Vec::new(),
        }
    }

    /// Scans `<config_dir>/themes`. A relative `config_dir` yields built-ins only.
    #[must_use]
    pub fn scan(config_dir: &Path) -> Self {
        let mut cat = Self::builtin_only();
        if config_dir.is_absolute() {
            cat.dir = Some(config_dir.join(THEMES_DIR));
            cat.rebuild(&[]);
        }
        cat
    }

    /// Re-checks the themes directory and reloads if anything changed. Returns `true` when the catalogue changed.
    pub fn refresh(&mut self) -> bool {
        let Some(dir) = self.dir.clone() else {
            return false;
        };
        let mut scratch = Vec::new();
        if list_stamps(&dir, &mut scratch) == self.stamps {
            return false;
        }
        let previous: Vec<Entry> = self
            .entries
            .iter()
            .filter(|e| e.file.is_some())
            .cloned()
            .collect();
        self.rebuild(&previous);
        true
    }

    fn rebuild(&mut self, previous: &[Entry]) {
        let Some(dir) = self.dir.clone() else { return };
        let mut notices = Vec::new();
        let stamps = list_stamps(&dir, &mut notices);
        let last_good: HashMap<&str, &Theme> = previous
            .iter()
            .filter_map(|e| e.file.as_deref().map(|f| (f, &e.theme)))
            .collect();

        let mut entries: Vec<Entry> = Theme::builtins()
            .into_iter()
            .map(|theme| Entry { theme, file: None })
            .collect();
        for stamp in &stamps {
            let path = dir.join(&stamp.name);
            let theme = match read_theme_file(&path) {
                Ok((theme, repaired)) => {
                    if repaired > 0 {
                        notices.push(format!("{}: {repaired} value(s) repaired.", stamp.name));
                    }
                    theme
                }
                Err(reason) => {
                    let reason = short(&reason);
                    if let Some(old) = last_good.get(stamp.name.as_str()) {
                        notices.push(format!(
                            "{}: {reason}; keeping the last valid version.",
                            stamp.name
                        ));
                        (*old).clone()
                    } else {
                        notices.push(format!("{}: {reason}; theme ignored.", stamp.name));
                        continue;
                    }
                }
            };
            if entries.iter().any(|e| e.theme.id == theme.id) {
                notices.push(format!(
                    "{}: theme id {:?} is already taken; theme ignored.",
                    stamp.name, theme.id
                ));
                continue;
            }
            entries.push(Entry {
                theme,
                file: Some(stamp.name.clone()),
            });
        }
        self.entries = entries;
        self.stamps = stamps;
        self.notices = notices;
        for n in &self.notices {
            tracing::warn!("themes: {n}");
        }
    }

    /// All themes: built-ins first, then user themes by file name.
    pub fn themes(&self) -> impl Iterator<Item = &Theme> {
        self.entries.iter().map(|e| &e.theme)
    }

    /// Owned copy of every theme (what the UI keeps).
    #[must_use]
    pub fn to_vec(&self) -> Vec<Theme> {
        self.themes().cloned().collect()
    }

    /// The theme with this id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Theme> {
        self.themes().find(|t| t.id == id)
    }

    /// Human-readable problems found by the last scan (empty when everything loaded cleanly).
    #[must_use]
    pub fn notices(&self) -> &[String] {
        &self.notices
    }

    /// The directory scanned for user themes, if any.
    #[must_use]
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DEFAULT_THEME_ID;

    fn doc(id: &str, primary: &str) -> String {
        format!(
            "id = \"{id}\"\nname = \"{id}\"\n[palette]\nbackground = \"#000000\"\nsurface = \"#111111\"\nprimary = \"{primary}\"\naccent = \"#FFFF00\"\nsecondary = \"#888888\"\ngrid = \"#333333\"\nwarning = \"#FF0000\"\n"
        )
    }

    fn setup() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let themes = tmp.path().join(THEMES_DIR);
        fs::create_dir(&themes).unwrap();
        (tmp, themes)
    }

    #[test]
    fn missing_directory_gives_builtins_only() {
        let tmp = tempfile::tempdir().unwrap();
        let cat = ThemeCatalog::scan(tmp.path());
        assert_eq!(cat.themes().count(), Theme::builtins().len());
        assert!(cat.notices().is_empty());
        assert!(
            !tmp.path().join(THEMES_DIR).exists(),
            "must never create the directory"
        );
    }

    #[test]
    fn relative_directory_is_refused() {
        let cat = ThemeCatalog::scan(Path::new("relative/dir"));
        assert!(cat.dir().is_none());
        assert_eq!(cat.themes().count(), Theme::builtins().len());
    }

    #[test]
    fn loads_valid_user_themes_after_builtins() {
        let (tmp, themes) = setup();
        fs::write(themes.join("neon.toml"), doc("neon", "#FFFFFF")).unwrap();
        let cat = ThemeCatalog::scan(tmp.path());
        assert!(cat.get("neon").is_some());
        let ids: Vec<_> = cat.themes().map(|t| t.id.as_str()).collect();
        assert_eq!(ids[0], DEFAULT_THEME_ID);
        assert_eq!(*ids.last().unwrap(), "neon");
        assert!(cat.notices().is_empty(), "{:?}", cat.notices());
    }

    #[test]
    fn bad_files_are_reported_and_ignored() {
        let (tmp, themes) = setup();
        fs::write(themes.join("good.toml"), doc("good", "#FFFFFF")).unwrap();
        fs::write(themes.join("garbage.toml"), "not [ toml").unwrap();
        fs::write(themes.join("dark.toml"), doc("dark", "#000000")).unwrap(); // invisible text
        fs::write(themes.join("bin.toml"), [0xFF, 0xFE, 0x00, 0x01]).unwrap();
        let cat = ThemeCatalog::scan(tmp.path());
        assert!(cat.get("good").is_some());
        assert!(cat.get("dark").is_none());
        assert_eq!(cat.notices().len(), 3, "{:?}", cat.notices());
        assert!(
            cat.notices()
                .iter()
                .any(|n| n.starts_with("dark.toml") && n.contains("contrast"))
        );
    }

    #[test]
    fn oversize_file_is_rejected_without_being_read_whole() {
        let (tmp, themes) = setup();
        let mut big = doc("big", "#FFFFFF");
        big.push_str(&"# padding\n".repeat(3000)); // > 16 KiB
        assert!(big.len() as u64 > MAX_THEME_BYTES);
        fs::write(themes.join("big.toml"), big).unwrap();
        let cat = ThemeCatalog::scan(tmp.path());
        assert!(cat.get("big").is_none());
        assert!(cat.notices()[0].contains("larger than"));
    }

    #[test]
    fn builtin_and_duplicate_ids_cannot_be_shadowed() {
        let (tmp, themes) = setup();
        fs::write(themes.join("a.toml"), doc("chronos", "#FFFFFF")).unwrap();
        fs::write(themes.join("b.toml"), doc("same", "#FFFFFF")).unwrap();
        fs::write(themes.join("c.toml"), doc("same", "#EEEEEE")).unwrap();
        let cat = ThemeCatalog::scan(tmp.path());
        assert_eq!(cat.get("chronos"), Some(&Theme::chronos()));
        assert_eq!(cat.themes().filter(|t| t.id == "same").count(), 1);
        assert_eq!(cat.notices().len(), 2);
    }

    #[test]
    fn odd_file_names_are_not_considered() {
        let (tmp, themes) = setup();
        for name in [
            "has space.toml",
            "x.TOML",
            "x.toml.bak",
            ".toml",
            "über.toml",
            "a.b.toml",
        ] {
            fs::write(themes.join(name), doc("odd", "#FFFFFF")).unwrap();
        }
        let long = format!("{}.toml", "a".repeat(80));
        fs::write(themes.join(long), doc("odd", "#FFFFFF")).unwrap();
        let cat = ThemeCatalog::scan(tmp.path());
        assert!(cat.get("odd").is_none());
        assert!(cat.notices().is_empty());
    }

    #[test]
    fn file_count_is_capped_deterministically() {
        let (tmp, themes) = setup();
        for i in 0..(MAX_USER_THEMES + 8) {
            fs::write(
                themes.join(format!("t{i:03}.toml")),
                doc(&format!("t{i:03}"), "#FFFFFF"),
            )
            .unwrap();
        }
        let cat = ThemeCatalog::scan(tmp.path());
        let user = cat.themes().count() - Theme::builtins().len();
        assert_eq!(user, MAX_USER_THEMES);
        assert!(cat.get("t000").is_some() && cat.get("t039").is_none());
        assert!(cat.notices().iter().any(|n| n.contains("first 32")));
    }

    #[test]
    fn directory_entry_flood_is_bounded() {
        let (tmp, themes) = setup();
        for i in 0..(MAX_DIR_ENTRIES + 40) {
            fs::write(themes.join(format!("f{i:04}.txt")), "x").unwrap();
        }
        let cat = ThemeCatalog::scan(tmp.path());
        assert!(cat.notices().iter().any(|n| n.contains("more than")));
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_and_directories_are_never_followed() {
        use std::os::unix::fs::symlink;
        let (tmp, themes) = setup();
        let outside = tmp.path().join("outside.toml");
        fs::write(&outside, doc("sneaky", "#FFFFFF")).unwrap();
        symlink(&outside, themes.join("link.toml")).unwrap();
        symlink("/dev/zero", themes.join("zero.toml")).unwrap();
        fs::create_dir(themes.join("dir.toml")).unwrap();
        let cat = ThemeCatalog::scan(tmp.path());
        assert!(cat.get("sneaky").is_none());
        assert!(
            cat.notices().is_empty(),
            "skipped silently: {:?}",
            cat.notices()
        );
    }

    #[test]
    fn refresh_detects_add_edit_and_remove() {
        let (tmp, themes) = setup();
        let mut cat = ThemeCatalog::scan(tmp.path());
        assert!(!cat.refresh(), "nothing changed");

        fs::write(themes.join("live.toml"), doc("live", "#FFFFFF")).unwrap();
        assert!(cat.refresh());
        assert_eq!(cat.get("live").unwrap().palette.primary.to_hex(), "#FFFFFF");
        assert!(!cat.refresh(), "stable after reload");

        // Edit changes the size, so the change is seen even with coarse mtimes.
        fs::write(
            themes.join("live.toml"),
            doc("live", "#EEEEEE") + "# edited\n",
        )
        .unwrap();
        assert!(cat.refresh());
        assert_eq!(cat.get("live").unwrap().palette.primary.to_hex(), "#EEEEEE");

        fs::remove_file(themes.join("live.toml")).unwrap();
        assert!(cat.refresh());
        assert!(cat.get("live").is_none());
    }

    #[test]
    fn a_broken_edit_keeps_the_last_valid_theme() {
        let (tmp, themes) = setup();
        fs::write(themes.join("live.toml"), doc("live", "#FFFFFF")).unwrap();
        let mut cat = ThemeCatalog::scan(tmp.path());
        fs::write(themes.join("live.toml"), "id = 'live'\nbroken [[").unwrap();
        assert!(cat.refresh());
        assert_eq!(cat.get("live").unwrap().palette.primary.to_hex(), "#FFFFFF");
        assert!(cat.notices()[0].contains("keeping the last valid"));
        // A later good edit takes over again.
        fs::write(themes.join("live.toml"), doc("live", "#CCCCCC") + "# v3\n").unwrap();
        assert!(cat.refresh());
        assert_eq!(cat.get("live").unwrap().palette.primary.to_hex(), "#CCCCCC");
        assert!(cat.notices().is_empty());
    }
}

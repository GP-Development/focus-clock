//! The `config.toml` schema, defaults, lenient parsing and validation.
//!
//! Design (ADR-0003): every struct has defaults so partial files load; sections that fail to
//! deserialise degrade to their defaults individually (one typo does not discard the rest);
//! numeric fields are clamped after parsing. Callers only ever see valid values.

use serde::{Deserialize, Serialize};

use crate::layout::LayoutConfig;
use crate::theme::{DEFAULT_THEME_ID, RampId};

/// The schema version this build writes and fully understands.
pub const SCHEMA_VERSION: u32 = 1;

/// 12- or 24-hour clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HourFormat {
    /// 12-hour with AM/PM.
    H12,
    /// 24-hour.
    #[default]
    H24,
}

/// Rendering/animation budget presets (see `docs/PERFORMANCE.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceProfile {
    /// ~15 FPS, reduced effects.
    Ambient,
    /// 60 FPS.
    Standard,
    /// 120 FPS where the display supports it.
    HighRefresh,
    /// Adapts to interaction and measured frame time.
    #[default]
    Dynamic,
}

impl PerformanceProfile {
    /// All profiles in cycling order.
    pub const ALL: [Self; 4] = [
        Self::Ambient,
        Self::Standard,
        Self::HighRefresh,
        Self::Dynamic,
    ];

    /// The next profile in [`ALL`](Self::ALL), wrapping around.
    #[must_use]
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// Upper-case label for the UI.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Ambient => "AMBIENT",
            Self::Standard => "STANDARD",
            Self::HighRefresh => "HIGH REFRESH",
            Self::Dynamic => "DYNAMIC",
        }
    }
}

/// Window/display behaviour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayConfig {
    /// Start in borderless fullscreen.
    pub fullscreen: bool,
    /// Seconds of pointer inactivity before the cursor hides in fullscreen; `0` = never. Range 0–60.
    pub hide_cursor_after_secs: f64,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            fullscreen: true,
            hide_cursor_after_secs: 3.0,
        }
    }
}

/// Clock presentation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClockConfig {
    /// 12/24-hour display.
    pub hour_format: HourFormat,
    /// Show seconds.
    pub show_seconds: bool,
    /// Show milliseconds (forces continuous repainting).
    pub show_millis: bool,
}

impl Default for ClockConfig {
    fn default() -> Self {
        Self {
            hour_format: HourFormat::H24,
            show_seconds: true,
            show_millis: false,
        }
    }
}

/// Performance settings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceConfig {
    /// Active profile.
    pub profile: PerformanceProfile,
}

/// GPU/visual effect intensities. All `0.0..=1.0` except `animation_speed` (`0.0..=4.0`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectsConfig {
    /// Master switch for the GPU background pass.
    pub background: bool,
    /// Starfield layer intensity.
    pub starfield: f64,
    /// Technical grid intensity.
    pub grid: f64,
    /// Haze (nebula) intensity.
    pub haze: f64,
    /// Scanline overlay intensity.
    pub scanlines: f64,
    /// Vignette intensity.
    pub vignette: f64,
    /// Subtle brightness flicker intensity.
    pub flicker: f64,
    /// Animation speed multiplier.
    pub animation_speed: f64,
}

impl Default for EffectsConfig {
    fn default() -> Self {
        Self {
            background: true,
            starfield: 0.8,
            grid: 0.6,
            haze: 0.5,
            scanlines: 0.35,
            vignette: 0.6,
            flicker: 0.10,
            animation_speed: 1.0,
        }
    }
}

/// Post-processing of the finished UI frame (M6, ADR-0011). Off by default: it costs extra GPU passes and routes
/// input through a second egui context (see the ADR for the trade-offs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostConfig {
    /// Master switch. When `false` none of the post-processing machinery runs.
    pub enabled: bool,
    /// Bloom (glow of bright pixels) strength, `0..=1`.
    pub bloom: f64,
    /// Luminance above which pixels contribute to bloom, `0..=1`.
    pub bloom_threshold: f64,
    /// CRT screen curvature, `0..=1` (0 = flat).
    pub curvature: f64,
    /// Chromatic aberration towards the screen edges, `0..=1`.
    pub aberration: f64,
    /// Colour saturation multiplier, `0..=2` (1 = unchanged).
    pub saturation: f64,
    /// Contrast multiplier, `0.5..=1.5` (1 = unchanged).
    pub contrast: f64,
    /// Brightness multiplier, `0.5..=1.5` (1 = unchanged).
    pub brightness: f64,
    /// Short glitch/fade when switching pages.
    pub transitions: bool,
}

impl Default for PostConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            bloom: 0.35,
            bloom_threshold: 0.55,
            curvature: 0.12,
            aberration: 0.15,
            saturation: 1.0,
            contrast: 1.0,
            brightness: 1.0,
            transitions: true,
        }
    }
}

/// Which dashboard panels are visible.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelsConfig {
    /// ASCII artwork panel.
    pub ascii: bool,
    /// Telemetry panel.
    pub telemetry: bool,
    /// Key-hint bar.
    pub hints: bool,
}

impl Default for PanelsConfig {
    fn default() -> Self {
        Self {
            ascii: true,
            telemetry: true,
            hints: true,
        }
    }
}

/// Which character ramp the ASCII panel shades with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RampChoice {
    /// Use the active theme's ramp.
    #[default]
    Theme,
    /// ` .:-=+*#%@`
    Standard,
    /// 70-level detailed ramp.
    Fine,
    /// Unicode shade blocks.
    Blocks,
    /// Soft dots.
    Dots,
}

impl RampChoice {
    /// Every choice, in menu order.
    pub const ALL: [Self; 5] = [
        Self::Theme,
        Self::Standard,
        Self::Fine,
        Self::Blocks,
        Self::Dots,
    ];

    /// Upper-case label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => "THEME",
            Self::Standard => "STANDARD",
            Self::Fine => "FINE",
            Self::Blocks => "BLOCKS",
            Self::Dots => "DOTS",
        }
    }

    /// The next choice, wrapping.
    #[must_use]
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|c| *c == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    /// The concrete ramp: this choice, or the theme's when `Theme`.
    #[must_use]
    pub fn resolve(self, theme: RampId) -> RampId {
        match self {
            Self::Theme => theme,
            Self::Standard => RampId::Standard,
            Self::Fine => RampId::Fine,
            Self::Blocks => RampId::Blocks,
            Self::Dots => RampId::Dots,
        }
    }
}

/// `[ascii]` — ASCII panel appearance (M5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AsciiConfig {
    /// Character ramp (`"theme"` follows the theme).
    pub ramp: RampChoice,
}

/// Longest observer-location name, in characters.
pub const MAX_LOCATION_NAME_CHARS: usize = 32;

/// `[location]` — the observer's position for the SKY page (M7, ADR-0012).
///
/// **Manual entry only**: the application never looks a location up (no network, no OS geolocation). The default is
/// "not set", so a fresh install knows nothing about where the user is. The coordinates stay on the machine in
/// `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocationConfig {
    /// Master switch; `false` (default) means the SKY page asks the user to set a location.
    pub enabled: bool,
    /// Display name, e.g. `LONDON` (≤ 32 characters, no control characters). Optional.
    pub name: String,
    /// Latitude in degrees, north positive, `-90..=90`.
    pub latitude: f64,
    /// Longitude in degrees, east positive, `-180..=180`.
    pub longitude: f64,
}

impl Default for LocationConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            name: String::new(),
            latitude: 0.0,
            longitude: 0.0,
        }
    }
}

/// `[stars.online]` — the optional online data layer (M8, ADR-0014). **Off by default**, and it only has any effect in a
/// build compiled with the `online` cargo feature; the default build contains no networking code at all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StarsOnlineConfig {
    /// Master switch. `false` (default) means nothing ever leaves the machine.
    pub enabled: bool,
    /// Fetch authoritative small-body orbital elements (JPL Small-Body Database).
    pub small_bodies: bool,
    /// Fetch the NASA Exoplanet Archive host-star list.
    pub exoplanets: bool,
}

impl Default for StarsOnlineConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            small_bodies: true,
            exoplanets: true,
        }
    }
}

/// `[stars]` — the STARS page (M8, ADR-0013): which overlays are on and how bright the stars are drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StarsConfig {
    /// Constellation stick figures.
    pub constellations: bool,
    /// Names of stars, planets and deep-sky objects.
    pub labels: bool,
    /// Altitude/azimuth (or RA/Dec) grid in the sky view.
    pub grid: bool,
    /// Planet and moon orbit paths in the Solar System view.
    pub orbits: bool,
    /// Deep-sky objects (nebulae, clusters, galaxies) in the sky view.
    pub deep_sky: bool,
    /// Star brightness multiplier, `0.2..=3`.
    pub brightness: f64,
    /// Optional online data (off by default).
    pub online: StarsOnlineConfig,
}

impl Default for StarsConfig {
    fn default() -> Self {
        Self {
            constellations: true,
            labels: true,
            grid: false,
            orbits: true,
            deep_sky: true,
            brightness: 1.0,
            online: StarsOnlineConfig::default(),
        }
    }
}

/// Most world-clock entries kept.
pub const MAX_WORLD_ZONES: usize = 12;
/// Most timer presets kept.
pub const MAX_PRESETS: usize = 12;
/// Longest world-clock label, in characters.
pub const MAX_LABEL_CHARS: usize = 24;
/// Longest preset name, in characters.
pub const MAX_PRESET_NAME_CHARS: usize = 32;
/// Longest accepted IANA zone name, in bytes (the longest real one is 32).
pub const MAX_ZONE_NAME_BYTES: usize = 64;
/// Longest preset, in seconds (99 h 59 m 59 s, the display range).
pub const MAX_PRESET_SECS: u64 = 99 * 3600 + 59 * 60 + 59;

/// One world-clock entry: a display label and an IANA zone name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldZone {
    /// Label shown in the UI (≤ 24 characters, no control characters).
    pub label: String,
    /// IANA zone name, e.g. `Asia/Tokyo`. Syntax is checked here; existence is checked by `focus-core` against the
    /// bundled tz database (this crate has no date-time dependency).
    pub zone: String,
}

/// World-clock settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldConfig {
    /// Ordered list of zones to display (≤ 12).
    pub zones: Vec<WorldZone>,
}

impl Default for WorldConfig {
    fn default() -> Self {
        let z = |label: &str, zone: &str| WorldZone {
            label: label.to_owned(),
            zone: zone.to_owned(),
        };
        Self {
            zones: vec![
                z("UTC", "UTC"),
                z("LONDON", "Europe/London"),
                z("NEW YORK", "America/New_York"),
                z("TOKYO", "Asia/Tokyo"),
                z("SYDNEY", "Australia/Sydney"),
            ],
        }
    }
}

/// A named timer length offered as a one-key shortcut.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimerPreset {
    /// Name given to timers created from this preset (≤ 32 characters).
    pub name: String,
    /// Length in seconds, `1..=359999`.
    pub seconds: u64,
}

/// Timer settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimersConfig {
    /// Ordered presets (≤ 12); the first nine get the number keys 1–9 on the timers page.
    pub presets: Vec<TimerPreset>,
}

impl Default for TimersConfig {
    fn default() -> Self {
        let p = |name: &str, seconds| TimerPreset {
            name: name.to_owned(),
            seconds,
        };
        Self {
            presets: vec![
                p("FOCUS", 25 * 60),
                p("SHORT BREAK", 5 * 60),
                p("LONG BREAK", 15 * 60),
                p("TEA", 3 * 60),
                p("EGG", 10 * 60),
            ],
        }
    }
}

/// Longest accepted focus session, minutes (mirrors `focus_core::focus::FOCUS_MINUTES`).
pub const MAX_FOCUS_MINUTES: u32 = 180;
/// Longest accepted short break, minutes.
pub const MAX_SHORT_BREAK_MINUTES: u32 = 60;
/// Longest accepted long break, minutes.
pub const MAX_LONG_BREAK_MINUTES: u32 = 120;
/// Accepted number of focus sessions per cycle.
pub const CYCLES_RANGE: (u32, u32) = (2, 12);
/// Largest daily goal (sessions).
pub const MAX_DAILY_GOAL: u32 = 24;

/// Focus mode (Pomodoro) settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusConfig {
    /// Focus session length in minutes, `1..=180`.
    pub focus_minutes: u32,
    /// Short break length in minutes, `1..=60`.
    pub short_break_minutes: u32,
    /// Long break length in minutes, `1..=120`.
    pub long_break_minutes: u32,
    /// Completed focus sessions before a long break, `2..=12`.
    pub cycles_before_long: u32,
    /// Daily goal in completed focus sessions, `0..=24` (`0` = no goal).
    pub daily_goal: u32,
    /// Start the next phase automatically instead of waiting for the user.
    pub auto_advance: bool,
}

impl Default for FocusConfig {
    fn default() -> Self {
        Self {
            focus_minutes: 25,
            short_break_minutes: 5,
            long_break_minutes: 15,
            cycles_before_long: 4,
            daily_goal: 4,
            auto_advance: false,
        }
    }
}

/// The whole `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Schema version of the file.
    pub schema_version: u32,
    /// Theme id.
    pub theme: String,
    /// Display section.
    pub display: DisplayConfig,
    /// Clock section.
    pub clock: ClockConfig,
    /// Performance section.
    pub performance: PerformanceConfig,
    /// Effects section.
    pub effects: EffectsConfig,
    /// Post-processing section (M6).
    pub post: PostConfig,
    /// Panels section.
    pub panels: PanelsConfig,
    /// ASCII panel appearance (M5).
    pub ascii: AsciiConfig,
    /// Clock-page panel layout (M5).
    pub layout: LayoutConfig,
    /// World clock section.
    pub world: WorldConfig,
    /// Observer location for the SKY page (M7).
    pub location: LocationConfig,
    /// STARS page (M8).
    pub stars: StarsConfig,
    /// Timers section.
    pub timers: TimersConfig,
    /// Focus mode section.
    pub focus: FocusConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            theme: DEFAULT_THEME_ID.to_owned(),
            display: DisplayConfig::default(),
            clock: ClockConfig::default(),
            performance: PerformanceConfig::default(),
            effects: EffectsConfig::default(),
            post: PostConfig::default(),
            panels: PanelsConfig::default(),
            ascii: AsciiConfig::default(),
            layout: LayoutConfig::default(),
            world: WorldConfig::default(),
            location: LocationConfig::default(),
            stars: StarsConfig::default(),
            timers: TimersConfig::default(),
            focus: FocusConfig::default(),
        }
    }
}

/// A value that was repaired while loading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    /// Dotted field path, e.g. `effects.grid`.
    pub field: String,
    /// What was wrong and what was done.
    pub note: String,
}

/// Top-level keys this build understands (others are ignored, for forward compatibility).
const KNOWN_KEYS: [&str; 15] = [
    "schema_version",
    "theme",
    "display",
    "clock",
    "performance",
    "effects",
    "post",
    "panels",
    "ascii",
    "layout",
    "world",
    "location",
    "stars",
    "timers",
    "focus",
];

/// Maximum accepted theme id length.
const MAX_THEME_ID_LEN: usize = 64;

impl AppConfig {
    /// Leniently parses a config document, then validates it.
    ///
    /// Only invalid TOML *syntax* is an error. Sections with wrong types/values fall back to their defaults
    /// and are reported in the returned corrections.
    ///
    /// # Errors
    /// Returns the parser's message if `s` is not syntactically valid TOML.
    pub fn from_toml_str(s: &str) -> Result<(Self, Vec<Correction>), String> {
        let table: toml::Table = s.parse().map_err(|e: toml::de::Error| e.to_string())?;
        let mut corrections = Vec::new();
        let mut cfg = Self::default();

        for key in table.keys().filter(|k| !KNOWN_KEYS.contains(&k.as_str())) {
            tracing::debug!("ignoring unknown config key {key:?}");
        }

        if let Some(v) = table.get("schema_version") {
            match v.as_integer().and_then(|i| u32::try_from(i).ok()) {
                Some(n) => cfg.schema_version = n,
                None => corrections.push(correction(
                    "schema_version",
                    "not a valid integer; assuming current",
                )),
            }
        }
        if let Some(v) = table.get("theme") {
            match v.as_str() {
                Some(t) => cfg.theme = t.to_owned(),
                None => corrections.push(correction("theme", "not a string; using default")),
            }
        }
        cfg.display = section(&table, "display", &mut corrections);
        cfg.clock = section(&table, "clock", &mut corrections);
        cfg.performance = section(&table, "performance", &mut corrections);
        cfg.effects = section(&table, "effects", &mut corrections);
        cfg.post = section(&table, "post", &mut corrections);
        cfg.panels = section(&table, "panels", &mut corrections);
        cfg.ascii = section(&table, "ascii", &mut corrections);
        cfg.layout = section(&table, "layout", &mut corrections);
        cfg.world = section(&table, "world", &mut corrections);
        cfg.location = section(&table, "location", &mut corrections);
        cfg.stars = section(&table, "stars", &mut corrections);
        cfg.timers = section(&table, "timers", &mut corrections);
        cfg.focus = section(&table, "focus", &mut corrections);

        corrections.extend(cfg.validate());
        Ok((cfg, corrections))
    }

    /// Serialises to TOML with an explanatory header.
    ///
    /// # Errors
    /// Returns the serialiser's message on failure (not expected for this schema).
    pub fn to_toml_string(&self) -> Result<String, String> {
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        Ok(format!(
            "# Focus Clock configuration. Written by the application; comments are not preserved.\n\
             # Reference: docs/CONFIGURATION.md\n{body}"
        ))
    }

    /// Clamps/normalises every field in place and reports what changed.
    pub fn validate(&mut self) -> Vec<Correction> {
        let mut out = Vec::new();
        let d = Self::default();

        if self.schema_version > SCHEMA_VERSION {
            tracing::warn!(
                "config schema_version {} is newer than supported {SCHEMA_VERSION}; loading best-effort",
                self.schema_version
            );
        }
        if self.theme.is_empty()
            || self.theme.len() > MAX_THEME_ID_LEN
            || self.theme.chars().any(char::is_control)
        {
            out.push(correction("theme", "invalid theme id; using default"));
            self.theme = d.theme.clone();
        }

        clamp(
            &mut self.display.hide_cursor_after_secs,
            0.0,
            60.0,
            d.display.hide_cursor_after_secs,
            "display.hide_cursor_after_secs",
            &mut out,
        );
        let e = &mut self.effects;
        let de = &d.effects;
        clamp(
            &mut e.starfield,
            0.0,
            1.0,
            de.starfield,
            "effects.starfield",
            &mut out,
        );
        clamp(&mut e.grid, 0.0, 1.0, de.grid, "effects.grid", &mut out);
        clamp(&mut e.haze, 0.0, 1.0, de.haze, "effects.haze", &mut out);
        clamp(
            &mut e.scanlines,
            0.0,
            1.0,
            de.scanlines,
            "effects.scanlines",
            &mut out,
        );
        clamp(
            &mut e.vignette,
            0.0,
            1.0,
            de.vignette,
            "effects.vignette",
            &mut out,
        );
        clamp(
            &mut e.flicker,
            0.0,
            1.0,
            de.flicker,
            "effects.flicker",
            &mut out,
        );
        clamp(
            &mut e.animation_speed,
            0.0,
            4.0,
            de.animation_speed,
            "effects.animation_speed",
            &mut out,
        );
        let p = &mut self.post;
        let dp = &d.post;
        clamp(&mut p.bloom, 0.0, 1.0, dp.bloom, "post.bloom", &mut out);
        clamp(
            &mut p.bloom_threshold,
            0.0,
            1.0,
            dp.bloom_threshold,
            "post.bloom_threshold",
            &mut out,
        );
        clamp(
            &mut p.curvature,
            0.0,
            1.0,
            dp.curvature,
            "post.curvature",
            &mut out,
        );
        clamp(
            &mut p.aberration,
            0.0,
            1.0,
            dp.aberration,
            "post.aberration",
            &mut out,
        );
        clamp(
            &mut p.saturation,
            0.0,
            2.0,
            dp.saturation,
            "post.saturation",
            &mut out,
        );
        clamp(
            &mut p.contrast,
            0.5,
            1.5,
            dp.contrast,
            "post.contrast",
            &mut out,
        );
        clamp(
            &mut p.brightness,
            0.5,
            1.5,
            dp.brightness,
            "post.brightness",
            &mut out,
        );
        self.layout.validate(&mut out);
        validate_world(&mut self.world, &mut out);
        validate_location(&mut self.location, &mut out);
        clamp(
            &mut self.stars.brightness,
            0.2,
            3.0,
            StarsConfig::default().brightness,
            "stars.brightness",
            &mut out,
        );
        validate_timers(&mut self.timers, &mut out);
        validate_focus(&mut self.focus, &mut out);
        out
    }
}

/// Removes control characters, trims, and limits to `max_chars` characters. Used for every free-text field that
/// ends up on screen. Returns `None` when nothing printable remains.
#[must_use]
pub fn clean_text(raw: &str, max_chars: usize) -> Option<String> {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars.saturating_mul(4))
        .collect();
    let s: String = s.trim().chars().take(max_chars).collect();
    let s = s.trim_end().to_owned();
    (!s.is_empty()).then_some(s)
}

/// Whether `name` has the *shape* of an IANA zone name: ASCII letters, digits and `/ _ - +`, 1–64 bytes, no `..`
/// path segments. (Whether the zone exists is decided by `focus-core`.)
#[must_use]
pub fn is_zone_name_shape(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_ZONE_NAME_BYTES
        && !name
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
}

fn validate_world(world: &mut WorldConfig, out: &mut Vec<Correction>) {
    let before = world.zones.len();
    let mut kept = Vec::with_capacity(world.zones.len().min(MAX_WORLD_ZONES));
    for (i, z) in world.zones.iter().enumerate() {
        if kept.len() >= MAX_WORLD_ZONES {
            out.push(correction(
                "world.zones",
                &format!("more than {MAX_WORLD_ZONES} zones; extra entries dropped"),
            ));
            break;
        }
        let zone = z.zone.trim();
        if !is_zone_name_shape(zone) {
            out.push(correction(
                &format!("world.zones[{i}]"),
                "invalid zone name; entry dropped",
            ));
            continue;
        }
        let label = clean_text(&z.label, MAX_LABEL_CHARS).unwrap_or_else(|| {
            zone.rsplit('/')
                .next()
                .unwrap_or(zone)
                .replace('_', " ")
                .to_uppercase()
                .chars()
                .take(MAX_LABEL_CHARS)
                .collect()
        });
        kept.push(WorldZone {
            label,
            zone: zone.to_owned(),
        });
    }
    debug_assert!(kept.len() <= before.max(MAX_WORLD_ZONES));
    world.zones = kept;
}

/// Location rules: a coordinate that is not finite or outside the valid range is **not clamped** (a silently wrong
/// place would give plausible-looking but wrong sunrise times); the location is reset and disabled instead.
fn validate_location(loc: &mut LocationConfig, out: &mut Vec<Correction>) {
    loc.name = clean_text(&loc.name, MAX_LOCATION_NAME_CHARS).unwrap_or_default();
    let ok = loc.latitude.is_finite()
        && loc.longitude.is_finite()
        && (-90.0..=90.0).contains(&loc.latitude)
        && (-180.0..=180.0).contains(&loc.longitude);
    if !ok {
        let d = LocationConfig::default();
        out.push(correction(
            "location",
            "latitude must be -90..90 and longitude -180..180; location reset and disabled",
        ));
        loc.latitude = d.latitude;
        loc.longitude = d.longitude;
        loc.enabled = false;
    }
}

fn validate_timers(timers: &mut TimersConfig, out: &mut Vec<Correction>) {
    let mut kept = Vec::with_capacity(timers.presets.len().min(MAX_PRESETS));
    for (i, p) in timers.presets.iter().enumerate() {
        if kept.len() >= MAX_PRESETS {
            out.push(correction(
                "timers.presets",
                &format!("more than {MAX_PRESETS} presets; extra entries dropped"),
            ));
            break;
        }
        if p.seconds == 0 {
            out.push(correction(
                &format!("timers.presets[{i}]"),
                "zero-length preset dropped",
            ));
            continue;
        }
        if p.seconds > MAX_PRESET_SECS {
            out.push(correction(
                &format!("timers.presets[{i}].seconds"),
                &format!("{} s too long; clamped to {MAX_PRESET_SECS}", p.seconds),
            ));
        }
        kept.push(TimerPreset {
            name: clean_text(&p.name, MAX_PRESET_NAME_CHARS).unwrap_or_else(|| "TIMER".to_owned()),
            seconds: p.seconds.min(MAX_PRESET_SECS),
        });
    }
    timers.presets = kept;
}

/// Clamps `value` into `lo..=hi`, recording a correction when it had to move.
fn clamp_int(value: &mut u32, (lo, hi): (u32, u32), field: &str, out: &mut Vec<Correction>) {
    let clamped = (*value).clamp(lo, hi);
    if clamped != *value {
        out.push(correction(
            field,
            &format!("{value} out of range {lo}..={hi}; clamped to {clamped}"),
        ));
        *value = clamped;
    }
}

fn validate_focus(f: &mut FocusConfig, out: &mut Vec<Correction>) {
    clamp_int(
        &mut f.focus_minutes,
        (1, MAX_FOCUS_MINUTES),
        "focus.focus_minutes",
        out,
    );
    clamp_int(
        &mut f.short_break_minutes,
        (1, MAX_SHORT_BREAK_MINUTES),
        "focus.short_break_minutes",
        out,
    );
    clamp_int(
        &mut f.long_break_minutes,
        (1, MAX_LONG_BREAK_MINUTES),
        "focus.long_break_minutes",
        out,
    );
    clamp_int(
        &mut f.cycles_before_long,
        CYCLES_RANGE,
        "focus.cycles_before_long",
        out,
    );
    clamp_int(
        &mut f.daily_goal,
        (0, MAX_DAILY_GOAL),
        "focus.daily_goal",
        out,
    );
}

pub(crate) fn correction(field: &str, note: &str) -> Correction {
    Correction {
        field: field.to_owned(),
        note: note.to_owned(),
    }
}

/// Deserialises `table[key]` as `T`, or returns `T::default()` (recording a correction) if it is malformed.
pub(crate) fn section<T>(table: &toml::Table, key: &str, corrections: &mut Vec<Correction>) -> T
where
    T: for<'de> Deserialize<'de> + Default,
{
    match table.get(key) {
        None => T::default(),
        Some(v) => v.clone().try_into::<T>().unwrap_or_else(|e| {
            corrections.push(correction(
                key,
                &format!(
                    "invalid section, using defaults ({})",
                    first_line(&e.to_string())
                ),
            ));
            T::default()
        }),
    }
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("")
}

pub(crate) fn clamp(
    v: &mut f64,
    min: f64,
    max: f64,
    default: f64,
    field: &str,
    out: &mut Vec<Correction>,
) {
    if !v.is_finite() {
        out.push(correction(
            field,
            &format!("not a finite number; reset to {default}"),
        ));
        *v = default;
    } else if *v < min || *v > max {
        let was = *v;
        *v = v.clamp(min, max);
        out.push(correction(
            field,
            &format!("{was} out of range {min}..={max}; clamped to {}", *v),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_round_trip() {
        let mut d = AppConfig::default();
        assert!(d.validate().is_empty());
        let text = d.to_toml_string().unwrap();
        let (back, corr) = AppConfig::from_toml_str(&text).unwrap();
        assert_eq!(back, d);
        assert!(corr.is_empty(), "{corr:?}");
    }

    #[test]
    fn saved_floats_are_human_readable() {
        let text = AppConfig::default().to_toml_string().unwrap();
        assert!(text.contains("starfield = 0.8\n"), "{text}");
    }

    #[test]
    fn empty_file_gives_defaults() {
        let (cfg, corr) = AppConfig::from_toml_str("").unwrap();
        assert_eq!(cfg, AppConfig::default());
        assert!(corr.is_empty());
    }

    #[test]
    fn partial_file_fills_in_defaults() {
        let (cfg, _) = AppConfig::from_toml_str("[clock]\nhour_format = \"h12\"\n").unwrap();
        assert_eq!(cfg.clock.hour_format, HourFormat::H12);
        assert!(cfg.clock.show_seconds);
        assert_eq!(cfg.effects, EffectsConfig::default());
    }

    #[test]
    fn post_defaults_off_and_values_are_clamped() {
        let (cfg, _) = AppConfig::from_toml_str("").unwrap();
        assert!(!cfg.post.enabled, "post-processing is opt-in");
        let (cfg, corr) = AppConfig::from_toml_str(
            "[post]\nenabled = true\nbloom = 9.0\ncurvature = -1.0\ncontrast = 0.0\nsaturation = nan\n",
        )
        .unwrap();
        assert!(cfg.post.enabled);
        assert_eq!(cfg.post.bloom, 1.0);
        assert_eq!(cfg.post.curvature, 0.0);
        assert_eq!(cfg.post.contrast, 0.5);
        assert_eq!(cfg.post.saturation, PostConfig::default().saturation);
        assert!(corr.iter().any(|c| c.field == "post.bloom"));
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let (cfg, corr) = AppConfig::from_toml_str(
            "[effects]\ngrid = 7.5\nstarfield = -2.0\nanimation_speed = 99.0\n",
        )
        .unwrap();
        assert_eq!(cfg.effects.grid, 1.0);
        assert_eq!(cfg.effects.starfield, 0.0);
        assert_eq!(cfg.effects.animation_speed, 4.0);
        assert_eq!(corr.len(), 3);
    }

    #[test]
    fn nan_and_infinity_reset_to_default() {
        let (cfg, corr) =
            AppConfig::from_toml_str("[effects]\nhaze = nan\nflicker = inf\n").unwrap();
        assert_eq!(cfg.effects.haze, EffectsConfig::default().haze);
        assert_eq!(cfg.effects.flicker, EffectsConfig::default().flicker);
        assert_eq!(corr.len(), 2);
    }

    #[test]
    fn one_bad_section_does_not_discard_the_others() {
        let doc = "[performance]\nprofile = \"turbo\"\n\n[clock]\nhour_format = \"h12\"\n";
        let (cfg, corr) = AppConfig::from_toml_str(doc).unwrap();
        assert_eq!(cfg.performance.profile, PerformanceProfile::default());
        assert_eq!(cfg.clock.hour_format, HourFormat::H12);
        assert_eq!(corr.len(), 1);
        assert_eq!(corr[0].field, "performance");
    }

    #[test]
    fn wrong_type_for_a_section_is_repaired() {
        let (cfg, corr) = AppConfig::from_toml_str("effects = 5\n").unwrap();
        assert_eq!(cfg.effects, EffectsConfig::default());
        assert_eq!(corr.len(), 1);
    }

    #[test]
    fn unknown_keys_and_future_versions_load() {
        let doc = "schema_version = 99\nfuture_feature = true\n[display]\nfullscreen = false\nnew_option = 1\n";
        let (cfg, _) = AppConfig::from_toml_str(doc).unwrap();
        assert_eq!(cfg.schema_version, 99);
        assert!(!cfg.display.fullscreen);
    }

    #[test]
    fn invalid_syntax_is_an_error() {
        assert!(AppConfig::from_toml_str("this is = = not toml [").is_err());
        assert!(AppConfig::from_toml_str("\u{0}\u{1}garbage").is_err());
    }

    #[test]
    fn hostile_theme_ids_are_rejected() {
        for bad in ["", "a\nb", &"x".repeat(1000)] {
            let doc = format!("theme = {bad:?}\n");
            let (cfg, corr) = AppConfig::from_toml_str(&doc).unwrap();
            assert_eq!(cfg.theme, DEFAULT_THEME_ID);
            assert_eq!(corr.len(), 1, "{bad:?}");
        }
    }

    #[test]
    fn profile_cycle_visits_all_and_wraps() {
        let mut p = PerformanceProfile::Ambient;
        let mut seen = vec![p];
        for _ in 0..3 {
            p = p.next();
            seen.push(p);
        }
        assert_eq!(seen, PerformanceProfile::ALL);
        assert_eq!(p.next(), PerformanceProfile::Ambient);
    }

    #[test]
    fn enums_use_documented_spellings() {
        let (cfg, _) =
            AppConfig::from_toml_str("[performance]\nprofile = \"high_refresh\"\n").unwrap();
        assert_eq!(cfg.performance.profile, PerformanceProfile::HighRefresh);
    }

    #[test]
    fn world_and_timer_defaults_are_valid() {
        let mut d = AppConfig::default();
        assert!(d.validate().is_empty());
        assert_eq!(d.world.zones.len(), 5);
        assert!(d.timers.presets.iter().all(|p| p.seconds >= 1));
    }

    #[test]
    fn world_and_timers_round_trip() {
        let mut cfg = AppConfig::default();
        cfg.world.zones = vec![WorldZone {
            label: "PARIS".into(),
            zone: "Europe/Paris".into(),
        }];
        cfg.timers.presets = vec![TimerPreset {
            name: "NAP".into(),
            seconds: 1200,
        }];
        let (back, corr) = AppConfig::from_toml_str(&cfg.to_toml_string().unwrap()).unwrap();
        assert_eq!(back, cfg);
        assert!(corr.is_empty(), "{corr:?}");
    }

    #[test]
    fn location_is_off_by_default_and_round_trips() {
        let d = AppConfig::default();
        assert!(!d.location.enabled, "no location is assumed");
        let cfg = AppConfig {
            location: LocationConfig {
                enabled: true,
                name: "LONDON".into(),
                latitude: 51.5074,
                longitude: -0.1278,
            },
            ..AppConfig::default()
        };
        let (back, corr) = AppConfig::from_toml_str(&cfg.to_toml_string().unwrap()).unwrap();
        assert_eq!(back.location, cfg.location);
        assert!(corr.is_empty(), "{corr:?}");
    }

    #[test]
    fn invalid_location_is_reset_and_disabled_not_clamped() {
        for body in [
            "latitude = 91.0\nlongitude = 0.0",
            "latitude = 0.0\nlongitude = -181.0",
            "latitude = nan\nlongitude = 0.0",
            "latitude = 10.0\nlongitude = inf",
        ] {
            let (cfg, corr) =
                AppConfig::from_toml_str(&format!("[location]\nenabled = true\n{body}\n")).unwrap();
            assert!(!cfg.location.enabled, "{body}");
            assert_eq!((cfg.location.latitude, cfg.location.longitude), (0.0, 0.0));
            assert!(corr.iter().any(|c| c.field == "location"), "{body}");
        }
        // A wrongly typed value falls back to the section default (disabled) via the lenient loader.
        let (cfg, _) =
            AppConfig::from_toml_str("[location]\nenabled = true\nlatitude = \"north\"\n").unwrap();
        assert!(!cfg.location.enabled);
    }

    #[test]
    fn stars_section_defaults_are_offline_and_round_trip() {
        let d = AppConfig::default();
        assert!(
            !d.stars.online.enabled,
            "online data is off by default (ADR-0014)"
        );
        assert!(d.stars.constellations && d.stars.labels && d.stars.orbits && d.stars.deep_sky);
        let cfg = AppConfig {
            stars: StarsConfig {
                grid: true,
                brightness: 1.7,
                online: StarsOnlineConfig {
                    enabled: true,
                    small_bodies: false,
                    exoplanets: true,
                },
                ..StarsConfig::default()
            },
            ..AppConfig::default()
        };
        let back = AppConfig::from_toml_str(&cfg.to_toml_string().unwrap())
            .unwrap()
            .0;
        assert_eq!(back.stars, cfg.stars);
    }

    #[test]
    fn stars_brightness_is_clamped_and_bad_types_fall_back() {
        let (cfg, corr) = AppConfig::from_toml_str("[stars]\nbrightness = 99.0\n").unwrap();
        assert_eq!(cfg.stars.brightness, 3.0);
        assert!(corr.iter().any(|c| c.field == "stars.brightness"));
        let (cfg, _) = AppConfig::from_toml_str("[stars]\nbrightness = nan\n").unwrap();
        assert!(cfg.stars.brightness.is_finite());
        let (cfg, corr) =
            AppConfig::from_toml_str("[stars]\nbrightness = \"bright\"\nlabels = false\n").unwrap();
        assert_eq!(
            cfg.stars,
            StarsConfig::default(),
            "a wrongly typed section is reset as a whole"
        );
        assert!(!corr.is_empty());
        let (cfg, _) =
            AppConfig::from_toml_str("[stars.online]\nenabled = \"yes please\"\n").unwrap();
        assert!(
            !cfg.stars.online.enabled,
            "garbage never enables the network"
        );
    }

    #[test]
    fn location_name_is_cleaned_and_capped() {
        let long = "X".repeat(500);
        let (cfg, _) = AppConfig::from_toml_str(&format!(
            "[location]\nenabled = true\nlatitude = 1.0\nlongitude = 2.0\nname = \"{long}\"\n"
        ))
        .unwrap();
        assert_eq!(cfg.location.name.chars().count(), MAX_LOCATION_NAME_CHARS);
        let (cfg, _) = AppConfig::from_toml_str(
            "[location]\nenabled = true\nlatitude = 1.0\nlongitude = 2.0\nname = \"A\\u001b[31mB\"\n",
        )
        .unwrap();
        assert!(!cfg.location.name.contains('\u{1b}'));
        assert!(cfg.location.enabled);
    }

    #[test]
    fn hostile_world_zones_are_dropped_and_labels_cleaned() {
        let doc = r#"
[world]
zones = [
  { label = "ok", zone = "Europe/Paris" },
  { label = "evil", zone = "../../etc/passwd" },
  { label = "evil2", zone = "Europe/../Asia" },
  { label = "slash", zone = "/Europe" },
  { label = "ctrl", zone = "Europe/Paris\u0000" },
  { label = "emoji", zone = "Europe/Pa\u00e9ris" },
  { label = "", zone = "Asia/Ho_Chi_Minh" },
  { label = "esc\u001b[31m\nred", zone = "UTC" },
  { label = "empty", zone = "" },
]
"#;
        let (cfg, corr) = AppConfig::from_toml_str(doc).unwrap();
        let zones: Vec<_> = cfg.world.zones.iter().map(|z| z.zone.as_str()).collect();
        assert_eq!(zones, ["Europe/Paris", "Asia/Ho_Chi_Minh", "UTC"]);
        assert_eq!(cfg.world.zones[1].label, "HO CHI MINH");
        assert_eq!(cfg.world.zones[2].label, "esc[31mred");
        assert_eq!(corr.len(), 6, "{corr:?}");
    }

    #[test]
    fn world_list_and_label_lengths_are_capped() {
        let zones: String = (0..100)
            .map(|i| {
                format!(
                    "{{ label = \"{}\", zone = \"UTC\" }},",
                    "L".repeat(500) + &i.to_string()
                )
            })
            .collect();
        let (cfg, _) = AppConfig::from_toml_str(&format!("[world]\nzones = [{zones}]\n")).unwrap();
        assert_eq!(cfg.world.zones.len(), MAX_WORLD_ZONES);
        assert!(
            cfg.world
                .zones
                .iter()
                .all(|z| z.label.chars().count() <= MAX_LABEL_CHARS)
        );
    }

    #[test]
    fn presets_are_clamped_and_capped() {
        let doc = "[timers]\npresets = [{ name = \"a\", seconds = 0 }, { name = \"b\", seconds = 99999999999 }, { name = \"\\u0007\", seconds = 60 }]\n";
        let (cfg, corr) = AppConfig::from_toml_str(doc).unwrap();
        assert_eq!(cfg.timers.presets.len(), 2);
        assert_eq!(cfg.timers.presets[0].seconds, MAX_PRESET_SECS);
        assert_eq!(cfg.timers.presets[1].name, "TIMER");
        assert_eq!(corr.len(), 2, "{corr:?}");
        // negative numbers are a type error for the whole section, which falls back to defaults
        let (cfg, corr) =
            AppConfig::from_toml_str("[timers]\npresets = [{ name = \"x\", seconds = -5 }]\n")
                .unwrap();
        assert_eq!(cfg.timers, TimersConfig::default());
        assert_eq!(corr.len(), 1);
    }

    #[test]
    fn zone_name_shape() {
        for ok in [
            "UTC",
            "Europe/London",
            "America/Argentina/Buenos_Aires",
            "Etc/GMT+5",
            "Asia/Ho_Chi_Minh",
        ] {
            assert!(is_zone_name_shape(ok), "{ok}");
        }
        for bad in [
            "",
            "..",
            "a/../b",
            "/a",
            "a//b",
            "a/",
            "a b",
            "a;b",
            "é",
            &"x".repeat(65),
        ] {
            assert!(!is_zone_name_shape(bad), "{bad:?}");
        }
    }

    #[test]
    fn focus_settings_default_and_clamp() {
        assert_eq!(AppConfig::default().focus.focus_minutes, 25);
        let (cfg, notes) = AppConfig::from_toml_str(
            "[focus]\nfocus_minutes = 0\nshort_break_minutes = 4000000000\nlong_break_minutes = 9999\ncycles_before_long = 1\ndaily_goal = 500\nauto_advance = true\n",
        )
        .unwrap();
        let f = &cfg.focus;
        assert_eq!(
            (f.focus_minutes, f.short_break_minutes, f.long_break_minutes),
            (1, MAX_SHORT_BREAK_MINUTES, MAX_LONG_BREAK_MINUTES)
        );
        assert_eq!((f.cycles_before_long, f.daily_goal), (2, MAX_DAILY_GOAL));
        assert!(f.auto_advance);
        assert!(
            notes
                .iter()
                .filter(|n| n.field.starts_with("focus."))
                .count()
                >= 5
        );
    }

    #[test]
    fn negative_or_wrong_typed_focus_values_fall_back_to_defaults() {
        let (cfg, notes) = AppConfig::from_toml_str("[focus]\nfocus_minutes = -5\n").unwrap();
        assert_eq!(cfg.focus, FocusConfig::default());
        assert!(notes.iter().any(|n| n.field == "focus"));
        let (cfg, _) = AppConfig::from_toml_str("focus = \"nope\"\n").unwrap();
        assert_eq!(cfg.focus, FocusConfig::default());
    }

    #[test]
    fn focus_section_round_trips() {
        let mut cfg = AppConfig::default();
        cfg.focus.focus_minutes = 50;
        cfg.focus.auto_advance = true;
        let text = cfg.to_toml_string().unwrap();
        let (back, notes) = AppConfig::from_toml_str(&text).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back, cfg);
    }

    #[test]
    fn layout_and_ascii_defaults_round_trip() {
        let cfg = AppConfig::default();
        let text = cfg.to_toml_string().unwrap();
        assert!(
            text.contains("[layout]") && text.contains("[ascii]"),
            "{text}"
        );
        let (back, c) = AppConfig::from_toml_str(&text).unwrap();
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(back, cfg);
    }

    #[test]
    fn saved_layout_loads_and_hand_edited_values_are_human_readable() {
        let doc = r#"
            [layout]
            mode = "custom"
            clock = { x = 0.25, y = 0.1, w = 0.5, h = 0.8 }
            [ascii]
            ramp = "blocks"
        "#;
        let (cfg, c) = AppConfig::from_toml_str(doc).unwrap();
        assert!(c.is_empty(), "{c:?}");
        assert_eq!(cfg.layout.mode, crate::LayoutMode::Custom);
        assert_eq!(cfg.layout.clock.x, 0.25);
        assert_eq!(cfg.ascii.ramp, RampChoice::Blocks);
        let text = cfg.to_toml_string().unwrap();
        assert!(text.contains("x = 0.25"), "{text}");
    }

    #[test]
    fn hostile_layout_rectangles_are_clamped_not_trusted() {
        let doc = r#"
            [layout]
            mode = "custom"
            clock = { x = -9.0, y = 1e300, w = 0.0, h = 1e300 }
            telemetry = { x = nan, y = inf, w = -inf, h = nan }
            ascii = { x = 0.95, y = 0.95, w = 0.5, h = 0.5 }
        "#;
        let (cfg, c) = AppConfig::from_toml_str(doc).unwrap();
        for id in crate::PanelId::ALL {
            assert!(
                cfg.layout.rect(id).is_valid(),
                "{id:?}: {:?}",
                cfg.layout.rect(id)
            );
        }
        assert_eq!(
            c.iter().filter(|c| c.field.starts_with("layout.")).count(),
            3,
            "{c:?}"
        );
    }

    #[test]
    fn malformed_layout_or_ascii_sections_reset_only_themselves() {
        let doc = r#"
            [effects]
            grid = 0.3
            [layout]
            mode = "sideways"
            [ascii]
            ramp = 7
        "#;
        let (cfg, c) = AppConfig::from_toml_str(doc).unwrap();
        assert_eq!(cfg.layout, crate::LayoutConfig::default());
        assert_eq!(cfg.ascii, AsciiConfig::default());
        assert_eq!(cfg.effects.grid, 0.3, "other sections survive");
        assert_eq!(c.len(), 2, "{c:?}");
    }

    #[test]
    fn ramp_choice_cycles_and_resolves() {
        let mut r = RampChoice::Theme;
        for _ in 0..RampChoice::ALL.len() {
            r = r.next();
        }
        assert_eq!(r, RampChoice::Theme);
        assert_eq!(RampChoice::Theme.resolve(RampId::Fine), RampId::Fine);
        assert_eq!(RampChoice::Dots.resolve(RampId::Fine), RampId::Dots);
    }
}

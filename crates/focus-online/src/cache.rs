//! On-disk cache of the last successful fetch (`online-cache.toml`, next to `config.toml`), via the generic
//! `TomlStore` (atomic save, size cap, quarantine of corrupt files). Loaded records are re-validated.

use focus_config::{Correction, Document};
use focus_cosmos::solar::Elements;
use focus_cosmos::{MAX_ONLINE_BODIES, OnlineBody};
use serde::{Deserialize, Serialize};

/// A cache older than this is refreshed (one week).
pub const CACHE_TTL_SECS: u64 = 7 * 24 * 3600;

/// One cached record (plain primitives).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedBody {
    /// Name.
    pub name: String,
    /// Semi-major axis, AU.
    pub a: f64,
    /// Eccentricity.
    pub e: f64,
    /// Inclination, deg.
    pub i: f64,
    /// Ascending node, deg.
    pub om: f64,
    /// Argument of perihelion, deg.
    pub w: f64,
    /// Perihelion JD.
    pub tp: f64,
}

/// The cache document.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OnlineCache {
    /// Unix seconds of the fetch (0 = never).
    pub fetched_unix: u64,
    /// Records.
    pub bodies: Vec<CachedBody>,
}

impl OnlineCache {
    /// Builds a cache from fresh data.
    #[must_use]
    pub fn from_bodies(fetched_unix: u64, bodies: &[OnlineBody]) -> Self {
        Self {
            fetched_unix,
            bodies: bodies
                .iter()
                .take(MAX_ONLINE_BODIES)
                .map(|b| CachedBody {
                    name: b.name.clone(),
                    a: b.elements.a_au,
                    e: b.elements.e,
                    i: b.elements.incl_deg,
                    om: b.elements.node_deg,
                    w: b.elements.peri_deg,
                    tp: b.elements.tp_jd,
                })
                .collect(),
        }
    }

    /// The validated bodies (records that fail validation are dropped).
    #[must_use]
    pub fn to_bodies(&self) -> Vec<OnlineBody> {
        self.bodies
            .iter()
            .take(MAX_ONLINE_BODIES)
            .filter_map(|c| {
                let elements = Elements::new(c.a, c.e, c.i, c.om, c.w, c.tp)?;
                let name: String = c
                    .name
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(40)
                    .collect();
                (!name.trim().is_empty()).then(|| OnlineBody {
                    name: name.trim().to_owned(),
                    elements,
                })
            })
            .collect()
    }

    /// Whether a refresh is due (also when the stored time is in the future, e.g. after a clock change).
    #[must_use]
    pub fn is_stale(&self, now_unix: u64) -> bool {
        self.bodies.is_empty()
            || self.fetched_unix > now_unix
            || now_unix - self.fetched_unix > CACHE_TTL_SECS
    }
}

impl Document for OnlineCache {
    const FILE: &'static str = "online-cache.toml";
    const LABEL: &'static str = "Online cache";
    const MAX_BYTES: u64 = 256 * 1024;

    fn parse(text: &str) -> Result<(Self, Vec<Correction>), String> {
        let mut c: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        let mut corr = Vec::new();
        let before = c.bodies.len();
        c.bodies = OnlineCache::from_bodies(c.fetched_unix, &c.to_bodies()).bodies;
        if c.bodies.len() != before {
            corr.push(Correction {
                field: "bodies".to_owned(),
                note: format!(
                    "{} invalid cached record(s) dropped",
                    before - c.bodies.len()
                ),
            });
        }
        Ok((c, corr))
    }

    fn render(&self) -> Result<String, String> {
        toml::to_string(self).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use focus_config::TomlStore;

    fn body(name: &str) -> OnlineBody {
        OnlineBody {
            name: name.to_owned(),
            elements: Elements::new(3.0, 0.5, 10.0, 20.0, 30.0, 2_460_000.0).unwrap(),
        }
    }

    #[test]
    fn round_trips_through_the_atomic_store() {
        let dir = tempfile::tempdir().unwrap();
        let store: TomlStore<OnlineCache> = TomlStore::new(dir.path().to_path_buf()).unwrap();
        let c = OnlineCache::from_bodies(1_000, &[body("A"), body("B")]);
        store.save(&c).unwrap();
        let back = store.load().value;
        assert_eq!(back.to_bodies(), c.to_bodies());
        assert_eq!(back.fetched_unix, 1_000);
    }

    #[test]
    fn invalid_records_are_dropped_on_load() {
        let t = "fetched_unix = 5\n[[bodies]]\nname='bad'\na=-1.0\ne=0.5\ni=1.0\nom=1.0\nw=1.0\ntp=2460000.0\n\
                 [[bodies]]\nname='ok'\na=2.0\ne=0.5\ni=1.0\nom=1.0\nw=1.0\ntp=2460000.0\n";
        let (c, corr) = OnlineCache::parse(t).unwrap();
        assert_eq!(c.bodies.len(), 1);
        assert_eq!(corr.len(), 1);
    }

    #[test]
    fn staleness_rules() {
        let c = OnlineCache::from_bodies(1_000, &[body("A")]);
        assert!(!c.is_stale(1_000 + 60));
        assert!(c.is_stale(1_000 + CACHE_TTL_SECS + 1));
        assert!(c.is_stale(500), "a cache from the future is refreshed");
        assert!(OnlineCache::default().is_stale(1_000));
    }
}

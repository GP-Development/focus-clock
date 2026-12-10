//! [`Cosmos`]: the loaded universe — catalogue, solar system, point clouds, and a searchable registry of named objects.

use glam::DVec3;

use crate::cloud::{
    CLUSTERS, LOCAL_GROUP, LayerId, PointCloud, belt_cloud, local_group_cloud, milky_way_cloud,
    star_abs_mag, star_cloud, star_world_pos, web_cloud,
};
use crate::coords::{LY_PER_PC, SUN_GC_PC, galactic_centre_dir, radec_to_vec, vec_to_radec};
use crate::data::{Catalog, DataError, DsoKind};
use crate::solar::{Provenance, SolarSystem};

/// Distance used when flying to an object that only has a direction (deep-sky objects).
const DIRECTION_ONLY_PC: f64 = 1.0e4;

/// A reference to any pickable object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectRef {
    /// Index into [`SolarSystem::bodies`].
    Body(usize),
    /// Index into the star catalogue.
    Star(u32),
    /// Index into the deep-sky list.
    Dso(u32),
    /// Index into [`LOCAL_GROUP`], or `LOCAL_GROUP.len()` for the Milky Way.
    Galaxy(u32),
    /// Index into [`CLUSTERS`].
    Cluster(u32),
}

/// A searchable name.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Display name.
    pub name: String,
    /// Class label (`PLANET`, `STAR`, …).
    pub class: &'static str,
    /// What it points at.
    pub object: ObjectRef,
    lower: String,
}

/// The info-card data for an object.
#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    /// Display name.
    pub name: String,
    /// Class label.
    pub class: &'static str,
    /// Where the data comes from.
    pub provenance: Provenance,
    /// Distance from the Sun, parsecs, if known.
    pub dist_pc: Option<f64>,
    /// Apparent magnitude as seen from the Sun, if known.
    pub mag: Option<f64>,
    /// Right ascension / declination of the direction from the Sun, degrees.
    pub radec: (f64, f64),
    /// One extra line (spectral class, size, caveat…).
    pub note: Option<String>,
}

/// The universe.
#[derive(Debug, Clone)]
pub struct Cosmos {
    /// Embedded catalogue.
    pub catalog: Catalog,
    /// Bodies and orbits.
    pub solar: SolarSystem,
    /// GPU point clouds in draw order.
    pub clouds: Vec<PointCloud>,
    /// World position of each catalogue star, parsecs.
    pub star_pos: Vec<DVec3>,
    entries: Vec<Entry>,
}

const SPECTRAL: &str = "OBAFGKM?";

impl Cosmos {
    /// Loads the embedded catalogue and generates the procedural layers.
    pub fn load() -> Result<Self, DataError> {
        Ok(Self::new(Catalog::embedded()?))
    }

    /// Builds the universe from a catalogue.
    #[must_use]
    pub fn new(catalog: Catalog) -> Self {
        let solar = SolarSystem::new();
        let clouds = vec![
            belt_cloud(0xB317),
            star_cloud(&catalog),
            milky_way_cloud(0x6A1A, 90_000),
            local_group_cloud(),
            web_cloud(0x000C_0530, 36_000),
        ];
        let star_pos = catalog.stars.iter().map(star_world_pos).collect();
        let mut c = Self {
            catalog,
            solar,
            clouds,
            star_pos,
            entries: Vec::new(),
        };
        c.rebuild_registry();
        c
    }

    /// The cloud for a layer.
    #[must_use]
    pub fn cloud(&self, id: LayerId) -> Option<&PointCloud> {
        self.clouds.iter().find(|c| c.id == id)
    }

    /// Replaces the online small bodies and rebuilds the search registry. Returns how many were added.
    pub fn set_online_bodies(&mut self, online: &[crate::solar::OnlineBody]) -> usize {
        let n = self.solar.set_online_bodies(online);
        self.rebuild_registry();
        n
    }

    fn rebuild_registry(&mut self) {
        let mut e = Vec::new();
        let mut push = |name: &str, class: &'static str, object: ObjectRef| {
            e.push(Entry {
                name: name.to_owned(),
                class,
                object,
                lower: name.to_lowercase(),
            });
        };
        for (i, b) in self.solar.bodies().iter().enumerate() {
            push(&b.name, b.kind.label(), ObjectRef::Body(i));
        }
        for (i, n) in &self.catalog.star_names {
            push(n, "STAR", ObjectRef::Star(*i));
        }
        for (i, d) in self.catalog.dsos.iter().enumerate() {
            push(&d.label, d.kind.label(), ObjectRef::Dso(i as u32));
        }
        for (i, g) in LOCAL_GROUP.iter().enumerate() {
            push(g.name, "GALAXY", ObjectRef::Galaxy(i as u32));
        }
        push(
            "Milky Way",
            "GALAXY",
            ObjectRef::Galaxy(LOCAL_GROUP.len() as u32),
        );
        for (i, c) in CLUSTERS.iter().enumerate() {
            push(c.name, "GALAXY CLUSTER", ObjectRef::Cluster(i as u32));
        }
        self.entries = e;
    }

    /// Searches names (case-insensitive): prefixes first, then substrings; shorter names first. At most `limit`.
    #[must_use]
    pub fn search(&self, query: &str, limit: usize) -> Vec<&Entry> {
        let q = query.trim().to_lowercase();
        if q.is_empty() || limit == 0 || q.len() > 64 {
            return Vec::new();
        }
        let mut hits: Vec<(u8, usize, &Entry)> = self
            .entries
            .iter()
            .filter_map(|e| {
                if e.lower.starts_with(&q) {
                    Some((0, e.name.len(), e))
                } else if e.lower.split(' ').any(|w| w.starts_with(&q)) {
                    Some((1, e.name.len(), e))
                } else if e.lower.contains(&q) {
                    Some((2, e.name.len(), e))
                } else {
                    None
                }
            })
            .collect();
        hits.sort_by(|a, b| (a.0, a.1, &a.2.name).cmp(&(b.0, b.1, &b.2.name)));
        hits.into_iter().take(limit).map(|h| h.2).collect()
    }

    /// World position of an object. `body_positions` must come from [`SolarSystem::positions`] for the frame's time.
    #[must_use]
    pub fn position(&self, r: ObjectRef, body_positions: &[DVec3]) -> DVec3 {
        match r {
            ObjectRef::Body(i) => body_positions.get(i).copied().unwrap_or(DVec3::ZERO),
            ObjectRef::Star(i) => self
                .star_pos
                .get(i as usize)
                .copied()
                .unwrap_or(DVec3::ZERO),
            ObjectRef::Dso(i) => self.catalog.dsos.get(i as usize).map_or(DVec3::ZERO, |d| {
                radec_to_vec(f64::from(d.ra_deg), f64::from(d.dec_deg)) * DIRECTION_ONLY_PC
            }),
            ObjectRef::Galaxy(i) => match LOCAL_GROUP.get(i as usize) {
                Some(g) => radec_to_vec(g.ra_deg, g.dec_deg) * g.dist_kpc * 1_000.0,
                None => galactic_centre_dir() * SUN_GC_PC,
            },
            ObjectRef::Cluster(i) => CLUSTERS.get(i as usize).map_or(DVec3::ZERO, |c| {
                radec_to_vec(c.ra_deg, c.dec_deg) * c.dist_mpc * 1.0e6
            }),
        }
    }

    /// A comfortable viewing distance when flying to an object, parsecs.
    #[must_use]
    pub fn viewing_distance(&self, r: ObjectRef) -> f64 {
        match r {
            ObjectRef::Body(i) => {
                let b = &self.solar.bodies()[i.min(self.solar.bodies().len() - 1)];
                // Frame the body at ~ 60 radii (moons: a bit closer in).
                (b.radius_km * 60.0 / crate::coords::KM_PER_PC).max(1.0e-10)
            }
            ObjectRef::Star(_) => 2.0,
            ObjectRef::Dso(_) => DIRECTION_ONLY_PC * 0.5,
            ObjectRef::Galaxy(i) => LOCAL_GROUP
                .get(i as usize)
                .map_or(40_000.0, |g| g.radius_kpc * 1_000.0 * 6.0),
            ObjectRef::Cluster(i) => CLUSTERS
                .get(i as usize)
                .map_or(1.0e7, |c| c.radius_mpc * 1.0e6 * 5.0),
        }
    }

    /// Info-card data for an object (`body_positions` as for [`Self::position`]).
    #[must_use]
    pub fn info(&self, r: ObjectRef, body_positions: &[DVec3]) -> Info {
        let pos = self.position(r, body_positions);
        let radec = vec_to_radec(pos);
        let dist = pos.length();
        match r {
            ObjectRef::Body(i) => {
                let b = &self.solar.bodies()[i.min(self.solar.bodies().len() - 1)];
                Info {
                    name: b.name.clone(),
                    class: b.kind.label(),
                    provenance: b.provenance,
                    dist_pc: Some(dist),
                    mag: None,
                    radec,
                    note: Some(format!("MEAN RADIUS {:.0} KM", b.radius_km)),
                }
            }
            ObjectRef::Star(i) => {
                let s = self.catalog.stars.get(i as usize);
                let name = self
                    .catalog
                    .star_names
                    .iter()
                    .find(|(k, _)| *k == i)
                    .map(|(_, n)| n.clone());
                Info {
                    name: name.unwrap_or_else(|| "UNNAMED STAR".to_owned()),
                    class: "STAR",
                    provenance: Provenance::Catalogue,
                    dist_pc: s.filter(|s| s.has_distance()).map(|s| f64::from(s.dist_pc)),
                    mag: s.map(|s| f64::from(s.mag)),
                    radec,
                    note: s.map(|s| {
                        let sp = SPECTRAL.chars().nth(usize::from(s.spect)).unwrap_or('?');
                        if s.has_distance() {
                            format!("SPECTRAL CLASS {sp} · ABS MAG {:+.1}", star_abs_mag(s))
                        } else {
                            format!(
                                "SPECTRAL CLASS {sp} · NO CATALOGUE DISTANCE — DRAWN AT {:.0} PC",
                                crate::cloud::UNKNOWN_DISTANCE_PC
                            )
                        }
                    }),
                }
            }
            ObjectRef::Dso(i) => {
                let d = self.catalog.dsos.get(i as usize);
                Info {
                    name: d.map_or_else(String::new, |d| d.label.clone()),
                    class: d.map_or("DEEP-SKY OBJECT", |d| d.kind.label()),
                    provenance: Provenance::Catalogue,
                    dist_pc: None,
                    mag: d.map(|d| f64::from(d.mag)),
                    radec,
                    note: d.map(|d| {
                        let extra = if d.kind == DsoKind::Galaxy {
                            " · DISTANCE NOT IN THIS CATALOGUE"
                        } else {
                            " · DIRECTION ONLY"
                        };
                        format!("SIZE {:.1}′{extra}", d.size_arcmin)
                    }),
                }
            }
            ObjectRef::Galaxy(i) => {
                let g = LOCAL_GROUP.get(i as usize);
                Info {
                    name: g.map_or("Milky Way", |g| g.name).to_owned(),
                    class: "GALAXY",
                    provenance: if g.is_some() {
                        Provenance::Approximate
                    } else {
                        Provenance::Procedural
                    },
                    dist_pc: Some(dist),
                    mag: None,
                    radec,
                    note: Some(match g {
                        Some(g) => format!(
                            "{:.0} KLY AWAY · ROUGH LITERATURE DISTANCE (±10 %)",
                            g.dist_kpc * LY_PER_PC
                        ),
                        None => "OUR GALAXY: THE DRAWN DISC IS A SCHEMATIC MODEL, NOT A STAR MAP"
                            .to_owned(),
                    }),
                }
            }
            ObjectRef::Cluster(i) => {
                let c = CLUSTERS.get(i as usize);
                Info {
                    name: c.map_or("", |c| c.name).to_owned(),
                    class: "GALAXY CLUSTER",
                    provenance: Provenance::Approximate,
                    dist_pc: Some(dist),
                    mag: None,
                    radec,
                    note: c.map(|c| {
                        format!(
                            "{:.0} MLY AWAY · ROUGH LITERATURE DISTANCE",
                            c.dist_mpc * 1.0e6 * LY_PER_PC / 1.0e6
                        )
                    }),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cosmos() -> Cosmos {
        Cosmos::load().expect("embedded data loads")
    }

    #[test]
    fn loads_with_every_layer_present_once() {
        let c = cosmos();
        for id in LayerId::ALL {
            assert_eq!(c.clouds.iter().filter(|k| k.id == id).count(), 1, "{id:?}");
        }
        assert_eq!(c.star_pos.len(), c.catalog.stars.len());
        let total: usize = c.clouds.iter().map(|k| k.points.len()).sum();
        assert!(total > 150_000, "{total}");
    }

    #[test]
    fn search_finds_planets_stars_and_messier_objects() {
        let c = cosmos();
        let first = |q: &str| c.search(q, 5).first().map(|e| e.name.clone());
        assert_eq!(first("mars").as_deref(), Some("Mars"));
        assert_eq!(first("SIRIUS").as_deref(), Some("Sirius"));
        assert!(first("andromeda").is_some());
        assert!(first("m 31").is_some_and(|n| n.starts_with("M 31")));
        assert_eq!(first("virgo cl").as_deref(), Some("Virgo Cluster"));
        assert!(first("jupiter").is_some());
        assert!(c.search("", 5).is_empty());
        assert!(c.search("zzzzqqq", 5).is_empty());
        assert!(
            c.search(&"x".repeat(500), 5).is_empty(),
            "overlong queries are rejected, not scanned"
        );
        assert!(c.search("a", 3).len() <= 3);
    }

    #[test]
    fn prefix_matches_rank_ahead_of_substring_matches() {
        let c = cosmos();
        let r = c.search("ar", 40);
        let rank = |n: &str| {
            let l = n.to_lowercase();
            if l.starts_with("ar") {
                0
            } else if l.split(' ').any(|w| w.starts_with("ar")) {
                1
            } else {
                2
            }
        };
        let ranks: Vec<u8> = r.iter().map(|e| rank(&e.name)).collect();
        assert!(ranks.windows(2).all(|w| w[0] <= w[1]), "{ranks:?}");
    }

    #[test]
    fn positions_are_sensible_distances() {
        let c = cosmos();
        let pos = c.solar.positions(2_460_000.5);
        let by = |q: &str| c.search(q, 1)[0].object;
        let au = |v: DVec3| v.length() / crate::coords::AU_PC;
        assert!((au(c.position(by("jupiter"), &pos)) - 5.2).abs() < 0.4);
        let sirius = c.position(by("sirius"), &pos).length();
        assert!((sirius - 2.64).abs() < 0.1);
        let m31 = c.position(by("andromeda galaxy"), &pos).length();
        assert!((m31 / 1000.0 - 778.0).abs() < 1.0);
        let mw = c
            .position(ObjectRef::Galaxy(LOCAL_GROUP.len() as u32), &pos)
            .length();
        assert!((mw - SUN_GC_PC).abs() < 1.0);
        assert_eq!(
            c.position(ObjectRef::Star(u32::MAX), &pos),
            DVec3::ZERO,
            "bad refs are total"
        );
        assert_eq!(c.position(ObjectRef::Body(9999), &[]), DVec3::ZERO);
    }

    #[test]
    fn info_cards_carry_provenance_honestly() {
        let c = cosmos();
        let pos = c.solar.positions(2_460_000.5);
        let by = |q: &str| c.search(q, 1)[0].object;
        assert_eq!(c.info(by("mars"), &pos).provenance, Provenance::Computed);
        assert_eq!(c.info(by("io"), &pos).provenance, Provenance::Schematic);
        assert_eq!(
            c.info(by("pluto"), &pos).provenance,
            Provenance::Approximate
        );
        assert_eq!(c.info(by("sirius"), &pos).provenance, Provenance::Catalogue);
        assert_eq!(
            c.info(ObjectRef::Galaxy(LOCAL_GROUP.len() as u32), &pos)
                .provenance,
            Provenance::Procedural
        );
        let m31 = c.info(by("m 31"), &pos);
        assert!(m31.dist_pc.is_none() && m31.note.is_some_and(|n| n.contains("DISTANCE NOT")));
        // Out-of-range references degrade to an empty card instead of panicking.
        let _ = c.info(ObjectRef::Star(u32::MAX), &pos);
        let _ = c.info(ObjectRef::Dso(u32::MAX), &pos);
        let _ = c.info(ObjectRef::Cluster(u32::MAX), &pos);
    }

    #[test]
    fn viewing_distances_are_positive_and_finite() {
        let c = cosmos();
        for e in c.search("a", 50) {
            let d = c.viewing_distance(e.object);
            assert!(d.is_finite() && d > 0.0, "{}", e.name);
        }
    }
}

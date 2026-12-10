//! # focus-cosmos
//!
//! The universe model behind the STARS page (M8, ADR-0013): embedded catalogues, solar-system ephemerides,
//! procedural/curated layers for the larger scales, cameras and a time-travel clock. Pure `f64` maths and data —
//! **no GUI, GPU, file or network access, no `unsafe`** — so it is deterministic and unit-tested.
//!
//! Frame: Sun-centred, J2000 equatorial axes, parsecs ([`coords`]). Data honesty: every object carries a
//! [`solar::Provenance`] shown on its info card.

pub mod camera;
pub mod cloud;
pub mod coords;
pub mod data;
pub mod scene;
pub mod sim;
pub mod solar;
pub mod world;

pub use camera::{Orbit, Scale, Screen, Sky, UpFrame, View, format_length};
pub use cloud::{LayerId, Point, PointCloud, PointMode};
pub use coords::Horizon;
pub use data::{Catalog, Constellation, DataError, Dso, DsoKind, Star};
pub use scene::{ViewScale, layer_alpha, star_mag_limit};
pub use sim::{SimClock, format_utc};
pub use solar::{BodyDef, BodyKind, MAX_ONLINE_BODIES, OnlineBody, Provenance, SolarSystem};
pub use world::{Cosmos, Entry, Info, ObjectRef};

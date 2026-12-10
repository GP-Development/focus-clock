//! # focus-ascii
//!
//! The ASCII/Unicode art engine (ADR-0004). Pure CPU, deterministic, **no UI and no GPU**: it produces
//! [`Grid`]s of [`Cell`]s that `focus-ui` paints.
//!
//! * [`ramp`]: luminance → character ramps and density controls.
//! * [`grid`]: the cell grid.
//! * [`boxdraw`]: box drawing and 1/8-cell progress bars.
//! * [`banner`]: embedded static compositions.
//! * [`orbit`]: the procedural animated orbit scene.
//! * [`moon`]: a phase-correct moon disc.

pub mod banner;
pub mod boxdraw;
pub mod grid;
pub mod moon;
pub mod orbit;
pub mod ramp;

pub use boxdraw::{Bar, BoxStyle, draw_box, progress_bar};
pub use grid::{Cell, Grid};
pub use moon::moon_disc;
pub use orbit::{OrbitParams, OrbitScene};
pub use ramp::{Density, Ramp};

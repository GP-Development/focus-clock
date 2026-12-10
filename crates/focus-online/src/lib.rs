//! Optional online data layer (M8, ADR-0014).
//!
//! Security design (see `docs/SECURITY.md` §6, M8):
//! * This crate is linked into the app **only** with the app's `online` cargo feature, and the code that can open a
//!   socket additionally needs this crate's `net` feature. Default builds contain no networking code.
//! * [`policy`] is the single gate: HTTPS only, exact host allow-list, no userinfo / port / fragment, no control
//!   characters. The fetcher refuses every URL that does not pass it and follows **no** redirects.
//! * Response size, record count, timeouts and the on-disk cache are all capped; every record is validated
//!   (`Elements::new`) before it can reach the solver, and names are sanitised again on use.
//! * Nothing is ever sent except a fixed GET query: no identifiers, no location, no configuration.

pub mod cache;
pub mod policy;
pub mod sbdb;

#[cfg(feature = "net")]
pub mod fetch;

pub use cache::{CACHE_TTL_SECS, OnlineCache};
pub use focus_cosmos::OnlineBody;

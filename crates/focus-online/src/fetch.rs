//! The network layer (`net` feature). Everything that touches a socket is in this file.
//!
//! Hardening: URL must pass [`crate::policy::check_url`]; HTTPS only; **no redirects**; global timeout; body read
//! capped at [`MAX_BODY_BYTES`]; fixed generic User-Agent (no version, no identifiers); the request carries no
//! cookies, credentials, location or configuration. Runs on its own thread so the UI never blocks.

use crate::cache::OnlineCache;
use crate::policy::{MAX_BODY_BYTES, TIMEOUT_SECS, check_url};
use crate::sbdb;
use focus_config::TomlStore;
use focus_cosmos::OnlineBody;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// Downloads and parses one allow-listed URL.
///
/// # Errors
/// A short message on policy refusal, transport/HTTP failure, oversize body or unparsable content.
pub fn get_text(url: &str) -> Result<String, String> {
    check_url(url).map_err(|e| e.to_string())?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(TIMEOUT_SECS)))
        .max_redirects(0)
        .https_only(true)
        .user_agent("focus-clock")
        .build()
        .into();
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    resp.body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_string()
        .map_err(|e| e.to_string())
}

/// Fetches the small-body list now.
///
/// # Errors
/// See [`get_text`] and [`sbdb::parse`].
pub fn fetch_small_bodies() -> Result<Vec<OnlineBody>, String> {
    let url = sbdb::url().map_err(|e| e.to_string())?;
    sbdb::parse(&get_text(url)?)
}

/// What the worker reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// Bodies (from the cache or a fresh fetch).
    Bodies(Vec<OnlineBody>),
    /// A fetch failed (message for the log; the cache, if any, stays in use).
    Failed(String),
}

/// Starts the background refresh: reports cached data at once, then fetches if the cache is stale and saves the
/// result. `dir` must be the absolute config directory.
#[must_use]
pub fn spawn_refresh(dir: PathBuf, now_unix: u64) -> Receiver<Update> {
    let (tx, rx) = channel();
    let spawned = std::thread::Builder::new()
        .name("focus-online".to_owned())
        .spawn(move || {
            let store: Option<TomlStore<OnlineCache>> = TomlStore::new(dir).ok();
            let cache = store.as_ref().map(|s| s.load().value).unwrap_or_default();
            let cached = cache.to_bodies();
            if !cached.is_empty() && tx.send(Update::Bodies(cached)).is_err() {
                return;
            }
            if !cache.is_stale(now_unix) {
                return;
            }
            match fetch_small_bodies() {
                Ok(b) if !b.is_empty() => {
                    if let Some(s) = &store {
                        let _ = s.save(&OnlineCache::from_bodies(now_unix, &b));
                    }
                    let _ = tx.send(Update::Bodies(b));
                }
                Ok(_) => {
                    let _ = tx.send(Update::Failed(
                        "the server returned no usable records".into(),
                    ));
                }
                Err(e) => {
                    let _ = tx.send(Update::Failed(e));
                }
            }
        });
    if let Err(e) = spawned {
        // Thread creation failed: report through a fresh channel so the caller sees a clean failure.
        let (tx2, rx2) = channel();
        let _ = tx2.send(Update::Failed(e.to_string()));
        return rx2;
    }
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_non_allow_listed_urls_without_touching_the_network() {
        for u in [
            "http://ssd-api.jpl.nasa.gov/x",
            "https://example.com/",
            "https://ssd-api.jpl.nasa.gov@example.com/",
        ] {
            assert!(get_text(u).is_err());
        }
    }
}

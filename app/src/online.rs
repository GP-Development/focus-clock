//! Glue for the optional online layer (ADR-0014).
//!
//! * Without the `online` cargo feature this is an inert stub: no networking code is compiled in at all.
//! * With it, the worker only starts when `[stars.online] enabled = true` (default `false`); it is read once at
//!   start-up, so toggling the setting takes effect on the next launch.

use focus_cosmos::OnlineBody;
use std::path::Path;

#[cfg(feature = "online")]
pub struct Online {
    rx: Option<std::sync::mpsc::Receiver<focus_online::fetch::Update>>,
}

#[cfg(not(feature = "online"))]
pub struct Online;

#[cfg(feature = "online")]
impl Online {
    /// Starts the background refresh if `enabled` and a config directory exists.
    pub fn start(enabled: bool, dir: Option<&Path>) -> Self {
        let rx = match (enabled, dir) {
            (true, Some(d)) => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                tracing::info!("online data enabled: contacting the allow-listed JPL host only");
                Some(focus_online::fetch::spawn_refresh(d.to_path_buf(), now))
            }
            (true, None) => {
                tracing::warn!(
                    "online data enabled but there is no config directory for the cache"
                );
                None
            }
            _ => None,
        };
        Self { rx }
    }

    /// New bodies delivered by the worker since the last call, if any.
    pub fn poll(&mut self) -> Option<Vec<OnlineBody>> {
        let rx = self.rx.as_ref()?;
        let mut latest = None;
        loop {
            match rx.try_recv() {
                Ok(focus_online::fetch::Update::Bodies(b)) => latest = Some(b),
                Ok(focus_online::fetch::Update::Failed(e)) => {
                    tracing::warn!("online fetch failed: {e}");
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.rx = None;
                    break;
                }
            }
        }
        latest
    }
}

#[cfg(not(feature = "online"))]
impl Online {
    pub fn start(enabled: bool, _dir: Option<&Path>) -> Self {
        if enabled {
            tracing::warn!(
                "[stars.online] is enabled but this build has no networking code (build with --features online)"
            );
        }
        Self
    }

    pub fn poll(&mut self) -> Option<Vec<OnlineBody>> {
        None
    }
}

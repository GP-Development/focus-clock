//! Repaint scheduling: decides *when the next frame is needed* from the performance profile and what is animating.
//!
//! This is pure logic (no egui, no clock reads) so it is unit-tested. Principle (ARCHITECTURE.md §6): clock update
//! frequency is separate from animation frequency. When nothing animates the app wakes once per displayed second
//! (or minute); when something animates it wakes at the profile's frame rate, or earlier if a clock digit changes sooner.

use std::time::Duration;

use focus_config::PerformanceProfile;

/// Animation rate of the Ambient profile.
pub const AMBIENT_FPS: f64 = 15.0;
/// Animation rate of the Standard profile (and Dynamic while interacting).
pub const STANDARD_FPS: f64 = 60.0;
/// Animation rate of the High-refresh profile (real rate is capped by display vsync).
pub const HIGH_REFRESH_FPS: f64 = 120.0;
/// How long after the last input event Dynamic keeps the interactive rate.
pub const INTERACTIVE_WINDOW_S: f64 = 5.0;
/// Never schedule a wake-up sooner than this (avoids a zero-delay busy loop).
const MIN_DELAY: Duration = Duration::from_millis(1);

/// Everything the policy needs.
#[derive(Debug, Clone, Copy)]
pub struct PolicyInputs {
    /// Selected performance profile.
    pub profile: PerformanceProfile,
    /// Something on screen animates continuously (shader or ASCII scene).
    pub animating: bool,
    /// Milliseconds are displayed, which needs continuous frames.
    pub show_millis: bool,
    /// The user interacted recently, or an overlay is open.
    pub interactive: bool,
    /// Time until the displayed clock digits next change.
    pub until_next_tick: Duration,
    /// Upper bound imposed by the [`Governor`] (only applies to Dynamic).
    pub cap_fps: f64,
}

/// The scheduling decision for the next frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepaintPlan {
    /// How long to wait before requesting the next repaint.
    pub delay: Duration,
    /// Frame rate being aimed for (0 when idle between clock ticks).
    pub target_fps: f64,
    /// Whether shaders run at full quality.
    pub full_quality: bool,
    /// Whether the plan is continuous animation (as opposed to waiting for the next clock tick).
    pub continuous: bool,
}

/// Computes the plan. See `docs/PERFORMANCE.md` §2 for the profile table.
#[must_use]
pub fn plan(i: &PolicyInputs) -> RepaintPlan {
    let base = match i.profile {
        PerformanceProfile::Ambient => AMBIENT_FPS,
        PerformanceProfile::Standard => STANDARD_FPS,
        PerformanceProfile::HighRefresh => HIGH_REFRESH_FPS,
        PerformanceProfile::Dynamic => {
            if i.interactive {
                STANDARD_FPS
            } else {
                AMBIENT_FPS
            }
        }
    };
    let fps = if i.profile == PerformanceProfile::Dynamic {
        base.min(i.cap_fps.max(1.0))
    } else {
        base
    };
    let continuous = i.animating || i.show_millis;
    let delay = if continuous {
        Duration::from_secs_f64(1.0 / fps).min(i.until_next_tick)
    } else {
        i.until_next_tick
    };
    RepaintPlan {
        delay: delay.max(MIN_DELAY),
        target_fps: if continuous { fps } else { 0.0 },
        // Dynamic keeps full quality so the picture never "pops" when the frame rate changes.
        full_quality: i.profile != PerformanceProfile::Ambient,
        continuous,
    }
}

/// Time-based exponential moving average (frame-rate independent).
#[derive(Debug, Clone, Copy, Default)]
pub struct Ema {
    value: Option<f64>,
}

impl Ema {
    /// Time constant in seconds.
    const TAU_S: f64 = 0.5;

    /// Feeds one sample of `dt` seconds; returns the smoothed value.
    pub fn update(&mut self, sample: f64, dt: f64) -> f64 {
        let next = match self.value {
            None => sample,
            Some(prev) => {
                let alpha = 1.0 - (-dt.max(0.0) / Self::TAU_S).exp();
                prev + (sample - prev) * alpha
            }
        };
        self.value = Some(next);
        next
    }

    /// The current value, if any sample has been seen.
    #[must_use]
    pub fn get(&self) -> Option<f64> {
        self.value
    }
}

/// Frame-rate caps the Dynamic profile can step through.
const CAPS: [f64; 3] = [60.0, 30.0, 15.0];
/// Settling time after the requested rate changes, during which measurements are ignored.
const GRACE_S: f64 = 1.5;
/// Minimum time between step-downs.
const STEP_DOWN_INTERVAL_S: f64 = 2.0;
/// Headroom must persist this long before stepping back up.
const RECOVER_AFTER_S: f64 = 10.0;

/// Lowers the Dynamic frame-rate cap when frames are missed and raises it again after sustained headroom.
///
/// "Missed" means the measured frame interval exceeds 1.5× the requested interval. (Presentation is vsync-paced, so a
/// healthy frame interval equals the requested one; a longer one means the machine could not keep up.)
#[derive(Debug, Clone)]
pub struct Governor {
    level: usize,
    last_change_s: f64,
    headroom_since_s: Option<f64>,
    last_requested_fps: f64,
    grace_until_s: f64,
}

impl Default for Governor {
    fn default() -> Self {
        Self {
            level: 0,
            last_change_s: f64::NEG_INFINITY,
            headroom_since_s: None,
            last_requested_fps: 0.0,
            grace_until_s: 0.0,
        }
    }
}

impl Governor {
    /// The current cap in frames per second.
    #[must_use]
    pub fn cap_fps(&self) -> f64 {
        CAPS[self.level]
    }

    /// Records one observation. `now_s` is monotonic seconds; `measured_interval_s` the smoothed frame interval;
    /// `requested_fps` the rate the last plan asked for (only meaningful during continuous animation).
    pub fn observe(&mut self, now_s: f64, measured_interval_s: f64, requested_fps: f64) {
        if (requested_fps - self.last_requested_fps).abs() > f64::EPSILON {
            self.last_requested_fps = requested_fps;
            self.grace_until_s = now_s + GRACE_S;
            self.headroom_since_s = None;
        }
        if now_s < self.grace_until_s || requested_fps <= 0.0 {
            return;
        }
        let requested_interval = 1.0 / requested_fps;
        if measured_interval_s > requested_interval * 1.5 {
            self.headroom_since_s = None;
            if self.level + 1 < CAPS.len() && now_s - self.last_change_s >= STEP_DOWN_INTERVAL_S {
                self.level += 1;
                self.last_change_s = now_s;
                tracing::info!(
                    cap_fps = self.cap_fps(),
                    "frames missed: lowering dynamic frame-rate cap"
                );
            }
        } else if self.level > 0 {
            let since = *self.headroom_since_s.get_or_insert(now_s);
            if now_s - since >= RECOVER_AFTER_S {
                self.level -= 1;
                self.last_change_s = now_s;
                self.headroom_since_s = None;
                tracing::info!(
                    cap_fps = self.cap_fps(),
                    "headroom: raising dynamic frame-rate cap"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(profile: PerformanceProfile) -> PolicyInputs {
        PolicyInputs {
            profile,
            animating: true,
            show_millis: false,
            interactive: false,
            until_next_tick: Duration::from_millis(800),
            cap_fps: 60.0,
        }
    }

    fn fps_of(p: &RepaintPlan) -> f64 {
        1.0 / p.delay.as_secs_f64()
    }

    #[test]
    fn profile_frame_rates() {
        let amb = plan(&inputs(PerformanceProfile::Ambient));
        assert!((fps_of(&amb) - 15.0).abs() < 0.1);
        assert!(!amb.full_quality);
        let std = plan(&inputs(PerformanceProfile::Standard));
        assert!((fps_of(&std) - 60.0).abs() < 0.1);
        assert!(std.full_quality);
        let hi = plan(&inputs(PerformanceProfile::HighRefresh));
        assert!((fps_of(&hi) - 120.0).abs() < 0.2);
    }

    #[test]
    fn dynamic_follows_interaction_and_keeps_quality() {
        let mut i = inputs(PerformanceProfile::Dynamic);
        let idle = plan(&i);
        assert!((fps_of(&idle) - 15.0).abs() < 0.1);
        assert!(idle.full_quality, "no visual pop when the rate changes");
        i.interactive = true;
        assert!((fps_of(&plan(&i)) - 60.0).abs() < 0.1);
        i.cap_fps = 30.0;
        assert!((fps_of(&plan(&i)) - 30.0).abs() < 0.1);
    }

    #[test]
    fn cap_only_affects_dynamic() {
        let mut i = inputs(PerformanceProfile::Standard);
        i.cap_fps = 15.0;
        assert!((fps_of(&plan(&i)) - 60.0).abs() < 0.1);
    }

    #[test]
    fn static_display_sleeps_until_the_next_clock_tick() {
        for profile in PerformanceProfile::ALL {
            let mut i = inputs(profile);
            i.animating = false;
            let p = plan(&i);
            assert_eq!(p.delay, Duration::from_millis(800), "{profile:?}");
            assert!(!p.continuous);
            assert_eq!(p.target_fps, 0.0);
        }
    }

    #[test]
    fn imminent_clock_tick_wins_over_frame_interval() {
        let mut i = inputs(PerformanceProfile::Ambient);
        i.until_next_tick = Duration::from_millis(10);
        assert_eq!(plan(&i).delay, Duration::from_millis(10));
    }

    #[test]
    fn milliseconds_force_continuous_frames() {
        let mut i = inputs(PerformanceProfile::Standard);
        i.animating = false;
        i.show_millis = true;
        let p = plan(&i);
        assert!(p.continuous);
        assert!((fps_of(&p) - 60.0).abs() < 0.1);
    }

    #[test]
    fn delay_is_never_zero() {
        let mut i = inputs(PerformanceProfile::Standard);
        i.until_next_tick = Duration::ZERO;
        assert_eq!(plan(&i).delay, MIN_DELAY);
    }

    #[test]
    fn ema_converges_and_is_time_based() {
        let mut e = Ema::default();
        assert_eq!(e.update(10.0, 0.016), 10.0);
        let mut v = 10.0;
        for _ in 0..400 {
            v = e.update(20.0, 0.016);
        }
        assert!((v - 20.0).abs() < 0.01);
        // One long step moves it further than one short step.
        let (mut a, mut b) = (Ema::default(), Ema::default());
        a.update(0.0, 0.01);
        b.update(0.0, 0.01);
        assert!(b.update(1.0, 1.0) > a.update(1.0, 0.01));
        assert!(Ema::default().get().is_none());
    }

    #[test]
    fn governor_steps_down_only_after_grace_and_sustained_misses() {
        let mut g = Governor::default();
        assert_eq!(g.cap_fps(), 60.0);
        // Slow frames (interval 50 ms at a requested 60 fps) during the grace period: ignored.
        g.observe(0.0, 0.05, 60.0);
        g.observe(1.0, 0.05, 60.0);
        assert_eq!(g.cap_fps(), 60.0);
        // After grace: step down once, then again only after the minimum interval.
        g.observe(1.6, 0.05, 60.0);
        assert_eq!(g.cap_fps(), 30.0);
        g.observe(2.0, 0.05, 60.0);
        assert_eq!(g.cap_fps(), 30.0);
        g.observe(3.7, 0.05, 60.0);
        assert_eq!(g.cap_fps(), 15.0);
        // Floor.
        g.observe(10.0, 0.5, 60.0);
        assert_eq!(g.cap_fps(), 15.0);
    }

    #[test]
    fn governor_recovers_after_sustained_headroom() {
        let mut g = Governor::default();
        g.observe(0.0, 0.016, 60.0);
        g.observe(2.0, 0.05, 60.0); // step down to 30
        assert_eq!(g.cap_fps(), 30.0);
        // Now healthy at the (new) requested 30 fps.
        g.observe(3.0, 1.0 / 30.0, 30.0); // rate change → grace
        g.observe(5.0, 1.0 / 30.0, 30.0);
        assert_eq!(g.cap_fps(), 30.0);
        g.observe(16.0, 1.0 / 30.0, 30.0);
        assert_eq!(g.cap_fps(), 60.0);
    }

    #[test]
    fn governor_ignores_idle_periods() {
        let mut g = Governor::default();
        g.observe(0.0, 5.0, 0.0);
        g.observe(100.0, 5.0, 0.0);
        assert_eq!(g.cap_fps(), 60.0);
    }

    #[test]
    fn rate_change_triggers_a_new_grace_period() {
        let mut g = Governor::default();
        g.observe(0.0, 0.066, 15.0);
        g.observe(2.0, 0.066, 15.0); // healthy at 15 fps
        // User moves the mouse: requested jumps to 60 fps while the smoothed interval is still ~66 ms.
        g.observe(2.1, 0.066, 60.0);
        g.observe(3.0, 0.066, 60.0);
        assert_eq!(
            g.cap_fps(),
            60.0,
            "must not step down while the measurement catches up"
        );
    }
}
